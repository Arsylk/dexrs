//! Allocation-free text for the names and values a dump resolves, and for
//! the labels, archive names and messages printed next to them.
//!
//! [`Names`] wraps a [`Dex`] and hands out `Display` adapters that look an
//! index up when they are formatted: a string is quoted and escaped, a type
//! is its descriptor, a field is `Lcls;->name:type`, a method is
//! `Lcls;->name(params)ret`, and encoded values render recursively. A
//! lookup that fails prints a marker such as `<string@0004?>` in place of
//! the name, so a line of a malformed file is still printed and the raw
//! index stays visible.
//!
//! Everything that comes from the input is printed as it is, except for the
//! characters [`needs_escape`] names: control characters, the Unicode
//! format characters (bidirectional controls, zero-width characters) and
//! the line and paragraph separators. Those are written as escapes, so a
//! hostile file cannot break a line of the output, reorder or hide part of
//! it, or send escape sequences to a terminal. Strings, names and
//! descriptors of a DEX file go through [`Quoted`], [`Plain`] and
//! [`JavaSpelling`], which also escape `\` so that the text can be read
//! back; entry labels, archive entry names, paths and the messages of the
//! lower layers go through [`Safe`] and [`SafeBytes`]. Nothing here
//! allocates.

use std::fmt::{self, Write as _};

use dexrs_format::mutf8::Utf16Units;
use dexrs_format::{
    CallSiteIdx, Dex, DexStr, EncodedAnnotation, EncodedValue, FieldIdx, MethodHandleIdx,
    MethodHandleTarget, MethodIdx, ProtoIdx, StringIdx, TypeDescriptor, TypeIdx, TypeList,
};

/// Whether `c` is written as an escape wherever text from the input is
/// printed.
///
/// These are the control characters (C0, `DEL` and C1), which drive a
/// terminal and include the line ends; the format characters of Unicode
/// category Cf, among them the bidirectional embeddings, overrides,
/// isolates and marks, which reorder a line on screen, and the zero-width
/// characters and the byte order mark, which hide text; and the line and
/// paragraph separators U+2028 and U+2029, which editors and viewers may
/// treat as line breaks.
pub fn needs_escape(c: char) -> bool {
    c.is_control() || is_format_or_separator(c)
}

/// Unicode general category Cf (as of Unicode 16.0), and the categories Zl
/// and Zp, which hold U+2028 and U+2029 only.
fn is_format_or_separator(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Writes `c`, or its escape when [`needs_escape`] says so: newline,
/// carriage return and tab as `\n`, `\r` and `\t`, every other one as
/// `\uXXXX` per UTF-16 code unit (two for a character outside the Basic
/// Multilingual Plane, as Java writes it).
fn write_safe_char<W: fmt::Write>(w: &mut W, c: char) -> fmt::Result {
    match c {
        '\n' => w.write_str("\\n"),
        '\r' => w.write_str("\\r"),
        '\t' => w.write_str("\\t"),
        c if needs_escape(c) => {
            let mut units = [0u16; 2];
            for unit in c.encode_utf16(&mut units) {
                write!(w, "\\u{unit:04x}")?;
            }
            Ok(())
        }
        c => w.write_char(c),
    }
}

/// A string of the file, quoted and escaped.
///
/// `"` and `\` are backslashed, newline, carriage return and tab are `\n`,
/// `\r` and `\t`, the other characters [`needs_escape`] names and lone
/// surrogates are `\uXXXX`, and everything else is written as it is.
#[derive(Clone, Copy, Debug)]
pub struct Quoted<'a>(pub DexStr<'a>);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        escaped(f, self.0.as_bytes(), true)?;
        f.write_char('"')
    }
}

/// A name or descriptor of the file, unquoted, with the characters
/// [`needs_escape`] names, lone surrogates and `\` escaped as [`Quoted`]
/// escapes them.
#[derive(Clone, Copy, Debug)]
pub struct Plain<'a>(pub DexStr<'a>);

impl fmt::Display for Plain<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        escaped(f, self.0.as_bytes(), false)
    }
}

/// The Java spelling of a type descriptor of the file (`int`,
/// `java.lang.String`, `java.util.Map$Entry[][]`, as
/// [`TypeDescriptor::java`] spells it), with the escapes of [`Plain`].
#[derive(Clone, Copy, Debug)]
pub struct JavaSpelling<'a>(pub TypeDescriptor<'a>);

impl fmt::Display for JavaSpelling<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let element = self.0.element_type();
        if let Some(primitive) = element.primitive() {
            f.write_str(primitive.java_name())?;
        } else if let Some(name) = element.class_internal_name() {
            // A `/` byte is never part of a multi-byte MUTF-8 sequence.
            for (i, segment) in name.split(|&b| b == b'/').enumerate() {
                if i > 0 {
                    f.write_char('.')?;
                }
                escaped(f, segment, false)?;
            }
        }
        for _ in 0..self.0.array_dims() {
            f.write_str("[]")?;
        }
        Ok(())
    }
}

/// Text that does not come from a string pool of a DEX file, such as an
/// entry label, an archive entry name, a path or the message of an error of
/// a lower layer, with the characters [`needs_escape`] names escaped as
/// [`Plain`] escapes them.
///
/// A backslash is written as it is, so that the escapes a lower layer
/// already wrote stay readable; the output is safe to print but, unlike
/// that of [`Plain`], cannot always be read back.
#[derive(Clone, Copy, Debug)]
pub struct Safe<T>(pub T);

impl<T: fmt::Display> fmt::Display for Safe<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(SafeWriter(f), "{}", self.0)
    }
}

/// Bytes that are meant to be UTF-8 text but need not be, such as the name
/// of an archive entry: the valid parts as [`Safe`] writes them, every
/// invalid byte as `\xNN`.
#[derive(Clone, Copy, Debug)]
pub struct SafeBytes<'a>(pub &'a [u8]);

impl fmt::Display for SafeBytes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.0.utf8_chunks() {
            write!(f, "{}", Safe(chunk.valid()))?;
            for byte in chunk.invalid() {
                write!(f, "\\x{byte:02x}")?;
            }
        }
        Ok(())
    }
}

/// A writer that passes text on with the characters [`needs_escape`] names
/// escaped.
struct SafeWriter<'w, 'f>(&'w mut fmt::Formatter<'f>);

impl fmt::Write for SafeWriter<'_, '_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.bytes().all(|b| (0x20..0x7f).contains(&b)) {
            return self.0.write_str(s);
        }
        for c in s.chars() {
            write_safe_char(self.0, c)?;
        }
        Ok(())
    }
}

/// Writes the MUTF-8 `bytes` with the escapes of [`Quoted`]; `"` is escaped
/// only when `quoted`. Printable ASCII, which nearly every string is, is
/// written in one piece.
fn escaped(f: &mut fmt::Formatter<'_>, bytes: &[u8], quoted: bool) -> fmt::Result {
    let plain = |b: &u8| (0x20..0x7f).contains(b) && *b != b'\\' && !(quoted && *b == b'"');
    if bytes.iter().all(plain) {
        if let Ok(text) = std::str::from_utf8(bytes) {
            return f.write_str(text);
        }
    }
    for unit in char::decode_utf16(Utf16Units::new(bytes)) {
        match unit {
            Ok('"') if quoted => f.write_str("\\\"")?,
            Ok(c) => escape_char(f, c)?,
            Err(e) => write!(f, "\\u{:04x}", e.unpaired_surrogate())?,
        }
    }
    Ok(())
}

/// Writes one character with the escapes of [`Quoted`], `"` excepted.
fn escape_char(f: &mut fmt::Formatter<'_>, c: char) -> fmt::Result {
    if c == '\\' {
        f.write_str("\\\\")
    } else {
        write_safe_char(f, c)
    }
}

/// Writes a `char` value as a character literal.
fn char_literal(f: &mut fmt::Formatter<'_>, unit: u16) -> fmt::Result {
    f.write_char('\'')?;
    match char::from_u32(u32::from(unit)) {
        Some('\'') => f.write_str("\\'")?,
        Some(c) => escape_char(f, c)?,
        None => write!(f, "\\u{unit:04x}")?,
    }
    f.write_char('\'')
}

/// A count with its noun, plural unless the count is one: `1 field`,
/// `3 fields`.
#[derive(Clone, Copy, Debug)]
pub struct Count(pub u64, pub &'static str);

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(n, noun) = *self;
        write!(f, "{n} {noun}{}", if n == 1 { "" } else { "s" })
    }
}

/// Writes the marker for an index that could not be resolved.
fn missing(f: &mut fmt::Formatter<'_>, kind: &str, idx: u32) -> fmt::Result {
    write!(f, "<{kind}@{idx:04x}?>")
}

/// Name resolution over one DEX file.
#[derive(Clone, Copy, Debug)]
pub struct Names<'d, 'a> {
    dex: &'d Dex<'a>,
}

impl<'d, 'a> Names<'d, 'a> {
    /// Resolves names through `dex`.
    pub const fn new(dex: &'d Dex<'a>) -> Self {
        Self { dex }
    }

    /// String `idx`, quoted and escaped.
    pub const fn string(self, idx: StringIdx) -> StringRef<'d, 'a> {
        StringRef { names: self, idx }
    }

    /// String `idx` as a name: unquoted, with control characters escaped.
    pub const fn name(self, idx: StringIdx) -> NameRef<'d, 'a> {
        NameRef { names: self, idx }
    }

    /// The descriptor of type `idx`.
    pub const fn type_(self, idx: TypeIdx) -> TypeRef<'d, 'a> {
        TypeRef { names: self, idx }
    }

    /// Field `idx` as `Lcls;->name:type`.
    pub const fn field(self, idx: FieldIdx) -> FieldRef<'d, 'a> {
        FieldRef { names: self, idx }
    }

    /// Method `idx` as `Lcls;->name(params)ret`.
    pub const fn method(self, idx: MethodIdx) -> MethodRef<'d, 'a> {
        MethodRef { names: self, idx }
    }

    /// Prototype `idx` as `(params)ret`.
    pub const fn proto(self, idx: ProtoIdx) -> ProtoRef<'d, 'a> {
        ProtoRef { names: self, idx }
    }

    /// The descriptors of a type list, one after another.
    pub const fn types(self, list: TypeList<'a>) -> TypesRef<'d, 'a> {
        TypesRef { names: self, list }
    }

    /// Call site `idx`: its bootstrap handle, name, type and extra
    /// arguments.
    pub const fn call_site(self, idx: CallSiteIdx) -> CallSiteRef<'d, 'a> {
        CallSiteRef { names: self, idx }
    }

    /// Method handle `idx`: its kind and target.
    pub const fn method_handle(self, idx: MethodHandleIdx) -> MethodHandleRef<'d, 'a> {
        MethodHandleRef { names: self, idx }
    }

    /// An encoded value, rendered recursively.
    pub const fn value(self, value: EncodedValue<'a>) -> ValueRef<'d, 'a> {
        ValueRef { names: self, value }
    }

    /// An encoded annotation as `@Ltype;(name=value, ...)`.
    pub const fn annotation(self, annotation: EncodedAnnotation<'a>) -> AnnotationRef<'d, 'a> {
        AnnotationRef {
            names: self,
            annotation,
        }
    }
}

/// Display adapter for a string, see [`Names::string`].
#[derive(Clone, Copy, Debug)]
pub struct StringRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: StringIdx,
}

impl fmt::Display for StringRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.names.dex.string(self.idx) {
            Ok(s) => write!(f, "{}", Quoted(s)),
            Err(_) => missing(f, "string", self.idx.raw()),
        }
    }
}

/// Display adapter for a name, see [`Names::name`].
#[derive(Clone, Copy, Debug)]
pub struct NameRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: StringIdx,
}

impl fmt::Display for NameRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        member_name(f, self.names, self.idx)
    }
}

/// Display adapter for a type descriptor, see [`Names::type_`].
#[derive(Clone, Copy, Debug)]
pub struct TypeRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: TypeIdx,
}

impl fmt::Display for TypeRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.names.dex.type_desc(self.idx) {
            Ok(s) => write!(f, "{}", Plain(s)),
            Err(_) => missing(f, "type", self.idx.raw()),
        }
    }
}

/// Display adapter for a field reference, see [`Names::field`].
#[derive(Clone, Copy, Debug)]
pub struct FieldRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: FieldIdx,
}

impl fmt::Display for FieldRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match n.dex.field(self.idx) {
            Ok(field) => {
                write!(f, "{}->", n.type_(field.class))?;
                member_name(f, n, field.name)?;
                write!(f, ":{}", n.type_(field.type_))
            }
            Err(_) => missing(f, "field", self.idx.raw()),
        }
    }
}

/// Writes a member name, or the marker for an unresolvable one.
fn member_name(f: &mut fmt::Formatter<'_>, n: Names<'_, '_>, idx: StringIdx) -> fmt::Result {
    match n.dex.string(idx) {
        Ok(s) => write!(f, "{}", Plain(s)),
        Err(_) => missing(f, "string", idx.raw()),
    }
}

/// Display adapter for a method reference, see [`Names::method`].
#[derive(Clone, Copy, Debug)]
pub struct MethodRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: MethodIdx,
}

impl fmt::Display for MethodRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match n.dex.method(self.idx) {
            Ok(method) => {
                write!(f, "{}->", n.type_(method.class))?;
                member_name(f, n, method.name)?;
                write!(f, "{}", n.proto(method.proto))
            }
            Err(_) => missing(f, "method", self.idx.raw()),
        }
    }
}

/// Display adapter for a prototype, see [`Names::proto`].
#[derive(Clone, Copy, Debug)]
pub struct ProtoRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: ProtoIdx,
}

impl fmt::Display for ProtoRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match n.dex.proto(self.idx) {
            Ok(proto) => write!(
                f,
                "({}){}",
                n.types(proto.params),
                n.type_(proto.return_type)
            ),
            Err(_) => missing(f, "proto", self.idx.raw()),
        }
    }
}

/// Display adapter for a type list, see [`Names::types`].
#[derive(Clone, Copy, Debug)]
pub struct TypesRef<'d, 'a> {
    names: Names<'d, 'a>,
    list: TypeList<'a>,
}

impl fmt::Display for TypesRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for idx in &self.list {
            write!(f, "{}", self.names.type_(idx))?;
        }
        Ok(())
    }
}

/// Display adapter for a method handle, see [`Names::method_handle`].
#[derive(Clone, Copy, Debug)]
pub struct MethodHandleRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: MethodHandleIdx,
}

impl fmt::Display for MethodHandleRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match n.dex.method_handle(self.idx) {
            Ok(handle) => {
                write!(f, "{} ", handle.kind)?;
                match handle.target() {
                    MethodHandleTarget::Field(field) => write!(f, "{}", n.field(field)),
                    MethodHandleTarget::Method(method) => write!(f, "{}", n.method(method)),
                    MethodHandleTarget::Unknown(raw) => write!(f, "#{raw}"),
                }
            }
            Err(_) => missing(f, "method_handle", self.idx.raw()),
        }
    }
}

/// Display adapter for a call site, see [`Names::call_site`].
#[derive(Clone, Copy, Debug)]
pub struct CallSiteRef<'d, 'a> {
    names: Names<'d, 'a>,
    idx: CallSiteIdx,
}

impl fmt::Display for CallSiteRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match n.dex.call_site(self.idx) {
            Ok(site) => {
                write!(
                    f,
                    "bootstrap method_handle@{:04x} ({}), name {}, type {}",
                    site.method_handle.raw(),
                    n.method_handle(site.method_handle),
                    n.string(site.method_name),
                    n.proto(site.proto)
                )?;
                if site.extra_count() > 0 {
                    f.write_str(", args [")?;
                    values(f, n, site.extra_args())?;
                    f.write_char(']')?;
                }
                Ok(())
            }
            Err(_) => missing(f, "call_site", self.idx.raw()),
        }
    }
}

/// Writes a comma separated list of encoded values, stopping at the first
/// one that cannot be decoded.
fn values<'a>(
    f: &mut fmt::Formatter<'_>,
    n: Names<'_, 'a>,
    iter: impl Iterator<Item = dexrs_format::Result<EncodedValue<'a>>>,
) -> fmt::Result {
    for (i, value) in iter.enumerate() {
        if i > 0 {
            f.write_str(", ")?;
        }
        match value {
            Ok(value) => write!(f, "{}", n.value(value))?,
            Err(e) => {
                write!(f, "<error: {}>", Safe(&e))?;
                break;
            }
        }
    }
    Ok(())
}

/// Display adapter for an encoded value, see [`Names::value`].
///
/// Integers print as Java literals (`5`, `5L`), `byte`, `short` and `char`
/// with a type tag, floating-point values with their shortest round-trip
/// form (`1.5f`, `2.0`, `NaN(0x7fc00000)f` for a NaN with its bits),
/// strings quoted, references with a tag (`(type) Lfoo;`,
/// `(field) Lfoo;->x:I`, `(enum) Lfoo;->A:Lfoo;`), arrays in brackets and
/// sub-annotations as [`AnnotationRef`] does.
#[derive(Clone, Copy, Debug)]
pub struct ValueRef<'d, 'a> {
    names: Names<'d, 'a>,
    value: EncodedValue<'a>,
}

impl fmt::Display for ValueRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        match self.value {
            EncodedValue::Byte(v) => write!(f, "(byte) {v}"),
            EncodedValue::Short(v) => write!(f, "(short) {v}"),
            EncodedValue::Char(v) => {
                f.write_str("(char) ")?;
                char_literal(f, v)
            }
            EncodedValue::Int(v) => write!(f, "{v}"),
            EncodedValue::Long(v) => write!(f, "{v}L"),
            EncodedValue::Float(v) => {
                if v.is_nan() {
                    write!(f, "NaN({:#010x})f", v.to_bits())
                } else {
                    write!(f, "{v:?}f")
                }
            }
            EncodedValue::Double(v) => {
                if v.is_nan() {
                    write!(f, "NaN({:#018x})", v.to_bits())
                } else {
                    write!(f, "{v:?}")
                }
            }
            EncodedValue::MethodType(p) => write!(f, "(method_type) {}", n.proto(p)),
            EncodedValue::MethodHandle(h) => write!(f, "(method_handle) {}", n.method_handle(h)),
            EncodedValue::String(s) => write!(f, "{}", n.string(s)),
            EncodedValue::Type(t) => write!(f, "(type) {}", n.type_(t)),
            EncodedValue::Field(x) => write!(f, "(field) {}", n.field(x)),
            EncodedValue::Method(m) => write!(f, "(method) {}", n.method(m)),
            EncodedValue::Enum(x) => write!(f, "(enum) {}", n.field(x)),
            EncodedValue::Array(array) => {
                f.write_char('[')?;
                values(f, n, array.iter())?;
                f.write_char(']')
            }
            EncodedValue::Annotation(a) => write!(f, "{}", n.annotation(a)),
            EncodedValue::Null => f.write_str("null"),
            EncodedValue::Boolean(b) => write!(f, "{b}"),
        }
    }
}

/// Display adapter for an encoded annotation, see [`Names::annotation`].
#[derive(Clone, Copy, Debug)]
pub struct AnnotationRef<'d, 'a> {
    names: Names<'d, 'a>,
    annotation: EncodedAnnotation<'a>,
}

impl fmt::Display for AnnotationRef<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.names;
        write!(f, "@{}(", n.type_(self.annotation.type_idx))?;
        for (i, element) in self.annotation.elements().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            match element {
                Ok(element) => {
                    member_name(f, n, element.name)?;
                    write!(f, "={}", n.value(element.value))?;
                }
                Err(e) => {
                    write!(f, "<error: {}>", Safe(&e))?;
                    break;
                }
            }
        }
        f.write_char(')')
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_format::{Offset, mutf8};

    struct Esc(Vec<u8>);

    impl fmt::Display for Esc {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{}", Quoted(DexStr::from_mutf8(&self.0)))
        }
    }

    fn quoted(s: &str) -> String {
        Esc(mutf8::encode(s)).to_string()
    }

    #[test]
    fn strings_are_quoted_and_escaped() {
        assert_eq!(quoted("hello"), "\"hello\"");
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(quoted("tab\tnl\ncr\r"), "\"tab\\tnl\\ncr\\r\"");
        assert_eq!(quoted("\u{1}\u{7f}"), "\"\\u0001\\u007f\"");
        assert_eq!(quoted("\u{0}x"), "\"\\u0000x\"");
        assert_eq!(quoted("é€😀"), "\"é€😀\"");
        // A lone surrogate, which a Rust string cannot hold, is escaped.
        let lone = Esc(vec![0xED, 0xA0, 0x80]).to_string();
        assert_eq!(lone, "\"\\ud800\"");
        // Invalid bytes become the replacement character rather than an error.
        let bad = Esc(vec![b'a', 0xFF, b'b']).to_string();
        assert_eq!(bad, "\"a\u{fffd}b\"");
    }

    #[test]
    fn layout_characters_are_escaped() {
        // Bidirectional controls, separators and zero-width characters.
        assert_eq!(quoted("a\u{202e}b"), "\"a\\u202eb\"");
        assert_eq!(quoted("\u{2028}\u{2029}"), "\"\\u2028\\u2029\"");
        assert_eq!(
            quoted("\u{200b}\u{feff}\u{61c}\u{2066}"),
            "\"\\u200b\\ufeff\\u061c\\u2066\""
        );
        // C1 controls, CSI and NEL among them.
        assert_eq!(quoted("\u{9b}\u{85}"), "\"\\u009b\\u0085\"");
        // A format character outside the Basic Multilingual Plane is
        // written as its surrogate pair.
        assert_eq!(quoted("\u{e0001}"), "\"\\udb40\\udc01\"");
        // Printable characters next to them stay as they are, spaces too.
        assert_eq!(quoted("é\u{a0}中😀"), "\"é\u{a0}中😀\"");
        // A character literal follows the same rules.
        assert_eq!(Ch(0x202e).to_string(), "'\\u202e'");
    }

    #[test]
    fn needs_escape_covers_controls_format_characters_and_separators() {
        for c in (0..=0x10_ffff).filter_map(char::from_u32) {
            if c.is_control() {
                assert!(needs_escape(c), "{c:?}");
            }
        }
        let format = [
            '\u{ad}',
            '\u{600}',
            '\u{605}',
            '\u{61c}',
            '\u{6dd}',
            '\u{70f}',
            '\u{890}',
            '\u{891}',
            '\u{8e2}',
            '\u{180e}',
            '\u{200b}',
            '\u{200e}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202a}',
            '\u{202e}',
            '\u{2060}',
            '\u{2064}',
            '\u{2066}',
            '\u{2069}',
            '\u{206f}',
            '\u{feff}',
            '\u{fff9}',
            '\u{fffb}',
            '\u{110bd}',
            '\u{110cd}',
            '\u{13430}',
            '\u{1343f}',
            '\u{1bca0}',
            '\u{1bca3}',
            '\u{1d173}',
            '\u{1d17a}',
            '\u{e0001}',
            '\u{e0020}',
            '\u{e007f}',
        ];
        for c in format {
            assert!(needs_escape(c), "{c:?}");
        }
        let printable = [
            'a',
            ' ',
            '~',
            'é',
            '\u{a0}',
            '\u{2027}',
            '\u{202f}',
            '\u{2065}',
            '\u{fffd}',
            '😀',
            '\u{e0080}',
            '\u{1d172}',
        ];
        for c in printable {
            assert!(!needs_escape(c), "{c:?}");
        }
    }

    fn java(descriptor: &[u8]) -> String {
        JavaSpelling(dexrs_format::TypeDescriptor::parse(descriptor).unwrap()).to_string()
    }

    #[test]
    fn java_spelling_escapes_as_plain_does() {
        assert_eq!(java(b"I"), "int");
        assert_eq!(java(b"V"), "void");
        assert_eq!(java(b"[[Ljava/lang/String;"), "java.lang.String[][]");
        assert_eq!(java(b"Ljava/util/Map$Entry;"), "java.util.Map$Entry");
        // DEL, a C1 control and a bidirectional override in a class name,
        // all of which the descriptor grammar allows, and a backslash.
        assert_eq!(
            java("La\u{7f}b/c\u{9b}\u{202e}d;".as_bytes()),
            "a\\u007fb.c\\u009b\\u202ed"
        );
        assert_eq!(java(b"[La\\b;"), "a\\\\b[]");
    }

    #[test]
    fn safe_text_escapes_controls_and_keeps_backslashes() {
        assert_eq!(Safe("classes.dex").to_string(), "classes.dex");
        assert_eq!(
            Safe("\u{1b}[2J\u{1b}]0;x\u{7}\n/classes.dex").to_string(),
            "\\u001b[2J\\u001b]0;x\\u0007\\n/classes.dex"
        );
        assert_eq!(Safe("a\\b\t\u{202e}é").to_string(), "a\\b\\t\\u202eé");
        // Every piece another `Display` writes goes through it.
        assert_eq!(
            Safe(format_args!("{}:{}", "a\r\n", '\u{2028}')).to_string(),
            "a\\r\\n:\\u2028"
        );
        // Invalid UTF-8 shows its bytes.
        assert_eq!(
            SafeBytes(b"res/\xff\x1b\xc3.png").to_string(),
            "res/\\xff\\u001b\\xc3.png"
        );
        assert_eq!(SafeBytes("é/中".as_bytes()).to_string(), "é/中");
    }

    struct Ch(u16);

    impl fmt::Display for Ch {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            char_literal(f, self.0)
        }
    }

    #[test]
    fn char_literals() {
        assert_eq!(Ch(u16::from(b'a')).to_string(), "'a'");
        assert_eq!(Ch(u16::from(b'\'')).to_string(), "'\\''");
        assert_eq!(Ch(u16::from(b'\n')).to_string(), "'\\n'");
        assert_eq!(Ch(0x00e9).to_string(), "'é'");
        assert_eq!(Ch(0xd800).to_string(), "'\\ud800'");
    }

    #[test]
    fn values_without_a_file() {
        let dex_bytes = minimal();
        let dex = Dex::open(&dex_bytes).unwrap();
        let n = Names::new(&dex);
        let render = |v: EncodedValue<'static>| n.value(v).to_string();
        assert_eq!(render(EncodedValue::Byte(-3)), "(byte) -3");
        assert_eq!(render(EncodedValue::Short(7)), "(short) 7");
        assert_eq!(render(EncodedValue::Char(0x41)), "(char) 'A'");
        assert_eq!(render(EncodedValue::Int(-1)), "-1");
        assert_eq!(render(EncodedValue::Long(1 << 40)), "1099511627776L");
        assert_eq!(render(EncodedValue::Float(1.5)), "1.5f");
        assert_eq!(render(EncodedValue::Float(f32::NAN)), "NaN(0x7fc00000)f");
        assert_eq!(render(EncodedValue::Double(2.0)), "2.0");
        assert_eq!(render(EncodedValue::Double(f64::INFINITY)), "inf");
        assert_eq!(
            render(EncodedValue::Double(f64::NAN)),
            "NaN(0x7ff8000000000000)"
        );
        assert_eq!(render(EncodedValue::Null), "null");
        assert_eq!(render(EncodedValue::Boolean(true)), "true");
        assert_eq!(render(EncodedValue::String(StringIdx(5))), "\"x\"");
        assert_eq!(render(EncodedValue::Type(TypeIdx(1))), "(type) LA;");
        assert_eq!(render(EncodedValue::Field(FieldIdx(0))), "(field) LA;->x:I");
        assert_eq!(render(EncodedValue::Enum(FieldIdx(0))), "(enum) LA;->x:I");
        assert_eq!(
            render(EncodedValue::Method(MethodIdx(0))),
            "(method) LA;-><init>()V"
        );
        assert_eq!(
            render(EncodedValue::MethodType(ProtoIdx(0))),
            "(method_type) ()V"
        );
        // Unresolvable indices print a marker with the raw index.
        assert_eq!(
            render(EncodedValue::String(StringIdx(99))),
            "<string@0063?>"
        );
        assert_eq!(
            render(EncodedValue::Type(TypeIdx::NONE)),
            "(type) <type@ffffffff?>"
        );
        assert_eq!(
            render(EncodedValue::Field(FieldIdx(9))),
            "(field) <field@0009?>"
        );
        assert_eq!(
            render(EncodedValue::MethodHandle(MethodHandleIdx(0))),
            "(method_handle) <method_handle@0000?>"
        );
        assert_eq!(n.call_site(CallSiteIdx(0)).to_string(), "<call_site@0000?>");
        assert_eq!(n.method(MethodIdx(0)).to_string(), "LA;-><init>()V");
        assert_eq!(n.field(FieldIdx(0)).to_string(), "LA;->x:I");
        assert_eq!(n.proto(ProtoIdx(0)).to_string(), "()V");
        assert_eq!(n.proto(ProtoIdx(1)).to_string(), "<proto@0001?>");
        assert_eq!(n.string(StringIdx(0)).to_string(), "\"<init>\"");
        assert_eq!(n.type_(TypeIdx(2)).to_string(), "Ljava/lang/Object;");
        assert_eq!(n.name(StringIdx(5)).to_string(), "x");
        assert_eq!(n.name(StringIdx(0)).to_string(), "<init>");
        assert_eq!(n.name(StringIdx(42)).to_string(), "<string@002a?>");
    }

    #[test]
    fn arrays_and_annotations_render_recursively() {
        let dex_bytes = minimal();
        let dex = Dex::open(&dex_bytes).unwrap();
        let n = Names::new(&dex);
        // Bytes 0..9: an encoded array of size 3 holding int 1, the array
        // [string 5, null] and boolean true. Byte 9 is a VALUE_ANNOTATION
        // header, and bytes 10.. are the encoded annotation @LA;(x=false, x=2).
        let bytes: Vec<u8> = vec![
            3, 0x04, 0x01, 0x1c, 2, 0x17, 0x05, 0x1e, 0x3f, 0x1d, 0x01, 0x02, 0x05, 0x1f, 0x05,
            0x04, 0x02,
        ];
        let array = dexrs_format::EncodedArray::parse(&bytes, Offset(0)).unwrap();
        assert_eq!(
            n.value(EncodedValue::Array(array)).to_string(),
            "[1, [\"x\", null], true]"
        );
        let annotation = EncodedAnnotation::parse(&bytes, Offset(10)).unwrap();
        assert_eq!(n.annotation(annotation).to_string(), "@LA;(x=false, x=2)");
        assert_eq!(
            n.value(EncodedValue::Annotation(annotation)).to_string(),
            "@LA;(x=false, x=2)"
        );
        // A truncated array reports the error in place and stops.
        let short = [2u8, 0x04, 0x01];
        let array = dexrs_format::EncodedArray::parse(&short, Offset(0)).unwrap();
        let text = n.value(EncodedValue::Array(array)).to_string();
        assert!(text.starts_with("[1, <error: "), "{text}");
        assert!(text.ends_with(">]"), "{text}");
    }

    /// The minimal file of the format crate's tests: strings `<init>`, `I`,
    /// `LA;`, `Ljava/lang/Object;`, `V`, `x`; type 1 is `LA;`; proto 0 is
    /// `()V`; field 0 is `LA;->x:I`; method 0 is `LA;-><init>()V`.
    fn minimal() -> Vec<u8> {
        use dexrs_format::bytes::encode_uleb128;
        use dexrs_format::header::{ENDIAN_CONSTANT, HEADER_SIZE, MAGIC_PREFIX};

        let strings: [&[u8]; 6] = [b"<init>", b"I", b"LA;", b"Ljava/lang/Object;", b"V", b"x"];
        let mut file = vec![0u8; HEADER_SIZE as usize];
        file[..4].copy_from_slice(&MAGIC_PREFIX);
        file[4..7].copy_from_slice(b"035");
        file[0x24..0x28].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        file[0x28..0x2C].copy_from_slice(&ENDIAN_CONSTANT.to_le_bytes());
        let string_ids_off = file.len();
        file.resize(file.len() + 4 * strings.len(), 0);
        let type_ids_off = file.len();
        for s in [1u32, 2, 3, 4] {
            file.extend(s.to_le_bytes());
        }
        let proto_ids_off = file.len();
        file.extend(4u32.to_le_bytes());
        file.extend(3u32.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        let field_ids_off = file.len();
        file.extend(1u16.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(5u32.to_le_bytes());
        let method_ids_off = file.len();
        file.extend(1u16.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        let class_defs_off = file.len();
        file.resize(file.len() + 32, 0);
        let data_off = file.len();
        let mut string_offs = Vec::new();
        for s in strings {
            string_offs.push(file.len() as u32);
            encode_uleb128(s.len() as u32, &mut file);
            file.extend_from_slice(s);
            file.push(0);
        }
        while file.len() % 4 != 0 {
            file.push(0);
        }
        let map_off = file.len();
        let items: [(u16, u32, usize); 8] = [
            (0x0000, 1, 0),
            (0x0001, strings.len() as u32, string_ids_off),
            (0x0002, 4, type_ids_off),
            (0x0003, 1, proto_ids_off),
            (0x0004, 1, field_ids_off),
            (0x0005, 1, method_ids_off),
            (0x0006, 1, class_defs_off),
            (0x2002, strings.len() as u32, string_offs[0] as usize),
        ];
        file.extend(((items.len() + 1) as u32).to_le_bytes());
        for (t, size, off) in items {
            file.extend(t.to_le_bytes());
            file.extend(0u16.to_le_bytes());
            file.extend(size.to_le_bytes());
            file.extend((off as u32).to_le_bytes());
        }
        file.extend(0x1000u16.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(1u32.to_le_bytes());
        file.extend((map_off as u32).to_le_bytes());
        let file_size = file.len() as u32;
        for (i, off) in string_offs.iter().enumerate() {
            let at = string_ids_off + 4 * i;
            file[at..at + 4].copy_from_slice(&off.to_le_bytes());
        }
        let cd = class_defs_off;
        file[cd..cd + 4].copy_from_slice(&1u32.to_le_bytes());
        file[cd + 4..cd + 8].copy_from_slice(&0x1u32.to_le_bytes());
        file[cd + 8..cd + 12].copy_from_slice(&2u32.to_le_bytes());
        file[cd + 16..cd + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        let hdr: [(usize, u32); 15] = [
            (0x20, file_size),
            (0x34, map_off as u32),
            (0x38, strings.len() as u32),
            (0x3C, string_ids_off as u32),
            (0x40, 4),
            (0x44, type_ids_off as u32),
            (0x48, 1),
            (0x4C, proto_ids_off as u32),
            (0x50, 1),
            (0x54, field_ids_off as u32),
            (0x58, 1),
            (0x5C, method_ids_off as u32),
            (0x60, 1),
            (0x64, class_defs_off as u32),
            (0x68, file_size - data_off as u32),
        ];
        for (at, v) in hdr {
            file[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        file[0x6C..0x70].copy_from_slice(&(data_off as u32).to_le_bytes());
        let checksum = dexrs_format::header::adler32(&file[12..]);
        file[8..12].copy_from_slice(&checksum.to_le_bytes());
        file
    }
}
