//! Consolidated integration tests for `dexrs-insn`.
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
#[path = "../corpus/mod.rs"]
mod corpus;

mod decode;
mod dexdump_diff;
mod fixture_mutation;
mod fixture_sweep;
mod iter;
mod payload;
mod refdump_diff;
