//! The run's measure for the evaluator's helper calls (`docs/DEOBF.md` §3.4, §13.1), on the
//! obfuscated samples outside the repository (`DEXRS_DEOBF_SAMPLES`, env-gated, `#[ignore]`):
//! every call of com.mistral.jon's AES decryptor `z.bdh.a([B)` whose argument is a constant
//! array (§5.5) is evaluated as a root call over the facts `scan`/`merge` compute, with the
//! JVM helper; the test reports how many fold and the refusals by reason, and asserts that
//! each folded value is a string and that nothing panics. The stage's own use of these
//! evaluations (folding the call sites) is measured by the acceptance tests of the CLI.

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
use std::path::PathBuf;

use dexrs_container::Artifact;
use dexrs_deobf::{
    CallArg, DeobfOptions, EvalCx, Evaluator, Flow, Returned, RootCall, WireValue, known_array,
    merge_scans, scan_class,
};
use dexrs_ir::{ConstValue, Fuel, InvokeTarget, MethodIr, Op};
use dexrs_model::{ClassId, InvokeKind, MethodId, Program, Role};
use dexrs_plugin::{JdkOracle, PluginOptions, StageCx};

fn sample(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("DEXRS_DEOBF_SAMPLES")?;
    let p = PathBuf::from(dir).join(name);
    p.is_file().then_some(p)
}

#[test]
#[ignore = "needs DEXRS_DEOBF_SAMPLES and a JDK; run with --ignored"]
fn apk_mistral_decryptor_calls_evaluate_through_the_helper() {
    let Some(path) = sample("com.mistral.jon.classes.dex") else {
        eprintln!("skipped: no DEXRS_DEOBF_SAMPLES/com.mistral.jon.classes.dex");
        return;
    };
    let Some(tool) = dexrs_testkit::jdkhelper_or_skip("apk_mistral_decryptor_calls") else {
        return;
    };
    let client = tool.client(21, 37).expect("the helper starts");
    let jdk: &dyn JdkOracle = &client;
    let framework = dexrs_decompile::embedded_framework().expect("framework");
    let artifact = Artifact::open(&path).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(&framework).expect("framework");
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
    let p = &program;
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let plugin_opts = PluginOptions::resolve(
        &[&dexrs_deobf::PLUGIN],
        &[dexrs_deobf::ID],
        &["string-decrypt.min-sdk=21"],
    )
    .unwrap();
    let cx = StageCx {
        opts: &plugin_opts,
        jdk: Some(jdk),
        pipelines: None,
        lift: &lift,
    };
    let started = std::time::Instant::now();
    let ids: Vec<ClassId> = p.classes().map(|c| c.id).collect();
    let scans = ids
        .iter()
        .map(|&c| scan_class(p, c, &cx, &mut Fuel::new(400_000_000)))
        .collect();
    let facts = merge_scans(p, scans, &cx, &mut Fuel::new(4_000_000_000));
    eprintln!("facts: {:.1} s", started.elapsed().as_secs_f64());
    let s = p.symbols();
    let Some(bdh) = s.lookup_type("Lz/bdh;") else {
        panic!("no z.bdh in the sample");
    };
    let proto = s.lookup_proto_desc("([B)Ljava/lang/String;").unwrap();
    let decryptor = s.lookup_method(bdh, "a", proto).expect("z.bdh.a([B)");
    let opts = DeobfOptions {
        min_sdk: 21,
        ..DeobfOptions::default()
    };
    let ecx = EvalCx {
        program: p,
        facts: &facts,
        opts: &opts,
        lift: &lift,
    };
    let started = std::time::Instant::now();
    let mut calls = 0usize;
    let mut not_constant = 0usize;
    let mut folded = 0usize;
    let mut refused: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut examples: Vec<String> = Vec::new();
    let sites: std::collections::BTreeSet<MethodId> = p
        .xrefs_to_method(decryptor)
        .iter()
        .map(|s| s.method)
        .collect();
    for site in sites {
        let mut own = Fuel::new(5_000_000);
        let Ok(ir) = dexrs_lift::lift_method(p, site, &mut own) else {
            continue;
        };
        let flow = Flow::new(&ir);
        // The values the stage would know, approximated: one pass in block order stepping
        // every instruction the evaluator evaluates, the in-<clinit> reads from the facts
        // (§4.6), whatever cannot be evaluated left unknown.
        let mut ev = Evaluator::new(ecx).with_jdk(Some(jdk));
        ev.begin();
        let mut frame = dexrs_deobf::Frame::new(&ir);
        let mut step_fuel = Fuel::new(50_000_000);
        for block in &ir.blocks {
            for &i in &block.insts {
                let Some(inst) = ir.inst(i).copied() else {
                    continue;
                };
                if inst.op.is_phi() || inst.op.is_exception() {
                    continue;
                }
                if let (Some(w), Some(dst)) = (facts.clinit_read(site, inst.at), inst.op.dst()) {
                    if let Ok(v) = ev.import(w, dexrs_deobf::Origin::Fresh) {
                        frame.set(dst, v);
                    }
                    continue;
                }
                if let Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = inst.op
                {
                    let resolved = p
                        .resolve_method_def(m, InvokeKind::Static)
                        .and_then(|(c, k)| p.get_class_by_id(c)?.methods.get(k).map(|md| md.id));
                    if resolved == Some(decryptor) {
                        calls += 1;
                        let Some(arg) = ir.operands_of(args).first().copied() else {
                            continue;
                        };
                        let consts = |v: dexrs_ir::ValueId| -> Option<WireValue> {
                            if let Some(dexrs_deobf::EvalValue::I32(x)) = frame.get(v) {
                                return Some(WireValue::Int(*x));
                            }
                            let def = ir.value(v)?.def.inst()?;
                            match ir.inst(def)?.op {
                                Op::Const {
                                    value: ConstValue::I32(x),
                                    ..
                                } => Some(WireValue::Int(x)),
                                _ => None,
                            }
                        };
                        let mut fuel = Fuel::new(5_000_000);
                        let Some(known) =
                            known_array(&flow, s, arg, i, &consts, 1 << 22, &mut fuel)
                        else {
                            not_constant += 1;
                            continue;
                        };
                        let call = RootCall {
                            site,
                            kind: InvokeKind::Static,
                            method: m,
                            args: vec![CallArg::array(known.value.clone(), false)],
                        };
                        let mut root = Evaluator::new(ecx).with_jdk(Some(jdk));
                        let mut fuel = Fuel::new(50_000_000);
                        let out = root.call(&call, &mut fuel);
                        match out.result {
                            Ok(Returned::Value {
                                value: WireValue::String(text),
                                ..
                            }) => {
                                folded += 1;
                                if examples.len() < 5 {
                                    examples.push(String::from_utf16_lossy(&text));
                                }
                            }
                            Ok(other) => panic!("z.bdh.a returned {other:?}"),
                            Err(r) => *refused.entry(r.reason.name()).or_default() += 1,
                        }
                        continue;
                    }
                }
                let _ = ev.step(&ir, &mut frame, i, &mut step_fuel);
            }
        }
    }
    eprintln!(
        "z.bdh.a([B): {calls} calls, {not_constant} without a constant argument, {folded} \
         folded, refused {refused:?}; {:.1} s; e.g. {examples:?}",
        started.elapsed().as_secs_f64()
    );
    assert!(calls > 0);
}

/// `AliCrackme_1`'s names (DEOBF §13.4): every `new String(new BigInteger(b).divide(..)
/// .toByteArray(), "UTF-8")` of `k2015.a1.Check.check` evaluated by stepping the method's
/// instructions in block order with the helper (the stage's replay of §5.4 does this per fold
/// site); the test reports how many decode and asserts that most do and that nothing panics.
#[test]
#[ignore = "needs DEXRS_DEOBF_SAMPLES and a JDK; run with --ignored"]
fn apk_alicrackme_names_decode_through_the_helper() {
    let Some(path) = sample("AliCrackme_1.apk") else {
        eprintln!("skipped: no DEXRS_DEOBF_SAMPLES/AliCrackme_1.apk");
        return;
    };
    let Some(tool) = dexrs_testkit::jdkhelper_or_skip("apk_alicrackme_names") else {
        return;
    };
    // The APK declares no uses-sdk (`aapt2 dump badging`), so its minSdkVersion is 1, below
    // every level the Rust groups and the helper's families are confirmed from (§3.6 P2);
    // this measurement runs from API 14, the lowest tag tools/jdkhelper's families cite
    // (`Whitelist.TAGS`). The acceptance test of §13.4 records its own min-sdk.
    let client = tool.client(14, 37).expect("the helper starts");
    let jdk: &dyn JdkOracle = &client;
    let framework = dexrs_decompile::embedded_framework().expect("framework");
    let artifact = Artifact::open(&path).expect("open");
    let entries = artifact.dex_entries().expect("entries");
    let mut program = Program::new();
    program.set_framework(&framework).expect("framework");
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
    let p = &program;
    let lift = |m: MethodId, fuel: &mut Fuel| -> Option<MethodIr> {
        let mut own = Fuel::new(5_000_000);
        let ir = dexrs_lift::lift_method(p, m, &mut own).ok();
        fuel.consume(5_000_000 - own.remaining()).ok()?;
        ir
    };
    let facts = dexrs_deobf::EvalFacts::new();
    let opts = DeobfOptions {
        min_sdk: 14,
        ..DeobfOptions::default()
    };
    let ecx = EvalCx {
        program: p,
        facts: &facts,
        opts: &opts,
        lift: &lift,
    };
    let s = p.symbols();
    let check = s.lookup_type("Lk2015/a1/Check;").expect("Check");
    let proto = s.lookup_proto_desc("(Ljava/lang/String;)Z").unwrap();
    let m = s.lookup_method(check, "check", proto).expect("check");
    let mut own = Fuel::new(50_000_000);
    let ir = dexrs_lift::lift_method(p, m, &mut own).expect("lift");
    let mut ev = Evaluator::new(ecx).with_jdk(Some(jdk));
    ev.begin();
    let mut frame = dexrs_deobf::Frame::new(&ir);
    let mut fuel = Fuel::new(500_000_000);
    let (mut attempted, mut decoded) = (0usize, 0usize);
    let mut names: Vec<String> = Vec::new();
    let started = std::time::Instant::now();
    for block in &ir.blocks {
        for &i in &block.insts {
            let Some(inst) = ir.inst(i).copied() else {
                continue;
            };
            if inst.op.is_phi() || inst.op.is_exception() {
                continue;
            }
            let _ = ev.step(&ir, &mut frame, i, &mut fuel);
            let Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(callee),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            let sym = s.get_method(callee).unwrap();
            if s.type_desc(sym.class) != "Ljava/lang/String;"
                || s.proto_descriptor(sym.proto) != "([BLjava/lang/String;)V"
            {
                continue;
            }
            attempted += 1;
            let recv = ir.operands_of(args).first().copied().unwrap();
            if let Some(v) = frame.get(recv) {
                if let Ok(Some(text)) = ev.heap().str_of(v) {
                    decoded += 1;
                    if names.len() < 8 {
                        names.push(String::from_utf16_lossy(&text));
                    }
                }
            }
        }
    }
    eprintln!(
        "k2015.a1.Check.check: {decoded} of {attempted} BigInteger-decoded names evaluated; \
         {:.1} s; e.g. {names:?}",
        started.elapsed().as_secs_f64()
    );
    assert!(attempted > 0);
    assert!(decoded * 2 > attempted, "{decoded} of {attempted}");
}
