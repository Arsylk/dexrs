//! Hostile shapes for the reflective resolution (`docs/DEOBF.md` §8.1) and the facts' scan
//! and merge (§1.3, §4.3, §4.6): inputs whose work once grew much faster than the fuel
//! charged for it (an exponential walk, a fourth-power fan-out, a nest re-read per class, a
//! queue filled before its bound, a merge quadratic in classes times write sets). Each test
//! checks that the fuel charged grows with the input as the work does, so the budgets of
//! §1.3 bound the time, and that the run ends far inside a wall-clock bound the old shapes
//! overran by minutes (the bounds are generous: the machine is shared and the tests may run
//! unoptimised). The smali programs are assembled with the jadx distribution's `smali` jar;
//! the tests skip, saying why, without it or `java`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use dexrs_deobf::reflect::{self, LookupScope, ReflectRefusal, find_field};
use dexrs_ir::Fuel;
use dexrs_model::Program;
use dexrs_plugin::WireValue;

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

const STRICT: &[&str] = &["string-decrypt.trust-statics=false"];

/// The wall-clock bound of one hostile run; the shapes it guards took minutes or ran out of
/// memory before they were charged.
const WALL: Duration = Duration::from_secs(60);

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `f` over the program of `sources` (API 26), or `None` (with the reason printed) when the
/// sources cannot be assembled here.
fn with_program<R>(sources: &[(String, String)], f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let out = with_sources(sources, 26, f);
    if out.is_none() {
        eprintln!("skipped: the smali sources could not be assembled (no smali jar or java)");
    }
    out
}

/// `q.P`: `<clinit>` stores an `int[2]`, calls `System.gc()` (an inexact call, after which a
/// read is late), then reads `A[i]` where `i` is `0` doubled `n` times (`add-int v0, v0,
/// v0`): every doubling uses one value twice.
fn doubling_index(n: usize) -> Vec<(String, String)> {
    let mut adds = String::new();
    for _ in 0..n {
        adds.push_str("    add-int v0, v0, v0\n");
    }
    vec![(
        "P.smali".to_owned(),
        format!(
            ".class public final Lq/P;\n.super Ljava/lang/Object;\n\
             .field static A:[I\n.field static R:I\n\
             .method static constructor <clinit>()V\n    .registers 3\n\
             const/4 v0, 0x2\n    new-array v1, v0, [I\n    sput-object v1, Lq/P;->A:[I\n\
             invoke-static {{}}, Ljava/lang/System;->gc()V\n    const/4 v0, 0x0\n\
             {adds}    sget-object v1, Lq/P;->A:[I\n    aget v2, v1, v0\n\
             sput v2, Lq/P;->R:I\n    return-void\n.end method\n"
        ),
    )]
}

#[test]
fn a_doubling_index_after_an_inexact_call_is_walked_once_per_value() {
    let run = |n: usize| {
        with_program(&doubling_index(n), |p| {
            let start = Instant::now();
            let fuel = scan_fuel(p, "Lq/P;");
            let f = facts(p);
            let clinit = method(p, "Lq/P;", "<clinit>", "()V");
            let reads: Vec<WireValue> = f
                .clinit_reads()
                .filter(|((m, _), _)| *m == clinit)
                .map(|(_, v)| v.clone())
                .collect();
            (fuel, start.elapsed(), reads)
        })
    };
    let Some((small, _, _)) = run(8) else { return };
    // 30 doublings: 2^31 paths through the index's definitions, 31 values.
    let (large, took, reads) = run(30).unwrap();
    eprintln!("doubling index: scan fuel {small} at 8, {large} at 30 ({took:?})");
    assert!(took < WALL, "30 doublings took {took:?}");
    // Each doubling adds an instruction to lift and scan and one value to the walk: the
    // fuel grows linearly with the doublings.
    assert!(
        large <= small + 22 * 64,
        "scan fuel {small} at 8 doublings, {large} at 30"
    );
    // The index is pure (constants and arithmetic), so the late read of A[0] is recorded.
    assert!(reads.contains(&WireValue::Int(0)), "{reads:?}");
}

/// `z.L`: `F = L.class.getDeclaredField("V")` in `<clinit>`, then `stores - 1` times
/// `F = F` (every store in the prefix, so F stays a holder candidate); `w()` writes through
/// F with `setInt`.
fn self_storing_holder(stores: usize) -> Vec<(String, String)> {
    let mut again = String::new();
    for _ in 1..stores {
        again.push_str(
            "    sget-object v0, Lz/L;->F:Ljava/lang/reflect/Field;\n\
             sput-object v0, Lz/L;->F:Ljava/lang/reflect/Field;\n",
        );
    }
    vec![(
        "L.smali".to_owned(),
        format!(
            ".class public final Lz/L;\n.super Ljava/lang/Object;\n\
             .field static F:Ljava/lang/reflect/Field;\n.field static V:I\n.field static Q:I\n\
             .method static constructor <clinit>()V\n    .registers 2\n\
             const-class v0, Lz/L;\n    const-string v1, \"V\"\n\
             invoke-virtual {{v0, v1}}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
             move-result-object v0\n    sput-object v0, Lz/L;->F:Ljava/lang/reflect/Field;\n\
             {again}    const/4 v1, 0x1\n    sput v1, Lz/L;->V:I\n    sput v1, Lz/L;->Q:I\n\
             return-void\n.end method\n\
             .method public static w()V\n    .registers 3\n\
             sget-object v0, Lz/L;->F:Ljava/lang/reflect/Field;\n\
             const/4 v1, 0x0\n    const/4 v2, 0x2\n\
             invoke-virtual {{v0, v1, v2}}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V\n\
             return-void\n.end method\n"
        ),
    )]
}

#[test]
fn a_holder_storing_itself_resolves_each_of_its_values_once() {
    let run = |stores: usize| {
        with_program(&self_storing_holder(stores), |p| {
            let start = Instant::now();
            let (f, fuel) = facts_merged_with(p, PLAN_FUEL);
            let took = start.elapsed();
            assert!(!f.exhausted(), "{stores} stores");
            // The write reaches V through the holder; F's own value read back past the
            // holder depth is the write's fallback, so the write stays unresolved (every
            // instance field, and every static only under rule (a): Q is kept here).
            assert_eq!(value(&f, p, "Lz/L;", "V", "I"), None, "{stores} stores");
            assert_eq!(
                value(&f, p, "Lz/L;", "Q", "I"),
                Some(&WireValue::Int(1)),
                "{stores} stores"
            );
            assert_eq!(f.unresolved_writes().len(), 1, "{stores} stores");
            for opts in [STRICT, &[][..]] {
                let g = facts_with(p, opts, 2);
                assert_eq!(value(&g, p, "Lz/L;", "V", "I"), None, "{opts:?}");
            }
            (fuel, took)
        })
    };
    let Some((small, _)) = run(60) else { return };
    // 200 stores: 199^4 leaves per resolution of the write before the leaves were cached.
    let (large, took) = run(200).unwrap();
    eprintln!("self-storing holder: merge fuel {small} at 60 stores, {large} at 200 ({took:?})");
    assert!(took < WALL, "200 stores took {took:?}");
    assert!(
        large * 10 <= small * 45,
        "merge fuel {small} at 60 stores, {large} at 200: not linear"
    );
}

/// A chain `D0 <- D1 <- ... <- D{n-1}` whose top class declares `public int f`: with
/// `nested`, every `Dk` is a public static member class of `E0`, and `E0` .. `E62` each a
/// public member of the next, inside the package-private `E63`, so no `Dk` is public; else
/// every `Dk` is a top-level public class.
fn nested_chain(n: usize, nested: bool) -> Vec<(String, String)> {
    let mut src = Vec::new();
    let enclose = |src: &mut String, outer: &str, name: &str| {
        write!(
            src,
            ".annotation system Ldalvik/annotation/EnclosingClass;\n    value = L{outer};\n\
             .end annotation\n\
             .annotation system Ldalvik/annotation/InnerClass;\n    accessFlags = 0x9\n\
             name = \"{name}\"\n.end annotation\n"
        )
        .unwrap();
    };
    for k in 0..n {
        let sup = if k + 1 == n {
            "Ljava/lang/Object;".to_owned()
        } else {
            format!("Ln/D{};", k + 1)
        };
        let mut s = format!(".class public Ln/D{k};\n.super {sup}\n");
        if nested {
            enclose(&mut s, "n/E0", &format!("D{k}"));
        }
        if k + 1 == n {
            s.push_str(".field public f:I\n");
        }
        src.push((format!("D{k}.smali"), s));
    }
    if nested {
        for e in 0..64 {
            let mut s = if e == 63 {
                ".class Ln/E63;\n.super Ljava/lang/Object;\n".to_owned()
            } else {
                format!(".class public Ln/E{e};\n.super Ljava/lang/Object;\n")
            };
            if e < 63 {
                enclose(&mut s, &format!("n/E{}", e + 1), &format!("E{e}"));
            }
            src.push((format!("E{e}.smali"), s));
        }
    }
    src
}

#[test]
fn re_homing_reads_each_class_declaration_of_a_lookup_once_and_charges_it() {
    const N: usize = 300;
    let lookup = |nested: bool| {
        with_program(&nested_chain(N, nested), |p| {
            let start = Instant::now();
            let mut fuel = Fuel::new(u64::MAX);
            let f = find_field(p, "Ln/D0;", &units("f"), LookupScope::Public, &mut fuel).unwrap();
            let used = u64::MAX - fuel.remaining();
            let top = dexrs_deobf::reflect::class_of_desc(p, &format!("Ln/D{};", N - 1))
                .unwrap()
                .ty
                .unwrap();
            assert_eq!(f.declaring, top);
            (used, f.home == top, start.elapsed())
        })
    };
    let Some((flat, flat_home_top, _)) = lookup(false) else {
        return;
    };
    let (deep, deep_home_top, took) = lookup(true).unwrap();
    eprintln!("re-homing: lookup fuel {flat} flat, {deep} nested ({took:?})");
    assert!(took < WALL, "{took:?}");
    // Flat: the declaring class is public, one declaration read. Nested: no class of the
    // chain is public, so every one is read, and the nest above them once (64 classes).
    assert!(flat_home_top);
    assert!(!deep_home_top, "no class of the nested chain is public");
    let extra = deep.saturating_sub(flat);
    assert!(
        extra >= N as u64,
        "the nested lookup charged {extra} more than the flat one: declarations uncharged"
    );
    assert!(
        extra <= 2 * N as u64 + 128,
        "the nested lookup charged {extra} more than the flat one: the nest re-read per class"
    );
}

#[test]
fn superinterfaces_stop_at_their_bound_while_queued_and_charge_each_entry() {
    // 100 classes in a chain, each listing the same 400 interfaces (none defined): 40,000
    // interface-list entries, past the 8 * WALK_LIMIT bound.
    let mut ifaces = String::new();
    for i in 0..400 {
        writeln!(ifaces, ".implements Lx/I{i};").unwrap();
    }
    let mut src = Vec::new();
    for k in 0..100 {
        let sup = if k == 99 {
            "Ljava/lang/Object;".to_owned()
        } else {
            format!("Lh/K{};", k + 1)
        };
        src.push((
            format!("K{k}.smali"),
            format!(".class public Lh/K{k};\n.super {sup}\n{ifaces}"),
        ));
    }
    with_program(&src, |p| {
        let bound = 8 * reflect::WALK_LIMIT as u64;
        let start = Instant::now();
        let mut fuel = Fuel::new(u64::MAX);
        assert_eq!(
            find_field(p, "Lh/K0;", &units("x"), LookupScope::Public, &mut fuel),
            Err(ReflectRefusal::Hierarchy)
        );
        let used = u64::MAX - fuel.remaining();
        eprintln!("superinterfaces: charged {used} ({:?})", start.elapsed());
        assert!(start.elapsed() < WALL);
        assert!(
            (bound..=bound + 1_000).contains(&used),
            "charged {used} for {bound} entries"
        );
        // A budget that covers the chain but not the entries runs out while queueing.
        assert_eq!(
            find_method(p, "Lh/K0;", "x", &mut Fuel::new(5_000)),
            Err(ReflectRefusal::Budget)
        );
    });
}

fn find_method(
    p: &Program<'_>,
    class: &str,
    name: &str,
    fuel: &mut Fuel,
) -> Result<dexrs_deobf::reflect::ReflectMethod, ReflectRefusal> {
    reflect::find_method(p, class, &units(name), &[], LookupScope::Public, fuel)
}

/// `n` classes `u.Mk`, each with `public int a`, `static int S = 3` set in `<clinit>`, and
/// `static w(Unsafe, Mk, long)` calling `putInt(p1, p2, 1)`: an `Unsafe` write whose offset
/// does not resolve, of the `int` instance fields of `Mk`'s classes.
fn unsafe_classes(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|k| {
            (
                format!("M{k}.smali"),
                format!(
                    ".class public final Lu/M{k};\n.super Ljava/lang/Object;\n\
                     .field public a:I\n.field static S:I\n\
                     .method static constructor <clinit>()V\n    .registers 1\n\
                     const/4 v0, 0x3\n    sput v0, Lu/M{k};->S:I\n    return-void\n.end method\n\
                     .method public static w(Lsun/misc/Unsafe;Lu/M{k};J)V\n    .registers 5\n\
                     const/4 v0, 0x1\n\
                     invoke-virtual {{p0, p1, p2, p3, v0}}, Lsun/misc/Unsafe;->putInt(Ljava/lang/Object;JI)V\n\
                     return-void\n.end method\n"
                ),
            )
        })
        .collect()
}

#[test]
fn the_merge_finds_a_class_s_write_sets_without_testing_every_set() {
    let run = |n: usize| {
        with_program(&unsafe_classes(n), |p| {
            let start = Instant::now();
            let (f, fuel) = facts_merged_with(p, PLAN_FUEL);
            let took = start.elapsed();
            assert!(!f.exhausted(), "{n} classes");
            // The writes reach instance fields only (P18; the program names no
            // staticFieldOffset): every S is recorded, every write unresolved.
            for k in [0, n / 2, n - 1] {
                assert_eq!(
                    value(&f, p, &format!("Lu/M{k};"), "S", "I"),
                    Some(&WireValue::Int(3)),
                    "{n} classes: M{k}"
                );
            }
            assert_eq!(f.unresolved_writes().len(), n);
            (fuel, took)
        })
    };
    let Some((small, _)) = run(250) else { return };
    let (large, took) = run(1000).unwrap();
    eprintln!("unsafe writes: merge fuel {small} at 250 classes, {large} at 1,000 ({took:?})");
    assert!(took < WALL, "{took:?}");
    // Four times the classes and the writes: about four times the fuel, not sixteen.
    assert!(
        large <= small * 5,
        "merge fuel {small} at 250 classes, {large} at 1,000: not linear"
    );
}
