//! Legalise's field clause: a field access that name lookup from the receiver's static type
//! would bind to another field (a field of the same name declared in a class between the
//! receiver's type and the field's declaring class hides it, JLS §8.3) is written through a
//! cast of the receiver to the declaring class, `((Declaring) recv).f`.
//!
//! The lookup is followed through the superclass chain while the classes are ones the
//! program defines (whose fields it knows by name); an access whose chain leaves them
//! before reaching the declaring class is left as it is.

use dexrs_ast::{Expr, ExprKind, JType, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, TypeId};

use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
use crate::expr::util::{cast, field_name};
use crate::facts::UnitFacts;
use crate::walk;

/// How many superclasses the lookup follows.
const MAX_CHAIN: usize = 64;

/// The class that declares field `f` (resolution from the class the reference names).
fn declaring(cx: &Cx<'_>, f: FieldId) -> Option<TypeId> {
    cx.program().resolve_field_decl(f).map(|(t, _)| t)
}

/// Whether name lookup of `f`'s name from class `from` finds a field another class than
/// `decl` declares first.
fn hidden(cx: &Cx<'_>, f: FieldId, from: TypeId, decl: TypeId) -> Option<bool> {
    let symbols = cx.symbols();
    let name = field_name(symbols, f)?;
    let program = cx.program();
    let mut cur = Some(from);
    for _ in 0..MAX_CHAIN {
        let ty = cur?;
        if ty == decl {
            return Some(false);
        }
        let def = program.class(ty)?;
        if def
            .fields
            .iter()
            .any(|fd| field_name(symbols, fd.id) == Some(name))
        {
            return Some(true);
        }
        // An interface constant of the same name is found as well (JLS §8.3.3): left alone.
        cur = def.superclass;
    }
    None
}

/// Casts the receiver of field access `e` when lookup would find another field.
fn rewrite_expr(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Field {
        obj: Some(obj),
        field,
    } = &mut e.kind
    else {
        return false;
    };
    if matches!(obj.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
        return false;
    }
    let Some(decl) = declaring(cx, *field) else {
        return false;
    };
    let Some(recv) = cx.sure_type(obj) else {
        return false;
    };
    let JType::Class { ty: from, .. } = cx.erasure(&recv) else {
        return false;
    };
    if from == decl || hidden(cx, *field, from, decl) != Some(true) {
        return false;
    }
    let old = walk::take_expr(obj);
    walk::replace_expr(obj, cast(JType::class(decl), old));
    true
}

/// Runs the clause over every body and initialiser of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let a = rewrite_methods(
        unit,
        facts,
        fuel,
        |m| {
            !walk::find_exprs(&m.body.stmts, |e| {
                matches!(e.kind, ExprKind::Field { obj: Some(_), .. })
            })
            .items
            .is_empty()
        },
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
