//! The `string-decrypt` plugin (`docs/DEOBF.md`): the port of the jadx plugin
//! `jadx-string-decrypt` 2.0.0, a deobfuscation stage between lift and infer that folds
//! constants, decrypts strings through a bounded evaluator, removes reflective indirection and
//! dead feeder code, and runs replacement pipelines.
//!
//! The plugin offers one hook, the IR stage ([`IrStage`](dexrs_plugin::IrStage), implemented
//! by [`StringDecrypt`] itself, so that `--plugins string-decrypt` runs it): the facts' scan
//! and merge ([`scan_class`], [`merge_scans`]), [`clean_method_with`] (folds, opaque branches,
//! reflection de-indirection and removals, `docs/DEOBF.md` §1 to §8, with the run's JVM
//! helper), [`method_notes`] (the method comment, §12.2) and [`stage_report`] (the stage's
//! section of `report.json`, §12.3), with forwarder inlining (§9), out-param decoders (§10.1),
//! the assumption modes (§11), replacement pipelines ([`clean_method_hooked`],
//! `docs/PLUGINS.md` §4.4) and plugin run P5's two rewrites past the jadx plugin (an unread
//! `Class.forName` of a class whose initialisation is guaranteed, a reflective static field
//! read made direct). The crate's parts:
//!
//! - **The stage** ([`clean_method_with`], [`clean_method`] without a helper): one pass
//!   proves values constant (arithmetic, static and instance reads the facts allow, the
//!   simulation's values of a class's own statics in its `<clinit>`, table and local-array
//!   elements, root calls of program methods and JDK members, reflective chains, builder
//!   observers, and the objects a method builds itself, replayed under §5.4's rule); then
//!   reflective calls are made direct under §8.2's six conditions (peeling at most
//!   [`MAX_PEEL`] `Method.invoke` layers) and `Boxed.valueOf(x).xxxValue()` pairs collapse to
//!   `x`; then the fold boundary of §6 (a *plain* value, a static or instance `String` read or
//!   a constant, is never a replacement, §6.2), the sweeps of §7 (the reflective scaffolding
//!   of §7.3 included) and a rebuilt IR; the records of §12.2 say what changed, and a
//!   method's record counts the static reads admitted only because of `trust-statics`
//!   ([`TRUST_READ_KEYS`]) and the removals resting on the framework-initialisation
//!   assumption ([`FRAMEWORK_INIT_KEY`]).
//! - **Options** (§12.1): [`OPTIONS`] is the schema, [`DeobfOptions`] the typed value
//!   ([`DeobfOptions::from_plugin`]).
//! - **Facts** (§4): [`EvalFacts`] is what the evaluator reads of the whole-program facts,
//!   as data with query methods: class initialisation ([`EvalFacts::init_pure`],
//!   [`EvalFacts::may_run_during_init`]), trusted constant static reads, tables, scalars and
//!   pools ([`EvalFacts::static_value`], rules 1 to 3 of §4.6), instance `String` fields
//!   ([`EvalFacts::instance_string`], §4.7), and junk and parity statics
//!   ([`EvalFacts::static_kind`], §4.8). An empty value knows nothing; the facts' `merge`
//!   builds one with the `insert_*`/`set_*` methods, and it is a [`StageFacts`] itself.
//! - **The evaluator** (§5): an [`Evaluator`] per `clean` call over an [`EvalCx`] (the
//!   program, the facts, the options and `StageCx::lift`). [`Evaluator::call`] evaluates one
//!   call of a program method or a JDK member ([`RootCall`], arguments as [`CallArg`]s in the
//!   value form: constants, `unknown` opaque values, local arrays, or a repeat of an earlier
//!   argument's object, [`CallArg::same_as`]) and returns a
//!   [`CallOutcome`]: the [`Returned`] value with its array [`Provenance`] (§6.3), the
//!   [`Effects`] of the evaluated path (stores, written argument arrays, class
//!   initialisations, API levels, opaque values used as receivers; §7.1 (b), §5.1, §5.5),
//!   and the fuel charged. Calls are memoised for the evaluator's life; a hit charges what
//!   the miss charged (§1.5). [`Evaluator::begin`], [`Evaluator::step`] and
//!   [`Evaluator::invoke`] run single instructions of the caller's IR over a [`Frame`];
//!   [`Evaluator::begin_simulation`] and [`Evaluator::run_prefix`] run a straight-line
//!   prefix (§4.5) leniently, with a `<clinit>` simulation's statics overlay and class-init
//!   helpers in place (§10.4), for the facts.
//! - **Caller-IR analyses**: [`known_array`] (§5.5, local arrays) and [`replay_builder`]
//!   (§5.4, `StringBuilder` replay) over a [`Flow`] (dominance through normal completion,
//!   paths, loops), each charging the fuel it is given per instruction it looks at.
//! - **The JDK table** (§3.2): [`jdk::MEMBERS`], one row per candidate member with its
//!   plugin handler, [`jdk::Home`], API level and citation ([`jdk::CITATIONS`]), and the Rust
//!   emulations of the rows whose home is Rust. [`platform::ROWS`] records the §3.6 rows
//!   confirmed against their sources; a row not confirmed at `min-sdk` takes its fallback.
//! - **Reflection** (§8.1): [`reflect`] resolves classes and members by the JDK's lookup
//!   rules over the model and the class set, and decides §8.2 (2)'s accessibility.
//! - **Refusals**: every evaluation that stops without a value says why ([`Refusal`],
//!   [`Reason`]); none is ever read as "the original throws" (§3.1).
//!
//! The values crossing the boundary are `dexrs_plugin`'s value form ([`WireValue`]), the
//! same as fold roots and JVM helper frames carry. Strings are UTF-16 code units throughout.
//! The `dexrs` binary compiles this crate in behind its `string-decrypt` feature.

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

pub mod cfg;
mod flow;
mod local;
mod replay;
mod scan;
mod stage;

pub use cfg::{
    CFG_ID, CFG_OPTIONS, CFG_PLUGIN, CFG_VERSION, CfgDeobf, CfgDeobfOptions, CfgOutcome, CfgStats,
    clean_cfg,
};

pub use dexrs_plugin::{StageFacts, WireArray, WireValue};
pub use dexrs_vm::{
    ArrData, ArrayObj, B64Variant, BoxKind, CallArg, CallOutcome, CharsetKind, ClassFacts,
    DeobfOptions, DigestAlg, EXPORT_LIMIT, Effects, EvalCx, EvalFacts, EvalResult, EvalValue,
    Evaluator, Exported, Frame, HEAP_LIMIT, Heap, MAX_DEPTH, MEMO_LIMIT, MemberHandle, Obj, ObjId,
    OpaqueId, Origin, OutParamOutcome, PrefixRun, PrefixStop, Provenance, Reason, Refusal,
    Returned, RootCall, ScratchObj, StaticFact, StaticIntRange, StaticKind, arith, box_value,
    can_throw, handler_always_throws, jdk, platform, reflect, wire_units,
};
pub(crate) use dexrs_vm::{eval, facts, options, prefix, refusal, value};
pub use flow::Flow;
pub use local::{KnownArray, known_array, read_only_consumer};
pub use replay::replay_builder;
pub use scan::{
    ClinitOrderRefusal, DuringEnlargement, EnlargeCause, TrustCounts, TrustRule, UnresolvedWrite,
    UnscannedReason, WriteKind, merge_scans, scan_class,
};
pub use stage::{
    APPENDED_DISCARD_KEY, FIELD_READ_KEY, FORNAME_KEY, FRAMEWORK_INIT_KEY, MAX_PEEL,
    OUT_PARAM_CALL_KEY, REWRITE_KEYS, TRUST_READ_KEYS, clean_method, clean_method_hooked,
    clean_method_with, method_notes, stage_report,
};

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
pub static OPTIONS: LazyLock<[OptionSpec; 21]> = LazyLock::new(|| {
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
            "the oldest API level the APK runs on (CLI decompile/export auto-read \
             minSdkVersion from APK AndroidManifest.xml when not explicitly set)",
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
        flag(
            "trust-statics",
            true,
            "assume the program does not tamper with its own statics through code the facts \
             cannot resolve (off: the strict rules)",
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

    /// Offers the IR stage (`docs/DEOBF.md` §1.1): the plugin itself is the stage.
    fn hooks<'h>(&'h self, _opts: &PluginOptions, hooks: &mut HookSet<'h>) {
        hooks.stage(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options of `docs/DEOBF.md` §12.1, with their defaults as value text.
    const TABLE: [(&str, &str); 21] = [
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
        ("trust-statics", "true"),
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
    fn enabled_it_fills_its_defaults_and_offers_its_stage() {
        let opts =
            PluginOptions::resolve(&[&PLUGIN], &[ID], &["string-decrypt.min-sdk=21"]).unwrap();
        assert_eq!(opts.int(ID, "min-sdk"), Some(21));
        assert_eq!(opts.str(ID, "cipher"), Some("AES/ECB/PKCS5Padding"));
        assert_eq!(opts.iter().count(), 21);
        let hooks = HookSet::collect(&[&PLUGIN], &opts).unwrap();
        assert_eq!(hooks.plugins, [(ID, VERSION)]);
        assert!(hooks.stage.is_some() && hooks.passes.is_empty());
        assert!(hooks.names.is_none() && hooks.locals.is_none());
        // Not enabled, it offers nothing.
        let off = PluginOptions::resolve(&[&PLUGIN], &[], &[]).unwrap();
        let none = HookSet::collect(&[&PLUGIN], &off).unwrap();
        assert!(none.stage.is_none() && none.plugins.is_empty());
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
