//! Spec-compliant Language Server Protocol 3.17 server (`docs/DAEMON.md` §4).
//!
//! Serves LSP 3.17 over `Content-Length`-framed stdio, Unix sockets (`dexrs serve`), or
//! arbitrary in-memory streams (`serve_stream`) on top of the shared multi-project
//! [`ProjectManager`] engine without ever importing `crate::mcp` or calling
//! `std::process::exit`.

mod custom;
mod handlers;
mod protocol;
mod session;

use std::fmt;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::time::Duration;

use crate::project::{ProjectManager, ProjectSpec};
use crate::rpc::RpcError;

/// Default maximum reference locations returned by `textDocument/references`.
pub const DEFAULT_MAX_REFERENCE_RESULTS: usize = 250;

/// Default maximum cold (uncached) compilation units decompiled during a single bounded
/// navigation request such as `textDocument/references`.
pub const DEFAULT_MAX_COLD_UNITS_PER_REQUEST: usize = 32;

/// Default wall-clock budget in milliseconds for bounded multi-unit requests.
pub const DEFAULT_MAX_REQUEST_MS: u64 = 1500;

/// Default number of query worker threads per LSP session.
pub const DEFAULT_WORKER_THREADS: usize = 4;

/// Default background poll interval for detecting external `.dexrs-project.json` sidecar edits.
pub const DEFAULT_SIDECAR_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Configuration options for an LSP 3.17 session (`docs/DAEMON.md` §4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspOptions {
    /// Optional project specification attached automatically when `initialize` runs.
    pub initial_spec: Option<ProjectSpec>,
    /// Maximum reference locations returned by `textDocument/references` (default `250`).
    pub max_reference_results: usize,
    /// Maximum cold compilation units decompiled per bounded request (default `32`).
    pub max_cold_units_per_request: usize,
    /// Wall-clock time budget in milliseconds for bounded multi-unit requests (default `1500`).
    pub max_request_ms: u64,
    /// Bounded worker thread pool size for concurrent query dispatch (default `4`).
    pub worker_threads: usize,
    /// Background poll interval for detecting external `.dexrs-project.json` edits (default `1s`).
    /// Set to [`Duration::ZERO`] to disable background sidecar polling.
    pub sidecar_poll_interval: Duration,
    /// Eagerly export every planned class/file into the project's `src/` cache directory in the
    /// background as soon as a project opens (enabling direct filesystem navigation and instant
    /// editor picker previews).
    pub export_all: bool,
}

impl Default for LspOptions {
    fn default() -> Self {
        Self {
            initial_spec: None,
            max_reference_results: DEFAULT_MAX_REFERENCE_RESULTS,
            max_cold_units_per_request: DEFAULT_MAX_COLD_UNITS_PER_REQUEST,
            max_request_ms: DEFAULT_MAX_REQUEST_MS,
            worker_threads: DEFAULT_WORKER_THREADS,
            sidecar_poll_interval: DEFAULT_SIDECAR_POLL_INTERVAL,
            export_all: false,
        }
    }
}

/// Fatal transport or protocol framing error returned by [`serve_stdio`] or [`serve_stream`].
#[derive(Debug)]
#[non_exhaustive]
pub enum LspError {
    /// Underlying stream I/O failure.
    Io(io::Error),
    /// Unrecoverable JSON-RPC framing failure (such as an oversized frame or malformed header).
    Rpc(RpcError),
}

impl fmt::Display for LspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "LSP I/O error: {e}"),
            Self::Rpc(e) => write!(f, "LSP RPC error: {e}"),
        }
    }
}

impl std::error::Error for LspError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Rpc(e) => Some(e),
        }
    }
}

impl From<io::Error> for LspError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<RpcError> for LspError {
    fn from(value: RpcError) -> Self {
        Self::Rpc(value)
    }
}

/// Runs one LSP 3.17 session over process `stdin` and `stdout`.
///
/// Returns exit code `0` if `shutdown` preceded `exit` (or EOF), or `1` otherwise.
/// Never calls `std::process::exit`.
pub fn serve_stdio(manager: Arc<ProjectManager>, opts: LspOptions) -> Result<i32, LspError> {
    serve_stream(manager, opts, io::stdin(), io::stdout())
}

/// Runs one isolated LSP 3.17 session over arbitrary `(reader, writer)` byte streams.
///
/// Used by stdio, Unix socket sessions in `dexrs serve`, and deterministic in-memory
/// integration tests. Closing `reader` or receiving `exit` terminates only this session and
/// never calls `std::process::exit`.
///
/// Returns exit code `0` if `shutdown` preceded `exit` (or EOF), or `1` otherwise.
pub fn serve_stream<R: Read + Send, W: Write + Send>(
    manager: Arc<ProjectManager>,
    opts: LspOptions,
    reader: R,
    writer: W,
) -> Result<i32, LspError> {
    session::run_session(manager, opts, reader, writer)
}
