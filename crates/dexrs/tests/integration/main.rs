//! Consolidated integration tests for `dexrs`.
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

mod classset;
mod classset_framework;
mod cli;
mod decompile;
mod disasm;
mod dump;
mod eval_cli;
mod hostile;
mod info;
mod mutation;
mod server_cli;
