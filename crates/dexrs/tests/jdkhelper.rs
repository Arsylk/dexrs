//! The JVM helper itself (`tools/jdkhelper`, `docs/DEOBF.md` §3.4): its self-test, the client
//! over the real helper, and the binary's availability decision (the build in the cache, the
//! handshake, `--jdk`, `--no-jdk-helper` and the identity in `report.json`). Every test skips
//! with its reason when no JDK 17 or newer is present (`docs/TESTING.md`); the client's failure
//! handling is tested without a JDK in `tests/jdkhelper_client.rs`.

// Tests assert on processes they ran themselves; unwrap and panic are the intended failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use dexrs::jdkhelper::{
    ApiRange, HelperJdk, HelperOptions, JdkChoice, JdkHelper, MAX_RECIPE_STEPS, build_digest,
    launch_for, locate_jdk,
};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{BuildStep, JdkOracle, JdkReply, JdkRequest, MemberRef, WireArray, WireValue};
use dexrs_testkit::{JdkHelperBuild, ScratchDir, fixtures_dir, jdkhelper_or_skip};

/// The helper's JDK as the binary's client sees it.
fn helper_jdk(tool: &JdkHelperBuild) -> HelperJdk {
    HelperJdk {
        java: tool.jdk().java.clone(),
        javac: tool.jdk().javac.clone(),
        version_text: format!("javac {}", tool.jdk().version),
        feature: tool.jdk().feature,
    }
}

/// A client over the test kit's build of the helper, for API levels `min` to 37.
fn client(tool: &JdkHelperBuild, min: u32) -> JdkHelper {
    let launch = launch_for(&helper_jdk(tool), tool.classes());
    JdkHelper::start(HelperOptions::new(launch, ApiRange { min, max: 37 })).unwrap()
}

fn bytes(hex: &str) -> WireValue {
    WireValue::Array(WireArray::Byte(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as i8)
            .collect(),
    ))
}

fn object(ty: &str, steps: Vec<(&str, &str, &str, Vec<WireValue>)>) -> WireValue {
    WireValue::Object {
        ty: ty.into(),
        build: steps
            .into_iter()
            .map(|(class, name, descriptor, args)| BuildStep {
                member: MemberRef::new(class, name, descriptor),
                args,
            })
            .collect(),
    }
}

fn call(
    h: &JdkHelper,
    member: (&str, &str, &str),
    receiver: Option<WireValue>,
    args: Vec<WireValue>,
) -> JdkReply {
    let req = JdkRequest {
        member: MemberRef::new(member.0, member.1, member.2),
        receiver,
        args,
    };
    h.call(&req).unwrap()
}

fn refused(r: &JdkReply, because: &str) -> bool {
    matches!(r, JdkReply::Refused { reason } if reason.contains(because))
}

#[test]
fn jdkhelper_self_test_passes() {
    let Some(tool) = jdkhelper_or_skip("jdkhelper_self_test_passes") else {
        return;
    };
    let start = Instant::now();
    let (status, out, err) = tool.run("self-test", Duration::from_secs(600)).unwrap();
    let report = JsonValue::parse(out.trim()).unwrap_or_else(|e| panic!("{e}: {out}{err}"));
    let failed = report.get("failed").unwrap().items();
    assert!(failed.is_empty(), "{}", report.to_pretty());
    assert!(status.success(), "{err}");
    let passed = report.get("passed").and_then(JsonValue::as_u64).unwrap();
    assert!(passed > 800, "{passed}");
    eprintln!(
        "jdkhelper self-test: {passed} checks passed on {} {} in {:.1} s",
        tool.hello()
            .get("vendor")
            .and_then(JsonValue::as_string)
            .unwrap_or_default(),
        tool.jdk().version,
        start.elapsed().as_secs_f64()
    );
}

#[test]
fn the_client_runs_the_real_helper() {
    let Some(tool) = jdkhelper_or_skip("the_client_runs_the_real_helper") else {
        return;
    };
    let h = client(tool, 33);
    // The identity is the running JDK's.
    assert_eq!(
        Some(h.identity().vendor.to_string()),
        tool.hello().get("vendor").and_then(JsonValue::as_string)
    );
    assert_eq!(
        Some(h.identity().version.to_string()),
        tool.hello().get("jdk").and_then(JsonValue::as_string)
    );
    // NIST SP 800-38A F.2.2: CBC-AES128.Decrypt, block 1.
    let key = object(
        "Ljavax/crypto/spec/SecretKeySpec;",
        vec![(
            "Ljavax/crypto/spec/SecretKeySpec;",
            "<init>",
            "([BLjava/lang/String;)V",
            vec![
                bytes("2b7e151628aed2a6abf7158809cf4f3c"),
                WireValue::string("AES"),
            ],
        )],
    );
    let iv = object(
        "Ljavax/crypto/spec/IvParameterSpec;",
        vec![(
            "Ljavax/crypto/spec/IvParameterSpec;",
            "<init>",
            "([B)V",
            vec![bytes("000102030405060708090a0b0c0d0e0f")],
        )],
    );
    let cipher = |mode: i32| {
        object(
            "Ljavax/crypto/Cipher;",
            vec![
                (
                    "Ljavax/crypto/Cipher;",
                    "getInstance",
                    "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                    vec![WireValue::string("AES/CBC/NoPadding")],
                ),
                (
                    "Ljavax/crypto/Cipher;",
                    "init",
                    "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                    vec![WireValue::Int(mode), key.clone(), iv.clone()],
                ),
            ],
        )
    };
    let do_final = ("Ljavax/crypto/Cipher;", "doFinal", "([B)[B");
    let plain = call(
        &h,
        do_final,
        Some(cipher(2)),
        vec![bytes("7649abac8119b246cee98e9b12e9197d")],
    );
    assert_eq!(
        plain,
        JdkReply::Value(bytes("6bc1bee22e409f96e93d7e117393172a"))
    );
    let enc = call(
        &h,
        do_final,
        Some(cipher(1)),
        vec![bytes("7649abac8119b246cee98e9b12e9197d")],
    );
    assert!(refused(&enc, "DECRYPT_MODE"), "{enc:?}");
    // BigInteger: a sum as a canonical recipe; hashCode refused.
    let big = |n: i64| {
        object(
            "Ljava/math/BigInteger;",
            vec![(
                "Ljava/math/BigInteger;",
                "valueOf",
                "(J)Ljava/math/BigInteger;",
                vec![WireValue::Long(n)],
            )],
        )
    };
    let sum = call(
        &h,
        (
            "Ljava/math/BigInteger;",
            "add",
            "(Ljava/math/BigInteger;)Ljava/math/BigInteger;",
        ),
        Some(big(i64::MAX)),
        vec![big(1)],
    );
    assert_eq!(
        sum,
        JdkReply::Value(object(
            "Ljava/math/BigInteger;",
            vec![(
                "Ljava/math/BigInteger;",
                "<init>",
                "([B)V",
                vec![bytes("008000000000000000")]
            )]
        ))
    );
    let hash = call(
        &h,
        ("Ljava/math/BigInteger;", "hashCode", "()I"),
        Some(big(5)),
        vec![],
    );
    assert!(refused(&hash, "P14"), "{hash:?}");
    // Lone surrogates cross both ways: strip() keeps them.
    let units: Vec<u16> = vec![0x20, 0xdc01, 0x78, 0xd802, 0x20];
    let stripped = call(
        &h,
        ("Ljava/lang/String;", "strip", "()Ljava/lang/String;"),
        Some(WireValue::String(units.into())),
        vec![],
    );
    assert_eq!(
        stripped,
        JdkReply::Value(WireValue::String(vec![0xdc01, 0x78, 0xd802].into()))
    );
    // A Unicode list: Georgian U+10D0 changed category in 11.0.
    let r = call(
        &h,
        ("Ljava/lang/Character;", "isLetter", "(I)Z"),
        None,
        vec![WireValue::Int(0x10d0)],
    );
    assert!(refused(&r, "changed"), "{r:?}");
    let r = call(
        &h,
        ("Ljava/lang/Character;", "isLetter", "(I)Z"),
        None,
        vec![WireValue::Int(0x416)],
    );
    assert_eq!(r, JdkReply::Value(WireValue::Boolean(true)));
    // StrictMath: fdlibm's sin(1.0); a canonical NaN.
    let r = call(
        &h,
        ("Ljava/lang/StrictMath;", "sin", "(D)D"),
        None,
        vec![WireValue::Double(1.0f64.to_bits())],
    );
    assert_eq!(r, JdkReply::Value(WireValue::Double(0x3FEA_ED54_8F09_0CEE)));
    // A member outside the whitelist.
    let r = call(
        &h,
        ("Ljava/lang/System;", "exit", "(I)V"),
        None,
        vec![WireValue::Int(0)],
    );
    assert!(refused(&r, "not on the helper's whitelist"), "{r:?}");
    let s = h.stats();
    assert_eq!(s.spawns, 1, "{s:?}");
    assert!(h.failure().is_none());
}

fn string_call(
    h: &JdkHelper,
    name: &str,
    descriptor: &str,
    receiver: &str,
    args: &[&str],
) -> JdkReply {
    call(
        h,
        ("Ljava/lang/String;", name, descriptor),
        Some(WireValue::string(receiver)),
        args.iter().map(|a| WireValue::string(a)).collect(),
    )
}

/// The regex calls the reviews found unbounded (`docs/DEOBF.md` §3.3, §3.4): each is refused
/// at once, the helper never restarts, and the longest input a simple pattern may take is
/// answered.
#[test]
fn regex_calls_past_the_engines_bounds_are_refused() {
    let Some(tool) = jdkhelper_or_skip("regex_calls_past_the_engines_bounds_are_refused") else {
        return;
    };
    let h = client(tool, 21);
    let matches = |input: &str, regex: &str| {
        string_call(&h, "matches", "(Ljava/lang/String;)Z", input, &[regex])
    };
    let split = |input: &str, regex: &str| {
        string_call(
            &h,
            "split",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            input,
            &[regex],
        )
    };
    let started = Instant::now();
    let long_a = "a".repeat(65_536);
    // Group nesting that overflowed OpenJDK's recursion over the longest input.
    let nested = format!("(?:{}a|b{})*", "(?:".repeat(70), ")".repeat(70));
    let r = matches(&long_a, &nested);
    assert!(refused(&r, "nesting deeper than 16"), "{r:?}");
    let deep_split = format!("({}a|b{})+,", "(".repeat(98), ")".repeat(98));
    let r = split(&long_a, &deep_split);
    assert!(refused(&r, "subset"), "{r:?}");
    let within = format!("(?:{}a|b{})*", "(?:".repeat(15), ")".repeat(15));
    let r = matches(&long_a, &within);
    assert!(refused(&r, "OpenJDK's stack"), "{r:?}");
    // Loops over an empty match: no reads in OpenJDK (a hang past the deadline), no end in ICU.
    let empty_loops = "(?:(?:(?:(?:){1000}){1000}){1000}){1000}b";
    let r = string_call(
        &h,
        "replaceAll",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        &long_a,
        &[empty_loops, "x"],
    );
    assert!(refused(&r, "empty string"), "{r:?}");
    let r = matches("", "(?:(?:(?:(?:){1000}){1000}){1000}){1000}");
    assert!(refused(&r, "empty string"), "{r:?}");
    let r = matches("", "(?:(?:(?:^){1000}){1000}){1000}");
    assert!(refused(&r, "subset"), "{r:?}");
    let r = string_call(
        &h,
        "replaceAll",
        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        "xb",
        &["x(?:a?)*?y", "z"],
    );
    assert!(refused(&r, "empty string"), "{r:?}");
    // Two empty alternatives double the paths without a read.
    let doubling = format!("{}b", "(?:|)".repeat(40));
    let r = matches("", &doubling);
    assert!(refused(&r, "second alternative"), "{r:?}");
    // ICU reads `[:digit:]` as a POSIX class.
    let r = matches("5", "[:digit:]");
    assert!(refused(&r, "in a class"), "{r:?}");
    // Nested captures whose backtrack frames overflow ICU's stack over a long input.
    let captures = format!("{}b{}*c", "(".repeat(10), ")".repeat(10));
    let r = matches(&format!("{}c", "b".repeat(65_535)), &captures);
    assert!(refused(&r, "stack"), "{r:?}");
    // The longest input a simple pattern may take is answered.
    let r = matches(&long_a, "(?:a|b)*");
    assert_eq!(r, JdkReply::Value(WireValue::Boolean(true)));
    let r = matches(&format!("{}c", "b".repeat(10_000)), &captures);
    assert_eq!(r, JdkReply::Value(WireValue::Boolean(true)));
    let s = h.stats();
    assert_eq!(s.spawns, 1, "{s:?}");
    assert!(h.failure().is_none());
    // Each was refused from the pattern's shape, not after a timeout.
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
}

/// A recipe the helper would read whole before its 4096-step cap applies, and which would
/// then run its fixed heap out, is refused by the client without the helper.
#[test]
fn requests_past_the_helpers_caps_never_reach_it() {
    let Some(tool) = jdkhelper_or_skip("requests_past_the_helpers_caps_never_reach_it") else {
        return;
    };
    let h = client(tool, 21);
    let mac = |updates: usize| {
        let mut steps = vec![
            (
                "Ljavax/crypto/Mac;",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Mac;",
                vec![WireValue::string("HmacSHA1")],
            ),
            (
                "Ljavax/crypto/Mac;",
                "init",
                "(Ljava/security/Key;)V",
                vec![object(
                    "Ljavax/crypto/spec/SecretKeySpec;",
                    vec![(
                        "Ljavax/crypto/spec/SecretKeySpec;",
                        "<init>",
                        "([BLjava/lang/String;)V",
                        vec![bytes("4a656665"), WireValue::string("HmacSHA1")],
                    )],
                )],
            ),
        ];
        steps.extend((0..updates).map(|_| {
            (
                "Ljavax/crypto/Mac;",
                "update",
                "(B)V",
                vec![WireValue::Byte(1)],
            )
        }));
        object("Ljavax/crypto/Mac;", steps)
    };
    let do_final = ("Ljavax/crypto/Mac;", "doFinal", "()[B");
    // Within the cap: the helper answers. The key's recipe counts too.
    let r = call(&h, do_final, Some(mac(MAX_RECIPE_STEPS - 3)), vec![]);
    assert!(matches!(r, JdkReply::Value(_)), "{r:?}");
    let before = h.stats().exchanges;
    for updates in [MAX_RECIPE_STEPS - 2, 1_800_000] {
        let started = Instant::now();
        let r = call(&h, do_final, Some(mac(updates)), vec![]);
        assert!(refused(&r, "more than 4096 recipe steps"), "{r:?}");
        assert!(started.elapsed() < Duration::from_secs(60));
    }
    let s = h.stats();
    assert_eq!(s.exchanges, before, "{s:?}");
    assert_eq!(s.spawns, 1, "{s:?}");
}

/// The variable that marks the child run of [`the_helper_ignores_the_jvm_option_variables`]:
/// the helper's class directory, with its `java` in [`OPTIONS_CHILD_JAVA`].
const OPTIONS_CHILD: &str = "DEXRS_TEST_JVM_OPTIONS_CHILD";
/// See [`OPTIONS_CHILD`].
const OPTIONS_CHILD_JAVA: &str = "DEXRS_TEST_JVM_OPTIONS_JAVA";

/// `JAVA_TOOL_OPTIONS`, `JDK_JAVA_OPTIONS` and `_JAVA_OPTIONS` in the user's environment
/// neither shrink the helper's fixed heap nor write into its frame stream: this test runs
/// itself again with them set, and the child sends a 64 MiB frame that a 64 MiB heap could not
/// read.
#[test]
fn the_helper_ignores_the_jvm_option_variables() {
    if let (Some(classes), Some(java)) = (
        std::env::var_os(OPTIONS_CHILD),
        std::env::var_os(OPTIONS_CHILD_JAVA),
    ) {
        assert_eq!(
            std::env::var("_JAVA_OPTIONS").as_deref(),
            Ok("-Xmx64m -XX:+PrintCommandLineFlags")
        );
        let jdk = HelperJdk {
            java: java.into(),
            javac: PathBuf::new(),
            version_text: String::new(),
            feature: 0,
        };
        let launch = launch_for(&jdk, Path::new(&classes));
        let h =
            JdkHelper::start(HelperOptions::new(launch, ApiRange { min: 21, max: 37 })).unwrap();
        let longs: Vec<i64> = (0..1_i64 << 22).map(|i| 1_000_000_000_000 + i).collect();
        let r = call(
            &h,
            ("Ljava/lang/StrictMath;", "sin", "(D)D"),
            None,
            vec![WireValue::Array(WireArray::Long(longs))],
        );
        assert!(refused(&r, "where D is declared"), "{r:?}");
        let s = h.stats();
        assert_eq!(s.spawns, 1, "{s:?}");
        return;
    }
    let Some(tool) = jdkhelper_or_skip("the_helper_ignores_the_jvm_option_variables") else {
        return;
    };
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "the_helper_ignores_the_jvm_option_variables",
            "--nocapture",
        ])
        .env(OPTIONS_CHILD, tool.classes())
        .env(OPTIONS_CHILD_JAVA, &tool.jdk().java)
        .env("JAVA_TOOL_OPTIONS", "-Xlog:gc")
        .env("JDK_JAVA_OPTIONS", "-XX:+PrintCommandLineFlags")
        .env("_JAVA_OPTIONS", "-Xmx64m -XX:+PrintCommandLineFlags")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 passed"), "{text}");
}

/// `tools/jdkhelper/gen/icu_regex_check.sh`: the regex subset and bounds against ICU4C, the
/// engine under libcore's `java.util.regex` (`docs/DEOBF.md` §3.6, P9). Skips without a C
/// compiler or ICU4C's development files.
#[test]
fn jdkhelper_regex_agrees_with_icu() {
    let Some(tool) = jdkhelper_or_skip("jdkhelper_regex_agrees_with_icu") else {
        return;
    };
    let have = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !have("cc", &["--version"]) || !have("pkg-config", &["--exists", "icu-i18n", "icu-uc"]) {
        eprintln!(
            "skipping jdkhelper_regex_agrees_with_icu: no cc or no ICU4C (pkg-config icu-i18n icu-uc)"
        );
        return;
    }
    let scratch = ScratchDir::new("dexrs-jdkhelper-icu");
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/jdkhelper/gen/icu_regex_check.sh");
    // The script's javac and java are the test kit's JDK, as for every other helper test.
    let bin = tool.jdk().java.parent().unwrap().to_path_buf();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let out = Command::new("bash")
        .arg(&script)
        .env("PATH", path)
        .args(["20000", "1"])
        .arg(scratch.join("work"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let report =
        JsonValue::parse(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}{stderr}"));
    let count = |k: &str| report.get(k).and_then(JsonValue::as_u64).unwrap_or(0);
    assert_eq!(count("differences"), 0, "{}", report.to_pretty());
    assert!(out.status.success(), "{stderr}");
    assert!(count("compared") > 10_000, "{}", report.to_pretty());
    assert!(count("deep") > 50, "{}", report.to_pretty());
    eprintln!(
        "jdkhelper regex against ICU4C: {} cases compared ({} deep), 0 differences",
        count("compared"),
        count("deep")
    );
}

/// Runs the dexrs binary with `XDG_CACHE_HOME` set to `cache`.
fn dexrs(args: &[&str], cache: &Path) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_dexrs"))
        .args(args)
        .env("XDG_CACHE_HOME", cache)
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The `jdk_helper` member of an export's `report.json`.
fn jdk_helper(out: &Path) -> JsonValue {
    let report = std::fs::read_to_string(out.join("report.json")).unwrap();
    let v = JsonValue::parse(&report).unwrap();
    v.get("hooks")
        .and_then(|h| h.get("jdk_helper"))
        .or_else(|| v.get("jdk_helper"))
        .cloned()
        .unwrap_or_else(|| panic!("no jdk_helper in {report}"))
}

/// The build directories under `cache/dexrs/jdkhelper`.
fn builds(cache: &Path) -> Vec<PathBuf> {
    let dir = cache.join("dexrs").join("jdkhelper");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn the_binary_builds_starts_and_records_the_helper() {
    let Some(tool) = jdkhelper_or_skip("the_binary_builds_starts_and_records_the_helper") else {
        return;
    };
    let scratch = ScratchDir::new("dexrs-jdkhelper-binary");
    let cache = scratch.join("cache");
    let dex = fixtures_dir().join("java-arith.dex");
    let dex = dex.to_str().unwrap();
    let home = tool.jdk().java.parent().unwrap().parent().unwrap();
    let out = scratch.join("with");
    let (code, _, err) = dexrs(
        &[
            "export",
            dex,
            "-o",
            out.to_str().unwrap(),
            "--plugins",
            "string-decrypt",
            "--jdk",
            home.to_str().unwrap(),
        ],
        &cache,
    );
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no JVM helper"), "{err}");
    let helper = jdk_helper(&out);
    assert_eq!(
        helper.get("version").and_then(JsonValue::as_string),
        tool.hello().get("jdk").and_then(JsonValue::as_string),
        "{}",
        helper.to_json()
    );
    assert_eq!(
        helper.get("vendor").and_then(JsonValue::as_string),
        tool.hello().get("vendor").and_then(JsonValue::as_string)
    );
    // One build in the cache, named by the digest of the sources and the JDK.
    let jdk = locate_jdk(&JdkChoice::Jdk(home.to_path_buf())).unwrap();
    assert_eq!(
        builds(&cache),
        [cache.join("dexrs/jdkhelper").join(build_digest(&jdk))]
    );
    let built = builds(&cache)[0].join("classes/jdkhelper/Main.class");
    let stamp = std::fs::metadata(&built).unwrap().modified().unwrap();
    // A second run reuses it.
    let again = scratch.join("again");
    let (code, _, err) = dexrs(
        &[
            "decompile",
            dex,
            "--plugins",
            "string-decrypt",
            "--jdk",
            tool.jdk().java.to_str().unwrap(),
            "--class",
            "fx.java.arith.Arith",
        ],
        &cache,
    );
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no JVM helper"), "{err}");
    assert_eq!(
        std::fs::metadata(&built).unwrap().modified().unwrap(),
        stamp
    );
    assert_eq!(builds(&cache).len(), 1);
    let _ = again;
    // --no-jdk-helper: no helper, and report.json says so.
    let off = scratch.join("off");
    let (code, _, err) = dexrs(
        &[
            "export",
            dex,
            "-o",
            off.to_str().unwrap(),
            "--plugins",
            "string-decrypt",
            "--no-jdk-helper",
        ],
        &cache,
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    assert!(jdk_helper(&off).is_null());
    // A JDK that is not there: no helper, the reason on standard error, the run goes on.
    let missing = scratch.join("missing");
    let (code, _, err) = dexrs(
        &[
            "export",
            dex,
            "-o",
            missing.to_str().unwrap(),
            "--plugins",
            "string-decrypt",
            "--jdk",
            "/nonexistent/jdk",
        ],
        &cache,
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("dexrs: jdkhelper: no JVM helper (no java at /nonexistent/jdk"),
        "{err}"
    );
    assert!(jdk_helper(&missing).is_null());
    // Without string-decrypt there is no helper and no hooks record at all.
    let plain = scratch.join("plain");
    let (code, _, err) = dexrs(
        &[
            "export",
            dex,
            "-o",
            plain.to_str().unwrap(),
            "--jdk",
            "/nonexistent/jdk",
        ],
        &cache,
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    let report = std::fs::read_to_string(plain.join("report.json")).unwrap();
    assert!(!report.contains("jdk_helper"), "{report}");
    // Without --jdk: $JAVACHECK_JAVA_HOME before PATH (docs/DECOMPILE.md §12), here with no
    // java on PATH at all.
    let empty = scratch.join("empty-path");
    std::fs::create_dir_all(&empty).unwrap();
    let by_home = scratch.join("by-home");
    let run_without_jdk = |out: &Path, home: &Path| {
        let o = Command::new(env!("CARGO_BIN_EXE_dexrs"))
            .args([
                "export",
                dex,
                "-o",
                out.to_str().unwrap(),
                "--plugins",
                "string-decrypt",
            ])
            .env("XDG_CACHE_HOME", &cache)
            .env("PATH", &empty)
            .env("JAVACHECK_JAVA_HOME", home)
            .output()
            .unwrap();
        (
            o.status.code().unwrap(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let (code, err) = run_without_jdk(&by_home, home);
    assert_eq!(code, 0, "{err}");
    assert!(!err.contains("no JVM helper"), "{err}");
    assert_eq!(
        jdk_helper(&by_home)
            .get("version")
            .and_then(JsonValue::as_string),
        tool.hello().get("jdk").and_then(JsonValue::as_string)
    );
    let by_bad_home = scratch.join("by-bad-home");
    let (code, err) = run_without_jdk(&by_bad_home, Path::new("/nonexistent/jdk"));
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("($JAVACHECK_JAVA_HOME)"), "{err}");
    assert!(jdk_helper(&by_bad_home).is_null());
}
