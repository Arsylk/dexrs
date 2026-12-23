//! The helper client: one child process behind a lock, its handshake, the restart and retry
//! policy of `docs/DEOBF.md` §3.4, and the per-run reply cache.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    JdkFailure, JdkIdentity, JdkOracle, JdkReply, JdkRequest, JdkSession, SessionCall,
    SessionReply, SessionValue, WireArray, WireValue,
};
use sha2::{Digest, Sha256};

use super::frame::{FrameError, MAX_FRAME, read_frame, write_frame};

/// The helper version this client speaks to: `Main.VERSION` of `tools/jdkhelper`. The
/// handshake refuses a helper that reports another.
pub const HELPER_VERSION: &str = "1";

/// The protocol version of the frames (`Main.PROTOCOL` of `tools/jdkhelper`).
pub const HELPER_PROTOCOL: i64 = 1;

/// The Protocol v2 stateful session version (`Main.SESSION_PROTOCOL` of `tools/jdkhelper`).
pub const HELPER_SESSION_PROTOCOL: i64 = 2;

/// How long a request may wait for its reply once its frame is written (`docs/DEOBF.md`
/// §3.4): long enough that only a hung helper reaches it, since work is bounded by §3.3.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(60);

/// How many times a request is sent again, each time to a restarted helper, after an
/// infrastructure failure (`docs/DEOBF.md` §3.4).
pub const RETRIES: u32 = 3;

/// The most recipe steps one request may hold, its objects' nested recipes included: the
/// helper's `Exec.MAX_STEPS`, which it applies only once it has read the whole frame
/// ([`JdkRequest::MAX_RECIPE_STEPS`], which the evaluator also keeps to).
pub const MAX_RECIPE_STEPS: usize = JdkRequest::MAX_RECIPE_STEPS;

/// The most elements (array elements and string code units) one value of a request may hold:
/// the helper's `Exec.MAX_SIZE`, 2^24 (`docs/DEOBF.md` §3.3).
pub const MAX_VALUE_ELEMENTS: usize = 1 << 24;

/// The most elements all the values of one request may hold together.
pub const MAX_REQUEST_ELEMENTS: usize = 1 << 23;

/// The most values (every receiver, argument, build argument and array item) one request may
/// hold.
pub const MAX_REQUEST_VALUES: usize = 1 << 18;

/// The helper's `Json.MAX_VALUES`: the most JSON values it builds from one frame.
pub(crate) const HELPER_JSON_VALUES: usize = 1 << 24;

/// The helper's `Json.MAX_CONTAINERS`: the most JSON objects and arrays it builds from one frame.
pub(crate) const HELPER_JSON_CONTAINERS: usize = 1 << 20;

// A request within the caps makes a frame the helper's reader builds whole, so that its own caps
// answer it: a value is at most an object, a list and three scalars in JSON, a recipe step too,
// an element at most one scalar, and the frame has a dozen members of its own.
const _: () = assert!(
    MAX_REQUEST_ELEMENTS + 5 * MAX_REQUEST_VALUES + 5 * MAX_RECIPE_STEPS + 12 < HELPER_JSON_VALUES
);
const _: () = assert!(2 * MAX_REQUEST_VALUES + 2 * MAX_RECIPE_STEPS + 3 < HELPER_JSON_CONTAINERS);

/// The environment variables a JVM reads options from. The client removes them from the
/// helper's environment (and from the `javac` it builds the helper with), so that the user's
/// environment can neither change the fixed heap nor write the JVM's messages into the frame
/// stream.
pub(crate) const JVM_OPTION_VARIABLES: [&str; 3] =
    ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"];

/// The longest line of the helper's standard error passed to the log in one piece.
const MAX_LOG_LINE: usize = 4096;

/// Where the helper's standard error and the client's notices go: the CLI forwards them to
/// its own standard error.
pub type HelperLog = Arc<dyn Fn(&str) + Send + Sync>;

/// A log that drops every line.
#[must_use]
pub fn quiet_log() -> HelperLog {
    Arc::new(|_| {})
}

/// The command line that starts the helper: `java -cp <classes> jdkhelper.Main serve` for
/// the real one, any program that speaks the protocol in tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperLaunch {
    /// The program.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Environment variables set for it, on top of the inherited ones less
    /// `JAVA_TOOL_OPTIONS`, `JDK_JAVA_OPTIONS` and `_JAVA_OPTIONS`, which the client removes.
    pub env: Vec<(OsString, OsString)>,
}

/// The API levels a run's folds must hold on: from `string-decrypt.min-sdk` to the class
/// set's level (`docs/DEOBF.md` §3.1). Every call frame carries it, and the helper's
/// API-dependent rules (Android's algorithm tables, the Unicode and regex floors) read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ApiRange {
    /// The lowest API level.
    pub min: u32,
    /// The highest API level.
    pub max: u32,
}

/// How the client runs: the command, the API range, and the failure policy, which tests
/// shorten.
#[derive(Clone)]
pub struct HelperOptions {
    /// The command that starts the helper.
    pub launch: HelperLaunch,
    /// The API range every call frame carries.
    pub api: ApiRange,
    /// The per-request deadline ([`REQUEST_DEADLINE`]).
    pub deadline: Duration,
    /// How many restarts and resends a request gets ([`RETRIES`]).
    pub retries: u32,
    /// The largest frame sent or read ([`MAX_FRAME`]).
    pub max_frame: usize,
    /// Where the helper's standard error goes, line by line.
    pub log: HelperLog,
}

impl HelperOptions {
    /// Options with the contract's policy: [`REQUEST_DEADLINE`], [`RETRIES`], [`MAX_FRAME`],
    /// and a log that drops every line.
    #[must_use]
    pub fn new(launch: HelperLaunch, api: ApiRange) -> Self {
        Self {
            launch,
            api,
            deadline: REQUEST_DEADLINE,
            retries: RETRIES,
            max_frame: MAX_FRAME,
            log: quiet_log(),
        }
    }
}

impl fmt::Debug for HelperOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelperOptions")
            .field("launch", &self.launch)
            .field("api", &self.api)
            .field("deadline", &self.deadline)
            .field("retries", &self.retries)
            .field("max_frame", &self.max_frame)
            .finish_non_exhaustive()
    }
}

/// Why a run has no helper: no JDK 17 or newer, a failed build, or a failed handshake
/// (`docs/DEOBF.md` §3.4). The run goes on; every call that needs the helper is not folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoHelper {
    reason: String,
}

impl NoHelper {
    /// The reason `reason`.
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }

    /// Why there is no helper.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for NoHelper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for NoHelper {}

/// What the client did so far (for tests and the log).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HelperStats {
    /// Calls of [`JdkOracle::call`].
    pub calls: u64,
    /// Calls answered from the reply cache.
    pub cache_hits: u64,
    /// Call frames written to a helper.
    pub exchanges: u64,
    /// Helper processes started (the first one included).
    pub spawns: u64,
}

/// The JVM helper of a run (`docs/DEOBF.md` §3.4): a child process speaking length-prefixed
/// JSON frames, started and checked by [`start`](Self::start), behind the
/// [`JdkOracle`] trait.
///
/// One request is in flight at a time. A reply is cached for the run by request (keyed by the
/// SHA-256 of the request's JSON, so the cache holds digests and replies, not requests), so the
/// same request is answered the same way whatever the thread count; a cached reply is served
/// even after the client has failed. A request that fails [`JdkRequest::check`], exceeds the
/// helper's caps ([`MAX_RECIPE_STEPS`], [`MAX_VALUE_ELEMENTS`], [`MAX_REQUEST_ELEMENTS`],
/// [`MAX_REQUEST_VALUES`]) or does not fit in a frame is refused by the client, the same way on
/// every run, without the helper or the cache: the helper would read such a frame whole before
/// its own caps apply. An infrastructure failure (a crash, a closed pipe, a malformed or
/// oversized frame, a missed deadline) kills the child; the request is sent again to a
/// restarted helper at most [`HelperOptions::retries`] times, and if it still fails the call
/// returns a [`JdkFailure`], which every later call that the cache cannot answer returns
/// too, without contacting the helper. Dropping the client kills the child.
pub struct JdkHelper {
    opts: HelperOptions,
    identity: JdkIdentity,
    session_protocol: Option<i64>,
    state: Mutex<State>,
    cache: Mutex<HashMap<RequestKey, JdkReply>>,
    calls: AtomicU64,
    cache_hits: AtomicU64,
    exchanges: AtomicU64,
    spawns: AtomicU64,
}

impl fmt::Debug for JdkHelper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JdkHelper")
            .field("identity", &self.identity)
            .field("opts", &self.opts)
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

/// The cache key of a request: the SHA-256 of its JSON text.
type RequestKey = [u8; 32];

/// The client's mutable part, behind the lock.
struct State {
    /// The running helper, `None` after a failure until the next restart.
    proc: Option<Proc>,
    /// Incremented whenever a child process is started, so stateful sessions can detect restarts.
    proc_gen: u64,
    /// Monotonic client-side session token counter (starts at 1, never resets on child restart).
    next_client_session: u64,
    /// Live Protocol v2 client session tokens mapped to `(proc_gen, remote_sid)`.
    sessions: HashMap<u64, (u64, u64)>,
    /// The id of the next frame.
    next_id: u64,
    /// The failure that ended the client, once a request failed after its retries.
    failed: Option<JdkFailure>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl JdkHelper {
    /// Starts the helper and checks it: its `hello` (the helper and protocol versions, the
    /// JDK's vendor and version) and its self-test.
    ///
    /// # Errors
    ///
    /// [`NoHelper`] when the process does not start or the handshake fails; the child is
    /// killed.
    pub fn start(opts: HelperOptions) -> Result<Self, NoHelper> {
        let mut next_id = 0;
        let (proc, identity, session_protocol) =
            handshake(&opts, &mut next_id, None).map_err(NoHelper::new)?;
        Ok(Self {
            opts,
            identity,
            session_protocol,
            state: Mutex::new(State {
                proc: Some(proc),
                proc_gen: 1,
                next_client_session: 1,
                sessions: HashMap::new(),
                next_id,
                failed: None,
            }),
            cache: Mutex::new(HashMap::new()),
            calls: AtomicU64::new(0),
            cache_hits: AtomicU64::new(0),
            exchanges: AtomicU64::new(0),
            spawns: AtomicU64::new(1),
        })
    }

    /// The Protocol v2 session version advertised by the helper's `hello` reply, if any.
    #[must_use]
    pub fn session_protocol(&self) -> Option<i64> {
        self.session_protocol
    }

    /// The options the client runs with.
    #[must_use]
    pub fn options(&self) -> &HelperOptions {
        &self.opts
    }

    /// What the client did so far.
    #[must_use]
    pub fn stats(&self) -> HelperStats {
        HelperStats {
            calls: self.calls.load(Ordering::Relaxed),
            cache_hits: self.cache_hits.load(Ordering::Relaxed),
            exchanges: self.exchanges.load(Ordering::Relaxed),
            spawns: self.spawns.load(Ordering::Relaxed),
        }
    }

    /// The failure that ended the client, if a request failed after its retries.
    #[must_use]
    pub fn failure(&self) -> Option<JdkFailure> {
        lock(&self.state).failed.clone()
    }

    fn cached(&self, key: &RequestKey) -> Option<JdkReply> {
        let hit = lock(&self.cache).get(key).cloned();
        if hit.is_some() {
            self.cache_hits.fetch_add(1, Ordering::Relaxed);
        }
        hit
    }

    fn keep(&self, key: RequestKey, reply: &JdkReply) {
        lock(&self.cache).insert(key, reply.clone());
    }

    /// Sends `body` (the request's JSON) to the helper under the retry policy.
    fn exchange(&self, st: &mut State, req: &JdkRequest, body: &str) -> Result<JdkReply, String> {
        let mut last = String::new();
        for attempt in 0..=self.opts.retries {
            if attempt > 0 || st.proc.is_none() {
                // Kill what is left of the failed helper before starting the next.
                st.proc = None;
                self.spawns.fetch_add(1, Ordering::Relaxed);
                match handshake(&self.opts, &mut st.next_id, Some(&self.identity)) {
                    Ok((proc, _, _)) => {
                        st.proc_gen = st.proc_gen.saturating_add(1);
                        st.proc = Some(proc);
                    }
                    Err(e) => {
                        last = format!("restart: {e}");
                        continue;
                    }
                }
            }
            let id = st.next_id;
            st.next_id += 1;
            let frame = call_frame(body, id, self.opts.api);
            let Some(proc) = st.proc.as_mut() else {
                continue;
            };
            self.exchanges.fetch_add(1, Ordering::Relaxed);
            let answer = proc
                .exchange(frame.into_bytes(), self.opts.deadline)
                .and_then(|bytes| reply_of(&bytes, id))
                .and_then(|v| JdkReply::from_json(&v).map_err(|e| format!("malformed reply: {e}")));
            match answer {
                Ok(reply) => return Ok(reply),
                Err(e) => {
                    st.proc = None;
                    (self.opts.log)(&format!(
                        "request {} failed (attempt {} of {}): {e}",
                        member_text(req),
                        attempt + 1,
                        self.opts.retries + 1
                    ));
                    last = e;
                }
            }
        }
        Err(last)
    }
}

impl JdkOracle for JdkHelper {
    fn identity(&self) -> &JdkIdentity {
        &self.identity
    }

    fn call(&self, req: &JdkRequest) -> Result<JdkReply, JdkFailure> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        // A request the helper could not decode, one past its caps or one too large for a
        // frame is refused the same way on every run, without the helper.
        if let Err(e) = req.check() {
            return Ok(refused(format!("malformed request: {e}")));
        }
        if let Some(reason) = over_caps(req) {
            return Ok(refused(reason));
        }
        let body = req.to_json().to_json();
        if body.len().saturating_add(256) > self.opts.max_frame {
            return Ok(refused("the request does not fit in a frame".to_owned()));
        }
        let key: RequestKey = Sha256::digest(body.as_bytes()).into();
        if let Some(reply) = self.cached(&key) {
            return Ok(reply);
        }
        let mut st = lock(&self.state);
        // Another thread may have answered the same request while this one waited.
        if let Some(reply) = self.cached(&key) {
            return Ok(reply);
        }
        if let Some(f) = &st.failed {
            return Err(f.clone());
        }
        match self.exchange(&mut st, req, &body) {
            Ok(reply) => {
                self.keep(key, &reply);
                Ok(reply)
            }
            Err(last) => {
                let f = JdkFailure::new(format!(
                    "the JVM helper failed on {} after {} restarts: {last}",
                    member_text(req),
                    self.opts.retries
                ));
                st.failed = Some(f.clone());
                (self.opts.log)(&format!("giving up: {f}"));
                Err(f)
            }
        }
    }
}

impl JdkSession for JdkHelper {
    fn open_session(&self) -> Result<u64, JdkFailure> {
        if self.session_protocol != Some(HELPER_SESSION_PROTOCOL) {
            return Err(JdkFailure::new(format!(
                "the JVM helper does not support session protocol {HELPER_SESSION_PROTOCOL} \
                 (advertised: {:?})",
                self.session_protocol
            )));
        }
        let mut st = lock(&self.state);
        if let Some(f) = &st.failed {
            return Err(f.clone());
        }
        // If an idle child died between requests, restart and retry session_open ONCE
        // (safe because no session state exists before open_session succeeds).
        let max_attempts = if st.proc.is_some() { 2 } else { 1 };
        let mut last_err = String::new();
        for attempt in 0..max_attempts {
            if st.proc.is_none() {
                self.spawns.fetch_add(1, Ordering::Relaxed);
                match handshake(&self.opts, &mut st.next_id, Some(&self.identity)) {
                    Ok((proc, _, _)) => {
                        st.proc_gen = st.proc_gen.saturating_add(1);
                        let gen_id = st.proc_gen;
                        if st.sessions.len() > 256 {
                            st.sessions.retain(|_, (g, _)| *g == gen_id);
                        }
                        st.proc = Some(proc);
                    }
                    Err(e) => {
                        return Err(JdkFailure::new(format!(
                            "cannot restart JVM helper to open session: {e}"
                        )));
                    }
                }
            }
            let id = st.next_id;
            st.next_id += 1;
            let frame = session_open_frame(id, self.opts.api);
            let Some(proc) = st.proc.as_mut() else {
                return Err(JdkFailure::new("no running JVM helper".to_owned()));
            };
            self.exchanges.fetch_add(1, Ordering::Relaxed);
            let reply = proc
                .exchange(frame.into_bytes(), self.opts.deadline)
                .and_then(|bytes| reply_of(&bytes, id));
            match reply {
                Ok(v) => {
                    if let Some(remote_sid) = v.get("session").and_then(JsonValue::as_u64) {
                        let token = st.next_client_session;
                        st.next_client_session = st.next_client_session.saturating_add(1);
                        let gen_id = st.proc_gen;
                        st.sessions.insert(token, (gen_id, remote_sid));
                        return Ok(token);
                    }
                    if v.get("reply").and_then(JsonValue::as_string).as_deref() == Some("refused") {
                        let reason = v
                            .get("reason")
                            .and_then(JsonValue::as_string)
                            .unwrap_or_else(|| "session_open refused".to_owned());
                        return Err(JdkFailure::new(reason));
                    }
                    st.proc = None;
                    "malformed session_open reply: missing session id".clone_into(&mut last_err);
                    (self.opts.log)(&last_err);
                }
                Err(e) => {
                    st.proc = None;
                    last_err = format!("session_open failed: {e}");
                    (self.opts.log)(&last_err);
                }
            }
            if attempt + 1 >= max_attempts {
                break;
            }
        }
        Err(JdkFailure::new(last_err))
    }

    fn call(&self, session: u64, req: &SessionCall) -> Result<SessionReply, JdkFailure> {
        if let Err(e) = req.check() {
            return Ok(SessionReply::Refused(
                format!("malformed request: {e}").into(),
            ));
        }
        if let Some(reason) = over_session_caps(req) {
            return Ok(SessionReply::Refused(reason.into()));
        }
        let body = req.to_json().to_json();
        if body.len().saturating_add(256) > self.opts.max_frame {
            return Ok(SessionReply::Refused(
                "the request does not fit in a frame".into(),
            ));
        }
        // Stateful session calls are NEVER cached in the v1 reply cache.
        let mut st = lock(&self.state);
        if let Some(f) = &st.failed {
            return Err(f.clone());
        }
        // Fail-CLOSED: every client token must map to a live session of the current proc_gen.
        let Some((entry_gen, remote_sid)) = st.sessions.get(&session).copied() else {
            return Err(JdkFailure::new(format!(
                "unknown or closed session {session}"
            )));
        };
        if entry_gen != st.proc_gen {
            st.sessions.remove(&session);
            return Err(JdkFailure::new(format!(
                "session {session} was lost when the JVM helper restarted"
            )));
        }
        if st.proc.is_none() {
            st.sessions.remove(&session);
            return Err(JdkFailure::new(format!(
                "session {session} has no running JVM helper"
            )));
        }
        let id = st.next_id;
        st.next_id += 1;
        let frame = session_call_frame(remote_sid, &body, id);
        let Some(proc) = st.proc.as_mut() else {
            st.sessions.remove(&session);
            return Err(JdkFailure::new(format!(
                "session {session} has no running JVM helper"
            )));
        };
        self.exchanges.fetch_add(1, Ordering::Relaxed);
        let answer = proc
            .exchange(frame.into_bytes(), self.opts.deadline)
            .and_then(|bytes| reply_of(&bytes, id))
            .and_then(|v| {
                SessionReply::from_json(&v).map_err(|e| format!("malformed session reply: {e}"))
            });
        match answer {
            Ok(reply) => Ok(reply),
            Err(e) => {
                st.proc = None;
                st.sessions.remove(&session);
                let msg = format!(
                    "session {session} failed on {}->{}{}: {e}",
                    req.member.class, req.member.name, req.member.descriptor
                );
                (self.opts.log)(&msg);
                Err(JdkFailure::new(msg))
            }
        }
    }

    fn close_session(&self, session: u64) -> Result<(), JdkFailure> {
        let mut st = lock(&self.state);
        if let Some(f) = &st.failed {
            return Err(f.clone());
        }
        // Fail-CLOSED: unknown, already-closed, or stale-generation tokens never reach the JVM.
        let Some((entry_gen, remote_sid)) = st.sessions.remove(&session) else {
            return Err(JdkFailure::new(format!(
                "unknown or closed session {session}"
            )));
        };
        if entry_gen != st.proc_gen {
            return Err(JdkFailure::new(format!(
                "session {session} was lost when the JVM helper restarted"
            )));
        }
        if st.proc.is_none() {
            return Err(JdkFailure::new(format!(
                "session {session} has no running JVM helper"
            )));
        }
        let id = st.next_id;
        st.next_id += 1;
        let frame = session_close_frame(remote_sid, id);
        let Some(proc) = st.proc.as_mut() else {
            return Err(JdkFailure::new(format!(
                "session {session} has no running JVM helper"
            )));
        };
        self.exchanges.fetch_add(1, Ordering::Relaxed);
        let reply = proc
            .exchange(frame.into_bytes(), self.opts.deadline)
            .and_then(|bytes| reply_of(&bytes, id));
        match reply {
            Ok(v) => {
                if v.get("closed").and_then(JsonValue::as_bool) == Some(true) {
                    Ok(())
                } else if v.get("reply").and_then(JsonValue::as_string).as_deref()
                    == Some("refused")
                {
                    let reason = v
                        .get("reason")
                        .and_then(JsonValue::as_string)
                        .unwrap_or_else(|| "session_close refused".to_owned());
                    Err(JdkFailure::new(reason))
                } else {
                    st.proc = None;
                    Err(JdkFailure::new(
                        "malformed session_close reply: missing closed=true".to_owned(),
                    ))
                }
            }
            Err(e) => {
                st.proc = None;
                let msg = format!("session_close failed for session {session}: {e}");
                (self.opts.log)(&msg);
                Err(JdkFailure::new(msg))
            }
        }
    }
}

/// A refusal with reason `reason`.
fn refused(reason: String) -> JdkReply {
    JdkReply::Refused {
        reason: reason.into(),
    }
}

/// Why `req` is past the helper's caps, if it is: more than [`MAX_RECIPE_STEPS`] recipe steps,
/// a value of more than [`MAX_VALUE_ELEMENTS`] elements, more than [`MAX_REQUEST_ELEMENTS`]
/// elements or more than [`MAX_REQUEST_VALUES`] values in all. Iterative, so that a deep value
/// costs no stack; it stops at the first cap passed.
fn over_caps(req: &JdkRequest) -> Option<String> {
    over_wire_caps(req.receiver.iter().chain(&req.args), 0)
}

/// Why `req` (a Protocol v2 [`SessionCall`]) is past the helper's caps, if it is.
fn over_session_caps(req: &SessionCall) -> Option<String> {
    let mut handle_count = 0usize;
    let mut wires = Vec::new();
    for v in req.receiver.iter().chain(&req.args) {
        match v {
            SessionValue::Wire(w) => wires.push(w),
            SessionValue::Handle { .. } => handle_count += 1,
        }
    }
    over_wire_caps(wires.into_iter(), handle_count)
}

fn over_wire_caps<'a>(
    roots: impl Iterator<Item = &'a WireValue>,
    initial_values: usize,
) -> Option<String> {
    let mut steps = 0usize;
    let mut values = initial_values;
    let mut elements = 0usize;
    let mut stack: Vec<&WireValue> = roots.collect();
    if values > MAX_REQUEST_VALUES {
        return Some(format!(
            "more than {MAX_REQUEST_VALUES} values in one request"
        ));
    }
    while let Some(v) = stack.pop() {
        values += 1;
        if values > MAX_REQUEST_VALUES {
            return Some(format!(
                "more than {MAX_REQUEST_VALUES} values in one request"
            ));
        }
        let own = match v {
            WireValue::String(units) => units.len(),
            WireValue::Array(a) => {
                if let WireArray::Ref { items, .. } = a {
                    stack.extend(items.iter());
                }
                a.len()
            }
            WireValue::Object { build, .. } => {
                steps = steps.saturating_add(build.len());
                if steps > MAX_RECIPE_STEPS {
                    return Some(format!("more than {MAX_RECIPE_STEPS} recipe steps"));
                }
                stack.extend(build.iter().flat_map(|step| step.args.iter()));
                0
            }
            _ => 0,
        };
        if own > MAX_VALUE_ELEMENTS {
            return Some(format!(
                "an argument longer than 2^{} elements",
                MAX_VALUE_ELEMENTS.trailing_zeros()
            ));
        }
        elements = elements.saturating_add(own);
        if elements > MAX_REQUEST_ELEMENTS {
            return Some(format!(
                "more than {MAX_REQUEST_ELEMENTS} elements in one request"
            ));
        }
    }
    None
}

/// `class->name descriptor` of a request, for messages.
fn member_text(req: &JdkRequest) -> String {
    format!(
        "{}->{}{}",
        req.member.class, req.member.name, req.member.descriptor
    )
}

/// The call frame for request text `body` (`{"class": .., ..}`) with frame id `id`.
fn call_frame(body: &str, id: u64, api: ApiRange) -> String {
    let rest = body.strip_prefix('{').unwrap_or(body);
    format!(
        "{{\"id\":{id},\"op\":\"call\",\"api\":{{\"min\":{},\"max\":{}}},{rest}",
        api.min, api.max
    )
}

/// The Protocol v2 `session_open` frame with frame id `id` and API range `api`.
fn session_open_frame(id: u64, api: ApiRange) -> String {
    format!(
        "{{\"id\":{id},\"op\":\"session_open\",\"api\":{{\"min\":{},\"max\":{}}}}}",
        api.min, api.max
    )
}

/// The Protocol v2 `session_call` frame for session `session` and request text `body`.
fn session_call_frame(session: u64, body: &str, id: u64) -> String {
    let rest = body.strip_prefix('{').unwrap_or(body);
    format!("{{\"id\":{id},\"op\":\"session_call\",\"session\":{session},{rest}")
}

/// The Protocol v2 `session_close` frame for session `session`.
fn session_close_frame(session: u64, id: u64) -> String {
    format!("{{\"id\":{id},\"op\":\"session_close\",\"session\":{session}}}")
}

/// The reply frame `bytes` as JSON, checked to answer frame `id`.
fn reply_of(bytes: &[u8], id: u64) -> Result<JsonValue, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "malformed frame: not UTF-8".to_owned())?;
    let v = JsonValue::parse_compact(text).map_err(|e| format!("malformed frame: {e}"))?;
    match v.get("id").and_then(JsonValue::as_u64) {
        Some(got) if got == id => Ok(v),
        Some(got) => Err(format!(
            "malformed frame: the reply answers frame {got}, not {id}"
        )),
        None => Err("malformed frame: the reply has no id".to_owned()),
    }
}

/// Starts a helper and runs the handshake: `hello`, whose versions must match this client's
/// and whose JDK must be `expect` when given (a restart), then `self-test`, which must pass.
fn handshake(
    opts: &HelperOptions,
    next_id: &mut u64,
    expect: Option<&JdkIdentity>,
) -> Result<(Proc, JdkIdentity, Option<i64>), String> {
    let mut proc = Proc::spawn(opts)?;
    let mut ask = |op: &str| -> Result<JsonValue, String> {
        let id = *next_id;
        *next_id += 1;
        let frame = format!("{{\"id\":{id},\"op\":\"{op}\"}}");
        proc.exchange(frame.into_bytes(), opts.deadline)
            .and_then(|bytes| reply_of(&bytes, id))
            .map_err(|e| format!("{op}: {e}"))
    };
    let hello = ask("hello")?;
    let text = |key: &str| hello.get(key).and_then(JsonValue::as_string);
    if text("helper").as_deref() != Some("dexrs-jdkhelper") {
        return Err("hello: not the dexrs JVM helper".to_owned());
    }
    let protocol = hello.get("protocol").and_then(JsonValue::as_i64);
    if protocol != Some(HELPER_PROTOCOL) {
        return Err(format!(
            "hello: protocol {protocol:?}, this client speaks {HELPER_PROTOCOL}"
        ));
    }
    let session_protocol = hello.get("session_protocol").and_then(JsonValue::as_i64);
    let version = text("version");
    if version.as_deref() != Some(HELPER_VERSION) {
        return Err(format!(
            "hello: helper version {version:?}, this client needs {HELPER_VERSION}"
        ));
    }
    let identity = match (text("vendor"), text("jdk")) {
        (Some(vendor), Some(version)) => JdkIdentity {
            vendor: vendor.into(),
            version: version.into(),
        },
        _ => return Err("hello: no JDK vendor and version".to_owned()),
    };
    if let Some(want) = expect {
        if *want != identity {
            return Err(format!(
                "hello: the restarted helper runs on {identity}, not {want}"
            ));
        }
    }
    let test = ask("self-test")?;
    let failed: Vec<String> = test
        .get("failed")
        .map(|f| f.items().iter().filter_map(JsonValue::as_string).collect())
        .unwrap_or_default();
    let passed = test.get("passed").and_then(JsonValue::as_u64).unwrap_or(0);
    if test.get("failed").is_none_or(|f| !f.is_array()) || !failed.is_empty() || passed == 0 {
        return Err(format!(
            "self-test: {passed} checks passed, failed: {}",
            if failed.is_empty() {
                "(no result)".to_owned()
            } else {
                failed.join("; ")
            }
        ));
    }
    Ok((proc, identity, session_protocol))
}

/// A running helper: the child, a writer thread for its standard input, a reader thread
/// for its frames and a thread that drains its standard error into the log. Dropping it
/// kills the child.
struct Proc {
    child: Child,
    to_writer: Sender<Vec<u8>>,
    written: Receiver<io::Result<()>>,
    replies: Receiver<Result<Vec<u8>, FrameError>>,
}

impl Proc {
    fn spawn(opts: &HelperOptions) -> Result<Self, String> {
        let launch = &opts.launch;
        let mut command = Command::new(&launch.program);
        for name in JVM_OPTION_VARIABLES {
            command.env_remove(name);
        }
        let mut child = command
            .args(&launch.args)
            .envs(launch.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", launch.program.display()))?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the helper's pipes are missing".to_owned());
        };
        let max_frame = opts.max_frame;
        let (to_writer, frames) = mpsc::channel::<Vec<u8>>();
        let (wrote, written) = mpsc::channel();
        let (sender, replies) = mpsc::channel();
        let log = opts.log.clone();
        let started = thread::Builder::new()
            .name("jdkhelper-in".into())
            .spawn(move || {
                let mut stdin = stdin;
                for frame in frames {
                    let r = write_frame(&mut stdin, &frame, max_frame);
                    let failed = r.is_err();
                    if wrote.send(r).is_err() || failed {
                        break;
                    }
                }
            })
            .and_then(|_| {
                thread::Builder::new()
                    .name("jdkhelper-out".into())
                    .spawn(move || {
                        let mut out = BufReader::new(stdout);
                        loop {
                            let r = read_frame(&mut out, max_frame);
                            let end = r.is_err();
                            if sender.send(r).is_err() || end {
                                break;
                            }
                        }
                    })
            })
            .and_then(|_| {
                thread::Builder::new()
                    .name("jdkhelper-err".into())
                    .spawn(move || drain_lines(stderr, &log))
            });
        let proc = Self {
            child,
            to_writer,
            written,
            replies,
        };
        // On failure `proc` is dropped here, which kills the child.
        started.map_err(|e| format!("cannot start the helper's threads: {e}"))?;
        Ok(proc)
    }

    /// Writes `frame` and waits for the next frame the helper sends: at most `deadline` for
    /// the write to complete, then at most `deadline` from there for the reply.
    fn exchange(&mut self, frame: Vec<u8>, deadline: Duration) -> Result<Vec<u8>, String> {
        if self.to_writer.send(frame).is_err() {
            return Err(self.ended("its input is closed"));
        }
        match self.written.recv_timeout(deadline) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(self.ended(&format!("writing the request failed: {e}"))),
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!(
                    "the helper did not read the request within {} s",
                    deadline.as_secs_f64()
                ));
            }
            Err(RecvTimeoutError::Disconnected) => return Err(self.ended("its input is closed")),
        }
        match self.replies.recv_timeout(deadline) {
            Ok(Ok(bytes)) => Ok(bytes),
            Ok(Err(e @ (FrameError::Closed | FrameError::Truncated))) => {
                Err(self.ended(&e.to_string()))
            }
            Ok(Err(e)) => Err(format!("malformed frame: {e}")),
            Err(RecvTimeoutError::Timeout) => {
                Err(format!("no reply within {} s", deadline.as_secs_f64()))
            }
            Err(RecvTimeoutError::Disconnected) => Err(self.ended("its output is closed")),
        }
    }

    /// `what`, with the child's exit status when it has exited within a moment.
    fn ended(&mut self, what: &str) -> String {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500) {
            match self.child.try_wait() {
                Ok(Some(status)) => return format!("the helper exited ({status}): {what}"),
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        format!("the helper failed: {what}")
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Passes the lines of `r` to `log`, a line longer than [`MAX_LOG_LINE`] bytes in pieces, until
/// the stream ends.
fn drain_lines(mut r: impl Read, log: &HelperLog) {
    let mut buf = [0u8; 4096];
    let mut line = Vec::new();
    let emit = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line);
        log(text.trim_end_matches('\r'));
        line.clear();
    };
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for &b in buf.get(..n).unwrap_or_default() {
            if b == b'\n' {
                emit(&mut line);
            } else {
                line.push(b);
                if line.len() >= MAX_LOG_LINE {
                    emit(&mut line);
                }
            }
        }
    }
    if !line.is_empty() {
        emit(&mut line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_frames_carry_the_id_and_the_api_range() {
        let frame = call_frame(
            r#"{"class":"Ljava/lang/StrictMath;","name":"sin","descriptor":"(D)D","receiver":null,"args":[]}"#,
            7,
            ApiRange { min: 21, max: 37 },
        );
        assert_eq!(
            frame,
            r#"{"id":7,"op":"call","api":{"min":21,"max":37},"class":"Ljava/lang/StrictMath;","name":"sin","descriptor":"(D)D","receiver":null,"args":[]}"#
        );
        let v = JsonValue::parse(&frame).unwrap();
        assert!(JdkRequest::from_json(&v).is_ok());
    }

    #[test]
    fn replies_must_answer_their_frame() {
        assert!(reply_of(br#"{"id":3,"reply":"void"}"#, 3).is_ok());
        let e = reply_of(br#"{"id":4,"reply":"void"}"#, 3).unwrap_err();
        assert!(e.contains("answers frame 4, not 3"), "{e}");
        assert!(reply_of(br#"{"reply":"void"}"#, 3).is_err());
        assert!(reply_of(b"{\"id\":3", 3).is_err());
        assert!(reply_of(&[0xff, 0xfe], 3).is_err());
    }

    #[test]
    fn standard_error_reaches_the_log_line_by_line() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let log: HelperLog = Arc::new(move |l| sink.lock().unwrap().push(l.to_owned()));
        let long = "x".repeat(MAX_LOG_LINE + 10);
        let input = format!("one\r\ntwo\n{long}\nlast");
        drain_lines(input.as_bytes(), &log);
        let got = lines.lock().unwrap().clone();
        assert_eq!(got.len(), 5, "{got:?}");
        assert_eq!(got[0], "one");
        assert_eq!(got[1], "two");
        assert_eq!(got[2].len(), MAX_LOG_LINE);
        assert_eq!(got[3], "x".repeat(10));
        assert_eq!(got[4], "last");
    }

    fn md5_with_updates(updates: usize) -> JdkRequest {
        use dexrs_plugin::{BuildStep, MemberRef};
        let digest = "Ljava/security/MessageDigest;";
        let mut build = vec![BuildStep {
            member: MemberRef::new(
                digest,
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            ),
            args: vec![WireValue::string("MD5")],
        }];
        build.extend((0..updates).map(|_| BuildStep {
            member: MemberRef::new(digest, "update", "(B)V"),
            args: vec![WireValue::Byte(1)],
        }));
        JdkRequest {
            member: MemberRef::new(digest, "digest", "()[B"),
            receiver: Some(WireValue::Object {
                ty: digest.into(),
                build,
            }),
            args: Vec::new(),
        }
    }

    #[test]
    fn requests_past_the_helpers_caps_are_found_before_sending() {
        use dexrs_plugin::MemberRef;
        // The helper's own step cap, counted over every recipe of the request.
        assert_eq!(over_caps(&md5_with_updates(MAX_RECIPE_STEPS - 1)), None);
        assert_eq!(
            over_caps(&md5_with_updates(MAX_RECIPE_STEPS)).as_deref(),
            Some("more than 4096 recipe steps")
        );
        // 1.8 million steps: refused from the request, never parsed by the helper.
        assert!(over_caps(&md5_with_updates(1_800_000)).is_some());
        let call = |args: Vec<WireValue>| JdkRequest {
            member: MemberRef::new("Ljava/lang/StrictMath;", "x", "([J)V"),
            receiver: None,
            args,
        };
        let longs = |n: usize| WireValue::Array(WireArray::Long(vec![0; n]));
        assert_eq!(
            over_caps(&call(vec![longs(MAX_VALUE_ELEMENTS + 1)])).as_deref(),
            Some("an argument longer than 2^24 elements")
        );
        let units = WireValue::String(vec![0x41; MAX_VALUE_ELEMENTS + 1].into());
        assert!(over_caps(&call(vec![units])).is_some());
        // The elements of all values count together.
        let half = MAX_REQUEST_ELEMENTS / 2;
        assert_eq!(over_caps(&call(vec![longs(half); 2])), None);
        assert_eq!(
            over_caps(&call(vec![longs(half); 3])).as_deref(),
            Some("more than 8388608 elements in one request")
        );
        // Values nested in a reference array count one by one.
        let nested = WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/Object;".into(),
            items: vec![WireValue::Int(1); MAX_REQUEST_VALUES],
        });
        assert_eq!(
            over_caps(&call(vec![nested])).as_deref(),
            Some("more than 262144 values in one request")
        );
    }

    #[test]
    fn options_default_to_the_contract_policy() {
        let opts = HelperOptions::new(
            HelperLaunch {
                program: "java".into(),
                args: Vec::new(),
                env: Vec::new(),
            },
            ApiRange { min: 1, max: 37 },
        );
        assert_eq!(opts.deadline, Duration::from_secs(60));
        assert_eq!(opts.retries, 3);
        assert_eq!(opts.max_frame, 256 << 20);
        assert!(format!("{opts:?}").contains("retries: 3"));
        let e = NoHelper::new("no java");
        assert_eq!(e.to_string(), "no java");
        assert_eq!(e.reason(), "no java");
    }

    #[test]
    fn session_frames_carry_op_id_and_session() {
        use dexrs_plugin::MemberRef;

        let open = session_open_frame(3, ApiRange { min: 21, max: 37 });
        assert_eq!(
            open,
            r#"{"id":3,"op":"session_open","api":{"min":21,"max":37}}"#
        );
        let call = SessionCall {
            member: MemberRef::new("Ljava/util/HashMap;", "size", "()I"),
            receiver: Some(SessionValue::Handle {
                id: 5,
                class: "Ljava/util/HashMap;".into(),
            }),
            args: Vec::new(),
        };
        let frame = session_call_frame(9, &call.to_json().to_json(), 4);
        assert_eq!(
            frame,
            r#"{"id":4,"op":"session_call","session":9,"class":"Ljava/util/HashMap;","name":"size","descriptor":"()I","receiver":{"t":"handle","id":5,"class":"Ljava/util/HashMap;"},"args":[]}"#
        );
        let v = JsonValue::parse(&frame).unwrap();
        assert_eq!(SessionCall::from_json(&v).unwrap(), call);
        assert_eq!(
            session_close_frame(9, 5),
            r#"{"id":5,"op":"session_close","session":9}"#
        );
    }

    #[test]
    fn real_jvm_session_gzip_hashmap_and_security_refusals() {
        use crate::jdkhelper::{JdkChoice, start_helper};
        use dexrs_plugin::MemberRef;

        let Ok(helper) = start_helper(
            &JdkChoice::Auto,
            ApiRange { min: 21, max: 37 },
            &quiet_log(),
        ) else {
            // Skip gracefully if no JDK 17+ is installed in the test environment.
            return;
        };
        assert_eq!(helper.session_protocol(), Some(HELPER_SESSION_PROTOCOL));

        let session_host: &dyn JdkSession = &helper;
        let sid = session_host.open_session().unwrap();

        let call = |cls: &str,
                    name: &str,
                    desc: &str,
                    receiver: Option<SessionValue>,
                    args: Vec<SessionValue>| {
            session_host
                .call(
                    sid,
                    &SessionCall {
                        member: MemberRef::new(cls, name, desc),
                        receiver,
                        args,
                    },
                )
                .unwrap()
        };

        // 1. Stateful GZIPOutputStream -> ByteArrayOutputStream -> GZIPInputStream round-trip.
        let payload: Vec<i8> = b"hello from dexrs JdkSession GZIP round-trip!"
            .iter()
            .map(|&b| b as i8)
            .collect();
        let SessionReply::Value(baos) = call(
            "Ljava/io/ByteArrayOutputStream;",
            "<init>",
            "()V",
            None,
            vec![],
        ) else {
            panic!("expected ByteArrayOutputStream handle");
        };
        assert!(matches!(baos, SessionValue::Handle { .. }));

        let SessionReply::Value(gzos) = call(
            "Ljava/util/zip/GZIPOutputStream;",
            "<init>",
            "(Ljava/io/OutputStream;)V",
            None,
            vec![baos.clone()],
        ) else {
            panic!("expected GZIPOutputStream handle");
        };
        assert_eq!(
            call(
                "Ljava/util/zip/GZIPOutputStream;",
                "write",
                "([B)V",
                Some(gzos.clone()),
                vec![SessionValue::Wire(WireValue::Array(WireArray::Byte(
                    payload.clone(),
                )))],
            ),
            SessionReply::Void
        );
        assert_eq!(
            call(
                "Ljava/util/zip/GZIPOutputStream;",
                "close",
                "()V",
                Some(gzos),
                vec![],
            ),
            SessionReply::Void
        );
        let SessionReply::Value(compressed) = call(
            "Ljava/io/ByteArrayOutputStream;",
            "toByteArray",
            "()[B",
            Some(baos),
            vec![],
        ) else {
            panic!("expected compressed byte[]");
        };
        assert!(matches!(
            compressed,
            SessionValue::Wire(WireValue::Array(WireArray::Byte(_)))
        ));

        let SessionReply::Value(bais) = call(
            "Ljava/io/ByteArrayInputStream;",
            "<init>",
            "([B)V",
            None,
            vec![compressed],
        ) else {
            panic!("expected ByteArrayInputStream handle");
        };
        let SessionReply::Value(gzis) = call(
            "Ljava/util/zip/GZIPInputStream;",
            "<init>",
            "(Ljava/io/InputStream;)V",
            None,
            vec![bais],
        ) else {
            panic!("expected GZIPInputStream handle");
        };
        let round_trip = call(
            "Ljava/util/zip/GZIPInputStream;",
            "readAllBytes",
            "()[B",
            Some(gzis),
            vec![],
        );
        assert_eq!(
            round_trip,
            SessionReply::Value(SessionValue::Wire(WireValue::Array(WireArray::Byte(
                payload
            ))))
        );

        // 2. Stateful HashMap round-trip.
        let SessionReply::Value(map) = call("Ljava/util/HashMap;", "<init>", "()V", None, vec![])
        else {
            panic!("expected HashMap handle");
        };
        call(
            "Ljava/util/HashMap;",
            "put",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            Some(map.clone()),
            vec![
                SessionValue::Wire(WireValue::string("answer")),
                SessionValue::Wire(WireValue::string("42")),
            ],
        );
        assert_eq!(
            call(
                "Ljava/util/HashMap;",
                "get",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
                Some(map.clone()),
                vec![SessionValue::Wire(WireValue::string("answer"))],
            ),
            SessionReply::Value(SessionValue::Wire(WireValue::string("42")))
        );
        assert_eq!(
            call(
                "Ljava/util/HashMap;",
                "size",
                "()I",
                Some(map.clone()),
                vec![]
            ),
            SessionReply::Value(SessionValue::Wire(WireValue::Int(1)))
        );

        // 3. Security boundary: java.io.File and java.lang.Runtime MUST be refused.
        let file_reply = call(
            "Ljava/io/File;",
            "<init>",
            "(Ljava/lang/String;)V",
            None,
            vec![SessionValue::Wire(WireValue::string("/etc/passwd"))],
        );
        assert!(
            matches!(&file_reply, SessionReply::Refused(r) if r.contains("whitelist")),
            "{file_reply:?}"
        );
        let rt_reply = call(
            "Ljava/lang/Runtime;",
            "getRuntime",
            "()Ljava/lang/Runtime;",
            None,
            vec![],
        );
        assert!(
            matches!(&rt_reply, SessionReply::Refused(r) if r.contains("whitelist")),
            "{rt_reply:?}"
        );

        // 4. Closing the session drops handles and fails closed on subsequent calls/closes.
        session_host.close_session(sid).unwrap();
        let after_close_err = session_host
            .call(
                sid,
                &SessionCall {
                    member: MemberRef::new("Ljava/util/HashMap;", "size", "()I"),
                    receiver: Some(map),
                    args: vec![],
                },
            )
            .unwrap_err();
        assert!(
            after_close_err.message().contains("closed session"),
            "{after_close_err}"
        );
        let double_close_err = session_host.close_session(sid).unwrap_err();
        assert!(
            double_close_err.message().contains("closed session"),
            "{double_close_err}"
        );

        // 5. Protocol v1 JdkOracle remains 100% functional on the same helper.
        let v1 = JdkOracle::call(
            &helper,
            &JdkRequest {
                member: MemberRef::new("Ljava/lang/StrictMath;", "sin", "(D)D"),
                receiver: None,
                args: vec![WireValue::Double(0.0_f64.to_bits())],
            },
        )
        .unwrap();
        assert_eq!(v1, JdkReply::Value(WireValue::Double(0.0_f64.to_bits())));
    }
}
