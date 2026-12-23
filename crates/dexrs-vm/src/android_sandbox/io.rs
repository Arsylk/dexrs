//! Sandbox VFS `File`, `Path`/`Files`, the file streams at the bottom of the
//! [`crate::registry`] stream classes, `ZipFile` and `ByteBuffer`.

use super::{
    AndroidObj, ArrData, EvalResult, EvalValue, Evaluator, MemberRef, Obj, ObjId, Rc, Reason,
    Refusal, SessionCall, SessionReply, SessionValue, ZipSource, file_name, file_parent,
    join_file_path, normalize_file_path, refuse, vfs,
};
use crate::registry::builtins::make_native;
use crate::registry::support::{self, IAE, arg, int, long};
use crate::registry::zip::ZipEntry;

impl Evaluator<'_, '_> {
    // =========================================================================
    // java.io.File
    // =========================================================================

    pub(crate) fn handle_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> receiver"))?;
        let path = match desc {
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> arg"))?;
                normalize_file_path(&self.read_str_req(&arg, "File(null)")?)
            }
            "(Ljava/io/File;Ljava/lang/String;)V" => {
                let parent_arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> parent"))?;
                let child_arg = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> child"))?;
                let child = self.read_str_req(&child_arg, "File(parent, null)")?;
                if parent_arg.is_null() {
                    normalize_file_path(&child)
                } else {
                    let parent = match self.android_obj(&parent_arg) {
                        Some(AndroidObj::File(p)) => p.clone(),
                        _ => return refuse(Reason::Unmodelled, "File parent not a File"),
                    };
                    join_file_path(&parent, &child)
                }
            }
            "(Ljava/lang/String;Ljava/lang/String;)V" => {
                let parent_arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> parent"))?;
                let child_arg = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "File.<init> child"))?;
                let child = self.read_str_req(&child_arg, "File(parent, null)")?;
                match self.read_str_opt(&parent_arg)? {
                    Some(parent) => join_file_path(&parent, &child),
                    None => normalize_file_path(&child),
                }
            }
            _ => return refuse(Reason::Unmodelled, "File constructor"),
        };
        self.init_android_obj(&recv, "Ljava/io/File;", AndroidObj::File(path))?;
        Ok(None)
    }

    pub(crate) fn resolve_vfs_path(&self, raw: &str) -> String {
        self.sandbox.as_ref().map_or_else(
            || vfs::SandboxVfs::normalize_path(raw),
            |sb| sb.vfs.resolve_path(raw),
        )
    }

    pub(super) fn virtual_apk_path(&self) -> String {
        self.app_install().base_apk()
    }

    pub(crate) fn is_virtual_apk_path(&self, raw_path: &str) -> bool {
        let has_apk = self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some());
        if !has_apk {
            return false;
        }
        let norm = self.resolve_vfs_path(raw_path);
        norm == self.virtual_apk_path()
    }

    /// The `lib<name>.so` file name when `raw_path` is the app's extracted native library
    /// `<nativeLibraryDir>/<file>` of an `.so` the APK ships under `lib/arm64-v8a/`.
    pub(super) fn virtual_native_lib_file(&self, raw_path: &str) -> Option<String> {
        let ctx = self.sandbox.as_ref()?.apk_ctx?;
        let norm = self.resolve_vfs_path(raw_path);
        let dir = format!("{}/", self.app_install().native_lib_dir());
        let file = norm.strip_prefix(&dir)?;
        if file.contains('/')
            || !std::path::Path::new(file)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("so"))
        {
            return None;
        }
        ctx.list_native_libs()
            .iter()
            .any(|n| n == file)
            .then(|| file.to_owned())
    }

    /// Bytes of the app's extracted native library at `raw_path` (see
    /// [`virtual_native_lib_file`](Self::virtual_native_lib_file)), charged per byte and bounded
    /// by [`vfs::MAX_ZIP_ENTRY_BYTES`].
    pub(super) fn read_virtual_native_lib(
        &mut self,
        raw_path: &str,
    ) -> EvalResult<Option<Vec<u8>>> {
        let Some(file) = self.virtual_native_lib_file(raw_path) else {
            return Ok(None);
        };
        let bytes = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.native_lib(&file));
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        if bytes.len() > vfs::MAX_ZIP_ENTRY_BYTES {
            return refuse(Reason::Size, "native library exceeds budget");
        }
        self.charge(bytes.len() as u64)?;
        Ok(Some(bytes))
    }

    pub(super) fn is_apk_zip_path(&self, raw_path: &str) -> bool {
        self.is_virtual_apk_path(raw_path)
    }

    pub(super) fn read_path_arg(
        &mut self,
        arg: &EvalValue,
        detail: &'static str,
    ) -> EvalResult<String> {
        if arg.is_null() {
            return self.throw_runtime("Ljava/lang/NullPointerException;", None, detail);
        }
        if let Some(AndroidObj::File(p)) = self.android_obj(arg).cloned() {
            return Ok(p);
        }
        self.read_str_req(arg, detail)
    }

    pub(super) fn try_file_call(
        &mut self,
        path: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("renameTo", "(Ljava/io/File;)Z") => {
                let src_path = path.to_owned();
                let dst_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if dst_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "File.renameTo(null)",
                        );
                    }
                    let dst_path = match self.android_obj(&dst_arg) {
                        Some(AndroidObj::File(p)) => p.clone(),
                        _ => return Ok(Some(EvalValue::boolean(false))),
                    };
                    let renamed = self
                        .sandbox
                        .as_mut()
                        .is_some_and(|sb| sb.vfs.rename(&src_path, &dst_path));
                    Ok(Some(EvalValue::boolean(renamed)))
                })())
            }
            ("getPath", "()Ljava/lang/String;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&p).map(Some)))
            }
            ("getAbsolutePath", "()Ljava/lang/String;") => {
                let abs = self.resolve_vfs_path(path);
                Some(self.charge(1).and_then(|()| self.alloc_str(&abs).map(Some)))
            }
            ("isAbsolute", "()Z") => {
                let abs = path.starts_with('/');
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(abs))))
            }
            ("getAbsoluteFile" | "getCanonicalFile", "()Ljava/io/File;") => {
                let abs = self.resolve_vfs_path(path);
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(abs))
                        .map(Some)
                }))
            }
            ("getCanonicalPath", "()Ljava/lang/String;") => {
                let canon = self.resolve_vfs_path(path);
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&canon).map(Some)),
                )
            }
            ("toPath", "()Ljava/nio/file/Path;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(p))
                        .map(Some)
                }))
            }
            ("getName", "()Ljava/lang/String;") => {
                let fname = file_name(path).to_owned();
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&fname).map(Some)),
                )
            }
            ("getParent", "()Ljava/lang/String;") => {
                let parent = file_parent(path).map(str::to_owned);
                Some(self.opt_str_result(parent.as_deref()))
            }
            ("getParentFile", "()Ljava/io/File;") => {
                let parent = file_parent(path).map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    match parent {
                        Some(p) => self
                            .alloc_android_obj("Ljava/io/File;", AndroidObj::File(p))
                            .map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("exists", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self.virtual_native_lib_file(&path).is_some()
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("isFile", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self.virtual_native_lib_file(&path).is_some()
                        || self
                            .sandbox
                            .as_ref()
                            .is_some_and(|sb| sb.vfs.is_file(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("isDirectory", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self
                        .sandbox
                        .as_ref()
                        .is_some_and(|sb| sb.vfs.is_directory(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("length", "()J") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let len = if let Some(n) = self
                        .sandbox
                        .as_ref()
                        .filter(|sb| sb.vfs.is_file(&path))
                        .map(|sb| sb.vfs.length(&path) as i64)
                    {
                        n
                    } else if let Some(bytes) = self.read_virtual_native_lib(&path)? {
                        bytes.len() as i64
                    } else if self.is_virtual_apk_path(&path) {
                        let entries = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| sb.apk_ctx)
                            .map_or(0, |ctx| ctx.list_apk_entries().len());
                        self.charge(entries as u64)?;
                        (entries.max(1) as i64).saturating_mul(1024)
                    } else {
                        0
                    };
                    Ok(Some(EvalValue::I64(len)))
                })())
            }
            ("mkdir", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.mkdir(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("mkdirs", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.mkdirs(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("delete", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    if self.is_virtual_apk_path(&path) {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    let ok = self.sandbox.as_mut().is_some_and(|sb| sb.vfs.delete(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("createNewFile", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    if self.is_virtual_apk_path(&path)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path))
                    {
                        return Ok(Some(EvalValue::boolean(false)));
                    }
                    if let Some(sb) = &mut self.sandbox {
                        if let Err(r) = sb.vfs.write_bytes(&path, &[], false) {
                            if r.reason == Reason::Throws {
                                return self.throw_runtime(
                                    "Ljava/io/IOException;",
                                    Some(r.detail),
                                    "File.createNewFile failed",
                                );
                            }
                            return Err(r);
                        }
                    }
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("list", "()[Ljava/lang/String;" | "(Ljava/io/FilenameFilter;)[Ljava/lang/String;")
            | (
                "listFiles",
                "()[Ljava/io/File;"
                | "(Ljava/io/FilenameFilter;)[Ljava/io/File;"
                | "(Ljava/io/FileFilter;)[Ljava/io/File;",
            ) => Some(self.list_files(path, name, desc, args)),
            ("canRead" | "canWrite" | "canExecute", "()Z") => Some(self.charge(1).map(|()| {
                let bit = match name {
                    "canRead" => vfs::MODE_READ,
                    "canWrite" => vfs::MODE_WRITE,
                    _ => vfs::MODE_EXEC,
                };
                Some(EvalValue::boolean(
                    self.file_mode(path).is_some_and(|mode| mode & bit != 0),
                ))
            })),
            ("setReadOnly", "()Z")
            | ("setReadable" | "setWritable" | "setExecutable", "(Z)Z" | "(ZZ)Z") => Some((|| {
                self.charge(1)?;
                let (bit, on) = match name {
                    "setReadOnly" => (vfs::MODE_WRITE, false),
                    "setReadable" => (vfs::MODE_READ, int(args, 1)? != 0),
                    "setWritable" => (vfs::MODE_WRITE, int(args, 1)? != 0),
                    _ => (vfs::MODE_EXEC, int(args, 1)? != 0),
                };
                Ok(Some(EvalValue::boolean(
                    self.sandbox
                        .as_mut()
                        .is_some_and(|sb| sb.vfs.set_mode(path, bit, on)),
                )))
            })(
            )),
            ("lastModified", "()J") => Some(self.charge(1).map(|()| {
                let set = self.sandbox.as_ref().and_then(|sb| sb.vfs.modified(path));
                let ms = match (set, self.file_mode(path)) {
                    (_, None) => 0,
                    (Some(ms), _) => ms,
                    // File systems the app writes to keep whole seconds.
                    _ => crate::sandbox::INITIAL_VIRTUAL_CLOCK_MS / 1000 * 1000,
                };
                Some(EvalValue::I64(ms))
            })),
            ("setLastModified", "(J)Z") => Some((|| {
                self.charge(1)?;
                let ms = long(args, 1)?;
                if ms < 0 {
                    return self.throw_java(IAE, Some("Negative time"));
                }
                Ok(Some(EvalValue::boolean(
                    self.sandbox
                        .as_mut()
                        .is_some_and(|sb| sb.vfs.set_modified(path, ms)),
                )))
            })()),
            ("isHidden", "()Z") => Some(self.charge(1).map(|()| {
                let last = path.rsplit('/').next().unwrap_or(path);
                Some(EvalValue::boolean(last.starts_with('.')))
            })),
            // The sandbox ends without an orderly JVM exit, as an Android process does.
            ("deleteOnExit", "()V") => Some(self.charge(1).map(|()| None)),
            ("compareTo", "(Ljava/io/File;)I" | "(Ljava/lang/Object;)I") => Some((|| {
                self.charge(1)?;
                let other = self.read_path_arg(&arg(args, 1), "File.compareTo(null)")?;
                let order = crate::jdk::strings::compare(
                    &path.encode_utf16().collect::<Vec<_>>(),
                    &other.encode_utf16().collect::<Vec<_>>(),
                );
                Ok(Some(EvalValue::I32(order)))
            })()),
            _ => None,
        }
    }

    /// The permission bits of a file the sandbox shows the app, `None` when there is none.
    fn file_mode(&self, path: &str) -> Option<u8> {
        if self.is_virtual_apk_path(path) || self.virtual_native_lib_file(path).is_some() {
            return Some(vfs::MODE_READ);
        }
        self.sandbox.as_ref()?.vfs.mode(path)
    }

    /// `File.list` and `File.listFiles`, with or without a filter.
    fn list_files(
        &mut self,
        path: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(names) = self.vfs_list_dir_with_apk(path) else {
            return Ok(Some(EvalValue::Null));
        };
        self.charge(names.len() as u64)?;
        let filter = arg(args, 1);
        let dir = args.first().cloned().unwrap_or(EvalValue::Null);
        let mut out = Vec::with_capacity(names.len());
        for entry in names {
            let entry_name = self.alloc_str(&entry)?;
            let file = if name == "listFiles" {
                let child = join_file_path(path, &entry);
                self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(child))?
            } else {
                entry_name.clone()
            };
            let accepted = if filter.is_null() {
                true
            } else if desc.starts_with("(Ljava/io/FileFilter;)") {
                self.java_call_int(
                    &filter,
                    "accept",
                    "(Ljava/io/File;)Z",
                    std::slice::from_ref(&file),
                )? != 0
            } else {
                let call = [dir.clone(), entry_name];
                self.java_call_int(
                    &filter,
                    "accept",
                    "(Ljava/io/File;Ljava/lang/String;)Z",
                    &call,
                )? != 0
            };
            if accepted {
                out.push(file);
            }
        }
        let ty = if name == "list" {
            "[Ljava/lang/String;"
        } else {
            "[Ljava/io/File;"
        };
        self.heap.array(ty, ArrData::L(out)).map(Some)
    }

    pub(super) fn vfs_list_dir_with_apk(&self, path: &str) -> Option<Vec<String>> {
        let mut entries = self.sandbox.as_ref()?.vfs.list_dir(path)?;
        let apk_dir = self.app_install().code_dir().to_owned();
        if self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some())
            && self.resolve_vfs_path(path) == apk_dir
            && !entries.iter().any(|e| e == "base.apk")
        {
            entries.push("base.apk".to_owned());
            entries.sort();
        }
        Some(entries)
    }

    // =========================================================================
    // java.io.FileOutputStream
    // =========================================================================

    pub(super) fn handle_file_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileOutputStream.<init> receiver",
        ))?;
        let (path_arg, append) = match desc {
            "(Ljava/lang/String;)V" | "(Ljava/io/File;)V" => (
                args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "FileOutputStream.<init> path",
                ))?,
                false,
            ),
            "(Ljava/lang/String;Z)V" | "(Ljava/io/File;Z)V" => (
                args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "FileOutputStream.<init> path",
                ))?,
                args.get(2)
                    .and_then(EvalValue::as_i32)
                    .is_some_and(|b| b != 0),
            ),
            _ => return refuse(Reason::Unmodelled, "FileOutputStream constructor"),
        };
        let raw_path = self.read_path_arg(&path_arg, "FileOutputStream(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);
        if norm == "/"
            || self.is_virtual_apk_path(&norm)
            || self
                .sandbox
                .as_ref()
                .is_some_and(|sb| sb.vfs.is_directory(&norm))
        {
            return self.throw_runtime(
                "Ljava/io/FileNotFoundException;",
                Some(&norm),
                "FileOutputStream cannot open path",
            );
        }
        if let Some(sb) = &mut self.sandbox {
            if !append || !sb.vfs.is_file(&norm) {
                if let Err(r) = sb.vfs.write_bytes(&norm, &[], false) {
                    if r.reason == Reason::Throws {
                        return self.throw_runtime(
                            "Ljava/io/FileNotFoundException;",
                            Some(&norm),
                            "FileOutputStream cannot open path",
                        );
                    }
                    return Err(r);
                }
            }
        }
        self.init_android_obj(
            &recv,
            "Ljava/io/FileOutputStream;",
            AndroidObj::FileOutputStream {
                path: norm,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_file_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let byte_val = args.get(1)?.as_i32()?;
                Some(self.fos_write_slice(recv_id, &[byte_val as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.fos_write_slice(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.fos_write_slice(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("getChannel", "()Ljava/nio/channels/FileChannel;") => {
                Some(self.alloc_file_channel(recv_id))
            }
            ("getFD", "()Ljava/io/FileDescriptor;") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::FileOutputStream { path, .. }) =
                    self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a FileOutputStream");
                };
                let path = path.clone();
                self.open_file_descriptor(recv_id, path)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileOutputStream { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    pub(crate) fn fos_write_slice(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (path, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::FileOutputStream { path, closed }) => (path.clone(), *closed),
            _ => return refuse(Reason::Unmodelled, "not a FileOutputStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream Closed"),
                "FileOutputStream closed",
            );
        }
        if let Some(sb) = &mut self.sandbox {
            if let Err(r) = sb.vfs.write_bytes(&path, data, true) {
                if r.reason == Reason::Throws {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(r.detail),
                        "FileOutputStream write failed",
                    );
                }
                return Err(r);
            }
        }
        Ok(None)
    }

    pub(super) fn read_byte_array_slice(
        &mut self,
        arr_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Vec<u8>> {
        let Some(arr) = self.heap.array_of(arr_arg)? else {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                None,
                "null byte[] argument",
            );
        };
        let ArrData::B(bytes) = &arr.data else {
            return refuse(Reason::Unmodelled, "expected byte[]");
        };
        let total = bytes.len();
        let (start, end) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0 || len < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "negative offset or length",
                    );
                }
                let s = off as usize;
                let l = len as usize;
                let Some(e) = s.checked_add(l) else {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "offset + length overflow",
                    );
                };
                if e > total {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "range out of bounds",
                    );
                }
                (s, e)
            }
            _ => return refuse(Reason::Unmodelled, "invalid byte[] range"),
        };
        let slice = bytes
            .get(start..end)
            .ok_or(Refusal::new(Reason::Unmodelled, "byte[] slice"))?;
        let out: Vec<u8> = slice.iter().map(|&b| b as u8).collect();
        self.charge(out.len() as u64)?;
        Ok(out)
    }

    // =========================================================================
    // java.io.FileInputStream
    // =========================================================================

    pub(super) fn handle_file_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileInputStream.<init> receiver",
        ))?;
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileInputStream.<init> path",
        ))?;
        let raw_path = match desc {
            "(Ljava/lang/String;)V" | "(Ljava/io/File;)V" => {
                self.read_path_arg(&path_arg, "FileInputStream(null)")?
            }
            "(Ljava/io/FileDescriptor;)V" => match self.android_obj(&path_arg) {
                Some(AndroidObj::FileDescriptor { fd }) => format!("/proc/self/fd/{fd}"),
                _ if path_arg.is_null() => return self.throw_java(support::NPE, None),
                _ => return refuse(Reason::Unmodelled, "FileInputStream descriptor"),
            },
            _ => return refuse(Reason::Unmodelled, "FileInputStream constructor"),
        };
        let norm = self.resolve_vfs_path(&raw_path);
        let data = match self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm)) {
            Some(d) => d,
            None => match self.read_virtual_native_lib(&norm)? {
                Some(bytes) => Rc::from(bytes),
                None => {
                    return self.throw_runtime(
                        "Ljava/io/FileNotFoundException;",
                        Some(&norm),
                        "FileInputStream not found",
                    );
                }
            },
        };
        self.init_android_obj(
            &recv,
            "Ljava/io/FileInputStream;",
            AndroidObj::FileInputStream {
                path: norm,
                data,
                pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    // -----------------------------------------------------------------------
    // java.nio.file.Path / Files & java.util.ArrayList & Arrays.sort(Object[])
    // -----------------------------------------------------------------------

    pub(super) fn read_nio_path_arg(&self, val: &EvalValue) -> EvalResult<Option<String>> {
        if val.is_null() {
            return Ok(None);
        }
        if let EvalValue::Ref(id) = val {
            if let Some(AndroidObj::Path(p)) = self.android_obj_by_id(*id) {
                return Ok(Some(p.clone()));
            }
        }
        refuse(Reason::Unmodelled, "expected java.nio.file.Path")
    }

    pub(super) fn try_file_input_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let this = EvalValue::Ref(recv_id);
        Some((|| {
            self.charge(1)?;
            let Some(AndroidObj::FileInputStream {
                path,
                data,
                pos,
                closed,
            }) = self.android_obj_by_id_mut(recv_id)
            else {
                return refuse(Reason::Unmodelled, "not a FileInputStream");
            };
            let left = data.len().saturating_sub(*pos);
            let open_only = matches!(
                name,
                "read" | "available" | "skip" | "readAllBytes" | "readNBytes"
            );
            if *closed && open_only {
                return self.throw_java("Ljava/io/IOException;", Some("Stream Closed"));
            }
            match (name, desc) {
                ("read", "()I") => {
                    let b = self.in_read(&this, 1)?;
                    let b = b.and_then(|b| b.first().copied());
                    Ok(Some(EvalValue::I32(b.map_or(-1, i32::from))))
                }
                ("read", "([B)I") => {
                    let buf = args.get(1).cloned().unwrap_or(EvalValue::Null);
                    let len = self.array_len(&buf)? as i32;
                    let n = self.in_read_into(&this, &buf, 0, len)?;
                    Ok(Some(EvalValue::I32(n)))
                }
                ("read", "([BII)I") => {
                    let buf = args.get(1).cloned().unwrap_or(EvalValue::Null);
                    let (off, len) = (support::int(args, 2)?, support::int(args, 3)?);
                    let n = self.in_read_into(&this, &buf, off, len)?;
                    Ok(Some(EvalValue::I32(n)))
                }
                ("readAllBytes", "()[B") => {
                    let all = self.in_drain(&this)?;
                    self.new_bytes(&all).map(Some)
                }
                ("readNBytes", "(I)[B") => {
                    let Ok(n) = usize::try_from(support::int(args, 1)?) else {
                        return self.throw_java(support::IAE, Some("len < 0"));
                    };
                    let some = self.in_read_n(&this, n)?;
                    self.new_bytes(&some).map(Some)
                }
                ("available", "()I") => Ok(Some(EvalValue::I32(left as i32))),
                // `lseek`: past the end is allowed, before the start is not.
                ("skip", "(J)J") => {
                    let n = support::long(args, 1)?;
                    let to = (*pos as i64).saturating_add(n);
                    if to < 0 {
                        return self.throw_java("Ljava/io/IOException;", Some("Invalid argument"));
                    }
                    *pos = to as usize;
                    Ok(Some(EvalValue::I64(n)))
                }
                ("close", "()V") => {
                    *closed = true;
                    Ok(None)
                }
                ("mark", "(I)V") => Ok(None),
                ("markSupported", "()Z") => Ok(Some(EvalValue::boolean(false))),
                ("reset", "()V") => {
                    self.throw_java("Ljava/io/IOException;", Some("mark/reset not supported"))
                }
                ("getChannel", "()Ljava/nio/channels/FileChannel;") => {
                    self.alloc_file_channel(recv_id)
                }
                ("getFD", "()Ljava/io/FileDescriptor;") => {
                    let path = path.clone();
                    self.open_file_descriptor(recv_id, path)
                }
                _ => refuse(Reason::Unmodelled, FIS_MEMBER),
            }
        })())
        .filter(|r| !matches!(r, Err(e) if e.detail == FIS_MEMBER))
    }

    /// The `FileDescriptor` of the open file stream `owner`, visible under `/proc/self/fd`.
    fn open_file_descriptor(
        &mut self,
        owner: ObjId,
        path: String,
    ) -> EvalResult<Option<EvalValue>> {
        let fd = 100i32.saturating_add((owner.0 % 10_000) as i32);
        if let Some(sb) = self.sandbox.as_mut() {
            sb.android.open_fds.insert(fd, (path, None));
        }
        self.alloc_android_obj(
            "Ljava/io/FileDescriptor;",
            AndroidObj::FileDescriptor { fd },
        )
        .map(Some)
    }

    pub(super) fn try_nio_path_call(
        &mut self,
        path: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("toString", "()Ljava/lang/String;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&p).map(Some)))
            }
            ("toFile", "()Ljava/io/File;") => {
                let p = path.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(p))
                        .map(Some)
                }))
            }
            ("toAbsolutePath" | "normalize", "()Ljava/nio/file/Path;") => {
                let abs = self.resolve_vfs_path(path);
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(abs))
                        .map(Some)
                }))
            }
            _ => None,
        }
    }

    pub(super) fn handle_files_read_all_bytes(
        &mut self,
        path_arg: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(p) = self.read_nio_path_arg(path_arg)? else {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("Files.readAllBytes(null)"),
                "Files.readAllBytes(null)",
            );
        };
        let Some(data) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&p)) else {
            return self.throw_runtime(
                "Ljava/nio/file/NoSuchFileException;",
                Some(&p),
                "Files.readAllBytes not found",
            );
        };
        self.charge(data.len() as u64)?;
        let signed: Vec<i8> = data.iter().map(|&b| b as i8).collect();
        self.heap.array("[B", ArrData::B(signed)).map(Some)
    }

    // =========================================================================
    // java.util.zip.ZipFile & java.util.zip.ZipEntry
    // =========================================================================

    pub(super) fn handle_zip_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipFile.<init> receiver"))?;
        if !matches!(
            desc,
            "(Ljava/lang/String;)V" | "(Ljava/io/File;)V" | "(Ljava/io/File;I)V"
        ) {
            return refuse(Reason::Unmodelled, "ZipFile constructor");
        }
        let path_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipFile.<init> path"))?;
        let raw_path = self.read_path_arg(&path_arg, "ZipFile(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);

        let source = if let Some(data) = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm))
        {
            let entries = match vfs::read_zip_entries(&data) {
                Ok(e) => e,
                Err(msg) => {
                    self.charge(1)?;
                    return self.throw_runtime(
                        "Ljava/util/zip/ZipException;",
                        Some(msg),
                        "ZipException",
                    );
                }
            };
            self.charge(1u64.saturating_add(entries.len() as u64))?;
            ZipSource::VfsBytes {
                data,
                entries: Rc::from(entries),
            }
        } else if self.is_apk_zip_path(&norm) {
            ZipSource::Apk
        } else {
            return self.throw_runtime(
                "Ljava/io/FileNotFoundException;",
                Some(&norm),
                "ZipFile not found",
            );
        };

        self.init_android_obj(
            &recv,
            "Ljava/util/zip/ZipFile;",
            AndroidObj::ZipFile {
                name: norm,
                source,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_zip_file_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getEntry", "(Ljava/lang/String;)Ljava/util/zip/ZipEntry;") => {
                let entry_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let entry_name = self.read_str_req(&entry_arg, "ZipFile.getEntry(null)")?;
                    let (source, closed) = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ZipFile { source, closed, .. }) => {
                            (source.clone(), *closed)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                    };
                    if closed {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalStateException;",
                            Some("zip file closed"),
                            "ZipFile closed",
                        );
                    }
                    match source {
                        ZipSource::Apk => {
                            let is_dir = entry_name.ends_with('/');
                            let maybe_size = self
                                .sandbox
                                .as_ref()
                                .and_then(|sb| sb.apk_ctx)
                                .and_then(|ctx| ctx.apk_entry_size(&entry_name));
                            if let Some(sz) = maybe_size {
                                self.charge(1)?;
                                return self
                                    .new_zip_entry(ZipEntry {
                                        size: i64::try_from(sz).unwrap_or(i64::MAX),
                                        ..ZipEntry::named(&entry_name)
                                    })
                                    .map(Some);
                            }
                            let entries = self
                                .sandbox
                                .as_ref()
                                .and_then(|sb| sb.apk_ctx)
                                .map(dexrs_plugin::EvalApkContext::list_apk_entries)
                                .unwrap_or_default();
                            self.charge(entries.len() as u64)?;
                            if entries.iter().any(|e| e == &entry_name) {
                                let size = if is_dir {
                                    0
                                } else {
                                    self.read_apk_entry_bounded(&entry_name)?
                                        .map_or(0, |b| b.len() as i64)
                                };
                                self.new_zip_entry(ZipEntry {
                                    size,
                                    ..ZipEntry::named(&entry_name)
                                })
                                .map(Some)
                            } else {
                                Ok(Some(EvalValue::Null))
                            }
                        }
                        ZipSource::VfsBytes { entries, .. } => {
                            self.charge(entries.len() as u64)?;
                            let Some(info) = entries.iter().find(|e| e.name == entry_name) else {
                                return Ok(Some(EvalValue::Null));
                            };
                            self.new_zip_entry(archive_entry(info)).map(Some)
                        }
                    }
                })())
            }
            ("entries", "()Ljava/util/Enumeration;") => Some((|| {
                self.charge(1)?;
                let (source, closed) = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ZipFile { source, closed, .. }) => (source.clone(), *closed),
                    _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                };
                if closed {
                    return self.throw_java(support::ISE, Some("zip file closed"));
                }
                let found: Vec<ZipEntry> = match source {
                    ZipSource::Apk => {
                        let ctx = self.sandbox.as_ref().and_then(|sb| sb.apk_ctx);
                        ctx.map(dexrs_plugin::EvalApkContext::list_apk_entries)
                            .unwrap_or_default()
                            .iter()
                            .map(|name| ZipEntry {
                                size: ctx
                                    .and_then(|c| c.apk_entry_size(name))
                                    .map_or(-1, |n| n as i64),
                                ..ZipEntry::named(name)
                            })
                            .collect()
                    }
                    ZipSource::VfsBytes { entries, .. } => {
                        entries.iter().map(archive_entry).collect()
                    }
                };
                self.charge(found.len() as u64)?;
                let items = found
                    .into_iter()
                    .map(|e| self.new_zip_entry(e))
                    .collect::<EvalResult<Vec<_>>>()?;
                self.new_enumeration(items).map(Some)
            })()),
            ("getInputStream", "(Ljava/util/zip/ZipEntry;)Ljava/io/InputStream;") => {
                let entry_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if entry_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "ZipFile.getInputStream(null)",
                        );
                    }
                    let entry_name = self.extract_zip_entry_name(&entry_arg)?;
                    let (source, closed) = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ZipFile { source, closed, .. }) => {
                            (source.clone(), *closed)
                        }
                        _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                    };
                    if closed {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalStateException;",
                            Some("zip file closed"),
                            "ZipFile closed",
                        );
                    }
                    let bytes_opt = match source {
                        ZipSource::Apk => self.read_apk_entry_bounded(&entry_name)?,
                        ZipSource::VfsBytes { data, entries } => {
                            self.charge(entries.len() as u64)?;
                            let Some(info) = entries.iter().find(|e| e.name == entry_name) else {
                                return Ok(Some(EvalValue::Null));
                            };
                            let max_bytes = vfs::MAX_ZIP_ENTRY_BYTES
                                .min(self.fuel.remaining().min(usize::MAX as u64) as usize);
                            match vfs::read_zip_entry_info(&data, info, max_bytes) {
                                Ok(bytes) => {
                                    self.charge(bytes.len() as u64)?;
                                    Some(bytes)
                                }
                                Err(vfs::ZipReadError::Budget(work)) => {
                                    let charge_amt =
                                        (work.max(1) as u64).min(self.fuel.remaining());
                                    let _ = self.fuel.consume(charge_amt);
                                    return Err(Refusal::new(
                                        Reason::Budget,
                                        "zip entry exceeds budget",
                                    ));
                                }
                                Err(vfs::ZipReadError::Malformed { message, work }) => {
                                    self.charge(work.max(1) as u64)?;
                                    return self.throw_runtime(
                                        "Ljava/util/zip/ZipException;",
                                        Some(message),
                                        "ZipException",
                                    );
                                }
                            }
                        }
                    };
                    match bytes_opt {
                        Some(bytes) => self.new_byte_stream(&bytes).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let (source, closed) = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ZipFile { source, closed, .. }) => (source.clone(), *closed),
                    _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                };
                if closed {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalStateException;",
                        Some("zip file closed"),
                        "ZipFile closed",
                    );
                }
                let count = match source {
                    ZipSource::Apk => {
                        let entries = self
                            .sandbox
                            .as_ref()
                            .and_then(|sb| sb.apk_ctx)
                            .map(dexrs_plugin::EvalApkContext::list_apk_entries)
                            .unwrap_or_default();
                        self.charge(entries.len() as u64)?;
                        entries.len()
                    }
                    ZipSource::VfsBytes { entries, .. } => entries.len(),
                };
                Ok(Some(EvalValue::I32(count as i32)))
            })()),
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let zname = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ZipFile { name, .. }) => name.clone(),
                    _ => return refuse(Reason::Unmodelled, "not a ZipFile"),
                };
                self.alloc_str(&zname).map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ZipFile { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    fn new_zip_entry(&mut self, entry: ZipEntry) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(entry))
    }

    pub(super) fn extract_zip_entry_name(&mut self, entry_arg: &EvalValue) -> EvalResult<String> {
        if let Some(h) = self.native_of::<ZipEntry>(entry_arg) {
            return support::with::<ZipEntry, _>(&h, |e| e.name.clone());
        }
        if let EvalValue::Ref(id) = entry_arg {
            if let Some(Obj::Remote { handle, class }) = self.heap.get(*id).cloned() {
                if &*class == "Ljava/util/zip/ZipEntry;" || &*class == "Ljava/util/jar/JarEntry;" {
                    if !self.has_sandbox_session() {
                        return refuse(Reason::HelperAbsent, "no JdkSession for remote ZipEntry");
                    }
                    let call = SessionCall {
                        member: MemberRef::new(
                            "Ljava/util/zip/ZipEntry;",
                            "getName",
                            "()Ljava/lang/String;",
                        ),
                        receiver: Some(SessionValue::Handle { id: handle, class }),
                        args: Vec::new(),
                    };
                    self.charge(1)?;
                    return match self.dispatch_session_call(&call)? {
                        SessionReply::Value(SessionValue::Wire(
                            dexrs_plugin::WireValue::String(units),
                        )) => {
                            self.charge(units.len() as u64)?;
                            Ok(String::from_utf16_lossy(&units))
                        }
                        SessionReply::Threw { class, message } => {
                            self.throw_runtime(&class, message.as_deref(), "session threw")
                        }
                        SessionReply::Refused(reason) => {
                            if let Some(sb) = &mut self.sandbox {
                                sb.refusal_detail = Some(reason);
                            }
                            refuse(Reason::HelperRefused, "session refused ZipEntry.getName")
                        }
                        _ => refuse(Reason::Unmodelled, "unexpected ZipEntry.getName reply"),
                    };
                }
            }
        }
        refuse(Reason::Unmodelled, "expected ZipEntry")
    }

    /// `Charset.decode(ByteBuffer)` and `Charset.encode(String | CharBuffer)`.
    pub(super) fn try_charset_buffer_call(
        &mut self,
        cs: crate::value::CharsetKind,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let source = args.get(1)?.clone();
        match desc {
            "(Ljava/nio/ByteBuffer;)Ljava/nio/CharBuffer;" => Some((|| {
                let bytes = self.buffer_drain(&source)?;
                let (units, _) = support::decode_chunk(&bytes, cs, true);
                self.new_char_buffer(units).map(Some)
            })()),
            "(Ljava/lang/String;)Ljava/nio/ByteBuffer;"
            | "(Ljava/nio/CharBuffer;)Ljava/nio/ByteBuffer;" => Some((|| {
                self.charge(1)?;
                self.object_id(&source)?;
                let units = self.display(&source)?;
                let bytes = support::encode_units(&units, cs);
                self.new_byte_buffer(&bytes, false).map(Some)
            })()),
            _ => None,
        }
    }

    // =========================================================================
    // java.nio.charset.CharsetDecoder (newDecoder(): REPORT on malformed input)
    // =========================================================================

    pub(super) fn try_charset_decoder_call(
        &mut self,
        cs: crate::value::CharsetKind,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("decode", "(Ljava/nio/ByteBuffer;)Ljava/nio/CharBuffer;") => {
                let buf = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(bytes) = self.extract_byte_buffer_bytes(&buf)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "CharsetDecoder.decode(null)",
                        );
                    };
                    let signed: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
                    match crate::jdk::charset_decode(&signed, cs) {
                        Ok(units) => {
                            self.buffer_drain(&buf)?;
                            self.new_char_buffer(units).map(Some)
                        }
                        Err(r) if r.reason == Reason::Unmodelled => self.throw_runtime(
                            "Ljava/nio/charset/MalformedInputException;",
                            Some("Input length = 1"),
                            "CharsetDecoder.decode malformed input",
                        ),
                        Err(r) => Err(r),
                    }
                })())
            }
            _ => None,
        }
    }
}

/// The refusal detail that marks a member `FileInputStream` does not have here.
const FIS_MEMBER: &str = "FileInputStream member";

/// The `ZipEntry` of a central directory record.
fn archive_entry(info: &vfs::ZipEntryInfo) -> ZipEntry {
    ZipEntry {
        size: info.uncompressed_size as i64,
        csize: info.compressed_size as i64,
        method: i32::from(info.method),
        ..ZipEntry::named(&info.name)
    }
}
