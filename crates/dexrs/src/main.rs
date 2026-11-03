//! `dexrs` command line interface.
//!
//! Subcommands arrive with their phases: `info` and `dump` in Phase 1,
//! `disasm` and `xrefs` in Phase 2, `decompile` and `export` in Phase 3.
//! Arguments are parsed by hand; there is no external CLI dependency.

#![forbid(unsafe_code)]
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::process::ExitCode;

const USAGE: &str = "\
dexrs <command> [options] <file>

commands:
  info <file>        summary of a DEX file or APK
  dump <file>        every table and item of a DEX file

run `dexrs <command> --help` for options.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(cmd) => {
            eprintln!("dexrs: unknown command `{cmd}`\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
