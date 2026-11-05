//! The constant pool (JVMS §4.4).
//!
//! [`ClassFile::parse`](crate::ClassFile::parse) reads the pool once,
//! recording where each entry starts, and then checks every reference
//! between entries: a `Class` names
//! a `Utf8`, a `Fieldref` a `Class` and a `NameAndType`, a `MethodHandle` a
//! member reference of the kind its `reference_kind` requires, and so on.
//! Lookups afterwards decode the entry's bytes again on demand.

use std::fmt;
use std::hash::{Hash, Hasher};

use crate::bytes::Reader;
use crate::error::{ClassOffset, Error, Result};
use crate::mutf8::CpUtf8;

/// An index into the constant pool. Displayed as javap does, `#12`.
///
/// Index 0 never names an entry; where the format allows "no entry" this
/// crate uses `Option<…>` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CpIndex(pub u16);

impl CpIndex {
    /// The index as a slice position.
    #[inline]
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for CpIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// The tag of a constant pool entry, with the values of JVMS Table 4.4-B.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[repr(u8)]
pub enum CpTag {
    /// `CONSTANT_Utf8`.
    Utf8 = 1,
    /// `CONSTANT_Integer`.
    Integer = 3,
    /// `CONSTANT_Float`.
    Float = 4,
    /// `CONSTANT_Long`.
    Long = 5,
    /// `CONSTANT_Double`.
    Double = 6,
    /// `CONSTANT_Class`.
    Class = 7,
    /// `CONSTANT_String`.
    String = 8,
    /// `CONSTANT_Fieldref`.
    Fieldref = 9,
    /// `CONSTANT_Methodref`.
    Methodref = 10,
    /// `CONSTANT_InterfaceMethodref`.
    InterfaceMethodref = 11,
    /// `CONSTANT_NameAndType`.
    NameAndType = 12,
    /// `CONSTANT_MethodHandle`.
    MethodHandle = 15,
    /// `CONSTANT_MethodType`.
    MethodType = 16,
    /// `CONSTANT_Dynamic`.
    Dynamic = 17,
    /// `CONSTANT_InvokeDynamic`.
    InvokeDynamic = 18,
    /// `CONSTANT_Module`.
    Module = 19,
    /// `CONSTANT_Package`.
    Package = 20,
}

impl CpTag {
    /// The tag with byte value `tag`, if JVMS §4.4 defines one.
    pub const fn from_u8(tag: u8) -> Option<Self> {
        Some(match tag {
            1 => Self::Utf8,
            3 => Self::Integer,
            4 => Self::Float,
            5 => Self::Long,
            6 => Self::Double,
            7 => Self::Class,
            8 => Self::String,
            9 => Self::Fieldref,
            10 => Self::Methodref,
            11 => Self::InterfaceMethodref,
            12 => Self::NameAndType,
            15 => Self::MethodHandle,
            16 => Self::MethodType,
            17 => Self::Dynamic,
            18 => Self::InvokeDynamic,
            19 => Self::Module,
            20 => Self::Package,
            _ => return None,
        })
    }

    /// The tag byte.
    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// The name without the `CONSTANT_` prefix, such as `"Utf8"`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "Utf8",
            Self::Integer => "Integer",
            Self::Float => "Float",
            Self::Long => "Long",
            Self::Double => "Double",
            Self::Class => "Class",
            Self::String => "String",
            Self::Fieldref => "Fieldref",
            Self::Methodref => "Methodref",
            Self::InterfaceMethodref => "InterfaceMethodref",
            Self::NameAndType => "NameAndType",
            Self::MethodHandle => "MethodHandle",
            Self::MethodType => "MethodType",
            Self::Dynamic => "Dynamic",
            Self::InvokeDynamic => "InvokeDynamic",
            Self::Module => "Module",
            Self::Package => "Package",
        }
    }

    /// How many bytes the entry takes after its tag, or `None` for `Utf8`,
    /// whose length is in the entry.
    const fn body_len(self) -> Option<usize> {
        match self {
            Self::Utf8 => None,
            Self::Class | Self::String | Self::MethodType | Self::Module | Self::Package => Some(2),
            Self::MethodHandle => Some(3),
            Self::Integer
            | Self::Float
            | Self::Fieldref
            | Self::Methodref
            | Self::InterfaceMethodref
            | Self::NameAndType
            | Self::Dynamic
            | Self::InvokeDynamic => Some(4),
            Self::Long | Self::Double => Some(8),
        }
    }

    /// Whether the entry takes two pool slots (`Long` and `Double`).
    #[inline]
    pub const fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }
}

impl fmt::Display for CpTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The `reference_kind` of a `CONSTANT_MethodHandle` (JVMS Table 5.4.3.5-A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[repr(u8)]
pub enum CpHandleKind {
    /// `REF_getField`.
    GetField = 1,
    /// `REF_getStatic`.
    GetStatic = 2,
    /// `REF_putField`.
    PutField = 3,
    /// `REF_putStatic`.
    PutStatic = 4,
    /// `REF_invokeVirtual`.
    InvokeVirtual = 5,
    /// `REF_invokeStatic`.
    InvokeStatic = 6,
    /// `REF_invokeSpecial`.
    InvokeSpecial = 7,
    /// `REF_newInvokeSpecial`.
    NewInvokeSpecial = 8,
    /// `REF_invokeInterface`.
    InvokeInterface = 9,
}

impl CpHandleKind {
    /// The kind with value `kind`, if it is in `1..=9`.
    pub const fn from_u8(kind: u8) -> Option<Self> {
        Some(match kind {
            1 => Self::GetField,
            2 => Self::GetStatic,
            3 => Self::PutField,
            4 => Self::PutStatic,
            5 => Self::InvokeVirtual,
            6 => Self::InvokeStatic,
            7 => Self::InvokeSpecial,
            8 => Self::NewInvokeSpecial,
            9 => Self::InvokeInterface,
            _ => return None,
        })
    }

    /// The `reference_kind` value.
    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// The JVMS name, such as `"REF_invokeStatic"`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::GetField => "REF_getField",
            Self::GetStatic => "REF_getStatic",
            Self::PutField => "REF_putField",
            Self::PutStatic => "REF_putStatic",
            Self::InvokeVirtual => "REF_invokeVirtual",
            Self::InvokeStatic => "REF_invokeStatic",
            Self::InvokeSpecial => "REF_invokeSpecial",
            Self::NewInvokeSpecial => "REF_newInvokeSpecial",
            Self::InvokeInterface => "REF_invokeInterface",
        }
    }
}

impl fmt::Display for CpHandleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One constant pool entry as it is stored: values, and the indices of the
/// entries it refers to.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum CpEntry<'a> {
    /// `CONSTANT_Utf8`.
    Utf8(CpUtf8<'a>),
    /// `CONSTANT_Integer`.
    Integer(i32),
    /// `CONSTANT_Float`.
    Float(f32),
    /// `CONSTANT_Long`.
    Long(i64),
    /// `CONSTANT_Double`.
    Double(f64),
    /// `CONSTANT_Class`: the `Utf8` of the binary name or array descriptor.
    Class {
        /// `name_index`.
        name: CpIndex,
    },
    /// `CONSTANT_String`: the `Utf8` of the value.
    String {
        /// `string_index`.
        string: CpIndex,
    },
    /// `CONSTANT_Fieldref`.
    Fieldref {
        /// `class_index`, a `Class`.
        class: CpIndex,
        /// `name_and_type_index`, a `NameAndType`.
        name_and_type: CpIndex,
    },
    /// `CONSTANT_Methodref`.
    Methodref {
        /// `class_index`, a `Class`.
        class: CpIndex,
        /// `name_and_type_index`, a `NameAndType`.
        name_and_type: CpIndex,
    },
    /// `CONSTANT_InterfaceMethodref`.
    InterfaceMethodref {
        /// `class_index`, a `Class`.
        class: CpIndex,
        /// `name_and_type_index`, a `NameAndType`.
        name_and_type: CpIndex,
    },
    /// `CONSTANT_NameAndType`.
    NameAndType {
        /// `name_index`, a `Utf8`.
        name: CpIndex,
        /// `descriptor_index`, a `Utf8`.
        descriptor: CpIndex,
    },
    /// `CONSTANT_MethodHandle`.
    MethodHandle {
        /// `reference_kind`.
        kind: CpHandleKind,
        /// `reference_index`, a member reference of the kind's family.
        reference: CpIndex,
    },
    /// `CONSTANT_MethodType`.
    MethodType {
        /// `descriptor_index`, a `Utf8`.
        descriptor: CpIndex,
    },
    /// `CONSTANT_Dynamic`.
    Dynamic {
        /// `bootstrap_method_attr_index`, into the `BootstrapMethods`
        /// attribute (which this crate skips).
        bootstrap_method: u16,
        /// `name_and_type_index`, a `NameAndType`.
        name_and_type: CpIndex,
    },
    /// `CONSTANT_InvokeDynamic`.
    InvokeDynamic {
        /// `bootstrap_method_attr_index`, into the `BootstrapMethods`
        /// attribute (which this crate skips).
        bootstrap_method: u16,
        /// `name_and_type_index`, a `NameAndType`.
        name_and_type: CpIndex,
    },
    /// `CONSTANT_Module`.
    Module {
        /// `name_index`, a `Utf8`.
        name: CpIndex,
    },
    /// `CONSTANT_Package`.
    Package {
        /// `name_index`, a `Utf8`.
        name: CpIndex,
    },
}

impl CpEntry<'_> {
    /// The entry's tag.
    pub const fn tag(&self) -> CpTag {
        match self {
            Self::Utf8(_) => CpTag::Utf8,
            Self::Integer(_) => CpTag::Integer,
            Self::Float(_) => CpTag::Float,
            Self::Long(_) => CpTag::Long,
            Self::Double(_) => CpTag::Double,
            Self::Class { .. } => CpTag::Class,
            Self::String { .. } => CpTag::String,
            Self::Fieldref { .. } => CpTag::Fieldref,
            Self::Methodref { .. } => CpTag::Methodref,
            Self::InterfaceMethodref { .. } => CpTag::InterfaceMethodref,
            Self::NameAndType { .. } => CpTag::NameAndType,
            Self::MethodHandle { .. } => CpTag::MethodHandle,
            Self::MethodType { .. } => CpTag::MethodType,
            Self::Dynamic { .. } => CpTag::Dynamic,
            Self::InvokeDynamic { .. } => CpTag::InvokeDynamic,
            Self::Module { .. } => CpTag::Module,
            Self::Package { .. } => CpTag::Package,
        }
    }
}

/// A numeric or string constant: the value of a `ConstantValue` attribute
/// or of a constant element value.
///
/// Equality and hashing compare floating-point values by their bits, so
/// `NaN` equals itself and `0.0` differs from `-0.0`, as constants do.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum CpValue<'a> {
    /// A `CONSTANT_Integer`, which also holds `boolean`, `byte`, `char` and
    /// `short` values.
    Integer(i32),
    /// A `CONSTANT_Float`.
    Float(f32),
    /// A `CONSTANT_Long`.
    Long(i64),
    /// A `CONSTANT_Double`.
    Double(f64),
    /// A string: the `Utf8` behind a `CONSTANT_String`, or for a `s`
    /// element value the `Utf8` itself.
    String(CpUtf8<'a>),
}

impl PartialEq for CpValue<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Integer(a), Self::Integer(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            (Self::Long(a), Self::Long(b)) => a == b,
            (Self::Double(a), Self::Double(b)) => a.to_bits() == b.to_bits(),
            (Self::String(a), Self::String(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for CpValue<'_> {}

impl Hash for CpValue<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Self::Integer(v) => v.hash(state),
            Self::Float(v) => v.to_bits().hash(state),
            Self::Long(v) => v.hash(state),
            Self::Double(v) => v.to_bits().hash(state),
            Self::String(v) => v.hash(state),
        }
    }
}

/// A `CONSTANT_Class` reference: the entry's index and its name, a binary
/// name in internal form (`java/lang/Object`) or an array descriptor.
///
/// Equality and hashing compare the name only.
#[derive(Debug, Clone, Copy)]
pub struct CpClass<'a> {
    /// The index of the `CONSTANT_Class` entry.
    pub index: CpIndex,
    /// The class name.
    pub name: CpUtf8<'a>,
}

impl PartialEq for CpClass<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for CpClass<'_> {}

impl Hash for CpClass<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl fmt::Display for CpClass<'_> {
    /// The class name, lossily decoded.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.name, f)
    }
}

/// A `CONSTANT_NameAndType` reference: the entry's index, a member name and
/// a descriptor.
///
/// Equality and hashing compare the name and descriptor only.
#[derive(Debug, Clone, Copy)]
pub struct CpNameAndType<'a> {
    /// The index of the `CONSTANT_NameAndType` entry.
    pub index: CpIndex,
    /// The member name.
    pub name: CpUtf8<'a>,
    /// The field or method descriptor.
    pub descriptor: CpUtf8<'a>,
}

impl PartialEq for CpNameAndType<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.descriptor == other.descriptor
    }
}

impl Eq for CpNameAndType<'_> {}

impl Hash for CpNameAndType<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name.hash(state);
        self.descriptor.hash(state);
    }
}

/// The constant pool of one class file.
///
/// Built by [`ClassFile::parse`](crate::ClassFile::parse), which checks
/// every entry and every reference between entries, so the lookups here
/// only fail for an index the pool does not hold.
#[derive(Clone)]
pub struct ConstantPool<'a> {
    bytes: &'a [u8],
    /// Where each entry's tag is, by index. Zero (the position of the magic,
    /// never an entry) for index 0 and for the slot after a `Long` or
    /// `Double`.
    offsets: Vec<u32>,
}

impl fmt::Debug for ConstantPool<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConstantPool")
            .field("count", &self.count())
            .finish_non_exhaustive()
    }
}

/// The smallest constant pool entry: a tag and a two-byte index.
const MIN_ENTRY: usize = 3;

impl<'a> ConstantPool<'a> {
    /// Reads `constant_pool_count` and the entries, then checks every
    /// reference between them.
    pub(crate) fn read(r: &mut Reader<'a>) -> Result<Self> {
        let count_at = r.pos();
        let count = r.u16()?;
        if count == 0 {
            return Err(Error::Malformed {
                at: ClassOffset::saturating_from(count_at),
                what: "constant_pool_count is zero",
            });
        }
        let bytes = r.file();
        let mut offsets = Vec::with_capacity(crate::bytes::bounded_capacity(
            usize::from(count),
            r.remaining(),
            MIN_ENTRY,
        ));
        offsets.push(0);
        let mut index: u16 = 1;
        while index < count {
            let at = r.pos();
            let tag_byte = r.u8()?;
            let Some(tag) = CpTag::from_u8(tag_byte) else {
                return Err(Error::BadCpTag {
                    at: ClassOffset::saturating_from(at),
                    index: CpIndex(index),
                    tag: tag_byte,
                });
            };
            if tag == CpTag::MethodHandle {
                // The kind is checked here so that every entry decodes later.
                let kind_at = r.pos();
                let kind = r.u8()?;
                if CpHandleKind::from_u8(kind).is_none() {
                    return Err(Error::BadMethodHandleKind {
                        at: ClassOffset::saturating_from(kind_at),
                        kind,
                    });
                }
                r.u16()?;
            } else if let Some(n) = tag.body_len() {
                r.take(n)?;
            } else {
                let len = r.u16()?;
                r.take(usize::from(len))?;
            }
            offsets.push(u32::try_from(at).map_err(|_| Error::InputTooLarge { len: at })?);
            if tag.is_wide() {
                if index + 1 >= count {
                    return Err(Error::Malformed {
                        at: ClassOffset::saturating_from(at),
                        what: "a Long or Double entry takes the last slot of the constant pool",
                    });
                }
                offsets.push(0);
                index += 2;
            } else {
                index += 1;
            }
        }
        let pool = Self { bytes, offsets };
        pool.check_references()?;
        Ok(pool)
    }

    /// Checks that every reference between entries names an entry of the
    /// kind the format requires.
    fn check_references(&self) -> Result<()> {
        for (i, &off) in self.offsets.iter().enumerate() {
            if off == 0 {
                continue;
            }
            let at = off as usize;
            // Entry bodies and handle kinds were checked by `read`.
            let Some(entry) = self.decode(CpIndex(i as u16)) else {
                return Err(Self::lost(at));
            };
            // The position of the first and second index field.
            let first = at + 1;
            let second = at + 3;
            match entry {
                CpEntry::Utf8(_)
                | CpEntry::Integer(_)
                | CpEntry::Float(_)
                | CpEntry::Long(_)
                | CpEntry::Double(_) => {}
                CpEntry::Class { name: idx }
                | CpEntry::String { string: idx }
                | CpEntry::MethodType { descriptor: idx }
                | CpEntry::Module { name: idx }
                | CpEntry::Package { name: idx } => {
                    self.expect(idx, first, CpTag::Utf8)?;
                }
                CpEntry::Fieldref {
                    class,
                    name_and_type,
                }
                | CpEntry::Methodref {
                    class,
                    name_and_type,
                }
                | CpEntry::InterfaceMethodref {
                    class,
                    name_and_type,
                } => {
                    self.expect(class, first, CpTag::Class)?;
                    self.expect(name_and_type, second, CpTag::NameAndType)?;
                }
                CpEntry::NameAndType { name, descriptor } => {
                    self.expect(name, first, CpTag::Utf8)?;
                    self.expect(descriptor, second, CpTag::Utf8)?;
                }
                CpEntry::MethodHandle { kind, reference } => {
                    let ref_at = at + 2;
                    let found = self.slot(reference, ref_at)?;
                    let ok = match kind {
                        CpHandleKind::GetField
                        | CpHandleKind::GetStatic
                        | CpHandleKind::PutField
                        | CpHandleKind::PutStatic => found == Some(CpTag::Fieldref),
                        CpHandleKind::InvokeVirtual | CpHandleKind::NewInvokeSpecial => {
                            found == Some(CpTag::Methodref)
                        }
                        CpHandleKind::InvokeStatic | CpHandleKind::InvokeSpecial => {
                            matches!(found, Some(CpTag::Methodref | CpTag::InterfaceMethodref))
                        }
                        CpHandleKind::InvokeInterface => found == Some(CpTag::InterfaceMethodref),
                    };
                    if !ok {
                        return Err(Error::CpWrongKind {
                            at: ClassOffset::saturating_from(ref_at),
                            index: reference,
                            expected: handle_target(kind),
                            found,
                        });
                    }
                }
                CpEntry::Dynamic { name_and_type, .. }
                | CpEntry::InvokeDynamic { name_and_type, .. } => {
                    self.expect(name_and_type, second, CpTag::NameAndType)?;
                }
            }
        }
        Ok(())
    }

    /// The tag at `index`, `None` for the unusable slot after a wide entry,
    /// or an error when `index` is 0 or out of range (read at `at`).
    fn slot(&self, index: CpIndex, at: usize) -> Result<Option<CpTag>> {
        match self.offsets.get(index.get()) {
            Some(&off) if index.0 != 0 => {
                if off == 0 {
                    Ok(None)
                } else {
                    Ok(self
                        .bytes
                        .get(off as usize)
                        .and_then(|&t| CpTag::from_u8(t)))
                }
            }
            _ => Err(Error::CpIndexOutOfRange {
                at: ClassOffset::saturating_from(at),
                index,
                count: self.count(),
            }),
        }
    }

    /// Requires `index`, read at `at`, to name an entry tagged `want`.
    pub(crate) fn expect(&self, index: CpIndex, at: usize, want: CpTag) -> Result<()> {
        let found = self.slot(index, at)?;
        if found == Some(want) {
            Ok(())
        } else {
            Err(Error::CpWrongKind {
                at: ClassOffset::saturating_from(at),
                index,
                expected: want.name(),
                found,
            })
        }
    }

    /// The `Utf8` at `index`, read at `at`.
    pub(crate) fn utf8_at(&self, index: CpIndex, at: usize) -> Result<CpUtf8<'a>> {
        self.expect(index, at, CpTag::Utf8)?;
        self.utf8(index).ok_or_else(|| Self::lost(at))
    }

    /// The `Class` at `index`, read at `at`.
    pub(crate) fn class_at(&self, index: CpIndex, at: usize) -> Result<CpClass<'a>> {
        self.expect(index, at, CpTag::Class)?;
        self.class(index).ok_or_else(|| Self::lost(at))
    }

    /// The `Class` at `index`, read at `at`, or `None` for index 0.
    pub(crate) fn optional_class_at(
        &self,
        index: CpIndex,
        at: usize,
    ) -> Result<Option<CpClass<'a>>> {
        if index.0 == 0 {
            Ok(None)
        } else {
            self.class_at(index, at).map(Some)
        }
    }

    /// The `Utf8` at `index`, read at `at`, or `None` for index 0.
    pub(crate) fn optional_utf8_at(&self, index: CpIndex, at: usize) -> Result<Option<CpUtf8<'a>>> {
        if index.0 == 0 {
            Ok(None)
        } else {
            self.utf8_at(index, at).map(Some)
        }
    }

    /// The `NameAndType` at `index`, read at `at`.
    pub(crate) fn name_and_type_at(&self, index: CpIndex, at: usize) -> Result<CpNameAndType<'a>> {
        self.expect(index, at, CpTag::NameAndType)?;
        self.name_and_type(index).ok_or_else(|| Self::lost(at))
    }

    /// The loadable constant at `index`, read at `at`, which must be one of
    /// `allowed`.
    pub(crate) fn value_at(
        &self,
        index: CpIndex,
        at: usize,
        allowed: &[CpTag],
        expected: &'static str,
    ) -> Result<CpValue<'a>> {
        let found = self.slot(index, at)?;
        if !found.is_some_and(|t| allowed.contains(&t)) {
            return Err(Error::CpWrongKind {
                at: ClassOffset::saturating_from(at),
                index,
                expected,
                found,
            });
        }
        if found == Some(CpTag::Utf8) {
            return self
                .utf8(index)
                .map(CpValue::String)
                .ok_or_else(|| Self::lost(at));
        }
        self.value(index).ok_or_else(|| Self::lost(at))
    }

    /// The error for an entry that was checked but no longer decodes, which
    /// cannot happen for a pool built by `read`.
    fn lost(at: usize) -> Error {
        Error::Malformed {
            at: ClassOffset::saturating_from(at),
            what: "constant pool entry does not decode",
        }
    }

    /// `constant_pool_count`: one more than the highest index.
    pub fn count(&self) -> u16 {
        self.offsets.len() as u16
    }

    /// Where the entry at `index` starts (its tag byte), or `None` for index
    /// 0, an index out of range, or the slot after a `Long` or `Double`.
    pub fn offset(&self, index: CpIndex) -> Option<ClassOffset> {
        match self.offsets.get(index.get()) {
            Some(&off) if off != 0 => Some(ClassOffset(off)),
            _ => None,
        }
    }

    /// The tag of the entry at `index`; `None` as for [`offset`](Self::offset).
    pub fn tag(&self, index: CpIndex) -> Option<CpTag> {
        let off = self.offset(index)?;
        self.bytes.get(off.get()).and_then(|&t| CpTag::from_u8(t))
    }

    /// The entry at `index`, or `None` for index 0, an index out of range,
    /// or the slot after a `Long` or `Double`.
    pub fn get(&self, index: CpIndex) -> Option<CpEntry<'a>> {
        self.decode(index)
    }

    /// Every usable entry with its index, in index order.
    pub fn entries(&self) -> CpEntries<'_, 'a> {
        CpEntries {
            pool: self,
            next: 1,
        }
    }

    /// The `Utf8` at `index`.
    pub fn utf8(&self, index: CpIndex) -> Option<CpUtf8<'a>> {
        match self.decode(index)? {
            CpEntry::Utf8(s) => Some(s),
            _ => None,
        }
    }

    /// The `Class` at `index`, with its name.
    pub fn class(&self, index: CpIndex) -> Option<CpClass<'a>> {
        match self.decode(index)? {
            CpEntry::Class { name } => Some(CpClass {
                index,
                name: self.utf8(name)?,
            }),
            _ => None,
        }
    }

    /// The `NameAndType` at `index`, with its name and descriptor.
    pub fn name_and_type(&self, index: CpIndex) -> Option<CpNameAndType<'a>> {
        match self.decode(index)? {
            CpEntry::NameAndType { name, descriptor } => Some(CpNameAndType {
                index,
                name: self.utf8(name)?,
                descriptor: self.utf8(descriptor)?,
            }),
            _ => None,
        }
    }

    /// The numeric or string constant at `index`: an `Integer`, `Float`,
    /// `Long`, `Double`, or a `String` with the `Utf8` it names.
    pub fn value(&self, index: CpIndex) -> Option<CpValue<'a>> {
        Some(match self.decode(index)? {
            CpEntry::Integer(v) => CpValue::Integer(v),
            CpEntry::Float(v) => CpValue::Float(v),
            CpEntry::Long(v) => CpValue::Long(v),
            CpEntry::Double(v) => CpValue::Double(v),
            CpEntry::String { string } => CpValue::String(self.utf8(string)?),
            _ => return None,
        })
    }

    /// Decodes the entry at `index` from its bytes.
    fn decode(&self, index: CpIndex) -> Option<CpEntry<'a>> {
        let off = self.offset(index)?.get();
        let b = self.bytes.get(off..)?;
        let u16_at = |i: usize| -> Option<u16> {
            b.get(i..i + 2)
                .and_then(|s| s.first_chunk::<2>())
                .map(|a| u16::from_be_bytes(*a))
        };
        let idx_at = |i: usize| u16_at(i).map(CpIndex);
        let u32_at = |i: usize| -> Option<u32> {
            b.get(i..i + 4)
                .and_then(|s| s.first_chunk::<4>())
                .map(|a| u32::from_be_bytes(*a))
        };
        let u64_at = |i: usize| -> Option<u64> {
            b.get(i..i + 8)
                .and_then(|s| s.first_chunk::<8>())
                .map(|a| u64::from_be_bytes(*a))
        };
        Some(match CpTag::from_u8(*b.first()?)? {
            CpTag::Utf8 => {
                let len = usize::from(u16_at(1)?);
                let s = b.get(3..3 + len)?;
                CpEntry::Utf8(CpUtf8::new(s, ClassOffset::saturating_from(off + 3), index))
            }
            CpTag::Integer => CpEntry::Integer(u32_at(1)? as i32),
            CpTag::Float => CpEntry::Float(f32::from_bits(u32_at(1)?)),
            CpTag::Long => CpEntry::Long(u64_at(1)? as i64),
            CpTag::Double => CpEntry::Double(f64::from_bits(u64_at(1)?)),
            CpTag::Class => CpEntry::Class { name: idx_at(1)? },
            CpTag::String => CpEntry::String { string: idx_at(1)? },
            CpTag::Fieldref => CpEntry::Fieldref {
                class: idx_at(1)?,
                name_and_type: idx_at(3)?,
            },
            CpTag::Methodref => CpEntry::Methodref {
                class: idx_at(1)?,
                name_and_type: idx_at(3)?,
            },
            CpTag::InterfaceMethodref => CpEntry::InterfaceMethodref {
                class: idx_at(1)?,
                name_and_type: idx_at(3)?,
            },
            CpTag::NameAndType => CpEntry::NameAndType {
                name: idx_at(1)?,
                descriptor: idx_at(3)?,
            },
            CpTag::MethodHandle => CpEntry::MethodHandle {
                kind: CpHandleKind::from_u8(*b.get(1)?)?,
                reference: idx_at(2)?,
            },
            CpTag::MethodType => CpEntry::MethodType {
                descriptor: idx_at(1)?,
            },
            CpTag::Dynamic => CpEntry::Dynamic {
                bootstrap_method: u16_at(1)?,
                name_and_type: idx_at(3)?,
            },
            CpTag::InvokeDynamic => CpEntry::InvokeDynamic {
                bootstrap_method: u16_at(1)?,
                name_and_type: idx_at(3)?,
            },
            CpTag::Module => CpEntry::Module { name: idx_at(1)? },
            CpTag::Package => CpEntry::Package { name: idx_at(1)? },
        })
    }
}

/// What a method handle of `kind` must refer to, for error reports.
const fn handle_target(kind: CpHandleKind) -> &'static str {
    match kind {
        CpHandleKind::GetField
        | CpHandleKind::GetStatic
        | CpHandleKind::PutField
        | CpHandleKind::PutStatic => "Fieldref",
        CpHandleKind::InvokeVirtual | CpHandleKind::NewInvokeSpecial => "Methodref",
        CpHandleKind::InvokeStatic | CpHandleKind::InvokeSpecial => {
            "Methodref or InterfaceMethodref"
        }
        CpHandleKind::InvokeInterface => "InterfaceMethodref",
    }
}

/// The usable entries of a [`ConstantPool`] with their indices; see
/// [`ConstantPool::entries`].
#[derive(Debug, Clone)]
pub struct CpEntries<'p, 'a> {
    pool: &'p ConstantPool<'a>,
    next: usize,
}

impl<'a> Iterator for CpEntries<'_, 'a> {
    type Item = (CpIndex, CpEntry<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        while self.next < self.pool.offsets.len() {
            let index = CpIndex(self.next as u16);
            self.next += 1;
            if let Some(entry) = self.pool.decode(index) {
                return Some((index, entry));
            }
        }
        None
    }
}

impl std::iter::FusedIterator for CpEntries<'_, '_> {}
