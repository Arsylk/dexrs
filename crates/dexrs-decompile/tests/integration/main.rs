//! Consolidated integration tests for `dexrs-decompile`.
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

mod classlevel;
mod cleaned_shapes;
mod finish;
mod hierarchy;
mod hooks;
mod k4_guarded;
mod k4p_forms;
mod kotlin_apk;
mod nav;
mod plan;
mod user_edits;
