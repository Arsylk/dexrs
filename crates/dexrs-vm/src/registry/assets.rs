//! `AssetManager`, and the descriptors an asset opens as: `ParcelFileDescriptor` and
//! `AssetFileDescriptor`.
//!
//! With a native bridge a descriptor is opened in the emulated process as well and both sides
//! know it by one number, so native code can read the `getFd()` it asks Java for.

use std::ops::Range;
use std::rc::Rc;

use super::builtins::make_native;
use super::support::{Handled, IO_EXCEPTION, ISE, NPE, arg, int, long, ret_int, void, with};
use super::{ClassDef, NativeHandle};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::procfs::Errno;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::EvalValue;
use crate::vfs::{self, ZipEntryInfo, ZipReadError};

const FNFE: &str = "Ljava/io/FileNotFoundException;";
const COMPRESSED: &str =
    "This file can not be opened as a file descriptor; it is probably compressed";
/// The platform's own resources are the first asset path of every manager.
const FRAMEWORK_COOKIES: usize = 1;

/// The archives a manager searches, the last added first.
#[derive(Debug)]
struct AssetManager {
    paths: Vec<String>,
}
native_object!(AssetManager, _s => "Landroid/content/res/AssetManager;");

#[derive(Debug)]
struct ParcelFd {
    /// `None` once closed or detached.
    fd: Option<i32>,
}
native_object!(ParcelFd, _s => "Landroid/os/ParcelFileDescriptor;");

#[derive(Debug)]
struct AssetFd {
    pfd: EvalValue,
    start: i64,
    /// Negative when unknown: up to the end of the file.
    len: i64,
}
native_object!(AssetFd, _s => "Landroid/content/res/AssetFileDescriptor;");

/// An entry of one of a manager's archives.
struct Found {
    archive: String,
    bytes: Rc<[u8]>,
    entry: ZipEntryInfo,
}

impl Evaluator<'_, '_> {
    /// The app's `AssetManager`, one object however it is reached: a path added to it stays.
    pub(crate) fn app_assets(&mut self) -> EvalResult<EvalValue> {
        self.charge(1)?;
        self.asset_singleton("AssetManager.app", true)
    }

    fn asset_singleton(&mut self, key: &str, app: bool) -> EvalResult<EvalValue> {
        let known = self.sandbox.as_ref();
        if let Some(v) = known.and_then(|sb| sb.android.singletons.get(key)) {
            return Ok(v.clone());
        }
        let paths = if app {
            vec![self.app_install().base_apk()]
        } else {
            Vec::new()
        };
        let v = self.alloc_native(make_native(AssetManager { paths }))?;
        if let Some(sb) = &mut self.sandbox {
            sb.android.singletons.insert(key.to_owned(), v.clone());
        }
        Ok(v)
    }

    /// Entry `name` of the archive `path`, `None` when there is no such entry or archive.
    fn archive_entry(&mut self, path: &str, name: &str) -> EvalResult<Option<Found>> {
        let Ok(bytes) = self.file_bytes(path)? else {
            return Ok(None);
        };
        let Ok(entries) = vfs::read_zip_entries(&bytes) else {
            return Ok(None);
        };
        self.charge(entries.len() as u64)?;
        let entry = entries.into_iter().find(|e| !e.is_dir && e.name == name);
        Ok(entry.map(|entry| Found {
            archive: path.to_owned(),
            bytes,
            entry,
        }))
    }

    /// The entries of the app's APK.
    pub(crate) fn apk_entries(&self) -> Vec<String> {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .map(dexrs_plugin::EvalApkContext::list_apk_entries)
            .unwrap_or_default()
    }

    /// The entries of every archive of the manager `v`, `None` when `v` is no modelled one.
    pub(crate) fn asset_entries(&mut self, v: &EvalValue) -> Option<EvalResult<Vec<String>>> {
        let h = self.native_of::<AssetManager>(v)?;
        Some((|| {
            let mut out = Vec::new();
            for path in with::<AssetManager, _>(&h, |a| a.paths.clone())? {
                if self.is_virtual_apk_path(&path) {
                    out.extend(self.apk_entries());
                } else if let Ok(bytes) = self.file_bytes(&path)? {
                    let entries = vfs::read_zip_entries(&bytes).unwrap_or_default();
                    out.extend(entries.into_iter().map(|e| e.name));
                }
            }
            Ok(out)
        })())
    }

    /// The archives of manager `h` in the order it searches them.
    fn search_order(&mut self, h: &NativeHandle) -> EvalResult<Vec<String>> {
        let mut paths = with::<AssetManager, _>(h, |a| a.paths.clone())?;
        paths.reverse();
        let base = self.app_install().base_apk();
        let has_apk = self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some());
        if !has_apk && paths.contains(&base) && self.file_stat(&base, true).is_err() {
            return refuse(Reason::Unmodelled, "the app's assets need its APK");
        }
        Ok(paths)
    }

    /// Takes `fd`, open in Java alone, to the number the emulated process opens `path` under.
    fn share_fd(&mut self, fd: i32, flags: i32) -> i32 {
        const CREATION: i32 = 0o100 | 0o200 | 0o1000;
        let Some(path) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.open_fds.get(&fd))
            .map(|(path, _)| path.clone())
        else {
            return fd;
        };
        let native = self
            .jni_bridge
            .and_then(|b| b.native_open(&path, flags & !CREATION));
        let (Some(Ok(native)), Some(sb)) = (native, &mut self.sandbox) else {
            return fd;
        };
        if let Some(file) = sb.android.open_fds.remove(&fd) {
            sb.android.open_fds.insert(native, file);
        }
        if let Some(at) = sb.android.fd_offsets.remove(&fd) {
            sb.android.fd_offsets.insert(native, at);
        }
        sb.android.native_fds.insert(native);
        native
    }

    /// `close(fd)`, on both sides when both have it.
    pub(crate) fn close_fd(&mut self, fd: i32) {
        let Some(sb) = &mut self.sandbox else { return };
        sb.android.open_fds.remove(&fd);
        sb.android.fd_offsets.remove(&fd);
        if sb.android.native_fds.remove(&fd) {
            if let Some(bridge) = self.jni_bridge {
                bridge.native_close(fd);
            }
        }
    }

    /// A `ParcelFileDescriptor` over a new descriptor of `path`.
    fn open_parcel(&mut self, path: &str, flags: i32) -> EvalResult<Result<EvalValue, Errno>> {
        let fd = match super::files::open_path(self, path, flags)? {
            Ok(fd) => fd,
            Err(e) => return Ok(Err(e)),
        };
        let fd = self.share_fd(fd, flags);
        self.alloc_native(make_native(ParcelFd { fd: Some(fd) }))
            .map(Ok)
    }

    /// The open descriptor of `ParcelFileDescriptor` `h`.
    fn parcel_fd(&mut self, h: &NativeHandle) -> EvalResult<i32> {
        match with::<ParcelFd, _>(h, |p| p.fd)? {
            Some(fd) => Ok(fd),
            None => self.throw_java(ISE, Some("Already closed")),
        }
    }

    fn fd_object(&mut self, fd: i32) -> EvalResult<EvalValue> {
        self.alloc_android_obj(
            "Ljava/io/FileDescriptor;",
            AndroidObj::FileDescriptor { fd },
        )
    }

    /// `ParcelFileDescriptor.getStatSize`: -1 for anything but a regular file.
    fn fd_size(&self, fd: i32) -> i64 {
        self.file_stat(&format!("/proc/self/fd/{fd}"), true)
            .ok()
            .filter(crate::FileStat::is_file)
            .map_or(-1, |s| s.size as i64)
    }

    /// Calls member `name` of the `ParcelFileDescriptor` behind an `AssetFileDescriptor`.
    fn via_parcel(&mut self, h: &NativeHandle, name: &str, desc: &str) -> Handled {
        let pfd = with::<AssetFd, _>(h, |a| a.pfd.clone())?;
        self.java_call(&pfd, name, desc, &[])
    }
}

/// The asset's name: `openNonAsset*` takes a path from the root of the archive.
fn asset_name(ev: &mut Evaluator<'_, '_>, member: &str, name: &EvalValue) -> EvalResult<String> {
    if name.is_null() {
        return ev.throw_java(NPE, Some("fileName"));
    }
    let name = ev.read_str_req(name, "asset name")?;
    Ok(if member.starts_with("openNonAsset") {
        name
    } else {
        format!("assets/{name}")
    })
}

/// `open(name)` and `open(name, accessMode)`.
fn open(
    ev: &mut Evaluator<'_, '_>,
    _: crate::value::ObjId,
    h: &NativeHandle,
    member: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let full = asset_name(ev, member, &arg(args, 1))?;
    let name = full.strip_prefix("assets/").unwrap_or(&full).to_owned();
    for path in ev.search_order(h)? {
        if ev.is_virtual_apk_path(&path) {
            if let Some(bytes) = ev.read_apk_asset(&name)? {
                return ev.new_byte_stream(&bytes).map(Some);
            }
            continue;
        }
        let Some(found) = ev.archive_entry(&path, &full)? else {
            continue;
        };
        let left = usize::try_from(ev.fuel.remaining()).unwrap_or(usize::MAX);
        match vfs::read_zip_entry_info(&found.bytes, &found.entry, left) {
            Ok(bytes) => {
                ev.charge(bytes.len() as u64)?;
                return ev.new_byte_stream(&bytes).map(Some);
            }
            Err(ZipReadError::Budget(work)) => {
                ev.charge(work as u64)?;
                return Err(Refusal::new(Reason::Budget, "asset exceeds budget"));
            }
            Err(ZipReadError::Malformed { work, .. }) => ev.charge(work as u64)?,
        }
    }
    ev.throw_java(FNFE, Some(&name))
}

/// `openFd(name)`, `openNonAssetFd(name)` and `openNonAssetFd(cookie, name)`: the archive's
/// descriptor with the place of the stored entry in it. Android refuses a compressed one.
fn open_fd(
    ev: &mut Evaluator<'_, '_>,
    _: crate::value::ObjId,
    h: &NativeHandle,
    member: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let by_cookie = desc.starts_with("(I");
    let name = asset_name(ev, member, &arg(args, if by_cookie { 2 } else { 1 }))?;
    let mut paths = ev.search_order(h)?;
    if by_cookie {
        let cookie = int(args, 1)?;
        if cookie != 0 {
            paths.reverse();
            let at = usize::try_from(cookie)
                .ok()
                .and_then(|c| c.checked_sub(FRAMEWORK_COOKIES + 1));
            paths = at.and_then(|i| paths.get(i).cloned()).into_iter().collect();
        }
    }
    for path in paths {
        let Some(found) = ev.archive_entry(&path, &name)? else {
            continue;
        };
        if found.entry.method != 0 {
            return ev.throw_java(FNFE, Some(COMPRESSED));
        }
        let Some(Range { start, end }) = vfs::zip_entry_data(&found.bytes, &found.entry) else {
            continue;
        };
        let Ok(pfd) = ev.open_parcel(&found.archive, 0)? else {
            continue;
        };
        return ev
            .alloc_native(make_native(AssetFd {
                pfd,
                start: start as i64,
                len: (end - start) as i64,
            }))
            .map(Some);
    }
    let shown = name.strip_prefix("assets/").unwrap_or(&name);
    ev.throw_java(FNFE, Some(shown))
}

/// `addAssetPath(path)`: the cookie of the archive, 0 when it cannot be opened as one.
fn add_path(
    ev: &mut Evaluator<'_, '_>,
    _: crate::value::ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if arg(args, 1).is_null() {
        return ev.throw_java(NPE, Some("path"));
    }
    let path = ev.read_str_req(&arg(args, 1), "addAssetPath")?;
    let known = with::<AssetManager, _>(h, |a| a.paths.iter().position(|p| *p == path))?;
    if let Some(i) = known {
        return ret_int((i + FRAMEWORK_COOKIES + 1) as i32);
    }
    let is_archive = ev.is_virtual_apk_path(&path)
        || match ev.file_bytes(&path)? {
            Ok(bytes) => vfs::read_zip_entries(&bytes).is_ok(),
            Err(_) => false,
        };
    if !is_archive {
        return ret_int(0);
    }
    let count = with::<AssetManager, _>(h, |a| {
        a.paths.push(path);
        a.paths.len()
    })?;
    ret_int((count + FRAMEWORK_COOKIES) as i32)
}

class! {
    /// `android.content.res.AssetManager`; `list` is in `android_packer_sdk`.
    ASSET_MANAGER = "Landroid/content/res/AssetManager;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/AutoCloseable;"];
    new "()V" => |ev, recv, _, _| {
        ev.init_native_obj(recv, make_native(AssetManager { paths: Vec::new() }))
    };
    sget "sSystem" "Landroid/content/res/AssetManager;"
        => |ev, _, _, _| ev.asset_singleton("AssetManager.system", false);
    static "getSystem" "()Landroid/content/res/AssetManager;"
        => |ev, _, _, _, _| ev.asset_singleton("AssetManager.system", false).map(Some);
    fn "open" "(Ljava/lang/String;)Ljava/io/InputStream;" => open;
    fn "open" "(Ljava/lang/String;I)Ljava/io/InputStream;" => open;
    fn "openFd" | "openNonAssetFd"
        "(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;" => open_fd;
    fn "openNonAssetFd"
        "(ILjava/lang/String;)Landroid/content/res/AssetFileDescriptor;" => open_fd;
    fn "addAssetPath" | "addAssetPathAsSharedLibrary" "(Ljava/lang/String;)I" => add_path;
    fn "close" "()V" => |_, _, _, _, _, _| void();
}

/// `ParcelFileDescriptor.open(file, mode)`.
fn parcel_open(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    ev.object_id(&arg(args, 0))?;
    let Some(AndroidObj::File(path)) = ev.android_obj(&arg(args, 0)).cloned() else {
        return refuse(Reason::Unmodelled, "ParcelFileDescriptor.open file");
    };
    let mode = int(args, 1)?;
    let mut flags = match mode & 0x3000_0000 {
        0x3000_0000 => 0o2,
        0x2000_0000 => 0o1,
        _ => 0,
    };
    for (bit, flag) in [
        (0x0800_0000, 0o100),
        (0x0400_0000, 0o1000),
        (0x0200_0000, 0o2000),
    ] {
        if mode & bit != 0 {
            flags |= flag;
        }
    }
    match ev.open_parcel(&path, flags)? {
        Ok(pfd) => Ok(Some(pfd)),
        Err(e) => ev.throw_java(FNFE, Some(&e.message("open"))),
    }
}

/// The members that read or give up the descriptor.
fn parcel_member(
    ev: &mut Evaluator<'_, '_>,
    _: crate::value::ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if name == "close" {
        if let Some(fd) = with::<ParcelFd, _>(h, |p| p.fd.take())? {
            ev.close_fd(fd);
        }
        return void();
    }
    let fd = ev.parcel_fd(h)?;
    match name {
        "getFileDescriptor" => ev.fd_object(fd).map(Some),
        "getStatSize" => Ok(Some(EvalValue::I64(ev.fd_size(fd)))),
        // The caller owns the descriptor from now on.
        "detachFd" => {
            with::<ParcelFd, _>(h, |p| p.fd = None)?;
            ret_int(fd)
        }
        _ => ret_int(fd),
    }
}

class! {
    PARCEL_FILE_DESCRIPTOR = "Landroid/os/ParcelFileDescriptor;" extends "Ljava/lang/Object;"
        implements ["Landroid/os/Parcelable;", "Ljava/io/Closeable;"];
    static "open" "(Ljava/io/File;I)Landroid/os/ParcelFileDescriptor;" => parcel_open;
    static "adoptFd" "(I)Landroid/os/ParcelFileDescriptor;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let fd = Some(int(args, 0)?);
        ev.alloc_native(make_native(ParcelFd { fd })).map(Some)
    };
    fn "getFd" | "detachFd" "()I" => parcel_member;
    fn "getFileDescriptor" "()Ljava/io/FileDescriptor;" => parcel_member;
    fn "getStatSize" "()J" => parcel_member;
    fn "close" "()V" => parcel_member;
}

/// `new AssetFileDescriptor(fd, startOffset, length)`, with or without extras.
fn asset_fd_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let (pfd, start, len) = (arg(args, 1), long(args, 2)?, long(args, 3)?);
    if pfd.is_null() {
        return ev.throw_java(super::support::IAE, Some("fd must not be null"));
    }
    if len < 0 && start != 0 {
        return ev.throw_java(
            super::support::IAE,
            Some("startOffset must be 0 when using UNKNOWN_LENGTH"),
        );
    }
    ev.init_native_obj(recv, make_native(AssetFd { pfd, start, len }))
}

/// `createInputStream()`: a stream over the asset's part of the file.
fn asset_stream(
    ev: &mut Evaluator<'_, '_>,
    _: crate::value::ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (start, len) = with::<AssetFd, _>(h, |a| (a.start, a.len))?;
    let Some(EvalValue::I32(fd)) = ev.via_parcel(h, "getFd", "()I")? else {
        return refuse(Reason::Unmodelled, "AssetFileDescriptor descriptor");
    };
    let path = format!("/proc/self/fd/{fd}");
    let bytes = match ev.file_bytes(&path)? {
        Ok(bytes) => bytes,
        Err(e) => return ev.throw_java(IO_EXCEPTION, Some(&e.message("read"))),
    };
    let from = usize::try_from(start).unwrap_or(0).min(bytes.len());
    let to = usize::try_from(len).map_or(bytes.len(), |n| from.saturating_add(n).min(bytes.len()));
    let part = bytes.get(from..to).unwrap_or_default();
    ev.charge(part.len() as u64)?;
    ev.alloc_android_obj(
        "Ljava/io/FileInputStream;",
        AndroidObj::FileInputStream {
            path,
            data: Rc::from(part),
            pos: 0,
            closed: false,
        },
    )
    .map(Some)
}

class! {
    ASSET_FILE_DESCRIPTOR = "Landroid/content/res/AssetFileDescriptor;" extends "Ljava/lang/Object;"
        implements ["Landroid/os/Parcelable;", "Ljava/io/Closeable;"];
    new "(Landroid/os/ParcelFileDescriptor;JJ)V" => asset_fd_init;
    new "(Landroid/os/ParcelFileDescriptor;JJLandroid/os/Bundle;)V" => asset_fd_init;
    fn "getParcelFileDescriptor" "()Landroid/os/ParcelFileDescriptor;"
        => |ev, _, h, _, _, _| {
            ev.charge(1)?;
            with::<AssetFd, _>(h, |a| a.pfd.clone()).map(Some)
        };
    fn "getStartOffset" | "getDeclaredLength" "()J" => |ev, _, h, name, _, _| {
        ev.charge(1)?;
        let v = with::<AssetFd, _>(h, |a| if name == "getStartOffset" { a.start } else { a.len })?;
        Ok(Some(EvalValue::I64(v)))
    };
    fn "getLength" "()J" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        match with::<AssetFd, _>(h, |a| a.len)? {
            len if len >= 0 => Ok(Some(EvalValue::I64(len))),
            _ => ev.via_parcel(h, "getStatSize", "()J"),
        }
    };
    fn "getFileDescriptor" "()Ljava/io/FileDescriptor;"
        => |ev, _, h, name, desc, _| ev.via_parcel(h, name, desc);
    fn "createInputStream" "()Ljava/io/FileInputStream;" => asset_stream;
    fn "close" "()V" => |ev, _, h, name, desc, _| ev.via_parcel(h, name, desc);
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &ASSET_MANAGER,
    &PARCEL_FILE_DESCRIPTOR,
    &ASSET_FILE_DESCRIPTOR,
];
