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

/// Emulates `java.io.InputStream` and `java.io.ByteArrayInputStream` members on
/// [`Obj::ByteArrayStream`].
pub(crate) fn io_stream_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    let id = stream_id(args)?;
    match m.name {
        "<init>" => {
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
        "read" => match m.descriptor {
            "()I" => {
                let Some(Obj::ByteArrayStream { bytes, pos }) = host.heap_mut().get_mut(id) else {
                    return refuse(
                        Reason::Unmodelled,
                        "InputStream.read on non-ByteArrayStream",
                    );
                };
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
                    return refuse(Reason::Throws, "null array");
                }
                let buf_len = match host.heap().array_of(&buf_arg)? {
                    Some(a) if matches!(a.data, ArrData::B(_)) => a.data.len(),
                    Some(_) => return refuse(Reason::Unmodelled, "not a byte[]"),
                    None => return refuse(Reason::Throws, "null array"),
                };
                let (off, len) = if m.descriptor == "([B)I" {
                    (0usize, buf_len)
                } else {
                    let o = int(args, 2)?;
                    let l = int(args, 3)?;
                    let (Ok(o), Ok(l)) = (usize::try_from(o), usize::try_from(l)) else {
                        return refuse(Reason::Throws, "range out of bounds");
                    };
                    if o.checked_add(l).is_none_or(|end| end > buf_len) {
                        return refuse(Reason::Throws, "range out of bounds");
                    }
                    (o, l)
                };
                if len == 0 {
                    return ok_int(0);
                }
                let chunk: Option<Vec<u8>> = {
                    let Some(Obj::ByteArrayStream { bytes, pos }) = host.heap_mut().get_mut(id)
                    else {
                        return refuse(
                            Reason::Unmodelled,
                            "InputStream.read on non-ByteArrayStream",
                        );
                    };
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
        "available" => {
            let Some(Obj::ByteArrayStream { bytes, pos }) = host.heap().get(id) else {
                return refuse(Reason::Unmodelled, "InputStream.available");
            };
            ok_int(bytes.len().saturating_sub(*pos) as i32)
        }
        "skip" => {
            let n = long(args, 1)?;
            let Some(Obj::ByteArrayStream { bytes, pos }) = host.heap_mut().get_mut(id) else {
                return refuse(Reason::Unmodelled, "InputStream.skip");
            };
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
                return refuse(Reason::Unmodelled, "InputStream.reset");
            };
            *pos = 0;
            Ok(None)
        }
        "close" | "mark" => Ok(None),
        "markSupported" => ok_bool(true),
        _ => refuse(Reason::Unmodelled, "InputStream member"),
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
