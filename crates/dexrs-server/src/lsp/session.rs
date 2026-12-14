//! LSP 3.17 session lifecycle, reader loop, bounded worker pool, open-document tracking,
//! and serialized transport writer (`docs/DAEMON.md` §4.1, §4.2).

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use dexrs_ast::{NavKind, NavTarget, SpanId, Tier};
use dexrs_json::JsonValue;
use dexrs_verify::Verdict;

use crate::line_index::{LineIndex, Position, Range};
use crate::lsp::LspOptions;
use crate::lsp::custom;
use crate::lsp::handlers;
use crate::lsp::protocol::{
    self, ClientCapabilities, LspSettings, build_initialize_result, diagnostic_severity,
    diagnostic_to_json, message_type, parse_project_spec_from_json, position_to_json,
    project_err_to_rpc, range_to_json,
};
use crate::project::{EditResult, MaterializedFile, ProjectError, ProjectId, ProjectManager};
use crate::rpc::{
    CancelGuard, CancelRegistry, INVALID_PARAMS, INVALID_REQUEST, MAX_FRAME_BYTES,
    METHOD_NOT_FOUND, REQUEST_CANCELLED, RequestId, RpcError, RpcErrorObject, RpcMessage,
    RpcNotification, RpcRequest, RpcResponse, SERVER_NOT_INITIALIZED, read_content_length_message,
    write_content_length_message,
};
use crate::uri::uri_to_path;

/// One open text document tracked by the LSP session.
#[derive(Clone, Debug)]
pub(crate) struct OpenDocument {
    /// Client's original URI string, echoed verbatim in `publishDiagnostics` and `WorkspaceEdit`.
    pub(crate) client_uri: String,
    /// Latest LSP document version reported by the client, if any.
    pub(crate) version: Option<i64>,
    /// Latest buffer text known to the server.
    pub(crate) text: String,
    /// Resolved owning project identifier, if known.
    pub(crate) project_id: Option<ProjectId>,
}

/// Mutable per-session state protected by an [`RwLock`].
#[derive(Debug, Default)]
pub(crate) struct LspState {
    pub(crate) initialized: bool,
    pub(crate) shutdown: bool,
    pub(crate) trace: String,
    pub(crate) caps: ClientCapabilities,
    pub(crate) settings: LspSettings,
    pub(crate) open_docs: HashMap<PathBuf, OpenDocument>,
    pub(crate) pending_server_requests: HashMap<RequestId, String>,
    pub(crate) pending_init_progress: Vec<String>,
    pub(crate) notified_revisions: HashMap<ProjectId, u64>,
}

/// Shared per-session context passed to the reader loop and worker pool threads.
pub(crate) struct LspContext<W: Write + Send> {
    pub(crate) manager: Arc<ProjectManager>,
    pub(crate) opts: LspOptions,
    pub(crate) state: RwLock<LspState>,
    pub(crate) cancels: CancelRegistry,
    writer: Mutex<W>,
    next_server_req_id: AtomicI64,
    session_closed: Arc<AtomicBool>,
    close_signal: Arc<(Mutex<bool>, Condvar)>,
}

impl<W: Write + Send> LspContext<W> {
    pub(crate) fn new(manager: Arc<ProjectManager>, opts: LspOptions, writer: W) -> Self {
        Self {
            manager,
            opts,
            state: RwLock::new(LspState {
                trace: "off".to_owned(),
                ..LspState::default()
            }),
            cancels: CancelRegistry::new(),
            writer: Mutex::new(writer),
            next_server_req_id: AtomicI64::new(1),
            session_closed: Arc::new(AtomicBool::new(false)),
            close_signal: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    /// Marks the session closed and wakes any background watcher threads immediately.
    pub(crate) fn mark_session_closed(&self) {
        self.session_closed.store(true, Ordering::SeqCst);
        let (lock, cv) = &*self.close_signal;
        let mut closed = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *closed = true;
        drop(closed);
        cv.notify_all();
    }

    /// Returns a shared session-close cancellation token for background notifications.
    pub(crate) fn session_closed_token(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.session_closed)
    }

    /// Writes any outgoing [`RpcMessage`] under the dedicated writer mutex.
    pub(crate) fn send_message(&self, msg: &RpcMessage) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = write_content_length_message(&mut *w, msg);
        }
    }

    /// Sends a JSON-RPC 2.0 response.
    pub(crate) fn send_response(&self, resp: RpcResponse) {
        self.send_message(&RpcMessage::Response(resp));
    }

    /// Sends a JSON-RPC 2.0 notification.
    pub(crate) fn send_notification(&self, method: &str, params: JsonValue) {
        self.send_message(&RpcMessage::Notification(RpcNotification {
            method: method.to_owned(),
            params: Some(params),
        }));
    }

    /// Sends a server-initiated JSON-RPC 2.0 request and tracks its ID so the client's reply
    /// is consumed cleanly.
    pub(crate) fn send_server_request(&self, method: &str, params: Option<JsonValue>) -> RequestId {
        let seq = self.next_server_req_id.fetch_add(1, Ordering::Relaxed);
        let id = RequestId::Str(format!("dexrs-srv-{seq}").into_boxed_str());
        if let Ok(mut st) = self.state.write() {
            st.pending_server_requests
                .insert(id.clone(), method.to_owned());
        }
        self.send_message(&RpcMessage::Request(RpcRequest {
            id: id.clone(),
            method: method.to_owned(),
            params,
        }));
        id
    }

    /// Emits a `window/showMessage` Info notification.
    pub(crate) fn show_info(&self, message: &str) {
        self.send_notification(
            "window/showMessage",
            JsonValue::object([
                ("type", JsonValue::int(message_type::INFO)),
                ("message", JsonValue::str(message)),
            ]),
        );
    }

    /// Emits `window/workDoneProgress/create` + `$/progress` begin/end if the client supports it.
    pub(crate) fn report_work_done(&self, title: &str, message: &str) {
        let can_progress = self.state.read().is_ok_and(|st| st.caps.work_done_progress);
        if !can_progress {
            return;
        }
        let seq = self.next_server_req_id.fetch_add(1, Ordering::Relaxed);
        let token = format!("dexrs-progress-{seq}");
        let _ = self.send_server_request(
            "window/workDoneProgress/create",
            Some(JsonValue::object([("token", JsonValue::str(&token))])),
        );
        self.send_notification(
            "$/progress",
            JsonValue::object([
                ("token", JsonValue::str(&token)),
                (
                    "value",
                    JsonValue::object([
                        ("kind", JsonValue::str("begin")),
                        ("title", JsonValue::str(title)),
                        ("message", JsonValue::str(message)),
                    ]),
                ),
            ]),
        );
        self.send_notification(
            "$/progress",
            JsonValue::object([
                ("token", JsonValue::str(&token)),
                (
                    "value",
                    JsonValue::object([
                        ("kind", JsonValue::str("end")),
                        ("message", JsonValue::str(message)),
                    ]),
                ),
            ]),
        );
    }

    /// Sends client-capability-gated `workspace/*/refresh` server-initiated requests.
    pub(crate) fn send_refresh_requests(&self) {
        let caps = self
            .state
            .read()
            .map(|st| st.caps.clone())
            .unwrap_or_default();
        if caps.code_lens_refresh {
            let _ = self.send_server_request("workspace/codeLens/refresh", None);
        }
        if caps.inlay_hint_refresh {
            let _ = self.send_server_request("workspace/inlayHint/refresh", None);
        }
        if caps.semantic_tokens_refresh {
            let _ = self.send_server_request("workspace/semanticTokens/refresh", None);
        }
        if caps.diagnostic_refresh {
            let _ = self.send_server_request("workspace/diagnostic/refresh", None);
        }
    }

    /// Echoes the client's original URI for `abs_path` if currently open, else `default_uri`.
    pub(crate) fn client_uri_for_path(&self, abs_path: &Path, default_uri: &str) -> String {
        let canon = canonicalize_best_effort(abs_path);
        if let Ok(st) = self.state.read() {
            if let Some(doc) = st.open_docs.get(&canon) {
                return doc.client_uri.clone();
            }
        }
        default_uri.to_owned()
    }

    /// Returns a snapshot of all currently open documents keyed by canonical path.
    pub(crate) fn open_docs_snapshot(&self) -> HashMap<PathBuf, OpenDocument> {
        self.state
            .read()
            .map(|st| st.open_docs.clone())
            .unwrap_or_default()
    }

    /// Returns `true` if no documents are currently open in this session.
    pub(crate) fn open_docs_is_empty(&self) -> bool {
        self.state.read().is_ok_and(|st| st.open_docs.is_empty())
    }

    /// Returns `true` if `path` is currently open in this session AND the client is running in
    /// generic LSP mode (`dexrsReload: false`), meaning disk writes must be suppressed.
    pub(crate) fn is_open_in_generic_mode(&self, path: &Path) -> bool {
        let canon = canonicalize_best_effort(path);
        self.state
            .read()
            .is_ok_and(|st| !st.settings.dexrs_reload && st.open_docs.contains_key(&canon))
    }

    /// Returns `true` if `uri` maps to a path that is currently open in generic mode.
    pub(crate) fn is_uri_open_in_generic_mode(&self, uri: &str) -> bool {
        uri_to_path(uri).is_ok_and(|p| self.is_open_in_generic_mode(&p))
    }

    /// Returns whether disk materialization is allowed for `path`.
    pub(crate) fn should_materialize_path(&self, path: &Path) -> bool {
        !self.is_open_in_generic_mode(path)
    }

    /// Returns whether disk materialization is allowed for `uri`.
    pub(crate) fn should_materialize_uri(&self, uri: &str) -> bool {
        !self.is_uri_open_in_generic_mode(uri)
    }

    /// Returns a copy of the current [`ClientCapabilities`].
    pub(crate) fn client_caps(&self) -> ClientCapabilities {
        self.state
            .read()
            .map(|st| st.caps.clone())
            .unwrap_or_default()
    }

    /// Returns a copy of the current [`LspSettings`].
    pub(crate) fn settings(&self) -> LspSettings {
        self.state
            .read()
            .map(|st| st.settings.clone())
            .unwrap_or_default()
    }

    /// Publishes tier 3/4 fallback, verifier-rejected (`relower: <kind>`), and packer-hollowed
    /// diagnostics for `file` to `uri`.
    pub(crate) fn publish_diagnostics_for_file(&self, uri: &str, file: &MaterializedFile) {
        if !self.settings().diagnostics {
            return;
        }
        let diags = collect_file_diagnostics(file);
        self.send_notification(
            "textDocument/publishDiagnostics",
            JsonValue::object([
                ("uri", JsonValue::str(uri)),
                ("diagnostics", JsonValue::Array(diags)),
            ]),
        );
    }

    /// Clears published diagnostics for `uri` (e.g., on `textDocument/didClose`).
    pub(crate) fn clear_diagnostics(&self, uri: &str) {
        self.send_notification(
            "textDocument/publishDiagnostics",
            JsonValue::object([
                ("uri", JsonValue::str(uri)),
                ("diagnostics", JsonValue::Array(Vec::new())),
            ]),
        );
    }

    /// Builds a `WorkspaceEdit` JSON value replacing the full text of each `(doc, new_text)`
    /// pair, respecting client `documentChanges` vs `changes` capabilities.
    pub(crate) fn build_workspace_edit(&self, edits: &[(OpenDocument, String)]) -> JsonValue {
        let caps = self.client_caps();
        if caps.document_changes {
            let doc_changes: Vec<JsonValue> = edits
                .iter()
                .map(|(doc, new_text)| {
                    let full_range = full_document_range(&doc.text);
                    let version_val = doc.version.map_or(JsonValue::Null, JsonValue::int);
                    JsonValue::object([
                        (
                            "textDocument",
                            JsonValue::object([
                                ("uri", JsonValue::str(&doc.client_uri)),
                                ("version", version_val),
                            ]),
                        ),
                        (
                            "edits",
                            JsonValue::Array(vec![JsonValue::object([
                                ("range", range_to_json(full_range)),
                                ("newText", JsonValue::str(new_text)),
                            ])]),
                        ),
                    ])
                })
                .collect();
            JsonValue::object([("documentChanges", JsonValue::Array(doc_changes))])
        } else {
            let changes: Vec<(String, JsonValue)> = edits
                .iter()
                .map(|(doc, new_text)| {
                    let full_range = full_document_range(&doc.text);
                    (
                        doc.client_uri.clone(),
                        JsonValue::Array(vec![JsonValue::object([
                            ("range", range_to_json(full_range)),
                            ("newText", JsonValue::str(new_text)),
                        ])]),
                    )
                })
                .collect();
            JsonValue::object([("changes", JsonValue::Object(changes))])
        }
    }

    /// Handles post-edit synchronization after `apply_rename` or `apply_comment`:
    ///
    /// - Atomically rewrites affected **unopened** materialized files on disk.
    /// - For **open** affected buffers:
    ///   - If `dexrsReload: true`: atomically rewrites on disk, updates tracked text, emits
    ///     `dexrs/buffersReloaded { uris }`, and returns an empty `WorkspaceEdit {}`.
    ///   - If `dexrsReload: false`: decompiles in memory (without clobbering disk), builds
    ///     a `WorkspaceEdit` (`documentChanges` or `changes`) using the client's original URIs,
    ///     and when `push_apply_edit_label` is `Some(label)` emits `workspace/applyEdit` **before**
    ///     `publishDiagnostics` and `workspace/*/refresh` so line-shifted highlights match the
    ///     updated buffer.
    /// - Refreshes diagnostics for affected open buffers and sends capability-gated
    ///   `workspace/*/refresh` requests.
    pub(crate) fn finalize_edit_refresh(
        &self,
        pid: &ProjectId,
        edit_res: &EditResult,
        open_snapshot: &HashMap<PathBuf, OpenDocument>,
        push_apply_edit_label: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<(JsonValue, Vec<String>), ProjectError> {
        let settings = self.settings();
        let disk_refresh_set: HashSet<PathBuf> = edit_res
            .open_refresh_paths
            .iter()
            .map(|p| canonicalize_best_effort(p))
            .collect();

        let mut open_edits: Vec<(OpenDocument, String)> = Vec::new();
        let mut reloaded_uris: Vec<String> = Vec::new();
        let mut reloaded_files: Vec<JsonValue> = Vec::new();
        let mut diag_refreshes: Vec<(String, Arc<MaterializedFile>)> = Vec::new();

        for af in &edit_res.affected_files {
            if cancel.load(Ordering::Relaxed) {
                return Err(ProjectError::Cancelled);
            }
            let canon = canonicalize_best_effort(&af.abs_path);
            if let Some(open_doc) = open_snapshot.get(&canon) {
                if settings.dexrs_reload {
                    // Rewrite atomically on disk and notify Neovim to reload cleanly.
                    let updated = self
                        .manager
                        .decompile_file(pid, af.file_key, true, cancel)?;
                    if let Ok(mut st) = self.state.write() {
                        if let Some(cur) = st.open_docs.get_mut(&canon) {
                            cur.text = updated.text.to_string();
                        }
                    }
                    reloaded_uris.push(open_doc.client_uri.clone());
                    reloaded_files.push(JsonValue::object([
                        ("uri", JsonValue::str(&open_doc.client_uri)),
                        ("relPath", JsonValue::str(&updated.rel_path)),
                        ("text", JsonValue::str(&updated.text)),
                    ]));
                    diag_refreshes.push((open_doc.client_uri.clone(), updated));
                } else {
                    // Generic LSP client: compute in-memory edit without overwriting disk.
                    let updated = self
                        .manager
                        .decompile_file(pid, af.file_key, false, cancel)?;
                    open_edits.push((open_doc.clone(), updated.text.to_string()));
                    diag_refreshes.push((open_doc.client_uri.clone(), updated));
                }
            } else if disk_refresh_set.contains(&canon) || af.abs_path.exists() {
                // Unopened already-materialized file on disk: atomically rewrite it.
                let _ = self
                    .manager
                    .decompile_file(pid, af.file_key, true, cancel)?;
            }
        }

        let affected_uris: Vec<String> = if settings.dexrs_reload {
            reloaded_uris.clone()
        } else {
            open_edits
                .iter()
                .map(|(doc, _)| doc.client_uri.clone())
                .collect()
        };

        let workspace_edit = if settings.dexrs_reload {
            if !reloaded_uris.is_empty() || edit_res.filters_changed {
                self.send_notification(
                    "dexrs/buffersReloaded",
                    JsonValue::object([
                        ("projectId", JsonValue::str(pid.as_str())),
                        ("revision", JsonValue::int(edit_res.revision as i64)),
                        ("filtersChanged", JsonValue::Bool(edit_res.filters_changed)),
                        ("uris", JsonValue::strs(&reloaded_uris)),
                        ("files", JsonValue::Array(reloaded_files)),
                    ]),
                );
            }
            JsonValue::Object(Vec::new())
        } else {
            let ws_edit = self.build_workspace_edit(&open_edits);
            if let Some(label) = push_apply_edit_label {
                if !affected_uris.is_empty() {
                    let _ = self.send_server_request(
                        "workspace/applyEdit",
                        Some(JsonValue::object([
                            ("label", JsonValue::str(label)),
                            ("edit", ws_edit.clone()),
                        ])),
                    );
                }
            }
            ws_edit
        };

        for (uri, file) in diag_refreshes {
            self.publish_diagnostics_for_file(&uri, &file);
        }
        self.send_refresh_requests();
        self.record_notified_revision(pid, edit_res.revision);

        Ok((workspace_edit, affected_uris))
    }

    /// Records `revision` as already notified to this LSP client so the background sidecar
    /// watcher does not emit duplicate reload notifications for edits initiated by this session.
    pub(crate) fn record_notified_revision(&self, pid: &ProjectId, revision: u64) {
        if let Ok(mut st) = self.state.write() {
            let entry = st.notified_revisions.entry(pid.clone()).or_insert(0);
            if revision > *entry {
                *entry = revision;
            }
        }
    }

    /// Emits a filter-only `dexrs/buffersReloaded` notification (when `dexrsReload` is enabled)
    /// and workspace refreshes after an LSP-initiated filter change.
    pub(crate) fn notify_filter_changed(&self, pid: &ProjectId, revision: u64) {
        self.record_notified_revision(pid, revision);
        if self.settings().dexrs_reload {
            self.send_notification(
                "dexrs/buffersReloaded",
                JsonValue::object([
                    ("projectId", JsonValue::str(pid.as_str())),
                    ("revision", JsonValue::int(revision as i64)),
                    ("filtersChanged", JsonValue::Bool(true)),
                    ("uris", JsonValue::Array(Vec::new())),
                    ("files", JsonValue::Array(Vec::new())),
                ]),
            );
        }
        self.send_refresh_requests();
    }
}

/// Computes the full LSP [`Range`] covering `text` from `(0, 0)` to its end.
pub(crate) fn full_document_range(text: &str) -> Range {
    let idx = LineIndex::new(text);
    Range {
        start: Position {
            line: 0,
            character: 0,
        },
        end: idx.offset_to_position(idx.total_utf16()),
    }
}

/// Canonicalizes `path` when it exists, or its deepest existing ancestor otherwise.
pub(crate) fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = path.to_path_buf();
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return path.to_path_buf();
        };
        tail.push(name.to_os_string());
        if !cur.pop() {
            return path.to_path_buf();
        }
    }
    let mut base = std::fs::canonicalize(&cur).unwrap_or(cur);
    for seg in tail.into_iter().rev() {
        base.push(seg);
    }
    base
}

/// Collects LSP diagnostics for a decompiled file (tier 3/4 fallbacks, verifier rejections,
/// unverified notices, packer-hollowed methods, and class-level fallbacks).
pub(crate) fn collect_file_diagnostics(file: &MaterializedFile) -> Vec<JsonValue> {
    let mut out = Vec::new();

    for m in &file.methods {
        let range = method_diag_range(file, m.method);
        if matches!(m.tier, Tier::Listing | Tier::Bytecode) {
            let mut msg = format!("Decompiled at Tier {} ({})", m.tier.number(), m.tier.name());
            if !m.reasons.is_empty() {
                let reasons: Vec<&str> = m.reasons.iter().map(Box::as_ref).collect();
                msg.push_str(": ");
                msg.push_str(&reasons.join(", "));
            }
            if !m.details.is_empty() {
                let details: Vec<&str> = m.details.iter().map(Box::as_ref).collect();
                msg.push_str(" [");
                msg.push_str(&details.join("; "));
                msg.push(']');
            }
            let code = if m.tier == Tier::Bytecode {
                "tier4"
            } else {
                "tier3"
            };
            out.push(diagnostic_to_json(
                range,
                diagnostic_severity::WARNING,
                code,
                &msg,
            ));
        }

        if m.hollowed {
            out.push(diagnostic_to_json(
                range,
                diagnostic_severity::WARNING,
                "hollowed",
                "Method appears hollowed by a packer",
            ));
        }
    }

    for v in &file.verdicts {
        let range = method_diag_range(file, v.method);
        match &v.verdict {
            Verdict::Accepted | Verdict::AcceptedCanonical => {}
            Verdict::Rejected(rej) => {
                let msg = format!(
                    "relower: {} (original: {}, printed: {})",
                    rej.kind, rej.original, rej.printed
                );
                out.push(diagnostic_to_json(
                    range,
                    diagnostic_severity::WARNING,
                    "relower",
                    &msg,
                ));
            }
            Verdict::Unverified(reason) => {
                let msg = format!("dex-rs: not verified: {reason}");
                out.push(diagnostic_to_json(
                    range,
                    diagnostic_severity::HINT,
                    "unverified",
                    &msg,
                ));
            }
        }
    }

    for c in &file.classes {
        if let Some(fb) = &c.fallback {
            let range = class_diag_range(file, c.class);
            out.push(diagnostic_to_json(
                range,
                diagnostic_severity::INFORMATION,
                "class-fallback",
                &format!("Class printed with `{fb}` fallback"),
            ));
        }
    }

    out
}

fn method_diag_range(file: &MaterializedFile, method: dexrs_model::MethodId) -> Range {
    if let Some(nav) = file
        .nav
        .spans
        .iter()
        .find(|s| s.kind == NavKind::DeclMethod && s.target == NavTarget::Method(method))
    {
        return file.line_index.range_to_lsp(nav.start, nav.end);
    }
    if let Some(sp) = file.source_map.spans_of(SpanId::Method(method)).next() {
        let start = file.line_index.offset_to_position(sp.start);
        return Range {
            start,
            end: Position {
                line: start.line,
                character: start.character.saturating_add(1),
            },
        };
    }
    Range::default()
}

fn class_diag_range(file: &MaterializedFile, class: dexrs_model::ClassId) -> Range {
    if let Some(nav) = file
        .nav
        .spans
        .iter()
        .find(|s| s.kind == NavKind::DeclClass && s.target == NavTarget::Class(class))
    {
        return file.line_index.range_to_lsp(nav.start, nav.end);
    }
    if let Some(sp) = file.source_map.spans_of(SpanId::Class(class)).next() {
        let start = file.line_index.offset_to_position(sp.start);
        return Range {
            start,
            end: Position {
                line: start.line,
                character: start.character.saturating_add(1),
            },
        };
    }
    Range::default()
}

// ---------------------------------------------------------------------------
// Bounded worker queue & session loop
// ---------------------------------------------------------------------------

enum WorkerTask {
    Request {
        req: RpcRequest,
        guard: CancelGuard,
    },
    DidOpen {
        client_uri: String,
        canon_path: PathBuf,
        was_empty_and_missing: bool,
        cancel: Arc<AtomicBool>,
    },
    DidSave {
        client_uri: String,
        cancel: Arc<AtomicBool>,
    },
}

struct WorkQueue<T> {
    state: Mutex<QueueInner<T>>,
    cv: Condvar,
}

struct QueueInner<T> {
    items: VecDeque<T>,
    closed: bool,
}

impl<T> WorkQueue<T> {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueInner {
                items: VecDeque::new(),
                closed: false,
            }),
            cv: Condvar::new(),
        }
    }

    fn push(&self, item: T) -> bool {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.closed {
            return false;
        }
        guard.items.push_back(item);
        drop(guard);
        self.cv.notify_one();
        true
    }

    fn pop(&self) -> Option<T> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if let Some(item) = guard.items.pop_front() {
                return Some(item);
            }
            if guard.closed {
                return None;
            }
            guard = self
                .cv
                .wait(guard)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    fn close(&self) {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.closed = true;
        guard.items.clear();
        drop(guard);
        self.cv.notify_all();
    }
}

/// Runs one isolated LSP 3.17 session over `(reader, writer)`, returning exit code `0` if
/// `shutdown` preceded `exit` (or EOF), or `1` otherwise. Never calls `std::process::exit`.
pub(crate) fn run_session<R: Read + Send, W: Write + Send>(
    manager: Arc<ProjectManager>,
    opts: LspOptions,
    reader: R,
    writer: W,
) -> Result<i32, super::LspError> {
    let worker_count = opts.worker_threads.max(1);
    let poll_interval = opts.sidecar_poll_interval;
    let ctx = Arc::new(LspContext::new(manager, opts, writer));
    let queue = Arc::new(WorkQueue::<WorkerTask>::new());

    let exit_result: Result<i32, super::LspError> = thread::scope(|scope| {
        for idx in 0..worker_count {
            let w_ctx = Arc::clone(&ctx);
            let w_queue = Arc::clone(&queue);
            let _ = thread::Builder::new()
                .name(format!("dexrs-lsp-worker-{idx}"))
                .spawn_scoped(scope, move || {
                    while let Some(task) = w_queue.pop() {
                        execute_worker_task(&w_ctx, task);
                    }
                });
        }

        if !poll_interval.is_zero() {
            let watcher_ctx = Arc::clone(&ctx);
            let _ = thread::Builder::new()
                .name("dexrs-lsp-sidecar-watcher".to_owned())
                .spawn_scoped(scope, move || {
                    run_sidecar_watcher(&watcher_ctx, poll_interval);
                });
        }

        let mut buf_reader = BufReader::with_capacity(64 * 1024, reader);
        let mut exit_code: Option<i32> = None;

        loop {
            let msg = match read_content_length_message(&mut buf_reader, MAX_FRAME_BYTES) {
                Ok(Some(m)) => m,
                Ok(None) => break,
                Err(RpcError::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                    ) =>
                {
                    break;
                }
                Err(
                    err
                    @ (RpcError::Parse(_) | RpcError::InvalidUtf8 | RpcError::InvalidRequest(_)),
                ) => {
                    ctx.send_response(RpcResponse::err(None, err.jsonrpc_code(), err.to_string()));
                    continue;
                }
                Err(err) => {
                    ctx.mark_session_closed();
                    ctx.cancels.cancel_all();
                    queue.close();
                    return Err(super::LspError::Rpc(err));
                }
            };

            if handle_incoming_message(&ctx, &queue, msg, &mut exit_code) {
                break;
            }
        }

        ctx.mark_session_closed();
        ctx.cancels.cancel_all();
        queue.close();
        let was_shutdown = ctx.state.read().is_ok_and(|st| st.shutdown);
        Ok(exit_code.unwrap_or_else(|| i32::from(!was_shutdown)))
    });

    exit_result
}

/// Background watcher loop polling for external `.dexrs-project.json` changes and proactively
/// refreshing affected open LSP buffers + emitting `dexrs/buffersReloaded` (or
/// `workspace/applyEdit` for generic clients) and workspace refreshes.
fn run_sidecar_watcher<W: Write + Send>(ctx: &Arc<LspContext<W>>, interval: Duration) {
    let (lock, cv) = &*ctx.close_signal;
    let mut seen_revisions: HashMap<ProjectId, u64> = HashMap::new();
    loop {
        let closed = {
            let guard = lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *guard || ctx.session_closed.load(Ordering::SeqCst) {
                true
            } else {
                let (guard, _) = cv
                    .wait_timeout(guard, interval)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                *guard || ctx.session_closed.load(Ordering::SeqCst)
            }
        };
        if closed {
            break;
        }
        let is_active = ctx
            .state
            .read()
            .is_ok_and(|st| st.initialized && !st.shutdown);
        if !is_active {
            continue;
        }
        poll_and_push_sidecar_updates(ctx, &mut seen_revisions);
    }
}

fn poll_and_push_sidecar_updates<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    seen_revisions: &mut HashMap<ProjectId, u64>,
) {
    let cancel = ctx.session_closed_token();
    // Seed watcher's `seen_revisions` from any revisions already notified by this session.
    if let Ok(st) = ctx.state.read() {
        for (pid, &rev) in &st.notified_revisions {
            let entry = seen_revisions.entry(pid.clone()).or_insert(0);
            if rev > *entry {
                *entry = rev;
            }
        }
    }

    let updates = ctx
        .manager
        .poll_sidecar_updates_since(seen_revisions, &cancel);
    if updates.is_empty() || cancel.load(Ordering::Relaxed) {
        return;
    }

    let open_snapshot = ctx.open_docs_snapshot();
    for update in updates {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let pid = update.project_id;
        let edit = update.edit;
        let already_notified = ctx
            .state
            .read()
            .is_ok_and(|st| st.notified_revisions.get(&pid).copied().unwrap_or(0) >= edit.revision);
        if already_notified {
            continue;
        }
        let _ = ctx.finalize_edit_refresh(
            &pid,
            &edit,
            &open_snapshot,
            Some("Reload external dexrs edits"),
            &cancel,
        );
    }
}

/// Processes one incoming message on the reader thread. Returns `true` when `exit` is received.
fn handle_incoming_message<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    queue: &Arc<WorkQueue<WorkerTask>>,
    msg: RpcMessage,
    exit_code: &mut Option<i32>,
) -> bool {
    match msg {
        RpcMessage::Batch(items) => {
            for item in items {
                if handle_incoming_message(ctx, queue, item, exit_code) {
                    return true;
                }
            }
            false
        }
        RpcMessage::Response(resp) => {
            let id = match &resp {
                RpcResponse::Ok { id, .. } => Some(id),
                RpcResponse::Err { id, .. } => id.as_ref(),
            };
            if let Some(req_id) = id {
                if let Ok(mut st) = ctx.state.write() {
                    st.pending_server_requests.remove(req_id);
                }
            }
            false
        }
        RpcMessage::Notification(notif) => {
            if notif.method == "exit" {
                ctx.mark_session_closed();
                ctx.cancels.cancel_all();
                let was_shutdown = ctx.state.read().is_ok_and(|st| st.shutdown);
                *exit_code = Some(i32::from(!was_shutdown));
                return true;
            }
            handle_notification(ctx, queue, &notif);
            false
        }
        RpcMessage::Request(req) => {
            if req.method == "exit" {
                ctx.mark_session_closed();
                ctx.cancels.cancel_all();
                let was_shutdown = ctx.state.read().is_ok_and(|st| st.shutdown);
                *exit_code = Some(i32::from(!was_shutdown));
                return true;
            }
            handle_request_on_reader(ctx, queue, req);
            false
        }
    }
}

fn handle_notification<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    queue: &Arc<WorkQueue<WorkerTask>>,
    notif: &RpcNotification,
) {
    match notif.method.as_str() {
        "initialized" => {
            let pending = ctx
                .state
                .write()
                .ok()
                .filter(|st| st.initialized && !st.shutdown)
                .map(|mut st| std::mem::take(&mut st.pending_init_progress))
                .unwrap_or_default();
            for name in pending {
                ctx.report_work_done("dexrs", &format!("Indexed {name}"));
            }
        }
        "$/cancelRequest" => {
            if let Some(id_val) = notif.params.as_ref().and_then(|p| p.get("id")) {
                if let Ok(req_id) = RequestId::from_json(id_val) {
                    let _ = ctx.cancels.cancel(&req_id);
                }
            }
        }
        "$/setTrace" => {
            if let Some(val) = notif
                .params
                .as_ref()
                .and_then(|p| p.get("value"))
                .and_then(JsonValue::as_string)
            {
                if let Ok(mut st) = ctx.state.write() {
                    st.trace = val;
                }
            }
        }
        "workspace/didChangeConfiguration" => {
            if let Some(settings_val) = notif.params.as_ref().and_then(|p| p.get("settings")) {
                let enable_export = if let Ok(mut st) = ctx.state.write() {
                    let before = st.settings.export_all;
                    st.settings.apply_json(settings_val);
                    !before && st.settings.export_all
                } else {
                    false
                };
                if enable_export {
                    for proj in ctx.manager.list_projects() {
                        let _ = ctx.manager.schedule_export_all(&proj.id);
                    }
                }
            }
        }
        "workspace/didChangeWorkspaceFolders" => {
            let is_init = ctx
                .state
                .read()
                .is_ok_and(|st| st.initialized && !st.shutdown);
            if !is_init {
                return;
            }
            if let Some(added) = notif
                .params
                .as_ref()
                .and_then(|p| p.get("event"))
                .and_then(|e| e.get("added"))
            {
                for folder in added.items() {
                    if let Some(uri) = folder.get("uri").and_then(JsonValue::as_string) {
                        if let Ok(path) = uri_to_path(&uri) {
                            if let Ok(Some(summary)) = ctx.manager.discover_for_path(&path) {
                                if ctx.opts.export_all || ctx.settings().export_all {
                                    let _ = ctx.manager.schedule_export_all(&summary.id);
                                } else {
                                    let _ = ctx.manager.schedule_plan(&summary.id);
                                }
                            }
                        }
                    }
                }
            }
        }
        "textDocument/didOpen" => {
            let is_init = ctx
                .state
                .read()
                .is_ok_and(|st| st.initialized && !st.shutdown);
            if !is_init {
                return;
            }
            let Some(td) = notif.params.as_ref().and_then(|p| p.get("textDocument")) else {
                return;
            };
            let Some(uri) = td.get("uri").and_then(JsonValue::as_string) else {
                return;
            };
            let text = td
                .get("text")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            let version = td.get("version").and_then(JsonValue::as_i64);

            let Ok(raw_path) = uri_to_path(&uri) else {
                return;
            };
            let existed_on_disk = raw_path.exists();
            let canon_path = canonicalize_best_effort(&raw_path);

            let mut project_id = ctx.manager.resolve_uri_to_project(&uri).map(|(pid, _)| pid);
            if project_id.is_none() {
                if let Ok(Some(summary)) = ctx.manager.discover_for_path(&raw_path) {
                    let _ = ctx.manager.schedule_plan(&summary.id);
                    project_id = Some(summary.id);
                }
            }

            if let Ok(mut st) = ctx.state.write() {
                st.open_docs.insert(
                    canon_path.clone(),
                    OpenDocument {
                        client_uri: uri.clone(),
                        version,
                        text: text.clone(),
                        project_id,
                    },
                );
            }

            let was_empty_and_missing =
                (text.is_empty() || text == "\n" || text == "\r\n") && !existed_on_disk;
            let _ = queue.push(WorkerTask::DidOpen {
                client_uri: uri,
                canon_path,
                was_empty_and_missing,
                cancel: ctx.session_closed_token(),
            });
        }
        "textDocument/didChange" => {
            let is_init = ctx
                .state
                .read()
                .is_ok_and(|st| st.initialized && !st.shutdown);
            if !is_init {
                return;
            }
            let Some(params) = notif.params.as_ref() else {
                return;
            };
            let Some(td) = params.get("textDocument") else {
                return;
            };
            let Some(uri) = td.get("uri").and_then(JsonValue::as_string) else {
                return;
            };
            let version = td.get("version").and_then(JsonValue::as_i64);
            let Ok(raw_path) = uri_to_path(&uri) else {
                return;
            };
            let canon_path = canonicalize_best_effort(&raw_path);
            let new_text = params
                .get("contentChanges")
                .and_then(|cc| cc.items().last())
                .and_then(|c| c.get("text"))
                .and_then(JsonValue::as_string);

            if let Ok(mut st) = ctx.state.write() {
                if let Some(doc) = st.open_docs.get_mut(&canon_path) {
                    doc.version = version;
                    if let Some(t) = new_text {
                        doc.text = t;
                    }
                }
            }
        }
        "textDocument/didClose" => {
            let is_init = ctx
                .state
                .read()
                .is_ok_and(|st| st.initialized && !st.shutdown);
            if !is_init {
                return;
            }
            let Some(uri) = notif
                .params
                .as_ref()
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(JsonValue::as_string)
            else {
                return;
            };
            if let Ok(raw_path) = uri_to_path(&uri) {
                let canon_path = canonicalize_best_effort(&raw_path);
                if let Ok(mut st) = ctx.state.write() {
                    st.open_docs.remove(&canon_path);
                }
            }
            ctx.clear_diagnostics(&uri);
        }
        "textDocument/didSave" => {
            let is_init = ctx
                .state
                .read()
                .is_ok_and(|st| st.initialized && !st.shutdown);
            if !is_init {
                return;
            }
            let Some(uri) = notif
                .params
                .as_ref()
                .and_then(|p| p.get("textDocument"))
                .and_then(|td| td.get("uri"))
                .and_then(JsonValue::as_string)
            else {
                return;
            };
            let _ = queue.push(WorkerTask::DidSave {
                client_uri: uri,
                cancel: ctx.session_closed_token(),
            });
        }
        _ => {}
    }
}

fn handle_request_on_reader<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    queue: &Arc<WorkQueue<WorkerTask>>,
    req: RpcRequest,
) {
    let (initialized, shutdown) = ctx
        .state
        .read()
        .map_or((false, false), |st| (st.initialized, st.shutdown));

    if shutdown {
        ctx.send_response(RpcResponse::err(
            Some(req.id),
            INVALID_REQUEST,
            "server is shutting down",
        ));
        return;
    }

    if req.method == "initialize" {
        if initialized {
            ctx.send_response(RpcResponse::err(
                Some(req.id),
                INVALID_REQUEST,
                "server already initialized",
            ));
            return;
        }
        let (result, plan_ids) = handle_initialize(ctx, req.params.as_ref());
        ctx.send_response(RpcResponse::ok(req.id, result));
        let want_export_all = ctx.opts.export_all || ctx.settings().export_all;
        for pid in plan_ids {
            if want_export_all {
                let _ = ctx.manager.schedule_export_all(&pid);
            } else {
                let _ = ctx.manager.schedule_plan(&pid);
            }
        }
        return;
    }

    if !initialized {
        ctx.send_response(RpcResponse::err(
            Some(req.id),
            SERVER_NOT_INITIALIZED,
            "server not initialized",
        ));
        return;
    }

    if req.method == "shutdown" {
        if let Ok(mut st) = ctx.state.write() {
            st.shutdown = true;
        }
        ctx.cancels.cancel_all();
        ctx.send_response(RpcResponse::ok(req.id, JsonValue::Null));
        return;
    }

    let guard = ctx.cancels.register(req.id.clone());
    if !queue.push(WorkerTask::Request { req, guard }) {
        // Queue already closed.
    }
}

fn handle_initialize<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    params: Option<&JsonValue>,
) -> (JsonValue, Vec<ProjectId>) {
    let caps = ClientCapabilities::from_json(params.and_then(|p| p.get("capabilities")));
    let mut settings = LspSettings::default();
    if let Some(init_opts) = params.and_then(|p| p.get("initializationOptions")) {
        settings.apply_json(init_opts);
    }

    if let Ok(mut st) = ctx.state.write() {
        st.initialized = true;
        st.caps = caps;
        st.settings = settings;
    }

    let mut plan_ids: Vec<ProjectId> = Vec::new();
    let mut progress_names: Vec<String> = Vec::new();

    // 1. Attach initial_spec from CLI / LspOptions.
    if let Some(spec) = ctx.opts.initial_spec.clone() {
        if let Ok(summary) = ctx.manager.open_project(spec) {
            plan_ids.push(summary.id);
            progress_names.push(summary.name);
        }
    }

    // 2. Attach project from initializationOptions if provided.
    if let Some(init_opts) = params.and_then(|p| p.get("initializationOptions")) {
        if let Some(spec) = parse_project_spec_from_json(init_opts) {
            if let Ok(summary) = ctx.manager.open_project(spec) {
                plan_ids.push(summary.id);
                progress_names.push(summary.name);
            }
        }
    }

    // 3. Auto-discover from workspaceFolders, rootUri, rootPath only when neither
    // `initial_spec` nor `initializationOptions` opened an explicit project.
    if plan_ids.is_empty() {
        let mut candidate_paths: Vec<PathBuf> = Vec::new();
        if let Some(folders) = params.and_then(|p| p.get("workspaceFolders")) {
            for folder in folders.items() {
                if let Some(uri) = folder.get("uri").and_then(JsonValue::as_string) {
                    if let Ok(p) = uri_to_path(&uri) {
                        candidate_paths.push(p);
                    }
                }
            }
        }
        if let Some(root_uri) = params
            .and_then(|p| p.get("rootUri"))
            .and_then(JsonValue::as_string)
        {
            if let Ok(p) = uri_to_path(&root_uri) {
                candidate_paths.push(p);
            }
        }
        if let Some(root_path) = params
            .and_then(|p| p.get("rootPath"))
            .and_then(JsonValue::as_string)
        {
            if !root_path.is_empty() {
                candidate_paths.push(PathBuf::from(root_path));
            }
        }

        for path in candidate_paths {
            if let Ok(Some(summary)) = ctx.manager.discover_for_path(&path) {
                plan_ids.push(summary.id);
            }
        }
    }

    if !progress_names.is_empty() {
        if let Ok(mut st) = ctx.state.write() {
            st.pending_init_progress.extend(progress_names);
        }
    }

    (build_initialize_result(), plan_ids)
}

fn execute_worker_task<W: Write + Send>(ctx: &Arc<LspContext<W>>, task: WorkerTask) {
    match task {
        WorkerTask::DidOpen {
            client_uri,
            canon_path,
            was_empty_and_missing,
            cancel,
        } => {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let materialize = was_empty_and_missing || ctx.should_materialize_path(&canon_path);
            let Ok(file) = ctx
                .manager
                .read_file_for_uri(&client_uri, materialize, &cancel)
            else {
                return;
            };
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if was_empty_and_missing {
                let settings = ctx.settings();
                let open_doc = {
                    let mut st = ctx
                        .state
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(doc) = st.open_docs.get_mut(&canon_path) {
                        doc.project_id = Some(file.project_id.clone());
                        let snapshot = doc.clone();
                        doc.text = file.text.to_string();
                        Some(snapshot)
                    } else {
                        None
                    }
                };
                if let Some(doc) = open_doc {
                    if settings.dexrs_reload {
                        ctx.send_notification(
                            "dexrs/buffersReloaded",
                            JsonValue::object([
                                ("projectId", JsonValue::str(file.project_id.as_str())),
                                ("revision", JsonValue::int(file.edits_revision as i64)),
                                ("filtersChanged", JsonValue::Bool(false)),
                                ("uris", JsonValue::strs([&doc.client_uri])),
                                (
                                    "files",
                                    JsonValue::Array(vec![JsonValue::object([
                                        ("uri", JsonValue::str(&doc.client_uri)),
                                        ("relPath", JsonValue::str(&file.rel_path)),
                                        ("text", JsonValue::str(&file.text)),
                                    ])]),
                                ),
                            ]),
                        );
                    } else {
                        let edit = ctx.build_workspace_edit(&[(doc, file.text.to_string())]);
                        let _ = ctx.send_server_request(
                            "workspace/applyEdit",
                            Some(JsonValue::object([
                                ("label", JsonValue::str("Materialize dexrs source")),
                                ("edit", edit),
                            ])),
                        );
                    }
                }
            }
            if !cancel.load(Ordering::Relaxed) {
                ctx.publish_diagnostics_for_file(&client_uri, &file);
            }
        }
        WorkerTask::DidSave { client_uri, cancel } => {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let materialize = ctx.should_materialize_uri(&client_uri);
            if let Ok(file) = ctx
                .manager
                .read_file_for_uri(&client_uri, materialize, &cancel)
            {
                if !cancel.load(Ordering::Relaxed) {
                    ctx.publish_diagnostics_for_file(&client_uri, &file);
                }
            }
        }
        WorkerTask::Request { req, guard } => {
            if ctx.session_closed.load(Ordering::Relaxed) {
                return;
            }
            if guard.is_cancelled() {
                ctx.send_response(RpcResponse::err(
                    Some(req.id),
                    REQUEST_CANCELLED,
                    "request cancelled",
                ));
                return;
            }
            let cancel_token = guard.token();
            let outcome = dispatch_request(ctx, &req.method, req.params.as_ref(), &cancel_token);
            if ctx.session_closed.load(Ordering::Relaxed) {
                return;
            }
            let resp = match outcome {
                Ok(val) => {
                    if guard.is_cancelled() {
                        RpcResponse::err(Some(req.id), REQUEST_CANCELLED, "request cancelled")
                    } else {
                        RpcResponse::ok(req.id, val)
                    }
                }
                Err(err) => RpcResponse::Err {
                    id: Some(req.id),
                    error: err,
                },
            };
            ctx.send_response(resp);
        }
    }
}

fn dispatch_request<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    method: &str,
    params: Option<&JsonValue>,
    cancel: &AtomicBool,
) -> Result<JsonValue, RpcErrorObject> {
    match method {
        // Standard LSP 3.17 handlers
        "textDocument/definition" => handlers::handle_definition(ctx, params, false, cancel),
        "textDocument/declaration" => handlers::handle_definition(ctx, params, true, cancel),
        "textDocument/typeDefinition" => handlers::handle_type_definition(ctx, params, cancel),
        "textDocument/implementation" => handlers::handle_implementation(ctx, params, cancel),
        "textDocument/references" => handlers::handle_references(ctx, params, false, cancel),
        "textDocument/hover" => handlers::handle_hover(ctx, params, cancel),
        "textDocument/documentHighlight" => {
            handlers::handle_document_highlight(ctx, params, cancel)
        }
        "textDocument/documentSymbol" => handlers::handle_document_symbol(ctx, params, cancel),
        "workspace/symbol" => handlers::handle_workspace_symbol(ctx, params, cancel),
        "workspaceSymbol/resolve" => handlers::handle_workspace_symbol_resolve(ctx, params, cancel),
        "textDocument/prepareCallHierarchy" => {
            handlers::handle_prepare_call_hierarchy(ctx, params, cancel)
        }
        "callHierarchy/incomingCalls" => {
            handlers::handle_call_hierarchy_incoming(ctx, params, cancel)
        }
        "callHierarchy/outgoingCalls" => {
            handlers::handle_call_hierarchy_outgoing(ctx, params, cancel)
        }
        "textDocument/prepareTypeHierarchy" => {
            handlers::handle_prepare_type_hierarchy(ctx, params, cancel)
        }
        "typeHierarchy/supertypes" => {
            handlers::handle_type_hierarchy_supertypes(ctx, params, cancel)
        }
        "typeHierarchy/subtypes" => handlers::handle_type_hierarchy_subtypes(ctx, params, cancel),
        "textDocument/inlayHint" => handlers::handle_inlay_hint(ctx, params, cancel),
        "textDocument/codeLens" => handlers::handle_code_lens(ctx, params, cancel),
        "textDocument/codeAction" => handlers::handle_code_action(ctx, params, cancel),
        "workspace/executeCommand" => handlers::handle_execute_command(ctx, params, cancel),
        "textDocument/prepareRename" => handlers::handle_prepare_rename(ctx, params, cancel),
        "textDocument/rename" => handlers::handle_rename(ctx, params, cancel),
        "textDocument/semanticTokens/full" => {
            handlers::handle_semantic_tokens_full(ctx, params, cancel)
        }

        // Custom dexrs/* extensions (Neovim & custom client parity)
        "dexrs/openProject" => custom::handle_open_project(ctx, params),
        "dexrs/closeProject" => custom::handle_close_project(ctx, params),
        "dexrs/reloadProject" => custom::handle_reload_project(ctx, params),
        "dexrs/listProjects" => Ok(custom::handle_list_projects(ctx)),
        "dexrs/status" => custom::handle_status(ctx, params),
        "dexrs/exportAll" => custom::handle_export_all(ctx, params),
        "dexrs/smali" | "dexrs/smaliTarget" => custom::handle_smali(ctx, params, cancel),
        "dexrs/fromSmali" => custom::handle_from_smali(ctx, params, cancel),
        "dexrs/references" => custom::handle_references(ctx, params, false, cancel),
        "dexrs/referencesSupers" => custom::handle_references(ctx, params, true, cancel),
        "dexrs/fallbacks" => custom::handle_fallbacks(ctx, params, cancel),
        "dexrs/setComment" => custom::handle_set_comment(ctx, params, cancel),
        "dexrs/searchStrings" => custom::handle_search_strings(ctx, params, cancel),
        "dexrs/outline" => custom::handle_outline(ctx, params, cancel),
        "dexrs/info" => custom::handle_info(ctx, params, cancel),
        "dexrs/manifest" => custom::handle_manifest(ctx, params),
        "dexrs/resolveResource" => custom::handle_resolve_resource(ctx, params),
        "dexrs/searchResources" => custom::handle_search_resources(ctx, params),
        "dexrs/listPackages" => custom::handle_list_packages(ctx, params),
        "dexrs/getFilters" => custom::handle_get_filters(ctx, params),
        "dexrs/setFilters" => custom::handle_set_filters(ctx, params),
        "dexrs/togglePreset" => custom::handle_toggle_preset(ctx, params),
        "dexrs/addExcludePackage" => custom::handle_add_exclude_package(ctx, params),
        "dexrs/ir" => custom::handle_ir(ctx, params, cancel),
        "dexrs/reconfigureBuffer" => custom::handle_reconfigure_buffer(ctx, params, cancel),
        "dexrs/importMappings" => custom::handle_import_mappings(ctx, params, cancel),
        "dexrs/exportMappings" => custom::handle_export_mappings(ctx, params),
        "dexrs/searchConstants" => custom::handle_search_constants(ctx, params, cancel),
        "dexrs/findCalls" => custom::handle_find_calls(ctx, params, cancel),
        "dexrs/findCallPath" => custom::handle_find_call_path(ctx, params, cancel),
        "dexrs/eval" => custom::handle_eval(ctx, params, cancel),
        "dexrs/evalSessionOpen" => custom::handle_eval_session_open(ctx, params, cancel),
        "dexrs/evalSessionCall" => custom::handle_eval_session_call(ctx, params, cancel),
        "dexrs/evalSessionClose" => custom::handle_eval_session_close(ctx, params),

        _ => Err(RpcErrorObject::new(
            METHOD_NOT_FOUND,
            format!("method not found: {method}"),
        )),
    }
}

/// Resolves a `file://` URI and LSP [`Position`] into a [`ResolvedCursor`] on the project engine,
/// converting [`ProjectError`] cleanly to LSP error codes without overwriting open buffers on disk
/// when running in generic mode (`dexrsReload: false`).
pub(crate) fn resolve_uri_position<W: Write + Send>(
    ctx: &Arc<LspContext<W>>,
    uri: &str,
    pos: Position,
    cancel: &AtomicBool,
) -> Result<crate::project::ResolvedCursor, RpcErrorObject> {
    let materialize = ctx.should_materialize_uri(uri);
    let file = ctx
        .manager
        .read_file_for_uri(uri, materialize, cancel)
        .map_err(|e| project_err_to_rpc(&e))?;
    let utf16_offset = file.line_index.position_to_offset(pos);
    ctx.manager
        .resolve_cursor_with_materialize(uri, utf16_offset, materialize, cancel)
        .map_err(|e| project_err_to_rpc(&e))
}

/// Helper for parsing an optional `projectId` / `project_id` parameter and resolving it via
/// [`ProjectManager::resolve_default_project`].
pub(crate) fn resolve_project_id_param(
    manager: &ProjectManager,
    params: Option<&JsonValue>,
) -> Result<ProjectId, RpcErrorObject> {
    let explicit = params
        .and_then(|p| protocol::string_field(p, &["projectId", "project_id"]))
        .map(ProjectId::parse)
        .transpose()
        .map_err(|e| project_err_to_rpc(&e))?;
    manager
        .resolve_default_project(explicit.as_ref())
        .map_err(|e| project_err_to_rpc(&e))
}

/// Helper to construct a JSON-RPC `INVALID_PARAMS` error.
pub(crate) fn invalid_params(msg: impl Into<String>) -> RpcErrorObject {
    RpcErrorObject::new(INVALID_PARAMS, msg)
}

/// Encodes a zero-width position helper if needed by callers.
#[allow(dead_code)]
pub(crate) fn point_range_json(pos: Position) -> JsonValue {
    JsonValue::object([
        ("start", position_to_json(pos)),
        ("end", position_to_json(pos)),
    ])
}
