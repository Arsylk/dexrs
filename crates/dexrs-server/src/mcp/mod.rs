//! Model Context Protocol `2025-03-26` server (`docs/DAEMON.md` §5).
//!
//! Exposes all 28 reverse-engineering tools, `dexrs://` resources and templates, and guided
//! prompts (`triage_apk`, `trace_method`) over:
//!
//! - Newline-delimited JSON-RPC 2.0 on stdio ([`serve_stdio`]) or any `Read` + `Write` stream
//!   ([`serve_stream`], used by `dexrs serve` Unix sockets and deterministic tests).
//! - Pure-`std::net` Loopback Streamable HTTP `2025-03-26` ([`serve_http`] and [`start_http`]).

mod http;
mod protocol;
mod resources;
mod schema;
mod tools;

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, BufReader, Read, Write};
use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use dexrs_json::JsonValue;

use crate::mcp::protocol::McpSession;
use crate::project::{ProjectError, ProjectManager, ProjectSpec};
use crate::rpc::{
    MAX_FRAME_BYTES, RpcError, RpcMessage, RpcResponse, read_ndjson_message, write_ndjson_message,
};

pub use crate::mcp::http::HttpServerHandle;

/// Latest MCP protocol revision advertised by this server.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// All MCP protocol revisions negotiated cleanly by this server.
pub const MCP_SUPPORTED_VERSIONS: [&str; 2] = ["2025-03-26", "2024-11-05"];

/// Default maximum concurrent Streamable HTTP sessions before idle eviction.
pub const DEFAULT_MAX_SESSIONS: usize = 64;

/// Default Streamable HTTP idle session time-to-live in seconds (30 minutes).
pub const DEFAULT_SESSION_TTL_SECS: u64 = 1800;

/// Default maximum concurrent Streamable HTTP connections handled in parallel.
pub const DEFAULT_MAX_CONCURRENT_HTTP: usize = 32;

/// Maximum bytes accepted for HTTP request headers (16 KiB).
pub const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

/// Maximum bytes accepted for an HTTP request body (16 MiB).
pub const MAX_HTTP_BODY_BYTES: usize = MAX_FRAME_BYTES;

/// Socket read/write timeout in seconds for Streamable HTTP connections.
pub const HTTP_READ_TIMEOUT_SECS: u64 = 30;

/// Bounded queue depth between the stream reader loop and per-session worker pool.
const STREAM_QUEUE_CAPACITY: usize = 64;

/// Number of bounded worker threads serving concurrent requests on a single stdio/stream session.
const STDIO_WORKERS: usize = 4;

/// Maximum Level-2 heavy requests allowed to run simultaneously on one stdio/stream session,
/// reserving remaining workers so `ping` and fast Level-1 queries never block behind slow calls.
const STDIO_MAX_CONCURRENT_HEAVY: usize = 2;

/// Configuration options for [`serve_stdio`], [`serve_stream`], [`serve_http`], and
/// [`start_http`] (`docs/DAEMON.md` §5.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpOptions {
    /// Optional project automatically opened when the MCP server starts.
    pub initial_spec: Option<ProjectSpec>,
    /// Maximum concurrent Streamable HTTP sessions (default `64`).
    pub max_sessions: usize,
    /// Streamable HTTP idle session time-to-live in seconds (default `1800`).
    pub session_ttl_secs: u64,
    /// Maximum concurrent Streamable HTTP connections handled in parallel (default `32`).
    pub max_concurrent_http: usize,
    /// Permit binding Streamable HTTP to a non-loopback address (requires `auth_token`).
    pub allow_remote: bool,
    /// Optional bearer token required via `Authorization: Bearer <token>` on HTTP requests.
    pub auth_token: Option<String>,
}

impl Default for McpOptions {
    fn default() -> Self {
        Self {
            initial_spec: None,
            max_sessions: DEFAULT_MAX_SESSIONS,
            session_ttl_secs: DEFAULT_SESSION_TTL_SECS,
            max_concurrent_http: DEFAULT_MAX_CONCURRENT_HTTP,
            allow_remote: false,
            auth_token: None,
        }
    }
}

/// Errors returned while starting or running an MCP server transport.
#[derive(Debug)]
#[non_exhaustive]
pub enum McpError {
    /// Transport or listener I/O error.
    Io(io::Error),
    /// JSON-RPC framing or decoding error.
    Rpc(RpcError),
    /// Error opening `initial_spec` via [`ProjectManager`].
    Project(ProjectError),
    /// Refused to bind Streamable HTTP to a non-loopback address without both `allow_remote`
    /// and a non-empty `auth_token`.
    RemoteBindRefused(SocketAddr),
    /// Invalid server configuration.
    InvalidConfig(String),
}

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "MCP I/O error: {e}"),
            Self::Rpc(e) => write!(f, "MCP RPC error: {e}"),
            Self::Project(e) => write!(f, "MCP project error: {e}"),
            Self::RemoteBindRefused(addr) => write!(
                f,
                "refusing to bind MCP HTTP server to non-loopback address {addr} without both `allow_remote` and a non-empty `auth_token`"
            ),
            Self::InvalidConfig(msg) => write!(f, "invalid MCP configuration: {msg}"),
        }
    }
}

impl std::error::Error for McpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Rpc(e) => Some(e),
            Self::Project(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for McpError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<RpcError> for McpError {
    fn from(value: RpcError) -> Self {
        Self::Rpc(value)
    }
}

impl From<ProjectError> for McpError {
    fn from(value: ProjectError) -> Self {
        Self::Project(value)
    }
}

/// Serves MCP `2025-03-26` over stdin/stdout using newline-delimited JSON-RPC 2.0
/// (`docs/DAEMON.md` §5.1).
///
/// Protocol frames are written exclusively to stdout; diagnostics (if any) are never written
/// to stdout.
pub fn serve_stdio(manager: Arc<ProjectManager>, opts: McpOptions) -> Result<(), McpError> {
    serve_stream(manager, opts, io::stdin(), io::stdout())
}

/// Serves one isolated MCP session over an arbitrary newline-delimited JSON-RPC 2.0 stream
/// (`reader`, `writer`).
///
/// Used by [`serve_stdio`], per-client Unix socket connections in `dexrs serve`, and
/// deterministic integration tests. Closing `reader` terminates **only** this `McpSession`
/// without shutting down the shared [`ProjectManager`].
///
/// Incoming `notifications/cancelled` frames (both standalone and inside JSON-RPC batches) are
/// processed immediately on the reader thread so they can cooperatively cancel in-flight
/// requests running across the session's bounded worker pool. `ping` and fast Level-1 queries
/// run concurrently without blocking behind slow Level-2 decompilation or search calls, while
/// lifecycle and mutating operations execute with barrier ordering.
pub fn serve_stream<R: Read + Send, W: Write + Send>(
    manager: Arc<ProjectManager>,
    opts: McpOptions,
    reader: R,
    writer: W,
) -> Result<(), McpError> {
    if let Some(spec) = opts.initial_spec {
        let summary = manager.open_project(spec)?;
        let _ = manager.schedule_plan(&summary.id);
    }

    let session = Arc::new(McpSession::new(manager));
    let pool = StreamPool::new();
    let out = Mutex::new(writer);

    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(STDIO_WORKERS);
        for _ in 0..STDIO_WORKERS {
            let worker_session = Arc::clone(&session);
            let pool_ref = &pool;
            let out_ref = &out;
            workers.push(scope.spawn(move || {
                while let Some(work) = pool_ref.pop() {
                    let lane = work.lane;
                    let maybe_resp = match work.item {
                        StreamItem::Message(msg) => worker_session.dispatch_message(msg),
                        StreamItem::Error(err_resp) => Some(RpcMessage::Response(err_resp)),
                    };
                    if let Some(resp) = maybe_resp {
                        let write_res = match out_ref.lock() {
                            Ok(mut guard) => write_ndjson_message(&mut *guard, &resp),
                            Err(_) => Err(io::Error::other("MCP stream writer lock poisoned")),
                        };
                        if let Err(e) = write_res {
                            if e.kind() == io::ErrorKind::BrokenPipe {
                                pool_ref.record_write_failure(None);
                            } else {
                                pool_ref.record_write_failure(Some(McpError::Io(e)));
                            }
                            pool_ref.finish(lane);
                            return;
                        }
                    }
                    pool_ref.finish(lane);
                }
            }));
        }

        let mut buf_reader = BufReader::new(reader);
        let read_outcome: Result<(), McpError> = loop {
            match read_ndjson_message(&mut buf_reader, MAX_FRAME_BYTES) {
                Ok(None) => break Ok(()),
                Ok(Some(RpcMessage::Notification(notif)))
                    if notif.method == "notifications/cancelled" =>
                {
                    // Process cancellation immediately so in-flight compute jobs observe it.
                    session.handle_cancel_notification(notif.params.as_ref());
                }
                Ok(Some(RpcMessage::Batch(items))) => {
                    if let Some(remaining) = intercept_batch_cancellations(&session, items) {
                        if !pool.push(WorkItem::new(StreamItem::Message(remaining))) {
                            break Ok(());
                        }
                    }
                }
                Ok(Some(msg)) => {
                    if !pool.push(WorkItem::new(StreamItem::Message(msg))) {
                        break Ok(());
                    }
                }
                Err(RpcError::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                    ) =>
                {
                    break Ok(());
                }
                Err(RpcError::Io(e)) => break Err(McpError::Io(e)),
                Err(err @ RpcError::FrameTooLarge { .. }) => {
                    let _ = pool.push(WorkItem::new(StreamItem::Error(RpcResponse::err(
                        None,
                        err.jsonrpc_code(),
                        err.to_string(),
                    ))));
                    // Framing may be desynchronized after an oversized line; terminate cleanly.
                    break Ok(());
                }
                Err(err) => {
                    if !pool.push(WorkItem::new(StreamItem::Error(RpcResponse::err(
                        None,
                        err.jsonrpc_code(),
                        err.to_string(),
                    )))) {
                        break Ok(());
                    }
                }
            }
        };

        pool.close();
        let mut join_res: Result<(), McpError> = Ok(());
        for worker in workers {
            if worker.join().is_err() && join_res.is_ok() {
                join_res = Err(McpError::InvalidConfig(
                    "MCP session worker thread terminated unexpectedly".to_owned(),
                ));
            }
        }
        let worker_err = pool.take_error();
        let worker_res = match worker_err {
            Some(err) => Err(err),
            None => join_res,
        };
        read_outcome.and(worker_res)
    })
}

/// Immediately dispatches any `notifications/cancelled` entries inside a JSON-RPC batch on the
/// reader thread, returning the remaining non-cancellation batch items (if any).
fn intercept_batch_cancellations(
    session: &McpSession,
    items: Vec<RpcMessage>,
) -> Option<RpcMessage> {
    let mut remaining = Vec::with_capacity(items.len());
    for item in items {
        match item {
            RpcMessage::Notification(notif) if notif.method == "notifications/cancelled" => {
                session.handle_cancel_notification(notif.params.as_ref());
            }
            other => remaining.push(other),
        }
    }
    if remaining.is_empty() {
        None
    } else {
        Some(RpcMessage::Batch(remaining))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    /// Lifecycle / mutating / batch / error items that execute exclusively in arrival order.
    Barrier,
    /// Potentially slow Level-2 decompilation or search items (bounded to leave workers for Fast).
    Heavy,
    /// Fast read-only items (`ping`, Level-1 metadata queries) that never wait behind Heavy items.
    Fast,
}

enum StreamItem {
    Message(RpcMessage),
    Error(RpcResponse),
}

struct WorkItem {
    item: StreamItem,
    lane: Lane,
}

impl WorkItem {
    fn new(item: StreamItem) -> Self {
        let lane = classify_item(&item);
        Self { item, lane }
    }
}

fn classify_item(item: &StreamItem) -> Lane {
    let StreamItem::Message(msg) = item else {
        return Lane::Barrier;
    };
    match msg {
        RpcMessage::Request(req) => match req.method.as_str() {
            "initialize" => Lane::Barrier,
            "resources/read" => {
                let is_class = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("uri"))
                    .and_then(JsonValue::as_string)
                    .is_some_and(|u| u.contains("/class/"));
                if is_class { Lane::Heavy } else { Lane::Fast }
            }
            "tools/call" => {
                let tool_name = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("name"))
                    .and_then(JsonValue::as_string);
                match tool_name.as_deref() {
                    Some(
                        "open_project" | "close_project" | "rename_symbol" | "set_comment"
                        | "set_filters" | "import_mappings",
                    ) => Lane::Barrier,
                    Some(
                        "decompile_class" | "decompile_method" | "find_fallbacks"
                        | "search_strings" | "get_call_graph" | "search_constants" | "find_calls"
                        | "find_call_path",
                    ) => Lane::Heavy,
                    _ => Lane::Fast,
                }
            }
            // `ping`, `tools/list`, `resources/*list`, `prompts/*`, and unknown methods.
            _ => Lane::Fast,
        },
        RpcMessage::Notification(notif) => {
            if notif.method == "notifications/initialized" {
                Lane::Barrier
            } else {
                Lane::Fast
            }
        }
        RpcMessage::Response(_) => Lane::Fast,
        RpcMessage::Batch(_) => Lane::Barrier,
    }
}

struct PoolState {
    queue: VecDeque<WorkItem>,
    active: usize,
    heavy_active: usize,
    barrier_running: bool,
    closed: bool,
    writer_failed: bool,
    worker_error: Option<McpError>,
}

struct StreamPool {
    state: Mutex<PoolState>,
    not_empty: Condvar,
    not_full: Condvar,
}

impl StreamPool {
    fn new() -> Self {
        Self {
            state: Mutex::new(PoolState {
                queue: VecDeque::new(),
                active: 0,
                heavy_active: 0,
                barrier_running: false,
                closed: false,
                writer_failed: false,
                worker_error: None,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
        }
    }

    fn push(&self, work: WorkItem) -> bool {
        let Ok(mut st) = self.state.lock() else {
            return false;
        };
        while st.queue.len() >= STREAM_QUEUE_CAPACITY && !st.writer_failed && !st.closed {
            st = match self.not_full.wait(st) {
                Ok(g) => g,
                Err(_) => return false,
            };
        }
        if st.writer_failed || st.closed {
            return false;
        }
        st.queue.push_back(work);
        self.not_empty.notify_all();
        true
    }

    fn pop(&self) -> Option<WorkItem> {
        let Ok(mut st) = self.state.lock() else {
            return None;
        };
        loop {
            if st.writer_failed {
                return None;
            }
            if !st.barrier_running {
                if let Some(front) = st.queue.front() {
                    if front.lane == Lane::Barrier {
                        if st.active == 0 {
                            let work = st.queue.pop_front()?;
                            st.active += 1;
                            st.barrier_running = true;
                            self.not_full.notify_one();
                            return Some(work);
                        }
                    } else {
                        let mut chosen_idx = None;
                        for (idx, w) in st.queue.iter().enumerate() {
                            match w.lane {
                                Lane::Barrier => break,
                                Lane::Fast => {
                                    chosen_idx = Some(idx);
                                    break;
                                }
                                Lane::Heavy => {
                                    if st.heavy_active < STDIO_MAX_CONCURRENT_HEAVY {
                                        chosen_idx = Some(idx);
                                        break;
                                    }
                                }
                            }
                        }
                        if let Some(idx) = chosen_idx {
                            let work = st.queue.remove(idx)?;
                            st.active += 1;
                            if work.lane == Lane::Heavy {
                                st.heavy_active += 1;
                            }
                            self.not_full.notify_one();
                            return Some(work);
                        }
                    }
                } else if st.closed {
                    return None;
                }
            }
            st = match self.not_empty.wait(st) {
                Ok(g) => g,
                Err(_) => return None,
            };
        }
    }

    fn finish(&self, lane: Lane) {
        if let Ok(mut st) = self.state.lock() {
            st.active = st.active.saturating_sub(1);
            if lane == Lane::Heavy {
                st.heavy_active = st.heavy_active.saturating_sub(1);
            } else if lane == Lane::Barrier {
                st.barrier_running = false;
            }
            self.not_empty.notify_all();
        }
    }

    fn record_write_failure(&self, err: Option<McpError>) {
        if let Ok(mut st) = self.state.lock() {
            st.writer_failed = true;
            if st.worker_error.is_none() {
                st.worker_error = err;
            }
            self.not_empty.notify_all();
            self.not_full.notify_all();
        }
    }

    fn close(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.closed = true;
            self.not_empty.notify_all();
            self.not_full.notify_all();
        }
    }

    fn take_error(&self) -> Option<McpError> {
        self.state
            .lock()
            .ok()
            .and_then(|mut st| st.worker_error.take())
    }
}

/// Starts a Streamable HTTP MCP `2025-03-26` server on `addr` in a background thread and
/// returns an [`HttpServerHandle`] exposing the bound [`SocketAddr`] and cooperative shutdown.
///
/// Refuses non-loopback addresses unless `opts.allow_remote == true` AND `opts.auth_token` is
/// `Some(non_empty)`.
pub fn start_http(
    manager: Arc<ProjectManager>,
    addr: SocketAddr,
    opts: McpOptions,
) -> Result<HttpServerHandle, McpError> {
    http::start_http_server(manager, addr, opts)
}

/// Runs a Streamable HTTP MCP `2025-03-26` server on `addr`, blocking until the listener shuts
/// down.
///
/// Refuses non-loopback addresses unless `opts.allow_remote == true` AND `opts.auth_token` is
/// `Some(non_empty)`.
pub fn serve_http(
    manager: Arc<ProjectManager>,
    addr: SocketAddr,
    opts: McpOptions,
) -> Result<(), McpError> {
    let mut handle = start_http(manager, addr, opts)?;
    if let Some(accept_thread) = handle.take_accept_thread() {
        let _ = accept_thread.join();
    }
    Ok(())
}
