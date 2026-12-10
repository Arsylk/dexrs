//! Shared JSON-RPC 2.0 core for LSP 3.17 and MCP `2025-03-26` (`docs/DAEMON.md` §4.1, §5.1).
//!
//! Provides exact JSON-RPC `id` type preservation ([`RequestId`]), bounded `Content-Length`
//! and NDJSON framing (capped at [`MAX_FRAME_BYTES`]), batch parsing capped at
//! [`MAX_BATCH_LEN`], thread-safe cooperative cancellation ([`CancelRegistry`]), and a safe
//! 128-bit session-ID generator ([`generate_session_id`]).

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::fmt::{self, Write as _};
use std::hash::{BuildHasher as _, Hasher as _};
use std::io::{self, BufRead, Read as _, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dexrs_json::JsonValue;
use sha2::{Digest, Sha256};

/// JSON-RPC 2.0 parse error (`-32700`).
pub const PARSE_ERROR: i64 = -32700;

/// JSON-RPC 2.0 invalid request (`-32600`).
pub const INVALID_REQUEST: i64 = -32600;

/// JSON-RPC 2.0 method not found (`-32601`).
pub const METHOD_NOT_FOUND: i64 = -32601;

/// JSON-RPC 2.0 invalid parameters (`-32602`).
pub const INVALID_PARAMS: i64 = -32602;

/// JSON-RPC 2.0 internal error (`-32603`).
pub const INTERNAL_ERROR: i64 = -32603;

/// LSP 3.17 server not initialized error (`-32002`).
pub const SERVER_NOT_INITIALIZED: i64 = -32002;

/// LSP 3.17 request cancelled error (`-32800`).
pub const REQUEST_CANCELLED: i64 = -32800;

/// LSP 3.17 content modified error (`-32801`).
pub const CONTENT_MODIFIED: i64 = -32801;

/// Default maximum size in bytes of a single JSON-RPC frame (16 MiB).
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Maximum number of messages permitted in a JSON-RPC batch array (`docs/DAEMON.md` §5.1).
pub const MAX_BATCH_LEN: usize = 32;

/// Maximum bytes accepted for a single LSP header line.
const MAX_HEADER_LINE_BYTES: usize = 8 * 1024;

/// Maximum header lines accepted before `\r\n\r\n`.
const MAX_HEADER_LINES: usize = 64;

/// Monotonic counter mixed into fallback session-ID entropy.
static SESSION_SEQ: AtomicU64 = AtomicU64::new(0);

/// Exact JSON-RPC 2.0 request identifier preserving integer vs string distinction.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RequestId {
    /// Integer JSON number (`1`).
    Int(i64),
    /// JSON string (`"1"`).
    Str(Box<str>),
}

impl RequestId {
    /// Decodes a [`RequestId`] from a [`JsonValue`], accepting integer numbers and strings.
    pub fn from_json(v: &JsonValue) -> Result<Self, RpcError> {
        match v {
            JsonValue::Number(raw) => {
                // Reject fractional/exponential numbers; JSON-RPC integer IDs must parse as i64.
                let n = raw.parse::<i64>().map_err(|_| {
                    RpcError::InvalidRequest(format!("request id `{raw}` is not an integer"))
                })?;
                Ok(Self::Int(n))
            }
            JsonValue::String(_) => {
                let s = v.as_string().ok_or_else(|| {
                    RpcError::InvalidRequest("request id string is invalid".to_owned())
                })?;
                Ok(Self::Str(s.into_boxed_str()))
            }
            _ => Err(RpcError::InvalidRequest(
                "request id must be an integer or string".to_owned(),
            )),
        }
    }

    /// Encodes this identifier back to its exact JSON representation.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Int(n) => JsonValue::int(*n),
            Self::Str(s) => JsonValue::str(s),
        }
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(n) => write!(f, "{n}"),
            Self::Str(s) => write!(f, "{s:?}"),
        }
    }
}

/// JSON-RPC 2.0 error object (`code`, `message`, optional `data`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcErrorObject {
    /// Standard or protocol-defined integer error code.
    pub code: i64,
    /// Human-readable error message.
    pub message: String,
    /// Optional structured error details.
    pub data: Option<JsonValue>,
}

impl RpcErrorObject {
    /// Creates an error object without `data`.
    #[must_use]
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// Attaches structured `data` to this error object.
    #[must_use]
    pub fn with_data(mut self, data: JsonValue) -> Self {
        self.data = Some(data);
        self
    }

    /// Encodes this error object as a [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("code".to_owned(), JsonValue::int(self.code)),
            ("message".to_owned(), JsonValue::str(&self.message)),
        ];
        if let Some(data) = &self.data {
            members.push(("data".to_owned(), data.clone()));
        }
        JsonValue::Object(members)
    }

    /// Decodes an [`RpcErrorObject`] from a [`JsonValue`].
    pub fn from_json(v: &JsonValue) -> Result<Self, RpcError> {
        if !matches!(v, JsonValue::Object(_)) {
            return Err(RpcError::InvalidRequest(
                "`error` member must be an object".to_owned(),
            ));
        }
        let code = v
            .get("code")
            .and_then(JsonValue::as_i64)
            .ok_or_else(|| RpcError::InvalidRequest("missing integer `error.code`".to_owned()))?;
        let message = v
            .get("message")
            .and_then(JsonValue::as_string)
            .ok_or_else(|| RpcError::InvalidRequest("missing string `error.message`".to_owned()))?;
        let data = v.get("data").cloned();
        Ok(Self {
            code,
            message,
            data,
        })
    }
}

/// JSON-RPC 2.0 request (expects a response with matching `id`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcRequest {
    /// Request identifier.
    pub id: RequestId,
    /// Method name.
    pub method: String,
    /// Optional parameters object or array.
    pub params: Option<JsonValue>,
}

/// JSON-RPC 2.0 notification (no `id`, expects no response).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcNotification {
    /// Notification method name.
    pub method: String,
    /// Optional parameters object or array.
    pub params: Option<JsonValue>,
}

/// JSON-RPC 2.0 response (either success `result` or `error`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RpcResponse {
    /// Successful response carrying `result`.
    Ok {
        /// Matching request identifier.
        id: RequestId,
        /// Result value.
        result: JsonValue,
    },
    /// Error response carrying `error` (`id` is `None` when JSON `id` was `null`).
    Err {
        /// Matching request identifier, or `None` for parse/invalid-request errors.
        id: Option<RequestId>,
        /// Error details.
        error: RpcErrorObject,
    },
}

impl RpcResponse {
    /// Constructs a success response.
    #[must_use]
    pub const fn ok(id: RequestId, result: JsonValue) -> Self {
        Self::Ok { id, result }
    }

    /// Constructs an error response.
    #[must_use]
    pub fn err(id: Option<RequestId>, code: i64, message: impl Into<String>) -> Self {
        Self::Err {
            id,
            error: RpcErrorObject::new(code, message),
        }
    }

    /// Encodes this response as a JSON-RPC 2.0 [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Ok { id, result } => JsonValue::object([
                ("jsonrpc", JsonValue::str("2.0")),
                ("id", id.to_json()),
                ("result", result.clone()),
            ]),
            Self::Err { id, error } => JsonValue::object([
                ("jsonrpc", JsonValue::str("2.0")),
                (
                    "id",
                    id.as_ref().map_or(JsonValue::Null, RequestId::to_json),
                ),
                ("error", error.to_json()),
            ]),
        }
    }
}

/// Any parsed JSON-RPC 2.0 wire payload: request, notification, response, or bounded batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RpcMessage {
    /// A request with an `id`.
    Request(RpcRequest),
    /// A notification without an `id`.
    Notification(RpcNotification),
    /// A success or error response.
    Response(RpcResponse),
    /// A non-empty batch of at most [`MAX_BATCH_LEN`] individual messages.
    Batch(Vec<RpcMessage>),
}

impl RpcMessage {
    /// Parses a JSON-RPC 2.0 message (or batch capped at [`MAX_BATCH_LEN`]) from UTF-8 JSON text.
    pub fn parse(text: &str) -> Result<Self, RpcError> {
        let value = JsonValue::parse(text).map_err(|e| RpcError::Parse(e.to_string()))?;
        Self::from_json(&value)
    }

    /// Decodes a JSON-RPC 2.0 message from a parsed [`JsonValue`].
    pub fn from_json(value: &JsonValue) -> Result<Self, RpcError> {
        if value.is_array() {
            let items = value.items();
            if items.is_empty() {
                return Err(RpcError::InvalidRequest(
                    "JSON-RPC batch cannot be empty".to_owned(),
                ));
            }
            if items.len() > MAX_BATCH_LEN {
                return Err(RpcError::InvalidRequest(format!(
                    "JSON-RPC batch length {} exceeds maximum {MAX_BATCH_LEN}",
                    items.len()
                )));
            }
            let mut batch = Vec::with_capacity(items.len());
            for item in items {
                batch.push(Self::from_json_object(item)?);
            }
            return Ok(Self::Batch(batch));
        }
        Self::from_json_object(value)
    }

    fn from_json_object(value: &JsonValue) -> Result<Self, RpcError> {
        if !matches!(value, JsonValue::Object(_)) {
            return Err(RpcError::InvalidRequest(
                "JSON-RPC message must be a JSON object".to_owned(),
            ));
        }
        let version = value
            .get("jsonrpc")
            .and_then(JsonValue::as_string)
            .ok_or_else(|| RpcError::InvalidRequest("missing `jsonrpc` version".to_owned()))?;
        if version != "2.0" {
            return Err(RpcError::InvalidRequest(format!(
                "unsupported jsonrpc version `{version}`"
            )));
        }

        if let Some(method_val) = value.get("method") {
            let method = method_val.as_string().ok_or_else(|| {
                RpcError::InvalidRequest("`method` must be a JSON string".to_owned())
            })?;
            let params = value.get("params").cloned();
            if let Some(id_val) = value.get("id") {
                if id_val.is_null() {
                    return Err(RpcError::InvalidRequest(
                        "request `id` must not be null".to_owned(),
                    ));
                }
                let id = RequestId::from_json(id_val)?;
                return Ok(Self::Request(RpcRequest { id, method, params }));
            }
            return Ok(Self::Notification(RpcNotification { method, params }));
        }

        let has_result = value.get("result").is_some();
        let has_error = value.get("error").is_some();
        if has_result == has_error {
            return Err(RpcError::InvalidRequest(
                "response must contain exactly one of `result` or `error`".to_owned(),
            ));
        }
        let id_val = value
            .get("id")
            .ok_or_else(|| RpcError::InvalidRequest("response missing `id`".to_owned()))?;
        if let Some(result) = value.get("result") {
            let id = RequestId::from_json(id_val)?;
            Ok(Self::Response(RpcResponse::Ok {
                id,
                result: result.clone(),
            }))
        } else {
            let id = if id_val.is_null() {
                None
            } else {
                Some(RequestId::from_json(id_val)?)
            };
            let err_val = value
                .get("error")
                .ok_or_else(|| RpcError::InvalidRequest("response missing `error`".to_owned()))?;
            let error = RpcErrorObject::from_json(err_val)?;
            Ok(Self::Response(RpcResponse::Err { id, error }))
        }
    }

    /// Encodes this message as a compact JSON-RPC 2.0 [`JsonValue`].
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Request(req) => {
                let mut members = vec![
                    ("jsonrpc".to_owned(), JsonValue::str("2.0")),
                    ("id".to_owned(), req.id.to_json()),
                    ("method".to_owned(), JsonValue::str(&req.method)),
                ];
                if let Some(params) = &req.params {
                    members.push(("params".to_owned(), params.clone()));
                }
                JsonValue::Object(members)
            }
            Self::Notification(notif) => {
                let mut members = vec![
                    ("jsonrpc".to_owned(), JsonValue::str("2.0")),
                    ("method".to_owned(), JsonValue::str(&notif.method)),
                ];
                if let Some(params) = &notif.params {
                    members.push(("params".to_owned(), params.clone()));
                }
                JsonValue::Object(members)
            }
            Self::Response(resp) => resp.to_json(),
            Self::Batch(items) => JsonValue::Array(items.iter().map(Self::to_json).collect()),
        }
    }
}

/// Errors produced by JSON-RPC framing or message decoding.
#[derive(Debug)]
#[non_exhaustive]
pub enum RpcError {
    /// Transport I/O error.
    Io(io::Error),
    /// Frame exceeded the configured byte limit.
    FrameTooLarge {
        /// Observed or declared frame length in bytes.
        len: usize,
        /// Configured byte limit.
        max: usize,
    },
    /// Malformed `Content-Length` / LSP framing header.
    InvalidHeader(String),
    /// Frame body was not valid UTF-8.
    InvalidUtf8,
    /// Malformed JSON syntax (`PARSE_ERROR`).
    Parse(String),
    /// Syntactically valid JSON that violates JSON-RPC 2.0 structure (`INVALID_REQUEST`).
    InvalidRequest(String),
}

impl RpcError {
    /// Maps protocol errors to their standard JSON-RPC error code when applicable.
    #[must_use]
    pub const fn jsonrpc_code(&self) -> i64 {
        match self {
            Self::Parse(_) | Self::InvalidUtf8 => PARSE_ERROR,
            Self::InvalidRequest(_) | Self::FrameTooLarge { .. } | Self::InvalidHeader(_) => {
                INVALID_REQUEST
            }
            Self::Io(_) => INTERNAL_ERROR,
        }
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "RPC I/O error: {e}"),
            Self::FrameTooLarge { len, max } => {
                write!(f, "RPC frame size {len} exceeds maximum {max} bytes")
            }
            Self::InvalidHeader(msg) => write!(f, "invalid RPC header: {msg}"),
            Self::InvalidUtf8 => f.write_str("RPC frame is not valid UTF-8"),
            Self::Parse(msg) => write!(f, "JSON parse error: {msg}"),
            Self::InvalidRequest(msg) => write!(f, "invalid JSON-RPC request: {msg}"),
        }
    }
}

impl std::error::Error for RpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for RpcError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Reads one bounded line (up to `max_bytes` excluding line terminator) from `reader` without
/// ever allocating unbounded memory.
///
/// Returns `Ok(None)` on clean EOF at the start of a line.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, RpcError> {
    let mut buf = Vec::new();
    let mut any_bytes = false;

    loop {
        let available = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(RpcError::Io(e)),
        };
        if available.is_empty() {
            if !any_bytes {
                return Ok(None);
            }
            if buf.len() > max_bytes {
                return Err(RpcError::FrameTooLarge {
                    len: buf.len(),
                    max: max_bytes,
                });
            }
            return Ok(Some(buf));
        }
        any_bytes = true;

        if let Some(nl_pos) = available.iter().position(|&b| b == b'\n') {
            let chunk = available.get(..nl_pos).unwrap_or(&[]);
            let raw_len = buf.len().saturating_add(chunk.len());
            let has_cr = if let Some(&last) = chunk.last() {
                last == b'\r'
            } else {
                buf.last() == Some(&b'\r')
            };
            let effective_len = if has_cr {
                raw_len.saturating_sub(1)
            } else {
                raw_len
            };
            if effective_len > max_bytes {
                reader.consume(nl_pos + 1);
                return Err(RpcError::FrameTooLarge {
                    len: effective_len,
                    max: max_bytes,
                });
            }
            buf.extend_from_slice(chunk);
            reader.consume(nl_pos + 1);
            if has_cr {
                buf.pop();
            }
            return Ok(Some(buf));
        }

        let avail_len = available.len();
        let new_len = buf.len().saturating_add(avail_len);
        let limit = if available.last() == Some(&b'\r') {
            max_bytes.saturating_add(1)
        } else {
            max_bytes
        };
        if new_len > limit {
            reader.consume(avail_len);
            return Err(RpcError::FrameTooLarge {
                len: new_len,
                max: max_bytes,
            });
        }
        buf.extend_from_slice(available);
        reader.consume(avail_len);
    }
}

/// Reads one `Content-Length`-framed JSON-RPC payload (LSP 3.17 framing), capped at
/// `max_frame_bytes`.
///
/// Optional headers such as `Content-Type` are accepted and ignored. Returns `Ok(None)` on
/// clean EOF before any header bytes.
pub fn read_content_length_frame<R: BufRead>(
    reader: &mut R,
    max_frame_bytes: usize,
) -> Result<Option<Vec<u8>>, RpcError> {
    let mut content_length: Option<usize> = None;
    let mut header_count = 0usize;

    loop {
        let Some(raw_line) = read_bounded_line(reader, MAX_HEADER_LINE_BYTES)? else {
            if header_count == 0 {
                return Ok(None);
            }
            return Err(RpcError::InvalidHeader(
                "unexpected EOF inside headers".to_owned(),
            ));
        };
        if raw_line.is_empty() {
            if header_count == 0 {
                return Err(RpcError::InvalidHeader(
                    "empty header block missing Content-Length".to_owned(),
                ));
            }
            break;
        }
        header_count += 1;
        if header_count > MAX_HEADER_LINES {
            return Err(RpcError::InvalidHeader("too many headers".to_owned()));
        }
        let line = std::str::from_utf8(&raw_line)
            .map_err(|_| RpcError::InvalidHeader("non-UTF-8 header line".to_owned()))?;
        let Some((name, value)) = line.split_once(':') else {
            return Err(RpcError::InvalidHeader(format!(
                "malformed header `{line}`"
            )));
        };
        if name.trim().eq_ignore_ascii_case("Content-Length") {
            let trimmed = value.trim();
            if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
                return Err(RpcError::InvalidHeader(format!(
                    "invalid Content-Length `{trimmed}`"
                )));
            }
            let parsed = trimmed.parse::<usize>().map_err(|_| {
                RpcError::InvalidHeader(format!("Content-Length overflow `{trimmed}`"))
            })?;
            if let Some(prev) = content_length {
                if prev != parsed {
                    return Err(RpcError::InvalidHeader(
                        "conflicting duplicate Content-Length headers".to_owned(),
                    ));
                }
            }
            content_length = Some(parsed);
        }
        // Optional headers (such as Content-Type) are ignored per LSP 3.17.
    }

    let len = content_length
        .ok_or_else(|| RpcError::InvalidHeader("missing Content-Length header".to_owned()))?;
    if len > max_frame_bytes {
        return Err(RpcError::FrameTooLarge {
            len,
            max: max_frame_bytes,
        });
    }

    let mut body = Vec::with_capacity(len.min(64 * 1024));
    let mut limited = reader.by_ref().take(len as u64);
    limited.read_to_end(&mut body)?;
    if body.len() != len {
        return Err(RpcError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!(
                "truncated frame body: expected {len} bytes, got {}",
                body.len()
            ),
        )));
    }
    Ok(Some(body))
}

/// Writes one `Content-Length`-framed payload and flushes `writer`.
pub fn write_content_length_frame<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", payload.len())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Reads and parses one `Content-Length`-framed [`RpcMessage`].
pub fn read_content_length_message<R: BufRead>(
    reader: &mut R,
    max_frame_bytes: usize,
) -> Result<Option<RpcMessage>, RpcError> {
    let Some(bytes) = read_content_length_frame(reader, max_frame_bytes)? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|_| RpcError::InvalidUtf8)?;
    RpcMessage::parse(text).map(Some)
}

/// Serializes and writes one [`RpcMessage`] with `Content-Length` framing.
pub fn write_content_length_message<W: Write>(
    writer: &mut W,
    message: &RpcMessage,
) -> io::Result<()> {
    let json = message.to_json().to_json();
    write_content_length_frame(writer, json.as_bytes())
}

/// Reads one bounded NDJSON line (MCP stdio framing), capped at `max_frame_bytes`.
///
/// Never calls unbounded `BufRead::read_line`. Skips blank lines and returns `Ok(None)` on EOF.
pub fn read_ndjson_line<R: BufRead>(
    reader: &mut R,
    max_frame_bytes: usize,
) -> Result<Option<String>, RpcError> {
    loop {
        let Some(raw) = read_bounded_line(reader, max_frame_bytes)? else {
            return Ok(None);
        };
        if raw.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let text = String::from_utf8(raw).map_err(|_| RpcError::InvalidUtf8)?;
        return Ok(Some(text));
    }
}

/// Writes `value` as a guaranteed single-line NDJSON frame followed by `\n` and flushes `writer`.
pub fn write_ndjson_frame<W: Write>(writer: &mut W, value: &JsonValue) -> io::Result<()> {
    // `JsonValue::to_json` emits compact JSON escaping `\n` and `\r` inside strings.
    let compact = value.to_json();
    writer.write_all(compact.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

/// Reads and parses one bounded NDJSON [`RpcMessage`].
pub fn read_ndjson_message<R: BufRead>(
    reader: &mut R,
    max_frame_bytes: usize,
) -> Result<Option<RpcMessage>, RpcError> {
    let Some(line) = read_ndjson_line(reader, max_frame_bytes)? else {
        return Ok(None);
    };
    RpcMessage::parse(&line).map(Some)
}

/// Serializes and writes one [`RpcMessage`] as a single NDJSON line.
pub fn write_ndjson_message<W: Write>(writer: &mut W, message: &RpcMessage) -> io::Result<()> {
    write_ndjson_frame(writer, &message.to_json())
}

/// Thread-safe registry tracking in-flight JSON-RPC requests for cooperative cancellation
/// (`$/cancelRequest` in LSP and `notifications/cancelled` in MCP).
#[derive(Clone, Debug, Default)]
pub struct CancelRegistry {
    active: Arc<Mutex<HashMap<RequestId, Arc<AtomicBool>>>>,
}

impl CancelRegistry {
    /// Creates an empty cancellation registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers `id` as an active request and returns an RAII [`CancelGuard`] that removes it
    /// on drop.
    #[must_use]
    pub fn register(&self, id: RequestId) -> CancelGuard {
        let token = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.active.lock() {
            map.insert(id.clone(), Arc::clone(&token));
        }
        CancelGuard {
            active: Arc::clone(&self.active),
            id,
            token,
        }
    }

    /// Signals cancellation for `id`, returning `true` if `id` was registered.
    pub fn cancel(&self, id: &RequestId) -> bool {
        let token = self.active.lock().ok().and_then(|map| map.get(id).cloned());
        if let Some(tok) = token {
            tok.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Signals cancellation for all currently registered in-flight requests.
    pub fn cancel_all(&self) {
        if let Ok(map) = self.active.lock() {
            for tok in map.values() {
                tok.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Returns the number of currently registered in-flight requests.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.active.lock().map_or(0, |map| map.len())
    }
}

/// RAII registration handle for one in-flight request inside a [`CancelRegistry`].
#[derive(Debug)]
pub struct CancelGuard {
    active: Arc<Mutex<HashMap<RequestId, Arc<AtomicBool>>>>,
    id: RequestId,
    token: Arc<AtomicBool>,
}

impl CancelGuard {
    /// Returns a clone of the cooperative cancellation flag checked by worker threads.
    #[must_use]
    pub fn token(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.token)
    }

    /// Returns whether this request has been cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.load(Ordering::SeqCst)
    }

    /// Returns the request identifier owned by this guard.
    #[must_use]
    pub fn id(&self) -> &RequestId {
        &self.id
    }
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.active.lock() {
            if let Some(current) = map.get(&self.id) {
                if Arc::ptr_eq(current, &self.token) {
                    map.remove(&self.id);
                }
            }
        }
    }
}

/// Generates a 128-bit unpredictable lowercase hexadecimal session identifier (32 hex chars)
/// without `unsafe` code (`docs/DAEMON.md` §5.1).
///
/// On Unix, reads 16 bytes from `/dev/urandom`. On non-Unix platforms (or if `/dev/urandom`
/// is unavailable), mixes OS-seeded `RandomState` hashes, wall/monotonic timestamps, process/
/// thread IDs, and an atomic counter through SHA-256.
#[must_use]
pub fn generate_session_id() -> String {
    let mut bytes = [0u8; 16];
    if !fill_os_random(&mut bytes) {
        fill_fallback_random(&mut bytes);
    }
    let mut hex = String::with_capacity(32);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

#[cfg(unix)]
fn fill_os_random(out: &mut [u8; 16]) -> bool {
    use std::io::Read as _;
    let Ok(mut f) = std::fs::File::open("/dev/urandom") else {
        return false;
    };
    f.read_exact(out).is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_out: &mut [u8; 16]) -> bool {
    false
}

fn fill_fallback_random(out: &mut [u8; 16]) {
    let mut hasher = Sha256::new();
    let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    hasher.update(seq.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let now_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    hasher.update(now_nanos.to_le_bytes());
    let instant_bits = format!("{:?}{:?}", Instant::now(), std::thread::current().id());
    hasher.update(instant_bits.as_bytes());
    for i in 0u64..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u64(seq);
        hasher.update(h.finish().to_le_bytes());
    }
    let digest = hasher.finalize();
    for (dst, src) in out.iter_mut().zip(digest.iter()) {
        *dst = *src;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::io::Cursor;

    #[test]
    fn request_id_preserves_int_vs_string_type() {
        let int_msg = RpcMessage::parse(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).unwrap();
        let str_msg = RpcMessage::parse(r#"{"jsonrpc":"2.0","id":"1","method":"ping"}"#).unwrap();

        let RpcMessage::Request(r_int) = &int_msg else {
            panic!("expected request");
        };
        let RpcMessage::Request(r_str) = &str_msg else {
            panic!("expected request");
        };
        assert_eq!(r_int.id, RequestId::Int(1));
        assert_eq!(r_str.id, RequestId::Str("1".into()));
        assert_ne!(r_int.id, r_str.id);
        assert_eq!(int_msg.to_json().get("id"), Some(&JsonValue::int(1)));
        assert_eq!(str_msg.to_json().get("id"), Some(&JsonValue::str("1")));

        // Float IDs are rejected.
        assert!(RpcMessage::parse(r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#).is_err());
    }

    #[test]
    fn batch_parsing_enforces_bounds() {
        assert!(RpcMessage::parse("[]").is_err());
        let ok_batch = format!(
            "[{}]",
            vec![r#"{"jsonrpc":"2.0","method":"n"}"#; MAX_BATCH_LEN].join(",")
        );
        let parsed = RpcMessage::parse(&ok_batch).unwrap();
        assert!(matches!(parsed, RpcMessage::Batch(items) if items.len() == MAX_BATCH_LEN));

        let too_big = format!(
            "[{}]",
            vec![r#"{"jsonrpc":"2.0","method":"n"}"#; MAX_BATCH_LEN + 1].join(",")
        );
        assert!(matches!(
            RpcMessage::parse(&too_big),
            Err(RpcError::InvalidRequest(_))
        ));
    }

    #[test]
    fn content_length_framing_ignores_content_type_and_enforces_cap() {
        let msg = RpcMessage::Response(RpcResponse::ok(
            RequestId::Str("req-42".into()),
            JsonValue::object([("ok", JsonValue::Bool(true))]),
        ));
        let json = msg.to_json().to_json();
        let wire = format!(
            "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
            json.len(),
            json
        );
        let mut cursor = Cursor::new(wire.as_bytes());
        let decoded = read_content_length_message(&mut cursor, MAX_FRAME_BYTES)
            .unwrap()
            .unwrap();
        assert_eq!(decoded, msg);
        assert!(
            read_content_length_message(&mut cursor, MAX_FRAME_BYTES)
                .unwrap()
                .is_none()
        );

        // Enforce max_frame_bytes cap.
        let mut cursor_small = Cursor::new(wire.as_bytes());
        assert!(matches!(
            read_content_length_frame(&mut cursor_small, 4),
            Err(RpcError::FrameTooLarge { .. })
        ));

        // Round-trip writer -> reader.
        let mut buf = Vec::new();
        write_content_length_message(&mut buf, &msg).unwrap();
        let mut reader = Cursor::new(buf);
        assert_eq!(
            read_content_length_message(&mut reader, MAX_FRAME_BYTES)
                .unwrap()
                .unwrap(),
            msg
        );
    }

    #[test]
    fn ndjson_framing_is_single_line_and_bounded() {
        let msg = RpcMessage::Notification(RpcNotification {
            method: "log".to_owned(),
            params: Some(JsonValue::object([(
                "text",
                JsonValue::str("line1\nline2\rline3"),
            )])),
        });
        let mut wire = Vec::new();
        write_ndjson_message(&mut wire, &msg).unwrap();
        let wire_str = std::str::from_utf8(&wire).unwrap();
        assert_eq!(wire_str.matches('\n').count(), 1);
        assert!(!wire_str.trim_end_matches('\n').contains('\r'));

        let mut reader = Cursor::new(&wire);
        assert_eq!(
            read_ndjson_message(&mut reader, MAX_FRAME_BYTES)
                .unwrap()
                .unwrap(),
            msg
        );
        assert!(
            read_ndjson_message(&mut reader, MAX_FRAME_BYTES)
                .unwrap()
                .is_none()
        );

        // Enforce max_frame_bytes on NDJSON.
        let mut oversized = vec![b'a'; 128];
        oversized.push(b'\n');
        let mut r = Cursor::new(oversized);
        assert!(matches!(
            read_ndjson_line(&mut r, 64),
            Err(RpcError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn cancel_registry_tracks_and_cleans_up_tokens() {
        let reg = CancelRegistry::new();
        let g1 = reg.register(RequestId::Int(7));
        let g2 = reg.register(RequestId::Str("7".into()));
        assert_eq!(reg.active_count(), 2);

        let t1 = g1.token();
        assert!(!g1.is_cancelled());
        assert!(reg.cancel(&RequestId::Int(7)));
        assert!(t1.load(Ordering::SeqCst));
        assert!(g1.is_cancelled());
        // String "7" is distinct from integer 7.
        assert!(!g2.is_cancelled());

        drop(g1);
        assert_eq!(reg.active_count(), 1);
        assert!(!reg.cancel(&RequestId::Int(7)));

        let g3 = reg.register(RequestId::Int(9));
        assert!(!g2.is_cancelled());
        assert!(!g3.is_cancelled());
        reg.cancel_all();
        assert!(g2.is_cancelled());
        assert!(g3.is_cancelled());

        drop(g2);
        drop(g3);
        assert_eq!(reg.active_count(), 0);
    }

    #[test]
    fn session_ids_are_128_bit_hex_and_unique() {
        let mut seen = HashSet::new();
        for _ in 0..64 {
            let id = generate_session_id();
            assert_eq!(id.len(), 32);
            assert!(id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
            assert!(seen.insert(id));
        }
    }

    struct InterruptedChunkReader {
        chunks: Vec<Result<Vec<u8>, io::ErrorKind>>,
        idx: usize,
        offset: usize,
    }

    impl io::Read for InterruptedChunkReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let avail = self.fill_buf()?;
            let n = avail.len().min(buf.len());
            buf[..n].copy_from_slice(&avail[..n]);
            self.consume(n);
            Ok(n)
        }
    }

    impl BufRead for InterruptedChunkReader {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            while self.idx < self.chunks.len() {
                match &self.chunks[self.idx] {
                    Err(kind) => {
                        let k = *kind;
                        self.idx += 1;
                        return Err(io::Error::new(k, "simulated interrupt"));
                    }
                    Ok(bytes) => {
                        if self.offset < bytes.len() {
                            return Ok(&bytes[self.offset..]);
                        }
                        self.idx += 1;
                        self.offset = 0;
                    }
                }
            }
            Ok(&[])
        }

        fn consume(&mut self, amt: usize) {
            self.offset += amt;
        }
    }

    #[test]
    fn framing_handles_eintr_crlf_at_exact_limit_and_truncated_content_length() {
        // 1. Exact max_bytes followed by CRLF split across chunks + EINTR in between.
        let mut r = InterruptedChunkReader {
            chunks: vec![
                Err(io::ErrorKind::Interrupted),
                Ok(b"abcd\r".to_vec()),
                Err(io::ErrorKind::Interrupted),
                Ok(b"\n".to_vec()),
            ],
            idx: 0,
            offset: 0,
        };
        let line = read_ndjson_line(&mut r, 4).unwrap().unwrap();
        assert_eq!(line, "abcd");

        // 2. Exact max_bytes followed by single-chunk CRLF.
        let mut r2 = Cursor::new(b"abcd\r\n");
        assert_eq!(read_ndjson_line(&mut r2, 4).unwrap().unwrap(), "abcd");

        // 3. max_bytes + trailing '\r' followed by EOF (no '\n') exceeds max_bytes.
        let mut r3 = Cursor::new(b"abcd\r");
        assert!(matches!(
            read_ndjson_line(&mut r3, 4),
            Err(RpcError::FrameTooLarge { len: 5, max: 4 })
        ));

        // 4. Truncated Content-Length body fails cleanly with UnexpectedEof without allocating 16 MiB.
        let wire = format!("Content-Length: {MAX_FRAME_BYTES}\r\n\r\n{{");
        let mut r4 = Cursor::new(wire.as_bytes());
        let err = read_content_length_frame(&mut r4, MAX_FRAME_BYTES).unwrap_err();
        assert!(
            matches!(err, RpcError::Io(ref e) if e.kind() == io::ErrorKind::UnexpectedEof),
            "expected UnexpectedEof, got {err:?}"
        );
    }
}
