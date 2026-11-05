//! The class file structure (JVMS §4.1), its members (§4.5, §4.6) and the
//! attributes this crate decodes (§4.7).

use crate::access::JvmAccess;
use crate::annotations::{
    CfAnnotation, CfElementValue, read_annotations, read_element_value, read_parameter_annotations,
    same_annotation_table, same_parameter_annotations,
};
use crate::bytes::{Reader, bounded_capacity};
use crate::error::{ClassOffset, Error, Result};
use crate::mutf8::CpUtf8;
use crate::pool::{ConstantPool, CpClass, CpIndex, CpNameAndType, CpTag, CpValue};

/// The magic number every class file starts with.
pub const CLASS_MAGIC: u32 = 0xCAFE_BABE;

/// One `attribute_info` structure, decoded or not: its name and the bytes
/// of its content.
///
/// Equality compares the name and the raw content, not the position. The
/// content holds constant pool indices as they are, so attributes of two
/// class files with different pools may differ although they say the same
/// thing; compare the decoded fields of the members instead.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct CfAttribute<'a> {
    /// The attribute name.
    pub name: CpUtf8<'a>,
    /// Where the attribute starts (its `attribute_name_index`).
    pub offset: ClassOffset,
    /// The `attribute_length` bytes of content.
    pub data: &'a [u8],
}

impl PartialEq for CfAttribute<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.data == other.data
    }
}

impl Eq for CfAttribute<'_> {}

/// A field (`field_info`).
///
/// Equality compares the declaration: access, name, descriptor and the
/// decoded attributes, the annotation lists in any order (see
/// [`same_annotations`](crate::same_annotations)). It leaves out `offset`
/// and the raw `attributes`, so the same field read from two class files
/// compares equal even when their pools and layouts differ.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CfField<'a> {
    /// Where the `field_info` starts.
    pub offset: ClassOffset,
    /// `access_flags`.
    pub access: JvmAccess,
    /// The field name.
    pub name: CpUtf8<'a>,
    /// The field descriptor.
    pub descriptor: CpUtf8<'a>,
    /// The `Signature` attribute: a generic field signature.
    pub signature: Option<CpUtf8<'a>>,
    /// The `ConstantValue` attribute.
    pub constant_value: Option<CfConstant<'a>>,
    /// The `RuntimeVisibleAnnotations` attribute.
    pub visible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// The `RuntimeInvisibleAnnotations` attribute.
    pub invisible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// Every attribute, decoded or not, in file order.
    pub attributes: Vec<CfAttribute<'a>>,
}

impl PartialEq for CfField<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Every field is named so that a new one has to be placed here.
        let Self {
            offset: _,
            access,
            name,
            descriptor,
            signature,
            constant_value,
            visible_annotations,
            invisible_annotations,
            attributes: _,
        } = self;
        *access == other.access
            && *name == other.name
            && *descriptor == other.descriptor
            && *signature == other.signature
            && *constant_value == other.constant_value
            && same_annotation_table(
                visible_annotations.as_deref(),
                other.visible_annotations.as_deref(),
            )
            && same_annotation_table(
                invisible_annotations.as_deref(),
                other.invisible_annotations.as_deref(),
            )
    }
}

impl Eq for CfField<'_> {}

/// The value of a `ConstantValue` attribute and the entry that holds it.
///
/// Equality compares the value only.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct CfConstant<'a> {
    /// `constantvalue_index`: an `Integer`, `Float`, `Long`, `Double` or
    /// `String` entry.
    pub index: CpIndex,
    /// The value; for a `String` entry, the `Utf8` it names.
    pub value: CpValue<'a>,
}

impl PartialEq for CfConstant<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Eq for CfConstant<'_> {}

/// A method (`method_info`).
///
/// Equality compares the declaration: access, name, descriptor and the
/// decoded attributes. `Exceptions`, `MethodParameters` and the parameter
/// lists of parameter annotations compare in order; each annotation list
/// compares in any order (see [`same_annotations`](crate::same_annotations)).
/// It leaves out `offset` and the raw `attributes` (`Code` among them), so
/// the same method read from an original and a recompiled class file
/// compares equal.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CfMethod<'a> {
    /// Where the `method_info` starts.
    pub offset: ClassOffset,
    /// `access_flags`.
    pub access: JvmAccess,
    /// The method name.
    pub name: CpUtf8<'a>,
    /// The method descriptor.
    pub descriptor: CpUtf8<'a>,
    /// The `Signature` attribute: a generic method signature.
    pub signature: Option<CpUtf8<'a>>,
    /// The `Exceptions` attribute: the declared checked exceptions.
    pub exceptions: Option<Vec<CpClass<'a>>>,
    /// The `MethodParameters` attribute.
    pub parameters: Option<Vec<CfMethodParameter<'a>>>,
    /// The `AnnotationDefault` attribute.
    pub annotation_default: Option<CfElementValue<'a>>,
    /// The `RuntimeVisibleAnnotations` attribute.
    pub visible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// The `RuntimeInvisibleAnnotations` attribute.
    pub invisible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// The `RuntimeVisibleParameterAnnotations` attribute: one list per
    /// parameter it covers.
    pub visible_parameter_annotations: Option<Vec<Vec<CfAnnotation<'a>>>>,
    /// The `RuntimeInvisibleParameterAnnotations` attribute.
    pub invisible_parameter_annotations: Option<Vec<Vec<CfAnnotation<'a>>>>,
    /// Every attribute, decoded or not (`Code` included), in file order.
    pub attributes: Vec<CfAttribute<'a>>,
}

impl PartialEq for CfMethod<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Every field is named so that a new one has to be placed here.
        let Self {
            offset: _,
            access,
            name,
            descriptor,
            signature,
            exceptions,
            parameters,
            annotation_default,
            visible_annotations,
            invisible_annotations,
            visible_parameter_annotations,
            invisible_parameter_annotations,
            attributes: _,
        } = self;
        *access == other.access
            && *name == other.name
            && *descriptor == other.descriptor
            && *signature == other.signature
            && *exceptions == other.exceptions
            && *parameters == other.parameters
            && *annotation_default == other.annotation_default
            && same_annotation_table(
                visible_annotations.as_deref(),
                other.visible_annotations.as_deref(),
            )
            && same_annotation_table(
                invisible_annotations.as_deref(),
                other.invisible_annotations.as_deref(),
            )
            && same_parameter_annotations(
                visible_parameter_annotations.as_deref(),
                other.visible_parameter_annotations.as_deref(),
            )
            && same_parameter_annotations(
                invisible_parameter_annotations.as_deref(),
                other.invisible_parameter_annotations.as_deref(),
            )
    }
}

impl Eq for CfMethod<'_> {}

/// One entry of a `MethodParameters` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CfMethodParameter<'a> {
    /// The parameter name, `None` for a formal parameter without one.
    pub name: Option<CpUtf8<'a>>,
    /// `access_flags`: `FINAL`, `SYNTHETIC`, `MANDATED`.
    pub access: JvmAccess,
}

/// One entry of an `InnerClasses` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CfInnerClass<'a> {
    /// `inner_class_info_index`: the nested class.
    pub inner_class: CpClass<'a>,
    /// `outer_class_info_index`: the class it is a member of, `None` for a
    /// top-level, local or anonymous class.
    pub outer_class: Option<CpClass<'a>>,
    /// `inner_name_index`: the simple name, `None` for an anonymous class.
    pub inner_name: Option<CpUtf8<'a>>,
    /// `inner_class_access_flags`: the flags of the source declaration.
    pub access: JvmAccess,
}

/// The `EnclosingMethod` attribute of a local or anonymous class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CfEnclosingMethod<'a> {
    /// `class_index`: the innermost enclosing class.
    pub class: CpClass<'a>,
    /// `method_index`: the enclosing method or constructor, `None` when the
    /// class is not immediately enclosed by one (an initializer).
    pub method: Option<CpNameAndType<'a>>,
}

/// One component of a `Record` attribute.
///
/// Equality compares the declaration: name, descriptor and the decoded
/// attributes, the annotation lists in any order (see
/// [`same_annotations`](crate::same_annotations)). It leaves out the raw
/// `attributes`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CfRecordComponent<'a> {
    /// The component name.
    pub name: CpUtf8<'a>,
    /// The field descriptor.
    pub descriptor: CpUtf8<'a>,
    /// The `Signature` attribute.
    pub signature: Option<CpUtf8<'a>>,
    /// The `RuntimeVisibleAnnotations` attribute.
    pub visible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// The `RuntimeInvisibleAnnotations` attribute.
    pub invisible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// Every attribute, decoded or not, in file order.
    pub attributes: Vec<CfAttribute<'a>>,
}

impl PartialEq for CfRecordComponent<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Every field is named so that a new one has to be placed here.
        let Self {
            name,
            descriptor,
            signature,
            visible_annotations,
            invisible_annotations,
            attributes: _,
        } = self;
        *name == other.name
            && *descriptor == other.descriptor
            && *signature == other.signature
            && same_annotation_table(
                visible_annotations.as_deref(),
                other.visible_annotations.as_deref(),
            )
            && same_annotation_table(
                invisible_annotations.as_deref(),
                other.invisible_annotations.as_deref(),
            )
    }
}

impl Eq for CfRecordComponent<'_> {}

/// The declarations of one class file, read from its bytes.
///
/// [`ClassFile::parse`] reads and checks the whole structure: the constant
/// pool and every reference into it, the members, and the attributes this
/// crate decodes; every other attribute (`Code` included) is checked to lie
/// within the file and kept as raw bytes. Strings borrow the input.
#[derive(Debug, Clone)]
pub struct ClassFile<'a> {
    bytes: &'a [u8],
    minor_version: u16,
    major_version: u16,
    pool: ConstantPool<'a>,
    access: JvmAccess,
    this_class: CpClass<'a>,
    super_class: Option<CpClass<'a>>,
    interfaces: Vec<CpClass<'a>>,
    fields: Vec<CfField<'a>>,
    methods: Vec<CfMethod<'a>>,
    attributes: Vec<CfAttribute<'a>>,
    signature: Option<CpUtf8<'a>>,
    inner_classes: Option<Vec<CfInnerClass<'a>>>,
    enclosing_method: Option<CfEnclosingMethod<'a>>,
    nest_host: Option<CpClass<'a>>,
    nest_members: Option<Vec<CpClass<'a>>>,
    record: Option<Vec<CfRecordComponent<'a>>>,
    permitted_subclasses: Option<Vec<CpClass<'a>>>,
    visible_annotations: Option<Vec<CfAnnotation<'a>>>,
    invisible_annotations: Option<Vec<CfAnnotation<'a>>>,
    /// The `Utf8` entries other than this class's own name entry that
    /// `InnerClasses` names a class by and that hold the same bytes, sorted
    /// (see [`name_copies`]).
    this_name_copies: Vec<CpIndex>,
}

/// The `Utf8` entries other than `name`'s own that the `inner` entries
/// name an inner or outer class by and that hold the same bytes as `name`,
/// sorted and without repeats.
///
/// A pool may hold one string in several entries, so names compare by
/// bytes; this compares each distinct entry once, which keeps
/// [`ClassFile::own_inner_class`] and [`ClassFile::member_classes`] linear
/// in the number of entries rather than entries times name length.
fn name_copies(name: CpUtf8<'_>, inner: &[CfInnerClass<'_>]) -> Vec<CpIndex> {
    let mut candidates: Vec<CpUtf8<'_>> = inner
        .iter()
        .flat_map(|e| [Some(e.inner_class.name), e.outer_class.map(|c| c.name)])
        .flatten()
        .filter(|n| n.index() != name.index() && n.len() == name.len())
        .collect();
    candidates.sort_unstable_by_key(CpUtf8::index);
    candidates.dedup_by_key(|n| n.index());
    candidates
        .into_iter()
        .filter(|n| *n == name)
        .map(|n| n.index())
        .collect()
}

/// The attributes this crate decodes, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    ConstantValue,
    Signature,
    Exceptions,
    MethodParameters,
    AnnotationDefault,
    VisibleAnnotations,
    InvisibleAnnotations,
    VisibleParameterAnnotations,
    InvisibleParameterAnnotations,
    InnerClasses,
    EnclosingMethod,
    NestHost,
    NestMembers,
    Record,
    PermittedSubclasses,
}

impl Known {
    const ALL: [Self; 15] = [
        Self::ConstantValue,
        Self::Signature,
        Self::Exceptions,
        Self::MethodParameters,
        Self::AnnotationDefault,
        Self::VisibleAnnotations,
        Self::InvisibleAnnotations,
        Self::VisibleParameterAnnotations,
        Self::InvisibleParameterAnnotations,
        Self::InnerClasses,
        Self::EnclosingMethod,
        Self::NestHost,
        Self::NestMembers,
        Self::Record,
        Self::PermittedSubclasses,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::ConstantValue => "ConstantValue",
            Self::Signature => "Signature",
            Self::Exceptions => "Exceptions",
            Self::MethodParameters => "MethodParameters",
            Self::AnnotationDefault => "AnnotationDefault",
            Self::VisibleAnnotations => "RuntimeVisibleAnnotations",
            Self::InvisibleAnnotations => "RuntimeInvisibleAnnotations",
            Self::VisibleParameterAnnotations => "RuntimeVisibleParameterAnnotations",
            Self::InvisibleParameterAnnotations => "RuntimeInvisibleParameterAnnotations",
            Self::InnerClasses => "InnerClasses",
            Self::EnclosingMethod => "EnclosingMethod",
            Self::NestHost => "NestHost",
            Self::NestMembers => "NestMembers",
            Self::Record => "Record",
            Self::PermittedSubclasses => "PermittedSubclasses",
        }
    }

    fn of(name: &[u8]) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name().as_bytes() == name)
    }
}

/// Where an attribute table belongs, which decides the attributes decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Location {
    Class,
    Field,
    Method,
    RecordComponent,
}

impl Location {
    /// Whether `known` is decoded at this location; any other attribute is
    /// kept raw, as JVMS §4.7 says attributes in the wrong place are
    /// ignored.
    const fn decodes(self, known: Known) -> bool {
        match known {
            Known::Signature | Known::VisibleAnnotations | Known::InvisibleAnnotations => true,
            Known::ConstantValue => matches!(self, Self::Field),
            Known::Exceptions
            | Known::MethodParameters
            | Known::AnnotationDefault
            | Known::VisibleParameterAnnotations
            | Known::InvisibleParameterAnnotations => matches!(self, Self::Method),
            Known::InnerClasses
            | Known::EnclosingMethod
            | Known::NestHost
            | Known::NestMembers
            | Known::Record
            | Known::PermittedSubclasses => matches!(self, Self::Class),
        }
    }
}

/// The decoded attributes of one table, filled as they are read.
#[derive(Debug, Default)]
struct Decoded<'a> {
    constant_value: Option<CfConstant<'a>>,
    signature: Option<CpUtf8<'a>>,
    exceptions: Option<Vec<CpClass<'a>>>,
    parameters: Option<Vec<CfMethodParameter<'a>>>,
    annotation_default: Option<CfElementValue<'a>>,
    visible_annotations: Option<Vec<CfAnnotation<'a>>>,
    invisible_annotations: Option<Vec<CfAnnotation<'a>>>,
    visible_parameter_annotations: Option<Vec<Vec<CfAnnotation<'a>>>>,
    invisible_parameter_annotations: Option<Vec<Vec<CfAnnotation<'a>>>>,
    inner_classes: Option<Vec<CfInnerClass<'a>>>,
    enclosing_method: Option<CfEnclosingMethod<'a>>,
    nest_host: Option<CpClass<'a>>,
    nest_members: Option<Vec<CpClass<'a>>>,
    record: Option<Vec<CfRecordComponent<'a>>>,
    permitted_subclasses: Option<Vec<CpClass<'a>>>,
}

/// The smallest `attribute_info`: a name index and a four-byte length.
const MIN_ATTRIBUTE: usize = 6;
/// The smallest `field_info` or `method_info`.
const MIN_MEMBER: usize = 8;

/// Stores `value` in `slot`, unless an attribute of the same name was
/// already stored there.
fn put<T>(slot: &mut Option<T>, value: T, known: Known, at: usize) -> Result<()> {
    if slot.is_some() {
        return Err(Error::DuplicateAttribute {
            name: known.name(),
            at: ClassOffset::saturating_from(at),
        });
    }
    *slot = Some(value);
    Ok(())
}

/// Reads `count` two-byte `Class` indices.
fn read_classes<'a>(r: &mut Reader<'a>, pool: &ConstantPool<'a>) -> Result<Vec<CpClass<'a>>> {
    let count = usize::from(r.u16()?);
    let mut out = Vec::with_capacity(bounded_capacity(count, r.remaining(), 2));
    for _ in 0..count {
        let at = r.pos();
        out.push(pool.class_at(CpIndex(r.u16()?), at)?);
    }
    Ok(out)
}

/// Reads `attributes_count` and an attribute table, decoding the
/// attributes `location` knows.
fn read_attributes<'a>(
    r: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
    location: Location,
) -> Result<(Vec<CfAttribute<'a>>, Decoded<'a>)> {
    let count = usize::from(r.u16()?);
    let mut raw = Vec::with_capacity(bounded_capacity(count, r.remaining(), MIN_ATTRIBUTE));
    let mut d = Decoded::default();
    for _ in 0..count {
        let at = r.pos();
        let name = pool.utf8_at(CpIndex(r.u16()?), at)?;
        let len = r.u32()?;
        let len = usize::try_from(len).map_err(|_| Error::Truncated {
            at: ClassOffset::saturating_from(r.pos()),
            need: usize::MAX,
        })?;
        let start = r.pos();
        let data = r.take(len)?;
        raw.push(CfAttribute {
            name,
            offset: ClassOffset::saturating_from(at),
            data,
        });
        let Some(known) = Known::of(name.as_bytes()) else {
            continue;
        };
        if !location.decodes(known) {
            continue;
        }
        let mut a = Reader::attribute(r.file(), start, start + len, known.name());
        decode(&mut a, pool, known, at, &mut d)?;
        a.finish()?;
    }
    Ok((raw, d))
}

/// Decodes the content of one known attribute that starts at `at` into
/// `d`.
fn decode<'a>(
    a: &mut Reader<'a>,
    pool: &ConstantPool<'a>,
    known: Known,
    at: usize,
    d: &mut Decoded<'a>,
) -> Result<()> {
    match known {
        Known::ConstantValue => {
            let index_at = a.pos();
            let index = CpIndex(a.u16()?);
            let value = pool.value_at(
                index,
                index_at,
                &[
                    CpTag::Integer,
                    CpTag::Float,
                    CpTag::Long,
                    CpTag::Double,
                    CpTag::String,
                ],
                "Integer, Float, Long, Double or String",
            )?;
            put(
                &mut d.constant_value,
                CfConstant { index, value },
                known,
                at,
            )
        }
        Known::Signature => {
            let index_at = a.pos();
            let s = pool.utf8_at(CpIndex(a.u16()?), index_at)?;
            put(&mut d.signature, s, known, at)
        }
        Known::Exceptions => {
            let v = read_classes(a, pool)?;
            put(&mut d.exceptions, v, known, at)
        }
        Known::MethodParameters => {
            let count = usize::from(a.u8()?);
            let mut v = Vec::with_capacity(bounded_capacity(count, a.remaining(), 4));
            for _ in 0..count {
                let name_at = a.pos();
                let name = pool.optional_utf8_at(CpIndex(a.u16()?), name_at)?;
                let access = JvmAccess(a.u16()?);
                v.push(CfMethodParameter { name, access });
            }
            put(&mut d.parameters, v, known, at)
        }
        Known::AnnotationDefault => {
            let v = read_element_value(a, pool)?;
            put(&mut d.annotation_default, v, known, at)
        }
        Known::VisibleAnnotations => {
            let v = read_annotations(a, pool)?;
            put(&mut d.visible_annotations, v, known, at)
        }
        Known::InvisibleAnnotations => {
            let v = read_annotations(a, pool)?;
            put(&mut d.invisible_annotations, v, known, at)
        }
        Known::VisibleParameterAnnotations => {
            let v = read_parameter_annotations(a, pool)?;
            put(&mut d.visible_parameter_annotations, v, known, at)
        }
        Known::InvisibleParameterAnnotations => {
            let v = read_parameter_annotations(a, pool)?;
            put(&mut d.invisible_parameter_annotations, v, known, at)
        }
        Known::InnerClasses => {
            let count = usize::from(a.u16()?);
            let mut v = Vec::with_capacity(bounded_capacity(count, a.remaining(), 8));
            for _ in 0..count {
                let inner_at = a.pos();
                let inner_class = pool.class_at(CpIndex(a.u16()?), inner_at)?;
                let outer_at = a.pos();
                let outer_class = pool.optional_class_at(CpIndex(a.u16()?), outer_at)?;
                let name_at = a.pos();
                let inner_name = pool.optional_utf8_at(CpIndex(a.u16()?), name_at)?;
                let access = JvmAccess(a.u16()?);
                v.push(CfInnerClass {
                    inner_class,
                    outer_class,
                    inner_name,
                    access,
                });
            }
            put(&mut d.inner_classes, v, known, at)
        }
        Known::EnclosingMethod => {
            let class_at = a.pos();
            let class = pool.class_at(CpIndex(a.u16()?), class_at)?;
            let method_at = a.pos();
            let index = CpIndex(a.u16()?);
            let method = if index.0 == 0 {
                None
            } else {
                Some(pool.name_and_type_at(index, method_at)?)
            };
            put(
                &mut d.enclosing_method,
                CfEnclosingMethod { class, method },
                known,
                at,
            )
        }
        Known::NestHost => {
            let host_at = a.pos();
            let host = pool.class_at(CpIndex(a.u16()?), host_at)?;
            put(&mut d.nest_host, host, known, at)
        }
        Known::NestMembers => {
            let v = read_classes(a, pool)?;
            put(&mut d.nest_members, v, known, at)
        }
        Known::PermittedSubclasses => {
            let v = read_classes(a, pool)?;
            put(&mut d.permitted_subclasses, v, known, at)
        }
        Known::Record => {
            let count = usize::from(a.u16()?);
            let mut v = Vec::with_capacity(bounded_capacity(count, a.remaining(), 6));
            for _ in 0..count {
                let name_at = a.pos();
                let name = pool.utf8_at(CpIndex(a.u16()?), name_at)?;
                let desc_at = a.pos();
                let descriptor = pool.utf8_at(CpIndex(a.u16()?), desc_at)?;
                let (attributes, cd) = read_attributes(a, pool, Location::RecordComponent)?;
                v.push(CfRecordComponent {
                    name,
                    descriptor,
                    signature: cd.signature,
                    visible_annotations: cd.visible_annotations,
                    invisible_annotations: cd.invisible_annotations,
                    attributes,
                });
            }
            put(&mut d.record, v, known, at)
        }
    }
}

/// Reads `fields_count` and the fields.
fn read_fields<'a>(r: &mut Reader<'a>, pool: &ConstantPool<'a>) -> Result<Vec<CfField<'a>>> {
    let count = usize::from(r.u16()?);
    let mut out = Vec::with_capacity(bounded_capacity(count, r.remaining(), MIN_MEMBER));
    for _ in 0..count {
        let at = r.pos();
        let access = JvmAccess(r.u16()?);
        let name_at = r.pos();
        let name = pool.utf8_at(CpIndex(r.u16()?), name_at)?;
        let desc_at = r.pos();
        let descriptor = pool.utf8_at(CpIndex(r.u16()?), desc_at)?;
        let (attributes, d) = read_attributes(r, pool, Location::Field)?;
        out.push(CfField {
            offset: ClassOffset::saturating_from(at),
            access,
            name,
            descriptor,
            signature: d.signature,
            constant_value: d.constant_value,
            visible_annotations: d.visible_annotations,
            invisible_annotations: d.invisible_annotations,
            attributes,
        });
    }
    Ok(out)
}

/// Reads `methods_count` and the methods.
fn read_methods<'a>(r: &mut Reader<'a>, pool: &ConstantPool<'a>) -> Result<Vec<CfMethod<'a>>> {
    let count = usize::from(r.u16()?);
    let mut out = Vec::with_capacity(bounded_capacity(count, r.remaining(), MIN_MEMBER));
    for _ in 0..count {
        let at = r.pos();
        let access = JvmAccess(r.u16()?);
        let name_at = r.pos();
        let name = pool.utf8_at(CpIndex(r.u16()?), name_at)?;
        let desc_at = r.pos();
        let descriptor = pool.utf8_at(CpIndex(r.u16()?), desc_at)?;
        let (attributes, d) = read_attributes(r, pool, Location::Method)?;
        out.push(CfMethod {
            offset: ClassOffset::saturating_from(at),
            access,
            name,
            descriptor,
            signature: d.signature,
            exceptions: d.exceptions,
            parameters: d.parameters,
            annotation_default: d.annotation_default,
            visible_annotations: d.visible_annotations,
            invisible_annotations: d.invisible_annotations,
            visible_parameter_annotations: d.visible_parameter_annotations,
            invisible_parameter_annotations: d.invisible_parameter_annotations,
            attributes,
        });
    }
    Ok(out)
}

impl<'a> ClassFile<'a> {
    /// Reads the class file in `bytes`.
    ///
    /// The whole input must be one class file: bytes after its last
    /// attribute are [`Error::TrailingBytes`]. No version is refused; the
    /// structure read here is the same in every version.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        if u32::try_from(bytes.len()).is_err() {
            return Err(Error::InputTooLarge { len: bytes.len() });
        }
        let mut r = Reader::new(bytes);
        let magic = r.u32()?;
        if magic != CLASS_MAGIC {
            return Err(Error::BadMagic { found: magic });
        }
        let minor_version = r.u16()?;
        let major_version = r.u16()?;
        let pool = ConstantPool::read(&mut r)?;
        let access = JvmAccess(r.u16()?);
        let this_at = r.pos();
        let this_class = pool.class_at(CpIndex(r.u16()?), this_at)?;
        let super_at = r.pos();
        let super_class = pool.optional_class_at(CpIndex(r.u16()?), super_at)?;
        let interfaces = read_classes(&mut r, &pool)?;
        let fields = read_fields(&mut r, &pool)?;
        let methods = read_methods(&mut r, &pool)?;
        let (attributes, d) = read_attributes(&mut r, &pool, Location::Class)?;
        r.finish()?;
        let this_name_copies = d
            .inner_classes
            .as_deref()
            .map(|inner| name_copies(this_class.name, inner))
            .unwrap_or_default();
        Ok(Self {
            bytes,
            minor_version,
            major_version,
            pool,
            access,
            this_class,
            super_class,
            interfaces,
            fields,
            methods,
            attributes,
            signature: d.signature,
            inner_classes: d.inner_classes,
            enclosing_method: d.enclosing_method,
            nest_host: d.nest_host,
            nest_members: d.nest_members,
            record: d.record,
            permitted_subclasses: d.permitted_subclasses,
            visible_annotations: d.visible_annotations,
            invisible_annotations: d.invisible_annotations,
            this_name_copies,
        })
    }

    /// Whether `name`, a string of this class file's pool, is the name of
    /// this class: the same entry, or another entry with the same bytes.
    fn is_this_name(&self, name: CpUtf8<'_>) -> bool {
        name.index() == self.this_class.name.index()
            || self.this_name_copies.binary_search(&name.index()).is_ok()
    }

    /// The bytes the class file was read from.
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// `minor_version`.
    pub const fn minor_version(&self) -> u16 {
        self.minor_version
    }

    /// `major_version` (52 is Java 8, 61 is Java 17).
    pub const fn major_version(&self) -> u16 {
        self.major_version
    }

    /// The constant pool.
    pub const fn pool(&self) -> &ConstantPool<'a> {
        &self.pool
    }

    /// `access_flags` of the class.
    pub const fn access(&self) -> JvmAccess {
        self.access
    }

    /// `this_class`.
    pub const fn this_class(&self) -> CpClass<'a> {
        self.this_class
    }

    /// The binary name of the class in internal form (`java/util/Map$Entry`).
    pub const fn name(&self) -> CpUtf8<'a> {
        self.this_class.name
    }

    /// `super_class`; `None` for `java/lang/Object` and `module-info`.
    pub const fn super_class(&self) -> Option<CpClass<'a>> {
        self.super_class
    }

    /// The direct superinterfaces, in declaration order.
    pub fn interfaces(&self) -> &[CpClass<'a>] {
        &self.interfaces
    }

    /// The fields, in file order.
    pub fn fields(&self) -> &[CfField<'a>] {
        &self.fields
    }

    /// The methods, in file order.
    pub fn methods(&self) -> &[CfMethod<'a>] {
        &self.methods
    }

    /// Every attribute of the class, decoded or not, in file order.
    pub fn attributes(&self) -> &[CfAttribute<'a>] {
        &self.attributes
    }

    /// The first class attribute called `name`.
    pub fn attribute(&self, name: &str) -> Option<&CfAttribute<'a>> {
        find(&self.attributes, name)
    }

    /// The `Signature` attribute: the generic class signature.
    pub const fn signature(&self) -> Option<CpUtf8<'a>> {
        self.signature
    }

    /// The `InnerClasses` attribute.
    pub fn inner_classes(&self) -> Option<&[CfInnerClass<'a>]> {
        self.inner_classes.as_deref()
    }

    /// The `InnerClasses` entry that describes this class itself, which
    /// holds its source access flags and simple name when it is nested.
    pub fn own_inner_class(&self) -> Option<&CfInnerClass<'a>> {
        self.inner_classes()?
            .iter()
            .find(|e| self.is_this_name(e.inner_class.name))
    }

    /// The `InnerClasses` entries of the member classes of this class: those
    /// whose outer class is this class.
    pub fn member_classes(&self) -> impl Iterator<Item = &CfInnerClass<'a>> {
        self.inner_classes()
            .unwrap_or_default()
            .iter()
            .filter(|e| e.outer_class.is_some_and(|o| self.is_this_name(o.name)))
    }

    /// The `EnclosingMethod` attribute.
    pub const fn enclosing_method(&self) -> Option<&CfEnclosingMethod<'a>> {
        self.enclosing_method.as_ref()
    }

    /// The `NestHost` attribute.
    pub const fn nest_host(&self) -> Option<CpClass<'a>> {
        self.nest_host
    }

    /// The `NestMembers` attribute.
    pub fn nest_members(&self) -> Option<&[CpClass<'a>]> {
        self.nest_members.as_deref()
    }

    /// The components of the `Record` attribute.
    pub fn record(&self) -> Option<&[CfRecordComponent<'a>]> {
        self.record.as_deref()
    }

    /// The `PermittedSubclasses` attribute.
    pub fn permitted_subclasses(&self) -> Option<&[CpClass<'a>]> {
        self.permitted_subclasses.as_deref()
    }

    /// The `RuntimeVisibleAnnotations` attribute of the class.
    pub fn visible_annotations(&self) -> Option<&[CfAnnotation<'a>]> {
        self.visible_annotations.as_deref()
    }

    /// The `RuntimeInvisibleAnnotations` attribute of the class.
    pub fn invisible_annotations(&self) -> Option<&[CfAnnotation<'a>]> {
        self.invisible_annotations.as_deref()
    }
}

impl<'a> CfField<'a> {
    /// The first attribute of the field called `name`.
    pub fn attribute(&self, name: &str) -> Option<&CfAttribute<'a>> {
        find(&self.attributes, name)
    }
}

impl<'a> CfMethod<'a> {
    /// The first attribute of the method called `name` (`"Code"`, for
    /// instance).
    pub fn attribute(&self, name: &str) -> Option<&CfAttribute<'a>> {
        find(&self.attributes, name)
    }
}

impl<'a> CfRecordComponent<'a> {
    /// The first attribute of the component called `name`.
    pub fn attribute(&self, name: &str) -> Option<&CfAttribute<'a>> {
        find(&self.attributes, name)
    }
}

fn find<'t, 'a>(attributes: &'t [CfAttribute<'a>], name: &str) -> Option<&'t CfAttribute<'a>> {
    attributes
        .iter()
        .find(|a| a.name.as_bytes() == name.as_bytes())
}
