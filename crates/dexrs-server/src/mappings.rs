//! `ProGuard` (`mapping.txt`), Tiny v2 (`.tiny`), and `JADX` JOBF (`.jobf`) symbol
//! mapping import and export.
//!
//! Converts external deobfuscation mappings to and from [`RenameEdits`] keyed by DEX
//! descriptors:
//!
//! - Classes: `La/b/c;` -> simple class name (`AuthClient`)
//! - Fields: `La/b/c;->f:Ljava/lang/String;` -> simple field name (`apiToken`)
//! - Methods: `La/b/c;->m(I)Z` -> simple method name (`verifyToken`)

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{self, Write as _};

use dexrs_json::JsonValue;
use dexrs_model::Program;

use crate::edits::{RenameEdits, validate_identifier};

/// Default maximum permitted size of a mapping file (32 MiB).
pub const DEFAULT_MAX_MAPPING_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of diagnostic warnings retained per parse or import operation.
pub const MAX_MAPPING_WARNINGS: usize = 50;

/// Supported external symbol mapping file formats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MappingFormat {
    /// Detect the format automatically from file contents.
    #[default]
    Auto,
    /// `ProGuard` / `R8` `mapping.txt` format (`original.Class -> obf.Class:`).
    Proguard,
    /// Fabric Tiny v2 (`.tiny`) tab-separated format (`tiny\t2\t...`).
    TinyV2,
    /// `JADX` JOBF (`.jobf`) format (`c`/`f`/`m`/`p` lines with ` = `).
    Jobf,
}

impl MappingFormat {
    /// Returns the canonical lowercase name of this format.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Proguard => "proguard",
            Self::TinyV2 => "tiny_v2",
            Self::Jobf => "jobf",
        }
    }

    /// Parses a format name case-insensitively (`"auto"`, `"proguard"`, `"tiny_v2"`,
    /// `"tiny2"`, `"tiny"`, `"jobf"`).
    #[must_use]
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "proguard" | "r8" | "mapping" | "txt" => Some(Self::Proguard),
            "tiny" | "tiny2" | "tinyv2" | "tiny_v2" | "tiny-v2" => Some(Self::TinyV2),
            "jobf" | "jadx" => Some(Self::Jobf),
            _ => None,
        }
    }
}

impl fmt::Display for MappingFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Errors returned while parsing, importing, or exporting symbol mappings.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MappingError {
    /// Input text exceeds the configured byte limit.
    InputTooLarge {
        /// Input byte length.
        len: usize,
        /// Configured maximum byte length.
        max: usize,
    },
    /// Format auto-detection could not identify the mapping format.
    UnrecognizedFormat,
    /// Malformed mapping header or structural syntax error.
    ParseError {
        /// 1-based line number where the error occurred.
        line: usize,
        /// Human-readable description of the error.
        message: String,
    },
    /// Invalid target identifier encountered when [`MappingImportOptions::skip_invalid`] is `false`.
    InvalidIdentifier {
        /// Descriptor being renamed.
        target: String,
        /// Rejected replacement identifier.
        name: String,
        /// Validation failure reason.
        reason: &'static str,
    },
    /// Invalid DEX descriptor encountered while exporting [`RenameEdits`].
    InvalidDescriptor {
        /// Malformed descriptor key.
        descriptor: String,
        /// Why export could not decode it.
        reason: &'static str,
    },
}

impl fmt::Display for MappingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { len, max } => {
                write!(f, "mapping input is {len} bytes (limit is {max} bytes)")
            }
            Self::UnrecognizedFormat => f.write_str(
                "could not auto-detect mapping format (expected ProGuard, Tiny v2, or JOBF)",
            ),
            Self::ParseError { line, message } => {
                write!(f, "mapping parse error at line {line}: {message}")
            }
            Self::InvalidIdentifier {
                target,
                name,
                reason,
            } => {
                write!(
                    f,
                    "invalid mapped identifier `{name}` for `{target}`: {reason}"
                )
            }
            Self::InvalidDescriptor { descriptor, reason } => {
                write!(f, "invalid DEX descriptor `{descriptor}`: {reason}")
            }
        }
    }
}

impl std::error::Error for MappingError {}

/// Options controlling how external symbol mappings are imported into [`RenameEdits`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingImportOptions {
    /// Expected format, or [`MappingFormat::Auto`] to auto-detect.
    pub format: MappingFormat,
    /// Whether imported renames overwrite existing user renames on conflict.
    pub overwrite: bool,
    /// Whether invalid target identifiers are skipped and counted instead of aborting.
    pub skip_invalid: bool,
    /// Maximum permitted mapping text size in bytes (defaults to [`DEFAULT_MAX_MAPPING_BYTES`]).
    pub max_bytes: usize,
}

impl Default for MappingImportOptions {
    fn default() -> Self {
        Self {
            format: MappingFormat::Auto,
            overwrite: false,
            skip_invalid: true,
            max_bytes: DEFAULT_MAX_MAPPING_BYTES,
        }
    }
}

/// Parsed symbol mappings normalized to DEX descriptor keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedMappings {
    /// Resolved mapping format that was parsed.
    pub format: MappingFormat,
    /// Class renames keyed by DEX class descriptor (`La/b/c;` -> `AuthClient`).
    pub classes: BTreeMap<String, String>,
    /// Field renames keyed by DEX field descriptor (`La/b/c;->f:Ljava/lang/String;` -> `apiToken`).
    pub fields: BTreeMap<String, String>,
    /// Method renames keyed by DEX method descriptor (`La/b/c;->m(I)Z` -> `verifyToken`).
    pub methods: BTreeMap<String, String>,
    /// Number of lines skipped during parsing (malformed or unsupported entries such as JOBF `p`).
    pub skipped_lines: usize,
    /// Diagnostic warnings collected during parsing (capped at [`MAX_MAPPING_WARNINGS`]).
    pub warnings: Vec<String>,
}

impl ParsedMappings {
    /// Returns `true` when no class, field, or method renames were parsed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.fields.is_empty() && self.methods.is_empty()
    }
}

/// Summary report returned after applying [`ParsedMappings`] to [`RenameEdits`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MappingImportReport {
    /// Resolved mapping format that was imported.
    pub format: MappingFormat,
    /// Number of class renames applied.
    pub classes_applied: usize,
    /// Number of field renames applied.
    pub fields_applied: usize,
    /// Number of method renames applied.
    pub methods_applied: usize,
    /// Number of entries skipped because an existing rename was preserved (`overwrite == false`).
    pub skipped_existing: usize,
    /// Number of entries skipped because the target identifier failed validation.
    pub skipped_invalid: usize,
    /// Number of entries skipped because the target descriptor was not found in `program`.
    pub not_found: usize,
    /// Number of lines skipped during parsing.
    pub skipped_lines: usize,
    /// Diagnostic warnings collected during parsing and application (capped at [`MAX_MAPPING_WARNINGS`]).
    pub warnings: Vec<String>,
}

impl MappingImportReport {
    /// Total number of class, field, and method renames applied.
    #[must_use]
    pub const fn total_applied(&self) -> usize {
        self.classes_applied
            .saturating_add(self.fields_applied)
            .saturating_add(self.methods_applied)
    }

    /// Serializes this import report to a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("format", JsonValue::str(self.format.as_str())),
            (
                "classes_applied",
                JsonValue::Number(self.classes_applied.to_string()),
            ),
            (
                "fields_applied",
                JsonValue::Number(self.fields_applied.to_string()),
            ),
            (
                "methods_applied",
                JsonValue::Number(self.methods_applied.to_string()),
            ),
            (
                "skipped_existing",
                JsonValue::Number(self.skipped_existing.to_string()),
            ),
            (
                "skipped_invalid",
                JsonValue::Number(self.skipped_invalid.to_string()),
            ),
            ("not_found", JsonValue::Number(self.not_found.to_string())),
            (
                "skipped_lines",
                JsonValue::Number(self.skipped_lines.to_string()),
            ),
            ("warnings", JsonValue::strs(&self.warnings)),
        ])
    }
}

// ---------------------------------------------------------------------------
// Format Detection
// ---------------------------------------------------------------------------

/// Detects the mapping format from the contents of `text`.
///
/// Returns [`MappingFormat::Auto`] if the text is empty or cannot be unambiguously
/// identified as `ProGuard`, Tiny v2, or `JOBF`.
#[must_use]
pub fn detect_format(text: &str) -> MappingFormat {
    let mut saw_first_non_empty = false;
    let mut inspected = 0usize;

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !saw_first_non_empty {
            saw_first_non_empty = true;
            if raw_line.starts_with("tiny\t2\t") {
                return MappingFormat::TinyV2;
            }
        }
        if trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        if is_jobf_line(trimmed) {
            return MappingFormat::Jobf;
        }
        if !raw_line.starts_with(' ')
            && !raw_line.starts_with('\t')
            && trimmed.contains(" -> ")
            && trimmed.ends_with(':')
        {
            return MappingFormat::Proguard;
        }
        inspected += 1;
        if inspected >= 128 {
            break;
        }
    }

    MappingFormat::Auto
}

fn is_jobf_line(trimmed: &str) -> bool {
    (trimmed.starts_with("c ")
        || trimmed.starts_with("f ")
        || trimmed.starts_with("m ")
        || trimmed.starts_with("p "))
        && trimmed.contains(" = ")
}

// ---------------------------------------------------------------------------
// Parsing Entry Point
// ---------------------------------------------------------------------------

/// Parses external symbol mappings in `format` (or auto-detects when `format` is
/// [`MappingFormat::Auto`]).
pub fn parse_mappings(text: &str, format: MappingFormat) -> Result<ParsedMappings, MappingError> {
    let resolved = match format {
        MappingFormat::Auto => {
            let detected = detect_format(text);
            if detected == MappingFormat::Auto {
                return Err(MappingError::UnrecognizedFormat);
            }
            detected
        }
        other => other,
    };

    match resolved {
        MappingFormat::Proguard => Ok(parse_proguard(text)),
        MappingFormat::TinyV2 => parse_tiny_v2(text),
        MappingFormat::Jobf => Ok(parse_jobf(text)),
        MappingFormat::Auto => Err(MappingError::UnrecognizedFormat),
    }
}

fn push_warning(warnings: &mut Vec<String>, msg: impl Into<String>) {
    if warnings.len() < MAX_MAPPING_WARNINGS {
        warnings.push(msg.into());
    }
}

// ---------------------------------------------------------------------------
// ProGuard / R8 Parser (Two-Pass)
// ---------------------------------------------------------------------------

fn parse_proguard(text: &str) -> ParsedMappings {
    let mut out = ParsedMappings {
        format: MappingFormat::Proguard,
        ..ParsedMappings::default()
    };

    // Pass 1: collect all `original.Class -> obfuscated.Class:` headers so member types
    // (which ProGuard writes in the original namespace) resolve accurately to obfuscated
    // DEX descriptors in pass 2.
    let mut orig_to_obf: HashMap<&str, String> = HashMap::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
            continue;
        }
        let Some((orig, obf)) = parse_proguard_class_header(raw_line) else {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!("line {}: malformed ProGuard class header", idx + 1),
            );
            continue;
        };
        let obf_desc = dotted_to_descriptor(obf);
        orig_to_obf.insert(orig, obf_desc.clone());

        let new_simple = extract_simple_class_name(orig, obf);
        let obf_simple = extract_simple_class_name(obf, obf);
        if !new_simple.is_empty() && new_simple != obf_simple {
            out.classes.insert(obf_desc, new_simple.to_owned());
        }
    }

    // Pass 2: parse member lines under each class header.
    let mut current_class_desc: Option<String> = None;
    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !raw_line.starts_with(' ') && !raw_line.starts_with('\t') {
            current_class_desc =
                parse_proguard_class_header(raw_line).map(|(_, obf)| dotted_to_descriptor(obf));
            continue;
        }

        let Some(class_desc) = current_class_desc.as_deref() else {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!(
                    "line {}: member entry appears outside a valid class header",
                    idx + 1
                ),
            );
            continue;
        };

        let Some((lhs_raw, obf_raw)) = trimmed.split_once(" -> ") else {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!("line {}: malformed ProGuard member entry", idx + 1),
            );
            continue;
        };
        let obf_name = obf_raw.trim();
        if obf_name.is_empty() {
            out.skipped_lines += 1;
            continue;
        }
        let lhs = strip_leading_line_range(lhs_raw.trim());

        if let Some(open) = lhs.find('(') {
            parse_proguard_method(
                idx + 1,
                class_desc,
                lhs,
                open,
                obf_name,
                &orig_to_obf,
                &mut out,
            );
        } else {
            parse_proguard_field(idx + 1, class_desc, lhs, obf_name, &orig_to_obf, &mut out);
        }
    }

    out
}

fn parse_proguard_class_header(line: &str) -> Option<(&str, &str)> {
    let body = line.trim_end().strip_suffix(':')?;
    let (orig, obf) = body.split_once(" -> ")?;
    let orig = orig.trim();
    let obf = obf.trim();
    if orig.is_empty() || obf.is_empty() {
        return None;
    }
    Some((orig, obf))
}

/// Strips optional ProGuard/R8 leading line range (`start:end:`) from a member signature.
fn strip_leading_line_range(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let start_digits = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == start_digits || bytes.get(i) != Some(&b':') {
        return s;
    }
    i += 1;
    let end_digits = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == end_digits || bytes.get(i) != Some(&b':') {
        return s;
    }
    i += 1;
    s.get(i..).unwrap_or(s).trim_start()
}

fn parse_proguard_field(
    line_no: usize,
    class_desc: &str,
    lhs: &str,
    obf_name: &str,
    orig_to_obf: &HashMap<&str, String>,
    out: &mut ParsedMappings,
) {
    let Some((ty_str, orig_name)) = split_type_and_name(lhs) else {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: malformed ProGuard field signature"),
        );
        return;
    };
    if orig_name == obf_name {
        return;
    }
    let Some(ty_desc) = java_type_to_descriptor(ty_str, orig_to_obf) else {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: invalid ProGuard field type `{ty_str}`"),
        );
        return;
    };
    let key = format!("{class_desc}->{obf_name}:{ty_desc}");
    out.fields.insert(key, orig_name.to_owned());
}

fn parse_proguard_method(
    line_no: usize,
    class_desc: &str,
    lhs: &str,
    open: usize,
    obf_name: &str,
    orig_to_obf: &HashMap<&str, String>,
    out: &mut ParsedMappings,
) {
    let Some(before_paren) = lhs.get(..open) else {
        out.skipped_lines += 1;
        return;
    };
    let Some(after_open) = lhs.get(open + 1..) else {
        out.skipped_lines += 1;
        return;
    };
    let Some(close_rel) = after_open.find(')') else {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: unclosed `(` in ProGuard method signature"),
        );
        return;
    };
    let Some(params_raw) = after_open.get(..close_rel) else {
        out.skipped_lines += 1;
        return;
    };
    let trailing = after_open.get(close_rel + 1..).unwrap_or("").trim();
    if !trailing.is_empty() && !is_r8_trailing_line_range(trailing) {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: unexpected trailing tokens `{trailing}` in ProGuard method"),
        );
        return;
    }

    let Some((ret_str, orig_name)) = split_type_and_name(before_paren) else {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: malformed ProGuard method header"),
        );
        return;
    };

    // Skip constructors, class initializers, R8 cross-class inlined frames, and no-op renames.
    if orig_name == "<init>"
        || orig_name == "<clinit>"
        || obf_name == "<init>"
        || obf_name == "<clinit>"
        || orig_name.contains('.')
        || orig_name == obf_name
    {
        return;
    }

    let Some(ret_desc) = java_type_to_descriptor(ret_str, orig_to_obf) else {
        out.skipped_lines += 1;
        push_warning(
            &mut out.warnings,
            format!("line {line_no}: invalid ProGuard return type `{ret_str}`"),
        );
        return;
    };

    let mut params_desc = String::new();
    let trimmed_params = params_raw.trim();
    if !trimmed_params.is_empty() {
        for raw_param in trimmed_params.split(',') {
            let param = raw_param.trim();
            let Some(desc) = java_type_to_descriptor(param, orig_to_obf) else {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!("line {line_no}: invalid ProGuard parameter type `{param}`"),
                );
                return;
            };
            params_desc.push_str(&desc);
        }
    }

    let key = format!("{class_desc}->{obf_name}({params_desc}){ret_desc}");
    out.methods.insert(key, orig_name.to_owned());
}

fn is_r8_trailing_line_range(s: &str) -> bool {
    let Some(rest) = s.strip_prefix(':') else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit() || b == b':')
}

fn split_type_and_name(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim();
    let (ty, name) = trimmed.rsplit_once(char::is_whitespace)?;
    let ty = ty.trim();
    let name = name.trim();
    if ty.is_empty() || name.is_empty() {
        return None;
    }
    Some((ty, name))
}

fn java_type_to_descriptor(java_ty: &str, orig_to_obf: &HashMap<&str, String>) -> Option<String> {
    let mut base = java_ty.trim();
    if base.is_empty() {
        return None;
    }
    let mut dims = 0usize;
    if let Some(stripped) = base.strip_suffix("...") {
        dims += 1;
        base = stripped.trim_end();
    }
    while let Some(stripped) = base.strip_suffix("[]") {
        dims += 1;
        base = stripped.trim_end();
    }
    if base.is_empty() {
        return None;
    }

    let elem = match base {
        "boolean" => Cow::Borrowed("Z"),
        "byte" => Cow::Borrowed("B"),
        "short" => Cow::Borrowed("S"),
        "char" => Cow::Borrowed("C"),
        "int" => Cow::Borrowed("I"),
        "long" => Cow::Borrowed("J"),
        "float" => Cow::Borrowed("F"),
        "double" => Cow::Borrowed("D"),
        "void" => Cow::Borrowed("V"),
        other => {
            if let Some(mapped) = orig_to_obf.get(other) {
                Cow::Borrowed(mapped.as_str())
            } else {
                Cow::Owned(dotted_to_descriptor(other))
            }
        }
    };

    let mut out = String::with_capacity(dims + elem.len());
    for _ in 0..dims {
        out.push('[');
    }
    out.push_str(&elem);
    Some(out)
}

// ---------------------------------------------------------------------------
// Tiny v2 Parser
// ---------------------------------------------------------------------------

fn parse_tiny_v2(text: &str) -> Result<ParsedMappings, MappingError> {
    let mut out = ParsedMappings {
        format: MappingFormat::TinyV2,
        ..ParsedMappings::default()
    };

    let mut lines = text.lines().enumerate();
    let header_entry = lines.find(|(_, l)| !l.trim().is_empty());
    let Some((header_idx, header_line)) = header_entry else {
        return Err(MappingError::ParseError {
            line: 1,
            message: "empty Tiny v2 file".to_owned(),
        });
    };

    let header_cols: Vec<&str> = header_line.split('\t').collect();
    if header_cols.first() != Some(&"tiny")
        || header_cols.get(1) != Some(&"2")
        || header_cols.len() < 5
    {
        return Err(MappingError::ParseError {
            line: header_idx + 1,
            message: "invalid Tiny v2 header (expected `tiny\\t2\\t<minor>\\t<ns0>\\t<ns1>...`)"
                .to_owned(),
        });
    }
    let ns_count = header_cols.len() - 3;
    // Map namespace 0 (obfuscated/source) -> last namespace (named/target).
    let named_ns_offset = ns_count - 1;

    let mut in_header_props = true;
    let mut escaped_names = false;
    let mut current_class_desc: Option<String> = None;

    for (idx, raw_line) in lines {
        if raw_line.trim().is_empty() {
            continue;
        }
        let line_no = idx + 1;
        let indent = raw_line.bytes().take_while(|&b| b == b'\t').count();
        let rest = raw_line.get(indent..).unwrap_or("");
        let cols: Vec<&str> = rest.split('\t').collect();
        let Some(&tag) = cols.first() else {
            continue;
        };

        if in_header_props && indent == 1 {
            if tag == "escaped-names" {
                escaped_names = true;
            }
            continue;
        }
        in_header_props = false;

        match (indent, tag) {
            (0, "c") => {
                let Some(&obf_raw) = cols.get(1) else {
                    out.skipped_lines += 1;
                    push_warning(
                        &mut out.warnings,
                        format!("line {line_no}: missing class name in Tiny v2 `c` entry"),
                    );
                    current_class_desc = None;
                    continue;
                };
                let obf = decode_tiny_field(obf_raw, escaped_names);
                if obf.is_empty() {
                    out.skipped_lines += 1;
                    current_class_desc = None;
                    continue;
                }
                let obf_desc = internal_to_descriptor(&obf);
                current_class_desc = Some(obf_desc.clone());

                if let Some(&named_raw) = cols.get(1 + named_ns_offset) {
                    let named = decode_tiny_field(named_raw, escaped_names);
                    if !named.is_empty() {
                        let new_simple = extract_simple_class_name(&named, &obf);
                        let obf_simple = extract_simple_class_name(&obf, &obf);
                        if !new_simple.is_empty() && new_simple != obf_simple {
                            out.classes.insert(obf_desc, new_simple.to_owned());
                        }
                    }
                }
            }
            (1, "f") => {
                let Some(class_desc) = current_class_desc.as_deref() else {
                    out.skipped_lines += 1;
                    push_warning(
                        &mut out.warnings,
                        format!("line {line_no}: Tiny v2 field outside class"),
                    );
                    continue;
                };
                let (Some(&desc_raw), Some(&obf_raw)) = (cols.get(1), cols.get(2)) else {
                    out.skipped_lines += 1;
                    push_warning(
                        &mut out.warnings,
                        format!("line {line_no}: malformed Tiny v2 field entry"),
                    );
                    continue;
                };
                let Some(&named_raw) = cols.get(2 + named_ns_offset) else {
                    continue;
                };
                let field_desc = decode_tiny_field(desc_raw, escaped_names);
                let obf_name = decode_tiny_field(obf_raw, escaped_names);
                let named = decode_tiny_field(named_raw, escaped_names);
                if !field_desc.is_empty()
                    && !obf_name.is_empty()
                    && !named.is_empty()
                    && named != obf_name
                {
                    let key = format!("{class_desc}->{obf_name}:{field_desc}");
                    out.fields.insert(key, named.into_owned());
                }
            }
            (1, "m") => {
                let Some(class_desc) = current_class_desc.as_deref() else {
                    out.skipped_lines += 1;
                    push_warning(
                        &mut out.warnings,
                        format!("line {line_no}: Tiny v2 method outside class"),
                    );
                    continue;
                };
                let (Some(&proto_raw), Some(&obf_raw)) = (cols.get(1), cols.get(2)) else {
                    out.skipped_lines += 1;
                    push_warning(
                        &mut out.warnings,
                        format!("line {line_no}: malformed Tiny v2 method entry"),
                    );
                    continue;
                };
                let Some(&named_raw) = cols.get(2 + named_ns_offset) else {
                    continue;
                };
                let proto = decode_tiny_field(proto_raw, escaped_names);
                let obf_name = decode_tiny_field(obf_raw, escaped_names);
                let named = decode_tiny_field(named_raw, escaped_names);
                if obf_name == "<init>"
                    || obf_name == "<clinit>"
                    || named == "<init>"
                    || named == "<clinit>"
                {
                    continue;
                }
                if !proto.is_empty()
                    && !obf_name.is_empty()
                    && !named.is_empty()
                    && named != obf_name
                {
                    let key = format!("{class_desc}->{obf_name}{proto}");
                    out.methods.insert(key, named.into_owned());
                }
            }
            // Comments, parameters, and local variable sub-entries are ignored cleanly.
            (1, "c") | (2.., "c" | "p" | "v") => {}
            _ => {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!(
                        "line {line_no}: unrecognized Tiny v2 record `{tag}` at indent {indent}"
                    ),
                );
            }
        }
    }

    Ok(out)
}

fn decode_tiny_field(s: &str, escaped: bool) -> Cow<'_, str> {
    if !escaped || !s.contains('\\') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') | None => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}

// ---------------------------------------------------------------------------
// JADX JOBF Parser
// ---------------------------------------------------------------------------

fn parse_jobf(text: &str) -> ParsedMappings {
    let mut out = ParsedMappings {
        format: MappingFormat::Jobf,
        ..ParsedMappings::default()
    };

    for (idx, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let line_no = idx + 1;
        let Some((lhs_raw, rhs_raw)) = trimmed.split_once(" = ") else {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!("line {line_no}: malformed JOBF entry (missing ` = `)"),
            );
            continue;
        };
        let lhs = lhs_raw.trim();
        let rhs = rhs_raw.trim();
        if rhs.is_empty() {
            out.skipped_lines += 1;
            continue;
        }

        if let Some(cls_dotted) = lhs.strip_prefix("c ") {
            let cls_dotted = cls_dotted.trim();
            if cls_dotted.is_empty() {
                out.skipped_lines += 1;
                continue;
            }
            let obf_desc = dotted_to_descriptor(cls_dotted);
            let new_simple = extract_simple_class_name(rhs, cls_dotted);
            let obf_simple = extract_simple_class_name(cls_dotted, cls_dotted);
            if !new_simple.is_empty() && new_simple != obf_simple {
                out.classes.insert(obf_desc, new_simple.to_owned());
            }
        } else if let Some(field_spec) = lhs.strip_prefix("f ") {
            let field_spec = field_spec.trim();
            let Some((owner_and_name, ty_desc)) = field_spec.split_once(':') else {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!("line {line_no}: malformed JOBF field descriptor `{field_spec}`"),
                );
                continue;
            };
            let Some((cls_dotted, obf_field)) = owner_and_name.rsplit_once('.') else {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!("line {line_no}: missing class prefix in JOBF field `{field_spec}`"),
                );
                continue;
            };
            if cls_dotted.is_empty() || obf_field.is_empty() || ty_desc.is_empty() {
                out.skipped_lines += 1;
                continue;
            }
            if rhs != obf_field {
                let key = format!(
                    "{}->{obf_field}:{ty_desc}",
                    dotted_to_descriptor(cls_dotted)
                );
                out.fields.insert(key, rhs.to_owned());
            }
        } else if let Some(method_spec) = lhs.strip_prefix("m ") {
            let method_spec = method_spec.trim();
            let Some(open) = method_spec.find('(') else {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!("line {line_no}: missing `(` in JOBF method `{method_spec}`"),
                );
                continue;
            };
            let (Some(owner_and_name), Some(proto)) =
                (method_spec.get(..open), method_spec.get(open..))
            else {
                out.skipped_lines += 1;
                continue;
            };
            let Some((cls_dotted, obf_method)) = owner_and_name.rsplit_once('.') else {
                out.skipped_lines += 1;
                push_warning(
                    &mut out.warnings,
                    format!("line {line_no}: missing class prefix in JOBF method `{method_spec}`"),
                );
                continue;
            };
            if cls_dotted.is_empty() || obf_method.is_empty() {
                out.skipped_lines += 1;
                continue;
            }
            if obf_method == "<init>"
                || obf_method == "<clinit>"
                || rhs == "<init>"
                || rhs == "<clinit>"
            {
                continue;
            }
            if rhs != obf_method {
                let key = format!("{}->{obf_method}{proto}", dotted_to_descriptor(cls_dotted));
                out.methods.insert(key, rhs.to_owned());
            }
        } else if lhs.starts_with("p ") {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!("line {line_no}: JOBF package rename `{lhs}` ignored"),
            );
        } else {
            out.skipped_lines += 1;
            push_warning(
                &mut out.warnings,
                format!("line {line_no}: unrecognized JOBF entry `{lhs}`"),
            );
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Application to RenameEdits
// ---------------------------------------------------------------------------

/// Applies `parsed` symbol mappings to `edits`, optionally verifying each descriptor exists
/// in `program` and validating every target identifier with [`validate_identifier`].
#[must_use]
pub fn apply_mappings_to_edits(
    parsed: &ParsedMappings,
    edits: &mut RenameEdits,
    program: Option<&Program<'_>>,
    opts: &MappingImportOptions,
) -> MappingImportReport {
    let mut report = MappingImportReport {
        format: parsed.format,
        skipped_lines: parsed.skipped_lines,
        warnings: parsed
            .warnings
            .iter()
            .take(MAX_MAPPING_WARNINGS)
            .cloned()
            .collect(),
        ..MappingImportReport::default()
    };

    for (desc, new_name) in &parsed.classes {
        if let Err(err) = validate_identifier(new_name) {
            report.skipped_invalid += 1;
            push_warning(
                &mut report.warnings,
                format!("skipped invalid class rename `{desc}` -> `{new_name}`: {err}"),
            );
            continue;
        }
        if let Some(prog) = program {
            let exists = prog
                .symbols()
                .lookup_type(desc)
                .and_then(|ty| prog.class_id(ty))
                .is_some();
            if !exists {
                report.not_found += 1;
                continue;
            }
        }
        if !opts.overwrite && edits.classes.contains_key(desc) {
            report.skipped_existing += 1;
            continue;
        }
        edits.classes.insert(desc.clone(), new_name.clone());
        report.classes_applied += 1;
    }

    for (desc, new_name) in &parsed.fields {
        if let Err(err) = validate_identifier(new_name) {
            report.skipped_invalid += 1;
            push_warning(
                &mut report.warnings,
                format!("skipped invalid field rename `{desc}` -> `{new_name}`: {err}"),
            );
            continue;
        }
        if let Some(prog) = program {
            let exists = prog
                .symbols()
                .lookup_field_desc(desc)
                .is_some_and(|fid| prog.field_def(fid).is_some());
            if !exists {
                report.not_found += 1;
                continue;
            }
        }
        if !opts.overwrite && edits.fields.contains_key(desc) {
            report.skipped_existing += 1;
            continue;
        }
        edits.fields.insert(desc.clone(), new_name.clone());
        report.fields_applied += 1;
    }

    for (desc, new_name) in &parsed.methods {
        if let Err(err) = validate_identifier(new_name) {
            report.skipped_invalid += 1;
            push_warning(
                &mut report.warnings,
                format!("skipped invalid method rename `{desc}` -> `{new_name}`: {err}"),
            );
            continue;
        }
        if let Some(prog) = program {
            let exists = prog
                .symbols()
                .lookup_method_desc(desc)
                .is_some_and(|mid| prog.method_def(mid).is_some());
            if !exists {
                report.not_found += 1;
                continue;
            }
        }
        if !opts.overwrite && edits.methods.contains_key(desc) {
            report.skipped_existing += 1;
            continue;
        }
        edits.methods.insert(desc.clone(), new_name.clone());
        report.methods_applied += 1;
    }

    report
}

/// End-to-end helper enforcing [`MappingImportOptions::max_bytes`], parsing `text`,
/// optionally rejecting invalid identifiers when `opts.skip_invalid == false`, and applying
/// the result into `edits`.
pub fn import_mappings(
    text: &str,
    edits: &mut RenameEdits,
    program: Option<&Program<'_>>,
    opts: &MappingImportOptions,
) -> Result<MappingImportReport, MappingError> {
    if text.len() > opts.max_bytes {
        return Err(MappingError::InputTooLarge {
            len: text.len(),
            max: opts.max_bytes,
        });
    }
    let parsed = parse_mappings(text, opts.format)?;
    if !opts.skip_invalid {
        for (target, name) in parsed
            .classes
            .iter()
            .chain(parsed.fields.iter())
            .chain(parsed.methods.iter())
        {
            if let Err(crate::edits::EditsError::InvalidIdentifier { reason, .. }) =
                validate_identifier(name)
            {
                return Err(MappingError::InvalidIdentifier {
                    target: target.clone(),
                    name: name.clone(),
                    reason,
                });
            }
        }
    }
    Ok(apply_mappings_to_edits(&parsed, edits, program, opts))
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// Exports `edits` to `format` (`ProGuard`, Tiny v2, or `JOBF`), defaulting
/// [`MappingFormat::Auto`] to [`MappingFormat::Proguard`].
pub fn export_mappings(edits: &RenameEdits, format: MappingFormat) -> Result<String, MappingError> {
    match format {
        MappingFormat::Auto | MappingFormat::Proguard => export_proguard(edits),
        MappingFormat::TinyV2 => export_tiny_v2(edits),
        MappingFormat::Jobf => export_jobf(edits),
    }
}

struct GroupedEdits<'a> {
    classes: BTreeSet<&'a str>,
    fields_by_class: BTreeMap<&'a str, Vec<(&'a str, &'a str, &'a str)>>,
    methods_by_class: BTreeMap<&'a str, Vec<(&'a str, &'a str, &'a str)>>,
}

fn validate_export_name(target: &str, name: &str) -> Result<(), MappingError> {
    if name.is_empty() || name.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(MappingError::InvalidIdentifier {
            target: target.to_owned(),
            name: name.to_owned(),
            reason: "export identifier cannot be empty or contain control/whitespace characters",
        });
    }
    Ok(())
}

fn group_edits(edits: &RenameEdits) -> Result<GroupedEdits<'_>, MappingError> {
    let mut classes = BTreeSet::new();
    let mut fields_by_class: BTreeMap<&str, Vec<(&str, &str, &str)>> = BTreeMap::new();
    let mut methods_by_class: BTreeMap<&str, Vec<(&str, &str, &str)>> = BTreeMap::new();

    for (desc, new_name) in &edits.classes {
        validate_export_name(desc, new_name)?;
        let _ = descriptor_to_internal(desc)?;
        classes.insert(desc.as_str());
    }
    for (desc, new_name) in &edits.fields {
        validate_export_name(desc, new_name)?;
        let (cls, obf_field, ty_desc) = split_field_descriptor(desc)?;
        let _ = descriptor_to_internal(cls)?;
        classes.insert(cls);
        fields_by_class
            .entry(cls)
            .or_default()
            .push((obf_field, ty_desc, new_name.as_str()));
    }
    for (desc, new_name) in &edits.methods {
        validate_export_name(desc, new_name)?;
        let (cls, obf_method, proto) = split_method_descriptor(desc)?;
        let _ = descriptor_to_internal(cls)?;
        classes.insert(cls);
        methods_by_class
            .entry(cls)
            .or_default()
            .push((obf_method, proto, new_name.as_str()));
    }

    Ok(GroupedEdits {
        classes,
        fields_by_class,
        methods_by_class,
    })
}

fn export_proguard(edits: &RenameEdits) -> Result<String, MappingError> {
    let grouped = group_edits(edits)?;
    let mut obf_to_orig_dotted: HashMap<&str, String> = HashMap::new();

    for &cls_desc in &grouped.classes {
        let obf_internal = descriptor_to_internal(cls_desc)?;
        let renamed_internal = match edits.classes.get(cls_desc) {
            Some(new_simple) => apply_simple_class_rename(obf_internal, new_simple),
            None => obf_internal.to_owned(),
        };
        obf_to_orig_dotted.insert(cls_desc, renamed_internal.replace('/', "."));
    }

    let mut out = String::new();
    for &cls_desc in &grouped.classes {
        let obf_dotted = descriptor_to_internal(cls_desc)?.replace('/', ".");
        let orig_dotted = obf_to_orig_dotted
            .get(cls_desc)
            .map_or(obf_dotted.as_str(), String::as_str);
        let _ = writeln!(out, "{orig_dotted} -> {obf_dotted}:");

        if let Some(fields) = grouped.fields_by_class.get(cls_desc) {
            for &(obf_field, ty_desc, new_name) in fields {
                let java_ty = descriptor_to_java_type(ty_desc, &obf_to_orig_dotted)?;
                let _ = writeln!(out, "    {java_ty} {new_name} -> {obf_field}");
            }
        }
        if let Some(methods) = grouped.methods_by_class.get(cls_desc) {
            for &(obf_method, proto, new_name) in methods {
                let (params, ret) = parse_proto_descriptors(proto)?;
                let ret_java = descriptor_to_java_type(ret, &obf_to_orig_dotted)?;
                let mut param_list = String::new();
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        param_list.push(',');
                    }
                    param_list.push_str(&descriptor_to_java_type(p, &obf_to_orig_dotted)?);
                }
                let _ = writeln!(
                    out,
                    "    {ret_java} {new_name}({param_list}) -> {obf_method}"
                );
            }
        }
    }

    Ok(out)
}

fn export_tiny_v2(edits: &RenameEdits) -> Result<String, MappingError> {
    let grouped = group_edits(edits)?;
    let mut out = String::from("tiny\t2\t0\tobfuscated\tnamed\n");

    for &cls_desc in &grouped.classes {
        let obf_internal = descriptor_to_internal(cls_desc)?;
        let named_internal = match edits.classes.get(cls_desc) {
            Some(new_simple) => apply_simple_class_rename(obf_internal, new_simple),
            None => obf_internal.to_owned(),
        };
        let _ = writeln!(out, "c\t{obf_internal}\t{named_internal}");

        if let Some(fields) = grouped.fields_by_class.get(cls_desc) {
            for &(obf_field, ty_desc, new_name) in fields {
                let _ = writeln!(out, "\tf\t{ty_desc}\t{obf_field}\t{new_name}");
            }
        }
        if let Some(methods) = grouped.methods_by_class.get(cls_desc) {
            for &(obf_method, proto, new_name) in methods {
                let _ = writeln!(out, "\tm\t{proto}\t{obf_method}\t{new_name}");
            }
        }
    }

    Ok(out)
}

fn export_jobf(edits: &RenameEdits) -> Result<String, MappingError> {
    let mut out = String::new();

    for (cls_desc, new_name) in &edits.classes {
        let obf_dotted = descriptor_to_internal(cls_desc)?.replace('/', ".");
        let _ = writeln!(out, "c {obf_dotted} = {new_name}");
    }
    for (field_desc, new_name) in &edits.fields {
        let (cls_desc, obf_field, ty_desc) = split_field_descriptor(field_desc)?;
        let obf_dotted = descriptor_to_internal(cls_desc)?.replace('/', ".");
        let _ = writeln!(out, "f {obf_dotted}.{obf_field}:{ty_desc} = {new_name}");
    }
    for (method_desc, new_name) in &edits.methods {
        let (cls_desc, obf_method, proto) = split_method_descriptor(method_desc)?;
        let obf_dotted = descriptor_to_internal(cls_desc)?.replace('/', ".");
        let _ = writeln!(out, "m {obf_dotted}.{obf_method}{proto} = {new_name}");
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Descriptor & Class Name Helpers
// ---------------------------------------------------------------------------

fn dotted_to_descriptor(dotted: &str) -> String {
    let mut out = String::with_capacity(dotted.len() + 2);
    out.push('L');
    for ch in dotted.chars() {
        out.push(if ch == '.' { '/' } else { ch });
    }
    out.push(';');
    out
}

fn internal_to_descriptor(internal: &str) -> String {
    let mut out = String::with_capacity(internal.len() + 2);
    out.push('L');
    out.push_str(internal);
    out.push(';');
    out
}

fn descriptor_to_internal(desc: &str) -> Result<&str, MappingError> {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "expected class descriptor `L...;`",
        })?;
    Ok(inner)
}

fn split_field_descriptor(desc: &str) -> Result<(&str, &str, &str), MappingError> {
    let (cls, rest) = desc
        .split_once("->")
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "missing `->` in field descriptor",
        })?;
    let (name, ty) = rest
        .split_once(':')
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "missing `:` in field descriptor",
        })?;
    if name.is_empty() || ty.is_empty() {
        return Err(MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "empty field name or type descriptor",
        });
    }
    Ok((cls, name, ty))
}

fn split_method_descriptor(desc: &str) -> Result<(&str, &str, &str), MappingError> {
    let (cls, rest) = desc
        .split_once("->")
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "missing `->` in method descriptor",
        })?;
    let open = rest
        .find('(')
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "missing `(` in method descriptor",
        })?;
    let (Some(name), Some(proto)) = (rest.get(..open), rest.get(open..)) else {
        return Err(MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "invalid method prototype offset",
        });
    };
    if name.is_empty() {
        return Err(MappingError::InvalidDescriptor {
            descriptor: desc.to_owned(),
            reason: "empty method name",
        });
    }
    Ok((cls, name, proto))
}

/// Extracts the simple class name from `orig` (dotted or slash-separated).
///
/// For inner classes where both `orig` and `obf` contain `$`, extracts the inner simple name
/// after the last `$` (provided it does not start with an ASCII digit such as an anonymous
/// class `$1`).
fn extract_simple_class_name<'a>(orig: &'a str, obf: &str) -> &'a str {
    let orig_leaf = orig.rsplit_once(['.', '/']).map_or(orig, |(_, leaf)| leaf);
    let obf_leaf = obf.rsplit_once(['.', '/']).map_or(obf, |(_, leaf)| leaf);
    if obf_leaf.contains('$') {
        if let Some((_, inner)) = orig_leaf.rsplit_once('$') {
            if !inner.is_empty() && inner.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
                return inner;
            }
        }
    }
    orig_leaf
}

/// Replaces the simple class name component of an internal JVM name (`a/b` or `a/b$c`) with
/// `new_simple`.
fn apply_simple_class_rename(obf_internal: &str, new_simple: &str) -> String {
    let (pkg_prefix, obf_leaf) = match obf_internal.rsplit_once('/') {
        Some((pkg, leaf)) => (Some(pkg), leaf),
        None => (None, obf_internal),
    };
    let renamed_leaf = if new_simple.contains('$') {
        new_simple.to_owned()
    } else if let Some((outer, _)) = obf_leaf.rsplit_once('$') {
        format!("{outer}${new_simple}")
    } else {
        new_simple.to_owned()
    };
    match pkg_prefix {
        Some(pkg) => format!("{pkg}/{renamed_leaf}"),
        None => renamed_leaf,
    }
}

fn parse_proto_descriptors(proto: &str) -> Result<(Vec<&str>, &str), MappingError> {
    let rest = proto
        .strip_prefix('(')
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: proto.to_owned(),
            reason: "prototype must start with `(`",
        })?;
    let close = rest
        .find(')')
        .ok_or_else(|| MappingError::InvalidDescriptor {
            descriptor: proto.to_owned(),
            reason: "prototype missing `)`",
        })?;
    let (Some(params_str), Some(ret_str)) = (rest.get(..close), rest.get(close + 1..)) else {
        return Err(MappingError::InvalidDescriptor {
            descriptor: proto.to_owned(),
            reason: "malformed prototype boundaries",
        });
    };

    let mut params = Vec::new();
    let bytes = params_str.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let start = i;
        while bytes.get(i) == Some(&b'[') {
            i += 1;
        }
        match bytes.get(i) {
            Some(b'Z' | b'B' | b'S' | b'C' | b'I' | b'J' | b'F' | b'D') => {
                i += 1;
            }
            Some(b'L') => {
                let tail = params_str.get(i..).unwrap_or("");
                let semi = tail
                    .find(';')
                    .ok_or_else(|| MappingError::InvalidDescriptor {
                        descriptor: proto.to_owned(),
                        reason: "unterminated `L...;` parameter descriptor",
                    })?;
                i += semi + 1;
            }
            _ => {
                return Err(MappingError::InvalidDescriptor {
                    descriptor: proto.to_owned(),
                    reason: "invalid parameter descriptor token",
                });
            }
        }
        if let Some(seg) = params_str.get(start..i) {
            params.push(seg);
        }
    }

    if ret_str.is_empty() {
        return Err(MappingError::InvalidDescriptor {
            descriptor: proto.to_owned(),
            reason: "missing return type descriptor",
        });
    }
    Ok((params, ret_str))
}

fn descriptor_to_java_type(
    desc: &str,
    obf_to_orig: &HashMap<&str, String>,
) -> Result<String, MappingError> {
    let dims = desc.bytes().take_while(|&b| b == b'[').count();
    let base = desc.get(dims..).unwrap_or("");
    let base_java: Cow<'_, str> = match base {
        "Z" => Cow::Borrowed("boolean"),
        "B" => Cow::Borrowed("byte"),
        "S" => Cow::Borrowed("short"),
        "C" => Cow::Borrowed("char"),
        "I" => Cow::Borrowed("int"),
        "J" => Cow::Borrowed("long"),
        "F" => Cow::Borrowed("float"),
        "D" => Cow::Borrowed("double"),
        "V" => Cow::Borrowed("void"),
        _ => {
            if let Some(mapped) = obf_to_orig.get(base) {
                Cow::Borrowed(mapped.as_str())
            } else {
                let internal = descriptor_to_internal(base)?;
                Cow::Owned(internal.replace('/', "."))
            }
        }
    };
    let mut out = String::with_capacity(base_java.len() + dims * 2);
    out.push_str(&base_java);
    for _ in 0..dims {
        out.push_str("[]");
    }
    Ok(out)
}
