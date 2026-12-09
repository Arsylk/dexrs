//! Integration tests verifying Java AST re-lowering through the full `dexrs-decompile` pipeline
//! (`docs/ROADMAP.md` Phase 4 V1, `docs/VERIFY.md` §2.1, §7, §8, §9).

#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test harness"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;

use dexrs_ast::Tier;
use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks, OutputTarget, REPORT_FILE, VerifyMode};
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, Program, Role};
use dexrs_verify::{Checked, Verdict};

fn embedded_framework() -> &'static ClassSet {
    static SET: LazyLock<ClassSet> =
        LazyLock::new(|| dexrs_decompile::embedded_framework().expect("embedded framework"));
    &SET
}

fn load_fixture_program<'a>(
    entries: &'a [dexrs_container::DexEntry<'a>],
    set: &'a ClassSet,
) -> Program<'a> {
    let mut program = Program::new();
    program.set_framework(set).expect("framework");
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().expect("finish");
    program.build_xrefs();
    program
}

#[derive(Default)]
struct FixtureStats {
    t1_checked: usize,
    t1_accepted: usize,
    t1_rejected: Vec<(String, String, String, String)>,
    t1_unverified: Vec<(String, String)>,
    t2_checked: usize,
    t2_accepted: usize,
    t2_rejected: usize,
    t2_unverified: usize,
    hidden_checked: usize,
    hidden_accepted: usize,
    hidden_rejected: Vec<(String, String, String, String)>,
    hidden_unverified: Vec<(String, String)>,
}

fn check_fixture(name: &str, set: &ClassSet) -> FixtureStats {
    let path = dexrs_testkit::fixtures_dir().join(name);
    let artifact = Artifact::open(&path).unwrap_or_else(|e| panic!("open {name}: {e}"));
    let entries = artifact.dex_entries().expect("entries");
    let program = load_fixture_program(&entries, set);
    let opts = DecompileOptions {
        target: OutputTarget::Java,
        verify: Some(VerifyMode::Report),
        threads: 1,
        ..DecompileOptions::default()
    };
    let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
    let mut stats = FixtureStats::default();

    for uid in plan.unit_ids() {
        let out = dexrs_decompile::decompile_unit(&program, &plan, uid, &opts, &Hooks::none())
            .expect("decompile unit");
        let verdicts = out.verify.expect("report mode produces verdicts");
        for mv in verdicts.methods {
            let mname = program.symbols().method_descriptor(mv.method);
            match mv.checked {
                Checked::Printed(Tier::Expression) => {
                    stats.t1_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted | Verdict::AcceptedCanonical => stats.t1_accepted += 1,
                        Verdict::Rejected(r) => {
                            if std::env::var("VERIFY_DUMP")
                                .ok()
                                .is_some_and(|f| mname.contains(&f))
                            {
                                eprintln!("=== JAVA TEXT {mname} ===\n{}", out.text);
                                if let Some((_, ma)) = out.ast.method(mv.method) {
                                    eprintln!("=== AST {mname} ===\n{:#?}", ma.body.stmts);
                                }
                                if let Ok(ir) = dexrs_lift::lift_method(
                                    &program,
                                    mv.method,
                                    &mut Fuel::new(50_000_000),
                                ) {
                                    eprintln!(
                                        "=== REF IR {mname} ===\n{}",
                                        dexrs_ir::print(&ir, program.symbols())
                                    );
                                }
                            }
                            stats.t1_rejected.push((
                                mname,
                                r.kind.to_string(),
                                r.original.to_string(),
                                r.printed.to_string(),
                            ));
                        }
                        Verdict::Unverified(u) => stats.t1_unverified.push((mname, u.to_string())),
                    }
                }
                Checked::Printed(Tier::Statement) => {
                    stats.t2_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted | Verdict::AcceptedCanonical => stats.t2_accepted += 1,
                        Verdict::Rejected(_) => stats.t2_rejected += 1,
                        Verdict::Unverified(_) => stats.t2_unverified += 1,
                    }
                }
                Checked::Absorbed | Checked::Regenerated => {
                    stats.hidden_checked += 1;
                    match mv.verdict {
                        Verdict::Accepted | Verdict::AcceptedCanonical => {
                            stats.hidden_accepted += 1;
                        }
                        Verdict::Rejected(r) => stats.hidden_rejected.push((
                            mname,
                            r.kind.to_string(),
                            r.original.to_string(),
                            r.printed.to_string(),
                        )),
                        Verdict::Unverified(u) => {
                            stats.hidden_unverified.push((mname, u.to_string()));
                        }
                    }
                }
                Checked::Printed(_) => {}
            }
        }
    }
    stats
}

fn run_prefix_variant(
    prefix: &str,
    variant_label: &str,
    filter: impl Fn(&str) -> bool,
    allowed_known_rej: &[&str],
) {
    let set = embedded_framework();
    let dir = dexrs_testkit::fixtures_dir();
    let only = std::env::var("VERIFY_ONLY").ok();
    let allowed: BTreeSet<&str> = allowed_known_rej.iter().copied().collect();
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("read fixtures dir")
        .filter_map(std::result::Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with(prefix)
                && Path::new(n)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
                && filter(n)
                && only.as_deref().is_none_or(|o| n.contains(o))
        })
        .collect();
    files.sort();
    let mut total_checked = 0;
    let mut total_accepted = 0;
    let mut total_rej = 0;
    let mut unexpected_rej = Vec::new();
    let mut total_unv = 0;
    let mut total_t2_checked = 0;
    let mut total_t2_accepted = 0;
    let mut total_hidden_checked = 0;
    let mut total_hidden_accepted = 0;
    let mut total_hidden_rej = 0;
    let mut total_hidden_unv = 0;
    for fx in &files {
        let s = check_fixture(fx, set);
        total_checked += s.t1_checked;
        total_accepted += s.t1_accepted;
        total_rej += s.t1_rejected.len();
        total_unv += s.t1_unverified.len();
        total_t2_checked += s.t2_checked;
        total_t2_accepted += s.t2_accepted;
        total_hidden_checked += s.hidden_checked;
        total_hidden_accepted += s.hidden_accepted;
        total_hidden_rej += s.hidden_rejected.len();
        total_hidden_unv += s.hidden_unverified.len();
        for (m, k, o, p) in &s.t1_rejected {
            if !allowed.contains(m.as_str()) {
                unexpected_rej.push(format!("{fx} {m}: kind={k} orig={o} printed={p}"));
            }
        }
        if !s.t1_rejected.is_empty() || !s.t1_unverified.is_empty() || !s.hidden_rejected.is_empty()
        {
            eprintln!(
                "{fx}: t1={}/{} (rej={} unv={}) t2={}/{} hidden={}/{} (rej={} unv={})",
                s.t1_accepted,
                s.t1_checked,
                s.t1_rejected.len(),
                s.t1_unverified.len(),
                s.t2_accepted,
                s.t2_checked,
                s.hidden_accepted,
                s.hidden_checked,
                s.hidden_rejected.len(),
                s.hidden_unverified.len(),
            );
            for (m, k, o, p) in s.t1_rejected.iter().take(5) {
                eprintln!("  REJ {m}: kind={k} orig={o} printed={p}");
            }
            for (m, u) in s.t1_unverified.iter().take(5) {
                eprintln!("  UNV {m}: {u}");
            }
            for (m, k, o, p) in s.hidden_rejected.iter().take(5) {
                eprintln!("  HIDDEN REJ {m}: kind={k} orig={o} printed={p}");
            }
        }
    }
    eprintln!(
        "TOTAL {variant_label} ({} files): t1={total_accepted}/{total_checked} (rej={total_rej} unv={total_unv}), t2={total_t2_accepted}/{total_t2_checked}, hidden={total_hidden_accepted}/{total_hidden_checked} (rej={total_hidden_rej} unv={total_hidden_unv})",
        files.len()
    );
    assert_eq!(total_unv, 0, "tier-1 unverified on {variant_label}");
    assert!(
        unexpected_rej.is_empty(),
        "unexpected tier-1 rejections on {variant_label} ({}):\n{}",
        unexpected_rej.len(),
        unexpected_rej.join("\n")
    );
}

#[test]
fn java_fixtures_d8_debug() {
    run_prefix_variant(
        "java-",
        "java d8 debug",
        |n| !n.ends_with(".release.dex") && !n.ends_with(".r8.dex"),
        &[],
    );
}

#[test]
fn java_fixtures_d8_release() {
    run_prefix_variant(
        "java-",
        "java d8 release",
        |n| n.ends_with(".release.dex"),
        &[],
    );
}

#[test]
fn java_fixtures_r8() {
    run_prefix_variant("java-", "java R8", |n| n.ends_with(".r8.dex"), &[]);
}

/// Known Kotlin-under-Java rejections (genuine decompiler bugs in Kotlin 1.9 enum `$ENTRIES`
/// class-level fallback outside `dexrs-verify`, plus complex irreducible coroutine state machines
/// / erased generic string-concat under `--target java`).
const KNOWN_KOTLIN_D8_UNDER_JAVA_REJ: &[&str] = &[
    // Genuine decompiler bugs in `dexrs-decompile`/`dexrs-idioms` enum fallback:
    // `Planet` prints `MERCURY(0.0d, 0.0d)` instead of `MERCURY(3.303e23, 2.4397e6)`, and
    // `Day`/`Mode`/`Planet` rewrite `$VALUES` to `values()` (adding `$VALUES.clone()`).
    "Lfx/kotlin/classes/Planet;-><clinit>()V",
    "Lfx/kotlin/control/Day;-><clinit>()V",
    "Lfx/kotlin/legacy/Mode;-><clinit>()V",
    // Kotlin erased `Object` string-template append vs Java typed `String` `+` (`CheckCast`):
    "Lfx/kotlin/generics/GenericsKt;->useAll()Ljava/lang/String;",
    // Complex irreducible coroutine state machines under `--target java` (inverted under Kotlin):
    "Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/runtime/RuntimeKt;->retried(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
];

const KNOWN_KOTLIN_R8_UNDER_JAVA_REJ: &[&str] = &[
    "Lfx/kotlin/classes/Planet;-><clinit>()V",
    "Lfx/kotlin/compose/ComposeKt;->Early(Ljava/util/List;Landroidx/compose/runtime/Composer;I)V",
    "Lfx/kotlin/compose/ComposeKt;->KeyReturn(Ljava/util/List;ILandroidx/compose/runtime/Composer;I)V",
    "Lfx/kotlin/compose/ComposeKt;->Label(Ljava/lang/String;ILjava/lang/String;Landroidx/compose/runtime/Composer;II)V",
    "Lfx/kotlin/control/Day;-><clinit>()V",
    "Lfx/kotlin/coroutines/CoroutinesKt$evensThenOdds$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutines/CoroutinesKt$useAll$e$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutines/CoroutinesKt;->applySuspend(ILkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutines/CoroutinesKt;->guarded(ZLkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutines/CoroutinesKt;->twoSteps(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutines/Fetcher;->both(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$asyncs$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$await$2$2;->done(I)V",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$channels$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$filter$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$flows$$inlined$map$1$2;->emit(Ljava/lang/Object;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$launches$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$stateFlows$2;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt$useAll$1;->invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt;->flows(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt;->switched(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/CoroutinesXKt;->timeouts(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/coroutinesx/Model;->awaitAtLeast(ILkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/generics/GenericsKt;->useAll()Ljava/lang/String;",
    "Lfx/kotlin/lambdas/LambdasKt;->references(Ljava/util/List;Lfx/kotlin/lambdas/Scaler;)Ljava/lang/String;",
    "Lfx/kotlin/legacy/Mode;-><clinit>()V",
    "Lfx/kotlin/runtime/RuntimeKt;->lambdaParam(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/runtime/RuntimeKt;->retried(Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
    "Lfx/kotlin/runtime/RuntimeKt;->retry(ILkotlin/jvm/functions/Function2;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;",
];

#[test]
fn kotlin_fixtures_d8_under_java() {
    run_prefix_variant(
        "kotlin-",
        "kotlin d8 under --target java",
        |n| !n.ends_with(".r8.dex") && !n.ends_with(".r8o.dex") && !n.ends_with(".r8s.dex"),
        KNOWN_KOTLIN_D8_UNDER_JAVA_REJ,
    );
}

#[test]
fn kotlin_fixtures_r8_under_java() {
    run_prefix_variant(
        "kotlin-",
        "kotlin R8 under --target java",
        |n| n.ends_with(".r8.dex"),
        KNOWN_KOTLIN_R8_UNDER_JAVA_REJ,
    );
}

fn collect_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let entry = entry.expect("dir entry");
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .expect("strip")
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, std::fs::read(&p).expect("read file"));
            }
        }
    }
    out
}

/// Parses a `report.json` object, returns `(has_verify, object_without_verify_and_timings)`.
fn strip_report_verify_and_timings(bytes: &[u8]) -> (bool, dexrs_json::JsonValue) {
    let text = std::str::from_utf8(bytes).expect("report.json utf8");
    let val = dexrs_json::JsonValue::parse(text).expect("valid report.json");
    let dexrs_json::JsonValue::Object(entries) = val else {
        panic!("report.json root must be object");
    };
    let has_verify = entries.iter().any(|(k, _)| k == "verify");
    let stripped: Vec<(String, dexrs_json::JsonValue)> = entries
        .into_iter()
        .filter(|(k, _)| k != "verify" && k != "timings")
        .collect();
    (has_verify, dexrs_json::JsonValue::Object(stripped))
}

/// Verifies `docs/ROADMAP.md` Phase 4 V1 mode invariants across Java d8 debug, d8 release, and R8
/// fixtures:
/// - `--verify report` produces byte-identical exported files to `--verify off` except
///   `report.json`, whose JSON structure is equal outside `verify` and `timings`.
/// - `--verify enforce` produces byte-identical exported files to `--verify off` except
///   `report.json` (since 100% of Java fixture tier-1 methods accept).
#[test]
fn verify_modes_off_report_enforce_on_java_fixtures() {
    let set = embedded_framework();
    let base_tmp = std::env::temp_dir().join(format!("dexrs-v1-modes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base_tmp);
    std::fs::create_dir_all(&base_tmp).expect("mkdir tmp");

    for fx in [
        "java-arith.dex",
        "java-arith.release.dex",
        "java-arith.r8.dex",
        "java-loops.dex",
        "java-loops.release.dex",
        "java-loops.r8.dex",
        "java-generics.dex",
        "java-generics.r8.dex",
        "java-java17.dex",
        "java-java17.release.dex",
        "java-java17.r8.dex",
        "java-enums.dex",
        "java-enums.r8.dex",
    ] {
        let path = dexrs_testkit::fixtures_dir().join(fx);
        let artifact = Artifact::open(&path).expect("open fixture");
        let entries = artifact.dex_entries().expect("entries");
        let program = load_fixture_program(&entries, set);

        let mut trees = BTreeMap::new();
        for mode in [VerifyMode::Off, VerifyMode::Report, VerifyMode::Enforce] {
            let opts = DecompileOptions {
                target: OutputTarget::Java,
                verify: Some(mode),
                threads: 1,
                ..DecompileOptions::default()
            };
            let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
            let dir = base_tmp.join(format!("{fx}-{}", mode.name()));
            std::fs::create_dir_all(&dir).expect("mkdir out");
            let _report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
            trees.insert(mode, collect_tree(&dir));
        }

        let off = &trees[&VerifyMode::Off];
        let rep = &trees[&VerifyMode::Report];
        let enf = &trees[&VerifyMode::Enforce];

        for (label, other) in [("report", rep), ("enforce", enf)] {
            assert_eq!(
                off.len(),
                other.len(),
                "{fx} file count mismatch between off and {label}"
            );
            for (rel, bytes) in off {
                if rel == REPORT_FILE {
                    let (off_has_v, off_stripped) = strip_report_verify_and_timings(bytes);
                    let (oth_has_v, oth_stripped) = strip_report_verify_and_timings(&other[rel]);
                    assert!(!off_has_v, "{fx} off report must not have verify section");
                    assert!(oth_has_v, "{fx} {label} report must have verify section");
                    assert_eq!(
                        off_stripped, oth_stripped,
                        "{fx} {label} report.json differs from off outside verify/timings"
                    );
                } else {
                    assert_eq!(
                        bytes, &other[rel],
                        "{fx} {rel} differs between off and {label}"
                    );
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&base_tmp);
}

fn measure_apk_java_verify(apk_path: &Path) {
    let set = embedded_framework();
    let artifact =
        Artifact::open(apk_path).unwrap_or_else(|e| panic!("open {}: {e}", apk_path.display()));
    let entries = artifact.dex_entries().expect("entries");
    let program = load_fixture_program(&entries, set);
    let tmp = std::env::temp_dir().join(format!(
        "dexrs-v1-apk-{}-{}",
        apk_path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));

    let run_mode = |mode: VerifyMode| {
        let dir = tmp.join(mode.name());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let opts = DecompileOptions {
            target: OutputTarget::Java,
            verify: Some(mode),
            threads: 3,
            ..DecompileOptions::default()
        };
        let t0 = Instant::now();
        let plan = dexrs_decompile::plan(&program, &opts, &Hooks::none());
        let report = dexrs_decompile::export(&program, &plan, &dir, &opts, &Hooks::none());
        let elapsed = t0.elapsed();
        let _ = std::fs::remove_dir_all(&dir);
        (elapsed, report)
    };

    // Only the export with verify on: the one with verify off is the plain export
    // `dexrs-decompile`'s `apk.rs` makes of the same applications.
    let (t_rep, rep) = run_mode(VerifyMode::Report);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    eprintln!(
        "APK {}: report={:.2}s verify={:?}",
        apk_path.display(),
        t_rep.as_secs_f64(),
        rep.verify.as_ref().map(|v| v.to_json().to_string()),
    );
}

fn find_apk_in_env(specific_var: &str, needle: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(specific_var) {
        let pb = PathBuf::from(path.trim());
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(apks) = std::env::var("DEXRS_APKS") {
        for part in apks.split(':').filter(|s| !s.is_empty()) {
            let pb = PathBuf::from(part.trim());
            if pb
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains(needle))
                && pb.is_file()
            {
                return Some(pb);
            }
        }
    }
    None
}

#[test]
#[ignore = "real application measurement (set DEXRS_HINK_APK or DEXRS_APKS)"]
fn apk_hink_java_verify_report() {
    let Some(path) = find_apk_in_env("DEXRS_HINK_APK", "hink") else {
        eprintln!("skipping: set DEXRS_HINK_APK or DEXRS_APKS");
        return;
    };
    measure_apk_java_verify(&path);
}

#[test]
#[ignore = "real application measurement (set DEXRS_MOBYWATEL_APK or DEXRS_APKS)"]
fn apk_mobywatel_java_verify_report() {
    let Some(path) = find_apk_in_env("DEXRS_MOBYWATEL_APK", "mobywatel") else {
        eprintln!("skipping: set DEXRS_MOBYWATEL_APK or DEXRS_APKS");
        return;
    };
    measure_apk_java_verify(&path);
}
