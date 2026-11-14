//! Shared helpers of the stage's integration tests: programs of the deobf fixtures with the
//! platform-matched class set, the plugin's hooks and options per manifest mode, exports with
//! and without the stage, and the recompilation the oracles run.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]
#![allow(
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test support: a skip is reported on stderr, and failures are the test's"
)]

pub mod exec_input;
pub mod oracle;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use dexrs_container::{Artifact, DexEntry};
use dexrs_decompile::{DecompileOptions, ExportReport, Hooks};
use dexrs_idioms::Plan;
use dexrs_model::{ClassSet, Program, Role};
use dexrs_plugin::{HookSet, PluginOptions};
use dexrs_testkit::{DeobfRowMode, DeobfSet, DeobfVariant, JsonValue};

/// The platform-matched class set, `None` (with the reason printed) when its inputs are
/// missing.
pub fn class_set() -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-deobf stage tests")?;
        let bytes = std::fs::read(path).expect("read the class set");
        Some(ClassSet::from_bytes(bytes).expect("parse the class set"))
    });
    SET.as_ref()
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A finished program of every entry, with `framework` joined and the reverse-reference
/// index built.
pub fn program<'a>(entries: &'a [DexEntry<'_>], framework: Option<&'a ClassSet>) -> Program<'a> {
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().unwrap();
    program.build_xrefs();
    program
}

/// The plugin options of manifest mode `mode`, with `string-decrypt.min-sdk=21` added when
/// the mode enables the plugin (`docs/DEOBF.md` §13.1); `None` when the mode leaves the
/// plugin off.
pub fn plugin_options(mode: &DeobfRowMode) -> Option<PluginOptions> {
    let settings = mode.plugin_options()?;
    let mut text: Vec<String> = settings.iter().map(|(k, v)| format!("{k}={v}")).collect();
    if !text
        .iter()
        .any(|t| t.starts_with("string-decrypt.min-sdk="))
    {
        text.push(format!(
            "string-decrypt.min-sdk={}",
            dexrs_testkit::DEOBF_MIN_SDK
        ));
    }
    let refs: Vec<&str> = text.iter().map(String::as_str).collect();
    Some(
        PluginOptions::resolve(&[&dexrs_deobf::PLUGIN], &[dexrs_deobf::ID], &refs)
            .expect("the manifest's options resolve"),
    )
}

/// The default options of the stage tests: the plugin enabled with `min-sdk` 21, plus
/// `extra` settings.
pub fn stage_options(extra: &[&str]) -> PluginOptions {
    let mut settings = vec!["string-decrypt.min-sdk=21"];
    settings.extend_from_slice(extra);
    PluginOptions::resolve(&[&dexrs_deobf::PLUGIN], &[dexrs_deobf::ID], &settings)
        .expect("the options resolve")
}

/// The mode `trust-statics=false` of the manifest: the strict rules of `docs/DEOBF.md` §4.2,
/// §4.3 and §4.4 (§4.1's fifth assumption off).
pub fn trust_off() -> DeobfRowMode {
    DeobfRowMode::Option {
        name: "trust-statics".into(),
        value: "false".into(),
    }
}

/// The plugin options of manifest mode `mode` like [`plugin_options`], or the reason they
/// do not resolve (an option a unit of the run has not built yet): `Ok(None)` when the mode
/// leaves the plugin off.
pub fn try_plugin_options(mode: &DeobfRowMode) -> Result<Option<PluginOptions>, String> {
    let Some(settings) = mode.plugin_options() else {
        return Ok(None);
    };
    let mut text: Vec<String> = settings.iter().map(|(k, v)| format!("{k}={v}")).collect();
    if !text
        .iter()
        .any(|t| t.starts_with("string-decrypt.min-sdk="))
    {
        text.push(format!(
            "string-decrypt.min-sdk={}",
            dexrs_testkit::DEOBF_MIN_SDK
        ));
    }
    let refs: Vec<&str> = text.iter().map(String::as_str).collect();
    PluginOptions::resolve(&[&dexrs_deobf::PLUGIN], &[dexrs_deobf::ID], &refs)
        .map(Some)
        .map_err(|e| format!("mode {mode}: {e}"))
}

/// The hooks of `opts` (no JVM helper, no pipelines).
pub fn hooks(opts: &PluginOptions) -> Hooks<'static> {
    HookSet::collect(&[&dexrs_deobf::PLUGIN], opts).expect("the plugin's hooks")
}

/// The decompile options of a run with plugin options `plugins`.
pub fn decompile_options(plugins: Option<&PluginOptions>) -> DecompileOptions {
    DecompileOptions {
        plugins: plugins.cloned().unwrap_or_default(),
        ..DecompileOptions::default()
    }
}

/// Runs `f` over the program and plan of `dex` (a path), planned with `plugins` (or without
/// the plugin).
pub fn with_plan<R>(
    dex: &Path,
    plugins: Option<&PluginOptions>,
    f: impl FnOnce(&Program<'_>, &Plan, &DecompileOptions, &Hooks<'_>) -> R,
) -> Option<R> {
    let set = class_set()?;
    let artifact = Artifact::open(dex).unwrap_or_else(|e| panic!("open {}: {e}", dex.display()));
    let entries = entries(&artifact);
    let program = program(&entries, Some(set));
    let opts = decompile_options(plugins);
    let hooks = plugins.map_or_else(Hooks::none, hooks);
    let plan = dexrs_decompile::plan(&program, &opts, &hooks);
    Some(f(&program, &plan, &opts, &hooks))
}

/// Exports `dex` into `out`, with the plugin under `plugins` or without it.
pub fn export(dex: &Path, plugins: Option<&PluginOptions>, out: &Path) -> Option<ExportReport> {
    with_plan(dex, plugins, |program, plan, opts, hooks| {
        let _ = std::fs::remove_dir_all(out);
        std::fs::create_dir_all(out).unwrap();
        let report = dexrs_decompile::export(program, plan, out, opts, hooks);
        assert!(
            report.errors.is_empty(),
            "{}: {:?}",
            dex.display(),
            report.errors
        );
        let defects = stage_defects(&report);
        assert!(defects.is_empty(), "{}: {defects:?}", dex.display());
        report
    })
}

/// The stage outcomes of an export that would mean a defect of the stage: a cleaned IR
/// that failed `verify_with`, or a rebuild that could not keep the IR consistent.
pub fn stage_defects(report: &ExportReport) -> Vec<String> {
    let Some(stage) = &report.stage else {
        return Vec::new();
    };
    let Some(JsonValue::Object(outcomes)) = stage.get("outcomes") else {
        return Vec::new();
    };
    outcomes
        .iter()
        .filter(|(k, _)| matches!(k.as_str(), "verify" | "rebuild"))
        .map(|(k, v)| format!("{k}: {}", v.to_json()))
        .collect()
}

/// Every `.java` file under `dir`, by path relative to it, with its text.
pub fn java_files(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut work = vec![dir.to_path_buf()];
    while let Some(d) = work.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                work.push(p);
            } else if p.extension().is_some_and(|x| x == "java") {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                out.insert(rel, std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    out
}

/// Every file under `dir`, by path relative to it, with its bytes; `report.json` without its
/// timings.
pub fn all_files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut work = vec![dir.to_path_buf()];
    while let Some(d) = work.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                work.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                let bytes = std::fs::read(&p).unwrap();
                let bytes = if rel == "report.json" {
                    strip_timings(&bytes)
                } else {
                    bytes
                };
                out.insert(rel, bytes);
            }
        }
    }
    out
}

/// `report.json` without its `timings` member.
pub fn strip_timings(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    let Ok(v) = JsonValue::parse(&text) else {
        return bytes.to_vec();
    };
    let JsonValue::Object(members) = v else {
        return bytes.to_vec();
    };
    JsonValue::Object(
        members
            .into_iter()
            .filter(|(k, _)| k != "timings")
            .collect(),
    )
    .to_pretty()
    .into_bytes()
}

/// The source file of class `class` (dotted, `ov.Use`) in an export: its top-level class's
/// file (nested classes live there).
pub fn class_file(dir: &Path, class: &str) -> PathBuf {
    let top = class.split('$').next().unwrap_or(class);
    dir.join(format!("{}.java", top.replace('.', "/")))
}

/// A scratch directory under `$TMPDIR`, or under cargo's temporary directory of the test
/// target when `TMPDIR` is not set (never the system's `/tmp`, a small tmpfs on the machines
/// these tests run on). [`Scratch`] removes it again.
pub fn scratch(name: &str) -> PathBuf {
    // One number per call, so that two tests of one binary that run at the same time never
    // share a directory (each removes its directory when it starts).
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::var_os("TMPDIR")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    let dir = tmp.join(format!("dexrs-deobf-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A [`scratch`] directory removed with its contents when dropped, unless the test is
/// failing (the thread panics, or [`keep`](Self::keep) was called: the outputs are kept for
/// diagnosis, and their path printed) or `DEXRS_KEEP_SCRATCH` is set, as for the test kit's
/// `ScratchDir`.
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

/// Every deobf set with every variant whose DEX file exists.
pub fn variants() -> Vec<(DeobfSet, DeobfVariant, PathBuf)> {
    let mut out = Vec::new();
    for set in dexrs_testkit::deobf_sets() {
        for v in DeobfVariant::ALL {
            let dex = set.dex(v);
            if dex.is_file() {
                out.push((set.clone(), v, dex));
            }
        }
    }
    out
}
