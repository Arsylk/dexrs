//! The references no instruction makes (`docs/DECOMPILE.md` §2, "References"): method
//! prototypes, field types, superclasses and interfaces, and every annotation of every
//! class, field, method and parameter (annotation types, `Class` and enum element values,
//! reflective field and method values).

use dexrs_idioms::{DeclRefs, RefKey};
use dexrs_model::{ClassDef, ClassId, Program, TypeId};
use rayon::prelude::*;

use crate::annotations::{self, Ref};

/// Collects the declaration references of every class of `program`, in parallel over
/// classes and merged in `ClassId` order.
pub(crate) fn collect(program: &Program<'_>) -> DeclRefs {
    let s = program.symbols();
    let type_count = s.type_count();
    let mut type_class_of = vec![u32::MAX; type_count];
    for (idx, slot) in type_class_of.iter_mut().enumerate() {
        if let Ok(raw) = u32::try_from(idx) {
            if let Some(c) = class_of(program, TypeId(raw)) {
                *slot = c.0;
            }
        }
    }
    let classes: Vec<&ClassDef> = program.classes().collect();
    let chunks: Vec<Vec<(RefKey, ClassId)>> = classes
        .par_chunks(128)
        .map(|chunk| {
            let mut local = Vec::new();
            let mut scratch = Vec::new();
            for c in chunk {
                class_refs(program, c, &type_class_of, &mut scratch);
                local.extend(scratch.iter().copied().map(|k| (k, c.id)));
            }
            local
        })
        .collect();
    let total: usize = chunks.iter().map(Vec::len).sum();
    let mut pairs = Vec::with_capacity(total);
    for chunk in chunks {
        pairs.extend(chunk);
    }
    pairs.par_sort_unstable();
    let mut out = DeclRefs::new();
    for (k, from) in pairs {
        out.add(k, from);
    }
    out.finish();
    out
}

/// The references the declarations of `class` make.
fn class_refs(
    program: &Program<'_>,
    class: &ClassDef,
    type_class_of: &[u32],
    out: &mut Vec<RefKey>,
) {
    out.clear();
    let s = program.symbols();
    let ty = |t: TypeId, out: &mut Vec<RefKey>| {
        if let Some(&raw) = type_class_of.get(t.index()) {
            if raw != u32::MAX && TypeId(raw) != class.ty {
                out.push(RefKey::Class(TypeId(raw)));
            }
        }
    };
    if let Some(sup) = class.superclass {
        ty(sup, out);
    }
    for &i in class.interfaces.iter() {
        ty(i, out);
    }
    for f in &class.fields {
        if let Some(sym) = s.get_field(f.id) {
            ty(sym.ty, out);
        }
    }
    for m in &class.methods {
        let Some(sym) = s.get_method(m.id) else {
            continue;
        };
        let Some(proto) = s.get_proto(sym.proto) else {
            continue;
        };
        ty(proto.ret, out);
        for &p in &proto.params {
            ty(p, out);
        }
    }
    let anns = annotations::read(program, class);
    for a in anns.all() {
        annotations::refs_of(a, &mut |r| match r {
            Ref::Class(t) => ty(t, out),
            Ref::Field(f) => out.push(RefKey::Field(f)),
            Ref::Method(m) => out.push(RefKey::Method(m)),
        });
    }
    out.sort_unstable();
    out.dedup();
}

/// The class a type names: the type itself for a class type, the element class of an
/// array of classes, `None` for primitives and arrays of primitives.
pub(crate) fn class_of(program: &Program<'_>, t: TypeId) -> Option<TypeId> {
    let s = program.symbols();
    let e = s.element_type(t)?;
    s.is_class(e).then_some(e)
}
