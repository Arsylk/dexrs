//! The metadata index of `docs/KOTLIN.md` §2.1: every class's decoded `kotlin.Metadata`, and
//! for every method and field the metadata declaration that names it by its JVM signature.

use std::collections::BTreeMap;

use dexrs_ir::InvokeKind;
use dexrs_model::{ClassDef, ClassId, FieldId, MethodId, Program, TypeId};
use rayon::prelude::*;

use crate::error::Error;
use crate::km::{
    JvmFieldSignature, JvmMethodSignature, KmClassKind, KmFunction, KmProperty, KmType,
};
use crate::metadata::{KotlinClassMetadata, KotlinMetadata};

/// What one class's `kotlin.Metadata` gave.
#[derive(Clone, Debug, PartialEq)]
pub enum ClassMeta {
    /// The annotation decoded.
    Decoded(Box<KotlinClassMetadata>),
    /// The annotation is present and failed to decode; such a class counts as having no
    /// metadata (§2.1).
    Failed(Error),
}

/// Which declaration of a class's metadata names a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemberDeclKind {
    /// `functions[i]` of the class or package (for a lambda class, its one function, `0`).
    Function(u32),
    /// `constructors[i]` of the class.
    Constructor(u32),
    /// The getter of `properties[i]`.
    Getter(u32),
    /// The setter of `properties[i]`.
    Setter(u32),
    /// The backing field of `properties[i]`.
    Field(u32),
    /// The synthetic `$annotations` method of `properties[i]`.
    Annotations(u32),
    /// The synthetic `$delegate` method of `properties[i]`.
    Delegate(u32),
}

/// A metadata declaration that names a member: the class whose metadata holds it and which
/// declaration it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberDecl {
    /// The class whose metadata declares the member.
    pub class: ClassId,
    /// The declaration.
    pub kind: MemberDeclKind,
}

/// The decoded metadata of every program class and the member-to-declaration maps.
#[derive(Clone, Debug, Default)]
pub struct MetadataIndex {
    classes: BTreeMap<ClassId, ClassMeta>,
    methods: BTreeMap<MethodId, MemberDecl>,
    fields: BTreeMap<FieldId, MemberDecl>,
    ambiguous_methods: Vec<MethodId>,
    ambiguous_fields: Vec<FieldId>,
    /// Declarations whose JVM signature resolves to no member (R8 removed it, §4.11).
    without_code: Vec<(MemberDecl, Box<str>)>,
    errors: BTreeMap<String, u64>,
    /// Precomputed sorted, deduplicated Kotlin extension property names declared in
    /// `FileFacade` / `MultiFileClassPart` classes, keyed by descriptor package prefix
    /// (`type_desc.rsplit_once('/').map_or("", |(p, _)| p)`).
    facade_ext_props_by_pkg: BTreeMap<Box<str>, Vec<Box<str>>>,
    /// The facade class of each multi-file part whose facade the program holds.
    part_facades: BTreeMap<ClassId, TypeId>,
    /// The underlying type of each value class, as its metadata gives it.
    value_classes: BTreeMap<TypeId, KmType>,
}

impl MetadataIndex {
    /// The facade class (k = 4) of multi-file part `part`, when the program holds it.
    #[must_use]
    pub fn facade_of_part(&self, part: ClassId) -> Option<TypeId> {
        self.part_facades.get(&part).copied()
    }

    /// The program's value classes with their underlying types.
    #[must_use]
    pub(crate) const fn value_classes(&self) -> &BTreeMap<TypeId, KmType> {
        &self.value_classes
    }

    /// The decoded metadata of `class`, `None` when it has none or it failed to decode.
    #[must_use]
    pub fn metadata(&self, class: ClassId) -> Option<&KotlinClassMetadata> {
        match self.classes.get(&class)? {
            ClassMeta::Decoded(m) => Some(m),
            ClassMeta::Failed(_) => None,
        }
    }

    /// Whether `class` passes `docs/KOTLIN.md` §1.2's metadata test: a `kotlin.Metadata` that
    /// decodes without error (so with a version the decoder reads) and has kind 1 to 5.
    #[must_use]
    pub fn is_kotlin_class(&self, class: ClassId) -> bool {
        self.metadata(class)
            .is_some_and(|m| !matches!(m.metadata, KotlinMetadata::Unknown))
    }

    /// The decode error of `class`'s metadata, when it has an annotation that failed.
    #[must_use]
    pub fn error(&self, class: ClassId) -> Option<&Error> {
        match self.classes.get(&class)? {
            ClassMeta::Failed(e) => Some(e),
            ClassMeta::Decoded(_) => None,
        }
    }

    /// Every class with a `kotlin.Metadata` annotation, decoded or not, in id order.
    pub fn classes(&self) -> impl Iterator<Item = (ClassId, &ClassMeta)> {
        self.classes.iter().map(|(c, m)| (*c, m))
    }

    /// The declaration naming method `m`, `None` when none does or two do.
    #[must_use]
    pub fn method(&self, m: MethodId) -> Option<MemberDecl> {
        self.methods.get(&m).copied()
    }

    /// The declaration naming field `f`, `None` when none does or two do.
    #[must_use]
    pub fn field(&self, f: FieldId) -> Option<MemberDecl> {
        self.fields.get(&f).copied()
    }

    /// The methods two declarations named (reported; unusable for both), in id order.
    #[must_use]
    pub fn ambiguous_methods(&self) -> &[MethodId] {
        &self.ambiguous_methods
    }

    /// The fields two declarations named, in id order.
    #[must_use]
    pub fn ambiguous_fields(&self) -> &[FieldId] {
        &self.ambiguous_fields
    }

    /// The declarations without code: each with the JVM signature that resolved to no
    /// member, in class order.
    #[must_use]
    pub fn without_code(&self) -> &[(MemberDecl, Box<str>)] {
        &self.without_code
    }

    /// Decode errors counted by kind (the error's variant name), in name order.
    #[must_use]
    pub fn errors(&self) -> &BTreeMap<String, u64> {
        &self.errors
    }

    /// The class kind of `class` by its metadata (`KmClass` flags), when it has class
    /// metadata.
    #[must_use]
    pub fn class_kind(&self, class: ClassId) -> Option<KmClassKind> {
        match &self.metadata(class)?.metadata {
            KotlinMetadata::Class(c) => c.flags.kind(),
            _ => None,
        }
    }

    /// The function `decl` names, when it is a function declaration.
    #[must_use]
    pub fn function(&self, decl: MemberDecl) -> Option<&KmFunction> {
        let MemberDeclKind::Function(i) = decl.kind else {
            return None;
        };
        match &self.metadata(decl.class)?.metadata {
            KotlinMetadata::Class(c) => c.functions.get(i as usize),
            KotlinMetadata::FileFacade(p)
            | KotlinMetadata::MultiFileClassPart { package: p, .. } => p.functions.get(i as usize),
            KotlinMetadata::SyntheticClass(Some(l)) if i == 0 => Some(&l.function),
            _ => None,
        }
    }

    /// The property `decl` belongs to, when it is a property accessor, field or synthetic
    /// method.
    #[must_use]
    pub fn property(&self, decl: MemberDecl) -> Option<&KmProperty> {
        let i = match decl.kind {
            MemberDeclKind::Getter(i)
            | MemberDeclKind::Setter(i)
            | MemberDeclKind::Field(i)
            | MemberDeclKind::Annotations(i)
            | MemberDeclKind::Delegate(i) => i,
            MemberDeclKind::Function(_) | MemberDeclKind::Constructor(_) => return None,
        };
        properties(&self.metadata(decl.class)?.metadata).get(i as usize)
    }

    /// Extension property names declared in Kotlin `FileFacade` / `MultiFileClassPart` classes
    /// of package `pkg` (keyed by `type_desc.rsplit_once('/').map_or("", |(p, _)| p)`), sorted
    /// and deduplicated.
    #[must_use]
    pub fn facade_ext_props_in_package(&self, pkg: &str) -> &[Box<str>] {
        self.facade_ext_props_by_pkg
            .get(pkg)
            .map_or(&[], Vec::as_slice)
    }
}

/// The properties a metadata declares.
pub(crate) fn properties(m: &KotlinMetadata) -> &[KmProperty] {
    match m {
        KotlinMetadata::Class(c) => &c.properties,
        KotlinMetadata::FileFacade(p) | KotlinMetadata::MultiFileClassPart { package: p, .. } => {
            &p.properties
        }
        _ => &[],
    }
}

/// The functions a metadata declares.
pub(crate) fn functions(m: &KotlinMetadata) -> &[KmFunction] {
    match m {
        KotlinMetadata::Class(c) => &c.functions,
        KotlinMetadata::FileFacade(p) | KotlinMetadata::MultiFileClassPart { package: p, .. } => {
            &p.functions
        }
        KotlinMetadata::SyntheticClass(Some(l)) => std::slice::from_ref(&l.function),
        _ => &[],
    }
}

/// Reads one class's metadata; `None` when it has no annotation.
fn read_class(program: &Program<'_>, def: &ClassDef) -> Option<ClassMeta> {
    let dex = program.get_dex(def.dex)?;
    let item = dex.class_def(def.def_idx).ok()?;
    match crate::dex::read_header(dex, &item) {
        Ok(None) => None,
        Ok(Some(h)) => Some(match h.decode() {
            Ok(m) => ClassMeta::Decoded(Box::new(m)),
            Err(e) => ClassMeta::Failed(e),
        }),
        Err(e) => Some(ClassMeta::Failed(e)),
    }
}

/// The method of `class` (its own definition) with JVM signature `sig`.
fn own_method(program: &Program<'_>, class: TypeId, sig: &JvmMethodSignature) -> Option<MethodId> {
    let s = program.symbols();
    let proto = s.lookup_proto_desc(&sig.descriptor)?;
    let m = s.lookup_method(class, &sig.name, proto)?;
    let (def, _) = program.method_def(m)?;
    (def.ty == class).then_some(m)
}

/// The method the program calls as `facade`'s, a multi-file facade, for the declaration of
/// part `part` with signature `sig`: the facade's own forwarder or, where the facade extends its
/// parts (`-Xmultifile-parts-inherit`, as kotlinc compiles the standard library), the reference
/// that finds the part's method through the superclass chain.
fn facade_method(
    program: &Program<'_>,
    facade: TypeId,
    part: ClassId,
    sig: &JvmMethodSignature,
) -> Option<MethodId> {
    own_method(program, facade, sig).or_else(|| {
        let s = program.symbols();
        let m = s.lookup_method(facade, &sig.name, s.lookup_proto_desc(&sig.descriptor)?)?;
        let (found, _) = program.resolve_method_def(m, InvokeKind::Static)?;
        (found == part).then_some(m)
    })
}

/// The field of `class` (its own definition) with JVM signature `sig`.
fn own_field(program: &Program<'_>, class: TypeId, sig: &JvmFieldSignature) -> Option<FieldId> {
    let s = program.symbols();
    let ty = s.lookup_type(&sig.descriptor)?;
    let f = s.lookup_field(class, &sig.name, ty)?;
    let (def, _) = program.field_def(f)?;
    (def.ty == class).then_some(f)
}

/// The member a declaration's signature names, looked up in the declaring class and then in
/// `extra` (a companion's outer class, which holds its properties' moved fields).
#[derive(Default)]
struct Collector {
    methods: Vec<(MethodId, MemberDecl)>,
    fields: Vec<(FieldId, MemberDecl)>,
    missing: Vec<(MemberDecl, Box<str>)>,
}

impl Collector {
    fn method(
        &mut self,
        program: &Program<'_>,
        classes: &[TypeId],
        decl: MemberDecl,
        sig: Option<&JvmMethodSignature>,
    ) {
        let Some(sig) = sig else { return };
        match classes.iter().find_map(|&c| own_method(program, c, sig)) {
            Some(m) => self.methods.push((m, decl)),
            None => self.missing.push((decl, sig.to_string().into())),
        }
    }

    fn field(
        &mut self,
        program: &Program<'_>,
        classes: &[TypeId],
        decl: MemberDecl,
        sig: Option<&JvmFieldSignature>,
    ) {
        let Some(sig) = sig else { return };
        match classes.iter().find_map(|&c| own_field(program, c, sig)) {
            Some(f) => self.fields.push((f, decl)),
            None => self.missing.push((decl, sig.to_string().into())),
        }
    }
}

/// Builds the index: every class's metadata in parallel, merged in `ClassId` order, then the
/// member maps.
pub(crate) fn build(program: &Program<'_>) -> MetadataIndex {
    let defs: Vec<&ClassDef> = program.classes().collect();
    let read: Vec<(ClassId, ClassMeta)> = defs
        .par_iter()
        .filter_map(|d| read_class(program, d).map(|m| (d.id, m)))
        .collect();
    let mut index = MetadataIndex::default();
    for (c, m) in read {
        if let ClassMeta::Failed(e) = &m {
            *index.errors.entry(error_kind(e)).or_insert(0) += 1;
        }
        if let ClassMeta::Decoded(d) = &m {
            if let (KotlinMetadata::Class(k), Some(def)) = (&d.metadata, program.get_class_by_id(c))
            {
                if let (true, Some(under)) = (k.flags.is_value(), &k.inline_class_underlying_type) {
                    index.value_classes.insert(def.ty, under.clone());
                }
            }
        }
        index.classes.insert(c, m);
    }
    // Companions: the outer class of each companion named by an outer's metadata.
    let mut companion_outer: BTreeMap<ClassId, TypeId> = BTreeMap::new();
    for (c, m) in &index.classes {
        let ClassMeta::Decoded(m) = m else { continue };
        let KotlinMetadata::Class(k) = &m.metadata else {
            continue;
        };
        let Some(name) = &k.companion_object else {
            continue;
        };
        let Some(def) = program.get_class_by_id(*c) else {
            continue;
        };
        let outer = program.symbols().type_desc(def.ty);
        let Some(stem) = outer.strip_suffix(';') else {
            continue;
        };
        let desc = format!("{stem}${name};");
        if let Some(cid) = program
            .symbols()
            .lookup_type(&desc)
            .and_then(|t| program.class_id(t))
        {
            companion_outer.insert(cid, def.ty);
        }
    }
    // Multi-file class facades (k = 4): map each k = 5 part to its same-package k = 4 facade
    // `TypeId` so calls targeting the facade class resolve to the part's `MemberDecl`.
    let mut part_facade: BTreeMap<ClassId, TypeId> = BTreeMap::new();
    for (&c, m) in &index.classes {
        let ClassMeta::Decoded(m) = m else { continue };
        let KotlinMetadata::MultiFileClassPart {
            facade_class_name, ..
        } = &m.metadata
        else {
            continue;
        };
        let Some(part_def) = program.get_class_by_id(c) else {
            continue;
        };
        let facade_desc = format!("L{facade_class_name};");
        let Some(facade_ty) = program.symbols().lookup_type(&facade_desc) else {
            continue;
        };
        let Some(facade_cid) = program.class_id(facade_ty) else {
            continue;
        };
        if !matches!(
            index.metadata(facade_cid).map(|fm| &fm.metadata),
            Some(KotlinMetadata::MultiFileClassFacade(_))
        ) {
            continue;
        }
        let part_pkg = desc_package(program.symbols().type_desc(part_def.ty));
        let facade_pkg = desc_package(&facade_desc);
        if part_pkg == facade_pkg {
            part_facade.insert(c, facade_ty);
        }
    }

    // R8 renames the part names a facade lists and leaves the facade name of the parts, so a
    // part whose named facade is not found belongs to the one facade of its package listing it.
    let mut listed: BTreeMap<ClassId, Option<TypeId>> = BTreeMap::new();
    for (&c, m) in &index.classes {
        let ClassMeta::Decoded(m) = m else { continue };
        let KotlinMetadata::MultiFileClassFacade(parts) = &m.metadata else {
            continue;
        };
        let Some(def) = program.get_class_by_id(c) else {
            continue;
        };
        let pkg = desc_package(program.symbols().type_desc(def.ty));
        for part in parts {
            let desc = crate::class_descriptor(part);
            let part = program
                .symbols()
                .lookup_type(&desc)
                .and_then(|t| program.class_id(t))
                .filter(|p| {
                    desc_package(&desc) == pkg
                        && matches!(
                            index.metadata(*p).map(|pm| &pm.metadata),
                            Some(KotlinMetadata::MultiFileClassPart { .. })
                        )
                });
            if let Some(p) = part {
                listed
                    .entry(p)
                    .and_modify(|f| *f = None)
                    .or_insert(Some(def.ty));
            }
        }
    }
    for (part, facade) in listed {
        if let Some(f) = facade {
            part_facade.entry(part).or_insert(f);
        }
    }

    index.part_facades = part_facade;
    let per_class: Vec<Collector> = index
        .classes
        .par_iter()
        .filter_map(|(c, m)| {
            let ClassMeta::Decoded(m) = m else {
                return None;
            };
            let def = program.get_class_by_id(*c)?;
            let own_methods = [def.ty];
            let mut own_fields = vec![def.ty];
            if let Some(outer) = companion_outer.get(c) {
                own_fields.push(*outer);
            }
            let facade = index.part_facades.get(c).copied();
            Some(collect(
                program,
                *c,
                &own_methods,
                &own_fields,
                facade,
                &m.metadata,
            ))
        })
        .collect();
    let mut methods: BTreeMap<MethodId, Vec<MemberDecl>> = BTreeMap::new();
    let mut fields: BTreeMap<FieldId, Vec<MemberDecl>> = BTreeMap::new();
    for col in per_class {
        for (m, d) in col.methods {
            methods.entry(m).or_default().push(d);
        }
        for (f, d) in col.fields {
            fields.entry(f).or_default().push(d);
        }
        index.without_code.extend(col.missing);
    }
    for (m, ds) in methods {
        let mut ds = ds;
        ds.sort_unstable();
        ds.dedup();
        if let [d] = ds.as_slice() {
            index.methods.insert(m, *d);
        } else {
            index.ambiguous_methods.push(m);
        }
    }
    for (f, ds) in fields {
        let mut ds = ds;
        ds.sort_unstable();
        ds.dedup();
        if let [d] = ds.as_slice() {
            index.fields.insert(f, *d);
        } else {
            index.ambiguous_fields.push(f);
        }
    }

    // Precompute per-package extension property names from `FileFacade` and
    // `MultiFileClassPart` classes so `JavaPropertySyntaxPass` resolves same-package facade
    // extension properties in O(log P) instead of scanning every class in `program` per unit
    // per fixpoint round.
    let mut facade_ext_props_by_pkg: BTreeMap<Box<str>, Vec<Box<str>>> = BTreeMap::new();
    for (&c, m) in &index.classes {
        let ClassMeta::Decoded(m) = m else { continue };
        let (KotlinMetadata::FileFacade(pkg_meta)
        | KotlinMetadata::MultiFileClassPart {
            package: pkg_meta, ..
        }) = &m.metadata
        else {
            continue;
        };
        if !pkg_meta
            .properties
            .iter()
            .any(|p| p.receiver_parameter_type.is_some())
        {
            continue;
        }
        let Some(def) = program.get_class_by_id(c) else {
            continue;
        };
        let d = program.symbols().type_desc(def.ty);
        let pkg = d.rsplit_once('/').map_or("", |(p, _)| p);
        let entry = if let Some(v) = facade_ext_props_by_pkg.get_mut(pkg) {
            v
        } else {
            facade_ext_props_by_pkg.entry(pkg.into()).or_default()
        };
        for p in &pkg_meta.properties {
            if p.receiver_parameter_type.is_some() {
                entry.push(p.name.as_str().into());
            }
        }
    }
    for names in facade_ext_props_by_pkg.values_mut() {
        names.sort_unstable();
        names.dedup();
    }
    index.facade_ext_props_by_pkg = facade_ext_props_by_pkg;

    index
}

/// The declarations of one class's metadata that name members.
/// `own_methods` is the declaring class itself (never a companion's outer class), while
/// `own_fields` includes a companion's outer class (where kotlinc moves companion backing fields).
/// When `facade` is `Some(facade_ty)` (for a `MultiFileClassPart`), matching own methods/fields
/// on the `k = 4` facade are also registered without affecting `without_code`.
fn collect(
    program: &Program<'_>,
    class: ClassId,
    own_methods: &[TypeId],
    own_fields: &[TypeId],
    facade: Option<TypeId>,
    m: &KotlinMetadata,
) -> Collector {
    let mut col = Collector::default();
    let decl = |kind| MemberDecl { class, kind };
    for (i, f) in functions(m).iter().enumerate() {
        let d = decl(MemberDeclKind::Function(i as u32));
        col.method(program, own_methods, d, f.signature.as_ref());
        if let (Some(fty), Some(sig)) = (facade, f.signature.as_ref()) {
            if let Some(fm) = facade_method(program, fty, class, sig) {
                col.methods.push((fm, d));
            }
        }
    }
    if let KotlinMetadata::Class(c) = m {
        for (i, k) in c.constructors.iter().enumerate() {
            col.method(
                program,
                own_methods,
                decl(MemberDeclKind::Constructor(i as u32)),
                k.signature.as_ref(),
            );
        }
    }
    for (i, p) in properties(m).iter().enumerate() {
        let i = i as u32;
        for (sig, kind) in [
            (p.getter_signature.as_ref(), MemberDeclKind::Getter(i)),
            (p.setter_signature.as_ref(), MemberDeclKind::Setter(i)),
            (
                p.synthetic_method_for_annotations.as_ref(),
                MemberDeclKind::Annotations(i),
            ),
            (
                p.synthetic_method_for_delegate.as_ref(),
                MemberDeclKind::Delegate(i),
            ),
        ] {
            let d = decl(kind);
            col.method(program, own_methods, d, sig);
            if let (Some(fty), Some(sig)) = (facade, sig) {
                if let Some(fm) = facade_method(program, fty, class, sig) {
                    col.methods.push((fm, d));
                }
            }
        }
        let fd = decl(MemberDeclKind::Field(i));
        col.field(program, own_fields, fd, p.field_signature.as_ref());
        if let (Some(fty), Some(sig)) = (facade, p.field_signature.as_ref()) {
            if let Some(ff) = own_field(program, fty, sig) {
                col.fields.push((ff, fd));
            }
        }
    }
    col
}

fn desc_package(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    inner.rfind('/').map_or("", |i| &inner[..i])
}

/// A short stable name for a decode error's kind, for the report.
fn error_kind(e: &Error) -> String {
    e.kind_name()
}
