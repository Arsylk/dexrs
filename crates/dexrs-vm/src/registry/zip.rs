//! `java.util.zip`: `Inflater`, `Deflater`, `ZipEntry` and the inflating and archive streams.
//!
//! Inflating behaves as zlib does call by call (`jdk::inflate`). The deflaters produce
//! a valid stream that inflates to the same data, not zlib's own bytes: Android's zlib picks
//! matches by CPU features, so those bytes differ between devices as well.

use super::builtins::make_native;
use super::io_in::{EOF, In, InStream, wrap};
use super::support::{
    Handled, IAE, IO_EXCEPTION, NPE, arg, int, long, lost_state, range, ret_int, void, with,
};
use super::{ClassDef, NativeHandle};
use crate::eval::Evaluator;
use crate::jdk::inflate::{Inflate, Status};
use crate::jdk::zip::{adler32_update, crc32_update};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{EvalValue, ObjId};

const AIOOBE: &str = "Ljava/lang/ArrayIndexOutOfBoundsException;";
const ZIP_EXCEPTION: &str = "Ljava/util/zip/ZipException;";
const CLOSED: &str = "Stream closed";
const LOC_SIG: u32 = 0x0403_4b50;
const EXT_SIG: u32 = 0x0807_4b50;
const CEN_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;

// ---------------------------------------------------------------------------
// Inflater
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Inflater {
    state: Box<Inflate>,
    nowrap: bool,
    input: Vec<u8>,
    pos: usize,
    pub(super) finished: bool,
    pub(super) needs_dict: bool,
    total_in: u64,
    total_out: u64,
    ended: bool,
}

native_object!(Inflater, _s => "Ljava/util/zip/Inflater;");

impl Inflater {
    pub(super) fn new(nowrap: bool) -> Self {
        Self {
            state: Box::new(Inflate::new(nowrap)),
            nowrap,
            input: Vec::new(),
            pos: 0,
            finished: false,
            needs_dict: false,
            total_in: 0,
            total_out: 0,
            ended: false,
        }
    }

    pub(super) fn remaining(&self) -> usize {
        self.input.len() - self.pos
    }

    pub(super) fn set_input(&mut self, input: Vec<u8>) {
        self.input = input;
        self.pos = 0;
    }

    /// The input not consumed, taken out.
    fn take_rest(&mut self) -> Vec<u8> {
        let rest = self.input.split_off(self.pos);
        self.set_input(Vec::new());
        rest
    }

    pub(super) fn end(&mut self) {
        self.ended = true;
        self.set_input(Vec::new());
    }

    /// `inflate` into a buffer of `len` bytes.
    pub(super) fn inflate(&mut self, len: usize) -> Result<Vec<u8>, &'static str> {
        // No input inflates past 1032 times its size, so a large buffer is not allocated for
        // the little one call can produce; the decoder holds at most 8 bytes and one match.
        let cap = (self.remaining() + 8).saturating_mul(1032) + 258;
        let mut out = vec![0; len.min(cap)];
        let input = self.input.get(self.pos..).unwrap_or(&[]);
        let p = self.state.inflate(input, &mut out)?;
        self.pos += p.consumed;
        self.total_in += p.consumed as u64;
        self.total_out += p.produced as u64;
        self.finished |= p.status == Status::End;
        self.needs_dict = p.status == Status::NeedDict;
        out.truncate(p.produced);
        Ok(out)
    }
}

pub(super) fn open_inflater(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    if with::<Inflater, _>(h, |i| i.ended)? {
        return ev.throw_java(NPE, Some("Inflater has been closed"));
    }
    Ok(())
}

/// The `byte[]` range arguments 1 to 3 of `desc`, with `ArrayIndexOutOfBoundsException`.
fn array_range(
    ev: &mut Evaluator<'_, '_>,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<(EvalValue, std::ops::Range<usize>)> {
    let b = arg(args, 1);
    let total = ev.array_len(&b)?;
    if desc.starts_with("([B)") {
        return Ok((b, 0..total));
    }
    match range(int(args, 2)?, int(args, 3)?, total) {
        Some(r) => Ok((b, r)),
        None => ev.throw_java(AIOOBE, None),
    }
}

fn input_arg(ev: &mut Evaluator<'_, '_>, desc: &str, args: &[EvalValue]) -> EvalResult<Vec<u8>> {
    let (b, r) = array_range(ev, desc, args)?;
    ev.bytes_at(&b, r.start as i32, r.len() as i32)
}

fn inflater_inflate(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let (b, r) = array_range(ev, desc, args)?;
    open_inflater(ev, h)?;
    match with::<Inflater, _>(h, |i| i.inflate(r.len()))? {
        Ok(out) => {
            ev.store_bytes(&b, r.start, &out)?;
            ret_int(out.len() as i32)
        }
        Err(msg) => ev.throw_java("Ljava/util/zip/DataFormatException;", Some(msg)),
    }
}

fn inflater_query(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if matches!(
        name,
        "getTotalIn" | "getTotalOut" | "getBytesRead" | "getBytesWritten" | "getAdler"
    ) {
        open_inflater(ev, h)?;
    }
    with::<Inflater, _>(h, |i| {
        Some(match name {
            "needsInput" => EvalValue::boolean(i.remaining() == 0),
            "needsDictionary" => EvalValue::boolean(i.needs_dict),
            "finished" => EvalValue::boolean(i.finished),
            "getRemaining" => EvalValue::I32(i.remaining() as i32),
            "getAdler" => EvalValue::I32(i.state.adler as i32),
            "getTotalIn" => EvalValue::I32(i.total_in as i32),
            "getTotalOut" => EvalValue::I32(i.total_out as i32),
            "getBytesRead" => EvalValue::I64(i.total_in as i64),
            _ => EvalValue::I64(i.total_out as i64),
        })
    })
}

class! {
    INFLATER = "Ljava/util/zip/Inflater;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Inflater::new(false)))
    };
    new "(Z)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let nowrap = int(args, 1)? != 0;
        ev.init_native_obj(recv, make_native(Inflater::new(nowrap)))
    };
    fn "setInput" "([B)V" => inflater_set_input;
    fn "setInput" "([BII)V" => inflater_set_input;
    fn "setDictionary" "([B)V" => inflater_set_dictionary;
    fn "setDictionary" "([BII)V" => inflater_set_dictionary;
    fn "inflate" "([B)I" => inflater_inflate;
    fn "inflate" "([BII)I" => inflater_inflate;
    fn "needsInput" | "needsDictionary" | "finished" "()Z" => inflater_query;
    fn "getRemaining" | "getAdler" | "getTotalIn" | "getTotalOut" "()I" => inflater_query;
    fn "getBytesRead" | "getBytesWritten" "()J" => inflater_query;
    fn "reset" "()V" => |ev, _, h, _, _, _| {
        open_inflater(ev, h)?;
        with::<Inflater, _>(h, |i| *i = Inflater::new(i.nowrap))?;
        void()
    };
    fn "end" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Inflater, _>(h, Inflater::end)?;
        void()
    };
}

fn inflater_set_input(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let input = input_arg(ev, desc, args)?;
    with::<Inflater, _>(h, |i| i.set_input(input))?;
    void()
}

fn inflater_set_dictionary(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let dict = input_arg(ev, desc, args)?;
    open_inflater(ev, h)?;
    let taken = with::<Inflater, _>(h, |i| {
        i.needs_dict = false;
        i.state.set_dictionary(&dict)
    })?;
    if taken {
        void()
    } else {
        ev.throw_java(IAE, None)
    }
}

// ---------------------------------------------------------------------------
// Deflater
// ---------------------------------------------------------------------------

pub struct Deflater {
    comp: Box<miniz_oxide::deflate::core::CompressorOxide>,
    level: i32,
    strategy: i32,
    nowrap: bool,
    input: Vec<u8>,
    pos: usize,
    finish: bool,
    finished: bool,
    total_in: u64,
    total_out: u64,
    adler: u32,
    ended: bool,
}

impl std::fmt::Debug for Deflater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deflater")
            .field("level", &self.level)
            .field("nowrap", &self.nowrap)
            .finish_non_exhaustive()
    }
}

native_object!(Deflater, _s => "Ljava/util/zip/Deflater;");

impl Deflater {
    pub(super) fn new(level: i32, nowrap: bool) -> Self {
        let mut d = Self {
            comp: Box::default(),
            level,
            strategy: 0,
            nowrap,
            input: Vec::new(),
            pos: 0,
            finish: false,
            finished: false,
            total_in: 0,
            total_out: 0,
            adler: 1,
            ended: false,
        };
        d.restart();
        d
    }

    fn restart(&mut self) {
        let flags = miniz_oxide::deflate::core::create_comp_flags_from_zip_params(
            self.level,
            i32::from(!self.nowrap) * 15,
            self.strategy,
        );
        *self.comp = miniz_oxide::deflate::core::CompressorOxide::new(flags);
    }

    fn reset(&mut self) {
        let strategy = self.strategy;
        *self = Self::new(self.level, self.nowrap);
        self.strategy = strategy;
        self.restart();
    }

    pub(super) fn set_input(&mut self, input: Vec<u8>) {
        self.input = input;
        self.pos = 0;
    }

    pub(super) fn needs_input(&self) -> bool {
        self.pos == self.input.len()
    }

    pub(super) fn finish(&mut self) {
        self.finish = true;
    }

    pub(super) fn finished(&self) -> bool {
        self.finished
    }

    pub(super) fn total_in(&self) -> u64 {
        self.total_in
    }

    pub(super) fn total_out(&self) -> u64 {
        self.total_out
    }

    /// `deflate(b, 0, len, flush)`.
    pub(super) fn deflate(&mut self, len: usize, flush: i32) -> Vec<u8> {
        use miniz_oxide::{MZFlush, MZStatus};
        let mut out = vec![0; len];
        let input = self.input.get(self.pos..).unwrap_or(&[]);
        let flush = match flush {
            _ if self.finish => MZFlush::Finish,
            2 => MZFlush::Sync,
            3 => MZFlush::Full,
            _ => MZFlush::None,
        };
        let r = miniz_oxide::deflate::stream::deflate(&mut self.comp, input, &mut out, flush);
        let used = input.get(..r.bytes_consumed).unwrap_or(&[]);
        self.adler = adler32_update(self.adler, used);
        self.pos += r.bytes_consumed;
        self.total_in += r.bytes_consumed as u64;
        self.total_out += r.bytes_written as u64;
        self.finished |= r.status == Ok(MZStatus::StreamEnd);
        out.truncate(r.bytes_written);
        out
    }
}

fn open_deflater(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    if with::<Deflater, _>(h, |d| d.ended)? {
        return ev.throw_java(NPE, Some("Deflater has been closed"));
    }
    Ok(())
}

fn deflater_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let level = if desc == "()V" { -1 } else { int(args, 1)? };
    let nowrap = desc == "(IZ)V" && int(args, 2)? != 0;
    if !(-1..=9).contains(&level) {
        // `deflateInit2` answers Z_STREAM_ERROR.
        return ev.throw_java(IAE, None);
    }
    ev.init_native_obj(recv, make_native(Deflater::new(level, nowrap)))
}

fn deflater_deflate(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let (b, r) = array_range(ev, desc, args)?;
    let flush = if desc == "([BIII)I" { int(args, 4)? } else { 0 };
    if !matches!(flush, 0 | 2 | 3) {
        return ev.throw_java(IAE, None);
    }
    open_deflater(ev, h)?;
    let len = r.len().min(1 << 20);
    ev.charge(len as u64 / 64)?;
    let out = with::<Deflater, _>(h, |d| d.deflate(len, flush))?;
    ev.store_bytes(&b, r.start, &out)?;
    ret_int(out.len() as i32)
}

fn deflater_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let v = int(args, 1)?;
    let valid = if name == "setLevel" {
        (-1..=9).contains(&v)
    } else {
        (0..=2).contains(&v)
    };
    if !valid {
        let what = if name == "setLevel" {
            "invalid compression level"
        } else {
            "invalid strategy"
        };
        return ev.throw_java(IAE, (name == "setLevel").then_some(what));
    }
    let started = with::<Deflater, _>(h, |d| {
        if name == "setLevel" {
            d.level = v;
        } else {
            d.strategy = v;
        }
        let started = d.total_in + d.total_out != 0;
        if !started {
            d.restart();
        }
        started
    })?;
    if started {
        return refuse(Reason::Unmodelled, "Deflater parameters changed mid-stream");
    }
    void()
}

fn deflater_query(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if !matches!(name, "needsInput" | "finished") {
        open_deflater(ev, h)?;
    }
    with::<Deflater, _>(h, |d| {
        Some(match name {
            "needsInput" => EvalValue::boolean(d.needs_input()),
            "finished" => EvalValue::boolean(d.finished),
            "getAdler" => EvalValue::I32(d.adler as i32),
            "getTotalIn" => EvalValue::I32(d.total_in as i32),
            "getTotalOut" => EvalValue::I32(d.total_out as i32),
            "getBytesRead" => EvalValue::I64(d.total_in as i64),
            _ => EvalValue::I64(d.total_out as i64),
        })
    })
}

fn deflater_set_input(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    let input = input_arg(ev, desc, args)?;
    with::<Deflater, _>(h, |d| d.set_input(input))?;
    void()
}

class! {
    DEFLATER = "Ljava/util/zip/Deflater;" extends "Ljava/lang/Object;" implements [];
    new "()V" => deflater_init;
    new "(I)V" => deflater_init;
    new "(IZ)V" => deflater_init;
    fn "setInput" "([B)V" => deflater_set_input;
    fn "setInput" "([BII)V" => deflater_set_input;
    fn "setLevel" | "setStrategy" "(I)V" => deflater_set;
    fn "finish" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Deflater, _>(h, Deflater::finish)?;
        void()
    };
    fn "deflate" "([B)I" => deflater_deflate;
    fn "deflate" "([BII)I" => deflater_deflate;
    fn "deflate" "([BIII)I" => deflater_deflate;
    fn "needsInput" | "finished" "()Z" => deflater_query;
    fn "getAdler" | "getTotalIn" | "getTotalOut" "()I" => deflater_query;
    fn "getBytesRead" | "getBytesWritten" "()J" => deflater_query;
    fn "reset" "()V" => |ev, _, h, _, _, _| {
        open_deflater(ev, h)?;
        with::<Deflater, _>(h, Deflater::reset)?;
        void()
    };
    fn "end" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Deflater, _>(h, |d| d.ended = true)?;
        void()
    };
}

// ---------------------------------------------------------------------------
// ZipEntry
// ---------------------------------------------------------------------------

/// A `ZipEntry`; -1 marks a value not set.
#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub(crate) name: String,
    pub(crate) size: i64,
    pub(crate) csize: i64,
    pub(crate) crc: i64,
    pub(crate) method: i32,
    /// MS-DOS date and time.
    pub(crate) time: i64,
    pub(crate) extra: Option<Vec<u8>>,
    pub(crate) comment: Option<String>,
}

impl ZipEntry {
    pub(crate) fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            size: -1,
            csize: -1,
            crc: -1,
            method: -1,
            time: -1,
            extra: None,
            comment: None,
        }
    }
}

native_object!(ZipEntry, _s => "Ljava/util/zip/ZipEntry;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.name.clone())
    }
    fn java_hash_code(&self) -> Option<i32> {
        let units: Vec<u16> = self.name.encode_utf16().collect();
        Some(crate::jdk::java_hash(&units))
    }
);

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// `ZipUtils.dosToJavaTime` in the sandbox's time zone, UTC.
fn dos_to_millis(dos: i64) -> i64 {
    let days = days_from_civil(
        ((dos >> 25) & 0x7f) + 1980,
        ((dos >> 21) & 0x0f).max(1),
        (dos >> 16) & 0x1f,
    );
    let secs = ((dos >> 11) & 0x1f) * 3600 + ((dos >> 5) & 0x3f) * 60 + ((dos << 1) & 0x3e);
    (days * 86_400 + secs) * 1000
}

/// `ZipUtils.javaToDosTime` in UTC.
pub(super) fn millis_to_dos(ms: i64) -> i64 {
    let secs = ms.div_euclid(1000);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    let year = yoe + era * 400 + i64::from(month <= 2);
    if year < 1980 {
        return (1 << 21) | (1 << 16);
    }
    let t = secs.rem_euclid(86_400);
    ((year - 1980) << 25)
        | (month << 21)
        | (day << 16)
        | ((t / 3600) << 11)
        | ((t / 60 % 60) << 5)
        | (t % 60 / 2)
}

fn entry_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let e = with::<ZipEntry, _>(h, |e| e.clone())?;
    Ok(Some(match name {
        "getName" | "toString" => ev.alloc_str(&e.name)?,
        "getSize" => EvalValue::I64(e.size),
        "getCompressedSize" => EvalValue::I64(e.csize),
        "getCrc" => EvalValue::I64(e.crc),
        "getTime" if e.time < 0 => EvalValue::I64(-1),
        "getTime" => EvalValue::I64(dos_to_millis(e.time)),
        "getMethod" => EvalValue::I32(e.method),
        "isDirectory" => EvalValue::boolean(e.name.ends_with('/')),
        "getComment" => match e.comment {
            Some(c) => ev.alloc_str(&c)?,
            None => EvalValue::Null,
        },
        "getExtra" => match e.extra {
            Some(x) => ev.new_bytes(&x)?,
            None => EvalValue::Null,
        },
        _ => ev.alloc_native(make_native(e))?,
    }))
}

fn entry_set(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    match name {
        "setMethod" => {
            let m = int(args, 1)?;
            if m != 0 && m != 8 {
                return ev.throw_java(IAE, Some("invalid compression method"));
            }
            with::<ZipEntry, _>(h, |e| e.method = m)?;
        }
        "setComment" => {
            let c = ev.read_str_opt(&arg(args, 1))?;
            with::<ZipEntry, _>(h, |e| e.comment = c)?;
        }
        "setExtra" => {
            let x = arg(args, 1);
            let x = if x.is_null() {
                None
            } else {
                Some(ev.bytes_of(&x)?)
            };
            if x.as_ref().is_some_and(|x| x.len() > 0xffff) {
                return ev.throw_java(IAE, Some("invalid extra field length"));
            }
            with::<ZipEntry, _>(h, |e| e.extra = x)?;
        }
        _ => {
            let v = long(args, 1)?;
            let bad = match name {
                "setSize" if v < 0 => Some("invalid entry size"),
                "setCrc" if !(0..=0xffff_ffff).contains(&v) => Some("invalid entry crc-32"),
                _ => None,
            };
            if bad.is_some() {
                return ev.throw_java(IAE, bad);
            }
            with::<ZipEntry, _>(h, |e| match name {
                "setSize" => e.size = v,
                "setCompressedSize" => e.csize = v,
                "setCrc" => e.crc = v,
                _ => e.time = millis_to_dos(v),
            })?;
        }
    }
    void()
}

class! {
    ZIP_ENTRY = "Ljava/util/zip/ZipEntry;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/Cloneable;"];
    new "(Ljava/lang/String;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let name = ev.read_str_req(&arg(args, 1), "ZipEntry(null)")?;
        if name.encode_utf16().count() > 0xffff {
            return ev.throw_java(IAE, Some("entry name too long"));
        }
        ev.init_native_obj(recv, make_native(ZipEntry::named(&name)))
    };
    new "(Ljava/util/zip/ZipEntry;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let other = arg(args, 1);
        ev.object_id(&other)?;
        let Some(h) = ev.native_of::<ZipEntry>(&other) else {
            return refuse(Reason::Unmodelled, "ZipEntry copy source");
        };
        let copy = with::<ZipEntry, _>(&h, |e| e.clone())?;
        ev.init_native_obj(recv, make_native(copy))
    };
    fn "getName" | "getComment" | "toString" "()Ljava/lang/String;" => entry_get;
    fn "getSize" | "getCompressedSize" | "getCrc" | "getTime" "()J" => entry_get;
    fn "getMethod" "()I" => entry_get;
    fn "isDirectory" "()Z" => entry_get;
    fn "getExtra" "()[B" => entry_get;
    fn "clone" "()Ljava/lang/Object;" => entry_get;
    fn "setSize" | "setCompressedSize" | "setCrc" | "setTime" "(J)V" => entry_set;
    fn "setMethod" "(I)V" => entry_set;
    fn "setComment" "(Ljava/lang/String;)V" => entry_set;
    fn "setExtra" "([B)V" => entry_set;
}

// ---------------------------------------------------------------------------
// InflaterInputStream, GZIPInputStream, ZipInputStream
// ---------------------------------------------------------------------------

/// The state `InflaterInputStream` adds to its `in`.
#[derive(Debug)]
pub(crate) struct InflaterIn {
    /// `inf`, an [`Inflater`].
    inf: EvalValue,
    size: usize,
    /// Whether `close()` ends the inflater.
    owns: bool,
    pub(crate) closed: bool,
    pub(crate) reach_eof: bool,
}

impl InflaterIn {
    /// Whether `available()` is 0. A shared inflater may have finished outside the stream; its
    /// owner sees that on the next read.
    pub(crate) fn at_end(&self) -> bool {
        self.reach_eof
    }
}

#[derive(Debug)]
pub(crate) struct GzipIn {
    pub(crate) inflater: InflaterIn,
    crc: u32,
    pub(crate) eos: bool,
}

#[derive(Debug)]
pub(crate) struct ZipIn {
    pub(crate) inflater: InflaterIn,
    /// The open entry, shared with the program (`readEnd` fills it in).
    entry: Option<NativeHandle>,
    flag: u32,
    crc: u32,
    /// Bytes left of a stored entry.
    remaining: i64,
    pub(crate) entry_eof: bool,
    pub(crate) closed: bool,
}

fn new_inflater_in(ev: &mut Evaluator<'_, '_>, size: usize) -> EvalResult<InflaterIn> {
    Ok(InflaterIn {
        inf: ev.alloc_native(make_native(Inflater::new(true)))?,
        size,
        owns: true,
        closed: false,
        reach_eof: false,
    })
}

/// The inflater's parts of whichever stream `h` is.
fn parts(h: &NativeHandle) -> EvalResult<(EvalValue, EvalValue, usize, bool)> {
    with::<InStream, _>(h, |s| {
        let input = s.input.clone();
        let i = match &s.kind {
            In::Inflater(i) => i,
            In::Gzip(g) => &g.inflater,
            In::Zip(z) => &z.inflater,
            _ => return None,
        };
        Some((input, i.inf.clone(), i.size, i.closed))
    })?
    .ok_or_else(lost_state)
}

fn inflater_of(ev: &Evaluator<'_, '_>, inf: &EvalValue) -> EvalResult<NativeHandle> {
    ev.native_of::<Inflater>(inf)
        .ok_or(Refusal::new(Reason::Unmodelled, "Inflater subclass"))
}

/// `InflaterInputStream.read(b, 0, len)`.
pub(super) fn inflater_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    let (input, inf, size, closed) = parts(h)?;
    if closed {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    let inf = inflater_of(ev, &inf)?;
    loop {
        open_inflater(ev, &inf)?;
        match with::<Inflater, _>(&inf, |i| i.inflate(len))? {
            Err(msg) => return ev.throw_java(ZIP_EXCEPTION, Some(msg)),
            Ok(out) if !out.is_empty() => {
                ev.charge(out.len() as u64)?;
                return Ok(Some(out));
            }
            Ok(_) => {}
        }
        let (over, hungry) =
            with::<Inflater, _>(&inf, |i| (i.finished || i.needs_dict, i.remaining() == 0))?;
        if over {
            with::<InStream, _>(h, |s| match &mut s.kind {
                In::Inflater(i) => i.reach_eof = true,
                In::Gzip(g) => g.inflater.reach_eof = true,
                _ => {}
            })?;
            return Ok(None);
        }
        if hungry {
            // fill()
            let Some(more) = ev.in_read(&input, size)? else {
                return ev.throw_java(EOF, Some("Unexpected end of ZLIB input stream"));
            };
            with::<Inflater, _>(&inf, |i| i.set_input(more))?;
        }
    }
}

/// Bytes left in an inflater's buffer, then the stream below it.
struct Source {
    left: std::collections::VecDeque<u8>,
    input: EvalValue,
}

impl Source {
    fn byte(&mut self, ev: &mut Evaluator<'_, '_>) -> EvalResult<u8> {
        if let Some(b) = self.left.pop_front() {
            return Ok(b);
        }
        match ev.in_read1(&self.input)? {
            Some(b) => Ok(b),
            None => ev.throw_java(EOF, None),
        }
    }

    fn uint(&mut self, ev: &mut Evaluator<'_, '_>) -> EvalResult<u32> {
        let mut v = 0;
        for i in 0..4 {
            v |= u32::from(self.byte(ev)?) << (8 * i);
        }
        Ok(v)
    }
}

/// `GZIPInputStream.readHeader`.
fn gzip_header(ev: &mut Evaluator<'_, '_>, src: &mut Source) -> EvalResult<()> {
    let mut seen = Vec::new();
    let mut next = |ev: &mut Evaluator<'_, '_>, src: &mut Source| -> EvalResult<u8> {
        let b = src.byte(ev)?;
        seen.push(b);
        Ok(b)
    };
    let magic = u16::from_le_bytes([next(ev, src)?, next(ev, src)?]);
    if magic != 0x8b1f {
        return ev.throw_java(ZIP_EXCEPTION, Some("Not in GZIP format"));
    }
    if next(ev, src)? != 8 {
        return ev.throw_java(ZIP_EXCEPTION, Some("Unsupported compression method"));
    }
    let flags = next(ev, src)?;
    for _ in 0..6 {
        next(ev, src)?;
    }
    if flags & 4 != 0 {
        let n = u16::from_le_bytes([next(ev, src)?, next(ev, src)?]);
        for _ in 0..n {
            next(ev, src)?;
        }
    }
    for text in [8, 16] {
        if flags & text != 0 {
            while next(ev, src)? != 0 {}
        }
    }
    if flags & 2 != 0 {
        let want = crc32_update(0, &seen) as u16;
        if u16::from_le_bytes([src.byte(ev)?, src.byte(ev)?]) != want {
            return ev.throw_java(ZIP_EXCEPTION, Some("Corrupt GZIP header"));
        }
    }
    Ok(())
}

/// `GZIPInputStream.read(b, 0, len)`.
pub(super) fn gzip_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    loop {
        let (input, inf, _, closed) = parts(h)?;
        if closed {
            return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
        }
        let eos = with::<InStream, _>(h, |s| matches!(&s.kind, In::Gzip(g) if g.eos))?;
        if eos {
            return Ok(None);
        }
        if let Some(out) = inflater_read(ev, h, len)? {
            with::<InStream, _>(h, |s| {
                if let In::Gzip(g) = &mut s.kind {
                    g.crc = crc32_update(g.crc, &out);
                }
            })?;
            return Ok(Some(out));
        }
        // readTrailer()
        let inf = inflater_of(ev, &inf)?;
        let (left, written) = with::<Inflater, _>(&inf, |i| (i.take_rest(), i.total_out as u32))?;
        let n = left.len();
        let mut src = Source {
            left: left.into(),
            input: input.clone(),
        };
        let crc = with::<InStream, _>(h, |s| match &s.kind {
            In::Gzip(g) => g.crc,
            _ => 0,
        })?;
        if src.uint(ev)? != crc || src.uint(ev)? != written {
            return ev.throw_java(ZIP_EXCEPTION, Some("Corrupt GZIP trailer"));
        }
        // Another member may follow; garbage after a complete one is ignored.
        let more = ev.in_available(&input)? > 0 || n > 26;
        let next = if more {
            let header = gzip_header(ev, &mut src);
            ev.catch_java(header, IO_EXCEPTION)?.is_some()
        } else {
            false
        };
        if next {
            with::<Inflater, _>(&inf, |i| {
                *i = Inflater::new(true);
                i.set_input(src.left.into());
            })?;
        }
        with::<InStream, _>(h, |s| {
            if let In::Gzip(g) = &mut s.kind {
                g.eos = !next;
                g.crc = 0;
                g.inflater.reach_eof = !next;
            }
        })?;
    }
}

fn size_arg(ev: &mut Evaluator<'_, '_>, size: i32) -> EvalResult<usize> {
    if size <= 0 {
        return ev.throw_java(IAE, Some("buffer size <= 0"));
    }
    if size as usize > crate::jdk::MAX_SIZE_ARG {
        return refuse(Reason::Size, "stream buffer size");
    }
    Ok(size as usize)
}

fn inflater_stream_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let own = desc == "(Ljava/io/InputStream;)V";
    if arg(args, 1).is_null() || (!own && arg(args, 2).is_null()) {
        return ev.throw_java(NPE, None);
    }
    let size = if desc.ends_with("I)V") {
        let n = int(args, 3)?;
        size_arg(ev, n)?
    } else {
        512
    };
    let inf = if own {
        ev.alloc_native(make_native(Inflater::new(false)))?
    } else {
        arg(args, 2)
    };
    let kind = In::Inflater(InflaterIn {
        inf,
        size,
        owns: own,
        closed: false,
        reach_eof: false,
    });
    wrap(ev, recv, args, "Ljava/util/zip/InflaterInputStream;", kind)
}

class! {
    INFLATER_INPUT_STREAM = "Ljava/util/zip/InflaterInputStream;" extends "Ljava/io/FilterInputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => inflater_stream_init;
    new "(Ljava/io/InputStream;Ljava/util/zip/Inflater;)V" => inflater_stream_init;
    new "(Ljava/io/InputStream;Ljava/util/zip/Inflater;I)V" => inflater_stream_init;
    iget "inf" "Ljava/util/zip/Inflater;" => |ev, h, _, _| {
        ev.charge(1)?;
        parts(h).map(|p| Some(p.1))
    };
}

fn gzip_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    if arg(args, 1).is_null() {
        return ev.throw_java(NPE, None);
    }
    let size = if desc == "(Ljava/io/InputStream;I)V" {
        let n = int(args, 2)?;
        size_arg(ev, n)?
    } else {
        512
    };
    let kind = In::Gzip(GzipIn {
        inflater: new_inflater_in(ev, size)?,
        crc: 0,
        eos: false,
    });
    wrap(ev, recv, args, "Ljava/util/zip/GZIPInputStream;", kind)?;
    let mut src = Source {
        left: std::collections::VecDeque::new(),
        input: arg(args, 1),
    };
    gzip_header(ev, &mut src)
}

class! {
    GZIP_INPUT_STREAM = "Ljava/util/zip/GZIPInputStream;" extends "Ljava/util/zip/InflaterInputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => gzip_init;
    new "(Ljava/io/InputStream;I)V" => gzip_init;
}

fn le(b: &[u8], at: usize, n: usize) -> u32 {
    b.iter()
        .skip(at)
        .take(n)
        .rev()
        .fold(0, |a, &b| (a << 8) | u32::from(b))
}

fn with_zip<R>(h: &NativeHandle, f: impl FnOnce(&mut ZipIn) -> R) -> EvalResult<R> {
    with::<InStream, _>(h, |s| match &mut s.kind {
        In::Zip(z) => Some(f(z)),
        _ => None,
    })?
    .ok_or_else(lost_state)
}

fn zip_open(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    if with_zip(h, |z| z.closed)? {
        return ev.throw_java(IO_EXCEPTION, Some(CLOSED));
    }
    Ok(())
}

/// Puts `b` back into the `PushbackInputStream` a `ZipInputStream` reads.
fn put_back(ev: &mut Evaluator<'_, '_>, input: &EvalValue, b: &[u8]) -> EvalResult<()> {
    let arr = ev.new_bytes(b)?;
    ev.java_call(input, "unread", "([B)V", &[arr]).map(|_| ())
}

/// `ZipInputStream.read(b, 0, len)`.
pub(super) fn zip_read(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    len: usize,
) -> EvalResult<Option<Vec<u8>>> {
    zip_open(ev, h)?;
    let Some(entry) = with_zip(h, |z| z.entry.clone())? else {
        return Ok(None);
    };
    let method = with::<ZipEntry, _>(&entry, |e| e.method)?;
    let (input, inf, ..) = parts(h)?;
    match method {
        8 => {
            let got = inflater_read(ev, h, len)?;
            if let Some(b) = &got {
                with_zip(h, |z| z.crc = crc32_update(z.crc, b))?;
            } else {
                zip_read_end(ev, h, &entry, &input, &inf)?;
                with_zip(h, |z| {
                    z.entry_eof = true;
                    z.entry = None;
                })?;
            }
            Ok(got)
        }
        0 => {
            let left = with_zip(h, |z| z.remaining)?;
            if left <= 0 {
                with_zip(h, |z| {
                    z.entry_eof = true;
                    z.entry = None;
                })?;
                return Ok(None);
            }
            let Some(b) = ev.in_read(&input, len.min(left as usize))? else {
                return ev.throw_java(ZIP_EXCEPTION, Some("unexpected EOF"));
            };
            let (left, crc) = with_zip(h, |z| {
                z.crc = crc32_update(z.crc, &b);
                z.remaining -= b.len() as i64;
                (z.remaining, i64::from(z.crc))
            })?;
            let want = with::<ZipEntry, _>(&entry, |e| e.crc)?;
            if left == 0 && want != crc {
                let msg = format!("invalid entry CRC (expected 0x{want:x} but got 0x{crc:x})");
                return ev.throw_java(ZIP_EXCEPTION, Some(&msg));
            }
            Ok(Some(b))
        }
        _ => ev.throw_java(ZIP_EXCEPTION, Some("invalid compression method")),
    }
}

/// `ZipInputStream.readEnd`: the bytes read past the entry go back, and its sizes and CRC are
/// checked (against the data descriptor when the header left them out).
fn zip_read_end(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    entry: &NativeHandle,
    input: &EvalValue,
    inf: &EvalValue,
) -> EvalResult<()> {
    let inf = inflater_of(ev, inf)?;
    let (rest, read, written) = with::<Inflater, _>(&inf, |i| {
        (i.take_rest(), i.total_in as i64, i.total_out as i64)
    })?;
    if !rest.is_empty() {
        put_back(ev, input, &rest)?;
    }
    let (flag, crc) = with_zip(h, |z| (z.flag, i64::from(z.crc)))?;
    if flag & 8 != 0 {
        let d = ev.in_read_fully(input, 16)?;
        let signed = le(&d, 0, 4) == EXT_SIG;
        let at = if signed { 4 } else { 0 };
        let field = |i: usize| i64::from(le(&d, at + 4 * i, 4));
        let (c, cs, s) = (field(0), field(1), field(2));
        if !signed {
            put_back(ev, input, d.get(12..).unwrap_or(&[]))?;
        }
        with::<ZipEntry, _>(entry, |e| (e.crc, e.csize, e.size) = (c, cs, s))?;
    }
    let (size, csize, want) = with::<ZipEntry, _>(entry, |e| (e.size, e.csize, e.crc))?;
    let msg = if size != written {
        format!("invalid entry size (expected {size} but got {written} bytes)")
    } else if csize != read {
        format!("invalid entry compressed size (expected {csize} but got {read} bytes)")
    } else if want != crc {
        format!("invalid entry CRC (expected 0x{want:x} but got 0x{crc:x})")
    } else {
        return Ok(());
    };
    ev.throw_java(ZIP_EXCEPTION, Some(&msg))
}

fn zip_close_entry(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    zip_open(ev, h)?;
    while zip_read(ev, h, 512)?.is_some() {}
    with_zip(h, |z| z.entry_eof = true)
}

fn zip_next_entry(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    zip_open(ev, h)?;
    if with_zip(h, |z| z.entry.is_some())? {
        zip_close_entry(ev, h)?;
    }
    let (input, inf, ..) = parts(h)?;
    let inf = inflater_of(ev, &inf)?;
    open_inflater(ev, &inf)?;
    with::<Inflater, _>(&inf, |i| *i = Inflater::new(true))?;
    // readLOC()
    let loc = ev.in_read_n(&input, 30)?;
    if loc.len() < 30 || le(&loc, 0, 4) != LOC_SIG {
        return Ok(Some(EvalValue::Null));
    }
    let flag = le(&loc, 6, 2);
    let name = ev.in_read_fully(&input, le(&loc, 26, 2) as usize)?;
    let mut e = ZipEntry::named(&String::from_utf8_lossy(&name));
    if flag & 1 != 0 {
        return ev.throw_java(ZIP_EXCEPTION, Some("encrypted ZIP entry not supported"));
    }
    e.method = le(&loc, 8, 2) as i32;
    e.time = i64::from(le(&loc, 10, 4));
    if flag & 8 == 0 {
        e.crc = i64::from(le(&loc, 14, 4));
        e.csize = i64::from(le(&loc, 18, 4));
        e.size = i64::from(le(&loc, 22, 4));
    } else if e.method != 8 {
        return ev.throw_java(
            ZIP_EXCEPTION,
            Some("only DEFLATED entries can have EXT descriptor"),
        );
    }
    let extra = le(&loc, 28, 2) as usize;
    if extra > 0 {
        e.extra = Some(ev.in_read_fully(&input, extra)?);
    }
    let stored = if e.method == 0 { e.size } else { 0 };
    let entry = make_native(e);
    with_zip(h, |z| {
        z.entry = Some(std::rc::Rc::clone(&entry));
        z.flag = flag;
        z.crc = 0;
        z.remaining = stored;
        z.entry_eof = false;
    })?;
    ev.alloc_native(entry).map(Some)
}

class! {
    ZIP_INPUT_STREAM = "Ljava/util/zip/ZipInputStream;" extends "Ljava/util/zip/InflaterInputStream;" implements [];
    new "(Ljava/io/InputStream;)V" => zip_init;
    new "(Ljava/io/InputStream;Ljava/nio/charset/Charset;)V" => zip_init;
    fn "getNextEntry" "()Ljava/util/zip/ZipEntry;" => zip_next_entry;
    fn "closeEntry" "()V" => |ev, _, h, _, _, _| {
        zip_close_entry(ev, h)?;
        void()
    };
}

fn zip_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    if arg(args, 1).is_null() {
        return ev.throw_java(NPE, Some("in is null"));
    }
    let pushback = ev.alloc_native(make_native(InStream::pushback(arg(args, 1), 512)))?;
    let inflater = new_inflater_in(ev, 512)?;
    let kind = In::Zip(ZipIn {
        inflater,
        entry: None,
        flag: 0,
        crc: 0,
        remaining: 0,
        entry_eof: false,
        closed: false,
    });
    let class = "Ljava/util/zip/ZipInputStream;";
    wrap(ev, recv, &[EvalValue::Null, pushback], class, kind)
}

/// Ends the inflater a closed stream owns.
pub(super) fn end_owned(ev: &Evaluator<'_, '_>, i: &InflaterIn) {
    if i.owns {
        if let Some(h) = ev.native_of::<Inflater>(&i.inf) {
            // The state is an `Inflater`: `native_of` checked it.
            let _ = with::<Inflater, _>(&h, |i| i.ended = true);
        }
    }
}

// ---------------------------------------------------------------------------
// Archive writing (the stream state is in `io_out`)
// ---------------------------------------------------------------------------

/// The local header, data descriptor, central directory record and end record of an archive.
pub(super) mod write {
    use super::{CEN_SIG, END_SIG, EXT_SIG, LOC_SIG, ZipEntry};

    /// A written entry: what the central directory repeats.
    #[derive(Clone, Debug)]
    pub(in crate::registry) struct Written {
        pub entry: ZipEntry,
        pub flag: u16,
        pub offset: u32,
    }

    fn put16(out: &mut Vec<u8>, v: u32) {
        out.extend((v as u16).to_le_bytes());
    }

    fn put32(out: &mut Vec<u8>, v: i64) {
        out.extend((v as u32).to_le_bytes());
    }

    fn version(e: &ZipEntry) -> u32 {
        if e.method == 8 { 20 } else { 10 }
    }

    pub(in crate::registry) fn local_header(w: &Written) -> Vec<u8> {
        let e = &w.entry;
        let name = e.name.as_bytes();
        let extra = e.extra.as_deref().unwrap_or(&[]);
        let mut out = Vec::new();
        put32(&mut out, i64::from(LOC_SIG));
        put16(&mut out, version(e));
        put16(&mut out, u32::from(w.flag));
        put16(&mut out, e.method as u32);
        put32(&mut out, e.time);
        let known = w.flag & 8 == 0;
        for v in [e.crc, e.csize, e.size] {
            put32(&mut out, if known { v } else { 0 });
        }
        put16(&mut out, name.len() as u32);
        put16(&mut out, extra.len() as u32);
        out.extend(name);
        out.extend(extra);
        out
    }

    pub(in crate::registry) fn descriptor(e: &ZipEntry) -> Vec<u8> {
        let mut out = Vec::new();
        for v in [i64::from(EXT_SIG), e.crc, e.csize, e.size] {
            put32(&mut out, v);
        }
        out
    }

    pub(in crate::registry) fn directory(
        entries: &[Written],
        offset: u64,
        comment: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for w in entries {
            let e = &w.entry;
            let extra = e.extra.as_deref().unwrap_or(&[]);
            let note = e.comment.as_deref().unwrap_or("").as_bytes();
            put32(&mut out, i64::from(CEN_SIG));
            put16(&mut out, version(e));
            put16(&mut out, version(e));
            put16(&mut out, u32::from(w.flag));
            put16(&mut out, e.method as u32);
            for v in [e.time, e.crc, e.csize, e.size] {
                put32(&mut out, v);
            }
            for n in [e.name.len(), extra.len(), note.len(), 0, 0] {
                put16(&mut out, n as u32);
            }
            put32(&mut out, 0);
            put32(&mut out, i64::from(w.offset));
            out.extend(e.name.as_bytes());
            out.extend(extra);
            out.extend(note);
        }
        let size = out.len() as i64;
        put32(&mut out, i64::from(END_SIG));
        put32(&mut out, 0);
        put16(&mut out, entries.len() as u32);
        put16(&mut out, entries.len() as u32);
        put32(&mut out, size);
        put32(&mut out, offset as i64);
        put16(&mut out, comment.len() as u32);
        out.extend(comment);
        out
    }
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &INFLATER,
    &DEFLATER,
    &ZIP_ENTRY,
    &INFLATER_INPUT_STREAM,
    &GZIP_INPUT_STREAM,
    &ZIP_INPUT_STREAM,
];
