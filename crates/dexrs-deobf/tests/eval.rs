//! The evaluator over smali-assembled methods (`tests/data/eval`): decoders of the shapes the
//! plugin's samples use, refusals, fuel and the memo, local arrays, builder replay and
//! straight-line prefixes. The smali assembler is the jadx distribution's `smali` jar; the
//! tests skip, saying why, when it or `java` is missing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::items_after_statements,
    missing_docs
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use dexrs_container::Artifact;
use dexrs_deobf::{
    CallArg, ClassFacts, DeobfOptions, EvalCx, EvalFacts, Evaluator, Flow, Frame, PrefixStop,
    Provenance, Reason, Returned, RootCall, WireArray, WireValue, known_array, replay_builder,
};
use dexrs_ir::{Fuel, InstId, MethodIr, Op};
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
        let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = tmp.join(format!("dexrs-deobf-eval-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let out = dir.join("classes.dex");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/eval");
        let run = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&out)
            .arg(&src)
            .output();
        match run {
            Ok(o) if o.status.success() && out.is_file() => Some(out),
            Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
            Err(e) => {
                eprintln!("skipped: java cannot run: {e}");
                None
            }
        }
    })
    .as_deref()
}

/// The embedded framework class set.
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

/// The method `class.name desc` of the program.
fn method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let ty = s.lookup_type(class).expect("class");
    let proto = s.lookup_proto_desc(desc).expect("proto");
    s.lookup_method(ty, name, proto)
        .unwrap_or_else(|| panic!("no {class}.{name}{desc}"))
}

/// The lifter `StageCx::lift` stands for: the method's IR, its cost charged to `fuel`.
fn lifter<'p>(p: &'p Program<'p>) -> impl Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync + 'p {
    move |m, fuel| {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    }
}

fn opts() -> DeobfOptions {
    DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    }
}

/// Calls `class.name desc` statically over `args`.
fn call(
    p: &Program<'_>,
    facts: &EvalFacts,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<CallArg>,
) -> dexrs_deobf::CallOutcome {
    call_with(p, facts, &opts(), class, name, desc, args)
}

/// [`call`] under options `o`.
fn call_with(
    p: &Program<'_>,
    facts: &EvalFacts,
    o: &DeobfOptions,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<CallArg>,
) -> dexrs_deobf::CallOutcome {
    let lift = lifter(p);
    let o = o.clone();
    let mut ev = Evaluator::new(EvalCx {
        program: p,
        facts,
        opts: &o,
        lift: &lift,
    });
    let m = method(p, class, name, desc);
    ev.call(
        &RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args,
        },
        &mut Fuel::new(10_000_000),
    )
}

fn value(out: &dexrs_deobf::CallOutcome) -> &WireValue {
    match &out.result {
        Ok(Returned::Value { value, .. }) => value,
        other => panic!("not a value: {other:?}"),
    }
}

fn refusal(out: &dexrs_deobf::CallOutcome) -> Reason {
    match &out.result {
        Err(r) => r.reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn decoders_fold_through_their_bodies() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "xor",
            "(I)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Int(7))],
        );
        assert_eq!(value(&out), &WireValue::string("hello"));
        assert!(out.effects.is_pure());
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "sb",
            "(I)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Int(-3))],
        );
        assert_eq!(value(&out), &WireValue::string("id=-3!"));
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "scratch",
            "()Ljava/lang/String;",
            vec![],
        );
        // Rc is not init-pure by the (empty) facts, but its initialisation is not needed:
        // the scratch object's class has no <clinit> facts, so the allocation refuses.
        assert_eq!(refusal(&out), Reason::ClinitOrder);
        let mut facts = EvalFacts::new();
        facts.set_init_pure(p.symbols().lookup_type("Lt/Rc;").unwrap());
        let out = call(
            p,
            &facts,
            "Lt/Dec;",
            "scratch",
            "()Ljava/lang/String;",
            vec![],
        );
        assert_eq!(value(&out), &WireValue::string("hall"));
        assert!(
            out.effects
                .inits
                .contains(&p.symbols().lookup_type("Lt/Rc;").unwrap())
        );
    });
}

#[test]
fn opaque_arguments_are_passed_and_receivers_recorded() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "useArg",
            "(Ljava/lang/Object;I)I",
            vec![
                CallArg::opaque("Ljava/lang/Object;"),
                CallArg::new(WireValue::Int(21)),
            ],
        );
        assert_eq!(value(&out), &WireValue::Int(42));
        assert!(out.effects.receivers.is_empty());
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "recv",
            "(Lt/Key;I)I",
            vec![CallArg::opaque("Lt/Key;"), CallArg::new(WireValue::Int(1))],
        );
        assert_eq!(value(&out), &WireValue::Int(2));
        assert_eq!(
            out.effects.receivers.iter().copied().collect::<Vec<_>>(),
            [0],
            "the opaque key was a receiver"
        );
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "recvOpen",
            "(Lt/Base;)I",
            vec![CallArg::opaque("Lt/Base;")],
        );
        assert_eq!(refusal(&out), Reason::Opaque);
    });
}

#[test]
fn refusals_name_their_reason() {
    with_program(|p| {
        let none = EvalFacts::new();
        assert_eq!(
            refusal(&call(p, &none, "Lt/Dec;", "npe", "()I", vec![])),
            Reason::Throws
        );
        assert_eq!(
            refusal(&call(p, &none, "Lt/Dec;", "readStatic", "()I", vec![])),
            Reason::Mutable
        );
        assert_eq!(
            refusal(&call(p, &none, "Lt/Dec;", "store", "()V", vec![])),
            Reason::Store
        );
        assert_eq!(
            refusal(&call(
                p,
                &none,
                "Lt/Dec;",
                "deep",
                "(I)I",
                vec![CallArg::new(WireValue::Int(30))]
            )),
            Reason::Depth
        );
        // §3.3: hostile sizes refuse without allocating; a negative one throws.
        let big = |n: i32| {
            call(
                p,
                &none,
                "Lt/Dec;",
                "bigArray",
                "(I)I",
                vec![CallArg::new(WireValue::Int(n))],
            )
        };
        assert_eq!(refusal(&big(4_000_001)), Reason::Size);
        assert_eq!(refusal(&big(i32::MAX)), Reason::Size);
        assert_eq!(refusal(&big(-1)), Reason::Throws);
        assert_eq!(value(&big(10)), &WireValue::Int(10));
        let shallow = call(
            p,
            &none,
            "Lt/Dec;",
            "deep",
            "(I)I",
            vec![CallArg::new(WireValue::Int(10))],
        );
        assert_eq!(value(&shallow), &WireValue::Int(10));
        // A scratch object whose toString reaches Object's: identity, not a depth overrun.
        let mut facts = EvalFacts::new();
        facts.set_init_pure(p.symbols().lookup_type("Lt/Named;").unwrap());
        assert_eq!(
            refusal(&call(
                p,
                &facts,
                "Lt/Dec;",
                "superToString",
                "()Ljava/lang/String;",
                vec![]
            )),
            Reason::Identity
        );
    });
}

#[test]
fn static_reads_follow_the_facts() {
    with_program(|p| {
        let s = p.symbols();
        let tab = s.lookup_type("Lt/Tab;").unwrap();
        let v = s.lookup_field_desc("Lt/Tab;->V:I").unwrap();
        let key = s.lookup_field_desc("Lt/Tab;->KEY:[B").unwrap();
        let mut facts = EvalFacts::new();
        facts.insert_static(v, tab, WireValue::Int(5));
        facts.insert_static(key, tab, WireValue::Array(WireArray::Byte(vec![1, 2, 3])));
        // The facts know nothing of the class: every site may run during its initialisation.
        assert_eq!(
            refusal(&call(p, &facts, "Lt/Dec;", "readStatic", "()I", vec![])),
            Reason::ClinitOrder
        );
        facts.set_class(
            tab,
            ClassFacts {
                init_pure: true,
                ..ClassFacts::default()
            },
        );
        let out = call(p, &facts, "Lt/Dec;", "readStatic", "()I", vec![]);
        assert_eq!(value(&out), &WireValue::Int(8));
        assert!(out.effects.inits.contains(&tab));
        let read = method(p, "Lt/Dec;", "readStatic", "()I");
        facts.set_class(
            tab,
            ClassFacts {
                init_pure: true,
                during: [read].into(),
                ..ClassFacts::default()
            },
        );
        assert_eq!(
            refusal(&call(p, &facts, "Lt/Dec;", "readStatic", "()I", vec![])),
            Reason::ClinitOrder
        );
    });
}

#[test]
fn argument_arrays_are_written_only_when_writable() {
    with_program(|p| {
        let none = EvalFacts::new();
        let arr = WireValue::Array(WireArray::Byte(vec![0, 0]));
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "writesArg",
            "([B)I",
            vec![CallArg::array(arr.clone(), true)],
        );
        assert_eq!(value(&out), &WireValue::Int(9));
        assert!(out.effects.written_args.contains(&0));
        assert!(!out.effects.is_pure());
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "writesArg",
            "([B)I",
            vec![CallArg::array(arr, false)],
        );
        assert_eq!(refusal(&out), Reason::Store);
    });
}

#[test]
fn fuel_bounds_loops_and_the_memo_recharges() {
    with_program(|p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let m = method(p, "Lt/Dec;", "loop", "(I)I");
        let root = |n: i32| RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: vec![CallArg::new(WireValue::Int(n))],
        };
        // A loop whose trip count exceeds the fuel stops with `budget`.
        let mut small = Fuel::new(500);
        let out = ev.call(&root(1_000_000), &mut small);
        assert_eq!(refusal(&out), Reason::Budget);
        assert!(small.is_exhausted());
        // A memo hit charges what the miss charged, and gives the same outcome.
        let mut f1 = Fuel::new(1_000_000);
        let first = ev.call(&root(100), &mut f1);
        let mut f2 = Fuel::new(1_000_000);
        let second = ev.call(&root(100), &mut f2);
        assert_eq!(first, second);
        assert_eq!(f1.remaining(), f2.remaining());
        assert!(first.fuel > 300, "{}", first.fuel);
        // A fresh evaluator (no memo) charges the same, lift included.
        let mut fresh = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let mut f3 = Fuel::new(1_000_000);
        let third = fresh.call(&root(100), &mut f3);
        assert_eq!(third, first);
        assert_eq!(f3.remaining(), f1.remaining());
        // A memo hit without the fuel the miss charged is a budget refusal.
        let mut tiny = Fuel::new(10);
        assert_eq!(refusal(&ev.call(&root(100), &mut tiny)), Reason::Budget);
    });
}

/// The instruction of `ir` that calls `name`.
fn call_of(p: &Program<'_>, ir: &MethodIr, name: &str) -> InstId {
    let s = p.symbols();
    ir.insts
        .iter()
        .position(|i| match i.op {
            Op::Invoke {
                target: dexrs_ir::InvokeTarget::Method(m),
                ..
            } => s.get_string(s.method(m).name) == Some(name),
            _ => false,
        })
        .map(|i| InstId(i as u32))
        .expect("call")
}

/// The constants of `ir` in the value form (what clean would know).
fn constants(ir: &MethodIr, p: &Program<'_>) -> impl Fn(dexrs_ir::ValueId) -> Option<WireValue> {
    let mut map = std::collections::HashMap::new();
    for inst in &ir.insts {
        if let Op::Const { dst, value } = inst.op {
            let w = match value {
                dexrs_ir::ConstValue::I32(v) => WireValue::Int(v),
                dexrs_ir::ConstValue::I64(v) => WireValue::Long(v),
                dexrs_ir::ConstValue::String(_) => WireValue::String(
                    ir.const_string(p.symbols(), dst)
                        .unwrap()
                        .into_owned()
                        .into(),
                ),
                _ => continue,
            };
            map.insert(dst, w);
        }
    }
    move |v| map.get(&v).cloned()
}

#[test]
fn local_arrays_and_builders_are_known_only_when_unconditional() {
    with_program(|p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts();
        let ir = lift(
            method(p, "Lt/Dec;", "caller", "(I)Ljava/lang/String;"),
            &mut Fuel::unlimited(),
        )
        .unwrap();
        let flow = Flow::new(&ir);
        let known = constants(&ir, p);
        // The byte array passed to writesArg: {0, 1, 0}.
        let at = call_of(p, &ir, "writesArg");
        let Op::Invoke { args, .. } = ir.insts[at.index()].op else {
            panic!()
        };
        let arr = ir.operands_of(args)[0];
        let k = known_array(
            &flow,
            p.symbols(),
            arr,
            at,
            &known,
            1000,
            &mut Fuel::new(100_000),
        )
        .expect("known contents");
        assert_eq!(k.value, WireValue::Array(WireArray::Byte(vec![0, 1, 0])));
        // The builder observed by toString replays to "ab".
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let obs = call_of(p, &ir, "toString");
        let r = replay_builder(&mut ev, &flow, obs, &known, &mut Fuel::new(100_000)).unwrap();
        assert_eq!(r, WireValue::string("ab"));
        // A builder appended to on one branch is not replayed.
        let ir2 = lift(
            method(p, "Lt/Dec;", "callerCond", "(I)Ljava/lang/String;"),
            &mut Fuel::unlimited(),
        )
        .unwrap();
        let flow2 = Flow::new(&ir2);
        let known2 = constants(&ir2, p);
        let obs2 = call_of(p, &ir2, "toString");
        assert_eq!(
            replay_builder(&mut ev, &flow2, obs2, &known2, &mut Fuel::new(100_000))
                .unwrap_err()
                .reason,
            Reason::Unmodelled
        );
        // An array stored to on one branch has unknown contents at the call.
        let ir3 = lift(
            method(p, "Lt/Dec;", "arrCond", "(I)I"),
            &mut Fuel::unlimited(),
        )
        .unwrap();
        let flow3 = Flow::new(&ir3);
        let known3 = constants(&ir3, p);
        let at3 = call_of(p, &ir3, "writesArg");
        let Op::Invoke { args, .. } = ir3.insts[at3.index()].op else {
            panic!()
        };
        assert_eq!(
            known_array(
                &flow3,
                p.symbols(),
                ir3.operands_of(args)[0],
                at3,
                &known3,
                1000,
                &mut Fuel::new(100_000)
            ),
            None
        );
    });
}

#[test]
fn a_clinit_prefix_runs_with_its_helper_in_place() {
    with_program(|p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts();
        let s = p.symbols();
        let tab = s.lookup_type("Lt/Tab;").unwrap();
        let clinit = method(p, "Lt/Tab;", "<clinit>", "()V");
        let ir = lift(clinit, &mut Fuel::unlimited()).unwrap();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        ev.begin_simulation(&[tab], &[]);
        let mut frame = Frame::new(&ir);
        let run = ev.run_prefix(&ir, &mut frame, &mut Fuel::new(100_000));
        assert!(matches!(run.stop, PrefixStop::Branch(_)), "{:?}", run.stop);
        // The native call is inexact; the helper's store is in place; "late" is past the
        // branch and not recorded.
        assert_eq!(run.inexact.len(), 1);
        let v = s.lookup_field_desc("Lt/Tab;->V:I").unwrap();
        let key = s.lookup_field_desc("Lt/Tab;->KEY:[B").unwrap();
        let str_f = s
            .lookup_field_desc("Lt/Tab;->S:Ljava/lang/String;")
            .unwrap();
        assert_eq!(
            ev.simulated_static(v),
            Some(&dexrs_deobf::EvalValue::I32(5))
        );
        let keyv = ev.simulated_static(key).unwrap().clone();
        assert_eq!(
            ev.export(&keyv, "[B"),
            Some(WireValue::Array(WireArray::Byte(vec![1, 2, 3])))
        );
        let sv = ev.simulated_static(str_f).unwrap().clone();
        assert_eq!(
            ev.export(&sv, "Ljava/lang/String;"),
            Some(WireValue::string("early"))
        );
        assert_eq!(ev.simulated_stores().len(), 3);
        // In a try whose handler completes normally, the inexact call ends the prefix
        // before it.
        let guarded = lift(
            method(p, "Lt/Tab;", "guarded", "()V"),
            &mut Fuel::unlimited(),
        )
        .unwrap();
        ev.begin_simulation(&[tab], &[]);
        let mut frame = Frame::new(&guarded);
        let run = ev.run_prefix(&guarded, &mut frame, &mut Fuel::new(100_000));
        assert!(
            matches!(run.stop, PrefixStop::CatchEdge(_)),
            "{:?}",
            run.stop
        );
    });
}

fn ws(s: &str) -> WireValue {
    WireValue::string(s)
}

/// Every instruction of `ir` that calls `name`, in order.
fn calls_of(p: &Program<'_>, ir: &MethodIr, name: &str) -> Vec<InstId> {
    let s = p.symbols();
    ir.insts
        .iter()
        .enumerate()
        .filter(|(_, i)| match i.op {
            Op::Invoke {
                target: dexrs_ir::InvokeTarget::Method(m),
                ..
            } => s.get_string(s.method(m).name) == Some(name),
            _ => false,
        })
        .map(|(k, _)| InstId(k as u32))
        .collect()
}

/// The array argument of call `at`.
fn array_arg(ir: &MethodIr, at: InstId) -> dexrs_ir::ValueId {
    let Op::Invoke { args, .. } = ir.insts[at.index()].op else {
        panic!("not a call")
    };
    *ir.operands_of(args).last().unwrap()
}

#[test]
fn virtual_dispatch_follows_jvms_overriding() {
    with_program(|p| {
        let s = p.symbols();
        let mut facts = EvalFacts::new();
        for c in ["Lt/p2/C;", "Lt/p2/B;", "Lt/p2/N;"] {
            facts.set_init_pure(s.lookup_type(c).unwrap());
        }
        let via = |o: &DeobfOptions, name: &str| {
            call_with(
                p,
                &facts,
                o,
                "Lt/p1/D;",
                name,
                "()Ljava/lang/String;",
                vec![],
            )
        };
        // C.f is public but in another package than A's package-private f: no override.
        assert_eq!(value(&via(&opts(), "viaC")), &ws("A"));
        // B.f is private, a direct method: never selected.
        assert_eq!(value(&via(&opts(), "viaB")), &ws("A"));
        // N.f overrides M.f (public), which overrides A.f from A's package.
        assert_eq!(value(&via(&opts(), "viaN")), &ws("N"));
        // Before Android 4.1 Dalvik let C.f override A.f: the release decides, refused.
        let old = DeobfOptions {
            min_sdk: 15,
            ..DeobfOptions::default()
        };
        assert_eq!(refusal(&via(&old, "viaC")), Reason::Platform);
        assert_eq!(value(&via(&old, "viaB")), &ws("A"));
        // invoke-super of G.m from Q runs P.m: selected from Q's direct superclass.
        let none = EvalFacts::new();
        let out = call(p, &none, "Lt/Q;", "make", "()Ljava/lang/String;", vec![]);
        assert_eq!(value(&out), &ws("P"));
    });
}

#[test]
fn class_values_are_reflect_types() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = call(p, &none, "Lt/Fix;", "classIsType", "()Z", vec![]);
        assert_eq!(value(&out), &WireValue::Boolean(true));
        let out = call(p, &none, "Lt/Fix;", "classIsRunnable", "()Z", vec![]);
        assert_eq!(refusal(&out), Reason::Unmodelled);
    });
}

#[test]
fn an_array_passed_twice_is_one_array() {
    with_program(|p| {
        let none = EvalFacts::new();
        let arr = WireValue::Array(WireArray::Byte(vec![0]));
        let out = call(
            p,
            &none,
            "Lt/Fix;",
            "alias",
            "([B[B)B",
            vec![CallArg::array(arr.clone(), true), CallArg::same_as(0)],
        );
        assert_eq!(value(&out), &WireValue::Byte(5));
        assert_eq!(
            out.effects.written_args.iter().copied().collect::<Vec<_>>(),
            [0]
        );
        let same = |args| call(p, &none, "Lt/Fix;", "same", "([B[B)Z", args);
        assert_eq!(
            value(&same(vec![
                CallArg::array(arr.clone(), false),
                CallArg::same_as(0)
            ])),
            &WireValue::Boolean(true)
        );
        assert_eq!(
            value(&same(vec![
                CallArg::array(arr.clone(), false),
                CallArg::array(arr.clone(), false)
            ])),
            &WireValue::Boolean(false)
        );
        // Only an earlier position can be repeated.
        assert_eq!(
            refusal(&same(vec![CallArg::same_as(1), CallArg::array(arr, false)])),
            Reason::Unmodelled
        );
    });
}

#[test]
fn shared_arrays_are_not_exported_and_provenance_is_not_cut() {
    with_program(|p| {
        let none = EvalFacts::new();
        let dag = |n: i32| {
            call(
                p,
                &none,
                "Lt/Fix;",
                "dag",
                "(I)[Ljava/lang/Object;",
                vec![CallArg::new(WireValue::Int(n))],
            )
        };
        assert!(matches!(
            dag(0).result,
            Ok(Returned::Value {
                provenance: Provenance::Fresh,
                ..
            })
        ));
        // An array reachable by two paths would no longer alias as a literal.
        assert_eq!(dag(1).result, Ok(Returned::Unrepresentable));
        // 2^40 paths: refused at the second visit, not walked.
        let big = dag(40);
        assert_eq!(big.result, Ok(Returned::Unrepresentable));
        assert!(big.fuel < 5_000, "{}", big.fuel);
        let tree = call(
            p,
            &none,
            "Lt/Fix;",
            "tree",
            "(I)[Ljava/lang/Object;",
            vec![CallArg::new(WireValue::Int(30))],
        );
        let Ok(Returned::Value { value, provenance }) = &tree.result else {
            panic!("{:?}", tree.result)
        };
        assert_eq!(*provenance, Provenance::Fresh);
        assert!(value.check().is_ok());
        // A static table 70 levels down is the program's: Foreign, at any depth.
        let s = p.symbols();
        let tab = s.lookup_type("Lt/Tab;").unwrap();
        let key = s.lookup_field_desc("Lt/Tab;->KEY:[B").unwrap();
        let mut facts = EvalFacts::new();
        facts.insert_static(key, tab, WireValue::Array(WireArray::Byte(vec![1, 2, 3])));
        facts.set_class(
            tab,
            ClassFacts {
                init_pure: true,
                ..ClassFacts::default()
            },
        );
        for n in [0, 1, 64, 65, 66, 70] {
            let out = call(
                p,
                &facts,
                "Lt/Fix;",
                "wrap",
                "(I)Ljava/lang/Object;",
                vec![CallArg::new(WireValue::Int(n))],
            );
            assert!(
                matches!(
                    out.result,
                    Ok(Returned::Value {
                        provenance: Provenance::Foreign,
                        ..
                    })
                ),
                "{n}: {:?}",
                out.result
            );
        }
    });
}

#[test]
fn arguments_results_and_appends_are_charged_linearly() {
    with_program(|p| {
        let none = EvalFacts::new();
        let big = WireValue::Array(WireArray::Byte(vec![0; 10_000]));
        let out = call(
            p,
            &none,
            "Lt/Dec;",
            "writesArg",
            "([B)I",
            vec![CallArg::array(big, true)],
        );
        assert_eq!(value(&out), &WireValue::Int(9));
        assert!(
            out.fuel >= 10_000,
            "importing the argument is charged: {}",
            out.fuel
        );
        let appends = |n: i32| {
            call(
                p,
                &none,
                "Lt/Fix;",
                "appends",
                "(I)Ljava/lang/String;",
                vec![CallArg::new(WireValue::Int(n))],
            )
        };
        assert_eq!(value(&appends(3)), &ws("aaa"));
        // Twice the appends, twice the fuel, up to the constant part: no append copies the
        // builder, and the result is charged by its length.
        let (a, b) = (appends(2000).fuel, appends(4000).fuel);
        assert!(b < 2 * a && 2 * a - b < 200, "{a} {b}");
        assert!(a > 4000, "{a}");
    });
}

#[test]
fn jdk_writes_into_argument_arrays_are_effects() {
    with_program(|p| {
        let none = EvalFacts::new();
        let arr = WireValue::Array(WireArray::Byte(vec![0; 4]));
        let out = call(
            p,
            &none,
            "Lt/Fix;",
            "copyInto",
            "([B)I",
            vec![CallArg::array(arr.clone(), true)],
        );
        assert_eq!(value(&out), &WireValue::Int(0));
        assert_eq!(
            out.effects.written_args.iter().copied().collect::<Vec<_>>(),
            [0]
        );
        assert!(!out.effects.is_pure());
        let out = call(
            p,
            &none,
            "Lt/Fix;",
            "copyInto",
            "([B)I",
            vec![CallArg::array(arr, false)],
        );
        assert_eq!(refusal(&out), Reason::Store);
    });
}

#[test]
fn hostile_jdk_inputs_refuse_or_fold_inside_the_evaluator() {
    with_program(|p| {
        let none = EvalFacts::new();
        let out = call(p, &none, "Lt/Fix;", "floorModMin", "()I", vec![]);
        assert_eq!(value(&out), &WireValue::Int(0));
        let out = call(p, &none, "Lt/Fix;", "selfDeepEquals", "()Z", vec![]);
        assert_eq!(refusal(&out), Reason::Depth);
    });
}

#[test]
fn local_arrays_follow_null_stores_writers_and_handlers() {
    with_program(|p| {
        let lift = lifter(p);
        let ir_of =
            |name: &str| lift(method(p, "Lt/Fix;", name, "()V"), &mut Fuel::unlimited()).unwrap();
        let known_at = |ir: &MethodIr, at: InstId, fuel: &mut Fuel| {
            let flow = Flow::new(ir);
            let known = constants(ir, p);
            known_array(
                &flow,
                p.symbols(),
                array_arg(ir, at),
                at,
                &known,
                1000,
                fuel,
            )
        };
        // a[0] = "x"; a[0] = null: the slot holds the typed null.
        let ir = ir_of("nullOverwrite");
        let at = call_of(p, &ir, "useS");
        let k = known_at(&ir, at, &mut Fuel::new(100_000)).expect("known");
        let want = WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items: vec![WireValue::Null("Ljava/lang/String;".into())],
        });
        assert_eq!(k.value, want);
        assert!(k.value.check().is_ok());
        // MessageDigest.digest(buf, off, len) writes buf: unknown afterwards.
        let ir = ir_of("digestOut");
        let at = call_of(p, &ir, "useB");
        assert_eq!(known_at(&ir, at, &mut Fuel::new(100_000)), None);
        // Base64.Decoder.decode(src, dst) reads src and writes dst.
        let ir = ir_of("decodeOut");
        let uses = calls_of(p, &ir, "useB");
        let src = known_at(&ir, uses[0], &mut Fuel::new(100_000)).expect("src is read only");
        assert_eq!(src.value, WireValue::Array(WireArray::Byte(vec![0; 4])));
        assert_eq!(known_at(&ir, uses[1], &mut Fuel::new(100_000)), None);
        // A store whose handler completes normally does not dominate the join.
        let ir = ir_of("tryJoin");
        let flow = Flow::new(&ir);
        let aput = ir
            .insts
            .iter()
            .position(|i| matches!(i.op, Op::ArrayPut { .. }))
            .map(|k| InstId(k as u32))
            .unwrap();
        let at = call_of(p, &ir, "useO");
        assert!(!flow.dominates(aput, at));
        assert_eq!(known_at(&ir, at, &mut Fuel::new(100_000)), None);
        // When the handler leaves the method, the store does dominate the call.
        let ir = ir_of("tryReturn");
        let flow = Flow::new(&ir);
        let aput = ir
            .insts
            .iter()
            .position(|i| matches!(i.op, Op::ArrayPut { .. }))
            .map(|k| InstId(k as u32))
            .unwrap();
        let at = call_of(p, &ir, "useO");
        assert!(flow.dominates(aput, at));
        let (ab, _) = flow.position(aput).unwrap();
        assert!(
            !ir.blocks[ab.index()].catches.is_empty(),
            "the store is in a try"
        );
        let k = known_at(&ir, at, &mut Fuel::new(100_000)).expect("known");
        assert_eq!(
            k.value,
            WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/Object;".into(),
                items: vec![ws("x")],
            })
        );
        // The analysis is charged, and gives up when the fuel does.
        let ir = ir_of("table");
        let at = call_of(p, &ir, "useI");
        let mut fuel = Fuel::new(100_000);
        let k = known_at(&ir, at, &mut fuel).expect("known");
        assert_eq!(
            k.value,
            WireValue::Array(WireArray::Int(vec![1, 1, 1, 1, 0, 0, 0, 0]))
        );
        // Linear in the method: about one unit per instruction and block per pass.
        let used = 100_000 - fuel.remaining();
        let size = (ir.insts.len() + ir.blocks.len()) as u64;
        assert!(
            used >= ir.insts.len() as u64 && used <= 3 * size + 64,
            "{used} {size}"
        );
        let mut tiny = Fuel::new(5);
        assert_eq!(known_at(&ir, at, &mut tiny), None);
        assert!(tiny.is_exhausted());
    });
}

#[test]
fn a_failed_lift_is_charged_on_every_use() {
    with_program(|p| {
        let none = EvalFacts::new();
        let o = opts();
        let helper = method(p, "Lt/Fix;", "helper", "()V");
        let base = lifter(p);
        let lift = move |m: MethodId, fuel: &mut Fuel| {
            if m == helper {
                let _ = fuel.consume(100);
                return None;
            }
            base(m, fuel)
        };
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let m = method(p, "Lt/Fix;", "callsHelper", "(I)I");
        let root = |n: i32| RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: vec![CallArg::new(WireValue::Int(n))],
        };
        let first = ev.call(&root(1), &mut Fuel::new(100_000));
        let second = ev.call(&root(2), &mut Fuel::new(100_000));
        assert_eq!(refusal(&first), Reason::Lift);
        assert_eq!(refusal(&second), Reason::Lift);
        assert_eq!(first.fuel, second.fuel);
        assert!(first.fuel >= 100);
    });
}

#[test]
fn the_memo_retains_a_bounded_number_of_elements() {
    with_program(|p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let m = method(p, "Lt/Dec;", "writesArg", "([B)I");
        let root = |n: usize| RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: vec![CallArg::array(
                WireValue::Array(WireArray::Byte(vec![0; n])),
                true,
            )],
        };
        // Past the memo's bound (and the heap's) the outcome is not retained.
        let huge = (1usize << 24) + 1;
        let out = ev.call(&root(huge), &mut Fuel::new(1 << 26));
        assert_eq!(refusal(&out), Reason::Size);
        assert!(format!("{ev:?}").contains("memo: 0"), "{ev:?}");
        let out = ev.call(&root(4), &mut Fuel::new(1 << 20));
        assert_eq!(value(&out), &WireValue::Int(9));
        assert!(format!("{ev:?}").contains("memo: 1"), "{ev:?}");
    });
}
