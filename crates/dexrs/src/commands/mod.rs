//! The commands, as functions over a [`std::io::Write`] sink.
//!
//! Each command takes its options struct and the sink, writes its text and
//! returns a summary of what it found, so the binary and the tests share
//! one implementation. Nothing here prints on its own.

pub mod classset;
pub mod decompile;
pub mod disasm;
pub mod dump;
pub mod eval;
pub mod export;
pub mod info;
#[cfg(feature = "server")]
pub mod lsp;
#[cfg(feature = "server")]
pub mod mcp;
pub(crate) mod native_log;
pub(crate) mod render;
#[cfg(feature = "vm")]
pub mod runidbg;
#[cfg(all(feature = "vm", unix))]
pub mod script_session;
#[cfg(feature = "server")]
pub mod serve;
#[cfg(feature = "server")]
pub mod server_hooks;
pub mod unpack;
pub mod vm_config;

pub use classset::{
    ClassSetOptions, ClassSetProblem, ClassSetProblemKind, ClassSetSummary, InputKind,
    InputSummary, classset, load_class_set,
};
pub use decompile::{
    DecompileArgs, DecompileSummary, FrameworkChoice, decompile, find_class, read_class_list,
    read_method_list, start_helper, with_helper, with_program,
};
pub use disasm::{DisasmOptions, DisasmSummary, disasm};
pub use dump::{DumpOptions, DumpSummary, Section, class_descriptor, dump};
pub use eval::{EvalArgs, eval};
pub use export::{ExportArgs, export};
pub use info::{CodeCounts, EntrySummary, InfoOptions, InfoSummary, TableCounts, info};
#[cfg(feature = "server")]
pub use serve::{ServeHandle, start_daemon};
#[cfg(all(feature = "server", feature = "vm"))]
pub use server_hooks::CliEvalService;
#[cfg(feature = "server")]
pub use server_hooks::{CliHookFactory, CliHookSession};
pub use unpack::{
    DEFAULT_UNPACK_FUEL, MAX_UNPACK_FUEL, RecoveredDexSummary, UnpackArgs, UnpackSummary, unpack,
};
