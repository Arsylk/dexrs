//! The error type of the program model.

use std::fmt;

use crate::ids::DexId;

/// Everything that can go wrong while building a [`Program`](crate::Program).
///
/// Queries never fail: they answer from the model that was built, and
/// whatever the model could not interpret is reported as an
/// [`Anomaly`](crate::Anomaly) instead.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A structure of a DEX entry could not be read, so the entry was not
    /// added. Symbols interned from the entry before the failure stay in the
    /// interner; no class and no [`DexId`] of the entry remain.
    Format {
        /// The id the entry would have had.
        dex: DexId,
        /// The entry's label, as given to [`Program::add_dex`](crate::Program::add_dex).
        name: Box<str>,
        /// What the format reader reported, with its file offset.
        source: dexrs_format::Error,
    },
    /// [`Program::add_dex`](crate::Program::add_dex) was called after
    /// [`Program::finish`](crate::Program::finish).
    Finished,
    /// The program already holds the 65,536 DEX entries a [`DexId`] can name.
    TooManyDexFiles,
    /// A table of the model outgrew its 32-bit ids or offsets.
    CapacityExceeded {
        /// Which table.
        what: &'static str,
    },
    /// Reading the entry would take more of `what` (string bytes, class
    /// members, interface or parameter list entries) than the entry has
    /// bytes, so the entry was not added. Items that do not alias one
    /// another cannot get here; overlapping string data or class data, or
    /// type lists shared at a scale no compiler writes, can, and would
    /// otherwise cost memory that grows with the square of the file's size.
    /// Symbols interned from the entry before the failure stay in the
    /// interner, as with [`Error::Format`].
    Oversized {
        /// The id the entry would have had.
        dex: DexId,
        /// The entry's label, as given to [`Program::add_dex`](crate::Program::add_dex).
        name: Box<str>,
        /// What would have passed the limit.
        what: &'static str,
        /// The limit: the number of bytes of the entry (of the whole
        /// container for a logical file of a version 041 container).
        limit: u64,
    },
    /// Bytes given to [`ClassSet::from_bytes`](crate::classset::ClassSet::from_bytes)
    /// are not a class set of a version this crate reads, or an offset,
    /// count, index or string in them is out of bounds or malformed.
    ClassSet {
        /// The byte offset in the class set where the problem was found.
        at: u64,
        /// What is wrong.
        what: &'static str,
    },
    /// A record given to
    /// [`ClassSetBuilder::add`](crate::classset::ClassSetBuilder::add) is not
    /// well formed, or the set being built outgrew the format's 32-bit
    /// indices.
    ClassRecord {
        /// The descriptor of the class the record describes.
        class: Box<str>,
        /// What is wrong.
        what: &'static str,
    },
    /// [`Program::set_framework`](crate::Program::set_framework) was called
    /// after [`Program::finish`](crate::Program::finish).
    FrameworkAfterFinish,
    /// A call site or method handle cannot be translated into program ids:
    /// its entry is not one of the program's, its index or an index it holds
    /// lies past its table, or it is a method handle of a kind the format
    /// does not define.
    BadItem {
        /// The entry.
        dex: DexId,
        /// What could not be translated.
        what: &'static str,
        /// The offending index or value.
        index: u32,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Format { dex, name, source } => write!(f, "{dex} ({name}): {source}"),
            Error::Finished => f.write_str("the program is finished; no DEX entry can be added"),
            Error::TooManyDexFiles => f.write_str("more than 65536 DEX entries"),
            Error::CapacityExceeded { what } => write!(f, "too many {what} for 32-bit ids"),
            Error::Oversized {
                dex,
                name,
                what,
                limit,
            } => write!(
                f,
                "{dex} ({name}): its items overlap or are shared so that its {what} would pass \
                 its size of {limit} bytes"
            ),
            Error::ClassSet { at, what } => write!(f, "class set at byte {at}: {what}"),
            Error::ClassRecord { class, what } => write!(f, "class set record {class}: {what}"),
            Error::FrameworkAfterFinish => {
                f.write_str("the program is finished; a framework class set must be set before")
            }
            Error::BadItem { dex, what, index } => write!(f, "{dex}: {what} {index}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Format { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The result type of the program model.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_name_the_entry_and_the_cause() {
        let e = Error::Format {
            dex: DexId(1),
            name: "classes2.dex".into(),
            source: dexrs_format::Error::BadLeb128 {
                at: dexrs_format::Offset(0x70),
            },
        };
        let text = e.to_string();
        assert!(text.starts_with("dex#1 (classes2.dex): "), "{text}");
        assert!(std::error::Error::source(&e).is_some());
        assert_eq!(
            Error::CapacityExceeded { what: "strings" }.to_string(),
            "too many strings for 32-bit ids"
        );
        assert!(std::error::Error::source(&Error::Finished).is_none());
        let oversized = Error::Oversized {
            dex: DexId(0),
            name: "classes.dex".into(),
            what: "string bytes",
            limit: 4096,
        };
        assert_eq!(
            oversized.to_string(),
            "dex#0 (classes.dex): its items overlap or are shared so that its string bytes would \
             pass its size of 4096 bytes"
        );
    }
}
