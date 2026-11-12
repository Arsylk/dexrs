//! The throws table (`docs/DECOMPILE.md` §2, "Throws").
//!
//! Every method with code is lifted once, in parallel, with hints only, into a summary: the
//! checked types each `throw` can raise, each call's target, the handlers that cover each
//! site in their order, and the rethrows of a handler's own exception value. A
//! program-wide fixpoint over the call graph then computes the checked exceptions each
//! body can raise uncaught:
//!
//! - a `throw` of a checked type: the value's declared type, nothing for `throw null` (it
//!   raises `NullPointerException`), and for a value merged by a phi the join (least
//!   common superclass) of what reaches it, which is the type of the variable or
//!   conditional the merge prints as;
//! - a `throw` of a handler's own exception value, directly (a catch parameter, or the
//!   catch-all rethrow of `finally`, `synchronized` and try-with-resources), contributes
//!   only the checked exceptions its protected range can raise that the handler catches
//!   and no earlier handler of the range catches (precise rethrow, JLS §11.2.2, with
//!   javac's intersection: a range raising `Exception` under `catch (IOException e)`
//!   rethrows `IOException`); a phi merging several handlers' values is a variable of the
//!   join of their caught types, which gets no precise rethrow;
//! - each callee's declared exceptions (its `Throws` annotation or the class set) or, for a
//!   callee of the program without `Throws`, the clause the plan prints for it;
//! - minus what an enclosing handler catches.
//!
//! A method with a `Throws` annotation prints exactly that list; any other prints its
//! computed set without what it may not declare, reduced to its maximal elements. What a
//! method may not declare (`undeclarable`) is what a method it overrides does not declare
//! (an overridden method of the program without `Throws` declares nothing), for a method
//! with `Throws` what the annotation does not cover, and for a static initialiser, which
//! can declare nothing (JLS §11.2.3), everything it raises. Legalise rethrows those
//! through `dexrs$sneaky`.
//!
//! A type is checked when it is provably a subtype of `Throwable` and provably not one of
//! `RuntimeException` or `Error`; a type whose hierarchy is unknown counts as unchecked.
//!
//! Every method's summary, and every evaluation of what its body raises, runs under its
//! own [`Budgets::throws`] fuel (the summary's lift included); a method whose fuel runs
//! out is treated like one whose lift failed: it raises and prints nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_idioms::MethodThrows;
use dexrs_ir::{
    Def, Fuel, FuelExhausted, InvokeTarget, MethodIr, Op, Terminator, TypeHint, ValueId,
};
use dexrs_model::{ClassDef, InvokeKind, MethodId, Overridden, Program, Subtype, TypeId};
use rayon::prelude::*;

use crate::options::Budgets;
use crate::stage::{StageIr, StageIrs};

/// How many method evaluations the fixpoint makes per summarised method at most.
const ROUNDS_PER_METHOD: usize = 64;

/// How many classes of a superclass chain a join visits at most.
const MAX_JOIN_CHAIN: usize = 4096;

/// What one site can raise before the handlers around it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Raise {
    /// A `throw` of a value of these types (checked ones only).
    Types(Box<[TypeId]>),
    /// A `throw` of the exception value of handler `k` (an index into the method's
    /// handlers).
    Rethrow(u32),
    /// A call: the target's declared exceptions (checked ones only).
    Declared(Box<[TypeId]>),
    /// A call of a method of the program without `Throws`: what the plan prints for it.
    Computed(MethodId),
}

/// One handler entry of a catch list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    /// The caught type, `None` for a catch-all.
    ty: Option<TypeId>,
    /// The handler, an index into the method's handlers.
    handler: u32,
}

/// One site of a method.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Site {
    raise: Raise,
    /// Index into [`Summary::lists`].
    catches: u32,
}

/// The throws summary of one method body.
#[derive(Clone, Debug, Default)]
struct Summary {
    lists: Vec<Box<[Entry]>>,
    handlers: u32,
    sites: Vec<Site>,
}

/// Per method: its `Throws` annotation (or set declaration) and what it may declare.
#[derive(Clone, Debug, Default)]
struct Decl {
    /// The `Throws` list, when the method has one.
    annotation: Option<Box<[TypeId]>>,
    /// The declared lists of the methods it overrides; `None` when it overrides nothing.
    overridden: Option<Vec<Box<[TypeId]>>>,
    /// Whether it can declare nothing at all: a static initialiser (JLS §11.2.3).
    declares_nothing: bool,
}

/// Computes the throws table of every method of `program`; a method the IR stage cleaned is
/// summarised from its cleaned IR (`docs/DEOBF.md` §1.2), read from `irs`.
pub(crate) fn compute(
    program: &Program<'_>,
    budgets: &Budgets,
    irs: &StageIrs<'_>,
) -> BTreeMap<MethodId, MethodThrows> {
    let mut cx = Checked::new(program);
    let classes: Vec<&ClassDef> = program.classes().collect();
    // Every declared method once, in class then class-data order.
    let mut methods: Vec<(&ClassDef, usize)> = Vec::new();
    let mut seen: BTreeSet<MethodId> = BTreeSet::new();
    for c in &classes {
        for (i, m) in c.methods.iter().enumerate() {
            if seen.insert(m.id) {
                methods.push((c, i));
            }
        }
    }
    let fuel_per_method = budgets.throws;
    let summaries: Vec<(MethodId, Option<Summary>, Decl)> = methods
        .par_iter()
        .map(|&(c, i)| {
            let Some(m) = c.methods.get(i) else {
                return (dexrs_model::MethodId(u32::MAX), None, Decl::default());
            };
            let decl = declaration(program, m.id);
            let summary = m.code.and_then(|off| {
                // One budget for the lift and the summary: a method whose fuel runs out is
                // treated like one whose lift failed.
                let mut fuel = Fuel::new(fuel_per_method);
                match irs.cleaned(program, m.id) {
                    StageIr::Cleaned(ir) => return summarise(program, &ir, &mut fuel).ok(),
                    StageIr::Failed => return None,
                    StageIr::Left => {}
                }
                let dex = program.get_dex(c.dex)?;
                let code = dex.code(off).ok()?;
                let ir = dexrs_lift::lift(program, c.dex, c, m, &code, &mut fuel).ok()?;
                summarise(program, &ir, &mut fuel).ok()
            });
            (m.id, summary, decl)
        })
        .collect();
    let mut table: BTreeMap<MethodId, (Option<Summary>, Decl)> = BTreeMap::new();
    for (m, s, d) in summaries {
        if m.0 != u32::MAX {
            table.insert(m, (s, d));
        }
    }
    // Every type the summaries and declarations name is classified once.
    for (s, d) in table.values() {
        if let Some(s) = s {
            for site in &s.sites {
                if let Raise::Types(t) | Raise::Declared(t) = &site.raise {
                    for &x in t {
                        cx.is_checked(x);
                    }
                }
            }
        }
        for &x in d.annotation.iter().flatten() {
            cx.is_checked(x);
        }
    }
    fixpoint(&mut cx, &table, fuel_per_method)
}

/// The `Throws` annotation of `m` and the declared lists of what it overrides.
fn declaration(program: &Program<'_>, m: MethodId) -> Decl {
    let s = program.symbols();
    let annotation = program
        .method_decl(m)
        .map(|d| d.throws)
        .filter(|t| !t.is_empty());
    let over = program.overridden_by(m);
    let overridden = (!over.is_empty()).then(|| {
        over.iter()
            .map(|o| match o {
                Overridden::Method(id) => program
                    .method_decl(*id)
                    .map(|d| d.throws)
                    .unwrap_or_default(),
                Overridden::Framework {
                    ty,
                    name,
                    descriptor,
                } => program
                    .framework_methods(*ty, name)
                    .into_iter()
                    .find(|f| f.descriptor == *descriptor)
                    .map(|f| f.decl.throws)
                    .unwrap_or_default(),
            })
            .collect()
    });
    let declares_nothing = s
        .get_method(m)
        .and_then(|x| s.get_string(x.name))
        .is_some_and(|n| n == "<clinit>");
    Decl {
        annotation,
        overridden,
        declares_nothing,
    }
}

/// The summary of one lifted method, charged to `fuel`.
fn summarise(
    program: &Program<'_>,
    ir: &MethodIr,
    fuel: &mut Fuel,
) -> Result<Summary, FuelExhausted> {
    let mut out = Summary::default();
    // Handlers by block, in block order, and the types each handler catches (`None` for
    // a catch-all).
    let mut handler_of: BTreeMap<u32, u32> = BTreeMap::new();
    let mut caught_by: Vec<BTreeSet<Option<TypeId>>> = Vec::new();
    for b in &ir.blocks {
        fuel.consume(1 + b.catches.len() as u64)?;
        for c in &b.catches {
            let next = u32::try_from(handler_of.len()).unwrap_or(u32::MAX);
            let h = *handler_of.entry(c.handler.0).or_insert(next);
            if h as usize == caught_by.len() {
                caught_by.push(BTreeSet::new());
            }
            if let Some(set) = caught_by.get_mut(h as usize) {
                set.insert(c.ty);
            }
        }
    }
    out.handlers = u32::try_from(handler_of.len()).unwrap_or(u32::MAX);
    let handlers = Handlers {
        of_block: &handler_of,
        caught_by: &caught_by,
    };
    let mut lists: BTreeMap<Box<[Entry]>, u32> = BTreeMap::new();
    let mut list_of = |catches: &[dexrs_ir::Catch], out: &mut Summary| -> u32 {
        let entries: Box<[Entry]> = catches
            .iter()
            .map(|c| Entry {
                ty: c.ty,
                handler: handler_of.get(&c.handler.0).copied().unwrap_or(u32::MAX),
            })
            .collect();
        if let Some(&k) = lists.get(&entries) {
            return k;
        }
        let k = u32::try_from(out.lists.len()).unwrap_or(u32::MAX);
        out.lists.push(entries.clone());
        lists.insert(entries, k);
        k
    };
    // What each thrown value raises, computed once per value.
    let mut memo: BTreeMap<ValueId, Thrown> = BTreeMap::new();
    for b in &ir.blocks {
        let catches = list_of(&b.catches, &mut out);
        fuel.consume(1 + b.insts.len() as u64)?;
        for &i in &b.insts {
            let Some(inst) = ir.insts.get(i.index()) else {
                continue;
            };
            if let Op::Invoke {
                kind, target, args, ..
            } = &inst.op
            {
                let m = match target {
                    InvokeTarget::Method(m) => *m,
                    InvokeTarget::Polymorphic { method, .. } => *method,
                    InvokeTarget::CallSite(_) => continue,
                    // A framework method without an id: the exceptions the declaration
                    // resolution finds declares (`docs/DEOBF.md` §2.2).
                    InvokeTarget::Extern(x) => {
                        let throws = ir
                            .extern_method(*x)
                            .and_then(|e| {
                                dexrs_types::resolve_framework_method(
                                    program,
                                    e.class,
                                    &e.name,
                                    &e.descriptor,
                                )
                            })
                            .map(|(_, d)| d.throws)
                            .unwrap_or_default();
                        if !throws.is_empty() {
                            out.sites.push(Site {
                                raise: Raise::Declared(throws),
                                catches,
                            });
                        }
                        continue;
                    }
                };
                // `clone()` of an array declares nothing (JLS §10.7), also when the call
                // names `Object.clone()` on an array receiver, as Kotlin's enums do.
                let s = program.symbols();
                let array_receiver = *kind != InvokeKind::Static
                    && ir.operands_of(*args).first().is_some_and(|&r| {
                        ir.values
                            .get(r.index())
                            .is_some_and(|v| matches!(v.hint, TypeHint::Exact(t) if s.is_array(t)))
                    });
                if array_receiver
                    && s.get_method(m)
                        .and_then(|x| s.get_string(x.name))
                        .is_some_and(|n| n == "clone")
                {
                    continue;
                }
                if let Some(raise) = callee(program, m, *kind) {
                    out.sites.push(Site { raise, catches });
                }
            }
        }
        if let Terminator::Throw(v) = b.term {
            let t = if let Some(t) = memo.get(&v) {
                t.clone()
            } else {
                let t = thrown(program, ir, v, &handlers, fuel)?;
                memo.insert(v, t.clone());
                t
            };
            match t {
                Thrown::Nothing => {}
                Thrown::Rethrow(h) => out.sites.push(Site {
                    raise: Raise::Rethrow(h),
                    catches,
                }),
                Thrown::Type(ty) => out.sites.push(Site {
                    raise: Raise::Types(Box::new([ty])),
                    catches,
                }),
            }
        }
    }
    Ok(out)
}

/// What a call of `m` with `kind` raises.
fn callee(program: &Program<'_>, m: MethodId, kind: InvokeKind) -> Option<Raise> {
    let s = program.symbols();
    // `clone()` of an array declares nothing (JLS §10.7), whatever `Object.clone` says.
    if s.get_method(m).is_some_and(|sym| s.is_array(sym.class)) {
        return None;
    }
    if let Some((c, i)) = program.resolve_method_def(m, kind) {
        let id = program.get_class_by_id(c)?.methods.get(i)?.id;
        let throws = program
            .method_decl(id)
            .map(|d| d.throws)
            .unwrap_or_default();
        return Some(if throws.is_empty() {
            Raise::Computed(id)
        } else {
            Raise::Declared(throws)
        });
    }
    let throws = program
        .resolve_method_decl(m, kind)
        .map(|(_, d)| d.throws)
        .or_else(|| program.method_decl(m).map(|d| d.throws))?;
    (!throws.is_empty()).then_some(Raise::Declared(throws))
}

/// The handlers of a method: the index of each handler block, and the types each catches.
struct Handlers<'a> {
    of_block: &'a BTreeMap<u32, u32>,
    caught_by: &'a [BTreeSet<Option<TypeId>>],
}

impl Handlers<'_> {
    /// The handler whose exception value `v` is, when it is one.
    fn of_value(&self, ir: &MethodIr, v: ValueId) -> Option<u32> {
        let value = ir.values.get(v.index())?;
        let Def::Exception(i) = value.def else {
            return None;
        };
        let inst = ir.insts.get(i.index())?;
        self.of_block.get(&inst.block.0).copied()
    }
}

/// What a `throw` raises.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Thrown {
    /// Nothing checked can be told: `throw null`.
    Nothing,
    /// Handler `h`'s own exception value, rethrown: a precise rethrow.
    Rethrow(u32),
    /// A value of this type.
    Type(TypeId),
}

/// What `throw v` raises: a handler's own exception value is a precise rethrow; a phi is
/// a variable of the join of the types reaching it (a handler's value counting as the
/// types its handler catches), unless only one handler's value reaches it; any other value
/// raises its type, and `null` nothing. Every value is visited once, charged to `fuel`.
fn thrown(
    program: &Program<'_>,
    ir: &MethodIr,
    v: ValueId,
    handlers: &Handlers<'_>,
    fuel: &mut Fuel,
) -> Result<Thrown, FuelExhausted> {
    fuel.consume(1)?;
    if let Some(h) = handlers.of_value(ir, v) {
        return Ok(Thrown::Rethrow(h));
    }
    let is_phi = ir
        .values
        .get(v.index())
        .is_some_and(|x| matches!(x.def, Def::Phi(_)));
    if !is_phi {
        return Ok(value_type(program, ir, v).map_or(Thrown::Nothing, Thrown::Type));
    }
    // The values the phi merges, through every phi it reaches, each visited once.
    let mut stack = vec![v];
    let mut seen: BTreeSet<ValueId> = BTreeSet::new();
    let mut types: BTreeSet<TypeId> = BTreeSet::new();
    let mut reached: BTreeSet<u32> = BTreeSet::new();
    while let Some(x) = stack.pop() {
        if !seen.insert(x) {
            continue;
        }
        fuel.consume(1)?;
        let Some(value) = ir.values.get(x.index()) else {
            continue;
        };
        if let Def::Phi(i) = value.def {
            if let Some(Op::Phi { args, .. }) = ir.insts.get(i.index()).map(|inst| &inst.op) {
                let args = ir.operands_of(*args);
                fuel.consume(args.len() as u64)?;
                stack.extend(args.iter().copied().filter(|a| !seen.contains(a)));
                continue;
            }
        }
        if let Some(h) = handlers.of_value(ir, x) {
            reached.insert(h);
            continue;
        }
        if let Some(t) = value_type(program, ir, x) {
            types.insert(t);
        }
    }
    if types.is_empty() && reached.len() == 1 {
        if let Some(&h) = reached.first() {
            return Ok(Thrown::Rethrow(h));
        }
    }
    let throwable = program.throwable_type();
    for h in reached {
        for t in handlers.caught_by.get(h as usize).into_iter().flatten() {
            types.insert(t.unwrap_or(throwable));
        }
    }
    Ok(join(program, &types, fuel)?.map_or(Thrown::Nothing, Thrown::Type))
}

/// The type a thrown value that is no phi and no handler value has: its declared type; for
/// an array element the array's component type; nothing for `null` (a `const 0`, whatever
/// its hint) or a primitive; `Throwable` for a reference whose type is not known.
fn value_type(program: &Program<'_>, ir: &MethodIr, v: ValueId) -> Option<TypeId> {
    let s = program.symbols();
    let value = ir.values.get(v.index())?;
    match value.hint {
        TypeHint::Exact(t) => s.is_reference(t).then_some(t),
        TypeHint::Ref => {
            let element = match value.def {
                Def::Inst(i) => match ir.insts.get(i.index()).map(|x| &x.op) {
                    Some(Op::ArrayGet { array, .. }) => match ir.values.get(array.index()) {
                        Some(a) => match a.hint {
                            TypeHint::Exact(at) => s.component_type(at),
                            _ => None,
                        },
                        None => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            Some(
                element
                    .filter(|&t| s.is_reference(t))
                    .unwrap_or_else(|| program.throwable_type()),
            )
        }
        TypeHint::Null
        | TypeHint::Int32
        | TypeHint::Wide
        | TypeHint::Prim(_)
        | TypeHint::Unknown => None,
    }
}

/// The least common superclass of `types`: the first class of the first type's superclass
/// chain (itself first) every other type is a subtype of; `Throwable` when the chains do not
/// tell. `None` for no type.
fn join(
    program: &Program<'_>,
    types: &BTreeSet<TypeId>,
    fuel: &mut Fuel,
) -> Result<Option<TypeId>, FuelExhausted> {
    let mut it = types.iter().copied();
    let Some(first) = it.next() else {
        return Ok(None);
    };
    let rest: Vec<TypeId> = it.collect();
    if rest.is_empty() {
        return Ok(Some(first));
    }
    for c in std::iter::once(first)
        .chain(program.superclass_chain(first))
        .take(MAX_JOIN_CHAIN)
    {
        fuel.consume(1 + rest.len() as u64)?;
        if rest
            .iter()
            .all(|&t| t == c || program.is_subtype(t, c) == Subtype::Yes)
        {
            return Ok(Some(c));
        }
    }
    Ok(Some(program.throwable_type()))
}

/// Classifies exception types once.
struct Checked<'p, 'a> {
    program: &'p Program<'a>,
    runtime: Option<TypeId>,
    error: Option<TypeId>,
    memo: BTreeMap<TypeId, bool>,
}

impl<'p, 'a> Checked<'p, 'a> {
    fn new(program: &'p Program<'a>) -> Self {
        let s = program.symbols();
        Self {
            program,
            runtime: s.lookup_type("Ljava/lang/RuntimeException;"),
            error: s.lookup_type("Ljava/lang/Error;"),
            memo: BTreeMap::new(),
        }
    }

    fn is_checked(&mut self, t: TypeId) -> bool {
        if let Some(&c) = self.memo.get(&t) {
            return c;
        }
        let p = self.program;
        // A type whose hierarchy is not fully known might be unchecked: only a provable
        // "no" against `RuntimeException` and `Error` makes it checked.
        let not_sub = |a: Option<TypeId>| a.is_none_or(|a| p.is_subtype(t, a) == Subtype::No);
        let checked = p.is_subtype(t, p.throwable_type()) == Subtype::Yes
            && not_sub(self.runtime)
            && not_sub(self.error);
        self.memo.insert(t, checked);
        checked
    }

    fn sub(&self, a: TypeId, b: TypeId) -> bool {
        a == b || self.program.is_subtype(a, b) == Subtype::Yes
    }
}

/// Whether `e` is caught by entry `entry` in full.
fn caught(cx: &Checked<'_, '_>, e: TypeId, entry: &Entry) -> bool {
    entry.ty.is_none_or(|t| cx.sub(e, t))
}

/// The part of `e` that entry `entry` catches: `e` when it is a subtype of the caught type,
/// the caught type when that is a subtype of `e` (javac's intersection), else nothing.
fn caught_part(cx: &Checked<'_, '_>, e: TypeId, entry: &Entry) -> Option<TypeId> {
    match entry.ty {
        None => Some(e),
        Some(t) if cx.sub(e, t) => Some(e),
        Some(t) if cx.sub(t, e) => Some(t),
        Some(_) => None,
    }
}

/// The maximal elements of `set` under subtyping.
fn maximal(cx: &Checked<'_, '_>, set: &BTreeSet<TypeId>) -> Box<[TypeId]> {
    set.iter()
        .copied()
        .filter(|&a| !set.iter().any(|&b| b != a && cx.sub(a, b)))
        .collect()
}

/// Whether the method `d` declares may declare `e`: every overridden declaration allows it,
/// and it is no static initialiser.
fn allowed(cx: &Checked<'_, '_>, d: &Decl, e: TypeId) -> bool {
    if d.declares_nothing {
        return false;
    }
    match &d.overridden {
        None => true,
        Some(lists) => lists.iter().all(|l| l.iter().any(|&t| cx.sub(e, t))),
    }
}

/// The checked exceptions body `s` raises uncaught, given what each callee prints, charged
/// to `fuel`.
fn raised(
    cx: &mut Checked<'_, '_>,
    s: &Summary,
    printed: &BTreeMap<MethodId, Box<[TypeId]>>,
    fuel: &mut Fuel,
) -> Result<BTreeSet<TypeId>, FuelExhausted> {
    let empty: Box<[Entry]> = Box::new([]);
    // What each handler's rethrow raises: the precise sets, to a fixpoint (a rethrow may
    // lie in another handler's range).
    let mut handler_sets: Vec<BTreeSet<TypeId>> =
        vec![BTreeSet::new(); usize::try_from(s.handlers).unwrap_or(0)];
    let site_raise = |cx: &mut Checked<'_, '_>,
                      site: &Site,
                      handler_sets: &[BTreeSet<TypeId>],
                      fuel: &mut Fuel|
     -> Result<BTreeSet<TypeId>, FuelExhausted> {
        let list: Vec<TypeId> = match &site.raise {
            Raise::Types(t) | Raise::Declared(t) => t.to_vec(),
            Raise::Rethrow(h) => handler_sets
                .get(*h as usize)
                .map(|x| x.iter().copied().collect())
                .unwrap_or_default(),
            Raise::Computed(m) => printed.get(m).map(|t| t.to_vec()).unwrap_or_default(),
        };
        fuel.consume(1 + list.len() as u64)?;
        Ok(list.into_iter().filter(|&t| cx.is_checked(t)).collect())
    };
    for _ in 0..=s.handlers.min(64) {
        let mut changed = false;
        for site in &s.sites {
            let set = site_raise(cx, site, &handler_sets, fuel)?;
            if set.is_empty() {
                continue;
            }
            let list = s.lists.get(site.catches as usize).unwrap_or(&empty);
            for (k, entry) in list.iter().enumerate() {
                let earlier = list.get(..k).unwrap_or(&[]);
                for &e in &set {
                    fuel.consume(1 + earlier.len() as u64)?;
                    if earlier.iter().any(|x| caught(cx, e, x)) {
                        continue;
                    }
                    if let Some(part) = caught_part(cx, e, entry) {
                        if let Some(h) = handler_sets.get_mut(entry.handler as usize) {
                            changed |= h.insert(part);
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = BTreeSet::new();
    for site in &s.sites {
        let set = site_raise(cx, site, &handler_sets, fuel)?;
        let list = s.lists.get(site.catches as usize).unwrap_or(&empty);
        for e in set {
            fuel.consume(1 + list.len() as u64)?;
            if !list.iter().any(|x| caught(cx, e, x)) {
                out.insert(e);
            }
        }
    }
    Ok(out)
}

/// The call-graph fixpoint and the table. Each evaluation of a body runs on a fresh
/// `fuel_per_method`; one that runs out raises nothing.
fn fixpoint(
    cx: &mut Checked<'_, '_>,
    table: &BTreeMap<MethodId, (Option<Summary>, Decl)>,
    fuel_per_method: u64,
) -> BTreeMap<MethodId, MethodThrows> {
    // Callers of each computed callee.
    let mut callers: BTreeMap<MethodId, BTreeSet<MethodId>> = BTreeMap::new();
    for (&m, (s, _)) in table {
        for site in s.iter().flat_map(|s| s.sites.iter()) {
            if let Raise::Computed(c) = site.raise {
                callers.entry(c).or_default().insert(m);
            }
        }
    }
    let mut printed: BTreeMap<MethodId, Box<[TypeId]>> = BTreeMap::new();
    let mut raised_of: BTreeMap<MethodId, BTreeSet<TypeId>> = BTreeMap::new();
    let mut queue: VecDeque<MethodId> = table
        .iter()
        .filter(|(_, (s, _))| s.is_some())
        .map(|(&m, _)| m)
        .collect();
    let mut queued: BTreeSet<MethodId> = queue.iter().copied().collect();
    let mut budget = table.len().saturating_mul(ROUNDS_PER_METHOD);
    while let Some(m) = queue.pop_front() {
        queued.remove(&m);
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Some((Some(s), d)) = table.get(&m) else {
            continue;
        };
        let r = raised(cx, s, &printed, &mut Fuel::new(fuel_per_method)).unwrap_or_default();
        if d.annotation.is_none() {
            let declarable: BTreeSet<TypeId> =
                r.iter().copied().filter(|&e| allowed(cx, d, e)).collect();
            let p = maximal(cx, &declarable);
            if printed.get(&m) != Some(&p) {
                printed.insert(m, p);
                for &c in callers.get(&m).into_iter().flatten() {
                    if queued.insert(c) {
                        queue.push_back(c);
                    }
                }
            }
        }
        raised_of.insert(m, r);
    }
    let mut out = BTreeMap::new();
    for (&m, (_, d)) in table {
        let r = raised_of.remove(&m).unwrap_or_default();
        let (printed_list, from_annotation, undeclarable) = if let Some(a) = &d.annotation {
            let checked: Vec<TypeId> = a.iter().copied().filter(|&t| cx.is_checked(t)).collect();
            let not_covered: Box<[TypeId]> = r
                .iter()
                .copied()
                .filter(|&e| !checked.iter().any(|&t| cx.sub(e, t)) || !allowed(cx, d, e))
                .collect();
            (a.clone(), true, not_covered)
        } else {
            let p = printed.get(&m).cloned().unwrap_or_default();
            let undeclarable: Box<[TypeId]> =
                r.iter().copied().filter(|&e| !allowed(cx, d, e)).collect();
            (p, false, undeclarable)
        };
        if printed_list.is_empty() && r.is_empty() && undeclarable.is_empty() {
            continue;
        }
        out.insert(
            m,
            MethodThrows {
                printed: printed_list,
                from_annotation,
                raised: r.into_iter().collect(),
                undeclarable,
            },
        );
    }
    out
}
