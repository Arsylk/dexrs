//! `docs/DEOBF.md` §8.1's evaluation checks one by one, on a javac+d8 program
//! (`tests/data/helper/r`) whose reflective calls also run on the JVM (`r.RunR`): every value
//! the evaluator folds is the JVM's, and every call the JVM answers with an exception is
//! refused. The positive cases assume §3.6 P11 and P17 (a test switch); on their fallbacks
//! the calls refuse with `platform`. Skipped, saying why, without `javac`, `java` or `d8`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassSet, InvokeKind, MethodId, Program, Role};
use dexrs_plugin::WireValue;

use super::{CallArg, EvalCx, Evaluator, Returned, RootCall};
use crate::facts::{ClassFacts, EvalFacts};
use crate::options::DeobfOptions;
use crate::refusal::Reason;

/// The DEX file of the classes `dexed` of package directory `pkg` (compiled with `names`),
/// and the JVM's answers when `runner` names a main class; `None` (said) without `javac`,
/// `java` or `d8`.
fn build(
    pkg: &str,
    names: &[&str],
    dexed: &[&str],
    runner: Option<&str>,
) -> Option<(PathBuf, BTreeMap<String, String>)> {
    for tool in ["javac", "java", "d8"] {
        if Command::new(tool).arg("--version").output().is_err() {
            #[allow(clippy::print_stderr, reason = "a skipped test says why")]
            {
                eprintln!("skipped: no {tool} on PATH");
            }
            return None;
        }
    }
    let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = tmp.join(format!("dexrs-deobf-unit-{pkg}-{}", std::process::id()));
    let classes = dir.join("classes");
    std::fs::create_dir_all(&classes).unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/helper")
        .join(pkg);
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
    for n in dexed {
        d8.arg(classes.join(pkg).join(format!("{n}.class")));
    }
    let out = d8.output().unwrap();
    assert!(
        out.status.success(),
        "d8: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut jvm = BTreeMap::new();
    if let Some(main) = runner {
        let run = Command::new("java")
            .arg("-cp")
            .arg(&classes)
            .arg(main)
            .output()
            .unwrap();
        assert!(run.status.success());
        for line in String::from_utf8(run.stdout).unwrap().lines() {
            let at = line.find(['=', '!']).unwrap();
            jvm.insert(line[..at].to_owned(), line[at..].to_owned());
        }
    }
    Some((dexdir.join("classes.dex"), jvm))
}

/// The reflection program and the JVM's answers, built once.
fn built() -> Option<&'static (PathBuf, BTreeMap<String, String>)> {
    static BUILT: OnceLock<Option<(PathBuf, BTreeMap<String, String>)>> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let names = ["Target", "Sub", "Abs", "Refl", "RunR"];
            build("r", &names, &names[..4], Some("r.RunR"))
        })
        .as_ref()
}

fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().unwrap())
}

fn with_program<R>(dex: &Path, f: impl FnOnce(&Program<'_>) -> R) -> R {
    let artifact = dexrs_container::Artifact::open(dex).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut program = Program::new();
    program.set_framework(framework()).unwrap();
    for entry in &entries {
        program
            .add_dex_with(
                &entry.to_string(),
                entry.open().unwrap(),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap();
    }
    program.finish().unwrap();
    program.build_xrefs();
    f(&program)
}

fn method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let ty = s.lookup_type(class).unwrap();
    let proto = s.lookup_proto_desc(desc).unwrap();
    s.lookup_method(ty, name, proto).unwrap()
}

/// The facts: the classes' initialisation is init-pure, `Target.S` is 11 after it.
fn facts(p: &Program<'_>) -> EvalFacts {
    let s = p.symbols();
    let mut facts = EvalFacts::new();
    for c in ["Lr/Target;", "Lr/Sub;", "Lr/Abs;", "Lr/Refl;"] {
        let ty = s.lookup_type(c).unwrap();
        facts.set_class(
            ty,
            ClassFacts {
                init_pure: true,
                ..ClassFacts::default()
            },
        );
    }
    let target = s.lookup_type("Lr/Target;").unwrap();
    let field = s.lookup_field_desc("Lr/Target;->S:I").unwrap();
    facts.insert_static(field, target, WireValue::Int(11));
    facts
}

/// Evaluates `r.Refl.name(args)` with the §3.6 rows `assume` assumed.
fn eval(
    p: &Program<'_>,
    facts: &EvalFacts,
    assume: &[&'static str],
    name: &str,
    desc: &str,
    args: Vec<CallArg>,
) -> Result<Returned, crate::refusal::Refusal> {
    let opts = DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    };
    let lift = move |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let cx = EvalCx {
        program: p,
        facts,
        opts: &opts,
        lift: &lift,
    };
    let mut ev = Evaluator::new(cx);
    // The rows not assumed take their fallbacks, whatever `platform::ROWS` records.
    for id in ["P11", "P17"] {
        if assume.contains(&id) {
            ev.assume_platform(id);
        } else {
            ev.deny_platform(id);
        }
    }
    let m = method(p, "Lr/Refl;", name, desc);
    let mut fuel = Fuel::new(10_000_000);
    ev.call(
        &RootCall {
            site: m,
            kind: InvokeKind::Static,
            method: m,
            args,
        },
        &mut fuel,
    )
    .result
}

/// The JVM's `toString` of a folded value.
fn text(w: &WireValue) -> String {
    match w {
        WireValue::Int(v) => v.to_string(),
        WireValue::Long(v) => v.to_string(),
        WireValue::String(u) => String::from_utf16_lossy(u),
        other => format!("{other:?}"),
    }
}

/// The cases: the JVM's name, the method, its descriptor, its arguments.
fn cases() -> Vec<(&'static str, &'static str, &'static str, Vec<CallArg>)> {
    let none = Vec::new;
    let flag = |b: bool| vec![CallArg::new(WireValue::Boolean(b))];
    vec![
        ("privateWithAccess", "privateWithAccess", "()I", none()),
        (
            "privateWithoutAccess",
            "privateWithoutAccess",
            "()I",
            none(),
        ),
        ("maybeAccessibleTrue", "maybeAccessible", "(Z)I", flag(true)),
        (
            "maybeAccessibleFalse",
            "maybeAccessible",
            "(Z)I",
            flag(false),
        ),
        ("accessibleThenNot", "accessibleThenNot", "()I", none()),
        ("publicStatic", "publicStatic", "()I", none()),
        (
            "protectedSamePackage",
            "protectedSamePackage",
            "()I",
            none(),
        ),
        ("instance", "instance", "()I", none()),
        ("virtualDispatch", "virtualDispatch", "()I", none()),
        ("nullReceiver", "nullReceiver", "()I", none()),
        ("wrongReceiver", "wrongReceiver", "()I", none()),
        ("widening", "widening", "()J", none()),
        ("nullPrimitive", "nullPrimitive", "()I", none()),
        ("wrongCount", "wrongCount", "()I", none()),
        ("wrongType", "wrongType", "()I", none()),
        ("throwing", "throwing", "()I", none()),
        ("notThrowing", "notThrowing", "()I", none()),
        ("abstractNew", "abstractNew", "()Ljava/lang/Object;", none()),
        ("newInstance", "newInstance", "()I", none()),
        ("newString", "newString", "()Ljava/lang/String;", none()),
        ("fieldStatic", "fieldStatic", "()I", none()),
        ("fieldInstance", "fieldInstance", "()I", none()),
        ("fieldWidened", "fieldWidened", "()J", none()),
        ("fieldNullReceiver", "fieldNullReceiver", "()I", none()),
        ("className", "className", "()Ljava/lang/String;", none()),
        (
            "frameworkInvoke",
            "frameworkInvoke",
            "()Ljava/lang/String;",
            none(),
        ),
        ("unresolved", "unresolved", "()I", none()),
    ]
}

#[test]
fn reflective_checks_agree_with_the_jvm() {
    let Some((dex, jvm)) = built() else { return };
    with_program(dex, |p| {
        let facts = facts(p);
        let mut folded = 0;
        let mut refused = 0;
        for (name, m, desc, args) in cases() {
            let out = eval(p, &facts, &["P11", "P17"], m, desc, args);
            let want = jvm
                .get(name)
                .unwrap_or_else(|| panic!("no JVM line for {name}"));
            match (&out, want.strip_prefix('=')) {
                (Ok(Returned::Value { value, .. }), Some(v)) => {
                    assert_eq!(text(value), v, "{name}");
                    folded += 1;
                }
                // The original throws: the evaluation refuses (never "the original throws"
                // read as a value), for the reason the check that fails gives.
                (Err(r), None) => {
                    let want = match name {
                        "unresolved" => Reason::Reflection,
                        // The target throws (check (4)); the evaluation stops where it builds
                        // the exception, a framework object it does not model.
                        "throwing" => Reason::Unmodelled,
                        _ => Reason::Throws,
                    };
                    assert_eq!(r.reason, want, "{name}: {r}");
                    refused += 1;
                }
                (got, _) => panic!("{name}: the JVM gave {want}, the evaluator {got:?}"),
            }
        }
        // Every case the JVM answers with a value folds, and the rest refuse.
        assert_eq!(folded, 15, "folded");
        assert_eq!(refused, 12, "refused");
    });
}

#[test]
fn on_their_fallbacks_p11_and_p17_refuse() {
    let Some((dex, _)) = built() else { return };
    with_program(dex, |p| {
        let facts = facts(p);
        // P11 on its fallback: an access without setAccessible refuses, and setAccessible
        // refuses, so no reflective call folds; lookups and names still evaluate.
        let platform = |r: Result<Returned, crate::refusal::Refusal>| {
            r.expect_err("folded").reason == Reason::Platform
        };
        assert!(platform(eval(
            p,
            &facts,
            &[],
            "privateWithAccess",
            "()I",
            vec![]
        )));
        assert!(platform(eval(
            p,
            &facts,
            &[],
            "publicStatic",
            "()I",
            vec![]
        )));
        assert!(platform(eval(p, &facts, &[], "fieldStatic", "()I", vec![])));
        assert!(platform(eval(
            p,
            &facts,
            &["P17"],
            "newString",
            "()Ljava/lang/String;",
            vec![]
        )));
        let name = eval(p, &facts, &[], "className", "()Ljava/lang/String;", vec![]).unwrap();
        assert_eq!(
            name,
            Returned::Value {
                value: WireValue::string("r.Target"),
                provenance: super::Provenance::NotArray,
            }
        );
        // P17 on its fallback: a primitive parameter takes only its own wrapper.
        assert!(platform(eval(
            p,
            &facts,
            &["P11"],
            "widening",
            "()J",
            vec![]
        )));
        assert!(eval(p, &facts, &["P11"], "publicStatic", "()I", vec![]).is_ok());
    });
}

#[test]
fn fold_reflective_bridges_off_evaluates_no_reflection() {
    let Some((dex, _)) = built() else { return };
    with_program(dex, |p| {
        let facts = facts(p);
        let opts = DeobfOptions {
            min_sdk: 21,
            fold_reflective_bridges: false,
            ..DeobfOptions::default()
        };
        let lift = move |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
            let mut own = Fuel::new(5_000_000);
            let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
            fuel.consume(5_000_000 - own.remaining()).ok()?;
            ir
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);
        ev.assume_platform("P11");
        let m = method(p, "Lr/Refl;", "className", "()Ljava/lang/String;");
        let mut fuel = Fuel::new(1_000_000);
        let out = ev.call(
            &RootCall {
                site: m,
                kind: InvokeKind::Static,
                method: m,
                args: vec![],
            },
            &mut fuel,
        );
        assert_eq!(out.result.unwrap_err().reason, Reason::Reflection);
    });
}

/// A helper that answers `StrictMath`'s transcendentals with Rust's value (any value will do:
/// the rule is about its neighbours) and counts its requests.
struct StrictFake {
    calls: std::sync::atomic::AtomicUsize,
    identity: dexrs_plugin::JdkIdentity,
}

impl dexrs_plugin::JdkOracle for StrictFake {
    fn identity(&self) -> &dexrs_plugin::JdkIdentity {
        &self.identity
    }

    fn call(
        &self,
        req: &dexrs_plugin::JdkRequest,
    ) -> Result<dexrs_plugin::JdkReply, dexrs_plugin::JdkFailure> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let x = match req.args.first() {
            Some(WireValue::Double(b)) => f64::from_bits(*b),
            _ => {
                return Ok(dexrs_plugin::JdkReply::Refused {
                    reason: "fake".into(),
                });
            }
        };
        let v = match (&*req.member.class, &*req.member.name) {
            ("Ljava/lang/StrictMath;", "sin") => x.sin(),
            ("Ljava/lang/StrictMath;", "cos") => x.cos(),
            _ => {
                return Ok(dexrs_plugin::JdkReply::Refused {
                    reason: "fake".into(),
                });
            }
        };
        Ok(dexrs_plugin::JdkReply::Value(WireValue::Double(
            v.to_bits(),
        )))
    }
}

/// §3.4: once §3.6 P15 holds, a `java.lang.Math` transcendental folds only when the root call
/// gives the same result for `StrictMath`'s value and its two neighbours (three evaluations);
/// while P15 is on its fallback it is refused.
#[test]
fn math_transcendentals_fold_only_when_their_neighbours_agree() {
    static BUILT: OnceLock<Option<(PathBuf, BTreeMap<String, String>)>> = OnceLock::new();
    let Some((dex, _)) = BUILT
        .get_or_init(|| build("h", &["Ali"], &["Ali"], None))
        .as_ref()
    else {
        return;
    };
    with_program(dex, |p| {
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let lift = move |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
            let mut own = Fuel::new(5_000_000);
            let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
            fuel.consume(5_000_000 - own.remaining()).ok()?;
            ir
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let fake = StrictFake {
            calls: std::sync::atomic::AtomicUsize::new(0),
            identity: dexrs_plugin::JdkIdentity {
                vendor: "fake".into(),
                version: "0".into(),
            },
        };
        let run = |p15: bool, name: &str, desc: &str| {
            let mut ev = Evaluator::new(cx).with_jdk(Some(&fake));
            ev.set_p15(p15);
            let m = method(p, "Lh/Ali;", name, desc);
            let mut fuel = Fuel::new(1_000_000);
            ev.call(
                &RootCall {
                    site: m,
                    kind: InvokeKind::Static,
                    method: m,
                    args: vec![CallArg::new(WireValue::Double(0.5f64.to_bits()))],
                },
                &mut fuel,
            )
        };
        // P15 on its fallback (the default, `P15_CONFIRMED`): refused, without asking the
        // helper.
        let out = run(false, "mathSin", "(D)I");
        assert_eq!(out.result.unwrap_err().reason, Reason::Platform);
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        // P15 assumed: (int) (sin(0.5) * 10) is 4 for s and both neighbours: folds, after
        // three evaluations (three helper requests).
        let out = run(true, "mathSin", "(D)I");
        assert_eq!(
            out.result.unwrap(),
            Returned::Value {
                value: WireValue::Int(4),
                provenance: super::Provenance::NotArray,
            }
        );
        assert_eq!(fake.calls.load(std::sync::atomic::Ordering::SeqCst), 3);
        // The value itself differs between the neighbours: refused.
        let out = run(true, "mathSinRaw", "(D)D");
        assert_eq!(out.result.unwrap_err().reason, Reason::Platform);
        // Two transcendental results in one evaluation: refused (their neighbours combine).
        let out = run(true, "mathTwo", "(D)I");
        assert_eq!(out.result.unwrap_err().reason, Reason::Platform);
    });
}

/// `Method.invoke` whose target is `Method.invoke`, over a self-referential argument array
/// (`g.G.selfInvoke`): with §3.6 P11 holding, each level re-enters the reflective row without
/// interpreting a body; the nesting is bounded with the call stack by `MAX_DEPTH`, so the
/// evaluation refuses for depth on a 512 KiB stack (a debug build) instead of overflowing it.
#[test]
fn self_invoking_reflection_refuses_for_depth_on_a_small_stack() {
    static BUILT: OnceLock<Option<(PathBuf, BTreeMap<String, String>)>> = OnceLock::new();
    let Some((dex, _)) = BUILT
        .get_or_init(|| build("g", &["G"], &["G"], None))
        .as_ref()
    else {
        return;
    };
    with_program(dex, |p| {
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let lift = move |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
            let mut own = Fuel::new(5_000_000);
            let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
            fuel.consume(5_000_000 - own.remaining()).ok()?;
            ir
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let m = method(p, "Lg/G;", "selfInvoke", "()Ljava/lang/String;");
        let out = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(512 * 1024)
                .spawn_scoped(scope, || {
                    let mut ev = Evaluator::new(cx);
                    ev.assume_platform("P11");
                    let out = ev.call(
                        &RootCall {
                            site: m,
                            kind: InvokeKind::Static,
                            method: m,
                            args: vec![],
                        },
                        &mut Fuel::new(100_000_000),
                    );
                    // Every level unwound: the evaluator is ready for the next call.
                    assert_eq!(ev.reflect_depth, 0);
                    assert!(ev.guards.is_empty());
                    out
                })
                .unwrap()
                .join()
                .unwrap()
        });
        assert_eq!(out.result.unwrap_err().reason, Reason::Depth);
        // Far less than the budget: the bound is the depth, not the fuel.
        assert!(out.fuel < 1_000_000, "{}", out.fuel);
    });
}
