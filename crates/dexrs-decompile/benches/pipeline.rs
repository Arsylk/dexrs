//! Stage D5 end-to-end decompilation pipeline benchmark (`docs/ROADMAP.md`, `docs/DECOMPILE.md` §13.8).
//!
//! Zero external benchmark dependencies: uses `std::time::Instant` with `harness = false` and prints
//! compact Markdown tables to stdout.
//!
//! Usage:
//! ```text
//! cargo bench -p dexrs-decompile --bench pipeline
//! cargo bench -p dexrs-decompile --bench pipeline -- --filter coroutines --iters 5
//! DEXRS_APKS=/path/a.apk:/path/b.apk cargo bench -p dexrs-decompile --bench pipeline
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

use std::collections::BTreeMap;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use dexrs_container::Artifact;
use dexrs_decompile::{
    DecompileOptions, Hooks, OutputTarget, UnitOutput, VerifyMode, decompile_unit, decompile_units,
    embedded_framework, export, plan,
};
use dexrs_format::Dex;
use dexrs_idioms::{IdiomTarget, Plan, UnitId};
use dexrs_ir::Fuel;
use dexrs_model::{ClassSet, MethodId, Program, Role};
use dexrs_verify::{VerifyInput, verify_unit};

const BUNDLED_FIXTURES: &[&str] = &[
    "java-java17.dex",
    "java-trycatch.r8.dex",
    "kotlin-coroutines.dex",
    "kotlin-compose.dex",
    "kotlin-runtime.r8.dex",
];

const METHOD_BUDGET: Duration = Duration::from_millis(200);

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "dexrs-bench-pipeline-{}-{tag}-{seq}",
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
    sample: Option<usize>,
}

fn parse_args() -> Args {
    let mut filter: Option<String> = None;
    let mut iters: usize = 5;
    let mut sample: Option<usize> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" | "--nocapture" | "--exact" => {}
            "-h" | "--help" => {
                println!(
                    "Usage: pipeline [--filter <substr>] [--iters <N>] [--sample <N>]\n\
                     \n\
                     Options:\n\
                     \x20 --filter <substr>  Run only fixtures/APKs whose name contains <substr>\n\
                     \x20 --iters <N>        Iterations per fixture stage (default: 5)\n\
                     \x20 --sample <N>       Sample N units per real APK instead of full export\n\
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
            "--sample" => {
                let val = args.next().expect("--sample requires a value");
                sample = Some(
                    val.parse::<usize>()
                        .expect("--sample must be a positive integer")
                        .max(1),
                );
            }
            other => {
                if let Some(val) = other.strip_prefix("--filter=") {
                    filter = Some(val.to_owned());
                } else if let Some(val) = other.strip_prefix("--iters=") {
                    iters = val
                        .parse::<usize>()
                        .expect("--iters must be a positive integer")
                        .max(1);
                } else if let Some(val) = other.strip_prefix("--sample=") {
                    sample = Some(
                        val.parse::<usize>()
                            .expect("--sample must be a positive integer")
                            .max(1),
                    );
                } else if !other.starts_with('-') && filter.is_none() {
                    filter = Some(other.to_owned());
                }
            }
        }
    }

    Args {
        filter,
        iters,
        sample,
    }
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

fn median(samples: &mut [Duration]) -> Duration {
    samples.sort_unstable();
    percentile(samples, 50)
}

struct MethodStats {
    count: usize,
    p50: Duration,
    p95: Duration,
    max: Duration,
}

fn summarize_methods(mut times: Vec<Duration>) -> MethodStats {
    times.sort_unstable();
    MethodStats {
        count: times.len(),
        p50: percentile(&times, 50),
        p95: percentile(&times, 95),
        max: times.last().copied().unwrap_or(Duration::ZERO),
    }
}

fn build_dex_program<'a>(name: &str, bytes: &'a [u8], framework: &'a ClassSet) -> Program<'a> {
    let dex = Dex::open(bytes).expect("open fixture DEX");
    let mut program = Program::new();
    program.set_framework(framework).expect("set framework");
    program
        .add_dex_with(name, dex, Role::Primary, true)
        .expect("add DEX");
    program.finish().expect("finish program");
    program.build_xrefs();
    program
}

struct FixtureRow {
    name: &'static str,
    units: usize,
    methods: usize,
    open_build: Duration,
    plan_java: Duration,
    plan_kotlin: Duration,
    decomp_java: Duration,
    java_stats: MethodStats,
    verify_java: Duration,
    verify_checked: usize,
    decomp_kotlin: Duration,
    kotlin_stats: MethodStats,
}

fn bench_fixture(name: &'static str, framework: &ClassSet, iters: usize) -> FixtureRow {
    let path = dexrs_testkit::fixtures_dir().join(name);
    let bytes = fs::read(&path)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()));

    // 1. Dex::open + Program::finish + build_xrefs.
    let mut open_samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let prog = build_dex_program(name, &bytes, framework);
        let elapsed = t0.elapsed();
        black_box(prog.classes().len());
        open_samples.push(elapsed);
    }
    let open_build = median(&mut open_samples);

    let program = build_dex_program(name, &bytes, framework);
    let hooks = Hooks::none();

    let java_opts = DecompileOptions {
        target: OutputTarget::Java,
        verify: Some(VerifyMode::Off),
        ..DecompileOptions::default()
    };
    let kotlin_opts = DecompileOptions {
        target: OutputTarget::Kotlin,
        verify: None,
        ..DecompileOptions::default()
    };

    // 2. plan() for Java and Kotlin.
    let mut plan_java_samples = Vec::with_capacity(iters);
    let mut java_plan: Option<Plan> = None;
    for _ in 0..iters {
        let t0 = Instant::now();
        let p = plan(&program, &java_opts, &hooks);
        plan_java_samples.push(t0.elapsed());
        java_plan = Some(p);
    }
    let plan_java = median(&mut plan_java_samples);
    let java_plan = java_plan.expect("at least one iteration");

    let mut plan_kotlin_samples = Vec::with_capacity(iters);
    let mut kotlin_plan: Option<Plan> = None;
    for _ in 0..iters {
        let t0 = Instant::now();
        let p = plan(&program, &kotlin_opts, &hooks);
        plan_kotlin_samples.push(t0.elapsed());
        kotlin_plan = Some(p);
    }
    let plan_kotlin = median(&mut plan_kotlin_samples);
    let kotlin_plan = kotlin_plan.expect("at least one iteration");

    let java_unit_ids: Vec<UnitId> = java_plan.unit_ids().collect();
    let kotlin_unit_ids: Vec<UnitId> = kotlin_plan.unit_ids().collect();

    // 3. decompile_unit() for Java.
    let mut java_decomp_samples = Vec::with_capacity(iters);
    let mut java_outputs: Vec<UnitOutput> = Vec::with_capacity(java_unit_ids.len());
    for i in 0..iters {
        let keep = i + 1 == iters;
        if keep {
            java_outputs.clear();
        }
        let t0 = Instant::now();
        for &uid in &java_unit_ids {
            let out = decompile_unit(&program, &java_plan, uid, &java_opts, &hooks)
                .expect("decompile_unit (java)");
            if keep {
                java_outputs.push(out);
            } else {
                black_box(out.text.len());
            }
        }
        java_decomp_samples.push(t0.elapsed());
    }
    let decomp_java = median(&mut java_decomp_samples);
    let java_method_times: Vec<Duration> = java_outputs
        .iter()
        .flat_map(|u| u.methods.iter())
        .filter(|m| m.has_code)
        .map(dexrs_decompile::MethodReport::total_time)
        .collect();
    let java_stats = summarize_methods(java_method_times);

    // 4. Standalone dexrs_verify::verify_unit() on Java outputs.
    let unit_passes: Vec<BTreeMap<MethodId, Vec<&'static str>>> = java_outputs
        .iter()
        .map(|u| {
            u.methods
                .iter()
                .map(|m| (m.method, m.passes.clone()))
                .collect()
        })
        .collect();
    let lift_budget = java_opts.budgets.lift;
    let verify_budget = java_opts.budgets.verify;
    let mut verify_samples = Vec::with_capacity(iters);
    let mut verify_checked = 0usize;
    for _ in 0..iters {
        let t0 = Instant::now();
        let mut checked = 0usize;
        for (out, passes) in java_outputs.iter().zip(&unit_passes) {
            let reference = |m: MethodId| {
                dexrs_lift::lift_method(&program, m, &mut Fuel::new(lift_budget)).ok()
            };
            let verdicts = verify_unit(&VerifyInput {
                program: &program,
                unit: &out.ast,
                target: IdiomTarget::Java,
                reference: &reference,
                passes,
                budget: verify_budget,
                kotlin: None,
                aliases: Some(java_plan.aliases()),
            });
            checked += verdicts.methods.len();
            black_box(verdicts);
        }
        verify_samples.push(t0.elapsed());
        verify_checked = checked;
    }
    let verify_java = median(&mut verify_samples);

    // 5. decompile_unit() for Kotlin (default Enforce verification on Kotlin units).
    let mut kotlin_decomp_samples = Vec::with_capacity(iters);
    let mut kotlin_method_times: Vec<Duration> = Vec::new();
    for i in 0..iters {
        let keep = i + 1 == iters;
        if keep {
            kotlin_method_times.clear();
        }
        let t0 = Instant::now();
        for &uid in &kotlin_unit_ids {
            let out = decompile_unit(&program, &kotlin_plan, uid, &kotlin_opts, &hooks)
                .expect("decompile_unit (kotlin)");
            if keep {
                kotlin_method_times.extend(
                    out.methods
                        .iter()
                        .filter(|m| m.has_code)
                        .map(dexrs_decompile::MethodReport::total_time),
                );
            } else {
                black_box(out.text.len());
            }
        }
        kotlin_decomp_samples.push(t0.elapsed());
    }
    let decomp_kotlin = median(&mut kotlin_decomp_samples);
    let kotlin_stats = summarize_methods(kotlin_method_times);

    FixtureRow {
        name,
        units: java_unit_ids.len(),
        methods: java_stats.count,
        open_build,
        plan_java,
        plan_kotlin,
        decomp_java,
        java_stats,
        verify_java,
        verify_checked,
        decomp_kotlin,
        kotlin_stats,
    }
}

struct ApkTargetRow {
    apk_name: String,
    size_mib: f64,
    target: &'static str,
    mode: &'static str,
    units: usize,
    methods: usize,
    load: Duration,
    plan: Duration,
    export: Duration,
    stats: MethodStats,
    over_budget: usize,
    top_slowest: Vec<(String, Duration, Duration)>,
}

fn bench_apk_target(
    apk_name: &str,
    size_mib: f64,
    program: &Program<'_>,
    load: Duration,
    target: OutputTarget,
    target_label: &'static str,
    sample: Option<usize>,
) -> ApkTargetRow {
    let hooks = Hooks::none();
    let opts = DecompileOptions {
        target,
        verify: if matches!(target, OutputTarget::Java) {
            Some(VerifyMode::Off)
        } else {
            None
        },
        ..DecompileOptions::default()
    };

    let t0 = Instant::now();
    let p = plan(program, &opts, &hooks);
    let plan_dur = t0.elapsed();

    let all_units: Vec<UnitId> = p.unit_ids().collect();

    if let Some(limit) = sample {
        let n = limit.min(all_units.len());
        let stride = (all_units.len() / n.max(1)).max(1);
        let chosen: Vec<UnitId> = all_units.iter().step_by(stride).take(n).copied().collect();

        let mut method_times: Vec<Duration> = Vec::new();
        let mut method_entries: Vec<(String, Duration, Duration)> = Vec::new();

        let t0 = Instant::now();
        decompile_units::<dexrs_decompile::DecompileError>(
            program,
            &p,
            &chosen,
            &opts,
            &hooks,
            |out| {
                for m in &out.methods {
                    if m.has_code {
                        let total = m.total_time();
                        method_times.push(total);
                        method_entries.push((m.name.clone(), total, m.time));
                    }
                }
                Ok(())
            },
        )
        .expect("decompile_units on APK sample");
        let export_dur = t0.elapsed();

        let over_budget = method_times.iter().filter(|&&d| d > METHOD_BUDGET).count();
        method_entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        method_entries.truncate(5);

        let stats = summarize_methods(method_times);
        return ApkTargetRow {
            apk_name: apk_name.to_owned(),
            size_mib,
            target: target_label,
            mode: "sample",
            units: chosen.len(),
            methods: stats.count,
            load,
            plan: plan_dur,
            export: export_dur,
            stats,
            over_budget,
            top_slowest: method_entries,
        };
    }

    let tmp = TempDir::new(target_label);
    let t0 = Instant::now();
    let report = export(program, &p, tmp.path(), &opts, &hooks);
    let export_dur = t0.elapsed();
    assert!(
        report.errors.is_empty(),
        "{apk_name} ({target_label}): export errors: {:?}",
        report.errors
    );

    let mut method_times: Vec<Duration> = Vec::new();
    let mut top_slowest: Vec<(String, Duration, Duration)> = Vec::with_capacity(6);
    for m in report.methods() {
        if m.has_code {
            let total = m.total_time();
            method_times.push(total);
            if top_slowest.len() < 5 || total > top_slowest[4].1 {
                top_slowest.push((m.name.clone(), total, m.time));
                top_slowest.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                top_slowest.truncate(5);
            }
        }
    }
    let over_budget = method_times.iter().filter(|&&d| d > METHOD_BUDGET).count();

    let stats = summarize_methods(method_times);
    ApkTargetRow {
        apk_name: apk_name.to_owned(),
        size_mib,
        target: target_label,
        mode: "export",
        units: report.units.len(),
        methods: stats.count,
        load,
        plan: plan_dur,
        export: export_dur,
        stats,
        over_budget,
        top_slowest,
    }
}

fn bench_apk(apk_path: &Path, framework: &ClassSet, sample: Option<usize>) -> Vec<ApkTargetRow> {
    let apk_name = apk_path.file_name().map_or_else(
        || apk_path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let size_bytes = fs::metadata(apk_path).map_or(0, |m| m.len());
    let size_mib = (size_bytes as f64) / (1024.0 * 1024.0);

    let t0 = Instant::now();
    let artifact =
        Artifact::open(apk_path).unwrap_or_else(|e| panic!("open APK {}: {e}", apk_path.display()));
    let entries = artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("dex_entries {}: {e}", apk_path.display()));
    let mut program = Program::new();
    program.set_framework(framework).expect("set framework");
    for entry in &entries {
        let dex = entry
            .open()
            .unwrap_or_else(|e| panic!("open {entry} in {apk_name}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("add {entry} in {apk_name}: {e}"));
    }
    program.finish().expect("finish APK program");
    program.build_xrefs();
    let load = t0.elapsed();

    vec![
        bench_apk_target(
            &apk_name,
            size_mib,
            &program,
            load,
            OutputTarget::Java,
            "java",
            sample,
        ),
        bench_apk_target(
            &apk_name,
            size_mib,
            &program,
            load,
            OutputTarget::Kotlin,
            "kotlin",
            sample,
        ),
    ]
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

fn main() {
    let args = parse_args();
    let framework = embedded_framework().expect("inflate embedded framework");
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };

    let selected_fixtures: Vec<&'static str> = BUNDLED_FIXTURES
        .iter()
        .copied()
        .filter(|name| matches_filter(name, args.filter.as_deref()))
        .collect();

    if !selected_fixtures.is_empty() {
        let rows: Vec<FixtureRow> = selected_fixtures
            .iter()
            .map(|&name| bench_fixture(name, &framework, args.iters))
            .collect();

        println!(
            "### `dexrs-decompile` pipeline benchmark — bundled fixtures ({profile}, iters={})\n",
            args.iters
        );
        println!(
            "| Fixture | Units | Methods | Open+Xrefs | Plan Java | Plan Kotlin | Decomp Java (units/s) | Java Method p50/p95/max | Verify Java (N) | Decomp Kotlin (units/s) | Kotlin Method p50/p95/max |"
        );
        println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
        for r in &rows {
            println!(
                "| `{}` | {} | {} | {:.2} ms | {:.2} ms | {:.2} ms | {:.2} ms ({:.0}/s) | {:.3}/{:.3}/{:.3} ms | {:.2} ms ({}) | {:.2} ms ({:.0}/s) | {:.3}/{:.3}/{:.3} ms |",
                r.name,
                r.units,
                r.methods,
                ms(r.open_build),
                ms(r.plan_java),
                ms(r.plan_kotlin),
                ms(r.decomp_java),
                rate(r.units, r.decomp_java),
                ms(r.java_stats.p50),
                ms(r.java_stats.p95),
                ms(r.java_stats.max),
                ms(r.verify_java),
                r.verify_checked,
                ms(r.decomp_kotlin),
                rate(r.units, r.decomp_kotlin),
                ms(r.kotlin_stats.p50),
                ms(r.kotlin_stats.p95),
                ms(r.kotlin_stats.max),
            );
        }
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
            apk_rows.extend(bench_apk(apk, &framework, args.sample));
        }

        if !apk_rows.is_empty() {
            println!(
                "\n### `dexrs-decompile` pipeline benchmark — real APKs (`DEXRS_APKS`, {profile})\n"
            );
            println!(
                "| APK | Size | Target | Mode | Units | Methods | Load+Xrefs | Plan | Export (units/s) | Method p50/p95/max | >200ms |"
            );
            println!("|---|---:|---|---|---:|---:|---:|---:|---:|---:|---:|");
            for r in &apk_rows {
                println!(
                    "| `{}` | {:.1} MiB | {} | {} | {} | {} | {:.1} ms | {:.1} ms | {:.2} s ({:.0}/s) | {:.3}/{:.3}/{:.1} ms | {} |",
                    r.apk_name,
                    r.size_mib,
                    r.target,
                    r.mode,
                    r.units,
                    r.methods,
                    ms(r.load),
                    ms(r.plan),
                    r.export.as_secs_f64(),
                    rate(r.units, r.export),
                    ms(r.stats.p50),
                    ms(r.stats.p95),
                    ms(r.stats.max),
                    r.over_budget,
                );
            }

            println!("\n#### Top 5 slowest methods per APK / target\n");
            for r in &apk_rows {
                println!("**`{}` ({}, {}):**", r.apk_name, r.target, r.mode);
                for (rank, (name, total, own)) in r.top_slowest.iter().enumerate() {
                    println!(
                        "{}. `{name}` — {:.1} ms total ({:.1} ms own)",
                        rank + 1,
                        ms(*total),
                        ms(*own),
                    );
                }
            }
        }
    }
}
