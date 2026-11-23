//! [`Error`] and [`Result`] of the Kotlin metadata decoder.

use std::fmt;

use dexrs_format::Offset;

/// The result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while reading a `kotlin.Metadata` annotation.
///
/// Errors about the annotation give the DEX offset of the annotation or of the string
/// at fault. Positions in protobuf errors (`at`) are byte offsets into the bytes that
/// `BitEncoding` decoded from `d1`; an error found while reading the decoded messages
/// gives the offset where the message it concerns starts (its first byte, after its tag
/// and length). Index errors carry the index as the metadata stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The DEX layer failed while reading the annotation or one of its strings.
    Format(dexrs_format::Error),
    /// An element of the annotation does not have the type `kotlin.Metadata` declares
    /// for it, for example a `d1` that is not an array of strings.
    BadElement {
        /// The element's name (`k`, `mv`, `d1`, ...).
        name: &'static str,
        /// What the element must hold.
        expected: &'static str,
        /// Where the annotation starts in the DEX file.
        at: Offset,
    },
    /// A string of the annotation cannot be used: malformed MUTF-8, or a lone
    /// surrogate where a name is needed.
    BadString {
        /// The element the string belongs to.
        element: &'static str,
        /// The string's position in the element's array (0 for a single string).
        index: usize,
        /// Where the string's data starts in the DEX file, when it was read from one.
        at: Option<Offset>,
    },
    /// The strings of `d1` and `d2` together take more memory than
    /// [`MAX_HEADER_SIZE`](crate::MAX_HEADER_SIZE) allows.
    HeaderTooLarge {
        /// The limit, in bytes.
        limit: usize,
        /// Where the annotation starts in the DEX file.
        at: Offset,
    },
    /// The annotation has no metadata version (`mv` is absent or empty).
    MissingVersion,
    /// The metadata version has fewer than three numbers, more than 1024, or a negative
    /// one.
    BadVersion {
        /// How many numbers `mv` holds (as far as they were counted: at most one more
        /// than the limit).
        len: usize,
    },
    /// The metadata version is older than 1.1.0, the version Kotlin 1.0 wrote, which no
    /// reader of the current format accepts.
    UnsupportedVersion {
        /// The major version.
        major: i32,
        /// The minor version.
        minor: i32,
        /// The patch version.
        patch: i32,
    },
    /// The kind of the annotation needs protobuf data, but `d1` is empty.
    MissingData,
    /// The protobuf input ends inside a value.
    Truncated {
        /// Where the value starts.
        at: usize,
    },
    /// A protobuf varint runs longer than ten bytes.
    MalformedVarint {
        /// Where the varint starts.
        at: usize,
    },
    /// A protobuf tag has field number zero.
    InvalidTag {
        /// Where the tag starts.
        at: usize,
    },
    /// A protobuf tag has wire type 6 or 7, which the format does not define.
    InvalidWireType {
        /// Where the tag starts.
        at: usize,
        /// The wire type.
        wire_type: u8,
    },
    /// A protobuf end-group tag closes no group, or closes another field's group, or a
    /// group is not closed before its message ends.
    BadGroup {
        /// Where the offending tag, or the end of the message, is.
        at: usize,
    },
    /// A protobuf length is negative.
    NegativeLength {
        /// Where the length starts.
        at: usize,
    },
    /// Protobuf messages or groups are nested deeper than
    /// [`MAX_DEPTH`](crate::wire::MAX_DEPTH).
    TooDeep {
        /// Where the message that is one level too deep starts.
        at: usize,
    },
    /// A protobuf stream is larger than [`MAX_SIZE`](crate::wire::MAX_SIZE).
    TooLarge {
        /// The stream's size in bytes.
        size: usize,
    },
    /// Decoding would build more than its allocation budget allows
    /// ([`MAX_DECODED_SIZE`](crate::schema::MAX_DECODED_SIZE) for one metadata).
    BudgetExceeded {
        /// The budget, in bytes.
        limit: usize,
    },
    /// A required field of a message is missing.
    MissingField {
        /// The message, as the schema names it.
        message: &'static str,
        /// The field, as the schema names it.
        field: &'static str,
        /// Where the message starts.
        at: usize,
    },
    /// A string index lies outside the string table: the records of
    /// `StringTableTypes`, or `d2` for a record that takes its string from there.
    StringIndex {
        /// The index.
        index: i32,
        /// The number of strings it had to be below.
        len: usize,
    },
    /// A type index lies outside the type table.
    TypeIndex {
        /// The index.
        index: i32,
        /// The size of the type table.
        len: usize,
    },
    /// A version requirement index lies outside the version requirement table, and
    /// the metadata is too new (1.4 or later) for that to be ignored.
    VersionRequirementIndex {
        /// The index.
        index: i32,
        /// The size of the table.
        len: usize,
    },
    /// A type names no classifier: no class, type alias or type parameter.
    NoClassifier {
        /// Where the type starts.
        at: usize,
    },
    /// A type refers to a type parameter, by name, that no enclosing declaration
    /// declares.
    UnknownTypeParameter {
        /// The string index of the name.
        name: i32,
        /// Where the type starts.
        at: usize,
    },
    /// A type argument other than `*` has no type.
    MissingTypeArgument {
        /// Where the argument starts.
        at: usize,
    },
    /// A declaration lacks a type the format requires.
    MissingType {
        /// Which type: `function return type`, `property return type`,
        /// `value parameter type`, `type alias underlying type` or
        /// `type alias expanded type`.
        what: &'static str,
        /// Where the declaration starts.
        at: usize,
    },
    /// An enum entry has no name.
    EnumEntryWithoutName {
        /// Where the enum entry starts.
        at: usize,
    },
    /// An annotation argument is flagged unsigned but its type is not an integer type.
    UnsignedNonInteger {
        /// Where the value starts.
        at: usize,
    },
    /// A class literal of an annotation argument has a negative array dimension count.
    BadArrayDimension {
        /// The count.
        count: i32,
        /// Where the value starts.
        at: usize,
    },
    /// A property whose getter or setter flags are absent names a visibility Kotlin does
    /// not define (6 or 7), so the accessor flags cannot be derived from it.
    UndefinedVisibility {
        /// The property's flags.
        flags: i32,
        /// Where the property starts.
        at: usize,
    },
    /// A resolved name is not valid Unicode: a substring or a character replacement of
    /// the string table split a surrogate pair.
    BadName {
        /// The string index.
        index: i32,
    },
    /// Types are nested deeper than [`MAX_TYPE_DEPTH`](crate::km::MAX_TYPE_DEPTH), as a
    /// cycle in the type table makes them.
    TypeTooDeep {
        /// Where the type that is one level too deep starts.
        at: usize,
    },
    /// Resolving the types of one metadata would produce more than
    /// [`MAX_TYPES`](crate::km::MAX_TYPES) type nodes, as type table entries that refer
    /// to each other repeatedly make it.
    TooManyTypes {
        /// Where the type that is one too many starts.
        at: usize,
    },
}

impl Error {
    /// The error's kind, the variant's name (`UnsupportedVersion`, `Truncated`, ...): the
    /// key under which the Kotlin plan counts decode errors in the report.
    #[must_use]
    pub fn kind_name(&self) -> String {
        let debug = format!("{self:?}");
        let end = debug
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(debug.len());
        debug.get(..end).unwrap_or("Error").to_owned()
    }
}

impl From<dexrs_format::Error> for Error {
    fn from(e: dexrs_format::Error) -> Self {
        Self::Format(e)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(e) => write!(f, "{e}"),
            Self::BadElement { name, expected, at } => {
                write!(
                    f,
                    "kotlin.Metadata element {name} of the annotation at {at} is not {expected}"
                )
            }
            Self::BadString { element, index, at } => {
                write!(
                    f,
                    "kotlin.Metadata element {element}: string {index} is not valid"
                )?;
                match at {
                    Some(at) => write!(f, " (string data at {at})"),
                    None => Ok(()),
                }
            }
            Self::HeaderTooLarge { limit, at } => write!(
                f,
                "kotlin.Metadata strings of the annotation at {at} take more than {limit} bytes"
            ),
            Self::MissingVersion => f.write_str("kotlin.Metadata has no metadata version (mv)"),
            Self::BadVersion { len } => {
                write!(
                    f,
                    "kotlin.Metadata version (mv) of {len} numbers is malformed"
                )
            }
            Self::UnsupportedVersion {
                major,
                minor,
                patch,
            } => write!(
                f,
                "kotlin.Metadata version {major}.{minor}.{patch} is older than 1.1.0"
            ),
            Self::MissingData => f.write_str("kotlin.Metadata has no data (d1) for its kind"),
            Self::Truncated { at } => write!(f, "protobuf value at {at} is truncated"),
            Self::MalformedVarint { at } => write!(f, "protobuf varint at {at} is malformed"),
            Self::InvalidTag { at } => write!(f, "protobuf tag at {at} has field number 0"),
            Self::InvalidWireType { at, wire_type } => {
                write!(f, "protobuf tag at {at} has invalid wire type {wire_type}")
            }
            Self::BadGroup { at } => write!(f, "protobuf group is not closed properly at {at}"),
            Self::NegativeLength { at } => write!(f, "protobuf length at {at} is negative"),
            Self::TooDeep { at } => write!(f, "protobuf message at {at} is nested too deeply"),
            Self::TooLarge { size } => write!(f, "protobuf stream of {size} bytes is too large"),
            Self::BudgetExceeded { limit } => {
                write!(f, "metadata decodes to more than {limit} bytes")
            }
            Self::MissingField { message, field, at } => {
                write!(
                    f,
                    "required field {message}.{field} is missing from the message at {at}"
                )
            }
            Self::StringIndex { index, len } => {
                write!(f, "string index {index} is out of range (len {len})")
            }
            Self::TypeIndex { index, len } => {
                write!(f, "type table index {index} is out of range (len {len})")
            }
            Self::VersionRequirementIndex { index, len } => {
                write!(
                    f,
                    "version requirement index {index} is out of range (len {len})"
                )
            }
            Self::NoClassifier { at } => {
                write!(f, "type at {at} has no class, type alias or type parameter")
            }
            Self::UnknownTypeParameter { name, at } => {
                write!(
                    f,
                    "type at {at}: no type parameter is named by string {name}"
                )
            }
            Self::MissingTypeArgument { at } => {
                write!(f, "type argument at {at} is not * and has no type")
            }
            Self::MissingType { what, at } => {
                write!(f, "{what} is missing from the declaration at {at}")
            }
            Self::EnumEntryWithoutName { at } => write!(f, "enum entry at {at} has no name"),
            Self::UnsignedNonInteger { at } => write!(
                f,
                "unsigned annotation argument at {at} has a non-integer type"
            ),
            Self::BadArrayDimension { count, at } => {
                write!(
                    f,
                    "class literal at {at} has a negative array dimension count {count}"
                )
            }
            Self::UndefinedVisibility { flags, at } => write!(
                f,
                "property at {at}: flags {flags:#x} name an undefined visibility for default \
                 accessor flags"
            ),
            Self::BadName { index } => write!(f, "string {index} resolves to invalid Unicode"),
            Self::TypeTooDeep { at } => write!(f, "type at {at} is nested too deeply"),
            Self::TooManyTypes { at } => {
                write!(
                    f,
                    "metadata resolves to too many types (at the type at {at})"
                )
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Format(e) => Some(e),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_the_problem_and_its_position() {
        assert_eq!(
            Error::Truncated { at: 7 }.to_string(),
            "protobuf value at 7 is truncated"
        );
        assert_eq!(
            Error::MissingField {
                message: "Class",
                field: "fq_name",
                at: 12
            }
            .to_string(),
            "required field Class.fq_name is missing from the message at 12"
        );
        assert_eq!(
            Error::NoClassifier { at: 40 }.to_string(),
            "type at 40 has no class, type alias or type parameter"
        );
        assert_eq!(
            Error::BadElement {
                name: "d1",
                expected: "an array of strings",
                at: Offset(0x1234)
            }
            .to_string(),
            "kotlin.Metadata element d1 of the annotation at 0x1234 is not an array of strings"
        );
        assert_eq!(
            Error::BadString {
                element: "d2",
                index: 3,
                at: Some(Offset(0x88))
            }
            .to_string(),
            "kotlin.Metadata element d2: string 3 is not valid (string data at 0x88)"
        );
        assert_eq!(
            Error::StringIndex { index: -1, len: 3 }.to_string(),
            "string index -1 is out of range (len 3)"
        );
    }

    #[test]
    fn format_errors_keep_their_source() {
        let inner = dexrs_format::Error::BadMagic { found: [0; 8] };
        let e = Error::from(inner.clone());
        assert_eq!(e, Error::Format(inner));
        assert!(std::error::Error::source(&e).is_some());
        assert!(std::error::Error::source(&Error::NoClassifier { at: 0 }).is_none());
    }
}
