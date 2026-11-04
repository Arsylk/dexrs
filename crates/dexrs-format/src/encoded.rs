//! `encoded_value`, `encoded_array` and `encoded_annotation`.
//!
//! An encoded value is a header byte, `(value_arg << 5) | value_type`, followed
//! by up to eight bytes of payload or by a nested array or annotation. Every
//! value type of the format (`0x00` to `0x1f`) decodes to one variant of
//! [`EncodedValue`]; the seven codes the format leaves undefined are errors.
//! For the sized types `value_arg` is the payload size minus one. Integers
//! are sign-extended (`byte`, `short`, `int`, `long`) or zero-extended
//! (`char` and every index), and floating-point bit patterns are
//! zero-extended to the right, so a one-byte `float` holds the most
//! significant byte of the IEEE 754 value.
//!
//! Arrays and annotations are lazy: [`EncodedArray`] and [`EncodedAnnotation`]
//! read their element count, and their iterators decode one value at a time.
//! Stepping over an element that is itself an array or an annotation decodes
//! everything inside it, so a structural error anywhere below an element is
//! reported when that element is read. That step is a loop over an explicit
//! stack of at most [`MAX_NESTING`] frames, not a recursion, so the stack it
//! needs does not grow with the input; a value nested more deeply is an
//! error, which bounds the recursion of a consumer that walks values one
//! level per call. Indices are not looked up here; [`Dex::verify`] checks
//! them.

use std::fmt;

use crate::Dex;
use crate::bytes::{off, read_u8, slice, uleb128};
use crate::error::{Error, Result};
use crate::ids::{
    ClassDefItem, FieldIdx, MethodHandleIdx, MethodIdx, Offset, ProtoIdx, StringIdx, TypeIdx,
};

/// `VALUE_BYTE`: a signed one-byte integer.
pub const VALUE_BYTE: u8 = 0x00;
/// `VALUE_SHORT`: a signed two-byte integer, sign-extended.
pub const VALUE_SHORT: u8 = 0x02;
/// `VALUE_CHAR`: an unsigned two-byte integer, zero-extended.
pub const VALUE_CHAR: u8 = 0x03;
/// `VALUE_INT`: a signed four-byte integer, sign-extended.
pub const VALUE_INT: u8 = 0x04;
/// `VALUE_LONG`: a signed eight-byte integer, sign-extended.
pub const VALUE_LONG: u8 = 0x06;
/// `VALUE_FLOAT`: a four-byte bit pattern, zero-extended to the right.
pub const VALUE_FLOAT: u8 = 0x10;
/// `VALUE_DOUBLE`: an eight-byte bit pattern, zero-extended to the right.
pub const VALUE_DOUBLE: u8 = 0x11;
/// `VALUE_METHOD_TYPE`: an index into `proto_ids`.
pub const VALUE_METHOD_TYPE: u8 = 0x15;
/// `VALUE_METHOD_HANDLE`: an index into `method_handles`.
pub const VALUE_METHOD_HANDLE: u8 = 0x16;
/// `VALUE_STRING`: an index into `string_ids`.
pub const VALUE_STRING: u8 = 0x17;
/// `VALUE_TYPE`: an index into `type_ids`.
pub const VALUE_TYPE: u8 = 0x18;
/// `VALUE_FIELD`: an index into `field_ids`.
pub const VALUE_FIELD: u8 = 0x19;
/// `VALUE_METHOD`: an index into `method_ids`.
pub const VALUE_METHOD: u8 = 0x1a;
/// `VALUE_ENUM`: an index into `field_ids` naming an enum constant.
pub const VALUE_ENUM: u8 = 0x1b;
/// `VALUE_ARRAY`: an `encoded_array`.
pub const VALUE_ARRAY: u8 = 0x1c;
/// `VALUE_ANNOTATION`: an `encoded_annotation`.
pub const VALUE_ANNOTATION: u8 = 0x1d;
/// `VALUE_NULL`: the null reference.
pub const VALUE_NULL: u8 = 0x1e;
/// `VALUE_BOOLEAN`: `true` or `false`, held in `value_arg`.
pub const VALUE_BOOLEAN: u8 = 0x1f;

/// How many arrays and annotations may enclose a value the readers decode.
///
/// A value nested more deeply is [`Error::Malformed`] when it is read, and
/// so is an array or annotation enclosed by `MAX_NESTING` of them, even an
/// empty one, because its elements would sit one level deeper. No compiler
/// comes close (they nest two or three levels). The readers step
/// over nested values with a loop, so the bound costs this crate no stack;
/// it exists for consumers, which can walk a value with one call per level
/// and know that `MAX_NESTING` calls is the most they will need.
/// [`Dex::verify`] follows the ART verifier, which accepts any depth: it
/// walks deeper values too and counts their items in
/// [`VerifyStats::deeply_nested_items`](crate::VerifyStats::deeply_nested_items).
pub const MAX_NESTING: u32 = 256;

/// How deep [`Dex::verify`] follows nested values before it gives up with
/// [`Error::Malformed`]. ART has no limit; this one only bounds the memory
/// the walk's frame stack can take (12 bytes a level).
pub(crate) const VERIFY_NESTING: u32 = 1 << 16;

fn malformed(at: usize, what: &'static str) -> Error {
    Error::Malformed { at: off(at), what }
}

/// `value_arg + 1` as a payload size, if it is at most `max` bytes.
#[inline]
fn payload_size(arg: u8, max: u8, at: usize) -> Result<usize> {
    if arg < max {
        Ok(usize::from(arg) + 1)
    } else {
        Err(malformed(at, "encoded_value size too large for its type"))
    }
}

/// The `size` little-endian bytes at `at` as an unsigned number (`size <= 8`).
#[inline]
fn read_le(file: &[u8], at: usize, size: usize) -> Result<u64> {
    let bytes = slice(file, at, size)?;
    Ok(bytes
        .iter()
        .rev()
        .fold(0u64, |acc, &b| (acc << 8) | u64::from(b)))
}

/// Sign-extends the low `size` bytes of `v` (`1 <= size <= 8`).
#[inline]
const fn sign_extend(v: u64, size: usize) -> i64 {
    let shift = 64 - 8 * size as u32;
    ((v << shift) as i64) >> shift
}

/// One `encoded_value`, decoded.
///
/// Index variants carry the raw index; whether it addresses a record is
/// checked by [`Dex::verify`] or by the lookup that uses it. Arrays and
/// annotations borrow the file and decode their contents on iteration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EncodedValue<'a> {
    /// `VALUE_BYTE` (0x00).
    Byte(i8),
    /// `VALUE_SHORT` (0x02).
    Short(i16),
    /// `VALUE_CHAR` (0x03).
    Char(u16),
    /// `VALUE_INT` (0x04).
    Int(i32),
    /// `VALUE_LONG` (0x06).
    Long(i64),
    /// `VALUE_FLOAT` (0x10). The bit pattern is preserved, NaN payloads included.
    Float(f32),
    /// `VALUE_DOUBLE` (0x11). The bit pattern is preserved, NaN payloads included.
    Double(f64),
    /// `VALUE_METHOD_TYPE` (0x15): a prototype used as a `MethodType` constant.
    MethodType(ProtoIdx),
    /// `VALUE_METHOD_HANDLE` (0x16).
    MethodHandle(MethodHandleIdx),
    /// `VALUE_STRING` (0x17).
    String(StringIdx),
    /// `VALUE_TYPE` (0x18): a reflective type.
    Type(TypeIdx),
    /// `VALUE_FIELD` (0x19): a reflective field.
    Field(FieldIdx),
    /// `VALUE_METHOD` (0x1a): a reflective method.
    Method(MethodIdx),
    /// `VALUE_ENUM` (0x1b): the field of an enum constant.
    Enum(FieldIdx),
    /// `VALUE_ARRAY` (0x1c).
    Array(EncodedArray<'a>),
    /// `VALUE_ANNOTATION` (0x1d): a sub-annotation.
    Annotation(EncodedAnnotation<'a>),
    /// `VALUE_NULL` (0x1e).
    Null,
    /// `VALUE_BOOLEAN` (0x1f).
    Boolean(bool),
}

impl<'a> EncodedValue<'a> {
    /// Decodes the value whose header byte is at `at`, returning it with its
    /// encoded length in bytes. A nested array or annotation is decoded in
    /// full to find where it ends.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<(Self, usize)> {
        let start = at.as_usize();
        let (value, end) = decode(file, start, 0)?;
        Ok((value, end - start))
    }

    /// The `value_type` code, one of the `VALUE_*` constants.
    #[must_use]
    pub const fn value_type(&self) -> u8 {
        match self {
            Self::Byte(_) => VALUE_BYTE,
            Self::Short(_) => VALUE_SHORT,
            Self::Char(_) => VALUE_CHAR,
            Self::Int(_) => VALUE_INT,
            Self::Long(_) => VALUE_LONG,
            Self::Float(_) => VALUE_FLOAT,
            Self::Double(_) => VALUE_DOUBLE,
            Self::MethodType(_) => VALUE_METHOD_TYPE,
            Self::MethodHandle(_) => VALUE_METHOD_HANDLE,
            Self::String(_) => VALUE_STRING,
            Self::Type(_) => VALUE_TYPE,
            Self::Field(_) => VALUE_FIELD,
            Self::Method(_) => VALUE_METHOD,
            Self::Enum(_) => VALUE_ENUM,
            Self::Array(_) => VALUE_ARRAY,
            Self::Annotation(_) => VALUE_ANNOTATION,
            Self::Null => VALUE_NULL,
            Self::Boolean(_) => VALUE_BOOLEAN,
        }
    }

    /// Whether this is the value a field holds before it is assigned: zero
    /// of a numeric type (`+0.0` only, by bit pattern), `false` or `null`.
    /// Trailing values of this kind may be left out of `static_values`.
    #[must_use]
    pub fn is_default(&self) -> bool {
        match *self {
            Self::Byte(v) => v == 0,
            Self::Short(v) => v == 0,
            Self::Char(v) => v == 0,
            Self::Int(v) => v == 0,
            Self::Long(v) => v == 0,
            Self::Float(v) => v.to_bits() == 0,
            Self::Double(v) => v.to_bits() == 0,
            Self::Null | Self::Boolean(false) => true,
            _ => false,
        }
    }
}

/// Decodes the value at `pos`, enclosed in `nesting` arrays or annotations,
/// returning it with the position after it.
pub(crate) fn decode(file: &[u8], pos: usize, nesting: u32) -> Result<(EncodedValue<'_>, usize)> {
    let header = read_u8(file, pos)?;
    let value_type = header & 0x1F;
    let arg = header >> 5;
    let data = pos + 1;
    let index = |file: &[u8]| -> Result<(u32, usize)> {
        let size = payload_size(arg, 4, pos)?;
        Ok((read_le(file, data, size)? as u32, data + size))
    };
    let value = match value_type {
        VALUE_BYTE => {
            payload_size(arg, 1, pos)?;
            (EncodedValue::Byte(read_u8(file, data)? as i8), data + 1)
        }
        VALUE_SHORT => {
            let size = payload_size(arg, 2, pos)?;
            let v = sign_extend(read_le(file, data, size)?, size);
            (EncodedValue::Short(v as i16), data + size)
        }
        VALUE_CHAR => {
            let size = payload_size(arg, 2, pos)?;
            (
                EncodedValue::Char(read_le(file, data, size)? as u16),
                data + size,
            )
        }
        VALUE_INT => {
            let size = payload_size(arg, 4, pos)?;
            let v = sign_extend(read_le(file, data, size)?, size);
            (EncodedValue::Int(v as i32), data + size)
        }
        VALUE_LONG => {
            let size = payload_size(arg, 8, pos)?;
            let v = sign_extend(read_le(file, data, size)?, size);
            (EncodedValue::Long(v), data + size)
        }
        VALUE_FLOAT => {
            let size = payload_size(arg, 4, pos)?;
            let bits = (read_le(file, data, size)? as u32) << (8 * (4 - size));
            (EncodedValue::Float(f32::from_bits(bits)), data + size)
        }
        VALUE_DOUBLE => {
            let size = payload_size(arg, 8, pos)?;
            let bits = read_le(file, data, size)? << (8 * (8 - size));
            (EncodedValue::Double(f64::from_bits(bits)), data + size)
        }
        VALUE_METHOD_TYPE => {
            let (v, end) = index(file)?;
            (EncodedValue::MethodType(ProtoIdx(v)), end)
        }
        VALUE_METHOD_HANDLE => {
            let (v, end) = index(file)?;
            (EncodedValue::MethodHandle(MethodHandleIdx(v)), end)
        }
        VALUE_STRING => {
            let (v, end) = index(file)?;
            (EncodedValue::String(StringIdx(v)), end)
        }
        VALUE_TYPE => {
            let (v, end) = index(file)?;
            (EncodedValue::Type(TypeIdx(v)), end)
        }
        VALUE_FIELD => {
            let (v, end) = index(file)?;
            (EncodedValue::Field(FieldIdx(v)), end)
        }
        VALUE_METHOD => {
            let (v, end) = index(file)?;
            (EncodedValue::Method(MethodIdx(v)), end)
        }
        VALUE_ENUM => {
            let (v, end) = index(file)?;
            (EncodedValue::Enum(FieldIdx(v)), end)
        }
        VALUE_ARRAY => {
            zero_arg(arg, pos)?;
            let inner = enclosed(nesting, MAX_NESTING, pos)?;
            let array = EncodedArray::read(file, data, inner)?;
            let end = skip(file, array.first, array.len, false, inner)?;
            (EncodedValue::Array(array), end)
        }
        VALUE_ANNOTATION => {
            zero_arg(arg, pos)?;
            let inner = enclosed(nesting, MAX_NESTING, pos)?;
            let annotation = EncodedAnnotation::read(file, data, inner)?;
            let end = skip(file, annotation.first, annotation.len, true, inner)?;
            (EncodedValue::Annotation(annotation), end)
        }
        VALUE_NULL => {
            zero_arg(arg, pos)?;
            (EncodedValue::Null, data)
        }
        VALUE_BOOLEAN => {
            if arg > 1 {
                return Err(malformed(pos, "encoded_value boolean argument not 0 or 1"));
            }
            (EncodedValue::Boolean(arg == 1), data)
        }
        _ => return Err(malformed(pos, "unknown encoded_value type")),
    };
    Ok(value)
}

#[inline]
fn zero_arg(arg: u8, at: usize) -> Result<()> {
    if arg == 0 {
        Ok(())
    } else {
        Err(malformed(at, "encoded_value argument not zero"))
    }
}

/// The nesting of the elements of a container value found at `nesting`,
/// if a container may sit there under `limit`.
#[inline]
fn enclosed(nesting: u32, limit: u32, at: usize) -> Result<u32> {
    if nesting < limit {
        Ok(nesting + 1)
    } else {
        Err(malformed(at, "encoded_value nested too deeply"))
    }
}

/// Steps over `count` values from `pos` (annotation elements when
/// `elements`), which `nesting` containers enclose, returning the position
/// after them.
fn skip(file: &[u8], pos: usize, count: u32, elements: bool, nesting: u32) -> Result<usize> {
    let mut frames = InlineFrames::new();
    let start = WalkStart {
        pos,
        count,
        elements,
        nesting,
        limit: MAX_NESTING,
    };
    walk(file, start, &mut frames, &mut NoVisit)
}

/// One container a [`walk`] is inside: how many of its values are left and
/// whether they are annotation elements, each preceded by its name.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Frame {
    remaining: u32,
    elements: bool,
}

/// The frame stack of a [`walk`].
pub(crate) trait Frames {
    /// Removes every frame.
    fn clear(&mut self);
    /// Pushes a frame, or returns `false` when there is no room for it.
    fn push(&mut self, frame: Frame) -> bool;
    /// The innermost frame.
    fn last_mut(&mut self) -> Option<&mut Frame>;
    /// Removes the innermost frame.
    fn pop(&mut self);
    /// Number of frames.
    fn len(&self) -> usize;
}

/// Frames on the stack, as many as a walk under [`MAX_NESTING`] can need:
/// one for the starting values and one per container, and the starting
/// values are always inside at least one container.
pub(crate) struct InlineFrames {
    frames: [Frame; MAX_NESTING as usize],
    len: usize,
}

impl InlineFrames {
    pub(crate) const fn new() -> Self {
        Self {
            frames: [Frame {
                remaining: 0,
                elements: false,
            }; MAX_NESTING as usize],
            len: 0,
        }
    }
}

impl Frames for InlineFrames {
    fn clear(&mut self) {
        self.len = 0;
    }

    fn push(&mut self, frame: Frame) -> bool {
        match self.frames.get_mut(self.len) {
            Some(slot) => {
                *slot = frame;
                self.len += 1;
                true
            }
            None => false,
        }
    }

    fn last_mut(&mut self) -> Option<&mut Frame> {
        let last = self.len.checked_sub(1)?;
        self.frames.get_mut(last)
    }

    fn pop(&mut self) {
        self.len = self.len.saturating_sub(1);
    }

    fn len(&self) -> usize {
        self.len
    }
}

impl Frames for Vec<Frame> {
    fn clear(&mut self) {
        Vec::clear(self);
    }

    fn push(&mut self, frame: Frame) -> bool {
        Vec::push(self, frame);
        true
    }

    fn last_mut(&mut self) -> Option<&mut Frame> {
        <[Frame]>::last_mut(self)
    }

    fn pop(&mut self) {
        Vec::pop(self);
    }

    fn len(&self) -> usize {
        Vec::len(self)
    }
}

/// What a [`walk`] reports, in file order. `depth` is the number of
/// containers that enclose the value, `at` its header byte.
pub(crate) trait Visit {
    /// A value that is not an array or an annotation.
    fn scalar(&mut self, _value: &EncodedValue<'_>, _depth: u32, _at: usize) -> Result<()> {
        Ok(())
    }
    /// A `VALUE_ARRAY` of `len` values.
    fn array(&mut self, _len: u32, _depth: u32, _at: usize) -> Result<()> {
        Ok(())
    }
    /// A `VALUE_ANNOTATION` of type `type_idx` with `len` elements.
    fn annotation(&mut self, _type_idx: TypeIdx, _len: u32, _depth: u32, _at: usize) -> Result<()> {
        Ok(())
    }
    /// The name of an annotation element whose value is `depth` deep; `at`
    /// is the name's position.
    fn element(&mut self, _name: StringIdx, _depth: u32, _at: usize) -> Result<()> {
        Ok(())
    }
}

/// A visitor that checks nothing: stepping over values.
struct NoVisit;

impl Visit for NoVisit {}

/// Where a [`walk`] starts: `count` values at `pos`, annotation elements
/// when `elements`, enclosed by `nesting` containers, with containers
/// allowed at depths below `limit`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WalkStart {
    pub(crate) pos: usize,
    pub(crate) count: u32,
    pub(crate) elements: bool,
    pub(crate) nesting: u32,
    pub(crate) limit: u32,
}

/// Decodes the values `start` names and everything nested in them, in file
/// order, reporting each to `visit`, and returns the position after them.
/// The walk is a loop over `frames`, not a recursion: the stack it needs is
/// fixed whatever the depth, and `frames` holds one entry per open
/// container. Every value takes at least one byte, so a hostile count runs
/// into the end of the input after at most `file.len()` steps.
pub(crate) fn walk<F: Frames, V: Visit>(
    file: &[u8],
    start: WalkStart,
    frames: &mut F,
    visit: &mut V,
) -> Result<usize> {
    let too_deep = |at: usize| malformed(at, "encoded_value nested too deeply");
    let mut pos = start.pos;
    frames.clear();
    if !frames.push(Frame {
        remaining: start.count,
        elements: start.elements,
    }) {
        return Err(too_deep(pos));
    }
    loop {
        // Frames hold at most `limit + 1` entries, so the depth fits.
        let depth = start.nesting + u32::try_from(frames.len()).unwrap_or(u32::MAX) - 1;
        let Some(top) = frames.last_mut() else {
            return Ok(pos);
        };
        if top.remaining == 0 {
            frames.pop();
            if frames.len() == 0 {
                return Ok(pos);
            }
            continue;
        }
        top.remaining -= 1;
        if top.elements {
            let (name, n) = uleb128(file, pos)?;
            visit.element(StringIdx(name), depth, pos)?;
            pos += n;
        }
        let at = pos;
        let header = read_u8(file, at)?;
        let (frame, end) = match header & 0x1F {
            VALUE_ARRAY => {
                zero_arg(header >> 5, at)?;
                enclosed(depth, start.limit, at)?;
                let (len, n) = uleb128(file, at + 1)?;
                visit.array(len, depth, at)?;
                let frame = Frame {
                    remaining: len,
                    elements: false,
                };
                (Some(frame), at + 1 + n)
            }
            VALUE_ANNOTATION => {
                zero_arg(header >> 5, at)?;
                enclosed(depth, start.limit, at)?;
                let (type_idx, n) = uleb128(file, at + 1)?;
                let (len, m) = uleb128(file, at + 1 + n)?;
                visit.annotation(TypeIdx(type_idx), len, depth, at)?;
                let frame = Frame {
                    remaining: len,
                    elements: true,
                };
                (Some(frame), at + 1 + n + m)
            }
            _ => {
                // Not a container, so decode reads it without walking.
                let (value, end) = decode(file, at, depth)?;
                visit.scalar(&value, depth, at)?;
                (None, end)
            }
        };
        pos = end;
        if let Some(frame) = frame
            && !frames.push(frame)
        {
            return Err(too_deep(at));
        }
    }
}

/// An `encoded_array`: a count and that many encoded values, decoded lazily.
///
/// Two arrays are equal when they are the same item of the same bytes.
#[derive(Clone, Copy)]
pub struct EncodedArray<'a> {
    file: &'a [u8],
    at: Offset,
    len: u32,
    first: usize,
    /// How many containers enclose the elements.
    nesting: u32,
}

impl<'a> EncodedArray<'a> {
    /// Parses the size of the array at `at` (an `encoded_array_item`, such as
    /// a class's static values or a call site). Elements are decoded by
    /// [`iter`](Self::iter).
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        Self::read(file, at.as_usize(), 1)
    }

    fn read(file: &'a [u8], pos: usize, nesting: u32) -> Result<Self> {
        let (len, n) = uleb128(file, pos)?;
        Ok(Self {
            file,
            at: off(pos),
            len,
            first: pos + n,
            nesting,
        })
    }

    /// Where the array starts (its `size`).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// The declared number of elements.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.len
    }

    /// Whether the array declares no elements.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Iterates over the elements, decoding each when it is reached.
    #[must_use]
    pub const fn iter(&self) -> EncodedValues<'a> {
        EncodedValues {
            file: self.file,
            pos: self.first,
            remaining: self.len,
            nesting: self.nesting,
        }
    }
}

impl PartialEq for EncodedArray<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.file, other.file) && self.at == other.at && self.first == other.first
    }
}

impl fmt::Debug for EncodedArray<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedArray")
            .field("at", &self.at)
            .field("len", &self.len)
            .finish()
    }
}

impl<'a> IntoIterator for &EncodedArray<'a> {
    type Item = Result<EncodedValue<'a>>;
    type IntoIter = EncodedValues<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the elements of an [`EncodedArray`] (and over the extra
/// arguments of a [`CallSite`](crate::CallSite)). It stops after the first
/// error, because the position of the next value is then unknown.
#[derive(Clone)]
pub struct EncodedValues<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
    nesting: u32,
}

impl EncodedValues<'_> {
    /// Where the next value starts.
    #[must_use]
    pub fn offset(&self) -> Offset {
        off(self.pos)
    }

    /// The number of values not yet read.
    #[must_use]
    pub const fn remaining(&self) -> u32 {
        self.remaining
    }
}

impl<'a> Iterator for EncodedValues<'a> {
    type Item = Result<EncodedValue<'a>>;

    fn next(&mut self) -> Option<Result<EncodedValue<'a>>> {
        if self.remaining == 0 {
            return None;
        }
        match decode(self.file, self.pos, self.nesting) {
            Ok((value, end)) => {
                self.pos = end;
                self.remaining -= 1;
                Some(Ok(value))
            }
            Err(e) => {
                self.remaining = 0;
                Some(Err(e))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for EncodedValues<'_> {}

impl fmt::Debug for EncodedValues<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedValues")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .finish()
    }
}

/// An `encoded_annotation`: a type and name-value elements, decoded lazily.
///
/// The elements of a well-formed annotation are sorted by name index. Two
/// annotations are equal when they are the same item of the same bytes.
#[derive(Clone, Copy)]
pub struct EncodedAnnotation<'a> {
    /// The annotation's type (a class type in a well-formed file).
    pub type_idx: TypeIdx,
    file: &'a [u8],
    at: Offset,
    len: u32,
    first: usize,
    nesting: u32,
}

impl<'a> EncodedAnnotation<'a> {
    /// Parses the type and element count of the annotation at `at`.
    /// Elements are decoded by [`elements`](Self::elements).
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        Self::read(file, at.as_usize(), 1)
    }

    fn read(file: &'a [u8], pos: usize, nesting: u32) -> Result<Self> {
        let (type_idx, n) = uleb128(file, pos)?;
        let (len, m) = uleb128(file, pos + n)?;
        Ok(Self {
            type_idx: TypeIdx(type_idx),
            file,
            at: off(pos),
            len,
            first: pos + n + m,
            nesting,
        })
    }

    /// Where the annotation starts (its `type_idx`).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// The declared number of elements.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.len
    }

    /// Whether the annotation declares no elements.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Where the first element starts.
    pub(crate) const fn elements_offset(&self) -> usize {
        self.first
    }

    /// Iterates over the name-value elements in file order.
    #[must_use]
    pub const fn elements(&self) -> AnnotationElements<'a> {
        AnnotationElements {
            file: self.file,
            pos: self.first,
            remaining: self.len,
            nesting: self.nesting,
        }
    }

    /// The value of the element called `name`, or `None` when there is no
    /// such element. Compares the raw name strings; allocates nothing.
    pub fn element(&self, dex: &Dex<'_>, name: &str) -> Result<Option<EncodedValue<'a>>> {
        for element in self.elements() {
            let element = element?;
            if dex.string(element.name)? == name {
                return Ok(Some(element.value));
            }
        }
        Ok(None)
    }
}

impl PartialEq for EncodedAnnotation<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.file, other.file) && self.at == other.at && self.first == other.first
    }
}

impl fmt::Debug for EncodedAnnotation<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncodedAnnotation")
            .field("type_idx", &self.type_idx)
            .field("at", &self.at)
            .field("len", &self.len)
            .finish()
    }
}

/// An `annotation_element`: one name-value pair of an annotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnnotationElement<'a> {
    /// The element's name.
    pub name: StringIdx,
    /// The element's value.
    pub value: EncodedValue<'a>,
}

/// Iterator over the elements of an [`EncodedAnnotation`]. It stops after
/// the first error, because the position of the next element is then
/// unknown.
#[derive(Clone)]
pub struct AnnotationElements<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
    nesting: u32,
}

impl<'a> Iterator for AnnotationElements<'a> {
    type Item = Result<AnnotationElement<'a>>;

    fn next(&mut self) -> Option<Result<AnnotationElement<'a>>> {
        if self.remaining == 0 {
            return None;
        }
        let item = uleb128(self.file, self.pos).and_then(|(name, n)| {
            let (value, end) = decode(self.file, self.pos + n, self.nesting)?;
            Ok((
                AnnotationElement {
                    name: StringIdx(name),
                    value,
                },
                end,
            ))
        });
        match item {
            Ok((element, end)) => {
                self.pos = end;
                self.remaining -= 1;
                Some(Ok(element))
            }
            Err(e) => {
                self.remaining = 0;
                Some(Err(e))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for AnnotationElements<'_> {}

impl fmt::Debug for AnnotationElements<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnotationElements")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .finish()
    }
}

impl<'a> Dex<'a> {
    /// The initial values of a class's static fields, in the order of its
    /// static fields, or `None` when the class has none. The array may be
    /// shorter than the field list: the remaining fields start at zero or
    /// `null`.
    pub fn static_values(&self, def: &ClassDefItem) -> Result<Option<EncodedArray<'a>>> {
        def.static_values_off
            .map(|at| self.encoded_array(at))
            .transpose()
    }

    /// The `encoded_array_item` at `at`.
    pub fn encoded_array(&self, at: Offset) -> Result<EncodedArray<'a>> {
        EncodedArray::parse(self.bytes(), at)
    }
}

/// Encoders for building test input.
#[cfg(test)]
pub(crate) mod build {
    use crate::bytes::encode_uleb128;

    /// The header byte of a value.
    pub(crate) const fn header(value_type: u8, arg: u8) -> u8 {
        (arg << 5) | value_type
    }

    /// A sized value: header with `bytes.len() - 1` as `value_arg`, then `bytes`.
    pub(crate) fn sized(value_type: u8, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![header(value_type, bytes.len() as u8 - 1)];
        out.extend_from_slice(bytes);
        out
    }

    /// An index value in its shortest form.
    pub(crate) fn index(value_type: u8, idx: u32) -> Vec<u8> {
        let bytes = idx.to_le_bytes();
        let len = bytes.iter().rposition(|&b| b != 0).map_or(1, |p| p + 1);
        sized(value_type, &bytes[..len])
    }

    /// An `encoded_array` of already-encoded values, without a value header.
    pub(crate) fn array(values: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_uleb128(values.len() as u32, &mut out);
        for v in values {
            out.extend_from_slice(v);
        }
        out
    }

    /// A `VALUE_ARRAY` value.
    pub(crate) fn array_value(values: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![header(super::VALUE_ARRAY, 0)];
        out.extend(array(values));
        out
    }

    /// An `encoded_annotation` of `(name, encoded value)` elements, without a
    /// value header.
    pub(crate) fn annotation(type_idx: u32, elements: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_uleb128(type_idx, &mut out);
        encode_uleb128(elements.len() as u32, &mut out);
        for (name, value) in elements {
            encode_uleb128(*name, &mut out);
            out.extend_from_slice(value);
        }
        out
    }

    /// A `VALUE_ANNOTATION` value.
    pub(crate) fn annotation_value(type_idx: u32, elements: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![header(super::VALUE_ANNOTATION, 0)];
        out.extend(annotation(type_idx, elements));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;

    fn one(bytes: &[u8]) -> Result<EncodedValue<'_>> {
        let (value, len) = EncodedValue::parse(bytes, Offset(0))?;
        assert_eq!(len, bytes.len(), "the whole input is the value");
        Ok(value)
    }

    fn bad(bytes: &[u8]) -> &'static str {
        match EncodedValue::parse(bytes, Offset(0)) {
            Err(Error::Malformed { at, what }) => {
                assert_eq!(at, Offset(0));
                what
            }
            other => panic!("expected Malformed, got {other:?}"),
        }
    }

    #[test]
    fn byte_is_one_signed_byte_and_nothing_else() {
        assert_eq!(
            one(&[header(VALUE_BYTE, 0), 0x7F]),
            Ok(EncodedValue::Byte(127))
        );
        assert_eq!(
            one(&[header(VALUE_BYTE, 0), 0x80]),
            Ok(EncodedValue::Byte(-128))
        );
        assert_eq!(
            one(&[header(VALUE_BYTE, 0), 0xFF]),
            Ok(EncodedValue::Byte(-1))
        );
        for arg in 1..8 {
            assert_eq!(
                bad(&[header(VALUE_BYTE, arg), 0, 0]),
                "encoded_value size too large for its type"
            );
        }
    }

    #[test]
    fn short_and_int_and_long_are_sign_extended() {
        assert_eq!(
            one(&sized(VALUE_SHORT, &[0x80])),
            Ok(EncodedValue::Short(-128))
        );
        assert_eq!(
            one(&sized(VALUE_SHORT, &[0x7F])),
            Ok(EncodedValue::Short(127))
        );
        assert_eq!(
            one(&sized(VALUE_SHORT, &[0x00, 0x80])),
            Ok(EncodedValue::Short(i16::MIN))
        );
        assert_eq!(
            one(&sized(VALUE_SHORT, &[0xFF, 0x7F])),
            Ok(EncodedValue::Short(i16::MAX))
        );
        assert_eq!(one(&sized(VALUE_INT, &[0xFF])), Ok(EncodedValue::Int(-1)));
        assert_eq!(
            one(&sized(VALUE_INT, &[0x00, 0x80])),
            Ok(EncodedValue::Int(-32768))
        );
        assert_eq!(
            one(&sized(VALUE_INT, &[0x00, 0x00, 0x80])),
            Ok(EncodedValue::Int(-(1 << 23)))
        );
        assert_eq!(
            one(&sized(VALUE_INT, &[0x00, 0x00, 0x7F])),
            Ok(EncodedValue::Int(0x7F_0000))
        );
        assert_eq!(
            one(&sized(VALUE_INT, &[0x00, 0x00, 0x00, 0x80])),
            Ok(EncodedValue::Int(i32::MIN))
        );
        assert_eq!(
            one(&sized(VALUE_INT, &[0x78, 0x56, 0x34, 0x12])),
            Ok(EncodedValue::Int(0x1234_5678))
        );
        assert_eq!(one(&sized(VALUE_LONG, &[0xFE])), Ok(EncodedValue::Long(-2)));
        for size in 1..=8 {
            let mut bytes = vec![0u8; size];
            bytes[size - 1] = 0x80;
            let expect = -(1i128 << (8 * size - 1));
            assert_eq!(
                one(&sized(VALUE_LONG, &bytes)),
                Ok(EncodedValue::Long(expect as i64)),
                "{size} bytes"
            );
            bytes[size - 1] = 0x7F;
            assert_eq!(
                one(&sized(VALUE_LONG, &bytes)),
                Ok(EncodedValue::Long((0x7F_i64) << (8 * (size - 1)))),
                "{size} bytes"
            );
        }
        assert_eq!(
            one(&sized(VALUE_LONG, &[0xFF; 8])),
            Ok(EncodedValue::Long(-1))
        );
        assert_eq!(
            bad(&sized(VALUE_SHORT, &[0, 0, 0])),
            "encoded_value size too large for its type"
        );
        for arg in 4..8 {
            let mut v = vec![header(VALUE_INT, arg)];
            v.extend(vec![0; usize::from(arg) + 1]);
            assert_eq!(bad(&v), "encoded_value size too large for its type");
        }
    }

    #[test]
    fn char_is_zero_extended() {
        assert_eq!(
            one(&sized(VALUE_CHAR, &[0xFF])),
            Ok(EncodedValue::Char(0xFF))
        );
        assert_eq!(
            one(&sized(VALUE_CHAR, &[0x80])),
            Ok(EncodedValue::Char(0x80))
        );
        assert_eq!(
            one(&sized(VALUE_CHAR, &[0xFF, 0xFF])),
            Ok(EncodedValue::Char(0xFFFF))
        );
        assert_eq!(
            one(&sized(VALUE_CHAR, &[0x2D, 0x4E])),
            Ok(EncodedValue::Char(0x4E2D))
        );
        assert_eq!(
            bad(&sized(VALUE_CHAR, &[1, 2, 3])),
            "encoded_value size too large for its type"
        );
    }

    #[test]
    fn float_and_double_are_zero_extended_to_the_right() {
        // One byte is the most significant byte of the bit pattern.
        assert_eq!(
            one(&sized(VALUE_FLOAT, &[0x3F])),
            Ok(EncodedValue::Float(0.5))
        );
        assert_eq!(
            one(&sized(VALUE_FLOAT, &[0xC0, 0x3F])),
            Ok(EncodedValue::Float(1.5))
        );
        match one(&sized(VALUE_FLOAT, &[0xC0, 0x7F])).unwrap() {
            EncodedValue::Float(v) => assert_eq!(v.to_bits(), 0x7FC0_0000),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            one(&sized(VALUE_FLOAT, &[0x01, 0x00, 0x80, 0x3F])),
            Ok(EncodedValue::Float(f32::from_bits(0x3F80_0001)))
        );
        assert_eq!(
            one(&sized(VALUE_DOUBLE, &[0x40])),
            Ok(EncodedValue::Double(2.0))
        );
        assert_eq!(
            one(&sized(VALUE_DOUBLE, &[0x04, 0xC0])),
            Ok(EncodedValue::Double(-2.5))
        );
        let bits = (-2.5e10f64).to_bits();
        let bytes = bits.to_le_bytes();
        let used = &bytes[bytes.iter().position(|&b| b != 0).unwrap_or(7)..];
        assert_eq!(
            one(&sized(VALUE_DOUBLE, used)),
            Ok(EncodedValue::Double(-2.5e10))
        );
        assert_eq!(
            one(&sized(VALUE_DOUBLE, &1.0f64.to_bits().to_le_bytes())),
            Ok(EncodedValue::Double(1.0))
        );
        // NaN payloads survive the round trip through the bit pattern.
        let nan = 0x7FF0_0000_0000_0001u64;
        match one(&sized(VALUE_DOUBLE, &nan.to_le_bytes())).unwrap() {
            EncodedValue::Double(d) => assert_eq!(d.to_bits(), nan),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            bad(&sized(VALUE_FLOAT, &[0; 5])),
            "encoded_value size too large for its type"
        );
    }

    #[test]
    fn index_types_are_zero_extended_and_at_most_four_bytes() {
        type Make = fn(u32) -> EncodedValue<'static>;
        let kinds: [(u8, Make); 7] = [
            (VALUE_METHOD_TYPE, |v| EncodedValue::MethodType(ProtoIdx(v))),
            (VALUE_METHOD_HANDLE, |v| {
                EncodedValue::MethodHandle(MethodHandleIdx(v))
            }),
            (VALUE_STRING, |v| EncodedValue::String(StringIdx(v))),
            (VALUE_TYPE, |v| EncodedValue::Type(TypeIdx(v))),
            (VALUE_FIELD, |v| EncodedValue::Field(FieldIdx(v))),
            (VALUE_METHOD, |v| EncodedValue::Method(MethodIdx(v))),
            (VALUE_ENUM, |v| EncodedValue::Enum(FieldIdx(v))),
        ];
        for (t, make) in kinds {
            assert_eq!(one(&sized(t, &[0xFF])), Ok(make(0xFF)), "{t:#x}");
            assert_eq!(one(&sized(t, &[0x00, 0x80])), Ok(make(0x8000)), "{t:#x}");
            assert_eq!(one(&sized(t, &[1, 2, 3])), Ok(make(0x03_0201)), "{t:#x}");
            assert_eq!(one(&sized(t, &[0xFF; 4])), Ok(make(u32::MAX)), "{t:#x}");
            assert_eq!(one(&index(t, 0x1234)), Ok(make(0x1234)), "{t:#x}");
            let mut long = vec![header(t, 4)];
            long.extend([0; 5]);
            assert_eq!(
                bad(&long),
                "encoded_value size too large for its type",
                "{t:#x}"
            );
            assert_eq!(one(&sized(t, &[7])).unwrap().value_type(), t);
        }
    }

    #[test]
    fn null_and_boolean_live_in_the_header() {
        assert_eq!(one(&[header(VALUE_NULL, 0)]), Ok(EncodedValue::Null));
        assert_eq!(
            one(&[header(VALUE_BOOLEAN, 0)]),
            Ok(EncodedValue::Boolean(false))
        );
        assert_eq!(
            one(&[header(VALUE_BOOLEAN, 1)]),
            Ok(EncodedValue::Boolean(true))
        );
        for arg in 1..8 {
            assert_eq!(
                bad(&[header(VALUE_NULL, arg)]),
                "encoded_value argument not zero"
            );
        }
        for arg in 2..8 {
            assert_eq!(
                bad(&[header(VALUE_BOOLEAN, arg)]),
                "encoded_value boolean argument not 0 or 1"
            );
        }
        assert_eq!(
            bad(&[header(VALUE_ARRAY, 1), 0]),
            "encoded_value argument not zero"
        );
        assert_eq!(
            bad(&[header(VALUE_ANNOTATION, 2), 0, 0]),
            "encoded_value argument not zero"
        );
    }

    #[test]
    fn undefined_value_types_are_rejected() {
        let defined = [
            VALUE_BYTE,
            VALUE_SHORT,
            VALUE_CHAR,
            VALUE_INT,
            VALUE_LONG,
            VALUE_FLOAT,
            VALUE_DOUBLE,
            VALUE_METHOD_TYPE,
            VALUE_METHOD_HANDLE,
            VALUE_STRING,
            VALUE_TYPE,
            VALUE_FIELD,
            VALUE_METHOD,
            VALUE_ENUM,
            VALUE_ARRAY,
            VALUE_ANNOTATION,
            VALUE_NULL,
            VALUE_BOOLEAN,
        ];
        for t in 0..0x20u8 {
            if defined.contains(&t) {
                continue;
            }
            for arg in 0..8 {
                assert_eq!(
                    bad(&[header(t, arg), 0, 0, 0, 0, 0, 0, 0, 0]),
                    "unknown encoded_value type"
                );
            }
        }
        assert_eq!(defined.len(), 18);
    }

    #[test]
    fn every_value_type_reports_truncation() {
        let samples: Vec<Vec<u8>> = vec![
            vec![header(VALUE_BYTE, 0), 1],
            sized(VALUE_SHORT, &[1, 2]),
            sized(VALUE_CHAR, &[1, 2]),
            sized(VALUE_INT, &[1, 2, 3, 4]),
            sized(VALUE_LONG, &[1, 2, 3, 4, 5, 6, 7, 8]),
            sized(VALUE_FLOAT, &[1, 2, 3, 4]),
            sized(VALUE_DOUBLE, &[1, 2, 3, 4, 5, 6, 7, 8]),
            sized(VALUE_METHOD_TYPE, &[1, 2]),
            sized(VALUE_METHOD_HANDLE, &[1, 2]),
            sized(VALUE_STRING, &[1, 2, 3]),
            sized(VALUE_TYPE, &[1]),
            sized(VALUE_FIELD, &[1, 2, 3, 4]),
            sized(VALUE_METHOD, &[1, 2]),
            sized(VALUE_ENUM, &[1]),
            array_value(&[
                sized(VALUE_INT, &[1]),
                array_value(&[vec![header(VALUE_NULL, 0)]]),
            ]),
            annotation_value(
                0x81,
                &[
                    (2, sized(VALUE_INT, &[9])),
                    (300, vec![header(VALUE_BOOLEAN, 1)]),
                ],
            ),
        ];
        for sample in &samples {
            assert!(one(sample).is_ok(), "{sample:02x?}");
            for cut in 0..sample.len() {
                let err = EncodedValue::parse(&sample[..cut], Offset(0)).unwrap_err();
                assert!(
                    matches!(err, Error::Truncated { .. }),
                    "{sample:02x?} cut at {cut}: {err}"
                );
            }
        }
        // Null and boolean are complete with the header alone.
        assert!(matches!(
            EncodedValue::parse(&[], Offset(0)),
            Err(Error::Truncated {
                at: Offset(0),
                need: 1
            })
        ));
    }

    #[test]
    fn arrays_are_lazy_and_report_errors_in_place() {
        let mut file = vec![0xEE; 3];
        let item = array(&[
            sized(VALUE_INT, &[5]),
            array_value(&[sized(VALUE_SHORT, &[0xFE]), vec![header(VALUE_NULL, 0)]]),
            index(VALUE_STRING, 7),
            array_value(&[]),
        ]);
        file.extend(&item);
        file.push(0xEE);
        let a = EncodedArray::parse(&file, Offset(3)).unwrap();
        assert_eq!(a.offset(), Offset(3));
        assert_eq!(a.len(), 4);
        assert!(!a.is_empty());
        let values: Vec<EncodedValue<'_>> = a.iter().map(Result::unwrap).collect();
        assert_eq!(values.len(), 4);
        assert_eq!(values[0], EncodedValue::Int(5));
        assert_eq!(values[2], EncodedValue::String(StringIdx(7)));
        let EncodedValue::Array(inner) = values[1] else {
            panic!("{:?}", values[1]);
        };
        assert_eq!(inner.offset(), Offset(3 + 1 + 2 + 1));
        assert_eq!(
            inner.iter().collect::<Vec<_>>(),
            [Ok(EncodedValue::Short(-2)), Ok(EncodedValue::Null)]
        );
        let EncodedValue::Array(empty) = values[3] else {
            panic!("{:?}", values[3]);
        };
        assert!(empty.is_empty());
        assert_eq!(empty.iter().next(), None);
        assert_eq!(format!("{a:?}"), "EncodedArray { at: Offset(0x3), len: 4 }");
        assert_eq!(a, EncodedArray::parse(&file, Offset(3)).unwrap());
        assert_ne!(EncodedValue::Array(inner), EncodedValue::Array(empty));
        assert_eq!((&a).into_iter().count(), 4);
        let mut it = a.iter();
        it.next();
        assert_eq!(it.remaining(), 3);
        assert_eq!(it.offset(), Offset(6));
        assert!(format!("{it:?}").starts_with("EncodedValues { at: Offset(0x6)"));

        // A broken element stops the iteration; earlier elements are still read.
        let broken = array(&[sized(VALUE_INT, &[1]), vec![0x05], sized(VALUE_INT, &[2])]);
        let a = EncodedArray::parse(&broken, Offset(0)).unwrap();
        let mut it = a.iter();
        assert_eq!(it.next(), Some(Ok(EncodedValue::Int(1))));
        assert_eq!(
            it.next(),
            Some(Err(Error::Malformed {
                at: Offset(3),
                what: "unknown encoded_value type"
            }))
        );
        assert_eq!(it.next(), None, "the iterator fuses after an error");

        // An error deep inside an element is reported at that element.
        let deep = array(&[
            array_value(&[array_value(&[vec![0x07]])]),
            sized(VALUE_INT, &[1]),
        ]);
        let a = EncodedArray::parse(&deep, Offset(0)).unwrap();
        assert_eq!(
            a.iter().next(),
            Some(Err(Error::Malformed {
                at: Offset(5),
                what: "unknown encoded_value type"
            }))
        );
    }

    #[test]
    fn hostile_counts_run_into_the_end_of_the_input() {
        let mut huge = vec![header(VALUE_ARRAY, 0)];
        crate::bytes::encode_uleb128(u32::MAX, &mut huge);
        huge.extend([header(VALUE_NULL, 0); 16]);
        assert!(matches!(
            EncodedValue::parse(&huge, Offset(0)),
            Err(Error::Truncated { .. })
        ));
        let a = EncodedArray::parse(&huge, Offset(1)).unwrap();
        assert_eq!(a.len(), u32::MAX);
        assert_eq!(a.iter().flatten().count(), 16);
        let mut ann = vec![header(VALUE_ANNOTATION, 0), 1];
        crate::bytes::encode_uleb128(u32::MAX, &mut ann);
        assert!(matches!(
            EncodedValue::parse(&ann, Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn nesting_is_bounded() {
        // MAX_NESTING arrays inside each other decode; one more does not.
        let build = |depth: u32| {
            let mut v = vec![header(VALUE_NULL, 0)];
            for _ in 0..depth {
                v = array_value(&[v]);
            }
            v
        };
        assert!(one(&build(MAX_NESTING)).is_ok());
        let too_deep = build(MAX_NESTING + 1);
        assert_eq!(
            EncodedValue::parse(&too_deep, Offset(0)),
            Err(Error::Malformed {
                at: Offset(2 * MAX_NESTING),
                what: "encoded_value nested too deeply"
            })
        );
        // The same bound holds below a top-level array and through annotations.
        let mut v = vec![header(VALUE_NULL, 0)];
        for i in 0..MAX_NESTING {
            v = if i % 2 == 0 {
                annotation_value(1, &[(0, v)])
            } else {
                array_value(&[v])
            };
        }
        let item = array(&[v]);
        let a = EncodedArray::parse(&item, Offset(0)).unwrap();
        assert!(matches!(
            a.iter().next(),
            Some(Err(Error::Malformed {
                what: "encoded_value nested too deeply",
                ..
            }))
        ));
    }

    /// A recursive consumer: one call per nesting level, the shape of a
    /// printer. Returns the depth of the deepest value.
    fn depth_of(value: &EncodedValue<'_>) -> Result<u32> {
        let children = match value {
            EncodedValue::Array(array) => array.iter().collect::<Vec<_>>(),
            EncodedValue::Annotation(a) => a.elements().map(|e| e.map(|e| e.value)).collect(),
            _ => return Ok(0),
        };
        let mut deepest = 0;
        for child in children {
            deepest = deepest.max(depth_of(&child?)?);
        }
        Ok(deepest + 1)
    }

    #[test]
    fn stepping_over_nested_values_needs_no_stack() {
        // MAX_NESTING levels of arrays and annotations decode on a 64 KiB
        // stack: stepping over them is a loop. The recursive step this
        // replaced needed about 1.4 MiB in a debug build.
        let deep = |depth: u32| {
            let mut v = vec![header(VALUE_NULL, 0)];
            for i in 0..depth {
                v = if i % 2 == 0 {
                    array_value(&[v])
                } else {
                    annotation_value(1, &[(0, v)])
                };
            }
            v
        };
        let value = deep(MAX_NESTING);
        let small = std::thread::Builder::new()
            .stack_size(64 << 10)
            .spawn(move || EncodedValue::parse(&value, Offset(0)).map(|(_, n)| n))
            .unwrap()
            .join()
            .unwrap();
        assert!(small.is_ok(), "{small:?}");
        // A consumer that recurses once per level fits a 2 MiB thread, the
        // stack of rayon workers and test threads, with room to spare.
        let value = deep(MAX_NESTING);
        let walked = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let (v, _) = EncodedValue::parse(&value, Offset(0))?;
                depth_of(&v)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(walked, Ok(MAX_NESTING));
    }

    #[test]
    fn the_walk_reports_every_value_in_file_order() {
        // 1C 02 [04 07] [1D 03 01 05 1F 20]: an array of an int and an
        // annotation of type 3 whose element 5 is true.
        struct Log(Vec<String>);
        impl Visit for Log {
            fn scalar(&mut self, value: &EncodedValue<'_>, depth: u32, at: usize) -> Result<()> {
                self.0.push(format!("{at}:{depth}:{value:?}"));
                Ok(())
            }
            fn array(&mut self, len: u32, depth: u32, at: usize) -> Result<()> {
                self.0.push(format!("{at}:{depth}:array {len}"));
                Ok(())
            }
            fn annotation(&mut self, t: TypeIdx, len: u32, depth: u32, at: usize) -> Result<()> {
                self.0
                    .push(format!("{at}:{depth}:annotation {} {len}", t.raw()));
                Ok(())
            }
            fn element(&mut self, name: StringIdx, depth: u32, at: usize) -> Result<()> {
                self.0.push(format!("{at}:{depth}:name {}", name.raw()));
                Ok(())
            }
        }
        let item = array(&[array_value(&[
            sized(VALUE_INT, &[7]),
            annotation_value(3, &[(5, vec![header(VALUE_BOOLEAN, 1)])]),
        ])]);
        let mut log = Log(Vec::new());
        let mut frames = Vec::new();
        let start = WalkStart {
            pos: 1,
            count: 1,
            elements: false,
            nesting: 1,
            limit: MAX_NESTING,
        };
        let end = walk(&item, start, &mut frames, &mut log).unwrap();
        assert_eq!(end, item.len());
        assert_eq!(
            log.0,
            [
                "1:1:array 2",
                "3:2:Int(7)",
                "5:2:annotation 3 1",
                "8:3:name 5",
                "9:3:Boolean(true)"
            ]
        );
        // The same walk with the inline frames of the readers.
        let mut inline = InlineFrames::new();
        assert_eq!(
            walk(&item, start, &mut inline, &mut NoVisit),
            Ok(item.len())
        );
        // A limit below the depth of a container is an error at that
        // container.
        let shallow = WalkStart { limit: 2, ..start };
        assert_eq!(
            walk(&item, shallow, &mut frames, &mut NoVisit),
            Err(Error::Malformed {
                at: Offset(5),
                what: "encoded_value nested too deeply"
            })
        );
    }

    #[test]
    fn annotations_decode_their_elements() {
        let mut file = vec![0xEE];
        let item = annotation(
            3,
            &[
                (1, sized(VALUE_INT, &[0x2A])),
                (
                    2,
                    annotation_value(4, &[(5, vec![header(VALUE_BOOLEAN, 1)])]),
                ),
                (300, index(VALUE_ENUM, 9)),
            ],
        );
        file.extend(&item);
        let a = EncodedAnnotation::parse(&file, Offset(1)).unwrap();
        assert_eq!(a.type_idx, TypeIdx(3));
        assert_eq!(a.offset(), Offset(1));
        assert_eq!(a.len(), 3);
        assert!(!a.is_empty());
        let elements: Vec<AnnotationElement<'_>> = a.elements().map(Result::unwrap).collect();
        assert_eq!(elements[0].name, StringIdx(1));
        assert_eq!(elements[0].value, EncodedValue::Int(42));
        assert_eq!(elements[2].name, StringIdx(300));
        assert_eq!(elements[2].value, EncodedValue::Enum(FieldIdx(9)));
        let EncodedValue::Annotation(sub) = elements[1].value else {
            panic!("{:?}", elements[1].value);
        };
        assert_eq!(sub.type_idx, TypeIdx(4));
        assert_eq!(
            sub.elements().collect::<Vec<_>>(),
            [Ok(AnnotationElement {
                name: StringIdx(5),
                value: EncodedValue::Boolean(true)
            })]
        );
        assert_eq!(
            format!("{a:?}"),
            "EncodedAnnotation { type_idx: TypeIdx(3), at: Offset(0x1), len: 3 }"
        );
        assert!(format!("{:?}", a.elements()).starts_with("AnnotationElements { at: "));
        let empty = annotation(7, &[]);
        let e = EncodedAnnotation::parse(&empty, Offset(0)).unwrap();
        assert!(e.is_empty());
        assert_eq!(e.elements().next(), None);
        // Truncated elements are errors on access, and iteration stops.
        let cut = &item[..item.len() - 1];
        let a = EncodedAnnotation::parse(cut, Offset(0)).unwrap();
        let results: Vec<_> = a.elements().collect();
        assert_eq!(results.len(), 3);
        assert!(results[2].is_err());
        assert!(matches!(
            EncodedAnnotation::parse(&[0x80], Offset(0)),
            Err(Error::Truncated { .. })
        ));
        assert!(matches!(
            EncodedAnnotation::parse(&[0x01], Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn default_values_are_zero_false_and_null() {
        for v in [
            EncodedValue::Byte(0),
            EncodedValue::Short(0),
            EncodedValue::Char(0),
            EncodedValue::Int(0),
            EncodedValue::Long(0),
            EncodedValue::Float(0.0),
            EncodedValue::Double(0.0),
            EncodedValue::Null,
            EncodedValue::Boolean(false),
        ] {
            assert!(v.is_default(), "{v:?}");
        }
        for v in [
            EncodedValue::Int(1),
            EncodedValue::Float(-0.0),
            EncodedValue::Double(-0.0),
            EncodedValue::Boolean(true),
            EncodedValue::String(StringIdx(0)),
            EncodedValue::Type(TypeIdx(0)),
        ] {
            assert!(!v.is_default(), "{v:?}");
        }
    }

    #[test]
    fn static_values_come_from_the_class_def() {
        use crate::testfile::{append, minimal, patch32};
        let file = minimal();
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        assert_eq!(dex.static_values(&def), Ok(None));
        let cd = dex.class_defs().offset().as_usize();
        let mut file = minimal();
        let at = append(
            &mut file,
            0x2005,
            &array(&[sized(VALUE_INT, &[7]), vec![header(VALUE_NULL, 0)]]),
        );
        patch32(&mut file, cd + 28, at as u32);
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        let values = dex.static_values(&def).unwrap().unwrap();
        assert_eq!(values.offset(), Offset(at as u32));
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [Ok(EncodedValue::Int(7)), Ok(EncodedValue::Null)]
        );
        assert_eq!(dex.encoded_array(Offset(at as u32)), Ok(values));
        assert!(dex.encoded_array(Offset(file.len() as u32)).is_err());
    }
}
