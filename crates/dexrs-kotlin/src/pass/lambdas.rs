//! `docs/KOTLIN.md` §4.3, Lambdas, references and SAM conversions: the 6 rows of §4.3's table
//! and the shared creation-site fold [`fold_at_site`], which §4.3's class-lambda row, §4.4's
//! composable-lambda row and K4's suspend-lambda row call.

mod captured_var;
mod class_lambda;
pub(crate) mod fold;
mod func_ref;
mod kotlin_lambda;
mod sam;

use dexrs_ast::{Body, Expr, KotlinHide, UnitAst};
use dexrs_idioms::UnitFacts;
use dexrs_ir::Fuel;
use dexrs_model::ClassId;

use crate::pass::{KotlinRow, RowScope};

/// This section's rows, in the order of `docs/KOTLIN.md` §4.3's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&kotlin_lambda::KOTLIN_LAMBDA, RowScope::Body, "4.3"),
    KotlinRow::late(&captured_var::CAPTURED_VAR, RowScope::Body, "4.3"),
    KotlinRow::early(&class_lambda::CLASS_LAMBDA, RowScope::Class, "4.3"),
    KotlinRow::late(&func_ref::FUNCTION_REFERENCE, RowScope::Class, "4.3"),
    KotlinRow::late(&sam::SAM_FORM, RowScope::Body, "4.3"),
    KotlinRow::late(&sam::OBJECT_EXPRESSION, RowScope::Class, "4.3"),
];

/// Folds a single-site lambda or suspend-lambda `class` at its creation site (`new C(captures)`
/// or `C.INSTANCE`) in `unit` (`docs/KOTLIN.md` §4.3), calling `make` with the enclosing
/// method's [`Body`] and the capture expressions to build the replacement expression and hiding
/// `class` with `hide`.
#[allow(dead_code)] // Crate-internal K1 seam called by K3's lambdas and K4's suspend-lambda row.
#[must_use]
pub(crate) fn fold_at_site(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    class: ClassId,
    hide: KotlinHide,
    make: impl FnOnce(&mut Body, &[Expr]) -> Option<Expr>,
    fuel: &mut Fuel,
) -> bool {
    fold::fold_at_site(unit, facts, class, hide, make, fuel)
}
