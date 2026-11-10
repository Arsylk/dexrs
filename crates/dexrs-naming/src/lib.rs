//! The `smart-naming` plugin (`docs/PLUGINS.md` §6): the port of the jadx plugin
//! `jadx-smart-var-naming` 1.1.2. It proposes names for classes, fields, accessors, locals
//! and parameters; it decides none (the plan's alias table and the printer's namer do).
//!
//! This is the plugin's skeleton (plugin stage 1): its id, version and option schema, and no
//! hooks. Stage 2 adds the name providers, the known-types table and the accessor detection.
//! The `dexrs` binary compiles it in behind its `smart-naming` feature.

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

use dexrs_plugin::{HookSet, OptionKind, OptionSpec, Plugin, PluginOptions, PluginValue};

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

    /// Offers nothing yet: the providers arrive with plugin stage 2.
    fn hooks<'h>(&'h self, _opts: &PluginOptions, _hooks: &mut HookSet<'h>) {}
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
    fn enabled_it_fills_its_defaults_and_offers_no_hook() {
        let opts = PluginOptions::resolve(&[&PLUGIN], &[ID], &[]).unwrap();
        assert_eq!(opts.bool(ID, "number-duplicates"), Some(true));
        assert_eq!(opts.iter().count(), 4);
        let hooks = HookSet::collect(&[&PLUGIN], &opts).unwrap();
        assert_eq!(hooks.plugins, [(ID, VERSION)]);
        assert!(hooks.stage.is_none() && hooks.names.is_none() && hooks.locals.is_none());
        assert!(hooks.passes.is_empty() && !hooks.number_duplicates);
        let off =
            PluginOptions::resolve(&[&PLUGIN], &[ID], &["smart-naming.impl-naming=no"]).unwrap();
        assert_eq!(off.bool(ID, "impl-naming"), Some(false));
    }
}
