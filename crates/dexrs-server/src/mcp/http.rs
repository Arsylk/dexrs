//! Pure `std::net` Loopback Streamable HTTP transport for MCP `2025-03-26`
//! (`docs/DAEMON.md` §5.1).
//!
//! Enforces loopback-only binding by default (requiring both `allow_remote` and a non-empty
//! `auth_token` for remote addresses), `Host` and `Origin` DNS-rebinding/CSRF checks,
//! constant-time bearer authentication when configured, bounded header/body reads (`16 KiB` /
//! `16 MiB`), 30-second socket timeouts, bounded concurrency, and 128-bit session management
//! with idle TTL and capacity eviction.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufReader, Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::mcp::protocol::McpSession;
use crate::mcp::{
    HTTP_READ_TIMEOUT_SECS, MAX_HTTP_BODY_BYTES, MAX_HTTP_HEADER_BYTES, MCP_SUPPORTED_VERSIONS,
    McpError, McpOptions,
};
use crate::project::ProjectManager;
use crate::rpc::{
    INVALID_REQUEST, PARSE_ERROR, RpcError, RpcMessage, RpcResponse, generate_session_id,
};

/// Maximum number of HTTP header lines accepted in a single request.
const MAX_HTTP_HEADER_LINES: usize = 128;

/// Running Streamable HTTP MCP server handle returned by [`crate::mcp::start_http`].
///
/// Provides the actual bound [`SocketAddr`] (supporting ephemeral port `0` in tests and
/// `dexrs serve`) and clean cooperative shutdown. Dropping the handle automatically triggers
/// shutdown and joins the accept thread.
#[derive(Debug)]
pub struct HttpServerHandle {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl HttpServerHandle {
    /// Returns the actual bound socket address of the HTTP listener.
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Signals the accept loop to stop accepting new connections and wakes the listener.
    pub fn shutdown(&self) {
        if !self.shutdown.swap(true, Ordering::SeqCst) {
            let wake_addr = match self.local_addr.ip() {
                IpAddr::V4(ip) if ip.is_unspecified() => {
                    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), self.local_addr.port())
                }
                IpAddr::V6(ip) if ip.is_unspecified() => {
                    SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), self.local_addr.port())
                }
                _ => self.local_addr,
            };
            let _ = TcpStream::connect_timeout(&wake_addr, Duration::from_millis(200));
        }
    }

    /// Shuts down the server and waits for the accept loop thread to terminate.
    pub fn join(mut self) {
        self.shutdown();
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }

    pub(crate) fn take_accept_thread(&mut self) -> Option<JoinHandle<()>> {
        self.accept_thread.take()
    }
}

impl Drop for HttpServerHandle {
    fn drop(&mut self) {
        self.shutdown();
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

/// Shared state across HTTP worker threads.
struct HttpState {
    manager: Arc<ProjectManager>,
    allow_remote: bool,
    auth_token: Option<String>,
    max_concurrent: usize,
    active_conns: Arc<AtomicUsize>,
    sessions: Mutex<SessionStore>,
}

struct SessionEntry {
    session: Arc<McpSession>,
    last_used: Instant,
    seq: u64,
}

struct SessionStore {
    max_sessions: usize,
    ttl: Duration,
    next_seq: u64,
    entries: HashMap<String, SessionEntry>,
}

impl SessionStore {
    fn new(max_sessions: usize, ttl: Duration) -> Self {
        Self {
            max_sessions: max_sessions.max(1),
            ttl,
            next_seq: 0,
            entries: HashMap::new(),
        }
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn prune_expired(&mut self, now: Instant) {
        self.entries
            .retain(|_, entry| now.saturating_duration_since(entry.last_used) < self.ttl);
    }

    fn insert(&mut self, id: String, session: Arc<McpSession>) {
        self.insert_at(id, session, Instant::now());
    }

    fn insert_at(&mut self, id: String, session: Arc<McpSession>, now: Instant) {
        self.prune_expired(now);
        while self.entries.len() >= self.max_sessions {
            let oldest_key = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| (entry.last_used, entry.seq))
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest_key {
                self.entries.remove(&k);
            } else {
                break;
            }
        }
        let seq = self.bump_seq();
        self.entries.insert(
            id,
            SessionEntry {
                session,
                last_used: now,
                seq,
            },
        );
    }

    fn get(&mut self, id: &str) -> Option<Arc<McpSession>> {
        let now = Instant::now();
        self.prune_expired(now);
        let next_seq = self.next_seq.wrapping_add(1);
        let entry = self.entries.get_mut(id)?;
        self.next_seq = next_seq;
        entry.last_used = now;
        entry.seq = next_seq;
        Some(Arc::clone(&entry.session))
    }

    fn remove(&mut self, id: &str) -> bool {
        let now = Instant::now();
        self.prune_expired(now);
        self.entries.remove(id).is_some()
    }
}

/// RAII guard decrementing `active_conns` when a connection handler finishes.
struct ConnGuard {
    counter: Arc<AtomicUsize>,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Starts a background Streamable HTTP MCP server bound to `addr`.
pub(crate) fn start_http_server(
    manager: Arc<ProjectManager>,
    addr: SocketAddr,
    opts: McpOptions,
) -> Result<HttpServerHandle, McpError> {
    if !addr.ip().is_loopback() {
        let has_token = opts.auth_token.as_deref().is_some_and(|t| !t.is_empty());
        if !opts.allow_remote || !has_token {
            return Err(McpError::RemoteBindRefused(addr));
        }
    }
    if let Some(spec) = opts.initial_spec {
        let summary = manager.open_project(spec)?;
        let _ = manager.schedule_plan(&summary.id);
    }

    let listener = TcpListener::bind(addr)?;
    let local_addr = listener.local_addr()?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let state = Arc::new(HttpState {
        manager,
        allow_remote: opts.allow_remote,
        auth_token: opts.auth_token.filter(|t| !t.is_empty()),
        max_concurrent: opts.max_concurrent_http.max(1),
        active_conns: Arc::new(AtomicUsize::new(0)),
        sessions: Mutex::new(SessionStore::new(
            opts.max_sessions,
            Duration::from_secs(opts.session_ttl_secs.max(1)),
        )),
    });

    let accept_shutdown = Arc::clone(&shutdown);
    let accept_thread = thread::Builder::new()
        .name("dexrs-mcp-http".to_owned())
        .spawn(move || {
            accept_loop(&listener, &state, &accept_shutdown);
        })?;

    Ok(HttpServerHandle {
        local_addr,
        shutdown,
        accept_thread: Some(accept_thread),
    })
}

fn accept_loop(listener: &TcpListener, state: &Arc<HttpState>, shutdown: &AtomicBool) {
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let stream = match listener.accept() {
            Ok((stream, _peer)) => stream,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(_) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
        };

        if shutdown.load(Ordering::SeqCst) {
            drop(stream);
            break;
        }

        // Enforce `max_concurrent_http` before spawning a worker thread.
        let prev = state.active_conns.fetch_add(1, Ordering::AcqRel);
        if prev >= state.max_concurrent {
            state.active_conns.fetch_sub(1, Ordering::AcqRel);
            let mut s = stream;
            let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = write_http_response(
                &mut s,
                503,
                "Service Unavailable",
                &[],
                b"too many concurrent HTTP connections",
                Some("text/plain; charset=utf-8"),
            );
            continue;
        }

        let guard = ConnGuard {
            counter: Arc::clone(&state.active_conns),
        };
        let conn_state = Arc::clone(state);
        if thread::Builder::new()
            .name("dexrs-mcp-conn".to_owned())
            .spawn(move || {
                let _guard = guard;
                handle_connection(stream, &conn_state);
            })
            .is_err()
        {
            // Thread spawn failed; `guard` drops automatically and decrements active_conns.
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyFraming {
    None,
    ContentLength(usize),
    Chunked,
    Oversized,
}

struct ParsedHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    framing: BodyFraming,
    expect_continue: bool,
}

impl ParsedHead {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// [`io::Read`] wrapper enforcing a cumulative wall-clock deadline across HTTP header and body
/// reads by updating `SO_RCVTIMEO` with the remaining budget before each socket read.
struct DeadlineStream {
    stream: TcpStream,
    deadline: Instant,
}

impl DeadlineStream {
    fn new(stream: TcpStream, deadline: Instant) -> Self {
        Self { stream, deadline }
    }
}

impl io::Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(remaining) = self.deadline.checked_duration_since(Instant::now()) else {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "HTTP read deadline exceeded",
            ));
        };
        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "HTTP read deadline exceeded",
            ));
        }
        let timeout = remaining.max(Duration::from_millis(1));
        let _ = self.stream.set_read_timeout(Some(timeout));
        self.stream.read(buf)
    }
}

#[derive(Clone, Copy)]
enum HttpParseError {
    BadRequest(&'static str),
    HeadersTooLarge,
    PayloadTooLarge,
    Io,
}

fn write_parse_error(stream: &mut TcpStream, err: HttpParseError) {
    match err {
        HttpParseError::BadRequest(msg) => {
            let _ = write_http_response(
                stream,
                400,
                "Bad Request",
                &[],
                msg.as_bytes(),
                Some("text/plain; charset=utf-8"),
            );
        }
        HttpParseError::HeadersTooLarge => {
            let _ = write_http_response(
                stream,
                431,
                "Request Header Fields Too Large",
                &[],
                b"request headers exceed 16 KiB limit",
                Some("text/plain; charset=utf-8"),
            );
        }
        HttpParseError::PayloadTooLarge => {
            let _ = write_http_response(
                stream,
                413,
                "Payload Too Large",
                &[],
                b"request body exceeds 16 MiB limit",
                Some("text/plain; charset=utf-8"),
            );
        }
        HttpParseError::Io => {}
    }
}

fn handle_connection(mut stream: TcpStream, state: &HttpState) {
    let budget = Duration::from_secs(HTTP_READ_TIMEOUT_SECS);
    let deadline = Instant::now() + budget;
    let _ = stream.set_read_timeout(Some(budget));
    let _ = stream.set_write_timeout(Some(budget));

    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(DeadlineStream::new(read_stream, deadline));

    // Parse only the HTTP request head first so auth, Host, Origin, path, method, Content-Type,
    // MCP-Protocol-Version, and Mcp-Session-Id are validated BEFORE reading any body bytes.
    let head = match read_http_head(&mut reader) {
        Ok(h) => h,
        Err(err) => {
            write_parse_error(&mut stream, err);
            return;
        }
    };

    // 1. Bearer authentication check (when `auth_token` is configured).
    if let Some(expected_token) = state.auth_token.as_deref() {
        let authorized = head
            .header("Authorization")
            .and_then(parse_bearer_token)
            .is_some_and(|presented| {
                constant_time_eq(presented.as_bytes(), expected_token.as_bytes())
            });
        if !authorized {
            let _ = write_http_response(
                &mut stream,
                401,
                "Unauthorized",
                &[("WWW-Authenticate", "Bearer")],
                b"missing or invalid bearer token",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
    }

    // 2. Host header validation (DNS rebinding protection).
    match head.header("Host") {
        None => {
            let status = if state.allow_remote { 400 } else { 403 };
            let reason = if state.allow_remote {
                "Bad Request"
            } else {
                "Forbidden"
            };
            let _ = write_http_response(
                &mut stream,
                status,
                reason,
                &[],
                b"missing Host header",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
        Some(host) if !state.allow_remote && !is_loopback_host(host) => {
            let _ = write_http_response(
                &mut stream,
                403,
                "Forbidden",
                &[],
                b"non-loopback Host header rejected",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
        Some(_) => {}
    }

    // 3. Origin header validation (CSRF protection; absent Origin allowed for CLI agents).
    if let Some(origin) = head.header("Origin") {
        if !is_loopback_origin(origin) {
            let _ = write_http_response(
                &mut stream,
                403,
                "Forbidden",
                &[],
                b"non-loopback Origin header rejected",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
    }

    // 4. Route path (`/mcp`).
    let path = head.target.split('?').next().unwrap_or(&head.target);
    if path != "/mcp" {
        let _ = write_http_response(
            &mut stream,
            404,
            "Not Found",
            &[],
            b"not found",
            Some("text/plain; charset=utf-8"),
        );
        return;
    }

    // 5. Method dispatch.
    match head.method.as_str() {
        "GET" => {
            let _ = write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[("Allow", "POST, DELETE")],
                b"GET is not supported; use POST or DELETE",
                Some("text/plain; charset=utf-8"),
            );
        }
        "DELETE" => handle_delete(&mut stream, &head, state),
        "POST" => handle_post(&mut stream, &mut reader, &head, state),
        _ => {
            let _ = write_http_response(
                &mut stream,
                405,
                "Method Not Allowed",
                &[("Allow", "POST, DELETE")],
                b"method not allowed",
                Some("text/plain; charset=utf-8"),
            );
        }
    }
}

fn handle_delete(stream: &mut TcpStream, head: &ParsedHead, state: &HttpState) {
    let Some(session_id) = head.header("Mcp-Session-Id").filter(|s| !s.is_empty()) else {
        let _ = write_http_response(
            stream,
            400,
            "Bad Request",
            &[],
            b"missing Mcp-Session-Id header",
            Some("text/plain; charset=utf-8"),
        );
        return;
    };
    let removed = state
        .sessions
        .lock()
        .is_ok_and(|mut store| store.remove(session_id));
    if removed {
        let _ = write_http_response(stream, 204, "No Content", &[], b"", None);
    } else {
        let _ = write_http_response(
            stream,
            404,
            "Not Found",
            &[],
            b"unknown or expired session",
            Some("text/plain; charset=utf-8"),
        );
    }
}

fn handle_post<R: io::BufRead>(
    stream: &mut TcpStream,
    reader: &mut R,
    head: &ParsedHead,
    state: &HttpState,
) {
    // Enforce `Content-Type: application/json` before reading the body.
    let content_type_ok = head.header("Content-Type").is_some_and(|ct| {
        let media = ct.split(';').next().unwrap_or("").trim();
        media.eq_ignore_ascii_case("application/json")
    });
    if !content_type_ok {
        let _ = write_http_response(
            stream,
            415,
            "Unsupported Media Type",
            &[],
            b"Content-Type must be application/json",
            Some("text/plain; charset=utf-8"),
        );
        return;
    }

    // Validate `MCP-Protocol-Version` if provided, before reading the body.
    if let Some(proto) = head.header("MCP-Protocol-Version") {
        let trimmed = proto.trim();
        if !MCP_SUPPORTED_VERSIONS.contains(&trimmed) {
            let _ = write_http_response(
                stream,
                400,
                "Bad Request",
                &[],
                b"unsupported MCP-Protocol-Version",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
    }

    // Validate `Mcp-Session-Id` if provided before reading the body (absent header is allowed
    // only for standalone `initialize`, checked once the body is parsed).
    let existing_session: Option<(&str, Arc<McpSession>)> = match head.header("Mcp-Session-Id") {
        None => None,
        Some("") => {
            let _ = write_http_response(
                stream,
                400,
                "Bad Request",
                &[],
                b"empty Mcp-Session-Id header",
                Some("text/plain; charset=utf-8"),
            );
            return;
        }
        Some(sid) => {
            let found = state
                .sessions
                .lock()
                .ok()
                .and_then(|mut store| store.get(sid));
            let Some(session) = found else {
                let _ = write_http_response(
                    stream,
                    404,
                    "Not Found",
                    &[],
                    b"unknown or expired Mcp-Session-Id",
                    Some("text/plain; charset=utf-8"),
                );
                return;
            };
            Some((sid, session))
        }
    };

    // Reject oversized Content-Length before sending `100 Continue` or reading body bytes.
    if matches!(head.framing, BodyFraming::Oversized) {
        write_parse_error(stream, HttpParseError::PayloadTooLarge);
        return;
    }

    if head.expect_continue
        && (stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() || stream.flush().is_err())
    {
        return;
    }

    let body_bytes = match read_http_body(reader, head.framing) {
        Ok(b) => b,
        Err(err) => {
            write_parse_error(stream, err);
            return;
        }
    };

    // Parse UTF-8 JSON-RPC 2.0 body (single or batch <= MAX_BATCH_LEN).
    let Ok(body_str) = std::str::from_utf8(&body_bytes) else {
        let err_body = RpcResponse::err(None, PARSE_ERROR, "request body is not valid UTF-8")
            .to_json()
            .to_json();
        let _ = write_http_response(
            stream,
            400,
            "Bad Request",
            &[],
            err_body.as_bytes(),
            Some("application/json"),
        );
        return;
    };

    let msg = match RpcMessage::parse(body_str) {
        Ok(m) => m,
        Err(err) => {
            let code = match err {
                RpcError::Parse(_) | RpcError::InvalidUtf8 => PARSE_ERROR,
                _ => INVALID_REQUEST,
            };
            let err_body = RpcResponse::err(None, code, err.to_string())
                .to_json()
                .to_json();
            let _ = write_http_response(
                stream,
                400,
                "Bad Request",
                &[],
                err_body.as_bytes(),
                Some("application/json"),
            );
            return;
        }
    };

    // Standalone `initialize` creates a new 128-bit `Mcp-Session-Id` ONLY on a successful result.
    let is_initialize = matches!(&msg, RpcMessage::Request(r) if r.method == "initialize");
    if is_initialize {
        let session = Arc::new(McpSession::new(Arc::clone(&state.manager)));
        let response = session.dispatch_message(msg);
        let init_succeeded = matches!(response, Some(RpcMessage::Response(RpcResponse::Ok { .. })));
        let body = response.map(|m| m.to_json().to_json()).unwrap_or_default();
        if init_succeeded {
            let session_id = generate_session_id();
            if let Ok(mut store) = state.sessions.lock() {
                store.insert(session_id.clone(), session);
            }
            let _ = write_http_response(
                stream,
                200,
                "OK",
                &[("Mcp-Session-Id", session_id.as_str())],
                body.as_bytes(),
                Some("application/json"),
            );
        } else {
            let _ = write_http_response(
                stream,
                200,
                "OK",
                &[],
                body.as_bytes(),
                Some("application/json"),
            );
        }
        return;
    }

    // Post-init requests/notifications require a valid `Mcp-Session-Id`.
    let Some((session_id, session)) = existing_session else {
        let _ = write_http_response(
            stream,
            400,
            "Bad Request",
            &[],
            b"missing Mcp-Session-Id header",
            Some("text/plain; charset=utf-8"),
        );
        return;
    };

    match session.dispatch_message(msg) {
        None => {
            let _ = write_http_response(
                stream,
                202,
                "Accepted",
                &[("Mcp-Session-Id", session_id)],
                b"",
                None,
            );
        }
        Some(resp) => {
            let body = resp.to_json().to_json();
            let _ = write_http_response(
                stream,
                200,
                "OK",
                &[("Mcp-Session-Id", session_id)],
                body.as_bytes(),
                Some("application/json"),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Bounded HTTP/1.1 request head/body reader & writer
// ---------------------------------------------------------------------------

enum ContentLengthHeader {
    None,
    Exact(usize),
    Oversized(String),
}

fn read_http_head<R: io::BufRead>(reader: &mut R) -> Result<ParsedHead, HttpParseError> {
    let mut header_bytes = Vec::new();

    // Read header block up to `\r\n\r\n`, strictly capped at MAX_HTTP_HEADER_BYTES (16 KiB).
    loop {
        let avail = match reader.fill_buf() {
            Ok([]) => return Err(HttpParseError::Io),
            Ok(buf) => buf,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(HttpParseError::Io),
        };
        let search_start = header_bytes.len().saturating_sub(3);
        let to_take = avail.len().min(
            MAX_HTTP_HEADER_BYTES
                .saturating_add(4)
                .saturating_sub(header_bytes.len()),
        );
        let chunk = avail.get(..to_take).unwrap_or(&[]);
        header_bytes.extend_from_slice(chunk);

        if let Some(rel_pos) = find_header_end(header_bytes.get(search_start..).unwrap_or(&[])) {
            let total_end = search_start + rel_pos + 4;
            let excess = header_bytes.len().saturating_sub(total_end);
            let consumed = to_take.saturating_sub(excess);
            reader.consume(consumed);
            header_bytes.truncate(total_end - 4);
            break;
        }
        reader.consume(to_take);
        if header_bytes.len() > MAX_HTTP_HEADER_BYTES {
            return Err(HttpParseError::HeadersTooLarge);
        }
    }

    let header_text = std::str::from_utf8(&header_bytes)
        .map_err(|_| HttpParseError::BadRequest("non-UTF-8 HTTP headers"))?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(HttpParseError::BadRequest("empty HTTP request"))?;
    if request_line.contains(['\r', '\n']) {
        return Err(HttpParseError::BadRequest("bare CR or LF in request line"));
    }
    let mut parts = request_line.split(' ');
    let method = parts
        .next()
        .filter(|s| !s.is_empty() && s.bytes().all(is_http_token_byte))
        .ok_or(HttpParseError::BadRequest("invalid HTTP method"))?;
    let target = parts
        .next()
        .filter(|s| !s.is_empty() && !s.bytes().any(|b| b < 0x21 || b == 0x7f))
        .ok_or(HttpParseError::BadRequest("missing HTTP request target"))?;
    let version = parts
        .next()
        .ok_or(HttpParseError::BadRequest("missing HTTP version"))?;
    if parts.next().is_some() || (version != "HTTP/1.1" && version != "HTTP/1.0") {
        return Err(HttpParseError::BadRequest("malformed HTTP request line"));
    }

    let mut headers: Vec<(String, String)> = Vec::new();
    let mut content_length = ContentLengthHeader::None;
    let mut is_chunked = false;
    let mut expect_continue = false;

    for line in lines {
        if line.is_empty() {
            return Err(HttpParseError::BadRequest("empty HTTP header line"));
        }
        if line.contains(['\r', '\n']) {
            return Err(HttpParseError::BadRequest("bare CR or LF in HTTP header"));
        }
        if headers.len() >= MAX_HTTP_HEADER_LINES {
            return Err(HttpParseError::HeadersTooLarge);
        }
        let Some((name, raw_val)) = line.split_once(':') else {
            return Err(HttpParseError::BadRequest("malformed HTTP header"));
        };
        // RFC 9112 §5.1: header field-name must be a non-empty token with NO whitespace.
        if name.is_empty() || !name.bytes().all(is_http_token_byte) {
            return Err(HttpParseError::BadRequest("invalid HTTP header name"));
        }
        let val = raw_val.trim_matches([' ', '\t']);
        if val
            .bytes()
            .any(|b| b == 0 || (b < 0x20 && b != b'\t') || b == 0x7f)
        {
            return Err(HttpParseError::BadRequest("invalid HTTP header value"));
        }

        if is_singleton_header(name) && headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name)) {
            return Err(HttpParseError::BadRequest("duplicate HTTP header"));
        }

        if name.eq_ignore_ascii_case("Content-Length") {
            if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HttpParseError::BadRequest("invalid Content-Length"));
            }
            match val.parse::<usize>() {
                Ok(parsed) => match &content_length {
                    ContentLengthHeader::None => {
                        content_length = ContentLengthHeader::Exact(parsed);
                    }
                    ContentLengthHeader::Exact(prev) if *prev == parsed => {}
                    ContentLengthHeader::Exact(_) | ContentLengthHeader::Oversized(_) => {
                        return Err(HttpParseError::BadRequest("conflicting Content-Length"));
                    }
                },
                Err(_) => match &content_length {
                    ContentLengthHeader::None => {
                        content_length = ContentLengthHeader::Oversized(val.to_owned());
                    }
                    ContentLengthHeader::Oversized(prev) if prev == val => {}
                    ContentLengthHeader::Exact(_) | ContentLengthHeader::Oversized(_) => {
                        return Err(HttpParseError::BadRequest("conflicting Content-Length"));
                    }
                },
            }
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            if val.eq_ignore_ascii_case("chunked") {
                is_chunked = true;
            } else {
                return Err(HttpParseError::BadRequest("unsupported Transfer-Encoding"));
            }
        } else if name.eq_ignore_ascii_case("Expect") && val.eq_ignore_ascii_case("100-continue") {
            expect_continue = true;
        }
        headers.push((name.to_owned(), val.to_owned()));
    }

    if is_chunked && !matches!(content_length, ContentLengthHeader::None) {
        return Err(HttpParseError::BadRequest(
            "both Transfer-Encoding and Content-Length specified",
        ));
    }

    let framing = if is_chunked {
        BodyFraming::Chunked
    } else {
        match content_length {
            ContentLengthHeader::None => BodyFraming::None,
            ContentLengthHeader::Exact(len) if len > MAX_HTTP_BODY_BYTES => BodyFraming::Oversized,
            ContentLengthHeader::Exact(len) => BodyFraming::ContentLength(len),
            ContentLengthHeader::Oversized(_) => BodyFraming::Oversized,
        }
    };

    Ok(ParsedHead {
        method: method.to_owned(),
        target: target.to_owned(),
        headers,
        framing,
        expect_continue,
    })
}

fn read_http_body<R: io::BufRead>(
    reader: &mut R,
    framing: BodyFraming,
) -> Result<Vec<u8>, HttpParseError> {
    match framing {
        BodyFraming::None => Ok(Vec::new()),
        BodyFraming::Oversized => Err(HttpParseError::PayloadTooLarge),
        BodyFraming::Chunked => read_chunked_body(reader),
        BodyFraming::ContentLength(len) => {
            if len > MAX_HTTP_BODY_BYTES {
                return Err(HttpParseError::PayloadTooLarge);
            }
            let mut buf = Vec::with_capacity(len.min(64 * 1024));
            reader
                .by_ref()
                .take(len as u64)
                .read_to_end(&mut buf)
                .map_err(|_| HttpParseError::Io)?;
            if buf.len() != len {
                return Err(HttpParseError::BadRequest("truncated request body"));
            }
            Ok(buf)
        }
    }
}

fn read_chunked_body<R: io::BufRead>(reader: &mut R) -> Result<Vec<u8>, HttpParseError> {
    let mut out = Vec::new();
    loop {
        let line = read_crlf_line(reader, 1024)?;
        let size_part = line.split(';').next().unwrap_or("");
        let size_hex = size_part.trim_end_matches([' ', '\t']);
        if size_hex.is_empty() || !size_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HttpParseError::BadRequest("invalid chunk size"));
        }
        let chunk_len =
            usize::from_str_radix(size_hex, 16).map_err(|_| HttpParseError::PayloadTooLarge)?;
        if chunk_len == 0 {
            // Consume optional trailer lines terminated by an empty CRLF line.
            for _ in 0..MAX_HTTP_HEADER_LINES {
                let trailer = read_crlf_line(reader, 1024)?;
                if trailer.is_empty() {
                    return Ok(out);
                }
            }
            return Err(HttpParseError::HeadersTooLarge);
        }
        if out.len().saturating_add(chunk_len) > MAX_HTTP_BODY_BYTES {
            return Err(HttpParseError::PayloadTooLarge);
        }
        // Read incrementally via `take` so a hostile chunk-size header cannot pre-allocate memory.
        let mut limited = reader.by_ref().take(chunk_len as u64);
        let bytes_read = limited
            .read_to_end(&mut out)
            .map_err(|_| HttpParseError::Io)?;
        if bytes_read != chunk_len {
            return Err(HttpParseError::BadRequest("truncated chunk body"));
        }
        if out.len() > MAX_HTTP_BODY_BYTES {
            return Err(HttpParseError::PayloadTooLarge);
        }
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|_| HttpParseError::Io)?;
        if crlf != *b"\r\n" {
            return Err(HttpParseError::BadRequest("missing CRLF after chunk"));
        }
    }
}

fn read_crlf_line<R: io::BufRead>(
    reader: &mut R,
    max_len: usize,
) -> Result<String, HttpParseError> {
    let mut buf = Vec::new();
    loop {
        let avail = match reader.fill_buf() {
            Ok([]) => return Err(HttpParseError::Io),
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(HttpParseError::Io),
        };
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let chunk = avail.get(..pos).unwrap_or(&[]);
            if buf.len().saturating_add(chunk.len()) > max_len + 1 {
                return Err(HttpParseError::BadRequest("chunk header line too long"));
            }
            buf.extend_from_slice(chunk);
            reader.consume(pos + 1);
            if buf.last() != Some(&b'\r') {
                return Err(HttpParseError::BadRequest("bare LF in chunked body"));
            }
            buf.pop();
            if buf.len() > max_len {
                return Err(HttpParseError::BadRequest("chunk header line too long"));
            }
            if buf.contains(&b'\r') {
                return Err(HttpParseError::BadRequest("bare CR in chunked body"));
            }
            return String::from_utf8(buf)
                .map_err(|_| HttpParseError::BadRequest("non-UTF-8 chunk line"));
        }
        let avail_len = avail.len();
        if buf.len().saturating_add(avail_len) > max_len + 1 {
            return Err(HttpParseError::BadRequest("chunk header line too long"));
        }
        buf.extend_from_slice(avail);
        reader.consume(avail_len);
    }
}

/// RFC 9110 §5.6.2 HTTP `tchar` byte check for field names and methods.
const fn is_http_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// Security-sensitive or framing headers that must not appear more than once in a request.
fn is_singleton_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("Host")
        || name.eq_ignore_ascii_case("Origin")
        || name.eq_ignore_ascii_case("Authorization")
        || name.eq_ignore_ascii_case("Transfer-Encoding")
        || name.eq_ignore_ascii_case("Content-Type")
        || name.eq_ignore_ascii_case("Mcp-Session-Id")
        || name.eq_ignore_ascii_case("MCP-Protocol-Version")
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    content_type: Option<&str>,
) -> io::Result<()> {
    // RFC 9110 §8.6: MUST NOT send Content-Length in any 1xx or 204 No Content response.
    let omit_content_length = status == 204 || (100..200).contains(&status);
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
    if !omit_content_length {
        let _ = write!(head, "Content-Length: {}\r\n", body.len());
    }
    if let Some(ct) = content_type {
        head.push_str("Content-Type: ");
        head.push_str(ct);
        head.push_str("\r\n");
    }
    for (k, v) in extra_headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !omit_content_length && !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

// ---------------------------------------------------------------------------
// Security validation helpers (Host, Origin, constant-time Bearer token)
// ---------------------------------------------------------------------------

fn parse_bearer_token(auth_header: &str) -> Option<&str> {
    let (scheme, token) = auth_header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("Bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

/// Constant-time byte-slice comparison (no early exit on content mismatch).
pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

/// Validates that `host` is strictly `127.0.0.1[:port]`, `localhost[:port]`, or `[::1][:port]`
/// with no internal ASCII whitespace and a non-zero port when specified.
pub(crate) fn is_loopback_host(host: &str) -> bool {
    let h = host.trim();
    if h.is_empty() || h.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    if let Some(rest) = h.strip_prefix("[::1]") {
        return rest.is_empty() || rest.strip_prefix(':').is_some_and(is_valid_port);
    }
    let (name, port) = match h.split_once(':') {
        Some((n, p)) => (n, Some(p)),
        None => (h, None),
    };
    if let Some(p) = port {
        if !is_valid_port(p) {
            return false;
        }
    }
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
}

/// Validates that `origin` is strictly `http(s)://<loopback-host>` with no path, query,
/// fragment, userinfo, ASCII whitespace, or port `0`.
pub(crate) fn is_loopback_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    if rest.contains(['/', '?', '#', '@']) || rest.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    is_loopback_host(rest)
}

fn is_valid_port(p: &str) -> bool {
    !p.is_empty()
        && p.bytes().all(|b| b.is_ascii_digit())
        && p.parse::<u16>().is_ok_and(|port| port > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn host_and_origin_validation_blocks_rebinding_whitespace_and_port_zero() {
        for good_host in [
            "127.0.0.1",
            "127.0.0.1:8080",
            "localhost",
            "LOCALHOST:3000",
            "[::1]",
            "[::1]:8443",
        ] {
            assert!(is_loopback_host(good_host), "{good_host}");
        }
        for bad_host in [
            "",
            "example.com",
            "localhost.evil.com",
            "127.0.0.1.evil.com",
            "0.0.0.0:8080",
            "127.0.0.1:99999",
            "127.0.0.1:0",
            "127.0.0.1:00",
            "[::1]:0",
            "127.0.0.1:",
            "127.0.0.1/mcp",
            "127.0.0.1 :8080",
            "127.0.0.1\t:8080",
            "[::1]foo",
            "::1",
        ] {
            assert!(!is_loopback_host(bad_host), "{bad_host}");
        }

        for good_origin in [
            "http://127.0.0.1",
            "http://127.0.0.1:5173",
            "https://localhost:3000",
            "http://[::1]:8080",
        ] {
            assert!(is_loopback_origin(good_origin), "{good_origin}");
        }
        for bad_origin in [
            "null",
            "file://",
            "http://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1:8080/",
            "http://127.0.0.1:8080/mcp",
            "http://user@127.0.0.1:8080",
            "http:// 127.0.0.1:8080",
            "http://127.0.0.1 :8080",
            "http://127.0.0.1:0",
            "https://[::1]:0",
            "ws://127.0.0.1:8080",
        ] {
            assert!(!is_loopback_origin(bad_origin), "{bad_origin}");
        }
    }

    #[test]
    fn constant_time_eq_checks_exact_equality() {
        assert!(constant_time_eq(b"secret-token", b"secret-token"));
        assert!(!constant_time_eq(b"secret-token", b"secret-tokeN"));
        assert!(!constant_time_eq(b"secret", b"secret2"));
        assert!(!constant_time_eq(b"", b"a"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn chunked_reader_rejects_bare_lf_plus_sign_overflow_and_truncation() {
        let mut bare_lf = Cursor::new(b"4\nbody\r\n0\r\n\r\n");
        assert!(matches!(
            read_chunked_body(&mut bare_lf),
            Err(HttpParseError::BadRequest(_))
        ));

        let mut plus_size = Cursor::new(b"+4\r\nbody\r\n0\r\n\r\n");
        assert!(matches!(
            read_chunked_body(&mut plus_size),
            Err(HttpParseError::BadRequest(_))
        ));

        let mut overflow = Cursor::new(b"ffffffffffffffffffffffffffff\r\n");
        assert!(matches!(
            read_chunked_body(&mut overflow),
            Err(HttpParseError::PayloadTooLarge)
        ));

        // Hostile 15 MiB chunk header with only 3 bytes before EOF fails cleanly without
        // pre-allocating 15 MiB.
        let mut truncated = Cursor::new(b"f00000\r\nabc");
        assert!(matches!(
            read_chunked_body(&mut truncated),
            Err(HttpParseError::BadRequest(_))
        ));
    }

    #[test]
    fn session_store_lru_tie_breaks_deterministically_by_seq() {
        let dir = std::env::temp_dir().join(format!("dexrs-http-lru-{}", std::process::id()));
        let mgr = Arc::new(ProjectManager::with_defaults(&dir).unwrap());
        let mut store = SessionStore::new(2, Duration::from_secs(60));
        let t = Instant::now();
        store.insert_at(
            "s1".to_owned(),
            Arc::new(McpSession::new(Arc::clone(&mgr))),
            t,
        );
        store.insert_at(
            "s2".to_owned(),
            Arc::new(McpSession::new(Arc::clone(&mgr))),
            t,
        );
        // Same Instant `t`, so `s1` (lower `seq`) MUST be evicted when `s3` is inserted.
        store.insert_at(
            "s3".to_owned(),
            Arc::new(McpSession::new(Arc::clone(&mgr))),
            t,
        );
        assert!(store.get("s1").is_none());
        assert!(store.get("s2").is_some());
        assert!(store.get("s3").is_some());
        drop(store);
        drop(mgr);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
