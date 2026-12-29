//! Ergonomic VM configuration helpers shared across `dexrs eval`, `dexrs unpack`, and `dexrs vm`:
//! - Dotted shorthand and wildcard (`io.sentry.**=noop`) `--mock` parsing
//! - `--vfs <vfs_path>=@<host_path>|missing|<text>` parsing
//! - Composable `--preset` bundles (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`,
//!   `all-permissions`, `dexguard`)
//! - Inline `--java '<snippet>'` probe synthesis
//! - Lightweight zero-dependency TOML scenario loader (`--config <scenario.toml>`)
//! - `dexrs vm classes [--filter <pat>]` registry introspection

use std::io::Write;
use std::path::{Path, PathBuf};

use dexrs_plugin::{EvalHttpMock, EvalMock, EvalOverlay, EvalWire};

use crate::commands::eval::{MAX_CLI_BYTES, parse_mock_spec, parse_overlay_path, parse_wire_spec};
use crate::toml_mini::{split_toml_kv, strip_toml_comment, unquote_toml_str};
use crate::{Error, Result};

/// Result of parsing a `--mock` argument: either a concrete member mock or a wildcard noop pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedMock {
    /// Concrete method or field mock (`Lcom/foo/Bar;->baz()Z=false` or `com.foo.Bar.baz()Z=false`).
    Member(EvalMock),
    /// Class/package wildcard noop pattern (`io.sentry.**=noop` or `com.foo.Bar.*=noop`).
    Wildcard(String),
}

/// Parses a `--mock` specification supporting:
/// - Full DEX syntax: `Lcom/foo/Bar;->baz(I)Z=false` or `Lcom/foo/Bar;->FLAG:I=1`
/// - Dotted shorthand: `com.foo.Bar.baz(I)Z=false` or `com.foo.Bar.FLAG:I=1`
/// - Wildcard noop: `io.sentry.**=noop` or `com.foo.Bar.*=noop`
///
/// # Errors
///
/// Returns [`Error::Usage`] on malformed syntax.
pub fn parse_mock_or_wildcard(raw: &str) -> Result<ParsedMock> {
    let Some((lhs, rhs)) = raw.split_once('=') else {
        return Err(Error::Usage(format!(
            "invalid --mock `{raw}`: expected `<member>=<val>` or `<pkg.**>=noop`"
        )));
    };
    let lhs_trimmed = lhs.trim();
    let rhs_trimmed = rhs.trim();

    // Wildcard noop form: `io.sentry.**=noop`, `com.foo.Bar.*=noop`, `com.foo.Bar=noop`
    if rhs_trimmed.eq_ignore_ascii_case("noop")
        && (lhs_trimmed.contains('*')
            || (!lhs_trimmed.contains("->")
                && !lhs_trimmed.contains('(')
                && !lhs_trimmed.contains(':')))
    {
        if lhs_trimmed.is_empty() {
            return Err(Error::Usage(format!(
                "invalid --mock `{raw}`: wildcard pattern cannot be empty"
            )));
        }
        return Ok(ParsedMock::Wildcard(lhs_trimmed.to_owned()));
    }

    // Already in DEX `L...;->...` form.
    if lhs_trimmed.contains("->") {
        return parse_mock_spec(raw).map(ParsedMock::Member);
    }

    // Dotted shorthand: `com.foo.Bar.baz(I)Z=false` or `com.foo.Bar.FLAG:I=1`.
    let split_idx = lhs_trimmed.find('(').or_else(|| lhs_trimmed.find(':'));
    if let Some(idx) = split_idx {
        let prefix = &lhs_trimmed[..idx];
        let suffix = &lhs_trimmed[idx..];
        if let Some((cls_dotted, member_name)) = prefix.rsplit_once('.') {
            if !cls_dotted.is_empty() && !member_name.is_empty() {
                let cls_desc = format!("L{};", cls_dotted.replace('.', "/"));
                let normalized = format!("{cls_desc}->{member_name}{suffix}={rhs}");
                return parse_mock_spec(&normalized).map(ParsedMock::Member);
            }
        }
    }

    parse_mock_spec(raw).map(ParsedMock::Member)
}

/// Parses `--vfs <vfs_path>=@<host_path>|missing|<utf8_text>` into `(vfs_path, Option<Vec<u8>>)`.
///
/// # Errors
///
/// Returns [`Error::Usage`] on invalid syntax or oversized host files, or [`Error::Io`] on read failure.
pub fn parse_vfs_spec(raw: &str, base_dir: Option<&Path>) -> Result<(String, Option<Vec<u8>>)> {
    let Some((path, val)) = raw.split_once('=') else {
        return Err(Error::Usage(format!(
            "invalid --vfs `{raw}`: expected `<vfs_path>=@<host_path>|missing|<text>`"
        )));
    };
    let vfs_path = path.trim();
    if vfs_path.is_empty() || !vfs_path.starts_with('/') {
        return Err(Error::Usage(format!(
            "invalid --vfs `{raw}`: VFS path must be absolute (start with `/`)"
        )));
    }
    if val == "missing" {
        return Ok((vfs_path.to_owned(), None));
    }
    if let Some(host_rel) = val.strip_prefix('@') {
        let host_path = match base_dir {
            Some(dir) if Path::new(host_rel).is_relative() => dir.join(host_rel),
            _ => PathBuf::from(host_rel),
        };
        let bytes = std::fs::read(&host_path).map_err(Error::Io)?;
        if bytes.len() > MAX_CLI_BYTES {
            return Err(Error::Usage(format!(
                "--vfs host file `{}` is {} bytes (max {MAX_CLI_BYTES})",
                host_path.display(),
                bytes.len()
            )));
        }
        return Ok((vfs_path.to_owned(), Some(bytes)));
    }
    Ok((vfs_path.to_owned(), Some(val.as_bytes().to_vec())))
}

/// Known built-in preset names (single source of truth in `dexrs_plugin`).
pub const KNOWN_PRESETS: &[&str] = dexrs_plugin::KNOWN_EVAL_PRESETS;

/// Accumulated effect of applying one or more `--preset` bundles.
pub type PresetBundle = dexrs_plugin::EvalPresetBundle;

/// Expands one or more preset names into a [`PresetBundle`].
///
/// # Errors
///
/// Returns [`Error::Usage`] when an unknown preset name is given.
pub fn expand_presets(names: &[String]) -> Result<PresetBundle> {
    dexrs_plugin::expand_eval_presets(names).map_err(Error::Usage)
}

/// Synthetic class descriptor used for `--java '<snippet>'` inline probes.
pub const INLINE_PROBE_METHOD: &str =
    "L__DexrsProbe;->run(Landroid/content/Context;)Ljava/lang/Object;";

/// Wraps a Java snippet from `--java '<snippet>'` into an in-memory `.java` overlay.
#[must_use]
pub fn wrap_inline_java(snippet: &str) -> EvalOverlay {
    let trimmed = snippet.trim();
    let has_return_or_throw =
        trimmed.contains("return ") || trimmed.contains("return;") || trimmed.contains("throw ");
    let body = if has_return_or_throw {
        trimmed.to_owned()
    } else if trimmed.ends_with(';') || trimmed.ends_with('}') {
        format!("{trimmed}\n        return null;")
    } else {
        format!("return {trimmed};")
    };
    let src = format!(
        "import dexrs.Vm;\n\
         public class __DexrsProbe {{\n\
             public static Object run(android.content.Context ctx) throws Throwable {{\n\
                 {body}\n\
             }}\n\
         }}\n"
    );
    EvalOverlay::JavaSource {
        filename: "__DexrsProbe.java".to_owned(),
        source: src,
    }
}

/// Parsed declarative scenario file (`--config <scenario.toml>`).
#[derive(Debug, Default)]
pub struct ScenarioConfig {
    /// Target APK/DEX path.
    pub apk: Option<PathBuf>,
    /// Target method descriptor.
    pub method: Option<String>,
    /// Target class (alternative to `method`).
    pub class: Option<String>,
    /// Target method name (alternative to `method`).
    pub name: Option<String>,
    /// Target method signature (alternative to `method`).
    pub sig: Option<String>,
    /// Inline Java probe snippet.
    pub java: Option<String>,
    /// Unified JS session script path.
    pub script: Option<PathBuf>,
    /// Device profile preset.
    pub device: Option<String>,
    /// Package name override.
    pub pkg: Option<String>,
    /// Fuel budget.
    pub fuel: Option<u64>,
    /// Max call depth.
    pub depth: Option<usize>,
    /// Minimum Android SDK.
    pub min_sdk: Option<u32>,
    /// Enable `runidbg` native bridge.
    pub runidbg: Option<bool>,
    /// Explicit `runidbg-cli` path.
    pub runidbg_path: Option<PathBuf>,
    /// Unpack: also invoke `Application.onCreate()`.
    pub run_on_create: Option<bool>,
    /// Unpack: explicit Application class.
    pub app_class: Option<String>,
    /// Unpack: lifecycle entry mode (`auto`, `application`, `activity`, `provider`, `service`, `all`).
    pub entry: Option<String>,
    /// Directory to dump captured artifacts (`eval`).
    pub dump_artifacts: Option<PathBuf>,
    /// Output directory (`unpack`).
    pub out_dir: Option<PathBuf>,
    /// Preset names.
    pub presets: Vec<String>,
    /// Method arguments.
    pub args: Vec<String>,
    /// Overlays loaded from paths.
    pub overlays: Vec<EvalOverlay>,
    /// Concrete mocks.
    pub mocks: Vec<EvalMock>,
    /// Wildcard noop mocks.
    pub wildcard_mocks: Vec<String>,
    /// VFS seeds/deletions.
    pub vfs_seeds: Vec<(String, Option<Vec<u8>>)>,
    /// Method wires.
    pub wires: Vec<EvalWire>,
    /// Call-capture patterns.
    pub capture_calls: Vec<String>,
    /// Canned HTTP mocks.
    pub http_mocks: Vec<EvalHttpMock>,
    /// Enable call trace.
    pub trace: Option<bool>,
    /// Trace program-only filter.
    pub trace_program_only: Option<bool>,
    /// Trace limit.
    pub trace_limit: Option<usize>,
    /// Trace filters: parts of a method or class name, or library names (`libfoo.so`) for native calls.
    pub trace_include: Vec<String>,
    /// Like `trace_include`, and wins over it.
    pub trace_exclude: Vec<String>,
    /// Ignore DEX checksum.
    pub ignore_checksum: Option<bool>,
    /// Disable stage-2 auto-reload.
    pub no_stage2: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TomlSection {
    Root,
    Mocks,
    Vfs,
    Wires,
    Http,
}

/// Loads a declarative TOML scenario file (`--config <path>`).
///
/// Supports top-level key/value pairs, string arrays, `[mocks]`, `[vfs]`, `[wires]`, and
/// `[[http]]` tables without external dependencies.
///
/// # Errors
///
/// Returns [`Error::Io`] on read failure or [`Error::Usage`] on syntax errors.
pub fn load_scenario_config(path: &Path) -> Result<ScenarioConfig> {
    let raw = std::fs::read_to_string(path).map_err(Error::Io)?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    parse_scenario_toml(&raw, base_dir, path)
}

fn resolve_rel(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_relative() {
        base_dir.join(p)
    } else {
        p.to_path_buf()
    }
}

fn parse_toml_str_array(raw: &str, file: &Path, line_no: usize) -> Result<Vec<String>> {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Err(Error::Usage(format!(
            "{}:{line_no}: expected TOML array `[...]`, got `{trimmed}`",
            file.display()
        )));
    };
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => {
                cur.push(ch);
                escaped = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            ',' if !in_double && !in_single => {
                let piece = cur.trim();
                if !piece.is_empty() {
                    items.push(unquote_toml_str(piece));
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let piece = cur.trim();
    if !piece.is_empty() {
        items.push(unquote_toml_str(piece));
    }
    Ok(items)
}

fn parse_toml_bool(val: &str, file: &Path, line_no: usize) -> Result<bool> {
    match val.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(Error::Usage(format!(
            "{}:{line_no}: expected boolean (`true` or `false`), got `{other}`",
            file.display()
        ))),
    }
}

fn parse_toml_u64(val: &str, file: &Path, line_no: usize) -> Result<u64> {
    let cleaned: String = val.trim().chars().filter(|&c| c != '_').collect();
    cleaned.parse::<u64>().map_err(|_| {
        Error::Usage(format!(
            "{}:{line_no}: expected integer, got `{}`",
            file.display(),
            val.trim()
        ))
    })
}

fn parse_scenario_toml(raw: &str, base_dir: &Path, file: &Path) -> Result<ScenarioConfig> {
    let mut cfg = ScenarioConfig::default();
    let mut section = TomlSection::Root;
    let mut pending_http: Option<(String, u16, Vec<u8>)> = None;

    let flush_http = |pending: &mut Option<(String, u16, Vec<u8>)>, cfg: &mut ScenarioConfig| {
        if let Some((prefix, status, body)) = pending.take() {
            cfg.http_mocks.push(EvalHttpMock {
                url_prefix: prefix.into_boxed_str(),
                status,
                body,
            });
        }
    };

    for (idx, raw_line) in raw.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            flush_http(&mut pending_http, &mut cfg);
            let name = line[2..line.len() - 2].trim();
            match name {
                "http" => {
                    section = TomlSection::Http;
                    pending_http = Some((String::new(), 200, Vec::new()));
                }
                other => {
                    return Err(Error::Usage(format!(
                        "{}:{line_no}: unknown TOML table `[[{other}]]`",
                        file.display()
                    )));
                }
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush_http(&mut pending_http, &mut cfg);
            let name = line[1..line.len() - 1].trim();
            section = match name {
                "mocks" => TomlSection::Mocks,
                "vfs" => TomlSection::Vfs,
                "wires" => TomlSection::Wires,
                other => {
                    return Err(Error::Usage(format!(
                        "{}:{line_no}: unknown TOML section `[{other}]`",
                        file.display()
                    )));
                }
            };
            continue;
        }

        let Some((k_raw, v_raw)) = split_toml_kv(line) else {
            return Err(Error::Usage(format!(
                "{}:{line_no}: expected `key = value`, got `{line}`",
                file.display()
            )));
        };
        let key = unquote_toml_str(k_raw);

        match section {
            TomlSection::Root => match key.as_str() {
                "apk" | "path" => cfg.apk = Some(resolve_rel(base_dir, &unquote_toml_str(v_raw))),
                "method" => cfg.method = Some(unquote_toml_str(v_raw)),
                "class" => cfg.class = Some(unquote_toml_str(v_raw)),
                "name" => cfg.name = Some(unquote_toml_str(v_raw)),
                "sig" => cfg.sig = Some(unquote_toml_str(v_raw)),
                "java" => cfg.java = Some(unquote_toml_str(v_raw)),
                "script" => cfg.script = Some(resolve_rel(base_dir, &unquote_toml_str(v_raw))),
                "device" => cfg.device = Some(unquote_toml_str(v_raw)),
                "pkg" | "package" => cfg.pkg = Some(unquote_toml_str(v_raw)),
                "fuel" => cfg.fuel = Some(parse_toml_u64(v_raw, file, line_no)?),
                "depth" => cfg.depth = Some(parse_toml_u64(v_raw, file, line_no)? as usize),
                "min_sdk" => cfg.min_sdk = Some(parse_toml_u64(v_raw, file, line_no)? as u32),
                "runidbg" => cfg.runidbg = Some(parse_toml_bool(v_raw, file, line_no)?),
                "runidbg_path" => {
                    cfg.runidbg_path = Some(resolve_rel(base_dir, &unquote_toml_str(v_raw)));
                    cfg.runidbg = Some(true);
                }
                "run_on_create" => cfg.run_on_create = Some(parse_toml_bool(v_raw, file, line_no)?),
                "app_class" => cfg.app_class = Some(unquote_toml_str(v_raw)),
                "entry" => cfg.entry = Some(unquote_toml_str(v_raw)),
                "dump_artifacts" => {
                    cfg.dump_artifacts = Some(resolve_rel(base_dir, &unquote_toml_str(v_raw)));
                }
                "out_dir" => {
                    cfg.out_dir = Some(resolve_rel(base_dir, &unquote_toml_str(v_raw)));
                }
                "presets" => cfg
                    .presets
                    .extend(parse_toml_str_array(v_raw, file, line_no)?),
                "args" => cfg.args.extend(parse_toml_str_array(v_raw, file, line_no)?),
                "overlays" => {
                    for p in parse_toml_str_array(v_raw, file, line_no)? {
                        let resolved = resolve_rel(base_dir, &p);
                        cfg.overlays
                            .push(parse_overlay_path(&resolved.to_string_lossy())?);
                    }
                }
                "capture_calls" => {
                    cfg.capture_calls
                        .extend(parse_toml_str_array(v_raw, file, line_no)?);
                }
                "trace" => cfg.trace = Some(parse_toml_bool(v_raw, file, line_no)?),
                "trace_program_only" => {
                    cfg.trace_program_only = Some(parse_toml_bool(v_raw, file, line_no)?);
                }
                "trace_limit" => {
                    cfg.trace_limit = Some(parse_toml_u64(v_raw, file, line_no)? as usize);
                }
                "trace_include" => {
                    cfg.trace_include
                        .extend(parse_toml_str_array(v_raw, file, line_no)?);
                }
                "trace_exclude" => {
                    cfg.trace_exclude
                        .extend(parse_toml_str_array(v_raw, file, line_no)?);
                }
                "ignore_checksum" => {
                    cfg.ignore_checksum = Some(parse_toml_bool(v_raw, file, line_no)?);
                }
                "no_stage2" => cfg.no_stage2 = Some(parse_toml_bool(v_raw, file, line_no)?),
                other => {
                    return Err(Error::Usage(format!(
                        "{}:{line_no}: unknown config key `{other}`",
                        file.display()
                    )));
                }
            },
            TomlSection::Mocks => {
                // Keep quoted strings quoted for `parse_arg_value` unless RHS is `"noop"`.
                let rhs = if v_raw.trim() == "\"noop\"" || v_raw.trim() == "'noop'" {
                    "noop".to_owned()
                } else if v_raw.trim().starts_with('\'') && v_raw.trim().ends_with('\'') {
                    unquote_toml_str(v_raw)
                } else {
                    v_raw.trim().to_owned()
                };
                let spec = format!("{key}={rhs}");
                match parse_mock_or_wildcard(&spec)? {
                    ParsedMock::Member(m) => cfg.mocks.push(m),
                    ParsedMock::Wildcard(w) => cfg.wildcard_mocks.push(w),
                }
            }
            TomlSection::Vfs => {
                let val = unquote_toml_str(v_raw);
                let spec = format!("{key}={val}");
                cfg.vfs_seeds.push(parse_vfs_spec(&spec, Some(base_dir))?);
            }
            TomlSection::Wires => {
                let target_rhs = unquote_toml_str(v_raw);
                let spec = format!("{key}={target_rhs}");
                cfg.wires.push(parse_wire_spec(&spec)?);
            }
            TomlSection::Http => {
                if let Some((prefix, status, body)) = pending_http.as_mut() {
                    match key.as_str() {
                        "prefix" | "url_prefix" => *prefix = unquote_toml_str(v_raw),
                        "status" => *status = parse_toml_u64(v_raw, file, line_no)? as u16,
                        "body" => *body = unquote_toml_str(v_raw).into_bytes(),
                        "body_file" => {
                            let p = resolve_rel(base_dir, &unquote_toml_str(v_raw));
                            *body = std::fs::read(&p).map_err(Error::Io)?;
                        }
                        other => {
                            return Err(Error::Usage(format!(
                                "{}:{line_no}: unknown [[http]] key `{other}`",
                                file.display()
                            )));
                        }
                    }
                }
            }
        }
    }
    flush_http(&mut pending_http, &mut cfg);
    Ok(cfg)
}

/// Prints all classes and methods registered in `dexrs-vm`'s single-source-of-truth
/// [`dexrs_vm::registry::ClassRegistry`], optionally filtered by case-insensitive substring.
///
/// When `all` is `true`, also includes every active class and member from `dexrs_vm::jdk::MEMBERS`
/// (pure-Rust, JVM-helper, and reflection rows). When `json` is `true`, emits a single JSON
/// object `{ "count": N, "classes": [...] }`.
///
/// # Errors
///
/// Returns [`Error::Io`] if writing to `out` fails.
#[cfg(feature = "vm")]
#[allow(clippy::too_many_lines)]
pub fn vm_classes(filter: Option<&str>, all: bool, json: bool, out: &mut dyn Write) -> Result<()> {
    use std::collections::{BTreeMap, HashSet};

    use dexrs_plugin::json::JsonValue;
    use dexrs_vm::jdk::Home;

    let needle = filter.map(str::to_ascii_lowercase);
    let reg = dexrs_vm::registry::registry();
    let mut classes = reg.all_classes().to_vec();
    classes.sort_by_key(|c| c.desc);

    let mut reg_seen: HashSet<&'static str> = HashSet::with_capacity(classes.len());
    let mut json_classes = Vec::new();
    let mut shown = 0usize;
    for cls in classes {
        reg_seen.insert(cls.desc);
        let cls_match = needle
            .as_ref()
            .is_none_or(|q| cls.desc.to_ascii_lowercase().contains(q));
        let member_match = needle.as_ref().is_some_and(|q| {
            cls.static_methods
                .iter()
                .any(|m| m.name.to_ascii_lowercase().contains(q))
                || cls
                    .instance_methods
                    .iter()
                    .any(|m| m.name.to_ascii_lowercase().contains(q))
                || cls
                    .static_fields
                    .iter()
                    .any(|f| f.name.to_ascii_lowercase().contains(q))
                || cls
                    .instance_fields
                    .iter()
                    .any(|f| f.name.to_ascii_lowercase().contains(q))
        });
        if !cls_match && !member_match {
            continue;
        }
        shown += 1;
        if json {
            let static_fields: Vec<JsonValue> = cls
                .static_fields
                .iter()
                .filter(|f| {
                    cls_match
                        || needle
                            .as_ref()
                            .is_none_or(|q| f.name.to_ascii_lowercase().contains(q))
                })
                .map(|f| {
                    JsonValue::object([
                        ("name", JsonValue::str(f.name)),
                        ("type", JsonValue::str(f.ty)),
                    ])
                })
                .collect();
            let instance_fields: Vec<JsonValue> = cls
                .instance_fields
                .iter()
                .filter(|f| {
                    cls_match
                        || needle
                            .as_ref()
                            .is_none_or(|q| f.name.to_ascii_lowercase().contains(q))
                })
                .map(|f| {
                    JsonValue::object([
                        ("name", JsonValue::str(f.name)),
                        ("type", JsonValue::str(f.ty)),
                    ])
                })
                .collect();
            let ctors: Vec<JsonValue> = if cls_match {
                cls.ctors.iter().map(|c| JsonValue::str(c.desc)).collect()
            } else {
                Vec::new()
            };
            let static_methods: Vec<JsonValue> = cls
                .static_methods
                .iter()
                .filter(|m| {
                    cls_match
                        || needle
                            .as_ref()
                            .is_none_or(|q| m.name.to_ascii_lowercase().contains(q))
                })
                .map(|m| {
                    JsonValue::object([
                        ("name", JsonValue::str(m.name)),
                        ("desc", JsonValue::str(m.desc)),
                    ])
                })
                .collect();
            let instance_methods: Vec<JsonValue> = cls
                .instance_methods
                .iter()
                .filter(|m| {
                    cls_match
                        || needle
                            .as_ref()
                            .is_none_or(|q| m.name.to_ascii_lowercase().contains(q))
                })
                .map(|m| {
                    JsonValue::object([
                        ("name", JsonValue::str(m.name)),
                        ("desc", JsonValue::str(m.desc)),
                    ])
                })
                .collect();
            json_classes.push(JsonValue::object([
                ("source", JsonValue::str("registry")),
                ("desc", JsonValue::str(cls.desc)),
                (
                    "superclass",
                    cls.superclass.map_or(JsonValue::Null, JsonValue::str),
                ),
                (
                    "interfaces",
                    JsonValue::Array(cls.interfaces.iter().map(|i| JsonValue::str(i)).collect()),
                ),
                ("constructible", JsonValue::Bool(cls.constructible)),
                ("static_fields", JsonValue::Array(static_fields)),
                ("instance_fields", JsonValue::Array(instance_fields)),
                ("ctors", JsonValue::Array(ctors)),
                ("static_methods", JsonValue::Array(static_methods)),
                ("instance_methods", JsonValue::Array(instance_methods)),
            ]));
            continue;
        }
        write!(out, "{}", cls.desc)?;
        if let Some(sup) = cls.superclass {
            write!(out, " extends {sup}")?;
        }
        if !cls.interfaces.is_empty() {
            write!(out, " implements {}", cls.interfaces.join(", "))?;
        }
        writeln!(out)?;
        for f in cls.static_fields {
            if cls_match
                || needle
                    .as_ref()
                    .is_none_or(|q| f.name.to_ascii_lowercase().contains(q))
            {
                writeln!(out, "  static field {}:{}", f.name, f.ty)?;
            }
        }
        for f in cls.instance_fields {
            if cls_match
                || needle
                    .as_ref()
                    .is_none_or(|q| f.name.to_ascii_lowercase().contains(q))
            {
                writeln!(out, "  field {}:{}", f.name, f.ty)?;
            }
        }
        if cls_match {
            for c in cls.ctors {
                writeln!(out, "  ctor <init>{}", c.desc)?;
            }
        }
        for m in cls.static_methods {
            if cls_match
                || needle
                    .as_ref()
                    .is_none_or(|q| m.name.to_ascii_lowercase().contains(q))
            {
                writeln!(out, "  static {}{}", m.name, m.desc)?;
            }
        }
        for m in cls.instance_methods {
            if cls_match
                || needle
                    .as_ref()
                    .is_none_or(|q| m.name.to_ascii_lowercase().contains(q))
            {
                writeln!(out, "  method {}{}", m.name, m.desc)?;
            }
        }
    }

    let mut jdk_shown = 0usize;
    if all {
        let mut by_class: BTreeMap<&'static str, Vec<&'static dexrs_vm::jdk::JdkMember>> =
            BTreeMap::new();
        for m in dexrs_vm::jdk::MEMBERS {
            if matches!(m.home, Home::None(_)) || reg_seen.contains(m.class) {
                continue;
            }
            by_class.entry(m.class).or_default().push(m);
        }
        for (cls_desc, members) in by_class {
            let cls_match = needle
                .as_ref()
                .is_none_or(|q| cls_desc.to_ascii_lowercase().contains(q));
            let matched: Vec<_> = members
                .into_iter()
                .filter(|m| {
                    cls_match
                        || needle
                            .as_ref()
                            .is_none_or(|q| m.name.to_ascii_lowercase().contains(q))
                })
                .collect();
            if matched.is_empty() {
                continue;
            }
            jdk_shown += 1;
            shown += 1;
            if json {
                let rows: Vec<JsonValue> = matched
                    .iter()
                    .map(|m| {
                        let home = match m.home {
                            Home::Rust => "rust",
                            Home::Helper => "helper",
                            Home::Reflection => "reflection",
                            Home::None(_) => "none",
                        };
                        JsonValue::object([
                            ("name", JsonValue::str(m.name)),
                            ("desc", JsonValue::str(m.descriptor)),
                            ("home", JsonValue::str(home)),
                            ("api", JsonValue::int(i64::from(m.api))),
                        ])
                    })
                    .collect();
                json_classes.push(JsonValue::object([
                    ("source", JsonValue::str("jdk_table")),
                    ("desc", JsonValue::str(cls_desc)),
                    ("jdk_members", JsonValue::Array(rows)),
                ]));
            } else {
                writeln!(out, "{cls_desc} [jdk]")?;
                for m in matched {
                    let home = match m.home {
                        Home::Rust => "rust",
                        Home::Helper => "helper",
                        Home::Reflection => "reflection",
                        Home::None(_) => "none",
                    };
                    writeln!(out, "  {}{} [{home}, api {}]", m.name, m.descriptor, m.api)?;
                }
            }
        }
    }

    if json {
        let doc = JsonValue::object([
            (
                "count",
                JsonValue::int(i64::try_from(shown).unwrap_or(i64::MAX)),
            ),
            ("classes", JsonValue::Array(json_classes)),
        ]);
        writeln!(out, "{}", doc.to_json())?;
    } else if all {
        writeln!(
            out,
            "\n({shown} classes: {} ClassRegistry + {jdk_shown} jdk::table)",
            shown.saturating_sub(jdk_shown)
        )?;
    } else {
        writeln!(
            out,
            "\n({shown} registered ClassRegistry classes; pass --all for jdk::table)"
        )?;
    }
    Ok(())
}

/// Fallback when compiled without the `vm` feature.
#[cfg(not(feature = "vm"))]
pub fn vm_classes(
    _filter: Option<&str>,
    _all: bool,
    _json: bool,
    _out: &mut dyn Write,
) -> Result<()> {
    Err(Error::Usage(
        "`dexrs vm` requires the `vm` cargo feature".into(),
    ))
}
