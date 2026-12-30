//! `java.nio` buffers: the seven typed buffers over a shared heap array, with the views
//! (`slice`, `duplicate`, `asIntBuffer`, `asReadOnlyBuffer`, ...) that alias it.
//!
//! As on Android, a direct `ByteBuffer` is backed by a `byte[]` too (`hasArray()` is true),
//! seven bytes longer than asked for, in which the data starts at the first aligned address.

use std::sync::OnceLock;

use super::builtins::{ByteOrderObj, make_native};
use super::support::{
    Handled, IAE, IOOBE, NPE, arg, int, lost_state, range, ret_bool, ret_int, with,
};
use super::{ClassDef, InstanceMethodDef, InstanceMethodFn, NativeHandle, StaticMethodDef};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue, ObjId};

const UOE: &str = "Ljava/lang/UnsupportedOperationException;";
const OVERFLOW: &str = "Ljava/nio/BufferOverflowException;";
const UNDERFLOW: &str = "Ljava/nio/BufferUnderflowException;";
const READ_ONLY: &str = "Ljava/nio/ReadOnlyBufferException;";
const ORDER: &str = "()Ljava/nio/ByteOrder;";

/// Where the data of a direct buffer starts in its array: `byte[]` elements follow a 12-byte
/// header, and the data is aligned to 8.
const DIRECT_OFFSET: usize = 4;

/// The element type of a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Elem {
    B,
    C,
    S,
    I,
    J,
    F,
    D,
}

struct ElemInfo {
    elem: Elem,
    /// `Byte`, as in `ByteBuffer` and `asByteBuffer`.
    name: &'static str,
    prim: &'static str,
    size: usize,
    /// The abstract class, the class over an array of the elements, and the view of a
    /// `ByteBuffer`.
    class: &'static str,
    heap: &'static str,
    view: &'static str,
}

macro_rules! elems {
    ($($e:ident $name:literal $size:literal,)*) => {
        [$(ElemInfo {
            elem: Elem::$e,
            name: $name,
            prim: stringify!($e),
            size: $size,
            class: concat!("Ljava/nio/", $name, "Buffer;"),
            heap: concat!("Ljava/nio/Heap", $name, "Buffer;"),
            view: concat!("Ljava/nio/ByteBufferAs", $name, "Buffer;"),
        }),*]
    };
}

static ELEMS: [ElemInfo; 7] = elems![
    B "Byte" 1,
    C "Char" 2,
    S "Short" 2,
    I "Int" 4,
    J "Long" 8,
    F "Float" 4,
    D "Double" 8,
];

impl Elem {
    fn info(self) -> &'static ElemInfo {
        let [byte, char, short, int, long, float, double] = &ELEMS;
        match self {
            Self::B => byte,
            Self::C => char,
            Self::S => short,
            Self::I => int,
            Self::J => long,
            Self::F => float,
            Self::D => double,
        }
    }

    /// The element whose name is in `text` (`"getInt"`, `"asIntBuffer"`), if any.
    fn named_in(text: &str) -> Option<Self> {
        ELEMS.iter().find(|e| text.contains(e.name)).map(|e| e.elem)
    }

    /// The raw bits of a Java value of this type.
    fn bits(v: &EvalValue) -> EvalResult<u64> {
        match v {
            EvalValue::I32(v) => Ok(u64::from(*v as u32)),
            EvalValue::I64(v) => Ok(*v as u64),
            EvalValue::Null => Ok(0),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque buffer element"),
            _ => refuse(Reason::Unmodelled, "buffer element"),
        }
    }

    /// The Java value of raw bits.
    fn value(self, bits: u64) -> EvalValue {
        match self {
            Self::B => EvalValue::I32(i32::from(bits as i8)),
            Self::C => EvalValue::I32(i32::from(bits as u16)),
            Self::S => EvalValue::I32(i32::from(bits as i16)),
            Self::I | Self::F => EvalValue::I32(bits as i32),
            Self::J | Self::D => EvalValue::I64(bits as i64),
        }
    }

    /// `(int) element`, what `hashCode` adds up.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "JLS §5.1.3 narrows a floating value as Rust's saturating cast does"
    )]
    fn hash_term(self, bits: u64) -> i32 {
        match self {
            Self::B => i32::from(bits as i8),
            Self::C => i32::from(bits as u16),
            Self::S => i32::from(bits as i16),
            Self::I | Self::J => bits as i32,
            Self::F => f32::from_bits(bits as u32) as i32,
            Self::D => f64::from_bits(bits) as i32,
        }
    }

    /// How two elements compare: `Byte.compare`, ..., with `0.0 == -0.0` and `NaN` equal to
    /// itself and above every other value.
    fn compare(self, a: u64, b: u64) -> i32 {
        fn floats(a: f64, b: f64) -> i32 {
            if a < b {
                -1
            } else if a > b {
                1
            } else {
                // Equal, or a NaN on one side or both.
                i32::from(a.is_nan()) - i32::from(b.is_nan())
            }
        }
        match self {
            Self::B => i32::from(a as i8) - i32::from(b as i8),
            Self::C => i32::from(a as u16) - i32::from(b as u16),
            Self::S => i32::from(a as i16) - i32::from(b as i16),
            Self::I => (a as i32).cmp(&(b as i32)) as i32,
            Self::J => (a as i64).cmp(&(b as i64)) as i32,
            Self::F => floats(
                f64::from(f32::from_bits(a as u32)),
                f64::from(f32::from_bits(b as u32)),
            ),
            Self::D => floats(f64::from_bits(a), f64::from_bits(b)),
        }
    }
}

/// A buffer: a window on a heap array it shares with its views.
#[derive(Clone, Debug)]
pub struct Buffer {
    elem: Elem,
    /// The backing array: `byte[]` when `bytes`, else an array of `elem`.
    mem: EvalValue,
    bytes: bool,
    /// Where element 0 is in `mem`, in elements of `mem`.
    off: usize,
    pos: usize,
    limit: usize,
    cap: usize,
    mark: Option<usize>,
    little: bool,
    direct: bool,
    read_only: bool,
    /// Android `ByteBuffer.allocateDirect` is backed by a Java `byte[]` (`hasArray() == true`),
    /// whereas native `NewDirectByteBuffer` and `FileChannel.map` buffers have no backing array.
    has_backing_array: bool,
}

native_object!(Buffer, b => match (b.elem, b.direct, b.bytes) {
    (Elem::B, true, _) => "Ljava/nio/DirectByteBuffer;",
    (Elem::B, false, _) | (_, _, false) => b.elem.info().heap,
    _ => b.elem.info().view,
});

impl Buffer {
    fn over(elem: Elem, mem: EvalValue, cap: usize) -> Self {
        Self {
            elem,
            mem,
            bytes: elem == Elem::B,
            off: 0,
            pos: 0,
            limit: cap,
            cap,
            mark: None,
            // An array of a wider type is in the native order; a ByteBuffer starts big-endian.
            little: elem != Elem::B,
            direct: false,
            read_only: false,
            has_backing_array: true,
        }
    }

    fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.pos)
    }

    /// Elements of `mem` per element.
    fn stride(&self) -> usize {
        if self.bytes { self.elem.info().size } else { 1 }
    }

    /// The window `from .. from + len` of this one, as a buffer of its own.
    fn window(&self, from: usize, len: usize) -> Self {
        Self {
            off: self.off + from * self.stride(),
            pos: 0,
            limit: len,
            cap: len,
            mark: None,
            // A new ByteBuffer is big-endian whatever this one is set to.
            little: self.little && self.elem != Elem::B,
            ..self.clone()
        }
    }
}

fn buffer(h: &NativeHandle) -> EvalResult<Buffer> {
    with::<Buffer, _>(h, |b| b.clone())
}

fn update<R>(h: &NativeHandle, f: impl FnOnce(&mut Buffer) -> R) -> EvalResult<R> {
    with::<Buffer, _>(h, f)
}

fn this(id: ObjId) -> Handled {
    Ok(Some(EvalValue::Ref(id)))
}

impl Evaluator<'_, '_> {
    fn new_buffer(&mut self, b: Buffer) -> EvalResult<EvalValue> {
        self.alloc_native(make_native(b))
    }

    /// A `ByteBuffer` holding `bytes`.
    pub(crate) fn new_byte_buffer(&mut self, bytes: &[u8], direct: bool) -> EvalResult<EvalValue> {
        let mem = self.new_bytes(bytes)?;
        self.new_buffer(Buffer {
            direct,
            ..Buffer::over(Elem::B, mem, bytes.len())
        })
    }

    /// A direct `ByteBuffer` backed by external memory (native `NewDirectByteBuffer` or
    /// `FileChannel.map`), which exposes `hasArray() == false` and throws `UOE` from `array()`.
    pub(crate) fn new_external_direct_buffer(&mut self, bytes: &[u8]) -> EvalResult<EvalValue> {
        let mem = self.new_bytes(bytes)?;
        self.new_buffer(Buffer {
            direct: true,
            has_backing_array: false,
            ..Buffer::over(Elem::B, mem, bytes.len())
        })
    }

    /// Returns `(backing_array, full_array_len, byte_off, byte_len, read_only)` if `id` is a
    /// direct `Buffer` backed by a byte array (including slices, duplicates, and typed views).
    pub(crate) fn direct_buffer_info(
        &self,
        id: ObjId,
    ) -> Option<(ObjId, usize, usize, usize, bool)> {
        let h = self.native_handle(id)?;
        let (mem, off, len, read_only) = with::<Buffer, _>(&h, |b| {
            if b.direct && b.bytes {
                Some((
                    b.mem.clone(),
                    b.off,
                    b.cap.saturating_mul(b.stride()),
                    b.read_only,
                ))
            } else {
                None
            }
        })
        .ok()??;
        let EvalValue::Ref(arr_id) = mem else {
            return None;
        };
        let full_len = match self.heap.get(arr_id)? {
            crate::value::Obj::Array(a) => match &a.data {
                ArrData::B(v) => v.len(),
                _ => return None,
            },
            _ => return None,
        };
        Some((arr_id, full_len, off, len, read_only))
    }

    /// Creates (or returns canonical full-range) `DirectByteBuffer` aliasing a registered region.
    pub(crate) fn new_region_direct_buffer(
        &mut self,
        region_id: u32,
        off: usize,
        len: usize,
        read_only: bool,
    ) -> EvalResult<EvalValue> {
        let (backing_array, entry_len, is_native, cached_buf) = {
            let Some(sb) = self.sandbox.as_ref() else {
                return refuse(Reason::Unmodelled, "region direct buffer without sandbox");
            };
            let Some(entry) = sb.regions.get(region_id) else {
                return refuse(Reason::Unmodelled, "unknown bridge region");
            };
            (
                entry.backing_array,
                entry.len,
                entry.owner == crate::region::RegionOwner::Native,
                sb.regions.lookup_native_buf(region_id),
            )
        };
        if off.checked_add(len).is_none_or(|end| end > entry_len) {
            return refuse(Reason::Unmodelled, "bridge region slice out of bounds");
        }
        let is_canonical = off == 0 && len == entry_len && !read_only && is_native;
        if is_canonical {
            if let Some(buf_id) = cached_buf {
                if self.heap.get(buf_id).is_some() {
                    return Ok(EvalValue::Ref(buf_id));
                }
            }
        }
        let val = self.new_buffer(Buffer {
            off,
            pos: 0,
            limit: len,
            cap: len,
            direct: true,
            read_only,
            has_backing_array: false,
            ..Buffer::over(Elem::B, EvalValue::Ref(backing_array), len)
        })?;
        if is_canonical {
            if let (EvalValue::Ref(buf_id), Some(sb)) = (&val, self.sandbox.as_mut()) {
                sb.regions.set_native_buf(region_id, *buf_id);
            }
        }
        Ok(val)
    }

    /// A read-only `CharBuffer` of `units`, as `CharsetDecoder.decode` returns.
    pub(crate) fn new_char_buffer(&mut self, units: Vec<u16>) -> EvalResult<EvalValue> {
        let cap = units.len();
        self.charge(cap as u64)?;
        let mem = self.heap.array("[C", ArrData::C(units))?;
        self.new_buffer(Buffer::over(Elem::C, mem, cap))
    }

    /// The bytes between position and limit of `ByteBuffer` `v`; `None` when `v` is no buffer
    /// of this model.
    pub(crate) fn buffer_bytes(&mut self, v: &EvalValue) -> EvalResult<Option<Vec<u8>>> {
        let Some(h) = self.native_of::<Buffer>(v) else {
            return Ok(None);
        };
        let b = buffer(&h)?;
        self.charge((b.remaining() as u64).div_ceil(256))?;
        self.load_bytes(&b, b.pos, b.remaining()).map(Some)
    }

    /// Takes the remaining bytes of `ByteBuffer` `v`, moving its position to its limit.
    pub(crate) fn buffer_drain(&mut self, v: &EvalValue) -> EvalResult<Vec<u8>> {
        self.object_id(v)?;
        let Some(bytes) = self.buffer_bytes(v)? else {
            return refuse(Reason::Unmodelled, "expected ByteBuffer");
        };
        if let Some(h) = self.native_of::<Buffer>(v) {
            update(&h, |b| b.pos = b.limit)?;
        }
        Ok(bytes)
    }

    /// How many bytes `ByteBuffer` `v` can still take; a read-only one throws.
    pub(crate) fn buffer_room(&mut self, v: &EvalValue) -> EvalResult<usize> {
        self.object_id(v)?;
        let Some(h) = self.native_of::<Buffer>(v) else {
            return refuse(Reason::Unmodelled, "expected ByteBuffer");
        };
        let b = buffer(&h)?;
        if b.read_only {
            return self.throw_java(READ_ONLY, None);
        }
        Ok(b.remaining())
    }

    /// `v.put(bytes)`; the caller checked the room.
    pub(crate) fn buffer_fill(&mut self, v: &EvalValue, bytes: &[u8]) -> EvalResult<()> {
        let Some(h) = self.native_of::<Buffer>(v) else {
            return refuse(Reason::Unmodelled, "expected ByteBuffer");
        };
        let b = buffer(&h)?;
        self.store_bytes(&b.mem, b.off + b.pos, bytes)?;
        update(&h, |b| b.pos += bytes.len())
    }

    /// The remaining text of `CharBuffer` `id`.
    pub(crate) fn char_buffer_text(&self, id: ObjId) -> Option<std::rc::Rc<[u16]>> {
        let b = buffer(&self.native_handle(id)?).ok()?;
        if b.elem != Elem::C {
            return None;
        }
        (b.pos..b.limit)
            .map(|i| self.load(&b, i).ok().map(|unit| unit as u16))
            .collect()
    }

    fn load_bytes(&self, b: &Buffer, from: usize, n: usize) -> EvalResult<Vec<u8>> {
        let start = b.off + from;
        match self.heap.array_of(&b.mem)?.map(|a| &a.data) {
            Some(ArrData::B(v)) => match v.get(start..start + n) {
                Some(s) => Ok(s.iter().map(|&x| x as u8).collect()),
                None => Err(lost_state()),
            },
            _ => Err(lost_state()),
        }
    }

    /// The `size` bytes at byte `at` of a `byte[]` as a number.
    fn load_wide(&self, mem: &EvalValue, at: usize, size: usize, little: bool) -> EvalResult<u64> {
        let Some(ArrData::B(v)) = self.heap.array_of(mem)?.map(|a| &a.data) else {
            return Err(lost_state());
        };
        let bytes = v.get(at..at + size).ok_or_else(lost_state)?;
        let join = |acc: u64, &x: &i8| acc << 8 | u64::from(x as u8);
        Ok(if little {
            bytes.iter().rev().fold(0, join)
        } else {
            bytes.iter().fold(0, join)
        })
    }

    fn store_wide(
        &mut self,
        mem: &EvalValue,
        at: usize,
        size: usize,
        little: bool,
        bits: u64,
    ) -> EvalResult<()> {
        {
            let ArrData::B(v) = &mut self.heap.array_mut_with_exact_region(mem)?.data else {
                return Err(lost_state());
            };
            let slots = v.get_mut(at..at + size).ok_or_else(lost_state)?;
            for (i, slot) in slots.iter_mut().enumerate() {
                let byte = if little { i } else { size - 1 - i };
                *slot = (bits >> (8 * byte)) as i8;
            }
        }
        self.mark_region_dirty_range(mem, at, size);
        Ok(())
    }

    fn load(&self, b: &Buffer, i: usize) -> EvalResult<u64> {
        if b.bytes {
            let size = b.elem.info().size;
            return self.load_wide(&b.mem, b.off + i * size, size, b.little);
        }
        let at = b.off + i;
        let data = self.heap.array_of(&b.mem)?.map(|a| &a.data);
        match data {
            Some(ArrData::C(v)) => v.get(at).map(|&x| u64::from(x)),
            Some(ArrData::S(v)) => v.get(at).map(|&x| x as u64),
            Some(ArrData::I(v)) => v.get(at).map(|&x| x as u64),
            Some(ArrData::J(v)) => v.get(at).map(|&x| x as u64),
            Some(ArrData::F(v)) => v.get(at).map(|&x| u64::from(x)),
            Some(ArrData::D(v)) => v.get(at).copied(),
            _ => None,
        }
        .ok_or_else(lost_state)
    }

    fn store(&mut self, b: &Buffer, i: usize, bits: u64) -> EvalResult<()> {
        fn set<T>(v: &mut [T], at: usize, x: T) -> Option<()> {
            *v.get_mut(at)? = x;
            Some(())
        }
        if b.bytes {
            let size = b.elem.info().size;
            return self.store_wide(&b.mem, b.off + i * size, size, b.little, bits);
        }
        let at = b.off + i;
        match &mut self.heap.array_mut(&b.mem)?.data {
            ArrData::C(v) => set(v, at, bits as u16),
            ArrData::S(v) => set(v, at, bits as i16),
            ArrData::I(v) => set(v, at, bits as i32),
            ArrData::J(v) => set(v, at, bits as i64),
            ArrData::F(v) => set(v, at, bits as u32),
            ArrData::D(v) => set(v, at, bits),
            _ => None,
        }
        .ok_or_else(lost_state)
    }

    /// Index argument `i`, which must leave `width` elements below the limit.
    fn buffer_index(&mut self, b: &Buffer, i: i32, width: usize) -> EvalResult<usize> {
        match usize::try_from(i) {
            Ok(at) if at.checked_add(width).is_some_and(|end| end <= b.limit) => Ok(at),
            _ => {
                let nb = if width == 1 {
                    String::new()
                } else {
                    format!(", nb={width}")
                };
                let message = format!("index={i} out of bounds (limit={}{nb})", b.limit);
                self.throw_java(IOOBE, Some(&message))
            }
        }
    }

    fn buffer_writable(&mut self, b: &Buffer) -> EvalResult<()> {
        if b.read_only {
            return self.throw_java(READ_ONLY, None);
        }
        Ok(())
    }

    /// Checks the `off, len` arguments at `args[i..]` against an array of `total` elements,
    /// which is taken whole without them.
    fn buffer_range(
        &mut self,
        args: &[EvalValue],
        i: usize,
        total: usize,
    ) -> EvalResult<std::ops::Range<usize>> {
        if args.len() <= i {
            return Ok(0..total);
        }
        match range(int(args, i)?, int(args, i + 1)?, total) {
            Some(r) => Ok(r),
            None => self.throw_java(IOOBE, None),
        }
    }
}

// ---------------------------------------------------------------------------
// Creation
// ---------------------------------------------------------------------------

fn elem_of_class(class: &str) -> EvalResult<Elem> {
    match ELEMS.iter().find(|e| e.class == class) {
        Some(e) => Ok(e.elem),
        None => refuse(Reason::Unmodelled, "buffer class"),
    }
}

fn allocate(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let n = int(args, 0)?;
    let Ok(cap) = usize::try_from(n) else {
        return ev.throw_java(IAE, Some(&format!("capacity < 0: ({n} < 0)")));
    };
    if cap > crate::jdk::MAX_SIZE_ARG {
        return refuse(Reason::Size, "buffer capacity");
    }
    ev.charge(cap as u64)?;
    let elem = elem_of_class(class)?;
    let direct = name == "allocateDirect";
    let data = match elem {
        Elem::B if direct => ArrData::B(vec![0; cap + 7]),
        Elem::B => ArrData::B(vec![0; cap]),
        Elem::C => ArrData::C(vec![0; cap]),
        Elem::S => ArrData::S(vec![0; cap]),
        Elem::I => ArrData::I(vec![0; cap]),
        Elem::J => ArrData::J(vec![0; cap]),
        Elem::F => ArrData::F(vec![0; cap]),
        Elem::D => ArrData::D(vec![0; cap]),
    };
    let mem = ev.heap.array(&format!("[{}", elem.info().prim), data)?;
    ev.new_buffer(Buffer {
        off: if direct { DIRECT_OFFSET } else { 0 },
        direct,
        ..Buffer::over(elem, mem, cap)
    })
    .map(Some)
}

/// `wrap(array)` and `wrap(array, offset, length)`: the capacity is the whole array's.
fn wrap(ev: &mut Evaluator<'_, '_>, class: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let mem = arg(args, 0);
    let cap = ev.array_len(&mem)?;
    let window = ev.buffer_range(args, 1, cap)?;
    ev.new_buffer(Buffer {
        pos: window.start,
        limit: window.end,
        ..Buffer::over(elem_of_class(class)?, mem, cap)
    })
    .map(Some)
}

/// `CharBuffer.wrap(CharSequence)`: a read-only view of the text.
fn wrap_text(ev: &mut Evaluator<'_, '_>, _: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let text = arg(args, 0);
    ev.object_id(&text)?;
    let units = ev.display(&text)?;
    let cap = units.len();
    let (start, end) = match args.get(1) {
        None => (0, cap),
        Some(_) => match (
            usize::try_from(int(args, 1)?),
            usize::try_from(int(args, 2)?),
        ) {
            (Ok(s), Ok(e)) if s <= e && e <= cap => (s, e),
            _ => return ev.throw_java(IOOBE, None),
        },
    };
    let mem = ev.heap.array("[C", ArrData::C(units))?;
    ev.new_buffer(Buffer {
        pos: start,
        limit: end,
        read_only: true,
        ..Buffer::over(Elem::C, mem, cap)
    })
    .map(Some)
}

// ---------------------------------------------------------------------------
// Buffer: position, limit, mark
// ---------------------------------------------------------------------------

fn query(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    match name {
        "capacity" => ret_int(b.cap as i32),
        "position" => ret_int(b.pos as i32),
        "limit" => ret_int(b.limit as i32),
        "remaining" | "length" => ret_int(b.remaining() as i32),
        "hasRemaining" => ret_bool(b.remaining() > 0),
        "isEmpty" => ret_bool(b.remaining() == 0),
        "isReadOnly" => ret_bool(b.read_only),
        "isDirect" => ret_bool(b.direct),
        "hasArray" => {
            ret_bool(!b.read_only && b.has_backing_array && (!b.bytes || b.elem == Elem::B))
        }
        "order" => ev.byte_order_singleton(b.little).map(Some),
        "arrayOffset" | "array" => {
            if !b.has_backing_array || (b.bytes && b.elem != Elem::B) {
                return ev.throw_java(UOE, None);
            }
            ev.buffer_writable(&b)?;
            if name == "array" {
                Ok(Some(b.mem))
            } else {
                ret_int(b.off as i32)
            }
        }
        _ => refuse(Reason::Unmodelled, "Buffer member"),
    }
}

fn reposition(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    match name {
        "position" | "limit" => {
            let n = int(args, 1)?;
            let (what, above, bound) = if name == "position" {
                ("newPosition", "limit", b.limit)
            } else {
                ("newLimit", "capacity", b.cap)
            };
            let at = match usize::try_from(n) {
                Err(_) => return ev.throw_java(IAE, Some(&format!("{what} < 0: ({n} < 0)"))),
                Ok(at) if at > bound => {
                    let message = format!("{what} > {above}: ({at} > {bound})");
                    return ev.throw_java(IAE, Some(&message));
                }
                Ok(at) => at,
            };
            update(h, |b| {
                if name == "position" {
                    b.pos = at;
                } else {
                    b.limit = at;
                    b.pos = b.pos.min(at);
                }
                b.mark = b.mark.filter(|&m| m <= at);
            })?;
        }
        "mark" => update(h, |b| b.mark = Some(b.pos))?,
        "reset" => match b.mark {
            Some(m) => update(h, |b| b.pos = m)?,
            None => return ev.throw_java("Ljava/nio/InvalidMarkException;", None),
        },
        _ => update(h, |b| {
            match name {
                "flip" => b.limit = b.pos,
                "clear" => b.limit = b.cap,
                _ => {}
            }
            b.pos = 0;
            b.mark = None;
        })?,
    }
    this(id)
}

fn set_order(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    // `null` is any order but BIG_ENDIAN.
    let little = match ev.native_of::<ByteOrderObj>(&arg(args, 1)) {
        Some(order) => with::<ByteOrderObj, _>(&order, |o| o.little_endian)?,
        None => true,
    };
    update(h, |b| b.little = little)?;
    this(id)
}

// ---------------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------------

fn view(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    let new = match name {
        "slice" if desc.starts_with("(II)") => match range(int(args, 1)?, int(args, 2)?, b.limit) {
            Some(r) => b.window(r.start, r.len()),
            None => return ev.throw_java(IOOBE, None),
        },
        "slice" => b.window(b.pos, b.remaining()),
        "duplicate" | "asReadOnlyBuffer" => Buffer {
            little: b.little && b.elem != Elem::B,
            read_only: b.read_only || name == "asReadOnlyBuffer",
            ..b
        },
        // asIntBuffer and the like, in the order this buffer has now.
        _ => {
            let Some(elem) = Elem::named_in(name) else {
                return refuse(Reason::Unmodelled, "buffer view");
            };
            let cap = b.remaining() / elem.info().size;
            Buffer {
                elem,
                little: b.little,
                ..b.window(b.pos, cap)
            }
        }
    };
    ev.new_buffer(new).map(Some)
}

// ---------------------------------------------------------------------------
// get and put
// ---------------------------------------------------------------------------

/// `get()`, `get(int)`, and `getInt()`, `getInt(int)`, ... of a `ByteBuffer`.
fn get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    let elem = Elem::named_in(name).unwrap_or(b.elem);
    let width = if name == "get" { 1 } else { elem.info().size };
    let at = if args.len() > 1 {
        ev.buffer_index(&b, int(args, 1)?, width)?
    } else {
        if b.remaining() < width {
            return ev.throw_java(UNDERFLOW, None);
        }
        update(h, |b| b.pos += width)?;
        b.pos
    };
    let bits = if name == "get" {
        ev.load(&b, at)?
    } else {
        ev.load_wide(&b.mem, b.off + at, width, b.little)?
    };
    Ok(Some(elem.value(bits)))
}

/// `put(x)`, `put(int, x)`, and `putInt(x)`, `putInt(int, x)`, ... of a `ByteBuffer`.
fn put(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    ev.buffer_writable(&b)?;
    let elem = Elem::named_in(name).unwrap_or(b.elem);
    let plain = matches!(name, "put" | "append");
    let width = if plain { 1 } else { elem.info().size };
    let indexed = args.len() > 2;
    let bits = Elem::bits(&arg(args, if indexed { 2 } else { 1 }))?;
    let at = if indexed {
        ev.buffer_index(&b, int(args, 1)?, width)?
    } else {
        if b.remaining() < width {
            return ev.throw_java(OVERFLOW, None);
        }
        update(h, |b| b.pos += width)?;
        b.pos
    };
    if plain {
        ev.store(&b, at, bits)?;
    } else {
        ev.store_wide(&b.mem, b.off + at, width, b.little, bits)?;
    }
    this(id)
}

/// The bulk transfers with an array: `get(array)`, `get(array, off, len)`,
/// `get(index, array)`, `get(index, array, off, len)`, and the same of `put`.
fn bulk(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    let absolute = desc.starts_with("(I");
    let first = if absolute { 2 } else { 1 };
    let array = arg(args, first);
    let total = ev.array_len(&array)?;
    let r = ev.buffer_range(args, first + 1, total)?;
    if name == "put" {
        ev.buffer_writable(&b)?;
    }
    let at = if absolute {
        match range(int(args, 1)?, r.len() as i32, b.limit) {
            Some(at) => at.start,
            None => return ev.throw_java(IOOBE, None),
        }
    } else {
        if r.len() > b.remaining() {
            let class = if name == "put" { OVERFLOW } else { UNDERFLOW };
            return ev.throw_java(class, None);
        }
        update(h, |b| b.pos += r.len())?;
        b.pos
    };
    ev.charge(r.len() as u64)?;
    let other = Buffer {
        off: r.start,
        ..Buffer::over(b.elem, array, total)
    };
    if name == "put" {
        copy(ev, &other, 0, &b, at, r.len())?;
    } else {
        copy(ev, &b, at, &other, 0, r.len())?;
    }
    this(id)
}

/// Copies `n` elements between two buffers that may share memory.
fn copy(
    ev: &mut Evaluator<'_, '_>,
    src: &Buffer,
    from: usize,
    dst: &Buffer,
    to: usize,
    n: usize,
) -> EvalResult<()> {
    if src.elem == Elem::B {
        let bytes = ev.load_bytes(src, from, n)?;
        return ev.store_bytes(&dst.mem, dst.off + to, &bytes);
    }
    let mut elements = Vec::with_capacity(n);
    for i in 0..n {
        elements.push(ev.load(src, from + i)?);
    }
    for (i, bits) in elements.into_iter().enumerate() {
        ev.store(dst, to + i, bits)?;
    }
    Ok(())
}

/// `put(buffer)` and `put(index, buffer, offset, length)`.
fn put_buffer(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    let absolute = desc.starts_with("(I");
    let source = arg(args, if absolute { 2 } else { 1 });
    if source == EvalValue::Ref(id) && !absolute {
        return ev.throw_java(IAE, Some("The source buffer is this buffer"));
    }
    ev.object_id(&source)?;
    let Some(sh) = ev.native_of::<Buffer>(&source) else {
        return refuse(Reason::Unmodelled, "put of an unknown buffer");
    };
    let src = buffer(&sh)?;
    if !absolute {
        ev.buffer_writable(&b)?;
        let n = src.remaining();
        if n > b.remaining() {
            return ev.throw_java(OVERFLOW, None);
        }
        ev.charge(n as u64)?;
        copy(ev, &src, src.pos, &b, b.pos, n)?;
        update(&sh, |s| s.pos += n)?;
        update(h, |b| b.pos += n)?;
        return this(id);
    }
    let n = int(args, 4)?;
    let (Some(to), Some(from)) = (
        range(int(args, 1)?, n, b.limit),
        range(int(args, 3)?, n, src.limit),
    ) else {
        return ev.throw_java(IOOBE, None);
    };
    ev.buffer_writable(&b)?;
    ev.charge(to.len() as u64)?;
    copy(ev, &src, from.start, &b, to.start, to.len())?;
    this(id)
}

fn compact(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    let b = buffer(h)?;
    ev.charge(1 + b.remaining() as u64)?;
    ev.buffer_writable(&b)?;
    copy(ev, &b, b.pos, &b, 0, b.remaining())?;
    update(h, |b| {
        b.pos = b.remaining();
        b.limit = b.cap;
        b.mark = None;
    })?;
    this(id)
}

// ---------------------------------------------------------------------------
// Comparison and text
// ---------------------------------------------------------------------------

/// The remaining elements of a buffer.
fn elements(ev: &mut Evaluator<'_, '_>, b: &Buffer) -> EvalResult<Vec<u64>> {
    ev.charge(b.remaining() as u64)?;
    (b.pos..b.limit).map(|i| ev.load(b, i)).collect()
}

fn compare(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    if name == "hashCode" {
        let hash = elements(ev, &b)?.iter().rev().fold(1i32, |hash, &bits| {
            hash.wrapping_mul(31).wrapping_add(b.elem.hash_term(bits))
        });
        return ret_int(hash);
    }
    let other = arg(args, 1);
    let peer = match ev.native_of::<Buffer>(&other) {
        Some(o) => Some(buffer(&o)?).filter(|o| o.elem == b.elem),
        None => None,
    };
    let Some(peer) = peer else {
        return match name {
            "equals" => ret_bool(false),
            _ if other.is_null() => ev.throw_java(NPE, None),
            _ => ev.throw_java("Ljava/lang/ClassCastException;", None),
        };
    };
    let (x, y) = (elements(ev, &b)?, elements(ev, &peer)?);
    let differ = x
        .iter()
        .zip(&y)
        .position(|(&p, &q)| b.elem.compare(p, q) != 0);
    let len = x.len() as i32 - y.len() as i32;
    match name {
        "equals" => ret_bool(len == 0 && differ.is_none()),
        "mismatch" => ret_int(match differ {
            Some(i) => i as i32,
            None if len == 0 => -1,
            None => x.len().min(y.len()) as i32,
        }),
        _ => ret_int(match differ.and_then(|i| Some((x.get(i)?, y.get(i)?))) {
            Some((&p, &q)) => b.elem.compare(p, q),
            None => len,
        }),
    }
}

fn to_string(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    if b.elem == Elem::C {
        let units = elements(ev, &b)?.into_iter().map(|u| u as u16).collect();
        return ev.new_units(units).map(Some);
    }
    let class = super::NativeObject::class_desc(&b);
    let class = crate::android_sandbox::descriptor_to_binary_name(class).unwrap_or_default();
    ev.alloc_str(&format!(
        "{class}[pos={} lim={} cap={}]",
        b.pos, b.limit, b.cap
    ))
    .map(Some)
}

/// `CharBuffer` as a `CharSequence`.
fn char_sequence(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    if name == "charAt" {
        let at = match usize::try_from(int(args, 1)?) {
            Ok(i) if i < b.remaining() => b.pos + i,
            _ => return ev.throw_java(IOOBE, None),
        };
        return Ok(Some(b.elem.value(ev.load(&b, at)?)));
    }
    match (
        usize::try_from(int(args, 1)?),
        usize::try_from(int(args, 2)?),
    ) {
        (Ok(start), Ok(end)) if start <= end && end <= b.remaining() => {
            let new = Buffer {
                pos: b.pos + start,
                limit: b.pos + end,
                mark: None,
                ..b
            };
            ev.new_buffer(new).map(Some)
        }
        _ => ev.throw_java(IOOBE, None),
    }
}

/// `CharBuffer.put(String)`, `put(String, start, end)` and `append(CharSequence...)`.
fn put_text(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let text = arg(args, 1);
    if name == "put" {
        ev.object_id(&text)?;
    }
    // append writes `null` as text.
    let units = ev.display(&text)?;
    let r = match args.get(2) {
        None => 0..units.len(),
        Some(_) => match (
            usize::try_from(int(args, 2)?),
            usize::try_from(int(args, 3)?),
        ) {
            (Ok(s), Ok(e)) if s <= e && e <= units.len() => s..e,
            _ => return ev.throw_java(IOOBE, None),
        },
    };
    let b = buffer(h)?;
    ev.buffer_writable(&b)?;
    if r.len() > b.remaining() {
        return ev.throw_java(OVERFLOW, None);
    }
    for (i, &unit) in units.get(r.clone()).unwrap_or(&[]).iter().enumerate() {
        ev.store(&b, b.pos + i, u64::from(unit))?;
    }
    update(h, |b| b.pos += r.len())?;
    this(id)
}

// ---------------------------------------------------------------------------
// Class definitions
// ---------------------------------------------------------------------------

/// Members of every typed buffer: `@` stands for its class and `#` for its element type.
const TYPED: &[(&str, &str, InstanceMethodFn)] = &[
    ("get", "()#", get),
    ("get", "(I)#", get),
    ("get", "([#)@", bulk),
    ("get", "([#II)@", bulk),
    ("get", "(I[#)@", bulk),
    ("get", "(I[#II)@", bulk),
    ("put", "(#)@", put),
    ("put", "(I#)@", put),
    ("put", "([#)@", bulk),
    ("put", "([#II)@", bulk),
    ("put", "(I[#)@", bulk),
    ("put", "(I[#II)@", bulk),
    ("put", "(@)@", put_buffer),
    ("put", "(I@II)@", put_buffer),
    ("slice", "()@", view),
    ("slice", "(II)@", view),
    ("duplicate", "()@", view),
    ("asReadOnlyBuffer", "()@", view),
    ("compact", "()@", compact),
    ("order", ORDER, query),
    ("array", "()[#", query),
    ("position", "(I)@", reposition),
    ("limit", "(I)@", reposition),
    ("mark", "()@", reposition),
    ("reset", "()@", reposition),
    ("clear", "()@", reposition),
    ("flip", "()@", reposition),
    ("rewind", "()@", reposition),
    ("compareTo", "(@)I", compare),
    ("mismatch", "(@)I", compare),
];

/// Members of `ByteBuffer` for each wider element type `#`, whose name `%` is and whose buffer
/// class `@` is.
const WIDE: &[(&str, &str, InstanceMethodFn)] = &[
    ("get%", "()#", get),
    ("get%", "(I)#", get),
    ("put%", "(#)Ljava/nio/ByteBuffer;", put),
    ("put%", "(I#)Ljava/nio/ByteBuffer;", put),
    ("as%Buffer", "()@", view),
];

fn members(
    of: &ElemInfo,
    rows: &[(&str, &str, InstanceMethodFn)],
) -> impl Iterator<Item = InstanceMethodDef> {
    rows.iter().map(|(name, desc, handler)| InstanceMethodDef {
        name: String::leak(name.replace('%', of.name)),
        desc: String::leak(desc.replace('@', of.class).replace('#', of.prim)),
        handler: *handler,
    })
}

/// A class that only narrows the type of another's objects.
fn subclass(desc: &'static str, superclass: &'static str) -> ClassDef {
    ClassDef {
        desc,
        superclass: Some(superclass),
        interfaces: &[],
        constructible: false,
        static_fields: &[],
        instance_fields: &[],
        ctors: &[],
        static_methods: &[],
        instance_methods: &[],
    }
}

/// The classes of the seven element types, which differ only in the types their members name.
pub fn typed_classes() -> &'static [ClassDef] {
    static CLASSES: OnceLock<Vec<ClassDef>> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let mut all = Vec::new();
        for e in &ELEMS {
            let fill = |t: &str| &*String::leak(t.replace('@', e.class).replace('#', e.prim));
            let mut methods: Vec<_> = members(e, TYPED).collect();
            let mut statics = vec![
                ("allocate", "(I)@", allocate as super::StaticMethodFn),
                ("wrap", "([#)@", wrap),
                ("wrap", "([#II)@", wrap),
            ];
            let mut interfaces: &[&str] = &["Ljava/lang/Comparable;"];
            match e.elem {
                Elem::B => {
                    statics.push(("allocateDirect", "(I)@", allocate));
                    methods.extend(
                        ELEMS
                            .iter()
                            .filter(|wide| wide.elem != Elem::B)
                            .flat_map(|wide| members(wide, WIDE)),
                    );
                    let order = [("order", "(Ljava/nio/ByteOrder;)@", set_order as _)];
                    methods.extend(members(e, &order));
                }
                Elem::C => {
                    statics.push(("wrap", "(Ljava/lang/CharSequence;)@", wrap_text));
                    statics.push(("wrap", "(Ljava/lang/CharSequence;II)@", wrap_text));
                    interfaces = &[
                        "Ljava/lang/Comparable;",
                        "Ljava/lang/CharSequence;",
                        "Ljava/lang/Appendable;",
                        "Ljava/lang/Readable;",
                    ];
                    methods.extend(members(e, CHARS));
                }
                _ => {}
            }
            all.push(ClassDef {
                interfaces,
                static_methods: Vec::leak(
                    statics
                        .into_iter()
                        .map(|(name, desc, handler)| StaticMethodDef {
                            name,
                            desc: fill(desc),
                            handler,
                        })
                        .collect(),
                ),
                instance_methods: Vec::leak(methods),
                ..subclass(e.class, "Ljava/nio/Buffer;")
            });
            all.push(subclass(e.heap, e.class));
            if e.elem != Elem::B {
                all.push(subclass(e.view, e.class));
            }
        }
        all.push(ClassDef {
            instance_methods: MAPPED_METHODS,
            ..subclass("Ljava/nio/MappedByteBuffer;", "Ljava/nio/ByteBuffer;")
        });
        all.push(subclass(
            "Ljava/nio/DirectByteBuffer;",
            "Ljava/nio/MappedByteBuffer;",
        ));
        all
    })
}

fn mapped_force(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = buffer(h)?;
    let sub_range = if desc.starts_with("(II)") {
        let idx = int(args, 1)?;
        let len = int(args, 2)?;
        match range(idx, len, b.cap) {
            Some(r) => Some((b.off + r.start, b.off + r.end)),
            None => return ev.throw_java(IOOBE, None),
        }
    } else {
        None
    };
    if let EvalValue::Ref(arr_id) = b.mem {
        ev.flush_mapped_file_region(arr_id, sub_range)?;
    }
    this(id)
}

fn mapped_load(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _h: &NativeHandle,
    _name: &str,
    _desc: &str,
    _args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    this(id)
}

fn mapped_is_loaded(
    ev: &mut Evaluator<'_, '_>,
    _id: ObjId,
    _h: &NativeHandle,
    _name: &str,
    _desc: &str,
    _args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    ret_bool(true)
}

const MAPPED_METHODS: &[InstanceMethodDef] = &[
    InstanceMethodDef {
        name: "force",
        desc: "()Ljava/nio/MappedByteBuffer;",
        handler: mapped_force,
    },
    InstanceMethodDef {
        name: "force",
        desc: "(II)Ljava/nio/MappedByteBuffer;",
        handler: mapped_force,
    },
    InstanceMethodDef {
        name: "load",
        desc: "()Ljava/nio/MappedByteBuffer;",
        handler: mapped_load,
    },
    InstanceMethodDef {
        name: "isLoaded",
        desc: "()Z",
        handler: mapped_is_loaded,
    },
];

const CHARS: &[(&str, &str, InstanceMethodFn)] = &[
    ("charAt", "(I)C", char_sequence),
    ("subSequence", "(II)@", char_sequence),
    ("subSequence", "(II)Ljava/lang/CharSequence;", char_sequence),
    ("length", "()I", query),
    ("isEmpty", "()Z", query),
    ("put", "(Ljava/lang/String;)@", put_text),
    ("put", "(Ljava/lang/String;II)@", put_text),
    ("append", "(C)@", put),
    ("append", "(C)Ljava/lang/Appendable;", put),
    ("append", "(Ljava/lang/CharSequence;)@", put_text),
    (
        "append",
        "(Ljava/lang/CharSequence;)Ljava/lang/Appendable;",
        put_text,
    ),
    ("append", "(Ljava/lang/CharSequence;II)@", put_text),
    (
        "append",
        "(Ljava/lang/CharSequence;II)Ljava/lang/Appendable;",
        put_text,
    ),
];

class! {
    /// `java.nio.Buffer`: what does not depend on the element type.
    BUFFER = "Ljava/nio/Buffer;" extends "Ljava/lang/Object;" implements [];
    fn "capacity" | "position" | "limit" | "remaining" | "arrayOffset" "()I" => query;
    fn "hasRemaining" | "isReadOnly" | "hasArray" | "isDirect" "()Z" => query;
    fn "array" "()Ljava/lang/Object;" => query;
    fn "position" | "limit" "(I)Ljava/nio/Buffer;" => reposition;
    fn "mark" | "reset" | "clear" | "flip" | "rewind" "()Ljava/nio/Buffer;" => reposition;
    fn "slice" | "duplicate" "()Ljava/nio/Buffer;" => view;
    fn "slice" "(II)Ljava/nio/Buffer;" => view;
    fn "equals" "(Ljava/lang/Object;)Z" => compare;
    fn "hashCode" "()I" => compare;
    fn "compareTo" "(Ljava/lang/Object;)I" => compare;
    fn "toString" "()Ljava/lang/String;" => to_string;
}

/// A `FileChannel.MapMode`.
#[derive(Debug)]
pub struct MapMode(&'static str);

native_object!(MapMode, _m => "Ljava/nio/channels/FileChannel$MapMode;",
    fn to_java_string(&self) -> Option<String> {
        Some(self.0.to_owned())
    }
);

fn map_mode(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    let mode = ["READ_ONLY", "READ_WRITE", "PRIVATE"]
        .into_iter()
        .find(|m| *m == name);
    let key = mode.unwrap_or("READ_ONLY");
    ev.singleton(key, |ev| ev.alloc_native(make_native(MapMode(key))))
}

class! {
    /// `java.nio.channels.FileChannel.MapMode`.
    MAP_MODE = "Ljava/nio/channels/FileChannel$MapMode;" extends "Ljava/lang/Object;" implements [];
    sget "READ_ONLY" "Ljava/nio/channels/FileChannel$MapMode;" => map_mode;
    sget "READ_WRITE" "Ljava/nio/channels/FileChannel$MapMode;" => map_mode;
    sget "PRIVATE" "Ljava/nio/channels/FileChannel$MapMode;" => map_mode;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&BUFFER, &MAP_MODE];
