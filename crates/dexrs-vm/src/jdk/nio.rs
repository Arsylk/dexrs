//! The `ByteBuffer` views of the char-pool idiom (`docs/DEOBF.md` §4.5, §5.1):
//! `ByteBuffer.wrap(bytes).asCharBuffer().get(chars, off, len)`, big-endian, over the
//! wrapped array itself (a later write to the array shows through the view).

use super::{Host, JdkMember, arg, int};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, Obj, ObjId};

type R = EvalResult<Option<EvalValue>>;

/// What a buffer receiver is: only its ids and position are read, never a copy of an
/// object.
enum Buffer {
    /// A `ByteBuffer` wrapping this array.
    Bytes(ObjId),
    /// A `CharBuffer` view: its own object, the wrapped array and its position in chars.
    Chars(ObjId, ObjId, usize),
    /// A `ShortBuffer`/`IntBuffer`/`LongBuffer` view: its own object, the wrapped array, its
    /// position in elements, and the element width in bytes.
    Nums(ObjId, ObjId, usize, u8),
    /// Another object.
    Other,
}

fn buffer(host: &dyn Host, v: &EvalValue) -> EvalResult<Buffer> {
    match v {
        EvalValue::Ref(id) => match host.heap().get(*id) {
            Some(Obj::ByteBuffer { array }) => Ok(Buffer::Bytes(*array)),
            Some(Obj::CharView { array, position }) => Ok(Buffer::Chars(*id, *array, *position)),
            Some(Obj::NumView {
                array,
                position,
                width,
            }) => Ok(Buffer::Nums(*id, *array, *position, *width)),
            Some(_) => Ok(Buffer::Other),
            None => refuse(Reason::Unmodelled, "dangling"),
        },
        v if v.is_null() => refuse(Reason::Throws, "null buffer"),
        EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque buffer"),
        _ => refuse(Reason::Unmodelled, "not a buffer"),
    }
}

/// `ByteBuffer.wrap([B)`, `ByteBuffer.asCharBuffer()` / `asShortBuffer()` / `asIntBuffer()` /
/// `asLongBuffer()`, and the views' bulk `get` (`CharBuffer`, `ShortBuffer`, `IntBuffer`,
/// `LongBuffer`).
pub(crate) fn nio_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match (m.class, m.name) {
        ("Ljava/nio/ByteBuffer;", "wrap") => {
            let EvalValue::Ref(array) = arg(args, 0)? else {
                return refuse(Reason::Throws, "wrap(null)");
            };
            let array = *array;
            match host.heap().get(array) {
                Some(Obj::Array(a)) if matches!(a.data, ArrData::B(_)) => {}
                _ => return refuse(Reason::Unmodelled, "wrap of a non-byte[]"),
            }
            host.heap_mut()
                .alloc(Obj::ByteBuffer { array })
                .map(|id| Some(EvalValue::Ref(id)))
        }
        ("Ljava/nio/ByteBuffer;", "asCharBuffer") => match buffer(host, arg(args, 0)?)? {
            Buffer::Bytes(array) => host
                .heap_mut()
                .alloc(Obj::CharView { array, position: 0 })
                .map(|id| Some(EvalValue::Ref(id))),
            _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
        },
        ("Ljava/nio/ByteBuffer;", "asShortBuffer" | "asIntBuffer" | "asLongBuffer") => {
            let width = match m.name {
                "asShortBuffer" => 2,
                "asIntBuffer" => 4,
                _ => 8,
            };
            match buffer(host, arg(args, 0)?)? {
                Buffer::Bytes(array) => host
                    .heap_mut()
                    .alloc(Obj::NumView {
                        array,
                        position: 0,
                        width,
                    })
                    .map(|id| Some(EvalValue::Ref(id))),
                _ => refuse(Reason::Unmodelled, "not a ByteBuffer"),
            }
        }
        ("Ljava/nio/ShortBuffer;" | "Ljava/nio/IntBuffer;" | "Ljava/nio/LongBuffer;", "get") => {
            num_view_get(host, m, args)
        }
        ("Ljava/nio/CharBuffer;", "get") => {
            let Buffer::Chars(view, array, position) = buffer(host, arg(args, 0)?)? else {
                return refuse(Reason::Unmodelled, "not a CharBuffer view");
            };
            let dst_v = arg(args, 1)?.clone();
            let dst_len = match host.heap().array_of(&dst_v)? {
                Some(a) => match &a.data {
                    ArrData::C(c) => c.len(),
                    _ => return refuse(Reason::Unmodelled, "get into a non-char[]"),
                },
                None => return refuse(Reason::Throws, "get(null)"),
            };
            let (off, len) = if args.len() == 4 {
                let (b, e) = super::range_of(int(args, 2)?, int(args, 3)?, dst_len)?;
                (b, e - b)
            } else {
                (0, dst_len)
            };
            // Only the chars read are copied out of the wrapped array.
            let chars: Vec<u16> = match host.heap().get(array) {
                Some(Obj::Array(a)) => match &a.data {
                    ArrData::B(bytes) => {
                        let remaining = (bytes.len() / 2).saturating_sub(position);
                        if len > remaining {
                            return refuse(Reason::Throws, "BufferUnderflowException");
                        }
                        bytes
                            .get(position * 2..(position + len) * 2)
                            .unwrap_or(&[])
                            .chunks_exact(2)
                            .map(|p| match *p {
                                [a, b] => u16::from_be_bytes([a as u8, b as u8]),
                                _ => 0,
                            })
                            .collect()
                    }
                    _ => return refuse(Reason::Unmodelled, "view of a non-byte[]"),
                },
                _ => return refuse(Reason::Unmodelled, "view"),
            };
            host.charge(len as u64)?;
            let dst = host.heap_mut().array_mut(&dst_v)?;
            if let ArrData::C(c) = &mut dst.data {
                if let Some(slot) = c.get_mut(off..off + len) {
                    slot.copy_from_slice(&chars);
                }
            }
            if let Some(Obj::CharView { position, .. }) = host.heap_mut().get_mut(view) {
                *position += len;
            }
            Ok(Some(arg(args, 0)?.clone()))
        }
        _ => refuse(Reason::Unmodelled, "nio member"),
    }
}

/// `ShortBuffer.get([SII)` / `get([S)`, `IntBuffer.get([III)` / `get([I)`, `LongBuffer.get([JII)`
/// / `get([J)`: big-endian elements of the wrapped array, copied into the destination.
fn num_view_get(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let Buffer::Nums(view, array, position, width) = buffer(host, arg(args, 0)?)? else {
        return refuse(Reason::Unmodelled, "not a numeric buffer view");
    };
    let w = usize::from(width);
    let dst_v = arg(args, 1)?.clone();
    let dst_len = match host.heap().array_of(&dst_v)? {
        Some(a) => match (&a.data, width) {
            (ArrData::S(d), 2) => d.len(),
            (ArrData::I(d), 4) => d.len(),
            (ArrData::J(d), 8) => d.len(),
            _ => return refuse(Reason::Unmodelled, "get into a mismatched array"),
        },
        None => return refuse(Reason::Throws, "get(null)"),
    };
    let (off, len) = if args.len() == 4 {
        let (b, e) = super::range_of(int(args, 2)?, int(args, 3)?, dst_len)?;
        (b, e - b)
    } else {
        (0, dst_len)
    };
    let vals: Vec<i64> = match host.heap().get(array) {
        Some(Obj::Array(a)) => match &a.data {
            ArrData::B(bytes) => {
                let remaining = (bytes.len() / w).saturating_sub(position);
                if len > remaining {
                    return refuse(Reason::Throws, "BufferUnderflowException");
                }
                bytes
                    .get(position * w..(position + len) * w)
                    .unwrap_or(&[])
                    .chunks_exact(w)
                    .map(|c| {
                        c.iter()
                            .fold(0i64, |acc, &b| (acc << 8) | i64::from(b as u8))
                    })
                    .collect()
            }
            _ => return refuse(Reason::Unmodelled, "view of a non-byte[]"),
        },
        _ => return refuse(Reason::Unmodelled, "view"),
    };
    host.charge(len as u64)?;
    let dst = host.heap_mut().array_mut(&dst_v)?;
    match &mut dst.data {
        ArrData::S(d) => {
            if let Some(slot) = d.get_mut(off..off + len) {
                for (o, v) in slot.iter_mut().zip(&vals) {
                    *o = *v as u16 as i16;
                }
            }
        }
        ArrData::I(d) => {
            if let Some(slot) = d.get_mut(off..off + len) {
                for (o, v) in slot.iter_mut().zip(&vals) {
                    *o = *v as u32 as i32;
                }
            }
        }
        ArrData::J(d) => {
            if let Some(slot) = d.get_mut(off..off + len) {
                slot.copy_from_slice(&vals);
            }
        }
        _ => {}
    }
    if let Some(Obj::NumView { position, .. }) = host.heap_mut().get_mut(view) {
        *position += len;
    }
    let _ = m;
    Ok(Some(arg(args, 0)?.clone()))
}
