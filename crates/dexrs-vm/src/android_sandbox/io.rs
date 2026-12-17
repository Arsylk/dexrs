//! Sandbox VFS `File`, `Path`/`Files`, `File`/`Buffered`/`Data`/`ByteArray` streams, and
//! `ZipFile`/`ZipEntry` models.

use super::{
    AndroidObj, ArrData, EvalResult, EvalValue, Evaluator, InvokeKind, MAX_VFS_TOTAL_BYTES,
    MemberRef, Obj, ObjId, Rc, Reason, Refusal, SessionCall, SessionReply, SessionValue, ZipSource,
    decode_bytes_with_charset_name, file_name, file_parent, join_file_path, normalize_file_path,
    refuse, vfs,
};

impl Evaluator<'_, '_> {
    // =========================================================================
    // java.io.File
    // =========================================================================

    pub(super) fn handle_file_init(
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
        format!("/data/app/{}/base.apk", self.effective_package_name())
    }

    pub(super) fn is_virtual_apk_path(&self, raw_path: &str) -> bool {
        let has_apk = self.sandbox.as_ref().is_some_and(|sb| sb.apk_ctx.is_some());
        if !has_apk {
            return false;
        }
        let norm = self.resolve_vfs_path(raw_path);
        norm == self.virtual_apk_path()
    }

    /// The `lib<name>.so` file name when `raw_path` is the app's extracted native library
    /// `/data/app/<pkg>/lib/arm64/<file>` of an `.so` the APK ships under `lib/arm64-v8a/`.
    pub(super) fn virtual_native_lib_file(&self, raw_path: &str) -> Option<String> {
        let ctx = self.sandbox.as_ref()?.apk_ctx?;
        let norm = self.resolve_vfs_path(raw_path);
        let dir = format!("/data/app/{}/lib/arm64/", self.effective_package_name());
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
                    let src_abs = self.resolve_vfs_path(&src_path);
                    let dst_abs = self.resolve_vfs_path(&dst_path);
                    let bytes = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.vfs.read_rc(&src_abs));
                    let Some(bytes) = bytes else {
                        return Ok(Some(EvalValue::boolean(false)));
                    };
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.vfs.write_bytes(&dst_abs, &bytes, false)?;
                        sb.vfs.delete(&src_abs);
                    }
                    Ok(Some(EvalValue::boolean(true)))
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
            ("list", "()[Ljava/lang/String;") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(names) = self.vfs_list_dir_with_apk(&path) else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                    self.alloc_str_array(&refs).map(Some)
                })())
            }
            ("listFiles", "()[Ljava/io/File;") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(names) = self.vfs_list_dir_with_apk(&path) else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let base = self.resolve_vfs_path(&path);
                    self.charge(1u64.saturating_add(names.len() as u64))?;
                    let mut files = Vec::with_capacity(names.len());
                    for entry in names {
                        let child_path = join_file_path(&base, &entry);
                        files.push(
                            self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(child_path))?,
                        );
                    }
                    self.heap
                        .array("[Ljava/io/File;", ArrData::L(files))
                        .map(Some)
                })())
            }
            ("canRead", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = self.is_virtual_apk_path(&path)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            ("canWrite", "()Z") => {
                let path = path.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let ok = !self.is_virtual_apk_path(&path)
                        && self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&path));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
            }
            _ => None,
        }
    }

    pub(super) fn vfs_list_dir_with_apk(&self, path: &str) -> Option<Vec<String>> {
        let mut entries = self.sandbox.as_ref()?.vfs.list_dir(path)?;
        let apk_dir = format!("/data/app/{}", self.effective_package_name());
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
                let fd = 100i32.saturating_add((recv_id.0 % 10_000) as i32);
                let path = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::FileOutputStream { path, .. }) => Some(path.clone()),
                    _ => None,
                };
                if let (Some(p), Some(sb)) = (path, self.sandbox.as_mut()) {
                    sb.android.open_fds.insert(fd, (p, None));
                }
                self.alloc_android_obj(
                    "Ljava/io/FileDescriptor;",
                    AndroidObj::FileDescriptor { fd },
                )
                .map(Some)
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

    pub(super) fn fos_write_slice(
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
                Some("Stream closed"),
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
        if !matches!(desc, "(Ljava/lang/String;)V" | "(Ljava/io/File;)V") {
            return refuse(Reason::Unmodelled, "FileInputStream constructor");
        }
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "FileInputStream.<init> path",
        ))?;
        let raw_path = self.read_path_arg(&path_arg, "FileInputStream(null)")?;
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
                data,
                pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn handle_buffered_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "BufferedInputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/InputStream;)V" | "(Ljava/io/InputStream;I)V"
        ) {
            return refuse(Reason::Unmodelled, "BufferedInputStream constructor");
        }
        if desc == "(Ljava/io/InputStream;I)V" {
            if let Some(EvalValue::I32(sz)) = args.get(2) {
                if *sz <= 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Buffer size <= 0"),
                        "BufferedInputStream size",
                    );
                }
            }
        }
        let Some(inner) = args.get(1) else {
            return refuse(Reason::Unmodelled, "BufferedInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null InputStream"),
                "BufferedInputStream(null)",
            );
        }
        let (data, pos) = self.read_sandbox_stream_backing(inner)?;
        self.init_android_obj(
            &recv,
            "Ljava/io/BufferedInputStream;",
            AndroidObj::FileInputStream {
                data,
                pos,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn handle_buffered_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/OutputStream;)V" | "(Ljava/io/OutputStream;I)V"
        ) {
            return refuse(Reason::Unmodelled, "BufferedOutputStream constructor");
        }
        let Some(inner) = args.get(1) else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null OutputStream"),
                "BufferedOutputStream(null)",
            );
        }
        let EvalValue::Ref(inner_id) = inner else {
            return refuse(Reason::Unmodelled, "BufferedOutputStream inner stream");
        };
        match self.android_obj_by_id(*inner_id).cloned() {
            Some(AndroidObj::FileOutputStream { path, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::FileOutputStream { path, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::HttpReqStream { conn_id, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::HttpReqStream { conn_id, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::SocketOutStream { socket_id, closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::SocketOutStream { socket_id, closed },
                )?;
                Ok(None)
            }
            Some(AndroidObj::SinkOutputStream { closed }) => {
                self.init_android_obj(
                    &recv,
                    "Ljava/io/BufferedOutputStream;",
                    AndroidObj::SinkOutputStream { closed },
                )?;
                Ok(None)
            }
            _ => refuse(
                Reason::Unmodelled,
                "BufferedOutputStream unsupported inner stream",
            ),
        }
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

    pub(super) fn try_file_input_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getChannel", "()Ljava/nio/channels/FileChannel;") => {
                Some(self.alloc_file_channel(recv_id))
            }
            ("read", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                else {
                    return refuse(Reason::Unmodelled, "not a FileInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "FileInputStream closed",
                    );
                }
                let out = match data.get(*pos) {
                    Some(&b) => {
                        *pos += 1;
                        i32::from(b)
                    }
                    None => -1,
                };
                Ok(Some(EvalValue::I32(out)))
            })()),
            ("read", "([B)I") => {
                let buf_arg = args.get(1)?.clone();
                Some(self.fis_read_into(recv_id, &buf_arg, None, None))
            }
            ("read", "([BII)I") => {
                let buf_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some(self.fis_read_into(recv_id, &buf_arg, Some(off), Some(len)))
            }
            ("available", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::FileInputStream { data, pos, closed }) =
                    self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a FileInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "FileInputStream closed",
                    );
                }
                Ok(Some(EvalValue::I32(data.len().saturating_sub(*pos) as i32)))
            })()),
            ("skip", "(J)J") => {
                let n = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    else {
                        return refuse(Reason::Unmodelled, "not a FileInputStream");
                    };
                    if *closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "FileInputStream closed",
                        );
                    }
                    if n <= 0 {
                        return Ok(Some(EvalValue::I64(0)));
                    }
                    let rem = data.len().saturating_sub(*pos);
                    let skipped = (n as usize).min(rem);
                    *pos += skipped;
                    Ok(Some(EvalValue::I64(skipped as i64)))
                })())
            }
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileInputStream { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            ("getFD", "()Ljava/io/FileDescriptor;") => Some((|| {
                self.charge(1)?;
                let fd = 100i32.saturating_add((recv_id.0 % 10_000) as i32);
                let path = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::FileOutputStream { path, .. }) => Some(path.clone()),
                    _ => None,
                };
                if let (Some(p), Some(sb)) = (path, self.sandbox.as_mut()) {
                    sb.android.open_fds.insert(fd, (p, None));
                }
                self.alloc_android_obj(
                    "Ljava/io/FileDescriptor;",
                    AndroidObj::FileDescriptor { fd },
                )
                .map(Some)
            })()),
            ("readAllBytes", "()[B") => Some((|| {
                self.charge(1)?;
                let rem = self.fis_take_up_to(recv_id, usize::MAX)?;
                self.charge(rem.len() as u64)?;
                let signed: Vec<i8> = rem.into_iter().map(|b| b as i8).collect();
                self.heap.array("[B", ArrData::B(signed)).map(Some)
            })()),
            ("readNBytes", "(I)[B") => {
                let len = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if len < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("len < 0"),
                            "readNBytes(len < 0)",
                        );
                    }
                    let want = len as usize;
                    if want > crate::jdk::MAX_SIZE_ARG {
                        return refuse(Reason::Size, "readNBytes length");
                    }
                    let bytes = self.fis_take_up_to(recv_id, want)?;
                    self.charge(bytes.len() as u64)?;
                    let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                    self.heap.array("[B", ArrData::B(signed)).map(Some)
                })())
            }
            ("readNBytes", "([BII)I") => {
                let buf_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some(
                    self.fis_read_into(recv_id, &buf_arg, Some(off), Some(len))
                        .map(|opt| match opt {
                            Some(EvalValue::I32(-1)) => Some(EvalValue::I32(0)),
                            other => other,
                        }),
                )
            }
            ("readFully", "([B)V") => {
                let buf_arg = args.get(1)?.clone();
                Some(self.fis_read_fully(recv_id, &buf_arg, None, None))
            }
            ("readFully", "([BII)V") => {
                let buf_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some(self.fis_read_fully(recv_id, &buf_arg, Some(off), Some(len)))
            }
            ("skipBytes", "(I)I") => {
                let n = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if n <= 0 {
                        return Ok(Some(EvalValue::I32(0)));
                    }
                    let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    else {
                        return refuse(Reason::Unmodelled, "not a DataInputStream");
                    };
                    if *closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "DataInputStream closed",
                        );
                    }
                    let rem = data.len().saturating_sub(*pos);
                    let skipped = (n as usize).min(rem);
                    *pos += skipped;
                    Ok(Some(EvalValue::I32(skipped as i32)))
                })())
            }
            ("readBoolean", "()Z") => Some((|| {
                let b = self.fis_read_exact(recv_id, 1)?;
                Ok(Some(EvalValue::boolean(
                    b.first().copied().unwrap_or(0) != 0,
                )))
            })()),
            ("readByte", "()B") => Some((|| {
                let b = self.fis_read_exact(recv_id, 1)?;
                Ok(Some(EvalValue::I32(i32::from(
                    b.first().copied().unwrap_or(0) as i8,
                ))))
            })()),
            ("readUnsignedByte", "()I") => Some((|| {
                let b = self.fis_read_exact(recv_id, 1)?;
                Ok(Some(EvalValue::I32(i32::from(
                    b.first().copied().unwrap_or(0),
                ))))
            })()),
            ("readShort", "()S") => Some((|| {
                let b = self.fis_read_exact(recv_id, 2)?;
                let v = i16::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I32(i32::from(v))))
            })()),
            ("readUnsignedShort", "()I") => Some((|| {
                let b = self.fis_read_exact(recv_id, 2)?;
                let v = u16::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I32(i32::from(v))))
            })()),
            ("readChar", "()C") => Some((|| {
                let b = self.fis_read_exact(recv_id, 2)?;
                let v = u16::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I32(i32::from(v))))
            })()),
            ("readInt", "()I") => Some((|| {
                let b = self.fis_read_exact(recv_id, 4)?;
                let v = i32::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                    b.get(2).copied().unwrap_or(0),
                    b.get(3).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I32(v)))
            })()),
            ("readLong", "()J") => Some((|| {
                let b = self.fis_read_exact(recv_id, 8)?;
                let v = i64::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                    b.get(2).copied().unwrap_or(0),
                    b.get(3).copied().unwrap_or(0),
                    b.get(4).copied().unwrap_or(0),
                    b.get(5).copied().unwrap_or(0),
                    b.get(6).copied().unwrap_or(0),
                    b.get(7).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I64(v)))
            })()),
            ("readFloat", "()F") => Some((|| {
                let b = self.fis_read_exact(recv_id, 4)?;
                let bits = u32::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                    b.get(2).copied().unwrap_or(0),
                    b.get(3).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I32(bits as i32)))
            })()),
            ("readDouble", "()D") => Some((|| {
                let b = self.fis_read_exact(recv_id, 8)?;
                let bits = u64::from_be_bytes([
                    b.first().copied().unwrap_or(0),
                    b.get(1).copied().unwrap_or(0),
                    b.get(2).copied().unwrap_or(0),
                    b.get(3).copied().unwrap_or(0),
                    b.get(4).copied().unwrap_or(0),
                    b.get(5).copied().unwrap_or(0),
                    b.get(6).copied().unwrap_or(0),
                    b.get(7).copied().unwrap_or(0),
                ]);
                Ok(Some(EvalValue::I64(bits as i64)))
            })()),
            ("readUTF", "()Ljava/lang/String;") => Some(self.fis_read_utf(recv_id)),
            ("markSupported", "()Z") => {
                let ok = self.fis_mark_supported(recv_id);
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(ok))))
            }
            ("mark", "(I)V") => {
                let limit = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if !self.fis_mark_supported(recv_id) {
                        return Ok(None);
                    }
                    let pos = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::FileInputStream { pos, .. }) => *pos,
                        _ => return refuse(Reason::Unmodelled, "not a stream"),
                    };
                    if let Some(sb) = &mut self.sandbox {
                        sb.android
                            .stream_marks
                            .insert(recv_id, (pos, limit.max(0) as usize));
                    }
                    Ok(None)
                })())
            }
            ("reset", "()V") => Some((|| {
                self.charge(1)?;
                let mark = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.android.stream_marks.get(&recv_id).copied());
                let (Some((mark_pos, limit)), true) = (mark, self.fis_mark_supported(recv_id))
                else {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Resetting to invalid mark"),
                        "InputStream.reset",
                    );
                };
                let Some(AndroidObj::FileInputStream { pos, closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a stream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "InputStream.reset",
                    );
                }
                // `BufferedInputStream` invalidates a mark read past its readlimit (once the
                // buffer is refilled); a mark within the limit always resets.
                if pos.saturating_sub(mark_pos) > limit.max(8192) {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Resetting to invalid mark"),
                        "InputStream.reset",
                    );
                }
                *pos = mark_pos;
                Ok(None)
            })()),
            _ => None,
        }
    }

    /// Whether the sandbox stream `id` supports `mark`/`reset`: a `BufferedInputStream`, or a
    /// stream wrapping a `ByteArrayInputStream` (not a raw `FileInputStream`).
    fn fis_mark_supported(&self, id: ObjId) -> bool {
        self.heap
            .get(id)
            .is_some_and(|o| &*o.class() == "Ljava/io/BufferedInputStream;")
    }

    pub(super) fn fis_take_up_to(
        &mut self,
        recv_id: ObjId,
        max_bytes: usize,
    ) -> EvalResult<Vec<u8>> {
        let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        else {
            return refuse(Reason::Unmodelled, "not a FileInputStream");
        };
        if *closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "InputStream closed",
            );
        }
        let rem = data.len().saturating_sub(*pos);
        let take = rem.min(max_bytes);
        if take > crate::jdk::MAX_SIZE_ARG {
            return refuse(Reason::Size, "InputStream read exceeds budget");
        }
        let out = data.get(*pos..*pos + take).unwrap_or(&[]).to_vec();
        *pos += take;
        Ok(out)
    }

    pub(super) fn fis_read_exact(&mut self, recv_id: ObjId, n: usize) -> EvalResult<Vec<u8>> {
        self.charge(1u64.saturating_add(n as u64))?;
        let Some(AndroidObj::FileInputStream { data, pos, closed }) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        else {
            return refuse(Reason::Unmodelled, "not a DataInputStream");
        };
        if *closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "DataInputStream closed",
            );
        }
        let rem = data.len().saturating_sub(*pos);
        if rem < n {
            *pos = data.len();
            return self.throw_runtime(
                "Ljava/io/EOFException;",
                Some("unexpected EOF"),
                "DataInputStream EOF",
            );
        }
        let out = data.get(*pos..*pos + n).unwrap_or(&[]).to_vec();
        *pos += n;
        Ok(out)
    }

    pub(super) fn fis_read_fully(
        &mut self,
        recv_id: ObjId,
        buf_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let total = match self.heap.array_of(buf_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(b) => b.len(),
                _ => {
                    return refuse(
                        Reason::Unmodelled,
                        "DataInputStream.readFully expected byte[]",
                    );
                }
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "DataInputStream.readFully(null)",
                );
            }
        };
        let (start, want) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0
                    || len < 0
                    || (off as usize) > total
                    || (len as usize) > total - (off as usize)
                {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        Some("DataInputStream.readFully bounds"),
                        "DataInputStream.readFully bounds",
                    );
                }
                (off as usize, len as usize)
            }
            _ => return refuse(Reason::Unmodelled, "DataInputStream.readFully args"),
        };
        if want == 0 {
            return Ok(None);
        }
        let bytes = self.fis_read_exact(recv_id, want)?;
        let arr = self.heap.array_mut(buf_arg)?;
        if let ArrData::B(dst) = &mut arr.data {
            if let Some(slice) = dst.get_mut(start..start + want) {
                for (d, &s) in slice.iter_mut().zip(&bytes) {
                    *d = s as i8;
                }
            }
        }
        Ok(None)
    }

    pub(super) fn fis_read_utf(&mut self, recv_id: ObjId) -> EvalResult<Option<EvalValue>> {
        let hdr = self.fis_read_exact(recv_id, 2)?;
        let utflen = usize::from(u16::from_be_bytes([
            hdr.first().copied().unwrap_or(0),
            hdr.get(1).copied().unwrap_or(0),
        ]));
        let raw = self.fis_read_exact(recv_id, utflen)?;
        match crate::jdk::io::decode_modified_utf8(&raw) {
            Ok(units) => self.heap.string(units).map(Some),
            Err(msg) => self.throw_runtime(
                "Ljava/io/UTFDataFormatException;",
                Some(msg),
                "DataInputStream.readUTF",
            ),
        }
    }

    pub(super) fn handle_data_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "DataInputStream.<init> receiver");
        };
        if desc != "(Ljava/io/InputStream;)V" {
            return refuse(Reason::Unmodelled, "DataInputStream constructor");
        }
        let Some(inner) = args.get(1) else {
            return refuse(Reason::Unmodelled, "DataInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null InputStream"),
                "DataInputStream(null)",
            );
        }
        let (data, pos) = self.read_sandbox_stream_backing(inner)?;
        self.init_android_obj(
            &recv,
            "Ljava/io/DataInputStream;",
            AndroidObj::FileInputStream {
                data,
                pos,
                closed: false,
            },
        )?;
        Ok(None)
    }

    // =========================================================================
    // java.io.ByteArrayOutputStream (pure-Rust sandbox fallback)
    // =========================================================================

    pub(super) fn handle_byte_array_output_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "ByteArrayOutputStream.<init> receiver",
        ))?;
        let cap = match desc {
            "()V" => 32usize,
            "(I)V" => {
                let sz = args.get(1).and_then(EvalValue::as_i32).ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "ByteArrayOutputStream size",
                ))?;
                if sz < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("Negative initial size"),
                        "ByteArrayOutputStream negative size",
                    );
                }
                (sz as usize).min(4096)
            }
            _ => return refuse(Reason::Unmodelled, "ByteArrayOutputStream constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/io/ByteArrayOutputStream;",
            AndroidObj::ByteArrayOutputStream {
                buf: Vec::with_capacity(cap),
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_byte_array_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let byte_val = args.get(1)?.as_i32()?;
                Some(self.baos_write_slice(recv_id, &[byte_val as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.baos_write_slice(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.baos_write_slice(recv_id, &bytes)
                })())
            }
            ("toByteArray", "()[B") => Some((|| {
                self.charge(1)?;
                let signed: Vec<i8> = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ByteArrayOutputStream { buf }) => {
                        buf.iter().map(|&b| b as i8).collect()
                    }
                    _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                };
                self.charge(signed.len() as u64)?;
                self.heap.array("[B", ArrData::B(signed)).map(Some)
            })()),
            ("size", "()I") => Some((|| {
                self.charge(1)?;
                let len = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.len() as i32,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(len)))
            })()),
            ("reset", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(sb) = &mut self.sandbox {
                    if let Some(AndroidObj::ByteArrayOutputStream { buf }) =
                        sb.android.objects.get_mut(&recv_id)
                    {
                        let cleared = buf.len();
                        buf.clear();
                        sb.android.baos_bytes = sb.android.baos_bytes.saturating_sub(cleared);
                    }
                }
                Ok(None)
            })()),
            ("writeTo", "(Ljava/io/OutputStream;)V") => {
                let out_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if out_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "ByteArrayOutputStream.writeTo(null)",
                        );
                    }
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    if let EvalValue::Ref(out_id) = out_arg {
                        if let Some(target_obj) = self.android_obj_by_id(out_id) {
                            match target_obj {
                                AndroidObj::FileOutputStream { .. } => {
                                    return self.fos_write_slice(out_id, &bytes);
                                }
                                AndroidObj::ByteArrayOutputStream { .. } => {
                                    return self.baos_write_slice(out_id, &bytes);
                                }
                                _ => {}
                            }
                        }
                        if matches!(self.heap.get(out_id), Some(Obj::Remote { .. })) {
                            let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                            let arr_val = self.heap.array("[B", ArrData::B(signed))?;
                            return self.session_member(
                                "Ljava/io/OutputStream;",
                                "write",
                                "([B)V",
                                &[out_arg, arr_val],
                            );
                        }
                        let len_i32 = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
                        let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                        let arr_val = self.heap.array("[B", ArrData::B(signed))?;
                        if let Some(rc) = self.heap.runtime_desc(&out_arg) {
                            if let Ok((mid, _, is_iface)) = self.resolve_vm_program_method(
                                &rc, "write", "([BII)V", false, None, true,
                            ) {
                                let kind = if is_iface {
                                    InvokeKind::Interface
                                } else {
                                    InvokeKind::Virtual
                                };
                                return self.invoke_inner(
                                    kind,
                                    mid,
                                    &[out_arg, arr_val, EvalValue::I32(0), EvalValue::I32(len_i32)],
                                );
                            }
                            if let Ok((mid, _, is_iface)) = self
                                .resolve_vm_program_method(&rc, "write", "([B)V", false, None, true)
                            {
                                let kind = if is_iface {
                                    InvokeKind::Interface
                                } else {
                                    InvokeKind::Virtual
                                };
                                return self.invoke_inner(kind, mid, &[out_arg, arr_val]);
                            }
                        }
                    }
                    refuse(Reason::Unmodelled, "ByteArrayOutputStream.writeTo target")
                })())
            }
            ("toString", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let cs_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cs_name = self.read_str_req(&cs_arg, "toString(null)")?;
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    let Some(text) = decode_bytes_with_charset_name(&bytes, &cs_name) else {
                        return self.throw_runtime(
                            "Ljava/io/UnsupportedEncodingException;",
                            Some(&cs_name),
                            "UnsupportedEncodingException",
                        );
                    };
                    self.alloc_str(&text).map(Some)
                })())
            }
            ("toString", "(Ljava/nio/charset/Charset;)Ljava/lang/String;") => {
                let cs_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cs_name = match cs_arg {
                        EvalValue::Ref(id) => match self.heap.get(id) {
                            Some(Obj::Charset(kind)) => kind.name().to_owned(),
                            _ => return refuse(Reason::Unmodelled, "expected Charset"),
                        },
                        v if v.is_null() => {
                            return self.throw_runtime(
                                "Ljava/lang/NullPointerException;",
                                None,
                                "toString(null)",
                            );
                        }
                        _ => return refuse(Reason::Unmodelled, "expected Charset"),
                    };
                    let bytes = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::ByteArrayOutputStream { buf }) => buf.clone(),
                        _ => return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream"),
                    };
                    self.charge(bytes.len() as u64)?;
                    let text = decode_bytes_with_charset_name(&bytes, &cs_name)
                        .unwrap_or_else(|| String::from_utf8_lossy(&bytes).into_owned());
                    self.alloc_str(&text).map(Some)
                })())
            }
            ("flush" | "close", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    pub(super) fn baos_write_slice(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let Some(sb) = &mut self.sandbox else {
            return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
        };
        if sb
            .android
            .baos_bytes
            .checked_add(data.len())
            .is_none_or(|n| n > MAX_VFS_TOTAL_BYTES)
        {
            return Err(Refusal::new(
                Reason::Budget,
                "ByteArrayOutputStream byte cap exceeded",
            ));
        }
        let Some(AndroidObj::ByteArrayOutputStream { buf }) = sb.android.objects.get_mut(&recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
        };
        if buf
            .len()
            .checked_add(data.len())
            .is_none_or(|n| n > MAX_VFS_TOTAL_BYTES)
        {
            return Err(Refusal::new(
                Reason::Budget,
                "ByteArrayOutputStream byte cap exceeded",
            ));
        }
        buf.extend_from_slice(data);
        sb.android.baos_bytes = sb.android.baos_bytes.saturating_add(data.len());
        Ok(None)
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

    pub(super) fn handle_zip_entry_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipEntry.<init> receiver"))?;
        if desc != "(Ljava/lang/String;)V" {
            return refuse(Reason::Unmodelled, "ZipEntry constructor");
        }
        let name_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "ZipEntry.<init> name"))?;
        let name = self.read_str_req(&name_arg, "ZipEntry(null)")?;
        let is_dir = name.ends_with('/');
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/ZipEntry;",
            AndroidObj::ZipEntry {
                name,
                size: -1,
                is_dir,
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
                                    .alloc_android_obj(
                                        "Ljava/util/zip/ZipEntry;",
                                        AndroidObj::ZipEntry {
                                            name: entry_name,
                                            size: i64::try_from(sz).unwrap_or(i64::MAX),
                                            is_dir,
                                        },
                                    )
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
                                self.alloc_android_obj(
                                    "Ljava/util/zip/ZipEntry;",
                                    AndroidObj::ZipEntry {
                                        name: entry_name,
                                        size,
                                        is_dir,
                                    },
                                )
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
                            self.alloc_android_obj(
                                "Ljava/util/zip/ZipEntry;",
                                AndroidObj::ZipEntry {
                                    name: info.name.clone(),
                                    size: info.uncompressed_size as i64,
                                    is_dir: info.is_dir,
                                },
                            )
                            .map(Some)
                        }
                    }
                })())
            }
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
                        Some(bytes) => self.wrap_sandbox_input_stream(bytes).map(Some),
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

    pub(super) fn try_zip_entry_call(
        &mut self,
        entry_name: &str,
        size: i64,
        is_dir: bool,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getName", "()Ljava/lang/String;") => {
                let s = entry_name.to_owned();
                Some(self.charge(1).and_then(|()| self.alloc_str(&s).map(Some)))
            }
            ("getSize", "()J") => Some(self.charge(1).map(|()| Some(EvalValue::I64(size)))),
            ("isDirectory", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(is_dir))))
            }
            _ => None,
        }
    }

    pub(super) fn extract_zip_entry_name(&mut self, entry_arg: &EvalValue) -> EvalResult<String> {
        if let Some(AndroidObj::ZipEntry { name, .. }) = self.android_obj(entry_arg).cloned() {
            return Ok(name);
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

    // =========================================================================
    // Pure-Rust java.util.zip.ZipInputStream & Program InputStream Draining
    // =========================================================================

    /// Extracts `(data, pos)` from any local sandbox `InputStream` (fast zero-copy for
    /// `FileInputStream`/`ByteArrayStream`/`DataInputStream`/`BufferedInputStream`/`ZipInputStream`,
    /// or bounded virtual `read` draining for program `InputStream`/`FilterInputStream` subclasses).
    pub(super) fn read_sandbox_stream_backing(
        &mut self,
        inner: &EvalValue,
    ) -> EvalResult<(Rc<[u8]>, usize)> {
        let EvalValue::Ref(inner_id) = *inner else {
            return refuse(Reason::Unmodelled, "unsupported inner InputStream");
        };
        if let Some(aobj) = self.android_obj_by_id(inner_id).cloned() {
            match aobj {
                AndroidObj::FileInputStream { data, pos, closed } => {
                    return Ok(if closed {
                        (Rc::from(Vec::<u8>::new()), 0)
                    } else {
                        (data, pos)
                    });
                }
                AndroidObj::ZipInputStream {
                    cur_data,
                    cur_pos,
                    closed,
                    ..
                } => {
                    return Ok(if closed {
                        (Rc::from(Vec::<u8>::new()), 0)
                    } else if let Some(d) = cur_data {
                        (d, cur_pos)
                    } else {
                        (Rc::from(Vec::<u8>::new()), 0)
                    });
                }
                _ => {}
            }
        }
        match self.heap.get(inner_id) {
            Some(
                Obj::ByteArrayStream { bytes, pos }
                | Obj::DataInputStream {
                    bytes,
                    pos,
                    closed: false,
                }
                | Obj::BufferedInputStream {
                    bytes,
                    pos,
                    closed: false,
                },
            ) => return Ok((Rc::clone(bytes), *pos)),
            Some(
                Obj::DataInputStream { closed: true, .. }
                | Obj::BufferedInputStream { closed: true, .. },
            ) => return Ok((Rc::from(Vec::<u8>::new()), 0)),
            Some(Obj::Scratch(_)) => {
                let drained = self.drain_program_input_stream(inner)?;
                return Ok((Rc::from(drained), 0));
            }
            _ => {}
        }
        refuse(Reason::Unmodelled, "unsupported inner InputStream")
    }

    /// Drains a program-defined `InputStream` / `FilterInputStream` subclass (such as a custom
    /// decrypting stream) into a bounded `Vec<u8>` by invoking its virtual `read([BII)I`,
    /// `read([B)I`, or `read()I` method until EOF (`-1`).
    pub(super) fn drain_program_input_stream(&mut self, inner: &EvalValue) -> EvalResult<Vec<u8>> {
        const CHUNK_LEN: usize = 4096;
        let EvalValue::Ref(id) = *inner else {
            return refuse(Reason::Unmodelled, "not a program InputStream");
        };
        let class_desc = match self.heap.get(id) {
            Some(Obj::Scratch(s)) => Rc::clone(&s.class),
            _ => return refuse(Reason::Unmodelled, "not a program InputStream"),
        };

        let find_virtual = |ev: &Self, name: &str, proto_desc: &str| {
            let p = ev.cx.program;
            let s = p.symbols();
            let n = s.lookup_string(name)?;
            let pr = s.lookup_proto_desc(proto_desc)?;
            let mut cur = s.lookup_type(&class_desc)?;
            for _ in 0..32 {
                if let Some(mid) = s.find_method(cur, n, pr) {
                    if let Some((cd, idx)) = p.method_def(mid) {
                        if cd.methods.get(idx).is_some_and(|md| md.code.is_some()) {
                            return Some(mid);
                        }
                    }
                }
                cur = p.superclass(cur)?;
            }
            None
        };

        let read_3 = find_virtual(self, "read", "([BII)I");
        let read_1 = if read_3.is_none() {
            find_virtual(self, "read", "([B)I")
        } else {
            None
        };
        let read_0 = if read_3.is_none() && read_1.is_none() {
            find_virtual(self, "read", "()I")
        } else {
            None
        };

        let mut out = Vec::new();
        if let Some(mid) = read_3.or(read_1) {
            let is_3 = read_3.is_some();
            let buf_val = self.heap.array("[B", ArrData::B(vec![0i8; CHUNK_LEN]))?;
            let zero = EvalValue::I32(0);
            let cap = EvalValue::I32(CHUNK_LEN as i32);
            loop {
                self.charge(1)?;
                let res = if is_3 {
                    self.invoke_inner(
                        InvokeKind::Virtual,
                        mid,
                        &[inner.clone(), buf_val.clone(), zero.clone(), cap.clone()],
                    )?
                } else {
                    self.invoke_inner(InvokeKind::Virtual, mid, &[inner.clone(), buf_val.clone()])?
                };
                let Some(EvalValue::I32(n)) = res else {
                    return refuse(Reason::Unmodelled, "InputStream.read non-int");
                };
                if n < 0 {
                    break;
                }
                let n = (n as usize).min(CHUNK_LEN);
                if n == 0 {
                    // Guard against infinite zero-byte reads.
                    break;
                }
                if out.len().saturating_add(n) > vfs::MAX_ZIP_ENTRY_BYTES {
                    return refuse(Reason::Size, "drained InputStream exceeds budget");
                }
                self.charge(n as u64)?;
                if let Some(arr) = self.heap.array_of(&buf_val)? {
                    if let ArrData::B(bytes) = &arr.data {
                        out.extend(bytes.get(..n).unwrap_or(&[]).iter().map(|&b| b as u8));
                    }
                }
            }
            return Ok(out);
        }

        if let Some(mid) = read_0 {
            loop {
                self.charge(1)?;
                let res =
                    self.invoke_inner(InvokeKind::Virtual, mid, std::slice::from_ref(inner))?;
                let Some(EvalValue::I32(b)) = res else {
                    return refuse(Reason::Unmodelled, "InputStream.read() non-int");
                };
                if b < 0 {
                    break;
                }
                if out.len() >= vfs::MAX_ZIP_ENTRY_BYTES {
                    return refuse(Reason::Size, "drained InputStream exceeds budget");
                }
                out.push(b as u8);
            }
            return Ok(out);
        }

        refuse(Reason::Unmodelled, "program InputStream has no read method")
    }

    /// `java.util.zip.Inflater()` / `Inflater(boolean nowrap)`: records whether raw DEFLATE
    /// (`nowrap = true`) or RFC 1950 zlib (`nowrap = false`, default) is requested.
    pub(super) fn handle_zip_inflater_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "Inflater.<init> receiver");
        };
        let nowrap = match desc {
            "()V" => false,
            "(Z)V" => args.get(1).and_then(EvalValue::as_i32).unwrap_or(0) != 0,
            _ => return refuse(Reason::Unmodelled, "Inflater constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/Inflater;",
            AndroidObj::ZipInflater { nowrap },
        )?;
        Ok(None)
    }

    /// `java.util.zip.InflaterInputStream(InputStream[, Inflater[, int]])`: inflates the whole
    /// zlib stream (default `Inflater`, `nowrap = false`) or raw DEFLATE stream (`Inflater(true)`)
    /// from its inner `InputStream` (drained once, bounded by [`vfs::MAX_ZIP_ENTRY_BYTES`]) and
    /// exposes it as one entry readable through the `ZipInputStream` cursor.
    pub(super) fn handle_inflater_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "InflaterInputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/InputStream;)V"
                | "(Ljava/io/InputStream;Ljava/util/zip/Inflater;)V"
                | "(Ljava/io/InputStream;Ljava/util/zip/Inflater;I)V"
        ) {
            return refuse(Reason::Unmodelled, "InflaterInputStream constructor");
        }
        let Some(inner) = args.get(1).cloned() else {
            return refuse(Reason::Unmodelled, "InflaterInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("in is null"),
                "InflaterInputStream(null)",
            );
        }
        let mut nowrap = false;
        if desc != "(Ljava/io/InputStream;)V" {
            let Some(inf) = args.get(2) else {
                return refuse(Reason::Unmodelled, "InflaterInputStream inflater arg");
            };
            if inf.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("inf is null"),
                    "InflaterInputStream(in, null)",
                );
            }
            if let EvalValue::Ref(id) = inf {
                if let Some(AndroidObj::ZipInflater { nowrap: nw }) = self.android_obj_by_id(*id) {
                    nowrap = *nw;
                }
            }
        }
        if desc == "(Ljava/io/InputStream;Ljava/util/zip/Inflater;I)V" {
            if let Some(size) = args.get(3).and_then(EvalValue::as_i32) {
                if size <= 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("buffer size <= 0"),
                        "InflaterInputStream size <= 0",
                    );
                }
            }
        }
        let (data, pos) = self.read_sandbox_stream_backing(&inner)?;
        let raw = data.get(pos..).unwrap_or(&[]);
        self.charge(1u64.saturating_add(raw.len() as u64))?;
        let inflate_res = if nowrap {
            vfs::inflate_raw_stream(raw)
        } else {
            vfs::inflate_zlib_stream(raw)
        };
        let inflated = match inflate_res {
            Ok((bytes, _)) => bytes,
            Err(vfs::ZipReadError::Budget(work)) => {
                self.charge(work as u64)?;
                return refuse(Reason::Size, "InflaterInputStream exceeds budget");
            }
            Err(vfs::ZipReadError::Malformed { message, .. }) => {
                return self.throw_runtime("Ljava/util/zip/ZipException;", Some(message), message);
            }
        };
        self.charge(inflated.len() as u64)?;
        let inflated: Rc<[u8]> = Rc::from(inflated);
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/InflaterInputStream;",
            AndroidObj::ZipInputStream {
                entries: Vec::new(),
                entry_idx: 0,
                cur_data: Some(Rc::clone(&inflated)),
                cur_pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    /// `java.util.zip.GZIPInputStream(InputStream[, int])`: parses the RFC 1952 member header
    /// (FEXTRA/FNAME/FCOMMENT/FHCRC), raw-inflates the body, checks the CRC-32/ISIZE trailer
    /// (`ZipException("Corrupt GZIP trailer")` like libcore) and, as libcore does, continues
    /// through concatenated members. Exposed through the `ZipInputStream` cursor like
    /// `InflaterInputStream`.
    pub(super) fn handle_gzip_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "GZIPInputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/InputStream;)V" | "(Ljava/io/InputStream;I)V"
        ) {
            return refuse(Reason::Unmodelled, "GZIPInputStream constructor");
        }
        let Some(inner) = args.get(1).cloned() else {
            return refuse(Reason::Unmodelled, "GZIPInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("in is null"),
                "GZIPInputStream(null)",
            );
        }
        if desc == "(Ljava/io/InputStream;I)V" {
            if let Some(size) = args.get(2).and_then(EvalValue::as_i32) {
                if size <= 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalArgumentException;",
                        Some("buffer size <= 0"),
                        "GZIPInputStream size <= 0",
                    );
                }
            }
        }
        let (data, pos) = self.read_sandbox_stream_backing(&inner)?;
        let raw = data.get(pos..).unwrap_or(&[]);
        self.charge(1u64.saturating_add(raw.len() as u64))?;
        let mut out: Vec<u8> = Vec::new();
        let mut off = 0usize;
        let mut first = true;
        loop {
            let rest = raw.get(off..).unwrap_or(&[]);
            if !first && !rest.starts_with(&[0x1f, 0x8b]) {
                // libcore stops at trailing garbage after a complete member.
                break;
            }
            let hdr_len = match gzip_header_len(rest) {
                Ok(n) => n,
                Err(msg) => {
                    if first && rest.is_empty() {
                        return self.throw_runtime(
                            "Ljava/io/EOFException;",
                            None,
                            "GZIPInputStream empty input",
                        );
                    }
                    if first {
                        return self.throw_runtime("Ljava/util/zip/ZipException;", Some(msg), msg);
                    }
                    break;
                }
            };
            first = false;
            let body = rest.get(hdr_len..).unwrap_or(&[]);
            let (bytes, used) = match vfs::inflate_raw_stream(body) {
                Ok(r) => r,
                Err(vfs::ZipReadError::Budget(work)) => {
                    self.charge(work as u64)?;
                    return refuse(Reason::Size, "GZIPInputStream exceeds budget");
                }
                Err(vfs::ZipReadError::Malformed { message, .. }) => {
                    return self.throw_runtime(
                        "Ljava/util/zip/ZipException;",
                        Some(message),
                        message,
                    );
                }
            };
            let Some(&[t0, t1, t2, t3, t4, t5, t6, t7]) = body.get(used..used.saturating_add(8))
            else {
                return self.throw_runtime(
                    "Ljava/io/EOFException;",
                    Some("Unexpected end of ZLIB input stream"),
                    "GZIPInputStream truncated trailer",
                );
            };
            let crc = u32::from_le_bytes([t0, t1, t2, t3]);
            let isize = u32::from_le_bytes([t4, t5, t6, t7]);
            #[allow(clippy::cast_possible_truncation)]
            let ok = crate::jdk::zip::crc32_update(0, &bytes) == crc && bytes.len() as u32 == isize;
            if !ok {
                return self.throw_runtime(
                    "Ljava/util/zip/ZipException;",
                    Some("Corrupt GZIP trailer"),
                    "GZIPInputStream corrupt trailer",
                );
            }
            self.charge(bytes.len() as u64)?;
            if out.len().saturating_add(bytes.len()) > vfs::MAX_ZIP_ENTRY_BYTES {
                return refuse(Reason::Size, "GZIPInputStream exceeds budget");
            }
            out.extend_from_slice(&bytes);
            off = off
                .saturating_add(hdr_len)
                .saturating_add(used)
                .saturating_add(8);
        }
        let inflated: Rc<[u8]> = Rc::from(out);
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/GZIPInputStream;",
            AndroidObj::ZipInputStream {
                entries: Vec::new(),
                entry_idx: 0,
                cur_data: Some(Rc::clone(&inflated)),
                cur_pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn handle_zip_input_stream_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ZipInputStream.<init> receiver");
        };
        if !matches!(
            desc,
            "(Ljava/io/InputStream;)V" | "(Ljava/io/InputStream;Ljava/nio/charset/Charset;)V"
        ) {
            return refuse(Reason::Unmodelled, "ZipInputStream constructor");
        }
        let Some(inner) = args.get(1).cloned() else {
            return refuse(Reason::Unmodelled, "ZipInputStream inner stream");
        };
        if inner.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("in is null"),
                "ZipInputStream(null)",
            );
        }
        let (data, pos) = self.read_sandbox_stream_backing(&inner)?;
        let raw = data.get(pos..).unwrap_or(&[]);
        self.charge(1u64.saturating_add(raw.len() as u64))?;
        let parsed = match vfs::parse_zip_stream_entries(raw) {
            Ok(entries) => entries,
            Err(vfs::ZipReadError::Budget(work)) => {
                self.charge(work as u64)?;
                return refuse(Reason::Size, "ZipInputStream exceeds budget");
            }
            Err(vfs::ZipReadError::Malformed { message, work }) => {
                self.charge(work as u64)?;
                return self.throw_runtime("Ljava/util/zip/ZipException;", Some(message), message);
            }
        };
        let total_out: usize = parsed.iter().map(|(_, b)| b.len()).sum();
        self.charge(total_out as u64)?;
        let entries: Vec<(String, Rc<[u8]>)> =
            parsed.into_iter().map(|(n, b)| (n, Rc::from(b))).collect();
        self.init_android_obj(
            &recv,
            "Ljava/util/zip/ZipInputStream;",
            AndroidObj::ZipInputStream {
                entries,
                entry_idx: 0,
                cur_data: None,
                cur_pos: 0,
                closed: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_zip_input_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getNextEntry", "()Ljava/util/zip/ZipEntry;") => Some((|| {
                self.charge(1)?;
                let next_entry = {
                    let Some(AndroidObj::ZipInputStream {
                        entries,
                        entry_idx,
                        cur_data,
                        cur_pos,
                        closed,
                    }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    else {
                        return refuse(Reason::Unmodelled, "not a ZipInputStream");
                    };
                    if *closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "ZipInputStream closed",
                        );
                    }
                    if let Some((ename, edata)) = entries.get(*entry_idx).cloned() {
                        *entry_idx += 1;
                        let sz = edata.len() as i64;
                        let is_dir = ename.ends_with('/');
                        *cur_data = Some(edata);
                        *cur_pos = 0;
                        Some((ename, sz, is_dir))
                    } else {
                        *cur_data = None;
                        *cur_pos = 0;
                        None
                    }
                };
                match next_entry {
                    Some((ename, sz, is_dir)) => self
                        .alloc_android_obj(
                            "Ljava/util/zip/ZipEntry;",
                            AndroidObj::ZipEntry {
                                name: ename,
                                size: sz,
                                is_dir,
                            },
                        )
                        .map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("closeEntry", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ZipInputStream {
                    cur_data, cur_pos, ..
                }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *cur_data = None;
                    *cur_pos = 0;
                }
                Ok(None)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::ZipInputStream {
                    cur_data,
                    cur_pos,
                    closed,
                    ..
                }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *cur_data = None;
                    *cur_pos = 0;
                    *closed = true;
                }
                Ok(None)
            })()),
            ("available", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::ZipInputStream {
                    cur_data,
                    cur_pos,
                    closed,
                    ..
                }) = self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a ZipInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "ZipInputStream closed",
                    );
                }
                let has_more = cur_data.as_ref().is_some_and(|d| *cur_pos < d.len());
                Ok(Some(EvalValue::I32(i32::from(has_more))))
            })()),
            ("read", "()I") => Some((|| {
                self.charge(1)?;
                let Some(AndroidObj::ZipInputStream {
                    cur_data,
                    cur_pos,
                    closed,
                    ..
                }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                else {
                    return refuse(Reason::Unmodelled, "not a ZipInputStream");
                };
                if *closed {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "ZipInputStream closed",
                    );
                }
                let Some(data) = cur_data.as_ref() else {
                    return Ok(Some(EvalValue::I32(-1)));
                };
                match data.get(*cur_pos) {
                    Some(&b) => {
                        *cur_pos += 1;
                        Ok(Some(EvalValue::I32(i32::from(b))))
                    }
                    None => Ok(Some(EvalValue::I32(-1))),
                }
            })()),
            ("read", "([B)I") => {
                let buf_arg = args.get(1)?.clone();
                Some(self.zis_read_into(recv_id, &buf_arg, None, None))
            }
            ("read", "([BII)I") => {
                let buf_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some(self.zis_read_into(recv_id, &buf_arg, Some(off), Some(len)))
            }
            ("readAllBytes", "()[B") => Some((|| {
                self.charge(1)?;
                let bytes = self.zis_take_up_to(recv_id, usize::MAX)?;
                self.charge(bytes.len() as u64)?;
                let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                self.heap.array("[B", ArrData::B(signed)).map(Some)
            })()),
            ("readNBytes", "(I)[B") => {
                let len = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if len < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("len < 0"),
                            "ZipInputStream.readNBytes",
                        );
                    }
                    let want = len as usize;
                    if want > crate::jdk::MAX_SIZE_ARG {
                        return refuse(Reason::Size, "ZipInputStream.readNBytes");
                    }
                    let bytes = self.zis_take_up_to(recv_id, want)?;
                    self.charge(bytes.len() as u64)?;
                    let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
                    self.heap.array("[B", ArrData::B(signed)).map(Some)
                })())
            }
            ("skip", "(J)J") => {
                let n = args.get(1)?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    let Some(AndroidObj::ZipInputStream {
                        cur_data,
                        cur_pos,
                        closed,
                        ..
                    }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    else {
                        return refuse(Reason::Unmodelled, "not a ZipInputStream");
                    };
                    if *closed {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "ZipInputStream closed",
                        );
                    }
                    if n <= 0 {
                        return Ok(Some(EvalValue::I64(0)));
                    }
                    let Some(data) = cur_data.as_ref() else {
                        return Ok(Some(EvalValue::I64(0)));
                    };
                    let rem = data.len().saturating_sub(*cur_pos);
                    let skipped = (n as usize).min(rem);
                    *cur_pos += skipped;
                    Ok(Some(EvalValue::I64(skipped as i64)))
                })())
            }
            _ => None,
        }
    }

    pub(super) fn zis_take_up_to(
        &mut self,
        recv_id: ObjId,
        max_bytes: usize,
    ) -> EvalResult<Vec<u8>> {
        let Some(AndroidObj::ZipInputStream {
            cur_data,
            cur_pos,
            closed,
            ..
        }) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        else {
            return refuse(Reason::Unmodelled, "not a ZipInputStream");
        };
        if *closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "ZipInputStream closed",
            );
        }
        let Some(data) = cur_data.as_ref() else {
            return Ok(Vec::new());
        };
        let rem = data.len().saturating_sub(*cur_pos);
        let take = rem.min(max_bytes);
        if take > crate::jdk::MAX_SIZE_ARG {
            return refuse(Reason::Size, "ZipInputStream read exceeds budget");
        }
        let out = data.get(*cur_pos..*cur_pos + take).unwrap_or(&[]).to_vec();
        *cur_pos += take;
        Ok(out)
    }

    pub(super) fn zis_read_into(
        &mut self,
        recv_id: ObjId,
        buf_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let total = match self.heap.array_of(buf_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(b) => b.len(),
                _ => return refuse(Reason::Unmodelled, "ZipInputStream.read expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "ZipInputStream.read(null)",
                );
            }
        };
        let (start, want) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0
                    || len < 0
                    || (off as usize) > total
                    || (len as usize) > total - (off as usize)
                {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        Some("ZipInputStream.read bounds"),
                        "ZipInputStream.read bounds",
                    );
                }
                (off as usize, len as usize)
            }
            _ => return refuse(Reason::Unmodelled, "ZipInputStream.read args"),
        };
        if want == 0 {
            return Ok(Some(EvalValue::I32(0)));
        }
        let chunk = self.zis_take_up_to(recv_id, want)?;
        if chunk.is_empty() {
            return Ok(Some(EvalValue::I32(-1)));
        }
        let n = chunk.len();
        self.charge(n as u64)?;
        let arr = self.heap.array_mut(buf_arg)?;
        if let ArrData::B(dst) = &mut arr.data {
            if let Some(slice) = dst.get_mut(start..start + n) {
                for (d, &s) in slice.iter_mut().zip(&chunk) {
                    *d = s as i8;
                }
            }
        }
        Ok(Some(EvalValue::I32(n as i32)))
    }

    // =========================================================================
    // java.nio.ByteBuffer.allocate / allocateDirect (mutable, sandbox-only)
    // =========================================================================

    pub(super) fn nio_byte_buffer_allocate(
        &mut self,
        cap: &EvalValue,
        direct: bool,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let cap = match cap {
            EvalValue::I32(n) => *n,
            EvalValue::Opaque(_) => return refuse(Reason::Opaque, "ByteBuffer.allocate opaque"),
            _ => return refuse(Reason::Unmodelled, "ByteBuffer.allocate capacity"),
        };
        if cap < 0 {
            return self.throw_runtime(
                "Ljava/lang/IllegalArgumentException;",
                Some("capacity < 0"),
                "ByteBuffer.allocate",
            );
        }
        let cap = cap as usize;
        if cap > crate::jdk::MAX_SIZE_ARG {
            return refuse(Reason::Size, "ByteBuffer.allocate");
        }
        self.charge(cap as u64)?;
        self.alloc_android_obj(
            "Ljava/nio/ByteBuffer;",
            AndroidObj::NioByteBuffer {
                data: vec![0; cap],
                pos: 0,
                limit: cap,
                direct,
                little_endian: false,
            },
        )
        .map(Some)
    }

    /// Bytes between `position` and `limit` of a sandbox `ByteBuffer`, as
    /// `InMemoryDexClassLoader` reads them.
    pub(super) fn nio_byte_buffer_remaining_bytes(&self, id: ObjId) -> Option<Vec<u8>> {
        match self.android_obj_by_id(id)? {
            AndroidObj::NioByteBuffer {
                data, pos, limit, ..
            } => Some(data.get(*pos..*limit).unwrap_or(&[]).to_vec()),
            _ => None,
        }
    }

    pub(super) fn try_nio_byte_buffer_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let params = desc.split(')').next().unwrap_or("(");
        let this = EvalValue::Ref(recv_id);
        let res = match (name, params) {
            ("capacity", "(") => self.nio_bb_read(recv_id, |d, _, _| d.len() as i32),
            ("position", "(") => self.nio_bb_read(recv_id, |_, p, _| p as i32),
            ("limit", "(") => self.nio_bb_read(recv_id, |_, _, l| l as i32),
            ("remaining", "(") => self.nio_bb_read(recv_id, |_, p, l| l.saturating_sub(p) as i32),
            ("hasRemaining", "(") => self.nio_bb_read(recv_id, |_, p, l| i32::from(p < l)),
            ("isDirect", "(") => match self.android_obj_by_id(recv_id) {
                Some(AndroidObj::NioByteBuffer { direct, .. }) => {
                    Ok(Some(EvalValue::boolean(*direct)))
                }
                _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
            },
            ("isReadOnly", "(") => Ok(Some(EvalValue::boolean(false))),
            ("order", "(") => match self.android_obj_by_id(recv_id) {
                Some(AndroidObj::NioByteBuffer { little_endian, .. }) => {
                    let le = *little_endian;
                    self.byte_order_singleton(le).map(Some)
                }
                _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
            },
            ("order", "(Ljava/nio/ByteOrder;") => {
                let ord_id = match args.get(1) {
                    Some(EvalValue::Ref(id)) => *id,
                    _ => {
                        return Some(self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "ByteBuffer.order(null)",
                        ));
                    }
                };
                let le = match self.android_obj_by_id(ord_id) {
                    Some(AndroidObj::Native(h)) => h
                        .borrow()
                        .as_any()
                        .downcast_ref::<crate::registry::builtins::ByteOrderObj>()
                        .map(|o| o.little_endian),
                    _ => None,
                };
                let Some(le) = le else {
                    return Some(refuse(Reason::Unmodelled, "ByteBuffer.order non-ByteOrder"));
                };
                if let Some(AndroidObj::NioByteBuffer { little_endian, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *little_endian = le;
                }
                Ok(Some(this))
            }
            ("hasArray", "(") => match self.android_obj_by_id(recv_id) {
                Some(AndroidObj::NioByteBuffer { direct, .. }) => {
                    Ok(Some(EvalValue::boolean(!*direct)))
                }
                _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
            },
            ("position" | "limit", "(I") => {
                let v = args.get(1)?.as_i32()?;
                self.nio_bb_set_mark(recv_id, name == "position", v)
                    .map(|()| Some(this))
            }
            ("flip" | "rewind" | "clear", "(") => {
                if let Some(AndroidObj::NioByteBuffer {
                    data, pos, limit, ..
                }) = self.android_obj_by_id_mut(recv_id)
                {
                    match name {
                        "flip" => {
                            *limit = *pos;
                            *pos = 0;
                        }
                        "rewind" => *pos = 0,
                        _ => {
                            *pos = 0;
                            *limit = data.len();
                        }
                    }
                }
                Ok(Some(this))
            }
            ("put", "(B") => {
                let b = args.get(1)?.as_i32()?;
                self.nio_bb_put(recv_id, &[b as u8]).map(|()| Some(this))
            }
            ("put", "([B" | "([BII") => {
                let src_v = args.get(1)?.clone();
                let off = args.get(2).and_then(EvalValue::as_i32);
                let len = args.get(3).and_then(EvalValue::as_i32);
                (|| {
                    let bytes = self.nio_bb_slice_arg(&src_v, off, len)?;
                    self.nio_bb_put(recv_id, &bytes)?;
                    Ok(Some(this))
                })()
            }
            ("get", "(") => (|| {
                self.charge(1)?;
                let Some(AndroidObj::NioByteBuffer {
                    data, pos, limit, ..
                }) = self.android_obj_by_id_mut(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a ByteBuffer");
                };
                if *pos >= *limit {
                    return self.throw_runtime(
                        "Ljava/nio/BufferUnderflowException;",
                        None,
                        "ByteBuffer.get()",
                    );
                }
                let b = data.get(*pos).copied().unwrap_or(0);
                *pos += 1;
                Ok(Some(EvalValue::I32(i32::from(b as i8))))
            })(),
            ("get", "(I") => {
                let i = args.get(1)?.as_i32()?;
                (|| {
                    self.charge(1)?;
                    let Some(AndroidObj::NioByteBuffer { data, limit, .. }) =
                        self.android_obj_by_id(recv_id)
                    else {
                        return refuse(Reason::Unmodelled, "not a ByteBuffer");
                    };
                    if i < 0 || i as usize >= *limit {
                        return self.throw_runtime(
                            "Ljava/lang/IndexOutOfBoundsException;",
                            None,
                            "ByteBuffer.get(int)",
                        );
                    }
                    let b = data.get(i as usize).copied().unwrap_or(0);
                    Ok(Some(EvalValue::I32(i32::from(b as i8))))
                })()
            }
            ("get", "([B" | "([BII") => {
                let dst_v = args.get(1)?.clone();
                let off = args.get(2).and_then(EvalValue::as_i32);
                let len = args.get(3).and_then(EvalValue::as_i32);
                (|| {
                    self.charge(1)?;
                    let total = match self.heap.array_of(&dst_v)? {
                        Some(a) => match &a.data {
                            ArrData::B(b) => b.len(),
                            _ => return refuse(Reason::Unmodelled, "ByteBuffer.get non-byte[]"),
                        },
                        None => {
                            return self.throw_runtime(
                                "Ljava/lang/NullPointerException;",
                                None,
                                "ByteBuffer.get(null)",
                            );
                        }
                    };
                    let (start, n) = self.nio_bb_bounds(total, off, len)?;
                    let chunk = {
                        let Some(AndroidObj::NioByteBuffer {
                            data, pos, limit, ..
                        }) = self.android_obj_by_id_mut(recv_id)
                        else {
                            return refuse(Reason::Unmodelled, "not a ByteBuffer");
                        };
                        if n > limit.saturating_sub(*pos) {
                            return self.throw_runtime(
                                "Ljava/nio/BufferUnderflowException;",
                                None,
                                "ByteBuffer.get([B)",
                            );
                        }
                        let c = data.get(*pos..*pos + n).unwrap_or(&[]).to_vec();
                        *pos += n;
                        c
                    };
                    self.charge(n as u64)?;
                    let arr = self.heap.array_mut(&dst_v)?;
                    if let ArrData::B(dst) = &mut arr.data {
                        if let Some(slot) = dst.get_mut(start..start + n) {
                            for (d, &s) in slot.iter_mut().zip(&chunk) {
                                *d = s as i8;
                            }
                        }
                    }
                    Ok(Some(this))
                })()
            }
            ("array", "(") => (|| {
                self.charge(1)?;
                let Some(AndroidObj::NioByteBuffer { data, direct, .. }) =
                    self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a ByteBuffer");
                };
                if *direct {
                    return self.throw_runtime(
                        "Ljava/lang/UnsupportedOperationException;",
                        None,
                        "ByteBuffer.array() of a direct buffer",
                    );
                }
                // A copy: later writes through the buffer do not show through.
                let signed: Vec<i8> = data.iter().map(|&b| b as i8).collect();
                self.charge(signed.len() as u64)?;
                self.heap.array("[B", ArrData::B(signed)).map(Some)
            })(),
            ("arrayOffset", "(") => Ok(Some(EvalValue::I32(0))),
            ("slice" | "duplicate", "(") => (|| {
                self.charge(1)?;
                let Some(AndroidObj::NioByteBuffer {
                    data,
                    pos,
                    limit,
                    direct,
                    little_endian,
                }) = self.android_obj_by_id(recv_id)
                else {
                    return refuse(Reason::Unmodelled, "not a ByteBuffer");
                };
                let (new_data, new_pos, new_limit, new_direct, new_le) = if name == "slice" {
                    let slice = data.get(*pos..*limit).unwrap_or(&[]).to_vec();
                    let len = slice.len();
                    (slice, 0, len, *direct, *little_endian)
                } else {
                    (data.clone(), *pos, *limit, *direct, *little_endian)
                };
                self.alloc_android_obj(
                    "Ljava/nio/ByteBuffer;",
                    AndroidObj::NioByteBuffer {
                        data: new_data,
                        pos: new_pos,
                        limit: new_limit,
                        direct: new_direct,
                        little_endian: new_le,
                    },
                )
                .map(Some)
            })(),
            ("getShort" | "getChar", "(" | "(I") => {
                let idx = args.get(1).and_then(EvalValue::as_i32);
                self.nio_bb_get_fixed(recv_id, idx, 2).map(|(b, le)| {
                    let v = if le {
                        u16::from_le_bytes([b[0], b[1]])
                    } else {
                        u16::from_be_bytes([b[0], b[1]])
                    };
                    let out = if name == "getShort" {
                        i32::from(v as i16)
                    } else {
                        i32::from(v)
                    };
                    Some(EvalValue::I32(out))
                })
            }
            ("getInt" | "getFloat", "(" | "(I") => {
                let idx = args.get(1).and_then(EvalValue::as_i32);
                self.nio_bb_get_fixed(recv_id, idx, 4).map(|(b, le)| {
                    let bits = if le {
                        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                    } else {
                        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
                    };
                    Some(EvalValue::I32(bits as i32))
                })
            }
            ("getLong" | "getDouble", "(" | "(I") => {
                let idx = args.get(1).and_then(EvalValue::as_i32);
                self.nio_bb_get_fixed(recv_id, idx, 8).map(|(b, le)| {
                    let bits = if le {
                        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
                    } else {
                        u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
                    };
                    Some(EvalValue::I64(bits as i64))
                })
            }
            ("putShort" | "putChar", "(S" | "(C" | "(IS" | "(IC") => {
                let indexed = params.starts_with("(I");
                let idx = if indexed { args.get(1)?.as_i32() } else { None };
                let v = args.get(if indexed { 2 } else { 1 })?.as_i32()? as u16;
                self.nio_bb_put_fixed(recv_id, idx, 2, |le| {
                    if le {
                        v.to_le_bytes().to_vec()
                    } else {
                        v.to_be_bytes().to_vec()
                    }
                })
                .map(|()| Some(this))
            }
            ("putInt" | "putFloat", "(I" | "(F" | "(II" | "(IF") => {
                let indexed = params.len() == 3;
                let idx = if indexed { args.get(1)?.as_i32() } else { None };
                let bits = args.get(if indexed { 2 } else { 1 })?.as_i32()? as u32;
                self.nio_bb_put_fixed(recv_id, idx, 4, |le| {
                    if le {
                        bits.to_le_bytes().to_vec()
                    } else {
                        bits.to_be_bytes().to_vec()
                    }
                })
                .map(|()| Some(this))
            }
            ("putLong" | "putDouble", "(J" | "(D" | "(IJ" | "(ID") => {
                let indexed = params.starts_with("(I");
                let idx = if indexed { args.get(1)?.as_i32() } else { None };
                let EvalValue::I64(v) = args.get(if indexed { 2 } else { 1 })? else {
                    return None;
                };
                let bits = *v as u64;
                self.nio_bb_put_fixed(recv_id, idx, 8, |le| {
                    if le {
                        bits.to_le_bytes().to_vec()
                    } else {
                        bits.to_be_bytes().to_vec()
                    }
                })
                .map(|()| Some(this))
            }
            _ => return None,
        };
        Some(res)
    }

    fn nio_bb_get_fixed(
        &mut self,
        recv_id: ObjId,
        idx: Option<i32>,
        width: usize,
    ) -> EvalResult<([u8; 8], bool)> {
        self.charge(1)?;
        let Some(AndroidObj::NioByteBuffer {
            data,
            pos,
            limit,
            little_endian,
            ..
        }) = self.android_obj_by_id_mut(recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteBuffer");
        };
        let start = if let Some(i) = idx {
            if i < 0 || (i as usize).saturating_add(width) > *limit {
                return self.throw_runtime(
                    "Ljava/lang/IndexOutOfBoundsException;",
                    None,
                    "ByteBuffer indexed get",
                );
            }
            i as usize
        } else {
            if pos.saturating_add(width) > *limit {
                return self.throw_runtime(
                    "Ljava/nio/BufferUnderflowException;",
                    None,
                    "ByteBuffer relative get",
                );
            }
            let s = *pos;
            *pos += width;
            s
        };
        let mut out = [0u8; 8];
        if let (Some(dst), Some(src)) = (out.get_mut(..width), data.get(start..start + width)) {
            dst.copy_from_slice(src);
        }
        Ok((out, *little_endian))
    }

    fn nio_bb_put_fixed(
        &mut self,
        recv_id: ObjId,
        idx: Option<i32>,
        width: usize,
        encode: impl FnOnce(bool) -> Vec<u8>,
    ) -> EvalResult<()> {
        self.charge(1)?;
        let Some(AndroidObj::NioByteBuffer {
            data,
            pos,
            limit,
            little_endian,
            ..
        }) = self.android_obj_by_id_mut(recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteBuffer");
        };
        let le = *little_endian;
        let bytes = encode(le);
        let start = if let Some(i) = idx {
            if i < 0 || (i as usize).saturating_add(width) > *limit {
                return self.throw_runtime(
                    "Ljava/lang/IndexOutOfBoundsException;",
                    None,
                    "ByteBuffer indexed put",
                );
            }
            i as usize
        } else {
            if pos.saturating_add(width) > *limit {
                return self.throw_runtime(
                    "Ljava/nio/BufferOverflowException;",
                    None,
                    "ByteBuffer relative put",
                );
            }
            let s = *pos;
            *pos += width;
            s
        };
        if let (Some(dst), Some(src)) = (data.get_mut(start..start + width), bytes.get(..width)) {
            dst.copy_from_slice(src);
        }
        Ok(())
    }

    fn nio_bb_read(
        &mut self,
        recv_id: ObjId,
        f: impl FnOnce(&[u8], usize, usize) -> i32,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::NioByteBuffer {
                data, pos, limit, ..
            }) => Ok(Some(EvalValue::I32(f(data, *pos, *limit)))),
            _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
        }
    }

    fn nio_bb_set_mark(&mut self, recv_id: ObjId, is_pos: bool, v: i32) -> EvalResult<()> {
        self.charge(1)?;
        let Some(AndroidObj::NioByteBuffer {
            data, pos, limit, ..
        }) = self.android_obj_by_id_mut(recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteBuffer");
        };
        let bad = if is_pos {
            v < 0 || v as usize > *limit
        } else {
            v < 0 || v as usize > data.len()
        };
        if bad {
            return self.throw_runtime(
                "Ljava/lang/IllegalArgumentException;",
                None,
                "ByteBuffer position/limit",
            );
        }
        let v = v as usize;
        if is_pos {
            *pos = v;
        } else {
            *limit = v;
            if *pos > v {
                *pos = v;
            }
        }
        Ok(())
    }

    fn nio_bb_bounds(
        &mut self,
        total: usize,
        off: Option<i32>,
        len: Option<i32>,
    ) -> EvalResult<(usize, usize)> {
        match (off, len) {
            (Some(off), Some(len)) => {
                if off < 0 || len < 0 || off as usize > total || len as usize > total - off as usize
                {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "ByteBuffer bounds",
                    );
                }
                Ok((off as usize, len as usize))
            }
            _ => Ok((0, total)),
        }
    }

    fn nio_bb_slice_arg(
        &mut self,
        src_v: &EvalValue,
        off: Option<i32>,
        len: Option<i32>,
    ) -> EvalResult<Vec<u8>> {
        let bytes: Vec<u8> = match self.heap.array_of(src_v)? {
            Some(a) => match &a.data {
                ArrData::B(b) => b.iter().map(|&x| x as u8).collect(),
                _ => return refuse(Reason::Unmodelled, "ByteBuffer.put non-byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "ByteBuffer.put(null)",
                );
            }
        };
        let (start, n) = self.nio_bb_bounds(bytes.len(), off, len)?;
        Ok(bytes.get(start..start + n).unwrap_or(&[]).to_vec())
    }

    fn nio_bb_put(&mut self, recv_id: ObjId, src: &[u8]) -> EvalResult<()> {
        self.charge(1u64.saturating_add(src.len() as u64))?;
        let Some(AndroidObj::NioByteBuffer {
            data, pos, limit, ..
        }) = self.android_obj_by_id_mut(recv_id)
        else {
            return refuse(Reason::Unmodelled, "not a ByteBuffer");
        };
        if src.len() > limit.saturating_sub(*pos) {
            return self.throw_runtime(
                "Ljava/nio/BufferOverflowException;",
                None,
                "ByteBuffer.put",
            );
        }
        if let Some(slot) = data.get_mut(*pos..*pos + src.len()) {
            slot.copy_from_slice(src);
        }
        *pos += src.len();
        Ok(())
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
                            // `decode(...).toString()` is all callers read: answer the text as a
                            // `String` (a `CharSequence`, like the real `CharBuffer`).
                            self.charge(units.len() as u64)?;
                            self.heap.string(units).map(Some)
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

/// Length of an RFC 1952 gzip member header (`ID1 ID2 CM FLG MTIME XFL OS` + optional
/// FEXTRA/FNAME/FCOMMENT/FHCRC), with libcore's error messages for bad magic/method.
fn gzip_header_len(b: &[u8]) -> Result<usize, &'static str> {
    let &[id1, id2, cm, flg, ..] = b.get(..10).ok_or("Unexpected end of ZLIB input stream")? else {
        return Err("Unexpected end of ZLIB input stream");
    };
    if id1 != 0x1f || id2 != 0x8b {
        return Err("Not in GZIP format");
    }
    if cm != 8 {
        return Err("Unsupported compression method");
    }
    let mut i = 10usize;
    if flg & 0x04 != 0 {
        let &[lo, hi] = b
            .get(i..i + 2)
            .ok_or("Unexpected end of ZLIB input stream")?
        else {
            return Err("Unexpected end of ZLIB input stream");
        };
        i += 2 + usize::from(u16::from_le_bytes([lo, hi]));
    }
    for bit in [0x08u8, 0x10] {
        if flg & bit != 0 {
            let z = b
                .get(i..)
                .and_then(|r| r.iter().position(|&c| c == 0))
                .ok_or("Unexpected end of ZLIB input stream")?;
            i += z + 1;
        }
    }
    if flg & 0x02 != 0 {
        i += 2;
    }
    if i > b.len() {
        return Err("Unexpected end of ZLIB input stream");
    }
    Ok(i)
}
