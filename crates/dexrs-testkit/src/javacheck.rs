//! The JDK on this machine, `tools/javacheck` built once per test process, and the Java
//! fixture sets compiled the way `scripts/build-fixtures.sh` compiles them.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use crate::json::JsonValue;
use crate::workspace_root;

/// The oldest JDK feature release javacheck runs on (`docs/DECOMPILE.md` §13.1).
pub const MIN_JDK_FEATURE: u32 = 17;

/// A JDK: its `java` and `javac` and the version `javac -version` reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jdk {
    /// The `java` launcher.
    pub java: PathBuf,
    /// The `javac` compiler.
    pub javac: PathBuf,
    /// The version text, e.g. `25.0.3`.
    pub version: String,
    /// The feature release, e.g. 25.
    pub feature: u32,
}

/// The JDK the oracle tools use: `$JAVACHECK_JAVA_HOME/bin` when that variable is set, else
/// the `java` and `javac` on `PATH`. `Err` says why there is none: no `javac`, or one older
/// than [`MIN_JDK_FEATURE`].
pub fn jdk() -> Result<&'static Jdk, &'static str> {
    static JDK: OnceLock<Result<Jdk, String>> = OnceLock::new();
    JDK.get_or_init(find_jdk).as_ref().map_err(String::as_str)
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn find_jdk() -> Result<Jdk, String> {
    let (java, javac) = match std::env::var_os("JAVACHECK_JAVA_HOME") {
        Some(home) => {
            let bin = PathBuf::from(home).join("bin");
            (bin.join("java"), bin.join("javac"))
        }
        None => (
            on_path("java").ok_or("no java on PATH")?,
            on_path("javac").ok_or("no javac on PATH (a JRE is not enough)")?,
        ),
    };
    if !javac.is_file() || !java.is_file() {
        return Err(format!(
            "no JDK at {} (JAVACHECK_JAVA_HOME)",
            javac.display()
        ));
    }
    let out = Command::new(&javac)
        .arg("-version")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", javac.display()))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let version = text
        .split_whitespace()
        .skip_while(|w| *w != "javac")
        .nth(1)
        .ok_or_else(|| format!("{} -version printed {text:?}", javac.display()))?
        .to_string();
    let feature = jdk_feature(&version)
        .ok_or_else(|| format!("cannot read the javac version {version:?}"))?;
    if feature < MIN_JDK_FEATURE {
        return Err(format!(
            "{} is version {version}; javacheck needs {MIN_JDK_FEATURE} or newer",
            javac.display()
        ));
    }
    Ok(Jdk {
        java,
        javac,
        version,
        feature,
    })
}

/// The feature release of a Java version string: 8 for `1.8.0_412`, 25 for `25.0.3` or
/// `25-ea`.
pub fn jdk_feature(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '-', '+', '_']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

/// How [`Javacheck::run`] and [`Javacheck::run_with_timeout`] run a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavacheckMode {
    /// A fresh `java -cp <classes> javacheck.Main <command> <input>` per call: what
    /// `DEXRS_JAVACHECK_ONESHOT=1` selects.
    OneShot,
    /// A request to a long-lived `javacheck serve` process of the tool's pool (the default for
    /// `parse`, `compile`, `exec` and `probe`; any other command runs one-shot).
    Server,
}

impl JavacheckMode {
    /// The mode of this process: [`OneShot`](Self::OneShot) when `DEXRS_JAVACHECK_ONESHOT`
    /// is `1`, else [`Server`](Self::Server). Read once.
    pub fn from_env() -> Self {
        static MODE: OnceLock<JavacheckMode> = OnceLock::new();
        *MODE.get_or_init(|| {
            if std::env::var_os("DEXRS_JAVACHECK_ONESHOT").is_some_and(|v| v == "1") {
                Self::OneShot
            } else {
                Self::Server
            }
        })
    }
}

/// The commands `javacheck serve` runs.
const SERVED: [&str; 4] = ["parse", "compile", "exec", "probe"];

/// The most of a server's own standard error kept for a failure report: what the JVM writes
/// outside any request (its requests' standard error goes to a file per request).
const SERVER_STDERR_TAIL: usize = 64 * 1024;

/// One `javacheck serve` process: its standard input for requests, a thread that reads its
/// answer lines, and one that keeps the tail of its own standard error.
#[derive(Debug)]
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    stderr: Arc<Mutex<Vec<u8>>>,
    /// Set by the standard error reader once the pipe is closed.
    stderr_closed: Arc<AtomicBool>,
    ready: bool,
}

impl Server {
    /// Kills the process and waits for it, returning its exit status.
    fn kill(mut self) -> Option<ExitStatus> {
        let _ = self.child.kill();
        self.child.wait().ok()
    }

    /// Waits for a process that is exiting by itself, killing it after `grace`, and returns
    /// its exit status.
    fn wait_exit(&mut self, grace: Duration) -> Option<ExitStatus> {
        let start = Instant::now();
        while start.elapsed() < grace {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        let _ = self.child.kill();
        self.child.wait().ok()
    }

    /// [`wait_exit`](Self::wait_exit) for a server given up on.
    fn reap(mut self, grace: Duration) -> Option<ExitStatus> {
        self.wait_exit(grace)
    }

    /// [`reap`](Self::reap), with the tail of standard error once the pipe has closed.
    fn reap_with_tail(mut self, grace: Duration) -> (Option<ExitStatus>, Vec<u8>) {
        let status = self.wait_exit(grace);
        (status, self.stderr_tail())
    }

    /// What the process wrote to its own standard error since the last request began. For a
    /// process that has ended, waits a moment for the reader to see the end of the pipe.
    fn stderr_tail(&self) -> Vec<u8> {
        let start = Instant::now();
        while !self.stderr_closed.load(Ordering::Acquire)
            && start.elapsed() < Duration::from_secs(2)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.stderr.lock().map(|b| b.clone()).unwrap_or_default()
    }
}

/// The exit status a process ends with when it calls `exit(code)`.
#[cfg(unix)]
fn exit_status(code: i64) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(((code & 0xff) as i32) << 8)
}

/// The exit status a process ends with when it calls `exit(code)`.
#[cfg(windows)]
fn exit_status(code: i64) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

/// What a call reads back: the exit status, standard output and standard error of the
/// command, as a one-shot process would have left them.
type Outcome = (ExitStatus, Vec<u8>, Vec<u8>);

/// `tools/javacheck`, built for this test process: the command line that runs it, what
/// `javacheck version` reported, and the pool of `javacheck serve` processes that
/// [`run`](Self::run) uses.
#[derive(Debug)]
pub struct Javacheck {
    jdk: &'static Jdk,
    classes: PathBuf,
    version: JsonValue,
    pool: Arc<Pool>,
}

/// How long a server may stay idle in its pool before it is stopped. A server keeps the heap
/// of the largest request it ran; one that no call needs gives it back this way.
const IDLE_LIMIT: Duration = Duration::from_secs(30);

/// How often a pool looks for servers idle past [`IDLE_LIMIT`].
const REAP_EVERY: Duration = Duration::from_secs(5);

/// The `javacheck serve` processes of a [`Javacheck`], and what they have done.
#[derive(Debug)]
struct Pool {
    /// The most idle servers kept: [`pool_cap`] unless a test chose another.
    cap: usize,
    /// How long a server may stay idle: [`IDLE_LIMIT`] unless a test chose another.
    idle_limit: Duration,
    /// Idle servers, each with the moment it went idle. A call takes one (or starts one) and
    /// puts it back after a clean answer, unless the pool already holds `cap` idle ones; a
    /// server idle for `idle_limit` is stopped.
    idle: Mutex<Vec<(Server, Instant)>>,
    /// The process id of every server started.
    pids: Mutex<Vec<u32>>,
    /// Requests answered by a server.
    served: AtomicU64,
    /// Servers started.
    started: AtomicU64,
    /// Servers given up on: timed out, dead, answering garbage, or ended by an internal error.
    dropped: AtomicU64,
    /// Healthy servers stopped: idle for `idle_limit`, or one more than `cap`.
    retired: AtomicU64,
    /// Set once the thread that stops idle servers runs.
    reaper: OnceLock<()>,
}

impl Pool {
    fn new(cap: usize, idle_limit: Duration) -> Self {
        Pool {
            cap: cap.max(1),
            idle_limit,
            idle: Mutex::new(Vec::new()),
            pids: Mutex::new(Vec::new()),
            served: AtomicU64::new(0),
            started: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            retired: AtomicU64::new(0),
            reaper: OnceLock::new(),
        }
    }

    /// An idle server that is still running, or `None`. Servers that ended while idle are
    /// reaped and counted dropped.
    fn take(&self) -> Option<Server> {
        loop {
            let (mut server, _) = self.idle.lock().ok()?.pop()?;
            if matches!(server.child.try_wait(), Ok(None)) {
                return Some(server);
            }
            self.dropped.fetch_add(1, Ordering::Relaxed);
            let _ = server.kill();
        }
    }

    /// Puts a server that answered cleanly back, or stops it when the pool already holds
    /// `cap` idle servers.
    fn put_back(self: &Arc<Self>, server: Server) {
        let surplus = match self.idle.lock() {
            Ok(mut idle) if idle.len() < self.cap => {
                idle.push((server, Instant::now()));
                None
            }
            _ => Some(server),
        };
        if let Some(server) = surplus {
            self.retired.fetch_add(1, Ordering::Relaxed);
            let _ = server.kill();
        }
        self.reaper.get_or_init(|| {
            let pool = Arc::downgrade(self);
            let every = REAP_EVERY.min(self.idle_limit / 2);
            // Without the thread, idle servers stay until the process ends, as they would
            // under a pool with no idle limit.
            let _ = std::thread::Builder::new()
                .name("javacheck-pool-reaper".to_string())
                .spawn(move || {
                    loop {
                        std::thread::sleep(every);
                        let Some(live) = pool.upgrade() else { break };
                        live.stop_idle();
                    }
                });
        });
    }

    /// Stops the servers idle for `idle_limit` or longer.
    fn stop_idle(&self) {
        let expired: Vec<(Server, Instant)> = match self.idle.lock() {
            Ok(mut idle) => {
                let (expired, kept) = idle
                    .drain(..)
                    .partition(|(_, since)| since.elapsed() >= self.idle_limit);
                *idle = kept;
                expired
            }
            Err(_) => Vec::new(),
        };
        for (server, _) in expired {
            self.retired.fetch_add(1, Ordering::Relaxed);
            let _ = server.kill();
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if let Ok(idle) = self.idle.get_mut() {
            for (server, _) in idle.drain(..) {
                let _ = server.kill();
            }
        }
    }
}

/// The most idle servers a pool keeps: the number of test threads, `RUST_TEST_THREADS` or
/// else libtest's default, the available parallelism.
fn pool_cap() -> usize {
    static CAP: OnceLock<usize> = OnceLock::new();
    *CAP.get_or_init(|| {
        std::env::var("RUST_TEST_THREADS")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
            .or_else(|| {
                std::thread::available_parallelism()
                    .ok()
                    .map(std::num::NonZeroUsize::get)
            })
            .unwrap_or(1)
    })
}

/// What the `javacheck serve` pool of a [`Javacheck`] has done in this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerStats {
    /// Requests a server answered.
    pub served: u64,
    /// Servers started.
    pub started: u64,
    /// Servers given up on: killed at a timeout, found dead, answering garbage, or ended by
    /// an internal error. The next call that finds no idle server starts a new one.
    pub dropped: u64,
    /// Healthy servers stopped: idle for 30 s, or put back to a pool that already held as
    /// many idle servers as there are test threads.
    pub retired: u64,
}

impl Javacheck {
    /// The command line that runs javacheck, without its subcommand:
    /// `java -cp <classes> javacheck.Main`.
    pub fn command_line(&self) -> Vec<OsString> {
        vec![
            self.jdk.java.clone().into_os_string(),
            "-cp".into(),
            self.classes.clone().into_os_string(),
            "javacheck.Main".into(),
        ]
    }

    /// A [`Command`] for [`command_line`](Self::command_line), ready for a subcommand.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.jdk.java);
        c.arg("-cp").arg(&self.classes).arg("javacheck.Main");
        c
    }

    /// The JDK javacheck runs on.
    pub fn jdk(&self) -> &'static Jdk {
        self.jdk
    }

    /// The directory holding the compiled tool.
    pub fn classes(&self) -> &Path {
        &self.classes
    }

    /// What `javacheck version` printed: `version`, `feature`, `vendor`, `vm` and `home` of
    /// the running JDK.
    pub fn version(&self) -> &JsonValue {
        &self.version
    }

    /// What the pool of `javacheck serve` processes has done in this process.
    pub fn server_stats(&self) -> ServerStats {
        ServerStats {
            served: self.pool.served.load(Ordering::Relaxed),
            started: self.pool.started.load(Ordering::Relaxed),
            dropped: self.pool.dropped.load(Ordering::Relaxed),
            retired: self.pool.retired.load(Ordering::Relaxed),
        }
    }

    /// This tool with a pool of servers and counters of its own, for a test that counts what
    /// the pool does or kills its servers while other tests of the process use the pool of
    /// [`javacheck`]. Its idle servers stop when it is dropped.
    #[must_use]
    pub fn with_own_pool(&self) -> Javacheck {
        self.with_own_pool_limits(pool_cap(), IDLE_LIMIT)
    }

    /// [`with_own_pool`](Self::with_own_pool) that keeps at most `cap` idle servers (at
    /// least one) and stops a server idle for `idle_limit`, for a test of those limits.
    #[must_use]
    pub fn with_own_pool_limits(&self, cap: usize, idle_limit: Duration) -> Javacheck {
        Javacheck {
            jdk: self.jdk,
            classes: self.classes.clone(),
            version: self.version.clone(),
            pool: Arc::new(Pool::new(cap, idle_limit)),
        }
    }

    /// The process ids of the servers this tool's pool has started, running or not.
    pub fn server_pids(&self) -> Vec<u32> {
        self.pool.pids.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Kills a server given up on, counting it.
    fn drop_server(&self, server: Server) -> Option<ExitStatus> {
        self.pool.dropped.fetch_add(1, Ordering::Relaxed);
        server.kill()
    }

    /// Runs `javacheck <command>` on `input` (written to a temporary file) and reads the
    /// JSON it prints. `Err` holds the exit status and standard error when it fails, or the
    /// reason its output does not parse. Standard error of a successful run is dropped.
    /// Waits as long as the command runs; [`run_with_timeout`](Self::run_with_timeout)
    /// bounds the wait. The command runs in the mode of [`JavacheckMode::from_env`].
    pub fn run(&self, command: &str, input: &JsonValue) -> Result<JsonValue, String> {
        self.run_bounded(command, input, None)
    }

    /// [`run`](Self::run) that gives up after `timeout`: javacheck (the one-shot process, or
    /// the server running the request) is killed and `Err` says so, with what it had written
    /// to standard error, so that a test fails instead of hanging. javacheck's child JVM
    /// stops by itself at its next answer once javacheck is gone. For `exec`, its
    /// `budget_ms` input ends the run with a partial result instead.
    pub fn run_with_timeout(
        &self,
        command: &str,
        input: &JsonValue,
        timeout: Duration,
    ) -> Result<JsonValue, String> {
        self.run_bounded(command, input, Some(timeout))
    }

    fn run_bounded(
        &self,
        command: &str,
        input: &JsonValue,
        timeout: Option<Duration>,
    ) -> Result<JsonValue, String> {
        let text = self.run_text(JavacheckMode::from_env(), command, input, timeout)?;
        JsonValue::parse(&text).map_err(|e| format!("javacheck {command} printed bad JSON: {e}"))
    }

    /// [`run`](Self::run) in the given mode, bounded by `timeout` when there is one, and
    /// returning the JSON text exactly as javacheck printed it. The errors are those of
    /// `run`, but for one that does not parse.
    pub fn run_text(
        &self,
        mode: JavacheckMode,
        command: &str,
        input: &JsonValue,
        timeout: Option<Duration>,
    ) -> Result<String, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let file = std::env::temp_dir().join(format!(
            "javacheck-{}-{}.json",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&file, input.to_json())
            .map_err(|e| format!("write {}: {e}", file.display()))?;
        let served = mode == JavacheckMode::Server && SERVED.contains(&command);
        let result = if served {
            self.serve_file(command, &file, timeout)
        } else {
            self.run_file(command, &file, timeout)
        };
        let _ = std::fs::remove_file(&file);
        let (status, stdout, stderr) = result?;
        if !status.success() {
            return Err(format!(
                "javacheck {command} failed ({status}): {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        String::from_utf8(stdout)
            .map_err(|e| format!("javacheck {command} printed invalid UTF-8: {e}"))
    }

    /// Runs `javacheck <command> <file>` and collects its exit status, standard output and
    /// standard error, killing it after `timeout`.
    fn run_file(
        &self,
        command: &str,
        file: &Path,
        timeout: Option<Duration>,
    ) -> Result<Outcome, String> {
        let mut child = self
            .command()
            .arg(command)
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("run javacheck {command}: {e}"))?;
        // Both pipes are drained on threads of their own, so that neither fills up while
        // the other is read. javacheck's child JVM inherits standard error, so that pipe
        // can stay open for a moment after javacheck itself is gone: the readers report
        // through channels and are given up on rather than joined.
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                if let Some(mut p) = pipe {
                    let _ = p.read_to_end(&mut bytes);
                }
                let _ = tx.send(bytes);
            });
            rx
        };
        let stdout = drain(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let stderr = drain(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("wait for javacheck {command}: {e}"));
                }
            }
            if let Some(limit) = timeout {
                if start.elapsed() >= limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    let err = stderr
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap_or_default();
                    return Err(timed_out(command, limit, &err));
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // javacheck kills its child JVM before it exits, so the pipes close promptly; the
        // bound only guards against a child that outlives it.
        let grace = Duration::from_secs(60);
        let out = stdout
            .recv_timeout(grace)
            .map_err(|_| format!("javacheck {command}: standard output stayed open"))?;
        let err = stderr.recv_timeout(grace).unwrap_or_default();
        Ok((status, out, err))
    }

    /// Starts a `javacheck serve` process.
    fn spawn_server(&self) -> std::io::Result<Server> {
        let mut child = self
            .command()
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        self.pool.started.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut pids) = self.pool.pids.lock() {
            pids.push(child.id());
        }
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other("no pipes to javacheck serve"));
        };
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let tail = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&tail);
        let closed = Arc::new(AtomicBool::new(false));
        let closed_flag = Arc::clone(&closed);
        std::thread::spawn(move || {
            let mut stderr = stderr;
            let mut buf = [0u8; 8192];
            while let Ok(n) = stderr.read(&mut buf) {
                let Some(bytes) = buf.get(..n).filter(|b| !b.is_empty()) else {
                    break;
                };
                if let Ok(mut t) = sink.lock() {
                    t.extend_from_slice(bytes);
                    let excess = t.len().saturating_sub(SERVER_STDERR_TAIL);
                    t.drain(..excess);
                }
            }
            closed_flag.store(true, Ordering::Release);
        });
        Ok(Server {
            child,
            stdin,
            lines,
            stderr: tail,
            stderr_closed: closed,
            ready: false,
        })
    }

    /// Runs `javacheck <command> <file>` as a request to a server and collects what the
    /// one-shot process would have left: its exit status, standard output and standard
    /// error. A server that times out, dies or answers anything but a status line is killed
    /// (the next call starts a fresh one) and the call fails as a one-shot run that ended
    /// that way fails.
    fn serve_file(
        &self,
        command: &str,
        file: &Path,
        timeout: Option<Duration>,
    ) -> Result<Outcome, String> {
        let out_file = file.with_extension("out");
        let err_file = file.with_extension("err");
        let (Some(input), Some(stdout), Some(stderr)) =
            (file.to_str(), out_file.to_str(), err_file.to_str())
        else {
            // A request names its files in JSON, which needs UTF-8 paths.
            return self.run_file(command, file, timeout);
        };
        let mut request = JsonValue::object([
            ("command", JsonValue::str(command)),
            ("input", JsonValue::str(input)),
            ("stdout", JsonValue::str(stdout)),
            ("stderr", JsonValue::str(stderr)),
        ])
        .to_json();
        request.push('\n');
        // The server appends to the file (its child JVMs too): start it empty, so that no
        // earlier process's leftover reaches this call's error.
        if let Err(e) = std::fs::File::create(&err_file) {
            return Err(format!("create {}: {e}", err_file.display()));
        }
        let result = self.serve_request(command, &request, &out_file, &err_file, timeout);
        let _ = std::fs::remove_file(&out_file);
        let _ = std::fs::remove_file(&err_file);
        result
    }

    /// Writes `request` to an idle server, or to a new one when there is none. A request that
    /// cannot be written reached no server, so it goes to a fresh one, once.
    fn send(&self, command: &str, request: &str) -> Result<Server, String> {
        let mut pooled = self.pool.take();
        for _ in 0..2 {
            let mut server = match pooled.take() {
                Some(s) => s,
                None => self
                    .spawn_server()
                    .map_err(|e| format!("run javacheck {command}: {e}"))?,
            };
            if let Ok(mut t) = server.stderr.lock() {
                t.clear();
            }
            let sent = server
                .stdin
                .write_all(request.as_bytes())
                .and_then(|()| server.stdin.flush());
            if sent.is_ok() {
                return Ok(server);
            }
            let _ = self.drop_server(server);
        }
        Err(format!(
            "run javacheck {command}: cannot write a request to javacheck serve"
        ))
    }

    fn serve_request(
        &self,
        command: &str,
        request: &str,
        out_file: &Path,
        err_file: &Path,
        timeout: Option<Duration>,
    ) -> Result<Outcome, String> {
        let start = Instant::now();
        let read_err = || std::fs::read(err_file).unwrap_or_default();
        let mut server = self.send(command, request)?;
        loop {
            let wait = match timeout {
                Some(limit) => {
                    let Some(left) = limit.checked_sub(start.elapsed()) else {
                        let _ = self.drop_server(server);
                        return Err(timed_out(command, limit, &read_err()));
                    };
                    left
                }
                None => Duration::from_secs(24 * 3600),
            };
            let line = match server.lines.recv_timeout(wait) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    // The server died in the middle of the request: the call fails with the
                    // status it ended with, as a one-shot run that died would.
                    self.pool.dropped.fetch_add(1, Ordering::Relaxed);
                    let mut err = read_err();
                    let (status, tail) = server.reap_with_tail(Duration::from_secs(5));
                    err.extend(tail);
                    return Ok(died(status, &err));
                }
            };
            if !server.ready && line == r#"{"ready":true}"# {
                server.ready = true;
                continue;
            }
            let code = JsonValue::parse(&line)
                .ok()
                .and_then(|v| v.get("status").and_then(JsonValue::as_i64))
                .filter(|_| server.ready);
            let Some(code) = code else {
                let mut err = format!("javacheck serve answered {line:?}\n").into_bytes();
                err.extend(read_err());
                self.pool.dropped.fetch_add(1, Ordering::Relaxed);
                let (status, tail) = server.reap_with_tail(Duration::ZERO);
                err.extend(tail);
                return Ok(died(status, &err));
            };
            self.pool.served.fetch_add(1, Ordering::Relaxed);
            // A failed run's standard output is not read, as for a one-shot run.
            let out = match std::fs::read(out_file) {
                Ok(bytes) => Ok(bytes),
                Err(_) if code != 0 => Ok(Vec::new()),
                Err(e) => Err(format!(
                    "javacheck {command}: read {}: {e}",
                    out_file.display()
                )),
            };
            let err = read_err();
            if code == 3 {
                // After an internal error the server exits by itself: whatever went wrong
                // (javac's own StackOverflowError or OutOfMemoryError among them) may have
                // left state behind that no later request should meet.
                self.pool.dropped.fetch_add(1, Ordering::Relaxed);
                let _ = server.reap(Duration::from_secs(30));
            } else {
                self.pool.put_back(server);
            }
            return Ok((exit_status(code), out?, err));
        }
    }
}

/// The error of a call that ran past its timeout, with the standard error it had written.
fn timed_out(command: &str, limit: Duration, stderr: &[u8]) -> String {
    format!(
        "javacheck {command} did not finish within {:.1} s and was killed: {}",
        limit.as_secs_f64(),
        String::from_utf8_lossy(stderr)
    )
}

/// The outcome of a call whose server died or answered garbage: the status it ended with
/// (a failure even when it ended with 0, since it gave no answer) and the standard error.
fn died(status: Option<ExitStatus>, stderr: &[u8]) -> Outcome {
    let status = status.filter(|s| !s.success()).unwrap_or(exit_status(3));
    (status, Vec::new(), stderr.to_vec())
}

/// Removes the request files (`javacheck-<pid>-<seq>.json`, `.out`, `.err` in the temporary
/// directory) that a test process left when it was killed in the middle of a call: those of
/// a process that no longer runs, untouched for ten minutes. Linux only, since it asks
/// `/proc` whether the process runs.
fn sweep_stale_requests() {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let Some((pid, seq, ext)) = name
                .to_str()
                .and_then(|n| n.strip_prefix("javacheck-"))
                .and_then(|n| n.rsplit_once('.'))
                .and_then(|(stem, ext)| stem.split_once('-').map(|(p, s)| (p, s, ext)))
            else {
                continue;
            };
            let ours = matches!(ext, "json" | "out" | "err")
                && pid.parse::<u32>().is_ok()
                && seq.parse::<u64>().is_ok();
            if !ours || Path::new("/proc").join(pid).exists() {
                continue;
            }
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= Duration::from_secs(600));
            if stale {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// `tools/javacheck` built once per test process with the JDK of [`jdk`], into
/// `tools/javacheck/build/rust-<hash>` (one directory per content of the sources, the build
/// script and the JDK version, so concurrent test processes share it safely: each builds
/// into a directory of its own and renames it into place). `Err` says why there is no JDK
/// 17 or newer; a JDK that fails to build the tool panics, since that is a bug.
pub fn javacheck() -> Result<&'static Javacheck, &'static str> {
    static TOOL: OnceLock<Result<Javacheck, String>> = OnceLock::new();
    TOOL.get_or_init(|| {
        let jdk = jdk().map_err(str::to_string)?;
        let classes = build_javacheck(jdk).unwrap_or_else(|e| panic!("build javacheck: {e}"));
        let mut tool = Javacheck {
            jdk,
            classes,
            version: JsonValue::Null,
            pool: Arc::new(Pool::new(pool_cap(), IDLE_LIMIT)),
        };
        sweep_stale_requests();
        let out = tool
            .command()
            .arg("version")
            .output()
            .unwrap_or_else(|e| panic!("run javacheck version: {e}"));
        assert!(
            out.status.success(),
            "javacheck version: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        tool.version = JsonValue::parse(&String::from_utf8_lossy(&out.stdout))
            .unwrap_or_else(|e| panic!("javacheck version printed bad JSON: {e}"));
        Ok(tool)
    })
    .as_ref()
    .map_err(String::as_str)
}

/// [`javacheck`], or `None` after printing `skipping <test>: <reason>` when this machine
/// has no JDK 17 or newer.
pub fn javacheck_or_skip(test: &str) -> Option<&'static Javacheck> {
    match javacheck() {
        Ok(tool) => Some(tool),
        Err(reason) => {
            // Test support: the skip and its reason belong in the test output.
            #[allow(clippy::print_stderr)]
            {
                eprintln!("skipping {test}: {reason}");
            }
            None
        }
    }
}

/// FNV-1a, enough to name a build directory after its inputs.
pub(crate) fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn build_javacheck(jdk: &Jdk) -> Result<PathBuf, String> {
    let root = workspace_root().join("tools").join("javacheck");
    let script = root.join("build.sh");
    let src = root.join("src").join("javacheck");
    let mut sources: Vec<PathBuf> = std::fs::read_dir(&src)
        .map_err(|e| format!("read {}: {e}", src.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "java"))
        .collect();
    sources.sort();
    let mut hash = fnv1a(
        0xcbf2_9ce4_8422_2325,
        jdk.javac.to_string_lossy().as_bytes(),
    );
    hash = fnv1a(hash, jdk.version.as_bytes());
    for p in std::iter::once(&script).chain(&sources) {
        let bytes = std::fs::read(p).map_err(|e| format!("read {}: {e}", p.display()))?;
        hash = fnv1a(hash, p.to_string_lossy().as_bytes());
        hash = fnv1a(hash, &bytes);
    }
    let build = root.join("build");
    let dir = build.join(format!("rust-{hash:016x}"));
    let done = |d: &Path| d.join("javacheck").join("Main.class").is_file();
    if done(&dir) {
        return Ok(dir);
    }
    std::fs::create_dir_all(&build).map_err(|e| format!("create {}: {e}", build.display()))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = build.join(format!(".tmp-{}-{nanos}", std::process::id()));
    let out = Command::new("bash")
        .arg(&script)
        .arg(&tmp)
        .env("JAVAC", &jdk.javac)
        .output()
        .map_err(|e| format!("run {}: {e}", script.display()))?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!(
            "{} failed ({}): {}{}",
            script.display(),
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    match std::fs::rename(&tmp, &dir) {
        Ok(()) => Ok(dir),
        // Another process put the same build in place first.
        Err(_) if done(&dir) => {
            let _ = std::fs::remove_dir_all(&tmp);
            Ok(dir)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            Err(format!(
                "rename {} to {}: {e}",
                tmp.display(),
                dir.display()
            ))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The Java fixture sets

/// The directory of the sources of fixture set `set` of language `lang` (`java`, `kotlin`,
/// `smali`): `fixtures/src/<lang>/<set>`.
pub fn fixture_src_dir(lang: &str, set: &str) -> PathBuf {
    workspace_root()
        .join("fixtures")
        .join("src")
        .join(lang)
        .join(set)
}

/// The Java fixture sets: the directories under `fixtures/src/java`, sorted.
pub fn java_fixture_sets() -> Vec<String> {
    let dir = workspace_root().join("fixtures").join("src").join("java");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut sets: Vec<String> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    sets.sort();
    sets
}

/// The lines of a per-set override file (`javac.flags`, `d8.flags`, `jvm.flags`, `api`, ...)
/// as `scripts/build-fixtures.sh` reads them: every line except blank ones and those whose
/// first non-blank character is `#`, unchanged; empty when the file is absent.
pub fn fixture_set_flags(lang: &str, set: &str, file: &str) -> Vec<String> {
    let path = fixture_src_dir(lang, set).join(file);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.is_empty() && !t.starts_with('#')
        })
        .map(str::to_string)
        .collect()
}

/// The sources the fixture build compiles for Java set `set`: every `.java` file under
/// `fixtures/src/java/<set>` except those in its `harness/` directory, in byte order of
/// their paths.
pub fn java_fixture_sources(set: &str) -> Vec<PathBuf> {
    java_files(&fixture_src_dir("java", set), true)
}

/// The execution oracle's drivers of Java set `set`: the `.java` files under
/// `fixtures/src/java/<set>/harness`, in byte order of their paths (empty when there is no
/// such directory).
pub fn java_fixture_harness_sources(set: &str) -> Vec<PathBuf> {
    java_files(&fixture_src_dir("java", set).join("harness"), false)
}

fn java_files(root: &Path, skip_harness: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                if !(skip_harness && dir == root && e.file_name() == "harness") {
                    stack.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "java") {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    out
}

/// The javac arguments of the fixture command for Java set `set`, without `-d` and the
/// sources: `-g -parameters --release 17 -encoding UTF-8 -Xlint:none` and the set's
/// `javac.flags`.
pub fn java_fixture_javac_args(set: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "-g",
        "-parameters",
        "--release",
        "17",
        "-encoding",
        "UTF-8",
        "-Xlint:none",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    args.extend(fixture_set_flags("java", set, "javac.flags"));
    args
}

/// Compiles the original classes of Java fixture set `set` into `out` (created when
/// missing) with the fixture build's command and `jdk`'s javac. `Err` holds javac's
/// output.
pub fn compile_java_fixture(jdk: &Jdk, set: &str, out: &Path) -> Result<(), String> {
    let sources = java_fixture_sources(set);
    if sources.is_empty() {
        return Err(format!("no Java sources in fixture set {set}"));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let result = Command::new(&jdk.javac)
        .args(java_fixture_javac_args(set))
        .arg("-d")
        .arg(out)
        .args(&sources)
        .output()
        .map_err(|e| format!("run {}: {e}", jdk.javac.display()))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "javac for fixture set {set} failed ({}): {}{}",
            result.status,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// Scratch space

/// A fresh directory under the system temporary directory, removed with its contents when
/// dropped, unless `DEXRS_KEEP_SCRATCH` is set (then its path is kept for inspection).
#[derive(Debug)]
pub struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    /// A new empty directory whose name starts with `dexrs-<prefix>-`. Panics when it cannot
    /// be created.
    pub fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let path = std::env::temp_dir().join(format!(
            "dexrs-{prefix}-{}-{nanos}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("create {}: {e}", path.display()));
        Self { path }
    }

    /// The directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `path` joined onto the directory.
    pub fn join(&self, path: impl AsRef<Path>) -> PathBuf {
        self.path.join(path)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if std::env::var_os("DEXRS_KEEP_SCRATCH").is_none() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// Copies the directory tree `from` into `to` (created), files and directories only.
pub fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_releases() {
        assert_eq!(jdk_feature("25.0.3"), Some(25));
        assert_eq!(jdk_feature("17"), Some(17));
        assert_eq!(jdk_feature("21-ea"), Some(21));
        assert_eq!(jdk_feature("1.8.0_412"), Some(8));
        assert_eq!(jdk_feature("x"), None);
    }

    #[test]
    fn java_fixture_sources_skip_the_harness_and_keep_byte_order() {
        let sets = java_fixture_sets();
        assert!(sets.iter().any(|s| s == "arith") && sets.iter().any(|s| s == "java17"));
        let java17 = java_fixture_sources("java17");
        assert!(java17.len() >= 7, "{java17:?}");
        assert!(
            java17
                .windows(2)
                .all(|w| w[0].to_string_lossy() < w[1].to_string_lossy())
        );
        assert!(
            java17
                .iter()
                .all(|p| !p.components().any(|c| c.as_os_str() == "harness"))
        );
        assert!(java_fixture_harness_sources("arith").is_empty());
    }

    #[test]
    fn set_flags_drop_comments_and_blank_lines() {
        assert_eq!(
            fixture_set_flags("java", "invokedynamic", "javac.flags"),
            ["-XDstringConcat=inline"]
        );
        assert_eq!(
            fixture_set_flags("java", "records34", "jvm.flags"),
            ["-Dcom.android.tools.r8.emitRecordAnnotationsInDex=true"]
        );
        assert!(fixture_set_flags("java", "arith", "javac.flags").is_empty());
        assert_eq!(
            java_fixture_javac_args("invokedynamic")
                .last()
                .map(String::as_str),
            Some("-XDstringConcat=inline")
        );
    }

    #[test]
    fn scratch_dirs_are_fresh_and_removed() {
        let a = ScratchDir::new("testkit");
        let b = ScratchDir::new("testkit");
        assert_ne!(a.path(), b.path());
        std::fs::create_dir_all(a.join("x/y")).unwrap();
        std::fs::write(a.join("x/y/z.txt"), b"z").unwrap();
        copy_tree(&a.join("x"), &b.join("copy")).unwrap();
        assert_eq!(std::fs::read(b.join("copy/y/z.txt")).unwrap(), b"z");
        let path = a.path().to_path_buf();
        drop(a);
        if std::env::var_os("DEXRS_KEEP_SCRATCH").is_none() {
            assert!(!path.exists());
        }
    }
}
