//! `dexrs eval`: interactive fuel-bounded sandbox evaluation of a single DEX method
//! (`docs/VM.md` §2–§3).
//!
//! Opens the artifact's DEX files joined to the embedded Android framework class set, builds a
//! lightweight read-only [`dexrs_plugin::EvalApkContext`] (for `assets/`, plus `AndroidManifest.xml` and
//! `resources.arsc` when the `server` feature is enabled), lazily starts the Protocol v2 JVM
//! helper on first stateful JDK call unless `--no-jdk-helper` is set, and runs
//! `dexrs_vm::eval_sandbox`.

#[cfg(feature = "vm")]
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;

use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{
    EvalCallerOverride, EvalMock, EvalResponse, EvalStatus, MemberRef, WireArray, WireValue,
    is_reference_descriptor, is_type_descriptor,
};

#[cfg(feature = "vm")]
use crate::commands::render::Safe;
use crate::jdkhelper::JdkChoice;
use crate::{Error, Result};

/// Default fuel budget for `dexrs eval`.
pub const DEFAULT_FUEL: u64 = 500_000;

/// Maximum fuel budget allowed for `dexrs eval`.
pub const MAX_FUEL: u64 = 10_000_000;

/// Default call-stack depth limit for `dexrs eval`.
pub const DEFAULT_DEPTH: usize = 16;

/// Maximum call-stack depth limit allowed for `dexrs eval`.
pub const MAX_DEPTH: usize = 64;

/// Maximum decoded byte length accepted for CLI `bytes:hex:` / `bytes:b64:` literals (4 MiB).
pub const MAX_CLI_BYTES: usize = 4 * 1024 * 1024;

/// Maximum element count accepted for CLI `ints:` literals (1 Mi elements).
pub const MAX_CLI_INTS: usize = 1_048_576;

/// Options of `dexrs eval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalArgs {
    /// Input artifact: a DEX file, DEX container, or ZIP/APK archive.
    pub path: PathBuf,
    /// Full DEX method reference (`La/b;->foo(I)Ljava/lang/String;`).
    pub method: Option<String>,
    /// Alternative target lookup: class descriptor (`La/b;`) or dotted name (`a.b`).
    pub class: Option<String>,
    /// Alternative target lookup: method name.
    pub name: Option<String>,
    /// Alternative target lookup: optional method prototype descriptor (`(I)Ljava/lang/String;`).
    pub sig: Option<String>,
    /// Raw `--arg` values in declaration order (receiver first for instance methods).
    pub args: Vec<String>,
    /// Parsed `--mock` member stubs.
    pub mocks: Vec<EvalMock>,
    /// Fuel budget (default [`DEFAULT_FUEL`], capped at [`MAX_FUEL`]).
    pub fuel: u64,
    /// Call-stack depth limit (default [`DEFAULT_DEPTH`], capped at [`MAX_DEPTH`]).
    pub depth: usize,
    /// Include call trace entries in the output (`--trace`).
    pub trace: bool,
    /// Emit JSON matching [`EvalResponse`] (`--json`).
    pub json: bool,
    /// JVM helper selection (`--jdk <path>` or `--no-jdk-helper`).
    pub jdk: JdkChoice,
    /// Optional Android API minimum level for the JVM helper (`--min-sdk <N>`).
    pub min_sdk: Option<u32>,
    /// Optional synthetic caller frame (`--caller <cls:method[:line]>`).
    pub caller: Option<EvalCallerOverride>,
    /// Accept a DEX file whose header checksum does not match its bytes (`--ignore-checksum`).
    pub ignore_checksum: bool,
}

impl EvalArgs {
    /// Creates default evaluation options for `path` and a full DEX method reference.
    pub fn new(path: impl Into<PathBuf>, method: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            method: Some(method.into()),
            class: None,
            name: None,
            sig: None,
            args: Vec::new(),
            mocks: Vec::new(),
            fuel: DEFAULT_FUEL,
            depth: DEFAULT_DEPTH,
            trace: false,
            json: false,
            jdk: JdkChoice::Auto,
            min_sdk: None,
            caller: None,
            ignore_checksum: false,
        }
    }
}

/// Runs `dexrs eval` and writes either a human-readable summary or JSON (`--json`) to `out`.
///
/// # Errors
///
/// Returns [`Error::Usage`] when the `vm` feature is not compiled in or when arguments fail
/// validation; returns [`Error::Open`], [`Error::ChecksumMismatch`], [`Error::ClassNotFound`],
/// [`Error::ClassSetInput`], or [`Error::Io`] on input/output errors.
#[cfg(feature = "vm")]
pub fn eval(args: &EvalArgs, out: &mut dyn Write) -> Result<EvalResponse> {
    use dexrs_container::Artifact;
    use dexrs_model::{Program, Role};
    use dexrs_plugin::{EvalRequest, JdkSession};

    use crate::jdkhelper::{ApiRange, CLASS_SET_API};

    let set = dexrs_decompile::embedded_framework().map_err(|e| Error::ClassSetInput {
        input: "the embedded framework class set".to_owned(),
        reason: e.to_string(),
    })?;
    let artifact = Artifact::open(&args.path)?;
    let entries = artifact.dex_entries()?;
    let mut program = Program::new();
    let model_error = |label: String, source: dexrs_model::Error| Error::ClassSet {
        path: label,
        source,
    };
    program
        .set_framework(&set)
        .map_err(|e| model_error(args.path.display().to_string(), e))?;
    for entry in &entries {
        let label = entry.to_string();
        let dex = entry.open().map_err(Error::Open)?;
        if !args.ignore_checksum {
            let stored = dex.header().checksum;
            let computed = dex.compute_checksum();
            if stored != computed {
                return Err(Error::ChecksumMismatch {
                    entry: label,
                    stored,
                    computed,
                });
            }
        }
        program
            .add_dex_with(&label, dex, Role::Primary, entry.is_art_loadable())
            .map_err(|e| model_error(label.clone(), e))?;
    }
    program
        .finish()
        .map_err(|e| model_error(args.path.display().to_string(), e))?;
    program.build_xrefs();

    let method = resolve_target_method(&program, args)?;
    let param_types = expected_arg_types(&program, method);
    let mut parsed_args = Vec::with_capacity(args.args.len());
    for (idx, raw) in args.args.iter().enumerate() {
        let expected = param_types.get(idx).map(String::as_str);
        parsed_args.push(parse_arg_value(raw, expected)?);
    }

    let use_jdk = args.jdk != JdkChoice::Off;
    let api_min = args.min_sdk.unwrap_or(CLASS_SET_API);
    let api = ApiRange {
        min: api_min,
        max: CLASS_SET_API.max(api_min),
    };
    let lazy_session = LazyJdkSession::new(args.jdk.clone(), api, args.json);
    let session: Option<&dyn JdkSession> = use_jdk.then_some(&lazy_session as &dyn JdkSession);

    let apk_ctx = ArtifactApkContext::new(&artifact);
    let req = EvalRequest {
        method,
        args: parsed_args,
        mocks: args.mocks.clone(),
        max_fuel: args.fuel.min(MAX_FUEL),
        max_depth: args.depth.clamp(1, MAX_DEPTH),
        use_jdk_helper: use_jdk,
        trace_calls: args.trace,
        caller: args.caller.clone(),
    };

    let lift = |m: dexrs_model::MethodId, fuel: &mut dexrs_ir::Fuel| {
        dexrs_lift::lift_method(&program, m, fuel).ok()
    };
    let resp = dexrs_vm::eval_sandbox(&program, &lift, session, Some(&apk_ctx), &req);

    if args.json {
        writeln!(out, "{}", eval_response_to_json(&resp).to_json())?;
    } else {
        write_human(&resp, out)?;
    }
    Ok(resp)
}

/// Stub when compiled without the `vm` feature (`--no-default-features`).
#[cfg(not(feature = "vm"))]
pub fn eval(_args: &EvalArgs, _out: &mut dyn Write) -> Result<EvalResponse> {
    Err(Error::Usage(
        "the `eval` command requires the `vm` cargo feature".to_owned(),
    ))
}

/// Lazily-initialized Protocol v2 [`dexrs_plugin::JdkSession`] backed by [`crate::jdkhelper::JdkHelper`].
///
/// Pure DEX evaluations never touch this session and pay zero JVM startup cost. On the first
/// `open_session()` call, the helper process is started and cached for subsequent sessions until
/// dropped; a transient startup failure returns an error for that request without poisoning
/// future requests.
#[cfg(feature = "vm")]
pub(crate) struct LazyJdkSession {
    choice: JdkChoice,
    api: crate::jdkhelper::ApiRange,
    quiet: bool,
    helper: std::sync::Mutex<Option<crate::jdkhelper::JdkHelper>>,
}

#[cfg(feature = "vm")]
impl std::fmt::Debug for LazyJdkSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let initialized = self
            .helper
            .try_lock()
            .ok()
            .is_some_and(|guard| guard.is_some());
        f.debug_struct("LazyJdkSession")
            .field("choice", &self.choice)
            .field("api", &self.api)
            .field("quiet", &self.quiet)
            .field("initialized", &initialized)
            .finish()
    }
}

#[cfg(feature = "vm")]
impl LazyJdkSession {
    /// Creates a new uninitialized lazy session for `choice` and `api`.
    #[must_use]
    pub(crate) const fn new(
        choice: JdkChoice,
        api: crate::jdkhelper::ApiRange,
        quiet: bool,
    ) -> Self {
        Self {
            choice,
            api,
            quiet,
            helper: std::sync::Mutex::new(None),
        }
    }

    fn with_helper<T>(
        &self,
        f: impl FnOnce(&crate::jdkhelper::JdkHelper) -> std::result::Result<T, dexrs_plugin::JdkFailure>,
    ) -> std::result::Result<T, dexrs_plugin::JdkFailure> {
        let mut guard = self
            .helper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.is_none() {
            let log = if self.quiet {
                crate::jdkhelper::quiet_log()
            } else {
                crate::jdkhelper::stderr_log()
            };
            match crate::jdkhelper::start_helper(&self.choice, self.api, &log) {
                Ok(helper) => {
                    *guard = Some(helper);
                }
                Err(e) => {
                    let msg = e.to_string();
                    log(&format!("no JVM helper ({msg})"));
                    return Err(dexrs_plugin::JdkFailure::new(msg));
                }
            }
        }
        let Some(helper) = guard.as_ref() else {
            return Err(dexrs_plugin::JdkFailure::new("JVM helper unavailable"));
        };
        f(helper)
    }
}

#[cfg(feature = "vm")]
impl dexrs_plugin::JdkSession for LazyJdkSession {
    fn open_session(&self) -> std::result::Result<u64, dexrs_plugin::JdkFailure> {
        self.with_helper(dexrs_plugin::JdkSession::open_session)
    }

    fn call(
        &self,
        session: u64,
        req: &dexrs_plugin::SessionCall,
    ) -> std::result::Result<dexrs_plugin::SessionReply, dexrs_plugin::JdkFailure> {
        self.with_helper(|helper| helper.call(session, req))
    }

    fn close_session(&self, session: u64) -> std::result::Result<(), dexrs_plugin::JdkFailure> {
        let guard = self
            .helper
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match guard.as_ref() {
            Some(helper) => helper.close_session(session),
            None => Ok(()),
        }
    }
}

/// Maximum bytes read from a single APK `assets/` entry (4 MiB).
#[cfg(feature = "vm")]
const MAX_ASSET_BYTES: u64 = 4 * 1024 * 1024;

/// Lightweight read-only [`dexrs_plugin::EvalApkContext`] backed directly by a
/// [`dexrs_container::Artifact`].
#[cfg(feature = "vm")]
struct ArtifactApkContext<'a> {
    artifact: &'a dexrs_container::Artifact,
    package_name: Option<String>,
    version_code: Option<i64>,
    #[cfg(feature = "server")]
    resources: Option<dexrs_server::ResourceTable>,
}

#[cfg(feature = "vm")]
impl<'a> ArtifactApkContext<'a> {
    fn new(artifact: &'a dexrs_container::Artifact) -> Self {
        #[cfg(feature = "server")]
        {
            let manifest = dexrs_server::parse_manifest_from_artifact(artifact)
                .and_then(std::result::Result::ok);
            let package_name = manifest
                .as_ref()
                .and_then(|m| (!m.package.is_empty()).then(|| m.package.to_string()));
            let version_code = manifest.as_ref().and_then(|m| m.version_code);
            let resources = dexrs_server::parse_resources_from_artifact(artifact)
                .and_then(std::result::Result::ok);
            Self {
                artifact,
                package_name,
                version_code,
                resources,
            }
        }
        #[cfg(not(feature = "server"))]
        {
            Self {
                artifact,
                package_name: None,
                version_code: None,
            }
        }
    }
}

#[cfg(feature = "vm")]
impl dexrs_plugin::EvalApkContext for ArtifactApkContext<'_> {
    fn package_name(&self) -> Option<&str> {
        self.package_name.as_deref()
    }

    fn version_code(&self) -> Option<i64> {
        self.version_code
    }

    fn string_resource(&self, res_id: u32) -> Option<String> {
        #[cfg(feature = "server")]
        {
            self.resources
                .as_ref()?
                .get(res_id)
                .and_then(|entry| entry.value.as_deref())
                .map(str::to_owned)
        }
        #[cfg(not(feature = "server"))]
        {
            let _ = res_id;
            None
        }
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let rel = sanitize_asset_rel_path(path)?;
        let full = format!("assets/{rel}");
        let zip = self.artifact.zip()?;
        let entry = zip.find(full.as_bytes()).ok()??;
        if entry.is_dir() || entry.uncompressed_size() > MAX_ASSET_BYTES {
            return None;
        }
        let mut budget = MAX_ASSET_BYTES;
        let data = entry.read_within(&mut budget).ok()?;
        Some(data.into_owned())
    }
}

/// Validates an APK `assets/` relative path, rejecting drive prefixes (`C:secret`), traversal
/// (`..`), `.`, empty segments, leading slashes, backslashes, NUL bytes, and any non-`Normal`
/// path component.
#[cfg(any(feature = "vm", test))]
fn sanitize_asset_rel_path(path: &str) -> Option<&str> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path.contains('\0')
        || (path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && path.as_bytes().get(1) == Some(&b':'))
        || path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return None;
    }
    let mut has_any = false;
    for comp in std::path::Path::new(path).components() {
        match comp {
            std::path::Component::Normal(_) => has_any = true,
            _ => return None,
        }
    }
    has_any.then_some(path)
}

#[cfg(feature = "vm")]
fn resolve_target_method(
    program: &dexrs_model::Program<'_>,
    args: &EvalArgs,
) -> Result<dexrs_model::MethodId> {
    if let Some(method_ref) = &args.method {
        let desc = method_ref.trim();
        if desc.is_empty() {
            return Err(Error::Usage(
                "--method needs a non-empty DEX method reference".to_owned(),
            ));
        }
        let mid =
            program
                .symbols()
                .lookup_method_desc(desc)
                .ok_or_else(|| Error::ClassSetInput {
                    input: args.path.display().to_string(),
                    reason: format!("method {desc} not found"),
                })?;
        if program.method_def(mid).is_none() {
            return Err(Error::ClassSetInput {
                input: args.path.display().to_string(),
                reason: format!("method {desc} is not defined in DEX"),
            });
        }
        return Ok(mid);
    }
    let Some(class_name) = args.class.as_deref().map(str::trim) else {
        return Err(Error::Usage(
            "eval needs --method <ref> or --class <name> --name <method>".to_owned(),
        ));
    };
    let Some(method_name) = args.name.as_deref().map(str::trim) else {
        return Err(Error::Usage(
            "eval with --class also needs --name <method>".to_owned(),
        ));
    };
    let cid = crate::commands::decompile::find_class(program, class_name).ok_or_else(|| {
        Error::ClassNotFound {
            class: class_name.to_owned(),
        }
    })?;
    let cd = program.class_by_id(cid);
    let syms = program.symbols();
    let want_sig = args.sig.as_deref().map(str::trim);
    let mut matches: Vec<(dexrs_model::MethodId, String)> = Vec::new();
    for md in &cd.methods {
        let Some(ms) = syms.get_method(md.id) else {
            continue;
        };
        if syms.get_string(ms.name) != Some(method_name) {
            continue;
        }
        let proto = syms.proto_descriptor(ms.proto);
        if let Some(sig) = want_sig {
            if proto != sig {
                continue;
            }
        }
        matches.push((md.id, proto));
    }
    match matches.as_slice() {
        [] => Err(Error::ClassSetInput {
            input: args.path.display().to_string(),
            reason: format!(
                "method {class_name}->{method_name}{} not found",
                want_sig.unwrap_or("")
            ),
        }),
        [(id, _)] => Ok(*id),
        many => {
            let sigs: Vec<&str> = many.iter().map(|(_, p)| p.as_str()).collect();
            Err(Error::Usage(format!(
                "method `{method_name}` on `{class_name}` is overloaded; specify --sig <proto> \
                 (candidates: {})",
                sigs.join(", ")
            )))
        }
    }
}

#[cfg(feature = "vm")]
fn expected_arg_types(
    program: &dexrs_model::Program<'_>,
    method: dexrs_model::MethodId,
) -> Vec<String> {
    let syms = program.symbols();
    let Some(ms) = syms.get_method(method) else {
        return Vec::new();
    };
    let proto = syms.proto_descriptor(ms.proto);
    let Some((params, _)) = dexrs_ir::split_method_descriptor(&proto) else {
        return Vec::new();
    };
    let is_instance = program
        .method_def(method)
        .and_then(|(cd, idx)| cd.methods.get(idx))
        .is_some_and(|md| !md.access.is_static());
    let mut out = Vec::with_capacity(params.len() + usize::from(is_instance));
    if is_instance {
        out.push(syms.type_desc(ms.class).to_owned());
    }
    out.extend(params.into_iter().map(str::to_owned));
    out
}

/// Pre-validates a CLI `--arg` literal before the target method's parameter descriptors are
/// resolved.
///
/// Explicit typed prefixes (`z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`, `str:`, `bytes:hex:`,
/// `bytes:b64:`, `ints:`, `null:`, `unknown:`) and quoted strings are validated strictly right
/// away; bare literals that depend on the resolved parameter type (such as bare floats `1.5`,
/// bare longs `3000000000`, or bare/single-quoted chars `'A'`) are accepted here if they are valid
/// for at least one primitive type and then strictly checked against `expected_ty` in [`eval`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` has an invalid explicit prefix or cannot be parsed under
/// any supported bare literal type.
pub fn validate_cli_arg(raw: &str) -> Result<()> {
    if raw == "null" || raw.starts_with('"') || has_explicit_arg_prefix(raw) {
        let _ = parse_arg_value(raw, None)?;
        return Ok(());
    }
    for expected in [None, Some("J"), Some("D"), Some("F"), Some("C")] {
        if parse_arg_value(raw, expected).is_ok() {
            return Ok(());
        }
    }
    let _ = parse_arg_value(raw, None)?;
    Ok(())
}

fn has_explicit_arg_prefix(raw: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "null:",
        "unknown:",
        "z:",
        "b:",
        "s:",
        "c:",
        "i:",
        "j:",
        "f:",
        "d:",
        "str:",
        "bytes:hex:",
        "bytes:b64:",
        "ints:",
    ];
    PREFIXES.iter().any(|p| raw.starts_with(p))
}

/// Parses one CLI `--arg` or `--mock` value literal into a [`WireValue`].
///
/// Supported forms:
/// - `null` or `null:<Ldesc;>`
/// - `unknown:<desc>`
/// - `z:true|false`, `b:<i8>`, `s:<i16>`, `c:<char|u16>`, `i:<i32>`, `j:<i64>`, `f:<f32>`, `d:<f64>`
/// - `str:<text>`
/// - `bytes:hex:<hex>`, `bytes:b64:<b64>`
/// - `ints:<1,2,3>`
/// - Bare literals: `true`, `false`, `null`, `"..."`, `<int>` (or `<long>L`)
///
/// # Errors
///
/// Returns [`Error::Usage`] when `raw` does not match any supported literal form.
pub fn parse_arg_value(raw: &str, expected_ty: Option<&str>) -> Result<WireValue> {
    if raw == "null" {
        let ty = expected_ty
            .filter(|t| is_reference_descriptor(t))
            .unwrap_or("Ljava/lang/Object;");
        return Ok(WireValue::Null(ty.into()));
    }
    if let Some(desc) = raw.strip_prefix("null:") {
        if !is_reference_descriptor(desc) {
            return Err(Error::Usage(format!(
                "invalid null type descriptor `{desc}`: expected a reference descriptor (e.g. Ljava/lang/String;)"
            )));
        }
        return Ok(WireValue::Null(desc.into()));
    }
    if let Some(desc) = raw.strip_prefix("unknown:") {
        if !is_type_descriptor(desc, false) {
            return Err(Error::Usage(format!(
                "invalid unknown type descriptor `{desc}`"
            )));
        }
        return Ok(WireValue::Unknown {
            ty: desc.into(),
            receiver: false,
        });
    }
    if let Some(rest) = raw.strip_prefix("z:") {
        return match rest {
            "true" => Ok(WireValue::Boolean(true)),
            "false" => Ok(WireValue::Boolean(false)),
            _ => Err(Error::Usage(format!(
                "invalid boolean `{raw}`: expected `z:true` or `z:false`"
            ))),
        };
    }
    if let Some(rest) = raw.strip_prefix("b:") {
        let v = parse_i8_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid byte `{raw}`: expected signed 8-bit integer"
            ))
        })?;
        return Ok(WireValue::Byte(v));
    }
    if let Some(rest) = raw.strip_prefix("s:") {
        let v = parse_i16_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid short `{raw}`: expected signed 16-bit integer"
            ))
        })?;
        return Ok(WireValue::Short(v));
    }
    if let Some(rest) = raw.strip_prefix("c:") {
        let v = parse_char_literal(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid char `{raw}`: expected a single character or unsigned 16-bit code unit"
            ))
        })?;
        return Ok(WireValue::Char(v));
    }
    if let Some(rest) = raw.strip_prefix("i:") {
        let v = parse_i32_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid int `{raw}`: expected signed 32-bit integer"
            ))
        })?;
        return Ok(WireValue::Int(v));
    }
    if let Some(rest) = raw.strip_prefix("j:") {
        let v = parse_i64_radix(rest).ok_or_else(|| {
            Error::Usage(format!(
                "invalid long `{raw}`: expected signed 64-bit integer"
            ))
        })?;
        return Ok(WireValue::Long(v));
    }
    if let Some(rest) = raw.strip_prefix("f:") {
        let v: f32 = rest
            .parse()
            .map_err(|_| Error::Usage(format!("invalid float `{raw}`")))?;
        return Ok(WireValue::Float(v.to_bits()));
    }
    if let Some(rest) = raw.strip_prefix("d:") {
        let v: f64 = rest
            .parse()
            .map_err(|_| Error::Usage(format!("invalid double `{raw}`")))?;
        return Ok(WireValue::Double(v.to_bits()));
    }
    if let Some(rest) = raw.strip_prefix("str:") {
        return Ok(WireValue::string(rest));
    }
    if let Some(rest) = raw.strip_prefix("bytes:hex:") {
        let stripped = rest
            .strip_prefix("0x")
            .or_else(|| rest.strip_prefix("0X"))
            .unwrap_or(rest);
        if stripped.len() / 2 > MAX_CLI_BYTES {
            return Err(Error::Usage(format!(
                "hex byte array exceeds limit of {MAX_CLI_BYTES} bytes"
            )));
        }
        let bytes = decode_hex(stripped).ok_or_else(|| {
            Error::Usage(format!(
                "invalid hex byte array `{raw}`: expected an even number of hex digits"
            ))
        })?;
        return Ok(WireValue::Array(WireArray::Byte(
            bytes.into_iter().map(|b| b as i8).collect(),
        )));
    }
    if let Some(rest) = raw.strip_prefix("bytes:b64:") {
        let bytes = decode_base64(rest, MAX_CLI_BYTES).map_err(|reason| {
            Error::Usage(format!("invalid base64 byte array `{raw}`: {reason}"))
        })?;
        return Ok(WireValue::Array(WireArray::Byte(
            bytes.into_iter().map(|b| b as i8).collect(),
        )));
    }
    if let Some(rest) = raw.strip_prefix("ints:") {
        let mut out = Vec::new();
        if !rest.is_empty() {
            if rest.bytes().filter(|&b| b == b',').count() >= MAX_CLI_INTS {
                return Err(Error::Usage(format!(
                    "int array exceeds limit of {MAX_CLI_INTS} elements"
                )));
            }
            for item in rest.split(',') {
                if out.len() >= MAX_CLI_INTS {
                    return Err(Error::Usage(format!(
                        "int array exceeds limit of {MAX_CLI_INTS} elements"
                    )));
                }
                let trimmed = item.trim();
                let v = parse_i32_radix(trimmed).ok_or_else(|| {
                    Error::Usage(format!("invalid int array element `{trimmed}` in `{raw}`"))
                })?;
                out.push(v);
            }
        }
        return Ok(WireValue::Array(WireArray::Int(out)));
    }

    // Bare literals.
    if raw == "true" {
        return Ok(WireValue::Boolean(true));
    }
    if raw == "false" {
        return Ok(WireValue::Boolean(false));
    }
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        match JsonValue::parse_compact(raw) {
            Ok(JsonValue::String(units)) => {
                return Ok(WireValue::String(units.into_boxed_slice()));
            }
            _ => {
                return Err(Error::Usage(format!(
                    "invalid quoted string literal `{raw}`"
                )));
            }
        }
    }
    if let Some(num) = raw.strip_suffix(['L', 'l']) {
        if let Some(v) = parse_i64_radix(num) {
            return Ok(WireValue::Long(v));
        }
    }
    match expected_ty {
        Some("J") => {
            if let Some(v) = parse_i64_radix(raw) {
                return Ok(WireValue::Long(v));
            }
        }
        Some("B") => {
            if let Some(v) = parse_i8_radix(raw) {
                return Ok(WireValue::Byte(v));
            }
        }
        Some("S") => {
            if let Some(v) = parse_i16_radix(raw) {
                return Ok(WireValue::Short(v));
            }
        }
        Some("C") => {
            if let Some(v) = parse_char_literal(raw) {
                return Ok(WireValue::Char(v));
            }
        }
        Some("F") => {
            if let Ok(v) = raw.parse::<f32>() {
                return Ok(WireValue::Float(v.to_bits()));
            }
        }
        Some("D") => {
            if let Ok(v) = raw.parse::<f64>() {
                return Ok(WireValue::Double(v.to_bits()));
            }
        }
        _ => {}
    }
    if let Some(v) = parse_i32_radix(raw) {
        return Ok(WireValue::Int(v));
    }

    Err(Error::Usage(format!(
        "cannot parse value `{raw}`: use a bare literal (`true`, `false`, `null`, `\"...\"`, \
         `<int>`) or typed prefix (`z:`, `b:`, `s:`, `c:`, `i:`, `j:`, `f:`, `d:`, `str:`, \
         `bytes:hex:`, `bytes:b64:`, `ints:`)"
    )))
}

/// Parses `--mock <Lcls;->name(desc)ret=<val>>` (or a field mock `<Lcls;->name:type=<val>>`).
///
/// # Errors
///
/// Returns [`Error::Usage`] on malformed member descriptors or values.
pub fn parse_mock_spec(raw: &str) -> Result<EvalMock> {
    let Some((member_str, val_str)) = raw.split_once('=') else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: expected `<Lcls;->name(desc)ret=<val>>`"
        )));
    };
    let Some((class, rest)) = member_str.split_once("->") else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: member must be written `<Lcls;->name(desc)ret>`"
        )));
    };
    let (member, expected_ty) = if let Some(paren) = rest.find('(') {
        let Some((name, desc)) = rest.split_at_checked(paren) else {
            return Err(Error::Usage(format!("invalid --mock `{raw}`")));
        };
        let Some((_, ret)) = desc.rsplit_once(')') else {
            return Err(Error::Usage(format!(
                "invalid --mock `{raw}`: malformed method descriptor `{desc}`"
            )));
        };
        (MemberRef::new(class, name, desc), ret)
    } else if let Some((name, field_ty)) = rest.split_once(':') {
        (MemberRef::new(class, name, field_ty), field_ty)
    } else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: expected method descriptor `(..)ret` or field `:type`"
        )));
    };
    member
        .check()
        .map_err(|e| Error::Usage(format!("invalid --mock `{raw}`: {e}")))?;

    let return_value = if expected_ty == "V" && val_str == "void" {
        WireValue::Null("Ljava/lang/Object;".into())
    } else {
        parse_arg_value(val_str, Some(expected_ty))?
    };
    Ok(EvalMock {
        member,
        return_value,
    })
}

/// Parses `--caller <cls:method[:line]>` into an [`EvalCallerOverride`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when the format or optional line number is invalid.
pub fn parse_caller_spec(raw: &str) -> Result<EvalCallerOverride> {
    let parts: Vec<&str> = raw.split(':').collect();
    let (cls, method, line_number) = match parts.as_slice() {
        [cls, method] => (*cls, *method, -1),
        [cls, method, line] => {
            let n: i32 = line.parse().map_err(|_| {
                Error::Usage(format!(
                    "invalid --caller `{raw}`: line number `{line}` must be an integer"
                ))
            })?;
            if n < -1 {
                return Err(Error::Usage(format!(
                    "invalid --caller `{raw}`: line number `{n}` must be >= -1"
                )));
            }
            (*cls, *method, n)
        }
        _ => {
            return Err(Error::Usage(format!(
                "invalid --caller `{raw}`: expected `<class>:<method>[:<line>]`"
            )));
        }
    };
    if cls.is_empty() || method.is_empty() {
        return Err(Error::Usage(format!(
            "invalid --caller `{raw}`: class and method must be non-empty"
        )));
    }
    let class_name: Box<str> =
        if let Some(inner) = cls.strip_prefix('L').and_then(|s| s.strip_suffix(';')) {
            inner.replace('/', ".").into_boxed_str()
        } else {
            cls.into()
        };
    Ok(EvalCallerOverride {
        class_name,
        method_name: method.into(),
        file_name: None,
        line_number,
    })
}

/// Serializes an [`EvalResponse`] to a [`JsonValue`] matching its field schema.
#[must_use]
pub fn eval_response_to_json(resp: &EvalResponse) -> JsonValue {
    let status = match resp.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };
    let trace = JsonValue::Array(
        resp.trace
            .iter()
            .map(|entry| {
                JsonValue::object([
                    ("depth", JsonValue::int(i64::from(entry.depth))),
                    ("method", JsonValue::str(&entry.method)),
                    ("args_summary", JsonValue::str(&entry.args_summary)),
                    ("outcome", JsonValue::str(&entry.outcome)),
                ])
            })
            .collect(),
    );
    let mutated_statics = JsonValue::Array(
        resp.mutated_statics
            .iter()
            .map(|s| {
                JsonValue::object([
                    ("field", JsonValue::str(&s.field)),
                    ("value", s.value.to_json()),
                ])
            })
            .collect(),
    );
    JsonValue::object([
        ("status", JsonValue::str(status)),
        (
            "value",
            resp.value
                .as_ref()
                .map_or(JsonValue::Null, WireValue::to_json),
        ),
        (
            "threw_class",
            resp.threw_class
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "threw_message",
            resp.threw_message
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("stack_trace", JsonValue::strs(&resp.stack_trace)),
        (
            "refusal",
            resp.refusal
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("trace", trace),
        ("mutated_statics", mutated_statics),
        ("fuel_used", JsonValue::Number(resp.fuel_used.to_string())),
    ])
}

#[cfg(feature = "vm")]
fn write_human(resp: &EvalResponse, out: &mut dyn Write) -> Result<()> {
    let status = match resp.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };
    writeln!(out, "status: {status}")?;
    match resp.status {
        EvalStatus::Returned => {
            if let Some(val) = &resp.value {
                writeln!(out, "value: {}", format_wire_value(val))?;
            }
        }
        EvalStatus::Void => {}
        EvalStatus::Threw => {
            let cls = resp.threw_class.as_deref().unwrap_or("<unknown>");
            if let Some(msg) = &resp.threw_message {
                writeln!(out, "threw: {}: {}", Safe(cls), Safe(msg.as_ref()))?;
            } else {
                writeln!(out, "threw: {}", Safe(cls))?;
            }
            if !resp.stack_trace.is_empty() {
                writeln!(out, "stack_trace:")?;
                for frame in &resp.stack_trace {
                    writeln!(out, "  at {}", Safe(frame.as_ref()))?;
                }
            }
        }
        EvalStatus::Refused => {
            let reason = resp.refusal.as_deref().unwrap_or("refused");
            writeln!(out, "refusal: {}", Safe(reason))?;
        }
    }
    if !resp.mutated_statics.is_empty() {
        writeln!(out, "mutated_statics:")?;
        for s in &resp.mutated_statics {
            writeln!(
                out,
                "  {} = {}",
                Safe(s.field.as_ref()),
                format_wire_value(&s.value)
            )?;
        }
    }
    if !resp.trace.is_empty() {
        writeln!(out, "trace:")?;
        for entry in &resp.trace {
            writeln!(
                out,
                "  [{}] {}({}) {}",
                entry.depth,
                Safe(entry.method.as_ref()),
                Safe(entry.args_summary.as_ref()),
                Safe(entry.outcome.as_ref()),
            )?;
        }
    }
    writeln!(out, "fuel_used: {}", resp.fuel_used)?;
    Ok(())
}

/// Formats a [`WireValue`] for safe human-readable terminal output.
#[cfg(feature = "vm")]
fn format_wire_value(v: &WireValue) -> String {
    match v {
        WireValue::Int(n) => n.to_string(),
        WireValue::Long(n) => format!("{n}L"),
        WireValue::Float(bits) => format!("{}f", f32::from_bits(*bits)),
        WireValue::Double(bits) => format!("{}", f64::from_bits(*bits)),
        WireValue::Boolean(b) => b.to_string(),
        WireValue::Char(u) => match char::from_u32(u32::from(*u)) {
            Some(c) if !c.is_control() => format!("'{c}' (0x{u:04x})"),
            _ => format!("'\\u{u:04x}'"),
        },
        WireValue::Byte(b) => format!("{b} (byte)"),
        WireValue::Short(s) => format!("{s} (short)"),
        WireValue::String(units) => format_utf16_quoted(units),
        WireValue::Class(c) => format!("{}.class", Safe(c.as_ref())),
        WireValue::Null(ty) => format!("null ({})", Safe(ty.as_ref())),
        WireValue::Unknown { ty, .. } => format!("<unknown {}>", Safe(ty.as_ref())),
        WireValue::Array(arr) => format_wire_array(arr),
        WireValue::Object { ty, .. } => format!("<object {}>", Safe(ty.as_ref())),
    }
}

#[cfg(feature = "vm")]
fn format_wire_array(arr: &WireArray) -> String {
    match arr {
        WireArray::Byte(xs) => {
            let mut hex = String::with_capacity(xs.len().saturating_mul(2));
            for &b in xs {
                let _ = write!(hex, "{:02x}", b as u8);
            }
            format!("byte[{}] hex:{hex}", xs.len())
        }
        WireArray::Boolean(xs) => format!("boolean[{}] {xs:?}", xs.len()),
        WireArray::Char(xs) => format!("char[{}] {}", xs.len(), format_utf16_quoted(xs)),
        WireArray::Short(xs) => format!("short[{}] {xs:?}", xs.len()),
        WireArray::Int(xs) => format!("int[{}] {xs:?}", xs.len()),
        WireArray::Long(xs) => format!("long[{}] {xs:?}", xs.len()),
        WireArray::Float(xs) => {
            let vals: Vec<f32> = xs.iter().map(|b| f32::from_bits(*b)).collect();
            format!("float[{}] {vals:?}", xs.len())
        }
        WireArray::Double(xs) => {
            let vals: Vec<f64> = xs.iter().map(|b| f64::from_bits(*b)).collect();
            format!("double[{}] {vals:?}", xs.len())
        }
        WireArray::Ref { ty, items } => {
            let rendered: Vec<String> = items.iter().map(format_wire_value).collect();
            format!(
                "{}[{}] [{}]",
                Safe(ty.as_ref()),
                items.len(),
                rendered.join(", ")
            )
        }
    }
}

#[cfg(feature = "vm")]
fn format_utf16_quoted(units: &[u16]) -> String {
    let mut out = String::with_capacity(units.len() + 2);
    out.push('"');
    for decoded in std::char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok('"') => out.push_str("\\\""),
            Ok('\\') => out.push_str("\\\\"),
            Ok('\n') => out.push_str("\\n"),
            Ok('\r') => out.push_str("\\r"),
            Ok('\t') => out.push_str("\\t"),
            Ok(c) if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            Ok(c) => {
                let _ = write!(out, "{}", Safe(c));
            }
            Err(unpaired) => {
                let _ = write!(out, "\\u{:04x}", unpaired.unpaired_surrogate());
            }
        }
    }
    out.push('"');
    out
}

fn parse_i8_radix(s: &str) -> Option<i8> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).ok().map(|u| u as i8)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i16::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i8::try_from(-v).ok())
    } else {
        s.parse::<i8>().ok()
    }
}

fn parse_i16_radix(s: &str) -> Option<i16> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u16::from_str_radix(hex, 16).ok().map(|u| u as i16)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i32::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i16::try_from(-v).ok())
    } else {
        s.parse::<i16>().ok()
    }
}

fn parse_i32_radix(s: &str) -> Option<i32> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(|u| u as i32)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i64::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i32::try_from(-v).ok())
    } else {
        s.parse::<i32>().ok()
    }
}

fn parse_i64_radix(s: &str) -> Option<i64> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok().map(|u| u as i64)
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i128::from_str_radix(hex, 16)
            .ok()
            .and_then(|v| i64::try_from(-v).ok())
    } else {
        s.parse::<i64>().ok()
    }
}

fn parse_char_literal(s: &str) -> Option<u16> {
    if let Some(inner) = s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        let mut chars = inner.chars();
        let ch = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        return u16::try_from(u32::from(ch)).ok();
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u16::from_str_radix(hex, 16).ok();
    }
    if let Ok(code) = s.parse::<u16>() {
        return Some(code);
    }
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    u16::try_from(u32::from(ch)).ok()
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    if s.len() % 2 != 0 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_nibble(*bytes.get(i)?)?;
        let lo = hex_nibble(*bytes.get(i + 1)?)?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Pure-Rust Base64 decoder accepting standard (`+`/`/`) and URL-safe (`-`/`_`) alphabets,
/// with or without `=` padding, checking the decoded length against `max_bytes` before allocating.
fn decode_base64(input: &str, max_bytes: usize) -> std::result::Result<Vec<u8>, &'static str> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = input.as_bytes();
    let mut trimmed = bytes;
    let mut pad = 0usize;
    while let Some(&b'=') = trimmed.last() {
        pad += 1;
        trimmed = trimmed
            .get(..trimmed.len() - 1)
            .ok_or("invalid base64 length")?;
        if pad > 2 {
            return Err("invalid base64 padding");
        }
    }
    if pad > 0 && bytes.len() % 4 != 0 {
        return Err("invalid base64 length");
    }
    let rem = trimmed.len() % 4;
    if rem == 1 {
        return Err("invalid base64 length");
    }
    let exact_len = (trimmed.len() / 4)
        .saturating_mul(3)
        .saturating_add(match rem {
            2 => 1,
            3 => 2,
            _ => 0,
        });
    if exact_len > max_bytes {
        return Err("exceeds maximum permitted byte array size");
    }
    let mut out = Vec::with_capacity(exact_len);
    let mut idx = 0;
    while idx + 4 <= trimmed.len() {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v2 =
            b64_val(*trimmed.get(idx + 2).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v3 =
            b64_val(*trimmed.get(idx + 3).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
        out.push((v1 << 4) | (v2 >> 2));
        out.push((v2 << 6) | v3);
        idx += 4;
    }
    let tail = trimmed.len() - idx;
    if tail == 2 {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
    } else if tail == 3 {
        let v0 =
            b64_val(*trimmed.get(idx).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v1 =
            b64_val(*trimmed.get(idx + 1).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        let v2 =
            b64_val(*trimmed.get(idx + 2).ok_or("invalid base64")?).ok_or("invalid base64 byte")?;
        out.push((v0 << 2) | (v1 >> 4));
        out.push((v1 << 4) | (v2 >> 2));
    }
    Ok(out)
}

const fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_typed_arg_prefixes_and_bare_literals() {
        assert_eq!(
            parse_arg_value("null", None).unwrap(),
            WireValue::Null("Ljava/lang/Object;".into())
        );
        assert_eq!(
            parse_arg_value("null", Some("Ljava/lang/String;")).unwrap(),
            WireValue::Null("Ljava/lang/String;".into())
        );
        assert_eq!(
            parse_arg_value("null:Landroid/content/Context;", None).unwrap(),
            WireValue::Null("Landroid/content/Context;".into())
        );
        assert_eq!(
            parse_arg_value("z:true", None).unwrap(),
            WireValue::Boolean(true)
        );
        assert_eq!(
            parse_arg_value("z:false", None).unwrap(),
            WireValue::Boolean(false)
        );
        assert_eq!(parse_arg_value("b:-1", None).unwrap(), WireValue::Byte(-1));
        assert_eq!(
            parse_arg_value("b:0xff", None).unwrap(),
            WireValue::Byte(-1)
        );
        assert_eq!(
            parse_arg_value("s:-32000", None).unwrap(),
            WireValue::Short(-32000)
        );
        assert_eq!(
            parse_arg_value("c:A", None).unwrap(),
            WireValue::Char(u16::from(b'A'))
        );
        assert_eq!(parse_arg_value("c:65", None).unwrap(), WireValue::Char(65));
        assert_eq!(
            parse_arg_value("c:'0'", None).unwrap(),
            WireValue::Char(u16::from(b'0'))
        );
        assert_eq!(parse_arg_value("i:42", None).unwrap(), WireValue::Int(42));
        assert_eq!(
            parse_arg_value("i:-0x10", None).unwrap(),
            WireValue::Int(-16)
        );
        assert_eq!(
            parse_arg_value("j:9000000000", None).unwrap(),
            WireValue::Long(9_000_000_000)
        );
        assert_eq!(
            parse_arg_value("f:1.5", None).unwrap(),
            WireValue::Float(1.5f32.to_bits())
        );
        assert_eq!(
            parse_arg_value("d:2.25", None).unwrap(),
            WireValue::Double(2.25f64.to_bits())
        );
        assert_eq!(
            parse_arg_value("str:hello world", None).unwrap(),
            WireValue::string("hello world")
        );
        assert_eq!(
            parse_arg_value("str:", None).unwrap(),
            WireValue::string("")
        );
        assert_eq!(
            parse_arg_value("bytes:hex:0102ff", None).unwrap(),
            WireValue::Array(WireArray::Byte(vec![1, 2, -1]))
        );
        assert_eq!(
            parse_arg_value("bytes:hex:", None).unwrap(),
            WireValue::Array(WireArray::Byte(vec![]))
        );
        assert_eq!(
            parse_arg_value("bytes:b64:SGVsbG8=", None).unwrap(),
            WireValue::Array(WireArray::Byte(b"Hello".iter().map(|&b| b as i8).collect()))
        );
        assert_eq!(
            parse_arg_value("bytes:b64:SGk", None).unwrap(),
            WireValue::Array(WireArray::Byte(b"Hi".iter().map(|&b| b as i8).collect()))
        );
        assert_eq!(
            parse_arg_value("ints:1, -2, 0x10", None).unwrap(),
            WireValue::Array(WireArray::Int(vec![1, -2, 16]))
        );
        assert_eq!(
            parse_arg_value("ints:", None).unwrap(),
            WireValue::Array(WireArray::Int(vec![]))
        );

        // Bare literals
        assert_eq!(
            parse_arg_value("true", None).unwrap(),
            WireValue::Boolean(true)
        );
        assert_eq!(
            parse_arg_value("false", None).unwrap(),
            WireValue::Boolean(false)
        );
        assert_eq!(
            parse_arg_value("\"hello\\n\"", None).unwrap(),
            WireValue::string("hello\n")
        );
        assert_eq!(parse_arg_value("-7", None).unwrap(), WireValue::Int(-7));
        assert_eq!(
            parse_arg_value("1234567890123L", None).unwrap(),
            WireValue::Long(1_234_567_890_123)
        );
        assert_eq!(parse_arg_value("7", Some("J")).unwrap(), WireValue::Long(7));

        // Error cases
        for bad in [
            "z:maybe",
            "b:999",
            "s:99999",
            "c:ab",
            "i:nope",
            "j:nope",
            "f:nope",
            "d:nope",
            "bytes:hex:abc",
            "bytes:hex:zz",
            "bytes:b64:!!!",
            "ints:1,nope",
            "null:I",
            "bare_ident",
        ] {
            assert!(
                parse_arg_value(bad, None).is_err(),
                "expected err for {bad}"
            );
        }
    }

    #[test]
    fn parses_mock_and_caller_specs() {
        let m = parse_mock_spec("Lcom/example/Key;->get()Ljava/lang/String;=str:secret=1").unwrap();
        assert_eq!(&*m.member.class, "Lcom/example/Key;");
        assert_eq!(&*m.member.name, "get");
        assert_eq!(&*m.member.descriptor, "()Ljava/lang/String;");
        assert_eq!(m.return_value, WireValue::string("secret=1"));

        let b64_mock = parse_mock_spec("Lcom/example/Key;->raw()[B=bytes:b64:SGVsbG8=").unwrap();
        assert_eq!(
            b64_mock.return_value,
            WireValue::Array(WireArray::Byte(b"Hello".iter().map(|&b| b as i8).collect()))
        );

        let field_mock = parse_mock_spec("Lcom/example/Cfg;->FLAG:Z=true").unwrap();
        assert_eq!(&*field_mock.member.name, "FLAG");
        assert_eq!(&*field_mock.member.descriptor, "Z");
        assert_eq!(field_mock.return_value, WireValue::Boolean(true));

        assert!(parse_mock_spec("no_equals").is_err());
        assert!(parse_mock_spec("bad->foo()I=1").is_err());

        let c1 = parse_caller_spec("com.example.Main:onCreate").unwrap();
        assert_eq!(&*c1.class_name, "com.example.Main");
        assert_eq!(&*c1.method_name, "onCreate");
        assert_eq!(c1.line_number, -1);

        let c2 = parse_caller_spec("Lcom/example/Main;:onCreate:42").unwrap();
        assert_eq!(&*c2.class_name, "com.example.Main");
        assert_eq!(&*c2.method_name, "onCreate");
        assert_eq!(c2.line_number, 42);

        assert!(parse_caller_spec("onlyclass").is_err());
        assert!(parse_caller_spec("cls:method:abc").is_err());
        assert!(parse_caller_spec("cls:method:-2").is_err());
        assert!(parse_caller_spec(":method").is_err());
    }

    #[test]
    fn validate_cli_arg_allows_bare_floats_longs_and_chars() {
        for ok in [
            "1.5",
            "-0.25",
            "3000000000",
            "-3000000000",
            "'A'",
            "A",
            "true",
            "null",
            "\"hi\"",
            "i:42",
            "bytes:hex:0102",
        ] {
            assert!(validate_cli_arg(ok).is_ok(), "expected ok for {ok}");
        }
        for bad in ["bad_literal", "i:nope", "bytes:hex:zz", "'ab'"] {
            assert!(validate_cli_arg(bad).is_err(), "expected err for {bad}");
        }
        assert!(decode_base64("AQID", 2).is_err());
        assert_eq!(decode_base64("AQID", 3).unwrap(), vec![1, 2, 3]);
    }

    #[cfg(feature = "vm")]
    #[test]
    fn lazy_jdk_session_does_not_poison_after_startup_failure() {
        use dexrs_plugin::JdkSession;

        let api = crate::jdkhelper::ApiRange {
            min: crate::jdkhelper::CLASS_SET_API,
            max: crate::jdkhelper::CLASS_SET_API,
        };
        let session = LazyJdkSession::new(
            JdkChoice::Jdk(PathBuf::from("/nonexistent/dexrs-jdk-helper-missing")),
            api,
            true,
        );
        assert!(session.open_session().is_err());
        // Helper slot stays None (unpoisoned) so subsequent requests can retry.
        assert!(session.helper.lock().unwrap().is_none());
        assert!(session.open_session().is_err());
        assert!(session.close_session(1).is_ok());
    }

    #[test]
    fn asset_path_sanitization_rejects_traversal() {
        assert_eq!(sanitize_asset_rel_path("config.bin"), Some("config.bin"));
        assert_eq!(
            sanitize_asset_rel_path("sub/dir/data.txt"),
            Some("sub/dir/data.txt")
        );
        for bad in [
            "",
            "/etc/passwd",
            "C:secret",
            "c:/secret",
            "../secret",
            "a/../b",
            "a/./b",
            "a//b",
            "a\\b",
            "a\0b",
        ] {
            assert_eq!(sanitize_asset_rel_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn eval_response_json_matches_schema() {
        let resp = EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("ok")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: vec![dexrs_plugin::EvalTraceEntry {
                depth: 0,
                method: "La/B;->f()Ljava/lang/String;".into(),
                args_summary: "".into(),
                outcome: "= \"ok\"".into(),
            }],
            mutated_statics: vec![dexrs_plugin::EvalStaticChange {
                field: "La/B;->X:I".into(),
                value: WireValue::Int(7),
            }],
            fuel_used: 99,
        };
        let text = eval_response_to_json(&resp).to_json();
        let parsed = JsonValue::parse_compact(&text).unwrap();
        assert_eq!(
            parsed
                .get("status")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("returned")
        );
        assert_eq!(
            parsed.get("fuel_used").and_then(JsonValue::as_u64),
            Some(99)
        );
        assert_eq!(
            parsed
                .get("value")
                .and_then(|v| WireValue::from_json(v).ok()),
            Some(WireValue::string("ok"))
        );
        assert!(
            parsed
                .get("threw_class")
                .is_some_and(|v| matches!(v, JsonValue::Null))
        );
        assert!(
            parsed
                .get("refusal")
                .is_some_and(|v| matches!(v, JsonValue::Null))
        );
    }
}
