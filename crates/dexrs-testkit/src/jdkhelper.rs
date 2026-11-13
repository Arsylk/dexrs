//! `tools/jdkhelper`, the JVM helper of `docs/DEOBF.md` §3.4, built once per test process with
//! the JDK of [`crate::jdk`] (`docs/TESTING.md`, plugin phase oracles).

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use crate::javacheck::{Jdk, fnv1a, jdk};
use crate::json::JsonValue;
use crate::workspace_root;

/// `tools/jdkhelper`, built for this test process: the command line that runs it and what
/// `jdkhelper version` printed.
#[derive(Debug)]
pub struct JdkHelperBuild {
    jdk: &'static Jdk,
    classes: PathBuf,
    hello: JsonValue,
}

impl JdkHelperBuild {
    /// The command line that runs the helper, without its command:
    /// `java -cp <classes> jdkhelper.Main`.
    pub fn command_line(&self) -> Vec<OsString> {
        vec![
            self.jdk.java.clone().into_os_string(),
            "-cp".into(),
            self.classes.clone().into_os_string(),
            "jdkhelper.Main".into(),
        ]
    }

    /// A [`Command`] for [`command_line`](Self::command_line), ready for a command.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.jdk.java);
        c.arg("-cp").arg(&self.classes).arg("jdkhelper.Main");
        c
    }

    /// The JDK the helper runs on.
    pub fn jdk(&self) -> &'static Jdk {
        self.jdk
    }

    /// The directory holding the compiled helper.
    pub fn classes(&self) -> &Path {
        &self.classes
    }

    /// What `jdkhelper version` printed: the `hello` object (`helper`, `version`, `protocol`,
    /// `vendor`, `jdk`, `unicode`).
    pub fn hello(&self) -> &JsonValue {
        &self.hello
    }

    /// A running helper behind the `dexrs` binary's own client (`docs/DEOBF.md` §3.4: the
    /// frames, the handshake, the restarts and the per-run reply cache), whose call frames
    /// carry the API range `min..=max`: the `JdkOracle` a test hands the evaluator. Only with
    /// the `classset` feature, which links the `dexrs` crate. `Err` says why the helper did
    /// not start.
    #[cfg(feature = "classset")]
    pub fn client(&self, min: u32, max: u32) -> Result<dexrs::jdkhelper::JdkHelper, String> {
        let launch = dexrs::jdkhelper::HelperLaunch {
            program: self.jdk.java.clone(),
            // The JVM options of the binary's `launch_for`.
            args: [
                "-Xmx2g",
                "-Xss8m",
                "-XX:+UseSerialGC",
                "-XX:-UsePerfData",
                "-XX:+ExitOnOutOfMemoryError",
                "-XX:+DisplayVMOutputToStderr",
                "-Xlog:disable",
                "-Xlog:all=warning:stderr",
                "-Dfile.encoding=UTF-8",
                "-cp",
            ]
            .iter()
            .map(OsString::from)
            .chain([self.classes.clone().into_os_string()])
            .chain(["jdkhelper.Main", "serve"].iter().map(OsString::from))
            .collect(),
            env: Vec::new(),
        };
        let api = dexrs::jdkhelper::ApiRange { min, max };
        dexrs::jdkhelper::JdkHelper::start(dexrs::jdkhelper::HelperOptions::new(launch, api))
            .map_err(|e| e.to_string())
    }

    /// Runs `jdkhelper <command>` with no input and returns its exit status, standard output
    /// and standard error; kills it and returns `Err` after `timeout`, so that a test fails
    /// instead of hanging.
    pub fn run(
        &self,
        command: &str,
        timeout: Duration,
    ) -> Result<(ExitStatus, String, String), String> {
        let mut child = self
            .command()
            .arg(command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("run jdkhelper {command}: {e}"))?;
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
        let out = drain(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let err = drain(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() >= timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "jdkhelper {command} did not finish within {:.1} s and was killed",
                        timeout.as_secs_f64()
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("wait for jdkhelper {command}: {e}"));
                }
            }
        };
        let grace = Duration::from_secs(30);
        let text = |rx: mpsc::Receiver<Vec<u8>>| {
            String::from_utf8_lossy(&rx.recv_timeout(grace).unwrap_or_default()).into_owned()
        };
        Ok((status, text(out), text(err)))
    }
}

/// `tools/jdkhelper` built once per test process with the JDK of [`jdk`], into
/// `tools/jdkhelper/build/rust-<hash>` (one directory per content of the sources, the build
/// script and the JDK, so concurrent test processes share it: each builds into a directory of
/// its own and renames it into place). `Err` says why there is no JDK 17 or newer; a JDK that
/// fails to build the helper panics, since that is a bug.
pub fn jdkhelper() -> Result<&'static JdkHelperBuild, &'static str> {
    static TOOL: OnceLock<Result<JdkHelperBuild, String>> = OnceLock::new();
    TOOL.get_or_init(|| {
        let jdk = jdk().map_err(str::to_string)?;
        let classes = build(jdk).unwrap_or_else(|e| panic!("build jdkhelper: {e}"));
        let mut tool = JdkHelperBuild {
            jdk,
            classes,
            hello: JsonValue::Null,
        };
        let (status, out, err) = tool
            .run("version", Duration::from_secs(120))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(status.success(), "jdkhelper version: {err}");
        tool.hello = JsonValue::parse(out.trim())
            .unwrap_or_else(|e| panic!("jdkhelper version printed bad JSON: {e}"));
        Ok(tool)
    })
    .as_ref()
    .map_err(String::as_str)
}

/// [`jdkhelper`], or `None` after printing `skipping <test>: <reason>` when this machine has
/// no JDK 17 or newer.
pub fn jdkhelper_or_skip(test: &str) -> Option<&'static JdkHelperBuild> {
    match jdkhelper() {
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

/// The helper's directory, `tools/jdkhelper`.
pub fn jdkhelper_dir() -> PathBuf {
    workspace_root().join("tools").join("jdkhelper")
}

/// The helper's sources, `tools/jdkhelper/src/jdkhelper/*.java`, in byte order of their names.
pub fn jdkhelper_sources() -> Vec<PathBuf> {
    let src = jdkhelper_dir().join("src").join("jdkhelper");
    let mut sources: Vec<PathBuf> = std::fs::read_dir(&src)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "java"))
                .collect()
        })
        .unwrap_or_default();
    sources.sort();
    sources
}

fn build(jdk: &Jdk) -> Result<PathBuf, String> {
    let root = jdkhelper_dir();
    let script = root.join("build.sh");
    let sources = jdkhelper_sources();
    if sources.is_empty() {
        return Err(format!("no sources under {}", root.display()));
    }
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
    let done = |d: &Path| d.join("jdkhelper").join("Main.class").is_file();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sources_are_found_in_name_order() {
        let sources = jdkhelper_sources();
        assert!(
            sources.iter().any(|p| p.ends_with("jdkhelper/Main.java")),
            "{sources:?}"
        );
        assert!(
            sources
                .windows(2)
                .all(|w| w[0].to_string_lossy() < w[1].to_string_lossy())
        );
        assert!(jdkhelper_dir().join("build.sh").is_file());
    }

    #[test]
    fn the_helper_builds_and_says_hello() {
        let Some(tool) = jdkhelper_or_skip("the_helper_builds_and_says_hello") else {
            return;
        };
        assert_eq!(
            tool.hello().get("helper").and_then(JsonValue::as_string),
            Some("dexrs-jdkhelper".to_owned())
        );
        assert!(tool.classes().join("jdkhelper/Main.class").is_file());
        assert_eq!(tool.command_line().len(), 4);
        // A usage error exits with status 2.
        let (status, _, err) = tool.run("nonsense", Duration::from_secs(120)).unwrap();
        assert_eq!(status.code(), Some(2), "{err}");
    }
}
