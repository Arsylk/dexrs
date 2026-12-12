//! Plugin options (`docs/PLUGINS.md` §5): the schema a plugin declares ([`OptionSpec`],
//! [`OptionKind`]), typed values ([`PluginValue`]), and the resolved options of a run
//! ([`PluginOptions`]): the enabled plugins and, for each, its complete option map with the
//! defaults filled in, validated against its schema.
//!
//! `-P <plugin>.<option>=<value>` settings are resolved by [`PluginOptions::resolve`]; every
//! way a setting can be wrong is an [`Error`] the CLI reports as a usage error.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::error::{Error, Result};
use crate::plugin::Plugin;

/// One option a plugin declares: its name (the part after `<plugin>.`), its kind, its default
/// and a one-line description for the plugin listing.
///
/// A plugin's schema is a `&'static [OptionSpec]`. A table whose defaults are all booleans or
/// integers is a plain `static`; one with text defaults (`PluginValue::Str` holds a
/// `Box<str>`, which a constant cannot build) is built once through `std::sync::LazyLock`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionSpec {
    /// The option's name: ASCII letters, digits and `-`, such as `max-table-size`.
    pub name: &'static str,
    /// What values it takes.
    pub kind: OptionKind,
    /// Its value when no setting names it; it must fit [`kind`](Self::kind).
    pub default: PluginValue,
    /// What it does, in one line.
    pub doc: &'static str,
}

/// What values an option takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionKind {
    /// `true` or `false` (also `yes` or `no`, in any case, as the jadx plugins accept).
    Bool,
    /// A decimal integer from `min` to `max`, both included.
    Int {
        /// The smallest value.
        min: i64,
        /// The largest value.
        max: i64,
    },
    /// Any text.
    Str,
    /// One of the listed words, exactly; the value is a [`PluginValue::Str`].
    Choice(&'static [&'static str]),
}

/// The value of a plugin option.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluginValue {
    /// A boolean option's value.
    Bool(bool),
    /// An integer option's value.
    Int(i64),
    /// A text or choice option's value.
    Str(Box<str>),
}

impl PluginValue {
    /// The boolean, for a [`Bool`](Self::Bool).
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The integer, for an [`Int`](Self::Int).
    #[must_use]
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// The text, for a [`Str`](Self::Str).
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// The value text that `report.json`, the cache key and the plugin listing write: `true` or
/// `false`, a decimal integer, or the text itself. Parsing it with the option's kind gives the
/// value back.
impl fmt::Display for PluginValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(n) => write!(f, "{n}"),
            Self::Str(s) => f.write_str(s),
        }
    }
}

impl OptionKind {
    /// What the kind takes, as messages and the plugin listing say it.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Bool => "a boolean (true or false)".to_owned(),
            Self::Int { min, max } => format!("an integer from {min} to {max}"),
            Self::Str => "text".to_owned(),
            Self::Choice(choices) => format!("one of {}", choices.join(", ")),
        }
    }

    /// Whether `value` is one this kind takes.
    #[must_use]
    pub fn fits(&self, value: &PluginValue) -> bool {
        match (self, value) {
            (Self::Bool, PluginValue::Bool(_)) | (Self::Str, PluginValue::Str(_)) => true,
            (Self::Int { min, max }, PluginValue::Int(n)) => min <= n && n <= max,
            (Self::Choice(choices), PluginValue::Str(s)) => choices.contains(&&**s),
            _ => false,
        }
    }
}

impl OptionSpec {
    /// Parses `text` as a value of this option of plugin `plugin`.
    ///
    /// # Errors
    ///
    /// [`Error::BadValue`] for text that is not of the option's kind, [`Error::OutOfRange`]
    /// for an integer outside its range, [`Error::NotAChoice`] for a word it does not list.
    pub fn parse(&self, plugin: &str, text: &str) -> Result<PluginValue> {
        let key = || format!("{plugin}.{}", self.name).into_boxed_str();
        match self.kind {
            OptionKind::Bool => {
                if ["true", "yes"].iter().any(|w| text.eq_ignore_ascii_case(w)) {
                    Ok(PluginValue::Bool(true))
                } else if ["false", "no"].iter().any(|w| text.eq_ignore_ascii_case(w)) {
                    Ok(PluginValue::Bool(false))
                } else {
                    Err(Error::BadValue {
                        key: key(),
                        value: text.into(),
                        expected: "a boolean (true or false)",
                    })
                }
            }
            OptionKind::Int { min, max } => {
                let n: i64 = text.parse().map_err(|_| Error::BadValue {
                    key: key(),
                    value: text.into(),
                    expected: "an integer",
                })?;
                if n < min || n > max {
                    return Err(Error::OutOfRange {
                        key: key(),
                        value: n,
                        min,
                        max,
                    });
                }
                Ok(PluginValue::Int(n))
            }
            OptionKind::Str => Ok(PluginValue::Str(text.into())),
            OptionKind::Choice(choices) => {
                if choices.contains(&text) {
                    Ok(PluginValue::Str(text.into()))
                } else {
                    Err(Error::NotAChoice {
                        key: key(),
                        value: text.into(),
                        choices,
                    })
                }
            }
        }
    }

    /// Checks the spec itself: a well-formed name, a non-empty range or choice list, and a
    /// default that fits the kind. Returns what is wrong.
    ///
    /// # Errors
    ///
    /// The defect, as a short phrase.
    pub fn check(&self) -> std::result::Result<(), &'static str> {
        if !is_name(self.name) {
            return Err("the name is not ASCII letters, digits and `-`");
        }
        match self.kind {
            OptionKind::Int { min, max } if min > max => return Err("the range is empty"),
            OptionKind::Choice([]) => return Err("the choice list is empty"),
            _ => {}
        }
        if !self.kind.fits(&self.default) {
            return Err("the default does not fit the kind");
        }
        Ok(())
    }
}

/// Whether `s` is a plugin id or option name: non-empty ASCII letters, digits and `-`.
pub(crate) fn is_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The resolved plugin options of a run (`docs/PLUGINS.md` §5): the enabled plugins and, for
/// each, its complete option map, defaults filled in, validated against its schema, keyed
/// `<plugin>.<option>`.
///
/// The default value enables nothing. `DecompileOptions` carries one; it is written to
/// `report.json` and to the cache key in key order ([`pairs`](Self::pairs)), and a plan
/// records it so that units decompiled with other options are refused.
#[derive(Clone, Debug, Default)]
pub struct PluginOptions {
    enabled: BTreeSet<Box<str>>,
    values: BTreeMap<Box<str>, PluginValue>,
    /// Option keys (`"<plugin>.<option>"`) explicitly set via [`set`](Self::set), rather than
    /// filled from schema defaults by [`enable`](Self::enable) or updated via
    /// [`set_default`](Self::set_default). Excluded from [`PartialEq`], [`Eq`], and [`Hash`]
    /// so options compare and hash strictly by value.
    explicit: BTreeSet<Box<str>>,
}

impl PartialEq for PluginOptions {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled && self.values == other.values
    }
}

impl Eq for PluginOptions {}

impl std::hash::Hash for PluginOptions {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.enabled.hash(state);
        self.values.hash(state);
    }
}

impl PluginOptions {
    /// No plugin enabled.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            enabled: BTreeSet::new(),
            values: BTreeMap::new(),
            explicit: BTreeSet::new(),
        }
    }

    /// Resolves the command line's plugin flags against the `available` plugins: `enabled`
    /// lists the ids `--plugins` names (repeats allowed), `settings` the `-P` settings in
    /// order, each `<plugin>.<option>=<value>`.
    ///
    /// # Errors
    ///
    /// The first problem found, ids before settings: [`Error::UnknownPlugin`] for an id no
    /// available plugin has, [`Error::BadSchema`] for a defective schema,
    /// [`Error::MalformedSetting`], [`Error::NotEnabled`] for an option of a plugin that is
    /// not enabled, [`Error::UnknownOption`], [`Error::SetTwice`], and the value errors of
    /// [`OptionSpec::parse`].
    pub fn resolve(available: &[&dyn Plugin], enabled: &[&str], settings: &[&str]) -> Result<Self> {
        let find = |id: &str| available.iter().copied().find(|p| p.id() == id);
        let mut out = Self::new();
        for id in enabled {
            let plugin = find(id).ok_or_else(|| Error::UnknownPlugin { id: (*id).into() })?;
            out.enable(plugin)?;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for setting in settings {
            let malformed = || Error::MalformedSetting {
                setting: (*setting).into(),
            };
            let (key, text) = setting.split_once('=').ok_or_else(malformed)?;
            let (id, option) = key.split_once('.').ok_or_else(malformed)?;
            if id.is_empty() || option.is_empty() {
                return Err(malformed());
            }
            let plugin = find(id).ok_or_else(|| Error::UnknownPlugin { id: id.into() })?;
            if !out.is_enabled(id) {
                return Err(Error::NotEnabled {
                    plugin: id.into(),
                    option: option.into(),
                });
            }
            if !seen.insert(key) {
                return Err(Error::SetTwice { key: key.into() });
            }
            out.set(plugin, option, text)?;
        }
        Ok(out)
    }

    /// Enables `plugin` with every option at its default; enabling it again changes nothing.
    ///
    /// # Errors
    ///
    /// [`Error::BadSchema`] when the plugin's id is not a well-formed name, a spec fails
    /// [`OptionSpec::check`], or two specs share a name.
    pub fn enable(&mut self, plugin: &dyn Plugin) -> Result<()> {
        let id = plugin.id();
        if self.enabled.contains(id) {
            return Ok(());
        }
        let specs = plugin.options();
        if !is_name(id) {
            return Err(Error::BadSchema {
                plugin: id,
                option: "",
                reason: "the plugin id is not ASCII letters, digits and `-`",
            });
        }
        for (i, spec) in specs.iter().enumerate() {
            spec.check().map_err(|reason| Error::BadSchema {
                plugin: id,
                option: spec.name,
                reason,
            })?;
            if specs.iter().take(i).any(|s| s.name == spec.name) {
                return Err(Error::BadSchema {
                    plugin: id,
                    option: spec.name,
                    reason: "the name is declared twice",
                });
            }
        }
        self.enabled.insert(id.into());
        for spec in specs {
            self.values
                .insert(format!("{id}.{}", spec.name).into(), spec.default.clone());
        }
        Ok(())
    }

    /// Validates and parses `text` as a value for `option` of the enabled `plugin`.
    fn parse_option(
        &self,
        plugin: &dyn Plugin,
        option: &str,
        text: &str,
    ) -> Result<(Box<str>, PluginValue)> {
        let id = plugin.id();
        if !self.is_enabled(id) {
            return Err(Error::NotEnabled {
                plugin: id.into(),
                option: option.into(),
            });
        }
        let spec = plugin
            .options()
            .iter()
            .find(|s| s.name == option)
            .ok_or_else(|| Error::UnknownOption {
                plugin: id.into(),
                option: option.into(),
            })?;
        let value = spec.parse(id, text)?;
        Ok((format!("{id}.{option}").into(), value))
    }

    /// Sets `option` of the enabled `plugin` from `text`, replacing its current value and
    /// marking the option as explicitly configured ([`is_explicit`](Self::is_explicit)).
    ///
    /// # Errors
    ///
    /// [`Error::NotEnabled`] when the plugin is not enabled, [`Error::UnknownOption`], and the
    /// value errors of [`OptionSpec::parse`].
    pub fn set(&mut self, plugin: &dyn Plugin, option: &str, text: &str) -> Result<()> {
        let (key, value) = self.parse_option(plugin, option, text)?;
        self.values.insert(key.clone(), value);
        self.explicit.insert(key);
        Ok(())
    }

    /// Sets `option` of the enabled `plugin` from `text` without marking it as explicitly
    /// configured (for example, when inferring a default from artifact metadata).
    ///
    /// # Errors
    ///
    /// [`Error::NotEnabled`] when the plugin is not enabled, [`Error::UnknownOption`], and the
    /// value errors of [`OptionSpec::parse`].
    pub fn set_default(&mut self, plugin: &dyn Plugin, option: &str, text: &str) -> Result<()> {
        let (key, value) = self.parse_option(plugin, option, text)?;
        self.values.insert(key, value);
        Ok(())
    }

    /// Whether `option` of `plugin` was explicitly set via [`set`](Self::set) (including `-P`
    /// settings passed to [`resolve`](Self::resolve)), rather than left at its default.
    #[must_use]
    pub fn is_explicit(&self, plugin: &str, option: &str) -> bool {
        self.explicit
            .contains(format!("{plugin}.{option}").as_str())
    }

    /// Whether plugin `id` is enabled.
    #[must_use]
    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled.contains(id)
    }

    /// Whether no plugin is enabled.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.enabled.is_empty()
    }

    /// The enabled plugins' ids, in id order.
    pub fn enabled(&self) -> impl Iterator<Item = &str> {
        self.enabled.iter().map(|s| &**s)
    }

    /// The value of `option` of plugin `plugin`, `None` when the plugin is not enabled or
    /// declares no such option.
    #[must_use]
    pub fn get(&self, plugin: &str, option: &str) -> Option<&PluginValue> {
        self.values.get(format!("{plugin}.{option}").as_str())
    }

    /// The value of a boolean option, `None` as for [`get`](Self::get) or for another kind.
    #[must_use]
    pub fn bool(&self, plugin: &str, option: &str) -> Option<bool> {
        self.get(plugin, option).and_then(PluginValue::as_bool)
    }

    /// The value of an integer option, `None` as for [`get`](Self::get) or for another kind.
    #[must_use]
    pub fn int(&self, plugin: &str, option: &str) -> Option<i64> {
        self.get(plugin, option).and_then(PluginValue::as_int)
    }

    /// The value of a text or choice option, `None` as for [`get`](Self::get) or for
    /// another kind.
    #[must_use]
    pub fn str(&self, plugin: &str, option: &str) -> Option<&str> {
        self.get(plugin, option).and_then(PluginValue::as_str)
    }

    /// Every option of every enabled plugin, keyed `<plugin>.<option>`, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &PluginValue)> {
        self.values.iter().map(|(k, v)| (&**k, v))
    }

    /// Every option as a (key, value text) pair in key order: what `report.json`, the cache
    /// key and the plan record (`docs/PLUGINS.md` §3.2).
    pub fn pairs(&self) -> impl Iterator<Item = (&str, String)> {
        self.iter().map(|(k, v)| (k, v.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::HookSet;

    /// A plugin with one option of each kind.
    struct Kinds;

    static KINDS: [OptionSpec; 3] = [
        OptionSpec {
            name: "flag",
            kind: OptionKind::Bool,
            default: PluginValue::Bool(true),
            doc: "a flag",
        },
        OptionSpec {
            name: "size",
            kind: OptionKind::Int { min: 1, max: 10 },
            default: PluginValue::Int(4),
            doc: "a size",
        },
        OptionSpec {
            name: "mode",
            kind: OptionKind::Choice(&["fast", "slow"]),
            default: PluginValue::Bool(false),
            doc: "replaced in the test",
        },
    ];

    impl Plugin for Kinds {
        fn id(&self) -> &'static str {
            "kinds"
        }
        fn version(&self) -> &'static str {
            "1"
        }
        fn options(&self) -> &'static [OptionSpec] {
            // The choice spec's default is wrong on purpose in KINDS; the valid table is
            // its first two entries, the choice with a fitting default, and a text option.
            VALID.as_slice()
        }
        fn hooks<'h>(&'h self, _: &PluginOptions, _: &mut HookSet<'h>) {}
    }

    static VALID: std::sync::LazyLock<[OptionSpec; 4]> = std::sync::LazyLock::new(|| {
        let [flag, size, _] = KINDS.clone();
        [
            flag,
            size,
            OptionSpec {
                name: "mode",
                kind: OptionKind::Choice(&["fast", "slow"]),
                default: PluginValue::Str("fast".into()),
                doc: "a mode",
            },
            OptionSpec {
                name: "label",
                kind: OptionKind::Str,
                default: PluginValue::Str("none".into()),
                doc: "a label",
            },
        ]
    });

    /// A second plugin without options.
    struct Bare;

    impl Plugin for Bare {
        fn id(&self) -> &'static str {
            "bare"
        }
        fn version(&self) -> &'static str {
            "2"
        }
        fn options(&self) -> &'static [OptionSpec] {
            &[]
        }
        fn hooks<'h>(&'h self, _: &PluginOptions, _: &mut HookSet<'h>) {}
    }

    /// A plugin whose schema is defective.
    struct Broken;

    impl Plugin for Broken {
        fn id(&self) -> &'static str {
            "broken"
        }
        fn version(&self) -> &'static str {
            "0"
        }
        fn options(&self) -> &'static [OptionSpec] {
            &KINDS
        }
        fn hooks<'h>(&'h self, _: &PluginOptions, _: &mut HookSet<'h>) {}
    }

    const ALL: [&dyn Plugin; 3] = [&Kinds, &Bare, &Broken];

    fn resolve(enabled: &[&str], settings: &[&str]) -> Result<PluginOptions> {
        PluginOptions::resolve(&ALL, enabled, settings)
    }

    #[test]
    fn defaults_fill_every_option_of_an_enabled_plugin() {
        let o = resolve(&["kinds", "bare", "kinds"], &[]).unwrap();
        assert_eq!(o.enabled().collect::<Vec<_>>(), ["bare", "kinds"]);
        assert!(o.is_enabled("kinds") && !o.is_enabled("broken"));
        assert_eq!(o.bool("kinds", "flag"), Some(true));
        assert_eq!(o.int("kinds", "size"), Some(4));
        assert_eq!(o.str("kinds", "mode"), Some("fast"));
        assert_eq!(o.str("kinds", "label"), Some("none"));
        assert_eq!(o.get("kinds", "nope"), None);
        assert_eq!(o.bool("kinds", "size"), None, "another kind");
        assert_eq!(
            o.pairs().collect::<Vec<_>>(),
            [
                ("kinds.flag", "true".to_owned()),
                ("kinds.label", "none".to_owned()),
                ("kinds.mode", "fast".to_owned()),
                ("kinds.size", "4".to_owned()),
            ]
        );
        let none = resolve(&[], &[]).unwrap();
        assert!(none.is_empty());
        assert_eq!(none, PluginOptions::default());
    }

    #[test]
    fn settings_replace_defaults() {
        let o = resolve(
            &["kinds"],
            &[
                "kinds.flag=NO",
                "kinds.size=10",
                "kinds.mode=slow",
                "kinds.label=a=b.c",
            ],
        )
        .unwrap();
        assert_eq!(o.bool("kinds", "flag"), Some(false));
        assert_eq!(o.int("kinds", "size"), Some(10));
        assert_eq!(o.str("kinds", "mode"), Some("slow"));
        assert_eq!(
            o.str("kinds", "label"),
            Some("a=b.c"),
            "split at the first `=`"
        );
        let yes = resolve(&["kinds"], &["kinds.flag=Yes"]).unwrap();
        assert_eq!(yes.bool("kinds", "flag"), Some(true));
        let empty = resolve(&["kinds"], &["kinds.label="]).unwrap();
        assert_eq!(empty.str("kinds", "label"), Some(""));
        // Options compare and hash by value: the same settings give equal options.
        assert_eq!(
            resolve(&["kinds"], &["kinds.size=4"]).unwrap(),
            resolve(&["kinds"], &[]).unwrap()
        );
    }

    #[test]
    fn every_bad_setting_is_an_error() {
        let err = |enabled: &[&str], settings: &[&str]| resolve(enabled, settings).unwrap_err();
        assert_eq!(
            err(&["nope"], &[]),
            Error::UnknownPlugin { id: "nope".into() }
        );
        assert_eq!(
            err(&["kinds"], &["nope.x=1"]),
            Error::UnknownPlugin { id: "nope".into() }
        );
        assert_eq!(
            err(&[], &["kinds.flag=true"]),
            Error::NotEnabled {
                plugin: "kinds".into(),
                option: "flag".into()
            }
        );
        assert_eq!(
            err(&["kinds"], &["kinds.nope=1"]),
            Error::UnknownOption {
                plugin: "kinds".into(),
                option: "nope".into()
            }
        );
        for bad in ["kinds.flag", "kindsflag=1", ".flag=1", "kinds.=1", "=1"] {
            assert_eq!(
                err(&["kinds"], &[bad]),
                Error::MalformedSetting {
                    setting: bad.into()
                },
                "{bad}"
            );
        }
        assert!(matches!(
            err(&["kinds"], &["kinds.flag=1"]),
            Error::BadValue {
                expected: "a boolean (true or false)",
                ..
            }
        ));
        assert!(matches!(
            err(&["kinds"], &["kinds.size=x"]),
            Error::BadValue {
                expected: "an integer",
                ..
            }
        ));
        assert!(matches!(
            err(&["kinds"], &["kinds.size= 3"]),
            Error::BadValue { .. }
        ));
        assert_eq!(
            err(&["kinds"], &["kinds.size=11"]),
            Error::OutOfRange {
                key: "kinds.size".into(),
                value: 11,
                min: 1,
                max: 10
            }
        );
        assert!(matches!(
            err(&["kinds"], &["kinds.size=0"]),
            Error::OutOfRange { value: 0, .. }
        ));
        assert!(matches!(
            err(&["kinds"], &["kinds.mode=Fast"]),
            Error::NotAChoice { .. }
        ));
        assert_eq!(
            err(&["kinds"], &["kinds.size=2", "kinds.size=3"]),
            Error::SetTwice {
                key: "kinds.size".into()
            }
        );
        assert!(matches!(
            err(&["broken"], &[]),
            Error::BadSchema {
                plugin: "broken",
                option: "mode",
                reason: "the default does not fit the kind"
            }
        ));
        // Every message names what the user wrote.
        let msg = err(&["kinds"], &["kinds.size=11"]).to_string();
        assert_eq!(
            msg,
            "`-P kinds.size=11`: the option takes an integer from 1 to 10"
        );
        assert!(
            err(&[], &["kinds.flag=true"])
                .to_string()
                .contains("--plugins kinds")
        );
    }

    #[test]
    fn spec_checks_and_kinds() {
        let mut spec = KINDS[1].clone();
        assert_eq!(spec.check(), Ok(()));
        spec.kind = OptionKind::Int { min: 5, max: 4 };
        assert_eq!(spec.check(), Err("the range is empty"));
        spec.kind = OptionKind::Int { min: 5, max: 9 };
        assert_eq!(spec.check(), Err("the default does not fit the kind"));
        spec.kind = OptionKind::Choice(&[]);
        assert_eq!(spec.check(), Err("the choice list is empty"));
        spec.name = "bad name";
        assert!(spec.check().is_err());
        assert!(!OptionKind::Str.fits(&PluginValue::Int(1)));
        assert!(OptionKind::Str.fits(&PluginValue::Str("".into())));
        assert_eq!(
            OptionKind::Int { min: 0, max: 3 }.describe(),
            "an integer from 0 to 3"
        );
        assert_eq!(OptionKind::Choice(&["a", "b"]).describe(), "one of a, b");
        assert_eq!(PluginValue::Int(-3).to_string(), "-3");
        assert_eq!(PluginValue::Bool(false).to_string(), "false");
        assert_eq!(PluginValue::Str("x y".into()).to_string(), "x y");
        assert!(is_name("max-table-size") && !is_name("") && !is_name("a.b"));
    }

    #[test]
    fn explicit_tracking_distinguishes_set_from_defaults_and_preserves_value_equality() {
        use std::hash::{DefaultHasher, Hash, Hasher};

        let hash_of = |opts: &PluginOptions| {
            let mut h = DefaultHasher::new();
            opts.hash(&mut h);
            h.finish()
        };

        // Defaults filled by `enable` / `resolve` with no `-P` are not explicit.
        let defaulted = resolve(&["kinds"], &[]).unwrap();
        assert!(!defaulted.is_explicit("kinds", "flag"));
        assert!(!defaulted.is_explicit("kinds", "size"));
        assert!(!defaulted.is_explicit("kinds", "mode"));
        assert!(!defaulted.is_explicit("kinds", "label"));
        assert!(!defaulted.is_explicit("bare", "anything"));

        // Explicitly setting an option to its default value marks it explicit, while
        // keeping `PartialEq`, `Eq`, and `Hash` identical by value.
        let explicit_same = resolve(&["kinds"], &["kinds.size=4"]).unwrap();
        assert!(explicit_same.is_explicit("kinds", "size"));
        assert!(!explicit_same.is_explicit("kinds", "flag"));
        assert_eq!(explicit_same, defaulted);
        assert_eq!(hash_of(&explicit_same), hash_of(&defaulted));

        // Direct `set` marks explicit; failed `set` does not; `set_default` updates value
        // without marking explicit.
        let mut opts = PluginOptions::new();
        opts.enable(&Kinds).unwrap();
        assert!(opts.set(&Kinds, "size", "99").is_err());
        assert!(!opts.is_explicit("kinds", "size"));
        assert!(opts.set(&Kinds, "unknown", "1").is_err());
        assert!(!opts.is_explicit("kinds", "unknown"));

        opts.set_default(&Kinds, "size", "7").unwrap();
        assert_eq!(opts.int("kinds", "size"), Some(7));
        assert!(!opts.is_explicit("kinds", "size"));

        opts.set(&Kinds, "size", "1").unwrap();
        assert_eq!(opts.int("kinds", "size"), Some(1));
        assert!(opts.is_explicit("kinds", "size"));

        // `Clone` preserves `explicit`.
        let cloned = opts.clone();
        assert!(cloned.is_explicit("kinds", "size"));
        assert!(!cloned.is_explicit("kinds", "flag"));
    }
}
