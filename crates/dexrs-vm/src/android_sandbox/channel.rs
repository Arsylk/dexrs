//! `java.io.RandomAccessFile`, `java.nio.channels.FileChannel` (from `RandomAccessFile`,
//! `FileInputStream`, `FileOutputStream`) and `java.nio.channels.FileLock` models over the
//! sandbox VFS. The sandbox is single-process, so every lock request is granted immediately.

use super::{
    AndroidObj, ArrData, EvalResult, EvalValue, Evaluator, ObjId, Reason, Refusal, refuse,
};

use super::files::is_device;
use crate::procfs::Errno;
use crate::registry::support::{IAE, arg, long};

const RAF: &str = "Ljava/io/RandomAccessFile;";
const CHANNEL: &str = "Ljava/nio/channels/FileChannel;";
const LOCK: &str = "Ljava/nio/channels/FileLock;";

impl Evaluator<'_, '_> {
    /// `RandomAccessFile(File|String, String mode)`: `"r"` requires an existing regular file
    /// (`FileNotFoundException` otherwise); `"rw"`/`"rws"`/`"rwd"` create an empty file when
    /// missing. Any other mode throws `IllegalArgumentException` like libcore.
    pub(super) fn handle_random_access_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "RandomAccessFile.<init> receiver",
        ))?;
        if !matches!(
            desc,
            "(Ljava/io/File;Ljava/lang/String;)V" | "(Ljava/lang/String;Ljava/lang/String;)V"
        ) {
            return refuse(Reason::Unmodelled, "RandomAccessFile constructor");
        }
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "RandomAccessFile.<init> path",
        ))?;
        let mode_arg = args.get(2).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "RandomAccessFile.<init> mode",
        ))?;
        let raw_path = self.read_path_arg(&path_arg, "RandomAccessFile(null)")?;
        let mode = self.read_str_req(&mode_arg, "RandomAccessFile(path, null)")?;
        let writable = match mode.as_str() {
            "r" => false,
            "rw" | "rws" | "rwd" => true,
            _ => {
                let msg = format!("Invalid mode \"{mode}\"");
                return self.throw_runtime(
                    "Ljava/lang/IllegalArgumentException;",
                    Some(&msg),
                    "RandomAccessFile bad mode",
                );
            }
        };
        let norm = self.resolve_vfs_path(&raw_path);
        let stored = self
            .sandbox
            .as_ref()
            .is_some_and(|sb| !crate::is_env_path(&norm) && sb.vfs.is_file(&norm));
        let mut fixed = None;
        if writable {
            if let Some(e) = self.output_error(&norm) {
                return self.throw_open_error(&raw_path, e);
            }
        } else if !stored {
            match self.file_bytes(&norm)? {
                Ok(bytes) => fixed = Some(bytes),
                Err(e) => return self.throw_open_error(&raw_path, e),
            }
        }
        if writable && !stored && !is_device(&norm) {
            if let Some(sb) = self.sandbox.as_mut() {
                if let Err(r) = sb.vfs.write_bytes(&norm, &[], false) {
                    if r.reason == Reason::Throws {
                        return self.throw_open_error(&raw_path, Errno::ENOTDIR);
                    }
                    return Err(r);
                }
            }
        }
        self.init_android_obj(
            &recv,
            RAF,
            AndroidObj::RandomAccessFile {
                path: norm,
                fixed,
                pos: 0,
                writable,
                closed: false,
            },
        )?;
        Ok(None)
    }

    fn raf_state(&self, recv_id: ObjId) -> EvalResult<(String, usize, bool, bool)> {
        match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::RandomAccessFile {
                path,
                pos,
                writable,
                closed,
                ..
            }) => Ok((path.clone(), *pos, *writable, *closed)),
            _ => refuse(Reason::Unmodelled, "not a RandomAccessFile"),
        }
    }

    fn raf_set_pos(&mut self, recv_id: ObjId, new_pos: usize) {
        if let Some(AndroidObj::RandomAccessFile { pos, .. }) = self.android_obj_by_id_mut(recv_id)
        {
            *pos = new_pos;
        }
    }

    fn raf_bytes(&self, path: &str) -> Vec<u8> {
        self.sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.read_rc(path))
            .map(|b| b.to_vec())
            .unwrap_or_default()
    }

    /// The length of what the open file `owner` reads.
    fn raf_len(&self, owner: ObjId) -> usize {
        match self.android_obj_by_id(owner) {
            Some(AndroidObj::RandomAccessFile {
                fixed: Some(bytes), ..
            }) => bytes.len(),
            Some(AndroidObj::RandomAccessFile { path, .. }) => self
                .sandbox
                .as_ref()
                .map_or(0, |sb| sb.vfs.length(path) as usize),
            _ => 0,
        }
    }

    /// At most `n` bytes at `at` of the open file `owner`.
    fn raf_slice(&self, owner: ObjId, at: usize, n: usize) -> Vec<u8> {
        match self.android_obj_by_id(owner) {
            Some(AndroidObj::RandomAccessFile {
                fixed: Some(bytes), ..
            }) => {
                let from = at.min(bytes.len());
                let to = from.saturating_add(n).min(bytes.len());
                bytes.get(from..to).unwrap_or_default().to_vec()
            }
            Some(AndroidObj::RandomAccessFile { path, .. }) => self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.vfs.read_at(path, at, n))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn raf_open_check(&mut self, closed: bool) -> EvalResult<Option<EvalValue>> {
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream Closed"),
                "RandomAccessFile closed",
            );
        }
        Ok(None)
    }

    /// Flushes dirty `MappedFile` regions (for `path_filter`, or all when `None`) back into
    /// `SandboxVfs` via `write_at`.
    pub(crate) fn flush_mapped_files_for_path(&mut self, path_filter: Option<&str>) {
        let dirty_arrays = self.heap.take_dirty_region_arrays();
        let pending = {
            let Some(sb) = self.sandbox.as_mut() else {
                return;
            };
            for arr_id in dirty_arrays {
                sb.regions.mark_dirty_full(arr_id);
            }
            if sb.regions.is_empty() {
                return;
            }
            let filter_norm = path_filter.map(|p| sb.vfs.resolve_path(p));
            let mut out = Vec::new();
            for (&id, entry) in sb.regions.iter_mut() {
                if entry.detached || entry.generation == entry.vfs_synced_generation {
                    continue;
                }
                if let crate::region::RegionBacking::MappedFile { path, file_offset } =
                    &entry.backing
                {
                    if filter_norm.as_deref().is_some_and(|f| f != path) {
                        continue;
                    }
                    entry.vfs_synced_generation = entry.generation;
                    out.push((
                        id,
                        entry.backing_array,
                        path.clone(),
                        *file_offset,
                        entry.len,
                    ));
                }
            }
            out
        };
        for (_id, backing_array, path, file_offset, len) in pending {
            let bytes = match self.heap.get(backing_array) {
                Some(crate::value::Obj::Array(arr)) => match &arr.data {
                    ArrData::B(v) => v
                        .get(..len.min(v.len()))
                        .unwrap_or_default()
                        .iter()
                        .map(|&b| b as u8)
                        .collect::<Vec<u8>>(),
                    _ => continue,
                },
                _ => continue,
            };
            if let Some(sb) = self.sandbox.as_mut() {
                let _ = sb.vfs.write_at(&path, file_offset as usize, &bytes);
            }
        }
    }

    /// Flushes a specific `MappedFile` region (or byte sub-range `[start, end)`) for `force()`.
    pub(crate) fn flush_mapped_file_region(
        &mut self,
        backing_array: ObjId,
        sub_range: Option<(usize, usize)>,
    ) -> EvalResult<()> {
        let info = {
            let Some(sb) = self.sandbox.as_mut() else {
                return Ok(());
            };
            let Some(id) = sb.regions.lookup_by_array(backing_array) else {
                return Ok(());
            };
            let Some(entry) = sb.regions.get_mut(id) else {
                return Ok(());
            };
            if entry.detached {
                return Ok(());
            }
            let crate::region::RegionBacking::MappedFile { path, file_offset } = &entry.backing
            else {
                return Ok(());
            };
            if sub_range.is_none() {
                entry.vfs_synced_generation = entry.generation;
            }
            (path.clone(), *file_offset, entry.len)
        };
        let (path, file_offset, len) = info;
        let (start, end) = sub_range.unwrap_or((0, len));
        let start = start.min(len);
        let end = end.min(len);
        if start >= end {
            return Ok(());
        }
        let bytes = match self.heap.get(backing_array) {
            Some(crate::value::Obj::Array(arr)) => match &arr.data {
                ArrData::B(v) => {
                    let s = start.min(v.len());
                    let e = end.min(v.len());
                    v.get(s..e)
                        .unwrap_or_default()
                        .iter()
                        .map(|&b| b as u8)
                        .collect::<Vec<u8>>()
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        if let Some(sb) = self.sandbox.as_mut() {
            sb.vfs
                .write_at(&path, file_offset as usize + start, &bytes)?;
        }
        Ok(())
    }

    /// Reloads all non-detached `MappedFile` regions from `SandboxVfs` after native calls return.
    pub(crate) fn reload_mapped_files(&mut self) {
        let items: Vec<(u32, ObjId, Vec<u8>)> = {
            let Some(sb) = self.sandbox.as_ref() else {
                return;
            };
            if sb.regions.is_empty() {
                return;
            }
            let mut out = Vec::new();
            for (&id, entry) in sb.regions.iter() {
                if entry.detached {
                    continue;
                }
                if let crate::region::RegionBacking::MappedFile { path, file_offset } =
                    &entry.backing
                {
                    if let Some(bytes) = sb.vfs.read_at(path, *file_offset as usize, entry.len) {
                        out.push((id, entry.backing_array, bytes));
                    }
                }
            }
            out
        };
        let mut changed_ids = Vec::new();
        for (id, backing_array, bytes) in items {
            if let Some(crate::value::Obj::Array(arr)) = self.heap.get_mut(backing_array) {
                if let ArrData::B(dst) = &mut arr.data {
                    let n = bytes.len().min(dst.len());
                    let mut changed = false;
                    if let (Some(dst_slice), Some(src_slice)) = (dst.get_mut(..n), bytes.get(..n)) {
                        for (d, &s) in dst_slice.iter_mut().zip(src_slice) {
                            let s_i8 = s as i8;
                            if *d != s_i8 {
                                *d = s_i8;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        changed_ids.push(id);
                    }
                }
            }
        }
        if !changed_ids.is_empty() {
            if let Some(sb) = self.sandbox.as_mut() {
                for id in changed_ids {
                    if let Some(entry) = sb.regions.get_mut(id) {
                        if entry.jni_exported && entry.len > 0 {
                            entry.dirty_ranges.clear();
                            entry.dirty_ranges.push((0, entry.len));
                            entry.generation = entry.generation.saturating_add(1);
                            entry.vfs_synced_generation = entry.generation;
                        }
                    }
                }
            }
        }
    }

    fn channel_path(&self, owner: ObjId) -> Option<String> {
        match self.android_obj_by_id(owner) {
            Some(
                AndroidObj::RandomAccessFile {
                    path, fixed: None, ..
                }
                | AndroidObj::FileInputStream { path, .. }
                | AndroidObj::FileOutputStream { path, .. },
            ) => Some(path.clone()),
            _ => None,
        }
    }

    /// Reads up to `want` bytes at the file pointer, advancing it; `None` at EOF.
    fn raf_read_bytes(&mut self, recv_id: ObjId, want: usize) -> EvalResult<Option<Vec<u8>>> {
        let (path, pos, _, closed) = self.raf_state(recv_id)?;
        self.raf_open_check(closed)?;
        self.flush_mapped_files_for_path(Some(&path));
        let len = self.raf_len(recv_id);
        if pos >= len {
            return Ok(if want == 0 { Some(Vec::new()) } else { None });
        }
        let n = want.min(len - pos);
        self.charge(n as u64)?;
        let out = self.raf_slice(recv_id, pos, n);
        self.raf_set_pos(recv_id, pos + out.len());
        Ok(Some(out))
    }

    /// Writes `bytes` at the file pointer (extending the file as needed), advancing it.
    fn raf_write_bytes(&mut self, recv_id: ObjId, bytes: &[u8]) -> EvalResult<Option<EvalValue>> {
        let (path, pos, writable, closed) = self.raf_state(recv_id)?;
        self.raf_open_check(closed)?;
        if !writable {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Bad file descriptor"),
                "RandomAccessFile read-only write",
            );
        }
        self.charge(1u64.saturating_add(bytes.len() as u64))?;
        if is_device(&path) {
            return Ok(None);
        }
        self.flush_mapped_files_for_path(Some(&path));
        let mut data = self.raf_bytes(&path);
        let end = pos.saturating_add(bytes.len());
        if data.len() < end {
            data.resize(end, 0);
        }
        if let Some(dst) = data.get_mut(pos..end) {
            dst.copy_from_slice(bytes);
        }
        if let Some(sb) = self.sandbox.as_mut() {
            if let Err(r) = sb.vfs.write_bytes(&path, &data, false) {
                if r.reason == Reason::Throws {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(r.detail),
                        "RandomAccessFile write failed",
                    );
                }
                return Err(r);
            }
        }
        self.raf_set_pos(recv_id, end);
        Ok(None)
    }

    /// `read([B)` / `read([BII)` / `readFully(...)` into a Java `byte[]`.
    fn raf_read_into(
        &mut self,
        recv_id: ObjId,
        buf_arg: &EvalValue,
        off_len: Option<(i32, i32)>,
        fully: bool,
    ) -> EvalResult<Option<EvalValue>> {
        let total = match self.heap.array_of(buf_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(b) => b.len(),
                _ => return refuse(Reason::Unmodelled, "RandomAccessFile.read expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "RandomAccessFile.read(null)",
                );
            }
        };
        let (start, want) = match off_len {
            None => (0usize, total),
            Some((off, len)) => {
                if off < 0 || len < 0 || (off as usize).saturating_add(len as usize) > total {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "RandomAccessFile.read range",
                    );
                }
                (off as usize, len as usize)
            }
        };
        let (_, pos, _, closed) = self.raf_state(recv_id)?;
        self.raf_open_check(closed)?;
        if want == 0 {
            return Ok(if fully { None } else { Some(EvalValue::I32(0)) });
        }
        let avail = self.raf_len(recv_id).saturating_sub(pos);
        if fully && avail < want {
            // libcore reads what is there, then throws.
            self.raf_set_pos(recv_id, pos + avail);
            return self.throw_runtime(
                "Ljava/io/EOFException;",
                None,
                "RandomAccessFile.readFully EOF",
            );
        }
        let Some(bytes) = self.raf_read_bytes(recv_id, want)? else {
            return Ok(Some(EvalValue::I32(-1)));
        };
        let arr_mut = self.heap.array_mut(buf_arg)?;
        let ArrData::B(dst) = &mut arr_mut.data else {
            return refuse(Reason::Unmodelled, "RandomAccessFile.read expected byte[]");
        };
        if let Some(dst_slice) = dst.get_mut(start..start + bytes.len()) {
            for (d, &s) in dst_slice.iter_mut().zip(&bytes) {
                *d = s as i8;
            }
        }
        Ok(if fully {
            None
        } else {
            Some(EvalValue::I32(bytes.len() as i32))
        })
    }

    fn raf_read_exact(&mut self, recv_id: ObjId, n: usize) -> EvalResult<Result<Vec<u8>, ()>> {
        match self.raf_read_bytes(recv_id, n)? {
            Some(b) if b.len() == n => Ok(Ok(b)),
            _ => Ok(Err(())),
        }
    }

    pub(super) fn try_random_access_file_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        Some(match (name, desc) {
            ("getChannel", "()Ljava/nio/channels/FileChannel;") => self.alloc_file_channel(recv_id),
            ("length", "()J") => (|| {
                self.charge(1)?;
                let (_, _, _, closed) = self.raf_state(recv_id)?;
                self.raf_open_check(closed)?;
                Ok(Some(EvalValue::I64(self.raf_len(recv_id) as i64)))
            })(),
            ("getFilePointer", "()J") => (|| {
                self.charge(1)?;
                let (_, pos, _, closed) = self.raf_state(recv_id)?;
                self.raf_open_check(closed)?;
                Ok(Some(EvalValue::I64(pos as i64)))
            })(),
            ("seek", "(J)V") => {
                let p = args.get(1)?.as_i64()?;
                (|| {
                    self.charge(1)?;
                    let (_, _, _, closed) = self.raf_state(recv_id)?;
                    self.raf_open_check(closed)?;
                    if p < 0 {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("offset < 0"),
                            "RandomAccessFile.seek negative",
                        );
                    }
                    self.raf_set_pos(recv_id, p as usize);
                    Ok(None)
                })()
            }
            ("setLength", "(J)V") => {
                let l = args.get(1)?.as_i64()?;
                (|| {
                    self.charge(1)?;
                    let (path, pos, writable, closed) = self.raf_state(recv_id)?;
                    self.raf_open_check(closed)?;
                    if !writable || l < 0 {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("setLength failed"),
                            "RandomAccessFile.setLength",
                        );
                    }
                    let mut data = self.raf_bytes(&path);
                    data.resize(l as usize, 0);
                    self.charge(data.len() as u64)?;
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.vfs.write_bytes(&path, &data, false)?;
                    }
                    if pos > l as usize {
                        self.raf_set_pos(recv_id, l as usize);
                    }
                    Ok(None)
                })()
            }
            ("read", "()I") => (|| {
                self.charge(1)?;
                Ok(Some(EvalValue::I32(
                    match self.raf_read_bytes(recv_id, 1)? {
                        Some(b) => b.first().map_or(-1, |&x| i32::from(x)),
                        None => -1,
                    },
                )))
            })(),
            ("read", "([B)I") => {
                let buf = args.get(1)?.clone();
                self.raf_read_into(recv_id, &buf, None, false)
            }
            ("read", "([BII)I") => {
                let buf = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                self.raf_read_into(recv_id, &buf, Some((off, len)), false)
            }
            ("readFully", "([B)V") => {
                let buf = args.get(1)?.clone();
                self.raf_read_into(recv_id, &buf, None, true)
            }
            ("readFully", "([BII)V") => {
                let buf = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                self.raf_read_into(recv_id, &buf, Some((off, len)), true)
            }
            (
                "readByte" | "readUnsignedByte" | "readBoolean" | "readShort" | "readUnsignedShort"
                | "readChar",
                _,
            )
            | ("readInt", "()I")
            | ("readLong", "()J") => {
                let n = match name {
                    "readByte" | "readUnsignedByte" | "readBoolean" => 1,
                    "readShort" | "readUnsignedShort" | "readChar" => 2,
                    "readInt" => 4,
                    _ => 8,
                };
                (|| {
                    self.charge(1)?;
                    let Ok(b) = self.raf_read_exact(recv_id, n)? else {
                        return self.throw_runtime(
                            "Ljava/io/EOFException;",
                            None,
                            "RandomAccessFile read EOF",
                        );
                    };
                    let v = b.iter().fold(0u64, |acc, &x| (acc << 8) | u64::from(x));
                    let b0 = b.first().copied().unwrap_or(0);
                    Ok(Some(match name {
                        "readByte" => EvalValue::I32(i32::from(b0 as i8)),
                        "readUnsignedByte" => EvalValue::I32(i32::from(b0)),
                        "readBoolean" => EvalValue::boolean(b0 != 0),
                        "readShort" => EvalValue::I32(i32::from(v as u16 as i16)),
                        "readUnsignedShort" | "readChar" => EvalValue::I32(v as u16 as i32),
                        "readInt" => EvalValue::I32(v as u32 as i32),
                        _ => EvalValue::I64(v as i64),
                    }))
                })()
            }
            ("write", "(I)V") => {
                let b = args.get(1)?.as_i32()?;
                self.raf_write_bytes(recv_id, &[b as u8])
            }
            ("write", "([B)V") => {
                let arr = args.get(1)?.clone();
                (|| {
                    let bytes = self.read_byte_array_slice(&arr, None, None)?;
                    self.raf_write_bytes(recv_id, &bytes)
                })()
            }
            ("write", "([BII)V") => {
                let arr = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                (|| {
                    let bytes = self.read_byte_array_slice(&arr, Some(off), Some(len))?;
                    self.raf_write_bytes(recv_id, &bytes)
                })()
            }
            ("writeInt", "(I)V") => {
                let v = args.get(1)?.as_i32()?;
                self.raf_write_bytes(recv_id, &v.to_be_bytes())
            }
            ("writeLong", "(J)V") => {
                let v = args.get(1)?.as_i64()?;
                self.raf_write_bytes(recv_id, &v.to_be_bytes())
            }
            ("close", "()V") => (|| {
                self.charge(1)?;
                if let Some(AndroidObj::RandomAccessFile { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })(),
            _ => return None,
        })
    }

    /// `getChannel()` on a `RandomAccessFile`, `FileInputStream` or `FileOutputStream`.
    pub(super) fn alloc_file_channel(&mut self, owner: ObjId) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        self.alloc_android_obj(
            CHANNEL,
            AndroidObj::FileChannel {
                owner,
                closed: false,
            },
        )
        .map(Some)
    }

    /// `(size, position)` of the stream backing a channel.
    fn channel_size_pos(&self, owner: ObjId) -> EvalResult<(usize, usize)> {
        match self.android_obj_by_id(owner) {
            Some(AndroidObj::RandomAccessFile { pos, .. }) => Ok((self.raf_len(owner), *pos)),
            Some(AndroidObj::FileInputStream { data, pos, .. }) => Ok((data.len(), *pos)),
            Some(AndroidObj::FileOutputStream { path, .. }) => {
                let len = self.raf_bytes(path).len();
                Ok((len, len))
            }
            _ => refuse(Reason::Unmodelled, "FileChannel owner"),
        }
    }

    fn channel_state(&self, recv_id: ObjId) -> EvalResult<(ObjId, bool)> {
        match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::FileChannel { owner, closed }) => Ok((*owner, *closed)),
            _ => refuse(Reason::Unmodelled, "not a FileChannel"),
        }
    }

    fn channel_open_check(&mut self, closed: bool) -> EvalResult<Option<EvalValue>> {
        if closed {
            return self.throw_runtime(
                "Ljava/nio/channels/ClosedChannelException;",
                None,
                "FileChannel closed",
            );
        }
        Ok(None)
    }

    pub(super) fn try_file_channel_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        Some(match (name, desc) {
            ("size", "()J") => (|| {
                self.charge(1)?;
                let (owner, closed) = self.channel_state(recv_id)?;
                self.channel_open_check(closed)?;
                if let Some(p) = self.channel_path(owner) {
                    self.flush_mapped_files_for_path(Some(&p));
                }
                let (size, _) = self.channel_size_pos(owner)?;
                Ok(Some(EvalValue::I64(size as i64)))
            })(),
            ("position", "()J") => (|| {
                self.charge(1)?;
                let (owner, closed) = self.channel_state(recv_id)?;
                self.channel_open_check(closed)?;
                let (_, pos) = self.channel_size_pos(owner)?;
                Ok(Some(EvalValue::I64(pos as i64)))
            })(),
            ("position", "(J)Ljava/nio/channels/FileChannel;") => {
                let p = args.get(1)?.as_i64()?;
                let recv = args.first()?.clone();
                (|| {
                    self.charge(1)?;
                    let (owner, closed) = self.channel_state(recv_id)?;
                    self.channel_open_check(closed)?;
                    if p < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            None,
                            "FileChannel.position negative",
                        );
                    }
                    match self.android_obj_by_id_mut(owner) {
                        Some(
                            AndroidObj::RandomAccessFile { pos, .. }
                            | AndroidObj::FileInputStream { pos, .. },
                        ) => *pos = p as usize,
                        _ => return refuse(Reason::Unmodelled, "FileChannel.position owner"),
                    }
                    Ok(Some(recv))
                })()
            }
            ("read" | "write", "(Ljava/nio/ByteBuffer;)I" | "(Ljava/nio/ByteBuffer;J)I") => {
                self.channel_transfer(recv_id, name, args)
            }
            ("map", _) => self.channel_map(recv_id, args),
            ("transferTo", "(JJLjava/nio/channels/WritableByteChannel;)J") => {
                self.channel_transfer_to(recv_id, args)
            }
            (
                "lock" | "tryLock",
                "()Ljava/nio/channels/FileLock;" | "(JJZ)Ljava/nio/channels/FileLock;",
            ) => {
                let shared = desc.starts_with("(JJZ)")
                    && args
                        .get(3)
                        .and_then(EvalValue::as_i32)
                        .is_some_and(|b| b != 0);
                (|| {
                    self.charge(1)?;
                    let (_, closed) = self.channel_state(recv_id)?;
                    self.channel_open_check(closed)?;
                    self.alloc_android_obj(
                        LOCK,
                        AndroidObj::FileLock {
                            channel: recv_id,
                            valid: true,
                            shared,
                        },
                    )
                    .map(Some)
                })()
            }
            ("force", "(Z)V") => self.charge(1).map(|()| None),
            ("isOpen", "()Z") => (|| {
                self.charge(1)?;
                let (_, closed) = self.channel_state(recv_id)?;
                Ok(Some(EvalValue::boolean(!closed)))
            })(),
            ("close", "()V") => (|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileChannel { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })(),
            _ => return None,
        })
    }

    /// `n` bytes at `at` of the stream a channel belongs to, fewer at its end.
    fn channel_bytes(&self, owner: ObjId, at: usize, n: usize) -> EvalResult<Vec<u8>> {
        let slice = |data: &[u8]| {
            let from = at.min(data.len());
            let to = from.saturating_add(n).min(data.len());
            data.get(from..to).unwrap_or(&[]).to_vec()
        };
        match self.android_obj_by_id(owner) {
            Some(AndroidObj::RandomAccessFile { .. }) => Ok(self.raf_slice(owner, at, n)),
            Some(AndroidObj::FileInputStream { data, .. }) => Ok(slice(data)),
            _ => refuse(Reason::Unmodelled, "read of a write-only FileChannel"),
        }
    }

    /// Moves the position of the stream a channel belongs to.
    fn set_channel_pos(&mut self, owner: ObjId, to: usize) {
        if let Some(
            AndroidObj::RandomAccessFile { pos, .. } | AndroidObj::FileInputStream { pos, .. },
        ) = self.android_obj_by_id_mut(owner)
        {
            *pos = to;
        }
    }

    /// `FileChannel.read` and `write` of a `ByteBuffer`, at the channel's position or at an
    /// explicit one, which leaves the channel's alone.
    fn channel_transfer(
        &mut self,
        recv_id: ObjId,
        name: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let (owner, closed) = self.channel_state(recv_id)?;
        self.channel_open_check(closed)?;
        if let Some(p) = self.channel_path(owner) {
            self.flush_mapped_files_for_path(Some(&p));
        }
        let buf = arg(args, 1);
        let (size, pos) = self.channel_size_pos(owner)?;
        let at = match args.get(2) {
            None => pos,
            Some(_) => match usize::try_from(long(args, 2)?) {
                Ok(at) => at,
                Err(_) => return self.throw_java(IAE, Some("Negative position")),
            },
        };
        let absolute = args.len() > 2;
        if name == "read" {
            let room = self.buffer_room(&buf)?;
            if room == 0 {
                return Ok(Some(EvalValue::I32(0)));
            }
            if at >= size {
                return Ok(Some(EvalValue::I32(-1)));
            }
            let bytes = self.channel_bytes(owner, at, room)?;
            self.buffer_fill(&buf, &bytes)?;
            if !absolute {
                self.set_channel_pos(owner, at + bytes.len());
            }
            return Ok(Some(EvalValue::I32(bytes.len() as i32)));
        }
        let bytes = self.buffer_drain(&buf)?;
        self.channel_write(owner, at, &bytes)?;
        if absolute {
            self.set_channel_pos(owner, pos);
        }
        Ok(Some(EvalValue::I32(bytes.len() as i32)))
    }

    fn channel_write(&mut self, owner: ObjId, at: usize, bytes: &[u8]) -> EvalResult<()> {
        match self.android_obj_by_id(owner) {
            Some(AndroidObj::RandomAccessFile { .. }) => {
                self.raf_set_pos(owner, at);
                self.raf_write_bytes(owner, bytes).map(|_| ())
            }
            Some(AndroidObj::FileOutputStream { path, .. }) => {
                let path = path.clone();
                if at != self.raf_bytes(&path).len() {
                    return refuse(Reason::Unmodelled, "FileChannel.write before the end");
                }
                self.charge(bytes.len() as u64)?;
                match &mut self.sandbox {
                    Some(sb) => sb.vfs.write_bytes(&path, bytes, true),
                    None => refuse(Reason::Unmodelled, "FileChannel without a sandbox"),
                }
            }
            _ => self.throw_java("Ljava/nio/channels/NonWritableChannelException;", None),
        }
    }

    /// `FileChannel.map`: supports `READ_ONLY`, `PRIVATE` (COW snapshot), and `READ_WRITE`
    /// (registered in `RegionTable` as `RegionBacking::MappedFile`).
    fn channel_map(&mut self, recv_id: ObjId, args: &[EvalValue]) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let (owner, closed) = self.channel_state(recv_id)?;
        self.channel_open_check(closed)?;
        let mode_str = String::from_utf16_lossy(&self.display(&arg(args, 1))?);
        let region = (
            usize::try_from(long(args, 2)?),
            usize::try_from(long(args, 3)?),
        );
        let (Ok(at), Ok(n)) = region else {
            return self.throw_java(IAE, Some("Negative position or size"));
        };
        if n > i32::MAX as usize {
            return self.throw_java(IAE, Some("Size exceeds Integer.MAX_VALUE"));
        }
        match mode_str.as_str() {
            "READ_ONLY" => {
                if let Some(p) = self.channel_path(owner) {
                    self.flush_mapped_files_for_path(Some(&p));
                }
                let bytes = self.channel_bytes(owner, at, n)?;
                if bytes.len() < n {
                    return self.throw_java(
                        "Ljava/io/IOException;",
                        Some("Channel not open for writing - cannot extend file to required size"),
                    );
                }
                let buf = self.new_external_direct_buffer(&bytes)?;
                self.java_call(&buf, "asReadOnlyBuffer", "()Ljava/nio/ByteBuffer;", &[])
            }
            "PRIVATE" | "READ_WRITE" => {
                let writable_path = match self.android_obj_by_id(owner) {
                    Some(
                        AndroidObj::RandomAccessFile {
                            path,
                            fixed: None,
                            writable: true,
                            ..
                        }
                        | AndroidObj::FileOutputStream { path, .. },
                    ) => Some(path.clone()),
                    Some(AndroidObj::RandomAccessFile { fixed: Some(_), .. }) => {
                        return refuse(
                            Reason::Unmodelled,
                            "FileChannel.map(READ_WRITE) on fixed resource",
                        );
                    }
                    _ => None,
                };
                let Some(path) = writable_path else {
                    return self
                        .throw_java("Ljava/nio/channels/NonWritableChannelException;", None);
                };
                self.flush_mapped_files_for_path(Some(&path));
                if n > 0 {
                    let end = at
                        .checked_add(n)
                        .ok_or_else(|| Refusal::new(Reason::Budget, "map offset overflow"))?;
                    let cur_len = self
                        .sandbox
                        .as_ref()
                        .map_or(0, |sb| sb.vfs.length(&path) as usize);
                    if cur_len < end {
                        if let Some(sb) = self.sandbox.as_mut() {
                            sb.vfs.write_at(&path, end - 1, &[0])?;
                        }
                    }
                }
                let bytes = if n == 0 {
                    Vec::new()
                } else {
                    self.sandbox
                        .as_ref()
                        .and_then(|sb| sb.vfs.read_at(&path, at, n))
                        .unwrap_or_else(|| vec![0u8; n])
                };
                let buf = self.new_external_direct_buffer(&bytes)?;
                if mode_str == "READ_WRITE" {
                    if let EvalValue::Ref(buf_id) = &buf {
                        if let Some((arr_id, full_len, _, _, _)) = self.direct_buffer_info(*buf_id)
                        {
                            if let Some(sb) = self.sandbox.as_mut() {
                                sb.regions.bind_vm_array(
                                    arr_id,
                                    full_len,
                                    false,
                                    crate::region::RegionBacking::MappedFile {
                                        path,
                                        file_offset: at as u64,
                                    },
                                )?;
                            }
                            self.heap.watch_region_array(arr_id);
                        }
                    }
                }
                Ok(Some(buf))
            }
            _ => refuse(Reason::Unmodelled, "unknown FileChannel.MapMode"),
        }
    }

    /// `FileChannel.transferTo(position, count, target)`.
    fn channel_transfer_to(
        &mut self,
        recv_id: ObjId,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let (owner, closed) = self.channel_state(recv_id)?;
        self.channel_open_check(closed)?;
        let region = (
            usize::try_from(long(args, 1)?),
            usize::try_from(long(args, 2)?),
        );
        let (Ok(at), Ok(n)) = region else {
            return self.throw_java(IAE, None);
        };
        let bytes = self.channel_bytes(owner, at, n)?;
        let count = bytes.len() as i64;
        let buf = self.new_byte_buffer(&bytes, false)?;
        self.java_call(&arg(args, 3), "write", "(Ljava/nio/ByteBuffer;)I", &[buf])?;
        Ok(Some(EvalValue::I64(count)))
    }

    pub(super) fn try_file_lock_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        Some(match (name, desc) {
            ("release" | "close", "()V") => (|| {
                self.charge(1)?;
                if let Some(AndroidObj::FileLock { valid, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *valid = false;
                }
                Ok(None)
            })(),
            ("isValid", "()Z") => (|| {
                self.charge(1)?;
                let v = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::FileLock { valid: true, .. })
                );
                Ok(Some(EvalValue::boolean(v)))
            })(),
            ("isShared", "()Z") => (|| {
                self.charge(1)?;
                let v = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::FileLock { shared: true, .. })
                );
                Ok(Some(EvalValue::boolean(v)))
            })(),
            ("channel", "()Ljava/nio/channels/FileChannel;") => (|| {
                self.charge(1)?;
                match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::FileLock { channel, .. }) => {
                        Ok(Some(EvalValue::Ref(*channel)))
                    }
                    _ => refuse(Reason::Unmodelled, "not a FileLock"),
                }
            })(),
            _ => return None,
        })
    }
}
