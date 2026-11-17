//! The redundant casts pass (`docs/DECOMPILE.md` §8.1): casts that change nothing.
//!
//! - `(T) (Object) e` is `e` when `e`'s static type as printed is `T`
//!   (`(BigDecimal) (Object) a.add(b)`, `(Integer) (Object) Integer.valueOf(i)`, the shape a
//!   reflective call leaves once the deobfuscation stage calls the method directly).
//! - `(T) (Object) e` is `(T) e` when `e`'s static type `S` and `T` are related (one a
//!   subtype of the other), so that `(T) e` is a legal cast that checks the same: the
//!   `(Object)` changes the type only for the cast it feeds.
//! - `(T) e` is `e` when `e`'s static type as printed is `T`: a string literal
//!   (`(String) "DECIMAL64"`), a primitive, a cast, or any other expression under the
//!   conditions below. (The generic casts pass of §8 drops the identity casts of method
//!   bodies too, with its own checks; this one also sees literals, field initialisers, enum
//!   constant arguments and the helpers legalise rewrites.)
//!
//! # Why the meaning stays
//!
//! The static type after the rewrite is the static type before it (`T` in each form), so
//! overload resolution, a variable-arity call, the typing of a conditional, a lambda's
//! target, inference and string concatenation see what they saw: a cast that changes the
//! static type where that type matters (an upcast feeding an overloaded call, `(Object) s`
//! as a varargs argument, a cast to another type) is never one of these forms and stays.
//! What may still change is computed by the rules below.
//!
//! - **Poly expressions.** Without its cast, an expression in an assignment or invocation
//!   context may be typed by its target (JLS §15.2): a lambda, a method reference, a
//!   conditional, a call of a generic method whose result mentions its own type parameters
//!   (without explicit type arguments), a creation with `<>`. Such an operand keeps the cast.
//! - **The check at run time.** `(T)` checks the value; without it, javac checks it only
//!   where the value's erasure is not already a subtype of `T`'s. The value must therefore
//!   be one the bytecode guarantees to be a `T`: the erasure of its declared type (a method's
//!   descriptor result, a field's type, a local's declared type, a creation's class) is a
//!   subtype of `T`'s erasure. A generic value (`list.get(0)` of a `List<String>`, erased to
//!   `Object`) keeps its cast, which checks for heap pollution.
//! - **Constant expressions.** `(Object) "x"` is not a constant expression and `"x"` is
//!   (JLS §15.29): `(String) (Object) "x"` keeps its casts, since dropping them could make a
//!   concatenation constant (interned) or a `final` variable a constant variable. A cast to
//!   a primitive type or to `String` is part of a constant expression, so the identity form
//!   changes nothing there.
//!
//! Each rewrite removes a cast, so the pass terminates.

use dexrs_ast::{Expr, ExprKind, JType, JTypeArg, Literal, Stmt, UnitAst};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::Subtype;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::facts::UnitFacts;
use crate::tidy::facts::maybe_constant;
use crate::tidy::pure::guaranteed;
use crate::typing::same_type;
use crate::walk;

/// Casts that change nothing, removed.
pub(crate) struct RedundantCasts;

/// Whether `t` is `java.lang.Object`.
fn is_object(cx: &Cx<'_>, t: &JType) -> bool {
    matches!(t, JType::Class { ty, args, .. } if args.is_empty() && Some(*ty) == cx.facts.plan.known().object)
}

/// Whether `e` is typed the same wherever it stands: not a poly expression (JLS §15.2).
fn standalone(cx: &Cx<'_>, e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            kind,
            type_args,
            ..
        } => {
            !type_args.is_empty()
                || cx.with_typer(|t| t.ret_with_method_vars(*m, *kind)) == Some(false)
        }
        ExprKind::Lambda { .. }
        | ExprKind::MethodRef { .. }
        | ExprKind::Cond { .. }
        | ExprKind::Call { .. } => false,
        ExprKind::ExternCall {
            class,
            name,
            descriptor,
            type_args,
            ..
        } => {
            !type_args.is_empty()
                || dexrs_types::resolve_framework_method(cx.program(), *class, name, descriptor)
                    .is_some_and(|(_, d)| {
                        !d.signature.as_deref().is_some_and(|s| s.starts_with('<'))
                    })
        }
        ExprKind::New { ty, .. } => !matches!(ty, JType::Class { args, .. }
            if args.iter().any(JTypeArg::is_wildcard)),
        _ => true,
    }
}

/// Whether `t` is a class or array type (not a type variable, wildcard, intersection or the
/// null type).
const fn class_or_array(t: &JType) -> bool {
    matches!(t, JType::Class { .. } | JType::Array(_))
}

/// The rewrite of `e` itself (its operands were rewritten already).
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Cast { ty, e: inner } = &e.kind else {
        return false;
    };
    // `(T) (Object) x`.
    if let ExprKind::Cast { ty: obj, e: x } = &inner.kind {
        if is_object(cx, obj) && class_or_array(ty) && !is_object(cx, ty) {
            let Some(s) = cx.sure_type(x) else {
                return false;
            };
            if !class_or_array(&s) {
                return false;
            }
            if same_type(&s, ty) {
                if standalone(cx, x) && !maybe_constant(cx, x, 0) && guaranteed(cx, x, ty) {
                    let x = (**x).clone();
                    walk::replace_expr(e, x);
                    return true;
                }
                return false;
            }
            let up = cx.subtype(&s, ty) == Subtype::Yes;
            let down = !up && cx.subtype(ty, &s) == Subtype::Yes;
            if (up && guaranteed(cx, x, ty)) || down {
                let x = (**x).clone();
                let ExprKind::Cast { e: slot, .. } = &mut e.kind else {
                    return false;
                };
                walk::replace_expr(slot, x);
                return true;
            }
            return false;
        }
    }
    // `(T) x` with `x` of type `T`.
    let Some(s) = cx.sure_type(inner) else {
        return false;
    };
    if !same_type(&s, ty) {
        return false;
    }
    let ok = match &inner.kind {
        _ if ty.is_primitive() => true,
        ExprKind::Cast { .. } => true,
        ExprKind::Lit(Literal::Str(_)) => cx.is_string(ty),
        _ => class_or_array(ty) && standalone(cx, inner) && guaranteed(cx, inner, ty),
    };
    if ok {
        let x = (**inner).clone();
        walk::replace_expr(e, x);
    }
    ok
}

/// Whether `e` is a cast the pass may remove, by the types the tree carries (no typing): a
/// cast of a cast, of a string literal, or to the type its operand carries. The cheap test
/// that picks bodies; the rewrite decides by `java_type`.
fn shape(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Cast { ty, e: inner } => {
            matches!(
                inner.kind,
                ExprKind::Cast { .. } | ExprKind::Lit(Literal::Str(_))
            ) || inner.ty == *ty
        }
        _ => false,
    }
}

/// Whether `stmts` holds a cast.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, shape)
}

impl Pass for RedundantCasts {
    fn name(&self) -> &'static str {
        "redundant casts"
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
}
