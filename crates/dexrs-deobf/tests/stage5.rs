//! The stage rules of plugin run P5, each with its negatives, on smali programs assembled in
//! the test (`data/facts/harness.rs`; the tests skip, saying why, without the smali jar):
//!
//! - rewrite 1: an unread `Class.forName` of a program class whose initialisation §7.1 (c)
//!   guarantees at the call goes (the calling method's own class, from a static method, an
//!   instance method and `<clinit>`; a class a dominating `sget` initialised); one of a class
//!   not guaranteed initialised stays, and so does one in a block with a catch-all edge;
//! - rewrite 2: a reflective read of a static field becomes the field read (`Field.get`
//!   boxed, typed getters widened); a `Field` that escapes, a private field of another class,
//!   an instance field, a narrowing typed getter and a framework compile-time constant stay;
//! - §9 forwarding wrappers: a synthetic wrapper is inlined and its decryptor call folds; a
//!   `synchronized` wrapper, ones that reach `Throwable.getStackTrace` and `Thread.getStackTrace`, a call site with catch
//!   edges, a wrapper whose class's initialisation is not guaranteed, one whose body names a
//!   private member, one that makes an `invoke-super` and one that holds a monitor stay calls;
//! - §10.1 out-param decoders: the writer's value folds and the call goes with its array; a
//!   writer whose other array argument is read afterwards stays, and so does one that bumps a
//!   counter static;
//! - replacement pipelines (`docs/PLUGINS.md` §4.4, §7): every response kind, exact-id
//!   pipelines first, refusal on a type mismatch, `cleanupArgs`, an `unknown` operand, one host
//!   call per distinct frame, a transport failure, and no change with no pipeline registered;
//! - §11.1 device ranges: a value and a branch that a range decides fold only in the mode, as
//!   assumption folds with their comment line, and are counted as would-fold sites otherwise;
//! - §11.2: candidates are counted as would-fold sites with the mode off, and need the helper
//!   with it on;
//! - hostile sizes: thousands of wrapper calls and pipeline candidates under small budgets,
//!   hostile `cleanupArgs` indices, wrappers at and past the 32-instruction bound and past the
//!   caller-observing search's 256 methods, and out arrays of length `0x7fffffff` and `-1`;
//! - the review's fixes: a rewritten field read never lands on a shadowing field; an
//!   out-param writer in a loop folds only on an array allocated per run; device-range values
//!   pass through no local array, array length or removal proof as sound; a keep-only
//!   pipeline leaves the method its sweeps, a pipeline that matches nothing costs no operand,
//!   and an operand past the bound is sent `unknown`; out-param reads cost linear fuel and
//!   out arrays fold up to 4,096 elements only, their root naming the array by type; a
//!   recursive wrapper is not inlined; the caller-observing walk charges each class of an
//!   initialisation chain once; inlined bodies stay proportional to the lifted method.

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

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dexrs_deobf::{
    DeobfOptions, EvalFacts, FIELD_READ_KEY, FORNAME_KEY, OUT_PARAM_CALL_KEY, clean_method_hooked,
    method_notes,
};
use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::Program;
use dexrs_plugin::{
    FoldKind, JdkFailure, MethodDeobf, PipelineHost, PipelineMatcher, PipelineRequest,
    PipelineResponse, PipelineSpec, StageOutcome, WireValue,
};
use harness::{facts, lift, method, with_sources};

/// The options of the tests: `min-sdk` 21, as the fixtures' tests run.
fn opts() -> DeobfOptions {
    DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    }
}

/// What cleaning one method gave.
struct Cleaned {
    out: StageOutcome,
    ir: MethodIr,
    calls: Vec<String>,
}

impl Cleaned {
    fn record(&self) -> MethodDeobf {
        match &self.out {
            StageOutcome::Cleaned { record, .. }
            | StageOutcome::Unchanged { record }
            | StageOutcome::Refused { record, .. } => record.clone(),
            StageOutcome::Fatal(f) => panic!("fatal: {f}"),
        }
    }

    fn count(&self, key: &str) -> u32 {
        self.record().refusals.get(key).copied().unwrap_or(0)
    }

    fn has_call(&self, name: &str) -> bool {
        self.calls.iter().any(|c| c == name)
    }

    fn kinds(&self) -> Vec<FoldKind> {
        self.record().folds.iter().map(|f| f.kind).collect()
    }
}

/// Cleans `class.name desc` of `p` with `facts`, `opts` and the pipeline host `host`.
fn clean_in(
    p: &Program<'_>,
    f: &EvalFacts,
    (class, name, desc): (&str, &str, &str),
    opts: &DeobfOptions,
    host: Option<&dyn PipelineHost>,
    budget: u64,
) -> Cleaned {
    let m = method(p, class, name, desc);
    let lifted = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    let out = clean_method_hooked(p, f, &lifted, opts, &l, None, host, &mut Fuel::new(budget));
    let ir = match &out {
        StageOutcome::Cleaned { ir, .. } => {
            dexrs_ir::verify_with(ir, p.symbols()).expect("the cleaned IR verifies");
            ir.clone()
        }
        _ => lifted,
    };
    let calls = calls(p, &ir);
    Cleaned { out, ir, calls }
}

/// Assembles `sources` and runs `f` over the program and its facts; `None` without the smali
/// jar.
fn with_program<R>(
    sources: &[(&str, &str)],
    f: impl FnOnce(&Program<'_>, &EvalFacts) -> R,
) -> Option<R> {
    let sources: Vec<(String, String)> = sources
        .iter()
        .map(|(n, t)| ((*n).to_owned(), (*t).to_owned()))
        .collect();
    with_sources(&sources, 21, |p| {
        let fx = facts(p);
        f(p, &fx)
    })
}

/// The calls of `ir` as `Lclass;.name`.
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
            Op::Invoke {
                target: InvokeTarget::Extern(e),
                ..
            } => ir
                .externs
                .get(e.index())
                .map(|x| format!("{}.{}", s.type_desc(x.class), x.name)),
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

/// Whether `ir` reads static field `class.name`.
fn reads_static(p: &Program<'_>, ir: &MethodIr, class: &str, name: &str) -> bool {
    let s = p.symbols();
    has(ir, |op| match op {
        Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(field),
            ..
        } => s
            .get_field(*field)
            .is_some_and(|f| s.type_desc(f.class) == class && s.get_string(f.name) == Some(name)),
        Op::StaticGet {
            field: dexrs_ir::FieldTarget::Extern(x),
            ..
        } => ir
            .extern_field(*x)
            .is_some_and(|e| s.type_desc(e.class) == class && &*e.name == name),
        _ => false,
    })
}

/// Whether `ir` returns the string constant `text` (pool or folded), through casts.
fn returns_text(p: &Program<'_>, ir: &MethodIr, text: &str) -> bool {
    let want: Vec<u16> = text.encode_utf16().collect();
    ir.blocks.iter().any(|b| match b.term {
        dexrs_ir::Terminator::Return(Some(mut v)) => {
            for _ in 0..8 {
                match ir
                    .value(v)
                    .and_then(|x| x.def.inst())
                    .and_then(|i| ir.inst(i))
                    .map(|i| i.op)
                {
                    Some(Op::CheckCast { obj, .. }) => v = obj,
                    _ => break,
                }
            }
            ir.const_string(p.symbols(), v).is_some_and(|u| *u == *want)
        }
        _ => false,
    })
}

// ---- rewrite 1: Class.forName of a class whose initialisation is guaranteed ----

const FORNAME_F: &str = r#".class public Lr/F;
.super Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 1
    const-string v0, "r.F"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static own()V
    .registers 1
    const-string v0, "r.F"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    return-void
.end method

.method public inst()V
    .registers 2
    const-string v0, "r.F"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    return-void
.end method

.method public static other()V
    .registers 1
    const-string v0, "r.G"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    return-void
.end method

.method public static otherAfterRead()I
    .registers 2
    sget v1, Lr/G;->X:I
    const-string v0, "r.G"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    return v1
.end method

.method public static used()Ljava/lang/Class;
    .registers 1
    const-string v0, "r.F"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    return-object v0
.end method

.method public static inTry()V
    .registers 2
    const-string v0, "r.F"
    :try_start
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    :try_end
    .catch Ljava/lang/ClassNotFoundException; {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v1
    return-void
.end method

.method public static inSync()V
    .registers 3
    const-class v1, Lr/F;
    monitor-enter v1
    const-string v0, "r.F"
    :try_start
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    monitor-exit v1
    :try_end
    .catchall {:try_start .. :try_end} :handler
    return-void
    :handler
    move-exception v2
    monitor-exit v1
    throw v2
.end method
"#;

/// `G`'s initialiser reads the clock: not init-pure, so only an access that initialises `G`
/// guarantees it.
const FORNAME_G: &str = r".class public Lr/G;
.super Ljava/lang/Object;

.field public static X:I

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    long-to-int v0, v0
    sput v0, Lr/G;->X:I
    return-void
.end method
";

#[test]
fn for_name_of_a_class_whose_initialisation_is_guaranteed_goes() {
    let Some(()) = with_program(&[("F.smali", FORNAME_F), ("G.smali", FORNAME_G)], |p, f| {
        let o = opts();
        for (name, desc) in [("own", "()V"), ("inst", "()V"), ("<clinit>", "()V")] {
            let c = clean_in(p, f, ("Lr/F;", name, desc), &o, None, 50_000_000);
            assert!(
                !c.has_call("Ljava/lang/Class;.forName"),
                "{name}: {:?}",
                c.calls
            );
            assert_eq!(c.count(FORNAME_KEY), 1, "{name}");
        }
        // A dominating read of `G.X` initialises `G`.
        let c = clean_in(
            p,
            f,
            ("Lr/F;", "otherAfterRead", "()I"),
            &o,
            None,
            50_000_000,
        );
        assert!(!c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
        assert_eq!(c.count(FORNAME_KEY), 1);
        // Nothing guarantees `G`'s initialisation: `forName` runs it.
        let c = clean_in(p, f, ("Lr/F;", "other", "()V"), &o, None, 50_000_000);
        assert!(c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
        assert_eq!(c.count(FORNAME_KEY), 0);
        // Under a typed handler it goes; in a block with a catch-all edge (a monitor's
        // region) it stays (`forname-try`).
        let c = clean_in(p, f, ("Lr/F;", "inTry", "()V"), &o, None, 50_000_000);
        assert!(!c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
        assert_eq!(c.count(FORNAME_KEY), 1);
        let c = clean_in(p, f, ("Lr/F;", "inSync", "()V"), &o, None, 50_000_000);
        assert!(c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
        assert_eq!(c.count(FORNAME_KEY), 0);
        assert_eq!(c.count("forname-try"), 1, "{:?}", c.record().refusals);
        // A read result folds to the class literal, and the call then goes as an unread one.
        let c = clean_in(
            p,
            f,
            ("Lr/F;", "used", "()Ljava/lang/Class;"),
            &o,
            None,
            50_000_000,
        );
        assert!(!c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
        assert!(has(&c.ir, |op| matches!(
            op,
            Op::Const {
                value: ConstValue::Class(_),
                ..
            }
        )));
        // With cleanup-reflection off, nothing goes.
        let off = DeobfOptions {
            cleanup_reflection: false,
            ..opts()
        };
        let c = clean_in(p, f, ("Lr/F;", "own", "()V"), &off, None, 50_000_000);
        assert!(c.has_call("Ljava/lang/Class;.forName"), "{:?}", c.calls);
    }) else {
        return;
    };
}

// ---- rewrite 2: reflective static field reads ----

const FIELD_Q: &str = r".class public Lf/Q;
.super Ljava/lang/Object;

.field public static NAME:Ljava/lang/String;
.field public static N:I
.field public static L:J
.field private static SECRET:Ljava/lang/String;
.field public static final K:I = 0x5
.field public I2:I

.method public static set(Ljava/lang/String;IJ)V
    .registers 5
    sput-object p0, Lf/Q;->NAME:Ljava/lang/String;
    sput-object p0, Lf/Q;->SECRET:Ljava/lang/String;
    sput p1, Lf/Q;->N:I
    sput-wide p2, Lf/Q;->L:J
    return-void
.end method
";

/// `P` reads `Q`'s statics through `Field`: each method a lookup, an optional
/// `setAccessible(true)` and one getter.
fn field_p() -> String {
    let read = |method: &str, lookup: &str, field: &str, getter: &str, ret: &str, tail: &str| {
        format!(
            r#".method public static {method}()Ljava/lang/Object;
    .registers 4
    const-class v0, Lf/Q;
    const-string v1, "{field}"
    invoke-virtual {{v0, v1}}, Ljava/lang/Class;->{lookup}(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x1
    invoke-virtual {{v0, v1}}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v1, 0x0
    invoke-virtual {{v0, v1}}, Ljava/lang/reflect/Field;->{getter}(Ljava/lang/Object;){ret}
{tail}.end method
"#
        )
    };
    let boxed = |box_: &str, p: &str| {
        format!(
            "    move-result v2\n    invoke-static {{v2}}, Ljava/lang/{box_};->valueOf({p})Ljava/lang/{box_};\n    move-result-object v2\n    return-object v2\n"
        )
    };
    let wide = "    move-result-wide v2\n    invoke-static {v2, v3}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;\n    move-result-object v2\n    return-object v2\n";
    let obj = "    move-result-object v2\n    return-object v2\n";
    let mut s = String::from(
        r#".class public Lf/P;
.super Ljava/lang/Object;

.method public static keep(Ljava/lang/reflect/Field;)V
    .registers 1
    return-void
.end method

.method public static max()I
    .registers 1
    sget v0, Ljava/lang/Integer;->MAX_VALUE:I
    return v0
.end method

.method public static out()Ljava/io/PrintStream;
    .registers 1
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    return-object v0
.end method

.method public static escapes()Ljava/lang/Object;
    .registers 4
    const-class v0, Lf/Q;
    const-string v1, "NAME"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    invoke-static {v0}, Lf/P;->keep(Ljava/lang/reflect/Field;)V
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method

.method public static systemOut()Ljava/lang/Object;
    .registers 4
    const-class v0, Ljava/lang/System;
    const-string v1, "out"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x1
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method

.method public static decimal64()Ljava/lang/Object;
    .registers 4
    const-class v0, Ljava/math/MathContext;
    const-string v1, "DECIMAL64"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method

.method public static caseOrder()Ljava/lang/Object;
    .registers 4
    const-class v0, Ljava/lang/String;
    const-string v1, "CASE_INSENSITIVE_ORDER"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method

.method public static maxValue()Ljava/lang/Object;
    .registers 4
    const-class v0, Ljava/lang/Integer;
    const-string v1, "MAX_VALUE"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method

"#,
    );
    s.push_str(&read(
        "name",
        "getField",
        "NAME",
        "get",
        "Ljava/lang/Object;",
        obj,
    ));
    s.push_str(&read(
        "boxed",
        "getField",
        "N",
        "get",
        "Ljava/lang/Object;",
        obj,
    ));
    s.push_str(&read(
        "typed",
        "getField",
        "N",
        "getInt",
        "I",
        &boxed("Integer", "I"),
    ));
    s.push_str(&read("widened", "getField", "N", "getLong", "J", wide));
    s.push_str(&read(
        "narrowing",
        "getField",
        "L",
        "getInt",
        "I",
        &boxed("Integer", "I"),
    ));
    s.push_str(&read(
        "secret",
        "getDeclaredField",
        "SECRET",
        "get",
        "Ljava/lang/Object;",
        obj,
    ));
    s.push_str(&read(
        "instance",
        "getField",
        "I2",
        "get",
        "Ljava/lang/Object;",
        obj,
    ));
    s.push_str(&read(
        "constant",
        "getField",
        "K",
        "get",
        "Ljava/lang/Object;",
        obj,
    ));
    s
}

#[test]
fn a_reflective_static_field_read_becomes_the_field_read() {
    let p_src = field_p();
    let Some(()) = with_program(&[("Q.smali", FIELD_Q), ("P.smali", &p_src)], |p, f| {
        let o = opts();
        let read = |name: &str| {
            clean_in(
                p,
                f,
                ("Lf/P;", name, "()Ljava/lang/Object;"),
                &o,
                None,
                50_000_000,
            )
        };
        let reflective = |c: &Cleaned| {
            c.calls
                .iter()
                .any(|x| x.starts_with("Ljava/lang/reflect/Field;.get"))
        };
        // `get` of a reference field: the read; the lookup and `setAccessible` go with it.
        let c = read("name");
        assert!(reads_static(p, &c.ir, "Lf/Q;", "NAME"), "{:?}", c.calls);
        assert!(!reflective(&c), "{:?}", c.calls);
        assert!(!c.has_call("Ljava/lang/Class;.getField"), "{:?}", c.calls);
        assert!(
            !c.has_call("Ljava/lang/reflect/Field;.setAccessible"),
            "{:?}",
            c.calls
        );
        assert_eq!(c.count(FIELD_READ_KEY), 1);
        assert!(c.kinds().contains(&FoldKind::DeIndirection));
        // `get` of a primitive field keeps its boxing.
        let c = read("boxed");
        assert!(reads_static(p, &c.ir, "Lf/Q;", "N"));
        assert!(c.has_call("Ljava/lang/Integer;.valueOf"), "{:?}", c.calls);
        assert!(!reflective(&c), "{:?}", c.calls);
        // A typed getter: the read itself (the caller's own boxing stays).
        let c = read("typed");
        assert!(reads_static(p, &c.ir, "Lf/Q;", "N"));
        assert!(!reflective(&c), "{:?}", c.calls);
        // `getLong` of an `int` field widens.
        let c = read("widened");
        assert!(reads_static(p, &c.ir, "Lf/Q;", "N"));
        assert!(has(&c.ir, |op| matches!(
            op,
            Op::Unary {
                op: dexrs_ir::UnOp::IntToLong,
                ..
            }
        )));
        // `getInt` of a `long` field throws: it stays.
        let c = read("narrowing");
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(!reads_static(p, &c.ir, "Lf/Q;", "L"));
        // A private field of another class: not accessible by §8.2 (2), whatever
        // `setAccessible` did.
        let c = read("secret");
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(c.count("deindirect-access") >= 1);
        // An instance field.
        let c = read("instance");
        assert!(reflective(&c), "{:?}", c.calls);
        // The `Field` escapes into a call.
        let c = read("escapes");
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(!reads_static(p, &c.ir, "Lf/Q;", "NAME"));
        assert!(c.count("deindirect-field-escapes") >= 1);
        // A framework compile-time constant: javac would inline the stub's value.
        let c = read("maxValue");
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(c.count("deindirect-constant") >= 1);
        // A program constant the facts confirm: read (and boxed).
        let c = read("constant");
        assert!(reads_static(p, &c.ir, "Lf/Q;", "K"), "{:?}", c.calls);
        // A framework field the program references, listed at min-sdk 21 with P19.
        let c = read("systemOut");
        assert!(
            reads_static(p, &c.ir, "Ljava/lang/System;", "out"),
            "{:?}",
            c.calls
        );
        assert!(!reflective(&c), "{:?}", c.calls);
        // A framework field the program never references (no `FieldId`): an extern field
        // of its declaring class (`MathContext.DECIMAL64`, AliCrackme_1's `Check`).
        let c = read("decimal64");
        assert!(
            reads_static(p, &c.ir, "Ljava/math/MathContext;", "DECIMAL64"),
            "{:?}",
            c.calls
        );
        assert!(!reflective(&c), "{:?}", c.calls);
        assert!(!c.has_call("Ljava/lang/Class;.getField"), "{:?}", c.calls);
        assert_eq!(c.ir.extern_fields.len(), 1);
        assert!(has(&c.ir, |op| matches!(
            op,
            Op::StaticGet {
                field: dexrs_ir::FieldTarget::Extern(_),
                kind: dexrs_ir::ElemKind::Object,
                ..
            }
        )));
        dexrs_ir::verify_with(&c.ir, p.symbols()).unwrap();
        // One §3.1's table does not list stays (`String.CASE_INSENSITIVE_ORDER`): its API
        // level is not known.
        let c = read("caseOrder");
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(c.ir.extern_fields.is_empty());
        assert!(c.count("api-level") >= 1);
        // Below P19's level it stays.
        let old = DeobfOptions {
            min_sdk: 8,
            ..opts()
        };
        let c = clean_in(
            p,
            f,
            ("Lf/P;", "systemOut", "()Ljava/lang/Object;"),
            &old,
            None,
            50_000_000,
        );
        assert!(reflective(&c), "{:?}", c.calls);
        let c = clean_in(
            p,
            f,
            ("Lf/P;", "decimal64", "()Ljava/lang/Object;"),
            &old,
            None,
            50_000_000,
        );
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(c.ir.extern_fields.is_empty());
        // With deindirect-reflection off, nothing changes.
        let off = DeobfOptions {
            deindirect_reflection: false,
            ..opts()
        };
        let c = clean_in(
            p,
            f,
            ("Lf/P;", "name", "()Ljava/lang/Object;"),
            &off,
            None,
            50_000_000,
        );
        assert!(reflective(&c), "{:?}", c.calls);
    }) else {
        return;
    };
}

// ---- §9 forwarding wrappers ----

const DEC: &str = r".class public Lw/D;
.super Ljava/lang/Object;

.method public static dec(II)Ljava/lang/String;
    .registers 3
    add-int v0, p0, p1
    int-to-char v0, v0
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static decStack(II)Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/Throwable;
    invoke-direct {v0}, Ljava/lang/Throwable;-><init>()V
    invoke-virtual {v0}, Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;
    add-int v0, p0, p1
    int-to-char v0, v0
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static decThread(II)Ljava/lang/String;
    .registers 3
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;
    add-int v0, p0, p1
    int-to-char v0, v0
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

/// A decryptor whose class's initialiser reads the stack: a wrapper calling it initialises
/// `K` with the wrapper's frame on the stack (§4.2's init edge).
const DEC_INIT_STACK: &str = r".class public Lw/K;
.super Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ljava/lang/Throwable;
    invoke-direct {v0}, Ljava/lang/Throwable;-><init>()V
    invoke-virtual {v0}, Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;
    return-void
.end method

.method public static dec(II)Ljava/lang/String;
    .registers 3
    add-int v0, p0, p1
    int-to-char v0, v0
    invoke-static {v0}, Ljava/lang/String;->valueOf(C)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

/// A synthetic class with forwarding wrappers: `wrap(a, b, sb, s)` is
/// `sb.append(D.dec(a, b)).append(s)`; its variants break one condition of §9 each.
const WRAPPERS: &str = r".class public final synthetic Lw/W;
.super Ljava/lang/Object;

.method public static wrap(IILjava/lang/StringBuilder;Ljava/lang/String;)V
    .registers 5
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    move-result-object v0
    invoke-virtual {v0, p3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static value(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static declared-synchronized locked(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static stack(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->decStack(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static threadStack(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->decThread(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static hidden(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/W;->secret(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method private static secret(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static twice(I)Ljava/lang/String;
    .registers 1
    invoke-static {p0, p0}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static initStack(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/K;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static superCall(Lw/W;)Ljava/lang/String;
    .registers 1
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static monitor(II)Ljava/lang/String;
    .registers 3
    const-class v0, Lw/D;
    monitor-enter v0
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    monitor-exit v0
    return-object p0
.end method

.method public static fieldGet(Ljava/lang/reflect/Field;)Ljava/lang/Object;
    .registers 2
    const/4 v0, 0x0
    invoke-virtual {p0, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object p0
    return-object p0
.end method
";

/// A synthetic wrapper class whose initialiser reads the clock (not init-pure).
const WRAPPERS_INIT: &str = r".class public final synthetic Lw/V;
.super Ljava/lang/Object;

.field public static T:J

.method static constructor <clinit>()V
    .registers 2
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    sput-wide v0, Lw/V;->T:J
    return-void
.end method

.method public static value(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
";

/// The callers.
fn wrapper_user() -> String {
    // Arguments the evaluator does not know, so that only inlining could remove the call
    // (with constants, the evaluator folds a wrapper's call whole, which is sound).
    let call = |method: &str, wrapper: &str| {
        format!(
            r".method public static {method}(II)Ljava/lang/String;
    .registers 2
    invoke-static {{p0, p1}}, {wrapper}(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

"
        )
    };
    let mut s = String::from(
        r#".class public Lw/U;
.super Ljava/lang/Object;

.method public static build()Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const/16 v1, 0x20
    const/16 v2, 0x21
    const-string v3, "!"
    invoke-static {v1, v2, v0, v3}, Lw/W;->wrap(IILjava/lang/StringBuilder;Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v4
    return-object v4
.end method

.method public static inTry(II)Ljava/lang/String;
    .registers 5
    move v0, p0
    move v1, p1
    :try_start
    invoke-static {v0, v1}, Lw/W;->value(II)Ljava/lang/String;
    move-result-object v0
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    return-object v0
    :handler
    move-exception v2
    const/4 v0, 0x0
    return-object v0
.end method

.method public static initialised(II)Ljava/lang/String;
    .registers 6
    sget-wide v2, Lw/V;->T:J
    move v0, p0
    move v1, p1
    invoke-static {v0, v1}, Lw/V;->value(II)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

"#,
    );
    s.push_str(
        r".method public static value()Ljava/lang/String;
    .registers 2
    const/16 v0, 0x20
    const/16 v1, 0x21
    invoke-static {v0, v1}, Lw/W;->value(II)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

",
    );
    s.push_str(&call("valueParam", "Lw/W;->value"));
    s.push_str(&call("locked", "Lw/W;->locked"));
    s.push_str(&call("stack", "Lw/W;->stack"));
    s.push_str(&call("threadStack", "Lw/W;->threadStack"));
    s.push_str(&call("hidden", "Lw/W;->hidden"));
    s.push_str(&call("uninitialised", "Lw/V;->value"));
    s.push_str(&call("initStack", "Lw/W;->initStack"));
    s.push_str(&call("monitor", "Lw/W;->monitor"));
    s.push_str(
        r".method public static superCall(Lw/W;)Ljava/lang/String;
    .registers 1
    invoke-static {p0}, Lw/W;->superCall(Lw/W;)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

",
    );
    s.push_str(
        r".method public static fieldGet(Ljava/lang/reflect/Field;)Ljava/lang/Object;
    .registers 1
    invoke-static {p0}, Lw/W;->fieldGet(Ljava/lang/reflect/Field;)Ljava/lang/Object;
    move-result-object p0
    return-object p0
.end method

",
    );
    s.push_str(
        r".method public static twice(I)Ljava/lang/String;
    .registers 1
    move v0, p0
    invoke-static {v0}, Lw/W;->twice(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
",
    );
    s
}

#[test]
fn forwarding_wrappers_are_inlined_where_every_condition_holds() {
    let user = wrapper_user();
    let srcs = [
        ("D.smali", DEC),
        ("K.smali", DEC_INIT_STACK),
        ("W.smali", WRAPPERS),
        ("V.smali", WRAPPERS_INIT),
        ("U.smali", user.as_str()),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let o = opts();
        let run0 = |name: &str| {
            clean_in(
                p,
                f,
                ("Lw/U;", name, "()Ljava/lang/String;"),
                &o,
                None,
                50_000_000,
            )
        };
        let run = |name: &str| {
            clean_in(
                p,
                f,
                ("Lw/U;", name, "(II)Ljava/lang/String;"),
                &o,
                None,
                50_000_000,
            )
        };
        let inlined = |c: &Cleaned| c.kinds().contains(&FoldKind::InlinedWrapper);
        // The wrapper goes, its decryptor call folds: "A" (0x20 + 0x21).
        let c = run0("value");
        assert!(inlined(&c), "{:?}", c.kinds());
        assert!(!c.has_call("Lw/W;.value"), "{:?}", c.calls);
        assert!(!c.has_call("Lw/D;.dec"), "{:?}", c.calls);
        assert!(
            returns_text(p, &c.ir, "A"),
            "{}",
            dexrs_ir::print(&c.ir, p.symbols())
        );
        // Arguments it does not know: the body is inlined, its decryptor call stays.
        let c = run("valueParam");
        assert!(inlined(&c), "{:?}", c.kinds());
        assert!(!c.has_call("Lw/W;.value"), "{:?}", c.calls);
        assert!(c.has_call("Lw/D;.dec"), "{:?}", c.calls);
        // A wrapper that appends to the caller's builder: its decryptor folds in place.
        let c = run0("build");
        assert!(inlined(&c), "{:?}", c.kinds());
        assert!(!c.has_call("Lw/W;.wrap"), "{:?}", c.calls);
        assert!(!c.has_call("Lw/D;.dec"), "{:?}", c.calls);
        // The wrapper's class initialised by a dominating read.
        let c = run("initialised");
        assert!(inlined(&c), "{:?}", c.calls);
        // Each condition that fails keeps the call.
        for (name, wrapper, reason) in [
            ("locked", "Lw/W;.locked", Some("inline-synchronized")),
            ("stack", "Lw/W;.stack", Some("inline-observer")),
            ("threadStack", "Lw/W;.threadStack", Some("inline-observer")),
            ("hidden", "Lw/W;.hidden", Some("inline-access")),
            ("inTry", "Lw/W;.value", Some("inline-try")),
            ("uninitialised", "Lw/V;.value", Some("inline-clinit")),
            // A `<clinit>` the body may start reads the stack (§4.2's init edge).
            ("initStack", "Lw/W;.initStack", Some("inline-observer")),
            // `Field.get` checks access against its caller and initialises the field's class.
            ("fieldGet", "Lw/W;.fieldGet", Some("inline-observer")),
            // `invoke-super` names another method from another class.
            ("superCall", "Lw/W;.superCall", Some("inline-access")),
            // A monitor has no Java form once spliced into the caller: no wrapper's shape.
            ("monitor", "Lw/W;.monitor", None),
            ("twice", "Lw/W;.twice", None),
        ] {
            let c = match name {
                "twice" => clean_in(
                    p,
                    f,
                    ("Lw/U;", name, "(I)Ljava/lang/String;"),
                    &o,
                    None,
                    50_000_000,
                ),
                "superCall" => clean_in(
                    p,
                    f,
                    ("Lw/U;", name, "(Lw/W;)Ljava/lang/String;"),
                    &o,
                    None,
                    50_000_000,
                ),
                "fieldGet" => clean_in(
                    p,
                    f,
                    (
                        "Lw/U;",
                        name,
                        "(Ljava/lang/reflect/Field;)Ljava/lang/Object;",
                    ),
                    &o,
                    None,
                    50_000_000,
                ),
                _ => run(name),
            };
            assert!(c.has_call(wrapper), "{name}: {:?}", c.calls);
            assert!(!inlined(&c), "{name}");
            if let Some(r) = reason {
                assert!(c.count(r) >= 1, "{name}: {:?}", c.record().refusals);
            }
        }
        // inline-forwarders off.
        let off = DeobfOptions {
            inline_forwarders: false,
            ..opts()
        };
        let c = clean_in(
            p,
            f,
            ("Lw/U;", "valueParam", "(II)Ljava/lang/String;"),
            &off,
            None,
            50_000_000,
        );
        assert!(c.has_call("Lw/W;.value"), "{:?}", c.calls);
    }) else {
        return;
    };
}

#[test]
fn many_wrapper_calls_under_a_small_budget_end_without_a_panic() {
    let mut body = String::new();
    for _ in 0..2_000 {
        body.push_str("    invoke-static {v0, v1}, Lw/W;->value(II)Ljava/lang/String;\n");
    }
    let user = format!(
        r".class public Lw/H;
.super Ljava/lang/Object;

.method public static many()V
    .registers 2
    const/16 v0, 0x20
    const/16 v1, 0x21
{body}    return-void
.end method
"
    );
    let srcs = [
        ("D.smali", DEC),
        ("W.smali", WRAPPERS),
        ("H.smali", user.as_str()),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        for budget in [1_000, 100_000, 50_000_000] {
            let c = clean_in(p, f, ("Lw/H;", "many", "()V"), &opts(), None, budget);
            match &c.out {
                StageOutcome::Refused { reason, .. } => assert_eq!(*reason, "budget"),
                StageOutcome::Cleaned { .. } | StageOutcome::Unchanged { .. } => {}
                StageOutcome::Fatal(e) => panic!("{e}"),
            }
        }
    }) else {
        return;
    };
}

/// A synthetic wrapper class whose wrappers sit at the bounds: `fits` holds 32 instructions
/// besides its return (§9's bound), `big` one more, and `deep` reaches a chain of 300 program
/// methods, past the caller-observing search's bound of 256.
fn hostile_wrappers() -> String {
    let mut s = String::from(
        r".class public final synthetic Lw/B;
.super Ljava/lang/Object;

",
    );
    for (name, extra) in [("fits", 31), ("big", 32)] {
        let _ = write!(
            s,
            r".method public static {name}(II)Ljava/lang/String;
    .registers 4
    invoke-static {{p0, p1}}, Lw/D;->dec(II)Ljava/lang/String;
    move-result-object v0
"
        );
        for _ in 0..extra {
            s.push_str("    invoke-static {}, Ljava/lang/System;->nanoTime()J\n");
        }
        s.push_str("    return-object v0\n.end method\n\n");
    }
    s.push_str(
        r".method public static deep(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/B;->c0(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

",
    );
    for k in 0..300 {
        let next = if k == 299 {
            "Lw/D;->dec".to_owned()
        } else {
            format!("Lw/B;->c{}", k + 1)
        };
        let _ = write!(
            s,
            r".method public static c{k}(II)Ljava/lang/String;
    .registers 2
    invoke-static {{p0, p1}}, {next}(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

"
        );
    }
    s
}

/// Callers of the bound wrappers and out-param shapes of hostile lengths.
const HOSTILE_USER: &str = r".class public Lw/X;
.super Ljava/lang/Object;

.method public static fits(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/B;->fits(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static big(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/B;->big(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method public static deep(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/B;->deep(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method

.method private static w(I[Ljava/lang/Object;)V
    .registers 4
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x0
    aput-object v0, p1, v1
    return-void
.end method

.method public static huge()Ljava/lang/Object;
    .registers 3
    const v0, 0x7fffffff
    new-array v0, v0, [Ljava/lang/Object;
    const/16 v1, 0x7
    invoke-static {v1, v0}, Lw/X;->w(I[Ljava/lang/Object;)V
    const/4 v1, 0x0
    aget-object v1, v0, v1
    return-object v1
.end method

.method public static negative()Ljava/lang/Object;
    .registers 3
    const/4 v0, -0x1
    new-array v0, v0, [Ljava/lang/Object;
    const/16 v1, 0x7
    invoke-static {v1, v0}, Lw/X;->w(I[Ljava/lang/Object;)V
    const/4 v1, 0x0
    aget-object v1, v0, v1
    return-object v1
.end method
";

#[test]
fn hostile_sizes_stay_within_the_rules_bounds() {
    let wrappers = hostile_wrappers();
    let srcs = [
        ("D.smali", DEC),
        ("B.smali", wrappers.as_str()),
        ("X.smali", HOSTILE_USER),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let o = opts();
        let run =
            |name: &str, desc: &str| clean_in(p, f, ("Lw/X;", name, desc), &o, None, 50_000_000);
        let inlined = |c: &Cleaned| c.kinds().contains(&FoldKind::InlinedWrapper);
        // 32 instructions besides the return: inlined.
        let c = run("fits", "(II)Ljava/lang/String;");
        assert!(inlined(&c), "{:?}", c.calls);
        assert!(!c.has_call("Lw/B;.fits"), "{:?}", c.calls);
        // 33: no forwarding wrapper's shape, the call stays and nothing is counted.
        let c = run("big", "(II)Ljava/lang/String;");
        assert!(!inlined(&c));
        assert!(c.has_call("Lw/B;.big"), "{:?}", c.calls);
        // A search past its bound may observe the caller.
        let c = run("deep", "(II)Ljava/lang/String;");
        assert!(!inlined(&c));
        assert!(c.has_call("Lw/B;.deep"), "{:?}", c.calls);
        assert!(c.count("inline-observer") >= 1, "{:?}", c.record().refusals);
        // Out arrays of hostile lengths: no out-param shape, nothing folds, no panic.
        for name in ["huge", "negative"] {
            let c = run(name, "()Ljava/lang/Object;");
            assert!(!c.kinds().contains(&FoldKind::OutParam), "{name}");
            assert!(c.has_call("Lw/X;.w"), "{name}: {:?}", c.calls);
            assert_eq!(c.count(OUT_PARAM_CALL_KEY), 0, "{name}");
        }
    }) else {
        return;
    };
}

// ---- §10.1 out-param decoders ----

const OUT_PARAM: &str = r".class public Lo/O;
.super Ljava/lang/Object;

.field private static c:I
.field public static KEY:[I

.method private static w(I[Ljava/lang/Object;)V
    .registers 4
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x0
    aput-object v0, p1, v1
    return-void
.end method

.method private static bump(I[Ljava/lang/Object;)V
    .registers 4
    sget v0, Lo/O;->c:I
    add-int/lit8 v0, v0, 0x2
    sput v0, Lo/O;->c:I
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x0
    aput-object v0, p1, v1
    return-void
.end method

.method private static keyed([I[Ljava/lang/Object;)V
    .registers 4
    const/4 v1, 0x0
    aget v0, p0, v1
    invoke-static {v0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    aput-object v0, p1, v1
    return-void
.end method

.method public static use()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/Object;
    const/16 v1, 0x7
    invoke-static {v1, v0}, Lo/O;->w(I[Ljava/lang/Object;)V
    const/4 v1, 0x0
    aget-object v1, v0, v1
    check-cast v1, Ljava/lang/String;
    return-object v1
.end method

.method public static counter()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/Object;
    const/16 v1, 0x7
    invoke-static {v1, v0}, Lo/O;->bump(I[Ljava/lang/Object;)V
    const/4 v1, 0x0
    aget-object v1, v0, v1
    check-cast v1, Ljava/lang/String;
    return-object v1
.end method

.method public static keyRead()I
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v2, 0x1
    new-array v2, v2, [I
    const/4 v1, 0x0
    const/16 v3, 0x9
    aput v3, v2, v1
    invoke-static {v2, v0}, Lo/O;->keyed([I[Ljava/lang/Object;)V
    aget-object v1, v0, v1
    check-cast v1, Ljava/lang/String;
    invoke-virtual {v1}, Ljava/lang/String;->length()I
    move-result v1
    sput-object v2, Lo/O;->KEY:[I
    return v1
.end method
";

#[test]
fn an_out_param_decoder_folds_and_goes_unless_it_stores_elsewhere() {
    let Some(()) = with_program(&[("O.smali", OUT_PARAM)], |p, f| {
        let o = opts();
        let c = clean_in(
            p,
            f,
            ("Lo/O;", "use", "()Ljava/lang/String;"),
            &o,
            None,
            50_000_000,
        );
        assert!(
            returns_text(p, &c.ir, "7"),
            "{}",
            dexrs_ir::print(&c.ir, p.symbols())
        );
        assert!(c.kinds().contains(&FoldKind::OutParam), "{:?}", c.kinds());
        assert!(!c.has_call("Lo/O;.w"), "{:?}", c.calls);
        assert!(!has(&c.ir, |op| matches!(op, Op::NewArray { .. })));
        assert_eq!(c.count(OUT_PARAM_CALL_KEY), 1);
        // A decoder that bumps a counter static stays as a call, whether its value folds
        // (the counter a junk or parity static, §4.8) or not.
        let c = clean_in(
            p,
            f,
            ("Lo/O;", "counter", "()Ljava/lang/String;"),
            &o,
            None,
            50_000_000,
        );
        assert!(c.has_call("Lo/O;.bump"), "{:?}", c.calls);
        assert_eq!(c.count(OUT_PARAM_CALL_KEY), 0);
        eprintln!(
            "out-param counter decoder: value {} (the state of the junk/parity facts)",
            if c.kinds().contains(&FoldKind::OutParam) {
                "folds"
            } else {
                "does not fold"
            }
        );
        // Another array argument that outlives the call (stored after it): the call stays.
        let c = clean_in(p, f, ("Lo/O;", "keyRead", "()I"), &o, None, 50_000_000);
        assert!(
            c.has_call("Lo/O;.keyed"),
            "{:?} {:?}\n{}",
            c.calls,
            c.record(),
            dexrs_ir::print(&c.ir, p.symbols())
        );
        assert_eq!(c.count(OUT_PARAM_CALL_KEY), 0);
    }) else {
        return;
    };
}

// ---- replacement pipelines ----

/// An in-process pipeline host (`docs/PLUGINS.md` §7): every request decoded and every
/// response encoded through `dexrs_plugin::json`, responses cached by (pipeline, frame).
/// A test host's answer: the response pipeline `.0` gives to a request.
type Answer = Box<dyn Fn(usize, &PipelineRequest) -> PipelineResponse + Send + Sync>;

struct Host {
    specs: Vec<PipelineSpec>,
    answer: Answer,
    cache: Mutex<HashMap<(usize, String), Box<str>>>,
    /// Every call, in order: the pipeline and the request.
    log: Mutex<Vec<(usize, PipelineRequest)>>,
    /// The calls the cache did not answer.
    misses: AtomicUsize,
    /// Fail every call (a transport failure).
    broken: bool,
}

impl Host {
    fn new(
        specs: Vec<PipelineSpec>,
        answer: impl Fn(usize, &PipelineRequest) -> PipelineResponse + Send + Sync + 'static,
    ) -> Self {
        Self {
            specs,
            answer: Box::new(answer),
            cache: Mutex::new(HashMap::new()),
            log: Mutex::new(Vec::new()),
            misses: AtomicUsize::new(0),
            broken: false,
        }
    }

    fn asked(&self) -> Vec<usize> {
        self.log.lock().unwrap().iter().map(|(k, _)| *k).collect()
    }
}

impl PipelineHost for Host {
    fn pipelines(&self) -> &[PipelineSpec] {
        &self.specs
    }

    fn call(&self, pipeline: usize, frame: &str) -> Result<Box<str>, JdkFailure> {
        if self.broken {
            return Err(JdkFailure::new("channel closed"));
        }
        let req = PipelineRequest::parse(frame).expect("the frame decodes");
        assert_eq!(*req.pipeline, *self.specs[pipeline].name);
        self.log.lock().unwrap().push((pipeline, req.clone()));
        let key = (pipeline, frame.to_owned());
        if let Some(hit) = self.cache.lock().unwrap().get(&key) {
            return Ok(hit.clone());
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        let text: Box<str> = (self.answer)(pipeline, &req).to_json().to_json().into();
        // The response decodes back as it was encoded.
        assert_eq!(
            PipelineResponse::parse(&text).unwrap(),
            (self.answer)(pipeline, &req)
        );
        self.cache.lock().unwrap().insert(key, text.clone());
        Ok(text)
    }
}

fn spec(name: &str, matcher: PipelineMatcher) -> PipelineSpec {
    PipelineSpec {
        name: name.into(),
        version: "1".into(),
        matcher,
    }
}

const PIPE_K: &str = r".class public Lp/K;
.super Ljava/lang/Object;

.method public static native s(I)Ljava/lang/String;
.end method

.method public static native t([B)Ljava/lang/String;
.end method

.method public static use()Ljava/lang/String;
    .registers 1
    const/4 v0, 0x5
    invoke-static {v0}, Lp/K;->s(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static twice()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x5
    invoke-static {v0}, Lp/K;->s(I)Ljava/lang/String;
    move-result-object v1
    invoke-static {v0}, Lp/K;->s(I)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

.method public static param(I)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Lp/K;->s(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static blob()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x3
    new-array v0, v0, [B
    fill-array-data v0, :data
    invoke-static {v0}, Lp/K;->t([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
    :data
    .array-data 1
        0x1t
        0x2t
        0x3t
    .end array-data
.end method
";

const S_ID: &str = "p.K.s(I)Ljava/lang/String;";

#[test]
fn pipelines_answer_in_order_and_replace_through_the_value_boundary() {
    let Some(()) = with_program(&[("K.smali", PIPE_K)], |p, f| {
        let o = opts();
        let use_ = ("Lp/K;", "use", "()Ljava/lang/String;");
        // A predicate pipeline registered first and an exact-id one: the exact one is asked
        // first; `keep` and `comment` pass, the predicate's `replace` wins.
        let host = Host::new(
            vec![
                spec("pred", PipelineMatcher::Name("s".into())),
                spec("exact", PipelineMatcher::Exact(S_ID.into())),
                spec("never", PipelineMatcher::Owner("q.Z".into())),
            ],
            |k, req| {
                assert_eq!(&*req.id, S_ID);
                assert_eq!(req.args, vec![Some(WireValue::Int(5))]);
                match k {
                    1 => PipelineResponse::Comment {
                        comment: "looked at\nit".into(),
                    },
                    _ => PipelineResponse::Replace {
                        value: WireValue::String("five".encode_utf16().collect()),
                        target_type: None,
                        cleanup_args: Vec::new(),
                        comment: Some("decoded".into()),
                    },
                }
            },
        );
        let c = clean_in(p, f, use_, &o, Some(&host), 50_000_000);
        assert_eq!(host.asked(), vec![1, 0], "exact first, then the predicate");
        assert!(returns_text(p, &c.ir, "five"));
        assert!(
            !c.has_call("Lp/K;.s"),
            "a replace removes the call: {:?}",
            c.calls
        );
        let r = c.record();
        let fold = r
            .folds_of(FoldKind::Pipeline)
            .next()
            .expect("a pipeline fold");
        assert_eq!(fold.assumption.as_deref(), Some("pipeline pred 1"));
        assert_eq!(r.notes.len(), 2, "{:?}", r.notes);
        let lines = method_notes(&r, &o);
        assert!(
            lines
                .iter()
                .any(|l| &**l == "pipeline pred 1 replaced p.K.s(I)Ljava/lang/String;"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|l| &**l == "exact: looked at\nit"),
            "{lines:?}"
        );

        // `keep` and `fail` from every pipeline: the call stays; the failure is counted.
        let host = Host::new(
            vec![
                spec("a", PipelineMatcher::Exact(S_ID.into())),
                spec(
                    "b",
                    PipelineMatcher::AnyOf(vec![PipelineMatcher::Name("s".into())]),
                ),
            ],
            |k, _| {
                if k == 0 {
                    PipelineResponse::Keep
                } else {
                    PipelineResponse::Fail {
                        message: "no".into(),
                    }
                }
            },
        );
        let c = clean_in(p, f, use_, &o, Some(&host), 50_000_000);
        assert!(c.has_call("Lp/K;.s"));
        assert_eq!(c.count("pipeline-fail"), 1);

        // A replacement not assignable to the result type is refused, the call kept, and the
        // next pipeline asked.
        let host = Host::new(
            vec![
                spec("bad", PipelineMatcher::Exact(S_ID.into())),
                spec(
                    "worse",
                    PipelineMatcher::Returns("Ljava/lang/String;".into()),
                ),
            ],
            |k, _| PipelineResponse::Replace {
                value: if k == 0 {
                    WireValue::Int(5)
                } else {
                    WireValue::Class("Ljava/lang/String;".into())
                },
                target_type: None,
                cleanup_args: Vec::new(),
                comment: None,
            },
        );
        let c = clean_in(p, f, use_, &o, Some(&host), 50_000_000);
        assert_eq!(host.asked(), vec![0, 1]);
        assert!(c.has_call("Lp/K;.s"), "{:?}", c.calls);
        assert_eq!(c.count("unrepresentable"), 2);

        // An unknown operand: `null` in `args`, `unknown` in `rawArgs`.
        let host = Host::new(
            vec![spec("any", PipelineMatcher::Name("s".into()))],
            |_, req| {
                assert_eq!(req.args, vec![None]);
                assert!(
                    matches!(&req.raw_args[..], [WireValue::Unknown { ty, .. }] if &**ty == "I")
                );
                PipelineResponse::Keep
            },
        );
        let c = clean_in(
            p,
            f,
            ("Lp/K;", "param", "(I)Ljava/lang/String;"),
            &o,
            Some(&host),
            50_000_000,
        );
        assert_eq!(host.asked().len(), 1);
        assert!(c.has_call("Lp/K;.s"));

        // Two calls with one frame: the host evaluates it once, both fold alike.
        let host = Host::new(
            vec![spec("any", PipelineMatcher::Name("s".into()))],
            |_, _| PipelineResponse::Replace {
                value: WireValue::String("x".encode_utf16().collect()),
                target_type: Some("Ljava/lang/CharSequence;".into()),
                cleanup_args: Vec::new(),
                comment: None,
            },
        );
        let c = clean_in(
            p,
            f,
            ("Lp/K;", "twice", "()Ljava/lang/String;"),
            &o,
            Some(&host),
            50_000_000,
        );
        assert_eq!(host.asked().len(), 2);
        assert_eq!(host.misses.load(Ordering::Relaxed), 1);
        assert!(!c.has_call("Lp/K;.s"), "{:?}", c.calls);
        // The same run again on the warm cache gives the same IR and charges the same fuel.
        let again = clean_in(
            p,
            f,
            ("Lp/K;", "twice", "()Ljava/lang/String;"),
            &o,
            Some(&host),
            50_000_000,
        );
        assert_eq!(
            dexrs_ir::print(&c.ir, p.symbols()),
            dexrs_ir::print(&again.ir, p.symbols())
        );

        // `cleanupArgs`: the blob's build goes with the call, also with cleanup-orphan-arrays
        // off; hostile indices are ignored.
        let host = Host::new(
            vec![spec("blob", PipelineMatcher::Name("t".into()))],
            |_, req| {
                assert_eq!(
                    req.args,
                    vec![Some(WireValue::Array(dexrs_plugin::WireArray::Byte(vec![
                        1, 2, 3
                    ])))]
                );
                PipelineResponse::Replace {
                    value: WireValue::String("b".encode_utf16().collect()),
                    target_type: None,
                    cleanup_args: vec![0, 7, u32::MAX],
                    comment: None,
                }
            },
        );
        let no_orphans = DeobfOptions {
            cleanup_orphan_arrays: false,
            ..opts()
        };
        let c = clean_in(
            p,
            f,
            ("Lp/K;", "blob", "()Ljava/lang/String;"),
            &no_orphans,
            Some(&host),
            50_000_000,
        );
        assert!(returns_text(p, &c.ir, "b"));
        assert!(!has(&c.ir, |op| matches!(
            op,
            Op::NewArray { .. } | Op::FillArrayData { .. }
        )));

        // A transport failure stops the run.
        let mut host = Host::new(
            vec![spec("any", PipelineMatcher::Name("s".into()))],
            |_, _| PipelineResponse::Keep,
        );
        host.broken = true;
        let c = clean_method_with_host(p, f, use_, &o, &host);
        assert!(matches!(c, StageOutcome::Fatal(_)), "{c:?}");

        // With script-pipelines off, or no pipeline registered, nothing changes.
        let none = clean_in(p, f, use_, &o, None, 50_000_000);
        let empty = Host::new(Vec::new(), |_, _| PipelineResponse::Keep);
        let c = clean_in(p, f, use_, &o, Some(&empty), 50_000_000);
        assert_eq!(
            dexrs_ir::print(&none.ir, p.symbols()),
            dexrs_ir::print(&c.ir, p.symbols())
        );
        assert_eq!(none.record(), c.record());
        let off = DeobfOptions {
            script_pipelines: false,
            ..opts()
        };
        let host = Host::new(
            vec![spec("any", PipelineMatcher::Name("s".into()))],
            |_, _| PipelineResponse::Keep,
        );
        let c = clean_in(p, f, use_, &off, Some(&host), 50_000_000);
        assert!(host.asked().is_empty());
        assert_eq!(none.record(), c.record());
    }) else {
        return;
    };
}

fn clean_method_with_host(
    p: &Program<'_>,
    f: &EvalFacts,
    (class, name, desc): (&str, &str, &str),
    opts: &DeobfOptions,
    host: &dyn PipelineHost,
) -> StageOutcome {
    let m = method(p, class, name, desc);
    let lifted = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    clean_method_hooked(
        p,
        f,
        &lifted,
        opts,
        &l,
        None,
        Some(host),
        &mut Fuel::new(50_000_000),
    )
}

#[test]
fn many_pipeline_candidates_under_a_small_budget_end_without_a_panic() {
    let mut body = String::new();
    for k in 0..2_000 {
        let _ = write!(
            body,
            "    const/16 v0, {k}\n    invoke-static {{v0}}, Lp/K;->s(I)Ljava/lang/String;\n    move-result-object v1\n"
        );
    }
    let src = format!(
        r".class public Lp/M;
.super Ljava/lang/Object;

.method public static many()Ljava/lang/String;
    .registers 2
    const/4 v1, 0x0
{body}    return-object v1
.end method
"
    );
    let Some(()) = with_program(&[("K.smali", PIPE_K), ("M.smali", src.as_str())], |p, f| {
        let host = Host::new(
            vec![spec("any", PipelineMatcher::Name("s".into()))],
            |_, req| match &req.args[..] {
                [Some(WireValue::Int(k))] => PipelineResponse::Replace {
                    value: WireValue::String(format!("{k}").encode_utf16().collect()),
                    target_type: None,
                    cleanup_args: Vec::new(),
                    comment: None,
                },
                _ => PipelineResponse::Keep,
            },
        );
        for budget in [10_000, 1_000_000, 200_000_000] {
            let c = clean_in(
                p,
                f,
                ("Lp/M;", "many", "()Ljava/lang/String;"),
                &opts(),
                Some(&host),
                budget,
            );
            assert!(!matches!(c.out, StageOutcome::Fatal(_)));
        }
    }) else {
        return;
    };
}

// ---- §11.1 device ranges ----

const RANGES: &str = r".class public Ld/R;
.super Ljava/lang/Object;

.method public static slop()I
    .registers 1
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    shr-int/lit8 v0, v0, 0x8
    return v0
.end method

.method public static branch()I
    .registers 2
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    const/16 v1, 0x400
    if-ge v0, v1, :big
    const/4 v0, 0x1
    return v0
    :big
    const/4 v0, 0x2
    return v0
.end method

.method public static spread()I
    .registers 1
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    add-int/lit8 v0, v0, 0x1
    return v0
.end method
";

#[test]
fn device_ranges_fold_only_in_their_mode() {
    let Some(()) = with_program(&[("R.smali", RANGES)], |p, f| {
        let off = opts();
        let on = DeobfOptions {
            device_ranges: true,
            ..opts()
        };
        for (name, folds_to) in [("slop", 0), ("branch", 1)] {
            let key = ("Ld/R;", name, "()I");
            // Off: unchanged, the site counted.
            let c = clean_in(p, f, key, &off, None, 50_000_000);
            let r = c.record();
            assert!(r.folds.is_empty(), "{name}: {:?}", r.folds);
            assert_eq!(r.would_fold.len(), 1, "{name}");
            assert_eq!(r.would_fold[0].mode, "device-ranges");
            // On: an assumption fold naming the range.
            let c = clean_in(p, f, key, &on, None, 50_000_000);
            let r = c.record();
            let fold = r
                .folds_of(FoldKind::Assumption)
                .next()
                .unwrap_or_else(|| panic!("{name}: {:?}", r.folds));
            let text = fold.assumption.as_deref().unwrap();
            assert!(
                text.starts_with("assumes ViewConfiguration.getTouchSlop() in [0, 255]"),
                "{text}"
            );
            assert!(r.would_fold.is_empty());
            let returns = c.ir.blocks.iter().filter_map(|b| match b.term {
                dexrs_ir::Terminator::Return(Some(v)) => Some(v),
                _ => None,
            });
            let consts: Vec<i32> = returns
                .filter_map(|v| {
                    match c
                        .ir
                        .value(v)
                        .and_then(|x| x.def.inst())
                        .and_then(|i| c.ir.inst(i))
                        .map(|i| i.op)
                    {
                        Some(Op::Const {
                            value: ConstValue::I32(k),
                            ..
                        }) => Some(k),
                        _ => None,
                    }
                })
                .collect();
            assert_eq!(
                consts,
                vec![folds_to],
                "{name}: {}",
                dexrs_ir::print(&c.ir, p.symbols())
            );
            let lines = method_notes(&r, &on);
            assert!(
                lines
                    .iter()
                    .any(|l| l.starts_with("assumes ViewConfiguration.getTouchSlop()")),
                "{lines:?}"
            );
        }
        // A range that stays a range folds in neither mode.
        for o in [&off, &on] {
            let c = clean_in(p, f, ("Ld/R;", "spread", "()I"), o, None, 50_000_000);
            assert!(c.record().folds.is_empty());
            assert!(c.record().would_fold.is_empty());
        }
    }) else {
        return;
    };
}

// ---- §11.2 appended-key decryptor ----

const APPENDED: &str = r#".class public Lk/C;
.super Ljava/lang/Object;

.method public static dec([B)Ljava/lang/String;
    .registers 3
    const-string v0, "AES"
    invoke-static {v0}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;
    move-result-object v0
    invoke-virtual {v0, p0}, Ljavax/crypto/Cipher;->doFinal([B)[B
    move-result-object v0
    new-instance v1, Ljava/lang/String;
    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([B)V
    return-object v1
.end method

.method public static plain([B)Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, p0}, Ljava/lang/String;-><init>([B)V
    return-object v0
.end method

.method public static use()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x2
    new-array v0, v0, [B
    fill-array-data v0, :data
    invoke-static {v0}, Lk/C;->dec([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
    :data
    .array-data 1
        0x11t
        0x22t
    .end array-data
.end method

.method public static usePlainConst()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x2
    new-array v0, v0, [B
    fill-array-data v0, :data
    invoke-static {v0}, Lk/C;->plain([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
    :data
    .array-data 1
        0x41t
        0x42t
    .end array-data
.end method

.method public static usePlain(I)Ljava/lang/String;
    .registers 3
    const/4 v0, 0x2
    new-array v0, v0, [B
    const/4 v1, 0x0
    aput-byte p0, v0, v1
    invoke-static {v0}, Lk/C;->plain([B)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn appended_key_candidates_are_counted_off_and_need_the_helper_on() {
    let Some(()) = with_program(&[("C.smali", APPENDED)], |p, f| {
        let use_ = ("Lk/C;", "use", "()Ljava/lang/String;");
        let c = clean_in(p, f, use_, &opts(), None, 50_000_000);
        let r = c.record();
        assert_eq!(r.would_fold.len(), 1, "{:?}", r.would_fold);
        assert_eq!(r.would_fold[0].mode, "appended-key-cipher");
        assert!(c.has_call("Lk/C;.dec"));
        let on = DeobfOptions {
            appended_key_cipher: true,
            ..opts()
        };
        let c = clean_in(p, f, use_, &on, None, 50_000_000);
        assert!(c.has_call("Lk/C;.dec"));
        assert!(c.record().would_fold.is_empty());
        assert!(c.count("helper-absent") >= 1, "{:?}", c.record().refusals);
        // Without `doFinal` a method is a candidate only when decryptor-class names its class;
        // its blob must be known.
        let plain = ("Lk/C;", "usePlainConst", "()Ljava/lang/String;");
        let c = clean_in(p, f, plain, &opts(), None, 50_000_000);
        assert!(
            c.record().would_fold.is_empty(),
            "{:?}",
            c.record().would_fold
        );
        let named = DeobfOptions {
            decryptor_class: "k.C".into(),
            ..opts()
        };
        let c = clean_in(p, f, plain, &named, None, 50_000_000);
        // `plain` folds through the evaluator (a sound fold) when it can: then it is no
        // candidate; otherwise it is counted.
        let r = c.record();
        assert!(
            r.would_fold.len() == 1 || returns_text(p, &c.ir, "AB"),
            "{:?} {:?}",
            r.would_fold,
            r.folds
        );
        let unknown = ("Lk/C;", "usePlain", "(I)Ljava/lang/String;");
        let c = clean_in(p, f, unknown, &named, None, 50_000_000);
        assert!(c.record().would_fold.is_empty());
    }) else {
        return;
    };
}

// ---- review fixes of plugin run P5 ----

/// Cleans `key` of `p` as [`clean_in`] does, with the fuel the stage used.
fn clean_used(
    p: &Program<'_>,
    f: &EvalFacts,
    (class, name, desc): (&str, &str, &str),
    opts: &DeobfOptions,
    host: Option<&dyn PipelineHost>,
    budget: u64,
) -> (Cleaned, u64) {
    let m = method(p, class, name, desc);
    let lifted = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
    let l = |m, fuel: &mut Fuel| lift(p, m, fuel);
    let mut fuel = Fuel::new(budget);
    let out = clean_method_hooked(p, f, &lifted, opts, &l, None, host, &mut fuel);
    let ir = match &out {
        StageOutcome::Cleaned { ir, .. } => {
            dexrs_ir::verify_with(ir, p.symbols()).expect("the cleaned IR verifies");
            ir.clone()
        }
        _ => lifted,
    };
    let calls = calls(p, &ir);
    (Cleaned { out, ir, calls }, budget - fuel.remaining())
}

/// A package-private `Base` with a public static `X`, shadowed in its public subclass `Sub`
/// by a private static `X` of the same type: `Sub.class.getField("X")` finds `Base.X`, while
/// a read through `Sub` resolves to `Sub.X`.
const SHADOW_BASE: &str = r".class Lfs/Base;
.super Ljava/lang/Object;

.field public static X:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x1
    sput v0, Lfs/Base;->X:I
    return-void
.end method
";

fn shadow_read(class: &str) -> String {
    format!(
        r#".class public {class}
.super Ljava/lang/Object;

.method public static read()Ljava/lang/Object;
    .registers 4
    const-class v0, Lfs/Sub;
    const-string v1, "X"
    invoke-virtual {{v0, v1}}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x1
    invoke-virtual {{v0, v1}}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v1, 0x0
    invoke-virtual {{v0, v1}}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method
"#
    )
}

const SHADOW_SUB: &str = r#".class public Lfs/Sub;
.super Lfs/Base;

.field private static X:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x2
    sput v0, Lfs/Sub;->X:I
    return-void
.end method

.method public static read()Ljava/lang/Object;
    .registers 4
    const-class v0, Lfs/Sub;
    const-string v1, "X"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x1
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    return-object v2
.end method
"#;

#[test]
fn a_field_read_never_lands_on_a_shadowing_field() {
    let other = shadow_read("Lfs/Other;");
    let outside = shadow_read("Lgs/Out;");
    let srcs = [
        ("Base.smali", SHADOW_BASE),
        ("Sub.smali", SHADOW_SUB),
        ("Other.smali", other.as_str()),
        ("Out.smali", outside.as_str()),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let o = opts();
        let reflective = |c: &Cleaned| {
            c.calls
                .iter()
                .any(|x| x.starts_with("Ljava/lang/reflect/Field;.get"))
        };
        // In `Sub` and in its package, `Base` may be named: the read names `Base.X`, never
        // `Sub.X` (which `sget Sub.X` would resolve to).
        for class in ["Lfs/Sub;", "Lfs/Other;"] {
            let c = clean_in(
                p,
                f,
                (class, "read", "()Ljava/lang/Object;"),
                &o,
                None,
                50_000_000,
            );
            let printed = dexrs_ir::print(&c.ir, p.symbols());
            assert!(
                !reads_static(p, &c.ir, "Lfs/Sub;", "X"),
                "{class}: {printed}"
            );
            assert!(
                reads_static(p, &c.ir, "Lfs/Base;", "X") || reflective(&c),
                "{class}: {printed}"
            );
        }
        // In another package `Base` cannot be named and `Sub.X` is another field: it stays.
        let c = clean_in(
            p,
            f,
            ("Lgs/Out;", "read", "()Ljava/lang/Object;"),
            &o,
            None,
            50_000_000,
        );
        assert!(reflective(&c), "{:?}", c.calls);
        assert!(!reads_static(p, &c.ir, "Lfs/Sub;", "X"));
        assert!(!reads_static(p, &c.ir, "Lfs/Base;", "X"));
        assert!(
            c.count("deindirect-access") >= 1,
            "{:?}",
            c.record().refusals
        );
        assert_eq!(c.count(FIELD_READ_KEY), 0);
    }) else {
        return;
    };
}

/// A writer that reads `out` before it stores, called in a loop on an array allocated before
/// the loop (`once`: each run reads what the one before stored), and on one allocated in the
/// loop body (`fresh`: each run sees a fresh array).
const OUT_LOOP: &str = r#".class public Lo/L;
.super Ljava/lang/Object;

.field public static S:Ljava/lang/Object;

.method private static w([Ljava/lang/String;)V
    .registers 3
    const/4 v0, 0x0
    aget-object v1, p0, v0
    if-nez v1, :second
    const-string v1, "first"
    aput-object v1, p0, v0
    return-void
    :second
    const-string v1, "second"
    aput-object v1, p0, v0
    return-void
.end method

.method public static once()V
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/String;
    const/4 v1, 0x0
    :loop
    const/4 v2, 0x2
    if-ge v1, v2, :done
    invoke-static {v0}, Lo/L;->w([Ljava/lang/String;)V
    const/4 v2, 0x0
    aget-object v2, v0, v2
    sput-object v2, Lo/L;->S:Ljava/lang/Object;
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    return-void
.end method

.method public static fresh()V
    .registers 4
    const/4 v1, 0x0
    :loop
    const/4 v2, 0x2
    if-ge v1, v2, :done
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/String;
    invoke-static {v0}, Lo/L;->w([Ljava/lang/String;)V
    const/4 v2, 0x0
    aget-object v2, v0, v2
    sput-object v2, Lo/L;->S:Ljava/lang/Object;
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    return-void
.end method
"#;

#[test]
fn an_out_param_writer_in_a_loop_folds_only_on_a_fresh_array() {
    let Some(()) = with_program(&[("L.smali", OUT_LOOP)], |p, f| {
        let o = opts();
        // The array outlives an iteration: the second run stores "second", so nothing folds
        // and the call stays.
        let c = clean_in(p, f, ("Lo/L;", "once", "()V"), &o, None, 50_000_000);
        let printed = dexrs_ir::print(&c.ir, p.symbols());
        assert!(!c.kinds().contains(&FoldKind::OutParam), "{printed}");
        assert!(c.has_call("Lo/L;.w"), "{printed}");
        assert_eq!(c.count(OUT_PARAM_CALL_KEY), 0);
        // A fresh array per iteration: the writer runs once on each, and its value folds.
        let c = clean_in(p, f, ("Lo/L;", "fresh", "()V"), &o, None, 50_000_000);
        let printed = dexrs_ir::print(&c.ir, p.symbols());
        assert!(c.kinds().contains(&FoldKind::OutParam), "{printed}");
        let r = c.record();
        let fold = r.folds_of(FoldKind::OutParam).next().unwrap();
        assert_eq!(
            fold.value,
            Some(WireValue::String("first".encode_utf16().collect()))
        );
    }) else {
        return;
    };
}

/// Device-range values through a local array, and as the index of an unused read.
const RANGES_LOCAL: &str = r".class public Ld/A;
.super Ljava/lang/Object;

.method public static stored()I
    .registers 3
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    shr-int/lit8 v0, v0, 0x8
    const/4 v1, 0x1
    new-array v1, v1, [I
    const/4 v2, 0x0
    aput v0, v1, v2
    aget v0, v1, v2
    add-int/lit8 v0, v0, 0x5
    return v0
.end method

.method public static index()V
    .registers 3
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    shr-int/lit8 v0, v0, 0x8
    const/4 v1, 0x1
    new-array v1, v1, [I
    aget v2, v1, v0
    return-void
.end method

.method public static length()I
    .registers 2
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    shr-int/lit8 v0, v0, 0x8
    new-array v1, v0, [I
    array-length v0, v1
    return v0
.end method
";

#[test]
fn device_range_values_never_pass_as_sound_through_arrays() {
    let Some(()) = with_program(&[("A.smali", RANGES_LOCAL)], |p, f| {
        let on = DeobfOptions {
            device_ranges: true,
            ..opts()
        };
        let sound_value_fold = |r: &MethodDeobf| {
            r.folds
                .iter()
                .find(|x| {
                    x.assumption.is_none()
                        && x.value.is_some()
                        && !matches!(x.kind, FoldKind::Removal | FoldKind::Branch)
                })
                .cloned()
        };
        // A range value stored into a local array and read back: no fold without its
        // assumption, and every fold the comment names.
        for name in ["stored", "length"] {
            let c = clean_in(p, f, ("Ld/A;", name, "()I"), &on, None, 50_000_000);
            let r = c.record();
            assert!(sound_value_fold(&r).is_none(), "{name}: {:?}", r.folds);
            if !r.folds.is_empty() {
                let lines = method_notes(&r, &on);
                assert!(
                    lines
                        .iter()
                        .any(|l| l.starts_with("assumes ViewConfiguration.getTouchSlop()")),
                    "{name}: {lines:?}"
                );
            }
        }
        // An unused read whose index rests on a range: the read may throw on a device outside
        // the range, so it stays.
        let c = clean_in(p, f, ("Ld/A;", "index", "()V"), &on, None, 50_000_000);
        assert!(
            has(&c.ir, |op| matches!(op, Op::ArrayGet { .. })),
            "{}",
            dexrs_ir::print(&c.ir, p.symbols())
        );
    }) else {
        return;
    };
}

/// `"abc".length()` stored to a static, then `calls` calls of a native `n(String)` on one
/// const-string of `units` code units, each result stored.
fn starve_source(calls: usize, units: usize) -> String {
    let big = "a".repeat(units);
    let mut body = String::new();
    for _ in 0..calls {
        body.push_str(
            "    invoke-static {v1}, Lq/Q;->n(Ljava/lang/String;)Ljava/lang/String;\n    move-result-object v0\n    sput-object v0, Lq/Q;->T:Ljava/lang/String;\n",
        );
    }
    format!(
        r#".class public Lq/Q;
.super Ljava/lang/Object;

.field public static L:I
.field public static T:Ljava/lang/String;

.method public static native n(Ljava/lang/String;)Ljava/lang/String;
.end method

.method public static use()V
    .registers 2
    const-string v0, "abc"
    invoke-virtual {{v0}}, Ljava/lang/String;->length()I
    move-result v0
    sput v0, Lq/Q;->L:I
    const-string v1, "{big}"
{body}    return-void
.end method

.method public static one()V
    .registers 2
    const-string v1, "{big}"
    invoke-static {{v1}}, Lq/Q;->n(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lq/Q;->T:Ljava/lang/String;
    return-void
.end method
"#
    )
}

#[test]
fn a_keep_only_pipeline_leaves_the_method_its_sweeps() {
    let src = starve_source(2_000, 20_000);
    let Some(()) = with_program(&[("Q.smali", src.as_str())], |p, f| {
        let o = opts();
        let key = ("Lq/Q;", "use", "()V");
        let budget = 20_000_000;
        let folded = |c: &Cleaned| {
            matches!(c.out, StageOutcome::Cleaned { .. })
                && !c.has_call("Ljava/lang/String;.length")
        };
        // No host: the length folds and its call goes.
        let c = clean_in(p, f, key, &o, None, budget);
        assert!(folded(&c), "{:?} {:?}", c.record().refusals, c.calls);
        // A pipeline that keeps everything changes nothing: past its share it stops, and the
        // sweeps still run.
        let keep = Host::new(
            vec![spec("keep", PipelineMatcher::Name("n".into()))],
            |_, _| PipelineResponse::Keep,
        );
        let c = clean_in(p, f, key, &o, Some(&keep), budget);
        assert!(folded(&c), "{:?} {:?}", c.record().refusals, c.calls);
        assert!(c.count("budget-share") >= 1, "{:?}", c.record().refusals);
        // A pipeline that matches no call is asked nothing, and costs no operand.
        let other = Host::new(
            vec![spec("other", PipelineMatcher::Name("m".into()))],
            |_, _| PipelineResponse::Keep,
        );
        let (_, none_used) = clean_used(p, f, key, &o, None, budget);
        let (c, other_used) = clean_used(p, f, key, &o, Some(&other), budget);
        assert!(other.asked().is_empty());
        assert!(folded(&c));
        assert!(
            other_used < none_used + 100_000,
            "{other_used} against {none_used}"
        );
    }) else {
        return;
    };
}

#[test]
fn a_pipeline_operand_past_the_bound_is_sent_unknown() {
    // 70,000 code units: past the 65,536 a request operand carries.
    let src = starve_source(1, 70_000);
    let Some(()) = with_program(&[("Q.smali", src.as_str())], |p, f| {
        let host = Host::new(
            vec![spec("n", PipelineMatcher::Name("n".into()))],
            |_, _| PipelineResponse::Keep,
        );
        let c = clean_in(
            p,
            f,
            ("Lq/Q;", "one", "()V"),
            &opts(),
            Some(&host),
            50_000_000,
        );
        assert!(!matches!(c.out, StageOutcome::Fatal(_)));
        let log = host.log.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert!(
            matches!(&log[0].1.raw_args[..], [WireValue::Unknown { .. }]),
            "the operand was sent"
        );
        assert_eq!(log[0].1.args, vec![None]);
    }) else {
        return;
    };
}

/// One out array of length `n` (constant), a writer that stores into `out[0]`, and `reads`
/// reads of `out[0]`, each stored to a static. With `native`, the writer is a native method,
/// which the evaluator refuses.
fn out_reads_source(n: u32, reads: usize, native: bool) -> String {
    let writer = if native {
        ".method private static native w(I[Ljava/lang/Object;)V\n.end method\n".to_owned()
    } else {
        r".method private static w(I[Ljava/lang/Object;)V
    .registers 4
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    const/4 v1, 0x0
    aput-object v0, p1, v1
    return-void
.end method
"
        .to_owned()
    };
    let mut body = String::new();
    for _ in 0..reads {
        body.push_str(
            "    aget-object v1, v0, v2\n    check-cast v1, Ljava/lang/String;\n    sput-object v1, Lo/P;->S:Ljava/lang/String;\n",
        );
    }
    format!(
        r".class public Lo/P;
.super Ljava/lang/Object;

.field public static S:Ljava/lang/String;

{writer}
.method public static use()V
    .registers 3
    const v0, {n:#x}
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v1, 0x7
    invoke-static {{v1, v0}}, Lo/P;->w(I[Ljava/lang/Object;)V
    const/4 v2, 0x0
{body}    return-void
.end method
"
    )
}

#[test]
fn out_param_reads_cost_linear_fuel() {
    let mut used = Vec::new();
    for reads in [2_000, 8_000] {
        let src = out_reads_source(1, reads, true);
        let Some(u) = with_program(&[("P.smali", src.as_str())], |p, f| {
            let (c, u) = clean_used(p, f, ("Lo/P;", "use", "()V"), &opts(), None, 500_000_000);
            assert_eq!(c.count("budget-share"), 0, "{:?}", c.record().refusals);
            assert!(!matches!(c.out, StageOutcome::Refused { .. }));
            u
        }) else {
            return;
        };
        used.push(u);
    }
    // Four times the reads: about four times the fuel, not sixteen.
    assert!(used[1] < used[0] * 6, "{used:?}");
}

#[test]
fn out_arrays_fold_up_to_their_bound_only() {
    // 4,096 elements: §10.1's bound.
    for (n, folds) in [(1, true), (4_096, true), (4_097, false), (100_000, false)] {
        let src = out_reads_source(n, 1, false);
        let Some(()) = with_program(&[("P.smali", src.as_str())], |p, f| {
            let start = std::time::Instant::now();
            let c = clean_in(p, f, ("Lo/P;", "use", "()V"), &opts(), None, 50_000_000);
            let r = c.record();
            assert_eq!(
                r.folds_of(FoldKind::OutParam).next().is_some(),
                folds,
                "{n}: {r:?}\n{}",
                dexrs_ir::print(&c.ir, p.symbols())
            );
            if folds {
                assert_eq!(c.count(OUT_PARAM_CALL_KEY), 1, "{n}");
                assert!(!c.has_call("Lo/P;.w"), "{n}");
                // The root names the out array by its type, not by its nulls.
                for x in r.folds_of(FoldKind::OutParam) {
                    let dexrs_plugin::FoldRoot::Call { args, .. } = &x.root else {
                        panic!("{n}: {:?}", x.root);
                    };
                    assert!(
                        matches!(&args[..], [WireValue::Int(7), WireValue::Unknown { .. }]),
                        "{n}: {args:?}"
                    );
                }
            } else {
                assert_eq!(c.count(OUT_PARAM_CALL_KEY), 0, "{n}");
            }
            eprintln!("out array of {n}: {:?}", start.elapsed());
        }) else {
            return;
        };
    }
}

/// A synthetic wrapper that calls itself.
const RECURSIVE: &str = r".class public final synthetic Lw/R;
.super Ljava/lang/Object;

.method public static w(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lw/R;->w(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
";

const RECURSIVE_USER: &str = r".class public Lw/U;
.super Ljava/lang/Object;

.method public static use()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x1
    const/4 v1, 0x2
    invoke-static {v0, v1}, Lw/R;->w(II)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

#[test]
fn a_recursive_wrapper_is_not_inlined() {
    let srcs = [("R.smali", RECURSIVE), ("U.smali", RECURSIVE_USER)];
    let Some(()) = with_program(&srcs, |p, f| {
        let c = clean_in(
            p,
            f,
            ("Lw/U;", "use", "()Ljava/lang/String;"),
            &opts(),
            None,
            50_000_000,
        );
        assert!(c.has_call("Lw/R;.w"), "{:?}", c.calls);
        assert!(!c.kinds().contains(&FoldKind::InlinedWrapper));
        assert!(
            c.count("inline-recursive") >= 1,
            "{:?}",
            c.record().refusals
        );
    }) else {
        return;
    };
}

/// A chain of `depth` classes `c/L0` to `c/L<depth-1>`, each extending the one before, a
/// method `c/C.c0(II)` that reads `F` of the last one `reads` times, a synthetic wrapper of
/// it and a caller of the wrapper.
fn init_chain_sources(depth: usize, reads: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for k in 0..depth {
        let sup = if k == 0 {
            "Ljava/lang/Object;".to_owned()
        } else {
            format!("Lc/L{};", k - 1)
        };
        let field = if k + 1 == depth {
            ".field public static F:I\n"
        } else {
            ""
        };
        out.push((
            format!("L{k}.smali"),
            format!(".class public Lc/L{k};\n.super {sup}\n\n{field}"),
        ));
    }
    let last = depth - 1;
    let mut body = String::new();
    for _ in 0..reads {
        let _ = writeln!(body, "    sget v0, Lc/L{last};->F:I");
    }
    out.push((
        "C.smali".to_owned(),
        format!(
            r".class public Lc/C;
.super Ljava/lang/Object;

.method public static c0(II)Ljava/lang/String;
    .registers 3
{body}    add-int v0, p0, p1
    invoke-static {{v0}}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"
        ),
    ));
    out.push((
        "W.smali".to_owned(),
        r".class public final synthetic Lc/W;
.super Ljava/lang/Object;

.method public static w(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lc/C;->c0(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
"
        .to_owned(),
    ));
    out.push((
        "X.smali".to_owned(),
        r".class public Lc/X;
.super Ljava/lang/Object;

.method public static use(II)Ljava/lang/String;
    .registers 2
    invoke-static {p0, p1}, Lc/W;->w(II)Ljava/lang/String;
    move-result-object p0
    return-object p0
.end method
"
        .to_owned(),
    ));
    out
}

#[test]
fn the_caller_observing_walk_charges_each_class_once() {
    let mut used = BTreeMap::new();
    for (depth, reads) in [(1, 1), (250, 1), (250, 2_000)] {
        let srcs = init_chain_sources(depth, reads);
        let Some(()) = with_sources(&srcs, 21, |p| {
            let f = facts(p);
            let key = ("Lc/X;", "use", "(II)Ljava/lang/String;");
            let off = DeobfOptions {
                inline_forwarders: false,
                ..opts()
            };
            let (c, on_used) = clean_used(p, &f, key, &opts(), None, 50_000_000);
            assert!(
                c.kinds().contains(&FoldKind::InlinedWrapper),
                "{depth}/{reads}: {:?}",
                c.record().refusals
            );
            let (_, off_used) = clean_used(p, &f, key, &off, None, 50_000_000);
            used.insert((depth, reads), on_used.saturating_sub(off_used));
        }) else {
            return;
        };
    }
    let extra = |k| used[&k];
    // Each class of the chain is charged when the walk looks at it ...
    assert!(extra((250, 1)) >= extra((1, 1)) + 249, "{used:?}");
    // ... and once per walk, whatever the number of reads that initialise it: the extra
    // reads cost about what scanning them costs, not the chain again for each.
    assert!(
        extra((250, 2_000)) < extra((250, 1)) + 20 * 2_000,
        "{used:?}"
    );
}

#[test]
fn inlined_bodies_stay_proportional_to_the_lifted_method() {
    let mut body = String::new();
    for _ in 0..2_000 {
        body.push_str("    invoke-static {v0, v1}, Lw/B;->fits(II)Ljava/lang/String;\n");
    }
    let user = format!(
        r".class public Lw/G;
.super Ljava/lang/Object;

.method public static many()V
    .registers 2
    const/16 v0, 0x20
    const/16 v1, 0x21
{body}    return-void
.end method
"
    );
    let wrappers = hostile_wrappers();
    let srcs = [
        ("D.smali", DEC),
        ("B.smali", wrappers.as_str()),
        ("G.smali", user.as_str()),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let m = method(p, "Lw/G;", "many", "()V");
        let lifted = lift(p, m, &mut Fuel::new(5_000_000)).expect("lift");
        let c = clean_in(p, f, ("Lw/G;", "many", "()V"), &opts(), None, 500_000_000);
        let bound = (lifted.insts.len() * 8).max(4096) + lifted.insts.len();
        assert!(c.ir.insts.len() <= bound, "{} > {bound}", c.ir.insts.len());
        assert!(c.count("inline-size") >= 1, "{:?}", c.record().refusals);
        assert!(c.kinds().contains(&FoldKind::InlinedWrapper));
    }) else {
        return;
    };
}

/// Out arrays whose slot holds an array the writer allocated (§10.1 with §6.3): the slot is
/// one object, so it folds to a literal only at the one read of that slot, and only when the
/// read runs once per allocation of `out`; two reads of the slot (`same`, `written`), a read
/// with an unknown index beside it (`indexed`) or a read in a loop the writer is not in
/// (`looped`) keep their reads. Added by the P5 gate (the repeated-read half of the aliasing
/// finding that fix-eval5 routed to the stage).
const OUT_ALIAS: &str = r".class public Lo/A;
.super Ljava/lang/Object;

.field public static S:Ljava/lang/Object;

.method private static w([[I)V
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [I
    const/4 v1, 0x7
    const/4 v2, 0x0
    aput v1, v0, v2
    aput-object v0, p0, v2
    return-void
.end method

.method public static same()Z
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [[I
    invoke-static {v0}, Lo/A;->w([[I)V
    const/4 v1, 0x0
    aget-object v2, v0, v1
    aget-object v3, v0, v1
    if-ne v2, v3, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method

.method public static written()I
    .registers 5
    const/4 v0, 0x1
    new-array v0, v0, [[I
    invoke-static {v0}, Lo/A;->w([[I)V
    const/4 v1, 0x0
    aget-object v2, v0, v1
    const/4 v4, 0x5
    aput v4, v2, v1
    aget-object v3, v0, v1
    aget v4, v3, v1
    return v4
.end method

.method public static indexed(I)I
    .registers 6
    const/4 v0, 0x1
    new-array v0, v0, [[I
    invoke-static {v0}, Lo/A;->w([[I)V
    const/4 v1, 0x0
    aget-object v2, v0, v1
    const/4 v4, 0x5
    aput v4, v2, v1
    aget-object v3, v0, p0
    aget v4, v3, v1
    return v4
.end method

.method public static looped()V
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [[I
    invoke-static {v0}, Lo/A;->w([[I)V
    const/4 v1, 0x0
    :loop
    const/4 v2, 0x2
    if-ge v1, v2, :done
    const/4 v2, 0x0
    aget-object v2, v0, v2
    sput-object v2, Lo/A;->S:Ljava/lang/Object;
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    return-void
.end method

.method public static once()I
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [[I
    invoke-static {v0}, Lo/A;->w([[I)V
    const/4 v1, 0x0
    aget-object v2, v0, v1
    aget v3, v2, v1
    return v3
.end method
";

#[test]
fn an_out_param_array_slot_folds_only_at_its_one_read() {
    let Some(()) = with_program(&[("A.smali", OUT_ALIAS)], |p, f| {
        let o = opts();
        for (name, desc) in [
            ("same", "()Z"),
            ("written", "()I"),
            ("indexed", "(I)I"),
            ("looped", "()V"),
        ] {
            let c = clean_in(p, f, ("Lo/A;", name, desc), &o, None, 50_000_000);
            let printed = dexrs_ir::print(&c.ir, p.symbols());
            let r = c.record();
            assert!(
                !r.folds_of(FoldKind::OutParam)
                    .any(|x| matches!(x.value, Some(WireValue::Array(_)))),
                "{name}: an array slot read twice folded\n{printed}"
            );
            assert!(c.has_call("Lo/A;.w"), "{name}: {:?}", c.calls);
        }
        // One read of the slot, not in a loop: the array folds (and what reads it after).
        let c = clean_in(p, f, ("Lo/A;", "once", "()I"), &o, None, 50_000_000);
        let printed = dexrs_ir::print(&c.ir, p.symbols());
        assert!(c.kinds().contains(&FoldKind::OutParam), "{printed}");
    }) else {
        return;
    };
}

/// Target 1 (yidun / `JFlex` `LuaLexer` shape): folding a helper that returns a large primitive
/// array stops at `MAX_FOLD_ARRAY_ELEMS` (4,096) so the stage never materialises a huge
/// `FillArrayData` into the cleaned IR, while `EvalFacts` still keeps larger static tables
/// up to `max-table-size` so element reads from them fold.
const LARGE_ARRAY_UNPACK: &str = r".class public Lt/U;
.super Ljava/lang/Object;

.field private static final BIG:[C

.method static constructor <clinit>()V
    .registers 2
    const v0, 0x10000
    invoke-static {v0}, Lt/U;->unpack(I)[C
    move-result-object v0
    sput-object v0, Lt/U;->BIG:[C
    return-void
.end method

.method private static unpack(I)[C
    .registers 4
    new-array v0, p0, [C
    const/4 v1, 0x0
    const/4 v2, 0x4
    :loop
    if-ge v1, v2, :done
    const/16 v3, 0x61
    aput-char v3, v0, v1
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    return-object v0
.end method

.method public static small()[C
    .registers 1
    const/16 v0, 0x1000
    invoke-static {v0}, Lt/U;->unpack(I)[C
    move-result-object v0
    return-object v0
.end method

.method public static over()[C
    .registers 1
    const/16 v0, 0x1001
    invoke-static {v0}, Lt/U;->unpack(I)[C
    move-result-object v0
    return-object v0
.end method

.method public static huge()[C
    .registers 1
    const v0, 0x10000
    invoke-static {v0}, Lt/U;->unpack(I)[C
    move-result-object v0
    return-object v0
.end method

.method public static readBig()C
    .registers 2
    sget-object v0, Lt/U;->BIG:[C
    const/4 v1, 0x2
    aget-char v0, v0, v1
    return v0
.end method
";

#[test]
fn folded_arrays_stop_at_their_element_bound() {
    let Some(()) = with_program(&[("U.smali", LARGE_ARRAY_UNPACK)], |p, f| {
        let o = opts();
        // At 4,096 elements: folds.
        let c = clean_in(p, f, ("Lt/U;", "small", "()[C"), &o, None, 50_000_000);
        assert!(
            c.record()
                .folds_of(FoldKind::HelperCall)
                .any(|x| matches!(x.value, Some(WireValue::Array(_)))),
            "4096-element array should fold: {:?}",
            c.record()
        );
        // Past 4,096 elements (4,097 and JFlex-sized 65,536): refused as `size`, no giant
        // `FillArrayData` materialised into the cleaned IR.
        for name in ["over", "huge"] {
            let c = clean_in(p, f, ("Lt/U;", name, "()[C"), &o, None, 50_000_000);
            assert!(c.has_call("Lt/U;.unpack"), "{name} should stay a call");
            assert!(
                c.count("size") >= 1,
                "{name} should refuse as size: {:?}",
                c.record().refusals
            );
            assert!(
                c.ir.array_data.is_empty(),
                "{name} should not emit FillArrayData"
            );
        }
        // Static table BIG (65,536 elements) is still tracked by EvalFacts up to
        // `max-table-size`, so element reads from it still fold.
        let c = clean_in(p, f, ("Lt/U;", "readBig", "()C"), &o, None, 50_000_000);
        assert!(
            c.record()
                .folds_of(FoldKind::Constant)
                .any(|x| x.value == Some(WireValue::Char(u16::from(b'a')))),
            "readBig should still fold from BIG table: {:?}",
            c.record()
        );
    }) else {
        return;
    };
}

/// Target 2 (Antidot `zZz.jj.<clinit>` shape): `<clinit>` allocates a non-final static array,
/// stores it into its own static field, fills it, and reads elements directly through the
/// allocating register before any `sget-object`.
const CLINIT_DIRECT_ARRAY: &str = r".class public Lc/Good;
.super Ljava/lang/Object;

.field private static T:[J
.field public static OUT:I

.method static constructor <clinit>()V
    .registers 5
    const/4 v0, 0x2
    new-array v0, v0, [J
    sput-object v0, Lc/Good;->T:[J
    const/4 v1, 0x0
    const-wide/32 v2, 0x56c35e94
    aput-wide v2, v0, v1
    const/4 v1, 0x1
    const-wide/32 v2, 0x11223344
    aput-wide v2, v0, v1
    const/4 v1, 0x0
    aget-wide v2, v0, v1
    long-to-int v2, v2
    const v3, 0x56c35ed1
    xor-int/2addr v2, v3
    sput v2, Lc/Good;->OUT:I
    return-void
.end method
";

const CLINIT_DIRECT_MUTATED: &str = r".class public Lc/Mutated;
.super Ljava/lang/Object;

.field private static T:[J
.field public static OUT:I

.method static constructor <clinit>()V
    .registers 5
    const/4 v0, 0x2
    new-array v0, v0, [J
    sput-object v0, Lc/Mutated;->T:[J
    const/4 v1, 0x0
    const-wide/32 v2, 0x56c35e94
    aput-wide v2, v0, v1
    const/4 v1, 0x0
    aget-wide v2, v0, v1
    long-to-int v2, v2
    const v3, 0x56c35ed1
    xor-int/2addr v2, v3
    sput v2, Lc/Mutated;->OUT:I
    return-void
.end method

.method public static tamper()V
    .registers 4
    sget-object v0, Lc/Mutated;->T:[J
    const/4 v1, 0x0
    const-wide/16 v2, 0x63
    aput-wide v2, v0, v1
    return-void
.end method
";

const CLINIT_DIRECT_SINK: &str = r".class public Lc/Sink;
.super Ljava/lang/Object;

.field public static ARR:[J
";

const CLINIT_DIRECT_ESCAPED: &str = r".class public Lc/Escaped;
.super Ljava/lang/Object;

.field private static T:[J
.field public static OUT:I

.method static constructor <clinit>()V
    .registers 5
    const/4 v0, 0x2
    new-array v0, v0, [J
    sput-object v0, Lc/Escaped;->T:[J
    sput-object v0, Lc/Sink;->ARR:[J
    const/4 v1, 0x0
    const-wide/32 v2, 0x56c35e94
    aput-wide v2, v0, v1
    const/4 v1, 0x0
    aget-wide v2, v0, v1
    long-to-int v2, v2
    const v3, 0x56c35ed1
    xor-int/2addr v2, v3
    sput v2, Lc/Escaped;->OUT:I
    return-void
.end method
";

#[test]
fn clinit_direct_reads_of_own_static_array_fold_when_clean() {
    let srcs = [
        ("Good.smali", CLINIT_DIRECT_ARRAY),
        ("Mutated.smali", CLINIT_DIRECT_MUTATED),
        ("Sink.smali", CLINIT_DIRECT_SINK),
        ("Escaped.smali", CLINIT_DIRECT_ESCAPED),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let o = opts();
        // Positive: clean own static array stored via `sput-object` before `aput`/`aget`.
        let c = clean_in(p, f, ("Lc/Good;", "<clinit>", "()V"), &o, None, 50_000_000);
        assert!(
            c.record()
                .folds_of(FoldKind::Constant)
                .any(|x| x.value == Some(WireValue::Int(0x45))),
            "Good.<clinit> should fold XOR to 0x45: {:?}\n{}",
            c.record(),
            dexrs_ir::print(&c.ir, p.symbols())
        );
        // Negative 1: another method mutates T[0], disqualifying T's clinit reads.
        let c = clean_in(
            p,
            f,
            ("Lc/Mutated;", "<clinit>", "()V"),
            &o,
            None,
            50_000_000,
        );
        assert!(
            !c.record()
                .folds_of(FoldKind::Constant)
                .any(|x| x.value == Some(WireValue::Int(0x45))),
            "Mutated.<clinit> must not fold: {:?}",
            c.record()
        );
        // Negative 2: array also escaped into another class's static before the read.
        let c = clean_in(
            p,
            f,
            ("Lc/Escaped;", "<clinit>", "()V"),
            &o,
            None,
            50_000_000,
        );
        assert!(
            !c.record()
                .folds_of(FoldKind::Constant)
                .any(|x| x.value == Some(WireValue::Int(0x45))),
            "Escaped.<clinit> must not fold: {:?}",
            c.record()
        );
    }) else {
        return;
    };
}

/// Target 3 (`AppGuard` `Hinsectcable` shape): `StringBuilder`-returning decryptors chained
/// through pass-through wrappers, slice opaque degradation across unmodelled/platform feeders
/// (`Float.toString`), and `Class.isLocalClass` / `isAnonymousClass` / `isMemberClass`.
const APPGUARD_DEC: &str = r".class public La/H;
.super Ljava/lang/Object;

.method public static pass(Ljava/lang/StringBuilder;)Ljava/lang/StringBuilder;
    .registers 1
    return-object p0
.end method

.method public static wrap([B)Ljava/lang/StringBuilder;
    .registers 3
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, p0}, Ljava/lang/String;-><init>([B)V
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1, v0}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    invoke-static {v1}, La/H;->pass(Ljava/lang/StringBuilder;)Ljava/lang/StringBuilder;
    move-result-object v0
    return-object v0
.end method

.method public static destroy(Z)Ljava/lang/StringBuilder;
    .registers 6
    const/4 v0, 0x3
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :done
    aget-byte v4, v1, v3
    xor-int/lit8 v4, v4, 0x25
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-static {v2}, La/H;->wrap([B)Ljava/lang/StringBuilder;
    move-result-object v0
    return-object v0
    :data
    .array-data 1
        0x4at
        0x4et
        0x04t
    .end array-data
.end method

.method public static usesFlag(Z)Ljava/lang/StringBuilder;
    .registers 3
    if-eqz p0, :alt
    new-instance v0, Ljava/lang/StringBuilder;
    const-string v1, &quot;yes&quot;
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    return-object v0
    :alt
    new-instance v0, Ljava/lang/StringBuilder;
    const-string v1, &quot;no&quot;
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

.method public static caller()Ljava/lang/String;
    .registers 2
    const/high16 v0, 0x40000000
    invoke-static {v0}, Ljava/lang/Float;->toString(F)Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/lang/Float;->valueOf(Ljava/lang/String;)Ljava/lang/Float;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Float;->intValue()I
    move-result v0
    invoke-static {v0}, Ljava/lang/Character;->isUpperCase(I)Z
    move-result v0
    invoke-static {v0}, La/H;->destroy(Z)Ljava/lang/StringBuilder;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->isLocalClass()Z
    move-result v0
    invoke-static {v0}, La/H;->destroy(Z)Ljava/lang/StringBuilder;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static callerUsesFlag()Ljava/lang/String;
    .registers 2
    const/high16 v0, 0x40000000
    invoke-static {v0}, Ljava/lang/Float;->toString(F)Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/lang/Float;->valueOf(Ljava/lang/String;)Ljava/lang/Float;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Float;->intValue()I
    move-result v0
    invoke-static {v0}, Ljava/lang/Character;->isUpperCase(I)Z
    move-result v0
    invoke-static {v0}, La/H;->usesFlag(Z)Ljava/lang/StringBuilder;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

const NESTING_OUTER: &str = r".class public Ln/Outer;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Ln/Outer$Member;
    }
.end annotation

.method public static host()V
    .registers 0
    return-void
.end method

.method public static checks()I
    .registers 3
    const/4 v0, 0x0
    const-class v1, Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/Class;->isLocalClass()Z
    move-result v1
    if-eqz v1, :c1
    or-int/lit8 v0, v0, 0x1
    :c1
    const-class v1, [B
    invoke-virtual {v1}, Ljava/lang/Class;->isMemberClass()Z
    move-result v1
    if-eqz v1, :c2
    or-int/lit8 v0, v0, 0x2
    :c2
    const-class v1, Ln/Outer$Member;
    invoke-virtual {v1}, Ljava/lang/Class;->isMemberClass()Z
    move-result v1
    if-eqz v1, :c3
    or-int/lit8 v0, v0, 0x4
    :c3
    const-class v1, Ln/Outer$1Local;
    invoke-virtual {v1}, Ljava/lang/Class;->isLocalClass()Z
    move-result v1
    if-eqz v1, :c4
    or-int/lit8 v0, v0, 0x8
    :c4
    const-class v1, Ln/Outer$1;
    invoke-virtual {v1}, Ljava/lang/Class;->isAnonymousClass()Z
    move-result v1
    if-eqz v1, :c5
    or-int/lit8 v0, v0, 0x10
    :c5
    return v0
.end method

.method public static unknownClass()Z
    .registers 1
    const-class v0, Lunknown/Mystery;
    invoke-virtual {v0}, Ljava/lang/Class;->isLocalClass()Z
    move-result v0
    return v0
.end method
";

const NESTING_MEMBER: &str = r".class public Ln/Outer$Member;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Ln/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = &quot;Member&quot;
.end annotation
";

const NESTING_LOCAL: &str = r".class Ln/Outer$1Local;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Ln/Outer;->host()V
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = &quot;Local&quot;
.end annotation
";

const NESTING_ANON: &str = r".class Ln/Outer$1;
.super Ljava/lang/Object;

.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Ln/Outer;->host()V
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x0
    name = null
.end annotation
";

#[test]
fn builder_returning_decryptor_and_class_nesting_predicates() {
    let appguard = APPGUARD_DEC.replace("&quot;", "\"");
    let member = NESTING_MEMBER.replace("&quot;", "\"");
    let local = NESTING_LOCAL.replace("&quot;", "\"");
    let srcs = [
        ("H.smali", appguard.as_str()),
        ("Outer.smali", NESTING_OUTER),
        ("Member.smali", member.as_str()),
        ("Local.smali", local.as_str()),
        ("Anon.smali", NESTING_ANON),
    ];
    let Some(()) = with_program(&srcs, |p, f| {
        let o = opts();
        // Positive 1: AppGuard StringBuilder decryptor chain folds to "ok!".
        let c = clean_in(
            p,
            f,
            ("La/H;", "caller", "()Ljava/lang/String;"),
            &o,
            None,
            50_000_000,
        );
        let want = WireValue::String("ok!".encode_utf16().collect());
        assert!(
            c.record()
                .folds
                .iter()
                .any(|r| r.value.as_ref() == Some(&want)),
            "caller should fold to \"ok!\": {:?}\n{}",
            c.record(),
            dexrs_ir::print(&c.ir, p.symbols())
        );
        assert!(
            !c.has_call("La/H;.destroy"),
            "outer and inner destroy calls should be swept: {:?}",
            c.calls
        );
        // Negative 1: when the helper actually branches on the opaque boolean, it stays.
        let c = clean_in(
            p,
            f,
            ("La/H;", "callerUsesFlag", "()Ljava/lang/String;"),
            &o,
            None,
            50_000_000,
        );
        assert!(
            c.has_call("La/H;.usesFlag"),
            "callerUsesFlag must not fold: {:?}",
            c.calls
        );
        // Positive 2: Class nesting predicates on framework, array, member, local, anonymous.
        let c = clean_in(p, f, ("Ln/Outer;", "checks", "()I"), &o, None, 50_000_000);
        assert!(
            !c.has_call("Ljava/lang/Class;.isLocalClass")
                && !c.has_call("Ljava/lang/Class;.isMemberClass")
                && !c.has_call("Ljava/lang/Class;.isAnonymousClass"),
            "all known nesting predicates should fold: {:?}",
            c.calls
        );
        // Each `if-eqz` branch folded: first two (false) took the skip edge (true), last three
        // (true) fell through (false), yielding `0x4 | 0x8 | 0x10 = 0x1c`.
        let branch_taken: Vec<bool> = c
            .record()
            .folds_of(FoldKind::Branch)
            .filter_map(|r| match r.value {
                Some(WireValue::Boolean(b)) => Some(b),
                _ => None,
            })
            .collect();
        assert_eq!(branch_taken, vec![true, true, false, false, false]);
        assert_eq!(
            c.record().folds_of(FoldKind::Removal).count(),
            5,
            "all five Class nesting predicate calls should be removed: {:?}",
            c.record()
        );
        assert!(c.record().refusals.is_empty(), "{:?}", c.record().refusals);
        // Negative 2: unknown external class must refuse, never guess false.
        let c = clean_in(
            p,
            f,
            ("Ln/Outer;", "unknownClass", "()Z"),
            &o,
            None,
            50_000_000,
        );
        assert!(c.has_call("Ljava/lang/Class;.isLocalClass"));
        assert!(c.count("reflection") >= 1, "{:?}", c.record().refusals);
        // Negative 3: `fold-reflective-bridges = false` refuses Class.isLocalClass.
        let mut no_refl = opts();
        no_refl.fold_reflective_bridges = false;
        let c = clean_in(
            p,
            f,
            ("Ln/Outer;", "checks", "()I"),
            &no_refl,
            None,
            50_000_000,
        );
        assert!(c.has_call("Ljava/lang/Class;.isLocalClass"));
    }) else {
        return;
    };
}

/// Target 4 (`JsonPacker` `NCgUnJdSt.anchorvoice()` shape): pure in-method loop string
/// decryption folds to `return "<decrypted>";`, while throwing dead divisions, static stores,
/// `synchronized` methods, parameter-dependent loops, and `fold-helper-calls=false` refuse.
const LOOP_STRING_DEC: &str = r".class public Lj/N;
.super Ljava/lang/Object;

.field public static COUNTER:I

.method public static anchor()Ljava/lang/String;
    .registers 6
    const/4 v0, 0x5
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :after
    aget-byte v4, v1, v3
    xor-int/lit8 v4, v4, 0x51
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :after
    const/4 v3, 0x0
    const/16 v4, 0x10
    const/4 v5, 0x2
    :dead
    if-ge v3, v0, :ret
    div-int v4, v4, v5
    add-int/lit8 v3, v3, 0x1
    goto :dead
    :ret
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v2}, Ljava/lang/String;-><init>([B)V
    return-object v0
    :data
    .array-data 1
        0x39t
        0x34t
        0x3dt
        0x3dt
        0x3et
    .end array-data
.end method

.method public static divZero()Ljava/lang/String;
    .registers 6
    const/4 v0, 0x5
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :after
    aget-byte v4, v1, v3
    xor-int/lit8 v4, v4, 0x51
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :after
    const/16 v4, 0x10
    const/4 v5, 0x0
    div-int v4, v4, v5
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v2}, Ljava/lang/String;-><init>([B)V
    return-object v0
    :data
    .array-data 1
        0x39t
        0x34t
        0x3dt
        0x3dt
        0x3et
    .end array-data
.end method

.method public static stores()Ljava/lang/String;
    .registers 5
    const/4 v0, 0x5
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :after
    aget-byte v4, v1, v3
    xor-int/lit8 v4, v4, 0x51
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :after
    const/4 v3, 0x1
    sput v3, Lj/N;->COUNTER:I
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v2}, Ljava/lang/String;-><init>([B)V
    return-object v0
    :data
    .array-data 1
        0x39t
        0x34t
        0x3dt
        0x3dt
        0x3et
    .end array-data
.end method

.method public static declared-synchronized synced()Ljava/lang/String;
    .registers 5
    const/4 v0, 0x5
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :after
    aget-byte v4, v1, v3
    xor-int/lit8 v4, v4, 0x51
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :after
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v2}, Ljava/lang/String;-><init>([B)V
    return-object v0
    :data
    .array-data 1
        0x39t
        0x34t
        0x3dt
        0x3dt
        0x3et
    .end array-data
.end method

.method public static usesParam(I)Ljava/lang/String;
    .registers 6
    const/4 v0, 0x5
    new-array v1, v0, [B
    fill-array-data v1, :data
    new-array v2, v0, [B
    const/4 v3, 0x0
    :loop
    if-ge v3, v0, :after
    aget-byte v4, v1, v3
    xor-int/2addr v4, p0
    int-to-byte v4, v4
    aput-byte v4, v2, v3
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :after
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v2}, Ljava/lang/String;-><init>([B)V
    return-object v0
    :data
    .array-data 1
        0x39t
        0x34t
        0x3dt
        0x3dt
        0x3et
    .end array-data
.end method
";

#[test]
fn pure_in_method_loop_string_decryptor_folds_soundly() {
    let Some(()) = with_program(&[("N.smali", LOOP_STRING_DEC)], |p, f| {
        let o = opts();
        // Positive: pure in-method loop decryption with non-zero dead division folds cleanly.
        let c = clean_in(
            p,
            f,
            ("Lj/N;", "anchor", "()Ljava/lang/String;"),
            &o,
            None,
            50_000_000,
        );
        let want = WireValue::String("hello".encode_utf16().collect());
        assert_eq!(
            c.ir.blocks.len(),
            1,
            "{}",
            dexrs_ir::print(&c.ir, p.symbols())
        );
        assert_eq!(c.record().folds.len(), 1, "{:?}", c.record());
        assert_eq!(c.record().folds[0].value.as_ref(), Some(&want));
        // Negative 1..4: div-by-zero, static store, synchronized, parameter-dependent stay.
        for (name, desc) in [
            ("divZero", "()Ljava/lang/String;"),
            ("stores", "()Ljava/lang/String;"),
            ("synced", "()Ljava/lang/String;"),
            ("usesParam", "(I)Ljava/lang/String;"),
        ] {
            let c = clean_in(p, f, ("Lj/N;", name, desc), &o, None, 50_000_000);
            assert!(
                c.ir.blocks.len() > 1,
                "{name} must not whole-method fold:\n{}",
                dexrs_ir::print(&c.ir, p.symbols())
            );
            assert!(
                !c.record()
                    .folds
                    .iter()
                    .any(|r| r.value.as_ref() == Some(&want)),
                "{name} must not fold to \"hello\": {:?}",
                c.record()
            );
        }
        // Negative 5: `fold-helper-calls = false` disables whole-method loop folding.
        let mut no_helpers = opts();
        no_helpers.fold_helper_calls = false;
        let c = clean_in(
            p,
            f,
            ("Lj/N;", "anchor", "()Ljava/lang/String;"),
            &no_helpers,
            None,
            50_000_000,
        );
        assert!(c.ir.blocks.len() > 1);
    }) else {
        return;
    };
}
