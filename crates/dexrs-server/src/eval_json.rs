//! Shared JSON argument parsing and response formatting for interactive method evaluation
//! (`eval_method` MCP tool and `dexrs/eval` LSP extension, `docs/VM.md` §3).
//!
//! Kept strictly decoupled from `dexrs-vm`: converts directly between [`dexrs_json::JsonValue`]
//! and `dexrs_plugin`'s neutral wire/evaluation types ([`WireValue`], [`WireArray`], [`MemberRef`],
//! [`EvalMock`], [`EvalCallerOverride`], [`EvalResponse`]).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use dexrs_json::JsonValue;
use dexrs_plugin::{
    EvalArtifact, EvalCallerOverride, EvalCapturedEvent, EvalHttpMock, EvalMethodOverride,
    EvalMissingEnv, EvalMock, EvalOverlay, EvalPresetBundle, EvalReport, EvalResponse,
    EvalSessionCloseResult, EvalSessionOpenResult, EvalSetupCall, EvalStaticChange, EvalStatus,
    EvalTraceEntry, EvalWire, KNOWN_EVAL_PRESETS, MemberRef, VfsSeedList, WireArray, WireValue,
    expand_eval_presets, is_reference_descriptor, is_type_descriptor,
};

use crate::index_ext::parse_hex_bytes_bounded;

/// Default `use_jdk_helper` setting for MCP `eval_method` and LSP `dexrs/eval`.
pub const DEFAULT_USE_JDK_HELPER: bool = true;

/// Default `silent_logging` setting for MCP `eval_method` and LSP `dexrs/eval`.
pub const DEFAULT_SILENT_LOGGING: bool = true;

/// Maximum number of arguments accepted in a single evaluation request.
pub const MAX_EVAL_ARGS: usize = 64;

/// Maximum number of member mocks accepted in a single evaluation request.
pub const MAX_EVAL_MOCKS: usize = 64;

/// Maximum number of declarative method wires accepted in a single evaluation request.
pub const MAX_EVAL_WIRES: usize = 64;

/// Maximum number of non-mutating overlays accepted in a single evaluation request.
pub const MAX_EVAL_OVERLAYS: usize = 8;

/// Maximum byte length of an inline `.java` overlay source string (256 KiB).
pub const MAX_EVAL_INLINE_JAVA_BYTES: usize = 256 * 1024;

/// Supported Android device profile presets accepted by `eval_method` / `dexrs/eval`.
pub const VALID_EVAL_DEVICES: &[&str] = &["pixel8pro", "pixel5", "s24ultra", "xiaomi14"];

/// Supported composable sandbox environment preset bundles accepted by `eval_method` /
/// `eval_session_open` / `dexrs/eval` (single source of truth in `dexrs_plugin`).
pub const VALID_EVAL_PRESETS: &[&str] = KNOWN_EVAL_PRESETS;

/// Maximum number of `presets` entries accepted per request.
pub const MAX_EVAL_PRESETS: usize = 16;

/// Maximum number of `wildcard_mocks` patterns accepted per request.
pub const MAX_EVAL_WILDCARD_MOCKS: usize = 64;

/// Maximum number of `vfs_seeds` path entries accepted per request.
pub const MAX_EVAL_VFS_SEEDS: usize = 64;

/// Maximum byte length of a single `vfs_seeds` file payload (256 KiB).
pub const MAX_EVAL_VFS_SEED_BYTES: usize = 256 * 1024;

/// Maximum cumulative byte length across all `vfs_seeds` payloads in one request (2 MiB).
pub const MAX_EVAL_TOTAL_VFS_SEED_BYTES: usize = 2 * 1024 * 1024;

/// Maximum byte length of a VFS seed path.
const MAX_EVAL_VFS_PATH_BYTES: usize = 4096;

/// Maximum byte length of a `package_override` string.
pub const MAX_EVAL_PACKAGE_NAME_LEN: usize = 256;

/// Maximum byte length accepted for an explicit `runidbg_path` string.
pub const MAX_EVAL_RUNIDBG_PATH_BYTES: usize = 4096;

/// Maximum number of ordered setup calls accepted in a single evaluation request.
pub const MAX_EVAL_SETUP_CALLS: usize = 16;

/// Default maximum call-trace entries recorded when `trace_limit` is omitted (`8_192`).
pub const DEFAULT_EVAL_TRACE_LIMIT: usize = dexrs_plugin::DEFAULT_EVAL_TRACE_LIMIT;

/// Hard upper bound on `trace_limit` enforced on remote/restricted servers
/// (`allow_host_overlay_paths == false`) to prevent out-of-memory denial-of-service via unbounded traces.
pub const MAX_REMOTE_TRACE_LIMIT: usize = 32_768;

/// Maximum number of `trace_include` or `trace_exclude` patterns accepted per request.
pub const MAX_EVAL_TRACE_FILTERS: usize = 32;

/// Maximum byte length of a single `trace_include` or `trace_exclude` pattern.
pub const MAX_EVAL_TRACE_FILTER_LEN: usize = 512;

/// Minimum accepted Android API level for `min_sdk`.
pub const MIN_EVAL_SDK: u32 = 1;

/// Maximum accepted Android API level for `min_sdk`.
pub const MAX_EVAL_SDK: u32 = 1000;

/// Maximum missing-environment diagnostics rendered inline in an evaluation response.
const MAX_INLINE_MISSING_ENV: usize = 64;

/// Maximum captured binary artifacts rendered inline in an evaluation response.
pub const MAX_INLINE_ARTIFACTS: usize = 64;

/// Maximum raw byte length of a single captured artifact inlined as `"base64"` (256 KiB);
/// larger payloads omit `"base64"` and set `"base64_truncated": true`.
pub const MAX_INLINE_ARTIFACT_B64_BYTES: usize = 256 * 1024;

/// Maximum cumulative raw byte length across all captured artifacts inlined as `"base64"` in a
/// single evaluation response (2 MiB); once exhausted, subsequent payloads omit `"base64"` and
/// set `"base64_truncated": true`.
pub const MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES: usize = 2 * 1024 * 1024;

/// Maximum captured runtime events rendered inline in an evaluation response.
pub const MAX_INLINE_EVENTS: usize = 128;

/// Maximum raw byte length of a single captured event body inlined as `"body_base64"` (64 KiB);
/// larger payloads omit `"body_base64"` and set `"body_base64_truncated": true`.
pub const MAX_INLINE_EVENT_BODY_BYTES: usize = 64 * 1024;

/// Maximum cumulative raw byte length across all captured event bodies inlined as `"body_base64"`
/// in a single evaluation response (1 MiB); once exhausted, subsequent payloads omit
/// `"body_base64"` and set `"body_base64_truncated": true`.
pub const MAX_TOTAL_INLINE_EVENT_BODY_BYTES: usize = 1024 * 1024;

/// Maximum number of `capture_calls` method descriptor/substring patterns accepted per request.
pub const MAX_CAPTURE_CALL_PATTERNS: usize = 32;

/// Maximum number of `http_mocks` entries accepted per request.
pub const MAX_HTTP_MOCKS: usize = 32;

/// Maximum response body byte length accepted for a single `http_mocks` entry (256 KiB).
pub const MAX_HTTP_MOCK_BODY_BYTES: usize = 256 * 1024;

/// Maximum byte length accepted for an HTTP mock `url_prefix` string.
const MAX_HTTP_MOCK_URL_PREFIX_BYTES: usize = 4096;

/// Maximum UTF-16 code units accepted in a single input string argument (1 Mi code units).
pub const MAX_EVAL_STRING_CHARS: usize = 1_048_576;

/// Maximum number of elements accepted in a single or cumulative input array argument (1 Mi elements).
pub const MAX_EVAL_ARRAY_ELEMENTS: usize = 1024 * 1024;

/// Maximum decoded byte length accepted for a single or cumulative input `byte[]` argument (4 MiB).
pub const MAX_EVAL_BYTE_ARRAY_LEN: usize = 4 * 1024 * 1024;

/// Maximum UTF-16 code units rendered inline for a returned string before truncating.
const MAX_INLINE_STRING_UNITS: usize = 65_536;

/// Maximum bytes rendered inline (hex/base64) for a returned `byte[]` before truncating.
const MAX_INLINE_BYTES: usize = 4096;

/// Maximum elements rendered inline for a returned non-byte array before truncating.
const MAX_INLINE_ARRAY_ITEMS: usize = 256;

/// Maximum stack-trace frames rendered inline in an evaluation response.
const MAX_INLINE_STACK_FRAMES: usize = 256;

/// Maximum mutated-static entries rendered inline in an evaluation response.
const MAX_INLINE_STATIC_CHANGES: usize = 256;

/// Maximum recursion depth when parsing or formatting nested array values.
const MAX_NESTING_DEPTH: usize = 16;

struct EvalParseBudget {
    remaining_array_elements: usize,
    remaining_byte_elements: usize,
}

impl EvalParseBudget {
    const fn new() -> Self {
        Self {
            remaining_array_elements: MAX_EVAL_ARRAY_ELEMENTS,
            remaining_byte_elements: MAX_EVAL_BYTE_ARRAY_LEN,
        }
    }

    fn consume_array_elements(&mut self, count: usize, ty: &str) -> Result<(), String> {
        if count > MAX_EVAL_ARRAY_ELEMENTS {
            return Err(format!(
                "`{ty}` length {count} exceeds limit of {MAX_EVAL_ARRAY_ELEMENTS}"
            ));
        }
        if count > self.remaining_array_elements {
            return Err(format!(
                "cumulative array elements exceed limit of {MAX_EVAL_ARRAY_ELEMENTS}"
            ));
        }
        self.remaining_array_elements -= count;
        Ok(())
    }

    fn consume_byte_elements(&mut self, count: usize, ty: &str) -> Result<(), String> {
        if count > MAX_EVAL_BYTE_ARRAY_LEN {
            return Err(format!(
                "`{ty}` length {count} exceeds limit of {MAX_EVAL_BYTE_ARRAY_LEN} bytes"
            ));
        }
        if count > self.remaining_byte_elements {
            return Err(format!(
                "cumulative byte array length exceeds limit of {MAX_EVAL_BYTE_ARRAY_LEN} bytes"
            ));
        }
        self.remaining_byte_elements -= count;
        Ok(())
    }
}

fn json_array_len(v: &JsonValue) -> Option<usize> {
    match v {
        JsonValue::Array(items) => Some(items.len()),
        JsonValue::Scalars(list) => Some(list.len()),
        _ => None,
    }
}

fn check_string_len(len: usize) -> Result<(), String> {
    if len > MAX_EVAL_STRING_CHARS {
        return Err(format!(
            "string length {len} exceeds limit of {MAX_EVAL_STRING_CHARS} UTF-16 code units"
        ));
    }
    Ok(())
}

/// Parses a JSON array of evaluation arguments into [`WireValue`]s.
pub fn parse_eval_args(v: &JsonValue) -> Result<Vec<WireValue>, String> {
    let Some(len) = json_array_len(v) else {
        return Err("`args` must be a JSON array".to_owned());
    };
    if len > MAX_EVAL_ARGS {
        return Err(format!(
            "`args` length {len} exceeds limit of {MAX_EVAL_ARGS}"
        ));
    }
    let items = v.items();
    let mut budget = EvalParseBudget::new();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let val = parse_eval_arg_at(item, 0, &mut budget)
            .map_err(|e| format!("invalid argument at `args[{idx}]`: {e}"))?;
        out.push(val);
    }
    Ok(out)
}

/// Parses a single evaluation argument from JSON into a [`WireValue`].
///
/// Accepts:
/// - `null` -> `WireValue::Null("Ljava/lang/Object;")`
/// - `bool` -> `WireValue::Boolean(b)`
/// - JSON number -> `WireValue::Int(n)`, `WireValue::Long(n)` if out of `i32` range, or
///   `WireValue::Double(f.to_bits())` if fractional
/// - JSON string -> `WireValue::String` (preserving UTF-16 code units)
/// - Typed JSON objects (`{"type": "byte"|"short"|"char"|"int"|"long"|"float"|"double"|"boolean"|"string"|"class"|"null"|"byte[]"|"int[]"|"char[]"|"short[]"|"long[]"|"boolean[]"|"float[]"|"double[]"|"String[]", ...}`)
/// - Canonical `dexrs-plugin` wire objects (`{"t": ...}`) when `"type"` is absent (scalars/arrays only; `object` recipes are rejected)
pub fn parse_eval_arg(v: &JsonValue) -> Result<WireValue, String> {
    let mut budget = EvalParseBudget::new();
    parse_eval_arg_at(v, 0, &mut budget)
}

fn parse_eval_arg_at(
    v: &JsonValue,
    depth: usize,
    budget: &mut EvalParseBudget,
) -> Result<WireValue, String> {
    if depth >= MAX_NESTING_DEPTH {
        return Err("argument nesting exceeds maximum depth".to_owned());
    }
    match v {
        JsonValue::Null => Ok(WireValue::Null("Ljava/lang/Object;".into())),
        JsonValue::Bool(b) => Ok(WireValue::Boolean(*b)),
        JsonValue::String(units) => {
            check_string_len(units.len())?;
            Ok(WireValue::String(units.clone().into_boxed_slice()))
        }
        JsonValue::Number(raw) => parse_untyped_number(raw),
        JsonValue::Array(_) | JsonValue::Scalars(_) => Err(
            "bare JSON arrays are ambiguous; wrap them in a typed object such as `{\"type\":\"int[]\",\"values\":[...]}` or `{\"type\":\"String[]\",\"values\":[...]}`".to_owned(),
        ),
        JsonValue::Object(_) => parse_typed_object(v, depth, budget),
    }
}

fn parse_untyped_number(raw: &str) -> Result<WireValue, String> {
    if let Ok(n) = raw.parse::<i64>() {
        if let Ok(i) = i32::try_from(n) {
            return Ok(WireValue::Int(i));
        }
        return Ok(WireValue::Long(n));
    }
    let f = raw
        .parse::<f64>()
        .map_err(|_| format!("invalid JSON number `{raw}`"))?;
    if !f.is_finite() {
        return Err(format!("non-finite numeric argument `{raw}`"));
    }
    Ok(WireValue::Double(f.to_bits()))
}

fn precheck_canonical_wire_json(
    v: &JsonValue,
    depth: usize,
    budget: &mut EvalParseBudget,
) -> Result<(), String> {
    if depth >= MAX_NESTING_DEPTH {
        return Err("argument nesting exceeds maximum depth".to_owned());
    }
    if !matches!(v, JsonValue::Object(_)) {
        return Ok(());
    }
    let Some(t) = v.get("t").and_then(JsonValue::as_string) else {
        return Ok(());
    };
    if t == "object" {
        return Err(
            "canonical wire `object` recipes are not allowed in evaluation arguments".to_owned(),
        );
    }
    if t == "string" {
        if let Some(units) = v.get("v").and_then(JsonValue::as_utf16) {
            check_string_len(units.len())?;
        }
        return Ok(());
    }
    if t.starts_with('[') {
        if let Some(arr_val) = v.get("v") {
            if let Some(len) = json_array_len(arr_val) {
                if t == "[B" {
                    budget.consume_byte_elements(len, "[B")?;
                } else {
                    budget.consume_array_elements(len, &t)?;
                    if t.starts_with("[L") || t.starts_with("[[") {
                        if let JsonValue::Array(items) = arr_val {
                            for item in items {
                                precheck_canonical_wire_json(item, depth + 1, budget)?;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn validate_canonical_wire_value(val: &WireValue, depth: usize) -> Result<(), String> {
    if depth >= MAX_NESTING_DEPTH {
        return Err("argument nesting exceeds maximum depth".to_owned());
    }
    match val {
        WireValue::Object { .. } => Err(
            "canonical wire `object` recipes are not allowed in evaluation arguments".to_owned(),
        ),
        WireValue::String(units) => check_string_len(units.len()),
        WireValue::Array(arr) => match arr {
            WireArray::Byte(xs) => {
                if xs.len() > MAX_EVAL_BYTE_ARRAY_LEN {
                    return Err(format!(
                        "`[B` length {} exceeds limit of {MAX_EVAL_BYTE_ARRAY_LEN} bytes",
                        xs.len()
                    ));
                }
                Ok(())
            }
            WireArray::Boolean(xs) => check_single_array_len(xs.len(), "[Z"),
            WireArray::Char(xs) => check_single_array_len(xs.len(), "[C"),
            WireArray::Short(xs) => check_single_array_len(xs.len(), "[S"),
            WireArray::Int(xs) => check_single_array_len(xs.len(), "[I"),
            WireArray::Long(xs) => check_single_array_len(xs.len(), "[J"),
            WireArray::Float(xs) => check_single_array_len(xs.len(), "[F"),
            WireArray::Double(xs) => check_single_array_len(xs.len(), "[D"),
            WireArray::Ref { ty, items } => {
                check_single_array_len(items.len(), ty)?;
                for item in items {
                    validate_canonical_wire_value(item, depth + 1)?;
                }
                Ok(())
            }
        },
        WireValue::Int(_)
        | WireValue::Long(_)
        | WireValue::Float(_)
        | WireValue::Double(_)
        | WireValue::Boolean(_)
        | WireValue::Char(_)
        | WireValue::Byte(_)
        | WireValue::Short(_)
        | WireValue::Class(_)
        | WireValue::Null(_)
        | WireValue::Unknown { .. } => Ok(()),
    }
}

fn check_single_array_len(len: usize, ty: &str) -> Result<(), String> {
    if len > MAX_EVAL_ARRAY_ELEMENTS {
        return Err(format!(
            "`{ty}` length {len} exceeds limit of {MAX_EVAL_ARRAY_ELEMENTS}"
        ));
    }
    Ok(())
}

fn parse_typed_object(
    obj: &JsonValue,
    depth: usize,
    budget: &mut EvalParseBudget,
) -> Result<WireValue, String> {
    if obj.get("type").is_none() && obj.get("t").is_some() {
        precheck_canonical_wire_json(obj, depth, budget)?;
        let val = WireValue::from_json(obj).map_err(|e| e.to_string())?;
        validate_canonical_wire_value(&val, depth)?;
        return Ok(val);
    }

    let ty = obj
        .get("type")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| {
            "typed argument object must include a string `type` field (for example `{\"type\":\"byte[]\",\"hex\":\"deadbeef\"}`)".to_owned()
        })?;

    match ty.as_str() {
        "null" => {
            let cls = match obj.get("class").or_else(|| obj.get("value")) {
                None | Some(JsonValue::Null) => "Ljava/lang/Object;".to_owned(),
                Some(v) => {
                    let s = v
                        .as_string()
                        .ok_or_else(|| "`null` type `class` must be a string".to_owned())?;
                    normalize_ref_descriptor(&s)?
                }
            };
            Ok(WireValue::Null(cls.into_boxed_str()))
        }
        "boolean" | "Z" => {
            let val = require_field(obj, "value", &ty)?;
            let b = val
                .as_bool()
                .ok_or_else(|| "boolean `value` must be true or false".to_owned())?;
            Ok(WireValue::Boolean(b))
        }
        "byte" | "B" => {
            let val = require_field(obj, "value", &ty)?;
            parse_byte_value(val).map(WireValue::Byte)
        }
        "short" | "S" => {
            let val = require_field(obj, "value", &ty)?;
            parse_i16_value(val).map(WireValue::Short)
        }
        "char" | "C" => {
            let val = require_field(obj, "value", &ty)?;
            parse_char_value(val).map(WireValue::Char)
        }
        "int" | "I" => {
            let val = require_field(obj, "value", &ty)?;
            parse_i32_value(val).map(WireValue::Int)
        }
        "long" | "J" => {
            let val = require_field(obj, "value", &ty)?;
            parse_i64_value(val).map(WireValue::Long)
        }
        "float" | "F" => {
            if let Some(bits_val) = obj.get("bits") {
                let bits = parse_u32_bits_value(bits_val)?;
                return Ok(WireValue::Float(bits));
            }
            let val = require_field(obj, "value", &ty)?;
            parse_f32_value(val).map(|f| WireValue::Float(f.to_bits()))
        }
        "double" | "D" => {
            if let Some(bits_val) = obj.get("bits") {
                let bits = parse_u64_bits_value(bits_val)?;
                return Ok(WireValue::Double(bits));
            }
            let val = require_field(obj, "value", &ty)?;
            parse_f64_value(val).map(|d| WireValue::Double(d.to_bits()))
        }
        "string" | "String" | "Ljava/lang/String;" => {
            let val = require_field(obj, "value", &ty)?;
            let units = val
                .as_utf16()
                .ok_or_else(|| "string `value` must be a JSON string".to_owned())?;
            check_string_len(units.len())?;
            Ok(WireValue::String(units.to_vec().into_boxed_slice()))
        }
        "class" | "Class" | "Ljava/lang/Class;" => {
            let val = require_field(obj, "value", &ty)?;
            let raw = val
                .as_string()
                .ok_or_else(|| "class `value` must be a type descriptor string".to_owned())?;
            let desc = normalize_type_descriptor(&raw)?;
            Ok(WireValue::Class(desc.into_boxed_str()))
        }
        "byte[]" | "[B" => parse_byte_array(obj, budget).map(WireValue::Array),
        "boolean[]" | "[Z" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let b = item
                    .as_bool()
                    .ok_or_else(|| format!("`boolean[]` element [{idx}] must be a boolean"))?;
                out.push(b);
            }
            Ok(WireValue::Array(WireArray::Boolean(out)))
        }
        "char[]" | "[C" => {
            if let Some(val) = obj.get("value") {
                if obj.get("values").is_some() {
                    return Err("`char[]` accepts either `values` or `value`, not both".to_owned());
                }
                let units = val
                    .as_utf16()
                    .ok_or_else(|| "`char[]` `value` must be a JSON string".to_owned())?;
                budget.consume_array_elements(units.len(), "char[]")?;
                return Ok(WireValue::Array(WireArray::Char(units.to_vec())));
            }
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let c =
                    parse_char_value(item).map_err(|e| format!("`char[]` element [{idx}]: {e}"))?;
                out.push(c);
            }
            Ok(WireValue::Array(WireArray::Char(out)))
        }
        "short[]" | "[S" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let n =
                    parse_i16_value(item).map_err(|e| format!("`short[]` element [{idx}]: {e}"))?;
                out.push(n);
            }
            Ok(WireValue::Array(WireArray::Short(out)))
        }
        "int[]" | "[I" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let n =
                    parse_i32_value(item).map_err(|e| format!("`int[]` element [{idx}]: {e}"))?;
                out.push(n);
            }
            Ok(WireValue::Array(WireArray::Int(out)))
        }
        "long[]" | "[J" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let n =
                    parse_i64_value(item).map_err(|e| format!("`long[]` element [{idx}]: {e}"))?;
                out.push(n);
            }
            Ok(WireValue::Array(WireArray::Long(out)))
        }
        "float[]" | "[F" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let f =
                    parse_f32_value(item).map_err(|e| format!("`float[]` element [{idx}]: {e}"))?;
                out.push(f.to_bits());
            }
            Ok(WireValue::Array(WireArray::Float(out)))
        }
        "double[]" | "[D" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let d = parse_f64_value(item)
                    .map_err(|e| format!("`double[]` element [{idx}]: {e}"))?;
                out.push(d.to_bits());
            }
            Ok(WireValue::Array(WireArray::Double(out)))
        }
        "String[]" | "string[]" | "[Ljava/lang/String;" => {
            let items = require_array_values(obj, &ty, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                match item {
                    JsonValue::Null => out.push(WireValue::Null("Ljava/lang/String;".into())),
                    JsonValue::String(units) => {
                        check_string_len(units.len())
                            .map_err(|e| format!("`String[]` element [{idx}]: {e}"))?;
                        out.push(WireValue::String(units.clone().into_boxed_slice()));
                    }
                    _ => {
                        return Err(format!(
                            "`String[]` element [{idx}] must be a string or null"
                        ));
                    }
                }
            }
            Ok(WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: out,
            }))
        }
        other if other.starts_with('[') && is_reference_descriptor(other) => {
            let items = require_array_values(obj, other, budget)?;
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.iter().enumerate() {
                let elem = parse_eval_arg_at(item, depth + 1, budget)
                    .map_err(|e| format!("`{other}` element [{idx}]: {e}"))?;
                out.push(elem);
            }
            Ok(WireValue::Array(WireArray::Ref {
                ty: other.into(),
                items: out,
            }))
        }
        other => Err(format!("unsupported argument type `{other}`")),
    }
}

fn require_field<'a>(obj: &'a JsonValue, key: &str, ty: &str) -> Result<&'a JsonValue, String> {
    obj.get(key)
        .ok_or_else(|| format!("typed `{ty}` argument requires `{key}` field"))
}

fn require_array_values<'a>(
    obj: &'a JsonValue,
    ty: &str,
    budget: &mut EvalParseBudget,
) -> Result<&'a [JsonValue], String> {
    let val = require_field(obj, "values", ty)?;
    let Some(len) = json_array_len(val) else {
        return Err(format!(
            "typed `{ty}` argument `values` must be a JSON array"
        ));
    };
    budget.consume_array_elements(len, ty)?;
    Ok(val.items())
}

fn parse_byte_array(obj: &JsonValue, budget: &mut EvalParseBudget) -> Result<WireArray, String> {
    let b64 = obj.get("base64");
    let hex = obj.get("hex");
    let values = obj.get("values");
    let modes =
        usize::from(b64.is_some()) + usize::from(hex.is_some()) + usize::from(values.is_some());
    if modes == 0 {
        return Err("`byte[]` argument requires one of `base64`, `hex`, or `values`".to_owned());
    }
    if modes > 1 {
        return Err(
            "`byte[]` argument must specify only one of `base64`, `hex`, or `values`".to_owned(),
        );
    }
    if let Some(v) = b64 {
        let s = v
            .as_string()
            .ok_or_else(|| "`byte[]` `base64` must be a string".to_owned())?;
        let raw = decode_base64(&s, budget.remaining_byte_elements)?;
        budget.consume_byte_elements(raw.len(), "byte[]")?;
        return Ok(WireArray::Byte(raw.into_iter().map(|b| b as i8).collect()));
    }
    if let Some(v) = hex {
        let s = v
            .as_string()
            .ok_or_else(|| "`byte[]` `hex` must be a string".to_owned())?;
        if s.trim().is_empty() {
            return Ok(WireArray::Byte(Vec::new()));
        }
        let raw = parse_hex_bytes_bounded(&s, budget.remaining_byte_elements)?;
        budget.consume_byte_elements(raw.len(), "byte[]")?;
        return Ok(WireArray::Byte(raw.into_iter().map(|b| b as i8).collect()));
    }
    let items = require_array_values(obj, "byte[]", budget)?;
    budget.consume_byte_elements(items.len(), "byte[]")?;
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let b = parse_byte_value(item).map_err(|e| format!("`byte[]` element [{idx}]: {e}"))?;
        out.push(b);
    }
    Ok(WireArray::Byte(out))
}

fn parse_byte_value(v: &JsonValue) -> Result<i8, String> {
    let n = parse_i64_value(v)?;
    if let Ok(signed) = i8::try_from(n) {
        return Ok(signed);
    }
    if let Ok(unsigned) = u8::try_from(n) {
        return Ok(unsigned as i8);
    }
    Err(format!(
        "byte value {n} out of range (expected -128..=127 or 0..=255)"
    ))
}

fn parse_i16_value(v: &JsonValue) -> Result<i16, String> {
    let n = parse_i64_value(v)?;
    i16::try_from(n).map_err(|_| format!("short value {n} out of i16 range"))
}

fn parse_i32_value(v: &JsonValue) -> Result<i32, String> {
    let n = parse_i64_value(v)?;
    i32::try_from(n).map_err(|_| format!("int value {n} out of i32 range"))
}

fn parse_u32_bits_value(v: &JsonValue) -> Result<u32, String> {
    if let Some(n) = v.as_i64() {
        if let Ok(u) = u32::try_from(n) {
            return Ok(u);
        }
        if let Ok(i) = i32::try_from(n) {
            return Ok(i as u32);
        }
        return Err(format!("float bits {n} out of 32-bit range"));
    }
    if let Some(raw) = v.as_string() {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix('-') {
            let signed =
                if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
                    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!("invalid hex integer `{raw}`"));
                    }
                    let mag = u64::from_str_radix(hex, 16)
                        .map_err(|_| format!("invalid hex integer `{raw}`"))?;
                    if mag == (1u64 << 31) {
                        i32::MIN
                    } else {
                        let pos = i32::try_from(mag)
                            .map_err(|_| format!("hex float bits `{raw}` out of 32-bit range"))?;
                        -pos
                    }
                } else {
                    trimmed
                        .parse::<i32>()
                        .map_err(|_| format!("invalid float bits `{raw}`"))?
                };
            return Ok(signed as u32);
        }
        let unsigned = trimmed.strip_prefix('+').unwrap_or(trimmed);
        if let Some(hex) = unsigned
            .strip_prefix("0x")
            .or_else(|| unsigned.strip_prefix("0X"))
        {
            if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid hex float bits `{raw}`"));
            }
            return u32::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid or out-of-range hex float bits `{raw}`"));
        }
        return unsigned
            .parse::<u32>()
            .map_err(|_| format!("invalid float bits `{raw}`"));
    }
    Err("expected 32-bit integer or hex bit pattern".to_owned())
}

fn parse_u64_bits_value(v: &JsonValue) -> Result<u64, String> {
    if let Some(u) = v.as_u64() {
        return Ok(u);
    }
    if let Some(i) = v.as_i64() {
        return Ok(i as u64);
    }
    if let Some(raw) = v.as_string() {
        let trimmed = raw.trim();
        if trimmed.starts_with('-') {
            return parse_i64_value(v).map(|i| i as u64);
        }
        let unsigned = trimmed.strip_prefix('+').unwrap_or(trimmed);
        if let Some(hex) = unsigned
            .strip_prefix("0x")
            .or_else(|| unsigned.strip_prefix("0X"))
        {
            if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid hex double bits `{raw}`"));
            }
            return u64::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid or out-of-range hex double bits `{raw}`"));
        }
        return unsigned
            .parse::<u64>()
            .map_err(|_| format!("invalid double bits `{raw}`"));
    }
    Err("expected 64-bit integer or hex bit pattern".to_owned())
}

fn parse_i64_value(v: &JsonValue) -> Result<i64, String> {
    if let Some(n) = v.as_i64() {
        return Ok(n);
    }
    if let Some(raw) = v.as_string() {
        let trimmed = raw.trim();
        let (neg, rest) = if let Some(r) = trimmed.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = trimmed.strip_prefix('+') {
            (false, r)
        } else {
            (false, trimmed)
        };
        if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("invalid hex integer `{raw}`"));
            }
            let mag =
                u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex integer `{raw}`"))?;
            if neg {
                if mag == (1u64 << 63) {
                    return Ok(i64::MIN);
                }
                let pos = i64::try_from(mag)
                    .map_err(|_| format!("hex integer `{raw}` out of i64 range"))?;
                return Ok(-pos);
            }
            return i64::try_from(mag).map_err(|_| format!("hex integer `{raw}` out of i64 range"));
        }
        return trimmed
            .parse::<i64>()
            .map_err(|_| format!("invalid integer `{raw}`"));
    }
    Err("expected integer or decimal/hex string".to_owned())
}

fn parse_char_value(v: &JsonValue) -> Result<u16, String> {
    if let Some(n) = v.as_i64() {
        return u16::try_from(n).map_err(|_| format!("char code unit {n} out of range 0..=65535"));
    }
    if let Some(units) = v.as_utf16() {
        if let [single] = units {
            return Ok(*single);
        }
        return Err(format!(
            "char string must be a single UTF-16 code unit (got {} code units)",
            units.len()
        ));
    }
    Err("char value must be a single-character string or integer in 0..=65535".to_owned())
}

fn parse_f32_value(v: &JsonValue) -> Result<f32, String> {
    match v {
        JsonValue::Number(raw) => raw
            .parse::<f32>()
            .map_err(|_| format!("invalid float number `{raw}`")),
        JsonValue::String(_) => {
            let s = v
                .as_string()
                .ok_or_else(|| "float string contains lone surrogate".to_owned())?;
            match s.trim() {
                "NaN" => Ok(f32::NAN),
                "Infinity" | "+Infinity" => Ok(f32::INFINITY),
                "-Infinity" => Ok(f32::NEG_INFINITY),
                other => other
                    .parse::<f32>()
                    .map_err(|_| format!("invalid float string `{s}`")),
            }
        }
        _ => Err("float value must be a JSON number or float string".to_owned()),
    }
}

fn parse_f64_value(v: &JsonValue) -> Result<f64, String> {
    match v {
        JsonValue::Number(raw) => raw
            .parse::<f64>()
            .map_err(|_| format!("invalid double number `{raw}`")),
        JsonValue::String(_) => {
            let s = v
                .as_string()
                .ok_or_else(|| "double string contains lone surrogate".to_owned())?;
            match s.trim() {
                "NaN" => Ok(f64::NAN),
                "Infinity" | "+Infinity" => Ok(f64::INFINITY),
                "-Infinity" => Ok(f64::NEG_INFINITY),
                other => other
                    .parse::<f64>()
                    .map_err(|_| format!("invalid double string `{s}`")),
            }
        }
        _ => Err("double value must be a JSON number or double string".to_owned()),
    }
}

pub use dexrs_plugin::{confusable_skeleton, escape_non_ascii_unicode, unescape_java_unicode};

fn normalize_ref_descriptor(raw: &str) -> Result<String, String> {
    let unescaped = unescape_java_unicode(raw)?;
    let trimmed = unescaped.trim();
    let candidate = if trimmed.starts_with('L') || trimmed.starts_with('[') {
        trimmed.to_owned()
    } else if !trimmed.is_empty() && !trimmed.contains(';') {
        format!("L{};", trimmed.replace('.', "/"))
    } else {
        trimmed.to_owned()
    };
    if is_reference_descriptor(&candidate) {
        Ok(candidate)
    } else {
        Err(format!("invalid reference descriptor `{raw}`"))
    }
}

fn normalize_type_descriptor(raw: &str) -> Result<String, String> {
    let unescaped = unescape_java_unicode(raw)?;
    let trimmed = unescaped.trim();
    if is_type_descriptor(trimmed, true) {
        return Ok(trimmed.to_owned());
    }
    let converted = match trimmed {
        "void" => "V".to_owned(),
        "boolean" => "Z".to_owned(),
        "byte" => "B".to_owned(),
        "char" => "C".to_owned(),
        "short" => "S".to_owned(),
        "int" => "I".to_owned(),
        "long" => "J".to_owned(),
        "float" => "F".to_owned(),
        "double" => "D".to_owned(),
        _ if !trimmed.is_empty() && !trimmed.contains(';') => {
            format!("L{};", trimmed.replace('.', "/"))
        }
        _ => trimmed.to_owned(),
    };
    if is_type_descriptor(&converted, true) {
        Ok(converted)
    } else {
        Err(format!("invalid type descriptor `{raw}`"))
    }
}

/// Parses a JSON array of evaluation mocks into [`EvalMock`]s.
///
/// Each item must be an object of the form:
/// `{"class": "L...;", "name": "...", "descriptor": "...", "return": <arg>}`.
pub fn parse_eval_mocks(v: &JsonValue) -> Result<Vec<EvalMock>, String> {
    let Some(len) = json_array_len(v) else {
        return Err("`mocks` must be a JSON array".to_owned());
    };
    if len > MAX_EVAL_MOCKS {
        return Err(format!(
            "`mocks` length {len} exceeds limit of {MAX_EVAL_MOCKS}"
        ));
    }
    let items = v.items();
    let mut budget = EvalParseBudget::new();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let mock = parse_one_mock(item, &mut budget)
            .map_err(|e| format!("invalid mock at `mocks[{idx}]`: {e}"))?;
        out.push(mock);
    }
    Ok(out)
}

fn parse_one_mock(v: &JsonValue, budget: &mut EvalParseBudget) -> Result<EvalMock, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("mock entry must be a JSON object".to_owned());
    }
    let raw_class = v
        .get("class")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| "mock requires string `class`".to_owned())?;
    let class = normalize_ref_descriptor(&raw_class)?;
    let raw_name = v
        .get("name")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| "mock requires string `name`".to_owned())?;
    let name = unescape_java_unicode(&raw_name)?;
    let raw_descriptor = v
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| "mock requires string `descriptor`".to_owned())?;
    let descriptor = unescape_java_unicode(&raw_descriptor)?;
    let member = MemberRef::new(&class, &name, &descriptor);
    member.check().map_err(|e| e.to_string())?;

    let raw_ret = v
        .get("return")
        .or_else(|| v.get("returnValue"))
        .or_else(|| v.get("return_value"))
        .ok_or_else(|| "mock requires `return` value".to_owned())?;
    let return_value = if raw_ret.is_null() {
        let ret_ty = member_return_ref_type(&member.descriptor).unwrap_or("Ljava/lang/Object;");
        WireValue::Null(ret_ty.into())
    } else {
        parse_eval_arg_at(raw_ret, 0, budget)?
    };
    Ok(EvalMock {
        member,
        return_value,
    })
}

fn member_return_ref_type(descriptor: &str) -> Option<&str> {
    let ty = if let Some((_, ret)) = descriptor.split_once(')') {
        ret
    } else {
        descriptor
    };
    is_reference_descriptor(ty).then_some(ty)
}

/// Parses an optional synthetic caller frame from JSON:
/// `{"class": "com.example.Main", "method": "onCreate", "file": "Main.java", "line": 42}`.
pub fn parse_eval_caller(v: &JsonValue) -> Result<EvalCallerOverride, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("`caller` must be a JSON object".to_owned());
    }
    let raw_class_name = first_nonempty_str(v, &["class", "className", "class_name"])
        .ok_or_else(|| "`caller` requires non-empty string `class`".to_owned())?;
    let class_name = unescape_java_unicode(&raw_class_name)?;
    let raw_method_name = first_nonempty_str(v, &["method", "methodName", "method_name"])
        .ok_or_else(|| "`caller` requires non-empty string `method`".to_owned())?;
    let method_name = unescape_java_unicode(&raw_method_name)?;
    let file_name = match first_present(v, &["file", "fileName", "file_name"]) {
        None | Some(JsonValue::Null) => None,
        Some(fv) => {
            let s = fv
                .as_string()
                .ok_or_else(|| "`caller.file` must be a string or null".to_owned())?;
            if s.is_empty() {
                None
            } else {
                Some(s.into_boxed_str())
            }
        }
    };
    let line_number = match first_present(v, &["line", "lineNumber", "line_number"]) {
        None | Some(JsonValue::Null) => -1,
        Some(lv) => {
            let n = parse_i32_value(lv).map_err(|e| format!("`caller.line`: {e}"))?;
            if n < -1 {
                return Err(format!("`caller.line` must be >= -1, got {n}"));
            }
            n
        }
    };
    Ok(EvalCallerOverride {
        class_name: class_name.into_boxed_str(),
        method_name: method_name.into_boxed_str(),
        file_name,
        line_number,
    })
}

/// Parses an optional `min_sdk` integer (`1..=1000`).
pub fn parse_eval_min_sdk(v: &JsonValue) -> Result<u32, String> {
    let n = v
        .as_i64()
        .ok_or_else(|| "`min_sdk` must be an integer".to_owned())?;
    let sdk = u32::try_from(n)
        .ok()
        .filter(|sdk| (MIN_EVAL_SDK..=MAX_EVAL_SDK).contains(sdk))
        .ok_or_else(|| {
            format!("`min_sdk` must be between {MIN_EVAL_SDK} and {MAX_EVAL_SDK}, got {n}")
        })?;
    Ok(sdk)
}

/// Parses a JSON array of declarative method wires into [`EvalWire`]s.
///
/// Accepts either compact descriptor form:
/// `{"target": "Lcls;->m(D)R", "replacement": "Lprobe/K;->impl(D)R"}`
/// or structured fields:
/// `{"target_class": "...", "target_name": "...", "target_descriptor": "...", "replacement_class": "...", "replacement_name": "...", "replacement_descriptor": "..."}`
/// (as well as camelCase aliases).
pub fn parse_eval_wires(v: &JsonValue) -> Result<Vec<EvalWire>, String> {
    let Some(len) = json_array_len(v) else {
        return Err("`wires` must be a JSON array".to_owned());
    };
    if len > MAX_EVAL_WIRES {
        return Err(format!(
            "`wires` length {len} exceeds limit of {MAX_EVAL_WIRES}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let wire =
            parse_one_wire(item).map_err(|e| format!("invalid wire at `wires[{idx}]`: {e}"))?;
        out.push(wire);
    }
    Ok(out)
}

const ALLOWED_WIRE_KEYS: &[&str] = &[
    "target",
    "target_class",
    "targetClass",
    "target_name",
    "targetName",
    "target_descriptor",
    "targetDescriptor",
    "replacement",
    "replacement_class",
    "replacementClass",
    "replacement_name",
    "replacementName",
    "replacement_descriptor",
    "replacementDescriptor",
];

const ALLOWED_OVERLAY_KEYS: &[&str] = &[
    "dex_path",
    "dexPath",
    "java_path",
    "javaPath",
    "java_source",
    "javaSource",
    "filename",
    "fileName",
];

const ALLOWED_SETUP_CALL_KEYS: &[&str] = &["method", "class", "name", "descriptor", "args"];

const ALLOWED_HTTP_MOCK_KEYS: &[&str] = &[
    "url_prefix",
    "urlPrefix",
    "status",
    "body",
    "body_base64",
    "bodyBase64",
];

const ALLOWED_VFS_SEED_KEYS: &[&str] = &["text", "base64"];

fn reject_unknown_object_keys(v: &JsonValue, allowed: &[&str], kind: &str) -> Result<(), String> {
    if let JsonValue::Object(members) = v {
        for (key, _) in members {
            if !allowed.contains(&key.as_str()) {
                return Err(format!("unknown {kind} field `{key}`"));
            }
        }
    }
    Ok(())
}

fn parse_one_wire(v: &JsonValue) -> Result<EvalWire, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("wire entry must be a JSON object".to_owned());
    }
    reject_unknown_object_keys(v, ALLOWED_WIRE_KEYS, "wire")?;

    let compact_target = strict_opt_str_aliases(v, &["target"])?;
    let structured_target_cls = strict_opt_str_aliases(v, &["target_class", "targetClass"])?;
    let structured_target_name = strict_opt_str_aliases(v, &["target_name", "targetName"])?;
    let structured_target_desc =
        strict_opt_str_aliases(v, &["target_descriptor", "targetDescriptor"])?;

    let (target_class, target_name, target_descriptor) = if let Some(target_str) = compact_target {
        if structured_target_cls.is_some()
            || structured_target_name.is_some()
            || structured_target_desc.is_some()
        {
            return Err(
                "wire must specify either `target` or structured `target_class`/`target_name`/`target_descriptor`, not both".to_owned(),
            );
        }
        if target_str.trim().is_empty() {
            return Err("wire `target` must be non-empty".to_owned());
        }
        parse_method_ref_triple(&target_str, "target")?
    } else {
        let raw_cls = structured_target_cls
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `target` or `target_class`".to_owned())?;
        let cls = normalize_ref_descriptor(&raw_cls)?;
        let raw_name = structured_target_name
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `target_name`".to_owned())?;
        let name = unescape_java_unicode(&raw_name)?;
        let raw_desc = structured_target_desc
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `target_descriptor`".to_owned())?;
        let desc = unescape_java_unicode(&raw_desc)?;
        (cls, name, desc)
    };

    let compact_repl = strict_opt_str_aliases(v, &["replacement"])?;
    let structured_repl_cls =
        strict_opt_str_aliases(v, &["replacement_class", "replacementClass"])?;
    let structured_repl_name = strict_opt_str_aliases(v, &["replacement_name", "replacementName"])?;
    let structured_repl_desc =
        strict_opt_str_aliases(v, &["replacement_descriptor", "replacementDescriptor"])?;

    let (replacement_class, replacement_name, replacement_descriptor) = if let Some(repl_str) =
        compact_repl
    {
        if structured_repl_cls.is_some()
            || structured_repl_name.is_some()
            || structured_repl_desc.is_some()
        {
            return Err(
                    "wire must specify either `replacement` or structured `replacement_class`/`replacement_name`/`replacement_descriptor`, not both".to_owned(),
                );
        }
        if repl_str.trim().is_empty() {
            return Err("wire `replacement` must be non-empty".to_owned());
        }
        parse_method_ref_triple(&repl_str, "replacement")?
    } else {
        let raw_cls = structured_repl_cls
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `replacement` or `replacement_class`".to_owned())?;
        let cls = normalize_ref_descriptor(&raw_cls)?;
        let raw_name = structured_repl_name
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `replacement_name`".to_owned())?;
        let name = unescape_java_unicode(&raw_name)?;
        let raw_desc = structured_repl_desc
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "wire requires `replacement_descriptor`".to_owned())?;
        let desc = unescape_java_unicode(&raw_desc)?;
        (cls, name, desc)
    };

    let wire = EvalWire {
        target_class,
        target_name,
        target_descriptor,
        replacement_class,
        replacement_name,
        replacement_descriptor,
    };
    wire.check().map_err(|e| e.to_string())?;
    Ok(wire)
}

fn parse_method_ref_triple(raw: &str, label: &str) -> Result<(String, String, String), String> {
    let trimmed = raw.trim();
    let Some((class_raw, rest)) = trimmed.split_once("->") else {
        return Err(format!(
            "invalid `{label}` `{raw}`: expected `<Lcls;->name(desc)ret>`"
        ));
    };
    let Some(paren) = rest.find('(') else {
        return Err(format!(
            "invalid `{label}` `{raw}`: missing method descriptor `(...)ret`"
        ));
    };
    let Some((name_raw, desc_raw)) = rest.split_at_checked(paren) else {
        return Err(format!("invalid `{label}` `{raw}`"));
    };
    let class = normalize_ref_descriptor(class_raw)?;
    let name = unescape_java_unicode(name_raw)?;
    let desc = unescape_java_unicode(desc_raw)?;
    if name.is_empty() {
        return Err(format!("invalid `{label}` `{raw}`: empty method name"));
    }
    Ok((class, name, desc))
}

/// Parses a JSON array of non-mutating overlays into [`EvalOverlay`]s.
///
/// Each entry must specify exactly one of:
/// - `{"dex_path": "..."}` (or `dexPath`)
/// - `{"java_path": "..."}` (or `javaPath`)
/// - `{"filename": "K.java", "java_source": "..."}` (or `javaSource`)
pub fn parse_eval_overlays(v: &JsonValue) -> Result<Vec<EvalOverlay>, String> {
    let Some(len) = json_array_len(v) else {
        return Err("`overlays` must be a JSON array".to_owned());
    };
    if len > MAX_EVAL_OVERLAYS {
        return Err(format!(
            "`overlays` length {len} exceeds limit of {MAX_EVAL_OVERLAYS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ov = parse_one_overlay(item)
            .map_err(|e| format!("invalid overlay at `overlays[{idx}]`: {e}"))?;
        out.push(ov);
    }
    Ok(out)
}

fn parse_one_overlay(v: &JsonValue) -> Result<EvalOverlay, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("overlay entry must be a JSON object".to_owned());
    }
    reject_unknown_object_keys(v, ALLOWED_OVERLAY_KEYS, "overlay")?;
    let dex_path = strict_opt_str_aliases(v, &["dex_path", "dexPath"])?;
    let java_path = strict_opt_str_aliases(v, &["java_path", "javaPath"])?;
    let java_source = strict_opt_str_aliases(v, &["java_source", "javaSource"])?;
    let filename = strict_opt_str_aliases(v, &["filename", "fileName"])?;

    let modes = usize::from(dex_path.is_some())
        + usize::from(java_path.is_some())
        + usize::from(java_source.is_some());
    if modes == 0 {
        return Err(
            "overlay requires one of `dex_path`, `java_path`, or `java_source` (with `filename`)"
                .to_owned(),
        );
    }
    if modes > 1 {
        return Err(
            "overlay must specify only one of `dex_path`, `java_path`, or `java_source`".to_owned(),
        );
    }

    if let Some(path) = dex_path {
        if filename.is_some() {
            return Err("`filename` is only valid with `java_source`".to_owned());
        }
        validate_overlay_path(&path, "dex", false, "dex_path")?;
        return Ok(EvalOverlay::DexFile(PathBuf::from(path)));
    }
    if let Some(path) = java_path {
        if filename.is_some() {
            return Err("`filename` is only valid with `java_source`".to_owned());
        }
        validate_overlay_path(&path, "java", true, "java_path")?;
        let fname = Path::new(&path)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| format!("`java_path` `{path}` has no valid UTF-8 filename"))?;
        validate_inline_java_filename(fname)?;
        return Ok(EvalOverlay::JavaFile(PathBuf::from(path)));
    }
    let source = java_source.unwrap_or_default();
    if source.len() > MAX_EVAL_INLINE_JAVA_BYTES {
        return Err(format!(
            "`java_source` length {} exceeds limit of {MAX_EVAL_INLINE_JAVA_BYTES} bytes",
            source.len()
        ));
    }
    let fname = filename.ok_or_else(|| {
        "inline `java_source` overlay requires a `filename` ending in `.java`".to_owned()
    })?;
    validate_inline_java_filename(&fname)?;
    Ok(EvalOverlay::JavaSource {
        filename: fname,
        source,
    })
}

/// Parses an optional Android device profile preset (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`),
/// matching case-insensitively and normalizing to lowercase.
pub fn parse_eval_device(val: Option<&JsonValue>) -> Result<Option<String>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = v
        .as_string()
        .ok_or_else(|| "`device` must be a string".to_owned())?;
    let normalized = raw.to_ascii_lowercase();
    if VALID_EVAL_DEVICES.contains(&normalized.as_str()) {
        Ok(Some(normalized))
    } else {
        Err(format!(
            "invalid `device` `{raw}`: expected one of `pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`"
        ))
    }
}

/// Parses an optional explicit `runidbg-cli` binary path (non-empty, no NUL bytes, `<= 4096` bytes).
pub fn parse_eval_runidbg_path(val: Option<&JsonValue>) -> Result<Option<PathBuf>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = v
        .as_string()
        .ok_or_else(|| "`runidbg_path` must be a string".to_owned())?;
    if raw.trim().is_empty() {
        return Err("`runidbg_path` must be non-empty".to_owned());
    }
    if raw.contains('\0') {
        return Err("`runidbg_path` must not contain NUL bytes".to_owned());
    }
    if raw.len() > MAX_EVAL_RUNIDBG_PATH_BYTES {
        return Err(format!(
            "`runidbg_path` length {} exceeds limit of {MAX_EVAL_RUNIDBG_PATH_BYTES} bytes",
            raw.len()
        ));
    }
    Ok(Some(PathBuf::from(raw)))
}

/// Parses an explicit `trace_limit` JSON value:
/// - `null` or `0` -> `Ok(None)` (unlimited, bounded only by `max_fuel`)
/// - positive integer `N` -> `Ok(Some(N))`
/// - negative integer or non-integer -> `Err`
pub fn parse_eval_trace_limit(v: &JsonValue) -> Result<Option<usize>, String> {
    if v.is_null() {
        return Ok(None);
    }
    let n = v
        .as_i64()
        .ok_or_else(|| "`trace_limit` must be a non-negative integer or null".to_owned())?;
    if n < 0 {
        return Err(format!("`trace_limit` must be >= 0 or null, got {n}"));
    }
    if n == 0 {
        return Ok(None);
    }
    usize::try_from(n)
        .map(Some)
        .map_err(|_| format!("`trace_limit` {n} exceeds platform integer range"))
}

/// Parses an optional bounded array (`<= MAX_EVAL_TRACE_FILTERS`) of non-empty substring patterns
/// for `trace_include` / `trace_exclude` (decoding Java `\uXXXX` escapes).
pub fn parse_eval_trace_filters(
    val: Option<&JsonValue>,
    field: &str,
) -> Result<Vec<String>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(len) = json_array_len(v) else {
        return Err(format!("`{field}` must be a JSON array of strings"));
    };
    if len > MAX_EVAL_TRACE_FILTERS {
        return Err(format!(
            "`{field}` length {len} exceeds limit of {MAX_EVAL_TRACE_FILTERS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let raw = item
            .as_string()
            .ok_or_else(|| format!("`{field}[{idx}]` must be a string"))?;
        if raw.len() > MAX_EVAL_TRACE_FILTER_LEN {
            return Err(format!(
                "`{field}[{idx}]` length {} exceeds limit of {MAX_EVAL_TRACE_FILTER_LEN} bytes",
                raw.len()
            ));
        }
        let decoded =
            unescape_java_unicode(&raw).map_err(|e| format!("invalid `{field}[{idx}]`: {e}"))?;
        if decoded.trim().is_empty() {
            return Err(format!("`{field}[{idx}]` must be non-empty"));
        }
        out.push(decoded);
    }
    Ok(out)
}

/// Parses an optional bounded array (`<= 16`) of ordered [`EvalSetupCall`] entries executed before
/// the main target method inside the same stateful sandbox session.
///
/// Each item must be a JSON object allowing ONLY:
/// - `method` (full DEX descriptor `Lcls;->name(desc)ret`), OR
/// - `class` + `name` + optional `descriptor`
///
/// Optional `args` are parsed with [`parse_eval_args`]. `\uXXXX` Unicode escapes are decoded once
/// on `method`/`class`/`name`/`descriptor`, and unknown keys are rejected.
pub fn parse_eval_setup_calls(val: Option<&JsonValue>) -> Result<Vec<EvalSetupCall>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(len) = json_array_len(v) else {
        return Err("`setup_calls` must be a JSON array".to_owned());
    };
    if len > MAX_EVAL_SETUP_CALLS {
        return Err(format!(
            "`setup_calls` length {len} exceeds limit of {MAX_EVAL_SETUP_CALLS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let call = parse_one_setup_call(item)
            .map_err(|e| format!("invalid setup call at `setup_calls[{idx}]`: {e}"))?;
        out.push(call);
    }
    Ok(out)
}

fn parse_one_setup_call(v: &JsonValue) -> Result<EvalSetupCall, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("setup call entry must be a JSON object".to_owned());
    }
    reject_unknown_object_keys(v, ALLOWED_SETUP_CALL_KEYS, "setup call")?;

    let method = strict_opt_str_aliases(v, &["method"])?;
    let class = strict_opt_str_aliases(v, &["class"])?;
    let name = strict_opt_str_aliases(v, &["name"])?;
    let descriptor = strict_opt_str_aliases(v, &["descriptor"])?;

    let target = match (method, class, name) {
        (Some(m), None, None) if descriptor.is_none() => {
            let unescaped = unescape_java_unicode(&m)?;
            let trimmed = unescaped.trim();
            if trimmed.is_empty() {
                return Err("setup call `method` must be non-empty".to_owned());
            }
            EvalMethodOverride::FullDescriptor(trimmed.to_owned())
        }
        (Some(_), _, _) => {
            return Err(
                "setup call must specify either `method` OR `class` + `name` (with optional `descriptor`), not both"
                    .to_owned(),
            );
        }
        (None, Some(cls), Some(n)) => {
            let unescaped_cls = unescape_java_unicode(&cls)?;
            let unescaped_name = unescape_java_unicode(&n)?;
            let class_trimmed = unescaped_cls.trim();
            let name_trimmed = unescaped_name.trim();
            if class_trimmed.is_empty() || name_trimmed.is_empty() {
                return Err("setup call `class` and `name` must be non-empty".to_owned());
            }
            let desc = match descriptor {
                None => None,
                Some(d) => {
                    let unescaped_desc = unescape_java_unicode(&d)?;
                    let desc_trimmed = unescaped_desc.trim();
                    if desc_trimmed.is_empty() {
                        return Err(
                            "setup call `descriptor` must be non-empty when specified".to_owned()
                        );
                    }
                    Some(desc_trimmed.to_owned())
                }
            };
            EvalMethodOverride::ByClassAndName {
                class: class_trimmed.to_owned(),
                name: name_trimmed.to_owned(),
                descriptor: desc,
            }
        }
        (None, _, _) => {
            return Err(
                "setup call requires either `method` (full DEX descriptor `La/b;->name(desc)ret`) or both `class` and `name`"
                    .to_owned(),
            );
        }
    };

    let args = match v.get("args") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(a) => parse_eval_args(a)?,
    };

    Ok(EvalSetupCall { target, args })
}

/// Parses an optional bounded array (`<= MAX_CAPTURE_CALL_PATTERNS`) of non-empty method
/// descriptor/substring patterns for `capture_calls` (decoding Java `\uXXXX` escapes once).
pub fn parse_eval_capture_calls(val: Option<&JsonValue>) -> Result<Vec<String>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(len) = json_array_len(v) else {
        return Err("`capture_calls` must be a JSON array of strings".to_owned());
    };
    if len > MAX_CAPTURE_CALL_PATTERNS {
        return Err(format!(
            "`capture_calls` length {len} exceeds limit of {MAX_CAPTURE_CALL_PATTERNS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let raw = item
            .as_string()
            .ok_or_else(|| format!("`capture_calls[{idx}]` must be a string"))?;
        if raw.len() > MAX_EVAL_TRACE_FILTER_LEN {
            return Err(format!(
                "`capture_calls[{idx}]` length {} exceeds limit of {MAX_EVAL_TRACE_FILTER_LEN} bytes",
                raw.len()
            ));
        }
        let decoded = unescape_java_unicode(&raw)
            .map_err(|e| format!("invalid `capture_calls[{idx}]`: {e}"))?;
        if decoded.trim().is_empty() {
            return Err(format!("`capture_calls[{idx}]` must be non-empty"));
        }
        out.push(decoded);
    }
    Ok(out)
}

/// Parses an optional bounded array (`<= MAX_HTTP_MOCKS`) of offline [`EvalHttpMock`] entries.
///
/// Each item must be a JSON object allowing ONLY:
/// - `url_prefix` / `urlPrefix`: optional string (default `""` matching any URL)
/// - `status`: optional integer `100..=599` (default `200`)
/// - `body`: optional UTF-8 string (`<= 256 KiB`), mutually exclusive with `body_base64`
/// - `body_base64` / `bodyBase64`: optional RFC 4648 Base64 string (`<= 256 KiB` decoded)
pub fn parse_eval_http_mocks(val: Option<&JsonValue>) -> Result<Vec<EvalHttpMock>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(len) = json_array_len(v) else {
        return Err("`http_mocks` must be a JSON array".to_owned());
    };
    if len > MAX_HTTP_MOCKS {
        return Err(format!(
            "`http_mocks` length {len} exceeds limit of {MAX_HTTP_MOCKS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let mock = parse_one_http_mock(item)
            .map_err(|e| format!("invalid http mock at `http_mocks[{idx}]`: {e}"))?;
        out.push(mock);
    }
    Ok(out)
}

fn parse_one_http_mock(v: &JsonValue) -> Result<EvalHttpMock, String> {
    if !matches!(v, JsonValue::Object(_)) {
        return Err("http mock entry must be a JSON object".to_owned());
    }
    reject_unknown_object_keys(v, ALLOWED_HTTP_MOCK_KEYS, "http mock")?;

    let url_prefix = strict_opt_str_aliases(v, &["url_prefix", "urlPrefix"])?.unwrap_or_default();
    if url_prefix.len() > MAX_HTTP_MOCK_URL_PREFIX_BYTES {
        return Err(format!(
            "`url_prefix` length {} exceeds limit of {MAX_HTTP_MOCK_URL_PREFIX_BYTES} bytes",
            url_prefix.len()
        ));
    }
    if url_prefix.contains('\0') {
        return Err("`url_prefix` must not contain NUL bytes".to_owned());
    }

    let status = match v.get("status") {
        None | Some(JsonValue::Null) => 200u16,
        Some(sv) => {
            let n = sv
                .as_i64()
                .ok_or_else(|| "`status` must be an integer between 100 and 599".to_owned())?;
            u16::try_from(n)
                .ok()
                .filter(|&code| (100..=599).contains(&code))
                .ok_or_else(|| format!("`status` must be between 100 and 599, got {n}"))?
        }
    };

    let body_text = strict_opt_str_aliases(v, &["body"])?;
    let body_b64 = strict_opt_str_aliases(v, &["body_base64", "bodyBase64"])?;
    if body_text.is_some() && body_b64.is_some() {
        return Err("http mock must specify either `body` or `body_base64`, not both".to_owned());
    }

    let body = if let Some(text) = body_text {
        if text.len() > MAX_HTTP_MOCK_BODY_BYTES {
            return Err(format!(
                "`body` length {} exceeds limit of {MAX_HTTP_MOCK_BODY_BYTES} bytes",
                text.len()
            ));
        }
        text.into_bytes()
    } else if let Some(b64) = body_b64 {
        decode_base64(&b64, MAX_HTTP_MOCK_BODY_BYTES)?
    } else {
        Vec::new()
    };

    Ok(EvalHttpMock {
        url_prefix: url_prefix.into_boxed_str(),
        status,
        body,
    })
}

/// Accumulated sandbox policy defaults produced by expanding one or more `presets` names.
pub type EvalPresetExpansion = EvalPresetBundle;

/// Parses and expands an optional array (`<= MAX_EVAL_PRESETS`) of composable preset bundle names
/// (`clean-device`, `root-clean`, `telemetry-noop`, `net-offline`, `all-permissions`, `dexguard`).
pub fn parse_eval_presets(val: Option<&JsonValue>) -> Result<EvalPresetExpansion, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(EvalPresetExpansion::default());
    };
    let Some(len) = json_array_len(v) else {
        return Err("`presets` must be a JSON array of preset names".to_owned());
    };
    if len > MAX_EVAL_PRESETS {
        return Err(format!(
            "`presets` length {len} exceeds limit of {MAX_EVAL_PRESETS}"
        ));
    }
    let mut names = Vec::with_capacity(len);
    for (idx, item) in v.items().iter().enumerate() {
        let raw = item
            .as_string()
            .ok_or_else(|| format!("`presets[{idx}]` must be a string"))?;
        names.push(raw);
    }
    expand_eval_presets(&names)
}

/// Parses an optional bounded array (`<= MAX_EVAL_WILDCARD_MOCKS`) of class/package wildcard noop
/// patterns (e.g. `"io.sentry.**"`, `"com.foo.Bar.*"`).
pub fn parse_eval_wildcard_mocks(val: Option<&JsonValue>) -> Result<Vec<String>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(len) = json_array_len(v) else {
        return Err("`wildcard_mocks` must be a JSON array of strings".to_owned());
    };
    if len > MAX_EVAL_WILDCARD_MOCKS {
        return Err(format!(
            "`wildcard_mocks` length {len} exceeds limit of {MAX_EVAL_WILDCARD_MOCKS}"
        ));
    }
    let items = v.items();
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let raw = item
            .as_string()
            .ok_or_else(|| format!("`wildcard_mocks[{idx}]` must be a string"))?;
        if raw.len() > MAX_EVAL_TRACE_FILTER_LEN {
            return Err(format!(
                "`wildcard_mocks[{idx}]` length {} exceeds limit of {MAX_EVAL_TRACE_FILTER_LEN} bytes",
                raw.len()
            ));
        }
        let decoded = unescape_java_unicode(&raw)
            .map_err(|e| format!("invalid `wildcard_mocks[{idx}]`: {e}"))?;
        let trimmed = decoded.trim();
        if trimmed.is_empty() {
            return Err(format!("`wildcard_mocks[{idx}]` must be non-empty"));
        }
        out.push(trimmed.to_owned());
    }
    Ok(out)
}

/// Parses an optional JSON object mapping absolute VFS paths (`"/..."`) to initial file payloads or
/// whiteouts:
/// - `null` -> whiteout / hide path (`None`)
/// - `"utf8 text"` -> seed file with UTF-8 bytes
/// - `{"text": "..."}` or `{"base64": "..."}` -> seed file with text or Base64-decoded bytes
pub fn parse_eval_vfs_seeds(val: Option<&JsonValue>) -> Result<VfsSeedList, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let JsonValue::Object(entries) = v else {
        return Err(
            "`vfs_seeds` must be a JSON object mapping absolute VFS paths to string, `{\"base64\":...}`, `{\"text\":...}`, or `null`"
                .to_owned(),
        );
    };
    if entries.len() > MAX_EVAL_VFS_SEEDS {
        return Err(format!(
            "`vfs_seeds` entry count {} exceeds limit of {MAX_EVAL_VFS_SEEDS}",
            entries.len()
        ));
    }
    let mut total_bytes: usize = 0;
    let mut out = Vec::with_capacity(entries.len());
    for (path, spec) in entries {
        let trimmed = path.trim();
        if trimmed.is_empty() || !trimmed.starts_with('/') {
            return Err(format!(
                "invalid `vfs_seeds` path `{path}`: VFS path must be absolute (start with `/`)"
            ));
        }
        if trimmed.contains('\0') {
            return Err(format!(
                "invalid `vfs_seeds` path `{path}`: must not contain NUL bytes"
            ));
        }
        if trimmed.len() > MAX_EVAL_VFS_PATH_BYTES {
            return Err(format!(
                "invalid `vfs_seeds` path `{path}`: length exceeds limit of {MAX_EVAL_VFS_PATH_BYTES} bytes"
            ));
        }
        let payload = match spec {
            JsonValue::Null => None,
            JsonValue::String(_) => {
                let s = spec
                    .as_string()
                    .ok_or_else(|| format!("`vfs_seeds[{path}]` contains lone UTF-16 surrogate"))?;
                if s.len() > MAX_EVAL_VFS_SEED_BYTES {
                    return Err(format!(
                        "`vfs_seeds[{path}]` length {} exceeds limit of {MAX_EVAL_VFS_SEED_BYTES} bytes",
                        s.len()
                    ));
                }
                Some(s.into_bytes())
            }
            JsonValue::Object(_) => {
                reject_unknown_object_keys(spec, ALLOWED_VFS_SEED_KEYS, "vfs seed")?;
                let text = strict_opt_str_aliases(spec, &["text"])?;
                let b64 = strict_opt_str_aliases(spec, &["base64"])?;
                match (text, b64) {
                    (Some(_), Some(_)) => {
                        return Err(format!(
                            "`vfs_seeds[{path}]` must specify either `text` or `base64`, not both"
                        ));
                    }
                    (None, None) => {
                        return Err(format!(
                            "`vfs_seeds[{path}]` object requires `text` or `base64`"
                        ));
                    }
                    (Some(s), None) => {
                        if s.len() > MAX_EVAL_VFS_SEED_BYTES {
                            return Err(format!(
                                "`vfs_seeds[{path}]` length {} exceeds limit of {MAX_EVAL_VFS_SEED_BYTES} bytes",
                                s.len()
                            ));
                        }
                        Some(s.into_bytes())
                    }
                    (None, Some(b)) => Some(
                        decode_base64(&b, MAX_EVAL_VFS_SEED_BYTES)
                            .map_err(|e| format!("`vfs_seeds[{path}]`: {e}"))?,
                    ),
                }
            }
            _ => {
                return Err(format!(
                    "`vfs_seeds[{path}]` must be a string, `{{\"base64\":...}}`, `{{\"text\":...}}`, or `null`"
                ));
            }
        };
        if let Some(ref bytes) = payload {
            total_bytes = total_bytes.saturating_add(bytes.len());
            if total_bytes > MAX_EVAL_TOTAL_VFS_SEED_BYTES {
                return Err(format!(
                    "cumulative `vfs_seeds` size exceeds limit of {MAX_EVAL_TOTAL_VFS_SEED_BYTES} bytes"
                ));
            }
        }
        out.push((trimmed.to_owned(), payload));
    }
    Ok(out)
}

/// Parses an optional Android `package_override` string (non-empty, no NUL bytes, `<= 256` bytes).
pub fn parse_eval_package_override(val: Option<&JsonValue>) -> Result<Option<String>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = v
        .as_string()
        .ok_or_else(|| "`package_override` must be a string".to_owned())?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("`package_override` must be non-empty".to_owned());
    }
    if trimmed.contains('\0') {
        return Err("`package_override` must not contain NUL bytes".to_owned());
    }
    if trimmed.len() > MAX_EVAL_PACKAGE_NAME_LEN {
        return Err(format!(
            "`package_override` length {} exceeds limit of {MAX_EVAL_PACKAGE_NAME_LEN} bytes",
            trimmed.len()
        ));
    }
    Ok(Some(trimmed.to_owned()))
}

fn strict_opt_str_aliases(obj: &JsonValue, keys: &[&str]) -> Result<Option<String>, String> {
    let mut chosen: Option<(&str, String)> = None;
    for &key in keys {
        match obj.get(key) {
            None | Some(JsonValue::Null) => {}
            Some(v) => {
                let s = v
                    .as_string()
                    .ok_or_else(|| format!("`{key}` must be a string"))?;
                match &chosen {
                    Some((prev_key, prev)) if prev != &s => {
                        return Err(format!("conflicting values for `{prev_key}` and `{key}`"));
                    }
                    Some(_) => {}
                    None => chosen = Some((key, s)),
                }
            }
        }
    }
    Ok(chosen.map(|(_, s)| s))
}

fn validate_overlay_path(
    path: &str,
    expected_ext: &str,
    exact_case: bool,
    field: &str,
) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err(format!("`{field}` must be non-empty"));
    }
    if path.contains('\0') {
        return Err(format!("`{field}` must not contain NUL bytes"));
    }
    let has_ext = Path::new(path).extension().is_some_and(|ext| {
        if exact_case {
            ext == expected_ext
        } else {
            ext.eq_ignore_ascii_case(expected_ext)
        }
    });
    if !has_ext {
        return Err(format!(
            "`{field}` must end with `.{expected_ext}`, got `{path}`"
        ));
    }
    Ok(())
}

fn validate_inline_java_filename(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 128 {
        return Err("`filename` must be 1..=128 bytes".to_owned());
    }
    let Some(stem) = name.strip_suffix(".java") else {
        return Err(format!(
            "`filename` must match `[A-Za-z_][A-Za-z0-9_]*\\.java`, got `{name}`"
        ));
    };
    let bytes = stem.as_bytes();
    let valid = bytes
        .first()
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
        && bytes
            .iter()
            .skip(1)
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(format!(
            "`filename` must match `[A-Za-z_][A-Za-z0-9_]*\\.java`, got `{name}`"
        ));
    }
    Ok(())
}

fn first_present<'a>(obj: &'a JsonValue, keys: &[&str]) -> Option<&'a JsonValue> {
    for &k in keys {
        if let Some(v) = obj.get(k) {
            return Some(v);
        }
    }
    None
}

fn first_nonempty_str(obj: &JsonValue, keys: &[&str]) -> Option<String> {
    for &k in keys {
        if let Some(s) = obj.get(k).and_then(JsonValue::as_string) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// Serializes an [`EvalResponse`] into a clean, bounded [`JsonValue`]:
/// `{"status", "value", "threw", "stackTrace", "refusal", "trace", "mutatedStatics", "fuelUsed"}`.
#[must_use]
pub fn eval_response_to_json(resp: &EvalResponse) -> JsonValue {
    let status = match resp.status {
        EvalStatus::Returned => "returned",
        EvalStatus::Void => "void",
        EvalStatus::Threw => "threw",
        EvalStatus::Refused => "refused",
    };

    let value = resp
        .value
        .as_ref()
        .map_or(JsonValue::Null, wire_value_to_eval_json);

    let threw = if resp.threw_class.is_some() || resp.threw_message.is_some() {
        JsonValue::object([
            (
                "class",
                resp.threw_class
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
            (
                "message",
                resp.threw_message
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
        ])
    } else {
        JsonValue::Null
    };

    let stack_trace = JsonValue::Array(
        resp.stack_trace
            .iter()
            .take(MAX_INLINE_STACK_FRAMES)
            .map(|frame| JsonValue::str(frame))
            .collect(),
    );

    let refusal = resp
        .refusal
        .as_deref()
        .map_or(JsonValue::Null, JsonValue::str);

    let trace = JsonValue::Array(resp.trace.iter().map(trace_entry_to_json).collect());

    let mutated_statics = JsonValue::Array(
        resp.mutated_statics
            .iter()
            .take(MAX_INLINE_STATIC_CHANGES)
            .map(static_change_to_json)
            .collect(),
    );

    let mut members = vec![
        ("status".to_owned(), JsonValue::str(status)),
        ("value".to_owned(), value),
        ("threw".to_owned(), threw),
        ("stackTrace".to_owned(), stack_trace),
        ("refusal".to_owned(), refusal),
        ("trace".to_owned(), trace),
        ("mutatedStatics".to_owned(), mutated_statics),
        (
            "fuelUsed".to_owned(),
            JsonValue::Number(resp.fuel_used.to_string()),
        ),
    ];

    if resp.stack_trace.len() > MAX_INLINE_STACK_FRAMES {
        members.push(("stackTraceTruncated".to_owned(), JsonValue::Bool(true)));
    }
    if resp.mutated_statics.len() > MAX_INLINE_STATIC_CHANGES {
        members.push(("mutatedStaticsTruncated".to_owned(), JsonValue::Bool(true)));
    }

    JsonValue::Object(members)
}

/// Serializes an [`EvalReport`] into a clean, bounded [`JsonValue`], appending `missing_env`,
/// `captured_artifacts`, and `captured_events` whenever non-empty.
#[must_use]
pub fn eval_report_to_json(report: &EvalReport) -> JsonValue {
    let mut obj = eval_response_to_json(&report.response);
    if let JsonValue::Object(ref mut members) = obj {
        if !report.missing_env.is_empty() {
            let items: Vec<JsonValue> = report
                .missing_env
                .iter()
                .take(MAX_INLINE_MISSING_ENV)
                .map(missing_env_to_json)
                .collect();
            members.push(("missing_env".to_owned(), JsonValue::Array(items)));
            if report.missing_env.len() > MAX_INLINE_MISSING_ENV {
                members.push(("missingEnvTruncated".to_owned(), JsonValue::Bool(true)));
            }
        }
        if !report.artifacts.is_empty() {
            let (items, truncated) = artifacts_to_json(&report.artifacts);
            members.push(("captured_artifacts".to_owned(), JsonValue::Array(items)));
            if truncated {
                members.push((
                    "captured_artifacts_truncated".to_owned(),
                    JsonValue::Bool(true),
                ));
            }
        }
        if !report.events.is_empty() {
            let (items, truncated) = events_to_json(&report.events);
            members.push(("captured_events".to_owned(), JsonValue::Array(items)));
            if truncated {
                members.push((
                    "captured_events_truncated".to_owned(),
                    JsonValue::Bool(true),
                ));
            }
        }
    }
    obj
}

/// Serializes an [`EvalSessionOpenResult`] into a clean, bounded [`JsonValue`]:
/// `{"session_id": "...", "setup_reports": [...]}`.
#[must_use]
pub fn eval_session_open_to_json(res: &EvalSessionOpenResult) -> JsonValue {
    let setup_reports: Vec<JsonValue> = res.setup_reports.iter().map(eval_report_to_json).collect();
    JsonValue::object([
        ("session_id", JsonValue::str(&res.session_id)),
        ("setup_reports", JsonValue::Array(setup_reports)),
    ])
}

/// Serializes an [`EvalSessionCloseResult`] into a clean, bounded [`JsonValue`]:
/// `{"closed": bool, "total_calls": u64, "total_fuel": u64, "captured_artifacts": [...], "captured_events": [...]}`.
#[must_use]
pub fn eval_session_close_to_json(res: &EvalSessionCloseResult) -> JsonValue {
    let (artifacts, artifacts_truncated) = artifacts_to_json(&res.artifacts);
    let (events, events_truncated) = events_to_json(&res.events);
    let mut members = vec![
        ("closed".to_owned(), JsonValue::Bool(res.closed)),
        (
            "total_calls".to_owned(),
            JsonValue::Number(res.total_calls.to_string()),
        ),
        (
            "total_fuel".to_owned(),
            JsonValue::Number(res.total_fuel.to_string()),
        ),
        ("captured_artifacts".to_owned(), JsonValue::Array(artifacts)),
    ];
    if artifacts_truncated {
        members.push((
            "captured_artifacts_truncated".to_owned(),
            JsonValue::Bool(true),
        ));
    }
    members.push(("captured_events".to_owned(), JsonValue::Array(events)));
    if events_truncated {
        members.push((
            "captured_events_truncated".to_owned(),
            JsonValue::Bool(true),
        ));
    }
    JsonValue::Object(members)
}

fn artifacts_to_json(artifacts: &[EvalArtifact]) -> (Vec<JsonValue>, bool) {
    let mut remaining_inline_bytes = MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES;
    let items: Vec<JsonValue> = artifacts
        .iter()
        .take(MAX_INLINE_ARTIFACTS)
        .map(|art| artifact_to_json(art, &mut remaining_inline_bytes))
        .collect();
    (items, artifacts.len() > MAX_INLINE_ARTIFACTS)
}

fn events_to_json(events: &[EvalCapturedEvent]) -> (Vec<JsonValue>, bool) {
    let mut remaining_inline_bytes = MAX_TOTAL_INLINE_EVENT_BODY_BYTES;
    let items: Vec<JsonValue> = events
        .iter()
        .take(MAX_INLINE_EVENTS)
        .map(|ev| event_to_json(ev, &mut remaining_inline_bytes))
        .collect();
    (items, events.len() > MAX_INLINE_EVENTS)
}

fn event_to_json(event: &EvalCapturedEvent, remaining_inline_bytes: &mut usize) -> JsonValue {
    let mut members = vec![
        ("kind".to_owned(), JsonValue::str(event.kind.as_str())),
        ("target".to_owned(), JsonValue::str(&event.target)),
        ("detail".to_owned(), JsonValue::str(&event.detail)),
    ];
    if let Some(body) = &event.body {
        let head = body.get(..16).unwrap_or(body);
        members.push((
            "body_size".to_owned(),
            JsonValue::Number(body.len().to_string()),
        ));
        members.push((
            "body_head_hex".to_owned(),
            JsonValue::str(&encode_hex(head)),
        ));
        if body.len() <= MAX_INLINE_EVENT_BODY_BYTES && body.len() <= *remaining_inline_bytes {
            *remaining_inline_bytes -= body.len();
            members.push((
                "body_base64".to_owned(),
                JsonValue::str(&encode_base64(body)),
            ));
        } else {
            members.push(("body_base64_truncated".to_owned(), JsonValue::Bool(true)));
        }
    }
    JsonValue::Object(members)
}

fn artifact_to_json(artifact: &EvalArtifact, remaining_inline_bytes: &mut usize) -> JsonValue {
    let head = artifact.bytes.get(..16).unwrap_or(&artifact.bytes);
    let mut members = vec![
        ("kind".to_owned(), JsonValue::str(artifact.kind.as_str())),
        ("path".to_owned(), JsonValue::str(&artifact.path)),
        (
            "size".to_owned(),
            JsonValue::Number(artifact.bytes.len().to_string()),
        ),
        ("head_hex".to_owned(), JsonValue::str(&encode_hex(head))),
    ];
    if artifact.bytes.len() <= MAX_INLINE_ARTIFACT_B64_BYTES
        && artifact.bytes.len() <= *remaining_inline_bytes
    {
        *remaining_inline_bytes -= artifact.bytes.len();
        members.push((
            "base64".to_owned(),
            JsonValue::str(&encode_base64(&artifact.bytes)),
        ));
    } else {
        members.push(("base64_truncated".to_owned(), JsonValue::Bool(true)));
    }
    JsonValue::Object(members)
}

fn missing_env_to_json(entry: &EvalMissingEnv) -> JsonValue {
    JsonValue::object([
        ("kind", JsonValue::str(&entry.kind)),
        ("class", JsonValue::str(&entry.class)),
        ("name", JsonValue::str(&entry.name)),
        ("descriptor", JsonValue::str(&entry.descriptor)),
        ("reason", JsonValue::str(&entry.reason)),
        (
            "caller",
            entry
                .caller
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("suggested_mock", JsonValue::str(&entry.suggested_mock)),
    ])
}

fn trace_entry_to_json(entry: &EvalTraceEntry) -> JsonValue {
    JsonValue::object([
        ("depth", JsonValue::int(i64::from(entry.depth))),
        ("method", JsonValue::str(&entry.method)),
        ("args", JsonValue::str(&entry.args_summary)),
        ("outcome", JsonValue::str(&entry.outcome)),
    ])
}

fn static_change_to_json(change: &EvalStaticChange) -> JsonValue {
    JsonValue::object([
        ("field", JsonValue::str(&change.field)),
        ("value", wire_value_to_eval_json(&change.value)),
    ])
}

/// Formats a [`WireValue`] into a clean, bounded JSON representation for evaluation responses.
#[must_use]
pub fn wire_value_to_eval_json(val: &WireValue) -> JsonValue {
    wire_value_to_eval_json_at(val, 0)
}

fn wire_value_to_eval_json_at(val: &WireValue, depth: usize) -> JsonValue {
    if depth >= MAX_NESTING_DEPTH {
        return JsonValue::object([
            ("type", JsonValue::str(&val.type_descriptor())),
            ("truncated", JsonValue::Bool(true)),
        ]);
    }
    match val {
        WireValue::Int(n) => JsonValue::object([
            ("type", JsonValue::str("int")),
            ("value", JsonValue::int(i64::from(*n))),
        ]),
        WireValue::Long(n) => JsonValue::object([
            ("type", JsonValue::str("long")),
            ("value", JsonValue::str(&n.to_string())),
        ]),
        WireValue::Byte(n) => JsonValue::object([
            ("type", JsonValue::str("byte")),
            ("value", JsonValue::int(i64::from(*n))),
        ]),
        WireValue::Short(n) => JsonValue::object([
            ("type", JsonValue::str("short")),
            ("value", JsonValue::int(i64::from(*n))),
        ]),
        WireValue::Boolean(b) => JsonValue::object([
            ("type", JsonValue::str("boolean")),
            ("value", JsonValue::Bool(*b)),
        ]),
        WireValue::Char(c) => JsonValue::object([
            ("type", JsonValue::str("char")),
            ("codeUnit", JsonValue::int(i64::from(*c))),
            ("value", JsonValue::String(vec![*c])),
        ]),
        WireValue::Float(bits) => float_to_eval_json(*bits),
        WireValue::Double(bits) => double_to_eval_json(*bits),
        WireValue::String(units) => {
            let truncated = units.len() > MAX_INLINE_STRING_UNITS;
            let shown = if truncated {
                units.get(..MAX_INLINE_STRING_UNITS).unwrap_or(units)
            } else {
                units
            };
            let mut members = vec![
                ("type".to_owned(), JsonValue::str("String")),
                ("value".to_owned(), JsonValue::String(shown.to_vec())),
            ];
            if truncated {
                members.push((
                    "length".to_owned(),
                    JsonValue::Number(units.len().to_string()),
                ));
                members.push(("truncated".to_owned(), JsonValue::Bool(true)));
            }
            JsonValue::Object(members)
        }
        WireValue::Class(desc) => JsonValue::object([
            ("type", JsonValue::str("Class")),
            ("value", JsonValue::str(desc)),
        ]),
        WireValue::Null(ty) => JsonValue::object([
            ("type", JsonValue::str("null")),
            ("class", JsonValue::str(ty)),
            ("value", JsonValue::Null),
        ]),
        WireValue::Unknown { ty, .. } => JsonValue::object([
            ("type", JsonValue::str("unknown")),
            ("class", JsonValue::str(ty)),
        ]),
        WireValue::Object { ty, build } => JsonValue::object([
            ("type", JsonValue::str("object")),
            ("class", JsonValue::str(ty)),
            ("steps", JsonValue::Number(build.len().to_string())),
        ]),
        WireValue::Array(arr) => wire_array_to_eval_json(arr, depth),
    }
}

fn float_to_eval_json(bits: u32) -> JsonValue {
    let f = f32::from_bits(bits);
    if f.is_finite() {
        JsonValue::object([
            ("type", JsonValue::str("float")),
            ("value", JsonValue::Number(f.to_string())),
        ])
    } else {
        let label = if f.is_nan() {
            "NaN"
        } else if f.is_sign_positive() {
            "Infinity"
        } else {
            "-Infinity"
        };
        JsonValue::object([
            ("type", JsonValue::str("float")),
            ("value", JsonValue::str(label)),
            ("bits", JsonValue::int(i64::from(bits as i32))),
        ])
    }
}

fn double_to_eval_json(bits: u64) -> JsonValue {
    let d = f64::from_bits(bits);
    if d.is_finite() {
        JsonValue::object([
            ("type", JsonValue::str("double")),
            ("value", JsonValue::Number(d.to_string())),
        ])
    } else {
        let label = if d.is_nan() {
            "NaN"
        } else if d.is_sign_positive() {
            "Infinity"
        } else {
            "-Infinity"
        };
        JsonValue::object([
            ("type", JsonValue::str("double")),
            ("value", JsonValue::str(label)),
            ("bits", JsonValue::str(&(bits as i64).to_string())),
        ])
    }
}

fn wire_array_to_eval_json(arr: &WireArray, depth: usize) -> JsonValue {
    match arr {
        WireArray::Byte(bytes) => {
            let truncated = bytes.len() > MAX_INLINE_BYTES;
            let shown = if truncated {
                bytes.get(..MAX_INLINE_BYTES).unwrap_or(bytes)
            } else {
                bytes
            };
            let raw: Vec<u8> = shown.iter().map(|&b| b as u8).collect();
            let mut members = vec![
                ("type".to_owned(), JsonValue::str("byte[]")),
                (
                    "length".to_owned(),
                    JsonValue::Number(bytes.len().to_string()),
                ),
                ("hex".to_owned(), JsonValue::str(&encode_hex(&raw))),
                ("base64".to_owned(), JsonValue::str(&encode_base64(&raw))),
            ];
            if truncated {
                members.push(("truncated".to_owned(), JsonValue::Bool(true)));
            }
            JsonValue::Object(members)
        }
        WireArray::Boolean(items) => {
            let truncated = items.len() > MAX_INLINE_ARRAY_ITEMS;
            let shown = items.iter().take(MAX_INLINE_ARRAY_ITEMS);
            let mut members = vec![
                ("type".to_owned(), JsonValue::str("boolean[]")),
                (
                    "length".to_owned(),
                    JsonValue::Number(items.len().to_string()),
                ),
                (
                    "values".to_owned(),
                    JsonValue::Array(shown.map(|&b| JsonValue::Bool(b)).collect()),
                ),
            ];
            if truncated {
                members.push(("truncated".to_owned(), JsonValue::Bool(true)));
            }
            JsonValue::Object(members)
        }
        WireArray::Char(items) => {
            let truncated = items.len() > MAX_INLINE_ARRAY_ITEMS;
            let shown = if truncated {
                items.get(..MAX_INLINE_ARRAY_ITEMS).unwrap_or(items)
            } else {
                items
            };
            let mut members = vec![
                ("type".to_owned(), JsonValue::str("char[]")),
                (
                    "length".to_owned(),
                    JsonValue::Number(items.len().to_string()),
                ),
                ("value".to_owned(), JsonValue::String(shown.to_vec())),
                (
                    "values".to_owned(),
                    JsonValue::Array(
                        shown
                            .iter()
                            .map(|&c| JsonValue::int(i64::from(c)))
                            .collect(),
                    ),
                ),
            ];
            if truncated {
                members.push(("truncated".to_owned(), JsonValue::Bool(true)));
            }
            JsonValue::Object(members)
        }
        WireArray::Short(items) => primitive_array_json(
            "short[]",
            items.len(),
            items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|&n| JsonValue::int(i64::from(n)))
                .collect(),
        ),
        WireArray::Int(items) => primitive_array_json(
            "int[]",
            items.len(),
            items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|&n| JsonValue::int(i64::from(n)))
                .collect(),
        ),
        WireArray::Long(items) => primitive_array_json(
            "long[]",
            items.len(),
            items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|&n| JsonValue::str(&n.to_string()))
                .collect(),
        ),
        WireArray::Float(items) => primitive_array_json(
            "float[]",
            items.len(),
            items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|&bits| {
                    let f = f32::from_bits(bits);
                    if f.is_finite() {
                        JsonValue::Number(f.to_string())
                    } else if f.is_nan() {
                        JsonValue::str("NaN")
                    } else if f.is_sign_positive() {
                        JsonValue::str("Infinity")
                    } else {
                        JsonValue::str("-Infinity")
                    }
                })
                .collect(),
        ),
        WireArray::Double(items) => primitive_array_json(
            "double[]",
            items.len(),
            items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|&bits| {
                    let d = f64::from_bits(bits);
                    if d.is_finite() {
                        JsonValue::Number(d.to_string())
                    } else if d.is_nan() {
                        JsonValue::str("NaN")
                    } else if d.is_sign_positive() {
                        JsonValue::str("Infinity")
                    } else {
                        JsonValue::str("-Infinity")
                    }
                })
                .collect(),
        ),
        WireArray::Ref { ty, items } => {
            let truncated = items.len() > MAX_INLINE_ARRAY_ITEMS;
            let ty_label = if ty.as_ref() == "[Ljava/lang/String;" {
                "String[]"
            } else {
                ty.as_ref()
            };
            let values: Vec<JsonValue> = items
                .iter()
                .take(MAX_INLINE_ARRAY_ITEMS)
                .map(|item| wire_value_to_eval_json_at(item, depth + 1))
                .collect();
            let mut members = vec![
                ("type".to_owned(), JsonValue::str(ty_label)),
                (
                    "length".to_owned(),
                    JsonValue::Number(items.len().to_string()),
                ),
                ("values".to_owned(), JsonValue::Array(values)),
            ];
            if truncated {
                members.push(("truncated".to_owned(), JsonValue::Bool(true)));
            }
            JsonValue::Object(members)
        }
    }
}

fn primitive_array_json(ty: &str, total: usize, shown: Vec<JsonValue>) -> JsonValue {
    let mut members = vec![
        ("type".to_owned(), JsonValue::str(ty)),
        ("length".to_owned(), JsonValue::Number(total.to_string())),
        ("values".to_owned(), JsonValue::Array(shown)),
    ];
    if total > MAX_INLINE_ARRAY_ITEMS {
        members.push(("truncated".to_owned(), JsonValue::Bool(true)));
    }
    JsonValue::Object(members)
}

/// Decodes a standard RFC 4648 Base64 string (ignoring ASCII whitespace) into raw bytes,
/// capping the decoded length at `max_bytes` **before** allocating.
pub fn decode_base64(input: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    let non_ws = input.bytes().filter(|b| !b.is_ascii_whitespace()).count();
    if non_ws == 0 {
        return Ok(Vec::new());
    }
    if non_ws % 4 != 0 {
        return Err(format!(
            "invalid base64 length {non_ws} (must be a multiple of 4)"
        ));
    }
    let total_chunks = non_ws / 4;
    let estimated = total_chunks.saturating_mul(3);
    if estimated > max_bytes.saturating_add(2) {
        return Err(format!("base64 payload exceeds limit of {max_bytes} bytes"));
    }
    let cap = ((input.len() / 4).saturating_mul(3))
        .min(max_bytes)
        .min(estimated);
    let mut out = Vec::with_capacity(cap);
    let mut iter = input.bytes().filter(|b| !b.is_ascii_whitespace());
    for chunk_idx in 0..total_chunks {
        let is_last = chunk_idx + 1 == total_chunks;
        let (Some(c0), Some(c1), Some(c2), Some(c3)) =
            (iter.next(), iter.next(), iter.next(), iter.next())
        else {
            break;
        };
        let v0 = b64_val(c0).ok_or_else(|| format!("invalid base64 byte 0x{c0:02x}"))?;
        let v1 = b64_val(c1).ok_or_else(|| format!("invalid base64 byte 0x{c1:02x}"))?;
        if c2 == b'=' {
            if !is_last || c3 != b'=' {
                return Err("invalid base64 padding".to_owned());
            }
            if (v1 & 0x0f) != 0 {
                return Err("non-canonical base64 trailing bits".to_owned());
            }
            if out.len() + 1 > max_bytes {
                return Err(format!(
                    "base64 decoded length exceeds limit of {max_bytes} bytes"
                ));
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else {
            let v2 = b64_val(c2).ok_or_else(|| format!("invalid base64 byte 0x{c2:02x}"))?;
            if c3 == b'=' {
                if !is_last {
                    return Err("invalid base64 padding".to_owned());
                }
                if (v2 & 0x03) != 0 {
                    return Err("non-canonical base64 trailing bits".to_owned());
                }
                if out.len() + 2 > max_bytes {
                    return Err(format!(
                        "base64 decoded length exceeds limit of {max_bytes} bytes"
                    ));
                }
                out.push((v0 << 2) | (v1 >> 4));
                out.push((v1 << 4) | (v2 >> 2));
            } else {
                let v3 = b64_val(c3).ok_or_else(|| format!("invalid base64 byte 0x{c3:02x}"))?;
                if out.len() + 3 > max_bytes {
                    return Err(format!(
                        "base64 decoded length exceeds limit of {max_bytes} bytes"
                    ));
                }
                out.push((v0 << 2) | (v1 >> 4));
                out.push((v1 << 4) | (v2 >> 2));
                out.push((v2 << 6) | v3);
            }
        }
    }
    Ok(out)
}

const fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = *chunk.first().unwrap_or(&0);
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let i0 = ((n >> 18) & 0x3f) as usize;
        let i1 = ((n >> 12) & 0x3f) as usize;
        let i2 = ((n >> 6) & 0x3f) as usize;
        let i3 = (n & 0x3f) as usize;
        if let Some(&c) = TABLE.get(i0) {
            out.push(c as char);
        }
        if let Some(&c) = TABLE.get(i1) {
            out.push(c as char);
        }
        if chunk.len() > 1 {
            if let Some(&c) = TABLE.get(i2) {
                out.push(c as char);
            }
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            if let Some(&c) = TABLE.get(i3) {
                out.push(c as char);
            }
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_json(text: &str) -> JsonValue {
        JsonValue::parse(text).unwrap()
    }

    #[test]
    fn parses_untyped_json_scalars() {
        assert_eq!(
            parse_eval_arg(&parse_json("null")).unwrap(),
            WireValue::Null("Ljava/lang/Object;".into())
        );
        assert_eq!(
            parse_eval_arg(&parse_json("true")).unwrap(),
            WireValue::Boolean(true)
        );
        assert_eq!(
            parse_eval_arg(&parse_json("42")).unwrap(),
            WireValue::Int(42)
        );
        assert_eq!(
            parse_eval_arg(&parse_json("3000000000")).unwrap(),
            WireValue::Long(3_000_000_000)
        );
        assert_eq!(
            parse_eval_arg(&parse_json("1.5")).unwrap(),
            WireValue::Double(1.5_f64.to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#""hello""#)).unwrap(),
            WireValue::string("hello")
        );
        // Bare arrays are refused with a clear message.
        assert!(parse_eval_arg(&parse_json("[1, 2, 3]")).is_err());
    }

    #[test]
    fn parses_typed_primitives_and_arrays() {
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"byte","value":-5}"#)).unwrap(),
            WireValue::Byte(-5)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"byte","value":255}"#)).unwrap(),
            WireValue::Byte(-1)
        );
        assert!(parse_eval_arg(&parse_json(r#"{"type":"byte","value":256}"#)).is_err());

        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"short","value":1234}"#)).unwrap(),
            WireValue::Short(1234)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"char","value":"A"}"#)).unwrap(),
            WireValue::Char(65)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"char","value":65}"#)).unwrap(),
            WireValue::Char(65)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"int","value":-7}"#)).unwrap(),
            WireValue::Int(-7)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"long","value":99}"#)).unwrap(),
            WireValue::Long(99)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(
                r#"{"type":"long","value":"9223372036854775807"}"#
            ))
            .unwrap(),
            WireValue::Long(i64::MAX)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"float","value":1.5}"#)).unwrap(),
            WireValue::Float(1.5_f32.to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"double","value":2.5}"#)).unwrap(),
            WireValue::Double(2.5_f64.to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"boolean","value":false}"#)).unwrap(),
            WireValue::Boolean(false)
        );

        // byte[] via base64, hex, and values
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"byte[]","base64":"AQID"}"#)).unwrap(),
            WireValue::Array(WireArray::Byte(vec![1, 2, 3]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"byte[]","hex":"deadbeef"}"#)).unwrap(),
            WireValue::Array(WireArray::Byte(vec![
                0xde_u8 as i8,
                0xad_u8 as i8,
                0xbe_u8 as i8,
                0xef_u8 as i8,
            ]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"byte[]","values":[1,-2,255]}"#)).unwrap(),
            WireValue::Array(WireArray::Byte(vec![1, -2, -1]))
        );
        // Reject ambiguous byte[] with two encodings.
        assert!(
            parse_eval_arg(&parse_json(
                r#"{"type":"byte[]","hex":"01","base64":"AQ=="}"#
            ))
            .is_err()
        );

        // Other typed arrays
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"int[]","values":[10,20]}"#)).unwrap(),
            WireValue::Array(WireArray::Int(vec![10, 20]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"char[]","values":["a",66]}"#)).unwrap(),
            WireValue::Array(WireArray::Char(vec![97, 66]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"short[]","values":[-1,2]}"#)).unwrap(),
            WireValue::Array(WireArray::Short(vec![-1, 2]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(
                r#"{"type":"long[]","values":[1,"9007199254740993"]}"#
            ))
            .unwrap(),
            WireValue::Array(WireArray::Long(vec![1, 9_007_199_254_740_993]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"boolean[]","values":[true,false]}"#)).unwrap(),
            WireValue::Array(WireArray::Boolean(vec![true, false]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"float[]","values":[1.25]}"#)).unwrap(),
            WireValue::Array(WireArray::Float(vec![1.25_f32.to_bits()]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"double[]","values":[3.5]}"#)).unwrap(),
            WireValue::Array(WireArray::Double(vec![3.5_f64.to_bits()]))
        );
        assert_eq!(
            parse_eval_arg(&parse_json(
                r#"{"type":"String[]","values":["a",null,"b"]}"#
            ))
            .unwrap(),
            WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![
                    WireValue::string("a"),
                    WireValue::Null("Ljava/lang/String;".into()),
                    WireValue::string("b"),
                ],
            })
        );
    }

    #[test]
    fn parses_mocks_and_caller() {
        let mocks = parse_eval_mocks(&parse_json(
            r#"[
                {"class":"Landroid/os/Build;","name":"MODEL","descriptor":"Ljava/lang/String;","return":"Pixel"},
                {"class":"Lcom/example/Env;","name":"secret","descriptor":"()[B","return":{"type":"byte[]","hex":"0102"}}
            ]"#,
        ))
        .unwrap();
        assert_eq!(mocks.len(), 2);
        assert_eq!(mocks[0].member.class.as_ref(), "Landroid/os/Build;");
        assert_eq!(mocks[0].return_value, WireValue::string("Pixel"));
        assert_eq!(
            mocks[1].return_value,
            WireValue::Array(WireArray::Byte(vec![1, 2]))
        );

        let caller = parse_eval_caller(&parse_json(
            r#"{"class":"com.example.Main","method":"onCreate","file":"Main.java","line":42}"#,
        ))
        .unwrap();
        assert_eq!(caller.class_name.as_ref(), "com.example.Main");
        assert_eq!(caller.method_name.as_ref(), "onCreate");
        assert_eq!(caller.file_name.as_deref(), Some("Main.java"));
        assert_eq!(caller.line_number, 42);
    }

    #[test]
    fn serializes_eval_response_cleanly() {
        let resp = EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("decrypted")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: vec![EvalTraceEntry {
                depth: 0,
                method: "La/B;->dec(I)Ljava/lang/String;".into(),
                args_summary: "(1)".into(),
                outcome: "returned \"decrypted\"".into(),
            }],
            mutated_statics: vec![EvalStaticChange {
                field: "La/B;->COUNT:I".into(),
                value: WireValue::Int(1),
            }],
            fuel_used: 123,
        };
        let json = eval_response_to_json(&resp);
        assert_eq!(
            json.get("status").and_then(JsonValue::as_string).as_deref(),
            Some("returned")
        );
        assert_eq!(
            json.get("value")
                .and_then(|v| v.get("value"))
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("decrypted")
        );
        assert_eq!(json.get("threw"), Some(&JsonValue::Null));
        assert_eq!(json.get("refusal"), Some(&JsonValue::Null));
        assert_eq!(json.get("trace").unwrap().items().len(), 1);
        assert_eq!(json.get("mutatedStatics").unwrap().items().len(), 1);
        assert_eq!(json.get("fuelUsed").and_then(JsonValue::as_u64), Some(123));
    }

    #[test]
    fn base64_round_trip_and_errors() {
        for sample in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
        ] {
            let enc = encode_base64(sample);
            assert_eq!(decode_base64(&enc, 1024).unwrap(), sample);
        }
        assert!(decode_base64("abc", 1024).is_err());
        assert!(decode_base64("====", 1024).is_err());
        assert!(decode_base64("A===", 1024).is_err());
        assert!(decode_base64("AQID", 2).is_err());
    }

    #[test]
    fn enforces_input_caps_and_canonical_wire_restrictions() {
        // Canonical wire `object` recipe is rejected (top-level and nested).
        let obj_recipe = parse_json(
            r#"{"t":"object","type":"Ljavax/crypto/Cipher;","build":[{"class":"Ljavax/crypto/Cipher;","name":"getInstance","descriptor":"(Ljava/lang/String;)Ljavax/crypto/Cipher;","args":[{"t":"string","v":"AES"}]}]}"#,
        );
        assert!(parse_eval_arg(&obj_recipe).is_err());

        let nested_obj_recipe = parse_json(
            r#"{"t":"[Ljava/lang/Object;","v":[{"t":"object","type":"Ljavax/crypto/Cipher;","build":[{"class":"Ljavax/crypto/Cipher;","name":"getInstance","descriptor":"(Ljava/lang/String;)Ljavax/crypto/Cipher;","args":[{"t":"string","v":"AES"}]}]}]}"#,
        );
        assert!(parse_eval_arg(&nested_obj_recipe).is_err());

        // Canonical scalar & array wire objects remain allowed.
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"t":"int","v":7}"#)).unwrap(),
            WireValue::Int(7)
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"t":"[B","v":[1,-2]}"#)).unwrap(),
            WireValue::Array(WireArray::Byte(vec![1, -2]))
        );

        // Arg count cap (> 64 rejected).
        let too_many_args = JsonValue::Array(vec![JsonValue::int(1); MAX_EVAL_ARGS + 1]);
        assert!(parse_eval_args(&too_many_args).is_err());
        let max_args = JsonValue::Array(vec![JsonValue::int(1); MAX_EVAL_ARGS]);
        assert_eq!(parse_eval_args(&max_args).unwrap().len(), MAX_EVAL_ARGS);

        // Mock count cap (> 64 rejected).
        let one_mock = parse_json(
            r#"{"class":"Landroid/os/Build;","name":"MODEL","descriptor":"Ljava/lang/String;","return":"x"}"#,
        );
        let too_many_mocks = JsonValue::Array(vec![one_mock; MAX_EVAL_MOCKS + 1]);
        assert!(parse_eval_mocks(&too_many_mocks).is_err());

        // String length cap (> MAX_EVAL_STRING_CHARS rejected).
        let huge_str = JsonValue::String(vec![b'a' as u16; MAX_EVAL_STRING_CHARS + 1]);
        assert!(parse_eval_arg(&huge_str).is_err());

        // Cumulative array elements cap across multiple args.
        let half_plus_one = MAX_EVAL_ARRAY_ELEMENTS / 2 + 1;
        let big_arr = JsonValue::object([
            ("type", JsonValue::str("int[]")),
            (
                "values",
                JsonValue::Array(vec![JsonValue::int(0); half_plus_one]),
            ),
        ]);
        let two_big = JsonValue::Array(vec![big_arr.clone(), big_arr]);
        assert!(parse_eval_args(&two_big).is_err());

        // Bounded hex parser rejects oversized hex strings without allocating.
        assert!(parse_hex_bytes_bounded("deadbeef", 3).is_err());
        assert_eq!(
            parse_hex_bytes_bounded("deadbeef", 4).unwrap(),
            vec![0xde, 0xad, 0xbe, 0xef]
        );
    }

    #[test]
    fn caller_line_bounds_and_unsigned_float_double_bits() {
        assert!(
            parse_eval_caller(&parse_json(r#"{"class":"a.B","method":"m","line":-2}"#)).is_err()
        );
        assert_eq!(
            parse_eval_caller(&parse_json(r#"{"class":"a.B","method":"m","line":-1}"#))
                .unwrap()
                .line_number,
            -1
        );

        // Unsigned hex bit patterns for float (-1.0f = 0xbf800000) and double (-1.0d = 0xbff0000000000000).
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"float","bits":"0xbf800000"}"#)).unwrap(),
            WireValue::Float((-1.0_f32).to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"float","bits":3212836864}"#)).unwrap(),
            WireValue::Float((-1.0_f32).to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(r#"{"type":"float","bits":-1082130432}"#)).unwrap(),
            WireValue::Float((-1.0_f32).to_bits())
        );
        assert_eq!(
            parse_eval_arg(&parse_json(
                r#"{"type":"double","bits":"0xbff0000000000000"}"#
            ))
            .unwrap(),
            WireValue::Double((-1.0_f64).to_bits())
        );
        assert!(parse_eval_arg(&parse_json(r#"{"type":"float","bits":"0x100000000"}"#)).is_err());
    }

    #[test]
    fn parses_wires_overlays_min_sdk_and_serializes_missing_env() {
        let wires = parse_eval_wires(&parse_json(
            r#"[
                {"target": "Lcom/example/Target;->bad()I", "replacement": "Lprobe/Hook;->good()I"},
                {
                    "target_class": "com.example.A",
                    "target_name": "f",
                    "target_descriptor": "(I)I",
                    "replacement_class": "Lprobe/K;",
                    "replacement_name": "g",
                    "replacement_descriptor": "(I)I"
                }
            ]"#,
        ))
        .unwrap();
        assert_eq!(wires.len(), 2);
        assert_eq!(wires[0].target_class, "Lcom/example/Target;");
        assert_eq!(wires[0].replacement_class, "Lprobe/Hook;");
        assert_eq!(wires[1].target_class, "Lcom/example/A;");
        assert!(
            parse_eval_wires(&parse_json(
                r#"[{"target":"bad","replacement":"Lprobe/K;->g()I"}]"#
            ))
            .is_err()
        );
        let too_many_wires = JsonValue::Array(vec![
            parse_json(
                r#"{"target":"La/A;->m()V","replacement":"Lb/B;->m()V"}"#
            );
            MAX_EVAL_WIRES + 1
        ]);
        assert!(parse_eval_wires(&too_many_wires).is_err());

        let overlays = parse_eval_overlays(&parse_json(
            r#"[
                {"dex_path": "/tmp/probe.dex"},
                {"java_path": "/tmp/Hook.java"},
                {"filename": "K.java", "java_source": "package p; public class K { public static int x() { return 1; } }"}
            ]"#,
        ))
        .unwrap();
        assert_eq!(overlays.len(), 3);
        assert_eq!(
            overlays[0],
            EvalOverlay::DexFile(PathBuf::from("/tmp/probe.dex"))
        );
        assert_eq!(
            overlays[1],
            EvalOverlay::JavaFile(PathBuf::from("/tmp/Hook.java"))
        );
        assert!(matches!(
            &overlays[2],
            EvalOverlay::JavaSource { filename, .. } if filename == "K.java"
        ));

        for bad in [
            r#"[{"filename": "../Escape.java", "java_source": "class Escape {}"}]"#,
            r#"[{"filename": "a/B.java", "java_source": "class B {}"}]"#,
            r#"[{"filename": "B.txt", "java_source": "class B {}"}]"#,
            r#"[{"filename": "@arg.java", "java_source": "class A {}"}]"#,
            r#"[{"filename": "-bad.java", "java_source": "class B {}"}]"#,
            r#"[{"filename": "1Bad.java", "java_source": "class B {}"}]"#,
            r#"[{"filename": "Bad Name.java", "java_source": "class B {}"}]"#,
            r#"[{"filename": "Upper.JAVA", "java_source": "class Upper {}"}]"#,
            r#"[{"dex_path": "/tmp/a.dex", "java_path": "/tmp/b.java"}]"#,
            r#"[{"dex_path": "/tmp/a.txt"}]"#,
            r#"[{"java_path": "/tmp/Upper.JAVA"}]"#,
            r#"[{"java_path": "/tmp/@arg.java"}]"#,
            r#"[{"java_path": "/tmp/-bad.java"}]"#,
            r#"[{"dex_path": "/tmp/a.dex", "extra": true}]"#,
            r#"[{"filename": "K.java", "java_source": "class K {}", "unknown_key": 1}]"#,
        ] {
            assert!(parse_eval_overlays(&parse_json(bad)).is_err(), "{bad}");
        }
        for bad_wire in [
            r#"[{"target": 123, "replacement": "Lprobe/K;->g()I"}]"#,
            r#"[{"target": "Lcom/example/A;->f()I", "replacement": true}]"#,
            r#"[{"target": "Lcom/example/A;->f()I", "replacement": "Lprobe/K;->g()I", "extra": 1}]"#,
            r#"[{"target": "Lcom/example/A;->f()I", "target_class": "Lcom/example/A;", "replacement": "Lprobe/K;->g()I"}]"#,
            r#"[{"target_class": 42, "target_name": "f", "target_descriptor": "()I", "replacement": "Lprobe/K;->g()I"}]"#,
        ] {
            assert!(
                parse_eval_wires(&parse_json(bad_wire)).is_err(),
                "{bad_wire}"
            );
        }
        let too_many_overlays = JsonValue::Array(vec![
            parse_json(r#"{"dex_path":"/tmp/a.dex"}"#);
            MAX_EVAL_OVERLAYS + 1
        ]);
        assert!(parse_eval_overlays(&too_many_overlays).is_err());

        assert_eq!(parse_eval_min_sdk(&parse_json("21")).unwrap(), 21);
        assert!(parse_eval_min_sdk(&parse_json("0")).is_err());
        assert!(parse_eval_min_sdk(&parse_json("1001")).is_err());
        assert!(parse_eval_min_sdk(&parse_json(r#""21""#)).is_err());

        let base_resp = EvalResponse {
            status: EvalStatus::Refused,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: Some("unmodelled".into()),
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        };
        let empty_report_json = eval_report_to_json(&EvalReport::from(base_resp.clone()));
        assert!(empty_report_json.get("missing_env").is_none());

        let report_with_env = EvalReport {
            response: base_resp,
            missing_env: vec![EvalMissingEnv {
                kind: "method".to_owned(),
                class: "Landroid/provider/Settings$Secure;".to_owned(),
                name: "getString".to_owned(),
                descriptor:
                    "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;"
                        .to_owned(),
                reason: "unmodelled method".to_owned(),
                caller: Some("Lcom/example/App;->id()Ljava/lang/String;".to_owned()),
                suggested_mock:
                    "--mock 'Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;=str:0000000000000000'"
                        .to_owned(),
            }],
            artifacts: Vec::new(),
            events: Vec::new(),
        };
        let env_json = eval_report_to_json(&report_with_env);
        let env_items = env_json.get("missing_env").unwrap().items();
        assert_eq!(env_items.len(), 1);
        assert_eq!(
            env_items[0]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("method")
        );
        assert_eq!(
            env_items[0]
                .get("caller")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("Lcom/example/App;->id()Ljava/lang/String;")
        );
    }

    #[test]
    fn unicode_escape_unescape_and_confusable_skeleton_helpers() {
        assert_eq!(unescape_java_unicode("plain").unwrap(), "plain");
        assert_eq!(
            unescape_java_unicode(r"Lpkg/Vo;->\u0435ay()[B").unwrap(),
            "Lpkg/Vo;->\u{0435}ay()[B"
        );
        // UTF-16 surrogate pair (U+1F600 😀 = \uD83D\uDE00)
        assert_eq!(
            unescape_java_unicode(r"x\uD83D\uDE00y").unwrap(),
            "x\u{1F600}y"
        );
        assert_eq!(
            escape_non_ascii_unicode("Lpkg/Vo;->\u{0435}ay()[B"),
            r"Lpkg/Vo;->\u0435ay()[B"
        );
        assert_eq!(
            escape_non_ascii_unicode("a\nb\u{1F600}"),
            r"a\u000ab\ud83d\ude00"
        );
        assert_eq!(
            unescape_java_unicode(&escape_non_ascii_unicode("a\nb\u{1F600}\u{0435}")).unwrap(),
            "a\nb\u{1F600}\u{0435}"
        );

        for bad in [
            r"\u12",
            r"\uZZZZ",
            r"\uD83D",
            r"\uD83Dabc",
            r"\uD83D\u0041",
            r"\uDE00",
        ] {
            assert!(
                unescape_java_unicode(bad).is_err(),
                "expected err for {bad}"
            );
        }

        // Confusable skeleton maps Cyrillic & Greek lookalikes to lowercase ASCII
        assert_eq!(confusable_skeleton("\u{0435}ay"), "eay");
        assert_eq!(confusable_skeleton("Eay"), "eay");
        assert_eq!(
            confusable_skeleton(
                "\u{0410}\u{0412}\u{0415}\u{041A}\u{041C}\u{041D}\u{041E}\u{0420}\u{0421}\u{0422}\u{0425}"
            ),
            "abekmhopctx"
        );
        assert_eq!(
            confusable_skeleton(
                "\u{0391}\u{0392}\u{0395}\u{0397}\u{0399}\u{039A}\u{039C}\u{039D}\u{039F}\u{03A1}\u{03A4}\u{03A7}"
            ),
            "abehikmnoptx"
        );
        assert_eq!(
            confusable_skeleton(
                "\u{03B1}\u{03B5}\u{03B9}\u{03BA}\u{03BD}\u{03BF}\u{03C1}\u{03C4}\u{03C9}"
            ),
            "aeikvoptw"
        );

        // Mocks & wires decode literal `\uXXXX` escapes (e.g. `\\u0435` in JSON)
        let mocks = parse_eval_mocks(&parse_json(
            r#"[{"class":"Lpkg/\\u0412o;","name":"\\u0435ay","descriptor":"()Lpkg/\\u0412o;","return":null}]"#,
        ))
        .unwrap();
        assert_eq!(mocks[0].member.class.as_ref(), "Lpkg/\u{0412}o;");
        assert_eq!(mocks[0].member.name.as_ref(), "\u{0435}ay");
        assert_eq!(mocks[0].member.descriptor.as_ref(), "()Lpkg/\u{0412}o;");

        let wires = parse_eval_wires(&parse_json(
            r#"[
                {"target":"Lpkg/Vo;->\\u0435ay()I","replacement":"Lprobe/K;->impl()I"},
                {"target_class":"Lpkg/\\u0412o;","target_name":"\\u0435ay","target_descriptor":"()I","replacement_class":"Lprobe/K;","replacement_name":"\\u0430bc","replacement_descriptor":"()I"}
            ]"#,
        ))
        .unwrap();
        assert_eq!(wires[0].target_name, "\u{0435}ay");
        assert_eq!(wires[1].target_class, "Lpkg/\u{0412}o;");
        assert_eq!(wires[1].target_name, "\u{0435}ay");
        assert_eq!(wires[1].replacement_name, "\u{0430}bc");

        // Malformed `\u` in mock or wire is rejected cleanly
        assert!(
            parse_eval_mocks(&parse_json(
                r#"[{"class":"Lpkg/A;","name":"\\u12","descriptor":"()I","return":1}]"#
            ))
            .is_err()
        );
        assert!(
            parse_eval_wires(&parse_json(
                r#"[{"target":"Lpkg/A;->\\uZZZZ()I","replacement":"Lprobe/K;->g()I"}]"#
            ))
            .is_err()
        );
    }

    #[test]
    fn parses_device_runidbg_path_and_setup_calls() {
        // device
        assert_eq!(parse_eval_device(None).unwrap(), None);
        assert_eq!(parse_eval_device(Some(&JsonValue::Null)).unwrap(), None);
        for (raw, expected) in [
            ("pixel8pro", "pixel8pro"),
            ("Pixel8Pro", "pixel8pro"),
            ("PIXEL5", "pixel5"),
            ("S24Ultra", "s24ultra"),
            ("Xiaomi14", "xiaomi14"),
        ] {
            assert_eq!(
                parse_eval_device(Some(&JsonValue::str(raw))).unwrap(),
                Some(expected.to_owned())
            );
        }
        for bad in ["", "iphone15", "pixel8pro ", " pixel5", "pixel9"] {
            assert!(
                parse_eval_device(Some(&JsonValue::str(bad))).is_err(),
                "expected error for device `{bad}`"
            );
        }
        assert!(parse_eval_device(Some(&JsonValue::int(8))).is_err());

        // runidbg_path
        assert_eq!(parse_eval_runidbg_path(None).unwrap(), None);
        assert_eq!(
            parse_eval_runidbg_path(Some(&JsonValue::Null)).unwrap(),
            None
        );
        assert_eq!(
            parse_eval_runidbg_path(Some(&JsonValue::str("/opt/bin/runidbg-cli"))).unwrap(),
            Some(PathBuf::from("/opt/bin/runidbg-cli"))
        );
        let exact_max = "a".repeat(MAX_EVAL_RUNIDBG_PATH_BYTES);
        assert_eq!(
            parse_eval_runidbg_path(Some(&JsonValue::str(&exact_max))).unwrap(),
            Some(PathBuf::from(exact_max))
        );
        let too_long = "a".repeat(MAX_EVAL_RUNIDBG_PATH_BYTES + 1);
        assert!(parse_eval_runidbg_path(Some(&JsonValue::str(&too_long))).is_err());
        assert!(parse_eval_runidbg_path(Some(&JsonValue::str(""))).is_err());
        assert!(parse_eval_runidbg_path(Some(&JsonValue::str("   "))).is_err());
        assert!(parse_eval_runidbg_path(Some(&JsonValue::str("/tmp/bad\0path"))).is_err());
        assert!(parse_eval_runidbg_path(Some(&JsonValue::Bool(true))).is_err());

        // setup_calls
        assert_eq!(parse_eval_setup_calls(None).unwrap(), Vec::new());
        assert_eq!(
            parse_eval_setup_calls(Some(&JsonValue::Null)).unwrap(),
            Vec::new()
        );
        let calls = parse_eval_setup_calls(Some(&parse_json(
            r#"[
                {"method": "Lpkg/Init;->\\u0435nit(I)V", "args": [7]},
                {"class": "pkg.\\u0412ox", "name": "\\u0435ay", "descriptor": "(Ljava/lang/String;)V", "args": ["seed"]},
                {"class": "Lpkg/App;", "name": "boot"},
                {"method": "Lpkg/Single;->\\u005cu0435()V"}
            ]"#,
        )))
        .unwrap();
        assert_eq!(calls.len(), 4);
        assert_eq!(
            calls[0],
            EvalSetupCall {
                target: EvalMethodOverride::FullDescriptor(
                    "Lpkg/Init;->\u{0435}nit(I)V".to_owned()
                ),
                args: vec![WireValue::Int(7)],
            }
        );
        assert_eq!(
            calls[1],
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "pkg.\u{0412}ox".to_owned(),
                    name: "\u{0435}ay".to_owned(),
                    descriptor: Some("(Ljava/lang/String;)V".to_owned()),
                },
                args: vec![WireValue::string("seed")],
            }
        );
        assert_eq!(
            calls[2],
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "Lpkg/App;".to_owned(),
                    name: "boot".to_owned(),
                    descriptor: None,
                },
                args: Vec::new(),
            }
        );
        // Verify `\uXXXX` is unescaped strictly ONCE (`\u005cu0435` -> literal `\u0435`).
        assert_eq!(
            calls[3].target,
            EvalMethodOverride::FullDescriptor(r"Lpkg/Single;->\u0435()V".to_owned())
        );

        // Max 16 allowed, 17 rejected
        let max_calls = JsonValue::Array(vec![
            parse_json(r#"{"method":"La/A;->m()V"}"#);
            MAX_EVAL_SETUP_CALLS
        ]);
        assert_eq!(
            parse_eval_setup_calls(Some(&max_calls)).unwrap().len(),
            MAX_EVAL_SETUP_CALLS
        );
        let too_many_calls = JsonValue::Array(vec![
            parse_json(r#"{"method":"La/A;->m()V"}"#);
            MAX_EVAL_SETUP_CALLS + 1
        ]);
        assert!(parse_eval_setup_calls(Some(&too_many_calls)).is_err());

        // Malformed / unknown-key / conflicting setup_calls rejected
        for bad in [
            r#""not-an-array""#,
            "[123]",
            "[{}]",
            r#"[{"method":""}]"#,
            r#"[{"method":"La/A;->m()V","extra":true}]"#,
            r#"[{"method":"La/A;->m()V","class":"La/A;"}]"#,
            r#"[{"method":"La/A;->m()V","name":"m"}]"#,
            r#"[{"method":"La/A;->m()V","descriptor":"()V"}]"#,
            r#"[{"class":"La/A;"}]"#,
            r#"[{"name":"m"}]"#,
            r#"[{"class":"","name":"m"}]"#,
            r#"[{"class":"La/A;","name":"m","descriptor":""}]"#,
            r#"[{"class":"La/A;","name":"m","args":"bad"}]"#,
            r#"[{"method":"La/A;->\\uZZZZ()V"}]"#,
            r#"[{"class":"La/A;","name":"m","unknown":1}]"#,
        ] {
            assert!(
                parse_eval_setup_calls(Some(&parse_json(bad))).is_err(),
                "expected error for setup_calls `{bad}`"
            );
        }
    }

    #[test]
    fn parses_trace_limit_and_filters_and_serializes_large_trace() {
        assert_eq!(parse_eval_trace_limit(&JsonValue::Null).unwrap(), None);
        assert_eq!(parse_eval_trace_limit(&JsonValue::int(0)).unwrap(), None);
        assert_eq!(
            parse_eval_trace_limit(&JsonValue::int(250)).unwrap(),
            Some(250)
        );
        assert!(parse_eval_trace_limit(&JsonValue::int(-1)).is_err());
        assert!(parse_eval_trace_limit(&JsonValue::str("unlimited")).is_err());
        assert!(parse_eval_trace_limit(&JsonValue::Bool(true)).is_err());

        assert_eq!(
            parse_eval_trace_filters(None, "trace_include").unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            parse_eval_trace_filters(
                Some(&parse_json(r#"["com.example", "\\u0435ay"]"#)),
                "trace_include"
            )
            .unwrap(),
            vec!["com.example".to_owned(), "\u{0435}ay".to_owned()]
        );
        let too_many = JsonValue::Array(vec![JsonValue::str("a"); MAX_EVAL_TRACE_FILTERS + 1]);
        assert!(parse_eval_trace_filters(Some(&too_many), "trace_include").is_err());
        assert!(parse_eval_trace_filters(Some(&parse_json(r#"[""]"#)), "trace_include").is_err());
        assert!(parse_eval_trace_filters(Some(&parse_json(r"[123]")), "trace_exclude").is_err());
        assert!(parse_eval_trace_filters(Some(&parse_json(r#""str""#)), "trace_exclude").is_err());

        // > 512 trace entries are NOT truncated at 512 during JSON serialization.
        let entries: Vec<EvalTraceEntry> = (0..605)
            .map(|i| EvalTraceEntry {
                depth: 1,
                method: "La/B;->step(I)I".into(),
                args_summary: i.to_string().into_boxed_str(),
                outcome: format!("= {i}").into_boxed_str(),
            })
            .collect();
        let resp = EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: entries,
            mutated_statics: Vec::new(),
            fuel_used: 900,
        };
        let json = eval_response_to_json(&resp);
        assert_eq!(json.get("trace").unwrap().items().len(), 605);
        assert!(json.get("traceTruncated").is_none());
    }

    #[test]
    fn serializes_captured_artifacts_inline_and_truncated() {
        use dexrs_plugin::EvalArtifactKind;

        let base_resp = EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 42,
        };

        // Empty artifacts omits `captured_artifacts` and `captured_artifacts_truncated`.
        let empty = eval_report_to_json(&EvalReport::from(base_resp.clone()));
        assert!(empty.get("captured_artifacts").is_none());
        assert!(empty.get("captured_artifacts_truncated").is_none());

        // Mix of DynamicDex, DynamicJar, exact-boundary VfsFile, and oversized (> 256 KiB) VfsFile.
        let dex_bytes: Vec<u8> = b"dex\n035\0\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a".to_vec();
        let jar_bytes: Vec<u8> = b"PK\x03\x04tiny-jar".to_vec();
        let exact_boundary = vec![0x5Au8; MAX_INLINE_ARTIFACT_B64_BYTES];
        let mut oversized = vec![0xCDu8; MAX_INLINE_ARTIFACT_B64_BYTES + 1];
        oversized[..4].copy_from_slice(b"PK\x03\x04");

        let report = EvalReport {
            response: base_resp.clone(),
            missing_env: Vec::new(),
            artifacts: vec![
                EvalArtifact {
                    kind: EvalArtifactKind::DynamicDex,
                    path: "in-memory-dex-0.dex".into(),
                    bytes: dex_bytes.clone(),
                },
                EvalArtifact {
                    kind: EvalArtifactKind::DynamicJar,
                    path: "/data/data/com.app/files/stage2.jar".into(),
                    bytes: jar_bytes.clone(),
                },
                EvalArtifact {
                    kind: EvalArtifactKind::VfsFile,
                    path: "/data/data/com.app/files/exact256k.bin".into(),
                    bytes: exact_boundary,
                },
                EvalArtifact {
                    kind: EvalArtifactKind::VfsFile,
                    path: "/data/data/com.app/files/huge.bin".into(),
                    bytes: oversized,
                },
            ],
            events: Vec::new(),
        };

        let json = eval_report_to_json(&report);
        assert!(json.get("captured_artifacts_truncated").is_none());
        let items = json.get("captured_artifacts").unwrap().items();
        assert_eq!(items.len(), 4);

        // 0: DynamicDex (18 bytes -> head_hex is first 16 bytes, full base64 inline)
        assert_eq!(
            items[0]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dynamic_dex")
        );
        assert_eq!(
            items[0]
                .get("path")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("in-memory-dex-0.dex")
        );
        assert_eq!(items[0].get("size").and_then(JsonValue::as_u64), Some(18));
        assert_eq!(
            items[0]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("6465780a303335000102030405060708")
        );
        let b64_0 = items[0]
            .get("base64")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(decode_base64(&b64_0, 1024).unwrap(), dex_bytes);
        assert!(items[0].get("base64_truncated").is_none());

        // 1: DynamicJar (12 bytes < 16 -> head_hex is all 12 bytes)
        assert_eq!(
            items[1]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dynamic_jar")
        );
        assert_eq!(items[1].get("size").and_then(JsonValue::as_u64), Some(12));
        assert!(
            items[1]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .unwrap()
                .starts_with("504b0304")
        );
        let b64_1 = items[1]
            .get("base64")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(decode_base64(&b64_1, 1024).unwrap(), jar_bytes);
        assert!(items[1].get("base64_truncated").is_none());

        // 2: Exact 256 KiB boundary IS inlined
        assert_eq!(
            items[2]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("vfs_file")
        );
        assert_eq!(
            items[2].get("size").and_then(JsonValue::as_u64),
            Some(MAX_INLINE_ARTIFACT_B64_BYTES as u64)
        );
        assert!(items[2].get("base64").is_some());
        assert!(items[2].get("base64_truncated").is_none());

        // 3: 256 KiB + 1 omits `base64` and sets `base64_truncated: true`
        assert_eq!(
            items[3].get("size").and_then(JsonValue::as_u64),
            Some((MAX_INLINE_ARTIFACT_B64_BYTES + 1) as u64)
        );
        assert_eq!(
            items[3]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("504b0304cdcdcdcdcdcdcdcdcdcdcdcd")
        );
        assert!(items[3].get("base64").is_none());
        assert_eq!(
            items[3]
                .get("base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );

        // Exceeding MAX_INLINE_ARTIFACTS caps list and sets `captured_artifacts_truncated: true`.
        let many: Vec<EvalArtifact> = (0..=MAX_INLINE_ARTIFACTS)
            .map(|i| EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: format!("/tmp/f{i}.bin").into(),
                bytes: vec![i as u8],
            })
            .collect();
        let capped = eval_report_to_json(&EvalReport {
            response: base_resp,
            missing_env: Vec::new(),
            artifacts: many,
            events: Vec::new(),
        });
        assert_eq!(
            capped.get("captured_artifacts").unwrap().items().len(),
            MAX_INLINE_ARTIFACTS
        );
        assert_eq!(
            capped
                .get("captured_artifacts_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[test]
    fn parses_capture_calls_and_http_mocks() {
        // capture_calls: None/null -> empty, unescapes \uXXXX strictly once, enforces <= 32 non-empty
        assert_eq!(
            parse_eval_capture_calls(None).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            parse_eval_capture_calls(Some(&JsonValue::Null)).unwrap(),
            Vec::<String>::new()
        );
        let parsed = parse_eval_capture_calls(Some(&parse_json(
            r#"["Ljavax/crypto/Cipher;->doFinal", "Lpkg/\\u0412ox;->\\u0435ay", "Lpkg/Once;->\\u005cu0435"]"#,
        )))
        .unwrap();
        assert_eq!(
            parsed,
            vec![
                "Ljavax/crypto/Cipher;->doFinal".to_owned(),
                "Lpkg/\u{0412}ox;->\u{0435}ay".to_owned(),
                r"Lpkg/Once;->\u0435".to_owned(),
            ]
        );
        let max_pats = JsonValue::Array(vec![JsonValue::str("a"); MAX_CAPTURE_CALL_PATTERNS]);
        assert_eq!(
            parse_eval_capture_calls(Some(&max_pats)).unwrap().len(),
            MAX_CAPTURE_CALL_PATTERNS
        );
        let too_many_pats =
            JsonValue::Array(vec![JsonValue::str("a"); MAX_CAPTURE_CALL_PATTERNS + 1]);
        assert!(parse_eval_capture_calls(Some(&too_many_pats)).is_err());
        for bad in [
            r#""not-array""#,
            r#"[""]"#,
            r#"["   "]"#,
            r"[123]",
            r#"["\\uZZZZ"]"#,
        ] {
            assert!(
                parse_eval_capture_calls(Some(&parse_json(bad))).is_err(),
                "expected error for capture_calls `{bad}`"
            );
        }

        // http_mocks: defaults, body, body_base64, camelCase aliases, strict bounds & unknown-key rejection
        assert_eq!(parse_eval_http_mocks(None).unwrap(), Vec::new());
        assert_eq!(
            parse_eval_http_mocks(Some(&JsonValue::Null)).unwrap(),
            Vec::new()
        );
        let mocks = parse_eval_http_mocks(Some(&parse_json(
            r#"[
                {},
                {"url_prefix": "https://c2.example/api", "status": 201, "body": "{\"ok\":true}"},
                {"urlPrefix": "https://cdn.example/bin", "status": 200, "bodyBase64": "AQID"},
                {"url_prefix": "", "status": 599, "body_base64": "dead"}
            ]"#,
        )))
        .unwrap();
        assert_eq!(mocks.len(), 4);
        assert_eq!(mocks[0].url_prefix.as_ref(), "");
        assert_eq!(mocks[0].status, 200);
        assert!(mocks[0].body.is_empty());
        assert_eq!(mocks[1].url_prefix.as_ref(), "https://c2.example/api");
        assert_eq!(mocks[1].status, 201);
        assert_eq!(mocks[1].body, br#"{"ok":true}"#);
        assert_eq!(mocks[2].url_prefix.as_ref(), "https://cdn.example/bin");
        assert_eq!(mocks[2].body, vec![1, 2, 3]);
        assert_eq!(mocks[3].status, 599);

        let max_mocks = JsonValue::Array(vec![parse_json("{}"); MAX_HTTP_MOCKS]);
        assert_eq!(
            parse_eval_http_mocks(Some(&max_mocks)).unwrap().len(),
            MAX_HTTP_MOCKS
        );
        let too_many_mocks = JsonValue::Array(vec![parse_json("{}"); MAX_HTTP_MOCKS + 1]);
        assert!(parse_eval_http_mocks(Some(&too_many_mocks)).is_err());

        let exact_body = "x".repeat(MAX_HTTP_MOCK_BODY_BYTES);
        assert_eq!(
            parse_eval_http_mocks(Some(&JsonValue::Array(vec![JsonValue::object([(
                "body",
                JsonValue::str(&exact_body),
            )])])))
            .unwrap()[0]
                .body
                .len(),
            MAX_HTTP_MOCK_BODY_BYTES
        );
        let huge_body = "x".repeat(MAX_HTTP_MOCK_BODY_BYTES + 1);
        assert!(
            parse_eval_http_mocks(Some(&JsonValue::Array(vec![JsonValue::object([(
                "body",
                JsonValue::str(&huge_body),
            )])])))
            .is_err()
        );

        for bad in [
            r#""not-array""#,
            r"[123]",
            r#"[{"status": 99}]"#,
            r#"[{"status": 600}]"#,
            r#"[{"status": "200"}]"#,
            r#"[{"body": "hi", "body_base64": "aGk="}]"#,
            r#"[{"body": "hi", "bodyBase64": "aGk="}]"#,
            r#"[{"body_base64": "not-valid-b64!"}]"#,
            r#"[{"url_prefix": "a", "urlPrefix": "b"}]"#,
            r#"[{"unknown_key": 1}]"#,
        ] {
            assert!(
                parse_eval_http_mocks(Some(&parse_json(bad))).is_err(),
                "expected error for http_mocks `{bad}`"
            );
        }
    }

    #[test]
    fn serializes_captured_events_and_session_open_close_with_cumulative_1mib_cap() {
        use dexrs_plugin::EvalEventKind;

        let base_resp = EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 10,
        };

        let empty = eval_report_to_json(&EvalReport::from(base_resp.clone()));
        assert!(empty.get("captured_events").is_none());
        assert!(empty.get("captured_events_truncated").is_none());

        // Single event without body, with small body, with exact 64 KiB body, and oversized 64 KiB + 1 body.
        let small_body = b"beacon=1&token=xyz".to_vec();
        let exact_body = vec![0x42u8; MAX_INLINE_EVENT_BODY_BYTES];
        let over_body = vec![0xEEu8; MAX_INLINE_EVENT_BODY_BYTES + 1];
        let report = EvalReport {
            response: base_resp.clone(),
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events: vec![
                EvalCapturedEvent {
                    kind: EvalEventKind::DnsLookup,
                    target: "c2.example.org".into(),
                    detail: "getByName".into(),
                    body: None,
                },
                EvalCapturedEvent {
                    kind: EvalEventKind::HttpRequest,
                    target: "https://c2.example.org/checkin".into(),
                    detail: "POST".into(),
                    body: Some(small_body.clone()),
                },
                EvalCapturedEvent {
                    kind: EvalEventKind::CallCapture,
                    target: "Ljavax/crypto/Cipher;->doFinal([B)[B".into(),
                    detail: "ret=byte[65536]".into(),
                    body: Some(exact_body),
                },
                EvalCapturedEvent {
                    kind: EvalEventKind::ProcessExec,
                    target: "/system/bin/sh".into(),
                    detail: "sh -c id".into(),
                    body: Some(over_body),
                },
            ],
        };
        let json = eval_report_to_json(&report);
        assert!(json.get("captured_events_truncated").is_none());
        let evs = json.get("captured_events").unwrap().items();
        assert_eq!(evs.len(), 4);

        // 0: DnsLookup without body
        assert_eq!(
            evs[0].get("kind").and_then(JsonValue::as_string).as_deref(),
            Some("dns_lookup")
        );
        assert!(evs[0].get("body_size").is_none());
        assert!(evs[0].get("body_base64").is_none());
        assert!(evs[0].get("body_base64_truncated").is_none());

        // 1: HttpRequest with small body
        assert_eq!(
            evs[1].get("kind").and_then(JsonValue::as_string).as_deref(),
            Some("http_request")
        );
        assert_eq!(
            evs[1].get("body_size").and_then(JsonValue::as_u64),
            Some(small_body.len() as u64)
        );
        assert_eq!(
            evs[1]
                .get("body_head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some(&encode_hex(&small_body[..16])[..])
        );
        let decoded = decode_base64(
            &evs[1]
                .get("body_base64")
                .and_then(JsonValue::as_string)
                .unwrap(),
            1024,
        )
        .unwrap();
        assert_eq!(decoded, small_body);
        assert!(evs[1].get("body_base64_truncated").is_none());

        // 2: exact 64 KiB boundary inlined
        assert!(evs[2].get("body_base64").is_some());
        assert!(evs[2].get("body_base64_truncated").is_none());

        // 3: 64 KiB + 1 truncated
        assert!(evs[3].get("body_base64").is_none());
        assert_eq!(
            evs[3]
                .get("body_base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );

        // Cumulative 1 MiB cap: 17 events * 64 KiB = 1088 KiB -> first 16 inlined (1024 KiB), 17th truncated!
        let seventeen: Vec<EvalCapturedEvent> = (0..17)
            .map(|i| EvalCapturedEvent {
                kind: EvalEventKind::CallCapture,
                target: format!("Lpkg/C;->m{i}()V").into(),
                detail: "tap".into(),
                body: Some(vec![i as u8; MAX_INLINE_EVENT_BODY_BYTES]),
            })
            .collect();
        let cum_json = eval_report_to_json(&EvalReport {
            response: base_resp.clone(),
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events: seventeen,
        });
        let cum_evs = cum_json.get("captured_events").unwrap().items();
        assert_eq!(cum_evs.len(), 17);
        for item in &cum_evs[..16] {
            assert!(item.get("body_base64").is_some());
            assert!(item.get("body_base64_truncated").is_none());
        }
        assert!(cum_evs[16].get("body_base64").is_none());
        assert_eq!(
            cum_evs[16]
                .get("body_base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );

        // > MAX_INLINE_EVENTS (129) truncates list and sets `captured_events_truncated: true`
        let many: Vec<EvalCapturedEvent> = (0..=MAX_INLINE_EVENTS)
            .map(|i| EvalCapturedEvent {
                kind: EvalEventKind::SocketConnect,
                target: format!("10.0.0.1:{i}").into(),
                detail: "connect".into(),
                body: None,
            })
            .collect();
        let capped = eval_report_to_json(&EvalReport {
            response: base_resp.clone(),
            missing_env: Vec::new(),
            artifacts: Vec::new(),
            events: many,
        });
        assert_eq!(
            capped.get("captured_events").unwrap().items().len(),
            MAX_INLINE_EVENTS
        );
        assert_eq!(
            capped
                .get("captured_events_truncated")
                .and_then(JsonValue::as_bool),
            Some(true)
        );

        // Session open & close serializers
        let open_json = eval_session_open_to_json(&EvalSessionOpenResult {
            session_id: "sess-42".into(),
            setup_reports: vec![EvalReport::from(base_resp)],
        });
        assert_eq!(
            open_json
                .get("session_id")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("sess-42")
        );
        assert_eq!(open_json.get("setup_reports").unwrap().items().len(), 1);

        let close_json = eval_session_close_to_json(&EvalSessionCloseResult {
            closed: true,
            total_calls: 3,
            total_fuel: 999,
            artifacts: Vec::new(),
            events: vec![EvalCapturedEvent {
                kind: EvalEventKind::HttpRequest,
                target: "https://c2.example/ping".into(),
                detail: "GET".into(),
                body: None,
            }],
        });
        assert_eq!(
            close_json.get("closed").and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(
            close_json.get("total_calls").and_then(JsonValue::as_u64),
            Some(3)
        );
        assert_eq!(
            close_json.get("total_fuel").and_then(JsonValue::as_u64),
            Some(999)
        );
        assert!(
            close_json
                .get("captured_artifacts")
                .unwrap()
                .items()
                .is_empty()
        );
        assert_eq!(close_json.get("captured_events").unwrap().items().len(), 1);
    }
}
