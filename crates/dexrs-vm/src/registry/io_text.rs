//! `java.io.Reader` and `java.io.Writer`: the charset bridges over the byte streams, and the
//! buffered, string and printing classes above them.

use std::collections::VecDeque;
use std::rc::Rc;

use super::builtins::make_native;
use super::support::{
    Handled, IAE, IO_EXCEPTION, IOOBE, arg, decode_chunk, encode_units, int, long, range, ret_bool,
    ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, CharsetKind, EvalValue, Obj, ObjId};

const CLOSED: &str = "Stream closed";
const UNSUPPORTED_ENCODING: &str = "Ljava/io/UnsupportedEncodingException;";
const BUFFER: usize = 8192;

/// Decodes complete input as `new String(bytes, cs)` does, `UTF-16` honouring its byte-order
/// mark.
pub(crate) fn decode_all(b: &[u8], cs: CharsetKind) -> Vec<u16> {
    let (skip, cs) = match (cs, b) {
        (CharsetKind::Utf16, [0xfe, 0xff, ..]) => (2, CharsetKind::Utf16Be),
        (CharsetKind::Utf16, [0xff, 0xfe, ..]) => (2, CharsetKind::Utf16Le),
        _ => (0, cs),
    };
    decode_chunk(b.get(skip..).unwrap_or(&[]), cs, true).0
}

// ---------------------------------------------------------------------------
// Readers
// ---------------------------------------------------------------------------

/// A `Reader` and what it reads: an `InputStream` or another `Reader`.
#[derive(Debug)]
pub struct Reader {
    class: &'static str,
    input: EvalValue,
    closed: bool,
    kind: Rd,
}

#[derive(Debug)]
enum Rd {
    /// `Reader` itself, below a program class.
    Base,
    /// `InputStreamReader`: undecoded bytes, decoded characters.
    Stream {
        cs: CharsetKind,
        started: bool,
        bytes: Vec<u8>,
        chars: VecDeque<u16>,
        eof: bool,
    },
    /// `BufferedReader`.
    Buffered {
        buf: Vec<u16>,
        pos: usize,
        size: usize,
        /// The marked position and its read-ahead limit.
        mark: Option<(usize, usize)>,
        skip_lf: bool,
        mark_skip_lf: bool,
    },
    /// `StringReader` and `CharArrayReader`.
    Text {
        text: Rc<[u16]>,
        pos: usize,
        mark: usize,
    },
}

native_object!(Reader, s => s.class);

fn reader(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    class: &'static str,
    input: EvalValue,
    kind: Rd,
) -> EvalResult<()> {
    ev.charge(1)?;
    let r = Reader {
        class,
        input,
        closed: false,
        kind,
    };
    ev.init_native_obj(recv, make_native(r))
}

impl Evaluator<'_, '_> {
    /// `r.read(c, 0, len)`, virtually: `None` at the end.
    pub(crate) fn rd_read(&mut self, r: &EvalValue, len: usize) -> EvalResult<Option<Vec<u16>>> {
        self.object_id(r)?;
        if !self.has_program_method_override(r, "read", "([CII)I") {
            if let Some(h) = self.native_of::<Reader>(r) {
                return self.nested(|ev| native_read(ev, &h, len));
            }
        }
        let len = len.min(BUFFER);
        let buf = self.heap.array("[C", ArrData::C(vec![0; len]))?;
        let args = [buf.clone(), EvalValue::I32(0), EvalValue::I32(len as i32)];
        let n = self.java_call_int(r, "read", "([CII)I", &args)?;
        if n < 0 {
            return Ok(None);
        }
        self.chars_at(&buf, 0, n.min(len as i32)).map(Some)
    }

    /// `new class(args)` of a modelled framework class.
    pub(crate) fn java_new(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<EvalValue> {
        self.charge(1)?;
        let obj = EvalValue::Ref(self.heap.alloc(Obj::Uninit(Rc::from(class)))?);
        let mut full = vec![obj.clone()];
        full.extend_from_slice(args);
        self.nested(|ev| ev.dispatch_member(class, "<init>", desc, false, &full))?;
        Ok(obj)
    }
}

fn open(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let (closed, input) = with::<Reader, _>(h, |r| (r.closed, r.input.clone()))?;
    if closed {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    Ok(input)
}

fn native_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u16>>> {
    enum Step {
        Done(Option<Vec<u16>>),
        Stream,
        Buffered,
        Abstract,
    }
    let input = open(ev, h)?;
    let step = with::<Reader, _>(h, |r| match &mut r.kind {
        Rd::Base => Step::Abstract,
        Rd::Stream { .. } => Step::Stream,
        Rd::Buffered { .. } => Step::Buffered,
        Rd::Text { text, pos, .. } => {
            let rest = text.get(*pos..).unwrap_or(&[]);
            if rest.is_empty() {
                Step::Done(None)
            } else {
                let out = rest.get(..len.min(rest.len())).unwrap_or(&[]).to_vec();
                *pos += out.len();
                Step::Done(Some(out))
            }
        }
    })?;
    let out = match step {
        Step::Abstract => return refuse(Reason::Unmodelled, "Reader.read is abstract"),
        Step::Done(out) => out,
        Step::Stream => stream_read(ev, h, &input, len)?,
        Step::Buffered => buffered_read(ev, h, &input, len)?,
    };
    if let Some(c) = &out {
        ev.charge(c.len() as u64)?;
    }
    Ok(out)
}

/// `StreamDecoder.read`: blocks (reads the stream) at most once while it has characters.
fn stream_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    input: &EvalValue,
    len: usize,
) -> EvalResult<Option<Vec<u16>>> {
    let mut out: Vec<u16> = Vec::new();
    loop {
        let eof = with::<Reader, _>(h, |r| match &mut r.kind {
            Rd::Stream { chars, eof, .. } => {
                let n = (len - out.len()).min(chars.len());
                out.extend(chars.drain(..n));
                *eof
            }
            _ => true,
        })?;
        if out.len() == len {
            return Ok(Some(out));
        }
        if eof {
            return Ok((!out.is_empty()).then_some(out));
        }
        if !out.is_empty() && ev.in_available(input)? <= 0 {
            return Ok(Some(out));
        }
        let got = ev.in_read(input, BUFFER)?;
        with::<Reader, _>(h, |r| {
            let Rd::Stream {
                cs,
                started,
                bytes,
                chars,
                eof,
            } = &mut r.kind
            else {
                return;
            };
            *eof = got.is_none();
            bytes.extend(got.unwrap_or_default());
            if *cs == CharsetKind::Utf16 && !*started {
                // The byte-order mark decides the variant once two bytes are in.
                *cs = match bytes.as_slice() {
                    [0xfe, 0xff, ..] => {
                        bytes.drain(..2);
                        CharsetKind::Utf16Be
                    }
                    [0xff, 0xfe, ..] => {
                        bytes.drain(..2);
                        CharsetKind::Utf16Le
                    }
                    [_, _, ..] => CharsetKind::Utf16Be,
                    _ => return,
                };
            }
            *started = true;
            let (units, used) = decode_chunk(bytes, *cs, *eof);
            bytes.drain(..used);
            chars.extend(units);
        })?;
    }
}

/// `BufferedReader.fill()`: whether characters are buffered now.
fn fill(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, input: &EvalValue) -> EvalResult<bool> {
    let room = with::<Reader, _>(h, |r| {
        let Rd::Buffered {
            buf,
            pos,
            size,
            mark,
            ..
        } = &mut r.kind
        else {
            return 0;
        };
        match *mark {
            Some((at, limit)) if pos.checked_sub(at).is_some_and(|read| read < limit) => {
                buf.drain(..at);
                *pos -= at;
                *mark = Some((0, limit));
                (*size).max(limit) - *pos
            }
            _ => {
                // Read past its limit: the mark is lost.
                if mark.is_some() {
                    *mark = Some((usize::MAX, 0));
                }
                buf.clear();
                *pos = 0;
                *size
            }
        }
    })?;
    loop {
        let Some(got) = ev.rd_read(input, room.max(1))? else {
            return Ok(false);
        };
        if got.is_empty() {
            continue;
        }
        with::<Reader, _>(h, |r| {
            if let Rd::Buffered { buf, .. } = &mut r.kind {
                buf.extend(got);
            }
        })?;
        return Ok(true);
    }
}

/// Takes up to `len` buffered characters.
fn buffered_take(h: &NativeHandle, len: usize) -> EvalResult<Vec<u16>> {
    with::<Reader, _>(h, |r| match &mut r.kind {
        Rd::Buffered {
            buf, pos, skip_lf, ..
        } => {
            if *skip_lf && buf.len() > *pos {
                *skip_lf = false;
                if buf.get(*pos) == Some(&u16::from(b'\n')) {
                    *pos += 1;
                }
            }
            let n = len.min(buf.len() - *pos);
            let out = buf.get(*pos..*pos + n).unwrap_or(&[]).to_vec();
            *pos += n;
            out
        }
        _ => Vec::new(),
    })
}

fn buffered_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    input: &EvalValue,
    len: usize,
) -> EvalResult<Option<Vec<u16>>> {
    let mut out = Vec::new();
    loop {
        out.extend(buffered_take(h, len - out.len())?);
        if out.len() == len {
            return Ok(Some(out));
        }
        if !out.is_empty() && ev.java_call_int(input, "ready", "()Z", &[])? == 0 {
            return Ok(Some(out));
        }
        if !fill(ev, h, input)? {
            return Ok((!out.is_empty()).then_some(out));
        }
    }
}

fn read_line(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<Option<Vec<u16>>> {
    let input = open(ev, h)?;
    let mut line: Vec<u16> = Vec::new();
    let mut any = false;
    loop {
        let ended = with::<Reader, _>(h, |r| {
            let Rd::Buffered {
                buf, pos, skip_lf, ..
            } = &mut r.kind
            else {
                return true;
            };
            if *skip_lf && buf.len() > *pos {
                *skip_lf = false;
                if buf.get(*pos) == Some(&u16::from(b'\n')) {
                    *pos += 1;
                }
            }
            let rest = buf.get(*pos..).unwrap_or(&[]);
            let end = rest.iter().position(|&c| c == 10 || c == 13);
            let n = end.unwrap_or(rest.len());
            any |= !rest.is_empty();
            line.extend_from_slice(rest.get(..n).unwrap_or(&[]));
            *skip_lf |= end.is_some_and(|e| rest.get(e) == Some(&13));
            *pos += n + usize::from(end.is_some());
            end.is_some()
        })?;
        if ended {
            break;
        }
        if !fill(ev, h, &input)? {
            if !any {
                return Ok(None);
            }
            break;
        }
    }
    ev.charge(line.len() as u64)?;
    Ok(Some(line))
}

fn rd_read1(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let c = ev.rd_read(&EvalValue::Ref(id), 1)?;
    ret_int(c.and_then(|c| c.first().copied()).map_or(-1, i32::from))
}

fn rd_read_array(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let c = arg(args, 1);
    let total = ev.array_len(&c)?;
    let got = if desc == "([C)I" {
        if total == 0 {
            return ret_int(0);
        }
        ev.rd_read(&EvalValue::Ref(id), total)?.map(|g| (0, g))
    } else {
        open(ev, h)?;
        let Some(r) = range(int(args, 2)?, int(args, 3)?, total) else {
            return ev.throw_java(IOOBE, None);
        };
        if r.is_empty() {
            return ret_int(0);
        }
        native_read(ev, h, r.len())?.map(|g| (r.start, g))
    };
    match got {
        Some((at, g)) => {
            ev.store_chars(&c, at, &g)?;
            ret_int(g.len() as i32)
        }
        None => ret_int(-1),
    }
}

fn rd_skip(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    let n = long(args, 1)?;
    if n < 0 {
        return ev.throw_java(IAE, Some("skip value is negative"));
    }
    let mut left = n;
    while left > 0 {
        match ev.rd_read(&EvalValue::Ref(id), left.min(8192) as usize)? {
            Some(c) => left -= c.len() as i64,
            None => break,
        }
    }
    Ok(Some(EvalValue::I64(n - left)))
}

fn rd_ready(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let input = open(ev, h)?;
    let (now, below) = with::<Reader, _>(h, |r| match &r.kind {
        Rd::Base => (false, None),
        Rd::Text { .. } => (true, None),
        Rd::Stream { chars, .. } => (!chars.is_empty(), Some("available")),
        Rd::Buffered { buf, pos, .. } => (buf.len() > *pos, Some("ready")),
    })?;
    match below {
        _ if now => ret_bool(true),
        None => ret_bool(false),
        Some("available") => ret_bool(ev.in_available(&input)? > 0),
        Some(_) => ret_bool(ev.java_call_int(&input, "ready", "()Z", &[])? != 0),
    }
}

fn rd_mark(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    if name == "markSupported" {
        ev.charge(1)?;
        return ret_bool(with::<Reader, _>(h, |r| {
            matches!(r.kind, Rd::Text { .. } | Rd::Buffered { .. })
        })?);
    }
    let setting = name == "mark";
    let limit = if setting { int(args, 1)? } else { 0 };
    if limit < 0 {
        return ev.throw_java(IAE, Some("Read-ahead limit < 0"));
    }
    open(ev, h)?;
    let refused = with::<Reader, _>(h, |r| match &mut r.kind {
        Rd::Text { pos, mark, .. } => {
            if setting {
                *mark = *pos;
            } else {
                *pos = *mark;
            }
            None
        }
        Rd::Buffered {
            pos,
            mark,
            skip_lf,
            mark_skip_lf,
            ..
        } => {
            if setting {
                *mark = Some((*pos, limit as usize));
                *mark_skip_lf = *skip_lf;
                return None;
            }
            match *mark {
                Some((usize::MAX, _)) => Some("Mark invalid"),
                Some((at, _)) => {
                    *pos = at;
                    *skip_lf = *mark_skip_lf;
                    None
                }
                None => Some("Stream not marked"),
            }
        }
        _ if setting => Some("mark() not supported"),
        _ => Some("reset() not supported"),
    })?;
    match refused {
        Some(msg) => ev.throw_java(IO_EXCEPTION, Some(msg)),
        None => void(),
    }
}

fn rd_close(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let input = with::<Reader, _>(h, |r| {
        (!std::mem::replace(&mut r.closed, true)).then(|| r.input.clone())
    })?;
    if let Some(input) = input.filter(|i| !i.is_null()) {
        ev.java_call(&input, "close", "()V", &[])?;
    }
    void()
}

class! {
    READER = "Ljava/io/Reader;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Readable;", "Ljava/io/Closeable;", "Ljava/lang/AutoCloseable;"];
    new "()V" => |ev, recv, _, _| reader(ev, recv, "Ljava/io/Reader;", EvalValue::Null, Rd::Base);
    new "(Ljava/lang/Object;)V" => |ev, recv, _, _| {
        reader(ev, recv, "Ljava/io/Reader;", EvalValue::Null, Rd::Base)
    };
    fn "read" "()I" => rd_read1;
    fn "read" "([C)I" => rd_read_array;
    fn "read" "([CII)I" => rd_read_array;
    fn "skip" "(J)J" => rd_skip;
    fn "ready" | "markSupported" "()Z" => |ev, id, h, name, desc, args| {
        if name == "ready" {
            rd_ready(ev, id, h, name, desc, args)
        } else {
            rd_mark(ev, id, h, name, desc, args)
        }
    };
    fn "mark" "(I)V" => rd_mark;
    fn "reset" "()V" => rd_mark;
    fn "close" "()V" => rd_close;
}

fn stream_reader(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    class: &'static str,
    input: EvalValue,
    cs: CharsetKind,
) -> EvalResult<()> {
    ev.object_id(&input)?;
    let kind = Rd::Stream {
        cs,
        started: false,
        bytes: Vec::new(),
        chars: VecDeque::new(),
        eof: false,
    };
    reader(ev, recv, class, input, kind)
}

class! {
    INPUT_STREAM_READER = "Ljava/io/InputStreamReader;" extends "Ljava/io/Reader;" implements [];
    new "(Ljava/io/InputStream;)V" => stream_reader_init;
    new "(Ljava/io/InputStream;Ljava/lang/String;)V" => stream_reader_init;
    new "(Ljava/io/InputStream;Ljava/nio/charset/Charset;)V" => stream_reader_init;
    fn "getEncoding" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<Reader, _>(h, |r| match r.kind {
            Rd::Stream { cs, .. } if !r.closed => Some(historical_name(cs)),
            _ => None,
        })?;
        match name {
            Some(n) => ev.alloc_str(n).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    };
}

fn stream_reader_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let cs = if desc == "(Ljava/io/InputStream;)V" {
        CharsetKind::Utf8
    } else {
        ev.charset_arg(&arg(args, 2), UNSUPPORTED_ENCODING)?
    };
    stream_reader(ev, recv, "Ljava/io/InputStreamReader;", arg(args, 1), cs)
}

/// `HistoricallyNamedCharset.historicalName()`.
fn historical_name(cs: CharsetKind) -> &'static str {
    match cs {
        CharsetKind::Utf8 => "UTF8",
        CharsetKind::Latin1 => "ISO8859_1",
        CharsetKind::Ascii => "ASCII",
        CharsetKind::Utf16 => "UTF-16",
        CharsetKind::Utf16Be => "UnicodeBigUnmarked",
        CharsetKind::Utf16Le => "UnicodeLittleUnmarked",
    }
}

fn file_reader_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let input = ev.java_new("Ljava/io/FileInputStream;", desc, &[arg(args, 1)])?;
    stream_reader(ev, recv, "Ljava/io/FileReader;", input, CharsetKind::Utf8)
}

class! {
    FILE_READER = "Ljava/io/FileReader;" extends "Ljava/io/InputStreamReader;" implements [];
    new "(Ljava/lang/String;)V" => file_reader_init;
    new "(Ljava/io/File;)V" => file_reader_init;
}

fn buffered_reader_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let input = arg(args, 1);
    ev.object_id(&input)?;
    let size = if desc == "(Ljava/io/Reader;I)V" {
        int(args, 2)?
    } else {
        BUFFER as i32
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("Buffer size <= 0"));
    }
    let kind = Rd::Buffered {
        buf: Vec::new(),
        pos: 0,
        size: size as usize,
        mark: None,
        skip_lf: false,
        mark_skip_lf: false,
    };
    reader(ev, recv, "Ljava/io/BufferedReader;", input, kind)
}

class! {
    BUFFERED_READER = "Ljava/io/BufferedReader;" extends "Ljava/io/Reader;" implements [];
    new "(Ljava/io/Reader;)V" => buffered_reader_init;
    new "(Ljava/io/Reader;I)V" => buffered_reader_init;
    fn "readLine" "()Ljava/lang/String;" => |ev, _, h, _, _, _| match read_line(ev, h)? {
        Some(line) => ev.new_units(line).map(Some),
        None => Ok(Some(EvalValue::Null)),
    };
}

class! {
    STRING_READER = "Ljava/io/StringReader;" extends "Ljava/io/Reader;" implements [];
    new "(Ljava/lang/String;)V" => |ev, recv, _, args| {
        let text = ev.units_of(&arg(args, 1))?;
        let kind = Rd::Text { text, pos: 0, mark: 0 };
        reader(ev, recv, "Ljava/io/StringReader;", EvalValue::Null, kind)
    };
}

// ---------------------------------------------------------------------------
// Writers
// ---------------------------------------------------------------------------

/// A `Writer` and what it writes to: an `OutputStream` or another `Writer`.
#[derive(Debug)]
pub struct Writer {
    class: &'static str,
    output: EvalValue,
    closed: bool,
    kind: Wr,
}

#[derive(Debug)]
enum Wr {
    /// `Writer` itself, below a program class.
    Base,
    /// `OutputStreamWriter`: encoded bytes not yet written.
    Stream {
        cs: CharsetKind,
        started: bool,
        high: Option<u16>,
        buf: Vec<u8>,
    },
    /// `BufferedWriter`.
    Buffered { buf: Vec<u16>, size: usize },
    /// `StringWriter`.
    Text(Vec<u16>),
    /// `PrintWriter`.
    Print { auto_flush: bool, trouble: bool },
}

native_object!(Writer, s => s.class,
    fn to_java_string(&self) -> Option<String> {
        match &self.kind {
            Wr::Text(t) => Some(String::from_utf16_lossy(t)),
            _ => None,
        }
    }
);

fn writer(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    class: &'static str,
    output: EvalValue,
    kind: Wr,
) -> EvalResult<()> {
    ev.charge(1)?;
    let w = Writer {
        class,
        output,
        closed: false,
        kind,
    };
    ev.init_native_obj(recv, make_native(w))
}

impl Evaluator<'_, '_> {
    /// `w.write(c, 0, c.length)`, virtually.
    pub(crate) fn wr_write(&mut self, w: &EvalValue, c: &[u16]) -> EvalResult<()> {
        self.object_id(w)?;
        if !self.has_program_method_override(w, "write", "([CII)V") {
            if let Some(h) = self.native_of::<Writer>(w) {
                return self.nested(|ev| native_write(ev, &h, c));
            }
        }
        self.charge(c.len() as u64)?;
        let arr = self.heap.array("[C", ArrData::C(c.to_vec()))?;
        let args = [arr, EvalValue::I32(0), EvalValue::I32(c.len() as i32)];
        self.java_call(w, "write", "([CII)V", &args).map(|_| ())
    }

    /// `String.valueOf(v)`.
    pub(crate) fn string_value(&mut self, v: &EvalValue) -> EvalResult<Rc<[u16]>> {
        let s = crate::jdk::to_string(self, v)?;
        self.charge(s.len() as u64)?;
        Ok(s)
    }
}

fn wr_open(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let (closed, output) = with::<Writer, _>(h, |w| {
        // A closed `StringWriter` still writes; a `PrintWriter` only notes the trouble.
        let closed = w.closed && !matches!(w.kind, Wr::Text(_) | Wr::Print { .. });
        (closed, w.output.clone())
    })?;
    if closed {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    Ok(output)
}

fn native_write(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, c: &[u16]) -> EvalResult<()> {
    enum Step {
        Done,
        Bytes(Vec<u8>),
        Chars(Vec<Vec<u16>>),
        Print,
        Abstract,
    }
    let output = wr_open(ev, h)?;
    ev.charge(c.len() as u64)?;
    let step = with::<Writer, _>(h, |w| match &mut w.kind {
        Wr::Base => Step::Abstract,
        Wr::Text(t) => {
            t.extend_from_slice(c);
            Step::Done
        }
        Wr::Stream {
            cs,
            started,
            high,
            buf,
        } => {
            let mut units: Vec<u16> = high.take().into_iter().collect();
            units.extend_from_slice(c);
            // A trailing high surrogate waits for its other half.
            if units.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) {
                *high = units.pop();
            }
            if *cs == CharsetKind::Utf16 && !*started && !units.is_empty() {
                buf.extend([0xfe, 0xff]);
            }
            *started |= !units.is_empty();
            buf.extend(encode_units(&units, *cs));
            let full = buf.len() / BUFFER * BUFFER;
            Step::Bytes(buf.drain(..full).collect())
        }
        Wr::Buffered { buf, size } => {
            let mut pieces = Vec::new();
            if c.len() >= *size {
                pieces.push(std::mem::take(buf));
                pieces.push(c.to_vec());
            } else {
                buf.extend_from_slice(c);
                if buf.len() >= *size {
                    let rest = buf.split_off(*size);
                    pieces.push(std::mem::replace(buf, rest));
                }
            }
            Step::Chars(pieces)
        }
        Wr::Print { .. } => Step::Print,
    })?;
    match step {
        Step::Abstract => refuse(Reason::Unmodelled, "Writer.write is abstract"),
        Step::Done => Ok(()),
        Step::Bytes(b) => {
            for piece in b.chunks(BUFFER) {
                ev.out_write(&output, piece)?;
            }
            Ok(())
        }
        Step::Chars(pieces) => {
            for p in pieces.iter().filter(|p| !p.is_empty()) {
                ev.wr_write(&output, p)?;
            }
            Ok(())
        }
        Step::Print => print_guard(ev, h, |ev| ev.wr_write(&output, c)),
    }
}

/// Runs a `PrintWriter` operation: an `IOException` only sets its trouble flag.
fn print_guard(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    f: impl FnOnce(&mut Evaluator<'_, '_>) -> EvalResult<()>,
) -> EvalResult<()> {
    let done = if with::<Writer, _>(h, |w| w.closed)? {
        None
    } else {
        let out = f(ev);
        ev.catch_java(out, IO_EXCEPTION)?
    };
    if done.is_none() {
        with::<Writer, _>(h, |w| {
            if let Wr::Print { trouble, .. } = &mut w.kind {
                *trouble = true;
            }
        })?;
    }
    Ok(())
}

fn native_flush(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, down: bool) -> EvalResult<()> {
    let output = wr_open(ev, h)?;
    let (bytes, chars, print) = with::<Writer, _>(h, |w| match &mut w.kind {
        Wr::Stream { buf, .. } => (std::mem::take(buf), Vec::new(), false),
        Wr::Buffered { buf, .. } => (Vec::new(), std::mem::take(buf), false),
        Wr::Print { .. } => (Vec::new(), Vec::new(), true),
        _ => (Vec::new(), Vec::new(), false),
    })?;
    if output.is_null() {
        return Ok(());
    }
    if print {
        return print_guard(ev, h, |ev| ev.out_flush(&output));
    }
    if !bytes.is_empty() {
        ev.out_write(&output, &bytes)?;
    }
    if !chars.is_empty() {
        ev.wr_write(&output, &chars)?;
    }
    if down {
        ev.out_flush(&output)?;
    }
    Ok(())
}

fn wr_write_call(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let a = arg(args, 1);
    let units: Vec<u16> = match desc.split(')').next().unwrap_or(desc) {
        "(I" | "(C" => vec![int(args, 1)? as u16],
        "([C" => {
            let n = ev.array_len(&a)? as i32;
            ev.chars_at(&a, 0, n)?
        }
        "([CII" => ev.chars_at(&a, int(args, 2)?, int(args, 3)?)?,
        "(Ljava/lang/String;" => ev.units_of(&a)?.to_vec(),
        "(Ljava/lang/String;II" => {
            let s = ev.units_of(&a)?;
            match range(int(args, 2)?, int(args, 3)?, s.len()) {
                Some(r) => s.get(r).unwrap_or(&[]).to_vec(),
                None => return ev.throw_java(IOOBE, None),
            }
        }
        // append(CharSequence[, start, end])
        "(Ljava/lang/CharSequence;" => ev.string_value(&a)?.to_vec(),
        _ => {
            let s = ev.string_value(&a)?;
            let (from, to) = (int(args, 2)?, int(args, 3)?);
            match range(from, to.saturating_sub(from), s.len()) {
                Some(r) => s.get(r).unwrap_or(&[]).to_vec(),
                None => {
                    return ev.throw_java("Ljava/lang/StringIndexOutOfBoundsException;", None);
                }
            }
        }
    };
    let this = EvalValue::Ref(id);
    if desc.starts_with("([CII") {
        native_write(ev, h, &units)?;
    } else {
        ev.wr_write(&this, &units)?;
    }
    if name == "append" {
        Ok(Some(this))
    } else {
        void()
    }
}

fn wr_close(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if with::<Writer, _>(h, |w| w.closed)? {
        return void();
    }
    native_flush(ev, h, false)?;
    let (output, print) = with::<Writer, _>(h, |w| {
        if let Wr::Stream { high, .. } = &mut w.kind {
            // An unpaired surrogate at the end is malformed; it was never encoded.
            *high = None;
        }
        (w.output.clone(), matches!(w.kind, Wr::Print { .. }))
    })?;
    if !output.is_null() {
        if print {
            print_guard(ev, h, |ev| ev.out_close(&output))?;
        } else {
            ev.out_close(&output)?;
        }
    }
    with::<Writer, _>(h, |w| w.closed = true)?;
    void()
}

class! {
    WRITER = "Ljava/io/Writer;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Appendable;", "Ljava/io/Closeable;", "Ljava/io/Flushable;",
            "Ljava/lang/AutoCloseable;"];
    new "()V" => |ev, recv, _, _| writer(ev, recv, "Ljava/io/Writer;", EvalValue::Null, Wr::Base);
    new "(Ljava/lang/Object;)V" => |ev, recv, _, _| {
        writer(ev, recv, "Ljava/io/Writer;", EvalValue::Null, Wr::Base)
    };
    fn "write" "(I)V" => wr_write_call;
    fn "write" "([C)V" => wr_write_call;
    fn "write" "([CII)V" => wr_write_call;
    fn "write" "(Ljava/lang/String;)V" => wr_write_call;
    fn "write" "(Ljava/lang/String;II)V" => wr_write_call;
    fn "append" "(C)Ljava/io/Writer;" => wr_write_call;
    fn "append" "(Ljava/lang/CharSequence;)Ljava/io/Writer;" => wr_write_call;
    fn "append" "(Ljava/lang/CharSequence;II)Ljava/io/Writer;" => wr_write_call;
    fn "flush" "()V" => |ev, _, h, _, _, _| {
        native_flush(ev, h, true)?;
        void()
    };
    fn "close" "()V" => wr_close;
}

fn stream_writer(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    class: &'static str,
    output: EvalValue,
    cs: CharsetKind,
) -> EvalResult<()> {
    ev.object_id(&output)?;
    let kind = Wr::Stream {
        cs,
        started: false,
        high: None,
        buf: Vec::new(),
    };
    writer(ev, recv, class, output, kind)
}

fn stream_writer_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let cs = if desc == "(Ljava/io/OutputStream;)V" {
        CharsetKind::Utf8
    } else {
        ev.charset_arg(&arg(args, 2), UNSUPPORTED_ENCODING)?
    };
    stream_writer(ev, recv, "Ljava/io/OutputStreamWriter;", arg(args, 1), cs)
}

class! {
    OUTPUT_STREAM_WRITER = "Ljava/io/OutputStreamWriter;" extends "Ljava/io/Writer;" implements [];
    new "(Ljava/io/OutputStream;)V" => stream_writer_init;
    new "(Ljava/io/OutputStream;Ljava/lang/String;)V" => stream_writer_init;
    new "(Ljava/io/OutputStream;Ljava/nio/charset/Charset;)V" => stream_writer_init;
}

fn file_writer_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let rest = args.get(1..).unwrap_or(&[]);
    let output = ev.java_new("Ljava/io/FileOutputStream;", desc, rest)?;
    stream_writer(ev, recv, "Ljava/io/FileWriter;", output, CharsetKind::Utf8)
}

class! {
    FILE_WRITER = "Ljava/io/FileWriter;" extends "Ljava/io/OutputStreamWriter;" implements [];
    new "(Ljava/lang/String;)V" => file_writer_init;
    new "(Ljava/lang/String;Z)V" => file_writer_init;
    new "(Ljava/io/File;)V" => file_writer_init;
    new "(Ljava/io/File;Z)V" => file_writer_init;
}

fn buffered_writer_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let output = arg(args, 1);
    ev.object_id(&output)?;
    let size = if desc == "(Ljava/io/Writer;I)V" {
        int(args, 2)?
    } else {
        BUFFER as i32
    };
    if size <= 0 {
        return ev.throw_java(IAE, Some("Buffer size <= 0"));
    }
    let kind = Wr::Buffered {
        buf: Vec::new(),
        size: size as usize,
    };
    writer(ev, recv, "Ljava/io/BufferedWriter;", output, kind)
}

class! {
    BUFFERED_WRITER = "Ljava/io/BufferedWriter;" extends "Ljava/io/Writer;" implements [];
    new "(Ljava/io/Writer;)V" => buffered_writer_init;
    new "(Ljava/io/Writer;I)V" => buffered_writer_init;
    fn "newLine" "()V" => |ev, id, _, _, _, _| {
        ev.wr_write(&EvalValue::Ref(id), &[u16::from(b'\n')])?;
        void()
    };
}

class! {
    STRING_WRITER = "Ljava/io/StringWriter;" extends "Ljava/io/Writer;" implements [];
    new "()V" => |ev, recv, _, _| {
        writer(ev, recv, "Ljava/io/StringWriter;", EvalValue::Null, Wr::Text(Vec::new()))
    };
    new "(I)V" => |ev, recv, _, args| {
        if int(args, 1)? < 0 {
            return ev.throw_java(IAE, Some("Negative buffer size"));
        }
        writer(ev, recv, "Ljava/io/StringWriter;", EvalValue::Null, Wr::Text(Vec::new()))
    };
    fn "toString" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let t = with::<Writer, _>(h, |w| match &w.kind {
            Wr::Text(t) => t.clone(),
            _ => Vec::new(),
        })?;
        ev.new_units(t).map(Some)
    };
}

fn print_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let target = arg(args, 1);
    ev.object_id(&target)?;
    let output = if desc.starts_with("(Ljava/io/Writer;") {
        target
    } else {
        // `new BufferedWriter(new OutputStreamWriter(out))`
        let w = ev.java_new(
            "Ljava/io/OutputStreamWriter;",
            "(Ljava/io/OutputStream;)V",
            &[target],
        )?;
        ev.java_new("Ljava/io/BufferedWriter;", "(Ljava/io/Writer;)V", &[w])?
    };
    let kind = Wr::Print {
        auto_flush: desc.ends_with("Z)V") && int(args, 2)? != 0,
        trouble: false,
    };
    writer(ev, recv, "Ljava/io/PrintWriter;", output, kind)
}

fn print(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let a = arg(args, 1);
    let mut units: Vec<u16> = match desc {
        "()V" => Vec::new(),
        "(C)V" => vec![int(args, 1)? as u16],
        "(Z)V" => {
            let s = if int(args, 1)? != 0 { "true" } else { "false" };
            s.encode_utf16().collect()
        }
        "(I)V" => int(args, 1)?.to_string().encode_utf16().collect(),
        "(J)V" => long(args, 1)?.to_string().encode_utf16().collect(),
        "([C)V" => {
            let n = ev.array_len(&a)? as i32;
            ev.chars_at(&a, 0, n)?
        }
        _ => ev.string_value(&a)?.to_vec(),
    };
    if name == "println" {
        units.push(u16::from(b'\n'));
    }
    ev.wr_write(&EvalValue::Ref(id), &units)?;
    let auto = with::<Writer, _>(h, |w| {
        matches!(
            w.kind,
            Wr::Print {
                auto_flush: true,
                ..
            }
        )
    })?;
    if auto && name == "println" {
        native_flush(ev, h, true)?;
    }
    void()
}

class! {
    PRINT_WRITER = "Ljava/io/PrintWriter;" extends "Ljava/io/Writer;" implements [];
    new "(Ljava/io/Writer;)V" => print_init;
    new "(Ljava/io/Writer;Z)V" => print_init;
    new "(Ljava/io/OutputStream;)V" => print_init;
    new "(Ljava/io/OutputStream;Z)V" => print_init;
    fn "print" | "println" "(Ljava/lang/String;)V" => print;
    fn "print" | "println" "(Ljava/lang/Object;)V" => print;
    fn "print" | "println" "(C)V" => print;
    fn "print" | "println" "(I)V" => print;
    fn "print" | "println" "(J)V" => print;
    fn "print" | "println" "(Z)V" => print;
    fn "print" | "println" "([C)V" => print;
    fn "println" "()V" => print;
    fn "append" "(C)Ljava/io/PrintWriter;" => wr_write_call;
    fn "append" "(Ljava/lang/CharSequence;)Ljava/io/PrintWriter;" => wr_write_call;
    fn "append" "(Ljava/lang/CharSequence;II)Ljava/io/PrintWriter;" => wr_write_call;
    fn "printf" | "format" "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/io/PrintWriter;" => |ev, id, _, _, _, args| {
        let desc = "(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;";
        let full = [arg(args, 1), arg(args, 2)];
        let s = ev
            .nested(|ev| ev.dispatch_member("Ljava/lang/String;", "format", desc, true, &full))?
            .ok_or(Refusal::new(Reason::Unmodelled, "String.format result"))?;
        let units = ev.units_of(&s)?;
        ev.wr_write(&EvalValue::Ref(id), &units)?;
        Ok(Some(EvalValue::Ref(id)))
    };
    fn "checkError" "()Z" => |ev, _, h, _, _, _| {
        if !with::<Writer, _>(h, |w| w.closed)? {
            native_flush(ev, h, true)?;
        }
        ret_bool(with::<Writer, _>(h, |w| matches!(w.kind, Wr::Print { trouble: true, .. }))?)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &READER,
    &INPUT_STREAM_READER,
    &FILE_READER,
    &BUFFERED_READER,
    &STRING_READER,
    &WRITER,
    &OUTPUT_STREAM_WRITER,
    &FILE_WRITER,
    &BUFFERED_WRITER,
    &STRING_WRITER,
    &PRINT_WRITER,
];
