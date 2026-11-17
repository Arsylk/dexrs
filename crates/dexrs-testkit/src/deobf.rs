//! The deobfuscation fixtures and their oracle drivers (`docs/DEOBF.md` §13, `docs/TESTING.md`
//! "Plugin phase oracles").
//!
//! - The fixture sets under `fixtures/src/deobf/<set>/` ([`deobf_sets`], [`DeobfSet`]): the
//!   jadx-string-decrypt plugin's samples, the `trust` set of plugin run P4 (§13.1, whose
//!   deliberate violation [`DeobfSet::trust_violations`] names), and the `forward` (§9) and
//!   `appkey` (§11.2) sets of plugin run P5; their `stubs/` (oracle-only `android.*` classes,
//!   never dexed) with the `stubs-low/` and `stubs-high/` sets of §13.4 layered over them
//!   ([`DeobfStubs`]), the classes the build marks synthetic
//!   ([`DeobfSet::synthetic_classes`]) and their three DEX variants ([`DeobfVariant`]),
//!   compiled for the oracles with [`DeobfSet::compile`].
//! - The manifest `fixtures/src/deobf/manifest.tsv` ([`deobf_manifest`], [`DeobfManifestRow`]):
//!   one row per assertion of the plugin's six fixture tests and of the trust set, with what
//!   the row needs (helper, stage, mode; stage 4b written as the plugin run, `P4` or `P5`, that
//!   builds it, [`DeobfManifestRow::waits_for`]) and how to check it on a printed class
//!   ([`DeobfManifestRow::holds`]); texts are literals or patterns of a small
//!   regular-expression subset ([`DeobfPattern`]).
//! - The probe driver ([`deobf_probe_records`], [`deobf_probe`]): fold records (the JSON of
//!   `dexrs_plugin::FoldRecord`, as `stage_records` gives them) become the input of `javacheck
//!   probe`, without the records the tests must not write, and its answer is parsed
//!   ([`DeobfProbeReport`]).
//! - The execution driver ([`deobf_exec`]): `javacheck exec` with `jvm_options` (the encoding and
//!   one of the two locales of `docs/DEOBF.md` §13.3, [`DeobfLocale`]) and the sets' stubs.
//!
//! The drivers take the stage's fold records as JSON so that this crate needs no dependency on
//! `dexrs-plugin`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::javacheck::{Javacheck, Jdk, fixture_set_flags, fixture_src_dir};
use crate::json::JsonValue;
use crate::{fixtures_dir, workspace_root};

/// The deobfuscation fixture sets of `docs/DEOBF.md` §13.1, in the order the contract names
/// them: the plugin's `overhaul-src`, `opaque-src`, `seed-pool-src`, `scratch-object-src`,
/// `stringfog-src` and `crypto-decryptor-src`, then `trust`, the set of plugin run P4 that
/// exercises §4.1's fifth assumption (`trust-statics`) from both sides, then the sets of plugin
/// run P5: `forward`, the forwarding wrappers of §9 with a negative per condition, and
/// `appkey`, the appended-key decryptors of §11.2.
pub const DEOBF_SETS: [&str; 9] = [
    "overhaul",
    "opaque",
    "seedpool",
    "scratch",
    "stringfog",
    "crypto",
    "trust",
    "forward",
    "appkey",
];

/// The `min-sdk` the deobfuscation tests run the stage with, and the `--min-api` the fixture
/// build dexes the sets at (the samples' READMEs, `docs/DEOBF.md` §13.1).
pub const DEOBF_MIN_SDK: u32 = 21;

/// The JVM options of every deobfuscation probe and execution: Android's fixed default charset
/// (`docs/DEOBF.md` §13.3).
pub const DEOBF_ENCODING_OPTIONS: [&str; 2] = ["-Dfile.encoding=UTF-8", "-Dsun.jnu.encoding=UTF-8"];

/// The columns of `manifest.tsv`, in order.
pub const DEOBF_MANIFEST_COLUMNS: [&str; 14] = [
    "id",
    "set",
    "class",
    "method",
    "kind",
    "text",
    "helper",
    "r8-folded",
    "facts",
    "stage",
    "mode",
    "source",
    "plugin",
    "reason",
];

// ---------------------------------------------------------------------------------------------
// Sets, variants, locales and stubs

/// One of the two environments every probe and execution runs under (`docs/DEOBF.md` §13.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeobfLocale {
    /// `-Duser.language=en -Duser.country=US`.
    EnUs,
    /// `-Duser.language=tr -Duser.country=TR`, whose case mapping of `i` differs.
    TrTr,
}

impl DeobfLocale {
    /// Both locales.
    pub const ALL: [Self; 2] = [Self::EnUs, Self::TrTr];

    /// `en_US` or `tr_TR`.
    pub fn name(self) -> &'static str {
        match self {
            Self::EnUs => "en_US",
            Self::TrTr => "tr_TR",
        }
    }

    /// The `jvm_options` of a probe or execution in this locale: the encoding options of
    /// [`DEOBF_ENCODING_OPTIONS`], then the language and the country.
    pub fn jvm_options(self) -> Vec<String> {
        let (language, country) = match self {
            Self::EnUs => ("en", "US"),
            Self::TrTr => ("tr", "TR"),
        };
        let mut out: Vec<String> = DEOBF_ENCODING_OPTIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        out.push(format!("-Duser.language={language}"));
        out.push(format!("-Duser.country={country}"));
        out
    }
}

/// The three DEX files of a set (`docs/DEOBF.md` §13.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeobfVariant {
    /// `d8 --debug`: `deobf-<set>.dex`.
    Debug,
    /// `d8 --release`: `deobf-<set>.release.dex`.
    Release,
    /// R8 with the keep-everything configuration: `deobf-<set>.r8.dex`.
    R8,
}

impl DeobfVariant {
    /// The three variants.
    pub const ALL: [Self; 3] = [Self::Debug, Self::Release, Self::R8];

    /// The suffix of the variant's file name before `.dex`: empty, `.release` or `.r8`.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Debug => "",
            Self::Release => ".release",
            Self::R8 => ".r8",
        }
    }

    /// The variant's name as an `exec` input names it: `d8-debug`, `d8-release` or `r8`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Debug => "d8-debug",
            Self::Release => "d8-release",
            Self::R8 => "r8",
        }
    }
}

/// A stub set of a fixture set (`docs/DEOBF.md` §13.1, §13.4). The two range sets hold only the
/// classes whose members are device ranges (§11.1) and are layered over `stubs/`: a loader
/// gets the range set first and `stubs/` after it ([`DeobfCompiled::stubs`]), so they override
/// exactly the range members' classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeobfStubs {
    /// `stubs/`: AOSP behaviour, the stubs of every probe and execution.
    Aosp,
    /// `stubs-low/`: the low end of every modelled device range (§13.4), over `stubs/`.
    Low,
    /// `stubs-high/`: the high end of every modelled device range (§13.4), over `stubs/`.
    High,
}

impl DeobfStubs {
    /// The three stub sets.
    pub const ALL: [Self; 3] = [Self::Aosp, Self::Low, Self::High];

    /// The directory of the stub set's sources in a fixture set.
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Aosp => "stubs",
            Self::Low => "stubs-low",
            Self::High => "stubs-high",
        }
    }
}

/// The methods of the fixture sets whose results depend on the `SystemClock` stub (set, class,
/// name, descriptor): `docs/DEOBF.md` §13.1 excludes their values from comparison. The tests
/// check the list against the DEX files: these are the only methods that call
/// `android.os.SystemClock.uptimeMillis()`, and no method calls them.
const CLOCK_SUBJECTS: [(&str, &str, &str, &str); 1] =
    [("opaque", "op.Guarded", "notOpaque", "()Ljava/lang/String;")];

/// The wrong folds the fixture sets make on purpose with `trust-statics` on (set, violation):
/// `docs/DEOBF.md` §13.1's `Tamper`, whose `installed()` replaces its decoy table through a
/// `Field.set` whose name it computes and then reads it, 5678 in the original program, while
/// the stage folds the read of the decoy to 1234. Execution equivalence with the option on
/// expects exactly this difference in each locale and variant, and judges any other
/// difference of the class like that of any other class.
const TRUST_VIOLATIONS: [(&str, DeobfViolation); 1] = [(
    "trust",
    DeobfViolation {
        class: "tp.Tamper",
        name: "installed",
        descriptor: "()I",
        original: "int:5678",
        recompiled: "int:1234",
    },
)];

/// One wrong fold a fixture set makes on purpose with `trust-statics` on (`docs/DEOBF.md`
/// §13.1): the method `javacheck exec` runs without arguments, and what it returns in the
/// original classes and in the recompiled export, as `exec` writes a returned value
/// (`int:5678`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeobfViolation {
    /// The method's class (binary name, `tp.Tamper`).
    pub class: &'static str,
    /// The method's name.
    pub name: &'static str,
    /// The method's descriptor.
    pub descriptor: &'static str,
    /// What the original classes return.
    pub original: &'static str,
    /// What the recompiled export returns, the wrong fold showing.
    pub recompiled: &'static str,
}

impl DeobfViolation {
    /// Whether `difference`, one entry of the `differences` of a `javacheck exec` set, is this
    /// violation: its subject is this method, called without arguments, nothing is missing,
    /// and the only differing component is the outcome, returned [`original`](Self::original)
    /// by the originals and [`recompiled`](Self::recompiled) by the export.
    pub fn matches(&self, difference: &JsonValue) -> bool {
        let text = |v: Option<&JsonValue>| v.and_then(JsonValue::as_string);
        let subject = difference.get("subject");
        let field = |k: &str| text(subject.and_then(|s| s.get(k)));
        if field("class").as_deref() != Some(self.class)
            || field("name").as_deref() != Some(self.name)
            || field("descriptor").as_deref() != Some(self.descriptor)
            || difference.get("missing").is_some()
            || !difference
                .get("arguments")
                .is_none_or(|a| a.items().is_empty())
        {
            return false;
        }
        let components = difference
            .get("components")
            .map(JsonValue::items)
            .unwrap_or_default();
        let [c] = components else {
            return false;
        };
        let returned = |k: &str| text(c.get(k).and_then(|v| v.get("returned")));
        text(c.get("component")).as_deref() == Some("outcome")
            && returned("original").as_deref() == Some(self.original)
            && returned("recompiled").as_deref() == Some(self.recompiled)
    }
}

impl fmt::Display for DeobfViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}{} returning {} in the originals and {} recompiled",
            self.class, self.name, self.descriptor, self.original, self.recompiled
        )
    }
}

/// The `docs/DEOBF.md` sections that plugin run P5 builds (`docs/ROADMAP.md`, "4b is built in
/// two plugin runs"): junk and parity statics, forwarders, out-param decoders, framework
/// queries in arguments (their non-reflective part), junk counters, singletons, the
/// assumption modes and their `stubs-low`/`stubs-high` oracle. A manifest row of stage `P5`
/// names at least one of them, one of stage `P4` none.
const P5_SECTIONS: [&str; 10] = [
    "§4.8", "§9", "§10.1", "§10.2", "§10.3", "§10.6", "§11", "§11.1", "§11.2", "§13.4",
];

/// A deobfuscation fixture set: `fixtures/src/deobf/<name>/`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeobfSet {
    name: String,
}

impl DeobfSet {
    /// The set called `name` (one of [`DEOBF_SETS`], or any directory under
    /// `fixtures/src/deobf`).
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
        }
    }

    /// The set's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The directory of the set's sources.
    pub fn src_dir(&self) -> PathBuf {
        fixture_src_dir("deobf", &self.name)
    }

    /// The set's DEX file of `variant` under `fixtures/dex`, which `scripts/build-fixtures.sh`
    /// builds.
    pub fn dex(&self, variant: DeobfVariant) -> PathBuf {
        fixtures_dir().join(format!("deobf-{}{}.dex", self.name, variant.suffix()))
    }

    /// The `.java` files of the set, in byte order of their paths: everything under the set's
    /// directory except its `harness/` and stub directories.
    pub fn sources(&self) -> Vec<PathBuf> {
        let root = self.src_dir();
        let skip: Vec<&str> = std::iter::once("harness")
            .chain(DeobfStubs::ALL.iter().map(|s| s.dir_name()))
            .collect();
        java_files(&root, &skip)
    }

    /// The set's subjects whose results depend on the clock stub, as `exec`'s
    /// `nondeterministic` entries (`{"class", "name", "descriptor"}`): run on every side but never
    /// compared, since two runs of the original cannot always tell such a value apart
    /// (`op.Guarded.notOpaque` folds the clock modulo 7).
    pub fn clock_subjects(&self) -> Vec<JsonValue> {
        CLOCK_SUBJECTS
            .iter()
            .filter(|(set, ..)| *set == self.name)
            .map(|(_, class, name, descriptor)| {
                JsonValue::object([
                    ("class", JsonValue::str(class)),
                    ("name", JsonValue::str(name)),
                    ("descriptor", JsonValue::str(descriptor)),
                ])
            })
            .collect()
    }

    /// The classes of the set that violate `trust-statics` on purpose (binary names; the trust
    /// set's `tp.Tamper`, `docs/DEOBF.md` §13.1), those of
    /// [`expected_violations`](Self::expected_violations).
    pub fn trust_violations(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> =
            self.expected_violations().iter().map(|v| v.class).collect();
        out.dedup();
        out
    }

    /// The wrong folds the set makes on purpose with `trust-statics` on (`docs/DEOBF.md`
    /// §13.1, the trust set's `tp.Tamper.installed()`): execution equivalence with the option
    /// on requires each of them in every locale and variant, and judges every other
    /// difference, in these classes too, as it judges any.
    pub fn expected_violations(&self) -> Vec<DeobfViolation> {
        TRUST_VIOLATIONS
            .iter()
            .filter(|(set, _)| *set == self.name)
            .map(|(_, v)| *v)
            .collect()
    }

    /// The `.java` files of the set's stub set `stubs`, empty when it has none.
    pub fn stub_sources(&self, stubs: DeobfStubs) -> Vec<PathBuf> {
        java_files(&self.src_dir().join(stubs.dir_name()), &[])
    }

    /// The classes the fixture build marks synthetic in the DEX files (binary names, the set's
    /// `synthetic` file, one per line, `#` comments and blank lines skipped): the obfuscators'
    /// synthetic wrapper classes of `docs/DEOBF.md` §9, which javac cannot write.
    /// [`compile`](Self::compile) leaves them as javac wrote them: the flag changes nothing the
    /// JVM runs, and `javacheck exec` keeps a non-synthetic class among its subjects.
    pub fn synthetic_classes(&self) -> Vec<String> {
        fixture_set_flags("deobf", &self.name, "synthetic")
    }

    /// The javac arguments of the fixture command, without `-cp`, `-d` and the sources: `-g
    /// -parameters --release 17 -encoding UTF-8 -Xlint:none` and the set's `javac.flags`.
    pub fn javac_args(&self) -> Vec<String> {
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
        args.extend(fixture_set_flags("deobf", &self.name, "javac.flags"));
        args
    }

    /// Compiles the set for the oracles into `out` (created): each stub set it has into
    /// `out/<stubs dir>` (the range sets of §13.4 with the AOSP stubs on their class path),
    /// then the original classes into `out/classes` with the AOSP stubs on the class path, as
    /// `scripts/build-fixtures.sh` compiles them. `Err` holds javac's output.
    pub fn compile(&self, jdk: &Jdk, out: &Path) -> Result<DeobfCompiled, String> {
        let mut stubs: [Option<PathBuf>; 3] = [None, None, None];
        for (i, which) in DeobfStubs::ALL.into_iter().enumerate() {
            let sources = self.stub_sources(which);
            if sources.is_empty() {
                continue;
            }
            let dir = out.join(which.dir_name());
            // DeobfStubs::ALL starts with Aosp, so its directory exists before the range sets.
            let cp: Vec<PathBuf> = if which == DeobfStubs::Aosp {
                Vec::new()
            } else {
                stubs.first().cloned().flatten().into_iter().collect()
            };
            javac(jdk, &self.javac_args(), &cp, &sources, &dir)
                .map_err(|e| format!("set {} {}: {e}", self.name, which.dir_name()))?;
            if let Some(slot) = stubs.get_mut(i) {
                *slot = Some(dir);
            }
        }
        let sources = self.sources();
        if sources.is_empty() {
            return Err(format!("no Java sources in deobf set {}", self.name));
        }
        let classes = out.join("classes");
        let cp: Vec<PathBuf> = stubs.first().cloned().flatten().into_iter().collect();
        javac(jdk, &self.javac_args(), &cp, &sources, &classes)
            .map_err(|e| format!("set {}: {e}", self.name))?;
        Ok(DeobfCompiled { classes, stubs })
    }
}

/// The deobfuscation fixture sets: the directories under `fixtures/src/deobf`, sorted.
pub fn deobf_sets() -> Vec<DeobfSet> {
    let dir = workspace_root().join("fixtures").join("src").join("deobf");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    names.iter().map(|n| DeobfSet::new(n)).collect()
}

/// A set compiled for the oracles by [`DeobfSet::compile`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfCompiled {
    /// The original classes.
    pub classes: PathBuf,
    stubs: [Option<PathBuf>; 3],
}

impl DeobfCompiled {
    /// The class directories of stub set `which` for `javacheck`'s `stubs`, in loader order:
    /// for [`DeobfStubs::Aosp`] the AOSP stubs; for a range set (§13.4) that range set, then
    /// the AOSP stubs, whose classes it overrides (a loader searches its directories in
    /// order), or the AOSP stubs alone when the set has no such range set. Empty when the set
    /// has no stubs.
    pub fn stubs(&self, which: DeobfStubs) -> Vec<PathBuf> {
        let at = |i: usize| self.stubs.get(i).cloned().flatten();
        let aosp = at(0);
        match which {
            DeobfStubs::Aosp => aosp.into_iter().collect(),
            DeobfStubs::Low => at(1).into_iter().chain(aosp).collect(),
            DeobfStubs::High => at(2).into_iter().chain(aosp).collect(),
        }
    }

    /// Whether the set has stub set `which` of its own (for a range set: its directory, not
    /// only the AOSP stubs [`stubs`](Self::stubs) falls back to).
    pub fn has_stubs(&self, which: DeobfStubs) -> bool {
        let i = match which {
            DeobfStubs::Aosp => 0,
            DeobfStubs::Low => 1,
            DeobfStubs::High => 2,
        };
        self.stubs.get(i).is_some_and(Option::is_some)
    }
}

/// Runs `javac <args> [-cp <cp>] -d <out> <sources>`; `Err` holds its output.
fn javac(
    jdk: &Jdk,
    args: &[String],
    cp: &[PathBuf],
    sources: &[PathBuf],
    out: &Path,
) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let mut cmd = Command::new(&jdk.javac);
    cmd.args(args);
    if !cp.is_empty() {
        let joined = std::env::join_paths(cp).map_err(|e| format!("class path: {e}"))?;
        cmd.arg("-cp").arg(joined);
    }
    let result = cmd
        .arg("-d")
        .arg(out)
        .args(sources)
        .output()
        .map_err(|e| format!("run {}: {e}", jdk.javac.display()))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "javac failed ({}): {}{}",
            result.status,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ))
    }
}

/// The `.java` files under `root`, skipping the top-level directories named in `skip`, in byte
/// order of their paths.
fn java_files(root: &Path, skip: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                let skipped =
                    dir == root && e.file_name().to_str().is_some_and(|n| skip.contains(&n));
                if !skipped {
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

// ---------------------------------------------------------------------------------------------
// The manifest

/// What a manifest row asserts about the printed method (`docs/TESTING.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeobfRowKind {
    /// `folds-to`: the text appears once the stage has run (a folded value, a direct call).
    FoldsTo,
    /// `keeps`: the text survives the stage.
    Keeps,
    /// `does-not-contain`: the text does not appear.
    DoesNotContain,
}

impl DeobfRowKind {
    /// The kind's name in the manifest.
    pub fn name(self) -> &'static str {
        match self {
            Self::FoldsTo => "folds-to",
            Self::Keeps => "keeps",
            Self::DoesNotContain => "does-not-contain",
        }
    }
}

/// A row's text: a literal, or a pattern written `re:<pattern>` in the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeobfRowText {
    /// A literal, found as a substring.
    Literal(String),
    /// A pattern of the [`DeobfPattern`] subset, searched for.
    Pattern(DeobfPattern),
}

impl DeobfRowText {
    /// Whether the text occurs in `text`.
    pub fn is_match(&self, text: &str) -> bool {
        match self {
            Self::Literal(s) => text.contains(s.as_str()),
            Self::Pattern(p) => p.is_match(text),
        }
    }
}

impl fmt::Display for DeobfRowText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Literal(s) => f.write_str(s),
            Self::Pattern(p) => write!(f, "re:{}", p.as_str()),
        }
    }
}

/// The options a row runs with (`docs/TESTING.md`'s `mode` column).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DeobfRowMode {
    /// `default`: the plugin enabled with its default options.
    Default,
    /// `device-ranges`: `string-decrypt.device-ranges=true` (`docs/DEOBF.md` §11.1).
    DeviceRanges,
    /// `appended-key-cipher`: `string-decrypt.appended-key-cipher=true` (§11.2).
    AppendedKeyCipher,
    /// `disabled`: the plugin not enabled (the plugin's `string-decrypt.enabled=false`).
    Disabled,
    /// `<option>=<value>`: the plugin enabled with one option of `docs/DEOBF.md` §12.1 set.
    Option {
        /// The option's name, without the `string-decrypt.` prefix.
        name: String,
        /// Its value.
        value: String,
    },
}

impl DeobfRowMode {
    /// The `string-decrypt.<option>` settings of the mode beyond the defaults, or `None` when
    /// the plugin is not enabled at all.
    pub fn plugin_options(&self) -> Option<Vec<(String, String)>> {
        let set = |n: &str, v: &str| Some(vec![(format!("string-decrypt.{n}"), v.to_string())]);
        match self {
            Self::Default => Some(Vec::new()),
            Self::DeviceRanges => set("device-ranges", "true"),
            Self::AppendedKeyCipher => set("appended-key-cipher", "true"),
            Self::Disabled => None,
            Self::Option { name, value } => set(name, value),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "default" => Self::Default,
            "device-ranges" => Self::DeviceRanges,
            "appended-key-cipher" => Self::AppendedKeyCipher,
            "disabled" => Self::Disabled,
            other => {
                let (name, value) = other.split_once('=')?;
                let ok = |t: &str| {
                    !t.is_empty()
                        && t.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                };
                if !ok(name) || !ok(value) {
                    return None;
                }
                Self::Option {
                    name: name.to_string(),
                    value: value.to_string(),
                }
            }
        })
    }
}

impl fmt::Display for DeobfRowMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::DeviceRanges => f.write_str("device-ranges"),
            Self::AppendedKeyCipher => f.write_str("appended-key-cipher"),
            Self::Disabled => f.write_str("disabled"),
            Self::Option { name, value } => write!(f, "{name}={value}"),
        }
    }
}

/// One row of `manifest.tsv`: one assertion of the plugin's fixture tests, as dexrs's printer
/// is checked against it (`docs/DEOBF.md` §13.2; `fixtures/src/deobf/README.md` describes the
/// columns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfManifestRow {
    /// A unique name, `<set>-<nn>`.
    pub id: String,
    /// The fixture set.
    pub set: String,
    /// The class, by binary name (`ov.Use`).
    pub class: String,
    /// The method whose printed text the row checks, `None` for the whole class (`*`).
    pub method: Option<String>,
    /// What the row asserts.
    pub kind: DeobfRowKind,
    /// The text.
    pub text: DeobfRowText,
    /// Whether the row needs the JVM helper (required only with a JDK).
    pub helper: bool,
    /// The invoke (smali form, `Lpkg/C;->m(I)I`) whose removal by R8 folded the row's site in
    /// the R8 variant, where the row then tests nothing; `None` when R8 left the site.
    pub r8_folded: Option<String>,
    /// The `docs/DEOBF.md` §3.6 rows the fold rests on (`P2`, ...).
    pub facts: Vec<String>,
    /// The first ROADMAP stage that must satisfy the row: `3`, `4a`, or `P4` or `P5`, the two
    /// plugin runs that build stage 4b (`docs/ROADMAP.md`, "4b is built in two plugin runs").
    pub stage: String,
    /// The `docs/DEOBF.md` sections the row uses (`§10.6`), empty for `-`.
    pub sections: Vec<String>,
    /// The options the row runs with.
    pub mode: DeobfRowMode,
    /// The plugin's assertion the row comes from, `<Test>.java:<line>`.
    pub source: String,
    /// The plugin's text, when the row differs from it.
    pub plugin: Option<String>,
    /// Why the row differs from the plugin, or a note.
    pub reason: Option<String>,
    /// The row's line in the manifest, 1-based.
    pub line: usize,
}

impl DeobfManifestRow {
    /// Whether the row's text occurs in its method (or class) of `class_source`, the printed
    /// class, ignoring comment lines ([`deobf_strip_comments`]). `Err` when the method is not
    /// in `class_source`.
    pub fn text_found(&self, class_source: &str) -> Result<bool, String> {
        let scope = match &self.method {
            None => class_source,
            Some(m) => deobf_method_source(class_source, m).ok_or_else(|| {
                format!("{}: no method {m} in the printed {}", self.id, self.class)
            })?,
        };
        Ok(self.text.is_match(&deobf_strip_comments(scope)))
    }

    /// Whether the row holds on `class_source`: its text is found for `folds-to` and `keeps`,
    /// and not found for `does-not-contain`.
    pub fn holds(&self, class_source: &str) -> Result<bool, String> {
        let found = self.text_found(class_source)?;
        Ok(match self.kind {
            DeobfRowKind::FoldsTo | DeobfRowKind::Keeps => found,
            DeobfRowKind::DoesNotContain => !found,
        })
    }

    /// Whether the row is required of a run of `stage` (`3`, `4a`, `P4`, `P5`; `4b` is the
    /// whole of stage 4b, `P5`) in `mode`, with or without a JDK: its stage is `stage` or an
    /// earlier one (`3` < `4a` < `P4` < `P5`), its mode is `mode`, and it needs no helper unless
    /// a JDK is present (`docs/ROADMAP.md`, the plugin stages' acceptance).
    pub fn required(&self, stage: &str, mode: &DeobfRowMode, jdk: bool) -> bool {
        let order = |s: &str| match s {
            "3" => 0,
            "4a" => 1,
            "P4" => 2,
            "P5" | "4b" => 3,
            _ => 4,
        };
        order(&self.stage) <= order(stage) && &self.mode == mode && (jdk || !self.helper)
    }

    /// The sections the row names that plugin run P5 builds (`§4.8`, `§9`, `§10.1`, `§10.2`,
    /// `§10.3`, `§10.6`, `§11` and its subsections, `§13.4`): what a row of stage `P5` waits
    /// for. Empty for a row of stage `P4` or earlier whose features are all built.
    pub fn waits_for(&self) -> Vec<&str> {
        self.sections
            .iter()
            .map(String::as_str)
            .filter(|s| P5_SECTIONS.contains(s))
            .collect()
    }
}

/// `fixtures/src/deobf/manifest.tsv`.
pub fn deobf_manifest_path() -> PathBuf {
    workspace_root()
        .join("fixtures")
        .join("src")
        .join("deobf")
        .join("manifest.tsv")
}

/// The rows of `fixtures/src/deobf/manifest.tsv` ([`parse_deobf_manifest`]).
pub fn deobf_manifest() -> Result<Vec<DeobfManifestRow>, String> {
    let path = deobf_manifest_path();
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_deobf_manifest(&text)
}

/// Parses a manifest: `#` lines are comments, the first other line is the header
/// ([`DEOBF_MANIFEST_COLUMNS`]), each later line a tab-separated row; `-` is an empty cell.
/// `Err` names the line of the first malformed row.
pub fn parse_deobf_manifest(text: &str) -> Result<Vec<DeobfManifestRow>, String> {
    let mut header = false;
    let mut rows = Vec::new();
    let mut ids = BTreeSet::new();
    for (n, line) in text.lines().enumerate() {
        let line_no = n + 1;
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let cells: Vec<&str> = line.split('\t').collect();
        if !header {
            if cells != DEOBF_MANIFEST_COLUMNS {
                return Err(format!(
                    "line {line_no}: the header is not {}",
                    DEOBF_MANIFEST_COLUMNS.join(" ")
                ));
            }
            header = true;
            continue;
        }
        let row = parse_row(&cells, line_no).map_err(|e| format!("line {line_no}: {e}"))?;
        if !ids.insert(row.id.clone()) {
            return Err(format!("line {line_no}: the id {} is used twice", row.id));
        }
        rows.push(row);
    }
    if !header {
        return Err("no header line".to_string());
    }
    Ok(rows)
}

fn parse_row(cells: &[&str], line: usize) -> Result<DeobfManifestRow, String> {
    let [
        id,
        set,
        class,
        method,
        kind,
        text,
        helper,
        r8,
        facts,
        stage,
        mode,
        source,
        plugin,
        reason,
    ] = cells
    else {
        return Err(format!(
            "{} cells, not {}",
            cells.len(),
            DEOBF_MANIFEST_COLUMNS.len()
        ));
    };
    let opt = |s: &str| (s != "-").then(|| s.to_string());
    let plain = |s: &str, what: &str| -> Result<String, String> {
        if s.is_empty() || s == "-" || s.trim() != s {
            Err(format!("an empty or padded {what}"))
        } else {
            Ok(s.to_string())
        }
    };
    let kind = match *kind {
        "folds-to" => DeobfRowKind::FoldsTo,
        "keeps" => DeobfRowKind::Keeps,
        "does-not-contain" => DeobfRowKind::DoesNotContain,
        other => return Err(format!("unknown kind {other}")),
    };
    if text.is_empty() {
        return Err("an empty text".to_string());
    }
    let text = match text.strip_prefix("re:") {
        Some(p) => DeobfRowText::Pattern(DeobfPattern::new(p).map_err(|e| format!("text: {e}"))?),
        None => DeobfRowText::Literal((*text).to_string()),
    };
    let helper = match *helper {
        "yes" => true,
        "no" => false,
        other => return Err(format!("helper is {other}, not yes or no")),
    };
    let r8_folded = match *r8 {
        "no" => None,
        other => {
            let member = other
                .strip_prefix("yes:")
                .ok_or_else(|| format!("r8-folded is {other}, not no or yes:<member>"))?;
            if !is_smali_method_ref(member) {
                return Err(format!("r8-folded names {member}, not a method reference"));
            }
            Some(member.to_string())
        }
    };
    let facts = if *facts == "-" {
        Vec::new()
    } else {
        let list: Vec<String> = facts.split(',').map(str::to_string).collect();
        for f in &list {
            let ok = f
                .strip_prefix('P')
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| (1..=18).contains(&n));
            if !ok {
                return Err(format!("facts names {f}, not a row P1 to P18 of §3.6"));
            }
        }
        list
    };
    let mut words = stage.split(' ');
    let stage_name = words.next().unwrap_or_default();
    if !matches!(stage_name, "3" | "4a" | "P4" | "P5") {
        return Err(format!(
            "stage {stage_name} is not 3, 4a, P4 or P5 (stage 4b is written as the plugin run, P4 or P5, that builds the row's features)"
        ));
    }
    let sections: Vec<String> = words.map(str::to_string).collect();
    if sections.is_empty() {
        return Err("the stage names no section (write - for none)".to_string());
    }
    let sections = if sections == ["-"] {
        Vec::new()
    } else {
        for s in &sections {
            let ok = s.strip_prefix('§').is_some_and(|n| {
                !n.is_empty()
                    && n.split('.')
                        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            });
            if !ok {
                return Err(format!("stage section {s} is not §<n>[.<n>]"));
            }
        }
        sections
    };
    let mode = DeobfRowMode::parse(mode).ok_or_else(|| format!("unknown mode {mode}"))?;
    let method = match *method {
        "*" => None,
        m => Some(plain(m, "method")?),
    };
    Ok(DeobfManifestRow {
        id: plain(id, "id")?,
        set: plain(set, "set")?,
        class: plain(class, "class")?,
        method,
        kind,
        text,
        helper,
        r8_folded,
        facts,
        stage: stage_name.to_string(),
        sections,
        mode,
        source: plain(source, "source")?,
        plugin: opt(plugin),
        reason: opt(reason),
        line,
    })
}

/// Whether `s` is a method reference as smali writes one: `Lpkg/C;->name(params)ret`.
fn is_smali_method_ref(s: &str) -> bool {
    let Some((class, rest)) = s.split_once("->") else {
        return false;
    };
    let Some((name, desc)) = rest.split_once('(') else {
        return false;
    };
    (class.starts_with('L') || class.starts_with('[')) && !name.is_empty() && desc.contains(')')
}

/// The printed text of method `name` in `class_source`, as the plugin's tests cut it
/// (`OverhaulFixtureTest.method`): from the first line at the class's member indentation (four
/// spaces) that holds ` <name>(` and opens a body, to the next line that is exactly `    }`.
/// `None` when there is no such line.
pub fn deobf_method_source<'a>(class_source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(" {name}(");
    let mut offset = 0;
    let mut start = None;
    for line in class_source.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        if start.is_none() {
            let member = body.starts_with("    ") && !body.starts_with("     ");
            if member && body.contains(&needle) && body.trim_end().ends_with('{') {
                start = Some(offset);
            }
        } else if body == "    }" {
            let from = start.unwrap_or(offset);
            return class_source.get(from..offset + body.len());
        }
        offset += line.len();
    }
    start.and_then(|from| class_source.get(from..))
}

/// `text` without its comment lines, those whose first non-blank characters are `//`, `/*` or
/// `*`: the deobfuscation stage's method comment (`docs/DEOBF.md` §12.2) and the printer's
/// notes never count for a row.
pub fn deobf_strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if !(t.starts_with("//") || t.starts_with("/*") || t.starts_with('*')) {
            out.push_str(line);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Patterns

/// A regular expression of the subset the manifest uses, matched without backtracking (a Pike
/// VM over the characters of the text), so a search is linear in the text.
///
/// The subset: literal characters; `.` (any character but a newline); the escapes `\w \W \d
/// \D \s \S` (ASCII classes, as Java's defaults), `\b \B`, `\n \t \r` and a backslash before
/// any other ASCII punctuation for that character; bracket classes with ranges, those escapes
/// and `^` negation; groups `( )` and `(?: )`; alternation `|`; the quantifiers `* + ?
/// {m} {m,} {m,n}`, each optionally lazy (`?`), which a match/no-match search does not
/// distinguish; and the anchors `^` and `$`, which match at line boundaries. A search finds the
/// pattern anywhere in the text. Compiling is bounded too: a pattern whose unrolled program is
/// too large, or takes too many steps to unroll, is refused.
#[derive(Clone, PartialEq, Eq)]
pub struct DeobfPattern {
    source: String,
    prog: Vec<Inst>,
    classes: Vec<ClassSet>,
}

impl fmt::Debug for DeobfPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeobfPattern({:?})", self.source)
    }
}

/// The most instructions a compiled pattern may have (bounded repetitions are unrolled).
const MAX_PROGRAM: usize = 20_000;
/// The most steps (unrolled nodes and pieces visited) compiling a pattern may take: a bound on
/// the compile time that also holds for repetitions of a group that emits no instruction, such
/// as `(?:(?:){1000}){1000}`, which [`MAX_PROGRAM`] alone does not see.
const MAX_COMPILE_STEPS: usize = 4 * MAX_PROGRAM;
/// The deepest nesting of groups a pattern may have.
const MAX_NESTING: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Char(char),
    Any,
    Class(ClassSet),
    Assert(Assertion),
    Group(Vec<Vec<Piece>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    node: Node,
    min: u32,
    max: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assertion {
    LineStart,
    LineEnd,
    WordBoundary,
    NotWordBoundary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ClassSet {
    negated: bool,
    items: Vec<ClassItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClassItem {
    Range(char, char),
    Word(bool),
    Digit(bool),
    Space(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inst {
    Char(char),
    Any,
    Class(usize),
    Assert(Assertion),
    Split(usize, usize),
    Jmp(usize),
    Match,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

impl ClassItem {
    fn holds(self, c: char) -> bool {
        match self {
            Self::Range(lo, hi) => lo <= c && c <= hi,
            Self::Word(neg) => is_word(c) != neg,
            Self::Digit(neg) => c.is_ascii_digit() != neg,
            Self::Space(neg) => is_space(c) != neg,
        }
    }
}

impl ClassSet {
    fn holds(&self, c: char) -> bool {
        self.items.iter().any(|i| i.holds(c)) != self.negated
    }
}

struct Parser<'s> {
    chars: Vec<char>,
    pos: usize,
    src: &'s str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn err(&self, what: &str) -> String {
        format!("{what} at {} of {:?}", self.pos, self.src)
    }

    fn alternatives(&mut self, depth: usize) -> Result<Vec<Vec<Piece>>, String> {
        if depth > MAX_NESTING {
            return Err(self.err("groups nest too deep"));
        }
        let mut alts = vec![self.sequence(depth)?];
        while self.peek() == Some('|') {
            self.pos += 1;
            alts.push(self.sequence(depth)?);
        }
        Ok(alts)
    }

    fn sequence(&mut self, depth: usize) -> Result<Vec<Piece>, String> {
        let mut seq = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            let node = self.atom(depth)?;
            let (min, max) = self.quantifier()?;
            if matches!(node, Node::Assert(_)) && (min, max) != (1, Some(1)) {
                return Err(self.err("a quantified anchor"));
            }
            seq.push(Piece { node, min, max });
        }
        Ok(seq)
    }

    fn quantifier(&mut self) -> Result<(u32, Option<u32>), String> {
        let q = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => {
                self.pos += 1;
                let min = self.number()?;
                let max = match self.bump() {
                    Some('}') => Some(min),
                    Some(',') if self.peek() == Some('}') => {
                        self.pos += 1;
                        None
                    }
                    Some(',') => {
                        let m = self.number()?;
                        if self.bump() != Some('}') {
                            return Err(self.err("an unclosed {m,n}"));
                        }
                        Some(m)
                    }
                    _ => return Err(self.err("a malformed {m,n}")),
                };
                if max.is_some_and(|m| m < min) {
                    return Err(self.err("{m,n} with n below m"));
                }
                if self.peek() == Some('?') {
                    self.pos += 1;
                }
                if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
                    return Err(self.err("a second quantifier"));
                }
                return Ok((min, max));
            }
            _ => return Ok((1, Some(1))),
        };
        self.pos += 1;
        if self.peek() == Some('?') {
            self.pos += 1;
        }
        if matches!(self.peek(), Some('*' | '+' | '?' | '{')) {
            return Err(self.err("a second quantifier"));
        }
        Ok(q)
    }

    fn number(&mut self) -> Result<u32, String> {
        let start = self.pos;
        let mut n: u32 = 0;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            n = n
                .checked_mul(10)
                .and_then(|n| n.checked_add(d))
                .filter(|n| *n <= 1000)
                .ok_or_else(|| self.err("a repetition count above 1000"))?;
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.err("a repetition without a count"));
        }
        Ok(n)
    }

    fn atom(&mut self, depth: usize) -> Result<Node, String> {
        let Some(c) = self.bump() else {
            return Err(self.err("a missing atom"));
        };
        Ok(match c {
            '(' => {
                if self.peek() == Some('?') {
                    self.pos += 1;
                    if self.bump() != Some(':') {
                        return Err(self.err("a group other than (?:"));
                    }
                }
                let alts = self.alternatives(depth + 1)?;
                if self.bump() != Some(')') {
                    return Err(self.err("an unclosed group"));
                }
                Node::Group(alts)
            }
            '[' => Node::Class(self.class()?),
            '.' => Node::Any,
            '^' => Node::Assert(Assertion::LineStart),
            '$' => Node::Assert(Assertion::LineEnd),
            '\\' => self.escape()?,
            '*' | '+' | '?' | '{' => return Err(self.err("a quantifier without an atom")),
            ')' => return Err(self.err("an unopened group")),
            c => Node::Char(c),
        })
    }

    fn escape(&mut self) -> Result<Node, String> {
        let Some(c) = self.bump() else {
            return Err(self.err("a trailing backslash"));
        };
        let class = |item| {
            Node::Class(ClassSet {
                negated: false,
                items: vec![item],
            })
        };
        Ok(match c {
            'w' => class(ClassItem::Word(false)),
            'W' => class(ClassItem::Word(true)),
            'd' => class(ClassItem::Digit(false)),
            'D' => class(ClassItem::Digit(true)),
            's' => class(ClassItem::Space(false)),
            'S' => class(ClassItem::Space(true)),
            'b' => Node::Assert(Assertion::WordBoundary),
            'B' => Node::Assert(Assertion::NotWordBoundary),
            'n' => Node::Char('\n'),
            't' => Node::Char('\t'),
            'r' => Node::Char('\r'),
            c if c.is_ascii_punctuation() => Node::Char(c),
            c => return Err(self.err(&format!("the unsupported escape \\{c}"))),
        })
    }

    fn class_char(&mut self) -> Result<ClassItem, String> {
        match self.bump() {
            None => Err(self.err("an unclosed class")),
            Some('\\') => match self.bump() {
                Some('w') => Ok(ClassItem::Word(false)),
                Some('W') => Ok(ClassItem::Word(true)),
                Some('d') => Ok(ClassItem::Digit(false)),
                Some('D') => Ok(ClassItem::Digit(true)),
                Some('s') => Ok(ClassItem::Space(false)),
                Some('S') => Ok(ClassItem::Space(true)),
                Some('n') => Ok(ClassItem::Range('\n', '\n')),
                Some('t') => Ok(ClassItem::Range('\t', '\t')),
                Some('r') => Ok(ClassItem::Range('\r', '\r')),
                Some(c) if c.is_ascii_punctuation() => Ok(ClassItem::Range(c, c)),
                _ => Err(self.err("an unsupported escape in a class")),
            },
            Some('[') => Err(self.err("a nested class")),
            Some(c) => Ok(ClassItem::Range(c, c)),
        }
    }

    fn class(&mut self) -> Result<ClassSet, String> {
        let negated = self.peek() == Some('^');
        if negated {
            self.pos += 1;
        }
        let mut items = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.err("an unclosed class")),
                Some(']') => {
                    self.pos += 1;
                    break;
                }
                Some('&') if self.chars.get(self.pos + 1) == Some(&'&') => {
                    return Err(self.err("a class intersection"));
                }
                _ => {}
            }
            let item = self.class_char()?;
            let next_is_range =
                self.peek() == Some('-') && self.chars.get(self.pos + 1).is_some_and(|c| *c != ']');
            if let (ClassItem::Range(lo, _), true) = (item, next_is_range) {
                self.pos += 1;
                let ClassItem::Range(hi, _) = self.class_char()? else {
                    return Err(self.err("a range ending in a class escape"));
                };
                if hi < lo {
                    return Err(self.err("a reversed range"));
                }
                items.push(ClassItem::Range(lo, hi));
            } else {
                items.push(item);
            }
        }
        if items.is_empty() {
            return Err(self.err("an empty class"));
        }
        Ok(ClassSet { negated, items })
    }
}

struct Compiler {
    prog: Vec<Inst>,
    classes: Vec<ClassSet>,
    steps: usize,
}

impl Compiler {
    /// Counts one step of the compilation against [`MAX_COMPILE_STEPS`].
    fn step(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_COMPILE_STEPS {
            return Err("the pattern compiles to too many instructions".to_string());
        }
        Ok(())
    }

    fn emit(&mut self, inst: Inst) -> Result<usize, String> {
        if self.prog.len() >= MAX_PROGRAM {
            return Err("the pattern compiles to too many instructions".to_string());
        }
        self.prog.push(inst);
        Ok(self.prog.len() - 1)
    }

    fn patch(&mut self, at: usize, inst: Inst) {
        if let Some(slot) = self.prog.get_mut(at) {
            *slot = inst;
        }
    }

    fn alternatives(&mut self, alts: &[Vec<Piece>]) -> Result<(), String> {
        let Some((last, rest)) = alts.split_last() else {
            return Ok(());
        };
        let mut jumps = Vec::new();
        for alt in rest {
            let split = self.emit(Inst::Split(0, 0))?;
            let first = self.prog.len();
            self.sequence(alt)?;
            jumps.push(self.emit(Inst::Jmp(0))?);
            let next = self.prog.len();
            self.patch(split, Inst::Split(first, next));
        }
        self.sequence(last)?;
        let end = self.prog.len();
        for j in jumps {
            self.patch(j, Inst::Jmp(end));
        }
        Ok(())
    }

    fn sequence(&mut self, seq: &[Piece]) -> Result<(), String> {
        for piece in seq {
            self.step()?;
            for _ in 0..piece.min {
                self.node(&piece.node)?;
            }
            match piece.max {
                None => {
                    let split = self.emit(Inst::Split(0, 0))?;
                    let body = self.prog.len();
                    self.node(&piece.node)?;
                    self.emit(Inst::Jmp(split))?;
                    let after = self.prog.len();
                    self.patch(split, Inst::Split(body, after));
                }
                Some(max) => {
                    let mut splits = Vec::new();
                    for _ in piece.min..max {
                        splits.push(self.emit(Inst::Split(0, 0))?);
                        self.node(&piece.node)?;
                    }
                    let after = self.prog.len();
                    for s in splits {
                        self.patch(s, Inst::Split(s + 1, after));
                    }
                }
            }
        }
        Ok(())
    }

    fn node(&mut self, node: &Node) -> Result<(), String> {
        self.step()?;
        match node {
            Node::Char(c) => {
                self.emit(Inst::Char(*c))?;
            }
            Node::Any => {
                self.emit(Inst::Any)?;
            }
            Node::Class(set) => {
                let i = self
                    .classes
                    .iter()
                    .position(|s| s == set)
                    .unwrap_or_else(|| {
                        self.classes.push(set.clone());
                        self.classes.len() - 1
                    });
                self.emit(Inst::Class(i))?;
            }
            Node::Assert(a) => {
                self.emit(Inst::Assert(*a))?;
            }
            Node::Group(alts) => self.alternatives(alts)?,
        }
        Ok(())
    }
}

impl DeobfPattern {
    /// Compiles `pattern`; `Err` says what is outside the subset or malformed.
    pub fn new(pattern: &str) -> Result<Self, String> {
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            pos: 0,
            src: pattern,
        };
        let alts = parser.alternatives(0)?;
        if parser.pos != parser.chars.len() {
            return Err(parser.err("an unopened group"));
        }
        let mut c = Compiler {
            prog: Vec::new(),
            classes: Vec::new(),
            steps: 0,
        };
        c.alternatives(&alts)?;
        c.emit(Inst::Match)?;
        Ok(Self {
            source: pattern.to_string(),
            prog: c.prog,
            classes: c.classes,
        })
    }

    /// The pattern as written.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    /// Whether the pattern matches somewhere in `text`.
    pub fn is_match(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        let n = self.prog.len();
        let mut mark = vec![usize::MAX; n];
        let mut current: Vec<usize> = Vec::new();
        let mut next: Vec<usize> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        for pos in 0..=chars.len() {
            // A new thread at the start, for a search anywhere.
            if self.add(&mut current, &mut stack, &mut mark, 0, pos, &chars) {
                return true;
            }
            let Some(&c) = chars.get(pos) else {
                break;
            };
            next.clear();
            for &pc in &current {
                let step = match self.prog.get(pc) {
                    Some(Inst::Char(want)) => *want == c,
                    Some(Inst::Any) => c != '\n',
                    Some(Inst::Class(i)) => self.classes.get(*i).is_some_and(|s| s.holds(c)),
                    _ => false,
                };
                if step && self.add(&mut next, &mut stack, &mut mark, pc + 1, pos + 1, &chars) {
                    return true;
                }
            }
            std::mem::swap(&mut current, &mut next);
        }
        false
    }

    /// Adds the thread at `pc` and everything its epsilon moves reach at `pos` to `list`;
    /// `true` when that reaches the match.
    fn add(
        &self,
        list: &mut Vec<usize>,
        stack: &mut Vec<usize>,
        mark: &mut [usize],
        pc: usize,
        pos: usize,
        chars: &[char],
    ) -> bool {
        stack.clear();
        stack.push(pc);
        while let Some(pc) = stack.pop() {
            match mark.get_mut(pc) {
                Some(m) if *m == pos => continue,
                Some(m) => *m = pos,
                None => continue,
            }
            match self.prog.get(pc) {
                Some(Inst::Match) => return true,
                Some(Inst::Jmp(t)) => stack.push(*t),
                Some(Inst::Split(a, b)) => {
                    stack.push(*b);
                    stack.push(*a);
                }
                Some(Inst::Assert(a)) => {
                    if assertion_holds(*a, pos, chars) {
                        stack.push(pc + 1);
                    }
                }
                Some(_) => list.push(pc),
                None => {}
            }
        }
        false
    }
}

fn assertion_holds(a: Assertion, pos: usize, chars: &[char]) -> bool {
    let before = pos.checked_sub(1).and_then(|p| chars.get(p)).copied();
    let at = chars.get(pos).copied();
    match a {
        Assertion::LineStart => before.is_none_or(|c| c == '\n'),
        Assertion::LineEnd => at.is_none_or(|c| c == '\n'),
        Assertion::WordBoundary | Assertion::NotWordBoundary => {
            let boundary = before.is_some_and(is_word) != at.is_some_and(is_word);
            boundary == (a == Assertion::WordBoundary)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The probe driver

/// One fold record as `javacheck probe` reads it (`tools/javacheck/README.md`, "probe").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfProbeRecord {
    /// A name the answer repeats, `<method>@<at>` with `#<n>` for a second record at one site.
    pub id: String,
    /// The fold root (`docs/DEOBF.md` §12.2) as JSON.
    pub root: JsonValue,
    /// The folded value in the value form of `docs/PLUGINS.md` §4.4.
    pub value: JsonValue,
    /// The assumption the fold rests on (`docs/DEOBF.md` §11), which §13.4 checks against the
    /// low and high stub sets instead of the AOSP ones.
    pub assumption: Option<String>,
}

/// A fold record the probe driver does not write, with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfSkipped {
    /// The record's name, as [`DeobfProbeRecord::id`] would have it.
    pub id: String,
    /// Why it is not probed.
    pub reason: &'static str,
}

/// Why a record with this `root` and `value` is not written for `javacheck probe`, or `None`
/// when it is: a change that folds no value (a removal, a de-indirection), a root of kind
/// `other`, a call with an opaque receiver or with an `unknown` argument the evaluation used as
/// a receiver (`docs/TESTING.md`; such folds are covered by execution equivalence only), or a
/// call to a `void` method other than a constructor. The last is the root of an out-param fold
/// (`docs/DEOBF.md` §10.1, §12.2: the writer call whose evaluation produced `out[k]`): the call
/// returns nothing and the record does not name `k`, so no probe can read the folded value, and
/// execution equivalence covers it.
pub fn deobf_probe_skip(root: &JsonValue, value: &JsonValue) -> Option<&'static str> {
    let kind_of = |v: &JsonValue| v.get("t").and_then(JsonValue::as_string);
    if value.is_null() {
        return Some("the record folds no value");
    }
    match root.get("kind").and_then(JsonValue::as_string).as_deref() {
        Some("other") => Some("root other: covered by execution equivalence only"),
        Some("call") => {
            let text = |k: &str| root.get(k).and_then(JsonValue::as_string);
            let void = text("descriptor").is_some_and(|d| d.ends_with(")V"))
                && text("name").as_deref() != Some("<init>");
            if void {
                return Some(
                    "a void call (an out-param writer): covered by execution equivalence only",
                );
            }
            if root
                .get("receiver")
                .is_some_and(|r| kind_of(r).as_deref() == Some("unknown"))
            {
                return Some("an opaque receiver: covered by execution equivalence only");
            }
            let used = root.get("args").is_some_and(|args| {
                args.items().iter().any(|a| {
                    kind_of(a).as_deref() == Some("unknown")
                        && a.get("receiver").and_then(JsonValue::as_bool) == Some(true)
                })
            });
            used.then_some(
                "an unknown argument used as a receiver: covered by execution equivalence only",
            )
        }
        Some("static-element" | "singleton-field") => None,
        _ => Some("a root of no known kind"),
    }
}

/// The records `javacheck probe` gets from method `method`'s fold records (`records`, each the
/// JSON of a `dexrs_plugin::FoldRecord`: `at`, `kind`, `value`, `root`, `assumption`), and the
/// ones it does not get ([`deobf_probe_skip`]).
pub fn deobf_probe_records(
    method: &str,
    records: &[JsonValue],
) -> (Vec<DeobfProbeRecord>, Vec<DeobfSkipped>) {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    // How many records each `at` has had: the n-th is `<method>@<at>#<n>`, the first has no
    // suffix. Ids of different `at`s never collide, since `#` is not a digit.
    let mut per_at: BTreeMap<i64, usize> = BTreeMap::new();
    for r in records {
        let at = r.get("at").and_then(JsonValue::as_i64).unwrap_or(-1);
        let n = per_at.entry(at).or_insert(0);
        *n += 1;
        let id = if *n == 1 {
            format!("{method}@{at}")
        } else {
            format!("{method}@{at}#{n}")
        };
        let root = r.get("root").cloned().unwrap_or(JsonValue::Null);
        let value = r.get("value").cloned().unwrap_or(JsonValue::Null);
        if let Some(reason) = deobf_probe_skip(&root, &value) {
            skipped.push(DeobfSkipped { id, reason });
            continue;
        }
        out.push(DeobfProbeRecord {
            id,
            root,
            value,
            assumption: r.get("assumption").and_then(JsonValue::as_string),
        });
    }
    (out, skipped)
}

/// The input of one `javacheck probe` run.
#[derive(Clone, Debug)]
pub struct DeobfProbeInput<'a> {
    /// The original classes (`DeobfCompiled::classes`).
    pub classes: Vec<PathBuf>,
    /// The stubs, appended to the probes' loaders.
    pub stubs: Vec<PathBuf>,
    /// The child's JVM options ([`DeobfLocale::jvm_options`]).
    pub jvm_options: Vec<String>,
    /// The deadline of each run, `None` for javacheck's default (2000 ms).
    pub deadline_ms: Option<u64>,
    /// The records.
    pub records: &'a [DeobfProbeRecord],
}

fn path_strings(paths: &[PathBuf]) -> JsonValue {
    JsonValue::Array(
        paths
            .iter()
            .map(|p| JsonValue::str(&p.to_string_lossy()))
            .collect(),
    )
}

impl DeobfProbeInput<'_> {
    /// The input document.
    pub fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("classes", path_strings(&self.classes)),
            ("stubs", path_strings(&self.stubs)),
            ("jvm_options", JsonValue::strs(&self.jvm_options)),
        ];
        if let Some(d) = self.deadline_ms {
            members.push((
                "deadline_ms",
                JsonValue::int(i64::try_from(d).unwrap_or(i64::MAX)),
            ));
        }
        members.push((
            "records",
            JsonValue::Array(
                self.records
                    .iter()
                    .map(|r| {
                        JsonValue::object([
                            ("id", JsonValue::str(&r.id)),
                            ("root", r.root.clone()),
                            ("value", r.value.clone()),
                        ])
                    })
                    .collect(),
            ),
        ));
        JsonValue::object(members)
    }
}

/// How `javacheck probe` classified a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeobfProbeStatus {
    /// Both runs of the original gave the folded value.
    Equal,
    /// The original gave another value, threw, or the folded value does not fit its type.
    Different,
    /// The two runs of the original differ. A folded constant can equal at most one of them, so
    /// the fold is unsound: `docs/DEOBF.md` §13.3 fails it rather than excluding it.
    Nondeterministic,
    /// Not run: a record the tests must not write.
    Refused,
    /// Could not be run: a missing class or member, a timeout, a dead child.
    Failed,
}

impl DeobfProbeStatus {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "equal" => Self::Equal,
            "different" => Self::Different,
            "nondeterministic" => Self::Nondeterministic,
            "refused" => Self::Refused,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// One record of a probe answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfProbeResult {
    /// The record's id.
    pub id: String,
    /// The classification.
    pub status: DeobfProbeStatus,
    /// Why, for every status but `equal`.
    pub reason: Option<String>,
    /// What the original gave: `{"returned": <projection>}` or `{"threw": <throwable>}`.
    pub original: Option<JsonValue>,
    /// The projection of the folded value.
    pub folded: Option<JsonValue>,
    /// The differing leaves, `value: original | folded`.
    pub diff: Vec<String>,
}

/// The counts of a probe answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeobfProbeTotals {
    /// Records in the input.
    pub records: u64,
    /// Records run: equal, different and nondeterministic.
    pub probed: u64,
    /// Equal records.
    pub equal: u64,
    /// Different records.
    pub different: u64,
    /// Nondeterministic records.
    pub nondeterministic: u64,
    /// Refused records.
    pub refused: u64,
    /// Failed records.
    pub failed: u64,
}

/// The answer of `javacheck probe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeobfProbeReport {
    /// The counts.
    pub totals: DeobfProbeTotals,
    /// Each record, in input order.
    pub records: Vec<DeobfProbeResult>,
    /// The whole answer.
    pub json: JsonValue,
}

impl DeobfProbeReport {
    /// Reads a probe answer; `Err` when it is not one.
    pub fn parse(json: JsonValue) -> Result<Self, String> {
        let count = |k: &str| {
            json.get("totals")
                .and_then(|t| t.get(k))
                .and_then(JsonValue::as_u64)
                .ok_or_else(|| format!("the probe answer has no totals.{k}"))
        };
        let totals = DeobfProbeTotals {
            records: count("records")?,
            probed: count("probed")?,
            equal: count("equal")?,
            different: count("different")?,
            nondeterministic: count("nondeterministic")?,
            refused: count("refused")?,
            failed: count("failed")?,
        };
        let list = json
            .get("records")
            .filter(|r| r.is_array())
            .ok_or("the probe answer has no records")?;
        let mut records = Vec::new();
        for r in list.items() {
            let id = match r.get("id") {
                Some(JsonValue::String(_)) => r.get("id").and_then(JsonValue::as_string),
                Some(other) => Some(other.to_json()),
                None => None,
            }
            .ok_or("a probe record without an id")?;
            let status = r
                .get("status")
                .and_then(JsonValue::as_string)
                .and_then(|s| DeobfProbeStatus::parse(&s))
                .ok_or_else(|| format!("probe record {id} has no known status"))?;
            records.push(DeobfProbeResult {
                id,
                status,
                reason: r.get("reason").and_then(JsonValue::as_string),
                original: r.get("original").cloned(),
                folded: r.get("folded").cloned(),
                diff: r
                    .get("diff")
                    .map(|d| d.items().iter().filter_map(JsonValue::as_string).collect())
                    .unwrap_or_default(),
            });
        }
        if u64::try_from(records.len()).ok() != Some(totals.records) {
            return Err(format!(
                "the probe answer lists {} records and counts {}",
                records.len(),
                totals.records
            ));
        }
        Ok(Self {
            totals,
            records,
            json,
        })
    }

    /// The records whose status is not `equal`: what a probe test fails on. A `nondeterministic`
    /// record is one: the two runs of the original gave different results, which one folded
    /// constant cannot both equal (`docs/DEOBF.md` §13, §13.3).
    pub fn problems(&self) -> Vec<&DeobfProbeResult> {
        self.records
            .iter()
            .filter(|r| r.status != DeobfProbeStatus::Equal)
            .collect()
    }
}

/// Runs `javacheck probe` on `input`, killing it after `timeout`, and reads its answer.
pub fn deobf_probe(
    tool: &Javacheck,
    input: &DeobfProbeInput<'_>,
    timeout: Duration,
) -> Result<DeobfProbeReport, String> {
    let json = tool.run_with_timeout("probe", &input.to_json(), timeout)?;
    DeobfProbeReport::parse(json)
}

// ---------------------------------------------------------------------------------------------
// The execution driver

/// One set of a deobfuscation `exec` run.
#[derive(Clone, Debug, Default)]
pub struct DeobfExecSet {
    /// The set's name.
    pub name: String,
    /// The original classes.
    pub original: Vec<PathBuf>,
    /// The recompiled classes of the deobfuscated export.
    pub recompiled: Vec<PathBuf>,
    /// The set's stubs, appended to every loader.
    pub stubs: Vec<PathBuf>,
    /// `exec`'s per-method constants and signatures (`tools/javacheck/README.md`).
    pub methods: Vec<JsonValue>,
    /// Top-level classes of units the recompilation removed.
    pub removed_units: Vec<String>,
    /// Subjects that can reach a fallback (`{"class", "name", "descriptor"}`).
    pub fallback_tainted: Vec<JsonValue>,
    /// Subjects whose results depend on the clock stub, which `exec` runs but never compares
    /// ([`DeobfSet::clock_subjects`]).
    pub nondeterministic: Vec<JsonValue>,
}

/// The run-wide settings of a deobfuscation `exec` run.
#[derive(Clone, Debug, Default)]
pub struct DeobfExecOptions {
    /// The variant's name ([`DeobfVariant::name`]).
    pub variant: String,
    /// The child's JVM options ([`DeobfLocale::jvm_options`]).
    pub jvm_options: Vec<String>,
    /// The per-call deadline, `None` for javacheck's default.
    pub deadline_ms: Option<u64>,
    /// The wall-clock budget of the whole run, `None` for none.
    pub budget_ms: Option<u64>,
}

/// The `exec` input of a deobfuscation run: `opts` and `sets`, each set with its stubs.
pub fn deobf_exec_input(opts: &DeobfExecOptions, sets: &[DeobfExecSet]) -> JsonValue {
    let int = |v: u64| JsonValue::int(i64::try_from(v).unwrap_or(i64::MAX));
    let mut members = vec![
        ("variant", JsonValue::str(&opts.variant)),
        ("jvm_options", JsonValue::strs(&opts.jvm_options)),
    ];
    if let Some(d) = opts.deadline_ms {
        members.push(("deadline_ms", int(d)));
    }
    if let Some(b) = opts.budget_ms {
        members.push(("budget_ms", int(b)));
    }
    members.push((
        "sets",
        JsonValue::Array(
            sets.iter()
                .map(|s| {
                    JsonValue::object([
                        ("name", JsonValue::str(&s.name)),
                        ("original", path_strings(&s.original)),
                        ("recompiled", path_strings(&s.recompiled)),
                        ("stubs", path_strings(&s.stubs)),
                        ("removed_units", JsonValue::strs(&s.removed_units)),
                        (
                            "fallback_tainted",
                            JsonValue::Array(s.fallback_tainted.clone()),
                        ),
                        (
                            "nondeterministic",
                            JsonValue::Array(s.nondeterministic.clone()),
                        ),
                        ("methods", JsonValue::Array(s.methods.clone())),
                    ])
                })
                .collect(),
        ),
    ));
    JsonValue::object(members)
}

/// Runs `javacheck exec` on `sets` with `opts`, killing it after `timeout`, and returns its
/// result (`tools/javacheck/README.md`, "exec").
pub fn deobf_exec(
    tool: &Javacheck,
    opts: &DeobfExecOptions,
    sets: &[DeobfExecSet],
    timeout: Duration,
) -> Result<JsonValue, String> {
    tool.run_with_timeout("exec", &deobf_exec_input(opts, sets), timeout)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::print_stdout,
        clippy::print_stderr,
        reason = "the oracle tests report what they measured and why they skip"
    )]

    use std::collections::BTreeMap;
    use std::time::Instant;

    use dexrs_container::Artifact;
    use dexrs_format::{Dex, MethodIdx, StringIdx, TypeIdx};
    use dexrs_insn::{Format, Payload, RefKind, insns};

    use super::DeobfProbeStatus::{Different, Equal, Failed, Nondeterministic, Refused};
    use super::*;
    use crate::{ScratchDir, copy_tree, javacheck_or_skip};

    // -----------------------------------------------------------------------------------------
    // DEX helpers (dev-dependencies)

    /// A method of a DEX class: its name, descriptor, mnemonics and the methods it invokes
    /// (smali form).
    struct DexMethod {
        name: String,
        mnemonics: Vec<&'static str>,
        invokes: Vec<String>,
    }

    fn type_desc(dex: &Dex<'_>, idx: TypeIdx) -> String {
        dex.type_desc(idx).unwrap().to_string_lossy().into_owned()
    }

    fn binary_name(desc: &str) -> String {
        desc.strip_prefix('L')
            .and_then(|d| d.strip_suffix(';'))
            .unwrap_or(desc)
            .replace('/', ".")
    }

    fn method_ref(dex: &Dex<'_>, idx: u32) -> (String, String, String) {
        let id = dex.method(MethodIdx(idx)).unwrap();
        let proto = dex.proto(id.proto).unwrap();
        let params: String = proto.params.iter().map(|t| type_desc(dex, t)).collect();
        (
            type_desc(dex, id.class),
            dex.string(id.name).unwrap().to_string_lossy().into_owned(),
            format!("({params}){}", type_desc(dex, proto.return_type)),
        )
    }

    /// The classes of a DEX file by binary name, with their methods.
    fn dex_classes(path: &Path) -> BTreeMap<String, Vec<DexMethod>> {
        let artifact = Artifact::open(path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut out = BTreeMap::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            for def in &dex.class_defs() {
                let class = binary_name(&type_desc(&dex, def.class));
                let mut methods = Vec::new();
                if let Some(data) = dex.class_data(&def).unwrap() {
                    for m in data.methods() {
                        let m = m.unwrap();
                        let (_, name, _) = method_ref(&dex, m.method_idx.0);
                        let mut mnemonics = Vec::new();
                        let mut invokes = Vec::new();
                        if let Some(off) = m.code_off {
                            let code = dex.code(off).unwrap();
                            for insn in insns(code.insns) {
                                let insn = insn.unwrap();
                                if insn.is_payload() {
                                    continue;
                                }
                                mnemonics.push(insn.name());
                                if let Some((RefKind::Method, idx)) = insn.index() {
                                    let (c, n, d) = method_ref(&dex, idx);
                                    invokes.push(format!("{c}->{n}{d}"));
                                }
                            }
                        }
                        methods.push(DexMethod {
                            name,
                            mnemonics,
                            invokes,
                        });
                    }
                }
                out.insert(class, methods);
            }
        }
        out
    }

    /// Whether a method's code only loads constants and returns: what R8 leaves of a site it
    /// folded.
    fn constant_only(m: &DexMethod) -> bool {
        m.mnemonics.iter().all(|n| {
            n.starts_with("const") || n.starts_with("return") || *n == "nop" || *n == "move"
        })
    }

    /// `exec`'s `methods` entries of a DEX file: integer, char and string constants of every
    /// method with code (a `<clinit>` entry marks a static initialiser for the coverage).
    fn dex_methods(path: &Path) -> Vec<JsonValue> {
        let artifact = Artifact::open(path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut out = Vec::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            for def in &dex.class_defs() {
                let class = binary_name(&type_desc(&dex, def.class));
                let Some(data) = dex.class_data(&def).unwrap() else {
                    continue;
                };
                for m in data.methods() {
                    let m = m.unwrap();
                    let Some(off) = m.code_off else {
                        continue;
                    };
                    let (_, name, descriptor) = method_ref(&dex, m.method_idx.0);
                    let code = dex.code(off).unwrap();
                    let mut ints: Vec<i64> = Vec::new();
                    let mut strings = Vec::new();
                    for insn in insns(code.insns) {
                        let insn = insn.unwrap();
                        if insn.is_payload() {
                            match Payload::of(code.insns, &insn) {
                                Some(Ok(Payload::PackedSwitch(p))) => {
                                    ints.extend(p.keys().map(i64::from));
                                }
                                Some(Ok(Payload::SparseSwitch(s))) => {
                                    ints.extend(s.keys().map(i64::from));
                                }
                                _ => {}
                            }
                            continue;
                        }
                        if matches!(
                            insn.format(),
                            Format::F11n
                                | Format::F21s
                                | Format::F21h
                                | Format::F31i
                                | Format::F51l
                                | Format::F22b
                                | Format::F22s
                        ) {
                            ints.push(insn.literal());
                        }
                        if let Some((RefKind::String, idx)) = insn.index() {
                            let s = dex.string(StringIdx(idx)).unwrap();
                            strings.push(JsonValue::String(s.utf16_units().collect()));
                        }
                    }
                    let mut seen = BTreeSet::new();
                    ints.retain(|v| seen.insert(*v));
                    let chars: Vec<JsonValue> = if descriptor.contains('C') {
                        ints.iter()
                            .filter(|v| (0..=0xFFFF).contains(*v))
                            .map(|v| JsonValue::int(*v))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    out.push(JsonValue::object([
                        ("class", JsonValue::str(&class)),
                        ("name", JsonValue::str(&name)),
                        ("descriptor", JsonValue::str(&descriptor)),
                        (
                            "ints",
                            JsonValue::Array(ints.iter().map(|v| JsonValue::int(*v)).collect()),
                        ),
                        ("chars", JsonValue::Array(chars)),
                        ("strings", JsonValue::Array(strings)),
                    ]));
                }
            }
        }
        out
    }

    fn manifest() -> Vec<DeobfManifestRow> {
        deobf_manifest().unwrap_or_else(|e| panic!("{}: {e}", deobf_manifest_path().display()))
    }

    fn num(v: &JsonValue, path: &[&str]) -> u64 {
        let mut cur = v;
        for k in path {
            cur = cur
                .get(k)
                .unwrap_or_else(|| panic!("no {} in {}", path.join("."), v.to_json()));
        }
        cur.as_u64().unwrap()
    }

    // -----------------------------------------------------------------------------------------
    // Patterns, method text, manifest parsing (no JDK, no fixture)

    #[test]
    fn patterns_cover_the_subset_and_refuse_the_rest() {
        let m = |p: &str, t: &str| DeobfPattern::new(p).unwrap().is_match(t);
        assert!(m(
            r"return Integer\.parseInt\((s|str)\);",
            "  return Integer.parseInt(str);"
        ));
        assert!(!m(
            r"return Integer\.parseInt\((s|str)\);",
            "return Integer.parseInt(x);"
        ));
        assert!(m(r#""tag:" \+ (inner|sb\d*);"#, r#"return "tag:" + sb2;"#));
        assert!(m(r"\ba\(", "        a(c, 6);"));
        assert!(!m(r"\ba\(", "        Guarded.ba(c);"));
        assert!(m(r"\ba\(", "        Guarded.a(c);"));
        assert!(m(r"box\[0\] = (slot|arr\d*);", "box[0] = arr2;"));
        assert!(!m(r"box\[0\] = (slot|arr\d*);", "box[0] = 7;"));
        // Anchors are per line.
        assert!(m(r#"^\s*"x";$"#, "{\n        \"x\";\n}"));
        assert!(!m(r#"^\s*"x";$"#, "{\n        f(\"x\");\n}"));
        // Classes, ranges, negation, quantifiers, lazy forms, (?:..), {m,n}.
        assert!(m("[a-c_]+[^0-9]", "xx_cab!"));
        assert!(!m("^[a-c]+$", "abd"));
        assert!(m("(?:ab){2,3}c", "zababc"));
        assert!(!m("^(?:ab){2,3}c", "abc"));
        assert!(m("a{2}b", "aab") && !m("a{3}b", "aab"));
        assert!(m("a+?b", "aaab") && m("x*?y", "y"));
        assert!(m(r"\w\W\d\D\s\S", "a-1x b"));
        assert!(m(r"😀C", "\"😀C\""));
        assert!(m(r"a.c", "abc") && !m(r"a.c", "a\nc"));
        assert!(m("", "anything") && m("(|x)y", "y"));
        // Empty loops end.
        assert!(m("(a*)*b", "aaab") && !m("(a*)*b", "aaaa"));
        // A long text is searched without recursion.
        let long = "x".repeat(200_000) + "end";
        assert!(m(r"x+end$", &long));
        // Bounded repetitions unroll up to the program and step bounds.
        assert!(m("(?:ab){1000}c", &("ab".repeat(1000) + "c")));
        assert!(m("(?:(?:){1000}){10}x", "x") && m("(?:x{0}){1000}y", "y"));
        for bad in [
            "(",
            ")",
            "a**",
            "*a",
            "[",
            "[]",
            "[a-",
            "[z-a]",
            r"\q",
            r"\",
            "a{",
            "a{3,1}",
            "(?=a)",
            "^*",
            "[a&&b]",
            "a{1001}",
            // Unrolled groups that emit nothing: 10^9 and 10^12 unrolled nodes without the step
            // bound (seconds and hours to compile), refused at once with it.
            "(?:(?:(?:){1000}){1000}){1000}",
            "(?:(?:(?:(?:){1000}){1000}){1000}){1000}",
            "(?:(?:(?:(?:a{0}){1000}){1000}){1000}){1000}",
            "(?:(?:a{1000}){1000}){1000}",
        ] {
            assert!(DeobfPattern::new(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn method_text_is_cut_as_the_plugin_cuts_it_and_comments_are_ignored() {
        let class = "package p;\n\npublic class C {\n    /* dex-rs deobf: 1 folds; strings: \"x\" */\n    public static int f(int a) {\n        return g(a);\n    }\n\n    static int g(int a) {\n        // a note\n        return a;\n    }\n}\n";
        assert_eq!(
            deobf_method_source(class, "f"),
            Some("    public static int f(int a) {\n        return g(a);\n    }")
        );
        let g = deobf_method_source(class, "g").unwrap();
        assert!(g.starts_with("    static int g(") && g.ends_with("    }"));
        assert_eq!(deobf_method_source(class, "h"), None);
        assert_eq!(
            deobf_strip_comments(class).matches("dex-rs deobf").count(),
            0
        );
        assert!(!deobf_strip_comments(g).contains("a note"));
        let row = |kind: &str, method: &str, text: &str| {
            let line = format!(
                "x-01\tx\tp.C\t{method}\t{kind}\t{text}\tno\tno\t-\t3 §6.2\tdefault\tT.java:1\t-\t-"
            );
            let text = format!("{}\n{line}\n", DEOBF_MANIFEST_COLUMNS.join("\t"));
            parse_deobf_manifest(&text).unwrap().remove(0)
        };
        assert!(row("keeps", "f", "g(a)").holds(class).unwrap());
        assert!(!row("does-not-contain", "f", "g(a)").holds(class).unwrap());
        assert!(row("folds-to", "*", "re:return a;$").holds(class).unwrap());
        assert!(
            row("does-not-contain", "*", "dex-rs deobf")
                .holds(class)
                .unwrap()
        );
        assert!(row("keeps", "h", "x").holds(class).is_err());
    }

    #[test]
    fn negative_rows_hold_on_the_unfolded_print_and_fail_on_a_fold() {
        // Rows whose plugin text a fold also satisfies (the kept decoder call, the kept f.code()
        // statement) are pinned by these: they must tell the unfolded print from the folded one.
        let rows = manifest();
        let by = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        let class = |body: &str| format!("public final class C {{\n{body}\n}}\n");
        let decoder = |m: &str, call: &str, ret: &str| {
            class(&format!(
                "    public static String {m}() {{\n        Object[] o = new Object[1];\n        {call};\n        {ret}\n    }}"
            ))
        };
        let clock = "a((char) (int) (SystemClock.uptimeMillis() % 7L), 6, 0, o)";
        for (id, method, call) in [
            ("opaque-27", "notOpaque", clock),
            ("opaque-28", "notOpaque", clock),
            ("opaque-29", "observedCounter", "b('x', 3, 0, o)"),
            ("opaque-30", "brokenParity", "d('x', 3, 0, o)"),
        ] {
            let row = by(id);
            assert_eq!(row.method.as_deref(), Some(method), "{id}");
            // d8 debug names the slot o, d8 release and R8 arr.
            for unfolded in [
                decoder(method, call, "return (String) o[0];"),
                decoder(method, call, "return (String) o[0];").replace("o[0]", "arr[0]"),
            ] {
                assert_eq!(row.holds(&unfolded), Ok(true), "{id}: {unfolded}");
            }
            let folded = decoder(method, call, "return \"https:\";");
            assert_eq!(row.holds(&folded), Ok(false), "{id}: {folded}");
            // The plugin's own assertion (opaque-16..-21) holds on the fold.
            assert!(
                folded.contains(&call[..2]),
                "{id}: the fold keeps the decoder call"
            );
        }
        let row = by("overhaul-49");
        let via = |body: &str| {
            class(&format!(
                "    public static int viaFinal(FinalBase f) {{\n        {body}\n    }}"
            ))
        };
        assert_eq!(row.holds(&via("return f.code();")), Ok(true));
        assert_eq!(row.holds(&via("return finalBase.code();")), Ok(true));
        assert_eq!(
            row.holds(&via("f.code();\n        return 7;")),
            Ok(false),
            "the fold keeps f.code() as a statement (§5.3)"
        );
    }

    #[test]
    fn malformed_manifest_rows_are_refused_with_their_line() {
        let head = DEOBF_MANIFEST_COLUMNS.join("\t");
        let good = "x-01\tx\tp.C\tf\tkeeps\tg(\tno\tno\t-\t3 §6.2\tdefault\tT.java:1\t-\t-";
        assert_eq!(
            parse_deobf_manifest(&format!("# c\n{head}\n{good}\n"))
                .unwrap()
                .len(),
            1
        );
        let cases = [
            good.replace("keeps", "kept"),
            good.replace("\tno\tno\t", "\tmaybe\tno\t"),
            good.replace("\tno\t-\t", "\tyes\t-\t"),
            good.replace("\tno\t-\t", "\tyes:nothing\t-\t"),
            good.replace("\t-\t3", "\tP19\t3"),
            good.replace("3 §6.2", "5 §6.2"),
            good.replace("3 §6.2", "4b §6.2"),
            good.replace("3 §6.2", "3"),
            good.replace("3 §6.2", "3 6.2"),
            good.replace("default", "noisy"),
            good.replace("g(", "re:g("),
            good.replace("\tf\t", "\t\t"),
            good.replacen("\t-", "", 1),
        ];
        for bad in &cases {
            let e = parse_deobf_manifest(&format!("{head}\n{bad}\n")).unwrap_err();
            assert!(e.starts_with("line 2:"), "{bad:?}: {e}");
        }
        assert!(parse_deobf_manifest(&format!("{head}\n{good}\n{good}\n")).is_err());
        assert!(parse_deobf_manifest(good).is_err());
    }

    #[test]
    fn rows_are_required_by_stage_mode_and_jdk() {
        let rows = manifest();
        let by = |id: &str| rows.iter().find(|r| r.id == id).unwrap();
        let stage3 = by("overhaul-04");
        assert!(stage3.required("3", &DeobfRowMode::Default, false));
        assert!(stage3.required("4b", &DeobfRowMode::Default, false));
        assert!(!stage3.required("3", &DeobfRowMode::DeviceRanges, true));
        let helper = rows.iter().find(|r| r.helper).unwrap();
        assert_eq!(helper.stage, "P4");
        assert!(!helper.required("P4", &DeobfRowMode::Default, false));
        assert!(helper.required("P4", &DeobfRowMode::Default, true));
        assert!(helper.required("4b", &DeobfRowMode::Default, true));
        assert!(!helper.required("3", &DeobfRowMode::Default, true));
        let p5 = by("scratch-01");
        assert_eq!(p5.stage, "P5");
        assert!(!p5.required("P4", &DeobfRowMode::Default, true));
        assert!(p5.required("P5", &DeobfRowMode::Default, false));
        assert!(p5.required("4b", &DeobfRowMode::Default, false));
        assert_eq!(p5.waits_for(), ["§10.6"]);
        assert!(by("overhaul-30").waits_for().is_empty());
        let strict = by("trust-02");
        assert!(strict.required(
            "P4",
            &DeobfRowMode::parse("trust-statics=false").unwrap(),
            false
        ));
        assert!(!strict.required("P4", &DeobfRowMode::Default, false));
        assert_eq!(DeobfRowMode::Disabled.plugin_options(), None);
        assert_eq!(
            DeobfRowMode::parse("fold-helper-calls=false")
                .unwrap()
                .plugin_options()
                .unwrap(),
            [(
                "string-decrypt.fold-helper-calls".to_string(),
                "false".to_string()
            )]
        );
    }

    // -----------------------------------------------------------------------------------------
    // The manifest against the fixtures

    #[test]
    fn manifest_has_one_row_per_plugin_assertion_and_its_mode_rows() {
        let rows = manifest();
        let mut per_test: BTreeMap<&str, usize> = BTreeMap::new();
        for r in &rows {
            assert!(
                DEOBF_SETS.contains(&r.set.as_str()),
                "{}: set {}",
                r.id,
                r.set
            );
            // The sets written for dexrs (trust, P5's forward and appkey) cite their own
            // sources; the others the plugin's tests.
            if !matches!(r.set.as_str(), "trust" | "forward" | "appkey") {
                let test = r.source.split(':').next().unwrap();
                *per_test.entry(test).or_default() += 1;
            }
            if r.plugin.is_some() {
                assert!(r.reason.is_some(), "{}: a changed row says why", r.id);
            }
            // Stage 4b's rows name the plugin run that builds their features
            // (docs/ROADMAP.md, "4b is built in two plugin runs") and the sections that decide
            // it: a P5 row waits for at least one section P5 builds, a P4 row for none.
            match r.stage.as_str() {
                "P4" => assert!(
                    !r.sections.is_empty() && r.waits_for().is_empty(),
                    "{}: a P4 row names its sections and none of P5's ({:?})",
                    r.id,
                    r.waits_for()
                ),
                "P5" => assert!(
                    !r.waits_for().is_empty(),
                    "{}: a P5 row names a section P5 builds",
                    r.id
                ),
                _ => {}
            }
        }
        // 92 assertions in the six tests; nine opaque assertions also checked in the
        // device-ranges mode (the plugin always read device ranges); and four rows that pin the
        // read of the out-param slot at the negative sites notOpaque (both modes),
        // observedCounter and brokenParity, whose plugin assertions a kept decoder call
        // satisfies even after a fold.
        assert_eq!(
            per_test,
            BTreeMap::from([
                ("CryptoDecryptorTest.java", 5),
                ("OpaqueFixtureTest.java", 30),
                ("OverhaulFixtureTest.java", 49),
                ("ScratchObjectFoldTest.java", 4),
                ("SeedPoolFoldTest.java", 11),
                ("StringFogTest.java", 6),
            ])
        );
        let device = rows
            .iter()
            .filter(|r| r.mode == DeobfRowMode::DeviceRanges)
            .count();
        assert_eq!(device, 10);
        assert_eq!(
            rows.iter().filter(|r| r.set == "trust").count(),
            20,
            "the trust set's rows"
        );
        assert_eq!(
            rows.iter().filter(|r| r.set == "forward").count(),
            14,
            "the forward set's rows"
        );
        assert_eq!(
            rows.iter().filter(|r| r.set == "appkey").count(),
            4,
            "the appkey set's rows"
        );
        assert_eq!(rows.len(), 143);
        // Every negative out-param site whose plugin assertion names only the kept decoder call
        // has a row that pins the read of its slot, in each mode it is checked in.
        for (method, modes) in [
            (
                "notOpaque",
                &[DeobfRowMode::Default, DeobfRowMode::DeviceRanges][..],
            ),
            ("observedCounter", &[DeobfRowMode::Default][..]),
            ("brokenParity", &[DeobfRowMode::Default][..]),
        ] {
            for mode in modes {
                assert!(
                    rows.iter().any(|r| r.method.as_deref() == Some(method)
                        && r.kind == DeobfRowKind::Keeps
                        && &r.mode == mode
                        && r.text.to_string() == r"re:return \(String\) \w+\[0\];"),
                    "{method} {mode}: no row pins the read of the out-param slot"
                );
            }
        }
        let stage3 = rows
            .iter()
            .filter(|r| r.required("3", &DeobfRowMode::Default, false))
            .count();
        let p5: Vec<String> = rows
            .iter()
            .filter(|r| r.stage == "P5")
            .map(|r| format!("{} ({})", r.id, r.waits_for().join(" ")))
            .collect();
        println!(
            "manifest: {} rows, {stage3} required at stage 3 (mode default, no helper); P5 rows, with the sections they wait for: {}",
            rows.len(),
            p5.join(", ")
        );
    }

    /// The trust set of `docs/DEOBF.md` §13.1: every reader the set has is checked with
    /// `trust-statics` on (the default) and off, each P4, and the deliberate violation's read
    /// folds with the option on and is kept with it off.
    #[test]
    fn trust_rows_check_every_shape_with_the_option_on_and_off() {
        let rows = manifest();
        let off = DeobfRowMode::parse("trust-statics=false").unwrap();
        let trust: Vec<&DeobfManifestRow> = rows.iter().filter(|r| r.set == "trust").collect();
        let mut sites: BTreeMap<(String, Option<String>, bool), [usize; 2]> = BTreeMap::new();
        for r in &trust {
            assert_eq!(r.stage, "P4", "{}", r.id);
            assert!(r.reason.is_some(), "{}: a trust row says why", r.id);
            assert!(
                r.source.starts_with("trust/"),
                "{}: the source names the fixture's line",
                r.id
            );
            let side = if r.mode == DeobfRowMode::Default {
                0
            } else {
                assert_eq!(r.mode, off, "{}", r.id);
                1
            };
            sites
                .entry((r.class.clone(), r.method.clone(), r.helper))
                .or_default()[side] += 1;
        }
        for ((class, method, helper), [on, strict]) in &sites {
            assert!(
                *on >= 1 && *strict >= 1,
                "{class}.{method:?} (helper {helper}): rows with trust-statics on and off"
            );
        }
        for (class, method) in [
            ("gs.Use", "port"),
            ("pb.Use", "limit"),
            ("at.Use", "retries"),
            ("mj.Screen", "hashCode"),
            ("tp.Tamper", "secret"),
        ] {
            let of = |mode: &DeobfRowMode| -> Vec<DeobfRowKind> {
                trust
                    .iter()
                    .filter(|r| {
                        r.class == class && r.method.as_deref() == Some(method) && &r.mode == mode
                    })
                    .map(|r| r.kind)
                    .collect()
            };
            assert_eq!(
                of(&DeobfRowMode::Default),
                [DeobfRowKind::FoldsTo],
                "{class}.{method}"
            );
            assert_eq!(of(&off), [DeobfRowKind::Keeps], "{class}.{method}");
        }
        assert_eq!(DeobfSet::new("trust").trust_violations(), ["tp.Tamper"]);
        assert!(DeobfSet::new("overhaul").trust_violations().is_empty());
        assert!(DeobfSet::new("overhaul").expected_violations().is_empty());
    }

    /// `javacheck exec`'s difference record for `tp.Tamper.installed()I` with the given
    /// outcomes and arguments.
    fn tamper_difference(original: &str, recompiled: &str, args: &str) -> JsonValue {
        JsonValue::parse(&format!(
            r#"{{"subject":{{"class":"tp.Tamper","name":"installed","descriptor":"()I","kind":"method"}},"tuple":0,"arguments":{args},"components":[{{"component":"outcome","original":{{"returned":"{original}"}},"recompiled":{{"returned":"{recompiled}"}},"diff":["outcome.returned: {original} | {recompiled}"]}}]}}"#
        ))
        .unwrap()
    }

    /// The sets of plugin run P5 (`docs/DEOBF.md` §9 and §11.2): every row is a P5 row on its
    /// set's own source; §9 has its positives, one negative per condition (synchronized, a
    /// callee that reads the stack, a call inside a try, a class whose initialisation the call
    /// starts) and the option off; §11.2 its fold in the mode, the same call kept without it,
    /// and the post-XOR decryptor kept in the mode.
    #[test]
    fn p5_sets_have_their_positives_and_a_negative_per_condition() {
        let rows = manifest();
        let off = DeobfRowMode::parse("inline-forwarders=false").unwrap();
        for set in ["forward", "appkey"] {
            let section = if set == "forward" { "§9" } else { "§11.2" };
            for r in rows.iter().filter(|r| r.set == set) {
                assert_eq!(r.stage, "P5", "{}", r.id);
                assert!(r.sections.iter().any(|s| s == section), "{}", r.id);
                assert!(r.source.starts_with(&format!("{set}/")), "{}", r.id);
                assert!(r.reason.is_some(), "{}: a row of a P5 set says why", r.id);
                assert_eq!(r.r8_folded, None, "{}", r.id);
            }
        }
        let has = |class: &str, method: &str, kind: DeobfRowKind, mode: &DeobfRowMode| {
            rows.iter().any(|r| {
                r.class == class
                    && r.method.as_deref() == Some(method)
                    && r.kind == kind
                    && &r.mode == mode
            })
        };
        let default = DeobfRowMode::Default;
        for method in ["inlined", "joined", "afterTouch"] {
            assert!(
                has("fw.Use", method, DeobfRowKind::FoldsTo, &default),
                "{method}"
            );
            assert!(
                has("fw.Use", method, DeobfRowKind::DoesNotContain, &default),
                "{method}"
            );
        }
        for method in ["inlined", "joined"] {
            assert!(has("fw.Use", method, DeobfRowKind::Keeps, &off), "{method}");
        }
        for method in ["synced", "stack", "guarded", "uninit"] {
            assert!(
                has("fw.Neg", method, DeobfRowKind::Keeps, &default),
                "{method}"
            );
        }
        let mode = DeobfRowMode::AppendedKeyCipher;
        assert!(has("ak.Use", "secret", DeobfRowKind::FoldsTo, &mode));
        assert!(has("ak.Use", "secret", DeobfRowKind::Keeps, &default));
        assert!(has("ak.Use", "postXor", DeobfRowKind::Keeps, &mode));
        assert!(has("ak.Use", "postXor", DeobfRowKind::Keeps, &default));
        // The mode's rows go through the JVM helper (§11.2); the rows without it hold with and
        // without one.
        for r in rows.iter().filter(|r| r.set == "appkey") {
            assert_eq!(r.helper, r.mode == mode, "{}", r.id);
        }
    }

    /// The forward set's wrapper classes are synthetic in every DEX variant (the build marks
    /// them, `scripts/build-fixtures.sh`), and no other class of any set is; the oracles'
    /// originals keep javac's flags.
    #[test]
    fn the_build_marks_exactly_the_listed_classes_synthetic() {
        let mut marked = 0;
        for set in deobf_sets() {
            let listed = set.synthetic_classes();
            if set.name() == "forward" {
                assert_eq!(listed, ["fw.W", "fw.Late"]);
            } else {
                assert!(listed.is_empty(), "{}", set.name());
            }
            for variant in DeobfVariant::ALL {
                let artifact = Artifact::open(set.dex(variant)).unwrap();
                for entry in &artifact.dex_entries().unwrap() {
                    let dex = entry.open().unwrap();
                    for def in &dex.class_defs() {
                        let class = binary_name(&type_desc(&dex, def.class));
                        // d8 and R8 make no synthetic classes of these sources but for the
                        // outlines R8 writes (crypto's Dec$0), which carry the flag too.
                        let synthetic = def.access.bits() & 0x1000 != 0;
                        if listed.contains(&class) {
                            assert!(synthetic, "{class} in {}", variant.name());
                            marked += 1;
                        } else if !(variant == DeobfVariant::R8 && class.contains('$')) {
                            assert!(!synthetic, "{class} in {} {}", set.name(), variant.name());
                        }
                    }
                }
            }
        }
        assert_eq!(marked, 6, "W and Late in three variants");
    }

    #[test]
    fn the_expected_violation_is_pinned_to_tamper_installed_and_its_two_values() {
        let [v] = DeobfSet::new("trust").expected_violations()[..] else {
            panic!("the trust set has one deliberate violation");
        };
        assert_eq!(
            (v.class, v.name, v.descriptor),
            ("tp.Tamper", "installed", "()I")
        );
        // The difference the oracles observed (target-oracle4/helper-oracle1.log).
        assert!(v.matches(&tamper_difference("int:5678", "int:1234", "[]")));
        // Any other outcome, subject, argument or component is not the violation.
        assert!(!v.matches(&tamper_difference("int:5678", "int:5678", "[]")));
        assert!(!v.matches(&tamper_difference("int:1234", "int:1234", "[]")));
        assert!(!v.matches(&tamper_difference("int:5678", "int:1234", "[\"int:1\"]")));
        let secret = JsonValue::parse(
            &tamper_difference("int:5678", "int:1234", "[]")
                .to_json()
                .replace("\"installed\"", "\"secret\""),
        )
        .unwrap();
        assert!(!v.matches(&secret));
        let two = JsonValue::parse(&tamper_difference("int:5678", "int:1234", "[]").to_json().replace(
            "\"diff\":[\"outcome.returned: int:5678 | int:1234\"]}]",
            "\"diff\":[\"outcome.returned: int:5678 | int:1234\"]},{\"component\":\"statics\",\"original\":{},\"recompiled\":{},\"diff\":[]}]",
        ))
        .unwrap();
        assert_eq!(
            two.get("components").map(JsonValue::items).map(<[_]>::len),
            Some(2)
        );
        assert!(!v.matches(&two));
        let missing = JsonValue::parse(
            r#"{"subject":{"class":"tp.Tamper","name":"installed","descriptor":"()I","kind":"method"},"missing":"recompiled"}"#,
        )
        .unwrap();
        assert!(!v.matches(&missing));
        assert_eq!(
            v.to_string(),
            "tp.Tamper.installed()I returning int:5678 in the originals and int:1234 recompiled"
        );
    }

    #[test]
    fn manifest_rows_name_classes_and_methods_of_the_d8_variant() {
        let rows = manifest();
        let mut classes: BTreeMap<String, BTreeMap<String, Vec<DexMethod>>> = BTreeMap::new();
        for r in &rows {
            let set = DeobfSet::new(&r.set);
            let dex = classes
                .entry(r.set.clone())
                .or_insert_with(|| dex_classes(&set.dex(DeobfVariant::Debug)));
            let methods = dex
                .get(&r.class)
                .unwrap_or_else(|| panic!("{}: no class {} in {}", r.id, r.class, r.set));
            if let Some(m) = &r.method {
                assert!(
                    methods.iter().any(|d| &d.name == m),
                    "{}: {} has no method {m}",
                    r.id,
                    r.class
                );
            }
        }
    }

    #[test]
    fn r8_folded_marks_match_the_r8_variant() {
        let rows = manifest();
        let mut folded = 0;
        for r in &rows {
            let set = DeobfSet::new(&r.set);
            let d8 = dex_classes(&set.dex(DeobfVariant::Debug));
            let r8 = dex_classes(&set.dex(DeobfVariant::R8));
            let pick = |classes: &BTreeMap<String, Vec<DexMethod>>| -> Vec<(String, bool)> {
                // (invokes joined, constant-only) of the row's methods
                classes
                    .get(&r.class)
                    .unwrap_or_else(|| panic!("{}: no class {}", r.id, r.class))
                    .iter()
                    .filter(|m| r.method.as_ref().is_none_or(|n| &m.name == n))
                    .map(|m| (m.invokes.join("\n"), constant_only(m)))
                    .collect()
            };
            let (before, after) = (pick(&d8), pick(&r8));
            assert!(
                !after.is_empty(),
                "{}: the R8 variant lost the method",
                r.id
            );
            match &r.r8_folded {
                Some(member) => {
                    folded += 1;
                    assert!(
                        before
                            .iter()
                            .any(|(inv, _)| inv.lines().any(|l| l == member)),
                        "{}: the d8 variant does not invoke {member}",
                        r.id
                    );
                    assert!(
                        after
                            .iter()
                            .all(|(inv, _)| !inv.lines().any(|l| l == member)),
                        "{}: the R8 variant still invokes {member}",
                        r.id
                    );
                }
                None => assert!(
                    after.iter().any(|(_, constant)| !constant),
                    "{}: R8 reduced the site to constants but the row is not marked",
                    r.id
                ),
            }
        }
        assert_eq!(
            folded, 7,
            "builderLinear, unbox (2), unboxBool (2), charSequenceLen, requireStatement"
        );
    }

    /// `docs/DEOBF.md` §6.2: a plain value (a bare static read, an instance `String` field
    /// read, a constant, or a phi of them) is never a replacement. No `folds-to` row may expect
    /// one: the method it names computes its value with something beyond loading constants
    /// and fields (a call, arithmetic, an array read, an allocation) in the d8 debug variant.
    #[test]
    fn folds_to_rows_never_expect_a_plain_value() {
        let rows = manifest();
        let mut classes: BTreeMap<String, BTreeMap<String, Vec<DexMethod>>> = BTreeMap::new();
        let plain = |n: &str| {
            n.starts_with("const")
                || n.starts_with("sget")
                || n.starts_with("iget")
                || n.starts_with("return")
                || n.starts_with("move")
                || n == "nop"
        };
        let mut checked = 0;
        for r in rows.iter().filter(|r| r.kind == DeobfRowKind::FoldsTo) {
            let Some(method) = &r.method else {
                continue;
            };
            let dex = classes
                .entry(r.set.clone())
                .or_insert_with(|| dex_classes(&DeobfSet::new(&r.set).dex(DeobfVariant::Debug)));
            let methods: Vec<&DexMethod> = dex
                .get(&r.class)
                .unwrap_or_else(|| panic!("{}: no class {}", r.id, r.class))
                .iter()
                .filter(|m| &m.name == method)
                .collect();
            assert!(!methods.is_empty(), "{}: no method {method}", r.id);
            assert!(
                methods
                    .iter()
                    .all(|m| m.mnemonics.iter().any(|n| !plain(n))),
                "{}: {}.{method} only loads constants and fields: its fold would replace a plain value (§6.2)",
                r.id,
                r.class
            );
            checked += 1;
        }
        println!("§6.2: {checked} folds-to rows on a method, none expecting a plain value");
    }

    /// What d8 `--release` removes from and adds to a method's invokes on its own, against d8
    /// `--debug` (class, method, removed, added): the sites where a manifest row tests nothing,
    /// or less, in the release variant. `docs/DEOBF.md` §13.1: the decoders and their call sites
    /// survive in the variants other than R8, except these.
    #[allow(clippy::type_complexity, reason = "a table of string slices")]
    const RELEASE_PRE_FOLDS: [(&str, &str, &[&str], &[&str]); 4] = [
        (
            "ov.Use",
            "builderLinear",
            &[
                "Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V",
                "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;",
                "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;",
                "Ljava/lang/StringBuilder;->toString()Ljava/lang/String;",
            ],
            &[],
        ),
        (
            "ov.Refl",
            "unbox",
            &["Ljava/lang/Integer;->intValue()I"],
            &["Ljava/lang/Object;->getClass()Ljava/lang/Class;"],
        ),
        (
            "ov.Refl",
            "unboxBool",
            &["Ljava/lang/Boolean;->booleanValue()Z"],
            &["Ljava/lang/Object;->getClass()Ljava/lang/Class;"],
        ),
        (
            "ov.Use",
            "requireStatement",
            &[
                "Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/Object;",
            ],
            &[],
        ),
    ];

    /// The elements of `a` that `b` lacks, counted (multiset difference), sorted.
    fn missing_from(a: &[String], b: &[String]) -> Vec<String> {
        let mut left: BTreeMap<&str, usize> = BTreeMap::new();
        for x in b {
            *left.entry(x.as_str()).or_default() += 1;
        }
        let mut out = Vec::new();
        for x in a {
            match left.get_mut(x.as_str()) {
                Some(n) if *n > 0 => *n -= 1,
                _ => out.push(x.clone()),
            }
        }
        out.sort();
        out
    }

    #[test]
    fn decoders_and_their_call_sites_survive_in_the_release_variant() {
        let rows = manifest();
        let mut variants: BTreeMap<String, [BTreeMap<String, Vec<DexMethod>>; 2]> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut release_rows = BTreeSet::new();
        for r in &rows {
            let [debug, release] = variants.entry(r.set.clone()).or_insert_with(|| {
                let set = DeobfSet::new(&r.set);
                [
                    dex_classes(&set.dex(DeobfVariant::Debug)),
                    dex_classes(&set.dex(DeobfVariant::Release)),
                ]
            });
            let names: BTreeSet<String> = debug
                .get(&r.class)
                .unwrap_or_else(|| panic!("{}: no class {}", r.id, r.class))
                .iter()
                .filter(|m| r.method.as_ref().is_none_or(|n| &m.name == n))
                .map(|m| m.name.clone())
                .collect();
            assert!(!names.is_empty(), "{}: no method in {}", r.id, r.class);
            for name in &names {
                // Every overload of the name, as the printed method text covers them.
                let invokes = |classes: &BTreeMap<String, Vec<DexMethod>>| -> Vec<String> {
                    classes
                        .get(&r.class)
                        .unwrap_or_else(|| panic!("{}: the release variant lost {}", r.id, r.class))
                        .iter()
                        .filter(|m| &m.name == name)
                        .flat_map(|m| m.invokes.iter().cloned())
                        .collect()
                };
                let (d, rel) = (invokes(debug), invokes(release));
                let (removed, added) = (missing_from(&d, &rel), missing_from(&rel, &d));
                let sorted = |l: &[&str]| -> Vec<String> {
                    let mut v: Vec<String> = l.iter().map(|s| (*s).to_string()).collect();
                    v.sort();
                    v
                };
                match RELEASE_PRE_FOLDS
                    .iter()
                    .find(|(c, m, ..)| *c == r.class && m == name)
                {
                    Some((c, m, want_removed, want_added)) => {
                        assert_eq!(
                            (removed, added),
                            (sorted(want_removed), sorted(want_added)),
                            "{}: d8 --release no longer pre-folds {c}.{m} as listed",
                            r.id
                        );
                        seen.insert((*c, *m));
                        if r.method.is_some() {
                            release_rows.insert(r.id.clone());
                            assert!(
                                r.reason
                                    .as_deref()
                                    .is_some_and(|t| t.contains("d8 --release")),
                                "{}: d8 --release pre-folds the row's site, which its reason does not say",
                                r.id
                            );
                        }
                    }
                    None => assert!(
                        removed.is_empty() && added.is_empty(),
                        "{}: d8 --release changed the invokes of {}.{name} on its own (removed {removed:?}, added {added:?}): list it in RELEASE_PRE_FOLDS and say so in the row",
                        r.id,
                        r.class
                    ),
                }
            }
        }
        assert_eq!(
            seen.len(),
            RELEASE_PRE_FOLDS.len(),
            "every listed release pre-fold is a site of a manifest row"
        );
        println!(
            "d8 --release pre-folds the sites of {} rows: {release_rows:?}",
            release_rows.len()
        );
    }

    #[test]
    fn deobf_fixtures_are_built_in_every_variant_without_stubs() {
        let sets = deobf_sets();
        assert_eq!(sets.iter().map(DeobfSet::name).collect::<Vec<_>>(), {
            let mut s = DEOBF_SETS.to_vec();
            s.sort_unstable();
            s
        });
        for set in &sets {
            assert!(!set.sources().is_empty(), "{}", set.name());
            assert!(
                set.sources()
                    .iter()
                    .all(|p| !p.components().any(|c| c.as_os_str() == "stubs")),
                "{}: stubs are no sources",
                set.name()
            );
            let debug: BTreeSet<String> = dex_classes(&set.dex(DeobfVariant::Debug))
                .into_keys()
                .collect();
            let release: BTreeSet<String> = dex_classes(&set.dex(DeobfVariant::Release))
                .into_keys()
                .collect();
            let r8: BTreeSet<String> = dex_classes(&set.dex(DeobfVariant::R8))
                .into_keys()
                .collect();
            assert_eq!(debug, release, "{}", set.name());
            assert!(
                r8.is_superset(&debug),
                "{}: R8 keeps every class",
                set.name()
            );
            assert!(
                debug.iter().all(|c| !c.starts_with("android.")),
                "{}: the stubs are never dexed",
                set.name()
            );
        }
        assert!(
            !DeobfSet::new("opaque")
                .stub_sources(DeobfStubs::Aosp)
                .is_empty()
        );
        assert!(
            !DeobfSet::new("crypto")
                .stub_sources(DeobfStubs::Aosp)
                .is_empty()
        );
        assert!(
            DeobfSet::new("overhaul")
                .stub_sources(DeobfStubs::Aosp)
                .is_empty()
        );
        assert!(
            DeobfSet::new("trust")
                .stub_sources(DeobfStubs::Aosp)
                .is_empty(),
            "the trust set runs on the JDK alone"
        );
    }

    #[test]
    fn clock_subjects_are_the_callers_of_the_clock_stub_and_nothing_calls_them() {
        const CLOCK: &str = "Landroid/os/SystemClock;->uptimeMillis()J";
        for set in deobf_sets() {
            let classes = dex_classes(&set.dex(DeobfVariant::Debug));
            let mut callers = BTreeSet::new();
            for (class, methods) in &classes {
                for m in methods {
                    if m.invokes.iter().any(|i| i == CLOCK) {
                        callers.insert(format!("{class}.{}", m.name));
                    }
                }
            }
            let listed: Vec<(String, String)> = set
                .clock_subjects()
                .iter()
                .map(|e| {
                    let field = |k: &str| e.get(k).and_then(JsonValue::as_string).unwrap();
                    (field("class"), field("name"))
                })
                .collect();
            let names: BTreeSet<String> = listed.iter().map(|(c, n)| format!("{c}.{n}")).collect();
            assert_eq!(callers, names, "{}", set.name());
            for (class, name) in &listed {
                let target = format!("L{};->{name}(", class.replace('.', "/"));
                for methods in classes.values() {
                    for m in methods {
                        assert!(
                            !m.invokes.iter().any(|i| i.starts_with(&target)),
                            "{}: {} calls {class}.{name}, whose result depends on the clock",
                            set.name(),
                            m.name
                        );
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // The probe driver without a JDK

    fn fold(at: i64, root: &str, value: &str) -> JsonValue {
        JsonValue::parse(&format!(
            r#"{{"at": {at}, "kind": "helper-call", "value": {value}, "root": {root}, "assumption": null}}"#
        ))
        .unwrap()
    }

    #[test]
    fn probe_records_leave_out_what_the_tests_must_not_write() {
        let call = r#"{"kind": "call", "class": "Lov/Mix;", "name": "hashMod", "descriptor": "(I)I", "receiver": null, "args": [{"t": "int", "v": 12345}]}"#;
        let opaque_recv = r#"{"kind": "call", "class": "Lov/FinalBase;", "name": "code", "descriptor": "()I", "receiver": {"t": "unknown", "type": "Lov/FinalBase;"}, "args": []}"#;
        let used_arg = r#"{"kind": "call", "class": "Lov/Use;", "name": "viaFinal", "descriptor": "(Lov/FinalBase;)I", "receiver": null, "args": [{"t": "unknown", "type": "Lov/FinalBase;", "receiver": true}]}"#;
        let unused_arg = r#"{"kind": "call", "class": "Lp/C;", "name": "f", "descriptor": "(Ljava/lang/Object;I)I", "receiver": null, "args": [{"t": "unknown", "type": "Ljava/lang/Object;"}, {"t": "int", "v": 2}]}"#;
        // An out-param fold's root: the void writer call (docs/DEOBF.md §10.1, §12.2).
        let writer = r#"{"kind": "call", "class": "Lop/Guarded;", "name": "a", "descriptor": "(CIII[Ljava/lang/Object;)V", "receiver": null, "args": [{"t": "char", "v": 41397}, {"t": "int", "v": 6}, {"t": "int", "v": 0}, {"t": "[Ljava/lang/Object;", "v": [{"t": "null", "type": "Ljava/lang/Object;"}]}]}"#;
        let ctor = r#"{"kind": "call", "class": "Ljava/lang/String;", "name": "<init>", "descriptor": "([C)V", "receiver": null, "args": [{"t": "[C", "v": [104, 105]}]}"#;
        let records = [
            fold(4, call, r#"{"t": "int", "v": -75}"#),
            fold(4, call, r#"{"t": "int", "v": -75}"#),
            fold(6, r#"{"kind": "other"}"#, r#"{"t": "int", "v": 1}"#),
            fold(8, opaque_recv, r#"{"t": "int", "v": 7}"#),
            fold(9, used_arg, r#"{"t": "int", "v": 7}"#),
            fold(10, unused_arg, r#"{"t": "int", "v": 4}"#),
            fold(12, call, "null"),
            fold(14, writer, r#"{"t": "string", "v": "https:"}"#),
            fold(16, ctor, r#"{"t": "string", "v": "hi"}"#),
        ];
        let (kept, skipped) = deobf_probe_records("Lov/Use;.hashMod()I", &records);
        let ids: Vec<&str> = kept.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "Lov/Use;.hashMod()I@4",
                "Lov/Use;.hashMod()I@4#2",
                "Lov/Use;.hashMod()I@10",
                "Lov/Use;.hashMod()I@16"
            ]
        );
        let reasons: Vec<(&str, &str)> = skipped
            .iter()
            .map(|s| (s.id.rsplit('@').next().unwrap(), s.reason))
            .collect();
        assert_eq!(reasons.len(), 5, "{reasons:?}");
        assert!(reasons[0].1.contains("other") && reasons[0].0 == "6");
        assert!(reasons[1].1.contains("opaque receiver"));
        assert!(reasons[2].1.contains("used as a receiver"));
        assert!(reasons[3].1.contains("no value"));
        assert!(reasons[4].1.contains("void call") && reasons[4].0 == "14");
        let input = DeobfProbeInput {
            classes: vec![PathBuf::from("/c")],
            stubs: vec![],
            jvm_options: DeobfLocale::TrTr.jvm_options(),
            deadline_ms: Some(500),
            records: &kept,
        };
        let json = input.to_json();
        assert_eq!(json.get("records").unwrap().items().len(), 4);
        assert_eq!(
            json.get("jvm_options").unwrap().to_json(),
            r#"["-Dfile.encoding=UTF-8","-Dsun.jnu.encoding=UTF-8","-Duser.language=tr","-Duser.country=TR"]"#
        );
        let answer = JsonValue::parse(
            r#"{"totals": {"records": 2, "probed": 1, "equal": 1, "different": 0, "nondeterministic": 0, "refused": 1, "failed": 0},
                "records": [{"id": "a", "status": "equal", "original": {"returned": "int:7"}, "folded": "int:7"},
                            {"id": "b", "status": "refused", "reason": "root other"}]}"#,
        )
        .unwrap();
        let report = DeobfProbeReport::parse(answer).unwrap();
        assert_eq!(report.totals.equal, 1);
        assert_eq!(report.problems().len(), 1);
        assert_eq!(report.records[1].reason.as_deref(), Some("root other"));
        assert!(DeobfProbeReport::parse(JsonValue::parse(r#"{"records": []}"#).unwrap()).is_err());
        // A record whose two runs differ is a problem: one folded constant cannot equal both.
        let answer = JsonValue::parse(
            r#"{"totals": {"records": 2, "probed": 2, "equal": 1, "different": 0, "nondeterministic": 1, "refused": 0, "failed": 0},
                "records": [{"id": "a", "status": "equal", "original": {"returned": "int:7"}, "folded": "int:7"},
                            {"id": "clock", "status": "nondeterministic", "original": {"returned": "long:5"},
                             "original2": {"returned": "long:6"}, "folded": "long:5"}]}"#,
        )
        .unwrap();
        let report = DeobfProbeReport::parse(answer).unwrap();
        let ids: Vec<&str> = report.problems().iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["clock"]);
    }

    #[test]
    fn probe_record_ids_are_linear_in_the_records_of_one_site() {
        // One site with many folds: each id is found directly, not by probing for a free one.
        let call = r#"{"kind": "call", "class": "Lov/Mix;", "name": "hashMod", "descriptor": "(I)I", "receiver": null, "args": [{"t": "int", "v": 12345}]}"#;
        let one = fold(4, call, r#"{"t": "int", "v": -75}"#);
        let mut records = vec![one; 20_000];
        records.push(fold(5, call, r#"{"t": "int", "v": -75}"#));
        records.push(fold(4, call, r#"{"t": "int", "v": -75}"#));
        let started = Instant::now();
        let (kept, skipped) = deobf_probe_records("m", &records);
        let elapsed = started.elapsed();
        assert!(skipped.is_empty());
        assert_eq!(kept.len(), 20_002);
        assert_eq!(kept[0].id, "m@4");
        assert_eq!(kept[1].id, "m@4#2");
        assert_eq!(kept[19_999].id, "m@4#20000");
        assert_eq!(kept[20_000].id, "m@5");
        assert_eq!(kept[20_001].id, "m@4#20001");
        let unique: BTreeSet<&str> = kept.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(unique.len(), kept.len());
        println!(
            "probe ids: {} records at one site in {:.3} s",
            kept.len(),
            elapsed.as_secs_f64()
        );
    }

    // -----------------------------------------------------------------------------------------
    // With a JDK: probes, stubs and jvm_options reaching the child

    fn compile_all(jdk: &Jdk, dir: &Path, names: &[&str]) -> BTreeMap<String, DeobfCompiled> {
        names
            .iter()
            .map(|n| {
                let c = DeobfSet::new(n)
                    .compile(jdk, &dir.join(n))
                    .unwrap_or_else(|e| panic!("{e}"));
                ((*n).to_string(), c)
            })
            .collect()
    }

    fn probe_of(
        tool: &Javacheck,
        compiled: &DeobfCompiled,
        locale: DeobfLocale,
        records: &[DeobfProbeRecord],
    ) -> DeobfProbeReport {
        let input = DeobfProbeInput {
            classes: vec![compiled.classes.clone()],
            stubs: compiled.stubs(DeobfStubs::Aosp),
            jvm_options: locale.jvm_options(),
            deadline_ms: None,
            records,
        };
        deobf_probe(tool, &input, Duration::from_secs(600)).unwrap_or_else(|e| panic!("{e}"))
    }

    fn statuses(report: &DeobfProbeReport) -> Vec<(String, DeobfProbeStatus)> {
        report
            .records
            .iter()
            .map(|r| (r.id.rsplit('@').next().unwrap().to_string(), r.status))
            .collect()
    }

    #[test]
    fn probe_runs_hand_written_records_over_the_fixtures_in_both_locales() {
        let Some(tool) = javacheck_or_skip("probe_runs_hand_written_records_over_the_fixtures")
        else {
            return;
        };
        let scratch = ScratchDir::new("deobf-probe");
        let sets = compile_all(
            tool.jdk(),
            scratch.path(),
            &["overhaul", "opaque", "seedpool", "scratch", "crypto"],
        );
        let s = |t: &str| format!(r#"{{"t": "string", "v": "{t}"}}"#);
        let call = |cls: &str, name: &str, desc: &str, recv: &str, args: &[String]| {
            format!(
                r#"{{"kind": "call", "class": "{cls}", "name": "{name}", "descriptor": "{desc}", "receiver": {recv}, "args": [{}]}}"#,
                args.join(", ")
            )
        };
        let int = |v: i64| format!(r#"{{"t": "int", "v": {v}}}"#);
        // A void call: the root of an out-param fold, which no probe can read.
        let void_call = call("Ljava/lang/System;", "gc", "()V", "null", &[]);
        // (set, records): every record names its expected status in its `at`.
        let overhaul = vec![
            fold(
                1,
                &call("Lov/Mix;", "hashMod", "(I)I", "null", &[int(12345)]),
                &int(-75),
            ),
            fold(
                2,
                &call("Lov/Mix;", "hashMod", "(I)I", "null", &[int(12345)]),
                &int(-76),
            ),
            fold(
                3,
                r#"{"kind": "static-element", "field": {"class": "Lov/Tables;", "name": "KEY", "descriptor": "[I"}, "indices": [2]}"#,
                &int(7),
            ),
            fold(
                4,
                &call(
                    "Ljava/lang/String;",
                    "toUpperCase",
                    "()Ljava/lang/String;",
                    &s("title"),
                    &[],
                ),
                &s("TITLE"),
            ),
            fold(
                5,
                &call(
                    "Lov/Xor;",
                    "dec",
                    "(Ljava/lang/String;I)Ljava/lang/String;",
                    "null",
                    &[s(r"\u0012\u001f\u0016\u0016\u0015"), int(122)],
                ),
                &s("hello"),
            ),
            fold(
                6,
                &call(
                    "Ljava/util/Objects;",
                    "requireNonNullElse",
                    "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    "null",
                    &[
                        r#"{"t": "unknown", "type": "Ljava/lang/Object;"}"#.to_string(),
                        s("fallback"),
                    ],
                ),
                &s("fallback"),
            ),
            fold(
                7,
                &call("Ljava/lang/System;", "nanoTime", "()J", "null", &[]),
                r#"{"t": "long", "v": "0"}"#,
            ),
            fold(8, &call("Lov/Nope;", "f", "()I", "null", &[]), &int(0)),
            fold(9, r#"{"kind": "other"}"#, &int(0)),
            fold(10, &void_call, &int(0)),
        ];
        let opaque = vec![
            fold(
                1,
                r#"{"kind": "singleton-field", "holder": {"class": "Lop/Sbox;", "name": "INSTANCE", "descriptor": "Lop/Sbox;"}, "field": {"class": "Lop/Sbox;", "name": "t", "descriptor": "[[I"}}"#,
                r#"{"t": "[[I", "v": [{"t": "[I", "v": [7, 11, 13, 17]}, {"t": "[I", "v": [19, 23, 29, 31]}]}"#,
            ),
            fold(
                2,
                &call(
                    "Landroid/text/TextUtils;",
                    "getTrimmedLength",
                    "(Ljava/lang/CharSequence;)I",
                    "null",
                    &[s("  ab ")],
                ),
                &int(2),
            ),
            fold(
                3,
                &call("Lop/Guarded;", "use2", "()Ljava/lang/String;", "null", &[]),
                &s("decoded"),
            ),
            // AOSP's four-argument indexOf reads a String through getChars(start, end, ..),
            // which throws past the string's end before any character is compared; a fold to
            // the first match is different.
            fold(
                4,
                &call(
                    "Landroid/text/TextUtils;",
                    "indexOf",
                    "(Ljava/lang/CharSequence;CII)I",
                    "null",
                    &[
                        s("abc"),
                        r#"{"t": "char", "v": 97}"#.to_string(),
                        int(0),
                        int(10),
                    ],
                ),
                &int(0),
            ),
            fold(
                5,
                &call(
                    "Landroid/text/TextUtils;",
                    "indexOf",
                    "(Ljava/lang/CharSequence;CII)I",
                    "null",
                    &[
                        s("abcabc"),
                        r#"{"t": "char", "v": 99}"#.to_string(),
                        int(3),
                        int(6),
                    ],
                ),
                &int(5),
            ),
        ];
        let seedpool = vec![fold(
            1,
            &call(
                "Lpool/Fog;",
                "s",
                "(J)Ljava/lang/String;",
                "null",
                &[r#"{"t": "long", "v": "3325345372548767886"}"#.to_string()],
            ),
            &s("ro.kernel.qemu"),
        )];
        let scratch_set = vec![fold(
            1,
            &call(
                "Lobf/Codec;",
                "decode",
                "(Ljava/lang/String;)[B",
                "null",
                &[s("4b3379")],
            ),
            r#"{"t": "[B", "v": [75, 51, 121]}"#,
        )];
        let crypto = vec![fold(
            1,
            &call(
                "Lcrypto/fixture/Dec;",
                "a",
                "(Ljava/lang/String;)Ljava/lang/String;",
                "null",
                &[s("Y4VRUCBFiE1+rEvcbTAR3ylYi4fngiHO")],
            ),
            &s("DECRYPTED_BY_PLUGIN"),
        )];
        let started = Instant::now();
        for locale in DeobfLocale::ALL {
            let (mut records, skipped) = deobf_probe_records("ov", &overhaul);
            assert_eq!(
                skipped.len(),
                2,
                "the other root and the void call are not written"
            );
            // javacheck refuses the void call too, when a test writes it anyway.
            records.push(DeobfProbeRecord {
                id: "ov@10".to_string(),
                root: JsonValue::parse(&void_call).unwrap(),
                value: JsonValue::parse(&int(0)).unwrap(),
                assumption: None,
            });
            let report = probe_of(tool, &sets["overhaul"], locale, &records);
            let upper = if locale == DeobfLocale::TrTr {
                Different
            } else {
                Equal
            };
            let want = [
                ("1", Equal),
                ("2", Different),
                ("3", Equal),
                ("4", upper),
                ("5", Equal),
                ("6", Equal),
                ("7", Nondeterministic),
                ("8", Failed),
                ("10", Refused),
            ];
            let want: Vec<(String, DeobfProbeStatus)> =
                want.iter().map(|(a, s)| ((*a).to_string(), *s)).collect();
            assert_eq!(
                statuses(&report),
                want,
                "{}: {}",
                locale.name(),
                report.json.to_pretty()
            );
            let tr = &report.records[3];
            if locale == DeobfLocale::TrTr {
                assert_eq!(
                    tr.diff,
                    ["value: String:T\u{130}TLE | String:TITLE"],
                    "jvm_options reach the probe"
                );
            }
            assert!(
                report.records[8]
                    .reason
                    .as_deref()
                    .unwrap_or("")
                    .contains("void"),
                "{}",
                report.json.to_pretty()
            );
            // Every status but equal is a problem, the nondeterministic clock fold included.
            let problems: Vec<&str> = report
                .problems()
                .iter()
                .map(|r| r.id.rsplit('@').next().unwrap())
                .collect();
            let mut want_problems = vec!["2", "7", "8", "10"];
            if locale == DeobfLocale::TrTr {
                want_problems.insert(1, "4");
            }
            assert_eq!(problems, want_problems, "{}", locale.name());
            assert_eq!(
                report.json.get("jvm_options").unwrap().to_json(),
                JsonValue::strs(locale.jvm_options()).to_json()
            );
            for (set, recs) in [
                ("opaque", &opaque),
                ("seedpool", &seedpool),
                ("scratch", &scratch_set),
                ("crypto", &crypto),
            ] {
                let (records, skipped) = deobf_probe_records(set, recs);
                assert!(skipped.is_empty());
                let report = probe_of(tool, &sets[set], locale, &records);
                // Only the fold past the end of the string is different.
                let want: Vec<(String, DeobfProbeStatus)> = (1..=recs.len())
                    .map(|at| {
                        let status = if set == "opaque" && at == 4 {
                            Different
                        } else {
                            Equal
                        };
                        (at.to_string(), status)
                    })
                    .collect();
                assert_eq!(
                    statuses(&report),
                    want,
                    "{set} {}: {}",
                    locale.name(),
                    report.json.to_pretty()
                );
                if set == "opaque" {
                    let threw = report.records[3]
                        .original
                        .as_ref()
                        .map(JsonValue::to_json)
                        .unwrap_or_default();
                    assert!(
                        threw.contains("threw")
                            && threw.contains("StringIndexOutOfBoundsException"),
                        "{threw}"
                    );
                }
            }
        }
        // Without the stubs the stub-dependent records cannot run.
        let (records, _) = deobf_probe_records("opaque", &opaque);
        let input = DeobfProbeInput {
            classes: vec![sets["opaque"].classes.clone()],
            stubs: Vec::new(),
            jvm_options: DeobfLocale::EnUs.jvm_options(),
            deadline_ms: None,
            records: &records,
        };
        let report = deobf_probe(tool, &input, Duration::from_secs(600)).unwrap();
        assert_eq!(
            statuses(&report)[1].1,
            Failed,
            "{}",
            report.json.to_pretty()
        );
        println!(
            "probe: {} records per locale over five sets and the run without stubs in {:.1} s",
            overhaul.len() + opaque.len() + seedpool.len() + scratch_set.len() + crypto.len(),
            started.elapsed().as_secs_f64()
        );
    }

    #[test]
    fn probe_restarts_its_child_after_a_record_that_never_returns() {
        let Some(tool) = javacheck_or_skip("probe_restarts_its_child") else {
            return;
        };
        let scratch = ScratchDir::new("deobf-probe-hang");
        let classes = scratch.join("classes");
        javac_plain(
            tool.jdk(),
            &[],
            &[write(
                &scratch.join("src/h/Hang.java"),
                "package h;\n\npublic class Hang {\n    static volatile boolean stop;\n\n    static int forever() {\n        while (!stop) {\n            Thread.onSpinWait();\n        }\n        return 0;\n    }\n\n    static int one() {\n        return 1;\n    }\n}\n",
            )],
            &classes,
        );
        let call = |name: &str| {
            format!(
                r#"{{"kind": "call", "class": "Lh/Hang;", "name": "{name}", "descriptor": "()I", "receiver": null, "args": []}}"#
            )
        };
        let records = [
            fold(1, &call("forever"), r#"{"t": "int", "v": 0}"#),
            fold(2, &call("one"), r#"{"t": "int", "v": 1}"#),
        ];
        let (records, _) = deobf_probe_records("h", &records);
        let input = DeobfProbeInput {
            classes: vec![classes],
            stubs: Vec::new(),
            jvm_options: DeobfLocale::EnUs.jvm_options(),
            deadline_ms: Some(500),
            records: &records,
        };
        let report = deobf_probe(tool, &input, Duration::from_secs(300)).unwrap();
        assert_eq!(
            statuses(&report),
            [("1".to_string(), Failed), ("2".to_string(), Equal)],
            "{}",
            report.json.to_pretty()
        );
        assert!(
            report.records[0]
                .reason
                .as_deref()
                .unwrap_or("")
                .contains("deadline_ms 500")
        );
        assert_eq!(num(&report.json, &["child", "starts"]), 2);
        assert_eq!(num(&report.json, &["child", "restarts"]), 1);
    }

    #[test]
    fn probe_and_exec_refuse_jvm_options_outside_the_rule() {
        let Some(tool) = javacheck_or_skip("probe_and_exec_refuse_jvm_options_outside_the_rule")
        else {
            return;
        };
        // Each of these ended the VM before the child ran, put classes ahead of every loader or
        // overrode a fixed flag, and probe ran every record as failed instead of refusing it.
        let records: Vec<DeobfProbeRecord> = Vec::new();
        let missing = PathBuf::from("/nonexistent-classes");
        for bad in [
            "-Xinternalversion",
            "-XX:VMOptionsFile=/nonexistent",
            "-Xbootclasspath/a:/nonexistent",
            "-XX:hashCode=0",
            "-XX:+ShowCodeDetailsInExceptionMessages",
            "-Djava.system.class.loader=no.Such",
            "-Djava.security.manager=allow",
        ] {
            let input = DeobfProbeInput {
                classes: vec![missing.clone()],
                stubs: Vec::new(),
                jvm_options: vec![bad.to_string()],
                deadline_ms: None,
                records: &records,
            };
            let e = deobf_probe(tool, &input, Duration::from_secs(300)).unwrap_err();
            assert!(e.contains("jvm_options"), "probe {bad}: {e}");
            let opts = DeobfExecOptions {
                variant: "jvm-options".to_string(),
                jvm_options: vec![bad.to_string()],
                ..DeobfExecOptions::default()
            };
            let set = DeobfExecSet {
                name: "none".to_string(),
                original: vec![missing.clone()],
                ..DeobfExecSet::default()
            };
            let e = deobf_exec(tool, &opts, &[set], Duration::from_secs(300)).unwrap_err();
            assert!(e.contains("jvm_options"), "exec {bad}: {e}");
        }
    }

    fn write(path: &Path, text: &str) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        path.to_path_buf()
    }

    fn javac_plain(jdk: &Jdk, cp: &[PathBuf], sources: &[PathBuf], out: &Path) {
        javac(jdk, &DeobfSet::new("none").javac_args(), cp, sources, out)
            .unwrap_or_else(|e| panic!("{e}"));
    }

    fn set_of<'a>(result: &'a JsonValue, name: &str) -> &'a JsonValue {
        result
            .get("sets")
            .unwrap()
            .items()
            .iter()
            .find(|s| s.get("name").and_then(JsonValue::as_string).as_deref() == Some(name))
            .unwrap()
    }

    fn subject_classes(set: &JsonValue) -> BTreeSet<String> {
        set.get("subjects")
            .unwrap()
            .items()
            .iter()
            .filter_map(|s| s.get("class").and_then(JsonValue::as_string))
            .collect()
    }

    #[test]
    fn exec_gives_the_stubs_to_every_loader_and_never_makes_them_subjects() {
        let Some(tool) = javacheck_or_skip("exec_gives_the_stubs_to_every_loader") else {
            return;
        };
        let jdk = tool.jdk();
        let scratch = ScratchDir::new("deobf-stubs");
        let stubs = scratch.join("stubs");
        javac_plain(
            jdk,
            &[],
            &DeobfSet::new("opaque").stub_sources(DeobfStubs::Aosp),
            &stubs,
        );
        let src = [
            write(
                &scratch.join("src/p/Tinted.java"),
                "package p;\n\npublic class Tinted extends android.graphics.Color {\n    public static int shade(int c) {\n        return blue(c) + 1;\n    }\n}\n",
            ),
            write(
                &scratch.join("src/p/Use.java"),
                "package p;\n\npublic class Use {\n    public static int trimmed(String s) {\n        return android.text.TextUtils.getTrimmedLength(s);\n    }\n}\n",
            ),
        ];
        let original = scratch.join("original");
        javac_plain(jdk, std::slice::from_ref(&stubs), &src, &original);
        let copy = scratch.join("copy");
        copy_tree(&original, &copy).unwrap();
        let opts = DeobfExecOptions {
            variant: "stubs".to_string(),
            jvm_options: DeobfLocale::EnUs.jvm_options(),
            ..DeobfExecOptions::default()
        };
        let with = DeobfExecSet {
            name: "with".to_string(),
            original: vec![original.clone()],
            recompiled: vec![copy.clone()],
            stubs: vec![stubs.clone()],
            ..DeobfExecSet::default()
        };
        let without = DeobfExecSet {
            name: "without".to_string(),
            stubs: Vec::new(),
            ..with.clone()
        };
        let result = deobf_exec(tool, &opts, &[with, without], Duration::from_secs(600)).unwrap();
        let w = set_of(&result, "with");
        assert_eq!(num(w, &["counts", "differences"]), 0, "{}", w.to_pretty());
        assert!(w.get("class_errors").unwrap().items().is_empty());
        assert_eq!(
            subject_classes(w),
            BTreeSet::from(["p.Tinted".to_string(), "p.Use".to_string()]),
            "the stubs are never subjects"
        );
        assert!(
            w.get("r_only_classes").unwrap().items().is_empty(),
            "nor classes of R"
        );
        // O1, O2 and R ran both methods with the stubs: every call executed alike.
        assert!(num(w, &["counts", "executed"]) > 0);
        assert_eq!(
            num(w, &["counts", "executed"]),
            num(w, &["counts", "calls"]),
            "{}",
            w.to_pretty()
        );
        let wo = set_of(&result, "without");
        let errors = wo.get("class_errors").unwrap().items();
        assert!(
            errors
                .iter()
                .any(|e| e.get("class").and_then(JsonValue::as_string).as_deref()
                    == Some("p.Tinted")),
            "without stubs the reflection-only loader cannot load a subclass of a stub: {}",
            wo.to_pretty()
        );
    }

    #[test]
    fn exec_passes_jvm_options_to_the_child() {
        let Some(tool) = javacheck_or_skip("exec_passes_jvm_options_to_the_child") else {
            return;
        };
        let jdk = tool.jdk();
        let scratch = ScratchDir::new("deobf-jvm-options");
        let original = scratch.join("original");
        let recompiled = scratch.join("recompiled");
        let body = |ret: &str| {
            format!(
                "package q;\n\npublic class Env {{\n    public static String lang() {{\n        return {ret};\n    }}\n\n    public static String upper() {{\n        return \"title\".toUpperCase();\n    }}\n}}\n"
            )
        };
        javac_plain(
            jdk,
            &[],
            &[write(
                &scratch.join("o/q/Env.java"),
                &body(
                    "System.getProperty(\"user.language\") + \"/\" + java.nio.charset.Charset.defaultCharset()",
                ),
            )],
            &original,
        );
        javac_plain(
            jdk,
            &[],
            &[write(&scratch.join("r/q/Env.java"), &body("\"tr/UTF-8\""))],
            &recompiled,
        );
        let set = DeobfExecSet {
            name: "env".to_string(),
            original: vec![original],
            recompiled: vec![recompiled],
            ..DeobfExecSet::default()
        };
        for locale in DeobfLocale::ALL {
            let opts = DeobfExecOptions {
                variant: locale.name().to_string(),
                jvm_options: locale.jvm_options(),
                ..DeobfExecOptions::default()
            };
            let result = deobf_exec(
                tool,
                &opts,
                std::slice::from_ref(&set),
                Duration::from_secs(600),
            )
            .unwrap();
            let flags = result.get("child_flags").unwrap().to_json();
            for o in locale.jvm_options() {
                assert!(flags.contains(&o), "{flags}");
            }
            let differences = num(&result, &["totals", "differences"]);
            // tr_TR: lang() is "tr/UTF-8" on both sides and upper() is "TİTLE" on both; en_US:
            // lang() differs.
            let want = u64::from(locale == DeobfLocale::EnUs);
            assert_eq!(
                differences,
                want,
                "{}: {}",
                locale.name(),
                result.to_pretty()
            );
        }
    }

    #[test]
    fn exec_on_identical_copies_of_every_deobf_set_finds_no_difference_in_both_locales() {
        let Some(tool) =
            javacheck_or_skip("exec_on_identical_copies_of_every_deobf_set_finds_no_difference")
        else {
            return;
        };
        let scratch = ScratchDir::new("deobf-exec");
        let started = Instant::now();
        let mut sets = Vec::new();
        for set in deobf_sets() {
            let dir = scratch.join(set.name());
            let compiled = set
                .compile(tool.jdk(), &dir)
                .unwrap_or_else(|e| panic!("{e}"));
            let copy = dir.join("copy");
            copy_tree(&compiled.classes, &copy).unwrap();
            sets.push(DeobfExecSet {
                name: set.name().to_string(),
                original: vec![compiled.classes.clone()],
                recompiled: vec![copy],
                stubs: compiled.stubs(DeobfStubs::Aosp),
                methods: dex_methods(&set.dex(DeobfVariant::Debug)),
                nondeterministic: set.clock_subjects(),
                ..DeobfExecSet::default()
            });
        }
        let compile_s = started.elapsed().as_secs_f64();
        for locale in DeobfLocale::ALL {
            let t = Instant::now();
            let opts = DeobfExecOptions {
                variant: format!("identical-{}", locale.name()),
                jvm_options: locale.jvm_options(),
                ..DeobfExecOptions::default()
            };
            let result = deobf_exec(tool, &opts, &sets, Duration::from_secs(1800))
                .unwrap_or_else(|e| panic!("{e}"));
            println!(
                "{}: {:12} {:>8} {:>8} {:>8} {:>6} {:>6} {:>8}",
                locale.name(),
                "set",
                "subjects",
                "callable",
                "executed",
                "nondet",
                "diverg",
                "coverage"
            );
            for set in result.get("sets").unwrap().items() {
                let name = set.get("name").and_then(JsonValue::as_string).unwrap();
                assert!(set.get("error").is_none(), "{name}: {}", set.to_pretty());
                assert_eq!(
                    num(set, &["counts", "differences"]),
                    0,
                    "{name} {}: {}",
                    locale.name(),
                    set.get("differences").unwrap().to_pretty()
                );
                assert!(
                    set.get("class_errors").unwrap().items().is_empty(),
                    "{name}: {}",
                    set.to_pretty()
                );
                assert!(
                    subject_classes(set)
                        .iter()
                        .all(|c| !c.starts_with("android.")),
                    "{name}: a stub became a subject"
                );
                assert!(num(set, &["counts", "executed"]) > 0, "{name}");
                println!(
                    "{}: {name:12} {:>8} {:>8} {:>8} {:>6} {:>6} {:>4}/{:<4}",
                    locale.name(),
                    num(set, &["counts", "subjects"]),
                    num(set, &["counts", "callable"]),
                    num(set, &["counts", "executed"]),
                    num(set, &["counts", "nondeterministic"]),
                    num(set, &["counts", "original_diverges"]),
                    num(set, &["counts", "coverage_executed"]),
                    num(set, &["counts", "coverage_callable"]),
                );
            }
            assert_eq!(num(&result, &["totals", "differences"]), 0);
            assert!(!result.get("budget_exhausted").unwrap().as_bool().unwrap());
            println!(
                "{}: {} calls, {} executed, {} nondeterministic, {} original-diverges, {} restarts, {:.1} s of exec",
                locale.name(),
                num(&result, &["totals", "calls"]),
                num(&result, &["totals", "executed"]),
                num(&result, &["totals", "nondeterministic"]),
                num(&result, &["totals", "original_diverges"]),
                num(&result, &["child", "restarts"]),
                t.elapsed().as_secs_f64()
            );
        }
        println!("javac of the six sets: {compile_s:.1} s");
    }
}
