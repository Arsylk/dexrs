//! Program model across DEX files: interned symbols, class hierarchy,
//! reference resolution and the reverse-reference index.
//!
//! The contract is `docs/MODEL.md`. A [`Program`] is built from one or more
//! DEX files ([`Program::add_dex`], then [`Program::finish`]); every layer
//! above the file format talks about strings, types, prototypes, fields and
//! methods through the program-wide ids in [`ids`], never through per-file
//! table indices. [`DexMap`] translates the indices of one file into ids
//! with an array lookup.
//!
//! - [`Symbols`] interns every string, type, prototype, field and method of
//!   every file. Two references to the same method from different files have
//!   the same [`MethodId`].
//! - [`ClassDef`] describes one defined class. When several entries define
//!   the same class, the first in load order wins, as in ART, and the others
//!   are listed in [`ClassDef::duplicates`].
//! - The hierarchy ([`Program::subclasses`], [`Program::implementers`],
//!   [`Program::superclass_chain`], [`Program::is_subtype`],
//!   [`Program::join`]) and resolution ([`Program::resolve_method`],
//!   [`Program::resolve_field`], [`Program::overrides_of`],
//!   [`Program::overridden_by`], [`Program::possible_targets`]) terminate on
//!   cyclic hierarchies, which ART's verifier accepts across files.
//! - [`Program::build_xrefs`] sweeps all code once, in parallel, into a
//!   compressed reverse-reference index ([`Program::xrefs_to_method`] and
//!   friends) whose queries are two array lookups. The methods and fields
//!   that method handles name are filed apart
//!   ([`Program::handle_refs_to_method`]).
//! - A framework class set ([`classset`], [`Program::set_framework`]) joins
//!   the platform's declarations to the hierarchy: every walk above sees
//!   through its classes, and a member found there resolves to
//!   [`ExternalKind::Framework`].
//! - The declarations view ([`Program::class_decl`],
//!   [`Program::method_decl`], [`Program::field_decl`]) answers alike for DEX
//!   classes, from their system annotations and static values, and for
//!   framework classes; [`Program::call_site`] and
//!   [`Program::method_handle`] decode call sites and method handles into
//!   program ids.
//! - An entry need not pass `Dex::verify` first. The model bounds its work
//!   by the size of each entry, so items that overlap or are shared at a
//!   scale no compiler writes cost memory and time in proportion to the
//!   input; what it refuses or leaves out is an [`Error::Oversized`] or an
//!   [`Anomaly`] (see [`Program::add_dex_with`]).
//!
//! # Example
//!
//! ```no_run
//! use dexrs_model::{Program, Role};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = std::fs::read("classes.dex")?;
//! let dex = dexrs_format::Dex::open(&bytes)?;
//! let mut program = Program::new();
//! program.add_dex("classes.dex", dex, Role::Primary)?;
//! program.finish()?;
//! program.build_xrefs();
//! let symbols = program.symbols();
//! if let Some(ty) = symbols.lookup_type("Ljava/lang/StringBuilder;") {
//!     println!("{} sites create or check {}", program.xrefs_to_type(ty).len(), symbols.java_name(ty));
//! }
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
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

mod callsite;
pub mod classset;
mod decl;
mod error;
mod framework;
mod hierarchy;
pub mod ids;
mod program;
mod resolve;
mod symbols;
mod table;
#[cfg(test)]
mod testing;
mod xrefs;

pub use callsite::{CallSiteSym, HandleTarget, MethodHandleSym};
pub use classset::ClassSet;
pub use decl::{
    Annotated, ClassDecl, Enclosing, FieldDecl, FrameworkMethod, MAX_DECL_TEXT, MethodDecl,
    ParamDecl, ProgramAnnotation, ProgramValue,
};
pub use error::{Error, Result};
pub use hierarchy::{ChainEnd, Lub, Subtype, SuperclassChain};
pub use ids::{
    CallSiteId, ClassId, DexId, FieldId, MethodHandleId, MethodId, ProtoId, StringId, TypeId,
};
pub use program::{
    Anomaly, ClassDef, CodeError, DexInfo, DexMap, FieldDef, MethodDef, Program, Role,
};
pub use resolve::{ExternalKind, InvokeKind, Overridden, Resolution};
pub use symbols::{FieldSym, MethodSym, PackageHint, ProtoSym, Symbols};
pub use xrefs::{Callees, MAX_SITES, Site, XrefStats};

/// The primitive types, defined once in `dexrs-format` and re-exported here
/// so that the crates above the model take it from the model.
pub use dexrs_format::Prim;

/// Per-file types that appear in the model's public API, re-exported so that
/// a consumer of the model does not need `dexrs-format` or `dexrs-insn` for
/// them. They are the same types, not copies.
pub use dexrs_format::{
    AccessFlags, CallSiteIdx, ClassDefIdx, Dex, FieldIdx, MethodHandleIdx, MethodHandleKind,
    MethodIdx, Offset, ProtoIdx, StringIdx, TypeIdx, TypeKind,
};
pub use dexrs_insn::{CodeUnit, Opcode, RefKind};
