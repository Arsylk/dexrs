//! The units of `docs/DECOMPILE.md` §2: one top-level class and everything printed inside
//! it.
//!
//! (1) A class whose `EnclosingClass` or `EnclosingMethod` annotation names a defined class
//! joins that class's unit, transitively; so does a class without such an annotation whose
//! superclass is an `ACC_ENUM` class of the program, when it is `ACC_ENUM` itself or only
//! the enum's code creates it: a constant body R8 moved out of its enum and stripped of its
//! annotations joins its enum's unit (javac marks its bodies `ACC_ENUM`; kotlinc's enum
//! entry classes are not, but only their enum's `<clinit>` creates them). A cycle of either
//! relation is cut at its smallest class, which becomes a top. (2) A synthetic class
//! with no enclosing annotation
//! joins a unit when every reference to it, other than those of its own unit, lies in that
//! unit; the rule is applied in `ClassId` order until no class moves. (3) Every other
//! class is its own unit.
//!
//! Rule (2) runs as a worklist in `ClassId` order: a candidate is examined again only when
//! a unit holding one of the classes that refer to it joins another unit, and the joins
//! form a union-find with path compression, so a chain of synthetic classes that each
//! refer to the next costs linear time whatever their id order.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_idioms::{DeclRefs, RefKey, UnitParts, referring_classes};
use dexrs_model::{ClassId, Enclosing, MethodId, Program, TypeId};
use rayon::prelude::*;

/// What a class's unit membership rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Membership {
    /// The top-level class of its unit.
    Top,
    /// Rule (1): nested in the given class through an enclosing annotation.
    Enclosed(ClassId),
    /// Rule (1) for an enum constant body without an enclosing annotation: a class whose
    /// superclass is the given `ACC_ENUM` class.
    EnumBody(ClassId),
    /// Rule (2): a synthetic class that joined the unit of the given top-level class.
    Joined(ClassId),
}

/// The units and how each class got into its unit.
pub(crate) struct Units {
    /// Per `ClassId` index.
    pub membership: Vec<Membership>,
    /// Per `ClassId` index: the top-level class of its unit.
    pub top: Vec<ClassId>,
}

/// Computes the units, sorted by top-level class, each listing its classes in id order.
pub(crate) fn compute(program: &Program<'_>, decl_refs: &DeclRefs) -> Vec<UnitParts> {
    let u = memberships(program, decl_refs);
    to_parts(&u)
}

/// The units as plan parts.
pub(crate) fn to_parts(u: &Units) -> Vec<UnitParts> {
    let mut by_top: BTreeMap<ClassId, Vec<ClassId>> = BTreeMap::new();
    for (i, &top) in u.top.iter().enumerate() {
        let Some(c) = class_id(i) else { continue };
        by_top.entry(top).or_default().push(c);
    }
    by_top
        .into_iter()
        .map(|(top, classes)| UnitParts { top, classes })
        .collect()
}

fn class_id(i: usize) -> Option<ClassId> {
    u32::try_from(i).ok().map(ClassId)
}

/// The enclosing class of `c` by its `EnclosingClass` or `EnclosingMethod` annotation, when
/// that names a defined class other than `c`.
pub(crate) fn enclosing_class(program: &Program<'_>, c: ClassId) -> Option<ClassId> {
    let def = program.get_class_by_id(c)?;
    let decl = program.class_decl(def.ty)?;
    let ty = match decl.enclosing {
        Enclosing::None => return None,
        Enclosing::Class(t) => t,
        Enclosing::Method(m) => program.symbols().get_method(m)?.class,
    };
    let parent = program.class_id(ty)?;
    (parent != c).then_some(parent)
}

/// The enum whose constant body class `c` is when no enclosing annotation places it: the
/// superclass of `c`, when that is an `ACC_ENUM` class of the program other than `c` (R8
/// moves constant bodies out of their enum and strips their `EnclosingClass` and
/// `InnerClass` annotations) and `c` is `ACC_ENUM` itself (`DECOMPILE.md` §2: javac marks
/// constant bodies so) or every creation of `c` lies in the enum's code (kotlinc's enum
/// entry classes lack the flag, and only the enum's `<clinit>` creates them; a subclass
/// created anywhere else is no constant body and stays its own unit).
pub(crate) fn enum_of_body(program: &Program<'_>, c: ClassId) -> Option<ClassId> {
    let def = program.get_class_by_id(c)?;
    let sup = program.class_id(def.superclass?)?;
    let enum_def = program.get_class_by_id(sup)?;
    if sup == c || !enum_def.access.is_enum() {
        return None;
    }
    (def.access.is_enum() || created_only_by(program, def, enum_def.ty)).then_some(sup)
}

/// Whether every call of a constructor of class `def` other than its own `this(..)` calls
/// lies in a method of class `enum_ty` (its static initialiser, or a static method R8 moved
/// the creations into).
fn created_only_by(program: &Program<'_>, def: &dexrs_model::ClassDef, enum_ty: TypeId) -> bool {
    let s = program.symbols();
    let name = |m: MethodId| {
        s.get_method(m)
            .and_then(|x| Some((x.class, s.get_string(x.name)?)))
    };
    def.methods.iter().all(|m| {
        if name(m.id).is_none_or(|(_, n)| n != "<init>") {
            return true;
        }
        program
            .xrefs_to_method(m.id)
            .iter()
            .all(|site| match name(site.method) {
                Some((class, "<init>")) if class == def.ty => true,
                Some((class, _)) => class == enum_ty,
                None => false,
            })
    })
}

/// Computes each class's membership and top-level class.
pub(crate) fn memberships(program: &Program<'_>, decl_refs: &DeclRefs) -> Units {
    let n = program.class_count();
    let ids: Vec<ClassId> = (0..n).filter_map(class_id).collect();
    // Rule (1): parents through the enclosing annotations, else, for a constant body
    // without one, its enum. The parent relation is walked to its roots after its cycles
    // are cut, so a chain of either kind joins transitively in linear time.
    let parents: Vec<(Option<ClassId>, bool)> = ids
        .par_iter()
        .map(|&c| match enclosing_class(program, c) {
            Some(p) => (Some(p), false),
            None => (enum_of_body(program, c), true),
        })
        .collect();
    let body_of: Vec<bool> = parents
        .iter()
        .map(|&(p, body)| p.is_some() && body)
        .collect();
    let mut parent: Vec<Option<ClassId>> = parents.into_iter().map(|(p, _)| p).collect();
    cut_cycles(&mut parent);
    let top1: Vec<ClassId> = roots(&parent);
    let parent_of = |c: ClassId| parent.get(c.index()).copied().flatten();
    let top1_of = |c: ClassId| top1.get(c.index()).copied().unwrap_or(c);
    // Rule (2): candidates are synthetic tops without an enclosing annotation.
    let candidates: Vec<ClassId> = ids
        .iter()
        .copied()
        .filter(|&c| parent_of(c).is_none() && top1_of(c) == c && is_rule2(program, c))
        .collect();
    let referrers: Vec<Vec<ClassId>> = candidates
        .par_iter()
        .map(|&c| {
            let ty = program.class_by_id(c).ty;
            referring_classes(program, decl_refs, RefKey::Class(ty))
        })
        .collect();
    // Union-find over the rule (1) tops: `link[t]` is the top `t` joined, when it joined.
    let mut link: Vec<Option<ClassId>> = vec![None; n];
    // Per unit (by its current top): the candidates some class of the unit refers to,
    // examined again when the unit joins another.
    let mut affected: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, refs) in referrers.iter().enumerate() {
        let mut units: BTreeSet<ClassId> = BTreeSet::new();
        for &r in refs {
            units.insert(top1_of(r));
        }
        for u in units {
            if let Some(list) = affected.get_mut(u.index()) {
                list.push(k);
            }
        }
    }
    let mut joined: Vec<bool> = vec![false; candidates.len()];
    let mut worklist: BTreeSet<usize> = (0..candidates.len()).collect();
    while let Some(k) = worklist.pop_first() {
        let (Some(&c), Some(refs)) = (candidates.get(k), referrers.get(k)) else {
            continue;
        };
        if joined.get(k).copied().unwrap_or(true) {
            continue;
        }
        let own = find(&mut link, top1_of(c));
        let mut target: Option<ClassId> = None;
        let mut several = false;
        for &r in refs {
            let u = find(&mut link, top1_of(r));
            if u == own {
                continue;
            }
            match target {
                None => target = Some(u),
                Some(t) if t == u => {}
                Some(_) => {
                    several = true;
                    break;
                }
            }
        }
        let (Some(t), false) = (target, several) else {
            continue;
        };
        if let Some(slot) = joined.get_mut(k) {
            *slot = true;
        }
        if let Some(slot) = link.get_mut(own.index()) {
            *slot = Some(t);
        }
        // The candidates the joining unit's classes refer to see one unit fewer; they move
        // to the unit joined, smaller list into larger.
        let moved = affected
            .get_mut(own.index())
            .map(std::mem::take)
            .unwrap_or_default();
        worklist.extend(
            moved
                .iter()
                .copied()
                .filter(|&j| !joined.get(j).copied().unwrap_or(true)),
        );
        if let Some(into) = affected.get_mut(t.index()) {
            let mut moved = moved;
            if moved.len() > into.len() {
                std::mem::swap(&mut moved, into);
            }
            into.extend(moved);
        }
    }
    let top: Vec<ClassId> = ids.iter().map(|&c| find(&mut link, top1_of(c))).collect();
    let membership = ids
        .iter()
        .zip(&top)
        .enumerate()
        .map(|(i, (&c, &t))| match parent_of(c) {
            Some(p) if body_of.get(i).copied().unwrap_or(false) => Membership::EnumBody(p),
            Some(p) => Membership::Enclosed(p),
            None if link.get(i).copied().flatten().is_some() => Membership::Joined(t),
            None => Membership::Top,
        })
        .collect();
    Units { membership, top }
}

/// The current top of the unit that top `t` belongs to, compressing the path.
fn find(link: &mut [Option<ClassId>], t: ClassId) -> ClassId {
    let mut root = t;
    // Every link goes to a top outside the joining unit, so the chain is acyclic and at
    // most as long as the number of classes.
    for _ in 0..link.len() {
        match link.get(root.index()).copied().flatten() {
            Some(next) => root = next,
            None => break,
        }
    }
    let mut at = t;
    while at != root {
        let Some(next) = link.get(at.index()).copied().flatten() else {
            break;
        };
        if let Some(slot) = link.get_mut(at.index()) {
            *slot = Some(root);
        }
        at = next;
    }
    root
}

/// Whether class `c` is a candidate of rule (2): synthetic, with no enclosing annotation.
fn is_rule2(program: &Program<'_>, c: ClassId) -> bool {
    let def = program.class_by_id(c);
    let synthetic = def.access.is_synthetic()
        || program
            .class_decl(def.ty)
            .is_some_and(|d| d.class_access.is_synthetic());
    synthetic
        && program
            .class_decl(def.ty)
            .is_none_or(|d| matches!(d.enclosing, Enclosing::None))
}

/// Cuts every cycle of the parent relation at its smallest class.
fn cut_cycles(parent: &mut [Option<ClassId>]) {
    // 0 = unvisited, 1 = on the current path, 2 = done.
    let mut state = vec![0u8; parent.len()];
    let mut path: Vec<usize> = Vec::new();
    for start in 0..parent.len() {
        if state.get(start) != Some(&0) {
            continue;
        }
        path.clear();
        let mut at = Some(start);
        while let Some(i) = at {
            match state.get(i).copied() {
                Some(0) => {
                    if let Some(s) = state.get_mut(i) {
                        *s = 1;
                    }
                    path.push(i);
                    at = parent
                        .get(i)
                        .copied()
                        .flatten()
                        .map(ClassId::index)
                        .filter(|&p| p < parent.len());
                }
                Some(1) => {
                    // A cycle: the path from the first occurrence of `i`.
                    let cycle = path
                        .iter()
                        .position(|&p| p == i)
                        .and_then(|pos| path.get(pos..));
                    if let Some(&min) = cycle.and_then(|c| c.iter().min()) {
                        if let Some(p) = parent.get_mut(min) {
                            *p = None;
                        }
                    }
                    break;
                }
                _ => break,
            }
        }
        for &p in &path {
            if let Some(s) = state.get_mut(p) {
                *s = 2;
            }
        }
    }
}

/// The root of every class along the (acyclic) parent relation, each walk stopping at the
/// first class whose root is known: linear in the classes whatever the depth.
fn roots(parent: &[Option<ClassId>]) -> Vec<ClassId> {
    let n = parent.len();
    let mut root: Vec<Option<ClassId>> = vec![None; n];
    let mut path: Vec<usize> = Vec::new();
    for start in 0..n {
        if root.get(start).copied().flatten().is_some() {
            continue;
        }
        path.clear();
        let mut at = start;
        let found = loop {
            if let Some(r) = root.get(at).copied().flatten() {
                break r;
            }
            path.push(at);
            match parent.get(at).copied().flatten() {
                Some(p) if p.index() < n && path.len() <= n => at = p.index(),
                _ => break class_id(at).unwrap_or(ClassId(0)),
            }
        };
        for &p in &path {
            if let Some(slot) = root.get_mut(p) {
                *slot = Some(found);
            }
        }
    }
    root.into_iter()
        .enumerate()
        .map(|(i, r)| r.or_else(|| class_id(i)).unwrap_or(ClassId(0)))
        .collect()
}

/// The root of `c` along the (acyclic) parent relation.
#[cfg(test)]
fn root(parent: &[Option<ClassId>], c: ClassId) -> ClassId {
    roots(parent).get(c.index()).copied().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_are_cut_at_their_smallest_class() {
        // 0 -> 1 -> 2 -> 1 (cycle 1, 2), 3 -> 0, 4 alone.
        let mut parent = vec![
            Some(ClassId(1)),
            Some(ClassId(2)),
            Some(ClassId(1)),
            Some(ClassId(0)),
            None,
        ];
        cut_cycles(&mut parent);
        assert_eq!(parent[1], None, "the smallest of the cycle becomes a root");
        assert_eq!(parent[2], Some(ClassId(1)));
        assert_eq!(root(&parent, ClassId(3)), ClassId(1));
        assert_eq!(root(&parent, ClassId(4)), ClassId(4));
        let mut self_loop = vec![Some(ClassId(0))];
        cut_cycles(&mut self_loop);
        assert_eq!(self_loop[0], None);
    }
}
