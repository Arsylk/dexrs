//! The interner: every string, type, prototype, field and method of the
//! program, each with a dense program-wide id.
//!
//! Strings are identified by their MUTF-8 bytes, which is exact because
//! MUTF-8 is a canonical encoding of UTF-16: two strings are the same string
//! of the program exactly when their bytes are equal. Their text is decoded
//! once, at interning, into one arena; a string that is not well-formed
//! MUTF-8 or holds a lone surrogate is decoded with `U+FFFD` and flagged
//! ([`Symbols::is_lossy`]), and its bytes are kept so that it stays distinct
//! from every other string. A type is identified by its descriptor string, a
//! prototype by its return and parameter types, a field by its class, name
//! and type, a method by its class, name and prototype.

use std::borrow::Cow;
use std::fmt::Write as _;

use dexrs_format::{Prim, TypeDescriptor, TypeKind, mutf8};

use crate::error::{Error, Result};
use crate::ids::{FieldId, MethodId, ProtoId, StringId, TypeId};
use crate::table::{HashKeys, Hasher, IdTable};

/// An interned method prototype.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProtoSym {
    /// The shorty descriptor, such as `VIL`.
    pub shorty: StringId,
    /// The return type.
    pub ret: TypeId,
    /// The parameter types in order.
    pub params: Box<[TypeId]>,
}

/// An interned field reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldSym {
    /// The class the reference names.
    pub class: TypeId,
    /// The field's type.
    pub ty: TypeId,
    /// The field's name.
    pub name: StringId,
}

/// An interned method reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MethodSym {
    /// The class the reference names.
    pub class: TypeId,
    /// The method's prototype.
    pub proto: ProtoId,
    /// The method's name.
    pub name: StringId,
}

/// The namespace that the package of a class descriptor suggests.
///
/// This is an observation for display only. Nothing in the model is decided
/// from a package name: a type that no loaded DEX file defines is external
/// whatever its package.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackageHint {
    /// `java.`, `javax.`, `sun.` or `jdk.`.
    Java,
    /// `android.`, `com.android.`, `dalvik.` or `libcore.`.
    Android,
    /// `androidx.` or `com.google.android.`.
    AndroidxOrGoogle,
    /// `kotlin.` or `kotlinx.`.
    Kotlin,
}

/// The shape of a type descriptor, computed once at interning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Prim(Prim),
    Class,
    Array(u8),
    /// Not a valid descriptor (only in files `Dex::verify` rejects).
    Invalid,
}

impl Shape {
    fn of(mutf8: &[u8]) -> Self {
        match TypeDescriptor::parse(mutf8) {
            Ok(d) => match d.kind() {
                TypeKind::Primitive(p) => Shape::Prim(p),
                TypeKind::Class => Shape::Class,
                TypeKind::Array => Shape::Array(d.array_dims()),
            },
            Err(_) => Shape::Invalid,
        }
    }
}

/// A string whose MUTF-8 bytes differ from its UTF-8 text: one holding
/// `U+0000` or a supplementary character, or one decoded lossily.
#[derive(Clone, Copy, Debug)]
struct RawEntry {
    id: u32,
    start: u32,
    end: u32,
    lossy: bool,
}

/// Panics for an id this interner did not hand out: a caller bug, like an
/// out-of-range slice index.
#[cold]
#[inline(never)]
#[allow(
    clippy::panic,
    reason = "an id from another program is a caller bug, as an out-of-range slice index is"
)]
pub(crate) fn bad_id(kind: &str, raw: u32, len: usize) -> ! {
    panic!("{kind}({raw}) is not an id of this program, which has {len}")
}

/// Every string, type, prototype, field and method of a program.
///
/// Lookups by id are array accesses; lookups by name hash once. The
/// accessors that take an id panic for an id that this interner did not
/// hand out, as slice indexing does; the `get_*` forms return `None`
/// instead.
#[derive(Clone)]
pub struct Symbols {
    keys: HashKeys,
    text: String,
    ends: Vec<u32>,
    differs: Vec<u64>,
    raw: Vec<u8>,
    raw_entries: Vec<RawEntry>,
    lossy: u32,
    strings: IdTable,
    type_strings: Vec<StringId>,
    shapes: Vec<Shape>,
    type_of_string: Vec<u32>,
    protos: Vec<ProtoSym>,
    proto_table: IdTable,
    fields: Vec<FieldSym>,
    field_table: IdTable,
    methods: Vec<MethodSym>,
    method_table: IdTable,
}

impl std::fmt::Debug for Symbols {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Symbols")
            .field("strings", &self.string_count())
            .field("lossy_strings", &self.lossy)
            .field("types", &self.type_count())
            .field("protos", &self.proto_count())
            .field("fields", &self.field_count())
            .field("methods", &self.method_count())
            .field("text_bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

impl Default for Symbols {
    fn default() -> Self {
        Self::new()
    }
}

/// `s` as MUTF-8: borrowed when the encodings agree (no `U+0000` and no
/// supplementary character), encoded otherwise.
fn mutf8_of(s: &str) -> Cow<'_, [u8]> {
    if s.bytes().any(|b| b == 0 || b >= 0xF0) {
        Cow::Owned(mutf8::encode(s))
    } else {
        Cow::Borrowed(s.as_bytes())
    }
}

/// Converts a table length to the next id, or reports that the table is full.
fn next_id(len: usize, what: &'static str) -> Result<u32> {
    u32::try_from(len)
        .ok()
        .filter(|&n| n < u32::MAX)
        .ok_or(Error::CapacityExceeded { what })
}

/// Splits one type descriptor off the front of `s`: `[`s, then a primitive
/// character or `L...;`.
fn split_descriptor(s: &str) -> Option<(&str, &str)> {
    let dims = s.bytes().take_while(|&b| b == b'[').count();
    let rest = s.get(dims..)?;
    let len = match rest.bytes().next()? {
        b'L' => rest.find(';')? + 1,
        b => {
            Prim::from_descriptor(b)?;
            1
        }
    };
    let end = dims.checked_add(len)?;
    Some((s.get(..end)?, s.get(end..)?))
}

impl Symbols {
    /// An empty interner.
    #[must_use]
    pub fn new() -> Self {
        Self {
            keys: HashKeys::random(),
            text: String::new(),
            ends: Vec::new(),
            differs: Vec::new(),
            raw: Vec::new(),
            raw_entries: Vec::new(),
            lossy: 0,
            strings: IdTable::default(),
            type_strings: Vec::new(),
            shapes: Vec::new(),
            type_of_string: Vec::new(),
            protos: Vec::new(),
            proto_table: IdTable::default(),
            fields: Vec::new(),
            field_table: IdTable::default(),
            methods: Vec::new(),
            method_table: IdTable::default(),
        }
    }

    /// Reserves room for about this many more symbols of each kind.
    pub(crate) fn reserve(&mut self, strings: usize, protos: usize, fields: usize, methods: usize) {
        if self.strings.len() == 0 && strings > 0 {
            self.strings = IdTable::with_capacity(strings);
        }
        if self.proto_table.len() == 0 && protos > 0 {
            self.proto_table = IdTable::with_capacity(protos);
        }
        if self.field_table.len() == 0 && fields > 0 {
            self.field_table = IdTable::with_capacity(fields);
        }
        if self.method_table.len() == 0 && methods > 0 {
            self.method_table = IdTable::with_capacity(methods);
        }
        self.ends.reserve(strings);
        self.protos.reserve(protos);
        self.fields.reserve(fields);
        self.methods.reserve(methods);
    }

    // ---- counts and id ranges ----

    /// Number of interned strings.
    #[must_use]
    pub fn string_count(&self) -> usize {
        self.ends.len()
    }

    /// Number of interned types.
    #[must_use]
    pub fn type_count(&self) -> usize {
        self.type_strings.len()
    }

    /// Number of interned prototypes.
    #[must_use]
    pub fn proto_count(&self) -> usize {
        self.protos.len()
    }

    /// Number of interned field references.
    #[must_use]
    pub fn field_count(&self) -> usize {
        self.fields.len()
    }

    /// Number of interned method references.
    #[must_use]
    pub fn method_count(&self) -> usize {
        self.methods.len()
    }

    /// Every string id, in interning order.
    pub fn string_ids(&self) -> impl ExactSizeIterator<Item = StringId> + DoubleEndedIterator {
        (0..self.string_count() as u32).map(StringId)
    }

    /// Every type id, in interning order.
    pub fn type_ids(&self) -> impl ExactSizeIterator<Item = TypeId> + DoubleEndedIterator {
        (0..self.type_count() as u32).map(TypeId)
    }

    /// Every prototype id, in interning order.
    pub fn proto_ids(&self) -> impl ExactSizeIterator<Item = ProtoId> + DoubleEndedIterator {
        (0..self.proto_count() as u32).map(ProtoId)
    }

    /// Every field id, in interning order.
    pub fn field_ids(&self) -> impl ExactSizeIterator<Item = FieldId> + DoubleEndedIterator {
        (0..self.field_count() as u32).map(FieldId)
    }

    /// Every method id, in interning order.
    pub fn method_ids(&self) -> impl ExactSizeIterator<Item = MethodId> + DoubleEndedIterator {
        (0..self.method_count() as u32).map(MethodId)
    }

    // ---- strings ----

    /// The text of string `id`, decoded from MUTF-8 (lossily, with `U+FFFD`,
    /// when [`is_lossy`](Self::is_lossy) says so).
    #[must_use]
    pub fn string(&self, id: StringId) -> &str {
        self.get_string(id)
            .unwrap_or_else(|| bad_id("StringId", id.0, self.string_count()))
    }

    /// [`string`](Self::string), or `None` for an id this interner did not hand out.
    #[must_use]
    pub fn get_string(&self, id: StringId) -> Option<&str> {
        let i = id.index();
        let end = *self.ends.get(i)? as usize;
        let start = match i.checked_sub(1) {
            Some(prev) => *self.ends.get(prev)? as usize,
            None => 0,
        };
        self.text.get(start..end)
    }

    fn differs(&self, i: usize) -> bool {
        self.differs
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }

    fn raw_entry(&self, id: u32) -> Option<&RawEntry> {
        let pos = self.raw_entries.binary_search_by_key(&id, |e| e.id).ok()?;
        self.raw_entries.get(pos)
    }

    /// The MUTF-8 bytes of string `id`, exactly as the DEX files hold them.
    #[must_use]
    pub fn string_mutf8(&self, id: StringId) -> &[u8] {
        self.get_string_mutf8(id)
            .unwrap_or_else(|| bad_id("StringId", id.0, self.string_count()))
    }

    /// [`string_mutf8`](Self::string_mutf8), or `None` for a foreign id.
    #[must_use]
    pub fn get_string_mutf8(&self, id: StringId) -> Option<&[u8]> {
        if self.differs(id.index()) {
            let e = self.raw_entry(id.0)?;
            self.raw.get(e.start as usize..e.end as usize)
        } else {
            self.get_string(id).map(str::as_bytes)
        }
    }

    /// Whether string `id` is not well-formed MUTF-8 or holds a lone
    /// surrogate, so that [`string`](Self::string) shows `U+FFFD` in its
    /// place. Its [`string_mutf8`](Self::string_mutf8) bytes are exact.
    #[must_use]
    pub fn is_lossy(&self, id: StringId) -> bool {
        self.differs(id.index()) && self.raw_entry(id.0).is_some_and(|e| e.lossy)
    }

    /// Number of strings that [`is_lossy`](Self::is_lossy) flags.
    #[must_use]
    pub fn lossy_count(&self) -> usize {
        self.lossy as usize
    }

    /// The string spelled by `s`.
    #[must_use]
    pub fn lookup_string(&self, s: &str) -> Option<StringId> {
        self.lookup_mutf8(&mutf8_of(s))
    }

    /// The string whose MUTF-8 bytes are `bytes`.
    #[must_use]
    pub fn lookup_mutf8(&self, bytes: &[u8]) -> Option<StringId> {
        let hash = self.hash_bytes(bytes);
        self.strings
            .find(hash, |id| {
                self.get_string_mutf8(StringId(id))
                    .is_some_and(|b| b == bytes)
            })
            .map(StringId)
    }

    /// The strings whose text contains `needle`, in id order.
    pub fn strings_matching<'s>(&'s self, needle: &'s str) -> impl Iterator<Item = StringId> + 's {
        self.string_ids()
            .filter(move |&id| self.get_string(id).is_some_and(|s| s.contains(needle)))
    }

    fn hash_bytes(&self, bytes: &[u8]) -> u64 {
        let mut h = Hasher::new(&self.keys);
        h.bytes(bytes);
        h.finish()
    }

    /// Interns the string spelled by `s`.
    pub fn intern_string(&mut self, s: &str) -> Result<StringId> {
        self.intern_mutf8(&mutf8_of(s))
    }

    /// Interns the string whose MUTF-8 bytes are `bytes`. Bytes that are not
    /// well-formed MUTF-8 are kept exactly and decoded lossily.
    pub fn intern_mutf8(&mut self, bytes: &[u8]) -> Result<StringId> {
        let hash = self.hash_bytes(bytes);
        if let Some(id) = self.strings.find(hash, |id| {
            self.get_string_mutf8(StringId(id))
                .is_some_and(|b| b == bytes)
        }) {
            return Ok(StringId(id));
        }
        let id = next_id(self.ends.len(), "strings")?;
        let text = mutf8::decode_lossy(bytes);
        let (differs, lossy) = match &text {
            Cow::Borrowed(_) => (false, false),
            Cow::Owned(t) => (t.as_bytes() != bytes, mutf8::decode(bytes).is_err()),
        };
        let end = self
            .text
            .len()
            .checked_add(text.len())
            .and_then(|e| u32::try_from(e).ok())
            .ok_or(Error::CapacityExceeded {
                what: "string bytes",
            })?;
        if differs {
            let start = u32::try_from(self.raw.len()).ok();
            let raw_end = self
                .raw
                .len()
                .checked_add(bytes.len())
                .and_then(|e| u32::try_from(e).ok());
            let (Some(start), Some(raw_end)) = (start, raw_end) else {
                return Err(Error::CapacityExceeded {
                    what: "string bytes",
                });
            };
            self.raw.extend_from_slice(bytes);
            self.raw_entries.push(RawEntry {
                id,
                start,
                end: raw_end,
                lossy,
            });
            let word = id as usize / 64;
            if self.differs.len() <= word {
                self.differs.resize(word + 1, 0);
            }
            if let Some(w) = self.differs.get_mut(word) {
                *w |= 1u64 << (id % 64);
            }
            if lossy {
                self.lossy += 1;
            }
        }
        self.text.push_str(&text);
        self.ends.push(end);
        self.strings.insert(hash, id);
        Ok(StringId(id))
    }

    // ---- types ----

    /// The descriptor of type `id`, such as `Lcom/x/Y;`, `[I` or `V`.
    #[must_use]
    pub fn type_desc(&self, id: TypeId) -> &str {
        self.string(self.type_string(id))
    }

    /// The descriptor string of type `id`.
    #[must_use]
    pub fn type_string(&self, id: TypeId) -> StringId {
        self.get_type_string(id)
            .unwrap_or_else(|| bad_id("TypeId", id.0, self.type_count()))
    }

    /// [`type_string`](Self::type_string), or `None` for a foreign id.
    #[must_use]
    pub fn get_type_string(&self, id: TypeId) -> Option<StringId> {
        self.type_strings.get(id.index()).copied()
    }

    /// The type whose descriptor is `desc`.
    #[must_use]
    pub fn lookup_type(&self, desc: &str) -> Option<TypeId> {
        self.type_of_string(self.lookup_string(desc)?)
    }

    /// The type whose descriptor is string `s`, if it is interned as a type.
    #[must_use]
    pub fn type_of_string(&self, s: StringId) -> Option<TypeId> {
        match self.type_of_string.get(s.index()) {
            Some(&t) if t != 0 => Some(TypeId(t - 1)),
            _ => None,
        }
    }

    /// Interns the type whose descriptor is `desc`.
    pub fn intern_type(&mut self, desc: &str) -> Result<TypeId> {
        let s = self.intern_string(desc)?;
        self.intern_type_of(s)
    }

    /// Interns the type whose descriptor is string `desc`.
    ///
    /// # Panics
    ///
    /// If `desc` is not an id of this interner.
    pub fn intern_type_of(&mut self, desc: StringId) -> Result<TypeId> {
        if let Some(t) = self.type_of_string(desc) {
            return Ok(t);
        }
        let shape = Shape::of(self.string_mutf8(desc));
        let id = next_id(self.type_strings.len(), "types")?;
        if self.type_of_string.len() <= desc.index() {
            self.type_of_string.resize(self.string_count(), 0);
        }
        if let Some(slot) = self.type_of_string.get_mut(desc.index()) {
            *slot = id + 1;
        }
        self.type_strings.push(desc);
        self.shapes.push(shape);
        Ok(TypeId(id))
    }

    fn shape(&self, id: TypeId) -> Shape {
        self.shapes
            .get(id.index())
            .copied()
            .unwrap_or(Shape::Invalid)
    }

    /// Whether `desc` of type `id` is a valid descriptor. Only files that
    /// `Dex::verify` rejects hold invalid ones; every helper below treats
    /// them as neither primitive nor reference.
    #[must_use]
    pub fn is_valid_type(&self, id: TypeId) -> bool {
        self.shape(id) != Shape::Invalid
    }

    /// Primitive, class or array; `None` for an invalid descriptor.
    #[must_use]
    pub fn type_kind(&self, id: TypeId) -> Option<TypeKind> {
        match self.shape(id) {
            Shape::Prim(p) => Some(TypeKind::Primitive(p)),
            Shape::Class => Some(TypeKind::Class),
            Shape::Array(_) => Some(TypeKind::Array),
            Shape::Invalid => None,
        }
    }

    /// The primitive (or `void`) type `id` names, if it is one.
    #[must_use]
    pub fn prim(&self, id: TypeId) -> Option<Prim> {
        match self.shape(id) {
            Shape::Prim(p) => Some(p),
            _ => None,
        }
    }

    /// Whether type `id` is a primitive or `void`.
    #[must_use]
    pub fn is_primitive(&self, id: TypeId) -> bool {
        matches!(self.shape(id), Shape::Prim(_))
    }

    /// Whether type `id` is a class type (`L...;`).
    #[must_use]
    pub fn is_class(&self, id: TypeId) -> bool {
        self.shape(id) == Shape::Class
    }

    /// Whether type `id` is an array type.
    #[must_use]
    pub fn is_array(&self, id: TypeId) -> bool {
        matches!(self.shape(id), Shape::Array(_))
    }

    /// Whether type `id` is a class or an array type.
    #[must_use]
    pub fn is_reference(&self, id: TypeId) -> bool {
        matches!(self.shape(id), Shape::Class | Shape::Array(_))
    }

    /// Whether values of type `id` occupy a register pair.
    #[must_use]
    pub fn is_wide(&self, id: TypeId) -> bool {
        self.prim(id).is_some_and(Prim::is_wide)
    }

    /// Number of array dimensions of type `id`; 0 for a non-array.
    #[must_use]
    pub fn array_dims(&self, id: TypeId) -> u8 {
        match self.shape(id) {
            Shape::Array(d) => d,
            _ => 0,
        }
    }

    /// The component type of array type `id` (one `[` removed), if it is
    /// interned.
    #[must_use]
    pub fn component_type(&self, id: TypeId) -> Option<TypeId> {
        if !self.is_array(id) {
            return None;
        }
        self.lookup_type(self.type_desc(id).get(1..)?)
    }

    /// The element type of array type `id` (every `[` removed), if it is
    /// interned; `id` itself for a non-array.
    #[must_use]
    pub fn element_type(&self, id: TypeId) -> Option<TypeId> {
        match self.shape(id) {
            Shape::Array(d) => self.lookup_type(self.type_desc(id).get(d as usize..)?),
            Shape::Invalid => None,
            _ => Some(id),
        }
    }

    /// The array type whose component type is `id`, if it is interned.
    #[must_use]
    pub fn array_of(&self, id: TypeId) -> Option<TypeId> {
        if !self.is_valid_type(id) || self.prim(id) == Some(Prim::Void) {
            return None;
        }
        self.lookup_type(&format!("[{}", self.type_desc(id)))
    }

    /// The Java spelling of type `id`: `int`, `java.lang.String`,
    /// `java.util.Map$Entry[][]`; the descriptor itself when it is invalid.
    #[must_use]
    pub fn java_name(&self, id: TypeId) -> String {
        match TypeDescriptor::parse(self.string_mutf8(self.type_string(id))) {
            Ok(d) => d.java_name(),
            Err(_) => self.type_desc(id).to_owned(),
        }
    }

    /// The package of class type `id` in internal form (`com/x` for
    /// `Lcom/x/Y;`, empty for the default package); `None` for a type that
    /// is not a class type.
    #[must_use]
    pub fn package(&self, id: TypeId) -> Option<&str> {
        if !self.is_class(id) {
            return None;
        }
        let desc = self.type_desc(id);
        let name = desc.get(1..desc.len().checked_sub(1)?)?;
        Some(match name.rfind('/') {
            Some(slash) => name.get(..slash)?,
            None => "",
        })
    }

    /// The namespace the package of type `id` (or of its element type)
    /// suggests, for display only; see [`PackageHint`].
    #[must_use]
    pub fn package_hint(&self, id: TypeId) -> Option<PackageHint> {
        const HINTS: [(&str, PackageHint); 12] = [
            ("Ljava/", PackageHint::Java),
            ("Ljavax/", PackageHint::Java),
            ("Lsun/", PackageHint::Java),
            ("Ljdk/", PackageHint::Java),
            ("Landroid/", PackageHint::Android),
            ("Lcom/android/", PackageHint::Android),
            ("Ldalvik/", PackageHint::Android),
            ("Llibcore/", PackageHint::Android),
            ("Landroidx/", PackageHint::AndroidxOrGoogle),
            ("Lcom/google/android/", PackageHint::AndroidxOrGoogle),
            ("Lkotlin/", PackageHint::Kotlin),
            ("Lkotlinx/", PackageHint::Kotlin),
        ];
        let desc = self.type_desc(id).trim_start_matches('[');
        HINTS
            .iter()
            .find(|(prefix, _)| desc.starts_with(prefix))
            .map(|&(_, hint)| hint)
    }

    // ---- prototypes ----

    /// Prototype `id`.
    #[must_use]
    pub fn proto(&self, id: ProtoId) -> &ProtoSym {
        self.get_proto(id)
            .unwrap_or_else(|| bad_id("ProtoId", id.0, self.proto_count()))
    }

    /// [`proto`](Self::proto), or `None` for a foreign id.
    #[must_use]
    pub fn get_proto(&self, id: ProtoId) -> Option<&ProtoSym> {
        self.protos.get(id.index())
    }

    fn hash_proto(&self, ret: TypeId, params: &[TypeId]) -> u64 {
        let mut h = Hasher::new(&self.keys);
        h.id(ret.0);
        h.word(params.len() as u64);
        for p in params {
            h.id(p.0);
        }
        h.finish()
    }

    /// The prototype with return type `ret` and parameter types `params`.
    #[must_use]
    pub fn lookup_proto(&self, ret: TypeId, params: &[TypeId]) -> Option<ProtoId> {
        let hash = self.hash_proto(ret, params);
        self.proto_table
            .find(hash, |id| {
                self.protos
                    .get(id as usize)
                    .is_some_and(|p| p.ret == ret && *p.params == *params)
            })
            .map(ProtoId)
    }

    /// The prototype spelled `desc`, such as `(ILjava/lang/String;)V`.
    #[must_use]
    pub fn lookup_proto_desc(&self, desc: &str) -> Option<ProtoId> {
        let mut rest = desc.strip_prefix('(')?;
        let mut params = Vec::new();
        while !rest.starts_with(')') {
            let (param, tail) = split_descriptor(rest)?;
            params.push(self.lookup_type(param)?);
            rest = tail;
        }
        let ret = rest.get(1..)?;
        let (ret_desc, tail) = split_descriptor(ret)?;
        if !tail.is_empty() {
            return None;
        }
        self.lookup_proto(self.lookup_type(ret_desc)?, &params)
    }

    /// Interns the prototype with return type `ret` and parameter types
    /// `params`, deriving its shorty from them.
    ///
    /// # Panics
    ///
    /// If a type id is not an id of this interner.
    pub fn intern_proto(&mut self, ret: TypeId, params: &[TypeId]) -> Result<ProtoId> {
        if let Some(p) = self.lookup_proto(ret, params) {
            return Ok(p);
        }
        let mut shorty = String::with_capacity(params.len() + 1);
        for &t in std::iter::once(&ret).chain(params) {
            shorty.push(match self.shape(t) {
                Shape::Prim(p) => char::from(p.descriptor()),
                _ => 'L',
            });
        }
        let shorty = self.intern_string(&shorty)?;
        self.intern_proto_with_shorty(shorty, ret, params)
    }

    /// Interns a prototype with the shorty a DEX file gives it. A prototype
    /// is identified by its return and parameter types; the shorty of its
    /// first occurrence is kept.
    pub(crate) fn intern_proto_with_shorty(
        &mut self,
        shorty: StringId,
        ret: TypeId,
        params: &[TypeId],
    ) -> Result<ProtoId> {
        let hash = self.hash_proto(ret, params);
        if let Some(id) = self.proto_table.find(hash, |id| {
            self.protos
                .get(id as usize)
                .is_some_and(|p| p.ret == ret && *p.params == *params)
        }) {
            return Ok(ProtoId(id));
        }
        let id = next_id(self.protos.len(), "prototypes")?;
        self.protos.push(ProtoSym {
            shorty,
            ret,
            params: params.into(),
        });
        self.proto_table.insert(hash, id);
        Ok(ProtoId(id))
    }

    /// The descriptor of prototype `id`: `(parameters)return`.
    #[must_use]
    pub fn proto_descriptor(&self, id: ProtoId) -> String {
        let p = self.proto(id);
        let mut out = String::from("(");
        for &t in &p.params {
            out.push_str(self.type_desc(t));
        }
        out.push(')');
        out.push_str(self.type_desc(p.ret));
        out
    }

    // ---- fields ----

    /// Field reference `id`.
    #[must_use]
    pub fn field(&self, id: FieldId) -> &FieldSym {
        self.get_field(id)
            .unwrap_or_else(|| bad_id("FieldId", id.0, self.field_count()))
    }

    /// [`field`](Self::field), or `None` for a foreign id.
    #[must_use]
    pub fn get_field(&self, id: FieldId) -> Option<&FieldSym> {
        self.fields.get(id.index())
    }

    fn hash_member(&self, class: TypeId, name: StringId, third: u32) -> u64 {
        let mut h = Hasher::new(&self.keys);
        h.id(class.0);
        h.id(name.0);
        h.id(third);
        h.finish()
    }

    /// The field `name` of type `ty` in class `class`.
    #[must_use]
    pub fn lookup_field(&self, class: TypeId, name: &str, ty: TypeId) -> Option<FieldId> {
        self.find_field(class, self.lookup_string(name)?, ty)
    }

    /// [`lookup_field`](Self::lookup_field) with the name as a string id.
    #[must_use]
    pub fn find_field(&self, class: TypeId, name: StringId, ty: TypeId) -> Option<FieldId> {
        let sym = FieldSym { class, ty, name };
        self.field_table
            .find(self.hash_member(class, name, ty.0), |id| {
                self.fields.get(id as usize) == Some(&sym)
            })
            .map(FieldId)
    }

    /// The field spelled `Lclass;->name:type`. Names holding `:` cannot be
    /// spelled this way; use [`lookup_field`](Self::lookup_field).
    #[must_use]
    pub fn lookup_field_desc(&self, desc: &str) -> Option<FieldId> {
        let (class, rest) = split_descriptor(desc)?;
        let (name, ty) = rest.strip_prefix("->")?.split_once(':')?;
        self.lookup_field(self.lookup_type(class)?, name, self.lookup_type(ty)?)
    }

    /// Interns the field `name` of type `ty` in class `class`.
    pub fn intern_field(&mut self, class: TypeId, name: StringId, ty: TypeId) -> Result<FieldId> {
        let sym = FieldSym { class, ty, name };
        let hash = self.hash_member(class, name, ty.0);
        if let Some(id) = self
            .field_table
            .find(hash, |id| self.fields.get(id as usize) == Some(&sym))
        {
            return Ok(FieldId(id));
        }
        let id = next_id(self.fields.len(), "fields")?;
        self.fields.push(sym);
        self.field_table.insert(hash, id);
        Ok(FieldId(id))
    }

    /// The descriptor of field `id`: `Lclass;->name:type`.
    #[must_use]
    pub fn field_descriptor(&self, id: FieldId) -> String {
        let f = self.field(id);
        let mut out = String::new();
        let _ = write!(
            out,
            "{}->{}:{}",
            self.type_desc(f.class),
            self.string(f.name),
            self.type_desc(f.ty)
        );
        out
    }

    // ---- methods ----

    /// Method reference `id`.
    #[must_use]
    pub fn method(&self, id: MethodId) -> &MethodSym {
        self.get_method(id)
            .unwrap_or_else(|| bad_id("MethodId", id.0, self.method_count()))
    }

    /// [`method`](Self::method), or `None` for a foreign id.
    #[must_use]
    pub fn get_method(&self, id: MethodId) -> Option<&MethodSym> {
        self.methods.get(id.index())
    }

    /// The method `name` with prototype `proto` in class `class`.
    #[must_use]
    pub fn lookup_method(&self, class: TypeId, name: &str, proto: ProtoId) -> Option<MethodId> {
        self.find_method(class, self.lookup_string(name)?, proto)
    }

    /// [`lookup_method`](Self::lookup_method) with the name as a string id.
    #[must_use]
    pub fn find_method(&self, class: TypeId, name: StringId, proto: ProtoId) -> Option<MethodId> {
        let sym = MethodSym { class, proto, name };
        self.method_table
            .find(self.hash_member(class, name, proto.0), |id| {
                self.methods.get(id as usize) == Some(&sym)
            })
            .map(MethodId)
    }

    /// The method spelled `Lclass;->name(parameters)return`. Names holding
    /// `(` cannot be spelled this way; use [`lookup_method`](Self::lookup_method).
    #[must_use]
    pub fn lookup_method_desc(&self, desc: &str) -> Option<MethodId> {
        let (class, rest) = split_descriptor(desc)?;
        let rest = rest.strip_prefix("->")?;
        let open = rest.find('(')?;
        let (name, proto) = (rest.get(..open)?, rest.get(open..)?);
        self.lookup_method(
            self.lookup_type(class)?,
            name,
            self.lookup_proto_desc(proto)?,
        )
    }

    /// Interns the method `name` with prototype `proto` in class `class`.
    pub fn intern_method(
        &mut self,
        class: TypeId,
        name: StringId,
        proto: ProtoId,
    ) -> Result<MethodId> {
        let sym = MethodSym { class, proto, name };
        let hash = self.hash_member(class, name, proto.0);
        if let Some(id) = self
            .method_table
            .find(hash, |id| self.methods.get(id as usize) == Some(&sym))
        {
            return Ok(MethodId(id));
        }
        let id = next_id(self.methods.len(), "methods")?;
        self.methods.push(sym);
        self.method_table.insert(hash, id);
        Ok(MethodId(id))
    }

    /// The descriptor of method `id`: `Lclass;->name(parameters)return`.
    #[must_use]
    pub fn method_descriptor(&self, id: MethodId) -> String {
        let m = self.method(id);
        let mut out = String::new();
        out.push_str(self.type_desc(m.class));
        out.push_str("->");
        out.push_str(self.string(m.name));
        out.push_str(&self.proto_descriptor(m.proto));
        out
    }

    /// Approximate heap bytes held by the interner.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        self.text.capacity()
            + self.ends.capacity() * size_of::<u32>()
            + self.differs.capacity() * size_of::<u64>()
            + self.raw.capacity()
            + self.raw_entries.capacity() * size_of::<RawEntry>()
            + self.strings.heap_bytes()
            + self.type_strings.capacity() * size_of::<StringId>()
            + self.shapes.capacity() * size_of::<Shape>()
            + self.type_of_string.capacity() * size_of::<u32>()
            + self.protos.capacity() * size_of::<ProtoSym>()
            + self
                .protos
                .iter()
                .map(|p| p.params.len() * size_of::<TypeId>())
                .sum::<usize>()
            + self.proto_table.heap_bytes()
            + self.fields.capacity() * size_of::<FieldSym>()
            + self.field_table.heap_bytes()
            + self.methods.capacity() * size_of::<MethodSym>()
            + self.method_table.heap_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_interned_by_their_bytes() {
        let mut s = Symbols::new();
        let a = s.intern_string("hello").unwrap();
        let b = s.intern_mutf8(b"hello").unwrap();
        let c = s.intern_string("world").unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(s.string(a), "hello");
        assert_eq!(s.string_mutf8(c), b"world");
        assert_eq!(s.lookup_string("world"), Some(c));
        assert_eq!(s.lookup_string("nope"), None);
        assert_eq!(s.string_count(), 2);
        assert!(!s.is_lossy(a));
        assert_eq!(s.get_string(StringId(9)), None);
    }

    #[test]
    fn nul_and_supplementary_characters_keep_their_mutf8() {
        let mut s = Symbols::new();
        let nul = s.intern_mutf8(b"a\xC0\x80b").unwrap();
        assert_eq!(s.string(nul), "a\0b");
        assert_eq!(s.string_mutf8(nul), b"a\xC0\x80b");
        assert_eq!(s.lookup_string("a\0b"), Some(nul));
        // U+1F600 as a surrogate pair of two three-byte forms.
        let emoji = s.intern_mutf8(b"\xED\xA0\xBD\xED\xB8\x80").unwrap();
        assert_eq!(s.string(emoji), "\u{1F600}");
        assert_eq!(s.lookup_string("\u{1F600}"), Some(emoji));
        assert!(!s.is_lossy(emoji));
        assert_eq!(s.lossy_count(), 0);
    }

    #[test]
    fn lone_surrogates_are_lossy_but_stay_distinct() {
        let mut s = Symbols::new();
        let hi = s.intern_mutf8(b"x\xED\xA0\x80").unwrap();
        let lo = s.intern_mutf8(b"x\xED\xB0\x80").unwrap();
        assert_ne!(hi, lo);
        assert_eq!(s.string(hi), "x\u{FFFD}");
        assert_eq!(s.string(lo), "x\u{FFFD}");
        assert!(s.is_lossy(hi) && s.is_lossy(lo));
        assert_eq!(s.string_mutf8(lo), b"x\xED\xB0\x80");
        assert_eq!(s.lookup_mutf8(b"x\xED\xA0\x80"), Some(hi));
        assert_eq!(s.lossy_count(), 2);
        // A real U+FFFD is not lossy and is a third string.
        let real = s.intern_string("x\u{FFFD}").unwrap();
        assert!(!s.is_lossy(real));
        assert_ne!(real, hi);
    }

    #[test]
    fn types_have_shapes_and_helpers() {
        let mut s = Symbols::new();
        let int = s.intern_type("I").unwrap();
        let str_ = s.intern_type("Ljava/lang/String;").unwrap();
        let arr = s.intern_type("[[Ljava/lang/String;").unwrap();
        let comp = s.intern_type("[Ljava/lang/String;").unwrap();
        let bad = s.intern_type("Lno-semicolon").unwrap();
        assert_eq!(s.prim(int), Some(Prim::Int));
        assert!(s.is_primitive(int) && !s.is_reference(int));
        assert!(s.is_class(str_) && s.is_reference(str_));
        assert_eq!(s.array_dims(arr), 2);
        assert_eq!(s.component_type(arr), Some(comp));
        assert_eq!(s.element_type(arr), Some(str_));
        assert_eq!(s.element_type(str_), Some(str_));
        assert_eq!(s.array_of(comp), Some(arr));
        assert_eq!(s.array_of(int), None);
        assert_eq!(s.java_name(arr), "java.lang.String[][]");
        assert_eq!(s.java_name(int), "int");
        assert_eq!(s.package(str_), Some("java/lang"));
        assert_eq!(s.package(arr), None);
        assert_eq!(s.package_hint(arr), Some(PackageHint::Java));
        assert!(!s.is_valid_type(bad));
        assert_eq!(s.type_kind(bad), None);
        assert_eq!(s.java_name(bad), "Lno-semicolon");
        assert_eq!(s.lookup_type("Ljava/lang/String;"), Some(str_));
        assert_eq!(s.intern_type("I").unwrap(), int);
        let dflt = s.intern_type("LTop;").unwrap();
        assert_eq!(s.package(dflt), Some(""));
        assert_eq!(s.package_hint(dflt), None);
        let wide = s.intern_type("J").unwrap();
        assert!(s.is_wide(wide) && !s.is_wide(int));
    }

    #[test]
    fn protos_fields_and_methods_round_trip_through_descriptors() {
        let mut s = Symbols::new();
        let class = s.intern_type("Lcom/x/Y;").unwrap();
        let int = s.intern_type("I").unwrap();
        let string = s.intern_type("Ljava/lang/String;").unwrap();
        let void = s.intern_type("V").unwrap();
        let p = s.intern_proto(void, &[int, string]).unwrap();
        assert_eq!(s.intern_proto(void, &[int, string]).unwrap(), p);
        assert_ne!(s.intern_proto(void, &[string, int]).unwrap(), p);
        assert_eq!(s.string(s.proto(p).shorty), "VIL");
        assert_eq!(s.proto_descriptor(p), "(ILjava/lang/String;)V");
        assert_eq!(s.lookup_proto_desc("(ILjava/lang/String;)V"), Some(p));
        assert_eq!(s.lookup_proto_desc("(ILjava/lang/String;)"), None);
        assert_eq!(s.lookup_proto_desc("(IJ)V"), None);
        let name = s.intern_string("run").unwrap();
        let m = s.intern_method(class, name, p).unwrap();
        assert_eq!(s.intern_method(class, name, p).unwrap(), m);
        assert_eq!(
            s.method_descriptor(m),
            "Lcom/x/Y;->run(ILjava/lang/String;)V"
        );
        assert_eq!(
            s.lookup_method_desc("Lcom/x/Y;->run(ILjava/lang/String;)V"),
            Some(m)
        );
        assert_eq!(s.lookup_method(class, "run", p), Some(m));
        assert_eq!(s.lookup_method(class, "walk", p), None);
        let fname = s.intern_string("count").unwrap();
        let f = s.intern_field(class, fname, int).unwrap();
        assert_eq!(s.field_descriptor(f), "Lcom/x/Y;->count:I");
        assert_eq!(s.lookup_field_desc("Lcom/x/Y;->count:I"), Some(f));
        assert_eq!(s.lookup_field(class, "count", string), None);
        assert_eq!(s.field(f).ty, int);
        assert_eq!(s.method(m).proto, p);
        assert_eq!(s.method_ids().len(), 1);
        assert!(s.heap_bytes() > 0);
        assert!(format!("{s:?}").contains("methods: 1"));
    }

    #[test]
    fn substring_search_covers_every_string() {
        let mut s = Symbols::new();
        let a = s.intern_string("https://example.com").unwrap();
        s.intern_string("other").unwrap();
        let c = s.intern_string("see example.org").unwrap();
        assert_eq!(
            s.strings_matching("example").collect::<Vec<_>>(),
            vec![a, c]
        );
        assert_eq!(s.strings_matching("zzz").count(), 0);
    }

    #[test]
    fn strings_crafted_to_collide_are_interned_with_short_probes() {
        // Not valid MUTF-8, so each one is lossy and its bytes are kept: the
        // slowest path of the comparison, as in the review's DEX file.
        let mut s = Symbols::new();
        let mut ids = Vec::new();
        for i in 0..1u32 << 12 {
            let mut bytes = vec![0xC0; 192];
            for b in 0..12 {
                if i >> b & 1 != 0 {
                    bytes[16 * b + 7] ^= 0x80;
                    bytes[16 * b + 8] ^= 0x10;
                }
            }
            ids.push(s.intern_mutf8(&bytes).unwrap());
        }
        assert_eq!(s.string_count(), 1 << 12);
        assert_eq!(s.lossy_count(), 1 << 12);
        assert!(
            s.strings.longest_probe() < 64,
            "probe of {}",
            s.strings.longest_probe()
        );
        assert_eq!(s.lookup_mutf8(s.string_mutf8(ids[77])), Some(ids[77]));
    }

    #[test]
    #[should_panic(expected = "MethodId(3) is not an id of this program")]
    fn foreign_ids_panic_like_indexing() {
        let s = Symbols::new();
        let _ = s.method(MethodId(3));
    }

    #[test]
    fn descriptors_split_one_at_a_time() {
        assert_eq!(split_descriptor("I;"), Some(("I", ";")));
        assert_eq!(split_descriptor("[[LA;B"), Some(("[[LA;", "B")));
        assert_eq!(split_descriptor("LA"), None);
        assert_eq!(split_descriptor("Q"), None);
        assert_eq!(split_descriptor(""), None);
    }
}
