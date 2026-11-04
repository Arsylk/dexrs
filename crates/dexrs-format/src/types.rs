//! Type descriptors and `type_list`.

use std::borrow::Cow;
use std::fmt;

use crate::bytes::{read_u32, slice};
use crate::error::{Error, Result};
use crate::ids::{Offset, TypeIdx};
use crate::mutf8;
use crate::strings::DexStr;

/// A primitive type, named by its descriptor character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Prim {
    /// `V`.
    Void,
    /// `Z`.
    Boolean,
    /// `B`.
    Byte,
    /// `S`.
    Short,
    /// `C`.
    Char,
    /// `I`.
    Int,
    /// `J`.
    Long,
    /// `F`.
    Float,
    /// `D`.
    Double,
}

impl Prim {
    /// The primitive named by a descriptor character.
    #[must_use]
    pub const fn from_descriptor(b: u8) -> Option<Self> {
        Some(match b {
            b'V' => Self::Void,
            b'Z' => Self::Boolean,
            b'B' => Self::Byte,
            b'S' => Self::Short,
            b'C' => Self::Char,
            b'I' => Self::Int,
            b'J' => Self::Long,
            b'F' => Self::Float,
            b'D' => Self::Double,
            _ => return None,
        })
    }

    /// The descriptor character.
    #[must_use]
    pub const fn descriptor(self) -> u8 {
        match self {
            Self::Void => b'V',
            Self::Boolean => b'Z',
            Self::Byte => b'B',
            Self::Short => b'S',
            Self::Char => b'C',
            Self::Int => b'I',
            Self::Long => b'J',
            Self::Float => b'F',
            Self::Double => b'D',
        }
    }

    /// The Java keyword.
    #[must_use]
    pub const fn java_name(self) -> &'static str {
        match self {
            Self::Void => "void",
            Self::Boolean => "boolean",
            Self::Byte => "byte",
            Self::Short => "short",
            Self::Char => "char",
            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
        }
    }

    /// Whether values occupy a register pair (`long` and `double`).
    #[must_use]
    pub const fn is_wide(self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }

    /// Whether this is `void`.
    #[must_use]
    pub const fn is_void(self) -> bool {
        matches!(self, Self::Void)
    }
}

/// The shape of a type descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// `V`, `Z`, `B`, `S`, `C`, `I`, `J`, `F` or `D`.
    Primitive(Prim),
    /// `Lpackage/Name;`.
    Class,
    /// One or more `[` followed by a non-array descriptor.
    Array,
}

/// A validated type descriptor, borrowed from the file.
///
/// The grammar is the one of the format specification: `V`, a primitive
/// character, `L` + class name + `;`, or 1 to 255 `[` followed by a
/// non-void, non-array descriptor. Class names must have non-empty `/`
/// separated segments without `.`, `;`, `[` or control characters; the
/// character classes are otherwise not restricted, because the rules were
/// relaxed in version 040 and obfuscators use the full latitude.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeDescriptor<'a> {
    bytes: &'a [u8],
    kind: TypeKind,
}

fn validate(bytes: &[u8]) -> Option<TypeKind> {
    let dims = bytes.iter().take_while(|&&b| b == b'[').count();
    if dims > 255 {
        return None;
    }
    let rest = bytes.get(dims..)?;
    let (&first, inner) = rest.split_first()?;
    let kind = if first == b'L' {
        let (&last, name) = inner.split_last()?;
        if last != b';' || name.is_empty() || name.starts_with(b"/") || name.ends_with(b"/") {
            return None;
        }
        let mut prev = 0u8;
        for &b in name {
            if b < 0x20 || b == b'.' || b == b';' || b == b'[' || (b == b'/' && prev == b'/') {
                return None;
            }
            prev = b;
        }
        TypeKind::Class
    } else {
        let p = Prim::from_descriptor(first)?;
        if !inner.is_empty() || (dims > 0 && p.is_void()) {
            return None;
        }
        TypeKind::Primitive(p)
    };
    Some(if dims > 0 { TypeKind::Array } else { kind })
}

impl<'a> TypeDescriptor<'a> {
    /// Validates `bytes` as a descriptor. Errors carry offset zero; use
    /// [`parse_at`](Self::parse_at) to report a file offset.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        Self::parse_at(bytes, Offset(0))
    }

    /// Validates `bytes`, which start at `at` in the file.
    pub fn parse_at(bytes: &'a [u8], at: Offset) -> Result<Self> {
        validate(bytes)
            .map(|kind| Self { bytes, kind })
            .ok_or(Error::BadTypeDescriptor { at })
    }

    /// Validates a string of the file as a descriptor.
    pub fn from_dex_str(s: DexStr<'a>) -> Result<Self> {
        Self::parse_at(s.as_bytes(), s.data_offset())
    }

    /// The raw descriptor bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &'a [u8] {
        self.bytes
    }

    /// The descriptor as text, lossily.
    #[must_use]
    pub fn to_string_lossy(&self) -> Cow<'a, str> {
        mutf8::decode_lossy(self.bytes)
    }

    /// Primitive, class or array.
    #[must_use]
    pub const fn kind(&self) -> TypeKind {
        self.kind
    }

    /// The primitive, if this is one.
    #[must_use]
    pub const fn primitive(&self) -> Option<Prim> {
        match self.kind {
            TypeKind::Primitive(p) => Some(p),
            _ => None,
        }
    }

    /// Whether this is a primitive (including `void`).
    #[must_use]
    pub const fn is_primitive(&self) -> bool {
        matches!(self.kind, TypeKind::Primitive(_))
    }

    /// Whether this is a class type.
    #[must_use]
    pub const fn is_class(&self) -> bool {
        matches!(self.kind, TypeKind::Class)
    }

    /// Whether this is an array type.
    #[must_use]
    pub const fn is_array(&self) -> bool {
        matches!(self.kind, TypeKind::Array)
    }

    /// Whether this is a class or an array type.
    #[must_use]
    pub const fn is_reference(&self) -> bool {
        !self.is_primitive()
    }

    /// Whether values occupy a register pair.
    #[must_use]
    pub const fn is_wide(&self) -> bool {
        match self.kind {
            TypeKind::Primitive(p) => p.is_wide(),
            _ => false,
        }
    }

    /// Whether this is `void`.
    #[must_use]
    pub const fn is_void(&self) -> bool {
        matches!(self.kind, TypeKind::Primitive(Prim::Void))
    }

    /// Number of array dimensions (0 for a non-array).
    #[must_use]
    pub fn array_dims(&self) -> u8 {
        u8::try_from(self.bytes.iter().take_while(|&&b| b == b'[').count()).unwrap_or(u8::MAX)
    }

    /// The descriptor with one `[` removed, for an array.
    #[must_use]
    pub fn component_type(&self) -> Option<TypeDescriptor<'a>> {
        if !self.is_array() {
            return None;
        }
        let bytes = self.bytes.get(1..)?;
        validate(bytes).map(|kind| Self { bytes, kind })
    }

    /// The descriptor with every `[` removed; `self` for a non-array.
    #[must_use]
    pub fn element_type(&self) -> TypeDescriptor<'a> {
        let dims = self.array_dims() as usize;
        self.bytes
            .get(dims..)
            .and_then(|bytes| validate(bytes).map(|kind| Self { bytes, kind }))
            .unwrap_or(*self)
    }

    /// The class name between `L` and `;` (slashes kept), for a class type.
    #[must_use]
    pub fn class_internal_name(&self) -> Option<&'a [u8]> {
        if !self.is_class() {
            return None;
        }
        self.bytes.get(1..self.bytes.len().checked_sub(1)?)
    }

    /// The shorty character: the primitive character, or `L` for any
    /// reference type.
    #[must_use]
    pub const fn shorty(&self) -> u8 {
        match self.kind {
            TypeKind::Primitive(p) => p.descriptor(),
            TypeKind::Class | TypeKind::Array => b'L',
        }
    }

    /// Displays the type as Java source spells it: `int`, `java.lang.String`,
    /// `java.util.Map$Entry[][]`. Nested class separators stay `$`, because
    /// without `InnerClass` annotations nesting is not known.
    #[must_use]
    pub const fn java(&self) -> JavaName<'a> {
        JavaName { desc: *self }
    }

    /// [`java`](Self::java) as an owned string.
    #[must_use]
    pub fn java_name(&self) -> String {
        self.java().to_string()
    }
}

impl fmt::Display for TypeDescriptor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        mutf8::fmt_lossy(self.bytes, f)
    }
}

impl fmt::Debug for TypeDescriptor<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TypeDescriptor({:?})", self.to_string_lossy())
    }
}

/// Display adapter for the Java spelling of a [`TypeDescriptor`].
#[derive(Clone, Copy, Debug)]
pub struct JavaName<'a> {
    desc: TypeDescriptor<'a>,
}

impl fmt::Display for JavaName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let elem = self.desc.element_type();
        match elem.kind() {
            TypeKind::Primitive(p) => f.write_str(p.java_name())?,
            TypeKind::Class => {
                let name = elem.class_internal_name().unwrap_or(&[]);
                for segment in name.split(|&b| b == b'/') {
                    mutf8::fmt_lossy(segment, f)?;
                    if segment.as_ptr_range().end != name.as_ptr_range().end {
                        f.write_str(".")?;
                    }
                }
            }
            TypeKind::Array => {}
        }
        for _ in 0..self.desc.array_dims() {
            f.write_str("[]")?;
        }
        Ok(())
    }
}

/// Whether `name` can be the name of a field or method.
///
/// This is the lenient form of the specification's `MemberName` grammar,
/// matching the leniency of [`TypeDescriptor`]: a name is a non-empty simple
/// name, or a simple name in angle brackets (`<init>`), and contains no
/// control character, no `DEL` and none of `.`, `;`, `/`, `[`, `<` and `>`
/// apart from the brackets around the whole name. Every name rejected here
/// is also rejected by the ART verifier, which in addition restricts the
/// remaining ASCII punctuation. Like ART, it accepts `<>`.
#[must_use]
pub fn is_valid_member_name(name: &[u8]) -> bool {
    let inner = match name {
        [] => return false,
        [b'<', inner @ .., b'>'] => inner,
        _ => name,
    };
    inner
        .iter()
        .all(|&b| b >= 0x20 && b != 0x7F && !matches!(b, b'.' | b';' | b'/' | b'[' | b'<' | b'>'))
}

/// The ASCII `SimpleNameChar`s, one bit per character, as ART's verifier
/// tables them: space, `$`, `-`, `0`-`9`, `A`-`Z`, `_` and `a`-`z`.
const SIMPLE_NAME_ASCII: [u32; 4] = [0x0000_0000, 0x03FF_2011, 0x87FF_FFFE, 0x07FF_FFFE];

/// Decodes the MUTF-8 sequence at the start of `bytes` to one UTF-16 code
/// unit with its length, or to a surrogate pair (four-byte UTF-8, which
/// MUTF-8 never uses but ART decodes), or `None` for a malformed sequence.
fn mutf8_unit(bytes: &[u8]) -> Option<(u32, usize)> {
    let cont = |i: usize| {
        bytes
            .get(i)
            .filter(|&&b| b & 0xC0 == 0x80)
            .map(|&b| u32::from(b & 0x3F))
    };
    let b0 = u32::from(*bytes.first()?);
    if b0 < 0x80 {
        Some((b0, 1))
    } else if b0 & 0xE0 == 0xC0 {
        Some((((b0 & 0x1F) << 6) | cont(1)?, 2))
    } else if b0 & 0xF0 == 0xE0 {
        Some((((b0 & 0x0F) << 12) | (cont(1)? << 6) | cont(2)?, 3))
    } else if b0 & 0xF8 == 0xF0 {
        let point = ((b0 & 0x07) << 18) | (cont(1)? << 12) | (cont(2)? << 6) | cont(3)?;
        Some((0x1_0000 | point, 4))
    } else {
        None
    }
}

/// The length of the `SimpleNameChar` at the start of `bytes`, or `None`
/// when `bytes` starts with anything else. Follows ART's
/// `IsValidPartOfMemberNameUtf8`: the specification's table with the
/// version 040 spaces (`U+0020`, `U+00A0`, `U+2000`..`U+200A`, `U+202F`)
/// allowed in every version, a surrogate only as half of a pair.
fn simple_name_char(bytes: &[u8]) -> Option<usize> {
    let (unit, n) = mutf8_unit(bytes)?;
    if n == 1 {
        let word = SIMPLE_NAME_ASCII.get(unit as usize >> 5)?;
        return (word & (1 << (unit & 0x1F)) != 0).then_some(1);
    }
    if unit >= 0x1_0000 {
        // A supplementary character: U+10000 and up are all allowed.
        return Some(n);
    }
    match unit >> 8 {
        // C1 controls U+0080..U+009F, and anything encoded overlong.
        0x00 => (unit >= 0xA0).then_some(n),
        // A leading surrogate must be followed by a trailing one.
        0xD8..=0xDB => {
            let (trail, m) = mutf8_unit(bytes.get(n..)?)?;
            (0xDC00..=0xDFFF).contains(&trail).then_some(n + m)
        }
        0xDC..=0xDF => None,
        0x20 | 0xFF => match unit & 0xFFF8 {
            // U+200B..U+200F are format characters.
            0x2008 => (unit <= 0x200A).then_some(n),
            // U+2028..U+202E are separators and format characters.
            0x2028 => (unit == 0x202F).then_some(n),
            // U+FFF0..U+FFFF are specials.
            0xFFF0 | 0xFFF8 => None,
            _ => Some(n),
        },
        _ => Some(n),
    }
}

/// Whether `bytes` is a non-empty run of `SimpleNameChar`s.
fn is_simple_name(mut bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    while !bytes.is_empty() {
        match simple_name_char(bytes).and_then(|n| bytes.get(n..)) {
            Some(rest) => bytes = rest,
            None => return false,
        }
    }
    true
}

/// Whether the MUTF-8 `name` is a field or method name under the rules the
/// ART verifier applies: the specification's `MemberName`, a `SimpleName`
/// or a `SimpleName` in angle brackets, with the version 040 space
/// characters allowed in every version and `<>` accepted, as ART does.
///
/// [`Dex::verify`](crate::Dex::verify) checks names with this. It is
/// stricter than [`is_valid_member_name`], which the readers can use to
/// accept anything that is unambiguous: a name with, say, `!` passes that
/// one but no installed file has it.
#[must_use]
pub fn is_strict_member_name(name: &[u8]) -> bool {
    match name {
        [] => false,
        // ART accepts the empty angle name; the grammar does not.
        b"<>" => true,
        [b'<', inner @ .., b'>'] => is_simple_name(inner),
        _ => is_simple_name(name),
    }
}

/// Whether `bytes` is a type descriptor under the rules the ART verifier
/// applies: the grammar of [`TypeDescriptor`] with every segment of a class
/// name made of `SimpleNameChar`s (see [`is_strict_member_name`]).
/// [`Dex::verify`](crate::Dex::verify) checks descriptors with this; the
/// readers accept the lenient form.
#[must_use]
pub fn is_strict_type_descriptor(bytes: &[u8]) -> bool {
    let dims = bytes.iter().take_while(|&&b| b == b'[').count();
    if dims > 255 {
        return false;
    }
    match bytes.get(dims..).and_then(<[u8]>::split_first) {
        Some((b'L', inner)) => match inner.split_last() {
            Some((b';', name)) => name.split(|&b| b == b'/').all(is_simple_name),
            _ => false,
        },
        Some((&p, [])) => Prim::from_descriptor(p).is_some_and(|p| dims == 0 || !p.is_void()),
        _ => false,
    }
}

/// A `type_list`: a sequence of `type_ids` indices (interfaces, prototype
/// parameters).
#[derive(Clone, Copy)]
pub struct TypeList<'a> {
    bytes: &'a [u8],
    at: Offset,
}

impl<'a> TypeList<'a> {
    /// Parses the type list at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let size = read_u32(file, at.as_usize())?;
        let len = (size as usize).checked_mul(2).ok_or(Error::Malformed {
            at,
            what: "type_list size overflows",
        })?;
        let bytes = slice(file, at.as_usize() + 4, len)?;
        Ok(Self { bytes, at })
    }

    /// A list with no entries.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            bytes: &[],
            at: Offset(0),
        }
    }

    /// Where the list starts, or zero for [`empty`](Self::empty).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> u32 {
        u32::try_from(self.bytes.len() / 2).unwrap_or(u32::MAX)
    }

    /// Whether there are no entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Entry `i`, or `None` past the end.
    #[must_use]
    pub fn get(&self, i: u32) -> Option<TypeIdx> {
        let start = (i as usize).checked_mul(2)?;
        self.bytes
            .get(start..)?
            .first_chunk::<2>()
            .map(|c| TypeIdx::from_u16(u16::from_le_bytes(*c)))
    }

    /// Iterates over the entries.
    #[must_use]
    pub fn iter(&self) -> TypeListIter<'a> {
        TypeListIter {
            chunks: self.bytes.chunks_exact(2),
        }
    }
}

impl fmt::Debug for TypeList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TypeList@{} ", self.at)?;
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<'a> IntoIterator for &TypeList<'a> {
    type Item = TypeIdx;
    type IntoIter = TypeListIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the entries of a [`TypeList`].
#[derive(Clone)]
pub struct TypeListIter<'a> {
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl Iterator for TypeListIter<'_> {
    type Item = TypeIdx;

    fn next(&mut self) -> Option<TypeIdx> {
        self.chunks
            .next()?
            .first_chunk::<2>()
            .map(|c| TypeIdx::from_u16(u16::from_le_bytes(*c)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl DoubleEndedIterator for TypeListIter<'_> {
    fn next_back(&mut self) -> Option<TypeIdx> {
        self.chunks
            .next_back()?
            .first_chunk::<2>()
            .map(|c| TypeIdx::from_u16(u16::from_le_bytes(*c)))
    }
}

impl ExactSizeIterator for TypeListIter<'_> {}

impl std::iter::FusedIterator for TypeListIter<'_> {}

impl fmt::Debug for TypeListIter<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(s: &str) -> TypeDescriptor<'_> {
        TypeDescriptor::parse(s.as_bytes()).unwrap()
    }

    #[test]
    fn primitives_round_trip() {
        for b in b"VZBSCIJFD" {
            let p = Prim::from_descriptor(*b).unwrap();
            assert_eq!(p.descriptor(), *b);
            assert_eq!(
                desc(std::str::from_utf8(&[*b]).unwrap()).kind(),
                TypeKind::Primitive(p)
            );
        }
        assert_eq!(Prim::from_descriptor(b'L'), None);
        assert!(Prim::Long.is_wide() && Prim::Double.is_wide() && !Prim::Int.is_wide());
        assert!(Prim::Void.is_void());
        assert_eq!(Prim::Boolean.java_name(), "boolean");
    }

    #[test]
    fn accepts_valid_descriptors() {
        let d = desc("Ljava/lang/Object;");
        assert_eq!(d.kind(), TypeKind::Class);
        assert!(d.is_class() && d.is_reference() && !d.is_array() && !d.is_primitive());
        assert_eq!(d.class_internal_name(), Some(&b"java/lang/Object"[..]));
        assert_eq!(d.array_dims(), 0);
        assert_eq!(d.component_type(), None);
        assert_eq!(d.element_type(), d);
        assert_eq!(d.shorty(), b'L');
        assert_eq!(d.java_name(), "java.lang.Object");
        assert_eq!(d.to_string(), "Ljava/lang/Object;");
        assert_eq!(format!("{d:?}"), "TypeDescriptor(\"Ljava/lang/Object;\")");

        let a = desc("[[Ljava/util/Map$Entry;");
        assert_eq!(a.kind(), TypeKind::Array);
        assert_eq!(a.array_dims(), 2);
        assert_eq!(a.component_type(), Some(desc("[Ljava/util/Map$Entry;")));
        assert_eq!(a.element_type(), desc("Ljava/util/Map$Entry;"));
        assert_eq!(a.class_internal_name(), None);
        assert_eq!(a.shorty(), b'L');
        assert_eq!(a.java_name(), "java.util.Map$Entry[][]");
        assert!(!a.is_wide());

        let i = desc("[I");
        assert_eq!(i.element_type().primitive(), Some(Prim::Int));
        assert_eq!(i.java_name(), "int[]");
        assert_eq!(desc("J").java_name(), "long");
        assert!(desc("J").is_wide());
        assert!(desc("V").is_void());
        assert_eq!(desc("V").shorty(), b'V');
        assert_eq!(desc("LA;").java_name(), "A");
        assert_eq!(desc("La/b;").class_internal_name(), Some(&b"a/b"[..]));
        assert_eq!(desc("L\u{e9};").java_name(), "\u{e9}");
        assert_eq!(desc("La b;").java_name(), "a b");

        let max = format!("{}I", "[".repeat(255));
        assert_eq!(desc(&max).array_dims(), 255);
    }

    #[test]
    fn rejects_invalid_descriptors() {
        for bad in [
            "",
            "X",
            "L",
            "L;",
            "Lfoo",
            "Lfoo;x",
            "L/a;",
            "La/;",
            "La//b;",
            "Ljava.lang.Object;",
            "La;b;",
            "La[b;",
            "La\nb;",
            "[V",
            "[[V",
            "II",
            "[",
            "[[",
            "VV",
        ] {
            assert_eq!(
                TypeDescriptor::parse(bad.as_bytes()),
                Err(Error::BadTypeDescriptor { at: Offset(0) }),
                "{bad:?}"
            );
        }
        let too_deep = format!("{}I", "[".repeat(256));
        assert!(TypeDescriptor::parse(too_deep.as_bytes()).is_err());
        assert_eq!(
            TypeDescriptor::parse_at(b"X", Offset(0x40)),
            Err(Error::BadTypeDescriptor { at: Offset(0x40) })
        );
        let s = DexStr::from_mutf8(b"Lok;");
        assert!(TypeDescriptor::from_dex_str(s).is_ok());
    }

    #[test]
    fn member_names_follow_the_lenient_grammar() {
        for good in [
            "x",
            "<init>",
            "<clinit>",
            "access$000",
            "lambda$main$0",
            "a-b_c",
            "with space",
            "\u{e9}t\u{e9}",
            "<>",
        ] {
            assert!(is_valid_member_name(good.as_bytes()), "{good:?}");
        }
        for bad in [
            "", "<", ">", "<a", "a>", "a<b", "a>b", "<<a>>", "a.b", "a;", "a/b", "[a", "a\tb",
            "a\x7Fb", "\0",
        ] {
            assert!(!is_valid_member_name(bad.as_bytes()), "{bad:?}");
        }
    }

    #[test]
    fn strict_member_names_follow_the_art_table() {
        for good in [
            "x",
            "<init>",
            "<clinit>",
            "<>",
            "access$000",
            "a-b_c",
            "Z9",
            "with space",
            "\u{a0}",
            "\u{e9}t\u{e9}",
            "\u{2000}\u{200a}",
            "\u{2010}\u{2027}",
            "\u{202f}",
            "\u{2030}",
            "\u{d7ff}",
            "\u{e000}",
            "\u{ffef}",
        ] {
            assert!(is_strict_member_name(good.as_bytes()), "{good:?}");
        }
        for bad in [
            "", "<", ">", "<a", "a>", "a<b", "<<a>>", "a!b", "a.b", "a;", "a/b", "[a", "a\tb",
            "a'b", "a#", "a@b", "a\x7Fb", "\u{80}", "\u{9f}", "\u{200b}", "\u{200f}", "\u{2028}",
            "\u{202e}", "\u{fff0}", "\u{ffff}",
        ] {
            assert!(!is_strict_member_name(bad.as_bytes()), "{bad:?}");
        }
        // Surrogates in MUTF-8: a pair is a supplementary character, a lone
        // half is not a name character; NUL is spelled C0 80 and is invalid.
        assert!(is_strict_member_name(b"a\xED\xA0\x80\xED\xB0\x80"));
        assert!(!is_strict_member_name(b"a\xED\xA0\x80"));
        assert!(!is_strict_member_name(b"a\xED\xA0\x80b"));
        assert!(!is_strict_member_name(b"\xED\xB0\x80"));
        assert!(!is_strict_member_name(b"a\xC0\x80"));
        assert!(!is_strict_member_name(b"\xC1\x81"), "overlong A");
        assert!(!is_strict_member_name(b"\xE2\x80"), "truncated sequence");
        // Every name the strict check accepts, the lenient one accepts too.
        for name in ["a!b", "x", "<init>", "with space", "a\u{80}"] {
            if is_strict_member_name(name.as_bytes()) {
                assert!(is_valid_member_name(name.as_bytes()), "{name:?}");
            }
        }
        assert!(is_valid_member_name(b"a!b"), "the readers stay lenient");
    }

    #[test]
    fn strict_descriptors_check_class_name_characters() {
        for good in ["I", "V", "[I", "[[J", "LA;", "La/b/C;", "La b;", "[La/b$C;"] {
            assert!(is_strict_type_descriptor(good.as_bytes()), "{good:?}");
            assert!(TypeDescriptor::parse(good.as_bytes()).is_ok(), "{good:?}");
        }
        for bad in [
            "",
            "X",
            "L;",
            "La",
            "La!b;",
            "La/!/b;",
            "La//b;",
            "L/a;",
            "La/;",
            "La.b;",
            "La;b;",
            "[V",
            "II",
            "La\u{2028};",
            "La<b>;",
        ] {
            assert!(!is_strict_type_descriptor(bad.as_bytes()), "{bad:?}");
        }
        assert!(
            TypeDescriptor::parse(b"La!b;").is_ok(),
            "the readers stay lenient"
        );
        let max = format!("{}I", "[".repeat(255));
        assert!(is_strict_type_descriptor(max.as_bytes()));
        let too_deep = format!("{}I", "[".repeat(256));
        assert!(!is_strict_type_descriptor(too_deep.as_bytes()));
    }

    #[test]
    fn type_list_parses_and_iterates() {
        let mut file = vec![0u8; 4];
        file.extend(3u32.to_le_bytes());
        file.extend([1, 0, 0xFF, 0xFF, 7, 0]);
        let l = TypeList::parse(&file, Offset(4)).unwrap();
        assert_eq!(l.len(), 3);
        assert!(!l.is_empty());
        assert_eq!(l.offset(), Offset(4));
        assert_eq!(
            format!("{l:?}"),
            "TypeList@0x4 [TypeIdx(1), TypeIdx(65535), TypeIdx(7)]"
        );
        let mut rest = l.iter();
        rest.next();
        assert_eq!(format!("{rest:?}"), "[TypeIdx(65535), TypeIdx(7)]");
        assert_eq!(l.get(0), Some(TypeIdx(1)));
        assert_eq!(l.get(1), Some(TypeIdx(0xFFFF)));
        assert_eq!(l.get(3), None);
        let all: Vec<TypeIdx> = l.iter().collect();
        assert_eq!(all, [TypeIdx(1), TypeIdx(0xFFFF), TypeIdx(7)]);
        assert_eq!(l.iter().next_back(), Some(TypeIdx(7)));
        assert_eq!(l.iter().len(), 3);
        assert_eq!((&l).into_iter().count(), 3);
        let e = TypeList::empty();
        assert!(e.is_empty());
        assert_eq!(e.len(), 0);
        assert_eq!(e.iter().next(), None);
    }

    #[test]
    fn type_list_errors() {
        let file = [2, 0, 0, 0, 1, 0, 2];
        assert_eq!(
            TypeList::parse(&file, Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(4),
                need: 4
            })
        );
        assert_eq!(
            TypeList::parse(&file[..3], Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(0),
                need: 4
            })
        );
        let huge = u32::MAX.to_le_bytes();
        assert_eq!(
            TypeList::parse(&huge, Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(4),
                need: u32::MAX as usize * 2
            })
        );
        let zero = [0u8; 4];
        assert!(TypeList::parse(&zero, Offset(0)).unwrap().is_empty());
    }
}
