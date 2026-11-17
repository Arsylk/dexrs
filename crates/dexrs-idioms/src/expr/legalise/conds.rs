//! Conditionals over two boxes: a conditional expression whose branches are of two different
//! reference types that both unbox to numeric types (`Integer` and `Long`, `Byte` and
//! `Short`, `Integer` and `Character`) is a numeric conditional (JLS §15.25): binary numeric
//! promotion unboxes the branch taken and boxes the result again, an object of another
//! class, and a `null` branch throws `NullPointerException`. The structurer builds a
//! conditional from a two-way phi of references, which moves a reference and converts
//! nothing; such a conditional's own type is the type of the variable it stands for, a
//! reference type. When it is one that no box is (`Number`, `Object`, `Comparable<..>`), the
//! first branch is cast to it, `z ? (Number) obj : num`: the cast operand is no longer
//! convertible to a numeric type, so the conditional is a reference conditional whose value
//! is the reference of the branch taken, as in the bytecode. A conditional of primitive
//! type (or of a box type) unboxes in the bytecode too, and is left alone.

use dexrs_ast::{Expr, ExprKind, JType, Literal, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::typing::same_type;
use crate::walk;

/// Whether `e` is a conditional of a reference type with two branches that may be boxes:
/// the cheap test (no typing) that picks the bodies and the expressions to look at.
fn candidate(e: &Expr) -> bool {
    let ExprKind::Cond { t, e: f, .. } = &e.kind else {
        return false;
    };
    let null = |x: &Expr| matches!(x.kind, ExprKind::Lit(Literal::Null));
    e.ty.is_reference() && !matches!(e.ty, JType::Null) && !null(t) && !null(f)
}

/// Casts the first branch of conditional `e` to the conditional's type when its branches are
/// two different numeric boxes (see the module documentation).
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    if !candidate(e) || cx.out_of_fuel() || cx.unboxed(&e.ty).is_some() {
        return false;
    }
    let ExprKind::Cond { t, e: f, .. } = &e.kind else {
        return false;
    };
    let numeric = |x: &JType| cx.unboxed(x).is_some_and(|p| p != Prim::Boolean);
    let (Some(a), Some(b)) = (cx.sure_type(t), cx.sure_type(f)) else {
        return false;
    };
    if !a.is_reference() || !b.is_reference() || same_type(&a, &b) || !numeric(&a) || !numeric(&b) {
        return false;
    }
    let ty = e.ty.clone();
    let ExprKind::Cond { t, .. } = &mut e.kind else {
        return false;
    };
    let old = walk::take_expr(t);
    walk::replace_expr(t, cast(ty, old));
    true
}

/// Runs the clause over every body, the helpers [`rewrites_synth`](super::rewrites_synth)
/// names, and the initialisers.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let a = rewrite_code(
        unit,
        facts,
        fuel,
        |m| walk::any_expr(&m.body.stmts, candidate),
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_exprs(stmts, |e| rewrite_expr(cx, e)).changed
        },
    );
    let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
        let cx: &Cx<'_> = cx;
        walk::rewrite_expr_tree(e, |x| rewrite_expr(cx, x)).changed
    });
    a | b
}
