//! Consolidated integration tests for `dexrs-model`.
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

mod android_jar;
mod callsite;
mod decl;
mod fixtures;
mod hierarchy;
mod hostile;
mod multidex;
mod refmodel_diff;
mod resolve;
