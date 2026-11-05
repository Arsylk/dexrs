//! The crate's error: why a method could not be structured.

use core::fmt;

use dexrs_ir::{BlockId, InstId, ValueId};
use dexrs_model::TypeId;

/// Why structuring a method failed (`docs/DECOMPILE.md` §11): the method then falls back
/// to the listing tier.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The work budget ran out (reason `budget`).
    Budget,
    /// Type inference left a value `Bottom` (reason `type Bottom`).
    Bottom {
        /// The first such value.
        value: ValueId,
    },
    /// A `NewInstance` whose `<init>` is missing, lies on more than one path, or whose
    /// object is used before it: no tier can print an uninitialised object.
    Uninitialised {
        /// The `NewInstance`, or the misplaced `<init>` call.
        inst: InstId,
        /// What is wrong.
        why: &'static str,
    },
    /// A control-flow graph whose multiple-entry cycles could not be split within the
    /// budget of duplicated nodes.
    Irreducible {
        /// The block at which splitting gave up.
        block: BlockId,
    },
    /// A handler whose own code is covered by a try range that leads back to it (other
    /// than a recognised monitor handler), or a try body that contains its own handler.
    ExceptionCycle {
        /// The handler block.
        handler: BlockId,
    },
    /// Try ranges whose handler lists cannot be nested as Java `try` statements.
    TryNesting {
        /// A block of the offending range.
        block: BlockId,
        /// What is wrong.
        why: &'static str,
    },
    /// A monitor handler whose `synchronized` region does not match: an exit that does
    /// not release the lock, a second lock of the same value, or a body that is not one
    /// region.
    Monitor {
        /// The monitor handler.
        handler: BlockId,
        /// What is wrong.
        why: &'static str,
    },
    /// The structured body would nest deeper than `dexrs_ast::MAX_DEPTH` allows.
    TooDeep,
    /// The IR breaks an invariant the structurer relies on.
    Malformed {
        /// What is wrong.
        what: &'static str,
        /// Where, when known.
        block: Option<BlockId>,
    },
    /// The code tests, casts to, allocates or names an array type whose element class
    /// the program does not intern, so no source type can name it.
    UnnamedType {
        /// The array type.
        ty: TypeId,
    },
    /// The completeness check (`docs/STRUCTURE.md` §4) failed: the body does not account
    /// for every instruction and edge exactly once.
    Incomplete {
        /// What is missing or duplicated.
        what: String,
    },
}

impl Error {
    /// The fallback reason this failure gives in the method report (`docs/DECOMPILE.md`
    /// §11): `budget`, `type Bottom`, or `structure: <kind>`.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::Budget => "budget",
            Self::Bottom { .. } => "type Bottom",
            Self::Uninitialised { .. } => "structure: uninitialised object",
            Self::Irreducible { .. } => "structure: irreducible",
            Self::ExceptionCycle { .. } => "structure: exception cycle",
            Self::TryNesting { .. } => "structure: try nesting",
            Self::Monitor { .. } => "structure: monitor region",
            Self::TooDeep => "structure: too deep",
            Self::Malformed { .. } => "structure: malformed",
            Self::UnnamedType { .. } => "structure: unnamed type",
            Self::Incomplete { .. } => "structure: incomplete",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Budget => f.write_str("the structuring budget ran out"),
            Self::Bottom { value } => write!(f, "type inference left {value} Bottom"),
            Self::Uninitialised { inst, why } => write!(f, "{inst}: {why}"),
            Self::Irreducible { block } => {
                write!(f, "irreducible control flow at {block} could not be split")
            }
            Self::ExceptionCycle { handler } => {
                write!(
                    f,
                    "handler {handler} is covered by a range that leads back to it"
                )
            }
            Self::TryNesting { block, why } => write!(f, "try ranges at {block}: {why}"),
            Self::Monitor { handler, why } => write!(f, "monitor handler {handler}: {why}"),
            Self::TooDeep => f.write_str("the structured body nests too deep"),
            Self::Malformed { what, block } => match block {
                Some(b) => write!(f, "{b}: {what}"),
                None => f.write_str(what),
            },
            Self::UnnamedType { ty } => write!(
                f,
                "the array type {ty} names an element class the program does not intern"
            ),
            Self::Incomplete { what } => write!(f, "completeness check failed: {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<dexrs_ir::FuelExhausted> for Error {
    fn from(_: dexrs_ir::FuelExhausted) -> Self {
        Self::Budget
    }
}

/// The crate's result.
pub type Result<T> = core::result::Result<T, Error>;
