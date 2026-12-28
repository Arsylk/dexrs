//! User default CLI arguments loaded from `~/.config/dexrs/default.toml`.
//!
//! Resolution order:
//! 1. If `--no-defaults` is given before the command or `$DEXRS_NO_DEFAULTS` is truthy
//!    (any non-empty value other than `"0"` / `"false"`), defaults are skipped.
//! 2. If `$DEXRS_CONFIG` is set and non-empty, that exact TOML file is loaded (missing file is
//!    an error).
//! 3. Otherwise, `$XDG_CONFIG_HOME/dexrs/default.toml` (when `$XDG_CONFIG_HOME` is an absolute
//!    path) or `$HOME/.config/dexrs/default.toml` (Windows: `%APPDATA%\dexrs\default.toml`) is
//!    loaded if it exists.
//!
//! Each top-level `[<command>]` table (`info`, `dump`, `disasm`, `classset`, `decompile`,
//! `export`, `eval`, `unpack`, `vm`, `vm.classes` / `"vm classes"`, `lsp`, `mcp`, `serve`)
//! defines default options, with optional `[<command>.<option>]` subtables for `k=v` flags
//! (`[eval.mock]`, `[eval.vfs]`, `[eval.wire]`, `[decompile.P]`, etc.) and `flags = [...]` for
//! raw CLI option tokens.
//!
//! The `[limits]` table holds for every command. Its keys are the fields of
//! [`dexrs_plugin::limits::Limits`].
//!
//! Explicit CLI flags always win: single-value defaults and mutually exclusive counterparts
//! (such as `--jdk` vs `--no-jdk-helper`, `--framework` vs `--no-framework`, `-o` vs `--output`,
//! or `--connect` on `lsp`/`mcp`) are automatically suppressed when overridden on the command
//! line, while repeatable options (`--preset`, `--mock`, `--vfs`, `-P`, etc.) compose in order.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use dexrs_plugin::json::JsonValue;
use dexrs_plugin::limits::{Limits, set_limits};

use crate::toml_mini::{
    split_toml_header_parts, split_toml_kv, split_toml_top_level, strip_toml_comment,
    toml_bracket_balance, unquote_toml_str,
};
use crate::{Error, Result};

/// Maximum accepted size of `default.toml` (1 MiB).
const MAX_DEFAULT_CONFIG_BYTES: u64 = 1024 * 1024;

/// Top-level command keys accepted in `default.toml`.
pub const KNOWN_COMMAND_KEYS: &[&str] = &[
    "info",
    "dump",
    "disasm",
    "classset",
    "decompile",
    "export",
    "eval",
    "unpack",
    "vm",
    "vm classes",
    "lsp",
    "mcp",
    "serve",
];

/// One parsed default option (flag name plus its rendered CLI tokens).
#[derive(Debug, Clone, PartialEq, Eq)]
struct DefaultFlag {
    /// Canonical flag name (e.g. `"--device"`, `"-o"`, `"-P"`).
    name: String,
    /// Tokens emitted when this flag is active (1 token for booleans/inline `=`, 2 for `flag val`).
    tokens: Vec<String>,
}

/// Parsed `~/.config/dexrs/default.toml` table mapping command keys to default flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultConfig {
    commands: BTreeMap<String, Vec<DefaultFlag>>,
    limits: Limits,
}

/// Reads the `[limits]` table, whose keys are [`Limits::NAMES`].
fn parse_limits(limits: &mut Limits, value: &JsonValue, source_label: &str) -> Result<()> {
    let JsonValue::Object(entries) = value else {
        return Err(Error::Usage(format!(
            "{source_label}: `[limits]` must be a TOML table"
        )));
    };
    for (key, value) in entries {
        let Some(number) = value.as_u64() else {
            return Err(Error::Usage(format!(
                "{source_label}: limit `{key}` must be a whole number (0 for no limit)"
            )));
        };
        if !limits.set(key, number) {
            return Err(Error::Usage(format!(
                "{source_label}: unknown limit `{key}` (expected one of: {})",
                Limits::NAMES.join(", ")
            )));
        }
    }
    Ok(())
}

/// Source path resolved for `default.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConfigLocation {
    path: PathBuf,
    required: bool,
}

impl DefaultConfig {
    /// Parses a `default.toml` document from `text`, tagging diagnostics with `source_label`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Usage`] if `text` has TOML syntax errors, unknown command sections, or
    /// unsupported value types.
    pub fn parse(text: &str, source_label: &str) -> Result<Self> {
        let root = parse_defaults_toml(text, source_label)?;
        let JsonValue::Object(entries) = root else {
            return Err(Error::Usage(format!(
                "{source_label}: top-level document must contain `[<command>]` tables"
            )));
        };

        let mut commands = BTreeMap::new();
        let mut limits = Limits::DEFAULT;
        for (key, value) in entries {
            if key == "limits" {
                parse_limits(&mut limits, &value, source_label)?;
                continue;
            }
            let normalized_key = normalize_command_key(&key);
            if !KNOWN_COMMAND_KEYS.contains(&normalized_key.as_str()) {
                return Err(Error::Usage(format!(
                    "{source_label}: unknown command `{key}` (expected one of: {})",
                    KNOWN_COMMAND_KEYS.join(", ")
                )));
            }
            let JsonValue::Object(opt_entries) = value else {
                return Err(Error::Usage(format!(
                    "{source_label}: `[{key}]` must be a TOML table"
                )));
            };
            let flags = parse_table_defaults(&normalized_key, &opt_entries, source_label)?;
            commands.insert(normalized_key, flags);
        }
        Ok(Self { commands, limits })
    }

    /// Loads `default.toml` from `path`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Usage`] on oversized files, unreadable I/O errors, or invalid TOML/schema.
    pub fn load_from_path(path: &Path) -> Result<Self> {
        let label = path.display().to_string();
        let meta = std::fs::metadata(path)
            .map_err(|e| Error::Usage(format!("cannot read defaults config `{label}`: {e}")))?;
        if !meta.is_file() {
            return Err(Error::Usage(format!(
                "defaults config `{label}` is not a regular file"
            )));
        }
        if meta.len() > MAX_DEFAULT_CONFIG_BYTES {
            return Err(Error::Usage(format!(
                "defaults config `{label}` exceeds {MAX_DEFAULT_CONFIG_BYTES} bytes"
            )));
        }
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::Usage(format!("cannot read defaults config `{label}`: {e}")))?;
        Self::parse(&text, &label)
    }

    /// Expands `args` by injecting non-conflicting default flags for the selected command.
    ///
    /// Strips a leading `--no-defaults` flag (and skips injection when present). Returns `args`
    /// unchanged for help/version invocations or commands without configured defaults.
    #[must_use]
    pub fn apply_to_args(&self, args: &[String]) -> Vec<String> {
        let (no_defaults, effective) = strip_leading_no_defaults(args);
        if no_defaults {
            return effective.to_vec();
        }
        let Some((cmd_key, prefix_len)) = detect_command(effective) else {
            return effective.to_vec();
        };
        let rest = effective.get(prefix_len..).unwrap_or_default();
        if has_help_flag(rest) {
            return effective.to_vec();
        }
        let defaults = self.commands.get(cmd_key).or_else(|| {
            if cmd_key == "vm classes" {
                self.commands.get("vm")
            } else {
                None
            }
        });
        let Some(defaults) = defaults else {
            return effective.to_vec();
        };
        if defaults.is_empty() {
            return effective.to_vec();
        }

        let mut user_opts = collect_user_option_names(rest);
        // Preserve `CLI > --config scenario.toml > default.toml` precedence: any single-value
        // setting declared inside `--config <scenario.toml>` suppresses the matching default.
        if matches!(cmd_key, "eval" | "unpack") {
            if let Some(cfg_path) = extract_option_value(rest, "--config") {
                collect_scenario_config_option_names(Path::new(&cfg_path), &mut user_opts);
            }
        }
        let mut merged = Vec::with_capacity(effective.len() + defaults.len() * 2);
        if let Some(prefix) = effective.get(..prefix_len) {
            merged.extend(prefix.iter().cloned());
        }
        for flag in defaults {
            if !should_suppress(cmd_key, &flag.name, &user_opts) {
                merged.extend(flag.tokens.iter().cloned());
            }
        }
        merged.extend(rest.iter().cloned());
        merged
    }
}

/// Resolves the `default.toml` path (`$DEXRS_CONFIG`, else `$XDG_CONFIG_HOME/dexrs/default.toml`,
/// else `$HOME/.config/dexrs/default.toml`).
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    resolve_location_from_env().map(|loc| loc.path)
}

/// Loads `~/.config/dexrs/default.toml` (unless disabled via `--no-defaults`,
/// `$DEXRS_NO_DEFAULTS`, or a help/version invocation) and merges applicable default arguments
/// into `args`.
///
/// # Errors
///
/// Returns [`Error::Usage`] if `$DEXRS_CONFIG` points to a missing file, or if an existing
/// `default.toml` cannot be read or fails validation.
pub fn expand_args_from_env(args: &[String]) -> Result<Vec<String>> {
    let (no_defaults, effective) = strip_leading_no_defaults(args);
    if no_defaults || env_disables_defaults() {
        return Ok(effective.to_vec());
    }
    let Some((_, prefix_len)) = detect_command(effective) else {
        return Ok(effective.to_vec());
    };
    let rest = effective.get(prefix_len..).unwrap_or_default();
    if has_help_flag(rest) {
        return Ok(effective.to_vec());
    }
    let Some(loc) = resolve_location_from_env() else {
        return Ok(effective.to_vec());
    };
    match std::fs::metadata(&loc.path) {
        Ok(_) => {}
        Err(e) if !loc.required && e.kind() == io::ErrorKind::NotFound => {
            return Ok(effective.to_vec());
        }
        Err(e) => {
            return Err(Error::Usage(format!(
                "cannot read defaults config `{}`: {e}",
                loc.path.display()
            )));
        }
    }
    let cfg = DefaultConfig::load_from_path(&loc.path)?;
    let args = cfg.apply_to_args(effective);
    set_limits(cfg.limits);
    Ok(args)
}

fn strip_leading_no_defaults(args: &[String]) -> (bool, &[String]) {
    if args.first().map(String::as_str) == Some("--no-defaults") {
        (true, args.get(1..).unwrap_or_default())
    } else {
        (false, args)
    }
}

fn env_disables_defaults() -> bool {
    let Some(val) = std::env::var_os("DEXRS_NO_DEFAULTS") else {
        return false;
    };
    let s = val.to_string_lossy();
    let trimmed = s.trim();
    !trimmed.is_empty() && trimmed != "0" && !trimmed.eq_ignore_ascii_case("false")
}

fn resolve_location_from_env() -> Option<ConfigLocation> {
    if let Some(explicit) = std::env::var_os("DEXRS_CONFIG") {
        if !explicit.is_empty() {
            return Some(ConfigLocation {
                path: PathBuf::from(explicit),
                required: true,
            });
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg);
        if p.is_absolute() {
            return Some(ConfigLocation {
                path: p.join("dexrs").join("default.toml"),
                required: false,
            });
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(home);
        if p.is_absolute() {
            return Some(ConfigLocation {
                path: p.join(".config").join("dexrs").join("default.toml"),
                required: false,
            });
        }
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let p = PathBuf::from(appdata);
        if p.is_absolute() {
            return Some(ConfigLocation {
                path: p.join("dexrs").join("default.toml"),
                required: false,
            });
        }
    }
    None
}

fn normalize_command_key(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn detect_command(args: &[String]) -> Option<(&'static str, usize)> {
    let first = args.first()?.as_str();
    match first {
        "info" => Some(("info", 1)),
        "dump" => Some(("dump", 1)),
        "disasm" => Some(("disasm", 1)),
        "classset" => Some(("classset", 1)),
        "decompile" => Some(("decompile", 1)),
        "export" => Some(("export", 1)),
        "eval" => Some(("eval", 1)),
        "unpack" => Some(("unpack", 1)),
        "lsp" => Some(("lsp", 1)),
        "mcp" => Some(("mcp", 1)),
        "serve" => Some(("serve", 1)),
        "vm" => {
            if args.get(1).map(String::as_str) == Some("classes") {
                Some(("vm classes", 2))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn has_help_flag(args: &[String]) -> bool {
    for arg in args {
        if arg == "--" {
            break;
        }
        if arg == "-h" || arg == "--help" {
            return true;
        }
    }
    false
}

fn extract_option_value(args: &[String], target: &str) -> Option<String> {
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        if arg == "--" {
            break;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (arg, None),
        };
        if name == target {
            return inline.or_else(|| iter.next()).map(str::to_owned);
        }
        if inline.is_none() && name.starts_with('-') && name.len() > 1 && !is_boolean_flag(name) {
            let _ = iter.next();
        }
    }
    None
}

/// Scans top-level keys of a `--config <scenario.toml>` file and inserts the matching CLI flag
/// names into `opts` so scenario-file values beat `~/.config/dexrs/default.toml` defaults while
/// explicit CLI flags still beat both.
fn collect_scenario_config_option_names(path: &Path, opts: &mut HashSet<String>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_DEFAULT_CONFIG_BYTES {
        return;
    }
    let Ok(raw) = std::fs::read_to_string(path) else {
        return;
    };
    for raw_line in raw.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        // Only top-level root keys carry single-value scalar overrides; `[mocks]`/`[vfs]`/`[wires]`
        // and `[[http]]` are repeatable and compose cleanly.
        if line.starts_with('[') && line.ends_with(']') {
            break;
        }
        let Some((k_raw, _)) = split_toml_kv(line) else {
            continue;
        };
        let key = unquote_toml_str(k_raw);
        match key.as_str() {
            "method" => {
                opts.insert("--method".to_owned());
            }
            "class" => {
                opts.insert("--class".to_owned());
            }
            "name" => {
                opts.insert("--name".to_owned());
            }
            "sig" => {
                opts.insert("--sig".to_owned());
            }
            "java" => {
                opts.insert("--java".to_owned());
            }
            "script" => {
                opts.insert("--script".to_owned());
            }
            "device" => {
                opts.insert("--device".to_owned());
            }
            "pkg" | "package" => {
                opts.insert("--pkg".to_owned());
            }
            "fuel" => {
                opts.insert("--fuel".to_owned());
            }
            "depth" => {
                opts.insert("--depth".to_owned());
            }
            "min_sdk" => {
                opts.insert("--min-sdk".to_owned());
            }
            "runidbg" => {
                opts.insert("--runidbg".to_owned());
            }
            "runidbg_path" => {
                opts.insert("--runidbg-path".to_owned());
                opts.insert("--runidbg".to_owned());
            }
            "run_on_create" => {
                opts.insert("--run-on-create".to_owned());
            }
            "app_class" => {
                opts.insert("--app-class".to_owned());
            }
            "dump_artifacts" => {
                opts.insert("--dump-artifacts".to_owned());
            }
            "out_dir" => {
                opts.insert("-o".to_owned());
                opts.insert("--output".to_owned());
            }
            "trace" => {
                opts.insert("--trace".to_owned());
            }
            "trace_program_only" => {
                opts.insert("--trace-program-only".to_owned());
            }
            "trace_limit" => {
                opts.insert("--trace-limit".to_owned());
            }
            "trace_include" => {
                opts.insert("--trace-include".to_owned());
            }
            "trace_exclude" => {
                opts.insert("--trace-exclude".to_owned());
            }
            "ignore_checksum" => {
                opts.insert("--ignore-checksum".to_owned());
            }
            "no_stage2" => {
                opts.insert("--no-stage2".to_owned());
            }
            _ => {}
        }
    }
}

fn collect_user_option_names(args: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        if arg == "--" {
            break;
        }
        if arg.len() <= 1 || !arg.starts_with('-') {
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (arg, None),
        };
        set.insert(name.to_owned());
        if inline.is_none() && !is_boolean_flag(name) {
            let _ = iter.next();
        }
    }
    set
}

fn parse_raw_flag_array(
    cmd: &str,
    items: &[JsonValue],
    source_label: &str,
) -> Result<Vec<DefaultFlag>> {
    let mut raw_tokens = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Some(s) = scalar_to_string(item) else {
            return Err(Error::Usage(format!(
                "{source_label}: `{cmd}.flags[{idx}]` must be a string or number"
            )));
        };
        raw_tokens.push(s);
    }

    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(tok) = raw_tokens.get(i) {
        if !tok.starts_with('-') || tok.len() <= 1 {
            return Err(Error::Usage(format!(
                "{source_label}: `{cmd}.flags` token `{tok}` is not an option flag \
                 (positional arguments are not allowed in default.toml)"
            )));
        }
        if let Some((name, _)) = tok.split_once('=').filter(|(n, _)| n.starts_with("--")) {
            out.push(DefaultFlag {
                name: name.to_owned(),
                tokens: vec![tok.clone()],
            });
            i += 1;
            continue;
        }
        if is_boolean_flag(tok) {
            out.push(DefaultFlag {
                name: tok.clone(),
                tokens: vec![tok.clone()],
            });
            i += 1;
            continue;
        }
        let Some(val) = raw_tokens.get(i + 1) else {
            return Err(Error::Usage(format!(
                "{source_label}: `{cmd}.flags` option `{tok}` is missing its value"
            )));
        };
        out.push(DefaultFlag {
            name: tok.clone(),
            tokens: vec![tok.clone(), val.clone()],
        });
        i += 2;
    }
    Ok(out)
}

fn parse_table_defaults(
    cmd: &str,
    entries: &[(String, JsonValue)],
    source_label: &str,
) -> Result<Vec<DefaultFlag>> {
    let mut out = Vec::new();
    for (raw_key, val) in entries {
        if raw_key == "flags" {
            let JsonValue::Array(items) = val else {
                return Err(Error::Usage(format!(
                    "{source_label}: `{cmd}.flags` must be an array of CLI option strings"
                )));
            };
            out.extend(parse_raw_flag_array(cmd, items, source_label)?);
            continue;
        }
        let flag = normalize_flag_name(raw_key);
        if flag.is_empty() {
            return Err(Error::Usage(format!(
                "{source_label}: `[{cmd}]` contains an empty option key"
            )));
        }
        match val {
            JsonValue::Null | JsonValue::Bool(false) => {}
            JsonValue::Bool(true) => {
                out.push(DefaultFlag {
                    name: flag.clone(),
                    tokens: vec![flag],
                });
            }
            JsonValue::String(_) | JsonValue::Number(_) => {
                let s = scalar_to_string(val).unwrap_or_default();
                out.push(make_value_flag(&flag, &s));
            }
            JsonValue::Array(items) => {
                if flag == "--plugins" {
                    let mut joined = Vec::with_capacity(items.len());
                    for item in items {
                        let Some(s) = scalar_to_string(item) else {
                            return Err(Error::Usage(format!(
                                "{source_label}: `{cmd}.{raw_key}` elements must be strings"
                            )));
                        };
                        joined.push(s);
                    }
                    if !joined.is_empty() {
                        out.push(DefaultFlag {
                            name: flag.clone(),
                            tokens: vec![flag, joined.join(",")],
                        });
                    }
                } else {
                    for item in items {
                        let Some(s) = scalar_to_string(item) else {
                            return Err(Error::Usage(format!(
                                "{source_label}: `{cmd}.{raw_key}` elements must be strings or numbers"
                            )));
                        };
                        out.push(make_value_flag(&flag, &s));
                    }
                }
            }
            JsonValue::Object(map) => {
                for (k, v) in map {
                    let rhs = match v {
                        JsonValue::Bool(b) => b.to_string(),
                        JsonValue::Number(n) => n.clone(),
                        JsonValue::String(_) => {
                            let s = v.as_string().unwrap_or_default();
                            if flag == "--mock" && should_quote_mock_string(&s) {
                                JsonValue::str(&s).to_json()
                            } else {
                                s
                            }
                        }
                        _ => {
                            return Err(Error::Usage(format!(
                                "{source_label}: `{cmd}.{raw_key}.{k}` must be a scalar value"
                            )));
                        }
                    };
                    out.push(DefaultFlag {
                        name: flag.clone(),
                        tokens: vec![flag.clone(), format!("{k}={rhs}")],
                    });
                }
            }
            JsonValue::Scalars(_) => {
                return Err(Error::Usage(format!(
                    "{source_label}: unexpected value in `{cmd}.{raw_key}`"
                )));
            }
        }
    }
    Ok(out)
}

fn normalize_flag_name(raw_key: &str) -> String {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with('-') {
        return trimmed.to_owned();
    }
    let normalized = trimmed.replace('_', "-");
    if normalized.len() == 1 {
        format!("-{normalized}")
    } else {
        format!("--{normalized}")
    }
}

fn make_value_flag(flag: &str, value: &str) -> DefaultFlag {
    if flag == "--kotlin-stripped" {
        return DefaultFlag {
            name: flag.to_owned(),
            tokens: vec![format!("{flag}={value}")],
        };
    }
    DefaultFlag {
        name: flag.to_owned(),
        tokens: vec![flag.to_owned(), value.to_owned()],
    }
}

fn scalar_to_string(v: &JsonValue) -> Option<String> {
    match v {
        JsonValue::String(_) => v.as_string(),
        JsonValue::Number(n) => Some(n.clone()),
        _ => None,
    }
}

fn should_quote_mock_string(s: &str) -> bool {
    const TYPED_PREFIXES: &[&str] = &[
        "z:",
        "b:",
        "s:",
        "c:",
        "i:",
        "j:",
        "f:",
        "d:",
        "str:",
        "null:",
        "file:",
        "text:",
        "bytes:",
        "ints:",
        "longs:",
        "shorts:",
        "chars:",
        "booleans:",
        "floats:",
        "doubles:",
        "strings:",
    ];
    if s.eq_ignore_ascii_case("noop")
        || s == "void"
        || s == "null"
        || s == "true"
        || s == "false"
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        return false;
    }
    !TYPED_PREFIXES.iter().any(|p| s.starts_with(p))
}

/// Flags that take no separate following argument token.
fn is_boolean_flag(flag: &str) -> bool {
    matches!(
        flag,
        "-h" | "--help"
            | "-V"
            | "--version"
            | "--list"
            | "--ignore-checksum"
            | "--no-insns"
            | "--address-labels"
            | "--no-debug-info"
            | "--no-accessor-comments"
            | "--offsets"
            | "--compress"
            | "--resolve-resources"
            | "--rename-short"
            | "--no-tidy"
            | "--compose-plain"
            | "--kotlin-stripped"
            | "--no-jdk-helper"
            | "--no-framework"
            | "--nav"
            | "--no-progress"
            | "--no-silent-logging"
            | "--trace"
            | "--trace-program-only"
            | "--json"
            | "--all"
            | "--runidbg"
            | "--no-stage2"
            | "--run-on-create"
            | "--export-all"
            | "--allow-remote"
    )
}

/// Flags that may be supplied multiple times and therefore compose with defaults instead of
/// conflicting.
fn is_repeatable_flag(cmd: &str, flag: &str) -> bool {
    match flag {
        "--section" => cmd == "dump",
        "-P" | "--kotlin-lib" => matches!(cmd, "decompile" | "export" | "lsp" | "mcp"),
        "--arg" | "--mock" | "--vfs" | "--preset" | "--wire" | "--overlay" | "--setup-call"
        | "--capture-call" | "--mock-http" | "--trace-include" | "--trace-exclude" => {
            matches!(cmd, "eval" | "unpack")
        }
        _ => false,
    }
}

/// Whether `default_flag` should be omitted because the user's explicit CLI flags override or
/// conflict with it.
fn should_suppress(cmd: &str, default_flag: &str, user_opts: &HashSet<String>) -> bool {
    if matches!(cmd, "lsp" | "mcp") && user_opts.contains("--connect") {
        return true;
    }

    if is_repeatable_flag(cmd, default_flag) {
        return false;
    }

    if user_opts.contains(default_flag) {
        return true;
    }

    match default_flag {
        "-o" => user_opts.contains("--output"),
        "--output" => user_opts.contains("-o"),
        "--jdk" => user_opts.contains("--no-jdk-helper"),
        "--no-jdk-helper" => user_opts.contains("--jdk"),
        "--framework" => user_opts.contains("--no-framework"),
        "--no-framework" => user_opts.contains("--framework"),
        "--progress" => user_opts.contains("--no-progress"),
        "--no-progress" => user_opts.contains("--progress"),
        "--method" | "--class" | "--name" | "--sig" | "--java" | "--script" if cmd == "eval" => [
            "--method", "--class", "--name", "--sig", "--java", "--script",
        ]
        .iter()
        .any(|f| user_opts.contains(*f)),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Zero-dependency TOML parser for `default.toml`
// ---------------------------------------------------------------------------

fn parse_defaults_toml(text: &str, source_label: &str) -> Result<JsonValue> {
    let mut sections: Vec<(String, Vec<(String, JsonValue)>)> = Vec::new();
    let mut current: Option<(String, Option<String>)> = None;

    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0usize;
    while let Some(&raw_line) = lines.get(idx) {
        let line_no = idx + 1;
        idx += 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let header = line
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or("")
                .trim();
            if header.starts_with('[') || header.is_empty() {
                return Err(Error::Usage(format!(
                    "{source_label}:{line_no}: unsupported TOML table header `{line}`"
                )));
            }
            let (cmd, sub) = parse_toml_section_header(header, source_label, line_no)?;
            ensure_section(&mut sections, &cmd);
            if let Some(ref sub_key) = sub {
                ensure_subtable(&mut sections, &cmd, sub_key, source_label, line_no)?;
            }
            current = Some((cmd, sub));
            continue;
        }

        let Some((cmd, sub)) = current.as_ref() else {
            return Err(Error::Usage(format!(
                "{source_label}:{line_no}: key-value entry must appear under a `[<command>]` table"
            )));
        };

        let Some((k_raw, v_start)) = split_toml_kv(line) else {
            return Err(Error::Usage(format!(
                "{source_label}:{line_no}: expected `key = value`, got `{line}`"
            )));
        };
        let key = unquote_toml_str(k_raw);

        let mut combined = v_start.to_owned();
        while toml_bracket_balance(&combined) > 0 {
            let Some(&next_line) = lines.get(idx) else {
                return Err(Error::Usage(format!(
                    "{source_label}:{line_no}: unterminated array or inline table for `{key}`"
                )));
            };
            idx += 1;
            let piece = strip_toml_comment(next_line).trim();
            if !piece.is_empty() {
                combined.push(' ');
                combined.push_str(piece);
            }
        }

        let val = parse_toml_value(&combined, source_label, line_no)?;
        insert_section_entry(
            &mut sections,
            cmd,
            sub.as_deref(),
            key,
            val,
            source_label,
            line_no,
        )?;
    }

    Ok(JsonValue::Object(
        sections
            .into_iter()
            .map(|(k, entries)| (k, JsonValue::Object(entries)))
            .collect(),
    ))
}

fn parse_toml_section_header(
    header: &str,
    source_label: &str,
    line_no: usize,
) -> Result<(String, Option<String>)> {
    let parts = split_toml_header_parts(header);
    match parts.as_slice() {
        [only] => Ok((normalize_command_key(only), None)),
        [a, b] if a == "vm" && b == "classes" => Ok(("vm classes".to_owned(), None)),
        [a, b] => Ok((normalize_command_key(a), Some(b.clone()))),
        [a, b, c] if a == "vm" && b == "classes" => Ok(("vm classes".to_owned(), Some(c.clone()))),
        _ => Err(Error::Usage(format!(
            "{source_label}:{line_no}: invalid TOML section `[{header}]`"
        ))),
    }
}

fn ensure_section(sections: &mut Vec<(String, Vec<(String, JsonValue)>)>, cmd: &str) {
    if !sections.iter().any(|(k, _)| k == cmd) {
        sections.push((cmd.to_owned(), Vec::new()));
    }
}

fn ensure_subtable(
    sections: &mut [(String, Vec<(String, JsonValue)>)],
    cmd: &str,
    sub_key: &str,
    source_label: &str,
    line_no: usize,
) -> Result<()> {
    if let Some((_, entries)) = sections.iter_mut().find(|(k, _)| k == cmd) {
        if let Some((_, existing)) = entries.iter().find(|(k, _)| k == sub_key) {
            if !matches!(existing, JsonValue::Object(_)) {
                return Err(Error::Usage(format!(
                    "{source_label}:{line_no}: `[{cmd}.{sub_key}]` conflicts with a non-table value"
                )));
            }
        } else {
            entries.push((sub_key.to_owned(), JsonValue::Object(Vec::new())));
        }
    }
    Ok(())
}

fn insert_section_entry(
    sections: &mut [(String, Vec<(String, JsonValue)>)],
    cmd: &str,
    sub: Option<&str>,
    key: String,
    val: JsonValue,
    source_label: &str,
    line_no: usize,
) -> Result<()> {
    let Some((_, entries)) = sections.iter_mut().find(|(k, _)| k == cmd) else {
        return Ok(());
    };
    if let Some(sub_key) = sub {
        if let Some((_, JsonValue::Object(sub_entries))) =
            entries.iter_mut().find(|(k, _)| k == sub_key)
        {
            if let Some(slot) = sub_entries.iter_mut().find(|(k, _)| k == &key) {
                slot.1 = val;
            } else {
                sub_entries.push((key, val));
            }
        }
        return Ok(());
    }
    if let Some(slot) = entries.iter_mut().find(|(k, _)| k == &key) {
        if matches!(slot.1, JsonValue::Object(_)) && !matches!(val, JsonValue::Object(_)) {
            return Err(Error::Usage(format!(
                "{source_label}:{line_no}: `{cmd}.{key}` conflicts with an existing subtable"
            )));
        }
        slot.1 = val;
    } else {
        entries.push((key, val));
    }
    Ok(())
}

fn parse_toml_value(raw: &str, source_label: &str, line_no: usize) -> Result<JsonValue> {
    let t = raw.trim();
    if t == "true" {
        return Ok(JsonValue::Bool(true));
    }
    if t == "false" {
        return Ok(JsonValue::Bool(false));
    }
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        return Ok(JsonValue::str(&unquote_toml_str(t)));
    }
    if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let elems = split_toml_top_level(inner, ',');
        let mut out = Vec::with_capacity(elems.len());
        for elem in elems {
            let trimmed = elem.trim();
            if !trimmed.is_empty() {
                out.push(parse_toml_value(trimmed, source_label, line_no)?);
            }
        }
        return Ok(JsonValue::Array(out));
    }
    if let Some(inner) = t.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        let pairs = split_toml_top_level(inner, ',');
        let mut out = Vec::with_capacity(pairs.len());
        for pair in pairs {
            let trimmed = pair.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some((k_raw, v_raw)) = split_toml_kv(trimmed) else {
                return Err(Error::Usage(format!(
                    "{source_label}:{line_no}: expected `key = value` inside inline table, got `{trimmed}`"
                )));
            };
            out.push((
                unquote_toml_str(k_raw),
                parse_toml_value(v_raw, source_label, line_no)?,
            ));
        }
        return Ok(JsonValue::Object(out));
    }
    let num_clean: String = t.chars().filter(|&c| c != '_').collect();
    if num_clean.parse::<i64>().is_ok() || num_clean.parse::<f64>().is_ok() {
        return Ok(JsonValue::Number(num_clean));
    }
    Err(Error::Usage(format!(
        "{source_label}:{line_no}: invalid TOML value `{t}` (quote strings with \"...\" or '...')"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{self, Command};
    use crate::jdkhelper::JdkChoice;
    use dexrs_decompile::{OutputTarget, StrippedKotlinMode};

    fn strs(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn limits_are_read_for_every_command() {
        let read = |text: &str| DefaultConfig::parse(text, "t");
        let cfg = read("[limits]\nworker_instructions = 5_000_000\nvfs_files = 0\n").unwrap();
        assert_eq!(cfg.limits.worker_instructions, 5_000_000);
        assert_eq!(cfg.limits.vfs_files as u64, dexrs_plugin::limits::UNLIMITED);
        assert_eq!(cfg.limits.stage2_rounds, Limits::DEFAULT.stage2_rounds);
        for bad in [
            "worker_instruction = 1",
            "vfs_files = -1",
            "vfs_files = \"many\"",
        ] {
            assert!(read(&format!("[limits]\n{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_default_toml_tables_subtables_multiline_arrays_and_flags() {
        let toml = r#"
            # Personal dexrs defaults
            [decompile]
            target = "kotlin"
            kotlin_stripped = "auto"
            resolve-resources = true
            compose-plain = false

            [decompile.P]
            "a.fuel" = 100_000

            [eval]
            device = "pixel8pro"
            fuel = 50_000_000
            preset = [
                "root-clean",
            ]

            [eval.mock]
            "com.pkg.Guard.isRooted()Z" = false
            "com.pkg.Cfg.getKey()Ljava/lang/String;" = "secret"
            "com.analytics.**" = "noop"

            [eval.vfs]
            "/system/bin/su" = "missing"
            "/data/local/tmp/k" = "abc"

            [unpack]
            flags = ["--preset", "dexguard", "--runidbg", "--run-on-create"]

            [vm.classes]
            json = true
        "#;
        let cfg = DefaultConfig::parse(toml, "default.toml").unwrap();

        let dec_args = cfg.apply_to_args(&strs(&["decompile", "app.apk"]));
        assert!(dec_args.contains(&"--target".to_owned()));
        assert!(dec_args.contains(&"kotlin".to_owned()));
        assert!(dec_args.contains(&"--kotlin-stripped=auto".to_owned()));
        assert!(dec_args.contains(&"--resolve-resources".to_owned()));
        assert!(!dec_args.contains(&"--compose-plain".to_owned()));
        assert!(dec_args.contains(&"a.fuel=100000".to_owned()));

        let plugin_cfg =
            DefaultConfig::parse("[decompile]\nplugins = [\"a\", \"b\"]\n", "default.toml")
                .unwrap();
        assert_eq!(
            plugin_cfg.apply_to_args(&strs(&["decompile", "app.apk"])),
            strs(&["decompile", "--plugins", "a,b", "app.apk"])
        );

        let dec_no_plugins = DefaultConfig::parse(
            "[decompile]\ntarget = \"kotlin\"\nkotlin-stripped = \"auto\"\nresolve-resources = true\n",
            "default.toml",
        )
        .unwrap();
        let Command::Decompile(dec) =
            cli::parse(dec_no_plugins.apply_to_args(&strs(&["decompile", "app.apk"]))).unwrap()
        else {
            panic!("expected decompile");
        };
        assert_eq!(dec.target, OutputTarget::Kotlin);
        assert_eq!(dec.kotlin_stripped, StrippedKotlinMode::Auto);
        assert!(dec.resolve_resources);

        let ev_args = cfg.apply_to_args(&strs(&[
            "eval",
            "app.apk",
            "--device",
            "s24ultra",
            "--method",
            "La/B;->c()V",
        ]));
        let Command::Eval(ev) = cli::parse(&ev_args).unwrap() else {
            panic!("expected eval");
        };
        assert_eq!(ev.device.as_deref(), Some("s24ultra"));
        assert_eq!(ev.fuel, 50_000_000);
        assert!(ev.wildcard_mocks.iter().any(|w| w == "com.analytics.**"));
        assert!(ev.mocks.iter().any(|m| &*m.member.name == "getKey"));
        assert!(
            ev.vfs_seeds
                .iter()
                .any(|(p, v)| p == "/system/bin/su" && v.is_none())
        );
        assert!(
            ev.vfs_seeds
                .iter()
                .any(|(p, v)| p == "/data/local/tmp/k" && v.is_some())
        );

        let unpack_args = cfg.apply_to_args(&strs(&["unpack", "app.apk", "-o", "out"]));
        let Command::Unpack(unp) = cli::parse(&unpack_args).unwrap() else {
            panic!("expected unpack");
        };
        assert!(unp.use_runidbg);
        assert!(unp.run_on_create);

        let vm_args = cfg.apply_to_args(&strs(&["vm", "classes", "--filter", "Locale"]));
        let Command::VmClasses { filter, json, .. } = cli::parse(&vm_args).unwrap() else {
            panic!("expected vm classes");
        };
        assert_eq!(filter.as_deref(), Some("Locale"));
        assert!(json);
    }

    #[test]
    fn cli_overrides_single_value_and_mutually_exclusive_defaults() {
        let toml = r#"
            [eval]
            device = "pixel8pro"
            fuel = 50_000_000
            jdk = "/opt/jdk"
            preset = ["root-clean"]
            vfs = { "/system/bin/su" = "missing", "/data/local/tmp/k" = "abc" }
        "#;
        let cfg = DefaultConfig::parse(toml, "default.toml").unwrap();

        let expanded = cfg.apply_to_args(&strs(&[
            "eval",
            "app.apk",
            "--device",
            "s24ultra",
            "--fuel",
            "12345",
            "--no-jdk-helper",
            "--preset",
            "telemetry-noop",
            "--method",
            "La/B;->c()V",
        ]));
        let Command::Eval(ev) = cli::parse(&expanded).unwrap() else {
            panic!("expected eval");
        };
        assert_eq!(ev.device.as_deref(), Some("s24ultra"));
        assert_eq!(ev.fuel, 12_345);
        assert_eq!(ev.jdk, JdkChoice::Off);
        assert!(
            ev.vfs_seeds
                .iter()
                .any(|(p, v)| p == "/data/local/tmp/k" && v.is_some())
        );
        assert!(
            ev.vfs_seeds
                .iter()
                .any(|(p, v)| p == "/system/bin/su" && v.is_none())
        );
        assert!(ev.wildcard_mocks.iter().any(|w| w.contains("sentry")));
    }

    #[test]
    fn no_defaults_help_and_lsp_connect_bypass_defaults() {
        let toml = r#"
            [lsp]
            target = "kotlin"
            plugins = ["string-decrypt"]

            [eval]
            device = "pixel8pro"
            fuel = 999
        "#;
        let cfg = DefaultConfig::parse(toml, "default.toml").unwrap();

        let bypassed = cfg.apply_to_args(&strs(&[
            "--no-defaults",
            "eval",
            "app.apk",
            "--method",
            "La/B;->c()V",
        ]));
        let Command::Eval(ev) = cli::parse(&bypassed).unwrap() else {
            panic!("expected eval");
        };
        assert!(ev.device.is_none());

        let lsp_conn = cfg.apply_to_args(&strs(&["lsp", "--connect", "/run/dexrs/lsp.sock"]));
        let Command::Lsp(lsp) = cli::parse(&lsp_conn).unwrap() else {
            panic!("expected lsp");
        };
        assert_eq!(lsp.connect, Some(PathBuf::from("/run/dexrs/lsp.sock")));

        let help = cfg.apply_to_args(&strs(&["eval", "--help"]));
        assert_eq!(help, strs(&["eval", "--help"]));
    }

    #[test]
    fn rejects_unknown_command_positional_tokens_and_root_keys() {
        let err = DefaultConfig::parse("device = \"pixel8pro\"\n", "default.toml").unwrap_err();
        assert!(err.to_string().contains("[<command>]"));

        let err2 = DefaultConfig::parse("[bogus]\nfoo = true\n", "default.toml").unwrap_err();
        assert!(err2.to_string().contains("unknown command `bogus`"));

        let err3 =
            DefaultConfig::parse("[eval]\nflags = [\"app.apk\"]\n", "default.toml").unwrap_err();
        assert!(err3.to_string().contains("positional arguments"));
    }

    #[test]
    fn scenario_config_overrides_default_toml_while_cli_overrides_both() {
        let dir = std::env::temp_dir().join(format!("dexrs-defaults-prec-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let scenario = dir.join("scenario.toml");
        std::fs::write(
            &scenario,
            "apk = \"target.apk\"\nmethod = \"La/B;->c()V\"\ndevice = \"s24ultra\"\nfuel = 2_000_000\n",
        )
        .unwrap();

        let cfg = DefaultConfig::parse(
            "[eval]\ndevice = \"pixel8pro\"\nfuel = 50_000_000\nmin-sdk = 31\n",
            "default.toml",
        )
        .unwrap();

        // Scenario beats default.toml (`device=s24ultra`, `fuel=2_000_000`), while unset
        // `min-sdk=31` still comes from default.toml, and explicit CLI `--fuel 777` beats both.
        let expanded = cfg.apply_to_args(&strs(&[
            "eval",
            "--config",
            scenario.to_str().unwrap(),
            "--fuel",
            "777",
        ]));
        let Command::Eval(ev) = cli::parse(&expanded).unwrap() else {
            panic!("expected eval");
        };
        assert_eq!(ev.device.as_deref(), Some("s24ultra"));
        assert_eq!(ev.fuel, 777);
        assert_eq!(ev.min_sdk, Some(31));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
