//! Legalise's overload clause: casts that make overload resolution pick the called method,
//! `null` arguments included (JLS §15.12.2).
//!
//! For a call, an instance creation or a `this(..)`/`super(..)` call, the overload set
//! ([`candidates`]) is checked against the printed argument types: when another candidate
//! of the same arity is applicable in the phase the called method needs (strict before
//! loose) and the called method is not more specific than it, or the called method does
//! not look applicable at all while another one does, every argument whose type differs
//! from the called method's parameter type is cast to that type. With every argument typed
//! exactly as its parameter, the called method is applicable by strict invocation and more
//! specific than every other candidate applicable by it. The cast type is the parameter
//! type seen through the receiver when it is decided and can be written (no capture of a
//! wildcard), its erasure otherwise; a parameter whose type mentions the called method's own
//! type variables (without explicit type arguments) is always compared with and cast to its
//! erasure, since the type seen would be inferred from the very arguments being checked
//! (`<T> m(T)` next to `m(String)`: the argument `"s"` would look exactly typed as `T`
//! inferred `String`, and javac would bind `m(String)`). The overload set is the one the
//! printed call searches: the receiver's static type's methods as well as the reference's
//! class's ([`searched_class`]). A call of a variable-arity method keeps its array
//! argument; a lambda or method reference is cast like any other argument (a cast gives it
//! its target type).

use dexrs_ast::{CtorKind, Expr, ExprKind, JType, JTypeArg, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, MethodId, TypeId};

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::overload::{
    OverloadSet, arg_types, candidates, extern_candidates, key_of, key_of_descriptor,
    more_specific, phase,
};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::typing::{Typed, same_type};
use crate::walk;

/// Whether `t` can be written as a cast target: no wildcard used as a type anywhere.
fn denotable(t: &JType, depth: usize) -> bool {
    if depth > 64 {
        return false;
    }
    match t {
        JType::Wildcard(_) | JType::Null => false,
        JType::Array(c) => denotable(c, depth + 1),
        JType::Class { args, outer, .. } => {
            outer.as_deref().is_none_or(|o| denotable(o, depth + 1))
                && args.iter().all(|a| match a {
                    JTypeArg::Any => true,
                    JTypeArg::Type(x) | JTypeArg::Extends(x) | JTypeArg::Super(x) => {
                        denotable(x, depth + 1)
                    }
                })
        }
        JType::Intersection(parts) => parts.iter().all(|p| denotable(p, depth + 1)),
        JType::Prim(_) | JType::TypeVar { .. } => true,
    }
}

/// The casts a call of `m` (arity `args.len()`) needs: for each argument, the type to
/// cast it to, or `None`.
fn needed(
    cx: &Cx<'_>,
    m: MethodId,
    kind: InvokeKind,
    recv: Option<&Typed>,
    searched: Option<TypeId>,
    type_args: &[JType],
    args: &[Expr],
) -> Option<Vec<Option<JType>>> {
    // A set the program describes only in part still names the rivals it knows.
    let found = candidates(cx, m, searched)?;
    let own_key = key_of(cx, m)?;
    // The parameter types seen through the receiver, else the erasures; a parameter typed
    // by the method's own (inferred) type variables, always the erasure.
    let seen = || cx.with_typer(|t| t.params_of(m, kind, recv, type_args, args));
    let inferred = || {
        if type_args.is_empty() {
            cx.with_typer(|t| t.params_with_method_vars(m, kind))
        } else {
            None
        }
    };
    casts_for(cx, &found, &own_key, seen, inferred, args)
}

/// The casts a call needs whose overload set is `found`, the called method's key
/// `own_key`: for each argument, the type to cast it to, or `None`. `seen` gives the
/// parameter types seen through the receiver, `inferred` which of them mention the called
/// method's own type variables; both are asked only when a cast is needed.
fn casts_for(
    cx: &Cx<'_>,
    found: &OverloadSet,
    own_key: &str,
    seen: impl FnOnce() -> Option<(Vec<Typed>, bool)>,
    inferred: impl FnOnce() -> Option<Vec<bool>>,
    args: &[Expr],
) -> Option<Vec<Option<JType>>> {
    let set = &found.0;
    let n = args.len();
    let own = set.iter().find(|c| &*c.key == own_key)?;
    if own.params.len() != n {
        // A pass changed the arity (a dropped outer instance): the set no longer says
        // anything about the printed call.
        return None;
    }
    let rivals: Vec<_> = set
        .iter()
        .filter(|c| &*c.key != own_key && c.params.len() == n)
        .collect();
    let var_rivals = set.iter().any(|c| &*c.key != own_key && c.varargs);
    if rivals.is_empty() && !var_rivals {
        return None;
    }
    let types = arg_types(cx, args);
    let own_phase = phase(cx, &own.params, &types);
    let ambiguous = match own_phase {
        Some(p) => rivals.iter().any(|c| {
            phase(cx, &c.params, &types).is_some_and(|q| q <= p)
                && !more_specific(cx, &own.params, &c.params)
        }),
        None => true,
    };
    if !ambiguous {
        return None;
    }
    let seen = seen().filter(|(p, _)| p.len() == n);
    let inferred = inferred().filter(|v| v.len() == n);
    let mut out = Vec::with_capacity(n);
    for (i, (a, (at, sure))) in args.iter().zip(&types).enumerate() {
        let erased = own.params.get(i).cloned().flatten();
        let by_args = inferred
            .as_ref()
            .is_some_and(|v| v.get(i).copied().unwrap_or(true));
        let generic = seen
            .as_ref()
            .and_then(|(p, _)| p.get(i))
            .filter(|p| !by_args && p.sure && denotable(&p.ty, 0))
            .map(|p| p.ty.clone());
        let Some(target) = generic.or(erased) else {
            out.push(None);
            continue;
        };
        let already = *sure
            && same_type(at, &target)
            && !matches!(a.kind, ExprKind::Lit(dexrs_ast::Literal::Null));
        let is_cast_to = matches!(&a.kind, ExprKind::Cast { ty, .. } if same_type(ty, &target));
        out.push((!already && !is_cast_to).then_some(target));
    }
    Some(out)
}

/// Applies `casts` to `args`.
fn apply(args: &mut [Expr], casts: Vec<Option<JType>>) -> bool {
    let mut changed = false;
    for (a, c) in args.iter_mut().zip(casts) {
        if let Some(t) = c {
            let old = walk::take_expr(a);
            walk::replace_expr(a, cast(t, old));
            changed = true;
        }
    }
    changed
}

/// Casts the arguments of call or creation `e` when its overload set needs them.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let casts = match &e.kind {
        ExprKind::Call {
            recv,
            target,
            kind,
            type_args,
            args,
        } => {
            let Some(m) = target.method() else {
                return false;
            };
            if args.is_empty() {
                return false;
            }
            let r = recv
                .as_deref()
                .map(|r| cx.with_typer(|t| t.call_receiver(r, m)));
            // The class the printed call searches, from the receiver's type just found.
            let searched = match recv.as_deref() {
                Some(x) if matches!(x.kind, ExprKind::Super | ExprKind::OuterSuper(_)) => None,
                Some(_) => r
                    .as_ref()
                    .filter(|t| t.sure)
                    .and_then(|t| cx.erased_class(&t.ty)),
                None if *kind == InvokeKind::Static => None,
                None => Some(cx.class.ty),
            };
            needed(cx, m, *kind, r.as_ref(), searched, type_args, args)
        }
        ExprKind::New {
            ctor: Some(c),
            args,
            ty,
            ..
        } => {
            if args.is_empty() {
                return false;
            }
            let r = Typed::sure(ty.clone());
            needed(
                cx,
                *c,
                InvokeKind::Direct,
                Some(&r),
                ty.class_id(),
                &[],
                args,
            )
        }
        // An extern call's overloads are those of the class and name it names, its own
        // key its descriptor's (`docs/DEOBF.md` §2.2).
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            kind,
            recv,
            args,
            ..
        } => {
            if args.is_empty() {
                return false;
            }
            let r = recv
                .as_deref()
                .map(|r| cx.with_typer(|t| t.extern_receiver(r, *class)));
            let searched = match recv.as_deref() {
                Some(x) if matches!(x.kind, ExprKind::Super | ExprKind::OuterSuper(_)) => None,
                Some(_) => r
                    .as_ref()
                    .filter(|t| t.sure)
                    .and_then(|t| cx.erased_class(&t.ty)),
                None if *kind == InvokeKind::Static => None,
                None => Some(cx.class.ty),
            };
            let (Some(found), Some(own_key)) = (
                extern_candidates(cx, *class, name, searched),
                key_of_descriptor(descriptor),
            ) else {
                return false;
            };
            let seen =
                || cx.with_typer(|t| t.extern_params(*class, name, descriptor, *kind, r.as_ref()));
            casts_for(cx, &found, &own_key, seen, || None, args)
        }
        _ => None,
    };
    let Some(casts) = casts else {
        return false;
    };
    match &mut e.kind {
        ExprKind::Call { args, .. }
        | ExprKind::New { args, .. }
        | ExprKind::ExternCall { args, .. } => apply(args, casts),
        _ => false,
    }
}

/// Casts the arguments of `this(..)` / `super(..)` calls.
fn rewrite_ctor_calls(cx: &Cx<'_>, stmts: &mut [Stmt]) -> bool {
    let class = cx.class.ty;
    let mut changed = false;
    for s in stmts.iter_mut() {
        let Stmt::CtorCall {
            kind,
            ctor: Some(c),
            args,
            ..
        } = s
        else {
            continue;
        };
        if args.is_empty() {
            continue;
        }
        let recv = cx.with_typer(|t| match kind {
            CtorKind::Super => t.super_type(class).map(Typed::sure),
            CtorKind::This => Some(Typed::sure(t.this_type(class))),
        });
        // The class whose constructors the call searches.
        let searched = match kind {
            CtorKind::Super => recv.as_ref().and_then(|r| r.ty.class_id()),
            CtorKind::This => Some(class),
        };
        if let Some(casts) = needed(
            cx,
            *c,
            InvokeKind::Direct,
            recv.as_ref(),
            searched,
            &[],
            args,
        ) {
            changed |= apply(args, casts);
        }
    }
    changed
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
            let y = rewrite_ctor_calls(cx, stmts);
            x | y
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
        let cx: &Cx<'_> = cx;
        walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, x)).changed
    });
    a | b
}

#[cfg(test)]
mod tests {
    use super::denotable;
    use dexrs_ast::{JType, JTypeArg};
    use dexrs_model::TypeId;

    #[test]
    fn captures_cannot_be_cast_targets() {
        let list = TypeId(1);
        let string = JType::class(TypeId(2));
        assert!(denotable(
            &JType::generic(list, vec![JTypeArg::Extends(string.clone())]),
            0
        ));
        let capture = JType::Wildcard(Box::new(JTypeArg::Extends(string)));
        assert!(!denotable(&capture, 0));
        assert!(!denotable(
            &JType::generic(list, vec![JTypeArg::Type(capture)]),
            0
        ));
        assert!(!denotable(&JType::Null, 0));
    }
}
