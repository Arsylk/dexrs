//! Junk and parity-only statics (`docs/DEOBF.md` §4.8, §10.3): the port of the plugin's
//! `JunkStaticScan` and the whole-program fixpoint, one test per rule, positive and
//! negative, over smali programs (`tests/data/junk`, assembled with the jadx distribution's
//! `smali` jar; the tests skip, saying why, without it or `java`) and the opaque fixture
//! (`fixtures/dex/deobf-opaque*`, its negative sites `observedCounter` and `brokenParity`);
//! the evaluator's reads and skipped stores; determinism at 1 and 16 threads; hostile sizes
//! against fuel.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::path::Path;
use std::sync::OnceLock;

use dexrs_deobf::{
    CallArg, DeobfOptions, EvalCx, EvalFacts, Evaluator, Returned, RootCall, StaticKind, TrustRule,
    merge_scans,
};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Program};
use dexrs_plugin::WireValue;

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

/// The assembled program of `tests/data/junk/<dir>`, once per directory and test binary.
fn junk_dex(dir: &'static str) -> Option<&'static [u8]> {
    static MAIN: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static REFL: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static EARLY: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let cell = match dir {
        "main" => &MAIN,
        "refl" => &REFL,
        _ => &EARLY,
    };
    cell.get_or_init(|| {
        assemble_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/data/junk")
                .join(dir),
            26,
        )
    })
    .as_deref()
}

fn with_junk<R>(dir: &'static str, f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    Some(with_dex(junk_dex(dir)?, f))
}

fn kind(f: &EvalFacts, p: &Program<'_>, class: &str, name: &str) -> Option<StaticKind> {
    f.static_kind(field(p, class, name, "I"))
}

/// Calls static `class.name(desc)` with `args` over `facts`.
fn call(
    p: &Program<'_>,
    facts: &EvalFacts,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<WireValue>,
) -> dexrs_deobf::CallOutcome {
    let opts = DeobfOptions::from_plugin(&options(&[]));
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    let mut ev = Evaluator::new(EvalCx {
        program: p,
        facts,
        opts: &opts,
        lift: &l,
    });
    let m = method(p, class, name, desc);
    ev.call(
        &RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: args.into_iter().map(CallArg::new).collect(),
        },
        &mut Fuel::new(10_000_000),
    )
}

#[test]
fn counters_threaded_through_a_decoder_are_parity_only_with_their_parities() {
    with_junk("main", |p| {
        let f = facts(p);
        let c = "Lj/Ctr;";
        // $b is parity-tested and stays odd; $a feeds $b, so it is not junk, and stays even.
        assert_eq!(kind(&f, p, c, "$b"), Some(StaticKind::Parity(true)));
        assert_eq!(kind(&f, p, c, "$a"), Some(StaticKind::Parity(false)));
        // $c and $d are never tested and flow only into each other: junk (their stores have no
        // single parity: % 7 keeps none).
        assert_eq!(kind(&f, p, c, "$c"), Some(StaticKind::Junk));
        assert_eq!(kind(&f, p, c, "$d"), Some(StaticKind::Junk));
        // A loop-carried counter whose phi joins both parities: junk, never parity-proven.
        assert_eq!(kind(&f, p, c, "$l"), Some(StaticKind::Junk));
        // With trust-statics none of them rests on the assumption (no unresolved write).
        assert_eq!(f.kind_trust(field(p, c, "$b", "I")), None);
        assert_eq!(f.static_kinds().len(), 5);
    });
}

#[test]
fn observed_broken_public_and_flowing_statics_are_not_classified() {
    with_junk("main", |p| {
        let f = facts(p);
        let c = "Lj/Peek;";
        for (name, why) in [
            ("$e", "returned"),
            ("$f", "a divisor"),
            ("$g", "an even store into an odd parity-tested static"),
            ("$h", "not private"),
            ("$i", "a call argument"),
            ("$k", "flows into an observed static"),
            ("$m", "compared with another value"),
            ("$n", "an array index"),
        ] {
            assert_eq!(kind(&f, p, c, name), None, "{name}: {why}");
        }
    });
}

#[test]
fn a_clinit_store_replaces_the_initial_parity_only_when_no_read_can_see_the_default() {
    with_junk("early", |p| {
        let f = facts(p);
        // Late: <clinit>'s first store (1) is the parity every read sees.
        assert_eq!(
            kind(&f, p, "Lj/Late;", "$q"),
            Some(StaticKind::Parity(true))
        );
        // Early: r() may run during the initialisation (from the superclass's <clinit>) and
        // read the default 0 before that store: no invariant, not classified.
        assert_eq!(kind(&f, p, "Lj/Early;", "$o"), None);
        assert_eq!(f.static_kinds().len(), 2);
    });
}

#[test]
fn a_static_with_a_recorded_value_keeps_it_and_the_counters_it_feeds_keep_their_proofs() {
    with_junk("early", |p| {
        let f = facts(p);
        let c = "Lj/Konst;";
        // K is parity-only and odd, but its value is recorded: not classified.
        let k = field(p, c, "K", "I");
        assert_eq!(f.static_kind(k), None);
        assert_eq!(f.static_fact(k).map(|x| &x.value), Some(&WireValue::Int(3)));
        // $c = $c + K + 1 stays odd, which the fixpoint proves with K's parity.
        assert_eq!(kind(&f, p, c, "$c"), Some(StaticKind::Parity(true)));
    });
}

#[test]
fn the_evaluator_decides_a_parity_test_and_skips_a_junk_store() {
    with_junk("main", |p| {
        let f = facts(p);
        let c = "Lj/Ctr;";
        // $b & 1 is 1: the parity alone decides the branch.
        let out = call(p, &f, c, "parity", "(I)I", vec![WireValue::Int(5)]);
        assert_eq!(
            out.result,
            Ok(Returned::Value {
                value: WireValue::Int(12),
                provenance: dexrs_deobf::Provenance::NotArray,
            })
        );
        assert!(!out.effects.stores);
        // A store into a junk static is skipped, and the path is marked as storing (§7.2: the
        // cleaned IR keeps the store and the call).
        let out = call(p, &f, c, "bump", "(I)I", vec![WireValue::Int(5)]);
        assert_eq!(
            out.result,
            Ok(Returned::Value {
                value: WireValue::Int(7),
                provenance: dexrs_deobf::Provenance::NotArray,
            })
        );
        assert!(out.effects.stores);
        // Without the facts both refuse: the statics have no recorded value.
        let none = EvalFacts::new();
        assert!(
            call(p, &none, c, "parity", "(I)I", vec![WireValue::Int(5)])
                .result
                .is_err()
        );
        assert!(
            call(p, &none, c, "bump", "(I)I", vec![WireValue::Int(5)])
                .result
                .is_err()
        );
    });
}

#[test]
fn reflective_writes_exclude_a_static_and_unresolved_ones_rest_on_trust_statics() {
    with_junk("refl", |p| {
        let c = "Lj/Refl;";
        // A resolved Field.setInt of $r: excluded under every rule.
        let trusting = facts(p);
        assert_eq!(kind(&trusting, p, c, "$r"), None);
        // An unresolved Field.setInt may denote $s only under the strict rules: with
        // trust-statics it is junk, and the classification rests on rule (a).
        assert_eq!(kind(&trusting, p, c, "$s"), Some(StaticKind::Junk));
        assert_eq!(
            trusting.kind_trust(field(p, c, "$s", "I")),
            Some(TrustRule::Writes)
        );
        let strict = facts_with(p, &["string-decrypt.trust-statics=false"], 2);
        assert_eq!(kind(&strict, p, c, "$s"), None);
        assert_eq!(kind(&strict, p, c, "$r"), None);
    });
}

#[test]
fn the_opaque_fixture_counters_and_its_negative_sites() {
    let path = fixture("deobf-opaque.dex");
    if !path.is_file() {
        eprintln!("skipped: no {}", path.display());
        return;
    }
    with_program(&path, |p| {
        let f = facts(p);
        let g = "Lop/Guarded;";
        // $11 is odd and $10 even at every read (every update adds an odd constant).
        assert_eq!(kind(&f, p, g, "$11"), Some(StaticKind::Parity(true)));
        assert_eq!(kind(&f, p, g, "$10"), Some(StaticKind::Parity(false)));
        // observedCounter: peek() hands $12 out. brokenParity: bump() stores an even value
        // into the odd $21, and $20 is computed from $21.
        assert_eq!(kind(&f, p, g, "$12"), None);
        assert_eq!(kind(&f, p, g, "$21"), None);
        assert_eq!(kind(&f, p, g, "$20"), None);
    });
}

#[test]
fn every_variant_of_every_deobf_fixture_scans_and_classifies_deterministically() {
    for set in [
        "opaque",
        "crypto",
        "overhaul",
        "scratch",
        "seedpool",
        "stringfog",
        "trust",
    ] {
        for v in ["", ".release", ".r8"] {
            let path = fixture(&format!("deobf-{set}{v}.dex"));
            if !path.is_file() {
                continue;
            }
            with_program(&path, |p| {
                let one = facts_with(p, &[], 1);
                let many = facts_with(p, &[], 16);
                assert_eq!(one, many, "{}: facts at 1 and 16 threads", path.display());
                // Every classified static is a private static of the program.
                for (fid, _) in one.static_kinds() {
                    let (c, k) = p.resolve_field_def(fid).expect("program field");
                    let fd = p.get_class_by_id(c).expect("class").fields[k];
                    assert!(fd.is_static && fd.access.is_private(), "{fid:?}");
                }
            });
        }
    }
}

#[test]
fn the_classification_is_the_same_at_1_and_16_threads_and_subset_on_a_short_budget() {
    with_junk("main", |p| {
        let one = facts_with(p, &[], 1);
        let many = facts_with(p, &[], 16);
        assert_eq!(one, many);
        // A merge that runs out records no kind (§1.3); a short one never more than the full.
        for budget in [0u64, 1, 100, 1_000, 10_000, 100_000] {
            let (low, _) = facts_merged_with(p, budget);
            assert_subset(&low, &one, &format!("merge budget {budget}"));
        }
        // A scan that runs out leaves its class unscanned: no static is classified (§4.1).
        let low = with_cx(p, &[], |cx| {
            let s = scans(p, cx, 2, 50);
            merge_scans(p, s, cx, &mut Fuel::new(PLAN_FUEL))
        });
        assert_eq!(low.static_kinds().len(), 0);
    });
}

/// A smali method of `n` blocks, each reading and storing a counter and testing its parity:
/// the fixpoint's work grows with the method, and fuel bounds it.
fn hostile_sources(n: usize) -> Vec<(String, String)> {
    use std::fmt::Write as _;
    let mut m = String::new();
    m.push_str(".class public final Lh/Big;\n.super Ljava/lang/Object;\n");
    m.push_str(".field private static $a:I\n.field private static $b:I\n");
    m.push_str(".method public static run(I)I\n    .registers 4\n    const/4 v2, 0x0\n");
    for k in 0..n {
        let _ = write!(
            m,
            "    sget v0, Lh/Big;->$a:I\n    add-int/lit8 v0, v0, 0x2\n    sput v0, Lh/Big;->$b:I\n    rem-int/lit8 v1, v0, 0x2\n    if-eqz v1, :l{k}\n    add-int/lit8 v2, v2, 0x1\n    :l{k}\n    sget v0, Lh/Big;->$b:I\n    sput v0, Lh/Big;->$a:I\n"
        );
    }
    m.push_str("    return v2\n.end method\n");
    vec![("Big.smali".to_owned(), m)]
}

#[test]
fn hostile_sizes_are_bounded_by_fuel() {
    let src = hostile_sources(2_000);
    let _ = with_sources(&src, 26, |p| {
        let full = facts(p);
        // Both counters are parity-tested, start even and only ever store even values.
        let a = field(p, "Lh/Big;", "$a", "I");
        assert_eq!(full.static_kind(a), Some(StaticKind::Parity(false)));
        // The class's scan charges per instruction visited: a small budget leaves the class
        // unscanned, and no static is classified; never a panic.
        for budget in [10u64, 1_000, 20_000, 100_000] {
            let low = with_cx(p, &[], |cx| {
                let s = scans(p, cx, 1, budget);
                merge_scans(p, s, cx, &mut Fuel::new(PLAN_FUEL))
            });
            assert_subset(&low, &full, &format!("scan budget {budget}"));
        }
    });
}

/// A smali class `name` (a descriptor) of the given body, extending `Object`.
fn class_src(name: &str, body: &str) -> (String, String) {
    let file = format!(
        "{}.smali",
        name.trim_start_matches('L')
            .trim_end_matches(';')
            .replace('/', "_")
    );
    (
        file,
        format!(".class public {name}\n.super Ljava/lang/Object;\n{body}"),
    )
}

/// The counter class `Lw/C;`: `$s`, `$t` and `$u` each bumped by 2 and never observed (junk
/// without anything else).
fn counter_class() -> (String, String) {
    use std::fmt::Write as _;
    let mut body = String::from(
        ".field private static $s:I\n.field private static $t:I\n.field private static $u:I\n",
    );
    for f in ["$s", "$t", "$u"] {
        let _ = write!(
            body,
            ".method public static step{n}()V\n    .registers 1\n    sget v0, Lw/C;->{f}:I\n    \
             add-int/lit8 v0, v0, 0x2\n    sput v0, Lw/C;->{f}:I\n    return-void\n.end method\n",
            n = f.trim_start_matches('$'),
        );
    }
    class_src("Lw/C;", &body)
}

#[test]
fn writes_the_dataflow_does_not_track_exclude_a_static_as_section_4_3_says() {
    // Unresolved Unsafe, VarHandle and updater writes (§4.3's bullets): with the strict rules
    // a VarHandle write reaches every non-final static, an Unsafe or updater write while
    // §3.6 P18 is unconfirmed; with trust-statics (rule (a)) none does, and the
    // classification rests on rule (a).
    let cases = [
        (
            "Unsafe.putInt",
            "Lsun/misc/Unsafe;",
            6,
            "    const/4 v0, 0x0\n    const-wide/16 v1, 0x8\n    const/16 v3, 0x9\n    \
             invoke-virtual {p0, v0, v1, v2, v3}, Lsun/misc/Unsafe;->putInt(Ljava/lang/Object;JI)V\n",
        ),
        (
            "VarHandle.set",
            "Ljava/lang/invoke/VarHandle;",
            2,
            "    const/16 v0, 0x9\n    \
             invoke-polymorphic {p0, v0}, Ljava/lang/invoke/VarHandle;->set([Ljava/lang/Object;)V, (I)V\n",
        ),
        (
            "AtomicIntegerFieldUpdater.set",
            "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;",
            3,
            "    const/4 v0, 0x0\n    const/16 v1, 0x9\n    \
             invoke-virtual {p0, v0, v1}, Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;->set(Ljava/lang/Object;I)V\n",
        ),
    ];
    for (what, param, regs, write) in cases {
        let src = vec![
            counter_class(),
            class_src(
                "Lw/W;",
                &format!(
                    ".method public static poke({param})V\n    .registers {regs}\n{write}    \
                     return-void\n.end method\n"
                ),
            ),
        ];
        let _ = with_sources(&src, 26, |p| {
            let strict = facts_with(p, &["string-decrypt.trust-statics=false"], 2);
            let trusting = facts(p);
            let s = field(p, "Lw/C;", "$s", "I");
            let reaches = what == "VarHandle.set" || !dexrs_deobf::platform::p18_holds(21);
            if reaches {
                assert_eq!(strict.static_kind(s), None, "{what}: strict");
            } else {
                assert_eq!(
                    strict.static_kind(s),
                    Some(StaticKind::Junk),
                    "{what}: strict"
                );
            }
            assert_eq!(trusting.static_kind(s), Some(StaticKind::Junk), "{what}");
            let rests = if reaches {
                Some(TrustRule::Writes)
            } else {
                None
            };
            assert_eq!(trusting.kind_trust(s), rests, "{what}");
        });
    }
}

#[test]
fn method_handles_and_reflective_lookups_exclude_a_static_under_every_rule() {
    // $s: a `const-method-handle` names it (a method-handle write, §4.3); $t: a resolved
    // `findStaticSetter` (a method-handle write found at run time); $u: a resolved
    // `getDeclaredField` (a lookup whose `Field.get*` observes it where the dataflow cannot
    // see, §4.4). The control: the same counters without them are junk.
    let src = vec![
        counter_class(),
        class_src(
            "Lw/H;",
            ".method public static mk()Ljava/lang/invoke/MethodHandle;\n    .registers 1\n    \
             const-method-handle v0, static-put@Lw/C;->$s:I\n    return-object v0\n.end method\n\
             .method public static set()Ljava/lang/invoke/MethodHandle;\n    .registers 4\n    \
             invoke-static {}, Ljava/lang/invoke/MethodHandles;->lookup()Ljava/lang/invoke/MethodHandles$Lookup;\n    \
             move-result-object v0\n    const-class v1, Lw/C;\n    const-string v2, \"$t\"\n    \
             sget-object v3, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;\n    \
             invoke-virtual {v0, v1, v2, v3}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticSetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;\n    \
             move-result-object v0\n    return-object v0\n.end method\n\
             .method public static look()Ljava/lang/reflect/Field;\n    .registers 2\n    \
             const-class v0, Lw/C;\n    const-string v1, \"$u\"\n    \
             invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n    \
             move-result-object v0\n    return-object v0\n.end method\n",
        ),
    ];
    let _ = with_sources(&src, 28, |p| {
        let strict = facts_with(p, &["string-decrypt.trust-statics=false"], 2);
        let trusting = facts(p);
        for name in ["$s", "$t", "$u"] {
            assert_eq!(kind(&strict, p, "Lw/C;", name), None, "{name}: strict");
            assert_eq!(kind(&trusting, p, "Lw/C;", name), None, "{name}");
        }
    });
    let _ = with_sources(&[counter_class()], 28, |p| {
        let f = facts(p);
        for name in ["$s", "$t", "$u"] {
            assert_eq!(kind(&f, p, "Lw/C;", name), Some(StaticKind::Junk), "{name}");
        }
    });
}

#[test]
fn a_value_reaching_a_handler_along_an_exception_edge_is_followed() {
    // In ex(), v0 holds $x's value when the division throws; the handler returns it, so $x
    // is observed. In quiet(), the handler returns a constant: $y stays junk.
    let body = |name: &str, f: &str, handler: &str| {
        format!(
            ".method public static {name}(I)I\n    .registers 3\n    sget v0, Lw/E;->{f}:I\n    \
             :try_start\n    div-int v1, p0, p0\n    const/4 v0, 0x0\n    :try_end\n    \
             .catch Ljava/lang/ArithmeticException; {{:try_start .. :try_end}} :handler\n    \
             add-int/2addr v1, v0\n    return v1\n    :handler\n{handler}.end method\n\
             .method public static bump{name}()V\n    .registers 1\n    sget v0, Lw/E;->{f}:I\n    \
             add-int/lit8 v0, v0, 0x2\n    sput v0, Lw/E;->{f}:I\n    return-void\n.end method\n"
        )
    };
    let mut src = String::from(".field private static $x:I\n.field private static $y:I\n");
    src.push_str(&body("ex", "$x", "    return v0\n"));
    src.push_str(&body("quiet", "$y", "    const/4 v0, 0x1\n    return v0\n"));
    let _ = with_sources(&[class_src("Lw/E;", &src)], 26, |p| {
        let f = facts(p);
        assert_eq!(kind(&f, p, "Lw/E;", "$x"), None, "returned by the handler");
        assert_eq!(kind(&f, p, "Lw/E;", "$y"), Some(StaticKind::Junk));
    });
}

#[test]
fn a_method_past_the_instruction_bound_observes_every_static_it_reads() {
    use std::fmt::Write as _;
    // big() reads $z, does 60,001 additions and stores it back: past
    // `JunkStaticScan.MAX_INSNS` it is not analysed, so its read observes $z. small() does
    // the same to $w with a hundred additions: junk.
    let method = |name: &str, f: &str, n: usize| {
        let mut m = format!(
            ".method public static {name}()V\n    .registers 1\n    sget v0, Lw/B;->{f}:I\n"
        );
        for _ in 0..n {
            m.push_str("    add-int/lit8 v0, v0, 0x2\n");
        }
        let _ = write!(
            m,
            "    sput v0, Lw/B;->{f}:I\n    return-void\n.end method\n"
        );
        m
    };
    let mut src = String::from(".field private static $z:I\n.field private static $w:I\n");
    src.push_str(&method("big", "$z", 60_001));
    src.push_str(&method("small", "$w", 100));
    let _ = with_sources(&[class_src("Lw/B;", &src)], 26, |p| {
        let f = facts(p);
        assert_eq!(kind(&f, p, "Lw/B;", "$z"), None, "past the bound");
        assert_eq!(kind(&f, p, "Lw/B;", "$w"), Some(StaticKind::Junk));
    });
}

/// `Lw/S;` with `n` private counters `$c<k>`, each bumped by 2 in its own method, and
/// `run()`, which adds them all up into the private `$sum`.
fn summed(n: usize) -> (String, String) {
    use std::fmt::Write as _;
    let mut body = String::from(".field private static $sum:I\n");
    for k in 0..n {
        let _ = write!(
            body,
            ".field private static $c{k}:I\n\
             .method public static step{k}()V\n    .registers 1\n    sget v0, Lw/S;->$c{k}:I\n    \
             add-int/lit8 v0, v0, 0x2\n    sput v0, Lw/S;->$c{k}:I\n    return-void\n.end method\n"
        );
    }
    body.push_str(".method public static run()V\n    .registers 2\n    const/4 v0, 0x0\n");
    for k in 0..n {
        let _ = write!(
            body,
            "    sget v1, Lw/S;->$c{k}:I\n    add-int/2addr v0, v1\n"
        );
    }
    body.push_str("    sput v0, Lw/S;->$sum:I\n    return-void\n.end method\n");
    class_src("Lw/S;", &body)
}

#[test]
fn a_value_summing_too_many_statics_is_not_analysed() {
    // Below the taint bound, the counters and their sum only feed each other: junk.
    let _ = with_sources(&[summed(10)], 26, |p| {
        let f = facts(p);
        assert_eq!(kind(&f, p, "Lw/S;", "$c0"), Some(StaticKind::Junk));
        assert_eq!(kind(&f, p, "Lw/S;", "$c9"), Some(StaticKind::Junk));
        assert_eq!(kind(&f, p, "Lw/S;", "$sum"), Some(StaticKind::Junk));
    });
    // Past it (taints and forms copied on every step made such a method quadratic in time
    // and memory), run() is not analysed: every static it reads is observed. The hostile
    // size finishes in the scan's linear time.
    for n in [70, 5_000] {
        let _ = with_sources(&[summed(n)], 26, |p| {
            let f = facts(p);
            assert_eq!(kind(&f, p, "Lw/S;", "$c0"), None, "{n}");
            assert_eq!(kind(&f, p, "Lw/S;", &format!("$c{}", n - 1)), None, "{n}");
        });
    }
}
