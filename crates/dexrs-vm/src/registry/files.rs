//! `java.nio.file.Files`, and what `android.system.Os` does with files. All of it goes through
//! `android_sandbox::files`, as `java.io.File` and the file streams do.

use super::ClassDef;
use super::support::{Handled, arg, int, long, range, ret_bool, ret_int, void};
use crate::android_sandbox::AndroidObj;
use crate::android_sandbox::files::{R_OK, W_OK, X_OK, is_device};
use crate::eval::Evaluator;
use crate::procfs::{Errno, S_IFLNK, S_IFMT, is_env_path};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;
use dexrs_plugin::limits::limits;

const O_ACCMODE: i32 = 0o3;
const O_WRONLY: i32 = 0o1;
const O_RDWR: i32 = 0o2;
const O_CREAT: i32 = 0o100;
const O_EXCL: i32 = 0o200;
const O_TRUNC: i32 = 0o1000;
const O_APPEND: i32 = 0o2000;

impl Evaluator<'_, '_> {
    /// Throws the `ErrnoException` of a failed `function`.
    pub(crate) fn throw_errno<T>(&mut self, function: &str, e: Errno) -> EvalResult<T> {
        self.throw_java(
            "Landroid/system/ErrnoException;",
            Some(&e.message(function)),
        )
    }

    /// Throws what `UnixException.translateToIOException` makes of `e`.
    pub(crate) fn throw_file_error<T>(&mut self, path: &str, e: Errno) -> EvalResult<T> {
        match e {
            Errno::ENOENT => self.throw_java("Ljava/nio/file/NoSuchFileException;", Some(path)),
            Errno::EACCES => self.throw_java("Ljava/nio/file/AccessDeniedException;", Some(path)),
            _ => {
                let message = format!("{path}: {}", e.text());
                self.throw_java("Ljava/nio/file/FileSystemException;", Some(&message))
            }
        }
    }

    fn nio_path(&mut self, v: &EvalValue) -> EvalResult<String> {
        self.object_id(v)?;
        match self.path_of(v) {
            Some(path) => Ok(path),
            None => refuse(Reason::Unmodelled, "expected java.nio.file.Path"),
        }
    }

    /// `Files.readAllBytes`. Reading a directory fails after opening it.
    pub(crate) fn nio_read(&mut self, path: &str) -> EvalResult<std::rc::Rc<[u8]>> {
        match self.file_bytes(path)? {
            Ok(bytes) => {
                self.charge(bytes.len() as u64)?;
                Ok(bytes)
            }
            Err(Errno::EISDIR) => {
                self.throw_java("Ljava/io/IOException;", Some(&Errno::EISDIR.text()))
            }
            Err(e) => self.throw_file_error(path, e),
        }
    }

    /// The descriptor number of a `FileDescriptor`.
    fn fd_of(&mut self, v: &EvalValue) -> EvalResult<i32> {
        self.object_id(v)?;
        match self.android_obj(v) {
            Some(AndroidObj::FileDescriptor { fd }) => Ok(*fd),
            _ => refuse(Reason::Unmodelled, "expected FileDescriptor"),
        }
    }

    /// The path an open descriptor belongs to.
    fn fd_path(&mut self, fd: i32, function: &str) -> EvalResult<String> {
        let path = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.open_fds.get(&fd))
            .map(|(path, _)| path.clone());
        match path {
            Some(path) => Ok(path),
            None => self.throw_errno(function, Errno::EBADF),
        }
    }
}

fn files_test(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = ev.nio_path(&arg(args, 0))?;
    ret_bool(match name {
        "exists" => ev.file_exists(&path),
        "notExists" => !ev.file_exists(&path),
        "isReadable" => ev.file_access(&path, R_OK).is_ok(),
        "isWritable" => ev.file_access(&path, W_OK).is_ok(),
        "isExecutable" => ev.file_access(&path, X_OK).is_ok(),
        "isDirectory" => ev.file_stat(&path, true).is_ok_and(|s| s.is_dir()),
        "isRegularFile" => ev.file_stat(&path, true).is_ok_and(|s| s.is_file()),
        _ => ev
            .file_stat(&path, false)
            .is_ok_and(|s| s.mode & S_IFMT == S_IFLNK),
    })
}

fn files_size(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = ev.nio_path(&arg(args, 0))?;
    match ev.file_stat(&path, true) {
        Ok(stat) => Ok(Some(EvalValue::I64(stat.size as i64))),
        Err(e) => ev.throw_file_error(&path, e),
    }
}

fn files_read(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = ev.nio_path(&arg(args, 0))?;
    if name == "readSymbolicLink" {
        return match ev.link_target(&path) {
            Ok(to) => ev
                .alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(to))
                .map(Some),
            Err(Errno::EINVAL) => ev.throw_java("Ljava/nio/file/NotLinkException;", Some(&path)),
            Err(e) => ev.throw_file_error(&path, e),
        };
    }
    let bytes = ev.nio_read(&path)?;
    if name == "readAllBytes" {
        return ev.new_bytes(&bytes).map(Some);
    }
    let stream = ev.new_byte_stream(&bytes)?;
    if name == "newInputStream" {
        return Ok(Some(stream));
    }
    // `newBufferedReader` and `readAllLines`, which reads through one.
    let charset = if desc.contains("Charset;") {
        arg(args, 1)
    } else {
        ev.charge(1)?;
        EvalValue::Ref(
            ev.heap
                .alloc(crate::value::Obj::Charset(crate::value::CharsetKind::Utf8))?,
        )
    };
    let reader = ev.java_new(
        "Ljava/io/InputStreamReader;",
        "(Ljava/io/InputStream;Ljava/nio/charset/Charset;)V",
        &[stream, charset],
    )?;
    let reader = ev.java_new("Ljava/io/BufferedReader;", "(Ljava/io/Reader;)V", &[reader])?;
    if name == "newBufferedReader" {
        return Ok(Some(reader));
    }
    let mut lines = Vec::new();
    while let Some(line) = ev
        .java_call(&reader, "readLine", "()Ljava/lang/String;", &[])?
        .filter(|l| !l.is_null())
    {
        lines.push(line);
    }
    ev.new_list(lines).map(Some)
}

class! {
    FILES = "Ljava/nio/file/Files;" extends "Ljava/lang/Object;" implements [];
    static "exists" | "notExists" | "isDirectory" | "isRegularFile"
        "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z" => files_test;
    static "isReadable" | "isWritable" | "isExecutable" | "isSymbolicLink"
        "(Ljava/nio/file/Path;)Z" => files_test;
    static "size" "(Ljava/nio/file/Path;)J" => files_size;
    static "readAllBytes" "(Ljava/nio/file/Path;)[B" => files_read;
    static "readAllLines" "(Ljava/nio/file/Path;)Ljava/util/List;" => files_read;
    static "readAllLines"
        "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/util/List;" => files_read;
    static "newInputStream"
        "(Ljava/nio/file/Path;[Ljava/nio/file/OpenOption;)Ljava/io/InputStream;" => files_read;
    static "newBufferedReader" "(Ljava/nio/file/Path;)Ljava/io/BufferedReader;" => files_read;
    static "newBufferedReader"
        "(Ljava/nio/file/Path;Ljava/nio/charset/Charset;)Ljava/io/BufferedReader;" => files_read;
    static "readSymbolicLink" "(Ljava/nio/file/Path;)Ljava/nio/file/Path;" => files_read;
}

fn os_open(ev: &mut Evaluator<'_, '_>, _: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let raw = ev.read_str_req(&arg(args, 0), "Os.open(null)")?;
    match open_path(ev, &raw, int(args, 1)?)? {
        Ok(fd) => ev
            .alloc_android_obj(
                "Ljava/io/FileDescriptor;",
                AndroidObj::FileDescriptor { fd },
            )
            .map(Some),
        Err(e) => ev.throw_errno("open", e),
    }
}

/// `open(raw, flags)`: a new descriptor number, or the error.
pub(super) fn open_path(
    ev: &mut Evaluator<'_, '_>,
    raw: &str,
    flags: i32,
) -> EvalResult<Result<i32, Errno>> {
    let path = ev.resolve_vfs_path(raw);
    let writes = flags & O_ACCMODE != 0;
    let mut stat = ev.file_stat(&path, true);
    if stat.is_ok() && flags & O_CREAT != 0 && flags & O_EXCL != 0 {
        return Ok(Err(Errno::EEXIST));
    }
    if writes {
        if let Some(e) = ev.output_error(&path) {
            return Ok(Err(e));
        }
    }
    let create = stat == Err(Errno::ENOENT) && flags & O_CREAT != 0;
    if (create || (writes && flags & O_TRUNC != 0)) && !is_device(&path) {
        if let Some(sb) = &mut ev.sandbox {
            if let Err(r) = sb.vfs.write_bytes(&path, &[], false) {
                if r.reason == Reason::Throws {
                    return Ok(Err(Errno::ENOTDIR));
                }
                return Err(r);
            }
        }
        stat = ev.file_stat(&path, true);
    }
    let mut fixed = None;
    match stat {
        Err(e) => return Ok(Err(e)),
        Ok(stat) if !writes && !stat.is_dir() => {
            if is_env_path(&path) {
                match ev.file_bytes(&path) {
                    Ok(Ok(bytes)) => fixed = Some(bytes),
                    Ok(Err(e)) => return Ok(Err(e)),
                    // Its content is unknown, which only matters if the app reads it.
                    Err(r) if r.reason == Reason::Unmodelled => {}
                    Err(r) => return Err(r),
                }
            } else if !stat.allows(ev.app_uid(), R_OK) {
                return Ok(Err(Errno::EACCES));
            }
        }
        Ok(_) => {}
    }
    let at = if flags & O_APPEND != 0 {
        ev.file_stat(&path, true).map_or(0, |s| s.size as usize)
    } else {
        0
    };
    let real = ev.canonical_path(&path);
    let Some(sb) = &mut ev.sandbox else {
        return refuse(Reason::Unmodelled, "Os.open without a sandbox");
    };
    // The runtime and the framework hold the lower ones.
    let mut fd = 100;
    while sb.android.open_fds.contains_key(&fd) {
        fd += 1;
    }
    sb.android.open_fds.insert(fd, (real, fixed));
    sb.android.fd_offsets.insert(fd, at);
    Ok(Ok(fd))
}

/// `Os.read` and `Os.write` of a `byte[]` range.
fn os_transfer(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let fd = ev.fd_of(&arg(args, 0))?;
    let path = ev.fd_path(fd, name)?;
    let buf = arg(args, 1);
    let (off, len) = (int(args, 2)?, int(args, 3)?);
    let total = ev.array_len(&buf)?;
    let Some(span) = range(off, len, total) else {
        return ev.throw_java(
            "Ljava/lang/ArrayIndexOutOfBoundsException;",
            Some(&format!(
                "length={total}; regionStart={off}; regionLength={len}"
            )),
        );
    };
    let at = ev
        .sandbox
        .as_ref()
        .and_then(|sb| sb.android.fd_offsets.get(&fd).copied())
        .unwrap_or(0);
    let moved = if name == "read" {
        let bytes = match ev.file_bytes(&format!("/proc/self/fd/{fd}"))? {
            Ok(bytes) => bytes,
            Err(e) => return ev.throw_errno(name, e),
        };
        let from = at.min(bytes.len());
        let to = from.saturating_add(span.len()).min(bytes.len());
        ev.store_bytes(&buf, span.start, bytes.get(from..to).unwrap_or_default())?;
        to - from
    } else {
        let src = ev.bytes_at(&buf, off, len)?;
        if !is_device(&path) {
            if let Some(e) = ev.output_error(&path) {
                return ev.throw_errno(name, e);
            }
            if let Some(sb) = &mut ev.sandbox {
                let mut data = sb.vfs.read_rc(&path).map_or_else(Vec::new, |b| b.to_vec());
                let end = at.saturating_add(src.len());
                if end > limits().vfs_bytes {
                    return refuse(Reason::Budget, "Os.write past the sandbox's storage");
                }
                data.resize(data.len().max(end), 0);
                if let Some(dst) = data.get_mut(at..end) {
                    dst.copy_from_slice(&src);
                }
                sb.vfs.write_bytes(&path, &data, false)?;
            }
        }
        src.len()
    };
    if let Some(sb) = &mut ev.sandbox {
        sb.android.fd_offsets.insert(fd, at + moved);
    }
    ret_int(moved as i32)
}

fn os_lseek(ev: &mut Evaluator<'_, '_>, _: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let fd = ev.fd_of(&arg(args, 0))?;
    ev.fd_path(fd, "lseek")?;
    let base = match int(args, 2)? {
        0 => 0,
        1 => ev
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.fd_offsets.get(&fd).copied())
            .unwrap_or(0) as i64,
        2 => ev
            .file_stat(&format!("/proc/self/fd/{fd}"), true)
            .map_or(0, |s| s.size as i64),
        _ => return ev.throw_errno("lseek", Errno::EINVAL),
    };
    let to = base.saturating_add(long(args, 1)?);
    let Ok(at) = usize::try_from(to) else {
        return ev.throw_errno("lseek", Errno::EINVAL);
    };
    if let Some(sb) = &mut ev.sandbox {
        sb.android.fd_offsets.insert(fd, at);
    }
    Ok(Some(EvalValue::I64(to)))
}

fn os_stat(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = if name == "fstat" {
        let fd = ev.fd_of(&arg(args, 0))?;
        ev.fd_path(fd, name)?;
        format!("/proc/self/fd/{fd}")
    } else {
        ev.read_str_req(&arg(args, 0), "Os.stat(null)")?
    };
    let follow = name != "lstat";
    let mut stat = match ev.file_stat(&path, follow) {
        Ok(stat) => stat,
        Err(e) => return ev.throw_errno(name, e),
    };
    let norm = ev.resolve_vfs_path(&path);
    if !is_env_path(&norm) {
        // Native code sees the same file under these numbers.
        if let Some(Ok(native)) = ev.jni_bridge.and_then(|b| b.env_stat(&norm, follow)) {
            (stat.ino, stat.dev) = (native.ino, native.dev);
        }
    }
    ev.alloc_native(super::builtins::make_native(
        super::builtins::StructStatObj {
            size: stat.size as i64,
            mode: stat.mode as i32,
            mtime: stat.mtime,
            uid: stat.uid as i32,
            gid: stat.gid as i32,
            ino: stat.ino as i64,
            dev: stat.dev as i64,
        },
    ))
    .map(Some)
}

fn os_access(ev: &mut Evaluator<'_, '_>, _: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let path = ev.read_str_req(&arg(args, 0), "Os.access(null)")?;
    let mode = int(args, 1)?;
    let outcome = if mode & !7 == 0 {
        ev.file_access(&path, mode as u32)
    } else {
        Err(Errno::EINVAL)
    };
    match outcome {
        Ok(()) => ret_bool(true),
        Err(e) => ev.throw_errno("access", e),
    }
}

fn os_readlink(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = ev.read_str_req(&arg(args, 0), "Os.readlink(null)")?;
    match ev.link_target(&path) {
        Ok(to) => ev.alloc_str(&to).map(Some),
        Err(e) => ev.throw_errno("readlink", e),
    }
}

/// `Os.remove`, `mkdir`, `chmod` and `rename`.
fn os_change(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let path = ev.read_str_req(&arg(args, 0), "Os path")?;
    let stat = ev.file_stat(&path, false);
    let refused = match (name, &stat) {
        ("mkdir", Ok(_)) => Some(Errno::EEXIST),
        ("mkdir", _) => None,
        (_, Err(e)) => Some(*e),
        _ => None,
    };
    if let Some(e) = refused.or_else(|| ev.write_error(&path)) {
        return ev.throw_errno(name, e);
    }
    let to = if name == "rename" {
        let to = ev.read_str_req(&arg(args, 1), "Os.rename(null)")?;
        if let Some(e) = ev.write_error(&to) {
            return ev.throw_errno(name, e);
        }
        to
    } else {
        String::new()
    };
    let mode = if matches!(name, "chmod" | "mkdir") {
        int(args, 1)? as u32 >> 6 & 7
    } else {
        0
    };
    let Some(sb) = &mut ev.sandbox else {
        return refuse(Reason::Unmodelled, "Os without a sandbox");
    };
    let done = match name {
        "remove" => sb.vfs.delete(&path),
        "mkdir" => sb.vfs.mkdir(&path),
        "rename" => sb.vfs.rename(&path, &to),
        _ => sb.vfs.set_mode(&path, 7, false) && sb.vfs.set_mode(&path, mode as u8, true),
    };
    if done {
        return void();
    }
    let e = match name {
        "remove" | "rename" if stat.as_ref().is_ok_and(crate::FileStat::is_dir) => Errno(39),
        _ => Errno::ENOENT,
    };
    ev.throw_errno(name, e)
}

class! {
    /// The file calls of `android.system.Os`; the others are in `android_sandbox::context`.
    OS = "Landroid/system/Os;" extends "Ljava/lang/Object;" implements [];
    static "open" "(Ljava/lang/String;II)Ljava/io/FileDescriptor;" => os_open;
    static "read" | "write" "(Ljava/io/FileDescriptor;[BII)I" => os_transfer;
    static "lseek" "(Ljava/io/FileDescriptor;JI)J" => os_lseek;
    static "stat" | "lstat" "(Ljava/lang/String;)Landroid/system/StructStat;" => os_stat;
    static "fstat" "(Ljava/io/FileDescriptor;)Landroid/system/StructStat;" => os_stat;
    static "access" "(Ljava/lang/String;I)Z" => os_access;
    static "readlink" "(Ljava/lang/String;)Ljava/lang/String;" => os_readlink;
    static "remove" "(Ljava/lang/String;)V" => os_change;
    static "mkdir" | "chmod" "(Ljava/lang/String;I)V" => os_change;
    static "rename" "(Ljava/lang/String;Ljava/lang/String;)V" => os_change;
}

/// The constants of `<fcntl.h>`, `<unistd.h>`, `<sys/stat.h>` and `<errno.h>` on arm64.
const CONSTANTS: &[(&str, i32)] = &[
    ("O_ACCMODE", O_ACCMODE),
    ("O_RDONLY", 0),
    ("O_WRONLY", O_WRONLY),
    ("O_RDWR", O_RDWR),
    ("O_CREAT", O_CREAT),
    ("O_EXCL", O_EXCL),
    ("O_TRUNC", O_TRUNC),
    ("O_APPEND", O_APPEND),
    ("O_NONBLOCK", 0o4000),
    ("O_NOFOLLOW", 0o100_000),
    ("O_CLOEXEC", 0o2_000_000),
    ("F_OK", 0),
    ("X_OK", 1),
    ("W_OK", 2),
    ("R_OK", 4),
    ("SEEK_SET", 0),
    ("SEEK_CUR", 1),
    ("SEEK_END", 2),
    ("S_IFMT", 0o170_000),
    ("S_IFDIR", 0o040_000),
    ("S_IFREG", 0o100_000),
    ("S_IFLNK", 0o120_000),
    ("S_IRWXU", 0o700),
    ("S_IRUSR", 0o400),
    ("S_IWUSR", 0o200),
    ("S_IXUSR", 0o100),
    ("ENOENT", 2),
    ("EACCES", 13),
    ("EEXIST", 17),
    ("ENOTDIR", 20),
    ("EISDIR", 21),
    ("EROFS", 30),
];

fn os_constant(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    match CONSTANTS.iter().find(|(n, _)| *n == name) {
        Some((_, v)) => Ok(EvalValue::I32(*v)),
        None => refuse(Reason::Unmodelled, "OsConstants field"),
    }
}

fn os_mode_test(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let kind = int(args, 0)? & 0o170_000;
    ret_bool(match name {
        "S_ISDIR" => kind == 0o040_000,
        "S_ISREG" => kind == 0o100_000,
        _ => kind == 0o120_000,
    })
}

class! {
    /// The file constants of `android.system.OsConstants`.
    OS_CONSTANTS = "Landroid/system/OsConstants;" extends "Ljava/lang/Object;" implements [];
    sget "O_ACCMODE" "I" => os_constant;
    sget "O_RDONLY" "I" => os_constant;
    sget "O_WRONLY" "I" => os_constant;
    sget "O_RDWR" "I" => os_constant;
    sget "O_CREAT" "I" => os_constant;
    sget "O_EXCL" "I" => os_constant;
    sget "O_TRUNC" "I" => os_constant;
    sget "O_APPEND" "I" => os_constant;
    sget "O_NONBLOCK" "I" => os_constant;
    sget "O_NOFOLLOW" "I" => os_constant;
    sget "O_CLOEXEC" "I" => os_constant;
    sget "F_OK" "I" => os_constant;
    sget "X_OK" "I" => os_constant;
    sget "W_OK" "I" => os_constant;
    sget "R_OK" "I" => os_constant;
    sget "SEEK_SET" "I" => os_constant;
    sget "SEEK_CUR" "I" => os_constant;
    sget "SEEK_END" "I" => os_constant;
    sget "S_IFMT" "I" => os_constant;
    sget "S_IFDIR" "I" => os_constant;
    sget "S_IFREG" "I" => os_constant;
    sget "S_IFLNK" "I" => os_constant;
    sget "S_IRWXU" "I" => os_constant;
    sget "S_IRUSR" "I" => os_constant;
    sget "S_IWUSR" "I" => os_constant;
    sget "S_IXUSR" "I" => os_constant;
    sget "ENOENT" "I" => os_constant;
    sget "EACCES" "I" => os_constant;
    sget "EEXIST" "I" => os_constant;
    sget "ENOTDIR" "I" => os_constant;
    sget "EISDIR" "I" => os_constant;
    sget "EROFS" "I" => os_constant;
    static "S_ISDIR" | "S_ISREG" | "S_ISLNK" "(I)Z" => os_mode_test;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&FILES, &OS, &OS_CONSTANTS];
