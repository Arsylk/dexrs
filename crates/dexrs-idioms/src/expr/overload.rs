//! Overload sets and invocation applicability (JLS §15.12.2), for the boxing pass (which
//! may only change an argument's type when no other overload could take it) and for
//! legalise's casts that make javac pick the called method.
//!
//! The candidates of a call are the methods of the same name visible from the class the
//! reference names and from the class the printed call searches (JLS §15.12.1: the erasure
//! of the receiver's static type, or the class the unqualified call is in), which may be a
//! subclass declaring more overloads: their own methods (and, for a method, those of their
//! superclasses and superinterfaces, private ones of supertypes excluded), DEX-defined or
//! from the class set, synthetic and bridge methods excluded, one per descriptor. A method of the unit
//! counts with the parameters it prints. A method with the descriptor of a bridge a
//! subclass declares is the bridge's target's overridden method (a generic override whose
//! erasure differs), not another overload. Parameter types are erasures (descriptors), which
//! makes applicability an over-approximation: more overloads look applicable than javac
//! finds, so more casts are added, never fewer.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_ast::{Expr, ExprKind, JType};
use dexrs_model::{AccessFlags, MethodId, Prim, StringId, Subtype, TypeId};

use crate::expr::cx::Cx;
use crate::expr::util::method_name;
use crate::typing::widens_prim;

/// How many classes the walk of a candidate set visits at most.
const MAX_CLASSES: usize = 64;

/// One method of an overload set.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    /// The parameter types (erased); `None` for a type the program does not intern.
    pub(crate) params: Vec<Option<JType>>,
    /// Whether the last parameter is variable-arity.
    pub(crate) varargs: bool,
    /// The parameter part of the descriptor, which identifies the candidate.
    pub(crate) key: Box<str>,
}

/// The `JType` of type descriptor `d`, `None` when the program does not intern it.
fn desc_type(cx: &Cx<'_>, d: &str) -> Option<JType> {
    let p = match d {
        "Z" => Prim::Boolean,
        "B" => Prim::Byte,
        "C" => Prim::Char,
        "S" => Prim::Short,
        "I" => Prim::Int,
        "J" => Prim::Long,
        "F" => Prim::Float,
        "D" => Prim::Double,
        _ => {
            if let Some(c) = d.strip_prefix('[') {
                return desc_type(cx, c).map(JType::array_of);
            }
            return cx.symbols().lookup_type(d).map(JType::class);
        }
    };
    Some(JType::Prim(p))
}

/// The parameter descriptors of method descriptor text `(..)R`.
fn param_descs(desc: &str) -> Option<Vec<&str>> {
    let inner = desc.strip_prefix('(')?.split(')').next()?;
    let mut out = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while bytes.get(i) == Some(&b'[') {
            i += 1;
        }
        match bytes.get(i)? {
            b'L' => {
                while *bytes.get(i)? != b';' {
                    i += 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
        out.push(inner.get(start..i)?);
    }
    Some(out)
}

/// The parameter descriptors of method `m`.
fn method_params(cx: &Cx<'_>, m: MethodId) -> Option<Vec<String>> {
    let symbols = cx.symbols();
    let proto = symbols.get_proto(symbols.get_method(m)?.proto)?;
    proto
        .params
        .iter()
        .map(|p| crate::expr::util::type_desc(symbols, *p).map(str::to_owned))
        .collect()
}

/// An overload set and whether it is complete.
pub(crate) type OverloadSet = Rc<(Vec<Candidate>, bool)>;

/// What one pass run learnt about overloads, shared by the bodies it rewrites: the sets
/// already built (by called method and searched class) and, per DEX class, its methods by
/// name, so that neither a set nor a class's method list is scanned again per call.
#[derive(Debug, Default)]
pub(crate) struct OverloadCache {
    sets: BTreeMap<(MethodId, Option<TypeId>), Option<OverloadSet>>,
    /// The sets of extern calls, by the class and name they name and the searched class.
    extern_sets: BTreeMap<(TypeId, Box<str>, Option<TypeId>), Option<OverloadSet>>,
    by_name: BTreeMap<TypeId, BTreeMap<StringId, Vec<usize>>>,
}

/// The overload set of method `m` (its own entry included) for a call that searches class
/// `searched` (the erasure of the printed receiver's type, or the class an unqualified call
/// is in; `None` for the class the reference names alone), and whether it is complete
/// (every class of the walk described by the program); `None` when the program does not
/// describe `m` itself. Built once per pass run and searched class ([`OverloadCache`]),
/// charging the pass's fuel for the classes and methods it visits.
pub(crate) fn candidates(
    cx: &Cx<'_>,
    m: MethodId,
    searched: Option<TypeId>,
) -> Option<OverloadSet> {
    let key = (m, searched);
    if let Some(hit) = cx.overloads.borrow().sets.get(&key) {
        return hit.clone();
    }
    let set = build_candidates(cx, m, searched).map(Rc::new);
    cx.overloads.borrow_mut().sets.insert(key, set.clone());
    set
}

/// The overload set of an extern call (`docs/DEOBF.md` §2.2) of method `name` on class
/// `class` for a call that searches class `searched`, as [`candidates`] builds it for a
/// method with an id: from the class and the name instead of a `MethodId`.
pub(crate) fn extern_candidates(
    cx: &Cx<'_>,
    class: TypeId,
    name: &str,
    searched: Option<TypeId>,
) -> Option<OverloadSet> {
    let key = (class, Box::<str>::from(name), searched);
    if let Some(hit) = cx.overloads.borrow().extern_sets.get(&key) {
        return hit.clone();
    }
    let name_id = cx.symbols().lookup_string(name);
    let set = walk_candidates(cx, class, name, name_id, searched).map(Rc::new);
    cx.overloads
        .borrow_mut()
        .extern_sets
        .insert(key, set.clone());
    set
}

/// The key (parameter descriptors) of method descriptor text `descriptor`.
pub(crate) fn key_of_descriptor(descriptor: &str) -> Option<Box<str>> {
    param_descs(descriptor).map(|d| d.concat().into())
}

/// The positions in `def.methods` of the methods of DEX class `ty` named `name`, from the
/// run's index (built on the first lookup in the class, its methods charged once).
pub(crate) fn methods_named(
    cx: &Cx<'_>,
    ty: TypeId,
    def: &dexrs_model::ClassDef,
    name: StringId,
) -> Vec<usize> {
    let mut cache = cx.overloads.borrow_mut();
    let index = cache.by_name.entry(ty).or_insert_with(|| {
        cx.charge(def.methods.len() as u64);
        let symbols = cx.symbols();
        let mut index: BTreeMap<StringId, Vec<usize>> = BTreeMap::new();
        for (i, md) in def.methods.iter().enumerate() {
            if let Some(sym) = symbols.get_method(md.id) {
                index.entry(sym.name).or_default().push(i);
            }
        }
        index
    });
    index.get(&name).cloned().unwrap_or_default()
}

/// Builds the set [`candidates`] returns.
fn build_candidates(
    cx: &Cx<'_>,
    m: MethodId,
    searched: Option<TypeId>,
) -> Option<(Vec<Candidate>, bool)> {
    let symbols = cx.symbols();
    let sym = symbols.get_method(m)?;
    let name = method_name(symbols, m)?;
    walk_candidates(cx, sym.class, name, Some(sym.name), searched)
}

/// The candidates named `name` (string `name_id`, `None` when the program does not intern
/// it, so that no DEX class declares such a method) from class `start` and the searched
/// class, and whether the set is complete.
fn walk_candidates(
    cx: &Cx<'_>,
    start: TypeId,
    name: &str,
    name_id: Option<StringId>,
    searched: Option<TypeId>,
) -> Option<(Vec<Candidate>, bool)> {
    let program = cx.program();
    let ctor = name == "<init>";
    // The classes the walk starts from: the reference's, and the searched class.
    let mut starts = vec![start];
    if let Some(t) = searched {
        if t != start && !ctor {
            starts.push(t);
        }
    }
    let mut out: Vec<Candidate> = Vec::new();
    // Descriptors already found, and those a class's bridge methods override in its
    // supertypes (a generic override whose erasure differs: javac sees one method).
    let mut seen: BTreeSet<Box<str>> = BTreeSet::new();
    let mut visited: Vec<TypeId> = Vec::new();
    let mut complete = true;
    let mut queue: Vec<TypeId> = starts.clone();
    queue.reverse();
    while let Some(ty) = queue.pop() {
        if visited.contains(&ty) || visited.len() >= MAX_CLASSES {
            continue;
        }
        visited.push(ty);
        cx.charge(1);
        let own = starts.contains(&ty);
        // Bridges of this class hide the methods of its supertypes they override.
        let mut bridges: Vec<Box<str>> = Vec::new();
        if let Some(def) = program.class(ty) {
            let named = name_id.map_or_else(Vec::new, |n| methods_named(cx, ty, def, n));
            for i in named {
                let Some(md) = def.methods.get(i) else {
                    continue;
                };
                cx.charge(1);
                if md.access.is_bridge() {
                    if let Some(descs) = method_params(cx, md.id) {
                        bridges.push(descs.concat().into());
                    }
                    continue;
                }
                if !usable(md.access, own) {
                    continue;
                }
                let descs = method_params(cx, md.id)?;
                let key: Box<str> = descs.concat().into();
                if !seen.insert(key.clone()) {
                    continue;
                }
                let params = match cx.index.method(md.id) {
                    Some((_, ast)) => ast
                        .params
                        .iter()
                        .map(|p| ast.body.local(p.local).map(|d| cx.erasure(&d.ty)))
                        .collect(),
                    None => descs.iter().map(|d| desc_type(cx, d)).collect(),
                };
                out.push(Candidate {
                    params,
                    varargs: md.access.is_varargs(),
                    key,
                });
            }
        } else {
            for fm in program.framework_methods(ty, name) {
                cx.charge(1);
                if fm.decl.access.is_bridge() {
                    if let Some(descs) = param_descs(&fm.descriptor) {
                        bridges.push(descs.concat().into());
                    }
                    continue;
                }
                if !usable(fm.decl.access, own) {
                    continue;
                }
                let descs = param_descs(&fm.descriptor)?;
                let key: Box<str> = descs.concat().into();
                if !seen.insert(key.clone()) {
                    continue;
                }
                out.push(Candidate {
                    params: descs.iter().map(|d| desc_type(cx, d)).collect(),
                    varargs: fm.decl.access.is_varargs(),
                    key,
                });
            }
        }
        seen.extend(bridges);
        if ctor {
            break;
        }
        if let Some(decl) = program.class_decl(ty) {
            if let Some(s) = decl.superclass {
                queue.push(s);
            }
            queue.extend(decl.interfaces.iter().copied());
        } else {
            // A class the program cannot describe (a non-public framework class the
            // platform's declarations leave out): its methods are unknown; its superclass
            // may still be known from the hierarchy.
            complete = false;
            if let Some(s) = program.superclass(ty) {
                queue.push(s);
            }
        }
    }
    if visited.len() >= MAX_CLASSES && !queue.is_empty() {
        complete = false;
    }
    Some((out, complete))
}

/// Whether a method with these flags takes part in overload resolution: not synthetic,
/// not a bridge, and not private unless it is declared by the class the search starts in.
const fn usable(access: AccessFlags, own: bool) -> bool {
    !access.is_synthetic() && !access.is_bridge() && (own || !access.is_private())
}

/// The key (parameter descriptors) of method `m`.
pub(crate) fn key_of(cx: &Cx<'_>, m: MethodId) -> Option<Box<str>> {
    method_params(cx, m).map(|d| d.concat().into())
}

/// How applicable a candidate is to arguments of the given types (JLS §15.12.2.2, .3):
/// `Some(1)` by strict invocation, `Some(2)` by loose invocation (boxing), `None` when
/// not applicable by either; arguments whose types are unknown make it applicable.
pub(crate) fn phase(cx: &Cx<'_>, params: &[Option<JType>], args: &[(JType, bool)]) -> Option<u8> {
    if params.len() != args.len() {
        return None;
    }
    let mut worst = 1;
    for (p, (a, sure)) in params.iter().zip(args) {
        let Some(p) = p else {
            continue;
        };
        if !*sure {
            continue;
        }
        match strict(cx, a, p) {
            Subtype::Yes | Subtype::Unknown => {}
            Subtype::No => {
                if loose(cx, a, p) == Subtype::No {
                    return None;
                }
                worst = 2;
            }
        }
    }
    Some(worst)
}

/// Strict invocation compatibility: identity, widening primitive or widening reference.
fn strict(cx: &Cx<'_>, a: &JType, p: &JType) -> Subtype {
    match (a, p) {
        (JType::Prim(x), JType::Prim(y)) => {
            if widens_prim(*x, *y) {
                Subtype::Yes
            } else {
                Subtype::No
            }
        }
        (JType::Prim(_), _) | (_, JType::Prim(_)) => Subtype::No,
        (JType::Null, _) => Subtype::Yes,
        _ => cx.subtype(&cx.erasure(a), p),
    }
}

/// Loose invocation compatibility: strict, or boxing or unboxing first.
fn loose(cx: &Cx<'_>, a: &JType, p: &JType) -> Subtype {
    match (a, p) {
        (JType::Prim(x), _) if p.is_reference() => match cx.box_of(*x) {
            Some(b) => cx.subtype(&JType::class(b), p),
            None => Subtype::Unknown,
        },
        (_, JType::Prim(y)) => match cx.unboxed(&cx.erasure(a)) {
            Some(x) if widens_prim(x, *y) => Subtype::Yes,
            Some(_) | None => Subtype::No,
        },
        _ => strict(cx, a, p),
    }
}

/// Whether candidate parameters `a` are more specific than `b` (each a subtype of, or
/// widening to, its counterpart).
pub(crate) fn more_specific(cx: &Cx<'_>, a: &[Option<JType>], b: &[Option<JType>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Some(x), Some(y)) => strict(cx, x, y) == Subtype::Yes,
            _ => false,
        })
}

/// Whether a call of `m` with `n` arguments has another overload that could take them:
/// another candidate of the same arity, or a variable-arity one. `None` when the set is
/// unknown or incomplete without one.
pub(crate) fn has_rival(
    cx: &Cx<'_>,
    m: MethodId,
    searched: Option<TypeId>,
    n: usize,
) -> Option<bool> {
    let found = candidates(cx, m, searched)?;
    let (set, complete) = &*found;
    let own = key_of(cx, m)?;
    let rival = set
        .iter()
        .any(|c| c.key != own && (c.params.len() == n || c.varargs));
    // An incomplete set may hide a rival.
    (rival || *complete).then_some(rival)
}

/// The class a call searches for its method (JLS §15.12.1), as far as it differs from the
/// class the reference names: the erasure of the receiver's static type when it is decided,
/// the class the code is in for an unqualified instance call; `None` for `super` calls,
/// static calls and creations, which search the class the reference names.
pub(crate) fn searched_class(cx: &Cx<'_>, e: &Expr) -> Option<TypeId> {
    let ExprKind::Call { recv, kind, .. } = &e.kind else {
        return None;
    };
    match recv.as_deref() {
        Some(r) if matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_)) => None,
        Some(r) => match cx.erasure(&cx.sure_type(r)?) {
            JType::Class { ty, .. } => Some(ty),
            _ => None,
        },
        None if *kind == dexrs_model::InvokeKind::Static => None,
        None => Some(cx.class.ty),
    }
}

/// The argument expressions' types and whether each is decided.
pub(crate) fn arg_types(cx: &Cx<'_>, args: &[Expr]) -> Vec<(JType, bool)> {
    args.iter()
        .map(|a| {
            if matches!(a.kind, ExprKind::Lambda { .. } | ExprKind::MethodRef { .. }) {
                return (a.ty.clone(), false);
            }
            let t = cx.typed(a);
            (t.ty, t.sure)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::param_descs;

    #[test]
    fn descriptors_split_into_parameters() {
        assert_eq!(
            param_descs("(I[Ljava/lang/String;J[[ZLa/B;)V").unwrap(),
            ["I", "[Ljava/lang/String;", "J", "[[Z", "La/B;"]
        );
        assert_eq!(param_descs("()V").unwrap(), Vec::<&str>::new());
        assert!(param_descs("(La/B").is_none(), "an unterminated class name");
        assert!(param_descs("I)V").is_none());
    }
}
