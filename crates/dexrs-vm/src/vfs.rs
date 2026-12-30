//! Virtual filesystem (VFS) and bounded pure-Rust ZIP reader for
//! [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
//!
//! By default (`rw_root == None`, including `PureFold` and remote HTTP sessions), every file
//! written via `FileOutputStream` or created via `File.createNewFile()` lives strictly in memory
//! inside [`SandboxVfs`], bounded by `limits.vfs_files` and `limits.vfs_bytes`. Local
//! two-process `--runidbg` / `--script` sessions may optionally attach a confined mode-`0700`
//! temporary `tmpfs` `rw_root` shared with `runidbg` (strictly rejecting `..`, NULs, and symlinks
//! at every path component). Dynamically loaded stage-2 DEX/JAR payloads (`InMemoryDexClassLoader`,
//! `DexClassLoader`, `PathClassLoader`, `DexFile`) and written VFS files are exported via
//! [`SandboxVfs::all_artifacts`] into [`SandboxReport::artifacts`](crate::SandboxReport::artifacts).

use dexrs_plugin::limits::limits;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dexrs_plugin::{EvalArtifact, EvalArtifactKind};

use crate::app_install::AppInstallPaths;
use crate::refusal::{Reason, Refusal};

/// Where the shared storage really lies, and the links that lead there besides `/sdcard`.
pub(crate) const SHARED_STORAGE: [&str; 3] = [
    "/storage/emulated/0",
    "/storage/self/primary",
    "/mnt/sdcard",
];

/// Whether no app can have put `path` where it is: what is there is the sandbox's, `runidbg`'s own
/// system library, the installed APK or a library of it. An open file under `/proc/self/fd`
/// holds what the app wrote.
#[must_use]
pub fn is_system_partition(path: &str) -> bool {
    if let Some(installed) = path.strip_prefix("/data/app/") {
        return installed.ends_with("/base.apk") || installed.contains("/lib/arm64/");
    }
    crate::is_env_path(path) && !path.starts_with("/proc/self/fd/")
}

/// Normalizes an Android package name into a safe single path segment for VFS paths.
#[must_use]
pub fn sanitize_package_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty()
        && trimmed != "."
        && trimmed != ".."
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        trimmed.to_owned()
    } else {
        "com.example.app".to_owned()
    }
}

/// In-memory virtual filesystem and dynamic artifact store for a sandbox session.
#[derive(Clone, Debug)]
pub struct SandboxVfs {
    files: BTreeMap<String, Rc<[u8]>>,
    dirs: BTreeSet<String>,
    whiteouts: BTreeSet<String>,
    mounted_paths: BTreeSet<String>,
    rw_root: Option<PathBuf>,
    total_bytes: usize,
    artifacts: Vec<EvalArtifact>,
    artifact_bytes: usize,
    package_name: String,
    /// Emulated `Build.VERSION.SDK_INT` gating the `/data/app` install layout.
    sdk_int: i32,
    /// Install paths of `package_name` on `sdk_int` (see [`AppInstallPaths`]).
    app_install: AppInstallPaths,
    default_dir: String,
    generation: u64,
    /// Permission bits (`rwx`) and modification times the app set, by path.
    modes: BTreeMap<String, u8>,
    times: BTreeMap<String, i64>,
}

/// The `x` permission bit of [`SandboxVfs::mode`].
pub const MODE_EXEC: u8 = 1;
/// The `w` permission bit of [`SandboxVfs::mode`].
pub const MODE_WRITE: u8 = 2;
/// The `r` permission bit of [`SandboxVfs::mode`].
pub const MODE_READ: u8 = 4;

impl Default for SandboxVfs {
    fn default() -> Self {
        Self::new("com.example.app")
    }
}

impl SandboxVfs {
    /// Creates a new in-memory virtual filesystem pre-populated with standard Android app
    /// directories for `package_name` on the default device profile's API level.
    #[must_use]
    pub fn new(package_name: &str) -> Self {
        Self::with_sdk(package_name, crate::DeviceProfile::default().sdk_int())
    }

    /// Creates a new in-memory virtual filesystem pre-populated with standard Android app
    /// directories for `package_name`, laying out `/data/app` as a device on `sdk_int` does
    /// (see [`AppInstallPaths`]).
    #[must_use]
    pub fn with_sdk(package_name: &str, sdk_int: i32) -> Self {
        let pkg = sanitize_package_name(package_name);
        let app_install = AppInstallPaths::new(&pkg, sdk_int);
        let mut dirs = BTreeSet::new();
        for base in [
            "/",
            "/data",
            "/data/data",
            "/data/user",
            "/data/user/0",
            "/data/app",
            "/sdcard",
            "/tmp",
        ] {
            dirs.insert(base.to_owned());
        }
        for pkg_dir in [
            format!("/data/user/0/{pkg}"),
            format!("/data/user/0/{pkg}/files"),
            format!("/data/user/0/{pkg}/cache"),
            format!("/data/user/0/{pkg}/code_cache"),
        ]
        .into_iter()
        .chain(app_install.install_dirs())
        {
            dirs.insert(pkg_dir);
        }
        let default_dir = format!("/data/user/0/{pkg}/files");
        Self {
            files: BTreeMap::new(),
            dirs,
            whiteouts: BTreeSet::new(),
            mounted_paths: BTreeSet::new(),
            rw_root: None,
            total_bytes: 0,
            artifacts: Vec::new(),
            artifact_bytes: 0,
            package_name: pkg,
            sdk_int,
            app_install,
            default_dir,
            generation: 0,
            modes: BTreeMap::new(),
            times: BTreeMap::new(),
        }
    }

    /// Attaches a shared confined host directory (typically a `0700` `tmpfs` rootfs shared with
    /// `runidbg`) so regular file/directory operations execute directly against the shared rootfs.
    pub fn attach_rw_root(&mut self, root: PathBuf) {
        let _ = fs::create_dir_all(&root);
        for d in self.dirs.clone() {
            if d != "/" {
                if let Some(hp) = resolve_confined_host(&root, &d) {
                    let _ = fs::create_dir_all(hp);
                }
            }
        }
        let existing: Vec<(String, Rc<[u8]>)> = self
            .files
            .iter()
            .map(|(k, v)| (k.clone(), Rc::clone(v)))
            .collect();
        self.rw_root = Some(root);
        for (p, data) in existing {
            if let Some(hp) = self.resolve_host(&p) {
                if let Some(parent) = hp.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::write(&hp, &*data);
            }
        }
    }

    /// Returns the attached shared host rootfs directory, if any.
    #[must_use]
    pub fn rw_root(&self) -> Option<&Path> {
        self.rw_root.as_deref()
    }

    /// Updates the emulated package name and ensures `/data/user/0/<pkg>/{files,cache,code_cache}`
    /// and the package code directory ([`AppInstallPaths::code_dir`]) exist in both the
    /// in-memory and shared `rw_root` views.
    pub fn set_package_name(&mut self, package_name: &str) {
        let pkg = sanitize_package_name(package_name);
        self.package_name.clone_from(&pkg);
        self.ensure_package_dirs();
    }

    /// Updates the emulated API level gating the `/data/app` install layout and ensures the
    /// resulting package code directory exists.
    pub fn set_sdk_int(&mut self, sdk_int: i32) {
        if sdk_int != self.sdk_int {
            self.sdk_int = sdk_int;
            self.ensure_package_dirs();
        }
    }

    /// Emulated API level gating the `/data/app` install layout.
    #[must_use]
    pub const fn sdk_int(&self) -> i32 {
        self.sdk_int
    }

    /// Install paths (`base.apk`, code and native library directories) of the emulated package.
    #[must_use]
    pub const fn app_install(&self) -> &AppInstallPaths {
        &self.app_install
    }

    fn ensure_package_dirs(&mut self) {
        let pkg = self.package_name.clone();
        let install = AppInstallPaths::new(&pkg, self.sdk_int);
        let old = std::mem::replace(&mut self.app_install, install);
        // The installed files move along with the name.
        if let (Some(from), Some(to)) = (
            self.resolve_host(old.code_dir()),
            self.resolve_host(self.app_install.code_dir()),
        ) {
            if from != to && from.is_dir() && !to.exists() {
                if let Some(parent) = to.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::rename(&from, &to);
                if let Some(parent) = from.parent() {
                    let _ = fs::remove_dir(parent);
                }
            }
        }
        if old != self.app_install {
            for dir in old.install_dirs() {
                self.dirs.remove(&dir);
            }
        }
        self.default_dir = format!("/data/user/0/{pkg}/files");
        for pkg_dir in [
            format!("/data/user/0/{pkg}"),
            format!("/data/user/0/{pkg}/files"),
            format!("/data/user/0/{pkg}/cache"),
            format!("/data/user/0/{pkg}/code_cache"),
        ]
        .into_iter()
        .chain(self.app_install.install_dirs())
        {
            self.dirs.insert(pkg_dir.clone());
            if let Some(hp) = self.resolve_host(&pkg_dir) {
                let _ = fs::create_dir_all(hp);
            }
        }
        self.generation = self.generation.saturating_add(1);
    }

    /// Marks `path` as a pre-mounted read-only artifact (e.g. `base.apk`) so [`Self::all_artifacts`]
    /// skips re-exporting it unless overwritten by guest code.
    pub fn mark_mounted(&mut self, path: &str) {
        let norm = self.resolve_path(path);
        self.mounted_paths.insert(norm);
    }

    /// Hides `path` via a whiteout entry and deletes any existing file/empty directory at `path`.
    pub fn hide(&mut self, path: &str) {
        let norm = self.resolve_path(path);
        if norm == "/" {
            return;
        }
        let _ = self.delete(&norm);
        if self.whiteouts.insert(norm) {
            self.generation = self.generation.saturating_add(1);
        }
    }

    /// Returns `true` if `path` (or any ancestor directory) is hidden by a whiteout.
    #[must_use]
    pub fn is_hidden(&self, path: &str) -> bool {
        if self.whiteouts.is_empty() {
            return false;
        }
        let norm = self.resolve_path(path);
        self.is_hidden_norm(&norm)
    }

    fn is_hidden_norm(&self, norm: &str) -> bool {
        if self.whiteouts.is_empty() {
            return false;
        }
        if self.whiteouts.contains(norm) {
            // Hiding a file deletes it, so one in the shared rootfs was created since, by native
            // code.
            return !self
                .resolve_host(norm)
                .is_some_and(|hp| fs::symlink_metadata(hp).is_ok_and(|m| m.is_file()));
        }
        let mut cur = parent_of(norm);
        while !cur.is_empty() && cur != "/" {
            if self.whiteouts.contains(cur) {
                return true;
            }
            cur = parent_of(cur);
        }
        false
    }

    /// Returns all active whiteout paths.
    #[must_use]
    pub fn whiteouts(&self) -> &BTreeSet<String> {
        &self.whiteouts
    }

    fn resolve_host(&self, norm: &str) -> Option<PathBuf> {
        let root = self.rw_root.as_deref()?;
        resolve_confined_host(root, norm)
    }

    /// Returns the sanitized Android package name associated with this VFS.
    #[must_use]
    pub fn package_name(&self) -> &str {
        &self.package_name
    }

    /// Monotonic counter incremented whenever a VFS file is written or a file/directory is
    /// deleted.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Cleans `.`, `..`, and duplicate `/` segments from `raw`, always returning a path starting
    /// with `/`.
    #[must_use]
    pub fn normalize_path(raw: &str) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for seg in raw.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    let _ = parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            "/".to_owned()
        } else {
            let mut out = String::with_capacity(raw.len().saturating_add(1));
            for seg in parts {
                out.push('/');
                out.push_str(seg);
            }
            out
        }
    }

    /// Resolves `raw` against this VFS: absolute paths are normalized directly; relative paths
    /// resolve under `/data/user/0/<pkg>/files/`, and legacy `/data/data/<pkg>` paths are
    /// canonicalized to `/data/user/0/<pkg>`. Every name of the shared storage is `/sdcard`, where
    /// runidbg keeps it too.
    #[must_use]
    pub fn resolve_path(&self, raw: &str) -> String {
        let norm = if raw.starts_with('/') {
            Self::normalize_path(raw)
        } else if raw.is_empty() {
            Self::normalize_path(&self.default_dir)
        } else {
            Self::normalize_path(&format!("{}/{raw}", self.default_dir))
        };
        for name in SHARED_STORAGE {
            match norm.strip_prefix(name) {
                Some("") => return "/sdcard".to_owned(),
                Some(rest) if rest.starts_with('/') => return format!("/sdcard{rest}"),
                _ => {}
            }
        }
        let legacy_prefix = format!("/data/data/{}", self.package_name);
        if norm == legacy_prefix {
            format!("/data/user/0/{}", self.package_name)
        } else if let Some(rest) = norm.strip_prefix(&legacy_prefix) {
            if rest.starts_with('/') {
                format!("/data/user/0/{}{rest}", self.package_name)
            } else {
                norm
            }
        } else {
            norm
        }
    }

    /// Returns all currently stored VFS files (`normalized_path -> shared bytes`).
    #[must_use]
    pub fn files(&self) -> &BTreeMap<String, Rc<[u8]>> {
        &self.files
    }

    /// Returns cumulative bytes currently stored across all VFS files.
    #[must_use]
    pub const fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Writes `data` to `path` (overwriting or appending), enforcing `limits.vfs_files` and
    /// `limits.vfs_bytes`, rejecting regular-file ancestors, and registering ancestor
    /// directories automatically.
    pub fn write_bytes(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Refusal> {
        let norm = self.resolve_path(path);
        if norm == "/" || (!self.is_hidden_norm(&norm) && self.is_directory_norm(&norm)) {
            return Err(Refusal::new(Reason::Throws, "VFS path is a directory"));
        }
        let mut anc = parent_of(&norm);
        while !anc.is_empty() && anc != "/" {
            if self.is_file_norm(anc) {
                return Err(Refusal::new(
                    Reason::Throws,
                    "VFS ancestor is a regular file",
                ));
            }
            anc = parent_of(anc);
        }
        self.whiteouts.remove(&norm);
        self.mounted_paths.remove(&norm);
        if let Some(hp) = self.resolve_host(&norm) {
            let existing_len = fs::symlink_metadata(&hp)
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map(|m| m.len() as usize);
            if existing_len.is_none() && self.files.len() >= limits().vfs_files {
                return Err(Refusal::new(
                    Reason::Budget,
                    "VFS file count limit exceeded",
                ));
            }
            let new_len = if append {
                existing_len
                    .unwrap_or(0)
                    .checked_add(data.len())
                    .ok_or_else(|| Refusal::new(Reason::Budget, "VFS total byte limit exceeded"))?
            } else {
                data.len()
            };
            if new_len > limits().vfs_bytes {
                return Err(Refusal::new(
                    Reason::Budget,
                    "VFS total byte limit exceeded",
                ));
            }
            self.register_ancestors(&norm);
            if let Some(parent) = hp.parent() {
                if fs::create_dir_all(parent).is_err() {
                    return Err(Refusal::new(Reason::Throws, "VFS parent dir create failed"));
                }
            }
            let write_res = if append {
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&hp)
                    .and_then(|mut f| f.write_all(data))
            } else {
                fs::write(&hp, data)
            };
            if write_res.is_err() {
                return Err(Refusal::new(Reason::Throws, "VFS host write failed"));
            }
            self.generation = self.generation.saturating_add(1);
            return Ok(());
        }
        let existing_len = self.files.get(&norm).map(|b| b.len());
        if existing_len.is_none() && self.files.len() >= limits().vfs_files {
            return Err(Refusal::new(
                Reason::Budget,
                "VFS file count limit exceeded",
            ));
        }
        let new_total = if append {
            self.total_bytes
                .checked_add(data.len())
                .ok_or_else(|| Refusal::new(Reason::Budget, "VFS total byte limit exceeded"))?
        } else {
            self.total_bytes
                .saturating_sub(existing_len.unwrap_or(0))
                .checked_add(data.len())
                .ok_or_else(|| Refusal::new(Reason::Budget, "VFS total byte limit exceeded"))?
        };
        if new_total > limits().vfs_bytes {
            return Err(Refusal::new(
                Reason::Budget,
                "VFS total byte limit exceeded",
            ));
        }
        self.register_ancestors(&norm);
        if append {
            if let Some(existing) = self.files.get(&norm) {
                let mut combined = Vec::with_capacity(existing.len().saturating_add(data.len()));
                combined.extend_from_slice(existing);
                combined.extend_from_slice(data);
                self.files.insert(norm, Rc::from(combined));
            } else {
                self.files.insert(norm, Rc::from(data));
            }
        } else {
            self.files.insert(norm, Rc::from(data));
        }
        self.total_bytes = new_total;
        self.generation = self.generation.saturating_add(1);
        Ok(())
    }

    /// Writes `data` at byte `offset` inside `path` (creating the file or zero-extending it as
    /// needed without truncating existing trailing bytes).
    pub fn write_at(&mut self, path: &str, offset: usize, data: &[u8]) -> Result<(), Refusal> {
        let norm = self.resolve_path(path);
        if norm == "/" || (!self.is_hidden_norm(&norm) && self.is_directory_norm(&norm)) {
            return Err(Refusal::new(Reason::Throws, "VFS path is a directory"));
        }
        let mut anc = parent_of(&norm);
        while !anc.is_empty() && anc != "/" {
            if self.is_file_norm(anc) {
                return Err(Refusal::new(
                    Reason::Throws,
                    "VFS ancestor is a regular file",
                ));
            }
            anc = parent_of(anc);
        }
        let end = offset
            .checked_add(data.len())
            .ok_or_else(|| Refusal::new(Reason::Budget, "VFS total byte limit exceeded"))?;
        self.whiteouts.remove(&norm);
        self.mounted_paths.remove(&norm);
        if let Some(hp) = self.resolve_host(&norm) {
            let existing_len = fs::symlink_metadata(&hp)
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map(|m| m.len() as usize);
            if existing_len.is_none() && self.files.len() >= limits().vfs_files {
                return Err(Refusal::new(
                    Reason::Budget,
                    "VFS file count limit exceeded",
                ));
            }
            let new_len = existing_len.unwrap_or(0).max(end);
            if new_len > limits().vfs_bytes {
                return Err(Refusal::new(
                    Reason::Budget,
                    "VFS total byte limit exceeded",
                ));
            }
            self.register_ancestors(&norm);
            if let Some(parent) = hp.parent() {
                if fs::create_dir_all(parent).is_err() {
                    return Err(Refusal::new(Reason::Throws, "VFS parent dir create failed"));
                }
            }
            // Never pass `truncate(true)`: preserve bytes before `offset` and after `end`.
            let write_res = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&hp)
                .and_then(|mut f| {
                    f.seek(SeekFrom::Start(offset as u64))?;
                    f.write_all(data)
                });
            if write_res.is_err() {
                return Err(Refusal::new(Reason::Throws, "VFS host write_at failed"));
            }
            self.generation = self.generation.saturating_add(1);
            return Ok(());
        }
        let existing_len = self.files.get(&norm).map(|b| b.len());
        if existing_len.is_none() && self.files.len() >= limits().vfs_files {
            return Err(Refusal::new(
                Reason::Budget,
                "VFS file count limit exceeded",
            ));
        }
        let new_len = existing_len.unwrap_or(0).max(end);
        let new_total = self
            .total_bytes
            .saturating_sub(existing_len.unwrap_or(0))
            .checked_add(new_len)
            .ok_or_else(|| Refusal::new(Reason::Budget, "VFS total byte limit exceeded"))?;
        if new_total > limits().vfs_bytes {
            return Err(Refusal::new(
                Reason::Budget,
                "VFS total byte limit exceeded",
            ));
        }
        self.register_ancestors(&norm);
        let mut buf = self
            .files
            .get(&norm)
            .map(|b| b.to_vec())
            .unwrap_or_default();
        if buf.len() < end {
            buf.resize(end, 0);
        }
        if !data.is_empty() {
            if let Some(dst) = buf.get_mut(offset..end) {
                dst.copy_from_slice(data);
            }
        }
        self.files.insert(norm, Rc::from(buf));
        self.total_bytes = new_total;
        self.generation = self.generation.saturating_add(1);
        Ok(())
    }

    fn is_file_norm(&self, norm: &str) -> bool {
        if self.is_hidden_norm(norm) {
            return false;
        }
        if let Some(hp) = self.resolve_host(norm) {
            return fs::symlink_metadata(&hp).is_ok_and(|m| m.is_file());
        }
        self.files.contains_key(norm)
    }

    fn is_directory_norm(&self, norm: &str) -> bool {
        if self.is_hidden_norm(norm) {
            return false;
        }
        // The shared rootfs is authoritative: native code may have removed the directory.
        match self.resolve_host(norm) {
            Some(hp) => fs::symlink_metadata(hp).is_ok_and(|m| m.is_dir()),
            None => self.dirs.contains(norm),
        }
    }

    /// Reads a zero-copy shared reference to the stored bytes of `path`, if it exists as a VFS
    /// file.
    #[must_use]
    pub fn read_rc(&self, path: &str) -> Option<Rc<[u8]>> {
        let norm = self.resolve_path(path);
        if self.is_hidden_norm(&norm) {
            return None;
        }
        if let Some(hp) = self.resolve_host(&norm) {
            if fs::symlink_metadata(&hp).is_ok_and(|m| m.is_file()) {
                return fs::read(&hp).ok().map(Rc::from);
            }
            return None;
        }
        self.files.get(&norm).cloned()
    }

    /// Reads at most `n` bytes at `at` of `path`, without the rest of the file.
    #[must_use]
    pub fn read_at(&self, path: &str, at: usize, n: usize) -> Option<Vec<u8>> {
        let norm = self.resolve_path(path);
        if self.is_hidden_norm(&norm) {
            return None;
        }
        if let Some(hp) = self.resolve_host(&norm) {
            let mut file = fs::File::open(&hp).ok()?;
            file.seek(SeekFrom::Start(at as u64)).ok()?;
            let mut out = Vec::new();
            file.take(n as u64).read_to_end(&mut out).ok()?;
            return Some(out);
        }
        let bytes = self.files.get(&norm)?;
        let from = at.min(bytes.len());
        let to = from.saturating_add(n).min(bytes.len());
        bytes.get(from..to).map(<[u8]>::to_vec)
    }

    /// Reads the stored bytes of `path`, if it exists as an in-memory VFS file.
    #[must_use]
    pub fn read_bytes(&self, path: &str) -> Option<&[u8]> {
        let norm = self.resolve_path(path);
        if self.is_hidden_norm(&norm) {
            return None;
        }
        self.files.get(&norm).map(|b| &**b)
    }

    /// Whether `path` exists in the VFS as either a file or a directory.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        self.is_file_norm(&norm) || self.is_directory_norm(&norm)
    }

    /// Whether `path` exists in the VFS as a regular file.
    #[must_use]
    pub fn is_file(&self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        self.is_file_norm(&norm)
    }

    /// Whether `path` exists in the VFS as a directory.
    #[must_use]
    pub fn is_directory(&self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        self.is_directory_norm(&norm)
    }

    /// Byte length of `path` if it is a regular file, or `0` otherwise.
    #[must_use]
    pub fn length(&self, path: &str) -> u64 {
        let norm = self.resolve_path(path);
        if self.is_hidden_norm(&norm) {
            return 0;
        }
        if let Some(hp) = self.resolve_host(&norm) {
            return fs::symlink_metadata(&hp)
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map_or(0, |m| m.len());
        }
        self.files.get(&norm).map_or(0, |b| b.len() as u64)
    }

    /// The owner's permission bits of `path`, `None` when it does not exist. A new file is
    /// `rw-`, as the platform's umask leaves it.
    #[must_use]
    pub fn mode(&self, path: &str) -> Option<u8> {
        let norm = self.resolve_path(path);
        let default = if self.is_directory_norm(&norm) {
            MODE_READ | MODE_WRITE | MODE_EXEC
        } else if self.is_file_norm(&norm) {
            MODE_READ | MODE_WRITE
        } else {
            return None;
        };
        Some(self.modes.get(&norm).copied().unwrap_or(default))
    }

    /// Sets or clears permission `bits` of `path`; `false` when it does not exist.
    pub fn set_mode(&mut self, path: &str, bits: u8, on: bool) -> bool {
        let Some(mode) = self.mode(path) else {
            return false;
        };
        let mode = if on { mode | bits } else { mode & !bits };
        self.modes.insert(self.resolve_path(path), mode);
        true
    }

    /// The modification time the app gave `path`.
    #[must_use]
    pub fn modified(&self, path: &str) -> Option<i64> {
        self.times.get(&self.resolve_path(path)).copied()
    }

    /// Sets the modification time of `path`; `false` when it does not exist.
    pub fn set_modified(&mut self, path: &str, ms: i64) -> bool {
        let exists = self.exists(path);
        if exists {
            self.times.insert(self.resolve_path(path), ms);
        }
        exists
    }

    /// Creates a single directory `path` if its parent directory already exists and `path` does
    /// not yet exist.
    pub fn mkdir(&mut self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        if norm == "/" || self.is_file_norm(&norm) || self.is_directory_norm(&norm) {
            return false;
        }
        if self.dirs.len() >= limits().vfs_files.saturating_mul(8) {
            return false;
        }
        let parent = parent_of(&norm);
        if !self.is_directory_norm(parent) {
            return false;
        }
        self.whiteouts.remove(&norm);
        if let Some(hp) = self.resolve_host(&norm) {
            if fs::create_dir(&hp).is_err() {
                return false;
            }
        }
        self.dirs.insert(norm);
        self.generation = self.generation.saturating_add(1);
        true
    }

    /// Creates directory `path` and any missing parent directories, returning `false` if `path`
    /// already exists or an ancestor is a regular file.
    pub fn mkdirs(&mut self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        if norm == "/" || self.is_file_norm(&norm) || self.is_directory_norm(&norm) {
            return false;
        }
        let mut to_create = Vec::new();
        let mut cur = norm.as_str();
        while !cur.is_empty() && cur != "/" {
            if self.is_file_norm(cur) {
                return false;
            }
            if self.is_directory_norm(cur) {
                break;
            }
            to_create.push(cur.to_owned());
            cur = parent_of(cur);
        }
        if self.dirs.len().saturating_add(to_create.len()) > limits().vfs_files.saturating_mul(8) {
            return false;
        }
        for dir in &to_create {
            self.whiteouts.remove(dir);
            self.dirs.insert(dir.clone());
        }
        if let Some(hp) = self.resolve_host(&norm) {
            if fs::create_dir_all(&hp).is_err() {
                return false;
            }
        }
        self.generation = self.generation.saturating_add(1);
        true
    }

    /// Renames a file or a directory (with its contents) as `rename(2)` does: the target's parent
    /// must exist, and an existing target is replaced only by its own kind, a directory only
    /// when it is empty.
    pub fn rename(&mut self, from: &str, to: &str) -> bool {
        let (from, to) = (self.resolve_path(from), self.resolve_path(to));
        let from_dir = self.is_directory_norm(&from);
        if from == "/" || !(from_dir || self.is_file_norm(&from)) {
            return false;
        }
        if from == to {
            return true;
        }
        let (from_prefix, to_prefix) = (format!("{from}/"), format!("{to}/"));
        if to.starts_with(&from_prefix) || !self.is_directory_norm(parent_of(&to)) {
            return false;
        }
        if self.is_directory_norm(&to) {
            let empty = self.list_dir(&to).is_some_and(|names| names.is_empty());
            if !from_dir || !empty {
                return false;
            }
        } else if from_dir && self.is_file_norm(&to) {
            return false;
        }
        if let (Some(host_from), Some(host_to)) = (self.resolve_host(&from), self.resolve_host(&to))
        {
            if fs::rename(host_from, host_to).is_err() {
                return false;
            }
        }
        let moved = |path: &str| -> Option<String> {
            if path == from {
                return Some(to.clone());
            }
            path.strip_prefix(&from_prefix)
                .map(|rest| format!("{to_prefix}{rest}"))
        };
        if let Some(old) = self.files.remove(&to) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
        }
        self.files = std::mem::take(&mut self.files)
            .into_iter()
            .map(|(path, data)| (moved(&path).unwrap_or(path), data))
            .collect();
        for set in [&mut self.dirs, &mut self.mounted_paths] {
            *set = std::mem::take(set)
                .into_iter()
                .map(|path| moved(&path).unwrap_or(path))
                .collect();
        }
        if let Some(mode) = self.modes.remove(&from) {
            self.modes.insert(to.clone(), mode);
        }
        self.times.remove(&from);
        self.whiteouts.remove(&to);
        self.generation = self.generation.saturating_add(1);
        true
    }

    /// Deletes a file or an empty non-root directory from the VFS.
    pub fn delete(&mut self, path: &str) -> bool {
        let norm = self.resolve_path(path);
        self.modes.remove(&norm);
        self.times.remove(&norm);
        if let Some(hp) = self.resolve_host(&norm) {
            if let Ok(meta) = fs::symlink_metadata(&hp) {
                let ok = if meta.is_dir() {
                    norm != "/" && fs::remove_dir(&hp).is_ok()
                } else {
                    fs::remove_file(&hp).is_ok()
                };
                if ok {
                    self.files.remove(&norm);
                    self.dirs.remove(&norm);
                    self.mounted_paths.remove(&norm);
                    self.generation = self.generation.saturating_add(1);
                    return true;
                }
            }
        }
        if let Some(old) = self.files.remove(&norm) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
            self.generation = self.generation.saturating_add(1);
            return true;
        }
        if norm != "/" && self.dirs.contains(&norm) {
            let prefix = format!("{norm}/");
            let has_child = self.files.keys().any(|k| k.starts_with(&prefix))
                || self.dirs.iter().any(|d| d.starts_with(&prefix));
            if !has_child && self.dirs.remove(&norm) {
                self.generation = self.generation.saturating_add(1);
                return true;
            }
        }
        false
    }

    /// Lists direct child entry names (sorted, deduplicated) of directory `path`, or `None` if
    /// `path` is not a directory.
    #[must_use]
    pub fn list_dir(&self, path: &str) -> Option<Vec<String>> {
        let norm = self.resolve_path(path);
        if !self.is_directory_norm(&norm) {
            return None;
        }
        let prefix = if norm == "/" {
            "/".to_owned()
        } else {
            format!("{norm}/")
        };
        let mut children = BTreeSet::new();
        if let Some(hp) = self.resolve_host(&norm) {
            if let Ok(rd) = fs::read_dir(&hp) {
                for ent in rd.flatten() {
                    if let Some(name) = ent.file_name().to_str() {
                        if name.starts_with(".dexrs_") {
                            continue;
                        }
                        let child_norm = format!("{prefix}{name}");
                        if !self.is_hidden_norm(&child_norm) {
                            children.insert(name.to_owned());
                        }
                    }
                }
            }
        }
        for key in self.files.keys().chain(self.dirs.iter()) {
            if key == &norm {
                continue;
            }
            if let Some(rest) = key.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('/') && !self.is_hidden_norm(key) {
                    children.insert(rest.to_owned());
                }
            }
        }
        Some(children.into_iter().collect())
    }

    /// Records a captured dynamic artifact (`DynamicDex`, `DynamicJar`, or `VfsFile`),
    /// deduplicating by `(kind, path)` and enforcing `limits.artifacts` and
    /// `limits.vfs_bytes`.
    pub fn record_artifact(
        &mut self,
        kind: EvalArtifactKind,
        path: impl Into<Box<str>>,
        bytes: Vec<u8>,
    ) {
        let path = path.into();
        if let Some(existing) = self
            .artifacts
            .iter_mut()
            .find(|a| a.kind == kind && a.path == path)
        {
            let new_total = self
                .artifact_bytes
                .saturating_sub(existing.bytes.len())
                .saturating_add(bytes.len());
            if new_total <= limits().vfs_bytes {
                self.artifact_bytes = new_total;
                existing.bytes = bytes;
            }
            return;
        }
        if self.artifacts.len() >= limits().artifacts {
            return;
        }
        let Some(new_total) = self.artifact_bytes.checked_add(bytes.len()) else {
            return;
        };
        if new_total > limits().vfs_bytes {
            return;
        }
        self.artifact_bytes = new_total;
        self.artifacts.push(EvalArtifact { kind, path, bytes });
    }

    /// Returns all captured dynamic DEX/JAR artifacts plus all VFS files written during the
    /// session (as [`EvalArtifactKind::VfsFile`]), deduplicated by `(kind, path)` and bounded by
    /// `limits.artifacts` and `limits.vfs_bytes`.
    #[must_use]
    pub fn all_artifacts(&self) -> Vec<EvalArtifact> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<(u8, String)> = BTreeSet::new();
        let mut emitted_bytes: usize = 0;

        for art in &self.artifacts {
            if out.len() >= limits().artifacts {
                break;
            }
            let key = (artifact_kind_ord(art.kind), art.path.to_string());
            if !seen.insert(key) {
                continue;
            }
            if emitted_bytes
                .checked_add(art.bytes.len())
                .is_none_or(|t| t > limits().vfs_bytes)
            {
                continue;
            }
            emitted_bytes = emitted_bytes.saturating_add(art.bytes.len());
            out.push(art.clone());
        }

        if let Some(root) = self.rw_root.as_deref() {
            let mut host_files = Vec::new();
            collect_rw_root_files(root, "", &mut host_files, limits().artifacts * 2);
            host_files.sort_by(|a, b| a.0.cmp(&b.0));
            for (guest_path, host_path) in host_files {
                if out.len() >= limits().artifacts {
                    break;
                }
                if self.is_hidden_norm(&guest_path)
                    || self.mounted_paths.contains(&guest_path)
                    || is_system_partition(&guest_path)
                {
                    continue;
                }
                let key = (
                    artifact_kind_ord(EvalArtifactKind::VfsFile),
                    guest_path.clone(),
                );
                if !seen.insert(key) {
                    continue;
                }
                let Ok(bytes) = fs::read(&host_path) else {
                    continue;
                };
                if emitted_bytes
                    .checked_add(bytes.len())
                    .is_none_or(|t| t > limits().vfs_bytes)
                {
                    continue;
                }
                emitted_bytes = emitted_bytes.saturating_add(bytes.len());
                out.push(EvalArtifact {
                    kind: EvalArtifactKind::VfsFile,
                    path: guest_path.into_boxed_str(),
                    bytes,
                });
            }
        } else {
            for (path, bytes) in &self.files {
                if out.len() >= limits().artifacts {
                    break;
                }
                if self.is_hidden_norm(path)
                    || self.mounted_paths.contains(path)
                    || is_system_partition(path)
                {
                    continue;
                }
                let key = (artifact_kind_ord(EvalArtifactKind::VfsFile), path.clone());
                if !seen.insert(key) {
                    continue;
                }
                if emitted_bytes
                    .checked_add(bytes.len())
                    .is_none_or(|t| t > limits().vfs_bytes)
                {
                    continue;
                }
                emitted_bytes = emitted_bytes.saturating_add(bytes.len());
                out.push(EvalArtifact {
                    kind: EvalArtifactKind::VfsFile,
                    path: path.clone().into_boxed_str(),
                    bytes: bytes.to_vec(),
                });
            }
        }

        out
    }

    /// Returns a snapshot of all current VFS files (from `rw_root` when mounted, or in-memory).
    #[must_use]
    pub fn snapshot_files(&self) -> Vec<(String, Vec<u8>)> {
        if let Some(root) = self.rw_root.as_deref() {
            let mut host_files = Vec::new();
            collect_rw_root_files(root, "", &mut host_files, limits().vfs_files);
            host_files.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = Vec::new();
            for (guest_path, host_path) in host_files {
                if self.is_hidden_norm(&guest_path) {
                    continue;
                }
                if let Ok(bytes) = fs::read(&host_path) {
                    out.push((guest_path, bytes));
                }
            }
            return out;
        }
        self.files
            .iter()
            .filter(|(k, _)| !self.is_hidden_norm(k))
            .map(|(k, v)| (k.clone(), v.to_vec()))
            .collect()
    }

    fn register_ancestors(&mut self, norm: &str) {
        let mut cur = parent_of(norm);
        while !cur.is_empty() && cur != "/" {
            if self.dirs.len() >= limits().vfs_files.saturating_mul(8) {
                break;
            }
            if !self.dirs.insert(cur.to_owned()) {
                break;
            }
            cur = parent_of(cur);
        }
    }
}

const fn artifact_kind_ord(kind: EvalArtifactKind) -> u8 {
    match kind {
        EvalArtifactKind::DynamicDex => 0,
        EvalArtifactKind::DynamicJar => 1,
        EvalArtifactKind::VfsFile => 2,
    }
}

fn resolve_confined_host(root: &Path, norm: &str) -> Option<PathBuf> {
    if !norm.starts_with('/') || norm.contains('\0') {
        return None;
    }
    if norm == "/" {
        return Some(root.to_path_buf());
    }
    let mut out = root.to_path_buf();
    for seg in norm.trim_start_matches('/').split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return None;
        }
        out.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&out) {
            if meta.file_type().is_symlink() {
                return None;
            }
        }
    }
    Some(out)
}

fn collect_rw_root_files(
    dir: &Path,
    guest_prefix: &str,
    out: &mut Vec<(String, PathBuf)>,
    cap: usize,
) {
    if out.len() >= cap {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        if out.len() >= cap {
            break;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = ent.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.starts_with(".dexrs_") {
            continue;
        }
        let guest = format!("{guest_prefix}/{name}");
        if meta.is_dir() {
            collect_rw_root_files(&path, &guest, out, cap);
        } else if meta.is_file() {
            out.push((guest, path));
        }
    }
}

fn parent_of(norm: &str) -> &str {
    if norm == "/" || norm.is_empty() {
        return "/";
    }
    match norm.rfind('/') {
        Some(0) | None => "/",
        Some(idx) => norm.get(..idx).unwrap_or("/"),
    }
}

// =============================================================================
// Minimal Pure-Rust Bounded ZIP Reader (STORED + DEFLATE via miniz_oxide)
// =============================================================================

/// Metadata of one entry parsed from an in-memory ZIP archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntryInfo {
    /// Entry path inside the ZIP archive.
    pub name: String,
    /// Compression method (`0` = STORED, `8` = DEFLATE).
    pub method: u16,
    /// Compressed byte size from the central directory.
    pub compressed_size: usize,
    /// Uncompressed byte size from the central directory.
    pub uncompressed_size: usize,
    /// Byte offset of the local file header in the ZIP buffer.
    pub local_header_offset: usize,
    /// Whether this entry denotes a directory (name ends with `/`).
    pub is_dir: bool,
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([*slice.first()?, *slice.get(1)?]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([
        *slice.first()?,
        *slice.get(1)?,
        *slice.get(2)?,
        *slice.get(3)?,
    ]))
}

/// Detailed failure returned by [`read_zip_entries_detailed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZipEntriesError {
    /// The ZIP central directory declared more entries than `limits.zip_entries`.
    TooManyEntries {
        /// Entry count declared in the archive EOCD.
        count: usize,
        /// Active `limits.zip_entries` cap.
        limit: usize,
    },
    /// Archive structure was truncated or malformed.
    Malformed(&'static str),
}

/// Parses the central directory of an in-memory ZIP buffer, enforcing `limits.zip_entries` with
/// zero panics on malformed inputs.
pub fn read_zip_entries(zip_bytes: &[u8]) -> Result<Vec<ZipEntryInfo>, &'static str> {
    read_zip_entries_detailed(zip_bytes).map_err(|err| match err {
        ZipEntriesError::TooManyEntries { .. } => {
            "ZIP archive exceeds limits.zip_entries (set `[limits] zip_entries = 0` in default.toml)"
        }
        ZipEntriesError::Malformed(msg) => msg,
    })
}

/// Like [`read_zip_entries`], preserving the archive entry count and active cap when
/// `limits.zip_entries` is exceeded so callers can emit actionable hints.
pub(crate) fn read_zip_entries_detailed(
    zip_bytes: &[u8],
) -> Result<Vec<ZipEntryInfo>, ZipEntriesError> {
    const EOCD_MIN_LEN: usize = 22;
    const MAX_COMMENT: usize = 65_535;
    if zip_bytes.len() < EOCD_MIN_LEN {
        return Err(ZipEntriesError::Malformed("ZIP archive too small"));
    }
    let min_eocd = zip_bytes
        .len()
        .saturating_sub(EOCD_MIN_LEN.saturating_add(MAX_COMMENT));
    let max_eocd = zip_bytes.len() - EOCD_MIN_LEN;

    let mut eocd_pos = None;
    for pos in (min_eocd..=max_eocd).rev() {
        if zip_bytes.get(pos..pos + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            let comment_len = usize::from(read_u16_le(zip_bytes, pos + 20).unwrap_or(0));
            if pos
                .checked_add(EOCD_MIN_LEN)
                .and_then(|v| v.checked_add(comment_len))
                == Some(zip_bytes.len())
            {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let Some(eocd) = eocd_pos else {
        return Err(ZipEntriesError::Malformed(
            "ZIP end-of-central-directory signature not found",
        ));
    };

    let total_entries = usize::from(
        read_u16_le(zip_bytes, eocd + 10)
            .ok_or(ZipEntriesError::Malformed("truncated ZIP EOCD entry count"))?,
    );
    let limit = limits().zip_entries;
    if total_entries > limit {
        return Err(ZipEntriesError::TooManyEntries {
            count: total_entries,
            limit,
        });
    }
    let cd_size = read_u32_le(zip_bytes, eocd + 12)
        .ok_or(ZipEntriesError::Malformed("truncated ZIP EOCD size"))? as usize;
    let cd_offset = read_u32_le(zip_bytes, eocd + 16)
        .ok_or(ZipEntriesError::Malformed("truncated ZIP EOCD offset"))?
        as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or(ZipEntriesError::Malformed(
            "ZIP central directory range overflow",
        ))?;
    if cd_end > eocd {
        return Err(ZipEntriesError::Malformed(
            "ZIP central directory out of bounds",
        ));
    }

    let mut entries = Vec::with_capacity(total_entries.min(64));
    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos.checked_add(46).is_none_or(|end| end > cd_end) {
            return Err(ZipEntriesError::Malformed(
                "truncated ZIP central directory header",
            ));
        }
        if zip_bytes.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err(ZipEntriesError::Malformed(
                "invalid ZIP central directory entry signature",
            ));
        }
        let method = read_u16_le(zip_bytes, pos + 10)
            .ok_or(ZipEntriesError::Malformed("truncated ZIP method"))?;
        let compressed_size = read_u32_le(zip_bytes, pos + 20)
            .ok_or(ZipEntriesError::Malformed("truncated ZIP compressed size"))?
            as usize;
        let uncompressed_size = read_u32_le(zip_bytes, pos + 24).ok_or(
            ZipEntriesError::Malformed("truncated ZIP uncompressed size"),
        )? as usize;
        let name_len = usize::from(
            read_u16_le(zip_bytes, pos + 28)
                .ok_or(ZipEntriesError::Malformed("truncated ZIP name"))?,
        );
        let extra_len = usize::from(
            read_u16_le(zip_bytes, pos + 30)
                .ok_or(ZipEntriesError::Malformed("truncated ZIP extra"))?,
        );
        let comment_len = usize::from(
            read_u16_le(zip_bytes, pos + 32)
                .ok_or(ZipEntriesError::Malformed("truncated ZIP comment"))?,
        );
        let local_header_offset = read_u32_le(zip_bytes, pos + 42)
            .ok_or(ZipEntriesError::Malformed("truncated ZIP local offset"))?
            as usize;

        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or(ZipEntriesError::Malformed("ZIP entry name overflow"))?;
        let next_pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or(ZipEntriesError::Malformed("ZIP entry header overflow"))?;
        if next_pos > cd_end {
            return Err(ZipEntriesError::Malformed(
                "ZIP central directory entry exceeds bounds",
            ));
        }
        let name_bytes = zip_bytes
            .get(name_start..name_end)
            .ok_or(ZipEntriesError::Malformed("ZIP entry name out of bounds"))?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        let is_dir = name.ends_with('/');

        entries.push(ZipEntryInfo {
            name,
            method,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            is_dir,
        });
        pos = next_pos;
    }

    Ok(entries)
}

/// Error returned when extracting a ZIP entry from an in-memory archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZipReadError {
    /// Entry exceeded the caller's byte budget (or `limits.zip_entry_bytes`); carries attempted
    /// compressed/decompressed work in bytes.
    Budget(usize),
    /// Archive or entry was malformed or used an unsupported compression method; carries the
    /// diagnostic message and compressed/inspected work in bytes.
    Malformed {
        /// Human-readable error detail suitable for `java.util.zip.ZipException`.
        message: &'static str,
        /// Compressed or inspected byte work to charge against VM fuel.
        work: usize,
    },
}

/// Where the data of a pre-parsed entry lies in `zip_bytes`, `None` for a broken archive.
pub fn zip_entry_data(zip_bytes: &[u8], entry: &ZipEntryInfo) -> Option<std::ops::Range<usize>> {
    let header = zip_bytes.get(entry.local_header_offset..)?;
    if header.get(..4)? != [0x50, 0x4b, 0x03, 0x04] {
        return None;
    }
    let skip = 30 + usize::from(read_u16_le(header, 26)?) + usize::from(read_u16_le(header, 28)?);
    let start = entry.local_header_offset.checked_add(skip)?;
    let end = start.checked_add(entry.compressed_size)?;
    (end <= zip_bytes.len()).then_some(start..end)
}

/// Extracts and decompresses a pre-parsed [`ZipEntryInfo`] from `zip_bytes`, supporting `STORED`
/// (method `0`) and `DEFLATE` (method `8`) bounded to `max_bytes.min(limits.zip_entry_bytes)`.
pub fn read_zip_entry_info(
    zip_bytes: &[u8],
    entry: &ZipEntryInfo,
    max_bytes: usize,
) -> Result<Vec<u8>, ZipReadError> {
    let cap = max_bytes.min(limits().zip_entry_bytes);
    let compressed_work = entry.compressed_size.max(1);
    if entry.uncompressed_size > cap {
        return Err(ZipReadError::Budget(compressed_work));
    }
    let lh = entry.local_header_offset;
    let malformed = |message: &'static str| ZipReadError::Malformed {
        message,
        work: compressed_work,
    };
    if lh.checked_add(30).is_none_or(|end| end > zip_bytes.len()) {
        return Err(malformed("truncated ZIP local file header"));
    }
    if zip_bytes.get(lh..lh + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
        return Err(malformed("invalid ZIP local file header signature"));
    }
    let lh_name_len = usize::from(
        read_u16_le(zip_bytes, lh + 26).ok_or_else(|| malformed("truncated LFH name"))?,
    );
    let lh_extra_len = usize::from(
        read_u16_le(zip_bytes, lh + 28).ok_or_else(|| malformed("truncated LFH extra"))?,
    );
    let data_start = lh
        .checked_add(30)
        .and_then(|v| v.checked_add(lh_name_len))
        .and_then(|v| v.checked_add(lh_extra_len))
        .ok_or_else(|| malformed("ZIP local header overflow"))?;
    let data_end = data_start
        .checked_add(entry.compressed_size)
        .ok_or_else(|| malformed("ZIP compressed data overflow"))?;
    let payload = zip_bytes
        .get(data_start..data_end)
        .ok_or_else(|| malformed("ZIP entry payload out of bounds"))?;

    match entry.method {
        0 => {
            if payload.len() > cap {
                return Err(ZipReadError::Budget(payload.len().max(1)));
            }
            Ok(payload.to_vec())
        }
        8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(payload, cap) {
            Ok(out) => Ok(out),
            Err(err) => {
                let work = err.output.len().max(payload.len()).max(1);
                if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput {
                    Err(ZipReadError::Budget(work))
                } else {
                    Err(ZipReadError::Malformed {
                        message: "ZIP deflate decompression failed",
                        work,
                    })
                }
            }
        },
        _ => Err(malformed("unsupported ZIP compression method")),
    }
}

/// Extracts and decompresses `entry_name` from an in-memory ZIP buffer, supporting `STORED`
/// (method `0`) and `DEFLATE` (method `8`) bounded to `max_bytes.min(limits.zip_entry_bytes)`.
pub fn read_zip_entry(
    zip_bytes: &[u8],
    entry_name: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, ZipReadError> {
    let entries = read_zip_entries(zip_bytes).map_err(|message| ZipReadError::Malformed {
        message,
        work: zip_bytes.len().clamp(1, limits().zip_entry_bytes),
    })?;
    let Some(entry) = entries.into_iter().find(|e| e.name == entry_name) else {
        return Ok(None);
    };
    read_zip_entry_info(zip_bytes, &entry, max_bytes).map(Some)
}

/// Inflates a raw DEFLATE stream (as `new Inflater(true)` or ZIP entry method 8 reads) bounded
/// to `limits.zip_entry_bytes`: returns the inflated bytes and the input bytes consumed.
pub fn inflate_raw_stream(input: &[u8]) -> Result<(Vec<u8>, usize), ZipReadError> {
    inflate_raw_bounded(input, limits().zip_entry_bytes, 0)
}

/// Inflates a zlib-wrapped DEFLATE stream (RFC 1950, as default `java.util.zip.InflaterInputStream`
/// / `new Inflater()` reads) bounded to `limits.zip_entry_bytes`: returns the inflated bytes and
/// the input bytes consumed.
pub fn inflate_zlib_stream(input: &[u8]) -> Result<(Vec<u8>, usize), ZipReadError> {
    inflate_bounded(
        input,
        limits().zip_entry_bytes,
        0,
        miniz_oxide::DataFormat::Zlib,
    )
}

/// Sequentially parses a `java.util.zip.ZipInputStream` byte stream from its Local File Headers
/// (`PK\x03\x04`), supporting `STORED` (method 0) and streaming `DEFLATE` (method 8, including
/// bit-3 trailing Data Descriptors) while enforcing `limits.zip_entries`, `limits.zip_entry_bytes`,
/// and `limits.vfs_bytes`.
pub fn parse_zip_stream_entries(zip_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ZipReadError> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total_decompressed: usize = 0;
    let mut pos: usize = 0;

    while pos + 4 <= zip_bytes.len() {
        let sig = read_u32_le(zip_bytes, pos).unwrap_or(0);
        if sig == 0x0201_4b50 || sig == 0x0605_4b50 {
            // Reached Central Directory or EOCD: end of sequential local entries.
            break;
        }
        if sig != 0x0403_4b50 {
            if out.is_empty() {
                // Non-ZIP prefix or empty stream: Java ZipInputStream.getNextEntry() returns null.
                return Ok(Vec::new());
            }
            break;
        }
        if out.len() >= limits().zip_entries {
            return Err(ZipReadError::Budget(total_decompressed.max(1)));
        }
        if pos + 30 > zip_bytes.len() {
            return Err(ZipReadError::Malformed {
                message: "truncated ZIP local file header",
                work: total_decompressed.max(1),
            });
        }
        let flags = read_u16_le(zip_bytes, pos + 6).unwrap_or(0);
        let method = read_u16_le(zip_bytes, pos + 8).unwrap_or(0);
        let comp_size = read_u32_le(zip_bytes, pos + 18).unwrap_or(0) as usize;
        let uncomp_size = read_u32_le(zip_bytes, pos + 22).unwrap_or(0) as usize;
        let name_len = read_u16_le(zip_bytes, pos + 26).unwrap_or(0) as usize;
        let extra_len = read_u16_le(zip_bytes, pos + 28).unwrap_or(0) as usize;

        let name_start = pos + 30;
        let Some(name_end) = name_start.checked_add(name_len) else {
            return Err(ZipReadError::Malformed {
                message: "ZIP entry name overflow",
                work: total_decompressed.max(1),
            });
        };
        let Some(data_start) = name_end.checked_add(extra_len) else {
            return Err(ZipReadError::Malformed {
                message: "ZIP entry extra overflow",
                work: total_decompressed.max(1),
            });
        };
        if data_start > zip_bytes.len() {
            return Err(ZipReadError::Malformed {
                message: "truncated ZIP local header name/extra",
                work: total_decompressed.max(1),
            });
        }
        let name = String::from_utf8_lossy(zip_bytes.get(name_start..name_end).unwrap_or(&[]))
            .into_owned();
        let has_data_desc = (flags & 0x0008) != 0;
        let remaining_budget = limits().vfs_bytes.saturating_sub(total_decompressed);
        let entry_cap = limits().zip_entry_bytes.min(remaining_budget);

        let (entry_data, consumed) = match method {
            0 => {
                // STORED
                if comp_size > entry_cap {
                    return Err(ZipReadError::Budget(
                        total_decompressed.saturating_add(entry_cap).max(1),
                    ));
                }
                let Some(end) = data_start.checked_add(comp_size) else {
                    return Err(ZipReadError::Malformed {
                        message: "ZIP stored entry overflow",
                        work: total_decompressed.max(1),
                    });
                };
                if end > zip_bytes.len() {
                    return Err(ZipReadError::Malformed {
                        message: "truncated ZIP stored entry",
                        work: total_decompressed.max(1),
                    });
                }
                (
                    zip_bytes.get(data_start..end).unwrap_or(&[]).to_vec(),
                    comp_size,
                )
            }
            8 => {
                // DEFLATE (streaming inflate so we know exact consumed bytes even with bit-3 data descriptors)
                if !has_data_desc && uncomp_size > entry_cap {
                    return Err(ZipReadError::Budget(
                        total_decompressed.saturating_add(entry_cap).max(1),
                    ));
                }
                let input = if !has_data_desc && comp_size > 0 {
                    let Some(end) = data_start.checked_add(comp_size) else {
                        return Err(ZipReadError::Malformed {
                            message: "ZIP deflate entry overflow",
                            work: total_decompressed.max(1),
                        });
                    };
                    if end > zip_bytes.len() {
                        return Err(ZipReadError::Malformed {
                            message: "truncated ZIP deflate entry",
                            work: total_decompressed.max(1),
                        });
                    }
                    zip_bytes.get(data_start..end).unwrap_or(&[])
                } else {
                    zip_bytes.get(data_start..).unwrap_or(&[])
                };
                let (decompressed, in_used) =
                    inflate_raw_bounded(input, entry_cap, total_decompressed)?;
                let step = if !has_data_desc && comp_size > 0 {
                    comp_size
                } else {
                    in_used
                };
                (decompressed, step)
            }
            _ => {
                return Err(ZipReadError::Malformed {
                    message: "unsupported ZIP stream compression method",
                    work: total_decompressed.max(1),
                });
            }
        };

        total_decompressed = total_decompressed.saturating_add(entry_data.len());
        out.push((name, entry_data));
        pos = data_start.saturating_add(consumed);
        if has_data_desc {
            // Optional 4-byte signature `PK\x07\x08` (0x08074b50) followed by 12-byte descriptor.
            if read_u32_le(zip_bytes, pos) == Some(0x0807_4b50) {
                pos = pos.saturating_add(4);
            }
            pos = pos.saturating_add(12);
        }
    }

    Ok(out)
}

/// Inflates a raw DEFLATE stream with an explicit output cap and prior work count for budget
/// accounting. Returns `(inflated_bytes, input_bytes_consumed)`.
pub fn inflate_raw_bounded(
    input: &[u8],
    max_output: usize,
    prior_work: usize,
) -> Result<(Vec<u8>, usize), ZipReadError> {
    inflate_bounded(input, max_output, prior_work, miniz_oxide::DataFormat::Raw)
}

fn inflate_bounded(
    input: &[u8],
    max_output: usize,
    prior_work: usize,
    format: miniz_oxide::DataFormat,
) -> Result<(Vec<u8>, usize), ZipReadError> {
    let mut state = Box::new(miniz_oxide::inflate::stream::InflateState::new(format));
    let mut out = Vec::new();
    let mut in_pos = 0usize;
    let mut chunk = [0u8; 8192];

    loop {
        let slice = input.get(in_pos..).unwrap_or(&[]);
        let res = miniz_oxide::inflate::stream::inflate(
            &mut state,
            slice,
            &mut chunk,
            miniz_oxide::MZFlush::None,
        );
        in_pos = in_pos.saturating_add(res.bytes_consumed);
        if res.bytes_written > 0 {
            if out.len().saturating_add(res.bytes_written) > max_output {
                return Err(ZipReadError::Budget(
                    prior_work.saturating_add(out.len()).max(1),
                ));
            }
            out.extend_from_slice(chunk.get(..res.bytes_written).unwrap_or(&[]));
        }
        match res.status {
            Ok(miniz_oxide::MZStatus::StreamEnd) => return Ok((out, in_pos)),
            Ok(miniz_oxide::MZStatus::Ok) => {
                if res.bytes_consumed == 0 && res.bytes_written == 0 {
                    return Err(ZipReadError::Malformed {
                        message: "truncated ZIP deflate stream",
                        work: prior_work.saturating_add(out.len()).max(1),
                    });
                }
            }
            Ok(miniz_oxide::MZStatus::NeedDict) | Err(_) => {
                return Err(ZipReadError::Malformed {
                    message: "ZIP deflate stream decompression failed",
                    work: prior_work.saturating_add(out.len()).max(1),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_moves_a_directory_and_refuses_what_rename2_refuses() {
        let mut vfs = SandboxVfs::new("com.a");
        assert!(vfs.mkdirs("/data/stage/lib"));
        vfs.write_bytes("/data/stage/lib/a.so", b"elf", false)
            .unwrap();
        vfs.write_bytes("/data/full/x", b"x", false).unwrap();

        assert!(!vfs.rename("/data/stage", "/data/full"), "not empty");
        assert!(
            !vfs.rename("/data/stage", "/data/stage/lib/in"),
            "into itself"
        );
        assert!(!vfs.rename("/data/full/x", "/data/none/x"), "no parent");
        assert!(vfs.rename("/data/stage", "/data/done"));
        assert_eq!(vfs.read_bytes("/data/done/lib/a.so"), Some(&b"elf"[..]));
        assert!(!vfs.exists("/data/stage/lib"));
    }

    fn build_test_zip(entries: &[(&str, &[u8], u16)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data, method) in entries {
            let compressed = if method == 8 {
                miniz_oxide::deflate::compress_to_vec(data, 6)
            } else {
                data.to_vec()
            };
            let local_off = out.len() as u32;
            let name_bytes = name.as_bytes();
            // Local file header
            out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // time
            out.extend_from_slice(&0u16.to_le_bytes()); // date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unused)
            out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&compressed);

            // Central directory header
            cd.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
            cd.extend_from_slice(&20u16.to_le_bytes()); // version made
            cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
            cd.extend_from_slice(&0u16.to_le_bytes()); // flags
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // time
            cd.extend_from_slice(&0u16.to_le_bytes()); // date
            cd.extend_from_slice(&0u32.to_le_bytes()); // crc32
            cd.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // extra len
            cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
            cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
            cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_off = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn vfs_paths_files_dirs_and_caps() {
        assert_eq!(SandboxVfs::normalize_path("//a/./b/../c/"), "/a/c");
        assert_eq!(SandboxVfs::normalize_path("../../.."), "/");
        assert_eq!(SandboxVfs::normalize_path(""), "/");

        let mut vfs = SandboxVfs::new("com.test.app");
        assert!(vfs.is_directory("/data/data/com.test.app/files"));
        assert!(vfs.is_directory("/tmp"));
        assert!(!vfs.exists("/data/data/com.test.app/files/a.bin"));

        vfs.write_bytes("a.bin", b"hello", false).unwrap();
        assert_eq!(
            vfs.read_bytes("/data/data/com.test.app/files/a.bin"),
            Some(b"hello".as_slice())
        );
        vfs.write_bytes("/data/data/com.test.app/files/a.bin", b" world", true)
            .unwrap();
        assert_eq!(vfs.length("a.bin"), 11);
        assert_eq!(
            vfs.list_dir("/data/data/com.test.app/files"),
            Some(vec!["a.bin".to_owned()])
        );

        assert!(vfs.mkdir("/tmp/sub"));
        assert!(!vfs.mkdir("/tmp/sub"));
        assert!(vfs.mkdirs("/tmp/deep/nested/dir"));
        assert!(vfs.is_directory("/tmp/deep/nested/dir"));
        assert!(vfs.delete("/tmp/deep/nested/dir"));
        assert!(!vfs.exists("/tmp/deep/nested/dir"));

        // Overwriting does not double-count total_bytes
        vfs.write_bytes("a.bin", b"xy", false).unwrap();
        assert_eq!(vfs.total_bytes(), 2);

        // Enforce MAX_VFS_TOTAL_BYTES
        let huge = vec![0u8; limits().vfs_bytes];
        let err = vfs
            .write_bytes("/tmp/too_big.bin", &huge, false)
            .unwrap_err();
        assert_eq!(err.reason, Reason::Budget);
    }

    #[test]
    fn vfs_zip_reader_stored_deflate_and_malformed() {
        let zip = build_test_zip(&[
            ("hello.txt", b"stored payload!", 0),
            (
                "nested/stage2.dex",
                b"dex\n035\0deflated payload repeated repeated repeated",
                8,
            ),
            ("empty_dir/", b"", 0),
        ]);
        let entries = read_zip_entries(&zip).unwrap();
        assert_eq!(entries.len(), 3);
        assert!(!entries[0].is_dir);
        assert!(entries[2].is_dir);

        assert_eq!(
            read_zip_entry(&zip, "hello.txt", limits().zip_entry_bytes)
                .unwrap()
                .as_deref(),
            Some(b"stored payload!".as_slice())
        );
        assert_eq!(
            read_zip_entry(&zip, "nested/stage2.dex", limits().zip_entry_bytes)
                .unwrap()
                .as_deref(),
            Some(b"dex\n035\0deflated payload repeated repeated repeated".as_slice())
        );
        assert_eq!(
            read_zip_entry(&zip, "missing.txt", limits().zip_entry_bytes).unwrap(),
            None
        );

        // Budget enforcement distinguishes ZipReadError::Budget from Malformed.
        assert!(matches!(
            read_zip_entry(&zip, "nested/stage2.dex", 8),
            Err(ZipReadError::Budget(w)) if w >= 1
        ));

        // Lying central-directory uncompressed_size (zip bomb) still triggers Budget!
        let bomb_payload = vec![b'A'; 65_536];
        let mut bomb_zip = build_test_zip(&[("bomb.bin", &bomb_payload, 8)]);
        // Patch central directory uncompressed_size field to 16 so header pre-check passes,
        // forcing miniz_oxide::inflate::decompress_to_vec_with_limit to hit HasMoreOutput.
        let cd_pos = bomb_zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
            .unwrap();
        bomb_zip[cd_pos + 24..cd_pos + 28].copy_from_slice(&16u32.to_le_bytes());
        assert!(matches!(
            read_zip_entry(&bomb_zip, "bomb.bin", 1024),
            Err(ZipReadError::Budget(w)) if w >= 1024
        ));

        // Malformed ZIPs never panic and return ZipReadError::Malformed.
        assert!(read_zip_entries(b"").is_err());
        assert!(read_zip_entries(b"not a zip file at all 1234567890").is_err());
        let mut corrupt = zip.clone();
        // Flip the local file header signature of the second entry ("nested/stage2.dex").
        corrupt[entries[1].local_header_offset] ^= 0xFF;
        assert!(matches!(
            read_zip_entry(&corrupt, "nested/stage2.dex", limits().zip_entry_bytes),
            Err(ZipReadError::Malformed { work, .. }) if work >= 1
        ));
    }

    #[test]
    fn zip_entry_cap_default_and_actionable_hint() {
        assert_eq!(dexrs_plugin::limits::Limits::DEFAULT.zip_entries, 16_384);
        let mut eocd = [0u8; 22];
        eocd[0..4].copy_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        eocd[10..12].copy_from_slice(&20_000u16.to_le_bytes());
        assert!(matches!(
            read_zip_entries_detailed(&eocd),
            Err(ZipEntriesError::TooManyEntries {
                count: 20_000,
                limit: 16_384
            })
        ));
        let msg = read_zip_entries(&eocd).unwrap_err();
        assert!(msg.contains("[limits] zip_entries = 0"), "{msg}");
    }

    #[test]
    fn vfs_aliases_regular_file_ancestors_package_sanitization_and_generation() {
        // Package name sanitization rejects path traversal / slashes.
        let dirty = SandboxVfs::new("../evil/pkg");
        assert_eq!(dirty.package_name(), "com.example.app");
        assert_eq!(
            dirty.resolve_path("stage2.dex"),
            "/data/user/0/com.example.app/files/stage2.dex"
        );

        let mut vfs = SandboxVfs::new("com.acme.app");
        assert_eq!(vfs.generation(), 0);

        // /data/data/<pkg> aliases /data/user/0/<pkg> and matches relative default_dir.
        assert_eq!(
            vfs.resolve_path("stage2.dex"),
            "/data/user/0/com.acme.app/files/stage2.dex"
        );
        assert_eq!(
            vfs.resolve_path("/data/data/com.acme.app/files/stage2.dex"),
            "/data/user/0/com.acme.app/files/stage2.dex"
        );
        // Unrelated prefix with matching stem is NOT aliased.
        assert_eq!(
            vfs.resolve_path("/data/data/com.acme.app2/files/x.bin"),
            "/data/data/com.acme.app2/files/x.bin"
        );

        vfs.write_bytes("/data/data/com.acme.app/files/stage2.dex", b"dex!", false)
            .unwrap();
        assert_eq!(vfs.generation(), 1);
        assert_eq!(
            vfs.read_bytes("/data/user/0/com.acme.app/files/stage2.dex"),
            Some(b"dex!".as_slice())
        );
        assert_eq!(vfs.read_bytes("stage2.dex"), Some(b"dex!".as_slice()));

        // Regular-file ancestor rejection: /tmp/a then /tmp/a/b must fail with Reason::Throws.
        vfs.write_bytes("/tmp/a", b"file", false).unwrap();
        let gen_before = vfs.generation();
        let err = vfs.write_bytes("/tmp/a/b", b"child", false).unwrap_err();
        assert_eq!(err.reason, Reason::Throws);
        assert_eq!(vfs.generation(), gen_before);
        assert!(!vfs.exists("/tmp/a/b"));

        // Deleting a file increments generation.
        assert!(vfs.delete("/tmp/a"));
        assert_eq!(vfs.generation(), gen_before + 1);
        assert!(!vfs.delete("/tmp/a"));
        assert_eq!(vfs.generation(), gen_before + 1);
    }

    #[test]
    fn parse_zip_stream_entries_handles_stored_deflate_and_data_descriptor() {
        let mut z = build_test_zip(&[
            ("stored.txt", b"hello-stored", 0),
            ("deflated.txt", b"hello-deflated-payload-12345", 8),
        ]);
        let entries = parse_zip_stream_entries(&z).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            ("stored.txt".to_owned(), b"hello-stored".to_vec())
        );
        assert_eq!(
            entries[1],
            (
                "deflated.txt".to_owned(),
                b"hello-deflated-payload-12345".to_vec()
            )
        );

        // Bit-3 Data Descriptor DEFLATE stream (comp_size=0 in local header, trailing PK\x07\x08 + 12 bytes)
        z.clear();
        let comp = miniz_oxide::deflate::compress_to_vec(b"streamed-entry", 6);
        z.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        z.extend_from_slice(&20u16.to_le_bytes());
        z.extend_from_slice(&0x0008u16.to_le_bytes()); // bit 3 data descriptor
        z.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes()); // comp_size = 0
        z.extend_from_slice(&0u32.to_le_bytes()); // uncomp_size = 0
        z.extend_from_slice(&5u16.to_le_bytes()); // name_len
        z.extend_from_slice(&0u16.to_le_bytes()); // extra_len
        z.extend_from_slice(b"a.bin");
        z.extend_from_slice(&comp);
        z.extend_from_slice(&0x0807_4b50u32.to_le_bytes()); // data descriptor sig
        z.extend_from_slice(&0u32.to_le_bytes()); // crc
        z.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        z.extend_from_slice(&14u32.to_le_bytes());
        // Second entry immediately following data descriptor
        z.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        z.extend_from_slice(&20u16.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&0u32.to_le_bytes());
        z.extend_from_slice(&3u32.to_le_bytes());
        z.extend_from_slice(&3u32.to_le_bytes());
        z.extend_from_slice(&5u16.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(b"b.bin");
        z.extend_from_slice(b"XYZ");

        let dd_entries = parse_zip_stream_entries(&z).unwrap();
        assert_eq!(dd_entries.len(), 2);
        assert_eq!(
            dd_entries[0],
            ("a.bin".to_owned(), b"streamed-entry".to_vec())
        );
        assert_eq!(dd_entries[1], ("b.bin".to_owned(), b"XYZ".to_vec()));
    }
}
