//! The `dexrs` command line tool.
//!
//! A thin layer over the library: [`dexrs::cli::parse`] turns the arguments
//! into a command, the command writes to a buffered standard output, and
//! the result becomes the exit code: 0 for success, 1 when the command
//! failed or its summary records a fault (the first reason goes to standard
//! error), 2 when the command line could not be understood. Output cut short
//! by a closed pipe, as with `dexrs dump app.apk | head`, ends the program
//! quietly with 0.

#![forbid(unsafe_code)]
#![deny(clippy::print_stdout)]

use std::ffi::OsString;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

use dexrs::cli::{self, Command};
use dexrs::commands::{dump, info};
use dexrs::{Error, Result};

/// Size of the standard output buffer; dumps are written in many small
/// pieces.
const OUT_BUFFER: usize = 1 << 16;

fn main() -> ExitCode {
    let args = match std::env::args_os()
        .skip(1)
        .map(OsString::into_string)
        .collect::<std::result::Result<Vec<String>, OsString>>()
    {
        Ok(args) => args,
        Err(arg) => {
            return fail(&Error::Usage(format!(
                "argument `{}` is not valid UTF-8",
                arg.to_string_lossy()
            )));
        }
    };
    let args = match dexrs::defaults::expand_args_from_env(&args) {
        Ok(args) => args,
        Err(e) => return fail(&e),
    };
    let command = match cli::parse(&args) {
        Ok(command) => command,
        Err(e) => return fail(&e),
    };
    match command {
        Command::Help(text) => print(format_args!("{text}\n")),
        Command::Version => print(format_args!("dexrs {}\n", env!("CARGO_PKG_VERSION"))),
        Command::Info(options) => {
            run(|out| info(&options, out).and_then(|s| verdict(s.first_error())))
        }
        Command::Dump(options) => {
            run(|out| dump(&options, out).and_then(|s| verdict(s.first_error())))
        }
        Command::Disasm(options) => {
            run(|out| dexrs::commands::disasm(&options, out).and_then(|s| verdict(s.first_error())))
        }
        Command::Classset(options) => run(|out| {
            dexrs::commands::classset(&options, out).and_then(|s| verdict(s.first_error()))
        }),
        Command::Decompile(options) => {
            run(|out| dexrs::commands::decompile(&options, out).map(|_| ()))
        }
        Command::Plugins => run(|out| dexrs::plugins::list(out)),
        Command::Eval(options) => run(|out| dexrs::commands::eval(&options, out).map(|_| ())),
        Command::Unpack(options) => {
            run(|out| dexrs::commands::unpack(&options, out).and_then(|s| verdict(s.first_error())))
        }
        Command::VmClasses { filter, all, json } => {
            run(|out| dexrs::commands::vm_config::vm_classes(filter.as_deref(), all, json, out))
        }
        Command::Export(options) => run(|out| {
            dexrs::commands::export(&options, out).and_then(|r| {
                verdict(r.first_error().map(|e| match e {
                    dexrs_decompile::Error::Decompile(e) => Error::Decompile(e),
                    e => Error::Io(io::Error::other(e.to_string())),
                }))
            })
        }),
        Command::Lsp(options) => run_lsp(&options),
        Command::Mcp(options) => run_mcp(&options),
        Command::Serve(options) => run_serve(&options),
    }
}

#[cfg(feature = "server")]
fn run_lsp(options: &cli::LspCliOptions) -> ExitCode {
    match dexrs::commands::lsp::run(options) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => fail(&e),
    }
}

#[cfg(not(feature = "server"))]
fn run_lsp(_options: &cli::LspCliOptions) -> ExitCode {
    server_disabled("lsp")
}

#[cfg(feature = "server")]
fn run_mcp(options: &cli::McpCliOptions) -> ExitCode {
    match dexrs::commands::mcp::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

#[cfg(not(feature = "server"))]
fn run_mcp(_options: &cli::McpCliOptions) -> ExitCode {
    server_disabled("mcp")
}

#[cfg(feature = "server")]
fn run_serve(options: &cli::ServeCliOptions) -> ExitCode {
    match dexrs::commands::serve::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

#[cfg(not(feature = "server"))]
fn run_serve(_options: &cli::ServeCliOptions) -> ExitCode {
    server_disabled("serve")
}

#[cfg(not(feature = "server"))]
fn server_disabled(subcommand: &str) -> ExitCode {
    fail(&Error::Usage(format!(
        "`dexrs {subcommand}` is unavailable: this build was compiled without the `server` feature"
    )))
}

/// A command's outcome from the first error its summary records.
fn verdict(first_error: Option<Error>) -> Result<()> {
    first_error.map_or(Ok(()), Err)
}

/// Runs a command into buffered standard output, flushes it, and reports
/// the outcome.
fn run(command: impl FnOnce(&mut dyn Write) -> Result<()>) -> ExitCode {
    let stdout = io::stdout();
    let mut out = BufWriter::with_capacity(OUT_BUFFER, stdout.lock());
    let result = command(&mut out);
    // The output written before a failure is kept, and goes out before the
    // error message.
    let flushed = out.flush().map_err(Error::from);
    match result.and(flushed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e),
    }
}

/// Writes text that is not command output (usage, version) to standard
/// output.
fn print(text: std::fmt::Arguments<'_>) -> ExitCode {
    match io::stdout().lock().write_fmt(text) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

/// Reports an error on standard error and returns its exit code; a closed
/// output pipe is not reported.
fn fail(error: &Error) -> ExitCode {
    if error.is_broken_pipe() {
        return ExitCode::SUCCESS;
    }
    let mut stderr = io::stderr().lock();
    // There is nowhere left to report a failure to write to standard error.
    let _ = match error {
        Error::Usage(_) => writeln!(stderr, "dexrs: {error}\nrun `dexrs --help` for the usage"),
        _ => writeln!(stderr, "dexrs: {error}"),
    };
    ExitCode::from(error.exit_code())
}
