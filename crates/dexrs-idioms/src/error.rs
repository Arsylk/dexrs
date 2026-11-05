//! The crate's error type: what [`Plan::new`](crate::Plan::new) refuses.

use std::fmt;

use dexrs_model::ClassId;

/// An inconsistency in the parts a plan is built from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A class is listed in two units (by their top-level classes).
    ClassInTwoUnits {
        /// The class.
        class: ClassId,
        /// The top-level class of the first unit that lists it.
        first: ClassId,
        /// The top-level class of the second unit that lists it.
        second: ClassId,
    },
    /// Two units have the same top-level class.
    DuplicateUnit {
        /// The top-level class.
        top: ClassId,
    },
    /// There are more units or classes than a `u32` id can number.
    TooMany {
        /// What overflowed.
        what: &'static str,
        /// How many there were.
        count: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClassInTwoUnits {
                class,
                first,
                second,
            } => write!(
                f,
                "class {class} is listed in the units of {first} and of {second}"
            ),
            Self::DuplicateUnit { top } => write!(f, "two units have the top-level class {top}"),
            Self::TooMany { what, count } => write!(f, "too many {what}: {count}"),
        }
    }
}

impl std::error::Error for Error {}

/// The crate's result type.
pub type Result<T> = std::result::Result<T, Error>;
