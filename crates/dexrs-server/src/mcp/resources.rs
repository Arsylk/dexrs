//! MCP `2025-03-26` resources, resource templates, and prompts (`docs/DAEMON.md` §5.3).

use std::sync::atomic::AtomicBool;

use dexrs_json::JsonValue;

use crate::mcp::schema::{invalid_params, json_u64, json_usize};
use crate::mcp::tools::project_summary_json;
use crate::project::{ProjectError, ProjectId, ProjectManager};
use crate::rpc::{INTERNAL_ERROR, REQUEST_CANCELLED, RpcErrorObject};

/// MCP JSON-RPC error code for a missing resource (`-32002`).
pub(crate) const RESOURCE_NOT_FOUND: i64 = -32002;

/// Implements `resources/list`: concrete per-project `summary` and `edits` resources.
#[must_use]
pub(crate) fn list_resources(manager: &ProjectManager) -> JsonValue {
    let projects = manager.list_projects();
    let mut resources = Vec::with_capacity(projects.len() * 2);
    for p in projects {
        resources.push(JsonValue::object([
            ("uri", JsonValue::str(&format!("dexrs://{}/summary", p.id))),
            ("name", JsonValue::str(&format!("{} summary", p.name))),
            (
                "description",
                JsonValue::str(&format!(
                    "Project metadata, counts, readiness, and status for {}",
                    p.name
                )),
            ),
            ("mimeType", JsonValue::str("application/json")),
        ]));
        resources.push(JsonValue::object([
            ("uri", JsonValue::str(&format!("dexrs://{}/edits", p.id))),
            ("name", JsonValue::str(&format!("{} edits", p.name))),
            (
                "description",
                JsonValue::str(&format!(
                    "Persistent user renames and comments (.dexrs-project.json) for {}",
                    p.name
                )),
            ),
            ("mimeType", JsonValue::str("application/json")),
        ]));
    }
    JsonValue::object([("resources", JsonValue::Array(resources))])
}

/// Implements `resources/templates/list`: class decompilation and smali templates.
#[must_use]
pub(crate) fn list_resource_templates() -> JsonValue {
    JsonValue::object([(
        "resourceTemplates",
        JsonValue::Array(vec![
            JsonValue::object([
                (
                    "uriTemplate",
                    JsonValue::str("dexrs://{project_id}/class/{descriptor}"),
                ),
                ("name", JsonValue::str("Decompiled class")),
                (
                    "description",
                    JsonValue::str(
                        "Decompiled Java or Kotlin source for a class (accepts percent-encoded DEX descriptor or dotted class name).",
                    ),
                ),
                ("mimeType", JsonValue::str("text/plain")),
            ]),
            JsonValue::object([
                (
                    "uriTemplate",
                    JsonValue::str("dexrs://{project_id}/smali/{descriptor}"),
                ),
                ("name", JsonValue::str("Class smali")),
                (
                    "description",
                    JsonValue::str(
                        "Exact baksmali disassembly with `# @0x<hex>` offsets for a class (accepts percent-encoded DEX descriptor or dotted class name).",
                    ),
                ),
                ("mimeType", JsonValue::str("text/plain")),
            ]),
        ]),
    )])
}

/// Implements `resources/read` for `dexrs://{project_id}/{summary|edits|class/{descriptor}|smali/{descriptor}}`.
pub(crate) fn read_resource(
    manager: &ProjectManager,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `params` for resources/read"))?;
    let uri = params
        .get("uri")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing string `params.uri`"))?;

    let Some(after_scheme) = uri.strip_prefix("dexrs://") else {
        return Err(invalid_params(format!(
            "unsupported resource URI `{uri}`: expected `dexrs://` scheme"
        )));
    };
    let Some((pid_raw, rest)) = after_scheme.split_once('/') else {
        return Err(invalid_params(format!(
            "malformed resource URI `{uri}`: expected `dexrs://<project_id>/<resource>`"
        )));
    };
    let pid = ProjectId::parse(pid_raw).map_err(|e| invalid_params(e.to_string()))?;

    let (mime_type, text) = if rest == "summary" {
        let status = manager.status(&pid).map_err(map_resource_error)?;
        let val = JsonValue::object([
            ("summary", project_summary_json(&status.summary)),
            ("anomalies", JsonValue::strs(&status.anomalies)),
            (
                "plan_error",
                status
                    .plan_error
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
            ("max_cached_units", json_usize(status.max_cached_units)),
            ("kotlin_units", json_usize(status.kotlin_units)),
            ("alias_plan_revision", json_u64(status.alias_plan_revision)),
        ]);
        ("application/json", val.to_pretty())
    } else if rest == "edits" {
        let edits = manager.get_edits(&pid).map_err(map_resource_error)?;
        ("application/json", edits.to_pretty_json())
    } else if let Some(encoded_desc) = rest.strip_prefix("class/") {
        let class_ref = percent_decode_str(encoded_desc)?;
        if class_ref.is_empty() {
            return Err(invalid_params(
                "class descriptor in resource URI cannot be empty",
            ));
        }
        let file = manager
            .decompile_class(&pid, &class_ref, false, cancel)
            .map_err(map_resource_error)?;
        let mime = if file.is_kotlin {
            "text/x-kotlin"
        } else {
            "text/x-java"
        };
        (mime, file.text.to_string())
    } else if let Some(encoded_desc) = rest.strip_prefix("smali/") {
        let class_ref = percent_decode_str(encoded_desc)?;
        if class_ref.is_empty() {
            return Err(invalid_params(
                "class descriptor in resource URI cannot be empty",
            ));
        }
        let disasm = manager
            .disassemble_class(&pid, &class_ref)
            .map_err(map_resource_error)?;
        ("text/plain", disasm.text)
    } else {
        return Err(RpcErrorObject::new(
            RESOURCE_NOT_FOUND,
            format!("unknown resource `{uri}`"),
        ));
    };

    Ok(JsonValue::object([(
        "contents",
        JsonValue::Array(vec![JsonValue::object([
            ("uri", JsonValue::str(&uri)),
            ("mimeType", JsonValue::str(mime_type)),
            ("text", JsonValue::str(&text)),
        ])]),
    )]))
}

/// Implements `prompts/list`.
#[must_use]
pub(crate) fn list_prompts() -> JsonValue {
    JsonValue::object([(
        "prompts",
        JsonValue::Array(vec![
            JsonValue::object([
                ("name", JsonValue::str("triage_apk")),
                (
                    "description",
                    JsonValue::str(
                        "Guided reverse-engineering triage workflow for an opened APK or DEX project.",
                    ),
                ),
                (
                    "arguments",
                    JsonValue::Array(vec![
                        JsonValue::object([
                            ("name", JsonValue::str("project_id")),
                            (
                                "description",
                                JsonValue::str(
                                    "Target project_id (optional when a single project is open).",
                                ),
                            ),
                            ("required", JsonValue::Bool(false)),
                        ]),
                        JsonValue::object([
                            ("name", JsonValue::str("focus")),
                            (
                                "description",
                                JsonValue::str(
                                    "Optional area to focus on (e.g. auth, network, crypto, native).",
                                ),
                            ),
                            ("required", JsonValue::Bool(false)),
                        ]),
                    ]),
                ),
            ]),
            JsonValue::object([
                ("name", JsonValue::str("trace_method")),
                (
                    "description",
                    JsonValue::str(
                        "Trace callers, callees, cross-references, and decompiled/disassembled implementation of a specific method.",
                    ),
                ),
                (
                    "arguments",
                    JsonValue::Array(vec![
                        JsonValue::object([
                            ("name", JsonValue::str("method")),
                            (
                                "description",
                                JsonValue::str(
                                    "Full DEX method descriptor (e.g. `Lcom/example/Auth;->verify(Ljava/lang/String;)Z`).",
                                ),
                            ),
                            ("required", JsonValue::Bool(true)),
                        ]),
                        JsonValue::object([
                            ("name", JsonValue::str("project_id")),
                            (
                                "description",
                                JsonValue::str(
                                    "Target project_id (optional when a single project is open).",
                                ),
                            ),
                            ("required", JsonValue::Bool(false)),
                        ]),
                        JsonValue::object([
                            ("name", JsonValue::str("depth")),
                            (
                                "description",
                                JsonValue::str("Call-graph hop depth (1-4, default 2)."),
                            ),
                            ("required", JsonValue::Bool(false)),
                        ]),
                    ]),
                ),
            ]),
        ]),
    )])
}

/// Implements `prompts/get` for `triage_apk` and `trace_method`.
pub(crate) fn get_prompt(params: Option<&JsonValue>) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `params` for prompts/get"))?;
    let name = params
        .get("name")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing string `params.name`"))?;
    let args = params.get("arguments");
    if let Some(a) = args {
        if !matches!(a, JsonValue::Object(_) | JsonValue::Null) {
            return Err(invalid_params("`params.arguments` must be an object"));
        }
    }

    let arg_str = |key: &str| -> Result<Option<String>, RpcErrorObject> {
        let Some(a) = args else {
            return Ok(None);
        };
        match a.get(key) {
            None | Some(JsonValue::Null) => Ok(None),
            Some(v) => v
                .as_string()
                .map(Some)
                .ok_or_else(|| invalid_params(format!("prompt argument `{key}` must be a string"))),
        }
    };

    match name.as_str() {
        "triage_apk" => {
            let project_id = arg_str("project_id")?;
            let focus = arg_str("focus")?;
            let pid_clause = project_id
                .as_deref()
                .map(|id| format!(" for project `{id}`"))
                .unwrap_or_default();
            let focus_clause = focus
                .as_deref()
                .map(|f| format!(" Pay special attention to `{f}`."))
                .unwrap_or_default();
            let prompt_text = format!(
                "Perform a structured reverse-engineering triage{pid_clause}.{focus_clause}\n\
                 1. Call `get_apk_info` to inspect DEX entries, anomalies, Android components (Activities, Services, Receivers, Providers, Application), and JNI `ACC_NATIVE` methods.\n\
                 2. Call `list_packages` (with `depth: 2` or `3`) to separate first-party app packages from third-party libraries.\n\
                 3. Use `list_classes`, `search_symbols`, and `search_strings` to locate key entrypoints, endpoints, secrets, or native bridges.\n\
                 4. Inspect promising classes with `get_class_outline` before calling `decompile_class` (using `line_start`/`line_limit`) or `decompile_method`.\n\
                 5. Record verified findings via `rename_symbol` and `set_comment` so edits persist in `.dexrs-project.json`."
            );
            Ok(JsonValue::object([
                (
                    "description",
                    JsonValue::str(
                        "Guided reverse-engineering triage workflow for an opened APK or DEX project.",
                    ),
                ),
                (
                    "messages",
                    JsonValue::Array(vec![JsonValue::object([
                        ("role", JsonValue::str("user")),
                        (
                            "content",
                            JsonValue::object([
                                ("type", JsonValue::str("text")),
                                ("text", JsonValue::str(&prompt_text)),
                            ]),
                        ),
                    ])]),
                ),
            ]))
        }
        "trace_method" => {
            let method = arg_str("method")?
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    invalid_params("prompt `trace_method` requires string argument `method`")
                })?;
            let project_id = arg_str("project_id")?;
            let depth = arg_str("depth")?.unwrap_or_else(|| "2".to_owned());
            let pid_clause = project_id
                .as_deref()
                .map(|id| format!(" in project `{id}`"))
                .unwrap_or_default();
            let prompt_text = format!(
                "Trace the method `{method}`{pid_clause} end-to-end:\n\
                 1. Call `decompile_method` on `{method}` to inspect its recovered logic, decompilation tier, verifier verdict, and folds.\n\
                 2. If the method is degraded or you need exact bytecode behavior, call `disassemble_method` (`format: \"smali\"` or `\"ir\"`).\n\
                 3. Call `get_call_graph` with `method: \"{method}\"`, `direction: \"both\"`, and `depth: {depth}` to map callers and callees.\n\
                 4. Call `get_xrefs` with `target: \"{method}\"`, `direction: \"both\"`, and `include_overrides: true` to find all call sites, overrides, and handles.\n\
                 5. Summarize inputs, side effects, callers, callees, and any security-relevant observations, and annotate key findings with `set_comment`."
            );
            Ok(JsonValue::object([
                (
                    "description",
                    JsonValue::str(
                        "Trace callers, callees, cross-references, and decompiled/disassembled implementation of a specific method.",
                    ),
                ),
                (
                    "messages",
                    JsonValue::Array(vec![JsonValue::object([
                        ("role", JsonValue::str("user")),
                        (
                            "content",
                            JsonValue::object([
                                ("type", JsonValue::str("text")),
                                ("text", JsonValue::str(&prompt_text)),
                            ]),
                        ),
                    ])]),
                ),
            ]))
        }
        _ => Err(invalid_params(format!("unknown prompt `{name}`"))),
    }
}

fn map_resource_error(err: ProjectError) -> RpcErrorObject {
    match err {
        ProjectError::NotFound(_) | ProjectError::SymbolNotFound(_) => {
            RpcErrorObject::new(RESOURCE_NOT_FOUND, err.to_string())
        }
        ProjectError::InvalidInput(_) => invalid_params(err.to_string()),
        ProjectError::Cancelled => RpcErrorObject::new(REQUEST_CANCELLED, err.to_string()),
        other => RpcErrorObject::new(INTERNAL_ERROR, other.to_string()),
    }
}

/// Percent-decodes a resource template capture segment into UTF-8 text.
pub(crate) fn percent_decode_str(raw: &str) -> Result<String, RpcErrorObject> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if b == b'%' {
            let (Some(&h1), Some(&h2)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                return Err(invalid_params("truncated percent-escape in resource URI"));
            };
            let (Some(v1), Some(v2)) = (hex_val(h1), hex_val(h2)) else {
                return Err(invalid_params("invalid hex digit in percent-escape"));
            };
            out.push((v1 << 4) | v2);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| invalid_params("percent-decoded resource descriptor is not valid UTF-8"))
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
