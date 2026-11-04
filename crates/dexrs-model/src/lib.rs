//! Program model across DEX files: interned symbols, class hierarchy,
//! reference resolution and the reverse-reference index.
//!
//! The contract is `docs/MODEL.md`. The ids in [`ids`] are the program-wide
//! identities every layer above the file format talks in.

#![forbid(unsafe_code)]

pub mod ids;

pub use ids::{ClassId, DexId, FieldId, MethodId, ProtoId, StringId, TypeId};
