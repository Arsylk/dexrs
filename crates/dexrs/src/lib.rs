//! The `dexrs` command line tool as a library.
//!
//! Every command is a function in [`commands`] that takes an options struct
//! and writes its output to any [`std::io::Write`] sink, returning a summary
//! of what it found. A problem with one DEX file does not stop a command: it
//! is reported in the output and recorded as a [`Fault`] of the summary, and
//! the summary's `first_error` is the error the command fails with. A
//! command returns an error itself only when it cannot produce its output
//! at all. [`cli`] turns a command line into the options. The `dexrs` binary
//! is a thin layer over the two: it parses the arguments, runs the command
//! into a buffered standard output, and maps the outcome to an exit code (0
//! success, 1 the command failed, 2 the arguments were bad).
//!
//! Phase 1 ships `info` (a summary of a DEX file, DEX container or APK) and
//! `dump` (a complete, readable dump of every table and item), Phase 2
//! `disasm` (smali text), and Phase 3 `classset` (the framework class set
//! the decompiler reads, built from JARs, `.jmod` files and `ct.sym`),
//! `decompile` and `export`. The plugin phase adds [`plugins`]: the plugin
//! crates compiled in behind the cargo features `string-decrypt`, `cfg-deobf` and
//! `smart-naming` (all default), the resolution of `--plugins` and
//! `-P <plugin>.<option>=<value>`, and the listing of `dexrs plugins`; [`commands::eval()`]
//! (`dexrs eval`, behind the `vm` feature); and [`jdkhelper`], the
//! client of the JVM helper (`--jdk`, `--no-jdk-helper`).
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> dexrs::Result<()> {
//! use dexrs::commands::{InfoOptions, info};
//!
//! let mut out = Vec::new();
//! let summary = info(&InfoOptions::new("app.apk"), &mut out)?;
//! println!("{} DEX files in {}", summary.entries.len(), summary.path.display());
//! if let Some(error) = summary.first_error() {
//!     println!("but: {error}");
//! }
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
#![deny(clippy::print_stdout)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod cli;
pub mod commands;
pub mod defaults;
mod error;
pub mod jdkhelper;
pub mod plugins;
pub(crate) mod toml_mini;

pub use error::{Error, Fault, FaultKind, Result};
