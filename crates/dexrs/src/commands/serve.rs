//! `dexrs serve`: shared multi-project daemon (`docs/DAEMON.md` §6).
//!
//! Hosts one shared [`Arc<ProjectManager>`] across separate, unambiguous listeners:
//! - `--lsp-socket <path>`: Unix domain socket serving isolated `LspSession`s (`Content-Length`
//!   framing).
//! - `--mcp-socket <path>`: Unix domain socket serving isolated `McpSession`s (NDJSON framing).
//! - `--http <addr>`: Loopback Streamable HTTP MCP `2025-03-26` server.
//!
//! Each accepted Unix socket connection runs in its own tracked session thread (bounded by
//! `MAX_UNIX_SESSIONS`); a client sending `shutdown`/`exit` or closing its socket terminates
//! only that connection, never the daemon. Shutting down the daemon closes all active session
//! sockets and joins all session threads before releasing sockets and project resources.

use std::io::{self, Write as _};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use dexrs_server::ProjectManager;
use dexrs_server::mcp::{HttpServerHandle, McpOptions, start_http};

use crate::cli::ServeCliOptions;
use crate::commands::server_hooks::build_manager;
use crate::{Error, Result};

/// Running shared daemon handle returned by [`start_daemon`].
///
/// Exposes the shared [`ProjectManager`] and bound listener endpoints (including ephemeral
/// HTTP ports such as `127.0.0.1:0`), and shuts down listeners and active client sessions
/// cleanly on [`join`](Self::join) or [`Drop`].
pub struct ServeHandle {
    manager: Arc<ProjectManager>,
    shutdown: Arc<AtomicBool>,
    shutdown_signal: Arc<(Mutex<bool>, Condvar)>,
    lsp_socket: Option<PathBuf>,
    mcp_socket: Option<PathBuf>,
    http: Option<HttpServerHandle>,
    accept_threads: Vec<JoinHandle<()>>,
    #[cfg(unix)]
    sessions: Arc<unix_impl::SessionRegistry>,
    cleaned_sockets: bool,
}

impl std::fmt::Debug for ServeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServeHandle")
            .field("lsp_socket", &self.lsp_socket)
            .field("mcp_socket", &self.mcp_socket)
            .field("http_addr", &self.http_addr())
            .finish_non_exhaustive()
    }
}

impl ServeHandle {
    /// Returns the shared [`ProjectManager`] owned by this daemon.
    #[must_use]
    pub const fn manager(&self) -> &Arc<ProjectManager> {
        &self.manager
    }

    /// Returns the bound LSP Unix socket path, if enabled.
    #[must_use]
    pub fn lsp_socket(&self) -> Option<&Path> {
        self.lsp_socket.as_deref()
    }

    /// Returns the bound MCP Unix socket path, if enabled.
    #[must_use]
    pub fn mcp_socket(&self) -> Option<&Path> {
        self.mcp_socket.as_deref()
    }

    /// Returns the actual bound Streamable HTTP [`SocketAddr`], if enabled.
    #[must_use]
    pub fn http_addr(&self) -> Option<SocketAddr> {
        self.http.as_ref().map(HttpServerHandle::local_addr)
    }

    /// Signals all daemon listeners and active Unix socket sessions to stop.
    pub fn shutdown(&self) {
        if !self.shutdown.swap(true, Ordering::SeqCst) {
            #[cfg(unix)]
            {
                use std::os::unix::net::UnixStream;
                self.sessions.shutdown_all();
                if let Some(path) = &self.lsp_socket {
                    let _ = UnixStream::connect(path);
                }
                if let Some(path) = &self.mcp_socket {
                    let _ = UnixStream::connect(path);
                }
            }
            if let Some(http) = &self.http {
                http.shutdown();
            }
            let (lock, cv) = &*self.shutdown_signal;
            if let Ok(mut done) = lock.lock() {
                *done = true;
                cv.notify_all();
            }
        }
    }

    /// Blocks until the daemon listeners exit (used by [`run`]).
    pub fn wait(mut self) {
        if !self.accept_threads.is_empty() {
            for handle in self.accept_threads.drain(..) {
                let _ = handle.join();
            }
        } else if self.http.is_some() {
            let (lock, cv) = &*self.shutdown_signal;
            if let Ok(mut done) = lock.lock() {
                while !*done
                    && !self.shutdown.load(Ordering::SeqCst)
                    && Arc::strong_count(&self.manager) > 1
                {
                    match cv.wait_timeout(done, Duration::from_millis(50)) {
                        Ok((guard, _)) => done = guard,
                        Err(_) => break,
                    }
                }
            }
        }
        self.finish_shutdown();
    }

    /// Shuts down all listeners and active client sessions, waits for all threads to exit, and
    /// removes bound socket files.
    pub fn join(mut self) {
        self.finish_shutdown();
    }

    fn finish_shutdown(&mut self) {
        self.shutdown();
        for handle in self.accept_threads.drain(..) {
            let _ = handle.join();
        }
        #[cfg(unix)]
        self.sessions.join_all();
        if let Some(http) = self.http.take() {
            http.join();
        }
        self.cleanup_sockets();
    }

    fn cleanup_sockets(&mut self) {
        if self.cleaned_sockets {
            return;
        }
        self.cleaned_sockets = true;
        #[cfg(unix)]
        {
            if let Some(path) = &self.lsp_socket {
                let _ = std::fs::remove_file(path);
            }
            if let Some(path) = &self.mcp_socket {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

impl Drop for ServeHandle {
    fn drop(&mut self) {
        self.finish_shutdown();
    }
}

/// Starts the shared multi-project daemon in background listener threads and returns a
/// [`ServeHandle`] for inspection and cooperative shutdown.
///
/// If none of `--lsp-socket`, `--mcp-socket`, or `--http` are specified on Unix, binds both
/// default sockets (`lsp.sock` and `mcp.sock`) inside a `0700` runtime directory
/// (`$XDG_RUNTIME_DIR/dexrs/` when set, else `<cache_root>/run/`).
///
/// # Errors
///
/// Initializing the cache or framework failed, a socket parent directory is not a private
/// `0700` directory, a socket path is already in use by another daemon or is not a socket,
/// binding any listener failed, or Unix sockets were requested on a non-Unix platform.
pub fn start_daemon(opts: &ServeCliOptions) -> Result<ServeHandle> {
    #[cfg(not(unix))]
    {
        if opts.lsp_socket.is_some() || opts.mcp_socket.is_some() {
            return Err(Error::Usage(
                "Unix domain sockets (--lsp-socket / --mcp-socket) are only supported on Unix"
                    .to_owned(),
            ));
        }
        if opts.http.is_none() {
            return Err(Error::Usage(
                "serve needs at least one listener (--http <addr>) on this platform".to_owned(),
            ));
        }
    }

    let manager = build_manager(
        opts.cache_dir.as_deref(),
        opts.jdk.clone(),
        opts.max_projects,
        !opts.allow_remote,
    )?;

    #[cfg(unix)]
    let (lsp_socket, mcp_socket) = resolve_socket_paths(opts, manager.cache().root());

    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_signal = Arc::new((Mutex::new(false), Condvar::new()));
    #[cfg(unix)]
    let sessions = Arc::new(unix_impl::SessionRegistry::new());

    // Construct the handle early so any partial startup error automatically shuts down and
    // cleans up already-bound listeners via Drop.
    let mut handle = ServeHandle {
        manager: Arc::clone(&manager),
        shutdown: Arc::clone(&shutdown),
        shutdown_signal,
        lsp_socket: None,
        mcp_socket: None,
        http: None,
        accept_threads: Vec::new(),
        #[cfg(unix)]
        sessions: Arc::clone(&sessions),
        cleaned_sockets: false,
    };

    #[cfg(unix)]
    {
        if let Some(path) = lsp_socket {
            let listener = unix_impl::bind_unix_socket(&path)?;
            handle.lsp_socket = Some(path);
            let thread = unix_impl::spawn_lsp_accept_loop(
                listener,
                Arc::clone(&manager),
                Arc::clone(&shutdown),
                Arc::clone(&sessions),
            )?;
            handle.accept_threads.push(thread);
        }

        if let Some(path) = mcp_socket {
            let listener = unix_impl::bind_unix_socket(&path)?;
            handle.mcp_socket = Some(path);
            let thread = unix_impl::spawn_mcp_accept_loop(
                listener,
                Arc::clone(&manager),
                Arc::clone(&shutdown),
                Arc::clone(&sessions),
            )?;
            handle.accept_threads.push(thread);
        }
    }

    if let Some(addr) = opts.http {
        let mcp_opts = McpOptions {
            allow_remote: opts.allow_remote,
            auth_token: opts.auth_token.clone(),
            ..McpOptions::default()
        };
        let http_handle =
            start_http(manager, addr, mcp_opts).map_err(|e| Error::Server(e.to_string()))?;
        handle.http = Some(http_handle);
    }

    Ok(handle)
}

/// Runs `dexrs serve`, logging bound endpoints to standard error and blocking until listeners
/// stop.
///
/// # Errors
///
/// See [`start_daemon`].
pub fn run(opts: &ServeCliOptions) -> Result<()> {
    let handle = start_daemon(opts)?;
    let mut stderr = io::stderr().lock();
    let _ = write!(stderr, "dexrs serve: listening");
    if let Some(lsp) = handle.lsp_socket() {
        let _ = write!(stderr, " lsp={}", lsp.display());
    }
    if let Some(mcp) = handle.mcp_socket() {
        let _ = write!(stderr, " mcp={}", mcp.display());
    }
    if let Some(http) = handle.http_addr() {
        let _ = write!(stderr, " http=http://{http}/mcp");
    }
    let _ = writeln!(stderr);
    drop(stderr);

    handle.wait();
    Ok(())
}

/// Resolves the LSP and MCP Unix socket paths, applying the default `$XDG_RUNTIME_DIR/dexrs/`
/// pair on Unix when no listener flags were explicitly provided.
#[cfg(unix)]
fn resolve_socket_paths(
    opts: &ServeCliOptions,
    cache_root: &Path,
) -> (Option<PathBuf>, Option<PathBuf>) {
    if opts.lsp_socket.is_some() || opts.mcp_socket.is_some() || opts.http.is_some() {
        return (opts.lsp_socket.clone(), opts.mcp_socket.clone());
    }

    let dir = default_runtime_dir(cache_root);
    (Some(dir.join("lsp.sock")), Some(dir.join("mcp.sock")))
}

#[cfg(unix)]
fn default_runtime_dir(cache_root: &Path) -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("dexrs");
        }
    }
    cache_root.join("run")
}

#[cfg(unix)]
mod unix_impl {
    use std::fs::{self, DirBuilder, Permissions};
    use std::io;
    use std::net::Shutdown;
    use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, PermissionsExt as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use dexrs_server::ProjectManager;
    use dexrs_server::lsp::{LspOptions, serve_stream as serve_lsp_stream};
    use dexrs_server::mcp::{McpOptions, serve_stream as serve_mcp_stream};

    use crate::{Error, Result};

    /// Maximum concurrent Unix socket client sessions served by one daemon.
    const MAX_UNIX_SESSIONS: usize = 64;

    /// Sleep duration when a non-blocking Unix listener has no pending connection.
    const ACCEPT_WOULDBLOCK_SLEEP: Duration = Duration::from_millis(20);

    /// Backoff sleep duration after a transient accept error (e.g. `EMFILE`).
    const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(10);

    struct ActiveSession {
        id: u64,
        stream: Option<UnixStream>,
        handle: JoinHandle<()>,
    }

    #[derive(Default)]
    struct SessionRegistryState {
        shutting_down: bool,
        sessions: Vec<ActiveSession>,
    }

    pub(super) struct SessionRegistry {
        next_id: AtomicU64,
        active_count: Arc<AtomicUsize>,
        state: Mutex<SessionRegistryState>,
    }

    impl SessionRegistry {
        pub(super) fn new() -> Self {
            Self {
                next_id: AtomicU64::new(1),
                active_count: Arc::new(AtomicUsize::new(0)),
                state: Mutex::new(SessionRegistryState::default()),
            }
        }

        fn try_acquire(self: &Arc<Self>) -> Option<SessionGuard> {
            let prev = self.active_count.fetch_add(1, Ordering::AcqRel);
            if prev >= MAX_UNIX_SESSIONS {
                self.active_count.fetch_sub(1, Ordering::AcqRel);
                return None;
            }
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            Some(SessionGuard {
                id,
                finished: Arc::new(AtomicBool::new(false)),
                registry: Arc::clone(self),
            })
        }

        fn prune_finished(&self) {
            let finished: Vec<ActiveSession> = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                let existing = std::mem::take(&mut state.sessions);
                let mut finished = Vec::new();
                for session in existing {
                    if session.handle.is_finished() {
                        finished.push(session);
                    } else {
                        state.sessions.push(session);
                    }
                }
                finished
            };
            for session in finished {
                let _ = session.handle.join();
            }
        }

        fn register(
            &self,
            id: u64,
            stream: UnixStream,
            finished: &AtomicBool,
            handle: JoinHandle<()>,
        ) {
            if let Ok(mut state) = self.state.lock() {
                if state.shutting_down {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                let tracked_stream = if finished.load(Ordering::Acquire) || handle.is_finished() {
                    drop(stream);
                    None
                } else {
                    Some(stream)
                };
                state.sessions.push(ActiveSession {
                    id,
                    stream: tracked_stream,
                    handle,
                });
            } else {
                let _ = stream.shutdown(Shutdown::Both);
                let _ = handle.join();
            }
        }

        pub(super) fn shutdown_all(&self) {
            if let Ok(mut state) = self.state.lock() {
                state.shutting_down = true;
                for session in &state.sessions {
                    if let Some(stream) = &session.stream {
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                }
            }
        }

        pub(super) fn join_all(&self) {
            let sessions = {
                let Ok(mut state) = self.state.lock() else {
                    return;
                };
                state.shutting_down = true;
                for session in &state.sessions {
                    if let Some(stream) = &session.stream {
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                }
                std::mem::take(&mut state.sessions)
            };
            for session in sessions {
                let _ = session.handle.join();
            }
        }
    }

    /// RAII guard decrementing active session concurrency and releasing the registry's duplicate
    /// stream handle as soon as a session finishes.
    struct SessionGuard {
        id: u64,
        finished: Arc<AtomicBool>,
        registry: Arc<SessionRegistry>,
    }

    impl Drop for SessionGuard {
        fn drop(&mut self) {
            self.finished.store(true, Ordering::Release);
            self.registry.active_count.fetch_sub(1, Ordering::AcqRel);
            if let Ok(mut state) = self.registry.state.lock() {
                for session in &mut state.sessions {
                    if session.id == self.id {
                        session.stream = None;
                        break;
                    }
                }
            }
        }
    }

    /// Shuts down the client socket when a session thread exits so the peer immediately sees EOF
    /// even if the registry still holds a handle until the next accept prune.
    struct EofGuard(UnixStream);

    impl Drop for EofGuard {
        fn drop(&mut self) {
            let _ = self.0.shutdown(Shutdown::Both);
        }
    }

    /// Ensures the socket parent directory is a real private `0700` directory (creating missing
    /// directories with mode `0700` without modifying pre-existing directories), probes any
    /// existing socket before unlinking stale ones, binds `path`, restricts socket permissions to
    /// `0600`, and enables non-blocking accept.
    pub(super) fn bind_unix_socket(path: &Path) -> Result<UnixListener> {
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };

        ensure_private_parent_dir(parent)?;

        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if !meta.file_type().is_socket() {
                    return Err(Error::Server(format!(
                        "{} already exists and is not a Unix domain socket",
                        path.display()
                    )));
                }
                match UnixStream::connect(path) {
                    Ok(_) => {
                        return Err(Error::Server(format!(
                            "socket {} is already active",
                            path.display()
                        )));
                    }
                    Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                        match fs::remove_file(path) {
                            Ok(()) => {}
                            Err(rm_err) if rm_err.kind() == io::ErrorKind::NotFound => {}
                            Err(rm_err) => {
                                return Err(Error::Server(format!(
                                    "cannot remove stale socket {}: {rm_err}",
                                    path.display()
                                )));
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => {
                        return Err(Error::Server(format!(
                            "cannot probe existing socket {}: {e}",
                            path.display()
                        )));
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(Error::Server(format!(
                    "cannot inspect socket path {}: {e}",
                    path.display()
                )));
            }
        }

        let listener = UnixListener::bind(path).map_err(|e| {
            Error::Server(format!("cannot bind Unix socket {}: {e}", path.display()))
        })?;
        fs::set_permissions(path, Permissions::from_mode(0o600)).map_err(|e| {
            let _ = fs::remove_file(path);
            Error::Server(format!(
                "cannot set 0600 permissions on socket {}: {e}",
                path.display()
            ))
        })?;
        listener.set_nonblocking(true).map_err(|e| {
            let _ = fs::remove_file(path);
            Error::Server(format!(
                "cannot set non-blocking mode on socket {}: {e}",
                path.display()
            ))
        })?;
        Ok(listener)
    }

    fn ensure_private_parent_dir(parent: &Path) -> Result<()> {
        match fs::symlink_metadata(parent) {
            Ok(meta) => validate_private_dir_meta(parent, &meta),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut builder = DirBuilder::new();
                builder.mode(0o700).recursive(true);
                builder.create(parent).map_err(|create_err| {
                    Error::Server(format!(
                        "cannot create socket directory {}: {create_err}",
                        parent.display()
                    ))
                })?;
                let meta = fs::symlink_metadata(parent).map_err(|meta_err| {
                    Error::Server(format!(
                        "cannot inspect created socket directory {}: {meta_err}",
                        parent.display()
                    ))
                })?;
                validate_private_dir_meta(parent, &meta)
            }
            Err(e) => Err(Error::Server(format!(
                "cannot inspect socket directory {}: {e}",
                parent.display()
            ))),
        }
    }

    fn validate_private_dir_meta(parent: &Path, meta: &fs::Metadata) -> Result<()> {
        if meta.file_type().is_symlink() {
            return Err(Error::Server(format!(
                "refusing to bind socket in symlinked directory {}: place the socket inside a \
                 private 0700 directory",
                parent.display()
            )));
        }
        if !meta.file_type().is_dir() {
            return Err(Error::Server(format!(
                "socket parent {} is not a directory",
                parent.display()
            )));
        }
        let mode = meta.permissions().mode() & 0o777;
        if (mode & 0o077) != 0 {
            return Err(Error::Server(format!(
                "refusing to bind socket in directory {} with permissions {mode:04o}: place the \
                 socket inside a private 0700 directory",
                parent.display()
            )));
        }
        Ok(())
    }

    pub(super) fn spawn_lsp_accept_loop(
        listener: UnixListener,
        manager: Arc<ProjectManager>,
        shutdown: Arc<AtomicBool>,
        sessions: Arc<SessionRegistry>,
    ) -> Result<JoinHandle<()>> {
        spawn_unix_accept_loop(
            listener,
            manager,
            shutdown,
            sessions,
            "dexrs-serve-lsp",
            "dexrs-lsp-session",
            "LSP",
            |mgr, reader, writer| {
                let _ = serve_lsp_stream(mgr, LspOptions::default(), reader, writer);
            },
        )
    }

    pub(super) fn spawn_mcp_accept_loop(
        listener: UnixListener,
        manager: Arc<ProjectManager>,
        shutdown: Arc<AtomicBool>,
        sessions: Arc<SessionRegistry>,
    ) -> Result<JoinHandle<()>> {
        spawn_unix_accept_loop(
            listener,
            manager,
            shutdown,
            sessions,
            "dexrs-serve-mcp",
            "dexrs-mcp-session",
            "MCP",
            |mgr, reader, writer| {
                let _ = serve_mcp_stream(mgr, McpOptions::default(), reader, writer);
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_unix_accept_loop(
        listener: UnixListener,
        manager: Arc<ProjectManager>,
        shutdown: Arc<AtomicBool>,
        sessions: Arc<SessionRegistry>,
        accept_thread_name: &'static str,
        session_thread_name: &'static str,
        label: &'static str,
        serve_fn: fn(Arc<ProjectManager>, UnixStream, UnixStream),
    ) -> Result<JoinHandle<()>> {
        thread::Builder::new()
            .name(accept_thread_name.to_owned())
            .spawn(move || {
                loop {
                    if shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    let stream = match listener.accept() {
                        Ok((stream, _addr)) => stream,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(ACCEPT_WOULDBLOCK_SLEEP);
                            continue;
                        }
                        Err(_) => {
                            if shutdown.load(Ordering::SeqCst) {
                                break;
                            }
                            thread::sleep(ACCEPT_ERROR_BACKOFF);
                            continue;
                        }
                    };

                    if shutdown.load(Ordering::SeqCst) {
                        let _ = stream.shutdown(Shutdown::Both);
                        drop(stream);
                        break;
                    }

                    sessions.prune_finished();

                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }

                    let Some(guard) = sessions.try_acquire() else {
                        let _ = stream.shutdown(Shutdown::Both);
                        drop(stream);
                        continue;
                    };

                    let Ok(writer) = stream.try_clone() else {
                        continue;
                    };
                    let Ok(control) = stream.try_clone() else {
                        continue;
                    };
                    let Ok(eof_stream) = stream.try_clone() else {
                        continue;
                    };

                    let session_id = guard.id;
                    let finished = Arc::clone(&guard.finished);
                    let session_mgr = Arc::clone(&manager);
                    match thread::Builder::new()
                        .name(session_thread_name.to_owned())
                        .spawn(move || {
                            let _guard = guard;
                            let _eof = EofGuard(eof_stream);
                            serve_fn(session_mgr, stream, writer);
                        }) {
                        Ok(handle) => sessions.register(session_id, control, &finished, handle),
                        Err(_) => {
                            let _ = control.shutdown(Shutdown::Both);
                        }
                    }
                }
            })
            .map_err(|e| Error::Server(format!("cannot spawn {label} accept thread: {e}")))
    }
}
