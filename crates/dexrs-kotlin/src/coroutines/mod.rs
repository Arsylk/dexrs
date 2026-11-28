//! `docs/KOTLIN.md` §4.2, Coroutine state machines: IR inversion, exact plan check, all 6 AST
//! recovery rows, and the merged-continuation / merged-suspend-lambda helpers shared with
//! `pass/r8.rs` (`k4coro-api.md`).

mod builders;
mod canon;
mod invert;
mod merged;
mod passes;

pub(crate) use invert::{invert, plan_check, suspend_fns_plan_check};
#[allow(
    unused_imports,
    reason = "re-exported seam for k4r8 (pass/r8.rs) per k4coro-api.md"
)]
pub(crate) use merged::{
    MergedMachineInfo, MergedMachineKind, is_merged_machine, merged_machine_info,
    merged_machine_info_in_unit,
};
#[allow(
    unused_imports,
    reason = "re-exported seam for k4r8 (pass/r8.rs) per k4coro-api.md"
)]
pub(crate) use passes::{fold_merged_suspend_lambda, try_hide_merged_continuation};

use crate::pass::{KotlinRow, RowScope};

/// This section's 6 rows, in the order of `docs/KOTLIN.md` §4.2's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&passes::NAMED_SUSPEND_FUNCTION, RowScope::Class, "4.2"),
    KotlinRow::late(&passes::TAIL_CALL_SUSPEND_FUNCTION, RowScope::Class, "4.2"),
    KotlinRow::late(
        &passes::SUSPEND_FUNCTION_WITHOUT_POINTS,
        RowScope::Class,
        "4.2",
    ),
    KotlinRow::early(&passes::SUSPEND_LAMBDA, RowScope::Class, "4.2"),
    KotlinRow::late(&passes::RESTRICTED_SUSPEND_LAMBDA, RowScope::Class, "4.2"),
    KotlinRow::late(&passes::SUSPEND_COROUTINE, RowScope::Body, "4.2"),
];
