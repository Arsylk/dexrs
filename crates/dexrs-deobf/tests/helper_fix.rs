//! Regression tests for the evaluator's review findings of plugin run P4, on javac+d8 programs
//! (`tests/data/helper/g`) and smali (`tests/data/helper/s`):
//!
//! - reflective re-entry (`Method.invoke` of `Method.invoke`) is bounded by depth, on a small
//!   thread stack;
//! - a framework member above `min-sdk` evaluated in a frame above the root site refuses when
//!   a handler there could catch the error its absence throws (DEOBF §3.1), in interpreted
//!   bodies and in `<clinit>` prefixes;
//! - a recipe's steps are charged to fuel and bounded;
//! - `getClass()` gives only a class every release gives, against the JVM;
//! - a call naming a class the JDK object is not an instance of refuses;
//! - changing the helper forgets the memo;
//! - `begin_seeded_simulation`'s imports, charges and refusals.
//!
//! The tests that need `javac`, `java`, `d8` or the smali jar skip, saying why, without them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    missing_docs
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use dexrs_container::Artifact;
use dexrs_deobf::{
    CallArg, CallOutcome, ClassFacts, DeobfOptions, EvalCx, EvalFacts, EvalValue, Evaluator, Frame,
    Obj, Origin, PrefixStop, Reason, Returned, RootCall, WireArray, WireValue,
};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassSet, InvokeKind, MethodId, Program, Role};
use dexrs_plugin::{
    BuildStep, JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest, MemberRef,
};

/// The jadx distribution's library directory, holding `smali-3.0.10.jar`.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// The directory for this binary's build outputs (never `/tmp`, a small tmpfs).
fn work_dir() -> PathBuf {
    let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    tmp.join(format!("dexrs-deobf-helper-fix-{}", std::process::id()))
}

/// What the Java build gives: the DEX file and what `g.RunG` printed on the JVM.
struct Built {
    dex: PathBuf,
    jvm: BTreeMap<String, String>,
}

/// `tests/data/helper/g` compiled with `javac --release 17`, dexed with `d8 --min-api 21`, and
/// `g.RunG`'s output; `None` (said) without `javac`, `java` or `d8`.
fn built() -> Option<&'static Built> {
    static BUILT: OnceLock<Option<Built>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            for tool in ["javac", "java", "d8"] {
                if Command::new(tool).arg("--version").output().is_err() {
                    eprintln!("skipped: no {tool} on PATH");
                    return None;
                }
            }
            let dir = work_dir().join("g");
            let classes = dir.join("classes");
            std::fs::create_dir_all(&classes).unwrap();
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/helper/g");
            let names = ["G", "Seed", "Init", "InitE", "RunG"];
            let out = Command::new("javac")
                .args(["--release", "17", "-encoding", "UTF-8", "-d"])
                .arg(&classes)
                .args(names.iter().map(|n| src.join(format!("{n}.java"))))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "javac: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let dexdir = dir.join("dex");
            std::fs::create_dir_all(&dexdir).unwrap();
            let mut d8 = Command::new("d8");
            d8.args(["--min-api", "21", "--output"]).arg(&dexdir);
            let android = Path::new("/opt/android-sdk/platforms/android-37.0/android.jar");
            if android.is_file() {
                d8.arg("--lib").arg(android);
            }
            for n in &names[..4] {
                d8.arg(classes.join("g").join(format!("{n}.class")));
            }
            let out = d8.output().unwrap();
            assert!(
                out.status.success(),
                "d8: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let run = Command::new("java")
                .args(["-Duser.language=en", "-Duser.country=US", "-cp"])
                .arg(&classes)
                .arg("g.RunG")
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "g.RunG: {}",
                String::from_utf8_lossy(&run.stderr)
            );
            let mut jvm = BTreeMap::new();
            for line in String::from_utf8(run.stdout).unwrap().lines() {
                let (k, v) = line.split_once('=').unwrap();
                jvm.insert(k.to_owned(), v.to_owned());
            }
            Some(Built {
                dex: dexdir.join("classes.dex"),
                jvm,
            })
        })
        .as_ref()
}

/// `tests/data/helper/s` assembled with the jadx distribution's smali; `None` (said) without
/// it or `java`.
fn smali_dex() -> Option<&'static Path> {
    static DEX: OnceLock<Option<PathBuf>> = OnceLock::new();
    DEX.get_or_init(|| {
        let lib =
            std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
        if !lib.join("smali-3.0.10.jar").is_file() {
            eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
            return None;
        }
        let dir = work_dir().join("s");
        std::fs::create_dir_all(&dir).ok()?;
        let out = dir.join("classes.dex");
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/helper/s");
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

/// Runs `f` over the program of `dex` joined to the framework.
fn with_program<R>(dex: &Path, f: impl FnOnce(&Program<'_>) -> R) -> R {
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
    f(&program)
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

/// The facts: every class of the programs is init-pure.
fn facts(p: &Program<'_>, classes: &[&str]) -> EvalFacts {
    let s = p.symbols();
    let mut facts = EvalFacts::new();
    for c in classes {
        let ty = s.lookup_type(c).unwrap();
        facts.set_class(
            ty,
            ClassFacts {
                init_pure: true,
                ..ClassFacts::default()
            },
        );
    }
    facts
}

fn root(m: MethodId, args: Vec<CallArg>) -> RootCall {
    RootCall {
        site: m,
        kind: InvokeKind::Static,
        method: m,
        args,
    }
}

/// Evaluates `class.name desc` over `args` at `min_sdk` in a new evaluator with helper `jdk`.
#[allow(clippy::too_many_arguments)]
fn eval(
    p: &Program<'_>,
    facts: &EvalFacts,
    min_sdk: u32,
    jdk: Option<&dyn JdkOracle>,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<CallArg>,
) -> CallOutcome {
    let opts = opts(min_sdk);
    let lift = lifter(p);
    let cx = EvalCx {
        program: p,
        facts,
        opts: &opts,
        lift: &lift,
    };
    let mut ev = Evaluator::new(cx).with_jdk(jdk);
    let m = method(p, class, name, desc);
    ev.call(&root(m, args), &mut Fuel::new(200_000_000))
}

fn folded(out: &CallOutcome) -> &WireValue {
    match &out.result {
        Ok(Returned::Value { value, .. }) => value,
        other => panic!("not folded: {other:?}"),
    }
}

fn refused(out: &CallOutcome) -> Reason {
    match &out.result {
        Err(r) => r.reason,
        other => panic!("not refused: {other:?}"),
    }
}

fn s(t: &str) -> CallArg {
    CallArg::new(WireValue::string(t))
}

/// A fake helper modelling the few `BigInteger` and `MessageDigest` members the fixtures call,
/// recording every member it is asked for and the recipe steps it receives.
struct Fake {
    identity: JdkIdentity,
    calls: AtomicUsize,
    steps: AtomicUsize,
    max_steps: AtomicUsize,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn new() -> Self {
        Self {
            identity: JdkIdentity {
                vendor: "fake".into(),
                version: "0".into(),
            },
            calls: AtomicUsize::new(0),
            steps: AtomicUsize::new(0),
            max_steps: AtomicUsize::new(0),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn steps(&self) -> usize {
        self.steps.load(Ordering::SeqCst)
    }

    fn asked(&self, name: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|n| n == name)
    }
}

/// The `long` a `BigInteger` recipe of the fake was built from.
fn big_of(v: Option<&WireValue>) -> Option<i64> {
    match v? {
        WireValue::Object { build, .. } => match build.first()?.args.first()? {
            WireValue::Long(x) => Some(*x),
            _ => None,
        },
        _ => None,
    }
}

fn big(x: i64) -> WireValue {
    WireValue::Object {
        ty: "Ljava/math/BigInteger;".into(),
        build: vec![BuildStep {
            member: MemberRef::new(
                "Ljava/math/BigInteger;",
                "valueOf",
                "(J)Ljava/math/BigInteger;",
            ),
            args: vec![WireValue::Long(x)],
        }],
    }
}

impl JdkOracle for Fake {
    fn identity(&self) -> &JdkIdentity {
        &self.identity
    }

    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let steps = req.recipe_steps();
        self.steps.fetch_add(steps, Ordering::SeqCst);
        self.max_steps.fetch_max(steps, Ordering::SeqCst);
        self.asked.lock().unwrap().push(req.member.name.to_string());
        let refused = || JdkReply::Refused {
            reason: "fake".into(),
        };
        Ok(match (&*req.member.class, &*req.member.name) {
            ("Ljava/math/BigInteger;", "valueOf") => match req.args.first() {
                Some(WireValue::Long(x)) => JdkReply::Value(big(*x)),
                _ => refused(),
            },
            ("Ljava/math/BigInteger;", "sqrt") => match big_of(req.receiver.as_ref()) {
                Some(x) if x >= 0 => JdkReply::Value(big((x as f64).sqrt() as i64)),
                _ => refused(),
            },
            ("Ljava/math/BigInteger;", "toString") => match big_of(req.receiver.as_ref()) {
                Some(x) => JdkReply::Value(WireValue::string(&x.to_string())),
                None => refused(),
            },
            ("Ljava/math/BigInteger;", "toByteArray") => match big_of(req.receiver.as_ref()) {
                Some(x) => JdkReply::Value(WireValue::Array(WireArray::Byte(vec![x as i8]))),
                None => refused(),
            },
            ("Ljava/security/MessageDigest;", "getInstance") => {
                JdkReply::Value(WireValue::Object {
                    ty: "Ljava/security/MessageDigest;".into(),
                    build: vec![BuildStep {
                        member: req.member.clone(),
                        args: req.args.clone(),
                    }],
                })
            }
            ("Ljava/security/MessageDigest;", "update") => JdkReply::Void,
            ("Ljava/security/MessageDigest;", "digest") => {
                JdkReply::Value(WireValue::Array(WireArray::Byte(vec![7; 16])))
            }
            _ => refused(),
        })
    }
}

/// Runs `f` on a thread with a stack of `size` bytes, as the export's rayon workers run the
/// stage on stacks smaller than the main thread's.
fn on_stack<R: Send>(size: usize, f: impl FnOnce() -> R + Send) -> R {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(size)
            .spawn_scoped(scope, f)
            .unwrap()
            .join()
            .unwrap()
    })
}

/// Finding (critical): `Method.invoke` of `Method.invoke` over a self-referential argument
/// array re-entered the evaluator without bound (a native stack overflow at any `min-sdk`
/// where §3.6 P11 holds). It now refuses for depth, on a 512 KiB stack in a debug build.
#[test]
fn self_invoking_reflection_is_bounded_on_a_small_stack() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p, &["Lg/G;"]);
        for min_sdk in [9, 21] {
            let out = on_stack(512 * 1024, || {
                eval(
                    p,
                    &facts,
                    min_sdk,
                    None,
                    "Lg/G;",
                    "selfInvoke",
                    "()Ljava/lang/String;",
                    vec![],
                )
            });
            // Below P11's level its fallback refuses before the recursion.
            let p11_here = dexrs_deobf::platform::ROWS
                .iter()
                .any(|r| r.id == "P11" && r.confirmed && u32::from(r.from_api) <= min_sdk);
            let want = if p11_here {
                Reason::Depth
            } else {
                Reason::Platform
            };
            assert_eq!(refused(&out), want, "min-sdk {min_sdk}");
        }
    });
}

/// Finding (major): on a release older than `java.util.Base64` (API 26) or `BigInteger.sqrt`
/// (API 33) the callee's handler catches the linkage error and returns something else; the
/// evaluator must not fold the newer release's value there (DEOBF §3.1).
#[test]
fn members_above_min_sdk_under_a_callee_handler_refuse() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p, &["Lg/G;"]);
        let desc = "(Ljava/lang/String;)Ljava/lang/String;";
        let arg = || vec![s("aGVsbG8=")];
        // A handler for Throwable, for NoClassDefFoundError itself, or in the caller frame.
        for name in ["b64Throwable", "b64Linkage", "b64Outer"] {
            let out = eval(p, &facts, 21, None, "Lg/G;", name, desc, arg());
            assert_eq!(refused(&out), Reason::Platform, "{name}");
            // From API 26 on there is nothing to catch: folds.
            let out = eval(p, &facts, 26, None, "Lg/G;", name, desc, arg());
            assert_eq!(folded(&out), &WireValue::string("hello"), "{name}");
        }
        // A handler for Exception catches no LinkageError: folds, the API recorded.
        let out = eval(p, &facts, 21, None, "Lg/G;", "b64Exception", desc, arg());
        assert_eq!(folded(&out), &WireValue::string("hello"));
        assert_eq!(&b.jvm["b64Exception"], "hello");
        assert!(out.effects.max_api >= 26);
        // The helper's rows have API levels too: BigInteger.sqrt is 33.
        let fake = Fake::new();
        let out = eval(
            p,
            &facts,
            21,
            Some(&fake),
            "Lg/G;",
            "sqrt",
            "(J)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Long(17))],
        );
        assert_eq!(refused(&out), Reason::Platform);
        assert!(!fake.asked("sqrt"), "the helper was asked for sqrt");
        let out = eval(
            p,
            &facts,
            21,
            Some(&fake),
            "Lg/G;",
            "sqrtException",
            "(J)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Long(17))],
        );
        assert_eq!(folded(&out), &WireValue::string("4"));
        assert_eq!(&b.jvm["sqrtException"], "4");
        let out = eval(
            p,
            &facts,
            33,
            Some(&fake),
            "Lg/G;",
            "sqrt",
            "(J)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Long(17))],
        );
        assert_eq!(folded(&out), &WireValue::string("4"));
    });
}

/// The same rule in a `<clinit>` prefix (§4.5): the `Base64` call under a handler for
/// Throwable ends the prefix before it, so the facts never record the newer release's value;
/// under a handler for Exception it is evaluated exactly.
#[test]
fn a_prefix_under_a_catching_handler_stops_before_a_newer_member() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts(21);
        let s = p.symbols();
        for (class, stops) in [("Lg/Init;", true), ("Lg/InitE;", false)] {
            let ty = s.lookup_type(class).unwrap();
            let k = s
                .lookup_field_desc(&format!("{class}->K:Ljava/lang/String;"))
                .unwrap();
            let clinit = method(p, class, "<clinit>", "()V");
            let ir = lift(clinit, &mut Fuel::unlimited()).unwrap();
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &none,
                opts: &o,
                lift: &lift,
            });
            ev.begin_simulation(&[ty], &[]);
            let mut frame = Frame::new(&ir);
            let run = ev.run_prefix(&ir, &mut frame, &mut Fuel::new(1_000_000));
            if stops {
                assert!(
                    matches!(run.stop, PrefixStop::CatchEdge(_)),
                    "{class}: {:?}",
                    run.stop
                );
                assert!(ev.simulated_static(k).is_none(), "{class}");
            } else {
                let v = ev.simulated_static(k).expect("K stored").clone();
                assert_eq!(
                    ev.export(&v, "Ljava/lang/String;"),
                    Some(WireValue::string("hello")),
                    "{class}"
                );
            }
            // At min-sdk 26 the guarded initialiser runs through as well.
            let o26 = opts(26);
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &none,
                opts: &o26,
                lift: &lift,
            });
            ev.begin_simulation(&[ty], &[]);
            let mut frame = Frame::new(&ir);
            let _ = ev.run_prefix(&ir, &mut frame, &mut Fuel::new(1_000_000));
            let v = ev.simulated_static(k).expect("K stored").clone();
            assert_eq!(
                ev.export(&v, "Ljava/lang/String;"),
                Some(WireValue::string("hello")),
                "{class} at 26"
            );
        }
    });
}

/// Finding (major): a recipe step with scalar arguments cost no fuel, yet every later call
/// re-sends the whole recipe; the work was quadratic in the steps while fuel stayed linear.
/// Fuel now covers every step sent, and a recipe never grows past the helper's step bound.
#[test]
fn recipe_steps_are_charged_and_bounded() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p, &["Lg/G;"]);
        let mut runs = Vec::new();
        for n in [64, 256] {
            let fake = Fake::new();
            let out = eval(
                p,
                &facts,
                21,
                Some(&fake),
                "Lg/G;",
                "md",
                "(I)I",
                vec![CallArg::new(WireValue::Int(n))],
            );
            assert_eq!(folded(&out), &WireValue::Int(7), "md({n})");
            let n = usize::try_from(n).unwrap();
            // The getInstance step, then one update step more on every request.
            assert_eq!(fake.steps(), (1..=n + 1).sum::<usize>(), "md({n})");
            assert!(
                out.fuel >= fake.steps() as u64,
                "md({n}): {} fuel for {} steps sent",
                out.fuel,
                fake.steps()
            );
            runs.push((out.fuel, fake.steps() as u64));
        }
        // The steps sent grow quadratically in n, and the fuel at least as fast: each step
        // sent costs at least one unit more.
        let (f0, s0) = runs[0];
        let (f1, s1) = runs[1];
        assert!(s1 > 15 * s0, "{runs:?}");
        assert!(f1 - f0 >= s1 - s0, "{runs:?}");
        // Past the bound the evaluator refuses itself; no request past it is sent.
        let fake = Fake::new();
        let out = eval(
            p,
            &facts,
            21,
            Some(&fake),
            "Lg/G;",
            "md",
            "(I)I",
            vec![CallArg::new(WireValue::Int(5000))],
        );
        assert_eq!(refused(&out), Reason::Size);
        assert!(fake.max_steps.load(Ordering::SeqCst) <= JdkRequest::MAX_RECIPE_STEPS);
    });
}

/// Finding (major): `getClass()` of a `MessageDigest`, `Charset`, `ByteBuffer` or `CharBuffer`
/// gave the abstract class, never the run-time class on any release. Each modelled kind
/// against the JVM: an exact class folds to the JVM's name, the four refuse.
#[test]
fn get_class_gives_only_a_class_every_release_gives() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p, &["Lg/G;"]);
        let str_desc = "()Ljava/lang/String;";
        let refused_cases = [
            ("digestClass", str_desc),
            ("charsetClass", str_desc),
            ("byteBufferClass", str_desc),
            ("charBufferClass", str_desc),
            ("digestIsItsClass", "()Z"),
        ];
        for (name, desc) in refused_cases {
            let out = eval(p, &facts, 21, None, "Lg/G;", name, desc, vec![]);
            assert_eq!(refused(&out), Reason::Unmodelled, "{name}");
        }
        // The JVM's own answers for the four are implementation classes.
        assert_ne!(&b.jvm["digestClass"], "java.security.MessageDigest");
        assert_ne!(&b.jvm["charsetClass"], "java.nio.charset.Charset");
        assert_ne!(&b.jvm["byteBufferClass"], "java.nio.ByteBuffer");
        assert_ne!(&b.jvm["charBufferClass"], "java.nio.CharBuffer");
        assert_eq!(&b.jvm["digestIsItsClass"], "false");
        let folded_cases: [(&str, &str, Vec<CallArg>); 8] = [
            (
                "stringClass",
                "(Ljava/lang/String;)Ljava/lang/String;",
                vec![s("x")],
            ),
            ("builderClass", str_desc, vec![]),
            (
                "boxClass",
                "(I)Ljava/lang/String;",
                vec![CallArg::new(WireValue::Int(5))],
            ),
            ("randomClass", str_desc, vec![]),
            ("localeClass", str_desc, vec![]),
            ("decoderClass", str_desc, vec![]),
            ("arrayClass", str_desc, vec![]),
            ("methodClass", str_desc, vec![]),
        ];
        for (name, desc, args) in folded_cases {
            let out = eval(p, &facts, 21, None, "Lg/G;", name, desc, args);
            assert_eq!(
                folded(&out),
                &WireValue::string(&b.jvm[name]),
                "{name}: the evaluator and the JVM differ"
            );
        }
    });
}

/// Finding (minor): a call naming a program interface on a modelled JDK object evaluated
/// through a JDK supertype's row (or the helper), where ART throws
/// `IncompatibleClassChangeError`.
#[test]
fn a_program_interface_on_a_jdk_object_throws() {
    let Some(dex) = smali_dex() else { return };
    with_program(dex, |p| {
        let facts = EvalFacts::new();
        let out = eval(p, &facts, 21, None, "Ls/S;", "len", "()I", vec![]);
        assert_eq!(refused(&out), Reason::Throws);
        let out = eval(p, &facts, 21, None, "Ls/S;", "seqLen", "()I", vec![]);
        assert_eq!(folded(&out), &WireValue::Int(3));
        let fake = Fake::new();
        let out = eval(p, &facts, 21, Some(&fake), "Ls/S;", "big", "()I", vec![]);
        assert_eq!(refused(&out), Reason::Throws);
        assert!(!fake.asked("toByteArray"), "the helper was asked");
        let out = eval(p, &facts, 21, Some(&fake), "Ls/S;", "bigOwn", "()I", vec![]);
        assert_eq!(folded(&out), &WireValue::Int(1));
        assert!(fake.asked("toByteArray"));
    });
}

/// Finding (minor): `set_jdk` kept outcomes memoised under the previous helper.
#[test]
fn changing_the_helper_forgets_the_memo() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p, &["Lg/G;"]);
        let opts = opts(21);
        let lift = lifter(p);
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let fake = Fake::new();
        let other = Fake::new();
        let mut ev = Evaluator::new(cx);
        let m = method(p, "Lg/G;", "big", "(J)Ljava/lang/String;");
        let call = root(m, vec![CallArg::new(WireValue::Long(17))]);
        let mut fuel = Fuel::new(10_000_000);
        assert_eq!(refused(&ev.call(&call, &mut fuel)), Reason::HelperAbsent);
        ev.set_jdk(Some(&fake));
        assert!(ev.jdk().is_some());
        assert_eq!(folded(&ev.call(&call, &mut fuel)), &WireValue::string("17"));
        let asked = fake.calls();
        assert!(asked > 0);
        // The same helper again: the memo answers.
        ev.set_jdk(Some(&fake));
        assert_eq!(folded(&ev.call(&call, &mut fuel)), &WireValue::string("17"));
        assert_eq!(fake.calls(), asked);
        // Another helper asks it; no helper refuses as documented.
        ev.set_jdk(Some(&other));
        assert_eq!(folded(&ev.call(&call, &mut fuel)), &WireValue::string("17"));
        assert!(other.calls() > 0);
        ev.set_jdk(None);
        assert_eq!(refused(&ev.call(&call, &mut fuel)), Reason::HelperAbsent);
        assert_eq!(fake.calls(), asked);
    });
}

/// Finding (minor): `begin_seeded_simulation`, the seam the reflect unit's `<clinit>`
/// simulation builds on: what each seed becomes, the fuel, the replace order, the read-only
/// tables and every refusal.
#[test]
fn seeded_simulations_import_charge_and_refuse() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let none = EvalFacts::new();
        let lift = lifter(p);
        let o = opts(21);
        let s = p.symbols();
        let seed = s.lookup_type("Lg/Seed;").unwrap();
        let t = s.lookup_field_desc("Lg/Seed;->T:[B").unwrap();
        let st = s
            .lookup_field_desc("Lg/Seed;->S:Ljava/lang/String;")
            .unwrap();
        let obj = s
            .lookup_field_desc("Lg/Seed;->O:Ljava/lang/Object;")
            .unwrap();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &none,
            opts: &o,
            lift: &lift,
        });
        let table = WireValue::Array(WireArray::Byte(vec![5, 6, 7]));
        let seeds = vec![
            (t, table.clone()),
            (st, WireValue::string("a")),
            (st, WireValue::string("bcd")),
            (
                obj,
                WireValue::Unknown {
                    ty: "Ljava/lang/Object;".into(),
                    receiver: false,
                },
            ),
        ];
        let mut fuel = Fuel::new(1_000);
        ev.begin_seeded_simulation(&[seed], &seeds, &mut fuel)
            .unwrap();
        // One unit per element and code unit: 3 + 1 + 3.
        assert_eq!(fuel.remaining(), 1_000 - 7);
        // The later seed of S replaced the earlier one.
        let sv = ev.simulated_static(st).unwrap().clone();
        assert_eq!(
            ev.export(&sv, "Ljava/lang/String;"),
            Some(WireValue::string("bcd"))
        );
        // The table is read-only, of its field.
        let tv = ev.simulated_static(t).unwrap().clone();
        let EvalValue::Ref(id) = tv else {
            panic!("{tv:?}")
        };
        match ev.heap().get(id) {
            Some(Obj::Array(a)) => assert_eq!(a.origin, Origin::Static(t)),
            other => panic!("{other:?}"),
        }
        // An unknown is an opaque value of its type.
        let ov = ev.simulated_static(obj).unwrap().clone();
        assert_eq!(ev.opaque_type(&ov), Some("Ljava/lang/Object;"));
        // The seeds are read; a store into the table refuses.
        let read = method(p, "Lg/Seed;", "read", "()I");
        let mut f = Fuel::new(1_000_000);
        assert_eq!(
            ev.invoke(read, InvokeKind::Static, read, &[], &mut f),
            Ok(Some(EvalValue::I32(8)))
        );
        let poke = method(p, "Lg/Seed;", "poke", "()V");
        let err = ev
            .invoke(poke, InvokeKind::Static, poke, &[], &mut f)
            .unwrap_err();
        assert_eq!(err.reason, Reason::Store);

        // Out of fuel: refused, the seeds before the refused one in place.
        let mut fuel = Fuel::new(3);
        let err = ev
            .begin_seeded_simulation(&[seed], &seeds, &mut fuel)
            .unwrap_err();
        assert_eq!(err.reason, Reason::Budget);
        assert!(ev.simulated_static(t).is_some());
        assert!(ev.simulated_static(st).is_none());
        // Past the heap's bound.
        let huge = WireValue::Array(WireArray::Byte(vec![0; dexrs_deobf::HEAP_LIMIT + 1]));
        let err = ev
            .begin_seeded_simulation(&[seed], &[(t, huge)], &mut Fuel::unlimited())
            .unwrap_err();
        assert_eq!(err.reason, Reason::Size);
        // An object without recipe steps that is no box is unrepresentable; one with a step
        // is a JDK object of the helper, by its recipe.
        let bare = WireValue::Object {
            ty: "Ljava/lang/Object;".into(),
            build: Vec::new(),
        };
        let err = ev
            .begin_seeded_simulation(&[seed], &[(obj, bare)], &mut Fuel::new(100))
            .unwrap_err();
        assert_eq!(err.reason, Reason::Unrepresentable);
        let recipe = big(3);
        ev.begin_seeded_simulation(&[seed], &[(obj, recipe)], &mut Fuel::new(100))
            .unwrap();
        let rv = ev.simulated_static(obj).unwrap().clone();
        let EvalValue::Ref(id) = rv else {
            panic!("{rv:?}")
        };
        assert!(matches!(ev.heap().get(id), Some(Obj::Recipe { .. })));
        // An unknown inside an array is unrepresentable.
        let nested = WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/Object;".into(),
            items: vec![WireValue::Unknown {
                ty: "Ljava/lang/Object;".into(),
                receiver: false,
            }],
        });
        let err = ev
            .begin_seeded_simulation(&[seed], &[(obj, nested)], &mut Fuel::new(100))
            .unwrap_err();
        assert_eq!(err.reason, Reason::Unrepresentable);
    });
}

#[test]
fn work_dir_is_not_tmp() {
    if let Some(t) = std::env::var_os("TMPDIR") {
        assert!(work_dir().starts_with(t));
    }
}
