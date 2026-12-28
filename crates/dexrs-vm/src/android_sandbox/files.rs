//! Every file the app's Java code asks for: one `stat`, one `read` and one `list` that all of
//! `java.io`, `java.nio.file` and `android.system.Os` go through.
//!
//! Three places have files: the app's own storage ([`crate::vfs::SandboxVfs`]), the installed
//! package (`base.apk` and its extracted libraries, read from the APK), and the rest of the
//! device, which the native bridge answers for, or [`ProcessView`] without one.

use super::{AndroidObj, EvalResult, EvalValue, Evaluator, Rc, Reason, refuse, vfs};
use crate::procfs::{
    APP_PROCESS, Errno, FileStat, ProcessIdentity, ProcessView, ReadError, S_IFDIR, S_IFREG,
    file_identity, is_env_path, resolve_links,
};
use dexrs_plugin::limits::limits;

/// Read permission in [`FileStat::allows`].
pub(crate) const R_OK: u32 = 4;
/// Write permission.
pub(crate) const W_OK: u32 = 2;
/// Execute (or search) permission.
pub(crate) const X_OK: u32 = 1;

/// `AID_SYSTEM`, the owner of installed packages.
const SYSTEM: u32 = 1000;
/// `AID_SHELL`.
const SHELL: u32 = 2000;
/// `AID_MEDIA_RW`, the group of shared storage.
const MEDIA_RW: u32 = 1023;

impl Evaluator<'_, '_> {
    /// The numbers of the app's process.
    #[allow(
        clippy::unused_self,
        reason = "the one place that says which process this session emulates"
    )]
    fn process_identity(&self) -> ProcessIdentity {
        APP_PROCESS
    }

    /// The uid the app runs under.
    pub(crate) fn app_uid(&self) -> u32 {
        self.process_identity().uid
    }

    /// `stat(2)` (`lstat(2)` without `follow`).
    pub(crate) fn file_stat(&self, raw: &str, follow: bool) -> Result<FileStat, Errno> {
        let path = self.resolve_vfs_path(raw);
        if self.is_whiteout(&path) {
            return Err(Errno::ENOENT);
        }
        if let Some((target, bytes)) = self.open_fd_at(&path) {
            if !follow {
                let (dev, ino) = file_identity(&path);
                return Ok(FileStat {
                    mode: crate::procfs::S_IFLNK | 0o700,
                    uid: self.app_uid(),
                    gid: self.app_uid(),
                    size: 64,
                    ino,
                    dev,
                    mtime: self.clock_secs(),
                    link: Some(target),
                });
            }
            return match bytes {
                Some(bytes) => Ok(FileStat {
                    size: bytes.len() as u64,
                    ..self.owned(&target, S_IFREG | 0o600)
                }),
                None => self.file_stat(&target, true),
            };
        }
        if !is_env_path(&path) {
            return self.stored_stat(&path);
        }
        if let Some(answer) = self.jni_bridge.and_then(|b| b.env_stat(&path, follow)) {
            return answer;
        }
        if self.is_seeded(&path) {
            return self.stored_stat(&path);
        }
        self.with_process_view(|view| {
            let target = view.resolve(&path, follow)?;
            if is_env_path(&target) {
                view.stat(&target, follow)
            } else {
                self.stored_stat(&target)
            }
        })
    }

    /// `access(path, F_OK)`. A file the app may not `stat` is there all the same.
    pub(crate) fn file_exists(&self, raw: &str) -> bool {
        match self.file_stat(raw, true) {
            Ok(_) => true,
            Err(e) => {
                e == Errno::EACCES && {
                    let path = self.resolve_vfs_path(raw);
                    is_env_path(&path)
                        && (self
                            .jni_bridge
                            .is_some_and(|b| b.env_stat(&path, true).is_some())
                            || self.with_process_view(|view| view.exists(&path)))
                }
            }
        }
    }

    /// `access(path, want)` for [`R_OK`], [`W_OK`] and [`X_OK`].
    pub(crate) fn file_access(&self, raw: &str, want: u32) -> Result<(), Errno> {
        if want == 0 {
            return if self.file_exists(raw) {
                Ok(())
            } else {
                Err(self.file_stat(raw, true).err().unwrap_or(Errno::ENOENT))
            };
        }
        let stat = self.file_stat(raw, true)?;
        let path = self.resolve_vfs_path(raw);
        if want & W_OK != 0 && is_env_path(&path) {
            if let Some(e) = self.write_error(&path) {
                return Err(e);
            }
        }
        // The kernel lets a process into its own `/proc/self/fd`, whoever owns it.
        if !stat.allows(self.app_uid(), want) && !self.is_own_fd_dir(&path) {
            return Err(Errno::EACCES);
        }
        // SELinux also decides whether a directory can be listed, which its mode does not show.
        if want & R_OK != 0 && is_env_path(&path) && stat.is_dir() {
            self.file_names(raw)?;
        }
        Ok(())
    }

    /// The content of a file, or the error of opening or reading it.
    pub(crate) fn file_bytes(&mut self, raw: &str) -> EvalResult<Result<Rc<[u8]>, Errno>> {
        let mut path = self.resolve_vfs_path(raw);
        if self.is_whiteout(&path) {
            return Ok(Err(Errno::ENOENT));
        }
        if let Some((target, bytes)) = self.open_fd_at(&path) {
            if let Some(bytes) = bytes {
                return Ok(Ok(bytes));
            }
            path = target;
        }
        if is_device(&path) {
            return self.device_bytes(&path).map(Ok);
        }
        if is_env_path(&path) {
            if let Some(answer) = self.jni_bridge.and_then(|b| b.env_read(&path)) {
                return Ok(answer.map(Rc::from));
            }
            if !self.is_seeded(&path) {
                let read = self.with_process_view(|view| {
                    let target = view.resolve(&path, true).map_err(ReadError::Errno)?;
                    if is_env_path(&target) {
                        view.read(&target).map(Ok)
                    } else {
                        Ok(Err(target))
                    }
                });
                match read {
                    Ok(Ok(bytes)) => return Ok(Ok(Rc::from(bytes))),
                    Ok(Err(target)) => path = target,
                    Err(ReadError::Errno(e)) => return Ok(Err(e)),
                    Err(ReadError::Unknown) => {
                        return refuse(
                            Reason::Unmodelled,
                            "the content of a system file needs a native bridge",
                        );
                    }
                }
            }
        }
        let stat = match self.stored_stat(&path) {
            Ok(stat) => stat,
            Err(e) => return Ok(Err(e)),
        };
        if !stat.allows(self.app_uid(), R_OK) {
            return Ok(Err(Errno::EACCES));
        }
        if stat.is_dir() {
            return Ok(Err(Errno::EISDIR));
        }
        if let Some(bytes) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&path)) {
            return Ok(Ok(bytes));
        }
        if self.is_virtual_apk_path(&path) {
            return self.installed_apk();
        }
        let bytes = self.read_virtual_native_lib(&path)?;
        Ok(bytes.map(Rc::from).ok_or(Errno::ENOENT))
    }

    /// What a stream over a device reads: nothing, or more than programs take from an endless one.
    fn device_bytes(&mut self, path: &str) -> EvalResult<Rc<[u8]>> {
        const ENDLESS: usize = 1 << 16;
        let mut out = Vec::new();
        if path != "/dev/null" {
            self.charge(ENDLESS as u64 / 8)?;
            while out.len() < ENDLESS {
                let word = if path == "/dev/zero" {
                    0
                } else {
                    self.sandbox_random_long()
                };
                out.extend(word.to_le_bytes());
            }
        }
        Ok(Rc::from(out))
    }

    /// The entries of a directory, sorted.
    pub(crate) fn file_names(&self, raw: &str) -> Result<Vec<String>, Errno> {
        let path = self.resolve_vfs_path(raw);
        if self.is_whiteout(&path) {
            return Err(Errno::ENOENT);
        }
        if is_env_path(&path) {
            let answer = self.jni_bridge.and_then(|b| b.env_list(&path));
            let answered = answer.is_some();
            let mut names = match answer {
                Some(answer) => answer?,
                None => match self.with_process_view(|view| view.list(&path)) {
                    Err(Errno::ENOENT) if self.is_seeded(&path) => Vec::new(),
                    names => names?,
                },
            };
            if self.is_own_fd_dir(&path) {
                if let Some(sb) = &self.sandbox {
                    names.extend(sb.android.open_fds.keys().map(i32::to_string));
                }
            }
            if let Some(sb) = &self.sandbox {
                if !answered {
                    names.extend(sb.vfs.list_dir(&path).unwrap_or_default());
                }
                let dir = path.trim_end_matches('/');
                names.retain(|name| !sb.vfs.is_hidden(&format!("{dir}/{name}")));
            }
            names.sort();
            names.dedup();
            return Ok(names);
        }
        let stat = self.stored_stat(&path)?;
        if !stat.is_dir() {
            return Err(Errno::ENOTDIR);
        }
        if !stat.allows(self.app_uid(), R_OK) {
            return Err(Errno::EACCES);
        }
        let mut names = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.list_dir(&path))
            .unwrap_or_default();
        let install = self.app_install();
        if let Some(apk) = self.sandbox.as_ref().and_then(|sb| sb.apk_ctx) {
            if path == install.code_dir() {
                names.push("base.apk".to_owned());
                if self.has_native_lib_dir() {
                    names.push("lib".to_owned());
                }
            } else if self.has_native_lib_dir() && path == install.native_lib_root() {
                names.push(crate::app_install::PRIMARY_INSTRUCTION_SET.to_owned());
            } else if path == install.native_lib_dir() && self.extracts_native_libs() {
                names.extend(apk.list_native_libs());
            }
        }
        names.sort();
        names.dedup();
        names.retain(|name| !self.is_whiteout(&format!("{path}/{name}")));
        Ok(names)
    }

    /// `realpath(3)`, or the normalized path of a file that does not exist.
    pub(crate) fn canonical_path(&self, raw: &str) -> String {
        let path = self.resolve_vfs_path(raw);
        if let Some(rest) = path.strip_prefix("/sdcard") {
            if rest.is_empty() || rest.starts_with('/') {
                return format!("{}{rest}", vfs::SHARED_STORAGE[0]);
            }
        }
        if !is_env_path(&path) {
            return path;
        }
        resolve_links(&path, true, |p| Ok(self.link_target(p).ok())).unwrap_or(path)
    }

    /// `readlink(2)`.
    pub(crate) fn link_target(&self, raw: &str) -> Result<String, Errno> {
        self.file_stat(raw, false)?.link.ok_or(Errno::EINVAL)
    }

    /// Why the app cannot create, change or delete `path`, which no file of its own is.
    pub(crate) fn write_error(&self, raw: &str) -> Option<Errno> {
        let path = self.resolve_vfs_path(raw);
        if !is_env_path(&path) && !path.starts_with("/data/app/") && path != "/data/app" {
            return None;
        }
        if is_device(&path) {
            return None;
        }
        if self.file_stat(&path, true).is_ok_and(|s| s.is_dir()) {
            return Some(Errno::EISDIR);
        }
        let writable_mount = ["/data/", "/proc/", "/sys/", "/dev/"]
            .iter()
            .any(|m| path.starts_with(m));
        Some(if writable_mount {
            Errno::EACCES
        } else {
            Errno::EROFS
        })
    }

    /// Throws what `IoBridge.open` does for a failed `open(2)` of `path`.
    pub(crate) fn throw_open_error<T>(&mut self, path: &str, e: Errno) -> EvalResult<T> {
        let message = format!("{path}: {}", e.message("open"));
        self.throw_java("Ljava/io/FileNotFoundException;", Some(&message))
    }

    /// `ErrnoException.errno`, which its message names.
    pub(super) fn errno_of(&self, exception: &EvalValue) -> Option<Errno> {
        let EvalValue::Ref(id) = exception else {
            return None;
        };
        let message = self.heap.exception_info(*id)?.message?;
        let (_, name) = message.split_once(" failed: ")?;
        let name = name.split_once(" (").map_or(name, |(name, _)| name);
        match name.strip_prefix("errno ") {
            Some(n) => n.parse().ok().map(Errno),
            None => (1..=40)
                .map(Errno)
                .find(|e| e.describe().is_some_and(|(n, _)| n == name)),
        }
    }

    /// Where the library `file` of the APK lies on the device.
    pub(crate) fn installed_library(&self, file: &str) -> Option<String> {
        let apk = self.sandbox.as_ref()?.apk_ctx?;
        let known = apk.list_native_libs().iter().any(|n| n == file);
        known.then(|| format!("{}{file}", self.library_prefix()))
    }

    /// What precedes the file name in the path of the APK's libraries.
    pub(crate) fn library_prefix(&self) -> String {
        self.app_install()
            .library_prefix(self.extracts_native_libs())
    }

    /// Whether the installer copied the APK's libraries into `nativeLibraryDir`.
    pub(super) fn extracts_native_libs(&self) -> bool {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .is_some_and(|apk| apk.extract_native_libs() != Some(false))
    }

    /// The installer makes `lib/arm64` for an app with arm64 libraries, extracted or not.
    fn has_native_lib_dir(&self) -> bool {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .is_some_and(|apk| !apk.list_native_libs().is_empty())
    }

    /// The bytes of `base.apk`. Streams open at the same time share them.
    fn installed_apk(&mut self) -> EvalResult<Result<Rc<[u8]>, Errno>> {
        let Some(sb) = self.sandbox.as_mut() else {
            return Ok(Err(Errno::ENOENT));
        };
        if let Some(bytes) = sb
            .android
            .apk_file
            .as_ref()
            .and_then(std::rc::Weak::upgrade)
        {
            return Ok(Ok(bytes));
        }
        let Some(bytes) = sb.apk_ctx.and_then(|apk| apk.apk_bytes()) else {
            return refuse(Reason::Unmodelled, "the APK is not one file here");
        };
        if bytes.len() > limits().vfs_bytes {
            return refuse(Reason::Size, "base.apk exceeds budget");
        }
        let bytes: Rc<[u8]> = Rc::from(bytes);
        sb.android.apk_file = Some(Rc::downgrade(&bytes));
        Ok(Ok(bytes))
    }

    fn installed_apk_size(&self) -> u64 {
        let Some(sb) = &self.sandbox else { return 0 };
        let path = self.virtual_apk_path();
        if sb.vfs.is_file(&path) {
            return sb.vfs.length(&path);
        }
        let Some(apk) = sb.apk_ctx else { return 0 };
        apk.apk_bytes().map_or_else(
            // An APK unpacked into a directory has no length of its own.
            || apk.list_apk_entries().len().max(1) as u64 * 1024,
            |bytes| bytes.len() as u64,
        )
    }

    fn is_whiteout(&self, path: &str) -> bool {
        self.sandbox
            .as_ref()
            .is_some_and(|sb| sb.vfs.is_hidden(path))
    }

    /// Whether the sandbox's storage holds `path`: the analyst put it there, or runidbg its own
    /// system libraries.
    fn is_seeded(&self, path: &str) -> bool {
        path != "/" && self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(path))
    }

    fn clock_secs(&self) -> i64 {
        self.sandbox
            .as_ref()
            .map_or(crate::device::START_WALL_MS, |sb| sb.clock.wall_ms())
            / 1000
    }

    /// A [`FileStat`] of the app's own `path`, without a size.
    fn owned(&self, path: &str, mode: u32) -> FileStat {
        let (dev, ino) = file_identity(path);
        FileStat {
            mode,
            uid: self.app_uid(),
            gid: self.app_uid(),
            ino,
            dev,
            mtime: crate::device::START_WALL_MS / 1000,
            ..FileStat::default()
        }
    }

    /// `stat` of a file in the app's storage or of the installed package.
    fn stored_stat(&self, path: &str) -> Result<FileStat, Errno> {
        const DIR_SIZE: u64 = 4096;
        let sb = self.sandbox.as_ref().ok_or(Errno::ENOENT)?;
        let install = self.app_install();
        let installed_dir = self.has_native_lib_dir()
            && (path == install.native_lib_root() || path == install.native_lib_dir());
        let is_dir = installed_dir || sb.vfs.is_directory(path);
        let library = self.virtual_native_lib_file(path);
        if !is_dir && library.is_none() && !self.is_virtual_apk_path(path) && !sb.vfs.is_file(path)
        {
            let above = path.rsplit_once('/').map_or("", |(dir, _)| dir);
            return Err(if above.is_empty() || !sb.vfs.is_file(above) {
                Errno::ENOENT
            } else {
                Errno::ENOTDIR
            });
        }
        let kind = if is_dir { S_IFDIR } else { S_IFREG };
        let mut stat = self.owned(path, kind);
        let data_dir = format!("/data/user/0/{}", sb.vfs.package_name());
        let own_mode = u32::from(sb.vfs.mode(path).unwrap_or(vfs::MODE_READ)) << 6;
        let (owner, mode) = match path {
            "/data" | "/data/app" | "/data/data" | "/data/user/0" => ((SYSTEM, SYSTEM), 0o771),
            "/data/user" => ((SYSTEM, SYSTEM), 0o711),
            "/data/local" => ((0, 0), 0o751),
            "/data/local/tmp" => ((SHELL, SHELL), 0o771),
            _ if path.starts_with("/data/app/") => {
                let code = path.starts_with(install.code_dir());
                let mode = match (is_dir, code) {
                    (true, true) => 0o755,
                    (true, false) => 0o771,
                    _ if library.is_some() => 0o755,
                    _ => 0o644,
                };
                ((SYSTEM, SYSTEM), mode)
            }
            _ if path.starts_with("/sdcard") || path.starts_with("/storage") => {
                ((stat.uid, MEDIA_RW), if is_dir { 0o2770 } else { 0o660 })
            }
            _ if is_env_path(path) => ((0, 0), if is_dir { 0o755 } else { 0o644 }),
            _ if is_dir
                && path
                    .strip_prefix(&data_dir)
                    .is_some_and(|d| matches!(d, "/files" | "/cache" | "/code_cache")) =>
            {
                ((stat.uid, stat.gid), own_mode | 0o071)
            }
            _ => ((stat.uid, stat.gid), own_mode),
        };
        (stat.uid, stat.gid) = owner;
        stat.mode |= mode;
        if let Some(ms) = sb.vfs.modified(path) {
            stat.mtime = ms.div_euclid(1000);
        }
        stat.size = if is_dir {
            DIR_SIZE
        } else if sb.vfs.is_file(path) {
            sb.vfs.length(path)
        } else if let Some(file) = library {
            let entry = format!("lib/arm64-v8a/{file}");
            let apk = sb.apk_ctx;
            apk.and_then(|a| a.apk_entry_size(&entry))
                .or_else(|| {
                    apk.and_then(|a| a.native_lib(&file))
                        .map(|b| b.len() as u64)
                })
                .unwrap_or(0)
        } else {
            self.installed_apk_size()
        };
        Ok(stat)
    }

    /// The Java-side open file `path` names under `/proc/<pid>/fd`: its target and the
    /// bytes of one that was unlinked or made up when it was opened.
    fn open_fd_at(&self, path: &str) -> Option<(String, Option<Rc<[u8]>>)> {
        let (dir, fd) = path.rsplit_once('/')?;
        if !self.is_own_fd_dir(dir) {
            return None;
        }
        let fd: i32 = fd.parse().ok()?;
        self.sandbox.as_ref()?.android.open_fds.get(&fd).cloned()
    }

    /// Whether `path` is `/proc/self/fd` under one of its names.
    fn is_own_fd_dir(&self, path: &str) -> bool {
        let Some(process) = path
            .strip_prefix("/proc/")
            .and_then(|p| p.strip_suffix("/fd"))
        else {
            return false;
        };
        let pid = self.process_identity().pid.to_string();
        let own = |s: &str| s == "self" || s == pid;
        match process.split_once("/task/") {
            Some((process, tid)) => own(process) && tid == pid,
            None => own(process) || process == "thread-self",
        }
    }

    fn with_process_view<T>(&self, f: impl FnOnce(&ProcessView<'_>) -> T) -> T {
        let install = self.app_install();
        let name = self.effective_package_name();
        let fds = self.sandbox.as_ref().map_or_else(Vec::new, |sb| {
            sb.android
                .open_fds
                .iter()
                .map(|(fd, (path, _))| (*fd, path.clone()))
                .collect()
        });
        f(&ProcessView {
            device: self.policy.sandbox.device,
            id: self.process_identity(),
            name: &name,
            install: &install,
            apk_size: self.installed_apk_size(),
            fds,
            now: self.clock_secs(),
        })
    }

    /// The path a `File` or `Path` argument names.
    pub(crate) fn path_of(&self, v: &EvalValue) -> Option<String> {
        match self.android_obj(v)? {
            AndroidObj::File(p) | AndroidObj::Path(p) => Some(p.clone()),
            _ => None,
        }
    }
}

/// Whether writing to `path` reaches a device that swallows it.
pub(crate) fn is_device(path: &str) -> bool {
    matches!(
        path,
        "/dev/null" | "/dev/zero" | "/dev/random" | "/dev/urandom"
    )
}
