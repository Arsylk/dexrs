//! Fields that keep javac from what the code means (`docs/DECOMPILE.md` §2, "Aliases").
//!
//! **Fields named like a member class of their own class** (§7, "Obscured packages").
//! `Outer.Inner` in an expression means a field `Inner` of `Outer` when it has one, declared
//! or inherited (JLS §6.5.2); R8 gives a companion object's class and the field holding it
//! one name all the time. The printer reaches a static member of such a class through a
//! cast, `((Outer.Inner) null).f`, but three places take a name only: the qualifier of a
//! method reference, an enum constant in an annotation, and the interface of a static
//! method call. The fields that obscure a class such a place may name are renamed, to
//! `f<id>` like every renamed field, so that the class keeps its name there; an enum
//! constant, whose name `name()` returns, and a framework class's field keep theirs.
//!
//! **Fields that hide a protected field.** Code of another package reaches a protected
//! field only through its own class (JLS §6.6.2.1): `this.f`, or `super.f` where that class
//! declares an `f` too, but no form where a class in between does. That one is renamed.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{AliasTable, ClassNesting};
use dexrs_idioms::{DeclRefs, RefKey};
use dexrs_model::{FieldId, MethodDef, Program, Site, Subtype, TypeId};
use rayon::prelude::*;

use super::units::{Membership, Units};

/// How many enclosing classes a walk outwards visits at most.
const MAX_OUTERS: usize = 64;
/// How many supertypes one class's walk visits at most.
const MAX_SUPERTYPES: usize = 4096;

/// The fields to rename, in id order.
pub(crate) fn fields(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    t: &AliasTable,
) -> BTreeSet<FieldId> {
    let mut out = over_types(program, units, decl_refs, t);
    out.extend(over_protected(program, t));
    out
}

/// The fields that hide a protected field from code of another package in a subclass of the
/// class declaring them.
fn over_protected(program: &Program<'_>, t: &AliasTable) -> Vec<FieldId> {
    let s = program.symbols();
    let package = |ty: TypeId| {
        let d = s.type_desc(ty);
        d.rfind('/').and_then(|i| d.get(..i)).unwrap_or("")
    };
    let ids: Vec<FieldId> = s.field_ids().collect();
    ids.par_iter()
        .flat_map_iter(|&f| {
            let mut out: Vec<FieldId> = Vec::new();
            let sites = program.xrefs_to_field(f);
            if sites.is_empty() {
                return out;
            }
            let Some((decl, d)) = program.resolve_field_decl(f) else {
                return out;
            };
            if !d.access.is_protected() || d.access.is_static() {
                return out;
            }
            let name = t.field_name(s, f);
            let mut from: Vec<TypeId> = sites
                .iter()
                .filter_map(|x| s.get_method(x.method).map(|m| m.class))
                .collect();
            from.sort_unstable();
            from.dedup();
            for c in from.into_iter().filter(|&c| package(c) != package(decl)) {
                if program.is_subtype(c, decl) != Subtype::Yes {
                    continue;
                }
                for sup in program.superclass_chain(c).take_while(|&x| x != decl) {
                    let Some(def) = program.class(sup) else {
                        break;
                    };
                    out.extend(
                        def.fields
                            .iter()
                            .map(|x| x.id)
                            .filter(|&x| t.field_name(s, x) == name),
                    );
                }
            }
            out
        })
        .collect()
}

/// The fields that obscure a member class where only its name can stand.
fn over_types(
    program: &Program<'_>,
    units: &Units,
    decl_refs: &DeclRefs,
    t: &AliasTable,
) -> BTreeSet<FieldId> {
    // The outer classes with a visible field named like one of their member classes, with
    // those fields; everything else needs no look at its uses.
    let mut members: BTreeMap<TypeId, Vec<(TypeId, &str)>> = BTreeMap::new();
    for (ty, a) in t.classes() {
        if let (ClassNesting::Member, Some(outer)) = (a.nesting, a.outer) {
            if program.is_defined(ty) {
                members.entry(outer).or_default().push((ty, &a.simple));
            }
        }
    }
    let members: Vec<(TypeId, Vec<(TypeId, &str)>)> = members.into_iter().collect();
    let obscured: BTreeMap<TypeId, Vec<FieldId>> = members
        .par_iter()
        .flat_map_iter(|(outer, own)| obscuring(program, t, *outer, own))
        .collect();
    if obscured.is_empty() {
        return BTreeSet::new();
    }
    // The classes a name-only place may name; the name goes through the classes around them.
    let mut needed: BTreeSet<TypeId> = BTreeSet::new();
    for (key, _) in decl_refs.iter() {
        if let RefKey::Field(f) = key {
            if let Some(x) = program.symbols().get_field(f) {
                needed.insert(x.class);
            }
        }
    }
    let by_code: Vec<TypeId> = t
        .classes()
        .collect::<Vec<_>>()
        .par_iter()
        .filter(|(ty, a)| {
            a.nesting == ClassNesting::Member
                && a.outer
                    .is_some_and(|o| named_by_code(program, units, *ty, o))
        })
        .map(|(ty, _)| *ty)
        .collect();
    needed.extend(by_code);
    let mut out = BTreeSet::new();
    for ty in needed {
        let mut at = ty;
        for _ in 0..MAX_OUTERS {
            if let Some(fields) = obscured.get(&at) {
                out.extend(fields.iter().copied());
            }
            match t.class(at) {
                Some(a) if a.nesting == ClassNesting::Member => match a.outer {
                    Some(o) => at = o,
                    None => break,
                },
                _ => break,
            }
        }
    }
    out
}

/// The member classes `own` of `outer` (with their printed names) that a field of `outer`
/// or of one of its supertypes obscures, each with those of the fields that may be renamed.
fn obscuring(
    program: &Program<'_>,
    t: &AliasTable,
    outer: TypeId,
    own: &[(TypeId, &str)],
) -> Vec<(TypeId, Vec<FieldId>)> {
    let s = program.symbols();
    let mut found: BTreeMap<TypeId, Vec<FieldId>> = BTreeMap::new();
    let mut seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut stack = vec![outer];
    while let Some(ty) = stack.pop() {
        if seen.len() >= MAX_SUPERTYPES || !seen.insert(ty) {
            continue;
        }
        let Some(def) = program.class(ty) else {
            continue;
        };
        for f in &def.fields {
            if def.access.is_enum() && f.access.is_static() && f.access.is_enum() {
                continue;
            }
            let name = t.field_name(s, f.id);
            for (c, _) in own.iter().filter(|(_, n)| *n == name) {
                found.entry(*c).or_default().push(f.id);
            }
        }
        stack.extend(def.superclass);
        stack.extend(def.interfaces.iter().copied());
    }
    found.into_iter().collect()
}

/// Whether code may name class `ty`, a member of class `outer`, where only a name can
/// stand: a method handle or a lambda class (a synthetic class, directly or through a
/// synthetic method) refers to one of its methods, which may print as a method reference, or
/// `ty` is an interface with a static method some code calls.
fn named_by_code(program: &Program<'_>, units: &Units, ty: TypeId, outer: TypeId) -> bool {
    let Some(def) = program.class(ty) else {
        return false;
    };
    let s = program.symbols();
    let in_lambda = |site: &Site| {
        s.get_method(site.method)
            .and_then(|m| program.class(m.class))
            .is_some_and(|c| {
                c.access.is_synthetic()
                    || matches!(
                        units.membership.get(c.id.index()),
                        Some(Membership::Joined(_))
                    )
            })
    };
    // The accessor a lambda class calls through is a synthetic method.
    let lambda = |site: &Site| {
        in_lambda(site)
            || program
                .method_def(site.method)
                .and_then(|(c, i)| c.methods.get(i))
                .is_some_and(|m| m.access.is_synthetic())
                && program.xrefs_to_method(site.method).iter().any(in_lambda)
    };
    // An instance method of a companion object is called on the field that holds the
    // object, `Outer.Companion.m()`, which names no class.
    let companion = program.class(outer).is_some_and(|o| {
        o.fields
            .iter()
            .any(|f| f.access.is_static() && s.get_field(f.id).is_some_and(|x| x.ty == ty))
    });
    let named = |m: &MethodDef| {
        !program.handle_refs_to_method(m.id).is_empty()
            || (m.access.is_static() || !companion)
                && program.xrefs_to_method(m.id).iter().any(lambda)
    };
    def.methods.iter().any(|m| {
        named(m)
            || (def.access.is_interface()
                && m.access.is_static()
                && !program.xrefs_to_method(m.id).is_empty())
    })
}
