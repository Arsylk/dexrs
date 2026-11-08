//! The class literals pass: `Integer.TYPE` and the like are `int.class`
//! (`docs/DECOMPILE.md` §8). javac compiles a primitive class literal to a read of the box
//! class's `TYPE` field, so the rewrite is always right.

use dexrs_ast::{Expr, ExprKind, JType, JTypeArg, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, Prim, Symbols};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
use crate::expr::util::{field_name, prim_of_box, type_desc};
use crate::facts::UnitFacts;
use crate::walk;

/// `Integer.TYPE` to `int.class`, `Void.TYPE` to `void.class`.
pub(crate) struct ClassLiterals;

/// The primitive (or `void`) whose class object static field `f` holds: `TYPE` of a box
/// class or of `java.lang.Void`, typed `java.lang.Class`.
pub(crate) fn primitive_type_field(symbols: &Symbols, f: FieldId) -> Option<Prim> {
    let sym = symbols.get_field(f)?;
    if field_name(symbols, f)? != "TYPE" || type_desc(symbols, sym.ty)? != "Ljava/lang/Class;" {
        return None;
    }
    let owner = type_desc(symbols, sym.class)?;
    if owner == "Ljava/lang/Void;" {
        return Some(Prim::Void);
    }
    prim_of_box(owner)
}

/// Rewrites `e` when it is such a field read.
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Field { obj: None, field } = e.kind else {
        return false;
    };
    let Some(p) = primitive_type_field(cx.symbols(), field) else {
        return false;
    };
    let known = cx.facts.plan.known();
    let boxed = if p == Prim::Void {
        known.void
    } else {
        known.box_of(p)
    };
    let ty = match (known.class, boxed) {
        (Some(c), Some(b)) => JType::generic(c, vec![JTypeArg::Type(JType::class(b))]),
        _ => e.ty.clone(),
    };
    walk::replace_expr(e, Expr::synth(ExprKind::ClassLit(JType::Prim(p)), ty));
    true
}

impl Pass for ClassLiterals {
    fn name(&self) -> &'static str {
        "class literals"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let a = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_exprs(&m.body.stmts, |e| {
                    matches!(e.kind, ExprKind::Field { obj: None, .. })
                })
                .items
                .is_empty()
            },
            |cx, stmts| walk::rewrite_exprs(stmts, |e| rewrite(cx, e)).changed,
        );
        let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
            walk::rewrite_expr_tree(e, |x| rewrite(cx, x)).changed
        });
        a | b
    }
}
