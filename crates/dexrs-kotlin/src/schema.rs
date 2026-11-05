//! The Kotlin metadata schema: the messages of `core/metadata/src/metadata.proto` and
//! `core/metadata.jvm/src/jvm_metadata.proto` of the Kotlin compiler (master branch), as
//! plain structs.
//!
//! Every message is a `Pb*` struct with one public field per proto field and the field
//! number as an associated constant (`PbClass::FQ_NAME` is 3). Optional and required
//! fields are `Option`s, repeated fields `Vec`s; the defaults that the schema declares
//! are applied by accessors such as [`PbClass::flags`], so a struct tells a field that
//! was written as its default from one that was not written at all. The JVM extensions
//! of `jvm_metadata.proto` are fields of the message they extend
//! ([`PbClass::class_module_name`] is extension 101 of `Class`).
//!
//! Parsing follows the proto2 rules of the protobuf-lite runtime that the Kotlin compiler
//! uses, so that a message reads exactly as Kotlin reads it:
//!
//! - a scalar field that occurs more than once keeps its last value, and an embedded
//!   message that occurs more than once is merged, field by field;
//! - a repeated scalar field accepts both the packed and the unpacked encoding,
//!   whatever the schema declares;
//! - a field whose wire type does not match the schema, and every unknown field, is
//!   skipped;
//! - an enum value the schema does not define is dropped, as if the field were absent;
//! - a message whose required fields are not all present, at any depth, is an
//!   [`Error::MissingField`].
//!
//! `string` fields are decoded from UTF-8 with replacement characters, as Java's
//! `String(bytes, UTF_8)` decodes them.
//!
//! Everything parsing builds is charged to an allocation budget carried by the
//! [`Reader`]: the size of every message created and of every repeated scalar, string
//! and byte string stored. [`PbMessage::parse`] and [`parse_jvm_data`] parse within
//! [`MAX_DECODED_SIZE`], so the cost of a message that takes two bytes of input but
//! hundreds in memory is bounded.

use crate::error::{Error, Result};
use crate::km::{
    KmConstantValue, KmEffectInvocationKind, KmEffectType, KmVariance, KmVersionRequirementLevel,
    KmVersionRequirementVersionKind,
};
use crate::wire::{MAX_VARINT_LEN, Reader, Tag, WireType};

/// A message of the schema.
pub trait PbMessage: Default {
    /// The message's name in the schema (`Class`, `Type.Argument`, ...).
    const NAME: &'static str;

    /// Merges the field whose tag was just read into `self`, or skips it when the
    /// message does not define it with that wire type.
    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()>;

    /// Checks that the required fields of this message, and of every message inside it,
    /// are present.
    fn check_initialized(&self) -> Result<()>;

    /// Records where the message starts in the protobuf data, for the errors decoding
    /// it may report. Messages with an `at` field keep it; the others ignore it.
    fn set_at(&mut self, at: usize) {
        let _ = at;
    }

    /// Merges every remaining field of `r`'s message into `self`.
    fn merge(&mut self, r: &mut Reader<'_>) -> Result<()> {
        while let Some(tag) = r.read_tag()? {
            self.merge_field(tag, r)?;
        }
        Ok(())
    }

    /// Parses `bytes` as one top-level message and checks its required fields, within
    /// the allocation budget [`MAX_DECODED_SIZE`].
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes)?.with_budget(MAX_DECODED_SIZE);
        r.charge(size_of::<Self>())?;
        let mut m = Self::default();
        m.merge(&mut r)?;
        m.check_initialized()?;
        Ok(m)
    }
}

/// How many bytes decoding one metadata may build: the messages parsed from its
/// protobuf data and the declarations read from them, each counted as its size in
/// memory (`size_of` of every message, declaration, type, annotation and value, plus
/// the bytes of every string and byte array). Past it, decoding fails with
/// [`Error::BudgetExceeded`].
///
/// The protobuf runtime builds a message for every two bytes of input, whatever the
/// message's size, and type tables and string tables let small metadata refer to the
/// same type or string any number of times; without a budget, a few kilobytes of crafted
/// metadata could ask for gigabytes. The budget is 32 MiB; the largest class of the
/// real applications this crate is tested on (58,454 classes with Kotlin metadata)
/// decodes in 0.7 MB.
pub const MAX_DECODED_SIZE: usize = 32 << 20;

/// Parses the protobuf part of JVM metadata: a length-delimited [`PbStringTableTypes`],
/// then the message `M` (a [`PbClass`], [`PbPackage`] or [`PbFunction`]) up to the end
/// of `bytes`, within the allocation budget [`MAX_DECODED_SIZE`]. This is the layout
/// `JvmProtoBufUtil.readClassDataFrom` reads, and it is read as the runtime reads it:
///
/// - The table and the message are two streams, as `parseDelimitedFrom` and
///   `parseFrom` read them, each with its own [`MAX_SIZE`](crate::wire::MAX_SIZE).
/// - The table's length is read like `parseDelimitedFrom` reads it. A length past the
///   end of `bytes` makes the table run to the end, leaving the message empty, and a
///   negative one makes the table empty, as the runtime's `LimitedInputStream` reads
///   them. No bytes at all is [`Error::Truncated`], where the runtime has no table and
///   Kotlin fails.
pub fn parse_jvm_data<M: PbMessage>(bytes: &[u8]) -> Result<(PbStringTableTypes, M)> {
    let mut budget = MAX_DECODED_SIZE;
    parse_jvm_data_within(bytes, &mut budget)
}

/// [`parse_jvm_data`] with what is left of the decoding budget in `budget`, which it
/// lowers by what it builds.
pub(crate) fn parse_jvm_data_within<M: PbMessage>(
    bytes: &[u8],
    budget: &mut usize,
) -> Result<(PbStringTableTypes, M)> {
    let spent = MAX_DECODED_SIZE.saturating_sub(*budget);
    if bytes.is_empty() {
        return Err(Error::Truncated { at: 0 });
    }
    let mut header = Reader::stream(bytes, 0, bytes.len().min(MAX_VARINT_LEN))?;
    let len = header.read_int32()?;
    let table_start = header.position();
    let table_end = usize::try_from(len).map_or(table_start, |len| {
        table_start.saturating_add(len).min(bytes.len())
    });
    let mut t = Reader::stream(bytes, table_start, table_end)?.with_budget(MAX_DECODED_SIZE);
    t.charge(spent)?;
    t.charge(size_of::<PbStringTableTypes>())?;
    let mut table = PbStringTableTypes::default();
    table.merge(&mut t)?;
    table.check_initialized()?;
    let mut r = Reader::stream(bytes, table_end, bytes.len())?.with_budget(MAX_DECODED_SIZE);
    r.charge(MAX_DECODED_SIZE - t.budget())?;
    r.charge(size_of::<M>())?;
    let mut m = M::default();
    m.set_at(table_end);
    m.merge(&mut r)?;
    m.check_initialized()?;
    *budget = r.budget();
    Ok((table, m))
}

// ---- field helpers -------------------------------------------------------------------------

/// Reads an embedded message that becomes a new value, charging its size.
fn read_msg<M: PbMessage>(r: &mut Reader<'_>) -> Result<M> {
    let mut sub = r.read_message()?;
    sub.charge(size_of::<M>())?;
    let mut m = M::default();
    m.set_at(sub.position());
    m.merge(&mut sub)?;
    r.reclaim_budget(&sub);
    Ok(m)
}

/// Merges an embedded message into a singular field, charging its size when the field
/// was not set yet.
fn merge_msg<M: PbMessage>(slot: &mut Option<M>, r: &mut Reader<'_>) -> Result<()> {
    let mut sub = r.read_message()?;
    if slot.is_none() {
        sub.charge(size_of::<M>())?;
        slot.insert(M::default()).set_at(sub.position());
    }
    slot.get_or_insert_with(M::default).merge(&mut sub)?;
    r.reclaim_budget(&sub);
    Ok(())
}

/// [`merge_msg`] for a boxed field.
fn merge_boxed<M: PbMessage>(slot: &mut Option<Box<M>>, r: &mut Reader<'_>) -> Result<()> {
    let mut sub = r.read_message()?;
    if slot.is_none() {
        sub.charge(size_of::<M>())?;
        slot.insert(Box::default()).set_at(sub.position());
    }
    slot.get_or_insert_with(Box::default).merge(&mut sub)?;
    r.reclaim_budget(&sub);
    Ok(())
}

/// A repeated `int32`, packed or not.
fn repeated_int32(list: &mut Vec<i32>, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
    match tag.wire_type {
        WireType::Varint => {
            let v = r.read_int32()?;
            r.charge(size_of::<i32>())?;
            list.push(v);
        }
        WireType::LengthDelimited => {
            let mut p = r.read_packed()?;
            while !p.is_at_end() {
                let v = p.read_int32()?;
                r.charge(size_of::<i32>())?;
                list.push(v);
            }
        }
        _ => r.skip_field(tag)?,
    }
    Ok(())
}

/// A `string` field, decoded as the runtime's `ByteString.toStringUtf8` decodes it.
fn read_string(r: &mut Reader<'_>) -> Result<String> {
    let s = java_utf8(r.read_bytes()?);
    r.charge(s.len())?;
    Ok(s)
}

/// A `bytes` field.
fn read_byte_string(r: &mut Reader<'_>) -> Result<Vec<u8>> {
    let b = r.read_bytes()?;
    r.charge(b.len())?;
    Ok(b.to_vec())
}

/// Decodes UTF-8 the way Java's `new String(bytes, UTF_8)` does, which is how the
/// runtime turns a `string` field into a Java string: every malformed sequence becomes
/// one U+FFFD, and how many bytes a malformed sequence covers is what the JDK's decoder
/// (`sun.nio.cs.UTF_8`) decides. That differs from [`String::from_utf8_lossy`] where
/// the JDK reads a sequence as three bytes before it finds the problem: a sequence that
/// encodes a surrogate (`ED A0..BF 80..BF`) is one U+FFFD, `ED A0` before a byte that
/// does not continue it is one, and so is an incomplete sequence at the end.
fn java_utf8(bytes: &[u8]) -> String {
    const REPLACEMENT: char = '\u{FFFD}';
    let cont = |b: u8| b & 0xC0 == 0x80;
    let byte = |i: usize| bytes.get(i).copied();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(b1) = byte(i) {
        let (decoded, len) = match b1 {
            0x00..=0x7F => (Some(u32::from(b1)), 1),
            0xC2..=0xDF => match byte(i + 1) {
                Some(b2) if cont(b2) => (Some(u32::from(b1 & 0x1F) << 6 | u32::from(b2 & 0x3F)), 2),
                Some(_) => (None, 1),
                // An incomplete sequence at the end is one malformed sequence.
                None => (None, bytes.len() - i),
            },
            0xE0..=0xEF => {
                let short2 = |b2: u8| (b1 == 0xE0 && b2 & 0xE0 == 0x80) || !cont(b2);
                match (byte(i + 1), byte(i + 2)) {
                    (Some(b2), Some(b3)) => {
                        if short2(b2) {
                            (None, 1)
                        } else if !cont(b3) {
                            (None, 2)
                        } else {
                            let c = u32::from(b1 & 0x0F) << 12
                                | u32::from(b2 & 0x3F) << 6
                                | u32::from(b3 & 0x3F);
                            // A surrogate is one malformed sequence of three bytes.
                            (char::from_u32(c).map(u32::from), 3)
                        }
                    }
                    (Some(b2), None) if short2(b2) => (None, 1),
                    _ => (None, bytes.len() - i),
                }
            }
            0xF0..=0xF7 => {
                let short2 = |b2: u8| {
                    (b1 == 0xF0 && !(0x90..=0xBF).contains(&b2))
                        || (b1 == 0xF4 && b2 & 0xF0 != 0x80)
                        || !cont(b2)
                };
                match (byte(i + 1), byte(i + 2), byte(i + 3)) {
                    (Some(b2), Some(b3), Some(b4)) => {
                        let c = u32::from(b1 & 0x07) << 18
                            | u32::from(b2 & 0x3F) << 12
                            | u32::from(b3 & 0x3F) << 6
                            | u32::from(b4 & 0x3F);
                        if cont(b2) && cont(b3) && cont(b4) && (0x1_0000..=0x10_FFFF).contains(&c) {
                            (Some(c), 4)
                        } else if b1 > 0xF4 || short2(b2) {
                            (None, 1)
                        } else if !cont(b3) {
                            (None, 2)
                        } else {
                            (None, 3)
                        }
                    }
                    (b2, b3, _) => {
                        if b1 > 0xF4 || b2.is_some_and(short2) {
                            (None, 1)
                        } else if b3.is_some_and(|b3| !cont(b3)) {
                            (None, 2)
                        } else {
                            (None, bytes.len() - i)
                        }
                    }
                }
            }
            // A continuation byte, C0, C1 or F8 to FF.
            _ => (None, 1),
        };
        out.push(decoded.and_then(char::from_u32).unwrap_or(REPLACEMENT));
        i += len;
    }
    out
}

fn require(present: bool, message: &'static str, field: &'static str, at: usize) -> Result<()> {
    if present {
        Ok(())
    } else {
        Err(Error::MissingField { message, field, at })
    }
}

fn check_all<M: PbMessage>(list: &[M]) -> Result<()> {
    list.iter().try_for_each(PbMessage::check_initialized)
}

fn check_opt<M: PbMessage>(m: Option<&M>) -> Result<()> {
    m.map_or(Ok(()), PbMessage::check_initialized)
}

/// Defines an enum of the schema with its wire numbers.
macro_rules! pb_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $( $(#[$vmeta:meta])* $variant:ident = $num:literal, )* }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )*
        }

        impl $name {
            /// The value with wire number `n`, or `None` for a number the schema does not
            /// define.
            #[must_use]
            pub const fn from_number(n: i32) -> Option<Self> {
                match n {
                    $( $num => Some(Self::$variant), )*
                    _ => None,
                }
            }

            /// The value's wire number.
            #[must_use]
            pub const fn number(self) -> i32 {
                match self {
                    $( Self::$variant => $num, )*
                }
            }
        }
    };
}

pb_enum! {
    /// `QualifiedNameTable.QualifiedName.Kind`.
    PbQualifiedNameKind {
        /// A class name segment.
        Class = 0,
        /// A package name segment.
        Package = 1,
        /// A local class name segment.
        Local = 2,
    }
}

pb_enum! {
    /// `Annotation.Argument.Value.Type`.
    PbValueType {
        /// `Byte`.
        Byte = 0,
        /// `Char`.
        Char = 1,
        /// `Short`.
        Short = 2,
        /// `Int`.
        Int = 3,
        /// `Long`.
        Long = 4,
        /// `Float`.
        Float = 5,
        /// `Double`.
        Double = 6,
        /// `Boolean`.
        Boolean = 7,
        /// `String`.
        String = 8,
        /// A class literal.
        Class = 9,
        /// An enum entry.
        Enum = 10,
        /// A nested annotation.
        Annotation = 11,
        /// An array.
        Array = 12,
    }
}

pb_enum! {
    /// `Type.Argument.Projection`.
    PbProjection {
        /// `in T`.
        In = 0,
        /// `out T`.
        Out = 1,
        /// `T`.
        Inv = 2,
        /// `*`.
        Star = 3,
    }
}

pb_enum! {
    /// `StringTableTypes.Record.Operation`.
    PbStringOperation {
        /// The string as it is.
        None = 0,
        /// Replace every `$` with `.`: `java/util/Map$Entry` becomes
        /// `java/util/Map.Entry`.
        InternalToClassId = 1,
        /// Drop the first and the last character, then replace every `$` with `.`:
        /// `Ljava/util/Map$Entry;` becomes `java/util/Map.Entry`.
        DescToClassId = 2,
    }
}

pb_enum! {
    /// `Effect.EffectConditionKind`.
    PbEffectConditionKind {
        /// `Effect -> Expression` (the default).
        ConclusionCondition = 0,
        /// `Expression -> ReturnsEffect`.
        ReturnsCondition = 1,
        /// `Expression holdsIn Block`.
        HoldsInCondition = 2,
    }
}

// ---- metadata.proto ------------------------------------------------------------------------

/// `StringTable`: the plain string table of non-JVM metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbStringTable {
    /// The strings.
    pub string: Vec<String>,
}

impl PbStringTable {
    /// Field number of [`string`](Self::string).
    pub const STRING: u32 = 1;
}

impl PbMessage for PbStringTable {
    const NAME: &'static str = "StringTable";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::STRING, WireType::LengthDelimited) => self.string.push(read_string(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `QualifiedNameTable`: the class and package names of non-JVM metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbQualifiedNameTable {
    /// The names.
    pub qualified_name: Vec<PbQualifiedName>,
}

impl PbQualifiedNameTable {
    /// Field number of [`qualified_name`](Self::qualified_name).
    pub const QUALIFIED_NAME: u32 = 1;
}

impl PbMessage for PbQualifiedNameTable {
    const NAME: &'static str = "QualifiedNameTable";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::QUALIFIED_NAME, WireType::LengthDelimited) => {
                self.qualified_name.push(read_msg(r)?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.qualified_name)
    }
}

/// `QualifiedNameTable.QualifiedName`: one segment of a qualified name and its parent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbQualifiedName {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Index of the enclosing name in the table; default -1, none.
    pub parent_qualified_name: Option<i32>,
    /// String table index of this segment (required).
    pub short_name: Option<i32>,
    /// What the segment is; default [`PbQualifiedNameKind::Package`].
    pub kind: Option<PbQualifiedNameKind>,
}

impl PbQualifiedName {
    /// Field number of [`parent_qualified_name`](Self::parent_qualified_name).
    pub const PARENT_QUALIFIED_NAME: u32 = 1;
    /// Field number of [`short_name`](Self::short_name).
    pub const SHORT_NAME: u32 = 2;
    /// Field number of [`kind`](Self::kind).
    pub const KIND: u32 = 3;

    /// The parent index with its default, -1.
    #[must_use]
    pub fn parent(&self) -> i32 {
        self.parent_qualified_name.unwrap_or(-1)
    }

    /// The kind with its default, [`PbQualifiedNameKind::Package`].
    #[must_use]
    pub fn kind(&self) -> PbQualifiedNameKind {
        self.kind.unwrap_or(PbQualifiedNameKind::Package)
    }
}

impl PbMessage for PbQualifiedName {
    const NAME: &'static str = "QualifiedNameTable.QualifiedName";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::PARENT_QUALIFIED_NAME, WireType::Varint) => {
                self.parent_qualified_name = Some(r.read_int32()?);
            }
            (Self::SHORT_NAME, WireType::Varint) => self.short_name = Some(r.read_int32()?),
            (Self::KIND, WireType::Varint) => {
                if let Some(k) = PbQualifiedNameKind::from_number(r.read_enum()?) {
                    self.kind = Some(k);
                }
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.short_name.is_some(), Self::NAME, "short_name", self.at)
    }
}

/// `Annotation`: an annotation stored in the metadata itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbAnnotation {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Qualified class name index of the annotation class (required).
    pub id: Option<i32>,
    /// The arguments.
    pub argument: Vec<PbAnnotationArgument>,
}

impl PbAnnotation {
    /// Field number of [`id`](Self::id).
    pub const ID: u32 = 1;
    /// Field number of [`argument`](Self::argument).
    pub const ARGUMENT: u32 = 2;
}

impl PbMessage for PbAnnotation {
    const NAME: &'static str = "Annotation";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::ID, WireType::Varint) => self.id = Some(r.read_int32()?),
            (Self::ARGUMENT, WireType::LengthDelimited) => self.argument.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.id.is_some(), Self::NAME, "id", self.at)?;
        check_all(&self.argument)
    }
}

/// `Annotation.Argument`: one named argument.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbAnnotationArgument {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// String index of the parameter name (required).
    pub name_id: Option<i32>,
    /// The value (required).
    pub value: Option<PbAnnotationValue>,
}

impl PbAnnotationArgument {
    /// Field number of [`name_id`](Self::name_id).
    pub const NAME_ID: u32 = 1;
    /// Field number of [`value`](Self::value).
    pub const VALUE: u32 = 2;
}

impl PbMessage for PbAnnotationArgument {
    const NAME: &'static str = "Annotation.Argument";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::NAME_ID, WireType::Varint) => self.name_id = Some(r.read_int32()?),
            (Self::VALUE, WireType::LengthDelimited) => merge_msg(&mut self.value, r)?,
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.name_id.is_some(), Self::NAME, "name_id", self.at)?;
        require(self.value.is_some(), Self::NAME, "value", self.at)?;
        check_opt(self.value.as_ref())
    }
}

/// `Annotation.Argument.Value`: a constant value of an annotation argument.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbAnnotationValue {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// The value's type; absent reads as [`PbValueType::Byte`], the enum's first value.
    pub type_: Option<PbValueType>,
    /// Integer, character and boolean values (`sint64`).
    pub int_value: Option<i64>,
    /// `Float` values.
    pub float_value: Option<f32>,
    /// `Double` values.
    pub double_value: Option<f64>,
    /// String index of `String` values.
    pub string_value: Option<i32>,
    /// Qualified class name index of class literals and of the enum class of enum
    /// entries.
    pub class_id: Option<i32>,
    /// String index of the enum entry name.
    pub enum_value_id: Option<i32>,
    /// A nested annotation.
    pub annotation: Option<Box<PbAnnotation>>,
    /// The elements of an array.
    pub array_element: Vec<PbAnnotationValue>,
    /// Array dimensions of a class literal (`Array<Array<C>>::class` is 2); default 0.
    pub array_dimension_count: Option<i32>,
    /// Flags: bit 0 is `isUnsigned`; default 0.
    pub flags: Option<i32>,
}

impl PbAnnotationValue {
    /// Field number of [`type_`](Self::type_).
    pub const TYPE: u32 = 1;
    /// Field number of [`int_value`](Self::int_value).
    pub const INT_VALUE: u32 = 2;
    /// Field number of [`float_value`](Self::float_value).
    pub const FLOAT_VALUE: u32 = 3;
    /// Field number of [`double_value`](Self::double_value).
    pub const DOUBLE_VALUE: u32 = 4;
    /// Field number of [`string_value`](Self::string_value).
    pub const STRING_VALUE: u32 = 5;
    /// Field number of [`class_id`](Self::class_id).
    pub const CLASS_ID: u32 = 6;
    /// Field number of [`enum_value_id`](Self::enum_value_id).
    pub const ENUM_VALUE_ID: u32 = 7;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 8;
    /// Field number of [`array_element`](Self::array_element).
    pub const ARRAY_ELEMENT: u32 = 9;
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 10;
    /// Field number of [`array_dimension_count`](Self::array_dimension_count).
    pub const ARRAY_DIMENSION_COUNT: u32 = 11;

    /// The type with its default, [`PbValueType::Byte`].
    #[must_use]
    pub fn value_type(&self) -> PbValueType {
        self.type_.unwrap_or(PbValueType::Byte)
    }
}

impl PbMessage for PbAnnotationValue {
    const NAME: &'static str = "Annotation.Argument.Value";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::TYPE, WireType::Varint) => {
                if let Some(t) = PbValueType::from_number(r.read_enum()?) {
                    self.type_ = Some(t);
                }
            }
            (Self::INT_VALUE, WireType::Varint) => self.int_value = Some(r.read_sint64()?),
            (Self::FLOAT_VALUE, WireType::Fixed32) => self.float_value = Some(r.read_float()?),
            (Self::DOUBLE_VALUE, WireType::Fixed64) => {
                self.double_value = Some(r.read_double()?);
            }
            (Self::STRING_VALUE, WireType::Varint) => self.string_value = Some(r.read_int32()?),
            (Self::CLASS_ID, WireType::Varint) => self.class_id = Some(r.read_int32()?),
            (Self::ENUM_VALUE_ID, WireType::Varint) => {
                self.enum_value_id = Some(r.read_int32()?);
            }
            (Self::ANNOTATION, WireType::LengthDelimited) => merge_boxed(&mut self.annotation, r)?,
            (Self::ARRAY_ELEMENT, WireType::LengthDelimited) => {
                self.array_element.push(read_msg(r)?);
            }
            (Self::FLAGS, WireType::Varint) => self.flags = Some(r.read_int32()?),
            (Self::ARRAY_DIMENSION_COUNT, WireType::Varint) => {
                self.array_dimension_count = Some(r.read_int32()?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_opt(self.annotation.as_deref())?;
        check_all(&self.array_element)
    }
}

/// `Type`: a type, possibly with arguments, nullability and a flexible upper bound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbType {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// The type arguments.
    pub argument: Vec<PbTypeArgument>,
    /// Whether the type is nullable; default false. A type table entry at or after
    /// [`PbTypeTable::first_nullable`] is nullable whatever this field says.
    pub nullable: Option<bool>,
    /// String index of the flexibility kind of a flexible type.
    pub flexible_type_capabilities_id: Option<i32>,
    /// The upper bound of a flexible type; this type is its lower bound.
    pub flexible_upper_bound: Option<Box<PbType>>,
    /// Type table index of the upper bound.
    pub flexible_upper_bound_id: Option<i32>,
    /// Qualified class name index of the class.
    pub class_name: Option<i32>,
    /// Id of the type parameter.
    pub type_parameter: Option<i32>,
    /// String index of the name of a type parameter of the enclosing declarations.
    pub type_parameter_name: Option<i32>,
    /// Qualified class name index of a type alias (abbreviated types only).
    pub type_alias_name: Option<i32>,
    /// The outer type of an inner class type.
    pub outer_type: Option<Box<PbType>>,
    /// Type table index of the outer type.
    pub outer_type_id: Option<i32>,
    /// The type alias this type is an expansion of.
    pub abbreviated_type: Option<Box<PbType>>,
    /// Type table index of the abbreviated type.
    pub abbreviated_type_id: Option<i32>,
    /// Rich error types.
    pub rich_error: Vec<PbType>,
    /// Type table indices of rich error types.
    pub rich_error_id: Vec<i32>,
    /// Annotations of a union type.
    pub union_type_annotation: Vec<PbAnnotation>,
    /// Flags: bit 0 `suspend`, bit 1 definitely non-null; default 0.
    pub flags: Option<i32>,
    /// Annotations on the type.
    pub annotation: Vec<PbAnnotation>,
    /// JVM extension: whether the type is a raw Java type.
    pub is_raw: Option<bool>,
}

impl PbType {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`argument`](Self::argument).
    pub const ARGUMENT: u32 = 2;
    /// Field number of [`nullable`](Self::nullable).
    pub const NULLABLE: u32 = 3;
    /// Field number of [`flexible_type_capabilities_id`](Self::flexible_type_capabilities_id).
    pub const FLEXIBLE_TYPE_CAPABILITIES_ID: u32 = 4;
    /// Field number of [`flexible_upper_bound`](Self::flexible_upper_bound).
    pub const FLEXIBLE_UPPER_BOUND: u32 = 5;
    /// Field number of [`class_name`](Self::class_name).
    pub const CLASS_NAME: u32 = 6;
    /// Field number of [`type_parameter`](Self::type_parameter).
    pub const TYPE_PARAMETER: u32 = 7;
    /// Field number of [`flexible_upper_bound_id`](Self::flexible_upper_bound_id).
    pub const FLEXIBLE_UPPER_BOUND_ID: u32 = 8;
    /// Field number of [`type_parameter_name`](Self::type_parameter_name).
    pub const TYPE_PARAMETER_NAME: u32 = 9;
    /// Field number of [`outer_type`](Self::outer_type).
    pub const OUTER_TYPE: u32 = 10;
    /// Field number of [`outer_type_id`](Self::outer_type_id).
    pub const OUTER_TYPE_ID: u32 = 11;
    /// Field number of [`type_alias_name`](Self::type_alias_name).
    pub const TYPE_ALIAS_NAME: u32 = 12;
    /// Field number of [`abbreviated_type`](Self::abbreviated_type).
    pub const ABBREVIATED_TYPE: u32 = 13;
    /// Field number of [`abbreviated_type_id`](Self::abbreviated_type_id).
    pub const ABBREVIATED_TYPE_ID: u32 = 14;
    /// Field number of [`rich_error`](Self::rich_error).
    pub const RICH_ERROR: u32 = 15;
    /// Field number of [`rich_error_id`](Self::rich_error_id).
    pub const RICH_ERROR_ID: u32 = 16;
    /// Field number of [`union_type_annotation`](Self::union_type_annotation).
    pub const UNION_TYPE_ANNOTATION: u32 = 17;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 100;
    /// Field number of the JVM extension [`is_raw`](Self::is_raw).
    pub const IS_RAW: u32 = 101;
}

impl PbMessage for PbType {
    const NAME: &'static str = "Type";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::ARGUMENT, L) => self.argument.push(read_msg(r)?),
            (Self::NULLABLE, V) => self.nullable = Some(r.read_bool()?),
            (Self::FLEXIBLE_TYPE_CAPABILITIES_ID, V) => {
                self.flexible_type_capabilities_id = Some(r.read_int32()?);
            }
            (Self::FLEXIBLE_UPPER_BOUND, L) => merge_boxed(&mut self.flexible_upper_bound, r)?,
            (Self::CLASS_NAME, V) => self.class_name = Some(r.read_int32()?),
            (Self::TYPE_PARAMETER, V) => self.type_parameter = Some(r.read_int32()?),
            (Self::FLEXIBLE_UPPER_BOUND_ID, V) => {
                self.flexible_upper_bound_id = Some(r.read_int32()?);
            }
            (Self::TYPE_PARAMETER_NAME, V) => self.type_parameter_name = Some(r.read_int32()?),
            (Self::OUTER_TYPE, L) => merge_boxed(&mut self.outer_type, r)?,
            (Self::OUTER_TYPE_ID, V) => self.outer_type_id = Some(r.read_int32()?),
            (Self::TYPE_ALIAS_NAME, V) => self.type_alias_name = Some(r.read_int32()?),
            (Self::ABBREVIATED_TYPE, L) => merge_boxed(&mut self.abbreviated_type, r)?,
            (Self::ABBREVIATED_TYPE_ID, V) => self.abbreviated_type_id = Some(r.read_int32()?),
            (Self::RICH_ERROR, L) => self.rich_error.push(read_msg(r)?),
            (Self::RICH_ERROR_ID, _) => repeated_int32(&mut self.rich_error_id, tag, r)?,
            (Self::UNION_TYPE_ANNOTATION, L) => self.union_type_annotation.push(read_msg(r)?),
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::IS_RAW, V) => self.is_raw = Some(r.read_bool()?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.argument)?;
        check_opt(self.flexible_upper_bound.as_deref())?;
        check_opt(self.outer_type.as_deref())?;
        check_opt(self.abbreviated_type.as_deref())?;
        check_all(&self.rich_error)?;
        check_all(&self.union_type_annotation)?;
        check_all(&self.annotation)
    }
}

/// `Type.Argument`: a type argument and its projection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbTypeArgument {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// The projection; default [`PbProjection::Inv`].
    pub projection: Option<PbProjection>,
    /// The argument type, absent for `*`.
    pub type_: Option<Box<PbType>>,
    /// Type table index of the argument type.
    pub type_id: Option<i32>,
}

impl PbTypeArgument {
    /// Field number of [`projection`](Self::projection).
    pub const PROJECTION: u32 = 1;
    /// Field number of [`type_`](Self::type_).
    pub const TYPE: u32 = 2;
    /// Field number of [`type_id`](Self::type_id).
    pub const TYPE_ID: u32 = 3;

    /// The projection with its default, [`PbProjection::Inv`].
    #[must_use]
    pub fn projection(&self) -> PbProjection {
        self.projection.unwrap_or(PbProjection::Inv)
    }
}

impl PbMessage for PbTypeArgument {
    const NAME: &'static str = "Type.Argument";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::PROJECTION, WireType::Varint) => {
                if let Some(p) = PbProjection::from_number(r.read_enum()?) {
                    self.projection = Some(p);
                }
            }
            (Self::TYPE, WireType::LengthDelimited) => merge_boxed(&mut self.type_, r)?,
            (Self::TYPE_ID, WireType::Varint) => self.type_id = Some(r.read_int32()?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_opt(self.type_.as_deref())
    }
}

/// `TypeParameter`: a type parameter of a class, function, property or type alias.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbTypeParameter {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// The id types refer to it by (required).
    pub id: Option<i32>,
    /// String index of the name (required).
    pub name: Option<i32>,
    /// Whether it is `reified`; default false.
    pub reified: Option<bool>,
    /// Declaration-site variance; default [`KmVariance::Invariant`].
    pub variance: Option<KmVariance>,
    /// Upper bounds.
    pub upper_bound: Vec<PbType>,
    /// Type table indices of upper bounds, used when [`upper_bound`](Self::upper_bound)
    /// is empty.
    pub upper_bound_id: Vec<i32>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
}

impl PbTypeParameter {
    /// Field number of [`id`](Self::id).
    pub const ID: u32 = 1;
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 2;
    /// Field number of [`reified`](Self::reified).
    pub const REIFIED: u32 = 3;
    /// Field number of [`variance`](Self::variance).
    pub const VARIANCE: u32 = 4;
    /// Field number of [`upper_bound`](Self::upper_bound).
    pub const UPPER_BOUND: u32 = 5;
    /// Field number of [`upper_bound_id`](Self::upper_bound_id).
    pub const UPPER_BOUND_ID: u32 = 6;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 100;
}

impl PbMessage for PbTypeParameter {
    const NAME: &'static str = "TypeParameter";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::ID, V) => self.id = Some(r.read_int32()?),
            (Self::NAME_FIELD, V) => self.name = Some(r.read_int32()?),
            (Self::REIFIED, V) => self.reified = Some(r.read_bool()?),
            (Self::VARIANCE, V) => {
                if let Some(v) = KmVariance::from_number(r.read_enum()?) {
                    self.variance = Some(v);
                }
            }
            (Self::UPPER_BOUND, L) => self.upper_bound.push(read_msg(r)?),
            (Self::UPPER_BOUND_ID, _) => repeated_int32(&mut self.upper_bound_id, tag, r)?,
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.id.is_some(), Self::NAME, "id", self.at)?;
        require(self.name.is_some(), Self::NAME, "name", self.at)?;
        check_all(&self.upper_bound)?;
        check_all(&self.annotation)
    }
}

/// `Class`: the metadata of a class (`kotlin.Metadata` kind 1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbClass {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Class flags; default 6, a public final class without annotations.
    pub flags: Option<i32>,
    /// Qualified class name index of the class (required).
    pub fq_name: Option<i32>,
    /// String index of the companion object's name.
    pub companion_object_name: Option<i32>,
    /// Type parameters.
    pub type_parameter: Vec<PbTypeParameter>,
    /// Supertypes.
    pub supertype: Vec<PbType>,
    /// Type table indices of supertypes, used when [`supertype`](Self::supertype) is
    /// empty.
    pub supertype_id: Vec<i32>,
    /// String indices of the names of nested classes.
    pub nested_class_name: Vec<i32>,
    /// Context receiver types.
    pub context_receiver_type: Vec<PbType>,
    /// Type table indices of context receiver types.
    pub context_receiver_type_id: Vec<i32>,
    /// Constructors.
    pub constructor: Vec<PbConstructor>,
    /// Functions.
    pub function: Vec<PbFunction>,
    /// Properties.
    pub property: Vec<PbProperty>,
    /// Type aliases.
    pub type_alias: Vec<PbTypeAlias>,
    /// Enum entries.
    pub enum_entry: Vec<PbEnumEntry>,
    /// Qualified class name indices of the subclasses of a sealed class.
    pub sealed_subclass_fq_name: Vec<i32>,
    /// String index of the underlying property of an inline class.
    pub inline_class_underlying_property_name: Option<i32>,
    /// The underlying type of an inline class.
    pub inline_class_underlying_type: Option<Box<PbType>>,
    /// Type table index of the underlying type.
    pub inline_class_underlying_type_id: Option<i32>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// The type table.
    pub type_table: Option<PbTypeTable>,
    /// Indices into the version requirement table.
    pub version_requirement: Vec<i32>,
    /// The version requirement table.
    pub version_requirement_table: Option<PbVersionRequirementTable>,
    /// Data of compiler plugins.
    pub compiler_plugin_data: Vec<PbCompilerPluginData>,
    /// JVM extension: string index of the module name; absent means `main`.
    pub class_module_name: Option<i32>,
    /// JVM extension: local delegated properties.
    pub class_local_variable: Vec<PbProperty>,
    /// JVM extension: string index of the JVM name of the anonymous object this class
    /// is copied from (for anonymous objects of inline functions).
    pub anonymous_object_origin_name: Option<i32>,
    /// JVM extension: class flags of the JVM back end; default 0.
    pub jvm_class_flags: Option<i32>,
    /// Extension of the serialization plugin (`properties_order_extension.proto`): the
    /// string indices of the names of the class's properties in program order.
    /// kotlin-metadata-jvm registers it with the JVM extensions, so the runtime parses
    /// it and fails on a malformed one; nothing reads it.
    pub properties_names_in_program_order: Vec<i32>,
}

impl PbClass {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`supertype_id`](Self::supertype_id).
    pub const SUPERTYPE_ID: u32 = 2;
    /// Field number of [`fq_name`](Self::fq_name).
    pub const FQ_NAME: u32 = 3;
    /// Field number of [`companion_object_name`](Self::companion_object_name).
    pub const COMPANION_OBJECT_NAME: u32 = 4;
    /// Field number of [`type_parameter`](Self::type_parameter).
    pub const TYPE_PARAMETER: u32 = 5;
    /// Field number of [`supertype`](Self::supertype).
    pub const SUPERTYPE: u32 = 6;
    /// Field number of [`nested_class_name`](Self::nested_class_name).
    pub const NESTED_CLASS_NAME: u32 = 7;
    /// Field number of [`constructor`](Self::constructor).
    pub const CONSTRUCTOR: u32 = 8;
    /// Field number of [`function`](Self::function).
    pub const FUNCTION: u32 = 9;
    /// Field number of [`property`](Self::property).
    pub const PROPERTY: u32 = 10;
    /// Field number of [`type_alias`](Self::type_alias).
    pub const TYPE_ALIAS: u32 = 11;
    /// Field number of [`enum_entry`](Self::enum_entry).
    pub const ENUM_ENTRY: u32 = 13;
    /// Field number of [`sealed_subclass_fq_name`](Self::sealed_subclass_fq_name).
    pub const SEALED_SUBCLASS_FQ_NAME: u32 = 16;
    /// Field number of
    /// [`inline_class_underlying_property_name`](Self::inline_class_underlying_property_name).
    pub const INLINE_CLASS_UNDERLYING_PROPERTY_NAME: u32 = 17;
    /// Field number of [`inline_class_underlying_type`](Self::inline_class_underlying_type).
    pub const INLINE_CLASS_UNDERLYING_TYPE: u32 = 18;
    /// Field number of
    /// [`inline_class_underlying_type_id`](Self::inline_class_underlying_type_id).
    pub const INLINE_CLASS_UNDERLYING_TYPE_ID: u32 = 19;
    /// Field number of [`context_receiver_type`](Self::context_receiver_type).
    pub const CONTEXT_RECEIVER_TYPE: u32 = 20;
    /// Field number of [`context_receiver_type_id`](Self::context_receiver_type_id).
    pub const CONTEXT_RECEIVER_TYPE_ID: u32 = 21;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 25;
    /// Field number of [`type_table`](Self::type_table).
    pub const TYPE_TABLE: u32 = 30;
    /// Field number of [`version_requirement`](Self::version_requirement).
    pub const VERSION_REQUIREMENT: u32 = 31;
    /// Field number of [`version_requirement_table`](Self::version_requirement_table).
    pub const VERSION_REQUIREMENT_TABLE: u32 = 32;
    /// Field number of [`compiler_plugin_data`](Self::compiler_plugin_data).
    pub const COMPILER_PLUGIN_DATA: u32 = 33;
    /// Field number of the JVM extension [`class_module_name`](Self::class_module_name).
    pub const CLASS_MODULE_NAME: u32 = 101;
    /// Field number of the JVM extension
    /// [`class_local_variable`](Self::class_local_variable).
    pub const CLASS_LOCAL_VARIABLE: u32 = 102;
    /// Field number of the JVM extension
    /// [`anonymous_object_origin_name`](Self::anonymous_object_origin_name).
    pub const ANONYMOUS_OBJECT_ORIGIN_NAME: u32 = 103;
    /// Field number of the JVM extension [`jvm_class_flags`](Self::jvm_class_flags).
    pub const JVM_CLASS_FLAGS: u32 = 104;
    /// Field number of the serialization plugin's extension
    /// [`properties_names_in_program_order`](Self::properties_names_in_program_order).
    pub const PROPERTIES_NAMES_IN_PROGRAM_ORDER: u32 = 18000;

    /// The flags with their default, 6.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(6)
    }
}

impl PbMessage for PbClass {
    const NAME: &'static str = "Class";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::SUPERTYPE_ID, _) => repeated_int32(&mut self.supertype_id, tag, r)?,
            (Self::FQ_NAME, V) => self.fq_name = Some(r.read_int32()?),
            (Self::COMPANION_OBJECT_NAME, V) => {
                self.companion_object_name = Some(r.read_int32()?);
            }
            (Self::TYPE_PARAMETER, L) => self.type_parameter.push(read_msg(r)?),
            (Self::SUPERTYPE, L) => self.supertype.push(read_msg(r)?),
            (Self::NESTED_CLASS_NAME, _) => repeated_int32(&mut self.nested_class_name, tag, r)?,
            (Self::CONSTRUCTOR, L) => self.constructor.push(read_msg(r)?),
            (Self::FUNCTION, L) => self.function.push(read_msg(r)?),
            (Self::PROPERTY, L) => self.property.push(read_msg(r)?),
            (Self::TYPE_ALIAS, L) => self.type_alias.push(read_msg(r)?),
            (Self::ENUM_ENTRY, L) => self.enum_entry.push(read_msg(r)?),
            (Self::SEALED_SUBCLASS_FQ_NAME, _) => {
                repeated_int32(&mut self.sealed_subclass_fq_name, tag, r)?;
            }
            (Self::INLINE_CLASS_UNDERLYING_PROPERTY_NAME, V) => {
                self.inline_class_underlying_property_name = Some(r.read_int32()?);
            }
            (Self::INLINE_CLASS_UNDERLYING_TYPE, L) => {
                merge_boxed(&mut self.inline_class_underlying_type, r)?;
            }
            (Self::INLINE_CLASS_UNDERLYING_TYPE_ID, V) => {
                self.inline_class_underlying_type_id = Some(r.read_int32()?);
            }
            (Self::CONTEXT_RECEIVER_TYPE, L) => self.context_receiver_type.push(read_msg(r)?),
            (Self::CONTEXT_RECEIVER_TYPE_ID, _) => {
                repeated_int32(&mut self.context_receiver_type_id, tag, r)?;
            }
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::TYPE_TABLE, L) => merge_msg(&mut self.type_table, r)?,
            (Self::VERSION_REQUIREMENT, _) => {
                repeated_int32(&mut self.version_requirement, tag, r)?;
            }
            (Self::VERSION_REQUIREMENT_TABLE, L) => {
                merge_msg(&mut self.version_requirement_table, r)?;
            }
            (Self::COMPILER_PLUGIN_DATA, L) => self.compiler_plugin_data.push(read_msg(r)?),
            (Self::CLASS_MODULE_NAME, V) => self.class_module_name = Some(r.read_int32()?),
            (Self::CLASS_LOCAL_VARIABLE, L) => self.class_local_variable.push(read_msg(r)?),
            (Self::ANONYMOUS_OBJECT_ORIGIN_NAME, V) => {
                self.anonymous_object_origin_name = Some(r.read_int32()?);
            }
            (Self::JVM_CLASS_FLAGS, V) => self.jvm_class_flags = Some(r.read_int32()?),
            (Self::PROPERTIES_NAMES_IN_PROGRAM_ORDER, _) => {
                repeated_int32(&mut self.properties_names_in_program_order, tag, r)?;
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.fq_name.is_some(), Self::NAME, "fq_name", self.at)?;
        check_all(&self.type_parameter)?;
        check_all(&self.supertype)?;
        check_all(&self.context_receiver_type)?;
        check_all(&self.constructor)?;
        check_all(&self.function)?;
        check_all(&self.property)?;
        check_all(&self.type_alias)?;
        check_all(&self.enum_entry)?;
        check_opt(self.inline_class_underlying_type.as_deref())?;
        check_all(&self.annotation)?;
        check_opt(self.type_table.as_ref())?;
        check_all(&self.compiler_plugin_data)?;
        check_all(&self.class_local_variable)
    }
}

/// `Package`: the top-level declarations of a file facade or multi-file class part
/// (`kotlin.Metadata` kinds 2 and 5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbPackage {
    /// Functions.
    pub function: Vec<PbFunction>,
    /// Properties.
    pub property: Vec<PbProperty>,
    /// Type aliases.
    pub type_alias: Vec<PbTypeAlias>,
    /// The type table.
    pub type_table: Option<PbTypeTable>,
    /// The version requirement table.
    pub version_requirement_table: Option<PbVersionRequirementTable>,
    /// JVM extension: string index of the module name; absent means `main`.
    pub package_module_name: Option<i32>,
    /// JVM extension: local delegated properties.
    pub package_local_variable: Vec<PbProperty>,
}

impl PbPackage {
    /// Field number of [`function`](Self::function).
    pub const FUNCTION: u32 = 3;
    /// Field number of [`property`](Self::property).
    pub const PROPERTY: u32 = 4;
    /// Field number of [`type_alias`](Self::type_alias).
    pub const TYPE_ALIAS: u32 = 5;
    /// Field number of [`type_table`](Self::type_table).
    pub const TYPE_TABLE: u32 = 30;
    /// Field number of [`version_requirement_table`](Self::version_requirement_table).
    pub const VERSION_REQUIREMENT_TABLE: u32 = 32;
    /// Field number of the JVM extension
    /// [`package_module_name`](Self::package_module_name).
    pub const PACKAGE_MODULE_NAME: u32 = 101;
    /// Field number of the JVM extension
    /// [`package_local_variable`](Self::package_local_variable).
    pub const PACKAGE_LOCAL_VARIABLE: u32 = 102;
}

impl PbMessage for PbPackage {
    const NAME: &'static str = "Package";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FUNCTION, L) => self.function.push(read_msg(r)?),
            (Self::PROPERTY, L) => self.property.push(read_msg(r)?),
            (Self::TYPE_ALIAS, L) => self.type_alias.push(read_msg(r)?),
            (Self::TYPE_TABLE, L) => merge_msg(&mut self.type_table, r)?,
            (Self::VERSION_REQUIREMENT_TABLE, L) => {
                merge_msg(&mut self.version_requirement_table, r)?;
            }
            (Self::PACKAGE_MODULE_NAME, V) => self.package_module_name = Some(r.read_int32()?),
            (Self::PACKAGE_LOCAL_VARIABLE, L) => self.package_local_variable.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.function)?;
        check_all(&self.property)?;
        check_all(&self.type_alias)?;
        check_opt(self.type_table.as_ref())?;
        check_all(&self.package_local_variable)
    }
}

/// `TypeTable`: types that other messages refer to by index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbTypeTable {
    /// The types.
    pub type_: Vec<PbType>,
    /// Index from which every type of the table is nullable. When the field is present,
    /// even as -1, the types at or after it are nullable; when it is absent, none is.
    pub first_nullable: Option<i32>,
}

impl PbTypeTable {
    /// Field number of [`type_`](Self::type_).
    pub const TYPE: u32 = 1;
    /// Field number of [`first_nullable`](Self::first_nullable).
    pub const FIRST_NULLABLE: u32 = 2;
}

impl PbMessage for PbTypeTable {
    const NAME: &'static str = "TypeTable";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::TYPE, WireType::LengthDelimited) => self.type_.push(read_msg(r)?),
            (Self::FIRST_NULLABLE, WireType::Varint) => {
                self.first_nullable = Some(r.read_int32()?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.type_)
    }
}

/// `Constructor`: a constructor of a class.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbConstructor {
    /// Constructor flags; default 6, public without annotations.
    pub flags: Option<i32>,
    /// Value parameters.
    pub value_parameter: Vec<PbValueParameter>,
    /// Indices into the version requirement table.
    pub version_requirement: Vec<i32>,
    /// Data of compiler plugins.
    pub compiler_plugin_data: Vec<PbCompilerPluginData>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// JVM extension: the JVM signature, when it is not the trivial one.
    pub constructor_signature: Option<PbJvmMethodSignature>,
}

impl PbConstructor {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`value_parameter`](Self::value_parameter).
    pub const VALUE_PARAMETER: u32 = 2;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 3;
    /// Field number of [`version_requirement`](Self::version_requirement).
    pub const VERSION_REQUIREMENT: u32 = 31;
    /// Field number of [`compiler_plugin_data`](Self::compiler_plugin_data).
    pub const COMPILER_PLUGIN_DATA: u32 = 32;
    /// Field number of the JVM extension
    /// [`constructor_signature`](Self::constructor_signature).
    pub const CONSTRUCTOR_SIGNATURE: u32 = 100;

    /// The flags with their default, 6.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(6)
    }
}

impl PbMessage for PbConstructor {
    const NAME: &'static str = "Constructor";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::VALUE_PARAMETER, L) => self.value_parameter.push(read_msg(r)?),
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::VERSION_REQUIREMENT, _) => {
                repeated_int32(&mut self.version_requirement, tag, r)?;
            }
            (Self::COMPILER_PLUGIN_DATA, L) => self.compiler_plugin_data.push(read_msg(r)?),
            (Self::CONSTRUCTOR_SIGNATURE, L) => merge_msg(&mut self.constructor_signature, r)?,
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.value_parameter)?;
        check_all(&self.compiler_plugin_data)?;
        check_all(&self.annotation)
    }
}

/// `Function`: a function, or the lambda of a synthetic class (`kotlin.Metadata`
/// kind 3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbFunction {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Function flags; default 6, a public final function without annotations.
    pub flags: Option<i32>,
    /// Flags of an old layout; default 6. Kotlin reads [`flags`](Self::flags) only.
    pub old_flags: Option<i32>,
    /// String index of the name (required).
    pub name: Option<i32>,
    /// Return type.
    pub return_type: Option<Box<PbType>>,
    /// Type table index of the return type.
    pub return_type_id: Option<i32>,
    /// Type parameters.
    pub type_parameter: Vec<PbTypeParameter>,
    /// Extension receiver type.
    pub receiver_type: Option<Box<PbType>>,
    /// Type table index of the extension receiver type.
    pub receiver_type_id: Option<i32>,
    /// Receiver type of a companion extension.
    pub companion_extension_receiver_type: Option<Box<PbType>>,
    /// Type table index of the companion extension receiver type.
    pub companion_extension_receiver_type_id: Option<i32>,
    /// Context receiver types (the predecessor of context parameters).
    pub context_receiver_type: Vec<PbType>,
    /// Type table indices of context receiver types.
    pub context_receiver_type_id: Vec<i32>,
    /// Context parameters.
    pub context_parameter: Vec<PbValueParameter>,
    /// Value parameters.
    pub value_parameter: Vec<PbValueParameter>,
    /// The type table, used by a lambda's function only.
    pub type_table: Option<PbTypeTable>,
    /// Indices into the version requirement table.
    pub version_requirement: Vec<i32>,
    /// The contract.
    pub contract: Option<PbContract>,
    /// Data of compiler plugins.
    pub compiler_plugin_data: Vec<PbCompilerPluginData>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// Annotations of the extension receiver.
    pub extension_receiver_annotation: Vec<PbAnnotation>,
    /// JVM extension: the JVM signature, when it is not the trivial one.
    pub method_signature: Option<PbJvmMethodSignature>,
    /// JVM extension: string index of the JVM name of the lambda class this one is
    /// copied from (for lambdas of inline functions).
    pub lambda_class_origin_name: Option<i32>,
}

impl PbFunction {
    /// Field number of [`old_flags`](Self::old_flags).
    pub const OLD_FLAGS: u32 = 1;
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 2;
    /// Field number of [`return_type`](Self::return_type).
    pub const RETURN_TYPE: u32 = 3;
    /// Field number of [`type_parameter`](Self::type_parameter).
    pub const TYPE_PARAMETER: u32 = 4;
    /// Field number of [`receiver_type`](Self::receiver_type).
    pub const RECEIVER_TYPE: u32 = 5;
    /// Field number of [`value_parameter`](Self::value_parameter).
    pub const VALUE_PARAMETER: u32 = 6;
    /// Field number of [`return_type_id`](Self::return_type_id).
    pub const RETURN_TYPE_ID: u32 = 7;
    /// Field number of [`receiver_type_id`](Self::receiver_type_id).
    pub const RECEIVER_TYPE_ID: u32 = 8;
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 9;
    /// Field number of [`context_receiver_type`](Self::context_receiver_type).
    pub const CONTEXT_RECEIVER_TYPE: u32 = 10;
    /// Field number of [`context_receiver_type_id`](Self::context_receiver_type_id).
    pub const CONTEXT_RECEIVER_TYPE_ID: u32 = 11;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 12;
    /// Field number of [`context_parameter`](Self::context_parameter).
    pub const CONTEXT_PARAMETER: u32 = 13;
    /// Field number of
    /// [`companion_extension_receiver_type`](Self::companion_extension_receiver_type).
    pub const COMPANION_EXTENSION_RECEIVER_TYPE: u32 = 14;
    /// Field number of
    /// [`companion_extension_receiver_type_id`](Self::companion_extension_receiver_type_id).
    pub const COMPANION_EXTENSION_RECEIVER_TYPE_ID: u32 = 15;
    /// Field number of [`type_table`](Self::type_table).
    pub const TYPE_TABLE: u32 = 30;
    /// Field number of [`version_requirement`](Self::version_requirement).
    pub const VERSION_REQUIREMENT: u32 = 31;
    /// Field number of [`contract`](Self::contract).
    pub const CONTRACT: u32 = 32;
    /// Field number of [`compiler_plugin_data`](Self::compiler_plugin_data).
    pub const COMPILER_PLUGIN_DATA: u32 = 33;
    /// Field number of
    /// [`extension_receiver_annotation`](Self::extension_receiver_annotation).
    pub const EXTENSION_RECEIVER_ANNOTATION: u32 = 34;
    /// Field number of the JVM extension [`method_signature`](Self::method_signature).
    pub const METHOD_SIGNATURE: u32 = 100;
    /// Field number of the JVM extension
    /// [`lambda_class_origin_name`](Self::lambda_class_origin_name).
    pub const LAMBDA_CLASS_ORIGIN_NAME: u32 = 101;

    /// The flags with their default, 6.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(6)
    }
}

impl PbMessage for PbFunction {
    const NAME: &'static str = "Function";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::OLD_FLAGS, V) => self.old_flags = Some(r.read_int32()?),
            (Self::NAME_FIELD, V) => self.name = Some(r.read_int32()?),
            (Self::RETURN_TYPE, L) => merge_boxed(&mut self.return_type, r)?,
            (Self::TYPE_PARAMETER, L) => self.type_parameter.push(read_msg(r)?),
            (Self::RECEIVER_TYPE, L) => merge_boxed(&mut self.receiver_type, r)?,
            (Self::VALUE_PARAMETER, L) => self.value_parameter.push(read_msg(r)?),
            (Self::RETURN_TYPE_ID, V) => self.return_type_id = Some(r.read_int32()?),
            (Self::RECEIVER_TYPE_ID, V) => self.receiver_type_id = Some(r.read_int32()?),
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::CONTEXT_RECEIVER_TYPE, L) => self.context_receiver_type.push(read_msg(r)?),
            (Self::CONTEXT_RECEIVER_TYPE_ID, _) => {
                repeated_int32(&mut self.context_receiver_type_id, tag, r)?;
            }
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::CONTEXT_PARAMETER, L) => self.context_parameter.push(read_msg(r)?),
            (Self::COMPANION_EXTENSION_RECEIVER_TYPE, L) => {
                merge_boxed(&mut self.companion_extension_receiver_type, r)?;
            }
            (Self::COMPANION_EXTENSION_RECEIVER_TYPE_ID, V) => {
                self.companion_extension_receiver_type_id = Some(r.read_int32()?);
            }
            (Self::TYPE_TABLE, L) => merge_msg(&mut self.type_table, r)?,
            (Self::VERSION_REQUIREMENT, _) => {
                repeated_int32(&mut self.version_requirement, tag, r)?;
            }
            (Self::CONTRACT, L) => merge_msg(&mut self.contract, r)?,
            (Self::COMPILER_PLUGIN_DATA, L) => self.compiler_plugin_data.push(read_msg(r)?),
            (Self::EXTENSION_RECEIVER_ANNOTATION, L) => {
                self.extension_receiver_annotation.push(read_msg(r)?);
            }
            (Self::METHOD_SIGNATURE, L) => merge_msg(&mut self.method_signature, r)?,
            (Self::LAMBDA_CLASS_ORIGIN_NAME, V) => {
                self.lambda_class_origin_name = Some(r.read_int32()?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.name.is_some(), Self::NAME, "name", self.at)?;
        check_opt(self.return_type.as_deref())?;
        check_all(&self.type_parameter)?;
        check_opt(self.receiver_type.as_deref())?;
        check_opt(self.companion_extension_receiver_type.as_deref())?;
        check_all(&self.context_receiver_type)?;
        check_all(&self.context_parameter)?;
        check_all(&self.value_parameter)?;
        check_opt(self.type_table.as_ref())?;
        check_opt(self.contract.as_ref())?;
        check_all(&self.compiler_plugin_data)?;
        check_all(&self.annotation)?;
        check_all(&self.extension_receiver_annotation)
    }
}

/// `Property`: a property.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbProperty {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Property flags; default 518, a public final property with a getter.
    pub flags: Option<i32>,
    /// Flags of an old layout; default 2054. Kotlin reads [`flags`](Self::flags) only.
    pub old_flags: Option<i32>,
    /// String index of the name (required).
    pub name: Option<i32>,
    /// The property's type.
    pub return_type: Option<Box<PbType>>,
    /// Type table index of the property's type.
    pub return_type_id: Option<i32>,
    /// Type parameters.
    pub type_parameter: Vec<PbTypeParameter>,
    /// Extension receiver type.
    pub receiver_type: Option<Box<PbType>>,
    /// Type table index of the extension receiver type.
    pub receiver_type_id: Option<i32>,
    /// Receiver type of a companion extension.
    pub companion_extension_receiver_type: Option<Box<PbType>>,
    /// Type table index of the companion extension receiver type.
    pub companion_extension_receiver_type_id: Option<i32>,
    /// Context receiver types.
    pub context_receiver_type: Vec<PbType>,
    /// Type table indices of context receiver types.
    pub context_receiver_type_id: Vec<i32>,
    /// Context parameters.
    pub context_parameter: Vec<PbValueParameter>,
    /// The setter's value parameter, when it is not the default one.
    pub setter_value_parameter: Option<PbValueParameter>,
    /// Getter flags; absent means derived from the property flags.
    pub getter_flags: Option<i32>,
    /// Setter flags; absent means derived from the property flags.
    pub setter_flags: Option<i32>,
    /// Indices into the version requirement table.
    pub version_requirement: Vec<i32>,
    /// Data of compiler plugins.
    pub compiler_plugin_data: Vec<PbCompilerPluginData>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// Annotations of the getter.
    pub getter_annotation: Vec<PbAnnotation>,
    /// Annotations of the setter.
    pub setter_annotation: Vec<PbAnnotation>,
    /// Annotations of the extension receiver.
    pub extension_receiver_annotation: Vec<PbAnnotation>,
    /// Annotations of the backing field.
    pub backing_field_annotation: Vec<PbAnnotation>,
    /// Annotations of the delegate field.
    pub delegate_field_annotation: Vec<PbAnnotation>,
    /// The getter's contract.
    pub getter_contract: Option<PbContract>,
    /// The setter's contract.
    pub setter_contract: Option<PbContract>,
    /// JVM extension: the JVM signatures of the field and the accessors.
    pub property_signature: Option<PbJvmPropertySignature>,
    /// JVM extension: property flags of the JVM back end; default 0.
    pub jvm_flags: Option<i32>,
}

impl PbProperty {
    /// Field number of [`old_flags`](Self::old_flags).
    pub const OLD_FLAGS: u32 = 1;
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 2;
    /// Field number of [`return_type`](Self::return_type).
    pub const RETURN_TYPE: u32 = 3;
    /// Field number of [`type_parameter`](Self::type_parameter).
    pub const TYPE_PARAMETER: u32 = 4;
    /// Field number of [`receiver_type`](Self::receiver_type).
    pub const RECEIVER_TYPE: u32 = 5;
    /// Field number of [`setter_value_parameter`](Self::setter_value_parameter).
    pub const SETTER_VALUE_PARAMETER: u32 = 6;
    /// Field number of [`getter_flags`](Self::getter_flags).
    pub const GETTER_FLAGS: u32 = 7;
    /// Field number of [`setter_flags`](Self::setter_flags).
    pub const SETTER_FLAGS: u32 = 8;
    /// Field number of [`return_type_id`](Self::return_type_id).
    pub const RETURN_TYPE_ID: u32 = 9;
    /// Field number of [`receiver_type_id`](Self::receiver_type_id).
    pub const RECEIVER_TYPE_ID: u32 = 10;
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 11;
    /// Field number of [`context_receiver_type`](Self::context_receiver_type).
    pub const CONTEXT_RECEIVER_TYPE: u32 = 12;
    /// Field number of [`context_receiver_type_id`](Self::context_receiver_type_id).
    pub const CONTEXT_RECEIVER_TYPE_ID: u32 = 13;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 14;
    /// Field number of [`getter_annotation`](Self::getter_annotation).
    pub const GETTER_ANNOTATION: u32 = 15;
    /// Field number of [`setter_annotation`](Self::setter_annotation).
    pub const SETTER_ANNOTATION: u32 = 16;
    /// Field number of [`context_parameter`](Self::context_parameter).
    pub const CONTEXT_PARAMETER: u32 = 17;
    /// Field number of
    /// [`companion_extension_receiver_type`](Self::companion_extension_receiver_type).
    pub const COMPANION_EXTENSION_RECEIVER_TYPE: u32 = 18;
    /// Field number of
    /// [`companion_extension_receiver_type_id`](Self::companion_extension_receiver_type_id).
    pub const COMPANION_EXTENSION_RECEIVER_TYPE_ID: u32 = 19;
    /// Field number of [`version_requirement`](Self::version_requirement).
    pub const VERSION_REQUIREMENT: u32 = 31;
    /// Field number of [`compiler_plugin_data`](Self::compiler_plugin_data).
    pub const COMPILER_PLUGIN_DATA: u32 = 32;
    /// Field number of
    /// [`extension_receiver_annotation`](Self::extension_receiver_annotation).
    pub const EXTENSION_RECEIVER_ANNOTATION: u32 = 33;
    /// Field number of [`backing_field_annotation`](Self::backing_field_annotation).
    pub const BACKING_FIELD_ANNOTATION: u32 = 34;
    /// Field number of [`delegate_field_annotation`](Self::delegate_field_annotation).
    pub const DELEGATE_FIELD_ANNOTATION: u32 = 35;
    /// Field number of [`getter_contract`](Self::getter_contract).
    pub const GETTER_CONTRACT: u32 = 40;
    /// Field number of [`setter_contract`](Self::setter_contract).
    pub const SETTER_CONTRACT: u32 = 41;
    /// Field number of the JVM extension [`property_signature`](Self::property_signature).
    pub const PROPERTY_SIGNATURE: u32 = 100;
    /// Field number of the JVM extension [`jvm_flags`](Self::jvm_flags).
    pub const JVM_FLAGS: u32 = 101;

    /// The flags with their default, 518.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(518)
    }
}

impl PbMessage for PbProperty {
    const NAME: &'static str = "Property";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::OLD_FLAGS, V) => self.old_flags = Some(r.read_int32()?),
            (Self::NAME_FIELD, V) => self.name = Some(r.read_int32()?),
            (Self::RETURN_TYPE, L) => merge_boxed(&mut self.return_type, r)?,
            (Self::TYPE_PARAMETER, L) => self.type_parameter.push(read_msg(r)?),
            (Self::RECEIVER_TYPE, L) => merge_boxed(&mut self.receiver_type, r)?,
            (Self::SETTER_VALUE_PARAMETER, L) => {
                merge_msg(&mut self.setter_value_parameter, r)?;
            }
            (Self::GETTER_FLAGS, V) => self.getter_flags = Some(r.read_int32()?),
            (Self::SETTER_FLAGS, V) => self.setter_flags = Some(r.read_int32()?),
            (Self::RETURN_TYPE_ID, V) => self.return_type_id = Some(r.read_int32()?),
            (Self::RECEIVER_TYPE_ID, V) => self.receiver_type_id = Some(r.read_int32()?),
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::CONTEXT_RECEIVER_TYPE, L) => self.context_receiver_type.push(read_msg(r)?),
            (Self::CONTEXT_RECEIVER_TYPE_ID, _) => {
                repeated_int32(&mut self.context_receiver_type_id, tag, r)?;
            }
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::GETTER_ANNOTATION, L) => self.getter_annotation.push(read_msg(r)?),
            (Self::SETTER_ANNOTATION, L) => self.setter_annotation.push(read_msg(r)?),
            (Self::CONTEXT_PARAMETER, L) => self.context_parameter.push(read_msg(r)?),
            (Self::COMPANION_EXTENSION_RECEIVER_TYPE, L) => {
                merge_boxed(&mut self.companion_extension_receiver_type, r)?;
            }
            (Self::COMPANION_EXTENSION_RECEIVER_TYPE_ID, V) => {
                self.companion_extension_receiver_type_id = Some(r.read_int32()?);
            }
            (Self::VERSION_REQUIREMENT, _) => {
                repeated_int32(&mut self.version_requirement, tag, r)?;
            }
            (Self::COMPILER_PLUGIN_DATA, L) => self.compiler_plugin_data.push(read_msg(r)?),
            (Self::EXTENSION_RECEIVER_ANNOTATION, L) => {
                self.extension_receiver_annotation.push(read_msg(r)?);
            }
            (Self::BACKING_FIELD_ANNOTATION, L) => {
                self.backing_field_annotation.push(read_msg(r)?);
            }
            (Self::DELEGATE_FIELD_ANNOTATION, L) => {
                self.delegate_field_annotation.push(read_msg(r)?);
            }
            (Self::GETTER_CONTRACT, L) => merge_msg(&mut self.getter_contract, r)?,
            (Self::SETTER_CONTRACT, L) => merge_msg(&mut self.setter_contract, r)?,
            (Self::PROPERTY_SIGNATURE, L) => merge_msg(&mut self.property_signature, r)?,
            (Self::JVM_FLAGS, V) => self.jvm_flags = Some(r.read_int32()?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.name.is_some(), Self::NAME, "name", self.at)?;
        check_opt(self.return_type.as_deref())?;
        check_all(&self.type_parameter)?;
        check_opt(self.receiver_type.as_deref())?;
        check_opt(self.companion_extension_receiver_type.as_deref())?;
        check_all(&self.context_receiver_type)?;
        check_all(&self.context_parameter)?;
        check_opt(self.setter_value_parameter.as_ref())?;
        check_all(&self.compiler_plugin_data)?;
        check_all(&self.annotation)?;
        check_all(&self.getter_annotation)?;
        check_all(&self.setter_annotation)?;
        check_all(&self.extension_receiver_annotation)?;
        check_all(&self.backing_field_annotation)?;
        check_all(&self.delegate_field_annotation)?;
        check_opt(self.getter_contract.as_ref())?;
        check_opt(self.setter_contract.as_ref())
    }
}

/// `ValueParameter`: a value or context parameter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbValueParameter {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Parameter flags; default 0.
    pub flags: Option<i32>,
    /// String index of the name (required).
    pub name: Option<i32>,
    /// The parameter's type.
    pub type_: Option<Box<PbType>>,
    /// Type table index of the parameter's type.
    pub type_id: Option<i32>,
    /// Element type of a `vararg` parameter.
    pub vararg_element_type: Option<Box<PbType>>,
    /// Type table index of the element type of a `vararg` parameter.
    pub vararg_element_type_id: Option<i32>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// Default value of a parameter of an annotation class.
    pub annotation_parameter_default_value: Option<PbAnnotationValue>,
    /// Equality bound type.
    pub equality_bound_type: Option<Box<PbType>>,
    /// Type table index of the equality bound type.
    pub equality_bound_type_id: Option<i32>,
}

impl PbValueParameter {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 2;
    /// Field number of [`type_`](Self::type_).
    pub const TYPE: u32 = 3;
    /// Field number of [`vararg_element_type`](Self::vararg_element_type).
    pub const VARARG_ELEMENT_TYPE: u32 = 4;
    /// Field number of [`type_id`](Self::type_id).
    pub const TYPE_ID: u32 = 5;
    /// Field number of [`vararg_element_type_id`](Self::vararg_element_type_id).
    pub const VARARG_ELEMENT_TYPE_ID: u32 = 6;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 7;
    /// Field number of
    /// [`annotation_parameter_default_value`](Self::annotation_parameter_default_value).
    pub const ANNOTATION_PARAMETER_DEFAULT_VALUE: u32 = 8;
    /// Field number of [`equality_bound_type`](Self::equality_bound_type).
    pub const EQUALITY_BOUND_TYPE: u32 = 9;
    /// Field number of [`equality_bound_type_id`](Self::equality_bound_type_id).
    pub const EQUALITY_BOUND_TYPE_ID: u32 = 10;

    /// The flags with their default, 0.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(0)
    }
}

impl PbMessage for PbValueParameter {
    const NAME: &'static str = "ValueParameter";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::NAME_FIELD, V) => self.name = Some(r.read_int32()?),
            (Self::TYPE, L) => merge_boxed(&mut self.type_, r)?,
            (Self::VARARG_ELEMENT_TYPE, L) => merge_boxed(&mut self.vararg_element_type, r)?,
            (Self::TYPE_ID, V) => self.type_id = Some(r.read_int32()?),
            (Self::VARARG_ELEMENT_TYPE_ID, V) => {
                self.vararg_element_type_id = Some(r.read_int32()?);
            }
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::ANNOTATION_PARAMETER_DEFAULT_VALUE, L) => {
                merge_msg(&mut self.annotation_parameter_default_value, r)?;
            }
            (Self::EQUALITY_BOUND_TYPE, L) => merge_boxed(&mut self.equality_bound_type, r)?,
            (Self::EQUALITY_BOUND_TYPE_ID, V) => {
                self.equality_bound_type_id = Some(r.read_int32()?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.name.is_some(), Self::NAME, "name", self.at)?;
        check_opt(self.type_.as_deref())?;
        check_opt(self.vararg_element_type.as_deref())?;
        check_all(&self.annotation)?;
        check_opt(self.annotation_parameter_default_value.as_ref())?;
        check_opt(self.equality_bound_type.as_deref())
    }
}

/// `TypeAlias`: a type alias.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbTypeAlias {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// Type alias flags; default 6, public without annotations.
    pub flags: Option<i32>,
    /// String index of the name (required).
    pub name: Option<i32>,
    /// Type parameters.
    pub type_parameter: Vec<PbTypeParameter>,
    /// The type as written on the right-hand side.
    pub underlying_type: Option<Box<PbType>>,
    /// Type table index of the underlying type.
    pub underlying_type_id: Option<i32>,
    /// The underlying type with every type alias expanded.
    pub expanded_type: Option<Box<PbType>>,
    /// Type table index of the expanded type.
    pub expanded_type_id: Option<i32>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
    /// Indices into the version requirement table.
    pub version_requirement: Vec<i32>,
    /// Data of compiler plugins.
    pub compiler_plugin_data: Vec<PbCompilerPluginData>,
}

impl PbTypeAlias {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 2;
    /// Field number of [`type_parameter`](Self::type_parameter).
    pub const TYPE_PARAMETER: u32 = 3;
    /// Field number of [`underlying_type`](Self::underlying_type).
    pub const UNDERLYING_TYPE: u32 = 4;
    /// Field number of [`underlying_type_id`](Self::underlying_type_id).
    pub const UNDERLYING_TYPE_ID: u32 = 5;
    /// Field number of [`expanded_type`](Self::expanded_type).
    pub const EXPANDED_TYPE: u32 = 6;
    /// Field number of [`expanded_type_id`](Self::expanded_type_id).
    pub const EXPANDED_TYPE_ID: u32 = 7;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 8;
    /// Field number of [`version_requirement`](Self::version_requirement).
    pub const VERSION_REQUIREMENT: u32 = 31;
    /// Field number of [`compiler_plugin_data`](Self::compiler_plugin_data).
    pub const COMPILER_PLUGIN_DATA: u32 = 32;

    /// The flags with their default, 6.
    #[must_use]
    pub fn flags(&self) -> i32 {
        self.flags.unwrap_or(6)
    }
}

impl PbMessage for PbTypeAlias {
    const NAME: &'static str = "TypeAlias";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::NAME_FIELD, V) => self.name = Some(r.read_int32()?),
            (Self::TYPE_PARAMETER, L) => self.type_parameter.push(read_msg(r)?),
            (Self::UNDERLYING_TYPE, L) => merge_boxed(&mut self.underlying_type, r)?,
            (Self::UNDERLYING_TYPE_ID, V) => self.underlying_type_id = Some(r.read_int32()?),
            (Self::EXPANDED_TYPE, L) => merge_boxed(&mut self.expanded_type, r)?,
            (Self::EXPANDED_TYPE_ID, V) => self.expanded_type_id = Some(r.read_int32()?),
            (Self::ANNOTATION, L) => self.annotation.push(read_msg(r)?),
            (Self::VERSION_REQUIREMENT, _) => {
                repeated_int32(&mut self.version_requirement, tag, r)?;
            }
            (Self::COMPILER_PLUGIN_DATA, L) => self.compiler_plugin_data.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.name.is_some(), Self::NAME, "name", self.at)?;
        check_all(&self.type_parameter)?;
        check_opt(self.underlying_type.as_deref())?;
        check_opt(self.expanded_type.as_deref())?;
        check_all(&self.annotation)?;
        check_all(&self.compiler_plugin_data)
    }
}

/// `EnumEntry`: an entry of an enum class.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbEnumEntry {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// String index of the name. Optional in the schema; Kotlin requires it.
    pub name: Option<i32>,
    /// Annotations.
    pub annotation: Vec<PbAnnotation>,
}

impl PbEnumEntry {
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 1;
    /// Field number of [`annotation`](Self::annotation).
    pub const ANNOTATION: u32 = 2;
}

impl PbMessage for PbEnumEntry {
    const NAME: &'static str = "EnumEntry";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::NAME_FIELD, WireType::Varint) => self.name = Some(r.read_int32()?),
            (Self::ANNOTATION, WireType::LengthDelimited) => self.annotation.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.annotation)
    }
}

/// `VersionRequirement`: the compiler, language or API version a declaration needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbVersionRequirement {
    /// The version packed as `(patch << 7) + (minor << 3) + major`.
    pub version: Option<i32>,
    /// The version packed as `(patch << 16) + (minor << 8) + major`; takes priority
    /// over [`version`](Self::version).
    pub version_full: Option<i32>,
    /// The level of the diagnostic; default [`KmVersionRequirementLevel::Error`].
    pub level: Option<KmVersionRequirementLevel>,
    /// Error code of the diagnostic.
    pub error_code: Option<i32>,
    /// String index of the diagnostic message.
    pub message: Option<i32>,
    /// Which version is required; default
    /// [`KmVersionRequirementVersionKind::LanguageVersion`].
    pub version_kind: Option<KmVersionRequirementVersionKind>,
}

impl PbVersionRequirement {
    /// Field number of [`version`](Self::version).
    pub const VERSION: u32 = 1;
    /// Field number of [`version_full`](Self::version_full).
    pub const VERSION_FULL: u32 = 2;
    /// Field number of [`level`](Self::level).
    pub const LEVEL: u32 = 3;
    /// Field number of [`error_code`](Self::error_code).
    pub const ERROR_CODE: u32 = 4;
    /// Field number of [`message`](Self::message).
    pub const MESSAGE: u32 = 5;
    /// Field number of [`version_kind`](Self::version_kind).
    pub const VERSION_KIND: u32 = 6;
}

impl PbMessage for PbVersionRequirement {
    const NAME: &'static str = "VersionRequirement";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::Varint as V;
        match (tag.field, tag.wire_type) {
            (Self::VERSION, V) => self.version = Some(r.read_int32()?),
            (Self::VERSION_FULL, V) => self.version_full = Some(r.read_int32()?),
            (Self::LEVEL, V) => {
                if let Some(l) = KmVersionRequirementLevel::from_number(r.read_enum()?) {
                    self.level = Some(l);
                }
            }
            (Self::ERROR_CODE, V) => self.error_code = Some(r.read_int32()?),
            (Self::MESSAGE, V) => self.message = Some(r.read_int32()?),
            (Self::VERSION_KIND, V) => {
                if let Some(k) = KmVersionRequirementVersionKind::from_number(r.read_enum()?) {
                    self.version_kind = Some(k);
                }
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `VersionRequirementTable`: the version requirements that declarations refer to by
/// index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbVersionRequirementTable {
    /// The requirements.
    pub requirement: Vec<PbVersionRequirement>,
}

impl PbVersionRequirementTable {
    /// Field number of [`requirement`](Self::requirement).
    pub const REQUIREMENT: u32 = 1;
}

impl PbMessage for PbVersionRequirementTable {
    const NAME: &'static str = "VersionRequirementTable";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::REQUIREMENT, WireType::LengthDelimited) => {
                self.requirement.push(read_msg(r)?);
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `Contract`: the contract of a function.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbContract {
    /// The effects.
    pub effect: Vec<PbEffect>,
}

impl PbContract {
    /// Field number of [`effect`](Self::effect).
    pub const EFFECT: u32 = 1;
}

impl PbMessage for PbContract {
    const NAME: &'static str = "Contract";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::EFFECT, WireType::LengthDelimited) => self.effect.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.effect)
    }
}

/// `Effect`: one effect of a contract.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbEffect {
    /// The effect; an effect without one is ignored.
    pub effect_type: Option<KmEffectType>,
    /// The arguments of the effect.
    pub effect_constructor_argument: Vec<PbExpression>,
    /// The condition or conclusion of a conditional effect.
    pub conclusion_of_conditional_effect: Option<PbExpression>,
    /// How often a `callsInPlace` lambda is invoked.
    pub kind: Option<KmEffectInvocationKind>,
    /// How the conditional part is to be read.
    pub condition_kind: Option<PbEffectConditionKind>,
}

impl PbEffect {
    /// Field number of [`effect_type`](Self::effect_type).
    pub const EFFECT_TYPE: u32 = 1;
    /// Field number of [`effect_constructor_argument`](Self::effect_constructor_argument).
    pub const EFFECT_CONSTRUCTOR_ARGUMENT: u32 = 2;
    /// Field number of
    /// [`conclusion_of_conditional_effect`](Self::conclusion_of_conditional_effect).
    pub const CONCLUSION_OF_CONDITIONAL_EFFECT: u32 = 3;
    /// Field number of [`kind`](Self::kind).
    pub const KIND: u32 = 4;
    /// Field number of [`condition_kind`](Self::condition_kind).
    pub const CONDITION_KIND: u32 = 5;
}

impl PbMessage for PbEffect {
    const NAME: &'static str = "Effect";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::EFFECT_TYPE, V) => {
                if let Some(t) = KmEffectType::from_number(r.read_enum()?) {
                    self.effect_type = Some(t);
                }
            }
            (Self::EFFECT_CONSTRUCTOR_ARGUMENT, L) => {
                self.effect_constructor_argument.push(read_msg(r)?);
            }
            (Self::CONCLUSION_OF_CONDITIONAL_EFFECT, L) => {
                merge_msg(&mut self.conclusion_of_conditional_effect, r)?;
            }
            (Self::KIND, V) => {
                if let Some(k) = KmEffectInvocationKind::from_number(r.read_enum()?) {
                    self.kind = Some(k);
                }
            }
            (Self::CONDITION_KIND, V) => {
                if let Some(k) = PbEffectConditionKind::from_number(r.read_enum()?) {
                    self.condition_kind = Some(k);
                }
            }
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_all(&self.effect_constructor_argument)?;
        check_opt(self.conclusion_of_conditional_effect.as_ref())
    }
}

/// `Expression`: a boolean expression of a contract.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PbExpression {
    /// Flags: bit 0 negated, bit 1 is-null predicate; default 0.
    pub flags: Option<i32>,
    /// One-based index of the value parameter it refers to; 0 is the extension
    /// receiver.
    pub value_parameter_reference: Option<i32>,
    /// A constant.
    pub constant_value: Option<KmConstantValue>,
    /// The type of an `is` predicate.
    pub is_instance_type: Option<Box<PbType>>,
    /// Type table index of the type of an `is` predicate.
    pub is_instance_type_id: Option<i32>,
    /// Operands of a conjunction.
    pub and_argument: Vec<PbExpression>,
    /// Operands of a disjunction.
    pub or_argument: Vec<PbExpression>,
}

impl PbExpression {
    /// Field number of [`flags`](Self::flags).
    pub const FLAGS: u32 = 1;
    /// Field number of [`value_parameter_reference`](Self::value_parameter_reference).
    pub const VALUE_PARAMETER_REFERENCE: u32 = 2;
    /// Field number of [`constant_value`](Self::constant_value).
    pub const CONSTANT_VALUE: u32 = 3;
    /// Field number of [`is_instance_type`](Self::is_instance_type).
    pub const IS_INSTANCE_TYPE: u32 = 4;
    /// Field number of [`is_instance_type_id`](Self::is_instance_type_id).
    pub const IS_INSTANCE_TYPE_ID: u32 = 5;
    /// Field number of [`and_argument`](Self::and_argument).
    pub const AND_ARGUMENT: u32 = 6;
    /// Field number of [`or_argument`](Self::or_argument).
    pub const OR_ARGUMENT: u32 = 7;
}

impl PbMessage for PbExpression {
    const NAME: &'static str = "Expression";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::FLAGS, V) => self.flags = Some(r.read_int32()?),
            (Self::VALUE_PARAMETER_REFERENCE, V) => {
                self.value_parameter_reference = Some(r.read_int32()?);
            }
            (Self::CONSTANT_VALUE, V) => {
                if let Some(c) = KmConstantValue::from_number(r.read_enum()?) {
                    self.constant_value = Some(c);
                }
            }
            (Self::IS_INSTANCE_TYPE, L) => merge_boxed(&mut self.is_instance_type, r)?,
            (Self::IS_INSTANCE_TYPE_ID, V) => self.is_instance_type_id = Some(r.read_int32()?),
            (Self::AND_ARGUMENT, L) => self.and_argument.push(read_msg(r)?),
            (Self::OR_ARGUMENT, L) => self.or_argument.push(read_msg(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        check_opt(self.is_instance_type.as_deref())?;
        check_all(&self.and_argument)?;
        check_all(&self.or_argument)
    }
}

/// `CompilerPluginData`: data a compiler plugin attached to a declaration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbCompilerPluginData {
    /// Where the message starts in the protobuf data, for errors: the offset of its
    /// first byte, after its tag and length (0 for a message built in code). A message
    /// merged from several occurrences keeps the first one's.
    pub at: usize,
    /// String index of the plugin id (required).
    pub plugin_id: Option<i32>,
    /// The data (required).
    pub data: Option<Vec<u8>>,
}

impl PbCompilerPluginData {
    /// Field number of [`plugin_id`](Self::plugin_id).
    pub const PLUGIN_ID: u32 = 1;
    /// Field number of [`data`](Self::data).
    pub const DATA: u32 = 2;
}

impl PbMessage for PbCompilerPluginData {
    const NAME: &'static str = "CompilerPluginData";

    fn set_at(&mut self, at: usize) {
        self.at = at;
    }

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::PLUGIN_ID, WireType::Varint) => self.plugin_id = Some(r.read_int32()?),
            (Self::DATA, WireType::LengthDelimited) => self.data = Some(read_byte_string(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        require(self.plugin_id.is_some(), Self::NAME, "plugin_id", self.at)?;
        require(self.data.is_some(), Self::NAME, "data", self.at)
    }
}

// ---- jvm_metadata.proto --------------------------------------------------------------------

/// `StringTableTypes`: how the strings of `d2` become the strings of JVM metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbStringTableTypes {
    /// The records, each covering [`PbStringTableRecord::range`] strings.
    pub record: Vec<PbStringTableRecord>,
    /// Indices of the strings that are names of local classes or anonymous objects.
    pub local_name: Vec<i32>,
}

impl PbStringTableTypes {
    /// Field number of [`record`](Self::record).
    pub const RECORD: u32 = 1;
    /// Field number of [`local_name`](Self::local_name).
    pub const LOCAL_NAME: u32 = 5;
}

impl PbMessage for PbStringTableTypes {
    const NAME: &'static str = "StringTableTypes";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::RECORD, WireType::LengthDelimited) => self.record.push(read_msg(r)?),
            (Self::LOCAL_NAME, _) => repeated_int32(&mut self.local_name, tag, r)?,
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `StringTableTypes.Record`: how a run of strings is derived.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbStringTableRecord {
    /// How many consecutive strings the record covers; default 1.
    pub range: Option<i32>,
    /// Index of a predefined string to use instead of `d2`.
    pub predefined_index: Option<i32>,
    /// A string to use instead of `d2` and the predefined strings.
    pub string: Option<String>,
    /// An operation on the string; default [`PbStringOperation::None`].
    pub operation: Option<PbStringOperation>,
    /// Begin and end (UTF-16 units) of a substring to take before the operation.
    pub substring_index: Vec<i32>,
    /// The character to replace and its replacement, as UTF-16 units.
    pub replace_char: Vec<i32>,
}

impl PbStringTableRecord {
    /// Field number of [`range`](Self::range).
    pub const RANGE: u32 = 1;
    /// Field number of [`predefined_index`](Self::predefined_index).
    pub const PREDEFINED_INDEX: u32 = 2;
    /// Field number of [`operation`](Self::operation).
    pub const OPERATION: u32 = 3;
    /// Field number of [`substring_index`](Self::substring_index).
    pub const SUBSTRING_INDEX: u32 = 4;
    /// Field number of [`replace_char`](Self::replace_char).
    pub const REPLACE_CHAR: u32 = 5;
    /// Field number of [`string`](Self::string).
    pub const STRING: u32 = 6;

    /// The range with its default, 1.
    #[must_use]
    pub fn range(&self) -> i32 {
        self.range.unwrap_or(1)
    }

    /// The operation with its default, [`PbStringOperation::None`].
    #[must_use]
    pub fn operation(&self) -> PbStringOperation {
        self.operation.unwrap_or(PbStringOperation::None)
    }
}

impl PbMessage for PbStringTableRecord {
    const NAME: &'static str = "StringTableTypes.Record";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::{LengthDelimited as L, Varint as V};
        match (tag.field, tag.wire_type) {
            (Self::RANGE, V) => self.range = Some(r.read_int32()?),
            (Self::PREDEFINED_INDEX, V) => self.predefined_index = Some(r.read_int32()?),
            (Self::OPERATION, V) => {
                if let Some(op) = PbStringOperation::from_number(r.read_enum()?) {
                    self.operation = Some(op);
                }
            }
            (Self::SUBSTRING_INDEX, _) => repeated_int32(&mut self.substring_index, tag, r)?,
            (Self::REPLACE_CHAR, _) => repeated_int32(&mut self.replace_char, tag, r)?,
            (Self::STRING, L) => self.string = Some(read_string(r)?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `JvmMethodSignature`: the JVM name and descriptor of a method.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbJvmMethodSignature {
    /// String index of the name.
    pub name: Option<i32>,
    /// String index of the descriptor, such as `(Ljava/util/List;)[Ljava/lang/Object;`.
    pub desc: Option<i32>,
}

impl PbJvmMethodSignature {
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 1;
    /// Field number of [`desc`](Self::desc).
    pub const DESC: u32 = 2;
}

impl PbMessage for PbJvmMethodSignature {
    const NAME: &'static str = "JvmMethodSignature";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::NAME_FIELD, WireType::Varint) => self.name = Some(r.read_int32()?),
            (Self::DESC, WireType::Varint) => self.desc = Some(r.read_int32()?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `JvmFieldSignature`: the JVM name and descriptor of a field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbJvmFieldSignature {
    /// String index of the name.
    pub name: Option<i32>,
    /// String index of the descriptor, such as `Ljava/lang/String;`.
    pub desc: Option<i32>,
}

impl PbJvmFieldSignature {
    /// Field number of [`name`](Self::name).
    pub const NAME_FIELD: u32 = 1;
    /// Field number of [`desc`](Self::desc).
    pub const DESC: u32 = 2;
}

impl PbMessage for PbJvmFieldSignature {
    const NAME: &'static str = "JvmFieldSignature";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        match (tag.field, tag.wire_type) {
            (Self::NAME_FIELD, WireType::Varint) => self.name = Some(r.read_int32()?),
            (Self::DESC, WireType::Varint) => self.desc = Some(r.read_int32()?),
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

/// `JvmPropertySignature`: the JVM members of a property.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PbJvmPropertySignature {
    /// The backing field.
    pub field: Option<PbJvmFieldSignature>,
    /// The synthetic method that carries the property's annotations.
    pub synthetic_method: Option<PbJvmMethodSignature>,
    /// The getter.
    pub getter: Option<PbJvmMethodSignature>,
    /// The setter.
    pub setter: Option<PbJvmMethodSignature>,
    /// The method that returns the delegate when the delegate field is optimized out.
    pub delegate_method: Option<PbJvmMethodSignature>,
}

impl PbJvmPropertySignature {
    /// Field number of [`field`](Self::field).
    pub const FIELD: u32 = 1;
    /// Field number of [`synthetic_method`](Self::synthetic_method).
    pub const SYNTHETIC_METHOD: u32 = 2;
    /// Field number of [`getter`](Self::getter).
    pub const GETTER: u32 = 3;
    /// Field number of [`setter`](Self::setter).
    pub const SETTER: u32 = 4;
    /// Field number of [`delegate_method`](Self::delegate_method).
    pub const DELEGATE_METHOD: u32 = 5;
}

impl PbMessage for PbJvmPropertySignature {
    const NAME: &'static str = "JvmPropertySignature";

    fn merge_field(&mut self, tag: Tag, r: &mut Reader<'_>) -> Result<()> {
        use WireType::LengthDelimited as L;
        match (tag.field, tag.wire_type) {
            (Self::FIELD, L) => merge_msg(&mut self.field, r)?,
            (Self::SYNTHETIC_METHOD, L) => merge_msg(&mut self.synthetic_method, r)?,
            (Self::GETTER, L) => merge_msg(&mut self.getter, r)?,
            (Self::SETTER, L) => merge_msg(&mut self.setter, r)?,
            (Self::DELEGATE_METHOD, L) => merge_msg(&mut self.delegate_method, r)?,
            _ => r.skip_field(tag)?,
        }
        Ok(())
    }

    fn check_initialized(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny protobuf writer for hand-built test input.
    #[derive(Default)]
    pub(crate) struct W(pub(crate) Vec<u8>);

    impl W {
        pub(crate) fn varint(&mut self, mut v: u64) -> &mut Self {
            loop {
                let b = (v & 0x7F) as u8;
                v >>= 7;
                if v == 0 {
                    self.0.push(b);
                    return self;
                }
                self.0.push(b | 0x80);
            }
        }
        pub(crate) fn tag(&mut self, field: u32, wt: u8) -> &mut Self {
            self.varint(u64::from(field << 3 | u32::from(wt)))
        }
        /// An int32 field (negative values as ten-byte varints).
        pub(crate) fn int(&mut self, field: u32, v: i32) -> &mut Self {
            self.tag(field, 0).varint(i64::from(v) as u64)
        }
        pub(crate) fn bytes(&mut self, field: u32, b: &[u8]) -> &mut Self {
            self.tag(field, 2).varint(b.len() as u64);
            self.0.extend_from_slice(b);
            self
        }
        pub(crate) fn msg(&mut self, field: u32, m: &W) -> &mut Self {
            self.bytes(field, &m.0)
        }
        pub(crate) fn packed(&mut self, field: u32, vs: &[i32]) -> &mut Self {
            let mut p = W::default();
            for &v in vs {
                p.varint(i64::from(v) as u64);
            }
            self.bytes(field, &p.0)
        }
        pub(crate) fn build(&self) -> Vec<u8> {
            self.0.clone()
        }
    }

    pub(crate) fn w() -> W {
        W::default()
    }

    #[test]
    fn class_fields_parse_with_their_numbers() {
        let ty = w().int(PbType::CLASS_NAME, 4).build();
        let tp = w()
            .int(PbTypeParameter::ID, 0)
            .int(PbTypeParameter::NAME_FIELD, 5)
            .int(PbTypeParameter::VARIANCE, 1)
            .build();
        let bytes = w()
            .int(PbClass::FLAGS, 0x46)
            .int(PbClass::FQ_NAME, 1)
            .packed(PbClass::SUPERTYPE_ID, &[0, 2])
            .int(PbClass::SUPERTYPE_ID, 3)
            .bytes(PbClass::TYPE_PARAMETER, &tp)
            .bytes(PbClass::SUPERTYPE, &ty)
            .int(PbClass::CLASS_MODULE_NAME, 9)
            .int(PbClass::JVM_CLASS_FLAGS, 1)
            .build();
        let c = PbClass::parse(&bytes).unwrap();
        assert_eq!(c.flags(), 0x46);
        assert_eq!(c.fq_name, Some(1));
        assert_eq!(c.supertype_id, [0, 2, 3]);
        assert_eq!(c.type_parameter.len(), 1);
        assert_eq!(c.type_parameter[0].variance, Some(KmVariance::Out));
        assert_eq!(c.supertype[0].class_name, Some(4));
        assert_eq!(c.class_module_name, Some(9));
        assert_eq!(c.jvm_class_flags, Some(1));
        // Absent fields keep their schema defaults through the accessors.
        let d = PbClass::parse(&w().int(PbClass::FQ_NAME, 0).build()).unwrap();
        assert_eq!(d.flags, None);
        assert_eq!(d.flags(), 6);
    }

    #[test]
    fn missing_required_fields_are_errors_at_any_depth() {
        assert_eq!(
            PbClass::parse(&[]),
            Err(Error::MissingField {
                message: "Class",
                field: "fq_name",
                at: 0
            })
        );
        // A function without a name inside a class.
        let f = w().int(PbFunction::FLAGS, 6).build();
        let bytes = w()
            .int(PbClass::FQ_NAME, 0)
            .bytes(PbClass::FUNCTION, &f)
            .build();
        // The function's bytes start at 4, after fq_name, its tag and its length.
        assert_eq!(
            PbClass::parse(&bytes),
            Err(Error::MissingField {
                message: "Function",
                field: "name",
                at: 4
            })
        );
        // An annotation argument without a value, inside a type in the type table.
        let arg = w().int(PbAnnotationArgument::NAME_ID, 1).build();
        let ann = w()
            .int(PbAnnotation::ID, 1)
            .bytes(PbAnnotation::ARGUMENT, &arg)
            .build();
        let ty = w()
            .int(PbType::CLASS_NAME, 1)
            .bytes(PbType::ANNOTATION, &ann)
            .build();
        let table = w().bytes(PbTypeTable::TYPE, &ty).build();
        let bytes = w()
            .int(PbClass::FQ_NAME, 0)
            .bytes(PbClass::TYPE_TABLE, &table)
            .build();
        assert_eq!(
            PbClass::parse(&bytes),
            Err(Error::MissingField {
                message: "Annotation.Argument",
                field: "value",
                at: 16
            })
        );
        // Messages without required fields parse empty.
        assert_eq!(PbPackage::parse(&[]).unwrap(), PbPackage::default());
    }

    #[test]
    fn last_scalar_wins_and_repeated_messages_merge() {
        // flags twice: the last value is kept. A singular embedded message twice: the
        // two occurrences are merged.
        let sig1 = w().int(PbJvmMethodSignature::NAME_FIELD, 1).build();
        let sig2 = w().int(PbJvmMethodSignature::DESC, 2).build();
        let ret1 = w()
            .int(PbType::CLASS_NAME, 3)
            .bytes(
                PbType::ARGUMENT,
                &w().int(PbTypeArgument::TYPE_ID, 0).build(),
            )
            .build();
        let ret2 = w()
            .int(PbType::NULLABLE, 1)
            .bytes(
                PbType::ARGUMENT,
                &w().int(PbTypeArgument::TYPE_ID, 1).build(),
            )
            .build();
        let bytes = w()
            .int(PbFunction::NAME_FIELD, 0)
            .int(PbFunction::FLAGS, 1)
            .int(PbFunction::FLAGS, 2)
            .bytes(PbFunction::METHOD_SIGNATURE, &sig1)
            .bytes(PbFunction::RETURN_TYPE, &ret1)
            .bytes(PbFunction::METHOD_SIGNATURE, &sig2)
            .bytes(PbFunction::RETURN_TYPE, &ret2)
            .build();
        let f = PbFunction::parse(&bytes).unwrap();
        assert_eq!(f.flags(), 2);
        assert_eq!(
            f.method_signature,
            Some(PbJvmMethodSignature {
                name: Some(1),
                desc: Some(2)
            })
        );
        let ret = f.return_type.unwrap();
        assert_eq!(ret.class_name, Some(3));
        assert_eq!(ret.nullable, Some(true));
        assert_eq!(ret.argument.len(), 2);
    }

    #[test]
    fn unknown_enum_values_leave_the_field_unset() {
        let bytes = w()
            .int(PbTypeArgument::PROJECTION, 3)
            .int(PbTypeArgument::PROJECTION, 9)
            .build();
        let a = PbTypeArgument::parse(&bytes).unwrap();
        assert_eq!(a.projection, Some(PbProjection::Star));
        let a = PbTypeArgument::parse(&w().int(PbTypeArgument::PROJECTION, 9).build()).unwrap();
        assert_eq!(a.projection, None);
        assert_eq!(a.projection(), PbProjection::Inv);
        let e = PbEffect::parse(&w().int(PbEffect::EFFECT_TYPE, 77).build()).unwrap();
        assert_eq!(e.effect_type, None);
        let e = PbEffect::parse(&w().int(PbEffect::EFFECT_TYPE, 4).build()).unwrap();
        assert_eq!(e.effect_type, Some(KmEffectType::ReturnsParameter));
    }

    #[test]
    fn mismatched_wire_types_and_unknown_fields_are_skipped() {
        let bytes = w()
            // flags with wire type 2 is not the flags field.
            .bytes(PbClass::FLAGS, &[1, 2, 3])
            .int(PbClass::FQ_NAME, 7)
            .int(999, 5)
            .bytes(1000, b"unknown")
            .tag(1001, 5)
            .varint(0)
            .build();
        // The fixed32 field 1001 needs four bytes: append three more.
        let mut bytes = bytes;
        bytes.extend([0, 0, 0]);
        let c = PbClass::parse(&bytes).unwrap();
        assert_eq!(c.flags, None);
        assert_eq!(c.fq_name, Some(7));
    }

    #[test]
    fn packed_and_unpacked_repeated_scalars_mix() {
        let bytes = w()
            .int(PbStringTableTypes::LOCAL_NAME, 4)
            .packed(PbStringTableTypes::LOCAL_NAME, &[5, -1])
            .int(PbStringTableTypes::LOCAL_NAME, 6)
            .build();
        let t = PbStringTableTypes::parse(&bytes).unwrap();
        assert_eq!(t.local_name, [4, 5, -1, 6]);
    }

    #[test]
    fn records_parse_with_defaults_and_lossy_strings() {
        let rec = w()
            .int(PbStringTableRecord::RANGE, 3)
            .int(PbStringTableRecord::PREDEFINED_INDEX, 8)
            .int(PbStringTableRecord::OPERATION, 2)
            .packed(PbStringTableRecord::SUBSTRING_INDEX, &[1, 4])
            .packed(PbStringTableRecord::REPLACE_CHAR, &[36, 46])
            .bytes(PbStringTableRecord::STRING, b"ok\xFFok")
            .build();
        let t = PbStringTableTypes::parse(&w().bytes(PbStringTableTypes::RECORD, &rec).build())
            .unwrap();
        let r = &t.record[0];
        assert_eq!(r.range(), 3);
        assert_eq!(r.predefined_index, Some(8));
        assert_eq!(r.operation(), PbStringOperation::DescToClassId);
        assert_eq!(r.substring_index, [1, 4]);
        assert_eq!(r.replace_char, [36, 46]);
        assert_eq!(r.string.as_deref(), Some("ok\u{FFFD}ok"));
        let d = PbStringTableRecord::default();
        assert_eq!((d.range(), d.operation()), (1, PbStringOperation::None));
    }

    #[test]
    fn annotation_values_read_every_kind() {
        let inner = w().int(PbAnnotation::ID, 2).build();
        let elem = w().int(PbAnnotationValue::TYPE, 3).build();
        let mut v = w();
        v.int(PbAnnotationValue::TYPE, 12)
            .tag(PbAnnotationValue::INT_VALUE, 0)
            .varint(3); // zigzag 3 = -2
        v.tag(PbAnnotationValue::FLOAT_VALUE, 5);
        v.0.extend(2.5f32.to_le_bytes());
        v.tag(PbAnnotationValue::DOUBLE_VALUE, 1);
        v.0.extend((-1.0f64).to_le_bytes());
        v.int(PbAnnotationValue::STRING_VALUE, 1)
            .int(PbAnnotationValue::CLASS_ID, 2)
            .int(PbAnnotationValue::ENUM_VALUE_ID, 3)
            .bytes(PbAnnotationValue::ANNOTATION, &inner)
            .bytes(PbAnnotationValue::ARRAY_ELEMENT, &elem)
            .bytes(PbAnnotationValue::ARRAY_ELEMENT, &elem)
            .int(PbAnnotationValue::ARRAY_DIMENSION_COUNT, 2)
            .int(PbAnnotationValue::FLAGS, 1);
        let v = PbAnnotationValue::parse(&v.build()).unwrap();
        assert_eq!(v.value_type(), PbValueType::Array);
        assert_eq!(v.int_value, Some(-2));
        assert_eq!(v.float_value, Some(2.5));
        assert_eq!(v.double_value, Some(-1.0));
        assert_eq!(
            (v.string_value, v.class_id, v.enum_value_id),
            (Some(1), Some(2), Some(3))
        );
        assert_eq!(v.annotation.as_ref().unwrap().id, Some(2));
        assert_eq!(v.array_element.len(), 2);
        assert_eq!(v.array_element[0].value_type(), PbValueType::Int);
        assert_eq!((v.array_dimension_count, v.flags), (Some(2), Some(1)));
        assert_eq!(PbAnnotationValue::default().value_type(), PbValueType::Byte);
    }

    #[test]
    fn jvm_data_is_a_delimited_table_then_the_message() {
        let rec = w().int(PbStringTableRecord::RANGE, 2).build();
        let table = w().bytes(PbStringTableTypes::RECORD, &rec).build();
        let mut bytes = Vec::new();
        bytes.extend(super::tests::w().varint(table.len() as u64).build());
        bytes.extend(&table);
        bytes.extend(w().int(PbFunction::NAME_FIELD, 1).build());
        let (t, f) = parse_jvm_data::<PbFunction>(&bytes).unwrap();
        assert_eq!(t.record[0].range(), 2);
        assert_eq!(f.name, Some(1));
        // No data at all is no table.
        assert_eq!(
            parse_jvm_data::<PbPackage>(&[]),
            Err(Error::Truncated { at: 0 })
        );
        // A table that runs past the end reads to the end, as LimitedInputStream does:
        // here its one byte is a tag with field number 0.
        assert_eq!(
            parse_jvm_data::<PbPackage>(&[5, 1]),
            Err(Error::InvalidTag { at: 1 })
        );
        // ... and leaves nothing for the message, which a package does not mind.
        let (t, p) = parse_jvm_data::<PbPackage>(&[9, 0x0A, 0x02, 0x08, 0x03]).unwrap();
        assert_eq!(t.record[0].range(), 3);
        assert_eq!(p, PbPackage::default());
        // A negative length is an empty table, and the message starts after the length.
        let mut neg = w().varint(u64::MAX).build();
        neg.extend(w().int(PbFunction::NAME_FIELD, 7).build());
        let (t, f) = parse_jvm_data::<PbFunction>(&neg).unwrap();
        assert_eq!(t, PbStringTableTypes::default());
        assert_eq!((f.name, f.at), (Some(7), 10));
        // A length that is not a varint.
        assert_eq!(
            parse_jvm_data::<PbPackage>(&[0x80]),
            Err(Error::Truncated { at: 0 })
        );
        // The message after the table is still checked.
        let bytes = [vec![0u8], w().int(PbFunction::FLAGS, 6).build()].concat();
        assert_eq!(
            parse_jvm_data::<PbFunction>(&bytes),
            Err(Error::MissingField {
                message: "Function",
                field: "name",
                at: 1
            })
        );
    }

    /// Every field number as the schema declares it: `metadata.proto`,
    /// `jvm_metadata.proto` and `properties_order_extension.proto` of the
    /// kotlin-metadata-jvm 2.4.21 sources jar, and `metadata.proto` of the Kotlin
    /// master branch for the nine fields 2.4.21 does not have. The numbers are written
    /// out, not taken from the constants, so a wrong constant fails here even when no
    /// fixture carries its field; and every constant of this module is in the table.
    #[test]
    fn field_numbers_are_those_of_the_proto_files() {
        let table: &[(u32, u32, &str)] = &[
            (PbStringTable::STRING, 1, "StringTable.string"),
            (
                PbQualifiedName::PARENT_QUALIFIED_NAME,
                1,
                "QualifiedNameTable.QualifiedName.parent_qualified_name",
            ),
            (
                PbQualifiedName::SHORT_NAME,
                2,
                "QualifiedNameTable.QualifiedName.short_name",
            ),
            (
                PbQualifiedName::KIND,
                3,
                "QualifiedNameTable.QualifiedName.kind",
            ),
            (
                PbQualifiedNameTable::QUALIFIED_NAME,
                1,
                "QualifiedNameTable.qualified_name",
            ),
            (PbAnnotationValue::TYPE, 1, "Annotation.Argument.Value.type"),
            (
                PbAnnotationValue::INT_VALUE,
                2,
                "Annotation.Argument.Value.int_value",
            ),
            (
                PbAnnotationValue::FLOAT_VALUE,
                3,
                "Annotation.Argument.Value.float_value",
            ),
            (
                PbAnnotationValue::DOUBLE_VALUE,
                4,
                "Annotation.Argument.Value.double_value",
            ),
            (
                PbAnnotationValue::STRING_VALUE,
                5,
                "Annotation.Argument.Value.string_value",
            ),
            (
                PbAnnotationValue::CLASS_ID,
                6,
                "Annotation.Argument.Value.class_id",
            ),
            (
                PbAnnotationValue::ENUM_VALUE_ID,
                7,
                "Annotation.Argument.Value.enum_value_id",
            ),
            (
                PbAnnotationValue::ANNOTATION,
                8,
                "Annotation.Argument.Value.annotation",
            ),
            (
                PbAnnotationValue::ARRAY_ELEMENT,
                9,
                "Annotation.Argument.Value.array_element",
            ),
            (
                PbAnnotationValue::ARRAY_DIMENSION_COUNT,
                11,
                "Annotation.Argument.Value.array_dimension_count",
            ),
            (
                PbAnnotationValue::FLAGS,
                10,
                "Annotation.Argument.Value.flags",
            ),
            (
                PbAnnotationArgument::NAME_ID,
                1,
                "Annotation.Argument.name_id",
            ),
            (PbAnnotationArgument::VALUE, 2, "Annotation.Argument.value"),
            (PbAnnotation::ID, 1, "Annotation.id"),
            (PbAnnotation::ARGUMENT, 2, "Annotation.argument"),
            (PbTypeArgument::PROJECTION, 1, "Type.Argument.projection"),
            (PbTypeArgument::TYPE, 2, "Type.Argument.type"),
            (PbTypeArgument::TYPE_ID, 3, "Type.Argument.type_id"),
            (PbType::ARGUMENT, 2, "Type.argument"),
            (PbType::NULLABLE, 3, "Type.nullable"),
            (
                PbType::FLEXIBLE_TYPE_CAPABILITIES_ID,
                4,
                "Type.flexible_type_capabilities_id",
            ),
            (PbType::FLEXIBLE_UPPER_BOUND, 5, "Type.flexible_upper_bound"),
            (
                PbType::FLEXIBLE_UPPER_BOUND_ID,
                8,
                "Type.flexible_upper_bound_id",
            ),
            (PbType::CLASS_NAME, 6, "Type.class_name"),
            (PbType::TYPE_PARAMETER, 7, "Type.type_parameter"),
            (PbType::TYPE_PARAMETER_NAME, 9, "Type.type_parameter_name"),
            (PbType::TYPE_ALIAS_NAME, 12, "Type.type_alias_name"),
            (PbType::OUTER_TYPE, 10, "Type.outer_type"),
            (PbType::OUTER_TYPE_ID, 11, "Type.outer_type_id"),
            (PbType::ABBREVIATED_TYPE, 13, "Type.abbreviated_type"),
            (PbType::ABBREVIATED_TYPE_ID, 14, "Type.abbreviated_type_id"),
            (PbType::FLAGS, 1, "Type.flags"),
            (PbType::ANNOTATION, 100, "Type.annotation"),
            (PbTypeParameter::ID, 1, "TypeParameter.id"),
            (PbTypeParameter::NAME_FIELD, 2, "TypeParameter.name"),
            (PbTypeParameter::REIFIED, 3, "TypeParameter.reified"),
            (PbTypeParameter::VARIANCE, 4, "TypeParameter.variance"),
            (PbTypeParameter::UPPER_BOUND, 5, "TypeParameter.upper_bound"),
            (
                PbTypeParameter::UPPER_BOUND_ID,
                6,
                "TypeParameter.upper_bound_id",
            ),
            (PbTypeParameter::ANNOTATION, 100, "TypeParameter.annotation"),
            (PbClass::FLAGS, 1, "Class.flags"),
            (PbClass::FQ_NAME, 3, "Class.fq_name"),
            (
                PbClass::COMPANION_OBJECT_NAME,
                4,
                "Class.companion_object_name",
            ),
            (PbClass::TYPE_PARAMETER, 5, "Class.type_parameter"),
            (PbClass::SUPERTYPE, 6, "Class.supertype"),
            (PbClass::SUPERTYPE_ID, 2, "Class.supertype_id"),
            (PbClass::NESTED_CLASS_NAME, 7, "Class.nested_class_name"),
            (
                PbClass::CONTEXT_RECEIVER_TYPE,
                20,
                "Class.context_receiver_type",
            ),
            (
                PbClass::CONTEXT_RECEIVER_TYPE_ID,
                21,
                "Class.context_receiver_type_id",
            ),
            (PbClass::CONSTRUCTOR, 8, "Class.constructor"),
            (PbClass::FUNCTION, 9, "Class.function"),
            (PbClass::PROPERTY, 10, "Class.property"),
            (PbClass::TYPE_ALIAS, 11, "Class.type_alias"),
            (PbClass::ENUM_ENTRY, 13, "Class.enum_entry"),
            (
                PbClass::SEALED_SUBCLASS_FQ_NAME,
                16,
                "Class.sealed_subclass_fq_name",
            ),
            (
                PbClass::INLINE_CLASS_UNDERLYING_PROPERTY_NAME,
                17,
                "Class.inline_class_underlying_property_name",
            ),
            (
                PbClass::INLINE_CLASS_UNDERLYING_TYPE,
                18,
                "Class.inline_class_underlying_type",
            ),
            (
                PbClass::INLINE_CLASS_UNDERLYING_TYPE_ID,
                19,
                "Class.inline_class_underlying_type_id",
            ),
            (PbClass::ANNOTATION, 25, "Class.annotation"),
            (PbClass::TYPE_TABLE, 30, "Class.type_table"),
            (
                PbClass::VERSION_REQUIREMENT,
                31,
                "Class.version_requirement",
            ),
            (
                PbClass::VERSION_REQUIREMENT_TABLE,
                32,
                "Class.version_requirement_table",
            ),
            (
                PbClass::COMPILER_PLUGIN_DATA,
                33,
                "Class.compiler_plugin_data",
            ),
            (PbPackage::FUNCTION, 3, "Package.function"),
            (PbPackage::PROPERTY, 4, "Package.property"),
            (PbPackage::TYPE_ALIAS, 5, "Package.type_alias"),
            (PbPackage::TYPE_TABLE, 30, "Package.type_table"),
            (
                PbPackage::VERSION_REQUIREMENT_TABLE,
                32,
                "Package.version_requirement_table",
            ),
            (PbTypeTable::TYPE, 1, "TypeTable.type"),
            (PbTypeTable::FIRST_NULLABLE, 2, "TypeTable.first_nullable"),
            (PbConstructor::FLAGS, 1, "Constructor.flags"),
            (
                PbConstructor::VALUE_PARAMETER,
                2,
                "Constructor.value_parameter",
            ),
            (
                PbConstructor::VERSION_REQUIREMENT,
                31,
                "Constructor.version_requirement",
            ),
            (
                PbConstructor::COMPILER_PLUGIN_DATA,
                32,
                "Constructor.compiler_plugin_data",
            ),
            (PbConstructor::ANNOTATION, 3, "Constructor.annotation"),
            (PbFunction::FLAGS, 9, "Function.flags"),
            (PbFunction::OLD_FLAGS, 1, "Function.old_flags"),
            (PbFunction::NAME_FIELD, 2, "Function.name"),
            (PbFunction::RETURN_TYPE, 3, "Function.return_type"),
            (PbFunction::RETURN_TYPE_ID, 7, "Function.return_type_id"),
            (PbFunction::TYPE_PARAMETER, 4, "Function.type_parameter"),
            (PbFunction::RECEIVER_TYPE, 5, "Function.receiver_type"),
            (PbFunction::RECEIVER_TYPE_ID, 8, "Function.receiver_type_id"),
            (
                PbFunction::CONTEXT_RECEIVER_TYPE,
                10,
                "Function.context_receiver_type",
            ),
            (
                PbFunction::CONTEXT_RECEIVER_TYPE_ID,
                11,
                "Function.context_receiver_type_id",
            ),
            (
                PbFunction::CONTEXT_PARAMETER,
                13,
                "Function.context_parameter",
            ),
            (PbFunction::VALUE_PARAMETER, 6, "Function.value_parameter"),
            (PbFunction::TYPE_TABLE, 30, "Function.type_table"),
            (
                PbFunction::VERSION_REQUIREMENT,
                31,
                "Function.version_requirement",
            ),
            (PbFunction::CONTRACT, 32, "Function.contract"),
            (
                PbFunction::COMPILER_PLUGIN_DATA,
                33,
                "Function.compiler_plugin_data",
            ),
            (PbFunction::ANNOTATION, 12, "Function.annotation"),
            (
                PbFunction::EXTENSION_RECEIVER_ANNOTATION,
                34,
                "Function.extension_receiver_annotation",
            ),
            (PbProperty::FLAGS, 11, "Property.flags"),
            (PbProperty::OLD_FLAGS, 1, "Property.old_flags"),
            (PbProperty::NAME_FIELD, 2, "Property.name"),
            (PbProperty::RETURN_TYPE, 3, "Property.return_type"),
            (PbProperty::RETURN_TYPE_ID, 9, "Property.return_type_id"),
            (PbProperty::TYPE_PARAMETER, 4, "Property.type_parameter"),
            (PbProperty::RECEIVER_TYPE, 5, "Property.receiver_type"),
            (
                PbProperty::RECEIVER_TYPE_ID,
                10,
                "Property.receiver_type_id",
            ),
            (
                PbProperty::CONTEXT_RECEIVER_TYPE,
                12,
                "Property.context_receiver_type",
            ),
            (
                PbProperty::CONTEXT_RECEIVER_TYPE_ID,
                13,
                "Property.context_receiver_type_id",
            ),
            (
                PbProperty::CONTEXT_PARAMETER,
                17,
                "Property.context_parameter",
            ),
            (
                PbProperty::SETTER_VALUE_PARAMETER,
                6,
                "Property.setter_value_parameter",
            ),
            (PbProperty::GETTER_FLAGS, 7, "Property.getter_flags"),
            (PbProperty::SETTER_FLAGS, 8, "Property.setter_flags"),
            (
                PbProperty::VERSION_REQUIREMENT,
                31,
                "Property.version_requirement",
            ),
            (
                PbProperty::COMPILER_PLUGIN_DATA,
                32,
                "Property.compiler_plugin_data",
            ),
            (PbProperty::ANNOTATION, 14, "Property.annotation"),
            (
                PbProperty::GETTER_ANNOTATION,
                15,
                "Property.getter_annotation",
            ),
            (
                PbProperty::SETTER_ANNOTATION,
                16,
                "Property.setter_annotation",
            ),
            (
                PbProperty::EXTENSION_RECEIVER_ANNOTATION,
                33,
                "Property.extension_receiver_annotation",
            ),
            (
                PbProperty::BACKING_FIELD_ANNOTATION,
                34,
                "Property.backing_field_annotation",
            ),
            (
                PbProperty::DELEGATE_FIELD_ANNOTATION,
                35,
                "Property.delegate_field_annotation",
            ),
            (PbProperty::GETTER_CONTRACT, 40, "Property.getterContract"),
            (PbProperty::SETTER_CONTRACT, 41, "Property.setterContract"),
            (PbValueParameter::FLAGS, 1, "ValueParameter.flags"),
            (PbValueParameter::NAME_FIELD, 2, "ValueParameter.name"),
            (PbValueParameter::TYPE, 3, "ValueParameter.type"),
            (PbValueParameter::TYPE_ID, 5, "ValueParameter.type_id"),
            (
                PbValueParameter::VARARG_ELEMENT_TYPE,
                4,
                "ValueParameter.vararg_element_type",
            ),
            (
                PbValueParameter::VARARG_ELEMENT_TYPE_ID,
                6,
                "ValueParameter.vararg_element_type_id",
            ),
            (PbValueParameter::ANNOTATION, 7, "ValueParameter.annotation"),
            (
                PbValueParameter::ANNOTATION_PARAMETER_DEFAULT_VALUE,
                8,
                "ValueParameter.annotation_parameter_default_value",
            ),
            (PbTypeAlias::FLAGS, 1, "TypeAlias.flags"),
            (PbTypeAlias::NAME_FIELD, 2, "TypeAlias.name"),
            (PbTypeAlias::TYPE_PARAMETER, 3, "TypeAlias.type_parameter"),
            (PbTypeAlias::UNDERLYING_TYPE, 4, "TypeAlias.underlying_type"),
            (
                PbTypeAlias::UNDERLYING_TYPE_ID,
                5,
                "TypeAlias.underlying_type_id",
            ),
            (PbTypeAlias::EXPANDED_TYPE, 6, "TypeAlias.expanded_type"),
            (
                PbTypeAlias::EXPANDED_TYPE_ID,
                7,
                "TypeAlias.expanded_type_id",
            ),
            (PbTypeAlias::ANNOTATION, 8, "TypeAlias.annotation"),
            (
                PbTypeAlias::VERSION_REQUIREMENT,
                31,
                "TypeAlias.version_requirement",
            ),
            (
                PbTypeAlias::COMPILER_PLUGIN_DATA,
                32,
                "TypeAlias.compiler_plugin_data",
            ),
            (PbEnumEntry::NAME_FIELD, 1, "EnumEntry.name"),
            (PbEnumEntry::ANNOTATION, 2, "EnumEntry.annotation"),
            (
                PbVersionRequirement::VERSION,
                1,
                "VersionRequirement.version",
            ),
            (
                PbVersionRequirement::VERSION_FULL,
                2,
                "VersionRequirement.version_full",
            ),
            (PbVersionRequirement::LEVEL, 3, "VersionRequirement.level"),
            (
                PbVersionRequirement::ERROR_CODE,
                4,
                "VersionRequirement.error_code",
            ),
            (
                PbVersionRequirement::MESSAGE,
                5,
                "VersionRequirement.message",
            ),
            (
                PbVersionRequirement::VERSION_KIND,
                6,
                "VersionRequirement.version_kind",
            ),
            (
                PbVersionRequirementTable::REQUIREMENT,
                1,
                "VersionRequirementTable.requirement",
            ),
            (PbContract::EFFECT, 1, "Contract.effect"),
            (PbEffect::EFFECT_TYPE, 1, "Effect.effect_type"),
            (
                PbEffect::EFFECT_CONSTRUCTOR_ARGUMENT,
                2,
                "Effect.effect_constructor_argument",
            ),
            (
                PbEffect::CONCLUSION_OF_CONDITIONAL_EFFECT,
                3,
                "Effect.conclusion_of_conditional_effect",
            ),
            (PbEffect::KIND, 4, "Effect.kind"),
            (PbEffect::CONDITION_KIND, 5, "Effect.condition_kind"),
            (PbExpression::FLAGS, 1, "Expression.flags"),
            (
                PbExpression::VALUE_PARAMETER_REFERENCE,
                2,
                "Expression.value_parameter_reference",
            ),
            (PbExpression::CONSTANT_VALUE, 3, "Expression.constant_value"),
            (
                PbExpression::IS_INSTANCE_TYPE,
                4,
                "Expression.is_instance_type",
            ),
            (
                PbExpression::IS_INSTANCE_TYPE_ID,
                5,
                "Expression.is_instance_type_id",
            ),
            (PbExpression::AND_ARGUMENT, 6, "Expression.and_argument"),
            (PbExpression::OR_ARGUMENT, 7, "Expression.or_argument"),
            (
                PbCompilerPluginData::PLUGIN_ID,
                1,
                "CompilerPluginData.plugin_id",
            ),
            (PbCompilerPluginData::DATA, 2, "CompilerPluginData.data"),
            (
                PbStringTableRecord::RANGE,
                1,
                "StringTableTypes.Record.range",
            ),
            (
                PbStringTableRecord::PREDEFINED_INDEX,
                2,
                "StringTableTypes.Record.predefined_index",
            ),
            (
                PbStringTableRecord::STRING,
                6,
                "StringTableTypes.Record.string",
            ),
            (
                PbStringTableRecord::OPERATION,
                3,
                "StringTableTypes.Record.operation",
            ),
            (
                PbStringTableRecord::SUBSTRING_INDEX,
                4,
                "StringTableTypes.Record.substring_index",
            ),
            (
                PbStringTableRecord::REPLACE_CHAR,
                5,
                "StringTableTypes.Record.replace_char",
            ),
            (PbStringTableTypes::RECORD, 1, "StringTableTypes.record"),
            (
                PbStringTableTypes::LOCAL_NAME,
                5,
                "StringTableTypes.local_name",
            ),
            (
                PbJvmMethodSignature::NAME_FIELD,
                1,
                "JvmMethodSignature.name",
            ),
            (PbJvmMethodSignature::DESC, 2, "JvmMethodSignature.desc"),
            (PbJvmFieldSignature::NAME_FIELD, 1, "JvmFieldSignature.name"),
            (PbJvmFieldSignature::DESC, 2, "JvmFieldSignature.desc"),
            (
                PbJvmPropertySignature::FIELD,
                1,
                "JvmPropertySignature.field",
            ),
            (
                PbJvmPropertySignature::SYNTHETIC_METHOD,
                2,
                "JvmPropertySignature.synthetic_method",
            ),
            (
                PbJvmPropertySignature::GETTER,
                3,
                "JvmPropertySignature.getter",
            ),
            (
                PbJvmPropertySignature::SETTER,
                4,
                "JvmPropertySignature.setter",
            ),
            (
                PbJvmPropertySignature::DELEGATE_METHOD,
                5,
                "JvmPropertySignature.delegate_method",
            ),
            (
                PbConstructor::CONSTRUCTOR_SIGNATURE,
                100,
                "Constructor.constructor_signature",
            ),
            (
                PbFunction::METHOD_SIGNATURE,
                100,
                "Function.method_signature",
            ),
            (
                PbFunction::LAMBDA_CLASS_ORIGIN_NAME,
                101,
                "Function.lambda_class_origin_name",
            ),
            (
                PbProperty::PROPERTY_SIGNATURE,
                100,
                "Property.property_signature",
            ),
            (PbProperty::JVM_FLAGS, 101, "Property.flags"),
            (PbType::IS_RAW, 101, "Type.is_raw"),
            (PbClass::CLASS_MODULE_NAME, 101, "Class.class_module_name"),
            (
                PbClass::CLASS_LOCAL_VARIABLE,
                102,
                "Class.class_local_variable",
            ),
            (
                PbClass::ANONYMOUS_OBJECT_ORIGIN_NAME,
                103,
                "Class.anonymous_object_origin_name",
            ),
            (PbClass::JVM_CLASS_FLAGS, 104, "Class.jvm_class_flags"),
            (
                PbPackage::PACKAGE_MODULE_NAME,
                101,
                "Package.package_module_name",
            ),
            (
                PbPackage::PACKAGE_LOCAL_VARIABLE,
                102,
                "Package.package_local_variable",
            ),
            (
                PbClass::PROPERTIES_NAMES_IN_PROGRAM_ORDER,
                18000,
                "Class.properties_names_in_program_order",
            ),
            // Fields of the Kotlin master branch that 2.4.21 does not have.
            (PbType::RICH_ERROR, 15, "Type.rich_error"),
            (PbType::RICH_ERROR_ID, 16, "Type.rich_error_id"),
            (
                PbType::UNION_TYPE_ANNOTATION,
                17,
                "Type.union_type_annotation",
            ),
            (
                PbFunction::COMPANION_EXTENSION_RECEIVER_TYPE,
                14,
                "Function.companion_extension_receiver_type",
            ),
            (
                PbFunction::COMPANION_EXTENSION_RECEIVER_TYPE_ID,
                15,
                "Function.companion_extension_receiver_type_id",
            ),
            (
                PbProperty::COMPANION_EXTENSION_RECEIVER_TYPE,
                18,
                "Property.companion_extension_receiver_type",
            ),
            (
                PbProperty::COMPANION_EXTENSION_RECEIVER_TYPE_ID,
                19,
                "Property.companion_extension_receiver_type_id",
            ),
            (
                PbValueParameter::EQUALITY_BOUND_TYPE,
                9,
                "ValueParameter.equality_bound_type",
            ),
            (
                PbValueParameter::EQUALITY_BOUND_TYPE_ID,
                10,
                "ValueParameter.equality_bound_type_id",
            ),
        ];
        for &(constant, number, field) in table {
            assert_eq!(constant, number, "{field}");
        }
        let source = include_str!("schema.rs");
        let constants = source
            .lines()
            .filter(|l| l.trim_start().starts_with("pub const ") && l.contains(": u32 = "))
            .count();
        assert_eq!(
            table.len(),
            constants,
            "field number constants of the schema"
        );
    }

    /// `string` fields decode as Java's `new String(bytes, UTF_8)` does. The expected
    /// units were printed by `KmText.java utf8` on JDK 25; a run over 37,709 inputs (every
    /// string of up to three bytes from 27 boundary values and 25,000 random ones)
    /// agreed everywhere, where `String::from_utf8_lossy` differs on 317 of them.
    #[test]
    fn strings_decode_as_java_decodes_utf8() {
        let cases: [(&str, &[u16]); 27] = [
            ("6132eda080", &[0x61, 0x32, 0xfffd]),
            ("eda080", &[0xfffd]),
            ("edb080", &[0xfffd]),
            ("eda0b0eda080", &[0xfffd, 0xfffd]),
            ("eda041", &[0xfffd, 0x41]),
            ("eda0", &[0xfffd]),
            ("edbfbf41", &[0xfffd, 0x41]),
            ("ed9fbf", &[0xd7ff]),
            ("e08080", &[0xfffd, 0xfffd, 0xfffd]),
            ("e0a0", &[0xfffd]),
            ("e0a041", &[0xfffd, 0x41]),
            ("e282", &[0xfffd]),
            ("e18041", &[0xfffd, 0x41]),
            ("c080", &[0xfffd, 0xfffd]),
            ("c2", &[0xfffd]),
            ("c241", &[0xfffd, 0x41]),
            ("f09f9880", &[0xd83d, 0xde00]),
            ("f48f80803f41", &[0xdbfc, 0xdc00, 0x3f, 0x41]),
            ("f0908041", &[0xfffd, 0x41]),
            ("f0904142", &[0xfffd, 0x41, 0x42]),
            ("f09080", &[0xfffd]),
            ("f0808080", &[0xfffd, 0xfffd, 0xfffd, 0xfffd]),
            ("f4908080", &[0xfffd, 0xfffd, 0xfffd, 0xfffd]),
            ("f5808080", &[0xfffd, 0xfffd, 0xfffd, 0xfffd]),
            ("f490", &[0xfffd, 0xfffd]),
            ("f48f", &[0xfffd]),
            ("ff41", &[0xfffd, 0x41]),
        ];
        for (hex, units) in cases {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            let decoded: Vec<u16> = java_utf8(&bytes).encode_utf16().collect();
            assert_eq!(decoded, units, "{hex}");
        }
        assert_eq!(java_utf8(b"plain"), "plain");
    }

    #[test]
    fn the_serialization_plugin_extension_is_parsed() {
        // Field 18000 of Class, packed: parsed as a repeated int32, so a truncated value
        // fails as kotlin-metadata-jvm fails on it.
        let mut bytes = w().int(PbClass::FQ_NAME, 0).build();
        bytes.extend([0x82, 0xE5, 0x08, 0x03, 0xFF, 0xFF, 0xFF]);
        assert_eq!(PbClass::parse(&bytes), Err(Error::Truncated { at: 6 }));
        let bytes = w()
            .int(PbClass::FQ_NAME, 0)
            .packed(PbClass::PROPERTIES_NAMES_IN_PROGRAM_ORDER, &[1, 2, 127])
            .int(PbClass::PROPERTIES_NAMES_IN_PROGRAM_ORDER, 5)
            .build();
        assert_eq!(
            PbClass::parse(&bytes)
                .unwrap()
                .properties_names_in_program_order,
            [1, 2, 127, 5]
        );
    }

    #[test]
    fn what_parsing_builds_is_charged_to_the_budget() {
        fn merge(bytes: &[u8], budget: usize) -> Result<PbClass> {
            let mut r = Reader::new(bytes).unwrap().with_budget(budget);
            let mut c = PbClass::default();
            c.merge(&mut r)?;
            Ok(c)
        }
        let exceeded = |limit| Err(Error::BudgetExceeded { limit });
        // Three repeated ints, packed or not.
        let ints = w()
            .packed(PbClass::SUPERTYPE_ID, &[1, 2])
            .int(PbClass::SUPERTYPE_ID, 3)
            .build();
        assert!(merge(&ints, 12).is_ok());
        assert_eq!(merge(&ints, 11), exceeded(11));
        // A message pushed to a repeated field, and one merged into a singular field
        // twice: the second occurrence builds nothing.
        let ty = w().int(PbType::CLASS_NAME, 0).build();
        let msgs = w().bytes(PbClass::SUPERTYPE, &ty).build();
        assert!(merge(&msgs, size_of::<PbType>()).is_ok());
        assert_eq!(
            merge(&msgs, size_of::<PbType>() - 1),
            exceeded(size_of::<PbType>() - 1)
        );
        let table = w()
            .bytes(PbClass::TYPE_TABLE, &[])
            .bytes(PbClass::TYPE_TABLE, &[])
            .build();
        assert!(merge(&table, size_of::<PbTypeTable>()).is_ok());
        // A string, by its length.
        let rec = w().bytes(PbStringTableRecord::STRING, b"abc").build();
        let mut r = Reader::new(&rec).unwrap().with_budget(2);
        assert_eq!(
            PbStringTableRecord::default().merge(&mut r),
            Err(Error::BudgetExceeded { limit: 2 })
        );
        // An empty embedded message is two bytes of input and hundreds in memory: a
        // package of empty properties stops at the budget instead of building them all
        // and then failing on their missing names.
        let fits = 1000;
        let mut data = vec![0u8];
        data.extend([0x22, 0x00].repeat(fits));
        assert_eq!(
            parse_jvm_data::<PbPackage>(&data),
            Err(Error::MissingField {
                message: "Property",
                field: "name",
                at: 3
            })
        );
        let too_many = MAX_DECODED_SIZE / size_of::<PbProperty>() + 1;
        let mut data = vec![0u8];
        data.extend([0x22, 0x00].repeat(too_many));
        assert_eq!(
            parse_jvm_data::<PbPackage>(&data).map(drop),
            Err(Error::BudgetExceeded {
                limit: MAX_DECODED_SIZE
            })
        );
    }

    #[test]
    fn the_table_and_the_message_are_streams_of_their_own() {
        // As in the runtime, each stream may hold MAX_SIZE bytes: a table of 2 MiB and a
        // message of 63 MiB read, though together they pass MAX_SIZE.
        let unknown = |len: usize| {
            let mut b = w().tag(50, 2).varint(len as u64).build();
            b.resize(b.len() + len, 0);
            b
        };
        let mut table = w().bytes(PbStringTableTypes::RECORD, &[]).build();
        table.extend(unknown(2 << 20));
        let mut data = w().varint(table.len() as u64).build();
        data.extend(&table);
        data.extend(w().int(PbClass::FQ_NAME, 0).build());
        data.extend(unknown(63 << 20));
        assert!(data.len() > crate::wire::MAX_SIZE);
        let (t, c) = parse_jvm_data::<PbClass>(&data).unwrap();
        assert_eq!((t.record.len(), c.fq_name), (1, Some(0)));
        // A message stream of more than MAX_SIZE is too large.
        data.resize(data.len() + (2 << 20), 0);
        assert!(matches!(
            parse_jvm_data::<PbClass>(&data),
            Err(Error::TooLarge { .. })
        ));
        // Records and messages may run past the end of their stream, cut between two
        // fields (kotlin-metadata-jvm reads both of these).
        let data = [0x04, 0x0A, 0x10, 0x08, 0x02, 0x18, 0x00];
        let (t, c) = parse_jvm_data::<PbClass>(&data).unwrap();
        assert_eq!((t.record[0].range(), c.fq_name), (2, Some(0)));
        let data = [
            0x04, 0x0A, 0x02, 0x08, 0x02, 0x18, 0x00, 0x4A, 0x32, 0x10, 0x01, 0x1A, 0x02, 0x30,
            0x00,
        ];
        let (_, c) = parse_jvm_data::<PbClass>(&data).unwrap();
        let f = &c.function[0];
        assert_eq!(f.name, Some(1));
        assert_eq!(f.return_type.as_ref().unwrap().class_name, Some(0));
    }

    #[test]
    fn enums_round_trip_their_numbers() {
        for n in 0..13 {
            assert_eq!(PbValueType::from_number(n).unwrap().number(), n);
        }
        assert_eq!(PbValueType::from_number(13), None);
        assert_eq!(PbQualifiedNameKind::from_number(-1), None);
        assert_eq!(
            PbStringOperation::from_number(2),
            Some(PbStringOperation::DescToClassId)
        );
        assert_eq!(
            PbEffectConditionKind::from_number(2),
            Some(PbEffectConditionKind::HoldsInCondition)
        );
    }

    #[test]
    fn every_message_checks_its_required_fields() {
        let cases: Vec<(Result<()>, &str, &str)> = vec![
            (
                PbQualifiedName::parse(&[]).map(drop),
                "QualifiedNameTable.QualifiedName",
                "short_name",
            ),
            (PbAnnotation::parse(&[]).map(drop), "Annotation", "id"),
            (
                PbAnnotationArgument::parse(&[]).map(drop),
                "Annotation.Argument",
                "name_id",
            ),
            (PbTypeParameter::parse(&[]).map(drop), "TypeParameter", "id"),
            (
                PbTypeParameter::parse(&w().int(PbTypeParameter::ID, 1).build()).map(drop),
                "TypeParameter",
                "name",
            ),
            (PbProperty::parse(&[]).map(drop), "Property", "name"),
            (
                PbValueParameter::parse(&[]).map(drop),
                "ValueParameter",
                "name",
            ),
            (PbTypeAlias::parse(&[]).map(drop), "TypeAlias", "name"),
            (
                PbCompilerPluginData::parse(&[]).map(drop),
                "CompilerPluginData",
                "plugin_id",
            ),
            (
                PbCompilerPluginData::parse(&w().int(PbCompilerPluginData::PLUGIN_ID, 1).build())
                    .map(drop),
                "CompilerPluginData",
                "data",
            ),
        ];
        for (result, message, field) in cases {
            assert_eq!(
                result,
                Err(Error::MissingField {
                    message,
                    field,
                    at: 0
                })
            );
        }
        for parsed in [
            PbStringTable::parse(&[]).map(drop),
            PbQualifiedNameTable::parse(&[]).map(drop),
            PbType::parse(&[]).map(drop),
            PbTypeArgument::parse(&[]).map(drop),
            PbConstructor::parse(&[]).map(drop),
            PbEnumEntry::parse(&[]).map(drop),
            PbVersionRequirement::parse(&[]).map(drop),
            PbVersionRequirementTable::parse(&[]).map(drop),
            PbContract::parse(&[]).map(drop),
            PbEffect::parse(&[]).map(drop),
            PbExpression::parse(&[]).map(drop),
            PbJvmMethodSignature::parse(&[]).map(drop),
            PbJvmFieldSignature::parse(&[]).map(drop),
            PbJvmPropertySignature::parse(&[]).map(drop),
            PbTypeTable::parse(&[]).map(drop),
        ] {
            assert_eq!(parsed, Ok(()));
        }
    }

    #[test]
    fn property_and_jvm_signatures_parse() {
        let field = w()
            .int(PbJvmFieldSignature::NAME_FIELD, 1)
            .int(PbJvmFieldSignature::DESC, 2)
            .build();
        let getter = w().int(PbJvmMethodSignature::NAME_FIELD, 3).build();
        let sig = w()
            .bytes(PbJvmPropertySignature::FIELD, &field)
            .bytes(PbJvmPropertySignature::GETTER, &getter)
            .bytes(PbJvmPropertySignature::SETTER, &getter)
            .bytes(PbJvmPropertySignature::SYNTHETIC_METHOD, &getter)
            .bytes(PbJvmPropertySignature::DELEGATE_METHOD, &getter)
            .build();
        let bytes = w()
            .int(PbProperty::NAME_FIELD, 0)
            .int(PbProperty::FLAGS, 1798)
            .int(PbProperty::GETTER_FLAGS, 70)
            .int(PbProperty::RETURN_TYPE_ID, 4)
            .bytes(PbProperty::PROPERTY_SIGNATURE, &sig)
            .int(PbProperty::JVM_FLAGS, 1)
            .build();
        let p = PbProperty::parse(&bytes).unwrap();
        assert_eq!(
            (p.flags(), p.getter_flags, p.setter_flags),
            (1798, Some(70), None)
        );
        assert_eq!(p.return_type_id, Some(4));
        let s = p.property_signature.unwrap();
        assert_eq!(s.field.unwrap().desc, Some(2));
        assert_eq!(s.getter.unwrap().name, Some(3));
        assert!(s.setter.is_some() && s.synthetic_method.is_some() && s.delegate_method.is_some());
        assert_eq!(p.jvm_flags, Some(1));
        assert_eq!(PbProperty::default().flags(), 518);
    }
}
