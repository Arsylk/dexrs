//! The access other units need (`docs/DECOMPILE.md` §9, "Modifiers"): which classes must
//! print with a wider access than their flags say, because code of another unit names them.
//!
//! The class file of a nested class never carries `private` or `protected`: those are
//! `InnerClass` flags the runtime does not check, so R8 leaves them behind when it moves
//! code naming the class into another top-level class (a lambda class, an inlined body), and
//! the same holds for a class whose nested classes that code names, since the name goes
//! through it. javac does check them. A class another unit of its package names is at least
//! package-private; one named from another package is public, unless its flags are
//! `protected` and the code is in a subclass of its enclosing class (JLS §6.6.2).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_idioms::{ClassAccess, Plan, RefKey, referring_classes};
use dexrs_model::{AccessFlags, ClassId, Enclosing, Program, Subtype, TypeId};
use rayon::prelude::*;

/// How many enclosing classes a walk outwards visits at most.
const MAX_OUTERS: usize = 64;

/// The classes of `program` that `plan`'s units need wider than declared.
pub(crate) fn table(program: &Program<'_>, plan: &Plan) -> BTreeMap<ClassId, ClassAccess> {
    let s = program.symbols();
    // Each class's declared flags and the class its name goes through.
    let declared: Vec<(AccessFlags, Option<TypeId>)> = (0..program.class_count())
        .into_par_iter()
        .map(|i| {
            let Some(def) = u32::try_from(i)
                .ok()
                .and_then(|i| program.get_class_by_id(ClassId(i)))
            else {
                return (AccessFlags::PUBLIC, None);
            };
            let Some(d) = program.class_decl(def.ty) else {
                return (def.access, None);
            };
            let outer = match d.enclosing {
                Enclosing::None => None,
                Enclosing::Class(t) => Some(t),
                Enclosing::Method(m) => s.get_method(m).map(|x| x.class),
            };
            (d.access, outer)
        })
        .collect();
    let of = |c: ClassId| {
        declared
            .get(c.index())
            .copied()
            .unwrap_or((AccessFlags::PUBLIC, None))
    };
    // The classes whose methods print a class in a `throws` clause, which the plan computes.
    let mut thrown: BTreeMap<TypeId, BTreeSet<ClassId>> = BTreeMap::new();
    for c in program.classes() {
        for m in &c.methods {
            for &t in plan.throws(m.id).iter().flat_map(|t| &t.printed) {
                if program.is_defined(t) {
                    thrown.entry(t).or_default().insert(c.id);
                }
            }
        }
    }
    let package = |t: TypeId| {
        let d = s.type_desc(t);
        d.rfind('/').and_then(|i| d.get(..i)).unwrap_or("")
    };
    let needs: Vec<Vec<(ClassId, ClassAccess)>> = (0..declared.len())
        .into_par_iter()
        .map(|i| {
            let mut out: Vec<(ClassId, ClassAccess)> = Vec::new();
            let Some(def) = u32::try_from(i)
                .ok()
                .and_then(|i| program.get_class_by_id(ClassId(i)))
            else {
                return out;
            };
            // The class and those its name goes through, those that are not public.
            let mut chain: Vec<(ClassId, AccessFlags, Option<TypeId>)> = Vec::new();
            let mut at = Some(def.id);
            for _ in 0..MAX_OUTERS {
                let Some(c) = at else { break };
                let (access, outer) = of(c);
                if !access.is_public() && !chain.iter().any(|(x, _, _)| *x == c) {
                    chain.push((c, access, outer));
                }
                at = outer.and_then(|t| program.class_id(t)).filter(|o| *o != c);
            }
            if chain.is_empty() {
                return out;
            }
            let unit = plan.unit_of(def.id);
            let here = package(def.ty);
            let throwing = thrown.get(&def.ty).into_iter().flatten().copied();
            for r in referring_classes(program, plan.decl_refs(), RefKey::Class(def.ty))
                .into_iter()
                .chain(throwing)
            {
                if plan.unit_of(r) == unit {
                    continue;
                }
                let Some(from) = program.get_class_by_id(r) else {
                    continue;
                };
                let far = package(from.ty) != here;
                for &(c, access, outer) in &chain {
                    let need = if !far {
                        if !access.is_private() {
                            continue;
                        }
                        ClassAccess::Package
                    } else if access.is_protected()
                        && outer.is_some_and(|o| program.is_subtype(from.ty, o) == Subtype::Yes)
                    {
                        continue;
                    } else {
                        ClassAccess::Public
                    };
                    match out.iter_mut().find(|(x, _)| *x == c) {
                        Some((_, n)) => *n = (*n).max(need),
                        None => out.push((c, need)),
                    }
                }
            }
            out
        })
        .collect();
    let mut table: BTreeMap<ClassId, ClassAccess> = BTreeMap::new();
    for (c, need) in needs.into_iter().flatten() {
        let slot = table.entry(c).or_insert(need);
        *slot = (*slot).max(need);
    }
    table
}
