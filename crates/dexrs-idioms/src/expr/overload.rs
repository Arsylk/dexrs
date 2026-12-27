//! Overload sets and invocation applicability (JLS §15.12.2), for the boxing pass (which
//! may only change an argument's type when no other overload could take it) and for
//! legalise's casts that make javac pick the called method.
//!
//! The candidates of a call are the methods of the same name visible from the class the
//! reference names and from the class the printed call searches (JLS §15.12.1: the erasure
//! of the receiver's static type, or the class the unqualified call is in), which may be a
//! subclass declaring more overloads: their own methods (and, for a method, those of their
//! superclasses and superinterfaces, private ones of supertypes excluded), DEX-defined or
//! from the class set, bridge methods, the synthetic methods of the class set and those of
//! the unit that a pass hid excluded, one per descriptor. A method
//! of the unit counts with the parameters it prints. A method with the descriptor of a
//! bridge a subclass declares is the bridge's target's overridden method (a generic override
//! whose erasure differs), not another overload. Parameter types are erasures
//! (descriptors), which makes applicability an over-approximation: more overloads look
//! applicable than javac finds, so more casts are added, never fewer.
//!
//! Names are the printed ones (`docs/DECOMPILE.md` §8, "Legalise and printed names"): the
//! called method's alias, and each DEX class's methods by their aliases
//! ([`AliasTable::method_name`]), so that a method the alias table renamed meets every
//! method javac sees under that name; framework methods are never renamed. The walk covers
//! the printed call's searched class and its supertypes, which for a call through a
//! subclass-typed receiver are the subtype and its supertypes the contract names. The
//! methods of the called method's DEX name join the set too ([`LookupNames`]): the printed
//! and the DEX lookups disagree for a method the plan's own rules renamed (`m<id>`, a method
//! sharing its parameters with another of its class), whose DEX-named rivals javac does not
//! see; they only add casts, the safe direction, and keep the output with no plugin what it
//! was before lookups went by printed names.
//!
//! [`AliasTable::method_name`]: dexrs_ast::AliasTable::method_name

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use dexrs_ast::{Expr, ExprKind, JType};
use dexrs_model::{AccessFlags, MethodId, Prim, StringId, Subtype, TypeId};

use crate::expr::cx::Cx;
use crate::typing::widens_prim;

// The widened boxing and array initialiser passes of the tidy passes (`docs/DECOMPILE.md`
// §8.1) live beside the plain passes they widen, in modules the expression registry keeps
// private; the tidy registry (`crate::tidy::expr`) reaches them through these re-exports.
pub(crate) use super::array_init::WidenedArrayInit;
pub(crate) use super::boxing::WidenedBoxing;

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

/// Maximum number of DEX classes retained in the per-thread `by_name` index across units
/// of the same `Program`/`Plan` (bounds memory to < 1 MiB per worker thread).
const MAX_CACHED_CLASSES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ProgramKey {
    program_id: u64,
    program_finished: bool,
    dex_count: usize,
    plan_id: u64,
}

/// What one pass run learnt about overloads, shared by the bodies it rewrites: the sets
/// already built (by called method and searched class) and, per DEX class, its methods by
/// printed name and by DEX name, so that neither a set nor a class's method list is scanned
/// again per call. `by_name` depends only on `(Program, Plan)` and is reused across passes
/// and units on the same thread while `charged_in_run` preserves exact per-run fuel parity.
#[derive(Debug, Default)]
pub(crate) struct OverloadCache {
    program_key: Option<ProgramKey>,
    sets: BTreeMap<(MethodId, Option<TypeId>), Option<OverloadSet>>,
    /// The sets of extern calls, by the class and name they name and the searched class.
    extern_sets: BTreeMap<(TypeId, Box<str>, Option<TypeId>), Option<OverloadSet>>,
    by_name: HashMap<TypeId, ClassNames>,
    charged_in_run: BTreeSet<TypeId>,
}

/// The methods of one DEX class by name, as positions in its `def.methods`.
#[derive(Debug, Default)]
struct ClassNames {
    /// By printed name.
    printed: HashMap<Box<str>, Vec<usize>>,
    /// By DEX name.
    dex: HashMap<StringId, Vec<usize>>,
}

thread_local! {
    static THREAD_OVERLOAD_CACHE: RefCell<Option<OverloadCache>> = const { RefCell::new(None) };
}

/// RAII lease on the per-thread [`OverloadCache`], preserving the `(Program, Plan)`-scoped
/// `by_name` index across pass runs while clearing per-run `sets`, `extern_sets`, and
/// `charged_in_run`. Panic-safe and re-entrancy-safe.
pub(crate) struct OverloadLease {
    cache: RefCell<OverloadCache>,
}

impl OverloadLease {
    pub(crate) fn acquire(facts: &crate::facts::UnitFacts<'_>) -> Self {
        let key = ProgramKey {
            program_id: facts.program.instance_id(),
            program_finished: facts.program.is_finished(),
            dex_count: facts.program.dex_count(),
            plan_id: facts.plan.instance_id(),
        };
        let mut cache = THREAD_OVERLOAD_CACHE
            .with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
            .unwrap_or_default();
        if cache.program_key != Some(key) {
            cache.by_name.clear();
            cache.program_key = Some(key);
        } else if cache.by_name.len() > MAX_CACHED_CLASSES {
            cache.by_name.clear();
        }
        cache.sets.clear();
        cache.extern_sets.clear();
        cache.charged_in_run.clear();
        Self {
            cache: RefCell::new(cache),
        }
    }

    pub(crate) fn as_ref_cell(&self) -> &RefCell<OverloadCache> {
        &self.cache
    }
}

impl Drop for OverloadLease {
    fn drop(&mut self) {
        let cache = std::mem::take(self.cache.get_mut());
        THREAD_OVERLOAD_CACHE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                *g = Some(cache);
            }
        });
    }
}

/// The names a member lookup goes by: the name the member prints under, and its DEX name
/// when it differs (see the module documentation).
#[derive(Clone, Copy, Debug)]
pub(crate) struct LookupNames<'a> {
    /// The printed name.
    pub(crate) printed: &'a str,
    /// The DEX name, when it differs from the printed one.
    pub(crate) dex: Option<&'a str>,
}

impl<'a> LookupNames<'a> {
    /// The names of a member printed as `printed` whose DEX name is `dex`.
    pub(crate) fn new(printed: &'a str, dex: Option<&'a str>) -> Self {
        Self {
            printed,
            dex: dex.filter(|d| *d != printed),
        }
    }

    /// The names of method `m` (its alias and its DEX name), `None` for an id foreign to
    /// the program.
    pub(crate) fn of_method(cx: &Cx<'a>, m: MethodId) -> Option<Self> {
        let printed = printed_method_name(cx, m)?;
        Some(Self::new(
            printed,
            crate::expr::util::method_name(cx.symbols(), m),
        ))
    }

    /// The distinct names, printed first.
    pub(crate) fn iter(self) -> impl Iterator<Item = &'a str> {
        std::iter::once(self.printed).chain(self.dex)
    }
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
    let ctor = LookupNames::of_method(cx, m)?.printed == "<init>";
    // A creation or a `super(..)` call searches the class it names, which may stand for the
    // class declaring the constructor only when that class has no more than it declares.
    let searched = searched.filter(|&t| {
        !ctor
            || cx.symbols().get_method(m).is_none_or(|x| x.class != t)
            || !passed_ctors(cx, t).is_empty()
    });
    let key = (m, searched);
    if let Some(hit) = cx.overloads.borrow().sets.get(&key) {
        return hit.clone();
    }
    let set = match searched {
        Some(t) if ctor => ctor_candidates(cx, m, t),
        _ => build_candidates(cx, m, searched),
    }
    .map(Rc::new);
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
    let set = walk_candidates(cx, class, LookupNames::new(name, None), searched).map(Rc::new);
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

/// The printed name of method `m` (its alias, else its own name), `None` for an id foreign
/// to the program.
pub(crate) fn printed_method_name<'a>(cx: &Cx<'a>, m: MethodId) -> Option<&'a str> {
    let symbols = cx.symbols();
    symbols.get_method(m)?;
    Some(cx.facts.plan.aliases().method_name(symbols, m))
}

/// The positions in `def.methods`, in order, of the methods of DEX class `ty` printed as one
/// of `names` (under their aliases, `docs/DECOMPILE.md` §8, "Legalise and printed names")
/// or whose DEX name is one of them, from the run's index (built on the first lookup in the
/// class, its methods charged once).
pub(crate) fn methods_named(
    cx: &Cx<'_>,
    ty: TypeId,
    def: &dexrs_model::ClassDef,
    names: LookupNames<'_>,
) -> Vec<usize> {
    let symbols = cx.symbols();
    let mut cache = cx.overloads.borrow_mut();
    if cache.charged_in_run.insert(ty) {
        cx.charge(def.methods.len() as u64);
    }
    let index = cache.by_name.entry(ty).or_insert_with(|| {
        let mut index = ClassNames::default();
        for (i, md) in def.methods.iter().enumerate() {
            if let Some(n) = printed_method_name(cx, md.id) {
                index.printed.entry(n.into()).or_default().push(i);
            }
            if let Some(sym) = symbols.get_method(md.id) {
                index.dex.entry(sym.name).or_default().push(i);
            }
        }
        index
    });
    let mut out: Vec<usize> = Vec::new();
    for name in names.iter() {
        if let Some(v) = index.printed.get(name) {
            out.extend(v);
        }
        if let Some(v) = symbols.lookup_string(name).and_then(|n| index.dex.get(&n)) {
            out.extend(v);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Builds the set [`candidates`] returns.
fn build_candidates(
    cx: &Cx<'_>,
    m: MethodId,
    searched: Option<TypeId>,
) -> Option<(Vec<Candidate>, bool)> {
    let sym = cx.symbols().get_method(m)?;
    let names = LookupNames::of_method(cx, m)?;
    walk_candidates(cx, sym.class, names, searched)
}

/// The constructors class `ty` prints for superclass constructors the program runs on it.
fn passed_ctors<'a>(cx: &Cx<'a>, ty: TypeId) -> &'a [crate::PassedCtor] {
    cx.program()
        .class_id(ty)
        .map_or(&[], |id| cx.facts.plan.passed_ctors(id))
}

/// Whether class `class` declares a constructor with the parameters of superclass
/// constructor `m`; the program then runs `m` on the class only through one that passes them
/// on (else the plan has the class print one with markers, or none can be printed).
fn passed_on_by_own(cx: &Cx<'_>, m: MethodId, class: TypeId) -> bool {
    let symbols = cx.symbols();
    let proto = |m: MethodId| {
        symbols
            .get_method(m)
            .and_then(|x| symbols.get_proto(x.proto))
    };
    cx.program().class(class).is_some_and(|d| {
        d.methods.iter().any(|md| {
            symbols
                .get_method(md.id)
                .and_then(|x| symbols.get_string(x.name))
                == Some("<init>")
                && proto(md.id).map(|p| &p.params) == proto(m).map(|p| &p.params)
        })
    })
}

/// The overload set of constructor `m` for a creation of `class` or a `super(..)` call to
/// it, `class` printing constructors for superclass constructors the program runs on it
/// (`docs/DECOMPILE.md` §9, "Constructors R8 removed"): the class's own constructors and
/// those, `m` being one of either. The printed call of one that leads with marker parameters
/// passes `(Void) null` for each; the set then holds, without that many leading parameters,
/// the constructors that take those arguments, so that it fits the call's own arguments.
fn ctor_candidates(cx: &Cx<'_>, m: MethodId, class: TypeId) -> Option<(Vec<Candidate>, bool)> {
    let symbols = cx.symbols();
    let passed = passed_ctors(cx, class);
    let own = symbols.get_method(m)?.class == class;
    let lead = match passed.iter().find(|p| p.ctor == m) {
        _ if own => 0,
        Some(p) => usize::from(p.markers),
        // The class declares it itself: one with its parameters that only passes them on.
        None if passed_on_by_own(cx, m, class) => 0,
        // Not one the class prints: only the constructors of its own class are known.
        None => return build_candidates(cx, m, None),
    };
    let void = cx.facts.plan.known().void.map(JType::class);
    let names = LookupNames::new("<init>", None);
    let (mut all, complete) = walk_candidates(cx, class, names, None)?;
    for p in passed {
        let key = key_of(cx, p.ctor)?;
        let markers = usize::from(p.markers);
        let mut params = vec![void.clone(); markers];
        for d in method_params(cx, p.ctor)? {
            params.push(desc_type(cx, &d));
        }
        all.push(Candidate {
            params,
            varargs: p.access.is_varargs(),
            // `m`'s own entry keeps the key a call of it is looked up by.
            key: if p.ctor == m {
                key
            } else {
                format!("{markers}!{key}").into()
            },
        });
    }
    if lead > 0 {
        let own_key = key_of(cx, m)?;
        all.retain_mut(|c| {
            let takes = c.params.iter().take(lead).all(|p| match (p, &void) {
                (Some(p), Some(v)) => strict(cx, v, p) != Subtype::No,
                _ => true,
            });
            if c.params.len() < lead || !takes {
                return false;
            }
            c.params.drain(..lead);
            if passed.iter().all(|p| p.ctor != m) || c.key != own_key {
                c.key = format!("+{}", c.key).into();
            }
            true
        });
    }
    Some((all, complete))
}

/// The candidates named `names` from class `start` and the searched class, and whether the
/// set is complete. A DEX class's methods are found by their printed and DEX names
/// ([`methods_named`]); a framework class's by their own (the alias table never renames
/// one).
fn walk_candidates(
    cx: &Cx<'_>,
    start: TypeId,
    names: LookupNames<'_>,
    searched: Option<TypeId>,
) -> Option<(Vec<Candidate>, bool)> {
    let program = cx.program();
    let ctor = names.printed == "<init>";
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
            for i in methods_named(cx, ty, def, names) {
                let Some(md) = def.methods.get(i) else {
                    continue;
                };
                cx.charge(1);
                // An accessor javac marks `bridge` is static and overrides nothing.
                if md.access.is_bridge() && !md.access.is_static() {
                    if let Some(descs) = method_params(cx, md.id) {
                        bridges.push(descs.concat().into());
                    }
                    continue;
                }
                // A synthetic method of the program prints like any other, unless a pass hid
                // it (kotlinc's constructors with default arguments).
                if md.access.is_synthetic()
                    && cx
                        .index
                        .method(md.id)
                        .is_some_and(|(_, ast)| ast.hidden.is_some())
                {
                    continue;
                }
                if !own && md.access.is_private() {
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
            for fm in names
                .iter()
                .flat_map(|name| program.framework_methods(ty, name))
            {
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

/// Whether a framework method with these flags takes part in overload resolution: not
/// synthetic, not a bridge, and not private unless it is declared by the class the search starts in.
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

/// Whether a call of `m` that searches `searched` (see [`searched_class`]) resolves to `m`
/// when its arguments have the types `args` (JLS §15.12.2): the re-check of a rewrite that
/// changes an argument's type (the boxing pass under the tidy switch,
/// `docs/DECOMPILE.md` §8.1). It holds when the overload set is complete, every argument
/// type is decided, `m` is not variable-arity and its parameters are known, `m` is
/// applicable in some phase `p` (strict before loose), and every other candidate of the same
/// arity is either not applicable by phase `p` or less specific than `m`; a candidate of
/// another arity is variable-arity at most, applicable in phase 3 only, which a call
/// applicable in an earlier phase never reaches. Erased parameters over-approximate
/// applicability, so an answer `true` is safe: more rivals look applicable than javac finds.
pub(crate) fn resolves_to(
    cx: &Cx<'_>,
    m: MethodId,
    searched: Option<TypeId>,
    args: &[(JType, bool)],
) -> bool {
    let Some(found) = candidates(cx, m, searched) else {
        return false;
    };
    let (set, complete) = &*found;
    let Some(own_key) = key_of(cx, m) else {
        return false;
    };
    let Some(own) = set.iter().find(|c| c.key == own_key) else {
        return false;
    };
    if !*complete
        || own.varargs
        || own.params.len() != args.len()
        || own.params.iter().any(Option::is_none)
        || args.iter().any(|(_, sure)| !*sure)
    {
        return false;
    }
    let Some(p) = phase(cx, &own.params, args) else {
        return false;
    };
    set.iter()
        .filter(|c| c.key != own_key && c.params.len() == args.len())
        .all(|c| match phase(cx, &c.params, args) {
            // Applicable in an earlier phase: javac stops there and picks the rival.
            Some(q) if q < p => false,
            Some(q) if q == p => {
                more_specific(cx, &own.params, &c.params)
                    && !more_specific(cx, &c.params, &own.params)
            }
            // Not applicable, or only in a later phase javac never reaches.
            _ => true,
        })
}

/// The class a call searches for its method (JLS §15.12.1), as far as it differs from the
/// class the reference names: the erasure of the receiver's static type when it is decided,
/// the class the code is in for an unqualified instance call, the class a creation creates;
/// `None` for `super` calls and static calls, which search the class the reference names.
pub(crate) fn searched_class(cx: &Cx<'_>, e: &Expr) -> Option<TypeId> {
    if let ExprKind::New { ty, .. } = &e.kind {
        return ty.class_id();
    }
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
