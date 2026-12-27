//! Every class of every fixture goes through [`read_metadata`]: the classes of the
//! Kotlin sets decode without an error, every other class has no metadata, and a
//! decoded class's name maps back to the class it describes. The real applications of
//! `DEXRS_APKS` get the same walk in `apk_metadata_decodes` (ignored by default, run by
//! `scripts/check.sh --apk`).

// Tests assert on fixtures they read themselves; unwrap and panic are the intended failure
// mode here, and the counts and timings are printed on purpose so `--nocapture` shows
// them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::collections::BTreeMap;
use std::time::Instant;

use dexrs_container::Artifact;
use dexrs_kotlin::{KotlinMetadata, class_descriptor, read_header, read_metadata};

/// The JVM internal name of a Kotlin class name: a local class drops its leading `.`,
/// any other class has its nesting dots replaced by `$` (`ClassName.toJvmInternalName`).
fn internal_name(class_name: &str) -> String {
    match class_name.strip_prefix('.') {
        Some(local) => local.to_owned(),
        None => class_descriptor(class_name)
            .trim_start_matches('L')
            .trim_end_matches(';')
            .to_owned(),
    }
}

#[test]
fn every_fixture_class_reads_and_only_kotlin_classes_have_metadata() {
    let mut failures = Vec::new();
    let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut fixtures = 0;
    let mut local = 0;
    for fixture in dexrs_testkit::require_fixtures() {
        fixtures += 1;
        let kotlin = fixture.name.starts_with("kotlin-");
        common::for_each_class(&fixture.path, |class| {
            let at = format!("{} {}", fixture.name, class.descriptor_lossy());
            let header = match read_header(class.dex, &class.def) {
                Ok(h) => h,
                Err(e) => {
                    failures.push(format!("{at}: header: {e}"));
                    return;
                }
            };
            let metadata = match read_metadata(class.dex, &class.def) {
                Ok(m) => m,
                Err(e) => {
                    failures.push(format!("{at}: {e}"));
                    return;
                }
            };
            let Some(m) = metadata else {
                assert!(header.is_none(), "{at}: header without metadata");
                return;
            };
            if !kotlin {
                failures.push(format!("{at}: metadata outside the Kotlin sets"));
            }
            let header = header.unwrap();
            assert_eq!(header.version().unwrap(), m.version, "{at}");
            let is_r8o = fixture.name.strip_suffix(".r8o").is_some();
            let is_r8s = fixture.name.strip_suffix(".r8s").is_some();
            if !fixture.name.starts_with("kotlin-legacy") && !is_r8o && !is_r8s {
                assert_eq!(m.version.to_string(), "2.4.0", "{at}");
            }
            *kinds.entry(m.metadata.kind_name()).or_default() += 1;
            if let KotlinMetadata::Class(c) = &m.metadata {
                // A local name need not be the class's own: an enum entry with a body is
                // `.Enum.ENTRY`, and an anonymous object copied out of an inlined
                // function keeps the name of the original.
                if c.name.starts_with('.') {
                    local += 1;
                } else if !is_r8o {
                    let descriptor = format!("L{};", internal_name(&c.name));
                    if descriptor != class.descriptor_lossy() {
                        failures.push(format!("{at}: class name {} maps to {descriptor}", c.name));
                    }
                }
                for nested in &c.nested_classes {
                    assert!(!nested.contains('/'), "{at}: nested class {nested}");
                }
            }
        });
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    println!("{fixtures} fixtures, Kotlin metadata by kind: {kinds:?}, {local} local class names");
    assert!(kinds.get("Class").copied().unwrap_or(0) >= 142, "{kinds:?}");
    assert!(
        kinds.get("FileFacade").copied().unwrap_or(0) >= 22,
        "{kinds:?}"
    );
    assert!(
        kinds.get("SyntheticClass").copied().unwrap_or(0) >= 46,
        "{kinds:?}"
    );
}

#[test]
fn local_and_nested_class_names_map_to_internal_names() {
    assert_eq!(internal_name("a/b/C"), "a/b/C");
    assert_eq!(internal_name("a/b/C.D"), "a/b/C$D");
    assert_eq!(internal_name(".a/b/C$f$1"), "a/b/C$f$1");
}

/// Every class of every DEX file of the real applications: how many carry Kotlin
/// metadata, of which kind, how many fail to decode and why, and the time it took.
#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_metadata_decodes() {
    let apks = dexrs_testkit::real_apks();
    assert!(!apks.is_empty(), "DEXRS_APKS names no application");
    for apk in apks {
        let artifact = Artifact::open(&apk).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let start = Instant::now();
        let mut classes = 0usize;
        let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut errors: BTreeMap<String, usize> = BTreeMap::new();
        let mut first_errors = Vec::new();
        let mut members = 0usize;
        for entry in &entries {
            let dex = entry.open().unwrap();
            for (_, def) in dex.class_defs().entries() {
                classes += 1;
                match read_metadata(&dex, &def) {
                    Ok(None) => {}
                    Ok(Some(m)) => {
                        *kinds.entry(m.metadata.kind_name()).or_default() += 1;
                        members += match &m.metadata {
                            KotlinMetadata::Class(c) => {
                                c.functions.len() + c.properties.len() + c.constructors.len()
                            }
                            KotlinMetadata::FileFacade(p)
                            | KotlinMetadata::MultiFileClassPart { package: p, .. } => {
                                p.functions.len() + p.properties.len()
                            }
                            _ => 0,
                        };
                    }
                    Err(e) => {
                        let kind = format!("{e:?}");
                        let kind = kind.split([' ', '(', '{']).next().unwrap_or("").to_owned();
                        *errors.entry(kind).or_default() += 1;
                        if first_errors.len() < 10 {
                            let name = dex
                                .type_desc(def.class)
                                .map(|d| d.to_string())
                                .unwrap_or_default();
                            first_errors.push(format!("{entry} {name}: {e}"));
                        }
                    }
                }
            }
        }
        let elapsed = start.elapsed();
        let decoded: usize = kinds.values().sum();
        println!(
            "{}: {} DEX files, {classes} classes, {decoded} with Kotlin metadata {kinds:?}, \
             {members} members, errors {errors:?}, {:.1} ms",
            apk.display(),
            entries.len(),
            elapsed.as_secs_f64() * 1e3
        );
        for e in &first_errors {
            println!("  {e}");
        }
        assert!(errors.is_empty(), "{}: {errors:?}", apk.display());
    }
}
