//! The plugins of this build (`docs/PLUGINS.md` §1, §5): which plugin crates its cargo
//! features compiled in, how the command line's `--plugins` and `-P` flags resolve against
//! them, the hooks of the enabled plugins, and the listing `dexrs plugins` prints.
//!
//! Every problem with the flags is an [`Error::Usage`] (exit status 2): an unknown plugin, a
//! plugin whose feature this build leaves out, an option of a plugin that is not enabled, an
//! unknown option, a value of the wrong kind or out of range, and a refusal of
//! [`HookSet::finish`].

use std::io::Write;

use dexrs_plugin::{HookSet, Hooks, OptionKind, Plugin, PluginOptions, PluginValue};

use crate::{Error, Result};

/// The id of every plugin dexrs has, compiled in or not, in id order. Each is also the name
/// of the cargo feature of the `dexrs` crate that compiles it in.
pub const PLUGIN_IDS: [&str; 3] = ["cfg-deobf", "smart-naming", "string-decrypt"];

/// `cfg-deobf`, when its feature is on.
#[cfg(feature = "cfg-deobf")]
static CFG_DEOBF: Option<&dyn Plugin> = Some(&dexrs_deobf::CFG_PLUGIN);
/// `cfg-deobf`, when its feature is on.
#[cfg(not(feature = "cfg-deobf"))]
static CFG_DEOBF: Option<&dyn Plugin> = None;

/// `smart-naming`, when its feature is on.
#[cfg(feature = "smart-naming")]
static SMART_NAMING: Option<&dyn Plugin> = Some(&dexrs_naming::PLUGIN);
/// `smart-naming`, when its feature is on.
#[cfg(not(feature = "smart-naming"))]
static SMART_NAMING: Option<&dyn Plugin> = None;

/// `string-decrypt`, when its feature is on.
#[cfg(feature = "string-decrypt")]
static STRING_DECRYPT: Option<&dyn Plugin> = Some(&dexrs_deobf::PLUGIN);
/// `string-decrypt`, when its feature is on.
#[cfg(not(feature = "string-decrypt"))]
static STRING_DECRYPT: Option<&dyn Plugin> = None;

/// The plugins compiled into this build, in id order.
#[must_use]
pub fn compiled() -> Vec<&'static dyn Plugin> {
    let mut out: Vec<&'static dyn Plugin> = [CFG_DEOBF, SMART_NAMING, STRING_DECRYPT]
        .into_iter()
        .flatten()
        .collect();
    out.sort_by_key(|p| p.id());
    out
}

/// The usage error for a plugin dexrs has but this build leaves out.
fn not_compiled(id: &str) -> Error {
    Error::Usage(format!(
        "plugin `{id}` is not compiled into this build (cargo feature `{id}` of dexrs)"
    ))
}

/// Resolves `--plugins` (the ids, `enabled`) and `-P` (the `settings`, in order) against the
/// plugins of this build, and checks that the enabled plugins' hooks fit together.
///
/// # Errors
///
/// [`Error::Usage`] for every problem with the flags (see the module documentation).
pub fn resolve(enabled: &[String], settings: &[String]) -> Result<PluginOptions> {
    let available = compiled();
    let has = |id: &str| available.iter().any(|p| p.id() == id);
    let absent = |id: &str| PLUGIN_IDS.contains(&id) && !has(id);
    if let Some(id) = enabled.iter().find(|id| absent(id)) {
        return Err(not_compiled(id));
    }
    if let Some(id) = settings
        .iter()
        .filter_map(|s| s.split_once('.').map(|(id, _)| id))
        .find(|id| absent(id))
    {
        return Err(not_compiled(id));
    }
    let enabled: Vec<&str> = enabled.iter().map(String::as_str).collect();
    let settings: Vec<&str> = settings.iter().map(String::as_str).collect();
    let opts = PluginOptions::resolve(&available, &enabled, &settings)
        .map_err(|e| Error::Usage(e.to_string()))?;
    hooks(&opts)?;
    Ok(opts)
}

/// The hooks of the plugins `opts` enables, offered in id order. The JVM helper and the
/// pipeline host, which no plugin offers, are not set.
///
/// # Errors
///
/// [`Error::Usage`] with the refusal [`HookSet::finish`] returns.
pub fn hooks(opts: &PluginOptions) -> Result<Hooks<'static>> {
    HookSet::collect(&compiled(), opts).map_err(|e| Error::Usage(e.to_string()))
}

/// Writes the plugin listing of `dexrs plugins`: every plugin of this build with its version
/// and options, then the plugins it leaves out.
///
/// # Errors
///
/// The output cannot be written.
pub fn list(out: &mut dyn Write) -> Result<()> {
    let available = compiled();
    for p in &available {
        writeln!(out, "{} {}", p.id(), p.version())?;
        for o in p.options() {
            writeln!(
                out,
                "  -P {}.{}={}  (default: {})",
                p.id(),
                o.name,
                placeholder(o.kind),
                shown(&o.default)
            )?;
            writeln!(out, "      {}", o.doc)?;
        }
    }
    for id in PLUGIN_IDS
        .iter()
        .filter(|id| !available.iter().any(|p| p.id() == **id))
    {
        writeln!(out, "{id} (not compiled into this build)")?;
    }
    if available.is_empty() {
        writeln!(out, "no plugin is compiled into this build")?;
    }
    Ok(())
}

/// The value placeholder of an option in the listing.
fn placeholder(kind: OptionKind) -> String {
    match kind {
        OptionKind::Bool => "<true|false>".to_owned(),
        OptionKind::Int { min, max } => format!("<integer {min}..={max}>"),
        OptionKind::Str => "<text>".to_owned(),
        OptionKind::Choice(choices) => format!("<{}>", choices.join("|")),
    }
}

/// A default value in the listing; text is quoted, so that an empty default shows.
fn shown(v: &PluginValue) -> String {
    match v {
        PluginValue::Str(s) => format!("\"{s}\""),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_registry_lists_the_compiled_plugins_in_id_order() {
        let ids: Vec<&str> = compiled().iter().map(|p| p.id()).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted);
        for id in &ids {
            assert!(PLUGIN_IDS.contains(id), "{id}");
        }
        assert_eq!(ids.contains(&"cfg-deobf"), cfg!(feature = "cfg-deobf"));
        assert_eq!(
            ids.contains(&"smart-naming"),
            cfg!(feature = "smart-naming")
        );
        assert_eq!(
            ids.contains(&"string-decrypt"),
            cfg!(feature = "string-decrypt")
        );
    }

    #[test]
    fn unknown_plugins_and_bad_settings_are_usage_errors() {
        let err = |enabled: &[&str], settings: &[&str]| match resolve(
            &strings(enabled),
            &strings(settings),
        ) {
            Err(Error::Usage(msg)) => msg,
            other => panic!("expected a usage error, got {other:?}"),
        };
        assert_eq!(err(&["nope"], &[]), "unknown plugin `nope`");
        assert_eq!(err(&[], &["nope.x=1"]), "unknown plugin `nope`");
        assert_eq!(
            err(&[], &["bad"]),
            "`-P bad`: a setting is written <plugin>.<option>=<value>"
        );
        assert!(resolve(&[], &[]).unwrap().is_empty());
    }

    #[cfg(all(
        feature = "cfg-deobf",
        feature = "smart-naming",
        feature = "string-decrypt"
    ))]
    #[test]
    fn settings_of_compiled_plugins_resolve() {
        let opts = resolve(
            &strings(&["string-decrypt", "smart-naming", "cfg-deobf"]),
            &strings(&[
                "string-decrypt.min-sdk=21",
                "smart-naming.number-duplicates=false",
                "cfg-deobf.unflatten=true",
            ]),
        )
        .unwrap();
        assert_eq!(
            opts.enabled().collect::<Vec<_>>(),
            ["cfg-deobf", "smart-naming", "string-decrypt"]
        );
        assert_eq!(opts.int("string-decrypt", "min-sdk"), Some(21));
        assert_eq!(opts.bool("smart-naming", "number-duplicates"), Some(false));
        assert_eq!(opts.bool("cfg-deobf", "unflatten"), Some(true));
        let hooks = hooks(&opts).unwrap();
        assert_eq!(
            hooks.plugins,
            [
                ("cfg-deobf", "0.1.0"),
                ("smart-naming", "1.1.2"),
                ("string-decrypt", "2.0.0")
            ]
        );
        assert!(hooks.stage.is_some());
        // cfg-deobf standalone also offers an IR stage.
        let cfg_only = resolve(&strings(&["cfg-deobf"]), &[]).unwrap();
        let cfg_hooks = self::hooks(&cfg_only).unwrap();
        assert_eq!(cfg_hooks.plugins, [("cfg-deobf", "0.1.0")]);
        assert!(cfg_hooks.stage.is_some());

        let msg = match resolve(&[], &strings(&["smart-naming.impl-naming=false"])) {
            Err(Error::Usage(msg)) => msg,
            other => panic!("{other:?}"),
        };
        assert!(msg.contains("not enabled"), "{msg}");
        let mut out = Vec::new();
        list(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.starts_with(
                "cfg-deobf 0.1.0\n  -P cfg-deobf.opaque-predicates=<true|false>  (default: true)\n"
            ),
            "{text}"
        );
        assert!(text.contains(
            "\nsmart-naming 1.1.2\n  -P smart-naming.impl-naming=<true|false>  (default: true)\n"
        ));
        assert!(text.contains("\nstring-decrypt 2.0.0\n"));
        assert!(text.contains(
            "  -P string-decrypt.max-table-size=<integer 0..=2147483647>  (default: 4000000)\n"
        ));
        assert!(text.contains("  -P string-decrypt.decryptor-class=<text>  (default: \"\")\n"));
        assert!(!text.contains("not compiled"));
    }

    #[test]
    fn placeholders() {
        assert_eq!(placeholder(OptionKind::Choice(&["a", "b"])), "<a|b>");
        assert_eq!(placeholder(OptionKind::Str), "<text>");
        assert_eq!(shown(&PluginValue::Int(3)), "3");
        assert_eq!(shown(&PluginValue::Str("x".into())), "\"x\"");
    }
}
