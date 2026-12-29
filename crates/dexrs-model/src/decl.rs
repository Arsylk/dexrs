//! The declarations view: what a class, method or field declares beyond
//! its descriptor, answered alike for classes the DEX entries define and
//! framework classes of a joined class set.
//!
//! For a DEX class the answers come from its winning definition and the
//! system annotations d8 and R8 write (`dalvik.annotation.InnerClass`,
//! `EnclosingClass`, `EnclosingMethod`, `MemberClasses`, `Signature`,
//! `Throws`, `MethodParameters`, `AnnotationDefault`) and from its static
//! values; for a framework class from the class set. A malformed annotation
//! is left out of the answer; nothing here fails.
//!
//! The text a declaration copies is bounded by [`MAX_DECL_TEXT`] per part,
//! whatever the input repeats: a `Signature` whose parts join to more, or
//! `MethodParameters` whose names add up to more, is malformed and left out,
//! so that a small file cannot make one answer large.

use std::collections::HashMap;

use dexrs_format::{
    AccessFlags, AnnotationSet, ClassDefItem, Dex, EncodedAnnotation, EncodedValue,
    MethodHandleIdx, Visibility,
};

use crate::classset::{SetClass, SetField, SetMethod, SetValue};
use crate::error::{Error, Result};
use crate::framework::{class_access, method_access};
use crate::ids::{DexId, FieldId, MethodHandleId, MethodId, ProtoId, StringId, TypeId};
use crate::program::{ClassDef, DexMap, FieldDef, MethodDef, Program};
use crate::resolve::{InvokeKind, Lookup};

const INNER_CLASS: &str = "Ldalvik/annotation/InnerClass;";
const ENCLOSING_CLASS: &str = "Ldalvik/annotation/EnclosingClass;";
const ENCLOSING_METHOD: &str = "Ldalvik/annotation/EnclosingMethod;";
const MEMBER_CLASSES: &str = "Ldalvik/annotation/MemberClasses;";
const SIGNATURE: &str = "Ldalvik/annotation/Signature;";
const THROWS: &str = "Ldalvik/annotation/Throws;";
const METHOD_PARAMETERS: &str = "Ldalvik/annotation/MethodParameters;";
const RECORD: &str = "Ldalvik/annotation/Record;";
const ANNOTATION_DEFAULT: &str = "Ldalvik/annotation/AnnotationDefault;";

/// The most bytes of text one part of a declaration holds: a generic
/// signature, or the parameter names of a method together. It is the limit
/// of one `CONSTANT_Utf8` of a class file, which holds the whole `Signature`
/// that d8 splits into parts; a longer one comes from no compiler.
pub const MAX_DECL_TEXT: usize = 0xFFFF;

/// A constant in program terms: a static value or annotation element of a
/// DEX file, a constant or annotation default of a class set, or an extra
/// argument of a call site. Strings, types, fields, methods and prototypes
/// are the program's ids; a framework constant's strings and types were
/// interned when the set was joined.
#[derive(Clone, Debug, PartialEq)]
pub enum ProgramValue {
    /// A `byte`.
    Byte(i8),
    /// A `short`.
    Short(i16),
    /// A `char`.
    Char(u16),
    /// An `int`.
    Int(i32),
    /// A `long`.
    Long(i64),
    /// A `float`; the bit pattern is preserved.
    Float(f32),
    /// A `double`; the bit pattern is preserved.
    Double(f64),
    /// A `boolean`.
    Boolean(bool),
    /// `null`.
    Null,
    /// A string.
    String(StringId),
    /// A class literal.
    Type(TypeId),
    /// A reflective field (DEX only).
    Field(FieldId),
    /// A reflective method (DEX only).
    Method(MethodId),
    /// An enum constant: the constant's field, whose class and type are the
    /// enum.
    Enum(FieldId),
    /// A method type constant (DEX only).
    MethodType(ProtoId),
    /// A method handle constant (DEX only).
    MethodHandle(MethodHandleId),
    /// An array.
    Array(Box<[ProgramValue]>),
    /// A nested annotation.
    Annotation(Box<ProgramAnnotation>),
}

/// An annotation value: its type and its elements in order.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgramAnnotation {
    /// The annotation type.
    pub ty: TypeId,
    /// The elements: name and value.
    pub elements: Box<[(StringId, ProgramValue)]>,
}

/// What an annotation is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Annotated {
    /// A class.
    Class(TypeId),
    /// A field, by its definition's id.
    Field(FieldId),
    /// A method or constructor, by its definition's id.
    Method(MethodId),
}

/// Where a class is declared, from its `EnclosingClass` or
/// `EnclosingMethod` annotation, or its `InnerClasses` entry in a class set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Enclosing {
    /// A top-level class, or a class whose enclosing class is not recorded.
    None,
    /// A member class, or a class declared in an initializer, of this class.
    Class(TypeId),
    /// A local or anonymous class declared in this method.
    Method(MethodId),
}

/// The declaration of a class, see [`Program::class_decl`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassDecl {
    /// The modifiers the class is declared with: for a nested class the
    /// access flags of its `InnerClass` annotation (its `InnerClasses` entry
    /// in a class set), which hold `static`, `private` and `protected`;
    /// otherwise the class's own.
    pub access: AccessFlags,
    /// The access flags of the class definition itself; for a framework
    /// class as d8 would write them, without the class file's `ACC_SUPER`.
    pub class_access: AccessFlags,
    /// Whether the class has an `InnerClass` annotation (an `InnerClasses`
    /// entry for itself): it is a member, local or anonymous class.
    pub nested: bool,
    /// The superclass.
    pub superclass: Option<TypeId>,
    /// The interfaces the class lists, in order.
    pub interfaces: Box<[TypeId]>,
    /// The generic signature, its parts joined.
    pub signature: Option<Box<str>>,
    /// Where the class is declared.
    pub enclosing: Enclosing,
    /// The simple name: the `InnerClass` name of a nested class, `None` for
    /// an anonymous one; for a top-level class the part of its binary name
    /// after the last `/`.
    pub simple_name: Option<Box<str>>,
    /// The member classes (`MemberClasses`).
    pub member_classes: Box<[TypeId]>,
}

/// One parameter of a method's `MethodParameters`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamDecl {
    /// Its name, `None` when the annotation gives none.
    pub name: Option<Box<str>>,
    /// Its access flags: `final` (0x10), `synthetic` (0x1000), `mandated`
    /// (0x8000).
    pub access: AccessFlags,
}

/// The declaration of a method, see [`Program::method_decl`].
#[derive(Clone, Debug, PartialEq)]
pub struct MethodDecl {
    /// The access flags; a constructor or class initializer has
    /// `ACC_CONSTRUCTOR` (0x10000) and a synchronized method that is not
    /// native has `ACC_DECLARED_SYNCHRONIZED` (0x20000) rather than
    /// `ACC_SYNCHRONIZED` (0x20), whichever source it comes from.
    pub access: AccessFlags,
    /// The generic signature, its parts joined.
    pub signature: Option<Box<str>>,
    /// The exceptions the method declares (`Throws`), in order.
    pub throws: Box<[TypeId]>,
    /// The parameter names and flags (`MethodParameters`), `None` when the
    /// method has none.
    pub parameters: Option<Box<[ParamDecl]>>,
    /// The default value of an annotation type's element.
    pub annotation_default: Option<ProgramValue>,
}

/// The declaration of a field, see [`Program::field_decl`].
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDecl {
    /// The access flags.
    pub access: AccessFlags,
    /// The generic signature, its parts joined.
    pub signature: Option<Box<str>>,
    /// The constant value: for a DEX class the static field's entry in the
    /// class's static values, if it has one (d8 writes explicit defaults for
    /// the fields before the last non-default one); for a framework class
    /// the `ConstantValue` attribute, typed by the field's descriptor as a
    /// DEX file types it (`boolean`, `byte`, `char` and `short` constants are
    /// not `int`s).
    pub constant: Option<ProgramValue>,
}

/// One overload of a framework method, see [`Program::framework_methods`].
#[derive(Clone, Debug, PartialEq)]
pub struct FrameworkMethod {
    /// Its method descriptor, such as `(Ljava/lang/Object;)Ljava/lang/String;`.
    pub descriptor: Box<str>,
    /// Its id, when the program references it.
    pub id: Option<MethodId>,
    /// Its declaration.
    pub decl: MethodDecl,
}

/// A signature of a class set, `None` past [`MAX_DECL_TEXT`] bytes as for
/// a DEX class.
fn set_signature(s: Option<&str>) -> Option<Box<str>> {
    s.filter(|s| s.len() <= MAX_DECL_TEXT).map(Into::into)
}

/// The `MethodParameters` of a method of a class set, `None` when it has
/// none or its names add up to more than [`MAX_DECL_TEXT`] bytes.
fn set_parameters(m: &SetMethod<'_>) -> Option<Box<[ParamDecl]>> {
    let mut text = 0usize;
    let mut out = Vec::new();
    for p in m.parameters()? {
        text = text.saturating_add(p.name.map_or(0, str::len));
        if text > MAX_DECL_TEXT {
            return None;
        }
        out.push(ParamDecl {
            name: p.name.map(Into::into),
            access: AccessFlags(p.access),
        });
    }
    Some(out.into_boxed_slice())
}

/// The simple name of top-level class `desc`: the part of its binary name
/// after the last `/`.
fn top_level_name(desc: &str) -> Option<Box<str>> {
    let name = desc.strip_prefix('L')?.strip_suffix(';')?;
    Some(name.rsplit('/').next().unwrap_or(name).into())
}

/// The annotation of type `descriptor` in `set`, `None` when it is absent
/// or the set cannot be read.
fn find<'a>(
    set: Option<&AnnotationSet<'a>>,
    dex: &Dex<'_>,
    descriptor: &str,
) -> Option<EncodedAnnotation<'a>> {
    set?.find(dex, descriptor)
        .ok()
        .flatten()
        .map(|a| a.annotation)
}

/// Element `name` of annotation `a`.
fn element<'a>(a: &EncodedAnnotation<'a>, dex: &Dex<'_>, name: &str) -> Option<EncodedValue<'a>> {
    a.element(dex, name).ok().flatten()
}

/// Whether method `md` of class `cd` may have an annotation default: an
/// abstract method of an interface (an annotation type).
fn has_default(cd: &ClassDef, md: &MethodDef) -> bool {
    md.access.is_abstract() && cd.is_interface()
}

/// The defaults of an annotation type: the value of its
/// `AnnotationDefault` annotation.
fn class_defaults<'a>(
    dex: &Dex<'_>,
    dir: &dexrs_format::AnnotationsDirectory<'a>,
) -> Option<EncodedAnnotation<'a>> {
    let class_set = dir.class_annotations().ok().flatten();
    match element(
        &find(class_set.as_ref(), dex, ANNOTATION_DEFAULT)?,
        dex,
        "value",
    ) {
        Some(EncodedValue::Annotation(defaults)) => Some(defaults),
        _ => None,
    }
}

impl Program<'_> {
    /// The text of string `idx` of entry `map`.
    fn dex_string(&self, map: &DexMap, idx: dexrs_format::StringIdx) -> Option<&str> {
        self.symbols.get_string(map.string(idx)?)
    }

    /// The parts of a `Signature` annotation, joined.
    fn signature_of(
        &self,
        dex: &Dex<'_>,
        map: &DexMap,
        set: Option<&AnnotationSet<'_>>,
    ) -> Option<Box<str>> {
        let a = find(set, dex, SIGNATURE)?;
        let EncodedValue::Array(parts) = element(&a, dex, "value")? else {
            return None;
        };
        let mut out = String::new();
        for part in &parts {
            let EncodedValue::String(s) = part.ok()? else {
                return None;
            };
            let text = self.dex_string(map, s)?;
            if out.len().saturating_add(text.len()) > MAX_DECL_TEXT {
                return None;
            }
            out.push_str(text);
        }
        Some(out.into())
    }

    /// The types of an array-of-types element.
    fn types_of(map: &DexMap, value: Option<EncodedValue<'_>>) -> Option<Box<[TypeId]>> {
        let EncodedValue::Array(items) = value? else {
            return None;
        };
        let mut out = Vec::new();
        for item in &items {
            let EncodedValue::Type(t) = item.ok()? else {
                return None;
            };
            out.push(map.ty(t)?);
        }
        Some(out.into_boxed_slice())
    }

    /// The class definition item and annotations of `def`.
    fn dex_parts<'d>(&'d self, def: &ClassDef) -> Option<(&'d Dex<'d>, &'d DexMap, ClassDefItem)> {
        let dex = self.get_dex(def.dex)?;
        let map = self.dex_map(def.dex)?;
        let item = dex.class_def(def.def_idx).ok()?;
        Some((dex, map, item))
    }

    /// The declaration of the class `ty` names: of its winning DEX
    /// definition, or of the framework class. `None` for a type that
    /// neither defines (and for a framework class before
    /// [`finish`](Self::finish)).
    #[must_use]
    pub fn class_decl(&self, ty: TypeId) -> Option<ClassDecl> {
        if let Some(def) = self.class(ty) {
            return Some(self.dex_class_decl(def));
        }
        let fw = self.fw.of(ty)?;
        let f = self.fw.get(fw)?;
        let c = self.fw_set_class(fw)?;
        Some(self.set_class_decl(&c, f.ty, f.superclass, &f.interfaces))
    }

    fn dex_class_decl(&self, def: &ClassDef) -> ClassDecl {
        let mut decl = ClassDecl {
            access: def.access,
            class_access: def.access,
            nested: false,
            superclass: def.superclass,
            interfaces: def.interfaces.iter().copied().collect(),
            signature: None,
            enclosing: Enclosing::None,
            simple_name: top_level_name(self.symbols.type_desc(def.ty)),
            member_classes: Box::default(),
        };
        let Some((dex, map, item)) = self.dex_parts(def) else {
            return decl;
        };
        let set = dex
            .annotations_directory(&item)
            .ok()
            .flatten()
            .and_then(|d| d.class_annotations().ok().flatten());
        let set = set.as_ref();
        if let Some(inner) = find(set, dex, INNER_CLASS) {
            decl.nested = true;
            if let Some(EncodedValue::Int(flags)) = element(&inner, dex, "accessFlags") {
                decl.access = AccessFlags(flags as u32);
            }
            decl.simple_name = match element(&inner, dex, "name") {
                Some(EncodedValue::String(s)) => self.dex_string(map, s).map(Into::into),
                _ => None,
            };
        }
        if let Some(a) = find(set, dex, ENCLOSING_CLASS) {
            if let Some(EncodedValue::Type(t)) = element(&a, dex, "value") {
                decl.enclosing = map.ty(t).map_or(Enclosing::None, Enclosing::Class);
            }
        } else if let Some(a) = find(set, dex, ENCLOSING_METHOD) {
            if let Some(EncodedValue::Method(m)) = element(&a, dex, "value") {
                decl.enclosing = map.method(m).map_or(Enclosing::None, Enclosing::Method);
            }
        }
        if let Some(a) = find(set, dex, MEMBER_CLASSES) {
            decl.member_classes =
                Self::types_of(map, element(&a, dex, "value")).unwrap_or_default();
        }
        decl.signature = self.signature_of(dex, map, set);
        decl
    }

    /// The types of the annotations that reflection sees on `on` itself, those of
    /// `VISIBILITY_RUNTIME`. `None` for what no DEX file defines, and when they cannot be read.
    #[must_use]
    pub fn runtime_annotations(&self, on: Annotated) -> Option<Vec<TypeId>> {
        let (_, _, map, set) = self.annotations_on(on)?;
        let mut out = Vec::new();
        for a in set.iter().flat_map(AnnotationSet::iter) {
            let a = a.ok()?;
            if a.visibility == Visibility::Runtime {
                out.push(map.ty(a.annotation.type_idx)?);
            }
        }
        Some(out)
    }

    /// The annotation of type `ty` among the [`runtime_annotations`](Self::runtime_annotations)
    /// of `on`, with the elements its item gives. `None` as there, and when there is none.
    #[must_use]
    pub fn runtime_annotation(&self, on: Annotated, ty: TypeId) -> Option<ProgramAnnotation> {
        let (id, dex, map, set) = self.annotations_on(on)?;
        for a in &set? {
            let a = a.ok()?;
            if a.visibility == Visibility::Runtime && map.ty(a.annotation.type_idx) == Some(ty) {
                let value = EncodedValue::Annotation(a.annotation);
                return match self.encoded_value(id, dex, map, value).ok()? {
                    ProgramValue::Annotation(a) => Some(*a),
                    _ => None,
                };
            }
        }
        None
    }

    /// The annotation set of `on`, if it has one, in the entry that defines it.
    #[allow(clippy::type_complexity, reason = "the parts of one entry")]
    fn annotations_on(
        &self,
        on: Annotated,
    ) -> Option<(DexId, &Dex<'_>, &DexMap, Option<AnnotationSet<'_>>)> {
        let cd = match on {
            Annotated::Class(ty) => self.class(ty)?,
            Annotated::Field(f) => self.field_def(f)?.0,
            Annotated::Method(m) => self.method_def(m)?.0,
        };
        let (dex, map, item) = self.dex_parts(cd)?;
        let set = match (dex.annotations_directory(&item).ok()?, on) {
            (None, _) => None,
            (Some(dir), Annotated::Class(_)) => dir.class_annotations().ok()?,
            (Some(dir), Annotated::Field(f)) => {
                let mut own = None;
                for entry in dir.field_annotations() {
                    let (idx, set) = entry.ok()?;
                    if map.field(idx) == Some(f) {
                        own = Some(set);
                        break;
                    }
                }
                own
            }
            (Some(dir), Annotated::Method(m)) => {
                let (cd, i) = self.method_def(m)?;
                dir.method_annotation_set(cd.methods.get(i)?.idx).ok()?
            }
        };
        Some((cd.dex, dex, map, set))
    }

    /// Whether class `ty` is a record as `Class.isRecord()` tells it: a final subclass of
    /// `java.lang.Record` with the annotation that lists its components. Records that d8
    /// rewrote for older releases are not.
    #[must_use]
    pub fn is_record(&self, ty: TypeId) -> bool {
        let Some(def) = self.class(ty).filter(|c| c.access.is_final()) else {
            return false;
        };
        let extends = def.superclass.map(|s| self.symbols.type_desc(s));
        extends == Some("Ljava/lang/Record;")
            && self
                .annotations_on(Annotated::Class(ty))
                .is_some_and(|(_, dex, _, set)| find(set.as_ref(), dex, RECORD).is_some())
    }

    fn set_class_decl(
        &self,
        c: &SetClass<'_>,
        ty: TypeId,
        superclass: Option<TypeId>,
        interfaces: &[TypeId],
    ) -> ClassDecl {
        let s = &self.symbols;
        let inner = c.inner();
        let access = class_access(c);
        ClassDecl {
            access: inner.map_or(access, |i| AccessFlags(i.access)),
            class_access: access,
            nested: inner.is_some(),
            superclass,
            interfaces: interfaces.into(),
            signature: set_signature(c.signature()),
            enclosing: inner
                .and_then(|i| i.outer)
                .and_then(|o| s.lookup_type(o))
                .map_or(Enclosing::None, Enclosing::Class),
            simple_name: match inner {
                Some(i) => i.name.map(Into::into),
                None => top_level_name(s.type_desc(ty)),
            },
            member_classes: c
                .member_classes()
                .filter_map(|t| s.lookup_type(t))
                .collect(),
        }
    }

    /// The declaration of method `m`: from the winning DEX definition that
    /// declares it, or from the framework class of its class. `None` when
    /// neither declares it.
    #[must_use]
    pub fn method_decl(&self, m: MethodId) -> Option<MethodDecl> {
        if let Some((cd, i)) = self.method_def(m) {
            return Some(self.dex_method_decl(cd, cd.methods.get(i)?));
        }
        let sym = self.symbols.get_method(m)?;
        let fw = self.fw.of(sym.class)?;
        let def = self.fw_method(fw, sym.name, sym.proto)?;
        Some(self.set_method_decl(&self.set_method(def)?))
    }

    fn dex_method_decl(&self, cd: &ClassDef, md: &MethodDef) -> MethodDecl {
        let Some((dex, map, item)) = self.dex_parts(cd) else {
            return Self::bare_method_decl(md);
        };
        let Some(dir) = dex.annotations_directory(&item).ok().flatten() else {
            return Self::bare_method_decl(md);
        };
        let set = dir.method_annotation_set(md.idx).ok().flatten();
        let default = if has_default(cd, md) {
            class_defaults(dex, &dir).and_then(|defaults| {
                let sym = self.symbols.get_method(md.id)?;
                element(&defaults, dex, self.symbols.get_string(sym.name)?)
            })
        } else {
            None
        };
        self.dex_method_decl_of(cd.dex, dex, map, md, set.as_ref(), default)
    }

    /// A method's declaration without annotations.
    fn bare_method_decl(md: &MethodDef) -> MethodDecl {
        MethodDecl {
            access: md.access,
            signature: None,
            throws: Box::default(),
            parameters: None,
            annotation_default: None,
        }
    }

    /// The declaration of method `md` of entry `id` from its annotation set
    /// and its annotation default, found by the caller.
    fn dex_method_decl_of(
        &self,
        id: DexId,
        dex: &Dex<'_>,
        map: &DexMap,
        md: &MethodDef,
        set: Option<&AnnotationSet<'_>>,
        default: Option<EncodedValue<'_>>,
    ) -> MethodDecl {
        let mut decl = Self::bare_method_decl(md);
        decl.signature = self.signature_of(dex, map, set);
        if let Some(a) = find(set, dex, THROWS) {
            decl.throws = Self::types_of(map, element(&a, dex, "value")).unwrap_or_default();
        }
        if let Some(a) = find(set, dex, METHOD_PARAMETERS) {
            decl.parameters = self.dex_parameters(dex, map, &a);
        }
        decl.annotation_default = default.and_then(|v| self.encoded_value(id, dex, map, v).ok());
        decl
    }

    /// The declarations of the methods of the winning DEX definition of
    /// `ty`, in [`ClassDef::methods`] order: for each listing what
    /// [`method_decl`](Self::method_decl) gives for its method (on an entry
    /// whose strings are distinct, as every compiler writes them; elements
    /// are matched by string id rather than by text). The class's
    /// annotations directory and annotation defaults are decoded once rather
    /// than once per method, so that describing every method of a class
    /// takes time linear in the class. `None` when no DEX entry defines
    /// `ty` (a framework class's methods are looked up by binary search).
    #[must_use]
    pub fn method_decls(&self, ty: TypeId) -> Option<Box<[MethodDecl]>> {
        let cd = self.class(ty)?;
        let bare = || cd.methods.iter().map(Self::bare_method_decl).collect();
        let Some((dex, map, item)) = self.dex_parts(cd) else {
            return Some(bare());
        };
        let Some(dir) = dex.annotations_directory(&item).ok().flatten() else {
            return Some(bare());
        };
        // As `method_annotation_set` finds them: the first entry of each
        // method, up to the first entry that cannot be read.
        let mut sets = HashMap::new();
        for entry in dir.method_annotations() {
            let Ok((idx, set)) = entry else {
                break;
            };
            sets.entry(idx).or_insert(set);
        }
        // As `element` finds them: the first element of each name, up to
        // the first one that cannot be read.
        let mut defaults = HashMap::new();
        if cd.methods.iter().any(|md| has_default(cd, md)) {
            if let Some(a) = class_defaults(dex, &dir) {
                for e in a.elements() {
                    let Ok(e) = e else {
                        break;
                    };
                    // An index past the table is the error `element` stops at.
                    let Some(name) = map.string(e.name) else {
                        break;
                    };
                    defaults.entry(name).or_insert(e.value);
                }
            }
        }
        let decls = cd.methods.iter().map(|md| {
            let default = if has_default(cd, md) {
                self.symbols
                    .get_method(md.id)
                    .filter(|sym| self.symbols.get_string(sym.name).is_some())
                    .and_then(|sym| defaults.get(&sym.name).copied())
            } else {
                None
            };
            self.dex_method_decl_of(cd.dex, dex, map, md, sets.get(&md.idx), default)
        });
        Some(decls.collect())
    }

    /// The parameters of a `MethodParameters` annotation; `None` when its
    /// two arrays are malformed or of different lengths, or its names add up
    /// to more than [`MAX_DECL_TEXT`] bytes.
    fn dex_parameters(
        &self,
        dex: &Dex<'_>,
        map: &DexMap,
        a: &EncodedAnnotation<'_>,
    ) -> Option<Box<[ParamDecl]>> {
        let (Some(EncodedValue::Array(names)), Some(EncodedValue::Array(flags))) =
            (element(a, dex, "names"), element(a, dex, "accessFlags"))
        else {
            return None;
        };
        if names.len() != flags.len() {
            return None;
        }
        let mut out = Vec::new();
        let mut text = 0usize;
        for (name, flag) in names.iter().zip(flags.iter()) {
            let name = match name.ok()? {
                EncodedValue::String(s) => {
                    let name = self.dex_string(map, s)?;
                    text = text.saturating_add(name.len());
                    if text > MAX_DECL_TEXT {
                        return None;
                    }
                    Some(name.into())
                }
                EncodedValue::Null => None,
                _ => return None,
            };
            let EncodedValue::Int(flag) = flag.ok()? else {
                return None;
            };
            out.push(ParamDecl {
                name,
                access: AccessFlags(flag as u32),
            });
        }
        Some(out.into_boxed_slice())
    }

    fn set_method_decl(&self, m: &SetMethod<'_>) -> MethodDecl {
        let s = &self.symbols;
        MethodDecl {
            access: method_access(m),
            signature: set_signature(m.signature()),
            throws: m.exceptions().filter_map(|t| s.lookup_type(t)).collect(),
            parameters: set_parameters(m),
            annotation_default: m.annotation_default().and_then(|v| self.set_value(&v)),
        }
    }

    /// The declaration of field `f`: from the winning DEX definition that
    /// declares it, or from the framework class of its class. `None` when
    /// neither declares it.
    #[must_use]
    pub fn field_decl(&self, f: FieldId) -> Option<FieldDecl> {
        if let Some((cd, i)) = self.field_def(f) {
            return Some(self.dex_field_decl(cd, cd.fields.get(i)?));
        }
        let sym = self.symbols.get_field(f)?;
        let fw = self.fw.of(sym.class)?;
        let def = self.fw_field(fw, sym.name, sym.ty)?;
        Some(self.set_field_decl(&self.set_field(def)?))
    }

    fn dex_field_decl(&self, cd: &ClassDef, fd: &FieldDef) -> FieldDecl {
        let Some((dex, map, item)) = self.dex_parts(cd) else {
            return Self::bare_field_decl(fd);
        };
        let set = dex
            .annotations_directory(&item)
            .ok()
            .flatten()
            .and_then(|dir| {
                dir.field_annotations().find_map(|entry| match entry {
                    Ok((idx, set)) if map.field(idx) == Some(fd.id) => Some(set),
                    _ => None,
                })
            });
        let value = if fd.is_static {
            dex.static_values(&item)
                .ok()
                .flatten()
                .and_then(|values| values.iter().nth(fd.index_in_class_data as usize))
                .and_then(std::result::Result::ok)
        } else {
            None
        };
        self.dex_field_decl_of(cd.dex, dex, map, fd, set.as_ref(), value)
    }

    /// A field's declaration without annotations or constant.
    fn bare_field_decl(fd: &FieldDef) -> FieldDecl {
        FieldDecl {
            access: fd.access,
            signature: None,
            constant: None,
        }
    }

    /// The declaration of field `fd` of entry `id` from its annotation set
    /// and its static value, found by the caller.
    fn dex_field_decl_of(
        &self,
        id: DexId,
        dex: &Dex<'_>,
        map: &DexMap,
        fd: &FieldDef,
        set: Option<&AnnotationSet<'_>>,
        value: Option<EncodedValue<'_>>,
    ) -> FieldDecl {
        FieldDecl {
            access: fd.access,
            signature: self.signature_of(dex, map, set),
            constant: value.and_then(|v| self.encoded_value(id, dex, map, v).ok()),
        }
    }

    /// The declarations of the fields of the winning DEX definition of
    /// `ty`, in [`ClassDef::fields`] order: for each listing what
    /// [`field_decl`](Self::field_decl) gives for its field, the static
    /// value at the listing's position included. The class's static values
    /// and annotations directory are decoded once rather than once per
    /// field, so that describing every field of a class takes time linear in
    /// the class. `None` when no DEX entry defines `ty`.
    #[must_use]
    pub fn field_decls(&self, ty: TypeId) -> Option<Box<[FieldDecl]>> {
        let cd = self.class(ty)?;
        let Some((dex, map, item)) = self.dex_parts(cd) else {
            return Some(cd.fields.iter().map(Self::bare_field_decl).collect());
        };
        // As the field's lookup finds them: the first readable entry of
        // each field, past entries that cannot be read.
        let mut sets = HashMap::new();
        if let Some(dir) = dex.annotations_directory(&item).ok().flatten() {
            for (idx, set) in dir.field_annotations().flatten() {
                if let Some(f) = map.field(idx) {
                    sets.entry(f).or_insert(set);
                }
            }
        }
        // The static values up to the last static listing, a value that
        // cannot be read ending them.
        let statics = cd.fields.iter().filter(|f| f.is_static).count();
        let values: Vec<Option<EncodedValue<'_>>> = dex
            .static_values(&item)
            .ok()
            .flatten()
            .map(|values| {
                values
                    .iter()
                    .take(statics)
                    .map(std::result::Result::ok)
                    .collect()
            })
            .unwrap_or_default();
        let decls = cd.fields.iter().map(|fd| {
            let value = if fd.is_static {
                values
                    .get(fd.index_in_class_data as usize)
                    .copied()
                    .flatten()
            } else {
                None
            };
            self.dex_field_decl_of(cd.dex, dex, map, fd, sets.get(&fd.id), value)
        });
        Some(decls.collect())
    }

    fn set_field_decl(&self, f: &SetField<'_>) -> FieldDecl {
        let constant = f.constant().map(|v| match (f.descriptor(), v) {
            ("Z", SetValue::Int(x)) => SetValue::Boolean(x != 0),
            ("B", SetValue::Int(x)) => SetValue::Byte(x as i8),
            ("C", SetValue::Int(x)) => SetValue::Char(x as u16),
            ("S", SetValue::Int(x)) => SetValue::Short(x as i16),
            (_, v) => v,
        });
        FieldDecl {
            access: AccessFlags(f.access()),
            signature: set_signature(f.signature()),
            constant: constant.and_then(|v| self.set_value(&v)),
        }
    }

    /// The methods named `name` that framework class `ty` declares: an
    /// overload set, each with its descriptor as text and its declaration.
    /// Interns nothing; empty when `ty` is not a framework class (a class a
    /// DEX entry defines is not one, even when the set lists it).
    #[must_use]
    pub fn framework_methods(&self, ty: TypeId, name: &str) -> Vec<FrameworkMethod> {
        let Some(c) = self.fw_class_of(ty) else {
            return Vec::new();
        };
        let name_id = self.symbols.lookup_string(name);
        c.methods_named(name)
            .map(|m| FrameworkMethod {
                descriptor: m.descriptor().into(),
                id: name_id.and_then(|n| {
                    let proto = self.symbols.lookup_proto_desc(m.descriptor())?;
                    self.symbols.find_method(ty, n, proto)
                }),
                decl: self.set_method_decl(&m),
            })
            .collect()
    }

    /// The declaration [`resolve_method`](Self::resolve_method) found, in a
    /// DEX entry of any role or in a framework class: the type of the class
    /// that declares it and its declaration.
    #[must_use]
    pub fn resolve_method_decl(
        &self,
        m: MethodId,
        kind: InvokeKind,
    ) -> Option<(TypeId, MethodDecl)> {
        let Lookup::Found { node, def } = self.method_lookup(m, kind) else {
            return None;
        };
        let nodes = self.nodes();
        if let Some(cd) = nodes.def(node) {
            return Some((cd.ty, self.dex_method_decl(cd, cd.methods.get(def)?)));
        }
        let ty = nodes.fw(node)?.ty;
        let m = self.set_method(u32::try_from(def).ok()?)?;
        Some((ty, self.set_method_decl(&m)))
    }

    /// The declaration [`resolve_field`](Self::resolve_field) found, in a DEX
    /// entry of any role or in a framework class: the type of the class that
    /// declares it and its declaration.
    #[must_use]
    pub fn resolve_field_decl(&self, f: FieldId) -> Option<(TypeId, FieldDecl)> {
        let Lookup::Found { node, def } = self.field_lookup(f) else {
            return None;
        };
        let nodes = self.nodes();
        if let Some(cd) = nodes.def(node) {
            return Some((cd.ty, self.dex_field_decl(cd, cd.fields.get(def)?)));
        }
        let fw = nodes.fw(node)?;
        let field = self.set_field(u32::try_from(def).ok()?)?;
        Some((fw.ty, self.set_field_decl(&field)))
    }

    /// A value of a class set in program ids, which the join interned.
    fn set_value(&self, v: &SetValue) -> Option<ProgramValue> {
        let s = &self.symbols;
        Some(match v {
            SetValue::Byte(x) => ProgramValue::Byte(*x),
            SetValue::Char(x) => ProgramValue::Char(*x),
            SetValue::Double(x) => ProgramValue::Double(*x),
            SetValue::Float(x) => ProgramValue::Float(*x),
            SetValue::Int(x) => ProgramValue::Int(*x),
            SetValue::Long(x) => ProgramValue::Long(*x),
            SetValue::Short(x) => ProgramValue::Short(*x),
            SetValue::Boolean(x) => ProgramValue::Boolean(*x),
            SetValue::String(x) => ProgramValue::String(s.lookup_string(x)?),
            SetValue::Class(d) => ProgramValue::Type(s.lookup_type(d)?),
            SetValue::Enum { ty, name } => {
                let t = s.lookup_type(ty)?;
                ProgramValue::Enum(s.find_field(t, s.lookup_string(name)?, t)?)
            }
            SetValue::Annotation { ty, elements } => {
                let elements = elements
                    .iter()
                    .map(|(n, v)| Some((s.lookup_string(n)?, self.set_value(v)?)))
                    .collect::<Option<_>>()?;
                ProgramValue::Annotation(Box::new(ProgramAnnotation {
                    ty: s.lookup_type(ty)?,
                    elements,
                }))
            }
            SetValue::Array(items) => ProgramValue::Array(
                items
                    .iter()
                    .map(|v| self.set_value(v))
                    .collect::<Option<_>>()?,
            ),
        })
    }

    /// An encoded value of entry `id` in program ids. The format reader
    /// bounds how deep arrays and annotations nest, and so this recursion.
    pub(crate) fn encoded_value(
        &self,
        id: DexId,
        dex: &Dex<'_>,
        map: &DexMap,
        v: EncodedValue<'_>,
    ) -> Result<ProgramValue> {
        let bad = |what: &'static str, index: u32| Error::BadItem {
            dex: id,
            what,
            index,
        };
        let format = |source: dexrs_format::Error| Error::Format {
            dex: id,
            name: self
                .dex_info(id)
                .map_or_else(|| "?".into(), |i| i.name.clone()),
            source,
        };
        Ok(match v {
            EncodedValue::Byte(x) => ProgramValue::Byte(x),
            EncodedValue::Short(x) => ProgramValue::Short(x),
            EncodedValue::Char(x) => ProgramValue::Char(x),
            EncodedValue::Int(x) => ProgramValue::Int(x),
            EncodedValue::Long(x) => ProgramValue::Long(x),
            EncodedValue::Float(x) => ProgramValue::Float(x),
            EncodedValue::Double(x) => ProgramValue::Double(x),
            EncodedValue::Boolean(x) => ProgramValue::Boolean(x),
            EncodedValue::Null => ProgramValue::Null,
            EncodedValue::String(s) => {
                ProgramValue::String(map.string(s).ok_or_else(|| bad("string index", s.0))?)
            }
            EncodedValue::Type(t) => {
                ProgramValue::Type(map.ty(t).ok_or_else(|| bad("type index", t.0))?)
            }
            EncodedValue::Field(f) => {
                ProgramValue::Field(map.field(f).ok_or_else(|| bad("field index", f.0))?)
            }
            EncodedValue::Enum(f) => {
                ProgramValue::Enum(map.field(f).ok_or_else(|| bad("field index", f.0))?)
            }
            EncodedValue::Method(m) => {
                ProgramValue::Method(map.method(m).ok_or_else(|| bad("method index", m.0))?)
            }
            EncodedValue::MethodType(p) => {
                ProgramValue::MethodType(map.proto(p).ok_or_else(|| bad("proto index", p.0))?)
            }
            EncodedValue::MethodHandle(h) => ProgramValue::MethodHandle(handle_id(id, dex, h)?),
            EncodedValue::Array(items) => {
                let mut out = Vec::new();
                for item in &items {
                    out.push(self.encoded_value(id, dex, map, item.map_err(format)?)?);
                }
                ProgramValue::Array(out.into_boxed_slice())
            }
            EncodedValue::Annotation(a) => {
                let ty = map
                    .ty(a.type_idx)
                    .ok_or_else(|| bad("type index", a.type_idx.0))?;
                let mut elements = Vec::new();
                for e in a.elements() {
                    let e = e.map_err(format)?;
                    let name = map
                        .string(e.name)
                        .ok_or_else(|| bad("string index", e.name.0))?;
                    elements.push((name, self.encoded_value(id, dex, map, e.value)?));
                }
                ProgramValue::Annotation(Box::new(ProgramAnnotation {
                    ty,
                    elements: elements.into_boxed_slice(),
                }))
            }
        })
    }
}

/// The id of method handle `h` of entry `id`, checked against its table.
pub(crate) fn handle_id(id: DexId, dex: &Dex<'_>, h: MethodHandleIdx) -> Result<MethodHandleId> {
    if h.0 < dex.method_handles().len() {
        Ok(MethodHandleId { dex: id, index: h })
    } else {
        Err(Error::BadItem {
            dex: id,
            what: "method handle index",
            index: h.0,
        })
    }
}
