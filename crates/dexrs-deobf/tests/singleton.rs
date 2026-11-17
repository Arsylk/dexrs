//! Singletons (`docs/DEOBF.md` §10.6): `static final T X = new T(<constants>)` in the
//! straight-line prefix of `<clinit>`, built by interpreting `T.<init>` in the merge, frozen,
//! and read through by the evaluator. One test per rule, positive and negative, over smali
//! programs (`tests/data/singleton`, assembled with the jadx distribution's `smali` jar; the
//! tests skip, saying why, without it or `java`) and the deobf fixtures (`op.Sbox`, the
//! negative site `op.Leaky`, the `IMPL` of `StringFog` and of the scratch set); determinism at 1 and
//! 16 threads; a hostile constructor against fuel.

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
    CallArg, CallOutcome, DeobfOptions, EvalCx, EvalFacts, Evaluator, Provenance, Reason, Returned,
    RootCall,
};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Program};
use dexrs_plugin::{WireArray, WireValue};

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

/// The assembled program of `tests/data/singleton/<dir>`, once per directory and test binary.
fn singleton_dex(dir: &'static str) -> Option<&'static [u8]> {
    static MAIN: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static SPIN: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let cell = if dir == "main" { &MAIN } else { &SPIN };
    cell.get_or_init(|| {
        assemble_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/data/singleton")
                .join(dir),
            26,
        )
    })
    .as_deref()
}

fn with_singletons<R>(f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    Some(with_dex(singleton_dex("main")?, f))
}

/// Calls static `class.name(desc)` with `args` over `facts`.
fn call(
    p: &Program<'_>,
    facts: &EvalFacts,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<WireValue>,
) -> CallOutcome {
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

#[allow(
    clippy::unnecessary_wraps,
    reason = "compared with a call's result, which is a Result"
)]
fn value(v: WireValue) -> Result<Returned, dexrs_deobf::Refusal> {
    Ok(Returned::Value {
        value: v,
        provenance: Provenance::NotArray,
    })
}

#[test]
fn a_singleton_is_built_by_its_constructor_and_read_through() {
    with_singletons(|p| {
        let f = facts(p);
        let c = "Lsg/Box;";
        let x = field(p, c, "I", c);
        assert_eq!(f.singleton_class(x), Some(ty(p, c)));
        // The constructor's construction-only mix() added 10 to t[0].
        assert_eq!(
            f.frozen_field(x, field(p, c, "t", "[I")),
            Some(&WireValue::Array(WireArray::Int(vec![11, 2, 3])))
        );
        assert_eq!(
            f.frozen_field(x, field(p, c, "k", "Ljava/lang/String;")),
            Some(&string("key"))
        );
        assert_eq!(
            f.frozen_field(x, field(p, c, "n", "I")),
            Some(&WireValue::Int(5))
        );
        // m is never stored: its default.
        assert_eq!(
            f.frozen_field(x, field(p, c, "m", "I")),
            Some(&WireValue::Int(0))
        );
        // Reads through the object fold.
        assert_eq!(
            call(p, &f, c, "f", "(I)I", vec![WireValue::Int(0)]).result,
            value(WireValue::Int(16))
        );
        assert_eq!(
            call(p, &f, c, "f", "(I)I", vec![WireValue::Int(2)]).result,
            value(WireValue::Int(8))
        );
        assert_eq!(
            call(p, &f, c, "key", "()Ljava/lang/String;", vec![]).result,
            value(string("key"))
        );
        assert_eq!(
            call(p, &f, c, "m", "()I", vec![]).result,
            value(WireValue::Int(0))
        );
        // Two reads of the frozen array are one array (§10.6: every read is a copy of the
        // facts' value, one per evaluation).
        assert_eq!(
            call(p, &f, c, "same", "()Z", vec![]).result,
            value(WireValue::Boolean(true))
        );
        // Without the facts the static read refuses.
        let none = EvalFacts::new();
        assert!(
            call(p, &none, c, "f", "(I)I", vec![WireValue::Int(0)])
                .result
                .is_err()
        );
    });
}

#[test]
fn two_singletons_of_one_class_are_read_each_through_its_own_object() {
    with_singletons(|p| {
        let f = facts(p);
        let c = "Lsg/Pair;";
        let (sa, sb) = (field(p, c, "A", c), field(p, c, "B", c));
        let num = field(p, c, "n", "I");
        assert_eq!(f.frozen_field(sa, num), Some(&WireValue::Int(1)));
        assert_eq!(f.frozen_field(sb, num), Some(&WireValue::Int(2)));
        // One evaluation reads both objects, in either order, each as its own value.
        assert_eq!(
            call(p, &f, c, "both", "()I", vec![]).result,
            value(WireValue::Int(12))
        );
        assert_eq!(
            call(p, &f, c, "swapped", "()I", vec![]).result,
            value(WireValue::Int(21))
        );
        // The array field both objects hold is readable through neither.
        let arr = field(p, c, "t", "[I");
        assert_eq!(f.frozen_field(sa, arr), None);
        assert_eq!(f.frozen_field(sb, arr), None);
        let out = call(p, &f, c, "arrays", "()I", vec![]).result;
        assert!(
            matches!(&out, Err(r) if r.reason == Reason::Mutable),
            "{out:?}"
        );
    });
}

#[test]
fn fields_written_or_leaked_after_construction_are_not_read() {
    with_singletons(|p| {
        let f = facts(p);
        let c = "Lsg/Leak;";
        let x = field(p, c, "I", c);
        assert_eq!(f.singleton_class(x), Some(ty(p, c)));
        // poke() writes t of a built object; setN() stores n outside a constructor.
        assert_eq!(f.frozen_field(x, field(p, c, "t", "[I")), None);
        assert_eq!(f.frozen_field(x, field(p, c, "n", "I")), None);
        assert_eq!(
            f.frozen_field(x, field(p, c, "k", "Ljava/lang/String;")),
            Some(&string("leak"))
        );
        let out = call(p, &f, c, "f", "(I)I", vec![WireValue::Int(0)]);
        assert_eq!(out.result.map_err(|r| r.reason), Err(Reason::Mutable));
        assert_eq!(
            call(p, &f, c, "key", "()Ljava/lang/String;", vec![]).result,
            value(string("leak"))
        );
        // mix() also runs on another object (use): it is not construction-only.
        let h = "Lsg/Hand;";
        let hx = field(p, h, "I", h);
        assert_eq!(f.singleton_class(hx), Some(ty(p, h)));
        assert_eq!(f.frozen_field(hx, field(p, h, "t", "[I")), None);
    });
}

#[test]
fn candidates_that_break_a_condition_are_not_frozen() {
    with_singletons(|p| {
        let f = facts(p);
        for (class, why) in [
            ("Lsg/NoFinal;", "the static is not final"),
            ("Lsg/Twice;", "the static is stored again outside <clinit>"),
            ("Lsg/Used;", "the object has another use before its store"),
            ("Lsg/Later;", "its array argument is written after the call"),
        ] {
            let x = field(p, class, "I", class);
            assert_eq!(f.singleton_class(x), None, "{class}: {why}");
        }
    });
}

#[test]
fn a_read_that_may_run_during_the_initialisation_does_not_see_the_singleton() {
    with_singletons(|p| {
        let f = facts(p);
        let c = "Lsg/Order;";
        let x = field(p, c, "I", c);
        assert_eq!(f.singleton_class(x), Some(ty(p, c)));
        // g() runs from <clinit>: rule 2 of §4.6.
        assert_eq!(f.singleton(x, method(p, c, "g", "()I")), None);
        assert_eq!(f.singleton(x, method(p, c, "h", "()I")), Some(ty(p, c)));
        assert_eq!(
            call(p, &f, c, "h", "()I", vec![]).result,
            value(WireValue::Int(7))
        );
        assert!(call(p, &f, c, "g", "()I", vec![]).result.is_err());
    });
}

#[test]
fn an_object_of_another_init_pure_class_is_built_in_the_merge() {
    with_singletons(|p| {
        let f = facts(p);
        let c = "Lsg/Other;";
        let x = field(p, c, "IMPL", "Lsg/Impl;");
        assert_eq!(f.singleton_class(x), Some(ty(p, "Lsg/Impl;")));
        // The call on the frozen object dispatches without the receiver (Impl is final).
        assert_eq!(
            call(p, &f, c, "twice", "(I)I", vec![WireValue::Int(21)]).result,
            value(WireValue::Int(42))
        );
    });
}

#[test]
fn a_hostile_constructor_runs_out_of_its_own_fuel() {
    let Some(dex) = singleton_dex("spin") else {
        return;
    };
    with_dex(dex, |p| {
        let (f, used) = facts_merged_with(p, PLAN_FUEL);
        let x = field(p, "Lsg/SpinHost;", "I", "Lsg/Spin;");
        assert_eq!(f.singleton_class(x), None);
        // The construction stopped at its own bound, and the merge went on.
        assert!((20_000_000..PLAN_FUEL).contains(&used), "merge fuel {used}");
        assert!(!f.exhausted());
    });
}

#[test]
fn the_singletons_are_the_same_at_1_and_16_threads_and_subset_on_short_budgets() {
    with_singletons(|p| {
        let one = facts_with(p, &[], 1);
        let many = facts_with(p, &[], 16);
        assert_eq!(one, many);
        for budget in [0u64, 1, 1_000, 100_000, 1_000_000, 10_000_000] {
            let (low, _) = facts_merged_with(p, budget);
            assert_subset(&low, &one, &format!("merge budget {budget}"));
        }
    });
}

#[test]
fn the_fixture_singletons_and_the_leaky_negative_site() {
    let opaque = fixture("deobf-opaque.dex");
    if !opaque.is_file() {
        eprintln!("skipped: no {}", opaque.display());
        return;
    }
    with_program(&opaque, |p| {
        let f = facts(p);
        let s = "Lop/Sbox;";
        let x = field(p, s, "INSTANCE", s);
        assert_eq!(f.singleton_class(x), Some(ty(p, s)));
        assert_eq!(
            f.frozen_field(x, field(p, s, "t", "[[I")),
            Some(&WireValue::Array(WireArray::Ref {
                ty: "[[I".into(),
                items: vec![
                    WireValue::Array(WireArray::Int(vec![7, 11, 13, 17])),
                    WireValue::Array(WireArray::Int(vec![19, 23, 29, 31])),
                ],
            }))
        );
        // Sbox.f(x) = t[0][x & 3] + t[1][(x >>> 2) & 3].
        assert_eq!(
            call(p, &f, s, "f", "(I)I", vec![WireValue::Int(1)]).result,
            value(WireValue::Int(30))
        );
        // Leaky's table can change after construction (poke): never read.
        let l = "Lop/Leaky;";
        let lx = field(p, l, "INSTANCE", l);
        assert_eq!(f.frozen_field(lx, field(p, l, "t", "[I")), None);
        assert!(
            call(p, &f, l, "f", "(I)I", vec![WireValue::Int(1)])
                .result
                .is_err()
        );
    });
    for (set, class, name, ty_) in [
        (
            "deobf-stringfog.dex",
            "Lcom/yausername/youtubedl_android/StringFog;",
            "IMPL",
            "Lcom/github/megatronking/stringfog/xor/StringFogImpl;",
        ),
        ("deobf-scratch.dex", "Lobf/Api;", "IMPL", "Lobf/Unfog;"),
    ] {
        let path = fixture(set);
        if !path.is_file() {
            continue;
        }
        with_program(&path, |p| {
            let f = facts(p);
            let x = field(p, class, name, ty_);
            assert_eq!(f.singleton_class(x), Some(ty(p, ty_)), "{set}");
        });
    }
}

#[test]
fn stringfog_decrypt_folds_through_its_singleton() {
    let path = fixture("deobf-stringfog.dex");
    if !path.is_file() {
        eprintln!("skipped: no {}", path.display());
        return;
    }
    with_program(&path, |p| {
        let f = facts(p);
        let bytes = |v: &[i8]| CallArg::array(WireValue::Array(WireArray::Byte(v.to_vec())), true);
        let opts = DeobfOptions::from_plugin(&options(&[]));
        let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &f,
            opts: &opts,
            lift: &l,
        });
        let m = method(
            p,
            "Lcom/yausername/youtubedl_android/StringFog;",
            "decrypt",
            "([B[B)Ljava/lang/String;",
        );
        let site = method(p, "Lsf/fixture/Use;", "param", "()Ljava/lang/String;");
        let out = ev.call(
            &RootCall {
                site,
                kind: InvokeKind::Static,
                method: m,
                args: vec![
                    bytes(&[-39, 97]),
                    bytes(&[-80, 5, 64, -54, 32, 100, -51, -128]),
                ],
            },
            &mut Fuel::new(10_000_000),
        );
        assert_eq!(out.result, value(string("id")), "stringfog-01's value");
    });
}

/// A smali class `name` (a descriptor) with `body`, final, extending `Object`.
fn class_src(name: &str, body: &str) -> (String, String) {
    let file = format!(
        "{}.smali",
        name.trim_start_matches('L')
            .trim_end_matches(';')
            .replace('/', "_")
    );
    (
        file,
        format!(".class public final {name}\n.super Ljava/lang/Object;\n{body}"),
    )
}

/// `static final S I = new S("k")`, whose constructor runs `extra` after storing `k`, and a
/// reader `key()` of `I.k`.
fn holder(name: &str, regs: u32, extra: &str) -> (String, String) {
    class_src(
        name,
        &format!(
            ".field static final I:{name}\n.field final k:Ljava/lang/String;\n\
             .method static constructor <clinit>()V\n    .registers 2\n    \
             new-instance v0, {name}\n    const-string v1, \"k\"\n    \
             invoke-direct {{v0, v1}}, {name}-><init>(Ljava/lang/String;)V\n    \
             sput-object v0, {name}->I:{name}\n    return-void\n.end method\n\
             .method constructor <init>(Ljava/lang/String;)V\n    .registers {regs}\n    \
             invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    \
             iput-object p1, p0, {name}->k:Ljava/lang/String;\n{extra}    return-void\n\
             .end method\n\
             .method public static key()Ljava/lang/String;\n    .registers 1\n    \
             sget-object v0, {name}->I:{name}\n    iget-object v0, v0, {name}->k:Ljava/lang/String;\n    \
             return-object v0\n.end method\n"
        ),
    )
}

#[test]
fn a_construction_that_stores_outside_its_object_or_names_a_later_api_builds_nothing() {
    let src = vec![
        // The control: nothing but its own field.
        holder("Lsx/Ok;", 2, ""),
        // A store into a static: the construction refuses (§5.2), nothing is frozen.
        holder(
            "Lsx/Out;",
            2,
            "    sput-object p1, Lsx/Sink;->S:Ljava/lang/String;\n",
        ),
        class_src("Lsx/Sink;", ".field static S:Ljava/lang/String;\n"),
        // String.repeat is API 33: at min-sdk 21 the original's initialisation may fail.
        holder(
            "Lsx/Api;",
            3,
            "    const/4 v0, 0x2\n    invoke-virtual {p1, v0}, Ljava/lang/String;->repeat(I)Ljava/lang/String;\n",
        ),
    ];
    let _ = with_sources(&src, 26, |p| {
        let f = facts(p);
        for (c, frozen) in [("Lsx/Ok;", true), ("Lsx/Out;", false), ("Lsx/Api;", false)] {
            let x = field(p, c, "I", c);
            assert_eq!(f.singleton_class(x).is_some(), frozen, "{c}");
        }
        let ok = field(p, "Lsx/Ok;", "I", "Lsx/Ok;");
        assert_eq!(
            f.frozen_field(ok, field(p, "Lsx/Ok;", "k", "Ljava/lang/String;")),
            Some(&string("k"))
        );
        assert_eq!(
            call(p, &f, "Lsx/Ok;", "key", "()Ljava/lang/String;", vec![]).result,
            value(string("k"))
        );
        // At min-sdk 33 the API's object is built.
        let high = facts_with(p, &["string-decrypt.min-sdk=33"], 2);
        let api = field(p, "Lsx/Api;", "I", "Lsx/Api;");
        assert!(high.singleton_class(api).is_some());
    });
}

#[test]
fn an_unresolved_reflective_write_leaves_the_object_frozen_but_its_fields_unread() {
    // poke(o, name) writes a field Field.set cannot resolve, of any class: k may be written
    // after the construction, so a read through the object does not see it (§4.3).
    let src = vec![
        holder("Lsx/R;", 2, ""),
        class_src(
            "Lsx/W;",
            ".method public static poke(Ljava/lang/Object;Ljava/lang/String;)V\n    .registers 4\n    \
             invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;\n    \
             move-result-object v0\n    \
             invoke-virtual {v0, p1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;\n    \
             move-result-object v0\n    const-string v1, \"x\"\n    \
             invoke-virtual {v0, p0, v1}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V\n    \
             return-void\n.end method\n",
        ),
    ];
    let _ = with_sources(&src, 26, |p| {
        let f = facts(p);
        let x = field(p, "Lsx/R;", "I", "Lsx/R;");
        assert!(f.singleton_class(x).is_some());
        assert_eq!(
            f.frozen_field(x, field(p, "Lsx/R;", "k", "Ljava/lang/String;")),
            None
        );
        let out = call(p, &f, "Lsx/R;", "key", "()Ljava/lang/String;", vec![]);
        assert_eq!(out.result.map_err(|r| r.reason), Err(Reason::Mutable));
    });
}

/// `static final T I = new T(new int[1])` in class `name`, whose constructor stores the
/// array into `t` and calls `this.$b()`; `$b()` calls `this.$a()`, which bumps `t[0]`; `r()`
/// reads `I.t[0]`. With `poke`, the static `$0()` runs `I.$b()` on the finished object.
fn bumped(name: &str, field: &str, poke: bool) -> (String, String) {
    let mut body = format!(
        ".field static final I:{name}\n.field final {field}:[I\n\
         .method static constructor <clinit>()V\n    .registers 2\n    const/4 v0, 0x1\n    \
         new-array v0, v0, [I\n    new-instance v1, {name}\n    \
         invoke-direct {{v1, v0}}, {name}-><init>([I)V\n    sput-object v1, {name}->I:{name}\n    \
         return-void\n.end method\n\
         .method constructor <init>([I)V\n    .registers 2\n    \
         invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    \
         iput-object p1, p0, {name}->{field}:[I\n    invoke-virtual {{p0}}, {name}->$b()V\n    \
         return-void\n.end method\n\
         .method public final $b()V\n    .registers 1\n    invoke-virtual {{p0}}, {name}->$a()V\n    \
         return-void\n.end method\n\
         .method public final $a()V\n    .registers 4\n    iget-object v0, p0, {name}->{field}:[I\n    \
         const/4 v1, 0x0\n    aget v2, v0, v1\n    add-int/lit8 v2, v2, 0x1\n    aput v2, v0, v1\n    \
         return-void\n.end method\n\
         .method public static r()I\n    .registers 2\n    sget-object v0, {name}->I:{name}\n    \
         iget-object v0, v0, {name}->{field}:[I\n    const/4 v1, 0x0\n    aget v0, v0, v1\n    \
         return v0\n.end method\n"
    );
    if poke {
        use std::fmt::Write as _;
        let _ = write!(
            body,
            ".method public static $0()V\n    .registers 1\n    sget-object v0, {name}->I:{name}\n    \
             invoke-virtual {{v0}}, {name}->$b()V\n    return-void\n.end method\n"
        );
    }
    class_src(name, &body)
}

/// A class `name` whose static `poke()` runs `Lrv/T;.I.$b()` after the construction.
fn outsider(name: &str) -> (String, String) {
    class_src(
        name,
        ".method public static poke()V\n    .registers 1\n    sget-object v0, Lrv/T;->I:Lrv/T;\n    \
         invoke-virtual {v0}, Lrv/T;->$b()V\n    return-void\n.end method\n",
    )
}

#[test]
fn a_call_on_the_finished_object_is_seen_whatever_the_order_and_shared_signatures() {
    // What each program holds, and whether T.t stays readable.
    type Case = (&'static str, Vec<(String, String)>, bool);
    // rv/Q is another singleton whose own $b()V writes its own array, so $b()V is examined
    // before T.$b becomes a method asked about (T.$b only joins as the on-this caller of
    // T.$a). Every call that may reach T.$b must still count, whether the class making it
    // is scanned before T, after it, or is T itself.
    let q = {
        let mut src = bumped("Lrv/Q;", "q", false);
        // Q's $b writes q directly, so that $b()V is asked about from the first round.
        src.1 = src.1.replace(
            ".method public final $b()V\n    .registers 1\n    invoke-virtual {p0}, Lrv/Q;->$a()V\n",
            ".method public final $b()V\n    .registers 3\n    iget-object v0, p0, Lrv/Q;->q:[I\n    \
             const/4 v1, 0x0\n    aput v1, v0, v1\n    invoke-virtual {p0}, Lrv/Q;->$a()V\n",
        );
        src
    };
    let holder = "Lrv/T;";
    let cases: Vec<Case> = vec![
        (
            "no call after the construction",
            vec![bumped(holder, "t", false)],
            true,
        ),
        (
            "same, with Q",
            vec![bumped(holder, "t", false), q.clone()],
            true,
        ),
        ("T.$0, without Q", vec![bumped(holder, "t", true)], false),
        (
            "T.$0, with Q",
            vec![bumped(holder, "t", true), q.clone()],
            false,
        ),
        (
            "La/Out; (before T), with Q",
            vec![bumped(holder, "t", false), q.clone(), outsider("La/Out;")],
            false,
        ),
        (
            "Lz/Out; (after T), with Q",
            vec![bumped(holder, "t", false), q.clone(), outsider("Lz/Out;")],
            false,
        ),
        (
            "La/Out; (before T), without Q",
            vec![bumped(holder, "t", false), outsider("La/Out;")],
            false,
        ),
    ];
    for (what, src, readable) in cases {
        let _ = with_sources(&src, 26, |p| {
            let f = facts(p);
            let x = field(p, holder, "I", holder);
            assert_eq!(f.singleton_class(x), Some(ty(p, holder)), "{what}");
            let arr = f.frozen_field(x, field(p, holder, "t", "[I"));
            let out = call(p, &f, holder, "r", "()I", vec![]).result;
            if readable {
                assert_eq!(
                    arr,
                    Some(&WireValue::Array(WireArray::Int(vec![1]))),
                    "{what}"
                );
                assert_eq!(out, value(WireValue::Int(1)), "{what}");
            } else {
                assert_eq!(arr, None, "{what}");
                assert!(
                    matches!(&out, Err(r) if r.reason == Reason::Mutable),
                    "{what}: {out:?}"
                );
            }
        });
    }
}

#[test]
fn an_array_held_where_the_declared_type_does_not_cover_it_is_not_read() {
    // `final Object o = new int[] {5}`: poke() writes it through a cast. `final int[] a`
    // holds the same shape and nothing writes it: readable.
    let src = vec![class_src(
        "Lrv/Obj;",
        ".field static final I:Lrv/Obj;\n.field final o:Ljava/lang/Object;\n.field final a:[I\n\
         .method static constructor <clinit>()V\n    .registers 1\n    new-instance v0, Lrv/Obj;\n    \
         invoke-direct {v0}, Lrv/Obj;-><init>()V\n    sput-object v0, Lrv/Obj;->I:Lrv/Obj;\n    \
         return-void\n.end method\n\
         .method constructor <init>()V\n    .registers 5\n    \
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    const/4 v0, 0x1\n    \
         new-array v1, v0, [I\n    const/4 v2, 0x0\n    const/4 v3, 0x5\n    aput v3, v1, v2\n    \
         iput-object v1, p0, Lrv/Obj;->o:Ljava/lang/Object;\n    new-array v1, v0, [I\n    \
         aput v3, v1, v2\n    iput-object v1, p0, Lrv/Obj;->a:[I\n    return-void\n.end method\n\
         .method public static poke()V\n    .registers 3\n    sget-object v0, Lrv/Obj;->I:Lrv/Obj;\n    \
         iget-object v0, v0, Lrv/Obj;->o:Ljava/lang/Object;\n    check-cast v0, [I\n    \
         const/4 v1, 0x0\n    const/16 v2, 0x9\n    aput v2, v0, v1\n    return-void\n.end method\n\
         .method public static r()I\n    .registers 2\n    sget-object v0, Lrv/Obj;->I:Lrv/Obj;\n    \
         iget-object v0, v0, Lrv/Obj;->o:Ljava/lang/Object;\n    check-cast v0, [I\n    \
         const/4 v1, 0x0\n    aget v0, v0, v1\n    return v0\n.end method\n\
         .method public static s()I\n    .registers 2\n    sget-object v0, Lrv/Obj;->I:Lrv/Obj;\n    \
         iget-object v0, v0, Lrv/Obj;->a:[I\n    const/4 v1, 0x0\n    aget v0, v0, v1\n    \
         return v0\n.end method\n",
    )];
    let _ = with_sources(&src, 26, |p| {
        let f = facts(p);
        let c = "Lrv/Obj;";
        let x = field(p, c, "I", c);
        assert_eq!(f.singleton_class(x), Some(ty(p, c)));
        assert_eq!(
            f.frozen_field(x, field(p, c, "o", "Ljava/lang/Object;")),
            None
        );
        let out = call(p, &f, c, "r", "()I", vec![]).result;
        assert!(
            matches!(&out, Err(r) if r.reason == Reason::Mutable),
            "{out:?}"
        );
        assert_eq!(
            f.frozen_field(x, field(p, c, "a", "[I")),
            Some(&WireValue::Array(WireArray::Int(vec![5])))
        );
        assert_eq!(
            call(p, &f, c, "s", "()I", vec![]).result,
            value(WireValue::Int(5))
        );
    });
}

/// `D.<clinit>`: `A = {1}`, `arr = new int[1]`, `H.bump()`, `arr[0] = A[0]`,
/// `X = new T2(arr)`; `bump()` stores `seed` into `A[0]`, where `seed` is `nanoTime()` (which
/// the simulation cannot evaluate) or a constant.
fn stale_fill(evaluable: bool) -> Vec<(String, String)> {
    let seed = if evaluable {
        "    const/4 v0, 0x7\n"
    } else {
        "    invoke-static {}, Ljava/lang/System;->nanoTime()J\n    move-result-wide v0\n    \
         long-to-int v0, v0\n"
    };
    vec![
        class_src(
            "Lrv/D;",
            ".field static A:[I\n.field static final X:Lrv/T2;\n\
             .method static constructor <clinit>()V\n    .registers 4\n    const/4 v0, 0x1\n    \
             new-array v1, v0, [I\n    const/4 v2, 0x0\n    aput v0, v1, v2\n    \
             sput-object v1, Lrv/D;->A:[I\n    new-array v1, v0, [I\n    \
             invoke-static {}, Lrv/H;->bump()V\n    sget-object v3, Lrv/D;->A:[I\n    \
             aget v3, v3, v2\n    aput v3, v1, v2\n    new-instance v0, Lrv/T2;\n    \
             invoke-direct {v0, v1}, Lrv/T2;-><init>([I)V\n    sput-object v0, Lrv/D;->X:Lrv/T2;\n    \
             return-void\n.end method\n\
             .method public static r()I\n    .registers 2\n    sget-object v0, Lrv/D;->X:Lrv/T2;\n    \
             iget-object v0, v0, Lrv/T2;->a:[I\n    const/4 v1, 0x0\n    aget v0, v0, v1\n    \
             return v0\n.end method\n",
        ),
        class_src(
            "Lrv/T2;",
            ".field final a:[I\n.method constructor <init>([I)V\n    .registers 2\n    \
             invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    \
             iput-object p1, p0, Lrv/T2;->a:[I\n    return-void\n.end method\n",
        ),
        class_src(
            "Lrv/H;",
            &format!(
                ".method public static bump()V\n    .registers 3\n{seed}    \
                 sget-object v1, Lrv/D;->A:[I\n    const/4 v2, 0x0\n    aput v0, v1, v2\n    \
                 return-void\n.end method\n"
            ),
        ),
    ]
}

#[test]
fn an_array_argument_filled_from_a_stale_read_is_not_frozen() {
    // §4.5: after bump(), which the simulation cannot run exactly, A[0] may hold anything;
    // arr[0] = A[0] is stale, so the object's array is unknown.
    let _ = with_sources(&stale_fill(false), 26, |p| {
        let f = facts(p);
        let x = field(p, "Lrv/D;", "X", "Lrv/T2;");
        let a = field(p, "Lrv/T2;", "a", "[I");
        assert_eq!(f.frozen_field(x, a), None);
        assert!(call(p, &f, "Lrv/D;", "r", "()I", vec![]).result.is_err());
    });
    // The control: bump() runs exactly, and the snapshot is what the original holds.
    let _ = with_sources(&stale_fill(true), 26, |p| {
        let f = facts(p);
        let x = field(p, "Lrv/D;", "X", "Lrv/T2;");
        let a = field(p, "Lrv/T2;", "a", "[I");
        assert_eq!(
            f.frozen_field(x, a),
            Some(&WireValue::Array(WireArray::Int(vec![7])))
        );
        assert_eq!(
            call(p, &f, "Lrv/D;", "r", "()I", vec![]).result,
            value(WireValue::Int(7))
        );
    });
}

/// A singleton `Lrv/E;` with `t:[I` and `n` more array fields, and a static method that
/// joins `n` reads of them into one value (`v = c ? v : e.f_k`, a chain of phis), then only
/// reads it and `t`.
fn joined_reads(n: usize) -> Vec<(String, String)> {
    use std::fmt::Write as _;
    let mut body = String::from(
        ".field static final I:Lrv/E;\n.field final t:[I\n\
         .method static constructor <clinit>()V\n    .registers 2\n    const/4 v0, 0x2\n    \
         new-array v0, v0, [I\n    new-instance v1, Lrv/E;\n    \
         invoke-direct {v1, v0}, Lrv/E;-><init>([I)V\n    sput-object v1, Lrv/E;->I:Lrv/E;\n    \
         return-void\n.end method\n\
         .method constructor <init>([I)V\n    .registers 2\n    \
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    iput-object p1, p0, Lrv/E;->t:[I\n    \
         return-void\n.end method\n\
         .method public static t()I\n    .registers 2\n    sget-object v0, Lrv/E;->I:Lrv/E;\n    \
         iget-object v0, v0, Lrv/E;->t:[I\n    array-length v0, v0\n    return v0\n.end method\n",
    );
    for k in 0..n {
        let _ = writeln!(body, ".field f{k}:[I");
    }
    body.push_str(
        ".method public static run(ZLrv/E;)I\n    .registers 4\n    \
         iget-object v1, p1, Lrv/E;->t:[I\n    const/4 v0, 0x0\n    aget v1, v1, v0\n    \
         iget-object v0, p1, Lrv/E;->t:[I\n",
    );
    for k in 0..n {
        let _ = write!(
            body,
            "    if-eqz p0, :l{k}\n    iget-object v0, p1, Lrv/E;->f{k}:[I\n    :l{k}\n"
        );
    }
    body.push_str(
        "    array-length v0, v0\n    add-int/2addr v0, v1\n    return v0\n.end method\n",
    );
    vec![class_src("Lrv/E;", &body)]
}

#[test]
fn a_method_joining_too_many_array_fields_counts_them_all_as_leaked() {
    // Below the bound the trace is exact: run() only reads t, which stays readable.
    let _ = with_sources(&joined_reads(8), 26, |p| {
        let f = facts(p);
        let x = field(p, "Lrv/E;", "I", "Lrv/E;");
        assert_eq!(
            f.frozen_field(x, field(p, "Lrv/E;", "t", "[I")),
            Some(&WireValue::Array(WireArray::Int(vec![0, 0])))
        );
        assert_eq!(
            call(p, &f, "Lrv/E;", "t", "()I", vec![]).result,
            value(WireValue::Int(2))
        );
    });
    // Past it (a chain that made the trace quadratic in time and memory), the method is not
    // traced: every array field it reads counts as leaked, t included. The hostile size
    // finishes in the scan's linear time.
    for n in [80, 4_000] {
        let _ = with_sources(&joined_reads(n), 26, |p| {
            let f = facts(p);
            let x = field(p, "Lrv/E;", "I", "Lrv/E;");
            assert_eq!(f.singleton_class(x), Some(ty(p, "Lrv/E;")), "{n}");
            assert_eq!(
                f.frozen_field(x, field(p, "Lrv/E;", "t", "[I")),
                None,
                "{n}"
            );
        });
    }
}

#[test]
fn many_fields_holding_one_large_array_are_walked_once() {
    use std::fmt::Write as _;
    // `new Object[200_000]` stored into 50 fields: the array is shared, so no field is
    // readable, and the walk that finds it visits its elements once, not once per field.
    let mut body = String::from(
        ".field static final I:Lrv/W;\n.field final n:I\n\
         .method static constructor <clinit>()V\n    .registers 1\n    new-instance v0, Lrv/W;\n    \
         invoke-direct {v0}, Lrv/W;-><init>()V\n    sput-object v0, Lrv/W;->I:Lrv/W;\n    \
         return-void\n.end method\n",
    );
    for k in 0..50 {
        let _ = writeln!(body, ".field final a{k}:[Ljava/lang/Object;");
    }
    body.push_str(
        ".method constructor <init>()V\n    .registers 4\n    \
         invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    const v0, 200000\n    \
         new-array v1, v0, [Ljava/lang/Object;\n    const/4 v2, 0x3\n    iput v2, p0, Lrv/W;->n:I\n",
    );
    for k in 0..50 {
        let _ = writeln!(
            body,
            "    iput-object v1, p0, Lrv/W;->a{k}:[Ljava/lang/Object;"
        );
    }
    body.push_str("    return-void\n.end method\n");
    let _ = with_sources(&[class_src("Lrv/W;", &body)], 26, |p| {
        let (f, used) = facts_merged_with(p, PLAN_FUEL);
        let x = field(p, "Lrv/W;", "I", "Lrv/W;");
        assert_eq!(f.singleton_class(x), Some(ty(p, "Lrv/W;")));
        assert_eq!(
            f.frozen_field(x, field(p, "Lrv/W;", "n", "I")),
            Some(&WireValue::Int(3))
        );
        for k in [0, 49] {
            let a = field(p, "Lrv/W;", &format!("a{k}"), "[Ljava/lang/Object;");
            assert_eq!(f.frozen_field(x, a), None, "a{k}");
        }
        // The walk is charged, once for the array's elements, not once per field.
        assert!(used < 5_000_000, "merge fuel {used}");
    });
}
