//! The crate's error type: plugin options that cannot be resolved against the schema, and
//! JSON that does not decode into one of the plugin API's encodings.

use std::fmt;

use dexrs_json::JsonError;

/// Result alias of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Why plugin options could not be resolved, or a JSON encoding could not be decoded.
///
/// Every option error is a usage error of the CLI (exit status 2, `docs/PLUGINS.md` §5);
/// its message names the plugin, the option and the value as the user wrote them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// `--plugins` or `-P` names a plugin no available plugin has as its id.
    UnknownPlugin {
        /// The id as written.
        id: Box<str>,
    },
    /// `-P` sets an option of a plugin that is not enabled.
    NotEnabled {
        /// The plugin's id.
        plugin: Box<str>,
        /// The option's name.
        option: Box<str>,
    },
    /// `-P` names an option the plugin's schema does not declare.
    UnknownOption {
        /// The plugin's id.
        plugin: Box<str>,
        /// The option's name as written.
        option: Box<str>,
    },
    /// A value that is not of the option's kind (`yes` for an integer, `2` for a boolean).
    BadValue {
        /// The option, `<plugin>.<option>`.
        key: Box<str>,
        /// The value as written.
        value: Box<str>,
        /// What the option takes, as the listing prints it (`a boolean`, `an integer`).
        expected: &'static str,
    },
    /// An integer outside the option's range.
    OutOfRange {
        /// The option, `<plugin>.<option>`.
        key: Box<str>,
        /// The value.
        value: i64,
        /// The smallest value the option takes.
        min: i64,
        /// The largest value the option takes.
        max: i64,
    },
    /// A value that is not one of the option's choices.
    NotAChoice {
        /// The option, `<plugin>.<option>`.
        key: Box<str>,
        /// The value as written.
        value: Box<str>,
        /// The choices.
        choices: &'static [&'static str],
    },
    /// A setting that is not `<plugin>.<option>=<value>`.
    MalformedSetting {
        /// The setting as written.
        setting: Box<str>,
    },
    /// One option set twice.
    SetTwice {
        /// The option, `<plugin>.<option>`.
        key: Box<str>,
    },
    /// An option schema whose default does not fit its kind, or that declares a name twice:
    /// a defect of the plugin, found when the plugin is enabled.
    BadSchema {
        /// The plugin's id.
        plugin: &'static str,
        /// The option's name.
        option: &'static str,
        /// What is wrong.
        reason: &'static str,
    },
    /// JSON text that does not parse.
    Json(JsonError),
    /// JSON that parses but is not the encoding asked for.
    Decode {
        /// What was being decoded (`value`, `pipeline response`, ...).
        what: &'static str,
        /// What was wrong.
        reason: Box<str>,
    },
}

impl Error {
    /// A decoding error of `what`.
    pub(crate) fn decode(what: &'static str, reason: impl Into<Box<str>>) -> Self {
        Self::Decode {
            what,
            reason: reason.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPlugin { id } => write!(f, "unknown plugin `{id}`"),
            Self::NotEnabled { plugin, option } => write!(
                f,
                "`-P {plugin}.{option}` sets an option of plugin `{plugin}`, which is not \
                 enabled (--plugins {plugin})"
            ),
            Self::UnknownOption { plugin, option } => {
                write!(f, "plugin `{plugin}` has no option `{option}`")
            }
            Self::BadValue {
                key,
                value,
                expected,
            } => write!(f, "`-P {key}={value}`: the option takes {expected}"),
            Self::OutOfRange {
                key,
                value,
                min,
                max,
            } => write!(
                f,
                "`-P {key}={value}`: the option takes an integer from {min} to {max}"
            ),
            Self::NotAChoice {
                key,
                value,
                choices,
            } => write!(
                f,
                "`-P {key}={value}`: the option takes one of {}",
                choices.join(", ")
            ),
            Self::MalformedSetting { setting } => write!(
                f,
                "`-P {setting}`: a setting is written <plugin>.<option>=<value>"
            ),
            Self::SetTwice { key } => write!(f, "option `{key}` set twice"),
            Self::BadSchema {
                plugin,
                option,
                reason,
            } => write!(f, "plugin `{plugin}`, option `{option}`: {reason}"),
            Self::Json(e) => write!(f, "malformed JSON: {e}"),
            Self::Decode { what, reason } => write!(f, "malformed {what}: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<JsonError> for Error {
    fn from(e: JsonError) -> Self {
        Self::Json(e)
    }
}
