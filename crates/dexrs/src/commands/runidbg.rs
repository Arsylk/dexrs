//! Bidirectional ARM64 native co-emulation bridge via `runidbg-cli`.
//!
//! Implements [`dexrs_vm::JniBridgeHost`] over synchronous JSON-RPC on private
//! mode-`0600` POSIX FIFOs inside an exclusive mode-`0700` temporary workspace,
//! allowing `dexrs-vm` to load APK `lib/arm64-v8a/*.so` libraries, run
//! `JNI_OnLoad`, invoke `ACC_NATIVE` methods, and synchronously service
//! re-entrant JNI callbacks (`Call*Method`, `Get*Field`, `Set*Field`,
//! `NewObject`, `FindClass`) directly against the live DEX VM heap and statics.

#[cfg(unix)]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(unix)]
use std::fmt::Write as _;
#[cfg(unix)]
use std::path::Component;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use dexrs_plugin::json::JsonValue;
use dexrs_plugin::{EvalApkContext, WireValue};
#[cfg(unix)]
use dexrs_plugin::{EvalArtifact, EvalArtifactKind, WireArray};
use dexrs_vm::{DeviceProfile, JniBridgeHost, JniVmView, NativeCall, Reason, Refusal};
#[cfg(unix)]
use dexrs_vm::{MissingEnv, MissingEnvKind};

#[cfg(unix)]
use std::io::{Read as _, Write as _};
#[cfg(unix)]
use std::process::{Child, Command, Stdio};
#[cfg(unix)]
use std::sync::{Arc, Mutex, mpsc};
#[cfg(unix)]
use std::time::{Duration, Instant};

/// Fallback path checked when `--runidbg-path`, `RUNIDBG_CLI`, and `PATH` do not yield a binary.
const DEFAULT_RUNIDBG_PATH: &str = "/opt/github/runidbg/target/release/runidbg-cli";

/// Maximum captured stderr bytes from the `runidbg-cli` subprocess (32 KiB).
#[cfg(unix)]
const MAX_STDERR_BYTES: usize = 32 * 1024;

/// Maximum JSON-RPC response frame size read from `resp.fifo` (8 MiB).
#[cfg(unix)]
const MAX_RPC_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Maximum per-round wall-clock timeout waiting for a FIFO RPC message from `runidbg-cli`.
#[cfg(unix)]
const RPC_TIMEOUT: Duration = Duration::from_secs(30);

/// Best-effort shutdown timeout for `{"op":"quit"}` during [`Drop`].
#[cfg(unix)]
const QUIT_TIMEOUT: Duration = Duration::from_millis(400);

/// Safety bound on nested JNI callbacks serviced during a single `load_library` or `call_native`.
#[cfg(unix)]
const MAX_JNI_CALLBACKS_PER_CALL: usize = 256;

/// Cumulative byte cap across all `lib/arm64-v8a/*.so` libraries staged to `/tmp` for one bridge
/// session (256 MiB), preventing a multi-library APK from exhausting temporary disk space.
#[cfg(unix)]
const MAX_TOTAL_STAGED_NATIVE_BYTES: usize = 256 * 1024 * 1024;

/// Maximum number of Java-dropped VFS files mirrored into `runidbg`'s virtual filesystem.
#[cfg(unix)]
const MAX_VFS_SYNC_FILES: usize = 128;

/// Maximum cumulative byte length of Java-dropped VFS files mirrored into `runidbg` (32 MiB).
#[cfg(unix)]
const MAX_VFS_SYNC_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// Maximum raw byte length of a single Java-dropped VFS file transmitted inline via Base64 over
/// the JSON FIFO (`4 MiB`, keeping the JSON frame well under [`MAX_RPC_FRAME_BYTES`] = `8 MiB`).
/// Larger files are staged atomically on disk and transferred via `{"op":"vfs_write_host"}`.
#[cfg(unix)]
const MAX_INLINE_VFS_SYNC_BYTES: usize = 4 * 1024 * 1024;

/// Maximum raw APK byte length staged and mounted into `runidbg`'s VFS (256 MiB).
#[cfg(unix)]
const MAX_MOUNTED_APK_BYTES: usize = 256 * 1024 * 1024;

/// Maximum number of guest-memory DEX artifacts recovered per bridge session.
#[cfg(unix)]
const MAX_GUEST_DEX_ARTIFACTS: usize = 16;

/// Maximum byte length of a single guest-memory DEX payload (16 MiB).
#[cfg(any(unix, test))]
const MAX_GUEST_DEX_SINGLE_BYTES: usize = 16 * 1024 * 1024;

/// Cumulative byte cap across all guest-memory DEX artifacts retained by one bridge session (32 MiB).
#[cfg(unix)]
const MAX_GUEST_DEX_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// Standard DEX header length (`0x70` bytes).
#[cfg(any(unix, test))]
const DEX_HEADER_SIZE: usize = 0x70;

/// Standard little-endian DEX `endian_tag` (`0x12345678`).
#[cfg(any(unix, test))]
const DEX_ENDIAN_CONSTANT: u32 = 0x1234_5678;

/// Maximum wall-clock timeout waiting for a post-call `scan_dex` RPC reply.
#[cfg(unix)]
const SCAN_DEX_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum wall-clock wait while unblocking and joining a timed-out FIFO worker thread.
#[cfg(unix)]
const FIFO_UNBLOCK_TIMEOUT: Duration = Duration::from_millis(500);

/// Polling interval while repeatedly poking a FIFO to unblock a worker thread.
#[cfg(unix)]
const FIFO_UNBLOCK_TICK: Duration = Duration::from_millis(5);

#[cfg(unix)]
static RUNIDBG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "linux")]
const O_NONBLOCK_FLAG: Option<i32> = Some(0o4000);
#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const O_NONBLOCK_FLAG: Option<i32> = Some(0x0004);
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))
))]
const O_NONBLOCK_FLAG: Option<i32> = None;

/// Locates the `runidbg-cli` executable.
///
/// Resolution order:
/// 1. Explicit `explicit` (`--runidbg-path`) — must exist as a regular file.
/// 2. `RUNIDBG_CLI` environment variable (when non-empty).
/// 3. `runidbg-cli` on `PATH`.
/// 4. Default build location `/opt/github/runidbg/target/release/runidbg-cli`.
pub fn locate_runidbg_cli(explicit: Option<&Path>) -> std::result::Result<PathBuf, String> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(format!(
            "runidbg-cli not found at explicit path `{}`",
            p.display()
        ));
    }
    if let Some(env_val) = std::env::var_os("RUNIDBG_CLI") {
        if !env_val.is_empty() {
            let p = PathBuf::from(env_val);
            if p.is_file() {
                return Ok(p);
            }
            return Err(format!(
                "RUNIDBG_CLI is set to `{}`, which is not a regular file",
                p.display()
            ));
        }
    }
    let exe = if cfg!(windows) {
        "runidbg-cli.exe"
    } else {
        "runidbg-cli"
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join(exe);
            if cand.is_file() {
                return Ok(cand);
            }
        }
    }
    let fallback = PathBuf::from(DEFAULT_RUNIDBG_PATH);
    if fallback.is_file() {
        return Ok(fallback);
    }
    Err(format!(
        "runidbg-cli not found (checked --runidbg-path, $RUNIDBG_CLI, PATH, and {DEFAULT_RUNIDBG_PATH}); \
         install/build runidbg-cli or pass --runidbg-path <path>"
    ))
}

/// Validates a single `lib/arm64-v8a/*.so` basename (no path separators, no `..`, no NUL, ends with `.so`).
pub(crate) fn is_valid_native_lib_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.strip_suffix(".so").is_some()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains("..")
}

/// Normalizes a `System.loadLibrary(name)` or `System.load(path)` argument to a validated `.so` basename.
fn normalize_library_filename(name_or_path: &str, is_path: bool) -> Option<String> {
    let trimmed = name_or_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let candidate = if is_path {
        let base = trimmed.rsplit(['/', '\\']).next()?;
        base.to_owned()
    } else if trimmed.starts_with("lib") && trimmed.strip_suffix(".so").is_some() {
        trimmed.to_owned()
    } else {
        format!("lib{trimmed}.so")
    };
    is_valid_native_lib_filename(&candidate).then_some(candidate)
}

#[cfg(unix)]
fn generate_runidbg_entropy_hex() -> String {
    let mut bytes = [0u8; 16];
    let mut filled = false;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut bytes).is_ok() {
            filled = true;
        }
    }
    if !filled {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        hasher.update(nanos.to_le_bytes());
        hasher.update(std::process::id().to_le_bytes());
        hasher.update(
            RUNIDBG_TMP_SEQ
                .fetch_add(1, Ordering::Relaxed)
                .to_le_bytes(),
        );
        hasher.update(format!("{:?}", std::thread::current().id()).as_bytes());
        let digest = hasher.finalize();
        if let Some(prefix) = digest.get(..16) {
            bytes.copy_from_slice(prefix);
        }
    }
    let mut hex = String::with_capacity(32);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

#[cfg(unix)]
struct RunidbgTempDir {
    root: PathBuf,
    dex_dump_dir: PathBuf,
    rootfs_dir: PathBuf,
}

#[cfg(unix)]
impl RunidbgTempDir {
    fn create() -> std::result::Result<Self, String> {
        use std::os::unix::fs::DirBuilderExt as _;

        // Prefer `/dev/shm` (Linux RAM-backed tmpfs) for zero-disk-I/O shared VFS, falling back to
        // `std::env::temp_dir()` when `/dev/shm` is unavailable or not writable.
        let shm = PathBuf::from("/dev/shm");
        let candidates: Vec<PathBuf> = if shm.is_dir() {
            vec![shm, std::env::temp_dir()]
        } else {
            vec![std::env::temp_dir()]
        };
        let mut last_err = String::new();
        for base in candidates {
            for _ in 0..16 {
                let dir = base.join(format!("dexrs-runidbg-{}", generate_runidbg_entropy_hex()));
                let mut builder = std::fs::DirBuilder::new();
                builder.mode(0o700);
                match builder.create(&dir) {
                    Ok(()) => {
                        let dex_dump_dir = dir.join("dex_dumps");
                        let rootfs_dir = dir.join("rootfs");
                        let mut sub = std::fs::DirBuilder::new();
                        sub.mode(0o700);
                        if let Err(e) = sub.create(&dex_dump_dir) {
                            let _ = std::fs::remove_dir_all(&dir);
                            return Err(format!(
                                "cannot create runidbg dex_dumps dir `{}`: {e}",
                                dex_dump_dir.display()
                            ));
                        }
                        if let Err(e) = sub.create(&rootfs_dir) {
                            let _ = std::fs::remove_dir_all(&dir);
                            return Err(format!(
                                "cannot create runidbg rootfs dir `{}`: {e}",
                                rootfs_dir.display()
                            ));
                        }
                        return Ok(Self {
                            root: dir,
                            dex_dump_dir,
                            rootfs_dir,
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => {
                        last_err = format!(
                            "cannot create runidbg temp workspace `{}`: {e}",
                            dir.display()
                        );
                        break;
                    }
                }
            }
        }
        Err(if last_err.is_empty() {
            "cannot create unique runidbg temp workspace after 16 attempts".to_owned()
        } else {
            last_err
        })
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn dex_dump_dir(&self) -> &Path {
        &self.dex_dump_dir
    }

    fn rootfs_dir(&self) -> &Path {
        &self.rootfs_dir
    }
}

#[cfg(unix)]
impl Drop for RunidbgTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// RAII handle for a staged VFS file inside `temp_dir/vfs/`, unlinked immediately on drop.
#[cfg(unix)]
struct StagedVfsFile(PathBuf);

#[cfg(unix)]
impl StagedVfsFile {
    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(unix)]
impl Drop for StagedVfsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn create_private_fifo(path: &Path) -> std::result::Result<(), String> {
    let out = Command::new("mkfifo")
        .args(["-m", "600"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to execute `mkfifo`: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "`mkfifo` failed creating `{}`: {}",
            path.display(),
            stderr.trim()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn read_bounded_stderr<R: std::io::Read>(mut reader: R, sink: &Arc<Mutex<Vec<u8>>>) {
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let mut guard = sink
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if guard.len() < MAX_STDERR_BYTES {
                    let take = n.min(MAX_STDERR_BYTES - guard.len());
                    if let Some(chunk) = buf.get(..take) {
                        guard.extend_from_slice(chunk);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
}

/// Live `runidbg-cli` ARM64 co-emulation subprocess implementing [`JniBridgeHost`].
#[cfg(unix)]
pub struct RunidbgBridge {
    temp_dir: RunidbgTempDir,
    req_fifo: PathBuf,
    resp_fifo: PathBuf,
    child: Child,
    stderr_buf: Arc<Mutex<Vec<u8>>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    stdout_buf: Arc<Mutex<Vec<u8>>>,
    stdout_thread: Option<std::thread::JoinHandle<()>>,
    staged_libs: BTreeSet<String>,
    mounted_paths: Vec<String>,
    synced_vfs: BTreeMap<String, Vec<u8>>,
    synced_vfs_gen: u64,
    synced_whiteouts: BTreeSet<String>,
    synced_fd_lens: BTreeMap<i32, usize>,
    alive: bool,
    next_bridge_id: u32,
    obj_handles: BTreeMap<u32, WireValue>,
    bridge_diagnostics: Vec<MissingEnv>,
    captured_artifacts: Vec<EvalArtifact>,
    captured_artifact_bytes: usize,
    captured_events: Vec<dexrs_plugin::EvalCapturedEvent>,
    seen_registered_natives: BTreeSet<String>,
}

/// Stub on non-Unix platforms (POSIX FIFOs are unavailable).
#[cfg(not(unix))]
pub struct RunidbgBridge {
    _private: (),
}

impl std::fmt::Debug for RunidbgBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        #[cfg(unix)]
        {
            f.debug_struct("RunidbgBridge")
                .field("workspace", &self.temp_dir.path())
                .field("staged_libs", &self.staged_libs)
                .field("alive", &self.alive)
                .finish_non_exhaustive()
        }
        #[cfg(not(unix))]
        {
            f.debug_struct("RunidbgBridge").finish_non_exhaustive()
        }
    }
}

#[cfg(not(unix))]
impl RunidbgBridge {
    /// Spawns a `runidbg-cli` subprocess (unavailable on non-Unix platforms).
    pub fn spawn(
        _explicit_cli: Option<&Path>,
        _apk_ctx: Option<&dyn EvalApkContext>,
        _device: DeviceProfile,
    ) -> std::result::Result<Self, String> {
        Err("runidbg ARM64 native bridge requires a Unix platform (POSIX FIFOs)".to_owned())
    }

    /// Spawns with package override (unavailable on non-Unix platforms).
    pub fn spawn_with_pkg(
        _explicit_cli: Option<&Path>,
        _apk_ctx: Option<&dyn EvalApkContext>,
        _device: DeviceProfile,
        _package_override: Option<&str>,
    ) -> std::result::Result<Self, String> {
        Err("runidbg ARM64 native bridge requires a Unix platform (POSIX FIFOs)".to_owned())
    }

    /// Spawns with package override and initial whiteouts (unavailable on non-Unix platforms).
    pub(crate) fn spawn_with_pkg_and_whiteouts(
        _explicit_cli: Option<&Path>,
        _apk_ctx: Option<&dyn EvalApkContext>,
        _device: DeviceProfile,
        _package_override: Option<&str>,
        _initial_whiteouts: &[String],
    ) -> std::result::Result<Self, String> {
        Err("runidbg ARM64 native bridge requires a Unix platform (POSIX FIFOs)".to_owned())
    }

    /// Returns the shared rootfs directory (always `None` on non-Unix).
    #[must_use]
    pub fn rootfs_dir(&self) -> Option<&Path> {
        None
    }

    /// Returns pre-mounted guest paths (always empty on non-Unix).
    #[must_use]
    pub fn mounted_paths(&self) -> &[String] {
        &[]
    }
}

#[cfg(unix)]
impl RunidbgBridge {
    /// One-line summary of the bridge diagnostic just recorded, attached to the refusal so the
    /// caller sees *what* failed (library, method, crash site) without opening `missing_env`.
    fn last_diag_summary(&self) -> String {
        let Some(d) = self.bridge_diagnostics.last() else {
            return String::new();
        };
        let target = if d.class.starts_with("runidbg:") {
            format!("{} {}", d.class, d.name)
        } else {
            format!("{}->{}{}", d.class, d.name, d.descriptor)
        };
        format!("{target}: {}", summarize_runidbg_error(&d.reason))
    }
}

/// Condenses a runidbg error (possibly a multi-line guest crash report) into one line:
/// fault reason, faulting PC/symbol, the first backtrace frames and any unimplemented-HLE
/// breadcrumbs (the usual root cause of a guest crash).
#[cfg(unix)]
fn summarize_runidbg_error(err: &str) -> String {
    if !err.contains("Crash Report") {
        let first = err
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or(err)
            .trim();
        return first.chars().take(400).collect();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(head) = err.lines().next() {
        let head = head
            .split("Error:")
            .next()
            .unwrap_or(head)
            .trim()
            .trim_end_matches(':');
        if !head.is_empty() {
            parts.push(head.to_owned());
        }
    }
    let field = |key: &str| {
        err.lines()
            .find(|l| l.trim_start().starts_with(key))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_owned())
    };
    if let Some(r) = field("Reason") {
        parts.push(format!("guest crash {r}"));
    }
    if let Some(pc) = field("Fault PC") {
        parts.push(format!("pc {pc}"));
    }
    let frames: Vec<String> = err
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('#') && !l.contains("RET_MAGIC"))
        .take(3)
        .map(|l| l.split_whitespace().skip(2).collect::<Vec<_>>().join(" "))
        .collect();
    if !frames.is_empty() {
        parts.push(format!("bt: {}", frames.join(" <- ")));
    }
    let unimpl: Vec<&str> = err
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("UNIMPL") || l.contains("ENOENT"))
        .map(|l| l.split_once(']').map_or(l, |(_, r)| r).trim())
        .take(4)
        .collect();
    if !unimpl.is_empty() {
        parts.push(format!("unimplemented/missing: {}", unimpl.join(", ")));
    }
    parts.join("; ")
}

#[cfg(not(unix))]
impl JniBridgeHost for RunidbgBridge {
    fn load_library(
        &mut self,
        _name_or_path: &str,
        _is_path: bool,
        _vm: &mut dyn JniVmView,
    ) -> Result<(), Refusal> {
        Err(Refusal::new(
            Reason::Unmodelled,
            "runidbg bridge requires Unix",
        ))
    }

    fn call_native(
        &mut self,
        _call: &NativeCall,
        _vm: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal> {
        Err(Refusal::new(
            Reason::Unmodelled,
            "runidbg bridge requires Unix",
        ))
    }
}

#[cfg(unix)]
impl RunidbgBridge {
    /// Extracts APK `lib/arm64-v8a/*.so` libraries into an exclusive `0700` workspace, creates
    /// mode-`0600` request/response FIFOs, writes `bridge.js`, and spawns `runidbg-cli`.
    pub fn spawn(
        explicit_cli: Option<&Path>,
        apk_ctx: Option<&dyn EvalApkContext>,
        device: DeviceProfile,
    ) -> std::result::Result<Self, String> {
        Self::spawn_with_pkg(explicit_cli, apk_ctx, device, None)
    }

    /// Like [`Self::spawn`], honoring an explicit `--pkg` package-name override and exposing a
    /// shared `0700` `tmpfs` `rootfs/` mounted read-write by both `dexrs-vm` and `runidbg`.
    pub fn spawn_with_pkg(
        explicit_cli: Option<&Path>,
        apk_ctx: Option<&dyn EvalApkContext>,
        device: DeviceProfile,
        package_override: Option<&str>,
    ) -> std::result::Result<Self, String> {
        Self::spawn_internal(
            explicit_cli,
            apk_ctx,
            device,
            package_override,
            &[],
            None,
            None,
            None,
        )
    }

    /// Like [`Self::spawn_with_pkg`], also pre-applying initial VFS whiteouts (e.g. from
    /// `--preset root-clean` / `--vfs /path=missing`) before any native library loads.
    pub(crate) fn spawn_with_pkg_and_whiteouts(
        explicit_cli: Option<&Path>,
        apk_ctx: Option<&dyn EvalApkContext>,
        device: DeviceProfile,
        package_override: Option<&str>,
        initial_whiteouts: &[String],
    ) -> std::result::Result<Self, String> {
        Self::spawn_internal(
            explicit_cli,
            apk_ctx,
            device,
            package_override,
            initial_whiteouts,
            None,
            None,
            None,
        )
    }

    /// Spawns `runidbg-cli` in unified `--script <file.js>` session mode where `user_script`
    /// controls `vfs`, `dex`, and `native` from a single JavaScript file while sharing the
    /// `0700` `tmpfs` `rootfs/` with `dexrs-vm`.
    ///
    /// When `auto_unpack` is `Some((app_class_override, run_on_create))` (used by `dexrs unpack
    /// --script`), the runner automatically invokes `dex.unpack(...)` after the user script
    /// completes if the script did not call `dex.unpack()` itself — keeping all registered Java
    /// and ARM64 native hooks live for the unpack lifecycle.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_script(
        explicit_cli: Option<&Path>,
        apk_ctx: Option<&dyn EvalApkContext>,
        device: DeviceProfile,
        package_override: Option<&str>,
        initial_whiteouts: &[String],
        user_script: &str,
        script_dir: Option<&Path>,
        auto_unpack: Option<(Option<&str>, bool)>,
    ) -> std::result::Result<Self, String> {
        Self::spawn_internal(
            explicit_cli,
            apk_ctx,
            device,
            package_override,
            initial_whiteouts,
            Some(user_script),
            script_dir,
            auto_unpack,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_internal(
        explicit_cli: Option<&Path>,
        apk_ctx: Option<&dyn EvalApkContext>,
        device: DeviceProfile,
        package_override: Option<&str>,
        initial_whiteouts: &[String],
        user_script: Option<&str>,
        script_dir: Option<&Path>,
        auto_unpack: Option<(Option<&str>, bool)>,
    ) -> std::result::Result<Self, String> {
        let cli_path = locate_runidbg_cli(explicit_cli)?;
        let temp_dir = RunidbgTempDir::create()?;
        let libs_dir = temp_dir.path().join("libs");
        std::fs::create_dir(&libs_dir)
            .map_err(|e| format!("cannot create runidbg libs dir: {e}"))?;

        let staged_libs = if let Some(ctx) = apk_ctx {
            stage_native_libs(&libs_dir, ctx, MAX_TOTAL_STAGED_NATIVE_BYTES)?
        } else {
            BTreeSet::new()
        };

        let req_fifo = temp_dir.path().join("req.fifo");
        let resp_fifo = temp_dir.path().join("resp.fifo");
        create_private_fifo(&req_fifo)?;
        create_private_fifo(&resp_fifo)?;

        let pkg_name = package_override
            .or_else(|| apk_ctx.and_then(EvalApkContext::package_name))
            .unwrap_or("com.example.app");
        let (apk_host_path, apk_mount_paths) = match apk_ctx.and_then(EvalApkContext::apk_bytes) {
            Some(bytes) if bytes.len() <= MAX_MOUNTED_APK_BYTES => {
                let staged = stage_mounted_apk(temp_dir.path(), bytes)?;
                (Some(staged), build_apk_mount_paths(pkg_name))
            }
            _ => (None, Vec::new()),
        };
        let mut mounted_paths = apk_mount_paths.clone();
        for lib in &staged_libs {
            mounted_paths.push(format!("/data/local/tmp/{lib}"));
        }
        let script_src = build_bridge_js(
            &libs_dir,
            temp_dir.dex_dump_dir(),
            Some(temp_dir.rootfs_dir()),
            pkg_name,
            device,
            apk_host_path.as_deref(),
            &apk_mount_paths,
            initial_whiteouts,
            user_script,
            script_dir,
            auto_unpack,
        );
        let script_path = temp_dir.path().join("bridge.js");
        std::fs::write(&script_path, script_src)
            .map_err(|e| format!("failed to write runidbg bridge.js: {e}"))?;

        let capture_stdout = user_script.is_some();
        let mut cmd = Command::new(&cli_path);
        cmd.args(["--log-level", "error", "run"])
            .arg(&script_path)
            .arg("--")
            .arg(&req_fifo)
            .arg(&resp_fifo)
            .stdin(Stdio::null())
            .stdout(if capture_stdout {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(Stdio::piped());
        if let Some(dir) = script_dir {
            if dir.is_dir() {
                cmd.current_dir(dir);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn runidbg-cli `{}`: {e}", cli_path.display()))?;

        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let stderr_pipe = child.stderr.take();
        let stderr_sink = Arc::clone(&stderr_buf);
        let stderr_thread = std::thread::Builder::new()
            .name("dexrs-runidbg-stderr".to_owned())
            .spawn(move || {
                if let Some(pipe) = stderr_pipe {
                    read_bounded_stderr(pipe, &stderr_sink);
                }
            })
            .ok();

        let stdout_buf = Arc::new(Mutex::new(Vec::new()));
        let stdout_thread = if let Some(stdout_pipe) = child.stdout.take() {
            let stdout_sink = Arc::clone(&stdout_buf);
            std::thread::Builder::new()
                .name("dexrs-runidbg-stdout".to_owned())
                .spawn(move || {
                    const MAX_SCRIPT_STDOUT: usize = 2 * 1024 * 1024;
                    let mut buf = [0u8; 4096];
                    let mut r = stdout_pipe;
                    loop {
                        match r.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                let mut guard = stdout_sink
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                                let room = MAX_SCRIPT_STDOUT.saturating_sub(guard.len());
                                if let Some(slice) = buf.get(..n.min(room)) {
                                    guard.extend_from_slice(slice);
                                }
                            }
                        }
                    }
                })
                .ok()
        } else {
            None
        };

        Ok(Self {
            temp_dir,
            req_fifo,
            resp_fifo,
            child,
            stderr_buf,
            stderr_thread,
            stdout_buf,
            stdout_thread,
            staged_libs,
            mounted_paths,
            synced_vfs: BTreeMap::new(),
            synced_vfs_gen: 0,
            synced_whiteouts: initial_whiteouts.iter().cloned().collect(),
            synced_fd_lens: BTreeMap::new(),
            alive: true,
            next_bridge_id: 1,
            obj_handles: BTreeMap::new(),
            bridge_diagnostics: Vec::new(),
            captured_artifacts: Vec::new(),
            captured_artifact_bytes: 0,
            captured_events: Vec::new(),
            seen_registered_natives: BTreeSet::new(),
        })
    }

    pub(crate) fn req_fifo_path(&self) -> &Path {
        &self.req_fifo
    }

    pub(crate) fn resp_fifo_path(&self) -> &Path {
        &self.resp_fifo
    }

    /// Drains already-captured bridge artifacts, events, and diagnostics without issuing further
    /// FIFO RPCs (safe after `script_done` when the `QuickJS` process has finished exiting).
    pub(crate) fn drain_captured(
        &mut self,
    ) -> (
        Vec<EvalArtifact>,
        Vec<dexrs_plugin::EvalCapturedEvent>,
        Vec<MissingEnv>,
    ) {
        self.sweep_rootfs_artifacts();
        (
            std::mem::take(&mut self.captured_artifacts),
            std::mem::take(&mut self.captured_events),
            std::mem::take(&mut self.bridge_diagnostics),
        )
    }

    /// Walks the shared confined `rootfs/` directory and collects any regular files written
    /// directly by ARM64 native code (`openat`/`write`) or unified scripts, classifying valid
    /// DEX/JAR payloads as [`EvalArtifactKind::DynamicDex`] / [`EvalArtifactKind::DynamicJar`]
    /// and everything else as [`EvalArtifactKind::VfsFile`].
    fn sweep_rootfs_artifacts(&mut self) {
        let rootfs = self.temp_dir.rootfs_dir().to_path_buf();
        sweep_rootfs_dir_into(
            &rootfs,
            &self.mounted_paths,
            &self.staged_libs,
            &mut self.captured_artifacts,
            &mut self.captured_artifact_bytes,
        );
    }

    pub(crate) fn read_script_msg(&mut self) -> std::result::Result<JsonValue, String> {
        let raw = self.read_fifo_timeout(Duration::from_secs(120))?;
        rpc_debug_log("<<", &raw);
        JsonValue::parse_compact(raw.trim())
            .map_err(|e| format!("malformed JSON from unified script: {e}"))
    }

    pub(crate) fn send_script_reply(&mut self, msg: &JsonValue) -> std::result::Result<(), String> {
        let json = msg.to_json();
        rpc_debug_log(">>", &json);
        self.write_fifo_timeout(json, RPC_TIMEOUT)
    }

    pub(crate) fn encode_wire_json(&mut self, v: &WireValue) -> JsonValue {
        self.encode_wire_value(v)
    }

    pub(crate) fn decode_wire_json(
        &self,
        val: &JsonValue,
        expected_ty: Option<&str>,
    ) -> Option<WireValue> {
        self.decode_wire_value(val, expected_ty)
    }

    pub(crate) fn finish_and_take_stdout(&mut self) -> String {
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                self.alive = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some(t) = self.stdout_thread.take() {
            let _ = t.join();
        }
        let guard = self
            .stdout_buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        String::from_utf8_lossy(&guard).into_owned()
    }

    /// Stateless synchronous FIFO round-trip (`req_fifo` write -> `resp_fifo` read) used by
    /// `ScriptHookHost` so nested `dex.hook` RPCs never contend with `&mut RunidbgBridge`.
    pub(crate) fn raw_fifo_roundtrip(
        req_fifo: &Path,
        resp_fifo: &Path,
        payload: String,
        timeout: Duration,
    ) -> std::result::Result<JsonValue, String> {
        rpc_debug_log(">>", &payload);
        let req_p = req_fifo.to_path_buf();
        let (wtx, wrx) = mpsc::sync_channel::<std::io::Result<()>>(1);
        let wh = std::thread::Builder::new()
            .name("dexrs-hook-tx".to_owned())
            .spawn(move || {
                let res = std::fs::OpenOptions::new()
                    .write(true)
                    .open(&req_p)
                    .and_then(|mut f| f.write_all(payload.as_bytes()));
                let _ = wtx.send(res);
            })
            .map_err(|e| format!("failed to spawn hook FIFO writer: {e}"))?;
        match wrx.recv_timeout(timeout) {
            Ok(Ok(())) => {
                let _ = wh.join();
            }
            Ok(Err(e)) => {
                let _ = wh.join();
                return Err(format!("dex.hook FIFO write failed: {e}"));
            }
            Err(_) => {
                return Err("dex.hook FIFO write timed out".to_owned());
            }
        }

        let resp_p = resp_fifo.to_path_buf();
        let (rtx, rrx) = mpsc::sync_channel::<std::result::Result<String, String>>(1);
        let rh = std::thread::Builder::new()
            .name("dexrs-hook-rx".to_owned())
            .spawn(move || {
                let res = (|| -> std::result::Result<String, String> {
                    let f = std::fs::File::open(&resp_p)
                        .map_err(|e| format!("open resp.fifo failed: {e}"))?;
                    let mut buf = Vec::new();
                    f.take((MAX_RPC_FRAME_BYTES as u64).saturating_add(1))
                        .read_to_end(&mut buf)
                        .map_err(|e| format!("read resp.fifo failed: {e}"))?;
                    String::from_utf8(buf)
                        .map_err(|e| format!("dex.hook reply is not valid UTF-8: {e}"))
                })();
                let _ = rtx.send(res);
            })
            .map_err(|e| format!("failed to spawn hook FIFO reader: {e}"))?;
        let raw = match rrx.recv_timeout(timeout) {
            Ok(Ok(s)) => {
                let _ = rh.join();
                s
            }
            Ok(Err(e)) => {
                let _ = rh.join();
                return Err(e);
            }
            Err(_) => return Err("dex.hook FIFO read timed out".to_owned()),
        };
        rpc_debug_log("<<", &raw);
        JsonValue::parse_compact(raw.trim())
            .map_err(|e| format!("malformed JSON in dex.hook reply: {e}"))
    }

    /// Returns the shared `0700` `tmpfs` rootfs directory mounted by both `dexrs-vm` and `runidbg`.
    #[must_use]
    pub fn rootfs_dir(&self) -> Option<&Path> {
        Some(self.temp_dir.rootfs_dir())
    }

    /// Returns guest paths pre-mounted into the shared rootfs (e.g. `base.apk`, staged `.so`s)
    /// that `SandboxVfs` should exclude from guest-dropped artifact collection unless overwritten.
    #[must_use]
    pub fn mounted_paths(&self) -> &[String] {
        &self.mounted_paths
    }

    fn captured_stderr(&self) -> String {
        let guard = self
            .stderr_buf
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        String::from_utf8_lossy(&guard).trim().to_owned()
    }

    fn kill_child(&mut self) {
        self.alive = false;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn poke_fifo_nonblocking(path: &Path, for_read: bool) {
        use std::os::unix::fs::OpenOptionsExt as _;
        if let Some(flag) = O_NONBLOCK_FLAG {
            let mut opts = std::fs::OpenOptions::new();
            if for_read {
                opts.read(true);
            } else {
                opts.write(true);
            }
            let _ = opts.custom_flags(flag).open(path);
        }
    }

    /// Repeatedly pokes `fifo_path` (opening the opposite end non-blockingly) in short ticks
    /// until the FIFO worker signals `rx` or finishes, then joins it. If the worker still has
    /// not exited after [`FIFO_UNBLOCK_TIMEOUT`], detaches the handle instead of deadlocking.
    fn unblock_and_join_fifo_worker<T>(
        fifo_path: &Path,
        open_read_end: bool,
        rx: &mpsc::Receiver<T>,
        handle: std::thread::JoinHandle<()>,
    ) {
        let deadline = Instant::now() + FIFO_UNBLOCK_TIMEOUT;
        loop {
            Self::poke_fifo_nonblocking(fifo_path, open_read_end);
            if handle.is_finished() {
                let _ = handle.join();
                return;
            }
            match rx.recv_timeout(FIFO_UNBLOCK_TICK) {
                Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = handle.join();
                    return;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if handle.is_finished() {
                        let _ = handle.join();
                        return;
                    }
                    if Instant::now() >= deadline {
                        drop(handle);
                        return;
                    }
                }
            }
        }
    }

    fn write_fifo_timeout(
        &mut self,
        payload: String,
        timeout: Duration,
    ) -> std::result::Result<(), String> {
        if !self.alive {
            return Err("runidbg-cli subprocess is no longer running".to_owned());
        }
        let path = self.req_fifo.clone();
        let (tx, rx) = mpsc::sync_channel::<std::io::Result<()>>(1);
        let handle = std::thread::Builder::new()
            .name("dexrs-runidbg-tx".to_owned())
            .spawn(move || {
                let res = std::fs::OpenOptions::new()
                    .write(true)
                    .open(&path)
                    .and_then(|mut f| f.write_all(payload.as_bytes()));
                let _ = tx.send(res);
            })
            .map_err(|e| format!("failed to spawn FIFO writer thread: {e}"))?;

        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let step = remaining.min(Duration::from_millis(15));
            match rx.recv_timeout(step) {
                Ok(res) => {
                    let _ = handle.join();
                    return res.map_err(|e| {
                        let detail = self.captured_stderr();
                        if detail.is_empty() {
                            format!("failed writing to runidbg req.fifo: {e}")
                        } else {
                            format!("failed writing to runidbg req.fifo: {e} (stderr: {detail})")
                        }
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = handle.join();
                    return Err("runidbg FIFO writer thread exited unexpectedly".to_owned());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(Some(status)) = self.child.try_wait() {
                        self.alive = false;
                        Self::unblock_and_join_fifo_worker(&self.req_fifo, true, &rx, handle);
                        let detail = self.captured_stderr();
                        return Err(if detail.is_empty() {
                            format!("runidbg-cli exited early with {status}")
                        } else {
                            format!("runidbg-cli exited early with {status}: {detail}")
                        });
                    }
                    if Instant::now() >= deadline {
                        self.kill_child();
                        Self::unblock_and_join_fifo_worker(&self.req_fifo, true, &rx, handle);
                        return Err(format!(
                            "timed out sending RPC request to runidbg-cli after {}ms",
                            timeout.as_millis()
                        ));
                    }
                }
            }
        }
    }

    fn read_fifo_timeout(&mut self, timeout: Duration) -> std::result::Result<String, String> {
        if !self.alive {
            return Err("runidbg-cli subprocess is no longer running".to_owned());
        }
        let path = self.resp_fifo.clone();
        let (tx, rx) = mpsc::sync_channel::<std::result::Result<String, String>>(1);
        let handle = std::thread::Builder::new()
            .name("dexrs-runidbg-rx".to_owned())
            .spawn(move || {
                let res = (|| -> std::result::Result<String, String> {
                    let f = std::fs::File::open(&path)
                        .map_err(|e| format!("open resp.fifo failed: {e}"))?;
                    let mut buf = Vec::new();
                    f.take((MAX_RPC_FRAME_BYTES as u64).saturating_add(1))
                        .read_to_end(&mut buf)
                        .map_err(|e| format!("read resp.fifo failed: {e}"))?;
                    if buf.len() > MAX_RPC_FRAME_BYTES {
                        return Err(format!(
                            "runidbg RPC frame exceeded {MAX_RPC_FRAME_BYTES} byte cap"
                        ));
                    }
                    String::from_utf8(buf)
                        .map_err(|e| format!("runidbg RPC frame is not valid UTF-8: {e}"))
                })();
                let _ = tx.send(res);
            })
            .map_err(|e| format!("failed to spawn FIFO reader thread: {e}"))?;

        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let step = remaining.min(Duration::from_millis(15));
            match rx.recv_timeout(step) {
                Ok(res) => {
                    let _ = handle.join();
                    return res;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = handle.join();
                    return Err("runidbg FIFO reader thread exited unexpectedly".to_owned());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(Some(status)) = self.child.try_wait() {
                        self.alive = false;
                        Self::unblock_and_join_fifo_worker(&self.resp_fifo, false, &rx, handle);
                        let detail = self.captured_stderr();
                        return Err(if detail.is_empty() {
                            format!("runidbg-cli exited unexpectedly with {status}")
                        } else {
                            format!("runidbg-cli exited unexpectedly with {status}: {detail}")
                        });
                    }
                    if Instant::now() >= deadline {
                        self.kill_child();
                        Self::unblock_and_join_fifo_worker(&self.resp_fifo, false, &rx, handle);
                        return Err(format!(
                            "timed out waiting for RPC response from runidbg-cli after {}ms",
                            timeout.as_millis()
                        ));
                    }
                }
            }
        }
    }

    fn alloc_bridge_id(&mut self, value: WireValue) -> u32 {
        let id = self.next_bridge_id;
        self.next_bridge_id = self.next_bridge_id.saturating_add(1).max(1);
        self.obj_handles.insert(id, value);
        id
    }

    fn encode_wire_value(&mut self, v: &WireValue) -> JsonValue {
        match v {
            WireValue::Null(ty) => JsonValue::object([
                ("t", JsonValue::str("null")),
                ("ty", JsonValue::str(ty.as_ref())),
            ]),
            WireValue::Boolean(b) => {
                JsonValue::object([("t", JsonValue::str("bool")), ("v", JsonValue::Bool(*b))])
            }
            WireValue::Byte(b) => JsonValue::object([
                ("t", JsonValue::str("byte")),
                ("v", JsonValue::int(i64::from(*b))),
            ]),
            WireValue::Short(s) => JsonValue::object([
                ("t", JsonValue::str("short")),
                ("v", JsonValue::int(i64::from(*s))),
            ]),
            WireValue::Char(c) => JsonValue::object([
                ("t", JsonValue::str("char")),
                ("v", JsonValue::int(i64::from(*c))),
            ]),
            WireValue::Int(i) => JsonValue::object([
                ("t", JsonValue::str("int")),
                ("v", JsonValue::int(i64::from(*i))),
            ]),
            WireValue::Long(l) => JsonValue::object([
                ("t", JsonValue::str("long")),
                ("v", JsonValue::str(&l.to_string())),
            ]),
            WireValue::Float(bits) => JsonValue::object([
                ("t", JsonValue::str("float")),
                ("bits", JsonValue::int(i64::from(*bits))),
            ]),
            WireValue::Double(bits) => JsonValue::object([
                ("t", JsonValue::str("double")),
                ("bits", JsonValue::str(&bits.to_string())),
            ]),
            WireValue::String(units) => JsonValue::object([
                ("t", JsonValue::str("string")),
                ("v", JsonValue::String(units.to_vec())),
            ]),
            WireValue::Class(desc) => JsonValue::object([
                ("t", JsonValue::str("class")),
                ("ty", JsonValue::str(desc.as_ref())),
            ]),
            WireValue::Array(arr) => match arr {
                WireArray::Byte(xs) => {
                    let mut hex = String::with_capacity(xs.len().saturating_mul(2));
                    for &b in xs {
                        let _ = write!(hex, "{:02x}", b as u8);
                    }
                    JsonValue::object([
                        ("t", JsonValue::str("bytes")),
                        ("hex", JsonValue::str(&hex)),
                    ])
                }
                WireArray::Int(xs) => JsonValue::object([
                    ("t", JsonValue::str("ints")),
                    (
                        "v",
                        JsonValue::Array(
                            xs.iter().map(|&n| JsonValue::int(i64::from(n))).collect(),
                        ),
                    ),
                ]),
                WireArray::Char(xs) => JsonValue::object([
                    ("t", JsonValue::str("chars")),
                    (
                        "v",
                        JsonValue::Array(
                            xs.iter().map(|&u| JsonValue::int(i64::from(u))).collect(),
                        ),
                    ),
                ]),
                WireArray::Long(xs) => JsonValue::object([
                    ("t", JsonValue::str("longs")),
                    (
                        "v",
                        JsonValue::Array(
                            xs.iter().map(|n| JsonValue::str(&n.to_string())).collect(),
                        ),
                    ),
                ]),
                WireArray::Boolean(xs) => JsonValue::object([
                    ("t", JsonValue::str("booleans")),
                    (
                        "v",
                        JsonValue::Array(xs.iter().map(|&b| JsonValue::Bool(b)).collect()),
                    ),
                ]),
                WireArray::Ref { ty, items }
                    if ty.as_ref() == "[Ljava/lang/String;"
                        && items.iter().all(|it| matches!(it, WireValue::String(_))) =>
                {
                    let vals = items
                        .iter()
                        .map(|it| match it {
                            WireValue::String(units) => JsonValue::String(units.to_vec()),
                            _ => JsonValue::Null,
                        })
                        .collect();
                    JsonValue::object([
                        ("t", JsonValue::str("strings")),
                        ("ty", JsonValue::str("[Ljava/lang/String;")),
                        ("v", JsonValue::Array(vals)),
                    ])
                }
                _ => {
                    let id = self.alloc_bridge_id(v.clone());
                    let ty = v.type_descriptor();
                    JsonValue::object([
                        ("t", JsonValue::str("object")),
                        ("ty", JsonValue::str(&ty)),
                        ("bridge_id", JsonValue::int(i64::from(id))),
                    ])
                }
            },
            WireValue::Object { ty, .. } | WireValue::Unknown { ty, .. } => {
                let id = self.alloc_bridge_id(v.clone());
                JsonValue::object([
                    ("t", JsonValue::str("object")),
                    ("ty", JsonValue::str(ty.as_ref())),
                    ("bridge_id", JsonValue::int(i64::from(id))),
                ])
            }
        }
    }

    fn decode_wire_value(&self, val: &JsonValue, expected_ty: Option<&str>) -> Option<WireValue> {
        let tag = val.get("t")?.as_string()?;
        match tag.as_str() {
            "null" => {
                let ty = val
                    .get("ty")
                    .and_then(JsonValue::as_string)
                    .or_else(|| expected_ty.map(str::to_owned))
                    .unwrap_or_else(|| "Ljava/lang/Object;".to_owned());
                Some(WireValue::Null(ty.into_boxed_str()))
            }
            "bool" => Some(WireValue::Boolean(
                val.get("v").and_then(JsonValue::as_bool).unwrap_or(false),
            )),
            "byte" => Some(WireValue::Byte(
                val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as i8,
            )),
            "short" => Some(WireValue::Short(
                val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as i16,
            )),
            "char" => Some(WireValue::Char(
                val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as u16,
            )),
            "int" => Some(WireValue::Int(
                val.get("v").and_then(JsonValue::as_i64).unwrap_or(0) as i32,
            )),
            "long" => {
                let n = if let Some(s) = val.get("v").and_then(JsonValue::as_string) {
                    s.parse::<i64>().unwrap_or(0)
                } else {
                    val.get("v").and_then(JsonValue::as_i64).unwrap_or(0)
                };
                Some(WireValue::Long(n))
            }
            "float" => {
                let bits = if let Some(b) = val.get("bits").and_then(JsonValue::as_u64) {
                    b as u32
                } else if let Some(JsonValue::Number(s)) = val.get("v") {
                    s.parse::<f32>().map_or(0, f32::to_bits)
                } else {
                    0
                };
                Some(WireValue::Float(bits))
            }
            "double" => {
                let bits = if let Some(s) = val.get("bits").and_then(JsonValue::as_string) {
                    s.parse::<u64>().unwrap_or(0)
                } else if let Some(b) = val.get("bits").and_then(JsonValue::as_u64) {
                    b
                } else if let Some(JsonValue::Number(s)) = val.get("v") {
                    s.parse::<f64>().map_or(0, f64::to_bits)
                } else {
                    0
                };
                Some(WireValue::Double(bits))
            }
            "string" => match val.get("v") {
                Some(JsonValue::String(units)) => Some(WireValue::String(units.clone().into())),
                _ => Some(WireValue::Null("Ljava/lang/String;".into())),
            },
            "bytes" => {
                let hex = val
                    .get("hex")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                let bytes = decode_hex_bytes(&hex).unwrap_or_default();
                Some(WireValue::Array(WireArray::Byte(
                    bytes.into_iter().map(|b| b as i8).collect(),
                )))
            }
            "booleans" => {
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .map(|el| el.as_bool().unwrap_or(false))
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Boolean(items)))
            }
            "strings" => {
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .map(|el| match el {
                                JsonValue::String(units) => WireValue::String(units.clone().into()),
                                _ => WireValue::Null("Ljava/lang/String;".into()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Ref {
                    ty: "[Ljava/lang/String;".into(),
                    items,
                }))
            }
            "ints" => {
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .map(|el| el.as_i64().unwrap_or(0) as i32)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Int(items)))
            }
            "chars" => {
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .map(|el| el.as_i64().unwrap_or(0) as u16)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Char(items)))
            }
            "longs" => {
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .map(|el| {
                                el.as_string()
                                    .and_then(|s| s.parse::<i64>().ok())
                                    .or_else(|| el.as_i64())
                                    .unwrap_or(0)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Long(items)))
            }
            "object_array" => {
                let ty = val
                    .get("ty")
                    .and_then(JsonValue::as_string)
                    .or_else(|| expected_ty.map(str::to_owned))
                    .unwrap_or_else(|| "[Ljava/lang/Object;".to_owned());
                let elem_ty = ty.strip_prefix('[').unwrap_or("Ljava/lang/Object;");
                let items = val
                    .get("v")
                    .map(|arr| {
                        arr.items()
                            .iter()
                            .filter_map(|el| self.decode_wire_value(el, Some(elem_ty)))
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WireValue::Array(WireArray::Ref {
                    ty: ty.into(),
                    items,
                }))
            }
            "object" => {
                if let Some(bid) = val
                    .get("bridge_id")
                    .and_then(JsonValue::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                {
                    if let Some(existing) = self.obj_handles.get(&bid) {
                        return Some(existing.clone());
                    }
                }
                let ty = val
                    .get("ty")
                    .and_then(JsonValue::as_string)
                    .or_else(|| expected_ty.map(str::to_owned))
                    .unwrap_or_else(|| "Ljava/lang/Object;".to_owned());
                Some(WireValue::Unknown {
                    ty: normalize_dex_class_desc(&ty).into_boxed_str(),
                    receiver: false,
                })
            }
            _ => None,
        }
    }

    /// Imports guest files that native code wrote into `runidbg`'s VFS (announced via
    /// `vfsExports` on a `jni_callback`) into the dexrs sandbox VFS.
    fn import_guest_vfs_exports(&mut self, msg: &JsonValue, vm: &mut dyn JniVmView) {
        let Some(exports) = msg.get("vfsExports") else {
            return;
        };
        let dex_dump_dir = self.temp_dir.dex_dump_dir().to_path_buf();
        let Ok(canonical_dump_dir) = std::fs::canonicalize(&dex_dump_dir) else {
            return;
        };
        for item in exports.items() {
            let Some(guest) = item.get("path").and_then(JsonValue::as_string) else {
                continue;
            };
            let Some(host) = item.get("host_path").and_then(JsonValue::as_string) else {
                continue;
            };
            let Some(bytes) = read_and_unlink_dex_dump(&dex_dump_dir, &canonical_dump_dir, &host)
            else {
                continue;
            };
            if vm.vfs_import(&guest, &bytes) {
                self.synced_vfs.insert(guest.clone(), bytes);
            }
        }
    }

    fn dispatch_jni_callback(&mut self, msg: &JsonValue, vm: &mut dyn JniVmView) -> JsonValue {
        let kind = msg
            .get("kind")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let class_raw = msg
            .get("className")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let class_desc = normalize_dex_class_desc(&class_raw);
        let name = msg
            .get("name")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let sig = msg
            .get("sig")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let is_static = msg
            .get("isStatic")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);

        let this_wire = msg
            .get("thisBridgeId")
            .and_then(JsonValue::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .and_then(|bid| self.obj_handles.get(&bid).cloned())
            .or_else(|| {
                let raw_ref = msg.get("thisObj").and_then(JsonValue::as_u64).unwrap_or(0);
                (raw_ref != 0).then(|| WireValue::Unknown {
                    ty: class_desc.clone().into_boxed_str(),
                    receiver: true,
                })
            });

        let raw_args = msg.get("args").map(JsonValue::items).unwrap_or_default();

        if kind == "FindClass" {
            let exists = vm.has_class(&class_desc);
            return JsonValue::object([
                ("op", JsonValue::str("jni_result")),
                ("ok", JsonValue::Bool(true)),
                (
                    "value",
                    JsonValue::object([
                        ("t", JsonValue::str("bool")),
                        ("v", JsonValue::Bool(exists)),
                    ]),
                ),
            ]);
        }

        if kind == "NewObject" {
            let mut decoded = Vec::with_capacity(raw_args.len());
            for a in raw_args {
                decoded.push(
                    self.decode_wire_value(a, None)
                        .unwrap_or_else(|| WireValue::Null("Ljava/lang/Object;".into())),
                );
            }
            return match vm.new_object(&class_desc, &sig, &decoded) {
                Ok(val) => {
                    let encoded = self.encode_wire_value(&val);
                    JsonValue::object([
                        ("op", JsonValue::str("jni_result")),
                        ("ok", JsonValue::Bool(true)),
                        ("value", encoded),
                    ])
                }
                Err(r) => JsonValue::object([
                    ("op", JsonValue::str("jni_result")),
                    ("ok", JsonValue::Bool(false)),
                    ("error", JsonValue::str(&r.to_string())),
                ]),
            };
        }

        if kind.starts_with("Get") && kind.ends_with("Field") {
            let static_flag = is_static || kind.starts_with("GetStatic");
            let recv = (!static_flag).then_some(this_wire.as_ref()).flatten();
            return match vm.get_field(&class_desc, &name, &sig, static_flag, recv) {
                Ok(val) => {
                    let encoded = self.encode_wire_value(&val);
                    JsonValue::object([
                        ("op", JsonValue::str("jni_result")),
                        ("ok", JsonValue::Bool(true)),
                        ("value", encoded),
                    ])
                }
                Err(r) => JsonValue::object([
                    ("op", JsonValue::str("jni_result")),
                    ("ok", JsonValue::Bool(false)),
                    ("error", JsonValue::str(&r.to_string())),
                ]),
            };
        }

        if kind.starts_with("Set") && kind.ends_with("Field") {
            let static_flag = is_static || kind.starts_with("SetStatic");
            let recv = (!static_flag).then_some(this_wire.as_ref()).flatten();
            let field_val = raw_args
                .first()
                .and_then(|v| self.decode_wire_value(v, Some(&sig)))
                .unwrap_or_else(|| WireValue::Null("Ljava/lang/Object;".into()));
            return match vm.set_field(&class_desc, &name, &sig, static_flag, recv, &field_val) {
                Ok(()) => JsonValue::object([
                    ("op", JsonValue::str("jni_result")),
                    ("ok", JsonValue::Bool(true)),
                    ("value", JsonValue::object([("t", JsonValue::str("void"))])),
                ]),
                Err(r) => JsonValue::object([
                    ("op", JsonValue::str("jni_result")),
                    ("ok", JsonValue::Bool(false)),
                    ("error", JsonValue::str(&r.to_string())),
                ]),
            };
        }

        // Default: Call*Method / CallStatic*Method / CallNonvirtual*Method
        let static_flag = is_static || kind.starts_with("CallStatic");
        let mut decoded = Vec::with_capacity(raw_args.len() + usize::from(!static_flag));
        if !static_flag {
            decoded.push(this_wire.unwrap_or_else(|| WireValue::Unknown {
                ty: class_desc.clone().into_boxed_str(),
                receiver: true,
            }));
        }
        for a in raw_args {
            decoded.push(
                self.decode_wire_value(a, None)
                    .unwrap_or_else(|| WireValue::Null("Ljava/lang/Object;".into())),
            );
        }
        match vm.call_method(&class_desc, &name, &sig, static_flag, &decoded) {
            Ok(Some(val)) => {
                let encoded = self.encode_wire_value(&val);
                JsonValue::object([
                    ("op", JsonValue::str("jni_result")),
                    ("ok", JsonValue::Bool(true)),
                    ("value", encoded),
                ])
            }
            Ok(None) => JsonValue::object([
                ("op", JsonValue::str("jni_result")),
                ("ok", JsonValue::Bool(true)),
                ("value", JsonValue::object([("t", JsonValue::str("void"))])),
            ]),
            Err(r) => JsonValue::object([
                ("op", JsonValue::str("jni_result")),
                ("ok", JsonValue::Bool(false)),
                ("error", JsonValue::str(&r.to_string())),
            ]),
        }
    }

    fn stage_vfs_host_file(&self, bytes: &[u8]) -> std::result::Result<StagedVfsFile, String> {
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};

        let vfs_dir = self.temp_dir.path().join("vfs");
        match std::fs::symlink_metadata(&vfs_dir) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.file_type().is_dir() => {}
            Ok(_) => {
                return Err(format!(
                    "runidbg VFS staging directory `{}` is not a regular directory",
                    vfs_dir.display()
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut dir_builder = std::fs::DirBuilder::new();
                dir_builder.mode(0o700);
                dir_builder
                    .create(&vfs_dir)
                    .map_err(|ce| format!("cannot create runidbg VFS staging dir: {ce}"))?;
            }
            Err(e) => {
                return Err(format!("cannot stat runidbg VFS staging dir: {e}"));
            }
        }

        let pid = std::process::id();
        for _ in 0..16 {
            let seq = RUNIDBG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let cand = vfs_dir.join(format!("vfs-{pid}-{seq}.bin"));
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true).mode(0o600);
            match opts.open(&cand) {
                Ok(mut file) => {
                    let staged = StagedVfsFile(cand);
                    file.write_all(bytes)
                        .and_then(|()| file.flush())
                        .map_err(|e| format!("failed writing staged VFS file: {e}"))?;
                    drop(file);
                    return Ok(staged);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    return Err(format!("failed creating staged VFS file: {e}"));
                }
            }
        }
        Err("failed to allocate unique runidbg VFS staging file after 16 attempts".to_owned())
    }

    fn send_vfs_op(&mut self, req: &JsonValue, path: &str, op_name: &str) -> Result<(), Refusal> {
        if let Err(err) = self.write_fifo_timeout(req.to_json(), RPC_TIMEOUT) {
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "runidbg:vfs".to_owned(),
                name: path.to_owned(),
                descriptor: "()V".to_owned(),
                reason: format!("runidbg VFS `{op_name}` request failed: {err}"),
                caller: None,
                suggested_mock: "verify Java-dropped VFS file path and size".to_owned(),
            });
            return Err(
                Refusal::new(Reason::Unmodelled, "runidbg VFS sync transport error")
                    .with_message(self.last_diag_summary()),
            );
        }
        let raw = match self.read_fifo_timeout(RPC_TIMEOUT) {
            Ok(v) => v,
            Err(err) => {
                self.bridge_diagnostics.push(MissingEnv {
                    kind: MissingEnvKind::NativeMethod,
                    class: "runidbg:vfs".to_owned(),
                    name: path.to_owned(),
                    descriptor: "()V".to_owned(),
                    reason: format!("runidbg VFS `{op_name}` response failed: {err}"),
                    caller: None,
                    suggested_mock: "verify Java-dropped VFS file path and size".to_owned(),
                });
                return Err(
                    Refusal::new(Reason::Unmodelled, "runidbg VFS sync response error")
                        .with_message(self.last_diag_summary()),
                );
            }
        };
        let parsed = JsonValue::parse_compact(raw.trim()).map_err(|_| {
            Refusal::new(
                Reason::Unmodelled,
                "malformed JSON in runidbg VFS sync response",
            )
        })?;
        let op = parsed
            .get("op")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        if op != "vfs_result" || parsed.get("ok").and_then(JsonValue::as_bool) != Some(true) {
            let err = parsed
                .get("error")
                .and_then(JsonValue::as_string)
                .unwrap_or_else(|| format!("unexpected {op_name} reply op `{op}`"));
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "runidbg:vfs".to_owned(),
                name: path.to_owned(),
                descriptor: "()V".to_owned(),
                reason: format!("runidbg VFS `{op_name}` failed: {err}"),
                caller: None,
                suggested_mock: "verify Java-dropped VFS file path and size".to_owned(),
            });
            return Err(Refusal::new(Reason::Unmodelled, "runidbg VFS sync failed")
                .with_message(self.last_diag_summary()));
        }
        Ok(())
    }

    /// Mirrors any new, modified, or deleted Java-dropped VFS files from `dexrs-vm` into
    /// `runidbg`'s VFS, skipping cloning in O(1) when [`JniVmView::vfs_generation`] is unchanged,
    /// staging payloads larger than [`MAX_INLINE_VFS_SYNC_BYTES`] via host files so JSON-RPC
    /// frames never approach [`MAX_RPC_FRAME_BYTES`], and recording [`MissingEnv`] diagnostics
    /// whenever [`MAX_VFS_SYNC_FILES`] or [`MAX_VFS_SYNC_TOTAL_BYTES`] caps drop a file.
    fn sync_vfs(&mut self, vm: &dyn JniVmView) -> Result<(), Refusal> {
        // Unified tmpfs rootfs fast path: regular files & directories are already shared in real
        // time on `rootfs/` with zero IPC and zero caps. Only sync whiteouts and unlinked FD
        // snapshots (`/proc/self/fd/<N>`).
        if let Some(rw_root) = vm.vfs_rw_root() {
            for w in vm.vfs_whiteouts() {
                if self.synced_whiteouts.insert(w.clone()) {
                    let req = JsonValue::object([
                        ("op", JsonValue::str("vfs_hide")),
                        ("path", JsonValue::str(&w)),
                    ]);
                    self.send_vfs_op(&req, &w, "vfs_hide")?;
                }
            }
            for (fd, _orig, bytes) in vm.vfs_open_fds() {
                if self.synced_fd_lens.get(&fd) == Some(&bytes.len()) {
                    continue;
                }
                let fd_dir = rw_root.join("proc/self/fd");
                if std::fs::create_dir_all(&fd_dir).is_ok() {
                    let _ = std::fs::write(fd_dir.join(fd.to_string()), &bytes);
                    self.synced_fd_lens.insert(fd, bytes.len());
                }
            }
            return Ok(());
        }

        let vfs_gen = vm.vfs_generation();
        if vfs_gen != 0 && vfs_gen == self.synced_vfs_gen {
            return Ok(());
        }

        let files = vm.vfs_files();
        if files.is_empty() && self.synced_vfs.is_empty() {
            self.synced_vfs_gen = vfs_gen;
            return Ok(());
        }

        // 1. Propagate deletions from Java VFS to runidbg before writing updates.
        let current_paths: BTreeSet<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        let deleted_paths: Vec<String> = self
            .synced_vfs
            .keys()
            .filter(|k| !current_paths.contains(k.as_str()))
            .cloned()
            .collect();
        for path in deleted_paths {
            let req = JsonValue::object([
                ("op", JsonValue::str("vfs_unlink")),
                ("path", JsonValue::str(&path)),
            ]);
            self.send_vfs_op(&req, &path, "vfs_unlink")?;
            self.synced_vfs.remove(&path);
        }

        // 2. Propagate new and modified files within count & cumulative byte caps.
        let total_files = files.len();
        let mut count: usize = 0;
        let mut total_bytes: usize = 0;
        for (idx, (path, bytes)) in files.into_iter().enumerate() {
            if count >= MAX_VFS_SYNC_FILES {
                let omitted = total_files.saturating_sub(idx);
                if self.bridge_diagnostics.len() < dexrs_vm::MAX_MISSING_ENV {
                    self.bridge_diagnostics.push(MissingEnv {
                        kind: MissingEnvKind::NativeMethod,
                        class: "runidbg:vfs".to_owned(),
                        name: path,
                        descriptor: "()V".to_owned(),
                        reason: format!(
                            "Java VFS file skipped during runidbg sync: exceeded {MAX_VFS_SYNC_FILES} file cap ({omitted} file(s) omitted)"
                        ),
                        caller: None,
                        suggested_mock:
                            "reduce Java-dropped VFS file count or inspect captured_artifacts directly"
                                .to_owned(),
                    });
                }
                break;
            }
            let next_total = total_bytes.checked_add(bytes.len());
            if next_total.is_none_or(|n| n > MAX_VFS_SYNC_TOTAL_BYTES) {
                if self.bridge_diagnostics.len() < dexrs_vm::MAX_MISSING_ENV {
                    self.bridge_diagnostics.push(MissingEnv {
                        kind: MissingEnvKind::NativeMethod,
                        class: "runidbg:vfs".to_owned(),
                        name: path,
                        descriptor: "()V".to_owned(),
                        reason: format!(
                            "Java VFS file ({} bytes) skipped during runidbg sync: cumulative size exceeds {MAX_VFS_SYNC_TOTAL_BYTES} byte cap",
                            bytes.len()
                        ),
                        caller: None,
                        suggested_mock:
                            "reduce Java-dropped VFS payload size or inspect captured_artifacts directly"
                                .to_owned(),
                    });
                }
                continue;
            }
            count += 1;
            total_bytes = next_total.unwrap_or(MAX_VFS_SYNC_TOTAL_BYTES);

            if self
                .synced_vfs
                .get(&path)
                .is_some_and(|prev| prev == &bytes)
            {
                continue;
            }

            if bytes.len() <= MAX_INLINE_VFS_SYNC_BYTES {
                let req = JsonValue::object([
                    ("op", JsonValue::str("vfs_write")),
                    ("path", JsonValue::str(&path)),
                    ("b64", JsonValue::str(&encode_base64(&bytes))),
                ]);
                self.send_vfs_op(&req, &path, "vfs_write")?;
            } else {
                let staged = match self.stage_vfs_host_file(&bytes) {
                    Ok(s) => s,
                    Err(err) => {
                        self.bridge_diagnostics.push(MissingEnv {
                            kind: MissingEnvKind::NativeMethod,
                            class: "runidbg:vfs".to_owned(),
                            name: path,
                            descriptor: "()V".to_owned(),
                            reason: format!("runidbg VFS host staging failed: {err}"),
                            caller: None,
                            suggested_mock: "verify temporary directory space and permissions"
                                .to_owned(),
                        });
                        return Err(Refusal::new(
                            Reason::Unmodelled,
                            "runidbg VFS host staging error",
                        )
                        .with_message(self.last_diag_summary()));
                    }
                };
                let req = JsonValue::object([
                    ("op", JsonValue::str("vfs_write_host")),
                    ("path", JsonValue::str(&path)),
                    (
                        "host_path",
                        JsonValue::str(&staged.path().to_string_lossy()),
                    ),
                ]);
                let op_res = self.send_vfs_op(&req, &path, "vfs_write_host");
                drop(staged);
                op_res?;
            }
            self.synced_vfs.insert(path, bytes);
        }
        self.synced_vfs_gen = vfs_gen;
        Ok(())
    }

    /// Sends `request_json` to `req.fifo` and pumps `resp.fifo`, servicing any re-entrant
    /// `jni_callback` messages via `vm` until `expected_op` arrives.
    fn round_trip_with_callbacks(
        &mut self,
        request_json: String,
        expected_op: &str,
        vm: &mut dyn JniVmView,
    ) -> std::result::Result<JsonValue, String> {
        rpc_debug_log(">>", &request_json);
        self.write_fifo_timeout(request_json, RPC_TIMEOUT)?;
        for _ in 0..=MAX_JNI_CALLBACKS_PER_CALL {
            let raw = self.read_fifo_timeout(RPC_TIMEOUT)?;
            rpc_debug_log("<<", &raw);
            let parsed = JsonValue::parse_compact(raw.trim())
                .map_err(|e| format!("malformed JSON from runidbg bridge: {e}"))?;
            let op = parsed
                .get("op")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if op == "jni_callback" {
                if vm.vfs_rw_root().is_none() {
                    self.import_guest_vfs_exports(&parsed, vm);
                }
                let mut reply = self.dispatch_jni_callback(&parsed, vm);
                // Bundle any newly added whiteouts onto the callback reply so native code sees
                // them immediately on resume (re-entrancy-safe via `with_uc` in runidbg).
                let new_whiteouts: Vec<JsonValue> = vm
                    .vfs_whiteouts()
                    .into_iter()
                    .filter(|w| self.synced_whiteouts.insert(w.clone()))
                    .map(|w| JsonValue::str(&w))
                    .collect();
                if !new_whiteouts.is_empty() {
                    if let JsonValue::Object(ref mut fields) = reply {
                        fields.push(("whiteouts".to_owned(), JsonValue::Array(new_whiteouts)));
                    }
                }
                self.write_fifo_timeout(reply.to_json(), RPC_TIMEOUT)?;
                continue;
            }
            if op == expected_op {
                if vm.vfs_rw_root().is_none() {
                    self.import_guest_vfs_exports(&parsed, vm);
                }
                return Ok(parsed);
            }
            return Err(format!(
                "unexpected RPC op `{op}` from runidbg bridge (expected `{expected_op}`)"
            ));
        }
        Err(format!(
            "exceeded maximum {MAX_JNI_CALLBACKS_PER_CALL} JNI callbacks in a single native call"
        ))
    }

    /// Scans guest ARM64 memory for valid `dex\n035`–`041` payloads, verifies each dumped file
    /// stays strictly inside `dex_dumps/`, validates header magic + Adler-32 in Rust as
    /// defense-in-depth, unlinks each temporary dump immediately, and appends bounded
    /// [`EvalArtifactKind::DynamicDex`] entries to [`Self::captured_artifacts`].
    fn scan_guest_dexes(&mut self) {
        if !self.alive
            || self.captured_artifacts.len() >= MAX_GUEST_DEX_ARTIFACTS
            || self.captured_artifact_bytes >= MAX_GUEST_DEX_TOTAL_BYTES
        {
            return;
        }
        let req = JsonValue::object([("op", JsonValue::str("scan_dex"))]);
        if self
            .write_fifo_timeout(req.to_json(), SCAN_DEX_TIMEOUT)
            .is_err()
        {
            return;
        }
        let Ok(raw) = self.read_fifo_timeout(SCAN_DEX_TIMEOUT) else {
            return;
        };
        let Ok(parsed) = JsonValue::parse_compact(raw.trim()) else {
            return;
        };
        if parsed.get("op").and_then(JsonValue::as_string).as_deref() != Some("scan_dex_result")
            || parsed.get("ok").and_then(JsonValue::as_bool) != Some(true)
        {
            return;
        }
        let Some(dexes) = parsed.get("dexes") else {
            return;
        };
        self.ingest_scanned_dexes(dexes);
    }

    /// Ingests a `scanGuestDexes()` JSON array (either from `scan_dex_result` or `script_done`),
    /// verifying each dumped file stays inside `dex_dumps/`, validating header magic + Adler-32 in
    /// Rust, unlinking each temporary dump, and appending bounded [`EvalArtifactKind::DynamicDex`]
    /// entries to [`Self::captured_artifacts`].
    pub(crate) fn ingest_scanned_dexes(&mut self, dexes: &JsonValue) {
        let dex_dump_dir = self.temp_dir.dex_dump_dir();
        let Ok(canonical_dump_dir) = std::fs::canonicalize(dex_dump_dir) else {
            return;
        };

        for item in dexes.items() {
            let Some(host_path) = item.get("host_path").and_then(JsonValue::as_string) else {
                continue;
            };
            let Some(bytes) =
                read_and_unlink_dex_dump(dex_dump_dir, &canonical_dump_dir, &host_path)
            else {
                continue;
            };
            if self.captured_artifacts.len() >= MAX_GUEST_DEX_ARTIFACTS {
                continue;
            }
            let Some(next_total) = self.captured_artifact_bytes.checked_add(bytes.len()) else {
                continue;
            };
            if next_total > MAX_GUEST_DEX_TOTAL_BYTES {
                continue;
            }
            if verify_dex_adler32(&bytes).is_none() {
                continue;
            }
            let addr = item
                .get("addr")
                .and_then(JsonValue::as_string)
                .map_or_else(|| "0x0".to_owned(), |a| sanitize_dex_addr(&a));
            let art_path = format!("runidbg-mem-{addr}.dex");
            if self
                .captured_artifacts
                .iter()
                .any(|existing| existing.path.as_ref() == art_path || existing.bytes == bytes)
            {
                continue;
            }
            self.captured_artifact_bytes = next_total;
            self.captured_artifacts.push(EvalArtifact {
                kind: EvalArtifactKind::DynamicDex,
                path: art_path.into_boxed_str(),
                bytes,
            });
        }
    }
}

#[cfg(unix)]
impl JniBridgeHost for RunidbgBridge {
    fn load_library(
        &mut self,
        name_or_path: &str,
        is_path: bool,
        vm: &mut dyn JniVmView,
    ) -> Result<(), Refusal> {
        // When `System.load(path)` / `Runtime.load(path)` targets an ELF written by Java into
        // the sandbox VFS (including unlinked `/proc/.../fd/<N>` descriptors), stage those
        // decrypted bytes into `libs/` and load them instead of any encrypted APK stub.
        let mut vfs_staged_name: Option<String> = None;
        if is_path {
            let vfs_match = vm
                .vfs_files()
                .into_iter()
                .find(|(p, bytes)| p == name_or_path && bytes.starts_with(b"\x7fELF"));
            if let Some((_, bytes)) = vfs_match {
                let staged_name =
                    normalize_library_filename(name_or_path, true).unwrap_or_else(|| {
                        let tail = name_or_path.rsplit('/').next().unwrap_or("vfs");
                        let clean: String = tail
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                            .collect();
                        format!(
                            "libvfs_{}.so",
                            if clean.is_empty() { "mem" } else { &clean }
                        )
                    });
                let dst = self.temp_dir.path().join("libs").join(&staged_name);
                if std::fs::write(&dst, &bytes).is_err() {
                    return Err(Refusal::new(
                        Reason::Unmodelled,
                        "failed to stage VFS native library",
                    ));
                }
                self.staged_libs.insert(staged_name.clone());
                vfs_staged_name = Some(staged_name);
            }
        }

        let Some(lib_name) =
            vfs_staged_name.or_else(|| normalize_library_filename(name_or_path, is_path))
        else {
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "Ljava/lang/System;".to_owned(),
                name: if is_path { "load" } else { "loadLibrary" }.to_owned(),
                descriptor: "(Ljava/lang/String;)V".to_owned(),
                reason: format!("invalid native library name `{name_or_path}`"),
                caller: None,
                suggested_mock: format!(
                    "ensure `{name_or_path}` is a valid arm64-v8a .so library in the APK"
                ),
            });
            return Err(
                Refusal::new(Reason::Unmodelled, "invalid native library name")
                    .with_message(self.last_diag_summary()),
            );
        };
        if !self.staged_libs.contains(&lib_name) {
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "Ljava/lang/System;".to_owned(),
                name: if is_path { "load" } else { "loadLibrary" }.to_owned(),
                descriptor: "(Ljava/lang/String;)V".to_owned(),
                reason: format!("native library `{lib_name}` not found in APK lib/arm64-v8a/"),
                caller: None,
                suggested_mock: format!("provide lib/arm64-v8a/{lib_name} in the APK"),
            });
            return Err(
                Refusal::new(Reason::Unmodelled, "native library not found in APK")
                    .with_message(self.last_diag_summary()),
            );
        }

        self.sync_vfs(vm)?;

        let req = JsonValue::object([
            ("op", JsonValue::str("load")),
            ("lib", JsonValue::str(&lib_name)),
        ]);
        let resp = match self.round_trip_with_callbacks(req.to_json(), "load_result", vm) {
            Ok(v) => v,
            Err(err) => {
                self.bridge_diagnostics.push(MissingEnv {
                    kind: MissingEnvKind::NativeMethod,
                    class: "Ljava/lang/System;".to_owned(),
                    name: "loadLibrary".to_owned(),
                    descriptor: "(Ljava/lang/String;)V".to_owned(),
                    reason: format!("runidbg failed loading `{lib_name}`: {err}"),
                    caller: None,
                    suggested_mock: format!("check runidbg-cli compatibility with `{lib_name}`"),
                });
                return Err(Refusal::new(
                    Reason::Unmodelled,
                    "runidbg failed to load native library",
                )
                .with_message(self.last_diag_summary()));
            }
        };

        if resp.get("ok").and_then(JsonValue::as_bool) == Some(true) {
            Ok(())
        } else {
            let err = resp
                .get("error")
                .and_then(JsonValue::as_string)
                .unwrap_or_else(|| "unknown load error".to_owned());
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "Ljava/lang/System;".to_owned(),
                name: "loadLibrary".to_owned(),
                descriptor: "(Ljava/lang/String;)V".to_owned(),
                reason: format!("runidbg load `{lib_name}` failed: {err}"),
                caller: None,
                suggested_mock: format!("inspect JNI_OnLoad / dependencies of `{lib_name}`"),
            });
            Err(
                Refusal::new(Reason::Unmodelled, "runidbg native library load failed")
                    .with_message(self.last_diag_summary()),
            )
        }
    }

    fn call_native(
        &mut self,
        call: &NativeCall,
        vm: &mut dyn JniVmView,
    ) -> Result<Option<WireValue>, Refusal> {
        self.sync_vfs(vm)?;

        let jni_class = dex_class_to_slash(&call.class);
        let encoded_args: Vec<JsonValue> = call
            .args
            .iter()
            .map(|a| self.encode_wire_value(a))
            .collect();
        let req = JsonValue::object([
            ("op", JsonValue::str("call_native")),
            ("class", JsonValue::str(&jni_class)),
            ("name", JsonValue::str(&call.name)),
            ("sig", JsonValue::str(&call.descriptor)),
            ("is_static", JsonValue::Bool(call.is_static)),
            ("args", JsonValue::Array(encoded_args)),
        ]);

        let resp = match self.round_trip_with_callbacks(req.to_json(), "call_result", vm) {
            Ok(v) => v,
            Err(err) => {
                self.bridge_diagnostics.push(MissingEnv {
                    kind: MissingEnvKind::NativeMethod,
                    class: call.class.clone(),
                    name: call.name.clone(),
                    descriptor: call.descriptor.clone(),
                    reason: format!("runidbg native call failed: {err}"),
                    caller: None,
                    suggested_mock: format!(
                        "--mock {}->{}{}=<value>",
                        call.class, call.name, call.descriptor
                    ),
                });
                return Err(Refusal::new(
                    Reason::Unmodelled,
                    "runidbg native call transport error",
                )
                .with_message(self.last_diag_summary()));
            }
        };

        if resp.get("ok").and_then(JsonValue::as_bool) != Some(true) {
            let err = resp
                .get("error")
                .and_then(JsonValue::as_string)
                .unwrap_or_else(|| "native call failed".to_owned());
            self.bridge_diagnostics.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: call.class.clone(),
                name: call.name.clone(),
                descriptor: call.descriptor.clone(),
                reason: format!("runidbg native call error: {err}"),
                caller: None,
                suggested_mock: format!(
                    "--mock {}->{}{}=<value>",
                    call.class, call.name, call.descriptor
                ),
            });
            return Err(
                Refusal::new(Reason::Unmodelled, "runidbg native call failed")
                    .with_message(self.last_diag_summary()),
            );
        }

        let ret_ty = call.descriptor.rsplit_once(')').map_or("V", |(_, r)| r);
        if ret_ty == "V" {
            return Ok(None);
        }
        let Some(val_json) = resp.get("value") else {
            return Ok(None);
        };
        Ok(self.decode_wire_value(val_json, Some(ret_ty)))
    }

    fn take_diagnostics(&mut self) -> Vec<MissingEnv> {
        let mut out = std::mem::take(&mut self.bridge_diagnostics);
        if !self.alive {
            return out;
        }
        let req = JsonValue::object([("op", JsonValue::str("diag"))]);
        if self
            .write_fifo_timeout(req.to_json(), Duration::from_secs(3))
            .is_err()
        {
            return out;
        }
        let Ok(raw) = self.read_fifo_timeout(Duration::from_secs(3)) else {
            return out;
        };
        let Ok(parsed) = JsonValue::parse_compact(raw.trim()) else {
            return out;
        };
        if let Some(report) = parsed.get("report") {
            collect_runidbg_diag_report(report, &mut out);
        }
        if let Some(regs) = parsed.get("registeredNatives") {
            collect_registered_natives(
                regs,
                &mut self.seen_registered_natives,
                &mut self.captured_events,
            );
        }
        out
    }

    fn take_artifacts(&mut self) -> Vec<EvalArtifact> {
        self.scan_guest_dexes();
        self.sweep_rootfs_artifacts();
        std::mem::take(&mut self.captured_artifacts)
    }

    fn take_events(&mut self) -> Vec<dexrs_plugin::EvalCapturedEvent> {
        std::mem::take(&mut self.captured_events)
    }
}

#[cfg(unix)]
impl Drop for RunidbgBridge {
    fn drop(&mut self) {
        if self.alive {
            let quit = JsonValue::object([("op", JsonValue::str("quit"))]).to_json();
            let _ = self.write_fifo_timeout(quit, QUIT_TIMEOUT);
            let deadline = Instant::now() + Duration::from_millis(200);
            while Instant::now() < deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    self.alive = false;
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Always kill and reap the child if it has not already exited so no zombie process
        // can remain before joining `stderr_thread` and removing `temp_dir`.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            self.kill_child();
        }
        if let Some(t) = self.stderr_thread.take() {
            let _ = t.join();
        }
        if let Some(t) = self.stdout_thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(unix)]
fn sweep_rootfs_dir_into(
    rootfs: &Path,
    mounted_paths: &[String],
    staged_libs: &BTreeSet<String>,
    out: &mut Vec<EvalArtifact>,
    total_bytes: &mut usize,
) {
    const MAX_SWEEP_DEPTH: usize = 16;
    const MAX_SWEEP_FILES: usize = MAX_VFS_SYNC_FILES;

    let mut stack: Vec<(PathBuf, String, usize)> = vec![(rootfs.to_path_buf(), String::new(), 0)];
    let mut visited = 0usize;
    while let Some((dir, rel_prefix, depth)) = stack.pop() {
        if depth > MAX_SWEEP_DEPTH || visited >= MAX_SWEEP_FILES {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<std::fs::DirEntry> = rd.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            if visited >= MAX_SWEEP_FILES {
                break;
            }
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let guest_path = if rel_prefix.is_empty() {
                format!("/{name}")
            } else {
                format!("{rel_prefix}/{name}")
            };
            if meta.file_type().is_dir() {
                stack.push((entry.path(), guest_path, depth + 1));
                continue;
            }
            if !meta.file_type().is_file() {
                continue;
            }
            // Skip pre-mounted base.apk and staged native libraries copied into /data/local/tmp.
            if mounted_paths.iter().any(|m| m == &guest_path) {
                continue;
            }
            if let Some(lib_name) = guest_path.strip_prefix("/data/local/tmp/") {
                if staged_libs.contains(lib_name) {
                    continue;
                }
            }
            let file_len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
            if file_len == 0
                || file_len > MAX_GUEST_DEX_SINGLE_BYTES
                || total_bytes.saturating_add(file_len) > MAX_GUEST_DEX_TOTAL_BYTES
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(entry.path()) else {
                continue;
            };
            let kind = if verify_dex_adler32(&bytes).is_some() {
                EvalArtifactKind::DynamicDex
            } else if bytes.starts_with(b"PK")
                && dexrs_container::Artifact::from_bytes(
                    &guest_path,
                    dexrs_container::Bytes::from(bytes.clone()),
                )
                .and_then(|a| a.dex_entries().map(|e| !e.is_empty()))
                .unwrap_or(false)
            {
                EvalArtifactKind::DynamicJar
            } else {
                EvalArtifactKind::VfsFile
            };
            visited += 1;
            if let Some(existing) = out
                .iter_mut()
                .find(|a| a.kind == kind && a.path.as_ref() == guest_path.as_str())
            {
                if existing.bytes != bytes {
                    *total_bytes = total_bytes
                        .saturating_sub(existing.bytes.len())
                        .saturating_add(bytes.len());
                    existing.bytes = bytes;
                }
            } else {
                *total_bytes = total_bytes.saturating_add(bytes.len());
                out.push(EvalArtifact {
                    kind,
                    path: guest_path.into(),
                    bytes,
                });
            }
        }
    }
}

#[cfg(unix)]
fn stage_native_libs(
    libs_dir: &Path,
    ctx: &dyn EvalApkContext,
    max_total_bytes: usize,
) -> std::result::Result<BTreeSet<String>, String> {
    let mut staged_libs = BTreeSet::new();
    let mut total_staged_bytes: usize = 0;
    for name in ctx.list_native_libs() {
        if !is_valid_native_lib_filename(&name) {
            continue;
        }
        if let Some(bytes) = ctx.native_lib(&name) {
            let next_total = total_staged_bytes.saturating_add(bytes.len());
            if next_total > max_total_bytes {
                return Err(format!(
                    "cumulative staged arm64-v8a native libraries exceed {max_total_bytes} byte cap (while staging `{name}`)"
                ));
            }
            let dst = libs_dir.join(&name);
            std::fs::write(&dst, &bytes)
                .map_err(|e| format!("failed to extract native library `{name}`: {e}"))?;
            total_staged_bytes = next_total;
            staged_libs.insert(name);
        }
    }
    Ok(staged_libs)
}

/// Converts `"Lpkg/Demo;"` to `"pkg/Demo"`.
#[cfg(unix)]
fn dex_class_to_slash(desc: &str) -> String {
    desc.strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc)
        .replace('.', "/")
}

/// Converts `"pkg/Demo"` or `"pkg.Demo"` to `"Lpkg/Demo;"` (preserving array/already-descriptor forms).
#[cfg(unix)]
fn normalize_dex_class_desc(cls: &str) -> String {
    let trimmed = cls.trim();
    if trimmed.starts_with('[') || (trimmed.starts_with('L') && trimmed.ends_with(';')) {
        trimmed.to_owned()
    } else {
        format!("L{};", trimmed.replace('.', "/"))
    }
}

#[cfg(unix)]
const fn b64_char(v: u32) -> char {
    match v & 0x3f {
        0..=25 => (b'A' + (v & 0x3f) as u8) as char,
        26..=51 => (b'a' + ((v & 0x3f) as u8 - 26)) as char,
        52..=61 => (b'0' + ((v & 0x3f) as u8 - 52)) as char,
        62 => '+',
        _ => '/',
    }
}

#[cfg(unix)]
fn encode_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let b1 = bytes.get(i + 1).copied().unwrap_or(0);
        let b2 = bytes.get(i + 2).copied().unwrap_or(0);
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push(b64_char(triple >> 6));
        out.push(b64_char(triple));
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let triple = u32::from(b0) << 16;
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let b0 = bytes.get(i).copied().unwrap_or(0);
        let b1 = bytes.get(i + 1).copied().unwrap_or(0);
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8);
        out.push(b64_char(triple >> 18));
        out.push(b64_char(triple >> 12));
        out.push(b64_char(triple >> 6));
        out.push('=');
    }
    out
}

#[cfg(unix)]
fn decode_hex_bytes(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let hi_b = *bytes.get(i)?;
        let hi = match hi_b {
            b'0'..=b'9' => hi_b - b'0',
            b'a'..=b'f' => hi_b - b'a' + 10,
            b'A'..=b'F' => hi_b - b'A' + 10,
            _ => return None,
        };
        let lo_b = *bytes.get(i + 1)?;
        let lo = match lo_b {
            b'0'..=b'9' => lo_b - b'0',
            b'a'..=b'f' => lo_b - b'a' + 10,
            b'A'..=b'F' => lo_b - b'A' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

#[cfg(unix)]
fn collect_runidbg_diag_report(report: &JsonValue, out: &mut Vec<MissingEnv>) {
    if let Some(JsonValue::Object(files)) = report.get("missingFiles") {
        for (path, count) in files {
            let n = count.as_u64().unwrap_or(1);
            out.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "runidbg:vfs".to_owned(),
                name: path.clone(),
                descriptor: "()V".to_owned(),
                reason: format!("missing guest file accessed {n} time(s) during ARM64 emulation"),
                caller: None,
                suggested_mock: format!("provide guest file `{path}`"),
            });
        }
    }
    if let Some(JsonValue::Object(props)) = report.get("missingProperties") {
        for (prop, count) in props {
            let n = count.as_u64().unwrap_or(1);
            out.push(MissingEnv {
                kind: MissingEnvKind::StaticField,
                class: "runidbg:sysprop".to_owned(),
                name: prop.clone(),
                descriptor: "Ljava/lang/String;".to_owned(),
                reason: format!("missing Android system property read {n} time(s)"),
                caller: None,
                suggested_mock: format!("set system property `{prop}`"),
            });
        }
    }
    if let Some(JsonValue::Object(syscalls)) = report.get("missingSyscalls") {
        for (nr, count) in syscalls {
            let n = count.as_u64().unwrap_or(1);
            out.push(MissingEnv {
                kind: MissingEnvKind::NativeMethod,
                class: "runidbg:syscall".to_owned(),
                name: format!("syscall_{nr}"),
                descriptor: "()J".to_owned(),
                reason: format!("unhandled ARM64 Linux syscall {nr} invoked {n} time(s)"),
                caller: None,
                suggested_mock: format!("handle ARM64 syscall {nr} in runidbg"),
            });
        }
    }
    if let Some(JsonValue::Object(jni)) = report.get("missingJni") {
        for (sig, count) in jni {
            let n = count.as_u64().unwrap_or(1);
            let (class, name, descriptor) = split_runidbg_jni_sig(sig);
            out.push(MissingEnv {
                kind: MissingEnvKind::Method,
                class: class.clone(),
                name: name.clone(),
                descriptor: descriptor.clone(),
                reason: format!("unhandled JNI callback invoked {n} time(s)"),
                caller: None,
                suggested_mock: format!("--mock {class}->{name}{descriptor}=<value>"),
            });
        }
    }
}

#[cfg(unix)]
fn collect_registered_natives(
    regs: &JsonValue,
    seen: &mut BTreeSet<String>,
    events: &mut Vec<dexrs_plugin::EvalCapturedEvent>,
) {
    let JsonValue::Array(items) = regs else {
        return;
    };
    for item in items {
        if events.len() >= dexrs_vm::MAX_CAPTURED_EVENTS {
            break;
        }
        let Some(cls_raw) = item.get("className").and_then(JsonValue::as_string) else {
            continue;
        };
        let Some(name) = item.get("name").and_then(JsonValue::as_string) else {
            continue;
        };
        let sig = item
            .get("sig")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let fn_ptr = item
            .get("fnPtr")
            .and_then(JsonValue::as_string)
            .unwrap_or_else(|| "0x0".to_owned());
        let module = item
            .get("module")
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        let offset = item.get("offset").and_then(JsonValue::as_string);
        let cls_desc = normalize_dex_class_desc(&cls_raw);
        let target = truncate_utf8_prefix(
            &format!("RegisterNatives:{cls_desc}->{name}{sig}"),
            dexrs_vm::MAX_EVENT_TARGET_BYTES,
        );
        let detail_raw = match (module.is_empty(), offset) {
            (false, Some(off)) => format!("fnPtr={fn_ptr} ({module}+{off})"),
            (false, None) => format!("fnPtr={fn_ptr} ({module})"),
            _ => format!("fnPtr={fn_ptr}"),
        };
        let detail = truncate_utf8_prefix(&detail_raw, dexrs_vm::MAX_EVENT_DETAIL_BYTES);
        let dedup_key = format!("{target}={detail}");
        if seen.insert(dedup_key) {
            events.push(dexrs_plugin::EvalCapturedEvent {
                kind: dexrs_plugin::EvalEventKind::CallCapture,
                target: target.into(),
                detail: detail.into(),
                body: None,
            });
        }
    }
}

#[cfg(unix)]
fn truncate_utf8_prefix(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s.get(..end).unwrap_or("").to_owned()
}

#[cfg(unix)]
fn split_runidbg_jni_sig(raw: &str) -> (String, String, String) {
    // Format from runidbg: `pkg/Cls.method(args)ret` or `pkg/Cls.field:sig`
    if let Some((cls, rest)) = raw.split_once('.') {
        let class_desc = normalize_dex_class_desc(cls);
        if let Some(paren) = rest.find('(') {
            if let Some((name, desc)) = rest.split_at_checked(paren) {
                return (class_desc, name.to_owned(), desc.to_owned());
            }
        }
        if let Some((name, desc)) = rest.split_once(':') {
            return (class_desc, name.to_owned(), desc.to_owned());
        }
        return (class_desc, rest.to_owned(), "()V".to_owned());
    }
    ("runidbg:jni".to_owned(), raw.to_owned(), "()V".to_owned())
}

#[cfg(unix)]
fn stage_mounted_apk(root: &Path, bytes: &[u8]) -> std::result::Result<PathBuf, String> {
    use std::os::unix::fs::OpenOptionsExt as _;

    let dst = root.join("base.apk");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true).mode(0o600);
    let mut file = opts
        .open(&dst)
        .map_err(|e| format!("failed creating staged base.apk `{}`: {e}", dst.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(|e| format!("failed writing staged base.apk `{}`: {e}", dst.display()))?;
    Ok(dst)
}

#[cfg(unix)]
fn build_apk_mount_paths(pkg_name: &str) -> Vec<String> {
    let mut paths = Vec::with_capacity(2);
    if !pkg_name.is_empty()
        && !pkg_name.contains('/')
        && !pkg_name.contains('\\')
        && !pkg_name.contains('\0')
        && !pkg_name.contains("..")
    {
        paths.push(format!("/data/app/{pkg_name}/base.apk"));
    }
    paths.push("/data/app/base.apk".to_owned());
    paths
}

/// Validates a recovered DEX buffer's magic (`dex\n035\0`–`dex\n041\0`), `file_size`,
/// `header_size == 0x70`, `endian_tag == 0x12345678`, and Adler-32 checksum over `bytes[12..]`.
#[cfg(any(unix, test))]
fn verify_dex_adler32(bytes: &[u8]) -> Option<u32> {
    const MOD_ADLER: u32 = 65_521;

    if bytes.len() < DEX_HEADER_SIZE || bytes.len() > MAX_GUEST_DEX_SINGLE_BYTES {
        return None;
    }
    if bytes.get(0..5)? != b"dex\n0" || *bytes.get(7)? != 0 {
        return None;
    }
    let d5 = *bytes.get(5)?;
    let d6 = *bytes.get(6)?;
    let valid_ver =
        (d5 == b'3' && matches!(d6, b'5'..=b'9')) || (d5 == b'4' && matches!(d6, b'0'..=b'1'));
    if !valid_ver {
        return None;
    }

    let stored_checksum = u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?);
    let file_size = u32::from_le_bytes(bytes.get(0x20..0x24)?.try_into().ok()?) as usize;
    let header_size = u32::from_le_bytes(bytes.get(0x24..0x28)?.try_into().ok()?) as usize;
    let endian_tag = u32::from_le_bytes(bytes.get(0x28..0x2c)?.try_into().ok()?);
    if file_size != bytes.len()
        || header_size != DEX_HEADER_SIZE
        || endian_tag != DEX_ENDIAN_CONSTANT
    {
        return None;
    }

    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for chunk in bytes.get(12..)?.chunks(4096) {
        for &byte in chunk {
            a = a.wrapping_add(u32::from(byte));
            b = b.wrapping_add(a);
        }
        a %= MOD_ADLER;
        b %= MOD_ADLER;
    }
    let computed = (b << 16) | a;
    (computed == stored_checksum).then_some(computed)
}

#[cfg(unix)]
fn sanitize_dex_addr(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(hex_part) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        if !hex_part.is_empty()
            && hex_part.len() <= 16
            && hex_part.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return format!("0x{}", hex_part.to_ascii_lowercase());
        }
    }
    "0x0".to_owned()
}

#[cfg(unix)]
fn is_valid_dex_dump_filename(name: &str) -> bool {
    let Some(middle) = name
        .strip_prefix("dex_")
        .and_then(|s| s.strip_suffix(".dex"))
    else {
        return false;
    };
    !middle.is_empty()
        && middle.len() <= 16
        && middle.bytes().all(|b| b.is_ascii_digit())
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains("..")
}

#[cfg(unix)]
fn read_and_unlink_dex_dump(
    dex_dump_dir: &Path,
    canonical_dump_dir: &Path,
    raw_host_path: &str,
) -> Option<Vec<u8>> {
    if raw_host_path.is_empty() || raw_host_path.contains('\0') {
        return None;
    }
    let path = Path::new(raw_host_path);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    if path.parent() != Some(dex_dump_dir) {
        return None;
    }
    let file_name = path.file_name()?.to_str()?;
    if !is_valid_dex_dump_filename(file_name) {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    let canonical = std::fs::canonicalize(path).ok()?;
    if !canonical.starts_with(canonical_dump_dir) || canonical.parent() != Some(canonical_dump_dir)
    {
        return None;
    }
    if meta.len() > MAX_GUEST_DEX_SINGLE_BYTES as u64 {
        let _ = std::fs::remove_file(&canonical);
        return None;
    }
    let read_res = std::fs::File::open(&canonical).and_then(|f| {
        let mut buf = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
        f.take((MAX_GUEST_DEX_SINGLE_BYTES as u64).saturating_add(1))
            .read_to_end(&mut buf)?;
        Ok(buf)
    });
    let _ = std::fs::remove_file(&canonical);
    let buf = read_res.ok()?;
    (buf.len() <= MAX_GUEST_DEX_SINGLE_BYTES).then_some(buf)
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn build_bridge_js(
    libs_dir: &Path,
    dex_dump_dir: &Path,
    rootfs_dir: Option<&Path>,
    package_name: &str,
    device: DeviceProfile,
    apk_host_path: Option<&Path>,
    apk_mount_paths: &[String],
    initial_whiteouts: &[String],
    user_script: Option<&str>,
    script_dir: Option<&Path>,
    auto_unpack: Option<(Option<&str>, bool)>,
) -> String {
    let apk_host_json = match apk_host_path {
        Some(p) => JsonValue::str(&p.to_string_lossy()),
        None => JsonValue::Null,
    };
    let rootfs_json = match rootfs_dir {
        Some(p) => JsonValue::str(&p.to_string_lossy()),
        None => JsonValue::Null,
    };
    let script_dir_json = match script_dir {
        Some(p) => JsonValue::str(&p.to_string_lossy()),
        None => JsonValue::Null,
    };
    let apk_mount_json =
        JsonValue::Array(apk_mount_paths.iter().map(|p| JsonValue::str(p)).collect());
    let whiteouts_json = JsonValue::Array(
        initial_whiteouts
            .iter()
            .map(|p| JsonValue::str(p))
            .collect(),
    );
    let auto_unpack_json = match auto_unpack {
        Some((app_class, run_on_create)) => JsonValue::object([
            (
                "appClass",
                app_class.map_or(JsonValue::Null, JsonValue::str),
            ),
            ("runOnCreate", JsonValue::Bool(run_on_create)),
        ]),
        None => JsonValue::Null,
    };
    let config_json = JsonValue::object([
        ("libsDir", JsonValue::str(&libs_dir.to_string_lossy())),
        (
            "dexDumpDir",
            JsonValue::str(&dex_dump_dir.to_string_lossy()),
        ),
        ("rootfsDir", rootfs_json),
        ("scriptDir", script_dir_json),
        ("packageName", JsonValue::str(package_name)),
        ("device", JsonValue::str(device.as_str())),
        ("sdkInt", JsonValue::int(i64::from(device.sdk_int()))),
        ("apkHostPath", apk_host_json),
        ("apkMountPaths", apk_mount_json),
        ("initialWhiteouts", whiteouts_json),
        ("autoUnpack", auto_unpack_json),
        (
            "timeoutMs",
            JsonValue::str(
                &std::env::var("DEXRS_RUNIDBG_TIMEOUT_MS")
                    .ok()
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(20_000)
                    .to_string(),
            ),
        ),
        (
            "maxInstructions",
            JsonValue::str(
                &std::env::var("DEXRS_RUNIDBG_MAX_INSNS")
                    .ok()
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .unwrap_or(5_000_000)
                    .to_string(),
            ),
        ),
    ])
    .to_json();

    let mut script = String::with_capacity(
        config_json.len()
            + BRIDGE_JS_CORE.len()
            + user_script.map_or(128, |s| s.len() + SCRIPT_TAIL_JS.len()),
    );
    script.push_str(
        "// Auto-generated dexrs <-> runidbg bidirectional JNI RPC bridge.\nconst CONFIG = ",
    );
    script.push_str(&config_json);
    script.push_str(";\n");
    script.push_str(BRIDGE_JS_CORE);
    match user_script {
        None => script.push_str(
            "while (true) {\n  let msg;\n  try {\n    msg = recvReq();\n  } catch (e) {\n    break;\n  }\n  if (!handleHostOp(msg)) break;\n}\n",
        ),
        Some(src) => {
            if let Some((pre, post)) = SCRIPT_TAIL_JS.split_once("// __DEXRS_USER_SCRIPT__") {
                script.push_str(pre);
                script.push_str(src);
                script.push_str(post);
            } else {
                script.push_str(SCRIPT_TAIL_JS);
            }
        }
    }
    script
}

#[cfg(unix)]
const BRIDGE_JS_CORE: &str = include_str!("runidbg_bridge.js");

#[cfg(unix)]
const SCRIPT_TAIL_JS: &str = include_str!("runidbg_script_tail.js");

/// Appends one bridge RPC message to `$DEXRS_RUNIDBG_LOG` (debugging aid; off when unset).
fn rpc_debug_log(dir: &str, msg: &str) {
    use std::io::Write as _;
    let Some(path) = std::env::var_os("DEXRS_RUNIDBG_LOG") else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let cut: String = msg.chars().take(4000).collect();
        let _ = writeln!(f, "{dir} {cut}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_lib_filename_validation_rejects_traversal() {
        assert!(is_valid_native_lib_filename("libdemo.so"));
        assert!(is_valid_native_lib_filename("libfoo_bar-1.2.so"));
        assert!(!is_valid_native_lib_filename(""));
        assert!(!is_valid_native_lib_filename("demo.txt"));
        assert!(!is_valid_native_lib_filename("../libdemo.so"));
        assert!(!is_valid_native_lib_filename("a/libdemo.so"));
        assert!(!is_valid_native_lib_filename("a\\libdemo.so"));
        assert!(!is_valid_native_lib_filename("lib..demo.so"));
        assert!(!is_valid_native_lib_filename("libdemo.so\0"));
    }

    #[test]
    fn normalize_library_name_handles_short_and_path() {
        assert_eq!(
            normalize_library_filename("demo", false).as_deref(),
            Some("libdemo.so")
        );
        assert_eq!(
            normalize_library_filename("libdemo.so", false).as_deref(),
            Some("libdemo.so")
        );
        assert_eq!(
            normalize_library_filename("/data/app/pkg/lib/arm64/libdemo.so", true).as_deref(),
            Some("libdemo.so")
        );
        assert_eq!(normalize_library_filename("../evil", false), None);
        assert_eq!(normalize_library_filename("/tmp/not_so.bin", true), None);
    }

    #[test]
    fn locate_runidbg_explicit_nonexistent_errors_clearly() {
        let err =
            locate_runidbg_cli(Some(Path::new("/nonexistent/runidbg-cli-missing"))).unwrap_err();
        assert!(err.contains("explicit path"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn stage_native_libs_enforces_cumulative_byte_cap() {
        struct FakeNativeCtx {
            libs: Vec<(String, Vec<u8>)>,
        }
        impl EvalApkContext for FakeNativeCtx {
            fn package_name(&self) -> Option<&str> {
                None
            }
            fn version_code(&self) -> Option<i64> {
                None
            }
            fn string_resource(&self, _res_id: u32) -> Option<String> {
                None
            }
            fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
                None
            }
            fn list_native_libs(&self) -> Vec<String> {
                self.libs.iter().map(|(n, _)| n.clone()).collect()
            }
            fn native_lib(&self, filename: &str) -> Option<Vec<u8>> {
                self.libs
                    .iter()
                    .find(|(n, _)| n == filename)
                    .map(|(_, b)| b.clone())
            }
        }

        let tmp = RunidbgTempDir::create().unwrap();
        let libs_dir = tmp.path().join("libs");
        std::fs::create_dir(&libs_dir).unwrap();

        let ctx = FakeNativeCtx {
            libs: vec![
                ("liba.so".to_owned(), vec![1u8; 64]),
                ("libb.so".to_owned(), vec![2u8; 64]),
                ("libc.so".to_owned(), vec![3u8; 64]),
            ],
        };
        // Cap = 128 allows 2x64 but rejects the 3rd library cleanly.
        let err = stage_native_libs(&libs_dir, &ctx, 128).unwrap_err();
        assert!(err.contains("exceed 128 byte cap"), "{err}");

        // Cap = 192 succeeds and stages all 3 libraries.
        let libs_dir2 = tmp.path().join("libs2");
        std::fs::create_dir(&libs_dir2).unwrap();
        let staged = stage_native_libs(&libs_dir2, &ctx, 192).unwrap();
        assert_eq!(staged.len(), 3);
        assert!(staged.contains("liba.so"));
        assert!(staged.contains("libc.so"));
    }

    #[cfg(unix)]
    #[test]
    fn unblock_and_join_fifo_worker_handles_delayed_open_without_deadlock() {
        let tmp = RunidbgTempDir::create().unwrap();
        let fifo = tmp.path().join("delayed.fifo");
        create_private_fifo(&fifo).unwrap();

        let fifo_clone = fifo.clone();
        let (tx, rx) = mpsc::sync_channel::<std::io::Result<()>>(1);
        let handle = std::thread::spawn(move || {
            // Delay past a one-shot poke to simulate the scheduling race.
            std::thread::sleep(Duration::from_millis(30));
            let res = std::fs::File::open(&fifo_clone).map(|_| ());
            let _ = tx.send(res);
        });

        let started = Instant::now();
        RunidbgBridge::unblock_and_join_fifo_worker(&fifo, false, &rx, handle);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "unblock_and_join_fifo_worker should finish promptly"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bridge_js_preserves_bigint_longs_rejects_fp_and_exact_overload_dispatch() {
        let mount_paths = build_apk_mount_paths("com.example.app");
        let js = build_bridge_js(
            Path::new("/tmp/libs"),
            Path::new("/tmp/dex_dumps"),
            None,
            "com.example.app",
            DeviceProfile::Pixel8Pro,
            Some(Path::new("/tmp/base.apk")),
            &mount_paths,
            &[],
            None,
            None,
            None,
        );
        // MAJOR 5: BigInt preserved directly (never Number(BigInt.asUintN(...)))
        assert!(
            js.contains("return forNativeArg ? BigInt.asUintN(64, BigInt(w.v)) : BigInt(w.v);"),
            "long arg must stay BigInt"
        );
        assert!(
            !js.contains("Number(BigInt.asUintN(64"),
            "must not truncate 64-bit long via Number()"
        );
        // MAJOR 5: Floating-point args/returns fail closed explicitly
        assert!(
            js.contains(
                "floating-point native JNI arguments/returns are not supported by runidbg bridge"
            ),
            "FP calls must fail closed"
        );
        // MAJOR 6: No signature-ignoring `nameHit` fallback
        assert!(
            !js.contains("nameHit"),
            "signature-ignoring nameHit fallback must be removed"
        );
        // MINOR 1: Normalized BigInt/Number key for jniRefToBridgeId + boolean[] & String[]
        assert!(
            js.contains("const key = typeof retVal === \"bigint\" ? Number(retVal) : retVal;"),
            "jniRefToBridgeId lookup must normalize BigInt keys"
        );
        assert!(js.contains("case \"booleans\":"), "must decode booleans");
        assert!(js.contains("case \"strings\":"), "must decode strings");
        assert!(
            js.contains("msg.op === \"vfs_write\""),
            "must handle vfs_write"
        );
        assert!(
            js.contains("msg.op === \"vfs_write_host\""),
            "must handle vfs_write_host"
        );
        assert!(
            js.contains("fs.readBytes(String(msg.host_path))"),
            "must read staged host VFS file via fs.readBytes"
        );
        assert!(
            js.contains("msg.op === \"vfs_unlink\""),
            "must handle vfs_unlink"
        );
        assert!(
            js.contains("emu.vfs.writeFile("),
            "must mirror files into emu.vfs"
        );
        assert_eq!(encode_base64(b"Hello"), "SGVsbG8=");
        assert_eq!(encode_base64(b"Hi"), "SGk=");
        assert_eq!(encode_base64(b"a"), "YQ==");
        assert_eq!(encode_base64(b""), "");
    }

    #[cfg(unix)]
    #[test]
    fn wire_encoding_booleans_string_array_and_jni_callback_routing() {
        struct MockVm {
            field_calls: usize,
            method_calls: usize,
        }
        impl JniVmView for MockVm {
            fn has_class(&self, _class_desc: &str) -> bool {
                true
            }
            fn call_method(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _args: &[WireValue],
            ) -> Result<Option<WireValue>, Refusal> {
                self.method_calls += 1;
                Ok(Some(WireValue::Int(7)))
            }
            fn get_field(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _receiver: Option<&WireValue>,
            ) -> Result<WireValue, Refusal> {
                self.field_calls += 1;
                Ok(WireValue::Int(9))
            }
            fn set_field(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _receiver: Option<&WireValue>,
                _value: &WireValue,
            ) -> Result<(), Refusal> {
                self.field_calls += 1;
                Ok(())
            }
            fn new_object(
                &mut self,
                _class_desc: &str,
                _ctor_descriptor: &str,
                _args: &[WireValue],
            ) -> Result<WireValue, Refusal> {
                Ok(WireValue::Null("Ljava/lang/Object;".into()))
            }
        }

        // Spawn a trivial child (`true`) just to construct a RunidbgBridge for unit testing
        // wire encoding/decoding and callback routing without needing runidbg-cli.
        let temp_dir = RunidbgTempDir::create().unwrap();
        let req_fifo = temp_dir.path().join("req.fifo");
        let resp_fifo = temp_dir.path().join("resp.fifo");
        let child = Command::new("true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut bridge = RunidbgBridge {
            temp_dir,
            req_fifo,
            resp_fifo,
            child,
            stderr_buf: Arc::new(Mutex::new(Vec::new())),
            stderr_thread: None,
            stdout_buf: Arc::new(Mutex::new(Vec::new())),
            stdout_thread: None,
            staged_libs: BTreeSet::new(),
            mounted_paths: Vec::new(),
            synced_vfs: BTreeMap::new(),
            synced_vfs_gen: 0,
            synced_whiteouts: BTreeSet::new(),
            synced_fd_lens: BTreeMap::new(),
            alive: false,
            next_bridge_id: 1,
            obj_handles: BTreeMap::new(),
            bridge_diagnostics: Vec::new(),
            captured_artifacts: Vec::new(),
            captured_artifact_bytes: 0,
            captured_events: Vec::new(),
            seen_registered_natives: BTreeSet::new(),
        };

        // MINOR 1: boolean[] encodes as "booleans" (NOT "bytes") and round-trips cleanly.
        let bool_val = WireValue::Array(WireArray::Boolean(vec![true, false, true]));
        let bool_json = bridge.encode_wire_value(&bool_val);
        assert_eq!(
            bool_json.get("t").and_then(JsonValue::as_string).as_deref(),
            Some("booleans")
        );
        assert_eq!(
            bridge.decode_wire_value(&bool_json, Some("[Z")),
            Some(bool_val)
        );

        // MINOR 1: String[] preserves ty "[Ljava/lang/String;" for both pure strings and with null.
        let str_arr = WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items: vec![WireValue::string("a"), WireValue::string("b")],
        });
        let str_json = bridge.encode_wire_value(&str_arr);
        assert_eq!(
            str_json.get("ty").and_then(JsonValue::as_string).as_deref(),
            Some("[Ljava/lang/String;")
        );
        assert_eq!(
            bridge.decode_wire_value(&str_json, Some("[Ljava/lang/String;")),
            Some(str_arr)
        );

        let str_arr_with_null = WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items: vec![
                WireValue::string("a"),
                WireValue::Null("Ljava/lang/String;".into()),
            ],
        });
        let str_null_json = bridge.encode_wire_value(&str_arr_with_null);
        assert_eq!(
            str_null_json
                .get("ty")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("[Ljava/lang/String;")
        );

        // MINOR 2: `GetStaticMethodID` must NOT match field getter; `GetStaticIntField` MUST!
        let mut vm = MockVm {
            field_calls: 0,
            method_calls: 0,
        };
        let msg_method = JsonValue::object([
            ("kind", JsonValue::str("GetStaticMethodID")),
            ("className", JsonValue::str("pkg/Demo")),
            ("name", JsonValue::str("foo")),
            ("sig", JsonValue::str("()I")),
            ("isStatic", JsonValue::Bool(true)),
        ]);
        let _ = bridge.dispatch_jni_callback(&msg_method, &mut vm);
        assert_eq!(
            vm.field_calls, 0,
            "GetStaticMethodID must not call get_field"
        );
        assert_eq!(vm.method_calls, 1);

        let msg_field = JsonValue::object([
            ("kind", JsonValue::str("GetStaticIntField")),
            ("className", JsonValue::str("pkg/Demo")),
            ("name", JsonValue::str("X")),
            ("sig", JsonValue::str("I")),
            ("isStatic", JsonValue::Bool(true)),
        ]);
        let _ = bridge.dispatch_jni_callback(&msg_field, &mut vm);
        assert_eq!(vm.field_calls, 1, "GetStaticIntField must call get_field");
    }

    #[cfg(unix)]
    #[test]
    fn sync_vfs_handles_generation_skip_unlink_host_staging_and_cap_diagnostics() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::sync::atomic::AtomicUsize;

        struct VfsTestVm {
            files: Vec<(String, Vec<u8>)>,
            generation: u64,
            vfs_files_calls: AtomicUsize,
        }
        impl JniVmView for VfsTestVm {
            fn has_class(&self, _class_desc: &str) -> bool {
                false
            }
            fn call_method(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _args: &[WireValue],
            ) -> Result<Option<WireValue>, Refusal> {
                Ok(None)
            }
            fn get_field(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _receiver: Option<&WireValue>,
            ) -> Result<WireValue, Refusal> {
                Ok(WireValue::Int(0))
            }
            fn set_field(
                &mut self,
                _class_desc: &str,
                _name: &str,
                _descriptor: &str,
                _is_static: bool,
                _receiver: Option<&WireValue>,
                _value: &WireValue,
            ) -> Result<(), Refusal> {
                Ok(())
            }
            fn new_object(
                &mut self,
                _class_desc: &str,
                _ctor_descriptor: &str,
                _args: &[WireValue],
            ) -> Result<WireValue, Refusal> {
                Ok(WireValue::Null("Ljava/lang/Object;".into()))
            }
            fn vfs_files(&self) -> Vec<(String, Vec<u8>)> {
                self.vfs_files_calls.fetch_add(1, Ordering::Relaxed);
                self.files.clone()
            }
            fn vfs_generation(&self) -> u64 {
                self.generation
            }
        }

        #[derive(Debug)]
        struct CapturedRpc {
            op: String,
            path: String,
            frame_len: usize,
            host_path: Option<PathBuf>,
            staged_len: Option<usize>,
            staged_mode: Option<u32>,
        }

        let temp_dir = RunidbgTempDir::create().unwrap();
        let req_fifo = temp_dir.path().join("req.fifo");
        let resp_fifo = temp_dir.path().join("resp.fifo");
        create_private_fifo(&req_fifo).unwrap();
        create_private_fifo(&resp_fifo).unwrap();

        // Keep a long-lived child (`sleep 30`) so `self.child.try_wait()` sees it running;
        // `RunidbgBridge::drop` kills and reaps it cleanly.
        let child = Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        // Responder thread expecting 3 RPC operations:
        // 1) inline `vfs_write` for small file
        // 2) `vfs_write_host` for > 4 MiB file
        // 3) `vfs_unlink` for deleted small file
        let req_path = req_fifo.clone();
        let resp_path = resp_fifo.clone();
        let responder = std::thread::spawn(move || -> Vec<CapturedRpc> {
            let mut captured = Vec::new();
            for _ in 0..3 {
                let raw = std::fs::read_to_string(&req_path).unwrap();
                let parsed = JsonValue::parse_compact(raw.trim()).unwrap();
                let op = parsed
                    .get("op")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                let path = parsed
                    .get("path")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default();
                let (host_path, staged_len, staged_mode) = if op == "vfs_write_host" {
                    let hp = PathBuf::from(
                        parsed
                            .get("host_path")
                            .and_then(JsonValue::as_string)
                            .unwrap(),
                    );
                    let meta = std::fs::metadata(&hp).unwrap();
                    let data = std::fs::read(&hp).unwrap();
                    (
                        Some(hp),
                        Some(data.len()),
                        Some(meta.permissions().mode() & 0o777),
                    )
                } else {
                    (None, None, None)
                };
                captured.push(CapturedRpc {
                    op,
                    path,
                    frame_len: raw.len(),
                    host_path,
                    staged_len,
                    staged_mode,
                });
                std::fs::write(&resp_path, r#"{"op":"vfs_result","ok":true}"#).unwrap();
            }
            captured
        });

        let mut bridge = RunidbgBridge {
            temp_dir,
            req_fifo,
            resp_fifo,
            child,
            stderr_buf: Arc::new(Mutex::new(Vec::new())),
            stderr_thread: None,
            stdout_buf: Arc::new(Mutex::new(Vec::new())),
            stdout_thread: None,
            staged_libs: BTreeSet::new(),
            mounted_paths: Vec::new(),
            synced_vfs: BTreeMap::new(),
            synced_vfs_gen: 0,
            synced_whiteouts: BTreeSet::new(),
            synced_fd_lens: BTreeMap::new(),
            alive: true,
            next_bridge_id: 1,
            obj_handles: BTreeMap::new(),
            bridge_diagnostics: Vec::new(),
            captured_artifacts: Vec::new(),
            captured_artifact_bytes: 0,
            captured_events: Vec::new(),
            seen_registered_natives: BTreeSet::new(),
        };

        // 1. Sync a small file (`<= 4 MiB`) -> inline `vfs_write`.
        let mut vm = VfsTestVm {
            files: vec![("/data/app/small.bin".to_owned(), b"hello-vfs".to_vec())],
            generation: 1,
            vfs_files_calls: AtomicUsize::new(0),
        };
        bridge.sync_vfs(&vm).unwrap();
        assert_eq!(vm.vfs_files_calls.load(Ordering::Relaxed), 1);
        assert_eq!(bridge.synced_vfs_gen, 1);

        // 2. O(1) generation skip: unchanged generation must NOT call `vfs_files()` or FIFO!
        bridge.sync_vfs(&vm).unwrap();
        assert_eq!(
            vm.vfs_files_calls.load(Ordering::Relaxed),
            1,
            "unchanged vfs_generation must skip vfs_files() in O(1)"
        );

        // 3. Large file (`> 4 MiB`): must use `vfs_write_host` (tiny JSON frame, 0600 staged file,
        //    and staged file removed immediately after `vfs_result`!).
        let big_payload = vec![0x42u8; MAX_INLINE_VFS_SYNC_BYTES + 16];
        vm.files
            .push(("/data/app/large.dex".to_owned(), big_payload.clone()));
        vm.generation = 2;
        bridge.sync_vfs(&vm).unwrap();
        assert_eq!(vm.vfs_files_calls.load(Ordering::Relaxed), 2);
        assert!(bridge.synced_vfs.contains_key("/data/app/large.dex"));

        // 4. Delete `small.bin` in Java VFS and bump generation -> must send `vfs_unlink`!
        vm.files.retain(|(p, _)| p != "/data/app/small.bin");
        vm.generation = 3;
        bridge.sync_vfs(&vm).unwrap();
        assert!(!bridge.synced_vfs.contains_key("/data/app/small.bin"));
        assert!(bridge.synced_vfs.contains_key("/data/app/large.dex"));

        let captured = responder.join().unwrap();
        assert_eq!(captured.len(), 3);

        assert_eq!(captured[0].op, "vfs_write");
        assert_eq!(captured[0].path, "/data/app/small.bin");

        assert_eq!(captured[1].op, "vfs_write_host");
        assert_eq!(captured[1].path, "/data/app/large.dex");
        assert!(
            captured[1].frame_len < 4096,
            "vfs_write_host frame must stay tiny, got {} bytes",
            captured[1].frame_len
        );
        assert_eq!(captured[1].staged_len, Some(big_payload.len()));
        assert_eq!(captured[1].staged_mode, Some(0o600));
        let staged_host_path = captured[1].host_path.as_ref().unwrap();
        assert!(
            !staged_host_path.exists(),
            "staged VFS host file `{}` must be unlinked immediately after vfs_result",
            staged_host_path.display()
        );

        assert_eq!(captured[2].op, "vfs_unlink");
        assert_eq!(captured[2].path, "/data/app/small.bin");

        // 5. Capped files record `MissingEnv` diagnostics in `bridge_diagnostics` (returned by
        //    `take_diagnostics()`) instead of silently dropping!
        //    Use `alive = false` after pre-seeding `synced_vfs` so no FIFO traffic is needed for
        //    already-synced entries while oversized / over-count entries trigger diagnostics.
        bridge.alive = false;
        // 5a. Oversized single file exceeding `MAX_VFS_SYNC_TOTAL_BYTES` (32 MiB)
        vm.files.push((
            "/data/app/oversized.bin".to_owned(),
            vec![0u8; MAX_VFS_SYNC_TOTAL_BYTES + 1],
        ));
        vm.generation = 4;
        bridge.sync_vfs(&vm).unwrap();
        // 5b. Over-count files exceeding `MAX_VFS_SYNC_FILES` (128)
        let mut many_files = Vec::with_capacity(MAX_VFS_SYNC_FILES + 2);
        for i in 0..MAX_VFS_SYNC_FILES {
            let p = format!("/data/app/cached_{i:03}.bin");
            bridge.synced_vfs.insert(p.clone(), vec![1u8]);
            many_files.push((p, vec![1u8]));
        }
        many_files.push(("/data/app/overflow_129.bin".to_owned(), vec![1u8]));
        // Keep `/data/app/large.dex` in `many_files` or remove from `synced_vfs` so unlink isn't sent.
        bridge.synced_vfs.remove("/data/app/large.dex");
        vm.files = many_files;
        vm.generation = 5;
        bridge.sync_vfs(&vm).unwrap();

        let diags = bridge.take_diagnostics();
        assert!(
            diags.iter().any(|d| {
                d.class == "runidbg:vfs"
                    && d.name == "/data/app/oversized.bin"
                    && d.reason.contains("byte cap")
            }),
            "expected byte-cap diagnostic, got: {diags:?}"
        );
        assert!(
            diags.iter().any(|d| {
                d.class == "runidbg:vfs"
                    && d.name == "/data/app/overflow_129.bin"
                    && d.reason.contains("file cap")
            }),
            "expected file-cap diagnostic, got: {diags:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bridge_js_contains_apk_mount_and_dex_scanner_contract() {
        let mount_paths = build_apk_mount_paths("com.example.unpacker");
        assert_eq!(
            mount_paths,
            vec![
                "/data/app/com.example.unpacker/base.apk".to_owned(),
                "/data/app/base.apk".to_owned()
            ]
        );
        let js = build_bridge_js(
            Path::new("/tmp/libs"),
            Path::new("/tmp/dex_dumps"),
            None,
            "com.example.unpacker",
            DeviceProfile::Pixel8Pro,
            Some(Path::new("/tmp/base.apk")),
            &mount_paths,
            &[],
            None,
            None,
            None,
        );
        assert!(js.contains("\"apkHostPath\":\"/tmp/base.apk\""));
        assert!(js.contains(
            "\"apkMountPaths\":[\"/data/app/com.example.unpacker/base.apk\",\"/data/app/base.apk\"]"
        ));
        assert!(js.contains("\"dexDumpDir\":\"/tmp/dex_dumps\""));
        assert!(js.contains("fs.readBytes(CONFIG.apkHostPath)"));
        assert!(js.contains("msg.op === \"scan_dex\""));
        assert!(js.contains("function adler32Dex(bytes)"));
        assert!(js.contains("const DEX_HEADER_SIZE = 0x70;"));
        assert!(js.contains("const DEX_ENDIAN_TAG = 0x12345678;"));
        assert!(js.contains("seenDexSigs"));
    }

    fn make_synthetic_dex(version: [u8; 3], body: &[u8]) -> Vec<u8> {
        const MOD_ADLER: u32 = 65_521;

        let total_len = DEX_HEADER_SIZE + body.len();
        let mut dex = vec![0u8; total_len];
        dex[0..4].copy_from_slice(b"dex\n");
        dex[4..7].copy_from_slice(&version);
        dex[7] = 0;
        dex[0x20..0x24].copy_from_slice(&(total_len as u32).to_le_bytes());
        dex[0x24..0x28].copy_from_slice(&(DEX_HEADER_SIZE as u32).to_le_bytes());
        dex[0x28..0x2c].copy_from_slice(&DEX_ENDIAN_CONSTANT.to_le_bytes());
        dex[DEX_HEADER_SIZE..].copy_from_slice(body);
        // Compute Adler-32 over bytes[12..].
        let mut a: u32 = 1;
        let mut b: u32 = 0;
        for &byte in &dex[12..] {
            a = (a + u32::from(byte)) % MOD_ADLER;
            b = (b + a) % MOD_ADLER;
        }
        let checksum = (b << 16) | a;
        dex[8..12].copy_from_slice(&checksum.to_le_bytes());
        dex
    }

    #[test]
    fn verify_dex_adler32_accepts_valid_and_rejects_corrupted_headers() {
        let valid_035 = make_synthetic_dex(*b"035", b"payload-stage2");
        assert!(verify_dex_adler32(&valid_035).is_some());

        let valid_041 = make_synthetic_dex(*b"041", b"stage2-dex-041");
        assert!(verify_dex_adler32(&valid_041).is_some());

        // Unsupported version (034 / 042)
        let bad_ver_34 = make_synthetic_dex(*b"034", b"x");
        assert!(verify_dex_adler32(&bad_ver_34).is_none());
        let bad_ver_42 = make_synthetic_dex(*b"042", b"x");
        assert!(verify_dex_adler32(&bad_ver_42).is_none());

        // Corrupted checksum
        let mut bad_ck = valid_035.clone();
        bad_ck[8] ^= 0xff;
        assert!(verify_dex_adler32(&bad_ck).is_none());

        // Corrupted payload byte (fails Adler-32)
        let mut bad_body = valid_035.clone();
        bad_body[DEX_HEADER_SIZE] ^= 0x01;
        assert!(verify_dex_adler32(&bad_body).is_none());

        // Corrupted magic
        let mut bad_magic = valid_035.clone();
        bad_magic[0] = b'D';
        assert!(verify_dex_adler32(&bad_magic).is_none());

        // Wrong header_size
        let mut bad_hdr_size = valid_035.clone();
        bad_hdr_size[0x24..0x28].copy_from_slice(&0x60u32.to_le_bytes());
        assert!(verify_dex_adler32(&bad_hdr_size).is_none());

        // Wrong endian_tag
        let mut bad_endian = valid_035.clone();
        bad_endian[0x28..0x2c].copy_from_slice(&0x7856_3412u32.to_le_bytes());
        assert!(verify_dex_adler32(&bad_endian).is_none());

        // Truncated buffer
        assert!(verify_dex_adler32(&valid_035[..DEX_HEADER_SIZE - 1]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn read_and_unlink_dex_dump_rejects_traversal_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let tmp = RunidbgTempDir::create().unwrap();
        let dump_dir = tmp.dex_dump_dir();
        let canonical_dump_dir = std::fs::canonicalize(dump_dir).unwrap();

        // `dex_dumps` must be mode 0700.
        let dump_meta = std::fs::metadata(dump_dir).unwrap();
        assert_eq!(dump_meta.permissions().mode() & 0o777, 0o700);

        // `stage_mounted_apk` must create mode 0600 file.
        let staged_apk = stage_mounted_apk(tmp.path(), b"PK\x03\x04dummy").unwrap();
        let apk_meta = std::fs::metadata(&staged_apk).unwrap();
        assert_eq!(apk_meta.permissions().mode() & 0o777, 0o600);

        // Symlink inside dex_dumps must be rejected and NOT follow target.
        let outside = tmp.path().join("outside.dex");
        std::fs::write(&outside, b"secret").unwrap();
        let link_path = dump_dir.join("dex_0.dex");
        symlink(&outside, &link_path).unwrap();
        assert!(
            read_and_unlink_dex_dump(dump_dir, &canonical_dump_dir, link_path.to_str().unwrap())
                .is_none()
        );
        assert!(outside.exists(), "symlink target must not be unlinked");

        // Traversal path (`..`) must be rejected.
        let trav = format!("{}/../outside.dex", dump_dir.display());
        assert!(read_and_unlink_dex_dump(dump_dir, &canonical_dump_dir, &trav).is_none());

        // Regular dump file is read and immediately unlinked.
        let valid_dex = make_synthetic_dex(*b"035", b"heap-stage2");
        let ok_path = dump_dir.join("dex_1.dex");
        std::fs::write(&ok_path, &valid_dex).unwrap();
        let read =
            read_and_unlink_dex_dump(dump_dir, &canonical_dump_dir, ok_path.to_str().unwrap())
                .unwrap();
        assert_eq!(read, valid_dex);
        assert!(
            !ok_path.exists(),
            "temporary DEX dump must be unlinked immediately"
        );
    }

    #[cfg(unix)]
    #[test]
    fn collect_registered_natives_records_and_deduplicates_module_offsets() {
        let regs = JsonValue::Array(vec![
            JsonValue::object([
                ("className", JsonValue::str("com/facetec/sdk/cr")),
                ("name", JsonValue::str("aj")),
                ("sig", JsonValue::str("()[[B")),
                ("fnPtr", JsonValue::str("0x7a0e0630c0")),
                ("module", JsonValue::str("libPhoenixAndroid.so")),
                ("offset", JsonValue::str("0x2120c0")),
            ]),
            JsonValue::object([
                ("className", JsonValue::str("com/facetec/sdk/cr")),
                ("name", JsonValue::str("aj")),
                ("sig", JsonValue::str("()[[B")),
                ("fnPtr", JsonValue::str("0x7a0e0630c0")),
                ("module", JsonValue::str("libPhoenixAndroid.so")),
                ("offset", JsonValue::str("0x2120c0")),
            ]),
        ]);
        let mut seen = BTreeSet::new();
        let mut events = Vec::new();
        collect_registered_natives(&regs, &mut seen, &mut events);
        assert_eq!(events.len(), 1);
        assert_eq!(
            &*events[0].target,
            "RegisterNatives:Lcom/facetec/sdk/cr;->aj()[[B"
        );
        assert_eq!(
            &*events[0].detail,
            "fnPtr=0x7a0e0630c0 (libPhoenixAndroid.so+0x2120c0)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn sweep_rootfs_captures_native_files_and_dex_skips_staged_and_symlinks() {
        let dir = RunidbgTempDir::create().unwrap();
        let rootfs = dir.rootfs_dir();
        std::fs::create_dir_all(rootfs.join("data/user/0/com.app/files")).unwrap();
        std::fs::create_dir_all(rootfs.join("data/local/tmp")).unwrap();
        std::fs::create_dir_all(rootfs.join("data/app/com.app")).unwrap();

        // Native-written VFS file + valid synthetic DEX
        std::fs::write(
            rootfs.join("data/user/0/com.app/files/secret.bin"),
            b"KEY42",
        )
        .unwrap();
        let dex_bytes = make_synthetic_dex(*b"038", b"native-dropped-stage2");
        std::fs::write(
            rootfs.join("data/user/0/com.app/files/stage2.dex"),
            &dex_bytes,
        )
        .unwrap();
        // Mounted APK and staged native lib must be skipped
        std::fs::write(rootfs.join("data/app/com.app/base.apk"), b"PK\x03\x04apk").unwrap();
        std::fs::write(rootfs.join("data/local/tmp/libnative.so"), b"\x7fELF").unwrap();
        // Symlink must be skipped
        let _ = std::os::unix::fs::symlink(
            "/etc/passwd",
            rootfs.join("data/user/0/com.app/files/link"),
        );

        let mounted = vec!["/data/app/com.app/base.apk".to_owned()];
        let mut staged = BTreeSet::new();
        staged.insert("libnative.so".to_owned());
        let mut arts = Vec::new();
        let mut total = 0usize;
        sweep_rootfs_dir_into(rootfs, &mounted, &staged, &mut arts, &mut total);

        assert_eq!(arts.len(), 2, "arts: {arts:?}");
        assert!(arts.iter().any(|a| {
            a.kind == EvalArtifactKind::VfsFile
                && &*a.path == "/data/user/0/com.app/files/secret.bin"
                && a.bytes == b"KEY42"
        }));
        assert!(arts.iter().any(|a| {
            a.kind == EvalArtifactKind::DynamicDex
                && &*a.path == "/data/user/0/com.app/files/stage2.dex"
                && a.bytes == dex_bytes
        }));
    }
}
