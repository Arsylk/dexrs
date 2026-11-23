//! `docs/KOTLIN.md` §4.3, Lambdas, references and SAM conversions: its rows, which stage K3 fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place, and [`fold_at_site`] fixes the creation-site fold's signature while folding nothing.

use dexrs_ast::{Body, Expr, KotlinHide, UnitAst};
use dexrs_idioms::UnitFacts;
use dexrs_ir::Fuel;
use dexrs_model::ClassId;

crate::pass::no_op_rows! {
    "4.3":
    late Body KOTLIN_LAMBDA "Kotlin lambda";
    late Body CAPTURED_VAR "captured var";
    early Class CLASS_LAMBDA "class lambda";
    late Class FUNCTION_REFERENCE "function reference";
    late Body SAM_FORM "SAM form";
    late Class OBJECT_EXPRESSION "object expression";
}

/// Folds a single-site lambda or suspend-lambda `class` at its creation site (`new C(captures)`
/// or `C.INSTANCE`) in `unit` (`docs/KOTLIN.md` §4.3), calling `make` with the enclosing
/// method's [`Body`] and the capture expressions to build the replacement expression and hiding
/// `class` with `hide`.
///
/// K1 fixes the signature and folds nothing (returns `false`); stage K3 fills it in and stage
/// K4's suspend-lambda row calls it too.
#[allow(dead_code)] // K3's class-lambda / composable-lambda rows and K4's suspend-lambda row call this.
#[must_use]
pub(crate) fn fold_at_site(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    class: ClassId,
    hide: KotlinHide,
    make: impl FnOnce(&mut Body, &[Expr]) -> Option<Expr>,
    fuel: &mut Fuel,
) -> bool {
    let _ = (unit, facts, class, hide, make, fuel);
    false
}
