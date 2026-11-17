//! Shared support of the deobfuscation tests that need the JVM helper (`deobf_oracle.rs`,
//! `deobf_samples.rs`, `deobf_crackme.rs`): the helper lives in this crate, so these tests run
//! the `dexrs` binary as users do (`dexrs export --plugins string-decrypt ...`, the helper
//! found from `--jdk`), and read what the binary does not print (the fold records of
//! `docs/PLUGINS.md` §3.3, cleaned IRs, per-method refusals) from a plan made in process with
//! the same program, options and helper (the commands' own `with_program`, the plugins'
//! `resolve` and `hooks`, and the test kit's build of the helper behind this crate's client).
//!
//! `oracle` and `exec_input` are `dexrs-deobf`'s test support, included by path (one crate's
//! tests cannot depend on another's).

#![allow(
    dead_code,
    reason = "each test file uses a different part of the helpers"
)]
#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported, and failures are the test's"
)]

#[path = "../../../dexrs-deobf/tests/common/exec_input.rs"]
pub mod exec_input;
#[path = "../../../dexrs-deobf/tests/common/oracle.rs"]
pub mod oracle;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use dexrs::commands::FrameworkChoice;
use dexrs_decompile::{DecompileOptions, Hooks};
use dexrs_idioms::Plan;
use dexrs_model::Program;
use dexrs_plugin::{JdkOracle, PluginOptions};
use dexrs_testkit::{DeobfRowMode, JdkHelperBuild, JsonValue};

/// The `dexrs` binary of this build.
pub fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_dexrs")
}

/// A scratch directory under `$TMPDIR`, or under cargo's temporary directory of the test
/// target when `TMPDIR` is not set (never the system's `/tmp`, a small tmpfs on the machines
/// these tests run on), emptied first. [`Scratch`] removes it again.
pub fn scratch(name: &str) -> PathBuf {
    let tmp = std::env::var_os("TMPDIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    let dir = tmp.join(format!("dexrs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A [`scratch`] directory removed with its contents when dropped, unless the test is
/// failing (the thread panics, or [`keep`](Self::keep) was called: the outputs are kept for
/// diagnosis, and their path printed) or `DEXRS_KEEP_SCRATCH` is set, as for the test kit's
/// `ScratchDir`.
/// The exports of the real samples take hundreds of megabytes per run.
pub struct Scratch {
    path: PathBuf,
    keep: bool,
}

impl Scratch {
    /// A new, empty scratch directory named after `name` and the process.
    pub fn new(name: &str) -> Self {
        Self {
            path: scratch(name),
            keep: false,
        }
    }

    /// Keeps the directory when it is dropped (a failure found but not asserted yet).
    pub fn keep(&mut self) {
        self.keep = true;
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.keep || std::thread::panicking() || std::env::var_os("DEXRS_KEEP_SCRATCH").is_some()
        {
            eprintln!("scratch directory kept: {}", self.path.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

/// How long one run of the binary may take before the test fails instead of hanging: the
/// largest sample's export (`com.mistral.jon`, 21 to 90 s measured on the loaded machine of
/// plugin run P4) twenty times over, as the oracles bound `javacheck compile` and `probe` at
/// 900 s and `exec` at 3,600 s.
pub const EXPORT_TIMEOUT: Duration = Duration::from_secs(1_800);

/// What a run of [`run_bounded`] gave: its exit status and its standard output and error.
pub struct Ran {
    /// The exit status.
    pub status: ExitStatus,
    /// The standard output, lossily decoded.
    pub stdout: String,
    /// The standard error, lossily decoded.
    pub stderr: String,
}

/// Runs `cmd` with no input, its standard output and error written to `<logs>.stdout` and
/// `<logs>.stderr` (their directory created when missing; files rather than pipes: a child the command starts, such as the JVM
/// helper, may hold them open after it ends), and waits at most `timeout`. A run that takes
/// longer is killed and answered with an error that gives the command, the time it ran and
/// what it printed.
pub fn run_bounded(cmd: &mut Command, timeout: Duration, logs: &Path) -> Result<Ran, String> {
    let (out_path, err_path) = (
        PathBuf::from(format!("{}.stdout", logs.display())),
        PathBuf::from(format!("{}.stderr", logs.display())),
    );
    if let Some(parent) = logs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let file = |p: &Path| std::fs::File::create(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(file(&out_path)?)
        .stderr(file(&err_path)?)
        .spawn()
        .map_err(|e| format!("{cmd:?}: cannot run it: {e}"))?;
    let started = Instant::now();
    let read =
        |p: &Path| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Ran {
                    status,
                    stdout: read(&out_path),
                    stderr: read(&err_path),
                });
            }
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{cmd:?}: killed after {:.1} s (the bound is {} s)\n{}\n{}",
                    started.elapsed().as_secs_f64(),
                    timeout.as_secs(),
                    read(&out_path),
                    read(&err_path)
                ));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("{cmd:?}: cannot wait for it: {e}"));
            }
        }
    }
}

/// The `-P` settings of manifest mode `mode` with `string-decrypt.min-sdk` set to `min_sdk`
/// unless the mode sets it, or `None` when the mode leaves the plugin off.
pub fn mode_settings(mode: &DeobfRowMode, min_sdk: u32) -> Option<Vec<String>> {
    let mut text: Vec<String> = mode
        .plugin_options()?
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    if !text
        .iter()
        .any(|t| t.starts_with("string-decrypt.min-sdk="))
    {
        text.push(format!("string-decrypt.min-sdk={min_sdk}"));
    }
    Some(text)
}

/// What one run of the binary's `export` wrote.
pub struct CliExport {
    /// The output directory.
    pub dir: PathBuf,
    /// `report.json`.
    pub report: JsonValue,
    /// Wall-clock time of the run, in seconds.
    pub seconds: f64,
}

impl CliExport {
    /// The `jdk_helper` member of the report: the helper's identity, or why the run had none.
    pub fn helper(&self) -> String {
        self.report
            .get("jdk_helper")
            .map(JsonValue::to_json)
            .unwrap_or_default()
    }

    /// Whether the run had the JVM helper.
    pub fn has_helper(&self) -> bool {
        self.report
            .get("jdk_helper")
            .is_some_and(|h| h.get("vendor").is_some() || h.get("jdk").is_some())
    }

    /// Methods at tier 1 or 2.
    pub fn tier12(&self) -> u64 {
        oracle::num(&self.report, &["tiers", "expression"])
            + oracle::num(&self.report, &["tiers", "statement"])
    }

    /// The methods with code the report lists below tier 2 (`fallbacks`), with their tier and
    /// reasons.
    pub fn fallbacks(&self) -> BTreeMap<String, String> {
        self.report
            .get("fallbacks")
            .map(JsonValue::items)
            .unwrap_or_default()
            .iter()
            .map(|f| {
                let method = f
                    .get("method")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                let tier = oracle::num(f, &["tier"]);
                let reasons = f.get("reasons").map(JsonValue::to_json).unwrap_or_default();
                (method, format!("tier {tier} {reasons}"))
            })
            .collect()
    }
}

/// Runs `dexrs export <input> -o <out>` with `framework` (a class set file, or the embedded
/// set when `None`), `--plugins string-decrypt` and `-P` `settings` when `settings` is `Some`,
/// the JVM helper from `--jdk <java>` (or `--no-jdk-helper` when `java` is `None`), and the
/// helper's build cached under `cache`. Fails the test when the binary does not exit with 0
/// or runs longer than [`EXPORT_TIMEOUT`] (it is then killed); its outputs are kept beside
/// `out` (`<out>.stdout`, `<out>.stderr`). With `DEXRS_EXPORT_THREADS` set, the run gets
/// `--threads` with its value ([`export_threads`]).
pub fn cli_export(
    input: &Path,
    out: &Path,
    framework: Option<&Path>,
    settings: Option<&[String]>,
    java: Option<&Path>,
    cache: &Path,
) -> CliExport {
    cli_export_with(
        Path::new(bin()),
        input,
        out,
        framework,
        settings,
        java,
        cache,
        &[],
    )
}

/// The `--threads` of every export these tests run, from `DEXRS_EXPORT_THREADS` (a machine
/// short of memory runs them on fewer threads); `None` leaves the binary's default.
pub fn export_threads() -> Option<String> {
    std::env::var("DEXRS_EXPORT_THREADS")
        .ok()
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
}

/// [`cli_export`] with the binary `bin` (this build's, or another build's to compare with) and
/// further arguments `extra` (`--no-tidy`).
#[allow(clippy::too_many_arguments, reason = "the pieces of one command line")]
pub fn cli_export_with(
    bin: &Path,
    input: &Path,
    out: &Path,
    framework: Option<&Path>,
    settings: Option<&[String]>,
    java: Option<&Path>,
    cache: &Path,
    extra: &[&str],
) -> CliExport {
    let _ = std::fs::remove_dir_all(out);
    let mut cmd = Command::new(bin);
    cmd.arg("export").arg(input).arg("-o").arg(out);
    if let Some(t) = export_threads() {
        cmd.arg("--threads").arg(t);
    }
    cmd.args(extra);
    if let Some(f) = framework {
        cmd.arg("--framework").arg(f);
    }
    if let Some(settings) = settings {
        cmd.arg("--plugins").arg("string-decrypt");
        for s in settings {
            cmd.arg("-P").arg(s);
        }
        match java {
            Some(j) => cmd.arg("--jdk").arg(j),
            None => cmd.arg("--no-jdk-helper"),
        };
    }
    cmd.env("XDG_CACHE_HOME", cache);
    let started = Instant::now();
    let o = run_bounded(&mut cmd, EXPORT_TIMEOUT, out).unwrap_or_else(|e| panic!("{e}"));
    let seconds = started.elapsed().as_secs_f64();
    assert!(
        o.status.success(),
        "{cmd:?}: {}\n{}\n{}",
        o.status,
        o.stdout,
        o.stderr
    );
    let text = std::fs::read_to_string(out.join("report.json")).unwrap();
    CliExport {
        dir: out.to_path_buf(),
        report: JsonValue::parse(&text).unwrap(),
        seconds,
    }
}

/// The plugin options of `settings` with `string-decrypt` enabled, resolved as the binary
/// resolves its flags.
pub fn resolve(settings: &[String]) -> PluginOptions {
    dexrs::plugins::resolve(&["string-decrypt".to_owned()], settings)
        .unwrap_or_else(|e| panic!("{settings:?}: {e}"))
}

/// A running JVM helper of the test kit's build for the API range of `plugins`: the same
/// sources and JDK as the binary's `--jdk` run, behind this crate's client.
pub fn helper(tool: &JdkHelperBuild, plugins: &PluginOptions) -> dexrs::jdkhelper::JdkHelper {
    let api = dexrs::jdkhelper::api_range(plugins);
    tool.client(api.min, api.max)
        .unwrap_or_else(|e| panic!("the JVM helper did not start: {e}"))
}

/// Plans the artifact at `input` as `dexrs export` does, with `framework` (or the embedded
/// set), the plugin options `plugins` and the JVM helper `jdk`, and runs `f` on the program,
/// the plan, the options and the hooks.
pub fn with_plan<R>(
    input: &Path,
    framework: Option<&Path>,
    plugins: &PluginOptions,
    jdk: Option<&dyn JdkOracle>,
    f: impl FnOnce(&Program<'_>, &Plan, &DecompileOptions, &Hooks<'_>) -> R,
) -> R {
    let choice = framework.map_or(FrameworkChoice::Embedded, |p| {
        FrameworkChoice::File(p.to_path_buf())
    });
    let mut out = None;
    dexrs::commands::with_program(input, &choice, |program| {
        let mut hooks = dexrs::plugins::hooks(plugins).unwrap();
        hooks.jdk = jdk;
        let opts = DecompileOptions {
            plugins: plugins.clone(),
            ..DecompileOptions::default()
        };
        let plan = dexrs_decompile::plan(program, &opts, &hooks);
        out = Some(f(program, &plan, &opts, &hooks));
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{}: {e}", input.display()));
    out.unwrap()
}

/// The fold records of a plan, as `javacheck probe` input (records the probes must not run
/// left out and counted).
pub fn probe_records(
    program: &Program<'_>,
    plan: &Plan,
) -> (Vec<dexrs_testkit::DeobfProbeRecord>, usize) {
    let s = program.symbols();
    let mut records = Vec::new();
    let mut skipped = 0;
    for (m, record) in dexrs_decompile::stage_records(plan) {
        let json: Vec<JsonValue> = record
            .folds
            .iter()
            .map(dexrs_plugin::FoldRecord::to_json)
            .collect();
        let (probe, skip) = dexrs_testkit::deobf_probe_records(&s.method_descriptor(m), &json);
        records.extend(probe);
        skipped += skip.len();
    }
    (records, skipped)
}

/// The stage outcomes of a report that would mean a defect of the stage: a cleaned IR that
/// failed `verify_with`, or a rebuild that could not keep the IR consistent.
pub fn stage_defects(report: &JsonValue) -> Vec<String> {
    let Some(JsonValue::Object(outcomes)) = report.get("stage").and_then(|s| s.get("outcomes"))
    else {
        return Vec::new();
    };
    outcomes
        .iter()
        .filter(|(k, _)| matches!(k.as_str(), "verify" | "rebuild"))
        .map(|(k, v)| format!("{k}: {}", v.to_json()))
        .collect()
}

/// Every `.java` file under `dir`, by path relative to it, with its text.
pub fn java_texts(dir: &Path) -> BTreeMap<String, String> {
    oracle::java_units(dir)
        .into_iter()
        .map(|(rel, p)| (rel, std::fs::read_to_string(p).unwrap()))
        .collect()
}

/// The source file of class `class` (dotted, `ov.Use`) in an export: its top-level class's
/// file (nested classes live there).
pub fn class_file(dir: &Path, class: &str) -> PathBuf {
    let top = class.split('$').next().unwrap_or(class);
    dir.join(format!("{}.java", top.replace('.', "/")))
}

/// `text` without its comments (`//` to the end of the line, `/* .. */`) and without the
/// contents of its string and character literals, for counting operators in Java source.
pub fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for d in chars.by_ref() {
                    if last == '*' && d == '/' {
                        break;
                    }
                    if d == '\n' {
                        out.push('\n');
                    }
                    last = d;
                }
            }
            '"' | '\'' => {
                out.push(c);
                let mut escaped = false;
                for d in chars.by_ref() {
                    if escaped {
                        escaped = false;
                    } else if d == '\\' {
                        escaped = true;
                    } else if d == c {
                        out.push(c);
                        break;
                    } else if d == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Whether `c` can continue a Java numeric literal or an identifier.
pub fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$'
}

/// The integer literal at the start of `s` (decimal or `0x` hex, an optional `L` or `l`), its
/// value as Java reads it (an `int` literal above `i32::MAX` in hex is negative) and its
/// length in characters; `None` when `s` does not start with one, or it runs on into a word.
pub fn int_literal(s: &str) -> Option<(i64, usize)> {
    let (digits, radix, skip) = match s.get(..2) {
        Some("0x" | "0X") => (s.get(2..)?, 16, 2),
        _ => (s, 10, 0),
    };
    let n = digits
        .chars()
        .take_while(|c| c.is_digit(radix) || *c == '_')
        .count();
    let body: String = digits.chars().take(n).filter(|c| *c != '_').collect();
    if body.is_empty() {
        return None;
    }
    let raw = u64::from_str_radix(&body, radix).ok()?;
    let rest = digits.get(n..).unwrap_or("");
    let long = rest.starts_with(['L', 'l']);
    let len = skip + n + usize::from(long);
    if s.get(len..)
        .and_then(|r| r.chars().next())
        .is_some_and(word_char)
    {
        return None;
    }
    let value = if long {
        i64::from_ne_bytes(raw.to_ne_bytes())
    } else if radix == 16 {
        i64::from(i32::from_ne_bytes(u32::try_from(raw).ok()?.to_ne_bytes()))
    } else {
        i64::try_from(raw).ok()?
    };
    Some((value, len))
}

/// Remainders by the literal 1 or -1 in `code` (`x % 1`, `x % -1L`, `x %= 1`): rewrite 3.
pub fn remainders_by_one(code: &str) -> usize {
    let mut n = 0;
    for (i, _) in code.match_indices('%') {
        let rest = code.get(i + 1..).unwrap_or("");
        let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
        let rest = rest.strip_prefix('-').map_or(rest, str::trim_start);
        if int_literal(rest).is_some_and(|(v, _)| v == 1) {
            n += 1;
        }
    }
    n
}

/// Comparisons `(<x> & m) < 0` and `(<x> & m) >= 0` (the zero `0` or `0L`) with a literal mask
/// `m >= 0` in `code`, whose result is constant (rewrite 3: false and true). The `&` must be
/// the top-level operator of the parenthesised operand ([`mask_is_the_operand`]): in
/// `f(a, b & 1) < 0` or `(a | b & 1) < 0` the comparison is not constant. The reversed forms
/// (`0 > (x & m)`) are not counted: the printer writes the constant on the right.
pub fn constant_mask_comparisons(code: &str) -> usize {
    let mut n = 0;
    for (i, _) in code.match_indices("& ") {
        if code.get(..i).is_some_and(|b| b.ends_with('&')) || !mask_is_the_operand(code, i) {
            continue;
        }
        let rest = code.get(i + 2..).unwrap_or("");
        let Some((m, len)) = int_literal(rest) else {
            continue;
        };
        let after = rest.get(len..).unwrap_or("");
        let compared = [") < 0", ") >= 0"].iter().any(|op| {
            after.strip_prefix(op).is_some_and(|r| {
                let r = r.strip_prefix(['L', 'l']).unwrap_or(r);
                !r.starts_with(|c: char| word_char(c))
            })
        });
        if m >= 0 && compared {
            n += 1;
        }
    }
    n
}

/// Whether the `&` at byte `at` of `code` is the top-level operator of the parenthesised
/// expression it is in. Scanning back to the `(` that encloses it, no operator that binds
/// looser than `&` occurs at depth 0 (`|`, `^`, `&&`, `?`, `:`, `,`, or an assignment: an `=`
/// that is not part of `==`, `!=`, `<=` or `>=`), and that `(` opens no call: it does not follow an
/// identifier, apart from a keyword that takes an expression (`return`, `case`, ...).
pub fn mask_is_the_operand(code: &str, at: usize) -> bool {
    let Some(before) = code.get(..at) else {
        return false;
    };
    let chars: Vec<char> = before.chars().collect();
    let mut depth = 0usize;
    for (i, &c) in chars.iter().enumerate().rev() {
        match c {
            ')' | ']' => depth += 1,
            '[' | '{' | '}' | ';' | '|' | '^' | '?' | ':' | ',' if depth == 0 => return false,
            '(' if depth == 0 => {
                let head: String = chars.iter().take(i).collect();
                let head = head.trim_end();
                let start = head
                    .char_indices()
                    .rev()
                    .find(|(_, c)| !word_char(*c))
                    .map_or(0, |(p, c)| p + c.len_utf8());
                let word = head.get(start..).unwrap_or("");
                return word.is_empty()
                    || matches!(
                        word,
                        "return" | "case" | "yield" | "assert" | "throw" | "else" | "do"
                    );
            }
            '(' | '[' => depth = depth.saturating_sub(1),
            '&' if depth == 0
                && (i.checked_sub(1).and_then(|p| chars.get(p)) == Some(&'&')
                    || chars.get(i + 1) == Some(&'&')) =>
            {
                return false;
            }
            '=' if depth == 0 => {
                let prev = i
                    .checked_sub(1)
                    .and_then(|p| chars.get(p))
                    .copied()
                    .unwrap_or(' ');
                let next = chars.get(i + 1).copied().unwrap_or(' ');
                if !matches!(prev, '=' | '!' | '<' | '>') && next != '=' {
                    return false;
                }
            }
            _ => {}
        }
    }
    false
}

/// The `^` operators (`^` and `^=`) of the Java source under `dir` whose path relative to it
/// starts with `prefix`, comments and literals excluded ([`code_only`]).
pub fn xor_count(dir: &Path, prefix: &str) -> usize {
    oracle::java_units(dir)
        .into_iter()
        .filter(|(rel, _)| rel.starts_with(prefix))
        .map(|(_, p)| {
            code_only(&std::fs::read_to_string(p).unwrap())
                .matches('^')
                .count()
        })
        .sum()
}

/// The samples directory (`DEXRS_DEOBF_SAMPLES`, `docs/TESTING.md`), or `None` with the
/// reason printed when it is not set or does not exist.
pub fn samples(test: &str) -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("DEXRS_DEOBF_SAMPLES") else {
        eprintln!("skipping {test}: DEXRS_DEOBF_SAMPLES is not set");
        return None;
    };
    let dir = PathBuf::from(dir);
    if !dir.is_dir() {
        eprintln!("skipping {test}: {} is not a directory", dir.display());
        return None;
    }
    Some(dir)
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use super::{Scratch, code_only, run_bounded};

    #[test]
    fn a_run_past_its_bound_is_killed_and_reported() {
        let dir = Scratch::new("run-bounded");
        let started = Instant::now();
        let e = run_bounded(
            Command::new("sh").args(["-c", "echo begun; sleep 60"]),
            Duration::from_secs(1),
            &dir.join("slow"),
        )
        .err()
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(30), "{e}");
        assert!(e.contains("killed after") && e.contains("begun"), "{e}");
        // The logs' directory need not exist yet (cli_export's `<out>/cli`).
        let ran = run_bounded(
            Command::new("sh").args(["-c", "echo out; echo err >&2; exit 3"]),
            Duration::from_secs(60),
            &dir.join("new").join("quick"),
        )
        .unwrap();
        assert_eq!(ran.status.code(), Some(3));
        assert_eq!(
            (ran.stdout.as_str(), ran.stderr.as_str()),
            ("out\n", "err\n")
        );
    }

    #[test]
    fn a_scratch_directory_is_removed_unless_the_test_fails() {
        let kept = std::panic::catch_unwind(|| {
            let dir = Scratch::new("guard-failing");
            std::fs::write(dir.join("f"), "x").unwrap();
            std::panic::panic_any(dir.to_path_buf());
        })
        .err()
        .and_then(|p| p.downcast::<std::path::PathBuf>().ok())
        .unwrap();
        assert!(
            kept.join("f").is_file(),
            "a failing test keeps {}",
            kept.display()
        );
        std::fs::remove_dir_all(&*kept).unwrap();
        let dir = Scratch::new("guard-passing");
        std::fs::write(dir.join("f"), "x").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists());
    }

    #[test]
    fn code_only_drops_comments_and_literals() {
        let src = "int a = b ^ c; // x ^ y\n/* p ^ q */ s = \"^\" + '^' + \"\\\"^\";\nd ^= 1;";
        let code = code_only(src);
        assert_eq!(code.matches('^').count(), 2, "{code}");
        assert_eq!(code.lines().count(), 3);
    }
}
