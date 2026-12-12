//! Shared JSON argument parsing and response formatting for interactive method evaluation
//! (`eval_method` MCP tool and `dexrs/eval` LSP extension, `docs/VM.md` §3).
//!
//! Kept strictly decoupled from `dexrs-vm`: converts directly between [`dexrs_json::JsonValue`]
//! and `dexrs_plugin`'s neutral wire/evaluation types ([`WireValue`], [`WireArray`], [`MemberRef`],
//! [`EvalMock`], [`EvalCallerOverride`], [`EvalResponse`]).

use std::fmt::Write as _;

use dexrs_json::JsonValue;
use dexrs_plugin::{
    EvalCallerOverride, EvalMock, EvalResponse, EvalStaticChange, EvalStatus, EvalTraceEntry,
    MemberRef, WireArray, WireValue, is_reference_descriptor, is_type_descriptor,
};

use crate::index_ext::parse_hex_bytes_bounded;

/// Maximum number of arguments accepted in a single evaluation request.
pub const MAX_EVAL_ARGS: usize = 64;

/// Maximum number of member mocks accepted in a single evaluation request.
pub const MAX_EVAL_MOCKS: usize = 64;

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

/// Maximum call-trace entries rendered inline in an evaluation response.
const MAX_INLINE_TRACE_ENTRIES: usize = 512;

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
                    if hex.is_empty() {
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
            if hex.is_empty() {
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
            if hex.is_empty() {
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
            if hex.is_empty() {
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

fn normalize_ref_descriptor(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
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
    let trimmed = raw.trim();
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
    let name = v
        .get("name")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| "mock requires string `name`".to_owned())?;
    let descriptor = v
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| "mock requires string `descriptor`".to_owned())?;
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
    let class_name = first_nonempty_str(v, &["class", "className", "class_name"])
        .ok_or_else(|| "`caller` requires non-empty string `class`".to_owned())?;
    let method_name = first_nonempty_str(v, &["method", "methodName", "method_name"])
        .ok_or_else(|| "`caller` requires non-empty string `method`".to_owned())?;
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

    let trace = JsonValue::Array(
        resp.trace
            .iter()
            .take(MAX_INLINE_TRACE_ENTRIES)
            .map(trace_entry_to_json)
            .collect(),
    );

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

    if resp.trace.len() > MAX_INLINE_TRACE_ENTRIES {
        members.push(("traceTruncated".to_owned(), JsonValue::Bool(true)));
        members.push((
            "traceTotal".to_owned(),
            JsonValue::Number(resp.trace.len().to_string()),
        ));
    }
    if resp.stack_trace.len() > MAX_INLINE_STACK_FRAMES {
        members.push(("stackTraceTruncated".to_owned(), JsonValue::Bool(true)));
    }
    if resp.mutated_statics.len() > MAX_INLINE_STATIC_CHANGES {
        members.push(("mutatedStaticsTruncated".to_owned(), JsonValue::Bool(true)));
    }

    JsonValue::Object(members)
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
}
