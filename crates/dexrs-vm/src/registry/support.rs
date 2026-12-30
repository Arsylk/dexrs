//! What the class models share: argument access, array transfer, exceptions and virtual calls
//! back into the evaluated program.

use std::cell::{Ref, RefMut};

use super::{NativeHandle, NativeObject};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, CharsetKind, EvalValue, Obj, ObjId};

pub(crate) const IO_EXCEPTION: &str = "Ljava/io/IOException;";
pub(crate) const NPE: &str = "Ljava/lang/NullPointerException;";
pub(crate) const IOOBE: &str = "Ljava/lang/IndexOutOfBoundsException;";
pub(crate) const IAE: &str = "Ljava/lang/IllegalArgumentException;";
pub(crate) const ISE: &str = "Ljava/lang/IllegalStateException;";

pub(crate) type Handled = EvalResult<Option<EvalValue>>;

pub(crate) fn downcast_ref<T: NativeObject>(h: &NativeHandle) -> Option<Ref<'_, T>> {
    Ref::filter_map(h.borrow(), |o| o.as_any().downcast_ref::<T>()).ok()
}

pub(crate) fn downcast_mut<T: NativeObject>(h: &NativeHandle) -> Option<RefMut<'_, T>> {
    RefMut::filter_map(h.borrow_mut(), |o| o.as_any_mut().downcast_mut::<T>()).ok()
}

/// Runs `f` over the receiver's state. `f` must not call the evaluator, which could reach the
/// same object again.
pub(crate) fn with<T: NativeObject, R>(
    h: &NativeHandle,
    f: impl FnOnce(&mut T) -> R,
) -> EvalResult<R> {
    match downcast_mut::<T>(h) {
        Some(mut state) => Ok(f(&mut state)),
        None => refuse(Reason::Unmodelled, "receiver of another class"),
    }
}

/// Argument `i` (the receiver is argument 0 of an instance member), `null` as [`EvalValue::Null`].
pub(crate) fn arg(args: &[EvalValue], i: usize) -> EvalValue {
    match args.get(i) {
        Some(v) if !v.is_null() => v.clone(),
        _ => EvalValue::Null,
    }
}

/// `int`, `short`, `char`, `byte`, `boolean` or `float` (its bits) argument `i`.
pub(crate) fn int(args: &[EvalValue], i: usize) -> EvalResult<i32> {
    match args.get(i) {
        Some(EvalValue::I32(v)) => Ok(*v),
        Some(EvalValue::Null) => Ok(0),
        Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque int argument"),
        _ => refuse(Reason::Unmodelled, "int argument"),
    }
}

/// `long` or `double` (its bits) argument `i`.
pub(crate) fn long(args: &[EvalValue], i: usize) -> EvalResult<i64> {
    match args.get(i) {
        Some(EvalValue::I64(v)) => Ok(*v),
        Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque long argument"),
        _ => refuse(Reason::Unmodelled, "long argument"),
    }
}

pub(crate) fn void() -> Handled {
    Ok(None)
}

pub(crate) fn ret_int(v: i32) -> Handled {
    Ok(Some(EvalValue::I32(v)))
}

pub(crate) fn ret_bool(v: bool) -> Handled {
    Ok(Some(EvalValue::boolean(v)))
}

/// Whether `[off, off + len)` lies in an array of `total` elements (`Objects.checkFromIndexSize`).
pub(crate) fn range(off: i32, len: i32, total: usize) -> Option<std::ops::Range<usize>> {
    let (off, len) = (usize::try_from(off).ok()?, usize::try_from(len).ok()?);
    (len <= total.checked_sub(off)?).then(|| off..off + len)
}

impl Evaluator<'_, '_> {
    /// Throws a new `class` exception.
    pub(crate) fn throw_java<T>(
        &mut self,
        class: &'static str,
        message: Option<&str>,
    ) -> EvalResult<T> {
        self.throw_runtime(class, message, class)
    }

    /// The registry state behind object `id`.
    pub(crate) fn native_handle(&self, id: ObjId) -> Option<NativeHandle> {
        match self.android_obj_by_id(id)? {
            AndroidObj::Native(h) => Some(std::rc::Rc::clone(h)),
            _ => None,
        }
    }

    /// The state type `T` of `v`, if `v` is an object of a class modelled with it.
    pub(crate) fn native_of<T: NativeObject>(&self, v: &EvalValue) -> Option<NativeHandle> {
        let EvalValue::Ref(id) = v else {
            return None;
        };
        let h = self.native_handle(*id)?;
        let fits = downcast_ref::<T>(&h).is_some();
        fits.then_some(h)
    }

    /// The object `v` refers to; `null` throws, an opaque value refuses.
    pub(crate) fn object_id(&mut self, v: &EvalValue) -> EvalResult<ObjId> {
        match v {
            EvalValue::Ref(id) => Ok(*id),
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "member of an opaque object"),
            v if v.is_null() => self.throw_java(NPE, None),
            _ => refuse(Reason::Unmodelled, "not an object"),
        }
    }

    /// Argument `i`, a `Class`, as its descriptor; `null` throws.
    pub(crate) fn class_descriptor(
        &mut self,
        args: &[EvalValue],
        i: usize,
    ) -> EvalResult<std::rc::Rc<str>> {
        match args.get(i) {
            Some(EvalValue::Class(c)) => Ok(std::rc::Rc::clone(c)),
            Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque Class"),
            Some(v) if v.is_null() => self.throw_java(NPE, None),
            _ => refuse(Reason::Unmodelled, "not a Class"),
        }
    }

    /// Checks that `v` is a class or another object; `null` throws.
    pub(crate) fn object_id_or_class(&mut self, v: &EvalValue) -> EvalResult<()> {
        if !matches!(v, EvalValue::Class(_)) {
            self.object_id(v)?;
        }
        Ok(())
    }

    /// Enters a model that may call another: bounds the native recursion a chain of wrapped
    /// objects would otherwise drive.
    pub(crate) fn nested<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> EvalResult<T>,
    ) -> EvalResult<T> {
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "nested framework calls");
        }
        let saved_tramp = self.allow_trampoline;
        self.allow_trampoline = false;
        self.reflect_depth += 1;
        let out = f(self);
        self.reflect_depth -= 1;
        self.allow_trampoline = saved_tramp;
        out
    }

    /// The virtual call `recv.name(args)` as the program would make it: a program override
    /// first, then the framework model (or helper session) of the receiver's class.
    pub(crate) fn java_call(
        &mut self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Handled {
        self.charge(1)?;
        if !matches!(recv, EvalValue::Class(_)) {
            self.object_id(recv)?;
        }
        let Some(class) = self.heap.runtime_desc(recv) else {
            return refuse(Reason::Unmodelled, "receiver class");
        };
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push(recv.clone());
        full.extend_from_slice(args);
        self.nested(|ev| ev.dispatch_member(&class, name, desc, false, &full))
    }

    /// [`java_call`](Self::java_call) as the last thing a `void` member does. The callee runs on
    /// the scheduler's own stack where it can, so that it may block.
    pub(crate) fn tail_call(
        &mut self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Handled {
        if self.allow_trampoline {
            if let Some(class) = self.heap.runtime_desc(recv) {
                let mut full = vec![recv.clone()];
                full.extend_from_slice(args);
                self.dispatch_member(&class, name, desc, false, &full)?;
                return void();
            }
        }
        self.java_call(recv, name, desc, args)?;
        void()
    }

    /// [`java_call`](Self::java_call) of an `int`, `boolean`, ... member.
    pub(crate) fn java_call_int(
        &mut self,
        recv: &EvalValue,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<i32> {
        match self.java_call(recv, name, desc, args)? {
            Some(EvalValue::I32(v)) => Ok(v),
            Some(EvalValue::Null) => Ok(0),
            Some(EvalValue::Opaque(_)) => refuse(Reason::Opaque, "opaque int result"),
            _ => refuse(Reason::Unmodelled, "int result"),
        }
    }

    /// The length of `byte[]` (or `char[]`) argument `v`; `null` throws.
    pub(crate) fn array_len(&mut self, v: &EvalValue) -> EvalResult<usize> {
        match self.heap.array_of(v)? {
            Some(a) => Ok(a.data.len()),
            None => self.throw_java(NPE, None),
        }
    }

    /// `b[off .. off + len]`, with the exceptions an out-of-range request throws.
    pub(crate) fn bytes_at(&mut self, b: &EvalValue, off: i32, len: i32) -> EvalResult<Vec<u8>> {
        let total = self.array_len(b)?;
        let Some(r) = range(off, len, total) else {
            return self.throw_java(IOOBE, None);
        };
        self.charge(r.len() as u64)?;
        match self.heap.array_of(b)?.map(|a| &a.data) {
            Some(ArrData::B(v)) => Ok(v.get(r).unwrap_or(&[]).iter().map(|&b| b as u8).collect()),
            _ => refuse(Reason::Unmodelled, "expected byte[]"),
        }
    }

    /// All of `byte[]` `b`; `null` throws.
    pub(crate) fn bytes_of(&mut self, b: &EvalValue) -> EvalResult<Vec<u8>> {
        let n = self.array_len(b)?;
        self.bytes_at(b, 0, n as i32)
    }

    /// Records an exact dirty byte range on `mem`'s bridged region (if any).
    pub(crate) fn mark_region_dirty_range(&mut self, mem: &EvalValue, off: usize, len: usize) {
        if len == 0 {
            return;
        }
        if let (EvalValue::Ref(id), Some(sb)) = (mem, self.sandbox.as_mut()) {
            if !sb.regions.is_empty() {
                sb.regions.mark_dirty_range(*id, off, len);
            }
        }
    }

    /// Stores `src` at `b[off ..]`; the caller checked the range.
    pub(crate) fn store_bytes(&mut self, b: &EvalValue, off: usize, src: &[u8]) -> EvalResult<()> {
        self.charge(src.len() as u64)?;
        let written = {
            let ArrData::B(dst) = &mut self.heap.array_mut_with_exact_region(b)?.data else {
                return refuse(Reason::Unmodelled, "expected byte[]");
            };
            let mut n = 0usize;
            for (d, &s) in dst.iter_mut().skip(off).zip(src) {
                *d = s as i8;
                n += 1;
            }
            n
        };
        self.mark_region_dirty_range(b, off, written);
        Ok(())
    }

    /// A fresh `byte[]`.
    pub(crate) fn new_bytes(&mut self, b: &[u8]) -> EvalResult<EvalValue> {
        self.charge(b.len() as u64)?;
        self.heap
            .array("[B", ArrData::B(b.iter().map(|&b| b as i8).collect()))
    }

    /// `c[off .. off + len]` of a `char[]`.
    pub(crate) fn chars_at(&mut self, c: &EvalValue, off: i32, len: i32) -> EvalResult<Vec<u16>> {
        let total = self.array_len(c)?;
        let Some(r) = range(off, len, total) else {
            return self.throw_java(IOOBE, None);
        };
        self.charge(r.len() as u64)?;
        match self.heap.array_of(c)?.map(|a| &a.data) {
            Some(ArrData::C(v)) => Ok(v.get(r).unwrap_or(&[]).to_vec()),
            _ => refuse(Reason::Unmodelled, "expected char[]"),
        }
    }

    /// Stores `src` at `c[off ..]`; the caller checked the range.
    pub(crate) fn store_chars(&mut self, c: &EvalValue, off: usize, src: &[u16]) -> EvalResult<()> {
        self.charge(src.len() as u64)?;
        let ArrData::C(dst) = &mut self.heap.array_mut(c)?.data else {
            return refuse(Reason::Unmodelled, "expected char[]");
        };
        for (d, &s) in dst.iter_mut().skip(off).zip(src) {
            *d = s;
        }
        Ok(())
    }

    /// The code units of non-null `String` `v`.
    pub(crate) fn units_of(&mut self, v: &EvalValue) -> EvalResult<std::rc::Rc<[u16]>> {
        match self.heap.str_of(v)? {
            Some(u) => {
                self.charge(u.len() as u64)?;
                Ok(u)
            }
            None => self.throw_java(NPE, None),
        }
    }

    /// A fresh `String` of `units`.
    pub(crate) fn new_units(&mut self, units: Vec<u16>) -> EvalResult<EvalValue> {
        self.charge(units.len() as u64)?;
        self.heap.string(units)
    }

    /// The charset a `String` name or a `Charset` object denotes. An unknown name throws
    /// `unknown` with the name.
    pub(crate) fn charset_arg(
        &mut self,
        v: &EvalValue,
        unknown: &'static str,
    ) -> EvalResult<CharsetKind> {
        let id = self.object_id(v)?;
        match self.heap.get(id) {
            Some(Obj::Charset(cs)) => Ok(*cs),
            Some(Obj::Str(name)) => {
                let name = std::rc::Rc::clone(name);
                let text = String::from_utf16_lossy(&name);
                if let Some(cs) =
                    crate::jdk::charset::charset_by_name(&name, self.effective_opts().min_sdk)
                {
                    Ok(cs)
                } else if ["utf8", "utf_8"].contains(&text.to_ascii_lowercase().as_str()) {
                    // ICU, which Android asks, ignores the separators of a name.
                    Ok(CharsetKind::Utf8)
                } else {
                    self.throw_java(unknown, Some(&text))
                }
            }
            _ => refuse(Reason::Unmodelled, "charset argument"),
        }
    }
}

/// Decodes as much of `bytes` as is complete, replacing malformed input as Android's decoders
/// do (one U+FFFD per maximal ill-formed subsequence); `end` also decodes a truncated tail.
/// Returns the units and the number of bytes used.
pub(crate) fn decode_chunk(bytes: &[u8], cs: CharsetKind, end: bool) -> (Vec<u16>, usize) {
    match cs {
        CharsetKind::Latin1 => (bytes.iter().map(|&b| u16::from(b)).collect(), bytes.len()),
        CharsetKind::Ascii => (
            bytes
                .iter()
                .map(|&b| if b < 0x80 { u16::from(b) } else { 0xfffd })
                .collect(),
            bytes.len(),
        ),
        CharsetKind::Utf8 => {
            let mut out = Vec::with_capacity(bytes.len());
            let mut used = 0;
            for chunk in bytes.utf8_chunks() {
                out.extend(chunk.valid().encode_utf16());
                used += chunk.valid().len();
                let bad = chunk.invalid();
                if bad.is_empty() {
                    continue;
                }
                let last = used + bad.len() == bytes.len();
                let truncated =
                    last && std::str::from_utf8(bad).is_err_and(|e| e.error_len().is_none());
                if truncated && !end {
                    break;
                }
                out.push(0xfffd);
                used += bad.len();
            }
            (out, used)
        }
        CharsetKind::Utf16 | CharsetKind::Utf16Be | CharsetKind::Utf16Le => {
            let le = cs == CharsetKind::Utf16Le;
            let mut out: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|p| match *p {
                    [a, b] if le => u16::from_le_bytes([a, b]),
                    [a, b] => u16::from_be_bytes([a, b]),
                    _ => 0,
                })
                .collect();
            let mut used = out.len() * 2;
            if end && used < bytes.len() {
                out.push(0xfffd);
                used = bytes.len();
            }
            (out, used)
        }
    }
}

/// Encodes `units`, replacing what `cs` cannot represent with `?` as `String.getBytes` and the
/// writers do. `UTF-16` writes no byte-order mark here; its callers write the one it begins with.
pub(crate) fn encode_units(units: &[u16], cs: CharsetKind) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.len());
    match cs {
        CharsetKind::Latin1 | CharsetKind::Ascii => {
            let max = if cs == CharsetKind::Ascii { 0x7f } else { 0xff };
            for c in char::decode_utf16(units.iter().copied()) {
                out.push(match c {
                    Ok(c) if u32::from(c) <= max => u32::from(c) as u8,
                    _ => b'?',
                });
            }
        }
        CharsetKind::Utf8 => {
            for c in char::decode_utf16(units.iter().copied()) {
                let mut b = [0u8; 4];
                out.extend_from_slice(c.unwrap_or('?').encode_utf8(&mut b).as_bytes());
            }
        }
        CharsetKind::Utf16 | CharsetKind::Utf16Be | CharsetKind::Utf16Le => {
            for u in units {
                out.extend(if cs == CharsetKind::Utf16Le {
                    u.to_le_bytes()
                } else {
                    u.to_be_bytes()
                });
            }
        }
    }
    out
}

/// A refusal for a receiver whose state the model lost.
pub(crate) fn lost_state() -> Refusal {
    Refusal::new(Reason::Unmodelled, "receiver state")
}

impl Evaluator<'_, '_> {
    /// `try { out } catch (class e) { None }` inside a model.
    pub(crate) fn catch_java<T>(
        &mut self,
        out: EvalResult<T>,
        class: &str,
    ) -> EvalResult<Option<T>> {
        let refusal = match out {
            Ok(v) => return Ok(Some(v)),
            Err(r) => r,
        };
        if refusal.reason == Reason::Throws {
            let thrown = self
                .pending_exception
                .and_then(|id| self.heap.exception_info(id))
                .map(|info| info.class.to_string());
            if let Some(thrown) = thrown {
                if self.exception_matches_desc(&thrown, class)? {
                    self.pending_exception = None;
                    return Ok(None);
                }
            }
        }
        Err(refusal)
    }
}
