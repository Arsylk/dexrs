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

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Prim, Subtype};

use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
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
    let JType::Prim(t) = target else {
        return false;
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

/// Fits a boolean operand slot.
fn boolean(cx: &Cx<'_>, slot: &mut Expr) -> bool {
    fit(cx, slot, &JType::BOOLEAN, true)
}

/// The parameter types (decided ones) of the call or creation `e`.
fn params(cx: &Cx<'_>, e: &Expr) -> Option<Vec<Option<JType>>> {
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
    if ps.len() != args.len() {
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

/// Fits the operand slots of expression `e`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let call_params = match &e.kind {
        ExprKind::Call { .. } | ExprKind::New { .. } => params(cx, e),
        _ => None,
    };
    let mut changed = false;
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
        ExprKind::Call { args, .. } | ExprKind::New { args, .. } => {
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
        _ => {}
    }
    changed
}

/// Fits the slots statements hold directly.
fn rewrite_stmts(cx: &Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let ret = cx.method().map(|m| m.ret.clone());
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
    let a = rewrite_methods(
        unit,
        facts,
        fuel,
        |_| true,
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
            changed |= fit(cx, e, t, true);
        }
        changed
    });
    a | b
}
