//! Type inference: the lattice, the constraints and the solver with repairs, and generic
//! signatures.
//!
//! The contract is `docs/TYPES.md` and `docs/DECOMPILE.md` §5. Dalvik registers are
//! untyped; the lifter's [`TypeHint`](dexrs_ir::TypeHint)s record only what the bytecode
//! proves. This crate assigns a [`Type`] to every IR value and to every use of a constant:
//!
//! - [`lattice`]: [`Type`] (exact primitives, class types with generic arguments, arrays,
//!   `null`, type variables, holes and `Bottom`), the primitive widening order and the
//!   [`Candidates`] sets of undecided values. The reference order is `dexrs-model`'s
//!   hierarchy, framework classes included when a class set is joined.
//! - [`signature`]: the parser of generic signatures, the complete grammar of JVMS
//!   §4.7.9.1, with byte positions in its errors.
//! - [`UnitSignatures`]: the generic declarations of one unit, built once through the
//!   declarations view before the unit's methods are inferred, validated against the
//!   descriptors with the alignment rule of `docs/DECOMPILE.md` §5; the framework
//!   methods `Extern` calls name are kept under their entry, found by
//!   [`resolve_framework_method`] (`docs/DEOBF.md` §2.2).
//! - [`DeclaredTypes`]: what a method declares about itself (its prototype taken
//!   generically, its local bindings with their declared types, Kotlin facts).
//! - [`fold_zero_phis`]: the IR step before inference that turns a phi of zeros into a
//!   constant, which has a type per use.
//! - [`infer`]: the constraints of `docs/TYPES.md` §3 solved by a worklist under a
//!   [`Fuel`](dexrs_ir::Fuel) budget, repairs before conflicts, defaults and marks, into a
//!   [`TypeTable`].
//!
//! # Example
//!
//! ```no_run
//! use dexrs_ir::Fuel;
//! use dexrs_model::Program;
//! use dexrs_types::{DeclaredTypes, UnitSignatures, infer};
//!
//! # fn run(program: &Program<'_>, ir: &dexrs_ir::MethodIr) {
//! // Once per unit, before its methods are inferred.
//! let sigs = UnitSignatures::of_irs(program, [ir]);
//! // Once per method.
//! let decl = DeclaredTypes::of_method(ir, program, &sigs);
//! let table = infer(ir, program, &decl, &sigs, &mut Fuel::new(1_000_000));
//! for (i, ty) in table.values().iter().enumerate() {
//!     println!("v{i}: {}", ty.java(program.symbols()));
//! }
//! # }
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there, and hand-built IR names its values with single letters. The lints stay on
// for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic,
        clippy::many_single_char_names
    )
)]

mod declared;
mod error;
mod framework;
mod infer;
pub mod lattice;
pub mod signature;
mod sigs;
mod table;
mod zero;

pub use declared::{DeclaredTypes, KotlinDecl, KotlinSlot};
pub use error::{Error, Result};
pub use framework::resolve_framework_method;
pub use infer::infer;
pub use lattice::{
    Candidates, MAX_TYPE_DEPTH, MAX_TYPE_NODES, Nullability, Type, TypeArg, TypeVar, TypeVarOwner,
    Variance, prim_lub, widens,
};
pub use signature::{
    ClassSignature, MethodSignature, SigClass, SigClassPart, SigType, SigTypeArg, SigTypeParam,
};
pub use sigs::{
    ClassGeneric, ExternGeneric, FieldGeneric, GenericScope, IgnoreReason, IgnoredSignature,
    MethodGeneric, PrintedDecls, SignaturesBuilder, SignedMember, TypeParam, UnitSignatures,
    erased_subtype,
};
pub use table::{
    Conversion, ErasureCast, LocalCopy, Marks, Repair, RepairKind, TypeCounts, TypeTable, UseAt,
    UseSite,
};
pub use zero::fold_zero_phis;
