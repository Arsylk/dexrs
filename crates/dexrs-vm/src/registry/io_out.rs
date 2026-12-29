//! The `java.io.OutputStream` family: every write goes through the stream it wraps when, and in
//! the pieces, the original writes it (a `BufferedOutputStream` that is never flushed leaves its
//! target empty here too).

use super::builtins::make_native;
use super::support::{
    Handled, IAE, IO_EXCEPTION, NPE, arg, int, long, lost_state, ret_int, void, with,
};
use super::zip::{Deflater, Inflater, ZipEntry, open_inflater, write};
use super::{ClassDef, NativeHandle};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::jdk::zip::crc32_update;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{CharsetKind, EvalValue, ObjId};
use dexrs_plugin::limits::limits;

const ZIP_EXCEPTION: &str = "Ljava/util/zip/ZipException;";
const UNSUPPORTED_ENCODING: &str = "Ljava/io/UnsupportedEncodingException;";

/// An `OutputStream` and the stream it wraps (`FilterOutputStream.out`).
#[derive(Debug)]
pub struct OutStream {
    class: &'static str,
    pub(crate) output: EvalValue,
    closed: bool,
    pub(crate) kind: Out,
}

/// What the class adds to [`OutStream`].
#[derive(Debug)]
pub(crate) enum Out {
    /// `OutputStream` itself, below a program class.
    Base,
    /// `FilterOutputStream`.
    Filter,
    /// `ByteArrayOutputStream`.
    Bytes(Vec<u8>),
    /// `BufferedOutputStream`.
    Buffered { buf: Vec<u8>, size: usize },
    /// `DataOutputStream`, with `written`.
    Data(i32),
    /// `CheckedOutputStream`.
    Checked(EvalValue),
    /// `DigestOutputStream`.
    Digest { digest: EvalValue, on: bool },
    /// `CipherOutputStream`.
    Cipher(EvalValue),
    /// `DeflaterOutputStream`.
    Deflater(DeflaterOut),
    /// `GZIPOutputStream`, with its CRC.
    Gzip(DeflaterOut, u32),
    /// `ZipOutputStream`.
    Zip(ZipOut),
    /// `InflaterOutputStream`; `owns` when `finish()` ends the inflater.
    Inflater {
        inf: EvalValue,
        size: usize,
        owns: bool,
    },
}

#[derive(Debug)]
pub(crate) struct DeflaterOut {
    def: EvalValue,
    size: usize,
    sync: bool,
}

#[derive(Debug)]
pub(crate) struct ZipOut {
    deflater: DeflaterOut,
    method: i32,
    level: i32,
    current: Option<write::Written>,
    done: Vec<write::Written>,
    crc: u32,
    /// Bytes given to `out` so far.
    written: u64,
    comment: Vec<u8>,
    finished: bool,
}

native_object!(OutStream, s => s.class,
    fn to_java_string(&self) -> Option<String> {
        match &self.kind {
            Out::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
            _ => None,
        }
    }
);

fn wrap(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    args: &[EvalValue],
    class: &'static str,
    kind: Out,
) -> EvalResult<()> {
    ev.charge(1)?;
    let s = OutStream {
        class,
        output: arg(args, 1),
        closed: false,
        kind,
    };
    ev.init_native_obj(recv, make_native(s))
}

fn output(h: &NativeHandle) -> EvalResult<EvalValue> {
    with::<OutStream, _>(h, |s| s.output.clone())
}

impl Evaluator<'_, '_> {
    /// `s.write(b, 0, b.length)`, virtually.
    pub(crate) fn out_write(&mut self, s: &EvalValue, b: &[u8]) -> EvalResult<()> {
        let id = self.object_id(s)?;
        if !self.has_program_method_override(s, "write", "([BII)V") {
            if let Some(h) = self.native_of::<OutStream>(s) {
                return self.nested(|ev| native_write(ev, s, &h, b));
            }
            if matches!(
                self.android_obj_by_id(id),
                Some(AndroidObj::FileOutputStream { .. })
            ) {
                return self.fos_write_slice(id, b).map(|_| ());
            }
        }
        let arr = self.new_bytes(b)?;
        let args = [arr, EvalValue::I32(0), EvalValue::I32(b.len() as i32)];
        self.java_call(s, "write", "([BII)V", &args).map(|_| ())
    }

    /// `s.write(b)`, virtually.
    pub(crate) fn out_write1(&mut self, s: &EvalValue, b: u8) -> EvalResult<()> {
        if !self.has_program_method_override(s, "write", "(I)V") {
            if let Some(h) = self.native_of::<OutStream>(s) {
                return self.nested(|ev| native_write1(ev, &h, b));
            }
        }
        self.java_call(s, "write", "(I)V", &[EvalValue::I32(i32::from(b as i8))])
            .map(|_| ())
    }

    pub(crate) fn out_flush(&mut self, s: &EvalValue) -> EvalResult<()> {
        self.java_call(s, "flush", "()V", &[]).map(|_| ())
    }

    pub(crate) fn out_close(&mut self, s: &EvalValue) -> EvalResult<()> {
        self.java_call(s, "close", "()V", &[]).map(|_| ())
    }

    /// The contents of `s` if it is a `ByteArrayOutputStream`.
    pub(crate) fn byte_array_stream(&self, s: &EvalValue) -> Option<Vec<u8>> {
        let h = self.native_of::<OutStream>(s)?;
        with::<OutStream, _>(&h, |s| match &s.kind {
            Out::Bytes(b) => Some(b.clone()),
            _ => None,
        })
        .ok()?
    }

    /// Accounts `n` more bytes held by `ByteArrayOutputStream`s, which `reset()` returns.
    fn hold_bytes(&mut self, n: usize) -> EvalResult<()> {
        let Some(sb) = &mut self.sandbox else {
            return refuse(
                Reason::Unmodelled,
                "ByteArrayOutputStream outside the sandbox",
            );
        };
        let total = sb.android.baos_bytes.saturating_add(n);
        if total > limits().vfs_bytes {
            return refuse(Reason::Budget, "ByteArrayOutputStream byte cap exceeded");
        }
        sb.android.baos_bytes = total;
        Ok(())
    }
}

fn native_write1(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: u8) -> EvalResult<()> {
    enum Step {
        Forward(EvalValue, Option<EvalValue>),
        Array,
        Abstract,
    }
    let step = with::<OutStream, _>(h, |s| match &mut s.kind {
        Out::Base => Step::Abstract,
        Out::Filter => Step::Forward(s.output.clone(), None),
        Out::Data(n) => {
            *n = n.saturating_add(1);
            Step::Forward(s.output.clone(), None)
        }
        Out::Checked(sum) => Step::Forward(s.output.clone(), Some(sum.clone())),
        Out::Digest { digest, on } => Step::Forward(s.output.clone(), on.then(|| digest.clone())),
        _ => Step::Array,
    })?;
    match step {
        Step::Abstract => refuse(Reason::Unmodelled, "OutputStream.write is abstract"),
        Step::Forward(out, tap) => {
            ev.charge(1)?;
            ev.out_write1(&out, b)?;
            match tap {
                Some(tap) => ev.tap(&tap, &[b]),
                None => Ok(()),
            }
        }
        Step::Array => native_write(ev, &EvalValue::Null, h, &[b]),
    }
}

/// `write(b, 0, b.length)` of the modelled class of `h`; `this` is only read by the base class
/// and `FilterOutputStream`, which write byte by byte through it.
fn native_write(
    ev: &mut Evaluator<'_, '_>,
    this: &EvalValue,
    h: &NativeHandle,
    b: &[u8],
) -> EvalResult<()> {
    enum Step {
        Done,
        PerByte,
        Forward(EvalValue, Option<EvalValue>),
        /// Flush what was buffered, then write `b` itself if it is as large as the buffer.
        Buffered(EvalValue, Vec<u8>, bool),
        Cipher(EvalValue, EvalValue),
        Deflate,
        Zip,
        Inflate,
    }
    ev.charge(1 + b.len() as u64)?;
    if with::<OutStream, _>(h, |s| matches!(s.kind, Out::Bytes(_)))? {
        ev.hold_bytes(b.len())?;
    }
    let step = with::<OutStream, _>(h, |s| match &mut s.kind {
        Out::Base | Out::Filter => Step::PerByte,
        Out::Bytes(buf) => {
            buf.extend_from_slice(b);
            Step::Done
        }
        Out::Data(n) => {
            *n = n.saturating_add(b.len() as i32);
            Step::Forward(s.output.clone(), None)
        }
        Out::Buffered { buf, size } => {
            if b.len() >= *size {
                Step::Buffered(s.output.clone(), std::mem::take(buf), true)
            } else if b.len() > *size - buf.len() {
                let full = std::mem::replace(buf, b.to_vec());
                Step::Buffered(s.output.clone(), full, false)
            } else {
                buf.extend_from_slice(b);
                Step::Done
            }
        }
        Out::Checked(sum) => Step::Forward(s.output.clone(), Some(sum.clone())),
        Out::Digest { digest, on } => Step::Forward(s.output.clone(), on.then(|| digest.clone())),
        Out::Cipher(c) => Step::Cipher(s.output.clone(), c.clone()),
        Out::Deflater(_) => Step::Deflate,
        Out::Gzip(_, crc) => {
            *crc = crc32_update(*crc, b);
            Step::Deflate
        }
        Out::Zip(_) => Step::Zip,
        Out::Inflater { .. } => Step::Inflate,
    })?;
    match step {
        Step::Done => Ok(()),
        Step::PerByte => {
            for &x in b {
                ev.out_write1(this, x)?;
            }
            Ok(())
        }
        Step::Forward(out, tap) => {
            ev.out_write(&out, b)?;
            match tap {
                Some(tap) => ev.tap(&tap, b),
                None => Ok(()),
            }
        }
        Step::Buffered(out, full, through) => {
            if !full.is_empty() {
                ev.out_write(&out, &full)?;
            }
            if through {
                ev.out_write(&out, b)?;
            }
            Ok(())
        }
        Step::Cipher(out, cipher) => {
            let sealed = ev.cipher_update(&cipher, b)?;
            if sealed.is_empty() {
                Ok(())
            } else {
                ev.out_write(&out, &sealed)
            }
        }
        Step::Deflate => deflate_write(ev, h, b),
        Step::Zip => zip_write(ev, h, b),
        Step::Inflate => inflate_write(ev, h, b),
    }
}

// ---------------------------------------------------------------------------
// DeflaterOutputStream and GZIPOutputStream
// ---------------------------------------------------------------------------

fn deflater_parts(
    ev: &Evaluator<'_, '_>,
    h: &NativeHandle,
) -> EvalResult<(EvalValue, NativeHandle, usize, bool)> {
    let parts = with::<OutStream, _>(h, |s| {
        let d = match &s.kind {
            Out::Deflater(d) | Out::Gzip(d, _) => d,
            Out::Zip(z) => &z.deflater,
            _ => return None,
        };
        Some((s.output.clone(), d.def.clone(), d.size, d.sync))
    })?;
    let lost = Refusal::new(Reason::Unmodelled, "Deflater subclass");
    let (out, def, size, sync) = parts.ok_or(lost)?;
    let def = ev.native_of::<Deflater>(&def).ok_or(lost)?;
    Ok((out, def, size, sync))
}

fn deflate_write(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<()> {
    let (out, def, size, _) = deflater_parts(ev, h)?;
    if with::<Deflater, _>(&def, |d| d.finished())? {
        return ev.throw_java(IO_EXCEPTION, Some("write beyond end of stream"));
    }
    if b.is_empty() {
        return Ok(());
    }
    with::<Deflater, _>(&def, |d| d.set_input(b.to_vec()))?;
    while !with::<Deflater, _>(&def, |d| d.needs_input())? {
        let piece = with::<Deflater, _>(&def, |d| d.deflate(size, 0))?;
        if !piece.is_empty() {
            ev.out_write(&out, &piece)?;
        }
    }
    Ok(())
}

/// `finish()`: the rest of the deflated data, with `trailer` appended to the last piece when it
/// fits the buffer as `GZIPOutputStream` does.
fn deflate_finish(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    let (out, def, size, _) = deflater_parts(ev, h)?;
    if with::<Deflater, _>(&def, |d| d.finished())? {
        return Ok(());
    }
    with::<Deflater, _>(&def, Deflater::finish)?;
    let crc = with::<OutStream, _>(h, |s| match &s.kind {
        Out::Gzip(_, crc) => Some(*crc),
        _ => None,
    })?;
    loop {
        let (mut piece, done, total) = with::<Deflater, _>(&def, |d| {
            let p = d.deflate(size, 0);
            (p, d.finished(), d.total_in() as u32)
        })?;
        let trailer = crc.filter(|_| done).map(|crc| {
            let mut t = crc.to_le_bytes().to_vec();
            t.extend(total.to_le_bytes());
            t
        });
        match trailer {
            Some(t) if piece.len() + t.len() <= size => piece.extend(t),
            Some(t) => {
                ev.out_write(&out, &std::mem::replace(&mut piece, t))?;
            }
            None => {}
        }
        if !piece.is_empty() {
            ev.out_write(&out, &piece)?;
        }
        if done {
            return Ok(());
        }
    }
}

// ---------------------------------------------------------------------------
// InflaterOutputStream
// ---------------------------------------------------------------------------

/// `out`, the inflater, the buffer size and whether the stream owns the inflater; a closed stream
/// throws.
fn inflater_parts(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
) -> EvalResult<(EvalValue, NativeHandle, usize, bool)> {
    zip_open(ev, h)?;
    let (out, inf, size, owns) = with::<OutStream, _>(h, |s| match &s.kind {
        Out::Inflater { inf, size, owns } => Some((s.output.clone(), inf.clone(), *size, *owns)),
        _ => None,
    })?
    .ok_or_else(lost_state)?;
    let inf = ev
        .native_of::<Inflater>(&inf)
        .ok_or(Refusal::new(Reason::Unmodelled, "Inflater subclass"))?;
    Ok((out, inf, size, owns))
}

/// Inflates up to `size` bytes into `out`; whether there were any.
fn inflate_piece(
    ev: &mut Evaluator<'_, '_>,
    out: &EvalValue,
    inf: &NativeHandle,
    size: usize,
) -> EvalResult<bool> {
    open_inflater(ev, inf)?;
    match with::<Inflater, _>(inf, |i| i.inflate(size))? {
        Err(msg) => ev.throw_java(ZIP_EXCEPTION, Some(msg)),
        Ok(piece) if piece.is_empty() => Ok(false),
        Ok(piece) => {
            ev.charge(piece.len() as u64)?;
            ev.out_write(out, &piece)?;
            Ok(true)
        }
    }
}

fn inflate_write(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<()> {
    let (out, inf, size, _) = inflater_parts(ev, h)?;
    if b.is_empty() {
        return Ok(());
    }
    let mut parts = b.chunks(512);
    loop {
        if with::<Inflater, _>(&inf, |i| i.remaining() == 0)? {
            let Some(part) = parts.next() else {
                return Ok(());
            };
            with::<Inflater, _>(&inf, |i| i.set_input(part.to_vec()))?;
        }
        while inflate_piece(ev, &out, &inf, size)? {}
        let (finished, needs_dict) = with::<Inflater, _>(&inf, |i| (i.finished, i.needs_dict))?;
        if finished {
            return Ok(());
        }
        if needs_dict {
            return ev.throw_java(ZIP_EXCEPTION, Some("ZLIB dictionary missing"));
        }
    }
}

/// `flush()`: nothing at all, not even `out.flush()`, once the data ended.
fn inflate_flush(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    let (out, inf, size, _) = inflater_parts(ev, h)?;
    if with::<Inflater, _>(&inf, |i| i.finished)? {
        return Ok(());
    }
    while with::<Inflater, _>(&inf, |i| !i.finished && i.remaining() != 0)?
        && inflate_piece(ev, &out, &inf, size)?
    {}
    ev.out_flush(&out)
}

fn inflate_finish(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (_, inf, _, owns) = inflater_parts(ev, h)?;
    ev.out_flush(&EvalValue::Ref(id))?;
    if owns {
        with::<Inflater, _>(&inf, Inflater::end)?;
    }
    void()
}

// ---------------------------------------------------------------------------
// ZipOutputStream
// ---------------------------------------------------------------------------

fn with_zip<R>(h: &NativeHandle, f: impl FnOnce(&mut ZipOut) -> R) -> EvalResult<R> {
    with::<OutStream, _>(h, |s| match &mut s.kind {
        Out::Zip(z) => Some(f(z)),
        _ => None,
    })?
    .ok_or(Refusal::new(Reason::Unmodelled, "receiver state"))
}

fn zip_emit(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<()> {
    let out = output(h)?;
    ev.out_write(&out, b)?;
    with_zip(h, |z| z.written += b.len() as u64)
}

fn zip_open(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    if with::<OutStream, _>(h, |s| s.closed)? {
        return ev.throw_java(IO_EXCEPTION, Some("Stream closed"));
    }
    Ok(())
}

fn zip_write(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<()> {
    zip_open(ev, h)?;
    if b.is_empty() {
        return Ok(());
    }
    let Some((method, size)) = with_zip(h, |z| {
        z.current.as_ref().map(|w| (w.entry.method, w.entry.size))
    })?
    else {
        return ev.throw_java(ZIP_EXCEPTION, Some("no current ZIP entry"));
    };
    if method == 8 {
        zip_deflate(ev, h, b)?;
    } else {
        let stored = with_zip(h, |z| {
            let w = z.current.as_mut()?;
            w.entry.csize += b.len() as i64;
            Some(w.entry.csize)
        })?;
        if stored.is_some_and(|n| n > size) {
            let msg = "attempt to write past end of STORED entry";
            return ev.throw_java(ZIP_EXCEPTION, Some(msg));
        }
        zip_emit(ev, h, b)?;
    }
    with_zip(h, |z| z.crc = crc32_update(z.crc, b))
}

/// Deflates `b` into the current entry (the rest of the entry when `b` is empty).
fn zip_deflate(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<()> {
    let (_, def, size, _) = deflater_parts(ev, h)?;
    with::<Deflater, _>(&def, |d| {
        if b.is_empty() {
            d.finish();
        } else {
            d.set_input(b.to_vec());
        }
    })?;
    loop {
        let over = with::<Deflater, _>(&def, |d| {
            if b.is_empty() {
                d.finished()
            } else {
                d.needs_input()
            }
        })?;
        if over {
            return Ok(());
        }
        let piece = with::<Deflater, _>(&def, |d| d.deflate(size, 0))?;
        if !piece.is_empty() {
            zip_emit(ev, h, &piece)?;
        }
    }
}

fn zip_close_entry(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    zip_open(ev, h)?;
    let Some((e, flag)) = with_zip(h, |z| z.current.as_ref().map(|w| (w.entry.clone(), w.flag)))?
    else {
        return Ok(());
    };
    let crc = i64::from(with_zip(h, |z| z.crc)?);
    if e.method == 8 {
        zip_deflate(ev, h, &[])?;
        let (_, def, ..) = deflater_parts(ev, h)?;
        let (read, written) =
            with::<Deflater, _>(&def, |d| (d.total_in() as i64, d.total_out() as i64))?;
        if flag & 8 == 0 {
            let msg = if e.size != read {
                format!(
                    "invalid entry size (expected {} but got {read} bytes)",
                    e.size
                )
            } else if e.csize != written {
                format!(
                    "invalid entry compressed size (expected {} but got {written} bytes)",
                    e.csize
                )
            } else if e.crc != crc {
                format!(
                    "invalid entry CRC-32 (expected 0x{:x} but got 0x{crc:x})",
                    e.crc
                )
            } else {
                String::new()
            };
            if !msg.is_empty() {
                return ev.throw_java(ZIP_EXCEPTION, Some(&msg));
            }
        } else {
            let mut full = e;
            (full.size, full.csize, full.crc) = (read, written, crc);
            let d = write::descriptor(&full);
            with_zip(h, |z| {
                if let Some(w) = &mut z.current {
                    w.entry = full;
                }
            })?;
            zip_emit(ev, h, &d)?;
        }
        let level = with_zip(h, |z| z.level)?;
        with::<Deflater, _>(&def, |d| *d = Deflater::new(level, true))?;
    } else {
        let msg = if e.csize != e.size {
            format!(
                "invalid entry size (expected {} but got {} bytes)",
                e.size, e.csize
            )
        } else if e.crc != crc {
            format!(
                "invalid entry crc-32 (expected 0x{:x} but got 0x{crc:x})",
                e.crc
            )
        } else {
            String::new()
        };
        if !msg.is_empty() {
            return ev.throw_java(ZIP_EXCEPTION, Some(&msg));
        }
    }
    with_zip(h, |z| {
        z.crc = 0;
        z.done.extend(z.current.take());
    })
}

fn zip_put_next(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    zip_open(ev, h)?;
    let entry = arg(args, 1);
    ev.object_id(&entry)?;
    zip_close_entry(ev, h)?;
    let Some(eh) = ev.native_of::<ZipEntry>(&entry) else {
        return refuse(Reason::Unmodelled, "ZipOutputStream entry");
    };
    let now = ev.sandbox.as_ref().map_or(0, |sb| sb.clock.wall_ms());
    let default = with_zip(h, |z| z.method)?;
    // The stream fills in the caller's own entry, which it keeps.
    let mut e = with::<ZipEntry, _>(&eh, |e| {
        if e.time < 0 {
            e.time = super::zip::millis_to_dos(now);
        }
        if e.method < 0 {
            e.method = default;
        }
        e.clone()
    })?;
    // The names are UTF-8 (the EFS bit); unknown sizes go to a data descriptor.
    let mut flag = 0x800;
    if e.method == 8 {
        if e.size < 0 || e.csize < 0 || e.crc < 0 {
            flag |= 8;
        }
    } else {
        if e.size < 0 {
            e.size = e.csize;
        } else if e.csize < 0 {
            e.csize = e.size;
        }
        if e.size < 0 || e.crc < 0 {
            let msg = "STORED entry missing size, compressed size, or crc-32";
            return ev.throw_java(ZIP_EXCEPTION, Some(msg));
        }
        if e.size != e.csize {
            let msg = "STORED entry where compressed != uncompressed size";
            return ev.throw_java(ZIP_EXCEPTION, Some(msg));
        }
    }
    let twice = with_zip(h, |z| z.done.iter().any(|w| w.entry.name == e.name))?;
    if twice {
        let msg = format!("duplicate entry: {}", e.name);
        return ev.throw_java(ZIP_EXCEPTION, Some(&msg));
    }
    let offset = with_zip(h, |z| z.written)? as u32;
    let mut w = write::Written {
        entry: e,
        flag,
        offset,
    };
    let header = write::local_header(&w);
    if w.entry.method != 8 {
        // Counts the bytes written; `closeEntry` compares it with the size.
        w.entry.csize = 0;
    }
    zip_emit(ev, h, &header)?;
    with_zip(h, |z| z.current = Some(w))?;
    void()
}

fn zip_finish(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    zip_open(ev, h)?;
    if with_zip(h, |z| z.finished)? {
        return Ok(());
    }
    zip_close_entry(ev, h)?;
    let dir = with_zip(h, |z| write::directory(&z.done, z.written, &z.comment))?;
    zip_emit(ev, h, &dir)?;
    with_zip(h, |z| z.finished = true)
}

// ---------------------------------------------------------------------------
// Members every stream has
// ---------------------------------------------------------------------------

fn write_int(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let b = int(args, 1)? as u8;
    native_write1(ev, h, b)?;
    void()
}

fn write_array(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let b = arg(args, 1);
    let this = EvalValue::Ref(id);
    if desc == "([B)V" {
        // `write(b, 0, b.length)`, virtually.
        let n = ev.array_len(&b)? as i32;
        if ev.has_program_method_override(&this, "write", "([BII)V") {
            let args = [b, EvalValue::I32(0), EvalValue::I32(n)];
            return ev.java_call(&this, "write", "([BII)V", &args);
        }
        let bytes = ev.bytes_at(&b, 0, n)?;
        native_write(ev, &this, h, &bytes)?;
        return void();
    }
    let bytes = ev.bytes_at(&b, int(args, 2)?, int(args, 3)?)?;
    native_write(ev, &this, h, &bytes)?;
    void()
}

fn flush_native(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    if with::<OutStream, _>(h, |s| matches!(s.kind, Out::Inflater { .. }))? {
        return inflate_flush(ev, h);
    }
    let (out, held, sync) = with::<OutStream, _>(h, |s| match &mut s.kind {
        Out::Base | Out::Bytes(_) => (EvalValue::Null, Vec::new(), false),
        Out::Buffered { buf, .. } => (s.output.clone(), std::mem::take(buf), false),
        Out::Deflater(d) | Out::Gzip(d, _) => (s.output.clone(), Vec::new(), d.sync),
        _ => (s.output.clone(), Vec::new(), false),
    })?;
    if with::<OutStream, _>(h, |s| matches!(s.kind, Out::Base | Out::Bytes(_)))? {
        return Ok(());
    }
    if !held.is_empty() {
        ev.out_write(&out, &held)?;
    }
    if sync {
        let (out, def, size, _) = deflater_parts(ev, h)?;
        while !with::<Deflater, _>(&def, |d| d.finished())? {
            let piece = with::<Deflater, _>(&def, |d| d.deflate(size, 2))?;
            if !piece.is_empty() {
                ev.out_write(&out, &piece)?;
            }
            if piece.len() < size {
                break;
            }
        }
    }
    ev.out_flush(&out)
}

fn flush(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    flush_native(ev, h)?;
    void()
}

/// `try { done } finally { out.close(); }`.
fn close_after(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    done: EvalResult<()>,
) -> EvalResult<()> {
    if done.as_ref().is_err_and(|r| r.reason != Reason::Throws) {
        return done;
    }
    let pending = ev.pending_exception.take();
    let out = output(h)?;
    ev.out_close(&out)?;
    if done.is_err() {
        ev.pending_exception = pending;
    }
    done
}

fn close(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    enum How {
        Nothing,
        Filter,
        Cipher(EvalValue),
        Deflater,
        Zip,
        Inflater,
    }
    ev.charge(1)?;
    let (how, again) = with::<OutStream, _>(h, |s| {
        let how = match &s.kind {
            Out::Base | Out::Bytes(_) => How::Nothing,
            Out::Cipher(c) => How::Cipher(c.clone()),
            Out::Deflater(_) | Out::Gzip(..) => How::Deflater,
            Out::Zip(_) => How::Zip,
            Out::Inflater { .. } => How::Inflater,
            _ => How::Filter,
        };
        (how, s.closed)
    })?;
    if again {
        return void();
    }
    match how {
        How::Nothing => return void(),
        How::Filter => {
            // `FilterOutputStream.close()`: flush (virtually), then close `out` either way.
            with::<OutStream, _>(h, |s| s.closed = true)?;
            let flushed = ev.out_flush(&EvalValue::Ref(id));
            close_after(ev, h, flushed)?;
            return void();
        }
        How::Inflater => {
            let finished = ev.java_call(&EvalValue::Ref(id), "finish", "()V", &[]);
            let closed = close_after(ev, h, finished.map(|_| ()));
            with::<OutStream, _>(h, |s| s.closed = true)?;
            closed?;
            return void();
        }
        How::Cipher(cipher) => {
            with::<OutStream, _>(h, |s| s.closed = true)?;
            let last = ev.cipher_finish_quietly(&cipher)?;
            let out = output(h)?;
            if !last.is_empty() {
                ev.out_write(&out, &last)?;
            }
            ev.out_flush(&out)?;
        }
        How::Deflater => {
            deflate_finish(ev, h)?;
            with::<OutStream, _>(h, |s| s.closed = true)?;
        }
        How::Zip => {
            zip_finish(ev, h)?;
            with::<OutStream, _>(h, |s| s.closed = true)?;
        }
    }
    let out = output(h)?;
    ev.out_close(&out)?;
    void()
}

// ---------------------------------------------------------------------------
// DataOutputStream
// ---------------------------------------------------------------------------

fn count(h: &NativeHandle, n: usize) -> EvalResult<EvalValue> {
    with::<OutStream, _>(h, |s| {
        if let Out::Data(written) = &mut s.kind {
            *written = written.saturating_add(n as i32);
        }
        s.output.clone()
    })
}

fn data_write(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if matches!(name, "writeLong" | "writeDouble") {
        let mut v = long(args, 1)?;
        if name == "writeDouble" && f64::from_bits(v as u64).is_nan() {
            // `doubleToLongBits` gives the canonical NaN.
            v = 0x7ff8 << 48;
        }
        let out = count(h, 8)?;
        ev.out_write(&out, &v.to_be_bytes())?;
        return void();
    }
    let mut v = int(args, 1)?;
    let width = match name {
        "writeBoolean" => {
            v = i32::from(v != 0);
            1
        }
        "writeByte" => 1,
        "writeShort" | "writeChar" => 2,
        _ => 4,
    };
    if name == "writeFloat" && f32::from_bits(v as u32).is_nan() {
        v = 0x7fc0_0000;
    }
    let out = count(h, width)?;
    let bytes = v.to_be_bytes();
    let bytes = bytes.get(4 - width..).unwrap_or(&[]);
    match bytes {
        [b] => ev.out_write1(&out, *b)?,
        _ => ev.out_write(&out, bytes)?,
    }
    void()
}

fn data_write_string(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let s = ev.units_of(&arg(args, 1))?;
    let bytes: Vec<u8> = match name {
        "writeBytes" => s.iter().map(|&u| u as u8).collect(),
        "writeChars" => s.iter().flat_map(|u| u.to_be_bytes()).collect(),
        _ => {
            let body = modified_utf8(&s);
            if body.len() > 0xffff {
                let msg = format!("encoded string too long: {} bytes", body.len());
                return ev.throw_java("Ljava/io/UTFDataFormatException;", Some(&msg));
            }
            let mut b = (body.len() as u16).to_be_bytes().to_vec();
            b.extend(body);
            let out = count(h, b.len())?;
            ev.out_write(&out, &b)?;
            return void();
        }
    };
    let out = count(h, bytes.len())?;
    for b in bytes {
        ev.out_write1(&out, b)?;
    }
    void()
}

/// The modified UTF-8 of `DataOutput.writeUTF`.
pub(crate) fn modified_utf8(s: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &u in s {
        match u {
            1..=0x7f => out.push(u as u8),
            0 | 0x80..=0x7ff => out.extend([0xc0 | (u >> 6) as u8, 0x80 | (u & 0x3f) as u8]),
            _ => out.extend([
                0xe0 | (u >> 12) as u8,
                0x80 | ((u >> 6) & 0x3f) as u8,
                0x80 | (u & 0x3f) as u8,
            ]),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The classes
// ---------------------------------------------------------------------------

pub static ALL_CLASSES: &[&ClassDef] = &[
    &OUTPUT_STREAM,
    &FILTER_OUTPUT_STREAM,
    &BYTE_ARRAY_OUTPUT_STREAM,
    &BUFFERED_OUTPUT_STREAM,
    &DATA_OUTPUT_STREAM,
    &CHECKED_OUTPUT_STREAM,
    &DIGEST_OUTPUT_STREAM,
    &CIPHER_OUTPUT_STREAM,
    &DEFLATER_OUTPUT_STREAM,
    &GZIP_OUTPUT_STREAM,
    &ZIP_OUTPUT_STREAM,
    &INFLATER_OUTPUT_STREAM,
];

class! {
    /// The base class; its constructor runs below a program subclass.
    OUTPUT_STREAM = "Ljava/io/OutputStream;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Closeable;", "Ljava/io/Flushable;", "Ljava/lang/AutoCloseable;"];
    new "()V" => |ev, recv, _, args| wrap(ev, recv, args, "Ljava/io/OutputStream;", Out::Base);
    fn "write" "(I)V" => write_int;
    fn "write" "([B)V" => write_array;
    fn "write" "([BII)V" => write_array;
    fn "flush" "()V" => flush;
    fn "close" "()V" => close;
}

class! {
    FILTER_OUTPUT_STREAM = "Ljava/io/FilterOutputStream;" extends "Ljava/io/OutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => |ev, recv, _, args| {
        wrap(ev, recv, args, "Ljava/io/FilterOutputStream;", Out::Filter)
    };
    iget "out" "Ljava/io/OutputStream;" => |ev, h, _, _| {
        ev.charge(1)?;
        output(h).map(Some)
    };
}

class! {
    BYTE_ARRAY_OUTPUT_STREAM = "Ljava/io/ByteArrayOutputStream;" extends "Ljava/io/OutputStream;" implements [];
    new "()V" => |ev, recv, _, _| {
        wrap(ev, recv, &[], "Ljava/io/ByteArrayOutputStream;", Out::Bytes(Vec::new()))
    };
    new "(I)V" => |ev, recv, _, args| {
        let n = int(args, 1)?;
        if n < 0 {
            return ev.throw_java(IAE, Some(&format!("Negative initial size: {n}")));
        }
        wrap(ev, recv, &[], "Ljava/io/ByteArrayOutputStream;", Out::Bytes(Vec::new()))
    };
    iget "count" "I" => |ev, h, _, _| {
        ev.charge(1)?;
        with::<OutStream, _>(h, |s| match &s.kind {
            Out::Bytes(b) => Some(EvalValue::I32(b.len() as i32)),
            _ => None,
        })
    };
    fn "size" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<OutStream, _>(h, |s| match &s.kind {
            Out::Bytes(b) => Some(EvalValue::I32(b.len() as i32)),
            _ => None,
        })
    };
    fn "reset" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let freed = with::<OutStream, _>(h, |s| match &mut s.kind {
            Out::Bytes(b) => std::mem::take(b).len(),
            _ => 0,
        })?;
        if let Some(sb) = &mut ev.sandbox {
            sb.android.baos_bytes = sb.android.baos_bytes.saturating_sub(freed);
        }
        void()
    };
    fn "writeBytes" "([B)V" => write_array;
    fn "toByteArray" "()[B" => |ev, id, _, _, _, _| {
        ev.charge(1)?;
        let b = ev.byte_array_stream(&EvalValue::Ref(id)).unwrap_or_default();
        ev.new_bytes(&b).map(Some)
    };
    fn "writeTo" "(Ljava/io/OutputStream;)V" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let b = ev.byte_array_stream(&EvalValue::Ref(id)).unwrap_or_default();
        ev.out_write(&arg(args, 1), &b)?;
        void()
    };
    fn "toString" "()Ljava/lang/String;" => bytes_to_string;
    fn "toString" "(Ljava/lang/String;)Ljava/lang/String;" => bytes_to_string;
    fn "toString" "(Ljava/nio/charset/Charset;)Ljava/lang/String;" => bytes_to_string;
    fn "toString" "(I)Ljava/lang/String;" => |ev, id, _, _, _, args| {
        ev.charge(1)?;
        let hi = (int(args, 1)? as u16 & 0xff) << 8;
        let b = ev.byte_array_stream(&EvalValue::Ref(id)).unwrap_or_default();
        ev.new_units(b.iter().map(|&b| hi | u16::from(b)).collect()).map(Some)
    };
}

fn bytes_to_string(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let cs = if desc.starts_with("()") {
        CharsetKind::Utf8
    } else {
        ev.charset_arg(&arg(args, 1), UNSUPPORTED_ENCODING)?
    };
    let b = ev
        .byte_array_stream(&EvalValue::Ref(id))
        .unwrap_or_default();
    let units = super::io_text::decode_all(&b, cs);
    ev.new_units(units).map(Some)
}

fn buffered_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let size = if desc == "(Ljava/io/OutputStream;I)V" {
        int(args, 2)?
    } else {
        8192
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("Buffer size <= 0"));
    }
    let kind = Out::Buffered {
        buf: Vec::new(),
        size: size as usize,
    };
    wrap(ev, recv, args, "Ljava/io/BufferedOutputStream;", kind)
}

class! {
    BUFFERED_OUTPUT_STREAM = "Ljava/io/BufferedOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => buffered_init;
    new "(Ljava/io/OutputStream;I)V" => buffered_init;
}

class! {
    DATA_OUTPUT_STREAM = "Ljava/io/DataOutputStream;" extends "Ljava/io/FilterOutputStream;"
        implements ["Ljava/io/DataOutput;"];
    new "(Ljava/io/OutputStream;)V" => |ev, recv, _, args| {
        wrap(ev, recv, args, "Ljava/io/DataOutputStream;", Out::Data(0))
    };
    fn "writeBoolean" "(Z)V" => data_write;
    fn "writeByte" | "writeShort" | "writeChar" | "writeInt" "(I)V" => data_write;
    fn "writeFloat" "(F)V" => data_write;
    fn "writeLong" "(J)V" => data_write;
    fn "writeDouble" "(D)V" => data_write;
    fn "writeBytes" | "writeChars" | "writeUTF" "(Ljava/lang/String;)V" => data_write_string;
    fn "size" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<OutStream, _>(h, |s| match s.kind {
            Out::Data(n) => n,
            _ => 0,
        })?)
    };
}

class! {
    CHECKED_OUTPUT_STREAM = "Ljava/util/zip/CheckedOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;Ljava/util/zip/Checksum;)V" => |ev, recv, _, args| {
        let kind = Out::Checked(arg(args, 2));
        wrap(ev, recv, args, "Ljava/util/zip/CheckedOutputStream;", kind)
    };
    fn "getChecksum" "()Ljava/util/zip/Checksum;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<OutStream, _>(h, |s| match &s.kind {
            Out::Checked(sum) => Some(sum.clone()),
            _ => None,
        })
    };
}

class! {
    DIGEST_OUTPUT_STREAM = "Ljava/security/DigestOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;Ljava/security/MessageDigest;)V" => |ev, recv, _, args| {
        let kind = Out::Digest {
            digest: arg(args, 2),
            on: true,
        };
        wrap(ev, recv, args, "Ljava/security/DigestOutputStream;", kind)
    };
    fn "getMessageDigest" "()Ljava/security/MessageDigest;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<OutStream, _>(h, |s| match &s.kind {
            Out::Digest { digest, .. } => Some(digest.clone()),
            _ => None,
        })
    };
    fn "on" "(Z)V" => |ev, _, h, _, _, args| {
        let flag = int(args, 1)? != 0;
        ev.charge(1)?;
        with::<OutStream, _>(h, |s| {
            if let Out::Digest { on, .. } = &mut s.kind {
                *on = flag;
            }
            None
        })
    };
}

class! {
    CIPHER_OUTPUT_STREAM = "Ljavax/crypto/CipherOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;Ljavax/crypto/Cipher;)V" => |ev, recv, _, args| {
        let kind = Out::Cipher(arg(args, 2));
        wrap(ev, recv, args, "Ljavax/crypto/CipherOutputStream;", kind)
    };
}

/// The deflating streams' constructor arguments after `out`: a `Deflater`, a buffer size, a
/// `syncFlush` flag, each optional.
fn deflater_out(
    ev: &mut Evaluator<'_, '_>,
    desc: &str,
    args: &[EvalValue],
    nowrap: bool,
) -> EvalResult<DeflaterOut> {
    if arg(args, 1).is_null() {
        return ev.throw_java(NPE, None);
    }
    let mut rest = desc
        .trim_start_matches("(Ljava/io/OutputStream;")
        .trim_end_matches(")V");
    let mut i = 2;
    let def = if let Some(r) = rest.strip_prefix("Ljava/util/zip/Deflater;") {
        rest = r;
        i += 1;
        let d = arg(args, 2);
        ev.object_id(&d)?;
        d
    } else {
        ev.alloc_native(make_native(Deflater::new(-1, nowrap)))?
    };
    let mut size = 512;
    if let Some(r) = rest.strip_prefix('I') {
        rest = r;
        size = int(args, i)?;
        i += 1;
        if size <= 0 {
            return ev.throw_java(IAE, Some("buffer size <= 0"));
        }
        if size as usize > crate::jdk::MAX_SIZE_ARG {
            return refuse(Reason::Size, "stream buffer size");
        }
    }
    let sync = rest == "Z" && int(args, i)? != 0;
    Ok(DeflaterOut {
        def,
        size: size as usize,
        sync,
    })
}

fn deflater_stream_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let d = deflater_out(ev, desc, args, false)?;
    let class = "Ljava/util/zip/DeflaterOutputStream;";
    wrap(ev, recv, args, class, Out::Deflater(d))
}

class! {
    DEFLATER_OUTPUT_STREAM = "Ljava/util/zip/DeflaterOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => deflater_stream_init;
    new "(Ljava/io/OutputStream;Z)V" => deflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;)V" => deflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;Z)V" => deflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;I)V" => deflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Deflater;IZ)V" => deflater_stream_init;
    fn "finish" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        if with::<OutStream, _>(h, |s| matches!(s.kind, Out::Zip(_)))? {
            zip_finish(ev, h)?;
        } else {
            deflate_finish(ev, h)?;
        }
        void()
    };
}

fn gzip_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let d = deflater_out(ev, desc, args, true)?;
    wrap(
        ev,
        recv,
        args,
        "Ljava/util/zip/GZIPOutputStream;",
        Out::Gzip(d, 0),
    )?;
    ev.out_write(&arg(args, 1), &[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0])
}

class! {
    GZIP_OUTPUT_STREAM = "Ljava/util/zip/GZIPOutputStream;" extends "Ljava/util/zip/DeflaterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => gzip_init;
    new "(Ljava/io/OutputStream;I)V" => gzip_init;
    new "(Ljava/io/OutputStream;Z)V" => gzip_init;
    new "(Ljava/io/OutputStream;IZ)V" => gzip_init;
}

class! {
    ZIP_OUTPUT_STREAM = "Ljava/util/zip/ZipOutputStream;" extends "Ljava/util/zip/DeflaterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => |ev, recv, desc, args| {
        let deflater = deflater_out(ev, desc, args, true)?;
        let kind = Out::Zip(ZipOut {
            deflater,
            method: 8,
            level: -1,
            current: None,
            done: Vec::new(),
            crc: 0,
            written: 0,
            comment: Vec::new(),
            finished: false,
        });
        wrap(ev, recv, args, "Ljava/util/zip/ZipOutputStream;", kind)
    };
    fn "putNextEntry" "(Ljava/util/zip/ZipEntry;)V" => zip_put_next;
    fn "closeEntry" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        zip_close_entry(ev, h)?;
        void()
    };
    fn "setMethod" "(I)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let m = int(args, 1)?;
        if m != 0 && m != 8 {
            return ev.throw_java(IAE, Some("invalid compression method"));
        }
        with_zip(h, |z| z.method = m)?;
        void()
    };
    fn "setLevel" "(I)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let level = int(args, 1)?;
        if !(-1..=9).contains(&level) {
            return ev.throw_java(IAE, Some("invalid compression level"));
        }
        let (_, def, ..) = deflater_parts(ev, h)?;
        if with::<Deflater, _>(&def, |d| d.total_in())? != 0 {
            return refuse(Reason::Unmodelled, "Deflater parameters changed mid-stream");
        }
        with::<Deflater, _>(&def, |d| *d = Deflater::new(level, true))?;
        with_zip(h, |z| z.level = level)?;
        void()
    };
    fn "setComment" "(Ljava/lang/String;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let c = ev.read_str_opt(&arg(args, 1))?.unwrap_or_default();
        if c.len() > 0xffff {
            return ev.throw_java(IAE, Some("ZIP file comment too long."));
        }
        with_zip(h, |z| z.comment = c.into_bytes())?;
        void()
    };
}

fn inflater_stream_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    if arg(args, 1).is_null() {
        return ev.throw_java(NPE, Some("Null output"));
    }
    let owns = desc == "(Ljava/io/OutputStream;)V";
    let inf = if owns {
        ev.alloc_native(make_native(Inflater::new(false)))?
    } else {
        arg(args, 2)
    };
    if inf.is_null() {
        return ev.throw_java(NPE, Some("Null inflater"));
    }
    let size = if desc.ends_with("I)V") {
        int(args, 3)?
    } else {
        512
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("Buffer size < 1"));
    }
    let size = size as usize;
    if size > crate::jdk::MAX_SIZE_ARG {
        return refuse(Reason::Size, "stream buffer size");
    }
    let kind = Out::Inflater { inf, size, owns };
    wrap(ev, recv, args, "Ljava/util/zip/InflaterOutputStream;", kind)
}

class! {
    INFLATER_OUTPUT_STREAM = "Ljava/util/zip/InflaterOutputStream;" extends "Ljava/io/FilterOutputStream;" implements [];
    new "(Ljava/io/OutputStream;)V" => inflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Inflater;)V" => inflater_stream_init;
    new "(Ljava/io/OutputStream;Ljava/util/zip/Inflater;I)V" => inflater_stream_init;
    fn "finish" "()V" => inflate_finish;
}
