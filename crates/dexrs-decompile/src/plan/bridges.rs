//! Bridge methods javac regenerates (`docs/DECOMPILE.md` §9, "Members not printed").
//!
//! A bridge is hidden when it is not static and javac regenerates it from the printed
//! declarations. It must override a method of a supertype and forward to a non-bridge
//! instance method of the same name and parameter count with another descriptor: one its
//! class declares, or else one its class inherits from a superclass (kotlinc's bridge
//! `compare(Object, Object)` in `class C : B(), Comparator<String>` calling the
//! `compare(String, String)` that the open class `B` declares; javac writes that bridge
//! itself, with `invoke-super`, for `class C extends B implements Comparator<String>`).
//! javac then writes the bridge again when that method overrides the bridged one in the
//! printed source:
//!
//! - with the same parameter types (a covariant return), always: the printed parameter
//!   types are the descriptor's, generic or not;
//! - with other parameter types, only through a parameterised supertype: the class, and
//!   every class of the program between it and the class declaring the bridged method,
//!   must print its generic header. A class listed by `erase_class`, or one without a
//!   `Signature` (R8 without `-keepattributes Signature`) or with one that does not parse,
//!   prints its erased header, so the bridge prints too: an explicit `put(Object)` beside
//!   `put(String)` in a raw subclass is legal and keeps the dispatch. The skeleton also
//!   prints it when the class's own generic header falls back to its erasure for a hole.
//!
//! This is the rule of the units of a `--target kotlin` run, whose bridges kotlinc writes. A
//! `--target java` run takes its bridges from the program-wide table of
//! [`headers`](super::headers) instead, which reads this module's [`forwarded`] only.
//!
//! The alias table treats a regenerated bridge and its target as one source method: they
//! are one override group, renamed or kept together, and neither is renamed for sharing a
//! parameter list.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_idioms::HierarchyPlan;
use dexrs_model::{
    AccessFlags, ClassDef, ClassId, InvokeKind, MethodDef, MethodId, Overridden, Program, Subtype,
    TypeId,
};
use rayon::prelude::*;

/// How many supertypes the walk from a bridge's class to a bridged method's class visits
/// at most; past it the bridge prints.
const MAX_PATH_WALK: usize = 4096;

/// The bridges javac regenerates, each with the method it forwards to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bridges {
    target: BTreeMap<MethodId, MethodId>,
}

impl Bridges {
    /// Finds every regenerated bridge of `program`, the classes of `erased` printing their
    /// erased headers.
    pub(crate) fn compute(program: &Program<'_>, erased: &BTreeSet<ClassId>) -> Self {
        let classes: Vec<&ClassDef> = program.classes().collect();
        let found: Vec<Vec<(MethodId, MethodId)>> = classes
            .par_iter()
            .map(|c| {
                c.methods
                    .iter()
                    .filter_map(|m| regenerated(program, c, m, erased).map(|t| (m.id, t.target)))
                    .collect()
            })
            .collect();
        Self {
            target: found.into_iter().flatten().collect(),
        }
    }

    /// The bridges and duplicates `plan` hides.
    pub(crate) fn of(plan: &HierarchyPlan) -> Self {
        Self {
            target: plan.hidden.iter().map(|(&b, h)| (b, h.target)).collect(),
        }
    }

    /// The method bridge `m` forwards to, when javac regenerates `m`.
    pub(crate) fn target(&self, m: MethodId) -> Option<MethodId> {
        self.target.get(&m).copied()
    }

    /// Every regenerated bridge with its target, in bridge order.
    pub(crate) fn pairs(&self) -> impl Iterator<Item = (MethodId, MethodId)> + '_ {
        self.target.iter().map(|(&b, &t)| (b, t))
    }
}

/// A bridge javac regenerates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Regenerated {
    /// The method it forwards to: its declaration when the program defines it.
    pub target: MethodId,
    /// Whether the target has other parameter types, so javac regenerates the bridge only
    /// through the class's generic header.
    pub needs_generic_header: bool,
    /// Whether the target is a method the class inherits from a superclass, not one it
    /// declares.
    pub inherited: bool,
}

/// The method that bridge `m` of `class` forwards to, when javac regenerates the bridge
/// from the printed declarations; the classes of `erased` print their erased headers.
pub(crate) fn regenerated(
    program: &Program<'_>,
    class: &ClassDef,
    m: &MethodDef,
    erased: &BTreeSet<ClassId>,
) -> Option<Regenerated> {
    if !m.access.is_bridge() || m.access.is_static() || m.code.is_none() {
        return None;
    }
    let (target, inherited) = forwarded(program, class, m, false)?;
    let s = program.symbols();
    let params = &s.get_proto(s.get_method(m.id)?.proto)?.params;
    let over = program.overridden_by(m.id);
    if over.is_empty() {
        return None;
    }
    let same_params = s
        .get_method(target)
        .and_then(|t| s.get_proto(t.proto))
        .is_some_and(|p| p.params == *params);
    if same_params {
        return Some(Regenerated {
            target,
            needs_generic_header: false,
            inherited,
        });
    }
    // Every class between `class` and each bridged method's class prints generically.
    for o in over {
        let declaring = match o {
            Overridden::Method(id) => s.get_method(id).map(|x| x.class),
            Overridden::Framework { ty, .. } => Some(ty),
        }?;
        if !generic_path(program, class.ty, declaring, erased) {
            return None;
        }
    }
    Some(Regenerated {
        target,
        needs_generic_header: true,
        inherited,
    })
}

/// The method bridge `m` of `class` forwards to and whether the class inherits it. With
/// `java` (the table of [`headers`](super::headers)), an inherited one with the bridge's
/// parameter types may be abstract, and a method with the bridge flag alone, which kotlinc
/// gives the forwarders to an interface's `DefaultImpls`, counts as source.
pub(crate) fn forwarded(
    program: &Program<'_>,
    class: &ClassDef,
    m: &MethodDef,
    java: bool,
) -> Option<(MethodId, bool)> {
    let s = program.symbols();
    let sym = s.get_method(m.id)?;
    let params = &s.get_proto(sym.proto)?.params;
    let forwarder = |a: AccessFlags| a.is_bridge() && (!java || a.is_synthetic());
    let candidates: Vec<MethodId> = class
        .methods
        .iter()
        .filter(|t| {
            t.id != m.id
                && !forwarder(t.access)
                && !t.access.is_static()
                && !t.access.is_constructor()
                && s.get_method(t.id).is_some_and(|ts| {
                    ts.name == sym.name
                        && ts.proto != sym.proto
                        && s.get_proto(ts.proto)
                            .is_some_and(|p| p.params.len() == params.len())
                })
        })
        .map(|t| t.id)
        .collect();
    let own = if candidates.is_empty() {
        None
    } else {
        program.callees(m.id).find_map(|(_, callee, kind)| {
            if candidates.contains(&callee) {
                return Some(callee);
            }
            // Called through a supertype of the class, on the same instance (kotlinc
            // names the interface that narrowed the return type).
            let cs = s.get_method(callee)?;
            (java
                && matches!(kind, InvokeKind::Virtual | InvokeKind::Interface)
                && cs.name == sym.name
                && program.is_subtype(class.ty, cs.class) == Subtype::Yes)
                .then(|| {
                    candidates
                        .iter()
                        .copied()
                        .find(|&t| s.get_method(t).is_some_and(|x| x.proto == cs.proto))
                })
                .flatten()
        })
    };
    Some(match own {
        Some(t) => (t, false),
        None => (
            inherited_target(program, class, m.id, sym, params.len(), java)?,
            true,
        ),
    })
}

/// The method bridge `bridge` of class `class` (symbol `sym`, `arity` parameters) forwards
/// to when its class does not declare it: the first method it calls through `invoke-virtual`
/// or `invoke-super` with the bridge's name and arity and another descriptor that resolves
/// to an instance method of a proper superclass (of the program or the framework) that is
/// neither private, abstract nor a bridge. The declaration's id when the program defines
/// it, else the reference's.
fn inherited_target(
    program: &Program<'_>,
    class: &ClassDef,
    bridge: MethodId,
    sym: &dexrs_model::MethodSym,
    arity: usize,
    java: bool,
) -> Option<MethodId> {
    let s = program.symbols();
    let forwarder = |a: AccessFlags| a.is_bridge() && (!java || a.is_synthetic());
    program.callees(bridge).find_map(|(_, callee, kind)| {
        let cs = s.get_method(callee)?;
        // A bridge that only widens the return type may call an abstract method too, one of
        // an interface the abstract class implements included (kotlinc).
        let widened = java && s.get_proto(cs.proto)?.params == s.get_proto(sym.proto)?.params;
        if !(matches!(kind, InvokeKind::Virtual | InvokeKind::Super)
            || (widened && kind == InvokeKind::Interface))
        {
            return None;
        }
        if cs.name != sym.name
            || cs.proto == sym.proto
            || s.get_proto(cs.proto)?.params.len() != arity
        {
            return None;
        }
        let (declaring, decl) = program.resolve_method_decl(callee, kind)?;
        let a = decl.access;
        if declaring == class.ty
            || a.is_static()
            || a.is_private()
            || (a.is_abstract() && !widened)
            || forwarder(a)
            || a.is_constructor()
            || program
                .class_decl(declaring)
                .is_none_or(|d| d.access.is_interface() && !widened)
            || program.is_subtype(class.ty, declaring) != Subtype::Yes
        {
            return None;
        }
        let def = program
            .resolve_method_def(callee, kind)
            .and_then(|(c, i)| program.get_class_by_id(c)?.methods.get(i).map(|d| d.id));
        Some(def.unwrap_or(callee))
    })
}

/// Whether every class of the program from `from` (included) up to `to` (excluded), on any
/// supertype path between them, prints its generic header: it is not erased and has a
/// `Signature` that parses.
fn generic_path(
    program: &Program<'_>,
    from: TypeId,
    to: TypeId,
    erased: &BTreeSet<ClassId>,
) -> bool {
    let mut queue: VecDeque<TypeId> = VecDeque::from([from]);
    let mut seen: BTreeSet<TypeId> = BTreeSet::from([from]);
    let mut visited = 0usize;
    while let Some(t) = queue.pop_front() {
        visited += 1;
        if visited > MAX_PATH_WALK {
            return false;
        }
        if t == to {
            continue;
        }
        let Some(def) = program.class(t) else {
            // A framework class prints nothing: javac reads its generic header.
            continue;
        };
        if t != from && program.is_subtype(t, to) == Subtype::No {
            continue;
        }
        if !prints_generic_header(program, def, erased) {
            return false;
        }
        let Some(decl) = program.class_decl(t) else {
            return false;
        };
        for sup in decl
            .superclass
            .into_iter()
            .chain(decl.interfaces.iter().copied())
        {
            if seen.insert(sup) {
                queue.push_back(sup);
            }
        }
    }
    true
}

/// Whether class `def` prints its generic header: not erased, with a `Signature` that
/// parses.
pub(crate) fn prints_generic_header(
    program: &Program<'_>,
    def: &ClassDef,
    erased: &BTreeSet<ClassId>,
) -> bool {
    if erased.contains(&def.id) {
        return false;
    }
    program
        .class_decl(def.ty)
        .and_then(|d| d.signature)
        .is_some_and(|sig| dexrs_types::signature::parse_class(&sig).is_ok())
}
