//! The reference plane: the class, array, generic or type-variable type of every
//! reference value, computed forward from its definition; generic substitution through
//! receivers and inferred method type parameters (`docs/TYPES.md` §3.2); erasure casts;
//! and the casts a use whose declared type a value does not meet needs (repair 2).
//!
//! Every walk up a hierarchy, substitution and scan of a value's uses is charged to the
//! inference's work units, so the plane's work stays proportional to the fuel it takes.

use std::collections::VecDeque;

use dexrs_ir::{
    ConstValue, Def, EdgeKind, ExternId, FieldTarget, InstId, InvokeKind, InvokeTarget, Op,
    TypeHint, ValueId,
};
use dexrs_model::{Prim, Subtype, TypeId};

use super::{Cx, RefBound};
use crate::lattice::{Candidates, Type, TypeArg, TypeVar, TypeVarOwner, Variance};
use crate::sigs::{ExternGeneric, Growth, SUBST_WORK, WALK_WORK};
use crate::table::{Conversion, ErasureCast, Marks, Repair, RepairKind, TypeTable, UseAt, UseSite};

/// How many times one value is re-evaluated at most.
const MAX_EVALS: u8 = 16;
/// How deep a unification of generic types goes.
const MAX_UNIFY_DEPTH: u32 = 16;
/// How deep the least upper bound of type arguments goes; deeper arguments become `?`.
const MAX_LUB_DEPTH: u32 = 8;
/// How deeply an inferred type may nest; a deeper one (a chain of generic calls each
/// wrapping the last result) is replaced by its erasure, so no type grows without bound.
const MAX_INFERRED_DEPTH: usize = 32;

/// The reference plane's state.
pub(super) struct RefPlane {
    ty: Vec<Option<Type>>,
    widened: Vec<bool>,
    is_ref: Vec<bool>,
}

impl RefPlane {
    pub(super) fn new(nv: usize) -> Self {
        Self {
            ty: vec![None; nv],
            widened: vec![false; nv],
            is_ref: vec![false; nv],
        }
    }

    /// The component type of array value `array`, when its type is known.
    pub(super) fn element(&self, array: ValueId) -> Option<&Type> {
        self.ty.get(array.index())?.as_ref()?.component()
    }

    pub(super) fn get(&self, v: ValueId) -> Option<&Type> {
        self.ty.get(v.index())?.as_ref()
    }

    pub(super) fn widened(&self, v: ValueId) -> bool {
        self.widened.get(v.index()).copied().unwrap_or(false)
    }

    /// The final type of a reference value: its computed type, or `java.lang.Object`
    /// (marked widened) when nothing gave it a class.
    pub(super) fn final_type(&self, v: ValueId, object: TypeId) -> Type {
        self.get(v).cloned().unwrap_or_else(|| Type::class(object))
    }

    fn set(&mut self, v: ValueId, t: Option<(Type, bool)>) -> bool {
        let (new, w) = match t {
            Some((t, w)) => (Some(t), w),
            None => (None, false),
        };
        let changed =
            self.ty.get(v.index()) != Some(&new) || self.widened.get(v.index()).copied() != Some(w);
        if let Some(slot) = self.ty.get_mut(v.index()) {
            *slot = new;
        }
        if let Some(slot) = self.widened.get_mut(v.index()) {
            *slot = w;
        }
        changed
    }
}

/// How a receiver sees the generic class that declares a member.
enum View {
    /// The declaring class has no type parameters: the member's type as declared.
    Plain,
    /// The receiver is raw there: the member's type is its erasure (JLS §4.8).
    Raw,
    /// The receiver gives these arguments.
    Args(Box<[TypeArg]>),
}

/// What a method type parameter of a call is bound to by the arguments.
#[derive(Clone, Debug, PartialEq)]
enum Bind {
    /// Nothing binds it.
    Free,
    /// The arguments bind it to this type (the join of what each gives).
    To(Type),
    /// The arguments give types whose join is not representable.
    Mixed,
}

impl Bind {
    fn ty(&self) -> Option<&Type> {
        match self {
            Self::To(t) => Some(t),
            Self::Free | Self::Mixed => None,
        }
    }
}

/// The values whose reference type is computed from each value's, as compressed rows.
struct Dependents {
    start: Vec<u32>,
    list: Vec<ValueId>,
}

impl Dependents {
    fn of(&self, v: ValueId) -> &[ValueId] {
        match (self.start.get(v.index()), self.start.get(v.index() + 1)) {
            (Some(&s), Some(&e)) => self.list.get(s as usize..e as usize).unwrap_or(&[]),
            _ => &[],
        }
    }
}

impl Cx<'_, '_> {
    /// Whether `v` is a reference value by its hint or its declaration.
    fn ref_category(&self, v: ValueId) -> bool {
        match self.hint(v) {
            TypeHint::Ref | TypeHint::Null => true,
            TypeHint::Exact(t) => self.symbols.is_reference(t),
            _ => false,
        }
    }

    // ---- charged type construction ----

    /// [`UnitSignatures::as_super`](crate::UnitSignatures::as_super), its walk charged.
    fn as_super(&self, t: &Type, target: TypeId) -> Option<Box<[TypeArg]>> {
        if self.work_exhausted.get() {
            return None;
        }
        let mut g = Growth::new(WALK_WORK);
        let r = self.sigs.as_super_in(t, target, &mut g);
        self.charge(g.used());
        r
    }

    /// [`UnitSignatures::substitute`](crate::UnitSignatures::substitute), charged.
    fn subst(&self, t: &Type, map: &mut dyn FnMut(TypeVar) -> Option<TypeArg>) -> Option<Type> {
        if self.work_exhausted.get() {
            return None;
        }
        let mut g = Growth::new(SUBST_WORK);
        let r = self.sigs.substitute_in(t, map, &mut g);
        self.charge(g.used());
        r
    }

    /// [`UnitSignatures::substitute_class_args`](crate::UnitSignatures::substitute_class_args),
    /// charged.
    fn subst_class(&self, t: &Type, owner: TypeVarOwner, args: &[TypeArg]) -> Option<Type> {
        if self.work_exhausted.get() {
            return None;
        }
        let mut g = Growth::new(SUBST_WORK);
        let r = self.sigs.substitute_class_args_in(t, owner, args, &mut g);
        self.charge(g.used());
        r
    }

    /// How a receiver of type `recv` sees `declaring`; `None` while the receiver's type
    /// is unknown and `declaring` is generic.
    fn view(&self, recv: Option<&Type>, declaring: TypeId) -> Option<View> {
        if self
            .sigs
            .class(declaring)
            .is_none_or(|c| c.type_params.is_empty())
        {
            return Some(View::Plain);
        }
        Some(match self.as_super(recv?, declaring) {
            Some(args) => View::Args(args),
            None => View::Raw,
        })
    }

    /// The values whose reference type is computed from `v`'s: the readers of each
    /// value, each listed once, in instruction order.
    fn ref_dependents(&self) -> Dependents {
        let ir = self.ir;
        let mut pairs: Vec<(ValueId, ValueId)> = Vec::new();
        let mut reads: Vec<ValueId> = Vec::new();
        for inst in &ir.insts {
            let Some(dst) = inst.op.dst() else { continue };
            if !self.refs.is_ref.get(dst.index()).copied().unwrap_or(false) {
                continue;
            }
            reads.clear();
            match inst.op {
                Op::Phi { .. } | Op::Invoke { .. } => reads.extend(ir.uses_of(inst)),
                Op::ArrayGet { array, .. } => reads.push(array),
                Op::InstanceGet { obj, .. } | Op::CheckCast { obj, .. } => reads.push(obj),
                _ => {}
            }
            pairs.extend(reads.iter().map(|&r| (r, dst)));
            // An allocation's type arguments come from the arguments of its constructor
            // and from the receivers of the calls and field stores that take it
            // (`allocation_type`): one pair per argument of a call on it, one per call or
            // store that takes it, so the pairs stay linear in the operands.
            if let Op::NewInstance { .. } = inst.op {
                for &(site, _) in self.uses(dst) {
                    let UseAt::Inst(i) = site.at else { continue };
                    let Some(user) = ir.inst(i) else { continue };
                    match user.op {
                        Op::Invoke { kind, .. } if site.slot == 0 => {
                            if kind == InvokeKind::Direct {
                                pairs.extend(ir.uses_of(user).skip(1).map(|r| (r, dst)));
                            }
                        }
                        Op::Invoke { kind, .. }
                            if !matches!(kind, InvokeKind::Static | InvokeKind::Custom) =>
                        {
                            pairs.extend(ir.uses_of(user).take(1).map(|r| (r, dst)));
                        }
                        Op::InstancePut { obj, .. } if site.slot == 1 => pairs.push((obj, dst)),
                        _ => {}
                    }
                }
            }
        }
        self.charge_len(pairs.len());
        // Sorted by reader, then by the reader's dependents in value order: each pair once.
        pairs.sort_unstable();
        pairs.dedup();
        let mut start = vec![0u32; self.nv + 1];
        let mut list = Vec::with_capacity(pairs.len());
        for &(r, d) in &pairs {
            if r.index() >= self.nv {
                continue;
            }
            if let Some(c) = start.get_mut(r.index() + 1) {
                *c += 1;
            }
            list.push(d);
        }
        for k in 1..start.len() {
            let prev = start.get(k - 1).copied().unwrap_or(0);
            if let Some(c) = start.get_mut(k) {
                *c += prev;
            }
        }
        Dependents { start, list }
    }

    /// Solves the reference plane to a fixpoint.
    pub(super) fn solve_refs(&mut self) {
        for v in 0..self.nv {
            let value = ValueId(v as u32);
            let r = self.ref_category(value);
            if let Some(slot) = self.refs.is_ref.get_mut(v) {
                *slot = r;
            }
        }
        let deps = self.ref_dependents();
        let order: Vec<ValueId> = self
            .value_order()
            .into_iter()
            .filter(|v| self.refs.is_ref.get(v.index()).copied().unwrap_or(false))
            .collect();
        let mut evals = vec![0u8; self.nv];
        let mut queued = vec![false; self.nv];
        let mut queue: VecDeque<ValueId> = VecDeque::new();
        let push = |q: &mut VecDeque<ValueId>, queued: &mut Vec<bool>, v: ValueId| {
            if let Some(f) = queued.get_mut(v.index()) {
                if !*f {
                    *f = true;
                    q.push_back(v);
                }
            }
        };
        for &v in &order {
            push(&mut queue, &mut queued, v);
        }
        for pass in 0..2 {
            while let Some(v) = queue.pop_front() {
                if let Some(f) = queued.get_mut(v.index()) {
                    *f = false;
                }
                if !self.charge(1) {
                    return;
                }
                let Some(n) = evals.get_mut(v.index()) else {
                    continue;
                };
                if *n >= MAX_EVALS {
                    continue;
                }
                *n += 1;
                let t = self.eval_ref(v).map(|t| self.within_depth(t));
                if self.work_exhausted.get() {
                    return;
                }
                if self.refs.set(v, t) {
                    let ds = deps.of(v);
                    self.charge_len(ds.len());
                    for &d in ds {
                        push(&mut queue, &mut queued, d);
                    }
                }
            }
            if pass == 1 {
                break;
            }
            // Values no definition gave a class take what their uses require.
            for &v in &order {
                if self.refs.get(v).is_some() {
                    continue;
                }
                if let Some(t) = self.use_bound_type(v) {
                    self.refs.set(v, Some((t, false)));
                    for &d in deps.of(v) {
                        push(&mut queue, &mut queued, d);
                    }
                }
                if self.work_exhausted.get() {
                    return;
                }
            }
        }
        // What is still unknown is java.lang.Object, widened.
        for &v in &order {
            if self.refs.get(v).is_none() {
                self.refs.set(v, Some((Type::class(self.object), true)));
            }
        }
    }

    /// An inferred type nesting deeper than [`MAX_INFERRED_DEPTH`] is replaced by its
    /// erasure, and one whose erasure still does (an array of that many dimensions) by
    /// `java.lang.Object`, widened.
    fn within_depth(&self, (t, w): (Type, bool)) -> (Type, bool) {
        if !t.deeper_than(MAX_INFERRED_DEPTH) {
            return (t, w);
        }
        let e = self.sigs.erasure(self.program, &t);
        // An erasure with at most the 255 dimensions a descriptor allows is a type the
        // bytecode itself names (`new T[][]..[]`) and stays.
        if e.deeper_than(256) {
            (Type::class(self.object), true)
        } else {
            (e, w)
        }
    }

    /// The most specific erased type the uses of `v` require: the first bound that is a
    /// subtype of every other, or the first one.
    fn use_bound_type(&self, v: ValueId) -> Option<Type> {
        let bounds: Vec<Type> = self
            .ref_uses_of(v)
            .filter_map(|u| self.static_bound(&u.bound))
            .filter(|t| t.class_id() != Some(self.object))
            .collect();
        let first = bounds.first()?.clone();
        // A quadratic choice over the bounds, charged as such.
        if !self.charge_len(bounds.len().saturating_mul(bounds.len())) {
            return Some(first);
        }
        Some(
            bounds
                .iter()
                .find(|b| {
                    bounds
                        .iter()
                        .all(|o| self.erased_subtype(b, o) == Subtype::Yes)
                })
                .cloned()
                .unwrap_or(first),
        )
    }

    /// The erased bound of a use, without generic substitution.
    fn static_bound(&self, b: &RefBound) -> Option<Type> {
        match b {
            RefBound::Any => None,
            RefBound::Fixed(t) | RefBound::Array(t) => Some(self.sigs.erasure(self.program, t)),
            RefBound::Param { method, index, .. } => {
                let sym = self.symbols.get_method(*method)?;
                let p = *self.symbols.get_proto(sym.proto)?.params.get(*index)?;
                Type::of_descriptor(self.symbols, p).filter(Type::is_reference)
            }
            RefBound::ExternParam { ext, index, .. } => {
                let e = self.ir.extern_method(*ext)?;
                let (params, _) = e.descriptor_parts()?;
                Type::of_descriptor_text(self.symbols, params.get(*index)?)
                    .filter(Type::is_reference)
            }
            RefBound::Field { field, .. } => {
                let f = self.symbols.get_field(*field)?;
                Type::of_descriptor(self.symbols, f.ty).filter(Type::is_reference)
            }
            RefBound::Element(a) => self
                .refs
                .element(*a)
                .map(|t| self.sigs.erasure(self.program, t))
                .filter(Type::is_reference),
        }
    }

    /// The type of reference value `v` from its definition, reconciled with its hint
    /// and its declared local.
    fn eval_ref(&self, v: ValueId) -> Option<(Type, bool)> {
        let hint_ty = match self.hint(v) {
            TypeHint::Exact(t) => Type::of_descriptor(self.symbols, t).filter(Type::is_reference),
            TypeHint::Null => Some(Type::Null),
            _ => None,
        };
        let def = self.ir.value(v)?.def;
        let base: Option<(Type, bool)> = match def {
            Def::Param(k) => self
                .decl
                .params
                .get(usize::from(k))
                .filter(|t| t.is_reference())
                .map(|t| (self.bounded(t), false)),
            Def::Exception(i) => {
                if hint_ty.is_some() {
                    None
                } else {
                    self.caught_type(i)
                }
            }
            Def::Phi(i) => self.phi_type(i, v),
            Def::Inst(i) => self.inst_ref_type(i),
        };
        let base = match (base, hint_ty) {
            (Some((t, w)), Some(h)) if !matches!(h, Type::Null) => {
                if t == h || self.erased_subtype(&t, &h) == Subtype::Yes {
                    Some((t, w))
                } else {
                    Some((h, false))
                }
            }
            (None, h) => h.map(|h| (h, false)),
            (b, _) => b,
        };
        self.with_declared(v, base)
    }

    /// Applies the declared type of the local that owns `v`: it wins unless it
    /// provably conflicts with what the definition gives, or is a stale parameter range's
    /// and the definition gives a proper subtype of it ([`Cx::own_type_wins`]).
    fn with_declared(&self, v: ValueId, base: Option<(Type, bool)>) -> Option<(Type, bool)> {
        let Some(d) = self.declared(v).filter(|d| d.is_reference()) else {
            return base;
        };
        if let Some((t, _)) = &base {
            if self.own_type_wins(v, t, d) {
                return base;
            }
        }
        // `this` is its class with its own type variables, whatever a local without a
        // signature (kotlinc writes none) declares: a raw `this` would erase every
        // member read through it (JLS §4.8).
        if self.ir.params.first() == Some(&v) && self.has_this() {
            if let Some((t, _)) = &base {
                if t.is_generic() && self.sigs.erasure(self.program, t) == *d {
                    return base;
                }
            }
        }
        match base {
            None => Some((d.clone(), false)),
            Some((t, w)) if w || t.is_hole() || matches!(t, Type::Null) => Some((d.clone(), false)),
            Some((t, w)) => {
                if self.erased_subtype(&t, d) == Subtype::No {
                    Some((t, w))
                } else {
                    Some((d.clone(), false))
                }
            }
        }
    }

    /// The join of the catch types through which a handler block is entered.
    fn caught_type(&self, handler: InstId) -> Option<(Type, bool)> {
        let block = self.ir.block(self.ir.inst(handler)?.block)?;
        if !self.charge_len(block.preds.len()) {
            return None;
        }
        let mut acc: Option<(Type, bool)> = None;
        for pred in &block.preds {
            if let EdgeKind::Catch(ty) = pred.edge {
                let caught = Type::class(ty.unwrap_or_else(|| self.program.throwable_type()));
                acc = Some(match acc {
                    None => (caught, false),
                    Some((joined, widened)) => {
                        let (bound, wider) = self.lub(&joined, &caught);
                        (bound, widened || wider)
                    }
                });
            }
        }
        acc
    }

    /// The type of a phi: the join of its operands, refined to an interface every
    /// operand implements when a use requires it and the join does not reach it.
    fn phi_type(&self, phi: InstId, v: ValueId) -> Option<(Type, bool)> {
        const MAX_PHI_CHAIN: usize = 8;
        let Some(Op::Phi { args, .. }) = self.ir.inst(phi).map(|x| x.op) else {
            return None;
        };
        let operands_of = self.ir.operands_of(args);
        if !self.charge_len(operands_of.len()) {
            return None;
        }
        let mut acc: Option<(Type, bool)> = None;
        let mut operands = Vec::new();
        for &arg in operands_of {
            let ty = match self.const_of(arg) {
                Some(ConstValue::I32(_) | ConstValue::I64(_)) => Some(Type::Null),
                Some(_) | None => self.refs.get(arg).cloned(),
            };
            let Some(ty) = ty else { continue };
            let arg_widened = self.refs.widened(arg);
            operands.push(ty.clone());
            acc = Some(match acc {
                None => (ty, arg_widened),
                Some((joined, widened)) => {
                    let (bound, wider) = self.lub(&joined, &ty);
                    (bound, widened || arg_widened || wider)
                }
            });
        }
        let (joined, widened) = acc?;
        // A use the join does not meet (directly, or through a short chain of phis) that
        // every operand meets: the phi takes that type (e.g. a common interface like
        // `java.lang.reflect.Type` across `GenericArrayType` and `ParameterizedType`).
        let mut queue: Vec<ValueId> = Vec::with_capacity(MAX_PHI_CHAIN);
        queue.push(v);
        let mut qi = 0usize;
        while let Some(&cur) = queue.get(qi) {
            qi += 1;
            for u in self.ref_uses_of(cur) {
                let Some(b) = self.static_bound(&u.bound) else {
                    continue;
                };
                if self.erased_subtype(&joined, &b) == Subtype::Yes {
                    continue;
                }
                if !self.charge_len(operands.len()) {
                    return Some((joined, widened));
                }
                let all = operands
                    .iter()
                    .all(|o| matches!(o, Type::Null) || self.erased_subtype(o, &b) == Subtype::Yes);
                if all {
                    return Some((b, false));
                }
            }
            if queue.len() < MAX_PHI_CHAIN {
                for &(site, _) in self.uses(cur) {
                    let UseAt::Inst(inst_id) = site.at else {
                        continue;
                    };
                    if let Some(Op::Phi { dst, .. }) = self.ir.inst(inst_id).map(|x| x.op) {
                        if !queue.contains(&dst) && queue.len() < MAX_PHI_CHAIN {
                            queue.push(dst);
                        }
                    }
                }
            }
        }
        Some((joined, widened))
    }

    /// The least upper bound of two reference types, and whether it widened. Two
    /// parameterizations of one generic class meet in their least containing arguments
    /// (JLS §4.10.4): an argument both give stays, others become `? extends` their join,
    /// or `?`.
    pub(super) fn lub(&self, a: &Type, b: &Type) -> (Type, bool) {
        self.lub_at(a, b, 0)
    }

    #[allow(
        clippy::many_single_char_names,
        reason = "the operands and their parts read as in the lattice's definition"
    )]
    fn lub_at(&self, a: &Type, b: &Type, depth: u32) -> (Type, bool) {
        if a == b {
            return (a.clone(), false);
        }
        // Common array dimensions are peeled without recursion.
        let (mut a, mut b, mut dims) = (a, b, 0usize);
        while let (Type::Array(x), Type::Array(y)) = (a, b) {
            if !(x.is_reference() && y.is_reference()) {
                return (wrap_arrays(Type::class(self.object), dims), false);
            }
            a = x;
            b = y;
            dims += 1;
        }
        let (t, w) = match (a, b) {
            _ if a == b => (a.clone(), false),
            (Type::Null | Type::Hole(_), x) | (x, Type::Null | Type::Hole(_)) => (x.clone(), false),
            (Type::Class { ty: x, .. }, Type::Class { ty: y, .. }) => {
                let l = self.program.lub(*x, *y);
                let args = self.lub_args(a, b, l.ty, depth);
                (Type::Class { ty: l.ty, args }, l.widened)
            }
            (Type::Array(_), Type::Class { ty, .. }) | (Type::Class { ty, .. }, Type::Array(_)) => {
                let d = self.symbols.type_desc(*ty);
                if matches!(d, "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;") {
                    (Type::class(*ty), false)
                } else {
                    (Type::class(self.object), false)
                }
            }
            (Type::TypeVar(_), _) | (_, Type::TypeVar(_)) => {
                let ea = self.sigs.erasure(self.program, a);
                let eb = self.sigs.erasure(self.program, b);
                if ea == *a && eb == *b {
                    (Type::class(self.object), false)
                } else {
                    self.lub_at(&ea, &eb, depth.saturating_add(1))
                }
            }
            _ => (Type::class(self.object), true),
        };
        (wrap_arrays(t, dims), w)
    }

    /// The arguments of the join of class types `a` and `b` at their common supertype
    /// `target`: none (raw) unless both see it parameterized.
    fn lub_args(&self, a: &Type, b: &Type, target: TypeId, depth: u32) -> Box<[TypeArg]> {
        if self
            .sigs
            .class(target)
            .is_none_or(|c| c.type_params.is_empty())
        {
            return Box::default();
        }
        let (Some(p), Some(q)) = (self.as_super(a, target), self.as_super(b, target)) else {
            return Box::default();
        };
        if p == q {
            return p;
        }
        if p.len() != q.len() {
            return Box::default();
        }
        p.iter()
            .zip(q.iter())
            .map(|(u, v)| self.lcta(u, v, depth))
            .collect()
    }

    /// The least type argument containing `u` and `v`.
    fn lcta(&self, left: &TypeArg, right: &TypeArg, depth: u32) -> TypeArg {
        if left == right {
            return left.clone();
        }
        if arg_has_hole(left) || arg_has_hole(right) {
            // What a hole holds is unknown: the argument stays unknown and prints raw.
            return TypeArg::Type(Type::Hole(Candidates::REF));
        }
        let upper = |arg: &TypeArg| match arg {
            TypeArg::Type(t) | TypeArg::Wildcard(Some((Variance::Extends, t))) => Some(t.clone()),
            TypeArg::Wildcard(_) => None,
        };
        match (upper(left), upper(right)) {
            (Some(lu), Some(ru)) if depth < MAX_LUB_DEPTH => {
                let (joined, widened) = self.lub_at(&lu, &ru, depth + 1);
                if widened || joined.class_id() == Some(self.object) || !joined.is_reference() {
                    TypeArg::Wildcard(None)
                } else {
                    TypeArg::Wildcard(Some((Variance::Extends, joined)))
                }
            }
            _ => TypeArg::Wildcard(None),
        }
    }

    /// The type an instruction's result has from the instruction itself.
    fn inst_ref_type(&self, i: InstId) -> Option<(Type, bool)> {
        let op = self.ir.inst(i)?.op;
        let exact = |t: Option<Type>| t.map(|t| (t, false));
        match op {
            Op::Const { dst, value } => match value {
                ConstValue::I32(0) if self.hint(dst) == TypeHint::Null => exact(Some(Type::Null)),
                ConstValue::Class(t) => exact(self.class_literal(dst, t)),
                _ => None,
            },
            Op::NewInstance { dst, ty } => exact(Some(self.allocation_type(dst, ty))),
            Op::NewArray { ty, .. } | Op::FilledNewArray { ty, .. } => {
                exact(Type::of_descriptor(self.symbols, ty))
            }
            Op::CheckCast { obj, ty, .. } => {
                let target = Type::of_descriptor(self.symbols, ty)?;
                match self.refs.get(obj) {
                    Some(o)
                        if !matches!(o, Type::Null | Type::Hole(_))
                            && o.is_generic()
                            && self.sigs.erasure(self.program, o) == target =>
                    {
                        exact(Some(o.clone()))
                    }
                    _ => exact(Some(target)),
                }
            }
            Op::ArrayGet { array, .. } => self
                .refs
                .get(array)
                .and_then(Type::component)
                .filter(|c| c.is_reference())
                .map(|c| (c.clone(), self.refs.widened(array))),
            Op::InstanceGet { obj, field, .. } => exact(self.field_type(field, Some(obj))),
            Op::StaticGet {
                field: FieldTarget::Field(field),
                ..
            } => exact(self.field_type(field, None)),
            Op::StaticGet {
                field: FieldTarget::Extern(x),
                ..
            } => exact(
                self.ir
                    .extern_field(x)
                    .and_then(|e| Type::of_descriptor_text(self.symbols, &e.descriptor))
                    .filter(Type::is_reference),
            ),
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(m),
                args,
                ..
            } => exact(self.invoke_type(m, kind, self.ir.operands_of(args))),
            Op::Invoke {
                kind,
                target: InvokeTarget::Extern(x),
                args,
                ..
            } => exact(self.extern_invoke_type(x, kind, self.ir.operands_of(args))),
            _ => None,
        }
    }

    /// The generic declaration `Extern` entry `x` resolves to, if the unit's signatures
    /// hold it.
    fn extern_generic(&self, x: ExternId) -> Option<&ExternGeneric> {
        self.sigs.extern_method(self.ir.extern_method(x)?)
    }

    /// The result of an `Extern` call (`docs/DEOBF.md` §2.2): its generic type
    /// ([`Self::extern_generic_type`]), else the erasure its descriptor names. The result's
    /// hint cannot name a descriptor type the program does not intern, but a primitive
    /// array needs no id: `toCharArray()[C` gives a `char[]` whether or not the program
    /// interns `[C`, as the structurer and the idiom passes type the call.
    fn extern_invoke_type(&self, x: ExternId, kind: InvokeKind, args: &[ValueId]) -> Option<Type> {
        self.extern_generic_type(x, kind, args).or_else(|| {
            let (_, ret) = self.ir.extern_method(x)?.descriptor_parts()?;
            Type::of_descriptor_text(self.symbols, ret).filter(Type::is_reference)
        })
    }

    /// The generic result of an `Extern` call: the declaration's result with the
    /// receiver's type arguments substituted; `None` (the erasure) through a raw receiver
    /// or without a signature.
    fn extern_generic_type(&self, x: ExternId, kind: InvokeKind, args: &[ValueId]) -> Option<Type> {
        let g = self.extern_generic(x)?;
        if !g.from_signature || !g.ret.is_reference() {
            return None;
        }
        let owner = TypeVarOwner::Class(g.declaring);
        let t = if kind == InvokeKind::Static {
            if Self::mentions(&g.ret, owner) {
                return None;
            }
            g.ret.clone()
        } else {
            let recv = args.first().and_then(|&r| self.refs.get(r));
            match self.view(recv, g.declaring)? {
                View::Raw => return None,
                View::Args(a) if Self::mentions(&g.ret, owner) => {
                    self.subst_class(&g.ret, owner, &a)?
                }
                View::Plain | View::Args(_) => {
                    if Self::mentions(&g.ret, owner) {
                        return None;
                    }
                    g.ret.clone()
                }
            }
        };
        self.in_scope(&t).then_some(t)
    }

    /// The type of `new C(..)`: `C` with the type arguments its constructor's arguments
    /// determine (`new Box<>("x")` is a `Box<String>`), else those a use whose declared
    /// type is parameterized gives through `C`'s generic supertypes (`new ArrayList<>()`
    /// passed as a `List<Number>`); raw when neither determines all of them.
    fn allocation_type(&self, v: ValueId, class: TypeId) -> Type {
        let raw = Type::class(class);
        let Some(info) = self.sigs.class(class) else {
            return raw;
        };
        let n = info.type_params.len();
        if n == 0 {
            return raw;
        }
        let owner = TypeVarOwner::Class(class);
        let mut bindings: Vec<Bind> = vec![Bind::Free; n];
        let uses = self.uses(v);
        if !self.charge_len(uses.len()) {
            return raw;
        }
        for &(site, _) in uses {
            let (UseAt::Inst(i), 0) = (site.at, site.slot) else {
                continue;
            };
            let Some(Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                ..
            }) = self.ir.inst(i).map(|x| x.op)
            else {
                continue;
            };
            let Some(mg) = self
                .sigs
                .method(m)
                .filter(|g| g.from_signature && g.declaring == class)
            else {
                continue;
            };
            let args = self.ir.operands_of(args);
            for (k, p) in mg.params.iter().enumerate() {
                if let Some(at) = args.get(k + 1).and_then(|&a| self.refs.get(a)) {
                    self.unify(p, at, owner, &mut bindings, 0);
                }
            }
            break;
        }
        if bindings.iter().any(|b| b.ty().is_none()) {
            let this = self.sigs.this_type(class);
            for u in self.ref_uses_of(v) {
                let Some(bound) = self.live_bound(&u.bound, v) else {
                    continue;
                };
                let Type::Class { ty, args } = &bound else {
                    continue;
                };
                if args.is_empty() {
                    continue;
                }
                let Some(pattern) = self.as_super(&this, *ty) else {
                    continue;
                };
                let mut found = vec![Bind::Free; n];
                let p = Type::Class {
                    ty: *ty,
                    args: pattern,
                };
                self.unify(&p, &bound, owner, &mut found, 0);
                if found.iter().all(|b| b.ty().is_some()) {
                    bindings = found;
                    break;
                }
            }
        }
        if bindings.iter().all(|b| b.ty().is_some()) {
            Type::Class {
                ty: class,
                args: bindings
                    .into_iter()
                    .filter_map(|b| match b {
                        Bind::To(t) => Some(TypeArg::Type(t)),
                        Bind::Free | Bind::Mixed => None,
                    })
                    .collect(),
            }
        } else {
            raw
        }
    }

    /// The generic declared type of a use's slot while the plane is being solved, with
    /// receivers typed by what the plane knows; `None` for a slot whose receiver is the
    /// value `own` itself, or is raw.
    fn live_bound(&self, b: &RefBound, own: ValueId) -> Option<Type> {
        let (decl, declaring, recv) = match b {
            RefBound::Param {
                method,
                index,
                recv,
            } => {
                let g = self.sigs.method(*method).filter(|g| g.from_signature)?;
                if Self::mentions(g.params.get(*index)?, TypeVarOwner::Method(*method)) {
                    return None;
                }
                (g.params.get(*index)?, g.declaring, *recv)
            }
            RefBound::ExternParam { ext, index, recv } => {
                let g = self.extern_generic(*ext).filter(|g| g.from_signature)?;
                (g.params.get(*index)?, g.declaring, *recv)
            }
            RefBound::Field { field, recv } => {
                let g = self.sigs.field(*field).filter(|g| g.from_signature)?;
                (&g.ty, g.declaring, *recv)
            }
            RefBound::Fixed(t) => return Some(t.clone()),
            RefBound::Any | RefBound::Element(_) | RefBound::Array(_) => return None,
        };
        let owner = TypeVarOwner::Class(declaring);
        let t = match recv {
            Some(r) if r != own => match self.view(self.refs.get(r), declaring)? {
                View::Raw => return None,
                View::Args(args) if Self::mentions(decl, owner) => {
                    self.subst_class(decl, owner, &args)?
                }
                View::Plain | View::Args(_) => decl.clone(),
            },
            _ if Self::mentions(decl, owner) => return None,
            _ => decl.clone(),
        };
        (self.in_scope(&t) && !Self::mentions(&t, owner)).then_some(t)
    }

    /// `Class<T>` for a class literal: the boxed class for a primitive.
    fn class_literal(&self, dst: ValueId, t: TypeId) -> Option<Type> {
        let TypeHint::Exact(class) = self.hint(dst) else {
            return None;
        };
        let arg = match self.symbols.prim(t) {
            Some(p) => {
                let boxed = match p {
                    Prim::Boolean => "Ljava/lang/Boolean;",
                    Prim::Byte => "Ljava/lang/Byte;",
                    Prim::Short => "Ljava/lang/Short;",
                    Prim::Char => "Ljava/lang/Character;",
                    Prim::Int => "Ljava/lang/Integer;",
                    Prim::Long => "Ljava/lang/Long;",
                    Prim::Float => "Ljava/lang/Float;",
                    Prim::Double => "Ljava/lang/Double;",
                    Prim::Void => "Ljava/lang/Void;",
                };
                self.symbols.lookup_type(boxed).map(Type::class)
            }
            None => Type::of_descriptor(self.symbols, t),
        };
        let generic = self
            .sigs
            .class(class)
            .is_some_and(|c| c.type_params.len() == 1);
        Some(match arg {
            Some(a) if generic => Type::Class {
                ty: class,
                args: vec![TypeArg::Type(a)].into(),
            },
            _ => Type::class(class),
        })
    }

    /// Whether `t` mentions a type variable of `owner`.
    fn mentions(t: &Type, owner: TypeVarOwner) -> bool {
        match t {
            Type::TypeVar(v) => v.owner == owner,
            Type::Class { args, .. } => args.iter().any(|a| match a {
                TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => Self::mentions(x, owner),
                TypeArg::Wildcard(None) => false,
            }),
            Type::Array(c) => Self::mentions(c, owner),
            _ => false,
        }
    }

    /// Whether every type variable of `t` is in the method's scope.
    fn in_scope(&self, t: &Type) -> bool {
        match t {
            Type::TypeVar(v) => self.scope.contains(&v.owner),
            Type::Class { args, .. } => args.iter().all(|a| match a {
                TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => self.in_scope(x),
                TypeArg::Wildcard(None) => true,
            }),
            Type::Array(c) => self.in_scope(c),
            _ => true,
        }
    }

    /// The generic type of a field read, substituted through the receiver; `None` (the
    /// erasure) through a raw receiver.
    fn field_type(&self, f: dexrs_model::FieldId, recv: Option<ValueId>) -> Option<Type> {
        let fg = self.sigs.field(f)?;
        if !fg.from_signature {
            return None;
        }
        let owner = TypeVarOwner::Class(fg.declaring);
        let t = match recv {
            Some(r) => match self.view(self.refs.get(r), fg.declaring)? {
                View::Raw => return None,
                View::Args(args) if Self::mentions(&fg.ty, owner) => {
                    self.subst_class(&fg.ty, owner, &args)?
                }
                View::Plain | View::Args(_) => fg.ty.clone(),
            },
            None if Self::mentions(&fg.ty, owner) => return None,
            None => fg.ty.clone(),
        };
        self.in_scope(&t).then_some(t)
    }

    /// The generic result of a call: the callee's declared result with the receiver's
    /// type arguments and the method type parameters the arguments determine
    /// substituted. A method type parameter they do not determine gives its bound where
    /// it is the result (or the result's element type) and leaves a hole, which prints
    /// raw, inside a type argument (`Collectors.toList()` is a `Collector<?, ?, List<?>>`
    /// whose holes javac would infer from the target). `None` (the erasure) through a raw
    /// receiver (JLS §4.8).
    fn invoke_type(
        &self,
        m: dexrs_model::MethodId,
        kind: InvokeKind,
        args: &[ValueId],
    ) -> Option<Type> {
        let mg = self.sigs.method(m)?;
        if !mg.from_signature {
            return None;
        }
        let class_owner = TypeVarOwner::Class(mg.declaring);
        let method_owner = TypeVarOwner::Method(m);
        let has_recv = !matches!(kind, InvokeKind::Static | InvokeKind::Custom);
        let recv_args = if has_recv {
            let recv = args.first().and_then(|&r| self.refs.get(r));
            match self.view(recv, mg.declaring)? {
                View::Raw => return None,
                View::Plain => None,
                View::Args(a) => Some(a),
            }
        } else {
            None
        };
        if Self::mentions(&mg.ret, class_owner) && recv_args.is_none() {
            return None;
        }
        let mut bindings: Vec<Bind> = vec![Bind::Free; mg.type_params.len()];
        if Self::mentions(&mg.ret, method_owner) {
            for (k, p) in mg.params.iter().enumerate() {
                let Some(&a) = args.get(k + usize::from(has_recv)) else {
                    break;
                };
                if let Some(at) = self.refs.get(a) {
                    self.unify(p, at, method_owner, &mut bindings, 0);
                }
            }
        }
        let bound = |v: &TypeVar| bindings.get(usize::from(v.index)).and_then(Bind::ty);
        // The result, or its element type, is an undetermined variable: its bound.
        let mut core = &mg.ret;
        while let Type::Array(c) = core {
            core = c;
        }
        if let Type::TypeVar(v) = core {
            if v.owner == method_owner && bound(v).is_none() {
                let t = self.sigs.erasure(self.program, &mg.ret);
                return self.in_scope(&t).then_some(t);
            }
        }
        let t = self.subst(&mg.ret, &mut |v| {
            if v.owner == class_owner {
                return recv_args.as_ref()?.get(usize::from(v.index)).cloned();
            }
            if v.owner == method_owner {
                return Some(TypeArg::Type(
                    bound(&v).cloned().unwrap_or(Type::Hole(Candidates::REF)),
                ));
            }
            None
        })?;
        self.in_scope(&t).then_some(t)
    }

    /// Binds the type parameters of `owner` that parameter type `p` meets in argument
    /// type `a`. A parameter several arguments bind takes the join of what they give,
    /// and is left unbound ([`Bind::Mixed`]) when the join widened.
    fn unify(&self, p: &Type, a: &Type, owner: TypeVarOwner, out: &mut [Bind], depth: u32) {
        if depth > MAX_UNIFY_DEPTH || matches!(a, Type::Null | Type::Hole(_) | Type::Bottom) {
            return;
        }
        if !self.charge(1) {
            return;
        }
        match p {
            Type::TypeVar(v) if v.owner == owner => {
                if !a.is_reference() {
                    return;
                }
                let Some(slot) = out.get_mut(usize::from(v.index)) else {
                    return;
                };
                *slot = match std::mem::replace(slot, Bind::Free) {
                    Bind::Free => Bind::To(a.clone()),
                    Bind::To(prev) if prev == *a => Bind::To(prev),
                    Bind::To(prev) => {
                        let (joined, widened) = self.lub(&prev, a);
                        if widened || joined.is_hole() {
                            Bind::Mixed
                        } else {
                            Bind::To(joined)
                        }
                    }
                    Bind::Mixed => Bind::Mixed,
                };
            }
            Type::Class { ty, args } if !args.is_empty() => {
                let Some(aargs) = self.as_super(a, *ty) else {
                    return;
                };
                for (pa, aa) in args.iter().zip(aargs.iter()) {
                    match (pa, aa) {
                        (TypeArg::Type(pt), TypeArg::Type(at))
                        | (
                            TypeArg::Wildcard(Some((_, pt))),
                            TypeArg::Type(at) | TypeArg::Wildcard(Some((Variance::Extends, at))),
                        ) => self.unify(pt, at, owner, out, depth + 1),
                        _ => {}
                    }
                }
            }
            Type::Array(pc) => {
                if let Type::Array(ac) = a {
                    self.unify(pc, ac, owner, out, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// The declared type of the slot a reference use fills, generic where the
    /// declaration is and substituted through the receiver.
    fn bound_type(&self, b: &RefBound, table: &TypeTable) -> Option<Type> {
        match b {
            RefBound::Any => None,
            RefBound::Fixed(t) | RefBound::Array(t) => Some(t.clone()),
            // An array that is not typed as one is cast at the access to the array type its
            // definition proves (repair 2): the element slot is that type's component. A
            // store casts its value to it only where the cast cannot fail
            // (`store_covariantly`).
            RefBound::Element(a) => table.value(*a).component().cloned().or_else(|| {
                self.proven_array(*a, Some(dexrs_ir::ElemKind::Object))
                    .and_then(|t| t.component().cloned())
            }),
            RefBound::Param {
                method,
                index,
                recv,
            } => {
                let generic = self
                    .sigs
                    .method(*method)
                    .filter(|g| g.from_signature)
                    .and_then(|g| {
                        let p = g.params.get(*index)?;
                        let p = self.through_receiver(p, g.declaring, *recv, table)?;
                        (!Self::mentions(&p, TypeVarOwner::Method(*method)) && self.in_scope(&p))
                            .then_some(p)
                    });
                generic.or_else(|| self.static_bound(b))
            }
            RefBound::ExternParam { ext, index, recv } => {
                let generic = self
                    .extern_generic(*ext)
                    .filter(|g| g.from_signature)
                    .and_then(|g| {
                        let p = g.params.get(*index)?;
                        let p = self.through_receiver(p, g.declaring, *recv, table)?;
                        self.in_scope(&p).then_some(p)
                    });
                generic.or_else(|| self.static_bound(b))
            }
            RefBound::Field { field, recv } => {
                let generic = self
                    .sigs
                    .field(*field)
                    .filter(|g| g.from_signature)
                    .and_then(|g| {
                        let t = self.through_receiver(&g.ty, g.declaring, *recv, table)?;
                        self.in_scope(&t).then_some(t)
                    });
                generic.or_else(|| self.static_bound(b))
            }
        }
    }

    /// A member type with the declaring class's type variables replaced by the
    /// receiver's arguments, erased through a raw receiver (JLS §4.8); `None` when it
    /// needs them and there is no receiver.
    fn through_receiver(
        &self,
        t: &Type,
        declaring: TypeId,
        recv: Option<ValueId>,
        table: &TypeTable,
    ) -> Option<Type> {
        let owner = TypeVarOwner::Class(declaring);
        let Some(r) = recv else {
            return (!Self::mentions(t, owner)).then(|| t.clone());
        };
        let args = match self.view(Some(table.value(r)), declaring)? {
            View::Plain => return Some(t.clone()),
            View::Raw => return Some(self.sigs.erasure(self.program, t)),
            View::Args(_) if !Self::mentions(t, owner) => return Some(t.clone()),
            View::Args(args) => args,
        };
        // A lower-bounded wildcard bounds what the slot takes from below: the value must
        // meet that bound.
        let args: Vec<TypeArg> = args
            .iter()
            .map(|a| match a {
                TypeArg::Wildcard(Some((Variance::Super, x))) => TypeArg::Type(x.clone()),
                other => other.clone(),
            })
            .collect();
        let s = self.subst_class(t, owner, &args)?;
        (!Self::mentions(&s, owner)).then_some(s)
    }

    /// Erasure casts, use-directed retyping of casts to a type variable, and the casts
    /// reference uses need. Charged like the rest of the plane: when the budget runs out
    /// the remaining casts are not looked at (the table reports the budget).
    pub(super) fn ref_repairs(&mut self, table: &mut TypeTable) {
        // A cast whose result must satisfy a type variable it is the erasure of takes
        // that variable (docs/TYPES.md §3.2).
        for block in &self.ir.blocks {
            for &i in &block.insts {
                let Some(Op::CheckCast { dst, obj, ty }) = self.ir.inst(i).map(|x| x.op) else {
                    continue;
                };
                if !self.charge(1) {
                    return;
                }
                let Some(target) = Type::of_descriptor(self.symbols, ty) else {
                    continue;
                };
                let result = table.value(dst).clone();
                let operand = table.value(obj).clone();
                if result.is_generic() || !operand.is_reference() {
                    // Already the operand's generic type (rule a), or nothing to retype.
                    if result != target
                        && !matches!(operand, Type::Null)
                        && self.sigs.erasure(self.program, &result) == target
                    {
                        table.erasure_casts.push(ErasureCast {
                            inst: i,
                            ty: result.clone(),
                            printed: operand != result,
                        });
                    }
                    continue;
                }
                let var = self
                    .ref_uses_of(dst)
                    .filter_map(|u| self.bound_type(&u.bound, table))
                    .find(|b| {
                        matches!(b, Type::TypeVar(_))
                            && self.in_scope(b)
                            && self.sigs.erasure(self.program, b) == target
                    });
                if let Some(var) = var {
                    if let Some(slot) = table.values.get_mut(dst.index()) {
                        *slot = var.clone();
                    }
                    table.erasure_casts.push(ErasureCast {
                        inst: i,
                        ty: var.clone(),
                        printed: true,
                    });
                } else if operand != Type::Null
                    && self.sigs.erasure(self.program, &operand) == target
                    && operand != target
                {
                    // The operand's own type already is the target (rule a).
                    if let Some(slot) = table.values.get_mut(dst.index()) {
                        *slot = operand.clone();
                    }
                    table.erasure_casts.push(ErasureCast {
                        inst: i,
                        ty: operand,
                        printed: false,
                    });
                }
            }
        }
        for c in &table.erasure_casts {
            if c.printed {
                let site = UseSite {
                    at: UseAt::Inst(c.inst),
                    slot: 0,
                };
                table.repairs.push(Repair {
                    site,
                    kind: RepairKind::ErasureCast,
                    conversion: Conversion::Cast(c.ty.clone()),
                });
            }
            if let Some(Op::CheckCast { dst, .. }) = self.ir.inst(c.inst).map(|x| x.op) {
                if let Some(m) = table.marks.get_mut(dst.index()) {
                    *m = m.with(Marks::REPAIRED);
                }
            }
        }
        // Casts at uses whose declared type the value does not meet (repair 2).
        let uses = std::mem::take(&mut self.ref_uses);
        // The `aput-object` stores whose value is stored as it is, through the array cast to
        // `Object[]` (below).
        let mut covariant: Vec<InstId> = Vec::new();
        for u in &uses {
            if !self.charge(1) {
                break;
            }
            if self.const_of(u.value).is_some() {
                continue;
            }
            let vt = table.value(u.value).clone();
            if matches!(vt, Type::Null | Type::Bottom | Type::Hole(_)) || !vt.is_reference() {
                continue;
            }
            // An array access reads any array: only a non-array is cast.
            if matches!(u.bound, RefBound::Array(_)) && matches!(vt, Type::Array(_)) {
                continue;
            }
            let Some(bound) = self.bound_type(&u.bound, table) else {
                continue;
            };
            if bound == vt {
                continue;
            }
            let cast = match &bound {
                Type::TypeVar(_) => {
                    (self.in_scope(&bound) && !self.reaches_var(&vt, &bound)).then_some(bound)
                }
                b if b.class_id() == Some(self.object) => None,
                b => match self.erased_subtype(&vt, b) {
                    Subtype::Yes if self.conforms(&vt, b, 0) => None,
                    // The class fits but the arguments provably do not (JLS §4.10.2):
                    // through the raw type, which converts unchecked.
                    Subtype::Yes => Some(self.sigs.erasure(self.program, b)),
                    Subtype::No => Some(bound),
                    Subtype::Unknown => self.refs.widened(u.value).then_some(bound),
                },
            };
            if let Some(cast) = cast {
                // A store into an array of references is checked against the array's
                // run-time component (`ArrayStoreException`), where a cast of the value
                // checks it against the static one (`ClassCastException`). Only a cast that
                // cannot fail keeps the behaviour; otherwise the value is stored as it is.
                if matches!(u.bound, RefBound::Element(_)) && !self.cannot_fail(&vt, &cast) {
                    if let UseAt::Inst(i) = u.site.at {
                        covariant.push(i);
                    }
                    continue;
                }
                table.repairs.push(Repair {
                    site: u.site,
                    kind: RepairKind::RefCast,
                    conversion: Conversion::Cast(cast),
                });
                if let Some(m) = table.marks.get_mut(u.value.index()) {
                    *m = m.with(Marks::REPAIRED);
                }
            }
        }
        self.ref_uses = uses;
        self.store_covariantly(table, covariant);
    }

    /// Whether a cast of a value of type `vt` to `cast` cannot fail at run time: the value's
    /// erasure is a subtype of the cast's (a cast to a raw type the value already is, or to
    /// a type variable whose erasure it meets), so javac checks nothing.
    fn cannot_fail(&self, vt: &Type, cast: &Type) -> bool {
        let target = self.sigs.erasure(self.program, cast);
        self.erased_subtype(vt, &target) == Subtype::Yes
    }

    /// Repair 2 at a covariant store (`docs/TYPES.md` §4): the stored value does not
    /// provably fit the array's component, so the array operand of each `aput-object` of
    /// `stores` is cast to `Object[]` in place of any other cast there, and the value is
    /// not cast. `((Object[]) arr)[i] = v` compiles for every array of references, which
    /// the verifier proves the operand to be, and the store keeps the bytecode's run-time
    /// check: `String[] arr = mks(n); ((Object[]) arr)[i] = v;` throws
    /// `ArrayStoreException` for an `Integer` `v`, as the original does.
    fn store_covariantly(&self, table: &mut TypeTable, mut stores: Vec<InstId>) {
        if stores.is_empty() {
            return;
        }
        stores.sort_unstable();
        stores.dedup();
        if !self.charge_len(table.repairs.len().saturating_add(stores.len())) {
            return;
        }
        let at_store = |site: &UseSite| {
            site.slot == 0 && matches!(site.at, UseAt::Inst(i) if stores.binary_search(&i).is_ok())
        };
        table.repairs.retain(|r| !at_store(&r.site));
        let objects = Type::Array(Box::new(Type::class(self.object)));
        for &i in &stores {
            let Some(Op::ArrayPut { array, .. }) = self.ir.inst(i).map(|x| x.op) else {
                continue;
            };
            table.repairs.push(Repair {
                site: UseSite {
                    at: UseAt::Inst(i),
                    slot: 0,
                },
                kind: RepairKind::RefCast,
                conversion: Conversion::Cast(objects.clone()),
            });
            if let Some(m) = table.marks.get_mut(array.index()) {
                *m = m.with(Marks::REPAIRED);
            }
        }
    }

    /// Whether the type arguments with which `vt` sees the class of `bound` are
    /// contained in `bound`'s (JLS §4.5.1), given that the classes fit. `false` only
    /// when they provably are not: a raw side, a hole or an unknown subtype answers
    /// `true`.
    fn conforms(&self, vt: &Type, bound: &Type, depth: u32) -> bool {
        let Type::Class { ty, args: want } = bound else {
            return true;
        };
        if want.is_empty() || depth > MAX_UNIFY_DEPTH {
            return true;
        }
        let Some(have) = self.as_super(vt, *ty) else {
            return true;
        };
        if have.len() != want.len() {
            return true;
        }
        have.iter()
            .zip(want.iter())
            .all(|(h, w)| self.contains(w, h, depth + 1))
    }

    /// Whether type argument `w` contains `h`; `true` unless provably not.
    fn contains(&self, w: &TypeArg, h: &TypeArg, depth: u32) -> bool {
        if w == h || arg_has_hole(w) || arg_has_hole(h) {
            return true;
        }
        let sub = |a: &Type, b: &Type| {
            self.erased_subtype(a, b) != Subtype::No && self.conforms(a, b, depth)
        };
        match (w, h) {
            (TypeArg::Wildcard(None), _) => true,
            (
                TypeArg::Wildcard(Some((Variance::Extends, x))),
                TypeArg::Type(y) | TypeArg::Wildcard(Some((Variance::Extends, y))),
            ) => sub(y, x),
            (TypeArg::Wildcard(Some((Variance::Extends, x))), _) => {
                x.class_id() == Some(self.object)
            }
            (
                TypeArg::Wildcard(Some((Variance::Super, x))),
                TypeArg::Type(y) | TypeArg::Wildcard(Some((Variance::Super, y))),
            ) => self.erased_subtype(x, y) != Subtype::No,
            // An exact argument contains only itself; a lower bound no upper one.
            (TypeArg::Type(_) | TypeArg::Wildcard(Some((Variance::Super, _))), _) => false,
        }
    }

    /// Whether type variable `t` is `v` itself or reaches `v` through its bounds.
    fn reaches_var(&self, t: &Type, v: &Type) -> bool {
        let mut cur = t.clone();
        for _ in 0..16 {
            if &cur == v {
                return true;
            }
            let Type::TypeVar(tv) = cur else {
                return false;
            };
            match self.sigs.type_param(tv).and_then(|p| p.bounds.first()) {
                Some(b) => cur = b.clone(),
                None => return false,
            }
        }
        false
    }
}

/// `t` wrapped in `dims` array levels.
fn wrap_arrays(mut t: Type, dims: usize) -> Type {
    for _ in 0..dims {
        t = Type::Array(Box::new(t));
    }
    t
}

/// Whether a type argument holds a hole anywhere.
fn arg_has_hole(a: &TypeArg) -> bool {
    match a {
        TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => has_hole(t),
        TypeArg::Wildcard(None) => false,
    }
}

/// Whether a type holds a hole anywhere.
fn has_hole(t: &Type) -> bool {
    match t {
        Type::Hole(_) => true,
        Type::Class { args, .. } => args.iter().any(arg_has_hole),
        Type::Array(c) => has_hole(c),
        _ => false,
    }
}
