//! The negations pass, comparison forms (`docs/DECOMPILE.md` §8.1): `!(a == b)` is
//! `a != b` and `!(a != b)` is `a == b` for every type; `!(a < b)` is `a >= b` (and the
//! other three) only when both operands are integral or `char` (or their boxes, which
//! unboxing turns into such values in both forms).
//!
//! `==` and `!=` are exact negations of each other for every type, NaN included; the
//! floating-point `<`, `<=`, `>` and `>=` are not (every one of them is false against NaN),
//! so their negations keep `!( )`. Each rewrite removes a `!`, so the pass terminates.

use dexrs_ast::{Expr, ExprKind, JBinOp, JUnOp, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::walk;

/// `!(a == b)` to `a != b`, `!(a < b)` to `a >= b` over integral operands.
pub(crate) struct Negations;

/// The primitive `e` surely has, or unboxes to.
pub(super) fn numeric_prim(cx: &Cx<'_>, e: &Expr) -> Option<Prim> {
    let t = cx.typed(e);
    if !t.sure {
        return None;
    }
    cx.unboxed(&t.ty)
}

/// Whether `e` surely has an integral or `char` type, or the box of one.
fn integral(cx: &Cx<'_>, e: &Expr) -> bool {
    matches!(
        numeric_prim(cx, e),
        Some(Prim::Byte | Prim::Short | Prim::Char | Prim::Int | Prim::Long)
    )
}

/// The comparison that is the negation of `op`, when the operands allow it.
fn negated(cx: &Cx<'_>, op: JBinOp, l: &Expr, r: &Expr) -> Option<JBinOp> {
    let flip = match op {
        JBinOp::Eq => return Some(JBinOp::Ne),
        JBinOp::Ne => return Some(JBinOp::Eq),
        JBinOp::Lt => JBinOp::Ge,
        JBinOp::Ge => JBinOp::Lt,
        JBinOp::Gt => JBinOp::Le,
        JBinOp::Le => JBinOp::Gt,
        _ => return None,
    };
    (integral(cx, l) && integral(cx, r)).then_some(flip)
}

/// The rewrite of `e` itself (its operands were rewritten already).
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Unary {
        op: JUnOp::Not,
        e: inner,
    } = &mut e.kind
    else {
        return false;
    };
    let ExprKind::Binary { op, l, r } = &inner.kind else {
        return false;
    };
    let Some(flip) = negated(cx, *op, l, r) else {
        return false;
    };
    let mut cmp = walk::take_expr(inner);
    if let ExprKind::Binary { op, .. } = &mut cmp.kind {
        *op = flip;
    }
    walk::replace_expr(e, cmp);
    true
}

/// Whether `e` has the shape the pass rewrites, without typing.
fn shape(e: &Expr) -> bool {
    matches!(
        &e.kind,
        ExprKind::Unary { op: JUnOp::Not, e: inner }
            if matches!(&inner.kind, ExprKind::Binary { op, .. } if op.is_comparison())
    )
}

/// Whether `stmts` holds an expression of a shape the pass rewrites.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, shape)
}

impl Pass for Negations {
    fn name(&self) -> &'static str {
        "negations"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |s| crate::expr::rewrites_synth(s) && has_candidate(&s.body.stmts),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                walk::rewrite_exprs(stmts, |e| rewrite(cx, e)).changed
            },
        );
        let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
            let cx: &Cx<'_> = cx;
            let mut found = false;
            let _ = walk::for_each_expr_in(e, &mut |x| found |= shape(x));
            found && walk::rewrite_expr_tree(e, |x| rewrite(cx, x)).changed
        });
        a | b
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
