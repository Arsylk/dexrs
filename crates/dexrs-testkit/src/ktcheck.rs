//! The Kotlin toolchain on this machine, `tools/ktcheck` built once per test process, its pool
//! of long-lived `ktcheck serve` processes, and helpers for the Kotlin fixture sets and their
//! recorded class paths (`docs/KOTLIN.md` §10.1, §10.2).

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use crate::javacheck::{Jdk, ServerStats, fixture_set_flags, fixture_src_dir, fnv1a, jdk};
use crate::json::JsonValue;
use crate::{refs_dir, workspace_root};

/// The Kotlin compiler installation on this machine: `kotlinc`, its home directory, its
/// `kotlin-compiler.jar` (never `kotlin-compiler-embeddable`), and its version text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KotlinToolchain {
    /// Path of the `kotlinc` launcher, if one was found on `PATH`.
    pub kotlinc: Option<PathBuf>,
    /// The Kotlin installation root holding `lib/kotlin-compiler.jar`.
    pub home: PathBuf,
    /// Path of `kotlin-compiler.jar` (the non-relocated CLI compiler jar).
    pub compiler_jar: PathBuf,
    /// Path of the bundled `compose-compiler-plugin.jar`, if present beside the compiler jar.
    pub compose_plugin: Option<PathBuf>,
    /// Compiler version text (from `build.txt` or `kotlinc -version`), e.g. `2.4.21`.
    pub version: String,
}

/// The Kotlin toolchain the oracle tools use: `$KOTLIN_HOME` / `$KOTLIN_COMPILER_JAR` when set,
/// else the installation around `kotlinc` on `PATH`, else `/usr/share/kotlin`. `Err` says why
/// there is none.
pub fn kotlin_toolchain() -> Result<&'static KotlinToolchain, &'static str> {
    static TOOLCHAIN: OnceLock<Result<KotlinToolchain, String>> = OnceLock::new();
    TOOLCHAIN
        .get_or_init(find_kotlin_toolchain)
        .as_ref()
        .map_err(String::as_str)
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

fn find_kotlin_toolchain() -> Result<KotlinToolchain, String> {
    let kotlinc = std::env::var_os("KOTLINC")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| on_path("kotlinc"));

    let (home, compiler_jar) = if let Some(jar) = std::env::var_os("KOTLIN_COMPILER_JAR") {
        let jar = PathBuf::from(jar);
        if !jar.is_file() {
            return Err(format!(
                "KOTLIN_COMPILER_JAR does not exist: {}",
                jar.display()
            ));
        }
        let home = jar
            .parent()
            .and_then(Path::parent)
            .map_or_else(|| PathBuf::from("/usr/share/kotlin"), Path::to_path_buf);
        (home, jar)
    } else {
        let mut candidates = Vec::new();
        if let Some(h) = std::env::var_os("KOTLIN_HOME") {
            candidates.push(PathBuf::from(h));
        }
        if let Some(ref k) = kotlinc {
            if let Ok(real) = std::fs::canonicalize(k) {
                if let Some(h) = real.parent().and_then(Path::parent) {
                    candidates.push(h.to_path_buf());
                }
            }
        }
        candidates.push(PathBuf::from("/usr/share/kotlin"));

        let mut found = None;
        for h in candidates {
            let jar = h.join("lib").join("kotlin-compiler.jar");
            if jar.is_file() {
                found = Some((h, jar));
                break;
            }
        }
        found.ok_or_else(|| {
            "no lib/kotlin-compiler.jar found under KOTLIN_HOME, kotlinc, or /usr/share/kotlin"
                .to_string()
        })?
    };

    let compose_plugin = compiler_jar
        .parent()
        .map(|lib| lib.join("compose-compiler-plugin.jar"))
        .filter(|p| p.is_file());

    let version = read_kotlin_version(&home, kotlinc.as_deref());
    Ok(KotlinToolchain {
        kotlinc,
        home,
        compiler_jar,
        compose_plugin,
        version,
    })
}

fn read_kotlin_version(home: &Path, kotlinc: Option<&Path>) -> String {
    if let Ok(text) = std::fs::read_to_string(home.join("build.txt")) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(k) = kotlinc {
        if let Ok(out) = Command::new(k).arg("-version").output() {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            if let Some(v) = text
                .split_whitespace()
                .skip_while(|w| *w != "kotlinc-jvm" && *w != "kotlinc")
                .nth(1)
            {
                return v.to_string();
            }
        }
    }
    "unknown".to_string()
}

/// How [`Ktcheck::run`] and [`Ktcheck::run_with_timeout`] run a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KtcheckMode {
    /// A fresh `java ... ktcheck.Main <command> <input>` per call: what
    /// `DEXRS_KTCHECK_ONESHOT=1` selects.
    OneShot,
    /// A request to a long-lived `ktcheck serve` process of the tool's pool (the default for
    /// `parse` and `compile`; any other command runs one-shot).
    Server,
}

impl KtcheckMode {
    /// The mode of this process: [`OneShot`](Self::OneShot) when `DEXRS_KTCHECK_ONESHOT` is
    /// `1`, else [`Server`](Self::Server). Read once.
    pub fn from_env() -> Self {
        static MODE: OnceLock<KtcheckMode> = OnceLock::new();
        *MODE.get_or_init(|| {
            if std::env::var_os("DEXRS_KTCHECK_ONESHOT").is_some_and(|v| v == "1") {
                Self::OneShot
            } else {
                Self::Server
            }
        })
    }
}

/// The commands `ktcheck serve` runs.
const SERVED: [&str; 2] = ["parse", "compile"];

/// The most of a server's own standard error kept for a failure report.
const SERVER_STDERR_TAIL: usize = 64 * 1024;

/// How long a server may stay idle in its pool before it is stopped.
const IDLE_LIMIT: Duration = Duration::from_secs(30);

/// How often a pool checks for servers idle past [`IDLE_LIMIT`].
const REAP_EVERY: Duration = Duration::from_secs(5);

/// One `ktcheck serve` process.
#[derive(Debug)]
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    stderr: Arc<Mutex<Vec<u8>>>,
    stderr_closed: Arc<AtomicBool>,
    ready: bool,
}

impl Server {
    fn kill(mut self) -> Option<ExitStatus> {
        let _ = self.child.kill();
        self.child.wait().ok()
    }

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

    fn reap(mut self, grace: Duration) -> Option<ExitStatus> {
        self.wait_exit(grace)
    }

    fn reap_with_tail(mut self, grace: Duration) -> (Option<ExitStatus>, Vec<u8>) {
        let status = self.wait_exit(grace);
        (status, self.stderr_tail())
    }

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

#[cfg(unix)]
fn exit_status(code: i64) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(((code & 0xff) as i32) << 8)
}

#[cfg(windows)]
fn exit_status(code: i64) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

type Outcome = (ExitStatus, Vec<u8>, Vec<u8>);

/// The `ktcheck serve` processes of a [`Ktcheck`], and what they have done.
#[derive(Debug)]
struct Pool {
    cap: usize,
    idle_limit: Duration,
    idle: Mutex<Vec<(Server, Instant)>>,
    pids: Mutex<Vec<u32>>,
    served: AtomicU64,
    started: AtomicU64,
    dropped: AtomicU64,
    retired: AtomicU64,
    reaper: OnceLock<()>,
}

impl Pool {
    fn new(cap: usize, idle_limit: Duration) -> Self {
        Self {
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

    fn put_back(self: &Arc<Self>, server: Server) {
        let surplus = match self.idle.lock() {
            Ok(mut idle) if idle.len() < self.cap => {
                idle.push((server, Instant::now()));
                None
            }
            _ => Some(server),
        };
        if let Some(server) = surplus {
            let _ = server.kill();
            self.retired.fetch_add(1, Ordering::Release);
        }
        self.reaper.get_or_init(|| {
            let pool = Arc::downgrade(self);
            let every = REAP_EVERY
                .min(self.idle_limit / 2)
                .max(Duration::from_millis(50));
            let _ = std::thread::Builder::new()
                .name("ktcheck-pool-reaper".to_string())
                .spawn(move || {
                    loop {
                        std::thread::sleep(every);
                        let Some(live) = pool.upgrade() else { break };
                        live.stop_idle();
                    }
                });
        });
    }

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
            let _ = server.kill();
            self.retired.fetch_add(1, Ordering::Release);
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

/// `tools/ktcheck`, built for this test process: the command line that runs it against
/// `kotlin-compiler.jar`, what `ktcheck version` reported, and the pool of `ktcheck serve`
/// processes that [`run`](Self::run) uses.
#[derive(Debug)]
pub struct Ktcheck {
    jdk: &'static Jdk,
    kotlin: &'static KotlinToolchain,
    classes: PathBuf,
    version: JsonValue,
    pool: Arc<Pool>,
}

impl Ktcheck {
    /// The command line that runs ktcheck, without its subcommand.
    pub fn command_line(&self) -> Vec<OsString> {
        let mut cp = OsString::from(&self.classes);
        #[cfg(unix)]
        cp.push(":");
        #[cfg(windows)]
        cp.push(";");
        cp.push(&self.kotlin.compiler_jar);

        let mut args = vec![self.jdk.java.clone().into_os_string()];
        if self.jdk.feature >= 24 {
            args.push("--enable-native-access=ALL-UNNAMED".into());
            args.push("--sun-misc-unsafe-memory-access=allow".into());
        }
        let mut tmp_prop = OsString::from("-Djava.io.tmpdir=");
        tmp_prop.push(std::env::temp_dir());
        args.push(tmp_prop);
        args.push("-cp".into());
        args.push(cp);
        args.push("ktcheck.Main".into());
        args
    }

    /// A [`Command`] for [`command_line`](Self::command_line), ready for a subcommand.
    pub fn command(&self) -> Command {
        let line = self.command_line();
        let mut iter = line.into_iter();
        let program = iter.next().unwrap_or_else(|| self.jdk.java.clone().into());
        let mut c = Command::new(program);
        c.args(iter);
        c
    }

    /// The JDK ktcheck runs on.
    pub fn jdk(&self) -> &'static Jdk {
        self.jdk
    }

    /// The Kotlin toolchain ktcheck compiles against.
    pub fn kotlin(&self) -> &'static KotlinToolchain {
        self.kotlin
    }

    /// The directory holding the compiled tool.
    pub fn classes(&self) -> &Path {
        &self.classes
    }

    /// What `ktcheck version` printed: `kotlin`, `compiler`, and `java`.
    pub fn version(&self) -> &JsonValue {
        &self.version
    }

    /// What the pool of `ktcheck serve` processes has done in this process.
    pub fn server_stats(&self) -> ServerStats {
        ServerStats {
            served: self.pool.served.load(Ordering::Relaxed),
            started: self.pool.started.load(Ordering::Relaxed),
            dropped: self.pool.dropped.load(Ordering::Relaxed),
            retired: self.pool.retired.load(Ordering::Acquire),
        }
    }

    /// This tool with a pool of servers and counters of its own. Its idle servers stop when it
    /// is dropped.
    #[must_use]
    pub fn with_own_pool(&self) -> Self {
        self.with_own_pool_limits(pool_cap(), IDLE_LIMIT)
    }

    /// [`with_own_pool`](Self::with_own_pool) that keeps at most `cap` idle servers (at least
    /// one) and stops a server idle for `idle_limit`.
    #[must_use]
    pub fn with_own_pool_limits(&self, cap: usize, idle_limit: Duration) -> Self {
        Self {
            jdk: self.jdk,
            kotlin: self.kotlin,
            classes: self.classes.clone(),
            version: self.version.clone(),
            pool: Arc::new(Pool::new(cap, idle_limit)),
        }
    }

    /// The process ids of the servers this tool's pool has started, running or not.
    pub fn server_pids(&self) -> Vec<u32> {
        self.pool.pids.lock().map(|p| p.clone()).unwrap_or_default()
    }

    fn drop_server(&self, server: Server) -> Option<ExitStatus> {
        self.pool.dropped.fetch_add(1, Ordering::Relaxed);
        server.kill()
    }

    /// Runs `ktcheck <command>` on `input` and parses the JSON it prints. Runs in the mode of
    /// [`KtcheckMode::from_env`].
    pub fn run(&self, command: &str, input: &JsonValue) -> Result<JsonValue, String> {
        self.run_bounded(command, input, None)
    }

    /// [`run`](Self::run) bounded by `timeout`, killing the process or server if it does not
    /// finish in time.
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
        let text = self.run_text(KtcheckMode::from_env(), command, input, timeout)?;
        JsonValue::parse(&text).map_err(|e| format!("ktcheck {command} printed bad JSON: {e}"))
    }

    /// [`run`](Self::run) in the given mode, bounded by `timeout` when there is one, returning
    /// the raw JSON text ktcheck printed.
    pub fn run_text(
        &self,
        mode: KtcheckMode,
        command: &str,
        input: &JsonValue,
        timeout: Option<Duration>,
    ) -> Result<String, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let file = std::env::temp_dir().join(format!(
            "ktcheck-{}-{}.json",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&file, input.to_json())
            .map_err(|e| format!("write {}: {e}", file.display()))?;
        let served = mode == KtcheckMode::Server && SERVED.contains(&command);
        let result = if served {
            self.serve_file(command, &file, timeout)
        } else {
            self.run_file(command, &file, timeout)
        };
        let _ = std::fs::remove_file(&file);
        let (status, stdout, stderr) = result?;
        if !status.success() {
            return Err(format!(
                "ktcheck {command} failed ({status}): {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        String::from_utf8(stdout)
            .map_err(|e| format!("ktcheck {command} printed invalid UTF-8: {e}"))
    }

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
            .map_err(|e| format!("run ktcheck {command}: {e}"))?;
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
                    return Err(format!("wait for ktcheck {command}: {e}"));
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
        let grace = Duration::from_secs(60);
        let out = stdout
            .recv_timeout(grace)
            .map_err(|_| format!("ktcheck {command}: standard output stayed open"))?;
        let err = stderr.recv_timeout(grace).unwrap_or_default();
        Ok((status, out, err))
    }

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
            return Err(std::io::Error::other("no pipes to ktcheck serve"));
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
        if let Err(e) = std::fs::File::create(&err_file) {
            return Err(format!("create {}: {e}", err_file.display()));
        }
        let result = self.serve_request(command, &request, &out_file, &err_file, timeout);
        let _ = std::fs::remove_file(&out_file);
        let _ = std::fs::remove_file(&err_file);
        result
    }

    fn send(&self, command: &str, request: &str) -> Result<Server, String> {
        let mut pooled = self.pool.take();
        for _ in 0..2 {
            let mut server = match pooled.take() {
                Some(s) => s,
                None => self
                    .spawn_server()
                    .map_err(|e| format!("run ktcheck {command}: {e}"))?,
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
            "run ktcheck {command}: cannot write a request to ktcheck serve"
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
                let mut err = format!("ktcheck serve answered {line:?}\n").into_bytes();
                err.extend(read_err());
                self.pool.dropped.fetch_add(1, Ordering::Relaxed);
                let (status, tail) = server.reap_with_tail(Duration::ZERO);
                err.extend(tail);
                return Ok(died(status, &err));
            };
            self.pool.served.fetch_add(1, Ordering::Relaxed);
            let out = match std::fs::read(out_file) {
                Ok(bytes) => Ok(bytes),
                Err(_) if code != 0 => Ok(Vec::new()),
                Err(e) => Err(format!(
                    "ktcheck {command}: read {}: {e}",
                    out_file.display()
                )),
            };
            let err = read_err();
            if code == 3 {
                self.pool.dropped.fetch_add(1, Ordering::Relaxed);
                let _ = server.reap(Duration::from_secs(30));
            } else {
                self.pool.put_back(server);
            }
            return Ok((exit_status(code), out?, err));
        }
    }
}

fn timed_out(command: &str, limit: Duration, stderr: &[u8]) -> String {
    format!(
        "ktcheck {command} did not finish within {:.1} s and was killed: {}",
        limit.as_secs_f64(),
        String::from_utf8_lossy(stderr)
    )
}

fn died(status: Option<ExitStatus>, stderr: &[u8]) -> Outcome {
    let status = status.filter(|s| !s.success()).unwrap_or(exit_status(3));
    (status, Vec::new(), stderr.to_vec())
}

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
                .and_then(|n| n.strip_prefix("ktcheck-"))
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

/// `tools/ktcheck` built once per test process with the JDK of [`jdk`] against
/// `kotlin-compiler.jar` of [`kotlin_toolchain`], into `tools/ktcheck/build/rust-<hash>`.
/// `Err` says why there is no JDK 17+ or no `kotlin-compiler.jar`; a build failure panics.
pub fn ktcheck() -> Result<&'static Ktcheck, &'static str> {
    static TOOL: OnceLock<Result<Ktcheck, String>> = OnceLock::new();
    TOOL.get_or_init(|| {
        let jdk = jdk().map_err(str::to_string)?;
        let kotlin = kotlin_toolchain().map_err(str::to_string)?;
        let classes = build_ktcheck(jdk, kotlin).unwrap_or_else(|e| panic!("build ktcheck: {e}"));
        let mut tool = Ktcheck {
            jdk,
            kotlin,
            classes,
            version: JsonValue::Null,
            pool: Arc::new(Pool::new(pool_cap(), IDLE_LIMIT)),
        };
        sweep_stale_requests();
        let out = tool
            .command()
            .arg("version")
            .output()
            .unwrap_or_else(|e| panic!("run ktcheck version: {e}"));
        assert!(
            out.status.success(),
            "ktcheck version: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        tool.version = JsonValue::parse(&String::from_utf8_lossy(&out.stdout))
            .unwrap_or_else(|e| panic!("ktcheck version printed bad JSON: {e}"));
        Ok(tool)
    })
    .as_ref()
    .map_err(String::as_str)
}

/// [`ktcheck`], or `None` after printing `skipping <test>: <reason>` when this machine has no
/// JDK 17+ or no `kotlin-compiler.jar`.
pub fn ktcheck_or_skip(test: &str) -> Option<&'static Ktcheck> {
    match ktcheck() {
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

fn build_ktcheck(jdk: &Jdk, kotlin: &KotlinToolchain) -> Result<PathBuf, String> {
    let root = workspace_root().join("tools").join("ktcheck");
    let script = root.join("build.sh");
    let src = root.join("src").join("ktcheck");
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
    hash = fnv1a(hash, kotlin.compiler_jar.to_string_lossy().as_bytes());
    hash = fnv1a(hash, kotlin.version.as_bytes());
    for p in std::iter::once(&script).chain(&sources) {
        let bytes = std::fs::read(p).map_err(|e| format!("read {}: {e}", p.display()))?;
        hash = fnv1a(hash, p.to_string_lossy().as_bytes());
        hash = fnv1a(hash, &bytes);
    }
    let build = root.join("build");
    let dir = build.join(format!("rust-{hash:016x}"));
    let done = |d: &Path| d.join("ktcheck").join("Main.class").is_file();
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
        .env("KOTLIN_HOME", &kotlin.home)
        .env("KOTLIN_COMPILER_JAR", &kotlin.compiler_jar)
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
// The Kotlin fixture sets and their recorded class paths

/// One entry of `fixtures/ref/kotlin-<set>.classpath`: a Maven coordinate (`group:artifact:version`
/// or `group:artifact:version@aar`) and the SHA-256 hex digest of the jar used when building the
/// fixture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KotlinClasspathEntry {
    /// Maven coordinate, e.g. `org.jetbrains.kotlin:kotlin-stdlib:2.4.21`.
    pub coordinate: String,
    /// Lowercase hex SHA-256 of the jar.
    pub sha256: String,
}

/// The Kotlin fixture sets: the directories under `fixtures/src/kotlin`, sorted.
pub fn kotlin_fixture_sets() -> Vec<String> {
    let dir = workspace_root().join("fixtures").join("src").join("kotlin");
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

/// The `.kt` sources of Kotlin fixture set `set`, in byte order of their paths.
pub fn kotlin_fixture_sources(set: &str) -> Vec<PathBuf> {
    let root = fixture_src_dir("kotlin", set);
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "kt") {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    out
}

/// The extra `kotlinc` flags recorded in `fixtures/src/kotlin/<set>/kotlinc.flags`.
pub fn kotlin_fixture_kotlinc_flags(set: &str) -> Vec<String> {
    fixture_set_flags("kotlin", set, "kotlinc.flags")
}

/// The compiler plugin jars named in `fixtures/src/kotlin/<set>/plugins`, resolved under
/// `kotlin.home/lib`.
pub fn kotlin_fixture_plugins(set: &str, kotlin: &KotlinToolchain) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let lib = kotlin.home.join("lib");
    for name in fixture_set_flags("kotlin", set, "plugins") {
        let p = lib.join(&name);
        if !p.is_file() {
            return Err(format!("plugin {name} not found under {}", lib.display()));
        }
        out.push(p);
    }
    Ok(out)
}

/// Parses `fixtures/ref/kotlin-<set>.classpath` into its recorded Maven coordinates and SHA-256
/// digests.
pub fn kotlin_fixture_classpath_entries(set: &str) -> Result<Vec<KotlinClasspathEntry>, String> {
    let path = refs_dir().join(format!("kotlin-{set}.classpath"));
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let (Some(coord), Some(sha256), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!(
                "{}:{}: expected '<coord> <sha256>'",
                path.display(),
                i + 1
            ));
        };
        out.push(KotlinClasspathEntry {
            coordinate: coord.to_string(),
            sha256: sha256.to_string(),
        });
    }
    Ok(out)
}

/// Resolves a Maven coordinate (`group:artifact:version` or `group:artifact:version@aar`) to a
/// local jar path, mirroring `resolve_coord` in `scripts/build-fixtures.sh`.
pub fn resolve_kotlin_coord(coord: &str) -> Result<PathBuf, String> {
    let kotlin_stdlib = std::env::var_os("KOTLIN_STDLIB").map(PathBuf::from);
    let jadx_lib = std::env::var_os("JADX_LIB").map_or_else(
        || PathBuf::from("/opt/github/jadx/jadx-cli/build/install/jadx/lib"),
        PathBuf::from,
    );
    let gradle_cache = std::env::var_os("GRADLE_CACHE").map_or_else(
        || {
            std::env::var_os("HOME")
                .map_or_else(PathBuf::new, PathBuf::from)
                .join(".gradle/caches/modules-2/files-2.1")
        },
        PathBuf::from,
    );
    let lib_dir = workspace_root().join("fixtures").join("build").join("lib");
    resolve_kotlin_coord_with(
        coord,
        kotlin_stdlib.as_deref(),
        &jadx_lib,
        &gradle_cache,
        &lib_dir,
    )
}

fn resolve_kotlin_coord_with(
    coord: &str,
    kotlin_stdlib: Option<&Path>,
    jadx_lib: &Path,
    gradle_cache: &Path,
    lib_dir: &Path,
) -> Result<PathBuf, String> {
    let (spec, packaging) = coord
        .split_once('@')
        .map_or((coord, "jar"), |(s, p)| (s, p));
    let mut parts = spec.split(':');
    let (Some(group), Some(artifact), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(format!(
            "bad library coordinate {coord} (want group:artifact:version[@aar])"
        ));
    };
    if group.is_empty() || artifact.is_empty() || version.is_empty() {
        return Err(format!("bad library coordinate {coord} (empty segment)"));
    }

    if group == "org.jetbrains.kotlin" && artifact == "kotlin-stdlib" {
        let want_name = format!("kotlin-stdlib-{version}.jar");
        if let Some(p) = kotlin_stdlib {
            if p.is_file() && p.file_name().is_some_and(|n| n == want_name.as_str()) {
                return Ok(p.to_path_buf());
            }
        }
    }

    let dir = gradle_cache.join(group).join(artifact).join(version);
    match packaging {
        "jar" => {
            let file = format!("{artifact}-{version}.jar");
            let in_jadx = jadx_lib.join(&file);
            if in_jadx.is_file() {
                return Ok(in_jadx);
            }
            find_in_gradle_cache(&dir, |p| p.file_name().is_some_and(|n| n == file.as_str()))
                .ok_or_else(|| {
                    format!(
                        "no jar for {coord} under {} or {}",
                        jadx_lib.display(),
                        dir.display()
                    )
                })
        }
        "aar" => {
            let cached = lib_dir.join(format!("{artifact}-{version}.jar"));
            if cached.is_file() {
                return Ok(cached);
            }
            let aar = find_in_gradle_cache(&dir, |p| p.extension().is_some_and(|e| e == "aar"))
                .ok_or_else(|| format!("no archive for {coord} under {}", dir.display()))?;
            extract_aar_to_cache(&aar, lib_dir, artifact, version)
        }
        other => Err(format!(
            "bad library coordinate {coord}: packaging {other} is not jar or aar"
        )),
    }
}

fn extract_aar_to_cache(
    aar: &Path,
    lib_dir: &Path,
    artifact: &str,
    version: &str,
) -> Result<PathBuf, String> {
    static AAR_SEQ: AtomicU64 = AtomicU64::new(0);
    let cached = lib_dir.join(format!("{artifact}-{version}.jar"));
    if cached.is_file() {
        return Ok(cached);
    }
    std::fs::create_dir_all(lib_dir).map_err(|e| format!("create {}: {e}", lib_dir.display()))?;
    let tmp = lib_dir.join(format!(
        ".{artifact}-{version}-{}-{}.jar.tmp",
        std::process::id(),
        AAR_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let out = Command::new("unzip")
        .arg("-p")
        .arg(aar)
        .arg("classes.jar")
        .output()
        .map_err(|e| format!("unzip {}: {e}", aar.display()))?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(format!("no classes.jar in {}", aar.display()));
    }
    if let Err(e) = std::fs::write(&tmp, &out.stdout) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write {}: {e}", tmp.display()));
    }
    match std::fs::rename(&tmp, &cached) {
        Ok(()) => Ok(cached),
        Err(_) if cached.is_file() => {
            let _ = std::fs::remove_file(&tmp);
            Ok(cached)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(format!(
                "rename {} to {}: {e}",
                tmp.display(),
                cached.display()
            ))
        }
    }
}

fn find_in_gradle_cache(dir: &Path, matches: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let rd = std::fs::read_dir(dir).ok()?;
    for sub in rd.filter_map(Result::ok) {
        let p = sub.path();
        if !p.is_dir() {
            continue;
        }
        let Ok(inner) = std::fs::read_dir(&p) else {
            continue;
        };
        for file in inner.filter_map(Result::ok) {
            let fp = file.path();
            if fp.is_file() && matches(&fp) {
                candidates.push(fp);
            }
        }
    }
    candidates.sort();
    candidates.into_iter().next()
}

/// Resolves every jar recorded in `fixtures/ref/kotlin-<set>.classpath` and checks its SHA-256
/// digest against the recorded value.
pub fn kotlin_fixture_classpath(set: &str) -> Result<Vec<PathBuf>, String> {
    let entries = kotlin_fixture_classpath_entries(set)?;
    let mut jars = Vec::with_capacity(entries.len());
    for entry in entries {
        let jar = resolve_kotlin_coord(&entry.coordinate)?;
        let bytes = std::fs::read(&jar).map_err(|e| format!("read {}: {e}", jar.display()))?;
        let got = sha256_hex(&bytes);
        if got != entry.sha256 {
            return Err(format!(
                "{} ({}) sha256 mismatch: recorded {}, got {got}",
                entry.coordinate,
                jar.display(),
                entry.sha256
            ));
        }
        jars.push(jar);
    }
    Ok(jars)
}

/// Compiles the original `.kt` sources of Kotlin fixture set `set` into `out` via `tool`'s
/// `compile` command, using the set's recorded classpath, compiler plugins, and `kotlinc.flags`.
pub fn compile_kotlin_fixture(tool: &Ktcheck, set: &str, out: &Path) -> Result<JsonValue, String> {
    compile_kotlin_fixture_in_mode(tool, KtcheckMode::from_env(), set, out)
}

fn compile_kotlin_fixture_in_mode(
    tool: &Ktcheck,
    mode: KtcheckMode,
    set: &str,
    out: &Path,
) -> Result<JsonValue, String> {
    let sources = kotlin_fixture_sources(set);
    if sources.is_empty() {
        return Err(format!("no Kotlin sources in fixture set {set}"));
    }
    let classpath = kotlin_fixture_classpath(set)?;
    let plugins = kotlin_fixture_plugins(set, tool.kotlin())?;
    let mut flags = kotlin_fixture_kotlinc_flags(set);
    flags.push("-nowarn".to_string());

    let to_json_paths = |ps: &[PathBuf]| -> JsonValue {
        JsonValue::Array(
            ps.iter()
                .map(|p| JsonValue::str(&p.display().to_string()))
                .collect(),
        )
    };
    let input = JsonValue::object([
        ("sources", to_json_paths(&sources)),
        ("classpath", to_json_paths(&classpath)),
        ("plugins", to_json_paths(&plugins)),
        ("flags", JsonValue::strs(&flags)),
        ("output", JsonValue::str(&out.display().to_string())),
    ]);
    let text = tool.run_text(mode, "compile", &input, None)?;
    JsonValue::parse(&text).map_err(|e| format!("ktcheck compile printed bad JSON: {e}"))
}

/// FIPS 180-4 SHA-256 hex digest, self-contained so `dexrs-testkit` needs no extra crate.
#[allow(clippy::many_single_char_names)]
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = Vec::with_capacity((data.len() + 9 + 63) & !63);
    buf.extend_from_slice(data);
    buf.push(0x80);
    while buf.len() % 64 != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let base = i * 4;
            let b = chunk.get(base..base + 4).unwrap_or(&[0; 4]);
            *slot = u32::from_be_bytes([
                b.first().copied().unwrap_or(0),
                b.get(1).copied().unwrap_or(0),
                b.get(2).copied().unwrap_or(0),
                b.get(3).copied().unwrap_or(0),
            ]);
        }
        for i in 16..64 {
            let w15 = w.get(i - 15).copied().unwrap_or(0);
            let w2 = w.get(i - 2).copied().unwrap_or(0);
            let w16 = w.get(i - 16).copied().unwrap_or(0);
            let w7 = w.get(i - 7).copied().unwrap_or(0);
            let s0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let s1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            if let Some(slot) = w.get_mut(i) {
                *slot = w16.wrapping_add(s0).wrapping_add(w7).wrapping_add(s1);
            }
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let ki = K.get(i).copied().unwrap_or(0);
            let wi = w.get(i).copied().unwrap_or(0);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(ki)
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let delta = [a, b, c, d, e, f, g, hh];
        for (slot, add) in h.iter_mut().zip(delta) {
            *slot = slot.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScratchDir;

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn kotlin_fixture_metadata_is_complete() {
        let sets = kotlin_fixture_sets();
        assert_eq!(sets.len(), 20, "expected 20 Kotlin fixture sets: {sets:?}");
        for required in [
            "basics",
            "compose",
            "concat18",
            "coroutinesx",
            "jvmdefault",
            "jvmdisable",
            "legacy",
            "multifile",
            "objects",
            "runtime",
        ] {
            assert!(sets.iter().any(|s| s == required), "missing set {required}");
        }
        for set in &sets {
            let sources = kotlin_fixture_sources(set);
            assert!(!sources.is_empty(), "no .kt sources in {set}");
            assert!(
                sources
                    .windows(2)
                    .all(|w| w[0].to_string_lossy() < w[1].to_string_lossy()),
                "unsorted sources in {set}"
            );
            let entries = kotlin_fixture_classpath_entries(set).unwrap();
            assert!(!entries.is_empty(), "empty classpath for {set}");
            assert!(
                entries[0]
                    .coordinate
                    .starts_with("org.jetbrains.kotlin:kotlin-stdlib:"),
                "{set}: first classpath entry is {}",
                entries[0].coordinate
            );
            assert_eq!(entries[0].sha256.len(), 64);
        }
        assert_eq!(
            kotlin_fixture_kotlinc_flags("jvmdefault"),
            ["-jvm-default=no-compatibility"]
        );
        assert_eq!(
            kotlin_fixture_kotlinc_flags("jvmdisable"),
            ["-jvm-default=disable"]
        );
    }

    #[test]
    fn ktcheck_self_test_and_serve_compiles_all_kotlin_sets() {
        let Some(tool) = ktcheck_or_skip("ktcheck_self_test_and_serve_compiles_all_kotlin_sets")
        else {
            return;
        };

        // 1. Run ktcheck's own self-test (includes @Composable compilation with the plugin).
        let self_test = tool
            .command()
            .arg("self-test")
            .output()
            .expect("run ktcheck self-test");
        assert!(
            self_test.status.success(),
            "ktcheck self-test failed:\n{}\n{}",
            String::from_utf8_lossy(&self_test.stdout),
            String::from_utf8_lossy(&self_test.stderr)
        );

        // 2. One serve session (own pool with cap 1) runs parse + compiles every set cleanly.
        let own = tool.with_own_pool_limits(1, Duration::from_secs(60));
        let scratch = ScratchDir::new("ktcheck-all-sets");

        // Parse check on all original sources of one set plus a broken file.
        let bad_kt = scratch.join("Broken.kt");
        std::fs::write(&bad_kt, "package broken\nfun f( {\n").unwrap();
        let parsed_text = own
            .run_text(
                KtcheckMode::Server,
                "parse",
                &JsonValue::object([(
                    "sources",
                    JsonValue::Array(vec![JsonValue::str(&bad_kt.display().to_string())]),
                )]),
                None,
            )
            .expect("ktcheck parse");
        let parsed = JsonValue::parse(&parsed_text).expect("parse json");
        let units = parsed
            .get("units")
            .map(JsonValue::items)
            .unwrap_or_default();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].get("ok").and_then(JsonValue::as_bool), Some(false));

        // Compile every Kotlin fixture set in the same serve session and record per-set wall time.
        let sets = kotlin_fixture_sets();
        let mut timings = Vec::with_capacity(sets.len());
        for set in &sets {
            let out_dir = scratch.join(format!("out-{set}"));
            let t0 = Instant::now();
            let res = compile_kotlin_fixture_in_mode(&own, KtcheckMode::Server, set, &out_dir)
                .unwrap_or_else(|e| panic!("ktcheck compile {set} failed: {e}"));
            let ms = t0.elapsed().as_millis();
            assert_eq!(
                res.get("success").and_then(JsonValue::as_bool),
                Some(true),
                "ktcheck compile {set} had errors: {}",
                res.to_json()
            );
            assert_eq!(
                res.get("errors").and_then(JsonValue::as_i64),
                Some(0),
                "ktcheck compile {set} errors != 0"
            );
            assert_eq!(
                res.get("classes_written").and_then(JsonValue::as_bool),
                Some(true),
                "ktcheck compile {set} wrote no classes"
            );
            timings.push((set.clone(), ms));
        }
        let stats = own.server_stats();
        assert_eq!(
            stats.started, 1,
            "expected one ktcheck serve JVM for all sets, got {stats:?}"
        );
        assert_eq!(
            stats.served,
            (sets.len() + 1) as u64,
            "expected parse + all sets served by pool, got {stats:?}"
        );
        assert_eq!(stats.dropped, 0, "unexpected dropped servers: {stats:?}");
        #[allow(clippy::print_stderr)]
        {
            let total_ms: u128 = timings.iter().map(|(_, ms)| *ms).sum();
            eprintln!(
                "ktcheck serve compiled {} sets in {total_ms} ms total:",
                sets.len()
            );
            for (set, ms) in &timings {
                eprintln!("  {set}: {ms} ms");
            }
        }
    }

    #[test]
    fn ktcheck_oneshot_and_idle_retirement() {
        let Some(tool) = ktcheck_or_skip("ktcheck_oneshot_and_idle_retirement") else {
            return;
        };
        let scratch = ScratchDir::new("ktcheck-pool");
        let good_kt = scratch.join("Ok.kt");
        std::fs::write(&good_kt, "package ok\nfun one(): Int = 1\n").unwrap();
        let req = JsonValue::object([(
            "sources",
            JsonValue::Array(vec![JsonValue::str(&good_kt.display().to_string())]),
        )]);

        // One-shot parse works and starts no server in a fresh pool.
        let own = tool.with_own_pool_limits(1, Duration::from_millis(200));
        let oneshot_text = own
            .run_text(KtcheckMode::OneShot, "parse", &req, None)
            .expect("oneshot parse");
        let parsed = JsonValue::parse(&oneshot_text).expect("parse json");
        assert_eq!(
            parsed.get("units").map(JsonValue::items).unwrap()[0]
                .get("ok")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(own.server_stats().started, 0);

        // Server parse starts one server and retires it once idle past 200 ms.
        let served_text = own
            .run_text(
                KtcheckMode::Server,
                "parse",
                &req,
                Some(Duration::from_secs(30)),
            )
            .expect("served parse");
        let served = JsonValue::parse(&served_text).expect("served parse json");
        assert_eq!(
            served.get("units").map(JsonValue::items).unwrap()[0]
                .get("ok")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(own.server_stats().started, 1);
        assert_eq!(own.server_stats().served, 1);
        let deadline = Instant::now() + Duration::from_secs(5);
        while own.server_stats().retired == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(own.server_stats().retired, 1);
    }

    #[test]
    fn resolve_kotlin_coord_checks_stdlib_version() {
        let scratch = ScratchDir::new("ktcheck-stdlib-ver");
        let env_dir = scratch.join("env");
        let jadx_lib = scratch.join("jadx");
        let gradle = scratch.join("gradle");
        let lib_dir = scratch.join("build-lib");
        std::fs::create_dir_all(&env_dir).unwrap();
        std::fs::create_dir_all(&jadx_lib).unwrap();
        let env_stdlib = env_dir.join("kotlin-stdlib-2.4.21.jar");
        let old_stdlib = jadx_lib.join("kotlin-stdlib-2.0.0.jar");
        std::fs::write(&env_stdlib, b"stdlib-2.4.21").unwrap();
        std::fs::write(&old_stdlib, b"stdlib-2.0.0").unwrap();

        // Matching version uses KOTLIN_STDLIB.
        let got_match = resolve_kotlin_coord_with(
            "org.jetbrains.kotlin:kotlin-stdlib:2.4.21",
            Some(&env_stdlib),
            &jadx_lib,
            &gradle,
            &lib_dir,
        )
        .expect("matching stdlib version");
        assert_eq!(got_match, env_stdlib);

        // Mismatched version ignores KOTLIN_STDLIB and falls through to jadx_lib.
        let got_old = resolve_kotlin_coord_with(
            "org.jetbrains.kotlin:kotlin-stdlib:2.0.0",
            Some(&env_stdlib),
            &jadx_lib,
            &gradle,
            &lib_dir,
        )
        .expect("fallback stdlib version");
        assert_eq!(got_old, old_stdlib);

        // Missing version returns Err instead of returning the wrong KOTLIN_STDLIB.
        let err = resolve_kotlin_coord_with(
            "org.jetbrains.kotlin:kotlin-stdlib:1.9.0",
            Some(&env_stdlib),
            &jadx_lib,
            &gradle,
            &lib_dir,
        )
        .unwrap_err();
        assert!(err.contains("no jar for"), "{err}");
    }

    /// Writes a minimal uncompressed (STORE) ZIP archive containing one entry.
    fn write_stored_zip(path: &Path, entry_name: &str, data: &[u8]) {
        let crc = {
            let mut c = 0xffff_ffffu32;
            for &b in data {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = if c & 1 != 0 {
                        (c >> 1) ^ 0xedb8_8320
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        };
        let name = entry_name.as_bytes();
        let name_len = u16::try_from(name.len()).unwrap();
        let data_len = u32::try_from(data.len()).unwrap();
        let mut buf = Vec::new();
        // Local file header.
        buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&name_len.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(data);
        let cd_offset = u32::try_from(buf.len()).unwrap();
        // Central directory header.
        buf.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.extend_from_slice(&name_len.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(name);
        let cd_size = u32::try_from(buf.len()).unwrap() - cd_offset;
        // End of central directory record.
        buf.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn extract_aar_concurrent_threads_do_not_corrupt_cache() {
        let scratch = ScratchDir::new("ktcheck-aar-race");
        let payload: Vec<u8> = (0..64 * 1024).map(|i| (i % 251) as u8).collect();
        let aar = scratch.join("demo-1.0.0.aar");
        write_stored_zip(&aar, "classes.jar", &payload);

        for round in 0..4 {
            let lib_dir = scratch.join(format!("lib-{round}"));
            let barrier = std::sync::Barrier::new(6);
            std::thread::scope(|s| {
                let mut handles = Vec::new();
                for _ in 0..6 {
                    handles.push(s.spawn(|| {
                        barrier.wait();
                        let p = extract_aar_to_cache(&aar, &lib_dir, "demo", "1.0.0")
                            .expect("concurrent aar extraction");
                        let got = std::fs::read(&p).expect("read cached jar");
                        assert_eq!(got, payload, "cached jar corrupted under concurrency");
                    }));
                }
                for h in handles {
                    h.join().unwrap();
                }
            });
            let leftover: Vec<_> = std::fs::read_dir(&lib_dir)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
                .collect();
            assert!(
                leftover.is_empty(),
                "leftover temp files in {}: {leftover:?}",
                lib_dir.display()
            );
        }
    }

    #[test]
    fn ktcheck_server_oneshot_parity_and_reused_output_dir() {
        let Some(tool) = ktcheck_or_skip("ktcheck_server_oneshot_parity_and_reused_output_dir")
        else {
            return;
        };
        let stdlib = kotlin_fixture_classpath("basics")
            .expect("basics classpath")
            .into_iter()
            .next()
            .expect("kotlin-stdlib jar");
        let own = tool.with_own_pool_limits(1, Duration::from_secs(60));
        let scratch = ScratchDir::new("ktcheck-parity");

        // 1. Parse parity on valid + broken source with a same-line surrogate pair.
        let good_kt = scratch.join("Good.kt");
        std::fs::write(&good_kt, "package parity\nfun a(): Int = 1\n").unwrap();
        let bad_parse_kt = scratch.join("BadParse.kt");
        let bad_parse_text = "package parity\nval s = \"\u{1F600}\"; fun broken( {\n";
        std::fs::write(&bad_parse_kt, bad_parse_text).unwrap();
        let parse_req = JsonValue::object([(
            "sources",
            JsonValue::strs([
                good_kt.display().to_string(),
                bad_parse_kt.display().to_string(),
            ]),
        )]);
        let one_parse = own
            .run_text(KtcheckMode::OneShot, "parse", &parse_req, None)
            .expect("oneshot parse");
        let srv_parse = own
            .run_text(KtcheckMode::Server, "parse", &parse_req, None)
            .expect("server parse");
        assert_eq!(one_parse, srv_parse, "parse server/oneshot parity");
        let parsed = JsonValue::parse(&srv_parse).unwrap();
        let bad_err = &parsed.get("units").unwrap().items()[1]
            .get("errors")
            .unwrap()
            .items()[0];
        let want_parse_start = bad_parse_text.encode_utf16().count()
            - bad_parse_text[bad_parse_text.find('(').unwrap() + 1..]
                .encode_utf16()
                .count();
        let line2_start = bad_parse_text[..bad_parse_text.find("val s").unwrap()]
            .encode_utf16()
            .count();
        let want_parse_col = want_parse_start - line2_start + 1;
        assert_eq!(
            bad_err.get("start").and_then(JsonValue::as_i64),
            Some(want_parse_start as i64)
        );
        assert_eq!(
            bad_err.get("end").and_then(JsonValue::as_i64),
            Some(want_parse_start as i64)
        );
        assert_eq!(
            bad_err.get("column_utf16").and_then(JsonValue::as_i64),
            Some(want_parse_col as i64)
        );

        // 2. Compile parity (success) and identical class bytes.
        let out_one = scratch.join("out-one");
        let out_srv = scratch.join("out-srv");
        let compile_req = |src: &Path, out: &Path, flags: &[&str]| {
            JsonValue::object([
                ("sources", JsonValue::strs([src.display().to_string()])),
                ("classpath", JsonValue::strs([stdlib.display().to_string()])),
                ("flags", JsonValue::strs(flags)),
                ("output", JsonValue::str(&out.display().to_string())),
            ])
        };
        let norm_out = |text: &str| {
            text.replace(
                &JsonValue::str(&out_srv.display().to_string()).to_json(),
                &JsonValue::str(&out_one.display().to_string()).to_json(),
            )
        };
        let one_ok = own
            .run_text(
                KtcheckMode::OneShot,
                "compile",
                &compile_req(&good_kt, &out_one, &["-nowarn"]),
                None,
            )
            .expect("oneshot compile ok");
        let srv_ok = own
            .run_text(
                KtcheckMode::Server,
                "compile",
                &compile_req(&good_kt, &out_srv, &["-nowarn"]),
                None,
            )
            .expect("server compile ok");
        assert_eq!(
            one_ok,
            norm_out(&srv_ok),
            "compile ok server/oneshot parity"
        );
        assert_eq!(
            std::fs::read(out_one.join("parity/GoodKt.class")).unwrap(),
            std::fs::read(out_srv.join("parity/GoodKt.class")).unwrap(),
            "generated class bytes differ between oneshot and server"
        );

        // 3. Compile parity (errors + same-line surrogate pair) into REUSED non-empty output dirs:
        //    stale GoodKt.class must NOT appear in classes or set classes_written=true.
        let bad_compile_kt = scratch.join("BadCompile.kt");
        let bad_compile_text =
            "package parity\nfun bad() { val e = \"\u{1F600}\"; val x = missingSym }\n";
        std::fs::write(&bad_compile_kt, bad_compile_text).unwrap();
        let one_err = own
            .run_text(
                KtcheckMode::OneShot,
                "compile",
                &compile_req(&bad_compile_kt, &out_one, &["-nowarn"]),
                None,
            )
            .expect("oneshot compile err");
        let srv_err = own
            .run_text(
                KtcheckMode::Server,
                "compile",
                &compile_req(&bad_compile_kt, &out_srv, &["-nowarn"]),
                None,
            )
            .expect("server compile err");
        assert_eq!(
            one_err,
            norm_out(&srv_err),
            "compile err server/oneshot parity"
        );
        let err_json = JsonValue::parse(&srv_err).unwrap();
        assert_eq!(
            err_json.get("success").and_then(JsonValue::as_bool),
            Some(false)
        );
        assert_eq!(
            err_json.get("classes_written").and_then(JsonValue::as_bool),
            Some(false)
        );
        assert!(err_json.get("classes").unwrap().items().is_empty());
        let diag = &err_json.get("diagnostics").unwrap().items()[0];
        let want_sym_start = bad_compile_text[..bad_compile_text.find("missingSym").unwrap()]
            .encode_utf16()
            .count();
        let want_sym_end = want_sym_start + "missingSym".encode_utf16().count();
        let err_line2_start = bad_compile_text[..bad_compile_text.find("fun bad").unwrap()]
            .encode_utf16()
            .count();
        let want_sym_col = want_sym_start - err_line2_start + 1;
        assert_eq!(
            diag.get("start").and_then(JsonValue::as_i64),
            Some(want_sym_start as i64)
        );
        assert_eq!(
            diag.get("end").and_then(JsonValue::as_i64),
            Some(want_sym_end as i64)
        );
        assert_eq!(
            diag.get("column_utf16").and_then(JsonValue::as_i64),
            Some(want_sym_col as i64)
        );

        // 4. Compiling a second valid file into out_srv reports only the new class.
        let good2_kt = scratch.join("Good2.kt");
        std::fs::write(&good2_kt, "package parity\nfun b(): Int = 2\n").unwrap();
        let srv_ok2 = JsonValue::parse(
            &own.run_text(
                KtcheckMode::Server,
                "compile",
                &compile_req(&good2_kt, &out_srv, &["-nowarn"]),
                None,
            )
            .expect("server compile ok2"),
        )
        .unwrap();
        assert_eq!(
            srv_ok2.get("classes").unwrap().items(),
            &[JsonValue::str("parity.Good2Kt")]
        );
        assert!(out_srv.join("parity/GoodKt.class").is_file());
        assert!(out_srv.join("parity/Good2Kt.class").is_file());

        // 5. Status-1 input errors (invalid flag, NUL path) match between modes and keep the
        //    warm server alive (dropped stays 0, started stays 1).
        let bad_flag_one = compile_req(&good_kt, &out_one, &["--bogus"]);
        let bad_flag_srv = compile_req(&good_kt, &out_srv, &["--bogus"]);
        let e_one = own
            .run_text(KtcheckMode::OneShot, "compile", &bad_flag_one, None)
            .unwrap_err();
        let e_srv = own
            .run_text(KtcheckMode::Server, "compile", &bad_flag_srv, None)
            .unwrap_err();
        assert!(e_one.contains("exit status: 1"), "{e_one}");
        assert!(e_srv.contains("exit status: 1"), "{e_srv}");

        let nul_parse = JsonValue::object([("sources", JsonValue::strs(["/tmp/bad\0path.kt"]))]);
        let e_nul_one = own
            .run_text(KtcheckMode::OneShot, "parse", &nul_parse, None)
            .unwrap_err();
        let e_nul_srv = own
            .run_text(KtcheckMode::Server, "parse", &nul_parse, None)
            .unwrap_err();
        assert!(e_nul_one.contains("exit status: 1"), "{e_nul_one}");
        assert_eq!(e_nul_one, e_nul_srv);

        let nul_compile = JsonValue::object([
            ("sources", JsonValue::strs([good_kt.display().to_string()])),
            ("output", JsonValue::str("/tmp/bad\0out")),
        ]);
        let e_nc_srv = own
            .run_text(KtcheckMode::Server, "compile", &nul_compile, None)
            .unwrap_err();
        assert!(e_nc_srv.contains("exit status: 1"), "{e_nc_srv}");

        // Server is still alive after all status-1 failures and serves a follow-up request.
        let follow = own
            .run_text(KtcheckMode::Server, "parse", &parse_req, None)
            .expect("follow-up parse after status-1 errors");
        assert_eq!(follow, one_parse);
        let stats = own.server_stats();
        assert_eq!(stats.started, 1, "status-1 errors killed server: {stats:?}");
        assert_eq!(
            stats.dropped, 0,
            "status-1 errors dropped server: {stats:?}"
        );

        // 6. CLI `-o /` exits with status 1 (not NPE / status 3).
        let cli_req = scratch.join("cli-req.json");
        std::fs::write(&cli_req, parse_req.to_json()).unwrap();
        let cli_out = tool
            .command()
            .args(["parse", &cli_req.display().to_string(), "-o", "/"])
            .output()
            .expect("run ktcheck -o /");
        assert_eq!(
            cli_out.status.code(),
            Some(1),
            "expected status 1 for -o /, got {:?}: {}",
            cli_out.status,
            String::from_utf8_lossy(&cli_out.stderr)
        );
        let cli_err = String::from_utf8_lossy(&cli_out.stderr);
        assert!(!cli_err.contains("NullPointerException"), "{cli_err}");
    }

    #[test]
    fn ktcheck_pool_recovery_timeout_status3_and_cap() {
        let Some(tool) = ktcheck_or_skip("ktcheck_pool_recovery_timeout_status3_and_cap") else {
            return;
        };
        let stdlib = kotlin_fixture_classpath("basics")
            .expect("basics classpath")
            .into_iter()
            .next()
            .expect("kotlin-stdlib jar");
        let scratch = ScratchDir::new("ktcheck-recovery");
        let good_kt = scratch.join("Ok.kt");
        std::fs::write(&good_kt, "package rec\nfun ok(x: Int): Int = x + 1\n").unwrap();
        let good_parse =
            JsonValue::object([("sources", JsonValue::strs([good_kt.display().to_string()]))]);

        // 1. Timeout drops the busy server and the next request recovers on a fresh server.
        let own = tool.with_own_pool_limits(1, Duration::from_secs(60));
        own.run_text(KtcheckMode::Server, "parse", &good_parse, None)
            .expect("warm server");
        let warm = own.server_stats();
        assert_eq!(warm.started, 1);
        assert_eq!(warm.served, 1);
        assert_eq!(warm.dropped, 0);

        let big_kt = scratch.join("Big.kt");
        let mut big_src = String::from("package rec\n");
        for i in 0..80 {
            use std::fmt::Write as _;
            let _ = writeln!(big_src, "fun f{i}(x: Int): Int = x + {i}");
        }
        std::fs::write(&big_kt, big_src).unwrap();
        let slow_compile = JsonValue::object([
            ("sources", JsonValue::strs([big_kt.display().to_string()])),
            ("classpath", JsonValue::strs([stdlib.display().to_string()])),
            (
                "output",
                JsonValue::str(&scratch.join("out-timeout").display().to_string()),
            ),
        ]);
        let timeout_err = own
            .run_text(
                KtcheckMode::Server,
                "compile",
                &slow_compile,
                Some(Duration::from_millis(5)),
            )
            .unwrap_err();
        assert!(
            timeout_err.contains("did not finish within"),
            "{timeout_err}"
        );
        let after_timeout = own.server_stats();
        assert_eq!(after_timeout.dropped, warm.dropped + 1, "{after_timeout:?}");
        own.run_text(KtcheckMode::Server, "parse", &good_parse, None)
            .expect("recover after timeout");
        let recovered = own.server_stats();
        assert_eq!(recovered.started, warm.started + 1, "{recovered:?}");
        assert_eq!(recovered.served, warm.served + 1, "{recovered:?}");

        // 2. Exit status 3 (StackOverflowError from deeply nested parens) retires the server
        //    and the next request recovers on a fresh server.
        let deep_kt = scratch.join("Deep.kt");
        let depth = 20_000;
        std::fs::write(
            &deep_kt,
            format!(
                "package deep\nfun f(x: Int): Int = {}x{}\n",
                "(".repeat(depth),
                ")".repeat(depth)
            ),
        )
        .unwrap();
        let deep_parse =
            JsonValue::object([("sources", JsonValue::strs([deep_kt.display().to_string()]))]);
        for mode in [KtcheckMode::OneShot, KtcheckMode::Server] {
            let err = own.run_text(mode, "parse", &deep_parse, None).unwrap_err();
            assert!(
                err.contains("exit status: 3"),
                "{mode:?}: expected status 3: {err}"
            );
            assert!(
                err.contains("StackOverflowError"),
                "{mode:?}: expected StackOverflowError: {err}"
            );
        }
        let after_s3 = own.server_stats();
        assert_eq!(after_s3.dropped, recovered.dropped + 1, "{after_s3:?}");
        assert_eq!(after_s3.started, recovered.started, "{after_s3:?}");
        own.run_text(KtcheckMode::Server, "parse", &good_parse, None)
            .expect("recover after status 3");
        let after_s3_rec = own.server_stats();
        assert_eq!(
            after_s3_rec.started,
            after_s3.started + 1,
            "{after_s3_rec:?}"
        );
        assert_eq!(after_s3_rec.served, after_s3.served + 1, "{after_s3_rec:?}");

        // 3. Concurrent calls exceeding pool cap retire surplus servers and idle reaper stops
        //    the remaining server.
        let cap_pool = tool.with_own_pool_limits(1, Duration::from_secs(2));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    cap_pool
                        .run_text(KtcheckMode::Server, "parse", &good_parse, None)
                        .expect("concurrent server parse")
                });
            }
        });
        let busy = cap_pool.server_stats();
        assert!(busy.started >= 2, "{busy:?}");
        assert_eq!(busy.retired, busy.started - 1, "{busy:?}");
        assert_eq!(busy.dropped, 0, "{busy:?}");

        let deadline = Instant::now() + Duration::from_secs(30);
        while cap_pool.server_stats().retired < busy.started && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        let idle = cap_pool.server_stats();
        assert_eq!(idle.retired, idle.started, "{idle:?}");
        #[cfg(target_os = "linux")]
        for pid in cap_pool.server_pids() {
            assert!(
                !Path::new(&format!("/proc/{pid}")).exists(),
                "server {pid} still runs"
            );
        }
    }
}
