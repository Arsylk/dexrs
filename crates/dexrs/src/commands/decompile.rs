//! `dexrs decompile`: Java source of one unit or of every unit of an artifact.
//!
//! The artifact's DEX files form one program, joined to a framework class set (the one
//! `dexrs-decompile` embeds by default, a set file with `--framework`, none with
//! `--no-framework`), with its reverse-reference index built; the plan of
//! `docs/DECOMPILE.md` §2 is computed for the whole program (so `--class` pays for it too),
//! and the unit holding `--class`, or every unit in unit order, is decompiled and written
//! to the output; units are decompiled in parallel and written in unit order. Every unit's
//! text is preceded by a `// <path>` line naming the file `export` would write it to,
//! except with `--class`, which writes exactly the file's text.
//!
//! The shared pieces of `decompile` and `export` live here too: building the program
//! ([`with_program`]) and reading the list files of the oracle options
//! ([`read_method_list`], [`read_class_list`]).

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use dexrs_container::Artifact;
use dexrs_decompile::{DecompileOptions, OutputTarget, StrippedKotlinMode, TierCounts, VerifyMode};
use dexrs_model::{ClassId, ClassSet, MethodId, Program, Role};
use dexrs_plugin::{Hooks, JdkOracle, PluginOptions};

use crate::commands::classset::load_class_set;
use crate::jdkhelper::{JdkChoice, JdkHelper};
use crate::{Error, Result};

/// Which framework class set the program joins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FrameworkChoice {
    /// The set `dexrs-decompile` embeds (`android-37.0/android.jar`).
    #[default]
    Embedded,
    /// A class set file, raw or compressed.
    File(PathBuf),
    /// No class set.
    None,
}

/// Options of `dexrs decompile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecompileArgs {
    /// The artifact: a DEX file, a DEX container or a ZIP archive.
    pub path: PathBuf,
    /// Only the unit holding this class, as a descriptor (`Lcom/foo/Bar;`) or a dotted
    /// binary name (`com.foo.Bar`, `com.foo.Bar$Inner`).
    pub class: Option<String>,
    /// The framework class set.
    pub framework: FrameworkChoice,
    /// The enabled plugins and their options (`--plugins`, `-P`), resolved against the
    /// plugins of this build ([`crate::plugins::resolve`]).
    pub plugins: PluginOptions,
    /// `--rename-short`: also rename short and long names (`docs/PLUGINS.md` §6.2).
    pub rename_short: bool,
    /// `--keep-stage-irs`: how many cleaned IRs the plan keeps, 0 for all
    /// (`docs/DEOBF.md` §1.3).
    pub keep_stage_irs: usize,
    /// `--jdk` and `--no-jdk-helper`: the JDK of the JVM helper a run with `string-decrypt`
    /// starts (`docs/DEOBF.md` §3.4).
    pub jdk: JdkChoice,
    /// The readability (tidy) passes of `docs/DECOMPILE.md` §8.1: on by default, off with
    /// `--no-tidy` ([`DecompileOptions::tidy`]).
    pub tidy: bool,
    /// `--target java|kotlin` ([`DecompileOptions::target`], `docs/KOTLIN.md` §1.1).
    pub target: OutputTarget,
    /// `--kotlin-lib <jar>`, repeatable ([`DecompileOptions::kotlin_libraries`]).
    pub kotlin_libraries: Vec<PathBuf>,
    /// `--compose-plain` ([`DecompileOptions::compose_plain`]).
    pub compose_plain: bool,
    /// `--kotlin-stripped[=off|auto|all]` ([`DecompileOptions::kotlin_stripped`]).
    pub kotlin_stripped: StrippedKotlinMode,
    /// `--verify off|report|enforce`, `None` for the target's default
    /// ([`DecompileOptions::verify`]).
    pub verify: Option<VerifyMode>,
    /// `--resolve-resources`: parse `resources.arsc` from an APK/ZIP artifact and annotate
    /// matching 32-bit resource IDs as inline `/* R.<type>.<name> */` comments.
    pub resolve_resources: bool,
}

impl DecompileArgs {
    /// Options for `path`: every unit, the embedded framework class set, no plugin.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            class: None,
            framework: FrameworkChoice::Embedded,
            plugins: PluginOptions::new(),
            rename_short: false,
            keep_stage_irs: 0,
            jdk: JdkChoice::Auto,
            tidy: true,
            target: OutputTarget::Java,
            kotlin_libraries: Vec::new(),
            compose_plain: false,
            kotlin_stripped: StrippedKotlinMode::Off,
            verify: None,
            resolve_resources: false,
        }
    }
}

/// What `decompile` wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecompileSummary {
    /// Units written.
    pub units: usize,
    /// The tiers of the printed methods with code.
    pub tiers: TierCounts,
}

/// Runs `dexrs decompile`.
///
/// # Errors
///
/// The artifact or the class set cannot be read, a DEX file cannot be opened or joined to
/// the program, `--class` names no class of the artifact, or the output cannot be written.
pub fn decompile(args: &DecompileArgs, out: &mut dyn Write) -> Result<DecompileSummary> {
    with_program_sha256(
        &args.path,
        &args.framework,
        false,
        |program, artifact, _| {
            let mut plugins = args.plugins.clone();
            apply_manifest_min_sdk(&mut plugins, artifact);
            let mut opts = DecompileOptions {
                plugins,
                rename_short: args.rename_short,
                keep_stage_irs: args.keep_stage_irs,
                tidy: args.tidy,
                target: args.target,
                kotlin_libraries: args.kotlin_libraries.clone(),
                compose_plain: args.compose_plain,
                kotlin_stripped: args.kotlin_stripped,
                verify: args.verify,
                ..DecompileOptions::default()
            };
            apply_resource_annotations(&mut opts, args.resolve_resources, artifact);
            // The JVM helper, before the plan, when string-decrypt is enabled (docs/DEOBF.md §3.4).
            let helper = start_helper(&opts.plugins, &args.jdk);
            // The hooks of the enabled plugins under their options (already checked when the
            // command line was read; a refusal is still a usage error), with the helper.
            let hooks = with_helper(crate::plugins::hooks(&opts.plugins)?, helper.as_ref());
            let plan = dexrs_decompile::plan(program, &opts, &hooks);
            let units: Vec<dexrs_idioms::UnitId> = match &args.class {
                Some(name) => {
                    let c = find_class(program, name).ok_or_else(|| Error::ClassNotFound {
                        class: name.clone(),
                    })?;
                    vec![plan.unit_of(c).ok_or_else(|| Error::ClassNotFound {
                        class: name.clone(),
                    })?]
                }
                None => plan.unit_ids().collect(),
            };
            let mut summary = DecompileSummary::default();
            dexrs_decompile::decompile_units(program, &plan, &units, &opts, &hooks, |unit| {
                if args.class.is_none() {
                    writeln!(out, "// {}", unit.path)?;
                }
                out.write_all(unit.text.as_bytes())?;
                if args.class.is_none() {
                    writeln!(out)?;
                }
                for m in unit
                    .methods
                    .iter()
                    .filter(|m| m.has_code && m.hidden.is_none())
                {
                    summary.tiers.add(m.tier);
                }
                summary.units += 1;
                Ok::<(), Error>(())
            })?;
            Ok(summary)
        },
    )
}

/// The JVM helper of a run with `plugins` (`docs/DEOBF.md` §3.4): started only when
/// `string-decrypt` is enabled and `jdk` is not [`JdkChoice::Off`]. Its standard error, and
/// the reason a run has none, go to standard error.
pub fn start_helper(plugins: &PluginOptions, jdk: &JdkChoice) -> Option<JdkHelper> {
    crate::jdkhelper::start_for_run(plugins, jdk, &crate::jdkhelper::stderr_log())
}

/// `hooks` with `helper` as their JVM helper.
pub fn with_helper<'h>(mut hooks: Hooks<'h>, helper: Option<&'h JdkHelper>) -> Hooks<'h> {
    hooks.jdk = helper.map(|h| h as &dyn JdkOracle);
    hooks
}

/// Maximum `AndroidManifest.xml` byte size read when probing `minSdkVersion` (4 MiB).
#[cfg(all(feature = "string-decrypt", feature = "server"))]
const MAX_MANIFEST_PROBE_BYTES: u64 = 4 * 1024 * 1024;

/// When `string-decrypt` is enabled and the caller did not explicitly set
/// `-P string-decrypt.min-sdk=...`, probes the artifact's binary `AndroidManifest.xml`
/// for `<uses-sdk android:minSdkVersion>` (`1..=1000`) and updates `plugins` in place.
///
/// Raw `.dex` inputs, archives without `AndroidManifest.xml`, manifests without
/// `<uses-sdk>`, or malformed manifests leave `plugins` unchanged with zero error.
#[cfg(all(feature = "string-decrypt", feature = "server"))]
pub(crate) fn apply_manifest_min_sdk(plugins: &mut PluginOptions, artifact: &Artifact) {
    if !plugins.is_enabled("string-decrypt") || plugins.is_explicit("string-decrypt", "min-sdk") {
        return;
    }
    let Some(sdk) = probe_manifest_min_sdk(artifact) else {
        return;
    };
    let _ = plugins.set_default(&dexrs_deobf::PLUGIN, "min-sdk", &sdk.to_string());
}

/// No-op when either `string-decrypt` or `server` is disabled at compile time.
#[cfg(not(all(feature = "string-decrypt", feature = "server")))]
pub(crate) fn apply_manifest_min_sdk(_plugins: &mut PluginOptions, _artifact: &Artifact) {}

/// When `--resolve-resources` is passed, parses `resources.arsc` from `artifact` (when
/// present and valid) and attaches sanitized inline Android `R.*` annotations to `opts`.
///
/// Raw `.dex` inputs, archives without `resources.arsc`, or malformed tables leave
/// `opts.resources` as `None` with zero error.
#[cfg(feature = "server")]
pub(crate) fn apply_resource_annotations(
    opts: &mut DecompileOptions,
    enabled: bool,
    artifact: &Artifact,
) {
    if !enabled {
        return;
    }
    opts.resources = dexrs_server::project::resource_annotations_from_artifact(artifact);
}

/// Clean no-op fallback when the `server` Cargo feature (which provides the ARSC parser)
/// is disabled at compile time.
#[cfg(not(feature = "server"))]
pub(crate) fn apply_resource_annotations(
    _opts: &mut DecompileOptions,
    _enabled: bool,
    _artifact: &Artifact,
) {
}

/// Extracts `<uses-sdk android:minSdkVersion>` (within `1..=1000`) from an archive
/// artifact's top-level `AndroidManifest.xml` using a bounded read (`<= 4 MiB`).
///
/// Falls back to reading raw stored binary AXML directly from the entry's Local File Header
/// when `ZipEntry::read_within` fails (e.g., NP-Manager / tampered APKs that stamp bogus
/// compression methods and compressed sizes on uncompressed `AndroidManifest.xml`, which
/// Android's `libziparchive` still reads as stored).
#[cfg(all(feature = "string-decrypt", feature = "server"))]
fn probe_manifest_min_sdk(artifact: &Artifact) -> Option<u32> {
    let zip = artifact.zip()?;
    let entry = zip.find(b"AndroidManifest.xml").ok()??;
    let mut budget = MAX_MANIFEST_PROBE_BYTES;
    let data = match entry.read_within(&mut budget) {
        Ok(data) => data,
        Err(_) => std::borrow::Cow::Borrowed(fallback_stored_axml(
            artifact.bytes(),
            zip.central_directory().start,
            &entry,
        )?),
    };
    let manifest = dexrs_server::axml::parse_axml(&data).ok()?;
    manifest.min_sdk.filter(|sdk| (1..=1000).contains(sdk))
}

/// Bounded fallback for tampered APKs (such as NP-Manager samples) whose `AndroidManifest.xml`
/// entry declares a bogus compression method or compressed size while storing raw uncompressed
/// binary AXML (`RES_XML_TYPE` = `0x03 0x00 0x08 0x00`) immediately after its Local File Header.
#[cfg(all(feature = "string-decrypt", feature = "server"))]
fn fallback_stored_axml<'a>(
    bytes: &'a [u8],
    cd_offset: u64,
    entry: &dexrs_container::ZipEntry<'a>,
) -> Option<&'a [u8]> {
    const LOCAL_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
    const LOCAL_HEADER_LEN: usize = 30;
    const AXML_HEADER_PREFIX: [u8; 4] = [0x03, 0x00, 0x08, 0x00];

    let uncompressed = entry.uncompressed_size();
    if !(8..=MAX_MANIFEST_PROBE_BYTES).contains(&uncompressed) {
        return None;
    }
    let uncompressed_len = usize::try_from(uncompressed).ok()?;
    let lfh_off = usize::try_from(entry.local_header_offset()).ok()?;
    let lfh_end = lfh_off.checked_add(LOCAL_HEADER_LEN)?;
    let lfh = bytes.get(lfh_off..lfh_end)?;
    if !lfh.starts_with(&LOCAL_HEADER_SIG) {
        return None;
    }
    let name_len = usize::from(u16::from_le_bytes([*lfh.get(26)?, *lfh.get(27)?]));
    let extra_len = usize::from(u16::from_le_bytes([*lfh.get(28)?, *lfh.get(29)?]));
    let data_off = lfh_end.checked_add(name_len)?.checked_add(extra_len)?;
    let data_end = data_off.checked_add(uncompressed_len)?;
    if u64::try_from(data_end).ok()? > cd_offset {
        return None;
    }
    let raw = bytes.get(data_off..data_end)?;
    if raw.len() >= 8 && raw.starts_with(&AXML_HEADER_PREFIX) {
        Some(raw)
    } else {
        None
    }
}

/// Builds the program of the artifact at `path` joined to `framework`, with its
/// reverse-reference index, and runs `f` on it.
///
/// # Errors
///
/// The artifact or the class set cannot be read, or a DEX file cannot be opened or joined;
/// otherwise what `f` returns.
pub fn with_program<T>(
    path: &Path,
    framework: &FrameworkChoice,
    f: impl FnOnce(&Program<'_>) -> Result<T>,
) -> Result<T> {
    with_program_sha256(path, framework, false, |program, _, _| f(program))
}

/// Like [`with_program`], also passing the opened [`Artifact`] and the artifact's lowercase
/// hex SHA-256 when `compute_sha256` is true (skipped otherwise, so non-`--nav` runs do not
/// hash the input).
pub(crate) fn with_program_sha256<T>(
    path: &Path,
    framework: &FrameworkChoice,
    compute_sha256: bool,
    f: impl FnOnce(&Program<'_>, &Artifact, Option<String>) -> Result<T>,
) -> Result<T> {
    let set: Option<ClassSet> =
        match framework {
            FrameworkChoice::Embedded => Some(dexrs_decompile::embedded_framework().map_err(
                |e| Error::ClassSetInput {
                    input: "the embedded framework class set".to_owned(),
                    reason: e.to_string(),
                },
            )?),
            FrameworkChoice::File(p) => Some(load_class_set(p)?),
            FrameworkChoice::None => None,
        };
    let artifact = Artifact::open(path)?;
    let sha256 = compute_sha256.then(|| artifact.sha256_hex());
    let entries = artifact.dex_entries()?;
    let mut program = Program::new();
    let model_error = |label: String, source: dexrs_model::Error| Error::ClassSet {
        path: label,
        source,
    };
    if let Some(set) = &set {
        program
            .set_framework(set)
            .map_err(|e| model_error(path.display().to_string(), e))?;
    }
    for entry in &entries {
        let label = entry.to_string();
        let dex = entry.open().map_err(Error::Open)?;
        program
            .add_dex_with(&label, dex, Role::Primary, entry.is_art_loadable())
            .map_err(|e| model_error(label.clone(), e))?;
    }
    program
        .finish()
        .map_err(|e| model_error(path.display().to_string(), e))?;
    program.build_xrefs();
    f(&program, &artifact, sha256)
}

/// The class a descriptor (`Lcom/foo/Bar;`) or dotted binary name (`com.foo.Bar$In`)
/// names, when the program defines it.
pub fn find_class(program: &Program<'_>, name: &str) -> Option<ClassId> {
    let desc = if name.starts_with('L') && name.ends_with(';') {
        name.to_owned()
    } else {
        format!("L{};", name.replace('.', "/"))
    };
    let ty = program.symbols().lookup_type(&desc)?;
    program.class_id(ty)
}

/// The lines of a list file: blank lines and lines starting with `#` are left out, the
/// others trimmed.
fn list_lines(path: &Path) -> Result<Vec<(usize, String)>> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::ClassSetInput {
        input: path.display().to_string(),
        reason: e.to_string(),
    })?;
    Ok(text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim().to_owned()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .collect())
}

/// Reads a `--force-fallback` file: one method per line as its descriptor
/// (`Lcom/foo/Bar;->name(I)V`).
///
/// # Errors
///
/// The file cannot be read, or a line names no method of the program.
pub fn read_method_list(program: &Program<'_>, path: &Path) -> Result<BTreeSet<MethodId>> {
    let mut out = BTreeSet::new();
    for (line, text) in list_lines(path)? {
        let m =
            program
                .symbols()
                .lookup_method_desc(&text)
                .ok_or_else(|| Error::ClassSetInput {
                    input: path.display().to_string(),
                    reason: format!("line {line}: no method {text}"),
                })?;
        out.insert(m);
    }
    Ok(out)
}

/// Reads an `--erase-class` or `--qualify-all` file: one class per line as a descriptor
/// or dotted binary name.
///
/// # Errors
///
/// The file cannot be read, or a line names no class of the program.
pub fn read_class_list(program: &Program<'_>, path: &Path) -> Result<BTreeSet<ClassId>> {
    let mut out = BTreeSet::new();
    for (line, text) in list_lines(path)? {
        let c = find_class(program, &text).ok_or_else(|| Error::ClassSetInput {
            input: path.display().to_string(),
            reason: format!("line {line}: no class {text}"),
        })?;
        out.insert(c);
    }
    Ok(out)
}
