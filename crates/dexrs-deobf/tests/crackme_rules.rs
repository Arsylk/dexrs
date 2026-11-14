//! The rules plugin run P4c added for `AliCrackme_1`'s `k2015.a1.Check` (`docs/DEOBF.md` §13.4),
//! each with its negative, on the trust set's `ri.Shapes` (`fixtures/src/deobf/trust/ri`),
//! whose execution `tests/oracle.rs` checks in every variant and locale:
//!
//! - dead checked handlers (§7.1's amendment): a handler goes whole when nothing that enters
//!   it can throw the checked type it catches, and stays when one block can;
//! - the objects of a replay (§5.4, §7.1 (b), (d)): the calls of a replayed slice go when
//!   nothing reads them, a framework object with its constructor; an object that escapes keeps
//!   them;
//! - objects built afresh in a loop's body fold although they are read after the fold site;
//!   one built before the loop does not;
//! - `setAccessible` and lookups of framework members (§3.6 P19): the reflective chain folds and
//!   its scaffolding goes from API 9; below it nothing changes;
//! - the standard streams of §3.1's table go with the decoder call that ignored them; an
//!   unlisted framework static stays;
//! - `Class.forName` of an array class goes when its element exists on every release;
//! - a receiver merged from two strings is a `String`, so the call is made direct (§8.2 (3)).
//!
//! And the negatives the review of P4c found missing (each a shape the stage once got wrong):
//!
//! - a call of a replayed slice stays when an object of the slice that exists when it runs is
//!   read after it, whether the call takes that object, an object holding it (`Box.fill`), or
//!   another name of it (a cast); a call that writes a folded array read afterwards stays,
//!   whether it is a call of the slice or the folded call itself (`ri.Shapes`, and the exact
//!   smali of the review for the cast);
//! - an unwrapping handler that stores into an array it did not allocate keeps the call
//!   reflective (`ri.Shapes.handlerStoresEscaping`), and so does one that instantiates an
//!   abstract class or allocates an array past §3.3's bound; one that stores into an array it
//!   allocated itself, or instantiates a concrete listed class, still goes (smali);
//! - a cast of an opaque value to an interface (or the `Method.invoke` conversion to one) is no
//!   upcast that cannot fail: the call that casts stays; to a superclass of a class it is
//!   (smali, §5.1).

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

use dexrs_deobf::{DeobfOptions, EvalFacts, clean_method};
use dexrs_ir::{Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::Program;
use dexrs_plugin::StageOutcome;
use harness::{facts, fixture, lift, method, with_program, with_sources};

const VARIANTS: [&str; 3] = [
    "deobf-trust.dex",
    "deobf-trust.release.dex",
    "deobf-trust.r8.dex",
];

fn clean(p: &Program<'_>, f: &EvalFacts, name: &str, desc: &str, min_sdk: u32) -> StageOutcome {
    let m = method(p, "Lri/Shapes;", name, desc);
    let ir = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
    let opts = DeobfOptions {
        min_sdk,
        ..DeobfOptions::default()
    };
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    let out = clean_method(p, f, &ir, &opts, &l, &mut Fuel::new(50_000_000));
    if let StageOutcome::Cleaned { ir: new, .. } = &out {
        dexrs_ir::verify_with(new, p.symbols()).expect("verifies");
    }
    out
}

/// The cleaned IR (the lifted one for an unchanged method).
fn ir_of(p: &Program<'_>, name: &str, desc: &str, out: &StageOutcome) -> MethodIr {
    match out {
        StageOutcome::Cleaned { ir, .. } => ir.clone(),
        _ => lift(
            p,
            method(p, "Lri/Shapes;", name, desc),
            &mut Fuel::new(5_000_000),
        )
        .unwrap(),
    }
}

/// The calls of the IR as `class.name`.
fn calls(p: &Program<'_>, ir: &MethodIr) -> Vec<String> {
    let s = p.symbols();
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|&i| match ir.inst(i)?.op {
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => {
                let sym = s.get_method(m)?;
                Some(format!(
                    "{}.{}",
                    s.type_desc(sym.class),
                    s.get_string(sym.name).unwrap_or("")
                ))
            }
            _ => None,
        })
        .collect()
}

fn has(ir: &MethodIr, pred: impl Fn(&Op) -> bool) -> bool {
    ir.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|&i| ir.inst(i).is_some_and(|x| pred(&x.op)))
}

fn catches(ir: &MethodIr) -> usize {
    ir.blocks.iter().map(|b| b.catches.len()).sum()
}

#[test]
fn a_handler_nothing_can_reach_goes_whole() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("deadHandler", "(Ljava/lang/String;)I");
            let out = clean(p, &f, n, d, 21);
            assert!(matches!(out, StageOutcome::Cleaned { .. }), "{v}");
            let ir = ir_of(p, n, d, &out);
            // `s.length()` stays (it may throw NullPointerException, which the handler does
            // not catch), its block without the edge to the InvocationTargetException handler.
            assert_eq!(calls(p, &ir), ["Ljava/lang/String;.length"], "{v}");
            assert_eq!(catches(&ir), 0, "{v}");
            // A reflective call on an unknown handle may throw what the handler catches: every
            // edge into it stays, `s.length()`'s block's too.
            let (n, d) = (
                "liveHandler",
                "(Ljava/lang/String;Ljava/lang/reflect/Method;)I",
            );
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert!(
                calls(p, &ir).contains(&"Ljava/lang/reflect/Method;.invoke".to_owned()),
                "{v}"
            );
            let lifted =
                lift(p, method(p, "Lri/Shapes;", n, d), &mut Fuel::new(5_000_000)).unwrap();
            assert_eq!(catches(&ir), catches(&lifted), "{v}");
        });
    }
}

#[test]
fn the_objects_of_a_replay_go_with_their_calls() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("seeded", "()I");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert!(calls(p, &ir).is_empty(), "{v}: {:?}", calls(p, &ir));
            assert!(!has(&ir, |o| matches!(o, Op::NewInstance { .. })), "{v}");
            // An object that escapes keeps its construction and the call that used it.
            let (n, d) = ("seededEscapes", "([Ljava/lang/Object;)I");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            let c = calls(p, &ir);
            assert!(
                c.contains(&"Ljava/util/Random;.<init>".to_owned())
                    && c.contains(&"Ljava/util/Random;.nextInt".to_owned()),
                "{v}: {c:?}"
            );
        });
    }
}

#[test]
fn an_object_built_afresh_in_a_loop_folds_one_built_before_does_not() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("builtInTheLoop", "(I)I");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert!(calls(p, &ir).is_empty(), "{v}: {:?}", calls(p, &ir));
            let (n, d) = ("builtBeforeTheLoop", "(I)I");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert!(
                calls(p, &ir).contains(&"Ljava/lang/StringBuilder;.reverse".to_owned()),
                "{v}: {:?}",
                calls(p, &ir)
            );
        });
    }
}

#[test]
fn framework_set_accessible_and_lookups_go_from_p19_s_level() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("trimmed", "()Ljava/lang/String;");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert!(calls(p, &ir).is_empty(), "{v}: {:?}", calls(p, &ir));
            // Below API 9 (P19 on its fallback) the lookup and setAccessible stay (on such a
            // device setAccessible may throw); the folded call of the public `trim` itself
            // goes, its value known.
            let out = clean(p, &f, n, d, 8);
            let ir = ir_of(p, n, d, &out);
            let c = calls(p, &ir);
            assert!(
                c.len() == 2
                    && c[0] == "Ljava/lang/Class;.getMethod"
                    && c[1].ends_with(";.setAccessible"),
                "{v}: {c:?}"
            );
        });
    }
}

#[test]
fn listed_framework_statics_and_array_classes_go_others_stay() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let sgets = |ir: &MethodIr| has(ir, |o| matches!(o, Op::StaticGet { .. }));
            let (n, d) = ("banner", "()Ljava/lang/String;");
            let ir = ir_of(p, n, d, &clean(p, &f, n, d, 21));
            assert!(calls(p, &ir).is_empty() && !sgets(&ir), "{v}");
            let (n, d) = ("bannerTimed", "()Ljava/lang/String;");
            let ir = ir_of(p, n, d, &clean(p, &f, n, d, 21));
            assert!(calls(p, &ir).is_empty() && sgets(&ir), "{v}");
            // `[B` goes; `[Lri.Target;` stays, its element a program class the table does not
            // list (R8 turns that one into a class literal, which goes as an unread constant).
            let (n, d) = ("arrays", "()I");
            let lifted =
                lift(p, method(p, "Lri/Shapes;", n, d), &mut Fuel::new(5_000_000)).unwrap();
            let before = calls(p, &lifted).len();
            let ir = ir_of(p, n, d, &clean(p, &f, n, d, 21));
            assert_eq!(
                calls(p, &ir).len(),
                before.saturating_sub(1),
                "{v}: {:?}",
                calls(p, &ir)
            );
        });
    }
}

#[test]
fn a_receiver_merged_from_two_strings_is_a_string() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("merged", "(ZLjava/lang/String;Ljava/lang/String;)I");
            let out = clean(p, &f, n, d, 21);
            let ir = ir_of(p, n, d, &out);
            assert_eq!(calls(p, &ir), ["Ljava/lang/String;.length"], "{v}");
        });
    }
}

#[test]
fn a_handler_that_stores_into_an_array_it_did_not_allocate_stays() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            let (n, d) = ("handlerStoresEscaping", "()V");
            let ir = ir_of(p, n, d, &clean(p, &f, n, d, 21));
            assert!(
                calls(p, &ir).contains(&"Ljava/lang/reflect/Method;.invoke".to_owned()),
                "{v}: {:?}",
                calls(p, &ir)
            );
            assert!(has(&ir, |o| matches!(o, Op::ArrayPut { .. })), "{v}");
            assert!(catches(&ir) > 0, "{v}");
        });
    }
}

#[test]
fn a_call_of_a_replay_stays_when_an_object_it_may_have_changed_is_read_after_it() {
    for v in VARIANTS {
        with_program(&fixture(v), |p| {
            let f = facts(p);
            for (n, kept) in [
                // The array the box holds, which the call does not take.
                ("stepThroughField", "Lri/Shapes$Box;.fill"),
                // The array under the name the call does not take (d8 keeps the cast; R8
                // drops it, and the call then takes the array read afterwards).
                ("stepThroughAlias", "Ljava/util/Arrays;.fill"),
                // A folded array a call of the slice writes.
                ("stepWritesKnownArray", "Ljava/util/Random;.nextBytes"),
                // A folded array the folded call itself writes.
                ("foldSiteWritesFoldedArray", "Lri/Shapes;.sumAndFill"),
            ] {
                let d = "()I";
                let out = clean(p, &f, n, d, 21);
                let ir = ir_of(p, n, d, &out);
                assert!(
                    calls(p, &ir).contains(&kept.to_owned()),
                    "{v} {n}: {:?}",
                    calls(p, &ir)
                );
                // The value still folds: the method returns a constant.
                assert!(matches!(out, StageOutcome::Cleaned { .. }), "{v} {n}");
            }
        });
    }
}

/// Cleans `class.name()desc` of the program of smali `sources` at `min-sdk` 21: the calls of
/// the cleaned IR (of the lifted one when nothing changed).
fn smali_calls(
    sources: &[(&str, &str)],
    class: &str,
    name: &str,
    desc: &str,
) -> Option<Vec<String>> {
    let sources: Vec<(String, String)> = sources
        .iter()
        .map(|(n, t)| ((*n).to_owned(), (*t).to_owned()))
        .collect();
    with_sources(&sources, 21, |p| {
        let m = method(p, class, name, desc);
        let ir = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
        let out = clean_method(
            p,
            &EvalFacts::new(),
            &ir,
            &opts,
            &l,
            &mut Fuel::new(50_000_000),
        );
        match &out {
            StageOutcome::Cleaned { ir: new, .. } => {
                dexrs_ir::verify_with(new, p.symbols()).expect("verifies");
                calls(p, new)
            }
            _ => calls(p, &ir),
        }
    })
}

/// The review's smali: `v1` is `v0` under another name (a cast); the first `nextInt()` goes
/// through `v0`, which nothing reads afterwards, the second (folded) through `v1`, which
/// escapes into a static.
const ALIAS: &str = r".class public Lq/A;
.super Ljava/lang/Object;

.field public static OUT:Ljava/util/Random;

.method public static alias()I
    .registers 5
    new-instance v0, Ljava/util/Random;
    const-wide/16 v2, 0x2a
    invoke-direct {v0, v2, v3}, Ljava/util/Random;-><init>(J)V
    move-object v1, v0
    check-cast v1, Ljava/util/Random;
    invoke-virtual {v0}, Ljava/util/Random;->nextInt()I
    invoke-virtual {v1}, Ljava/util/Random;->nextInt()I
    move-result v2
    sput-object v1, Lq/A;->OUT:Ljava/util/Random;
    return v2
.end method
";

#[test]
fn a_call_of_a_replay_stays_when_another_name_of_its_object_escapes() {
    let Some(c) = smali_calls(&[("A.smali", ALIAS)], "Lq/A;", "alias", "()I") else {
        return;
    };
    let next = c
        .iter()
        .filter(|x| *x == "Ljava/util/Random;.nextInt")
        .count();
    assert_eq!(next, 2, "{c:?}");
}

/// `f()` calls its own `boom()` (which throws) through `Method.invoke`, in a `try` whose
/// `InvocationTargetException` handler does `extra` and then rethrows the target's exception.
fn handler_class(extra: &str) -> String {
    format!(
        r#".class public Lh/U;
.super Ljava/lang/Object;

.method public static boom()V
    .registers 1
    new-instance v0, Ljava/lang/IllegalStateException;
    invoke-direct {{v0}}, Ljava/lang/IllegalStateException;-><init>()V
    throw v0
.end method

.method public static f()V
    .registers 6
    const-class v0, Lh/U;
    const-string v1, "boom"
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Class;
    invoke-virtual {{v0, v1, v2}}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    const/4 v1, 0x0
    new-array v2, v1, [Ljava/lang/Object;
    :try_start
    invoke-virtual {{v0, v1, v2}}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/reflect/InvocationTargetException; {{:try_start .. :try_end}} :handler
    return-void
    :handler
    move-exception v3
{extra}    invoke-virtual {{v3}}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v3
    throw v3
.end method
"#
    )
}

#[test]
fn an_unwrapping_handler_holds_only_what_cannot_throw_or_be_observed() {
    let invoke = "Ljava/lang/reflect/Method;.invoke".to_owned();
    let direct = "Lh/U;.boom".to_owned();
    for (extra, goes) in [
        // An array the handler allocates, stored into: nothing outside sees it.
        (
            "    const/4 v4, 0x2
    new-array v4, v4, [I
    const/4 v5, 0x1
    aput v5, v4, v5
",
            true,
        ),
        // A concrete listed class, never constructed.
        (
            "    new-instance v4, Ljava/lang/StringBuilder;
",
            true,
        ),
        // An abstract class: `new-instance` throws InstantiationError.
        (
            "    new-instance v4, Ljava/io/InputStream;
",
            false,
        ),
        // An array past §3.3's bound: it may throw OutOfMemoryError.
        (
            "    const v4, 0x7fffffff
    new-array v4, v4, [I
",
            false,
        ),
    ] {
        let src = handler_class(extra);
        let Some(c) = smali_calls(&[("U.smali", &src)], "Lh/U;", "f", "()V") else {
            return;
        };
        if goes {
            assert!(
                c.contains(&direct) && !c.contains(&invoke),
                "{extra}: {c:?}"
            );
        } else {
            assert!(c.contains(&invoke), "{extra}: {c:?}");
        }
    }
}

/// `dec` casts its parameter to its own declared type: an interface `q.I` (which the verifier
/// does not enforce) or a class `q.C` (which it does); `use` and `useC` pass it on.
const CASTS: &str = r#".class public Lq/A;
.super Ljava/lang/Object;

.method public static dec(Lq/I;)Ljava/lang/String;
    .registers 2
    check-cast p0, Lq/I;
    const-string v0, "x"
    return-object v0
.end method

.method public static use(Ljava/lang/Object;)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Lq/A;->dec(Lq/I;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static decC(Lq/C;)Ljava/lang/String;
    .registers 2
    check-cast p0, Lq/C;
    const-string v0, "y"
    return-object v0
.end method

.method public static useC(Lq/C;)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Lq/A;->decC(Lq/C;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn an_opaque_value_s_cast_to_an_interface_may_fail_to_a_class_s_supertype_not() {
    let sources = [
        ("A.smali", CASTS),
        (
            "I.smali",
            ".class public interface abstract Lq/I;\n.super Ljava/lang/Object;\n",
        ),
        (
            "C.smali",
            ".class public Lq/C;\n.super Ljava/lang/Object;\n",
        ),
    ];
    // Any object reaches `dec` through `use(Object)`: the cast may throw ClassCastException,
    // so the call stays.
    let Some(c) = smali_calls(
        &sources,
        "Lq/A;",
        "use",
        "(Ljava/lang/Object;)Ljava/lang/String;",
    ) else {
        return;
    };
    assert_eq!(c, ["Lq/A;.dec"]);
    // A `C` is a `C` (the verifier checks the argument): the call folds and goes.
    let c = smali_calls(&sources, "Lq/A;", "useC", "(Lq/C;)Ljava/lang/String;").unwrap();
    assert!(c.is_empty(), "{c:?}");
}

/// A receiver merged from two values (§8.2 (3), the phi's type): `same` merges two `String`
/// parameters, `mixed` a `String` and an `Object`, before `String.length()` is called on the
/// merge through `Method.invoke`.
fn merge_class() -> String {
    let body = |name: &str, other: &str| {
        format!(
            r#".method public static {name}(ZLjava/lang/String;{other})I
    .registers 7
    if-eqz p0, :other
    move-object v0, p1
    goto :join
    :other
    move-object v0, p2
    :join
    const-class v1, Ljava/lang/String;
    const-string v2, "length"
    const/4 v3, 0x0
    new-array v3, v3, [Ljava/lang/Class;
    invoke-virtual {{v1, v2, v3}}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v1
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Object;
    invoke-virtual {{v1, v0, v2}}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/Integer;
    invoke-virtual {{v0}}, Ljava/lang/Integer;->intValue()I
    move-result v0
    return v0
.end method
"#
        )
    };
    // `ref` names `String.length()` in the DEX, so that a direct call of it has a method of
    // the DEX as its target, which `calls` lists.
    let reference = ".method public static ref(Ljava/lang/String;)I
    .registers 1
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result p0
    return p0
.end method
";
    format!(
        ".class public Lq/M;\n.super Ljava/lang/Object;\n\n{reference}\n{}\n{}",
        body("same", "Ljava/lang/String;"),
        body("mixed", "Ljava/lang/Object;")
    )
}

#[test]
fn a_receiver_merged_from_a_string_and_an_object_has_no_static_type() {
    let class = merge_class();
    let sources = [("M.smali", class.as_str())];
    let invoke = "Ljava/lang/reflect/Method;.invoke".to_owned();
    let length = "Ljava/lang/String;.length".to_owned();
    // Two strings: the merge is a String, the call is made direct.
    let Some(c) = smali_calls(
        &sources,
        "Lq/M;",
        "same",
        "(ZLjava/lang/String;Ljava/lang/String;)I",
    ) else {
        return;
    };
    assert!(c.contains(&length) && !c.contains(&invoke), "{c:?}");
    // A String or an Object: the merge has no one static type, so a direct call would need a
    // cast (§8.2 (3)); the call stays reflective.
    let c = smali_calls(
        &sources,
        "Lq/M;",
        "mixed",
        "(ZLjava/lang/String;Ljava/lang/Object;)I",
    )
    .unwrap();
    assert!(c.contains(&invoke) && !c.contains(&length), "{c:?}");
}
