//! Availability (`docs/DEOBF.md` §3.4): which JDK runs the helper, the helper's build in the
//! user's cache, and the client a run gets, or why it gets none.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use dexrs_plugin::{JdkOracle, JdkReply, JdkRequest, MemberRef, PluginOptions, WireValue};
use sha2::{Digest, Sha256};

use super::client::{
    ApiRange, HELPER_VERSION, HelperLaunch, HelperLog, HelperOptions, JVM_OPTION_VARIABLES,
    JdkHelper, NoHelper,
};
use super::sources::{JAVAC_FLAGS, SOURCES};

/// The id of the plugin whose runs get a helper.
const STRING_DECRYPT: &str = "string-decrypt";

/// The API level of the class set a run is checked against: the embedded `android-37` set.
/// A class set file does not record its level, and neither does `--no-framework`; for those
/// the highest level the helper's tables know is the conservative bound (more levels to hold
/// on, never fewer).
pub const CLASS_SET_API: u32 = 37;

/// The oldest JDK feature release the helper runs on (`docs/DEOBF.md` §3.4).
pub const MIN_HELPER_JDK: u32 = 17;

/// The variable naming the JDK home that [`JdkChoice::Auto`] takes before `PATH`
/// (`docs/DECOMPILE.md` §12), the one the oracle tools of the test kit use.
const JDK_HOME_VARIABLE: &str = "JAVACHECK_JAVA_HOME";

/// How long the JDK's version probe and the helper's build may take.
const TOOL_TIMEOUT: Duration = Duration::from_secs(300);

/// Which JDK runs the helper: the command line's `--jdk <path>` and `--no-jdk-helper`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum JdkChoice {
    /// `$JAVACHECK_JAVA_HOME/bin/java` when that variable is set and not empty, else the `java`
    /// on `PATH` (`docs/DECOMPILE.md` §12); with the `javac` beside it (after symbolic links
    /// are resolved).
    #[default]
    Auto,
    /// A JDK given by its home directory (`bin/java`, `bin/javac`) or by its `java`.
    Jdk(PathBuf),
    /// No helper (`--no-jdk-helper`).
    Off,
}

/// The JDK that builds and runs the helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperJdk {
    /// The `java` launcher.
    pub java: PathBuf,
    /// The `javac` beside it.
    pub javac: PathBuf,
    /// What `javac -version` printed.
    pub version_text: String,
    /// The feature release (17, 21, 25, ..).
    pub feature: u32,
}

/// The API range of a run with `plugins`: `string-decrypt.min-sdk` (1 when unset) to
/// [`CLASS_SET_API`].
#[must_use]
pub fn api_range(plugins: &PluginOptions) -> ApiRange {
    let min = plugins
        .int(STRING_DECRYPT, "min-sdk")
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1);
    ApiRange {
        min,
        max: CLASS_SET_API.max(min),
    }
}

/// A log that writes each line to standard error as `dexrs: jdkhelper: <line>`.
#[must_use]
pub fn stderr_log() -> HelperLog {
    Arc::new(|line| {
        use std::io::Write as _;
        // Nothing is left to report a failure to write to standard error to.
        let _ = writeln!(std::io::stderr().lock(), "dexrs: jdkhelper: {line}");
    })
}

/// The helper of a run: started when `plugins` enables `string-decrypt` and `choice` is not
/// [`JdkChoice::Off`], else `None`. A run whose helper cannot be found, built or started has
/// none either; the reason goes to `log`, and every call that needs the helper is not folded
/// (`docs/DEOBF.md` §3.4). With `appended-key-cipher` on, an unavailable `cipher` is
/// reported to `log` once, here ([`check_appended_key_cipher`], §11.2).
pub fn start_for_run(
    plugins: &PluginOptions,
    choice: &JdkChoice,
    log: &HelperLog,
) -> Option<JdkHelper> {
    if !plugins.is_enabled(STRING_DECRYPT) {
        return None;
    }
    let helper = if *choice == JdkChoice::Off {
        None
    } else {
        match start_helper(choice, api_range(plugins), log) {
            Ok(helper) => Some(helper),
            Err(e) => {
                log(&format!(
                    "no JVM helper ({e}); calls that need it are not folded"
                ));
                None
            }
        }
    };
    check_appended_key_cipher(plugins, helper.as_ref().map(|h| h as &dyn JdkOracle), log);
    helper
}

/// With `string-decrypt.appended-key-cipher` on (`docs/DEOBF.md` §11.2), whether the run can
/// decrypt with the configured `cipher`: the helper answers `Cipher.getInstance(<cipher>)`
/// under the run's API range. When it cannot (no helper, or the helper refuses the
/// transformation: outside its whitelist or Android's tables), one line goes to `log` and
/// `false` is returned; with the mode off nothing is asked and `true` is returned.
pub fn check_appended_key_cipher(
    plugins: &PluginOptions,
    helper: Option<&dyn JdkOracle>,
    log: &HelperLog,
) -> bool {
    if plugins.bool(STRING_DECRYPT, "appended-key-cipher") != Some(true) {
        return true;
    }
    let cipher = plugins
        .str(STRING_DECRYPT, "cipher")
        .unwrap_or("AES/ECB/PKCS5Padding");
    let why = match helper {
        None => "no JVM helper in this run".to_owned(),
        Some(h) => match h.call(&cipher_probe(cipher)) {
            Ok(JdkReply::Value(_)) => return true,
            Ok(JdkReply::Refused { reason }) => reason.into_string(),
            Ok(JdkReply::Threw { class }) => format!("Cipher.getInstance threw {class}"),
            Ok(JdkReply::Void) => "Cipher.getInstance answered void".to_owned(),
            Err(failure) => format!("the helper failed: {failure}"),
        },
    };
    log(&format!(
        "string-decrypt: appended-key-cipher: cipher `{cipher}` is unavailable ({why}); \
         nothing is decrypted in that mode"
    ));
    false
}

/// `Cipher.getInstance(cipher)`: the request that says whether `cipher` is available (the
/// same as `dexrs_deobf::jdk::appended::cipher_probe`, built here so that the binary needs no
/// plugin crate for it).
fn cipher_probe(cipher: &str) -> JdkRequest {
    JdkRequest {
        member: MemberRef::new(
            "Ljavax/crypto/Cipher;",
            "getInstance",
            "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
        ),
        receiver: None,
        args: vec![WireValue::string(cipher)],
    }
}

/// Finds the JDK of `choice`, builds the helper into the cache ([`cache_root`]) unless it is
/// there, and starts it with the API range `api` and the log `log`.
///
/// # Errors
///
/// [`NoHelper`] with the reason: no JDK 17 or newer, no cache directory, a failed build, or
/// a failed handshake.
pub fn start_helper(
    choice: &JdkChoice,
    api: ApiRange,
    log: &HelperLog,
) -> Result<JdkHelper, NoHelper> {
    let jdk = locate_jdk(choice)?;
    let root = cache_root()?;
    let classes = build_helper(&jdk, &root)?;
    let mut opts = HelperOptions::new(launch_for(&jdk, &classes), api);
    opts.log = log.clone();
    JdkHelper::start(opts)
}

/// The command that runs the helper built into `classes` with `jdk`. The heap is fixed so
/// that no reply depends on the machine's memory; an out-of-memory error ends the process,
/// an infrastructure failure, never a reply. The JVM writes its own messages (unified
/// logging's warnings, the out-of-memory notice) to standard error, never into the frame
/// stream, and the client removes the variables that could add options
/// (`JAVA_TOOL_OPTIONS`, `JDK_JAVA_OPTIONS`, `_JAVA_OPTIONS`).
#[must_use]
pub fn launch_for(jdk: &HelperJdk, classes: &Path) -> HelperLaunch {
    HelperLaunch {
        program: jdk.java.clone(),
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
        .chain([classes.as_os_str().to_owned()])
        .chain(["jdkhelper.Main", "serve"].iter().map(OsString::from))
        .collect(),
        env: Vec::new(),
    }
}

/// The JDK of `choice`: its `java`, the `javac` beside it, and the version `javac -version`
/// reports, which must be [`MIN_HELPER_JDK`] or newer.
///
/// # Errors
///
/// [`NoHelper`] when `choice` is [`JdkChoice::Off`], there is no `java` or no `javac` beside
/// it, the version cannot be read, or it is older than 17.
pub fn locate_jdk(choice: &JdkChoice) -> Result<HelperJdk, NoHelper> {
    let java = match choice {
        JdkChoice::Off => return Err(NoHelper::new("the JVM helper is off")),
        JdkChoice::Jdk(p) if p.is_dir() => p.join("bin").join("java"),
        JdkChoice::Jdk(p) => p.clone(),
        JdkChoice::Auto => default_java(
            std::env::var_os(JDK_HOME_VARIABLE),
            std::env::var_os("PATH"),
        )?,
    };
    if !java.is_file() {
        return Err(NoHelper::new(format!("no java at {}", java.display())));
    }
    // `javac` beside the real `java`, after symbolic links such as /usr/bin/java.
    let real = std::fs::canonicalize(&java).unwrap_or_else(|_| java.clone());
    let javac = real.with_file_name(javac_name());
    if !javac.is_file() {
        return Err(NoHelper::new(format!(
            "no javac beside {} (a JRE is not enough)",
            real.display()
        )));
    }
    let (status, out, err) = run_bounded(Command::new(&javac).arg("-version"), TOOL_TIMEOUT)
        .map_err(|e| NoHelper::new(format!("{}: {e}", javac.display())))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    if !status.success() {
        return Err(NoHelper::new(format!(
            "{} -version failed ({status}): {}",
            javac.display(),
            text.trim()
        )));
    }
    let version = text
        .split_whitespace()
        .skip_while(|w| *w != "javac")
        .nth(1)
        .ok_or_else(|| NoHelper::new(format!("cannot read the javac version in {text:?}")))?;
    let feature = feature_release(version)
        .ok_or_else(|| NoHelper::new(format!("cannot read the javac version {version:?}")))?;
    if feature < MIN_HELPER_JDK {
        return Err(NoHelper::new(format!(
            "{} is version {version}; the JVM helper needs {MIN_HELPER_JDK} or newer",
            javac.display()
        )));
    }
    Ok(HelperJdk {
        java: real,
        javac,
        version_text: text.trim().to_owned(),
        feature,
    })
}

/// `javac`, with the executable suffix of the platform.
fn javac_name() -> String {
    format!("javac{}", std::env::consts::EXE_SUFFIX)
}

/// The `java` of [`JdkChoice::Auto`] for the values of `$JAVACHECK_JAVA_HOME` (`home`) and
/// `$PATH` (`path`): `<home>/bin/java` when `home` is set and not empty, else the first `java`
/// on `path`.
///
/// # Errors
///
/// [`NoHelper`] when `home` holds no `bin/java`, or `home` is unset and no `java` is on `path`.
fn default_java(home: Option<OsString>, path: Option<OsString>) -> Result<PathBuf, NoHelper> {
    let java = format!("java{}", std::env::consts::EXE_SUFFIX);
    if let Some(home) = home.filter(|h| !h.is_empty()) {
        let at = PathBuf::from(home).join("bin").join(java);
        return if at.is_file() {
            Ok(at)
        } else {
            Err(NoHelper::new(format!(
                "no java at {} (${JDK_HOME_VARIABLE})",
                at.display()
            )))
        };
    }
    path.and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(&java))
            .find(|p| p.is_file())
    })
    .ok_or_else(|| NoHelper::new("no java on PATH"))
}

/// The feature release of a Java version string: 8 for `1.8.0_412`, 25 for `25.0.3`, `25-ea`
/// or `25+36`.
#[must_use]
pub fn feature_release(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '-', '+', '_']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

/// Where the helper's builds live: `$XDG_CACHE_HOME/dexrs/jdkhelper`, or
/// `$HOME/.cache/dexrs/jdkhelper` when `XDG_CACHE_HOME` is unset or not absolute.
///
/// # Errors
///
/// [`NoHelper`] when neither variable gives an absolute directory.
pub fn cache_root() -> Result<PathBuf, NoHelper> {
    let absolute = |v: Option<OsString>| v.map(PathBuf::from).filter(|p| p.is_absolute());
    absolute(std::env::var_os("XDG_CACHE_HOME"))
        .or_else(|| absolute(std::env::var_os("HOME")).map(|h| h.join(".cache")))
        .map(|c| c.join("dexrs").join("jdkhelper"))
        .ok_or_else(|| {
            NoHelper::new("no cache directory for the helper's build (XDG_CACHE_HOME, HOME)")
        })
}

/// The name of the helper's build directory for `jdk`: the SHA-256 (first 16 bytes, in hex)
/// of the helper version, the javac flags, every source by name and content, the javac's
/// path and what its `-version` printed.
#[must_use]
pub fn build_digest(jdk: &HelperJdk) -> String {
    let mut h = Sha256::new();
    let mut part = |bytes: &[u8]| {
        h.update((bytes.len() as u64).to_be_bytes());
        h.update(bytes);
    };
    part(b"dexrs-jdkhelper");
    part(HELPER_VERSION.as_bytes());
    for flag in JAVAC_FLAGS {
        part(flag.as_bytes());
    }
    for (name, text) in SOURCES {
        part(name.as_bytes());
        part(text.as_bytes());
    }
    part(jdk.javac.to_string_lossy().as_bytes());
    part(jdk.version_text.as_bytes());
    h.finalize()
        .iter()
        .take(16)
        .fold(String::new(), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Builds the helper with `jdk`'s javac into `root/<digest>` ([`build_digest`]) unless that
/// directory holds a build, and returns its class directory. Each process builds into a
/// directory of its own and renames it into place, so concurrent runs share one build.
///
/// # Errors
///
/// [`NoHelper`] when the directories cannot be written or javac fails.
pub fn build_helper(jdk: &HelperJdk, root: &Path) -> Result<PathBuf, NoHelper> {
    let dir = root.join(build_digest(jdk));
    let classes = |d: &Path| d.join("classes");
    let done = |d: &Path| classes(d).join("jdkhelper").join("Main.class").is_file();
    if done(&dir) {
        return Ok(classes(&dir));
    }
    let fail = |what: String| NoHelper::new(format!("cannot build the helper: {what}"));
    std::fs::create_dir_all(root).map_err(|e| fail(format!("{}: {e}", root.display())))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = root.join(format!(".tmp-{}-{nanos}", std::process::id()));
    let result = compile_into(jdk, &tmp);
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(fail(e));
    }
    match std::fs::rename(&tmp, &dir) {
        Ok(()) => Ok(classes(&dir)),
        // Another process put the same build in place first.
        Err(_) if done(&dir) => {
            let _ = std::fs::remove_dir_all(&tmp);
            Ok(classes(&dir))
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            Err(fail(format!(
                "rename {} to {}: {e}",
                tmp.display(),
                dir.display()
            )))
        }
    }
}

/// Writes the embedded sources under `tmp/src/jdkhelper` and compiles them into
/// `tmp/classes` with the flags of `tools/jdkhelper/build.sh`.
fn compile_into(jdk: &HelperJdk, tmp: &Path) -> Result<(), String> {
    let src = tmp.join("src").join("jdkhelper");
    std::fs::create_dir_all(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    let mut files = Vec::new();
    for (name, text) in SOURCES {
        let p = src.join(name);
        std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))?;
        files.push(p);
    }
    let out = tmp.join("classes");
    let mut javac = Command::new(&jdk.javac);
    javac.args(JAVAC_FLAGS).arg("-d").arg(&out).args(&files);
    let (status, stdout, stderr) = run_bounded(&mut javac, TOOL_TIMEOUT)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "javac failed ({status}): {}{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        ))
    }
}

/// Runs `cmd` with no input and without the JVM option variables, collects its exit status
/// and outputs, and kills it after `timeout`.
fn run_bounded(
    cmd: &mut Command,
    timeout: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
    // javac is a JVM too: the user's option variables could change what it prints, and so the
    // build's digest, or make it fail.
    for name in JVM_OPTION_VARIABLES {
        cmd.env_remove(name);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run it: {e}"))?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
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
                return Err(format!("did not finish within {} s", timeout.as_secs()));
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait: {e}"));
            }
        }
    };
    let grace = Duration::from_secs(10);
    Ok((
        status,
        out.recv_timeout(grace).unwrap_or_default(),
        err.recv_timeout(grace).unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_releases() {
        assert_eq!(feature_release("25.0.3"), Some(25));
        assert_eq!(feature_release("17"), Some(17));
        assert_eq!(feature_release("21-ea"), Some(21));
        assert_eq!(feature_release("25+36"), Some(25));
        assert_eq!(feature_release("1.8.0_412"), Some(8));
        assert_eq!(feature_release("x"), None);
    }

    #[test]
    fn the_api_range_runs_from_min_sdk_to_the_class_set() {
        let none = PluginOptions::new();
        assert_eq!(api_range(&none), ApiRange { min: 1, max: 37 });
    }

    #[test]
    fn off_and_missing_jdks_give_no_helper() {
        assert_eq!(
            locate_jdk(&JdkChoice::Off).unwrap_err().reason(),
            "the JVM helper is off"
        );
        let e = locate_jdk(&JdkChoice::Jdk("/nonexistent/jdk".into())).unwrap_err();
        assert!(e.reason().starts_with("no java at /nonexistent/jdk"), "{e}");
        let opts = PluginOptions::new();
        // string-decrypt is not enabled: no helper and nothing logged.
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let log: HelperLog = Arc::new(move |l| sink.lock().unwrap().push(l.to_owned()));
        assert!(start_for_run(&opts, &JdkChoice::Auto, &log).is_none());
        assert!(lines.lock().unwrap().is_empty());
    }

    #[test]
    fn auto_takes_javacheck_java_home_before_path() {
        let java = format!("java{}", std::env::consts::EXE_SUFFIX);
        let root = std::env::temp_dir().join(format!("dexrs-default-java-{}", std::process::id()));
        let home = root.join("home");
        let on_path = root.join("path");
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::create_dir_all(&on_path).unwrap();
        std::fs::write(home.join("bin").join(&java), b"").unwrap();
        std::fs::write(on_path.join(&java), b"").unwrap();
        let path = Some(on_path.clone().into_os_string());
        // The variable first, as the test kit's jdk() does; an empty one counts as unset.
        assert_eq!(
            default_java(Some(home.clone().into_os_string()), path.clone()).unwrap(),
            home.join("bin").join(&java)
        );
        assert_eq!(
            default_java(None, path.clone()).unwrap(),
            on_path.join(&java)
        );
        assert_eq!(
            default_java(Some(OsString::new()), path.clone()).unwrap(),
            on_path.join(&java)
        );
        // A variable naming no JDK is not passed over for PATH: the reason names it.
        let e = default_java(Some(root.join("none").into_os_string()), path).unwrap_err();
        assert!(e.reason().contains("$JAVACHECK_JAVA_HOME"), "{e}");
        assert_eq!(
            default_java(None, None).unwrap_err().reason(),
            "no java on PATH"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn launch_runs_the_serve_command_with_a_fixed_heap() {
        let jdk = HelperJdk {
            java: "/jdk/bin/java".into(),
            javac: "/jdk/bin/javac".into(),
            version_text: "javac 21.0.4".into(),
            feature: 21,
        };
        let l = launch_for(&jdk, Path::new("/cache/x/classes"));
        assert_eq!(l.program, PathBuf::from("/jdk/bin/java"));
        let args: Vec<String> = l
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.starts_with(&["-Xmx2g".to_owned()]));
        // The JVM's own output goes to standard error, never into the frame stream.
        for flag in [
            "-XX:+DisplayVMOutputToStderr",
            "-Xlog:disable",
            "-Xlog:all=warning:stderr",
            "-XX:+ExitOnOutOfMemoryError",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag}: {args:?}");
        }
        let disable = args.iter().position(|a| a == "-Xlog:disable").unwrap();
        let stderr = args
            .iter()
            .position(|a| a == "-Xlog:all=warning:stderr")
            .unwrap();
        assert!(disable < stderr, "{args:?}");
        assert!(l.env.is_empty());
        assert!(args.ends_with(&[
            "-cp".to_owned(),
            "/cache/x/classes".to_owned(),
            "jdkhelper.Main".to_owned(),
            "serve".to_owned()
        ]));
        // The digest depends on the JDK.
        let other = HelperJdk {
            version_text: "javac 21.0.5".into(),
            ..jdk.clone()
        };
        assert_ne!(build_digest(&jdk), build_digest(&other));
        assert_eq!(build_digest(&jdk).len(), 32);
    }

    /// `docs/DEOBF.md` §11.2: with `appended-key-cipher` on, an unavailable cipher is reported
    /// once (no helper, or the helper refuses the probe); an available one, or the mode off,
    /// says nothing.
    #[cfg(feature = "string-decrypt")]
    #[test]
    fn an_unavailable_appended_key_cipher_is_reported_once() {
        use std::sync::Mutex;

        struct Answer(JdkReply, dexrs_plugin::JdkIdentity, Mutex<Vec<JdkRequest>>);
        impl JdkOracle for Answer {
            fn identity(&self) -> &dexrs_plugin::JdkIdentity {
                &self.1
            }
            fn call(&self, req: &JdkRequest) -> Result<JdkReply, dexrs_plugin::JdkFailure> {
                self.2.lock().unwrap().push(req.clone());
                Ok(self.0.clone())
            }
        }
        let identity = dexrs_plugin::JdkIdentity {
            vendor: "fake".into(),
            version: "0".into(),
        };
        let opts = |extra: &[&str]| {
            let mut settings = vec!["string-decrypt.min-sdk=21".to_owned()];
            settings.extend(extra.iter().map(|s| (*s).to_owned()));
            crate::plugins::resolve(&["string-decrypt".to_owned()], &settings).unwrap()
        };
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&lines);
        let log: HelperLog = Arc::new(move |l| sink.lock().unwrap().push(l.to_owned()));
        let on = opts(&[
            "string-decrypt.appended-key-cipher=true",
            "string-decrypt.cipher=RC2/ECB/PKCS5Padding",
        ]);
        let refusing = Answer(
            JdkReply::Refused {
                reason: "not in Android's Cipher table".into(),
            },
            identity.clone(),
            Mutex::default(),
        );
        assert!(!check_appended_key_cipher(&on, Some(&refusing), &log));
        assert_eq!(refusing.2.lock().unwrap().len(), 1);
        assert_eq!(&*refusing.2.lock().unwrap()[0].member.name, "getInstance");
        assert!(!check_appended_key_cipher(&on, None, &log));
        let got = lines.lock().unwrap().clone();
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(
            got[0]
                .contains("`RC2/ECB/PKCS5Padding` is unavailable (not in Android's Cipher table)")
        );
        assert!(got[1].contains("no JVM helper"));
        let answering = Answer(
            JdkReply::Value(WireValue::Null("Ljavax/crypto/Cipher;".into())),
            identity,
            Mutex::default(),
        );
        assert!(check_appended_key_cipher(&on, Some(&answering), &log));
        assert!(check_appended_key_cipher(&opts(&[]), Some(&refusing), &log));
        assert_eq!(refusing.2.lock().unwrap().len(), 1);
        assert_eq!(lines.lock().unwrap().len(), 2);
    }
}
