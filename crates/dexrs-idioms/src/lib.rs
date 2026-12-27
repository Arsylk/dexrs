//! javac, d8 and R8 idiom recovery: AST-to-AST passes, JLS typing of printed forms, legalise.
//!
//! The contract is `docs/DECOMPILE.md` §2 (the plan) and §8 (the passes). This crate holds:
//!
//! - **The plan** ([`Plan`]): the program-wide state every unit shares, which
//!   `dexrs-decompile` computes once and builds with [`Plan::new`] from [`PlanParts`]: the
//!   units ([`UnitPlan`], [`UnitId`]), the alias table and name environment the printer
//!   reads, the throws table ([`MethodThrows`]), the references declarations make
//!   ([`DeclRefs`]), the framework identity ([`FrameworkInfo`]), the types Java's rules
//!   name ([`KnownTypes`]), once [`Plan::with_inner`] gives it, the inner-class
//!   decisions ([`InnerTable`], [`InnerDecision`], computed by [`inner_table()`]), and the
//!   framework constructors that keep `this` to themselves ([`ThisKeepingCtors`], the
//!   built-in [`FRAMEWORK_CTORS`] unless [`Plan::with_this_keeping_ctors`] replaces them).
//! - **The pass framework**: what a pass reads ([`UnitFacts`], [`MethodFacts`]), the
//!   [`Pass`] trait, the pass lists in table order ([`common_passes`], [`pass_list`],
//!   [`COMMON_ORDER`], [`IdiomTarget`]), the fixpoint driver ([`run_fixpoint`], at most
//!   [`MAX_ROUNDS`] rounds, under a [`Fuel`](dexrs_ir::Fuel) budget) and the legalise hook
//!   ([`run_legalise`], [`run_idioms`]). The passes themselves live in [`class`] and
//!   [`expr`], which register them.
//! - **JLS typing**: [`Scope`], [`java_type`] (the type javac gives a printed expression)
//!   and [`check_types`] (assignment and argument compatibility, which finish runs on every
//!   body), each under a work budget ([`java_type_with_fuel`], [`check_types_with_fuel`]
//!   charge the caller's fuel), with the conversions between `dexrs-types` and `dexrs-ast`
//!   types ([`type_to_jtype`], [`jtype_to_type`]) and an index of a unit's declarations
//!   ([`UnitIndex`]) that the scopes of one unit share.
//! - **Helpers for the passes**: walking, finding and rewriting statements and expressions
//!   ([`walk`]), reference queries ([`referring_classes`],
//!   [`UnitFacts::all_refs_in_unit`], [`printed_refs`], [`printed_refs_without`]), hiding
//!   with reasons ([`hide`]), and the parameter types of a superclass constructor as a
//!   subclass sees them ([`seen_super_ctor_params`]), which the constructor prologue's
//!   `super(..)` defaults and `dexrs-decompile`'s stubs cast to.
//!
//! # Determinism and bounds
//!
//! Nothing here iterates a hash map into its output; the driver runs passes in list order.
//! Every walk is bounded by a depth ([`walk::WALK_DEPTH`]), the driver charges fuel per
//! pass run in proportion to the unit, and every typing query spends work units from a
//! budget, so hostile input cannot make the idioms loop or recurse without bound.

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

mod check;
pub mod class;
mod driver;
mod error;
pub mod expr;
mod facts;
pub mod hide;
mod index;
mod inner_table;
mod plan;
mod refs;
mod scope;
pub mod tidy;
mod typing;
pub mod walk;

pub use check::{
    TypeError, TypeErrorKind, check_expr, check_expr_with_fuel, check_synth, check_types,
    check_types_with_fuel,
};
pub use class::framework_ctors::{
    ATTACH_INTERFACE, FRAMEWORK_CTORS, QUIET_CREATIONS, ThisKeepingCtor, ThisKeepingCtors,
};
pub use class::prologue::{kotlin_prologue, seen_super_ctor_params};
pub use driver::{
    COMMON_ORDER, FixpointReport, IdiomTarget, JAVA_ORDER, LEGALISE, MAX_ROUNDS, Pass, PassRun,
    common_passes, legalise_pass, pass_list, run_fixpoint, run_fixpoint_and_legalise, run_idioms,
    run_legalise, run_legalise_with, target_passes,
};
pub use error::{Error, Result};
pub use facts::{MethodFacts, UnitFacts};
pub use index::UnitIndex;
pub use inner_table::inner_table;
pub use plan::{
    ClassAccess, DeclRefs, FrameworkInfo, HiddenBridge, HierarchyPlan, InnerDecision, InnerTable,
    KnownTypes, KotlinPlan, MethodThrows, MissingMethod, MissingName, NarrowedMethod, PassedCtor,
    Plan, PlanParts, RefKey, StagePlan, UnitId, UnitParts, UnitPlan,
};
pub use refs::{
    PlacementIndex, PrintedRefs, printed_classes, printed_refs, printed_refs_without,
    referring_classes,
};
pub use scope::Scope;
pub use typing::{
    STEPS_BASE, STEPS_PER_NODE, java_type, java_type_with_fuel, jtype_to_type, owner_from_j,
    owner_to_j, type_to_jtype,
};
