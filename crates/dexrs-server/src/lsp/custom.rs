//! Custom `dexrs/*` LSP extensions for Neovim and custom client parity (`docs/DAEMON.md` §4.2).

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use dexrs_ast::{MemberKey, NavTarget, SpanId, Tier};
use dexrs_decompile::{OutputTarget, REPORT_FILE};
use dexrs_json::JsonValue;
use dexrs_model::{CodeUnit, MethodId};
use dexrs_verify::Verdict;

use crate::axml::AndroidManifest;
use crate::edits::CommentKind;
use crate::eval_json::{
    DEFAULT_EVAL_TRACE_LIMIT, DEFAULT_SILENT_LOGGING, DEFAULT_USE_JDK_HELPER, eval_report_to_json,
    eval_session_close_to_json, eval_session_open_to_json, parse_eval_args, parse_eval_caller,
    parse_eval_capture_calls, parse_eval_device, parse_eval_http_mocks, parse_eval_min_sdk,
    parse_eval_mocks, parse_eval_overlays, parse_eval_package_override, parse_eval_presets,
    parse_eval_runidbg_path, parse_eval_setup_calls, parse_eval_trace_filters,
    parse_eval_trace_limit, parse_eval_vfs_seeds, parse_eval_wildcard_mocks, parse_eval_wires,
};
use crate::filter::{BUILTIN_PRESETS, PackageFilterStats, SavedPreset};
use crate::index::StringMatchMode;
use crate::index_ext::{
    CallPathOptions, CallQuery, ConstantMatchKind, ConstantQuery, MAX_CALL_PATH_DEPTH,
    MAX_CALL_PATH_MAX_PATHS, MAX_CALL_PATH_VISITED, parse_hex_bytes,
};
use crate::line_index::Position;
use crate::lsp::handlers::{
    self, collect_references_at, decompile_unit_by_class_respecting_open, find_target_ranges,
    parse_comment_kind,
};
use crate::lsp::protocol::{
    self, bool_field, f64_field, format_fold_root, format_wire_value, location_to_json,
    parse_project_spec_from_json, project_err_to_rpc, project_status_to_json,
    project_summary_to_json, range_to_json, string_field, string_field_allow_empty,
    string_list_field, usize_field, xref_entry_to_json,
};
use crate::lsp::session::{
    LspContext, invalid_params, resolve_project_id_param, resolve_uri_position,
};
use crate::mappings::{DEFAULT_MAX_MAPPING_BYTES, MappingFormat, MappingImportOptions};
use crate::project::{
    BufferDecompileOverrides, CursorTarget, DEFAULT_EVAL_MAX_DEPTH, DEFAULT_EVAL_MAX_FUEL,
    DisasmFormat, EvalMethodParams, EvalMethodTarget, EvalSessionCallParams, EvalSessionOpenParams,
    FallbackScope, FilterState, MAX_EVAL_DEPTH, ProjectId, ProjectInputKind, XrefDirection,
};
use crate::rpc::{INTERNAL_ERROR, RpcErrorObject};
use crate::uri::path_to_uri;

static EXPORT_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Project lifecycle: openProject, closeProject, reloadProject, listProjects, status
// ---------------------------------------------------------------------------

pub(crate) fn handle_open_project<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/openProject` parameters"))?;
    let spec = parse_project_spec_from_json(params)
        .ok_or_else(|| invalid_params("expected `path`, `input`, or `export`"))?;
    let summary = ctx
        .manager
        .open_project(spec)
        .map_err(|e| project_err_to_rpc(&e))?;
    let want_export_all = ctx.opts.export_all
        || ctx.settings().export_all
        || bool_field(params, &["exportAll", "export_all"]).unwrap_or(false);
    if want_export_all {
        let _ = ctx.manager.schedule_export_all(&summary.id);
    } else {
        let _ = ctx.manager.schedule_plan(&summary.id);
    }
    ctx.report_work_done("dexrs", &format!("Indexed {}", summary.name));
    Ok(project_summary_to_json(&summary))
}

pub(crate) fn handle_export_all<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let exp = ctx
        .manager
        .schedule_export_all(&pid)
        .map_err(|e| project_err_to_rpc(&e))?;
    let src_root = ctx
        .manager
        .cache()
        .project_src_dir(pid.as_str())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("srcRoot", JsonValue::str(&src_root)),
        ("running", JsonValue::Bool(exp.running)),
        ("done", JsonValue::Bool(exp.done)),
        ("exportedFiles", JsonValue::int(exp.exported_files as i64)),
        ("totalFiles", JsonValue::int(exp.total_files as i64)),
    ]))
}

pub(crate) fn handle_close_project<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let closed = ctx
        .manager
        .close_project(&pid)
        .map_err(|e| project_err_to_rpc(&e))?;
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("closed", JsonValue::Bool(closed)),
    ]))
}

pub(crate) fn handle_reload_project<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let summary = ctx
        .manager
        .reload_project(&pid)
        .map_err(|e| project_err_to_rpc(&e))?;
    let _ = ctx.manager.schedule_plan(&summary.id);
    Ok(project_summary_to_json(&summary))
}

pub(crate) fn handle_list_projects<W: Write + Send>(ctx: &Arc<LspContext<W>>) -> JsonValue {
    let projects = ctx.manager.list_projects();
    JsonValue::object([(
        "projects",
        JsonValue::Array(projects.iter().map(project_summary_to_json).collect()),
    )])
}

pub(crate) fn handle_status<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let explicit = params
        .and_then(|p| string_field(p, &["projectId", "project_id"]))
        .map(ProjectId::parse)
        .transpose()
        .map_err(|e| project_err_to_rpc(&e))?;

    if let Some(pid) = explicit {
        let st = ctx
            .manager
            .status(&pid)
            .map_err(|e| project_err_to_rpc(&e))?;
        return Ok(project_status_to_json(&st));
    }

    let projects = ctx.manager.list_projects();
    if let [only] = projects.as_slice() {
        let st = ctx
            .manager
            .status(&only.id)
            .map_err(|e| project_err_to_rpc(&e))?;
        return Ok(project_status_to_json(&st));
    }

    let statuses: Vec<JsonValue> = projects
        .iter()
        .filter_map(|p| ctx.manager.status(&p.id).ok())
        .map(|st| project_status_to_json(&st))
        .collect();
    Ok(JsonValue::object([
        ("projectCount", JsonValue::int(projects.len() as i64)),
        ("projects", JsonValue::Array(statuses)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/smali & dexrs/fromSmali
// ---------------------------------------------------------------------------

pub(crate) fn handle_smali<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/smali` parameters"))?;
    let format = match string_field(params, &["format"]).as_deref() {
        Some(f) if f.eq_ignore_ascii_case("ir") => DisasmFormat::Ir,
        _ => DisasmFormat::Smali,
    };

    if let Some((uri, pos)) = extract_cursor_uri_pos(params) {
        let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
        let pid = &cursor.file.project_id;
        let target_method = match &cursor.target {
            Some(CursorTarget::Nav { span, .. }) => match span.target {
                NavTarget::Method(m) => Some(m),
                _ => cursor.enclosing_method,
            },
            Some(CursorTarget::Member {
                member: MemberKey::Method(m),
                ..
            }) => Some(*m),
            _ => cursor.enclosing_method,
        };

        let (disasm, highlight_cu) = if let Some(mid) = target_method {
            let info = ctx
                .manager
                .describe_symbol(pid, NavTarget::Method(mid))
                .map_err(|e| project_err_to_rpc(&e))?;
            let dis = ctx
                .manager
                .disassemble_method(pid, &info.descriptor, format)
                .map_err(|e| project_err_to_rpc(&e))?;
            let cu = cursor
                .bytecode_offset
                .filter(|(m, _)| *m == mid)
                .map(|(_, at)| at);
            (dis, cu)
        } else {
            let cid = cursor.enclosing_class.unwrap_or(cursor.file.top_class);
            let info = ctx
                .manager
                .describe_symbol(pid, NavTarget::Class(cid))
                .map_err(|e| project_err_to_rpc(&e))?;
            let dis = ctx
                .manager
                .disassemble_class(pid, &info.descriptor)
                .map_err(|e| project_err_to_rpc(&e))?;
            (dis, None)
        };

        let highlight_line = highlight_cu.and_then(|cu| find_smali_offset_line(&disasm.text, cu));
        return Ok(disasm_to_json(pid, &disasm, highlight_line, highlight_cu));
    }

    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let descriptor = string_field(params, &["descriptor", "method", "class"]).ok_or_else(|| {
        invalid_params("expected cursor `(uri, line, character)` or `descriptor`")
    })?;

    let mut embedded_cu: Option<CodeUnit> = None;
    let disasm = if descriptor.contains("->") && descriptor.contains('(') {
        let clean = match descriptor.split_once('@') {
            Some((m, at_str)) => {
                embedded_cu = parse_hex_or_dec_code_unit(at_str);
                m
            }
            None => descriptor.as_str(),
        };
        ctx.manager
            .disassemble_method(&pid, clean, format)
            .map_err(|e| project_err_to_rpc(&e))?
    } else {
        let no_at = descriptor
            .split_once('@')
            .map_or(descriptor.as_str(), |(lhs, _)| lhs);
        let clean = no_at.split_once("->").map_or(no_at, |(c, _)| c);
        ctx.manager
            .disassemble_class(&pid, clean)
            .map_err(|e| project_err_to_rpc(&e))?
    };

    let cu = parse_optional_code_unit(params).or(embedded_cu);
    let highlight_line = cu.and_then(|c| find_smali_offset_line(&disasm.text, c));
    Ok(disasm_to_json(&pid, &disasm, highlight_line, cu))
}

fn disasm_to_json(
    pid: &ProjectId,
    disasm: &crate::project::DisasmResult,
    highlight_line: Option<u32>,
    bytecode_offset: Option<CodeUnit>,
) -> JsonValue {
    let fmt_str = match disasm.format {
        DisasmFormat::Smali => "smali",
        DisasmFormat::Ir => "ir",
    };
    JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("descriptor", JsonValue::str(&disasm.descriptor)),
        ("classId", JsonValue::int(i64::from(disasm.class_id.0))),
        (
            "methodId",
            disasm
                .method_id
                .map_or(JsonValue::Null, |m| JsonValue::int(i64::from(m.0))),
        ),
        ("format", JsonValue::str(fmt_str)),
        ("text", JsonValue::str(&disasm.text)),
        (
            "highlightLine",
            highlight_line.map_or(JsonValue::Null, |l| JsonValue::int(i64::from(l))),
        ),
        (
            "bytecodeOffset",
            bytecode_offset.map_or(JsonValue::Null, |cu| {
                JsonValue::str(&format!("0x{:04x}", cu.0))
            }),
        ),
    ])
}

pub(crate) fn handle_from_smali<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/fromSmali` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let smali_text = string_field(params, &["smaliText", "smali_text", "text"]);
    let smali_line = params
        .get("smaliLine")
        .or_else(|| params.get("smali_line"))
        .or_else(|| params.get("line"))
        .and_then(JsonValue::as_u64)
        .and_then(|n| usize::try_from(n).ok());

    let mut target_cu = parse_optional_code_unit(params);
    if target_cu.is_none() {
        if let (Some(text), Some(line_idx)) = (smali_text.as_deref(), smali_line) {
            target_cu = extract_code_unit_near_smali_line(text, line_idx);
        }
    }

    let descriptor = string_field(params, &["descriptor", "method", "class"])
        .ok_or_else(|| invalid_params("missing `descriptor` (method or class DEX descriptor)"))?;

    if descriptor.contains("->") && descriptor.contains('(') {
        let mid = ctx
            .manager
            .resolve_method(&pid, &descriptor)
            .map_err(|e| project_err_to_rpc(&e))?;
        let info = ctx
            .manager
            .describe_symbol(&pid, NavTarget::Method(mid))
            .map_err(|e| project_err_to_rpc(&e))?;
        let cid = info
            .declaring_class
            .ok_or_else(|| invalid_params(format!("method `{descriptor}` is external")))?;
        let file = decompile_unit_by_class_respecting_open(ctx, &pid, cid, cancel)
            .map_err(|e| project_err_to_rpc(&e))?;
        let uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);

        let range = if let Some(cu) = target_cu {
            find_expr_range_for_code_unit(&file, mid, cu)
                .unwrap_or_else(|| find_target_ranges(&file, NavTarget::Method(mid)).1)
        } else {
            find_target_ranges(&file, NavTarget::Method(mid)).1
        };

        return Ok(JsonValue::object([
            ("projectId", JsonValue::str(pid.as_str())),
            ("uri", JsonValue::str(&uri)),
            ("path", JsonValue::str(&file.abs_path.to_string_lossy())),
            ("range", range_to_json(range)),
            ("methodDescriptor", JsonValue::str(&info.descriptor)),
            (
                "bytecodeOffset",
                target_cu.map_or(JsonValue::Null, |cu| {
                    JsonValue::str(&format!("0x{:04x}", cu.0))
                }),
            ),
        ]));
    }

    // Class-level fromSmali fallback.
    let cid = ctx
        .manager
        .resolve_class(&pid, &descriptor)
        .map_err(|e| project_err_to_rpc(&e))?;
    let file = decompile_unit_by_class_respecting_open(ctx, &pid, cid, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    let (_, sel) = find_target_ranges(&file, NavTarget::Class(cid));
    let uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("uri", JsonValue::str(&uri)),
        ("path", JsonValue::str(&file.abs_path.to_string_lossy())),
        ("range", range_to_json(sel)),
        ("methodDescriptor", JsonValue::Null),
        ("bytecodeOffset", JsonValue::Null),
    ]))
}

pub(crate) fn find_smali_offset_line(smali_text: &str, cu: CodeUnit) -> Option<u32> {
    for (idx, line) in smali_text.lines().enumerate() {
        if parse_smali_comment_offset(line) == Some(cu) {
            return u32::try_from(idx).ok();
        }
    }
    None
}

fn extract_code_unit_near_smali_line(smali_text: &str, line_idx: usize) -> Option<CodeUnit> {
    let lines: Vec<&str> = smali_text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let start = line_idx.min(lines.len().saturating_sub(1));
    for i in (0..=start).rev() {
        if let Some(line) = lines.get(i) {
            if let Some(cu) = parse_smali_comment_offset(line) {
                return Some(cu);
            }
            if line.trim_start().starts_with(".method ") {
                break;
            }
        }
    }
    None
}

fn parse_smali_comment_offset(line: &str) -> Option<CodeUnit> {
    let (_, after) = line.split_once("# @")?;
    let token = after
        .split_whitespace()
        .next()?
        .trim_end_matches([',', ';', ')']);
    parse_hex_or_dec_code_unit(token)
}

fn parse_optional_code_unit(params: &JsonValue) -> Option<CodeUnit> {
    for key in ["offset", "bytecodeOffset", "bytecode_offset", "at"] {
        if let Some(v) = params.get(key) {
            if let Some(n) = v.as_u64() {
                if let Ok(u) = u32::try_from(n) {
                    return Some(CodeUnit(u));
                }
            }
            if let Some(s) = v.as_string() {
                if let Some(cu) = parse_hex_or_dec_code_unit(&s) {
                    return Some(cu);
                }
            }
        }
    }
    None
}

fn parse_hex_or_dec_code_unit(raw: &str) -> Option<CodeUnit> {
    let trimmed = raw.trim().trim_start_matches('@');
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok().map(CodeUnit)
    } else {
        trimmed.parse::<u32>().ok().map(CodeUnit)
    }
}

fn find_expr_range_for_code_unit(
    file: &crate::project::MaterializedFile,
    mid: MethodId,
    target_cu: CodeUnit,
) -> Option<crate::line_index::Range> {
    // 1. Exact match (narrowest span).
    let exact = file
        .source_map
        .spans
        .iter()
        .filter(|s| matches!(s.id, SpanId::Expr(p) if p.method == mid && p.at == target_cu))
        .min_by_key(|s| s.end.saturating_sub(s.start));
    if let Some(sp) = exact {
        return Some(file.line_index.range_to_lsp(sp.start, sp.end));
    }
    // 2. Nearest code unit in the same method.
    let nearest = file
        .source_map
        .spans
        .iter()
        .filter_map(|s| match s.id {
            SpanId::Expr(p) if p.method == mid => {
                let dist = p.at.0.abs_diff(target_cu.0);
                Some((dist, s.end.saturating_sub(s.start), s))
            }
            _ => None,
        })
        .min_by_key(|&(dist, len, _)| (dist, len))
        .map(|(_, _, s)| s);
    nearest.map(|sp| file.line_index.range_to_lsp(sp.start, sp.end))
}

// ---------------------------------------------------------------------------
// dexrs/references (paginated) & dexrs/referencesSupers
// ---------------------------------------------------------------------------

pub(crate) fn handle_references<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    force_supers: bool,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/references` parameters"))?;
    let include_overrides = force_supers
        || bool_field(
            params,
            &[
                "includeSupers",
                "include_supers",
                "includeOverrides",
                "include_overrides",
            ],
        )
        .unwrap_or(false);
    let include_decl =
        bool_field(params, &["includeDeclaration", "include_declaration"]).unwrap_or(true);
    let limit = usize_field(params, &["limit"]).unwrap_or(50).clamp(1, 500);
    let cursor_str = string_field(params, &["cursor"]);

    // Mode 1: cursor-based `(uri/file, line, character)` -> returns paginated LSP Locations.
    if let Some((uri, pos)) = extract_cursor_uri_pos(params) {
        let collected =
            collect_references_at(ctx, &uri, pos, include_decl, include_overrides, cancel)?;
        let offset = cursor_str
            .as_deref()
            .and_then(|c| c.parse::<usize>().ok())
            .unwrap_or(0);
        let total = collected.locations.len();
        let end = offset.saturating_add(limit).min(total);
        let slice = collected.locations.get(offset..end).unwrap_or(&[]);
        let next_cursor = if end < total {
            Some(end.to_string())
        } else {
            None
        };
        let items: Vec<JsonValue> = slice.iter().map(|(u, r)| location_to_json(u, *r)).collect();
        return Ok(JsonValue::object([
            ("items", JsonValue::Array(items)),
            ("total", JsonValue::int(total as i64)),
            (
                "nextCursor",
                next_cursor
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
            ("truncated", JsonValue::Bool(collected.truncated)),
        ]));
    }

    // Mode 2: descriptor-based Level-1 xrefs (`target` / `descriptor`).
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let target = string_field(params, &["target", "descriptor"])
        .ok_or_else(|| invalid_params("expected cursor `(uri, line, character)` or `target`"))?;
    let direction = match string_field(params, &["direction"]).as_deref() {
        Some(d) if d.eq_ignore_ascii_case("from") => XrefDirection::From,
        Some(d) if d.eq_ignore_ascii_case("both") => XrefDirection::Both,
        _ => XrefDirection::To,
    };
    let xref_res = ctx
        .manager
        .get_xrefs(
            &pid,
            &target,
            direction,
            include_overrides,
            limit,
            cursor_str.as_deref(),
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    Ok(JsonValue::object([
        (
            "items",
            JsonValue::Array(xref_res.items.iter().map(xref_entry_to_json).collect()),
        ),
        ("total", JsonValue::int(xref_res.total as i64)),
        (
            "nextCursor",
            xref_res
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("truncated", JsonValue::Bool(xref_res.truncated)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/fallbacks
// ---------------------------------------------------------------------------

pub(crate) fn handle_fallbacks<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let explicit_scope = params.and_then(|p| string_field(p, &["scope"]));
    let reason = params.and_then(|p| string_field(p, &["reason"]));
    let tier = params.and_then(|p| p.get("tier")).and_then(|v| {
        if let Some(n) = v.as_u64() {
            match n {
                1 => Some(Tier::Expression),
                2 => Some(Tier::Statement),
                3 => Some(Tier::Listing),
                4 => Some(Tier::Bytecode),
                _ => None,
            }
        } else if let Some(s) = v.as_string() {
            match s.to_ascii_lowercase().as_str() {
                "1" | "t1" | "expression" => Some(Tier::Expression),
                "2" | "t2" | "statement" => Some(Tier::Statement),
                "3" | "t3" | "listing" => Some(Tier::Listing),
                "4" | "t4" | "bytecode" => Some(Tier::Bytecode),
                _ => None,
            }
        } else {
            None
        }
    });
    let limit = params
        .and_then(|p| usize_field(p, &["limit"]))
        .unwrap_or(50)
        .clamp(1, 500);
    let cursor = params.and_then(|p| string_field(p, &["cursor"]));

    // Default `dexrs/fallbacks` (when `scope` is omitted) honors an export directory's
    // precomputed `report.json` when present (`docs/DAEMON.md` §4.2).
    if explicit_scope.is_none() {
        if let Ok(st) = ctx.manager.status(&pid) {
            if matches!(st.summary.input_kind, ProjectInputKind::ExportDir { .. }) {
                let report_path = st.summary.input_path.join(REPORT_FILE);
                if let Some(json_out) = try_fallbacks_from_export_report(
                    ctx,
                    &pid,
                    &report_path,
                    reason.as_deref(),
                    tier,
                    limit,
                    cursor.as_deref(),
                ) {
                    return Ok(json_out);
                }
            }
        }
    }

    let scope_str = explicit_scope.unwrap_or_else(|| "cached".to_owned());
    let scope = match scope_str.to_ascii_lowercase().as_str() {
        "all" => FallbackScope::All,
        "package" => {
            let pkg = params
                .and_then(|p| string_field(p, &["package"]))
                .unwrap_or_default();
            FallbackScope::Package(pkg)
        }
        _ => FallbackScope::Cached,
    };

    let res = ctx
        .manager
        .find_fallbacks(
            &pid,
            scope,
            reason.as_deref(),
            tier,
            limit,
            cursor.as_deref(),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|entry| {
            JsonValue::object([
                ("relPath", JsonValue::str(&entry.rel_path)),
                ("methodId", JsonValue::int(i64::from(entry.method_id.0))),
                ("classId", JsonValue::int(i64::from(entry.class_id.0))),
                ("descriptor", JsonValue::str(&entry.descriptor)),
                ("tier", JsonValue::int(i64::from(entry.tier.number()))),
                ("tierName", JsonValue::str(entry.tier.name())),
                ("hollowed", JsonValue::Bool(entry.hollowed)),
                ("reasons", JsonValue::strs(&entry.reasons)),
                ("details", JsonValue::strs(&entry.details)),
                (
                    "verifierRejected",
                    entry
                        .verifier_rejected
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("items", JsonValue::Array(items)),
        ("total", JsonValue::int(res.total as i64)),
        (
            "nextCursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("scannedUnits", JsonValue::int(res.scanned_units as i64)),
        ("totalUnits", JsonValue::int(res.total_units as i64)),
        ("cancelled", JsonValue::Bool(res.cancelled)),
    ]))
}

fn try_fallbacks_from_export_report<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    report_path: &std::path::Path,
    reason_filter: Option<&str>,
    tier_filter: Option<Tier>,
    limit: usize,
    cursor: Option<&str>,
) -> Option<JsonValue> {
    let raw = fs::read_to_string(report_path).ok()?;
    let root = JsonValue::parse(&raw).ok()?;
    let total_units = root
        .get("units")
        .and_then(JsonValue::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let fallbacks = root.get("fallbacks")?.items();

    let mut matched: Vec<JsonValue> = Vec::new();
    for entry in fallbacks {
        let Some(desc) = entry.get("method").and_then(JsonValue::as_string) else {
            continue;
        };
        let tier_num = entry.get("tier").and_then(JsonValue::as_u64).unwrap_or(3);
        let entry_tier = match tier_num {
            1 => Tier::Expression,
            2 => Tier::Statement,
            4 => Tier::Bytecode,
            _ => Tier::Listing,
        };
        if let Some(tf) = tier_filter {
            if entry_tier != tf {
                continue;
            }
        }
        let reasons: Vec<String> = entry
            .get("reasons")
            .map(|v| v.items().iter().filter_map(JsonValue::as_string).collect())
            .unwrap_or_default();
        if let Some(rf) = reason_filter {
            if !reasons.iter().any(|r| r.contains(rf)) {
                continue;
            }
        }
        let details: Vec<String> = entry
            .get("details")
            .map(|v| v.items().iter().filter_map(JsonValue::as_string).collect())
            .unwrap_or_default();

        let method_id = ctx.manager.resolve_method(pid, &desc).ok();
        let class_id = method_id.and_then(|mid| {
            ctx.manager
                .describe_symbol(pid, NavTarget::Method(mid))
                .ok()
                .and_then(|info| info.declaring_class)
        });

        matched.push(JsonValue::object([
            ("relPath", JsonValue::str("")),
            (
                "methodId",
                JsonValue::int(i64::from(method_id.map_or(0, |m| m.0))),
            ),
            (
                "classId",
                JsonValue::int(i64::from(class_id.map_or(0, |c| c.0))),
            ),
            ("descriptor", JsonValue::str(&desc)),
            ("tier", JsonValue::int(i64::from(entry_tier.number()))),
            ("tierName", JsonValue::str(entry_tier.name())),
            ("hollowed", JsonValue::Bool(false)),
            ("reasons", JsonValue::strs(&reasons)),
            ("details", JsonValue::strs(&details)),
            ("verifierRejected", JsonValue::Null),
        ]));
    }

    let total = matched.len();
    let offset = cursor
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(0)
        .min(total);
    let end = offset.saturating_add(limit).min(total);
    let next_cursor = if end < total {
        Some(end.to_string())
    } else {
        None
    };
    let page: Vec<JsonValue> = matched
        .into_iter()
        .skip(offset)
        .take(end - offset)
        .collect();

    Some(JsonValue::object([
        ("items", JsonValue::Array(page)),
        ("total", JsonValue::int(total as i64)),
        (
            "nextCursor",
            next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("scannedUnits", JsonValue::int(total_units as i64)),
        ("totalUnits", JsonValue::int(total_units as i64)),
        ("cancelled", JsonValue::Bool(false)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/setComment
// ---------------------------------------------------------------------------

pub(crate) fn handle_set_comment<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/setComment` parameters"))?;
    let text = string_field_allow_empty(params, &["text", "comment"]).unwrap_or_default();

    let (pid, kind, target): (ProjectId, CommentKind, String) =
        if let (Some(kind_str), Some(target_str)) = (
            string_field(params, &["kind"]),
            string_field(params, &["target", "descriptor"]),
        ) {
            let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
            (pid, parse_comment_kind(&kind_str)?, target_str)
        } else if let Some((uri, pos)) = extract_cursor_uri_pos(params) {
            let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
            let pid = cursor.file.project_id.clone();
            let explicit_kind = string_field(params, &["kind"]);
            if explicit_kind.as_deref() == Some("offset")
                || (explicit_kind.is_none() && cursor.bytecode_offset.is_some())
            {
                if let Some((mid, cu)) = cursor.bytecode_offset {
                    let info = ctx
                        .manager
                        .describe_symbol(&pid, NavTarget::Method(mid))
                        .map_err(|e| project_err_to_rpc(&e))?;
                    (
                        pid,
                        CommentKind::Offset,
                        format!("{}@0x{:04x}", info.descriptor, cu.0),
                    )
                } else {
                    return Err(invalid_params("no bytecode offset under cursor"));
                }
            } else {
                match cursor.target {
                    Some(CursorTarget::Nav {
                        span, descriptor, ..
                    }) => {
                        let k = match span.target {
                            NavTarget::Class(_) | NavTarget::Type(_) => CommentKind::Class,
                            NavTarget::Field(_) => CommentKind::Field,
                            NavTarget::Method(_) => CommentKind::Method,
                        };
                        (pid, k, descriptor.to_string())
                    }
                    Some(CursorTarget::Member {
                        member, descriptor, ..
                    }) => {
                        let k = match member {
                            MemberKey::Class(_) => CommentKind::Class,
                            MemberKey::Field(_) => CommentKind::Field,
                            MemberKey::Method(_) => CommentKind::Method,
                        };
                        (pid, k, descriptor.to_string())
                    }
                    _ => return Err(invalid_params("no commentable symbol under cursor")),
                }
            }
        } else {
            return Err(invalid_params(
                "expected `(kind, target)` or cursor `(uri, line, character)`",
            ));
        };

    let open_snapshot = ctx.open_docs_snapshot();
    let edit_res = ctx
        .manager
        .apply_comment(&pid, kind, &target, &text)
        .map_err(|e| project_err_to_rpc(&e))?;
    let (_, affected_uris) = ctx
        .finalize_edit_refresh(
            &pid,
            &edit_res,
            &open_snapshot,
            Some("Update dexrs comment"),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let kind_name = match kind {
        CommentKind::Class => "class",
        CommentKind::Field => "field",
        CommentKind::Method => "method",
        CommentKind::Offset => "offset",
    };

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("revision", JsonValue::int(edit_res.revision as i64)),
        ("changed", JsonValue::Bool(edit_res.changed)),
        ("kind", JsonValue::str(kind_name)),
        ("target", JsonValue::str(&target)),
        ("affectedUris", JsonValue::strs(&affected_uris)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/searchStrings
// ---------------------------------------------------------------------------

pub(crate) fn handle_search_strings<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/searchStrings` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let query = string_field_allow_empty(params, &["query"]).unwrap_or_default();
    let match_mode = match string_field(params, &["matchMode", "match_mode"]).as_deref() {
        Some(m) if m.eq_ignore_ascii_case("prefix") => StringMatchMode::Prefix,
        Some(m) if m.eq_ignore_ascii_case("exact") => StringMatchMode::Exact,
        Some(m) if m.eq_ignore_ascii_case("glob") => StringMatchMode::Glob,
        Some(m) if m.eq_ignore_ascii_case("regex") => StringMatchMode::Regex,
        _ => StringMatchMode::Contains,
    };
    let case_sensitive = bool_field(params, &["caseSensitive", "case_sensitive"]).unwrap_or(false);
    let include_decrypted =
        bool_field(params, &["includeDecrypted", "include_decrypted"]).unwrap_or(false);
    let ignore_filters = bool_field(params, &["ignoreFilters", "ignore_filters"]).unwrap_or(false);
    let limit = usize_field(params, &["limit"]).unwrap_or(50).clamp(1, 500);
    let cursor = string_field(params, &["cursor"]);

    let res = ctx
        .manager
        .search_strings_with_options(
            &pid,
            &query,
            match_mode,
            case_sensitive,
            include_decrypted,
            ignore_filters,
            limit,
            cursor.as_deref(),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let dex_items: Vec<JsonValue> = res
        .dex_strings
        .items
        .iter()
        .map(|m| {
            let sites: Vec<JsonValue> = m
                .sites
                .iter()
                .map(|s| {
                    JsonValue::object([
                        ("methodId", JsonValue::int(i64::from(s.method.0))),
                        ("methodDescriptor", JsonValue::str(&s.method_descriptor)),
                        ("at", JsonValue::str(&format!("0x{:04x}", s.at.0))),
                    ])
                })
                .collect();
            JsonValue::object([
                ("stringId", JsonValue::int(i64::from(m.string_id.0))),
                ("value", JsonValue::str(&m.value)),
                ("sites", JsonValue::Array(sites)),
            ])
        })
        .collect();

    let decrypted_items: Vec<JsonValue> = res
        .decrypted_strings
        .iter()
        .map(|d| {
            JsonValue::object([
                ("value", JsonValue::str(&d.value)),
                ("methodId", JsonValue::int(i64::from(d.method.0))),
                ("methodDescriptor", JsonValue::str(&d.method_descriptor)),
                ("at", JsonValue::str(&format!("0x{:04x}", d.at.0))),
                (
                    "assumption",
                    d.assumption
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        (
            "dexStrings",
            JsonValue::object([
                ("items", JsonValue::Array(dex_items)),
                ("total", JsonValue::int(res.dex_strings.total as i64)),
                (
                    "nextCursor",
                    res.dex_strings
                        .next_cursor
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
                ("truncated", JsonValue::Bool(res.dex_strings.truncated)),
            ]),
        ),
        ("decryptedStrings", JsonValue::Array(decrypted_items)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/outline
// ---------------------------------------------------------------------------

pub(crate) fn handle_outline<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/outline` parameters"))?;

    let (pid, class_ref) = if let Some(cls) = string_field(params, &["class", "descriptor"]) {
        let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
        (pid, cls)
    } else if let Some(uri) = extract_doc_uri(params) {
        let file = ctx
            .manager
            .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
            .map_err(|e| project_err_to_rpc(&e))?;
        let pid = file.project_id.clone();
        let info = ctx
            .manager
            .describe_symbol(&pid, NavTarget::Class(file.top_class))
            .map_err(|e| project_err_to_rpc(&e))?;
        (pid, info.descriptor.to_string())
    } else {
        return Err(invalid_params("expected `class`, `descriptor`, or `uri`"));
    };

    let res = ctx
        .manager
        .class_outline(&pid, &class_ref)
        .map_err(|e| project_err_to_rpc(&e))?;
    let o = &res.outline;

    let fields: Vec<JsonValue> = o
        .fields
        .iter()
        .map(|f| {
            JsonValue::object([
                ("id", JsonValue::int(i64::from(f.id.0))),
                ("name", JsonValue::str(&f.name)),
                ("typeDescriptor", JsonValue::str(&f.ty_descriptor)),
                ("descriptor", JsonValue::str(&f.descriptor)),
                ("accessFlags", JsonValue::int(i64::from(f.access.bits()))),
                (
                    "constantValue",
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
            JsonValue::object([
                ("id", JsonValue::int(i64::from(m.id.0))),
                ("name", JsonValue::str(&m.name)),
                ("descriptor", JsonValue::str(&m.descriptor)),
                ("protoDescriptor", JsonValue::str(&m.proto_descriptor)),
                ("accessFlags", JsonValue::int(i64::from(m.access.bits()))),
                ("hasCode", JsonValue::Bool(m.has_code)),
                ("insnUnits", JsonValue::int(i64::from(m.insn_units))),
                ("throws", JsonValue::strs(&m.throws)),
                (
                    "comment",
                    res.method_comments
                        .get(&m.id)
                        .map_or(JsonValue::Null, |c| JsonValue::str(c)),
                ),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("classId", JsonValue::int(i64::from(o.class_id.0))),
        ("descriptor", JsonValue::str(&o.descriptor)),
        ("javaName", JsonValue::str(&o.java_name)),
        ("accessFlags", JsonValue::int(i64::from(o.access.bits()))),
        (
            "superclass",
            o.superclass
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("interfaces", JsonValue::strs(&o.interfaces)),
        (
            "sourceFile",
            o.source_file
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("hasKotlin", JsonValue::Bool(o.has_kotlin)),
        ("annotations", JsonValue::strs(&o.annotations)),
        (
            "comment",
            res.class_comment
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("fields", JsonValue::Array(fields)),
        ("methods", JsonValue::Array(methods)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/info (cursor symbol info OR project APK/DEX overview)
// ---------------------------------------------------------------------------

pub(crate) fn handle_info<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    if let Some(p) = params {
        if let Some((uri, pos)) = extract_cursor_uri_pos(p) {
            return handle_cursor_info(ctx, &uri, pos, cancel);
        }
    }

    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let include_archive = params
        .and_then(|p| bool_field(p, &["includeArchiveEntries", "include_archive_entries"]))
        .unwrap_or(false);
    let limit = params
        .and_then(|p| usize_field(p, &["limit"]))
        .unwrap_or(100)
        .clamp(1, 1000);
    let cursor = params.and_then(|p| string_field(p, &["cursor"]));

    let info = ctx
        .manager
        .apk_info(&pid, include_archive, limit, cursor.as_deref())
        .map_err(|e| project_err_to_rpc(&e))?;

    let dex_entries: Vec<JsonValue> = info
        .dex_entries
        .iter()
        .map(|d| {
            JsonValue::object([
                ("name", JsonValue::str(&d.name)),
                ("index", JsonValue::int(d.index as i64)),
                ("byteLen", JsonValue::int(d.byte_len as i64)),
                ("artLoadable", JsonValue::Bool(d.art_loadable)),
            ])
        })
        .collect();

    let archive_entries: Vec<JsonValue> = info
        .archive_entries
        .items
        .iter()
        .map(|a| {
            JsonValue::object([
                ("name", JsonValue::str(&a.name)),
                ("compressedSize", JsonValue::int(a.compressed_size as i64)),
                (
                    "uncompressedSize",
                    JsonValue::int(a.uncompressed_size as i64),
                ),
                ("isDir", JsonValue::Bool(a.is_dir)),
            ])
        })
        .collect();

    let components: Vec<JsonValue> = info
        .android_components
        .iter()
        .map(|c| {
            JsonValue::object([
                ("classId", JsonValue::int(i64::from(c.class_id.0))),
                ("descriptor", JsonValue::str(&c.descriptor)),
                ("kind", JsonValue::str(c.kind.as_str())),
            ])
        })
        .collect();

    let natives: Vec<JsonValue> = info
        .native_methods
        .iter()
        .map(|n| {
            JsonValue::object([
                ("methodId", JsonValue::int(i64::from(n.method_id.0))),
                ("classId", JsonValue::int(i64::from(n.class_id.0))),
                ("descriptor", JsonValue::str(&n.descriptor)),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("dexEntries", JsonValue::Array(dex_entries)),
        ("anomalies", JsonValue::strs(&info.anomalies)),
        (
            "archiveEntries",
            JsonValue::object([
                ("items", JsonValue::Array(archive_entries)),
                ("total", JsonValue::int(info.archive_entries.total as i64)),
                (
                    "nextCursor",
                    info.archive_entries
                        .next_cursor
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ]),
        ),
        ("androidComponents", JsonValue::Array(components)),
        ("nativeMethods", JsonValue::Array(natives)),
        ("resourceCount", JsonValue::int(info.resource_count as i64)),
        (
            "networkSecurityConfigResource",
            info.network_security_config_resource
                .as_ref()
                .map_or(JsonValue::Null, crate::arsc::ResourceEntry::to_json),
        ),
        (
            "manifest",
            info.manifest
                .as_ref()
                .map_or(JsonValue::Null, AndroidManifest::to_json),
        ),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/manifest
// ---------------------------------------------------------------------------

pub(crate) fn handle_manifest<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let info = ctx
        .manager
        .apk_info(&pid, false, 1, None)
        .map_err(|e| project_err_to_rpc(&e))?;
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("resourceCount", JsonValue::int(info.resource_count as i64)),
        (
            "networkSecurityConfigResource",
            info.network_security_config_resource
                .as_ref()
                .map_or(JsonValue::Null, crate::arsc::ResourceEntry::to_json),
        ),
        (
            "manifest",
            info.manifest
                .as_ref()
                .map_or(JsonValue::Null, AndroidManifest::to_json),
        ),
    ]))
}

pub(crate) fn handle_resolve_resource<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/resolveResource` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let raw_id = params
        .get("id")
        .filter(|v| !v.is_null())
        .ok_or_else(|| invalid_params("missing required `id` (integer or hex string)"))?;
    let parsed = parse_i64_or_hex(raw_id, "id")?;
    let res_id = u32::try_from(parsed)
        .map_err(|_| invalid_params("`id` must be an unsigned 32-bit resource ID"))?;
    let entry = ctx
        .manager
        .resolve_resource(&pid, res_id)
        .map_err(|e| project_err_to_rpc(&e))?;
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        (
            "resource",
            entry
                .as_ref()
                .map_or(JsonValue::Null, crate::arsc::ResourceEntry::to_json),
        ),
    ]))
}

pub(crate) fn handle_search_resources<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let type_filter = params.and_then(|p| string_field(p, &["type", "typeFilter", "type_filter"]));
    let query = params
        .and_then(|p| string_field_allow_empty(p, &["query"]))
        .unwrap_or_default();
    let limit = params
        .and_then(|p| usize_field(p, &["limit"]))
        .unwrap_or(100)
        .clamp(1, 500);
    let cursor = params.and_then(|p| string_field(p, &["cursor"]));

    let page = ctx
        .manager
        .search_resources(
            &pid,
            type_filter.as_deref(),
            &query,
            limit,
            cursor.as_deref(),
        )
        .map_err(|e| project_err_to_rpc(&e))?;
    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("total", JsonValue::int(page.total as i64)),
        (
            "nextCursor",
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
    ]))
}

// ---------------------------------------------------------------------------
// Package tree & package filters (listPackages, getFilters, setFilters,
// togglePreset, addExcludePackage)
// ---------------------------------------------------------------------------

fn filter_stats_to_json(stats: &PackageFilterStats) -> JsonValue {
    JsonValue::object([
        ("totalClasses", JsonValue::int(stats.total_classes as i64)),
        (
            "allowedClasses",
            JsonValue::int(stats.allowed_classes as i64),
        ),
        ("hiddenClasses", JsonValue::int(stats.hidden_classes as i64)),
        ("totalPackages", JsonValue::int(stats.total_packages as i64)),
        (
            "allowedPackages",
            JsonValue::int(stats.allowed_packages as i64),
        ),
        (
            "hiddenPackages",
            JsonValue::int(stats.hidden_packages as i64),
        ),
    ])
}

fn filter_state_to_json(
    pid: &ProjectId,
    state: &FilterState,
    toggled_active: Option<bool>,
) -> JsonValue {
    let saved_presets: Vec<(String, JsonValue)> = state
        .config
        .saved_presets
        .iter()
        .map(|(id, preset)| (id.clone(), preset.to_json()))
        .collect();

    let history: Vec<JsonValue> = state
        .config
        .history
        .iter()
        .map(|h| {
            JsonValue::object([
                ("include", JsonValue::strs(&h.include)),
                ("exclude", JsonValue::strs(&h.exclude)),
                ("activePresets", JsonValue::strs(&h.active_presets)),
            ])
        })
        .collect();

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

    let mut members: Vec<(String, JsonValue)> = Vec::with_capacity(8);
    if let Some(active) = toggled_active {
        members.push(("active".to_owned(), JsonValue::Bool(active)));
    }
    members.push(("projectId".to_owned(), JsonValue::str(pid.as_str())));
    members.push(("revision".to_owned(), JsonValue::int(state.revision as i64)));
    members.push((
        "appPackage".to_owned(),
        state
            .app_package
            .as_deref()
            .map_or(JsonValue::Null, JsonValue::str),
    ));
    members.push(("mode".to_owned(), JsonValue::str(state.mode.as_str())));
    members.push(("stats".to_owned(), filter_stats_to_json(&state.stats)));
    members.push((
        "config".to_owned(),
        JsonValue::object([
            (
                "activePresets",
                JsonValue::strs(&state.config.active_presets),
            ),
            ("include", JsonValue::strs(&state.config.include)),
            ("exclude", JsonValue::strs(&state.config.exclude)),
            ("savedPresets", JsonValue::Object(saved_presets)),
            ("history", JsonValue::Array(history)),
        ]),
    ));
    members.push((
        "builtinPresets".to_owned(),
        JsonValue::Array(builtin_presets),
    ));
    JsonValue::Object(members)
}

pub(crate) fn handle_list_packages<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let prefix = params.and_then(|p| string_field(p, &["prefix"]));
    let depth = params.and_then(|p| usize_field(p, &["depth"]));
    let include_excluded = params
        .and_then(|p| bool_field(p, &["includeExcluded", "include_excluded"]))
        .unwrap_or(true);
    let limit = params
        .and_then(|p| usize_field(p, &["limit"]))
        .unwrap_or(500)
        .clamp(1, 5000);
    let cursor = params.and_then(|p| string_field(p, &["cursor"]));

    let res = ctx
        .manager
        .list_packages_tree(
            &pid,
            prefix.as_deref(),
            depth,
            include_excluded,
            limit,
            cursor.as_deref(),
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let packages: Vec<JsonValue> = res
        .page
        .items
        .iter()
        .map(|entry| {
            JsonValue::object([
                ("name", JsonValue::str(&entry.name)),
                ("classCount", JsonValue::int(i64::from(entry.class_count))),
                (
                    "visibleClassCount",
                    JsonValue::int(i64::from(entry.visible_class_count)),
                ),
                ("kotlinCount", JsonValue::int(i64::from(entry.kotlin_count))),
                ("methodCount", JsonValue::int(i64::from(entry.method_count))),
                ("excluded", JsonValue::Bool(entry.excluded)),
                (
                    "partiallyExcluded",
                    JsonValue::Bool(entry.partially_excluded),
                ),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("mode", JsonValue::str(res.mode.as_str())),
        ("stats", filter_stats_to_json(&res.stats)),
        ("total", JsonValue::int(res.page.total as i64)),
        (
            "nextCursor",
            res.page
                .next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("packages", JsonValue::Array(packages)),
    ]))
}

pub(crate) fn handle_get_filters<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let state = ctx
        .manager
        .get_filters(&pid)
        .map_err(|e| project_err_to_rpc(&e))?;
    Ok(filter_state_to_json(&pid, &state, None))
}

pub(crate) fn handle_set_filters<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/setFilters` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let current = ctx
        .manager
        .get_filters(&pid)
        .map_err(|e| project_err_to_rpc(&e))?;
    let mut cfg = current.config;

    if bool_field(params, &["reset"]).unwrap_or(false) {
        cfg.active_presets.clear();
        cfg.include.clear();
        cfg.exclude.clear();
    } else {
        if let Some(presets) = string_list_field(params, &["activePresets", "active_presets"])? {
            cfg.active_presets = presets;
        }
        if let Some(include) = string_list_field(params, &["include"])? {
            cfg.include = include;
        }
        if let Some(exclude) = string_list_field(params, &["exclude"])? {
            cfg.exclude = exclude;
        }
        if let Some(saved_val) = params
            .get("savedPresets")
            .or_else(|| params.get("saved_presets"))
        {
            if !saved_val.is_null() {
                if !matches!(saved_val, JsonValue::Object(_)) {
                    return Err(invalid_params("`savedPresets` must be a JSON object"));
                }
                let mut parsed = BTreeMap::new();
                for (id, val) in saved_val.members() {
                    let preset = SavedPreset::from_json(val)
                        .map_err(|e| invalid_params(format!("invalid saved preset `{id}`: {e}")))?;
                    parsed.insert(id.clone(), preset);
                }
                cfg.saved_presets = parsed;
            }
        }
    }

    let updated = ctx
        .manager
        .set_filters(&pid, cfg)
        .map_err(|e| project_err_to_rpc(&e))?;
    ctx.notify_filter_changed(&pid, updated.revision);
    Ok(filter_state_to_json(&pid, &updated, None))
}

pub(crate) fn handle_toggle_preset<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/togglePreset` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let preset_id = string_field(params, &["presetId", "preset_id", "preset"])
        .ok_or_else(|| invalid_params("missing `presetId` or `preset`"))?;
    let (state, active) = ctx
        .manager
        .toggle_filter_preset(&pid, &preset_id)
        .map_err(|e| project_err_to_rpc(&e))?;
    ctx.notify_filter_changed(&pid, state.revision);
    Ok(filter_state_to_json(&pid, &state, Some(active)))
}

pub(crate) fn handle_add_exclude_package<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/addExcludePackage` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let pkg =
        string_field(params, &["package"]).ok_or_else(|| invalid_params("missing `package`"))?;
    let exact_only = bool_field(params, &["exactOnly", "exact_only"]).unwrap_or(false);
    let state = ctx
        .manager
        .add_exclude_package(&pid, &pkg, exact_only)
        .map_err(|e| project_err_to_rpc(&e))?;
    ctx.notify_filter_changed(&pid, state.revision);
    Ok(filter_state_to_json(&pid, &state, None))
}

// ---------------------------------------------------------------------------
// dexrs/ir (SSA IR disassembly)
// ---------------------------------------------------------------------------

pub(crate) fn handle_ir<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/ir` parameters"))?;

    if let Some((uri, pos)) = extract_cursor_uri_pos(params) {
        let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
        let pid = &cursor.file.project_id;
        let hovered_method = match &cursor.target {
            Some(CursorTarget::Nav { span, .. }) => match span.target {
                NavTarget::Method(m) => Some(m),
                _ => None,
            },
            Some(CursorTarget::Member {
                member: MemberKey::Method(m),
                ..
            }) => Some(*m),
            _ => None,
        };

        // Prefer a hovered method only if it is defined in the DEX program; when hovering an
        // external/framework callee inside a defined method, fall back to `enclosing_method`.
        let (mid, info) = if let Some(hm) = hovered_method {
            let hinfo = ctx
                .manager
                .describe_symbol(pid, NavTarget::Method(hm))
                .map_err(|e| project_err_to_rpc(&e))?;
            if hinfo.is_defined {
                (hm, hinfo)
            } else if let Some(enc) = cursor.enclosing_method {
                let einfo = ctx
                    .manager
                    .describe_symbol(pid, NavTarget::Method(enc))
                    .map_err(|e| project_err_to_rpc(&e))?;
                (enc, einfo)
            } else {
                (hm, hinfo)
            }
        } else if let Some(enc) = cursor.enclosing_method {
            let einfo = ctx
                .manager
                .describe_symbol(pid, NavTarget::Method(enc))
                .map_err(|e| project_err_to_rpc(&e))?;
            (enc, einfo)
        } else {
            return Err(invalid_params(
                "cursor is not inside a method; specify `method` descriptor for `dexrs/ir`",
            ));
        };
        let dis = ctx
            .manager
            .disassemble_method(pid, &info.descriptor, DisasmFormat::Ir)
            .map_err(|e| project_err_to_rpc(&e))?;
        let highlight_cu = cursor
            .bytecode_offset
            .filter(|(m, _)| *m == mid)
            .map(|(_, at)| at);
        let highlight_line = highlight_cu.and_then(|cu| find_ir_offset_line(&dis.text, cu));
        return Ok(ir_disasm_to_json(pid, &dis, highlight_line, highlight_cu));
    }

    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let descriptor = string_field(params, &["descriptor", "method", "class"]).ok_or_else(|| {
        invalid_params("expected cursor `(textDocument, position)` or `method` descriptor")
    })?;

    let mut embedded_cu: Option<CodeUnit> = None;
    let clean = match descriptor.split_once('@') {
        Some((lhs, at_str)) => {
            embedded_cu = parse_hex_or_dec_code_unit(at_str);
            lhs
        }
        None => descriptor.as_str(),
    };
    if !clean.contains("->") || !clean.contains('(') {
        return Err(invalid_params(
            "`dexrs/ir` requires a method descriptor (e.g. `Lcom/example/Foo;->bar()V`)",
        ));
    }
    let dis = ctx
        .manager
        .disassemble_method(&pid, clean, DisasmFormat::Ir)
        .map_err(|e| project_err_to_rpc(&e))?;
    let cu = parse_optional_code_unit(params).or(embedded_cu);
    let highlight_line = cu.and_then(|c| find_ir_offset_line(&dis.text, c));
    Ok(ir_disasm_to_json(&pid, &dis, highlight_line, cu))
}

/// Finds the 0-based line index of SSA IR instruction offset `cu`.
///
/// Matches `@0004` (`dexrs_ir::print` / `Display for CodeUnit`), `@0x0004`, `@0x4`, and
/// `# @0x0004` with a strict non-hex-digit trailing boundary so `@0x1` never matches `@0x10`.
fn find_ir_offset_line(ir_text: &str, cu: CodeUnit) -> Option<u32> {
    for (idx, line) in ir_text.lines().enumerate() {
        if parse_smali_comment_offset(line) == Some(cu) || line_contains_ir_offset(line, cu) {
            return u32::try_from(idx).ok();
        }
    }
    None
}

fn line_contains_ir_offset(line: &str, target: CodeUnit) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'@') {
            let mut j = i + 1;
            if bytes
                .get(j..j + 2)
                .is_some_and(|p| p == b"0x" || p == b"0X")
            {
                j += 2;
            }
            let hex_start = j;
            while bytes.get(j).is_some_and(u8::is_ascii_hexdigit) {
                j += 1;
            }
            if j > hex_start {
                if let Some(hex_str) = line.get(hex_start..j) {
                    if u32::from_str_radix(hex_str, 16).ok() == Some(target.0) {
                        return true;
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

fn ir_disasm_to_json(
    pid: &ProjectId,
    disasm: &crate::project::DisasmResult,
    highlight_line: Option<u32>,
    bytecode_offset: Option<CodeUnit>,
) -> JsonValue {
    let offset_json = bytecode_offset.map_or(JsonValue::Null, |cu| {
        JsonValue::str(&format!("0x{:04x}", cu.0))
    });
    JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("descriptor", JsonValue::str(&disasm.descriptor)),
        ("classId", JsonValue::int(i64::from(disasm.class_id.0))),
        (
            "methodId",
            disasm
                .method_id
                .map_or(JsonValue::Null, |m| JsonValue::int(i64::from(m.0))),
        ),
        ("format", JsonValue::str("ir")),
        ("text", JsonValue::str(&disasm.text)),
        (
            "highlightLine",
            highlight_line.map_or(JsonValue::Null, |l| JsonValue::int(i64::from(l))),
        ),
        ("bytecodeOffset", offset_json.clone()),
        ("highlightOffset", offset_json),
    ])
}

// ---------------------------------------------------------------------------
// dexrs/reconfigureBuffer (temporary per-buffer decompilation overrides)
// ---------------------------------------------------------------------------

pub(crate) fn handle_reconfigure_buffer<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/reconfigureBuffer` parameters"))?;

    let target_override = match string_field(params, &["target"]) {
        Some(t) if t.eq_ignore_ascii_case("java") => Some(OutputTarget::Java),
        Some(t) if t.eq_ignore_ascii_case("kotlin") => Some(OutputTarget::Kotlin),
        Some(other) => {
            return Err(invalid_params(format!(
                "invalid `target` `{other}` (expected `java` or `kotlin`)"
            )));
        }
        None => None,
    };
    let no_tidy = bool_field(params, &["noTidy", "no_tidy"]);
    let rename_short = bool_field(params, &["renameShort", "rename_short"]);
    let compose_plain = bool_field(params, &["composePlain", "compose_plain"]);

    let overrides = BufferDecompileOverrides {
        target: target_override,
        no_tidy,
        rename_short,
        compose_plain,
    };

    let (pid, class_id) = if let Some(uri) = extract_doc_uri(params) {
        let base_file = ctx
            .manager
            .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
            .map_err(|e| project_err_to_rpc(&e))?;
        (base_file.project_id.clone(), base_file.top_class)
    } else if let Some(cls) = string_field(params, &["class", "descriptor"]) {
        let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
        let cid = ctx
            .manager
            .resolve_class(&pid, &cls)
            .map_err(|e| project_err_to_rpc(&e))?;
        (pid, cid)
    } else {
        return Err(invalid_params(
            "expected `textDocument.uri`, `uri`, or `class` for `dexrs/reconfigureBuffer`",
        ));
    };

    let reconf = ctx
        .manager
        .decompile_with_overrides(&pid, class_id, overrides, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    let file = &reconf.file;
    let target_str = match reconf.target {
        OutputTarget::Java => "java",
        OutputTarget::Kotlin => "kotlin",
    };
    let uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("uri", JsonValue::str(&uri)),
        ("relPath", JsonValue::str(&file.rel_path)),
        ("isKotlin", JsonValue::Bool(file.is_kotlin)),
        ("target", JsonValue::str(target_str)),
        ("noTidy", JsonValue::Bool(reconf.no_tidy)),
        ("renameShort", JsonValue::Bool(reconf.rename_short)),
        ("composePlain", JsonValue::Bool(reconf.compose_plain)),
        ("text", JsonValue::str(&file.text)),
        ("editsRevision", JsonValue::int(file.edits_revision as i64)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/importMappings & dexrs/exportMappings
// ---------------------------------------------------------------------------

pub(crate) fn handle_import_mappings<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/importMappings` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;

    let format = match string_field(params, &["format"]) {
        Some(f) => MappingFormat::parse_str(&f).ok_or_else(|| {
            invalid_params(format!(
                "invalid mapping format `{f}` (expected `auto`, `proguard`, `tiny2`, or `jobf`)"
            ))
        })?,
        None => MappingFormat::Auto,
    };
    let overwrite = bool_field(params, &["overwrite"]).unwrap_or(false);
    let skip_invalid = bool_field(params, &["skipInvalid", "skip_invalid"]).unwrap_or(true);

    let text = if let Some(inline) = string_field_allow_empty(params, &["content"]) {
        if inline.len() > DEFAULT_MAX_MAPPING_BYTES {
            return Err(invalid_params(format!(
                "mapping content is {} bytes (limit is {DEFAULT_MAX_MAPPING_BYTES} bytes)",
                inline.len()
            )));
        }
        inline
    } else if let Some(path_str) = string_field(params, &["path"]) {
        read_bounded_utf8_file(Path::new(&path_str), DEFAULT_MAX_MAPPING_BYTES)?
    } else {
        return Err(invalid_params(
            "expected `path` or `content` for `dexrs/importMappings`",
        ));
    };

    let open_snapshot = ctx.open_docs_snapshot();
    let opts = MappingImportOptions {
        format,
        overwrite,
        skip_invalid,
        max_bytes: DEFAULT_MAX_MAPPING_BYTES,
    };
    let outcome = ctx
        .manager
        .import_mappings(&pid, &text, opts)
        .map_err(|e| project_err_to_rpc(&e))?;

    let (_, _affected_uris) = ctx
        .finalize_edit_refresh(
            &pid,
            &outcome.edit,
            &open_snapshot,
            Some("Import dexrs mappings"),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let affected_files: Vec<&str> = outcome
        .edit
        .affected_files
        .iter()
        .map(|af| af.rel_path.as_str())
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("revision", JsonValue::int(outcome.edit.revision as i64)),
        ("changed", JsonValue::Bool(outcome.edit.changed)),
        ("report", outcome.report.to_json()),
        ("affectedFiles", JsonValue::strs(affected_files)),
    ]))
}

pub(crate) fn handle_export_mappings<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let pid = resolve_project_id_param(&ctx.manager, params)?;
    let format = match params.and_then(|p| string_field(p, &["format"])) {
        Some(f) => match MappingFormat::parse_str(&f) {
            Some(MappingFormat::Auto) | None => {
                return Err(invalid_params(format!(
                    "invalid export mapping format `{f}` (expected `proguard`, `tiny2`, or `jobf`)"
                )));
            }
            Some(fmt) => fmt,
        },
        None => MappingFormat::Proguard,
    };

    let content = ctx
        .manager
        .export_mappings(&pid, format)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut members = vec![
        ("projectId".to_owned(), JsonValue::str(pid.as_str())),
        ("format".to_owned(), JsonValue::str(format.as_str())),
        ("content".to_owned(), JsonValue::str(&content)),
    ];

    if let Some(out_path) = params.and_then(|p| string_field(p, &["path"])) {
        atomic_write_text(Path::new(&out_path), &content)?;
        members.push(("writtenPath".to_owned(), JsonValue::str(&out_path)));
    }

    Ok(JsonValue::Object(members))
}

fn read_bounded_utf8_file(path: &Path, max_bytes: usize) -> Result<String, RpcErrorObject> {
    let pre = fs::metadata(path)
        .map_err(|e| invalid_params(format!("failed to stat `{}`: {e}", path.display())))?;
    if !pre.is_file() {
        return Err(invalid_params(format!(
            "`{}` is not a regular file",
            path.display()
        )));
    }
    if pre.len() > max_bytes as u64 {
        return Err(invalid_params(format!(
            "file `{}` is {} bytes (limit is {max_bytes} bytes)",
            path.display(),
            pre.len()
        )));
    }
    let file = File::open(path)
        .map_err(|e| invalid_params(format!("failed to open `{}`: {e}", path.display())))?;
    let post = file
        .metadata()
        .map_err(|e| invalid_params(format!("failed to stat `{}`: {e}", path.display())))?;
    if !post.is_file() {
        return Err(invalid_params(format!(
            "`{}` is not a regular file",
            path.display()
        )));
    }
    let limit = (max_bytes as u64).saturating_add(1);
    let mut buf = Vec::with_capacity((post.len() as usize).min(max_bytes));
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| invalid_params(format!("failed to read `{}`: {e}", path.display())))?;
    if buf.len() > max_bytes {
        return Err(invalid_params(format!(
            "file `{}` exceeds {max_bytes}-byte limit",
            path.display()
        )));
    }
    String::from_utf8(buf)
        .map_err(|e| invalid_params(format!("file `{}` is not valid UTF-8: {e}", path.display())))
}

fn atomic_write_text(path: &Path, content: &str) -> Result<(), RpcErrorObject> {
    let Some(file_name_os) = path.file_name() else {
        return Err(invalid_params(format!(
            "export path `{}` must include a file name",
            path.display()
        )));
    };
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(invalid_params(format!(
                "refusing to overwrite symlink or non-regular file `{}`",
                path.display()
            )));
        }
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                RpcErrorObject::new(
                    INTERNAL_ERROR,
                    format!("failed to create directory `{}`: {e}", parent.display()),
                )
            })?;
        }
    }
    let file_name = file_name_os.to_string_lossy();
    let mut attempts = 0u32;
    let (tmp_path, mut tmp_file) = loop {
        let seq = EXPORT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(".{file_name}.dexrs-tmp-{}-{seq}", std::process::id());
        let candidate = path.with_file_name(tmp_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => break (candidate, f),
            Err(e) if e.kind() == ErrorKind::AlreadyExists && attempts < 16 => {
                attempts += 1;
            }
            Err(e) => {
                return Err(RpcErrorObject::new(
                    INTERNAL_ERROR,
                    format!("failed to create temp file `{}`: {e}", candidate.display()),
                ));
            }
        }
    };
    if let Err(e) = tmp_file
        .write_all(content.as_bytes())
        .and_then(|()| tmp_file.sync_all())
    {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(RpcErrorObject::new(
            INTERNAL_ERROR,
            format!("failed to write `{}`: {e}", tmp_path.display()),
        ));
    }
    drop(tmp_file);
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(RpcErrorObject::new(
            INTERNAL_ERROR,
            format!("failed to replace `{}`: {e}", path.display()),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Extended Level-1 RE queries: searchConstants, findCalls, findCallPath
// ---------------------------------------------------------------------------

pub(crate) fn handle_search_constants<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/searchConstants` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;

    let query = parse_constant_query(params)?;
    let ignore_filters = bool_field(params, &["ignoreFilters", "ignore_filters"]).unwrap_or(false);
    let limit = usize_field(params, &["limit"])
        .unwrap_or(100)
        .clamp(1, 1000);
    let cursor = string_field(params, &["cursor"]);

    let res = ctx
        .manager
        .search_constants(
            &pid,
            query,
            ignore_filters,
            limit,
            cursor.as_deref(),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|m| {
            let (kind_str, member_desc, offset_json, byte_offset_json) = match &m.kind {
                ConstantMatchKind::StaticField {
                    field_descriptor, ..
                } => (
                    "static_field",
                    field_descriptor.as_ref(),
                    JsonValue::Null,
                    JsonValue::Null,
                ),
                ConstantMatchKind::InsnConst {
                    method_descriptor,
                    at,
                    ..
                } => (
                    "insn_const",
                    method_descriptor.as_ref(),
                    JsonValue::str(&format!("0x{:04x}", at.0)),
                    JsonValue::Null,
                ),
                ConstantMatchKind::AluLiteral {
                    method_descriptor,
                    at,
                    ..
                } => (
                    "alu_literal",
                    method_descriptor.as_ref(),
                    JsonValue::str(&format!("0x{:04x}", at.0)),
                    JsonValue::Null,
                ),
                ConstantMatchKind::SwitchKey {
                    method_descriptor,
                    at,
                    ..
                } => (
                    "switch_key",
                    method_descriptor.as_ref(),
                    JsonValue::str(&format!("0x{:04x}", at.0)),
                    JsonValue::Null,
                ),
                ConstantMatchKind::ArrayData {
                    member_descriptor,
                    at,
                    byte_offset,
                    ..
                } => (
                    "array_data",
                    member_descriptor.as_ref(),
                    at.map_or(JsonValue::Null, |cu| {
                        JsonValue::str(&format!("0x{:04x}", cu.0))
                    }),
                    JsonValue::int(*byte_offset as i64),
                ),
            };
            JsonValue::object([
                ("classDescriptor", JsonValue::str(&m.class_descriptor)),
                ("kind", JsonValue::str(kind_str)),
                ("memberDescriptor", JsonValue::str(member_desc)),
                ("offset", offset_json),
                ("byteOffset", byte_offset_json),
                ("valueDisplay", JsonValue::str(&m.value_display)),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("total", JsonValue::int(res.total as i64)),
        ("truncated", JsonValue::Bool(res.truncated)),
        (
            "nextCursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("items", JsonValue::Array(items)),
    ]))
}

fn parse_optional_nonneg_finite_f64(
    params: &JsonValue,
    field: &str,
) -> Result<f64, RpcErrorObject> {
    match params.get(field) {
        None | Some(JsonValue::Null) => Ok(0.0),
        Some(_) => {
            let v = f64_field(params, &[field])
                .ok_or_else(|| invalid_params(format!("`{field}` must be a finite number >= 0")))?;
            if v < 0.0 || !v.is_finite() {
                return Err(invalid_params(format!(
                    "`{field}` must be a finite number >= 0"
                )));
            }
            Ok(v)
        }
    }
}

fn parse_constant_query(params: &JsonValue) -> Result<ConstantQuery, RpcErrorObject> {
    let has_hex = params.get("hex").is_some_and(|v| !v.is_null());
    let has_f32 = params.get("float32").is_some_and(|v| !v.is_null());
    let has_f64 = params.get("float64").is_some_and(|v| !v.is_null());
    let min_val = params.get("min").filter(|v| !v.is_null());
    let max_val = params.get("max").filter(|v| !v.is_null());
    let has_range = min_val.is_some() || max_val.is_some();
    let has_value = params.get("value").is_some_and(|v| !v.is_null());

    let mode_count = usize::from(has_hex)
        + usize::from(has_f32)
        + usize::from(has_f64)
        + usize::from(has_range)
        + usize::from(has_value);
    if mode_count == 0 {
        return Err(invalid_params(
            "expected one of `value`, `min`+`max`, `float32`, `float64`, or `hex`",
        ));
    }
    if mode_count > 1 {
        return Err(invalid_params(
            "specify exactly one constant query mode (`value`, `min`+`max`, `float32`, `float64`, or `hex`)",
        ));
    }

    if has_hex {
        let hex_str = string_field(params, &["hex"])
            .ok_or_else(|| invalid_params("`hex` must be a non-empty hex string"))?;
        let bytes = parse_hex_bytes(&hex_str).map_err(invalid_params)?;
        return Ok(ConstantQuery::Bytes(bytes));
    }
    if has_f32 {
        let v = f64_field(params, &["float32"])
            .ok_or_else(|| invalid_params("`float32` must be a finite number"))?;
        let eps = parse_optional_nonneg_finite_f64(params, "epsilon")?;
        let v32 = v as f32;
        let eps32 = eps as f32;
        if !v32.is_finite() {
            return Err(invalid_params("`float32` overflows finite f32 range"));
        }
        if !eps32.is_finite() {
            return Err(invalid_params("`epsilon` overflows finite f32 range"));
        }
        return Ok(ConstantQuery::Float32 {
            value: v32,
            epsilon: eps32,
        });
    }
    if has_f64 {
        let v = f64_field(params, &["float64"])
            .ok_or_else(|| invalid_params("`float64` must be a finite number"))?;
        let eps = parse_optional_nonneg_finite_f64(params, "epsilon")?;
        return Ok(ConstantQuery::Float64 {
            value: v,
            epsilon: eps,
        });
    }
    if has_range {
        match (min_val, max_val) {
            (Some(lo), Some(hi)) => {
                let min = parse_i64_or_hex(lo, "min")?;
                let max = parse_i64_or_hex(hi, "max")?;
                if min > max {
                    return Err(invalid_params("`min` must be <= `max`"));
                }
                return Ok(ConstantQuery::IntRange { min, max });
            }
            _ => {
                return Err(invalid_params(
                    "both `min` and `max` must be provided for integer range search",
                ));
            }
        }
    }
    let val = params
        .get("value")
        .filter(|v| !v.is_null())
        .ok_or_else(|| invalid_params("missing `value`"))?;
    let parsed = parse_i64_or_hex(val, "value")?;
    Ok(ConstantQuery::Int { value: parsed })
}

fn parse_i64_or_hex(val: &JsonValue, field: &str) -> Result<i64, RpcErrorObject> {
    match val {
        JsonValue::Number(n) => {
            if let Ok(v) = n.parse::<i64>() {
                return Ok(v);
            }
            if let Ok(u) = n.parse::<u64>() {
                return Ok(u as i64);
            }
            Err(invalid_params(format!("invalid integer `{field}`: `{n}`")))
        }
        JsonValue::String(_) => {
            let raw = val
                .as_string()
                .ok_or_else(|| invalid_params(format!("invalid `{field}`")))?;
            let trimmed = raw.trim();
            let (neg, rest) = match trimmed.strip_prefix('-') {
                Some(r) => (true, r.trim()),
                None => (false, trimmed.strip_prefix('+').map_or(trimmed, str::trim)),
            };
            if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
                let mag = u64::from_str_radix(hex, 16)
                    .map_err(|_| invalid_params(format!("invalid hex `{field}`: `{raw}`")))?;
                if neg {
                    if mag > (i64::MAX as u64).saturating_add(1) {
                        return Err(invalid_params(format!(
                            "hex integer `{field}` out of i64 range: `{raw}`"
                        )));
                    }
                    Ok(mag.wrapping_neg() as i64)
                } else {
                    Ok(mag as i64)
                }
            } else if let Ok(v) = trimmed.parse::<i64>() {
                Ok(v)
            } else if !neg {
                trimmed
                    .parse::<u64>()
                    .map(|u| u as i64)
                    .map_err(|_| invalid_params(format!("invalid integer `{field}`: `{raw}`")))
            } else {
                Err(invalid_params(format!(
                    "invalid integer `{field}`: `{raw}`"
                )))
            }
        }
        _ => Err(invalid_params(format!(
            "`{field}` must be an integer or hex string"
        ))),
    }
}

pub(crate) fn handle_find_calls<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/findCalls` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let query = CallQuery {
        class_pattern: string_field(params, &["classPattern", "class_pattern"]),
        method_pattern: string_field(params, &["methodPattern", "method_pattern"]),
        proto_pattern: string_field(params, &["protoPattern", "proto_pattern"]),
    };
    if query
        .class_pattern
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
        && query
            .method_pattern
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        && query
            .proto_pattern
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err(invalid_params(
            "at least one non-empty pattern (`classPattern`, `methodPattern`, or `protoPattern`) is required",
        ));
    }
    let ignore_filters = bool_field(params, &["ignoreFilters", "ignore_filters"]).unwrap_or(false);
    let limit = usize_field(params, &["limit"])
        .unwrap_or(100)
        .clamp(1, 1000);
    let cursor = string_field(params, &["cursor"]);

    let res = ctx
        .manager
        .find_calls(
            &pid,
            query,
            ignore_filters,
            limit,
            cursor.as_deref(),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let items: Vec<JsonValue> = res
        .items
        .iter()
        .map(|site| {
            JsonValue::object([
                ("callerDescriptor", JsonValue::str(&site.caller_descriptor)),
                ("calleeDescriptor", JsonValue::str(&site.callee_descriptor)),
                ("offset", JsonValue::str(&format!("0x{:04x}", site.at.0))),
                ("invokeKind", JsonValue::str(site.kind.name())),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("matchedTargets", JsonValue::int(res.matched_targets as i64)),
        ("total", JsonValue::int(res.total as i64)),
        ("truncated", JsonValue::Bool(res.truncated)),
        (
            "nextCursor",
            res.next_cursor
                .as_deref()
                .map_or(JsonValue::Null, JsonValue::str),
        ),
        ("items", JsonValue::Array(items)),
    ]))
}

pub(crate) fn handle_find_call_path<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/findCallPath` parameters"))?;
    let pid = resolve_project_id_param(&ctx.manager, Some(params))?;
    let from = parse_string_or_string_array(params, "from")?;
    let to = parse_string_or_string_array(params, "to")?;

    let mut opts = CallPathOptions::default();
    if let Some(d) = usize_field(params, &["maxDepth", "max_depth"]) {
        opts.max_depth = d.min(MAX_CALL_PATH_DEPTH);
    }
    if let Some(v) = usize_field(params, &["maxVisited", "max_visited"]) {
        opts.max_visited = v.clamp(1, MAX_CALL_PATH_VISITED);
    }
    if let Some(p) = usize_field(params, &["maxPaths", "max_paths"]) {
        opts.max_paths = p.clamp(1, MAX_CALL_PATH_MAX_PATHS);
    }
    opts.include_overrides =
        bool_field(params, &["includeOverrides", "include_overrides"]).unwrap_or(false);
    let ignore_filters = bool_field(params, &["ignoreFilters", "ignore_filters"]).unwrap_or(false);

    let res = ctx
        .manager
        .find_call_path(&pid, &from, &to, opts, ignore_filters, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    let paths: Vec<JsonValue> = res
        .paths
        .iter()
        .map(|path| {
            let steps: Vec<JsonValue> = path
                .steps
                .iter()
                .map(|st| {
                    JsonValue::object([
                        ("callerDescriptor", JsonValue::str(&st.caller_descriptor)),
                        ("calleeDescriptor", JsonValue::str(&st.callee_descriptor)),
                        ("offset", JsonValue::str(&format!("0x{:04x}", st.at.0))),
                        ("invokeKind", JsonValue::str(st.kind.name())),
                    ])
                })
                .collect();
            JsonValue::object([
                ("depth", JsonValue::int(path.depth as i64)),
                ("steps", JsonValue::Array(steps)),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("visitedNodes", JsonValue::int(res.visited_nodes as i64)),
        ("truncated", JsonValue::Bool(res.truncated)),
        ("paths", JsonValue::Array(paths)),
    ]))
}

fn parse_string_or_string_array(
    params: &JsonValue,
    key: &str,
) -> Result<Vec<String>, RpcErrorObject> {
    let val = params
        .get(key)
        .ok_or_else(|| invalid_params(format!("missing `{key}`")))?;
    if let Some(s) = val.as_string() {
        if s.trim().is_empty() {
            return Err(invalid_params(format!("`{key}` must not be empty")));
        }
        return Ok(vec![s]);
    }
    if val.is_array() {
        let mut out = Vec::with_capacity(val.items().len());
        for item in val.items() {
            let s = item
                .as_string()
                .ok_or_else(|| invalid_params(format!("`{key}` elements must be strings")))?;
            if !s.trim().is_empty() {
                out.push(s);
            }
        }
        if out.is_empty() {
            return Err(invalid_params(format!("`{key}` must not be empty")));
        }
        return Ok(out);
    }
    Err(invalid_params(format!(
        "`{key}` must be a string or an array of strings"
    )))
}

fn handle_cursor_info<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    uri: &str,
    pos: Position,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let cursor = resolve_uri_position(ctx, uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    let (symbol_json, method_id) = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            let info = ctx
                .manager
                .describe_symbol(pid, span.target)
                .map_err(|e| project_err_to_rpc(&e))?;
            let mid = match span.target {
                NavTarget::Method(m) => Some(m),
                _ => cursor.enclosing_method,
            };
            (
                JsonValue::object([
                    ("descriptor", JsonValue::str(&info.descriptor)),
                    ("originalName", JsonValue::str(&info.original_name)),
                    ("printedName", JsonValue::str(&info.printed_name)),
                    ("isDefined", JsonValue::Bool(info.is_defined)),
                    ("canRename", JsonValue::Bool(info.can_rename)),
                    (
                        "comment",
                        info.comment
                            .as_deref()
                            .map_or(JsonValue::Null, JsonValue::str),
                    ),
                ]),
                mid,
            )
        }
        Some(CursorTarget::Local {
            local_key,
            method_descriptor,
            ..
        }) => (
            JsonValue::object([
                ("localKey", JsonValue::str(local_key)),
                ("methodDescriptor", JsonValue::str(method_descriptor)),
                ("canRename", JsonValue::Bool(true)),
            ]),
            cursor.enclosing_method,
        ),
        Some(CursorTarget::Member {
            member, descriptor, ..
        }) => {
            let mid = match member {
                MemberKey::Method(m) => Some(*m),
                _ => cursor.enclosing_method,
            };
            (
                JsonValue::object([("descriptor", JsonValue::str(descriptor))]),
                mid,
            )
        }
        None => (JsonValue::Null, cursor.enclosing_method),
    };

    let method_report = method_id.and_then(|mid| {
        cursor
            .file
            .methods
            .iter()
            .find(|m| m.method == mid)
            .map(|rep| {
                JsonValue::object([
                    ("tier", JsonValue::int(i64::from(rep.tier.number()))),
                    ("tierName", JsonValue::str(rep.tier.name())),
                    ("hollowed", JsonValue::Bool(rep.hollowed)),
                    ("reasons", JsonValue::strs(&rep.reasons)),
                ])
            })
    });

    let verdict_json = method_id.and_then(|mid| {
        cursor
            .file
            .verdicts
            .iter()
            .find(|v| v.method == mid)
            .map(|v| match &v.verdict {
                Verdict::Accepted => JsonValue::str("accepted"),
                Verdict::AcceptedCanonical => JsonValue::str("accepted_canonical"),
                Verdict::Rejected(r) => JsonValue::str(&format!("relower: {}", r.kind)),
                Verdict::Unverified(u) => JsonValue::str(&format!("unverified: {u}")),
            })
    });

    let folds_json: Vec<JsonValue> = cursor
        .file
        .folds
        .iter()
        .filter(|f| {
            f.span
                .is_some_and(|(s, e)| s <= cursor.utf16_offset && cursor.utf16_offset < e)
        })
        .map(|f| {
            JsonValue::object([
                ("kind", JsonValue::str(f.kind.name())),
                ("at", JsonValue::str(&format!("0x{:04x}", f.at.0))),
                (
                    "value",
                    f.value
                        .as_ref()
                        .map_or(JsonValue::Null, |v| JsonValue::str(&format_wire_value(v))),
                ),
                ("root", JsonValue::str(&format_fold_root(&f.root))),
                (
                    "assumption",
                    f.assumption
                        .as_deref()
                        .map_or(JsonValue::Null, JsonValue::str),
                ),
            ])
        })
        .collect();

    Ok(JsonValue::object([
        ("projectId", JsonValue::str(pid.as_str())),
        ("symbol", symbol_json),
        (
            "bytecodeOffset",
            cursor.bytecode_offset.map_or(JsonValue::Null, |(_, cu)| {
                JsonValue::str(&format!("0x{:04x}", cu.0))
            }),
        ),
        ("methodReport", method_report.unwrap_or(JsonValue::Null)),
        ("verdict", verdict_json.unwrap_or(JsonValue::Null)),
        ("folds", JsonValue::Array(folds_json)),
    ]))
}

// ---------------------------------------------------------------------------
// dexrs/eval (interactive sandbox evaluation, `docs/VM.md` §3)
// ---------------------------------------------------------------------------

pub(crate) fn handle_eval<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing `dexrs/eval` parameters"))?;
    if !matches!(params, JsonValue::Object(_)) {
        return Err(invalid_params(
            "`dexrs/eval` parameters must be a JSON object",
        ));
    }
    let explicit_pid = strict_eval_string_aliases(params, &["projectId", "project_id", "project"])?
        .map(ProjectId::parse)
        .transpose()
        .map_err(|e| project_err_to_rpc(&e))?;
    let pid = ctx
        .manager
        .resolve_default_project(explicit_pid.as_ref())
        .map_err(|e| project_err_to_rpc(&e))?;

    let method = strict_eval_opt_string(params, "method")?.filter(|s| !s.trim().is_empty());
    let class = strict_eval_opt_string(params, "class")?.filter(|s| !s.trim().is_empty());
    let name = strict_eval_opt_string(params, "name")?.filter(|s| !s.trim().is_empty());
    let descriptor = strict_eval_opt_string(params, "descriptor")?.filter(|s| !s.trim().is_empty());

    let target = match (method, class, name) {
        (Some(m), None, None) if descriptor.is_none() => EvalMethodTarget::FullDescriptor(m),
        (Some(_), _, _) => {
            return Err(invalid_params(
                "`dexrs/eval`: provide either `method` OR `class` + `name` (with optional `descriptor`), not both",
            ));
        }
        (None, Some(cls), Some(n)) => EvalMethodTarget::ByClassAndName {
            class: cls,
            name: n,
            descriptor,
        },
        (None, _, _) => {
            return Err(invalid_params(
                "`dexrs/eval` requires either `method` (full DEX descriptor `La/b;->name(desc)ret`) or both `class` and `name`",
            ));
        }
    };

    let eval_args = match params.get("args") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_args(v).map_err(invalid_params)?,
    };
    let preset = parse_eval_presets(params.get("presets")).map_err(invalid_params)?;
    let explicit_mocks = match params.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let mut mocks = preset.mocks;
    mocks.extend(explicit_mocks);
    let max_fuel = match strict_eval_int_aliases(params, &["maxFuel", "max_fuel"])? {
        None => DEFAULT_EVAL_MAX_FUEL.max(preset.min_fuel.unwrap_or(0)),
        Some(n) => {
            if n < 1 {
                return Err(invalid_params(format!("`maxFuel` must be >= 1, got {n}")));
            }
            n as u64
        }
    };
    let max_depth = match strict_eval_int_aliases(params, &["maxDepth", "max_depth"])? {
        None => DEFAULT_EVAL_MAX_DEPTH,
        Some(n) => {
            if n < 1 {
                return Err(invalid_params(format!("`maxDepth` must be >= 1, got {n}")));
            }
            usize::try_from(n)
                .unwrap_or(MAX_EVAL_DEPTH)
                .min(MAX_EVAL_DEPTH)
        }
    };
    let use_jdk_helper = strict_eval_bool_aliases(params, &["useJdkHelper", "use_jdk_helper"])?
        .unwrap_or(DEFAULT_USE_JDK_HELPER);
    let explicit_trace_calls = strict_eval_bool_aliases(params, &["traceCalls", "trace_calls"])?;
    let (trace_limit, trace_limit_set) = match (params.get("traceLimit"), params.get("trace_limit"))
    {
        (Some(a), Some(b)) => {
            let parsed_a = parse_eval_trace_limit(a).map_err(invalid_params)?;
            let parsed_b = parse_eval_trace_limit(b).map_err(invalid_params)?;
            if parsed_a != parsed_b {
                return Err(invalid_params(
                    "conflicting values for `traceLimit` and `trace_limit`",
                ));
            }
            (parsed_a, true)
        }
        (Some(v), None) | (None, Some(v)) => {
            (parse_eval_trace_limit(v).map_err(invalid_params)?, true)
        }
        (None, None) => (Some(DEFAULT_EVAL_TRACE_LIMIT), false),
    };
    let trace_program_only =
        strict_eval_bool_aliases(params, &["traceProgramOnly", "trace_program_only"])?
            .unwrap_or(false);
    let trace_include_val = strict_eval_json_aliases(params, "traceInclude", "trace_include")?;
    let trace_include =
        parse_eval_trace_filters(trace_include_val, "traceInclude").map_err(invalid_params)?;
    let trace_exclude_val = strict_eval_json_aliases(params, "traceExclude", "trace_exclude")?;
    let trace_exclude =
        parse_eval_trace_filters(trace_exclude_val, "traceExclude").map_err(invalid_params)?;
    let any_trace_opt = trace_limit_set
        || trace_program_only
        || !trace_include.is_empty()
        || !trace_exclude.is_empty();
    let trace_calls = explicit_trace_calls.unwrap_or(any_trace_opt);
    let caller = match params.get("caller") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_caller(v).map_err(invalid_params)?),
    };
    let min_sdk = match strict_eval_int_aliases(params, &["minSdk", "min_sdk"])? {
        None => None,
        Some(n) => Some(parse_eval_min_sdk(&JsonValue::int(n)).map_err(invalid_params)?),
    };
    let silent_logging = strict_eval_bool_aliases(params, &["silentLogging", "silent_logging"])?
        .unwrap_or(DEFAULT_SILENT_LOGGING);
    let wires = match params.get("wires") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_wires(v).map_err(invalid_params)?,
    };
    let overlays = match params.get("overlays") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_overlays(v).map_err(invalid_params)?,
    };
    let device = parse_eval_device(params.get("device"))
        .map_err(invalid_params)?
        .or(preset.default_device);
    let use_runidbg =
        strict_eval_bool_aliases(params, &["useRunidbg", "use_runidbg"])?.unwrap_or(false);
    let runidbg_path = match strict_eval_string_aliases(params, &["runidbgPath", "runidbg_path"])? {
        None => None,
        Some(s) => parse_eval_runidbg_path(Some(&JsonValue::str(&s))).map_err(invalid_params)?,
    };
    let setup_calls_val = strict_eval_json_aliases(params, "setupCalls", "setup_calls")?;
    let setup_calls = parse_eval_setup_calls(setup_calls_val).map_err(invalid_params)?;
    let capture_calls_val = strict_eval_json_aliases(params, "captureCalls", "capture_calls")?;
    let capture_calls = parse_eval_capture_calls(capture_calls_val).map_err(invalid_params)?;
    let http_mocks_val = strict_eval_json_aliases(params, "httpMocks", "http_mocks")?;
    let mut http_mocks = parse_eval_http_mocks(http_mocks_val).map_err(invalid_params)?;
    http_mocks.extend(preset.http_mocks);
    let wildcard_val = strict_eval_json_aliases(params, "wildcardMocks", "wildcard_mocks")?;
    let mut wildcard_mocks = preset.wildcard_mocks;
    wildcard_mocks.extend(parse_eval_wildcard_mocks(wildcard_val).map_err(invalid_params)?);
    let vfs_val = strict_eval_json_aliases(params, "vfsSeeds", "vfs_seeds")?;
    let mut vfs_seeds = preset.vfs_seeds;
    vfs_seeds.extend(parse_eval_vfs_seeds(vfs_val).map_err(invalid_params)?);
    let package_override = match strict_eval_string_aliases(
        params,
        &["packageOverride", "package_override", "pkg"],
    )? {
        None => None,
        Some(s) => {
            parse_eval_package_override(Some(&JsonValue::str(&s))).map_err(invalid_params)?
        }
    };

    let eval_params = EvalMethodParams {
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

    let report = ctx
        .manager
        .eval_method_report(&pid, eval_params, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut payload = eval_report_to_json(&report);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("projectId".to_owned(), JsonValue::str(pid.as_str())));
    }
    Ok(payload)
}

pub(crate) fn handle_eval_session_open<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let empty_obj = JsonValue::Object(Vec::new());
    let params = match params {
        None | Some(JsonValue::Null) => &empty_obj,
        Some(v) if matches!(v, JsonValue::Object(_)) => v,
        Some(_) => {
            return Err(invalid_params(
                "`dexrs/evalSessionOpen` parameters must be a JSON object",
            ));
        }
    };
    let explicit_pid = strict_eval_string_aliases(params, &["projectId", "project_id", "project"])?
        .map(ProjectId::parse)
        .transpose()
        .map_err(|e| project_err_to_rpc(&e))?;
    let pid = ctx
        .manager
        .resolve_default_project(explicit_pid.as_ref())
        .map_err(|e| project_err_to_rpc(&e))?;

    let preset = parse_eval_presets(params.get("presets")).map_err(invalid_params)?;
    let explicit_mocks = match params.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let mut mocks = preset.mocks;
    mocks.extend(explicit_mocks);
    let min_sdk = match strict_eval_int_aliases(params, &["minSdk", "min_sdk"])? {
        None => None,
        Some(n) => Some(parse_eval_min_sdk(&JsonValue::int(n)).map_err(invalid_params)?),
    };
    let silent_logging = strict_eval_bool_aliases(params, &["silentLogging", "silent_logging"])?
        .unwrap_or(DEFAULT_SILENT_LOGGING);
    let wires = match params.get("wires") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_wires(v).map_err(invalid_params)?,
    };
    let overlays = match params.get("overlays") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_overlays(v).map_err(invalid_params)?,
    };
    let device = parse_eval_device(params.get("device"))
        .map_err(invalid_params)?
        .or(preset.default_device);
    let use_runidbg =
        strict_eval_bool_aliases(params, &["useRunidbg", "use_runidbg"])?.unwrap_or(false);
    let runidbg_path = match strict_eval_string_aliases(params, &["runidbgPath", "runidbg_path"])? {
        None => None,
        Some(s) => parse_eval_runidbg_path(Some(&JsonValue::str(&s))).map_err(invalid_params)?,
    };
    let setup_calls_val = strict_eval_json_aliases(params, "setupCalls", "setup_calls")?;
    let setup_calls = parse_eval_setup_calls(setup_calls_val).map_err(invalid_params)?;
    let capture_calls_val = strict_eval_json_aliases(params, "captureCalls", "capture_calls")?;
    let capture_calls = parse_eval_capture_calls(capture_calls_val).map_err(invalid_params)?;
    let http_mocks_val = strict_eval_json_aliases(params, "httpMocks", "http_mocks")?;
    let mut http_mocks = parse_eval_http_mocks(http_mocks_val).map_err(invalid_params)?;
    http_mocks.extend(preset.http_mocks);
    let wildcard_val = strict_eval_json_aliases(params, "wildcardMocks", "wildcard_mocks")?;
    let mut wildcard_mocks = preset.wildcard_mocks;
    wildcard_mocks.extend(parse_eval_wildcard_mocks(wildcard_val).map_err(invalid_params)?);
    let vfs_val = strict_eval_json_aliases(params, "vfsSeeds", "vfs_seeds")?;
    let mut vfs_seeds = preset.vfs_seeds;
    vfs_seeds.extend(parse_eval_vfs_seeds(vfs_val).map_err(invalid_params)?);
    let package_override = match strict_eval_string_aliases(
        params,
        &["packageOverride", "package_override", "pkg"],
    )? {
        None => None,
        Some(s) => {
            parse_eval_package_override(Some(&JsonValue::str(&s))).map_err(invalid_params)?
        }
    };

    let open_params = EvalSessionOpenParams {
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

    let res = ctx
        .manager
        .eval_session_open(&pid, open_params, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut payload = eval_session_open_to_json(&res);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("projectId".to_owned(), JsonValue::str(pid.as_str())));
    }
    Ok(payload)
}

pub(crate) fn handle_eval_session_call<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/evalSessionCall` parameters"))?;
    if !matches!(params, JsonValue::Object(_)) {
        return Err(invalid_params(
            "`dexrs/evalSessionCall` parameters must be a JSON object",
        ));
    }
    let session_id = strict_eval_string_aliases(params, &["sessionId", "session_id"])?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            invalid_params("`dexrs/evalSessionCall` requires non-empty string `sessionId`")
        })?;

    let method = strict_eval_opt_string(params, "method")?.filter(|s| !s.trim().is_empty());
    let class = strict_eval_opt_string(params, "class")?.filter(|s| !s.trim().is_empty());
    let name = strict_eval_opt_string(params, "name")?.filter(|s| !s.trim().is_empty());
    let descriptor = strict_eval_opt_string(params, "descriptor")?.filter(|s| !s.trim().is_empty());

    let target = match (method, class, name) {
        (Some(m), None, None) if descriptor.is_none() => EvalMethodTarget::FullDescriptor(m),
        (Some(_), _, _) => {
            return Err(invalid_params(
                "`dexrs/evalSessionCall`: provide either `method` OR `class` + `name` (with optional `descriptor`), not both",
            ));
        }
        (None, Some(cls), Some(n)) => EvalMethodTarget::ByClassAndName {
            class: cls,
            name: n,
            descriptor,
        },
        (None, _, _) => {
            return Err(invalid_params(
                "`dexrs/evalSessionCall` requires either `method` (full DEX descriptor `La/b;->name(desc)ret`) or both `class` and `name`",
            ));
        }
    };

    let eval_args = match params.get("args") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_args(v).map_err(invalid_params)?,
    };
    let mocks = match params.get("mocks") {
        None | Some(JsonValue::Null) => Vec::new(),
        Some(v) => parse_eval_mocks(v).map_err(invalid_params)?,
    };
    let max_fuel = match strict_eval_int_aliases(params, &["maxFuel", "max_fuel"])? {
        None => DEFAULT_EVAL_MAX_FUEL,
        Some(n) => {
            if n < 1 {
                return Err(invalid_params(format!("`maxFuel` must be >= 1, got {n}")));
            }
            n as u64
        }
    };
    let max_depth = match strict_eval_int_aliases(params, &["maxDepth", "max_depth"])? {
        None => DEFAULT_EVAL_MAX_DEPTH,
        Some(n) => {
            if n < 1 {
                return Err(invalid_params(format!("`maxDepth` must be >= 1, got {n}")));
            }
            usize::try_from(n)
                .unwrap_or(MAX_EVAL_DEPTH)
                .min(MAX_EVAL_DEPTH)
        }
    };
    let use_jdk_helper = strict_eval_bool_aliases(params, &["useJdkHelper", "use_jdk_helper"])?
        .unwrap_or(DEFAULT_USE_JDK_HELPER);
    let explicit_trace_calls = strict_eval_bool_aliases(params, &["traceCalls", "trace_calls"])?;
    let (trace_limit, trace_limit_set) = match (params.get("traceLimit"), params.get("trace_limit"))
    {
        (Some(a), Some(b)) => {
            let parsed_a = parse_eval_trace_limit(a).map_err(invalid_params)?;
            let parsed_b = parse_eval_trace_limit(b).map_err(invalid_params)?;
            if parsed_a != parsed_b {
                return Err(invalid_params(
                    "conflicting values for `traceLimit` and `trace_limit`",
                ));
            }
            (parsed_a, true)
        }
        (Some(v), None) | (None, Some(v)) => {
            (parse_eval_trace_limit(v).map_err(invalid_params)?, true)
        }
        (None, None) => (Some(DEFAULT_EVAL_TRACE_LIMIT), false),
    };
    let trace_program_only =
        strict_eval_bool_aliases(params, &["traceProgramOnly", "trace_program_only"])?
            .unwrap_or(false);
    let trace_include_val = strict_eval_json_aliases(params, "traceInclude", "trace_include")?;
    let trace_include =
        parse_eval_trace_filters(trace_include_val, "traceInclude").map_err(invalid_params)?;
    let trace_exclude_val = strict_eval_json_aliases(params, "traceExclude", "trace_exclude")?;
    let trace_exclude =
        parse_eval_trace_filters(trace_exclude_val, "traceExclude").map_err(invalid_params)?;
    let any_trace_opt = trace_limit_set
        || trace_program_only
        || !trace_include.is_empty()
        || !trace_exclude.is_empty();
    let trace_calls = explicit_trace_calls.unwrap_or(any_trace_opt);
    let caller = match params.get("caller") {
        None | Some(JsonValue::Null) => None,
        Some(v) => Some(parse_eval_caller(v).map_err(invalid_params)?),
    };
    let capture_calls_val = strict_eval_json_aliases(params, "captureCalls", "capture_calls")?;
    let capture_calls = parse_eval_capture_calls(capture_calls_val).map_err(invalid_params)?;
    let http_mocks_val = strict_eval_json_aliases(params, "httpMocks", "http_mocks")?;
    let http_mocks = parse_eval_http_mocks(http_mocks_val).map_err(invalid_params)?;

    let call_params = EvalSessionCallParams {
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

    let report = ctx
        .manager
        .eval_session_call(&session_id, call_params, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut payload = eval_report_to_json(&report);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("sessionId".to_owned(), JsonValue::str(&session_id)));
    }
    Ok(payload)
}

pub(crate) fn handle_eval_session_close<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<JsonValue, RpcErrorObject> {
    let params =
        params.ok_or_else(|| invalid_params("missing `dexrs/evalSessionClose` parameters"))?;
    if !matches!(params, JsonValue::Object(_)) {
        return Err(invalid_params(
            "`dexrs/evalSessionClose` parameters must be a JSON object",
        ));
    }
    let session_id = strict_eval_string_aliases(params, &["sessionId", "session_id"])?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            invalid_params("`dexrs/evalSessionClose` requires non-empty string `sessionId`")
        })?;

    let res = ctx
        .manager
        .eval_session_close(&session_id)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut payload = eval_session_close_to_json(&res);
    if let JsonValue::Object(ref mut members) = payload {
        members.insert(0, ("sessionId".to_owned(), JsonValue::str(&session_id)));
    }
    Ok(payload)
}

fn strict_eval_json_aliases<'a>(
    obj: &'a JsonValue,
    camel: &str,
    snake: &str,
) -> Result<Option<&'a JsonValue>, RpcErrorObject> {
    match (
        obj.get(camel).filter(|v| !v.is_null()),
        obj.get(snake).filter(|v| !v.is_null()),
    ) {
        (Some(a), Some(b)) => {
            if a != b {
                return Err(invalid_params(format!(
                    "conflicting values for `{camel}` and `{snake}`"
                )));
            }
            Ok(Some(a))
        }
        (Some(v), None) | (None, Some(v)) => Ok(Some(v)),
        (None, None) => Ok(None),
    }
}

fn strict_eval_opt_string(obj: &JsonValue, key: &str) -> Result<Option<String>, RpcErrorObject> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_string()
            .map(Some)
            .ok_or_else(|| invalid_params(format!("`{key}` must be a string"))),
    }
}

fn strict_eval_string_aliases(
    obj: &JsonValue,
    keys: &[&str],
) -> Result<Option<String>, RpcErrorObject> {
    let mut chosen: Option<(&str, String)> = None;
    for &key in keys {
        if let Some(val) = strict_eval_opt_string(obj, key)? {
            match &chosen {
                Some((prev_key, prev_val)) if prev_val != &val => {
                    return Err(invalid_params(format!(
                        "conflicting values for `{prev_key}` and `{key}`"
                    )));
                }
                Some(_) => {}
                None => chosen = Some((key, val)),
            }
        }
    }
    Ok(chosen.map(|(_, v)| v))
}

fn strict_eval_bool_aliases(
    obj: &JsonValue,
    keys: &[&str],
) -> Result<Option<bool>, RpcErrorObject> {
    let mut chosen: Option<(&str, bool)> = None;
    for &key in keys {
        match obj.get(key) {
            None | Some(JsonValue::Null) => {}
            Some(v) => {
                let b = v
                    .as_bool()
                    .ok_or_else(|| invalid_params(format!("`{key}` must be a boolean")))?;
                match chosen {
                    Some((prev_key, prev_val)) if prev_val != b => {
                        return Err(invalid_params(format!(
                            "conflicting values for `{prev_key}` and `{key}`"
                        )));
                    }
                    Some(_) => {}
                    None => chosen = Some((key, b)),
                }
            }
        }
    }
    Ok(chosen.map(|(_, b)| b))
}

fn strict_eval_int_aliases(obj: &JsonValue, keys: &[&str]) -> Result<Option<i64>, RpcErrorObject> {
    let mut chosen: Option<(&str, i64)> = None;
    for &key in keys {
        match obj.get(key) {
            None | Some(JsonValue::Null) => {}
            Some(v) => {
                let n = v
                    .as_i64()
                    .ok_or_else(|| invalid_params(format!("`{key}` must be a positive integer")))?;
                match chosen {
                    Some((prev_key, prev_val)) if prev_val != n => {
                        return Err(invalid_params(format!(
                            "conflicting values for `{prev_key}` and `{key}`"
                        )));
                    }
                    Some(_) => {}
                    None => chosen = Some((key, n)),
                }
            }
        }
    }
    Ok(chosen.map(|(_, n)| n))
}

// ---------------------------------------------------------------------------
// Shared parameter parsing helpers
// ---------------------------------------------------------------------------

fn extract_doc_uri(params: &JsonValue) -> Option<String> {
    if let Some(uri) = params
        .get("textDocument")
        .and_then(|td| td.get("uri"))
        .and_then(JsonValue::as_string)
    {
        return Some(uri);
    }
    if let Some(uri) = string_field(params, &["uri"]) {
        return Some(uri);
    }
    if let Some(path) = string_field(params, &["file", "path"]) {
        if path.starts_with("file://") {
            return Some(path);
        }
        return Some(path_to_uri(&PathBuf::from(path)));
    }
    None
}

fn extract_cursor_uri_pos(params: &JsonValue) -> Option<(String, Position)> {
    let uri = extract_doc_uri(params)?;
    if let Some(pos) = params
        .get("position")
        .and_then(protocol::position_from_json)
    {
        return Some((uri, pos));
    }
    let line = params
        .get("line")
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())?;
    let character = params
        .get("character")
        .or_else(|| params.get("col"))
        .or_else(|| params.get("column"))
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    Some((uri, Position { line, character }))
}

// Keep `handlers` reference clean.
#[allow(dead_code)]
fn _keep_handlers_import() {
    let _ = handlers::find_target_ranges;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_smali_offset_line_exact_hex_match() {
        let smali = "\
.method public static f()V
    .registers 1
    nop  # @0x0004
    nop  # @0x0000
    return-void  # @0x0040
.end method
";
        assert_eq!(find_smali_offset_line(smali, CodeUnit(0)), Some(3));
        assert_eq!(find_smali_offset_line(smali, CodeUnit(4)), Some(2));
        assert_eq!(find_smali_offset_line(smali, CodeUnit(0x40)), Some(4));
        assert_eq!(find_smali_offset_line(smali, CodeUnit(1)), None);

        let only_four = "    nop  # @0x0004\n";
        assert_eq!(find_smali_offset_line(only_four, CodeUnit(0)), None);
    }
}
