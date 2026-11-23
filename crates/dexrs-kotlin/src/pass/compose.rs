//! `docs/KOTLIN.md` §4.4, Compose: its rows, which stage K3 fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place, and the plan checks and [`elision`] are stubs refusing every composable, composable
//! call and singleton holder.

use dexrs_ast::ComposeElision;
use dexrs_ir::MethodIr;
use dexrs_model::{ClassId, MethodId};

use crate::cx::{KotlinRefusal, PlanCx};

crate::pass::no_op_rows! {
    "4.4":
    late Class COMPOSABLE_SIGNATURE "composable signature";
    late Class RESTART_GROUP "restart group";
    late Body SKIP "skip";
    late Body TRACE "trace";
    late Class DEFAULTS_GROUP "defaults group";
    late Body REMEMBER "remember";
    late Body REPLACE_GROUP "replace group";
    late Body MOVABLE_GROUP "movable group (key)";
    late Class COMPOSABLE_LAMBDA "composable lambda";
    late Class SINGLETON_HOLDER "singleton holder";
    late Body COMPOSABLE_CALL "composable call";
    late Class STABILITY_FIELD "stability field";
}

/// Computes the Compose elision record of method `m` over `ir` (`docs/KOTLIN.md` §4.4).
///
/// In K1 this is a stub refusing with `compose: stub` (or `compose` under `--compose-plain`);
/// stage K3 fills it in.
#[allow(dead_code)] // K3 calls this from its AST rows and plan_check.
pub(crate) fn elision(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<ComposeElision, KotlinRefusal> {
    let _ = (m, ir);
    if cx.kotlin().options().compose_plain {
        Err(KotlinRefusal::new("compose"))
    } else {
        Err(KotlinRefusal::new("compose: stub"))
    }
}

/// Plan check for a composable, composable lambda block or composable-lambda caller `m`
/// (`docs/KOTLIN.md` §6.2).
///
/// In K1 refuses with `compose: stub` (or `compose` under `--compose-plain`); stage K3 fills
/// it in.
#[allow(
    clippy::unnecessary_wraps,
    reason = "K1 stub keeping the final Option<KotlinRefusal> signature for stage K3"
)]
#[must_use]
pub(crate) fn plan_check(cx: &PlanCx<'_>, m: MethodId) -> Option<KotlinRefusal> {
    let _ = m;
    if cx.kotlin().options().compose_plain {
        Some(KotlinRefusal::new("compose"))
    } else {
        Some(KotlinRefusal::new("compose: stub"))
    }
}

/// Plan check for a Compose singleton holder (`docs/KOTLIN.md` §6.2).
///
/// In K1 refuses with `compose: stub` (or `compose` under `--compose-plain`); stage K3 fills
/// it in.
#[allow(
    clippy::unnecessary_wraps,
    reason = "K1 stub keeping the final Option<KotlinRefusal> signature for stage K3"
)]
#[must_use]
pub(crate) fn holder_plan_check(cx: &PlanCx<'_>, holder: ClassId) -> Option<KotlinRefusal> {
    let _ = holder;
    if cx.kotlin().options().compose_plain {
        Some(KotlinRefusal::new("compose"))
    } else {
        Some(KotlinRefusal::new("compose: stub"))
    }
}
