//! Standard LSP 3.17 language feature handlers (`docs/DAEMON.md` §4.2).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use dexrs_ast::{MemberKey, NavKind, NavSpan, NavTarget, SpanId, Tier};
use dexrs_decompile::{FileKey, OutputTarget};
use dexrs_format::AccessFlags;
use dexrs_json::JsonValue;
use dexrs_model::{ClassId, FieldId, MethodId, TypeId};
use dexrs_verify::Verdict;

use crate::edits::{CommentKind, RenameKind};
use crate::index::{CallGraphDirection, SymbolId, SymbolKindFilter, XrefTarget};
use crate::line_index::{Position, Range};
use crate::lsp::protocol::{
    self, clamp_selection_range, class_symbol_kind, field_symbol_kind, format_fold_root,
    format_wire_value, highlight_kind, inlay_hint_kind, level1_symbol_kind, location_link_to_json,
    location_to_json, method_symbol_kind, parse_text_doc_position, parse_text_doc_uri,
    position_to_json, project_err_to_rpc, range_from_json, range_to_json, symbol_kind, token_mod,
    token_type,
};
use crate::lsp::session::{
    LspContext, canonicalize_best_effort, invalid_params, resolve_uri_position,
};
use crate::project::{
    CursorTarget, DisasmFormat, HierarchyDirection, MaterializedFile, ProjectError, ProjectId,
    ProjectManager, Readiness,
};
use crate::rpc::{CONTENT_MODIFIED, INVALID_PARAMS, REQUEST_CANCELLED, RpcErrorObject};
use crate::uri::{path_to_uri, sanitize_rel_path};

/// Returns `true` for errors that must terminate multi-unit loops immediately rather than being
/// ignored as per-item misses (`Cancelled` -> `-32800`, `ContentModified` -> `-32801`).
const fn is_fatal_loop_err(err: &ProjectError) -> bool {
    matches!(err, ProjectError::Cancelled | ProjectError::ContentModified)
}

/// Decompiles the unit owning `cid`, suppressing disk writes when the target file is currently
/// open in generic LSP mode (`dexrsReload: false`).
pub(crate) fn decompile_unit_by_class_respecting_open<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    cid: ClassId,
    cancel: &AtomicBool,
) -> Result<Arc<MaterializedFile>, ProjectError> {
    let materialize = if ctx.settings().dexrs_reload || ctx.open_docs_is_empty() {
        true
    } else {
        let planned = ctx.manager.planned_file_for_class(pid, cid, cancel)?;
        ctx.should_materialize_path(&planned.abs_path)
    };
    ctx.manager
        .decompile_unit_by_class(pid, cid, materialize, cancel)
}

/// Accepts a [`CursorTarget::Member`] fallback ONLY when `pos` lies strictly inside the member's
/// declaration `selectionRange` (never on multi-line body whitespace, braces, or keywords).
fn member_target_at_decl_name(
    file: &MaterializedFile,
    pos: Position,
    member: MemberKey,
) -> Option<(NavTarget, Range)> {
    let nav_target = member_key_to_nav(member);
    let decl_nav = file.nav.spans.iter().find(|s| match nav_target {
        NavTarget::Class(c) => s.kind == NavKind::DeclClass && s.target == NavTarget::Class(c),
        NavTarget::Field(f) => s.kind == NavKind::DeclField && s.target == NavTarget::Field(f),
        NavTarget::Method(m) => s.kind == NavKind::DeclMethod && s.target == NavTarget::Method(m),
        NavTarget::Type(t) => s.kind == NavKind::DeclClass && s.target == NavTarget::Type(t),
    })?;
    let sel = file.line_index.range_to_lsp(decl_nav.start, decl_nav.end);
    if pos >= sel.start && pos < sel.end {
        Some((nav_target, sel))
    } else {
        None
    }
}

/// Candidate work items partitioned in strict `open -> warm -> cold` priority order.
struct PartitionedCandidates<T> {
    open: Vec<(T, FileKey)>,
    warm: Vec<(T, FileKey, Arc<MaterializedFile>)>,
    cold: Vec<(T, FileKey)>,
}

/// Partitions `(item, owning_class_id)` candidates into `open -> warm -> cold` buckets while
/// propagating `Cancelled` (`-32800`) and `ContentModified` (`-32801`) immediately.
fn partition_candidates_by_class<W: Write + Send, T>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    candidates: Vec<(T, ClassId)>,
    cancel: &AtomicBool,
) -> Result<PartitionedCandidates<T>, RpcErrorObject> {
    let open_docs = ctx.open_docs_snapshot();
    let mut open = Vec::new();
    let mut warm = Vec::new();
    let mut cold = Vec::new();

    for (item, cid) in candidates {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        let planned = match ctx.manager.planned_file_for_class(pid, cid, cancel) {
            Ok(p) => p,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        let canon = canonicalize_best_effort(&planned.abs_path);
        if open_docs.contains_key(&canon) {
            open.push((item, planned.key));
        } else {
            match ctx.manager.cached_file_if_warm(pid, planned.key) {
                Ok(Some(file)) => warm.push((item, planned.key, file)),
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Ok(None) | Err(_) => cold.push((item, planned.key)),
            }
        }
    }

    Ok(PartitionedCandidates { open, warm, cold })
}

/// Shared helper to locate `(outer_range, selection_range)` for a [`NavTarget`] inside `file`,
/// always satisfying `selection_range ⊆ outer_range`.
pub(crate) fn find_target_ranges(file: &MaterializedFile, target: NavTarget) -> (Range, Range) {
    let span_id = match target {
        NavTarget::Class(c) => Some(SpanId::Class(c)),
        NavTarget::Field(f) => Some(SpanId::Field(f)),
        NavTarget::Method(m) => Some(SpanId::Method(m)),
        NavTarget::Type(_) => None,
    };

    let outer = span_id
        .and_then(|sid| file.source_map.spans_of(sid).next())
        .map(|sp| file.line_index.range_to_lsp(sp.start, sp.end));

    let decl_nav = file.nav.spans.iter().find(|s| match target {
        NavTarget::Class(c) => s.kind == NavKind::DeclClass && s.target == NavTarget::Class(c),
        NavTarget::Field(f) => s.kind == NavKind::DeclField && s.target == NavTarget::Field(f),
        NavTarget::Method(m) => s.kind == NavKind::DeclMethod && s.target == NavTarget::Method(m),
        NavTarget::Type(t) => s.kind == NavKind::DeclClass && s.target == NavTarget::Type(t),
    });

    let sel = decl_nav.map(|s| file.line_index.range_to_lsp(s.start, s.end));

    match (outer, sel) {
        (Some(o), Some(s)) => (o, clamp_selection_range(o, s)),
        (Some(o), None) => (o, single_line_head(o)),
        (None, Some(s)) => (s, s),
        (None, None) => (Range::default(), Range::default()),
    }
}

fn single_line_head(r: Range) -> Range {
    if r.start.line == r.end.line {
        r
    } else {
        Range {
            start: r.start,
            end: r.start,
        }
    }
}

/// Formats one location as either `LocationLink` or `Location` depending on `link_support`.
fn format_loc_or_link(
    link_support: bool,
    origin: Option<Range>,
    uri: &str,
    range: Range,
    selection_range: Range,
) -> JsonValue {
    if link_support {
        location_link_to_json(origin, uri, range, selection_range)
    } else {
        location_to_json(uri, clamp_selection_range(range, selection_range))
    }
}

// ---------------------------------------------------------------------------
// definition & declaration
// ---------------------------------------------------------------------------

pub(crate) fn handle_definition<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    is_declaration: bool,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let caps = ctx.client_caps();
    let link_support = if is_declaration {
        caps.declaration_link_support
    } else {
        caps.definition_link_support
    };

    let pid = &cursor.file.project_id;
    match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            let info = ctx
                .manager
                .describe_symbol(pid, span.target)
                .map_err(|e| project_err_to_rpc(&e))?;
            let Some(cid) = info.declaring_class else {
                return Ok(JsonValue::Null);
            };
            let target_file = decompile_unit_by_class_respecting_open(ctx, pid, cid, cancel)
                .map_err(|e| project_err_to_rpc(&e))?;
            let normalized_target = match span.target {
                NavTarget::Type(_) => NavTarget::Class(cid),
                other => other,
            };
            let (target_range, target_sel) = find_target_ranges(&target_file, normalized_target);
            let target_uri = ctx.client_uri_for_path(&target_file.abs_path, &target_file.uri);
            let origin = cursor.file.line_index.range_to_lsp(span.start, span.end);
            Ok(JsonValue::Array(vec![format_loc_or_link(
                link_support,
                Some(origin),
                &target_uri,
                target_range,
                target_sel,
            )]))
        }
        Some(CursorTarget::Local { span, .. }) => {
            let decl = cursor
                .file
                .local_nav
                .iter()
                .find(|s| s.method == span.method && s.local == span.local && s.is_decl)
                .or_else(|| {
                    cursor
                        .file
                        .local_nav
                        .iter()
                        .find(|s| s.method == span.method && s.local == span.local)
                })
                .copied()
                .unwrap_or(*span);
            let target_range = cursor.file.line_index.range_to_lsp(decl.start, decl.end);
            let origin = cursor.file.line_index.range_to_lsp(span.start, span.end);
            let target_uri = ctx.client_uri_for_path(&cursor.file.abs_path, &uri);
            Ok(JsonValue::Array(vec![format_loc_or_link(
                link_support,
                Some(origin),
                &target_uri,
                target_range,
                target_range,
            )]))
        }
        Some(CursorTarget::Member { member, .. }) => {
            let Some((nav_target, origin)) =
                member_target_at_decl_name(&cursor.file, cursor.position, *member)
            else {
                return Ok(JsonValue::Null);
            };
            let (target_range, target_sel) = find_target_ranges(&cursor.file, nav_target);
            let target_uri = ctx.client_uri_for_path(&cursor.file.abs_path, &uri);
            Ok(JsonValue::Array(vec![format_loc_or_link(
                link_support,
                Some(origin),
                &target_uri,
                target_range,
                target_sel,
            )]))
        }
        None => Ok(JsonValue::Null),
    }
}

// ---------------------------------------------------------------------------
// typeDefinition
// ---------------------------------------------------------------------------

pub(crate) fn handle_type_definition<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let link_support = ctx.client_caps().type_definition_link_support;
    let pid = &cursor.file.project_id;

    let (origin, type_class_id): (Option<Range>, Option<ClassId>) = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            let orig = Some(cursor.file.line_index.range_to_lsp(span.start, span.end));
            let cid = resolve_type_class_for_nav(&ctx.manager, pid, span.target);
            (orig, cid)
        }
        Some(CursorTarget::Local { span, .. }) => {
            let orig = Some(cursor.file.line_index.range_to_lsp(span.start, span.end));
            let cid = span
                .ty
                .and_then(|ty| resolve_type_class_for_nav(&ctx.manager, pid, NavTarget::Type(ty)));
            (orig, cid)
        }
        Some(CursorTarget::Member { member, .. }) => {
            if let Some((nav_target, orig)) =
                member_target_at_decl_name(&cursor.file, cursor.position, *member)
            {
                let cid = resolve_type_class_for_nav(&ctx.manager, pid, nav_target);
                (Some(orig), cid)
            } else {
                (None, None)
            }
        }
        None => (None, None),
    };

    let Some(cid) = type_class_id else {
        return Ok(JsonValue::Null);
    };
    let target_file = decompile_unit_by_class_respecting_open(ctx, pid, cid, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    let (target_range, target_sel) = find_target_ranges(&target_file, NavTarget::Class(cid));
    let target_uri = ctx.client_uri_for_path(&target_file.abs_path, &target_file.uri);

    Ok(JsonValue::Array(vec![format_loc_or_link(
        link_support,
        origin,
        &target_uri,
        target_range,
        target_sel,
    )]))
}

fn resolve_type_class_for_nav(
    manager: &ProjectManager,
    pid: &ProjectId,
    target: NavTarget,
) -> Option<ClassId> {
    match target {
        NavTarget::Class(cid) => Some(cid),
        NavTarget::Type(ty) => {
            let info = manager.describe_symbol(pid, NavTarget::Type(ty)).ok()?;
            if let Some(dc) = info.declaring_class {
                return Some(dc);
            }
            let elem = info.descriptor.trim_start_matches('[');
            if elem == info.descriptor.as_ref() {
                None
            } else {
                manager.resolve_class(pid, elem).ok()
            }
        }
        NavTarget::Field(fid) => {
            let info = manager.describe_symbol(pid, NavTarget::Field(fid)).ok()?;
            let (_, ty_desc) = info.descriptor.rsplit_once(':')?;
            let elem = ty_desc.trim_start_matches('[');
            manager.resolve_class(pid, elem).ok()
        }
        NavTarget::Method(mid) => {
            let info = manager.describe_symbol(pid, NavTarget::Method(mid)).ok()?;
            let (_, ret_desc) = info.descriptor.rsplit_once(')')?;
            let elem = ret_desc.trim_start_matches('[');
            manager.resolve_class(pid, elem).ok()
        }
    }
}

// ---------------------------------------------------------------------------
// implementation
// ---------------------------------------------------------------------------

pub(crate) fn handle_implementation<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let link_support = ctx.client_caps().implementation_link_support;
    let pid = &cursor.file.project_id;
    let started = Instant::now();
    let max_results = ctx.opts.max_reference_results.max(1);
    let max_cold = ctx.opts.max_cold_units_per_request;
    let max_ms = u128::from(ctx.opts.max_request_ms);

    let (origin, nav_target) = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => (
            Some(cursor.file.line_index.range_to_lsp(span.start, span.end)),
            span.target,
        ),
        Some(CursorTarget::Member { member, .. }) => {
            let Some((nav, orig)) =
                member_target_at_decl_name(&cursor.file, cursor.position, *member)
            else {
                return Ok(JsonValue::Array(Vec::new()));
            };
            (Some(orig), nav)
        }
        _ => return Ok(JsonValue::Array(Vec::new())),
    };

    let mut candidates: Vec<(NavTarget, ClassId)> = Vec::new();
    match nav_target {
        NavTarget::Class(cid) => {
            let info = ctx
                .manager
                .describe_symbol(pid, NavTarget::Class(cid))
                .map_err(|e| project_err_to_rpc(&e))?;
            let outline = ctx
                .manager
                .class_outline(pid, &info.descriptor)
                .map_err(|e| project_err_to_rpc(&e))?;
            let impls = ctx
                .manager
                .get_implementations(pid, outline.outline.type_id)
                .map_err(|e| project_err_to_rpc(&e))?;
            for impl_cid in impls {
                candidates.push((NavTarget::Class(impl_cid), impl_cid));
            }
        }
        NavTarget::Type(ty) => {
            let impls = ctx
                .manager
                .get_implementations(pid, ty)
                .map_err(|e| project_err_to_rpc(&e))?;
            for impl_cid in impls {
                candidates.push((NavTarget::Class(impl_cid), impl_cid));
            }
        }
        NavTarget::Method(mid) => {
            let overrides = ctx
                .manager
                .get_overrides(pid, mid)
                .map_err(|e| project_err_to_rpc(&e))?;
            for ov_mid in overrides {
                if ov_mid == mid {
                    continue;
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
                }
                let info = match ctx.manager.describe_symbol(pid, NavTarget::Method(ov_mid)) {
                    Ok(i) => i,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                if let Some(ov_cid) = info.declaring_class {
                    candidates.push((NavTarget::Method(ov_mid), ov_cid));
                }
            }
        }
        NavTarget::Field(_) => {}
    }

    let partitioned = partition_candidates_by_class(ctx, pid, candidates, cancel)?;
    let dexrs_reload = ctx.settings().dexrs_reload;
    let mut local_files: HashMap<FileKey, Arc<MaterializedFile>> = HashMap::new();
    let mut out = Vec::new();
    let mut cold_used = 0usize;
    let mut truncated = false;
    let mut truncation_reason: Option<String> = None;

    let build_impl = |target: NavTarget, file: &MaterializedFile| -> JsonValue {
        let (tr, ts) = find_target_ranges(file, target);
        let target_uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);
        format_loc_or_link(link_support, origin, &target_uri, tr, ts)
    };

    // Priority 1: open documents.
    for (target, key) in partitioned.open {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        if out.len() >= max_results {
            truncated = true;
            truncation_reason = Some(format!("Implementations capped at {max_results} results"));
            break;
        }
        if started.elapsed().as_millis() >= max_ms {
            truncated = true;
            truncation_reason = Some(format!(
                "Implementations bounded after {max_ms} ms time budget"
            ));
            break;
        }
        let file = if let Some(f) = local_files.get(&key) {
            Arc::clone(f)
        } else {
            let f = match ctx.manager.decompile_file(pid, key, dexrs_reload, cancel) {
                Ok(f) => f,
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Err(_) => continue,
            };
            local_files.insert(key, Arc::clone(&f));
            f
        };
        out.push(build_impl(target, &file));
    }

    // Priority 2: warm cached files.
    if !truncated {
        for (target, key, warm) in partitioned.warm {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason =
                    Some(format!("Implementations capped at {max_results} results"));
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Implementations bounded after {max_ms} ms time budget"
                ));
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else if warm.abs_path.exists() {
                local_files.insert(key, Arc::clone(&warm));
                warm
            } else {
                let f = match ctx.manager.decompile_file(pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_impl(target, &file));
        }
    }

    // Priority 3: cold units, strictly bounded by max_cold_units_per_request, max_request_ms,
    // and max_reference_results.
    if !truncated {
        for (target, key) in partitioned.cold {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason =
                    Some(format!("Implementations capped at {max_results} results"));
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Implementations bounded after {max_ms} ms time budget"
                ));
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else {
                if cold_used >= max_cold {
                    truncated = true;
                    truncation_reason = Some(format!(
                        "Implementations bounded at {max_cold} cold unit(s)"
                    ));
                    break;
                }
                cold_used += 1;
                let f = match ctx.manager.decompile_file(pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_impl(target, &file));
        }
    }

    if truncated {
        if let Some(reason) = &truncation_reason {
            ctx.show_info(reason);
        }
    }

    Ok(JsonValue::Array(out))
}

// ---------------------------------------------------------------------------
// references (strictly bounded, prioritized open -> cached -> cold in parallel)
// ---------------------------------------------------------------------------

enum ColdOutcome {
    File(Arc<MaterializedFile>),
    TimeBudget,
    Stopped,
    Err(ProjectError),
}

/// Internal resolved reference locations with truncation flag (reused by `dexrs/references`).
pub(crate) struct CollectedReferences {
    pub(crate) locations: Vec<(String, Range)>,
    pub(crate) truncated: bool,
    pub(crate) truncation_reason: Option<String>,
}

pub(crate) fn handle_references<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    include_overrides: bool,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let include_decl = params
        .and_then(|p| p.get("context"))
        .and_then(|c| c.get("includeDeclaration"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);

    let collected = collect_references_at(ctx, &uri, pos, include_decl, include_overrides, cancel)?;

    if collected.truncated {
        if let Some(reason) = &collected.truncation_reason {
            ctx.show_info(reason);
        }
    }

    let items: Vec<JsonValue> = collected
        .locations
        .iter()
        .map(|(u, r)| location_to_json(u, *r))
        .collect();
    Ok(JsonValue::Array(items))
}

/// Collects bounded references for the symbol or local under `(uri, pos)`.
pub(crate) fn collect_references_at<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    uri: &str,
    pos: Position,
    include_decl: bool,
    include_overrides: bool,
    cancel: &AtomicBool,
) -> Result<CollectedReferences, RpcErrorObject> {
    let cursor = resolve_uri_position(ctx, uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    let max_results = ctx.opts.max_reference_results.max(1);

    // Fast path: local variable / parameter references stay inside the current file.
    if let Some(CursorTarget::Local { span, .. }) = &cursor.target {
        let client_uri = ctx.client_uri_for_path(&cursor.file.abs_path, uri);
        let mut locations = Vec::new();
        let mut truncated = false;
        let mut truncation_reason = None;
        for s in &cursor.file.local_nav {
            if s.method == span.method && s.local == span.local && (include_decl || !s.is_decl) {
                if locations.len() >= max_results {
                    truncated = true;
                    truncation_reason = Some(format!("References capped at {max_results} results"));
                    break;
                }
                locations.push((
                    client_uri.clone(),
                    cursor.file.line_index.range_to_lsp(s.start, s.end),
                ));
            }
        }
        return Ok(CollectedReferences {
            locations,
            truncated,
            truncation_reason,
        });
    }

    let nav_target = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => span.target,
        Some(CursorTarget::Member { member, .. }) => {
            if let Some((nav, _)) =
                member_target_at_decl_name(&cursor.file, cursor.position, *member)
            {
                nav
            } else {
                return Ok(CollectedReferences {
                    locations: Vec::new(),
                    truncated: false,
                    truncation_reason: None,
                });
            }
        }
        _ => {
            return Ok(CollectedReferences {
                locations: Vec::new(),
                truncated: false,
                truncation_reason: None,
            });
        }
    };

    // Build equivalence matcher set for `NavTarget` (Class(cid) <-> Type(ty), and override closure
    // when `include_overrides` is set).
    let matcher = build_target_matcher(&ctx.manager, pid, nav_target, include_overrides);

    let xref_target = match nav_target {
        NavTarget::Type(ty) => XrefTarget::Type(ty),
        NavTarget::Class(cid) => XrefTarget::Class(cid),
        NavTarget::Field(fid) => XrefTarget::Field(fid),
        NavTarget::Method(mid) => XrefTarget::Method(mid),
    };
    let xref_res = ctx
        .manager
        .get_xrefs_by_id(pid, xref_target, include_overrides, usize::MAX, None)
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut candidate_classes: Vec<ClassId> = Vec::new();
    let mut seen_classes: HashSet<ClassId> = HashSet::new();
    // Always include current file's primary class and declaring class(es) first.
    if seen_classes.insert(cursor.file.top_class) {
        candidate_classes.push(cursor.file.top_class);
    }
    if let Ok(info) = ctx.manager.describe_symbol(pid, nav_target) {
        if let Some(dc) = info.declaring_class {
            if seen_classes.insert(dc) {
                candidate_classes.push(dc);
            }
        }
    }
    if include_overrides {
        if let NavTarget::Method(mid) = nav_target {
            if let Ok(ov_list) = ctx.manager.get_overrides(pid, mid) {
                for ov in ov_list {
                    if let Ok(ov_info) = ctx.manager.describe_symbol(pid, NavTarget::Method(ov)) {
                        if let Some(dc) = ov_info.declaring_class {
                            if seen_classes.insert(dc) {
                                candidate_classes.push(dc);
                            }
                        }
                    }
                }
            }
        }
    }
    for entry in &xref_res.items {
        if let Some(fc) = entry.from_class {
            if seen_classes.insert(fc) {
                candidate_classes.push(fc);
            }
        }
    }

    // Deduplicate candidate classes into planned FileKeys, partitioned by priority:
    // 1. Open docs -> 2. Warm cached files -> 3. Cold uncached files.
    let open_docs = ctx.open_docs_snapshot();
    let mut seen_keys: HashSet<FileKey> = HashSet::new();
    let mut open_keys: Vec<FileKey> = Vec::new();
    let mut warm_files: Vec<Arc<MaterializedFile>> = Vec::new();
    let mut cold_keys: Vec<FileKey> = Vec::new();

    for cid in candidate_classes {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        let planned = match ctx.manager.planned_file_for_class(pid, cid, cancel) {
            Ok(p) => p,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        if !seen_keys.insert(planned.key) {
            continue;
        }
        let canon = canonicalize_best_effort(&planned.abs_path);
        if open_docs.contains_key(&canon) {
            open_keys.push(planned.key);
        } else {
            match ctx.manager.cached_file_if_warm(pid, planned.key) {
                Ok(Some(warm)) => warm_files.push(warm),
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Ok(None) | Err(_) => cold_keys.push(planned.key),
            }
        }
    }

    let started = Instant::now();
    let max_cold = ctx.opts.max_cold_units_per_request;
    let max_ms = u128::from(ctx.opts.max_request_ms);
    let dexrs_reload = ctx.settings().dexrs_reload;

    let mut locations: Vec<(String, Range)> = Vec::new();
    let mut seen_locs: HashSet<(String, Range)> = HashSet::new();
    let mut truncated = xref_res.truncated;
    let mut truncation_reason: Option<String> = if xref_res.truncated {
        Some("References may be incomplete: DEX xref index hit its site limit".to_owned())
    } else {
        None
    };

    let push_file_hits = |file: &MaterializedFile,
                          locs: &mut Vec<(String, Range)>,
                          seen: &mut HashSet<(String, Range)>|
     -> bool {
        let file_uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);
        for span in &file.nav.spans {
            if !matcher.matches(span.target) {
                continue;
            }
            if !include_decl && is_decl_nav_kind(span.kind) {
                continue;
            }
            let range = file.line_index.range_to_lsp(span.start, span.end);
            let pair = (file_uri.clone(), range);
            if seen.insert(pair.clone()) {
                if locs.len() >= max_results {
                    return true;
                }
                locs.push(pair);
            }
        }
        false
    };

    // Priority 1: currently open documents (never overwrite on disk in generic mode).
    let mut cap_reached = false;
    for key in open_keys {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        if started.elapsed().as_millis() >= max_ms {
            truncated = true;
            truncation_reason = Some(format!("References bounded after {max_ms} ms time budget"));
            cap_reached = true;
            break;
        }
        let file = match ctx.manager.decompile_file(pid, key, dexrs_reload, cancel) {
            Ok(f) => f,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        if push_file_hits(&file, &mut locations, &mut seen_locs) {
            truncated = true;
            truncation_reason = Some(format!("References capped at {max_results} results"));
            cap_reached = true;
            break;
        }
    }

    // Priority 2: warm cached files (ensure materialized on disk if matching).
    if !cap_reached {
        for warm in warm_files {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason =
                    Some(format!("References bounded after {max_ms} ms time budget"));
                cap_reached = true;
                break;
            }
            let has_hit =
                warm.nav.spans.iter().any(|s| {
                    matcher.matches(s.target) && (include_decl || !is_decl_nav_kind(s.kind))
                });
            if !has_hit {
                continue;
            }
            if locations.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("References capped at {max_results} results"));
                cap_reached = true;
                break;
            }
            let file = if warm.abs_path.exists() {
                warm
            } else {
                match ctx.manager.decompile_file(pid, warm.file_key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                }
            };
            if push_file_hits(&file, &mut locations, &mut seen_locs) {
                truncated = true;
                truncation_reason = Some(format!("References capped at {max_results} results"));
                cap_reached = true;
                break;
            }
        }
    }

    // Priority 3: cold units, strictly bounded by max_cold_units_per_request, max_request_ms,
    // and max_reference_results, decompiled via bounded OS threads (`std::thread::scope`) so we
    // never block global Rayon threads waiting on compute-lane actors (eliminating AB-BA deadlock).
    if !cap_reached && !cold_keys.is_empty() {
        if locations.len() >= max_results {
            truncated = true;
            truncation_reason = Some(format!("References capped at {max_results} results"));
        } else if max_cold == 0 {
            truncated = true;
            truncation_reason = Some(format!(
                "References bounded: skipped {} cold unit(s) (max_cold_units_per_request=0)",
                cold_keys.len()
            ));
        } else {
            let total_cold = cold_keys.len();
            let take_cold = total_cold.min(max_cold);
            if total_cold > max_cold {
                truncated = true;
                truncation_reason = Some(format!(
                    "References bounded: scanned {max_cold} of {total_cold} cold unit(s)"
                ));
            }
            let batch_stop = AtomicBool::new(false);
            let collected_count = AtomicUsize::new(locations.len());
            let chunk_size = 4usize;

            let eval_one = |key: FileKey| -> ColdOutcome {
                if cancel.load(Ordering::Relaxed) {
                    return ColdOutcome::Err(ProjectError::Cancelled);
                }
                if batch_stop.load(Ordering::Relaxed) {
                    return ColdOutcome::Stopped;
                }
                if started.elapsed().as_millis() >= max_ms {
                    return ColdOutcome::TimeBudget;
                }
                match ctx.manager.decompile_file(pid, key, true, cancel) {
                    Ok(file) => {
                        let hits = file
                            .nav
                            .spans
                            .iter()
                            .filter(|s| {
                                matcher.matches(s.target)
                                    && (include_decl || !is_decl_nav_kind(s.kind))
                            })
                            .count();
                        if collected_count.fetch_add(hits, Ordering::Relaxed) + hits > max_results {
                            batch_stop.store(true, Ordering::Relaxed);
                        }
                        ColdOutcome::File(file)
                    }
                    Err(e) => ColdOutcome::Err(e),
                }
            };

            for chunk in cold_keys.get(..take_cold).unwrap_or(&[]).chunks(chunk_size) {
                if cancel.load(Ordering::Relaxed) {
                    return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
                }
                if started.elapsed().as_millis() >= max_ms {
                    truncated = true;
                    truncation_reason =
                        Some(format!("References bounded after {max_ms} ms time budget"));
                    break;
                }
                if batch_stop.load(Ordering::Relaxed) || locations.len() >= max_results {
                    truncated = true;
                    truncation_reason = Some(format!("References capped at {max_results} results"));
                    break;
                }

                let chunk_results: Vec<ColdOutcome> = if let [only] = chunk {
                    vec![eval_one(*only)]
                } else {
                    let eval_ref = &eval_one;
                    thread::scope(|scope| {
                        let handles: Vec<_> = chunk
                            .iter()
                            .copied()
                            .map(|key| scope.spawn(move || eval_ref(key)))
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or(ColdOutcome::Stopped))
                            .collect()
                    })
                };

                for outcome in chunk_results {
                    match outcome {
                        ColdOutcome::File(file) => {
                            if push_file_hits(&file, &mut locations, &mut seen_locs) {
                                truncated = true;
                                truncation_reason =
                                    Some(format!("References capped at {max_results} results"));
                                batch_stop.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                        ColdOutcome::TimeBudget => {
                            truncated = true;
                            truncation_reason =
                                Some(format!("References bounded after {max_ms} ms time budget"));
                        }
                        ColdOutcome::Err(e) if is_fatal_loop_err(&e) => {
                            return Err(project_err_to_rpc(&e));
                        }
                        ColdOutcome::Stopped | ColdOutcome::Err(_) => {}
                    }
                }
            }
        }
    }

    locations.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(CollectedReferences {
        locations,
        truncated,
        truncation_reason,
    })
}

struct TargetMatcher {
    classes: HashSet<ClassId>,
    types: HashSet<TypeId>,
    fields: HashSet<FieldId>,
    methods: HashSet<MethodId>,
}

impl TargetMatcher {
    fn matches(&self, target: NavTarget) -> bool {
        match target {
            NavTarget::Class(c) => self.classes.contains(&c),
            NavTarget::Type(t) => self.types.contains(&t),
            NavTarget::Field(f) => self.fields.contains(&f),
            NavTarget::Method(m) => self.methods.contains(&m),
        }
    }
}

fn build_target_matcher(
    manager: &ProjectManager,
    pid: &ProjectId,
    target: NavTarget,
    include_overrides: bool,
) -> TargetMatcher {
    let mut matcher = TargetMatcher {
        classes: HashSet::new(),
        types: HashSet::new(),
        fields: HashSet::new(),
        methods: HashSet::new(),
    };
    match target {
        NavTarget::Class(cid) => {
            matcher.classes.insert(cid);
            if let Ok(info) = manager.describe_symbol(pid, NavTarget::Class(cid)) {
                if let Ok(outline) = manager.class_outline(pid, &info.descriptor) {
                    matcher.types.insert(outline.outline.type_id);
                }
            }
        }
        NavTarget::Type(ty) => {
            matcher.types.insert(ty);
            if let Ok(info) = manager.describe_symbol(pid, NavTarget::Type(ty)) {
                if let Some(cid) = info.declaring_class {
                    matcher.classes.insert(cid);
                }
            }
        }
        NavTarget::Field(fid) => {
            matcher.fields.insert(fid);
        }
        NavTarget::Method(mid) => {
            matcher.methods.insert(mid);
            if include_overrides {
                if let Ok(ovs) = manager.get_overrides(pid, mid) {
                    for ov in ovs {
                        matcher.methods.insert(ov);
                    }
                }
            }
        }
    }
    matcher
}

const fn is_decl_nav_kind(kind: NavKind) -> bool {
    matches!(
        kind,
        NavKind::DeclClass | NavKind::DeclField | NavKind::DeclMethod
    )
}

// ---------------------------------------------------------------------------
// hover
// ---------------------------------------------------------------------------

pub(crate) fn handle_hover<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = &cursor.file.project_id;
    let lang = if cursor.file.is_kotlin {
        "kotlin"
    } else {
        "java"
    };

    let mut md = String::new();
    let mut hover_range: Option<Range> = None;

    match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            hover_range = Some(cursor.file.line_index.range_to_lsp(span.start, span.end));
            if let Ok(info) = ctx.manager.describe_symbol(pid, span.target) {
                let kind_label = match span.target {
                    NavTarget::Class(_) | NavTarget::Type(_) => "class",
                    NavTarget::Field(_) => "field",
                    NavTarget::Method(_) => "method",
                };
                let _ = writeln!(md, "```{lang}\n{kind_label} {}\n```", info.printed_name);
                let _ = writeln!(md, "**DEX:** `{}`", info.descriptor);
                if info.printed_name != info.original_name {
                    let _ = writeln!(md, "\n**Renamed from:** `{}`", info.original_name);
                }
                if !info.is_defined {
                    let _ = writeln!(md, "\n*External / framework symbol*");
                }
                if let NavTarget::Method(mid) = span.target {
                    append_method_diagnostics_md(&mut md, &cursor.file, mid);
                }
                if let Some(comment) = &info.comment {
                    let _ = writeln!(md, "\n**Comment:**\n> {}", comment.replace('\n', "\n> "));
                }
            }
        }
        Some(CursorTarget::Local {
            span,
            method_descriptor,
            local_key,
        }) => {
            hover_range = Some(cursor.file.line_index.range_to_lsp(span.start, span.end));
            let ident = cursor.file.line_index.utf16_range_to_byte_slice(
                &cursor.file.text,
                span.start,
                span.end,
            );
            let role = if let Some(pidx) = span.param_index {
                format!("parameter #{pidx}")
            } else {
                "local".to_owned()
            };
            let _ = writeln!(md, "```{lang}\n({role}) {ident}\n```");
            let _ = writeln!(md, "**Key:** `{local_key}`");
            let _ = writeln!(md, "\n**Method:** `{method_descriptor}`");
            if let Some(ty) = span.ty {
                if let Ok(ty_info) = ctx.manager.describe_symbol(pid, NavTarget::Type(ty)) {
                    let _ = writeln!(md, "\n**Type:** `{}`", ty_info.descriptor);
                }
            }
        }
        Some(CursorTarget::Member { member, .. }) => {
            if let Some((nav_target, sel)) =
                member_target_at_decl_name(&cursor.file, cursor.position, *member)
            {
                hover_range = Some(sel);
                if let Ok(info) = ctx.manager.describe_symbol(pid, nav_target) {
                    let _ = writeln!(md, "```{lang}\n{}\n```", info.printed_name);
                    let _ = writeln!(md, "**DEX:** `{}`", info.descriptor);
                    if info.printed_name != info.original_name {
                        let _ = writeln!(md, "\n**Renamed from:** `{}`", info.original_name);
                    }
                    if let MemberKey::Method(mid) = *member {
                        append_method_diagnostics_md(&mut md, &cursor.file, mid);
                    }
                    if let Some(comment) = &info.comment {
                        let _ = writeln!(md, "\n**Comment:**\n> {}", comment.replace('\n', "\n> "));
                    }
                }
            }
        }
        None => {}
    }

    // Check deobfuscation fold records under the cursor or matching bytecode provenance.
    let matching_folds: Vec<_> = cursor
        .file
        .folds
        .iter()
        .filter(|f| {
            let span_match = f
                .span
                .is_some_and(|(s, e)| s <= cursor.utf16_offset && cursor.utf16_offset < e);
            let prov_match = cursor
                .bytecode_offset
                .is_some_and(|(m, at)| f.method == m && f.at == at);
            span_match || prov_match
        })
        .collect();
    for fold in matching_folds {
        if !md.is_empty() {
            md.push_str("\n---\n");
        }
        let _ = writeln!(
            md,
            "**Deobfuscation fold (`{}` @ `0x{:04x}`):**",
            fold.kind.name(),
            fold.at.0
        );
        if let Some(val) = &fold.value {
            let _ = writeln!(md, "- Value: `{}`", format_wire_value(val));
        }
        let _ = writeln!(md, "- Root: `{}`", format_fold_root(&fold.root));
        if let Some(assumption) = &fold.assumption {
            let _ = writeln!(md, "- Assumption: `{assumption}`");
        }
        if hover_range.is_none() {
            if let Some((s, e)) = fold.span {
                hover_range = Some(cursor.file.line_index.range_to_lsp(s, e));
            }
        }
    }

    // Check Android `resources.arsc` ID literal (`0x7fXXXXXX` or decimal `2130706432..=2147483647`)
    // under the cursor.
    if let Some((res_id, lit_range)) =
        extract_resource_id_at_position(&cursor.file.text, &cursor.file.line_index, cursor.position)
    {
        if let Ok(Some(entry)) = ctx.manager.resolve_resource(pid, res_id) {
            if !md.is_empty() {
                md.push_str("\n---\n");
            }
            let _ = writeln!(
                md,
                "**Android Resource:** `{}` (`0x{:08x}`)",
                entry.qualified_name(),
                entry.id
            );
            if let Some(val) = &entry.value {
                let clean: String = val
                    .chars()
                    .map(|c| match c {
                        '\r' | '\n' | '\t' => ' ',
                        '`' => '\'',
                        other => other,
                    })
                    .take(256)
                    .collect();
                let ellipsis = if val.chars().count() > 256 { "…" } else { "" };
                let _ = writeln!(md, "- Value: `{clean}{ellipsis}`");
            }
            let _ = writeln!(md, "- Package: `{}`", entry.package);
            if hover_range.is_none() {
                hover_range = Some(lit_range);
            }
        }
    }

    // Check offset-level user comment if bytecode provenance is known.
    if let Some((mid, cu)) = cursor.bytecode_offset {
        if let Ok(info) = ctx.manager.describe_symbol(pid, NavTarget::Method(mid)) {
            if let Ok(edits) = ctx.manager.get_edits(pid) {
                let offset_key = format!("{}@0x{:04x}", info.descriptor, cu.0);
                if let Some(note) = edits.comments.offsets.get(&offset_key) {
                    if !md.is_empty() {
                        md.push_str("\n---\n");
                    }
                    let _ = writeln!(
                        md,
                        "**Offset comment (`0x{:04x}`):**\n> {}",
                        cu.0,
                        note.replace('\n', "\n> ")
                    );
                }
            }
        }
    }

    if md.trim().is_empty() {
        return Ok(JsonValue::Null);
    }

    let mut members = vec![(
        "contents",
        JsonValue::object([
            ("kind", JsonValue::str("markdown")),
            ("value", JsonValue::str(md.trim_end())),
        ]),
    )];
    if let Some(r) = hover_range {
        members.push(("range", range_to_json(r)));
    }
    Ok(JsonValue::object(members))
}

fn append_method_diagnostics_md(md: &mut String, file: &MaterializedFile, mid: MethodId) {
    if let Some(rep) = file.methods.iter().find(|m| m.method == mid) {
        let _ = writeln!(
            md,
            "\n**Tier:** {} (`{}`)",
            rep.tier.number(),
            rep.tier.name()
        );
        if rep.hollowed {
            let _ = writeln!(md, "\n**Warning:** method appears hollowed by a packer");
        }
        if !rep.reasons.is_empty() {
            let rs: Vec<&str> = rep.reasons.iter().map(Box::as_ref).collect();
            let _ = writeln!(md, "\n**Fallback reasons:** `{}`", rs.join(", "));
        }
    }
    if let Some(verdict) = file.verdicts.iter().find(|v| v.method == mid) {
        match &verdict.verdict {
            Verdict::Accepted => {
                let _ = writeln!(md, "\n**Verifier:** accepted");
            }
            Verdict::AcceptedCanonical => {
                let _ = writeln!(md, "\n**Verifier:** accepted (canonical)");
            }
            Verdict::Rejected(rej) => {
                let _ = writeln!(md, "\n**Verifier:** rejected (`relower: {}`)", rej.kind);
            }
            Verdict::Unverified(u) => {
                let _ = writeln!(md, "\n**Verifier:** unverified (`{u}`)");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// documentHighlight
// ---------------------------------------------------------------------------

pub(crate) fn handle_document_highlight<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    let mut highlights = Vec::new();
    match &cursor.target {
        Some(CursorTarget::Local { span, .. }) => {
            for s in &cursor.file.local_nav {
                if s.method == span.method && s.local == span.local {
                    let kind = if s.is_decl {
                        highlight_kind::WRITE
                    } else {
                        highlight_kind::READ
                    };
                    highlights.push(JsonValue::object([
                        (
                            "range",
                            range_to_json(cursor.file.line_index.range_to_lsp(s.start, s.end)),
                        ),
                        ("kind", JsonValue::int(kind)),
                    ]));
                }
            }
        }
        Some(CursorTarget::Nav { span, .. }) => {
            let matcher = build_target_matcher(&ctx.manager, pid, span.target, false);
            for s in &cursor.file.nav.spans {
                if matcher.matches(s.target) {
                    let kind = if matches!(
                        s.kind,
                        NavKind::FieldWrite
                            | NavKind::DeclClass
                            | NavKind::DeclField
                            | NavKind::DeclMethod
                    ) {
                        highlight_kind::WRITE
                    } else {
                        highlight_kind::READ
                    };
                    highlights.push(JsonValue::object([
                        (
                            "range",
                            range_to_json(cursor.file.line_index.range_to_lsp(s.start, s.end)),
                        ),
                        ("kind", JsonValue::int(kind)),
                    ]));
                }
            }
        }
        _ => {}
    }

    Ok(JsonValue::Array(highlights))
}

// ---------------------------------------------------------------------------
// documentSymbol (hierarchical tree, non-empty name, strict selectionRange ⊆ range)
// ---------------------------------------------------------------------------

struct DocSymNode {
    start: u32,
    end: u32,
    name: String,
    detail: Option<String>,
    kind: i64,
    range: Range,
    selection_range: Range,
    children: Vec<DocSymNode>,
}

impl DocSymNode {
    fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("name", JsonValue::str(&self.name)),
            ("kind", JsonValue::int(self.kind)),
            ("range", range_to_json(self.range)),
            (
                "selectionRange",
                range_to_json(clamp_selection_range(self.range, self.selection_range)),
            ),
        ];
        if let Some(detail) = &self.detail {
            if !detail.is_empty() {
                members.push(("detail", JsonValue::str(detail)));
            }
        }
        if !self.children.is_empty() {
            members.push((
                "children",
                JsonValue::Array(self.children.iter().map(Self::to_json).collect()),
            ));
        }
        JsonValue::object(members)
    }
}

pub(crate) fn handle_document_symbol<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let uri = parse_text_doc_uri(params)?;
    let file = match ctx
        .manager
        .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
    {
        Ok(f) => f,
        Err(
            ProjectError::SymbolNotFound(_)
            | ProjectError::NotFound(_)
            | ProjectError::NoActiveProjects,
        ) => {
            return Ok(JsonValue::Array(Vec::new()));
        }
        Err(e) => return Err(project_err_to_rpc(&e)),
    };
    let pid = &file.project_id;

    // Cache class outlines for accurate SymbolKind (interface / enum / constant).
    let mut class_access_cache: HashMap<ClassId, AccessFlags> = HashMap::new();
    let mut field_access_cache: HashMap<FieldId, AccessFlags> = HashMap::new();

    // Collect declaration spans sorted by (start ASC, end DESC) so outer classes appear first.
    let mut decl_spans: Vec<(u32, u32, MemberKey)> = Vec::new();
    for sp in &file.source_map.spans {
        if file.source_map.is_synthesised(sp) {
            continue;
        }
        let mk = match sp.id {
            SpanId::Class(c) => MemberKey::Class(c),
            SpanId::Field(f) => MemberKey::Field(f),
            SpanId::Method(m) => MemberKey::Method(m),
            SpanId::Expr(_) => continue,
        };
        decl_spans.push((sp.start, sp.end, mk));
    }
    decl_spans.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    decl_spans.dedup();

    let mut nodes: Vec<DocSymNode> = Vec::with_capacity(decl_spans.len());
    for (start, end, mk) in decl_spans {
        let nav_target = member_key_to_nav(mk);
        let info = ctx.manager.describe_symbol(pid, nav_target).ok();
        let raw_name = info
            .as_ref()
            .map(|i| i.printed_name.as_ref())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                info.as_ref()
                    .map(|i| i.descriptor.as_ref())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("<symbol>");
        let name = raw_name.to_owned();
        let detail = info.as_ref().map(|i| i.descriptor.to_string());

        let kind = match mk {
            MemberKey::Class(cid) => {
                let acc = *class_access_cache.entry(cid).or_insert_with(|| {
                    info.as_ref()
                        .and_then(|i| ctx.manager.class_outline(pid, &i.descriptor).ok())
                        .map_or(AccessFlags::NONE, |o| {
                            for f in &o.outline.fields {
                                field_access_cache.insert(f.id, f.access);
                            }
                            o.outline.access
                        })
                });
                class_symbol_kind(acc)
            }
            MemberKey::Field(fid) => {
                let acc = field_access_cache
                    .get(&fid)
                    .copied()
                    .unwrap_or(AccessFlags::NONE);
                field_symbol_kind(acc)
            }
            MemberKey::Method(_) => {
                let orig = info
                    .as_ref()
                    .map_or(name.as_str(), |i| i.original_name.as_ref());
                method_symbol_kind(orig)
            }
        };

        let range = file.line_index.range_to_lsp(start, end);
        // Find matching declaration NavSpan strictly inside [start, end].
        let sel_nav = file.nav.spans.iter().find(|s| {
            s.start >= start
                && s.end <= end
                && match mk {
                    MemberKey::Class(c) => {
                        s.kind == NavKind::DeclClass && s.target == NavTarget::Class(c)
                    }
                    MemberKey::Field(f) => {
                        s.kind == NavKind::DeclField && s.target == NavTarget::Field(f)
                    }
                    MemberKey::Method(m) => {
                        s.kind == NavKind::DeclMethod && s.target == NavTarget::Method(m)
                    }
                }
        });
        let raw_sel = sel_nav.map_or_else(
            || single_line_head(range),
            |s| file.line_index.range_to_lsp(s.start, s.end),
        );
        let selection_range = clamp_selection_range(range, raw_sel);

        nodes.push(DocSymNode {
            start,
            end,
            name,
            detail,
            kind,
            range,
            selection_range,
            children: Vec::new(),
        });
    }

    // Build nested hierarchy: push nodes onto a stack of enclosing containers.
    let mut roots: Vec<DocSymNode> = Vec::new();
    for node in nodes {
        insert_doc_sym(&mut roots, node);
    }

    Ok(JsonValue::Array(
        roots.iter().map(DocSymNode::to_json).collect(),
    ))
}

fn insert_doc_sym(siblings: &mut Vec<DocSymNode>, node: DocSymNode) {
    if let Some(last) = siblings.last_mut() {
        if node.start >= last.start && node.end <= last.end {
            insert_doc_sym(&mut last.children, node);
            return;
        }
    }
    siblings.push(node);
}

// ---------------------------------------------------------------------------
// workspace/symbol (pure Level-1, 0 decompiles) + workspaceSymbol/resolve
// ---------------------------------------------------------------------------

struct RankedWorkspaceItem {
    rank: u8,
    name_len: usize,
    descriptor: String,
    json: JsonValue,
}

pub(crate) fn handle_workspace_symbol<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let query = params
        .and_then(|p| p.get("query"))
        .and_then(JsonValue::as_string)
        .unwrap_or_default();

    let projects = ctx.manager.list_projects();
    if projects.is_empty() {
        return Ok(JsonValue::Array(Vec::new()));
    }
    let multi_project = projects.len() > 1;
    let total_cap = 200usize;
    let per_project_cap = if multi_project {
        (total_cap / projects.len()).max(40)
    } else {
        total_cap
    };

    let resolve_support = ctx.client_caps().workspace_symbol_resolve_support;
    let mut merged: Vec<RankedWorkspaceItem> = Vec::new();
    for proj in &projects {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        let page = match ctx.manager.search_symbols(
            &proj.id,
            &query,
            SymbolKindFilter::All,
            per_project_cap,
            None,
        ) {
            Ok(p) => p,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        let Ok(src_root) = ctx.manager.cache().project_src_dir(proj.id.as_str()) else {
            continue;
        };
        let is_planned = matches!(proj.readiness, Readiness::Planned);
        let mut class_uri_cache: HashMap<ClassId, String> = HashMap::new();

        for m in page.items {
            let sym_uri = if let Some(cached) = class_uri_cache.get(&m.class_id) {
                cached.clone()
            } else {
                let computed = resolve_workspace_symbol_uri(
                    ctx,
                    proj,
                    &src_root,
                    is_planned,
                    m.class_id,
                    &m.descriptor,
                    cancel,
                )?;
                class_uri_cache.insert(m.class_id, computed.clone());
                computed
            };

            let container = if multi_project {
                if m.container.is_empty() {
                    format!("[{}]", proj.name)
                } else {
                    format!("[{}] {}", proj.name, m.container)
                }
            } else {
                m.container.to_string()
            };

            let (sym_kind_tag, sym_raw_id) = match m.id {
                SymbolId::Class(c) => ("class", c.0),
                SymbolId::Method(id) => ("method", id.0),
                SymbolId::Field(f) => ("field", f.0),
            };

            let data = JsonValue::object([
                ("projectId", JsonValue::str(proj.id.as_str())),
                ("classId", JsonValue::int(i64::from(m.class_id.0))),
                ("symbolKind", JsonValue::str(sym_kind_tag)),
                ("symbolId", JsonValue::int(i64::from(sym_raw_id))),
                ("descriptor", JsonValue::str(&m.descriptor)),
            ]);

            let location = if resolve_support {
                // LSP 3.17 `WorkspaceSymbol`: omit `range` when client supports `resolveSupport`
                // so editors invoke `workspaceSymbol/resolve` on selection.
                JsonValue::object([("uri", JsonValue::str(&sym_uri))])
            } else {
                location_to_json(&sym_uri, Range::default())
            };

            let mut members = vec![
                ("name", JsonValue::str(&m.printed_name)),
                ("kind", JsonValue::int(level1_symbol_kind(m.kind, &m.name))),
                ("location", location),
                ("data", data),
            ];
            if !container.is_empty() {
                members.push(("containerName", JsonValue::str(&container)));
            }

            merged.push(RankedWorkspaceItem {
                rank: m.rank,
                name_len: m.printed_name.len(),
                descriptor: m.descriptor.to_string(),
                json: JsonValue::object(members),
            });
        }
    }

    merged.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| a.name_len.cmp(&b.name_len))
            .then_with(|| a.descriptor.cmp(&b.descriptor))
    });
    merged.truncate(total_cap);

    Ok(JsonValue::Array(
        merged.into_iter().map(|r| r.json).collect(),
    ))
}

/// Computes a deterministic `<cache_root>/v1/projects/<id>/src/<sanitized_rel_path>` URI for a
/// Level-1 workspace symbol without ever decompiling or returning the raw `.apk`/`.dex` path.
fn resolve_workspace_symbol_uri<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    proj: &crate::project::ProjectSummary,
    src_root: &std::path::Path,
    is_planned: bool,
    class_id: ClassId,
    descriptor: &str,
    cancel: &AtomicBool,
) -> Result<String, RpcErrorObject> {
    if is_planned {
        match ctx
            .manager
            .planned_file_for_class(&proj.id, class_id, cancel)
        {
            Ok(planned) => {
                return Ok(ctx.client_uri_for_path(&planned.abs_path, &planned.uri));
            }
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => {}
        }
    }
    let cls_desc = descriptor.split_once("->").map_or(descriptor, |(c, _)| c);
    let ext = if proj.target == OutputTarget::Kotlin
        && proj.kotlin_class_count > 0
        && ctx
            .manager
            .class_outline(&proj.id, cls_desc)
            .ok()
            .is_some_and(|o| o.outline.has_kotlin)
    {
        "kt"
    } else {
        "java"
    };
    let rel = descriptor_to_level1_rel_path(cls_desc, ext);
    let abs_path = src_root.join(&rel);
    let default_uri = path_to_uri(&abs_path);
    Ok(ctx.client_uri_for_path(&abs_path, &default_uri))
}

/// Derives a sanitized relative path `<pkg>/<TopClass>.<ext>` from a DEX class descriptor.
fn descriptor_to_level1_rel_path(class_desc: &str, ext: &str) -> String {
    let trimmed = class_desc
        .trim_start_matches('[')
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(class_desc);
    let raw_rel = if let Some((pkg, simple)) = trimmed.rsplit_once('/') {
        let top = simple
            .split('$')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(simple);
        format!("{pkg}/{top}.{ext}")
    } else {
        let top = trimmed
            .split('$')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed);
        format!("{top}.{ext}")
    };
    sanitize_rel_path(&raw_rel)
}

pub(crate) fn handle_workspace_symbol_resolve<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let sym = params.ok_or_else(|| invalid_params("missing workspace symbol to resolve"))?;
    let data = sym
        .get("data")
        .ok_or_else(|| invalid_params("workspace symbol missing `data` payload"))?;
    let pid_str = data
        .get("projectId")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `data.projectId`"))?;
    let pid = ProjectId::parse(pid_str).map_err(|e| project_err_to_rpc(&e))?;
    let class_raw = data
        .get("classId")
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| invalid_params("missing `data.classId`"))?;
    let sym_kind = data
        .get("symbolKind")
        .and_then(JsonValue::as_string)
        .unwrap_or_else(|| "class".to_owned());
    let sym_raw = data
        .get("symbolId")
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(class_raw);

    let file = decompile_unit_by_class_respecting_open(ctx, &pid, ClassId(class_raw), cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    let target = match sym_kind.as_str() {
        "method" => NavTarget::Method(MethodId(sym_raw)),
        "field" => NavTarget::Field(FieldId(sym_raw)),
        _ => NavTarget::Class(ClassId(class_raw)),
    };
    let (_, sel_range) = find_target_ranges(&file, target);
    let resolved_uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);

    let mut out_members: Vec<(String, JsonValue)> = Vec::new();
    for (k, v) in sym.members() {
        if k == "location" {
            continue;
        }
        out_members.push((k.clone(), v.clone()));
    }
    out_members.push((
        "location".to_owned(),
        location_to_json(&resolved_uri, sel_range),
    ));
    Ok(JsonValue::Object(out_members))
}

// ---------------------------------------------------------------------------
// Call Hierarchy
// ---------------------------------------------------------------------------

pub(crate) fn handle_prepare_call_hierarchy<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    let method_id = match &cursor.target {
        Some(
            CursorTarget::Nav {
                span:
                    NavSpan {
                        target: NavTarget::Method(m),
                        ..
                    },
                ..
            }
            | CursorTarget::Member {
                member: MemberKey::Method(m),
                ..
            },
        ) => Some(*m),
        _ => cursor.enclosing_method,
    };

    let Some(mid) = method_id else {
        return Ok(JsonValue::Null);
    };
    let Some(item) = build_call_hierarchy_item(ctx, pid, mid, cancel)? else {
        return Ok(JsonValue::Null);
    };
    Ok(JsonValue::Array(vec![item]))
}

pub(crate) fn handle_call_hierarchy_incoming<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (pid, mid, desc) = parse_call_hierarchy_item_data(ctx, params)?;
    let max_results = ctx.opts.max_reference_results.max(1);
    let max_cold = ctx.opts.max_cold_units_per_request;
    let max_ms = u128::from(ctx.opts.max_request_ms);
    let cg = ctx
        .manager
        .get_call_graph(
            &pid,
            &desc,
            CallGraphDirection::Callers,
            1,
            max_results.max(100),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let mut callers: BTreeMap<MethodId, Vec<dexrs_model::CodeUnit>> = BTreeMap::new();
    for edge in &cg.edges {
        if edge.callee == mid {
            callers.entry(edge.caller).or_default().push(edge.at);
        }
    }

    let mut candidates = Vec::new();
    for (caller_mid, offsets) in callers {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        let info = match ctx
            .manager
            .describe_symbol(&pid, NavTarget::Method(caller_mid))
        {
            Ok(i) => i,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        let Some(caller_cid) = info.declaring_class else {
            continue;
        };
        candidates.push(((caller_mid, info, offsets), caller_cid));
    }

    let partitioned = partition_candidates_by_class(ctx, &pid, candidates, cancel)?;
    let started = Instant::now();
    let dexrs_reload = ctx.settings().dexrs_reload;
    let mut local_files: HashMap<FileKey, Arc<MaterializedFile>> = HashMap::new();
    let mut cold_used = 0usize;
    let mut out = Vec::new();
    let mut truncated = cg.truncated;
    let mut truncation_reason: Option<String> = if cg.truncated {
        Some("Incoming calls may be incomplete: call graph hit node limit".to_owned())
    } else {
        None
    };

    let build_incoming = |caller_mid: MethodId,
                          info: &crate::project::SymbolInfo,
                          offsets: &[dexrs_model::CodeUnit],
                          caller_file: &MaterializedFile|
     -> JsonValue {
        let (item_json, caller_sel) = call_item_from_file(ctx, &pid, caller_mid, info, caller_file);
        let from_ranges = find_call_site_ranges(caller_file, caller_mid, mid, offsets, caller_sel);
        JsonValue::object([
            ("from", item_json),
            (
                "fromRanges",
                JsonValue::Array(from_ranges.into_iter().map(range_to_json).collect()),
            ),
        ])
    };

    // Priority 1: open documents.
    let mut stopped = false;
    for ((caller_mid, info, offsets), key) in partitioned.open {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        if out.len() >= max_results {
            truncated = true;
            truncation_reason = Some(format!("Incoming calls capped at {max_results} results"));
            stopped = true;
            break;
        }
        if started.elapsed().as_millis() >= max_ms {
            truncated = true;
            truncation_reason = Some(format!(
                "Incoming calls bounded after {max_ms} ms time budget"
            ));
            stopped = true;
            break;
        }
        let file = if let Some(f) = local_files.get(&key) {
            Arc::clone(f)
        } else {
            let f = match ctx.manager.decompile_file(&pid, key, dexrs_reload, cancel) {
                Ok(f) => f,
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Err(_) => continue,
            };
            local_files.insert(key, Arc::clone(&f));
            f
        };
        out.push(build_incoming(caller_mid, &info, &offsets, &file));
    }

    // Priority 2: warm cached files.
    if !stopped {
        for ((caller_mid, info, offsets), key, warm) in partitioned.warm {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("Incoming calls capped at {max_results} results"));
                stopped = true;
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Incoming calls bounded after {max_ms} ms time budget"
                ));
                stopped = true;
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else if warm.abs_path.exists() {
                local_files.insert(key, Arc::clone(&warm));
                warm
            } else {
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_incoming(caller_mid, &info, &offsets, &file));
        }
    }

    // Priority 3: cold units.
    if !stopped {
        for ((caller_mid, info, offsets), key) in partitioned.cold {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("Incoming calls capped at {max_results} results"));
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Incoming calls bounded after {max_ms} ms time budget"
                ));
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else {
                if cold_used >= max_cold {
                    truncated = true;
                    truncation_reason =
                        Some(format!("Incoming calls bounded at {max_cold} cold unit(s)"));
                    break;
                }
                cold_used += 1;
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_incoming(caller_mid, &info, &offsets, &file));
        }
    }

    if truncated {
        if let Some(reason) = &truncation_reason {
            ctx.show_info(reason);
        }
    }

    Ok(JsonValue::Array(out))
}

pub(crate) fn handle_call_hierarchy_outgoing<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (pid, mid, desc) = parse_call_hierarchy_item_data(ctx, params)?;
    let max_results = ctx.opts.max_reference_results.max(1);
    let max_cold = ctx.opts.max_cold_units_per_request;
    let max_ms = u128::from(ctx.opts.max_request_ms);
    let cg = ctx
        .manager
        .get_call_graph(
            &pid,
            &desc,
            CallGraphDirection::Callees,
            1,
            max_results.max(100),
            cancel,
        )
        .map_err(|e| project_err_to_rpc(&e))?;

    let caller_info = ctx
        .manager
        .describe_symbol(&pid, NavTarget::Method(mid))
        .map_err(|e| project_err_to_rpc(&e))?;
    let caller_file = match caller_info.declaring_class {
        Some(cid) => match decompile_unit_by_class_respecting_open(ctx, &pid, cid, cancel) {
            Ok(f) => Some(f),
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => None,
        },
        None => None,
    };
    let caller_sel = caller_file.as_ref().map_or(Range::default(), |f| {
        find_target_ranges(f, NavTarget::Method(mid)).1
    });

    let mut callees: BTreeMap<MethodId, Vec<dexrs_model::CodeUnit>> = BTreeMap::new();
    for edge in &cg.edges {
        if edge.caller == mid {
            callees.entry(edge.callee).or_default().push(edge.at);
        }
    }

    let mut candidates = Vec::new();
    for (callee_mid, offsets) in callees {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        let info = match ctx
            .manager
            .describe_symbol(&pid, NavTarget::Method(callee_mid))
        {
            Ok(i) => i,
            Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
            Err(_) => continue,
        };
        let Some(callee_cid) = info.declaring_class else {
            continue;
        };
        candidates.push(((callee_mid, info, offsets), callee_cid));
    }

    let partitioned = partition_candidates_by_class(ctx, &pid, candidates, cancel)?;
    let started = Instant::now();
    let dexrs_reload = ctx.settings().dexrs_reload;
    let mut local_files: HashMap<FileKey, Arc<MaterializedFile>> = HashMap::new();
    let mut cold_used = 0usize;
    let mut out = Vec::new();
    let mut truncated = cg.truncated;
    let mut truncation_reason: Option<String> = if cg.truncated {
        Some("Outgoing calls may be incomplete: call graph hit node limit".to_owned())
    } else {
        None
    };

    let build_outgoing = |callee_mid: MethodId,
                          info: &crate::project::SymbolInfo,
                          offsets: &[dexrs_model::CodeUnit],
                          callee_file: &MaterializedFile|
     -> JsonValue {
        let (to_json, _) = call_item_from_file(ctx, &pid, callee_mid, info, callee_file);
        let from_ranges = match &caller_file {
            Some(cf) => find_call_site_ranges(cf, mid, callee_mid, offsets, caller_sel),
            None => vec![caller_sel],
        };
        JsonValue::object([
            ("to", to_json),
            (
                "fromRanges",
                JsonValue::Array(from_ranges.into_iter().map(range_to_json).collect()),
            ),
        ])
    };

    // Priority 1: open documents.
    let mut stopped = false;
    for ((callee_mid, info, offsets), key) in partitioned.open {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        if out.len() >= max_results {
            truncated = true;
            truncation_reason = Some(format!("Outgoing calls capped at {max_results} results"));
            stopped = true;
            break;
        }
        if started.elapsed().as_millis() >= max_ms {
            truncated = true;
            truncation_reason = Some(format!(
                "Outgoing calls bounded after {max_ms} ms time budget"
            ));
            stopped = true;
            break;
        }
        let file = if let Some(f) = local_files.get(&key) {
            Arc::clone(f)
        } else {
            let f = match ctx.manager.decompile_file(&pid, key, dexrs_reload, cancel) {
                Ok(f) => f,
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Err(_) => continue,
            };
            local_files.insert(key, Arc::clone(&f));
            f
        };
        out.push(build_outgoing(callee_mid, &info, &offsets, &file));
    }

    // Priority 2: warm cached files.
    if !stopped {
        for ((callee_mid, info, offsets), key, warm) in partitioned.warm {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("Outgoing calls capped at {max_results} results"));
                stopped = true;
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Outgoing calls bounded after {max_ms} ms time budget"
                ));
                stopped = true;
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else if warm.abs_path.exists() {
                local_files.insert(key, Arc::clone(&warm));
                warm
            } else {
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_outgoing(callee_mid, &info, &offsets, &file));
        }
    }

    // Priority 3: cold units.
    if !stopped {
        for ((callee_mid, info, offsets), key) in partitioned.cold {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("Outgoing calls capped at {max_results} results"));
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!(
                    "Outgoing calls bounded after {max_ms} ms time budget"
                ));
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else {
                if cold_used >= max_cold {
                    truncated = true;
                    truncation_reason =
                        Some(format!("Outgoing calls bounded at {max_cold} cold unit(s)"));
                    break;
                }
                cold_used += 1;
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            out.push(build_outgoing(callee_mid, &info, &offsets, &file));
        }
    }

    if truncated {
        if let Some(reason) = &truncation_reason {
            ctx.show_info(reason);
        }
    }

    Ok(JsonValue::Array(out))
}

fn parse_call_hierarchy_item_data<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> Result<(ProjectId, MethodId, String), RpcErrorObject> {
    let data = params
        .and_then(|p| p.get("item"))
        .and_then(|i| i.get("data"))
        .ok_or_else(|| invalid_params("missing `item.data`"))?;
    let pid_str = data
        .get("projectId")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `item.data.projectId`"))?;
    let pid = ProjectId::parse(pid_str).map_err(|e| project_err_to_rpc(&e))?;
    let desc = data
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `item.data.descriptor`"))?;
    // Always resolve `MethodId` authoritatively from the project symbol table rather than
    // trusting a client-supplied numeric ID.
    let mid = ctx
        .manager
        .resolve_method(&pid, &desc)
        .map_err(|e| project_err_to_rpc(&e))?;
    if let Some(raw_mid_val) = data.get("methodId") {
        let supplied = raw_mid_val
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| invalid_params("invalid `item.data.methodId`"))?;
        if supplied != mid.0 {
            return Err(invalid_params(format!(
                "`item.data.methodId` ({supplied}) does not match `{desc}`"
            )));
        }
    }
    Ok((pid, mid, desc))
}

fn build_call_hierarchy_item<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    mid: MethodId,
    cancel: &AtomicBool,
) -> Result<Option<JsonValue>, RpcErrorObject> {
    let info = ctx
        .manager
        .describe_symbol(pid, NavTarget::Method(mid))
        .map_err(|e| project_err_to_rpc(&e))?;
    let Some(cid) = info.declaring_class else {
        return Ok(None);
    };
    let file = decompile_unit_by_class_respecting_open(ctx, pid, cid, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    let (item, _) = call_item_from_file(ctx, pid, mid, &info, &file);
    Ok(Some(item))
}

fn call_item_from_file<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    mid: MethodId,
    info: &crate::project::SymbolInfo,
    file: &MaterializedFile,
) -> (JsonValue, Range) {
    let (range, sel) = find_target_ranges(file, NavTarget::Method(mid));
    let uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);
    let name = if info.printed_name.is_empty() {
        info.descriptor.as_ref()
    } else {
        info.printed_name.as_ref()
    };
    let item = JsonValue::object([
        ("name", JsonValue::str(name)),
        (
            "kind",
            JsonValue::int(method_symbol_kind(&info.original_name)),
        ),
        ("detail", JsonValue::str(&info.descriptor)),
        ("uri", JsonValue::str(&uri)),
        ("range", range_to_json(range)),
        ("selectionRange", range_to_json(sel)),
        (
            "data",
            JsonValue::object([
                ("projectId", JsonValue::str(pid.as_str())),
                ("methodId", JsonValue::int(i64::from(mid.0))),
                ("descriptor", JsonValue::str(&info.descriptor)),
            ]),
        ),
    ]);
    (item, sel)
}

fn find_call_site_ranges(
    caller_file: &MaterializedFile,
    caller_mid: MethodId,
    callee_mid: MethodId,
    offsets: &[dexrs_model::CodeUnit],
    fallback: Range,
) -> Vec<Range> {
    let mut ranges = Vec::new();
    let method_span = caller_file
        .source_map
        .spans_of(SpanId::Method(caller_mid))
        .next()
        .copied();

    // 1. Prefer NavSpan Call occurrences of `callee_mid` inside `caller_mid`'s span.
    for nav in &caller_file.nav.spans {
        if nav.kind == NavKind::Call && nav.target == NavTarget::Method(callee_mid) {
            if let Some(ms) = method_span {
                if nav.start < ms.start || nav.end > ms.end {
                    continue;
                }
            }
            let r = caller_file.line_index.range_to_lsp(nav.start, nav.end);
            if !ranges.contains(&r) {
                ranges.push(r);
            }
        }
    }

    // 2. Fallback to provenance expression spans matching call offsets.
    if ranges.is_empty() {
        for &cu in offsets {
            for sp in &caller_file.source_map.spans {
                if let SpanId::Expr(prov) = sp.id {
                    if prov.method == caller_mid && prov.at == cu {
                        let r = caller_file.line_index.range_to_lsp(sp.start, sp.end);
                        if !ranges.contains(&r) {
                            ranges.push(r);
                        }
                    }
                }
            }
        }
    }

    if ranges.is_empty() {
        ranges.push(fallback);
    }
    ranges
}

// ---------------------------------------------------------------------------
// Type Hierarchy
// ---------------------------------------------------------------------------

pub(crate) fn handle_prepare_type_hierarchy<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    let class_id = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => match span.target {
            NavTarget::Class(cid) => Some(cid),
            NavTarget::Type(ty) => ctx
                .manager
                .describe_symbol(pid, NavTarget::Type(ty))
                .ok()
                .and_then(|i| i.declaring_class),
            _ => cursor.enclosing_class,
        },
        Some(CursorTarget::Member {
            member: MemberKey::Class(cid),
            ..
        }) => Some(*cid),
        _ => cursor.enclosing_class,
    };

    let Some(cid) = class_id else {
        return Ok(JsonValue::Null);
    };
    let item = build_type_hierarchy_item(ctx, pid, cid, cancel)?;
    Ok(JsonValue::Array(vec![item]))
}

pub(crate) fn handle_type_hierarchy_supertypes<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    handle_type_hierarchy_step(ctx, params, HierarchyDirection::Supertypes, cancel)
}

pub(crate) fn handle_type_hierarchy_subtypes<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    handle_type_hierarchy_step(ctx, params, HierarchyDirection::Subtypes, cancel)
}

fn handle_type_hierarchy_step<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    direction: HierarchyDirection,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let data = params
        .and_then(|p| p.get("item"))
        .and_then(|i| i.get("data"))
        .ok_or_else(|| invalid_params("missing `item.data`"))?;
    let pid_str = data
        .get("projectId")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `item.data.projectId`"))?;
    let pid = ProjectId::parse(pid_str).map_err(|e| project_err_to_rpc(&e))?;
    let desc = data
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `item.data.descriptor`"))?;

    let hier = ctx
        .manager
        .get_type_hierarchy(&pid, &desc, direction, 1)
        .map_err(|e| project_err_to_rpc(&e))?;

    let nodes = match direction {
        HierarchyDirection::Subtypes => &hier.subtypes,
        HierarchyDirection::Supertypes | HierarchyDirection::Both => &hier.supertypes,
    };

    let candidates: Vec<(ClassId, ClassId)> = nodes
        .iter()
        .filter_map(|n| n.class_id.map(|cid| (cid, cid)))
        .collect();
    let partitioned = partition_candidates_by_class(ctx, &pid, candidates, cancel)?;

    let started = Instant::now();
    let max_results = ctx.opts.max_reference_results.max(1);
    let max_cold = ctx.opts.max_cold_units_per_request;
    let max_ms = u128::from(ctx.opts.max_request_ms);
    let dexrs_reload = ctx.settings().dexrs_reload;
    let mut local_files: HashMap<FileKey, Arc<MaterializedFile>> = HashMap::new();
    let mut cold_used = 0usize;
    let mut out = Vec::new();
    let mut truncated = false;
    let mut truncation_reason: Option<String> = None;
    let label = match direction {
        HierarchyDirection::Subtypes => "Subtypes",
        HierarchyDirection::Supertypes | HierarchyDirection::Both => "Supertypes",
    };

    // Priority 1: open documents.
    let mut stopped = false;
    for (cid, key) in partitioned.open {
        if cancel.load(Ordering::Relaxed) {
            return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
        }
        if out.len() >= max_results {
            truncated = true;
            truncation_reason = Some(format!("{label} capped at {max_results} results"));
            stopped = true;
            break;
        }
        if started.elapsed().as_millis() >= max_ms {
            truncated = true;
            truncation_reason = Some(format!("{label} bounded after {max_ms} ms time budget"));
            stopped = true;
            break;
        }
        let file = if let Some(f) = local_files.get(&key) {
            Arc::clone(f)
        } else {
            let f = match ctx.manager.decompile_file(&pid, key, dexrs_reload, cancel) {
                Ok(f) => f,
                Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                Err(_) => continue,
            };
            local_files.insert(key, Arc::clone(&f));
            f
        };
        match build_type_hierarchy_item_from_file(ctx, &pid, cid, &file) {
            Ok(item) => out.push(item),
            Err(err) if err.code == REQUEST_CANCELLED || err.code == CONTENT_MODIFIED => {
                return Err(err);
            }
            Err(_) => {}
        }
    }

    // Priority 2: warm cached files.
    if !stopped {
        for (cid, key, warm) in partitioned.warm {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("{label} capped at {max_results} results"));
                stopped = true;
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!("{label} bounded after {max_ms} ms time budget"));
                stopped = true;
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else if warm.abs_path.exists() {
                local_files.insert(key, Arc::clone(&warm));
                warm
            } else {
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            match build_type_hierarchy_item_from_file(ctx, &pid, cid, &file) {
                Ok(item) => out.push(item),
                Err(err) if err.code == REQUEST_CANCELLED || err.code == CONTENT_MODIFIED => {
                    return Err(err);
                }
                Err(_) => {}
            }
        }
    }

    // Priority 3: cold units.
    if !stopped {
        for (cid, key) in partitioned.cold {
            if cancel.load(Ordering::Relaxed) {
                return Err(RpcErrorObject::new(REQUEST_CANCELLED, "request cancelled"));
            }
            if out.len() >= max_results {
                truncated = true;
                truncation_reason = Some(format!("{label} capped at {max_results} results"));
                break;
            }
            if started.elapsed().as_millis() >= max_ms {
                truncated = true;
                truncation_reason = Some(format!("{label} bounded after {max_ms} ms time budget"));
                break;
            }
            let file = if let Some(f) = local_files.get(&key) {
                Arc::clone(f)
            } else {
                if cold_used >= max_cold {
                    truncated = true;
                    truncation_reason = Some(format!("{label} bounded at {max_cold} cold unit(s)"));
                    break;
                }
                cold_used += 1;
                let f = match ctx.manager.decompile_file(&pid, key, true, cancel) {
                    Ok(f) => f,
                    Err(e) if is_fatal_loop_err(&e) => return Err(project_err_to_rpc(&e)),
                    Err(_) => continue,
                };
                local_files.insert(key, Arc::clone(&f));
                f
            };
            match build_type_hierarchy_item_from_file(ctx, &pid, cid, &file) {
                Ok(item) => out.push(item),
                Err(err) if err.code == REQUEST_CANCELLED || err.code == CONTENT_MODIFIED => {
                    return Err(err);
                }
                Err(_) => {}
            }
        }
    }

    if truncated {
        if let Some(reason) = &truncation_reason {
            ctx.show_info(reason);
        }
    }

    Ok(JsonValue::Array(out))
}

fn build_type_hierarchy_item<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    cid: ClassId,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let file = decompile_unit_by_class_respecting_open(ctx, pid, cid, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    build_type_hierarchy_item_from_file(ctx, pid, cid, &file)
}

fn build_type_hierarchy_item_from_file<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    pid: &ProjectId,
    cid: ClassId,
    file: &MaterializedFile,
) -> Result<JsonValue, RpcErrorObject> {
    let info = ctx
        .manager
        .describe_symbol(pid, NavTarget::Class(cid))
        .map_err(|e| project_err_to_rpc(&e))?;
    let kind = ctx
        .manager
        .class_outline(pid, &info.descriptor)
        .map_or(symbol_kind::CLASS, |o| class_symbol_kind(o.outline.access));
    let (range, sel) = find_target_ranges(file, NavTarget::Class(cid));
    let uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);
    let name = if info.printed_name.is_empty() {
        info.descriptor.as_ref()
    } else {
        info.printed_name.as_ref()
    };

    Ok(JsonValue::object([
        ("name", JsonValue::str(name)),
        ("kind", JsonValue::int(kind)),
        ("detail", JsonValue::str(&info.descriptor)),
        ("uri", JsonValue::str(&uri)),
        ("range", range_to_json(range)),
        ("selectionRange", range_to_json(sel)),
        (
            "data",
            JsonValue::object([
                ("projectId", JsonValue::str(pid.as_str())),
                ("classId", JsonValue::int(i64::from(cid.0))),
                ("descriptor", JsonValue::str(&info.descriptor)),
            ]),
        ),
    ]))
}

// ---------------------------------------------------------------------------
// inlayHint, codeLens, codeAction, executeCommand
// ---------------------------------------------------------------------------

pub(crate) fn handle_inlay_hint<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    if !ctx.settings().inlay_hints {
        return Ok(JsonValue::Array(Vec::new()));
    }
    let uri = parse_text_doc_uri(params)?;
    let req_range = params
        .and_then(|p| p.get("range"))
        .and_then(range_from_json);
    let file = match ctx
        .manager
        .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
    {
        Ok(f) => f,
        Err(
            ProjectError::SymbolNotFound(_)
            | ProjectError::NotFound(_)
            | ProjectError::NoActiveProjects,
        ) => {
            return Ok(JsonValue::Array(Vec::new()));
        }
        Err(e) => return Err(project_err_to_rpc(&e)),
    };

    let in_range =
        |pos: Position| -> bool { req_range.is_none_or(|r| pos >= r.start && pos <= r.end) };

    let mut hints = Vec::new();

    // 1. Deobfuscation folds within the requested viewport.
    for fold in &file.folds {
        let Some((_, end)) = fold.span else {
            continue;
        };
        let pos = file.line_index.offset_to_position(end);
        if !in_range(pos) {
            continue;
        }
        let label = match &fold.assumption {
            Some(a) => format!(" /* {}: {a} */", fold.kind.name()),
            None => format!(" /* {} */", fold.kind.name()),
        };
        let tooltip = format!("Folded from `{}`", format_fold_root(&fold.root));
        hints.push(JsonValue::object([
            ("position", position_to_json(pos)),
            ("label", JsonValue::str(&label)),
            ("kind", JsonValue::int(inlay_hint_kind::TYPE)),
            ("tooltip", JsonValue::str(&tooltip)),
            ("paddingLeft", JsonValue::Bool(true)),
        ]));
    }

    // 2. Degraded tier / hollowed hints on method declarations.
    for m in &file.methods {
        if !matches!(m.tier, Tier::Listing | Tier::Bytecode) && !m.hollowed {
            continue;
        }
        let (_, sel) = find_target_ranges(&file, NavTarget::Method(m.method));
        if !in_range(sel.end) {
            continue;
        }
        let label = if m.hollowed {
            " [hollowed]".to_owned()
        } else {
            format!(" [Tier {}]", m.tier.number())
        };
        hints.push(JsonValue::object([
            ("position", position_to_json(sel.end)),
            ("label", JsonValue::str(&label)),
            ("kind", JsonValue::int(inlay_hint_kind::TYPE)),
            ("paddingLeft", JsonValue::Bool(true)),
        ]));
    }

    // 3. Verifier rejection hints.
    for v in &file.verdicts {
        if let Verdict::Rejected(rej) = &v.verdict {
            let (_, sel) = find_target_ranges(&file, NavTarget::Method(v.method));
            if !in_range(sel.end) {
                continue;
            }
            hints.push(JsonValue::object([
                ("position", position_to_json(sel.end)),
                (
                    "label",
                    JsonValue::str(&format!(" [relower: {}]", rej.kind)),
                ),
                ("kind", JsonValue::int(inlay_hint_kind::TYPE)),
                ("paddingLeft", JsonValue::Bool(true)),
            ]));
        }
    }

    // 4. Android `resources.arsc` ID inline hints (`0x7fXXXXXX` / `2130706432..=2147483647`).
    let res_sites = scan_resource_ids_in_range(&file.text, &file.line_index, req_range, 64);
    if !res_sites.is_empty() {
        let mut unique_ids: Vec<u32> = res_sites.iter().map(|&(id, _)| id).collect();
        unique_ids.sort_unstable();
        unique_ids.dedup();
        if let Ok(resolved) = ctx
            .manager
            .resolve_resources_batch(&file.project_id, &unique_ids)
        {
            if !resolved.is_empty() {
                let by_id: HashMap<u32, _> = resolved.into_iter().map(|e| (e.id, e)).collect();
                for (res_id, end_pos) in res_sites {
                    let Some(entry) = by_id.get(&res_id) else {
                        continue;
                    };
                    let label = match &entry.value {
                        Some(val) if !val.is_empty() => {
                            let clean = val.replace(['\r', '\n', '\t'], " ");
                            let truncated: String = clean.chars().take(40).collect();
                            let ellipsis = if clean.chars().count() > 40 {
                                "…"
                            } else {
                                ""
                            };
                            format!(
                                " /* {} = \"{truncated}{ellipsis}\" */",
                                entry.qualified_name()
                            )
                        }
                        _ => format!(" /* {} */", entry.qualified_name()),
                    };
                    let tooltip = match &entry.value {
                        Some(val) => {
                            format!("{} (0x{:08x}) = {val}", entry.qualified_name(), entry.id)
                        }
                        None => format!("{} (0x{:08x})", entry.qualified_name(), entry.id),
                    };
                    hints.push(JsonValue::object([
                        ("position", position_to_json(end_pos)),
                        ("label", JsonValue::str(&label)),
                        ("kind", JsonValue::int(inlay_hint_kind::TYPE)),
                        ("tooltip", JsonValue::str(&tooltip)),
                        ("paddingLeft", JsonValue::Bool(true)),
                    ]));
                }
            }
        }
    }

    Ok(JsonValue::Array(hints))
}

/// Checks whether `b` can be part of an identifier or numeric token in Java/Kotlin (treating
/// non-ASCII UTF-8 bytes as identifier characters so `α0x7f010001` never false-matches).
const fn is_num_boundary_char(b: u8) -> bool {
    !b.is_ascii() || b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// Parses an Android app resource ID literal (`0x7fXXXXXX` or decimal `2130706432..=2147483647`).
fn parse_android_res_id_token(tok: &str) -> Option<u32> {
    let val = if let Some(hex) = tok.strip_prefix("0x").or_else(|| tok.strip_prefix("0X")) {
        if hex.len() != 8 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()?
    } else if tok.len() == 10 && tok.bytes().all(|b| b.is_ascii_digit()) {
        tok.parse::<u32>().ok()?
    } else {
        return None;
    };
    (0x7f00_0000..=0x7fff_ffff).contains(&val).then_some(val)
}

/// Converts a UTF-8 byte offset within `line_str` to its LSP UTF-16 code-unit column.
fn byte_col_to_utf16(line_str: &str, byte_col: usize) -> u32 {
    if line_str.is_ascii() {
        return u32::try_from(byte_col.min(line_str.len())).unwrap_or(u32::MAX);
    }
    let prefix = line_str
        .get(..byte_col.min(line_str.len()))
        .unwrap_or(line_str);
    u32::try_from(prefix.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// Scans one line of Java/Kotlin source for Android resource ID literals outside string
/// literals, char literals, `//` line comments, and inline `/* ... */` block comments.
/// Calls `on_hit(res_id, start_utf16, end_utf16)` for each hit; returning `true` stops early.
fn scan_line_resource_ids(line_str: &str, mut on_hit: impl FnMut(u32, u32, u32) -> bool) {
    let bytes = line_str.as_bytes();
    let mut i = 0usize;
    let mut in_str = false;
    let mut in_char = false;
    let mut in_block_comment = false;

    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else { break };
        if in_block_comment {
            if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if in_str {
            if b == b'\\' {
                i = i.saturating_add(2);
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if in_char {
            if b == b'\\' {
                i = i.saturating_add(2);
                continue;
            }
            if b == b'\'' {
                in_char = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_char = true;
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            break;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b.is_ascii_digit()
            && (i == 0 || !bytes.get(i - 1).copied().is_some_and(is_num_boundary_char))
        {
            let start = i;
            let mut end = i;
            while let Some(&c) = bytes.get(end) {
                if is_num_boundary_char(c) {
                    end += 1;
                } else {
                    break;
                }
            }
            if let Some(tok) = line_str.get(start..end) {
                if let Some(id) = parse_android_res_id_token(tok) {
                    let start_u16 = byte_col_to_utf16(line_str, start);
                    let end_u16 = byte_col_to_utf16(line_str, end);
                    if on_hit(id, start_u16, end_u16) {
                        return;
                    }
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
}

/// Extracts an Android resource ID literal at LSP cursor `pos` (in UTF-16 code units), if present.
fn extract_resource_id_at_position(
    text: &str,
    line_index: &crate::line_index::LineIndex,
    pos: Position,
) -> Option<(u32, Range)> {
    let line_str = line_index.line_text(text, pos.line as usize)?;
    let target_col = pos.character;
    let mut found = None;
    scan_line_resource_ids(line_str, |id, start_u16, end_u16| {
        if target_col >= start_u16 && target_col <= end_u16 {
            found = Some((
                id,
                Range {
                    start: Position {
                        line: pos.line,
                        character: start_u16,
                    },
                    end: Position {
                        line: pos.line,
                        character: end_u16,
                    },
                },
            ));
            return true;
        }
        false
    });
    found
}

/// Scans visible lines in `req_range` for Android resource ID literals (`0x7fXXXXXX` or
/// `2130706432..=2147483647`), returning up to `max_hits` `(res_id, end_position)` pairs in
/// exact LSP UTF-16 coordinates.
fn scan_resource_ids_in_range(
    text: &str,
    line_index: &crate::line_index::LineIndex,
    req_range: Option<Range>,
    max_hits: usize,
) -> Vec<(u32, Position)> {
    let total_lines = line_index.line_byte_starts().len();
    let start_line = req_range.map_or(0, |r| (r.start.line as usize).min(total_lines));
    let end_line = req_range
        .map_or(total_lines, |r| (r.end.line as usize).saturating_add(1))
        .min(total_lines);
    let mut hits = Vec::new();

    for line_idx in start_line..end_line {
        if hits.len() >= max_hits {
            break;
        }
        let Some(line_str) = line_index.line_text(text, line_idx) else {
            continue;
        };
        scan_line_resource_ids(line_str, |id, _start_u16, end_u16| {
            let end_pos = Position {
                line: line_idx as u32,
                character: end_u16,
            };
            if req_range.is_none_or(|r| end_pos >= r.start && end_pos <= r.end) {
                hits.push((id, end_pos));
            }
            hits.len() >= max_hits
        });
    }
    hits
}

pub(crate) fn handle_code_lens<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    if !ctx.settings().code_lens {
        return Ok(JsonValue::Array(Vec::new()));
    }
    let uri = parse_text_doc_uri(params)?;
    let file = match ctx
        .manager
        .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
    {
        Ok(f) => f,
        Err(
            ProjectError::SymbolNotFound(_)
            | ProjectError::NotFound(_)
            | ProjectError::NoActiveProjects,
        ) => {
            return Ok(JsonValue::Array(Vec::new()));
        }
        Err(e) => return Err(project_err_to_rpc(&e)),
    };
    let pid = &file.project_id;
    let doc_uri = ctx.client_uri_for_path(&file.abs_path, &file.uri);

    let mut lenses = Vec::new();
    let mut seen_classes: HashSet<ClassId> = HashSet::new();
    let mut seen_methods: HashSet<MethodId> = HashSet::new();

    for sp in &file.source_map.spans {
        if file.source_map.is_synthesised(sp) {
            continue;
        }
        match sp.id {
            SpanId::Class(cid) if seen_classes.insert(cid) => {
                let (_, sel) = find_target_ranges(&file, NavTarget::Class(cid));
                if let Ok(xrefs) =
                    ctx.manager
                        .get_xrefs_by_id(pid, XrefTarget::Class(cid), false, 1, None)
                {
                    let title = if xrefs.total == 1 {
                        "1 reference".to_owned()
                    } else {
                        format!("{} references", xrefs.total)
                    };
                    lenses.push(JsonValue::object([
                        ("range", range_to_json(sel)),
                        (
                            "command",
                            JsonValue::object([
                                ("title", JsonValue::str(&title)),
                                ("command", JsonValue::str("dexrs.references")),
                                (
                                    "arguments",
                                    JsonValue::Array(vec![
                                        JsonValue::str(&doc_uri),
                                        JsonValue::int(i64::from(sel.start.line)),
                                        JsonValue::int(i64::from(sel.start.character)),
                                    ]),
                                ),
                            ]),
                        ),
                    ]));
                }
                if let Ok(info) = ctx.manager.describe_symbol(pid, NavTarget::Class(cid)) {
                    if let Ok(outline) = ctx.manager.class_outline(pid, &info.descriptor) {
                        if let Ok(impls) = ctx
                            .manager
                            .get_implementations(pid, outline.outline.type_id)
                        {
                            if !impls.is_empty() {
                                let title = if impls.len() == 1 {
                                    "1 implementation".to_owned()
                                } else {
                                    format!("{} implementations", impls.len())
                                };
                                lenses.push(JsonValue::object([
                                    ("range", range_to_json(sel)),
                                    (
                                        "command",
                                        JsonValue::object([
                                            ("title", JsonValue::str(&title)),
                                            ("command", JsonValue::str("dexrs.implementations")),
                                            (
                                                "arguments",
                                                JsonValue::Array(vec![
                                                    JsonValue::str(&doc_uri),
                                                    JsonValue::int(i64::from(sel.start.line)),
                                                    JsonValue::int(i64::from(sel.start.character)),
                                                ]),
                                            ),
                                        ]),
                                    ),
                                ]));
                            }
                        }
                    }
                }
            }
            SpanId::Method(mid) if seen_methods.insert(mid) => {
                let (_, sel) = find_target_ranges(&file, NavTarget::Method(mid));
                if let Ok(xrefs) =
                    ctx.manager
                        .get_xrefs_by_id(pid, XrefTarget::Method(mid), false, 1, None)
                {
                    let title = if xrefs.total == 1 {
                        "1 reference".to_owned()
                    } else {
                        format!("{} references", xrefs.total)
                    };
                    lenses.push(JsonValue::object([
                        ("range", range_to_json(sel)),
                        (
                            "command",
                            JsonValue::object([
                                ("title", JsonValue::str(&title)),
                                ("command", JsonValue::str("dexrs.references")),
                                (
                                    "arguments",
                                    JsonValue::Array(vec![
                                        JsonValue::str(&doc_uri),
                                        JsonValue::int(i64::from(sel.start.line)),
                                        JsonValue::int(i64::from(sel.start.character)),
                                    ]),
                                ),
                            ]),
                        ),
                    ]));
                }
                if let Ok(info) = ctx.manager.describe_symbol(pid, NavTarget::Method(mid)) {
                    lenses.push(JsonValue::object([
                        ("range", range_to_json(sel)),
                        (
                            "command",
                            JsonValue::object([
                                ("title", JsonValue::str("Smali")),
                                ("command", JsonValue::str("dexrs.viewSmali")),
                                (
                                    "arguments",
                                    JsonValue::Array(vec![
                                        JsonValue::str(pid.as_str()),
                                        JsonValue::str(&info.descriptor),
                                    ]),
                                ),
                            ]),
                        ),
                    ]));
                }
            }
            _ => {}
        }
    }

    Ok(JsonValue::Array(lenses))
}

pub(crate) fn handle_code_action<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let uri = parse_text_doc_uri(params)?;
    let start_pos = params
        .and_then(|p| p.get("range"))
        .and_then(range_from_json)
        .map_or(Position::default(), |r| r.start);

    let cursor = resolve_uri_position(ctx, &uri, start_pos, cancel)?;
    let pid = &cursor.file.project_id;
    let doc_uri = ctx.client_uri_for_path(&cursor.file.abs_path, &uri);
    let only_kinds: Option<Vec<String>> = params
        .and_then(|p| p.get("context"))
        .and_then(|c| c.get("only"))
        .filter(|v| v.is_array())
        .map(|v| v.items().iter().filter_map(JsonValue::as_string).collect());

    // Pick best target descriptor & comment kind under cursor.
    let (comment_kind_str, target_desc): (&str, String) = match &cursor.target {
        Some(CursorTarget::Nav {
            span, descriptor, ..
        }) => {
            let ck = match span.target {
                NavTarget::Class(_) | NavTarget::Type(_) => "class",
                NavTarget::Field(_) => "field",
                NavTarget::Method(_) => "method",
            };
            (ck, descriptor.to_string())
        }
        Some(CursorTarget::Member {
            member, descriptor, ..
        }) => {
            let ck = match member {
                MemberKey::Class(_) => "class",
                MemberKey::Field(_) => "field",
                MemberKey::Method(_) => "method",
            };
            (ck, descriptor.to_string())
        }
        _ => {
            if let Some((mid, cu)) = cursor.bytecode_offset {
                let mdesc = ctx
                    .manager
                    .describe_symbol(pid, NavTarget::Method(mid))
                    .map_or_else(|_| String::new(), |i| i.descriptor.to_string());
                ("offset", format!("{mdesc}@0x{:04x}", cu.0))
            } else if let Some(mid) = cursor.enclosing_method {
                let mdesc = ctx
                    .manager
                    .describe_symbol(pid, NavTarget::Method(mid))
                    .map_or_else(|_| String::new(), |i| i.descriptor.to_string());
                ("method", mdesc)
            } else {
                let cdesc = ctx
                    .manager
                    .describe_symbol(pid, NavTarget::Class(cursor.file.top_class))
                    .map_or_else(|_| String::new(), |i| i.descriptor.to_string());
                ("class", cdesc)
            }
        }
    };

    let mut actions = Vec::new();

    if !target_desc.is_empty() {
        actions.push(JsonValue::object([
            ("title", JsonValue::str("Dexrs: View Smali")),
            ("kind", JsonValue::str("source")),
            (
                "command",
                JsonValue::object([
                    ("title", JsonValue::str("Dexrs: View Smali")),
                    ("command", JsonValue::str("dexrs.viewSmali")),
                    (
                        "arguments",
                        JsonValue::Array(vec![
                            JsonValue::str(pid.as_str()),
                            JsonValue::str(&target_desc),
                        ]),
                    ),
                ]),
            ),
        ]));

        // Never emit a destructive "Set Comment" action with empty string `""`; only offer
        // "Clear Comment" when a user comment actually exists on this symbol.
        let has_existing_comment =
            ctx.manager
                .get_edits(pid)
                .ok()
                .is_some_and(|edits| match comment_kind_str {
                    "class" => edits.comments.classes.contains_key(&target_desc),
                    "field" => edits.comments.fields.contains_key(&target_desc),
                    "method" => edits.comments.methods.contains_key(&target_desc),
                    "offset" => edits.comments.offsets.contains_key(&target_desc),
                    _ => false,
                });
        if has_existing_comment {
            actions.push(JsonValue::object([
                ("title", JsonValue::str("Dexrs: Clear Comment")),
                ("kind", JsonValue::str("source")),
                (
                    "command",
                    JsonValue::object([
                        ("title", JsonValue::str("Dexrs: Clear Comment")),
                        ("command", JsonValue::str("dexrs.setComment")),
                        (
                            "arguments",
                            JsonValue::Array(vec![
                                JsonValue::str(pid.as_str()),
                                JsonValue::str(comment_kind_str),
                                JsonValue::str(&target_desc),
                                JsonValue::str(""),
                            ]),
                        ),
                    ]),
                ),
            ]));
        }

        actions.push(JsonValue::object([
            ("title", JsonValue::str("Dexrs: Copy DEX Descriptor")),
            ("kind", JsonValue::str("source")),
            (
                "command",
                JsonValue::object([
                    ("title", JsonValue::str("Dexrs: Copy DEX Descriptor")),
                    ("command", JsonValue::str("dexrs.copyDescriptor")),
                    (
                        "arguments",
                        JsonValue::Array(vec![JsonValue::str(&target_desc)]),
                    ),
                ]),
            ),
        ]));
    }

    actions.push(JsonValue::object([
        (
            "title",
            JsonValue::str("Dexrs: References (including overrides)"),
        ),
        ("kind", JsonValue::str("source")),
        (
            "command",
            JsonValue::object([
                (
                    "title",
                    JsonValue::str("Dexrs: References (including overrides)"),
                ),
                ("command", JsonValue::str("dexrs.referencesSupers")),
                (
                    "arguments",
                    JsonValue::Array(vec![
                        JsonValue::str(&doc_uri),
                        JsonValue::int(i64::from(start_pos.line)),
                        JsonValue::int(i64::from(start_pos.character)),
                    ]),
                ),
            ]),
        ),
    ]));

    if let Some(only) = only_kinds.as_deref() {
        actions.retain(|act| {
            act.get("kind")
                .and_then(JsonValue::as_string)
                .is_some_and(|k| code_action_kind_allowed(only, &k))
        });
    }

    Ok(JsonValue::Array(actions))
}

fn code_action_kind_allowed(only: &[String], kind: &str) -> bool {
    only.iter().any(|req| {
        req == kind
            || (kind.len() > req.len()
                && kind.starts_with(req.as_str())
                && kind.as_bytes().get(req.len()) == Some(&b'.'))
    })
}

pub(crate) fn handle_execute_command<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let params = params.ok_or_else(|| invalid_params("missing executeCommand parameters"))?;
    let command = params
        .get("command")
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `command`"))?;
    let args = params.get("arguments").map_or(&[][..], JsonValue::items);

    match command.as_str() {
        "dexrs.setComment" => {
            let (pid, kind, target, text) = if let Some(obj) =
                args.first().filter(|v| matches!(v, JsonValue::Object(_)))
            {
                let pid = crate::lsp::session::resolve_project_id_param(&ctx.manager, Some(obj))?;
                let kind_str = protocol::string_field(obj, &["kind"])
                    .ok_or_else(|| invalid_params("missing `kind`"))?;
                let target = protocol::string_field(obj, &["target"])
                    .ok_or_else(|| invalid_params("missing `target`"))?;
                let text = protocol::string_field_allow_empty(obj, &["text"]).unwrap_or_default();
                (pid, parse_comment_kind(&kind_str)?, target, text)
            } else {
                let pid_str = args
                    .first()
                    .and_then(JsonValue::as_string)
                    .ok_or_else(|| invalid_params("expected `[projectId, kind, target, text]`"))?;
                let pid = ProjectId::parse(pid_str).map_err(|e| project_err_to_rpc(&e))?;
                let kind_str = args
                    .get(1)
                    .and_then(JsonValue::as_string)
                    .ok_or_else(|| invalid_params("missing `kind` argument"))?;
                let target = args
                    .get(2)
                    .and_then(JsonValue::as_string)
                    .ok_or_else(|| invalid_params("missing `target` argument"))?;
                let text = args
                    .get(3)
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                (pid, parse_comment_kind(&kind_str)?, target, text)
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

            Ok(JsonValue::object([
                ("revision", JsonValue::int(edit_res.revision as i64)),
                ("changed", JsonValue::Bool(edit_res.changed)),
                ("target", JsonValue::str(&target)),
                ("affectedUris", JsonValue::strs(&affected_uris)),
            ]))
        }
        "dexrs.viewSmali" => {
            let (pid, descriptor) = if let Some(obj) =
                args.first().filter(|v| matches!(v, JsonValue::Object(_)))
            {
                let pid = crate::lsp::session::resolve_project_id_param(&ctx.manager, Some(obj))?;
                let desc = protocol::string_field(obj, &["descriptor", "method", "class"])
                    .ok_or_else(|| invalid_params("missing `descriptor`"))?;
                (pid, desc)
            } else {
                let pid_str = args
                    .first()
                    .and_then(JsonValue::as_string)
                    .ok_or_else(|| invalid_params("expected `[projectId, descriptor]`"))?;
                let pid = ProjectId::parse(pid_str).map_err(|e| project_err_to_rpc(&e))?;
                let desc = args
                    .get(1)
                    .and_then(JsonValue::as_string)
                    .ok_or_else(|| invalid_params("missing `descriptor` argument"))?;
                (pid, desc)
            };
            let disasm = if descriptor.contains("->") && descriptor.contains('(') {
                let clean = descriptor
                    .split_once('@')
                    .map_or(descriptor.as_str(), |(m, _)| m);
                ctx.manager
                    .disassemble_method(&pid, clean, DisasmFormat::Smali)
                    .map_err(|e| project_err_to_rpc(&e))?
            } else {
                let clean = descriptor
                    .split_once("->")
                    .map_or(descriptor.as_str(), |(c, _)| c);
                ctx.manager
                    .disassemble_class(&pid, clean)
                    .map_err(|e| project_err_to_rpc(&e))?
            };
            Ok(JsonValue::object([
                ("projectId", JsonValue::str(pid.as_str())),
                ("descriptor", JsonValue::str(&disasm.descriptor)),
                ("format", JsonValue::str("smali")),
                ("text", JsonValue::str(&disasm.text)),
            ]))
        }
        "dexrs.copyDescriptor" => {
            let desc = if let Some(first) = args.first().and_then(JsonValue::as_string) {
                if first.starts_with("file://") {
                    let line = args
                        .get(1)
                        .and_then(JsonValue::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0);
                    let character = args
                        .get(2)
                        .and_then(JsonValue::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                        .unwrap_or(0);
                    let cursor =
                        resolve_uri_position(ctx, &first, Position { line, character }, cancel)?;
                    match cursor.target {
                        Some(
                            CursorTarget::Nav { descriptor, .. }
                            | CursorTarget::Member { descriptor, .. },
                        ) => descriptor.to_string(),
                        Some(CursorTarget::Local { local_key, .. }) => local_key.to_string(),
                        None => return Err(invalid_params("no symbol at cursor")),
                    }
                } else {
                    first
                }
            } else {
                return Err(invalid_params("missing descriptor argument"));
            };
            Ok(JsonValue::object([("descriptor", JsonValue::str(&desc))]))
        }
        "dexrs.references" => {
            let (uri, pos) = parse_execute_command_uri_pos(args)?;
            let synthetic = JsonValue::object([
                (
                    "textDocument",
                    JsonValue::object([("uri", JsonValue::str(&uri))]),
                ),
                ("position", position_to_json(pos)),
                (
                    "context",
                    JsonValue::object([("includeDeclaration", JsonValue::Bool(true))]),
                ),
            ]);
            handle_references(ctx, Some(&synthetic), false, cancel)
        }
        "dexrs.referencesSupers" => {
            let (uri, pos) = parse_execute_command_uri_pos(args)?;
            let synthetic = JsonValue::object([
                (
                    "textDocument",
                    JsonValue::object([("uri", JsonValue::str(&uri))]),
                ),
                ("position", position_to_json(pos)),
                (
                    "context",
                    JsonValue::object([("includeDeclaration", JsonValue::Bool(true))]),
                ),
            ]);
            handle_references(ctx, Some(&synthetic), true, cancel)
        }
        "dexrs.implementations" => {
            let (uri, pos) = parse_execute_command_uri_pos(args)?;
            let synthetic = JsonValue::object([
                (
                    "textDocument",
                    JsonValue::object([("uri", JsonValue::str(&uri))]),
                ),
                ("position", position_to_json(pos)),
            ]);
            handle_implementation(ctx, Some(&synthetic), cancel)
        }
        other => Err(invalid_params(format!("unsupported command `{other}`"))),
    }
}

fn parse_execute_command_uri_pos(args: &[JsonValue]) -> Result<(String, Position), RpcErrorObject> {
    if let Some(obj) = args.first().filter(|v| matches!(v, JsonValue::Object(_))) {
        let uri_raw = obj
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(JsonValue::as_string)
            .or_else(|| protocol::string_field(obj, &["uri", "file", "path"]))
            .ok_or_else(|| invalid_params("missing `uri` argument"))?;
        let uri = if uri_raw.starts_with("file://") {
            uri_raw
        } else {
            path_to_uri(&PathBuf::from(uri_raw))
        };
        let pos = if let Some(p) = obj.get("position").and_then(protocol::position_from_json) {
            p
        } else {
            let line = obj
                .get("line")
                .and_then(JsonValue::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| invalid_params("missing `line` argument"))?;
            let character = obj
                .get("character")
                .or_else(|| obj.get("col"))
                .or_else(|| obj.get("column"))
                .and_then(JsonValue::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0);
            Position { line, character }
        };
        return Ok((uri, pos));
    }

    let uri_raw = args
        .first()
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("expected `[uri, line, character]`"))?;
    let uri = if uri_raw.starts_with("file://") {
        uri_raw
    } else {
        path_to_uri(&PathBuf::from(uri_raw))
    };
    let line = args
        .get(1)
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| invalid_params("missing `line` argument"))?;
    let character = args
        .get(2)
        .and_then(JsonValue::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    Ok((uri, Position { line, character }))
}

pub(crate) fn parse_comment_kind(s: &str) -> Result<CommentKind, RpcErrorObject> {
    match s.to_ascii_lowercase().as_str() {
        "class" => Ok(CommentKind::Class),
        "field" => Ok(CommentKind::Field),
        "method" => Ok(CommentKind::Method),
        "offset" => Ok(CommentKind::Offset),
        _ => Err(invalid_params(format!(
            "invalid comment kind `{s}` (expected class|field|method|offset)"
        ))),
    }
}

// ---------------------------------------------------------------------------
// prepareRename & rename
// ---------------------------------------------------------------------------

pub(crate) fn handle_prepare_rename<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = &cursor.file.project_id;

    match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            let info = ctx
                .manager
                .describe_symbol(pid, span.target)
                .map_err(|e| project_err_to_rpc(&e))?;
            if !info.can_rename {
                return Err(RpcErrorObject::new(
                    INVALID_PARAMS,
                    format!(
                        "cannot rename `{}` (constructor, external/framework symbol, or framework override group)",
                        info.descriptor
                    ),
                ));
            }
            let range = cursor.file.line_index.range_to_lsp(span.start, span.end);
            Ok(JsonValue::object([
                ("range", range_to_json(range)),
                ("placeholder", JsonValue::str(&info.printed_name)),
            ]))
        }
        Some(CursorTarget::Local { span, .. }) => {
            let range = cursor.file.line_index.range_to_lsp(span.start, span.end);
            let placeholder = cursor.file.line_index.utf16_range_to_byte_slice(
                &cursor.file.text,
                span.start,
                span.end,
            );
            Ok(JsonValue::object([
                ("range", range_to_json(range)),
                ("placeholder", JsonValue::str(placeholder)),
            ]))
        }
        _ => Ok(JsonValue::Null),
    }
}

pub(crate) fn handle_rename<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let (uri, pos) = parse_text_doc_position(params)?;
    let new_name = params
        .and_then(|p| p.get("newName"))
        .and_then(JsonValue::as_string)
        .ok_or_else(|| invalid_params("missing `newName`"))?;

    let cursor = resolve_uri_position(ctx, &uri, pos, cancel)?;
    let pid = cursor.file.project_id.clone();

    let (rename_kind, target_key): (RenameKind, String) = match &cursor.target {
        Some(CursorTarget::Nav { span, .. }) => {
            let info = ctx
                .manager
                .describe_symbol(&pid, span.target)
                .map_err(|e| project_err_to_rpc(&e))?;
            if !info.can_rename {
                return Err(RpcErrorObject::new(
                    INVALID_PARAMS,
                    format!(
                        "cannot rename `{}` (constructor, external/framework symbol, or framework override group)",
                        info.descriptor
                    ),
                ));
            }
            let rk = match span.target {
                NavTarget::Class(_) | NavTarget::Type(_) => RenameKind::Class,
                NavTarget::Field(_) => RenameKind::Field,
                NavTarget::Method(_) => RenameKind::Method,
            };
            (rk, info.descriptor.to_string())
        }
        Some(CursorTarget::Local { local_key, .. }) => (RenameKind::Local, local_key.to_string()),
        _ => {
            return Err(invalid_params("no renamable symbol under cursor"));
        }
    };

    // Snapshot open documents BEFORE mutating so full-document WorkspaceEdit ranges match the
    // client's current buffer text.
    let open_snapshot = ctx.open_docs_snapshot();
    let edit_res = ctx
        .manager
        .apply_rename(&pid, rename_kind, &target_key, &new_name)
        .map_err(|e| project_err_to_rpc(&e))?;

    let (workspace_edit, _) = ctx
        .finalize_edit_refresh(&pid, &edit_res, &open_snapshot, None, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;

    Ok(workspace_edit)
}

// ---------------------------------------------------------------------------
// semanticTokens/full (single-line, strictly sorted, non-overlapping)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RawSemanticToken {
    line: u32,
    start_char: u32,
    length: u32,
    token_type: u32,
    modifiers: u32,
}

pub(crate) fn handle_semantic_tokens_full<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    let uri = parse_text_doc_uri(params)?;
    let file = match ctx
        .manager
        .read_file_for_uri(&uri, ctx.should_materialize_uri(&uri), cancel)
    {
        Ok(f) => f,
        Err(
            ProjectError::SymbolNotFound(_)
            | ProjectError::NotFound(_)
            | ProjectError::NoActiveProjects,
        ) => {
            return Ok(JsonValue::object([("data", JsonValue::Array(Vec::new()))]));
        }
        Err(e) => return Err(project_err_to_rpc(&e)),
    };
    let pid = &file.project_id;

    let mut class_kind_cache: HashMap<ClassId, u32> = HashMap::new();
    let mut raw_tokens: Vec<RawSemanticToken> =
        Vec::with_capacity(file.nav.spans.len() + file.local_nav.len());

    for span in &file.nav.spans {
        if span.end <= span.start {
            continue;
        }
        let (tt, mods) = match span.kind {
            NavKind::DeclClass => {
                let tt = match span.target {
                    NavTarget::Class(cid) => *class_kind_cache.entry(cid).or_insert_with(|| {
                        ctx.manager
                            .describe_symbol(pid, NavTarget::Class(cid))
                            .ok()
                            .and_then(|i| ctx.manager.class_outline(pid, &i.descriptor).ok())
                            .map_or(token_type::CLASS, |o| {
                                if o.outline.access.contains(AccessFlags::ENUM) {
                                    token_type::ENUM
                                } else if o.outline.access.contains(AccessFlags::INTERFACE) {
                                    token_type::INTERFACE
                                } else {
                                    token_type::CLASS
                                }
                            })
                    }),
                    _ => token_type::CLASS,
                };
                (tt, token_mod::DECLARATION | token_mod::DEFINITION)
            }
            NavKind::DeclField => (
                token_type::PROPERTY,
                token_mod::DECLARATION | token_mod::DEFINITION,
            ),
            NavKind::DeclMethod => (
                token_type::METHOD,
                token_mod::DECLARATION | token_mod::DEFINITION,
            ),
            NavKind::Call => (token_type::METHOD, 0),
            NavKind::FieldRead => (token_type::PROPERTY, token_mod::READONLY),
            NavKind::FieldWrite => (token_type::PROPERTY, 0),
            NavKind::New
            | NavKind::Cast
            | NavKind::InstanceOf
            | NavKind::ClassLit
            | NavKind::Catch
            | NavKind::Type
            | NavKind::Import
            | NavKind::TypeArg => (token_type::TYPE, 0),
        };
        push_single_line_segments(&file, span.start, span.end, tt, mods, &mut raw_tokens);
    }

    for local in &file.local_nav {
        if local.end <= local.start {
            continue;
        }
        let tt = if local.is_param {
            token_type::PARAMETER
        } else {
            token_type::VARIABLE
        };
        let mods = if local.is_decl {
            token_mod::DECLARATION
        } else {
            0
        };
        push_single_line_segments(&file, local.start, local.end, tt, mods, &mut raw_tokens);
    }

    // Sort strictly by (line, start_char, length) so narrower / declaration tokens win ties.
    raw_tokens.sort_by(|a, b| {
        a.line
            .cmp(&b.line)
            .then_with(|| a.start_char.cmp(&b.start_char))
            .then_with(|| a.length.cmp(&b.length))
            .then_with(|| b.modifiers.cmp(&a.modifiers))
    });

    // Deduplicate and drop overlapping tokens; delta-encode into LSP `data: uint32[]`.
    let mut data: Vec<JsonValue> = Vec::with_capacity(raw_tokens.len() * 5);
    let mut prev_line: u32 = 0;
    let mut prev_start: u32 = 0;
    let mut prev_end_line: Option<(u32, u32)> = None;

    for tok in raw_tokens {
        if tok.length == 0 {
            continue;
        }
        if let Some((last_line, last_end)) = prev_end_line {
            if tok.line < last_line || (tok.line == last_line && tok.start_char < last_end) {
                continue;
            }
        }
        let delta_line = tok.line.saturating_sub(prev_line);
        let delta_start = if delta_line == 0 {
            tok.start_char.saturating_sub(prev_start)
        } else {
            tok.start_char
        };
        data.push(JsonValue::int(i64::from(delta_line)));
        data.push(JsonValue::int(i64::from(delta_start)));
        data.push(JsonValue::int(i64::from(tok.length)));
        data.push(JsonValue::int(i64::from(tok.token_type)));
        data.push(JsonValue::int(i64::from(tok.modifiers)));

        prev_line = tok.line;
        prev_start = tok.start_char;
        prev_end_line = Some((tok.line, tok.start_char.saturating_add(tok.length)));
    }

    // Touch `token_mod::STATIC` so constant stays documented & unused-lint clean if needed.
    let _ = token_mod::STATIC;

    Ok(JsonValue::object([("data", JsonValue::Array(data))]))
}

/// Splits a half-open flat UTF-16 range `[start, end)` into strictly single-line tokens with
/// positive UTF-16 length.
fn push_single_line_segments(
    file: &MaterializedFile,
    start: u32,
    end: u32,
    token_type: u32,
    modifiers: u32,
    out: &mut Vec<RawSemanticToken>,
) {
    let p_start = file.line_index.offset_to_position(start);
    let p_end = file.line_index.offset_to_position(end);

    if p_start.line == p_end.line {
        let len = p_end.character.saturating_sub(p_start.character);
        if len > 0 {
            out.push(RawSemanticToken {
                line: p_start.line,
                start_char: p_start.character,
                length: len,
                token_type,
                modifiers,
            });
        }
        return;
    }

    for line in p_start.line..=p_end.line {
        let line_start_off = file
            .line_index
            .position_to_offset(Position { line, character: 0 });
        let line_end_off = file.line_index.position_to_offset(Position {
            line,
            character: u32::MAX,
        });
        let seg_start_char = if line == p_start.line {
            p_start.character
        } else {
            0
        };
        let seg_end_char = if line == p_end.line {
            p_end.character
        } else {
            line_end_off.saturating_sub(line_start_off)
        };
        let len = seg_end_char.saturating_sub(seg_start_char);
        if len > 0 {
            out.push(RawSemanticToken {
                line,
                start_char: seg_start_char,
                length: len,
                token_type,
                modifiers,
            });
        }
    }
}

const fn member_key_to_nav(mk: MemberKey) -> NavTarget {
    match mk {
        MemberKey::Class(c) => NavTarget::Class(c),
        MemberKey::Field(f) => NavTarget::Field(f),
        MemberKey::Method(m) => NavTarget::Method(m),
    }
}
