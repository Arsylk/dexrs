//! The plugin's proposals on the naming fixtures (`docs/PLUGINS.md` §7, "Proposals"): one
//! site per rule of §6.3 and §6.4 of `fixtures/src/java/naming/` with its expected printed
//! name, the smali fixture's debug-info name that is no Java identifier, every accessor
//! refusal, numbering on and off, and field proposals checked against the declaring class's
//! hierarchy and the short-name rule (`Fields.java`).
//!
//! Local names are checked on the release and R8 variants, which carry no debug info, and on
//! the debug variant where its names are restricted identifiers the printer does not take.

mod common;

#[allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test failures are the test's"
)]
mod tests {
    use std::collections::BTreeMap;

    use super::common::{self, fixture_texts, method, options, unit};

    const LOCALS: &str = "fx/java/naming/Locals.java";

    /// Asserts that `text` holds every line of `lines` (each trimmed of its indentation).
    fn holds(text: &str, lines: &[&str], what: &str) {
        for l in lines {
            assert!(
                text.lines().any(|x| x.trim() == *l),
                "{what}: no line `{l}` in\n{text}"
            );
        }
    }

    /// The local-name sites of `Locals`, each with the lines its method must print.
    const SITES: [(&str, &[&str]); 17] = [
        (
            "knownService",
            &["Object connectivityManager = ctx.getSystemService(\"connectivity\");"],
        ),
        (
            "otherService",
            &["Object myThingService = ctx.getSystemService(\"my_thing\");"],
        ),
        (
            "methodLookup",
            &[
                "Method parseIntMethod = Integer.class.getMethod(\"parseInt\", new Class[]{String.class});",
            ],
        ),
        (
            "fieldLookup",
            &["Field secretValueField = Locals.class.getDeclaredField(\"secretValue\");"],
        ),
        (
            "intent",
            &[
                "String c2Url = intent.getStringExtra(\"c2_url\");",
                "boolean hasPayload = intent.hasExtra(\"payload\");",
            ],
        ),
        (
            "bundle",
            &[
                "boolean hasPayloadReady = bundle.containsKey(\"payload_ready\");",
                "String botId = bundle.getString(\"bot_id\");",
            ],
        ),
        (
            "baseBundle",
            &["String userName = bundle.getString(\"user-name\");"],
        ),
        (
            "persistableBundle",
            &["String text = bundle.getString(\"android.intent.extra.TEXT\");"],
        ),
        (
            "prefs",
            &[
                "String token = prefs.getString(\"token\", null);",
                "boolean hasDeviceId = prefs.contains(\"com.bad.sample.DEVICE_ID\");",
            ],
        ),
        (
            "json",
            &[
                "boolean isDeviceIdNull = json.isNull(\"device_id\");",
                "boolean hasCommand = json.has(\"command\");",
                "String label = json.optString(\"label\");",
            ],
        ),
        (
            "map",
            &[
                "Object command = map.get(\"command\");",
                "boolean hasTarget = map.containsKey(\"target\");",
                "Object classValue = hash.getOrDefault(\"class\", \"x\");",
            ],
        ),
        ("array", &["String[] strArr = text.split(\",\");"]),
        ("hierarchyClass", &["ab worker = new ab(n);"]),
        ("hierarchyInterface", &["ac runnableImpl = new ac(n);"]),
        (
            "restricted",
            &[
                "AtomicInteger counter = new AtomicInteger(n);",
                "Properties props = new Properties();",
            ],
        ),
        (
            "duplicates",
            &["String str1 = a.trim();", "String str2 = b.trim();"],
        ),
        // The type table alone, where no call names the value.
        (
            "restricted",
            &["props.setProperty(\"n\", counter.toString());"],
        ),
    ];

    #[test]
    fn every_local_rule_names_its_site_in_the_variants_without_debug_info() {
        let opts = options(Some(&[]), false);
        for file in ["java-naming.release.dex", "java-naming.r8.dex"] {
            let texts = fixture_texts(file, &opts);
            let text = unit(&texts, LOCALS);
            for (m, lines) in SITES {
                holds(method(text, m), lines, &format!("{file} {m}"));
            }
        }
    }

    #[test]
    fn without_the_plugin_the_printer_names_them_from_their_types() {
        let opts = options(None, false);
        let texts = fixture_texts("java-naming.release.dex", &opts);
        let text = unit(&texts, LOCALS);
        holds(
            method(text, "knownService"),
            &["Object obj = ctx.getSystemService(\"connectivity\");"],
            "no plugin",
        );
        holds(
            method(text, "intent"),
            &[
                "String str = intent.getStringExtra(\"c2_url\");",
                "boolean z = intent.hasExtra(\"payload\");",
            ],
            "no plugin",
        );
        holds(
            method(text, "duplicates"),
            &["String str = a.trim();", "String str2 = b.trim();"],
            "no plugin",
        );
    }

    #[test]
    fn debug_names_stay_unless_the_printer_refuses_them() {
        let opts = options(Some(&[]), false);
        let texts = fixture_texts("java-naming.dex", &opts);
        let text = unit(&texts, LOCALS);
        // `var` and `record` are restricted identifiers: the plugin names them.
        holds(
            method(text, "restricted"),
            &[
                "AtomicInteger counter = new AtomicInteger(n);",
                "Properties props = new Properties();",
            ],
            "debug restricted",
        );
        // Names the printer takes are never asked about.
        holds(
            method(text, "duplicates"),
            &["String first = a.trim();", "String second = b.trim();"],
            "debug names",
        );
        holds(
            method(text, "intent"),
            &["String url = intent.getStringExtra(\"c2_url\");"],
            "debug names",
        );
    }

    #[test]
    fn numbering_is_the_plugins_option() {
        let off = options(Some(&["smart-naming.number-duplicates=false"]), false);
        let texts = fixture_texts("java-naming.release.dex", &off);
        holds(
            method(unit(&texts, LOCALS), "duplicates"),
            &["String str = a.trim();", "String str2 = b.trim();"],
            "numbering off",
        );
        // Numbering covers the printer's own bases too (docs/PLUGINS.md §6.3).
        let on = options(Some(&[]), false);
        let texts = fixture_texts("java-naming.release.dex", &on);
        let text = unit(&texts, LOCALS);
        holds(
            method(text, "duplicates"),
            &["String str1 = a.trim();", "String str2 = b.trim();"],
            "numbering on",
        );
    }

    #[test]
    fn impl_naming_off_keeps_meaningless_types_names() {
        let opts = options(Some(&["smart-naming.impl-naming=false"]), false);
        let texts = fixture_texts("java-naming.release.dex", &opts);
        let text = unit(&texts, LOCALS);
        holds(
            method(text, "hierarchyClass"),
            &["ab abVar = new ab(n);"],
            "no impl",
        );
        holds(
            method(text, "hierarchyInterface"),
            &["ac acVar = new ac(n);"],
            "no impl",
        );
    }

    #[test]
    fn a_debug_name_that_is_no_identifier_is_replaced() {
        let with = fixture_texts("smali-naming.dex", &options(Some(&[]), false));
        let text = unit(&with, "fx/smali/naming/Names.java");
        holds(
            method(text, "read"),
            &[
                "String userId = intent.getStringExtra(\"user_id\");",
                "return userId.concat(userId);",
            ],
            "smali",
        );
        holds(
            method(text, "count"),
            &["AtomicInteger counter = new AtomicInteger(n);"],
            "smali",
        );
        let without = fixture_texts("smali-naming.dex", &options(None, false));
        let text = unit(&without, "fx/smali/naming/Names.java");
        holds(
            method(text, "read"),
            &["String str = intent.getStringExtra(\"user_id\");"],
            "smali without",
        );
    }

    /// The file of the class printed as `simple` in package `fx.java.naming`.
    fn class_file<'t>(texts: &'t BTreeMap<String, String>, simple: &str) -> &'t str {
        unit(texts, &format!("fx/java/naming/{simple}.java"))
    }

    /// The printed simple name of the top-level class renamed from `original`.
    fn renamed_class(texts: &BTreeMap<String, String>, original: &str) -> String {
        let marker = format!("/* renamed from: fx.java.naming.{original} */");
        for (path, text) in texts {
            if text.contains(&marker) {
                let file = path.rsplit('/').next().unwrap();
                return file.trim_end_matches(".java").to_owned();
            }
        }
        panic!("no class renamed from {original}");
    }

    #[test]
    fn members_are_proposed_under_rename_short() {
        for file in [
            "java-naming.release.dex",
            "java-naming.r8.dex",
            "java-naming.dex",
        ] {
            let texts = fixture_texts(file, &options(Some(&[]), true));
            // Classes from their supertypes: the first takes the base, the second its number.
            assert_eq!(renamed_class(&texts, "ac"), "RunnableImpl", "{file}");
            let second = renamed_class(&texts, "ae");
            assert!(
                second.starts_with("RunnableImpl") && second.len() > "RunnableImpl".len(),
                "{file}: {second}"
            );
            assert!(
                second["RunnableImpl".len()..]
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            );
            // A class whose supertypes are neither known nor framework keeps its derived name.
            let ab = renamed_class(&texts, "ab");
            assert!(ab.starts_with('C'), "{file}: {ab}");
            let members = class_file(&texts, "Members");
            holds(
                members,
                &[
                    "RunnableImpl runnableImpl;",
                    "String str;",
                    "Thread thread;",
                    "/* renamed from: fx.java.naming.Members$q */",
                    "static class ComparatorImpl implements Comparator<String> {",
                ],
                file,
            );
            // Verified accessors.
            let b = class_file(&texts, "Box");
            for l in [
                "String getValue() {",
                "void setValue(String v) {",
                "static int getTotal() {",
                "static void setTotal(int t) {",
            ] {
                assert!(b.contains(l), "{file}: no `{l}` in\n{b}");
            }
            // Refusals: the override group, an overload, a supertype, a subtype, a subtype's
            // other supertype, a variable-arity method. Each keeps its derived name.
            let refused = [
                ("Base1", "a"),
                ("Sub1", "a"),
                (&*renamed_class(&texts, "Ov"), "b"),
                ("Kid2", "e"),
                ("Par3", "f"),
                (&*renamed_class(&texts, "P4"), "g"),
                (&*renamed_class(&texts, "Va"), "h"),
            ];
            for (class, original) in refused {
                let text = class_file(&texts, class);
                let printed = renamed_method(text, original);
                assert!(
                    printed.len() > 1
                        && printed.starts_with('m')
                        && printed[1..].bytes().all(|b| b.is_ascii_digit()),
                    "{file}: {class}.{original} prints as {printed}\n{text}"
                );
            }
        }
    }

    /// The printed name of the method renamed from `original` in `text`: the name on the
    /// declaration after its `renamed from` comment.
    fn renamed_method<'t>(text: &'t str, original: &str) -> &'t str {
        let marker = format!("/* renamed from: {original} */");
        let mut lines = text.lines();
        while let Some(l) = lines.next() {
            if l.trim() == marker {
                let decl = lines.next().unwrap();
                let head = decl.split('(').next().unwrap();
                return head.rsplit(' ').next().unwrap();
            }
        }
        panic!("no method renamed from {original} in\n{text}");
    }

    /// The printed name of the field renamed from `original` in `text`: the name its
    /// declaration after its `renamed from` comment declares.
    fn renamed_field<'t>(text: &'t str, original: &str) -> &'t str {
        let marker = format!("/* renamed from: {original} */");
        let mut lines = text.lines();
        while let Some(l) = lines.next() {
            if l.trim() == marker {
                let decl = lines.next().unwrap();
                let head = decl.split(" = ").next().unwrap().trim_end_matches(';');
                return head.rsplit(' ').next().unwrap();
            }
        }
        panic!("no field renamed from {original} in\n{text}");
    }

    /// Whether `name` is `base` followed by a number.
    fn numbered(name: &str, base: &str) -> bool {
        name.len() > base.len()
            && name.starts_with(base)
            && name[base.len()..].bytes().all(|b| b.is_ascii_digit())
    }

    #[test]
    fn field_proposals_avoid_the_fields_of_the_hierarchy_and_short_names() {
        for file in [
            "java-naming.release.dex",
            "java-naming.r8.dex",
            "java-naming.dex",
        ] {
            let texts = fixture_texts(file, &options(Some(&[]), true));
            // Each pair of String fields would hide one another, or make a simple name
            // ambiguous, under one name: one takes `str`, the other its numbered form.
            for (a, fa, b, fb) in [
                ("StaticBase", "c", "StaticSub", "d"),
                ("Consts", "e", "ConstUser", "f"),
                ("Left", "g", "Right", "h"),
            ] {
                let x = renamed_field(class_file(&texts, a), fa);
                let y = renamed_field(class_file(&texts, b), fb);
                assert!(
                    (x == "str" && numbered(y, "str")) || (y == "str" && numbered(x, "str")),
                    "{file}: {a}.{fa} prints as {x}, {b}.{fb} as {y}"
                );
            }
            // `out` is FilterOutputStream's protected field.
            let tee = renamed_field(class_file(&texts, "Tee"), "a");
            assert!(numbered(tee, "out"), "{file}: Tee.a prints as {tee}");
            // `l`, `b` and `it` are short: the derived names stay.
            let short = class_file(&texts, "ShortTypes");
            for original in ["g", "j", "i"] {
                let printed = renamed_field(short, original);
                assert!(
                    numbered(printed, "f"),
                    "{file}: ShortTypes.{original} prints as {printed}"
                );
            }
        }
    }

    #[test]
    fn members_without_the_plugin_get_derived_names() {
        let texts = fixture_texts("java-naming.release.dex", &options(None, true));
        let ac = renamed_class(&texts, "ac");
        assert!(ac.starts_with('C'), "{ac}");
        let b = class_file(&texts, "Box");
        assert!(!b.contains("getValue"), "{b}");
    }

    #[test]
    fn deobf_naming_off_proposes_no_member_and_infer_off_no_accessor() {
        let texts = fixture_texts(
            "java-naming.release.dex",
            &options(Some(&["smart-naming.deobf-naming=false"]), true),
        );
        assert!(renamed_class(&texts, "ac").starts_with('C'));
        assert!(!class_file(&texts, "Box").contains("getValue"));
        // Locals are still named.
        holds(
            method(unit(&texts, LOCALS), "intent"),
            &["String c2Url = intent.getStringExtra(\"c2_url\");"],
            "deobf off",
        );
        let texts = fixture_texts(
            "java-naming.release.dex",
            &options(Some(&["smart-naming.infer-method-names=false"]), true),
        );
        assert_eq!(renamed_class(&texts, "ac"), "RunnableImpl");
        assert!(!class_file(&texts, "Box").contains("getValue"));
        let texts = fixture_texts(
            "java-naming.release.dex",
            &options(Some(&["smart-naming.impl-naming=false"]), true),
        );
        assert!(renamed_class(&texts, "ac").starts_with('C'));
        assert!(class_file(&texts, "Box").contains("String getValue() {"));
    }

    #[test]
    fn the_plugin_is_neutral_where_it_proposes_nothing() {
        // Without --rename-short no member of the fixture is renamed, so only locals change:
        // every unit but Locals prints alike with and without the plugin when numbering
        // is off and every local has a debug name the printer takes.
        let with = fixture_texts(
            "java-naming.dex",
            &options(Some(&["smart-naming.number-duplicates=false"]), false),
        );
        let without = fixture_texts("java-naming.dex", &options(None, false));
        assert_eq!(
            with.keys().collect::<Vec<_>>(),
            without.keys().collect::<Vec<_>>()
        );
        for (path, text) in &with {
            if path == LOCALS {
                continue;
            }
            assert_eq!(text, &without[path], "{path}");
        }
        let _ = common::embedded();
    }
}
