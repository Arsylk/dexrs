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
use dexrs_kotlin::{KotlinProgram, RuntimeRole, StrippedKotlinMode};
use dexrs_model::{ClassId, Enclosing, MethodId, Program, Subtype, TypeId};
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
    let u = memberships(program, decl_refs, None);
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
///
/// When `kotlin` is `Some(kp)` with `kp.options().stripped != StrippedKotlinMode::Off`, rule (2)
/// also admits metadata-stripped Kotlin coroutine state-machine classes, single-use Kotlin lambda
/// classes, and same-package single-owner companion classes whose `ACC_SYNTHETIC` / enclosing
/// annotations were stripped by R8. Under `--target java` (`kotlin == None`) and default
/// `--kotlin-stripped=off`, unit memberships are completely unchanged.
pub(crate) fn memberships(
    program: &Program<'_>,
    decl_refs: &DeclRefs,
    kotlin: Option<&KotlinProgram>,
) -> Units {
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
    let stripped_kotlin = kotlin.filter(|kp| kp.options().stripped != StrippedKotlinMode::Off);
    let has_strong_runtime = stripped_kotlin.is_some_and(|kp| {
        let rt = kp.runtime();
        rt.get(RuntimeRole::Unit).is_resolved()
            || rt.get(RuntimeRole::FunctionFamily).is_resolved()
            || rt.get(RuntimeRole::Continuation).is_resolved()
            || rt.get(RuntimeRole::Composer).is_resolved()
    });
    // Rule (2): candidates are synthetic tops without an enclosing annotation (plus stripped
    // Kotlin state-machine / lambda / same-package companion tops under `--kotlin-stripped`).
    let candidates: Vec<ClassId> = ids
        .iter()
        .copied()
        .filter(|&c| {
            parent_of(c).is_none()
                && top1_of(c) == c
                && is_rule2(program, stripped_kotlin, has_strong_runtime, c)
        })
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
        // A class cannot extend or implement its own member (JLS §8.1.4).
        if program.is_subtype(program.class_by_id(t).ty, program.class_by_id(own).ty)
            == Subtype::Yes
        {
            continue;
        }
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

/// Whether class `c` is a candidate of rule (2): synthetic with no enclosing annotation, or
/// (under `--kotlin-stripped=auto|all`) an enclosing-stripped Kotlin coroutine state-machine
/// class, single-use Kotlin lambda class, or same-package companion class.
fn is_rule2(
    program: &Program<'_>,
    stripped_kotlin: Option<&KotlinProgram>,
    has_strong_runtime: bool,
    c: ClassId,
) -> bool {
    let def = program.class_by_id(c);
    let no_enclosing = program
        .class_decl(def.ty)
        .is_none_or(|d| matches!(d.enclosing, Enclosing::None));
    if !no_enclosing {
        return false;
    }
    let synthetic = def.access.is_synthetic()
        || program
            .class_decl(def.ty)
            .is_some_and(|d| d.class_access.is_synthetic());
    if synthetic {
        return true;
    }
    let Some(kp) = stripped_kotlin else {
        return false;
    };
    let facts = kp.facts();
    if facts.machine(c).is_some() {
        return true;
    }
    if has_strong_runtime && facts.is_lambda_class(c) {
        return true;
    }
    if let Some(&outer) = facts
        .companions()
        .get(&c)
        .or_else(|| facts.structural_companions().get(&c))
    {
        if let Some(outer_def) = program.get_class_by_id(outer) {
            let s = program.symbols();
            let c_pkg = s.type_desc(def.ty).rsplit_once('/').map(|(p, _)| p);
            let o_pkg = s.type_desc(outer_def.ty).rsplit_once('/').map(|(p, _)| p);
            if c_pkg == o_pkg {
                return true;
            }
        }
    }
    false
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

    #[test]
    fn stripped_suspend_lambda_joins_sole_creator_only_under_stripped_mode() {
        use dexrs_format::Dex;
        use dexrs_format::bytes::encode_uleb128;
        use dexrs_format::header::adler32;
        use dexrs_ir::Fuel;
        use dexrs_kotlin::{KotlinOptions, plan as kotlin_plan};
        use dexrs_model::Role;

        // Build a minimal DEX with:
        // - `Lkotlin/coroutines/Continuation;` (interface)
        // - `Lkotlin/coroutines/jvm/internal/SuspendLambda;` (abstract class implementing Continuation)
        // - `Lp/SingleSL;` (non-synthetic, no EnclosingMethod, extends SuspendLambda, referenced only by `Lp/Owner;`)
        // - `Lp/MultiSL;` (non-synthetic, no EnclosingMethod, extends SuspendLambda, referenced by BOTH `Lp/Owner;` and `Lp/Other;`)
        // - `Lp/Owner;` (references SingleSL and MultiSL)
        // - `Lp/Other;` (references MultiSL)
        struct Cls<'a> {
            desc: &'a str,
            sup: &'a str,
            access: u32,
            methods: Vec<(&'a str, u32, Vec<u16>)>,
        }
        let strings: Vec<&str> = vec![
            "()V",
            "<init>",
            "Ljava/lang/Object;",
            "Lkotlin/coroutines/Continuation;",
            "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
            "Lp/MultiSL;",
            "Lp/Other;",
            "Lp/Owner;",
            "Lp/SingleSL;",
            "V",
            "use",
        ];
        let str_idx = |s: &str| strings.binary_search(&s).unwrap() as u32;
        let types: Vec<&str> = vec![
            "Ljava/lang/Object;",
            "Lkotlin/coroutines/Continuation;",
            "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
            "Lp/MultiSL;",
            "Lp/Other;",
            "Lp/Owner;",
            "Lp/SingleSL;",
            "V",
        ];
        let type_idx = |t: &str| types.binary_search(&t).unwrap() as u32;
        // Single proto: ()V
        let methods: Vec<(&str, &str)> = vec![
            ("Lp/MultiSL;", "<init>"),
            ("Lp/Other;", "use"),
            ("Lp/Owner;", "use"),
            ("Lp/SingleSL;", "<init>"),
        ];
        let method_idx = |c: &str, n: &str| {
            methods
                .iter()
                .position(|&(cc, nn)| cc == c && nn == n)
                .unwrap() as u32
        };

        let classes = vec![
            Cls {
                desc: "Lkotlin/coroutines/Continuation;",
                sup: "Ljava/lang/Object;",
                access: 0x0601,
                methods: Vec::new(),
            },
            Cls {
                desc: "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
                sup: "Ljava/lang/Object;",
                access: 0x0401,
                methods: Vec::new(),
            },
            Cls {
                desc: "Lp/SingleSL;",
                sup: "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
                access: 0x0011,
                methods: vec![("<init>", 0x10001, vec![0x000e])],
            },
            Cls {
                desc: "Lp/MultiSL;",
                sup: "Lkotlin/coroutines/jvm/internal/SuspendLambda;",
                access: 0x0011,
                methods: vec![("<init>", 0x10001, vec![0x000e])],
            },
            Cls {
                desc: "Lp/Owner;",
                sup: "Ljava/lang/Object;",
                access: 0x0011,
                methods: vec![(
                    "use",
                    0x0009,
                    // new-instance v0, SingleSL; invoke-direct {v0}, SingleSL.<init>()V
                    // new-instance v0, MultiSL;  invoke-direct {v0}, MultiSL.<init>()V; return-void
                    vec![
                        0x0022,
                        type_idx("Lp/SingleSL;") as u16,
                        0x1070,
                        method_idx("Lp/SingleSL;", "<init>") as u16,
                        0x0000,
                        0x0022,
                        type_idx("Lp/MultiSL;") as u16,
                        0x1070,
                        method_idx("Lp/MultiSL;", "<init>") as u16,
                        0x0000,
                        0x000e,
                    ],
                )],
            },
            Cls {
                desc: "Lp/Other;",
                sup: "Ljava/lang/Object;",
                access: 0x0011,
                methods: vec![(
                    "use",
                    0x0009,
                    vec![
                        0x0022,
                        type_idx("Lp/MultiSL;") as u16,
                        0x1070,
                        method_idx("Lp/MultiSL;", "<init>") as u16,
                        0x0000,
                        0x000e,
                    ],
                )],
            },
        ];

        let string_ids_off = 0x70usize;
        let type_ids_off = string_ids_off + 4 * strings.len();
        let proto_ids_off = type_ids_off + 4 * types.len();
        let method_ids_off = proto_ids_off + 12;
        let class_defs_off = method_ids_off + 8 * methods.len();
        let data_base = class_defs_off + 32 * classes.len();

        let mut data: Vec<u8> = Vec::new();
        let align4 = |d: &mut Vec<u8>| {
            while d.len() % 4 != 0 {
                d.push(0);
            }
        };
        let mut str_offs = Vec::new();
        for s in &strings {
            str_offs.push((data_base + data.len()) as u32);
            encode_uleb128(s.len() as u32, &mut data);
            data.extend_from_slice(s.as_bytes());
            data.push(0);
        }
        let mut cd_offs = Vec::new();
        for c in &classes {
            if c.methods.is_empty() {
                cd_offs.push(0u32);
                continue;
            }
            let mut dm = Vec::new();
            for (mname, acc, insns) in &c.methods {
                align4(&mut data);
                let coff = (data_base + data.len()) as u32;
                let regs: u16 = 1;
                let ins: u16 = u16::from(*acc & 0x0008 == 0);
                let outs: u16 = 1;
                data.extend(regs.to_le_bytes());
                data.extend(ins.to_le_bytes());
                data.extend(outs.to_le_bytes());
                data.extend(0u16.to_le_bytes());
                data.extend(0u32.to_le_bytes());
                data.extend((insns.len() as u32).to_le_bytes());
                for w in insns {
                    data.extend(w.to_le_bytes());
                }
                dm.push((method_idx(c.desc, mname), *acc, coff));
            }
            dm.sort_by_key(|&(id, _, _)| id);
            let off = (data_base + data.len()) as u32;
            encode_uleb128(0, &mut data);
            encode_uleb128(0, &mut data);
            encode_uleb128(dm.len() as u32, &mut data);
            encode_uleb128(0, &mut data);
            let mut prev = 0u32;
            for (mid, acc, coff) in dm {
                encode_uleb128(mid - prev, &mut data);
                encode_uleb128(acc, &mut data);
                encode_uleb128(coff, &mut data);
                prev = mid;
            }
            cd_offs.push(off);
        }
        align4(&mut data);
        let map_off = (data_base + data.len()) as u32;
        let map: &[(u16, usize, usize)] = &[
            (0x0000, 1, 0),
            (0x0001, strings.len(), string_ids_off),
            (0x0002, types.len(), type_ids_off),
            (0x0003, 1, proto_ids_off),
            (0x0005, methods.len(), method_ids_off),
            (0x0006, classes.len(), class_defs_off),
            (0x1000, 1, map_off as usize),
        ];
        data.extend((map.len() as u32).to_le_bytes());
        for &(kind, count, at) in map {
            data.extend(kind.to_le_bytes());
            data.extend([0u8, 0]);
            data.extend((count as u32).to_le_bytes());
            data.extend((at as u32).to_le_bytes());
        }

        let mut out = vec![0u8; data_base];
        let u32_at = |buf: &mut [u8], at: usize, v: u32| {
            buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        };
        let u16_at = |buf: &mut [u8], at: usize, v: u16| {
            buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
        };
        out[..8].copy_from_slice(b"dex\n035\0");
        u32_at(&mut out, 32, (data_base + data.len()) as u32);
        u32_at(&mut out, 36, 0x70);
        u32_at(&mut out, 40, 0x1234_5678);
        u32_at(&mut out, 52, map_off);
        u32_at(&mut out, 56, strings.len() as u32);
        u32_at(&mut out, 60, string_ids_off as u32);
        u32_at(&mut out, 64, types.len() as u32);
        u32_at(&mut out, 68, type_ids_off as u32);
        u32_at(&mut out, 72, 1);
        u32_at(&mut out, 76, proto_ids_off as u32);
        u32_at(&mut out, 88, methods.len() as u32);
        u32_at(&mut out, 92, method_ids_off as u32);
        u32_at(&mut out, 96, classes.len() as u32);
        u32_at(&mut out, 100, class_defs_off as u32);
        u32_at(&mut out, 104, data.len() as u32);
        u32_at(&mut out, 108, data_base as u32);
        for (i, &off) in str_offs.iter().enumerate() {
            u32_at(&mut out, string_ids_off + 4 * i, off);
        }
        for (i, t) in types.iter().enumerate() {
            u32_at(&mut out, type_ids_off + 4 * i, str_idx(t));
        }
        u32_at(&mut out, proto_ids_off, str_idx("V"));
        u32_at(&mut out, proto_ids_off + 4, type_idx("V"));
        u32_at(&mut out, proto_ids_off + 8, 0);
        for (i, &(c, n)) in methods.iter().enumerate() {
            let at = method_ids_off + 8 * i;
            u16_at(&mut out, at, type_idx(c) as u16);
            u16_at(&mut out, at + 2, 0);
            u32_at(&mut out, at + 4, str_idx(n));
        }
        for (i, (c, &cd_off)) in classes.iter().zip(&cd_offs).enumerate() {
            let at = class_defs_off + 32 * i;
            u32_at(&mut out, at, type_idx(c.desc));
            u32_at(&mut out, at + 4, c.access);
            u32_at(&mut out, at + 8, type_idx(c.sup));
            u32_at(&mut out, at + 16, u32::MAX);
            u32_at(&mut out, at + 24, cd_off);
        }
        out.extend(data);
        let csum = adler32(&out[12..]);
        u32_at(&mut out, 8, csum);

        let dex = Dex::open(&out).unwrap();
        let mut program = Program::new();
        program.add_dex("classes.dex", dex, Role::Primary).unwrap();
        program.finish().unwrap();
        program.build_xrefs();
        let decl_refs = crate::plan::refs::collect(&program);
        let cid = |d: &str| {
            program
                .class_id(program.symbols().lookup_type(d).unwrap())
                .unwrap()
        };
        let single_sl = cid("Lp/SingleSL;");
        let multi_sl = cid("Lp/MultiSL;");
        let owner = cid("Lp/Owner;");

        // 1. `--target java` (`kotlin = None`): both stay their own singleton units.
        let u_java = memberships(&program, &decl_refs, None);
        assert_eq!(u_java.top[single_sl.index()], single_sl);
        assert_eq!(u_java.top[multi_sl.index()], multi_sl);

        // 2. `--kotlin-stripped=off`: identical to Java!
        let lift = |_: MethodId| None;
        let opts_off = KotlinOptions::default();
        let mut fuel = Fuel::new(opts_off.budgets.plan);
        let kp_off = kotlin_plan(&program, &opts_off, &lift, &mut fuel);
        let u_off = memberships(&program, &decl_refs, Some(&kp_off));
        assert_eq!(u_off.top[single_sl.index()], single_sl);
        assert_eq!(u_off.top[multi_sl.index()], multi_sl);

        // 3. `--kotlin-stripped=auto`: `SingleSL` joins `Owner`; `MultiSL` stays its own unit!
        let opts_auto = KotlinOptions {
            stripped: StrippedKotlinMode::Auto,
            ..KotlinOptions::default()
        };
        let mut fuel = Fuel::new(opts_auto.budgets.plan);
        let kp_auto = kotlin_plan(&program, &opts_auto, &lift, &mut fuel);
        let u_auto = memberships(&program, &decl_refs, Some(&kp_auto));
        assert_eq!(
            u_auto.top[single_sl.index()],
            owner,
            "single-creator stripped SuspendLambda must join Owner under Auto"
        );
        assert_eq!(
            u_auto.top[multi_sl.index()],
            multi_sl,
            "multi-creator stripped SuspendLambda must stay its own unit"
        );
    }
}
