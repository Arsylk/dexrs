//! Pure-Rust `java.io.ByteArrayInputStream` / `java.io.InputStream` emulation over
//! [`Obj::ByteArrayStream`], used both for direct `ByteArrayInputStream` construction and as
//! the local fallback for `AssetManager.open` when no Protocol v2 `JdkSession` is active
//! (`docs/VM.md` §2–§3).

use std::rc::Rc;

use super::{Host, JdkMember, arg, bytes, int, long, ok_bool, ok_int, ok_long};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

type R = EvalResult<Option<EvalValue>>;

fn stream_id(args: &[EvalValue]) -> EvalResult<ObjId> {
    let recv = arg(args, 0)?;
    if recv.is_null() {
        return refuse(Reason::Throws, "null receiver");
    }
    match *recv {
        EvalValue::Ref(id) => Ok(id),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque InputStream"),
        _ => refuse(Reason::Unmodelled, "not an InputStream"),
    }
}

/// Decodes Java Modified UTF-8 (`DataInputStream.readUTF`) bytes into UTF-16 code units.
pub(crate) fn decode_modified_utf8(raw: &[u8]) -> Result<Vec<u16>, &'static str> {
    let mut units: Vec<u16> = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        let b0 = raw.get(i).copied().unwrap_or(0);
        match b0 >> 4 {
            0..=7 => {
                i += 1;
                units.push(u16::from(b0));
            }
            12 | 13 => {
                if i + 1 >= raw.len() {
                    return Err("UTFDataFormatException: partial character at end");
                }
                let b1 = raw.get(i + 1).copied().unwrap_or(0);
                if (b1 & 0xC0) != 0x80 {
                    return Err("UTFDataFormatException: malformed input");
                }
                i += 2;
                units.push((u16::from(b0 & 0x1F) << 6) | u16::from(b1 & 0x3F));
            }
            14 => {
                if i + 2 >= raw.len() {
                    return Err("UTFDataFormatException: partial character at end");
                }
                let b1 = raw.get(i + 1).copied().unwrap_or(0);
                let b2 = raw.get(i + 2).copied().unwrap_or(0);
                if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 {
                    return Err("UTFDataFormatException: malformed input");
                }
                i += 3;
                units.push(
                    (u16::from(b0 & 0x0F) << 12)
                        | (u16::from(b1 & 0x3F) << 6)
                        | u16::from(b2 & 0x3F),
                );
            }
            _ => {
                return Err("UTFDataFormatException: malformed input");
            }
        }
    }
    Ok(units)
}

type StreamBackingMut<'a> = (&'a Rc<[u8]>, &'a mut usize, Option<&'a mut bool>);

fn stream_backing_mut(obj: &mut Obj) -> Option<StreamBackingMut<'_>> {
    match obj {
        Obj::ByteArrayStream { bytes, pos } => Some((bytes, pos, None)),
        Obj::DataInputStream { bytes, pos, closed }
        | Obj::BufferedInputStream { bytes, pos, closed } => Some((bytes, pos, Some(closed))),
        _ => None,
    }
}

fn stream_backing(obj: &Obj) -> Option<(&Rc<[u8]>, usize, bool)> {
    match obj {
        Obj::ByteArrayStream { bytes, pos } => Some((bytes, *pos, false)),
        Obj::DataInputStream { bytes, pos, closed }
        | Obj::BufferedInputStream { bytes, pos, closed } => Some((bytes, *pos, *closed)),
        _ => None,
    }
}

fn read_exact_from_stream(host: &mut dyn Host, id: ObjId, n: usize) -> EvalResult<Vec<u8>> {
    host.charge(1u64.saturating_add(n as u64))?;
    let Some(obj) = host.heap_mut().get_mut(id) else {
        return refuse(Reason::Unmodelled, "dangling InputStream");
    };
    let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
        return refuse(Reason::Unmodelled, "not an InputStream");
    };
    if closed.is_some_and(|c| *c) {
        return refuse(Reason::Throws, "IOException: Stream closed");
    }
    let rem = bytes.len().saturating_sub(*pos);
    if rem < n {
        *pos = bytes.len();
        return refuse(Reason::Throws, "EOFException: unexpected EOF");
    }
    let out = bytes.get(*pos..*pos + n).unwrap_or(&[]).to_vec();
    *pos += n;
    Ok(out)
}

/// Emulates `java.io.InputStream`, `ByteArrayInputStream`, `BufferedInputStream`, and
/// `DataInputStream` members over pure-Rust in-memory stream objects.
pub(crate) fn io_stream_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    if m.class == "Ljava/io/DataInputStream;"
        && m.name == "readUTF"
        && m.descriptor == "(Ljava/io/DataInput;)Ljava/lang/String;"
    {
        let id = stream_id(args)?;
        return read_utf_from_stream(host, id);
    }
    let id = stream_id(args)?;
    match m.name {
        "<init>" if m.class == "Ljava/io/ByteArrayInputStream;" => {
            let data = bytes(host, args, 1)?;
            let slice: Vec<u8> = match m.descriptor {
                "([B)V" => data.into_iter().map(|b| b as u8).collect(),
                "([BII)V" => {
                    let off = int(args, 2)?;
                    let len = int(args, 3)?;
                    let start = usize::try_from(off).unwrap_or(data.len()).min(data.len());
                    let count = usize::try_from(len).unwrap_or(0);
                    let end = start.saturating_add(count).min(data.len());
                    data.get(start..end)
                        .unwrap_or(&[])
                        .iter()
                        .map(|&b| b as u8)
                        .collect()
                }
                _ => return refuse(Reason::Unmodelled, "ByteArrayInputStream.<init>"),
            };
            host.heap_mut().charge(slice.len())?;
            if let Some(slot) = host.heap_mut().get_mut(id) {
                *slot = Obj::ByteArrayStream {
                    bytes: Rc::from(slice),
                    pos: 0,
                };
                Ok(None)
            } else {
                refuse(Reason::Unmodelled, "dangling ByteArrayInputStream")
            }
        }
        "<init>"
            if matches!(
                m.class,
                "Ljava/io/DataInputStream;" | "Ljava/io/BufferedInputStream;"
            ) =>
        {
            if m.class == "Ljava/io/BufferedInputStream;"
                && m.descriptor == "(Ljava/io/InputStream;I)V"
            {
                let sz = int(args, 2)?;
                if sz <= 0 {
                    return refuse(Reason::Throws, "IllegalArgumentException: Buffer size <= 0");
                }
            }
            let inner = arg(args, 1)?;
            if inner.is_null() {
                return refuse(Reason::Throws, "NullPointerException: null InputStream");
            }
            let EvalValue::Ref(inner_id) = *inner else {
                return refuse(Reason::Unmodelled, "InputStream wrapper inner");
            };
            let (data, pos) = match host.heap().get(inner_id).and_then(stream_backing) {
                Some((b, p, false)) => (Rc::clone(b), p),
                Some((_, _, true)) => (Rc::from(Vec::<u8>::new()), 0),
                None => return refuse(Reason::Unmodelled, "unsupported inner InputStream"),
            };
            let built = if m.class == "Ljava/io/DataInputStream;" {
                Obj::DataInputStream {
                    bytes: data,
                    pos,
                    closed: false,
                }
            } else {
                Obj::BufferedInputStream {
                    bytes: data,
                    pos,
                    closed: false,
                }
            };
            if let Some(slot) = host.heap_mut().get_mut(id) {
                *slot = built;
                Ok(None)
            } else {
                refuse(Reason::Unmodelled, "dangling stream receiver")
            }
        }
        "read" => match m.descriptor {
            "()I" => {
                let Some(obj) = host.heap_mut().get_mut(id) else {
                    return refuse(Reason::Unmodelled, "InputStream.read dangling");
                };
                let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                    return refuse(Reason::Unmodelled, "InputStream.read on non-stream");
                };
                if closed.is_some_and(|c| *c) {
                    return refuse(Reason::Throws, "IOException: Stream closed");
                }
                if let Some(&b) = bytes.get(*pos) {
                    *pos += 1;
                    ok_int(i32::from(b))
                } else {
                    ok_int(-1)
                }
            }
            "([B)I" | "([BII)I" => {
                let buf_arg = arg(args, 1)?.clone();
                if buf_arg.is_null() {
                    return refuse(Reason::Throws, "NullPointerException: null array");
                }
                let buf_len = match host.heap().array_of(&buf_arg)? {
                    Some(a) if matches!(a.data, ArrData::B(_)) => a.data.len(),
                    Some(_) => return refuse(Reason::Unmodelled, "not a byte[]"),
                    None => return refuse(Reason::Throws, "NullPointerException: null array"),
                };
                let (off, len) = if m.descriptor == "([B)I" {
                    (0usize, buf_len)
                } else {
                    let o = int(args, 2)?;
                    let l = int(args, 3)?;
                    let (Ok(o), Ok(l)) = (usize::try_from(o), usize::try_from(l)) else {
                        return refuse(
                            Reason::Throws,
                            "IndexOutOfBoundsException: range out of bounds",
                        );
                    };
                    if o.checked_add(l).is_none_or(|end| end > buf_len) {
                        return refuse(
                            Reason::Throws,
                            "IndexOutOfBoundsException: range out of bounds",
                        );
                    }
                    (o, l)
                };
                if len == 0 {
                    return ok_int(0);
                }
                let chunk: Option<Vec<u8>> = {
                    let Some(obj) = host.heap_mut().get_mut(id) else {
                        return refuse(Reason::Unmodelled, "InputStream.read dangling");
                    };
                    let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                        return refuse(Reason::Unmodelled, "InputStream.read on non-stream");
                    };
                    if closed.is_some_and(|c| *c) {
                        return refuse(Reason::Throws, "IOException: Stream closed");
                    }
                    if *pos >= bytes.len() {
                        None
                    } else {
                        let avail = bytes.len() - *pos;
                        let n = len.min(avail);
                        let end = *pos + n;
                        let out = bytes.get(*pos..end).unwrap_or(&[]).to_vec();
                        *pos = end;
                        Some(out)
                    }
                };
                let Some(chunk) = chunk else {
                    return ok_int(-1);
                };
                host.charge(chunk.len() as u64)?;
                let arr = host.heap_mut().array_mut(&buf_arg)?;
                if let ArrData::B(dst) = &mut arr.data {
                    for (k, &b) in chunk.iter().enumerate() {
                        if let Some(slot) = dst.get_mut(off + k) {
                            *slot = b as i8;
                        }
                    }
                }
                ok_int(chunk.len() as i32)
            }
            _ => refuse(Reason::Unmodelled, "InputStream.read overload"),
        },
        "readAllBytes" => {
            let chunk: Vec<u8> = {
                let Some(obj) = host.heap_mut().get_mut(id) else {
                    return refuse(Reason::Unmodelled, "InputStream.readAllBytes dangling");
                };
                let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                    return refuse(Reason::Unmodelled, "InputStream.readAllBytes");
                };
                if closed.is_some_and(|c| *c) {
                    return refuse(Reason::Throws, "IOException: Stream closed");
                }
                let rem = bytes.len().saturating_sub(*pos);
                if rem > super::MAX_SIZE_ARG {
                    return refuse(Reason::Size, "readAllBytes size");
                }
                let out = bytes.get(*pos..).unwrap_or(&[]).to_vec();
                *pos = bytes.len();
                out
            };
            host.charge(chunk.len() as u64)?;
            let signed: Vec<i8> = chunk.into_iter().map(|b| b as i8).collect();
            host.heap_mut().array("[B", ArrData::B(signed)).map(Some)
        }
        "readNBytes" if m.descriptor == "(I)[B" => {
            let n = int(args, 1)?;
            if n < 0 {
                return refuse(Reason::Throws, "IllegalArgumentException: len < 0");
            }
            let want = n as usize;
            if want > super::MAX_SIZE_ARG {
                return refuse(Reason::Size, "readNBytes size");
            }
            let chunk: Vec<u8> = {
                let Some(obj) = host.heap_mut().get_mut(id) else {
                    return refuse(Reason::Unmodelled, "InputStream.readNBytes dangling");
                };
                let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                    return refuse(Reason::Unmodelled, "InputStream.readNBytes");
                };
                if closed.is_some_and(|c| *c) {
                    return refuse(Reason::Throws, "IOException: Stream closed");
                }
                let avail = bytes.len().saturating_sub(*pos);
                let take = want.min(avail);
                let out = bytes.get(*pos..*pos + take).unwrap_or(&[]).to_vec();
                *pos += take;
                out
            };
            host.charge(chunk.len() as u64)?;
            let signed: Vec<i8> = chunk.into_iter().map(|b| b as i8).collect();
            host.heap_mut().array("[B", ArrData::B(signed)).map(Some)
        }
        "readFully" => {
            let buf_arg = arg(args, 1)?.clone();
            if buf_arg.is_null() {
                return refuse(Reason::Throws, "NullPointerException: null array");
            }
            let buf_len = match host.heap().array_of(&buf_arg)? {
                Some(a) if matches!(a.data, ArrData::B(_)) => a.data.len(),
                Some(_) => return refuse(Reason::Unmodelled, "not a byte[]"),
                None => return refuse(Reason::Throws, "NullPointerException: null array"),
            };
            let (off, len) = if m.descriptor == "([B)V" {
                (0usize, buf_len)
            } else {
                let o = int(args, 2)?;
                let l = int(args, 3)?;
                let (Ok(o), Ok(l)) = (usize::try_from(o), usize::try_from(l)) else {
                    return refuse(
                        Reason::Throws,
                        "IndexOutOfBoundsException: range out of bounds",
                    );
                };
                if o.checked_add(l).is_none_or(|end| end > buf_len) {
                    return refuse(
                        Reason::Throws,
                        "IndexOutOfBoundsException: range out of bounds",
                    );
                }
                (o, l)
            };
            if len == 0 {
                return Ok(None);
            }
            let chunk = read_exact_from_stream(host, id, len)?;
            let arr = host.heap_mut().array_mut(&buf_arg)?;
            if let ArrData::B(dst) = &mut arr.data {
                for (k, &b) in chunk.iter().enumerate() {
                    if let Some(slot) = dst.get_mut(off + k) {
                        *slot = b as i8;
                    }
                }
            }
            Ok(None)
        }
        "skipBytes" => {
            let n = int(args, 1)?;
            if n <= 0 {
                return ok_int(0);
            }
            let Some(obj) = host.heap_mut().get_mut(id) else {
                return refuse(Reason::Unmodelled, "DataInputStream.skipBytes");
            };
            let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                return refuse(Reason::Unmodelled, "DataInputStream.skipBytes");
            };
            if closed.is_some_and(|c| *c) {
                return refuse(Reason::Throws, "IOException: Stream closed");
            }
            let avail = bytes.len().saturating_sub(*pos);
            let k = (n as usize).min(avail);
            *pos += k;
            ok_int(k as i32)
        }
        "readBoolean" => {
            let b = read_exact_from_stream(host, id, 1)?;
            ok_bool(b.first().copied().unwrap_or(0) != 0)
        }
        "readByte" => {
            let b = read_exact_from_stream(host, id, 1)?;
            ok_int(i32::from(b.first().copied().unwrap_or(0) as i8))
        }
        "readUnsignedByte" => {
            let b = read_exact_from_stream(host, id, 1)?;
            ok_int(i32::from(b.first().copied().unwrap_or(0)))
        }
        "readShort" => {
            let b = read_exact_from_stream(host, id, 2)?;
            let v = i16::from_be_bytes([
                b.first().copied().unwrap_or(0),
                b.get(1).copied().unwrap_or(0),
            ]);
            ok_int(i32::from(v))
        }
        "readUnsignedShort" | "readChar" => {
            let b = read_exact_from_stream(host, id, 2)?;
            let v = u16::from_be_bytes([
                b.first().copied().unwrap_or(0),
                b.get(1).copied().unwrap_or(0),
            ]);
            ok_int(i32::from(v))
        }
        "readInt" => {
            let b = read_exact_from_stream(host, id, 4)?;
            let v = i32::from_be_bytes([
                b.first().copied().unwrap_or(0),
                b.get(1).copied().unwrap_or(0),
                b.get(2).copied().unwrap_or(0),
                b.get(3).copied().unwrap_or(0),
            ]);
            ok_int(v)
        }
        "readFloat" => {
            let b = read_exact_from_stream(host, id, 4)?;
            let bits = u32::from_be_bytes([
                b.first().copied().unwrap_or(0),
                b.get(1).copied().unwrap_or(0),
                b.get(2).copied().unwrap_or(0),
                b.get(3).copied().unwrap_or(0),
            ]);
            ok_int(bits as i32)
        }
        "readLong" => {
            let b = read_exact_from_stream(host, id, 8)?;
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
            ok_long(v)
        }
        "readDouble" => {
            let b = read_exact_from_stream(host, id, 8)?;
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
            ok_long(bits as i64)
        }
        "readUTF" => read_utf_from_stream(host, id),
        "available" => {
            let Some((bytes, pos, closed)) = host.heap().get(id).and_then(stream_backing) else {
                return refuse(Reason::Unmodelled, "InputStream.available");
            };
            if closed {
                return refuse(Reason::Throws, "IOException: Stream closed");
            }
            ok_int(bytes.len().saturating_sub(pos) as i32)
        }
        "skip" => {
            let n = long(args, 1)?;
            let Some(obj) = host.heap_mut().get_mut(id) else {
                return refuse(Reason::Unmodelled, "InputStream.skip");
            };
            let Some((bytes, pos, closed)) = stream_backing_mut(obj) else {
                return refuse(Reason::Unmodelled, "InputStream.skip");
            };
            if closed.is_some_and(|c| *c) {
                return refuse(Reason::Throws, "IOException: Stream closed");
            }
            if n <= 0 {
                return ok_long(0);
            }
            let avail = bytes.len().saturating_sub(*pos);
            let k = usize::try_from(n).unwrap_or(avail).min(avail);
            *pos += k;
            ok_long(k as i64)
        }
        "reset" => {
            let Some(Obj::ByteArrayStream { pos, .. }) = host.heap_mut().get_mut(id) else {
                return refuse(Reason::Throws, "IOException: mark/reset not supported");
            };
            *pos = 0;
            Ok(None)
        }
        "close" => {
            if let Some(obj) = host.heap_mut().get_mut(id) {
                if let Some((_, _, Some(closed))) = stream_backing_mut(obj) {
                    *closed = true;
                }
            }
            Ok(None)
        }
        "mark" => Ok(None),
        "markSupported" => {
            let is_bais = matches!(host.heap().get(id), Some(Obj::ByteArrayStream { .. }));
            ok_bool(is_bais)
        }
        _ => refuse(Reason::Unmodelled, "InputStream member"),
    }
}

fn read_utf_from_stream(host: &mut dyn Host, id: ObjId) -> R {
    let hdr = read_exact_from_stream(host, id, 2)?;
    let utflen = usize::from(u16::from_be_bytes([
        hdr.first().copied().unwrap_or(0),
        hdr.get(1).copied().unwrap_or(0),
    ]));
    let raw = read_exact_from_stream(host, id, utflen)?;
    match decode_modified_utf8(&raw) {
        Ok(units) => super::new_string(host, units),
        Err(msg) => refuse(Reason::Throws, msg),
    }
}

/// Emulates `java.io.ByteArrayOutputStream` and `java.io.OutputStream` over [`Obj::ByteArrayOut`].
pub(crate) fn byte_array_output_stream_member(
    host: &mut dyn Host,
    m: &JdkMember,
    args: &[EvalValue],
) -> R {
    let id = stream_id(args)?;
    match m.name {
        "<init>" => {
            if m.descriptor == "(I)V" {
                let cap = int(args, 1)?;
                if cap < 0 {
                    return refuse(
                        Reason::Throws,
                        "IllegalArgumentException: Negative initial size",
                    );
                }
                if (cap as usize) > super::MAX_SIZE_ARG {
                    return refuse(Reason::Size, "ByteArrayOutputStream capacity");
                }
            }
            if let Some(slot) = host.heap_mut().get_mut(id) {
                *slot = Obj::ByteArrayOut(Vec::new());
                Ok(None)
            } else {
                refuse(Reason::Unmodelled, "dangling ByteArrayOutputStream")
            }
        }
        "write" => match m.descriptor {
            "(I)V" => {
                let b = int(args, 1)? as u8;
                host.heap_mut().charge(1)?;
                let Some(Obj::ByteArrayOut(buf)) = host.heap_mut().get_mut(id) else {
                    return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
                };
                if buf.len() >= super::MAX_SIZE_ARG {
                    return refuse(Reason::Size, "ByteArrayOutputStream size");
                }
                buf.push(b);
                Ok(None)
            }
            "([B)V" | "([BII)V" => {
                let data = bytes(host, args, 1)?;
                let (off, len) = if m.descriptor == "([B)V" {
                    (0usize, data.len())
                } else {
                    let o = int(args, 2)?;
                    let l = int(args, 3)?;
                    let (Ok(o), Ok(l)) = (usize::try_from(o), usize::try_from(l)) else {
                        return refuse(
                            Reason::Throws,
                            "IndexOutOfBoundsException: range out of bounds",
                        );
                    };
                    if o.checked_add(l).is_none_or(|end| end > data.len()) {
                        return refuse(
                            Reason::Throws,
                            "IndexOutOfBoundsException: range out of bounds",
                        );
                    }
                    (o, l)
                };
                if len == 0 {
                    return Ok(None);
                }
                host.charge(len as u64)?;
                host.heap_mut().charge(len)?;
                let Some(Obj::ByteArrayOut(buf)) = host.heap_mut().get_mut(id) else {
                    return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
                };
                if buf.len().saturating_add(len) > super::MAX_SIZE_ARG {
                    return refuse(Reason::Size, "ByteArrayOutputStream size");
                }
                if let Some(slice) = data.get(off..off + len) {
                    buf.extend(slice.iter().map(|&b| b as u8));
                }
                Ok(None)
            }
            _ => refuse(Reason::Unmodelled, "ByteArrayOutputStream.write"),
        },
        "toByteArray" => {
            let signed: Vec<i8> = {
                let Some(Obj::ByteArrayOut(buf)) = host.heap().get(id) else {
                    return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
                };
                buf.iter().map(|&b| b as i8).collect()
            };
            host.charge(signed.len() as u64)?;
            host.heap_mut().array("[B", ArrData::B(signed)).map(Some)
        }
        "size" => {
            let Some(Obj::ByteArrayOut(buf)) = host.heap().get(id) else {
                return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
            };
            ok_int(buf.len() as i32)
        }
        "reset" => {
            let Some(Obj::ByteArrayOut(buf)) = host.heap_mut().get_mut(id) else {
                return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
            };
            buf.clear();
            Ok(None)
        }
        "toString" => {
            let cs = match m.descriptor {
                "()Ljava/lang/String;" => crate::value::CharsetKind::Utf8,
                "(Ljava/lang/String;)Ljava/lang/String;" => {
                    let cs_name = super::string(host, args, 1)?;
                    let Some(c) = super::charset_by_name(&cs_name, host.opts().min_sdk) else {
                        return refuse(
                            Reason::Throws,
                            "UnsupportedEncodingException: unknown charset",
                        );
                    };
                    c
                }
                "(Ljava/nio/charset/Charset;)Ljava/lang/String;" => {
                    let cs_arg = arg(args, 1)?;
                    if cs_arg.is_null() {
                        return refuse(Reason::Throws, "NullPointerException: charset == null");
                    }
                    let EvalValue::Ref(cid) = *cs_arg else {
                        return refuse(
                            Reason::Unmodelled,
                            "ByteArrayOutputStream.toString charset",
                        );
                    };
                    match host.heap().get(cid) {
                        Some(Obj::Charset(c)) => *c,
                        _ => return refuse(Reason::Unmodelled, "not a Charset"),
                    }
                }
                _ => return refuse(Reason::Unmodelled, "ByteArrayOutputStream.toString"),
            };
            let raw: Vec<u8> = {
                let Some(Obj::ByteArrayOut(buf)) = host.heap().get(id) else {
                    return refuse(Reason::Unmodelled, "not a ByteArrayOutputStream");
                };
                buf.clone()
            };
            host.charge(raw.len() as u64)?;
            let signed: Vec<i8> = raw.into_iter().map(|b| b as i8).collect();
            let units = super::charset::decode(&signed, cs)?;
            super::new_string(host, units)
        }
        "close" | "flush" => Ok(None),
        _ => refuse(Reason::Unmodelled, "ByteArrayOutputStream member"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::testhost::TestHost;
    use crate::value::{ArrData, EvalValue, Obj};

    #[test]
    fn byte_array_input_stream_reads_skips_and_resets() {
        let mut h = TestHost::new();
        let id = h
            .heap
            .alloc(Obj::ByteArrayStream {
                bytes: std::rc::Rc::from(&b"ABCDE"[..]),
                pos: 0,
            })
            .unwrap();
        let stream = EvalValue::Ref(id);
        let one = std::slice::from_ref(&stream);
        assert_eq!(
            h.call("Ljava/io/InputStream;", "available", "()I", one)
                .unwrap(),
            Some(EvalValue::I32(5))
        );
        assert_eq!(
            h.call("Ljava/io/InputStream;", "read", "()I", one).unwrap(),
            Some(EvalValue::I32(i32::from(b'A')))
        );
        assert_eq!(
            h.call(
                "Ljava/io/InputStream;",
                "skip",
                "(J)J",
                &[stream.clone(), EvalValue::I64(1)]
            )
            .unwrap(),
            Some(EvalValue::I64(1))
        );
        let buf = h.heap.array("[B", ArrData::B(vec![0; 4])).unwrap();
        assert_eq!(
            h.call(
                "Ljava/io/InputStream;",
                "read",
                "([BII)I",
                &[
                    stream.clone(),
                    buf.clone(),
                    EvalValue::I32(1),
                    EvalValue::I32(2)
                ]
            )
            .unwrap(),
            Some(EvalValue::I32(2))
        );
        assert_eq!(
            h.heap.array_of(&buf).unwrap().unwrap().data,
            ArrData::B(vec![0, b'C' as i8, b'D' as i8, 0])
        );
        assert_eq!(
            h.call("Ljava/io/InputStream;", "read", "()I", one).unwrap(),
            Some(EvalValue::I32(i32::from(b'E')))
        );
        assert_eq!(
            h.call("Ljava/io/InputStream;", "read", "()I", one).unwrap(),
            Some(EvalValue::I32(-1))
        );
        h.call("Ljava/io/InputStream;", "reset", "()V", one)
            .unwrap();
        assert_eq!(
            h.call("Ljava/io/InputStream;", "available", "()I", one)
                .unwrap(),
            Some(EvalValue::I32(5))
        );
    }
}
