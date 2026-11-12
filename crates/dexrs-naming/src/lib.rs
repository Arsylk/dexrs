//! The `smart-naming` plugin (`docs/PLUGINS.md` §6): the port of the jadx plugin
//! `jadx-smart-var-naming` 1.1.2. It proposes names for classes, fields, accessors, locals
//! and parameters; it decides none (the plan's alias table and the printer's namer do).
//! The `dexrs` binary compiles it in behind its `smart-naming` feature.
//!
//! Enabled, the plugin offers (`docs/PLUGINS.md` §4.3, §6.1):
//!
//! - a [`SmartLocals`] local name provider: a local's defining call (reflective lookups,
//!   `getSystemService`, keyed lookups on `Intent`, `Bundle`, `SharedPreferences`,
//!   `JSONObject` and the `Map` family), else its type (the known-types table,
//!   `<element>Arr`, with `impl-naming` the hierarchy of a type whose name says nothing,
//!   else the type's printed simple name decapitalised);
//! - with `deobf-naming`, a [`SmartNames`] name provider: `<SimpleName>Impl` for a class
//!   from its supertypes (with `impl-naming`), a field's name from its type, and verified
//!   trivial accessors (with `infer-method-names`), which the plan names
//!   `get<Field>`/`set<Field>`;
//! - with `number-duplicates`, numbering of the printer's duplicate bases from 1.
//!
//! The table and the name helpers are public ([`known_type_name`], [`name_from_class_name`],
//! [`name_from_checked_class`], [`is_meaningful_short_name`], [`key_to_var_base`],
//! [`member_to_var_base`], [`system_service_name`], [`is_valid_and_printable`]). Case is
//! mapped in ASCII only, where the plugin used the default locale.

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

mod accessor;
mod infer;
mod known;
mod provider;
mod text;

use dexrs_plugin::{HookSet, OptionKind, OptionSpec, Plugin, PluginOptions, PluginValue};

pub use known::{
    KNOWN_TYPE_COUNT, capitalize_first, is_meaningful_short_name, known_type_name,
    name_from_checked_class, name_from_class_name,
};
pub use provider::{SmartLocals, SmartNames};
pub use text::{is_valid_and_printable, key_to_var_base, member_to_var_base, system_service_name};

/// The plugin's id, which `--plugins` and `-P smart-naming.<option>` name.
pub const ID: &str = "smart-naming";

/// The plugin's version: the version of the jadx plugin this crate ports. It is part of the
/// cache key and of `report.json`.
pub const VERSION: &str = "1.1.2";

/// The plugin's options (`docs/PLUGINS.md` §6.1). The jadx plugin's `enabled` is
/// `--plugins smart-naming`.
pub static OPTIONS: [OptionSpec; 4] = [
    OptionSpec {
        name: "impl-naming",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "class names from supertypes (XImpl), and hierarchy names for locals of \
              meaningless types",
    },
    OptionSpec {
        name: "number-duplicates",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "number same-named locals from 1 (str1, str2) instead of leaving the first \
              unnumbered (str, str2)",
    },
    OptionSpec {
        name: "deobf-naming",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "propose class and field names for the classes and fields the alias table \
              renames",
    },
    OptionSpec {
        name: "infer-method-names",
        kind: OptionKind::Bool,
        default: PluginValue::Bool(true),
        doc: "name verified trivial accessors get<Field>/set<Field> (requires deobf-naming)",
    },
];

/// The `smart-naming` plugin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmartNaming;

/// The plugin, for the binary's registry.
pub static PLUGIN: SmartNaming = SmartNaming;

impl Plugin for SmartNaming {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> &'static str {
        VERSION
    }

    fn options(&self) -> &'static [OptionSpec] {
        &OPTIONS
    }

    /// Offers the local name provider, the name provider with `deobf-naming`, and numbering
    /// with `number-duplicates` (`docs/PLUGINS.md` §6.1). An option missing from `opts`
    /// takes its default.
    fn hooks<'h>(&'h self, opts: &PluginOptions, hooks: &mut HookSet<'h>) {
        let option = |name: &str| opts.bool(ID, name).unwrap_or(true);
        let impl_naming = option("impl-naming");
        hooks.locals(SmartLocals::of(impl_naming));
        if option("deobf-naming") {
            hooks.names(SmartNames::of(impl_naming, option("infer-method-names")));
        }
        hooks.number_duplicates(option("number-duplicates"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_is_the_contracts() {
        let names: Vec<&str> = OPTIONS.iter().map(|o| o.name).collect();
        assert_eq!(
            names,
            [
                "impl-naming",
                "number-duplicates",
                "deobf-naming",
                "infer-method-names"
            ]
        );
        for o in &OPTIONS {
            assert_eq!(o.check(), Ok(()), "{}", o.name);
            assert_eq!(o.default, PluginValue::Bool(true), "{}", o.name);
            assert!(!o.doc.is_empty());
        }
        assert_eq!(PLUGIN.id(), "smart-naming");
        assert_eq!(PLUGIN.version(), "1.1.2");
    }

    #[test]
    fn enabled_it_fills_its_defaults_and_offers_its_hooks() {
        let opts = PluginOptions::resolve(&[&PLUGIN], &[ID], &[]).unwrap();
        assert_eq!(opts.bool(ID, "number-duplicates"), Some(true));
        assert_eq!(opts.iter().count(), 4);
        let hooks = HookSet::collect(&[&PLUGIN], &opts).unwrap();
        assert_eq!(hooks.plugins, [(ID, VERSION)]);
        assert!(hooks.stage.is_none() && hooks.passes.is_empty());
        assert!(hooks.names.is_some() && hooks.locals.is_some() && hooks.number_duplicates);
        assert!(hooks.names.unwrap().infers_accessors());
        let off =
            PluginOptions::resolve(&[&PLUGIN], &[ID], &["smart-naming.impl-naming=no"]).unwrap();
        assert_eq!(off.bool(ID, "impl-naming"), Some(false));
    }

    #[test]
    fn the_options_select_the_hooks() {
        let hooks = |settings: &[&str]| {
            let opts = PluginOptions::resolve(&[&PLUGIN], &[ID], settings).unwrap();
            let h = HookSet::collect(&[&PLUGIN], &opts).unwrap();
            (
                h.names.is_some(),
                h.names
                    .is_some_and(dexrs_plugin::NameProvider::infers_accessors),
                h.locals.is_some(),
                h.number_duplicates,
            )
        };
        assert_eq!(
            hooks(&["smart-naming.deobf-naming=false"]),
            (false, false, true, true)
        );
        assert_eq!(
            hooks(&["smart-naming.infer-method-names=false"]),
            (true, false, true, true)
        );
        assert_eq!(
            hooks(&["smart-naming.number-duplicates=false"]),
            (true, true, true, false)
        );
        // Not enabled: nothing at all.
        let none = PluginOptions::resolve(&[&PLUGIN], &[], &[]).unwrap();
        let h = HookSet::collect(&[&PLUGIN], &none).unwrap();
        assert!(h.is_none());
        assert_eq!(SmartNames::of(true, false), &SmartNames::new(true, false));
        assert_eq!(SmartLocals::of(false), &SmartLocals::new(false));
    }
}
