//! `docs/KOTLIN.md` §4.4, Compose: the 12 rows of §4.4's table, [`elision`], [`plan_check`],
//! and [`holder_plan_check`] (`docs/KOTLIN.md` §6.2, `docs/VERIFY.md` §6.3).

mod analysis;
mod holders;
mod passes;
mod roles;

use dexrs_ast::ComposeElision;
use dexrs_ir::MethodIr;
use dexrs_model::{ClassId, MethodId};

use crate::cx::{KotlinRefusal, PlanCx};
use crate::pass::{KotlinRow, RowScope};

/// This section's rows, in the order of `docs/KOTLIN.md` §4.4's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&passes::COMPOSABLE_SIGNATURE, RowScope::Class, "4.4"),
    KotlinRow::late(&passes::RESTART_GROUP, RowScope::Class, "4.4"),
    KotlinRow::late(&passes::SKIP, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::TRACE, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::DEFAULTS_GROUP, RowScope::Class, "4.4"),
    KotlinRow::late(&passes::REMEMBER, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::REPLACE_GROUP, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::MOVABLE_GROUP, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::COMPOSABLE_LAMBDA, RowScope::Class, "4.4"),
    KotlinRow::late(&passes::SINGLETON_HOLDER, RowScope::Class, "4.4"),
    KotlinRow::late(&passes::COMPOSABLE_CALL, RowScope::Body, "4.4"),
    KotlinRow::late(&passes::STABILITY_FIELD, RowScope::Class, "4.4"),
];

/// Computes the Compose elision record of method `m` over `ir` (`docs/KOTLIN.md` §4.4).
#[allow(dead_code)] // Public-internal K1 seam; called by plan_check and external verification.
pub(crate) fn elision(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<ComposeElision, KotlinRefusal> {
    analysis::elision(cx, m, ir)
}

/// Plan check for a composable, composable lambda block or composable-lambda caller `m`
/// (`docs/KOTLIN.md` §6.2).
#[must_use]
pub(crate) fn plan_check(cx: &PlanCx<'_>, m: MethodId) -> Option<KotlinRefusal> {
    analysis::plan_check(cx, m)
}

/// Plan check for a Compose singleton holder (`docs/KOTLIN.md` §6.2).
#[must_use]
pub(crate) fn holder_plan_check(cx: &PlanCx<'_>, holder: ClassId) -> Option<KotlinRefusal> {
    holders::holder_plan_check(cx, holder)
}
