//! Cross-transport integration tests verifying interoperability and isolation between
//! LSP 3.17 (`dexrs_server::lsp::serve_stream`) and MCP `2025-03-26`
//! (`dexrs_server::mcp::serve_stream`) over shared and independent `ProjectManager`
//! instances (`docs/DAEMON.md` §3.6, §4, §5, §6).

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

use dexrs_ast::{NavKind, NavTarget};
use dexrs_json::JsonValue;
use dexrs_server::lsp::{LspError, LspOptions, serve_stream as serve_lsp_stream};
use dexrs_server::mcp::{McpError, McpOptions, serve_stream as serve_mcp_stream};
use dexrs_server::{
    ClassFilter, LineIndex, MAX_FRAME_BYTES, ProjectId, ProjectManager, RequestId, RpcMessage,
    RpcNotification, RpcRequest, RpcResponse, read_content_length_message, read_ndjson_message,
    uri_to_path, write_content_length_message, write_ndjson_message,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-cross-it-{}-{tag}-{seq}", std::process::id()));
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
            },
            PipeWriter { state: shared },
        )
    }
}

struct PipeReader {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
}

struct PipeWriter {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        while guard.buf.is_empty() && !guard.closed {
            guard = cv.wait(guard).unwrap();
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
// Interactive LSP 3.17 test client harness
// ---------------------------------------------------------------------------

struct LspHarness {
    writer: Option<PipeWriter>,
    reader: BufReader<PipeReader>,
    server_thread: Option<JoinHandle<Result<i32, LspError>>>,
    next_id: i64,
    notifications: Vec<RpcNotification>,
    server_requests: Vec<RpcRequest>,
}

impl LspHarness {
    fn spawn(manager: Arc<ProjectManager>, opts: LspOptions) -> Self {
        let (c2s_r, c2s_w) = MemPipe::pair();
        let (s2c_r, s2c_w) = MemPipe::pair();
        let handle = thread::spawn(move || serve_lsp_stream(manager, opts, c2s_r, s2c_w));
        Self {
            writer: Some(c2s_w),
            reader: BufReader::new(s2c_r),
            server_thread: Some(handle),
            next_id: 1,
            notifications: Vec::new(),
            server_requests: Vec::new(),
        }
    }

    fn send(&mut self, msg: &RpcMessage) {
        let w = self.writer.as_mut().expect("LSP writer still open");
        write_content_length_message(w, msg).unwrap();
    }

    fn notify(&mut self, method: &str, params: Option<JsonValue>) {
        self.send(&RpcMessage::Notification(RpcNotification {
            method: method.to_owned(),
            params,
        }));
    }

    fn request(&mut self, method: &str, params: Option<JsonValue>) -> RpcResponse {
        let id = RequestId::Int(self.next_id);
        self.next_id += 1;
        self.send(&RpcMessage::Request(RpcRequest {
            id: id.clone(),
            method: method.to_owned(),
            params,
        }));
        self.wait_for_response(&id)
    }

    fn request_ok(&mut self, method: &str, params: Option<JsonValue>) -> JsonValue {
        match self.request(method, params) {
            RpcResponse::Ok { result, .. } => result,
            RpcResponse::Err { error, .. } => {
                panic!("LSP request `{method}` failed unexpectedly: {error:?}")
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
                    self.notifications.push(n);
                }
                RpcMessage::Request(srv_req) => {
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
            let _ = self.request("dexrs/listProjects", None);
            if let Some(pos) = self.notifications.iter().position(|n| n.method == method) {
                return Some(self.notifications.remove(pos));
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    fn initialize(&mut self, dexrs_reload: bool) -> JsonValue {
        let params = JsonValue::object([
            ("capabilities", full_client_capabilities()),
            (
                "initializationOptions",
                JsonValue::object([("dexrsReload", JsonValue::Bool(dexrs_reload))]),
            ),
        ]);
        let res = self.request_ok("initialize", Some(params));
        self.notify("initialized", Some(JsonValue::Object(Vec::new())));
        res
    }

    fn did_open(&mut self, uri: &str, text: &str, version: i64) {
        self.notify(
            "textDocument/didOpen",
            Some(JsonValue::object([(
                "textDocument",
                JsonValue::object([
                    ("uri", JsonValue::str(uri)),
                    ("languageId", JsonValue::str("java")),
                    ("version", JsonValue::int(version)),
                    ("text", JsonValue::str(text)),
                ]),
            )])),
        );
    }

    fn shutdown_and_exit(mut self) -> i32 {
        let resp = self.request_ok("shutdown", None);
        assert!(resp.is_null(), "LSP shutdown must return null");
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

// ---------------------------------------------------------------------------
// Interactive streaming MCP 2025-03-26 test client harness
// ---------------------------------------------------------------------------

struct McpHarness {
    writer: Option<PipeWriter>,
    reader: BufReader<PipeReader>,
    server_thread: Option<JoinHandle<Result<(), McpError>>>,
    next_id: i64,
}

impl McpHarness {
    fn spawn(manager: Arc<ProjectManager>, opts: McpOptions) -> Self {
        let (c2s_r, c2s_w) = MemPipe::pair();
        let (s2c_r, s2c_w) = MemPipe::pair();
        let handle = thread::spawn(move || serve_mcp_stream(manager, opts, c2s_r, s2c_w));
        Self {
            writer: Some(c2s_w),
            reader: BufReader::new(s2c_r),
            server_thread: Some(handle),
            next_id: 1,
        }
    }

    fn send(&mut self, msg: &RpcMessage) {
        let w = self.writer.as_mut().expect("MCP writer still open");
        write_ndjson_message(w, msg).unwrap();
    }

    fn notify(&mut self, method: &str, params: Option<JsonValue>) {
        self.send(&RpcMessage::Notification(RpcNotification {
            method: method.to_owned(),
            params,
        }));
    }

    fn request_ok(&mut self, method: &str, params: Option<JsonValue>) -> JsonValue {
        let id = RequestId::Int(self.next_id);
        self.next_id += 1;
        self.send(&RpcMessage::Request(RpcRequest {
            id: id.clone(),
            method: method.to_owned(),
            params,
        }));
        let msg = read_ndjson_message(&mut self.reader, MAX_FRAME_BYTES)
            .unwrap()
            .expect("unexpected EOF waiting for MCP response");
        match msg {
            RpcMessage::Response(RpcResponse::Ok { id: got_id, result }) => {
                assert_eq!(got_id, id);
                result
            }
            RpcMessage::Response(RpcResponse::Err { error, .. }) => {
                panic!("MCP request `{method}` failed unexpectedly: {error:?}")
            }
            other => panic!("unexpected MCP message: {other:?}"),
        }
    }

    fn initialize(&mut self) -> JsonValue {
        let res = self.request_ok(
            "initialize",
            Some(JsonValue::object([
                ("protocolVersion", JsonValue::str("2025-03-26")),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::str("cross-transport-test")),
                        ("version", JsonValue::str("1.0")),
                    ]),
                ),
                (
                    "capabilities",
                    JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
                ),
            ])),
        );
        self.notify("notifications/initialized", None);
        res
    }

    fn call_tool(&mut self, name: &str, arguments: JsonValue) -> (bool, JsonValue) {
        let result = self.request_ok(
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str(name)),
                ("arguments", arguments),
            ])),
        );
        let is_error = result
            .get("isError")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let text = result.get("content").unwrap().items()[0]
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap();
        let parsed = JsonValue::parse(&text).unwrap_or_else(|_| JsonValue::str(&text));
        (is_error, parsed)
    }

    fn call_tool_ok(&mut self, name: &str, arguments: JsonValue) -> JsonValue {
        let (is_err, payload) = self.call_tool(name, arguments);
        assert!(
            !is_err,
            "MCP tool `{name}` returned isError=true: {payload:?}"
        );
        payload
    }

    fn read_resource_text(&mut self, uri: &str) -> String {
        let result = self.request_ok(
            "resources/read",
            Some(JsonValue::object([("uri", JsonValue::str(uri))])),
        );
        let contents = result.get("contents").unwrap().items();
        assert_eq!(contents.len(), 1, "expected 1 resource entry for {uri}");
        contents[0]
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
    }

    fn close(mut self) {
        drop(self.writer.take());
        self.server_thread.take().unwrap().join().unwrap().unwrap();
    }
}

impl Drop for McpHarness {
    fn drop(&mut self) {
        drop(self.writer.take());
        if let Some(h) = self.server_thread.take() {
            let _ = h.join();
        }
    }
}

// ---------------------------------------------------------------------------
// Shared JSON-RPC / symbol helpers
// ---------------------------------------------------------------------------

fn full_client_capabilities() -> JsonValue {
    JsonValue::object([
        (
            "textDocument",
            JsonValue::object([
                (
                    "definition",
                    JsonValue::object([("linkSupport", JsonValue::Bool(true))]),
                ),
                (
                    "declaration",
                    JsonValue::object([("linkSupport", JsonValue::Bool(true))]),
                ),
                (
                    "typeDefinition",
                    JsonValue::object([("linkSupport", JsonValue::Bool(true))]),
                ),
                (
                    "implementation",
                    JsonValue::object([("linkSupport", JsonValue::Bool(true))]),
                ),
            ]),
        ),
        (
            "workspace",
            JsonValue::object([
                (
                    "workspaceEdit",
                    JsonValue::object([
                        ("documentChanges", JsonValue::Bool(true)),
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
    ])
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

/// Discovers a top-level renamable class along with at least two renamable non-constructor
/// methods (or one method + one field) in the given project.
struct DiscoveredTargets {
    class_desc: String,
    primary_method_desc: String,
    secondary_kind: &'static str,
    secondary_desc: String,
    secondary_name: String,
}

fn discover_targets(mgr: &ProjectManager, pid: &ProjectId) -> DiscoveredTargets {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .unwrap();

    // First collect all top-level renamable classes and their renamable members.
    let mut best_class: Option<String> = None;
    let mut best_primary_method: Option<String> = None;
    let mut best_secondary: Option<(&'static str, String, String)> = None;

    for cls in &classes.items {
        if cls.descriptor.contains('$') {
            continue;
        }
        let Ok(cid) = mgr.resolve_class(pid, &cls.descriptor) else {
            continue;
        };
        let Ok(cls_info) = mgr.describe_symbol(pid, NavTarget::Class(cid)) else {
            continue;
        };
        if !cls_info.can_rename {
            continue;
        }
        let Ok(outline) = mgr.class_outline(pid, &cls.descriptor) else {
            continue;
        };
        let mut renamable_methods: Vec<(String, String)> = Vec::new();
        for m in &outline.outline.methods {
            if m.name.as_ref() == "<init>" || m.name.as_ref() == "<clinit>" {
                continue;
            }
            if let Ok(minfo) = mgr.describe_symbol(pid, NavTarget::Method(m.id)) {
                if minfo.can_rename {
                    renamable_methods.push((m.descriptor.to_string(), m.name.to_string()));
                }
            }
        }
        let mut renamable_fields: Vec<(String, String)> = Vec::new();
        for f in &outline.outline.fields {
            if let Ok(finfo) = mgr.describe_symbol(pid, NavTarget::Field(f.id)) {
                if finfo.can_rename {
                    renamable_fields.push((f.descriptor.to_string(), f.name.to_string()));
                }
            }
        }
        if renamable_methods.len() >= 2 {
            return DiscoveredTargets {
                class_desc: cls.descriptor.to_string(),
                primary_method_desc: renamable_methods[0].0.clone(),
                secondary_kind: "method",
                secondary_desc: renamable_methods[1].0.clone(),
                secondary_name: renamable_methods[1].1.clone(),
            };
        }
        if !renamable_methods.is_empty() && !renamable_fields.is_empty() {
            return DiscoveredTargets {
                class_desc: cls.descriptor.to_string(),
                primary_method_desc: renamable_methods[0].0.clone(),
                secondary_kind: "field",
                secondary_desc: renamable_fields[0].0.clone(),
                secondary_name: renamable_fields[0].1.clone(),
            };
        }
        if best_class.is_none() && !renamable_methods.is_empty() {
            best_class = Some(cls.descriptor.to_string());
            best_primary_method = Some(renamable_methods[0].0.clone());
        } else if best_class.is_some() && best_secondary.is_none() && !renamable_methods.is_empty()
        {
            best_secondary = Some((
                "method",
                renamable_methods[0].0.clone(),
                renamable_methods[0].1.clone(),
            ));
        }
    }

    let (sec_kind, sec_desc, sec_name) =
        best_secondary.expect("expected a second renamable method/field across fixture");
    DiscoveredTargets {
        class_desc: best_class.expect("expected a renamable top-level class"),
        primary_method_desc: best_primary_method.expect("expected a renamable method"),
        secondary_kind: sec_kind,
        secondary_desc: sec_desc,
        secondary_name: sec_name,
    }
}

// ---------------------------------------------------------------------------
// Test 1: Shared ProjectManager — MCP rename/comment visible in LSP & vice versa
// ---------------------------------------------------------------------------

#[test]
fn shared_manager_mcp_rename_and_comment_visible_in_lsp_and_vice_versa() {
    let tmp = TempDir::new("shared-mgr");
    let dex_path = tmp.0.join("java-interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let sidecar = tmp.0.join("java-interfaces.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut mcp = McpHarness::spawn(Arc::clone(&mgr), McpOptions::default());
    let mut lsp = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());

    let _ = mcp.initialize();
    let _ = lsp.initialize(true);

    // 1. MCP opens the project.
    let opened = mcp.call_tool_ok(
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&dex_path.to_string_lossy())),
            ("project_file", JsonValue::str(&sidecar.to_string_lossy())),
        ]),
    );
    let pid_str = opened
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid = ProjectId::parse(&pid_str).unwrap();

    let targets = discover_targets(&mgr, &pid);
    let cancel = AtomicBool::new(false);

    // Inspect/decompile the class in MCP first (bringing Level 2 ready and warming the cache
    // so the subsequent renames also verify live `replan_aliases` + cache invalidation).
    let before_dec = mcp.call_tool_ok(
        "decompile_class",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_str)),
            ("class", JsonValue::str(&targets.class_desc)),
        ]),
    );
    assert!(
        !before_dec
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("McpRenamedInterfaceHost")
    );

    // 2. MCP renames class + method AND sets a method comment.
    let ren_cls = mcp.call_tool_ok(
        "rename_symbol",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_str)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&targets.class_desc)),
            ("new_name", JsonValue::str("McpRenamedInterfaceHost")),
        ]),
    );
    assert_eq!(
        ren_cls.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    let ren_m = mcp.call_tool_ok(
        "rename_symbol",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_str)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&targets.primary_method_desc)),
            ("new_name", JsonValue::str("mcpRenamedOperation")),
        ]),
    );
    assert_eq!(
        ren_m.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    let set_com = mcp.call_tool_ok(
        "set_comment",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_str)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&targets.primary_method_desc)),
            (
                "text",
                JsonValue::str("MCP analyst note: cross-transport verified"),
            ),
        ]),
    );
    assert_eq!(
        set_com.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    // 3. LSP queries workspace/symbol -> sees BOTH renamed class & renamed method immediately!
    let ws_cls = lsp.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([(
            "query",
            JsonValue::str("McpRenamedInterfaceHost"),
        )])),
    );
    let ws_cls_item = ws_cls
        .items()
        .iter()
        .find(|s| {
            s.get("name").and_then(JsonValue::as_string).as_deref()
                == Some("McpRenamedInterfaceHost")
        })
        .cloned()
        .expect("LSP workspace/symbol should immediately reflect MCP class rename");

    let ws_method = lsp.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([(
            "query",
            JsonValue::str("mcpRenamedOperation"),
        )])),
    );
    assert!(
        ws_method.items().iter().any(|s| {
            s.get("name").and_then(JsonValue::as_string).as_deref() == Some("mcpRenamedOperation")
        }),
        "LSP workspace/symbol should immediately reflect MCP method rename: {ws_method:?}"
    );

    // Resolve class symbol -> materialize and open in LSP.
    let resolved_cls = lsp.request_ok("workspaceSymbol/resolve", Some(ws_cls_item));
    let cls_uri = resolved_cls
        .get("location")
        .unwrap()
        .get("uri")
        .and_then(JsonValue::as_string)
        .unwrap();
    let cls_path = uri_to_path(&cls_uri).unwrap();
    assert!(cls_path.exists());
    let cls_text = fs::read_to_string(&cls_path).unwrap();
    assert!(
        cls_text.contains("McpRenamedInterfaceHost"),
        "materialized file missing renamed class:\n{cls_text}"
    );
    assert!(
        cls_text.contains("mcpRenamedOperation"),
        "materialized file missing renamed method:\n{cls_text}"
    );
    assert!(
        cls_text.contains("// MCP analyst note: cross-transport verified"),
        "materialized file missing MCP method comment:\n{cls_text}"
    );

    lsp.did_open(&cls_uri, &cls_text, 1);
    let _ = lsp.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    // 4. LSP hover on the renamed method -> shows new name, original name, AND MCP's comment!
    let (m_line, m_char) = find_substring_position(&cls_text, "mcpRenamedOperation");
    let hover = lsp.request_ok(
        "textDocument/hover",
        Some(pos_params(&cls_uri, m_line, m_char)),
    );
    let hover_md = hover
        .get("contents")
        .unwrap()
        .get("value")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(
        hover_md.contains("mcpRenamedOperation"),
        "LSP hover missing renamed method: {hover_md}"
    );
    assert!(
        hover_md.contains("**Renamed from:**"),
        "LSP hover should note original name: {hover_md}"
    );
    assert!(
        hover_md.contains("MCP analyst note: cross-transport verified"),
        "LSP hover missing MCP method comment: {hover_md}"
    );

    // 5. LSP definition on a reference/declaration of the renamed class or method!
    let (c_line, c_char) = find_substring_position(&cls_text, "McpRenamedInterfaceHost");
    let def = lsp.request_ok(
        "textDocument/definition",
        Some(pos_params(&cls_uri, c_line, c_char)),
    );
    let def_first = def
        .items()
        .first()
        .expect("LSP definition should resolve renamed symbol");
    let def_target_uri = def_first
        .get("targetUri")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(def_target_uri, cls_uri);

    // Also test definition from a call/type reference span if present in the unit.
    let mat_file = mgr
        .decompile_class(&pid, &targets.class_desc, true, &cancel)
        .unwrap();
    if let Some(ref_span) = mat_file
        .nav
        .spans
        .iter()
        .find(|s| matches!(s.kind, NavKind::Call | NavKind::Type))
    {
        let rpos = mat_file.line_index.offset_to_position(ref_span.start);
        let ref_def = lsp.request_ok(
            "textDocument/definition",
            Some(pos_params(&cls_uri, rpos.line, rpos.character)),
        );
        if let Some(link) = ref_def.items().first() {
            let link_uri = link
                .get("targetUri")
                .and_then(JsonValue::as_string)
                .unwrap();
            assert!(uri_to_path(&link_uri).unwrap().exists());
        }
    }

    // 6. Reverse direction: LSP renames a method/field via `textDocument/rename` ->
    //    MCP immediately sees the rename in `decompile_method` AND `resources/read` (`edits`)!
    let sec_cls_desc = targets
        .secondary_desc
        .split("->")
        .next()
        .unwrap()
        .to_owned();
    let sec_file = mgr
        .decompile_class(&pid, &sec_cls_desc, true, &cancel)
        .unwrap();
    let sec_uri = sec_file.uri.clone();
    if sec_uri != cls_uri {
        lsp.did_open(&sec_uri, &sec_file.text, 1);
        let _ =
            lsp.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    }

    // Locate the declaration span for the secondary target (method or field).
    let sec_target = if targets.secondary_kind == "field" {
        NavTarget::Field(mgr.resolve_field(&pid, &targets.secondary_desc).unwrap())
    } else {
        NavTarget::Method(mgr.resolve_method(&pid, &targets.secondary_desc).unwrap())
    };
    let sec_pos = sec_file
        .nav
        .spans
        .iter()
        .find(|s| {
            matches!(s.kind, NavKind::DeclMethod | NavKind::DeclField) && s.target == sec_target
        })
        .map_or_else(
            || find_substring_position(&sec_file.text, &targets.secondary_name),
            |s| {
                let p = sec_file.line_index.offset_to_position(s.start);
                (p.line, p.character)
            },
        );

    let lsp_rename_res = lsp.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&sec_uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(sec_pos.0))),
                    ("character", JsonValue::int(i64::from(sec_pos.1))),
                ]),
            ),
            ("newName", JsonValue::str("lspRenamedMember")),
        ])),
    );
    assert!(
        lsp_rename_res.members().is_empty(),
        "dexrsReload: true should return empty WorkspaceEdit"
    );
    let _ = lsp.wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5));

    // Verify in MCP `resources/read` (`dexrs://<pid>/edits`)!
    let edits_raw = mcp.read_resource_text(&format!("dexrs://{pid_str}/edits"));
    let edits_json = JsonValue::parse(&edits_raw).unwrap();
    let renames_obj = edits_json.get("renames").unwrap();
    let bucket = if targets.secondary_kind == "field" {
        renames_obj.get("fields").unwrap()
    } else {
        renames_obj.get("methods").unwrap()
    };
    assert_eq!(
        bucket
            .get(&targets.secondary_desc)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("lspRenamedMember"),
        "MCP edits resource missing LSP rename: {edits_raw}"
    );

    // Verify in MCP `decompile_method` (or `decompile_class` if field)!
    if targets.secondary_kind == "method" {
        let dec_m = mcp.call_tool_ok(
            "decompile_method",
            JsonValue::object([
                ("project_id", JsonValue::str(&pid_str)),
                ("method", JsonValue::str(&targets.secondary_desc)),
            ]),
        );
        let code = dec_m.get("code").and_then(JsonValue::as_string).unwrap();
        assert!(
            code.contains("lspRenamedMember"),
            "MCP decompile_method missing LSP rename:\n{code}"
        );
    } else {
        let dec_c = mcp.call_tool_ok(
            "decompile_class",
            JsonValue::object([
                ("project_id", JsonValue::str(&pid_str)),
                ("class", JsonValue::str(&sec_cls_desc)),
            ]),
        );
        let code = dec_c.get("code").and_then(JsonValue::as_string).unwrap();
        assert!(
            code.contains("lspRenamedMember"),
            "MCP decompile_class missing LSP field rename:\n{code}"
        );
    }
    // Also verify `decompile_method` on the primary method still shows MCP's rename + comment!
    let dec_primary = mcp.call_tool_ok(
        "decompile_method",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_str)),
            ("method", JsonValue::str(&targets.primary_method_desc)),
        ]),
    );
    let primary_code = dec_primary
        .get("code")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(primary_code.contains("mcpRenamedOperation"));
    assert!(primary_code.contains("MCP analyst note: cross-transport verified"));

    assert_eq!(lsp.shutdown_and_exit(), 0);
    mcp.close();
}

// ---------------------------------------------------------------------------
// Test 2: Two separate ProjectManager instances (standalone `dexrs lsp` +
//         standalone `dexrs mcp`) syncing live via shared sidecar & DiskCache
// ---------------------------------------------------------------------------

#[test]
fn separate_processes_standalone_lsp_and_mcp_sync_via_sidecar_and_disk_cache() {
    let tmp = TempDir::new("standalone-sync");
    let shared_cache = tmp.0.join("shared-cache");
    let dex_path = tmp.0.join("app.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_path).unwrap();
    let shared_sidecar = tmp.0.join("app.dexrs-project.json");

    // Two completely separate ProjectManager instances sharing ONLY DiskCache + sidecar file!
    let mgr_mcp = Arc::new(ProjectManager::with_defaults(&shared_cache).unwrap());
    let mgr_lsp = Arc::new(ProjectManager::with_defaults(&shared_cache).unwrap());

    let mut mcp = McpHarness::spawn(Arc::clone(&mgr_mcp), McpOptions::default());
    let mut lsp = LspHarness::spawn(Arc::clone(&mgr_lsp), LspOptions::default());

    let _ = mcp.initialize();
    let _ = lsp.initialize(true);

    // Open the exact same DEX + sidecar in BOTH independent processes.
    let mcp_open = mcp.call_tool_ok(
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&dex_path.to_string_lossy())),
            (
                "project_file",
                JsonValue::str(&shared_sidecar.to_string_lossy()),
            ),
        ]),
    );
    let pid_mcp = mcp_open
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();

    let lsp_open = lsp.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([
            ("path", JsonValue::str(&dex_path.to_string_lossy())),
            (
                "projectFile",
                JsonValue::str(&shared_sidecar.to_string_lossy()),
            ),
        ])),
    );
    let pid_lsp = lsp_open
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(
        pid_mcp, pid_lsp,
        "standalone processes must derive identical content-addressed ProjectId"
    );
    let pid = ProjectId::parse(&pid_lsp).unwrap();

    let targets = discover_targets(&mgr_lsp, &pid);
    let cancel = AtomicBool::new(false);

    // Warm the target class in standalone LSP BEFORE MCP makes any edits so LSP already has
    // Level 2 planned and the file cached in its own RAM!
    let lsp_before = mgr_lsp
        .decompile_class(&pid, &targets.class_desc, true, &cancel)
        .unwrap();
    assert!(!lsp_before.text.contains("standaloneMcpMethod"));
    lsp.did_open(&lsp_before.uri, &lsp_before.text, 1);
    let _ = lsp.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    // Step A: Standalone MCP applies rename_symbol + set_comment to shared sidecar!
    mcp.call_tool_ok(
        "rename_symbol",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_mcp)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&targets.primary_method_desc)),
            ("new_name", JsonValue::str("standaloneMcpMethod")),
        ]),
    );
    mcp.call_tool_ok(
        "set_comment",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_mcp)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&targets.primary_method_desc)),
            ("text", JsonValue::str("Synced via sidecar from MCP")),
        ]),
    );
    assert!(shared_sidecar.exists());

    // Step B: Standalone LSP (WITHOUT restarting!) receives didOpen / query -> sidecar `stat()`
    // sync picks up MCP's edits cleanly!
    let lsp_refreshed = mgr_lsp
        .decompile_class(&pid, &targets.class_desc, true, &cancel)
        .unwrap();
    assert!(
        lsp_refreshed.text.contains("standaloneMcpMethod"),
        "standalone LSP failed to pick up MCP rename via sidecar stat():\n{}",
        lsp_refreshed.text
    );
    assert!(
        lsp_refreshed
            .text
            .contains("// Synced via sidecar from MCP"),
        "standalone LSP failed to pick up MCP comment via sidecar stat():\n{}",
        lsp_refreshed.text
    );

    // Re-open refreshed text in LSP and verify hover + workspace/symbol reflect MCP's edits!
    lsp.did_open(&lsp_refreshed.uri, &lsp_refreshed.text, 2);
    let _ = lsp.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));

    let (m_line, m_char) = find_substring_position(&lsp_refreshed.text, "standaloneMcpMethod");
    let hover = lsp.request_ok(
        "textDocument/hover",
        Some(pos_params(&lsp_refreshed.uri, m_line, m_char)),
    );
    let hover_md = hover
        .get("contents")
        .unwrap()
        .get("value")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(
        hover_md.contains("standaloneMcpMethod"),
        "standalone LSP hover missing MCP rename: {hover_md}"
    );
    assert!(
        hover_md.contains("Synced via sidecar from MCP"),
        "standalone LSP hover missing MCP comment: {hover_md}"
    );

    let ws_syms = lsp.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([(
            "query",
            JsonValue::str("standaloneMcpMethod"),
        )])),
    );
    assert!(
        ws_syms.items().iter().any(|s| {
            s.get("name").and_then(JsonValue::as_string).as_deref() == Some("standaloneMcpMethod")
        }),
        "standalone LSP workspace/symbol missing synced rename: {ws_syms:?}"
    );

    // Step C: Bidirectional lockfile-merged edits from BOTH processes without losing either edit!
    // Standalone LSP renames the class via `textDocument/rename`, while standalone MCP sets a
    // class comment — verifying neither process clobbers the other's edits in the sidecar!
    let cid = mgr_lsp.resolve_class(&pid, &targets.class_desc).unwrap();
    let cls_decl_pos = lsp_refreshed
        .nav
        .spans
        .iter()
        .find(|s| s.kind == NavKind::DeclClass && s.target == NavTarget::Class(cid))
        .map(|s| {
            let p = lsp_refreshed.line_index.offset_to_position(s.start);
            (p.line, p.character)
        })
        .expect("DeclClass span in refreshed file");

    let _ = lsp.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&lsp_refreshed.uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(cls_decl_pos.0))),
                    ("character", JsonValue::int(i64::from(cls_decl_pos.1))),
                ]),
            ),
            ("newName", JsonValue::str("StandaloneLspRenamedClass")),
        ])),
    );
    let _ = lsp.wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5));

    // Standalone MCP concurrently/immediately adds a class comment on top of LSP's edit.
    mcp.call_tool_ok(
        "set_comment",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_mcp)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&targets.class_desc)),
            ("text", JsonValue::str("Class note merged by MCP")),
        ]),
    );

    // Verify MCP sees ALL 4 edits (MCP method rename, MCP method comment, LSP class rename, MCP class comment)!
    let mcp_dec = mcp.call_tool_ok(
        "decompile_class",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_mcp)),
            ("class", JsonValue::str(&targets.class_desc)),
        ]),
    );
    let mcp_code = mcp_dec.get("code").and_then(JsonValue::as_string).unwrap();
    assert!(
        mcp_code.contains("StandaloneLspRenamedClass"),
        "MCP missed standalone LSP class rename:\n{mcp_code}"
    );
    assert!(
        mcp_code.contains("standaloneMcpMethod"),
        "MCP lost its own method rename:\n{mcp_code}"
    );
    assert!(
        mcp_code.contains("// Synced via sidecar from MCP"),
        "MCP lost its own method comment:\n{mcp_code}"
    );
    assert!(
        mcp_code.contains("// Class note merged by MCP"),
        "MCP missed its class comment:\n{mcp_code}"
    );

    // Verify standalone LSP ALSO sees all 4 edits via sidecar sync (and shared DiskCache)!
    let lsp_final = mgr_lsp
        .decompile_class(&pid, &targets.class_desc, false, &cancel)
        .unwrap();
    assert!(lsp_final.text.contains("StandaloneLspRenamedClass"));
    assert!(lsp_final.text.contains("standaloneMcpMethod"));
    assert!(lsp_final.text.contains("// Synced via sidecar from MCP"));
    assert!(lsp_final.text.contains("// Class note merged by MCP"));

    // Verify the persisted sidecar JSON on disk preserves every single edit cleanly.
    let sidecar_json = JsonValue::parse(&fs::read_to_string(&shared_sidecar).unwrap()).unwrap();
    assert_eq!(
        sidecar_json
            .get("renames")
            .unwrap()
            .get("classes")
            .unwrap()
            .get(&targets.class_desc)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("StandaloneLspRenamedClass")
    );
    assert_eq!(
        sidecar_json
            .get("renames")
            .unwrap()
            .get("methods")
            .unwrap()
            .get(&targets.primary_method_desc)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("standaloneMcpMethod")
    );
    assert_eq!(
        sidecar_json
            .get("comments")
            .unwrap()
            .get("classes")
            .unwrap()
            .get(&targets.class_desc)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Class note merged by MCP")
    );
    assert_eq!(
        sidecar_json
            .get("comments")
            .unwrap()
            .get("methods")
            .unwrap()
            .get(&targets.primary_method_desc)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Synced via sidecar from MCP")
    );

    assert_eq!(lsp.shutdown_and_exit(), 0);
    mcp.close();
}

// ---------------------------------------------------------------------------
// Test 3: Multi-project concurrent LSP + MCP with zero cross-project bleed
// ---------------------------------------------------------------------------

#[test]
fn multi_project_concurrent_lsp_and_mcp_zero_bleed() {
    let tmp = TempDir::new("multi-zero-bleed");
    let dex_a = tmp.0.join("alpha-interfaces.dex");
    let dex_b = tmp.0.join("beta-strings.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_a).unwrap();
    fs::copy(fixture("java-strings.dex"), &dex_b).unwrap();
    let sidecar_a = tmp.0.join("alpha.dexrs-project.json");
    let sidecar_b = tmp.0.join("beta.dexrs-project.json");

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut mcp = McpHarness::spawn(Arc::clone(&mgr), McpOptions::default());
    let mut lsp = LspHarness::spawn(Arc::clone(&mgr), LspOptions::default());

    let _ = mcp.initialize();
    let _ = lsp.initialize(true);

    // Open project A through MCP and project B through LSP concurrently on the shared manager.
    let open_a = mcp.call_tool_ok(
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&dex_a.to_string_lossy())),
            ("project_file", JsonValue::str(&sidecar_a.to_string_lossy())),
        ]),
    );
    let pid_a_str = open_a
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid_a = ProjectId::parse(&pid_a_str).unwrap();

    let open_b = lsp.request_ok(
        "dexrs/openProject",
        Some(JsonValue::object([
            ("path", JsonValue::str(&dex_b.to_string_lossy())),
            ("projectFile", JsonValue::str(&sidecar_b.to_string_lossy())),
        ])),
    );
    let pid_b_str = open_b
        .get("projectId")
        .and_then(JsonValue::as_string)
        .unwrap();
    let pid_b = ProjectId::parse(&pid_b_str).unwrap();
    assert_ne!(pid_a, pid_b);

    // Both transports see both projects.
    let mcp_list = mcp.call_tool_ok(
        "list_projects",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    );
    assert_eq!(mcp_list.get("total").and_then(JsonValue::as_u64), Some(2));
    let lsp_list = lsp.request_ok("dexrs/listProjects", None);
    assert_eq!(lsp_list.get("projects").unwrap().items().len(), 2);

    // Pick a renamable class + method in project A and in project B.
    let targets_a = discover_targets(&mgr, &pid_a);
    let targets_b = discover_targets(&mgr, &pid_b);

    // Rename class + method and add comment in project A via MCP.
    mcp.call_tool_ok(
        "rename_symbol",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_a_str)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&targets_a.class_desc)),
            ("new_name", JsonValue::str("AlphaOnlyClass")),
        ]),
    );
    mcp.call_tool_ok(
        "rename_symbol",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_a_str)),
            ("kind", JsonValue::str("method")),
            ("target", JsonValue::str(&targets_a.primary_method_desc)),
            ("new_name", JsonValue::str("alphaOnlyMethod")),
        ]),
    );
    mcp.call_tool_ok(
        "set_comment",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_a_str)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&targets_a.class_desc)),
            ("text", JsonValue::str("Alpha exclusive comment")),
        ]),
    );

    // Rename class + add comment in project B via LSP.
    let cancel = AtomicBool::new(false);
    let file_b = mgr
        .decompile_class(&pid_b, &targets_b.class_desc, true, &cancel)
        .unwrap();
    lsp.did_open(&file_b.uri, &file_b.text, 1);
    let _ = lsp.wait_for_notification("textDocument/publishDiagnostics", Duration::from_secs(5));
    let cid_b = mgr.resolve_class(&pid_b, &targets_b.class_desc).unwrap();
    let cls_b_pos = file_b
        .nav
        .spans
        .iter()
        .find(|s| s.kind == NavKind::DeclClass && s.target == NavTarget::Class(cid_b))
        .map(|s| {
            let p = file_b.line_index.offset_to_position(s.start);
            (p.line, p.character)
        })
        .expect("DeclClass span in project B");
    let _ = lsp.request_ok(
        "textDocument/rename",
        Some(JsonValue::object([
            (
                "textDocument",
                JsonValue::object([("uri", JsonValue::str(&file_b.uri))]),
            ),
            (
                "position",
                JsonValue::object([
                    ("line", JsonValue::int(i64::from(cls_b_pos.0))),
                    ("character", JsonValue::int(i64::from(cls_b_pos.1))),
                ]),
            ),
            ("newName", JsonValue::str("BetaOnlyClass")),
        ])),
    );
    let _ = lsp.wait_for_notification("dexrs/buffersReloaded", Duration::from_secs(5));
    let _ = lsp.request_ok(
        "dexrs/setComment",
        Some(JsonValue::object([
            ("projectId", JsonValue::str(&pid_b_str)),
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&targets_b.class_desc)),
            ("text", JsonValue::str("Beta exclusive comment")),
        ])),
    );

    // 1. Verify MCP `search_symbols` has zero bleed across projects.
    let search_a_in_b = mcp.call_tool_ok(
        "search_symbols",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_b_str)),
            ("query", JsonValue::str("AlphaOnlyClass")),
        ]),
    );
    assert_eq!(
        search_a_in_b.get("total").and_then(JsonValue::as_u64),
        Some(0),
        "project A rename must never appear in project B search"
    );
    let search_b_in_a = mcp.call_tool_ok(
        "search_symbols",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_a_str)),
            ("query", JsonValue::str("BetaOnlyClass")),
        ]),
    );
    assert_eq!(
        search_b_in_a.get("total").and_then(JsonValue::as_u64),
        Some(0),
        "project B rename must never appear in project A search"
    );

    // 2. Verify MCP `decompile_class` has zero bleed in rendered source.
    let dec_a = mcp.call_tool_ok(
        "decompile_class",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_a_str)),
            ("class", JsonValue::str(&targets_a.class_desc)),
        ]),
    );
    let code_a = dec_a.get("code").and_then(JsonValue::as_string).unwrap();
    assert!(code_a.contains("AlphaOnlyClass"));
    assert!(code_a.contains("alphaOnlyMethod"));
    assert!(code_a.contains("Alpha exclusive comment"));
    assert!(!code_a.contains("BetaOnlyClass"));
    assert!(!code_a.contains("Beta exclusive comment"));

    let dec_b = mcp.call_tool_ok(
        "decompile_class",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_b_str)),
            ("class", JsonValue::str(&targets_b.class_desc)),
        ]),
    );
    let code_b = dec_b.get("code").and_then(JsonValue::as_string).unwrap();
    assert!(code_b.contains("BetaOnlyClass"));
    assert!(code_b.contains("Beta exclusive comment"));
    assert!(!code_b.contains("AlphaOnlyClass"));
    assert!(!code_b.contains("alphaOnlyMethod"));
    assert!(!code_b.contains("Alpha exclusive comment"));

    // 3. Verify MCP `resources/read` edits resources are completely isolated.
    let edits_a = mcp.read_resource_text(&format!("dexrs://{pid_a_str}/edits"));
    let edits_b = mcp.read_resource_text(&format!("dexrs://{pid_b_str}/edits"));
    assert!(edits_a.contains("AlphaOnlyClass"));
    assert!(!edits_a.contains("BetaOnlyClass"));
    assert!(edits_b.contains("BetaOnlyClass"));
    assert!(!edits_b.contains("AlphaOnlyClass"));

    // 4. Verify LSP `workspace/symbol` scopes each renamed symbol strictly to its own project.
    let ws_a = lsp.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([(
            "query",
            JsonValue::str("AlphaOnlyClass"),
        )])),
    );
    assert!(!ws_a.items().is_empty());
    for item in ws_a.items() {
        let item_pid = item
            .get("data")
            .unwrap()
            .get("projectId")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(item_pid, pid_a_str);
        let container = item
            .get("containerName")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        assert!(
            container.starts_with("[alpha-interfaces.dex]"),
            "expected [alpha-interfaces.dex] prefix, got `{container}`"
        );
    }

    let ws_b = lsp.request_ok(
        "workspace/symbol",
        Some(JsonValue::object([(
            "query",
            JsonValue::str("BetaOnlyClass"),
        )])),
    );
    assert!(!ws_b.items().is_empty());
    for item in ws_b.items() {
        let item_pid = item
            .get("data")
            .unwrap()
            .get("projectId")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(item_pid, pid_b_str);
        let container = item
            .get("containerName")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        assert!(
            container.starts_with("[beta-strings.dex]"),
            "expected [beta-strings.dex] prefix, got `{container}`"
        );
    }

    assert_eq!(lsp.shutdown_and_exit(), 0);
    mcp.close();
}
