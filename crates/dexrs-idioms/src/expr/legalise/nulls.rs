//! Legalise's null-receiver clause: a `null` literal (a constant the passes inlined, such as
//! a variable that only ever held `null`) used as the receiver of a method call or a field
//! access, or as the array of an array access or `length`, makes javac reject the code
//! (`compiler.err.cant.deref`: `null.size()`). It is cast to a type that has the member:
//! its own static type when it is a class or array type that is a subclass of the class the
//! reference names (the erased type of the variable it replaced), else that class,
//! `((Map) null).size()`; an array access to the literal's own array type, and to
//! `Object[]` when it has none. The cast changes nothing at run time, where the access throws
//! `NullPointerException` as before.

use dexrs_ast::{Expr, ExprKind, JType, Literal, UnitAst};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::Subtype;

use crate::expr::cx::{Cx, rewrite_code, rewrite_inits};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// Whether `e` is the `null` literal itself (no cast around it).
fn is_null_literal(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(Literal::Null))
}

/// The type to cast a null receiver of a member of class `owner` to: the literal's own
/// erased type when it is a class type below `owner`, else `owner`.
fn receiver_type(cx: &Cx<'_>, lit: &Expr, owner: dexrs_model::TypeId) -> JType {
    let own = cx.erasure(&lit.ty);
    let target = JType::class(owner);
    match &own {
        JType::Class { .. } if cx.subtype(&own, &target) == Subtype::Yes => own,
        _ => target,
    }
}

/// The type to cast a null array to: its own array type when it has one, else `Object[]`.
fn array_type(cx: &Cx<'_>, lit: &Expr) -> JType {
    match cx.erasure(&lit.ty) {
        t @ JType::Array(_) => t,
        _ => JType::class(cx.program().object_type()).array_of(),
    }
}

/// Casts a null receiver or array of `e`.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let (slot, ty) = match &mut e.kind {
        ExprKind::Call {
            recv: Some(r),
            target: InvokeTarget::Method(m),
            ..
        } if is_null_literal(r) => {
            let Some(owner) = cx.symbols().get_method(*m).map(|s| s.class) else {
                return false;
            };
            let ty = receiver_type(cx, r, owner);
            (r, ty)
        }
        // An extern call names its class itself (`docs/DEOBF.md` §2.2).
        ExprKind::ExternCall {
            recv: Some(r),
            class,
            ..
        } if is_null_literal(r) => {
            let ty = receiver_type(cx, r, *class);
            (r, ty)
        }
        ExprKind::Field {
            obj: Some(o),
            field,
        } if is_null_literal(o) => {
            let Some(owner) = cx.symbols().get_field(*field).map(|s| s.class) else {
                return false;
            };
            let ty = receiver_type(cx, o, owner);
            (o, ty)
        }
        ExprKind::ArrayIndex { arr, .. } | ExprKind::ArrayLength(arr) if is_null_literal(arr) => {
            let ty = array_type(cx, arr);
            (arr, ty)
        }
        _ => return false,
    };
    let old = walk::take_expr(slot);
    walk::replace_expr(slot, cast(ty, old));
    true
}

/// Whether `e` has a null receiver or array this clause casts.
fn has_null_receiver(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { recv: Some(r), .. } | ExprKind::ExternCall { recv: Some(r), .. } => {
            is_null_literal(r)
        }
        ExprKind::Field { obj: Some(o), .. } => is_null_literal(o),
        ExprKind::ArrayIndex { arr, .. } | ExprKind::ArrayLength(arr) => is_null_literal(arr),
        _ => false,
    }
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let a = rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            !walk::find_exprs(&m.body.stmts, has_null_receiver)
                .items
                .is_empty()
        },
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
