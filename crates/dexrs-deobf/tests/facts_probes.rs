//! Probes of the whole-program facts (`docs/DEOBF.md` §4): each test assembles a small smali
//! program of its own (so that a rule which poisons every field, or changes a count, does
//! not disturb the others), checks one rule or one reviewed failure, and the generated
//! hostile shapes check the bounds and the fuel the unit charges by fuel and element
//! counts, never by time. The tests skip, saying why, without the jadx distribution's
//! `smali` jar or `java`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::fmt::Write as _;

use dexrs_deobf::EvalFacts;
use dexrs_model::Program;
use dexrs_plugin::{WireArray, WireValue};

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

/// One smali class: its file and its text (`.class` line, `.super` line, then `body`).
fn class(name: &str, flags: &str, sup: &str, body: &str) -> (String, String) {
    let file = name
        .trim_start_matches('L')
        .trim_end_matches(';')
        .replace('/', "_");
    (
        format!("{file}.smali"),
        format!(".class {flags} {name}\n.super {sup}\n{body}\n"),
    )
}

/// A plain class extending `Object`.
fn plain(name: &str, body: &str) -> (String, String) {
    class(name, "public", "Ljava/lang/Object;", body)
}

/// A constructor of a class whose superclass is `sup`, with `extra` before its return.
fn ctor(sup: &str, regs: u32, extra: &str) -> String {
    format!(
        ".method public constructor <init>()V\n    .registers {regs}\n    \
         invoke-direct {{p0}}, {sup}-><init>()V\n{extra}    return-void\n.end method\n"
    )
}

/// The facts of the program of `sources` (API level `api`), with `f` run over them.
fn probe<R>(
    sources: &[(String, String)],
    api: u32,
    f: impl FnOnce(&Program<'_>, &EvalFacts) -> R,
) -> Option<R> {
    with_sources(sources, api, |p| {
        let facts = facts(p);
        f(p, &facts)
    })
}

/// [`probe`] under the strict rules (`trust-statics=false`) and under the default options:
/// `f` gets both facts.
fn probe_both<R>(
    sources: &[(String, String)],
    api: u32,
    f: impl FnOnce(&Program<'_>, &EvalFacts, &EvalFacts) -> R,
) -> Option<R> {
    with_sources(sources, api, |p| {
        let strict = facts_with(p, &["string-decrypt.trust-statics=false"], 2);
        let trusting = facts(p);
        f(p, &strict, &trusting)
    })
}

#[test]
fn a_value_derived_from_a_stale_simulated_static_is_not_recorded() {
    // `static int SIZE = Src.compute(); static int HALF = SIZE / 2;`: the store of SIZE is
    // not evaluated (Src.X has no fact), so the simulation still holds SIZE's seed when it
    // reads it back; and `A = 1; Other.bump(); B = A;` where bump() stores into A.
    let src = vec![
        plain(
            "Lp/Sizes;",
            ".field static SIZE:I\n.field static HALF:I\n.field static K:Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const-string v0, \"k\"\n    sput-object v0, Lp/Sizes;->K:Ljava/lang/String;\n\
                 invoke-static {}, Lp/Src;->compute()I\n    move-result v0\n\
                 sput v0, Lp/Sizes;->SIZE:I\n    sget v0, Lp/Sizes;->SIZE:I\n\
                 div-int/lit8 v0, v0, 0x2\n    sput v0, Lp/Sizes;->HALF:I\n    return-void\n\
             .end method\n\
             .method public static half()I\n    .registers 1\n\
                 sget v0, Lp/Sizes;->HALF:I\n    return v0\n.end method\n",
        ),
        plain(
            "Lp/Src;",
            ".field static X:I\n\
             .method static constructor <clinit>()V\n    .registers 2\n\
                 invoke-static {}, Ljava/lang/System;->nanoTime()J\n    move-result-wide v0\n\
                 long-to-int v0, v0\n    sput v0, Lp/Src;->X:I\n    return-void\n.end method\n\
             .method static compute()I\n    .registers 1\n\
                 sget v0, Lp/Src;->X:I\n    add-int/lit8 v0, v0, 0x4\n    return v0\n.end method\n",
        ),
        plain(
            "Lp/Stale2;",
            ".field static A:I\n.field static B:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const/4 v0, 0x1\n    sput v0, Lp/Stale2;->A:I\n\
                 invoke-static {}, Lp/Other;->bump()V\n\
                 sget v0, Lp/Stale2;->A:I\n    sput v0, Lp/Stale2;->B:I\n    return-void\n\
             .end method\n",
        ),
        plain(
            "Lp/Other;",
            ".field static X:I\n\
             .method static constructor <clinit>()V\n    .registers 2\n\
                 invoke-static {}, Ljava/lang/System;->nanoTime()J\n    move-result-wide v0\n\
                 long-to-int v0, v0\n    sput v0, Lp/Other;->X:I\n    return-void\n.end method\n\
             .method static bump()V\n    .registers 1\n\
                 sget v0, Lp/Other;->X:I\n    sput v0, Lp/Stale2;->A:I\n    return-void\n\
             .end method\n\
             .method static scramble()V\n    .registers 3\n\
                 sget-object v0, Lp/Heap;->T:[I\n    const/4 v1, 0x0\n    sget v2, Lp/Other;->X:I\n\
                 aput v2, v0, v1\n    return-void\n.end method\n",
        ),
        // A table read back after a call that writes it (Other.scramble, from a static the
        // facts do not know): the read is stale, the constants stored after the call are not.
        plain(
            "Lp/Heap;",
            ".field static T:[I\n.field static FIRST:I\n.field static NAMES:[Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 3\n\
                 const/4 v0, 0x2\n    new-array v0, v0, [I\n    fill-array-data v0, :t\n\
                 sput-object v0, Lp/Heap;->T:[I\n\
                 invoke-static {}, Lp/Other;->scramble()V\n\
                 sget-object v0, Lp/Heap;->T:[I\n    const/4 v1, 0x0\n    aget v0, v0, v1\n\
                 sput v0, Lp/Heap;->FIRST:I\n\
                 const-string v0, \"a\"\n    const/4 v1, 0x1\n\
                 new-array v1, v1, [Ljava/lang/String;\n    const/4 v2, 0x0\n\
                 aput-object v0, v1, v2\n    sput-object v1, Lp/Heap;->NAMES:[Ljava/lang/String;\n\
                 return-void\n\
                 :t\n    .array-data 4\n        0x1\n        0x2\n    .end array-data\n\
             .end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        assert_eq!(value(f, p, "Lp/Sizes;", "HALF", "I"), None);
        assert_eq!(value(f, p, "Lp/Sizes;", "SIZE", "I"), None);
        let half = field(p, "Lp/Sizes;", "HALF", "I");
        assert_eq!(
            f.static_value(half, method(p, "Lp/Sizes;", "half", "()I")),
            None
        );
        // Stored before anything stale: kept.
        assert_eq!(
            value(f, p, "Lp/Sizes;", "K", "Ljava/lang/String;"),
            Some(&string("k"))
        );
        assert_eq!(value(f, p, "Lp/Stale2;", "B", "I"), None);
        assert_eq!(value(f, p, "Lp/Stale2;", "A", "I"), None);
        assert_eq!(value(f, p, "Lp/Heap;", "FIRST", "I"), None);
        assert_eq!(value(f, p, "Lp/Heap;", "T", "[I"), None);
        assert_eq!(
            value(f, p, "Lp/Heap;", "NAMES", "[Ljava/lang/String;"),
            Some(&WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![string("a")],
            }))
        );
    });
}

#[test]
fn a_superclass_initialiser_storing_into_a_subclass_static_makes_its_reads_stale() {
    // `class SupW { static { SubW.F = 9; } } class SubW extends SupW { static int F;
    // static int G = F + 1; }`: SubW.g() returns 10, not 1.
    let src = vec![
        plain(
            "Lp/SupW;",
            ".method static constructor <clinit>()V\n    .registers 1\n\
                 const/16 v0, 0x9\n    sput v0, Lp/SubW;->F:I\n    return-void\n.end method\n",
        ),
        class(
            "Lp/SubW;",
            "public",
            "Lp/SupW;",
            ".field static F:I\n.field static G:I\n.field static H:Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const-string v0, \"h\"\n    sput-object v0, Lp/SubW;->H:Ljava/lang/String;\n\
                 sget v0, Lp/SubW;->F:I\n    add-int/lit8 v0, v0, 0x1\n\
                 sput v0, Lp/SubW;->G:I\n    return-void\n.end method\n\
             .method public static g()I\n    .registers 1\n\
                 sget v0, Lp/SubW;->G:I\n    return v0\n.end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        let g = field(p, "Lp/SubW;", "G", "I");
        assert_eq!(f.static_fact(g), None);
        assert_eq!(f.static_value(g, method(p, "Lp/SubW;", "g", "()I")), None);
        assert_eq!(value(f, p, "Lp/SubW;", "F", "I"), None);
        // Stored before the stale read: kept.
        assert_eq!(
            value(f, p, "Lp/SubW;", "H", "Ljava/lang/String;"),
            Some(&string("h"))
        );
    });
}

/// A class whose `<clinit>` stores one `n`-element `int[]` into `fields` statics.
fn shared_array(n: u32, fields: usize) -> Vec<(String, String)> {
    let mut body = String::new();
    for k in 0..fields {
        let _ = writeln!(body, ".field static F{k}:[I");
    }
    let _ = write!(
        body,
        ".method static constructor <clinit>()V\n    .registers 1\n    const v0, {n:#x}\n    \
         new-array v0, v0, [I\n"
    );
    for k in 0..fields {
        let _ = writeln!(body, "    sput-object v0, Lh/Share;->F{k}:[I");
    }
    body.push_str("    return-void\n.end method\n");
    vec![plain("Lh/Share;", &body)]
}

#[test]
fn many_fields_sharing_one_array_are_exported_once_and_kept_within_the_bound() {
    // The array is exported once and charged once; the facts keep at most 2^24 elements
    // over the fields holding it (each field's copy counts), and the merge charges the
    // copies it records.
    let n: u32 = 3_000_000;
    let one = with_sources(&shared_array(n, 1), 26, |p| {
        let fuel = scan_fuel(p, "Lh/Share;");
        let (f, used) = facts_merged_with(p, PLAN_FUEL);
        assert_eq!(f.statics().len(), 1);
        (fuel, used)
    });
    let Some((one_scan, one_merge)) = one else {
        return;
    };
    // The allocation charges n, the export n more.
    assert!(one_scan >= 2 * u64::from(n), "{one_scan}");
    assert!(one_merge >= u64::from(n), "{one_merge}");
    with_sources(&shared_array(n, 6), 26, |p| {
        let six_scan = scan_fuel(p, "Lh/Share;");
        assert!(
            six_scan < one_scan + 1_000,
            "the export is charged once: {six_scan} vs {one_scan}"
        );
        let (f, merge) = facts_merged_with(p, PLAN_FUEL);
        // 5 copies of 3,000,000 elements fit 2^24, a sixth does not.
        let kept: Vec<_> = (0..6)
            .filter_map(|k| value(&f, p, "Lh/Share;", &format!("F{k}"), "[I"))
            .collect();
        assert_eq!(kept.len(), 5);
        assert!(kept.iter().all(|v| matches!(
            v,
            WireValue::Array(WireArray::Int(a)) if a.len() == n as usize
        )));
        assert!(merge >= 5 * u64::from(n), "{merge}");
    });
}

#[test]
fn a_superclass_constructor_is_benign_only_when_its_calls_reach_no_program_code() {
    // The question is the merge's, answered once per call from the init graph: a virtual
    // `Object.hashCode()` may run a program override, `String.length()` cannot.
    let base = |name: &str, call: &str| {
        plain(
            name,
            &ctor(
                "Ljava/lang/Object;",
                2,
                &format!("    const-string v0, \"x\"\n{call}"),
            ),
        )
    };
    let kid = |name: &str, sup: &str, text: &str| {
        class(
            name,
            "public",
            sup,
            &format!(
                ".field final s:Ljava/lang/String;\n{}",
                ctor(
                    sup,
                    2,
                    &format!(
                        "    const-string v0, \"{text}\"\n    \
                         iput-object v0, p0, {name}->s:Ljava/lang/String;\n"
                    ),
                )
            ),
        )
    };
    let src = vec![
        base(
            "Lp/BaseS;",
            "    invoke-virtual {v0}, Ljava/lang/String;->length()I\n",
        ),
        base(
            "Lp/BaseV;",
            "    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I\n",
        ),
        kid("Lp/KidS;", "Lp/BaseS;", "S"),
        kid("Lp/KidV;", "Lp/BaseV;", "V"),
        plain(
            "Lp/Hc;",
            &format!(
                "{}.method public hashCode()I\n    .registers 2\n    const/4 v0, 0x1\n    \
                 return v0\n.end method\n",
                ctor("Ljava/lang/Object;", 1, "")
            ),
        ),
    ];
    probe(&src, 26, |p, f| {
        assert_eq!(instance(f, p, "Lp/KidS;", "s").as_deref(), Some("S"));
        assert_eq!(instance(f, p, "Lp/KidV;", "s"), None);
    });
}

#[test]
fn a_constructor_handler_that_uses_this_before_the_store_establishes_nothing() {
    let hs = |name: &str, handler: &str| {
        plain(
            name,
            &format!(
                ".field final s:Ljava/lang/String;\n\
                 .method public constructor <init>()V\n    .registers 3\n\
                     invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n\
                     :try_start_0\n    invoke-static {{}}, Lp/Out;->mayThrow()V\n    :try_end_0\n\
                     .catch Ljava/lang/RuntimeException; {{:try_start_0 .. :try_end_0}} :catch_0\n\
                     const-string v0, \"S\"\n    iput-object v0, p0, {name}->s:Ljava/lang/String;\n\
                     return-void\n    :catch_0\n    move-exception v0\n{handler}    throw v0\n\
                 .end method\n"
            ),
        )
    };
    let src = vec![
        // The handler reads this.s, which is still null, and rethrows.
        hs(
            "Lp/Hs;",
            "    iget-object v1, p0, Lp/Hs;->s:Ljava/lang/String;\n    \
             invoke-static {v1}, Lp/Out;->log(Ljava/lang/String;)V\n",
        ),
        // The handler publishes this and rethrows.
        hs(
            "Lp/Hp;",
            "    sput-object p0, Lp/Out;->last:Ljava/lang/Object;\n",
        ),
        // The handler only rethrows: nothing observes the instance.
        hs("Lp/Hq;", ""),
        plain(
            "Lp/Out;",
            ".field static last:Ljava/lang/Object;\n\
             .method static mayThrow()V\n    .registers 0\n    return-void\n.end method\n\
             .method static log(Ljava/lang/String;)V\n    .registers 1\n    return-void\n\
             .end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        assert_eq!(instance(f, p, "Lp/Hs;", "s"), None);
        assert_eq!(instance(f, p, "Lp/Hp;", "s"), None);
        assert_eq!(instance(f, p, "Lp/Hq;", "s").as_deref(), Some("S"));
    });
}

#[test]
fn a_reflective_write_on_get_class_poisons_the_subtypes_only() {
    let st = |name: &str, sup: &str, f: &str, v: u8| {
        class(
            name,
            "public",
            sup,
            &format!(
                ".field static {f}:I\n.method static constructor <clinit>()V\n    \
                 .registers 1\n    const/4 v0, {v:#x}\n    sput v0, {name}->{f}:I\n    \
                 return-void\n.end method\n"
            ),
        )
    };
    let src = vec![
        st("Lp/Base6;", "Ljava/lang/Object;", "V", 1),
        st("Lp/Kid6;", "Lp/Base6;", "W", 2),
        st("Lp/Lone6;", "Ljava/lang/Object;", "U", 3),
        plain(
            "Lp/Poke6;",
            ".method public static poke(Lp/Base6;)V\n    .registers 4\n\
                 invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;\n\
                 move-result-object v0\n    const-string v1, \"V\"\n\
                 invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
                 move-result-object v0\n    const/4 v1, 0x0\n    const/16 v2, 0x9\n\
                 invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V\n\
                 return-void\n.end method\n",
        ),
    ];
    // Run P4: the write is narrowed by its constant name (§4.3), so with the strict rules
    // only Base6.V (named V, of Base6 or a subclass) is poisoned; with trust-statics an
    // unresolved write reaches no static (rule (a)).
    probe_both(&src, 26, |p, f, t| {
        assert_eq!(value(f, p, "Lp/Base6;", "V", "I"), None);
        assert_eq!(value(f, p, "Lp/Kid6;", "W", "I"), Some(&WireValue::Int(2)));
        assert_eq!(value(f, p, "Lp/Lone6;", "U", "I"), Some(&WireValue::Int(3)));
        let w = f.unresolved_writes();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].fields, 1, "Base6.V");
        assert_eq!(value(t, p, "Lp/Base6;", "V", "I"), Some(&WireValue::Int(1)));
        let v = field(p, "Lp/Base6;", "V", "I");
        assert_eq!(t.static_trust(v), Some(dexrs_deobf::TrustRule::Writes));
        assert_eq!(t.unresolved_writes().len(), 1);
        assert_eq!(
            t.unresolved_writes()[0].fields,
            0,
            "no instance field named V"
        );
    });
}

#[test]
fn rule_three_checks_each_string_against_the_calls_before_its_store() {
    let src = vec![
        plain(
            "Lp/R3;",
            ".field static S1:Ljava/lang/String;\n.field static S2:Ljava/lang/String;\n\
             .field static S3:Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const-string v0, \"1\"\n    sput-object v0, Lp/R3;->S1:Ljava/lang/String;\n\
                 invoke-static {}, Lp/R3Reader;->readS2()V\n\
                 const-string v0, \"2\"\n    sput-object v0, Lp/R3;->S2:Ljava/lang/String;\n\
                 invoke-static {}, Lp/R3Quiet;->quiet()V\n\
                 const-string v0, \"3\"\n    sput-object v0, Lp/R3;->S3:Ljava/lang/String;\n\
                 return-void\n.end method\n",
        ),
        plain(
            "Lp/R3Reader;",
            ".method static readS2()V\n    .registers 1\n\
                 sget-object v0, Lp/R3;->S2:Ljava/lang/String;\n    return-void\n.end method\n",
        ),
        plain(
            "Lp/R3Quiet;",
            ".method static quiet()V\n    .registers 0\n    return-void\n.end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        let r3 = "Lp/R3;";
        let s = "Ljava/lang/String;";
        assert_eq!(value(f, p, r3, "S1", s), Some(&string("1")));
        assert_eq!(value(f, p, r3, "S2", s), None);
        assert_eq!(value(f, p, r3, "S3", s), Some(&string("3")));
        let s2 = field(p, r3, "S2", s);
        let r = f
            .clinit_order_refusals()
            .iter()
            .find(|r| r.field == Some(s2))
            .expect("a refusal of S2");
        assert_eq!(
            r.site.map(|(m, _)| m),
            Some(method(p, r3, "<clinit>", "()V"))
        );
    });
}

/// `Lh/Strs;.<clinit>` calls `Lh/Big;.go()`, which calls `calls` static methods, and then
/// stores `strings` constant strings.
fn many_strings(calls: usize, strings: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut go = String::from(".method static go()V\n    .registers 0\n");
    for k in 0..calls {
        let _ = writeln!(go, "    invoke-static {{}}, Lh/M{k};->m()V");
        out.push(plain(
            &format!("Lh/M{k};"),
            ".method static m()V\n    .registers 0\n    return-void\n.end method\n",
        ));
    }
    go.push_str("    return-void\n.end method\n");
    out.push(plain("Lh/Big;", &go));
    let mut body = String::new();
    for k in 0..strings {
        let _ = writeln!(body, ".field static S{k}:Ljava/lang/String;");
    }
    body.push_str(
        ".method static constructor <clinit>()V\n    .registers 1\n    \
         invoke-static {}, Lh/Big;->go()V\n",
    );
    for k in 0..strings {
        let _ = write!(
            body,
            "    const-string v0, \"s{k}\"\n    sput-object v0, Lh/Strs;->S{k}:Ljava/lang/String;\n"
        );
    }
    body.push_str("    return-void\n.end method\n");
    out.push(plain("Lh/Strs;", &body));
    out
}

#[test]
fn rule_three_searches_the_init_graph_once_per_class() {
    // One search serves every String static of a class: the merge fuel grows by a small
    // constant per static, not by the reachable subgraph per static.
    let merge = |strings: usize| {
        with_sources(&many_strings(300, strings), 26, |p| {
            let (f, used) = facts_merged_with(p, PLAN_FUEL);
            assert_eq!(f.statics().len(), strings);
            used
        })
    };
    let (Some(few), Some(many)) = (merge(2), merge(202)) else {
        return;
    };
    let per = (many - few) / 200;
    assert!(
        per < 100,
        "merge fuel per String static: {per} ({few} -> {many})"
    );
}

#[test]
fn method_handle_setters_and_getters_found_at_run_time_are_writes_and_lookups() {
    let src = vec![
        plain(
            "Lp/Mh;",
            ".field static K:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const/4 v0, 0x5\n    sput v0, Lp/Mh;->K:I\n    return-void\n.end method\n\
             .method public static poke()V\n    .registers 4\n\
                 invoke-static {}, Ljava/lang/invoke/MethodHandles;->lookup()Ljava/lang/invoke/MethodHandles$Lookup;\n\
                 move-result-object v0\n    const-class v1, Lp/Mh;\n    const-string v2, \"K\"\n\
                 sget-object v3, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;\n\
                 invoke-virtual {v0, v1, v2, v3}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticSetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;\n\
                 move-result-object v0\n    const/16 v1, 0x9\n\
                 invoke-polymorphic {v0, v1}, Ljava/lang/invoke/MethodHandle;->invokeExact([Ljava/lang/Object;)Ljava/lang/Object;, (I)V\n\
                 return-void\n.end method\n",
        ),
        plain(
            "Lp/Mg;",
            ".field static T:[I\n.field static U:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const/4 v0, 0x2\n    new-array v0, v0, [I\n    fill-array-data v0, :t\n\
                 sput-object v0, Lp/Mg;->T:[I\n    const/4 v0, 0x4\n    sput v0, Lp/Mg;->U:I\n\
                 return-void\n\
                 :t\n    .array-data 4\n        0x1\n        0x2\n    .end array-data\n\
             .end method\n\
             .method public static poke()V\n    .registers 4\n\
                 invoke-static {}, Ljava/lang/invoke/MethodHandles;->lookup()Ljava/lang/invoke/MethodHandles$Lookup;\n\
                 move-result-object v0\n    const-class v1, Lp/Mg;\n    const-string v2, \"T\"\n\
                 const-class v3, [I\n\
                 invoke-virtual {v0, v1, v2, v3}, Ljava/lang/invoke/MethodHandles$Lookup;->findStaticGetter(Ljava/lang/Class;Ljava/lang/String;Ljava/lang/Class;)Ljava/lang/invoke/MethodHandle;\n\
                 move-result-object v0\n\
                 invoke-polymorphic {v0}, Ljava/lang/invoke/MethodHandle;->invokeExact([Ljava/lang/Object;)Ljava/lang/Object;, ()[I\n\
                 move-result-object v0\n    const/4 v1, 0x0\n    const/16 v2, 0x9\n\
                 aput v2, v0, v1\n    return-void\n.end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        assert_eq!(value(f, p, "Lp/Mh;", "K", "I"), None);
        assert_eq!(value(f, p, "Lp/Mg;", "T", "[I"), None);
        assert_eq!(value(f, p, "Lp/Mg;", "U", "I"), Some(&WireValue::Int(4)));
    });
}

#[test]
fn an_unresolved_reflective_field_access_initialises_the_classes_it_may_denote() {
    // Dk.<clinit> reads Ek.Y by reflection, which initialises Ek, whose <clinit> reads Dk.K
    // before Dk stores it.
    let src = vec![
        plain(
            "Lp/Dk;",
            ".field static K:I\n\
             .method static constructor <clinit>()V\n    .registers 2\n\
                 const-class v0, Lp/Ek;\n    const-string v1, \"Y\"\n\
                 invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
                 move-result-object v0\n    const/4 v1, 0x0\n\
                 invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;\n\
                 const/4 v0, 0x7\n    sput v0, Lp/Dk;->K:I\n    return-void\n.end method\n",
        ),
        plain(
            "Lp/Ek;",
            ".field static Y:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 sget v0, Lp/Dk;->K:I\n    sput v0, Lp/Ek;->Y:I\n    return-void\n.end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        let k = field(p, "Lp/Dk;", "K", "I");
        assert_eq!(f.static_fact(k).map(|s| &s.value), Some(&WireValue::Int(7)));
        let ek = method(p, "Lp/Ek;", "<clinit>", "()V");
        assert!(f.may_run_during_init(ty(p, "Lp/Dk;"), ek));
        assert_eq!(f.static_value(k, ek), None);
    });
}

#[test]
fn a_tracked_array_wrapped_by_a_buffer_is_mutable() {
    // `static byte[] KEY = {1,2,3}; static ByteBuffer BB = ByteBuffer.wrap(KEY);`: BB.put
    // writes KEY.
    let src = vec![plain(
        "Lp/Wrap;",
        ".field static KEY:[B\n.field static BB:Ljava/nio/ByteBuffer;\n\
         .method static constructor <clinit>()V\n    .registers 2\n\
             const/4 v0, 0x3\n    new-array v0, v0, [B\n    fill-array-data v0, :k\n\
             sput-object v0, Lp/Wrap;->KEY:[B\n\
             invoke-static {v0}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;\n\
             move-result-object v1\n    sput-object v1, Lp/Wrap;->BB:Ljava/nio/ByteBuffer;\n\
             return-void\n\
             :k\n    .array-data 1\n        0x1t\n        0x2t\n        0x3t\n    .end array-data\n\
         .end method\n\
         .method public static poke()V\n    .registers 3\n\
             sget-object v0, Lp/Wrap;->BB:Ljava/nio/ByteBuffer;\n    const/4 v1, 0x0\n\
             const/16 v2, 0x9\n\
             invoke-virtual {v0, v1, v2}, Ljava/nio/ByteBuffer;->put(IB)Ljava/nio/ByteBuffer;\n\
             return-void\n.end method\n\
         .method public static read()I\n    .registers 2\n\
             sget-object v0, Lp/Wrap;->KEY:[B\n    const/4 v1, 0x0\n    aget-byte v0, v0, v1\n\
             return v0\n.end method\n",
    )];
    probe(&src, 26, |p, f| {
        assert_eq!(value(f, p, "Lp/Wrap;", "KEY", "[B"), None);
    });
}

/// `Lh/A0Loop;.<clinit>` loops `loops` times and then instantiates `Z1` to `Z7`, classes
/// decided after it; `Lh/Victim;` stores 42.
fn purity_reruns(loops: u32) -> Vec<(String, String)> {
    let mut body = format!(
        ".method static constructor <clinit>()V\n    .registers 3\n    const/4 v0, 0x0\n    \
         const v1, {loops:#x}\n    :loop\n    if-ge v0, v1, :done\n    \
         add-int/lit8 v0, v0, 0x1\n    goto :loop\n    :done\n"
    );
    let mut out = Vec::new();
    for k in 1..=7 {
        let _ = write!(
            body,
            "    new-instance v2, Lh/Z{k};\n    invoke-direct {{v2}}, Lh/Z{k};-><init>()V\n"
        );
        out.push(plain(
            &format!("Lh/Z{k};"),
            &ctor("Ljava/lang/Object;", 1, ""),
        ));
    }
    body.push_str("    return-void\n.end method\n");
    out.push(plain("Lh/A0Loop;", &body));
    out.push(plain(
        "Lh/Victim;",
        ".field static V:I\n.method static constructor <clinit>()V\n    .registers 1\n    \
         const/16 v0, 0x2a\n    sput v0, Lh/Victim;->V:I\n    return-void\n.end method\n",
    ));
    out
}

#[test]
fn init_purity_cannot_exhaust_the_merge() {
    // A0Loop's <clinit> reruns once per class it instantiates: with the whole budget it is
    // init-pure; with a budget its eight runs exceed, init-purity stops (A0Loop is not
    // init-pure) and the merge keeps every static it recorded.
    with_sources(&purity_reruns(100_000), 26, |p| {
        let (full, used) = facts_merged_with(p, PLAN_FUEL);
        assert!(full.init_pure(ty(p, "Lh/A0Loop;")), "decided after reruns");
        assert!(used > 8 * 400_000, "eight runs: {used}");
        let (low, _) = facts_merged_with(p, used / 2);
        assert!(!low.exhausted());
        assert_eq!(
            value(&low, p, "Lh/Victim;", "V", "I"),
            Some(&WireValue::Int(42))
        );
        assert!(!low.init_pure(ty(p, "Lh/A0Loop;")));
        assert_subset(&low, &full, "init-purity budget");
    });
}

#[test]
fn hierarchies_past_the_walk_bounds_answer_conservatively() {
    // D = C4097 has 4,097 program superclasses. C0's <clinit> reads D.f through R.read and
    // C0 declares a finaliser: neither may be lost past a bound of 4,096.
    let depth = 4097usize;
    let mut src = vec![plain(
        "Lt/C0;",
        &format!(
            ".method static constructor <clinit>()V\n    .registers 0\n    \
             invoke-static {{}}, Lt/R;->read()V\n    return-void\n.end method\n\
             .method protected finalize()V\n    .registers 1\n    return-void\n.end method\n{}",
            ctor("Ljava/lang/Object;", 1, "")
        ),
    )];
    for k in 1..depth {
        let sup = format!("Lt/C{};", k - 1);
        src.push(class(
            &format!("Lt/C{k};"),
            "public",
            &sup,
            &ctor(&sup, 1, ""),
        ));
    }
    let sup = format!("Lt/C{};", depth - 1);
    src.push(class(
        "Lt/D;",
        "public",
        &sup,
        &format!(
            ".field static f:I\n.field final s:Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 1\n    const/4 v0, 0x5\n    \
             sput v0, Lt/D;->f:I\n    return-void\n.end method\n{}",
            ctor(
                &sup,
                2,
                "    const-string v0, \"S\"\n    iput-object v0, p0, Lt/D;->s:Ljava/lang/String;\n"
            )
        ),
    ));
    src.push(plain(
        "Lt/R;",
        ".method static read()V\n    .registers 1\n    sget v0, Lt/D;->f:I\n    return-void\n\
         .end method\n",
    ));
    probe(&src, 26, |p, f| {
        let d = field(p, "Lt/D;", "f", "I");
        assert_eq!(f.static_fact(d).map(|s| &s.value), Some(&WireValue::Int(5)));
        assert_eq!(f.static_value(d, method(p, "Lt/R;", "read", "()V")), None);
        assert!(f.class(ty(p, "Lt/D;")).is_some_and(|c| c.during_everything));
        assert_eq!(instance(f, p, "Lt/D;", "s"), None);
    });
}

#[test]
fn a_constant_naming_a_program_subclass_disqualifies_an_instance_string() {
    let cs = |name: &str| {
        plain(
            name,
            &format!(
                ".field final s:Ljava/lang/String;\n{}",
                ctor(
                    "Ljava/lang/Object;",
                    2,
                    &format!(
                        "    const-string v0, \"C\"\n    \
                         iput-object v0, p0, {name}->s:Ljava/lang/String;\n"
                    )
                )
            ),
        )
    };
    let src = vec![
        cs("Lp/Cs;"),
        class("Lp/CsSub;", "public", "Lp/Cs;", &ctor("Lp/Cs;", 1, "")),
        cs("Lp/CsOk;"),
        class(
            "Lp/CsOkSub;",
            "public",
            "Lp/CsOk;",
            &ctor("Lp/CsOk;", 1, ""),
        ),
        plain(
            "Lp/Alloc;",
            ".method public static make()Ljava/lang/Class;\n    .registers 1\n\
                 const-string v0, \"p.CsSub\"\n\
                 invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;\n\
                 move-result-object v0\n    return-object v0\n.end method\n",
        ),
    ];
    probe(&src, 26, |p, f| {
        assert_eq!(instance(f, p, "Lp/Cs;", "s"), None);
        assert_eq!(instance(f, p, "Lp/CsOk;", "s").as_deref(), Some("C"));
    });
}

#[test]
fn a_modelled_constructor_given_a_program_char_sequence_may_call_back() {
    let src = vec![
        plain(
            "Lp/Dq;",
            ".field static K:I\n\
             .method static constructor <clinit>()V\n    .registers 3\n\
                 new-instance v0, Ljava/lang/StringBuilder;\n    new-instance v1, Lp/Sq;\n\
                 invoke-direct {v1}, Lp/Sq;-><init>()V\n\
                 invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/CharSequence;)V\n\
                 const/4 v2, 0x7\n    sput v2, Lp/Dq;->K:I\n    return-void\n.end method\n",
        ),
        class(
            "Lp/Sq;",
            "public",
            "Ljava/lang/Object;",
            &format!(
                ".implements Ljava/lang/CharSequence;\n{}\
                 .method public length()I\n    .registers 2\n    sget v0, Lp/Dq;->K:I\n    \
                 return v0\n.end method\n\
                 .method public charAt(I)C\n    .registers 3\n    const/16 v0, 0x61\n    \
                 return v0\n.end method\n\
                 .method public subSequence(II)Ljava/lang/CharSequence;\n    .registers 3\n    \
                 return-object p0\n.end method\n\
                 .method public toString()Ljava/lang/String;\n    .registers 2\n    \
                 const-string v0, \"q\"\n    return-object v0\n.end method\n",
                ctor("Ljava/lang/Object;", 1, "")
            ),
        ),
    ];
    // The strict rules follow the callback edge; trust-statics (rule (c)) does not, and the
    // read in Sq.length then rests on rule (c).
    probe_both(&src, 26, |p, f, t| {
        let k = field(p, "Lp/Dq;", "K", "I");
        assert_eq!(f.static_fact(k).map(|s| &s.value), Some(&WireValue::Int(7)));
        let length = method(p, "Lp/Sq;", "length", "()I");
        assert!(f.may_run_during_init(ty(p, "Lp/Dq;"), length));
        assert_eq!(f.static_value(k, length), None);
        assert!(!t.may_run_during_init(ty(p, "Lp/Dq;"), length));
        assert_eq!(t.static_value(k, length), Some(&WireValue::Int(7)));
        assert_eq!(
            t.read_trust(k, length),
            Some(dexrs_deobf::TrustRule::Callbacks)
        );
    });
}

#[test]
fn method_handle_fields_reflective_lookups_and_loaders_follow_their_rules() {
    // DEOBF 4.3: a field a method handle names has an untrusted write; 4.4: a reflective
    // lookup on a class makes its arrays mutable (not its scalars); 4.1: the methods that
    // construct a class loader are reported.
    let src = vec![
        plain(
            "Lp/Hd;",
            ".field static K:I\n.field static L:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const/4 v0, 0x5\n    sput v0, Lp/Hd;->K:I\n    const/4 v0, 0x6\n\
                 sput v0, Lp/Hd;->L:I\n    return-void\n.end method\n\
             .method public static mk()Ljava/lang/invoke/MethodHandle;\n    .registers 1\n\
                 const-method-handle v0, static-put@Lp/Hd;->K:I\n    return-object v0\n\
             .end method\n",
        ),
        plain(
            "Lp/Lk;",
            ".field static T:[I\n.field static U:I\n\
             .method static constructor <clinit>()V\n    .registers 1\n\
                 const/4 v0, 0x2\n    new-array v0, v0, [I\n    fill-array-data v0, :t\n\
                 sput-object v0, Lp/Lk;->T:[I\n    const/4 v0, 0x3\n    sput v0, Lp/Lk;->U:I\n\
                 return-void\n\
                 :t\n    .array-data 4\n        0x1\n        0x2\n    .end array-data\n\
             .end method\n",
        ),
        plain(
            "Lp/Lk2;",
            ".method public static look()Ljava/lang/reflect/Field;\n    .registers 2\n\
                 const-class v0, Lp/Lk;\n    const-string v1, \"T\"\n\
                 invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n\
                 move-result-object v0\n    return-object v0\n.end method\n",
        ),
        plain(
            "Lp/Ld;",
            ".method public static load()V\n    .registers 5\n\
                 new-instance v0, Ldalvik/system/DexClassLoader;\n    const-string v1, \"/x\"\n\
                 const/4 v2, 0x0\n    const/4 v3, 0x0\n    const/4 v4, 0x0\n\
                 invoke-direct {v0, v1, v2, v3, v4}, Ldalvik/system/DexClassLoader;-><init>(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V\n\
                 return-void\n.end method\n",
        ),
    ];
    probe(&src, 28, |p, f| {
        assert_eq!(value(f, p, "Lp/Hd;", "K", "I"), None);
        assert_eq!(value(f, p, "Lp/Hd;", "L", "I"), Some(&WireValue::Int(6)));
        assert_eq!(value(f, p, "Lp/Lk;", "T", "[I"), None);
        assert_eq!(value(f, p, "Lp/Lk;", "U", "I"), Some(&WireValue::Int(3)));
        assert_eq!(
            f.loader_methods().collect::<Vec<_>>(),
            [method(p, "Lp/Ld;", "load", "()V")]
        );
    });
}

/// A program with `Lp/Kept;` storing 5 and `Lp/W;` holding `poke`, whose body is `write`.
fn poison_all(params: &str, regs: u32, write: &str) -> Vec<(String, String)> {
    vec![
        plain(
            "Lp/Kept;",
            ".field static K:I\n.method static constructor <clinit>()V\n    .registers 1\n    \
             const/4 v0, 0x5\n    sput v0, Lp/Kept;->K:I\n    return-void\n.end method\n",
        ),
        plain(
            "Lp/W;",
            &format!(
                ".method public static poke({params})V\n    .registers {regs}\n{write}    \
                 return-void\n.end method\n"
            ),
        ),
    ]
}

#[test]
fn unsafe_var_handle_and_field_updater_writes_follow_the_p18_rule() {
    let cases = [
        (
            "Unsafe.putInt",
            poison_all(
                "Lsun/misc/Unsafe;",
                6,
                "    const/4 v0, 0x0\n    const-wide/16 v1, 0x8\n    const/16 v3, 0x9\n    \
                 invoke-virtual {p0, v0, v1, v2, v3}, Lsun/misc/Unsafe;->putInt(Ljava/lang/Object;JI)V\n",
            ),
        ),
        (
            "VarHandle.set",
            poison_all(
                "Ljava/lang/invoke/VarHandle;",
                2,
                "    const/16 v0, 0x9\n    \
                 invoke-polymorphic {p0, v0}, Ljava/lang/invoke/VarHandle;->set([Ljava/lang/Object;)V, (I)V\n",
            ),
        ),
        (
            "AtomicIntegerFieldUpdater.set",
            poison_all(
                "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;",
                3,
                "    const/4 v0, 0x0\n    const/16 v1, 0x9\n    \
                 invoke-virtual {p0, v0, v1}, Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;->set(Ljava/lang/Object;I)V\n",
            ),
        ),
    ];
    // Run P4 (§4.3): with the strict rules, an unresolved VarHandle write reaches every
    // non-final field, statics included; an Unsafe or updater write reaches statics only
    // while §3.6 P18 is unconfirmed (its fallback). With trust-statics (rule (a)) none
    // reaches a static.
    for (what, src) in cases {
        probe_both(&src, 26, |p, f, t| {
            let reaches_statics = what == "VarHandle.set" || !dexrs_deobf::platform::p18_holds(21);
            if reaches_statics {
                assert_eq!(value(f, p, "Lp/Kept;", "K", "I"), None, "{what}");
            } else {
                assert_eq!(
                    value(f, p, "Lp/Kept;", "K", "I"),
                    Some(&WireValue::Int(5)),
                    "{what}"
                );
            }
            assert_eq!(
                value(t, p, "Lp/Kept;", "K", "I"),
                Some(&WireValue::Int(5)),
                "{what}"
            );
            assert_eq!(t.unresolved_writes().len(), 1, "{what}");
            let w = f.unresolved_writes();
            assert_eq!(w.len(), 1, "{what}");
            assert_eq!(
                w[0].method,
                method(
                    p,
                    "Lp/W;",
                    "poke",
                    &format!(
                        "({})V",
                        match what {
                            "Unsafe.putInt" => "Lsun/misc/Unsafe;",
                            "VarHandle.set" => "Ljava/lang/invoke/VarHandle;",
                            _ => "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;",
                        }
                    )
                )
            );
        });
    }
    // The control: without the write, Kept.K is recorded.
    probe(&poison_all("", 0, ""), 26, |p, f| {
        assert_eq!(value(f, p, "Lp/Kept;", "K", "I"), Some(&WireValue::Int(5)));
    });
}

#[test]
fn during_past_its_limit_counts_as_every_method() {
    // Dl's <clinit> stores a value and then reaches more than 4,096 methods.
    let mut src = many_strings(4200, 0);
    src.push(plain(
        "Lh/Dl;",
        ".field static V:I\n.method static constructor <clinit>()V\n    .registers 1\n    \
         const/4 v0, 0x3\n    sput v0, Lh/Dl;->V:I\n    invoke-static {}, Lh/Big;->go()V\n    \
         return-void\n.end method\n.method public static read()I\n    .registers 1\n    \
         sget v0, Lh/Dl;->V:I\n    return v0\n.end method\n",
    ));
    probe(&src, 26, |p, f| {
        let v = field(p, "Lh/Dl;", "V", "I");
        assert_eq!(f.static_fact(v).map(|s| &s.value), Some(&WireValue::Int(3)));
        assert!(
            f.class(ty(p, "Lh/Dl;"))
                .is_some_and(|c| c.during_everything)
        );
        assert_eq!(f.static_value(v, method(p, "Lh/Dl;", "read", "()I")), None);
    });
}

#[test]
fn a_spinning_initialiser_stops_at_the_simulation_and_init_purity_caps() {
    // Spin's <clinit> stores K, then calls a method that loops past both caps (20,000,000
    // units each): the simulation stops there and keeps K, the class's scan goes on, and
    // the init-purity decision gives up within its allowance.
    const CAP: u64 = 20_000_000;
    let src = vec![plain(
        "Lh/Spin;",
        ".field static K:Ljava/lang/String;\n.field static N:I\n\
         .method static constructor <clinit>()V\n    .registers 1\n\
             const-string v0, \"k\"\n    sput-object v0, Lh/Spin;->K:Ljava/lang/String;\n\
             invoke-static {}, Lh/Spin;->spin()I\n    move-result v0\n\
             sput v0, Lh/Spin;->N:I\n    return-void\n.end method\n\
         .method static spin()I\n    .registers 2\n    const/4 v0, 0x0\n\
             const v1, 0x7fffffff\n    :loop\n    if-ge v0, v1, :done\n\
             add-int/lit8 v0, v0, 0x1\n    goto :loop\n    :done\n    return v0\n.end method\n",
    )];
    with_sources(&src, 26, |p| {
        let scan = scan_fuel(p, "Lh/Spin;");
        assert!((CAP..CAP + 1_000_000).contains(&scan), "scan fuel {scan}");
        let (f, merge) = facts_merged_with(p, PLAN_FUEL);
        assert_eq!(f.unscanned().len(), 0);
        assert_eq!(
            value(&f, p, "Lh/Spin;", "K", "Ljava/lang/String;"),
            Some(&string("k"))
        );
        assert_eq!(value(&f, p, "Lh/Spin;", "N", "I"), None);
        assert!(!f.init_pure(ty(p, "Lh/Spin;")));
        assert!(
            (CAP..CAP + 1_000_000).contains(&merge),
            "merge fuel {merge}"
        );
    });
}

#[test]
fn rule_three_follows_strings_stored_by_nested_helpers() {
    // <clinit> calls init$0, which calls peek() (it reads S) and then init$1, which stores
    // S: the store is the nested helper's, and the call before it reads the field.
    let src = vec![plain(
        "Lp/Nh;",
        ".field static S:Ljava/lang/String;\n.field static T:Ljava/lang/String;\n\
         .method static constructor <clinit>()V\n    .registers 0\n\
             invoke-static {}, Lp/Nh;->init$0()V\n    return-void\n.end method\n\
         .method static init$0()V\n    .registers 1\n\
             const-string v0, \"t\"\n    sput-object v0, Lp/Nh;->T:Ljava/lang/String;\n\
             invoke-static {}, Lp/Nh;->peek()Ljava/lang/String;\n    move-result-object v0\n\
             invoke-static {}, Lp/Nh;->init$1()V\n    return-void\n.end method\n\
         .method static init$1()V\n    .registers 1\n\
             const-string v0, \"s\"\n    sput-object v0, Lp/Nh;->S:Ljava/lang/String;\n\
             return-void\n.end method\n\
         .method static peek()Ljava/lang/String;\n    .registers 1\n\
             sget-object v0, Lp/Nh;->S:Ljava/lang/String;\n    return-object v0\n.end method\n",
    )];
    probe(&src, 26, |p, f| {
        // The helpers ran exactly: T, stored first and read by nothing, is kept.
        assert_eq!(
            value(f, p, "Lp/Nh;", "T", "Ljava/lang/String;"),
            Some(&string("t"))
        );
        let s = field(p, "Lp/Nh;", "S", "Ljava/lang/String;");
        assert_eq!(f.static_fact(s), None);
        assert!(f.clinit_order_refusals().iter().any(|r| r.field == Some(s)));
    });
}
