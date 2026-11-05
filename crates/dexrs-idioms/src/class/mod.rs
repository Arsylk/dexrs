//! The class-structure passes of `docs/DECOMPILE.md` §8: inner and local classes, access
//! constructors, accessors, enums, anonymous classes, lambdas, outer access, field
//! initialisers, constructors, and the `JAVA` list's records.
//!
//! This module is the registry the driver reads ([`passes`]); each pass lives in a
//! submodule and is listed there under its row's name (see [`Pass::name`] and
//! [`COMMON_ORDER`](crate::COMMON_ORDER)). The driver orders the passes by the table, so the
//! order of the list here does not matter.

use crate::driver::Pass;

/// The class-structure passes, each a `&'static` value of a stateless pass type.
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    Vec::new()
}
