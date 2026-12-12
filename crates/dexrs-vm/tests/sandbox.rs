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
    CallArg, DeobfOptions, EvalCx, EvalFacts, Evaluator, Frame, MAX_TRACE_ENTRIES, Reason,
    Returned, RootCall, StackFrame, VmPolicy, eval_sandbox,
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
