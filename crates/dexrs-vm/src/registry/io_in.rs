//! The `java.io.InputStream` family: every stream reads through the one it wraps, so a program
//! that keeps using the inner stream, or wraps one of its own classes, sees the reads (sizes,
//! order and position) the original makes. Follows libcore's `OpenJDK` sources; the inflating
//! and archive streams are in [`super::zip`], the cipher stream's transform in
//! [`super::crypto`].

use dexrs_plugin::limits::limits;
use std::collections::VecDeque;
use std::rc::Rc;

use super::ClassDef;
use super::builtins::make_native;
use super::support::{
    Handled, IAE, IO_EXCEPTION, IOOBE, arg, downcast_ref, int, long, lost_state, range, ret_bool,
    ret_int, void, with,
};
use super::zip::{GzipIn, InflaterIn, ZipIn};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

pub(crate) const EOF: &str = "Ljava/io/EOFException;";
const NO_RESET: &str = "mark/reset not supported";
const CLOSED: &str = "Stream closed";

/// An `InputStream` and the stream it wraps (`FilterInputStream.in`).
#[derive(Debug)]
pub struct InStream {
    class: &'static str,
    pub(crate) input: EvalValue,
    pub(crate) kind: In,
}

/// What the class adds to [`InStream`].
#[derive(Debug)]
pub(crate) enum In {
    /// `InputStream` itself, below a program class.
    Base,
    /// `FilterInputStream`.
    Filter,
    /// `ByteArrayInputStream` over the caller's array.
    Bytes {
        buf: EvalValue,
        pos: usize,
        mark: usize,
        count: usize,
    },
    /// `BufferedInputStream`.
    Buffered(Buffered),
    /// `DataInputStream`.
    Data,
    /// `PushbackInputStream`.
    Pushback { buf: Vec<u8>, pos: usize },
    /// `SequenceInputStream`: the streams after `input`, or the enumeration giving them.
    Sequence {
        rest: VecDeque<EvalValue>,
        more: EvalValue,
    },
    /// `CheckedInputStream`.
    Checked { sum: EvalValue },
    /// `DigestInputStream`.
    Digest { digest: EvalValue, on: bool },
    /// `CipherInputStream`.
    Cipher {
        cipher: EvalValue,
        ready: VecDeque<u8>,
        done: bool,
        closed: bool,
    },
    /// `InflaterInputStream`.
    Inflater(InflaterIn),
    /// `GZIPInputStream`.
    Gzip(GzipIn),
    /// `ZipInputStream`.
    Zip(ZipIn),
}

#[derive(Debug)]
pub(crate) struct Buffered {
    buf: Vec<u8>,
    pos: usize,
    count: usize,
    mark: Option<usize>,
    limit: usize,
}

native_object!(InStream, s => s.class);

impl InStream {
    /// `new PushbackInputStream(input, size)`.
    pub(crate) fn pushback(input: EvalValue, size: usize) -> Self {
        Self {
            class: "Ljava/io/PushbackInputStream;",
            input,
            kind: In::Pushback {
                buf: vec![0; size],
                pos: size,
            },
        }
    }
}

fn init(ev: &mut Evaluator<'_, '_>, recv: &EvalValue, s: InStream) -> EvalResult<()> {
    ev.charge(1)?;
    ev.init_native_obj(recv, make_native(s))
}

/// A constructor of a stream over argument 1.
pub(crate) fn wrap(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    args: &[EvalValue],
    class: &'static str,
    kind: In,
) -> EvalResult<()> {
    let input = arg(args, 1);
    init(ev, recv, InStream { class, input, kind })
}

impl Evaluator<'_, '_> {
    /// A `ByteArrayInputStream` over `bytes`.
    pub(crate) fn new_byte_stream(&mut self, bytes: &[u8]) -> EvalResult<EvalValue> {
        let buf = self.new_bytes(bytes)?;
        self.alloc_native(make_native(InStream {
            class: "Ljava/io/ByteArrayInputStream;",
            input: EvalValue::Null,
            kind: In::Bytes {
                buf,
                pos: 0,
                mark: 0,
                count: bytes.len(),
            },
        }))
    }

    /// `s.read(b, 0, len)`, virtually: the bytes read (at most `len`), `None` at the end.
    pub(crate) fn in_read(&mut self, s: &EvalValue, len: usize) -> EvalResult<Option<Vec<u8>>> {
        let id = self.object_id(s)?;
        if !self.has_program_method_override(s, "read", "([BII)I") {
            if let Some(h) = self.native_of::<InStream>(s) {
                return self.nested(|ev| native_read(ev, s, &h, len));
            }
            if let Some(out) = self.leaf_read(id, len)? {
                return Ok(out);
            }
        }
        // A program class or a stream of the helper session: a real call over a real array.
        let len = len.min(8192);
        let buf = self.heap.array("[B", ArrData::B(vec![0; len]))?;
        let n = self.java_call_int(
            s,
            "read",
            "([BII)I",
            &[buf.clone(), EvalValue::I32(0), EvalValue::I32(len as i32)],
        )?;
        if n < 0 {
            return Ok(None);
        }
        self.bytes_at(&buf, 0, n.min(len as i32)).map(Some)
    }

    /// Reads from the snapshot-backed leaf streams (`FileInputStream`, asset streams).
    #[allow(clippy::option_option, reason = "not a leaf, or the end of the stream")]
    fn leaf_read(&mut self, id: ObjId, len: usize) -> EvalResult<Option<Option<Vec<u8>>>> {
        self.charge(1)?;
        let taken = match self.heap.get_mut(id) {
            Some(Obj::ByteArrayStream { bytes, pos }) => Some(take(bytes, pos, len)),
            _ => match self.android_obj_by_id_mut(id) {
                Some(AndroidObj::FileInputStream {
                    data, pos, closed, ..
                }) => {
                    if *closed {
                        return self.throw_java(IO_EXCEPTION, Some("Stream Closed"));
                    }
                    Some(take(data, pos, len))
                }
                _ => None,
            },
        };
        if let Some(Some(b)) = &taken {
            self.charge(b.len() as u64)?;
        }
        Ok(taken)
    }

    /// `s.read()`, virtually.
    pub(crate) fn in_read1(&mut self, s: &EvalValue) -> EvalResult<Option<u8>> {
        if !self.has_program_method_override(s, "read", "()I") {
            if let Some(h) = self.native_of::<InStream>(s) {
                return self.nested(|ev| native_read1(ev, s, &h));
            }
        }
        let v = self.java_call_int(s, "read", "()I", &[])?;
        Ok((v >= 0).then_some(v as u8))
    }

    /// `s.read(b, off, len)`, virtually, over the caller's own array.
    pub(crate) fn in_read_into(
        &mut self,
        s: &EvalValue,
        b: &EvalValue,
        off: i32,
        len: i32,
    ) -> EvalResult<i32> {
        self.object_id(s)?;
        let modelled = self.is_local_input_stream(s)
            && !self.has_program_method_override(s, "read", "([BII)I");
        if !modelled {
            let args = [b.clone(), EvalValue::I32(off), EvalValue::I32(len)];
            return self.java_call_int(s, "read", "([BII)I", &args);
        }
        let total = self.array_len(b)?;
        let Some(r) = range(off, len, total) else {
            return self.throw_java(IOOBE, None);
        };
        if r.is_empty() && !self.reports_end_first(s) {
            return Ok(0);
        }
        match self.in_read(s, r.len())? {
            Some(got) => {
                self.store_bytes(b, r.start, &got)?;
                Ok(got.len() as i32)
            }
            None => Ok(-1),
        }
    }

    /// `ByteArrayInputStream.read(b, off, 0)` is -1 at the end, where others return 0.
    fn reports_end_first(&self, s: &EvalValue) -> bool {
        self.native_of::<InStream>(s).is_some_and(|h| {
            downcast_ref::<InStream>(&h).is_some_and(|s| matches!(s.kind, In::Bytes { .. }))
        })
    }

    /// Assigns `FilterInputStream.in` or `FilterOutputStream.out` of `s`; `false` when `s` is
    /// neither.
    pub(crate) fn set_wrapped_stream(
        &mut self,
        s: &EvalValue,
        stream: &EvalValue,
    ) -> EvalResult<bool> {
        if let Some(h) = self.native_of::<InStream>(s) {
            with::<InStream, _>(&h, |s| s.input = stream.clone())?;
            return Ok(true);
        }
        if let Some(h) = self.native_of::<super::io_out::OutStream>(s) {
            with::<super::io_out::OutStream, _>(&h, |s| s.output = stream.clone())?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Whether `v` is an `InputStream` this process holds (a program's own subclass included).
    pub(crate) fn is_local_input_stream(&self, v: &EvalValue) -> bool {
        let EvalValue::Ref(id) = v else {
            return false;
        };
        self.native_of::<InStream>(v).is_some()
            || matches!(self.heap.get(*id), Some(Obj::ByteArrayStream { .. }))
            || matches!(
                self.android_obj_by_id(*id),
                Some(AndroidObj::FileInputStream { .. })
            )
    }

    /// Everything left in `s`, read as `readAllBytes` does.
    pub(crate) fn in_drain(&mut self, s: &EvalValue) -> EvalResult<Vec<u8>> {
        let mut out = Vec::new();
        while let Some(b) = self.in_read(s, 8192)? {
            if out.len().saturating_add(b.len()) > limits().zip_entry_bytes {
                return refuse(Reason::Size, "InputStream exceeds budget");
            }
            out.extend(b);
        }
        Ok(out)
    }

    /// Up to `n` bytes of `s`, read until they are complete or the stream ends (`readNBytes`).
    pub(crate) fn in_read_n(&mut self, s: &EvalValue, n: usize) -> EvalResult<Vec<u8>> {
        let mut out = Vec::new();
        while out.len() < n {
            match self.in_read(s, (n - out.len()).min(1 << 16))? {
                Some(b) => out.extend(b),
                None => break,
            }
            if out.len() > limits().zip_entry_bytes {
                return refuse(Reason::Size, "InputStream exceeds budget");
            }
        }
        Ok(out)
    }

    /// `DataInputStream.readFully` of `n` bytes.
    pub(crate) fn in_read_fully(&mut self, s: &EvalValue, n: usize) -> EvalResult<Vec<u8>> {
        let out = self.in_read_n(s, n)?;
        if out.len() < n {
            return self.throw_java(EOF, None);
        }
        Ok(out)
    }

    pub(crate) fn in_available(&mut self, s: &EvalValue) -> EvalResult<i32> {
        self.java_call_int(s, "available", "()I", &[])
    }

    pub(crate) fn in_close(&mut self, s: &EvalValue) -> EvalResult<()> {
        self.java_call(s, "close", "()V", &[]).map(|_| ())
    }

    fn in_skip(&mut self, s: &EvalValue, n: i64) -> EvalResult<i64> {
        match self.java_call(s, "skip", "(J)J", &[EvalValue::I64(n)])? {
            Some(EvalValue::I64(k)) => Ok(k),
            _ => refuse(Reason::Unmodelled, "InputStream.skip result"),
        }
    }
}

fn take(data: &Rc<[u8]>, pos: &mut usize, len: usize) -> Option<Vec<u8>> {
    let rest = data.get(*pos..).unwrap_or(&[]);
    if rest.is_empty() {
        return None;
    }
    let out = rest.get(..len.min(rest.len())).unwrap_or(&[]).to_vec();
    *pos += out.len();
    Some(out)
}

/// The wrapped stream of `h`.
fn input(h: &super::NativeHandle) -> EvalResult<EvalValue> {
    with::<InStream, _>(h, |s| s.input.clone())
}

/// `BufferedInputStream.fill()`.
fn fill(ev: &mut Evaluator<'_, '_>, h: &super::NativeHandle) -> EvalResult<()> {
    let (input, room) = with::<InStream, _>(h, |s| {
        let In::Buffered(b) = &mut s.kind else {
            return (EvalValue::Null, 0);
        };
        match b.mark {
            None => b.pos = 0,
            Some(m) if b.pos >= b.buf.len() => {
                if m > 0 {
                    b.buf.copy_within(m..b.pos, 0);
                    b.pos -= m;
                    b.mark = Some(0);
                } else if b.buf.len() >= b.limit {
                    b.mark = None;
                    b.pos = 0;
                } else {
                    let grown = (b.pos * 2).min(b.limit);
                    b.buf.resize(grown, 0);
                }
            }
            Some(_) => {}
        }
        b.count = b.pos;
        (s.input.clone(), b.buf.len() - b.pos)
    })?;
    if input.is_null() {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    if let Some(got) = ev.in_read(&input, room)? {
        with::<InStream, _>(h, |s| {
            if let In::Buffered(b) = &mut s.kind {
                let end = b.pos + got.len();
                if let Some(dst) = b.buf.get_mut(b.pos..end) {
                    dst.copy_from_slice(&got);
                    b.count = end;
                }
            }
        })?;
    }
    Ok(())
}

/// What `BufferedInputStream` has buffered, up to `len` bytes; `None` when closed.
fn buffered_take(h: &super::NativeHandle, len: usize) -> EvalResult<Option<Vec<u8>>> {
    with::<InStream, _>(h, |s| match &mut s.kind {
        In::Buffered(b) if !b.buf.is_empty() => {
            let n = len.min(b.count.saturating_sub(b.pos));
            let out = b.buf.get(b.pos..b.pos + n).unwrap_or(&[]).to_vec();
            b.pos += n;
            Some(out)
        }
        _ => None,
    })
}

fn native_read1(
    ev: &mut Evaluator<'_, '_>,
    this: &EvalValue,
    h: &super::NativeHandle,
) -> EvalResult<Option<u8>> {
    let forwards = with::<InStream, _>(h, |s| match s.kind {
        In::Base => None,
        In::Filter | In::Data => Some(true),
        _ => Some(false),
    })?;
    match forwards {
        None => refuse(Reason::Unmodelled, "InputStream.read is abstract"),
        Some(true) => {
            let input = input(h)?;
            ev.in_read1(&input)
        }
        // A one-byte read of the class's own array read: `read(b, 0, 1)` fills the same way.
        Some(false) => loop {
            match native_read(ev, this, h, 1)? {
                None => return Ok(None),
                Some(b) => {
                    if let Some(&b) = b.first() {
                        return Ok(Some(b));
                    }
                }
            }
        },
    }
}

fn native_read(
    ev: &mut Evaluator<'_, '_>,
    this: &EvalValue,
    h: &super::NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    enum Step {
        Done(Option<Vec<u8>>),
        Array(EvalValue, usize, usize),
        Base,
        Forward(EvalValue, Option<EvalValue>),
        Buffered,
        Pushback(EvalValue, Vec<u8>),
        Sequence,
        Cipher,
        Inflater,
        Gzip,
        Zip,
        Closed,
    }
    ev.charge(1)?;
    let step = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Base => Step::Base,
        In::Filter | In::Data => Step::Forward(s.input.clone(), None),
        In::Bytes {
            buf, pos, count, ..
        } => {
            if *pos >= *count {
                Step::Done(None)
            } else {
                let n = len.min(*count - *pos);
                let at = *pos;
                *pos += n;
                Step::Array(buf.clone(), at, n)
            }
        }
        In::Buffered(_) => Step::Buffered,
        In::Pushback { .. } if s.input.is_null() => Step::Closed,
        In::Pushback { buf, pos } => {
            let n = len.min(buf.len() - *pos);
            let head = buf.get(*pos..*pos + n).unwrap_or(&[]).to_vec();
            *pos += n;
            Step::Pushback(s.input.clone(), head)
        }
        In::Sequence { .. } => Step::Sequence,
        In::Checked { sum } => Step::Forward(s.input.clone(), Some(sum.clone())),
        In::Digest { digest, on } => Step::Forward(s.input.clone(), on.then(|| digest.clone())),
        In::Cipher { .. } => Step::Cipher,
        In::Inflater(_) => Step::Inflater,
        In::Gzip(_) => Step::Gzip,
        In::Zip(_) => Step::Zip,
    })?;
    match step {
        Step::Done(out) => Ok(out),
        Step::Closed => ev.throw_java(IO_EXCEPTION, Some(CLOSED)),
        Step::Array(buf, at, n) => ev.bytes_at(&buf, at as i32, n as i32).map(Some),
        Step::Base => {
            // `InputStream.read(byte[], int, int)`: one virtual `read()` per byte.
            let Some(first) = ev.in_read1(this)? else {
                return Ok(None);
            };
            let mut out = vec![first];
            while out.len() < len {
                match ev.in_read1(this)? {
                    Some(b) => out.push(b),
                    None => break,
                }
            }
            Ok(Some(out))
        }
        Step::Forward(input, tap) => {
            let got = ev.in_read(&input, len)?;
            if let (Some(tap), Some(b)) = (tap, &got) {
                ev.tap(&tap, b)?;
            }
            Ok(got)
        }
        Step::Buffered => buffered_read(ev, h, len),
        Step::Pushback(input, mut head) => {
            if head.len() == len {
                return Ok(Some(head));
            }
            match ev.in_read(&input, len - head.len())? {
                Some(b) => head.extend(b),
                None if head.is_empty() => return Ok(None),
                None => {}
            }
            Ok(Some(head))
        }
        Step::Sequence => loop {
            let input = input(h)?;
            if input.is_null() {
                return Ok(None);
            }
            if let Some(b) = ev.in_read(&input, len)? {
                return Ok(Some(b));
            }
            next_stream(ev, h)?;
        },
        Step::Cipher => cipher_read(ev, h, len),
        Step::Inflater => super::zip::inflater_read(ev, h, len),
        Step::Gzip => super::zip::gzip_read(ev, h, len),
        Step::Zip => super::zip::zip_read(ev, h, len),
    }
}

/// `BufferedInputStream.read(byte[], int, int)`.
fn buffered_read(
    ev: &mut Evaluator<'_, '_>,
    h: &super::NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    let mut out: Vec<u8> = Vec::new();
    loop {
        let want = len - out.len();
        let Some(mut got) = buffered_take(h, want)? else {
            return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
        };
        if got.is_empty() {
            let direct = with::<InStream, _>(h, |s| match &s.kind {
                In::Buffered(b) => want >= b.buf.len() && b.mark.is_none(),
                _ => false,
            })?;
            if direct {
                let input = input(h)?;
                if input.is_null() {
                    return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
                }
                got = ev.in_read(&input, want)?.unwrap_or_default();
            } else {
                fill(ev, h)?;
                got = buffered_take(h, want)?.unwrap_or_default();
            }
        }
        if got.is_empty() {
            return Ok((!out.is_empty()).then_some(out));
        }
        out.extend(got);
        if out.len() >= len {
            return Ok(Some(out));
        }
        let input = input(h)?;
        if !input.is_null() && ev.in_available(&input)? <= 0 {
            return Ok(Some(out));
        }
    }
}

/// `SequenceInputStream.nextStream()`.
fn next_stream(ev: &mut Evaluator<'_, '_>, h: &super::NativeHandle) -> EvalResult<()> {
    let (old, next, more) = with::<InStream, _>(h, |s| {
        let old = s.input.clone();
        match &mut s.kind {
            In::Sequence { rest, more } => (old, rest.pop_front(), more.clone()),
            _ => (old, None, EvalValue::Null),
        }
    })?;
    if !old.is_null() {
        ev.in_close(&old)?;
    }
    let next = match next {
        Some(n) => n,
        None if !more.is_null() && ev.java_call_int(&more, "hasMoreElements", "()Z", &[])? != 0 => {
            ev.java_call(&more, "nextElement", "()Ljava/lang/Object;", &[])?
                .unwrap_or(EvalValue::Null)
        }
        None => EvalValue::Null,
    };
    with::<InStream, _>(h, |s| s.input = next)
}

/// `CipherInputStream.read`: decrypts 512 input bytes at a time.
fn cipher_read(
    ev: &mut Evaluator<'_, '_>,
    h: &super::NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    loop {
        let (out, state) = with::<InStream, _>(h, |s| match &mut s.kind {
            In::Cipher {
                cipher,
                ready,
                done,
                ..
            } => {
                let n = len.min(ready.len());
                let out: Vec<u8> = ready.drain(..n).collect();
                (out, Some((s.input.clone(), cipher.clone(), *done)))
            }
            _ => (Vec::new(), None),
        })?;
        if !out.is_empty() || len == 0 {
            return Ok(Some(out));
        }
        let Some((input, cipher, done)) = state else {
            return Err(lost_state());
        };
        if done {
            return Ok(None);
        }
        let (more, last) = if let Some(b) = ev.in_read(&input, 512)? {
            (ev.cipher_update(&cipher, &b)?, false)
        } else {
            with::<InStream, _>(h, |s| {
                if let In::Cipher { done, .. } = &mut s.kind {
                    *done = true;
                }
            })?;
            (ev.cipher_finish_io(&cipher)?, true)
        };
        with::<InStream, _>(h, |s| {
            if let In::Cipher { ready, .. } = &mut s.kind {
                ready.extend(&more);
            }
        })?;
        if last && more.is_empty() {
            return Ok(None);
        }
    }
}

impl Evaluator<'_, '_> {
    /// Feeds `b` to a `Checksum` or `MessageDigest`.
    pub(crate) fn tap(&mut self, sink: &EvalValue, b: &[u8]) -> EvalResult<()> {
        let arr = self.new_bytes(b)?;
        let args = [arr, EvalValue::I32(0), EvalValue::I32(b.len() as i32)];
        self.java_call(sink, "update", "([BII)V", &args).map(|_| ())
    }
}

// ---------------------------------------------------------------------------
// Members every stream has
// ---------------------------------------------------------------------------

fn this(id: ObjId) -> EvalValue {
    EvalValue::Ref(id)
}

fn read1(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ret_int(native_read1(ev, &this(id), h)?.map_or(-1, i32::from))
}

fn read_array(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &super::NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let b = arg(args, 1);
    let data_input =
        with::<InStream, _>(h, |s| matches!(s.kind, In::Data).then(|| s.input.clone()))?;
    if desc == "([B)I" {
        // `read(b, 0, b.length)`: of this stream, virtually; `DataInputStream` asks the inner.
        let len = ev.array_len(&b)? as i32;
        let target = data_input.unwrap_or_else(|| this(id));
        return ret_int(ev.in_read_into(&target, &b, 0, len)?);
    }
    let (off, len) = (int(args, 2)?, int(args, 3)?);
    let forward = with::<InStream, _>(h, |s| {
        matches!(s.kind, In::Filter | In::Data).then(|| s.input.clone())
    })?;
    if let Some(input) = forward {
        return ret_int(ev.in_read_into(&input, &b, off, len)?);
    }
    let total = ev.array_len(&b)?;
    let Some(r) = range(off, len, total) else {
        return ev.throw_java(IOOBE, None);
    };
    if r.is_empty() && !ev.reports_end_first(&this(id)) {
        return ret_int(0);
    }
    match native_read(ev, &this(id), h, r.len())? {
        Some(got) => {
            ev.store_bytes(&b, r.start, &got)?;
            ret_int(got.len() as i32)
        }
        None => ret_int(-1),
    }
}

fn read_all(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &super::NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if name == "readAllBytes" {
        let all = ev.in_drain(&this(id))?;
        return ev.new_bytes(&all).map(Some);
    }
    if desc == "(I)[B" {
        let Ok(n) = usize::try_from(int(args, 1)?) else {
            return ev.throw_java(IAE, Some("len < 0"));
        };
        let some = ev.in_read_n(&this(id), n)?;
        return ev.new_bytes(&some).map(Some);
    }
    // readNBytes(byte[], int, int)
    let b = arg(args, 1);
    let total = ev.array_len(&b)?;
    let Some(r) = range(int(args, 2)?, int(args, 3)?, total) else {
        return ev.throw_java(IOOBE, None);
    };
    let some = ev.in_read_n(&this(id), r.len())?;
    ev.store_bytes(&b, r.start, &some)?;
    ret_int(some.len() as i32)
}

fn transfer_to(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &super::NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let out = arg(args, 1);
    ev.object_id(&out)?;
    let mut n = 0i64;
    while let Some(b) = ev.in_read(&this(id), 8192)? {
        n += b.len() as i64;
        ev.out_write(&out, &b)?;
    }
    Ok(Some(EvalValue::I64(n)))
}

fn skip(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    enum How {
        Done(i64),
        Forward(EvalValue, i64, i64),
        Buffered,
        Read,
        ReadStrict,
        Closed,
    }
    let n = long(args, 1)?;
    ev.charge(1)?;
    let how = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Base | In::Sequence { .. } | In::Checked { .. } => How::Read,
        In::Filter | In::Data | In::Digest { .. } => How::Forward(s.input.clone(), n, 0),
        In::Bytes { pos, count, .. } => {
            let k = n.clamp(0, (count.saturating_sub(*pos)) as i64);
            *pos += k as usize;
            How::Done(k)
        }
        In::Buffered(_) => How::Buffered,
        In::Pushback { .. } if s.input.is_null() => How::Closed,
        In::Pushback { buf, pos } => {
            let k = n.clamp(0, (buf.len() - *pos) as i64);
            *pos += k as usize;
            if n > k {
                How::Forward(s.input.clone(), n - k, k)
            } else {
                How::Done(k)
            }
        }
        In::Cipher { ready, .. } => {
            let k = n.clamp(0, ready.len() as i64);
            ready.drain(..k as usize);
            How::Done(k)
        }
        In::Inflater(_) | In::Gzip(_) | In::Zip(_) => How::ReadStrict,
    })?;
    let skipped = match how {
        How::Done(k) => k,
        How::Closed => return ev.throw_java(IO_EXCEPTION, Some(CLOSED)),
        How::Forward(input, rest, before) => before + ev.in_skip(&input, rest)?,
        How::Buffered => {
            if n <= 0 {
                0
            } else {
                let mut got = match buffered_take(h, n.min(1 << 30) as usize)? {
                    Some(b) => b.len() as i64,
                    None => return ev.throw_java(IO_EXCEPTION, Some(CLOSED)),
                };
                if got == 0 {
                    let (input, marked) = with::<InStream, _>(h, |s| {
                        let marked = matches!(&s.kind, In::Buffered(b) if b.mark.is_some());
                        (s.input.clone(), marked)
                    })?;
                    if marked {
                        fill(ev, h)?;
                        got = buffered_take(h, n.min(1 << 30) as usize)?
                            .map_or(0, |b| b.len() as i64);
                    } else {
                        got = ev.in_skip(&input, n)?;
                    }
                }
                got
            }
        }
        How::ReadStrict if n < 0 => return ev.throw_java(IAE, Some("negative skip length")),
        How::Read | How::ReadStrict => {
            let mut left = n.max(0);
            while left > 0 {
                match ev.in_read(&this(id), left.min(2048) as usize)? {
                    Some(b) => left -= b.len() as i64,
                    None => break,
                }
            }
            n.max(0) - left
        }
    };
    Ok(Some(EvalValue::I64(skipped)))
}

fn available(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    enum How {
        Done(usize),
        Plus(usize, EvalValue),
        Closed,
    }
    ev.charge(1)?;
    let how = with::<InStream, _>(h, |s| match &s.kind {
        In::Base => How::Done(0),
        In::Sequence { .. } if s.input.is_null() => How::Done(0),
        In::Filter | In::Data | In::Checked { .. } | In::Digest { .. } | In::Sequence { .. } => {
            How::Plus(0, s.input.clone())
        }
        In::Bytes { pos, count, .. } => How::Done(count.saturating_sub(*pos)),
        In::Buffered(_) | In::Pushback { .. } if s.input.is_null() => How::Closed,
        In::Buffered(b) => How::Plus(b.count.saturating_sub(b.pos), s.input.clone()),
        In::Pushback { buf, pos } => How::Plus(buf.len() - pos, s.input.clone()),
        In::Cipher { ready, .. } => How::Done(ready.len()),
        In::Inflater(i) if i.closed => How::Closed,
        In::Gzip(g) if g.inflater.closed => How::Closed,
        In::Zip(z) if z.closed => How::Closed,
        In::Inflater(i) => How::Done(usize::from(!i.at_end())),
        In::Gzip(g) => How::Done(usize::from(!g.eos && !g.inflater.reach_eof)),
        In::Zip(z) => How::Done(usize::from(!z.entry_eof)),
    })?;
    match how {
        How::Done(n) => ret_int(n as i32),
        How::Plus(n, input) => {
            let more = ev.in_available(&input)?;
            ret_int(more.saturating_add(n as i32))
        }
        How::Closed => ev.throw_java(IO_EXCEPTION, Some(CLOSED)),
    }
}

fn close(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let sequence = with::<InStream, _>(h, |s| matches!(s.kind, In::Sequence { .. }))?;
    if sequence {
        while !input(h)?.is_null() {
            next_stream(ev, h)?;
        }
        return void();
    }
    let (input, finish) = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Base | In::Bytes { .. } => (EvalValue::Null, None),
        // These drop their stream, so that a second close does nothing.
        In::Buffered(b) => {
            b.buf = Vec::new();
            (std::mem::replace(&mut s.input, EvalValue::Null), None)
        }
        In::Pushback { .. } => (std::mem::replace(&mut s.input, EvalValue::Null), None),
        In::Cipher {
            cipher,
            ready,
            done,
            closed,
        } => {
            if std::mem::replace(closed, true) {
                (EvalValue::Null, None)
            } else {
                ready.clear();
                let unread = !std::mem::replace(done, true);
                (s.input.clone(), unread.then(|| cipher.clone()))
            }
        }
        In::Inflater(_) | In::Gzip(_) | In::Zip(_) => {
            let i = match &mut s.kind {
                In::Inflater(i) => i,
                In::Gzip(g) => {
                    g.eos = true;
                    &mut g.inflater
                }
                In::Zip(z) => {
                    z.closed = true;
                    &mut z.inflater
                }
                _ => return (EvalValue::Null, None),
            };
            if std::mem::replace(&mut i.closed, true) {
                (EvalValue::Null, None)
            } else {
                super::zip::end_owned(ev, i);
                (s.input.clone(), None)
            }
        }
        _ => (s.input.clone(), None),
    })?;
    if !input.is_null() {
        ev.in_close(&input)?;
    }
    if let Some(cipher) = finish {
        // `CipherInputStream.close()` resets the cipher and ignores what `doFinal` throws.
        ev.cipher_reset_quietly(&cipher)?;
    }
    void()
}

fn mark(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let limit = int(args, 1)?;
    ev.charge(1)?;
    let forward = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Bytes { pos, mark, .. } => {
            *mark = *pos;
            None
        }
        In::Buffered(b) => {
            b.limit = limit.max(0) as usize;
            b.mark = Some(b.pos);
            None
        }
        In::Filter | In::Data | In::Checked { .. } | In::Digest { .. } | In::Cipher { .. } => {
            Some(s.input.clone())
        }
        _ => None,
    })?;
    if let Some(input) = forward {
        ev.java_call(&input, "mark", "(I)V", &[EvalValue::I32(limit)])?;
    }
    void()
}

fn reset(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let how = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Bytes { pos, mark, .. } => {
            *pos = *mark;
            Ok(None)
        }
        In::Buffered(b) if b.buf.is_empty() => Err(CLOSED),
        In::Buffered(b) => match b.mark {
            Some(m) => {
                b.pos = m;
                Ok(None)
            }
            None => Err("Resetting to invalid mark"),
        },
        In::Filter | In::Data | In::Checked { .. } | In::Digest { .. } | In::Cipher { .. } => {
            Ok(Some(s.input.clone()))
        }
        _ => Err(NO_RESET),
    })?;
    match how {
        Ok(None) => void(),
        Ok(Some(input)) => ev.java_call(&input, "reset", "()V", &[]),
        Err(msg) => ev.throw_java(IO_EXCEPTION, Some(msg)),
    }
}

fn mark_supported(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let how = with::<InStream, _>(h, |s| match s.kind {
        In::Bytes { .. } | In::Buffered(_) => Ok(true),
        In::Filter | In::Data | In::Checked { .. } | In::Digest { .. } => Err(s.input.clone()),
        _ => Ok(false),
    })?;
    match how {
        Ok(b) => ret_bool(b),
        Err(input) => ret_bool(ev.java_call_int(&input, "markSupported", "()Z", &[])? != 0),
    }
}

// ---------------------------------------------------------------------------
// DataInputStream
// ---------------------------------------------------------------------------

fn data_read(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let input = input(h)?;
    if matches!(name, "readBoolean" | "readByte" | "readUnsignedByte") {
        let Some(b) = ev.in_read1(&input)? else {
            return ev.throw_java(EOF, None);
        };
        return ret_int(match name {
            "readBoolean" => i32::from(b != 0),
            "readByte" => i32::from(b as i8),
            _ => i32::from(b),
        });
    }
    let width = match name {
        "readShort" | "readUnsignedShort" | "readChar" => 2,
        "readInt" | "readFloat" => 4,
        _ => 8,
    };
    let v = ev
        .in_read_fully(&input, width)?
        .iter()
        .fold(0u64, |a, &b| (a << 8) | u64::from(b));
    Ok(Some(match name {
        "readShort" => EvalValue::I32(i32::from(v as i16)),
        "readUnsignedShort" | "readChar" | "readInt" | "readFloat" => EvalValue::I32(v as i32),
        _ => EvalValue::I64(v as i64),
    }))
}

fn data_read_fully(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let b = arg(args, 1);
    let total = ev.array_len(&b)?;
    let (off, len) = if desc == "([B)V" {
        (0, total as i32)
    } else {
        (int(args, 2)?, int(args, 3)?)
    };
    let Some(r) = range(off, len, total) else {
        return ev.throw_java(IOOBE, None);
    };
    let input = input(h)?;
    // What was read before the end stays in the array.
    let got = ev.in_read_n(&input, r.len())?;
    ev.store_bytes(&b, r.start, &got)?;
    if got.len() < r.len() {
        return ev.throw_java(EOF, None);
    }
    void()
}

fn data_skip_bytes(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let n = int(args, 1)?;
    let input = input(h)?;
    let mut total = 0;
    while total < n {
        let k = ev.in_skip(&input, i64::from(n - total))?;
        if k <= 0 {
            break;
        }
        total += k as i32;
    }
    ret_int(total)
}

fn data_read_line(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let mut stream = input(h)?;
    let mut line = Vec::new();
    loop {
        match ev.in_read1(&stream)? {
            None if line.is_empty() => return Ok(Some(EvalValue::Null)),
            None | Some(b'\n') => break,
            Some(b'\r') => {
                if let Some(b) = ev.in_read1(&stream)?.filter(|&b| b != b'\n') {
                    // The byte after a lone CR goes back: `in` becomes a PushbackInputStream.
                    let pushed = with_pushback(ev.native_of::<InStream>(&stream).as_ref(), b)?;
                    if !pushed {
                        stream = ev.alloc_native(make_native(InStream {
                            class: "Ljava/io/PushbackInputStream;",
                            input: stream,
                            kind: In::Pushback {
                                buf: vec![b],
                                pos: 0,
                            },
                        }))?;
                        with::<InStream, _>(h, |s| s.input = stream.clone())?;
                    }
                }
                break;
            }
            Some(b) => line.push(u16::from(b)),
        }
    }
    ev.new_units(line).map(Some)
}

fn with_pushback(h: Option<&super::NativeHandle>, b: u8) -> EvalResult<bool> {
    let Some(h) = h else {
        return Ok(false);
    };
    with::<InStream, _>(h, |s| match &mut s.kind {
        In::Pushback { buf, pos } if *pos > 0 => {
            *pos -= 1;
            if let Some(slot) = buf.get_mut(*pos) {
                *slot = b;
            }
            true
        }
        _ => false,
    })
}

/// `DataInputStream.readUTF()` of `input`.
fn read_utf(ev: &mut Evaluator<'_, '_>, input: &EvalValue) -> Handled {
    let n = ev
        .in_read_fully(input, 2)?
        .iter()
        .fold(0usize, |a, &b| (a << 8) | usize::from(b));
    let raw = ev.in_read_fully(input, n)?;
    if let Ok(units) = crate::jdk::io::decode_modified_utf8(&raw) {
        ev.new_units(units).map(Some)
    } else {
        let msg = match malformed_at(&raw) {
            None => "malformed input: partial character at end".to_owned(),
            Some(at) => format!("malformed input around byte {at}"),
        };
        ev.throw_java("Ljava/io/UTFDataFormatException;", Some(&msg))
    }
}

/// Where libcore's `readUTF` reports the first malformed group of `raw`, `None` for a group
/// the data ends in.
fn malformed_at(raw: &[u8]) -> Option<usize> {
    let cont = |i: usize| raw.get(i).is_some_and(|b| b & 0xc0 == 0x80);
    let mut i = 0;
    while let Some(&b) = raw.get(i) {
        let n = match b >> 4 {
            0..=7 => 1,
            12 | 13 => 2,
            14 => 3,
            _ => return Some(i),
        };
        if i + n > raw.len() {
            return None;
        }
        if (1..n).any(|k| !cont(i + k)) {
            // Past the whole group of two, and short of the last byte of three.
            return Some(i + 2);
        }
        i += n;
    }
    None
}

// ---------------------------------------------------------------------------
// The classes
// ---------------------------------------------------------------------------

pub static ALL_CLASSES: &[&ClassDef] = &[
    &INPUT_STREAM,
    &FILTER_INPUT_STREAM,
    &BYTE_ARRAY_INPUT_STREAM,
    &BUFFERED_INPUT_STREAM,
    &DATA_INPUT_STREAM,
    &PUSHBACK_INPUT_STREAM,
    &SEQUENCE_INPUT_STREAM,
    &CHECKED_INPUT_STREAM,
    &DIGEST_INPUT_STREAM,
    &CIPHER_INPUT_STREAM,
];

class! {
    /// The base class; its constructor runs below a program subclass.
    INPUT_STREAM = "Ljava/io/InputStream;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Closeable;", "Ljava/lang/AutoCloseable;"];
    new "()V" => |ev, recv, _, args| wrap(ev, recv, args, "Ljava/io/InputStream;", In::Base);
    fn "read" "()I" => read1;
    fn "read" "([B)I" => read_array;
    fn "read" "([BII)I" => read_array;
    fn "readAllBytes" "()[B" => read_all;
    fn "readNBytes" "(I)[B" => read_all;
    fn "readNBytes" "([BII)I" => read_all;
    fn "transferTo" "(Ljava/io/OutputStream;)J" => transfer_to;
    fn "skip" "(J)J" => skip;
    fn "available" "()I" => available;
    fn "close" "()V" => close;
    fn "mark" "(I)V" => mark;
    fn "reset" "()V" => reset;
    fn "markSupported" "()Z" => mark_supported;
}

class! {
    FILTER_INPUT_STREAM = "Ljava/io/FilterInputStream;" extends "Ljava/io/InputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => |ev, recv, _, args| {
        wrap(ev, recv, args, "Ljava/io/FilterInputStream;", In::Filter)
    };
    iget "in" "Ljava/io/InputStream;" => |ev, h, _, _| {
        ev.charge(1)?;
        input(h).map(Some)
    };
}

class! {
    BYTE_ARRAY_INPUT_STREAM = "Ljava/io/ByteArrayInputStream;" extends "Ljava/io/InputStream;" implements [];
    new "([B)V" => bytes_init;
    new "([BII)V" => bytes_init;
}

fn bytes_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let buf = arg(args, 1);
    let total = ev.array_len(&buf)?;
    let (pos, count) = if desc == "([B)V" {
        (0, total)
    } else {
        let (off, len) = (int(args, 2)?, int(args, 3)?);
        let end = i64::from(off) + i64::from(len);
        (off.max(0) as usize, end.clamp(0, total as i64) as usize)
    };
    init(
        ev,
        recv,
        InStream {
            class: "Ljava/io/ByteArrayInputStream;",
            input: EvalValue::Null,
            kind: In::Bytes {
                buf,
                pos,
                mark: pos,
                count,
            },
        },
    )
}

class! {
    BUFFERED_INPUT_STREAM = "Ljava/io/BufferedInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => buffered_init;
    new "(Ljava/io/InputStream;I)V" => buffered_init;
}

fn buffered_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let size = if desc == "(Ljava/io/InputStream;I)V" {
        int(args, 2)?
    } else {
        8192
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("Buffer size <= 0"));
    }
    if size as usize > crate::jdk::MAX_SIZE_ARG {
        return refuse(Reason::Size, "BufferedInputStream size");
    }
    let kind = In::Buffered(Buffered {
        buf: vec![0; size as usize],
        pos: 0,
        count: 0,
        mark: None,
        limit: 0,
    });
    wrap(ev, recv, args, "Ljava/io/BufferedInputStream;", kind)
}

class! {
    DATA_INPUT_STREAM = "Ljava/io/DataInputStream;" extends "Ljava/io/FilterInputStream;"
        implements ["Ljava/io/DataInput;"];
    new "(Ljava/io/InputStream;)V" => |ev, recv, _, args| {
        wrap(ev, recv, args, "Ljava/io/DataInputStream;", In::Data)
    };
    static "readUTF" "(Ljava/io/DataInput;)Ljava/lang/String;" => |ev, _, _, _, args| {
        let source = arg(args, 0);
        match ev.native_of::<InStream>(&source) {
            Some(h) => {
                let input = input(&h)?;
                read_utf(ev, &input)
            }
            None => ev.java_call(&source, "readUTF", "()Ljava/lang/String;", &[]),
        }
    };
    fn "readBoolean" "()Z" => data_read;
    fn "readByte" "()B" => data_read;
    fn "readUnsignedByte" "()I" => data_read;
    fn "readShort" "()S" => data_read;
    fn "readUnsignedShort" "()I" => data_read;
    fn "readChar" "()C" => data_read;
    fn "readInt" "()I" => data_read;
    fn "readFloat" "()F" => data_read;
    fn "readLong" "()J" => data_read;
    fn "readDouble" "()D" => data_read;
    fn "readFully" "([B)V" => data_read_fully;
    fn "readFully" "([BII)V" => data_read_fully;
    fn "skipBytes" "(I)I" => data_skip_bytes;
    fn "readLine" "()Ljava/lang/String;" => data_read_line;
    fn "readUTF" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        let input = input(h)?;
        read_utf(ev, &input)
    };
}

class! {
    PUSHBACK_INPUT_STREAM = "Ljava/io/PushbackInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => pushback_init;
    new "(Ljava/io/InputStream;I)V" => pushback_init;
    fn "unread" "(I)V" => unread;
    fn "unread" "([B)V" => unread;
    fn "unread" "([BII)V" => unread;
}

fn pushback_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let size = if desc == "(Ljava/io/InputStream;I)V" {
        int(args, 2)?
    } else {
        1
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("size <= 0"));
    }
    if size as usize > crate::jdk::MAX_SIZE_ARG {
        return refuse(Reason::Size, "PushbackInputStream size");
    }
    let kind = In::Pushback {
        buf: vec![0; size as usize],
        pos: size as usize,
    };
    wrap(ev, recv, args, "Ljava/io/PushbackInputStream;", kind)
}

fn unread(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &super::NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    if input(h)?.is_null() {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    let bytes = match desc {
        "(I)V" => vec![int(args, 1)? as u8],
        "([B)V" => ev.bytes_of(&arg(args, 1))?,
        _ => ev.bytes_at(&arg(args, 1), int(args, 2)?, int(args, 3)?)?,
    };
    let fits = with::<InStream, _>(h, |s| match &mut s.kind {
        In::Pushback { buf, pos } if bytes.len() <= *pos => {
            *pos -= bytes.len();
            if let Some(dst) = buf.get_mut(*pos..*pos + bytes.len()) {
                dst.copy_from_slice(&bytes);
            }
            true
        }
        _ => false,
    })?;
    if fits {
        void()
    } else {
        ev.throw_java(IO_EXCEPTION, Some("Push back buffer is full"))
    }
}

class! {
    SEQUENCE_INPUT_STREAM = "Ljava/io/SequenceInputStream;" extends "Ljava/io/InputStream;" implements [];
    new "(Ljava/io/InputStream;Ljava/io/InputStream;)V" => |ev, recv, _, args| {
        let kind = In::Sequence {
            rest: VecDeque::from([arg(args, 2)]),
            more: EvalValue::Null,
        };
        wrap(ev, recv, args, "Ljava/io/SequenceInputStream;", kind)
    };
    new "(Ljava/util/Enumeration;)V" => |ev, recv, _, args| {
        let kind = In::Sequence {
            rest: VecDeque::new(),
            more: arg(args, 1),
        };
        wrap(ev, recv, &[], "Ljava/io/SequenceInputStream;", kind)?;
        match ev.native_of::<InStream>(recv) {
            Some(h) => next_stream(ev, &h),
            None => Err(lost_state()),
        }
    };
}

class! {
    CHECKED_INPUT_STREAM = "Ljava/util/zip/CheckedInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;Ljava/util/zip/Checksum;)V" => |ev, recv, _, args| {
        let kind = In::Checked { sum: arg(args, 2) };
        wrap(ev, recv, args, "Ljava/util/zip/CheckedInputStream;", kind)
    };
    fn "getChecksum" "()Ljava/util/zip/Checksum;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<InStream, _>(h, |s| match &s.kind {
            In::Checked { sum } => Some(sum.clone()),
            _ => None,
        })
    };
}

class! {
    DIGEST_INPUT_STREAM = "Ljava/security/DigestInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;Ljava/security/MessageDigest;)V" => |ev, recv, _, args| {
        let kind = In::Digest {
            digest: arg(args, 2),
            on: true,
        };
        wrap(ev, recv, args, "Ljava/security/DigestInputStream;", kind)
    };
    fn "getMessageDigest" "()Ljava/security/MessageDigest;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<InStream, _>(h, |s| match &s.kind {
            In::Digest { digest, .. } => Some(digest.clone()),
            _ => None,
        })
    };
    fn "setMessageDigest" "(Ljava/security/MessageDigest;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<InStream, _>(h, |s| {
            if let In::Digest { digest, .. } = &mut s.kind {
                *digest = arg(args, 1);
            }
            None
        })
    };
    fn "on" "(Z)V" => |ev, _, h, _, _, args| {
        let flag = int(args, 1)? != 0;
        ev.charge(1)?;
        with::<InStream, _>(h, |s| {
            if let In::Digest { on, .. } = &mut s.kind {
                *on = flag;
            }
            None
        })
    };
}

class! {
    CIPHER_INPUT_STREAM = "Ljavax/crypto/CipherInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;Ljavax/crypto/Cipher;)V" => |ev, recv, _, args| {
        let kind = In::Cipher {
            cipher: arg(args, 2),
            ready: VecDeque::new(),
            done: false,
            closed: false,
        };
        wrap(ev, recv, args, "Ljavax/crypto/CipherInputStream;", kind)
    };
}
