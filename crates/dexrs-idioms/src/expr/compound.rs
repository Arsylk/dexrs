//! The compound assignment pass: `x = x op y` is `x op= y`, and `x = x + 1` as a statement is
//! `x++` (`docs/DECOMPILE.md` §8).
//!
//! `x op= y` means `x = (T) (x op y)` with `T` the variable's type (JLS §15.26.2), so the
//! rewrite is right when the assignment's value is `x op y` of type `T` itself (or, for a
//! box variable, of the box's primitive, or a `String` concatenation into a `String`), or is
//! `(T) (x op y)` with `T` the variable's primitive type: the implicit narrowing then gives
//! the same value. The variable is a local, a static field, a field of `this` or of a local,
//! or an element `a[i]` with `a` and `i` locals, `this` or literals, so that evaluating it
//! once instead of twice changes nothing.

use dexrs_ast::{Expr, ExprKind, JBinOp, JType, JUnOp, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::util::is_pure;
use crate::facts::UnitFacts;
use crate::typing::same_type;
use crate::walk;

/// `x = x op y` to `x op= y`, `x += 1` statements to `x++`.
pub(crate) struct Compound;

/// Whether `e` is a variable that evaluating twice or once gives the same place: a local,
/// a static field, a field of a local or of `this`, or an array element over such operands.
fn simple_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Local(_) => true,
        ExprKind::Field { obj, .. } => obj.as_deref().is_none_or(simple_operand),
        ExprKind::ArrayIndex { arr, idx } => simple_operand(arr) && simple_operand(idx),
        _ => false,
    }
}

fn simple_operand(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Local(_) | ExprKind::This | ExprKind::OuterThis(_) | ExprKind::Lit(_)
    )
}

/// Whether two variables are the same place (provenance and carried types aside).
pub(crate) fn same_place(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
        (ExprKind::This, ExprKind::This) => true,
        (ExprKind::OuterThis(x), ExprKind::OuterThis(y)) => x == y,
        (ExprKind::Lit(x), ExprKind::Lit(y)) => x == y,
        (ExprKind::Field { obj: o1, field: f1 }, ExprKind::Field { obj: o2, field: f2 }) => {
            f1 == f2
                && match (o1, o2) {
                    (None, None) => true,
                    (Some(x), Some(y)) => same_place(x, y),
                    _ => false,
                }
        }
        (ExprKind::ArrayIndex { arr: a1, idx: i1 }, ExprKind::ArrayIndex { arr: a2, idx: i2 }) => {
            same_place(a1, a2) && same_place(i1, i2)
        }
        _ => false,
    }
}

/// Whether `op` commutes on values of primitive type `p` (so `x = y op x` is `x op= y`).
const fn commutes(op: JBinOp, p: Prim) -> bool {
    match op {
        JBinOp::Add | JBinOp::Mul => !matches!(p, Prim::Boolean),
        JBinOp::And | JBinOp::Or | JBinOp::Xor => true,
        _ => false,
    }
}

/// The compound form of assignment `e` (`target = value`), when it has one.
fn compound_of(cx: &Cx<'_>, e: &Expr) -> Option<Expr> {
    let ExprKind::Assign {
        target,
        op: None,
        value,
    } = &e.kind
    else {
        return None;
    };
    if !simple_place(target) {
        return None;
    }
    let t = cx.sure_type(target)?;
    // `(T) (x op y)` with T the variable's own primitive type, or `x op y` itself.
    let (inner, narrowed) = match &value.kind {
        ExprKind::Cast { ty, e: x } if matches!(x.kind, ExprKind::Binary { .. }) => {
            if !(t.is_primitive() && same_type(ty, &t)) {
                return None;
            }
            (&**x, true)
        }
        _ => (&**value, false),
    };
    let ExprKind::Binary { op, l, r } = &inner.kind else {
        return None;
    };
    if !op.is_compound_assignable() {
        return None;
    }
    let result = cx.sure_type(inner)?;
    let fits = if narrowed {
        // The cast is the implicit narrowing; the operation must be numeric or boolean.
        result.is_primitive()
    } else if t.is_primitive() {
        same_type(&result, &t)
    } else if let Some(p) = cx.unboxed(&t) {
        // A box variable: the operation's type is the box's primitive (JLS §15.26.2).
        result == JType::Prim(p)
    } else {
        cx.is_string(&t) && *op == JBinOp::Add && cx.is_string(&result)
    };
    if !fits {
        return None;
    }
    let operand = if same_place(l, target) {
        (**r).clone()
    } else if same_place(r, target) && is_pure(l, cx.facts.plan.known().string) {
        let p = cx.unboxed(&t)?;
        if !commutes(*op, p) {
            return None;
        }
        (**l).clone()
    } else {
        return None;
    };
    let mut out = Expr::new(
        ExprKind::Assign {
            target: target.clone(),
            op: Some(*op),
            value: Box::new(operand),
        },
        e.ty.clone(),
        e.prov,
    );
    if out.prov.is_none() {
        out.prov = inner.prov;
    }
    Some(out)
}

/// Whether `e` is the literal one of the variable type `t` (`1`, `1L`, `1.0f`, `1.0d`).
fn is_one(e: &Expr, t: Option<Prim>) -> bool {
    match (&e.kind, t) {
        (
            ExprKind::Lit(Literal::Int(1)),
            Some(Prim::Byte | Prim::Short | Prim::Char | Prim::Int),
        )
        | (ExprKind::Lit(Literal::Long(1)), Some(Prim::Long)) => true,
        (ExprKind::Lit(Literal::Float(b)), Some(Prim::Float)) => *b == 1.0f32.to_bits(),
        (ExprKind::Lit(Literal::Double(b)), Some(Prim::Double)) => *b == 1.0f64.to_bits(),
        _ => false,
    }
}

/// In statement position: `x += 1` to `x++`, `x -= 1` (or `x += -1`) to `x--`, and
/// `x += -c` to `x -= c` for an integral literal `c`.
fn statement_form(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Assign {
        target,
        op: Some(op @ (JBinOp::Add | JBinOp::Sub)),
        value,
    } = &mut e.kind
    else {
        return false;
    };
    let Some(t) = cx.sure_type(target) else {
        return false;
    };
    let p = cx.unboxed(&t);
    if p.is_none() {
        return false;
    }
    let mut op = *op;
    // `x += -c` is `x -= c`.
    let negated = match value.kind {
        ExprKind::Lit(Literal::Int(v)) if v < 0 && v != i32::MIN => Some(Literal::Int(-v)),
        ExprKind::Lit(Literal::Long(v)) if v < 0 && v != i64::MIN => Some(Literal::Long(-v)),
        _ => None,
    };
    let mut changed = false;
    if let Some(lit) = negated {
        op = if op == JBinOp::Add {
            JBinOp::Sub
        } else {
            JBinOp::Add
        };
        let ty = value.ty.clone();
        walk::replace_expr(value, Expr::lit(lit, ty));
        changed = true;
    }
    if is_one(value, p) {
        let target = std::mem::replace(target, Box::new(walk::null_of(JType::Null)));
        let kind = ExprKind::Unary {
            op: if op == JBinOp::Add {
                JUnOp::PostInc
            } else {
                JUnOp::PostDec
            },
            e: target,
        };
        let ty = e.ty.clone();
        e.kind = kind;
        e.ty = ty;
        return true;
    }
    if changed {
        if let ExprKind::Assign { op: o, .. } = &mut e.kind {
            *o = Some(op);
        }
    }
    changed
}

/// Rewrites the statement-position assignments of `stmts` (expression statements and
/// `for` updates) with [`statement_form`].
fn statements(cx: &Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let mut changed = false;
    walk::rewrite_stmt_lists(stmts, |list| {
        let mut any = false;
        for s in list.iter_mut() {
            match s {
                Stmt::Expr(e) => any |= statement_form(cx, e),
                Stmt::For { init, update, .. } => {
                    for u in update.iter_mut() {
                        any |= statement_form(cx, u);
                    }
                    for i in init.iter_mut() {
                        if let Stmt::Expr(e) = i {
                            any |= statement_form(cx, e);
                        }
                    }
                }
                _ => {}
            }
        }
        changed |= any;
        any
    });
    changed
}

impl Pass for Compound {
    fn name(&self) -> &'static str {
        "compound assignment"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_methods(
            unit,
            facts,
            fuel,
            |m| walk::any_expr(&m.body.stmts, |e| matches!(e.kind, ExprKind::Assign { .. })),
            |cx, stmts| {
                let a = walk::rewrite_exprs(stmts, |e| match compound_of(cx, e) {
                    Some(c) => {
                        *e = c;
                        true
                    }
                    None => false,
                })
                .changed;
                let b = statements(cx, stmts);
                a | b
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
