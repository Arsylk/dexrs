//! Consolidated integration tests for `dexrs-deobf`.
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
#[path = "../data/facts/harness.rs"]
mod harness;

mod budget;
mod cfg_deobf;
mod crackme_rules;
mod deindirect_init;
mod facts;
mod facts_p5;
mod facts_probes;
mod facts_trust;
mod helper_appended;
mod junk;
mod manifest;
mod pipeline_oracle;
mod reflect;
mod reflect_hostile;
mod samples;
mod singleton;
mod stage;
mod stage5;
