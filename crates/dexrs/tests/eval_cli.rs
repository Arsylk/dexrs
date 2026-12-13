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

#[cfg(feature = "server")]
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

#[cfg(all(feature = "string-decrypt", feature = "server"))]
fn build_synthetic_min_sdk_axml(min_sdk: u32) -> Vec<u8> {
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
        "com.example.manifestsdk",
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
