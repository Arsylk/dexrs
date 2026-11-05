//! Annotations and element values (JVMS §4.7.16 to §4.7.20).
//!
//! The `RuntimeVisibleAnnotations`, `RuntimeInvisibleAnnotations`, their
//! parameter forms and `AnnotationDefault` are decoded in full, every
//! constant resolved. Nesting through `@` and `[` values is bounded by
//! [`MAX_ELEMENT_DEPTH`] and read with an explicit stack, not recursion, and
//! a nested array or annotation is opened only when its elements fit in the
//! bytes its enclosing arrays and annotations do not still need.

use std::fmt;

use crate::bytes::{Reader, bounded_capacity};
use crate::error::{ClassOffset, Error, Result};
use crate::mutf8::CpUtf8;
use crate::pool::{ConstantPool, CpIndex, CpTag, CpValue};

/// How deep annotations and arrays may nest inside one element value. A
/// value at a deeper level is [`Error::TooDeep`]. javac's output nests a few
/// levels at most; the bound keeps what walks the result recursively (its
/// drop, comparison and `Debug`) within a small stack.
pub const MAX_ELEMENT_DEPTH: usize = 64;

/// One annotation: its type and its element-value pairs.
///
/// Equality compares what the annotation denotes, as `Annotation.equals`
/// does: the type, and the value of each element matched by element name
/// in any order. javac writes the pairs in source order and d8 sorts them
/// by name, so an annotation compares equal to itself read back from
/// recompiled code. Pairs that repeat a name, which no compiler writes,
/// are matched among themselves in file order. Pool indices are never
/// compared.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CfAnnotation<'a> {
    /// The annotation interface as a field descriptor
    /// (`Ljava/lang/Deprecated;`).
    pub type_descriptor: CpUtf8<'a>,
    /// The element-value pairs, in file order.
    pub elements: Vec<CfElementPair<'a>>,
}

impl PartialEq for CfAnnotation<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.type_descriptor == other.type_descriptor
            && same_in_any_order(&self.elements, &other.elements)
    }
}

impl Eq for CfAnnotation<'_> {}

/// Whether two annotation lists hold the same annotations, in any order.
///
/// Annotations are matched by type and compared with [`CfAnnotation`]'s
/// equality; annotations of one type, which only a non-repeatable
/// annotation written twice gives (javac wraps repeatable ones in their
/// container), are matched among themselves in list order. javac writes
/// annotations in source order and d8 sorts them by type, so compare the
/// lists of an original and a recompiled class file with this: `==` on a
/// slice or `Vec` of annotations compares position by position.
pub fn same_annotations(a: &[CfAnnotation<'_>], b: &[CfAnnotation<'_>]) -> bool {
    same_in_any_order(a, b)
}

/// [`same_annotations`] for an annotation attribute that may be absent:
/// both absent, or both present with the same annotations.
pub(crate) fn same_annotation_table(
    a: Option<&[CfAnnotation<'_>]>,
    b: Option<&[CfAnnotation<'_>]>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_annotations(a, b),
        _ => false,
    }
}

/// [`same_annotations`] parameter by parameter for a parameter annotation
/// attribute that may be absent.
pub(crate) fn same_parameter_annotations(
    a: Option<&[Vec<CfAnnotation<'_>>]>,
    b: Option<&[Vec<CfAnnotation<'_>>]>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_annotations(x, y))
        }
        _ => false,
    }
}

/// A record that lists compare in any order, matched by a name.
trait Keyed {
    /// The bytes the record is matched by.
    fn key(&self) -> &[u8];
}

impl Keyed for CfElementPair<'_> {
    fn key(&self) -> &[u8] {
        self.name.as_bytes()
    }
}

impl Keyed for CfAnnotation<'_> {
    fn key(&self) -> &[u8] {
        self.type_descriptor.as_bytes()
    }
}

/// Whether `a` and `b` hold equal records in any order: both are sorted by
/// key, stably, and compared position by position, so records that share a
/// key are matched in their file order. When the keys already line up
/// position by position, which is the usual case, nothing is sorted. Either
/// way every record is compared at most once, so nested comparisons cost no
/// more than one walk of the values.
fn same_in_any_order<T: Keyed + PartialEq>(a: &[T], b: &[T]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    if a.iter().zip(b).all(|(x, y)| x.key() == y.key()) {
        return a == b;
    }
    sorted_by_key(a) == sorted_by_key(b)
}

/// References to `items`, stably sorted by key.
fn sorted_by_key<T: Keyed>(items: &[T]) -> Vec<&T> {
    let mut out: Vec<&T> = items.iter().collect();
    out.sort_by(|x, y| x.key().cmp(y.key()));
    out
}

/// One element-value pair of an annotation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CfElementPair<'a> {
    /// The element name.
    pub name: CpUtf8<'a>,
    /// The value.
    pub value: CfElementValue<'a>,
}

/// The kind of a constant element value: its tag (JVMS Table 4.7.16.1-A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfConstTag {
    /// `B`, a `byte` held in a `CONSTANT_Integer`.
    Byte,
    /// `C`, a `char` held in a `CONSTANT_Integer`.
    Char,
    /// `D`, a `CONSTANT_Double`.
    Double,
    /// `F`, a `CONSTANT_Float`.
    Float,
    /// `I`, a `CONSTANT_Integer`.
    Int,
    /// `J`, a `CONSTANT_Long`.
    Long,
    /// `S`, a `short` held in a `CONSTANT_Integer`.
    Short,
    /// `Z`, a `boolean` held in a `CONSTANT_Integer`.
    Boolean,
    /// `s`, a `String` held in a `CONSTANT_Utf8`.
    String,
}

impl CfConstTag {
    /// The tag for byte `tag`, if it is a constant tag.
    pub const fn from_u8(tag: u8) -> Option<Self> {
        Some(match tag {
            b'B' => Self::Byte,
            b'C' => Self::Char,
            b'D' => Self::Double,
            b'F' => Self::Float,
            b'I' => Self::Int,
            b'J' => Self::Long,
            b'S' => Self::Short,
            b'Z' => Self::Boolean,
            b's' => Self::String,
            _ => return None,
        })
    }

    /// The tag byte.
    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Byte => b'B',
            Self::Char => b'C',
            Self::Double => b'D',
            Self::Float => b'F',
            Self::Int => b'I',
            Self::Long => b'J',
            Self::Short => b'S',
            Self::Boolean => b'Z',
            Self::String => b's',
        }
    }

    /// The constant pool tag the value's entry must have.
    const fn pool_tag(self) -> CpTag {
        match self {
            Self::Byte | Self::Char | Self::Int | Self::Short | Self::Boolean => CpTag::Integer,
            Self::Double => CpTag::Double,
            Self::Float => CpTag::Float,
            Self::Long => CpTag::Long,
            Self::String => CpTag::Utf8,
        }
    }
}

impl fmt::Display for CfConstTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", char::from(self.as_u8()))
    }
}

/// An `element_value`, with every constant resolved.
///
/// Equality compares what the values denote: tags, constants (floating
/// point by bits), names and nested values, never the pool indices. Array
/// elements compare in order; a nested annotation compares as
/// [`CfAnnotation`] does.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum CfElementValue<'a> {
    /// A primitive or `String` constant (`B C D F I J S Z s`).
    Const {
        /// The tag.
        tag: CfConstTag,
        /// `const_value_index`.
        index: CpIndex,
        /// The value: [`CpValue::Integer`] for `B C I S Z`, `Long`,
        /// `Float`, `Double`, or [`CpValue::String`] for `s`.
        value: CpValue<'a>,
    },
    /// An enum constant (`e`).
    Enum {
        /// The enum class as a field descriptor.
        type_descriptor: CpUtf8<'a>,
        /// The constant's simple name.
        const_name: CpUtf8<'a>,
    },
    /// A class literal (`c`): a return descriptor, `V` for `void.class`.
    Class {
        /// The return descriptor.
        return_descriptor: CpUtf8<'a>,
    },
    /// A nested annotation (`@`).
    Annotation(CfAnnotation<'a>),
    /// An array (`[`).
    Array(Vec<CfElementValue<'a>>),
}

impl CfElementValue<'_> {
    /// The tag byte of the value as JVMS writes it.
    pub const fn tag(&self) -> u8 {
        match self {
            Self::Const { tag, .. } => tag.as_u8(),
            Self::Enum { .. } => b'e',
            Self::Class { .. } => b'c',
            Self::Annotation(_) => b'@',
            Self::Array(_) => b'[',
        }
    }
}

impl PartialEq for CfElementValue<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Const {
                    tag: ta, value: va, ..
                },
                Self::Const {
                    tag: tb, value: vb, ..
                },
            ) => ta == tb && va == vb,
            (
                Self::Enum {
                    type_descriptor: ta,
                    const_name: ca,
                },
                Self::Enum {
                    type_descriptor: tb,
                    const_name: cb,
                },
            ) => ta == tb && ca == cb,
            (
                Self::Class {
                    return_descriptor: a,
                },
                Self::Class {
                    return_descriptor: b,
                },
            ) => a == b,
            (Self::Annotation(a), Self::Annotation(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for CfElementValue<'_> {}

/// The smallest `element_value`: a tag and a two-byte index or count.
const MIN_ELEMENT_VALUE: usize = 3;
/// The smallest element-value pair: a name index and an element value.
const MIN_PAIR: usize = 2 + MIN_ELEMENT_VALUE;
/// The smallest annotation: a type index and a pair count.
const MIN_ANNOTATION: usize = 4;

/// Reads `num_annotations` and the annotations of a `Runtime*Annotations`
/// attribute.
pub(crate) fn read_annotations<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
) -> Result<Vec<CfAnnotation<'a>>> {
    let count = usize::from(r.u16()?);
    let mut out = Vec::with_capacity(bounded_capacity(count, r.remaining(), MIN_ANNOTATION));
    for _ in 0..count {
        out.push(read_annotation(r, pool)?);
    }
    Ok(out)
}

/// Reads `num_parameters` and the annotation lists of a
/// `Runtime*ParameterAnnotations` attribute.
pub(crate) fn read_parameter_annotations<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
) -> Result<Vec<Vec<CfAnnotation<'a>>>> {
    let count = usize::from(r.u8()?);
    let mut out = Vec::with_capacity(bounded_capacity(count, r.remaining(), 2));
    for _ in 0..count {
        out.push(read_annotations(r, pool)?);
    }
    Ok(out)
}

/// Reads one `annotation` structure of a `Runtime*Annotations` attribute.
pub(crate) fn read_annotation<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
) -> Result<CfAnnotation<'a>> {
    let type_at = r.pos();
    let type_descriptor = pool.utf8_at(CpIndex(r.u16()?), type_at)?;
    let count = usize::from(r.u16()?);
    let mut elements = Vec::with_capacity(bounded_capacity(count, r.remaining(), MIN_PAIR));
    for _ in 0..count {
        let name_at = r.pos();
        let name = pool.utf8_at(CpIndex(r.u16()?), name_at)?;
        let value = read_element_value(r, pool)?;
        elements.push(CfElementPair { name, value });
    }
    Ok(CfAnnotation {
        type_descriptor,
        elements,
    })
}

/// An array or annotation whose elements are still being read.
enum Open<'a> {
    Array {
        values: Vec<CfElementValue<'a>>,
        left: usize,
    },
    Annotation {
        type_descriptor: CpUtf8<'a>,
        elements: Vec<CfElementPair<'a>>,
        left: usize,
        /// The name of the pair whose value is being read.
        name: Option<CpUtf8<'a>>,
    },
}

/// What one tag and its operands read: a finished value, or the start of an
/// array or annotation with at least one element to come.
enum Step<'a> {
    Done(CfElementValue<'a>),
    Open(Open<'a>),
}

/// Reads one `element_value`, the value of a pair or an
/// `AnnotationDefault`.
///
/// Nested arrays and annotations are kept on an explicit stack rather than
/// the call stack, so the reader's own stack use does not grow with the
/// nesting; the nesting is still bounded by [`MAX_ELEMENT_DEPTH`], which
/// keeps the recursive drop, comparison and printing of the result cheap.
pub(crate) fn read_element_value<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
) -> Result<CfElementValue<'a>> {
    let mut stack: Vec<Open<'a>> = Vec::new();
    loop {
        if let Some(Open::Annotation { name, .. }) = stack.last_mut() {
            let name_at = r.pos();
            *name = Some(pool.utf8_at(CpIndex(r.u16()?), name_at)?);
        }
        let mut done = match read_step(r, pool, &stack)? {
            Step::Done(value) => value,
            Step::Open(open) => {
                stack.push(open);
                continue;
            }
        };
        // Hand the finished value to the arrays and annotations it
        // completes, innermost first.
        loop {
            let Some(top) = stack.last_mut() else {
                return Ok(done);
            };
            let complete = match top {
                Open::Array { values, left } => {
                    values.push(done);
                    *left -= 1;
                    *left == 0
                }
                Open::Annotation {
                    elements,
                    left,
                    name,
                    ..
                } => {
                    let Some(name) = name.take() else {
                        return Err(Error::Malformed {
                            at: ClassOffset::saturating_from(r.pos()),
                            what: "element value without a pair name",
                        });
                    };
                    elements.push(CfElementPair { name, value: done });
                    *left -= 1;
                    *left == 0
                }
            };
            if !complete {
                break;
            }
            done = match stack.pop() {
                Some(Open::Array { values, .. }) => CfElementValue::Array(values),
                Some(Open::Annotation {
                    type_descriptor,
                    elements,
                    ..
                }) => CfElementValue::Annotation(CfAnnotation {
                    type_descriptor,
                    elements,
                }),
                None => {
                    return Err(Error::Malformed {
                        at: ClassOffset::saturating_from(r.pos()),
                        what: "element value stack underflow",
                    });
                }
            };
        }
    }
}

/// The bytes that the arrays and annotations of `open` still need after
/// the element each of them is reading: the smallest size of every element
/// still to come.
fn owed(open: &[Open<'_>]) -> usize {
    open.iter()
        .map(|o| {
            let (left, min) = match o {
                Open::Array { left, .. } => (*left, MIN_ELEMENT_VALUE),
                Open::Annotation { left, .. } => (*left, MIN_PAIR),
            };
            left.saturating_sub(1).saturating_mul(min)
        })
        .fold(0, usize::saturating_add)
}

/// The capacity to reserve for an array or annotation of `count` elements
/// of at least `min` bytes each, opened inside the arrays and annotations
/// of `open`: `count` itself, once the elements are checked to fit in the
/// window together with what `open` still needs.
///
/// A container whose elements cannot fit is malformed whatever follows, so
/// it fails here, before anything is reserved for it, with the error a read
/// of all those bytes would give ([`Error::AttributeOverrun`]). Counting the
/// bytes the enclosing containers are owed keeps the capacity of all the
/// open containers, summed, within what the remaining bytes can hold, rather
/// than each container reserving against the same bytes.
fn reserve(r: &Reader<'_>, open: &[Open<'_>], count: usize, min: usize) -> Result<usize> {
    r.require(count.saturating_mul(min).saturating_add(owed(open)))?;
    Ok(count)
}

/// Reads the tag of one element value and its fixed operands, inside the
/// open arrays and annotations `open`.
fn read_step<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
    open: &[Open<'a>],
) -> Result<Step<'a>> {
    let depth = open.len();
    let at = r.pos();
    let tag = r.u8()?;
    if let Some(kind) = CfConstTag::from_u8(tag) {
        let index_at = r.pos();
        let index = CpIndex(r.u16()?);
        let want = kind.pool_tag();
        let value = pool.value_at(index, index_at, &[want], want.name())?;
        return Ok(Step::Done(CfElementValue::Const {
            tag: kind,
            index,
            value,
        }));
    }
    match tag {
        b'e' => {
            let type_at = r.pos();
            let type_descriptor = pool.utf8_at(CpIndex(r.u16()?), type_at)?;
            let name_at = r.pos();
            let const_name = pool.utf8_at(CpIndex(r.u16()?), name_at)?;
            Ok(Step::Done(CfElementValue::Enum {
                type_descriptor,
                const_name,
            }))
        }
        b'c' => {
            let index_at = r.pos();
            let return_descriptor = pool.utf8_at(CpIndex(r.u16()?), index_at)?;
            Ok(Step::Done(CfElementValue::Class { return_descriptor }))
        }
        b'@' | b'[' => {
            if depth >= MAX_ELEMENT_DEPTH {
                return Err(Error::TooDeep {
                    at: ClassOffset::saturating_from(at),
                    limit: MAX_ELEMENT_DEPTH,
                });
            }
            if tag == b'@' {
                let type_at = r.pos();
                let type_descriptor = pool.utf8_at(CpIndex(r.u16()?), type_at)?;
                let count = usize::from(r.u16()?);
                if count == 0 {
                    return Ok(Step::Done(CfElementValue::Annotation(CfAnnotation {
                        type_descriptor,
                        elements: Vec::new(),
                    })));
                }
                return Ok(Step::Open(Open::Annotation {
                    type_descriptor,
                    elements: Vec::with_capacity(reserve(r, open, count, MIN_PAIR)?),
                    left: count,
                    name: None,
                }));
            }
            let count = usize::from(r.u16()?);
            if count == 0 {
                return Ok(Step::Done(CfElementValue::Array(Vec::new())));
            }
            Ok(Step::Open(Open::Array {
                values: Vec::with_capacity(reserve(r, open, count, MIN_ELEMENT_VALUE)?),
                left: count,
            }))
        }
        _ => Err(Error::BadElementTag {
            at: ClassOffset::saturating_from(at),
            tag,
        }),
    }
}
