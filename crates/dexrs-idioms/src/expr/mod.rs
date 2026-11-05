//! The expression and statement passes of `docs/DECOMPILE.md` §8: string concat, string
//! switch, enum switch, boxing, compound assignment, array initialisers, class literals,
//! assert, try-with-resources, for loops, for-each and generic casts; and legalise, which
//! runs after each fixpoint.
//!
//! This module is the registry the driver reads: [`passes`] lists the passes of the
//! fixpoint under their rows' names (see [`Pass::name`] and
//! [`COMMON_ORDER`](crate::COMMON_ORDER)), and [`legalise`] gives the legalise pass, named
//! [`LEGALISE`](crate::LEGALISE). Decisions about types go through
//! [`java_type`](crate::java_type), never the SSA type table.

use crate::driver::Pass;

/// The expression and statement passes of the fixpoint, each a `&'static` value of a
/// stateless pass type.
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    Vec::new()
}

/// The legalise pass; `None` until it is written, and the driver's legalise step is then a
/// no-op.
#[must_use]
pub fn legalise() -> Option<&'static dyn Pass> {
    None
}
