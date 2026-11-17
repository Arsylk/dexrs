//! Plugin run P5's evaluator features over smali-assembled methods (`tests/data/ranges`):
//! device ranges (`docs/DEOBF.md` §11.1: a root call of a getter reports its range, anything
//! else refuses), framework queries in arguments (§10.2: the exact ports, a reflective chain
//! into one, `cmp-long`, `cmpl` and `cmpg`) and out-param writers on a fresh array (§10.1).
//! The smali assembler is the jadx distribution's `smali` jar; the tests skip, saying why, when
//! it or `java` is missing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::float_cmp,
    missing_docs
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use dexrs_container::Artifact;
use dexrs_deobf::jdk::ranges::RangeValue;
use dexrs_deobf::{
    CallArg, CallOutcome, DeobfOptions, EvalCx, EvalFacts, Evaluator, Reason, Returned, RootCall,
    WireArray, WireValue,
};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassSet, InvokeKind, MethodId, Program, Role};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// The assembled `classes.dex`, once per test binary; `None` when it cannot be built.
fn dex() -> Option<&'static Path> {
    static DEX: OnceLock<Option<PathBuf>> = OnceLock::new();
    DEX.get_or_init(|| {
        let lib =
            std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
        if !lib.join("smali-3.0.10.jar").is_file() {
            eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
            return None;
        }
        // Under the target directory, not the shared tmpfs, at one path that every run
        // replaces: assembled under a name of this process, then renamed into place (a
        // concurrent run that opened the previous file keeps reading it).
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dexrs-deobf-ranges");
        std::fs::create_dir_all(&dir).ok()?;
        let part = dir.join(format!("classes.{}.dex", std::process::id()));
        let out = dir.join("classes.dex");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ranges");
        let run = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&part)
            .arg(&src)
            .output();
        match run {
            Ok(o) if o.status.success() && part.is_file() => {
                std::fs::rename(&part, &out).expect("rename the assembled DEX into place");
                Some(out)
            }
            Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
            Err(e) => {
                eprintln!("skipped: java cannot run: {e}");
                None
            }
        }
    })
    .as_deref()
}

/// The embedded framework class set (API 37).
fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

/// Runs `f` over the program of the assembled DEX file joined to the framework.
fn with_program<R>(f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let dex = dex()?;
    let artifact = Artifact::open(dex).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(framework()).expect("framework");
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
    }
    program.finish().expect("finish");
    program.build_xrefs();
    Some(f(&program))
}

fn method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let ty = s.lookup_type(class).expect("class");
    let proto = s.lookup_proto_desc(desc).expect("proto");
    s.lookup_method(ty, name, proto)
        .unwrap_or_else(|| panic!("no {class}.{name}{desc}"))
}

fn lifter<'p>(p: &'p Program<'p>) -> impl Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync + 'p {
    move |m, fuel| {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    }
}

fn opts(min_sdk: u32) -> DeobfOptions {
    DeobfOptions {
        min_sdk,
        ..DeobfOptions::default()
    }
}

/// Runs `f` with a new evaluator over `p` at `min-sdk` 21 and no facts.
fn with_eval<R>(p: &Program<'_>, f: impl FnOnce(&mut Evaluator<'_, '_>, &Program<'_>) -> R) -> R {
    let facts = EvalFacts::new();
    let o = opts(21);
    let lift = lifter(p);
    let mut ev = Evaluator::new(EvalCx {
        program: p,
        facts: &facts,
        opts: &o,
        lift: &lift,
    });
    f(&mut ev, p)
}

fn root(m: MethodId, args: Vec<CallArg>) -> RootCall {
    RootCall {
        site: m,
        kind: InvokeKind::Static,
        method: m,
        args,
    }
}

/// Calls `class.name desc` statically over `args` in a new evaluator.
fn call(p: &Program<'_>, class: &str, name: &str, desc: &str, args: Vec<CallArg>) -> CallOutcome {
    with_eval(p, |ev, p| {
        ev.call(
            &root(method(p, class, name, desc), args),
            &mut Fuel::new(50_000_000),
        )
    })
}

fn value(out: &CallOutcome) -> &WireValue {
    match &out.result {
        Ok(Returned::Value { value, .. }) => value,
        other => panic!("not a value: {other:?}"),
    }
}

fn refusal(out: &CallOutcome) -> Reason {
    match &out.result {
        Err(r) => r.reason,
        other => panic!("not refused: {other:?}"),
    }
}

// ---- §11.1 device ranges ----

/// A root call of a getter reports its range, resting on its row, with the getter's API level
/// and class initialisation; whatever `device-ranges` says (the evaluator never reads it).
#[test]
fn a_root_call_of_a_device_range_getter_reports_its_range() {
    with_program(|p| {
        for on in [false, true] {
            let facts = EvalFacts::new();
            let o = DeobfOptions {
                device_ranges: on,
                ..opts(21)
            };
            let lift = lifter(p);
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &facts,
                opts: &o,
                lift: &lift,
            });
            let m = method(p, "Landroid/view/ViewConfiguration;", "getTouchSlop", "()I");
            let mut fuel = Fuel::new(1_000);
            let out = ev.call(&root(m, vec![]), &mut fuel);
            assert_eq!(refusal(&out), Reason::DeviceRange);
            let r = out.range.expect("a range");
            assert_eq!((r.lo, r.hi, r.wide), (0, 255, false));
            assert_eq!(r.sources.lines().len(), 1);
            assert!(
                r.sources
                    .text()
                    .contains("ViewConfiguration.getTouchSlop()"),
                "{}",
                r.sources.text()
            );
            assert_eq!(out.effects.max_api, 1);
            let vc = p
                .symbols()
                .lookup_type("Landroid/view/ViewConfiguration;")
                .unwrap();
            assert!(out.effects.inits.contains(&vc));
            assert_eq!(out.fuel, 1);
            assert_eq!(fuel.remaining(), 999);
            // Determinism: the same call gives the same outcome.
            assert_eq!(ev.call(&root(m, vec![]), &mut Fuel::new(1_000)), out);
        }
        // A long clock, and a getter with an argument (any thread: the same range).
        let clock = with_eval(p, |ev, p| {
            let m = method(p, "Landroid/os/SystemClock;", "uptimeMillis", "()J");
            ev.call(&root(m, vec![]), &mut Fuel::new(1_000))
        });
        let r = clock.range.unwrap();
        assert_eq!((r.lo, r.hi, r.wide), (1, i64::MAX, true));
        let prio = with_eval(p, |ev, p| {
            let m = method(p, "Landroid/os/Process;", "getThreadPriority", "(I)I");
            ev.call(&root(m, vec![CallArg::opaque("I")]), &mut Fuel::new(1_000))
        });
        let r = prio.range.unwrap();
        assert_eq!((r.lo, r.hi), (-20, 19));
        assert!(!r.sources.rows().next().unwrap().pure);
    });
}

/// `getTouchSlop() >> 8` is 0 for every value of the range, so the stage's algebra folds it
/// (in the mode); a clock's `% 7` is not one value (`notOpaque`, negative).
#[test]
fn the_reported_range_folds_only_through_the_algebra() {
    with_program(|p| {
        let slop = with_eval(p, |ev, p| {
            let m = method(p, "Landroid/view/ViewConfiguration;", "getTouchSlop", "()I");
            ev.call(&root(m, vec![]), &mut Fuel::new(1_000))
        })
        .range
        .unwrap();
        let eight = RangeValue::constant(&WireValue::Int(8)).unwrap();
        let shifted =
            RangeValue::binary(dexrs_ir::BinOp::Shr, dexrs_ir::NumKind::Int, &slop, &eight)
                .unwrap();
        assert_eq!(shifted.singleton(), Some(WireValue::Int(0)));
        assert!(!shifted.sources.is_empty());
        let clock = with_eval(p, |ev, p| {
            let m = method(p, "Landroid/os/SystemClock;", "uptimeMillis", "()J");
            ev.call(&root(m, vec![]), &mut Fuel::new(1_000))
        })
        .range
        .unwrap();
        let seven = RangeValue::constant(&WireValue::Long(7)).unwrap();
        assert_eq!(
            RangeValue::binary(
                dexrs_ir::BinOp::Rem,
                dexrs_ir::NumKind::Long,
                &clock,
                &seven
            ),
            None
        );
    });
}

/// Inside an interpreted body a getter stops the evaluation (no range ever flows through one,
/// so no value, fact or memo entry rests on an assumption); the call that interprets it
/// reports no range.
#[test]
fn a_device_range_getter_inside_a_body_refuses() {
    with_program(|p| {
        for name in ["slop", "viaSub"] {
            let out = call(p, "Lr/R;", name, "()I", vec![]);
            assert_eq!(refusal(&out), Reason::DeviceRange, "{name}");
            assert_eq!(out.range, None, "{name}");
        }
        let out = call(p, "Lr/R;", "clock", "()J", vec![]);
        assert_eq!(refusal(&out), Reason::DeviceRange);
        assert_eq!(Reason::DeviceRange.name(), "device-range");
    });
}

/// The getter named through a program subclass resolves to the framework's (a range); a
/// program subclass that declares its own static `getTouchSlop` is evaluated as program code.
#[test]
fn a_program_definition_is_no_device_range() {
    with_program(|p| {
        let via = with_eval(p, |ev, p| {
            let m = method(p, "Lr/Vc;", "getTouchSlop", "()I");
            ev.call(&root(m, vec![]), &mut Fuel::new(1_000))
        });
        assert_eq!(refusal(&via), Reason::DeviceRange);
        assert!(via.range.is_some());
        let own = call(p, "Lr/R;", "own", "()I", vec![]);
        assert_eq!(value(&own), &WireValue::Int(5));
        assert_eq!(own.range, None);
        let own_root = with_eval(p, |ev, p| {
            let m = method(p, "Lr/Vc2;", "getTouchSlop", "()I");
            ev.call(&root(m, vec![]), &mut Fuel::new(1_000_000))
        });
        assert_eq!(value(&own_root), &WireValue::Int(5));
        assert_eq!(own_root.range, None);
    });
}

// ---- §10.2 framework queries in arguments ----

/// `(char) (TextUtils.getTrimmedLength("") + 41397) + Color.blue(0)`: the exact ports fold a
/// call-site argument hidden behind framework queries.
#[test]
fn arguments_behind_exact_framework_queries_fold() {
    with_program(|p| {
        let out = call(p, "Lr/R;", "hidden", "()I", vec![]);
        assert_eq!(value(&out), &WireValue::Int(41397));
    });
}

/// `Class.forName("android.graphics.Color").getMethod("rgb", int, int, int).invoke(null, 0, 0,
/// 0)` folds through §8.1 and the port (positive); the same chain into a device-range getter
/// refuses (negative): ranges are read only at a root call.
#[test]
fn a_reflective_chain_into_an_exact_port_folds_into_a_range_does_not() {
    with_program(|p| {
        let out = call(p, "Lr/R;", "reflRgb", "()I", vec![]);
        assert_eq!(value(&out), &WireValue::Int(0xff00_0000_u32 as i32));
        let out = call(p, "Lr/R;", "reflClock", "()J", vec![]);
        assert!(
            matches!(
                refusal(&out),
                Reason::DeviceRange | Reason::Unmodelled | Reason::Reflection
            ),
            "{out:?}"
        );
        assert_eq!(out.range, None);
    });
}

/// `cmp-long`, `cmpl` and `cmpg` over `float` and `double` (§3.2): the order, and the NaN
/// bias of each opcode.
#[test]
fn comparisons_evaluate_with_their_nan_bias() {
    with_program(|p| {
        let l = |a: i64, b: i64| {
            value(&call(
                p,
                "Lr/R;",
                "cmpL",
                "(JJ)I",
                vec![
                    CallArg::new(WireValue::Long(a)),
                    CallArg::new(WireValue::Long(b)),
                ],
            ))
            .clone()
        };
        assert_eq!(l(1, 2), WireValue::Int(-1));
        assert_eq!(l(i64::MIN, i64::MAX), WireValue::Int(-1));
        assert_eq!(l(5, 5), WireValue::Int(0));
        assert_eq!(l(-1, -2), WireValue::Int(1));
        let f = |name: &str, a: f32, b: f32| {
            value(&call(
                p,
                "Lr/R;",
                name,
                "(FF)I",
                vec![
                    CallArg::new(WireValue::Float(a.to_bits())),
                    CallArg::new(WireValue::Float(b.to_bits())),
                ],
            ))
            .clone()
        };
        assert_eq!(f("cmplF", 1.0, 2.0), WireValue::Int(-1));
        assert_eq!(f("cmpgF", 2.0, 1.0), WireValue::Int(1));
        assert_eq!(f("cmplF", -0.0, 0.0), WireValue::Int(0));
        assert_eq!(f("cmplF", f32::NAN, 0.0), WireValue::Int(-1));
        assert_eq!(f("cmpgF", f32::NAN, 0.0), WireValue::Int(1));
        let d = |name: &str, a: f64, b: f64| {
            value(&call(
                p,
                "Lr/R;",
                name,
                "(DD)I",
                vec![
                    CallArg::new(WireValue::Double(a.to_bits())),
                    CallArg::new(WireValue::Double(b.to_bits())),
                ],
            ))
            .clone()
        };
        assert_eq!(d("cmplD", 0.5, 0.25), WireValue::Int(1));
        assert_eq!(d("cmplD", 0.0, f64::NAN), WireValue::Int(-1));
        assert_eq!(d("cmpgD", 0.0, f64::NAN), WireValue::Int(1));
        assert_eq!(d("cmpgD", f64::INFINITY, f64::INFINITY), WireValue::Int(0));
        // An opaque operand is no constant (negative).
        let out = call(
            p,
            "Lr/R;",
            "cmpL",
            "(JJ)I",
            vec![CallArg::opaque("J"), CallArg::new(WireValue::Long(0))],
        );
        assert_eq!(refusal(&out), Reason::Opaque);
    });
}

// ---- §10.1 out-param writers ----

fn slots(n: usize) -> CallArg {
    CallArg::array(
        WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/Object;".into(),
            items: vec![WireValue::Null("Ljava/lang/Object;".into()); n],
        }),
        true,
    )
}

/// The writer interpreted on a fresh array: what it stored into `out[k]`, and the proof that
/// it stored nothing else (positive); a second written argument, a static store, an element
/// with no value form and an element aliasing an argument (negatives).
#[test]
fn an_out_param_writer_reports_what_it_stored_and_nothing_else() {
    with_program(|p| {
        with_eval(p, |ev, p| {
            let w = method(p, "Lr/O;", "w", "(I[Ljava/lang/Object;)V");
            let call = root(w, vec![CallArg::new(WireValue::Int(42)), slots(1)]);
            let mut fuel = Fuel::new(10_000_000);
            let out = ev.call_out_param(&call, 1, &mut fuel);
            assert_eq!(out.outcome.result, Ok(Returned::Void));
            assert_eq!(out.stored, vec![Some(WireValue::string("42"))]);
            assert!(out.only_out);
            assert!(out.outcome.effects.written_args.contains(&1));
            // Memoised: a hit charges what the miss did.
            let spent = 10_000_000 - fuel.remaining();
            let again = ev.call_out_param(&call, 1, &mut fuel);
            assert_eq!(again, out);
            assert_eq!(10_000_000 - fuel.remaining(), 2 * spent);
            assert_eq!(out.outcome.fuel, spent);
        });
        with_eval(p, |ev, p| {
            // Two slots: the untouched one reads back as null.
            let w = method(p, "Lr/O;", "w", "(I[Ljava/lang/Object;)V");
            let out = ev.call_out_param(
                &root(w, vec![CallArg::new(WireValue::Int(-7)), slots(2)]),
                1,
                &mut Fuel::new(10_000_000),
            );
            assert_eq!(
                out.stored,
                vec![
                    Some(WireValue::string("-7")),
                    Some(WireValue::Null("Ljava/lang/Object;".into()))
                ]
            );
            let none = method(p, "Lr/O;", "none", "([Ljava/lang/Object;)V");
            let out = ev.call_out_param(&root(none, vec![slots(1)]), 0, &mut Fuel::new(1_000_000));
            assert!(out.only_out);
            assert_eq!(
                out.stored,
                vec![Some(WireValue::Null("Ljava/lang/Object;".into()))]
            );
            // A fresh array element folds; a string beside it too.
            let fresh = method(p, "Lr/O;", "fresh", "([Ljava/lang/Object;)V");
            let out = ev.call_out_param(&root(fresh, vec![slots(2)]), 0, &mut Fuel::new(1_000_000));
            assert_eq!(
                out.stored,
                vec![
                    Some(WireValue::Array(WireArray::Int(vec![7, 0]))),
                    Some(WireValue::string("s"))
                ]
            );
            assert!(out.only_out);
        });
        with_eval(p, |ev, p| {
            // Another argument array written: not only out.
            let two = method(p, "Lr/O;", "two", "([Ljava/lang/Object;[I)V");
            let other = CallArg::array(WireValue::Array(WireArray::Int(vec![0])), true);
            let out = ev.call_out_param(
                &root(two, vec![slots(1), other]),
                0,
                &mut Fuel::new(1_000_000),
            );
            assert_eq!(out.stored, vec![Some(WireValue::string("a"))]);
            assert!(!out.only_out);
            // A scratch object has no value form.
            let scratch = method(p, "Lr/O;", "scratch", "([Ljava/lang/Object;)V");
            let out =
                ev.call_out_param(&root(scratch, vec![slots(1)]), 0, &mut Fuel::new(1_000_000));
            assert_eq!(out.stored, vec![None]);
            assert!(out.only_out);
            // An argument's array stored into out is not fresh: no value.
            let alias = method(
                p,
                "Lr/O;",
                "alias",
                "([Ljava/lang/Object;[Ljava/lang/Object;)V",
            );
            let other = CallArg::array(
                WireValue::Array(WireArray::Ref {
                    ty: "[Ljava/lang/Object;".into(),
                    items: vec![WireValue::string("x")],
                }),
                false,
            );
            let out = ev.call_out_param(
                &root(alias, vec![slots(1), other]),
                0,
                &mut Fuel::new(1_000_000),
            );
            assert_eq!(out.stored, vec![None]);
            // A static store refuses the evaluation: nothing is stored, nothing proven.
            let counted = method(p, "Lr/O;", "counted", "([Ljava/lang/Object;)V");
            let out =
                ev.call_out_param(&root(counted, vec![slots(1)]), 0, &mut Fuel::new(1_000_000));
            assert!(out.outcome.result.is_err());
            assert!(out.stored.is_empty());
            assert!(!out.only_out);
        });
    });
}

/// An array is one object (§6.4): an element of `out` whose array another element, another
/// argument or the returned value also holds has no value form of its own, since two literals
/// would not alias (`out[0] == out[1]` would turn false). The string beside them still folds.
#[test]
fn an_out_param_array_shared_with_anything_the_caller_holds_is_not_exported() {
    with_program(|p| {
        with_eval(p, |ev, p| {
            // One array in two slots.
            let same = method(p, "Lr/O;", "same", "([Ljava/lang/Object;)V");
            let out = ev.call_out_param(&root(same, vec![slots(3)]), 0, &mut Fuel::new(1_000_000));
            assert_eq!(out.outcome.result, Ok(Returned::Void));
            assert_eq!(out.stored, vec![None, None, Some(WireValue::string("s"))]);
            assert!(out.only_out);
            // An array nested in another slot's array.
            let nested = method(p, "Lr/O;", "nested", "([Ljava/lang/Object;)V");
            let out =
                ev.call_out_param(&root(nested, vec![slots(2)]), 0, &mut Fuel::new(1_000_000));
            assert_eq!(out.outcome.result, Ok(Returned::Void));
            assert_eq!(out.stored, vec![None, None]);
            // An array also stored into another (writable) argument.
            let leak = method(
                p,
                "Lr/O;",
                "leak",
                "([Ljava/lang/Object;[Ljava/lang/Object;)V",
            );
            let out = ev.call_out_param(
                &root(leak, vec![slots(1), slots(1)]),
                0,
                &mut Fuel::new(1_000_000),
            );
            assert_eq!(out.outcome.result, Ok(Returned::Void));
            assert_eq!(out.stored, vec![None]);
            assert!(!out.only_out);
            // An array also returned.
            let ret = method(p, "Lr/O;", "ret", "([Ljava/lang/Object;)[I");
            let out = ev.call_out_param(&root(ret, vec![slots(1)]), 0, &mut Fuel::new(1_000_000));
            assert!(out.outcome.result.is_ok());
            assert_eq!(out.stored, vec![None]);
            // The unshared array still exports (positive).
            let fresh = method(p, "Lr/O;", "fresh", "([Ljava/lang/Object;)V");
            let out = ev.call_out_param(&root(fresh, vec![slots(2)]), 0, &mut Fuel::new(1_000_000));
            assert_eq!(
                out.stored,
                vec![
                    Some(WireValue::Array(WireArray::Int(vec![7, 0]))),
                    Some(WireValue::string("s"))
                ]
            );
        });
    });
}

/// Reading `out` back is charged and linear: a writer that stores one array of `m` fresh
/// arrays (and `out` itself) into each of `n` slots costs the read-back at least `n + m`
/// units on top of the call's own fuel, so that fuel bounds it (before the fix, one uncharged
/// walk per slot made it O(n * m) in time for `n` units).
#[test]
fn an_out_param_read_back_is_charged_linearly() {
    const N: usize = 300;
    const M: i32 = 300;
    let Some(spent) = with_program(|p| {
        let hostile = method(p, "Lr/O;", "hostile", "(I[Ljava/lang/Object;)V");
        let call = root(hostile, vec![CallArg::new(WireValue::Int(M)), slots(N)]);
        // The call's own fuel.
        let own = with_eval(p, |ev, _| {
            let mut fuel = Fuel::new(50_000_000);
            let out = ev.call(&call, &mut fuel);
            assert_eq!(out.result, Ok(Returned::Void));
            50_000_000 - fuel.remaining()
        });
        // With the call's fuel and one unit per slot, the walk exhausts the budget.
        with_eval(p, |ev, _| {
            let out = ev.call_out_param(&call, 1, &mut Fuel::new(own + N as u64 + 8));
            assert_eq!(refusal(&out.outcome), Reason::Budget);
            assert!(out.stored.is_empty());
        });
        with_eval(p, |ev, _| {
            let mut fuel = Fuel::new(50_000_000);
            let out = ev.call_out_param(&call, 1, &mut fuel);
            assert_eq!(out.outcome.result, Ok(Returned::Void));
            // Every slot holds `a`, which holds `out`: none is exported.
            assert_eq!(out.stored, vec![None; N]);
            (50_000_000 - fuel.remaining()) - own
        })
    }) else {
        return;
    };
    let (n, m) = (N as u64, M as u64);
    assert!(spent >= 2 * n + m, "read-back charged {spent}");
    assert!(spent <= 4 * (n + m) + 16, "read-back charged {spent}");
}
