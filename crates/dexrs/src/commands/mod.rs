//! The commands, as functions over a [`std::io::Write`] sink.
//!
//! Each command takes its options struct and the sink, writes its text and
//! returns a summary of what it found, so the binary and the tests share
//! one implementation. Nothing here prints on its own.

pub mod classset;
pub mod decompile;
pub mod disasm;
pub mod dump;
pub mod export;
pub mod info;
pub(crate) mod render;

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
pub use export::{ExportArgs, export};
pub use info::{CodeCounts, EntrySummary, InfoOptions, InfoSummary, TableCounts, info};
