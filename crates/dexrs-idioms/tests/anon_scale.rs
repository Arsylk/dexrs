//! The anonymous-classes and inner-classes passes at scale (readability run R1, fixes of its
//! review): generated programs, assembled with smali at test time, whose work grew with the
//! product of two counts before, decompiled against a time bound far above what linear work
//! needs and far below what the quadratic work took. The bounds are for a debug build on a
//! loaded machine; the measured times are printed.
//!
//! - Many anonymous classes in one class, each held in a variable of its own type in a
//!   method of its own: every candidate's uses were read by walking every member of the
//!   class naming it, the whole class for each candidate.
//! - Many reads of an outer instance through a chain (`this.this$1.this$0.x`) of a member
//!   inner class created many times: the chain field was proved for every read, each proof
//!   reading every creation.
//!
//! A test skips with the reason when `java` or the smali jar is missing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::format_push_string,
    reason = "tests assert on inputs they built themselves"
)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_model::{Program, Role};
use dexrs_testkit::{CpuTimer, Measured, ScratchDir, strict_wall_clock};

/// The jadx distribution's library directory, holding the smali jar (`SMALI_LIB` overrides
/// it).
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// Assembles `classes` (file name, smali text) into a DEX file in a scratch directory;
/// `None`, with the reason printed, when `java` or the smali jar is missing.
fn assemble(name: &str, classes: &[(String, String)]) -> Option<(ScratchDir, PathBuf)> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("{name}: skipped, no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let scratch = ScratchDir::new(&format!("idioms-{name}"));
    let src = scratch.join("src");
    std::fs::create_dir_all(&src).unwrap();
    for (file, text) in classes {
        std::fs::write(src.join(file), text).unwrap();
    }
    let dex = scratch.join("classes.dex");
    let out = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .arg("a")
        .arg("--api")
        .arg("26")
        .arg("-o")
        .arg(&dex)
        .arg(&src)
        .output();
    match out {
        Ok(o) if o.status.success() && dex.is_file() => Some((scratch, dex)),
        Ok(o) => panic!(
            "{name}: smali failed: {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => {
            eprintln!("{name}: skipped, java cannot run: {e}");
            None
        }
    }
}

/// Serialises `decompile` across tests in this binary so `CpuTimer::start_process()`
/// measures each test's own Rust work without counting concurrent sibling tests.
static DECOMPILE_LOCK: Mutex<()> = Mutex::new(());

/// The (path, text) of every unit of `dex`, with the embedded framework (a method of
/// `Runnable` is known public), and the wall and CPU time the units took.
fn decompile(dex: &Path) -> (Vec<(String, String)>, Measured) {
    let _guard = DECOMPILE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let set = dexrs_decompile::embedded_framework().expect("embedded framework");
    let artifact = Artifact::open(dex).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(&set).expect("framework");
    for entry in &entries {
        let d = entry.open().expect("dex");
        program
            .add_dex_with(
                &entry.to_string(),
                d,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    let opts = DecompileOptions::default();
    let hooks = Hooks::none();
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    let timer = CpuTimer::start_process();
    let mut out = Vec::new();
    for unit in plan.unit_ids() {
        let o =
            dexrs_decompile::decompile_unit(&program, &plan, unit, &opts, &hooks).expect("unit");
        out.push((o.path, o.text));
    }
    (out, timer.finish())
}

/// A smali file for class `name` (`h/Big$1`).
fn class(name: &str, body: String) -> (String, String) {
    (format!("{}.smali", name.replace(['/', '$'], "_")), body)
}

/// Class `h/Big` with `n` methods, each creating an anonymous `Runnable` (`h/Big$<i>`)
/// held in a variable of its own type and run through it twice.
fn many_held(n: usize) -> Vec<(String, String)> {
    let mut big = String::from(
        ".class public Lh/Big;\n.super Ljava/lang/Object;\n.field public fI:I\n\
         .method public constructor <init>()V\n.registers 1\n\
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n",
    );
    let mut out = Vec::new();
    for i in 0..n {
        let _ = write!(
            big,
            ".method public m{i}()V\n.registers 2\nnew-instance v0, Lh/Big${i};\n\
             invoke-direct {{v0, p0}}, Lh/Big${i};-><init>(Lh/Big;)V\n\
             invoke-virtual {{v0}}, Lh/Big${i};->run()V\n\
             invoke-virtual {{v0}}, Lh/Big${i};->run()V\nreturn-void\n.end method\n"
        );
        out.push(class(
            &format!("h/Big${i}"),
            format!(
                ".class final Lh/Big${i};\n.super Ljava/lang/Object;\n\
                 .implements Ljava/lang/Runnable;\n\
                 .annotation system Ldalvik/annotation/EnclosingMethod;\n\
                 value = Lh/Big;->m{i}()V\n.end annotation\n\
                 .annotation system Ldalvik/annotation/InnerClass;\n\
                 accessFlags = 0x0\nname = null\n.end annotation\n\
                 .field final synthetic this$0:Lh/Big;\n\
                 .method constructor <init>(Lh/Big;)V\n.registers 2\n\
                 iput-object p1, p0, Lh/Big${i};->this$0:Lh/Big;\n\
                 invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n\
                 .method public run()V\n.registers 3\n\
                 iget-object v0, p0, Lh/Big${i};->this$0:Lh/Big;\n\
                 iget v1, v0, Lh/Big;->fI:I\nadd-int/lit8 v1, v1, 0x1\n\
                 iput v1, v0, Lh/Big;->fI:I\nreturn-void\n.end method\n"
            ),
        ));
    }
    big.push_str(".method public run()V\n.registers 1\nreturn-void\n.end method\n");
    out.push(class("h/Big", big));
    out
}

/// Class `h/Big` with `n` methods, each creating an anonymous `Runnable` (`h/Big$<i>`)
/// twice so `anonymous` refuses it ("not created at one site") and `finish::place` must
/// place all `n` classes (first as members, then as local classes inside their methods).
fn many_unplaced(n: usize) -> Vec<(String, String)> {
    let mut big = String::from(
        ".class public Lh/Big;\n.super Ljava/lang/Object;\n.field public fI:I\n\
         .method public constructor <init>()V\n.registers 1\n\
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n",
    );
    let mut out = Vec::new();
    for i in 0..n {
        let _ = write!(
            big,
            ".method public m{i}()V\n.registers 2\n\
             new-instance v0, Lh/Big${i};\n\
             invoke-direct {{v0, p0}}, Lh/Big${i};-><init>(Lh/Big;)V\n\
             invoke-virtual {{v0}}, Lh/Big${i};->run()V\n\
             new-instance v0, Lh/Big${i};\n\
             invoke-direct {{v0, p0}}, Lh/Big${i};-><init>(Lh/Big;)V\n\
             invoke-virtual {{v0}}, Lh/Big${i};->run()V\n\
             return-void\n.end method\n"
        );
        out.push(class(
            &format!("h/Big${i}"),
            format!(
                ".class final Lh/Big${i};\n.super Ljava/lang/Object;\n\
                 .implements Ljava/lang/Runnable;\n\
                 .annotation system Ldalvik/annotation/EnclosingMethod;\n\
                 value = Lh/Big;->m{i}()V\n.end annotation\n\
                 .annotation system Ldalvik/annotation/InnerClass;\n\
                 accessFlags = 0x0\nname = null\n.end annotation\n\
                 .field final synthetic this$0:Lh/Big;\n\
                 .method constructor <init>(Lh/Big;)V\n.registers 2\n\
                 iput-object p1, p0, Lh/Big${i};->this$0:Lh/Big;\n\
                 invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n\
                 .method public run()V\n.registers 3\n\
                 iget-object v0, p0, Lh/Big${i};->this$0:Lh/Big;\n\
                 iget v1, v0, Lh/Big;->fI:I\nadd-int/lit8 v1, v1, 0x1\n\
                 iput v1, v0, Lh/Big;->fI:I\nreturn-void\n.end method\n"
            ),
        ));
    }
    big.push_str(".method public run()V\n.registers 1\nreturn-void\n.end method\n");
    out.push(class("h/Big", big));
    out
}

/// `h/Outer` with member class `h/Outer$Mid` and its member class `h/Outer$Mid$Inner`, whose
/// `m{j}` methods read `Outer.x` through `this.this$1.this$0`, `reads` times in all, and
/// which `Mid`'s `k{j}` methods create, `creations` times in all; 100 to a method.
fn many_chain_reads(reads: usize, creations: usize) -> Vec<(String, String)> {
    const PER: usize = 100;
    let inner = "Lh/Outer$Mid$Inner;";
    let mut c = format!(
        ".class public Lh/Outer$Mid$Inner;\n.super Ljava/lang/Object;\n\
         .annotation system Ldalvik/annotation/EnclosingClass;\nvalue = Lh/Outer$Mid;\n\
         .end annotation\n.annotation system Ldalvik/annotation/InnerClass;\n\
         accessFlags = 0x1\nname = \"Inner\"\n.end annotation\n\
         .field final synthetic this$1:Lh/Outer$Mid;\n\
         .method public constructor <init>(Lh/Outer$Mid;)V\n.registers 2\n\
         iput-object p1, p0, {inner}->this$1:Lh/Outer$Mid;\n\
         invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n"
    );
    for j in 0..reads.div_ceil(PER) {
        let _ = write!(c, ".method public m{j}()I\n.registers 4\nconst/4 v0, 0x0\n");
        for _ in 0..PER.min(reads - j * PER) {
            let _ = write!(
                c,
                "iget-object v1, p0, {inner}->this$1:Lh/Outer$Mid;\n\
                 iget-object v1, v1, Lh/Outer$Mid;->this$0:Lh/Outer;\n\
                 iget v2, v1, Lh/Outer;->x:I\nadd-int/2addr v0, v2\n"
            );
        }
        c.push_str("return v0\n.end method\n");
    }
    let mut mid = String::from(
        ".class public Lh/Outer$Mid;\n.super Ljava/lang/Object;\n\
         .annotation system Ldalvik/annotation/EnclosingClass;\nvalue = Lh/Outer;\n\
         .end annotation\n.annotation system Ldalvik/annotation/InnerClass;\n\
         accessFlags = 0x1\nname = \"Mid\"\n.end annotation\n\
         .field final synthetic this$0:Lh/Outer;\n\
         .method public constructor <init>(Lh/Outer;)V\n.registers 2\n\
         iput-object p1, p0, Lh/Outer$Mid;->this$0:Lh/Outer;\n\
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n",
    );
    for j in 0..creations.div_ceil(PER) {
        let _ = write!(mid, ".method public k{j}()V\n.registers 2\n");
        for _ in 0..PER.min(creations - j * PER) {
            let _ = write!(
                mid,
                "new-instance v0, {inner}\ninvoke-direct {{v0, p0}}, {inner}-><init>(Lh/Outer$Mid;)V\n"
            );
        }
        mid.push_str("return-void\n.end method\n");
    }
    let outer = String::from(
        ".class public Lh/Outer;\n.super Ljava/lang/Object;\n.field public x:I\n\
         .annotation system Ldalvik/annotation/MemberClasses;\nvalue = { Lh/Outer$Mid; }\n\
         .end annotation\n\
         .method public constructor <init>()V\n.registers 1\n\
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\nreturn-void\n.end method\n",
    );
    let mid = mid.replace(
        ".field final synthetic",
        ".annotation system Ldalvik/annotation/MemberClasses;\n\
         value = { Lh/Outer$Mid$Inner; }\n.end annotation\n.field final synthetic",
    );
    vec![
        class("h/Outer", outer),
        class("h/Outer$Mid", mid),
        class("h/Outer$Mid$Inner", c),
    ]
}

/// Maximum allowed CPU-time ratio for an 8x input size increase (`n` vs `8 * n`): linear work
/// scales by ~8x, whereas quadratic work scales by ~64x. Using a ratio catches algorithmic
/// regressions even when SMT/cache contention or CPU frequency throttling stretches absolute CPU
/// times on a heavily loaded host.
const MAX_8X_RATIO: f64 = 24.0;

#[test]
fn many_held_anonymous_classes_are_inlined_in_linear_time() {
    // Before the fix, 8000 classes took 7.44 s in a release build against 2.45 s at the base
    // (the uses of every candidate read through the whole class); in a debug build, 136 s
    // against 14 s after it.
    let n_small = 1000;
    let n = 8000;
    let Some((_scratch_small, dex_small)) = assemble("anon-many-held-1k", &many_held(n_small))
    else {
        return;
    };
    let Some((_scratch, dex)) = assemble("anon-many-held", &many_held(n)) else {
        return;
    };
    let (_, m_small) = decompile(&dex_small);
    let (units, m) = decompile(&dex);
    let small_cpu = m_small.cpu_or_wall().max(Duration::from_millis(50));
    let large_cpu = m.cpu_or_wall();
    let ratio = large_cpu.as_secs_f64() / small_cpu.as_secs_f64();
    let cpu_str = m
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    let small_cpu_str = m_small
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    println!(
        "anon-many-held {n_small}: wall {:.2} s, cpu {small_cpu_str}; {n}: wall {:.2} s, cpu \
         {cpu_str} (8x ratio {ratio:.2}x, max {MAX_8X_RATIO}x)",
        m_small.wall.as_secs_f64(),
        m.wall.as_secs_f64()
    );
    let big = units
        .iter()
        .find(|(p, _)| p.ends_with("h/Big.java"))
        .map(|(_, t)| t.as_str())
        .expect("h/Big.java");
    // Every class is inlined, its variable retyped to the written type.
    assert_eq!(
        big.matches(" = new Runnable() {").count(),
        n,
        "{}",
        &big[..2000]
    );
    assert!(!big.contains("anonymous class placed"), "{}", &big[..2000]);
    assert!(
        ratio < MAX_8X_RATIO,
        "anon-many-held superlinear scaling: {n_small}={small_cpu:?}, {n}={large_cpu:?}, ratio \
         {ratio:.2}x (max {MAX_8X_RATIO}x)"
    );
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(60)
    } else {
        Duration::from_secs(30)
    };
    assert!(
        large_cpu < budget,
        "anon-many-held cpu={:?} wall={:?} (budget {budget:?})",
        m.cpu,
        m.wall
    );
    if strict_wall_clock() {
        assert!(
            m.wall < budget,
            "anon-many-held wall={:?} (strict wall budget {budget:?})",
            m.wall
        );
    }
}

#[test]
fn many_chain_reads_of_many_creations_are_proved_in_linear_time() {
    // Before the fix, 32,000 reads of 32,000 creations took 10.59 s in a release build
    // against 2.26 s at the base (the chain field proved once per read, each proof reading
    // every creation); in a debug build, 72 s against 4.5 s after it.
    let n_small = 4_000;
    let n = 32_000;
    let Some((_scratch_small, dex_small)) =
        assemble("anon-chain-reads-4k", &many_chain_reads(n_small, n_small))
    else {
        return;
    };
    let Some((_scratch, dex)) = assemble("anon-chain-reads", &many_chain_reads(n, n)) else {
        return;
    };
    let (_, m_small) = decompile(&dex_small);
    let (units, m) = decompile(&dex);
    let small_cpu = m_small.cpu_or_wall().max(Duration::from_millis(50));
    let large_cpu = m.cpu_or_wall();
    let ratio = large_cpu.as_secs_f64() / small_cpu.as_secs_f64();
    let cpu_str = m
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    let small_cpu_str = m_small
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    println!(
        "anon-chain-reads {n_small}: wall {:.2} s, cpu {small_cpu_str}; {n}: wall {:.2} s, cpu \
         {cpu_str} (8x ratio {ratio:.2}x, max {MAX_8X_RATIO}x)",
        m_small.wall.as_secs_f64(),
        m.wall.as_secs_f64()
    );
    let outer = units
        .iter()
        .find(|(p, _)| p.ends_with("h/Outer.java"))
        .map(|(_, t)| t.as_str())
        .expect("h/Outer.java");
    // The chain reads as the outer instance, and the outer fields are gone.
    assert!(outer.contains("Outer.this.x"), "{}", &outer[..2000]);
    assert!(!outer.contains("this$"), "{}", &outer[..2000]);
    assert!(
        ratio < MAX_8X_RATIO,
        "anon-chain-reads superlinear scaling: {n_small}={small_cpu:?}, {n}={large_cpu:?}, ratio \
         {ratio:.2}x (max {MAX_8X_RATIO}x)"
    );
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(25)
    };
    assert!(
        large_cpu < budget,
        "anon-chain-reads cpu={:?} wall={:?} (budget {budget:?})",
        m.cpu,
        m.wall
    );
    if strict_wall_clock() {
        assert!(
            m.wall < budget,
            "anon-chain-reads wall={:?} (strict wall budget {budget:?})",
            m.wall
        );
    }
}

#[test]
fn many_unplaced_anonymous_classes_are_placed_in_linear_time() {
    // Before eliminating the quadratic/cubic placement tail in `finish::place` (and
    // `PlacementIndex` per-local full-unit BFS + per-local `ast.classes` retain), 8,000
    // unplaced anonymous classes in one unit took ~106 s.
    let n_small = 1000;
    let n = 8000;
    let Some((_scratch_small, dex_small)) =
        assemble("anon-many-unplaced-1k", &many_unplaced(n_small))
    else {
        return;
    };
    let Some((_scratch, dex)) = assemble("anon-many-unplaced", &many_unplaced(n)) else {
        return;
    };
    let (_, m_small) = decompile(&dex_small);
    let (units, m) = decompile(&dex);
    let small_cpu = m_small.cpu_or_wall().max(Duration::from_millis(50));
    let large_cpu = m.cpu_or_wall();
    let ratio = large_cpu.as_secs_f64() / small_cpu.as_secs_f64();
    let cpu_str = m
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    let small_cpu_str = m_small
        .cpu
        .map_or_else(|| "n/a".to_owned(), |c| format!("{:.2} s", c.as_secs_f64()));
    println!(
        "anon-many-unplaced {n_small}: wall {:.2} s, cpu {small_cpu_str}; {n}: wall {:.2} s, \
         cpu {cpu_str} (8x ratio {ratio:.2}x, max {MAX_8X_RATIO}x)",
        m_small.wall.as_secs_f64(),
        m.wall.as_secs_f64()
    );
    let big = units
        .iter()
        .find(|(p, _)| p.ends_with("h/Big.java"))
        .map(|(_, t)| t.as_str())
        .expect("h/Big.java");
    assert_eq!(
        big.matches("anonymous class placed as a local class")
            .count(),
        n,
        "{}",
        &big[..2000]
    );
    assert!(
        ratio < MAX_8X_RATIO,
        "anon-many-unplaced superlinear scaling: {n_small}={small_cpu:?}, {n}={large_cpu:?}, \
         ratio {ratio:.2}x (max {MAX_8X_RATIO}x)"
    );
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(60)
    } else {
        Duration::from_secs(30)
    };
    assert!(
        large_cpu < budget,
        "anon-many-unplaced cpu={:?} wall={:?} (budget {budget:?})",
        m.cpu,
        m.wall
    );
    if strict_wall_clock() {
        assert!(
            m.wall < budget,
            "anon-many-unplaced wall={:?} (strict wall budget {budget:?})",
            m.wall
        );
    }
}
