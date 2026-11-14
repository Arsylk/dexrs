//! The stage's per-method budget (`docs/DEOBF.md` §1.5, plugin run P4c): `Budgets::deobf_for`
//! grows with the size of a method's lifted IR from `Budgets::deobf` up to a cap, so that a
//! large method's later sites fold as a small method's do while the run's total stays linear
//! in the program's size; and the robustness test of §13.2 at hostile sizes and shapes:
//!
//! - a method past the cap's size runs on the capped budget without a panic, and every cleaned
//!   IR passes `verify_with` (this one spends little of its budget: it shows the cap is reached
//!   and harmless, not that the budget bounds time);
//! - shapes that drive the stage's phases deep, cleaned on an export worker's 2 MiB stack in
//!   every profile: 10,000 nested reflective handlers (3,000 in a debug build;
//!   de-indirection's handler resolution) and a chain of 40,000 element reads (the static type
//!   of an element read);
//! - a replay that spends its fuel on 4,000 calls after a helper that initialises 10,000
//!   classes takes time in proportion to that fuel: within a small factor of the time per unit
//!   of the same replay after a helper that initialises 10 (the fuel bounds the time, §1.5).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

#[path = "data/facts/harness.rs"]
mod harness;

use dexrs_decompile::Budgets;
use dexrs_deobf::{DeobfOptions, EvalFacts, clean_method};
use dexrs_ir::Fuel;
use dexrs_plugin::StageOutcome;
use harness::{lift, method, with_sources};

#[test]
fn the_budget_grows_with_the_method_up_to_its_cap() {
    let b = Budgets::DEFAULT;
    let base = b.deobf;
    // No growth for an empty method; one more `deobf` per DEOBF_GROWTH instructions and
    // blocks, pro rata.
    assert_eq!(b.deobf_for(0), base);
    assert_eq!(b.deobf_for(1), base + base / Budgets::DEOBF_GROWTH);
    let growth = usize::try_from(Budgets::DEOBF_GROWTH).unwrap();
    assert_eq!(b.deobf_for(growth), 2 * base);
    assert_eq!(b.deobf_for(growth / 2), base + base / 2);
    // AliCrackme_1's k2015.a1.Check.check: 13,373 instructions in 8,188 blocks.
    assert_eq!(b.deobf_for(13_373 + 8_188), base + base * 21_561 / 5_000);
    // The cap, reached at (CAP - 1) * GROWTH and held beyond, whatever the size.
    let cap = base * Budgets::DEOBF_CAP;
    let at_cap = usize::try_from((Budgets::DEOBF_CAP - 1) * Budgets::DEOBF_GROWTH).unwrap();
    assert_eq!(b.deobf_for(at_cap), cap);
    assert!(b.deobf_for(at_cap - 1) < cap);
    for hostile in [at_cap + 1, 1 << 20, 1 << 32, usize::MAX] {
        assert_eq!(b.deobf_for(hostile), cap, "{hostile}");
    }
    // Monotone.
    let mut last = 0;
    for size in (0..200_000).step_by(997) {
        let now = b.deobf_for(size);
        assert!(now >= last, "{size}");
        last = now;
    }
}

#[test]
fn the_budget_follows_the_base_and_never_overflows() {
    // A caller's smaller base scales the whole curve: a budget of 1 stays 1 for any method
    // of fewer than DEOBF_GROWTH instructions and blocks, and a zero base stays zero.
    let one = Budgets {
        deobf: 1,
        ..Budgets::DEFAULT
    };
    assert_eq!(one.deobf_for(0), 1);
    assert_eq!(one.deobf_for(4_999), 1);
    assert_eq!(one.deobf_for(usize::MAX), Budgets::DEOBF_CAP);
    let zero = Budgets {
        deobf: 0,
        ..Budgets::DEFAULT
    };
    assert_eq!(zero.deobf_for(usize::MAX), 0);
    // A hostile base saturates instead of wrapping.
    let huge = Budgets {
        deobf: u64::MAX,
        ..Budgets::DEFAULT
    };
    assert_eq!(huge.deobf_for(0), u64::MAX);
    assert_eq!(huge.deobf_for(usize::MAX), u64::MAX);
}

#[test]
fn the_run_s_total_budget_is_linear_in_the_program_s_size() {
    // Σ deobf_for(n_m) ≤ deobf · methods + deobf / DEOBF_GROWTH · Σ n_m: whatever the sizes,
    // the bound of the whole run grows linearly with the program.
    let b = Budgets::DEFAULT;
    let sizes: Vec<usize> = (0..10_000).map(|k| (k * 7_919) % 150_000).collect();
    let total: u128 = sizes.iter().map(|&n| u128::from(b.deobf_for(n))).sum();
    let methods = sizes.len() as u128;
    let insts: u128 = sizes.iter().map(|&n| n as u128).sum();
    let bound = u128::from(b.deobf) * methods
        + u128::from(b.deobf) * insts / u128::from(Budgets::DEOBF_GROWTH);
    assert!(total <= bound, "{total} > {bound}");
    // And each method stays under the cap.
    assert!(
        sizes
            .iter()
            .all(|&n| b.deobf_for(n) <= b.deobf * Budgets::DEOBF_CAP)
    );
}

/// A smali class with one static method of `blocks` straight-line segments, each a `try`
/// range over a `String` operation with a checked handler (the crackme's shape, one range per
/// instruction), the folded value consumed by `String.length()`.
fn hostile_class(blocks: usize) -> String {
    use std::fmt::Write as _;
    let mut body = String::new();
    for k in 0..blocks {
        let _ = write!(
            body,
            "    :try_start_{k}\n    const-string v0, \"s{k}\"\n    invoke-virtual {{v0}}, Ljava/lang/String;->length()I\n    move-result v1\n    :try_end_{k}\n    .catch Ljava/lang/reflect/InvocationTargetException; {{:try_start_{k} .. :try_end_{k}}} :handler\n    add-int/2addr v2, v1\n"
        );
    }
    format!(
        ".class public Lh/Huge;\n.super Ljava/lang/Object;\n\n.method public static run()I\n    .registers 4\n    const/4 v2, 0x0\n{body}    return v2\n    :handler\n    move-exception v3\n    throw v3\n.end method\n"
    )
}

/// A method past the cap's size runs on the capped budget, and one below it on its own, both
/// cleaned without a panic. It uses a small part of its budget (about 0.1% at the cap): the
/// tests below drive the stage's phases to their depth and relate its fuel to its time.
#[test]
fn hostile_sizes_run_on_the_capped_budget_without_panic() {
    let cap = Budgets::DEFAULT.deobf * Budgets::DEOBF_CAP;
    let at_cap = usize::try_from((Budgets::DEOBF_CAP - 1) * Budgets::DEOBF_GROWTH).unwrap();
    // Six instructions and blocks per segment: 2,000 segments stay below the cap's size,
    // 20,000 (120,004) are past it and run on the cap.
    for blocks in [2_000usize, 20_000] {
        let src = hostile_class(blocks);
        with_sources(&[("Huge.smali".to_owned(), src)], 21, |p| {
            let m = method(p, "Lh/Huge;", "run", "()I");
            let ir = lift(p, m, &mut Fuel::new(500_000_000)).expect("lift");
            let size = ir.insts.len() + ir.blocks.len();
            let budget = Budgets::DEFAULT.deobf_for(size);
            assert!(budget <= cap);
            if blocks == 20_000 {
                assert!(size > at_cap, "{size}");
                assert_eq!(budget, cap);
            } else {
                assert!(size < at_cap && budget < cap, "{size}");
            }
            let opts = DeobfOptions {
                min_sdk: 21,
                ..DeobfOptions::default()
            };
            let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
            let mut fuel = Fuel::new(budget);
            let started = std::time::Instant::now();
            let out = clean_method(p, &EvalFacts::new(), &ir, &opts, &l, &mut fuel);
            let outcome = match &out {
                StageOutcome::Unchanged { .. } => "unchanged",
                StageOutcome::Cleaned { .. } => "cleaned",
                StageOutcome::Refused { .. } => "refused",
                StageOutcome::Fatal(_) => "fatal",
            };
            eprintln!(
                "{blocks} segments: {size} instructions and blocks, budget {budget}, used {}, {outcome} ({} s)",
                budget - fuel.remaining(),
                started.elapsed().as_secs_f64()
            );
            match out {
                StageOutcome::Cleaned { ir: new, .. } => {
                    dexrs_ir::verify_with(&new, p.symbols()).expect("cleaned IR verifies");
                    // Every `length()` folded: the sum is a constant, the calls and their
                    // checked handler gone.
                    assert!(
                        new.insts.len() < ir.insts.len() / 2,
                        "{} of {}",
                        new.insts.len(),
                        ir.insts.len()
                    );
                }
                StageOutcome::Refused { reason, .. } => assert_eq!(reason, "budget"),
                other => panic!("{blocks}: {other:?}"),
            }
        });
    }
}

/// The stack every export worker runs on (rayon's default): a hostile method must be cleaned
/// within it in every profile, or the process aborts.
const WORKER_STACK: usize = 2 << 20;

/// Cleans `class.name()desc` of the program of smali `sources` on a thread with
/// [`WORKER_STACK`] bytes of stack at `min-sdk` 21 with `budget` units of fuel: the outcome's
/// name, the fuel used and the seconds taken. A stack overflow aborts the test binary.
fn clean_on_worker_stack(
    sources: Vec<(String, String)>,
    class: &'static str,
    name: &'static str,
    desc: &'static str,
    budget: u64,
) -> Option<(&'static str, u64, f64)> {
    std::thread::Builder::new()
        .stack_size(WORKER_STACK)
        .spawn(move || {
            with_sources(&sources, 21, |p| {
                let m = method(p, class, name, desc);
                let ir = lift(p, m, &mut Fuel::new(500_000_000)).expect("lift");
                let opts = DeobfOptions {
                    min_sdk: 21,
                    ..DeobfOptions::default()
                };
                let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
                let mut fuel = Fuel::new(budget);
                let started = std::time::Instant::now();
                let out = clean_method(p, &EvalFacts::new(), &ir, &opts, &l, &mut fuel);
                let seconds = started.elapsed().as_secs_f64();
                let outcome = match &out {
                    StageOutcome::Unchanged { .. } => "unchanged",
                    StageOutcome::Cleaned { ir: new, .. } => {
                        dexrs_ir::verify_with(new, p.symbols()).expect("cleaned IR verifies");
                        "cleaned"
                    }
                    StageOutcome::Refused { reason, .. } => {
                        assert_eq!(*reason, "budget", "{name}");
                        "refused"
                    }
                    StageOutcome::Fatal(e) => panic!("{name}: {e:?}"),
                };
                (outcome, budget - fuel.remaining(), seconds)
            })
        })
        .expect("spawn")
        .join()
        .expect("join")
}

/// A class whose `run()V` calls the native `f()V` through one `Method.invoke` per level, each
/// level inside a `try` whose `InvocationTargetException` handler holds the next level: the
/// handlers de-indirection decides before the call that leads to them (§8.2 (6)), nested
/// `levels` deep.
fn nested_handlers_class(levels: usize) -> String {
    use std::fmt::Write as _;
    let mut body = String::new();
    for k in 0..levels {
        let _ = write!(
            body,
            "    const/4 v5, 0x0\n    new-array v5, v5, [Ljava/lang/Object;\n    :try_start_{k}\n    invoke-virtual {{v3, v4, v5}}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;\n    :try_end_{k}\n    .catch Ljava/lang/reflect/InvocationTargetException; {{:try_start_{k} .. :try_end_{k}}} :handler_{k}\n    return-void\n    :handler_{k}\n    move-exception v5\n"
        );
    }
    format!(
        ".class public Lh/H;\n.super Ljava/lang/Object;\n\n.method public static native f()V\n.end method\n\n.method public static run()V\n    .registers 6\n    const-class v0, Lh/H;\n    const-string v1, \"f\"\n    const/4 v2, 0x0\n    new-array v2, v2, [Ljava/lang/Class;\n    invoke-virtual {{v0, v1, v2}}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;\n    move-result-object v3\n    const/4 v4, 0x0\n{body}    return-void\n.end method\n"
    )
}

/// Robustness (§13.2) of de-indirection's handler resolution, which recursed once per nested
/// handler with no bound (plugin run P4c's review: 1,400 levels overflowed a worker's stack in
/// a release build): 10,000 nested reflective handlers are cleaned on a worker's stack. A
/// debug build checks every argument array's slots against the general analysis
/// (`slots.rs`), which walks the whole method once per call: it runs 3,000, whose frames
/// overflow the same stack many times over without the bound.
#[test]
fn nested_reflective_handlers_are_cleaned_on_a_worker_s_stack() {
    let levels = if cfg!(debug_assertions) {
        3_000
    } else {
        10_000
    };
    let src = vec![("H.smali".to_owned(), nested_handlers_class(levels))];
    let Some((outcome, used, seconds)) = clean_on_worker_stack(
        src,
        "Lh/H;",
        "run",
        "()V",
        Budgets::DEFAULT.deobf_for(40_000),
    ) else {
        return;
    };
    eprintln!("{levels} nested handlers: {outcome}, used {used} ({seconds} s)");
}

/// A class whose `run([Object)Object` reads `links` elements down a chain
/// (`aget-object v0, v0, v1` repeated), whose static type each read derives from the last.
fn aget_chain_class(links: usize) -> String {
    let body = "    aget-object v0, v0, v1\n".repeat(links);
    format!(
        ".class public Lh/G;\n.super Ljava/lang/Object;\n\n.method public static run([Ljava/lang/Object;)Ljava/lang/Object;\n    .registers 3\n    move-object v0, p0\n    const/4 v1, 0x0\n{body}    return-object v0\n.end method\n"
    )
}

/// Robustness (§13.2) of the static type of an element read, which recursed once per link of
/// a chain of element reads (40,000 links overflowed a worker's stack before plugin run P4c's
/// fix): such a chain is cleaned on a worker's stack.
#[test]
fn a_long_chain_of_element_reads_is_cleaned_on_a_worker_s_stack() {
    let links = 40_000;
    let src = vec![("G.smali".to_owned(), aget_chain_class(links))];
    let Some((outcome, used, seconds)) = clean_on_worker_stack(
        src,
        "Lh/G;",
        "run",
        "([Ljava/lang/Object;)Ljava/lang/Object;",
        Budgets::DEFAULT.deobf_for(2 * links),
    ) else {
        return;
    };
    eprintln!("{links} element reads: {outcome}, used {used} ({seconds} s)");
}

/// Classes `c.C0` .. `c.C<classes-1>`, each with an empty `static f()V`; `h.Big.touch` calls
/// every one; `h.R.run()I` makes a seeded `Random`, hands it to `touch`, calls `nextInt()` on
/// it `dead` times without reading the results, then `live` times summing them. Each summed
/// call folds by a replay of the slice from the `Random`'s creation, which runs `touch` (and
/// initialises every class) and every call before it.
fn replay_classes(classes: usize, dead: usize, live: usize) -> Vec<(String, String)> {
    use std::fmt::Write as _;
    let mut out = Vec::new();
    for k in 0..classes {
        out.push((
            format!("C{k}.smali"),
            format!(
                ".class public Lc/C{k};\n.super Ljava/lang/Object;\n\n.method public static f()V\n    .registers 0\n    return-void\n.end method\n"
            ),
        ));
    }
    let mut touch = String::new();
    for k in 0..classes {
        let _ = writeln!(touch, "    invoke-static {{}}, Lc/C{k};->f()V");
    }
    out.push((
        "Big.smali".to_owned(),
        format!(
            ".class public Lh/Big;\n.super Ljava/lang/Object;\n\n.method public static touch(Ljava/util/Random;)V\n    .registers 1\n{touch}    return-void\n.end method\n"
        ),
    ));
    let mut run = String::new();
    for _ in 0..dead {
        run.push_str("    invoke-virtual {v0}, Ljava/util/Random;->nextInt()I\n");
    }
    for _ in 0..live {
        run.push_str(
            "    invoke-virtual {v0}, Ljava/util/Random;->nextInt()I\n    move-result v1\n    add-int/2addr v3, v1\n",
        );
    }
    out.push((
        "R.smali".to_owned(),
        format!(
            ".class public Lh/R;\n.super Ljava/lang/Object;\n\n.method public static run()I\n    .registers 4\n    new-instance v0, Ljava/util/Random;\n    const-wide/16 v1, 0x2a\n    invoke-direct {{v0, v1, v2}}, Ljava/util/Random;-><init>(J)V\n    invoke-static {{v0}}, Lh/Big;->touch(Ljava/util/Random;)V\n    const/4 v3, 0x0\n{run}    return v3\n.end method\n"
        ),
    ));
    out
}

/// The budget bounds the replays' time (§1.5): a replay recorded what each call of its slice
/// added to the classes initialised by copying them all before every call, uncharged, so 4,000
/// calls after a helper that initialised 60,000 classes took 33 s where the same fuel takes
/// well under a second (plugin run P4c's review). The time per unit of fuel of a replay of
/// 4,000 calls after a helper that initialises 10,000 classes stays within a small factor of
/// the time per unit of the same replay after a helper that initialises 10 (measured in one
/// process, so that the machine's load affects both alike).
#[test]
fn replay_steps_take_time_in_proportion_to_their_fuel() {
    let measure = |classes: usize| {
        clean_on_worker_stack(
            replay_classes(classes, 4_000, 10),
            "Lh/R;",
            "run",
            "()I",
            Budgets::DEFAULT.deobf_for(20_000),
        )
    };
    let Some((few_outcome, few_used, few_s)) = measure(10) else {
        return;
    };
    let Some((many_outcome, many_used, many_s)) = measure(10_000) else {
        return;
    };
    // Fuel counts far below 2^52: exact as floats.
    let rate = |s: f64, used: u64| s / f64::from(u32::try_from(used.max(1)).unwrap_or(u32::MAX));
    let few_rate = rate(few_s, few_used);
    let many_rate = rate(many_s, many_used);
    eprintln!(
        "4,000 dead calls: after 10 classes {few_outcome}, {few_used} units in {few_s} s ({:.1} ns per unit); after 10,000 classes {many_outcome}, {many_used} units in {many_s} s ({:.1} ns per unit)",
        few_rate * 1e9,
        many_rate * 1e9
    );
    assert_eq!(few_outcome, "cleaned");
    assert_eq!(many_outcome, "cleaned");
    assert!(
        many_rate <= few_rate * 10.0,
        "after 10,000 classes {:.1} ns per unit of fuel, after 10 {:.1}",
        many_rate * 1e9,
        few_rate * 1e9
    );
}
