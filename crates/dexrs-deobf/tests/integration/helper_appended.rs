//! The appended-key decryptor's helper side (`docs/DEOBF.md` §11.2): the request that decrypts
//! a blob with the configured transformation and the blob's last `key-tail-len` bytes as the
//! key, through the real JVM helper when a JDK 17 or newer is found (the tests that need it
//! skip, saying why, otherwise), and its outcomes: a printable plaintext, the discards the
//! report counts (a decryption that throws, malformed UTF-8, a non-printable plaintext, a blob
//! without ciphertext), the refusals (no helper, a transformation the helper or Android's
//! tables refuse, an infrastructure failure, kept for `Fatal`), the probe the binary sends at
//! the start of a run, and the determinism of the helper's answers.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use dexrs_deobf::jdk::appended::{AppendedKeyOutcome, Discard, appended_key_request, cipher_probe};
use dexrs_deobf::{DeobfOptions, EvalCx, EvalFacts, Evaluator, Reason, WireValue};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{MethodId, Program};
use dexrs_plugin::{JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest};

/// The key every vector uses: `"0123456789abcdef"`.
const KEY: &str = "30313233343536373839616263646566";
/// `"appended-key ok é"` (UTF-8) under [`KEY`], `AES/ECB/PKCS5Padding` (`SunJCE`).
const OK: &str = "2a08f1d5e618072d0c32901345025cd325c71f2e9beb4b23e191a816fc978cd9";
/// The bytes 1, 2, 3, `a` under [`KEY`]: a plaintext with control characters.
const CONTROL: &str = "84600f0139a3487351100b351b0954ed";
/// The bytes 0xFF, 0xFE, `a` under [`KEY`]: malformed UTF-8.
const MALFORMED: &str = "d6eba51f6ab7d6efb279e5be7dcdfca6";
/// `"x"` under another key: its padding fails under [`KEY`].
const OTHER: &str = "068e965be1976a3e2c20dd0c1b6b92c9";

fn hex(s: &str) -> Vec<i8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap() as i8)
        .collect()
}

/// The blob of an appended-key decryptor: the ciphertext, then the key.
fn blob(text: &str) -> Vec<i8> {
    let mut b = hex(text);
    b.extend(hex(KEY));
    b
}

/// The real helper behind the `dexrs` binary's client, API range 21 to 37; `None` (said)
/// without a JDK 17 or newer.
fn real_helper() -> Option<&'static dyn JdkOracle> {
    static HELPER: OnceLock<Option<Box<dyn JdkOracle>>> = OnceLock::new();
    HELPER
        .get_or_init(|| {
            let tool = dexrs_testkit::jdkhelper_or_skip("tests/helper_appended.rs")?;
            match tool.client(21, 37) {
                Ok(c) => Some(Box::new(c) as Box<dyn JdkOracle>),
                Err(e) => panic!("the helper does not start: {e}"),
            }
        })
        .as_deref()
}

/// A fresh client of the real helper (its own process and reply cache).
fn fresh_helper() -> Option<Box<dyn JdkOracle>> {
    let tool = dexrs_testkit::jdkhelper_or_skip("tests/helper_appended.rs")?;
    Some(Box::new(tool.client(21, 37).expect("the helper starts")))
}

/// A program with no class: the decryption reads no body.
fn with_program<R>(f: impl FnOnce(&Program<'_>) -> R) -> R {
    let mut program = Program::new();
    program.finish().expect("finish");
    program.build_xrefs();
    f(&program)
}

fn no_lift(_: MethodId, _: &mut Fuel) -> Option<MethodIr> {
    None
}

fn opts(cipher: &str, tail: u32) -> DeobfOptions {
    DeobfOptions {
        min_sdk: 21,
        appended_key_cipher: true,
        cipher: cipher.into(),
        key_tail_len: tail,
        ..DeobfOptions::default()
    }
}

/// Decrypts `blob` with options `o` and helper `jdk`, returning the outcome, the fuel charged
/// and the failure the evaluator kept.
fn decrypt(
    o: &DeobfOptions,
    jdk: Option<&dyn JdkOracle>,
    blob: &[i8],
) -> (AppendedKeyOutcome, u64, Option<JdkFailure>) {
    with_program(|p| {
        let facts = EvalFacts::new();
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: o,
            lift: &no_lift,
        })
        .with_jdk(jdk);
        let mut fuel = Fuel::new(1_000_000);
        let out = ev.appended_key(blob, &mut fuel);
        (out, 1_000_000 - fuel.remaining(), ev.jdk_failure().cloned())
    })
}

/// A helper that counts its requests and answers each with `answer`, or fails.
struct Fake {
    answer: Option<JdkReply>,
    calls: AtomicUsize,
    identity: JdkIdentity,
}

impl Fake {
    fn new(answer: Option<JdkReply>) -> Self {
        Self {
            answer,
            calls: AtomicUsize::new(0),
            identity: JdkIdentity {
                vendor: "fake".into(),
                version: "0".into(),
            },
        }
    }
}

impl JdkOracle for Fake {
    fn identity(&self) -> &JdkIdentity {
        &self.identity
    }

    fn call(&self, _req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.answer
            .clone()
            .ok_or_else(|| JdkFailure::new("fake helper: the child exited"))
    }
}

/// A printable plaintext is decrypted and carries its assumption (positive).
#[test]
fn a_printable_plaintext_is_decrypted_under_the_assumption() {
    let Some(jdk) = real_helper() else { return };
    let o = opts("AES/ECB/PKCS5Padding", 16);
    let (out, fuel, failure) = decrypt(&o, Some(jdk), &blob(OK));
    let AppendedKeyOutcome::Decrypted { value, assumption } = out else {
        panic!("{out:?}")
    };
    assert_eq!(value, WireValue::string("appended-key ok \u{e9}"));
    assert_eq!(
        &*assumption,
        "assumes an appended-key decryptor: AES/ECB/PKCS5Padding, the key the blob's last 16 bytes"
    );
    assert!(failure.is_none());
    // The request's and reply's charge, then one unit per plaintext byte.
    let req = appended_key_request(&blob(OK), "AES/ECB/PKCS5Padding", 16).unwrap();
    let reply = jdk.call(&req).unwrap();
    let JdkReply::Value(WireValue::Array(dexrs_plugin::WireArray::Byte(plain))) = &reply else {
        panic!("{reply:?}")
    };
    assert_eq!(fuel, req.fuel(&reply) + plain.len() as u64);
}

/// The discards the report counts (negatives): a decryption that throws, malformed UTF-8, a
/// plaintext with control characters, a blob with no ciphertext before the key.
#[test]
fn unprintable_malformed_and_failing_plaintexts_are_discarded() {
    let Some(jdk) = real_helper() else { return };
    let o = opts("AES/ECB/PKCS5Padding", 16);
    let d = |b: &[i8]| decrypt(&o, Some(jdk), b).0;
    assert_eq!(
        d(&blob(CONTROL)),
        AppendedKeyOutcome::Discarded(Discard::NotPrintable)
    );
    assert_eq!(
        d(&blob(MALFORMED)),
        AppendedKeyOutcome::Discarded(Discard::Malformed)
    );
    assert_eq!(
        d(&blob(OTHER)),
        AppendedKeyOutcome::Discarded(Discard::Threw)
    );
    assert_eq!(d(&hex(KEY)), AppendedKeyOutcome::Discarded(Discard::Short));
    // A key of the wrong size for AES throws in init.
    let o9 = opts("AES/ECB/PKCS5Padding", 9);
    assert!(matches!(
        decrypt(&o9, Some(jdk), &blob(OK)).0,
        AppendedKeyOutcome::Discarded(Discard::Threw) | AppendedKeyOutcome::Refused(_)
    ));
    assert_eq!(Discard::NotPrintable.name(), "not-printable");
}

/// A transformation outside the helper's whitelist or Android's tables over the API range is
/// refused, as `Cipher.getInstance` of it is by the probe (negative); the configured default is
/// available (positive).
#[test]
fn an_unavailable_cipher_is_refused_and_the_probe_says_so() {
    let Some(jdk) = real_helper() else { return };
    for bad in ["RC2/ECB/PKCS5Padding", "AES/CFB8/NoPadding", "RC4"] {
        let o = opts(bad, 16);
        let (out, _, failure) = decrypt(&o, Some(jdk), &blob(OK));
        assert!(
            matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::HelperRefused),
            "{bad}: {out:?}"
        );
        assert!(failure.is_none());
        assert!(
            matches!(jdk.call(&cipher_probe(bad)), Ok(JdkReply::Refused { .. })),
            "{bad}"
        );
    }
    assert!(matches!(
        jdk.call(&cipher_probe("AES/ECB/PKCS5Padding")),
        Ok(JdkReply::Value(WireValue::Object { .. }))
    ));
}

/// The helper's answers are a function of the request: two clients (two processes, two reply
/// caches), asked in opposite orders, answer alike.
#[test]
fn the_helper_s_answers_are_deterministic() {
    let (Some(a), Some(b)) = (fresh_helper(), fresh_helper()) else {
        return;
    };
    let o = opts("AES/ECB/PKCS5Padding", 16);
    let blobs = [blob(OK), blob(CONTROL), blob(MALFORMED), blob(OTHER)];
    let first: Vec<_> = blobs.iter().map(|x| decrypt(&o, Some(&*a), x)).collect();
    let mut second: Vec<_> = blobs
        .iter()
        .rev()
        .map(|x| decrypt(&o, Some(&*b), x))
        .collect();
    second.reverse();
    assert_eq!(first, second);
    // And again on the first client, from its cache: the same outcomes and charges.
    let again: Vec<_> = blobs.iter().map(|x| decrypt(&o, Some(&*a), x)).collect();
    assert_eq!(first, again);
}

/// Without a helper the mode decrypts nothing (`helper-absent`); a helper's refusal is a
/// refusal; an infrastructure failure is kept for the stage's `Fatal` and is no discard.
#[test]
fn without_a_helper_or_with_a_failing_one_nothing_is_decrypted() {
    let o = opts("AES/ECB/PKCS5Padding", 16);
    let (out, fuel, _) = decrypt(&o, None, &blob(OK));
    assert!(
        matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::HelperAbsent),
        "{out:?}"
    );
    assert_eq!(fuel, 0);
    let refusing = Fake::new(Some(JdkReply::Refused {
        reason: "no".into(),
    }));
    let (out, _, failure) = decrypt(&o, Some(&refusing), &blob(OK));
    assert!(matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::HelperRefused));
    assert!(failure.is_none());
    let failing = Fake::new(None);
    let (out, _, failure) = decrypt(&o, Some(&failing), &blob(OK));
    assert!(matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::HelperFailure));
    assert!(failure.is_some());
    assert_eq!(failing.calls.load(Ordering::SeqCst), 1);
    // A blob without ciphertext never reaches the helper.
    let (out, _, _) = decrypt(&o, Some(&failing), &hex(KEY));
    assert_eq!(out, AppendedKeyOutcome::Discarded(Discard::Short));
    assert_eq!(failing.calls.load(Ordering::SeqCst), 1);
    // A reply that is no byte array is unrepresentable.
    let odd = Fake::new(Some(JdkReply::Value(WireValue::Int(1))));
    let (out, _, _) = decrypt(&o, Some(&odd), &blob(OK));
    assert!(matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::Unrepresentable));
}

/// The fuel bound: a budget too small for the request refuses before the helper is asked.
#[test]
fn the_request_is_charged_before_it_is_sent() {
    let counting = Fake::new(Some(JdkReply::Threw {
        class: "Ljavax/crypto/BadPaddingException;".into(),
    }));
    with_program(|p| {
        let facts = EvalFacts::new();
        let o = opts("AES/ECB/PKCS5Padding", 16);
        let mut ev = Evaluator::new(EvalCx {
            program: p,
            facts: &facts,
            opts: &o,
            lift: &no_lift,
        })
        .with_jdk(Some(&counting));
        let mut fuel = Fuel::new(3);
        let out = ev.appended_key(&blob(OK), &mut fuel);
        assert!(matches!(&out, AppendedKeyOutcome::Refused(r) if r.reason == Reason::Budget));
        assert_eq!(counting.calls.load(Ordering::SeqCst), 0);
        let mut fuel = Fuel::new(1_000);
        let out = ev.appended_key(&blob(OK), &mut fuel);
        assert_eq!(out, AppendedKeyOutcome::Discarded(Discard::Threw));
        assert_eq!(counting.calls.load(Ordering::SeqCst), 1);
    });
}
