//! The evaluator's JVM-helper calls (`docs/DEOBF.md` §3.4) on javac+d8 programs
//! (`tests/data/helper/h`): com.mistral.jon's AES decryptor shape, `AliCrackme_1`'s `BigInteger`
//! decoding, `BigDecimal`, `Mac`, a non-SHA-2 digest, regex, Unicode-table and `StrictMath`
//! members, differentially against the JDK (the originals run on the JVM by `h.Run`) and
//! through the real helper and the `dexrs` binary's client; with the helper absent; with a
//! fake helper that fails mid-run. The tests that need a JDK skip, saying why, without one.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::too_many_lines,
    missing_docs
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use dexrs_container::Artifact;
use dexrs_deobf::{
    CallArg, CallOutcome, ClassFacts, DeobfOptions, EvalCx, EvalFacts, Evaluator, Reason, Returned,
    RootCall, WireArray, WireValue,
};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassSet, InvokeKind, MethodId, Program, Role};
use dexrs_plugin::{JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest};

/// What the build gives: the DEX file and what the originals did on the JVM.
struct Built {
    dex: PathBuf,
    /// `name` to `=value` or `!exception`, and `name.in` to an input's hex.
    jvm: BTreeMap<String, String>,
}

/// The directory for this binary's build outputs (never `/tmp`, a small tmpfs).
fn work_dir() -> PathBuf {
    let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    tmp.join(format!("dexrs-deobf-helper-{}", std::process::id()))
}

/// The programs compiled with `javac --release 17` and dexed with `d8 --min-api 21`, and the
/// harness's output on the JVM; `None` (said) without `javac`, `java` or `d8`.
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
            let dir = work_dir();
            let classes = dir.join("classes");
            std::fs::create_dir_all(&classes).unwrap();
            let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/helper/h");
            let sources: Vec<PathBuf> = ["Mistral.java", "Ali.java", "Run.java"]
                .iter()
                .map(|f| src.join(f))
                .collect();
            let out = Command::new("javac")
                .args(["--release", "17", "-encoding", "UTF-8", "-d"])
                .arg(&classes)
                .args(&sources)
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
            for c in ["Mistral.class", "Ali.class"] {
                d8.arg(classes.join("h").join(c));
            }
            let out = d8.output().unwrap();
            assert!(
                out.status.success(),
                "d8: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let run = Command::new("java")
                .args([
                    "-Dfile.encoding=UTF-8",
                    "-Duser.language=en",
                    "-Duser.country=US",
                ])
                .arg("-cp")
                .arg(&classes)
                .arg("h.Run")
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "h.Run: {}",
                String::from_utf8_lossy(&run.stderr)
            );
            let mut jvm = BTreeMap::new();
            for line in String::from_utf8(run.stdout).unwrap().lines() {
                let at = line.find(['=', '!']).unwrap();
                jvm.insert(line[..at].to_owned(), line[at..].to_owned());
            }
            Some(Built {
                dex: dexdir.join("classes.dex"),
                jvm,
            })
        })
        .as_ref()
}

/// The real helper behind the `dexrs` binary's client, API range 21 to 37; `None` (said)
/// without a JDK 17 or newer.
fn real_helper() -> Option<&'static dyn JdkOracle> {
    static HELPER: OnceLock<Option<Box<dyn JdkOracle>>> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            let tool = dexrs_testkit::jdkhelper_or_skip("tests/helper.rs")?;
            match tool.client(21, 37) {
                Ok(c) => Some(Box::new(c) as Box<dyn JdkOracle>),
                Err(e) => panic!("the helper does not start: {e}"),
            }
        })
        .as_deref()
}

/// The embedded framework class set.
fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

/// Runs `f` over the program of the built DEX file joined to the framework.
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

fn opts() -> DeobfOptions {
    DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    }
}

/// The facts of the programs: `Mistral.a`'s key table after `<clinit>`, read outside its
/// initialisation (the facts unit's scan proves it with `trust-statics`; given here).
fn facts(p: &Program<'_>) -> EvalFacts {
    let s = p.symbols();
    let mut facts = EvalFacts::new();
    let mistral = s.lookup_type("Lh/Mistral;").unwrap();
    let table = s.lookup_field_desc("Lh/Mistral;->a:[J").unwrap();
    facts.insert_static(
        table,
        mistral,
        WireValue::Array(WireArray::Long(vec![0x30c8_944e, 0x4a03_8b51, 0x312a_7e7d])),
    );
    facts.set_class(
        mistral,
        ClassFacts {
            clinit: Some(method(p, "Lh/Mistral;", "<clinit>", "()V")),
            ..ClassFacts::default()
        },
    );
    facts
}

fn hex(s: &str) -> Vec<i8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap() as i8)
        .collect()
}

fn bytes(v: &[i8]) -> CallArg {
    CallArg::new(WireValue::Array(WireArray::Byte(v.to_vec())))
}

/// A helper that counts its requests and passes them on, failing from request `fail_at` on
/// (1-based; 0 never) with an infrastructure failure, as the client does after its retries.
struct Counting<'a> {
    inner: Option<&'a dyn JdkOracle>,
    fail_at: usize,
    calls: AtomicUsize,
    identity: JdkIdentity,
}

impl<'a> Counting<'a> {
    fn new(inner: Option<&'a dyn JdkOracle>, fail_at: usize) -> Self {
        Self {
            inner,
            fail_at,
            calls: AtomicUsize::new(0),
            identity: JdkIdentity {
                vendor: "fake".into(),
                version: "0".into(),
            },
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl JdkOracle for Counting<'_> {
    fn identity(&self) -> &JdkIdentity {
        self.inner.map_or(&self.identity, |i| i.identity())
    }

    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if self.fail_at != 0 && n >= self.fail_at {
            return Err(JdkFailure::new("fake helper: the child exited"));
        }
        match self.inner {
            Some(i) => i.call(req),
            None => Ok(JdkReply::Refused {
                reason: "fake helper: no answer".into(),
            }),
        }
    }
}

/// Evaluates `Lh/<class>;.name desc` over `args` in a new evaluator with helper `jdk`.
fn eval(
    p: &Program<'_>,
    facts: &EvalFacts,
    jdk: Option<&dyn JdkOracle>,
    class: &str,
    name: &str,
    desc: &str,
    args: Vec<CallArg>,
) -> CallOutcome {
    let opts = opts();
    let lift = lifter(p);
    let cx = EvalCx {
        program: p,
        facts,
        opts: &opts,
        lift: &lift,
    };
    let mut ev = Evaluator::new(cx).with_jdk(jdk);
    let m = method(p, class, name, desc);
    let mut fuel = Fuel::new(200_000_000);
    ev.call(
        &RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args,
        },
        &mut fuel,
    )
}

/// The `h.Run` form of a folded value.
fn shown(w: &WireValue) -> String {
    match w {
        WireValue::String(units) => {
            let mut s = String::from("s:");
            for &u in units {
                if !(0x20..=0x7e).contains(&u) || u == u16::from(b'\\') {
                    let _ = write!(s, "\\u{u:04x}");
                } else {
                    s.push(char::from(u as u8));
                }
            }
            s
        }
        WireValue::Int(v) => format!("i:{v}"),
        WireValue::Boolean(v) => format!("z:{v}"),
        WireValue::Double(bits) => format!("d:{}", *bits as i64),
        other => format!("o:{other:?}"),
    }
}

/// What a case expects of the evaluation, besides agreeing with the JVM.
#[derive(Clone, Copy, Debug)]
enum Want {
    /// Folds to what the JVM printed.
    Folds,
    /// Refused for this reason (the JVM's own result is not compared).
    Refused(Reason),
}

/// One case: the JVM's name, the method, its arguments.
struct Case {
    name: &'static str,
    class: &'static str,
    method: &'static str,
    desc: &'static str,
    args: Vec<CallArg>,
    want: Want,
}

fn cases(b: &Built) -> Vec<Case> {
    let input = |n: &str| hex(&b.jvm[&format!("{n}.in")][1..]);
    let key = input("key");
    let blob = input("mistral");
    let body = blob[..blob.len() - 16].to_vec();
    let mut wrong = key.clone();
    wrong[0] ^= 1;
    let name = input("name");
    let s = |t: &str| CallArg::new(WireValue::string(t));
    let i = |v: i32| CallArg::new(WireValue::Int(v));
    let j = |v: i64| CallArg::new(WireValue::Long(v));
    // §8.1 (1) rests on §3.6 P11: on its fallback, a reflective call refuses unless
    // setAccessible(true) ran, and setAccessible refuses.
    let p11 = dexrs_deobf::platform::ROWS
        .iter()
        .any(|r| r.id == "P11" && r.confirmed && r.from_api <= 21);
    vec![
        Case {
            name: "mistral",
            class: "Lh/Mistral;",
            method: "a",
            desc: "([B)Ljava/lang/String;",
            args: vec![bytes(&blob)],
            want: Want::Folds,
        },
        Case {
            name: "badKey",
            class: "Lh/Ali;",
            method: "badKey",
            desc: "([B[B)Ljava/lang/String;",
            args: vec![bytes(&wrong), bytes(&body)],
            want: Want::Refused(Reason::Throws),
        },
        // An algorithm-only name: `AES` alone is `AES/ECB/PKCS5Padding` from API 14 (§3.6 P10).
        Case {
            name: "algorithmOnly",
            class: "Lh/Ali;",
            method: "algorithmOnly",
            desc: "([B[B)I",
            args: vec![bytes(&key), bytes(&body)],
            want: Want::Folds,
        },
        Case {
            name: "cbc",
            class: "Lh/Ali;",
            method: "cbc",
            desc: "([B[B[B)Ljava/lang/String;",
            args: vec![bytes(&key), bytes(&input("iv")), bytes(&input("cbc"))],
            want: Want::Folds,
        },
        Case {
            name: "name",
            class: "Lh/Ali;",
            method: "name",
            desc: "([BI)Ljava/lang/String;",
            args: vec![bytes(&name), i(77)],
            want: Want::Folds,
        },
        Case {
            name: "valueOf",
            class: "Lh/Ali;",
            method: "valueOf",
            desc: "([BII)Ljava/lang/Object;",
            args: vec![bytes(&name), i(77), i(42)],
            want: if p11 {
                Want::Folds
            } else {
                Want::Refused(Reason::Platform)
            },
        },
        Case {
            name: "decimal",
            class: "Lh/Ali;",
            method: "decimal",
            desc: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            args: vec![s("10"), s("3")],
            want: Want::Folds,
        },
        Case {
            name: "pow",
            class: "Lh/Ali;",
            method: "pow",
            desc: "(II)Ljava/lang/String;",
            args: vec![i(7), i(20)],
            want: Want::Folds,
        },
        Case {
            name: "signum",
            class: "Lh/Ali;",
            method: "signum",
            desc: "(J)I",
            args: vec![j(-5)],
            want: Want::Folds,
        },
        Case {
            name: "same",
            class: "Lh/Ali;",
            method: "same",
            desc: "(JJ)Z",
            args: vec![j(300), j(300)],
            want: Want::Folds,
        },
        Case {
            name: "concat",
            class: "Lh/Ali;",
            method: "concat",
            desc: "(J)Ljava/lang/String;",
            args: vec![j(123_456_789_012)],
            want: Want::Folds,
        },
        Case {
            name: "md5",
            class: "Lh/Ali;",
            method: "md5",
            desc: "(Ljava/lang/String;)Ljava/lang/String;",
            args: vec![s("abc")],
            want: Want::Folds,
        },
        Case {
            name: "hmac",
            class: "Lh/Ali;",
            method: "hmac",
            desc: "([BLjava/lang/String;)Ljava/lang/String;",
            args: vec![bytes(&key), s("msg")],
            want: Want::Folds,
        },
        Case {
            name: "regex",
            class: "Lh/Ali;",
            method: "regex",
            desc: "(Ljava/lang/String;)Z",
            args: vec![s("abcax")],
            want: Want::Folds,
        },
        Case {
            name: "regexNo",
            class: "Lh/Ali;",
            method: "regex",
            desc: "(Ljava/lang/String;)Z",
            args: vec![s("abd")],
            want: Want::Folds,
        },
        Case {
            name: "split",
            class: "Lh/Ali;",
            method: "split",
            desc: "(Ljava/lang/String;)Ljava/lang/String;",
            args: vec![s("xabbyabz")],
            want: Want::Folds,
        },
        Case {
            name: "upper",
            class: "Lh/Ali;",
            method: "upper",
            desc: "(Ljava/lang/String;)Ljava/lang/String;",
            args: vec![s("stra\u{df}e \u{e9}t\u{e9}")],
            want: Want::Folds,
        },
        Case {
            name: "letter",
            class: "Lh/Ali;",
            method: "letter",
            desc: "(C)Z",
            args: vec![CallArg::new(WireValue::Char(0xe9))],
            want: Want::Folds,
        },
        Case {
            name: "strict",
            class: "Lh/Ali;",
            method: "strict",
            desc: "(D)D",
            args: vec![CallArg::new(WireValue::Double(0.5f64.to_bits()))],
            want: Want::Folds,
        },
        // §3.6 P15 on its fallback: java.lang.Math's transcendentals are refused.
        Case {
            name: "mathSin",
            class: "Lh/Ali;",
            method: "mathSin",
            desc: "(D)I",
            args: vec![CallArg::new(WireValue::Double(0.5f64.to_bits()))],
            want: Want::Refused(Reason::Platform),
        },
        Case {
            name: "rust",
            class: "Lh/Ali;",
            method: "rust",
            desc: "(Ljava/lang/String;)I",
            args: vec![s("abc")],
            want: Want::Folds,
        },
    ]
}

#[test]
fn helper_backed_members_agree_with_the_jdk() {
    let (Some(b), Some(jdk)) = (built(), real_helper()) else {
        return;
    };
    with_program(&b.dex, |p| {
        let facts = facts(p);
        let mut folded = 0;
        for c in cases(b) {
            let counting = Counting::new(Some(jdk), 0);
            let out = eval(
                p,
                &facts,
                Some(&counting),
                c.class,
                c.method,
                c.desc,
                c.args.clone(),
            );
            let jvm = b.jvm.get(c.name).map(String::as_str);
            match (c.want, &out.result) {
                (Want::Folds, Ok(Returned::Value { value, .. })) => {
                    assert_eq!(
                        Some(format!("={}", shown(value)).as_str()),
                        jvm,
                        "{}: the evaluator and the JVM differ",
                        c.name
                    );
                    folded += 1;
                }
                (Want::Refused(r), Err(got)) => {
                    assert_eq!(got.reason, r, "{}: {got}", c.name);
                    // Never a fold where the original throws.
                    if jvm.is_some_and(|v| v.starts_with('!')) {
                        assert_ne!(r, Reason::Budget, "{}", c.name);
                    }
                }
                (want, got) => panic!("{}: wanted {want:?}, got {got:?} (JVM {jvm:?})", c.name),
            }
            // The same evaluation again is answered from the client's reply cache: the same
            // outcome, charged the same fuel (§1.5).
            let again = eval(
                p,
                &facts,
                Some(&counting),
                c.class,
                c.method,
                c.desc,
                c.args,
            );
            assert_eq!(again, out, "{}: a cached reply changed the outcome", c.name);
        }
        eprintln!("helper: {folded} cases folded, each equal to the JVM's result");
        assert!(folded >= 17, "{folded}");
    });
}

#[test]
fn what_rust_evaluates_never_reaches_the_helper_and_is_unchanged_without_it() {
    let (Some(b), Some(jdk)) = (built(), real_helper()) else {
        return;
    };
    with_program(&b.dex, |p| {
        let facts = facts(p);
        let mut rust_only = 0;
        for c in cases(b) {
            let counting = Counting::new(Some(jdk), 0);
            let with = eval(
                p,
                &facts,
                Some(&counting),
                c.class,
                c.method,
                c.desc,
                c.args.clone(),
            );
            let without = eval(p, &facts, None, c.class, c.method, c.desc, c.args);
            if counting.calls() == 0 {
                // Nothing reached the helper: what Rust folded folds the same way, with the
                // same effects and fuel, without it; what it refused is refused without it
                // too (a java.lang.Math transcendental for P15 with the helper, as
                // helper-absent without).
                if with.result.is_ok() {
                    assert_eq!(with, without, "{}", c.name);
                    rust_only += 1;
                } else {
                    assert!(without.result.is_err(), "{}", c.name);
                }
            } else {
                let r = without.result.as_ref().expect_err(c.name);
                assert!(
                    matches!(r.reason, Reason::HelperAbsent),
                    "{}: without the helper {r}",
                    c.name
                );
            }
        }
        assert!(rust_only >= 1, "{rust_only}");
    });
}

#[test]
fn without_a_helper_the_helper_members_refuse_helper_absent() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p);
        let blob = hex(&b.jvm["mistral.in"][1..]);
        let out = eval(
            p,
            &facts,
            None,
            "Lh/Mistral;",
            "a",
            "([B)Ljava/lang/String;",
            vec![bytes(&blob)],
        );
        assert_eq!(out.result.unwrap_err().reason, Reason::HelperAbsent);
        let name = hex(&b.jvm["name.in"][1..]);
        let out = eval(
            p,
            &facts,
            None,
            "Lh/Ali;",
            "name",
            "([BI)Ljava/lang/String;",
            vec![bytes(&name), CallArg::new(WireValue::Int(77))],
        );
        assert_eq!(out.result.unwrap_err().reason, Reason::HelperAbsent);
        // Rust's own answer is there without one.
        let out = eval(
            p,
            &facts,
            None,
            "Lh/Ali;",
            "rust",
            "(Ljava/lang/String;)I",
            vec![CallArg::new(WireValue::string("abc"))],
        );
        assert_eq!(
            out.result.unwrap(),
            Returned::Value {
                value: WireValue::Int(106),
                provenance: dexrs_deobf::Provenance::NotArray,
            }
        );
    });
}

#[test]
fn a_helper_failing_mid_run_is_kept_and_never_memoised() {
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p);
        let blob = hex(&b.jvm["mistral.in"][1..]);
        // The decryptor's first helper request (the key spec) succeeds through the real helper
        // when there is one; the second (Cipher.getInstance) meets the failure.
        let inner = real_helper();
        let fail_at = if inner.is_some() { 2 } else { 1 };
        let fake = Counting::new(inner, fail_at);
        let opts = opts();
        let lift = lifter(p);
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx).with_jdk(Some(&fake));
        assert!(ev.jdk_failure().is_none());
        let m = method(p, "Lh/Mistral;", "a", "([B)Ljava/lang/String;");
        let call = RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args: vec![bytes(&blob)],
        };
        let mut fuel = Fuel::new(50_000_000);
        let out = ev.call(&call, &mut fuel);
        assert_eq!(out.result.unwrap_err().reason, Reason::HelperFailure);
        assert_eq!(
            ev.jdk_failure().map(JdkFailure::message),
            Some("fake helper: the child exited")
        );
        let asked = fake.calls();
        assert_eq!(asked, fail_at);
        // Not memoised: the same call asks again (and fails again).
        let out = ev.call(&call, &mut fuel);
        assert_eq!(out.result.unwrap_err().reason, Reason::HelperFailure);
        assert!(fake.calls() > asked);
        // A failure is never an answer of the kinds the report counts.
        assert_eq!(Reason::HelperFailure.name(), "helper-failure");
        assert_eq!(Reason::HelperRefused.name(), "helper-refused");
    });
}

/// A fake helper failing in the middle of a stage run gives `StageOutcome::Fatal` (§3.4).
#[test]
fn a_helper_failure_in_clean_is_fatal() {
    use dexrs_plugin::{IrStage, PluginOptions, StageCx, StageOutcome};
    let Some(b) = built() else { return };
    with_program(&b.dex, |p| {
        let facts = facts(p);
        let fake = Counting::new(None, 1);
        let plugin_opts = PluginOptions::resolve(
            &[&dexrs_deobf::PLUGIN],
            &[dexrs_deobf::ID],
            &["string-decrypt.min-sdk=21"],
        )
        .unwrap();
        let lift = lifter(p);
        let cx = StageCx {
            opts: &plugin_opts,
            jdk: Some(&fake),
            pipelines: None,
            lift: &lift,
        };
        let m = method(p, "Lh/Mistral;", "use", "()Ljava/lang/String;");
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).unwrap();
        let mut fuel = Fuel::new(50_000_000);
        let out = IrStage::clean(&dexrs_deobf::PLUGIN, p, &facts, &ir, &cx, &mut fuel);
        assert!(fake.calls() >= 1, "the stage never asked the helper");
        match out {
            StageOutcome::Fatal(f) => assert_eq!(f.message(), "fake helper: the child exited"),
            other => panic!("expected Fatal, got {other:?}"),
        }
    });
}

#[test]
fn every_helper_row_is_a_member_of_the_helper_whitelist() {
    // The Rust table's helper rows against tools/jdkhelper's whitelist (§3.4): every row
    // the whitelist calls has a row whose home is the helper (with its API level, §3.1),
    // and every helper row is in the whitelist or refused there by name, apart from the
    // static fields the evaluator builds as recipes itself.
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/jdkhelper/src/jdkhelper/Whitelist.java");
    let text = std::fs::read_to_string(&src).unwrap();
    let mut whitelist = BTreeMap::new();
    for line in text.lines() {
        let t = line.trim().trim_end_matches(',').trim_end_matches(");");
        let Some(row) = t.strip_prefix('"').and_then(|r| r.strip_suffix('"')) else {
            continue;
        };
        let parts: Vec<&str> = row.split(' ').collect();
        if parts.len() == 6 && parts[0].chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            whitelist.insert(
                (
                    parts[2].to_owned(),
                    parts[3].to_owned(),
                    parts[4].to_owned(),
                ),
                (parts[1].to_owned(), parts[5].parse::<u16>().unwrap()),
            );
        }
    }
    assert!(whitelist.len() > 150, "{}", whitelist.len());
    for ((class, name, desc), (use_, since)) in &whitelist {
        if use_ == "S" {
            continue; // Protocol v2 sandbox session-only row (docs/VM.md §4)
        }
        if class == "Ljava/util/Locale;" {
            continue; // the evaluator models the Locale constants itself (§3.5)
        }
        let row = dexrs_deobf::jdk::lookup(class, name, desc)
            .unwrap_or_else(|| panic!("no row for {class}->{name}{desc} ({use_})"));
        assert_eq!(row.api, *since, "{class}->{name}{desc}");
        if row.home != dexrs_deobf::jdk::Home::Helper {
            // Rust's rows (SHA-2 digests, ASCII case, simple split) fall back to the helper.
            assert_eq!(
                row.home,
                dexrs_deobf::jdk::Home::Rust,
                "{class}->{name}{desc}"
            );
        }
    }
    let synthesized = ["ONE", "TEN", "ZERO"];
    // Rows §3.2 sends to the helper that its whitelist does not hold: the helper refuses them
    // (`helper-refused`), the same way every run. None is needed by a sample.
    let outside = [
        ("Ljava/nio/charset/Charset;", "contains"), // the charset's object is Rust's
        ("Ljava/nio/charset/Charset;", "displayName"), // locale-sensitive (§3.5)
        ("Ljava/util/Random;", "nextGaussian"),     // the generator's state is Rust's
        ("Ljavax/crypto/Cipher;", "getBlockSize"),
        ("Ljavax/crypto/Cipher;", "update"), // a partial output; doFinal folds
    ];
    for m in dexrs_deobf::jdk::MEMBERS {
        if m.home != dexrs_deobf::jdk::Home::Helper
            || synthesized.contains(&m.name)
            || outside.contains(&(m.class, m.name))
        {
            continue;
        }
        let key = (
            m.class.to_owned(),
            m.name.to_owned(),
            m.descriptor.to_owned(),
        );
        let refused = text.contains(&format!("\"{}->{}{}\"", m.class, m.name, m.descriptor));
        assert!(
            whitelist.contains_key(&key) || refused || m.class == "Ljava/lang/Math;",
            "helper row {}->{}{} is not in the whitelist (nor refused there)",
            m.class,
            m.name,
            m.descriptor
        );
    }
}

#[test]
fn work_dir_is_not_tmp() {
    // Test outputs go under TMPDIR (the unit's target directory), never a small tmpfs.
    if let Some(t) = std::env::var_os("TMPDIR") {
        assert!(work_dir().starts_with(t));
    }
}
