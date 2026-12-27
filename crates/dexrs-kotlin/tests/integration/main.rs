//! Consolidated integration tests for `dexrs-kotlin`.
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
use common::plan_util;

mod apk_plan;
mod check;
mod fixtures;
mod k2a;
mod k3_apk;
mod k3_compose;
mod k3_lambdas;
mod k4_coro_builders;
mod k4_coro_fixes;
mod k4_coroutines;
mod k4_r8;
mod k4_r8_fixes;
mod k4f_apk;
mod k4f_m5_rules;
mod k4g_check;
mod k4g_plan;
mod k4p_fixes;
mod k4p_forms;
mod kmtext;
mod mutation;
mod oracle_diff;
mod plan;
mod resources;
mod runtime_map;
mod w5_check;
mod w5_compose;
mod w5_coro;
mod w5_objects;
mod w6_compose;
mod w6_coro;
mod w6_spread;
mod w6_stripped;
mod w7_compose;
mod w7_coro;
mod w7_kotlinc;
mod w7_stripped;
