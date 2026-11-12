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
    /// The plan refused the hooks, or a JVM helper failure stopped the run
    /// ([`DecompileError`]); [`export`](crate::export()) wrote nothing.
    Decompile(DecompileError),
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
            Self::Decompile(e) => write!(f, "{e}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Decompile(e) => Some(e),
            Self::Framework(_) => None,
        }
    }
}

impl From<DecompileError> for Error {
    fn from(e: DecompileError) -> Self {
        Self::Decompile(e)
    }
}

/// Why [`decompile_unit`](crate::decompile_unit()), [`decompile_units`](crate::decompile_units())
/// or [`export`](crate::export()) did not run (`docs/DECOMPILE.md` §12, `docs/PLUGINS.md`
/// §3.2). With [`Hooks::none`](crate::Hooks::none) and a plan computed with it, neither can
/// occur.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DecompileError {
    /// The hooks or options differ from what the plan recorded: the enabled plugins with
    /// their versions, the plugins' options, the registered pipelines with their versions,
    /// the JVM helper's identity or absence, or whether an IR stage runs.
    HooksMismatch,
    /// A JVM helper infrastructure failure stopped the run (`docs/DEOBF.md` §3.4): the
    /// plan's fatal error, or the failure the IR stage met when it ran again for a
    /// consumer (`ir_of`), as its message.
    Stage(Box<str>),
}

impl fmt::Display for DecompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HooksMismatch => f.write_str(
                "the hooks differ from those the plan was computed with (plugins, options, \
                 pipelines or JVM helper)",
            ),
            Self::Stage(m) => write!(f, "the IR stage stopped the run: {m}"),
        }
    }
}

impl std::error::Error for DecompileError {}
