//! Consolidated integration tests for `dexrs-ast`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::many_single_char_names,
    reason = "integration test harness and shared helpers"
)]

#[path = "../common/mod.rs"]
mod common;

mod golden;
mod imports;
mod index;
mod javac;
mod kotlin;
mod literals;
mod nav;
mod plugin_vocab;
mod printer;
mod synth;
mod tidy_print;
mod user_edits;
