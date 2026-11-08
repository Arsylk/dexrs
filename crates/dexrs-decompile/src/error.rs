//! The crate's error type.

use std::fmt;
use std::path::PathBuf;

/// Result alias of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// What can fail in the decompiler's driver. A method that cannot be decompiled never
/// fails anything: it drops to a fallback tier (`docs/DECOMPILE.md` §11). These are the
/// failures of whole operations.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The embedded framework class set could not be loaded.
    Framework(String),
    /// Writing an exported file failed.
    Io {
        /// The file or directory.
        path: PathBuf,
        /// What the system reported.
        source: std::io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Framework(m) => f.write_str(m),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Framework(_) => None,
        }
    }
}
