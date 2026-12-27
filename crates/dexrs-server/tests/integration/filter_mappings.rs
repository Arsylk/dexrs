//! Integration tests for `dexrs_server::filter` and `dexrs_server::mappings`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::fs;
use std::time::Instant;

use dexrs_container::{Artifact, Bytes};
use dexrs_json::JsonValue;
use dexrs_model::{Program, Role};
use dexrs_server::edits::RenameEdits;
use dexrs_server::filter::{
    APP_ONLY_PRESET_ID, AllowedClassBitSet, BUILTIN_PRESETS, CompiledFilter, FilterConfig,
    FilterError, FilterMode, MAX_FILTER_HISTORY, MAX_NFA_STATES, MAX_PATTERNS, MAX_REGEX_BYTES,
    MAX_REPEAT, PackageRegex, SavedPreset, builtin_preset, escape_regex_literal,
};
use dexrs_server::mappings::{
    MappingError, MappingFormat, MappingImportOptions, apply_mappings_to_edits, detect_format,
    export_mappings, import_mappings, parse_mappings,
};

// ===========================================================================
// Part 1: Thompson NFA Regex & Package Filter Tests
// ===========================================================================

#[test]
fn regex_core_syntax_literals_anchors_quantifiers_classes_and_escapes() {
    // Literals & unanchored search
    let r = PackageRegex::compile("okhttp").unwrap();
    assert_eq!(r.as_str(), "okhttp");
    assert!(r.is_match("com.squareup.okhttp3.internal"));
    assert!(r.is_match("okhttp"));
    assert!(!r.is_match("com.example.app"));

    // Anchors ^ and $
    let r = PackageRegex::compile("^androidx\\.").unwrap();
    assert!(r.is_match("androidx.core.app"));
    assert!(!r.is_match("com.androidx.core"));

    let r = PackageRegex::compile("\\.internal$").unwrap();
    assert!(r.is_match("com.example.internal"));
    assert!(!r.is_match("com.example.internal.impl"));

    let r = PackageRegex::compile("^$").unwrap();
    assert!(r.is_match(""));
    assert!(!r.is_match("a"));

    let r = PackageRegex::compile("^foo|bar$").unwrap();
    assert!(r.is_match("foo.baz"));
    assert!(r.is_match("baz.bar"));
    assert!(!r.is_match("xfoo.bary"));

    // Wildcard . and quantifiers *, +, ?, {n}, {n,}, {n,m}, non-greedy *?
    let r = PackageRegex::compile("^a.c$").unwrap();
    assert!(r.is_match("abc"));
    assert!(r.is_match("a.c"));
    assert!(!r.is_match("ac"));

    let r = PackageRegex::compile("^ab*c$").unwrap();
    assert!(r.is_match("ac"));
    assert!(r.is_match("abc"));
    assert!(r.is_match("abbbbc"));
    assert!(!r.is_match("abdc"));

    let r = PackageRegex::compile("^ab+c$").unwrap();
    assert!(!r.is_match("ac"));
    assert!(r.is_match("abc"));
    assert!(r.is_match("abbbc"));

    let r = PackageRegex::compile("^ab?c$").unwrap();
    assert!(r.is_match("ac"));
    assert!(r.is_match("abc"));
    assert!(!r.is_match("abbc"));

    let r = PackageRegex::compile("^a{3}$").unwrap();
    assert!(!r.is_match("aa"));
    assert!(r.is_match("aaa"));
    assert!(!r.is_match("aaaa"));

    let r = PackageRegex::compile("^a{2,}$").unwrap();
    assert!(!r.is_match("a"));
    assert!(r.is_match("aa"));
    assert!(r.is_match("aaaaa"));

    let r = PackageRegex::compile("^a{2,4}$").unwrap();
    assert!(!r.is_match("a"));
    assert!(r.is_match("aa"));
    assert!(r.is_match("aaa"));
    assert!(r.is_match("aaaa"));
    assert!(!r.is_match("aaaaa"));

    let r = PackageRegex::compile("^a{0}b$").unwrap();
    assert!(r.is_match("b"));
    assert!(!r.is_match("ab"));

    let r = PackageRegex::compile("^a.*?b$").unwrap();
    assert!(r.is_match("ab"));
    assert!(r.is_match("axxxb"));

    // Grouping (...) and non-capturing (?:...) with alternation
    let r = PackageRegex::compile("^com\\.(?:google|android)\\.(gms|firebase)(\\.|$)").unwrap();
    assert!(r.is_match("com.google.gms"));
    assert!(r.is_match("com.google.firebase.auth"));
    assert!(r.is_match("com.android.gms.common"));
    assert!(!r.is_match("com.google.gmsx"));
    assert!(!r.is_match("com.example.gms"));

    // Character classes, ranges, negation, and escaped metacharacters
    let r = PackageRegex::compile("^[a-z0-9_]+$").unwrap();
    assert!(r.is_match("pkg_v2"));
    assert!(!r.is_match("Pkg_v2"));
    assert!(!r.is_match("pkg.v2"));

    let r = PackageRegex::compile("^[^0-9]+$").unwrap();
    assert!(r.is_match("abc.xyz"));
    assert!(!r.is_match("abc1xyz"));

    let r = PackageRegex::compile("^[\\d\\s]+$").unwrap();
    assert!(r.is_match("12 34\t5"));
    assert!(!r.is_match("12a34"));

    // Shorthand escapes \d \D \w \W \s \S and punctuation escapes
    assert!(
        PackageRegex::compile("^\\d+\\D\\w+\\W\\s\\S$")
            .unwrap()
            .is_match("42-ab_9! x")
    );
    assert!(
        PackageRegex::compile("^\\.\\\\\\$\\^\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|$")
            .unwrap()
            .is_match(".\\$^*+?()[]{}|")
    );

    // Epsilon loops must terminate cleanly
    let eps = PackageRegex::compile("^(a*)*$").unwrap();
    assert!(eps.is_match(""));
    assert!(eps.is_match("aaaa"));
    assert!(!eps.is_match("aaab"));

    let eps2 = PackageRegex::compile("(|)*x").unwrap();
    assert!(eps2.is_match("x"));
    assert!(!eps2.is_match("y"));
}

#[test]
fn regex_redos_patterns_run_in_linear_time_and_enforce_limits() {
    // Classic catastrophic backtracking pattern `(a+)+b` must finish in linear time.
    let redos1 = PackageRegex::compile("^(a+)+b$").unwrap();
    let evil = "a".repeat(20_000);
    let start = Instant::now();
    assert!(!redos1.is_match(&evil));
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_millis() < 250,
        "Thompson NFA should reject `(a+)+b` in linear time, took {elapsed:?}"
    );
    assert!(redos1.is_match(&format!("{evil}b")));

    // Bounded repeat ambiguity `a{1,20}a{1,20}b` runs in microseconds.
    let redos2 = PackageRegex::compile("^a{1,20}a{1,20}b$").unwrap();
    let start2 = Instant::now();
    assert!(!redos2.is_match(&"a".repeat(5_000)));
    assert!(start2.elapsed().as_millis() < 250);
    assert!(redos2.is_match(&format!("{}b", "a".repeat(35))));

    // Nested blowup `(a{1,20}){1,20}` hits MAX_NFA_STATES cleanly.
    assert_eq!(
        PackageRegex::compile("(a{1,20}){1,20}"),
        Err(FilterError::TooManyStates {
            max: MAX_NFA_STATES
        })
    );

    // Pattern byte limit
    let too_long = "a".repeat(MAX_REGEX_BYTES + 1);
    assert_eq!(
        PackageRegex::compile(&too_long),
        Err(FilterError::PatternTooLong {
            len: MAX_REGEX_BYTES + 1,
            max: MAX_REGEX_BYTES,
        })
    );

    // Repeat count limit
    assert_eq!(
        PackageRegex::compile(&format!("a{{{}}}", MAX_REPEAT + 1)),
        Err(FilterError::RepeatTooLarge {
            count: MAX_REPEAT + 1,
            max: MAX_REPEAT,
        })
    );

    // Malformed syntax errors
    for bad in [
        "(unclosed",
        "unmatched)",
        "[unclosed",
        "[]",
        "[z-a]",
        "*leading",
        "+leading",
        "?leading",
        "{2}leading",
        "a**",
        "^*",
        "$+",
        "a{5,2}",
        "a{foo}",
        "a{1",
        "trailing\\",
        "\\1",
        "(?=lookahead)",
    ] {
        assert!(
            matches!(
                PackageRegex::compile(bad),
                Err(FilterError::InvalidRegex { .. })
            ),
            "expected InvalidRegex for `{bad}`"
        );
    }
}

#[test]
fn builtin_presets_saved_presets_toggle_history_and_json_round_trip() {
    assert_eq!(BUILTIN_PRESETS.len(), 5);
    for id in [
        "android_libs",
        "google_gms",
        "kotlin_std",
        "third_party",
        APP_ONLY_PRESET_ID,
    ] {
        assert!(builtin_preset(id).is_some(), "missing preset {id}");
    }
    assert!(builtin_preset("does_not_exist").is_none());

    // Escape helper
    assert_eq!(
        escape_regex_literal("pl.nask.mobywatel$1"),
        r"pl\.nask\.mobywatel\$1"
    );

    // Compile each built-in preset
    let mut cfg = FilterConfig::default();
    assert!(cfg.is_empty());
    assert!(cfg.toggle_preset("android_libs").unwrap());
    assert!(cfg.toggle_preset("google_gms").unwrap());
    assert!(cfg.toggle_preset("kotlin_std").unwrap());
    assert!(cfg.toggle_preset("third_party").unwrap());
    assert!(cfg.validate().is_ok());

    let compiled = CompiledFilter::compile(&cfg, Some("pl.nask.mobywatel")).unwrap();
    assert_eq!(compiled.mode(), FilterMode::ExcludeOnly);
    assert!(!compiled.matches_package("androidx.core.app"));
    assert!(!compiled.matches_package("android.support.v4"));
    assert!(!compiled.matches_package("com.google.android.material.button"));
    assert!(!compiled.matches_package("com.google.android.gms.auth"));
    assert!(!compiled.matches_package("com.google.firebase.messaging"));
    assert!(!compiled.matches_package("kotlin.collections"));
    assert!(!compiled.matches_package("kotlinx.coroutines"));
    assert!(!compiled.matches_package("okhttp3.internal"));
    assert!(!compiled.matches_package("com.squareup.moshi"));
    assert!(compiled.matches_package("pl.nask.mobywatel.auth"));

    // Toggle off & unknown preset error
    assert!(!cfg.toggle_preset("third_party").unwrap());
    assert!(matches!(
        cfg.toggle_preset("nonexistent"),
        Err(FilterError::UnknownPreset(_))
    ));

    // Special `app_only` preset
    let mut app_cfg = FilterConfig::default();
    assert!(app_cfg.toggle_preset(APP_ONLY_PRESET_ID).unwrap());
    let compiled_app = CompiledFilter::compile(&app_cfg, Some("pl.nask.mobywatel")).unwrap();
    assert_eq!(compiled_app.mode(), FilterMode::IncludeOnly);
    assert!(compiled_app.matches_package("pl.nask.mobywatel"));
    assert!(compiled_app.matches_package("pl.nask.mobywatel.ui.login"));
    assert!(!compiled_app.matches_package("pl.nask.mobywatel2"));
    assert!(!compiled_app.matches_package("com.other.app"));

    // When app_package is None, app_only adds nothing (unfiltered)
    let compiled_none = CompiledFilter::compile(&app_cfg, None).unwrap();
    assert!(compiled_none.is_unfiltered());
    assert_eq!(compiled_none.mode(), FilterMode::Unfiltered);

    // Exclude wins over include
    app_cfg.add_exclude_package("pl.nask.mobywatel.generated", false);
    app_cfg.add_exclude_package("pl.nask.mobywatel.exact", true);
    // Duplicate add is idempotent
    app_cfg.add_exclude_package("pl.nask.mobywatel.exact", true);
    assert_eq!(app_cfg.exclude.len(), 2);

    let compiled_both = CompiledFilter::compile(&app_cfg, Some("pl.nask.mobywatel")).unwrap();
    assert_eq!(compiled_both.mode(), FilterMode::IncludeAndExclude);
    assert!(compiled_both.matches_package("pl.nask.mobywatel.core"));
    assert!(!compiled_both.matches_package("pl.nask.mobywatel.generated"));
    assert!(!compiled_both.matches_package("pl.nask.mobywatel.generated.sub"));
    assert!(!compiled_both.matches_package("pl.nask.mobywatel.exact"));
    assert!(compiled_both.matches_package("pl.nask.mobywatel.exact.child"));

    // Saved presets
    app_cfg.saved_presets.insert(
        "crypto_focus".to_owned(),
        SavedPreset {
            description: "Only crypto packages".to_owned(),
            include: vec!["crypto".to_owned()],
            exclude: vec!["\\.test(\\.|$)".to_owned()],
        },
    );
    assert!(app_cfg.toggle_preset("crypto_focus").unwrap());
    assert!(app_cfg.validate().is_ok());

    // MRU history cap at 25 + deduplication + no-op on empty/same top
    let mut hist_cfg = FilterConfig::default();
    hist_cfg.push_history(); // empty -> ignored
    assert!(hist_cfg.history.is_empty());

    for i in 0..30 {
        hist_cfg.exclude = vec![format!("^pkg{i}\\.")];
        hist_cfg.push_history();
    }
    assert_eq!(hist_cfg.history.len(), MAX_FILTER_HISTORY);
    assert_eq!(hist_cfg.history[0].exclude, vec!["^pkg29\\."]);
    assert_eq!(
        hist_cfg.history[MAX_FILTER_HISTORY - 1].exclude,
        vec!["^pkg5\\."]
    );

    // Pushing same top again is a no-op
    hist_cfg.push_history();
    assert_eq!(hist_cfg.history.len(), MAX_FILTER_HISTORY);

    // Re-activating an older entry moves it to front without duplicating
    hist_cfg.exclude = vec!["^pkg10\\.".to_owned()];
    hist_cfg.push_history();
    assert_eq!(hist_cfg.history.len(), MAX_FILTER_HISTORY);
    assert_eq!(hist_cfg.history[0].exclude, vec!["^pkg10\\."]);
    assert_eq!(
        hist_cfg
            .history
            .iter()
            .filter(|e| e.exclude == vec!["^pkg10\\."])
            .count(),
        1
    );

    // Pattern count limit
    let mut over_cfg = FilterConfig::default();
    for i in 0..=MAX_PATTERNS {
        over_cfg.exclude.push(format!("^p{i}\\."));
    }
    assert!(matches!(
        over_cfg.validate(),
        Err(FilterError::TooManyPatterns { .. })
    ));
    assert!(matches!(
        CompiledFilter::compile(&over_cfg, None),
        Err(FilterError::TooManyPatterns { .. })
    ));

    // JSON round-trip
    app_cfg.push_history();
    let json = app_cfg.to_json();
    let text = json.to_pretty();
    let parsed_json = JsonValue::parse(&text).unwrap();
    let decoded = FilterConfig::from_json(&parsed_json).unwrap();
    assert_eq!(decoded, app_cfg);

    // Graceful defaults for empty JSON object
    let empty_decoded = FilterConfig::from_json(&JsonValue::parse("{}").unwrap()).unwrap();
    assert_eq!(empty_decoded, FilterConfig::default());

    // Malformed JSON types rejected
    assert!(matches!(
        FilterConfig::from_json(&JsonValue::parse("[]").unwrap()),
        Err(FilterError::InvalidJson(_))
    ));
    assert!(matches!(
        FilterConfig::from_json(&JsonValue::parse(r#"{"include":"not-array"}"#).unwrap()),
        Err(FilterError::InvalidJson(_))
    ));
}

#[test]
fn allowed_class_bitset_correctness_and_20k_class_dedup_fast_path() {
    // Unfiltered fast path
    let empty_filter = CompiledFilter::compile(&FilterConfig::default(), None).unwrap();
    let unfiltered =
        AllowedClassBitSet::build_from_packages(&empty_filter, ["a.b", "c.d", "e.f"].into_iter());
    assert!(unfiltered.is_unfiltered());
    assert_eq!(unfiltered.total_classes(), 3);
    assert_eq!(unfiltered.allowed_classes(), 3);
    assert_eq!(unfiltered.hidden_classes(), 0);
    assert!(unfiltered.allows(0));
    assert!(unfiltered.allows(2));
    assert!(!unfiltered.allows(3)); // out of bounds

    // 20,000 synthetic classes across 200 distinct packages (100 classes per package)
    let packages: Vec<String> = (0..200)
        .map(|i| match i % 4 {
            0 => format!("androidx.pkg{i}"),
            1 => format!("com.google.android.gms.pkg{i}"),
            2 => format!("kotlin.pkg{i}"),
            _ => format!("com.myapp.feature{i}"),
        })
        .collect();
    let class_pkgs: Vec<&str> = (0..20_000)
        .map(|i| packages[i % packages.len()].as_str())
        .collect();

    let mut cfg = FilterConfig::default();
    cfg.toggle_preset("android_libs").unwrap();
    cfg.toggle_preset("google_gms").unwrap();
    cfg.toggle_preset("kotlin_std").unwrap();
    let filter = CompiledFilter::compile(&cfg, None).unwrap();

    let start = Instant::now();
    let bitset = AllowedClassBitSet::build_from_packages(&filter, class_pkgs.iter().copied());
    let elapsed = start.elapsed();

    assert!(!bitset.is_unfiltered());
    assert_eq!(bitset.total_classes(), 20_000);
    assert_eq!(bitset.allowed_classes(), 5_000);
    assert_eq!(bitset.hidden_classes(), 15_000);
    let stats = bitset.stats();
    assert_eq!(stats.total_packages, 200);
    assert_eq!(stats.allowed_packages, 50);
    assert_eq!(stats.hidden_packages, 150);
    assert_eq!(
        stats
            .to_json()
            .get("allowed_classes")
            .and_then(JsonValue::as_u64),
        Some(5_000)
    );

    // Spot check across word boundaries (0, 63, 64, 65, ..., 19_999)
    for (idx, pkg) in class_pkgs.iter().enumerate() {
        let expected = pkg.starts_with("com.myapp.");
        assert_eq!(
            bitset.allows(idx),
            expected,
            "mismatch at class {idx} ({pkg})"
        );
    }
    assert!(!bitset.allows(20_000));
    assert!(
        elapsed.as_millis() < 250,
        "20k-class bitset build with package dedup should be very fast, took {elapsed:?}"
    );
}

// ===========================================================================
// Part 2: ProGuard / Tiny v2 / JOBF Symbol Mapping Tests
// ===========================================================================

#[test]
fn format_auto_detection_and_parse_str() {
    assert_eq!(
        MappingFormat::parse_str("proguard"),
        Some(MappingFormat::Proguard)
    );
    assert_eq!(
        MappingFormat::parse_str("TINY_V2"),
        Some(MappingFormat::TinyV2)
    );
    assert_eq!(
        MappingFormat::parse_str("tiny2"),
        Some(MappingFormat::TinyV2)
    );
    assert_eq!(MappingFormat::parse_str("jobf"), Some(MappingFormat::Jobf));
    assert_eq!(MappingFormat::parse_str("auto"), Some(MappingFormat::Auto));
    assert_eq!(MappingFormat::parse_str("unknown"), None);

    assert_eq!(
        detect_format("# comment\ncom.example.App -> a.b:\n    int x -> a\n"),
        MappingFormat::Proguard
    );
    assert_eq!(
        detect_format("tiny\t2\t0\tobfuscated\tnamed\nc\ta/b\tcom/example/App\n"),
        MappingFormat::TinyV2
    );
    assert_eq!(
        detect_format("c a.b = App\nf a.b.a:I = x\n"),
        MappingFormat::Jobf
    );
    assert_eq!(
        detect_format("not a valid mapping file"),
        MappingFormat::Auto
    );
    assert_eq!(
        parse_mappings("not a valid mapping file", MappingFormat::Auto),
        Err(MappingError::UnrecognizedFormat)
    );
}

#[test]
fn proguard_two_pass_parsing_handles_types_arrays_r8_lines_and_comments() {
    let mapping = "\
# ProGuard / R8 mapping file
com.example.Token -> a.c:
    java.lang.String raw -> a
com.example.AuthClient -> a.b:
    # {\"id\":\"com.android.tools.r8.synthesized\"}
    com.example.Token activeToken -> t
    com.example.Token[][] tokenGrid -> g
    int[] counts -> n
    java.lang.String unchanged -> unchanged
    1:10:void <init>() -> <init>
    11:15:void <clinit>() -> <clinit>
    12:34:boolean verifyToken(int, java.lang.String, com.example.Token[]) -> d
    35:40:void com.other.InlinedHelper.log(java.lang.String):100:105 -> d
    41:50:byte[] signPayload(long,double,float,short,char,byte):200:210 -> e
    51:60:void sameName() -> sameName
com.example.Outer$Inner -> a.d$e:
    void run() -> r
com.example.Unchanged -> com.example.Unchanged:
    void ping() -> p
";

    let parsed = parse_mappings(mapping, MappingFormat::Auto).unwrap();
    assert_eq!(parsed.format, MappingFormat::Proguard);
    assert_eq!(parsed.skipped_lines, 0);

    // Classes (unchanged skipped, inner class simplified)
    assert_eq!(
        parsed.classes.get("La/c;").map(String::as_str),
        Some("Token")
    );
    assert_eq!(
        parsed.classes.get("La/b;").map(String::as_str),
        Some("AuthClient")
    );
    assert_eq!(
        parsed.classes.get("La/d$e;").map(String::as_str),
        Some("Inner")
    );
    assert!(!parsed.classes.contains_key("Lcom/example/Unchanged;"));

    // Fields (two-pass reverse mapping turned `com.example.Token` -> `La/c;`!)
    assert_eq!(
        parsed
            .fields
            .get("La/c;->a:Ljava/lang/String;")
            .map(String::as_str),
        Some("raw")
    );
    assert_eq!(
        parsed.fields.get("La/b;->t:La/c;").map(String::as_str),
        Some("activeToken")
    );
    assert_eq!(
        parsed.fields.get("La/b;->g:[[La/c;").map(String::as_str),
        Some("tokenGrid")
    );
    assert_eq!(
        parsed.fields.get("La/b;->n:[I").map(String::as_str),
        Some("counts")
    );
    assert!(
        !parsed
            .fields
            .contains_key("La/b;->unchanged:Ljava/lang/String;")
    );

    // Methods (parameters & return types mapped via pass 1; <init>/<clinit>/inlined/sameName skipped)
    assert_eq!(
        parsed
            .methods
            .get("La/b;->d(ILjava/lang/String;[La/c;)Z")
            .map(String::as_str),
        Some("verifyToken")
    );
    assert_eq!(
        parsed.methods.get("La/b;->e(JDFSCB)[B").map(String::as_str),
        Some("signPayload")
    );
    assert_eq!(
        parsed.methods.get("La/d$e;->r()V").map(String::as_str),
        Some("run")
    );
    assert_eq!(
        parsed
            .methods
            .get("Lcom/example/Unchanged;->p()V")
            .map(String::as_str),
        Some("ping")
    );
    assert_eq!(parsed.methods.len(), 4);
}

#[test]
fn tiny_v2_parsing_supports_namespaces_comments_params_and_escapes() {
    let tiny = "\
tiny\t2\t0\tofficial\tintermediary\tnamed
\tescaped-names
c\ta/b\tnet/app/C_1\tcom/example/AuthClient
\tc\tClass comment ignored
\tf\tLjava/lang/String;\tc\tfield_1\tapiToken
\t\tc\tField comment ignored
\tm\t(I)Z\td\tmethod_1\tverifyToken
\t\tc\tMethod comment ignored
\t\tp\t1\t\t\tflags
\tm\t()V\t<init>\t<init>\t<init>
c\ta/e\t\t
\tf\tI\tx\tfield_2\tretryCount
";

    let parsed = parse_mappings(tiny, MappingFormat::Auto).unwrap();
    assert_eq!(parsed.format, MappingFormat::TinyV2);
    assert_eq!(parsed.skipped_lines, 0);
    assert_eq!(
        parsed.classes.get("La/b;").map(String::as_str),
        Some("AuthClient")
    );
    // Unmapped class `a/e` has no class rename, but its field is still parsed
    assert!(!parsed.classes.contains_key("La/e;"));
    assert_eq!(
        parsed
            .fields
            .get("La/b;->c:Ljava/lang/String;")
            .map(String::as_str),
        Some("apiToken")
    );
    assert_eq!(
        parsed.fields.get("La/e;->x:I").map(String::as_str),
        Some("retryCount")
    );
    assert_eq!(
        parsed.methods.get("La/b;->d(I)Z").map(String::as_str),
        Some("verifyToken")
    );
    assert_eq!(parsed.methods.len(), 1);
}

#[test]
fn jobf_parsing_handles_classes_fields_methods_and_packages() {
    let jobf = "\
# JADX deobfuscation map
p a.b = com.example
c com.obf.a = AuthClient
c com.obf.x = com.pkg.DottedTarget
c RootCls = RenamedRoot
f com.obf.a.b:Ljava/lang/String; = apiToken
f RootCls.k:I = count
m com.obf.a.c(I)Z = verifyToken
m com.obf.a.<init>()V = <init>
";

    let parsed = parse_mappings(jobf, MappingFormat::Auto).unwrap();
    assert_eq!(parsed.format, MappingFormat::Jobf);
    // `p` line is cleanly ignored with a warning
    assert_eq!(parsed.skipped_lines, 1);
    assert_eq!(parsed.warnings.len(), 1);

    assert_eq!(
        parsed.classes.get("Lcom/obf/a;").map(String::as_str),
        Some("AuthClient")
    );
    assert_eq!(
        parsed.classes.get("Lcom/obf/x;").map(String::as_str),
        Some("DottedTarget")
    );
    assert_eq!(
        parsed.classes.get("LRootCls;").map(String::as_str),
        Some("RenamedRoot")
    );
    assert_eq!(
        parsed
            .fields
            .get("Lcom/obf/a;->b:Ljava/lang/String;")
            .map(String::as_str),
        Some("apiToken")
    );
    assert_eq!(
        parsed.fields.get("LRootCls;->k:I").map(String::as_str),
        Some("count")
    );
    assert_eq!(
        parsed.methods.get("Lcom/obf/a;->c(I)Z").map(String::as_str),
        Some("verifyToken")
    );
    assert_eq!(parsed.methods.len(), 1);
}

#[test]
fn export_and_reimport_round_trip_all_three_formats() {
    let mut edits = RenameEdits::default();
    edits
        .classes
        .insert("La/b;".to_owned(), "AuthClient".to_owned());
    edits.classes.insert("La/c;".to_owned(), "Token".to_owned());
    edits
        .classes
        .insert("La/b$x;".to_owned(), "Session".to_owned());
    edits
        .classes
        .insert("LRoot;".to_owned(), "MainEntry".to_owned());
    edits
        .fields
        .insert("La/b;->f:La/c;".to_owned(), "apiToken".to_owned());
    edits
        .fields
        .insert("La/b;->arr:[[La/c;".to_owned(), "tokenMatrix".to_owned());
    edits.fields.insert(
        "La/b;->s:Ljava/lang/String;".to_owned(),
        "endpoint".to_owned(),
    );
    edits.methods.insert(
        "La/b;->m(ILa/c;[Ljava/lang/String;)Z".to_owned(),
        "verifyToken".to_owned(),
    );
    // Method in a class that itself is NOT renamed in `edits.classes`
    edits
        .methods
        .insert("La/d;->g()V".to_owned(), "ping".to_owned());

    for format in [
        MappingFormat::Proguard,
        MappingFormat::TinyV2,
        MappingFormat::Jobf,
    ] {
        let exported = export_mappings(&edits, format).unwrap();
        assert_eq!(
            detect_format(&exported),
            format,
            "detect_format for {format}"
        );

        let reparsed = parse_mappings(&exported, MappingFormat::Auto).unwrap();
        assert_eq!(reparsed.format, format);
        assert_eq!(
            reparsed.classes, edits.classes,
            "classes round-trip ({format})"
        );
        assert_eq!(
            reparsed.fields, edits.fields,
            "fields round-trip ({format})"
        );
        assert_eq!(
            reparsed.methods, edits.methods,
            "methods round-trip ({format})"
        );
    }

    // `Auto` defaults to ProGuard on export
    let auto_exported = export_mappings(&edits, MappingFormat::Auto).unwrap();
    assert_eq!(detect_format(&auto_exported), MappingFormat::Proguard);
}

#[test]
fn apply_mappings_respects_overwrite_validation_and_program_existence() {
    // Load a real DEX fixture to test Program-filtered mapping application.
    let fixture_path = dexrs_testkit::fixtures_dir().join("java-interfaces.dex");
    let raw = fs::read(&fixture_path).unwrap();
    let artifact = Artifact::from_bytes(&fixture_path, Bytes::from_vec(raw)).unwrap();
    let entries = artifact.dex_entries().unwrap();
    let mut program = Program::new();
    for entry in &entries {
        program
            .add_dex(entry.name(), entry.open().unwrap(), Role::Primary)
            .unwrap();
    }
    program.finish().unwrap();

    let syms = program.symbols();
    let mut real_class_desc: Option<String> = None;
    let mut real_field_desc: Option<String> = None;
    let mut real_method_desc: Option<String> = None;

    for cls in program.classes() {
        if real_class_desc.is_none() {
            real_class_desc = Some(syms.type_desc(cls.ty).to_owned());
        }
        if real_field_desc.is_none() {
            if let Some(f) = cls.fields.first() {
                real_field_desc = Some(syms.field_descriptor(f.id));
            }
        }
        if real_method_desc.is_none() {
            for m in &cls.methods {
                let name = syms.string(syms.method(m.id).name);
                if name != "<init>" && name != "<clinit>" {
                    real_method_desc = Some(syms.method_descriptor(m.id));
                    break;
                }
            }
        }
    }

    let cls_desc = real_class_desc.expect("fixture has at least one class");
    let meth_desc = real_method_desc.expect("fixture has at least one non-ctor method");

    let mut parsed =
        parse_mappings("c com.missing.Ghost = GhostClass\n", MappingFormat::Jobf).unwrap();
    parsed
        .classes
        .insert(cls_desc.clone(), "RenamedRealClass".to_owned());
    parsed
        .classes
        .insert("La/Invalid;".to_owned(), "class".to_owned()); // Java keyword -> invalid
    parsed
        .methods
        .insert(meth_desc.clone(), "renamedRealMethod".to_owned());
    parsed.methods.insert(
        "Lcom/missing/Ghost;->foo()V".to_owned(),
        "missingMethod".to_owned(),
    );
    if let Some(ref f_desc) = real_field_desc {
        parsed
            .fields
            .insert(f_desc.clone(), "renamedRealField".to_owned());
    }

    // Seed an existing rename on `cls_desc` to verify `overwrite: false` vs `true`.
    let mut edits = RenameEdits::default();
    edits
        .classes
        .insert(cls_desc.clone(), "UserChosenName".to_owned());

    let opts_keep = MappingImportOptions {
        format: MappingFormat::Jobf,
        overwrite: false,
        skip_invalid: true,
        ..MappingImportOptions::default()
    };
    let report1 = apply_mappings_to_edits(&parsed, &mut edits, Some(&program), &opts_keep);
    assert_eq!(
        edits.classes.get(&cls_desc).map(String::as_str),
        Some("UserChosenName")
    );
    assert_eq!(
        edits.methods.get(&meth_desc).map(String::as_str),
        Some("renamedRealMethod")
    );
    assert_eq!(report1.classes_applied, 0);
    assert_eq!(report1.methods_applied, 1);
    assert_eq!(
        report1.fields_applied,
        usize::from(real_field_desc.is_some())
    );
    assert_eq!(report1.skipped_existing, 1);
    assert_eq!(report1.skipped_invalid, 1);
    assert_eq!(report1.not_found, 2); // GhostClass + missingMethod
    assert!(!edits.classes.contains_key("Lcom/missing/Ghost;"));

    let report_json = report1.to_json();
    assert_eq!(
        report_json.get("not_found").and_then(JsonValue::as_u64),
        Some(2)
    );
    assert_eq!(
        report_json
            .get("skipped_invalid")
            .and_then(JsonValue::as_u64),
        Some(1)
    );

    // With `overwrite: true`, existing class rename is overwritten.
    let opts_overwrite = MappingImportOptions {
        overwrite: true,
        ..opts_keep
    };
    let report2 = apply_mappings_to_edits(&parsed, &mut edits, Some(&program), &opts_overwrite);
    assert_eq!(
        edits.classes.get(&cls_desc).map(String::as_str),
        Some("RenamedRealClass")
    );
    assert_eq!(report2.classes_applied, 1);
    assert_eq!(report2.skipped_existing, 0);

    // `import_mappings` enforces `max_bytes` and `skip_invalid: false`.
    let mut strict_edits = RenameEdits::default();
    let tiny_limit = MappingImportOptions {
        max_bytes: 8,
        ..MappingImportOptions::default()
    };
    assert!(matches!(
        import_mappings("c a.b = AuthClient\n", &mut strict_edits, None, &tiny_limit),
        Err(MappingError::InputTooLarge { .. })
    ));

    let strict_opts = MappingImportOptions {
        skip_invalid: false,
        ..MappingImportOptions::default()
    };
    assert!(matches!(
        import_mappings("c a.b = class\n", &mut strict_edits, None, &strict_opts),
        Err(MappingError::InvalidIdentifier { .. })
    ));
    assert!(strict_edits.is_empty());
}
