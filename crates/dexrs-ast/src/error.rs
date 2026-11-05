//! The crate's error type.

use std::fmt;

use crate::verify::BodyError;

/// An error of this crate.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A body failed the structural check ([`verify`](crate::verify())).
    Body(BodyError),
    /// A `.java.map` file could not be read.
    SourceMap {
        /// The 1-based line of the problem.
        line: usize,
        /// What is wrong.
        message: Box<str>,
    },
}

/// The crate's result type.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Body(e) => write!(f, "{e}"),
            Self::SourceMap { line, message } => write!(f, "source map line {line}: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Body(e) => Some(e),
            Self::SourceMap { .. } => None,
        }
    }
}

impl From<BodyError> for Error {
    fn from(e: BodyError) -> Self {
        Self::Body(e)
    }
}
