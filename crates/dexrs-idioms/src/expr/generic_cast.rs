//! The generic casts pass: a cast whose target is the erasure of the generic type
//! [`java_type`](crate::java_type) already gives its operand is the checkcast javac inserts
//! for a generic member's value, which javac inserts again (`docs/DECOMPILE.md` §8).
//!
//! The operand's type must be decided by the rules (a member's declared type from a
//! signature, seen through a receiver whose printed type carries the type arguments), and
//! the cast goes only where its absence cannot change what the code means: as a receiver
//! (the member found is the same; a call's arguments must still fit the parameters seen
//! through the new receiver), or as the value of an assignment, initialiser, `return` or
//! argument that already fits its target without it (an argument only when the method has
//! no other overload of that arity). A statement whose check
//! ([`check_expr`](crate::check_expr)) passed before and fails after keeps its casts.

use dexrs_ast::{Expr, ExprKind, JType, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Subtype};

use crate::check::check_expr_with_fuel;
use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::overload::{has_rival, searched_class};
use crate::facts::UnitFacts;
use crate::typing::same_type;
use crate::walk::{self, PartMut};

/// Erasure casts of generic values that javac inserts by itself.
pub(crate) struct GenericCasts;

/// The operand of `e` when `e` is a cast to the erasure of its operand's (decided) type.
fn erasure_cast<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<&'e Expr> {
    let ExprKind::Cast { ty, e: x } = &e.kind else {
        return None;
    };
    if !ty.is_reference() || matches!(x.kind, ExprKind::Lit(_)) {
        return None;
    }
    let g = cx.sure_type(x)?;
    if !g.is_reference() || matches!(g, JType::Null | JType::Wildcard(_)) {
        return None;
    }
    same_type(&cx.erasure(&g), ty).then_some(&**x)
}

/// Drops a cast in `slot` that only restates the erasure of what its operand already is,
/// when `fits` accepts the operand.
fn drop_if(cx: &Cx<'_>, slot: &mut Expr, fits: impl Fn(&Expr) -> bool) -> bool {
    let Some(x) = erasure_cast(cx, slot) else {
        return false;
    };
    if !fits(x) {
        return false;
    }
    let x = x.clone();
    walk::replace_expr(slot, x);
    true
}

/// Whether the arguments of a call of `m` on receiver `recv` all fit the parameters seen
/// through that receiver.
fn args_fit(
    cx: &Cx<'_>,
    m: dexrs_model::MethodId,
    kind: InvokeKind,
    recv: &Expr,
    e: &Expr,
) -> bool {
    let ExprKind::Call {
        type_args, args, ..
    } = &e.kind
    else {
        return false;
    };
    let Some((params, varargs)) = cx.with_typer(|t| {
        let r = t.call_receiver(recv, m);
        t.params_of(m, kind, Some(&r), type_args, args)
    }) else {
        return false;
    };
    !varargs
        && params.len() == args.len()
        && params
            .iter()
            .zip(args)
            .all(|(p, a)| p.sure && cx.compatible(a, &p.ty, false) == Subtype::Yes)
}

/// Whether `e` is a cast to exactly the (decided) type its operand already has.
fn identity_cast(cx: &Cx<'_>, e: &Expr) -> bool {
    let ExprKind::Cast { ty, e: x } = &e.kind else {
        return false;
    };
    !matches!(
        x.kind,
        ExprKind::Lit(_) | ExprKind::Lambda { .. } | ExprKind::MethodRef { .. }
    ) && cx.sure_type(x).is_some_and(|t| same_type(&t, ty))
}

/// Drops the casts among the operands of `e` that restate their operand's type.
fn drop_identity(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let mut changed = false;
    walk::expr_parts_mut(e, &mut |p| {
        if let PartMut::Expr(slot) = p {
            if identity_cast(cx, slot) {
                if let ExprKind::Cast { e: x, .. } = &slot.kind {
                    let x = (**x).clone();
                    walk::replace_expr(slot, x);
                    changed = true;
                }
            }
        }
    });
    changed
}

/// Rewrites the cast operands of `e`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    if drop_identity(cx, e) {
        return true;
    }
    // A call's receiver: try the call without the cast, then keep it if its arguments
    // still fit.
    if let ExprKind::Call {
        recv: Some(r),
        target,
        kind,
        ..
    } = &e.kind
    {
        if !matches!(kind, InvokeKind::Static | InvokeKind::Super) {
            if let (Some(m), Some(x)) = (target.method(), erasure_cast(cx, r)) {
                let kind = *kind;
                let mut trial = e.clone();
                if let ExprKind::Call { recv: Some(r2), .. } = &mut trial.kind {
                    **r2 = x.clone();
                }
                if let ExprKind::Call { recv: Some(r2), .. } = &trial.kind {
                    if args_fit(cx, m, kind, r2, &trial) {
                        *e = trial;
                        return true;
                    }
                }
            }
        }
    }
    match &mut e.kind {
        ExprKind::Field { obj: Some(o), .. } => drop_if(cx, o, |_| true),
        ExprKind::ArrayIndex { arr, .. } => drop_if(cx, arr, |_| true),
        ExprKind::ArrayLength(a) => drop_if(cx, a, |_| true),
        ExprKind::Assign {
            target,
            op: None,
            value,
        } if matches!(value.kind, ExprKind::Cast { .. }) => match cx.sure_type(target) {
            Some(t) => drop_if(cx, value, |x| cx.compatible(x, &t, true) == Subtype::Yes),
            None => false,
        },
        _ => false,
    }
}

/// Drops casts of call arguments (the method having no rival overload).
fn rewrite_args(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Call {
        recv,
        target,
        kind,
        type_args,
        args,
    } = &e.kind
    else {
        return false;
    };
    let Some(m) = target.method() else {
        return false;
    };
    if !args.iter().any(|a| erasure_cast(cx, a).is_some()) {
        return false;
    }
    if has_rival(cx, m, searched_class(cx, e), args.len()) != Some(false) {
        return false;
    }
    let kind = *kind;
    let Some((params, varargs)) = cx.with_typer(|t| {
        let r = recv.as_deref().map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    }) else {
        return false;
    };
    if varargs || params.len() != args.len() {
        return false;
    }
    let ExprKind::Call { args, .. } = &mut e.kind else {
        return false;
    };
    let mut changed = false;
    for (a, p) in args.iter_mut().zip(&params) {
        if p.sure {
            changed |= drop_if(cx, a, |x| cx.compatible(x, &p.ty, false) == Subtype::Yes);
        }
    }
    changed
}

/// The target type of statement `s`'s own expression, when it has one (a `return` in a
/// lambda's body has its lambda's, which is not known here).
fn target_of(cx: &Cx<'_>, s: &Stmt, in_lambda: bool) -> Option<JType> {
    match s {
        Stmt::Declare { local, .. } => cx.local_type(*local).cloned(),
        Stmt::Return(Some(_)) if !in_lambda => {
            cx.method().map(|m| m.ret.clone()).filter(|t| !t.is_void())
        }
        _ => None,
    }
}

/// Whether `e` passes the check, with `target` the type it must fit.
fn passes(cx: &Cx<'_>, e: &Expr, target: Option<&JType>) -> bool {
    let scope = cx.scope();
    let nodes = walk::for_each_expr_in(e, &mut |_| {}).nodes;
    let mut fuel = Fuel::new(crate::typing::default_steps(nodes));
    check_expr_with_fuel(e, target, &scope, &mut fuel).is_ok()
}

/// Rewrites the expressions statement `s` holds directly, each on a copy that replaces it
/// unless it fails the check the original passed.
fn rewrite_stmt(cx: &Cx<'_>, s: &mut Stmt, in_lambda: bool) -> bool {
    let mut has_cast = false;
    s.for_each_expr(|e| {
        walk::for_each_expr_in(e, &mut |x| {
            has_cast |= matches!(x.kind, ExprKind::Cast { .. });
        });
    });
    if !has_cast {
        return false;
    }
    let target = target_of(cx, s, in_lambda);
    let own_target =
        matches!(s, Stmt::Declare { .. }) || (!in_lambda && matches!(s, Stmt::Return(_)));
    let mut changed = false;
    walk::stmt_parts_mut(s, &mut |p| {
        let PartMut::Expr(e) = p else {
            return;
        };
        let t = if own_target { target.as_ref() } else { None };
        let mut trial = e.clone();
        let mut any =
            walk::rewrite_expr_tree(&mut trial, |x| rewrite_expr(cx, x) | rewrite_args(cx, x))
                .changed;
        if let Some(t) = t {
            any |= drop_if(cx, &mut trial, |x| {
                cx.compatible(x, t, true) == Subtype::Yes
            });
        }
        if any && (passes(cx, &trial, t) || !passes(cx, e, t)) {
            *e = trial;
            changed = true;
        }
    });
    changed
}

impl Pass for GenericCasts {
    fn name(&self) -> &'static str {
        "generic casts"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| walk::any_expr(&m.body.stmts, |e| matches!(e.kind, ExprKind::Cast { .. })),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                crate::expr::util::rewrite_lists_in_context(stmts, &mut |list, in_lambda| {
                    let mut changed = false;
                    for s in list.iter_mut() {
                        changed |= rewrite_stmt(cx, s, in_lambda);
                    }
                    changed
                })
                .0
            },
        )
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}
