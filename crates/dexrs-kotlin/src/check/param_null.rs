//! Non-null parameters and fields of members without metadata (`docs/KOTLIN.md` §5.3).
//!
//! A member the metadata does not declare (an R8 forwarder of a merged lambda body, the
//! constructor and captures of an unfolded lambda class) prints its reference types as `T?`, so
//! a body that only hands a value on to a member declared with a non-null type does not
//! type-check. Such a type prints as `T` when `null` cannot be there:
//!
//! - **a parameter every caller passes non-null**: a static method or constructor called only
//!   from this unit's code, each time with a value known to be non-null;
//! - **a parameter `null` cannot get past**: every run dereferences it (the receiver of a call
//!   or field access, an array length), or passes it to a parameter declared non-null, before
//!   anything another thread, class or caller could see: only the straight line up to and
//!   including the first call, creation, store or branch counts, no part of it under a
//!   handler, and a static or constructor call into a class with a static initialiser does not
//!   (the initialiser would run before the callee looks at its arguments). No other Kotlin unit
//!   calls the method, and every call in this unit passes a value known to be non-null, or one
//!   that can take a `!!` which throws where the callee would. Java
//!   callers are not affected: the descriptor is the same, and `null` still ends in a
//!   `NullPointerException`;
//! - **a `final` instance field** whose every store, all in this unit, stores such a value, and
//!   which every constructor stores before the object can be seen;
//!
//! - **a `final` static field** its class's static initialiser stores such a value in;
//! - **what a static method returns**, when every `return` gives such a value.
//!
//! These depend on each other (a capture field is stored from a constructor parameter, passed
//! from another capture), so they are solved together: all are assumed, and those with a store
//! or call that may give `null` are dropped until none is left to drop.
//!
//! **Overrides without metadata** (`Object`-erased bridges to a method R8 gave another name)
//! take the types of the Kotlin function they override where `null` cannot get past the start
//! of the body either, by the same rule.
//!
//! A value the metadata declares with a type parameter is not known to be non-null: its `T` has
//! no `?`, and can stand for a nullable type.
//!
//! kotlinc checks a parameter of type `T` at the entry of a non-private function, which the
//! verifier accepts as an added parameter check (`docs/VERIFY.md` §3.10).
//!
//! The answer is read from the IR, the declarations and the type tables only, never from a
//! body's AST, so it is the same in every round of `finish`, whatever tier a caller has dropped
//! to.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, HideKind, JType, KLocal, KNull, KType, MemberAst, MethodAst, MethodKind, UnitAst,
};
use dexrs_idioms::{MethodFacts, UnitFacts};
use dexrs_ir::{
    BinOp, BlockId, FieldTarget, Fuel, InstId, InvokeKind, InvokeTarget, MethodIr, Op, Terminator,
    ValueId,
};
use dexrs_model::{ClassDef, ClassId, FieldId, MethodDef, MethodId, Program};
use dexrs_types::{Nullability, UseAt, UseSite};

use super::super_null::{self, SlotNull};
use crate::km::{KmClassifier, KmFunction, KmType};
use crate::metadata::KotlinMetadata;
use crate::plan::{KotlinPlanned, MemberDeclKind, RuntimeRole};

/// The values the search for one value's origin visits at most.
const MAX_ORIGINS: usize = 64;

/// What was found non-null.
#[derive(Default)]
struct Found {
    /// Parameters, by JVM position, of each method.
    params: BTreeMap<MethodId, BTreeSet<usize>>,
    /// Instance fields.
    fields: BTreeSet<FieldId>,
    /// Static fields: only their own type. A read of one before its store, in an
    /// initialisation cycle, gives `null`, so it proves nothing about what it is passed to.
    statics: BTreeSet<FieldId>,
    /// Static methods, by what they return.
    returns: BTreeSet<MethodId>,
    /// Those of `params` whose method dereferences them before anything else.
    checked: BTreeSet<(MethodId, usize)>,
}

impl Found {
    fn param(&self, m: MethodId, i: usize) -> bool {
        self.params.get(&m).is_some_and(|s| s.contains(&i))
    }
}

/// What [`infer`] did.
#[derive(Default)]
pub(super) struct Inferred {
    /// Whether it changed any type.
    pub(super) changed: bool,
    /// The parameters it found non-null that their method dereferences before anything else: a
    /// check of the argument throws where the method would.
    pub(super) checked: BTreeSet<(MethodId, usize)>,
}

/// Gives what the rules above find non-null its type `T`.
pub(super) fn infer(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> Inferred {
    let Some(planned) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
    else {
        return Inferred::default();
    };
    let mut out = Inferred::default();
    // The second run knows the parameters of the overrides the first one typed.
    for _ in 0..2 {
        let cx = Solve::new(facts, planned, unit);
        let Some(found) = cx.solve(fuel) else {
            break;
        };
        out.changed |= apply(unit, &found);
        let mut typed = false;
        for c in &mut unit.classes {
            typed |= cx.type_overrides(c, &found, fuel);
        }
        out.changed |= typed;
        out.checked = found.checked;
        if !typed {
            break;
        }
    }
    out
}

/// Gives the members `found` names their types.
fn apply(unit: &mut UnitAst, found: &Found) -> bool {
    let mut changed = false;
    for member in unit.classes.iter_mut().flat_map(|c| &mut c.members) {
        match member {
            MemberAst::Method(m) if m.kotlin.is_none() => {
                if found.returns.contains(&m.id) && !m.kotlin_ret_non_null {
                    m.kotlin_ret_non_null = true;
                    changed = true;
                }
                for &i in found.params.get(&m.id).into_iter().flatten() {
                    changed |= mark_param(m, i);
                }
            }
            MemberAst::Field(f)
                if !f.kotlin_non_null
                    && f.access.is_final()
                    && (found.fields.contains(&f.id) || found.statics.contains(&f.id)) =>
            {
                f.kotlin_non_null = true;
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

/// Declares parameter `i` of `m` with its type `T`.
fn mark_param(m: &mut MethodAst, i: usize) -> bool {
    let Some(p) = m.params.get(i) else {
        return false;
    };
    match m.body.locals.get_mut(p.local.index()) {
        Some(d) if d.kotlin.is_none() && !d.ty.is_primitive() => {
            d.kotlin = Some(KLocal {
                ty: KType::not_null(d.ty.clone()),
                null: KNull::NotNull,
                explicit_type: true,
            });
            true
        }
        _ => false,
    }
}

/// A call or store in the unit that gives a candidate its value.
struct Gives<'p> {
    from: &'p MethodFacts,
    inst: InstId,
}

struct Solve<'c, 'p> {
    facts: &'c UnitFacts<'p>,
    planned: &'c KotlinPlanned,
    /// The unit's classes.
    classes: Vec<ClassId>,
    /// The unit's methods that print without a Kotlin declaration: a parameter prints as `T?`
    /// there whatever the metadata of a lambda class says about it.
    bare: BTreeSet<MethodId>,
    /// Their parameters already typed `T`.
    typed: BTreeSet<(MethodId, usize)>,
}

impl<'c, 'p> Solve<'c, 'p> {
    fn new(facts: &'c UnitFacts<'p>, planned: &'c KotlinPlanned, unit: &UnitAst) -> Self {
        let mut bare = BTreeSet::new();
        let mut typed = BTreeSet::new();
        let methods = unit.classes.iter().flat_map(|c| {
            // A class folded into a lambda: its parameters are the lambda's.
            let folded = c
                .hidden
                .as_ref()
                .is_some_and(|h| h.why != HideKind::Anonymous);
            c.methods().map(move |m| (folded, m))
        });
        for (folded, m) in methods {
            if m.kotlin.is_some() && !folded {
                continue;
            }
            bare.insert(m.id);
            if folded {
                continue;
            }
            for (i, p) in m.params.iter().enumerate() {
                let kotlin = m.body.local(p.local).and_then(|d| d.kotlin.as_ref());
                if kotlin.is_some_and(|k| k.null == KNull::NotNull) {
                    typed.insert((m.id, i));
                }
            }
        }
        Self {
            facts,
            planned,
            classes: unit.classes.iter().map(|c| c.id).collect(),
            bare,
            typed,
        }
    }

    fn program(&self) -> &'p Program<'p> {
        self.facts.program
    }

    /// What is non-null in the unit; `None` when the fuel ran out.
    fn solve(&self, fuel: &mut Fuel) -> Option<Found> {
        let program = self.program();
        if !program.has_xrefs()
            || program
                .xref_stats()
                .is_none_or(|s| s.skipped_definitions != 0)
        {
            return Some(Found::default());
        }
        // The methods whose parameters may print `T`, those called from this unit only, and the
        // fields.
        let mut candidates: BTreeMap<MethodId, &MethodIr> = BTreeMap::new();
        let mut found = Found::default();
        for f in self.facts.methods {
            fuel.consume(1).ok()?;
            let Some(ir) = f.ir.as_ref() else {
                continue;
            };
            if self.returns_reference(f.method) {
                found.returns.insert(f.method);
            }
            if !self.is_candidate(f.method) {
                continue;
            }
            candidates.insert(f.method, ir);
            if self.called_from_unit_only(f.method) {
                let n = self.arity(f.method);
                let refs = (0..n).filter(|&i| self.is_plain_reference(f.method, i));
                found.params.insert(f.method, refs.collect());
            }
        }
        for c in self
            .classes
            .iter()
            .filter_map(|&c| program.get_class_by_id(c))
        {
            fuel.consume(1 + c.fields.len() as u64).ok()?;
            for f in c.fields.iter().filter(|f| f.access.is_final()) {
                if f.is_static && self.is_stored_by_clinit(c, f.id) {
                    found.statics.insert(f.id);
                } else if !f.is_static && self.is_stored_early(c, f.id) {
                    found.fields.insert(f.id);
                }
            }
        }

        let mut calls: BTreeMap<MethodId, Vec<Gives<'_>>> = BTreeMap::new();
        let mut stores: BTreeMap<FieldId, Vec<Gives<'_>>> = BTreeMap::new();
        for from in self.facts.methods {
            let Some(ir) = from.ir.as_ref() else {
                continue;
            };
            fuel.consume(ir.insts.len() as u64).ok()?;
            for (i, inst) in ir.insts.iter().enumerate() {
                let Ok(i) = u32::try_from(i) else {
                    break;
                };
                let gives = Gives {
                    from,
                    inst: InstId(i),
                };
                match inst.op {
                    Op::Invoke {
                        target: InvokeTarget::Method(t),
                        ..
                    } if candidates.contains_key(&t) => calls.entry(t).or_default().push(gives),
                    Op::InstancePut { field, .. } if found.fields.contains(&field) => {
                        stores.entry(field).or_default().push(gives);
                    }
                    Op::StaticPut { field, .. } if found.statics.contains(&field) => {
                        stores.entry(field).or_default().push(gives);
                    }
                    _ => {}
                }
            }
        }

        let mut barred: BTreeSet<(MethodId, usize)> = BTreeSet::new();
        loop {
            found.checked.clear();
            loop {
                let mut grew = false;
                for (&m, &ir) in &candidates {
                    for (i, first) in self.needed(m, ir, &[], &found, fuel)? {
                        if !barred.contains(&(m, i)) {
                            if first {
                                found.checked.insert((m, i));
                            }
                            grew |= found.params.entry(m).or_default().insert(i);
                        }
                    }
                }
                if !grew {
                    break;
                }
            }
            let mut dropped = false;
            for (&m, params) in &found.params {
                let sites = calls.get(&m).map_or(&[][..], Vec::as_slice);
                for &i in params {
                    for s in sites {
                        let checkable =
                            found.checked.contains(&(m, i)) && self.can_check_arg(s, m, i);
                        if !checkable && !self.arg_is_non_null(s, i, &found, fuel)? {
                            barred.insert((m, i));
                            dropped = true;
                            break;
                        }
                    }
                }
            }
            for &(m, i) in &barred {
                if let Some(s) = found.params.get_mut(&m) {
                    s.remove(&i);
                }
                found.checked.remove(&(m, i));
            }
            let mut maybe_null: Vec<FieldId> = Vec::new();
            for &f in found.fields.iter().chain(&found.statics) {
                for s in stores.get(&f).map_or(&[][..], Vec::as_slice) {
                    if !self.stored_is_non_null(s, &found, fuel)? {
                        maybe_null.push(f);
                        break;
                    }
                }
            }
            let mut returns_null: Vec<MethodId> = Vec::new();
            for &m in &found.returns {
                let Some(f) = self.facts.method(m) else {
                    continue;
                };
                let non_null = match f.ir.as_ref() {
                    Some(ir) => self.returns_non_null(f, ir, &found, fuel)?,
                    None => false,
                };
                if !non_null {
                    returns_null.push(m);
                }
            }
            for m in returns_null {
                dropped |= found.returns.remove(&m);
            }
            for f in maybe_null {
                dropped |= found.fields.remove(&f);
                found.statics.remove(&f);
            }
            if !dropped {
                return Some(found);
            }
        }
    }

    fn def(&self, m: MethodId) -> Option<(&'p ClassDef, &'p MethodDef)> {
        let (c, i) = self.program().method_def(m)?;
        Some((c, c.methods.get(i)?))
    }

    fn arity(&self, m: MethodId) -> usize {
        let s = self.program().symbols();
        s.get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .map_or(0, |p| p.params.len())
    }

    /// Whether `m` is a static method the metadata does not declare that returns a reference,
    /// not a raw `FunctionN` (`refine_private_r8_helpers` types those).
    fn returns_reference(&self, m: MethodId) -> bool {
        let s = self.program().symbols();
        self.def(m).is_some_and(|(_, d)| d.access.is_static())
            && self.planned.program.decl_of_method(m).is_none()
            && s.get_method(m)
                .and_then(|x| s.get_proto(x.proto))
                .is_some_and(|p| {
                    s.is_reference(p.ret)
                        && !s.type_desc(p.ret).starts_with("Lkotlin/jvm/functions/")
                })
    }

    /// Whether `m` is a method no call dispatches away from (static, a constructor, private, or
    /// one that overrides nothing in a `final` class), which the metadata does not declare,
    /// called from no other Kotlin unit and named by no method handle.
    fn is_candidate(&self, m: MethodId) -> bool {
        self.def(m).is_some_and(|(c, d)| {
            let direct = d.access.is_static()
                || d.access.is_constructor()
                || d.access.is_private()
                || (c.access.is_final() && self.program().overridden_by(m).is_empty());
            direct && !d.access.is_varargs()
        }) && self.planned.program.decl_of_method(m).is_none()
            && self.program().handle_refs_to_method(m).is_empty()
            && self.program().xrefs_to_method(m).iter().all(|site| {
                self.def(site.method).is_some_and(|(cd, _)| {
                    self.facts.in_unit(cd.id)
                        || self
                            .facts
                            .plan
                            .unit_of(cd.id)
                            .is_some_and(|u| !self.planned.units.is_kotlin_unit(u))
                })
            })
    }

    /// Whether code of this unit whose IR and types are known calls `m`, and nothing else.
    fn called_from_unit_only(&self, m: MethodId) -> bool {
        let sites = self.program().xrefs_to_method(m);
        !sites.is_empty() && sites.iter().all(|s| self.is_known_code(s.method))
    }

    fn is_known_code(&self, m: MethodId) -> bool {
        self.facts
            .method(m)
            .is_some_and(|f| f.ir.is_some() && f.types.is_some())
    }

    /// Whether every store of `f` is in known code of this unit, and every constructor of its
    /// class `c` that does not call another one stores it before it uses `this` otherwise.
    fn is_stored_early(&self, c: &ClassDef, f: FieldId) -> bool {
        let program = self.program();
        let s = program.symbols();
        if !s.is_reference(s.field(f).ty)
            || !program
                .field_writes(f)
                .all(|w| self.is_known_code(w.method))
        {
            return false;
        }
        let mut ctors = c
            .methods
            .iter()
            .filter(|m| m.access.is_constructor() && !m.access.is_static())
            .peekable();
        ctors.peek().is_some()
            && ctors.all(|m| {
                self.facts
                    .method(m.id)
                    .and_then(|x| x.ir.as_ref())
                    .is_some_and(|ir| self.ctor_stores_early(c, ir, f))
            })
    }

    /// Whether the static initialiser of `c`, and nothing else, stores its static field `f`.
    fn is_stored_by_clinit(&self, c: &ClassDef, f: FieldId) -> bool {
        let s = self.program().symbols();
        let mut writes = self.program().field_writes(f).peekable();
        s.is_reference(s.field(f).ty)
            && writes.peek().is_some()
            && writes.all(|w| {
                let m = s.method(w.method);
                m.class == c.ty
                    && s.get_string(m.name) == Some("<clinit>")
                    && self.is_known_code(w.method)
            })
    }

    fn ctor_stores_early(&self, c: &ClassDef, ir: &MethodIr, f: FieldId) -> bool {
        let Some(&this) = ir.params.first() else {
            return false;
        };
        let program = self.program();
        for block in straight_line(ir) {
            for &id in &block.insts {
                let Some(inst) = ir.inst(id) else {
                    return false;
                };
                match inst.op {
                    Op::InstancePut {
                        obj, field, value, ..
                    } if obj == this && value != this => {
                        if field == f {
                            return true;
                        }
                    }
                    Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(callee),
                        args,
                        ..
                    } if ir.operands_of(args).first() == Some(&this)
                        && !ir.operands_of(args).iter().skip(1).any(|&a| a == this) =>
                    {
                        let owner = program.symbols().method(callee).class;
                        if owner == c.ty {
                            // `this(..)`: that constructor stores it.
                            return true;
                        }
                        // `Object` and kotlin's `Lambda` read no field of the object.
                        if owner != program.object_type()
                            && self.planned.program.runtime().role_of_type(owner)
                                != Some(RuntimeRole::Lambda)
                        {
                            return false;
                        }
                    }
                    _ if ir.uses_of(inst).any(|v| v == this) => return false,
                    _ => {}
                }
            }
        }
        false
    }

    /// Whether the call `s` passes a value known to be non-null as parameter `i`.
    fn arg_is_non_null(
        &self,
        s: &Gives<'_>,
        i: usize,
        found: &Found,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let Some(ir) = s.from.ir.as_ref() else {
            return Some(false);
        };
        let Some(Op::Invoke { kind, args, .. }) = ir.inst(s.inst).map(|x| &x.op) else {
            return Some(false);
        };
        let slot = i + usize::from(*kind != InvokeKind::Static);
        let Some(&v) = ir.operands_of(*args).get(slot) else {
            return Some(false);
        };
        self.is_non_null(s.from, UseAt::Inst(s.inst), slot, v, found, fuel)
    }

    /// Whether `!!` on argument `i` of the call `s` throws where `m`, which `null` cannot get
    /// past, would: `m` is static, no static initialiser runs before it, and the arguments
    /// after `i` are parameters and constants (`check/legalise.rs`, `callee_checks_arg`).
    fn can_check_arg(&self, s: &Gives<'_>, m: MethodId, i: usize) -> bool {
        let Some(ir) = s.from.ir.as_ref() else {
            return false;
        };
        let Some(Op::Invoke {
            kind: InvokeKind::Static,
            args,
            ..
        }) = ir.inst(s.inst).map(|x| &x.op)
        else {
            return false;
        };
        let plain = |v: ValueId| match ir.value(v).and_then(|x| x.def.inst()) {
            Some(d) => matches!(ir.inst(d).map(|x| &x.op), Some(Op::Const { .. })),
            None => ir.params.contains(&v),
        };
        // An accessor's call prints in the accessor's own callers.
        let accessor = self
            .def(s.from.method)
            .is_some_and(|(_, d)| d.access.is_static() && d.access.is_synthetic());
        !accessor
            && self.runs_no_initialiser(s.from.method, m)
            && ir.operands_of(*args).iter().skip(i + 1).all(|&v| plain(v))
    }

    /// Whether the store `s` stores a value known to be non-null.
    fn stored_is_non_null(&self, s: &Gives<'_>, found: &Found, fuel: &mut Fuel) -> Option<bool> {
        let Some(ir) = s.from.ir.as_ref() else {
            return Some(false);
        };
        let Some(inst) = ir.inst(s.inst) else {
            return Some(false);
        };
        let (Op::InstancePut { value, .. } | Op::StaticPut { value, .. }) = inst.op else {
            return Some(false);
        };
        let Some(slot) = ir.uses_of(inst).position(|v| v == value) else {
            return Some(false);
        };
        self.is_non_null(s.from, UseAt::Inst(s.inst), slot, value, found, fuel)
    }

    /// Whether `v`, operand `slot` of the use at `at` in `from`, is known non-null: by the type
    /// table, or because everything it can hold comes from what is in `found`.
    fn is_non_null(
        &self,
        from: &MethodFacts,
        at: UseAt,
        slot: usize,
        v: ValueId,
        found: &Found,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let (Some(ir), Some(types)) = (from.ir.as_ref(), from.types.as_ref()) else {
            return Some(false);
        };
        let Ok(slot) = u32::try_from(slot) else {
            return Some(false);
        };
        let has_this = usize::from(ir.params.len() > self.arity(from.method));
        let mut seen: BTreeSet<ValueId> = BTreeSet::new();
        let mut open = vec![(UseSite { at, slot }, v)];
        while let Some((site, v)) = open.pop() {
            fuel.consume(1).ok()?;
            // A check or test on the way to this use.
            let sites = types.nullability_sites();
            let here = sites.binary_search_by_key(&site, |&(s, _)| s);
            if here.is_ok_and(|i| {
                sites
                    .get(i)
                    .is_some_and(|&(_, n)| n == Nullability::NotNull)
            }) {
                continue;
            }
            let known = types.nullability(v) == Nullability::NotNull;
            if let Some(p) = ir.params.iter().position(|&p| p == v) {
                let Some(p) = p.checked_sub(has_this) else {
                    continue;
                };
                let m = from.method;
                let printed = found.param(m, p) || self.typed.contains(&(m, p));
                let declared = known && !self.bare.contains(&m) && !self.is_type_param(m, Some(p));
                if !printed && !declared {
                    return Some(false);
                }
                continue;
            }
            if !seen.insert(v) {
                continue;
            }
            if seen.len() > MAX_ORIGINS {
                return Some(false);
            }
            let def = ir.value(v).and_then(|x| x.def.inst());
            match def.and_then(|i| Some((i, &ir.inst(i)?.op))) {
                Some((i, Op::CheckCast { obj, .. })) => open.push((
                    UseSite {
                        at: UseAt::Inst(i),
                        slot: 0,
                    },
                    *obj,
                )),
                Some((i, Op::Phi { args, .. })) => {
                    for (slot, &a) in ir.operands_of(*args).iter().enumerate() {
                        let slot = u32::try_from(slot).unwrap_or(u32::MAX);
                        let at = UseAt::Inst(i);
                        open.push((UseSite { at, slot }, a));
                    }
                }
                Some((
                    _,
                    Op::InstanceGet { field, .. }
                    | Op::StaticGet {
                        field: FieldTarget::Field(field),
                        ..
                    },
                )) if found.fields.contains(field)
                    || (known && !self.is_type_param_field(*field)) => {}
                Some((
                    _,
                    Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    },
                )) if found.returns.contains(m) || (known && !self.is_type_param(*m, None)) => {}
                Some((_, Op::InstanceGet { .. } | Op::StaticGet { .. } | Op::Invoke { .. })) => {
                    return Some(false);
                }
                _ if known => {}
                _ => return Some(false),
            }
        }
        Some(true)
    }

    /// The parameters of `m` that `null` in would throw for at the start of its code, each with
    /// whether a dereference of it comes before anything else.
    ///
    /// `declared` gives, for an override, the types its parameters print with: a cast of a
    /// parameter to that type is the one kotlinc's bridge makes before it calls the function.
    fn needed(
        &self,
        m: MethodId,
        ir: &MethodIr,
        declared: &[Option<JType>],
        found: &Found,
        fuel: &mut Fuel,
    ) -> Option<Vec<(usize, bool)>> {
        let program = self.program();
        let symbols = program.symbols();
        let has_this = usize::from(ir.params.len() > self.arity(m));
        let mut needs = Needs {
            ir,
            has_this,
            out: Vec::new(),
            first: true,
            casts: BTreeMap::new(),
            can_throw: BTreeSet::new(),
        };
        for block in straight_line(ir) {
            for &id in &block.insts {
                fuel.consume(1).ok()?;
                let Some(inst) = ir.insts.get(id.index()) else {
                    return Some(self.plain(m, needs));
                };
                match inst.op {
                    Op::Const { .. } => {}
                    Op::Unary { .. } | Op::Compare { .. } | Op::InstanceOf { .. } => {
                        needs.first = false;
                    }
                    Op::Binary { op, .. } if !matches!(op, BinOp::Div | BinOp::Rem) => {
                        needs.first = false;
                    }
                    Op::CheckCast { dst, obj, ty } => {
                        let Some(i) = needs.param(obj) else {
                            return Some(self.plain(m, needs));
                        };
                        needs.first = false;
                        needs.casts.insert(dst, i);
                        let to_declared = declared
                            .get(i)
                            .and_then(Option::as_ref)
                            .is_some_and(|t| t.class_id() == Some(ty));
                        if !to_declared {
                            needs.can_throw.insert(i);
                        }
                    }
                    Op::InstanceGet { obj, .. } => needs.deref(obj),
                    // A static of the running class (its companion, itself as an object) is read
                    // without an initialiser running.
                    Op::StaticGet {
                        field: FieldTarget::Field(f),
                        ..
                    } if symbols.field(f).class == symbols.method(m).class => needs.first = false,
                    Op::ArrayLength { array, .. } => needs.deref(array),
                    Op::InstancePut { obj, .. } => {
                        needs.deref(obj);
                        return Some(self.plain(m, needs));
                    }
                    Op::Invoke {
                        kind,
                        target: InvokeTarget::Method(callee),
                        args,
                        ..
                    } => {
                        let args = ir.operands_of(args);
                        if matches!(
                            self.planned.program.runtime().role_of_method(callee),
                            Some(
                                RuntimeRole::CheckNotNullParameter
                                    | RuntimeRole::CheckParameterIsNotNull
                            )
                        ) {
                            // Throws for `null`, else does nothing.
                            for &a in args {
                                needs.deref(a);
                            }
                            continue;
                        }
                        let instance = usize::from(kind != InvokeKind::Static);
                        let ctor =
                            symbols.get_string(symbols.method(callee).name) == Some("<init>");
                        if instance == 1 && !ctor {
                            if let Some(&recv) = args.first() {
                                needs.deref(recv);
                            }
                        }
                        if (instance == 1 && !ctor) || self.runs_no_initialiser(m, callee) {
                            let decl = self.facts.sigs.kotlin_method(callee);
                            for (i, &a) in args.iter().enumerate().skip(instance) {
                                let non_null =
                                    decl.and_then(|d| d.params.get(i)).is_some_and(|s| {
                                        s.nullability == Nullability::NotNull && !s.flexible
                                    });
                                let at = i - instance;
                                if found.param(callee, at)
                                    || (non_null && !self.is_type_param(callee, Some(at)))
                                {
                                    needs.pass(a);
                                }
                            }
                        }
                        return Some(self.plain(m, needs));
                    }
                    _ => return Some(self.plain(m, needs)),
                }
            }
        }
        Some(self.plain(m, needs))
    }

    /// Whether the metadata declares JVM parameter `at` of `m`, or without `at` what it returns,
    /// with a type parameter: its slot has no `?`, and the type it stands for can be nullable.
    fn is_type_param(&self, m: MethodId, at: Option<usize>) -> bool {
        let kp = &self.planned.program;
        let is_param = |t: &KmType| {
            matches!(t.classifier, KmClassifier::TypeParameter(_))
                && !t.flags.is_definitely_non_null()
        };
        let of_function = |f: &KmFunction| match at {
            None => is_param(&f.return_type),
            Some(i) => f
                .context_parameters
                .iter()
                .map(|p| &p.type_)
                .chain(&f.receiver_parameter_type)
                .chain(f.value_parameters.iter().map(|p| &p.type_))
                .nth(i)
                .is_some_and(is_param),
        };
        let Some(decl) = kp.decl_of_method(m) else {
            let library = kp.library();
            return library
                .method(m)
                .is_some_and(|d| library.function(d).is_none_or(of_function));
        };
        match decl.kind {
            MemberDeclKind::Function(_) => kp.index().function(decl).is_some_and(of_function),
            MemberDeclKind::Constructor(c) => match kp.metadata(decl.class).map(|x| &x.metadata) {
                Some(KotlinMetadata::Class(k)) => k.constructors.get(c as usize).is_some_and(|k| {
                    // An enum's or inner class's synthetic parameters come first.
                    let shift = self.arity(m).saturating_sub(k.value_parameters.len());
                    at.and_then(|i| k.value_parameters.get(i.checked_sub(shift)?))
                        .is_some_and(|p| is_param(&p.type_))
                }),
                _ => false,
            },
            _ => kp
                .index()
                .property(decl)
                .is_some_and(|p| is_param(&p.return_type)),
        }
    }

    /// Whether field `f` backs a property whose type is a type parameter.
    fn is_type_param_field(&self, f: FieldId) -> bool {
        let kp = &self.planned.program;
        kp.decl_of_field(f)
            .and_then(|d| kp.index().property(d))
            .is_some_and(|p| matches!(p.return_type.classifier, KmClassifier::TypeParameter(_)))
    }

    /// What `needs` found, for the parameters this pass types.
    fn plain(&self, m: MethodId, needs: Needs<'_>) -> Vec<(usize, bool)> {
        let mut out = needs.out;
        out.retain(|&(i, _)| self.is_plain_reference(m, i));
        out
    }

    /// Whether parameter `i` of `m` is a reference this pass types: not a raw `FunctionN`,
    /// whose type `refine_private_r8_helpers` works out from the callers.
    fn is_plain_reference(&self, m: MethodId, i: usize) -> bool {
        let s = self.program().symbols();
        s.get_method(m)
            .and_then(|x| s.get_proto(x.proto))
            .and_then(|p| p.params.get(i).copied())
            .is_some_and(|t| {
                s.is_reference(t) && !s.type_desc(t).starts_with("Lkotlin/jvm/functions/")
            })
    }

    /// Whether calling static method or constructor `callee` from `m` runs no static initialiser
    /// first: its class is the one running, or no class the call initialises has one.
    fn runs_no_initialiser(&self, m: MethodId, callee: MethodId) -> bool {
        let s = self.program().symbols();
        let owner = s.method(callee).class;
        owner == s.method(m).class
            || crate::pass::objects::class_and_supers_have_no_clinit(self.program(), owner, false)
    }

    /// Declares the overrides of `c` that have no metadata with the types of the Kotlin function
    /// they override. Whether it declared any.
    fn type_overrides(&self, c: &mut ClassAst, found: &Found, fuel: &mut Fuel) -> bool {
        let supers = super_null::supertypes(c);
        let mut changed = false;
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.kotlin.is_some()
                || m.hidden.is_some()
                || m.kind != MethodKind::Instance
                || m.access.is_private()
                || m.access.is_varargs()
                || m.has_no_body()
                || !m.type_params.is_empty()
            {
                continue;
            }
            let Some(slots) = super_null::overridden(self.facts, self.planned, &supers, m.id, fuel)
            else {
                continue;
            };
            changed |= self.type_override(m, &slots, found, fuel).unwrap_or(false);
        }
        changed
    }

    /// Gives override `m`, whose overridden function has the slots `slots`, their types; `None`
    /// when a parameter would get a check that throws where the original does not, or a type is
    /// not known.
    fn type_override(
        &self,
        m: &mut MethodAst,
        slots: &super_null::Slots,
        found: &Found,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let facts = self.facts.method(m.id)?;
        let ir = facts.ir.as_ref()?;
        if slots.params.len() != m.params.len() {
            return None;
        }
        let types: Vec<Option<JType>> = m
            .params
            .iter()
            .map(|p| m.body.local(p.local).map(|d| d.ty.clone()))
            .collect();
        let needed: Vec<usize> = self
            .needed(m.id, ir, &types, found, fuel)?
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        // A box is a primitive in Kotlin, for which kotlinc writes another method.
        let boxes = super::kty::Known::of(self.program());
        let is_box = |t: &JType| t.class_id().is_some_and(|t| boxes.unboxed(t).is_some());
        let mut non_null: Vec<usize> = Vec::new();
        for (i, (ty, slot)) in types.iter().zip(&slots.params).enumerate() {
            let ty = ty.as_ref()?;
            match slot {
                _ if ty.is_primitive() => {}
                SlotNull::NotNull if is_box(ty) => return None,
                SlotNull::Unknown if is_box(ty) => {}
                // A parameter of a type parameter's type has no check.
                SlotNull::NotNull if matches!(ty, JType::TypeVar { .. }) || needed.contains(&i) => {
                    non_null.push(i);
                }
                // A platform type takes either.
                SlotNull::Unknown if needed.contains(&i) => non_null.push(i),
                SlotNull::Nullable | SlotNull::Unknown => {}
                SlotNull::NotNull => return None,
            }
        }
        let mut changed = false;
        for i in non_null {
            changed |= mark_param(m, i);
        }
        if !m.kotlin_ret_non_null
            && !m.ret.is_void()
            && !m.ret.is_primitive()
            && slots.ret != SlotNull::Nullable
            && self.returns_non_null(facts, ir, found, fuel)?
        {
            m.kotlin_ret_non_null = true;
            changed = true;
        }
        Some(changed)
    }

    /// Whether every `return` of the method gives a value known to be non-null.
    fn returns_non_null(
        &self,
        facts: &MethodFacts,
        ir: &MethodIr,
        found: &Found,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        for (b, block) in ir.blocks.iter().enumerate() {
            let (Terminator::Return(Some(v)), Ok(b)) = (&block.term, u32::try_from(b)) else {
                continue;
            };
            if !self.is_non_null(facts, UseAt::Term(BlockId(b)), 0, *v, found, fuel)? {
                return Some(false);
            }
        }
        Some(true)
    }
}

/// The state of [`Solve::needed`].
struct Needs<'i> {
    ir: &'i MethodIr,
    /// 1 when the IR's first parameter is `this`.
    has_this: usize,
    out: Vec<(usize, bool)>,
    /// Whether only constants came before.
    first: bool,
    /// The parameter each cast result is.
    casts: BTreeMap<ValueId, usize>,
    /// The parameters whose casts can throw.
    can_throw: BTreeSet<usize>,
}

impl Needs<'_> {
    /// The parameter `v` is, itself or cast.
    fn param(&self, v: ValueId) -> Option<usize> {
        self.ir
            .params
            .iter()
            .position(|&p| p == v)
            .and_then(|p| p.checked_sub(self.has_this))
            .or_else(|| self.casts.get(&v).copied())
    }

    /// `v` is dereferenced.
    fn deref(&mut self, v: ValueId) {
        self.note(v, self.first);
        self.first = false;
    }

    /// `v` is passed to a parameter that is not nullable.
    fn pass(&mut self, v: ValueId) {
        self.note(v, false);
        self.first = false;
    }

    fn note(&mut self, v: ValueId, first: bool) {
        if let Some(i) = self.param(v) {
            // `null` passes the parameter's own cast; another one's could throw first.
            if self.can_throw.iter().all(|&c| c == i) {
                self.out.push((i, first));
            }
        }
    }
}

/// The blocks every run of `ir` goes through first, in order, up to the first branch, and none
/// from the first under a handler on: it could turn the exception into something else.
fn straight_line(ir: &MethodIr) -> impl Iterator<Item = &dexrs_ir::Block> {
    let mut visited = BTreeSet::new();
    let mut next = Some(ir.entry);
    std::iter::from_fn(move || {
        let cur = next.take()?;
        if !visited.insert(cur) {
            return None;
        }
        let block = ir.blocks.get(cur.index())?;
        if !block.catches.is_empty() {
            return None;
        }
        if let Terminator::Goto(to) = block.term {
            next = Some(to);
        }
        Some(block)
    })
}
