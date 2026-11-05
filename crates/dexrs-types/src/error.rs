//! The crate's error: a generic signature that does not follow the grammar.

use core::fmt;

/// An error of `dexrs-types`.
///
/// Inference itself never fails: what it cannot type becomes a hole or `Bottom` in the
/// [`TypeTable`](crate::TypeTable), and an exhausted budget is recorded there. Only the
/// signature parser of [`signature`](crate::signature) returns errors, each with the byte
/// position in the signature text where the grammar was broken.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A generic signature broke the JVMS §4.7.9.1 grammar at byte `at` of its text.
    Signature {
        /// The byte offset in the signature text.
        at: usize,
        /// What was expected or found there.
        what: &'static str,
    },
}

/// The result of the fallible functions of this crate.
pub type Result<T> = core::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signature { at, what } => write!(f, "malformed signature at byte {at}: {what}"),
        }
    }
}

impl std::error::Error for Error {}
