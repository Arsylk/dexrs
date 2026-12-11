//! Legalise's slot clause: a narrowing cast wherever an `int`-family value reaches a
//! `byte`, `char` or `short` slot, `x != 0` wherever one reaches a `boolean` slot, and
//! `(b ? 1 : 0)` (cast when narrow) where a `boolean` reaches an `int`-family slot
//! (`docs/TYPES.md` §4, repairs 3 and 5).
//!
//! The slots are assignments, initialisers, `return` values, arguments (parameter types
//! seen through the receiver; `this(..)` and `super(..)` included), array initialiser
//! elements, and the boolean operands of conditions, `!`, `&&`, `||` and `?:`. A value changes only when its type is decided and
//! surely does not fit; an `int` constant that fits a narrow type in an assignment context
//! needs no cast (JLS §5.2).
//!
//! **Unchecked casts.** Dalvik records only erasures, so a value can be right for its slot
//! and still have a `java_type` javac does not convert to the slot's generic type: the
//! erasure, a raw type or another parameterisation of a type variable, a parameterised type
//! or an array of them (Kotlin's declaration-site variance makes a parameter `p<? super A, ?
//! extends B>` that the constructor stores into a field `p<A, B>`). Where the value surely
//! does not fit its reference slot and does fit the slot's erasure, it is cast to the
//! declared type: `(K) comparable`, `(T[]) arr`, `(A) a`. A value whose type has type
//! arguments is cast through the raw type of the slot's erasure, `(p<A, B>) (p) x`, which
//! javac accepts whatever the two parameterisations are (widening to the raw type, then an
//! unchecked conversion), so no case of JLS §5.1.6.1 needs deciding. The cast changes no
//! behaviour: the value's erasure is already a subtype of the slot's. Nothing changes when
//! the typing cannot decide either test, when the slot's type names a type variable not in
//! scope at the slot (another method's, or a class's in static code) or is not denotable (a
//! captured wildcard, `null`, an intersection), or for a primitive.
//!
//! **Wildcard captures.** A slot typed by the capture of `? super X` takes a value of X:
//! a value that surely does not convert to it is cast to X under the same rule (`a.f((T)
//! closeable)`, `list.add((T) obj)`). A call whose receiver's type has a wildcard argument
//! and one of whose arguments surely does not convert to its parameter, typed by the capture
//! of `?` or `? extends X`, while it converts to the parameter's erasure, casts the receiver
//! to its raw type (`((t2) t).j(t.i(x))`): each evaluation of the receiver captures anew,
//! where the source captured once in a generic helper R8 inlined.
//!
//! **Casts the bytecode performs.** A value whose type is a proper supertype of its class
//! slot's (not parameterised), where the instruction it stands for has its result used once,
//! by a check-cast to that class in the bytecode, takes that cast back: type inference
//! dropped the check-cast as redundant while the declaration that made it so prints raw
//! (`Iterator it; Map.Entry entry = it.next();`). The one use makes the cast lie on every
//! path from the value to the slot; a result also used elsewhere gets no cast.
//!
//! **Inconvertible casts.** A reference cast javac rejects (two classes, neither an
//! interface nor a subclass of the other, JLS §5.5) goes through `Object`, `(Number)
//! (Object) x`, which performs the same `check-cast` (a Kotlin method declared to return
//! `Void` that never returns, cast to the type its caller needs).

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JTypeArg, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Prim, Subtype};

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::util::{binary, cast};
use crate::facts::UnitFacts;
use crate::walk;

/// Whether `p` is `byte`, `short`, `char` or `int`.
const fn int_family(p: Prim) -> bool {
    matches!(p, Prim::Byte | Prim::Short | Prim::Char | Prim::Int)
}

/// Makes the value in `slot` fit `target` in an assignment (`assign`) or invocation
/// context; returns whether it changed it.
pub(crate) fn fit(cx: &Cx<'_>, slot: &mut Expr, target: &JType, assign: bool) -> bool {
    // The capture of `? super X` (`List<? super T>.add(x)`): a value of X converts to it,
    // so a value that does not, cast to X as any generic slot would be.
    if let JType::Wildcard(a) = target {
        if let JTypeArg::Super(x) = &**a {
            return unchecked(cx, slot, x, assign);
        }
        return false;
    }
    let JType::Prim(t) = target else {
        return unchecked(cx, slot, target, assign) || checked_downcast(cx, slot, target, assign);
    };
    let t = *t;
    if matches!(
        slot.kind,
        ExprKind::Lambda { .. } | ExprKind::MethodRef { .. }
    ) {
        return false;
    }
    let v = cx.typed(slot);
    if !v.sure {
        return false;
    }
    let JType::Prim(p) = v.ty else {
        return false;
    };
    if p == t || cx.compatible(slot, target, assign) != Subtype::No {
        return false;
    }
    let old = walk::take_expr(slot);
    let new = if t == Prim::Boolean && int_family(p) {
        binary(
            JBinOp::Ne,
            old,
            Expr::lit(Literal::Int(0), JType::INT),
            JType::BOOLEAN,
        )
    } else if p == Prim::Boolean && int_family(t) {
        let one_zero = Expr::synth(
            ExprKind::Cond {
                c: Box::new(old),
                t: Box::new(Expr::lit(Literal::Int(1), JType::INT)),
                e: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
            },
            JType::INT,
        );
        if t == Prim::Int {
            one_zero
        } else {
            cast(JType::Prim(t), one_zero)
        }
    } else if int_family(t)
        && matches!(
            p,
            Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long
        )
    {
        cast(JType::Prim(t), old)
    } else {
        // Nothing legalise can say (a wider kind meeting a narrower one would need a
        // conversion the bytecode has).
        *slot = old;
        return false;
    };
    walk::replace_expr(slot, new);
    true
}

/// Casts the reference value in `slot` to generic slot type `target` when it surely does not
/// fit `target` and does fit its erasure (the module's "unchecked casts"); returns whether it
/// changed it.
fn unchecked(cx: &Cx<'_>, slot: &mut Expr, target: &JType, assign: bool) -> bool {
    if !generic(target) || !denotable(target, 0) || !vars_in_scope(cx, target, 0) {
        return false;
    }
    if matches!(
        slot.kind,
        ExprKind::Lambda { .. } | ExprKind::MethodRef { .. }
    ) {
        return false;
    }
    let v = cx.typed(slot);
    if !v.sure || !v.ty.is_reference() || matches!(v.ty, JType::Null) {
        return false;
    }
    if cx.compatible(slot, target, assign) != Subtype::No {
        return false;
    }
    let erased = cx.erasure(target);
    if !matches!(erased, JType::Class { .. } | JType::Array(_))
        || cx.compatible(slot, &erased, assign) != Subtype::Yes
    {
        return false;
    }
    let old = walk::take_expr(slot);
    let inner = if has_type_args(&v.ty, 0) {
        cast(erased, old)
    } else {
        old
    };
    walk::replace_expr(slot, cast(target.clone(), inner));
    true
}

/// Casts the reference value in `slot` down to class type `target` (not parameterised) when
/// it surely does not fit `target`, its own type is a proper supertype of `target`, and the
/// bytecode itself casts it there: the value stands for an instruction (its provenance, a
/// phi or an exception never) whose result has one use, a `check-cast` to `target` (or a
/// subtype), so that the cast lies on every path to the slot. Type inference let the
/// check-cast go as redundant while the declaration that would make it so prints raw
/// (`Iterator it; Map.Entry entry = it.next();`, mobywatel i.m.<init>), so the cast is
/// the one the original performs: no new check, no other behaviour. Returns whether it
/// changed `slot`.
fn checked_downcast(cx: &Cx<'_>, slot: &mut Expr, target: &JType, assign: bool) -> bool {
    let JType::Class { ty: want, args, .. } = target else {
        return false;
    };
    if !args.is_empty() {
        return false;
    }
    let bare = crate::class::util::strip_repairs(slot);
    let Some(prov) = bare.prov else {
        return false;
    };
    let v = cx.typed(slot);
    let JType::Class { ty: have, .. } = v.ty else {
        return false;
    };
    if !v.sure || have == *want || cx.compatible(slot, target, assign) != Subtype::No {
        return false;
    }
    if cx.program().is_subtype(*want, have) != Subtype::Yes {
        return false;
    }
    // The instruction the value stands for (a phi or an exception carries the start of its
    // block, the code unit of the block's first instruction: never one of those).
    let Some(ir) = cx.facts.ir(prov.method) else {
        return false;
    };
    let Some(dst) = ir
        .insts
        .iter()
        .find(|i| i.at == prov.at && !i.op.is_phi() && !i.op.is_exception() && i.op.dst().is_some())
        .and_then(|i| i.op.dst())
    else {
        return false;
    };
    // Its result goes nowhere but into one check-cast to the slot's class (or a subclass):
    // every path from it to the slot passes the cast, which the slot then reads.
    if !only_use_casts(cx, &ir, dst, *want) {
        return false;
    }
    let old = walk::take_expr(slot);
    walk::replace_expr(slot, cast(target.clone(), old));
    true
}

/// Whether value `v` of method `ir` has exactly one use, a check-cast to class `want` or a
/// subclass of it.
fn only_use_casts(
    cx: &Cx<'_>,
    ir: &dexrs_ir::MethodIr,
    v: dexrs_ir::ValueId,
    want: dexrs_model::TypeId,
) -> bool {
    let mut uses = 0usize;
    let mut cast = false;
    for i in &ir.insts {
        let n = ir.uses_of(i).filter(|u| *u == v).count();
        if n == 0 {
            continue;
        }
        uses = uses.saturating_add(n);
        if let dexrs_ir::Op::CheckCast { obj, ty, .. } = i.op {
            cast |= obj == v && (ty == want || cx.program().is_subtype(ty, want) == Subtype::Yes);
        }
    }
    for b in &ir.blocks {
        uses = uses.saturating_add(b.term.uses().iter().flatten().filter(|u| **u == v).count());
    }
    uses == 1 && cast
}

/// Whether `t` is a type variable, a parameterised class type, or an array of either.
fn generic(t: &JType) -> bool {
    match t.element() {
        JType::TypeVar { .. } => true,
        JType::Class { args, outer, .. } => !args.is_empty() || outer.is_some(),
        _ => false,
    }
}

/// Whether `t` can be written in a cast: no captured wildcard, `null` or intersection in it.
fn denotable(t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match t {
        JType::Prim(_) | JType::TypeVar { .. } => true,
        JType::Array(c) => denotable(c, depth + 1),
        JType::Class { args, outer, .. } => {
            outer.as_deref().is_none_or(|o| denotable(o, depth + 1))
                && args
                    .iter()
                    .all(|a| a.ty().is_none_or(|x| denotable(x, depth + 1)))
        }
        JType::Wildcard(_) | JType::Null | JType::Intersection(_) => false,
    }
}

/// Whether `t` has type arguments anywhere (or is a captured wildcard or an intersection,
/// which a cast through the raw type also takes).
fn has_type_args(t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return true;
    }
    match t {
        JType::Prim(_) | JType::TypeVar { .. } | JType::Null => false,
        JType::Array(c) => has_type_args(c, depth + 1),
        JType::Class { args, outer, .. } => {
            !args.is_empty()
                || outer
                    .as_deref()
                    .is_some_and(|o| has_type_args(o, depth + 1))
        }
        JType::Wildcard(_) | JType::Intersection(_) => true,
    }
}

/// Whether every type variable `t` names is in scope in the code `cx` rewrites: one of the
/// method's own, or one of its class's outside static code, or one of a lexically enclosing
/// class or method's ([`enclosing_owns`]).
fn vars_in_scope(cx: &Cx<'_>, t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match t {
        JType::Prim(_) | JType::Null => true,
        JType::TypeVar { owner, .. } => match owner {
            dexrs_ast::JTypeVarOwner::Method(m) => {
                cx.method().is_some_and(|x| x.id == *m) || enclosing_owns(cx, *owner)
            }
            dexrs_ast::JTypeVarOwner::Class(c) => {
                (*c == cx.class.ty && !static_code(cx)) || enclosing_owns(cx, *owner)
            }
            // A synthesised method's own variables, in its body.
            dexrs_ast::JTypeVarOwner::Synth => {
                matches!(cx.owner, crate::expr::cx::Owner::Synth(_))
            }
        },
        JType::Array(c) => vars_in_scope(cx, c, depth + 1),
        JType::Class { args, outer, .. } => {
            outer
                .as_deref()
                .is_none_or(|o| vars_in_scope(cx, o, depth + 1))
                && args
                    .iter()
                    .all(|a| a.ty().is_none_or(|x| vars_in_scope(cx, x, depth + 1)))
        }
        JType::Wildcard(a) => a.ty().is_none_or(|x| vars_in_scope(cx, x, depth + 1)),
        JType::Intersection(parts) => parts.iter().all(|p| vars_in_scope(cx, p, depth + 1)),
    }
}

/// Whether the code `cx` rewrites is static: a static method, field initialiser or
/// synthesised method, or an enum constant's arguments.
const fn static_code(cx: &Cx<'_>) -> bool {
    cx.is_static_code()
}

/// The most enclosing classes and methods [`enclosing_owns`] follows.
const NESTING: usize = 64;

/// Whether type variables of `owner` (a class or a method) are in scope in the code `cx`
/// rewrites through lexical nesting (JLS §6.3): outside static code, from an inner class
/// (printed without `static`) those of its enclosing class, and from a local or anonymous
/// class declared in a method's body (a local class declaration or an anonymous creation
/// there) those of that method and, when the method is not static, of its class; and so on
/// outwards. Bounded by [`NESTING`] steps.
fn enclosing_owns(cx: &Cx<'_>, owner: dexrs_ast::JTypeVarOwner) -> bool {
    use dexrs_ast::JTypeVarOwner;
    use dexrs_model::Enclosing;
    if static_code(cx) {
        return false;
    }
    let program = cx.program();
    let mut cur = cx.class.ty;
    for _ in 0..NESTING {
        let Some(decl) = program.class_decl(cur) else {
            return false;
        };
        match decl.enclosing {
            Enclosing::Class(outer) => {
                // A class printed `static` (or not printed in this unit) closes the scope.
                let inner = cx.index.class(cur).is_some_and(|c| {
                    !c.access.is_static() && c.kind == dexrs_ast::JClassKind::Class
                });
                if !inner {
                    return false;
                }
                if owner == JTypeVarOwner::Class(outer) {
                    return true;
                }
                cur = outer;
            }
            Enclosing::Method(m) => {
                // Reject a self-referential / cyclic `EnclosingMethod` pointing to the method
                // currently being rewritten: `rewrite_code` has temporarily taken its `stmts`
                // out of `cx.index.method(m)`, and a method cannot lexically enclose its own
                // declaring class in valid Java.
                if cx.method().is_some_and(|x| x.id == m) {
                    return false;
                }
                // Only where the class is declared in that method's body.
                let Some((mc, body)) = cx.index.method(m) else {
                    return false;
                };
                let Some(cid) = program.class_id(cur) else {
                    return false;
                };
                let declared = walk::has_stmt(
                    &body.body.stmts,
                    |s| matches!(s, Stmt::LocalClass(id) if *id == cid),
                ) || walk::has_expr(
                    &body.body.stmts,
                    |e| matches!(&e.kind, ExprKind::New { body: Some(id), .. } if *id == cid),
                );
                if !declared {
                    return false;
                }
                if owner == JTypeVarOwner::Method(m) {
                    return true;
                }
                if body.access.is_static() {
                    return false;
                }
                if owner == JTypeVarOwner::Class(mc.ty) {
                    return true;
                }
                cur = mc.ty;
            }
            Enclosing::None => return false,
        }
    }
    false
}

/// Fits a boolean operand slot.
fn boolean(cx: &Cx<'_>, slot: &mut Expr) -> bool {
    fit(cx, slot, &JType::BOOLEAN, true)
}

/// The parameter types (decided ones) of the call or creation `e`.
fn params(cx: &Cx<'_>, e: &Expr) -> Option<Vec<Option<JType>>> {
    // An extern call's slots are its declaration's (`docs/DEOBF.md` §2.2), keyed on the
    // class, name and descriptor it names.
    if let ExprKind::ExternCall {
        class,
        name,
        descriptor,
        kind,
        recv,
        args,
        ..
    } = &e.kind
    {
        let (ps, varargs) = cx.with_typer(|t| {
            let r = recv.as_deref().map(|r| t.extern_receiver(r, *class));
            t.extern_params(*class, name, descriptor, *kind, r.as_ref())
        })?;
        return sure_slots(ps, varargs, args.len());
    }
    let (m, kind, recv, type_args, args) = match &e.kind {
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
        } => (
            target.method()?,
            *kind,
            recv.as_deref(),
            type_args.as_slice(),
            args,
        ),
        ExprKind::New {
            ctor: Some(c),
            args,
            ..
        } => (*c, InvokeKind::Direct, None, &[][..], args),
        _ => return None,
    };
    let (ps, varargs) = cx.with_typer(|t| {
        let r = recv.map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    })?;
    sure_slots(ps, varargs, args.len())
}

/// The sure parameter types of a call with `args` arguments, one per argument, the
/// variable-arity one left out; `None` when the counts differ.
fn sure_slots(
    ps: Vec<crate::typing::Typed>,
    varargs: bool,
    args: usize,
) -> Option<Vec<Option<JType>>> {
    if ps.len() != args {
        return None;
    }
    let n = ps.len();
    Some(
        ps.into_iter()
            .enumerate()
            .map(|(i, p)| (p.sure && !(varargs && i + 1 == n)).then_some(p.ty))
            .collect(),
    )
}

/// Whether `t` contains any wildcard type argument or captured wildcard.
fn has_wildcard(t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    match t {
        JType::Wildcard(_) => true,
        JType::Array(c) => has_wildcard(c, depth + 1),
        JType::Class { args, outer, .. } => {
            args.iter().any(|a| {
                !matches!(a, JTypeArg::Type(_))
                    || a.ty().is_some_and(|x| has_wildcard(x, depth + 1))
            }) || outer.as_deref().is_some_and(|o| has_wildcard(o, depth + 1))
        }
        JType::Intersection(parts) => parts.iter().any(|p| has_wildcard(p, depth + 1)),
        _ => false,
    }
}

/// Casts the receiver of call `e` to its raw type when the receiver's type (or a bound of a
/// type-variable receiver) is parameterised with a wildcard and an argument surely does not
/// convert to its parameter, typed with a non-denotable wildcard capture, while it converts
/// to the parameter's erasure (`t2<?, ?> t; t.j(t.i(x))`, or `ObservableSource<? extends U>
/// other; other.subscribe(observer)` where the parameter is `Observer<? super CAP#1>`):
/// `((t2) t).j(((t2) t).i(x))`, which javac accepts with an unchecked warning, the raw
/// receiver erasing the parameters.
fn raw_receiver(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Call {
        recv: Some(r),
        args,
        ..
    } = &e.kind
    else {
        return false;
    };
    if matches!(
        r.kind,
        ExprKind::This | ExprKind::Super | ExprKind::OuterSuper(_)
    ) {
        return false;
    }
    let Some(rt) = cx.sure_type(r) else {
        return false;
    };
    let wildcard_recv = match &rt {
        JType::Class { .. } => has_wildcard(&rt, 0),
        JType::TypeVar { owner, index, .. } => cx
            .with_typer(|t| t.var_bounds(*owner, *index))
            .is_some_and(|bs| bs.iter().any(|b| has_wildcard(b, 0))),
        _ => false,
    };
    if !wildcard_recv {
        return false;
    }
    let Some(ps) = params(cx, e) else {
        return false;
    };
    // A parameter containing a non-denotable wildcard capture (excluding a top-level
    // `? super X` with denotable `X`, which `fit` handles by casting the argument to `X`)
    // that the argument surely does not convert to while it converts to the parameter's
    // erasure.
    let clash = args.iter().zip(&ps).any(|(a, p)| {
        let Some(p) = p else {
            return false;
        };
        if denotable(p, 0) {
            return false;
        }
        if let JType::Wildcard(w) = p {
            if let JTypeArg::Super(x) = &**w {
                if generic(x)
                    && denotable(x, 0)
                    && vars_in_scope(cx, x, 0)
                    && cx.compatible(a, &cx.erasure(x), false) == Subtype::Yes
                {
                    return false;
                }
            }
        }
        cx.compatible(a, p, false) == Subtype::No
            && cx.compatible(a, &cx.erasure(p), false) == Subtype::Yes
    });
    if !clash {
        return false;
    }
    let raw = cx.erasure(&rt);
    if !matches!(raw, JType::Class { .. }) {
        return false;
    }
    if let ExprKind::Call { recv: Some(r), .. } = &mut e.kind {
        let old = walk::take_expr(r);
        walk::replace_expr(r, cast(raw, old));
    }
    true
}

/// Fits the operand slots of expression `e`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let mut changed = raw_receiver(cx, e);
    let call_params = match &e.kind {
        ExprKind::Call { .. } | ExprKind::New { .. } | ExprKind::ExternCall { .. } => params(cx, e),
        _ => None,
    };
    match &mut e.kind {
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            if let Some(t) = cx.sure_type(target) {
                changed |= fit(cx, value, &t, true);
            }
        }
        ExprKind::Call { args, .. }
        | ExprKind::New { args, .. }
        | ExprKind::ExternCall { args, .. } => {
            if let Some(ps) = call_params {
                for (a, p) in args.iter_mut().zip(&ps) {
                    if let Some(p) = p {
                        changed |= fit(cx, a, p, false);
                    }
                }
            }
        }
        ExprKind::NewArray {
            ty,
            init: Some(items),
            ..
        } => {
            if let Some(c) = ty.component().cloned() {
                for x in items.iter_mut() {
                    changed |= fit(cx, x, &c, true);
                }
            }
        }
        ExprKind::Unary {
            op: JUnOp::Not,
            e: x,
        } => changed |= boolean(cx, x),
        ExprKind::Binary {
            op: JBinOp::CondAnd | JBinOp::CondOr,
            l,
            r,
        } => {
            changed |= boolean(cx, l);
            changed |= boolean(cx, r);
        }
        ExprKind::Cond { c, .. } => changed |= boolean(cx, c),
        ExprKind::Cast { ty, e: x } => changed |= through_object(cx, ty, x),
        _ => {}
    }
    changed
}

/// Makes the reference cast of `x` to `ty` go through `Object` when javac rejects it as
/// inconvertible (JLS §5.5: two classes, neither an interface nor a subclass of the other),
/// `(Number) (Object) x`: the bytecode's `check-cast` (R8 or kotlinc typed `x` by a method
/// declared to return `Void` that never returns, for one) does exactly that check.
fn through_object(cx: &Cx<'_>, ty: &JType, x: &mut Expr) -> bool {
    let JType::Class { ty: t, .. } = ty else {
        return false;
    };
    let Some(JType::Class { ty: c, .. }) = cx.sure_type(x) else {
        return false;
    };
    let unrelated = cx.with_typer(|ty| {
        ty.is_interface(*t) == Some(false)
            && ty.is_interface(c) == Some(false)
            && ty.program().is_subtype(c, *t) == Subtype::No
            && ty.program().is_subtype(*t, c) == Subtype::No
    });
    if !unrelated {
        return false;
    }
    let object = JType::class(cx.program().object_type());
    let old = walk::take_expr(x);
    walk::replace_expr(x, cast(object, old));
    true
}

/// Fits the slots statements hold directly.
fn rewrite_stmts(cx: &Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let ret = cx.ret_type().cloned();
    crate::expr::util::rewrite_lists_in_context(stmts, &mut |list, in_lambda| {
        let mut changed = false;
        for s in list.iter_mut() {
            match s {
                Stmt::Declare {
                    local,
                    init: Some(e),
                } => {
                    if let Some(t) = cx.local_type(*local).cloned() {
                        changed |= fit(cx, e, &t, true);
                    }
                }
                Stmt::Return(Some(e)) if !in_lambda => {
                    if let Some(t) = ret.as_ref().filter(|t| !t.is_void()) {
                        changed |= fit(cx, e, t, true);
                    }
                }
                Stmt::If { cond, .. }
                | Stmt::While { cond, .. }
                | Stmt::DoWhile { cond, .. }
                | Stmt::For {
                    cond: Some(cond), ..
                } => changed |= boolean(cx, cond),
                Stmt::CtorCall {
                    kind,
                    ctor: Some(c),
                    args,
                    ..
                } => {
                    let class = cx.class.ty;
                    let ps = cx.with_typer(|t| {
                        let recv = match kind {
                            dexrs_ast::CtorKind::Super => t.super_type(class),
                            dexrs_ast::CtorKind::This => Some(t.this_type(class)),
                        }
                        .map(crate::typing::Typed::sure);
                        t.params_of(*c, InvokeKind::Direct, recv.as_ref(), &[], args)
                    });
                    if let Some((ps, varargs)) = ps.filter(|(p, _)| p.len() == args.len()) {
                        let n = ps.len();
                        for (i, (a, p)) in args.iter_mut().zip(&ps).enumerate() {
                            if p.sure && !(varargs && i + 1 == n) {
                                changed |= fit(cx, a, &p.ty, false);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        changed
    })
    .0
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let a = rewrite_code(
        unit,
        facts,
        fuel,
        |_| true,
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            let x = walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, e)).changed;
            let y = rewrite_stmts(cx, stmts);
            x | y
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, target| {
        let cx: &Cx<'_> = cx;
        let mut changed = walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, x)).changed;
        if let Some(t) = target {
            // A field initialiser is an assignment context; an enum constant's argument
            // an invocation context (no implicit narrowing of an `int` constant).
            let assign = !matches!(cx.owner, crate::expr::cx::Owner::EnumConstant);
            changed |= fit(cx, e, t, assign);
        }
        changed
    });
    a | b
}
