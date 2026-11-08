//! The boxing pass: `Integer.valueOf(x)`, `x.intValue()` and the like are the conversions
//! Java inserts by itself (`docs/DECOMPILE.md` §8, JLS §5.1.7, §5.1.8).
//!
//! A box call is dropped where its value meets a reference type the box class converts
//! to (an assignment, an initialiser, a `return`, an argument, an array element), its
//! operand being exactly the box's primitive; an unbox call where its value meets a
//! primitive type the box's primitive widens to, or a numeric, boolean or index operand,
//! its receiver being exactly the box class. An argument changes only when the method has
//! no other overload that could take it, `==` and `!=` lose an unboxing only against a
//! primitive operand, and `+` only when no operand is a `String`. Nothing changes as a
//! branch of a conditional expression, whose type the change could alter.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{InvokeKind, Prim, Subtype};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
use crate::expr::overload::{has_rival, searched_class};
use crate::expr::util::{as_call, method_is, prim_desc, prim_name, prim_of_box, type_desc};
use crate::facts::UnitFacts;
use crate::typing::{Typed, widens_prim};
use crate::walk;

/// Box and unbox calls Java would insert itself.
pub(crate) struct Boxing;

/// The primitive and operand of a box call `Box.valueOf(x)`.
pub(crate) fn box_call<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(Prim, &'e Expr)> {
    let ExprKind::Call {
        recv: None,
        kind: InvokeKind::Static,
        ..
    } = &e.kind
    else {
        return None;
    };
    let (m, _, [x]) = as_call(e)? else {
        return None;
    };
    let symbols = cx.symbols();
    let class = symbols.get_method(m)?.class;
    let class_desc = type_desc(symbols, class)?;
    let p = prim_of_box(class_desc)?;
    method_is(symbols, m, "valueOf", &[prim_desc(p)], class_desc).then_some((p, x))
}

/// The primitive and receiver of an unbox call `x.intValue()` on a receiver whose type
/// is exactly the box class.
pub(crate) fn unbox_call<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(Prim, &'e Expr)> {
    let (m, Some(recv), []) = as_call(e)? else {
        return None;
    };
    let symbols = cx.symbols();
    let class = symbols.get_method(m)?.class;
    let p = prim_of_box(type_desc(symbols, class)?)?;
    let name = format!("{}Value", prim_name(p));
    if !method_is(symbols, m, &name, &[], prim_desc(p)) {
        return None;
    }
    let t = cx.sure_type(recv)?;
    matches!(&t, JType::Class { ty, .. } if Some(*ty) == cx.box_of(p)).then_some((p, recv))
}

/// Whether `e` has the shape of a box call `X.valueOf(x)` or an unbox call `x.xValue()` of
/// a box class, without typing its receiver: the cheap test before a call's overload set is
/// looked at.
fn conversion_shape(cx: &Cx<'_>, e: &Expr) -> bool {
    if box_call(cx, e).is_some() {
        return true;
    }
    let Some((m, Some(_), [])) = as_call(e) else {
        return false;
    };
    let symbols = cx.symbols();
    symbols
        .get_method(m)
        .and_then(|s| type_desc(symbols, s.class))
        .and_then(prim_of_box)
        .is_some_and(|p| {
            method_is(
                symbols,
                m,
                &format!("{}Value", prim_name(p)),
                &[],
                prim_desc(p),
            )
        })
}

/// What a slot requires of the value in it.
#[derive(Clone, Copy, Debug)]
enum Want<'t> {
    /// A value of this type (assignment or invocation context).
    Type(&'t JType),
    /// A numeric or boolean operand, or an array index.
    Operand,
}

/// Drops the box or unbox call in `slot` when `want` makes Java insert it.
fn strip(cx: &Cx<'_>, slot: &mut Expr, want: Want<'_>) -> bool {
    if let Some((p, x)) = box_call(cx, slot) {
        let Want::Type(t) = want else {
            return false;
        };
        if !t.is_reference() || cx.sure_type(x) != Some(JType::Prim(p)) {
            return false;
        }
        let Some(b) = cx.box_of(p) else {
            return false;
        };
        if cx.subtype(&JType::class(b), t) != Subtype::Yes {
            return false;
        }
        let x = x.clone();
        walk::replace_expr(slot, x);
        return true;
    }
    if let Some((p, recv)) = unbox_call(cx, slot) {
        let ok = match want {
            Want::Type(JType::Prim(q)) => widens_prim(p, *q),
            Want::Type(_) => false,
            Want::Operand => true,
        };
        if !ok {
            return false;
        }
        let recv = recv.clone();
        walk::replace_expr(slot, recv);
        return true;
    }
    false
}

/// Whether `e` is typed (surely) as a primitive.
fn primitive(t: &Typed) -> bool {
    t.sure && t.ty.is_primitive()
}

/// The parameter types of a call's arguments, when the call's overload set leaves no room
/// for another method to take a changed argument.
fn arg_targets(cx: &Cx<'_>, e: &Expr) -> Option<Vec<JType>> {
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
    if has_rival(cx, m, searched_class(cx, e), args.len())? {
        return None;
    }
    let (params, varargs) = cx.with_typer(|t| {
        let r = recv.map(|r| t.call_receiver(r, m));
        t.params_of(m, kind, r.as_ref(), type_args, args)
    })?;
    if varargs || params.len() != args.len() || params.iter().any(|p| !p.sure) {
        return None;
    }
    Some(params.into_iter().map(|p| p.ty).collect())
}

/// Rewrites the operand slots of expression `e` (its operands were rewritten already).
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let mut changed = false;
    let targets = match &e.kind {
        ExprKind::Call { args, .. } | ExprKind::New { args, .. }
            if args.iter().any(|a| conversion_shape(cx, a)) =>
        {
            arg_targets(cx, e)
        }
        _ => None,
    };
    match &mut e.kind {
        ExprKind::Binary { op, l, r } => {
            let op = *op;
            if matches!(op, JBinOp::Eq | JBinOp::Ne) {
                // Unboxing one side only, against a primitive, keeps a numeric comparison.
                if primitive(&cx.typed(r)) {
                    changed |= strip(cx, l, Want::Operand);
                } else if primitive(&cx.typed(l)) {
                    changed |= strip(cx, r, Want::Operand);
                }
            } else if op == JBinOp::Add {
                let lt = cx.typed(l);
                let rt = cx.typed(r);
                if lt.sure && rt.sure && !cx.is_string(&lt.ty) && !cx.is_string(&rt.ty) {
                    changed |= strip(cx, l, Want::Operand);
                    changed |= strip(cx, r, Want::Operand);
                }
            } else if op.is_arithmetic()
                || op.is_shift()
                || op.is_bitwise()
                || op.is_comparison()
                || matches!(op, JBinOp::CondAnd | JBinOp::CondOr)
            {
                changed |= strip(cx, l, Want::Operand);
                changed |= strip(cx, r, Want::Operand);
            }
        }
        ExprKind::Unary { op, e: x } if !op.is_increment() => {
            if matches!(op, JUnOp::Neg | JUnOp::Plus | JUnOp::BitNot | JUnOp::Not) {
                changed |= strip(cx, x, Want::Operand);
            }
        }
        ExprKind::Cond { c, .. } => changed |= strip(cx, c, Want::Operand),
        ExprKind::ArrayIndex { idx, .. } => changed |= strip(cx, idx, Want::Operand),
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            if let Some(t) = cx.sure_type(target) {
                changed |= strip(cx, value, Want::Type(&t));
            }
        }
        ExprKind::Call { args, .. } | ExprKind::New { args, .. } => {
            if let Some(targets) = targets {
                for (a, t) in args.iter_mut().zip(&targets) {
                    changed |= strip(cx, a, Want::Type(t));
                }
            }
        }
        ExprKind::NewArray { ty, dims, init } => {
            for d in dims.iter_mut() {
                changed |= strip(cx, d, Want::Operand);
            }
            if let (Some(c), Some(items)) = (ty.component().cloned(), init) {
                for x in items.iter_mut() {
                    changed |= strip(cx, x, Want::Type(&c));
                }
            }
        }
        _ => {}
    }
    changed
}

/// Rewrites the slots statements hold directly: initialisers, returns, conditions and
/// switch subjects.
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
                        changed |= strip(cx, e, Want::Type(&t));
                    }
                }
                Stmt::Return(Some(e)) if !in_lambda => {
                    if let Some(t) = ret.as_ref().filter(|t| !t.is_void()) {
                        changed |= strip(cx, e, Want::Type(t));
                    }
                }
                Stmt::If { cond, .. }
                | Stmt::While { cond, .. }
                | Stmt::DoWhile { cond, .. }
                | Stmt::For {
                    cond: Some(cond), ..
                } => changed |= strip(cx, cond, Want::Operand),
                Stmt::Switch { subject, .. } => changed |= strip(cx, subject, Want::Operand),
                _ => {}
            }
        }
        changed
    })
    .0
}

/// Whether `stmts` holds a call that could be a box or unbox call.
fn has_candidate(stmts: &[Stmt]) -> bool {
    !walk::find_exprs(stmts, |e| {
        matches!(&e.kind, ExprKind::Call { args, recv, .. } if args.len() + usize::from(recv.is_some()) == 1)
    })
    .items
    .is_empty()
}

impl Pass for Boxing {
    fn name(&self) -> &'static str {
        "boxing"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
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
                changed |= strip(cx, e, Want::Type(t));
            }
            changed
        });
        a | b
    }
}
