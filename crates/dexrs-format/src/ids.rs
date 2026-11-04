//! Index and offset newtypes, the identifier tables and their records.
//!
//! Every table index and every offset is a newtype (ARCHITECTURE.md §3);
//! the `NO_INDEX` sentinel is exposed as `TypeIdx::NONE` and friends. The
//! fixed-size record tables (`string_ids`, `type_ids`, `proto_ids`,
//! `field_ids`, `method_ids`, `class_defs`, `call_site_ids`,
//! `method_handles`) are all views of the same shape, [`Table`], typed by
//! their index.

use std::fmt;
use std::marker::PhantomData;

use crate::access::AccessFlags;
use crate::error::{Error, Result};

/// The sentinel index value, `0xFFFF_FFFF`.
pub const NO_INDEX: u32 = 0xFFFF_FFFF;

/// Which fixed-size table or list an index or error refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TableKind {
    /// `string_ids`.
    StringIds,
    /// `type_ids`.
    TypeIds,
    /// `proto_ids`.
    ProtoIds,
    /// `field_ids`.
    FieldIds,
    /// `method_ids`.
    MethodIds,
    /// `class_defs`.
    ClassDefs,
    /// `call_site_ids` (located through the map list).
    CallSiteIds,
    /// `method_handles` (located through the map list).
    MethodHandles,
    /// The `map_list`.
    MapList,
    /// A `type_list`.
    TypeList,
    /// The `tries` of a code item.
    Tries,
    /// The `encoded_catch_handler_list` of a code item.
    CatchHandlers,
}

impl TableKind {
    /// The name of the table in the format specification.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::StringIds => "string_ids",
            Self::TypeIds => "type_ids",
            Self::ProtoIds => "proto_ids",
            Self::FieldIds => "field_ids",
            Self::MethodIds => "method_ids",
            Self::ClassDefs => "class_defs",
            Self::CallSiteIds => "call_site_ids",
            Self::MethodHandles => "method_handles",
            Self::MapList => "map_list",
            Self::TypeList => "type_list",
            Self::Tries => "tries",
            Self::CatchHandlers => "catch_handlers",
        }
    }
}

impl fmt::Display for TableKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A byte offset from the start of the file.
///
/// For a version 041 container this is an offset from the start of the
/// container, as the format specifies: no offset is relative to a header.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Offset(pub u32);

impl Offset {
    /// The offset as a slice position.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self.0 as usize
    }

    /// Converts a slice position, or `None` when it does not fit in 32 bits.
    #[must_use]
    pub fn from_usize(at: usize) -> Option<Self> {
        u32::try_from(at).ok().map(Self)
    }

    /// Converts a slice position, clamping to `u32::MAX`. For error reports.
    #[must_use]
    pub fn saturating_from(at: usize) -> Self {
        Self(u32::try_from(at).unwrap_or(u32::MAX))
    }

    /// Whether the offset is zero, the value the format uses for "absent".
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// `Some(self)` unless zero.
    #[must_use]
    pub const fn non_zero(self) -> Option<Self> {
        if self.0 == 0 { None } else { Some(self) }
    }

    /// `self + n`, or `None` on overflow.
    #[must_use]
    pub const fn checked_add(self, n: u32) -> Option<Self> {
        match self.0.checked_add(n) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Whether the offset is a multiple of `align`.
    #[must_use]
    pub const fn is_aligned(self, align: u32) -> bool {
        align == 0 || self.0 % align == 0
    }
}

impl fmt::Debug for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Offset({:#x})", self.0)
    }
}

impl fmt::Display for Offset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#x}", self.0)
    }
}

/// An offset in 16-bit code units from the start of a code item's `insns`.
///
/// Defined by `dexrs-insn` and re-exported here, so try ranges, handler addresses and
/// debug-info addresses are the same type as decoded instruction positions.
pub use dexrs_insn::CodeUnit;

macro_rules! define_index {
    ($(#[$doc:meta])* $name:ident, $kind:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl $name {
            /// The `NO_INDEX` sentinel.
            pub const NONE: Self = Self(NO_INDEX);

            /// The table this index addresses.
            pub const KIND: TableKind = $kind;

            /// Whether this is the `NO_INDEX` sentinel.
            #[must_use]
            pub const fn is_none(self) -> bool {
                self.0 == NO_INDEX
            }

            /// Whether this is a real index (not the sentinel).
            #[must_use]
            pub const fn is_some(self) -> bool {
                self.0 != NO_INDEX
            }

            /// The raw value.
            #[must_use]
            pub const fn raw(self) -> u32 {
                self.0
            }

            /// The index as a table position, or `None` for the sentinel.
            #[must_use]
            pub const fn index(self) -> Option<usize> {
                if self.0 == NO_INDEX { None } else { Some(self.0 as usize) }
            }

            /// Builds the index from a 16-bit operand, as instruction formats
            /// and class data carry it.
            #[must_use]
            pub const fn from_u16(v: u16) -> Self {
                Self(v as u32)
            }

            /// Builds the index from a table position, or `None` when it does
            /// not fit below the sentinel.
            #[must_use]
            pub fn from_usize(i: usize) -> Option<Self> {
                match u32::try_from(i) {
                    Ok(v) if v != NO_INDEX => Some(Self(v)),
                    _ => None,
                }
            }
        }

        impl From<u16> for $name {
            fn from(v: u16) -> Self {
                Self::from_u16(v)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                if self.is_none() {
                    write!(f, "{}(NONE)", stringify!($name))
                } else {
                    write!(f, "{}({})", stringify!($name), self.0)
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                if self.is_none() { f.write_str("NO_INDEX") } else { write!(f, "{}", self.0) }
            }
        }
    };
}

define_index!(
    /// Index into `string_ids`.
    StringIdx,
    TableKind::StringIds
);
define_index!(
    /// Index into `type_ids`.
    TypeIdx,
    TableKind::TypeIds
);
define_index!(
    /// Index into `proto_ids`.
    ProtoIdx,
    TableKind::ProtoIds
);
define_index!(
    /// Index into `field_ids`.
    FieldIdx,
    TableKind::FieldIds
);
define_index!(
    /// Index into `method_ids`.
    MethodIdx,
    TableKind::MethodIds
);
define_index!(
    /// Index into `class_defs`.
    ClassDefIdx,
    TableKind::ClassDefs
);
define_index!(
    /// Index into `call_site_ids`.
    CallSiteIdx,
    TableKind::CallSiteIds
);
define_index!(
    /// Index into `method_handles`.
    MethodHandleIdx,
    TableKind::MethodHandles
);

/// `string_id_item`: where the string's data lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StringIdItem {
    /// Offset of the `string_data_item`.
    pub data_off: Offset,
}

/// `type_id_item`: the descriptor string of a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeIdItem {
    /// The descriptor string, e.g. `Ljava/lang/Object;`.
    pub descriptor: StringIdx,
}

/// `proto_id_item`: a method prototype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProtoIdItem {
    /// The shorty descriptor string.
    pub shorty: StringIdx,
    /// The return type.
    pub return_type: TypeIdx,
    /// Offset of the parameter `type_list`, or `None` when there are none.
    pub parameters_off: Option<Offset>,
}

/// `field_id_item`: a field reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldIdItem {
    /// The defining class.
    pub class: TypeIdx,
    /// The field's type.
    pub type_: TypeIdx,
    /// The field's name.
    pub name: StringIdx,
}

/// `method_id_item`: a method reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MethodIdItem {
    /// The defining class (a class or an array type).
    pub class: TypeIdx,
    /// The prototype.
    pub proto: ProtoIdx,
    /// The method's name.
    pub name: StringIdx,
}

/// `class_def_item`: a class definition. Offsets are `None` when the file
/// stores zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClassDefItem {
    /// The class being defined.
    pub class: TypeIdx,
    /// Access flags.
    pub access: AccessFlags,
    /// The superclass, or [`TypeIdx::NONE`] for `java.lang.Object`.
    pub superclass: TypeIdx,
    /// Offset of the interfaces `type_list`.
    pub interfaces_off: Option<Offset>,
    /// The source file name, or [`StringIdx::NONE`].
    pub source_file: StringIdx,
    /// Offset of the `annotations_directory_item`.
    pub annotations_off: Option<Offset>,
    /// Offset of the `class_data_item`.
    pub class_data_off: Option<Offset>,
    /// Offset of the `encoded_array_item` holding static field initial values.
    pub static_values_off: Option<Offset>,
}

/// `call_site_id_item`: where a call site's encoded array lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CallSiteIdItem {
    /// Offset of the `call_site_item` (an `encoded_array_item`).
    pub call_site_off: Offset,
}

/// The kind of a `method_handle_item`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MethodHandleKind {
    /// `METHOD_HANDLE_TYPE_STATIC_PUT` (0x00).
    StaticPut,
    /// `METHOD_HANDLE_TYPE_STATIC_GET` (0x01).
    StaticGet,
    /// `METHOD_HANDLE_TYPE_INSTANCE_PUT` (0x02).
    InstancePut,
    /// `METHOD_HANDLE_TYPE_INSTANCE_GET` (0x03).
    InstanceGet,
    /// `METHOD_HANDLE_TYPE_INVOKE_STATIC` (0x04).
    InvokeStatic,
    /// `METHOD_HANDLE_TYPE_INVOKE_INSTANCE` (0x05).
    InvokeInstance,
    /// `METHOD_HANDLE_TYPE_INVOKE_CONSTRUCTOR` (0x06).
    InvokeConstructor,
    /// `METHOD_HANDLE_TYPE_INVOKE_DIRECT` (0x07).
    InvokeDirect,
    /// `METHOD_HANDLE_TYPE_INVOKE_INTERFACE` (0x08).
    InvokeInterface,
    /// A value the format does not define.
    Unknown(u16),
}

impl MethodHandleKind {
    /// Decodes the `method_handle_type` field.
    #[must_use]
    pub const fn from_code(code: u16) -> Self {
        match code {
            0x00 => Self::StaticPut,
            0x01 => Self::StaticGet,
            0x02 => Self::InstancePut,
            0x03 => Self::InstanceGet,
            0x04 => Self::InvokeStatic,
            0x05 => Self::InvokeInstance,
            0x06 => Self::InvokeConstructor,
            0x07 => Self::InvokeDirect,
            0x08 => Self::InvokeInterface,
            other => Self::Unknown(other),
        }
    }

    /// The `method_handle_type` value.
    #[must_use]
    pub const fn code(self) -> u16 {
        match self {
            Self::StaticPut => 0x00,
            Self::StaticGet => 0x01,
            Self::InstancePut => 0x02,
            Self::InstanceGet => 0x03,
            Self::InvokeStatic => 0x04,
            Self::InvokeInstance => 0x05,
            Self::InvokeConstructor => 0x06,
            Self::InvokeDirect => 0x07,
            Self::InvokeInterface => 0x08,
            Self::Unknown(v) => v,
        }
    }

    /// Whether the handle targets a field (the four accessor kinds).
    #[must_use]
    pub const fn is_field(self) -> bool {
        matches!(
            self,
            Self::StaticPut | Self::StaticGet | Self::InstancePut | Self::InstanceGet
        )
    }

    /// Whether the handle targets a method (the five invoke kinds).
    #[must_use]
    pub const fn is_method(self) -> bool {
        matches!(
            self,
            Self::InvokeStatic
                | Self::InvokeInstance
                | Self::InvokeConstructor
                | Self::InvokeDirect
                | Self::InvokeInterface
        )
    }

    /// The smali keyword for the kind, or `None` for an unknown value.
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::StaticPut => "static-put",
            Self::StaticGet => "static-get",
            Self::InstancePut => "instance-put",
            Self::InstanceGet => "instance-get",
            Self::InvokeStatic => "invoke-static",
            Self::InvokeInstance => "invoke-instance",
            Self::InvokeConstructor => "invoke-constructor",
            Self::InvokeDirect => "invoke-direct",
            Self::InvokeInterface => "invoke-interface",
            Self::Unknown(_) => return None,
        })
    }
}

impl fmt::Display for MethodHandleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(n) => f.write_str(n),
            None => write!(f, "unknown({:#x})", self.code()),
        }
    }
}

/// What a method handle refers to, chosen by its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MethodHandleTarget {
    /// A field, for the four accessor kinds.
    Field(FieldIdx),
    /// A method, for the five invoke kinds.
    Method(MethodIdx),
    /// The raw id of a handle whose kind the format does not define.
    Unknown(u16),
}

/// `method_handle_item`: a method handle constant (version 038 and later).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MethodHandleItem {
    /// What the handle does.
    pub kind: MethodHandleKind,
    /// A `field_ids` or `method_ids` index, depending on `kind`.
    pub field_or_method: u16,
}

impl MethodHandleItem {
    /// The target typed by `kind`: a field for accessors, a method for
    /// invokers.
    #[must_use]
    pub const fn target(&self) -> MethodHandleTarget {
        if self.kind.is_field() {
            MethodHandleTarget::Field(FieldIdx::from_u16(self.field_or_method))
        } else if self.kind.is_method() {
            MethodHandleTarget::Method(MethodIdx::from_u16(self.field_or_method))
        } else {
            MethodHandleTarget::Unknown(self.field_or_method)
        }
    }

    /// The target as a field index, when `kind` is a field accessor.
    #[must_use]
    pub const fn field(&self) -> Option<FieldIdx> {
        if self.kind.is_field() {
            Some(FieldIdx::from_u16(self.field_or_method))
        } else {
            None
        }
    }

    /// The target as a method index, when `kind` is an invoke kind.
    #[must_use]
    pub const fn method(&self) -> Option<MethodIdx> {
        if self.kind.is_method() {
            Some(MethodIdx::from_u16(self.field_or_method))
        } else {
            None
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// An index type that addresses one of the fixed-size record tables.
///
/// Implemented by the eight index newtypes; not implementable outside this
/// crate.
pub trait TableIndex: Copy + fmt::Debug + sealed::Sealed {
    /// The record type of the table.
    type Item: Copy + fmt::Debug;

    /// Which table.
    const KIND: TableKind;

    /// Size of one record in bytes.
    const RECORD_SIZE: usize;

    /// The raw index value.
    fn raw(self) -> u32;

    /// Builds an index from a raw value.
    fn from_raw(raw: u32) -> Self;

    /// Parses record `i` of a table slice that holds whole records, or
    /// `None` when `i` is past the end.
    fn record(table: &[u8], i: usize) -> Option<Self::Item>;
}

/// Record `i` of a table of `N`-byte records, or `None` past the end.
#[inline]
fn fixed<const N: usize>(table: &[u8], i: usize) -> Option<&[u8; N]> {
    table.get(i.checked_mul(N)?..)?.first_chunk::<N>()
}

#[inline]
const fn opt_off(v: u32) -> Option<Offset> {
    if v == 0 { None } else { Some(Offset(v)) }
}

impl sealed::Sealed for StringIdx {}
impl TableIndex for StringIdx {
    type Item = StringIdItem;
    const KIND: TableKind = TableKind::StringIds;
    const RECORD_SIZE: usize = 4;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<StringIdItem> {
        let r = fixed::<4>(table, i)?;
        Some(StringIdItem {
            data_off: Offset(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
        })
    }
}

impl sealed::Sealed for TypeIdx {}
impl TableIndex for TypeIdx {
    type Item = TypeIdItem;
    const KIND: TableKind = TableKind::TypeIds;
    const RECORD_SIZE: usize = 4;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<TypeIdItem> {
        let r = fixed::<4>(table, i)?;
        Some(TypeIdItem {
            descriptor: StringIdx(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
        })
    }
}

impl sealed::Sealed for ProtoIdx {}
impl TableIndex for ProtoIdx {
    type Item = ProtoIdItem;
    const KIND: TableKind = TableKind::ProtoIds;
    const RECORD_SIZE: usize = 12;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<ProtoIdItem> {
        let r = fixed::<12>(table, i)?;
        Some(ProtoIdItem {
            shorty: StringIdx(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
            return_type: TypeIdx(u32::from_le_bytes([r[4], r[5], r[6], r[7]])),
            parameters_off: opt_off(u32::from_le_bytes([r[8], r[9], r[10], r[11]])),
        })
    }
}

impl sealed::Sealed for FieldIdx {}
impl TableIndex for FieldIdx {
    type Item = FieldIdItem;
    const KIND: TableKind = TableKind::FieldIds;
    const RECORD_SIZE: usize = 8;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<FieldIdItem> {
        let r = fixed::<8>(table, i)?;
        Some(FieldIdItem {
            class: TypeIdx::from_u16(u16::from_le_bytes([r[0], r[1]])),
            type_: TypeIdx::from_u16(u16::from_le_bytes([r[2], r[3]])),
            name: StringIdx(u32::from_le_bytes([r[4], r[5], r[6], r[7]])),
        })
    }
}

impl sealed::Sealed for MethodIdx {}
impl TableIndex for MethodIdx {
    type Item = MethodIdItem;
    const KIND: TableKind = TableKind::MethodIds;
    const RECORD_SIZE: usize = 8;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<MethodIdItem> {
        let r = fixed::<8>(table, i)?;
        Some(MethodIdItem {
            class: TypeIdx::from_u16(u16::from_le_bytes([r[0], r[1]])),
            proto: ProtoIdx::from_u16(u16::from_le_bytes([r[2], r[3]])),
            name: StringIdx(u32::from_le_bytes([r[4], r[5], r[6], r[7]])),
        })
    }
}

impl sealed::Sealed for ClassDefIdx {}
impl TableIndex for ClassDefIdx {
    type Item = ClassDefItem;
    const KIND: TableKind = TableKind::ClassDefs;
    const RECORD_SIZE: usize = 32;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<ClassDefItem> {
        let r = fixed::<32>(table, i)?;
        Some(ClassDefItem {
            class: TypeIdx(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
            access: AccessFlags(u32::from_le_bytes([r[4], r[5], r[6], r[7]])),
            superclass: TypeIdx(u32::from_le_bytes([r[8], r[9], r[10], r[11]])),
            interfaces_off: opt_off(u32::from_le_bytes([r[12], r[13], r[14], r[15]])),
            source_file: StringIdx(u32::from_le_bytes([r[16], r[17], r[18], r[19]])),
            annotations_off: opt_off(u32::from_le_bytes([r[20], r[21], r[22], r[23]])),
            class_data_off: opt_off(u32::from_le_bytes([r[24], r[25], r[26], r[27]])),
            static_values_off: opt_off(u32::from_le_bytes([r[28], r[29], r[30], r[31]])),
        })
    }
}

impl sealed::Sealed for CallSiteIdx {}
impl TableIndex for CallSiteIdx {
    type Item = CallSiteIdItem;
    const KIND: TableKind = TableKind::CallSiteIds;
    const RECORD_SIZE: usize = 4;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<CallSiteIdItem> {
        let r = fixed::<4>(table, i)?;
        Some(CallSiteIdItem {
            call_site_off: Offset(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
        })
    }
}

impl sealed::Sealed for MethodHandleIdx {}
impl TableIndex for MethodHandleIdx {
    type Item = MethodHandleItem;
    const KIND: TableKind = TableKind::MethodHandles;
    const RECORD_SIZE: usize = 8;
    fn raw(self) -> u32 {
        self.0
    }
    fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    fn record(table: &[u8], i: usize) -> Option<MethodHandleItem> {
        let r = fixed::<8>(table, i)?;
        Some(MethodHandleItem {
            kind: MethodHandleKind::from_code(u16::from_le_bytes([r[0], r[1]])),
            field_or_method: u16::from_le_bytes([r[4], r[5]]),
        })
    }
}

/// A fixed-size record table, addressed by its index type.
///
/// The table's byte range was bounds-checked when the file was opened, so
/// [`get`](Self::get) only has to check the index and iteration cannot fail.
/// Lookups allocate nothing.
#[derive(Clone, Copy)]
pub struct Table<'a, I: TableIndex> {
    bytes: &'a [u8],
    at: Offset,
    _idx: PhantomData<I>,
}

impl<I: TableIndex> fmt::Debug for Table<'_, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Table")
            .field("kind", &I::KIND)
            .field("at", &self.at)
            .field("len", &self.len())
            .finish()
    }
}

impl<'a, I: TableIndex> Table<'a, I> {
    /// A view over `bytes`, which must hold exactly `len * RECORD_SIZE` bytes
    /// of records that start at `at` in the file. Any trailing partial record
    /// is ignored.
    #[must_use]
    pub fn new(bytes: &'a [u8], at: Offset) -> Self {
        let whole = bytes.len() - bytes.len() % I::RECORD_SIZE;
        Self {
            bytes: bytes.get(..whole).unwrap_or(&[]),
            at,
            _idx: PhantomData,
        }
    }

    /// An empty table.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            bytes: &[],
            at: Offset(0),
            _idx: PhantomData,
        }
    }

    /// Which table this is.
    #[must_use]
    pub const fn kind(&self) -> TableKind {
        I::KIND
    }

    /// Number of records.
    #[must_use]
    pub fn len(&self) -> u32 {
        // RECORD_SIZE >= 4 and the slice is at most 4 GiB, so this fits.
        u32::try_from(self.bytes.len() / I::RECORD_SIZE).unwrap_or(u32::MAX)
    }

    /// Whether the table has no records.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Offset of the first record.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// The raw bytes of the table.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// Record `idx`, or [`Error::IndexOutOfRange`] (also for `NONE`).
    pub fn get(&self, idx: I) -> Result<I::Item> {
        I::record(self.bytes, idx.raw() as usize).ok_or(Error::IndexOutOfRange {
            table: I::KIND,
            idx: idx.raw(),
            len: self.len(),
        })
    }

    /// Whether `idx` addresses a record.
    #[must_use]
    pub fn contains(&self, idx: I) -> bool {
        idx.raw() != NO_INDEX && idx.raw() < self.len()
    }

    /// File offset of record `idx`, or `None` when out of range.
    #[must_use]
    pub fn record_offset(&self, idx: I) -> Option<Offset> {
        if !self.contains(idx) {
            return None;
        }
        let rel = u32::try_from((idx.raw() as usize).checked_mul(I::RECORD_SIZE)?).ok()?;
        self.at.checked_add(rel)
    }

    /// Iterates over the records in index order.
    #[must_use]
    pub fn iter(&self) -> TableIter<'a, I> {
        TableIter {
            bytes: self.bytes,
            front: 0,
            back: self.bytes.len() / I::RECORD_SIZE,
            _idx: PhantomData,
        }
    }

    /// Iterates over `(index, record)` pairs in index order.
    #[must_use]
    pub fn entries(&self) -> Entries<'a, I> {
        Entries { inner: self.iter() }
    }
}

impl<'a, I: TableIndex> IntoIterator for &Table<'a, I> {
    type Item = I::Item;
    type IntoIter = TableIter<'a, I>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the records of a [`Table`].
#[derive(Clone)]
pub struct TableIter<'a, I: TableIndex> {
    bytes: &'a [u8],
    front: usize,
    back: usize,
    _idx: PhantomData<I>,
}

impl<I: TableIndex> fmt::Debug for TableIter<'_, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TableIter")
            .field("kind", &I::KIND)
            .field("front", &self.front)
            .field("back", &self.back)
            .finish()
    }
}

impl<I: TableIndex> Iterator for TableIter<'_, I> {
    type Item = I::Item;

    fn next(&mut self) -> Option<I::Item> {
        if self.front >= self.back {
            return None;
        }
        let item = I::record(self.bytes, self.front)?;
        self.front += 1;
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.back - self.front;
        (n, Some(n))
    }

    fn nth(&mut self, n: usize) -> Option<I::Item> {
        self.front = self.front.saturating_add(n).min(self.back);
        self.next()
    }
}

impl<I: TableIndex> DoubleEndedIterator for TableIter<'_, I> {
    fn next_back(&mut self) -> Option<I::Item> {
        if self.front >= self.back {
            return None;
        }
        self.back -= 1;
        I::record(self.bytes, self.back)
    }
}

impl<I: TableIndex> ExactSizeIterator for TableIter<'_, I> {}

impl<I: TableIndex> std::iter::FusedIterator for TableIter<'_, I> {}

/// Iterator over `(index, record)` pairs of a [`Table`].
#[derive(Clone, Debug)]
pub struct Entries<'a, I: TableIndex> {
    inner: TableIter<'a, I>,
}

impl<I: TableIndex> Iterator for Entries<'_, I> {
    type Item = (I, I::Item);

    fn next(&mut self) -> Option<(I, I::Item)> {
        let idx = I::from_raw(u32::try_from(self.inner.front).ok()?);
        let item = self.inner.next()?;
        Some((idx, item))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<I: TableIndex> ExactSizeIterator for Entries<'_, I> {}

impl<I: TableIndex> std::iter::FusedIterator for Entries<'_, I> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_sentinel_and_conversions() {
        assert!(TypeIdx::NONE.is_none());
        assert!(!TypeIdx(0).is_none());
        assert_eq!(TypeIdx::NONE.index(), None);
        assert_eq!(TypeIdx(7).index(), Some(7));
        assert_eq!(TypeIdx::from_u16(0xFFFF), TypeIdx(0xFFFF));
        assert_eq!(TypeIdx::from(3u16), TypeIdx(3));
        assert_eq!(StringIdx::from_usize(5), Some(StringIdx(5)));
        assert_eq!(StringIdx::from_usize(NO_INDEX as usize), None);
        assert_eq!(format!("{:?}", MethodIdx(4)), "MethodIdx(4)");
        assert_eq!(format!("{:?}", MethodIdx::NONE), "MethodIdx(NONE)");
        assert_eq!(MethodIdx::NONE.to_string(), "NO_INDEX");
        assert_eq!(MethodIdx(9).to_string(), "9");
    }

    #[test]
    fn offset_and_code_unit_helpers() {
        assert_eq!(Offset(0x70).as_usize(), 0x70);
        assert_eq!(Offset::from_usize(1 << 40), None);
        assert_eq!(Offset::saturating_from(1 << 40), Offset(u32::MAX));
        assert_eq!(Offset(0).non_zero(), None);
        assert_eq!(Offset(4).non_zero(), Some(Offset(4)));
        assert_eq!(Offset(u32::MAX).checked_add(1), None);
        assert!(Offset(8).is_aligned(4));
        assert!(!Offset(6).is_aligned(4));
        assert!(Offset(6).is_aligned(0));
        assert_eq!(Offset(0x1234).to_string(), "0x1234");
        assert_eq!(format!("{:?}", Offset(0x1234)), "Offset(0x1234)");
        assert_eq!(CodeUnit(3).byte_offset(), Some(6));
        assert_eq!(CodeUnit(u32::MAX).checked_add(1), None);
        assert_eq!(CodeUnit(0x1f).to_string(), "001f");
        assert_eq!(format!("{:?}", CodeUnit(0x1f)), "CodeUnit(0x001f)");
    }

    #[test]
    fn table_kind_names_follow_the_spec() {
        assert_eq!(TableKind::StringIds.to_string(), "string_ids");
        assert_eq!(TableKind::CatchHandlers.to_string(), "catch_handlers");
        assert_eq!(StringIdx::KIND, TableKind::StringIds);
        assert_eq!(MethodHandleIdx::KIND, TableKind::MethodHandles);
    }

    #[test]
    fn method_handle_kinds_round_trip() {
        for code in 0..=8u16 {
            let k = MethodHandleKind::from_code(code);
            assert_eq!(k.code(), code);
            assert!(k.name().is_some());
            assert_ne!(k.is_field(), k.is_method());
        }
        let k = MethodHandleKind::from_code(9);
        assert_eq!(k, MethodHandleKind::Unknown(9));
        assert_eq!(k.to_string(), "unknown(0x9)");
        assert!(!k.is_field() && !k.is_method());
        let h = MethodHandleItem {
            kind: MethodHandleKind::StaticGet,
            field_or_method: 5,
        };
        assert_eq!(h.field(), Some(FieldIdx(5)));
        assert_eq!(h.method(), None);
        assert_eq!(h.target(), MethodHandleTarget::Field(FieldIdx(5)));
        let h = MethodHandleItem {
            kind: MethodHandleKind::InvokeDirect,
            field_or_method: 6,
        };
        assert_eq!(h.method(), Some(MethodIdx(6)));
        assert_eq!(h.field(), None);
        assert_eq!(h.target(), MethodHandleTarget::Method(MethodIdx(6)));
        for code in 0..=8u16 {
            let h = MethodHandleItem {
                kind: MethodHandleKind::from_code(code),
                field_or_method: 3,
            };
            let expect = if code < 4 {
                MethodHandleTarget::Field(FieldIdx(3))
            } else {
                MethodHandleTarget::Method(MethodIdx(3))
            };
            assert_eq!(h.target(), expect);
        }
        let h = MethodHandleItem {
            kind: MethodHandleKind::Unknown(9),
            field_or_method: 7,
        };
        assert_eq!(h.target(), MethodHandleTarget::Unknown(7));
    }

    #[test]
    fn string_table_get_and_iter() {
        let bytes = [1, 0, 0, 0, 0x70, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF];
        let t: Table<'_, StringIdx> = Table::new(&bytes, Offset(0x70));
        assert_eq!(t.len(), 3);
        assert!(!t.is_empty());
        assert_eq!(
            t.get(StringIdx(1)),
            Ok(StringIdItem {
                data_off: Offset(0x70)
            })
        );
        assert_eq!(
            t.get(StringIdx(2)),
            Ok(StringIdItem {
                data_off: Offset(u32::MAX)
            })
        );
        assert_eq!(
            t.get(StringIdx(3)),
            Err(Error::IndexOutOfRange {
                table: TableKind::StringIds,
                idx: 3,
                len: 3
            })
        );
        assert_eq!(
            t.get(StringIdx::NONE),
            Err(Error::IndexOutOfRange {
                table: TableKind::StringIds,
                idx: NO_INDEX,
                len: 3
            })
        );
        assert_eq!(t.record_offset(StringIdx(2)), Some(Offset(0x78)));
        assert_eq!(t.record_offset(StringIdx(3)), None);
        let offs: Vec<u32> = t.iter().map(|s| s.data_off.0).collect();
        assert_eq!(offs, [1, 0x70, u32::MAX]);
        let back: Vec<u32> = t.iter().rev().map(|s| s.data_off.0).collect();
        assert_eq!(back, [u32::MAX, 0x70, 1]);
        assert_eq!(t.iter().len(), 3);
        let idxs: Vec<StringIdx> = t.entries().map(|(i, _)| i).collect();
        assert_eq!(idxs, [StringIdx(0), StringIdx(1), StringIdx(2)]);
        assert_eq!(t.iter().nth(1).map(|s| s.data_off), Some(Offset(0x70)));
        assert_eq!(t.iter().nth(5), None);
    }

    #[test]
    fn partial_trailing_record_is_ignored() {
        let bytes = [1, 0, 0, 0, 2, 0];
        let t: Table<'_, TypeIdx> = Table::new(&bytes, Offset(0));
        assert_eq!(t.len(), 1);
        let e: Table<'_, TypeIdx> = Table::empty();
        assert_eq!(e.len(), 0);
        assert!(e.is_empty());
        assert!(e.iter().next().is_none());
    }

    #[test]
    fn class_def_record_fields() {
        let mut r = [0u8; 32];
        r[0] = 5; // class
        r[4] = 0x01;
        r[5] = 0x10; // access 0x1001
        r[8..12].copy_from_slice(&u32::MAX.to_le_bytes()); // superclass NONE
        r[12] = 0x40; // interfaces_off
        r[16..20].copy_from_slice(&u32::MAX.to_le_bytes()); // source_file NONE
        r[28] = 0x80; // static_values_off
        let t: Table<'_, ClassDefIdx> = Table::new(&r, Offset(0));
        let cd = t.get(ClassDefIdx(0)).unwrap();
        assert_eq!(cd.class, TypeIdx(5));
        assert_eq!(cd.access.bits(), 0x1001);
        assert!(cd.superclass.is_none());
        assert_eq!(cd.interfaces_off, Some(Offset(0x40)));
        assert!(cd.source_file.is_none());
        assert_eq!(cd.annotations_off, None);
        assert_eq!(cd.class_data_off, None);
        assert_eq!(cd.static_values_off, Some(Offset(0x80)));
    }

    #[test]
    fn proto_field_method_records() {
        let proto = [3, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0];
        let t: Table<'_, ProtoIdx> = Table::new(&proto, Offset(0));
        assert_eq!(
            t.get(ProtoIdx(0)).unwrap(),
            ProtoIdItem {
                shorty: StringIdx(3),
                return_type: TypeIdx(2),
                parameters_off: None
            }
        );
        let field = [1, 0, 2, 0, 9, 0, 0, 0];
        let t: Table<'_, FieldIdx> = Table::new(&field, Offset(0));
        assert_eq!(
            t.get(FieldIdx(0)).unwrap(),
            FieldIdItem {
                class: TypeIdx(1),
                type_: TypeIdx(2),
                name: StringIdx(9)
            }
        );
        let t: Table<'_, MethodIdx> = Table::new(&field, Offset(0));
        assert_eq!(
            t.get(MethodIdx(0)).unwrap(),
            MethodIdItem {
                class: TypeIdx(1),
                proto: ProtoIdx(2),
                name: StringIdx(9)
            }
        );
        let mh = [4, 0, 0xAA, 0xAA, 7, 0, 0xBB, 0xBB];
        let t: Table<'_, MethodHandleIdx> = Table::new(&mh, Offset(0));
        assert_eq!(
            t.get(MethodHandleIdx(0)).unwrap(),
            MethodHandleItem {
                kind: MethodHandleKind::InvokeStatic,
                field_or_method: 7
            }
        );
        let cs = [0x10, 0, 0, 0];
        let t: Table<'_, CallSiteIdx> = Table::new(&cs, Offset(0));
        assert_eq!(
            t.get(CallSiteIdx(0)).unwrap(),
            CallSiteIdItem {
                call_site_off: Offset(0x10)
            }
        );
    }
}
