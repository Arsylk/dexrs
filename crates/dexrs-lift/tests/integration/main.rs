//! Consolidated integration tests for `dexrs-lift`.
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

mod bindings;
mod fixtures;
mod golden;
mod mutation;
