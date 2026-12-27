//! Consolidated integration tests for `dexrs-ir`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration test harness and shared helpers"
)]

#[path = "../common/mod.rs"]
mod common;

mod builder_props;
mod dom_loops;
mod extern_fields;
mod print;
mod robustness;
mod texts_externs;
mod verify_rules;
