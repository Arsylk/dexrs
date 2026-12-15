//! LSP 3.17 wire types, capability parsing, JSON builders, and error mapping
//! (`docs/DAEMON.md` §4).

use std::path::PathBuf;

use dexrs_decompile::{OutputTarget, VerifyMode};
use dexrs_format::AccessFlags;
use dexrs_json::JsonValue;
use dexrs_plugin::{FoldRoot, WireArray, WireValue};

use crate::index::{SymbolKind, XrefEntry};
use crate::line_index::{Position, Range};
use crate::project::{ProjectError, ProjectInputKind, ProjectSpec, ProjectStatus, ProjectSummary};
use crate::rpc::{
    CONTENT_MODIFIED, INTERNAL_ERROR, INVALID_PARAMS, REQUEST_CANCELLED, RpcErrorObject,
};

/// LSP `SymbolKind` numeric values (LSP 3.17 §3.16.17).
pub(crate) mod symbol_kind {
    pub(crate) const CLASS: i64 = 5;
    pub(crate) const METHOD: i64 = 6;
    pub(crate) const FIELD: i64 = 8;
    pub(crate) const CONSTRUCTOR: i64 = 9;
    pub(crate) const ENUM: i64 = 10;
    pub(crate) const INTERFACE: i64 = 11;
    pub(crate) const CONSTANT: i64 = 14;
}

/// LSP `DiagnosticSeverity` numeric values (LSP 3.17 §3.16.3).
pub(crate) mod diagnostic_severity {
    pub(crate) const WARNING: i64 = 2;
    pub(crate) const INFORMATION: i64 = 3;
    pub(crate) const HINT: i64 = 4;
}

/// LSP `DocumentHighlightKind` numeric values (LSP 3.17 §3.16.16).
pub(crate) mod highlight_kind {
    pub(crate) const READ: i64 = 2;
    pub(crate) const WRITE: i64 = 3;
}

/// LSP `InlayHintKind` numeric values (LSP 3.17 §3.16.29).
pub(crate) mod inlay_hint_kind {
    pub(crate) const TYPE: i64 = 1;
}

/// LSP `MessageType` numeric values (LSP 3.17 §3.16.1).
pub(crate) mod message_type {
    pub(crate) const INFO: i64 = 3;
}

/// Semantic token type legend advertised in `ServerCapabilities`.
pub(crate) const SEMANTIC_TOKEN_TYPES: [&str; 8] = [
    "class",
    "interface",
    "enum",
    "type",
    "method",
    "property",
    "variable",
    "parameter",
];

/// Semantic token modifier legend advertised in `ServerCapabilities`.
pub(crate) const SEMANTIC_TOKEN_MODIFIERS: [&str; 5] = [
    "declaration",
    "definition",
    "readonly",
    "static",
    "deprecated",
];

/// Indices into [`SEMANTIC_TOKEN_TYPES`].
pub(crate) mod token_type {
    pub(crate) const CLASS: u32 = 0;
    pub(crate) const INTERFACE: u32 = 1;
    pub(crate) const ENUM: u32 = 2;
    pub(crate) const TYPE: u32 = 3;
    pub(crate) const METHOD: u32 = 4;
    pub(crate) const PROPERTY: u32 = 5;
    pub(crate) const VARIABLE: u32 = 6;
    pub(crate) const PARAMETER: u32 = 7;
}

/// Bitmask flags into [`SEMANTIC_TOKEN_MODIFIERS`].
pub(crate) mod token_mod {
    pub(crate) const DECLARATION: u32 = 1 << 0;
    pub(crate) const DEFINITION: u32 = 1 << 1;
    pub(crate) const READONLY: u32 = 1 << 2;
    pub(crate) const STATIC: u32 = 1 << 3;
}

/// Commands advertised via `executeCommandProvider`.
pub(crate) const EXECUTE_COMMANDS: [&str; 6] = [
    "dexrs.setComment",
    "dexrs.viewSmali",
    "dexrs.copyDescriptor",
    "dexrs.references",
    "dexrs.implementations",
    "dexrs.referencesSupers",
];

/// Parsed LSP 3.17 client capabilities relevant to `dexrs` server responses and requests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClientCapabilities {
    pub(crate) definition_link_support: bool,
    pub(crate) declaration_link_support: bool,
    pub(crate) type_definition_link_support: bool,
    pub(crate) implementation_link_support: bool,
    pub(crate) document_changes: bool,
    pub(crate) resource_operations: Vec<String>,
    pub(crate) work_done_progress: bool,
    pub(crate) workspace_symbol_resolve_support: bool,
    pub(crate) code_lens_refresh: bool,
    pub(crate) inlay_hint_refresh: bool,
    pub(crate) semantic_tokens_refresh: bool,
    pub(crate) diagnostic_refresh: bool,
}

impl ClientCapabilities {
    /// Extracts relevant client capabilities from `initialize` `params.capabilities`.
    pub(crate) fn from_json(caps: Option<&JsonValue>) -> Self {
        let Some(caps) = caps else {
            return Self::default();
        };
        let td = caps.get("textDocument");
        let ws = caps.get("workspace");
        let win = caps.get("window");

        let link_flag = |key: &str| {
            td.and_then(|t| t.get(key))
                .and_then(|v| v.get("linkSupport"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false)
        };

        let ws_edit = ws.and_then(|w| w.get("workspaceEdit"));
        let document_changes = ws_edit
            .and_then(|e| e.get("documentChanges"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let resource_operations = ws_edit
            .and_then(|e| e.get("resourceOperations"))
            .map(|v| {
                v.items()
                    .iter()
                    .filter_map(JsonValue::as_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let work_done_progress = win
            .and_then(|w| w.get("workDoneProgress"))
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);

        let workspace_symbol_resolve_support = ws
            .and_then(|w| w.get("symbol"))
            .and_then(|s| s.get("resolveSupport"))
            .and_then(|r| r.get("properties"))
            .is_some_and(|p| !p.items().is_empty());

        let refresh_flag = |key: &str| {
            ws.and_then(|w| w.get(key))
                .and_then(|v| v.get("refreshSupport"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false)
        };

        Self {
            definition_link_support: link_flag("definition"),
            declaration_link_support: link_flag("declaration"),
            type_definition_link_support: link_flag("typeDefinition"),
            implementation_link_support: link_flag("implementation"),
            document_changes,
            resource_operations,
            work_done_progress,
            workspace_symbol_resolve_support,
            code_lens_refresh: refresh_flag("codeLens"),
            inlay_hint_refresh: refresh_flag("inlayHint"),
            semantic_tokens_refresh: refresh_flag("semanticTokens"),
            diagnostic_refresh: refresh_flag("diagnostics"),
        }
    }
}

/// Runtime toggleable LSP settings from `initializationOptions` / `workspace/didChangeConfiguration`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LspSettings {
    pub(crate) dexrs_reload: bool,
    pub(crate) inlay_hints: bool,
    pub(crate) code_lens: bool,
    pub(crate) diagnostics: bool,
    pub(crate) export_all: bool,
}

impl Default for LspSettings {
    fn default() -> Self {
        Self {
            dexrs_reload: false,
            inlay_hints: true,
            code_lens: true,
            diagnostics: true,
            export_all: false,
        }
    }
}

impl LspSettings {
    /// Applies settings from either a top-level JSON object or a nested `{"dexrs": {...}}` block.
    pub(crate) fn apply_json(&mut self, value: &JsonValue) {
        let obj = value.get("dexrs").unwrap_or(value);
        if let Some(v) = bool_field(obj, &["dexrsReload", "dexrs_reload"]) {
            self.dexrs_reload = v;
        }
        if let Some(v) = bool_field(obj, &["inlayHints", "inlay_hints"]) {
            self.inlay_hints = v;
        }
        if let Some(v) = bool_field(obj, &["codeLens", "code_lens"]) {
            self.code_lens = v;
        }
        if let Some(v) = bool_field(obj, &["diagnostics"]) {
            self.diagnostics = v;
        }
        if let Some(v) = bool_field(obj, &["exportAll", "export_all"]) {
            self.export_all = v;
        }
    }
}

/// Parses an optional [`ProjectSpec`] from LSP `initializationOptions` or `dexrs/openProject` params.
pub(crate) fn parse_project_spec_from_json(value: &JsonValue) -> Option<ProjectSpec> {
    let obj = value.get("dexrs").unwrap_or(value);
    let export_path = string_field(obj, &["export", "exportDir", "export_dir"]);
    let input_path = string_field(obj, &["input", "inputPath", "input_path"]);
    let explicit_path = string_field(obj, &["path"]);

    let (primary, paired) = match (explicit_path, export_path, input_path) {
        (Some(p), _, inp) => (PathBuf::from(p), inp.map(PathBuf::from)),
        (None, Some(exp), inp) => (PathBuf::from(exp), inp.map(PathBuf::from)),
        (None, None, Some(inp)) => (PathBuf::from(inp), None),
        (None, None, None) => return None,
    };

    let mut spec = ProjectSpec::new(primary);
    spec.input_path = paired;

    if let Some(target_str) = string_field(obj, &["target"]) {
        if target_str.eq_ignore_ascii_case("kotlin") {
            spec.target = OutputTarget::Kotlin;
        } else if target_str.eq_ignore_ascii_case("java") {
            spec.target = OutputTarget::Java;
        }
    }
    if let Some(verify_str) = string_field(obj, &["verify"]) {
        spec.verify = VerifyMode::parse(&verify_str.to_ascii_lowercase());
    }
    if let Some(v) = bool_field(obj, &["noTidy", "no_tidy"]) {
        spec.no_tidy = v;
    }
    if let Some(v) = bool_field(obj, &["renameShort", "rename_short"]) {
        spec.rename_short = v;
    }
    if let Some(v) = bool_field(obj, &["composePlain", "compose_plain"]) {
        spec.compose_plain = v;
    }
    if let Some(plugins_val) = obj.get("plugins") {
        spec.plugins = plugins_val
            .items()
            .iter()
            .filter_map(JsonValue::as_string)
            .collect();
    }
    if let Some(po_val) = obj
        .get("pluginOptions")
        .or_else(|| obj.get("plugin_options"))
    {
        spec.plugin_options = parse_plugin_options(po_val);
    }
    if let Some(libs_val) = obj
        .get("kotlinLibraries")
        .or_else(|| obj.get("kotlin_libraries"))
    {
        spec.kotlin_libraries = libs_val
            .items()
            .iter()
            .filter_map(JsonValue::as_string)
            .map(PathBuf::from)
            .collect();
    }
    if let Some(pf) = string_field(obj, &["projectFile", "project_file"]) {
        spec.project_file = Some(PathBuf::from(pf));
    }
    Some(spec)
}

fn parse_plugin_options(val: &JsonValue) -> Vec<(String, String)> {
    let mut out = Vec::new();
    match val {
        JsonValue::Object(members) => {
            for (k, v) in members {
                let s = v.as_string().unwrap_or_else(|| v.to_json());
                out.push((k.clone(), s));
            }
        }
        JsonValue::Array(_) | JsonValue::Scalars(_) => {
            for item in val.items() {
                if let Some(s) = item.as_string() {
                    if let Some((k, v)) = s.split_once('=') {
                        out.push((k.to_owned(), v.to_owned()));
                    }
                } else if item.is_array() {
                    let pair = item.items();
                    if let (Some(k), Some(v)) = (
                        pair.first().and_then(JsonValue::as_string),
                        pair.get(1).and_then(JsonValue::as_string),
                    ) {
                        out.push((k, v));
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// Builds the full LSP 3.17 `InitializeResult` JSON payload.
pub(crate) fn build_initialize_result() -> JsonValue {
    JsonValue::object([
        (
            "serverInfo",
            JsonValue::object([
                ("name", JsonValue::str("dexrs")),
                ("version", JsonValue::str(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
        (
            "capabilities",
            JsonValue::object([
                ("positionEncoding", JsonValue::str("utf-16")),
                (
                    "textDocumentSync",
                    JsonValue::object([
                        ("openClose", JsonValue::Bool(true)),
                        ("change", JsonValue::int(1)),
                        ("save", JsonValue::Bool(true)),
                    ]),
                ),
                ("definitionProvider", JsonValue::Bool(true)),
                ("declarationProvider", JsonValue::Bool(true)),
                ("typeDefinitionProvider", JsonValue::Bool(true)),
                ("implementationProvider", JsonValue::Bool(true)),
                ("referencesProvider", JsonValue::Bool(true)),
                ("hoverProvider", JsonValue::Bool(true)),
                ("documentHighlightProvider", JsonValue::Bool(true)),
                ("documentSymbolProvider", JsonValue::Bool(true)),
                (
                    "workspaceSymbolProvider",
                    JsonValue::object([("resolveProvider", JsonValue::Bool(true))]),
                ),
                ("callHierarchyProvider", JsonValue::Bool(true)),
                ("typeHierarchyProvider", JsonValue::Bool(true)),
                ("inlayHintProvider", JsonValue::Bool(true)),
                (
                    "codeLensProvider",
                    JsonValue::object([("resolveProvider", JsonValue::Bool(false))]),
                ),
                (
                    "codeActionProvider",
                    JsonValue::object([(
                        "codeActionKinds",
                        JsonValue::strs(["source", "refactor"]),
                    )]),
                ),
                (
                    "executeCommandProvider",
                    JsonValue::object([("commands", JsonValue::strs(EXECUTE_COMMANDS))]),
                ),
                (
                    "renameProvider",
                    JsonValue::object([("prepareProvider", JsonValue::Bool(true))]),
                ),
                (
                    "semanticTokensProvider",
                    JsonValue::object([
                        (
                            "legend",
                            JsonValue::object([
                                ("tokenTypes", JsonValue::strs(SEMANTIC_TOKEN_TYPES)),
                                ("tokenModifiers", JsonValue::strs(SEMANTIC_TOKEN_MODIFIERS)),
                            ]),
                        ),
                        ("full", JsonValue::Bool(true)),
                    ]),
                ),
                (
                    "workspace",
                    JsonValue::object([(
                        "workspaceFolders",
                        JsonValue::object([
                            ("supported", JsonValue::Bool(true)),
                            ("changeNotifications", JsonValue::Bool(true)),
                        ]),
                    )]),
                ),
            ]),
        ),
    ])
}

/// Maps a [`ProjectError`] to the corresponding LSP 3.17 [`RpcErrorObject`].
pub(crate) fn project_err_to_rpc(err: &ProjectError) -> RpcErrorObject {
    match err {
        ProjectError::Cancelled => RpcErrorObject::new(REQUEST_CANCELLED, err.to_string()),
        ProjectError::ContentModified => RpcErrorObject::new(CONTENT_MODIFIED, err.to_string()),
        ProjectError::InvalidInput(_)
        | ProjectError::InvalidRename(_)
        | ProjectError::Edits(_)
        | ProjectError::NotFound(_)
        | ProjectError::NoActiveProjects
        | ProjectError::AmbiguousProject(_)
        | ProjectError::SymbolNotFound(_) => RpcErrorObject::new(INVALID_PARAMS, err.to_string()),
        _ => RpcErrorObject::new(INTERNAL_ERROR, err.to_string()),
    }
}

/// Encodes a [`Position`] to LSP JSON.
pub(crate) fn position_to_json(pos: Position) -> JsonValue {
    JsonValue::object([
        ("line", JsonValue::int(i64::from(pos.line))),
        ("character", JsonValue::int(i64::from(pos.character))),
    ])
}

/// Decodes a [`Position`] from LSP JSON.
pub(crate) fn position_from_json(value: &JsonValue) -> Option<Position> {
    let line = u32::try_from(value.get("line")?.as_u64()?).ok()?;
    let character = u32::try_from(value.get("character")?.as_u64()?).ok()?;
    Some(Position { line, character })
}

/// Encodes a [`Range`] to LSP JSON.
pub(crate) fn range_to_json(range: Range) -> JsonValue {
    JsonValue::object([
        ("start", position_to_json(range.start)),
        ("end", position_to_json(range.end)),
    ])
}

/// Decodes a [`Range`] from LSP JSON.
pub(crate) fn range_from_json(value: &JsonValue) -> Option<Range> {
    Some(Range {
        start: position_from_json(value.get("start")?)?,
        end: position_from_json(value.get("end")?)?,
    })
}

/// Extracts `(uri, Position)` from LSP `TextDocumentPositionParams`.
pub(crate) fn parse_text_doc_position(
    params: Option<&JsonValue>,
) -> Result<(String, Position), RpcErrorObject> {
    let params =
        params.ok_or_else(|| RpcErrorObject::new(INVALID_PARAMS, "missing request parameters"))?;
    let uri = params
        .get("textDocument")
        .and_then(|td| td.get("uri"))
        .and_then(JsonValue::as_string)
        .ok_or_else(|| RpcErrorObject::new(INVALID_PARAMS, "missing `textDocument.uri`"))?;
    let pos = params
        .get("position")
        .and_then(position_from_json)
        .ok_or_else(|| RpcErrorObject::new(INVALID_PARAMS, "missing or invalid `position`"))?;
    Ok((uri, pos))
}

/// Extracts `textDocument.uri` from LSP params.
pub(crate) fn parse_text_doc_uri(params: Option<&JsonValue>) -> Result<String, RpcErrorObject> {
    let params =
        params.ok_or_else(|| RpcErrorObject::new(INVALID_PARAMS, "missing request parameters"))?;
    params
        .get("textDocument")
        .and_then(|td| td.get("uri"))
        .and_then(JsonValue::as_string)
        .ok_or_else(|| RpcErrorObject::new(INVALID_PARAMS, "missing `textDocument.uri`"))
}

/// Encodes an LSP `Location`.
pub(crate) fn location_to_json(uri: &str, range: Range) -> JsonValue {
    JsonValue::object([
        ("uri", JsonValue::str(uri)),
        ("range", range_to_json(range)),
    ])
}

/// Encodes an LSP `LocationLink`.
pub(crate) fn location_link_to_json(
    origin_selection_range: Option<Range>,
    target_uri: &str,
    target_range: Range,
    target_selection_range: Range,
) -> JsonValue {
    let mut members = Vec::with_capacity(4);
    if let Some(origin) = origin_selection_range {
        members.push(("originSelectionRange", range_to_json(origin)));
    }
    members.push(("targetUri", JsonValue::str(target_uri)));
    members.push(("targetRange", range_to_json(target_range)));
    members.push((
        "targetSelectionRange",
        range_to_json(clamp_selection_range(target_range, target_selection_range)),
    ));
    JsonValue::object(members)
}

/// Ensures `selection` strictly satisfies `outer.start <= selection.start <= selection.end <= outer.end`.
pub(crate) fn clamp_selection_range(outer: Range, selection: Range) -> Range {
    if selection.start >= outer.start
        && selection.end <= outer.end
        && selection.start <= selection.end
    {
        return selection;
    }
    let start = selection.start.max(outer.start).min(outer.end);
    let end = selection.end.max(start).min(outer.end);
    Range { start, end }
}

/// Encodes an LSP `Diagnostic`.
pub(crate) fn diagnostic_to_json(
    range: Range,
    severity: i64,
    code: &str,
    message: &str,
) -> JsonValue {
    JsonValue::object([
        ("range", range_to_json(range)),
        ("severity", JsonValue::int(severity)),
        ("code", JsonValue::str(code)),
        ("source", JsonValue::str("dexrs")),
        ("message", JsonValue::str(message)),
    ])
}

/// Encodes a [`ProjectSummary`] for `dexrs/*` JSON responses.
pub(crate) fn project_summary_to_json(s: &ProjectSummary) -> JsonValue {
    let kind_str = match s.input_kind {
        ProjectInputKind::SingleFile => "single_file",
        ProjectInputKind::UnpackedDir => "unpacked_dir",
        ProjectInputKind::ExportDir { has_input: true } => "export_dir_with_input",
        ProjectInputKind::ExportDir { has_input: false } => "export_dir",
    };
    let target_str = match s.target {
        OutputTarget::Java => "java",
        OutputTarget::Kotlin => "kotlin",
    };
    JsonValue::object([
        ("projectId", JsonValue::str(s.id.as_str())),
        ("name", JsonValue::str(&s.name)),
        ("inputPath", JsonValue::str(&s.input_path.to_string_lossy())),
        ("inputKind", JsonValue::str(kind_str)),
        ("inputSha256", JsonValue::str(&s.input_sha256)),
        ("target", JsonValue::str(target_str)),
        ("plugins", JsonValue::strs(&s.plugins)),
        (
            "pluginOptions",
            JsonValue::Object(
                s.plugin_options
                    .iter()
                    .map(|(k, v)| (k.clone(), JsonValue::str(v)))
                    .collect(),
            ),
        ),
        ("dexCount", JsonValue::int(s.dex_count as i64)),
        ("classCount", JsonValue::int(s.class_count as i64)),
        ("methodCount", JsonValue::int(s.method_count as i64)),
        (
            "kotlinClassCount",
            JsonValue::int(s.kotlin_class_count as i64),
        ),
        ("readiness", JsonValue::str(s.readiness.as_str())),
        ("resident", JsonValue::Bool(s.resident)),
        (
            "projectFile",
            JsonValue::str(&s.project_file.to_string_lossy()),
        ),
        ("srcRoot", JsonValue::str(&s.src_root.to_string_lossy())),
        ("editsRevision", JsonValue::int(s.edits_revision as i64)),
        ("cachedUnits", JsonValue::int(s.cached_units as i64)),
        (
            "totalUnits",
            s.total_units
                .map_or(JsonValue::Null, |n| JsonValue::int(n as i64)),
        ),
    ])
}

/// Encodes a [`ProjectStatus`] for `dexrs/status`.
pub(crate) fn project_status_to_json(st: &ProjectStatus) -> JsonValue {
    JsonValue::object([
        ("summary", project_summary_to_json(&st.summary)),
        ("anomalies", JsonValue::strs(&st.anomalies)),
        (
            "planError",
            st.plan_error
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("maxCachedUnits", JsonValue::int(st.max_cached_units as i64)),
        ("kotlinUnits", JsonValue::int(st.kotlin_units as i64)),
        (
            "aliasPlanRevision",
            JsonValue::int(st.alias_plan_revision as i64),
        ),
        (
            "export",
            JsonValue::object([
                ("running", JsonValue::Bool(st.background_export.running)),
                ("done", JsonValue::Bool(st.background_export.done)),
                (
                    "exportedFiles",
                    JsonValue::int(st.background_export.exported_files as i64),
                ),
                (
                    "totalFiles",
                    JsonValue::int(st.background_export.total_files as i64),
                ),
            ]),
        ),
    ])
}

/// Encodes an [`XrefEntry`] for `dexrs/references` responses.
pub(crate) fn xref_entry_to_json(entry: &XrefEntry) -> JsonValue {
    JsonValue::object([
        ("kind", JsonValue::str(&entry.kind)),
        (
            "fromClass",
            entry
                .from_class
                .map_or(JsonValue::Null, |c| JsonValue::int(i64::from(c.0))),
        ),
        (
            "fromMethod",
            entry
                .from_method
                .map_or(JsonValue::Null, |m| JsonValue::int(i64::from(m.0))),
        ),
        ("targetDescriptor", JsonValue::str(&entry.target_descriptor)),
        (
            "at",
            entry.at.map_or(JsonValue::Null, |cu| {
                JsonValue::str(&format!("0x{:04x}", cu.0))
            }),
        ),
    ])
}

/// Maps class [`AccessFlags`] to an LSP `SymbolKind`.
pub(crate) const fn class_symbol_kind(access: AccessFlags) -> i64 {
    if access.contains(AccessFlags::ENUM) {
        symbol_kind::ENUM
    } else if access.contains(AccessFlags::INTERFACE) {
        symbol_kind::INTERFACE
    } else {
        symbol_kind::CLASS
    }
}

/// Maps field [`AccessFlags`] to an LSP `SymbolKind`.
pub(crate) const fn field_symbol_kind(access: AccessFlags) -> i64 {
    if access.contains(AccessFlags::STATIC) && access.contains(AccessFlags::FINAL) {
        symbol_kind::CONSTANT
    } else {
        symbol_kind::FIELD
    }
}

/// Maps a method name to an LSP `SymbolKind`.
pub(crate) fn method_symbol_kind(name: &str) -> i64 {
    if name == "<init>" || name == "<clinit>" {
        symbol_kind::CONSTRUCTOR
    } else {
        symbol_kind::METHOD
    }
}

/// Maps Level-1 [`SymbolKind`] and simple name to an LSP `SymbolKind`.
pub(crate) fn level1_symbol_kind(kind: SymbolKind, name: &str) -> i64 {
    match kind {
        SymbolKind::Class => symbol_kind::CLASS,
        SymbolKind::Method => method_symbol_kind(name),
        SymbolKind::Field => symbol_kind::FIELD,
    }
}

/// Formats a [`WireValue`] concisely for hover Markdown cards.
pub(crate) fn format_wire_value(val: &WireValue) -> String {
    match val {
        WireValue::Int(n) => n.to_string(),
        WireValue::Long(n) => format!("{n}L"),
        WireValue::Float(bits) => format!("{}f", f32::from_bits(*bits)),
        WireValue::Double(bits) => format!("{}", f64::from_bits(*bits)),
        WireValue::Boolean(b) => b.to_string(),
        WireValue::Char(u) => {
            let ch = char::from_u32(u32::from(*u)).unwrap_or('\u{FFFD}');
            format!("{ch:?}")
        }
        WireValue::Byte(b) => format!("(byte) {b}"),
        WireValue::Short(s) => format!("(short) {s}"),
        WireValue::String(units) => {
            let decoded = String::from_utf16_lossy(units);
            if decoded.len() > 160 {
                let mut end = 160;
                while end > 0 && !decoded.is_char_boundary(end) {
                    end -= 1;
                }
                let prefix = decoded.get(..end).unwrap_or("");
                format!("{prefix:?}…")
            } else {
                format!("{decoded:?}")
            }
        }
        WireValue::Class(desc) => format!("{desc}.class"),
        WireValue::Null(_) => "null".to_owned(),
        WireValue::Unknown { ty, .. } => format!("<unknown {ty}>"),
        WireValue::Array(arr) => match arr {
            WireArray::Boolean(v) => format!("boolean[{}]", v.len()),
            WireArray::Byte(v) => format!("byte[{}]", v.len()),
            WireArray::Char(v) => format!("char[{}]", v.len()),
            WireArray::Short(v) => format!("short[{}]", v.len()),
            WireArray::Int(v) => format!("int[{}]", v.len()),
            WireArray::Long(v) => format!("long[{}]", v.len()),
            WireArray::Float(v) => format!("float[{}]", v.len()),
            WireArray::Double(v) => format!("double[{}]", v.len()),
            WireArray::Ref { ty, items } => format!("{ty}[{}]", items.len()),
        },
        WireValue::Object { ty, .. } => format!("<object {ty}>"),
    }
}

/// Formats a [`FoldRoot`] concisely for hover Markdown cards.
pub(crate) fn format_fold_root(root: &FoldRoot) -> String {
    match root {
        FoldRoot::Call {
            class,
            name,
            descriptor,
            ..
        } => format!("{class}->{name}{descriptor}"),
        FoldRoot::StaticElement { field, indices } => {
            format!(
                "{}->{}:{} {:?}",
                field.class, field.name, field.descriptor, indices
            )
        }
        FoldRoot::SingletonField { holder, field } => {
            format!(
                "{}->{} / {}->{}",
                holder.class, holder.name, field.class, field.name
            )
        }
        FoldRoot::Other => "computed".to_owned(),
    }
}

/// Reads the first matching string field from `obj` across alias keys.
pub(crate) fn string_field(obj: &JsonValue, keys: &[&str]) -> Option<String> {
    for &k in keys {
        if let Some(s) = obj.get(k).and_then(JsonValue::as_string) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// Reads the first matching string field from `obj`, allowing empty strings (e.g. for revert/clear).
pub(crate) fn string_field_allow_empty(obj: &JsonValue, keys: &[&str]) -> Option<String> {
    for &k in keys {
        if let Some(s) = obj.get(k).and_then(JsonValue::as_string) {
            return Some(s);
        }
    }
    None
}

/// Reads the first matching boolean field from `obj` across alias keys.
pub(crate) fn bool_field(obj: &JsonValue, keys: &[&str]) -> Option<bool> {
    for &k in keys {
        if let Some(b) = obj.get(k).and_then(JsonValue::as_bool) {
            return Some(b);
        }
    }
    None
}

/// Reads the first matching unsigned integer field from `obj` across alias keys.
pub(crate) fn usize_field(obj: &JsonValue, keys: &[&str]) -> Option<usize> {
    for &k in keys {
        if let Some(n) = obj.get(k).and_then(JsonValue::as_u64) {
            if let Ok(u) = usize::try_from(n) {
                return Some(u);
            }
        }
    }
    None
}

/// Reads the first matching finite floating-point field from `obj` across alias keys.
pub(crate) fn f64_field(obj: &JsonValue, keys: &[&str]) -> Option<f64> {
    for &k in keys {
        if let Some(v) = obj.get(k) {
            let parsed = match v {
                JsonValue::Number(n) => n.parse::<f64>().ok(),
                JsonValue::String(_) => v.as_string().and_then(|s| s.trim().parse::<f64>().ok()),
                _ => None,
            };
            if let Some(f) = parsed.filter(|x| x.is_finite()) {
                return Some(f);
            }
        }
    }
    None
}

/// Reads an optional JSON array of strings from `obj` across alias keys, returning `INVALID_PARAMS`
/// if the field is present (and non-null) with an invalid type.
pub(crate) fn string_list_field(
    obj: &JsonValue,
    keys: &[&str],
) -> Result<Option<Vec<String>>, RpcErrorObject> {
    for &k in keys {
        let Some(v) = obj.get(k) else {
            continue;
        };
        if v.is_null() {
            return Ok(None);
        }
        if !v.is_array() {
            return Err(RpcErrorObject::new(
                INVALID_PARAMS,
                format!("`{k}` must be an array of strings"),
            ));
        }
        let mut out = Vec::with_capacity(v.items().len());
        for item in v.items() {
            let s = item.as_string().ok_or_else(|| {
                RpcErrorObject::new(INVALID_PARAMS, format!("`{k}` elements must be strings"))
            })?;
            out.push(s);
        }
        return Ok(Some(out));
    }
    Ok(None)
}
