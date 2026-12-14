//! Plugin and JVM-helper bridge for `dexrs-server` (`docs/DAEMON.md` §3.2).
//!
//! Wires [`crate::plugins::compiled`] and [`crate::jdkhelper::start_for_run`] into
//! [`dexrs_server::HookFactory`] / [`dexrs_server::HookSession`] at the CLI layer while keeping
//! `dexrs-server` itself strictly plugin-neutral.

use std::path::Path;
use std::sync::Arc;

use dexrs_plugin::{Hooks, JdkOracle, PluginOptions};
use dexrs_server::{DiskCache, HookFactory, HookSession, ProjectManager, default_cache_root};
use sha2::{Digest, Sha256};

use crate::jdkhelper::{HELPER_VERSION, JdkChoice, JdkHelper, start_for_run, stderr_log};
use crate::{Error, Result};

/// Owned plugin hooks and optional [`JdkHelper`] process for one open `dexrs-server` project.
pub struct CliHookSession {
    base_hooks: Hooks<'static>,
    helper: Option<JdkHelper>,
    identity: Vec<u8>,
}

impl std::fmt::Debug for CliHookSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliHookSession")
            .field("plugins", &self.base_hooks.plugins)
            .field("has_jdk_helper", &self.helper.is_some())
            .finish_non_exhaustive()
    }
}

impl HookSession for CliHookSession {
    fn hooks(&self) -> Hooks<'_> {
        let mut h = self.base_hooks.clone();
        h.jdk = self.helper.as_ref().map(|jdk| jdk as &dyn JdkOracle);
        h
    }

    fn identity_bytes(&self) -> Vec<u8> {
        self.identity.clone()
    }
}

/// Maximum distinct `min_sdk` Protocol v2 JVM helper sessions cached by [`CliEvalService`].
#[cfg(feature = "vm")]
const MAX_CACHED_JDK_SESSIONS: usize = 4;

/// Sandbox evaluation service bridging `dexrs-vm`, a per-`min_sdk` cache of lazily-started
/// Protocol v2 [`JdkHelper`] sessions, and a zero-`unsafe` bounded background persistent session
/// worker pool into `dexrs-server` (`docs/VM.md` §3).
#[cfg(feature = "vm")]
#[derive(Debug)]
pub struct CliEvalService {
    jdk: JdkChoice,
    sessions: std::sync::Mutex<
        std::collections::BTreeMap<u32, Arc<crate::commands::eval::LazyJdkSession>>,
    >,
    eval_pool: crate::commands::eval::EvalSessionPool,
}

#[cfg(feature = "vm")]
impl CliEvalService {
    /// Creates an evaluation service respecting `jdk` (`--jdk` / `--no-jdk-helper`).
    ///
    /// No JVM helper process is spawned until an evaluation requests `use_jdk_helper` and
    /// invokes a stateful Protocol v2 JDK member.
    #[must_use]
    pub fn new(jdk: JdkChoice) -> Self {
        let eval_pool = crate::commands::eval::EvalSessionPool::new(jdk.clone());
        Self {
            jdk,
            sessions: std::sync::Mutex::new(std::collections::BTreeMap::new()),
            eval_pool,
        }
    }

    fn session_for_min_sdk(&self, min_sdk: u32) -> Arc<crate::commands::eval::LazyJdkSession> {
        let mut map = self
            .sessions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = map.get(&min_sdk) {
            return Arc::clone(existing);
        }
        while map.len() >= MAX_CACHED_JDK_SESSIONS {
            let _ = map.pop_first();
        }
        let api = crate::jdkhelper::ApiRange {
            min: min_sdk,
            max: crate::jdkhelper::CLASS_SET_API.max(min_sdk),
        };
        let created = Arc::new(crate::commands::eval::LazyJdkSession::new(
            self.jdk.clone(),
            api,
            true,
        ));
        map.insert(min_sdk, Arc::clone(&created));
        created
    }
}

#[cfg(feature = "vm")]
impl Clone for CliEvalService {
    fn clone(&self) -> Self {
        Self::new(self.jdk.clone())
    }
}

#[cfg(feature = "vm")]
impl Default for CliEvalService {
    fn default() -> Self {
        Self::new(JdkChoice::default())
    }
}

#[cfg(feature = "vm")]
impl dexrs_plugin::EvalService for CliEvalService {
    fn eval_method(
        &self,
        program: &dexrs_model::Program<'_>,
        lift: &(
             dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
         ),
        apk_ctx: Option<&dyn dexrs_plugin::EvalApkContext>,
        req: &dexrs_plugin::EvalRequest,
    ) -> dexrs_plugin::EvalResponse {
        let effective_min_sdk = apk_ctx
            .and_then(dexrs_plugin::EvalApkContext::min_sdk)
            .unwrap_or(crate::commands::eval::DEFAULT_SANDBOX_MIN_SDK);
        let session_arc = (req.use_jdk_helper && self.jdk != JdkChoice::Off)
            .then(|| self.session_for_min_sdk(effective_min_sdk));
        let session: Option<&dyn dexrs_plugin::JdkSession> = session_arc
            .as_deref()
            .map(|s| s as &dyn dexrs_plugin::JdkSession);
        let sb_req = dexrs_vm::SandboxRequest::new(req.clone()).with_min_sdk(effective_min_sdk);
        dexrs_vm::eval_sandbox_report(program, lift, session, apk_ctx, sb_req).response
    }

    fn eval_method_with_options(
        &self,
        program: &dexrs_model::Program<'_>,
        lift: &(
             dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
         ),
        apk_ctx: Option<&dyn dexrs_plugin::EvalApkContext>,
        req: &dexrs_plugin::EvalRequest,
        opts: &dexrs_plugin::EvalOptions,
    ) -> std::result::Result<dexrs_plugin::EvalReport, String> {
        let effective_min_sdk = opts
            .min_sdk
            .or_else(|| apk_ctx.and_then(dexrs_plugin::EvalApkContext::min_sdk))
            .unwrap_or(crate::commands::eval::DEFAULT_SANDBOX_MIN_SDK);
        let session_arc = (req.use_jdk_helper && self.jdk != JdkChoice::Off)
            .then(|| self.session_for_min_sdk(effective_min_sdk));
        let session: Option<&dyn dexrs_plugin::JdkSession> = session_arc
            .as_deref()
            .map(|s| s as &dyn dexrs_plugin::JdkSession);
        crate::commands::eval::run_sandbox_with_options(
            program, lift, session, apk_ctx, req, opts, &self.jdk,
        )
    }

    fn open_eval_session(
        &self,
        apk_ctx: Arc<dyn dexrs_plugin::EvalApkContext>,
        opts: &dexrs_plugin::EvalOptions,
    ) -> std::result::Result<dexrs_plugin::EvalSessionOpenResult, String> {
        self.eval_pool.open(apk_ctx, opts)
    }

    fn call_eval_session(
        &self,
        session_id: &str,
        req: &dexrs_plugin::EvalSessionCallRequest,
    ) -> std::result::Result<dexrs_plugin::EvalReport, String> {
        self.eval_pool.call(session_id, req)
    }

    fn close_eval_session(
        &self,
        session_id: &str,
    ) -> std::result::Result<dexrs_plugin::EvalSessionCloseResult, String> {
        self.eval_pool.close(session_id)
    }
}

/// [`HookFactory`] bridging [`crate::plugins::compiled`], [`crate::jdkhelper`], and
/// (when the `vm` feature is enabled) [`CliEvalService`] into [`ProjectManager`].
#[derive(Clone, Debug, Default)]
pub struct CliHookFactory {
    jdk: JdkChoice,
    #[cfg(feature = "vm")]
    eval_service: CliEvalService,
}

impl PartialEq for CliHookFactory {
    fn eq(&self, other: &Self) -> bool {
        self.jdk == other.jdk
    }
}

impl Eq for CliHookFactory {}

impl CliHookFactory {
    /// Creates a factory using `jdk` for `string-decrypt` and interactive sandbox evaluation.
    #[must_use]
    pub fn new(jdk: JdkChoice) -> Self {
        Self {
            #[cfg(feature = "vm")]
            eval_service: CliEvalService::new(jdk.clone()),
            jdk,
        }
    }
}

impl HookFactory for CliHookFactory {
    fn create(
        &self,
        plugins: &[String],
        plugin_options: &[(String, String)],
    ) -> std::result::Result<(PluginOptions, Box<dyn HookSession>), String> {
        let mut settings = Vec::with_capacity(plugin_options.len());
        for (key, value) in plugin_options {
            if key.contains('=') {
                return Err(format!(
                    "malformed plugin option key `{key}`: must not contain `=`"
                ));
            }
            settings.push(format!("{key}={value}"));
        }

        let plugin_opts = crate::plugins::resolve(plugins, &settings).map_err(|e| e.to_string())?;
        let base_hooks = crate::plugins::hooks(&plugin_opts).map_err(|e| e.to_string())?;
        let helper = start_for_run(&plugin_opts, &self.jdk, &stderr_log());
        let identity = compute_identity(&base_hooks, &plugin_opts, helper.as_ref());

        Ok((
            plugin_opts,
            Box::new(CliHookSession {
                base_hooks,
                helper,
                identity,
            }),
        ))
    }

    fn eval_service(&self) -> Option<&dyn dexrs_plugin::EvalService> {
        #[cfg(feature = "vm")]
        {
            Some(&self.eval_service)
        }
        #[cfg(not(feature = "vm"))]
        {
            None
        }
    }
}

/// Computes deterministic domain-separated identity bytes covering enabled plugin IDs and
/// versions, resolved option pairs, and JVM helper identity (or `"no-jdk-helper"`).
fn compute_identity(
    hooks: &Hooks<'_>,
    plugin_opts: &PluginOptions,
    helper: Option<&JdkHelper>,
) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(b"dexrs-cli-hooks-v1\0");

    hasher.update((hooks.plugins.len() as u64).to_le_bytes());
    for (id, version) in &hooks.plugins {
        hash_str(&mut hasher, id);
        hash_str(&mut hasher, version);
    }

    let pairs: Vec<(&str, String)> = plugin_opts.pairs().collect();
    hasher.update((pairs.len() as u64).to_le_bytes());
    for (key, value) in &pairs {
        hash_str(&mut hasher, key);
        hash_str(&mut hasher, value);
    }

    if let Some(jdk) = helper {
        let id = jdk.identity();
        hash_str(&mut hasher, "jdk-helper");
        hash_str(&mut hasher, &id.vendor);
        hash_str(&mut hasher, &id.version);
        hash_str(&mut hasher, HELPER_VERSION);
    } else {
        hash_str(&mut hasher, "no-jdk-helper");
    }

    hasher.finalize().to_vec()
}

fn hash_str(hasher: &mut Sha256, text: &str) {
    hasher.update((text.len() as u64).to_le_bytes());
    hasher.update(text.as_bytes());
}

/// Builds a shared [`ProjectManager`] using `cache_dir` (or [`default_cache_root`]) and
/// [`CliHookFactory`].
pub(crate) fn build_manager(
    cache_dir: Option<&Path>,
    jdk: JdkChoice,
    max_projects: Option<usize>,
    allow_host_overlay_paths: bool,
) -> Result<Arc<ProjectManager>> {
    let root = cache_dir.map_or_else(default_cache_root, Path::to_path_buf);
    let cache = DiskCache::new(root);
    let factory: Arc<dyn HookFactory> = Arc::new(CliHookFactory::new(jdk));
    let mut manager = ProjectManager::new(cache, factory)
        .map_err(|e| Error::Server(e.to_string()))?
        .with_allow_host_overlay_paths(allow_host_overlay_paths);
    if let Some(max) = max_projects {
        manager = manager.with_max_resident_projects(max);
    }
    Ok(Arc::new(manager))
}

/// Bidirectionally proxies process `stdin`/`stdout` over a connected Unix domain socket
/// (`dexrs lsp --connect <socket>` and `dexrs mcp --connect <socket>`).
#[cfg(unix)]
pub(crate) fn proxy_unix_socket(socket_path: &Path) -> Result<()> {
    use std::io::{self, Write as _};
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    let stream = UnixStream::connect(socket_path).map_err(|e| {
        Error::Server(format!(
            "cannot connect to socket {}: {e}",
            socket_path.display()
        ))
    })?;
    let mut sock_read = stream.try_clone().map_err(|e| {
        Error::Server(format!(
            "cannot clone socket {}: {e}",
            socket_path.display()
        ))
    })?;
    let mut sock_write = stream;

    let stdin_err: Arc<Mutex<Option<Error>>> = Arc::new(Mutex::new(None));
    let stdin_err_tx = Arc::clone(&stdin_err);
    let main_done = Arc::new(AtomicBool::new(false));
    let main_done_tx = Arc::clone(&main_done);

    // Detached stdin -> socket pump: if the daemon closes the socket first (e.g. after LSP
    // `exit`), the caller returns promptly without blocking indefinitely on stdin.
    let _stdin_pump = thread::Builder::new()
        .name("dexrs-connect-in".to_owned())
        .spawn(move || {
            let stdin = io::stdin();
            let mut stdin_lock = stdin.lock();
            match copy_flushing(&mut stdin_lock, &mut sock_write, true) {
                Ok(()) => {
                    let _ = sock_write.shutdown(Shutdown::Write);
                }
                Err(err) => {
                    if main_done_tx.load(Ordering::Acquire) {
                        let _ = writeln!(io::stderr(), "dexrs: socket proxy input error: {err}");
                    } else if let Ok(mut slot) = stdin_err_tx.lock() {
                        *slot = Some(err);
                    }
                    let _ = sock_write.shutdown(Shutdown::Both);
                }
            }
        })
        .map_err(|e| Error::Server(format!("cannot spawn socket proxy stdin thread: {e}")))?;

    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    let res = copy_flushing(&mut sock_read, &mut stdout_lock, false);
    main_done.store(true, Ordering::Release);
    let _ = sock_read.shutdown(Shutdown::Both);
    res?;
    if let Ok(mut slot) = stdin_err.lock() {
        if let Some(err) = slot.take() {
            return Err(err);
        }
    }
    Ok(())
}

/// Non-Unix stub for `--connect`.
#[cfg(not(unix))]
pub(crate) fn proxy_unix_socket(_socket_path: &Path) -> Result<()> {
    Err(Error::Usage(
        "--connect <socket> is only supported on Unix platforms".to_owned(),
    ))
}

/// Copies bytes from `reader` to `writer`, flushing after every chunk so interactive JSON-RPC
/// frames (LSP `Content-Length` and MCP NDJSON) are delivered without buffering lag.
#[cfg(unix)]
fn copy_flushing(
    reader: &mut dyn std::io::Read,
    writer: &mut dyn std::io::Write,
    writer_is_socket: bool,
) -> Result<()> {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                let Some(chunk) = buf.get(..n) else {
                    return Ok(());
                };
                if let Err(e) = writer.write_all(chunk).and_then(|()| writer.flush()) {
                    if is_clean_write_disconnect(&e, writer_is_socket) {
                        return Ok(());
                    }
                    return Err(Error::Io(e));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) if is_clean_read_disconnect(&e, !writer_is_socket) => return Ok(()),
            Err(e) => return Err(Error::Io(e)),
        }
    }
}

#[cfg(unix)]
fn is_clean_write_disconnect(err: &std::io::Error, writer_is_socket: bool) -> bool {
    match err.kind() {
        std::io::ErrorKind::BrokenPipe => true,
        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            if writer_is_socket =>
        {
            true
        }
        _ => false,
    }
}

#[cfg(unix)]
fn is_clean_read_disconnect(err: &std::io::Error, reader_is_socket: bool) -> bool {
    match err.kind() {
        std::io::ErrorKind::BrokenPipe => true,
        std::io::ErrorKind::ConnectionReset
        | std::io::ErrorKind::ConnectionAborted
        | std::io::ErrorKind::UnexpectedEof
            if reader_is_socket =>
        {
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_hook_factory_is_send_sync_and_handles_empty_plugins() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CliHookFactory>();
        assert_send_sync::<CliHookSession>();

        let factory = CliHookFactory::new(JdkChoice::Off);
        let (opts, session) = factory.create(&[], &[]).unwrap();
        assert!(opts.is_empty());
        assert!(session.hooks().is_none());
        let id_a = session.identity_bytes();
        assert_eq!(id_a.len(), 32);

        let (_, session_b) = factory.create(&[], &[]).unwrap();
        assert_eq!(id_a, session_b.identity_bytes());
    }

    #[test]
    fn cli_hook_factory_rejects_unknown_plugin_and_bad_key() {
        let factory = CliHookFactory::new(JdkChoice::Off);
        let err = factory.create(&["nope".to_owned()], &[]).err().unwrap();
        assert!(err.contains("unknown plugin `nope`"), "{err}");

        let err = factory
            .create(&[], &[("bad=key".to_owned(), "1".to_owned())])
            .err()
            .unwrap();
        assert!(err.contains("malformed plugin option key"), "{err}");
    }

    #[cfg(all(feature = "smart-naming", feature = "string-decrypt"))]
    #[test]
    fn identity_changes_with_plugins_and_options() {
        let factory = CliHookFactory::new(JdkChoice::Off);
        let (_, empty) = factory.create(&[], &[]).unwrap();
        let (_, naming_default) = factory.create(&["smart-naming".to_owned()], &[]).unwrap();
        let (_, naming_custom) = factory
            .create(
                &["smart-naming".to_owned()],
                &[("smart-naming.impl-naming".to_owned(), "false".to_owned())],
            )
            .unwrap();
        let (_, decrypt_21) = factory
            .create(
                &["string-decrypt".to_owned()],
                &[("string-decrypt.min-sdk".to_owned(), "21".to_owned())],
            )
            .unwrap();
        let (_, decrypt_26) = factory
            .create(
                &["string-decrypt".to_owned()],
                &[("string-decrypt.min-sdk".to_owned(), "26".to_owned())],
            )
            .unwrap();

        assert_ne!(empty.identity_bytes(), naming_default.identity_bytes());
        assert_ne!(
            naming_default.identity_bytes(),
            naming_custom.identity_bytes()
        );
        assert_ne!(decrypt_21.identity_bytes(), decrypt_26.identity_bytes());
        assert!(decrypt_21.hooks().jdk.is_none());
    }

    #[cfg(all(feature = "cfg-deobf", feature = "string-decrypt"))]
    #[test]
    fn cli_hook_factory_supports_cfg_deobf_standalone_and_composed() {
        let factory = CliHookFactory::new(JdkChoice::Off);
        let (_, cfg_only) = factory.create(&["cfg-deobf".to_owned()], &[]).unwrap();
        assert!(cfg_only.hooks().stage.is_some());
        assert_eq!(cfg_only.hooks().plugins, [("cfg-deobf", "0.1.0")]);

        let (_, composed) = factory
            .create(
                &["string-decrypt".to_owned(), "cfg-deobf".to_owned()],
                &[
                    ("cfg-deobf.unflatten".to_owned(), "true".to_owned()),
                    ("string-decrypt.min-sdk".to_owned(), "26".to_owned()),
                ],
            )
            .unwrap();
        assert!(composed.hooks().stage.is_some());
        assert_eq!(
            composed.hooks().plugins,
            [("cfg-deobf", "0.1.0"), ("string-decrypt", "2.0.0")]
        );
        assert_ne!(cfg_only.identity_bytes(), composed.identity_bytes());
    }

    #[test]
    fn cli_hook_factory_exposes_eval_service_iff_vm_feature_enabled() {
        let factory = CliHookFactory::new(JdkChoice::Off);
        assert_eq!(factory.eval_service().is_some(), cfg!(feature = "vm"));
    }

    #[cfg(unix)]
    #[test]
    fn copy_flushing_propagates_non_broken_pipe_write_errors() {
        struct FailWriter(std::io::ErrorKind);
        impl std::io::Write for FailWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::from(self.0))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let mut src = std::io::Cursor::new(b"hello".as_slice());
        let mut pipe_w = FailWriter(std::io::ErrorKind::BrokenPipe);
        assert!(copy_flushing(&mut src, &mut pipe_w, false).is_ok());

        let mut src = std::io::Cursor::new(b"hello".as_slice());
        let mut err_w = FailWriter(std::io::ErrorKind::PermissionDenied);
        let err = copy_flushing(&mut src, &mut err_w, false).unwrap_err();
        assert!(
            matches!(err, Error::Io(ref e) if e.kind() == std::io::ErrorKind::PermissionDenied),
            "expected PermissionDenied Io error, got {err:?}"
        );

        let mut src = std::io::Cursor::new(b"hello".as_slice());
        let mut reset_stdout = FailWriter(std::io::ErrorKind::ConnectionReset);
        let err = copy_flushing(&mut src, &mut reset_stdout, false).unwrap_err();
        assert!(
            matches!(err, Error::Io(ref e) if e.kind() == std::io::ErrorKind::ConnectionReset),
            "non-BrokenPipe stdout write error must not be swallowed, got {err:?}"
        );
    }
}
