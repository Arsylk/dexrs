//! `annotations_directory_item`, `annotation_set_item`,
//! `annotation_set_ref_list` and `annotation_item`.
//!
//! A class's annotations hang off its `annotations_off`: the directory names
//! the class annotation set and, per annotated field, method and method
//! parameter list, the set or list of sets that applies. A set is a sorted
//! list of offsets of annotation items; an item is a visibility byte and an
//! [`EncodedAnnotation`]. Everything here is a lazy view that decodes on
//! access; [`Dex::verify`](crate::Dex::verify) applies the ordering and
//! index rules of the format.

use std::fmt;

use crate::Dex;
use crate::bytes::{array, off, read_u8, read_u32, slice};
use crate::encoded::EncodedAnnotation;
use crate::error::{Error, Result};
use crate::ids::{ClassDefItem, FieldIdx, MethodIdx, Offset};

/// Type descriptors of the system annotations the Dalvik runtime and the
/// Java reflection layer define.
pub mod system {
    /// Generic signature of a class, field or method.
    pub const SIGNATURE: &str = "Ldalvik/annotation/Signature;";
    /// The class enclosing a non-member class.
    pub const ENCLOSING_CLASS: &str = "Ldalvik/annotation/EnclosingClass;";
    /// The method enclosing a local or anonymous class.
    pub const ENCLOSING_METHOD: &str = "Ldalvik/annotation/EnclosingMethod;";
    /// Name and access flags of an inner class.
    pub const INNER_CLASS: &str = "Ldalvik/annotation/InnerClass;";
    /// The member classes of a class.
    pub const MEMBER_CLASSES: &str = "Ldalvik/annotation/MemberClasses;";
    /// The checked exceptions a method declares.
    pub const THROWS: &str = "Ldalvik/annotation/Throws;";
    /// The default values of an annotation interface's elements.
    pub const ANNOTATION_DEFAULT: &str = "Ldalvik/annotation/AnnotationDefault;";
    /// Names and access flags of a method's parameters.
    pub const METHOD_PARAMETERS: &str = "Ldalvik/annotation/MethodParameters;";
    /// The `SourceDebugExtension` attribute of a class.
    pub const SOURCE_DEBUG_EXTENSION: &str = "Ldalvik/annotation/SourceDebugExtension;";
    /// The nest host of a class.
    pub const NEST_HOST: &str = "Ldalvik/annotation/NestHost;";
    /// The nest members of a class.
    pub const NEST_MEMBERS: &str = "Ldalvik/annotation/NestMembers;";
    /// The permitted subclasses of a sealed class.
    pub const PERMITTED_SUBCLASSES: &str = "Ldalvik/annotation/PermittedSubclasses;";
    /// The record components of a record class.
    pub const RECORD: &str = "Ldalvik/annotation/Record;";

    /// Every descriptor above.
    pub const ALL: [&str; 13] = [
        SIGNATURE,
        ENCLOSING_CLASS,
        ENCLOSING_METHOD,
        INNER_CLASS,
        MEMBER_CLASSES,
        THROWS,
        ANNOTATION_DEFAULT,
        METHOD_PARAMETERS,
        SOURCE_DEBUG_EXTENSION,
        NEST_HOST,
        NEST_MEMBERS,
        PERMITTED_SUBCLASSES,
        RECORD,
    ];

    /// Whether a descriptor names a system annotation (one in the
    /// `dalvik.annotation` package).
    #[must_use]
    pub fn is_system(descriptor: &[u8]) -> bool {
        descriptor.starts_with(b"Ldalvik/annotation/")
    }
}

fn malformed(at: Offset, what: &'static str) -> Error {
    Error::Malformed { at, what }
}

/// Size of the fixed part of an `annotations_directory_item`.
pub const DIRECTORY_HEADER_SIZE: usize = 16;
/// Size of one field, method or parameter entry of a directory.
pub const DIRECTORY_ENTRY_SIZE: usize = 8;

/// The `visibility` of an `annotation_item`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Visibility {
    /// `VISIBILITY_BUILD` (0x00): meant for build tools only.
    Build,
    /// `VISIBILITY_RUNTIME` (0x01): visible through reflection.
    Runtime,
    /// `VISIBILITY_SYSTEM` (0x02): visible to the runtime only.
    System,
}

impl Visibility {
    /// Decodes the visibility byte, or `None` for an undefined value.
    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0x00 => Some(Self::Build),
            0x01 => Some(Self::Runtime),
            0x02 => Some(Self::System),
            _ => None,
        }
    }

    /// The visibility byte.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Build => 0x00,
            Self::Runtime => 0x01,
            Self::System => 0x02,
        }
    }

    /// The smali keyword.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Runtime => "runtime",
            Self::System => "system",
        }
    }
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// An `annotation_item`: a visibility and an encoded annotation.
#[derive(Clone, Copy, PartialEq)]
pub struct Annotation<'a> {
    /// Who the annotation is meant for.
    pub visibility: Visibility,
    /// The annotation itself.
    pub annotation: EncodedAnnotation<'a>,
    at: Offset,
}

impl<'a> Annotation<'a> {
    /// Parses the item at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let code = read_u8(file, at.as_usize())?;
        let visibility = Visibility::from_code(code)
            .ok_or_else(|| malformed(at, "bad annotation visibility"))?;
        let annotation = EncodedAnnotation::parse(file, off(at.as_usize() + 1))?;
        Ok(Self {
            visibility,
            annotation,
            at,
        })
    }

    /// Where the item starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }
}

impl fmt::Debug for Annotation<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Annotation")
            .field("at", &self.at)
            .field("visibility", &self.visibility)
            .field("type_idx", &self.annotation.type_idx)
            .field("elements", &self.annotation.len())
            .finish()
    }
}

/// An `annotation_set_item`: the offsets of the annotations of one thing.
///
/// In a well-formed file the items are sorted by type index, so a set holds
/// each annotation type at most once.
#[derive(Clone, Copy)]
pub struct AnnotationSet<'a> {
    file: &'a [u8],
    at: Offset,
    entries: &'a [u8],
}

impl<'a> AnnotationSet<'a> {
    /// Parses the set at `at` in `file`: its `size` and that many offsets.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let size = read_u32(file, at.as_usize())?;
        let len = (size as usize)
            .checked_mul(4)
            .ok_or_else(|| malformed(at, "annotation_set_item size overflows"))?;
        let entries = slice(file, at.as_usize() + 4, len)?;
        Ok(Self { file, at, entries })
    }

    /// A set with no annotations.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            file: &[],
            at: Offset(0),
            entries: &[],
        }
    }

    /// Where the set starts, or zero for [`empty`](Self::empty).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Number of annotations.
    #[must_use]
    pub fn len(&self) -> u32 {
        u32::try_from(self.entries.len() / 4).unwrap_or(u32::MAX)
    }

    /// Whether the set has no annotations.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The offset of annotation `i`, or `None` past the end.
    #[must_use]
    pub fn entry(&self, i: u32) -> Option<Offset> {
        let start = (i as usize).checked_mul(4)?;
        self.entries
            .get(start..)?
            .first_chunk::<4>()
            .map(|c| Offset(u32::from_le_bytes(*c)))
    }

    /// Iterates over the annotations, parsing each item when reached.
    #[must_use]
    pub fn iter(&self) -> Annotations<'a> {
        Annotations {
            file: self.file,
            chunks: self.entries.chunks_exact(4),
        }
    }

    /// The annotation whose type has the given descriptor, if the set holds
    /// one. Compares the raw descriptor bytes; allocates nothing.
    pub fn find(&self, dex: &Dex<'_>, descriptor: &str) -> Result<Option<Annotation<'a>>> {
        for item in self {
            let item = item?;
            if dex.type_desc(item.annotation.type_idx)? == descriptor {
                return Ok(Some(item));
            }
        }
        Ok(None)
    }
}

impl PartialEq for AnnotationSet<'_> {
    /// Two sets are equal when they are the same item of the same bytes.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.file, other.file) && self.at == other.at
    }
}

impl fmt::Debug for AnnotationSet<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnotationSet")
            .field("at", &self.at)
            .field("len", &self.len())
            .finish()
    }
}

impl<'a> IntoIterator for &AnnotationSet<'a> {
    type Item = Result<Annotation<'a>>;
    type IntoIter = Annotations<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the annotations of an [`AnnotationSet`].
#[derive(Clone)]
pub struct Annotations<'a> {
    file: &'a [u8],
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl<'a> Iterator for Annotations<'a> {
    type Item = Result<Annotation<'a>>;

    fn next(&mut self) -> Option<Result<Annotation<'a>>> {
        let c = self.chunks.next()?.first_chunk::<4>()?;
        let at = Offset(u32::from_le_bytes(*c));
        if at.is_zero() {
            return Some(Err(malformed(at, "annotation offset is zero")));
        }
        Some(Annotation::parse(self.file, at))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for Annotations<'_> {}

impl std::iter::FusedIterator for Annotations<'_> {}

impl fmt::Debug for Annotations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Annotations")
            .field("remaining", &self.chunks.len())
            .finish()
    }
}

/// An `annotation_set_ref_list`: one annotation set per method parameter,
/// absent (zero) for parameters without annotations.
#[derive(Clone, Copy)]
pub struct AnnotationSetRefList<'a> {
    file: &'a [u8],
    at: Offset,
    entries: &'a [u8],
}

impl<'a> AnnotationSetRefList<'a> {
    /// Parses the list at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let size = read_u32(file, at.as_usize())?;
        let len = (size as usize)
            .checked_mul(4)
            .ok_or_else(|| malformed(at, "annotation_set_ref_list size overflows"))?;
        let entries = slice(file, at.as_usize() + 4, len)?;
        Ok(Self { file, at, entries })
    }

    /// Where the list starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Number of entries (parameters covered).
    #[must_use]
    pub fn len(&self) -> u32 {
        u32::try_from(self.entries.len() / 4).unwrap_or(u32::MAX)
    }

    /// Whether the list has no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The set offset of entry `i`: `None` past the end, `Some(None)` for a
    /// parameter without annotations.
    #[must_use]
    pub fn entry(&self, i: u32) -> Option<Option<Offset>> {
        let start = (i as usize).checked_mul(4)?;
        self.entries
            .get(start..)?
            .first_chunk::<4>()
            .map(|c| Offset(u32::from_le_bytes(*c)).non_zero())
    }

    /// Iterates over the entries, parsing each set when reached.
    #[must_use]
    pub fn iter(&self) -> AnnotationSetRefs<'a> {
        AnnotationSetRefs {
            file: self.file,
            chunks: self.entries.chunks_exact(4),
        }
    }
}

impl PartialEq for AnnotationSetRefList<'_> {
    /// Two lists are equal when they are the same item of the same bytes.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.file, other.file) && self.at == other.at
    }
}

impl fmt::Debug for AnnotationSetRefList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnotationSetRefList")
            .field("at", &self.at)
            .field("len", &self.len())
            .finish()
    }
}

impl<'a> IntoIterator for &AnnotationSetRefList<'a> {
    type Item = Result<Option<AnnotationSet<'a>>>;
    type IntoIter = AnnotationSetRefs<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the entries of an [`AnnotationSetRefList`].
#[derive(Clone)]
pub struct AnnotationSetRefs<'a> {
    file: &'a [u8],
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl<'a> Iterator for AnnotationSetRefs<'a> {
    type Item = Result<Option<AnnotationSet<'a>>>;

    fn next(&mut self) -> Option<Result<Option<AnnotationSet<'a>>>> {
        let c = self.chunks.next()?.first_chunk::<4>()?;
        let at = Offset(u32::from_le_bytes(*c));
        Some(
            at.non_zero()
                .map(|at| AnnotationSet::parse(self.file, at))
                .transpose(),
        )
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for AnnotationSetRefs<'_> {}

impl std::iter::FusedIterator for AnnotationSetRefs<'_> {}

impl fmt::Debug for AnnotationSetRefs<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnotationSetRefs")
            .field("remaining", &self.chunks.len())
            .finish()
    }
}

/// An `annotations_directory_item`: where the annotations of a class and
/// its members are.
///
/// The three entry lists are sorted by index in a well-formed file; the
/// lookups here scan, so they also work on a file that is not.
#[derive(Clone, Copy)]
pub struct AnnotationsDirectory<'a> {
    file: &'a [u8],
    at: Offset,
    class_annotations_off: Option<Offset>,
    fields_size: u32,
    methods_size: u32,
    parameters_size: u32,
    entries: &'a [u8],
}

impl<'a> AnnotationsDirectory<'a> {
    /// Parses the directory at `at` in `file`: its header and the extent of
    /// its entry lists.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let h = array::<DIRECTORY_HEADER_SIZE>(file, at.as_usize())?;
        let class_annotations_off = Offset(u32::from_le_bytes([h[0], h[1], h[2], h[3]])).non_zero();
        let fields_size = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        let methods_size = u32::from_le_bytes([h[8], h[9], h[10], h[11]]);
        let parameters_size = u32::from_le_bytes([h[12], h[13], h[14], h[15]]);
        let count = (fields_size as usize)
            .checked_add(methods_size as usize)
            .and_then(|n| n.checked_add(parameters_size as usize))
            .and_then(|n| n.checked_mul(DIRECTORY_ENTRY_SIZE))
            .ok_or_else(|| malformed(at, "annotations directory sizes overflow"))?;
        let entries = slice(file, at.as_usize() + DIRECTORY_HEADER_SIZE, count)?;
        Ok(Self {
            file,
            at,
            class_annotations_off,
            fields_size,
            methods_size,
            parameters_size,
            entries,
        })
    }

    /// Where the directory starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Offset of the class annotation set, if the class has annotations.
    #[must_use]
    pub const fn class_annotations_off(&self) -> Option<Offset> {
        self.class_annotations_off
    }

    /// `fields_size`: number of annotated fields.
    #[must_use]
    pub const fn fields_size(&self) -> u32 {
        self.fields_size
    }

    /// `annotated_methods_size`: number of annotated methods.
    #[must_use]
    pub const fn methods_size(&self) -> u32 {
        self.methods_size
    }

    /// `annotated_parameters_size`: number of methods with annotated
    /// parameters.
    #[must_use]
    pub const fn parameters_size(&self) -> u32 {
        self.parameters_size
    }

    /// The class annotations, or `None` when the class has none.
    pub fn class_annotations(&self) -> Result<Option<AnnotationSet<'a>>> {
        self.class_annotations_off
            .map(|at| AnnotationSet::parse(self.file, at))
            .transpose()
    }

    fn list(&self, start: u32, count: u32) -> &'a [u8] {
        let from = start as usize * DIRECTORY_ENTRY_SIZE;
        let to = from + count as usize * DIRECTORY_ENTRY_SIZE;
        self.entries.get(from..to).unwrap_or(&[])
    }

    /// The annotated fields with their annotation sets, in file order.
    #[must_use]
    pub fn field_annotations(&self) -> FieldAnnotations<'a> {
        FieldAnnotations {
            file: self.file,
            chunks: self
                .list(0, self.fields_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        }
    }

    /// The annotated methods with their annotation sets, in file order.
    #[must_use]
    pub fn method_annotations(&self) -> MethodAnnotations<'a> {
        MethodAnnotations {
            file: self.file,
            chunks: self
                .list(self.fields_size, self.methods_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        }
    }

    /// The methods with annotated parameters and their set lists, in file
    /// order.
    #[must_use]
    pub fn parameter_annotations(&self) -> ParameterAnnotations<'a> {
        ParameterAnnotations {
            file: self.file,
            chunks: self
                .list(self.fields_size + self.methods_size, self.parameters_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        }
    }

    /// The annotations of field `idx`, or `None` when it has none.
    pub fn field_annotation_set(&self, idx: FieldIdx) -> Result<Option<AnnotationSet<'a>>> {
        for entry in self.field_annotations() {
            let (field, set) = entry?;
            if field == idx {
                return Ok(Some(set));
            }
        }
        Ok(None)
    }

    /// The annotations of method `idx`, or `None` when it has none.
    pub fn method_annotation_set(&self, idx: MethodIdx) -> Result<Option<AnnotationSet<'a>>> {
        for entry in self.method_annotations() {
            let (method, set) = entry?;
            if method == idx {
                return Ok(Some(set));
            }
        }
        Ok(None)
    }

    /// The parameter annotations of method `idx`, or `None` when it has none.
    pub fn parameter_annotation_list(
        &self,
        idx: MethodIdx,
    ) -> Result<Option<AnnotationSetRefList<'a>>> {
        for entry in self.parameter_annotations() {
            let (method, list) = entry?;
            if method == idx {
                return Ok(Some(list));
            }
        }
        Ok(None)
    }
}

impl<'a> AnnotationsDirectory<'a> {
    /// The raw `(field_idx, annotations_off)` entries, without parsing the sets.
    pub(crate) fn raw_field_entries(&self) -> RawEntries<'a> {
        RawEntries(
            self.list(0, self.fields_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        )
    }

    /// The raw `(method_idx, annotations_off)` entries, without parsing the sets.
    pub(crate) fn raw_method_entries(&self) -> RawEntries<'a> {
        RawEntries(
            self.list(self.fields_size, self.methods_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        )
    }

    /// The raw `(method_idx, annotations_off)` parameter entries, without
    /// parsing the lists.
    pub(crate) fn raw_parameter_entries(&self) -> RawEntries<'a> {
        RawEntries(
            self.list(self.fields_size + self.methods_size, self.parameters_size)
                .chunks_exact(DIRECTORY_ENTRY_SIZE),
        )
    }

    /// Where the directory ends.
    pub(crate) fn end(&self) -> usize {
        self.at.as_usize() + DIRECTORY_HEADER_SIZE + self.entries.len()
    }
}

/// The `(index, offset)` pairs of one list of a directory, unparsed.
pub(crate) struct RawEntries<'a>(std::slice::ChunksExact<'a, u8>);

impl Iterator for RawEntries<'_> {
    type Item = (u32, Offset);

    fn next(&mut self) -> Option<(u32, Offset)> {
        let c = self.0.next()?.first_chunk::<8>()?;
        Some((
            u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
            Offset(u32::from_le_bytes([c[4], c[5], c[6], c[7]])),
        ))
    }
}

impl fmt::Debug for AnnotationsDirectory<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnnotationsDirectory")
            .field("at", &self.at)
            .field("class_annotations_off", &self.class_annotations_off)
            .field("fields", &self.fields_size)
            .field("methods", &self.methods_size)
            .field("parameters", &self.parameters_size)
            .finish()
    }
}

/// Splits a directory entry into its index and offset; the offset must not
/// be zero.
fn entry(chunk: &[u8], what: &'static str) -> Result<(u32, Offset)> {
    let c = chunk.first_chunk::<8>().ok_or_else(|| {
        // chunks_exact never yields a short chunk; this keeps the function total.
        malformed(Offset(0), what)
    })?;
    let idx = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
    let at = Offset(u32::from_le_bytes([c[4], c[5], c[6], c[7]]));
    if at.is_zero() {
        return Err(malformed(at, what));
    }
    Ok((idx, at))
}

/// Iterator over the `field_annotation` entries of an
/// [`AnnotationsDirectory`].
#[derive(Clone)]
pub struct FieldAnnotations<'a> {
    file: &'a [u8],
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl<'a> Iterator for FieldAnnotations<'a> {
    type Item = Result<(FieldIdx, AnnotationSet<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        let chunk = self.chunks.next()?;
        Some(
            entry(chunk, "field annotation set offset is zero")
                .and_then(|(idx, at)| Ok((FieldIdx(idx), AnnotationSet::parse(self.file, at)?))),
        )
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for FieldAnnotations<'_> {}

impl std::iter::FusedIterator for FieldAnnotations<'_> {}

impl fmt::Debug for FieldAnnotations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FieldAnnotations")
            .field("remaining", &self.chunks.len())
            .finish()
    }
}

/// Iterator over the `method_annotation` entries of an
/// [`AnnotationsDirectory`].
#[derive(Clone)]
pub struct MethodAnnotations<'a> {
    file: &'a [u8],
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl<'a> Iterator for MethodAnnotations<'a> {
    type Item = Result<(MethodIdx, AnnotationSet<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        let chunk = self.chunks.next()?;
        Some(
            entry(chunk, "method annotation set offset is zero")
                .and_then(|(idx, at)| Ok((MethodIdx(idx), AnnotationSet::parse(self.file, at)?))),
        )
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for MethodAnnotations<'_> {}

impl std::iter::FusedIterator for MethodAnnotations<'_> {}

impl fmt::Debug for MethodAnnotations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MethodAnnotations")
            .field("remaining", &self.chunks.len())
            .finish()
    }
}

/// Iterator over the `parameter_annotation` entries of an
/// [`AnnotationsDirectory`].
#[derive(Clone)]
pub struct ParameterAnnotations<'a> {
    file: &'a [u8],
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl<'a> Iterator for ParameterAnnotations<'a> {
    type Item = Result<(MethodIdx, AnnotationSetRefList<'a>)>;

    fn next(&mut self) -> Option<Self::Item> {
        let chunk = self.chunks.next()?;
        Some(
            entry(chunk, "parameter annotation list offset is zero").and_then(|(idx, at)| {
                Ok((MethodIdx(idx), AnnotationSetRefList::parse(self.file, at)?))
            }),
        )
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for ParameterAnnotations<'_> {}

impl std::iter::FusedIterator for ParameterAnnotations<'_> {}

impl fmt::Debug for ParameterAnnotations<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParameterAnnotations")
            .field("remaining", &self.chunks.len())
            .finish()
    }
}

impl<'a> Dex<'a> {
    /// The annotations directory of a class, or `None` when nothing in the
    /// class is annotated.
    pub fn annotations_directory(
        &self,
        def: &ClassDefItem,
    ) -> Result<Option<AnnotationsDirectory<'a>>> {
        def.annotations_off
            .map(|at| self.annotations_directory_at(at))
            .transpose()
    }

    /// The `annotations_directory_item` at `at`.
    pub fn annotations_directory_at(&self, at: Offset) -> Result<AnnotationsDirectory<'a>> {
        AnnotationsDirectory::parse(self.bytes(), at)
    }

    /// The `annotation_set_item` at `at`.
    pub fn annotation_set(&self, at: Offset) -> Result<AnnotationSet<'a>> {
        AnnotationSet::parse(self.bytes(), at)
    }

    /// The `annotation_set_ref_list` at `at`.
    pub fn annotation_set_ref_list(&self, at: Offset) -> Result<AnnotationSetRefList<'a>> {
        AnnotationSetRefList::parse(self.bytes(), at)
    }

    /// The `annotation_item` at `at`.
    pub fn annotation(&self, at: Offset) -> Result<Annotation<'a>> {
        Annotation::parse(self.bytes(), at)
    }
}

/// Encoders for building test input.
#[cfg(test)]
pub(crate) mod build {
    /// An `annotation_item`.
    pub(crate) fn annotation_item(visibility: u8, encoded: &[u8]) -> Vec<u8> {
        let mut out = vec![visibility];
        out.extend_from_slice(encoded);
        out
    }

    /// A list of `u32` entries with its count: an `annotation_set_item` or
    /// an `annotation_set_ref_list`.
    pub(crate) fn offsets(entries: &[u32]) -> Vec<u8> {
        let mut out = (entries.len() as u32).to_le_bytes().to_vec();
        for e in entries {
            out.extend(e.to_le_bytes());
        }
        out
    }

    /// An `annotations_directory_item` from `(index, offset)` entries.
    pub(crate) fn directory(
        class: u32,
        fields: &[(u32, u32)],
        methods: &[(u32, u32)],
        params: &[(u32, u32)],
    ) -> Vec<u8> {
        let mut out = class.to_le_bytes().to_vec();
        out.extend((fields.len() as u32).to_le_bytes());
        out.extend((methods.len() as u32).to_le_bytes());
        out.extend((params.len() as u32).to_le_bytes());
        for &(idx, off) in fields.iter().chain(methods).chain(params) {
            out.extend(idx.to_le_bytes());
            out.extend(off.to_le_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;
    use crate::encoded::build::{annotation, header, index, sized};
    use crate::encoded::{EncodedValue, VALUE_INT, VALUE_NULL, VALUE_STRING};
    use crate::ids::{StringIdx, TypeIdx};
    use crate::testfile::{append_unlisted as append, minimal, patch32};

    #[test]
    fn visibility_codes_round_trip() {
        for (code, v, name) in [
            (0, Visibility::Build, "build"),
            (1, Visibility::Runtime, "runtime"),
            (2, Visibility::System, "system"),
        ] {
            assert_eq!(Visibility::from_code(code), Some(v));
            assert_eq!(v.code(), code);
            assert_eq!(v.name(), name);
            assert_eq!(v.to_string(), name);
        }
        for code in 3..=255 {
            assert_eq!(Visibility::from_code(code), None);
        }
    }

    #[test]
    fn system_descriptors_are_well_formed() {
        for d in system::ALL {
            assert!(system::is_system(d.as_bytes()), "{d}");
            assert!(crate::TypeDescriptor::parse(d.as_bytes()).is_ok(), "{d}");
        }
        assert!(!system::is_system(b"Ljava/lang/Deprecated;"));
        assert_eq!(system::SIGNATURE, "Ldalvik/annotation/Signature;");
    }

    #[test]
    fn annotation_items_carry_visibility() {
        let encoded = annotation(1, &[(5, sized(VALUE_INT, &[9]))]);
        let mut file = vec![0xEE; 3];
        file.extend(annotation_item(2, &encoded));
        let a = Annotation::parse(&file, Offset(3)).unwrap();
        assert_eq!(a.visibility, Visibility::System);
        assert_eq!(a.offset(), Offset(3));
        assert_eq!(a.annotation.type_idx, TypeIdx(1));
        assert_eq!(a.annotation.offset(), Offset(4));
        assert_eq!(
            a.annotation.elements().next().unwrap().unwrap().value,
            EncodedValue::Int(9)
        );
        assert_eq!(
            format!("{a:?}"),
            "Annotation { at: Offset(0x3), visibility: System, type_idx: TypeIdx(1), elements: 1 }"
        );
        assert_eq!(a, Annotation::parse(&file, Offset(3)).unwrap());
        for bad in [3u8, 0x7F, 0xFF] {
            let item = annotation_item(bad, &encoded);
            assert_eq!(
                Annotation::parse(&item, Offset(0)).map(|_| ()),
                Err(Error::Malformed {
                    at: Offset(0),
                    what: "bad annotation visibility"
                })
            );
        }
        let item = annotation_item(1, &encoded);
        for cut in 0..3 {
            assert!(
                matches!(
                    Annotation::parse(&item[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "cut at {cut}"
            );
        }
    }

    /// The minimal file with an annotation set of the given items appended,
    /// returning the file and the set's offset.
    fn with_set(items: &[Vec<u8>]) -> (Vec<u8>, u32) {
        let mut file = minimal();
        let mut offs = Vec::new();
        for item in items {
            offs.push(append(&mut file, item) as u32);
        }
        let set = append(&mut file, &offsets(&offs)) as u32;
        (file, set)
    }

    #[test]
    fn sets_parse_lazily_and_find_by_descriptor() {
        // Types 1 (LA;) and 2 (Ljava/lang/Object;) are class types.
        let items = [
            annotation_item(0, &annotation(1, &[])),
            annotation_item(1, &annotation(2, &[(5, index(VALUE_STRING, 5))])),
        ];
        let (file, set_off) = with_set(&items);
        let dex = Dex::open(&file).unwrap();
        let set = dex.annotation_set(Offset(set_off)).unwrap();
        assert_eq!(set.offset(), Offset(set_off));
        assert_eq!(set.len(), 2);
        assert!(!set.is_empty());
        assert_eq!(set.entry(2), None);
        let all: Vec<Annotation<'_>> = set.iter().map(Result::unwrap).collect();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].visibility, Visibility::Build);
        assert_eq!(all[0].annotation.type_idx, TypeIdx(1));
        assert_eq!(all[0].offset(), set.entry(0).unwrap());
        assert_eq!(all[1].visibility, Visibility::Runtime);
        assert_eq!(set.iter().len(), 2);
        assert_eq!((&set).into_iter().count(), 2);
        assert_eq!(
            format!("{set:?}"),
            format!("AnnotationSet {{ at: {:?}, len: 2 }}", set.offset())
        );
        assert_eq!(format!("{:?}", set.iter()), "Annotations { remaining: 2 }");
        let found = set.find(&dex, "Ljava/lang/Object;").unwrap().unwrap();
        assert_eq!(found.offset(), all[1].offset());
        assert_eq!(
            found.annotation.element(&dex, "x").unwrap(),
            Some(EncodedValue::String(StringIdx(5)))
        );
        assert_eq!(found.annotation.element(&dex, "y").unwrap(), None);
        assert_eq!(set.find(&dex, "LB;").unwrap(), None);
        let empty = AnnotationSet::empty();
        assert!(empty.is_empty());
        assert_eq!(empty.iter().next(), None);
        assert_eq!(empty.find(&dex, "LA;").unwrap(), None);
        // A zero entry is an error when reached; a bad item too.
        let (file, set_off) = with_set(&[]);
        let mut file = file;
        let at = append(&mut file, &offsets(&[0, 1]));
        let set = AnnotationSet::parse(&file, Offset(at as u32)).unwrap();
        let _ = set_off;
        let results: Vec<_> = set.iter().collect();
        assert_eq!(
            results[0],
            Err(Error::Malformed {
                at: Offset(0),
                what: "annotation offset is zero"
            })
        );
        assert!(matches!(
            results[1],
            Err(Error::Malformed {
                what: "bad annotation visibility",
                ..
            })
        ));
    }

    #[test]
    fn set_and_ref_list_sizes_are_checked() {
        let bytes = offsets(&[8, 16]);
        for cut in 0..bytes.len() {
            assert!(
                matches!(
                    AnnotationSet::parse(&bytes[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "set cut at {cut}"
            );
            assert!(
                matches!(
                    AnnotationSetRefList::parse(&bytes[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "ref list cut at {cut}"
            );
        }
        let huge = u32::MAX.to_le_bytes();
        assert!(matches!(
            AnnotationSet::parse(&huge, Offset(0)),
            Err(Error::Truncated { .. })
        ));
        assert!(matches!(
            AnnotationSetRefList::parse(&huge, Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn ref_lists_distinguish_absent_sets() {
        let (file, set_off) = with_set(&[annotation_item(1, &annotation(1, &[]))]);
        let mut file = file;
        let at = append(&mut file, &offsets(&[0, set_off, 0]));
        let dex = Dex::open(&file).unwrap();
        let list = dex.annotation_set_ref_list(Offset(at as u32)).unwrap();
        assert_eq!(list.offset(), Offset(at as u32));
        assert_eq!(list.len(), 3);
        assert!(!list.is_empty());
        assert_eq!(list.entry(0), Some(None));
        assert_eq!(list.entry(1), Some(Some(Offset(set_off))));
        assert_eq!(list.entry(3), None);
        let sets: Vec<Option<AnnotationSet<'_>>> = list.iter().map(Result::unwrap).collect();
        assert!(sets[0].is_none());
        assert_eq!(sets[1].map(|s| s.len()), Some(1));
        assert!(sets[2].is_none());
        assert_eq!(list.iter().len(), 3);
        assert_eq!((&list).into_iter().count(), 3);
        assert_eq!(
            format!("{list:?}"),
            format!("AnnotationSetRefList {{ at: {:?}, len: 3 }}", list.offset())
        );
        assert_eq!(
            format!("{:?}", list.iter()),
            "AnnotationSetRefs { remaining: 3 }"
        );
        let bad = offsets(&[0xFFFF_FFF0]);
        let at = append(&mut file, &bad);
        let list = AnnotationSetRefList::parse(&file, Offset(at as u32)).unwrap();
        assert!(matches!(
            list.iter().next(),
            Some(Err(Error::Truncated { .. }))
        ));
    }

    #[test]
    fn directories_list_annotated_members() {
        let (file, set_off) = with_set(&[annotation_item(1, &annotation(1, &[]))]);
        let mut file = file;
        let list_off = append(&mut file, &offsets(&[set_off])) as u32;
        let dir = directory(
            set_off,
            &[(0, set_off), (3, set_off)],
            &[(0, set_off)],
            &[(0, list_off)],
        );
        let dir_off = append(&mut file, &dir) as u32;
        let cd = Dex::open(&file).unwrap().class_defs().offset().as_usize();
        patch32(&mut file, cd + 20, dir_off);
        let dex = Dex::open(&file).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        let d = dex.annotations_directory(&def).unwrap().unwrap();
        assert_eq!(d.offset(), Offset(dir_off));
        assert_eq!(d.class_annotations_off(), Some(Offset(set_off)));
        assert_eq!(
            (d.fields_size(), d.methods_size(), d.parameters_size()),
            (2, 1, 1)
        );
        assert_eq!(d.class_annotations().unwrap().unwrap().len(), 1);
        let fields: Vec<(FieldIdx, u32)> = d
            .field_annotations()
            .map(|e| e.map(|(f, s)| (f, s.len())).unwrap())
            .collect();
        assert_eq!(fields, [(FieldIdx(0), 1), (FieldIdx(3), 1)]);
        assert_eq!(d.field_annotations().len(), 2);
        let methods: Vec<MethodIdx> = d.method_annotations().map(|e| e.unwrap().0).collect();
        assert_eq!(methods, [MethodIdx(0)]);
        let params: Vec<(MethodIdx, u32)> = d
            .parameter_annotations()
            .map(|e| e.map(|(m, l)| (m, l.len())).unwrap())
            .collect();
        assert_eq!(params, [(MethodIdx(0), 1)]);
        assert_eq!(
            d.field_annotation_set(FieldIdx(3))
                .unwrap()
                .map(|s| s.offset()),
            Some(Offset(set_off))
        );
        assert_eq!(d.field_annotation_set(FieldIdx(1)).unwrap(), None);
        assert!(d.method_annotation_set(MethodIdx(0)).unwrap().is_some());
        assert!(d.method_annotation_set(MethodIdx(1)).unwrap().is_none());
        assert_eq!(
            d.parameter_annotation_list(MethodIdx(0))
                .unwrap()
                .map(|l| l.offset()),
            Some(Offset(list_off))
        );
        assert!(d.parameter_annotation_list(MethodIdx(9)).unwrap().is_none());
        assert_eq!(
            format!("{d:?}"),
            format!(
                "AnnotationsDirectory {{ at: {:?}, class_annotations_off: Some({:?}), fields: 2, \
                 methods: 1, parameters: 1 }}",
                d.offset(),
                Offset(set_off)
            )
        );
        assert_eq!(
            format!("{:?}", d.field_annotations()),
            "FieldAnnotations { remaining: 2 }"
        );
        assert_eq!(
            format!("{:?}", d.method_annotations()),
            "MethodAnnotations { remaining: 1 }"
        );
        assert_eq!(
            format!("{:?}", d.parameter_annotations()),
            "ParameterAnnotations { remaining: 1 }"
        );
        assert_eq!(
            dex.annotations_directory_at(Offset(dir_off))
                .unwrap()
                .fields_size(),
            2
        );
        let first = d.class_annotations().unwrap().unwrap().entry(0).unwrap();
        assert_eq!(
            dex.annotation(first).map(|a| a.visibility),
            Ok(Visibility::Runtime)
        );
        // Without an offset there is no directory.
        let plain = minimal();
        let dex = Dex::open(&plain).unwrap();
        let def = dex.class_def(crate::ClassDefIdx(0)).unwrap();
        assert!(dex.annotations_directory(&def).unwrap().is_none());
    }

    #[test]
    fn directory_without_class_annotations_and_bad_entries() {
        let dir = directory(0, &[], &[(2, 0)], &[]);
        let d = AnnotationsDirectory::parse(&dir, Offset(0)).unwrap();
        assert_eq!(d.class_annotations_off(), None);
        assert_eq!(d.class_annotations().unwrap(), None);
        assert!(d.field_annotations().next().is_none());
        assert_eq!(
            d.method_annotations().next(),
            Some(Err(Error::Malformed {
                at: Offset(0),
                what: "method annotation set offset is zero"
            }))
        );
        assert!(d.method_annotation_set(MethodIdx(2)).is_err());
        let dir = directory(0, &[(1, 0)], &[], &[(4, 0)]);
        let d = AnnotationsDirectory::parse(&dir, Offset(0)).unwrap();
        assert!(matches!(
            d.field_annotations().next(),
            Some(Err(Error::Malformed {
                what: "field annotation set offset is zero",
                ..
            }))
        ));
        assert!(matches!(
            d.parameter_annotations().next(),
            Some(Err(Error::Malformed {
                what: "parameter annotation list offset is zero",
                ..
            }))
        ));
        // An offset past the end is a truncation error when the set is read.
        let dir = directory(0, &[(1, 0x1000)], &[], &[]);
        let d = AnnotationsDirectory::parse(&dir, Offset(0)).unwrap();
        assert!(matches!(
            d.field_annotations().next(),
            Some(Err(Error::Truncated { .. }))
        ));
    }

    #[test]
    fn directory_sizes_are_checked() {
        let dir = directory(0, &[(1, 8)], &[(2, 8)], &[(3, 8)]);
        for cut in 0..dir.len() {
            assert!(
                matches!(
                    AnnotationsDirectory::parse(&dir[..cut], Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "cut at {cut}"
            );
        }
        let mut hostile = [0u8; 16];
        hostile[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        hostile[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            AnnotationsDirectory::parse(&hostile, Offset(0)),
            Err(Error::Truncated { .. })
        ));
        let mut hostile = [0u8; 16];
        hostile[4..8].copy_from_slice(&0x2000_0000u32.to_le_bytes());
        assert!(matches!(
            AnnotationsDirectory::parse(&hostile, Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn encoded_annotation_null_elements_and_header_byte() {
        // VALUE_NULL elements are legal; the header byte of a value is
        // separate from the annotation item's visibility byte.
        let encoded = annotation(1, &[(5, vec![header(VALUE_NULL, 0)])]);
        let item = annotation_item(0, &encoded);
        let a = Annotation::parse(&item, Offset(0)).unwrap();
        assert_eq!(
            a.annotation.elements().next().unwrap().unwrap().value,
            EncodedValue::Null
        );
    }
}
