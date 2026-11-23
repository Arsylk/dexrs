//! `docs/KOTLIN.md` §4.2, Coroutine state machines: its rows, which stage K4 fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place, and [`plan_check`] refuses every state-machine class with `coroutine: stub`.

use dexrs_model::ClassId;

use crate::cx::{KotlinRefusal, PlanCx};

crate::pass::no_op_rows! {
    "4.2":
    late Class NAMED_SUSPEND_FUNCTION "named suspend function";
    late Class TAIL_CALL_SUSPEND_FUNCTION "tail-call suspend function";
    late Class SUSPEND_FUNCTION_WITHOUT_POINTS "suspend function without points";
    early Class SUSPEND_LAMBDA "suspend lambda";
    late Class RESTRICTED_SUSPEND_LAMBDA "restricted suspend lambda";
    late Body SUSPEND_COROUTINE "suspendCoroutine";
}

/// Plan check for a coroutine state-machine class (`docs/KOTLIN.md` §6.2).
///
/// In K1 this is a stub refusing every state-machine class with `coroutine: stub`; stage K4
/// replaces it with coroutine inversion (`docs/ROADMAP.md` Phase 4).
#[allow(
    clippy::unnecessary_wraps,
    reason = "K1 stub keeping the final Option<KotlinRefusal> signature for stage K4"
)]
#[must_use]
pub(crate) fn plan_check(cx: &PlanCx<'_>, class: ClassId) -> Option<KotlinRefusal> {
    let _ = (cx, class);
    Some(KotlinRefusal::new("coroutine: stub"))
}
