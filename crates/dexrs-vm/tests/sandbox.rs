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
    EvalApkContext, EvalCallerOverride, EvalMock, EvalRequest, EvalResponse, EvalStatus,
    JdkFailure, JdkSession, MemberRef, SessionCall, SessionReply, SessionValue, WireArray,
    WireValue,
};
use dexrs_vm::{
    CallArg, DeobfOptions, EvalCx, EvalFacts, Evaluator, Frame, HookAction, HookCall,
    MAX_TRACE_ENTRIES, MemberKey, MethodWire, MissingEnvKind, Reason, Refusal, Returned, RootCall,
    SandboxHookHost, SandboxRequest, StackFrame, VmPolicy, escape_non_ascii_unicode, eval_sandbox,
    eval_sandbox_report, unescape_java_unicode,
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

        // With JdkSession active: AssetManager.open delegates ByteArrayInputStream creation to
        // the Protocol v2 session and returns an Obj::Remote handle!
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
        assert_eq!(session.opens(), 1);
        assert_eq!(session.closes(), 1);
    })
    .expect("smali test ran");
}

// =========================================================================
// 5. Fake in-memory JdkSession: Obj::Remote lifecycle, SessionReply::Threw
//    caught by DEX try/catch, and RAII close_session on normal & OOF exit
// =========================================================================

enum FakeHandle {
    Baos(Vec<u8>),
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
            ("Ljava/io/ByteArrayOutputStream;", "<init>", "()V") => {
                let id = self.next_handle.fetch_add(1, Ordering::SeqCst);
                map.insert((session, id), FakeHandle::Baos(Vec::new()));
                Ok(SessionReply::Value(SessionValue::Handle {
                    id,
                    class: "Ljava/io/ByteArrayOutputStream;".into(),
                }))
            }
            ("Ljava/io/ByteArrayOutputStream;", "write", "(I)V") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                let Some(SessionValue::Wire(WireValue::Int(b))) = req.args.first() else {
                    return Ok(SessionReply::Refused("missing int".into()));
                };
                if let Some(FakeHandle::Baos(buf)) = map.get_mut(&(session, *id)) {
                    buf.push(*b as u8);
                    Ok(SessionReply::Void)
                } else {
                    Ok(SessionReply::Refused("bad handle".into()))
                }
            }
            ("Ljava/io/ByteArrayOutputStream;", "toByteArray", "()[B") => {
                let Some(SessionValue::Handle { id, .. }) = &req.receiver else {
                    return Ok(SessionReply::Refused("missing handle".into()));
                };
                if let Some(FakeHandle::Baos(buf)) = map.get(&(session, *id)) {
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

# Multi-call stateful Obj::Remote lifecycle on ByteArrayOutputStream.
.method public static buildViaBaos()Ljava/lang/String;
    .registers 3
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const/16 v1, 0x48
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    const/16 v1, 0x49
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    const/16 v1, 0x21
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
    invoke-virtual {v0}, Ljava/io/ByteArrayOutputStream;->toByteArray()[B
    move-result-object v1
    new-instance v2, Ljava/lang/String;
    invoke-direct {v2, v1}, Ljava/lang/String;-><init>([B)V
    return-object v2
.end method

# SessionReply::Threw (BadPaddingException) caught by DEX GeneralSecurityException handler.
.method public static catchSessionThrow()Ljava/lang/String;
    .registers 3
    :try_start
    const-string v0, "AES"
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
    new-instance v0, Ljava/io/ByteArrayOutputStream;
    invoke-direct {v0}, Ljava/io/ByteArrayOutputStream;-><init>()V
    const/16 v1, 0x41
    invoke-virtual {v0, v1}, Ljava/io/ByteArrayOutputStream;->write(I)V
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
        let m_baos = find_method(
            p,
            "Ltest/SessionUse;",
            "buildViaBaos",
            "()Ljava/lang/String;",
        );
        let mut req = base_req(m_baos, vec![]);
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

        // 1. Call trace records calls and caps at MAX_TRACE_ENTRIES (512).
        let m_loop = find_method(p, "Ltest/TraceDepth;", "loopCalls", "(I)I");
        let mut req = base_req(m_loop, vec![WireValue::Int(600)]);
        req.trace_calls = true;
        let resp: EvalResponse = eval_sandbox(p, &lift, None, None, &req);
        assert_eq!(resp.status, EvalStatus::Returned, "{resp:?}");
        assert_eq!(resp.value, Some(WireValue::Int(600 * 601 / 2)));
        assert_eq!(resp.trace.len(), MAX_TRACE_ENTRIES);
        assert_eq!(&*resp.trace[0].method, "Ltest/TraceDepth;->loopCalls(I)I");
        assert_eq!(resp.trace[0].depth, 0);
        assert_eq!(&*resp.trace[1].method, "Ltest/TraceDepth;->leaf(I)I");
        assert_eq!(resp.trace[1].depth, 1);
        assert_eq!(&*resp.trace[1].outcome, "= 1");
        assert!(resp.fuel_used > 0 && resp.fuel_used <= req.max_fuel);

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
    const-string v1, "android_id"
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
