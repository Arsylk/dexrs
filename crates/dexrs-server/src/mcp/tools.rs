//! Implementation of all 32 MCP tools (`docs/DAEMON.md` §5.2, `docs/VM.md` §3) wired directly to
//! [`ProjectManager`].

use std::collections::HashMap;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use dexrs_ast::{NavTarget, Tier};
use dexrs_decompile::{OutputTarget, VerifyMode};
use dexrs_json::JsonValue;
use dexrs_model::{ClassId, MethodId, TypeId};
use dexrs_verify::{Checked, Verdict};

use crate::axml::AndroidManifest;
use crate::cache::CachedMethodVerdict;
use crate::edits::{CommentKind, RenameKind};
use crate::eval_json::{
    DEFAULT_EVAL_TRACE_LIMIT, DEFAULT_SILENT_LOGGING, DEFAULT_USE_JDK_HELPER, eval_report_to_json,
    eval_session_close_to_json, eval_session_open_to_json, parse_eval_args, parse_eval_caller,
    parse_eval_capture_calls, parse_eval_device, parse_eval_http_mocks, parse_eval_min_sdk,
    parse_eval_mocks, parse_eval_overlays, parse_eval_package_override, parse_eval_presets,
    parse_eval_runidbg_path, parse_eval_setup_calls, parse_eval_trace_filters,
    parse_eval_trace_limit, parse_eval_vfs_seeds, parse_eval_wildcard_mocks, parse_eval_wires,
};
use crate::filter::BUILTIN_PRESETS;
use crate::index::{
    CallGraphDirection, ClassFilter, HierarchyRelation, StringMatchMode, SymbolKind,
    SymbolKindFilter,
};
use crate::index_ext::{
    CallPathOptions, CallQuery, ConstantMatchKind, ConstantQuery, DEFAULT_CALL_PATH_DEPTH,
    DEFAULT_CALL_PATH_MAX_PATHS, DEFAULT_CALL_PATH_VISITED, MAX_CALL_PATH_DEPTH,
    MAX_CALL_PATH_MAX_PATHS, MAX_CALL_PATH_VISITED, parse_hex_bytes,
};
use crate::mappings::{DEFAULT_MAX_MAPPING_BYTES, MappingFormat, MappingImportOptions};
use crate::mcp::schema::{
    DEFAULT_CALL_GRAPH_DEPTH, DEFAULT_CALL_GRAPH_MAX_NODES, DEFAULT_DECOMPILE_LINE_LIMIT,
    DEFAULT_HIERARCHY_DEPTH, DEFAULT_HIERARCHY_MAX_NODES, DEFAULT_LIST_LIMIT, MAX_CALL_GRAPH_DEPTH,
    MAX_CALL_GRAPH_MAX_NODES, MAX_DECOMPILE_LINE_LIMIT, MAX_HIERARCHY_DEPTH,
    MAX_HIERARCHY_MAX_NODES, MAX_LIST_LIMIT, allowed_tool_keys, format_code_unit, invalid_params,
    json_u64, json_usize, opt_bool, opt_f64, opt_i64_or_str, opt_plugin_options, opt_str,
    opt_str_vec, opt_str_vec_opt, opt_u64_clamped, opt_usize_clamped, opt_usize_min,
    reject_unknown_keys, req_str, req_str_or_str_vec, tool_err, tool_ok,
};
use crate::project::{
    ArchiveEntryEncoding, BufferDecompileOverrides, DEFAULT_ARCHIVE_READ_BYTES,
    DEFAULT_EVAL_MAX_DEPTH, DEFAULT_EVAL_MAX_FUEL, DisasmFormat, EvalMethodParams,
    EvalMethodTarget, EvalSessionCallParams, EvalSessionOpenParams, FallbackScope, FilterState,
    HierarchyDirection, MAX_ARCHIVE_READ_BYTES, MAX_EVAL_DEPTH, ProjectError, ProjectId,
    ProjectInputKind, ProjectManager, ProjectSpec, ProjectSummary, XrefDirection,
};
use crate::rpc::RpcErrorObject;

/// Maximum reference sites returned inline per matched string to keep responses token-bounded.
const MAX_SITES_PER_STRING: usize = 50;

/// Maximum native methods / Android components returned inline in `get_apk_info`.
const MAX_APK_INFO_INLINE_LIST: usize = 200;

/// Dispatches an MCP `tools/call` invocation.
///
/// Protocol/schema errors (unknown tool, missing required argument, wrong JSON type, invalid
/// enum value) return `Err(RpcErrorObject)` (`-32602`). Actionable domain errors (unknown
/// project/class/method, ambiguous `project_id`, file not found, invalid rename, cancelled)
/// return `Ok(tool_err(...))` (`isError: true`).
pub(crate) fn call_tool(
    manager: &ProjectManager,
    name: &str,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    if let Some(allowed) = allowed_tool_keys(name) {
        reject_unknown_keys(args, name, allowed)?;
    }
    match name {
        "open_project" => tool_open_project(manager, args),
        "list_projects" => Ok(tool_list_projects(manager)),
        "close_project" => tool_close_project(manager, args),
        "get_apk_info" => tool_get_apk_info(manager, args),
        "list_packages" => tool_list_packages(manager, args),
        "list_classes" => tool_list_classes(manager, args),
        "get_class_outline" => tool_get_class_outline(manager, args),
        "decompile_class" => tool_decompile_class(manager, args, cancel),
        "decompile_method" => tool_decompile_method(manager, args, cancel),
        "disassemble_method" => tool_disassemble_method(manager, args),
        "search_symbols" => tool_search_symbols(manager, args),
        "search_strings" => tool_search_strings(manager, args, cancel),
        "get_xrefs" => tool_get_xrefs(manager, args),
        "get_call_graph" => tool_get_call_graph(manager, args, cancel),
        "get_type_hierarchy" => tool_get_type_hierarchy(manager, args),
        "find_fallbacks" => tool_find_fallbacks(manager, args, cancel),
        "rename_symbol" => tool_rename_symbol(manager, args),
        "set_comment" => tool_set_comment(manager, args),
        "get_filters" => tool_get_filters(manager, args),
        "set_filters" => tool_set_filters(manager, args),
        "search_constants" => tool_search_constants(manager, args, cancel),
        "find_calls" => tool_find_calls(manager, args, cancel),
        "find_call_path" => tool_find_call_path(manager, args, cancel),
        "import_mappings" => tool_import_mappings(manager, args),
        "export_mappings" => tool_export_mappings(manager, args),
        "read_archive_entry" => tool_read_archive_entry(manager, args),
        "get_edits" => tool_get_edits(manager, args),
        "resolve_resource" => tool_resolve_resource(manager, args),
        "eval_method" => tool_eval_method(manager, args, cancel),
        "eval_session_open" => tool_eval_session_open(manager, args, cancel),
        "eval_session_call" => tool_eval_session_call(manager, args, cancel),
        "eval_session_close" => tool_eval_session_close(manager, args),
        _ => Err(invalid_params(format!("unknown tool `{name}`"))),
    }
}

/// Encodes a [`ProjectSummary`] as a deterministic JSON object.
#[must_use]
pub(crate) fn project_summary_json(s: &ProjectSummary) -> JsonValue {
    let input_kind = match s.input_kind {
        ProjectInputKind::SingleFile => "single_file",
        ProjectInputKind::UnpackedDir => "unpacked_dir",
        ProjectInputKind::ExportDir { has_input: true } => "export_dir_with_input",
        ProjectInputKind::ExportDir { has_input: false } => "export_dir",
    };
    let target = target_str(s.target);
    JsonValue::object([
        ("project_id", JsonValue::str(s.id.as_str())),
        ("name", JsonValue::str(&s.name)),
        ("input", JsonValue::str(&s.input_path.to_string_lossy())),
        ("input_kind", JsonValue::str(input_kind)),
        ("input_sha256", JsonValue::str(&s.input_sha256)),
        ("target", JsonValue::str(target)),
        ("plugins", JsonValue::strs(&s.plugins)),
        (
            "plugin_options",
            JsonValue::Object(
                s.plugin_options
                    .iter()
                    .map(|(k, v)| (k.clone(), JsonValue::str(v)))
                    .collect(),
            ),
        ),
        ("dex_count", json_usize(s.dex_count)),
        ("class_count", json_usize(s.class_count)),
        ("method_count", json_usize(s.method_count)),
        ("kotlin_class_count", json_usize(s.kotlin_class_count)),
        ("readiness", JsonValue::str(s.readiness.as_str())),
        ("resident", JsonValue::Bool(s.resident)),
        (
            "project_file",
            JsonValue::str(&s.project_file.to_string_lossy()),
        ),
        ("edits_revision", json_u64(s.edits_revision)),
        ("cached_units", json_usize(s.cached_units)),
        (
            "total_units",
            s.total_units.map_or(JsonValue::Null, json_usize),
        ),
    ])
}

// ---------------------------------------------------------------------------
// Project resolution & domain error formatting
// ---------------------------------------------------------------------------

fn resolve_project_id(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<Result<ProjectId, JsonValue>, RpcErrorObject> {
    let raw = opt_str(args, "project_id")?;
    let parsed = match raw {
        Some(s) => match ProjectId::parse(&s) {
            Ok(id) => Some(id),
            Err(err) => return Ok(Err(domain_error(err))),
        },
        None => None,
    };
    match manager.resolve_default_project(parsed.as_ref()) {
        Ok(id) => Ok(Ok(id)),
        Err(err) => Ok(Err(domain_error(err))),
    }
}

/// Selects the best project & optional per-call target override for `decompile_class` /
/// `decompile_method`.
///
/// If omitted or matching the project's target, returns `(pid, None)`. If another open project
/// shares the same input SHA-256 and already uses the requested target, reuses that project's
/// cached plan; otherwise returns `(pid, Some(want))` so the engine decompiles on the fly via
/// `decompile_with_overrides` without forcing the caller to open a second project.
fn resolve_target_or_override(
    manager: &ProjectManager,
    pid: ProjectId,
    requested: Option<OutputTarget>,
) -> Result<(ProjectId, Option<OutputTarget>), JsonValue> {
    let Some(want) = requested else {
        return Ok((pid, None));
    };
    let status = manager.status(&pid).map_err(domain_error)?;
    if status.summary.target == want {
        return Ok((pid, None));
    }
    let projects = manager.list_projects();
    if let Some(alt) = projects
        .iter()
        .find(|p| p.input_sha256 == status.summary.input_sha256 && p.target == want)
    {
        return Ok((alt.id.clone(), None));
    }
    Ok((pid, Some(want)))
}

fn domain_error(err: ProjectError) -> JsonValue {
    match err {
        ProjectError::NoActiveProjects => tool_err(
            "No project is currently open. Call `open_project` with the path to an APK, DEX, JAR, ZIP, unpacked APK directory, or export directory first.",
        ),
        ProjectError::AmbiguousProject(projects) => {
            let list = JsonValue::Array(
                projects
                    .iter()
                    .map(|p| {
                        JsonValue::object([
                            ("project_id", JsonValue::str(p.id.as_str())),
                            ("input", JsonValue::str(&p.input_path.to_string_lossy())),
                            ("target", JsonValue::str(target_str(p.target))),
                        ])
                    })
                    .collect(),
            );
            let payload = JsonValue::object([
                (
                    "error",
                    JsonValue::str(
                        "Multiple projects are open; pass an explicit `project_id` argument.",
                    ),
                ),
                ("open_projects", list),
            ]);
            tool_err(payload.to_json())
        }
        other => tool_err(other.to_string()),
    }
}

const fn target_str(target: OutputTarget) -> &'static str {
    match target {
        OutputTarget::Java => "java",
        OutputTarget::Kotlin => "kotlin",
    }
}

fn parse_target(raw: &str) -> Result<OutputTarget, RpcErrorObject> {
    match raw {
        "java" => Ok(OutputTarget::Java),
        "kotlin" => Ok(OutputTarget::Kotlin),
        _ => Err(invalid_params(format!(
            "invalid `target` `{raw}`: expected `java` or `kotlin`"
        ))),
    }
}

fn parse_verify_mode(raw: &str) -> Result<VerifyMode, RpcErrorObject> {
    VerifyMode::parse(raw).ok_or_else(|| {
        invalid_params(format!(
            "invalid `verify` `{raw}`: expected `off`, `report`, or `enforce`"
        ))
    })
}

fn parse_tier(val: &JsonValue) -> Result<Tier, RpcErrorObject> {
    if let Some(s) = val.as_string() {
        return match s.as_str() {
            "expression" => Ok(Tier::Expression),
            "statement" => Ok(Tier::Statement),
            "listing" => Ok(Tier::Listing),
            "bytecode" => Ok(Tier::Bytecode),
            _ => Err(invalid_params(format!(
                "invalid `tier` `{s}`: expected `expression`, `statement`, `listing`, or `bytecode`"
            ))),
        };
    }
    if let Some(n) = val.as_i64() {
        return match n {
            1 => Ok(Tier::Expression),
            2 => Ok(Tier::Statement),
            3 => Ok(Tier::Listing),
            4 => Ok(Tier::Bytecode),
            _ => Err(invalid_params(format!(
                "invalid numeric `tier` `{n}`: expected 1..=4"
            ))),
        };
    }
    Err(invalid_params(
        "argument `tier` must be a string (`expression`|`statement`|`listing`|`bytecode`) or integer 1..=4",
    ))
}

// ---------------------------------------------------------------------------
// 1. open_project
// ---------------------------------------------------------------------------

fn tool_open_project(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let path = req_str(args, "path")?;
    let mut spec = ProjectSpec::new(PathBuf::from(path));
    if let Some(t) = opt_str(args, "target")? {
        spec.target = parse_target(&t)?;
    }
    spec.plugins = opt_str_vec(args, "plugins")?;
    spec.plugin_options = opt_plugin_options(args, "plugin_options")?;
    if let Some(v) = opt_str(args, "verify")? {
        spec.verify = Some(parse_verify_mode(&v)?);
    }
    if let Some(pf) = opt_str(args, "project_file")? {
        spec.project_file = Some(PathBuf::from(pf));
    }
    match manager.open_project(spec) {
        Ok(summary) => {
            let _ = manager.schedule_plan(&summary.id);
            Ok(tool_ok(&project_summary_json(&summary)))
        }
        Err(err) => Ok(domain_error(err)),
    }
}

// ---------------------------------------------------------------------------
// 2. list_projects
// ---------------------------------------------------------------------------

fn tool_list_projects(manager: &ProjectManager) -> JsonValue {
    let projects = manager.list_projects();
    let items: Vec<JsonValue> = projects.iter().map(project_summary_json).collect();
    let payload = JsonValue::object([
        ("projects", JsonValue::Array(items)),
        ("total", json_usize(projects.len())),
    ]);
    tool_ok(&payload)
}

// ---------------------------------------------------------------------------
// 3. close_project
// ---------------------------------------------------------------------------

fn tool_close_project(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let raw_id = req_str(args, "project_id")?;
    let pid = match ProjectId::parse(&raw_id) {
        Ok(id) => id,
        Err(err) => return Ok(domain_error(err)),
    };
    match manager.close_project(&pid) {
        Ok(closed) => {
            let payload = JsonValue::object([
                ("project_id", JsonValue::str(pid.as_str())),
                ("closed", JsonValue::Bool(closed)),
            ]);
            Ok(tool_ok(&payload))
        }
        Err(err) => Ok(domain_error(err)),
    }
}

// ---------------------------------------------------------------------------
// 4. get_apk_info
// ---------------------------------------------------------------------------

fn tool_get_apk_info(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let include_archive = opt_bool(args, "include_archive_entries")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let info = match manager.apk_info(&pid, include_archive, limit, cursor.as_deref()) {
        Ok(i) => i,
        Err(err) => return Ok(domain_error(err)),
    };

    let dex_entries: Vec<JsonValue> = info
        .dex_entries
        .iter()
        .map(|d| {
            JsonValue::object([
                ("name", JsonValue::str(&d.name)),
                ("index", json_usize(d.index)),
                ("section", json_usize(d.section)),
                ("section_count", json_usize(d.section_count)),
                ("byte_len", json_usize(d.byte_len)),
                ("art_loadable", JsonValue::Bool(d.art_loadable)),
                ("crc_ok", d.crc_ok.map_or(JsonValue::Null, JsonValue::Bool)),
                ("overlaps", d.overlaps.map_or(JsonValue::Null, json_usize)),
            ])
        })
        .collect();

    let archive_items: Vec<JsonValue> = info
        .archive_entries
        .items
        .iter()
        .map(|e| {
            JsonValue::object([
                ("name", JsonValue::str(&e.name)),
                ("compressed_size", json_u64(e.compressed_size)),
                ("uncompressed_size", json_u64(e.uncompressed_size)),
                ("is_dir", JsonValue::Bool(e.is_dir)),
            ])
        })
        .collect();
    let archive_truncated = info.archive_entries.next_cursor.is_some();
    let archive_json = JsonValue::object([
        ("items", JsonValue::Array(archive_items)),
        ("total", json_usize(info.archive_entries.total)),
        ("truncated", JsonValue::Bool(archive_truncated)),
        (
            "next_cursor",
            info.archive_entries
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
    ]);

    let comp_total = info.android_components.len();
    let components: Vec<JsonValue> = info
        .android_components
        .iter()
        .take(MAX_APK_INFO_INLINE_LIST)
        .map(|c| {
            JsonValue::object([
                ("descriptor", JsonValue::str(&c.descriptor)),
                ("kind", JsonValue::str(c.kind.as_str())),
            ])
        })
        .collect();

    let native_total = info.native_methods.len();
    let native_methods: Vec<JsonValue> = info
        .native_methods
        .iter()
        .take(MAX_APK_INFO_INLINE_LIST)
        .map(|m| JsonValue::str(&m.descriptor))
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        (
            "manifest",
            info.manifest
                .as_ref()
                .map_or(JsonValue::Null, AndroidManifest::to_json),
        ),
        ("resource_count", json_usize(info.resource_count)),
        (
            "network_security_config_resource",
            info.network_security_config_resource
                .as_ref()
                .map_or(JsonValue::Null, crate::arsc::ResourceEntry::to_json),
        ),
        ("dex_entries", JsonValue::Array(dex_entries)),
        ("anomalies", JsonValue::strs(&info.anomalies)),
        ("archive_entries", archive_json),
        ("android_components", JsonValue::Array(components)),
        ("android_components_total", json_usize(comp_total)),
        (
            "android_components_truncated",
            JsonValue::Bool(comp_total > MAX_APK_INFO_INLINE_LIST),
        ),
        ("native_methods", JsonValue::Array(native_methods)),
        ("native_methods_total", json_usize(native_total)),
        (
            "native_methods_truncated",
            JsonValue::Bool(native_total > MAX_APK_INFO_INLINE_LIST),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 5. list_packages
// ---------------------------------------------------------------------------

fn tool_list_packages(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let prefix = opt_str(args, "prefix")?;
    let depth = opt_usize_min(args, "depth", 1)?;
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let paged = match manager.list_packages_with_options(
        &pid,
        prefix.as_deref(),
        depth,
        ignore_filters,
        limit,
        cursor.as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = paged
        .items
        .iter()
        .map(|pkg| {
            JsonValue::object([
                ("name", JsonValue::str(&pkg.name)),
                ("class_count", JsonValue::int(i64::from(pkg.class_count))),
                ("kotlin_count", JsonValue::int(i64::from(pkg.kotlin_count))),
                ("method_count", JsonValue::int(i64::from(pkg.method_count))),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(paged.total)),
        ("truncated", JsonValue::Bool(paged.next_cursor.is_some())),
        (
            "next_cursor",
            paged
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 6. list_classes
// ---------------------------------------------------------------------------

fn tool_list_classes(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let filter = ClassFilter {
        package: opt_str(args, "package")?,
        query: opt_str(args, "query")?,
        superclass: opt_str(args, "superclass")?,
        implements: opt_str(args, "implements")?,
        has_kotlin: opt_bool(args, "has_kotlin")?,
        is_native: opt_bool(args, "is_native")?,
    };
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let paged = match manager.list_classes_with_options(
        &pid,
        &filter,
        ignore_filters,
        limit,
        cursor.as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = paged
        .items
        .iter()
        .map(|c| {
            JsonValue::object([
                ("descriptor", JsonValue::str(&c.descriptor)),
                ("printed_name", JsonValue::str(&c.printed_name)),
                ("package", JsonValue::str(&c.package)),
                ("flags", JsonValue::str(&c.access.fmt_class().to_string())),
                ("method_count", JsonValue::int(i64::from(c.method_count))),
                ("field_count", JsonValue::int(i64::from(c.field_count))),
                ("has_kotlin", JsonValue::Bool(c.has_kotlin)),
                ("has_native", JsonValue::Bool(c.has_native)),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(paged.total)),
        ("truncated", JsonValue::Bool(paged.next_cursor.is_some())),
        (
            "next_cursor",
            paged
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 7. get_class_outline
// ---------------------------------------------------------------------------

fn tool_get_class_outline(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let class_ref = req_str(args, "class")?;
    let res = match manager.class_outline(&pid, &class_ref) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };
    let o = &res.outline;

    let fields: Vec<JsonValue> = o
        .fields
        .iter()
        .map(|f| {
            JsonValue::object([
                ("name", JsonValue::str(&f.name)),
                ("type", JsonValue::str(&f.ty_descriptor)),
                ("descriptor", JsonValue::str(&f.descriptor)),
                ("flags", JsonValue::str(&f.access.fmt_field().to_string())),
                (
                    "constant_value",
                    f.constant_value
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
                (
                    "comment",
                    res.field_comments
                        .get(&f.id)
                        .map_or(JsonValue::Null, |c| JsonValue::str(c)),
                ),
            ])
        })
        .collect();

    let methods: Vec<JsonValue> = o
        .methods
        .iter()
        .map(|m| {
            let params: Vec<JsonValue> = m
                .param_names
                .iter()
                .map(|p| p.as_deref().map_or(JsonValue::Null, JsonValue::str))
                .collect();
            JsonValue::object([
                ("name", JsonValue::str(&m.name)),
                ("descriptor", JsonValue::str(&m.descriptor)),
                ("proto", JsonValue::str(&m.proto_descriptor)),
                ("flags", JsonValue::str(&m.access.fmt_method().to_string())),
                ("has_code", JsonValue::Bool(m.has_code)),
                ("insn_units", JsonValue::int(i64::from(m.insn_units))),
                (
                    "throws",
                    JsonValue::strs(m.throws.iter().map(AsRef::as_ref)),
                ),
                ("param_names", JsonValue::Array(params)),
                (
                    "comment",
                    res.method_comments
                        .get(&m.id)
                        .map_or(JsonValue::Null, |c| JsonValue::str(c)),
                ),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("descriptor", JsonValue::str(&o.descriptor)),
        ("java_name", JsonValue::str(&o.java_name)),
        ("flags", JsonValue::str(&o.access.fmt_class().to_string())),
        (
            "superclass",
            o.superclass
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "interfaces",
            JsonValue::strs(o.interfaces.iter().map(AsRef::as_ref)),
        ),
        (
            "source_file",
            o.source_file
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("has_kotlin", JsonValue::Bool(o.has_kotlin)),
        (
            "annotations",
            JsonValue::strs(o.annotations.iter().map(AsRef::as_ref)),
        ),
        (
            "comment",
            res.class_comment
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("fields", JsonValue::Array(fields)),
        ("methods", JsonValue::Array(methods)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 8. decompile_class
// ---------------------------------------------------------------------------

fn tool_decompile_class(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let base_pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let class_ref = req_str(args, "class")?;
    let requested_target = opt_str(args, "target")?
        .map(|s| parse_target(&s))
        .transpose()?;
    let no_tidy = opt_bool(args, "no_tidy")?;
    let line_start = opt_usize_min(args, "line_start", 1)?.unwrap_or(1);
    let line_limit = opt_usize_clamped(
        args,
        "line_limit",
        DEFAULT_DECOMPILE_LINE_LIMIT,
        1,
        MAX_DECOMPILE_LINE_LIMIT,
    )?;

    let (pid, target_override) =
        match resolve_target_or_override(manager, base_pid, requested_target) {
            Ok(pair) => pair,
            Err(err_val) => return Ok(err_val),
        };

    let file = if let Some(target) = target_override {
        let cid = match manager.resolve_class(&pid, &class_ref) {
            Ok(cid) => cid,
            Err(err) => return Ok(domain_error(err)),
        };
        let overrides = BufferDecompileOverrides {
            target: Some(target),
            no_tidy,
            ..BufferDecompileOverrides::default()
        };
        match manager.decompile_with_overrides(&pid, cid, overrides, cancel) {
            Ok(reconf) => reconf.file,
            Err(err) => return Ok(domain_error(err)),
        }
    } else {
        match manager.decompile_class_with_options(&pid, &class_ref, no_tidy, false, cancel) {
            Ok(f) => f,
            Err(err) => return Ok(domain_error(err)),
        }
    };

    let lines: Vec<&str> = file.text.lines().collect();
    let total_lines = lines.len();
    let start_idx = line_start.saturating_sub(1).min(total_lines);
    let end_idx = start_idx.saturating_add(line_limit).min(total_lines);
    let slice = lines.get(start_idx..end_idx).unwrap_or(&[]);
    let truncated = end_idx < total_lines;
    let line_end = if slice.is_empty() { 0 } else { end_idx };
    let next_line_start = truncated.then_some(end_idx + 1);

    let method_tiers: Vec<JsonValue> = file
        .methods
        .iter()
        .map(|m| {
            JsonValue::object([
                ("descriptor", JsonValue::str(&m.name)),
                ("tier", JsonValue::str(m.tier.name())),
                ("tier_number", JsonValue::int(i64::from(m.tier.number()))),
                ("hollowed", JsonValue::Bool(m.hollowed)),
                (
                    "reasons",
                    JsonValue::strs(m.reasons.iter().map(AsRef::as_ref)),
                ),
            ])
        })
        .collect();

    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut unverified = 0usize;
    for v in &file.verdicts {
        match &v.verdict {
            Verdict::Accepted | Verdict::AcceptedCanonical => accepted += 1,
            Verdict::Rejected(_) => rejected += 1,
            Verdict::Unverified(_) => unverified += 1,
        }
    }
    let verifier = JsonValue::object([
        ("checked", json_usize(file.verdicts.len())),
        ("accepted", json_usize(accepted)),
        ("rejected", json_usize(rejected)),
        ("unverified", json_usize(unverified)),
    ]);

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("path", JsonValue::str(&file.rel_path)),
        (
            "language",
            JsonValue::str(if file.is_kotlin { "kotlin" } else { "java" }),
        ),
        ("line_start", json_usize(line_start)),
        ("line_end", json_usize(line_end)),
        ("total_lines", json_usize(total_lines)),
        ("truncated", JsonValue::Bool(truncated)),
        (
            "next_line_start",
            next_line_start.map_or(JsonValue::Null, json_usize),
        ),
        ("code", JsonValue::str(&slice.join("\n"))),
        ("method_tiers", JsonValue::Array(method_tiers)),
        ("verifier", verifier),
        ("fold_count", json_usize(file.folds.len())),
        ("edits_revision", json_u64(file.edits_revision)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 9. decompile_method
// ---------------------------------------------------------------------------

fn tool_decompile_method(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let base_pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let method_desc = req_str(args, "method")?;
    let requested_target = opt_str(args, "target")?
        .map(|s| parse_target(&s))
        .transpose()?;
    let no_tidy = opt_bool(args, "no_tidy")?;

    let (pid, target_override) =
        match resolve_target_or_override(manager, base_pid, requested_target) {
            Ok(pair) => pair,
            Err(err_val) => return Ok(err_val),
        };

    let res = if let Some(target) = target_override {
        let overrides = BufferDecompileOverrides {
            target: Some(target),
            no_tidy,
            ..BufferDecompileOverrides::default()
        };
        match manager.decompile_method_with_overrides(&pid, &method_desc, overrides, cancel) {
            Ok(r) => r,
            Err(err) => return Ok(domain_error(err)),
        }
    } else {
        match manager.decompile_method_with_options(&pid, &method_desc, no_tidy, false, cancel) {
            Ok(r) => r,
            Err(err) => return Ok(domain_error(err)),
        }
    };

    let range_json = res.range.map_or(JsonValue::Null, |r| {
        JsonValue::object([
            ("start_line", JsonValue::int(i64::from(r.start.line) + 1)),
            ("end_line", JsonValue::int(i64::from(r.end.line) + 1)),
        ])
    });

    let (tier, tier_number, hollowed, reasons, details) = match &res.report {
        Some(rep) => (
            JsonValue::str(rep.tier.name()),
            JsonValue::int(i64::from(rep.tier.number())),
            JsonValue::Bool(rep.hollowed),
            JsonValue::strs(rep.reasons.iter().map(AsRef::as_ref)),
            JsonValue::strs(rep.details.iter().map(AsRef::as_ref)),
        ),
        None => (
            JsonValue::Null,
            JsonValue::Null,
            JsonValue::Bool(false),
            JsonValue::Array(Vec::new()),
            JsonValue::Array(Vec::new()),
        ),
    };

    let verdict_json = res
        .verdict
        .as_ref()
        .map_or(JsonValue::Null, verdict_to_json);

    let folds: Vec<JsonValue> = res
        .folds
        .iter()
        .map(|f| {
            JsonValue::object([
                ("at", JsonValue::str(&format_code_unit(f.at))),
                ("kind", JsonValue::str(f.kind.name())),
                (
                    "value",
                    f.value
                        .as_ref()
                        .map_or(JsonValue::Null, dexrs_plugin::WireValue::to_json),
                ),
                ("root", f.root.to_json()),
                (
                    "assumption",
                    f.assumption
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    let offset_comments: Vec<JsonValue> = res
        .offset_comments
        .iter()
        .map(|(cu, text)| {
            JsonValue::object([
                ("at", JsonValue::str(&format_code_unit(*cu))),
                ("text", JsonValue::str(text)),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("descriptor", JsonValue::str(&res.descriptor)),
        ("path", JsonValue::str(&res.file.rel_path)),
        (
            "language",
            JsonValue::str(if res.file.is_kotlin { "kotlin" } else { "java" }),
        ),
        ("code", JsonValue::str(&res.code)),
        ("range", range_json),
        ("tier", tier),
        ("tier_number", tier_number),
        ("hollowed", hollowed),
        ("reasons", reasons),
        ("details", details),
        ("verdict", verdict_json),
        ("folds", JsonValue::Array(folds)),
        (
            "comment",
            res.comment
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("offset_comments", JsonValue::Array(offset_comments)),
    ]);
    Ok(tool_ok(&payload))
}

fn verdict_to_json(v: &CachedMethodVerdict) -> JsonValue {
    let checked = match v.checked {
        Checked::Printed(t) => format!("printed({})", t.name()),
        Checked::Absorbed => "absorbed".to_owned(),
        Checked::Regenerated => "regenerated".to_owned(),
    };
    let (status, detail) = match &v.verdict {
        Verdict::Accepted => ("accepted", None),
        Verdict::AcceptedCanonical => ("accepted_canonical", None),
        Verdict::Rejected(r) => (
            "rejected",
            Some(format!(
                "{} (original: {}, printed: {})",
                r.kind, r.original, r.printed
            )),
        ),
        Verdict::Unverified(u) => ("unverified", Some(u.to_string())),
    };
    JsonValue::object([
        ("checked", JsonValue::str(&checked)),
        ("status", JsonValue::str(status)),
        (
            "detail",
            detail.as_deref().map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "passes",
            JsonValue::strs(v.passes.iter().map(AsRef::as_ref)),
        ),
    ])
}

// ---------------------------------------------------------------------------
// 10. disassemble_method
// ---------------------------------------------------------------------------

fn tool_disassemble_method(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let method_desc = req_str(args, "method")?;
    let format = match opt_str(args, "format")?.as_deref() {
        None | Some("smali") => DisasmFormat::Smali,
        Some("ir") => DisasmFormat::Ir,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `format` `{other}`: expected `smali` or `ir`"
            )));
        }
    };

    let res = match manager.disassemble_method(&pid, &method_desc, format) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("descriptor", JsonValue::str(&res.descriptor)),
        (
            "format",
            JsonValue::str(match res.format {
                DisasmFormat::Smali => "smali",
                DisasmFormat::Ir => "ir",
            }),
        ),
        ("text", JsonValue::str(&res.text)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 11. search_symbols
// ---------------------------------------------------------------------------

fn tool_search_symbols(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let query = req_str(args, "query")?;
    let kind = match opt_str(args, "kind")?.as_deref() {
        None | Some("all") => SymbolKindFilter::All,
        Some("class") => SymbolKindFilter::Class,
        Some("method") => SymbolKindFilter::Method,
        Some("field") => SymbolKindFilter::Field,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `kind` `{other}`: expected `all`, `class`, `method`, or `field`"
            )));
        }
    };
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let paged = match manager.search_symbols_with_options(
        &pid,
        &query,
        kind,
        ignore_filters,
        limit,
        cursor.as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = paged
        .items
        .iter()
        .map(|m| {
            let kind_str = match m.kind {
                SymbolKind::Class => "class",
                SymbolKind::Method => "method",
                SymbolKind::Field => "field",
            };
            JsonValue::object([
                ("kind", JsonValue::str(kind_str)),
                ("name", JsonValue::str(&m.name)),
                ("printed_name", JsonValue::str(&m.printed_name)),
                ("descriptor", JsonValue::str(&m.descriptor)),
                ("container", JsonValue::str(&m.container)),
                ("rank", JsonValue::int(i64::from(m.rank))),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(paged.total)),
        ("truncated", JsonValue::Bool(paged.next_cursor.is_some())),
        (
            "next_cursor",
            paged
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 12. search_strings
// ---------------------------------------------------------------------------

fn tool_search_strings(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let query = req_str(args, "query")?;
    let mode = match opt_str(args, "match_mode")?.as_deref() {
        None | Some("contains") => StringMatchMode::Contains,
        Some("prefix") => StringMatchMode::Prefix,
        Some("exact") => StringMatchMode::Exact,
        Some("glob") => StringMatchMode::Glob,
        Some("regex") => StringMatchMode::Regex,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `match_mode` `{other}`: expected `contains`, `prefix`, `exact`, `glob`, or `regex`"
            )));
        }
    };
    let case_sensitive = opt_bool(args, "case_sensitive")?.unwrap_or(false);
    let include_decrypted = opt_bool(args, "include_decrypted")?.unwrap_or(false);
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let res = match manager.search_strings_with_options(
        &pid,
        &query,
        mode,
        case_sensitive,
        include_decrypted,
        ignore_filters,
        limit,
        cursor.as_deref(),
        cancel,
    ) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = res
        .dex_strings
        .items
        .iter()
        .map(|s| {
            let site_total = s.sites.len();
            let sites: Vec<JsonValue> = s
                .sites
                .iter()
                .take(MAX_SITES_PER_STRING)
                .map(|site| {
                    JsonValue::object([
                        ("method", JsonValue::str(&site.method_descriptor)),
                        ("at", JsonValue::str(&format_code_unit(site.at))),
                    ])
                })
                .collect();
            JsonValue::object([
                ("value", JsonValue::str(&s.value)),
                ("sites", JsonValue::Array(sites)),
                ("site_count", json_usize(site_total)),
                (
                    "sites_truncated",
                    JsonValue::Bool(site_total > MAX_SITES_PER_STRING),
                ),
            ])
        })
        .collect();

    let dec_total = res.decrypted_strings.len();
    let decrypted: Vec<JsonValue> = res
        .decrypted_strings
        .iter()
        .take(limit)
        .map(|d| {
            JsonValue::object([
                ("value", JsonValue::str(&d.value)),
                ("method", JsonValue::str(&d.method_descriptor)),
                ("at", JsonValue::str(&format_code_unit(d.at))),
                (
                    "assumption",
                    d.assumption
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    let truncated = res.dex_strings.next_cursor.is_some() || res.dex_strings.truncated;
    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(res.dex_strings.total)),
        ("truncated", JsonValue::Bool(truncated)),
        (
            "xrefs_truncated",
            JsonValue::Bool(res.dex_strings.truncated),
        ),
        (
            "next_cursor",
            res.dex_strings
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("decrypted_strings", JsonValue::Array(decrypted)),
        ("decrypted_total", json_usize(dec_total)),
        ("decrypted_truncated", JsonValue::Bool(dec_total > limit)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 13. get_xrefs
// ---------------------------------------------------------------------------

fn tool_get_xrefs(manager: &ProjectManager, args: &JsonValue) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let target = req_str(args, "target")?;
    let (direction, dir_str) = match opt_str(args, "direction")?.as_deref() {
        None | Some("to") => (XrefDirection::To, "to"),
        Some("from") => (XrefDirection::From, "from"),
        Some("both") => (XrefDirection::Both, "both"),
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `direction` `{other}`: expected `to`, `from`, or `both`"
            )));
        }
    };
    let include_overrides = opt_bool(args, "include_overrides")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let res = match manager.get_xrefs(
        &pid,
        &target,
        direction,
        include_overrides,
        limit,
        cursor.as_deref(),
    ) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    // Resolve unique `from_class` and `from_method` IDs to DEX descriptors on the fast lane.
    let mut class_descs: HashMap<ClassId, String> = HashMap::new();
    let mut method_descs: HashMap<MethodId, String> = HashMap::new();
    for entry in &res.items {
        if let Some(cid) = entry.from_class {
            if let std::collections::hash_map::Entry::Vacant(slot) = class_descs.entry(cid) {
                if let Ok(info) = manager.describe_symbol(&pid, NavTarget::Class(cid)) {
                    slot.insert(info.descriptor.to_string());
                }
            }
        }
        if let Some(mid) = entry.from_method {
            if let std::collections::hash_map::Entry::Vacant(slot) = method_descs.entry(mid) {
                if let Ok(info) = manager.describe_symbol(&pid, NavTarget::Method(mid)) {
                    slot.insert(info.descriptor.to_string());
                }
            }
        }
    }

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|x| {
            let from_class = x
                .from_class
                .and_then(|cid| class_descs.get(&cid))
                .map_or(JsonValue::Null, |d| JsonValue::str(d));
            let from_method = x
                .from_method
                .and_then(|mid| method_descs.get(&mid))
                .map_or(JsonValue::Null, |d| JsonValue::str(d));
            let at =
                x.at.map_or(JsonValue::Null, |cu| JsonValue::str(&format_code_unit(cu)));
            JsonValue::object([
                ("kind", JsonValue::str(&x.kind)),
                ("from_class", from_class),
                ("from_method", from_method),
                ("target", JsonValue::str(&x.target_descriptor)),
                ("at", at),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("target", JsonValue::str(&target)),
        ("direction", JsonValue::str(dir_str)),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(res.total)),
        (
            "truncated",
            JsonValue::Bool(res.next_cursor.is_some() || res.truncated),
        ),
        ("xrefs_truncated", JsonValue::Bool(res.truncated)),
        (
            "next_cursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 14. get_call_graph
// ---------------------------------------------------------------------------

fn tool_get_call_graph(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let method_desc = req_str(args, "method")?;
    let direction = match opt_str(args, "direction")?.as_deref() {
        None | Some("both") => CallGraphDirection::Both,
        Some("callers") => CallGraphDirection::Callers,
        Some("callees") => CallGraphDirection::Callees,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `direction` `{other}`: expected `callers`, `callees`, or `both`"
            )));
        }
    };
    let depth = opt_usize_clamped(
        args,
        "depth",
        DEFAULT_CALL_GRAPH_DEPTH,
        1,
        MAX_CALL_GRAPH_DEPTH,
    )?;
    let max_nodes = opt_usize_clamped(
        args,
        "max_nodes",
        DEFAULT_CALL_GRAPH_MAX_NODES,
        1,
        MAX_CALL_GRAPH_MAX_NODES,
    )?;

    let cg = match manager.get_call_graph(&pid, &method_desc, direction, depth, max_nodes, cancel) {
        Ok(g) => g,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut id_to_desc: HashMap<MethodId, &str> = HashMap::with_capacity(cg.nodes.len());
    for n in &cg.nodes {
        id_to_desc.insert(n.method, n.descriptor.as_ref());
    }
    let root_desc = id_to_desc
        .get(&cg.root)
        .copied()
        .unwrap_or(method_desc.as_str());

    let nodes: Vec<JsonValue> = cg
        .nodes
        .iter()
        .map(|n| {
            JsonValue::object([
                ("descriptor", JsonValue::str(&n.descriptor)),
                ("depth", json_usize(n.depth)),
            ])
        })
        .collect();

    let edges: Vec<JsonValue> = cg
        .edges
        .iter()
        .map(|e| {
            let caller = id_to_desc.get(&e.caller).copied().unwrap_or("");
            let callee = id_to_desc.get(&e.callee).copied().unwrap_or("");
            JsonValue::object([
                ("caller", JsonValue::str(caller)),
                ("callee", JsonValue::str(callee)),
                ("at", JsonValue::str(&format_code_unit(e.at))),
                ("kind", JsonValue::str(e.kind.name())),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("root", JsonValue::str(root_desc)),
        ("nodes", JsonValue::Array(nodes)),
        ("edges", JsonValue::Array(edges)),
        ("total_nodes", json_usize(cg.nodes.len())),
        ("total_edges", json_usize(cg.edges.len())),
        ("truncated", JsonValue::Bool(cg.truncated)),
        ("cancelled", JsonValue::Bool(cg.cancelled)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 15. get_type_hierarchy
// ---------------------------------------------------------------------------

fn tool_get_type_hierarchy(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let class_ref = req_str(args, "class")?;
    let direction = match opt_str(args, "direction")?.as_deref() {
        None | Some("both") => HierarchyDirection::Both,
        Some("supertypes") => HierarchyDirection::Supertypes,
        Some("subtypes") => HierarchyDirection::Subtypes,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `direction` `{other}`: expected `supertypes`, `subtypes`, or `both`"
            )));
        }
    };
    let depth = opt_usize_clamped(
        args,
        "depth",
        DEFAULT_HIERARCHY_DEPTH,
        1,
        MAX_HIERARCHY_DEPTH,
    )?;
    let max_nodes = opt_usize_clamped(
        args,
        "max_nodes",
        DEFAULT_HIERARCHY_MAX_NODES,
        1,
        MAX_HIERARCHY_MAX_NODES,
    )?;

    let res = match manager.get_type_hierarchy(&pid, &class_ref, direction, depth) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut type_descs: HashMap<TypeId, &str> = HashMap::new();
    type_descs.insert(res.root_type, res.root_descriptor.as_ref());
    for n in &res.supertypes {
        type_descs.insert(n.ty, n.descriptor.as_ref());
    }
    for n in &res.subtypes {
        type_descs.insert(n.ty, n.descriptor.as_ref());
    }

    let supertypes_total = res.supertypes.len();
    let subtypes_total = res.subtypes.len();
    let supertypes_capped = res
        .supertypes
        .get(..supertypes_total.min(max_nodes))
        .unwrap_or(&[]);
    let subtypes_capped = res
        .subtypes
        .get(..subtypes_total.min(max_nodes))
        .unwrap_or(&[]);
    let truncated = supertypes_total > max_nodes || subtypes_total > max_nodes;

    let encode_nodes = |nodes: &[crate::index::HierarchyNode]| -> JsonValue {
        JsonValue::Array(
            nodes
                .iter()
                .map(|n| {
                    let relation = match n.relation {
                        HierarchyRelation::Extends => "extends",
                        HierarchyRelation::Implements => "implements",
                    };
                    let via = type_descs
                        .get(&n.via)
                        .copied()
                        .map_or(JsonValue::Null, JsonValue::str);
                    JsonValue::object([
                        ("descriptor", JsonValue::str(&n.descriptor)),
                        ("depth", json_usize(n.depth)),
                        ("relation", JsonValue::str(relation)),
                        ("is_defined", JsonValue::Bool(n.class_id.is_some())),
                        ("via", via),
                    ])
                })
                .collect(),
        )
    };

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        (
            "root",
            JsonValue::object([
                ("descriptor", JsonValue::str(&res.root_descriptor)),
                ("is_defined", JsonValue::Bool(res.root_class.is_some())),
            ]),
        ),
        ("supertypes", encode_nodes(supertypes_capped)),
        ("subtypes", encode_nodes(subtypes_capped)),
        ("supertypes_total", json_usize(supertypes_total)),
        ("subtypes_total", json_usize(subtypes_total)),
        ("truncated", JsonValue::Bool(truncated)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 16. find_fallbacks
// ---------------------------------------------------------------------------

fn tool_find_fallbacks(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let package = opt_str(args, "package")?;
    let scope = match opt_str(args, "scope")?.as_deref() {
        None => {
            if let Some(pkg) = package {
                FallbackScope::Package(pkg)
            } else {
                FallbackScope::Cached
            }
        }
        Some("cached") => FallbackScope::Cached,
        Some("all") => FallbackScope::All,
        Some("package") => {
            let pkg = package.ok_or_else(|| {
                invalid_params("`package` argument is required when `scope` is `package`")
            })?;
            FallbackScope::Package(pkg)
        }
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `scope` `{other}`: expected `cached`, `package`, or `all`"
            )));
        }
    };
    let reason = opt_str(args, "reason")?;
    let tier = match args.get("tier") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_tier(v)?),
    };
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let res = match manager.find_fallbacks(
        &pid,
        scope,
        reason.as_deref(),
        tier,
        limit,
        cursor.as_deref(),
        cancel,
    ) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|f| {
            JsonValue::object([
                ("descriptor", JsonValue::str(&f.descriptor)),
                ("path", JsonValue::str(&f.rel_path)),
                ("tier", JsonValue::str(f.tier.name())),
                ("tier_number", JsonValue::int(i64::from(f.tier.number()))),
                ("hollowed", JsonValue::Bool(f.hollowed)),
                (
                    "reasons",
                    JsonValue::strs(f.reasons.iter().map(AsRef::as_ref)),
                ),
                (
                    "details",
                    JsonValue::strs(f.details.iter().map(AsRef::as_ref)),
                ),
                (
                    "verifier_rejected",
                    f.verifier_rejected
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("items", JsonValue::Array(items)),
        ("total", json_usize(res.total)),
        ("truncated", JsonValue::Bool(res.next_cursor.is_some())),
        (
            "next_cursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("scanned_units", json_usize(res.scanned_units)),
        ("total_units", json_usize(res.total_units)),
        ("cancelled", JsonValue::Bool(res.cancelled)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 17. rename_symbol
// ---------------------------------------------------------------------------

fn tool_rename_symbol(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let kind_raw = req_str(args, "kind")?;
    let kind = match kind_raw.as_str() {
        "class" => RenameKind::Class,
        "field" => RenameKind::Field,
        "method" => RenameKind::Method,
        "local" => RenameKind::Local,
        _ => {
            return Err(invalid_params(format!(
                "invalid `kind` `{kind_raw}`: expected `class`, `field`, `method`, or `local`"
            )));
        }
    };
    let target = req_str(args, "target")?;
    let new_name = req_str(args, "new_name")?;

    let edit = match manager.apply_rename(&pid, kind, &target, &new_name) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let affected: Vec<JsonValue> = edit
        .affected_files
        .iter()
        .map(|f| {
            JsonValue::object([
                ("rel_path", JsonValue::str(&f.rel_path)),
                ("uri", JsonValue::str(&f.uri)),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("kind", JsonValue::str(&kind_raw)),
        ("target", JsonValue::str(&target)),
        ("new_name", JsonValue::str(&new_name)),
        ("reverted", JsonValue::Bool(new_name.is_empty())),
        ("revision", json_u64(edit.revision)),
        ("changed", JsonValue::Bool(edit.changed)),
        ("affected_files", JsonValue::Array(affected)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 18. set_comment
// ---------------------------------------------------------------------------

fn tool_set_comment(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let kind_raw = req_str(args, "kind")?;
    let kind = match kind_raw.as_str() {
        "class" => CommentKind::Class,
        "field" => CommentKind::Field,
        "method" => CommentKind::Method,
        "offset" => CommentKind::Offset,
        _ => {
            return Err(invalid_params(format!(
                "invalid `kind` `{kind_raw}`: expected `class`, `field`, `method`, or `offset`"
            )));
        }
    };
    let target = req_str(args, "target")?;
    let text = req_str(args, "text")?;

    let edit = match manager.apply_comment(&pid, kind, &target, &text) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let affected: Vec<JsonValue> = edit
        .affected_files
        .iter()
        .map(|f| {
            JsonValue::object([
                ("rel_path", JsonValue::str(&f.rel_path)),
                ("uri", JsonValue::str(&f.uri)),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("kind", JsonValue::str(&kind_raw)),
        ("target", JsonValue::str(&target)),
        ("deleted", JsonValue::Bool(text.is_empty())),
        ("revision", json_u64(edit.revision)),
        ("changed", JsonValue::Bool(edit.changed)),
        ("affected_files", JsonValue::Array(affected)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 19. get_filters
// ---------------------------------------------------------------------------

fn filter_state_json(pid: &ProjectId, state: &FilterState) -> JsonValue {
    let builtin_presets: Vec<JsonValue> = BUILTIN_PRESETS
        .iter()
        .map(|preset| {
            let active = state.config.active_presets.iter().any(|id| id == preset.id);
            JsonValue::object([
                ("id", JsonValue::str(preset.id)),
                ("description", JsonValue::str(preset.description)),
                ("include", JsonValue::strs(preset.include)),
                ("exclude", JsonValue::strs(preset.exclude)),
                ("active", JsonValue::Bool(active)),
            ])
        })
        .collect();

    JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("revision", json_u64(state.revision)),
        (
            "app_package",
            state
                .app_package
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("mode", JsonValue::str(state.mode.as_str())),
        ("stats", state.stats.to_json()),
        ("config", state.config.to_json()),
        ("builtin_presets", JsonValue::Array(builtin_presets)),
    ])
}

fn tool_get_filters(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let state = match manager.get_filters(&pid) {
        Ok(s) => s,
        Err(err) => return Ok(domain_error(err)),
    };
    Ok(tool_ok(&filter_state_json(&pid, &state)))
}

// ---------------------------------------------------------------------------
// 20. set_filters
// ---------------------------------------------------------------------------

fn tool_set_filters(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let active_presets = opt_str_vec_opt(args, "active_presets")?;
    let include = opt_str_vec_opt(args, "include")?;
    let exclude = opt_str_vec_opt(args, "exclude")?;
    let toggle_preset = opt_str(args, "toggle_preset")?;
    let add_exclude_package = opt_str(args, "add_exclude_package")?;
    let exact_only = opt_bool(args, "exact_only")?.unwrap_or(false);
    let reset = opt_bool(args, "reset")?;

    let has_explicit_arrays = active_presets.is_some() || include.is_some() || exclude.is_some();

    let state = if reset == Some(true) {
        let mut cfg = match manager.get_filters(&pid) {
            Ok(s) => s.config,
            Err(err) => return Ok(domain_error(err)),
        };
        cfg.active_presets.clear();
        cfg.include.clear();
        cfg.exclude.clear();
        match manager.set_filters(&pid, cfg) {
            Ok(s) => s,
            Err(err) => return Ok(domain_error(err)),
        }
    } else if let (Some(preset_id), false, None) =
        (&toggle_preset, has_explicit_arrays, &add_exclude_package)
    {
        match manager.toggle_filter_preset(&pid, preset_id) {
            Ok((s, _active_now)) => s,
            Err(err) => return Ok(domain_error(err)),
        }
    } else if let (Some(pkg), false, None) =
        (&add_exclude_package, has_explicit_arrays, &toggle_preset)
    {
        match manager.add_exclude_package(&pid, pkg, exact_only) {
            Ok(s) => s,
            Err(err) => return Ok(domain_error(err)),
        }
    } else {
        let mut cfg = match manager.get_filters(&pid) {
            Ok(s) => s.config,
            Err(err) => return Ok(domain_error(err)),
        };
        if let Some(presets) = active_presets {
            cfg.active_presets = presets;
        }
        if let Some(inc) = include {
            cfg.include = inc;
        }
        if let Some(exc) = exclude {
            cfg.exclude = exc;
        }
        if let Some(preset_id) = toggle_preset {
            if let Err(err) = cfg.toggle_preset(&preset_id) {
                return Ok(tool_err(err.to_string()));
            }
        }
        if let Some(pkg) = add_exclude_package {
            let trimmed = pkg.trim().trim_matches('.');
            if trimmed.is_empty() {
                return Ok(tool_err("package name to exclude cannot be empty"));
            }
            cfg.add_exclude_package(trimmed, exact_only);
        }
        match manager.set_filters(&pid, cfg) {
            Ok(s) => s,
            Err(err) => return Ok(domain_error(err)),
        }
    };

    Ok(tool_ok(&filter_state_json(&pid, &state)))
}

// ---------------------------------------------------------------------------
// 21. search_constants
// ---------------------------------------------------------------------------

fn tool_search_constants(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let value = opt_i64_or_str(args, "value")?;
    let min = opt_i64_or_str(args, "min")?;
    let max = opt_i64_or_str(args, "max")?;
    let float32 = opt_f64(args, "float32")?;
    let float64 = opt_f64(args, "float64")?;
    let epsilon = opt_f64(args, "epsilon")?;
    let hex = opt_str(args, "hex")?;
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    if let Some(eps) = epsilon {
        if eps < 0.0 {
            return Err(invalid_params("argument `epsilon` must be >= 0"));
        }
    }

    let has_hex = hex.is_some();
    let has_f32 = float32.is_some();
    let has_f64 = float64.is_some();
    let has_range = min.is_some() || max.is_some();
    let has_int = value.is_some();

    let mode_count = usize::from(has_hex)
        + usize::from(has_f32)
        + usize::from(has_f64)
        + usize::from(has_range)
        + usize::from(has_int);

    if mode_count == 0 {
        return Err(invalid_params(
            "search_constants requires exactly one query mode: `value`, `min`/`max`, `float32`, `float64`, or `hex`",
        ));
    }
    if mode_count > 1 {
        return Err(invalid_params(
            "ambiguous search_constants query: specify only one of `value`, `min`/`max`, `float32`, `float64`, or `hex`",
        ));
    }
    if epsilon.is_some() && !has_f32 && !has_f64 {
        return Err(invalid_params(
            "`epsilon` is only valid with `float32` or `float64`",
        ));
    }

    let query = if let Some(raw_hex) = hex {
        match parse_hex_bytes(&raw_hex) {
            Ok(bytes) => ConstantQuery::Bytes(bytes),
            Err(msg) => return Ok(tool_err(msg)),
        }
    } else if let Some(v) = float32 {
        let f = v as f32;
        if !f.is_finite() {
            return Err(invalid_params(
                "argument `float32` overflows finite 32-bit float range",
            ));
        }
        let eps = epsilon.unwrap_or(0.0) as f32;
        if !eps.is_finite() {
            return Err(invalid_params(
                "argument `epsilon` overflows finite 32-bit float range",
            ));
        }
        ConstantQuery::Float32 {
            value: f,
            epsilon: eps,
        }
    } else if let Some(v) = float64 {
        ConstantQuery::Float64 {
            value: v,
            epsilon: epsilon.unwrap_or(0.0),
        }
    } else if has_range {
        let (Some(lo), Some(hi)) = (min, max) else {
            return Err(invalid_params(
                "integer range query requires both `min` and `max`",
            ));
        };
        if lo > hi {
            return Err(invalid_params(format!(
                "argument `min` ({lo}) must be <= `max` ({hi})"
            )));
        }
        ConstantQuery::IntRange { min: lo, max: hi }
    } else if let Some(v) = value {
        ConstantQuery::Int { value: v }
    } else {
        return Err(invalid_params("missing constant query"));
    };

    let res = match manager.search_constants(
        &pid,
        query,
        ignore_filters,
        limit,
        cursor.as_deref(),
        cancel,
    ) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|m| {
            let mut fields = vec![(
                "class_descriptor".to_owned(),
                JsonValue::str(&m.class_descriptor),
            )];
            match &m.kind {
                ConstantMatchKind::StaticField {
                    field_descriptor, ..
                } => {
                    fields.push(("kind".to_owned(), JsonValue::str("static_field")));
                    fields.push((
                        "member_descriptor".to_owned(),
                        JsonValue::str(field_descriptor),
                    ));
                }
                ConstantMatchKind::InsnConst {
                    method_descriptor,
                    at,
                    ..
                } => {
                    fields.push(("kind".to_owned(), JsonValue::str("insn_const")));
                    fields.push((
                        "member_descriptor".to_owned(),
                        JsonValue::str(method_descriptor),
                    ));
                    fields.push(("offset".to_owned(), JsonValue::str(&format_code_unit(*at))));
                }
                ConstantMatchKind::AluLiteral {
                    method_descriptor,
                    at,
                    ..
                } => {
                    fields.push(("kind".to_owned(), JsonValue::str("alu_literal")));
                    fields.push((
                        "member_descriptor".to_owned(),
                        JsonValue::str(method_descriptor),
                    ));
                    fields.push(("offset".to_owned(), JsonValue::str(&format_code_unit(*at))));
                }
                ConstantMatchKind::SwitchKey {
                    method_descriptor,
                    at,
                    ..
                } => {
                    fields.push(("kind".to_owned(), JsonValue::str("switch_key")));
                    fields.push((
                        "member_descriptor".to_owned(),
                        JsonValue::str(method_descriptor),
                    ));
                    fields.push(("offset".to_owned(), JsonValue::str(&format_code_unit(*at))));
                }
                ConstantMatchKind::ArrayData {
                    member_descriptor,
                    at,
                    byte_offset,
                    ..
                } => {
                    fields.push(("kind".to_owned(), JsonValue::str("array_data")));
                    fields.push((
                        "member_descriptor".to_owned(),
                        JsonValue::str(member_descriptor),
                    ));
                    if let Some(cu) = at {
                        fields.push(("offset".to_owned(), JsonValue::str(&format_code_unit(*cu))));
                    }
                    fields.push(("byte_offset".to_owned(), json_usize(*byte_offset)));
                }
            }
            fields.push(("value_display".to_owned(), JsonValue::str(&m.value_display)));
            JsonValue::Object(fields)
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("total", json_usize(res.total)),
        (
            "truncated",
            JsonValue::Bool(res.next_cursor.is_some() || res.truncated),
        ),
        (
            "next_cursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("items", JsonValue::Array(items)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 22. find_calls
// ---------------------------------------------------------------------------

fn tool_find_calls(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let class_pattern = opt_str(args, "class_pattern")?;
    let method_pattern = opt_str(args, "method_pattern")?;
    let proto_pattern = opt_str(args, "proto_pattern")?;
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    let has_any = [&class_pattern, &method_pattern, &proto_pattern]
        .iter()
        .any(|p| p.as_deref().is_some_and(|s| !s.trim().is_empty()));
    if !has_any {
        return Ok(tool_err(
            "find_calls requires at least one non-empty pattern: `class_pattern`, `method_pattern`, or `proto_pattern`",
        ));
    }

    let query = CallQuery {
        class_pattern,
        method_pattern,
        proto_pattern,
    };
    let res = match manager.find_calls(
        &pid,
        query,
        ignore_filters,
        limit,
        cursor.as_deref(),
        cancel,
    ) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|m| {
            JsonValue::object([
                ("caller_descriptor", JsonValue::str(&m.caller_descriptor)),
                ("callee_descriptor", JsonValue::str(&m.callee_descriptor)),
                ("offset", JsonValue::str(&format_code_unit(m.at))),
                ("invoke_kind", JsonValue::str(m.kind.name())),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("matched_targets", json_usize(res.matched_targets)),
        ("total", json_usize(res.total)),
        (
            "truncated",
            JsonValue::Bool(res.next_cursor.is_some() || res.truncated),
        ),
        (
            "next_cursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("items", JsonValue::Array(items)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 23. find_call_path
// ---------------------------------------------------------------------------

fn tool_find_call_path(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let from = req_str_or_str_vec(args, "from")?;
    let to = req_str_or_str_vec(args, "to")?;
    let max_depth = opt_usize_clamped(
        args,
        "max_depth",
        DEFAULT_CALL_PATH_DEPTH,
        0,
        MAX_CALL_PATH_DEPTH,
    )?;
    let max_visited = opt_usize_clamped(
        args,
        "max_visited",
        DEFAULT_CALL_PATH_VISITED,
        1,
        MAX_CALL_PATH_VISITED,
    )?;
    let max_paths = opt_usize_clamped(
        args,
        "max_paths",
        DEFAULT_CALL_PATH_MAX_PATHS,
        1,
        MAX_CALL_PATH_MAX_PATHS,
    )?;
    let include_overrides = opt_bool(args, "include_overrides")?.unwrap_or(false);
    let ignore_filters = opt_bool(args, "ignore_filters")?.unwrap_or(false);

    let opts = CallPathOptions {
        max_depth,
        max_visited,
        max_paths,
        include_overrides,
    };

    let res = match manager.find_call_path(&pid, &from, &to, opts, ignore_filters, cancel) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let paths: Vec<JsonValue> = res
        .paths
        .iter()
        .map(|p| {
            let steps: Vec<JsonValue> = p
                .steps
                .iter()
                .map(|s| {
                    JsonValue::object([
                        ("caller_descriptor", JsonValue::str(&s.caller_descriptor)),
                        ("callee_descriptor", JsonValue::str(&s.callee_descriptor)),
                        ("offset", JsonValue::str(&format_code_unit(s.at))),
                        ("invoke_kind", JsonValue::str(s.kind.name())),
                    ])
                })
                .collect();
            JsonValue::object([
                ("depth", json_usize(p.depth)),
                ("steps", JsonValue::Array(steps)),
            ])
        })
        .collect();

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("visited_nodes", json_usize(res.visited_nodes)),
        ("truncated", JsonValue::Bool(res.truncated)),
        ("paths", JsonValue::Array(paths)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 24. import_mappings
// ---------------------------------------------------------------------------

fn read_bounded_mapping_file(path: &str) -> Result<String, JsonValue> {
    let pre = std::fs::metadata(path)
        .map_err(|err| tool_err(format!("failed to stat mapping file `{path}`: {err}")))?;
    if !pre.is_file() {
        return Err(tool_err(format!(
            "mapping path `{path}` is not a regular file"
        )));
    }
    if pre.len() > DEFAULT_MAX_MAPPING_BYTES as u64 {
        return Err(tool_err(format!(
            "mapping file `{path}` is {} bytes (limit is {DEFAULT_MAX_MAPPING_BYTES} bytes)",
            pre.len()
        )));
    }
    let file = std::fs::File::open(path)
        .map_err(|err| tool_err(format!("failed to open mapping file `{path}`: {err}")))?;
    let post = file
        .metadata()
        .map_err(|err| tool_err(format!("failed to stat mapping file `{path}`: {err}")))?;
    if !post.is_file() {
        return Err(tool_err(format!(
            "mapping path `{path}` is not a regular file"
        )));
    }
    let mut buf = Vec::with_capacity((post.len() as usize).min(DEFAULT_MAX_MAPPING_BYTES));
    let limit = (DEFAULT_MAX_MAPPING_BYTES as u64).saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|err| tool_err(format!("failed to read mapping file `{path}`: {err}")))?;
    if buf.len() > DEFAULT_MAX_MAPPING_BYTES {
        return Err(tool_err(format!(
            "mapping file `{path}` exceeds maximum size of {DEFAULT_MAX_MAPPING_BYTES} bytes"
        )));
    }
    String::from_utf8(buf)
        .map_err(|err| tool_err(format!("mapping file `{path}` is not valid UTF-8: {err}")))
}

fn tool_import_mappings(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let path = opt_str(args, "path")?;
    let content = opt_str(args, "content")?;
    let format = match opt_str(args, "format")?.as_deref() {
        None | Some("auto") => MappingFormat::Auto,
        Some("proguard") => MappingFormat::Proguard,
        Some("tiny2" | "tiny_v2") => MappingFormat::TinyV2,
        Some("jobf") => MappingFormat::Jobf,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `format` `{other}`: expected `auto`, `proguard`, `tiny2`, or `jobf`"
            )));
        }
    };
    let overwrite = opt_bool(args, "overwrite")?.unwrap_or(false);

    let text = match (path, content) {
        (Some(p), None) => match read_bounded_mapping_file(&p) {
            Ok(t) => t,
            Err(err_val) => return Ok(err_val),
        },
        (None, Some(c)) => c,
        (Some(_), Some(_)) => {
            return Err(invalid_params(
                "import_mappings accepts either `path` or `content`, not both",
            ));
        }
        (None, None) => {
            return Err(invalid_params(
                "import_mappings requires either `path` or `content`",
            ));
        }
    };

    let opts = MappingImportOptions {
        format,
        overwrite,
        ..MappingImportOptions::default()
    };
    let outcome = match manager.import_mappings(&pid, &text, opts) {
        Ok(o) => o,
        Err(err) => return Ok(domain_error(err)),
    };

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("revision", json_u64(outcome.edit.revision)),
        ("changed", JsonValue::Bool(outcome.edit.changed)),
        (
            "affected_file_count",
            json_usize(outcome.edit.affected_files.len()),
        ),
        ("report", outcome.report.to_json()),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 25. export_mappings
// ---------------------------------------------------------------------------

fn tool_export_mappings(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let format = match opt_str(args, "format")?.as_deref() {
        None | Some("proguard") => MappingFormat::Proguard,
        Some("tiny2" | "tiny_v2") => MappingFormat::TinyV2,
        Some("jobf") => MappingFormat::Jobf,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `format` `{other}`: expected `proguard`, `tiny2`, or `jobf`"
            )));
        }
    };

    let content = match manager.export_mappings(&pid, format) {
        Ok(c) => c,
        Err(err) => return Ok(domain_error(err)),
    };

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("format", JsonValue::str(format.as_str())),
        ("content", JsonValue::str(&content)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 26. read_archive_entry
// ---------------------------------------------------------------------------

fn tool_read_archive_entry(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let entry = req_str(args, "entry")?;
    let encoding = match opt_str(args, "encoding")?.as_deref() {
        None | Some("auto") => ArchiveEntryEncoding::Auto,
        Some("utf8") => ArchiveEntryEncoding::Utf8,
        Some("hex") => ArchiveEntryEncoding::Hex,
        Some("base64") => ArchiveEntryEncoding::Base64,
        Some("axml") => ArchiveEntryEncoding::Axml,
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `encoding` `{other}`: expected `auto`, `utf8`, `hex`, `base64`, or `axml`"
            )));
        }
    };
    let max_bytes = opt_usize_clamped(
        args,
        "max_bytes",
        DEFAULT_ARCHIVE_READ_BYTES,
        1,
        MAX_ARCHIVE_READ_BYTES,
    )?;

    let res = match manager.read_archive_entry(&pid, &entry, encoding, max_bytes) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("entry", JsonValue::str(&res.entry)),
        ("encoding", JsonValue::str(res.encoding)),
        ("total_bytes", json_u64(res.total_bytes)),
        ("read_bytes", json_usize(res.read_bytes)),
        ("truncated", JsonValue::Bool(res.truncated)),
        ("content", JsonValue::str(&res.content)),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 27. get_edits
// ---------------------------------------------------------------------------

fn tool_get_edits(manager: &ProjectManager, args: &JsonValue) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let edits = match manager.get_edits(&pid) {
        Ok(e) => e,
        Err(err) => return Ok(domain_error(err)),
    };
    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("edits", edits.to_json()),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 28. resolve_resource
// ---------------------------------------------------------------------------

fn tool_resolve_resource(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };
    let raw_id = opt_i64_or_str(args, "id")?;
    let type_filter = opt_str(args, "type_filter")?;
    let query = opt_str(args, "query")?;
    let limit = opt_usize_clamped(args, "limit", DEFAULT_LIST_LIMIT, 1, MAX_LIST_LIMIT)?;
    let cursor = opt_str(args, "cursor")?;

    if let Some(raw_id) = raw_id {
        let Ok(res_id) = u32::try_from(raw_id) else {
            return Err(invalid_params(
                "`id` must be an unsigned 32-bit Android resource ID (e.g. `0x7f1304a2`)",
            ));
        };
        let entry = match manager.resolve_resource(&pid, res_id) {
            Ok(e) => e,
            Err(err) => return Ok(domain_error(err)),
        };
        let payload = JsonValue::object([
            ("project_id", JsonValue::str(pid.as_str())),
            (
                "resource",
                entry
                    .as_ref()
                    .map_or(JsonValue::Null, crate::arsc::ResourceEntry::to_json),
            ),
        ]);
        return Ok(tool_ok(&payload));
    }

    let query = query.unwrap_or_default();
    let page = match manager.search_resources(
        &pid,
        type_filter.as_deref(),
        &query,
        limit,
        cursor.as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return Ok(domain_error(err)),
    };
    let payload = JsonValue::object([
        ("project_id", JsonValue::str(pid.as_str())),
        ("total", json_usize(page.total)),
        ("truncated", JsonValue::Bool(page.next_cursor.is_some())),
        (
            "next_cursor",
            page.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        (
            "items",
            JsonValue::Array(
                page.items
                    .iter()
                    .map(crate::arsc::ResourceEntry::to_json)
                    .collect(),
            ),
        ),
    ]);
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 29. eval_method
// ---------------------------------------------------------------------------

fn resolve_eval_project_id(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<Result<ProjectId, JsonValue>, RpcErrorObject> {
    let raw_pid = opt_str(args, "project_id")?;
    let raw_proj = opt_str(args, "project")?;
    let chosen = match (raw_pid, raw_proj) {
        (Some(a), Some(b)) if a != b => {
            return Err(invalid_params(
                "specify only one of `project_id` or `project` (values conflict)",
            ));
        }
        (Some(a), _) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    let parsed = match chosen {
        Some(s) => match ProjectId::parse(&s) {
            Ok(id) => Some(id),
            Err(err) => return Ok(Err(domain_error(err))),
        },
        None => None,
    };
    match manager.resolve_default_project(parsed.as_ref()) {
        Ok(id) => Ok(Ok(id)),
        Err(err) => Ok(Err(domain_error(err))),
    }
}

fn tool_eval_method(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_eval_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };

    let method = opt_str(args, "method")?.filter(|s| !s.trim().is_empty());
    let class = opt_str(args, "class")?.filter(|s| !s.trim().is_empty());
    let name = opt_str(args, "name")?.filter(|s| !s.trim().is_empty());
    let descriptor = opt_str(args, "descriptor")?.filter(|s| !s.trim().is_empty());

    let target = match (method, class, name) {
        (Some(m), None, None) if descriptor.is_none() => EvalMethodTarget::FullDescriptor(m),
        (Some(_), _, _) => {
            return Err(invalid_params(
                "provide either full `method` descriptor OR `class` + `name` (with optional `descriptor`), not both",
            ));
        }
        (None, Some(cls), Some(n)) => EvalMethodTarget::ByClassAndName {
            class: cls,
            name: n,
            descriptor,
        },
        (None, _, _) => {
            return Err(invalid_params(
                "`eval_method` requires either `method` (full DEX descriptor `La/b;->name(desc)ret`) or both `class` and `name`",
            ));
        }
    };

    let eval_args = match args.get("args") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_args(v).map_err(invalid_params)?,
    };
    let preset = parse_eval_presets(args.get("presets")).map_err(invalid_params)?;
    let explicit_mocks = match args.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let mut mocks = preset.mocks;
    mocks.extend(explicit_mocks);
    let explicit_max_fuel = args.get("max_fuel").is_some_and(|v| !v.is_null());
    let mut max_fuel = opt_u64_clamped(args, "max_fuel", DEFAULT_EVAL_MAX_FUEL, 1, u64::MAX)?;
    if !explicit_max_fuel {
        if let Some(floor) = preset.min_fuel {
            max_fuel = max_fuel.max(floor);
        }
    }
    let max_depth =
        opt_usize_clamped(args, "max_depth", DEFAULT_EVAL_MAX_DEPTH, 1, MAX_EVAL_DEPTH)?;
    let use_jdk_helper = opt_bool(args, "use_jdk_helper")?.unwrap_or(DEFAULT_USE_JDK_HELPER);
    let explicit_trace_calls = opt_bool(args, "trace_calls")?;
    let (trace_limit, trace_limit_set) = match args.get("trace_limit") {
        None => (Some(DEFAULT_EVAL_TRACE_LIMIT), false),
        Some(v) => (parse_eval_trace_limit(v).map_err(invalid_params)?, true),
    };
    let trace_program_only = opt_bool(args, "trace_program_only")?.unwrap_or(false);
    let trace_include = parse_eval_trace_filters(args.get("trace_include"), "trace_include")
        .map_err(invalid_params)?;
    let trace_exclude = parse_eval_trace_filters(args.get("trace_exclude"), "trace_exclude")
        .map_err(invalid_params)?;
    let any_trace_opt = trace_limit_set
        || trace_program_only
        || !trace_include.is_empty()
        || !trace_exclude.is_empty();
    let trace_calls = explicit_trace_calls.unwrap_or(any_trace_opt);
    let caller = match args.get("caller") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_caller(v).map_err(invalid_params)?),
    };
    let min_sdk = match args.get("min_sdk") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_min_sdk(v).map_err(invalid_params)?),
    };
    let silent_logging = opt_bool(args, "silent_logging")?.unwrap_or(DEFAULT_SILENT_LOGGING);
    let wires = match args.get("wires") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_wires(v).map_err(invalid_params)?,
    };
    let overlays = match args.get("overlays") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_overlays(v).map_err(invalid_params)?,
    };
    let device = parse_eval_device(args.get("device"))
        .map_err(invalid_params)?
        .or(preset.default_device);
    let use_runidbg = opt_bool(args, "use_runidbg")?.unwrap_or(false);
    let runidbg_path = parse_eval_runidbg_path(args.get("runidbg_path")).map_err(invalid_params)?;
    let setup_calls = parse_eval_setup_calls(args.get("setup_calls")).map_err(invalid_params)?;
    let capture_calls =
        parse_eval_capture_calls(args.get("capture_calls")).map_err(invalid_params)?;
    let mut http_mocks = parse_eval_http_mocks(args.get("http_mocks")).map_err(invalid_params)?;
    http_mocks.extend(preset.http_mocks);
    let mut wildcard_mocks = preset.wildcard_mocks;
    wildcard_mocks
        .extend(parse_eval_wildcard_mocks(args.get("wildcard_mocks")).map_err(invalid_params)?);
    let mut vfs_seeds = preset.vfs_seeds;
    vfs_seeds.extend(parse_eval_vfs_seeds(args.get("vfs_seeds")).map_err(invalid_params)?);
    let package_override =
        parse_eval_package_override(args.get("package_override")).map_err(invalid_params)?;

    let params = EvalMethodParams {
        target,
        args: eval_args,
        mocks,
        max_fuel,
        max_depth,
        use_jdk_helper,
        trace_calls,
        caller,
        min_sdk,
        silent_logging,
        wires,
        overlays,
        device,
        use_runidbg,
        runidbg_path,
        setup_calls,
        trace_limit,
        trace_program_only,
        trace_include,
        trace_exclude,
        capture_calls,
        http_mocks,
        wildcard_mocks,
        vfs_seeds,
        package_override,
    };

    let report = match manager.eval_method_report(&pid, params, cancel) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut payload = eval_report_to_json(&report);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("project_id".to_owned(), JsonValue::str(pid.as_str())));
    }
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 30. eval_session_open
// ---------------------------------------------------------------------------

fn tool_eval_session_open(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = match resolve_eval_project_id(manager, args)? {
        Ok(id) => id,
        Err(err_val) => return Ok(err_val),
    };

    let preset = parse_eval_presets(args.get("presets")).map_err(invalid_params)?;
    let explicit_mocks = match args.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let mut mocks = preset.mocks;
    mocks.extend(explicit_mocks);
    let min_sdk = match args.get("min_sdk") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_min_sdk(v).map_err(invalid_params)?),
    };
    let silent_logging = opt_bool(args, "silent_logging")?.unwrap_or(DEFAULT_SILENT_LOGGING);
    let wires = match args.get("wires") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_wires(v).map_err(invalid_params)?,
    };
    let overlays = match args.get("overlays") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_overlays(v).map_err(invalid_params)?,
    };
    let device = parse_eval_device(args.get("device"))
        .map_err(invalid_params)?
        .or(preset.default_device);
    let use_runidbg = opt_bool(args, "use_runidbg")?.unwrap_or(false);
    let runidbg_path = parse_eval_runidbg_path(args.get("runidbg_path")).map_err(invalid_params)?;
    let setup_calls = parse_eval_setup_calls(args.get("setup_calls")).map_err(invalid_params)?;
    let capture_calls =
        parse_eval_capture_calls(args.get("capture_calls")).map_err(invalid_params)?;
    let mut http_mocks = parse_eval_http_mocks(args.get("http_mocks")).map_err(invalid_params)?;
    http_mocks.extend(preset.http_mocks);
    let mut wildcard_mocks = preset.wildcard_mocks;
    wildcard_mocks
        .extend(parse_eval_wildcard_mocks(args.get("wildcard_mocks")).map_err(invalid_params)?);
    let mut vfs_seeds = preset.vfs_seeds;
    vfs_seeds.extend(parse_eval_vfs_seeds(args.get("vfs_seeds")).map_err(invalid_params)?);
    let package_override =
        parse_eval_package_override(args.get("package_override")).map_err(invalid_params)?;

    let params = EvalSessionOpenParams {
        min_sdk,
        silent_logging,
        wires,
        overlays,
        device,
        use_runidbg,
        runidbg_path,
        setup_calls,
        capture_calls,
        http_mocks,
        mocks,
        wildcard_mocks,
        vfs_seeds,
        package_override,
    };

    let res = match manager.eval_session_open(&pid, params, cancel) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut payload = eval_session_open_to_json(&res);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("project_id".to_owned(), JsonValue::str(pid.as_str())));
    }
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 31. eval_session_call
// ---------------------------------------------------------------------------

fn tool_eval_session_call(
    manager: &ProjectManager,
    args: &JsonValue,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let session_id = req_str(args, "session_id")?;
    if session_id.trim().is_empty() {
        return Err(invalid_params("argument `session_id` must be non-empty"));
    }

    let method = opt_str(args, "method")?.filter(|s| !s.trim().is_empty());
    let class = opt_str(args, "class")?.filter(|s| !s.trim().is_empty());
    let name = opt_str(args, "name")?.filter(|s| !s.trim().is_empty());
    let descriptor = opt_str(args, "descriptor")?.filter(|s| !s.trim().is_empty());

    let target = match (method, class, name) {
        (Some(m), None, None) if descriptor.is_none() => EvalMethodTarget::FullDescriptor(m),
        (Some(_), _, _) => {
            return Err(invalid_params(
                "provide either full `method` descriptor OR `class` + `name` (with optional `descriptor`), not both",
            ));
        }
        (None, Some(cls), Some(n)) => EvalMethodTarget::ByClassAndName {
            class: cls,
            name: n,
            descriptor,
        },
        (None, _, _) => {
            return Err(invalid_params(
                "`eval_session_call` requires either `method` (full DEX descriptor `La/b;->name(desc)ret`) or both `class` and `name`",
            ));
        }
    };

    let eval_args = match args.get("args") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_args(v).map_err(invalid_params)?,
    };
    let mocks = match args.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let max_fuel = opt_u64_clamped(args, "max_fuel", DEFAULT_EVAL_MAX_FUEL, 1, u64::MAX)?;
    let max_depth =
        opt_usize_clamped(args, "max_depth", DEFAULT_EVAL_MAX_DEPTH, 1, MAX_EVAL_DEPTH)?;
    let use_jdk_helper = opt_bool(args, "use_jdk_helper")?.unwrap_or(DEFAULT_USE_JDK_HELPER);
    let explicit_trace_calls = opt_bool(args, "trace_calls")?;
    let (trace_limit, trace_limit_set) = match args.get("trace_limit") {
        None => (Some(DEFAULT_EVAL_TRACE_LIMIT), false),
        Some(v) => (parse_eval_trace_limit(v).map_err(invalid_params)?, true),
    };
    let trace_program_only = opt_bool(args, "trace_program_only")?.unwrap_or(false);
    let trace_include = parse_eval_trace_filters(args.get("trace_include"), "trace_include")
        .map_err(invalid_params)?;
    let trace_exclude = parse_eval_trace_filters(args.get("trace_exclude"), "trace_exclude")
        .map_err(invalid_params)?;
    let any_trace_opt = trace_limit_set
        || trace_program_only
        || !trace_include.is_empty()
        || !trace_exclude.is_empty();
    let trace_calls = explicit_trace_calls.unwrap_or(any_trace_opt);
    let caller = match args.get("caller") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_caller(v).map_err(invalid_params)?),
    };
    let capture_calls =
        parse_eval_capture_calls(args.get("capture_calls")).map_err(invalid_params)?;
    let http_mocks = parse_eval_http_mocks(args.get("http_mocks")).map_err(invalid_params)?;

    let params = EvalSessionCallParams {
        target,
        args: eval_args,
        mocks,
        max_fuel,
        max_depth,
        use_jdk_helper,
        trace_calls,
        caller,
        trace_limit,
        trace_program_only,
        trace_include,
        trace_exclude,
        capture_calls,
        http_mocks,
    };

    let report = match manager.eval_session_call(&session_id, params, cancel) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut payload = eval_report_to_json(&report);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("session_id".to_owned(), JsonValue::str(&session_id)));
    }
    Ok(tool_ok(&payload))
}

// ---------------------------------------------------------------------------
// 32. eval_session_close
// ---------------------------------------------------------------------------

fn tool_eval_session_close(
    manager: &ProjectManager,
    args: &JsonValue,
) -> Result<JsonValue, RpcErrorObject> {
    let session_id = req_str(args, "session_id")?;
    if session_id.trim().is_empty() {
        return Err(invalid_params("argument `session_id` must be non-empty"));
    }

    let res = match manager.eval_session_close(&session_id) {
        Ok(r) => r,
        Err(err) => return Ok(domain_error(err)),
    };

    let mut payload = eval_session_close_to_json(&res);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("session_id".to_owned(), JsonValue::str(&session_id)));
    }
    Ok(tool_ok(&payload))
}
