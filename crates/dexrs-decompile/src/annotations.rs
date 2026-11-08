//! The annotations of a DEX class, read through `dexrs-format` and translated into program
//! ids: for the plan's references (`docs/DECOMPILE.md` §2) and for the declarations the
//! skeleton prints (§9).

use std::collections::BTreeMap;

use dexrs_ast::{JAnnotation, JAnnotationElement, JElementValue, JString, Literal};
use dexrs_format::{AnnotationSet, EncodedAnnotation, EncodedValue, Visibility};
use dexrs_model::{ClassDef, DexMap, FieldId, MethodId, ProtoId, StringId, TypeId};
use dexrs_model::{Program, Symbols};

use crate::names::jtype_of;

/// How deep annotation values may nest before the rest is left out.
const MAX_VALUE_DEPTH: u32 = 32;

/// One annotation, in program ids.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ann {
    /// The annotation type.
    pub ty: TypeId,
    /// Who it is for.
    pub visibility: Visibility,
    /// The elements in order.
    pub elements: Vec<(StringId, Val)>,
}

/// An annotation element value, in program ids.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Val {
    /// A primitive or string constant.
    Lit(Literal),
    /// A class literal.
    Type(TypeId),
    /// A reflective field.
    Field(FieldId),
    /// A reflective method.
    Method(MethodId),
    /// An enum constant.
    Enum(FieldId),
    /// A method type constant.
    MethodType(ProtoId),
    /// A method handle constant.
    MethodHandle,
    /// `null`.
    Null,
    /// An array.
    Array(Vec<Val>),
    /// A nested annotation.
    Annotation(Box<Ann>),
    /// A value that could not be read or translated.
    Bad,
}

/// Every annotation of one class definition.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ClassAnnotations {
    /// The class's own.
    pub class: Vec<Ann>,
    /// Per field.
    pub fields: BTreeMap<FieldId, Vec<Ann>>,
    /// Per method.
    pub methods: BTreeMap<MethodId, Vec<Ann>>,
    /// Per method, per parameter as the list gives them.
    pub params: BTreeMap<MethodId, Vec<Vec<Ann>>>,
}

impl ClassAnnotations {
    /// Every annotation, for walking references.
    pub fn all(&self) -> impl Iterator<Item = &Ann> {
        self.class
            .iter()
            .chain(self.fields.values().flatten())
            .chain(self.methods.values().flatten())
            .chain(self.params.values().flatten().flatten())
    }
}

/// Reads the annotations of `def`. Whatever cannot be read is left out.
pub(crate) fn read(program: &Program<'_>, def: &ClassDef) -> ClassAnnotations {
    let mut out = ClassAnnotations::default();
    let (Some(dex), Some(map)) = (program.get_dex(def.dex), program.dex_map(def.dex)) else {
        return out;
    };
    let Ok(item) = dex.class_def(def.def_idx) else {
        return out;
    };
    let Ok(Some(dir)) = dex.annotations_directory(&item) else {
        return out;
    };
    let r = Reader {
        map,
        symbols: program.symbols(),
    };
    if let Ok(Some(set)) = dir.class_annotations() {
        out.class = r.set(&set);
    }
    for entry in dir.field_annotations() {
        let Ok((idx, set)) = entry else { break };
        if let Some(f) = map.field(idx) {
            out.fields.entry(f).or_insert_with(|| r.set(&set));
        }
    }
    for entry in dir.method_annotations() {
        let Ok((idx, set)) = entry else { break };
        if let Some(m) = map.method(idx) {
            out.methods.entry(m).or_insert_with(|| r.set(&set));
        }
    }
    for entry in dir.parameter_annotations() {
        let Ok((idx, list)) = entry else { break };
        let Some(m) = map.method(idx) else { continue };
        if out.params.contains_key(&m) {
            continue;
        }
        let mut params = Vec::new();
        for set in &list {
            match set {
                Ok(Some(set)) => params.push(r.set(&set)),
                Ok(None) => params.push(Vec::new()),
                Err(_) => break,
            }
        }
        out.params.insert(m, params);
    }
    out
}

struct Reader<'d> {
    map: &'d DexMap,
    symbols: &'d Symbols,
}

impl Reader<'_> {
    fn set(&self, set: &AnnotationSet<'_>) -> Vec<Ann> {
        let mut out = Vec::new();
        for a in set {
            let Ok(a) = a else { break };
            if let Some(ann) = self.annotation(&a.annotation, a.visibility, 0) {
                out.push(ann);
            }
        }
        out
    }

    fn annotation(
        &self,
        a: &EncodedAnnotation<'_>,
        visibility: Visibility,
        depth: u32,
    ) -> Option<Ann> {
        let ty = self.map.ty(a.type_idx)?;
        let mut elements = Vec::new();
        for e in a.elements() {
            let Ok(e) = e else { break };
            let Some(name) = self.map.string(e.name) else {
                continue;
            };
            elements.push((name, self.value(e.value, depth.saturating_add(1))));
        }
        Some(Ann {
            ty,
            visibility,
            elements,
        })
    }

    fn value(&self, v: EncodedValue<'_>, depth: u32) -> Val {
        if depth > MAX_VALUE_DEPTH {
            return Val::Bad;
        }
        let m = self.map;
        match v {
            EncodedValue::Byte(x) => Val::Lit(Literal::Byte(x)),
            EncodedValue::Short(x) => Val::Lit(Literal::Short(x)),
            EncodedValue::Char(x) => Val::Lit(Literal::Char(x)),
            EncodedValue::Int(x) => Val::Lit(Literal::Int(x)),
            EncodedValue::Long(x) => Val::Lit(Literal::Long(x)),
            EncodedValue::Float(x) => Val::Lit(Literal::float(x)),
            EncodedValue::Double(x) => Val::Lit(Literal::double(x)),
            EncodedValue::Boolean(x) => Val::Lit(Literal::Bool(x)),
            EncodedValue::Null => Val::Null,
            EncodedValue::String(s) => m
                .string(s)
                .map_or(Val::Bad, |s| Val::Lit(string_literal(self.symbols, s))),
            EncodedValue::Type(t) => m.ty(t).map_or(Val::Bad, Val::Type),
            EncodedValue::Field(f) => m.field(f).map_or(Val::Bad, Val::Field),
            EncodedValue::Enum(f) => m.field(f).map_or(Val::Bad, Val::Enum),
            EncodedValue::Method(x) => m.method(x).map_or(Val::Bad, Val::Method),
            EncodedValue::MethodType(p) => m.proto(p).map_or(Val::Bad, Val::MethodType),
            EncodedValue::MethodHandle(_) => Val::MethodHandle,
            EncodedValue::Array(items) => {
                let mut out = Vec::new();
                for item in &items {
                    let Ok(item) = item else { return Val::Bad };
                    out.push(self.value(item, depth.saturating_add(1)));
                }
                Val::Array(out)
            }
            EncodedValue::Annotation(a) => self
                .annotation(&a, Visibility::Runtime, depth)
                .map_or(Val::Bad, |a| Val::Annotation(Box::new(a))),
        }
    }
}

/// The references an annotation makes: its type, class literals, enum constants and
/// reflective fields and methods, nested annotations included.
pub(crate) fn refs_of(a: &Ann, out: &mut dyn FnMut(Ref)) {
    out(Ref::Class(a.ty));
    for (_, v) in &a.elements {
        val_refs(v, out, 0);
    }
}

/// One reference an annotation makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ref {
    /// A class.
    Class(TypeId),
    /// A field.
    Field(FieldId),
    /// A method.
    Method(MethodId),
}

fn val_refs(v: &Val, out: &mut dyn FnMut(Ref), depth: u32) {
    if depth > MAX_VALUE_DEPTH {
        return;
    }
    match v {
        Val::Type(t) => out(Ref::Class(*t)),
        Val::Field(f) | Val::Enum(f) => out(Ref::Field(*f)),
        Val::Method(m) => out(Ref::Method(*m)),
        Val::Array(items) => {
            for i in items {
                val_refs(i, out, depth.saturating_add(1));
            }
        }
        Val::Annotation(a) => {
            out(Ref::Class(a.ty));
            for (_, v) in &a.elements {
                val_refs(v, out, depth.saturating_add(1));
            }
        }
        _ => {}
    }
}

/// The printed form of the RUNTIME and BUILD annotations of `anns` whose type the program
/// declares (a DEX or framework class); system annotations are never printed.
/// Annotations whose type the class `from` cannot access (not public, in another package)
/// are left out: javac rejects them, and they carry nothing the code needs.
pub(crate) fn printable(program: &Program<'_>, anns: &[Ann], from: TypeId) -> Vec<JAnnotation> {
    let s = program.symbols();
    let package = |t: TypeId| {
        let d = s.type_desc(t);
        d.rsplit_once('/').map_or("", |(p, _)| p)
    };
    anns.iter()
        .filter(|a| matches!(a.visibility, Visibility::Runtime | Visibility::Build))
        .filter(|a| {
            program
                .class_decl(a.ty)
                .is_some_and(|d| d.access.is_public() || package(a.ty) == package(from))
        })
        .filter_map(|a| to_j(program, a, 0))
        .collect()
}

fn to_j(program: &Program<'_>, a: &Ann, depth: u32) -> Option<JAnnotation> {
    if depth > MAX_VALUE_DEPTH {
        return None;
    }
    let s = program.symbols();
    let elements = a
        .elements
        .iter()
        .map(|(name, v)| {
            let name_text = s.get_string(*name).unwrap_or("value");
            JAnnotationElement {
                name: name_text.into(),
                method: element_method(program, a.ty, name_text),
                value: to_jvalue(program, v, depth.saturating_add(1)),
            }
        })
        .collect();
    Some(JAnnotation { ty: a.ty, elements })
}

/// The annotation type's method for element `name`, when the program defines the type.
pub(crate) fn element_method(program: &Program<'_>, ty: TypeId, name: &str) -> Option<MethodId> {
    let s = program.symbols();
    let def = program.class(ty)?;
    def.methods.iter().map(|m| m.id).find(|&m| {
        s.get_method(m)
            .is_some_and(|sym| s.get_string(sym.name) == Some(name))
    })
}

fn to_jvalue(program: &Program<'_>, v: &Val, depth: u32) -> JElementValue {
    let s = program.symbols();
    match v {
        Val::Lit(l) => JElementValue::Lit(l.clone()),
        Val::Type(t) => JElementValue::Class(jtype_of(s, *t)),
        Val::Enum(f) => JElementValue::Enum(*f),
        Val::Array(items) if depth <= MAX_VALUE_DEPTH => JElementValue::Array(
            items
                .iter()
                .map(|i| to_jvalue(program, i, depth.saturating_add(1)))
                .collect(),
        ),
        Val::Annotation(a) => to_j(program, a, depth.saturating_add(1)).map_or_else(
            || JElementValue::Raw("annotation".into()),
            |a| JElementValue::Annotation(Box::new(a)),
        ),
        Val::Field(_) => JElementValue::Raw("reflective field".into()),
        Val::Method(_) => JElementValue::Raw("reflective method".into()),
        Val::MethodType(_) => JElementValue::Raw("method type".into()),
        Val::MethodHandle => JElementValue::Raw("method handle".into()),
        Val::Null => JElementValue::Raw("null".into()),
        Val::Array(_) | Val::Bad => JElementValue::Raw("unreadable value".into()),
    }
}

/// The text of string `id` as a Java string literal, keeping lone surrogates.
pub(crate) fn string_literal(symbols: &Symbols, id: StringId) -> Literal {
    JString::from_mutf8(symbols.string_mutf8(id))
        .map_or_else(|| Literal::string(symbols.string(id)), Literal::Str)
}
