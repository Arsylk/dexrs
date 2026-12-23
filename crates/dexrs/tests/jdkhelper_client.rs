//! The JVM helper client of `docs/DEOBF.md` §3.4 against a fake helper (`docs/TESTING.md`,
//! plugin phase oracles): a child that crashes, hangs, sends a malformed frame or an
//! oversized length, or fails the handshake. Restarts, the three retries, the fatal failure and
//! the answer every later request gets, the per-run cache, the frame limit and the log.
//!
//! The test binary is its own fake: started with `DEXRS_FAKE_JDKHELPER=<mode>` it speaks the
//! helper's protocol on its standard input and output, and a call's member name picks what it
//! does. The binary has no libtest harness (`harness = false`), since libtest writes to
//! standard output, which is the fake's frame stream; `main` runs the tests itself, one after
//! the other, and takes substrings of test names as filters. No JDK is needed.

// Tests assert on processes they ran themselves; unwrap and panic are the intended failure mode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dexrs::jdkhelper::{
    ApiRange, HelperLaunch, HelperLog, HelperOptions, HelperStats, JdkHelper, MAX_RECIPE_STEPS,
    MAX_REQUEST_ELEMENTS, MAX_REQUEST_VALUES, MAX_VALUE_ELEMENTS, NoHelper,
};
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    BuildStep, JdkOracle, JdkReply, JdkRequest, MemberRef, SessionCall, SessionReply, SessionValue,
    WireArray, WireValue,
};

/// The environment variable that turns the test binary into the fake helper.
const MODE: &str = "DEXRS_FAKE_JDKHELPER";
/// A file the fake counts its `flaky` calls in.
const STATE: &str = "DEXRS_FAKE_STATE";
/// A directory the fake writes its process id into.
const PIDS: &str = "DEXRS_FAKE_PIDS";
/// The environment variable that runs the test binary as a client whose own environment holds
/// the JVM option variables ([`the_jvm_option_variables_never_reach_the_helper`]).
const CLIENT_CHILD: &str = "DEXRS_FAKE_CLIENT_CHILD";
/// The variables a JVM reads options from.
const JVM_OPTIONS: [&str; 3] = ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"];

fn main() {
    if let Ok(mode) = std::env::var(MODE) {
        fake::run(&mode);
        return;
    }
    if std::env::var_os(CLIENT_CHILD).is_some() {
        client_child();
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tests: &[(&str, fn())] = &[
        (
            "the_handshake_names_the_jdk_and_logs_standard_error",
            the_handshake_names_the_jdk_and_logs_standard_error,
        ),
        (
            "replies_are_cached_for_the_run_and_charge_alike",
            replies_are_cached_for_the_run_and_charge_alike,
        ),
        (
            "a_crash_is_retried_three_times_then_every_later_request_fails",
            a_crash_is_retried_three_times_then_every_later_request_fails,
        ),
        (
            "a_hang_meets_the_deadline_on_every_attempt",
            a_hang_meets_the_deadline_on_every_attempt,
        ),
        (
            "malformed_and_oversized_frames_are_infrastructure_failures",
            malformed_and_oversized_frames_are_infrastructure_failures,
        ),
        (
            "a_restarted_helper_answers_and_the_run_goes_on",
            a_restarted_helper_answers_and_the_run_goes_on,
        ),
        (
            "failed_handshakes_leave_the_run_without_a_helper",
            failed_handshakes_leave_the_run_without_a_helper,
        ),
        (
            "refusals_are_replies_and_bad_requests_never_reach_the_helper",
            refusals_are_replies_and_bad_requests_never_reach_the_helper,
        ),
        (
            "the_frame_limit_holds_both_ways",
            the_frame_limit_holds_both_ways,
        ),
        (
            "concurrent_callers_get_their_own_answers",
            concurrent_callers_get_their_own_answers,
        ),
        (
            "dropping_the_client_kills_the_helper",
            dropping_the_client_kills_the_helper,
        ),
        (
            "requests_past_the_helpers_caps_never_reach_it",
            requests_past_the_helpers_caps_never_reach_it,
        ),
        (
            "the_jvm_option_variables_never_reach_the_helper",
            the_jvm_option_variables_never_reach_the_helper,
        ),
        (
            "session_calls_are_never_cached_and_never_retried_after_crash",
            session_calls_are_never_cached_and_never_retried_after_crash,
        ),
        (
            "monotonic_session_tokens_prevent_cross_restart_collision_and_fail_closed",
            monotonic_session_tokens_prevent_cross_restart_collision_and_fail_closed,
        ),
        (
            "open_session_transparently_recovers_from_idle_child_crash",
            open_session_transparently_recovers_from_idle_child_crash,
        ),
    ];
    // libtest's listing, as cargo-nextest reads it: `--list --format terse` names every test,
    // and the same with `--ignored` names none, since none is ignored.
    if args.iter().any(|a| a == "--list") {
        if !args.iter().any(|a| a == "--ignored") {
            for (name, _) in tests {
                println!("{name}: test");
            }
        }
        return;
    }
    // libtest's flags and their values are not filters. `--exact` matches names exactly, else
    // a filter (or a `--skip` value) matches the names that contain it. `--ignored` runs the
    // ignored tests, and there are none.
    let mut filters: Vec<&String> = Vec::new();
    let mut skips: Vec<&String> = Vec::new();
    let mut args_left = args.iter();
    while let Some(a) = args_left.next() {
        if a == "--skip" {
            skips.extend(args_left.next());
        } else if a == "--format" || a == "--test-threads" || a == "--color" {
            args_left.next();
        } else if !a.starts_with('-') {
            filters.push(a);
        }
    }
    let exact = args.iter().any(|a| a == "--exact");
    let ignored_only = args.iter().any(|a| a == "--ignored");
    let matches = |name: &str, f: &str| if exact { name == f } else { name.contains(f) };
    let chosen: Vec<&(&str, fn())> = tests
        .iter()
        .filter(|_| !ignored_only)
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| matches(name, f)))
        .filter(|(name, _)| !skips.iter().any(|f| matches(name, f)))
        .collect();
    // cargo-nextest runs one test per process and names it: when nothing here has that
    // name, the test did not run, which must not read as a pass. (Under cargo test a filter
    // meant for another binary matches nothing here, and libtest passes that.)
    if chosen.is_empty()
        && !filters.is_empty()
        && !ignored_only
        && std::env::var_os("NEXTEST").is_some()
    {
        println!("no test of this harness matches {filters:?} (exact: {exact})");
        std::process::exit(101);
    }
    println!("\nrunning {} tests", chosen.len());
    let mut failed = Vec::new();
    for (name, test) in chosen.iter().copied() {
        let start = Instant::now();
        let ok = std::panic::catch_unwind(test).is_ok();
        println!(
            "test {name} ... {} ({:.1} s)",
            if ok { "ok" } else { "FAILED" },
            start.elapsed().as_secs_f64()
        );
        if !ok {
            failed.push(*name);
        }
    }
    println!(
        "\ntest result: {}. {} passed; {} failed",
        if failed.is_empty() { "ok" } else { "FAILED" },
        chosen.len() - failed.len(),
        failed.len()
    );
    if !failed.is_empty() {
        for name in &failed {
            println!("    {name}");
        }
        std::process::exit(101);
    }
}

// -------------------------------------------------------------------------------------------
// The client side

/// A scratch directory for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dexrs-fake-jdkhelper-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The options that start the fake in `mode`, with a log that collects its lines.
fn options(mode: &str, scratch: &Scratch) -> (HelperOptions, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log: HelperLog = Arc::new(move |l: &str| sink.lock().unwrap().push(l.to_owned()));
    let launch = HelperLaunch {
        program: std::env::current_exe().unwrap(),
        args: Vec::new(),
        env: vec![
            (MODE.into(), mode.into()),
            (STATE.into(), scratch.0.join("state").into_os_string()),
            (PIDS.into(), scratch.0.clone().into_os_string()),
        ],
    };
    let mut opts = HelperOptions::new(launch, ApiRange { min: 21, max: 37 });
    opts.deadline = Duration::from_secs(20);
    opts.log = log;
    (opts, lines)
}

fn start(mode: &str, scratch: &Scratch) -> (JdkHelper, Arc<Mutex<Vec<String>>>) {
    let (opts, lines) = options(mode, scratch);
    (JdkHelper::start(opts).unwrap(), lines)
}

/// A request of member `name` with one int argument.
fn request(name: &str, arg: i32) -> JdkRequest {
    JdkRequest {
        member: MemberRef::new("Ljava/lang/StrictMath;", name, "(I)I"),
        receiver: None,
        args: vec![WireValue::Int(arg)],
    }
}

fn stats(h: &JdkHelper) -> HelperStats {
    h.stats()
}

fn the_handshake_names_the_jdk_and_logs_standard_error() {
    let scratch = Scratch::new("hello");
    let (h, lines) = start("good", &scratch);
    assert_eq!(h.identity().vendor.as_ref(), "Fake Vendor");
    assert_eq!(h.identity().version.as_ref(), "17.0.99");
    assert_eq!(
        stats(&h),
        HelperStats {
            calls: 0,
            cache_hits: 0,
            exchanges: 0,
            spawns: 1
        }
    );
    // The fake writes a line to standard error when it starts; the client drains it into the
    // log on a thread of its own.
    let deadline = Instant::now() + Duration::from_secs(20);
    while !lines
        .lock()
        .unwrap()
        .iter()
        .any(|l| l == "fake helper started (good)")
    {
        assert!(Instant::now() < deadline, "{:?}", lines.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
    let r = h.call(&request("stderr", 1)).unwrap();
    assert_eq!(r, JdkReply::Value(WireValue::Int(1)));
    let deadline = Instant::now() + Duration::from_secs(20);
    while lines
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("noise "))
        .count()
        < 3
    {
        assert!(Instant::now() < deadline, "{:?}", lines.lock().unwrap());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn replies_are_cached_for_the_run_and_charge_alike() {
    let scratch = Scratch::new("cache");
    let (h, _) = start("good", &scratch);
    let req = request("echo", 42);
    let first = h.call(&req).unwrap();
    assert_eq!(first, JdkReply::Value(WireValue::Int(42)));
    let second = h.call(&req).unwrap();
    assert_eq!(second, first);
    assert_eq!(req.fuel(&first), req.fuel(&second));
    let s = stats(&h);
    assert_eq!((s.calls, s.cache_hits, s.exchanges), (2, 1, 1), "{s:?}");
    // Another request is another exchange.
    assert_eq!(
        h.call(&request("echo", 7)).unwrap(),
        JdkReply::Value(WireValue::Int(7))
    );
    assert_eq!(stats(&h).exchanges, 2);
}

fn a_crash_is_retried_three_times_then_every_later_request_fails() {
    let scratch = Scratch::new("crash");
    let (h, lines) = start("good", &scratch);
    let cached = request("echo", 1);
    h.call(&cached).unwrap();
    let f = h.call(&request("crash", 0)).unwrap_err();
    assert!(
        f.message().contains("after 3 restarts") && f.message().contains("exited"),
        "{f}"
    );
    let s = stats(&h);
    // One send and three resends, each resend to a restarted helper.
    assert_eq!((s.exchanges, s.spawns), (1 + 4, 1 + 3), "{s:?}");
    assert_eq!(h.failure(), Some(f.clone()));
    // Every later request that the cache cannot answer gets the same failure, without the
    // helper; a cached reply is still an answer.
    for n in 0..3 {
        assert_eq!(h.call(&request("echo", 100 + n)).unwrap_err(), f);
    }
    assert_eq!(h.call(&cached).unwrap(), JdkReply::Value(WireValue::Int(1)));
    let after = stats(&h);
    assert_eq!((after.exchanges, after.spawns), (s.exchanges, s.spawns));
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("giving up: ")),
        "{:?}",
        lines.lock().unwrap()
    );
}

fn a_hang_meets_the_deadline_on_every_attempt() {
    let scratch = Scratch::new("hang");
    let (mut opts, _) = options("good", &scratch);
    opts.deadline = Duration::from_millis(400);
    let h = JdkHelper::start(opts).unwrap();
    let started = Instant::now();
    let f = h.call(&request("hang", 0)).unwrap_err();
    let took = started.elapsed();
    assert!(f.message().contains("no reply within 0.4 s"), "{f}");
    let s = stats(&h);
    assert_eq!((s.exchanges, s.spawns), (4, 4), "{s:?}");
    // Four deadlines, plus four handshakes of a process that starts quickly.
    assert!(took >= Duration::from_millis(1600), "{took:?}");
    assert!(took < Duration::from_secs(60), "{took:?}");
}

fn malformed_and_oversized_frames_are_infrastructure_failures() {
    for (member, want) in [
        ("garbage", "malformed frame"),
        ("oversized", "over the limit of 268435456 bytes"),
        ("wrongid", "answers frame"),
        ("truncated", "inside a frame"),
        ("noreply", "malformed reply"),
    ] {
        let scratch = Scratch::new(member);
        let (h, _) = start("good", &scratch);
        let started = Instant::now();
        let f = h.call(&request(member, 0)).unwrap_err();
        assert!(f.message().contains(want), "{member}: {f}");
        let s = stats(&h);
        assert_eq!((s.exchanges, s.spawns), (4, 4), "{member}: {s:?}");
        // An oversized count is refused from its four bytes, not by reading 4 GiB.
        assert!(started.elapsed() < Duration::from_secs(60), "{member}");
        assert_eq!(h.call(&request("echo", 3)).unwrap_err(), f);
    }
}

fn a_restarted_helper_answers_and_the_run_goes_on() {
    let scratch = Scratch::new("flaky");
    let (h, _) = start("good", &scratch);
    // The fake crashes on its first `flaky` call (it counts them in the state file) and
    // answers the second, which goes to a restarted helper.
    let r = h.call(&request("flaky", 5)).unwrap();
    assert_eq!(r, JdkReply::Value(WireValue::Int(5)));
    let s = stats(&h);
    assert_eq!((s.exchanges, s.spawns), (2, 2), "{s:?}");
    assert_eq!(h.failure(), None);
    assert_eq!(
        h.call(&request("echo", 6)).unwrap(),
        JdkReply::Value(WireValue::Int(6))
    );
}

fn failed_handshakes_leave_the_run_without_a_helper() {
    for (mode, want) in [
        ("bad-version", "helper version"),
        ("bad-protocol", "protocol"),
        ("not-the-helper", "not the dexrs JVM helper"),
        (
            "selftest-fail",
            "self-test: 3 checks passed, failed: broken check",
        ),
        ("die-at-hello", "exited"),
        ("hang-at-hello", "no reply within"),
    ] {
        let scratch = Scratch::new(mode);
        let (mut opts, _) = options(mode, &scratch);
        opts.deadline = Duration::from_millis(500);
        let e: NoHelper = JdkHelper::start(opts).unwrap_err();
        assert!(e.reason().contains(want), "{mode}: {e}");
    }
    // A program that does not exist.
    let scratch = Scratch::new("missing");
    let (mut opts, _) = options("good", &scratch);
    opts.launch.program = scratch.0.join("no-such-java");
    let e = JdkHelper::start(opts).unwrap_err();
    assert!(e.reason().starts_with("cannot start"), "{e}");
}

fn refusals_are_replies_and_bad_requests_never_reach_the_helper() {
    let scratch = Scratch::new("refuse");
    let (h, _) = start("good", &scratch);
    let req = request("refuse", 0);
    let r = h.call(&req).unwrap();
    assert_eq!(
        r,
        JdkReply::Refused {
            reason: "outside the fake's whitelist".into()
        }
    );
    let threw = h.call(&request("throw", 0)).unwrap();
    assert_eq!(
        threw,
        JdkReply::Threw {
            class: "Ljava/lang/ArithmeticException;".into()
        }
    );
    assert_eq!(h.call(&req).unwrap(), r);
    assert_eq!(stats(&h).exchanges, 2);
    // A request whose encoding would not decode is refused by the client.
    let bad = JdkRequest {
        member: MemberRef::new("Ljava/lang/StrictMath;", "a/b", "(I)I"),
        receiver: None,
        args: vec![WireValue::Int(1)],
    };
    let r = h.call(&bad).unwrap();
    assert!(
        matches!(&r, JdkReply::Refused { reason } if reason.starts_with("malformed request")),
        "{r:?}"
    );
    assert_eq!(stats(&h).exchanges, 2);
    assert_eq!(h.failure(), None);
}

fn the_frame_limit_holds_both_ways() {
    let scratch = Scratch::new("limit");
    let (mut opts, _) = options("good", &scratch);
    opts.max_frame = 4096;
    let h = JdkHelper::start(opts).unwrap();
    // A request too large for a frame is refused without the helper, the same way each run.
    let big = JdkRequest {
        member: MemberRef::new("Ljava/lang/StrictMath;", "echo", "(Ljava/lang/String;)I"),
        receiver: None,
        args: vec![WireValue::string(&"x".repeat(5000))],
    };
    let r = h.call(&big).unwrap();
    assert!(
        matches!(&r, JdkReply::Refused { reason } if reason.contains("does not fit")),
        "{r:?}"
    );
    assert_eq!(stats(&h).exchanges, 0);
    // A reply over the limit is a malformed frame.
    let f = h.call(&request("big", 5000)).unwrap_err();
    assert!(f.message().contains("over the limit of 4096 bytes"), "{f}");
}

fn concurrent_callers_get_their_own_answers() {
    let scratch = Scratch::new("threads");
    let (h, _) = start("good", &scratch);
    let h = Arc::new(h);
    let threads: Vec<_> = (0..8)
        .map(|t| {
            let h = h.clone();
            std::thread::spawn(move || {
                for i in 0..20 {
                    // Half the requests are shared between threads.
                    let n = if i % 2 == 0 { i } else { t * 100 + i };
                    let r = h.call(&request("echo", n)).unwrap();
                    assert_eq!(r, JdkReply::Value(WireValue::Int(n)));
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let s = stats(&h);
    // 10 shared requests and 8 x 10 own ones, each sent once.
    assert_eq!(s.exchanges, 10 + 80, "{s:?}");
    assert_eq!(s.calls, 160);
    assert_eq!(s.cache_hits, 160 - 90);
}

fn dropping_the_client_kills_the_helper() {
    let scratch = Scratch::new("drop");
    let (h, _) = start("good", &scratch);
    let pid: u32 = std::fs::read_to_string(scratch.0.join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));
    drop(h);
    assert!(!alive(pid), "the helper {pid} outlived its client");
}

/// A request of `steps` recipe steps in one object, or over `values` values.
fn digest_with_steps(steps: usize) -> JdkRequest {
    let digest = "Ljava/security/MessageDigest;";
    let build = (0..steps)
        .map(|_| BuildStep {
            member: MemberRef::new(digest, "update", "(B)V"),
            args: vec![WireValue::Byte(1)],
        })
        .collect();
    JdkRequest {
        member: MemberRef::new(digest, "digest", "()[B"),
        receiver: Some(WireValue::Object {
            ty: digest.into(),
            build,
        }),
        args: Vec::new(),
    }
}

fn requests_past_the_helpers_caps_never_reach_it() {
    let scratch = Scratch::new("caps");
    let (h, _) = start("good", &scratch);
    let past = [
        (digest_with_steps(MAX_RECIPE_STEPS + 1), "recipe steps"),
        (digest_with_steps(1_800_000), "recipe steps"),
        (
            JdkRequest {
                member: MemberRef::new("Ljava/lang/StrictMath;", "echo", "([B)I"),
                receiver: None,
                args: vec![WireValue::Array(WireArray::Byte(vec![
                    0;
                    MAX_VALUE_ELEMENTS
                        + 1
                ]))],
            },
            "2^24",
        ),
        (
            JdkRequest {
                member: MemberRef::new("Ljava/lang/StrictMath;", "echo", "([B)I"),
                receiver: None,
                args: vec![
                    WireValue::Array(WireArray::Byte(vec![0; MAX_VALUE_ELEMENTS]));
                    MAX_REQUEST_ELEMENTS / MAX_VALUE_ELEMENTS + 1
                ],
            },
            "elements in one request",
        ),
        (
            JdkRequest {
                member: MemberRef::new("Ljava/lang/StrictMath;", "echo", "(I)I"),
                receiver: None,
                args: vec![WireValue::Int(1); MAX_REQUEST_VALUES + 1],
            },
            "values in one request",
        ),
    ];
    for (req, want) in &past {
        let r = h.call(req).unwrap();
        assert!(
            matches!(&r, JdkReply::Refused { reason } if reason.contains(want)),
            "{want}: {r:?}"
        );
    }
    // None reached the helper or the cache, and the answer does not depend on the client's
    // state: after a failure it is the same refusal.
    assert_eq!(stats(&h).exchanges, 0);
    assert_eq!(stats(&h).cache_hits, 0);
    let ok = digest_with_steps(MAX_RECIPE_STEPS);
    assert!(
        matches!(h.call(&ok).unwrap(), JdkReply::Refused { reason } if reason.contains("unknown fake member"))
    );
    assert_eq!(stats(&h).exchanges, 1);
    h.call(&request("crash", 0)).unwrap_err();
    let (req, want) = &past[0];
    let r = h.call(req).unwrap();
    assert!(
        matches!(&r, JdkReply::Refused { reason } if reason.contains(want)),
        "{r:?}"
    );
}

/// Runs this binary as a client with the JVM option variables in its environment; the fake
/// it starts reports how many of them it sees.
fn the_jvm_option_variables_never_reach_the_helper() {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.env(CLIENT_CHILD, "1").env_remove(MODE);
    for name in JVM_OPTIONS {
        child.env(name, "-Xmx64m");
    }
    let out = child.output().unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "seen by the helper: 0"
    );
}

/// The client side of [`the_jvm_option_variables_never_reach_the_helper`].
fn client_child() {
    for name in JVM_OPTIONS {
        assert!(std::env::var_os(name).is_some(), "{name}");
    }
    let scratch = Scratch::new("jvm-options");
    let (h, _) = start("good", &scratch);
    let r = h.call(&request("jvm-options", 0)).unwrap();
    let JdkReply::Value(WireValue::Int(seen)) = r else {
        panic!("{r:?}");
    };
    println!("seen by the helper: {seen}");
}

fn session_call_req(name: &str, arg: i32) -> SessionCall {
    SessionCall {
        member: MemberRef::new("Ljava/lang/StrictMath;", name, "(I)I"),
        receiver: None,
        args: vec![SessionValue::Wire(WireValue::Int(arg))],
    }
}

fn session_calls_are_never_cached_and_never_retried_after_crash() {
    use dexrs_plugin::JdkSession;

    // 1. A v1-only helper (no session_protocol in hello) cleanly rejects open_session while v1 works.
    let scratch_v1 = Scratch::new("session-v1-only");
    let (h_v1, _) = start("v1-only", &scratch_v1);
    assert_eq!(h_v1.session_protocol(), None);
    let err = h_v1.open_session().unwrap_err();
    assert!(err.message().contains("session protocol 2"), "{err}");
    assert_eq!(
        JdkOracle::call(&h_v1, &request("echo", 9)).unwrap(),
        JdkReply::Value(WireValue::Int(9))
    );

    // 2. Identical session calls are NEVER cached in the v1 reply cache.
    let scratch = Scratch::new("session-v2");
    let (h, _) = start("good", &scratch);
    assert_eq!(h.session_protocol(), Some(2));
    let sid = h.open_session().unwrap();
    let req = session_call_req("echo", 42);
    assert_eq!(
        JdkSession::call(&h, sid, &req).unwrap(),
        SessionReply::Value(SessionValue::Wire(WireValue::Int(42)))
    );
    assert_eq!(
        JdkSession::call(&h, sid, &req).unwrap(),
        SessionReply::Value(SessionValue::Wire(WireValue::Int(42)))
    );
    let s = stats(&h);
    // 1 open + 2 calls, 0 cache hits.
    assert_eq!((s.exchanges, s.cache_hits, s.spawns), (3, 0, 1), "{s:?}");

    // 3. A crash inside session_call fails immediately with NO retry against a restarted helper.
    let crash_err = JdkSession::call(&h, sid, &session_call_req("crash", 0)).unwrap_err();
    assert!(crash_err.message().contains("exited"), "{crash_err}");
    let after_crash = stats(&h);
    assert_eq!(
        (after_crash.exchanges, after_crash.spawns),
        (4, 1),
        "{after_crash:?}"
    );
    // Calling the dead session again fails closed immediately without restarting or exchanging.
    let dead_err = JdkSession::call(&h, sid, &req).unwrap_err();
    assert!(dead_err.message().contains("closed session"), "{dead_err}");
    assert_eq!(stats(&h).exchanges, after_crash.exchanges);
    assert_eq!(stats(&h).spawns, after_crash.spawns);

    // 4. Opening a new session starts a fresh helper with a monotonic client token; if a v1 call
    // triggers a restart, the old token is rejected fail-closed without reaching the new helper.
    let sid2 = h.open_session().unwrap();
    assert!(
        sid2 > sid,
        "client session tokens must be monotonic: {sid} -> {sid2}"
    );
    assert_eq!(stats(&h).spawns, 2);
    // Trigger a v1 restart via `flaky` (crashes once, succeeds on restart).
    assert_eq!(
        JdkOracle::call(&h, &request("flaky", 7)).unwrap(),
        JdkReply::Value(WireValue::Int(7))
    );
    let before_stale = stats(&h);
    assert_eq!(before_stale.spawns, 3);
    let stale_err = JdkSession::call(&h, sid2, &req).unwrap_err();
    assert!(stale_err.message().contains("restarted"), "{stale_err}");
    assert_eq!(stats(&h).exchanges, before_stale.exchanges);
    // Closing a stale/removed session fails closed with zero exchanges.
    let stale_close = h.close_session(sid2).unwrap_err();
    assert!(
        stale_close.message().contains("closed session"),
        "{stale_close}"
    );
    assert_eq!(stats(&h).exchanges, before_stale.exchanges);
}

fn monotonic_session_tokens_prevent_cross_restart_collision_and_fail_closed() {
    use dexrs_plugin::JdkSession;

    let scratch = Scratch::new("session-tokens");
    let (h, _) = start("good", &scratch);
    let req = session_call_req("echo", 123);

    // Gen 1: JVM assigns remote_sid = 1; client issues token t1 = 1.
    let t1 = h.open_session().unwrap();
    assert_eq!(t1, 1);
    assert_eq!(
        JdkSession::call(&h, t1, &req).unwrap(),
        SessionReply::Value(SessionValue::Wire(WireValue::Int(123)))
    );

    // Force a helper restart to Gen 2 via flaky v1 call.
    assert_eq!(
        JdkOracle::call(&h, &request("flaky", 7)).unwrap(),
        JdkReply::Value(WireValue::Int(7))
    );
    assert_eq!(stats(&h).spawns, 2);

    // Gen 2: fresh JVM ALSO assigns remote_sid = 1, but client issues monotonic token t2 = 2.
    let t2 = h.open_session().unwrap();
    assert_eq!(t2, 2);
    assert_ne!(t1, t2);

    // Repeated calls on stale token t1 MUST fail closed every time with 0 exchanges (never collide with t2).
    let before = stats(&h);
    let err1 = JdkSession::call(&h, t1, &req).unwrap_err();
    assert!(err1.message().contains("restarted"), "{err1}");
    let err2 = JdkSession::call(&h, t1, &req).unwrap_err();
    assert!(err2.message().contains("closed session"), "{err2}");
    let err_close = h.close_session(t1).unwrap_err();
    assert!(
        err_close.message().contains("closed session"),
        "{err_close}"
    );
    // Unknown/forged token also fails closed with 0 exchanges.
    assert!(JdkSession::call(&h, 9999, &req).is_err());
    assert!(h.close_session(9999).is_err());
    assert_eq!(stats(&h).exchanges, before.exchanges);

    // Live session t2 (remote_sid = 1 on Gen 2) was NOT disrupted or closed by stale t1 calls.
    assert_eq!(
        JdkSession::call(&h, t2, &req).unwrap(),
        SessionReply::Value(SessionValue::Wire(WireValue::Int(123)))
    );
    h.close_session(t2).unwrap();
    // Subsequent calls/closes on closed t2 also fail closed with 0 exchanges.
    let after_close = stats(&h);
    assert!(JdkSession::call(&h, t2, &req).is_err());
    assert!(h.close_session(t2).is_err());
    assert_eq!(stats(&h).exchanges, after_close.exchanges);
}

fn open_session_transparently_recovers_from_idle_child_crash() {
    use dexrs_plugin::JdkSession;

    // 1. Idle child dies on the first session_open -> client transparently restarts ONCE and succeeds.
    let scratch = Scratch::new("session-idle-crash");
    let (h, _) = start("flaky-open", &scratch);
    assert_eq!(stats(&h).spawns, 1);
    let tok = h.open_session().unwrap();
    let s = stats(&h);
    assert_eq!((s.spawns, s.exchanges), (2, 2), "{s:?}");
    assert_eq!(
        JdkSession::call(&h, tok, &session_call_req("echo", 77)).unwrap(),
        SessionReply::Value(SessionValue::Wire(WireValue::Int(77)))
    );
    h.close_session(tok).unwrap();

    // 2. If the restarted child ALSO fails on session_open, retry is capped at ONCE (no infinite loop).
    let scratch2 = Scratch::new("session-always-die-open");
    let (h2, _) = start("always-die-open", &scratch2);
    let err = h2.open_session().unwrap_err();
    assert!(err.message().contains("exited"), "{err}");
    let s2 = stats(&h2);
    assert_eq!((s2.spawns, s2.exchanges), (2, 2), "{s2:?}");
}

#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

#[cfg(not(target_os = "linux"))]
fn alive(_pid: u32) -> bool {
    false
}

// -------------------------------------------------------------------------------------------
// The fake helper

mod fake {
    use super::{Duration, JsonValue, PIDS, PathBuf, Read, STATE, Write};

    fn read_frame(r: &mut impl Read) -> Option<Vec<u8>> {
        let mut head = [0u8; 4];
        r.read_exact(&mut head).ok()?;
        let mut buf = vec![0u8; u32::from_be_bytes(head) as usize];
        r.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    fn write_raw(w: &mut impl Write, bytes: &[u8]) {
        w.write_all(bytes).unwrap();
        w.flush().unwrap();
    }

    fn write_frame(w: &mut impl Write, text: &str) {
        let mut out = (text.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        write_raw(w, &out);
    }

    fn hang() -> ! {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }

    /// The protocol of `tools/jdkhelper` as the client sees it; `mode` breaks the handshake,
    /// and the member name of a call picks what the fake does with it.
    pub fn run(mode: &str) {
        if let Ok(dir) = std::env::var(PIDS) {
            let _ = std::fs::write(
                PathBuf::from(dir).join("pid"),
                std::process::id().to_string(),
            );
        }
        eprintln!("fake helper started ({mode})");
        let mut input = std::io::stdin().lock();
        let mut out = std::io::stdout().lock();
        let mut next_session: u64 = 1;
        let mut open_sessions = std::collections::HashSet::<u64>::new();
        while let Some(frame) = read_frame(&mut input) {
            let v = JsonValue::parse(std::str::from_utf8(&frame).unwrap()).unwrap();
            let id = v.get("id").and_then(JsonValue::as_u64).unwrap();
            let op = v.get("op").and_then(JsonValue::as_string).unwrap();
            let reply = match op.as_str() {
                "hello" => match mode {
                    "die-at-hello" => std::process::exit(9),
                    "hang-at-hello" => hang(),
                    _ => {
                        let (helper, version, protocol) = match mode {
                            "bad-version" => ("dexrs-jdkhelper", "0", 1),
                            "bad-protocol" => ("dexrs-jdkhelper", "1", 2),
                            "not-the-helper" => ("something-else", "1", 1),
                            _ => ("dexrs-jdkhelper", "1", 1),
                        };
                        let session_field = if mode == "v1-only" {
                            ""
                        } else {
                            r#","session_protocol":2"#
                        };
                        format!(
                            r#"{{"id":{id},"helper":"{helper}","version":"{version}","protocol":{protocol}{session_field},"vendor":"Fake Vendor","jdk":"17.0.99","unicode":"13.0"}}"#
                        )
                    }
                },
                "self-test" if mode == "selftest-fail" => {
                    format!(r#"{{"id":{id},"passed":3,"failed":["broken check"]}}"#)
                }
                "self-test" => format!(r#"{{"id":{id},"passed":5,"failed":[]}}"#),
                "session_open" => {
                    if mode == "always-die-open" {
                        std::process::exit(3);
                    }
                    if mode == "flaky-open" {
                        let state = PathBuf::from(std::env::var(STATE).unwrap());
                        let seen: u32 = std::fs::read_to_string(&state)
                            .ok()
                            .and_then(|s| s.trim().parse().ok())
                            .unwrap_or(0);
                        std::fs::write(&state, (seen + 1).to_string()).unwrap();
                        if seen == 0 {
                            std::process::exit(3);
                        }
                    }
                    let s = next_session;
                    next_session += 1;
                    open_sessions.insert(s);
                    format!(r#"{{"id":{id},"session":{s}}}"#)
                }
                "session_close" => {
                    if let Some(s) = v.get("session").and_then(JsonValue::as_u64) {
                        open_sessions.remove(&s);
                    }
                    format!(r#"{{"id":{id},"closed":true}}"#)
                }
                "session_call" => {
                    let s = v.get("session").and_then(JsonValue::as_u64).unwrap_or(0);
                    if open_sessions.contains(&s) {
                        session_call(&v, id)
                    } else {
                        format!(
                            r#"{{"id":{id},"reply":"refused","reason":"unknown or closed session {s}"}}"#
                        )
                    }
                }
                _ => call(&v, id, &mut out),
            };
            write_frame(&mut out, &reply);
        }
    }

    fn session_call(v: &JsonValue, id: u64) -> String {
        let name = v.get("name").and_then(JsonValue::as_string).unwrap();
        let arg = v.get("args").unwrap().items().first().cloned();
        match name.as_str() {
            "echo" => format!(
                r#"{{"id":{id},"reply":"value","value":{}}}"#,
                arg.as_ref().unwrap().to_json()
            ),
            "crash" => std::process::exit(3),
            other => {
                format!(r#"{{"id":{id},"reply":"refused","reason":"unknown fake member {other}"}}"#)
            }
        }
    }

    /// The reply to a call, by the member's name; some names never reply.
    fn call(v: &JsonValue, id: u64, out: &mut impl Write) -> String {
        let name = v.get("name").and_then(JsonValue::as_string).unwrap();
        let api = v.get("api").unwrap();
        assert_eq!(api.get("min").and_then(JsonValue::as_u64), Some(21));
        let arg = v.get("args").unwrap().items().first().cloned();
        let echo = || {
            format!(
                r#"{{"id":{id},"reply":"value","value":{}}}"#,
                arg.as_ref().unwrap().to_json()
            )
        };
        match name.as_str() {
            "echo" => echo(),
            "stderr" => {
                for i in 0..3 {
                    eprintln!("noise {i}");
                }
                echo()
            }
            "crash" => std::process::exit(3),
            "hang" => hang(),
            "garbage" => r#"{"id":"#.to_owned(),
            "noreply" => format!(r#"{{"id":{id},"reply":"maybe"}}"#),
            "wrongid" => format!(r#"{{"id":{},"reply":"void"}}"#, id + 1000),
            "oversized" => {
                write_raw(out, &[0xff, 0xff, 0xff, 0xff]);
                hang()
            }
            "truncated" => {
                write_raw(out, &[0, 0, 0, 100, b'{']);
                std::process::exit(4)
            }
            "flaky" => {
                let state = PathBuf::from(std::env::var(STATE).unwrap());
                let seen: u32 = std::fs::read_to_string(&state)
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0);
                std::fs::write(&state, (seen + 1).to_string()).unwrap();
                if seen == 0 {
                    std::process::exit(3);
                }
                echo()
            }
            "refuse" => {
                format!(
                    r#"{{"id":{id},"reply":"refused","reason":"outside the fake's whitelist"}}"#
                )
            }
            "jvm-options" => {
                let seen = super::JVM_OPTIONS
                    .iter()
                    .filter(|name| std::env::var_os(name).is_some())
                    .count();
                format!(r#"{{"id":{id},"reply":"value","value":{{"t":"int","v":{seen}}}}}"#)
            }
            "throw" => {
                format!(
                    r#"{{"id":{id},"reply":"threw","class":"Ljava/lang/ArithmeticException;"}}"#
                )
            }
            "big" => {
                let n = arg
                    .and_then(|a| a.get("v").and_then(JsonValue::as_u64))
                    .unwrap();
                let s = "y".repeat(n as usize);
                format!(r#"{{"id":{id},"reply":"value","value":{{"t":"string","v":"{s}"}}}}"#)
            }
            other => {
                format!(r#"{{"id":{id},"reply":"refused","reason":"unknown fake member {other}"}}"#)
            }
        }
    }
}
