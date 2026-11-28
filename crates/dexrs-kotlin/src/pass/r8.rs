//! `docs/KOTLIN.md` §4.15, R8 inversions:
//!
//! 1. `MERGED_CONTINUATION` ("merged continuation") — hides R8 horizontally-merged continuation
//!    and suspend-lambda classes once every sharing function/case is inverted by §4.2.
//! 2. `OUTLINE` ("outline") — inlines straight-line, parameter-only R8 outline static helpers
//!    (no `monitor`, no exception handler).
//! 3. `ENUM_UNBOXING` ("enum unboxing") — retypes intra-method `int` `0..n` flows into R8
//!    unboxing utilities and switches back to the enum (`0` as `null`), keeping arithmetic and
//!    cross-signature flows as `int` with constant-name comments.
//! 4. `INLINED_ACCESSOR` ("inlined accessor") — rewrites direct cross-class reads of a
//!    property's backing field to `o.x` when the getter still exists, is final, and has the
//!    default shape.

mod enum_unboxing;
mod inlined_accessor;
mod merged_cont;
mod outline;

use super::{KotlinRow, RowScope};

/// This section's rows, in the order of `docs/KOTLIN.md` §4.15's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&merged_cont::MERGED_CONTINUATION, RowScope::Class, "4.15"),
    KotlinRow::late(&outline::OUTLINE, RowScope::Body, "4.15"),
    KotlinRow::late(&enum_unboxing::ENUM_UNBOXING, RowScope::Class, "4.15"),
    KotlinRow::late(&inlined_accessor::INLINED_ACCESSOR, RowScope::Body, "4.15"),
];
