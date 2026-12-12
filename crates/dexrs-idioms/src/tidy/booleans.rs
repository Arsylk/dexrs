//! The statement forms of the boolean values pass (`docs/DECOMPILE.md` §8.1):
//!
//! - `if (c) { return true; } return false;` and `if (c) { return true; } else { return
//!   false; }` become `return c;` (`return !c;` with the literals swapped);
//! - `if (c) { x = true; } else { x = false; }` becomes `x = c;` (`x = !c;` swapped).
//!
//! `c` has the primitive type `boolean` (`java_type`; a `Boolean` operand unboxes, which may
//! throw: left alone), so `return c` converts to the result type exactly as the literals
//! did (boxing a primitive `boolean` gives the canonical `Boolean.TRUE` or `Boolean.FALSE`
//! either way). The assigned variable `x` is the same variable in both arms, has the
//! primitive type `boolean`, and its target's parts have no effect and cannot throw (a
//! local, `this`, a static field, a field or array element of such): Java evaluates them
//! before `c` in `x = c`, after it in the original. Each rewrite removes an `if`.

use dexrs_ast::{Expr, ExprKind, JType, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{ListAt, ListKind, bool_lit, negate, rewrite_lists, same_expr};
use crate::walk;

/// `if (c) { return true; } return false;` and `if (c) { x = true; } else { x = false; }`
/// as `return c;` and `x = c;`.
pub(crate) struct BooleanStatements;

impl Pass for BooleanStatements {
    fn name(&self) -> &'static str {
        "boolean values (statements)"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { then, .. } if returns_lit(then).is_some() || assigns_lit(then).is_some()),
                )
            },
            |m| {
                crate::tidy::util::any_stmt(
                    &m.body.stmts,
                    |s| matches!(s, Stmt::If { then, .. } if returns_lit(then).is_some() || assigns_lit(then).is_some()),
                )
            },
            |cx, stmts| {
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    bool_list(cx, list, at)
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

/// The literal a statement list returns, when it is exactly `return true;` or `return
/// false;`.
fn returns_lit(stmts: &[Stmt]) -> Option<bool> {
    match stmts {
        [Stmt::Return(Some(e))] => bool_lit(e),
        _ => None,
    }
}

/// The variable and literal of a statement list that is exactly `x = true;` or `x =
/// false;`.
fn assigns_lit(stmts: &[Stmt]) -> Option<(&Expr, bool)> {
    let [s] = stmts else { return None };
    let (target, value) = walk::as_assignment(s)?;
    Some((target, bool_lit(value)?))
}

/// Whether evaluating the parts of variable `x` before rather than after the condition
/// changes nothing: they have no effect and cannot throw.
fn quiet_target(x: &Expr) -> bool {
    match &x.kind {
        ExprKind::Local(_) => true,
        ExprKind::Field { obj, .. } => obj.as_deref().is_none_or(|o| {
            matches!(
                o.kind,
                ExprKind::This | ExprKind::OuterThis(_) | ExprKind::Local(_)
            )
        }),
        ExprKind::ArrayIndex { arr, idx } => {
            matches!(arr.kind, ExprKind::Local(_) | ExprKind::This)
                && matches!(idx.kind, ExprKind::Local(_) | ExprKind::Lit(_))
        }
        _ => false,
    }
}

/// Whether `e` surely has the primitive type `boolean`: `java_type` says so, or Java's rules
/// give its form that type whatever the rest of the unit (a comparison, `instanceof`, `!`,
/// `&&`, `||`, `&`, `|` or `^` of `boolean` type, a `boolean` literal; a local or field
/// declared `boolean`; a call whose descriptor returns `Z`, which is what the invocation
/// returns even when the class set cannot resolve the method).
fn is_boolean(cx: &Cx<'_>, e: &Expr) -> bool {
    if e.ty != JType::BOOLEAN {
        return false;
    }
    if cx.sure_type(e).is_some_and(|t| t == JType::BOOLEAN) {
        return true;
    }
    let symbols = cx.symbols();
    let is_z = |t: dexrs_model::TypeId| {
        symbols
            .get_type_string(t)
            .and_then(|s| symbols.get_string(s))
            == Some("Z")
    };
    match &e.kind {
        ExprKind::Lit(dexrs_ast::Literal::Bool(_))
        | ExprKind::InstanceOf { .. }
        | ExprKind::Unary {
            op: dexrs_ast::JUnOp::Not,
            ..
        } => true,
        ExprKind::Binary { op, .. } => {
            op.is_comparison()
                || op.is_bitwise()
                || matches!(op, dexrs_ast::JBinOp::CondAnd | dexrs_ast::JBinOp::CondOr)
        }
        ExprKind::Local(l) => cx.local_type(*l) == Some(&JType::BOOLEAN),
        ExprKind::Field { field, .. } => symbols.get_field(*field).is_some_and(|f| is_z(f.ty)),
        ExprKind::Call { target, .. } => target
            .method()
            .and_then(|m| symbols.get_method(m))
            .and_then(|m| symbols.get_proto(m.proto))
            .is_some_and(|p| is_z(p.ret)),
        ExprKind::ExternCall { descriptor, .. } => descriptor.ends_with(")Z"),
        ExprKind::ExternField { descriptor, .. } => &**descriptor == "Z",
        _ => false,
    }
}

/// The condition as the value: `c` when the true arm has `true`, `!c` otherwise.
fn value_of(c: Expr, then_lit: bool) -> Expr {
    if then_lit { c } else { negate(c) }
}

/// The rewrites of one list.
fn bool_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, at: ListAt) -> bool {
    if at.kind == ListKind::ForInit || cx.out_of_fuel() {
        return false;
    }
    let mut changed = false;
    let mut k = 0;
    while k < list.len() {
        let Some(Stmt::If { cond, then, else_ }) = list.get(k) else {
            k += 1;
            continue;
        };
        if !cx.charge(walk::for_each_expr_in(cond, &mut |_| {}).nodes as u64 + 4) {
            break;
        }
        // `return` forms.
        if let Some(t) = returns_lit(then) {
            let (e, with_next) = if else_.is_empty() {
                (
                    list.get(k + 1)
                        .and_then(|n| returns_lit(std::slice::from_ref(n))),
                    true,
                )
            } else {
                (returns_lit(else_), false)
            };
            if e == Some(!t) && is_boolean(cx, cond) {
                let value = value_of(cond.clone(), t);
                // `!x` over a `Boolean` negates to `x` itself, a box: refused.
                if is_boolean(cx, &value) {
                    if with_next {
                        list.remove(k + 1);
                    }
                    list.remove(k);
                    list.insert(k, Stmt::Return(Some(value)));
                    changed = true;
                    k += 1;
                    continue;
                }
            }
        }
        // Assignment form.
        if let (Some((x, t)), Some((y, e))) = (assigns_lit(then), assigns_lit(else_)) {
            let value = value_of(cond.clone(), t);
            if e != t
                && same_expr(x, y)
                && quiet_target(x)
                && x.ty == JType::BOOLEAN
                && is_boolean(cx, x)
                && is_boolean(cx, cond)
                && is_boolean(cx, &value)
            {
                let target = x.clone();
                let prov = match then.first() {
                    Some(Stmt::Expr(a)) => a.prov,
                    _ => None,
                };
                list.remove(k);
                let assign = Expr::new(
                    ExprKind::Assign {
                        target: Box::new(target),
                        op: None,
                        value: Box::new(value),
                    },
                    JType::BOOLEAN,
                    prov,
                );
                list.insert(k, Stmt::Expr(assign));
                changed = true;
            }
        }
        k += 1;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{Literal, LocalId};

    #[test]
    fn shapes() {
        let t = Expr::lit(Literal::Bool(true), JType::BOOLEAN);
        assert_eq!(returns_lit(&[Stmt::Return(Some(t.clone()))]), Some(true));
        assert_eq!(returns_lit(&[Stmt::Return(None)]), None);
        let x = Expr::local(LocalId(0), JType::BOOLEAN);
        let a = Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(x.clone()),
                op: None,
                value: Box::new(t),
            },
            JType::BOOLEAN,
        ));
        assert_eq!(assigns_lit(&[a]).map(|(_, b)| b), Some(true));
        assert!(quiet_target(&x));
        let call = Expr::synth(
            ExprKind::ArrayIndex {
                arr: Box::new(Expr::synth(
                    ExprKind::ArrayLength(Box::new(x.clone())),
                    JType::INT,
                )),
                idx: Box::new(x),
            },
            JType::BOOLEAN,
        );
        assert!(!quiet_target(&call));
    }
}
