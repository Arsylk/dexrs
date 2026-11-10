//! The `string-decrypt` plugin (`docs/DEOBF.md`): the port of the jadx plugin
//! `jadx-string-decrypt` 2.0.0, a deobfuscation stage between lift and infer that folds
//! constants, decrypts strings through a bounded evaluator, removes reflective indirection and
//! dead feeder code, and runs replacement pipelines.
//!
//! This is the plugin's skeleton (plugin stage 1): its id, version and option schema, and no
//! hooks. Stage 3 adds the stage's facts, evaluator, folds and removals, stage 4 the JVM
//! helper calls, reflection and the pipelines. The `dexrs` binary compiles it in behind its
//! `string-decrypt` feature.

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

use std::sync::LazyLock;

use dexrs_plugin::{HookSet, OptionKind, OptionSpec, Plugin, PluginOptions, PluginValue};

/// The plugin's id, which `--plugins` and `-P string-decrypt.<option>` name.
pub const ID: &str = "string-decrypt";

/// The plugin's version: the version of the jadx plugin this crate ports. It is part of the
/// cache key and of `report.json`.
pub const VERSION: &str = "2.0.0";

/// A boolean option.
const fn flag(name: &'static str, default: bool, doc: &'static str) -> OptionSpec {
    OptionSpec {
        name,
        kind: OptionKind::Bool,
        default: PluginValue::Bool(default),
        doc,
    }
}

/// The plugin's options (`docs/DEOBF.md` §12.1), in that table's order. Three options have
/// text defaults, which a constant cannot build, so the table is built once on first use.
/// The jadx plugin's `enabled` is `--plugins string-decrypt`; its `decrypt-strings` is not an
/// option (decryption is evaluation, governed by `fold-helper-calls`).
pub static OPTIONS: LazyLock<[OptionSpec; 20]> = LazyLock::new(|| {
    let text = |name: &'static str, default: &str, doc: &'static str| OptionSpec {
        name,
        kind: OptionKind::Str,
        default: PluginValue::Str(default.into()),
        doc,
    };
    let int =
        |name: &'static str, min: i64, max: i64, default: i64, doc: &'static str| OptionSpec {
            name,
            kind: OptionKind::Int { min, max },
            default: PluginValue::Int(default),
            doc,
        };
    [
        flag("fold-consts", true, "fold arithmetic and conversions"),
        flag("fold-helper-calls", true, "fold calls of program methods"),
        flag(
            "fold-reflective-bridges",
            true,
            "fold reflective chains; off removes reflective resolution from evaluation",
        ),
        flag(
            "fold-object-invokes",
            true,
            "fold calls that return an object",
        ),
        flag(
            "suppress-decoy-lookups",
            true,
            "skip reflective name folds whose names are not printable",
        ),
        flag(
            "deindirect-reflection",
            true,
            "rewrite resolvable reflective calls to direct calls",
        ),
        flag(
            "cleanup-reflection",
            true,
            "remove dead reflective scaffolding (requires deindirect-reflection)",
        ),
        flag(
            "cleanup",
            true,
            "remove dead feeder code, except reflective scaffolding and orphan arrays",
        ),
        flag(
            "cleanup-orphan-arrays",
            true,
            "remove array builds nothing reads",
        ),
        flag(
            "comments",
            true,
            "a method comment listing the strings and assumptions of its folds",
        ),
        flag("inline-forwarders", true, "inline forwarding wrappers"),
        int(
            "max-table-size",
            0,
            i64::from(i32::MAX),
            4_000_000,
            "the most elements an array or string the evaluator builds may have",
        ),
        int(
            "min-sdk",
            1,
            1000,
            1,
            "the oldest API level the APK runs on (no manifest is read)",
        ),
        flag(
            "device-ranges",
            false,
            "fold device- and clock-dependent getters read as ranges (an assumption)",
        ),
        flag(
            "appended-key-cipher",
            false,
            "read candidate decryptors as appended-key ciphers (an assumption)",
        ),
        text(
            "decryptor-class",
            "",
            "appended-key-cipher: a class whose methods of decryptor-desc are candidates \
             (empty: none)",
        ),
        text(
            "decryptor-desc",
            "([B)Ljava/lang/String;",
            "appended-key-cipher: the descriptor of candidate decryptors",
        ),
        text(
            "cipher",
            "AES/ECB/PKCS5Padding",
            "appended-key-cipher: the transformation",
        ),
        int(
            "key-tail-len",
            1,
            4096,
            16,
            "appended-key-cipher: how many trailing bytes of the blob are the key",
        ),
        flag(
            "script-pipelines",
            true,
            "run registered replacement pipelines",
        ),
    ]
});

/// The `string-decrypt` plugin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StringDecrypt;

/// The plugin, for the binary's registry.
pub static PLUGIN: StringDecrypt = StringDecrypt;

impl Plugin for StringDecrypt {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> &'static str {
        VERSION
    }

    fn options(&self) -> &'static [OptionSpec] {
        OPTIONS.as_slice()
    }

    /// Offers nothing yet: the stage arrives with plugin stage 3.
    fn hooks<'h>(&'h self, _opts: &PluginOptions, _hooks: &mut HookSet<'h>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options of `docs/DEOBF.md` §12.1, with their defaults as value text.
    const TABLE: [(&str, &str); 20] = [
        ("fold-consts", "true"),
        ("fold-helper-calls", "true"),
        ("fold-reflective-bridges", "true"),
        ("fold-object-invokes", "true"),
        ("suppress-decoy-lookups", "true"),
        ("deindirect-reflection", "true"),
        ("cleanup-reflection", "true"),
        ("cleanup", "true"),
        ("cleanup-orphan-arrays", "true"),
        ("comments", "true"),
        ("inline-forwarders", "true"),
        ("max-table-size", "4000000"),
        ("min-sdk", "1"),
        ("device-ranges", "false"),
        ("appended-key-cipher", "false"),
        ("decryptor-class", ""),
        ("decryptor-desc", "([B)Ljava/lang/String;"),
        ("cipher", "AES/ECB/PKCS5Padding"),
        ("key-tail-len", "16"),
        ("script-pipelines", "true"),
    ];

    #[test]
    fn the_schema_is_the_contracts() {
        let got: Vec<(&str, String)> = OPTIONS
            .iter()
            .map(|o| (o.name, o.default.to_string()))
            .collect();
        let want: Vec<(&str, String)> = TABLE.iter().map(|(n, d)| (*n, (*d).to_owned())).collect();
        assert_eq!(got, want);
        for o in OPTIONS.iter() {
            assert_eq!(o.check(), Ok(()), "{}", o.name);
            assert!(!o.doc.is_empty(), "{}", o.name);
        }
        assert_eq!(PLUGIN.id(), "string-decrypt");
        assert_eq!(PLUGIN.version(), "2.0.0");
    }

    #[test]
    fn enabled_it_fills_its_defaults_and_offers_no_hook() {
        let opts =
            PluginOptions::resolve(&[&PLUGIN], &[ID], &["string-decrypt.min-sdk=21"]).unwrap();
        assert_eq!(opts.int(ID, "min-sdk"), Some(21));
        assert_eq!(opts.str(ID, "cipher"), Some("AES/ECB/PKCS5Padding"));
        assert_eq!(opts.iter().count(), 20);
        let hooks = HookSet::collect(&[&PLUGIN], &opts).unwrap();
        assert_eq!(hooks.plugins, [(ID, VERSION)]);
        assert!(hooks.stage.is_none() && hooks.passes.is_empty());
        for bad in [
            "string-decrypt.min-sdk=0",
            "string-decrypt.max-table-size=-1",
            "string-decrypt.key-tail-len=x",
            "string-decrypt.comments=maybe",
        ] {
            assert!(
                PluginOptions::resolve(&[&PLUGIN], &[ID], &[bad]).is_err(),
                "{bad}"
            );
        }
    }
}
