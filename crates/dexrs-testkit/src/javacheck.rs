//! The JDK on this machine, `tools/javacheck` built once per test process, and the Java
//! fixture sets compiled the way `scripts/build-fixtures.sh` compiles them.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, mpsc};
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

/// `tools/javacheck`, built for this test process: the command line that runs it and what
/// `javacheck version` reported.
#[derive(Debug)]
pub struct Javacheck {
    jdk: &'static Jdk,
    classes: PathBuf,
    version: JsonValue,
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

    /// Runs `javacheck <command>` on `input` (written to a temporary file) and reads the
    /// JSON it prints. `Err` holds the exit status and standard error when it fails, or the
    /// reason its output does not parse. Standard error of a successful run is dropped.
    /// Waits as long as the command runs; [`run_with_timeout`](Self::run_with_timeout)
    /// bounds the wait.
    pub fn run(&self, command: &str, input: &JsonValue) -> Result<JsonValue, String> {
        self.run_bounded(command, input, None)
    }

    /// [`run`](Self::run) that gives up after `timeout`: javacheck is killed and `Err` says
    /// so, with what it had written to standard error, so that a test fails instead of
    /// hanging. javacheck's child JVM stops by itself at its next answer once javacheck is
    /// gone. For `exec`, its `budget_ms` input ends the run with a partial result instead.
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
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let file = std::env::temp_dir().join(format!(
            "javacheck-{}-{}.json",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&file, input.to_json())
            .map_err(|e| format!("write {}: {e}", file.display()))?;
        let result = self.run_file(command, &file, timeout);
        let _ = std::fs::remove_file(&file);
        let (status, stdout, stderr) = result?;
        if !status.success() {
            return Err(format!(
                "javacheck {command} failed ({status}): {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        let text = String::from_utf8(stdout)
            .map_err(|e| format!("javacheck {command} printed invalid UTF-8: {e}"))?;
        JsonValue::parse(&text).map_err(|e| format!("javacheck {command} printed bad JSON: {e}"))
    }

    /// Runs `javacheck <command> <file>` and collects its exit status, standard output and
    /// standard error, killing it after `timeout`.
    fn run_file(
        &self,
        command: &str,
        file: &Path,
        timeout: Option<Duration>,
    ) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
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
                    return Err(format!(
                        "javacheck {command} did not finish within {:.1} s and was killed: {}",
                        limit.as_secs_f64(),
                        String::from_utf8_lossy(&err)
                    ));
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
        };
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
