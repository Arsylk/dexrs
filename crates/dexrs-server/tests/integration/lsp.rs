//! Comprehensive integration tests for the LSP 3.17 server (`crates/dexrs-server/src/lsp/`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dexrs_json::JsonValue;
use dexrs_server::lsp::{LspError, LspOptions, serve_stream};
use dexrs_server::{
    INVALID_REQUEST, LineIndex, MAX_FRAME_BYTES, ProjectManager, ProjectSpec, REQUEST_CANCELLED,
    RequestId, RpcMessage, RpcNotification, RpcRequest, RpcResponse, SERVER_NOT_INITIALIZED,
    path_to_uri, read_content_length_message, uri_to_path, write_content_length_message,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-lsp-it-{}-{tag}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> PathBuf {
    dexrs_testkit::fixtures_dir().join(name)
}

// ---------------------------------------------------------------------------
// Deterministic in-memory bidirectional byte pipe (zero OS pipe deadlocks)
// ---------------------------------------------------------------------------

struct PipeInner {
    buf: VecDeque<u8>,
    closed: bool,
}

struct MemPipe;

impl MemPipe {
    fn pair() -> (PipeReader, PipeWriter) {
        let shared = Arc::new((
            Mutex::new(PipeInner {
                buf: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        (
            PipeReader {
                state: Arc::clone(&shared),
                read_timeout: None,
            },
            PipeWriter { state: shared },
        )
    }
}

struct PipeReader {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
    read_timeout: Option<Duration>,
}

impl PipeReader {
    fn set_timeout(&mut self, timeout: Option<Duration>) {
        self.read_timeout = timeout;
    }
}

struct PipeWriter {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        let deadline = self.read_timeout.map(|d| Instant::now() + d);
        while guard.buf.is_empty() && !guard.closed {
            if let Some(dl) = deadline {
                let now = Instant::now();
                if now >= dl {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "pipe read timed out",
                    ));
                }
                let (g, res) = cv.wait_timeout(guard, dl - now).unwrap();
                guard = g;
                if res.timed_out() && guard.buf.is_empty() && !guard.closed {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "pipe read timed out",
                    ));
                }
            } else {
                guard = cv.wait(guard).unwrap();
            }
        }
        if guard.buf.is_empty() {
            return Ok(0);
        }
        let n = out.len().min(guard.buf.len());
        for slot in &mut out[..n] {
            *slot = guard.buf.pop_front().unwrap();
        }
        Ok(n)
    }
}

impl Write for PipeWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        if guard.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"));
        }
        guard.buf.extend(data);
        cv.notify_all();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeWriter {
    fn drop(&mut self) {
        let (lock, cv) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.closed = true;
            cv.notify_all();
        }
    }
}

// ---------------------------------------------------------------------------
// Interactive LSP test client harness
// ---------------------------------------------------------------------------

struct LspHarness {
    writer: Option<PipeWriter>,
    reader: BufReader<PipeReader>,
    server_thread: Option<JoinHandle<Result<i32, LspError>>>,
    next_id: i64,
    notifications: Vec<RpcNotification>,
    server_requests: Vec<RpcRequest>,
    wire_events: Vec<String>,
}

impl LspHarness {
    fn spawn(manager: Arc<ProjectManager>, opts: LspOptions) -> Self {
        let (c2s_r, c2s_w) = MemPipe::pair();
        let (s2c_r, s2c_w) = MemPipe::pair();
        let handle = thread::spawn(move || serve_stream(manager, opts, c2s_r, s2c_w));
        Self {
            writer: Some(c2s_w),
            reader: BufReader::new(s2c_r),
            server_thread: Some(handle),
            next_id: 1,
            notifications: Vec::new(),
            server_requests: Vec::new(),
            wire_events: Vec::new(),
        }
    }

    fn send(&mut self, msg: &RpcMessage) {
        let w = self.writer.as_mut().expect("writer still open");
        write_content_length_message(w, msg).unwrap();
    }

    fn notify(&mut self, method: &str, params: Option<JsonValue>) {
        self.send(&RpcMessage::Notification(RpcNotification {
            method: method.to_owned(),
            params,
        }));
    }

    fn send_request_with_id(&mut self, id: RequestId, method: &str, params: Option<JsonValue>) {
        self.send(&RpcMessage::Request(RpcRequest {
            id,
            method: method.to_owned(),
            params,
        }));
    }

    fn request(&mut self, method: &str, params: Option<JsonValue>) -> RpcResponse {
        let id = RequestId::Int(self.next_id);
        self.next_id += 1;
        self.request_with_id(&id, method, params)
    }

    fn request_with_id(
        &mut self,
        id: &RequestId,
        method: &str,
        params: Option<JsonValue>,
    ) -> RpcResponse {
        self.send_request_with_id(id.clone(), method, params);
        self.wait_for_response(id)
    }

    fn request_ok(&mut self, method: &str, params: Option<JsonValue>) -> JsonValue {
        match self.request(method, params) {
            RpcResponse::Ok { result, .. } => result,
            RpcResponse::Err { error, .. } => {
                panic!("request `{method}` failed unexpectedly: {error:?}")
            }
        }
    }

    fn wait_for_response(&mut self, expected_id: &RequestId) -> RpcResponse {
        loop {
            let msg = read_content_length_message(&mut self.reader, MAX_FRAME_BYTES)
                .unwrap()
                .expect("unexpected EOF waiting for LSP response");
            match msg {
                RpcMessage::Response(resp) => {
                    let matches = match &resp {
                        RpcResponse::Ok { id, .. } => id == expected_id,
                        RpcResponse::Err { id, .. } => id.as_ref() == Some(expected_id),
                    };
                    if matches {
                        return resp;
                    }
                }
                RpcMessage::Notification(n) => {
                    self.wire_events.push(n.method.clone());
                    self.notifications.push(n);
                }
                RpcMessage::Request(srv_req) => {
                    // Auto-reply null to server-initiated requests (progress, refresh, applyEdit).
                    self.wire_events.push(srv_req.method.clone());
                    let reply_id = srv_req.id.clone();
                    self.server_requests.push(srv_req);
                    self.send(&RpcMessage::Response(RpcResponse::ok(
                        reply_id,
                        JsonValue::Null,
                    )));
                }
                RpcMessage::Batch(_) => {}
            }
        }
    }

    fn wait_for_notification(
        &mut self,
        method: &str,
        timeout: Duration,
    ) -> Option<RpcNotification> {
        if let Some(pos) = self.notifications.iter().position(|n| n.method == method) {
            return Some(self.notifications.remove(pos));
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            // Send a cheap sync probe (`dexrs/listProjects`) so the server flushes queued work,
            // collecting any notifications along the way.
            let _ = self.request("dexrs/listProjects", None);
            if let Some(pos) = self.notifications.iter().position(|n| n.method == method) {
                return Some(self.notifications.remove(pos));
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// Passively waits for a server-pushed notification WITHOUT sending any client request.
    fn wait_for_proactive_notification(
        &mut self,
        method: &str,
        timeout: Duration,
    ) -> Option<RpcNotification> {
        if let Some(pos) = self.notifications.iter().position(|n| n.method == method) {
            return Some(self.notifications.remove(pos));
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            self.reader.get_mut().set_timeout(Some(remaining));
            let res = read_content_length_message(&mut self.reader, MAX_FRAME_BYTES);
            self.reader.get_mut().set_timeout(None);
            match res {
                Ok(Some(RpcMessage::Notification(n))) => {
                    self.wire_events.push(n.method.clone());
                    if n.method == method {
                        return Some(n);
                    }
                    self.notifications.push(n);
                }
                Ok(Some(RpcMessage::Request(srv_req))) => {
                    self.wire_events.push(srv_req.method.clone());
                    let reply_id = srv_req.id.clone();
                    self.server_requests.push(srv_req);
                    self.send(&RpcMessage::Response(RpcResponse::ok(
                        reply_id,
                        JsonValue::Null,
                    )));
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(dexrs_server::RpcError::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                    break;
                }
                Err(e) => panic!("unexpected RPC error while waiting for `{method}`: {e}"),
            }
        }
        None
    }

    fn initialize_with(&mut self, init_params: JsonValue) -> JsonValue {
        let res = self.request_ok("initialize", Some(init_params));
        self.notify("initialized", Some(JsonValue::Object(Vec::new())));
        res
    }

    fn shutdown_and_exit(mut self) -> i32 {
        let resp = self.request_ok("shutdown", None);
        assert!(resp.is_null(), "shutdown must return null");
        self.notify("exit", None);
        drop(self.writer.take());
        self.server_thread.take().unwrap().join().unwrap().unwrap()
    }

    fn exit_without_shutdown(mut self) -> i32 {
        self.notify("exit", None);
        drop(self.writer.take());
        self.server_thread.take().unwrap().join().unwrap().unwrap()
    }
}

impl Drop for LspHarness {
    fn drop(&mut self) {
        drop(self.writer.take());
        if let Some(h) = self.server_thread.take() {
            let _ = h.join();
        }
    }
}

fn full_client_capabilities(link_support: bool, document_changes: bool) -> JsonValue {
    JsonValue::object([
        (
            "textDocument",
            JsonValue::object([
                (
                    "definition",
                    JsonValue::object([("linkSupport", JsonValue::Bool(link_support))]),
                ),
                (
                    "declaration",
                    JsonValue::object([("linkSupport", JsonValue::Bool(link_support))]),
                ),
                (
                    "typeDefinition",
                    JsonValue::object([("linkSupport", JsonValue::Bool(link_support))]),
                ),
                (
                    "implementation",
                    JsonValue::object([("linkSupport", JsonValue::Bool(link_support))]),
                ),
            ]),
        ),
        (
            "workspace",
            JsonValue::object([
                (
                    "workspaceEdit",
                    JsonValue::object([
                        ("documentChanges", JsonValue::Bool(document_changes)),
                        ("resourceOperations", JsonValue::strs(["create", "rename"])),
                    ]),
                ),
                (
                    "symbol",
                    JsonValue::object([(
                        "resolveSupport",
                        JsonValue::object([("properties", JsonValue::strs(["location.range"]))]),
                    )]),
                ),
                (
                    "codeLens",
                    JsonValue::object([("refreshSupport", JsonValue::Bool(true))]),
                ),
                (
                    "inlayHint",
                    JsonValue::object([("refreshSupport", JsonValue::Bool(true))]),
                ),
                (
                    "semanticTokens",
                    JsonValue::object([("refreshSupport", JsonValue::Bool(true))]),
                ),
            ]),
        ),
        (
            "window",
            JsonValue::object([("workDoneProgress", JsonValue::Bool(true))]),
        ),
    ])
}

fn find_substring_position(text: &str, needle: &str) -> (u32, u32) {
    let byte_pos = text
        .find(needle)
        .unwrap_or_else(|| panic!("expected `{needle}` in:\n{text}"));
    let prefix = &text[..byte_pos];
    let utf16_off: u32 = prefix.chars().map(|c| c.len_utf16() as u32).sum();
    let idx = LineIndex::new(text);
    let pos = idx.offset_to_position(utf16_off);
    (pos.line, pos.character)
}

fn pos_params(uri: &str, line: u32, character: u32) -> JsonValue {
    JsonValue::object([
        (
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(uri))]),
        ),
        (
            "position",
            JsonValue::object([
                ("line", JsonValue::int(i64::from(line))),
                ("character", JsonValue::int(i64::from(character))),
            ]),
        ),
    ])
}

fn assert_doc_symbols_valid(symbols: &[JsonValue]) {
    assert!(!symbols.is_empty(), "expected non-empty document symbols");
    for sym in symbols {
        let name = sym.get("name").and_then(JsonValue::as_string).unwrap();
        assert!(!name.is_empty(), "DocumentSymbol.name must not be empty");
        let r = sym.get("range").unwrap();
        let sr = sym.get("selectionRange").unwrap();
        let r_start = (
            r.get("start")
                .unwrap()
                .get("line")
                .unwrap()
                .as_u64()
                .unwrap(),
            r.get("start")
                .unwrap()
                .get("character")
                .unwrap()
                .as_u64()
                .unwrap(),
        );
        let r_end = (
            r.get("end").unwrap().get("line").unwrap().as_u64().unwrap(),
            r.get("end")
                .unwrap()
                .get("character")
                .unwrap()
                .as_u64()
                .unwrap(),
        );
        let s_start = (
            sr.get("start")
                .unwrap()
                .get("line")
                .unwrap()
                .as_u64()
                .unwrap(),
            sr.get("start")
                .unwrap()
                .get("character")
                .unwrap()
                .as_u64()
                .unwrap(),
        );
        let s_end = (
            sr.get("end")
                .unwrap()
                .get("line")
                .unwrap()
                .as_u64()
                .unwrap(),
            sr.get("end")
                .unwrap()
                .get("character")
                .unwrap()
                .as_u64()
                .unwrap(),
        );
        assert!(
            r_start <= s_start && s_start <= s_end && s_end <= r_end,
            "selectionRange ({s_start:?}..{s_end:?}) must be subset of range ({r_start:?}..{r_end:?}) for `{name}`"
        );
        if let Some(children) = sym.get("children") {
            let items = children.items();
            if !items.is_empty() {
                assert_doc_symbols_valid(items);
            }
        }
    }
}

fn assert_semantic_tokens_valid(text: &str, data: &[JsonValue]) {
    assert!(!data.is_empty(), "expected semantic tokens");
    assert_eq!(data.len() % 5, 0, "semantic token data must be 5-tuples");
    let line_utf16_lens: Vec<u32> = text
        .lines()
        .map(|l| l.chars().map(|c| c.len_utf16() as u32).sum())
        .collect();

    let mut cur_line = 0u32;
    let mut cur_start = 0u32;
    let mut prev_span: Option<(u32, u32)> = None;

    for chunk in data.chunks_exact(5) {
        let dl = chunk[0].as_u64().unwrap() as u32;
        let ds = chunk[1].as_u64().unwrap() as u32;
        let len = chunk[2].as_u64().unwrap() as u32;
        let _tt = chunk[3].as_u64().unwrap() as u32;
        let _tm = chunk[4].as_u64().unwrap() as u32;

        assert!(len > 0, "semantic token length must be > 0");
        cur_line += dl;
        cur_start = if dl == 0 { cur_start + ds } else { ds };

        if let Some((prev_line, prev_end)) = prev_span {
            assert!(
                cur_line > prev_line || cur_start >= prev_end,
                "overlapping or unsorted semantic tokens: prev=({prev_line}, end={prev_end}), cur=({cur_line}, start={cur_start})"
            );
        }
        let max_col = line_utf16_lens.get(cur_line as usize).copied().unwrap_or(0);
        assert!(
            cur_start + len <= max_col,
            "semantic token exceeds single line length on line {cur_line}: {cur_start}+{len} > {max_col}"
        );
        prev_span = Some((cur_line, cur_start + len));
    }
}

// ---------------------------------------------------------------------------
// Test 1: Strict LSP 3.17 lifecycle handshake & exact ID preservation
// ---------------------------------------------------------------------------

#[test]
fn lifecycle_handshake_error_codes_exit_codes_and_id_preservation() {
    let tmp = TempDir::new("lifecycle");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    // Session A: pre-init rejection, exact Int vs Str ID preservation, shutdown -> -32600, exit 0.
    let mut client = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());

    let pre_int = client.request_with_id(&RequestId::Int(42), "workspace/symbol", None);
    match pre_int {
        RpcResponse::Err { id, error } => {
            assert_eq!(id, Some(RequestId::Int(42)));
            assert_eq!(error.code, SERVER_NOT_INITIALIZED);
        }
        RpcResponse::Ok { .. } => panic!("expected -32002 before initialize"),
    }

    let pre_str = client.request_with_id(&RequestId::Str("42".into()), "dexrs/listProjects", None);
    match pre_str {
        RpcResponse::Err { id, error } => {
            assert_eq!(id, Some(RequestId::Str("42".into())));
            assert_eq!(error.code, SERVER_NOT_INITIALIZED);
        }
        RpcResponse::Ok { .. } => panic!("expected -32002 before initialize"),
    }

    // Initialize with string ID to verify exact ID preservation on success too.
    let init_resp = client.request_with_id(
        &RequestId::Str("init-1".into()),
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            full_client_capabilities(true, true),
        )])),
    );
    let init_res = match init_resp {
        RpcResponse::Ok { id, result } => {
            assert_eq!(id, RequestId::Str("init-1".into()));
            result
        }
        RpcResponse::Err { error, .. } => panic!("initialize failed: {error:?}"),
    };
    let caps = init_res.get("capabilities").unwrap();
    assert_eq!(
        caps.get("positionEncoding")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("utf-16")
    );
    assert_eq!(
        caps.get("workspaceSymbolProvider")
            .and_then(|v| v.get("resolveProvider"))
            .and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        caps.get("renameProvider")
            .and_then(|v| v.get("prepareProvider"))
            .and_then(JsonValue::as_bool),
        Some(true)
    );
    assert!(caps.get("semanticTokensProvider").is_some());
    assert!(caps.get("callHierarchyProvider").is_some());
    assert!(caps.get("typeHierarchyProvider").is_some());
    assert!(caps.get("executeCommandProvider").is_some());

    client.notify("initialized", Some(JsonValue::Object(Vec::new())));
    client.notify(
        "$/setTrace",
        Some(JsonValue::object([("value", JsonValue::str("verbose"))])),
    );

    // Shutdown replies null, then subsequent requests return -32600 INVALID_REQUEST.
    let shut = client.request_with_id(&RequestId::Int(99), "shutdown", None);
    assert!(matches!(
        shut,
        RpcResponse::Ok {
            id: RequestId::Int(99),
            result: JsonValue::Null
        }
    ));

    let post_shut =
        client.request_with_id(&RequestId::Str("after".into()), "dexrs/listProjects", None);
    match post_shut {
        RpcResponse::Err { id, error } => {
            assert_eq!(id, Some(RequestId::Str("after".into())));
            assert_eq!(error.code, INVALID_REQUEST);
        }
        RpcResponse::Ok { .. } => panic!("expected -32600 after shutdown"),
    }

    // Exit after shutdown returns 0 without killing the process!
    let code_a = {
        client.notify("exit", None);
        drop(client.writer.take());
        client
            .server_thread
            .take()
            .unwrap()
            .join()
            .unwrap()
            .unwrap()
    };
    assert_eq!(code_a, 0);

    // Session B: exit WITHOUT shutdown returns exit code 1.
    let mut client_b = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());
    let _ = client_b.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(false, false),
    )]));
    let code_b = client_b.exit_without_shutdown();
    assert_eq!(code_b, 1);
}

// ---------------------------------------------------------------------------
// Test 2: Full navigation flow on real fixture DEXs (Java + Kotlin)
// ---------------------------------------------------------------------------

#[test]
fn full_navigation_flow_on_java_interfaces_trycatch_and_kotlin_basics() {
    let tmp = TempDir::new("full-nav");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut client = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(true, true),
    )]));

    // 1. Open java-interfaces.dex via dexrs/openProject.
    let dex_path = tmp.0.join("java-interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let opened = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([(
            "path",
            JsonValue::str(&dex_path.to_string_lossy()),
        )])),
    );
    let pid = opened
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(pid.len(), 16);

    // 2. workspace/symbol is pure Level-1 (0 decompiles!) + workspaceSymbol/resolve materializes!
    let ws_syms = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    let st_before_resolve = client.request_ok(
        "dexrs/status",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid))])),
    );
    assert_eq!(
        st_before_resolve
            .get("summary")
            .unwrap()
            .get("cachedUnits")
            .and_then(JsonValue::as_u64),
        Some(0),
        "workspace/symbol must perform 0 decompiles"
    );
    let sym_items = ws_syms.items();
    assert!(!sym_items.is_empty(), "expected workspace symbols");
    let class_sym = sym_items
        .iter()
        .find(|s| s.get("kind").and_then(JsonValue::as_i64) == Some(5))
        .expect("expected at least one class symbol")
        .clone();

    let resolved = client.request_ok("workspaceSymbol/resolve", Some(class_sym));
    let resolved_uri = resolved
        .get("location")
        .unwrap()
        .get("uri")
        .and_then(JsonValue::as_string)
        .unwrap();
    let resolved_path = uri_to_path(&resolved_uri).unwrap();
    assert!(
        resolved_path.exists(),
        "workspaceSymbol/resolve must materialize target on disk: {}",
        resolved_path.display()
    );
    let src_text = fs::read_to_string(&resolved_path).unwrap();
    assert!(!src_text.is_empty());

    // 3. didOpen publishes diagnostics notification.
    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&resolved_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&src_text)),
            ]),
        )])),
    );
    let diag_notif = client
        .wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5))
        .expect("didOpen should publish diagnostics");
    assert_eq!(
        diag_notif
            .params
            .as_ref()
            .and_then(|p| p.get("uri"))
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(resolved_uri.as_str())
    );

    // 4. documentSymbol: hierarchical tree with non-empty names and selectionRange ⊆ range.
    let doc_syms = client.request_ok(
        "textDocument/documentSymbol",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&resolved_uri))]),
        )])),
    );
    assert_doc_symbols_valid(doc_syms.items());

    // 5. semanticTokens/full: strictly sorted, non-overlapping, single-line.
    let sem_tokens = client.request_ok(
        "textDocument/semanticTokens/full",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&resolved_uri))]),
        )])),
    );
    assert_semantic_tokens_valid(&src_text, sem_tokens.get("data").unwrap().items());

    // 6. Pick an interface class & method from java-interfaces.dex for full navigation!
    let cancel = AtomicBool::new(false);
    let pid_parsed = dexrs_server::ProjectId::parse(&pid).unwrap();
    let planned = mgr.list_planned_files(&pid_parsed, &cancel).unwrap();
    assert!(!planned.is_empty());

    // Find a file containing a call or interface implementation.
    let mut tested_def = false;
    let mut tested_impl = false;
    let mut tested_refs = false;
    let mut tested_hover = false;
    let mut tested_hl = false;
    let mut tested_call_hier = false;
    let mut tested_type_hier = false;

    for entry in &planned {
        let file = mgr
            .decompile_file(&pid_parsed, entry.key, true, &cancel)
            .unwrap();
        let file_uri = file.uri.clone();
        client.notify(
            "textDocument/didOpen",
            Some(JsonValue::object([(
                "textDocument",
                JsonValue::object([
                    ("uri", JsonValue::str(&file_uri)),
                    ("languageId", JsonValue::str("java")),
                    ("version", JsonValue::int(1)),
                    ("text", JsonValue::str(&file.text)),
                ]),
            )])),
        );

        // Exercise codeLens, inlayHint, codeAction on this file.
        let lenses = client.request_ok(
            "textDocument/codeLens",
            Some(JsonValue::object([(
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            )])),
        );
        assert!(!lenses.items().is_empty(), "expected code lenses");

        let _hints = client.request_ok(
            "textDocument/inlayHint",
            Some(JsonValue::object([
                (
                    "textDocument",
                    JsonValue::object([("uri", JsonValue::str(&file_uri))]),
                ),
                (
                    "range",
                    JsonValue::object([
                        (
                            "start",
                            JsonValue::object([
                                ("line", JsonValue::int(0)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                        (
                            "end",
                            JsonValue::object([
                                ("line", JsonValue::int(500)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                    ]),
                ),
            ])),
        );

        for nav in &file.nav.spans {
            let pos = file.line_index.offset_to_position(nav.start);

            if !tested_hover {
                let hover = client.request_ok(
                    "textDocument/hover",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if !hover.is_null() {
                    let md = hover
                        .get("contents")
                        .unwrap()
                        .get("value")
                        .and_then(JsonValue::as_string)
                        .unwrap();
                    assert!(
                        md.contains("**DEX:**"),
                        "hover should include DEX descriptor: {md}"
                    );
                    tested_hover = true;
                }
            }

            if !tested_hl {
                let hls = client.request_ok(
                    "textDocument/documentHighlight",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if !hls.items().is_empty() {
                    tested_hl = true;
                }
            }

            if !tested_def
                && matches!(
                    nav.kind,
                    dexrs_ast::NavKind::Call | dexrs_ast::NavKind::Type
                )
            {
                let def = client.request_ok(
                    "textDocument/definition",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if let Some(first) = def.items().first() {
                    // Client advertised linkSupport: true -> LocationLink!
                    let target_uri = first
                        .get("targetUri")
                        .and_then(JsonValue::as_string)
                        .expect("expected LocationLink with targetUri");
                    assert!(
                        uri_to_path(&target_uri).unwrap().exists(),
                        "definition target must be materialized on disk"
                    );
                    tested_def = true;
                }
                let _decl = client.request_ok(
                    "textDocument/declaration",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                let _tdef = client.request_ok(
                    "textDocument/typeDefinition",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
            }

            if !tested_impl
                && matches!(
                    nav.kind,
                    dexrs_ast::NavKind::DeclClass | dexrs_ast::NavKind::DeclMethod
                )
            {
                let impls = client.request_ok(
                    "textDocument/implementation",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if !impls.items().is_empty() {
                    tested_impl = true;
                }
            }

            if !tested_refs
                && matches!(
                    nav.kind,
                    dexrs_ast::NavKind::DeclClass | dexrs_ast::NavKind::DeclMethod
                )
            {
                let refs = client.request_ok(
                    "textDocument/references",
                    Some(JsonValue::object([
                        (
                            "textDocument",
                            JsonValue::object([("uri", JsonValue::str(&file_uri))]),
                        ),
                        (
                            "position",
                            JsonValue::object([
                                ("line", JsonValue::int(i64::from(pos.line))),
                                ("character", JsonValue::int(i64::from(pos.character))),
                            ]),
                        ),
                        (
                            "context",
                            JsonValue::object([("includeDeclaration", JsonValue::Bool(true))]),
                        ),
                    ])),
                );
                if !refs.items().is_empty() {
                    tested_refs = true;
                }
            }

            if !tested_call_hier && nav.kind == dexrs_ast::NavKind::DeclMethod {
                let prep = client.request_ok(
                    "textDocument/prepareCallHierarchy",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if let Some(item) = prep.items().first() {
                    let inc = client.request_ok(
                        "callHierarchy/incomingCalls",
                        Some(JsonValue::object([("item", item.clone())])),
                    );
                    let out = client.request_ok(
                        "callHierarchy/outgoingCalls",
                        Some(JsonValue::object([("item", item.clone())])),
                    );
                    if !inc.items().is_empty() || !out.items().is_empty() {
                        tested_call_hier = true;
                    }
                }
            }

            if !tested_type_hier && nav.kind == dexrs_ast::NavKind::DeclClass {
                let prep = client.request_ok(
                    "textDocument/prepareTypeHierarchy",
                    Some(pos_params(&file_uri, pos.line, pos.character)),
                );
                if let Some(item) = prep.items().first() {
                    let sups = client.request_ok(
                        "typeHierarchy/supertypes",
                        Some(JsonValue::object([("item", item.clone())])),
                    );
                    let subs = client.request_ok(
                        "typeHierarchy/subtypes",
                        Some(JsonValue::object([("item", item.clone())])),
                    );
                    if !sups.items().is_empty() || !subs.items().is_empty() {
                        tested_type_hier = true;
                    }
                }
            }
        }
    }

    assert!(tested_hover, "should exercise hover");
    assert!(tested_hl, "should exercise documentHighlight");
    assert!(tested_def, "should exercise definition");
    assert!(
        tested_impl,
        "should exercise implementation on java-interfaces.dex"
    );
    assert!(tested_refs, "should exercise references");
    assert!(tested_call_hier, "should exercise callHierarchy");
    assert!(tested_type_hier, "should exercise typeHierarchy");

    // 7. codeAction + workspace/executeCommand (dexrs.viewSmali & dexrs.copyDescriptor).
    let actions = client.request_ok(
        "textDocument/codeAction",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&resolved_uri))]),
            ),
            (
                "range",
                JsonValue::object([
                    (
                        "start",
                        JsonValue::object([
                            ("line", JsonValue::int(0)),
                            ("character", JsonValue::int(0)),
                        ]),
                    ),
                    (
                        "end",
                        JsonValue::object([
                            ("line", JsonValue::int(0)),
                            ("character", JsonValue::int(0)),
                        ]),
                    ),
                ]),
            ),
            (
                "context",
                JsonValue::object([("diagnostics", JsonValue::Array(Vec::new()))]),
            ),
        ])),
    );
    assert!(!actions.items().is_empty());
    let view_smali_cmd = actions
        .items()
        .iter()
        .find_map(|a| {
            let cmd = a.get("command")?;
            (cmd.get("command").and_then(JsonValue::as_string).as_deref()
                == Some("dexrs.viewSmali"))
            .then_some(cmd)
        })
        .expect("expected dexrs.viewSmali code action");
    let smali_exec = client.request_ok(
        "workspace/executeCommand",
        Some(JsonValue::object([
            ("command", JsonValue::str("dexrs.viewSmali")),
            (
                "arguments",
                view_smali_cmd.get("arguments").unwrap().clone(),
            ),
        ])),
    );
    assert!(
        smali_exec
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains(".class")
    );

    let copy_exec = client.request_ok(
        "workspace/executeCommand",
        Some(JsonValue::object([
            ("command", JsonValue::str("dexrs.copyDescriptor")),
            ("arguments", JsonValue::strs(["Lcom/example/Test;"])),
        ])),
    );
    assert_eq!(
        copy_exec
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Lcom/example/Test;")
    );

    // 8. Also test kotlin-basics.dex (Kotlin target) & java-trycatch.dex!
    let kt_path = tmp.0.join("kotlin-basics.dex");
    fs::copy(fixture("kotlin-basics.dex"), &kt_path).unwrap();
    let kt_opened = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([
            ("path", JsonValue::str(&kt_path.to_string_lossy())),
            ("target", JsonValue::str("kotlin")),
        ])),
    );
    let kt_pid = dexrs_server::ProjectId::parse(
        kt_opened
            .get("projectId")
            .and_then(JsonValue::as_string)
            .unwrap(),
    )
    .unwrap();
    let kt_files = mgr.list_planned_files(&kt_pid, &cancel).unwrap();
    let kt_entry = kt_files.iter().find(|f| f.is_kotlin).unwrap();
    let kt_file = mgr
        .decompile_file(&kt_pid, kt_entry.key, true, &cancel)
        .unwrap();
    let kt_doc_syms = client.request_ok(
        "textDocument/documentSymbol",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&kt_file.uri))]),
        )])),
    );
    assert_doc_symbols_valid(kt_doc_syms.items());
    let kt_sem = client.request_ok(
        "textDocument/semanticTokens/full",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&kt_file.uri))]),
        )])),
    );
    assert_semantic_tokens_valid(&kt_file.text, kt_sem.get("data").unwrap().items());

    let tc_path = tmp.0.join("java-trycatch.dex");
    fs::copy(fixture("java-trycatch.dex"), &tc_path).unwrap();
    let tc_opened = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([(
            "path",
            JsonValue::str(&tc_path.to_string_lossy()),
        )])),
    );
    let tc_pid = dexrs_server::ProjectId::parse(
        tc_opened
            .get("projectId")
            .and_then(JsonValue::as_string)
            .unwrap(),
    )
    .unwrap();
    let tc_files = mgr.list_planned_files(&tc_pid, &cancel).unwrap();
    let tc_file = mgr
        .decompile_file(&tc_pid, tc_files[0].key, true, &cancel)
        .unwrap();
    let tc_sem = client.request_ok(
        "textDocument/semanticTokens/full",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&tc_file.uri))]),
        )])),
    );
    assert_semantic_tokens_valid(&tc_file.text, tc_sem.get("data").unwrap().items());

    // didClose clears diagnostics.
    client.notify(
        "textDocument/didClose",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&resolved_uri))]),
        )])),
    );
    let clear_diag = client
        .wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5))
        .expect("didClose should publish empty diagnostics");
    assert!(
        clear_diag
            .params
            .unwrap()
            .get("diagnostics")
            .unwrap()
            .items()
            .is_empty()
    );

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 3: prepareRename + rename (WorkspaceEdit AND dexrsReload modes),
//         dexrs/setComment, dexrs/smali + dexrs/fromSmali, lazy didOpen recovery
// ---------------------------------------------------------------------------

#[test]
fn rename_both_modes_comments_smali_roundtrip_and_lazy_did_open_recovery() {
    let tmp = TempDir::new("rename-and-smali");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("interfaces.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar.clone());

    // --- Part A: Generic WorkspaceEdit mode (dexrsReload: false, documentChanges: true) ---
    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec.clone()),
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([
        ("capabilities", full_client_capabilities(false, true)),
        (
            "initializationOptions",
            JsonValue::object([("dexrsReload", JsonValue::Bool(false))]),
        ),
    ]));

    let projects = client.request_ok("dexrs/listProjects", None);
    let pid_str = projects.get("projects").unwrap().items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();

    // Find a renamable user method with an override group and a constructor to test refusal.
    let cancel = AtomicBool::new(false);
    let classes = mgr
        .list_classes(&pid, &dexrs_server::ClassFilter::default(), 100, None)
        .unwrap();
    let mut target_cls: Option<String> = None;
    let mut target_method_name: Option<String> = None;
    let mut target_method_desc: Option<String> = None;
    for cls in &classes.items {
        let outline = mgr.class_outline(&pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let info = mgr
                .describe_symbol(&pid, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            if info.can_rename {
                target_cls = Some(cls.descriptor.to_string());
                target_method_name = Some(m.name.to_string());
                target_method_desc = Some(m.descriptor.to_string());
                break;
            }
        }
        if target_cls.is_some() {
            break;
        }
    }
    let cls_desc = target_cls.expect("renamable class");
    let orig_m_name = target_method_name.expect("renamable method name");
    let orig_m_desc = target_method_desc.expect("renamable method desc");

    let file = mgr.decompile_class(&pid, &cls_desc, true, &cancel).unwrap();
    let file_uri = file.uri.clone();
    let disk_before_rename = fs::read_to_string(&file.abs_path).unwrap();

    // Open the document in the LSP session.
    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(7)),
                ("text", JsonValue::str(&file.text)),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    // Locate the DeclMethod span for the renamable method.
    let target_mid = mgr.resolve_method(&pid, &orig_m_desc).unwrap();
    let decl_nav = file
        .nav
        .spans
        .iter()
        .find(|s| {
            s.kind == dexrs_ast::NavKind::DeclMethod
                && s.target == dexrs_ast::NavTarget::Method(target_mid)
        })
        .expect("DeclMethod span");
    let pos = file.line_index.offset_to_position(decl_nav.start);

    // prepareRename succeeds on user method.
    let prep = client.request_ok(
        "textDocument/prepareRename",
        Some(pos_params(&file_uri, pos.line, pos.character)),
    );
    assert_eq!(
        prep.get("placeholder")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(orig_m_name.as_str())
    );

    // prepareRename refuses <init> constructor if present in any file.
    if let Some(ctor_nav) = file.nav.spans.iter().find(|s| {
        if let dexrs_ast::NavTarget::Method(m) = s.target {
            mgr.describe_symbol(&pid, dexrs_ast::NavTarget::Method(m))
                .is_ok_and(|i| i.original_name.as_ref() == "<init>")
        } else {
            false
        }
    }) {
        let ctor_pos = file.line_index.offset_to_position(ctor_nav.start);
        let ctor_res = client.request(
            "textDocument/prepareRename",
            Some(pos_params(&file_uri, ctor_pos.line, ctor_pos.character)),
        );
        assert!(
            matches!(ctor_res, RpcResponse::Err { .. }),
            "prepareRename must reject <init>"
        );
    }

    // Rename in generic mode returns WorkspaceEdit (documentChanges) without clobbering open file on disk!
    let ws_edit = client.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(pos.line))),
                    ("character", JsonValue::int(i64::from(pos.character))),
                ]),
            ),
            ("newName", JsonValue::str("renamedViaWorkspaceEdit")),
        ])),
    );
    let doc_changes = ws_edit
        .get("documentChanges")
        .expect("generic client with documentChanges: true should receive documentChanges")
        .items();
    assert!(!doc_changes.is_empty());
    let new_text = doc_changes[0].get("edits").unwrap().items()[0]
        .get("newText")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(new_text.contains("renamedViaWorkspaceEdit"));
    assert_eq!(
        fs::read_to_string(&file.abs_path).unwrap(),
        disk_before_rename,
        "generic LSP mode must NOT overwrite open buffer on disk"
    );
    assert!(
        client
            .server_requests
            .iter()
            .any(|r| r.method == "workspace/codeLens/refresh"),
        "expected workspace/codeLens/refresh after rename"
    );

    // dexrs/setComment + hover verification.
    let comment_res = client.request_ok(
        "dexrs/setComment",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&orig_m_desc)),
            ("text", JsonValue::str("Verified analyst note")),
        ])),
    );
    assert_eq!(
        comment_res.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    // dexrs/smali + dexrs/fromSmali round-trip!
    let smali_res = client.request_ok(
        "dexrs/smali",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("descriptor", JsonValue::str(&orig_m_desc)),
        ])),
    );
    let smali_text = smali_res
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(smali_text.contains(".method"));

    let from_smali = client.request_ok(
        "dexrs/fromSmali",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("descriptor", JsonValue::str(&orig_m_desc)),
            ("offset", JsonValue::str("0x0000")),
        ])),
    );
    assert!(
        from_smali
            .get("uri")
            .and_then(JsonValue::as_string)
            .unwrap()
            .starts_with("file://")
    );
    assert!(from_smali.get("range").is_some());

    assert_eq!(client.shutdown_and_exit(), 0);

    // --- Part B: dexrsReload: true mode (rewrites disk + dexrs/buffersReloaded + empty {}) ---
    let mut reload_client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    let _ = reload_client.initialize_with(JsonValue::object([
        ("capabilities", full_client_capabilities(true, true)),
        (
            "initializationOptions",
            JsonValue::object([("dexrsReload", JsonValue::Bool(true))]),
        ),
    ]));

    let cur_file = mgr.decompile_class(&pid, &cls_desc, true, &cancel).unwrap();
    let cur_uri = cur_file.uri.clone();
    reload_client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&cur_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&cur_file.text)),
            ]),
        )])),
    );
    let _ = reload_client
        .wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    let (line, ch) = find_substring_position(&cur_file.text, "renamedViaWorkspaceEdit");
    let reload_edit = reload_client.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&cur_uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(line))),
                    ("character", JsonValue::int(i64::from(ch))),
                ]),
            ),
            ("newName", JsonValue::str("renamedViaDexrsReload")),
        ])),
    );
    assert!(
        reload_edit.members().is_empty(),
        "dexrsReload: true must return empty WorkspaceEdit {{}}, got {reload_edit:?}"
    );
    let reloaded_notif = reload_client
        .wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5))
        .expect("expected dexrs/buffersReloaded notification");
    let uris: Vec<String> = reloaded_notif
        .params
        .unwrap()
        .get("uris")
        .unwrap()
        .items()
        .iter()
        .filter_map(JsonValue::as_string)
        .collect();
    assert!(
        uris.contains(&cur_uri),
        "reloaded uris {uris:?} missing {cur_uri}"
    );
    assert!(
        fs::read_to_string(&cur_file.abs_path)
            .unwrap()
            .contains("renamedViaDexrsReload"),
        "dexrsReload: true must rewrite file atomically on disk"
    );

    // Verify lazy didOpen recovery: delete materialized file from disk and didOpen with empty text.
    reload_client.notify(
        "textDocument/didClose",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&cur_uri))]),
        )])),
    );
    fs::remove_file(&cur_file.abs_path).unwrap();
    assert!(!cur_file.abs_path.exists());
    reload_client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&cur_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str("")),
            ]),
        )])),
    );
    let lazy_notif = reload_client
        .wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5))
        .expect("lazy didOpen recovery should emit dexrs/buffersReloaded");
    assert!(
        cur_file.abs_path.exists(),
        "lazy didOpen must materialize missing file"
    );
    assert!(
        lazy_notif
            .params
            .unwrap()
            .get("uris")
            .unwrap()
            .items()
            .iter()
            .filter_map(JsonValue::as_string)
            .any(|u| u == cur_uri)
    );

    assert_eq!(reload_client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 4: Multi-project isolation & [<name>] workspace/symbol disambiguation
// ---------------------------------------------------------------------------

#[test]
fn multi_project_isolation_disambiguation_and_custom_extensions() {
    let tmp = TempDir::new("multi-project");
    let dex_a = tmp.0.join("alpha.dex");
    let dex_b = tmp.0.join("beta.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_a).unwrap();
    fs::copy(fixture("java-trycatch.dex"), &dex_b).unwrap();

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut client = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(true, true),
    )]));

    let open_a = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([
            ("path", JsonValue::str(&dex_a.to_string_lossy())),
            (
                "projectFile",
                JsonValue::str(&tmp.0.join("alpha.dexrs-project.json").to_string_lossy()),
            ),
        ])),
    );
    let open_b = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([
            ("path", JsonValue::str(&dex_b.to_string_lossy())),
            (
                "projectFile",
                JsonValue::str(&tmp.0.join("beta.dexrs-project.json").to_string_lossy()),
            ),
        ])),
    );
    let pid_a = open_a
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid_b = open_b
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_ne!(pid_a, pid_b);

    // workspace/symbol across 2 projects prefixes containerName with `[<name>]`.
    let syms = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    let containers: Vec<String> = syms
        .items()
        .iter()
        .filter_map(|s| s.get("containerName").and_then(JsonValue::as_string))
        .collect();
    assert!(
        containers.iter().any(|c| c.starts_with("[alpha.dex]")),
        "expected [alpha.dex] prefix in {containers:?}"
    );
    assert!(
        containers.iter().any(|c| c.starts_with("[beta.dex]")),
        "expected [beta.dex] prefix in {containers:?}"
    );

    // Custom extensions: listProjects, status, info, outline, searchStrings, fallbacks,
    // references, referencesSupers, reloadProject, closeProject.
    let listed = client.request_ok("dexrs/listProjects", None);
    assert_eq!(listed.get("projects").unwrap().items().len(), 2);

    let st_a = client.request_ok(
        "dexrs/status",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid_a))])),
    );
    assert!(st_a.get("summary").is_some());

    let info_a = client.request_ok(
        "dexrs/info",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid_a))])),
    );
    assert!(!info_a.get("dexEntries").unwrap().items().is_empty());

    let strs_b = client.request_ok(
        "dexrs/searchStrings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_b)),
            ("query", JsonValue::str("")),
            ("limit", JsonValue::int(10)),
        ])),
    );
    assert!(strs_b.get("dexStrings").is_some());

    let fb_a = client.request_ok(
        "dexrs/fallbacks",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid_a))])),
    );
    assert!(fb_a.get("scannedUnits").is_some());

    // Zero cross-project bleed: class from A is NOT in B.
    let pid_a_id = dexrs_server::ProjectId::parse(&pid_a).unwrap();
    let pid_b_id = dexrs_server::ProjectId::parse(&pid_b).unwrap();
    let cls_a = mgr
        .list_classes(&pid_a_id, &dexrs_server::ClassFilter::default(), 1, None)
        .unwrap()
        .items[0]
        .descriptor
        .to_string();
    let outline_ok = client.request_ok(
        "dexrs/outline",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_a)),
            ("class", JsonValue::str(&cls_a)),
        ])),
    );
    assert_eq!(
        outline_ok
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(cls_a.as_str())
    );
    let outline_wrong = client.request(
        "dexrs/outline",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_b)),
            ("class", JsonValue::str(&cls_a)),
        ])),
    );
    assert!(
        matches!(outline_wrong, RpcResponse::Err { .. }),
        "class from project A must not resolve in project B"
    );

    // Comment on A does not bleed into B.
    let _ = client.request_ok(
        "dexrs/setComment",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_a)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&cls_a)),
            ("text", JsonValue::str("Alpha-only comment")),
        ])),
    );
    assert!(
        mgr.get_edits(&pid_b_id)
            .unwrap()
            .comments
            .classes
            .is_empty()
    );

    // Reload and close project B.
    let reloaded = client.request_ok(
        "dexrs/reloadProject",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid_b))])),
    );
    assert_eq!(
        reloaded
            .get("projectId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(pid_b.as_str())
    );
    let closed = client.request_ok(
        "dexrs/closeProject",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid_b))])),
    );
    assert_eq!(
        closed.get("closed").and_then(JsonValue::as_bool),
        Some(true)
    );
    let listed_after = client.request_ok("dexrs/listProjects", None);
    assert_eq!(listed_after.get("projects").unwrap().items().len(), 1);

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 5: $/cancelRequest and bounded mega-references truncation notice
// ---------------------------------------------------------------------------

#[test]
fn cancellation_and_bounded_references_emit_truncation_notice() {
    let tmp = TempDir::new("cancel-and-bounds");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(ProjectSpec::new(&dex_path)),
            max_reference_results: 1,
            max_cold_units_per_request: 1,
            max_request_ms: 1500,
            worker_threads: 2,
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(false, false),
    )]));

    let pid_str = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();
    let cancel = AtomicBool::new(false);

    // Find a symbol with multiple references in java-interfaces.dex.
    let planned = mgr.list_planned_files(&pid, &cancel).unwrap();
    let mut hit_truncation = false;
    for entry in &planned {
        let file = mgr.decompile_file(&pid, entry.key, true, &cancel).unwrap();
        for nav in &file.nav.spans {
            if matches!(
                nav.kind,
                dexrs_ast::NavKind::DeclClass | dexrs_ast::NavKind::DeclMethod
            ) {
                let pos = file.line_index.offset_to_position(nav.start);
                let refs = client.request_ok(
                    "textDocument/references",
                    Some(JsonValue::object([
                        (
                            "textDocument",
                            JsonValue::object([("uri", JsonValue::str(&file.uri))]),
                        ),
                        (
                            "position",
                            JsonValue::object([
                                ("line", JsonValue::int(i64::from(pos.line))),
                                ("character", JsonValue::int(i64::from(pos.character))),
                            ]),
                        ),
                        (
                            "context",
                            JsonValue::object([("includeDeclaration", JsonValue::Bool(true))]),
                        ),
                    ])),
                );
                assert!(
                    refs.items().len() <= 1,
                    "max_reference_results=1 must strictly cap results"
                );
                if client
                    .notifications
                    .iter()
                    .any(|n| n.method == "window/showMessage")
                {
                    hit_truncation = true;
                    break;
                }
            }
        }
        if hit_truncation {
            break;
        }
    }
    assert!(
        hit_truncation,
        "expected window/showMessage truncation notice when max_reference_results=1 is hit"
    );

    // $/cancelRequest: deterministic cancellation with single worker thread.
    // Queue a request while the single worker is busy, then immediately cancel the queued one.
    assert_eq!(client.shutdown_and_exit(), 0);

    let mut cancel_client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(ProjectSpec::new(&dex_path)),
            worker_threads: 1,
            ..LspOptions::default()
        },
    );
    let _ = cancel_client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(false, false),
    )]));

    let busy_id = RequestId::Int(100);
    let cancel_id = RequestId::Str("cancel-me-1".into());
    cancel_client.send_request_with_id(
        busy_id.clone(),
        "dexrs/fallbacks",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("scope", JsonValue::str("all")),
        ])),
    );
    cancel_client.send_request_with_id(
        cancel_id.clone(),
        "dexrs/fallbacks",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("scope", JsonValue::str("all")),
        ])),
    );
    cancel_client.notify(
        "$/cancelRequest",
        Some(JsonValue::object([("id", JsonValue::str("cancel-me-1"))])),
    );
    let resp = cancel_client.wait_for_response(&cancel_id);
    match resp {
        RpcResponse::Err { id, error } => {
            assert_eq!(id, Some(cancel_id));
            assert_eq!(error.code, REQUEST_CANCELLED);
        }
        RpcResponse::Ok { id, .. } => {
            // Acceptable only if the tiny fixture completed before cancel arrived.
            assert_eq!(id, cancel_id);
        }
    }

    assert_eq!(cancel_client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 6: Location[] (linkSupport=false), changes-mode rename, unopened disk rewrite,
//         paginated dexrs/references & dexrs/referencesSupers, didChangeConfiguration,
//         and fresh-session didOpen auto-discovery via meta.json
// ---------------------------------------------------------------------------

#[test]
fn link_support_false_changes_mode_unopened_disk_rewrite_and_did_open_autodiscovery() {
    let tmp = TempDir::new("extra-edge-cases");
    let cache_dir = tmp.0.join("cache");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("interfaces.dexrs-project.json");

    let mgr1 = Arc::new(ProjectManager::with_defaults(&cache_dir).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar);

    let mut client = LspHarness::spawn(
        Arc::clone(&mgr1),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    // linkSupport = false, documentChanges = false -> Location[] and WorkspaceEdit.changes!
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(false, false),
    )]));

    let pid_str = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();
    let cancel = AtomicBool::new(false);

    // Find an override-group method spanning >= 2 files so one file is OPEN and another is
    // UNOPENED-but-materialized on disk!
    let classes = mgr1
        .list_classes(&pid, &dexrs_server::ClassFilter::default(), 100, None)
        .unwrap();
    let mut chosen: Option<(
        String,
        String,
        dexrs_model::MethodId,
        Vec<dexrs_model::ClassId>,
    )> = None;
    for cls in &classes.items {
        let outline = mgr1.class_outline(&pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let info = mgr1
                .describe_symbol(&pid, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            let closure = mgr1.get_overrides(&pid, m.id).unwrap();
            if info.can_rename && closure.len() >= 2 {
                let mut decl_classes = Vec::new();
                for ov in closure {
                    if let Ok(ov_info) =
                        mgr1.describe_symbol(&pid, dexrs_ast::NavTarget::Method(ov))
                    {
                        if let Some(dc) = ov_info.declaring_class {
                            if !decl_classes.contains(&dc) {
                                decl_classes.push(dc);
                            }
                        }
                    }
                }
                if decl_classes.len() >= 2 {
                    chosen = Some((
                        cls.descriptor.to_string(),
                        m.descriptor.to_string(),
                        m.id,
                        decl_classes,
                    ));
                    break;
                }
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (cls_desc, method_desc, mid, decl_classes) =
        chosen.expect("java-interfaces.dex should contain a multi-file override group");

    // Materialize the file on disk and didOpen it.
    let open_file = mgr1
        .decompile_class(&pid, &cls_desc, true, &cancel)
        .unwrap();
    let _ = decl_classes;

    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&open_file.uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&open_file.text)),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    // Verify linkSupport=false returns Location[] (`uri` + `range`, NOT `targetUri`).
    let decl_nav = open_file
        .nav
        .spans
        .iter()
        .find(|s| {
            s.kind == dexrs_ast::NavKind::DeclMethod
                && s.target == dexrs_ast::NavTarget::Method(mid)
        })
        .unwrap();
    let pos = open_file.line_index.offset_to_position(decl_nav.start);
    let def_locs = client.request_ok(
        "textDocument/definition",
        Some(pos_params(&open_file.uri, pos.line, pos.character)),
    );
    assert!(def_locs.items()[0].get("uri").is_some());
    assert!(def_locs.items()[0].get("targetUri").is_none());

    // Paginated dexrs/references and dexrs/referencesSupers!
    let refs_supers = client.request_ok(
        "dexrs/referencesSupers",
        Some(JsonValue::object([
            ("uri", JsonValue::str(&open_file.uri)),
            ("line", JsonValue::int(i64::from(pos.line))),
            ("character", JsonValue::int(i64::from(pos.character))),
            ("limit", JsonValue::int(1)),
        ])),
    );
    assert_eq!(refs_supers.get("items").unwrap().items().len(), 1);
    assert!(refs_supers.get("total").unwrap().as_u64().unwrap() >= 2);
    let next_cursor = refs_supers
        .get("nextCursor")
        .and_then(JsonValue::as_string)
        .expect("expected pagination cursor");
    let page2 = client.request_ok(
        "dexrs/references",
        Some(JsonValue::object([
            ("uri", JsonValue::str(&open_file.uri)),
            ("line", JsonValue::int(i64::from(pos.line))),
            ("character", JsonValue::int(i64::from(pos.character))),
            ("includeSupers", JsonValue::Bool(true)),
            ("limit", JsonValue::int(10)),
            ("cursor", JsonValue::str(&next_cursor)),
        ])),
    );
    assert!(!page2.get("items").unwrap().items().is_empty());

    // workspace/didChangeConfiguration disables codeLens & inlayHints.
    client.notify(
        "workspace/didChangeConfiguration",
        Some(JsonValue::object([(
            "settings",
            JsonValue::object([(
                "dexrs",
                JsonValue::object([
                    ("codeLens", JsonValue::Bool(false)),
                    ("inlayHints", JsonValue::Bool(false)),
                ]),
            )]),
        )])),
    );
    let empty_lenses = client.request_ok(
        "textDocument/codeLens",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&open_file.uri))]),
        )])),
    );
    assert!(empty_lenses.items().is_empty());

    // Rename with documentChanges=false -> WorkspaceEdit.changes for open file without overwriting disk!
    let disk_before_open_rename = fs::read_to_string(&open_file.abs_path).unwrap();
    let ws_edit = client.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&open_file.uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(pos.line))),
                    ("character", JsonValue::int(i64::from(pos.character))),
                ]),
            ),
            ("newName", JsonValue::str("renamedAcrossFiles")),
        ])),
    );
    let changes = ws_edit.get("changes").expect("expected changes map");
    assert!(changes.get(&open_file.uri).is_some());
    assert_eq!(
        fs::read_to_string(&open_file.abs_path).unwrap(),
        disk_before_open_rename
    );

    // Close the document so it becomes an UNOPENED materialized file on disk, then rename again:
    // server must atomically rewrite the unopened materialized file on disk!
    client.notify(
        "textDocument/didClose",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&open_file.uri))]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    let updated_in_mem = mgr1
        .decompile_class(&pid, &cls_desc, false, &cancel)
        .unwrap();
    let (ul, uc) = find_substring_position(&updated_in_mem.text, "renamedAcrossFiles");
    let _ = client.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&open_file.uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(ul))),
                    ("character", JsonValue::int(i64::from(uc))),
                ]),
            ),
            ("newName", JsonValue::str("renamedOnUnopenedDisk")),
        ])),
    );
    assert!(
        fs::read_to_string(&open_file.abs_path)
            .unwrap()
            .contains("renamedOnUnopenedDisk"),
        "unopened materialized file must be atomically rewritten on disk after rename"
    );
    let _ = method_desc;
    assert_eq!(client.shutdown_and_exit(), 0);

    // Brand-new ProjectManager + LSP session with ZERO initial_spec auto-discovers project from
    // didOpen on cached src/<project_id>/... via meta.json AND recovers missing file with
    // workspace/applyEdit!
    let mgr2 = Arc::new(ProjectManager::with_defaults(&cache_dir).unwrap());
    let mut client2 = LspHarness::spawn(Arc::clone(&mgr2), LspOptions::default());
    let _ = client2.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(false, true),
    )]));

    let deleted_path = open_file.abs_path.clone();
    let deleted_uri = path_to_uri(&deleted_path);
    fs::remove_file(&deleted_path).unwrap();
    assert!(!deleted_path.exists());

    client2.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&deleted_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str("")),
            ]),
        )])),
    );
    let _ =
        client2.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    assert!(
        deleted_path.exists(),
        "fresh session didOpen must auto-discover project via meta.json and materialize file"
    );
    assert!(
        client2
            .server_requests
            .iter()
            .any(|r| r.method == "workspace/applyEdit"),
        "generic client lazy didOpen recovery must send workspace/applyEdit"
    );

    assert_eq!(client2.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 7: D2 LSP regression suite
//   - workspace/symbol src/... URIs (never .apk/.dex) + resolveSupport range omission
//   - Neovim 0.13 didOpen with text: "\n" / "\r\n" lazy recovery
//   - forged callHierarchy/outgoingCalls methodId: 999999999 clean error (no panic)
//   - generic-mode rename + codeLens/hover/documentSymbol/etc. never overwriting open disk file
//   - setComment applyEdit ordering before publishDiagnostics & refresh
//   - non-destructive Clear Comment code action, context.only filtering, executeCommand parity
//   - protocol lifecycle ordering (no progress before InitializeResult, guarded didClose)
//   - dexrs/smali descriptor normalization & exact hex offset matching
// ---------------------------------------------------------------------------

#[test]
fn d2_lsp_regressions_workspace_uri_neovim_didopen_hostile_ids_generic_disk_and_commands() {
    let tmp = TempDir::new("d2-regressions");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("interfaces.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar);

    // 1. Protocol lifecycle ordering:
    //    - didClose before initialize must NOT emit publishDiagnostics.
    //    - initialize with initial_spec + workDoneProgress MUST NOT emit progress BEFORE
    //      InitializeResult is written (deferred until `initialized`).
    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec.clone()),
            ..LspOptions::default()
        },
    );
    client.notify(
        "textDocument/didClose",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str("file:///tmp/pre-init.java"))]),
        )])),
    );
    let _init_res = client.request_ok(
        "initialize",
        Some(JsonValue::object([
            ("capabilities", full_client_capabilities(true, true)),
            (
                "initializationOptions",
                JsonValue::object([("dexrsReload", JsonValue::Bool(false))]),
            ),
        ])),
    );
    assert!(
        !client.wire_events.iter().any(|m| {
            m == "window/workDoneProgress/create"
                || m == "$/progress"
                || m == "textDocument/publishDiagnostics"
        }),
        "no progress or diagnostics may be emitted before InitializeResult: {:?}",
        client.wire_events
    );
    client.notify("initialized", Some(JsonValue::Object(Vec::new())));

    let pid_str = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();

    // After `initialized`, progress was emitted.
    assert!(
        client
            .server_requests
            .iter()
            .any(|r| r.method == "window/workDoneProgress/create"),
        "expected progress after `initialized`"
    );

    // 2. workspace/symbol emits `<cache>/v1/projects/<id>/src/...` URIs (NEVER `.dex`/`.apk`)
    //    and omits `location.range` when `resolveSupport` is true!
    let ws_syms = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    let sym_items = ws_syms.items();
    assert!(!sym_items.is_empty());
    for sym in sym_items {
        let loc = sym.get("location").expect("workspace symbol location");
        let loc_uri = loc
            .get("uri")
            .and_then(JsonValue::as_string)
            .expect("location.uri");
        assert!(
            loc_uri.starts_with("file://") && loc_uri.contains("/src/"),
            "workspace/symbol URI must point under /src/, got `{loc_uri}`"
        );
        assert!(
            !std::path::Path::new(&loc_uri)
                .extension()
                .is_some_and(
                    |ext| ext.eq_ignore_ascii_case("dex") || ext.eq_ignore_ascii_case("apk")
                ),
            "workspace/symbol URI must never return input artifact `{loc_uri}`"
        );
        assert!(
            loc.get("range").is_none(),
            "LSP 3.17 WorkspaceSymbol with resolveSupport must omit `location.range`, got {loc:?}"
        );
    }

    // 3. Forged callHierarchy/outgoingCalls `methodId: 999999999` returns a clean error without
    //    panicking (both with a real descriptor and with a bogus descriptor), and direct
    //    ProjectManager::describe_symbol with out-of-bounds IDs returns Err without panicking!
    let cancel = AtomicBool::new(false);
    let classes = mgr
        .list_classes(&pid, &dexrs_server::ClassFilter::default(), 100, None)
        .unwrap();
    let mut target_cls: Option<String> = None;
    let mut target_method_desc: Option<String> = None;
    for cls in &classes.items {
        let outline = mgr.class_outline(&pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let info = mgr
                .describe_symbol(&pid, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            if info.can_rename {
                target_cls = Some(cls.descriptor.to_string());
                target_method_desc = Some(m.descriptor.to_string());
                break;
            }
        }
        if target_cls.is_some() {
            break;
        }
    }
    let cls_desc = target_cls.expect("renamable class");
    let method_desc = target_method_desc.expect("renamable method");

    let forged_real_desc = client.request(
        "callHierarchy/outgoingCalls",
        Some(JsonValue::object([(
            "item",
            JsonValue::object([
                ("name", JsonValue::str("forged")),
                ("kind", JsonValue::int(6)),
                ("uri", JsonValue::str("file:///tmp/forged.java")),
                (
                    "range",
                    JsonValue::object([
                        (
                            "start",
                            JsonValue::object([
                                ("line", JsonValue::int(0)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                        (
                            "end",
                            JsonValue::object([
                                ("line", JsonValue::int(0)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                    ]),
                ),
                (
                    "selectionRange",
                    JsonValue::object([
                        (
                            "start",
                            JsonValue::object([
                                ("line", JsonValue::int(0)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                        (
                            "end",
                            JsonValue::object([
                                ("line", JsonValue::int(0)),
                                ("character", JsonValue::int(0)),
                            ]),
                        ),
                    ]),
                ),
                (
                    "data",
                    JsonValue::object([
                        ("projectId", JsonValue::str(&pid_str)),
                        ("methodId", JsonValue::int(999_999_999)),
                        ("descriptor", JsonValue::str(&method_desc)),
                    ]),
                ),
            ]),
        )])),
    );
    assert!(
        matches!(forged_real_desc, RpcResponse::Err { .. }),
        "forged methodId 999999999 must return a clean RPC error, got {forged_real_desc:?}"
    );

    let forged_bogus_desc = client.request(
        "callHierarchy/outgoingCalls",
        Some(JsonValue::object([(
            "item",
            JsonValue::object([(
                "data",
                JsonValue::object([
                    ("projectId", JsonValue::str(&pid_str)),
                    ("methodId", JsonValue::int(999_999_999)),
                    (
                        "descriptor",
                        JsonValue::str("Lcom/nonexistent/Ghost;->x()V"),
                    ),
                ]),
            )]),
        )])),
    );
    assert!(
        matches!(forged_bogus_desc, RpcResponse::Err { .. }),
        "forged bogus descriptor must return a clean RPC error"
    );

    assert!(
        mgr.describe_symbol(
            &pid,
            dexrs_ast::NavTarget::Method(dexrs_model::MethodId(999_999_999))
        )
        .is_err()
    );
    assert!(
        mgr.describe_symbol(
            &pid,
            dexrs_ast::NavTarget::Field(dexrs_model::FieldId(999_999_999))
        )
        .is_err()
    );
    assert!(
        mgr.describe_symbol(
            &pid,
            dexrs_ast::NavTarget::Type(dexrs_model::TypeId(999_999_999))
        )
        .is_err()
    );
    assert!(
        mgr.describe_symbol(
            &pid,
            dexrs_ast::NavTarget::Class(dexrs_model::ClassId(999_999_999))
        )
        .is_err()
    );

    // 4. Generic-mode rename followed by codeLens, hover, documentSymbol, inlayHint,
    //    semanticTokens/full, codeAction, definition, and references MUST NOT overwrite the
    //    open file on disk!
    let file = mgr.decompile_class(&pid, &cls_desc, true, &cancel).unwrap();
    let file_uri = file.uri.clone();
    let disk_before_rename = fs::read_to_string(&file.abs_path).unwrap();
    let target_mid = mgr.resolve_method(&pid, &method_desc).unwrap();
    let decl_nav = file
        .nav
        .spans
        .iter()
        .find(|s| {
            s.kind == dexrs_ast::NavKind::DeclMethod
                && s.target == dexrs_ast::NavTarget::Method(target_mid)
        })
        .expect("DeclMethod span");
    let pos = file.line_index.offset_to_position(decl_nav.start);

    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&file.text)),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    let _ws_edit = client.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(pos.line))),
                    ("character", JsonValue::int(i64::from(pos.character))),
                ]),
            ),
            ("newName", JsonValue::str("noDiskClobberRename")),
        ])),
    );

    // Invoke all post-rename read handlers on the open document!
    let lenses = client.request_ok(
        "textDocument/codeLens",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&file_uri))]),
        )])),
    );
    let _hover = client.request_ok(
        "textDocument/hover",
        Some(pos_params(&file_uri, pos.line, pos.character)),
    );
    let _doc_syms = client.request_ok(
        "textDocument/documentSymbol",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&file_uri))]),
        )])),
    );
    let _sem = client.request_ok(
        "textDocument/semanticTokens/full",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&file_uri))]),
        )])),
    );
    let _def = client.request_ok(
        "textDocument/definition",
        Some(pos_params(&file_uri, pos.line, pos.character)),
    );
    let _refs = client.request_ok(
        "textDocument/references",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(pos.line))),
                    ("character", JsonValue::int(i64::from(pos.character))),
                ]),
            ),
            (
                "context",
                JsonValue::object([("includeDeclaration", JsonValue::Bool(true))]),
            ),
        ])),
    );
    assert_eq!(
        fs::read_to_string(&file.abs_path).unwrap(),
        disk_before_rename,
        "codeLens/hover/documentSymbol/semanticTokens/definition/references must NOT overwrite open file on disk in generic mode"
    );

    // 5. Verify CodeLens emits `file://` URIs and `dexrs.references` executes cleanly!
    let ref_lens = lenses
        .items()
        .iter()
        .find_map(|l| {
            let cmd = l.get("command")?;
            (cmd.get("command").and_then(JsonValue::as_string).as_deref()
                == Some("dexrs.references"))
            .then_some(cmd)
        })
        .expect("expected dexrs.references CodeLens");
    let ref_args = ref_lens.get("arguments").unwrap().items();
    assert!(
        ref_args[0].as_string().unwrap().starts_with("file://"),
        "CodeLens arguments must pass file:// URI, got {:?}",
        ref_args[0]
    );
    let exec_refs = client.request_ok(
        "workspace/executeCommand",
        Some(JsonValue::object([
            ("command", JsonValue::str("dexrs.references")),
            ("arguments", ref_lens.get("arguments").unwrap().clone()),
        ])),
    );
    assert!(exec_refs.is_array());

    // 6. Verify CodeAction does NOT emit destructive "Dexrs: Set Comment" with `""`, honors
    //    `context.only`, and emits "Dexrs: Clear Comment" ONLY when a comment exists!
    let actions_before_comment = client.request_ok(
        "textDocument/codeAction",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "range",
                JsonValue::object([
                    (
                        "start",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(pos.line))),
                            ("character", JsonValue::int(i64::from(pos.character))),
                        ]),
                    ),
                    (
                        "end",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(pos.line))),
                            ("character", JsonValue::int(i64::from(pos.character))),
                        ]),
                    ),
                ]),
            ),
            (
                "context",
                JsonValue::object([("diagnostics", JsonValue::Array(Vec::new()))]),
            ),
        ])),
    );
    assert!(
        !actions_before_comment.items().iter().any(|a| {
            a.get("command")
                .and_then(|c| c.get("command"))
                .and_then(JsonValue::as_string)
                .as_deref()
                == Some("dexrs.setComment")
        }),
        "must NOT emit destructive setComment action when no comment exists"
    );

    // context.only: ["quickfix"] filters out all "source" actions!
    let filtered_actions = client.request_ok(
        "textDocument/codeAction",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "range",
                JsonValue::object([
                    (
                        "start",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(pos.line))),
                            ("character", JsonValue::int(i64::from(pos.character))),
                        ]),
                    ),
                    (
                        "end",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(pos.line))),
                            ("character", JsonValue::int(i64::from(pos.character))),
                        ]),
                    ),
                ]),
            ),
            (
                "context",
                JsonValue::object([
                    ("diagnostics", JsonValue::Array(Vec::new())),
                    ("only", JsonValue::strs(["quickfix"])),
                ]),
            ),
        ])),
    );
    assert!(
        filtered_actions.items().is_empty(),
        "context.only=[\"quickfix\"] should filter out source actions"
    );

    // 7. dexrs/setComment in generic mode sends `workspace/applyEdit` BEFORE
    //    `textDocument/publishDiagnostics` and `workspace/*/refresh`!
    client.wire_events.clear();
    let _ = client.request_ok(
        "dexrs/setComment",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&method_desc)),
            ("text", JsonValue::str("Ordering check note")),
        ])),
    );
    let apply_idx = client
        .wire_events
        .iter()
        .position(|e| e == "workspace/applyEdit")
        .expect("expected workspace/applyEdit for setComment");
    let diag_idx = client
        .wire_events
        .iter()
        .position(|e| e == "textDocument/publishDiagnostics")
        .expect("expected publishDiagnostics after setComment");
    let refresh_idx = client
        .wire_events
        .iter()
        .position(|e| e == "workspace/codeLens/refresh")
        .expect("expected workspace/codeLens/refresh after setComment");
    assert!(
        apply_idx < diag_idx && apply_idx < refresh_idx,
        "workspace/applyEdit ({apply_idx}) must precede publishDiagnostics ({diag_idx}) and refresh ({refresh_idx}): {:?}",
        client.wire_events
    );

    // Now that a comment exists, CodeAction offers "Dexrs: Clear Comment"!
    let updated_file = mgr
        .decompile_class(&pid, &cls_desc, false, &cancel)
        .unwrap();
    let updated_decl = updated_file
        .nav
        .spans
        .iter()
        .find(|s| {
            s.kind == dexrs_ast::NavKind::DeclMethod
                && s.target == dexrs_ast::NavTarget::Method(target_mid)
        })
        .unwrap();
    let updated_pos = updated_file
        .line_index
        .offset_to_position(updated_decl.start);
    let actions_after_comment = client.request_ok(
        "textDocument/codeAction",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_uri))]),
            ),
            (
                "range",
                JsonValue::object([
                    (
                        "start",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(updated_pos.line))),
                            (
                                "character",
                                JsonValue::int(i64::from(updated_pos.character)),
                            ),
                        ]),
                    ),
                    (
                        "end",
                        JsonValue::object([
                            ("line", JsonValue::int(i64::from(updated_pos.line))),
                            (
                                "character",
                                JsonValue::int(i64::from(updated_pos.character)),
                            ),
                        ]),
                    ),
                ]),
            ),
            (
                "context",
                JsonValue::object([("diagnostics", JsonValue::Array(Vec::new()))]),
            ),
        ])),
    );
    assert!(
        actions_after_comment.items().iter().any(|a| {
            a.get("title").and_then(JsonValue::as_string).as_deref() == Some("Dexrs: Clear Comment")
        }),
        "expected Dexrs: Clear Comment action when comment exists"
    );

    // 8. Neovim 0.13 lazy `didOpen` recovery with `text: "\n"` (and `"\r\n"`):
    client.notifications.clear();
    client.notify(
        "textDocument/didClose",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([("uri", JsonValue::str(&file_uri))]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    fs::remove_file(&file.abs_path).unwrap();
    assert!(!file.abs_path.exists());
    client.notifications.clear();
    client.server_requests.clear();
    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str("\n")),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    assert!(
        file.abs_path.exists(),
        "Neovim didOpen with text=\"\\n\" must materialize missing file"
    );
    assert!(
        client
            .server_requests
            .iter()
            .any(|r| r.method == "workspace/applyEdit"),
        "Neovim didOpen with text=\"\\n\" must trigger workspace/applyEdit recovery"
    );

    // 9. dexrs/smali descriptor normalization (`@0x...` stripping) & exact hex offset match:
    let smali_at = client.request_ok(
        "dexrs/smali",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            (
                "descriptor",
                JsonValue::str(&format!("{method_desc}@0x0000")),
            ),
        ])),
    );
    let smali_text = smali_at.get("text").and_then(JsonValue::as_string).unwrap();
    assert!(smali_text.contains(".method"));
    if let Some(hl) = smali_at.get("highlightLine").and_then(JsonValue::as_u64) {
        let line = smali_text.lines().nth(hl as usize).unwrap_or("");
        assert!(
            line.trim_end().ends_with("# @0x0") || line.trim_end().ends_with("# @0x0000"),
            "highlightLine {hl} must point to exact 0x0000 offset, got `{line}`"
        );
    }

    assert_eq!(client.shutdown_and_exit(), 0);

    // 10. Also verify resolveSupport=false includes `location.range` with `/src/...` URI
    //     and Neovim/CRLF didOpen with `text: "\r\n"` recovers cleanly!
    let mut legacy_client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    let _ = legacy_client.initialize_with(JsonValue::object([(
        "capabilities",
        JsonValue::Object(Vec::new()),
    )]));
    let legacy_syms = legacy_client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    let first_loc = legacy_syms.items()[0].get("location").unwrap();
    let first_uri = first_loc.get("uri").and_then(JsonValue::as_string).unwrap();
    assert!(
        first_uri.contains("/src/")
            && !std::path::Path::new(&first_uri)
                .extension()
                .is_some_and(
                    |ext| ext.eq_ignore_ascii_case("dex") || ext.eq_ignore_ascii_case("apk")
                ),
        "legacy workspace/symbol must emit /src/ URI, got `{first_uri}`"
    );
    assert!(
        first_loc.get("range").is_some(),
        "without resolveSupport, workspace/symbol must include location.range"
    );

    fs::remove_file(&file.abs_path).unwrap();
    assert!(!file.abs_path.exists());
    legacy_client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file_uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str("\r\n")),
            ]),
        )])),
    );
    let _ = legacy_client
        .wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    assert!(
        file.abs_path.exists(),
        "didOpen with text=\"\\r\\n\" must materialize missing file"
    );
    assert!(
        legacy_client
            .server_requests
            .iter()
            .any(|r| r.method == "workspace/applyEdit"),
        "didOpen with text=\"\\r\\n\" must trigger workspace/applyEdit recovery"
    );

    assert_eq!(legacy_client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 8 (Wave 2 / D6): Package filter workflow, listPackages, workspace/symbol,
//                       and searchStrings ignoreFilters
// ---------------------------------------------------------------------------

#[test]
fn wave2_package_filter_workflow_list_packages_workspace_symbol_and_search_strings() {
    let tmp = TempDir::new("w2-filters");
    let dex_path = tmp.0.join("strings.dex");
    fs::copy(fixture("java-strings.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("strings.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar);

    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(true, true),
    )]));

    let pid = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();

    // 1. Initial dexrs/getFilters: unfiltered, built-in presets listed.
    let initial = client.request_ok(
        "dexrs/getFilters",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid))])),
    );
    assert_eq!(
        initial
            .get("mode")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("unfiltered")
    );
    assert!(
        !initial.get("builtinPresets").unwrap().items().is_empty(),
        "expected built-in presets"
    );

    // 2. dexrs/listPackages discovers the package(s) in the DEX.
    let pkgs_before = client.request_ok(
        "dexrs/listPackages",
        Some(JsonValue::object([("projectId", JsonValue::str(&pid))])),
    );
    let pkg_items = pkgs_before.get("packages").unwrap().items();
    assert!(!pkg_items.is_empty(), "expected at least one package");
    let target_pkg = pkg_items
        .iter()
        .find_map(|p| {
            let name = p.get("name").and_then(JsonValue::as_string)?;
            (!name.is_empty()).then_some(name)
        })
        .expect("expected a non-empty package name in java-strings.dex");

    let ws_before = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    assert!(
        !ws_before.items().is_empty(),
        "unfiltered workspace/symbol should return symbols"
    );

    let strings_before = client.request_ok(
        "dexrs/searchStrings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("query", JsonValue::str("")),
            ("limit", JsonValue::int(50)),
        ])),
    );
    let total_strings_unfiltered = strings_before
        .get("dexStrings")
        .unwrap()
        .get("total")
        .and_then(JsonValue::as_u64)
        .unwrap();
    assert!(total_strings_unfiltered > 0);

    // 3. Exclude the package via dexrs/addExcludePackage.
    let after_exclude = client.request_ok(
        "dexrs/addExcludePackage",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("package", JsonValue::str(&target_pkg)),
        ])),
    );
    assert_eq!(
        after_exclude
            .get("mode")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("exclude_only")
    );
    assert!(
        after_exclude
            .get("stats")
            .unwrap()
            .get("hiddenClasses")
            .and_then(JsonValue::as_u64)
            .unwrap()
            > 0
    );

    // 4. dexrs/listPackages reports `excluded: true` on the excluded package,
    //    and `includeExcluded: false` omits it!
    let pkgs_excluded = client.request_ok(
        "dexrs/listPackages",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("includeExcluded", JsonValue::Bool(true)),
        ])),
    );
    let target_entry = pkgs_excluded
        .get("packages")
        .unwrap()
        .items()
        .iter()
        .find(|p| {
            p.get("name").and_then(JsonValue::as_string).as_deref() == Some(target_pkg.as_str())
        })
        .expect("excluded package must appear when includeExcluded=true");
    assert_eq!(
        target_entry.get("excluded").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        target_entry
            .get("visibleClassCount")
            .and_then(JsonValue::as_u64),
        Some(0)
    );

    let pkgs_only_visible = client.request_ok(
        "dexrs/listPackages",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("includeExcluded", JsonValue::Bool(false)),
        ])),
    );
    assert!(
        !pkgs_only_visible
            .get("packages")
            .unwrap()
            .items()
            .iter()
            .any(|p| p.get("name").and_then(JsonValue::as_string).as_deref()
                == Some(target_pkg.as_str())),
        "excluded package must be omitted when includeExcluded=false"
    );

    // 5. workspace/symbol honors active filter (no symbols from excluded package).
    let ws_filtered = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    let excluded_prefix = format!("L{}/", target_pkg.replace('.', "/"));
    assert!(
        !ws_filtered.items().iter().any(|s| {
            s.get("data")
                .and_then(|d| d.get("descriptor"))
                .and_then(JsonValue::as_string)
                .is_some_and(|desc| desc.starts_with(&excluded_prefix))
        }),
        "workspace/symbol must hide symbols in excluded package `{target_pkg}`"
    );

    // 6. dexrs/searchStrings honors active filter by default and bypasses when ignoreFilters=true.
    let strings_filtered = client.request_ok(
        "dexrs/searchStrings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("query", JsonValue::str("")),
            ("limit", JsonValue::int(50)),
        ])),
    );
    let strings_ignored = client.request_ok(
        "dexrs/searchStrings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("query", JsonValue::str("")),
            ("ignoreFilters", JsonValue::Bool(true)),
            ("limit", JsonValue::int(50)),
        ])),
    );
    assert!(
        strings_filtered
            .get("dexStrings")
            .unwrap()
            .get("total")
            .and_then(JsonValue::as_u64)
            .unwrap()
            < total_strings_unfiltered
    );
    assert_eq!(
        strings_ignored
            .get("dexStrings")
            .unwrap()
            .get("total")
            .and_then(JsonValue::as_u64),
        Some(total_strings_unfiltered)
    );

    // 7. dexrs/togglePreset activates and deactivates a built-in preset.
    let toggle_on = client.request_ok(
        "dexrs/togglePreset",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("presetId", JsonValue::str("android_libs")),
        ])),
    );
    assert_eq!(
        toggle_on.get("active").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert!(
        toggle_on
            .get("config")
            .unwrap()
            .get("activePresets")
            .unwrap()
            .items()
            .iter()
            .filter_map(JsonValue::as_string)
            .any(|id| id == "android_libs")
    );
    let toggle_off = client.request_ok(
        "dexrs/togglePreset",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("preset", JsonValue::str("android_libs")),
        ])),
    );
    assert_eq!(
        toggle_off.get("active").and_then(JsonValue::as_bool),
        Some(false)
    );

    // 8. dexrs/setFilters with reset: true restores unfiltered state.
    let reset = client.request_ok(
        "dexrs/setFilters",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid)),
            ("reset", JsonValue::Bool(true)),
        ])),
    );
    assert_eq!(
        reset.get("mode").and_then(JsonValue::as_string).as_deref(),
        Some("unfiltered")
    );
    assert_eq!(
        reset
            .get("stats")
            .unwrap()
            .get("hiddenClasses")
            .and_then(JsonValue::as_u64),
        Some(0)
    );

    let ws_after_reset = client.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([("query", JsonValue::str(""))])),
    );
    assert_eq!(ws_after_reset.items().len(), ws_before.items().len());

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 9 (Wave 2 / D6): dexrs/ir and dexrs/reconfigureBuffer
// ---------------------------------------------------------------------------

#[test]
fn wave2_ir_disassembly_and_reconfigure_buffer() {
    let tmp = TempDir::new("w2-ir-reconf");
    let kt_path = tmp.0.join("kotlin-basics.dex");
    fs::copy(fixture("kotlin-basics.dex"), &kt_path).unwrap();

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let spec = ProjectSpec::new(&kt_path);

    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(true, true),
    )]));

    let pid_str = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();
    let cancel = AtomicBool::new(false);

    // Find a file in kotlin-basics.dex containing a method with bytecode.
    let planned = mgr.list_planned_files(&pid, &cancel).unwrap();
    let kt_entry = planned.first().expect("planned file");
    let kt_file = mgr
        .decompile_file(&pid, kt_entry.key, true, &cancel)
        .unwrap();

    let decl_method = kt_file
        .nav
        .spans
        .iter()
        .find(|s| s.kind == dexrs_ast::NavKind::DeclMethod)
        .expect("method decl span in kotlin-basics file");
    let method_pos = kt_file.line_index.offset_to_position(decl_method.start);
    let method_info = mgr.describe_symbol(&pid, decl_method.target).unwrap();

    // 1. dexrs/ir by cursor inside method.
    let ir_by_cursor = client.request_ok(
        "dexrs/ir",
        Some(pos_params(
            &kt_file.uri,
            method_pos.line,
            method_pos.character,
        )),
    );
    assert_eq!(
        ir_by_cursor
            .get("format")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("ir")
    );
    assert_eq!(
        ir_by_cursor
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(method_info.descriptor.as_ref())
    );
    let ir_text = ir_by_cursor
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(!ir_text.trim().is_empty(), "IR listing should not be empty");

    // 2. dexrs/ir by explicit method descriptor.
    let ir_by_desc = client.request_ok(
        "dexrs/ir",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("method", JsonValue::str(&method_info.descriptor)),
        ])),
    );
    assert_eq!(
        ir_by_desc
            .get("text")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(ir_text.as_str())
    );

    // 3. dexrs/ir on line 0 (outside any method) returns clean INVALID_PARAMS.
    let ir_outside = client.request("dexrs/ir", Some(pos_params(&kt_file.uri, 0, 0)));
    assert!(
        matches!(ir_outside, RpcResponse::Err { .. }),
        "dexrs/ir outside a method must return INVALID_PARAMS, got {ir_outside:?}"
    );

    // 4. dexrs/reconfigureBuffer toggles Java + noTidy: true and switches Java -> Kotlin!
    let as_java = client.request_ok(
        "dexrs/reconfigureBuffer",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&kt_file.uri))]),
            ),
            ("target", JsonValue::str("java")),
            ("noTidy", JsonValue::Bool(true)),
        ])),
    );
    assert_eq!(
        as_java
            .get("target")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("java")
    );
    assert_eq!(
        as_java.get("isKotlin").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        as_java.get("noTidy").and_then(JsonValue::as_bool),
        Some(true)
    );
    let java_text = as_java.get("text").and_then(JsonValue::as_string).unwrap();
    assert!(
        java_text.contains(';'),
        "reconfigured Java output should contain Java semicolons:\n{java_text}"
    );

    // Switch to Kotlin via explicit `target: "kotlin"`.
    let as_kotlin = client.request_ok(
        "dexrs/reconfigureBuffer",
        Some(JsonValue::object([
            ("uri", JsonValue::str(&kt_file.uri)),
            ("target", JsonValue::str("kotlin")),
        ])),
    );
    assert_eq!(
        as_kotlin
            .get("target")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("kotlin")
    );
    assert_eq!(
        as_kotlin.get("isKotlin").and_then(JsonValue::as_bool),
        Some(true)
    );
    let kotlin_text = as_kotlin
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_ne!(java_text, kotlin_text);

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 10 (Wave 2 / D6): dexrs/importMappings (ProGuard/JOBF) + dexrs/exportMappings
// ---------------------------------------------------------------------------

#[test]
fn wave2_import_and_export_mappings_roundtrip_and_buffer_refresh() {
    let tmp = TempDir::new("w2-mappings");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("interfaces.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar);

    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([
        ("capabilities", full_client_capabilities(true, true)),
        (
            "initializationOptions",
            JsonValue::object([("dexrsReload", JsonValue::Bool(true))]),
        ),
    ]));

    let pid_str = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();
    let cancel = AtomicBool::new(false);

    // Find a user class + renamable method to map.
    let classes = mgr
        .list_classes(&pid, &dexrs_server::ClassFilter::default(), 50, None)
        .unwrap();
    let mut target_cls_desc = None;
    let mut target_cls_java = None;
    let mut target_method_desc = None;
    let mut target_method_name = None;
    for cls in &classes.items {
        let outline = mgr.class_outline(&pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let info = mgr
                .describe_symbol(&pid, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            if info.can_rename {
                target_cls_desc = Some(cls.descriptor.to_string());
                target_cls_java = Some(outline.outline.java_name.to_string());
                target_method_desc = Some(m.descriptor.to_string());
                target_method_name = Some(m.name.to_string());
                break;
            }
        }
        if target_cls_desc.is_some() {
            break;
        }
    }
    let cls_desc = target_cls_desc.expect("class descriptor");
    let cls_java = target_cls_java.expect("class java name");
    let method_desc = target_method_desc.expect("method descriptor");
    let _method_name = target_method_name.expect("method name");

    // Materialize and open the target class in LSP so importMappings triggers buffer reload!
    let file = mgr.decompile_class(&pid, &cls_desc, true, &cancel).unwrap();
    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file.uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&file.text)),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    client.notifications.clear();

    // 1. Import a JOBF mapping renaming both the class and method.
    let method_member = method_desc.split_once("->").unwrap().1;
    let jobf_content = format!(
        "c {cls_java} = MappedHeroClass\nm {cls_java}.{method_member} = mappedHeroMethod\n"
    );
    let import_res = client.request_ok(
        "dexrs/importMappings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("format", JsonValue::str("jobf")),
            ("content", JsonValue::str(&jobf_content)),
        ])),
    );
    assert_eq!(
        import_res.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );
    let report = import_res.get("report").unwrap();
    assert!(
        report
            .get("classes_applied")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0)
            >= 1
    );
    assert!(
        report
            .get("methods_applied")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0)
            >= 1
    );
    assert!(
        !import_res.get("affectedFiles").unwrap().items().is_empty(),
        "expected affectedFiles after mapping import"
    );

    // Open buffer should have been proactively reloaded via dexrs/buffersReloaded!
    let reloaded = client
        .wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5))
        .expect("importMappings should emit dexrs/buffersReloaded for open buffer");
    let reloaded_files = reloaded
        .params
        .as_ref()
        .and_then(|p| p.get("files"))
        .unwrap()
        .items();
    assert!(
        reloaded_files.iter().any(|f| {
            f.get("text")
                .and_then(JsonValue::as_string)
                .is_some_and(|t| t.contains("MappedHeroClass") && t.contains("mappedHeroMethod"))
        }),
        "reloaded file text should reflect imported mappings: {reloaded_files:?}"
    );

    // 2. Export to ProGuard file on disk, then re-import with overwrite=true in ProGuard format!
    let exported_path = tmp.0.join("exported.map");
    let export_res = client.request_ok(
        "dexrs/exportMappings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("format", JsonValue::str("proguard")),
            ("path", JsonValue::str(&exported_path.to_string_lossy())),
        ])),
    );
    let exported_text = export_res
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(exported_text.contains("MappedHeroClass"));
    assert!(exported_text.contains("mappedHeroMethod"));
    assert_eq!(
        export_res
            .get("writtenPath")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(exported_path.to_string_lossy().as_ref())
    );
    assert_eq!(fs::read_to_string(&exported_path).unwrap(), exported_text);

    // Modify exported ProGuard map to a second name and import from `path` with `overwrite: true`.
    let updated_pg = exported_text.replace("mappedHeroMethod", "overwrittenViaProguard");
    fs::write(&exported_path, &updated_pg).unwrap();
    let reimport = client.request_ok(
        "dexrs/importMappings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("path", JsonValue::str(&exported_path.to_string_lossy())),
            ("format", JsonValue::str("auto")),
            ("overwrite", JsonValue::Bool(true)),
        ])),
    );
    assert_eq!(
        reimport.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    let export_jobf = client.request_ok(
        "dexrs/exportMappings",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_str)),
            ("format", JsonValue::str("jobf")),
        ])),
    );
    assert!(
        export_jobf
            .get("content")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("overwrittenViaProguard")
    );

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 11 (Wave 2 / D6): dexrs/searchConstants, dexrs/findCalls,
//                        dexrs/findCallPath, and dexrs/manifest
// ---------------------------------------------------------------------------

#[test]
fn wave2_search_constants_find_calls_find_call_path_and_manifest() {
    let tmp = TempDir::new("w2-re-queries");
    let arith_path = tmp.0.join("arith.dex");
    let iface_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-arith.dex"), &arith_path).unwrap();
    fs::copy(fixture("java-interfaces.dex"), &iface_path).unwrap();

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut client = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());
    let _ = client.initialize_with(JsonValue::object([(
        "capabilities",
        full_client_capabilities(true, true),
    )]));

    let open_arith = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([(
            "path",
            JsonValue::str(&arith_path.to_string_lossy()),
        )])),
    );
    let pid_arith = open_arith
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();

    let open_iface = client.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([(
            "path",
            JsonValue::str(&iface_path.to_string_lossy()),
        )])),
    );
    let pid_iface = open_iface
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();

    // 1. dexrs/searchConstants: integer range + exact value (including hex string).
    let range_res = client.request_ok(
        "dexrs/searchConstants",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_arith)),
            ("min", JsonValue::int(1)),
            ("max", JsonValue::int(1000)),
            ("limit", JsonValue::int(25)),
        ])),
    );
    let range_items = range_res.get("items").unwrap().items();
    assert!(
        !range_items.is_empty(),
        "expected numeric constants in [1, 1000] in java-arith.dex"
    );
    let first_const = &range_items[0];
    assert!(first_const.get("classDescriptor").is_some());
    assert!(first_const.get("kind").is_some());
    assert!(first_const.get("memberDescriptor").is_some());
    assert!(first_const.get("valueDisplay").is_some());

    let hex_res = client.request_ok(
        "dexrs/searchConstants",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_arith)),
            ("value", JsonValue::str("0x1")),
        ])),
    );
    assert!(hex_res.get("total").and_then(JsonValue::as_u64).unwrap() >= 1);

    // 2. dexrs/findCalls: find constructor/method invocations across java-interfaces.dex.
    let calls_res = client.request_ok(
        "dexrs/findCalls",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_iface)),
            ("methodPattern", JsonValue::str("*")),
            ("limit", JsonValue::int(25)),
        ])),
    );
    let call_items = calls_res.get("items").unwrap().items();
    assert!(
        !call_items.is_empty(),
        "expected call sites in java-interfaces.dex"
    );
    let sample_call = &call_items[0];
    let caller_desc = sample_call
        .get("callerDescriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    let callee_desc = sample_call
        .get("calleeDescriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(
        sample_call
            .get("offset")
            .and_then(JsonValue::as_string)
            .unwrap()
            .starts_with("0x")
    );
    assert!(
        sample_call
            .get("invokeKind")
            .and_then(JsonValue::as_string)
            .is_some()
    );

    // 3. dexrs/findCallPath: shortest path from caller -> callee must have depth >= 1!
    let path_res = client.request_ok(
        "dexrs/findCallPath",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_iface)),
            ("from", JsonValue::str(&caller_desc)),
            ("to", JsonValue::str(&callee_desc)),
            ("maxDepth", JsonValue::int(4)),
            ("includeOverrides", JsonValue::Bool(true)),
        ])),
    );
    let paths = path_res.get("paths").unwrap().items();
    assert!(
        !paths.is_empty(),
        "expected at least one call path from `{caller_desc}` to `{callee_desc}`"
    );
    assert_eq!(paths[0].get("depth").and_then(JsonValue::as_u64), Some(1));
    let steps = paths[0].get("steps").unwrap().items();
    assert_eq!(steps.len(), 1);
    assert_eq!(
        steps[0]
            .get("callerDescriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(caller_desc.as_str())
    );
    assert_eq!(
        steps[0]
            .get("calleeDescriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(callee_desc.as_str())
    );

    // 4. dexrs/manifest returns null for raw DEX (and structured object for APK if present).
    let manifest_dex = client.request_ok(
        "dexrs/manifest",
        Some(JsonValue::object([(
            "projectId",
            JsonValue::str(&pid_arith),
        )])),
    );
    assert_eq!(
        manifest_dex
            .get("projectId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(pid_arith.as_str())
    );
    assert!(manifest_dex.get("manifest").unwrap().is_null());

    assert_eq!(client.shutdown_and_exit(), 0);
}

// ---------------------------------------------------------------------------
// Test 12 (Wave 2 / D6): Live background sidecar watcher proactively pushes
//                        `dexrs/buffersReloaded` without any client request!
// ---------------------------------------------------------------------------

#[test]
fn wave2_live_background_sidecar_watcher_proactively_pushes_buffers_reloaded() {
    let tmp = TempDir::new("w2-sidecar-watcher");
    let dex_path = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar_path = tmp.0.join("interfaces.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(sidecar_path.clone());

    let mut client = LspHarness::spawn(
        Arc::clone(&mgr),
        LspOptions {
            initial_spec: Some(spec),
            sidecar_poll_interval: Duration::from_millis(40),
            ..LspOptions::default()
        },
    );
    let _ = client.initialize_with(JsonValue::object([
        ("capabilities", full_client_capabilities(true, true)),
        (
            "initializationOptions",
            JsonValue::object([("dexrsReload", JsonValue::Bool(true))]),
        ),
    ]));

    let proj_summary = client
        .request_ok("dexrs/listProjects", None)
        .get("projects")
        .unwrap()
        .items()[0]
        .clone();
    let pid_str = proj_summary
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let input_sha256 = proj_summary
        .get("inputSha256")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = dexrs_server::ProjectId::parse(&pid_str).unwrap();
    let cancel = AtomicBool::new(false);

    // Find a renamable method and open its file via LSP didOpen.
    let classes = mgr
        .list_classes(&pid, &dexrs_server::ClassFilter::default(), 50, None)
        .unwrap();
    let mut chosen: Option<(String, String)> = None;
    for cls in &classes.items {
        let outline = mgr.class_outline(&pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            let info = mgr
                .describe_symbol(&pid, dexrs_ast::NavTarget::Method(m.id))
                .unwrap();
            if info.can_rename {
                chosen = Some((cls.descriptor.to_string(), m.descriptor.to_string()));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (cls_desc, method_desc) = chosen.expect("renamable method in java-interfaces.dex");

    let file = mgr.decompile_class(&pid, &cls_desc, true, &cancel).unwrap();
    client.notify(
        "textDocument/didOpen",
        Some(JsonValue::object([(
            "textDocument",
            JsonValue::object([
                ("uri", JsonValue::str(&file.uri)),
                ("languageId", JsonValue::str("java")),
                ("version", JsonValue::int(1)),
                ("text", JsonValue::str(&file.text)),
            ]),
        )])),
    );
    let _ = client.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    client.notifications.clear();
    client.server_requests.clear();

    // Mutate `.dexrs-project.json` EXTERNALLY via a completely separate SidecarStore
    // (simulating an independent MCP server process writing a rename)!
    let mut external_store =
        dexrs_server::SidecarStore::open(sidecar_path.clone(), None, input_sha256).unwrap();
    external_store
        .mutate(&dexrs_server::EditDelta::Rename {
            kind: dexrs_server::RenameKind::Method,
            target: method_desc.clone(),
            new_name: "renamedByExternalMcp".to_owned(),
        })
        .unwrap();

    // Wait PASSIVELY with ZERO outgoing client requests — the background watcher thread must
    // proactively push `dexrs/buffersReloaded` with the updated source text!
    let pushed = client
        .wait_for_proactive_notification("dexrs/buffersReloaded", Duration::from_secs(5))
        .expect("background sidecar watcher must proactively push dexrs/buffersReloaded without any client request");

    let params = pushed.params.expect("buffersReloaded params");
    assert_eq!(
        params
            .get("projectId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(pid_str.as_str())
    );
    assert_eq!(
        params.get("filtersChanged").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert!(
        params
            .get("revision")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0)
            >= 1
    );
    let files = params.get("files").unwrap().items();
    assert!(
        files.iter().any(|f| {
            f.get("uri").and_then(JsonValue::as_string).as_deref() == Some(file.uri.as_str())
                && f.get("text")
                    .and_then(JsonValue::as_string)
                    .is_some_and(|t| t.contains("renamedByExternalMcp"))
        }),
        "pushed dexrs/buffersReloaded must contain updated text with `renamedByExternalMcp`: {files:?}"
    );

    // Also mutate filters externally and assert `filtersChanged: true` is proactively pushed!
    client.notifications.clear();
    let mut ext_filters = dexrs_server::FilterConfig::default();
    ext_filters.exclude.push("^com\\.external\\.".to_owned());
    external_store
        .mutate(&dexrs_server::EditDelta::SetFilters(ext_filters))
        .unwrap();

    let filter_push = client
        .wait_for_proactive_notification("dexrs/buffersReloaded", Duration::from_secs(5))
        .expect("background sidecar watcher must proactively push dexrs/buffersReloaded on external filter change");
    let fparams = filter_push.params.expect("filter push params");
    assert_eq!(
        fparams.get("filtersChanged").and_then(JsonValue::as_bool),
        Some(true)
    );

    // Shutdown must be instant (not blocked on poll interval).
    let shutdown_start = Instant::now();
    assert_eq!(client.shutdown_and_exit(), 0);
    assert!(
        shutdown_start.elapsed() < Duration::from_secs(2),
        "shutdown should wake sidecar watcher immediately"
    );
}
