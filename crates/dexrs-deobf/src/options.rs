//! The plugin's options (`docs/DEOBF.md` §12.1), parsed and typed.
//!
//! [`OPTIONS`](crate::OPTIONS) is the schema the CLI validates `-P string-decrypt.<name>`
//! against; [`DeobfOptions`] is the same table as a plain value the stage and the evaluator
//! read, built once per run from the resolved [`PluginOptions`].

use dexrs_plugin::PluginOptions;

use crate::ID;

/// The plugin's options, typed (`docs/DEOBF.md` §12.1). [`Default`] is the table's defaults.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeobfOptions {
    /// `fold-consts`: fold arithmetic and conversions (§6.2).
    pub fold_consts: bool,
    /// `fold-helper-calls`: fold calls of program methods (§6.2).
    pub fold_helper_calls: bool,
    /// `fold-reflective-bridges`: fold reflective chains (§8.1); off removes reflective
    /// resolution from evaluation.
    pub fold_reflective_bridges: bool,
    /// `fold-object-invokes`: fold calls declared to return `Object` or `CharSequence` (§6.2).
    pub fold_object_invokes: bool,
    /// `suppress-decoy-lookups`: keep a reflective name lookup whose proven name is not
    /// printable (§6.1).
    pub suppress_decoy_lookups: bool,
    /// `deindirect-reflection`: rewrite resolvable reflective calls to direct calls (§8.2).
    pub deindirect_reflection: bool,
    /// `cleanup-reflection`: remove dead reflective scaffolding (§7.3); requires
    /// `deindirect-reflection`.
    pub cleanup_reflection: bool,
    /// `cleanup`: the sweeps of §7.3 except the reflective and orphan-array ones.
    pub cleanup: bool,
    /// `cleanup-orphan-arrays`: remove array builds nothing reads (§7.3).
    pub cleanup_orphan_arrays: bool,
    /// `comments`: a method comment listing the strings and assumptions of its folds (§12.2).
    pub comments: bool,
    /// `inline-forwarders`: inline forwarding wrappers (§9).
    pub inline_forwarders: bool,
    /// `max-table-size`: the most elements an array or string the evaluator builds, or a
    /// table the facts record, may have (§3.3, §4.5).
    pub max_table_size: u32,
    /// `min-sdk`: the oldest API level the APK runs on (§3.1).
    pub min_sdk: u32,
    /// `device-ranges`: fold device- and clock-dependent getters read as ranges (§11.1).
    pub device_ranges: bool,
    /// `appended-key-cipher`: read candidate decryptors as appended-key ciphers (§11.2).
    pub appended_key_cipher: bool,
    /// `decryptor-class`: §11.2's class whose methods of `decryptor-desc` are candidates
    /// (empty: none).
    pub decryptor_class: Box<str>,
    /// `decryptor-desc`: §11.2's descriptor of candidate decryptors.
    pub decryptor_desc: Box<str>,
    /// `cipher`: §11.2's transformation.
    pub cipher: Box<str>,
    /// `key-tail-len`: §11.2's number of trailing blob bytes that are the key.
    pub key_tail_len: u32,
    /// `script-pipelines`: run registered replacement pipelines (`docs/PLUGINS.md` §4.4).
    pub script_pipelines: bool,
    /// `trust-statics`: §4.1's fifth assumption, that the program does not tamper with its own
    /// statics through code the facts cannot resolve. On (the default), the facts do not
    /// apply three strict rules: (a) a reflective, method-handle, `VarHandle`, `Unsafe` or
    /// field-updater write whose target does not resolve writes no static field (§4.3);
    /// (b) a reflective lookup whose field does not resolve makes no static array mutable
    /// (§4.4); (c) a framework callback edge is not followed when `during(D)` is computed
    /// (§4.2). Off gives the strict rules.
    pub trust_statics: bool,
}

impl Default for DeobfOptions {
    fn default() -> Self {
        Self {
            fold_consts: true,
            fold_helper_calls: true,
            fold_reflective_bridges: true,
            fold_object_invokes: true,
            suppress_decoy_lookups: true,
            deindirect_reflection: true,
            cleanup_reflection: true,
            cleanup: true,
            cleanup_orphan_arrays: true,
            comments: true,
            inline_forwarders: true,
            max_table_size: 4_000_000,
            min_sdk: 1,
            device_ranges: false,
            appended_key_cipher: false,
            decryptor_class: "".into(),
            decryptor_desc: "([B)Ljava/lang/String;".into(),
            cipher: "AES/ECB/PKCS5Padding".into(),
            key_tail_len: 16,
            script_pipelines: true,
            trust_statics: true,
        }
    }
}

impl DeobfOptions {
    /// The plugin's options from the run's resolved options. An option the map does not
    /// hold (the plugin is not enabled, or a test built the map by hand) keeps its default;
    /// an integer outside its schema's range is clamped into it, which
    /// [`PluginOptions::resolve`] never lets through.
    #[must_use]
    pub fn from_plugin(opts: &PluginOptions) -> Self {
        let d = Self::default();
        let flag = |name: &str, default: bool| opts.bool(ID, name).unwrap_or(default);
        let int = |name: &str, default: u32, max: u32| {
            opts.int(ID, name).map_or(default, |v| {
                u32::try_from(v.clamp(0, i64::from(max))).unwrap_or(default)
            })
        };
        let text = |name: &str, default: &str| -> Box<str> {
            opts.str(ID, name).unwrap_or(default).into()
        };
        Self {
            fold_consts: flag("fold-consts", d.fold_consts),
            fold_helper_calls: flag("fold-helper-calls", d.fold_helper_calls),
            fold_reflective_bridges: flag("fold-reflective-bridges", d.fold_reflective_bridges),
            fold_object_invokes: flag("fold-object-invokes", d.fold_object_invokes),
            suppress_decoy_lookups: flag("suppress-decoy-lookups", d.suppress_decoy_lookups),
            deindirect_reflection: flag("deindirect-reflection", d.deindirect_reflection),
            cleanup_reflection: flag("cleanup-reflection", d.cleanup_reflection),
            cleanup: flag("cleanup", d.cleanup),
            cleanup_orphan_arrays: flag("cleanup-orphan-arrays", d.cleanup_orphan_arrays),
            comments: flag("comments", d.comments),
            inline_forwarders: flag("inline-forwarders", d.inline_forwarders),
            max_table_size: int("max-table-size", d.max_table_size, i32::MAX as u32),
            min_sdk: int("min-sdk", d.min_sdk, 1000).max(1),
            device_ranges: flag("device-ranges", d.device_ranges),
            appended_key_cipher: flag("appended-key-cipher", d.appended_key_cipher),
            decryptor_class: text("decryptor-class", &d.decryptor_class),
            decryptor_desc: text("decryptor-desc", &d.decryptor_desc),
            cipher: text("cipher", &d.cipher),
            key_tail_len: int("key-tail-len", d.key_tail_len, 4096).max(1),
            script_pipelines: flag("script-pipelines", d.script_pipelines),
            trust_statics: flag("trust-statics", d.trust_statics),
        }
    }

    /// Whether reflective scaffolding may be removed: `cleanup-reflection` requires
    /// `deindirect-reflection` (§12.1).
    #[must_use]
    pub const fn reflection_cleanup(&self) -> bool {
        self.cleanup_reflection && self.deindirect_reflection
    }

    /// The most elements an array or string the evaluator builds may have: the smaller of
    /// `max-table-size` and §3.3's `MAX_RESULT_LEN` (2^22).
    #[must_use]
    pub fn max_elements(&self) -> usize {
        (self.max_table_size as usize).min(crate::jdk::MAX_RESULT_LEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PLUGIN;

    #[test]
    fn the_typed_options_follow_the_resolved_map() {
        assert_eq!(
            DeobfOptions::from_plugin(&PluginOptions::default()),
            DeobfOptions::default()
        );
        let opts = PluginOptions::resolve(&[&PLUGIN], &[ID], &[]).unwrap();
        assert_eq!(DeobfOptions::from_plugin(&opts), DeobfOptions::default());
        let opts = PluginOptions::resolve(
            &[&PLUGIN],
            &[ID],
            &[
                "string-decrypt.min-sdk=21",
                "string-decrypt.max-table-size=10",
                "string-decrypt.comments=false",
                "string-decrypt.cipher=DES/ECB/NoPadding",
                "string-decrypt.deindirect-reflection=false",
                "string-decrypt.key-tail-len=8",
                "string-decrypt.trust-statics=false",
            ],
        )
        .unwrap();
        let o = DeobfOptions::from_plugin(&opts);
        assert_eq!(o.min_sdk, 21);
        assert_eq!(o.max_table_size, 10);
        assert_eq!(o.max_elements(), 10);
        assert!(!o.comments);
        assert_eq!(&*o.cipher, "DES/ECB/NoPadding");
        assert_eq!(o.key_tail_len, 8);
        assert!(!o.trust_statics);
        assert!(DeobfOptions::default().trust_statics);
        assert!(o.cleanup_reflection && !o.reflection_cleanup());
        assert_eq!(DeobfOptions::default().max_elements(), 4_000_000);
    }
}
