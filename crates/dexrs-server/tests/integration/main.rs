//! Consolidated integration tests for `dexrs-server`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "integration test harness and shared helpers"
)]

mod arsc;
mod axml;
mod cross_transport;
mod eval;
mod filter_mappings;
mod index_ext;
mod lsp;
mod mcp;
mod project;
mod server_core;
