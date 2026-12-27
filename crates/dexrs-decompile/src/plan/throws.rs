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
//! A method with a `Throws` annotation prints that list without the checked exceptions it
//! may not declare; any other prints its computed set without them, reduced to its maximal
//! elements. What a method may not declare (`undeclarable`) is what a method it overrides
//! does not declare (an overridden method of the program without `Throws` declares nothing),
//! for a method with `Throws` what the annotation does not cover, and for a static
//! initialiser, which can declare nothing (JLS §11.2.3), everything it raises. Legalise
//! rethrows those through `dexrs$sneaky`.
//!
//! The methods a method overrides are those javac sees (JLS §8.4.8.3), which the DEX shows
//! in three ways ([`Overrides`]): the declarations of its own name and descriptor in its
//! supertypes; those a bridge that forwards to it overrides (a generic or covariant
//! override: `a(InputStream)` implements `a(T)` through the bridge `a(Object)`); and those
//! of an interface a subclass implements with the method it inherits. When the inherited
//! method is a framework one, whose clause is fixed, it is the interface that gives way: its
//! method, whose `Throws` a shrinker removed, prints what the framework method declares
//! (`DateParser.parseObject` for a `FastDateFormat extends Format`).
//!
//! A type is checked when it is provably a subtype of `Throwable` and provably not one of
//! `RuntimeException` or `Error`; a type whose hierarchy is unknown counts as unchecked.
//!
//! Every method's summary, and every evaluation of what its body raises, runs under its
//! own [`Budgets::throws`] fuel (the summary's lift included); a method whose fuel runs
//! out is treated like one whose lift failed: it raises and prints nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};

use dexrs_format::{Code, FieldIdx, MethodIdx, StringIdx, TypeIdx};
use dexrs_idioms::MethodThrows;
use dexrs_ir::{
    Def, Fuel, FuelExhausted, InvokeTarget, MethodIr, Op, Terminator, TypeHint, ValueId,
};
use dexrs_model::{
    ClassDef, CodeUnit, InvokeKind, MethodDef, MethodId, Opcode, Overridden, Prim, Program,
    ProtoId, RefKind, StringId, Subtype, Symbols, TypeId, TypeKind,
};
use rayon::prelude::*;

use super::bridges::Bridges;
use crate::options::Budgets;
use crate::stage::{StageIr, StageIrs};

/// Stack-allocated mark buffer size for small methods (covers ~98% of methods without
/// heap allocation).
const STACK_FAST_UNITS: usize = 512;

/// Maximum code item length (in 16-bit code units) eligible for the fast bytecode
/// summariser; larger methods fall back to [`dexrs_lift::lift`].
const MAX_FAST_UNITS: usize = 4096;

/// Maximum number of `try_item`s eligible for the fast bytecode summariser.
const MAX_FAST_TRIES: u16 = 64;

/// Maximum total catch handler entries eligible for the fast bytecode summariser.
const MAX_FAST_HANDLERS: usize = 256;

/// Minimum per-method throws fuel required before taking the fast path; smaller custom
/// budgets fall back to [`dexrs_lift::lift`] so budget exhaustion is identical.
const MIN_FAST_FUEL: u64 = 10_000_000;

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
    /// A call of a framework method: its declared exceptions (checked ones only).
    Declared(Box<[TypeId]>),
    /// A call of a method of the program: what the plan prints for it.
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
    /// The declared lists of the methods it overrides; empty when it overrides nothing.
    overridden: Vec<Box<[TypeId]>>,
    /// What it must declare whatever it raises: an abstract interface method that a class
    /// implements with a framework method it inherits.
    required: Box<[TypeId]>,
    /// Whether it can declare nothing at all: a static initialiser (JLS §11.2.3).
    declares_nothing: bool,
}

/// How many methods the walk over what one method overrides visits at most.
const MAX_OVERRIDDEN: usize = 256;

/// The overriding relations the DEX spreads over other members and classes, by overriding
/// method.
#[derive(Debug, Default)]
struct Overrides {
    /// The bridges that forward to a method: it overrides what they override.
    bridges: BTreeMap<MethodId, Vec<MethodId>>,
}

impl Overrides {
    fn new(bridges: &Bridges) -> Self {
        let mut out = Self::default();
        for (bridge, target) in bridges.pairs() {
            out.bridges.entry(target).or_default().push(bridge);
        }
        out
    }

    /// The declared lists of every method `m` overrides, directly or through a bridge, and
    /// of those the overridden methods override through a bridge of their own.
    fn declared(&self, program: &Program<'_>, m: MethodId) -> Vec<Box<[TypeId]>> {
        let mut out: Vec<Box<[TypeId]>> = Vec::new();
        let mut seen: BTreeSet<MethodId> = BTreeSet::from([m]);
        let mut work = vec![m];
        while let Some(x) = work.pop() {
            if seen.len() > MAX_OVERRIDDEN {
                break;
            }
            let bridges = self.bridges.get(&x).map_or(&[][..], Vec::as_slice);
            for &from in std::iter::once(&x).chain(bridges) {
                for o in program.overridden_by(from) {
                    let list = match &o {
                        Overridden::Method(id) => {
                            if !seen.insert(*id) {
                                continue;
                            }
                            // `overridden_by` is transitive for one descriptor: only a
                            // bridge leads further.
                            if self.bridges.contains_key(id) {
                                work.push(*id);
                            }
                            program.method_decl(*id).map(|d| d.throws)
                        }
                        Overridden::Framework {
                            ty,
                            name,
                            descriptor,
                        } => framework_throws(program, *ty, name, descriptor),
                    }
                    .unwrap_or_default();
                    if !out.contains(&list) {
                        out.push(list);
                    }
                }
            }
        }
        out
    }
}

/// The exceptions the method `name` with `descriptor` of framework class `ty` declares.
fn framework_throws(
    program: &Program<'_>,
    ty: TypeId,
    name: &str,
    descriptor: &str,
) -> Option<Box<[TypeId]>> {
    program
        .framework_methods(ty, name)
        .into_iter()
        .find(|f| *f.descriptor == *descriptor)
        .map(|f| f.decl.throws)
}

/// `direct` and every interface they extend, each once, nearest first.
fn all_interfaces(program: &Program<'_>, direct: &[TypeId]) -> Vec<TypeId> {
    let mut out = direct.to_vec();
    let mut i = 0;
    while let Some(&t) = out.get(i) {
        i += 1;
        for &sup in program
            .class_decl(t)
            .iter()
            .flat_map(|d| d.interfaces.iter())
        {
            if out.len() < MAX_OVERRIDDEN && !out.contains(&sup) {
                out.push(sup);
            }
        }
    }
    out
}

/// The abstract program methods without `Throws` that class `c` implements with a method
/// it inherits from a framework class, each with what that method declares.
fn framework_implementations(
    program: &Program<'_>,
    c: &ClassDef,
) -> Vec<(MethodId, Box<[TypeId]>)> {
    let mut out = Vec::new();
    let Some(decl) = program.class_decl(c.ty) else {
        return out;
    };
    if c.is_interface() || decl.interfaces.is_empty() {
        return out;
    }
    let s = program.symbols();
    let mut own: Vec<&ClassDef> = vec![c];
    let mut base = None;
    for t in program.superclass_chain(c.ty).take(MAX_JOIN_CHAIN) {
        if let Some(def) = program.class(t) {
            own.push(def);
        } else {
            base = Some(t);
            break;
        }
    }
    let Some(base) = base.filter(|&t| t != program.object_type()) else {
        return out;
    };
    let declared = |def: &ClassDef, name: StringId, proto: ProtoId| {
        def.methods.iter().any(|m| {
            s.get_method(m.id)
                .is_some_and(|x| x.name == name && x.proto == proto)
        })
    };
    for def in all_interfaces(program, &decl.interfaces)
        .into_iter()
        .filter_map(|t| program.class(t))
    {
        for m in def.methods.iter().filter(|m| m.access.is_abstract()) {
            let Some(sym) = s.get_method(m.id) else {
                continue;
            };
            let Some(name) = s.get_string(sym.name) else {
                continue;
            };
            if own.iter().any(|d| declared(d, sym.name, sym.proto)) {
                continue;
            }
            let descriptor = s.proto_descriptor(sym.proto);
            let throws = dexrs_types::resolve_framework_method(program, base, name, &descriptor)
                .filter(|(_, d)| d.access.is_public() && !d.access.is_static())
                .map(|(_, d)| d.throws)
                .unwrap_or_default();
            if throws.is_empty() {
                continue;
            }
            // The interface methods it overrides must allow it as well.
            let over = program.overridden_by(m.id);
            for id in std::iter::once(m.id).chain(over.iter().filter_map(Overridden::method)) {
                if program.method_decl(id).is_some_and(|d| d.throws.is_empty())
                    && program.method_def(id).is_some()
                {
                    out.push((id, throws.clone()));
                }
            }
        }
    }
    out
}

/// The methods of `wanted` that class `c` inherits from a superclass and that implement a
/// method of an interface `c` names, each with that method's declared list: javac checks
/// the inherited clause against the interface at `c` (JLS §8.4.8.3).
fn inherited_implementations(
    program: &Program<'_>,
    c: &ClassDef,
    wanted: &impl Fn(MethodId) -> bool,
) -> Vec<(MethodId, Box<[TypeId]>)> {
    let mut out = Vec::new();
    let Some(decl) = program.class_decl(c.ty) else {
        return out;
    };
    if c.is_interface() || decl.interfaces.is_empty() {
        return out;
    }
    let s = program.symbols();
    let interfaces = all_interfaces(program, &decl.interfaces);
    // The nearest declaration of a name and descriptor is the one inherited.
    let mut taken: BTreeSet<(StringId, ProtoId)> = c
        .methods
        .iter()
        .filter_map(|m| s.get_method(m.id).map(|x| (x.name, x.proto)))
        .collect();
    for def in program
        .superclass_chain(c.ty)
        .take(MAX_JOIN_CHAIN)
        .map_while(|t| program.class(t))
    {
        for m in &def.methods {
            let Some(sym) = s.get_method(m.id) else {
                continue;
            };
            if !taken.insert((sym.name, sym.proto))
                || m.access.is_static()
                || !m.access.is_public()
                || m.access.is_constructor()
                || !wanted(m.id)
            {
                continue;
            }
            let descriptor = s.proto_descriptor(sym.proto);
            for &t in &interfaces {
                let throws = if program.class(t).is_some() {
                    s.find_method(t, sym.name, sym.proto)
                        .and_then(|x| program.method_decl(x))
                        .map(|d| d.throws)
                } else {
                    s.get_string(sym.name)
                        .and_then(|n| framework_throws(program, t, n, &descriptor))
                };
                if let Some(throws) = throws {
                    out.push((m.id, throws));
                }
            }
        }
    }
    out
}

/// Computes the throws table of every method of `program`, whose regenerated bridges are
/// `bridges`; a method the IR stage cleaned is
/// summarised from its cleaned IR (`docs/DEOBF.md` §1.2), read from `irs`. Returns `None` if
/// `cancel` is triggered mid-pass.
pub(crate) fn compute(
    program: &Program<'_>,
    budgets: &Budgets,
    irs: &StageIrs<'_>,
    bridges: &Bridges,
    cancel: Option<&AtomicBool>,
) -> Option<BTreeMap<MethodId, MethodThrows>> {
    compute_with(program, budgets, irs, bridges, true, cancel)
}

fn compute_with(
    program: &Program<'_>,
    budgets: &Budgets,
    irs: &StageIrs<'_>,
    bridges: &Bridges,
    use_fast: bool,
    cancel: Option<&AtomicBool>,
) -> Option<BTreeMap<MethodId, MethodThrows>> {
    let is_cancelled = || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    if is_cancelled() {
        return None;
    }
    let mut cx = Checked::new(program);
    let classes: Vec<&ClassDef> = program.classes().collect();
    // Every declared method once, in class then class-data order.
    let mut max_mid = 0usize;
    for c in &classes {
        for m in &c.methods {
            max_mid = max_mid.max(m.id.index().saturating_add(1));
        }
    }
    let mut methods: Vec<(&ClassDef, usize)> = Vec::with_capacity(max_mid);
    let mut seen: Vec<bool> = vec![false; max_mid];
    for c in &classes {
        for (i, m) in c.methods.iter().enumerate() {
            if let Some(slot) = seen.get_mut(m.id.index()) {
                if !*slot {
                    *slot = true;
                    methods.push((c, i));
                }
            }
        }
    }
    let total_methods = methods.len();
    let fuel_per_method = budgets.throws;
    let overrides = Overrides::new(bridges);
    let summaries: Vec<Option<(MethodId, Option<Summary>, Decl)>> = methods
        .par_iter()
        .map(|&(c, i)| {
            if is_cancelled() {
                return None;
            }
            let m = c.methods.get(i)?;
            let annotation = program
                .method_decl(m.id)
                .map(|d| d.throws)
                .filter(|t| !t.is_empty());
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
                if use_fast {
                    if let Some(fast) = try_fast_summarise(program, c, m, &code, fuel_per_method) {
                        return Some(fast);
                    }
                }
                let ir = dexrs_lift::lift(program, c.dex, c, m, &code, &mut fuel).ok()?;
                summarise(program, &ir, &mut fuel).ok()
            });
            // Methods with no throwing/calling sites and no `@Throws` annotation can never raise
            // or declare anything, nor wake any caller during the fixpoint.
            if annotation.is_none() && summary.as_ref().is_none_or(|s| s.sites.is_empty()) {
                return None;
            }
            let decl = Decl {
                annotation,
                overridden: overrides.declared(program, m.id),
                required: Box::default(),
                declares_nothing: is_static_init(program, m.id),
            };
            Some((m.id, summary, decl))
        })
        .collect();
    if is_cancelled() {
        return None;
    }
    let mut table: BTreeMap<MethodId, (Option<Summary>, Decl)> = BTreeMap::new();
    for (m, s, d) in summaries.into_iter().flatten() {
        table.insert(m, (s, d));
    }
    let inherited: Vec<Vec<(MethodId, Box<[TypeId]>)>> = classes
        .par_iter()
        .map(|c| inherited_implementations(program, c, &|m| table.contains_key(&m)))
        .collect();
    for (m, list) in inherited.into_iter().flatten() {
        if let Some((_, d)) = table.get_mut(&m) {
            if !d.overridden.contains(&list) {
                d.overridden.push(list);
            }
        }
    }
    let required: Vec<Vec<(MethodId, Box<[TypeId]>)>> = classes
        .par_iter()
        .map(|c| framework_implementations(program, c))
        .collect();
    for (m, list) in required.into_iter().flatten() {
        let (_, d) = table.entry(m).or_default();
        let all: BTreeSet<TypeId> = d.required.iter().chain(&list).copied().collect();
        d.required = all.into_iter().collect();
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
    if is_cancelled() {
        return None;
    }
    Some(fixpoint(&mut cx, &table, total_methods, fuel_per_method))
}

/// Fast-path tier taken by [`try_fast_summarise_with_tier`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FastTier {
    TierA,
    TierB,
}

/// Lightweight try region used by the throw-free bytecode CFG summariser.
struct FastRegion {
    start: u32,
    end: u32,
    handlers: Vec<(Option<TypeId>, u32)>,
}

/// Bytecode mark bits for the lightweight CFG reachability walk.
const KIND_MASK: u8 = 0x07;
const UNSEEN: u8 = 0;
const START: u8 = 1;
const INNER: u8 = 2;
const DATA: u8 = 3;
const PAYLOAD: u8 = 4;
const FALLTHROUGH_FROM_RESULT: u8 = 0x08;
const NORMAL_NON_RESULT: u8 = 0x10;
const CATCH_IN: u8 = 0x20;
const JUMP_OR_ENTRY: u8 = 0x40;

fn u16_at(insns: &[u8], unit: u32) -> Option<u16> {
    let off = (unit as usize).checked_mul(2)?;
    let b0 = *insns.get(off)?;
    let b1 = *insns.get(off.checked_add(1)?)?;
    Some(u16::from_le_bytes([b0, b1]))
}

fn u32_at(insns: &[u8], unit: u32) -> Option<u32> {
    let lo = u16_at(insns, unit)?;
    let hi = u16_at(insns, unit.checked_add(1)?)?;
    Some(u32::from(lo) | (u32::from(hi) << 16))
}

fn s32_at(insns: &[u8], unit: u32) -> Option<i32> {
    u32_at(insns, unit).map(|v| i32::from_ne_bytes(v.to_ne_bytes()))
}

fn can_throw(op: Opcode) -> bool {
    op.flags().intersects(Opcode::Throw.flags())
}

fn can_continue(op: Opcode) -> bool {
    op.flags()
        .intersects(Opcode::Nop.flags().difference(Opcode::Unused(0).flags()))
}

fn is_branch(op: Opcode) -> bool {
    op.flags().intersects(Opcode::Goto.flags())
}

fn is_switch(op: Opcode) -> bool {
    matches!(op, Opcode::PackedSwitch | Opcode::SparseSwitch)
}

fn sets_result(op: Opcode) -> bool {
    InvokeKind::of(op).is_some()
        || matches!(op, Opcode::FilledNewArray | Opcode::FilledNewArrayRange)
}

fn sets_register(op: Opcode) -> bool {
    let can_cont = Opcode::Nop.flags().difference(Opcode::Unused(0).flags());
    let flag = Opcode::Move.flags().difference(can_cont);
    op.flags().intersects(flag)
}

fn sets_wide(op: Opcode) -> bool {
    let flag = Opcode::MoveWide.flags().difference(Opcode::Move.flags());
    op.flags().intersects(flag)
}

/// Destination register `vA` for any instruction with [`sets_register`].
fn fast_dest_register(insns: &[u8], at: u32, first: u16, op: Opcode) -> Option<u16> {
    if !sets_register(op) {
        return None;
    }
    match op {
        // F32x: ØØ|op AAAA BBBB
        Opcode::Move16 | Opcode::MoveWide16 | Opcode::MoveObject16 => {
            u16_at(insns, at.checked_add(1)?)
        }
        // F12x, F11n, F22s, F22c: B|A|op ...
        Opcode::Move
        | Opcode::MoveWide
        | Opcode::MoveObject
        | Opcode::Const4
        | Opcode::InstanceOf
        | Opcode::ArrayLength
        | Opcode::NewArray
        | Opcode::Iget
        | Opcode::IgetWide
        | Opcode::IgetObject
        | Opcode::IgetBoolean
        | Opcode::IgetByte
        | Opcode::IgetChar
        | Opcode::IgetShort
        | Opcode::NegInt
        | Opcode::NotInt
        | Opcode::NegLong
        | Opcode::NotLong
        | Opcode::NegFloat
        | Opcode::NegDouble
        | Opcode::IntToLong
        | Opcode::IntToFloat
        | Opcode::IntToDouble
        | Opcode::LongToInt
        | Opcode::LongToFloat
        | Opcode::LongToDouble
        | Opcode::FloatToInt
        | Opcode::FloatToLong
        | Opcode::FloatToDouble
        | Opcode::DoubleToInt
        | Opcode::DoubleToLong
        | Opcode::DoubleToFloat
        | Opcode::IntToByte
        | Opcode::IntToChar
        | Opcode::IntToShort
        | Opcode::AddInt2addr
        | Opcode::SubInt2addr
        | Opcode::MulInt2addr
        | Opcode::DivInt2addr
        | Opcode::RemInt2addr
        | Opcode::AndInt2addr
        | Opcode::OrInt2addr
        | Opcode::XorInt2addr
        | Opcode::ShlInt2addr
        | Opcode::ShrInt2addr
        | Opcode::UshrInt2addr
        | Opcode::AddLong2addr
        | Opcode::SubLong2addr
        | Opcode::MulLong2addr
        | Opcode::DivLong2addr
        | Opcode::RemLong2addr
        | Opcode::AndLong2addr
        | Opcode::OrLong2addr
        | Opcode::XorLong2addr
        | Opcode::ShlLong2addr
        | Opcode::ShrLong2addr
        | Opcode::UshrLong2addr
        | Opcode::AddFloat2addr
        | Opcode::SubFloat2addr
        | Opcode::MulFloat2addr
        | Opcode::DivFloat2addr
        | Opcode::RemFloat2addr
        | Opcode::AddDouble2addr
        | Opcode::SubDouble2addr
        | Opcode::MulDouble2addr
        | Opcode::DivDouble2addr
        | Opcode::RemDouble2addr
        | Opcode::AddIntLit16
        | Opcode::RsubInt
        | Opcode::MulIntLit16
        | Opcode::DivIntLit16
        | Opcode::RemIntLit16
        | Opcode::AndIntLit16
        | Opcode::OrIntLit16
        | Opcode::XorIntLit16 => Some((first >> 8) & 0xf),
        // F11x, F22x, F21s, F21h, F21c, F23x, F22b, F31i, F31c, F51l: AA|op ...
        _ => Some(first >> 8),
    }
}

/// Register-width category of a Dalvik type (mirrors `dexrs_lift::lower::Category`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TypeCategory {
    Void,
    Narrow,
    Wide,
    Reference,
    Invalid,
}

fn type_category(symbols: &Symbols, ty: TypeId) -> TypeCategory {
    match symbols.type_kind(ty) {
        Some(TypeKind::Primitive(Prim::Void)) => TypeCategory::Void,
        Some(TypeKind::Primitive(Prim::Long | Prim::Double)) => TypeCategory::Wide,
        Some(TypeKind::Primitive(_)) => TypeCategory::Narrow,
        Some(TypeKind::Class | TypeKind::Array) => TypeCategory::Reference,
        None => TypeCategory::Invalid,
    }
}

fn array_component_category(symbols: &Symbols, ty: TypeId) -> Option<TypeCategory> {
    if !symbols.is_array(ty) {
        return None;
    }
    let desc = symbols.get_string(symbols.get_type_string(ty)?)?;
    Some(match desc.as_bytes().get(1) {
        Some(b'Z' | b'B' | b'S' | b'C' | b'I' | b'F') => TypeCategory::Narrow,
        Some(b'J' | b'D') => TypeCategory::Wide,
        Some(b'L' | b'[') => TypeCategory::Reference,
        _ => TypeCategory::Invalid,
    })
}

/// Expected field type category for `iget*`/`iput*`/`sget*`/`sput*` (`0x52..=0x6d`).
fn field_access_category(op: Opcode) -> Option<TypeCategory> {
    if op.is_unused() || op.is_payload() {
        return None;
    }
    let byte = op.byte();
    if !(0x52..=0x6d).contains(&byte) {
        return None;
    }
    Some(match (byte - 0x52) % 7 {
        1 => TypeCategory::Wide,
        2 => TypeCategory::Reference,
        _ => TypeCategory::Narrow,
    })
}

/// Bitmask of wide (register-pair) operands for `op`:
/// bit 0 = `vA`, bit 1 = `vB`, bit 2 = `vC`.
const fn wide_operand_mask(op: Opcode) -> u8 {
    match op {
        Opcode::MoveWide
        | Opcode::MoveWideFrom16
        | Opcode::MoveWide16
        | Opcode::NegLong
        | Opcode::NotLong
        | Opcode::NegDouble
        | Opcode::LongToDouble
        | Opcode::DoubleToLong
        | Opcode::ShlLong
        | Opcode::ShrLong
        | Opcode::UshrLong
        | Opcode::AddLong2addr
        | Opcode::SubLong2addr
        | Opcode::MulLong2addr
        | Opcode::DivLong2addr
        | Opcode::RemLong2addr
        | Opcode::AndLong2addr
        | Opcode::OrLong2addr
        | Opcode::XorLong2addr
        | Opcode::AddDouble2addr
        | Opcode::SubDouble2addr
        | Opcode::MulDouble2addr
        | Opcode::DivDouble2addr
        | Opcode::RemDouble2addr => 0b011,
        Opcode::MoveResultWide
        | Opcode::ReturnWide
        | Opcode::ConstWide16
        | Opcode::ConstWide32
        | Opcode::ConstWide
        | Opcode::ConstWideHigh16
        | Opcode::AgetWide
        | Opcode::AputWide
        | Opcode::IgetWide
        | Opcode::IputWide
        | Opcode::SgetWide
        | Opcode::SputWide
        | Opcode::IntToLong
        | Opcode::IntToDouble
        | Opcode::FloatToLong
        | Opcode::FloatToDouble
        | Opcode::ShlLong2addr
        | Opcode::ShrLong2addr
        | Opcode::UshrLong2addr => 0b001,
        Opcode::LongToInt | Opcode::LongToFloat | Opcode::DoubleToInt | Opcode::DoubleToFloat => {
            0b010
        }
        Opcode::CmplDouble | Opcode::CmpgDouble | Opcode::CmpLong => 0b110,
        Opcode::AddLong
        | Opcode::SubLong
        | Opcode::MulLong
        | Opcode::DivLong
        | Opcode::RemLong
        | Opcode::AndLong
        | Opcode::OrLong
        | Opcode::XorLong
        | Opcode::AddDouble
        | Opcode::SubDouble
        | Opcode::MulDouble
        | Opcode::DivDouble
        | Opcode::RemDouble => 0b111,
        _ => 0,
    }
}

/// Verifies every register operand of `op` at `at` (including high halves of wide register
/// pairs and every element register of `35c`/`3rc`) lies within `0..registers_size`.
fn check_fast_regs(
    insns: &[u8],
    at: u32,
    first: u16,
    op: Opcode,
    registers_size: u16,
) -> Option<()> {
    let wide = wide_operand_mask(op);
    let check = |reg: u16, is_wide: bool| -> Option<()> {
        (u32::from(reg) + u32::from(is_wide) < u32::from(registers_size)).then_some(())
    };
    match op.format().id() {
        "10x" | "10t" | "20t" | "30t" => Some(()),
        "11n" => check((first >> 8) & 0xf, (wide & 1) != 0),
        "11x" | "21t" | "21s" | "21h" | "21c" | "31i" | "31t" | "31c" | "51l" => {
            check(first >> 8, (wide & 1) != 0)
        }
        "12x" | "22t" | "22s" | "22c" => {
            check((first >> 8) & 0xf, (wide & 1) != 0)?;
            check((first >> 12) & 0xf, (wide & 2) != 0)
        }
        "22x" => {
            check(first >> 8, (wide & 1) != 0)?;
            let vb = u16_at(insns, at.checked_add(1)?)?;
            check(vb, (wide & 2) != 0)
        }
        "32x" => {
            let va = u16_at(insns, at.checked_add(1)?)?;
            let vb = u16_at(insns, at.checked_add(2)?)?;
            check(va, (wide & 1) != 0)?;
            check(vb, (wide & 2) != 0)
        }
        "22b" => {
            check(first >> 8, (wide & 1) != 0)?;
            let ccbb = u16_at(insns, at.checked_add(1)?)?;
            check(ccbb & 0xff, (wide & 2) != 0)
        }
        "23x" => {
            check(first >> 8, (wide & 1) != 0)?;
            let ccbb = u16_at(insns, at.checked_add(1)?)?;
            check(ccbb & 0xff, (wide & 2) != 0)?;
            check(ccbb >> 8, (wide & 4) != 0)
        }
        "35c" => {
            let count = usize::from((first >> 12) as u8);
            if count > 5 {
                return None;
            }
            let fedc = u16_at(insns, at.checked_add(2)?)?;
            let regs = [
                fedc & 0xf,
                (fedc >> 4) & 0xf,
                (fedc >> 8) & 0xf,
                (fedc >> 12) & 0xf,
                (first >> 8) & 0xf,
            ];
            for &r in regs.get(..count)? {
                check(r, false)?;
            }
            Some(())
        }
        "3rc" => {
            let count = u32::from((first >> 8) as u8);
            let first_reg = u32::from(u16_at(insns, at.checked_add(2)?)?);
            (first_reg.checked_add(count)? <= u32::from(registers_size)).then_some(())
        }
        _ => None,
    }
}

/// Validates `dexrs_lift::lower` operand type/reference invariants for any non-invoke opcode.
fn validate_fast_non_invoke(
    insns: &[u8],
    at: u32,
    op: Opcode,
    map: &dexrs_model::DexMap,
    symbols: &Symbols,
    ret_cat: TypeCategory,
) -> Option<()> {
    match op {
        Opcode::ReturnVoid => (ret_cat == TypeCategory::Void).then_some(()),
        Opcode::Return => (ret_cat == TypeCategory::Narrow).then_some(()),
        Opcode::ReturnWide => (ret_cat == TypeCategory::Wide).then_some(()),
        Opcode::ReturnObject => (ret_cat == TypeCategory::Reference).then_some(()),
        Opcode::CheckCast | Opcode::InstanceOf => {
            let ty = map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
            (type_category(symbols, ty) == TypeCategory::Reference).then_some(())
        }
        Opcode::NewInstance => {
            let ty = map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
            symbols.is_class(ty).then_some(())
        }
        Opcode::NewArray => {
            let ty = map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
            symbols.is_array(ty).then_some(())
        }
        Opcode::FilledNewArray | Opcode::FilledNewArrayRange => {
            let ty = map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
            matches!(
                array_component_category(symbols, ty),
                Some(TypeCategory::Narrow | TypeCategory::Reference)
            )
            .then_some(())
        }
        Opcode::ConstMethodHandle | Opcode::ConstMethodType => None,
        _ => {
            if let Some(want_cat) = field_access_category(op) {
                let fid = map.field(FieldIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
                let fsym = symbols.get_field(fid)?;
                return (type_category(symbols, fsym.ty) == want_cat).then_some(());
            }
            match op.ref_kind() {
                RefKind::None => Some(()),
                RefKind::Type => {
                    map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
                    Some(())
                }
                RefKind::Field => {
                    let fid = map.field(FieldIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
                    symbols.get_field(fid)?;
                    Some(())
                }
                RefKind::String => {
                    let idx = if op == Opcode::ConstStringJumbo {
                        u32_at(insns, at.checked_add(1)?)?
                    } else {
                        u32::from(u16_at(insns, at.checked_add(1)?)?)
                    };
                    map.string(StringIdx(idx))?;
                    Some(())
                }
                RefKind::Method | RefKind::Proto | RefKind::CallSite | RefKind::MethodHandle => {
                    None
                }
            }
        }
    }
}

fn type_words(symbols: &Symbols, ty: TypeId) -> Option<u32> {
    match symbols.type_kind(ty) {
        Some(TypeKind::Primitive(Prim::Long | Prim::Double)) => Some(2),
        Some(TypeKind::Primitive(Prim::Void)) | None => None,
        Some(TypeKind::Primitive(_) | TypeKind::Class | TypeKind::Array) => Some(1),
    }
}

fn move_result_fits(op: Opcode, symbols: &Symbols, ret: TypeId) -> bool {
    match (op, symbols.type_kind(ret)) {
        (Opcode::MoveResultWide, Some(TypeKind::Primitive(Prim::Long | Prim::Double)))
        | (Opcode::MoveResultObject, Some(TypeKind::Class | TypeKind::Array)) => true,
        (Opcode::MoveResult, Some(TypeKind::Primitive(p))) => {
            !matches!(p, Prim::Void | Prim::Long | Prim::Double)
        }
        _ => false,
    }
}

fn payload_units(insns: &[u8], at: u32, op: Opcode, units: u32) -> Option<u32> {
    let n = match op {
        Opcode::PackedSwitchPayload => {
            let size = u16_at(insns, at.checked_add(1)?)?;
            u32::from(size).checked_mul(2)?.checked_add(4)?
        }
        Opcode::SparseSwitchPayload => {
            let size = u16_at(insns, at.checked_add(1)?)?;
            u32::from(size).checked_mul(4)?.checked_add(2)?
        }
        Opcode::FillArrayDataPayload => {
            let width = u16_at(insns, at.checked_add(1)?)?;
            let count = u32_at(insns, at.checked_add(2)?)?;
            let data_bytes = u64::from(count).checked_mul(u64::from(width))?;
            u32::try_from(data_bytes.div_ceil(2).checked_add(4)?).ok()?
        }
        _ => return None,
    };
    (at.checked_add(n)? <= units).then_some(n)
}

fn branch_rel(insns: &[u8], at: u32, first: u16, op: Opcode) -> Option<i32> {
    match op {
        Opcode::Goto => Some(i32::from(i8::from_ne_bytes([(first >> 8) as u8]))),
        Opcode::Goto16
        | Opcode::IfEq
        | Opcode::IfNe
        | Opcode::IfLt
        | Opcode::IfGe
        | Opcode::IfGt
        | Opcode::IfLe
        | Opcode::IfEqz
        | Opcode::IfNez
        | Opcode::IfLtz
        | Opcode::IfGez
        | Opcode::IfGtz
        | Opcode::IfLez => u16_at(insns, at.checked_add(1)?)
            .map(|u| i32::from(i16::from_ne_bytes(u.to_ne_bytes()))),
        Opcode::Goto32 => s32_at(insns, at.checked_add(1)?),
        _ => None,
    }
}

fn covering_region(regions: &[FastRegion], at: u32) -> Option<usize> {
    let i = regions.partition_point(|r| r.start <= at).checked_sub(1)?;
    (at < regions.get(i)?.end).then_some(i)
}

fn enqueue_target(
    mark: &mut [u8],
    work: &mut Vec<u32>,
    units: u32,
    target: CodeUnit,
    flag: u8,
) -> Option<()> {
    if target.0 >= units {
        return None;
    }
    let slot = mark.get_mut(target.as_usize())?;
    match *slot & KIND_MASK {
        UNSEEN => {
            *slot = START | flag;
            work.push(target.0);
            Some(())
        }
        START => {
            *slot |= flag;
            Some(())
        }
        _ => None,
    }
}

fn mark_payload_extent(mark: &mut [u8], pt: u32, payload_len: u32, units: u32) -> Option<()> {
    let first_kind = *mark.get(pt as usize)? & KIND_MASK;
    match first_kind {
        PAYLOAD => return Some(()),
        UNSEEN => {}
        _ => return None,
    }
    let end = pt.checked_add(payload_len)?;
    if end > units {
        return None;
    }
    for u in pt..end {
        let slot = mark.get_mut(u as usize)?;
        if *slot & KIND_MASK != UNSEEN {
            return None;
        }
        *slot = if u == pt { PAYLOAD } else { DATA };
    }
    Some(())
}

/// Attempts to build the throws [`Summary`] directly from raw Dalvik bytecode without
/// running full SSA lifting ([`dexrs_lift::lift`]).
///
/// - **Tier A**: All instructions decode cleanly with zero `throw` and zero `invoke*`
///   opcodes -> guaranteed empty [`Summary`].
/// - **Tier B**: Zero `throw`, zero `invoke-polymorphic*`/`invoke-custom*`, and zero
///   `invoke*` targeting `"clone"` -> lightweight CFG reachability from offset `0` matching
///   `dexrs_lift::cfg` strictly, collecting `callee(program, mid, kind)` + covering
///   `code.tries` catch types for every reachable invoke.
///
/// Returns `None` on any unhandled edge case so the caller falls back seamlessly to
/// [`dexrs_lift::lift`].
fn try_fast_summarise(
    program: &Program<'_>,
    class: &ClassDef,
    method: &MethodDef,
    code: &Code<'_>,
    fuel_per_method: u64,
) -> Option<Summary> {
    try_fast_summarise_with_tier(program, class, method, code, fuel_per_method).map(|(s, _)| s)
}

fn try_fast_summarise_with_tier(
    program: &Program<'_>,
    class: &ClassDef,
    method: &MethodDef,
    code: &Code<'_>,
    fuel_per_method: u64,
) -> Option<(Summary, FastTier)> {
    if fuel_per_method < MIN_FAST_FUEL {
        return None;
    }
    let units = code.insns_size();
    if units == 0 || units as usize > MAX_FAST_UNITS || code.tries_size() > MAX_FAST_TRIES {
        return None;
    }
    let insns = code.insns;
    if insns.len() < (units as usize).checked_mul(2)? {
        return None;
    }

    let map = program.dex_map(class.dex)?;
    if map.method(method.idx) != Some(method.id) {
        return None;
    }
    let symbols = program.symbols();
    let sym = symbols.get_method(method.id)?;
    let proto = symbols.get_proto(sym.proto)?;
    let is_static = method.access.is_static();
    if !is_static && !symbols.is_class(class.ty) {
        return None;
    }
    let mut param_words = u32::from(!is_static);
    for &p in &proto.params {
        param_words = param_words.checked_add(type_words(symbols, p)?)?;
    }
    if code.ins_size > code.registers_size || u32::from(code.ins_size) != param_words {
        return None;
    }
    let ret_cat = type_category(symbols, proto.ret);
    if ret_cat == TypeCategory::Invalid {
        return None;
    }

    // Tier A linear pre-scan: verify every instruction/payload decodes cleanly and check for
    // `invoke-polymorphic*`, `invoke-custom*`, `throw`, or normal `invoke*`. Straight-line
    // methods with no tries, branches, payloads, specials, invokes or throws return immediately
    // after full register + operand invariant validation; anything with CFG structure or tries
    // falls through to Tier B's reachability walk.
    let mut tier_a_ok = code.tries_size() == 0;
    let mut has_invoke = false;
    let mut has_throw = false;
    let mut pos = 0u32;
    while pos < units {
        let first = u16_at(insns, pos)?;
        let op = Opcode::from_unit(first);
        if op.is_unused() {
            return None;
        }
        if op.is_payload() {
            let n = payload_units(insns, pos, op, units)?;
            pos = pos.checked_add(n)?;
            tier_a_ok = false;
            continue;
        }
        let n = u32::from(op.format().units()?);
        let next = pos.checked_add(n)?;
        if next > units {
            return None;
        }
        match op {
            Opcode::InvokePolymorphic
            | Opcode::InvokePolymorphicRange
            | Opcode::InvokeCustom
            | Opcode::InvokeCustomRange
            | Opcode::ConstMethodHandle
            | Opcode::ConstMethodType => return None,
            Opcode::Throw => {
                has_throw = true;
                tier_a_ok = false;
            }
            _ if InvokeKind::of(op).is_some() => {
                has_invoke = true;
                tier_a_ok = false;
            }
            _ if tier_a_ok => {
                if is_branch(op)
                    || is_switch(op)
                    || matches!(
                        op,
                        Opcode::FillArrayData
                            | Opcode::FilledNewArray
                            | Opcode::FilledNewArrayRange
                            | Opcode::MoveResult
                            | Opcode::MoveResultWide
                            | Opcode::MoveResultObject
                            | Opcode::MoveException
                    )
                    || (!can_continue(op) && next < units)
                {
                    tier_a_ok = false;
                } else if can_continue(op) && next == units {
                    return None;
                } else {
                    check_fast_regs(insns, pos, first, op, code.registers_size)?;
                    validate_fast_non_invoke(insns, pos, op, map, symbols, ret_cat)?;
                }
            }
            _ => {}
        }
        pos = next;
    }
    if tier_a_ok && !has_invoke && !has_throw {
        return Some((Summary::default(), FastTier::TierA));
    }

    // Tier B: read & validate try ranges (matching `dexrs_lift::cfg::read_tries`).
    let mut regions: Vec<FastRegion> = Vec::with_capacity(usize::from(code.tries_size()));
    if code.tries_size() > 0 {
        let list = code.catch_handlers();
        let mut prev_end = 0u32;
        let mut total_entries = 0usize;
        let mut seen_types: Vec<TypeId> = Vec::new();
        for t in code.tries() {
            let end = t.end()?;
            if t.insn_count == 0 || end.0 > units || t.start.0 < prev_end {
                return None;
            }
            prev_end = end.0;
            let handler = list.handler(t.handler_off).ok()?;
            let entry_count =
                (handler.len() as usize).saturating_add(usize::from(handler.catch_all().is_some()));
            total_entries = total_entries.saturating_add(entry_count);
            if total_entries > MAX_FAST_HANDLERS {
                return None;
            }
            let mut effective = Vec::with_capacity(entry_count);
            seen_types.clear();
            for (ty_idx, addr) in handler.catches() {
                let ty = map.ty(ty_idx)?;
                if !symbols.is_class(ty) {
                    return None;
                }
                if !seen_types.contains(&ty) {
                    seen_types.push(ty);
                    effective.push((Some(ty), addr.0));
                }
            }
            if let Some(addr) = handler.catch_all() {
                effective.push((None, addr.0));
            }
            regions.push(FastRegion {
                start: t.start.0,
                end: end.0,
                handlers: effective,
            });
        }
    }

    // Lightweight CFG reachability walk from offset 0 (matching `dexrs_lift::cfg::walk`).
    let mut stack_mark = [0u8; STACK_FAST_UNITS];
    let mut heap_mark: Vec<u8>;
    let mark: &mut [u8] = if let Some(slice) = stack_mark.get_mut(..units as usize) {
        slice
    } else {
        heap_mark = vec![0u8; units as usize];
        &mut heap_mark
    };
    let mut work: Vec<u32> = Vec::with_capacity(16);
    if let Some(slot) = mark.first_mut() {
        *slot = START | NORMAL_NON_RESULT | JUMP_OR_ENTRY;
        work.push(0);
    }
    let mut invokes: Vec<(u32, MethodId, InvokeKind)> = Vec::new();
    let mut specials: Vec<(u32, bool)> = Vec::new();
    let mut has_reachable_throw = false;
    let mut total_switch_cases = 0u64;
    let max_switch_cases = u64::from(units).saturating_mul(4);
    let mut total_fill_bytes = 0u64;
    let max_fill_bytes = u64::from(units).saturating_mul(4);

    while let Some(at) = work.pop() {
        let first = u16_at(insns, at)?;
        let op = Opcode::from_unit(first);
        if op.is_payload() || op.is_unused() {
            return None;
        }
        let n = u32::from(op.format().units()?);
        let end = at.checked_add(n)?;
        if end > units {
            return None;
        }
        for u in at.saturating_add(1)..end {
            let slot = mark.get_mut(u as usize)?;
            if matches!(*slot & KIND_MASK, START | DATA | PAYLOAD) {
                return None;
            }
            *slot = INNER;
        }

        // Validate instruction-specific constraints that `dexrs_lift` checks.
        if let Some(kind) = InvokeKind::of(op) {
            let is_range = matches!(
                op,
                Opcode::InvokeVirtualRange
                    | Opcode::InvokeSuperRange
                    | Opcode::InvokeDirectRange
                    | Opcode::InvokeStaticRange
                    | Opcode::InvokeInterfaceRange
            );
            let method_idx = MethodIdx(u32::from(u16_at(insns, at.checked_add(1)?)?));
            let mid = map.method(method_idx)?;
            let m_sym = symbols.get_method(mid)?;
            // `clone()` requires SSA `array_receiver` hint check (JLS §10.7).
            if symbols.get_string(m_sym.name) == Some("clone") {
                return None;
            }
            let m_proto = symbols.get_proto(m_sym.proto)?;
            let receiver_word = u32::from(kind != InvokeKind::Static);
            if is_range {
                let count = u32::from((first >> 8) as u8);
                let first_reg = u32::from(u16_at(insns, at.checked_add(2)?)?);
                if first_reg.checked_add(count)? > u32::from(code.registers_size) {
                    return None;
                }
                let mut expected = receiver_word;
                for &p in &m_proto.params {
                    expected = expected.checked_add(type_words(symbols, p)?)?;
                }
                if count != expected {
                    return None;
                }
            } else {
                let count = usize::from((first >> 12) as u8);
                if count > 5 {
                    return None;
                }
                let fedc = u16_at(insns, at.checked_add(2)?)?;
                let regs = [
                    fedc & 0xf,
                    (fedc >> 4) & 0xf,
                    (fedc >> 8) & 0xf,
                    (fedc >> 12) & 0xf,
                    (first >> 8) & 0xf,
                ];
                for &r in regs.get(..count)? {
                    if r >= code.registers_size {
                        return None;
                    }
                }
                let mut k = receiver_word as usize;
                for &p in &m_proto.params {
                    let w = type_words(symbols, p)?;
                    if w == 2 {
                        let lo = *regs.get(k)?;
                        let hi = *regs.get(k + 1)?;
                        if hi != lo.checked_add(1)? {
                            return None;
                        }
                        k += 2;
                    } else {
                        k += 1;
                    }
                }
                if k != count {
                    return None;
                }
            }
            // If immediately followed by `move-result*`, verify the width/kind matches `ret`.
            if end < units {
                let next_op = Opcode::from_unit(u16_at(insns, end)?);
                if matches!(
                    next_op,
                    Opcode::MoveResult | Opcode::MoveResultWide | Opcode::MoveResultObject
                ) && !move_result_fits(next_op, symbols, m_proto.ret)
                {
                    return None;
                }
            }
            invokes.push((at, mid, kind));
        } else {
            check_fast_regs(insns, at, first, op, code.registers_size)?;
            validate_fast_non_invoke(insns, at, op, map, symbols, ret_cat)?;
            match op {
                Opcode::Throw => {
                    has_reachable_throw = true;
                }
                Opcode::MoveResult | Opcode::MoveResultWide | Opcode::MoveResultObject => {
                    specials.push((at, true));
                }
                Opcode::MoveException => {
                    specials.push((at, false));
                }
                Opcode::FilledNewArray | Opcode::FilledNewArrayRange if end < units => {
                    let next_op = Opcode::from_unit(u16_at(insns, end)?);
                    if matches!(next_op, Opcode::MoveResult | Opcode::MoveResultWide) {
                        return None;
                    }
                }
                _ => {}
            }
        }

        // Follow control-flow edges (matching `dexrs_lift::cfg::walk` strictly).
        if is_branch(op) {
            let rel = branch_rel(insns, at, first, op)?;
            let target = CodeUnit(at).offset_by(rel)?;
            enqueue_target(
                mark,
                &mut work,
                units,
                target,
                NORMAL_NON_RESULT | JUMP_OR_ENTRY,
            )?;
        }
        if is_switch(op) {
            let rel = s32_at(insns, at.checked_add(1)?)?;
            let pt = CodeUnit(at).offset_by(rel)?;
            if pt.0 >= units || pt.0 % 2 != 0 {
                return None;
            }
            let ident = u16_at(insns, pt.0)?;
            let size = u16_at(insns, pt.0.checked_add(1)?)?;
            let size_u32 = u32::from(size);
            total_switch_cases = total_switch_cases.saturating_add(u64::from(size_u32));
            if total_switch_cases > max_switch_cases {
                return None;
            }
            if op == Opcode::PackedSwitch {
                if ident != 0x0100 {
                    return None;
                }
                let p_units = size_u32.checked_mul(2)?.checked_add(4)?;
                mark_payload_extent(mark, pt.0, p_units, units)?;
                let first_key = s32_at(insns, pt.0.checked_add(2)?)?;
                if let Some(last) = size_u32.checked_sub(1) {
                    first_key.checked_add(i32::try_from(last).ok()?)?;
                }
                let targets_base = pt.0.checked_add(4)?;
                for i in 0..size_u32 {
                    let case_rel = s32_at(insns, targets_base.checked_add(i.checked_mul(2)?)?)?;
                    let target = CodeUnit(at).offset_by(case_rel)?;
                    enqueue_target(
                        mark,
                        &mut work,
                        units,
                        target,
                        NORMAL_NON_RESULT | JUMP_OR_ENTRY,
                    )?;
                }
            } else {
                if ident != 0x0200 {
                    return None;
                }
                let p_units = size_u32.checked_mul(4)?.checked_add(2)?;
                mark_payload_extent(mark, pt.0, p_units, units)?;
                let keys_base = pt.0.checked_add(2)?;
                let targets_base = keys_base.checked_add(size_u32.checked_mul(2)?)?;
                let mut prev_key: Option<i32> = None;
                for i in 0..size_u32 {
                    let off = i.checked_mul(2)?;
                    let key = s32_at(insns, keys_base.checked_add(off)?)?;
                    if prev_key.is_some_and(|p| key <= p) {
                        return None;
                    }
                    prev_key = Some(key);
                    let case_rel = s32_at(insns, targets_base.checked_add(off)?)?;
                    let target = CodeUnit(at).offset_by(case_rel)?;
                    enqueue_target(
                        mark,
                        &mut work,
                        units,
                        target,
                        NORMAL_NON_RESULT | JUMP_OR_ENTRY,
                    )?;
                }
            }
        }
        if op == Opcode::FillArrayData {
            let rel = s32_at(insns, at.checked_add(1)?)?;
            let pt = CodeUnit(at).offset_by(rel)?;
            if pt.0 >= units || pt.0 % 2 != 0 {
                return None;
            }
            if u16_at(insns, pt.0)? != 0x0300 {
                return None;
            }
            let width = u16_at(insns, pt.0.checked_add(1)?)?;
            if !matches!(width, 1 | 2 | 4 | 8) {
                return None;
            }
            let count = u32_at(insns, pt.0.checked_add(2)?)?;
            let data_bytes = u64::from(count).checked_mul(u64::from(width))?;
            total_fill_bytes = total_fill_bytes.checked_add(data_bytes)?;
            if total_fill_bytes > max_fill_bytes {
                return None;
            }
            let p_units = payload_units(insns, pt.0, Opcode::FillArrayDataPayload, units)?;
            mark_payload_extent(mark, pt.0, p_units, units)?;
        }
        if can_continue(op) {
            if end >= units {
                return None;
            }
            let flag = if sets_result(op) {
                FALLTHROUGH_FROM_RESULT
            } else {
                NORMAL_NON_RESULT
            };
            enqueue_target(mark, &mut work, units, CodeUnit(end), flag)?;
        }
        if can_throw(op) && !regions.is_empty() {
            if let Some(r) = covering_region(&regions, at).and_then(|ri| regions.get(ri)) {
                for &(_, h_at) in &r.handlers {
                    enqueue_target(mark, &mut work, units, CodeUnit(h_at), CATCH_IN)?;
                }
            }
        }
    }

    // Validate `move-result*` and `move-exception` placement (matching `dexrs_lift::cfg::build`).
    for (at, is_move_result) in specials {
        let bits = *mark.get(at as usize)?;
        if is_move_result {
            if (bits & FALLTHROUGH_FROM_RESULT) == 0 || (bits & (NORMAL_NON_RESULT | CATCH_IN)) != 0
            {
                return None;
            }
        } else if (bits & CATCH_IN) == 0
            || (bits & (NORMAL_NON_RESULT | FALLTHROUGH_FROM_RESULT)) != 0
        {
            return None;
        }
    }

    // Resolve any reachable `throw vA` whose register was provably defined by a `new-instance`
    // in the same straight-line block (no intervening jump/handler merge or write to `vA`).
    // Any other `throw` (catch rethrow, phi, parameter, return value) falls back to `lift`.
    let mut throw_sites: Vec<(u32, TypeId)> = Vec::new();
    if has_reachable_throw {
        let mut recent: [Option<(u16, TypeId)>; 4] = [None; 4];
        let mut recent_cursor = 0usize;
        let mut prev_fallthrough: Option<u32> = None;
        let mut at = 0u32;
        while at < units {
            let bits = *mark.get(at as usize)?;
            if bits & KIND_MASK != START {
                at += 1;
                continue;
            }
            if (bits & (JUMP_OR_ENTRY | CATCH_IN)) != 0 || prev_fallthrough != Some(at) {
                recent = [None; 4];
                recent_cursor = 0;
            }
            let first = u16_at(insns, at)?;
            let op = Opcode::from_unit(first);
            let n = u32::from(op.format().units()?);
            let end = at.checked_add(n)?;
            if op == Opcode::NewInstance {
                let reg = first >> 8;
                let ty = map.ty(TypeIdx(u32::from(u16_at(insns, at.checked_add(1)?)?)))?;
                if reg >= code.registers_size || !symbols.is_class(ty) {
                    return None;
                }
                let mut updated = false;
                for (r, t) in recent.iter_mut().flatten() {
                    if *r == reg {
                        *t = ty;
                        updated = true;
                        break;
                    }
                }
                if !updated {
                    if let Some(slot) = recent.get_mut(recent_cursor) {
                        *slot = Some((reg, ty));
                    }
                    recent_cursor = (recent_cursor + 1) % recent.len();
                }
            } else if op == Opcode::Throw {
                let reg = first >> 8;
                let found = recent
                    .iter()
                    .flatten()
                    .find_map(|&(r, ty)| (r == reg).then_some(ty))?;
                throw_sites.push((at, found));
            } else if let Some(dst) = fast_dest_register(insns, at, first, op) {
                let wide = sets_wide(op);
                for slot in &mut recent {
                    if let Some((r, _)) = slot {
                        if *r == dst || (wide && Some(*r) == dst.checked_add(1)) {
                            *slot = None;
                        }
                    }
                }
            }
            prev_fallthrough = can_continue(op).then_some(end);
            at = end;
        }
    }

    // Assemble the exact Summary from reachable invokes + proven local throws + covering catches.
    let mut out = Summary::default();
    let mut empty_list_idx: Option<u32> = None;
    let mut region_list_idx: Vec<Option<u32>> = vec![None; regions.len()];
    let mut catches_for = |at: u32, out: &mut Summary| -> u32 {
        match covering_region(&regions, at) {
            None => *empty_list_idx.get_or_insert_with(|| {
                let k = u32::try_from(out.lists.len()).unwrap_or(u32::MAX);
                out.lists.push(Box::new([]));
                k
            }),
            Some(ri) => {
                if let Some(Some(k)) = region_list_idx.get(ri) {
                    *k
                } else {
                    let entries: Box<[Entry]> = regions
                        .get(ri)
                        .map_or(&[][..], |r| r.handlers.as_slice())
                        .iter()
                        .map(|&(ty, _)| Entry { ty, handler: 0 })
                        .collect();
                    let k = u32::try_from(out.lists.len()).unwrap_or(u32::MAX);
                    out.lists.push(entries);
                    if let Some(slot) = region_list_idx.get_mut(ri) {
                        *slot = Some(k);
                    }
                    k
                }
            }
        }
    };
    for (at, mid, kind) in invokes {
        let Some(raise) = callee(program, mid, kind) else {
            continue;
        };
        let catches = catches_for(at, &mut out);
        out.sites.push(Site { raise, catches });
    }
    for (at, ty) in throw_sites {
        let catches = catches_for(at, &mut out);
        out.sites.push(Site {
            raise: Raise::Types(Box::new([ty])),
            catches,
        });
    }
    Some((out, FastTier::TierB))
}

/// Whether `m` is a static initialiser.
fn is_static_init(program: &Program<'_>, m: MethodId) -> bool {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|x| s.get_string(x.name))
        .is_some_and(|n| n == "<clinit>")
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
        return Some(Raise::Computed(
            program.get_class_by_id(c)?.methods.get(i)?.id,
        ));
    }
    let resolved = program.resolve_method_decl(m, kind);
    // javac calls the method a framework bridge stands for, which may declare less
    // (`StringBuilder.append(char)` returning `Appendable`).
    let bridged = resolved
        .as_ref()
        .filter(|(_, d)| d.access.is_bridge() && !d.throws.is_empty())
        .and_then(|(ty, _)| {
            let sym = s.get_method(m)?;
            let descriptor = s.proto_descriptor(sym.proto);
            let (params, _) = descriptor.rsplit_once(')')?;
            program
                .framework_methods(*ty, s.get_string(sym.name)?)
                .into_iter()
                .find(|f| {
                    !f.decl.access.is_bridge()
                        && f.descriptor
                            .rsplit_once(')')
                            .is_some_and(|(p, _)| p == params)
                })
                .map(|f| f.decl.throws)
        });
    let throws = bridged
        .or_else(|| resolved.map(|(_, d)| d.throws))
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
    d.overridden.iter().all(|l| l.iter().any(|&t| cx.sub(e, t)))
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
    total_methods: usize,
    fuel_per_method: u64,
) -> BTreeMap<MethodId, MethodThrows> {
    // Callers of each computed callee, plus initial active seeds (methods with a direct
    // `Raise::Types` or `Raise::Declared` site). A method whose sites are all `Raise::Computed`
    // raises nothing until one of its callees gains a non-empty `printed` list and wakes it.
    let mut callers: BTreeMap<MethodId, BTreeSet<MethodId>> = BTreeMap::new();
    let mut queue: VecDeque<MethodId> = VecDeque::new();
    let mut queued: BTreeSet<MethodId> = BTreeSet::new();
    // What each method prints. A `Throws` annotation is fixed: the list without the checked
    // exceptions the method may not declare (R8 merges classes and interfaces, and an
    // annotation may then name what an overridden method does not declare).
    let mut printed: BTreeMap<MethodId, Box<[TypeId]>> = BTreeMap::new();
    for (&m, (_, d)) in table {
        if let Some(a) = &d.annotation {
            let list: Box<[TypeId]> = a
                .iter()
                .copied()
                .filter(|&t| !cx.is_checked(t) || allowed(cx, d, t))
                .collect();
            printed.insert(m, list);
        } else if !d.required.is_empty() {
            let list = d.required.iter().copied().collect();
            printed.insert(m, maximal(cx, &list));
        }
    }
    for (&m, (s, _)) in table {
        let Some(s) = s else {
            continue;
        };
        let mut has_direct = false;
        for site in &s.sites {
            match &site.raise {
                Raise::Computed(c) => {
                    callers.entry(*c).or_default().insert(m);
                    has_direct |= printed.contains_key(c);
                }
                Raise::Types(_) | Raise::Declared(_) => {
                    has_direct = true;
                }
                Raise::Rethrow(_) => {}
            }
        }
        if has_direct && queued.insert(m) {
            queue.push_back(m);
        }
    }
    let mut raised_of: BTreeMap<MethodId, BTreeSet<TypeId>> = BTreeMap::new();
    let mut budget = total_methods.saturating_mul(ROUNDS_PER_METHOD);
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
            let prev = printed.get(&m).map_or(&[][..], |b| b.as_ref());
            if prev != p.as_ref() {
                if p.is_empty() {
                    printed.remove(&m);
                } else {
                    printed.insert(m, p);
                }
                for &c in callers.get(&m).into_iter().flatten() {
                    if queued.insert(c) {
                        queue.push_back(c);
                    }
                }
            }
        }
        if r.is_empty() {
            raised_of.remove(&m);
        } else {
            raised_of.insert(m, r);
        }
    }
    let mut out = BTreeMap::new();
    for (&m, (_, d)) in table {
        let r = raised_of.remove(&m).unwrap_or_default();
        let (printed_list, from_annotation, undeclarable) = if d.annotation.is_some() {
            let p = printed.get(&m).cloned().unwrap_or_default();
            let checked: Vec<TypeId> = p.iter().copied().filter(|&t| cx.is_checked(t)).collect();
            let not_covered: Box<[TypeId]> = r
                .iter()
                .copied()
                .filter(|&e| !checked.iter().any(|&t| cx.sub(e, t)))
                .collect();
            (p, true, not_covered)
        } else {
            let p = printed.get(&m).cloned().unwrap_or_default();
            let undeclarable: Box<[TypeId]> =
                r.iter().copied().filter(|&e| !allowed(cx, d, e)).collect();
            (p, false, undeclarable)
        };
        // A method with an annotation keeps its entry even when no type of it is left: readers
        // take the declaration, annotation included, for a method without one.
        if !from_annotation && printed_list.is_empty() && r.is_empty() && undeclarable.is_empty() {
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

#[cfg(test)]
mod tests {
    use dexrs_container::Artifact;
    use dexrs_insn::Flags;
    use dexrs_model::Role;
    use dexrs_plugin::Hooks;

    use super::*;
    use crate::options::DecompileOptions;

    #[test]
    fn flag_helpers_match_dexrs_insn_flags() {
        for b in 0u8..=u8::MAX {
            let op = Opcode::from_byte(b);
            let f = op.flags();
            assert_eq!(can_throw(op), f.contains(Flags::CAN_THROW), "{op:?}");
            assert_eq!(can_continue(op), f.contains(Flags::CAN_CONTINUE), "{op:?}");
            assert_eq!(is_branch(op), f.contains(Flags::BRANCH), "{op:?}");
            assert_eq!(is_switch(op), f.contains(Flags::SWITCH), "{op:?}");
            assert_eq!(sets_result(op), f.contains(Flags::SETS_RESULT), "{op:?}");
            assert_eq!(
                sets_register(op),
                f.contains(Flags::SETS_REGISTER),
                "{op:?}"
            );
            assert_eq!(sets_wide(op), f.contains(Flags::SETS_WIDE), "{op:?}");
            if f.contains(Flags::SETS_WIDE) {
                assert_ne!(
                    wide_operand_mask(op) & 1,
                    0,
                    "SETS_WIDE opcode missing wide vA bit: {op:?}"
                );
            }
            if f.contains(Flags::SETS_REGISTER) {
                // Non-trivial byte pattern to verify 4-bit vs 8-bit vs 16-bit register decoding.
                let raw: [u8; 10] = [b, 0xAB, 0x34, 0x12, 0x78, 0x56, 0x00, 0x00, 0x00, 0x00];
                let decoded = dexrs_insn::decode(&raw, CodeUnit(0)).unwrap();
                let first = u16::from_le_bytes([raw[0], raw[1]]);
                assert_eq!(
                    fast_dest_register(&raw, 0, first, op),
                    decoded.dest_register(),
                    "dest_register mismatch for {op:?}"
                );
            }
        }
        for op in [
            Opcode::PackedSwitchPayload,
            Opcode::SparseSwitchPayload,
            Opcode::FillArrayDataPayload,
        ] {
            let f = op.flags();
            assert_eq!(can_throw(op), f.contains(Flags::CAN_THROW), "{op:?}");
            assert_eq!(can_continue(op), f.contains(Flags::CAN_CONTINUE), "{op:?}");
            assert_eq!(is_branch(op), f.contains(Flags::BRANCH), "{op:?}");
            assert_eq!(is_switch(op), f.contains(Flags::SWITCH), "{op:?}");
            assert_eq!(sets_result(op), f.contains(Flags::SETS_RESULT), "{op:?}");
            assert_eq!(
                sets_register(op),
                f.contains(Flags::SETS_REGISTER),
                "{op:?}"
            );
            assert_eq!(sets_wide(op), f.contains(Flags::SETS_WIDE), "{op:?}");
        }
    }

    #[test]
    fn fast_path_matches_full_lift_across_all_fixtures() {
        let framework = crate::embedded_framework().unwrap();
        let opts = DecompileOptions::default();
        let hooks = Hooks::none();
        let irs = StageIrs::new(None, &opts, &hooks);
        let budgets = Budgets::DEFAULT;

        let mut fixtures_checked = 0usize;
        let mut tier_a_hits = 0usize;
        let mut tier_b_hits = 0usize;
        let mut fallbacks = 0usize;

        for fx in dexrs_testkit::fixtures() {
            let name = fx.path.file_name().unwrap().to_string_lossy().into_owned();
            let path = dexrs_testkit::fixtures_dir().join(&name);
            let artifact = Artifact::open(&path).unwrap();
            let entries = artifact.dex_entries().unwrap();
            let mut program = Program::new();
            program.set_framework(&framework).unwrap();
            for e in &entries {
                let dex = e.open().unwrap();
                program
                    .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                    .unwrap();
            }
            program.finish().unwrap();

            for c in program.classes() {
                let Some(dex) = program.get_dex(c.dex) else {
                    continue;
                };
                for m in &c.methods {
                    let Some(off) = m.code else {
                        continue;
                    };
                    let Ok(code) = dex.code(off) else {
                        continue;
                    };
                    match try_fast_summarise_with_tier(&program, c, m, &code, budgets.throws) {
                        Some((_, FastTier::TierA)) => tier_a_hits += 1,
                        Some((_, FastTier::TierB)) => tier_b_hits += 1,
                        None => fallbacks += 1,
                    }
                }
            }

            let fast =
                compute_with(&program, &budgets, &irs, &Bridges::default(), true, None).unwrap();
            let slow =
                compute_with(&program, &budgets, &irs, &Bridges::default(), false, None).unwrap();
            assert_eq!(fast, slow, "throws mismatch on fixture {name}");
            fixtures_checked += 1;
        }

        assert!(fixtures_checked > 0, "expected fixture DEXs");
        assert!(tier_a_hits > 0, "expected Tier A fast-path hits");
        assert!(tier_b_hits > 0, "expected Tier B fast-path hits");
        assert!(fallbacks > 0, "expected fallback methods (e.g. throws)");
    }

    #[test]
    fn tiny_budget_falls_back_to_lift() {
        let framework = crate::embedded_framework().unwrap();
        let path = dexrs_testkit::fixtures_dir().join("java-invoke.dex");
        let artifact = Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        program.set_framework(&framework).unwrap();
        for e in &entries {
            let dex = e.open().unwrap();
            program
                .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                .unwrap();
        }
        program.finish().unwrap();

        let opts = DecompileOptions::default();
        let hooks = Hooks::none();
        let irs = StageIrs::new(None, &opts, &hooks);
        let tiny = Budgets {
            throws: 1,
            ..Budgets::DEFAULT
        };
        let fast = compute_with(&program, &tiny, &irs, &Bridges::default(), true, None).unwrap();
        let slow = compute_with(&program, &tiny, &irs, &Bridges::default(), false, None).unwrap();
        assert_eq!(fast, slow);
    }

    fn build_code_bytes(registers_size: u16, ins_size: u16, units: &[u16]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(16 + units.len() * 2);
        buf.extend_from_slice(&registers_size.to_le_bytes());
        buf.extend_from_slice(&ins_size.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // outs_size
        buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
        buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
        buf.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for &u in units {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        buf
    }

    #[test]
    fn malformed_register_and_type_bytecode_falls_back_to_lift() {
        let framework = crate::embedded_framework().unwrap();

        // Pick a fixture that has primitive, class, narrow-array, wide-array types, a field,
        // a static `()V` method, and a static `()I` method (or find across fixtures).
        let mut checked_cases = 0usize;
        for fx in dexrs_testkit::fixtures() {
            let name = fx.path.file_name().unwrap().to_string_lossy().into_owned();
            let path = dexrs_testkit::fixtures_dir().join(&name);
            let artifact = Artifact::open(&path).unwrap();
            let entries = artifact.dex_entries().unwrap();
            let mut program = Program::new();
            program.set_framework(&framework).unwrap();
            for e in &entries {
                let dex = e.open().unwrap();
                program
                    .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                    .unwrap();
            }
            program.finish().unwrap();

            let symbols = program.symbols();
            let Some(map) = program.dex_map(dexrs_model::DexId(0)) else {
                continue;
            };
            let prim_type_idx = map
                .types()
                .iter()
                .position(|&t| symbols.type_kind(t) == Some(TypeKind::Primitive(Prim::Int)))
                .map(|i| i as u16);
            let class_type_idx = map
                .types()
                .iter()
                .position(|&t| symbols.is_class(t))
                .map(|i| i as u16);
            let narrow_arr_idx = map
                .types()
                .iter()
                .position(|&t| array_component_category(symbols, t) == Some(TypeCategory::Narrow))
                .map(|i| i as u16);
            let wide_arr_idx = map
                .types()
                .iter()
                .position(|&t| array_component_category(symbols, t) == Some(TypeCategory::Wide))
                .map(|i| i as u16);
            let narrow_field_idx = map
                .fields()
                .iter()
                .position(|&f| {
                    symbols
                        .get_field(f)
                        .is_some_and(|fs| type_category(symbols, fs.ty) == TypeCategory::Narrow)
                })
                .map(|i| i as u16);

            let mut void_method: Option<(&ClassDef, &MethodDef, u16)> = None;
            let mut int_method: Option<(&ClassDef, &MethodDef)> = None;
            for c in program.classes() {
                if c.dex != dexrs_model::DexId(0) {
                    continue;
                }
                for m in &c.methods {
                    if !m.access.is_static() {
                        continue;
                    }
                    let Some(sym) = symbols.get_method(m.id) else {
                        continue;
                    };
                    let Some(proto) = symbols.get_proto(sym.proto) else {
                        continue;
                    };
                    if !proto.params.is_empty() {
                        continue;
                    }
                    match type_category(symbols, proto.ret) {
                        TypeCategory::Void if void_method.is_none() => {
                            if let Ok(idx) = u16::try_from(m.idx.0) {
                                void_method = Some((c, m, idx));
                            }
                        }
                        TypeCategory::Narrow if int_method.is_none() => {
                            int_method = Some((c, m));
                        }
                        _ => {}
                    }
                }
            }

            let (
                Some(prim_ty),
                Some(class_ty),
                Some(narrow_arr_ty),
                Some(wide_arr_ty),
                Some(narrow_field),
                Some((vc, vm, static_void_idx)),
            ) = (
                prim_type_idx,
                class_type_idx,
                narrow_arr_idx,
                wide_arr_idx,
                narrow_field_idx,
                void_method,
            )
            else {
                continue;
            };

            let assert_both_reject =
                |label: &str, c: &ClassDef, m: &MethodDef, regs: u16, ins: u16, insns: &[u16]| {
                    let raw = build_code_bytes(regs, ins, insns);
                    let code = Code::parse(&raw, dexrs_format::Offset(0)).unwrap();
                    let fast = try_fast_summarise(&program, c, m, &code, Budgets::DEFAULT.throws);
                    let mut fuel = Fuel::new(Budgets::DEFAULT.throws);
                    let lifted = dexrs_lift::lift(&program, c.dex, c, m, &code, &mut fuel);
                    assert!(
                        lifted.is_err(),
                        "expected dexrs_lift::lift to reject malformed case '{label}' in {name}"
                    );
                    assert!(
                        fast.is_none(),
                        "expected try_fast_summarise to fall back to lift on '{label}' in {name}"
                    );
                };

            // Prefix with `invoke-static {}, static_void_idx` (35c: count=0) to force Tier B,
            // and also test Tier A (without invoke) on straight-line cases!
            let invoke_void = [0x0071u16, static_void_idx, 0x0000];

            // 1. Out-of-bounds register on `const/4 v5, 0` with registers_size = 1 (Tier A + B).
            assert_both_reject("tier_a_const4_oob_reg", vc, vm, 1, 0, &[0x0512, 0x000e]);
            assert_both_reject(
                "tier_b_const4_oob_reg",
                vc,
                vm,
                1,
                0,
                &[
                    invoke_void[0],
                    invoke_void[1],
                    invoke_void[2],
                    0x0512,
                    0x000e,
                ],
            );

            // 2. Out-of-bounds wide register pair: `const-wide/16 v0, 0` with registers_size = 1.
            assert_both_reject("wide_pair_oob", vc, vm, 1, 0, &[0x0016, 0x0000, 0x000e]);

            // 3. `filled-new-array {v3}, [I` with registers_size = 1.
            assert_both_reject(
                "filled_new_array_oob_reg",
                vc,
                vm,
                1,
                0,
                &[0x1024, narrow_arr_ty, 0x0003, 0x000e],
            );

            // 4. `filled-new-array/range {v0..v1}, [I` with registers_size = 1 (`0 + 2 > 1`).
            assert_both_reject(
                "filled_new_array_range_oob",
                vc,
                vm,
                1,
                0,
                &[0x0225, narrow_arr_ty, 0x0000, 0x000e],
            );

            // 5. `filled-new-array {v0}, [J` (wide element type).
            assert_both_reject(
                "filled_new_array_wide_elem",
                vc,
                vm,
                2,
                0,
                &[0x0012, 0x1024, wide_arr_ty, 0x0000, 0x000e],
            );

            // 6. `check-cast v0, I` (primitive type).
            assert_both_reject(
                "check_cast_prim",
                vc,
                vm,
                2,
                0,
                &[0x0012, 0x001f, prim_ty, 0x000e],
            );

            // 7. `instance-of v0, v0, I` (primitive type).
            assert_both_reject(
                "instance_of_prim",
                vc,
                vm,
                2,
                0,
                &[0x0012, 0x0020, prim_ty, 0x000e],
            );

            // 8. `new-array v0, v0, Lclass;` (non-array type).
            assert_both_reject(
                "new_array_non_array",
                vc,
                vm,
                2,
                0,
                &[0x0012, 0x0023, class_ty, 0x000e],
            );

            // 9. `new-instance v0, [I` (non-class type).
            assert_both_reject(
                "new_instance_non_class",
                vc,
                vm,
                2,
                0,
                &[0x0022, narrow_arr_ty, 0x000e],
            );

            // 10. `sget-wide v0, narrow_field` (field-type mismatch vs opcode kind).
            assert_both_reject(
                "sget_wide_on_narrow_field",
                vc,
                vm,
                2,
                0,
                &[0x0061, narrow_field, 0x000e],
            );

            // 11. `return v0` inside a `()V` method.
            assert_both_reject("return_int_in_void_method", vc, vm, 1, 0, &[0x0012, 0x000f]);

            // 12. `return-void` inside a `()I` method (when present in this fixture).
            if let Some((ic, im)) = int_method {
                assert_both_reject("return_void_in_int_method", ic, im, 1, 0, &[0x000e]);
            }

            // 13. `fill-array-data` with width = 3 (outside {1, 2, 4, 8}).
            // Units:
            //   0: const/4 v0, 0        (0x0012)
            //   1: nop                  (0x0000) -> align payload at unit 6 (even)
            //   2..5: fill-array-data v0, +4  (0x0026, 0x0004, 0x0000) -> payload at unit 6
            //   5: return-void          (0x000e)
            //   6..12: payload: ident=0x0300, width=3, count=1, data=3 bytes (2 code units)
            assert_both_reject(
                "fill_array_data_bad_width",
                vc,
                vm,
                1,
                0,
                &[
                    0x0012, 0x0000, 0x0026, 0x0004, 0x0000, 0x000e, 0x0300, 0x0003, 0x0001, 0x0000,
                    0x0000, 0x0000,
                ],
            );

            // 14. `fill-array-data` sharing one payload past `units * 4` bytes.
            // 5 `fill-array-data` instructions (units 2..17) + return-void at 17 -> payload at 18
            // Payload has width=4, count=20 -> 80 bytes (40 data units + 4 header = 44 units).
            // Total units = 62 -> max_fill_bytes = 248. 5 * 80 = 400 > 248!
            let mut shared_fill = vec![0x0012u16, 0x0000];
            for i in 0..5u16 {
                let rel = (18u16 - (2 + i * 3)) as i32;
                let lo = (rel as u32 & 0xffff) as u16;
                let hi = ((rel as u32) >> 16) as u16;
                shared_fill.extend_from_slice(&[0x0026, lo, hi]);
            }
            shared_fill.push(0x000e); // unit 17: return-void
            // unit 18: fill-array-data-payload (width=4, count=20 -> 40 data units)
            shared_fill.extend_from_slice(&[0x0300, 4, 20, 0]);
            shared_fill.resize(shared_fill.len() + 40, 0);
            assert_both_reject("fill_array_data_exceeds_budget", vc, vm, 1, 0, &shared_fill);

            checked_cases += 1;
            break;
        }
        assert!(
            checked_cases > 0,
            "expected at least one fixture with types/fields/methods for malformed bytecode tests"
        );
    }
}
