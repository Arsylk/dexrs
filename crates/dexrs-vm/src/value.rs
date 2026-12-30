//! Evaluator values (`docs/DEOBF.md` §5.1) and the heap they point into.
//!
//! An [`EvalValue`] is what one SSA value or register holds while the evaluator runs: a
//! 32- or 64-bit pattern (the operation that reads it decides whether it is an `int` or a
//! `float`, a `long` or a `double`, as Dalvik registers are untyped), `null`, a reference to
//! a heap object, a `Class` value, an opaque value, or a parity-only value. Strings, arrays,
//! scratch objects, boxes, builders and the other JDK objects of §3 live in a [`Heap`] that
//! belongs to one evaluation: arrays are held by reference there, so a callee that writes an
//! array writes the caller's.
//!
//! Values cross the evaluator's boundary in the value form of `dexrs_plugin`
//! ([`WireValue`]): [`Heap::import`] builds a fresh heap value from one, and [`Heap::export`]
//! turns a heap value back into one when the value is representable (§6.3).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_model::FieldId;
use dexrs_plugin::{BuildStep, MemberRef, WireArray, WireValue};

use crate::refusal::{EvalResult, Reason, refuse};

/// A heap object of one evaluation: an index into its [`Heap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjId(pub u32);

/// An opaque value of one evaluation: an index into its table of opaque values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpaqueId(pub u32);

/// One evaluator value (`docs/DEOBF.md` §5.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EvalValue {
    /// A 32-bit pattern: an `int`, a `float`'s bits, a `boolean`, `byte`, `char` or `short`.
    /// A `0` used as a reference is `null` ([`is_null`](Self::is_null)).
    I32(i32),
    /// A 64-bit pattern: a `long` or a `double`'s bits.
    I64(i64),
    /// `null`.
    Null,
    /// A heap object: a string, array, scratch object, box or JDK object.
    Ref(ObjId),
    /// A `Class` value, by the descriptor of the class it denotes (`I` for `int.class`).
    Class(Rc<str>),
    /// An opaque value (§5.1): an argument or receiver the caller's IR does not prove
    /// constant, or a framework static the evaluator does not model.
    Opaque(OpaqueId),
    /// A parity-only value (§4.8): its parity when known. It never leaves the evaluator.
    Par(Option<bool>),
}

impl EvalValue {
    /// Whether the value is `null`, the integer `0` included (a `const 0` used as a
    /// reference).
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null | Self::I32(0))
    }

    /// The 32-bit pattern, if the value is one.
    #[must_use]
    pub const fn as_i32(&self) -> Option<i32> {
        match self {
            Self::I32(v) => Some(*v),
            _ => None,
        }
    }

    /// The 64-bit pattern, if the value is one.
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I64(v) => Some(*v),
            _ => None,
        }
    }

    /// A `float` as its bits.
    #[must_use]
    pub const fn float(v: f32) -> Self {
        Self::I32(v.to_bits() as i32)
    }

    /// A `double` as its bits.
    #[must_use]
    pub const fn double(v: f64) -> Self {
        Self::I64(v.to_bits() as i64)
    }

    /// A `boolean`.
    #[must_use]
    pub const fn boolean(v: bool) -> Self {
        Self::I32(v as i32)
    }
}

/// The primitive kind a box holds (`docs/DEOBF.md` §5.1: boxes keep their wrapper type).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoxKind {
    /// `java.lang.Boolean`.
    Boolean,
    /// `java.lang.Byte`.
    Byte,
    /// `java.lang.Character`.
    Char,
    /// `java.lang.Short`.
    Short,
    /// `java.lang.Integer`.
    Int,
    /// `java.lang.Long`.
    Long,
    /// `java.lang.Float`.
    Float,
    /// `java.lang.Double`.
    Double,
}

impl BoxKind {
    /// Every kind.
    pub const ALL: [Self; 8] = [
        Self::Boolean,
        Self::Byte,
        Self::Char,
        Self::Short,
        Self::Int,
        Self::Long,
        Self::Float,
        Self::Double,
    ];

    /// The wrapper class's descriptor.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Boolean => "Ljava/lang/Boolean;",
            Self::Byte => "Ljava/lang/Byte;",
            Self::Char => "Ljava/lang/Character;",
            Self::Short => "Ljava/lang/Short;",
            Self::Int => "Ljava/lang/Integer;",
            Self::Long => "Ljava/lang/Long;",
            Self::Float => "Ljava/lang/Float;",
            Self::Double => "Ljava/lang/Double;",
        }
    }

    /// The primitive's descriptor.
    #[must_use]
    pub const fn prim(self) -> &'static str {
        match self {
            Self::Boolean => "Z",
            Self::Byte => "B",
            Self::Char => "C",
            Self::Short => "S",
            Self::Int => "I",
            Self::Long => "J",
            Self::Float => "F",
            Self::Double => "D",
        }
    }

    /// The kind whose wrapper class is `desc`.
    #[must_use]
    pub fn of_class(desc: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.class() == desc)
    }

    /// The kind whose primitive is `desc`.
    #[must_use]
    pub fn of_prim(desc: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.prim() == desc)
    }

    /// Whether the value is held in 64 bits.
    #[must_use]
    pub const fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

/// The element kind and storage of an array.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArrData {
    /// `boolean[]`.
    Z(Vec<bool>),
    /// `byte[]`.
    B(Vec<i8>),
    /// `char[]`.
    C(Vec<u16>),
    /// `short[]`.
    S(Vec<i16>),
    /// `int[]`.
    I(Vec<i32>),
    /// `long[]`.
    J(Vec<i64>),
    /// `float[]`, as bits.
    F(Vec<u32>),
    /// `double[]`, as bits.
    D(Vec<u64>),
    /// An array of references.
    L(Vec<EvalValue>),
}

impl ArrData {
    /// The number of elements.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Z(v) => v.len(),
            Self::B(v) => v.len(),
            Self::C(v) => v.len(),
            Self::S(v) => v.len(),
            Self::I(v) => v.len(),
            Self::J(v) => v.len(),
            Self::F(v) => v.len(),
            Self::D(v) => v.len(),
            Self::L(v) => v.len(),
        }
    }

    /// Whether the array is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A zeroed array of `len` elements for the array type `desc`, `None` when `desc` is no
    /// array descriptor.
    #[must_use]
    pub fn zeroed(desc: &str, len: usize) -> Option<Self> {
        Some(match desc.strip_prefix('[')? {
            "Z" => Self::Z(vec![false; len]),
            "B" => Self::B(vec![0; len]),
            "C" => Self::C(vec![0; len]),
            "S" => Self::S(vec![0; len]),
            "I" => Self::I(vec![0; len]),
            "J" => Self::J(vec![0; len]),
            "F" => Self::F(vec![0; len]),
            "D" => Self::D(vec![0; len]),
            c if c.starts_with('L') || c.starts_with('[') => Self::L(vec![EvalValue::Null; len]),
            _ => return None,
        })
    }

    /// Element `i` as an evaluator value: narrow kinds widen to `int` as `aget` reads them.
    #[must_use]
    pub fn get(&self, i: usize) -> Option<EvalValue> {
        Some(match self {
            Self::Z(v) => EvalValue::I32(i32::from(*v.get(i)?)),
            Self::B(v) => EvalValue::I32(i32::from(*v.get(i)?)),
            Self::C(v) => EvalValue::I32(i32::from(*v.get(i)?)),
            Self::S(v) => EvalValue::I32(i32::from(*v.get(i)?)),
            Self::I(v) => EvalValue::I32(*v.get(i)?),
            Self::J(v) => EvalValue::I64(*v.get(i)?),
            Self::F(v) => EvalValue::I32(*v.get(i)? as i32),
            Self::D(v) => EvalValue::I64(*v.get(i)? as i64),
            Self::L(v) => v.get(i)?.clone(),
        })
    }

    /// Stores `value` at `i`, narrowing as `aput` does; `false` when `i` is out of bounds or
    /// the value is not of the array's kind.
    pub fn set(&mut self, i: usize, value: EvalValue) -> bool {
        match (self, value) {
            (Self::Z(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x & 1 != 0).is_some(),
            (Self::B(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x as i8).is_some(),
            (Self::C(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x as u16).is_some(),
            (Self::S(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x as i16).is_some(),
            (Self::I(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x).is_some(),
            (Self::J(v), EvalValue::I64(x)) => v.get_mut(i).map(|s| *s = x).is_some(),
            (Self::F(v), EvalValue::I32(x)) => v.get_mut(i).map(|s| *s = x as u32).is_some(),
            (Self::D(v), EvalValue::I64(x)) => v.get_mut(i).map(|s| *s = x as u64).is_some(),
            (Self::L(v), x) => v
                .get_mut(i)
                .map(|s| *s = if x.is_null() { EvalValue::Null } else { x })
                .is_some(),
            _ => false,
        }
    }

    /// The elements `from..to` as a new array of the same kind.
    #[must_use]
    pub fn slice(&self, from: usize, to: usize) -> Option<Self> {
        Some(match self {
            Self::Z(v) => Self::Z(v.get(from..to)?.to_vec()),
            Self::B(v) => Self::B(v.get(from..to)?.to_vec()),
            Self::C(v) => Self::C(v.get(from..to)?.to_vec()),
            Self::S(v) => Self::S(v.get(from..to)?.to_vec()),
            Self::I(v) => Self::I(v.get(from..to)?.to_vec()),
            Self::J(v) => Self::J(v.get(from..to)?.to_vec()),
            Self::F(v) => Self::F(v.get(from..to)?.to_vec()),
            Self::D(v) => Self::D(v.get(from..to)?.to_vec()),
            Self::L(v) => Self::L(v.get(from..to)?.to_vec()),
        })
    }

    /// The same kind with `len` elements: the first `min(len, self.len())` copied, the rest
    /// zero (`Arrays.copyOf`).
    #[must_use]
    pub fn resized(&self, len: usize) -> Self {
        fn grow<T: Clone>(v: &[T], len: usize, zero: T) -> Vec<T> {
            let mut out: Vec<T> = v.iter().take(len).cloned().collect();
            out.resize(len, zero);
            out
        }
        match self {
            Self::Z(v) => Self::Z(grow(v, len, false)),
            Self::B(v) => Self::B(grow(v, len, 0)),
            Self::C(v) => Self::C(grow(v, len, 0)),
            Self::S(v) => Self::S(grow(v, len, 0)),
            Self::I(v) => Self::I(grow(v, len, 0)),
            Self::J(v) => Self::J(grow(v, len, 0)),
            Self::F(v) => Self::F(grow(v, len, 0)),
            Self::D(v) => Self::D(grow(v, len, 0)),
            Self::L(v) => Self::L(grow(v, len, EvalValue::Null)),
        }
    }

    /// Whether the two arrays hold elements of the same kind.
    #[must_use]
    pub fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// Where an array of the heap comes from (`docs/DEOBF.md` §5.3, §5.5, §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// The evaluation allocated it.
    Fresh,
    /// A copy of the contents §5.5 knows of a local array of the caller's IR, entering as
    /// argument `slot` of the evaluated root call. A callee may write it only when
    /// `writable` (the caller does not use the array after the call except through the
    /// call's result, §5.5).
    Arg {
        /// The argument's position, the receiver first for an instance call.
        slot: u16,
        /// Whether a callee may write it.
        writable: bool,
    },
    /// A static table the facts reconstructed (§4.5), or an element array of one: never
    /// written.
    Static(FieldId),
    /// An array that existed before the evaluation by some other path (a frozen
    /// singleton's field): never written.
    Foreign,
}

impl Origin {
    /// Whether the evaluation may write the array.
    #[must_use]
    pub const fn writable(self) -> bool {
        matches!(self, Self::Fresh | Self::Arg { writable: true, .. })
    }
}

/// An array of the heap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayObj {
    /// The array type's descriptor (`[B`, `[Ljava/lang/String;`): the component type its
    /// `new-array` or `filled-new-array` names, kept for stores and casts (§5.1).
    pub ty: Rc<str>,
    /// The elements.
    pub data: ArrData,
    /// Where it comes from.
    pub origin: Origin,
}

/// A scratch object (§5.1): an instance of a program class the evaluator allocated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScratchObj {
    /// The class's descriptor.
    pub class: Rc<str>,
    /// The fields stored so far, by field reference; a field never stored reads as its
    /// type's default.
    pub fields: BTreeMap<FieldId, EvalValue>,
}

/// A `MessageDigest` algorithm the evaluator runs (`docs/DEOBF.md` §3.2: pure-Rust MD5 and
/// SHA-1, plus SHA-2 through `sha2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DigestAlg {
    /// `MD5` (RFC 1321).
    Md5,
    /// `SHA-1` (FIPS 180-4).
    Sha1,
    /// `SHA-224`.
    Sha224,
    /// `SHA-256`.
    Sha256,
    /// `SHA-384`.
    Sha384,
    /// `SHA-512`.
    Sha512,
    /// `SHA-512/224`.
    Sha512_224,
    /// `SHA-512/256`.
    Sha512_256,
}

/// A `java.util.zip.Checksum` algorithm modelled in Rust (`CRC32` or `Adler32`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChecksumKind {
    /// IEEE 802.3 CRC-32 (`java.util.zip.CRC32`).
    Crc32,
    /// RFC 1950 Adler-32 (`java.util.zip.Adler32`).
    Adler32,
}

impl ChecksumKind {
    /// The initial 32-bit checksum state after construction or `reset()`.
    #[must_use]
    pub const fn initial(self) -> u32 {
        match self {
            Self::Crc32 => 0,
            Self::Adler32 => 1,
        }
    }

    /// The class descriptor of this checksum implementation.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::Crc32 => "Ljava/util/zip/CRC32;",
            Self::Adler32 => "Ljava/util/zip/Adler32;",
        }
    }
}

/// One of the six charsets of `docs/DEOBF.md` §3.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CharsetKind {
    /// `UTF-8`.
    Utf8,
    /// `UTF-16`: big-endian, with a byte-order mark written on encode and honoured on decode.
    Utf16,
    /// `UTF-16BE`.
    Utf16Be,
    /// `UTF-16LE`.
    Utf16Le,
    /// `ISO-8859-1`.
    Latin1,
    /// `US-ASCII`.
    Ascii,
}

impl CharsetKind {
    /// The canonical name, as `Charset.name()` returns it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16 => "UTF-16",
            Self::Utf16Be => "UTF-16BE",
            Self::Utf16Le => "UTF-16LE",
            Self::Latin1 => "ISO-8859-1",
            Self::Ascii => "US-ASCII",
        }
    }
}

/// The variant of a `java.util.Base64` encoder or decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum B64Variant {
    /// `getEncoder()`, `getDecoder()`: RFC 4648 basic.
    Basic,
    /// `getUrlEncoder()`, `getUrlDecoder()`: RFC 4648 URL and filename safe.
    Url,
    /// `getMimeEncoder()`, `getMimeDecoder()`: RFC 2045, lines of 76 with CRLF.
    Mime,
}

/// The member a reflective handle of the evaluation resolved to (`docs/DEOBF.md` §8.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MemberHandle {
    /// A `java.lang.reflect.Method`.
    Method(crate::reflect::ReflectMethod),
    /// A `java.lang.reflect.Constructor`.
    Constructor(crate::reflect::ReflectMethod),
    /// A `java.lang.reflect.Field`.
    Field(crate::reflect::ReflectField),
}

/// A heap object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Obj {
    /// A `java.lang.String`, as UTF-16 code units.
    Str(Rc<[u16]>),
    /// An array.
    Array(ArrayObj),
    /// A scratch object.
    Scratch(ScratchObj),
    /// A `new-instance` of a modelled framework class whose constructor has not run yet.
    Uninit(Rc<str>),
    /// A `StringBuilder` (`buffer` false) or `StringBuffer` (true).
    Builder {
        /// Whether it is a `StringBuffer`.
        buffer: bool,
        /// Its contents.
        text: Vec<u16>,
    },
    /// A box, keeping its wrapper type; the value as a 64-bit pattern (sign-extended for
    /// the narrow kinds, the bits for `float` and `double`).
    Boxed(BoxKind, i64),
    /// A seeded `java.util.Random`: its 48-bit state.
    Random(i64),
    /// A `MessageDigest`: its algorithm, the name it was requested by, and the bytes fed
    /// since the last reset.
    Digest {
        /// The algorithm.
        alg: DigestAlg,
        /// The name `getInstance` was given, which `getAlgorithm` returns.
        name: Rc<[u16]>,
        /// The input so far.
        data: Vec<u8>,
    },
    /// A `java.nio.charset.Charset`.
    Charset(CharsetKind),
    /// A `java.util.Locale`, by its language and country joined by `_` (`en_US`; `en` for
    /// `Locale.ENGLISH`, `""` for `Locale.ROOT`).
    Locale(Rc<str>),
    /// A `java.util.Base64.Encoder`.
    B64Encoder {
        /// The alphabet and line rule.
        variant: B64Variant,
        /// Whether it pads.
        padding: bool,
    },
    /// A `java.util.Base64.Decoder`.
    B64Decoder(B64Variant),
    /// A `java.nio.ByteBuffer` wrapping a byte array (big-endian), for the char-pool idiom.
    ByteBuffer {
        /// The wrapped array.
        array: ObjId,
    },
    /// A `java.nio.CharBuffer` view of a big-endian `ByteBuffer`, with its position in chars.
    CharView {
        /// The wrapped byte array.
        array: ObjId,
        /// The view's position, in chars.
        position: usize,
    },
    /// A `java.nio.ShortBuffer` / `IntBuffer` / `LongBuffer` view of a big-endian
    /// `ByteBuffer` (the same pool idiom with wider elements), with its position in elements.
    NumView {
        /// The wrapped byte array.
        array: ObjId,
        /// The view's position, in elements.
        position: usize,
        /// The element width in bytes: 2 (`short`), 4 (`int`) or 8 (`long`).
        width: u8,
    },
    /// A resolved reflective member (`docs/DEOBF.md` §8.1): a `Method`, `Constructor` or
    /// `Field` a lookup of the evaluation returned, with whether `setAccessible(true)` ran on
    /// this handle (on the evaluated path, which is the only one an evaluation follows).
    Member {
        /// The member.
        handle: MemberHandle,
        /// Whether `setAccessible(true)` ran on it last (`setAccessible(false)` clears it).
        accessible: bool,
    },
    /// A JDK object whose members are the JVM helper's (`docs/DEOBF.md` §3.4): a `Cipher`, a
    /// `Mac` or a `MessageDigest` of a non-SHA-2 algorithm, a `SecretKeySpec`, an
    /// `IvParameterSpec`, a `GCMParameterSpec`, a `BigInteger`, a `BigDecimal`, a
    /// `RoundingMode`, described by the calls that build it (its recipe), each of which the
    /// helper answered or an imported value named (the helper checks every step again when a
    /// call sends the recipe). A call on it sends the recipe; a `void` step on it the helper
    /// answered is appended to the recipe in place, so every alias sees it.
    Recipe {
        /// The object's class, a descriptor.
        ty: Rc<str>,
        /// The calls that build it, in order: the first creates it (a constructor, a static
        /// factory or a static field read), each later one is called on it.
        build: Vec<dexrs_plugin::BuildStep>,
    },
    /// A JVM `Throwable` / `Exception` instance (`docs/VM.md` §2): created by runtime traps,
    /// explicit `new Exception(...)`, or `SessionReply::Threw`.
    Exception {
        /// The exception's class descriptor (for example `Ljava/lang/NullPointerException;`).
        class: Box<str>,
        /// Optional detail message (`Throwable.getMessage()`).
        message: Option<Box<str>>,
        /// Whether `message` is guaranteed identical across all ART versions (`true` for
        /// explicitly DEX-constructed exceptions; `false` for VM/JDK-synthesized runtime
        /// traps whose messages vary across ART releases).
        message_known: bool,
        /// Optional cause (`Throwable.getCause()` / `InvocationTargetException.getTargetException()`).
        cause: Option<ObjId>,
        /// Captured stack trace at creation time (innermost frame first, Java convention).
        stack: Vec<crate::stack::StackFrame>,
    },
    /// Synthetic `java.lang.Thread` sentinel returned by `Thread.currentThread()`.
    Thread,
    /// Synthetic `java.lang.StackTraceElement` instance.
    StackTraceElement(crate::stack::StackFrame),
    /// A session-scoped handle to a live object held inside an open Protocol v2 `JdkSession`
    /// (`docs/VM.md` §3–§4).
    Remote {
        /// Handle identifier scoped to the open session.
        handle: u64,
        /// The object's runtime class descriptor (for example `Ljava/io/ByteArrayInputStream;`).
        class: Box<str>,
    },
    /// Pure-Rust `java.io.ByteArrayInputStream` state.
    ByteArrayStream {
        /// Underlying byte buffer.
        bytes: Rc<[u8]>,
        /// Current read position.
        pos: usize,
    },
    /// Pure-Rust `java.io.ByteArrayOutputStream` buffer.
    ByteArrayOut(Vec<u8>),
    /// Pure-Rust `java.io.DataInputStream` wrapping immutable backing bytes.
    DataInputStream {
        /// Backing byte buffer.
        bytes: Rc<[u8]>,
        /// Current read position.
        pos: usize,
        /// Whether the stream has been closed.
        closed: bool,
    },
    /// Pure-Rust `java.io.BufferedInputStream` wrapping immutable backing bytes.
    BufferedInputStream {
        /// Backing byte buffer.
        bytes: Rc<[u8]>,
        /// Current read position.
        pos: usize,
        /// Whether the stream has been closed.
        closed: bool,
    },
    /// A pure-Rust `java.util.zip.CRC32` or `java.util.zip.Adler32` instance.
    Checksum {
        /// The checksum algorithm (`CRC32` or `Adler32`).
        kind: ChecksumKind,
        /// Running unsigned 32-bit checksum state (`0` initially for CRC-32, `1` for Adler-32).
        state: u32,
    },
}

/// The JVM helper's classes that are the run-time class of every object it holds as one, here
/// and on Android: concrete classes no whitelisted member returns a subclass of. The helper
/// names an object by its most specific public whitelisted class, so an implementation class
/// goes by its abstract class or interface (`MessageDigest`, `SecretKey`, `InputStream`,
/// `Set`): those, and any class not listed, are not exact.
const EXACT_HELPER_CLASSES: [&str; 45] = [
    "Ljava/io/BufferedInputStream;",
    "Ljava/io/BufferedReader;",
    "Ljava/io/ByteArrayInputStream;",
    "Ljava/io/ByteArrayOutputStream;",
    "Ljava/io/DataInputStream;",
    "Ljava/io/DataOutputStream;",
    "Ljava/io/InputStreamReader;",
    "Ljava/io/OutputStreamWriter;",
    "Ljava/io/StringReader;",
    "Ljava/io/StringWriter;",
    "Ljava/math/BigDecimal;",
    "Ljava/math/BigInteger;",
    "Ljava/math/RoundingMode;",
    "Ljava/security/KeyFactory;",
    "Ljava/security/spec/PKCS8EncodedKeySpec;",
    "Ljava/security/spec/X509EncodedKeySpec;",
    "Ljava/util/ArrayDeque;",
    "Ljava/util/ArrayList;",
    "Ljava/util/BitSet;",
    "Ljava/util/HashMap;",
    "Ljava/util/HashSet;",
    "Ljava/util/LinkedHashMap;",
    "Ljava/util/LinkedHashSet;",
    "Ljava/util/LinkedList;",
    "Ljava/util/Locale;",
    "Ljava/util/TreeMap;",
    "Ljava/util/regex/Matcher;",
    "Ljava/util/regex/Pattern;",
    "Ljava/util/zip/Adler32;",
    "Ljava/util/zip/CRC32;",
    "Ljava/util/zip/Deflater;",
    "Ljava/util/zip/DeflaterOutputStream;",
    "Ljava/util/zip/GZIPInputStream;",
    "Ljava/util/zip/GZIPOutputStream;",
    "Ljava/util/zip/Inflater;",
    "Ljava/util/zip/InflaterInputStream;",
    "Ljava/util/zip/ZipEntry;",
    "Ljava/util/zip/ZipInputStream;",
    "Ljavax/crypto/Cipher;",
    "Ljavax/crypto/Mac;",
    "Ljavax/crypto/SecretKeyFactory;",
    "Ljavax/crypto/spec/GCMParameterSpec;",
    "Ljavax/crypto/spec/IvParameterSpec;",
    "Ljavax/crypto/spec/PBEKeySpec;",
    "Ljavax/crypto/spec/SecretKeySpec;",
];

impl Obj {
    /// Whether [`class`](Self::class) is the object's run-time class on every release, so
    /// that `getClass()` may give it: not for a `MessageDigest`, `Charset`, `ByteBuffer` or
    /// `CharBuffer`, whose class is abstract and whose run-time class an implementation
    /// subclass that varies with the release and the provider, nor for a helper object unless
    /// its own class's constructor built it or its class is one of [`EXACT_HELPER_CLASSES`].
    #[must_use]
    pub fn class_is_exact(&self) -> bool {
        match self {
            Self::Digest { .. }
            | Self::Charset(_)
            | Self::ByteBuffer { .. }
            | Self::CharView { .. }
            | Self::NumView { .. } => false,
            Self::Recipe { ty, build } => {
                EXACT_HELPER_CLASSES.contains(&&**ty)
                    || build
                        .first()
                        .is_some_and(|s| &*s.member.name == "<init>" && *s.member.class == **ty)
            }
            Self::Remote { class, .. } => EXACT_HELPER_CLASSES.contains(&&**class),
            Self::Str(_)
            | Self::Array(_)
            | Self::Scratch(_)
            | Self::Uninit(_)
            | Self::Builder { .. }
            | Self::Boxed(..)
            | Self::Random(_)
            | Self::Locale(_)
            | Self::B64Encoder { .. }
            | Self::B64Decoder(_)
            | Self::Member { .. }
            | Self::Exception { .. }
            | Self::Thread
            | Self::StackTraceElement(_)
            | Self::ByteArrayStream { .. }
            | Self::ByteArrayOut(_)
            | Self::DataInputStream { .. }
            | Self::BufferedInputStream { .. }
            | Self::Checksum { .. } => true,
        }
    }

    /// The descriptor of the object's run-time class.
    #[must_use]
    pub fn class(&self) -> Rc<str> {
        let fixed = match self {
            Self::Str(_) => "Ljava/lang/String;",
            Self::Array(a) => return Rc::clone(&a.ty),
            Self::Scratch(s) => return Rc::clone(&s.class),
            Self::Uninit(c) => return Rc::clone(c),
            Self::Builder { buffer: false, .. } => "Ljava/lang/StringBuilder;",
            Self::Builder { buffer: true, .. } => "Ljava/lang/StringBuffer;",
            Self::Boxed(k, _) => k.class(),
            Self::Random(_) => "Ljava/util/Random;",
            Self::Digest { .. } => "Ljava/security/MessageDigest;",
            Self::Charset(_) => "Ljava/nio/charset/Charset;",
            Self::Locale(_) => "Ljava/util/Locale;",
            Self::B64Encoder { .. } => "Ljava/util/Base64$Encoder;",
            Self::B64Decoder(_) => "Ljava/util/Base64$Decoder;",
            Self::ByteBuffer { .. } => "Ljava/nio/ByteBuffer;",
            Self::CharView { .. } => "Ljava/nio/CharBuffer;",
            Self::NumView { width: 2, .. } => "Ljava/nio/ShortBuffer;",
            Self::NumView { width: 4, .. } => "Ljava/nio/IntBuffer;",
            Self::NumView { .. } => "Ljava/nio/LongBuffer;",
            Self::Recipe { ty, .. } => return Rc::clone(ty),
            Self::Member { handle, .. } => match handle {
                MemberHandle::Method(_) => "Ljava/lang/reflect/Method;",
                MemberHandle::Constructor(_) => "Ljava/lang/reflect/Constructor;",
                MemberHandle::Field(_) => "Ljava/lang/reflect/Field;",
            },
            Self::Exception { class, .. } | Self::Remote { class, .. } => {
                return Rc::from(&**class);
            }
            Self::Thread => "Ljava/lang/Thread;",
            Self::StackTraceElement(_) => "Ljava/lang/StackTraceElement;",
            Self::ByteArrayStream { .. } => "Ljava/io/ByteArrayInputStream;",
            Self::ByteArrayOut(_) => "Ljava/io/ByteArrayOutputStream;",
            Self::DataInputStream { .. } => "Ljava/io/DataInputStream;",
            Self::BufferedInputStream { .. } => "Ljava/io/BufferedInputStream;",
            Self::Checksum { kind, .. } => kind.class(),
        };
        Rc::from(fixed)
    }
}

/// Exception metadata (`class`, `message`, `message_known`, `cause`, `stack`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionInfo {
    /// Exception class descriptor (for example `Ljava/lang/NullPointerException;`).
    pub class: Box<str>,
    /// Optional detail message (`Throwable.getMessage()`).
    pub message: Option<Box<str>>,
    /// Whether `message` is guaranteed identical across all ART versions.
    pub message_known: bool,
    /// Optional cause (`Throwable.getCause()` / `InvocationTargetException.getTargetException()`).
    pub cause: Option<ObjId>,
    /// Captured stack trace at creation time (innermost frame first, Java convention).
    pub stack: Vec<crate::stack::StackFrame>,
}

/// Exception metadata attached to a program exception subclass represented as [`Obj::Scratch`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct ScratchExceptionMeta {
    message: Option<Box<str>>,
    message_known: bool,
    cause: Option<ObjId>,
    stack: Vec<crate::stack::StackFrame>,
}

/// The objects of one evaluation, with a bound on the elements they hold.
#[derive(Debug, Default)]
pub struct Heap {
    objects: Vec<Obj>,
    elements: usize,
    limit: usize,
    /// The root argument slots whose writable array copy [`array_mut`](Self::array_mut)
    /// handed out for writing since the last [`take_written`](Self::take_written).
    written: BTreeSet<u16>,
    /// Optional exception metadata attached to program exception subclasses represented as
    /// [`Obj::Scratch`].
    exception_meta: BTreeMap<ObjId, ScratchExceptionMeta>,
    /// Whether boxes have the identity they have on Android ([`share_boxes`](Self::share_boxes)).
    shares_boxes: bool,
    /// The boxes `valueOf` shares, by what they hold.
    box_cache: BTreeMap<(BoxKind, i64), ObjId>,
    /// Boxes that came in as values, which do not tell whether `valueOf` shares them.
    imported_boxes: BTreeSet<ObjId>,
    /// Arrays exported across the JNI bridge whose mutations must be pushed on the next crossing.
    watched_arrays: BTreeSet<ObjId>,
    /// Subset of `watched_arrays` mutated via [`array_mut`](Self::array_mut) since last drain.
    dirty_watched_arrays: BTreeSet<ObjId>,
    /// Backing `byte[]` IDs of bridged direct buffers (`RegionTable`).
    region_arrays: BTreeSet<ObjId>,
    /// Subset of `region_arrays` mutated outside exact byte-range buffer helpers since last drain.
    dirty_region_arrays: BTreeSet<ObjId>,
}

/// The most array elements and string code units one evaluation's heap holds (a bound on
/// memory, which fuel alone does not give: one `new-array` instruction can ask for 2^22
/// elements).
pub const HEAP_LIMIT: usize = 1 << 24;

/// The most array elements and string code units one [`Heap::export`] produces. An array
/// is exported at most once (a second path to it refuses, see [`Heap::export`]), so only a
/// string shared by many arrays can make an export larger than the heap; this bounds it.
pub const EXPORT_LIMIT: usize = HEAP_LIMIT;

/// What [`Heap::export_bounded`] produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exported {
    /// The value form, and the array elements and string code units it holds (each
    /// counted once per occurrence, the shared strings included).
    Value(WireValue, usize),
    /// The value is not representable (§6.3), or holds an array reachable by two paths.
    Unrepresentable,
    /// The value form would hold more than the limit's elements and code units.
    OverLimit,
}

impl Heap {
    /// An empty heap bounded by [`HEAP_LIMIT`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_limit(HEAP_LIMIT)
    }

    /// An empty heap holding at most `limit` elements.
    #[must_use]
    pub fn with_limit(limit: usize) -> Self {
        Self {
            objects: Vec::new(),
            elements: 0,
            limit,
            written: BTreeSet::new(),
            exception_meta: BTreeMap::new(),
            shares_boxes: false,
            box_cache: BTreeMap::new(),
            imported_boxes: BTreeSet::new(),
            watched_arrays: BTreeSet::new(),
            dirty_watched_arrays: BTreeSet::new(),
            region_arrays: BTreeSet::new(),
            dirty_region_arrays: BTreeSet::new(),
        }
    }

    /// Marks `id` as watched for bridge/region synchronization (no-op overhead when none exist).
    pub fn watch_array(&mut self, id: ObjId) {
        self.watched_arrays.insert(id);
    }

    /// Drains watched array IDs mutated since the last drain, in deterministic `ObjId` order.
    pub fn take_dirty_watched_arrays(&mut self) -> BTreeSet<ObjId> {
        std::mem::take(&mut self.dirty_watched_arrays)
    }

    /// Whether `id` is currently watched.
    #[must_use]
    pub fn is_watched_array(&self, id: ObjId) -> bool {
        !self.watched_arrays.is_empty() && self.watched_arrays.contains(&id)
    }

    /// Marks `id` dirty if it is watched (used by writes that bypass `array_mut`).
    pub fn mark_watched_array_dirty(&mut self, id: ObjId) {
        if !self.watched_arrays.is_empty() && self.watched_arrays.contains(&id) {
            self.dirty_watched_arrays.insert(id);
        }
    }

    /// Clears all watched/dirty array tracking (e.g. on `reloadStage2()`).
    pub fn clear_watched_arrays(&mut self) {
        self.watched_arrays.clear();
        self.dirty_watched_arrays.clear();
    }

    /// Marks `id` as the backing `byte[]` of a bridged direct-buffer region.
    pub fn watch_region_array(&mut self, id: ObjId) {
        self.region_arrays.insert(id);
    }

    /// Drains backing `byte[]` IDs mutated via generic array writes (not exact buffer helpers).
    pub fn take_dirty_region_arrays(&mut self) -> BTreeSet<ObjId> {
        std::mem::take(&mut self.dirty_region_arrays)
    }

    /// Clears all region backing array tracking (e.g. on `reloadStage2()`).
    pub fn clear_region_arrays(&mut self) {
        self.region_arrays.clear();
        self.dirty_region_arrays.clear();
    }

    /// From now on [`boxed`](Self::boxed) gives the boxes `valueOf` shares on Android, one object
    /// each, so that `==` of two boxes has an answer. For the sandbox: an exact fold does not
    /// know the identity of the boxes it is given.
    pub fn share_boxes(&mut self) {
        self.shares_boxes = true;
    }

    /// The box `valueOf` gives: the shared one of a value every release shares
    /// ([`box_cached`](crate::platform::box_cached)), a new one otherwise.
    ///
    /// # Errors
    ///
    /// [`Reason::Size`] past the heap's bound.
    pub fn boxed(&mut self, kind: BoxKind, bits: i64) -> EvalResult<EvalValue> {
        let shared = self.shares_boxes
            && crate::platform::box_cached(kind, bits, crate::platform::SHORT_LONG_CACHE_FROM);
        if let Some(&id) = self.box_cache.get(&(kind, bits)).filter(|_| shared) {
            return Ok(EvalValue::Ref(id));
        }
        let id = self.alloc(Obj::Boxed(kind, bits))?;
        if shared {
            self.box_cache.insert((kind, bits), id);
        }
        Ok(EvalValue::Ref(id))
    }

    /// Whether [`share_boxes`](Self::share_boxes) was called.
    #[must_use]
    pub fn shares_boxes(&self) -> bool {
        self.shares_boxes
    }

    /// Whether `id` is a box that came in as a value, whose identity is not known.
    #[must_use]
    pub fn is_imported_box(&self, id: ObjId) -> bool {
        self.imported_boxes.contains(&id)
    }

    /// The number of objects.
    #[must_use]
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Whether the heap holds no object.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Drops every object.
    pub fn clear(&mut self) {
        self.objects.clear();
        self.elements = 0;
        self.written.clear();
        self.exception_meta.clear();
        self.watched_arrays.clear();
        self.dirty_watched_arrays.clear();
        self.region_arrays.clear();
        self.dirty_region_arrays.clear();
    }

    /// Attaches exception metadata (`message`, `message_known`, `cause`, captured `stack`) to an
    /// [`Obj::Scratch`] representing a program exception subclass, or updates an [`Obj::Exception`]
    /// in place.
    pub fn set_exception_meta(
        &mut self,
        id: ObjId,
        message: Option<Box<str>>,
        message_known: bool,
        cause: Option<ObjId>,
        stack: Vec<crate::stack::StackFrame>,
    ) {
        if let Some(Obj::Exception {
            message: m,
            message_known: mk,
            cause: c,
            stack: s,
            ..
        }) = self.objects.get_mut(id.0 as usize)
        {
            *m = message;
            *mk = message_known;
            *c = cause;
            *s = stack;
            return;
        }
        self.exception_meta.insert(
            id,
            ScratchExceptionMeta {
                message,
                message_known,
                cause,
                stack,
            },
        );
    }

    /// Copies the scratch object `id` as `Object.clone()` does: the same class and field
    /// values, and the same `Throwable` state if it has one. `None` for any other object.
    ///
    /// # Errors
    /// The refusal of [`alloc`](Self::alloc).
    pub fn clone_scratch(&mut self, id: ObjId) -> EvalResult<Option<ObjId>> {
        let Some(obj @ Obj::Scratch(_)) = self.get(id) else {
            return Ok(None);
        };
        let copy = self.alloc(obj.clone())?;
        if let Some(meta) = self.exception_meta.get(&id).cloned() {
            self.exception_meta.insert(copy, meta);
        }
        Ok(Some(copy))
    }

    /// Returns [`ExceptionInfo`] for an [`Obj::Exception`] or a program exception
    /// [`Obj::Scratch`], or `None` for any other object.
    #[must_use]
    pub fn exception_info(&self, id: ObjId) -> Option<ExceptionInfo> {
        match self.get(id)? {
            Obj::Exception {
                class,
                message,
                message_known,
                cause,
                stack,
            } => Some(ExceptionInfo {
                class: class.clone(),
                message: message.clone(),
                message_known: *message_known,
                cause: *cause,
                stack: stack.clone(),
            }),
            Obj::Scratch(s) => {
                let meta = self.exception_meta.get(&id);
                Some(ExceptionInfo {
                    class: Box::from(&*s.class),
                    message: meta.and_then(|m| m.message.clone()),
                    message_known: meta.is_none_or(|m| m.message_known),
                    cause: meta.and_then(|m| m.cause),
                    stack: meta.map_or_else(Vec::new, |m| m.stack.clone()),
                })
            }
            _ => None,
        }
    }

    /// The root argument slots ([`Origin::Arg`] with `writable`) whose array
    /// [`array_mut`](Self::array_mut) handed out for writing since the last call, which
    /// clears them: the JDK emulations that write an array in place (`System.arraycopy`,
    /// `Arrays.fill`, `Random.nextBytes`, `CharBuffer.get`) write through it, so the
    /// evaluator records them as written arguments (§5.5).
    pub fn take_written(&mut self) -> BTreeSet<u16> {
        std::mem::take(&mut self.written)
    }

    /// Allocates `obj`.
    ///
    /// # Errors
    ///
    /// [`Reason::Size`] past the heap's element bound.
    pub fn alloc(&mut self, obj: Obj) -> EvalResult<ObjId> {
        let n = match &obj {
            Obj::Str(s) => s.len(),
            Obj::Array(a) => a.data.len(),
            Obj::Builder { text, .. } => text.len(),
            Obj::Digest { data, .. } => data.len(),
            Obj::Recipe { build, .. } => recipe_units(build).saturating_add(build.len()).max(1),
            Obj::ByteArrayStream { bytes, .. }
            | Obj::DataInputStream { bytes, .. }
            | Obj::BufferedInputStream { bytes, .. } => bytes.len().max(1),
            Obj::ByteArrayOut(buf) => buf.len().max(1),
            Obj::Exception { message, stack, .. } => message
                .as_ref()
                .map_or(0, |m| m.len())
                .saturating_add(stack.len())
                .max(1),
            _ => 1,
        };
        self.charge(n)?;
        let id = u32::try_from(self.objects.len()).map_err(|_| size())?;
        self.objects.push(obj);
        Ok(ObjId(id))
    }

    /// Counts `n` more elements against the bound (a builder or digest that grows).
    ///
    /// # Errors
    ///
    /// [`Reason::Size`] past the bound.
    pub fn charge(&mut self, n: usize) -> EvalResult<()> {
        match self.elements.checked_add(n) {
            Some(total) if total <= self.limit => {
                self.elements = total;
                Ok(())
            }
            _ => Err(size().with_message(format!(
                "heap bound: {} elements in use + {n} requested > limit {} (the sandbox heap is \
                 not garbage-collected; elements accumulate for the whole run)",
                self.elements, self.limit
            ))),
        }
    }

    /// The object `id`.
    #[must_use]
    pub fn get(&self, id: ObjId) -> Option<&Obj> {
        self.objects.get(id.0 as usize)
    }

    /// The object `id`, mutably.
    pub fn get_mut(&mut self, id: ObjId) -> Option<&mut Obj> {
        self.objects.get_mut(id.0 as usize)
    }

    /// Allocates a string.
    ///
    /// # Errors
    ///
    /// [`Reason::Size`] past the heap's bound.
    pub fn string(&mut self, units: impl Into<Rc<[u16]>>) -> EvalResult<EvalValue> {
        self.alloc(Obj::Str(units.into())).map(EvalValue::Ref)
    }

    /// Allocates a fresh array.
    ///
    /// # Errors
    ///
    /// [`Reason::Size`] past the heap's bound.
    pub fn array(&mut self, ty: &str, data: ArrData) -> EvalResult<EvalValue> {
        self.alloc(Obj::Array(ArrayObj {
            ty: Rc::from(ty),
            data,
            origin: Origin::Fresh,
        }))
        .map(EvalValue::Ref)
    }

    /// The string `v` refers to: `Ok(None)` for `null`.
    ///
    /// # Errors
    ///
    /// [`Reason::Unmodelled`] when `v` is no string.
    pub fn str_of(&self, v: &EvalValue) -> EvalResult<Option<Rc<[u16]>>> {
        match v {
            v if v.is_null() => Ok(None),
            EvalValue::Ref(id) => match self.get(*id) {
                Some(Obj::Str(s)) => Ok(Some(Rc::clone(s))),
                _ => refuse(Reason::Unmodelled, "not a string"),
            },
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque string"),
            _ => refuse(Reason::Unmodelled, "not a string"),
        }
    }

    /// The array `v` refers to: `Ok(None)` for `null`.
    ///
    /// # Errors
    ///
    /// [`Reason::Unmodelled`] when `v` is no array, [`Reason::Opaque`] when it is opaque.
    pub fn array_of(&self, v: &EvalValue) -> EvalResult<Option<&ArrayObj>> {
        match v {
            v if v.is_null() => Ok(None),
            EvalValue::Ref(id) => match self.get(*id) {
                Some(Obj::Array(a)) => Ok(Some(a)),
                _ => refuse(Reason::Unmodelled, "not an array"),
            },
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "opaque array"),
            _ => refuse(Reason::Unmodelled, "not an array"),
        }
    }

    /// The array `v` refers to, mutably, when the evaluation may write it. A writable root
    /// argument's copy is recorded as written ([`take_written`](Self::take_written)).
    ///
    /// # Errors
    ///
    /// [`Reason::Throws`] for `null`, [`Reason::Store`] for an array the evaluation may
    /// not write (§5.3), else as [`array_of`](Self::array_of).
    pub fn array_mut(&mut self, v: &EvalValue) -> EvalResult<&mut ArrayObj> {
        match v {
            v if v.is_null() => refuse(Reason::Throws, "null array"),
            EvalValue::Ref(id) => match self.objects.get_mut(id.0 as usize) {
                Some(Obj::Array(a)) if a.origin.writable() => {
                    if let Origin::Arg { slot, .. } = a.origin {
                        self.written.insert(slot);
                    }
                    if !self.watched_arrays.is_empty() && self.watched_arrays.contains(id) {
                        self.dirty_watched_arrays.insert(*id);
                    }
                    if !self.region_arrays.is_empty() && self.region_arrays.contains(id) {
                        self.dirty_region_arrays.insert(*id);
                    }
                    Ok(a)
                }
                Some(Obj::Array(_)) => refuse(Reason::Store, "array outside the evaluation"),
                _ => refuse(Reason::Unmodelled, "not an array"),
            },
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "store into opaque"),
            _ => refuse(Reason::Unmodelled, "not an array"),
        }
    }

    /// Like [`array_mut`](Self::array_mut), except the caller immediately reports the exact
    /// mutated byte range to `RegionTable`, so `dirty_region_arrays` is not set.
    pub(crate) fn array_mut_with_exact_region(
        &mut self,
        v: &EvalValue,
    ) -> EvalResult<&mut ArrayObj> {
        match v {
            v if v.is_null() => refuse(Reason::Throws, "null array"),
            EvalValue::Ref(id) => match self.objects.get_mut(id.0 as usize) {
                Some(Obj::Array(a)) if a.origin.writable() => {
                    if let Origin::Arg { slot, .. } = a.origin {
                        self.written.insert(slot);
                    }
                    if !self.watched_arrays.is_empty() && self.watched_arrays.contains(id) {
                        self.dirty_watched_arrays.insert(*id);
                    }
                    Ok(a)
                }
                Some(Obj::Array(_)) => refuse(Reason::Store, "array outside the evaluation"),
                _ => refuse(Reason::Unmodelled, "not an array"),
            },
            EvalValue::Opaque(_) => refuse(Reason::Opaque, "store into opaque"),
            _ => refuse(Reason::Unmodelled, "not an array"),
        }
    }

    /// Builds a fresh heap value from `w`: strings and arrays are new objects, a box is a
    /// new box, any other object of the value form a JDK object of the helper by its recipe
    /// ([`Obj::Recipe`]), an `unknown` is refused (callers make opaque values themselves).
    ///
    /// # Errors
    ///
    /// [`Reason::Unrepresentable`] for an object without steps, or an `unknown`;
    /// [`Reason::Size`] past the heap's bound.
    pub fn import(&mut self, w: &WireValue) -> EvalResult<EvalValue> {
        self.import_with(w, Origin::Fresh)
    }

    /// As [`import`](Self::import), every array (nested ones included) with `origin`.
    ///
    /// # Errors
    ///
    /// As [`import`](Self::import).
    pub fn import_with(&mut self, w: &WireValue, origin: Origin) -> EvalResult<EvalValue> {
        self.import_at(w, origin, 0)
    }

    fn import_at(&mut self, w: &WireValue, origin: Origin, depth: usize) -> EvalResult<EvalValue> {
        if depth > dexrs_plugin::MAX_VALUE_DEPTH {
            return refuse(Reason::Depth, "value nesting");
        }
        Ok(match w {
            WireValue::Int(v) => EvalValue::I32(*v),
            WireValue::Float(v) => EvalValue::I32(*v as i32),
            WireValue::Boolean(v) => EvalValue::I32(i32::from(*v)),
            WireValue::Char(v) => EvalValue::I32(i32::from(*v)),
            WireValue::Byte(v) => EvalValue::I32(i32::from(*v)),
            WireValue::Short(v) => EvalValue::I32(i32::from(*v)),
            WireValue::Long(v) => EvalValue::I64(*v),
            WireValue::Double(v) => EvalValue::I64(*v as i64),
            WireValue::String(units) => self.string(&units[..])?,
            WireValue::Class(ty) => EvalValue::Class(Rc::from(&**ty)),
            WireValue::Null(_) => EvalValue::Null,
            WireValue::Array(a) => {
                let data = match a {
                    WireArray::Boolean(v) => ArrData::Z(v.clone()),
                    WireArray::Byte(v) => ArrData::B(v.clone()),
                    WireArray::Char(v) => ArrData::C(v.clone()),
                    WireArray::Short(v) => ArrData::S(v.clone()),
                    WireArray::Int(v) => ArrData::I(v.clone()),
                    WireArray::Long(v) => ArrData::J(v.clone()),
                    WireArray::Float(v) => ArrData::F(v.clone()),
                    WireArray::Double(v) => ArrData::D(v.clone()),
                    WireArray::Ref { items, .. } => {
                        let mut out = Vec::with_capacity(items.len());
                        for item in items {
                            out.push(self.import_at(item, origin, depth + 1)?);
                        }
                        ArrData::L(out)
                    }
                };
                let ty: Rc<str> = Rc::from(&*a.descriptor());
                EvalValue::Ref(self.alloc(Obj::Array(ArrayObj { ty, data, origin }))?)
            }
            WireValue::Object { ty, build } => match box_of(ty, build) {
                Some((kind, bits)) => {
                    let id = self.alloc(Obj::Boxed(kind, bits))?;
                    if self.shares_boxes {
                        self.imported_boxes.insert(id);
                    }
                    EvalValue::Ref(id)
                }
                // A JDK object of the helper (§3.4), by its recipe.
                None if !build.is_empty() => EvalValue::Ref(self.alloc(Obj::Recipe {
                    ty: Rc::from(&**ty),
                    build: build.clone(),
                })?),
                None => return refuse(Reason::Unrepresentable, "object value"),
            },
            WireValue::Unknown { .. } => return refuse(Reason::Unrepresentable, "unknown"),
        })
    }

    /// The value form of `v` typed by `desc`, the descriptor of the value's static type:
    /// a primitive by its type, a string, an array of primitives, strings or nested arrays,
    /// a `Class`, a typed `null`, or a box as its `valueOf` (§6.3). `None` for anything
    /// else (a scratch object, a builder, an opaque or parity-only value), for a value
    /// that does not fit `desc`, for an array reachable by two paths within the value (a
    /// literal holds a fresh array at each place, so it would no longer alias as the
    /// original does: `a[0] == a[1]`, or a write through one seen through the other), and
    /// for a value form of more than [`EXPORT_LIMIT`] elements and code units.
    #[must_use]
    pub fn export(&self, v: &EvalValue, desc: &str) -> Option<WireValue> {
        match self.export_bounded(v, desc, EXPORT_LIMIT) {
            Exported::Value(w, _) => Some(w),
            Exported::Unrepresentable | Exported::OverLimit => None,
        }
    }

    /// [`export`](Self::export) holding at most `limit` array elements and string code
    /// units (and never more than [`EXPORT_LIMIT`]), and saying how many it holds. Each
    /// array is visited at most once, so the work is bounded by the limit and the heap.
    #[must_use]
    pub fn export_bounded(&self, v: &EvalValue, desc: &str, limit: usize) -> Exported {
        let mut walk = ExportWalk {
            seen: BTreeSet::new(),
            units: 0,
            limit: limit.min(EXPORT_LIMIT),
            over: false,
        };
        match self.export_at(v, desc, 0, &mut walk) {
            Some(w) => Exported::Value(w, walk.units),
            None if walk.over => Exported::OverLimit,
            None => Exported::Unrepresentable,
        }
    }

    fn export_at(
        &self,
        v: &EvalValue,
        desc: &str,
        depth: usize,
        walk: &mut ExportWalk,
    ) -> Option<WireValue> {
        if depth > dexrs_plugin::MAX_VALUE_DEPTH {
            return None;
        }
        let prim32 = |x: i32| -> Option<WireValue> {
            Some(match desc {
                "I" => WireValue::Int(x),
                "Z" => WireValue::Boolean(x != 0),
                "B" => WireValue::Byte(x as i8),
                "C" => WireValue::Char(x as u16),
                "S" => WireValue::Short(x as i16),
                "F" => WireValue::Float(x as u32),
                _ => return None,
            })
        };
        match v {
            EvalValue::I32(0) if is_reference(desc) => Some(WireValue::Null(desc.into())),
            EvalValue::I32(x) => prim32(*x),
            EvalValue::I64(x) => match desc {
                "J" => Some(WireValue::Long(*x)),
                "D" => Some(WireValue::Double(*x as u64)),
                _ => None,
            },
            EvalValue::Null => is_reference(desc).then(|| WireValue::Null(desc.into())),
            EvalValue::Class(c) => matches!(desc, "Ljava/lang/Class;" | "Ljava/lang/Object;")
                .then(|| WireValue::Class(Box::from(&**c))),
            EvalValue::Ref(id) => {
                let obj = self.get(*id)?;
                if !Self::fits(obj, desc) {
                    return None;
                }
                match obj {
                    Obj::Str(s) => {
                        walk.take(s.len())?;
                        Some(WireValue::String(Box::from(&s[..])))
                    }
                    Obj::Array(a) => {
                        if !walk.seen.insert(*id) {
                            return None;
                        }
                        walk.take(a.data.len())?;
                        self.export_array(a, depth, walk).map(WireValue::Array)
                    }
                    Obj::Boxed(k, bits) => Some(box_value(*k, *bits)),
                    _ => None,
                }
            }
            EvalValue::Opaque(_) | EvalValue::Par(_) => None,
        }
    }

    fn export_array(&self, a: &ArrayObj, depth: usize, walk: &mut ExportWalk) -> Option<WireArray> {
        Some(match &a.data {
            ArrData::Z(v) => WireArray::Boolean(v.clone()),
            ArrData::B(v) => WireArray::Byte(v.clone()),
            ArrData::C(v) => WireArray::Char(v.clone()),
            ArrData::S(v) => WireArray::Short(v.clone()),
            ArrData::I(v) => WireArray::Int(v.clone()),
            ArrData::J(v) => WireArray::Long(v.clone()),
            ArrData::F(v) => WireArray::Float(v.clone()),
            ArrData::D(v) => WireArray::Double(v.clone()),
            ArrData::L(items) => {
                let component = a.ty.strip_prefix('[')?;
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    let w = match item {
                        EvalValue::Null => WireValue::Null(component.into()),
                        other => {
                            let desc = self.runtime_desc(other)?;
                            self.export_at(other, &desc, depth + 1, walk)?
                        }
                    };
                    out.push(w);
                }
                WireArray::Ref {
                    ty: Box::from(&*a.ty),
                    items: out,
                }
            }
        })
    }

    /// The descriptor of the run-time class of a reference value, `None` for `null`,
    /// primitives, opaque and parity-only values.
    #[must_use]
    pub fn runtime_desc(&self, v: &EvalValue) -> Option<Rc<str>> {
        match v {
            EvalValue::Ref(id) => Some(self.get(*id)?.class()),
            EvalValue::Class(_) => Some(Rc::from("Ljava/lang/Class;")),
            _ => None,
        }
    }

    /// Whether an exported object may be typed `desc` without a program-hierarchy query:
    /// its own class, `Object`, or a JDK supertype of a modelled class.
    fn fits(obj: &Obj, desc: &str) -> bool {
        let class = obj.class();
        if *class == *desc || desc == "Ljava/lang/Object;" {
            return true;
        }
        match obj {
            Obj::Str(_) => matches!(
                desc,
                "Ljava/lang/CharSequence;" | "Ljava/lang/Comparable;" | "Ljava/io/Serializable;"
            ),
            Obj::Array(a) => {
                matches!(desc, "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;")
                    || array_fits(&a.ty, desc)
            }
            Obj::Boxed(k, _) => {
                matches!(desc, "Ljava/lang/Comparable;" | "Ljava/io/Serializable;")
                    || (desc == "Ljava/lang/Number;"
                        && !matches!(k, BoxKind::Boolean | BoxKind::Char))
            }
            _ => false,
        }
    }
}

/// The state of one export: the arrays visited and the elements produced so far.
struct ExportWalk {
    seen: BTreeSet<ObjId>,
    units: usize,
    limit: usize,
    over: bool,
}

impl ExportWalk {
    /// Counts `n` more elements; `None` (and `over`) past the limit.
    fn take(&mut self, n: usize) -> Option<()> {
        match self.units.checked_add(n) {
            Some(total) if total <= self.limit => {
                self.units = total;
                Some(())
            }
            _ => {
                self.over = true;
                None
            }
        }
    }
}

/// The array elements and string code units of the arguments of a recipe's steps, nested
/// ones included (saturating).
#[must_use]
pub fn recipe_units(build: &[dexrs_plugin::BuildStep]) -> usize {
    build
        .iter()
        .flat_map(|s| s.args.iter())
        .map(wire_units)
        .fold(0usize, usize::saturating_add)
}

/// The array elements and string code units of a value form, nested ones included
/// (saturating): what importing it builds.
#[must_use]
pub fn wire_units(w: &WireValue) -> usize {
    let mut total = 0usize;
    let mut work = vec![w];
    while let Some(w) = work.pop() {
        match w {
            WireValue::String(s) => total = total.saturating_add(s.len()),
            WireValue::Array(a) => {
                total = total.saturating_add(a.len());
                if let WireArray::Ref { items, .. } = a {
                    work.extend(items.iter());
                }
            }
            WireValue::Object { build, .. } => {
                for step in build {
                    work.extend(step.args.iter());
                }
            }
            _ => {}
        }
    }
    total
}

/// Whether array type `have` may be typed `want` by the JDK-only rules: identical
/// descriptors, or reference arrays whose components fit (a `String[]` as an `Object[]`).
pub fn array_fits(have: &str, want: &str) -> bool {
    match (have.strip_prefix('['), want.strip_prefix('[')) {
        (Some(h), Some(w)) => {
            h == w
                || (is_reference(h) && w == "Ljava/lang/Object;")
                || (h == "Ljava/lang/String;"
                    && matches!(
                        w,
                        "Ljava/lang/CharSequence;"
                            | "Ljava/lang/Comparable;"
                            | "Ljava/io/Serializable;"
                    ))
                || (h.starts_with('[') && array_fits(h, w))
        }
        _ => false,
    }
}

/// Whether `desc` is a reference type's descriptor.
#[must_use]
pub fn is_reference(desc: &str) -> bool {
    desc.starts_with('L') || desc.starts_with('[')
}

/// A [`Reason::Size`] refusal.
const fn size() -> crate::refusal::Refusal {
    crate::refusal::Refusal::new(Reason::Size, "heap")
}

/// The value form of a box: `Boxed.valueOf(<value>)` (§6.3).
#[must_use]
pub fn box_value(kind: BoxKind, bits: i64) -> WireValue {
    let arg = match kind {
        BoxKind::Boolean => WireValue::Boolean(bits != 0),
        BoxKind::Byte => WireValue::Byte(bits as i8),
        BoxKind::Char => WireValue::Char(bits as u16),
        BoxKind::Short => WireValue::Short(bits as i16),
        BoxKind::Int => WireValue::Int(bits as i32),
        BoxKind::Long => WireValue::Long(bits),
        BoxKind::Float => WireValue::Float(bits as u32),
        BoxKind::Double => WireValue::Double(bits as u64),
    };
    let class = kind.class();
    WireValue::Object {
        ty: class.into(),
        build: vec![BuildStep {
            member: MemberRef::new(class, "valueOf", &format!("({}){class}", kind.prim())),
            args: vec![arg],
        }],
    }
}

/// The box a value-form object stands for: exactly one `valueOf` step of a wrapper class
/// over a value of its primitive.
fn box_of(ty: &str, build: &[BuildStep]) -> Option<(BoxKind, i64)> {
    let kind = BoxKind::of_class(ty)?;
    let [step] = build else { return None };
    let want = format!("({}){ty}", kind.prim());
    if &*step.member.class != ty
        || &*step.member.name != "valueOf"
        || *step.member.descriptor != *want
    {
        return None;
    }
    let bits = match (kind, step.args.as_slice()) {
        (BoxKind::Boolean, [WireValue::Boolean(v)]) => i64::from(*v),
        (BoxKind::Byte, [WireValue::Byte(v)]) => i64::from(*v),
        (BoxKind::Char, [WireValue::Char(v)]) => i64::from(*v),
        (BoxKind::Short, [WireValue::Short(v)]) => i64::from(*v),
        (BoxKind::Int, [WireValue::Int(v)]) => i64::from(*v),
        (BoxKind::Long, [WireValue::Long(v)]) => *v,
        (BoxKind::Float, [WireValue::Float(v)]) => i64::from(*v),
        (BoxKind::Double, [WireValue::Double(v)]) => *v as i64,
        _ => return None,
    };
    Some((kind, bits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_through_the_value_form() {
        let mut heap = Heap::new();
        let cases = [
            (WireValue::Int(-7), "I"),
            (WireValue::Boolean(true), "Z"),
            (WireValue::Char(0xD800), "C"),
            (WireValue::Byte(-1), "B"),
            (WireValue::Short(300), "S"),
            (WireValue::Float(0x7fc0_0000), "F"),
            (WireValue::Long(i64::MIN), "J"),
            (WireValue::Double(1.5f64.to_bits()), "D"),
            (WireValue::string("h\u{e9}llo"), "Ljava/lang/String;"),
            (
                WireValue::Null("Ljava/lang/String;".into()),
                "Ljava/lang/String;",
            ),
            (WireValue::Class("[C".into()), "Ljava/lang/Class;"),
            (WireValue::Array(WireArray::Byte(vec![1, -2])), "[B"),
            (
                WireValue::Array(WireArray::Ref {
                    ty: "[Ljava/lang/String;".into(),
                    items: vec![
                        WireValue::string("a"),
                        WireValue::Null("Ljava/lang/String;".into()),
                    ],
                }),
                "[Ljava/lang/String;",
            ),
            (
                WireValue::Array(WireArray::Ref {
                    ty: "[[B".into(),
                    items: vec![WireValue::Array(WireArray::Byte(vec![3]))],
                }),
                "[[B",
            ),
            (box_value(BoxKind::Char, 0x61), "Ljava/lang/Character;"),
            (
                box_value(BoxKind::Double, 2.0f64.to_bits() as i64),
                "Ljava/lang/Object;",
            ),
        ];
        for (w, desc) in cases {
            let v = heap.import(&w).unwrap();
            assert_eq!(heap.export(&v, desc), Some(w.clone()), "{w:?} as {desc}");
            assert!(w.check().is_ok());
        }
        // A string does not export as an array, an int not as a long.
        let s = heap.import(&WireValue::string("x")).unwrap();
        assert_eq!(heap.export(&s, "[C"), None);
        assert_eq!(heap.export(&EvalValue::I32(1), "J"), None);
        assert_eq!(
            heap.export(&s, "Ljava/lang/CharSequence;"),
            Some(WireValue::string("x"))
        );
        assert!(
            heap.import(&WireValue::Unknown {
                ty: "I".into(),
                receiver: false
            })
            .is_err()
        );
    }

    #[test]
    fn arrays_store_and_load_as_aput_and_aget_do() {
        let mut data = ArrData::zeroed("[B", 2).unwrap();
        assert!(data.set(0, EvalValue::I32(0x1ff)));
        assert_eq!(data.get(0), Some(EvalValue::I32(-1)));
        assert!(!data.set(2, EvalValue::I32(0)));
        assert!(!data.set(0, EvalValue::I64(0)));
        let mut refs = ArrData::zeroed("[Ljava/lang/Object;", 1).unwrap();
        assert!(refs.set(0, EvalValue::I32(0)));
        assert_eq!(refs.get(0), Some(EvalValue::Null));
        assert_eq!(ArrData::zeroed("I", 1), None);
        assert_eq!(
            ArrData::I(vec![1, 2, 3]).resized(5),
            ArrData::I(vec![1, 2, 3, 0, 0])
        );
        assert_eq!(
            ArrData::C(vec![1, 2, 3]).slice(1, 3),
            Some(ArrData::C(vec![2, 3]))
        );
        assert_eq!(ArrData::C(vec![1]).slice(1, 3), None);
    }

    /// A fresh `Object[]` of `items`.
    fn objects(heap: &mut Heap, items: Vec<EvalValue>) -> EvalValue {
        heap.array("[Ljava/lang/Object;", ArrData::L(items))
            .unwrap()
    }

    #[test]
    fn exports_refuse_shared_arrays_and_stay_bounded() {
        const OBJ: &str = "[Ljava/lang/Object;";
        let mut heap = Heap::new();
        // A DAG of 41 arrays and 2^40 paths: refused at the second visit of the bottom.
        let mut v = objects(&mut heap, vec![]);
        for _ in 0..40 {
            v = objects(&mut heap, vec![v.clone(), v]);
        }
        assert_eq!(heap.export(&v, OBJ), None);
        assert_eq!(
            heap.export_bounded(&v, OBJ, usize::MAX),
            Exported::Unrepresentable
        );
        // An array that holds itself.
        let me = objects(&mut heap, vec![EvalValue::Null]);
        let EvalValue::Ref(id) = me else { panic!() };
        if let Some(Obj::Array(a)) = heap.get_mut(id) {
            a.data.set(0, me.clone());
        }
        assert_eq!(heap.export(&me, OBJ), None);
        // A tree of distinct arrays exports, and one string may be shared.
        let s = heap.string(vec![0x61u16; 3]).unwrap();
        let leaf = objects(&mut heap, vec![s.clone(), s.clone()]);
        let tree = objects(&mut heap, vec![leaf, s.clone()]);
        let Exported::Value(w, units) = heap.export_bounded(&tree, OBJ, usize::MAX) else {
            panic!()
        };
        assert!(w.check().is_ok());
        assert_eq!(units, 2 + 2 + 3 * 3);
        assert_eq!(wire_units(&w), units);
        // The limit counts every occurrence of a shared string.
        assert_eq!(heap.export_bounded(&tree, OBJ, 12), Exported::OverLimit);
        assert!(matches!(
            heap.export_bounded(&tree, OBJ, 13),
            Exported::Value(..)
        ));
    }

    #[test]
    fn written_arguments_and_import_depth_are_tracked() {
        let mut heap = Heap::new();
        let arg = heap
            .import_with(
                &WireValue::Array(WireArray::Int(vec![0])),
                Origin::Arg {
                    slot: 3,
                    writable: true,
                },
            )
            .unwrap();
        let fresh = heap.array("[I", ArrData::I(vec![0])).unwrap();
        heap.array_mut(&fresh).unwrap();
        assert!(heap.take_written().is_empty());
        heap.array_mut(&arg).unwrap();
        assert_eq!(heap.take_written().into_iter().collect::<Vec<_>>(), [3]);
        heap.array_mut(&arg).unwrap();
        heap.clear();
        assert!(heap.take_written().is_empty());
        // A value nested deeper than the value form allows is refused, not recursed into.
        let mut w = WireValue::Array(WireArray::Int(vec![]));
        for _ in 0..300 {
            w = WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/Object;".into(),
                items: vec![w],
            });
        }
        assert_eq!(heap.import(&w).unwrap_err().reason, Reason::Depth);
        assert_eq!(wire_units(&w), 300);
    }

    #[test]
    fn the_heap_bounds_what_it_holds() {
        let mut heap = Heap::with_limit(4);
        assert!(heap.string(vec![1u16, 2, 3]).is_ok());
        assert_eq!(
            heap.array("[I", ArrData::I(vec![0; 2])).unwrap_err().reason,
            Reason::Size
        );
        heap.clear();
        assert!(heap.is_empty());
        assert!(heap.array("[I", ArrData::I(vec![0; 4])).is_ok());
        let ro = heap
            .import_with(
                &WireValue::Array(WireArray::Int(vec![])),
                Origin::Static(FieldId(0)),
            )
            .unwrap();
        assert_eq!(heap.array_mut(&ro).unwrap_err().reason, Reason::Store);
    }
}
