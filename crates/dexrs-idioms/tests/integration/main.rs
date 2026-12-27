//! Consolidated integration tests for `dexrs-idioms`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration test harness and shared helpers"
)]

#[path = "../class_common/mod.rs"]
mod class_common;
#[path = "../common/mod.rs"]
mod common;
#[path = "../expr_common/mod.rs"]
mod expr_common;

mod anon;
mod check;
mod class_apk;
mod class_dump;
mod class_units;
mod driver;
mod expr_dump;
mod expr_fixtures;
mod expr_passes;
mod r8_apk;
mod r8_shapes;
mod refs;
mod tidy_charlit;
mod tidy_charlit_escapes;
mod tidy_expr;
mod tidy_expr_e2e;
mod typing;
mod unit_dump;
