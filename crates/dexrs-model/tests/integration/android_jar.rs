//! The class set of the local SDK's `android.jar` (ignored by default, run
//! by `scripts/check.sh --apk`): built from the jar with a minimal
//! class-file reader of these tests (`dexrs-classfile` is the workspace's
//! reader; this one only measures), then read and joined to a program, with
//! the time against the budget of `docs/DECOMPILE.md` §3: loading the set
//! and joining it to the hierarchy takes under 50 ms (asserted in release
//! builds; a debug build only reports). Known queries are answered through
//! the joined set, and with `DEXRS_APKS` each application is joined to it
//! and its references resolved with and without the set. The join to an
//! application costs more than the join to an empty program, because the
//! interner it hashes into and the hierarchy it extends are larger, so the
//! budget is measured and reported on each application too: reading the
//! set plus what the set adds to `finish`, each the best of five runs. It
//! is not asserted there: `finish` of the 10-entry application runs in
//! parallel and varies by more than the join costs on a loaded machine.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    reason = "tests fail by panicking on the inputs they chose and print what they measured"
)]

use super::common;

use std::path::Path;
use std::time::Instant;

use dexrs_container::ZipArchive;
use dexrs_model::classset::ClassSetBuilder;
use dexrs_model::{
    ClassSet, Enclosing, ExternalKind, InvokeKind, Lub, Overridden, Program, Resolution, Subtype,
};
use dexrs_testkit::real_apks;

const ANDROID_JAR: &str = "/opt/android-sdk/platforms/android-37.0/android.jar";
const BUDGET_MS: f64 = 50.0;

/// The class set of `android.jar`, built in memory, or `None` (with the
/// reason printed) when the jar is missing.
fn android_set() -> Option<Vec<u8>> {
    let path = Path::new(ANDROID_JAR);
    if !path.exists() {
        eprintln!("skipped: {ANDROID_JAR} is missing");
        return None;
    }
    let t = Instant::now();
    let bytes = std::fs::read(path).unwrap();
    let zip = ZipArchive::parse(&bytes).unwrap();
    let mut builder = ClassSetBuilder::new();
    builder.set_label("android-37.0/android.jar");
    let (mut read, mut refused) = (0, Vec::new());
    for entry in zip.entries() {
        let entry = entry.unwrap();
        let name = entry.name();
        if !name.ends_with(".class") || name.ends_with("module-info.class") {
            continue;
        }
        let data = entry.read().unwrap();
        let Some(record) = common::classfile::read(&data) else {
            refused.push(format!("{name}: unreadable"));
            continue;
        };
        let descriptor = record.descriptor.clone();
        match builder.add(record) {
            Ok(_) => read += 1,
            Err(e) => refused.push(format!("{descriptor}: {e}")),
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
    let set = builder.build().unwrap();
    println!(
        "built the class set of {read} classes of android.jar: {} bytes in {:.2} s",
        set.len(),
        t.elapsed().as_secs_f64()
    );
    Some(set)
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "reads android.jar; run by scripts/check.sh --apk"]
fn apk_android_jar_class_set_loads_and_joins_within_budget() {
    let Some(bytes) = android_set() else {
        return;
    };
    // The best of five runs, each from the bytes: the machine is shared.
    let mut best = (f64::MAX, f64::MAX);
    let mut set = None;
    for _ in 0..5 {
        let copy = bytes.clone();
        let t = Instant::now();
        let s = ClassSet::from_bytes(copy).unwrap();
        let load = ms(t);
        let mut p = Program::new();
        p.set_framework(&s).unwrap();
        let t = Instant::now();
        p.finish().unwrap();
        let join = ms(t);
        if load + join < best.0 + best.1 {
            best = (load, join);
        }
        drop(p);
        set = Some(s);
    }
    let set = set.unwrap();
    let (load, join) = best;
    println!(
        "android.jar set: {} classes, {} methods, {} fields, {} strings; \
         from_bytes {load:.1} ms + set_framework/finish {join:.1} ms = {:.1} ms \
         (budget {BUDGET_MS} ms, {} build)",
        set.len(),
        set.method_count(),
        set.field_count(),
        set.string_count(),
        load + join,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    if !cfg!(debug_assertions) {
        assert!(load + join < BUDGET_MS, "{:.1} ms", load + join);
    }

    // Known answers through the joined set, with a fixture that references
    // List.get and implements Runnable without naming Runnable.run.
    let fixture = dexrs_testkit::fixtures_dir().join("java-annotations.dex");
    let artifact = common::open(&fixture);
    let entries = common::entries(&artifact);
    let mut p = common::load(&entries);
    p.set_framework(&set).unwrap();
    p.finish().unwrap();
    let s = p.symbols();
    let t = |d: &str| s.lookup_type(d).unwrap_or_else(|| panic!("{d}"));
    let chain: Vec<&str> = p
        .superclass_chain(t("Ljava/util/ArrayList;"))
        .map(|x| s.type_desc(x))
        .collect();
    assert_eq!(
        chain,
        [
            "Ljava/util/AbstractList;",
            "Ljava/util/AbstractCollection;",
            "Ljava/lang/Object;"
        ]
    );
    assert_eq!(
        p.is_subtype(t("Ljava/lang/String;"), t("Ljava/lang/CharSequence;")),
        Subtype::Yes
    );
    assert_eq!(
        p.lub(t("Ljava/util/ArrayList;"), t("Ljava/util/LinkedList;")),
        Lub {
            ty: t("Ljava/util/AbstractList;"),
            widened: false
        }
    );
    let entry = p.class_decl(t("Ljava/util/Map$Entry;")).unwrap();
    assert_eq!(entry.enclosing, Enclosing::Class(t("Ljava/util/Map;")));
    assert_eq!(entry.simple_name.as_deref(), Some("Entry"));
    let overloads: Vec<String> = p
        .framework_methods(t("Ljava/lang/String;"), "valueOf")
        .iter()
        .map(|m| m.descriptor.to_string())
        .collect();
    assert!(
        overloads.contains(&"(I)Ljava/lang/String;".to_owned()),
        "{overloads:?}"
    );
    assert!(overloads.len() >= 9, "{overloads:?}");
    let get = s
        .lookup_method_desc("Ljava/util/List;->get(I)Ljava/lang/Object;")
        .unwrap();
    assert_eq!(
        p.method_decl(get).unwrap().signature.as_deref(),
        Some("(I)TE;")
    );
    assert_eq!(
        p.resolve_method(get, InvokeKind::Interface),
        Resolution::External {
            kind: ExternalKind::Framework
        }
    );
    let run = s
        .lookup_method_desc("Lfx/java/annotations/Annotations$1;->run()V")
        .unwrap();
    assert!(
        s.lookup_method_desc("Ljava/lang/Runnable;->run()V")
            .is_none()
    );
    assert_eq!(
        p.overridden_by(run),
        [Overridden::Framework {
            ty: t("Ljava/lang/Runnable;"),
            name: "run".into(),
            descriptor: "()V".into()
        }]
    );
}

#[test]
#[ignore = "needs DEXRS_APKS and android.jar; run by scripts/check.sh --apk"]
fn apk_applications_resolve_through_the_android_jar_set() {
    let apks = real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    let Some(bytes) = android_set() else {
        return;
    };
    let set = ClassSet::from_bytes(bytes.clone()).unwrap();
    for apk in &apks {
        let artifact = common::open(apk);
        let entries = common::entries(&artifact);
        // The budget on the application: from_bytes plus what the set adds
        // to finish, each the best of five runs (the machine is shared).
        let (mut plain, mut joined, mut load) = (f64::MAX, f64::MAX, f64::MAX);
        for _ in 0..5 {
            let mut without = common::load(&entries);
            let t = Instant::now();
            without.finish().unwrap();
            plain = plain.min(ms(t));
            drop(without);
            let copy = bytes.clone();
            let t = Instant::now();
            let s = ClassSet::from_bytes(copy).unwrap();
            load = load.min(ms(t));
            let mut with = common::load(&entries);
            with.set_framework(&s).unwrap();
            let t = Instant::now();
            with.finish().unwrap();
            joined = joined.min(ms(t));
        }
        let best = load + (joined - plain).max(0.0);
        println!(
            "{}: android.jar set read {load:.1} ms + joined {:.1} ms (finish {joined:.1} ms \
             with the set, {plain:.1} ms without) = {best:.1} ms, best of 5 (budget \
             {BUDGET_MS} ms, {} build)",
            apk.display(),
            joined - plain,
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        let mut without = common::load(&entries);
        without.finish().unwrap();
        let mut with = common::load(&entries);
        with.set_framework(&set).unwrap();
        with.finish().unwrap();
        // Each referenced method, resolved with the kind its first call uses.
        without.build_xrefs();
        let count = |p: &Program<'_>| {
            let (mut framework, mut unknown, mut unresolved, mut defined) =
                (0u64, 0u64, 0u64, 0u64);
            for m in p.symbols().method_ids() {
                let Some(kind) = without
                    .xrefs_to_method(m)
                    .first()
                    .and_then(dexrs_model::Site::invoke_kind)
                else {
                    continue;
                };
                match p.resolve_method(m, kind) {
                    Resolution::External {
                        kind: ExternalKind::Framework,
                    } => framework += 1,
                    Resolution::External { .. } => unknown += 1,
                    Resolution::Unresolved => unresolved += 1,
                    _ => defined += 1,
                }
            }
            (framework, unknown, unresolved, defined)
        };
        let t = Instant::now();
        let before = count(&without);
        let after = count(&with);
        let resolve = ms(t);
        let mut framework_overrides = 0u64;
        for def in with.classes() {
            for m in &def.methods {
                framework_overrides += with
                    .overridden_by(m.id)
                    .iter()
                    .filter(|o| matches!(o, Overridden::Framework { .. }))
                    .count() as u64;
            }
        }
        println!(
            "{}: finish {plain:.1} ms without the set, {joined:.1} ms with it \
             (join {:.1} ms); {} framework classes joined; method references \
             (framework, unknown, unresolved, defined) by the kind of their first call: \
             without {before:?}, with {after:?} ({resolve:.0} ms for both); \
             {framework_overrides} overridden framework methods without an id",
            apk.display(),
            joined - plain,
            set.len()
        );
        assert!(after.0 > before.0 && after.1 < before.1);
        assert!(after.2 <= before.2, "the set makes no call unresolved");

        // A dispatched call that resolves to a framework method has a
        // target: the set lists the public API only, so a framework class's
        // hidden subtypes stand behind the reference
        // (PackageManager.checkPermission, whose implementation is hidden,
        // had none). Without a set every such call has the reference itself.
        let t = Instant::now();
        let (mut dispatched, mut empty) = (0u64, 0u64);
        for m in with.symbols().method_ids() {
            let Some(kind) = without
                .xrefs_to_method(m)
                .first()
                .and_then(dexrs_model::Site::invoke_kind)
                .filter(|k| matches!(k, InvokeKind::Virtual | InvokeKind::Interface))
            else {
                continue;
            };
            match with.resolve_method(m, kind) {
                Resolution::Unresolved => {}
                Resolution::External {
                    kind: ExternalKind::Framework,
                } => {
                    dispatched += 1;
                    assert!(
                        !with.possible_targets(m, kind).is_empty(),
                        "{}",
                        with.symbols().method_descriptor(m)
                    );
                }
                // An abstract application method that no defined class
                // implements, which only dead code calls, has none.
                _ => empty += u64::from(with.possible_targets(m, kind).is_empty()),
            }
        }
        // Overriding is the inverse of being overridden, between every
        // method the application declares and every method they override
        // (interfaces that redeclare an Object method broke it): each
        // overridden method's overriders computed once.
        let mut down: std::collections::HashMap<dexrs_model::MethodId, Vec<_>> =
            std::collections::HashMap::new();
        let mut pairs = 0u64;
        for def in with.classes() {
            for m in &def.methods {
                for o in with.overridden_by(m.id) {
                    let Some(up) = o.method() else {
                        continue;
                    };
                    pairs += 1;
                    let overriders = down.entry(up).or_insert_with(|| with.overrides_of(up));
                    assert!(
                        overriders.contains(&m.id),
                        "{} overrides {}",
                        with.symbols().method_descriptor(m.id),
                        with.symbols().method_descriptor(up)
                    );
                }
            }
        }
        let mut ups: Vec<_> = down.keys().copied().collect();
        ups.sort_unstable();
        for up in ups {
            // overridden_by answers for the methods a DEX entry defines.
            for &m in down[&up].iter().filter(|&&m| with.method_def(m).is_some()) {
                assert!(
                    with.overridden_by(m).contains(&Overridden::Method(up)),
                    "{} is overridden by {}",
                    with.symbols().method_descriptor(up),
                    with.symbols().method_descriptor(m)
                );
            }
        }
        println!(
            "{}: {dispatched} dispatched calls of framework methods all have targets \
             ({empty} of application methods have none); {pairs} override pairs agree \
             both ways ({:.0} ms)",
            apk.display(),
            ms(t)
        );
    }
}
