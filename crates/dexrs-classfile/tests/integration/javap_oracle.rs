//! The javap oracle of `docs/DECOMPILE.md` §3: what `dexrs-classfile` reads
//! from the class files of the SDK's `android.jar` and of the running JDK's
//! `java.base` must agree with `javap -p -s -v` on every declaration
//! (`tests/common/javap.rs` lists what is compared).
//!
//! The default run compares the committed class files under `tests/data`
//! and a sample of about 200 corpus classes chosen to cover every structure
//! the reader decodes; `apk_javap_full_corpus` (ignored, run by
//! `scripts/check.sh --apk`) compares every class of both corpora. Each test
//! skips with a printed reason when javap or a corpus is missing.

// Tests assert on what they read; unwrap and panic are the intended failure mode, and the
// counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::path::PathBuf;
use std::time::Instant;

use common::javap::{self, Summary};
use common::{ClassEntry, Jdk, android_jar, data_classes, java_base, stride};
use dexrs_classfile::{ClassFile, CpEntry, CpValue, JvmAccess};

/// A scratch directory for one test's class files.
fn scratch(test: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-{}", std::process::id()))
}

/// How many javap JVMs run at once.
fn workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get().min(8))
}

fn check(label: &str, s: &Summary) {
    println!("{}", s.report(label));
    assert!(s.clean(), "{}", s.report(label));
}

#[test]
fn committed_classes_agree_with_javap() {
    let jdk = match Jdk::find() {
        Ok(j) => j,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let entries = data_classes();
    let dir = scratch("data");
    let s = javap::run(&jdk, &entries, entries.len(), 1, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    check("tests/data", &s);
    assert_eq!(s.classes, entries.len());
}

/// The oracle's own check: it must report a difference whenever the reader
/// reads something other than what javap printed. Every committed class is
/// compared with the javap output of the next one, and single changes to
/// `Features.class` (a name, flags, constants, an inner class entry, a
/// signature index, a parameter flag, an enclosing method index) are each
/// shown to the reader but not to javap.
#[test]
fn the_oracle_reports_differences() {
    let jdk = match Jdk::find() {
        Ok(j) => j,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let entries = data_classes();
    let n = entries.len();
    let shifted: Vec<Vec<u8>> = (0..n).map(|i| entries[(i + 1) % n].bytes.clone()).collect();
    let s = javap::run_crossed(&jdk, &entries, &shifted, &scratch("crossed"));
    println!("{}", s.report("crossed"));
    assert_eq!(
        s.disagreeing + s.reader_errors.len(),
        n,
        "{}",
        s.report("crossed")
    );
    assert_eq!(s.disagreeing, n);

    let features = entries
        .iter()
        .find(|e| e.name.ends_with("demo/Features.class"))
        .unwrap();
    let anon = entries
        .iter()
        .find(|e| e.name.ends_with("demo/Features$1.class"))
        .unwrap();
    let cf = ClassFile::parse(&features.bytes).unwrap();
    let pool = cf.pool();
    let mut changes: Vec<(String, &ClassEntry, usize, u8)> = Vec::new();
    let utf8 = |text: &str| {
        pool.entries()
            .find_map(|(_, e)| match e {
                CpEntry::Utf8(u) if u.as_bytes() == text.as_bytes() => Some(u.offset().get()),
                _ => None,
            })
            .unwrap()
    };
    changes.push(("field name byte".into(), features, utf8("STRING"), 0x01));
    let int42 = pool
        .entries()
        .find(|(_, e)| matches!(e, CpEntry::Integer(42)))
        .map(|(i, _)| pool.offset(i).unwrap().get())
        .unwrap();
    changes.push(("integer constant".into(), features, int42 + 4, 0x01));
    let neg_zero = pool
        .entries()
        .find(|(_, e)| matches!(e, CpEntry::Double(d) if d.to_bits() == (-0.0f64).to_bits()))
        .map(|(i, _)| pool.offset(i).unwrap().get())
        .unwrap();
    changes.push(("sign of -0.0".into(), features, neg_zero + 1, 0x80));
    changes.push((
        "field flags".into(),
        features,
        cf.fields()[0].offset.get() + 1,
        0x40,
    ));
    let generic = cf
        .methods()
        .iter()
        .find(|m| m.name.as_bytes() == b"generic")
        .unwrap();
    changes.push((
        "method flags".into(),
        features,
        generic.offset.get() + 1,
        0x20,
    ));
    let params = generic.attribute("MethodParameters").unwrap();
    changes.push((
        "parameter flags".into(),
        features,
        params.offset.get() + 6 + 1 + 3,
        0x10,
    ));
    let inner = cf.attribute("InnerClasses").unwrap();
    changes.push((
        "inner class flags".into(),
        features,
        inner.offset.get() + 6 + 2 + 7,
        0x08,
    ));
    let list = cf.fields().iter().find(|f| f.signature.is_some()).unwrap();
    let sig = list.attribute("Signature").unwrap();
    changes.push((
        "signature index".into(),
        features,
        sig.offset.get() + 7,
        0x01,
    ));
    let anon_cf = ClassFile::parse(&anon.bytes).unwrap();
    let em = anon_cf.attribute("EnclosingMethod").unwrap();
    changes.push((
        "enclosing class index".into(),
        anon,
        em.offset.get() + 7,
        0x01,
    ));
    let mut javap_side = Vec::new();
    let mut reader_side = Vec::new();
    for (what, entry, at, mask) in &changes {
        let mut bytes = entry.bytes.clone();
        bytes[*at] ^= mask;
        javap_side.push(ClassEntry {
            corpus: "changed",
            name: what.clone(),
            bytes: entry.bytes.clone(),
        });
        reader_side.push(bytes);
    }
    let s = javap::run_crossed(&jdk, &javap_side, &reader_side, &scratch("changed"));
    println!("{}", s.report("changed"));
    for (what, ..) in &changes {
        let found = s
            .differences
            .iter()
            .any(|d| d.starts_with(&format!("changed:{what}:")))
            || s.reader_errors
                .iter()
                .any(|d| d.starts_with(&format!("changed:{what}:")));
        assert!(
            found,
            "a change of the {what} went unnoticed:\n{}",
            s.report("changed")
        );
    }
    assert_eq!(s.agreed, 0);
}

/// The structures a class exercises, as indices into [`FEATURES`].
fn features(cf: &ClassFile<'_>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut add = |name: &str, yes: bool| {
        if yes {
            out.push(FEATURES.iter().position(|f| *f == name).unwrap());
        }
    };
    add("record", cf.record().is_some());
    add("permitted", cf.permitted_subclasses().is_some());
    add("nest host", cf.nest_host().is_some());
    add("nest members", cf.nest_members().is_some());
    add(
        "enclosing method",
        cf.enclosing_method().is_some_and(|e| e.method.is_some()),
    );
    add(
        "enclosing class",
        cf.enclosing_method().is_some_and(|e| e.method.is_none()),
    );
    add(
        "inner classes",
        cf.inner_classes().is_some_and(|v| v.len() > 2),
    );
    add("class signature", cf.signature().is_some());
    add("class visible", cf.visible_annotations().is_some());
    add("class invisible", cf.invisible_annotations().is_some());
    add("module", cf.access().contains(JvmAccess::MODULE));
    add(
        "interface",
        cf.access().contains(JvmAccess::INTERFACE) && !cf.interfaces().is_empty(),
    );
    for f in cf.fields() {
        add("field signature", f.signature.is_some());
        add("field visible", f.visible_annotations.is_some());
        add("field invisible", f.invisible_annotations.is_some());
        match f.constant_value.map(|c| c.value) {
            Some(CpValue::Integer(_)) => add("const int", true),
            Some(CpValue::Long(_)) => add("const long", true),
            Some(CpValue::Float(_)) => add("const float", true),
            Some(CpValue::Double(_)) => add("const double", true),
            Some(CpValue::String(_)) => add("const string", true),
            _ => {}
        }
    }
    for m in cf.methods() {
        add("method signature", m.signature.is_some());
        add("exceptions", m.exceptions.is_some());
        add("parameters", m.parameters.is_some());
        add("default", m.annotation_default.is_some());
        add("method visible", m.visible_annotations.is_some());
        add("method invisible", m.invisible_annotations.is_some());
        add("param visible", m.visible_parameter_annotations.is_some());
        add(
            "param invisible",
            m.invisible_parameter_annotations.is_some(),
        );
    }
    for (_, e) in cf.pool().entries() {
        match e {
            CpEntry::MethodHandle { .. } => add("method handle", true),
            CpEntry::MethodType { .. } => add("method type", true),
            CpEntry::Dynamic { .. } => add("dynamic", true),
            CpEntry::InvokeDynamic { .. } => add("invokedynamic", true),
            CpEntry::InterfaceMethodref { .. } => add("interface methodref", true),
            CpEntry::Utf8(s) => add("non-ascii", s.as_bytes().iter().any(|&b| b >= 0x80)),
            _ => {}
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

const FEATURES: &[&str] = &[
    "record",
    "permitted",
    "nest host",
    "nest members",
    "enclosing method",
    "enclosing class",
    "inner classes",
    "class signature",
    "class visible",
    "class invisible",
    "module",
    "interface",
    "field signature",
    "field visible",
    "field invisible",
    "const int",
    "const long",
    "const float",
    "const double",
    "const string",
    "method signature",
    "exceptions",
    "parameters",
    "default",
    "method visible",
    "method invisible",
    "param visible",
    "param invisible",
    "method handle",
    "method type",
    "dynamic",
    "invokedynamic",
    "interface methodref",
    "non-ascii",
];

/// About `n` classes of `entries`: the first two that show each feature,
/// then every k-th class up to `n`. Returns the sample and the features no
/// class of the corpus shows.
fn sample(entries: &[ClassEntry], n: usize) -> (Vec<ClassEntry>, Vec<&'static str>) {
    let mut picked = vec![false; entries.len()];
    let mut covered = vec![0usize; FEATURES.len()];
    for (i, e) in entries.iter().enumerate() {
        let Ok(cf) = ClassFile::parse(&e.bytes) else {
            // A class the reader rejects is always compared.
            picked[i] = true;
            continue;
        };
        let f = features(&cf);
        if f.iter().any(|&k| covered[k] < 2) {
            picked[i] = true;
            for k in f {
                covered[k] += 1;
            }
        }
    }
    let mut out: Vec<ClassEntry> = entries
        .iter()
        .zip(&picked)
        .filter(|(_, p)| **p)
        .map(|(e, _)| e.clone())
        .collect();
    let rest: Vec<ClassEntry> = entries
        .iter()
        .zip(&picked)
        .filter(|(_, p)| !**p)
        .map(|(e, _)| e.clone())
        .collect();
    let fill = n.saturating_sub(out.len());
    out.extend(stride(&rest, fill));
    let missing = FEATURES
        .iter()
        .zip(&covered)
        .filter(|(_, c)| **c == 0)
        .map(|(f, _)| *f)
        .collect();
    (out, missing)
}

/// Both corpora, or why they cannot be read.
fn corpora(jdk: &Jdk) -> Result<Vec<(&'static str, Vec<ClassEntry>)>, String> {
    let started = Instant::now();
    let android = android_jar()?;
    let base = java_base(jdk)?;
    println!(
        "read {} classes of android.jar and {} of java.base ({}) in {:.1}s",
        android.len(),
        base.len(),
        jdk.java_base_jmod().display(),
        started.elapsed().as_secs_f64()
    );
    Ok(vec![("android.jar", android), ("java.base", base)])
}

#[test]
fn javap_sample_agrees() {
    let jdk = match Jdk::find() {
        Ok(j) => j,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let corpora = match corpora(&jdk) {
        Ok(c) => c,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let dir = scratch("sample");
    for (label, entries) in corpora {
        let (picked, missing) = sample(&entries, 100);
        println!(
            "{label}: sampled {} of {} classes; features absent from the corpus: {missing:?}",
            picked.len(),
            entries.len()
        );
        let s = javap::run(&jdk, &picked, 60, workers(), &dir);
        check(label, &s);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "every class of android.jar and java.base; run by scripts/check.sh --apk"]
fn apk_javap_full_corpus() {
    let jdk = match Jdk::find() {
        Ok(j) => j,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let corpora = match corpora(&jdk) {
        Ok(c) => c,
        Err(why) => {
            println!("skipped: {why}");
            return;
        }
    };
    let dir = scratch("full");
    let mut failed = Vec::new();
    for (label, entries) in corpora {
        let started = Instant::now();
        let s = javap::run(&jdk, &entries, 250, workers(), &dir);
        println!(
            "{label}: {:.1}s wall with {} javap workers",
            started.elapsed().as_secs_f64(),
            workers()
        );
        println!("{}", s.report(label));
        if !s.clean() {
            failed.push(s.report(label));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The javap rendering helpers' own test (`common/javap.rs`), run here once instead of in
/// every binary that includes them.
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]
mod common_javap {
    use super::common::javap::*;
    use dexrs_classfile::JvmAccess;

    #[test]
    fn helpers_render_as_javap_does() {
        assert_eq!(java_string(&[0x61, 0xD800, 0x62], false), "a?b");
        assert_eq!(
            java_string(
                &"\t\"'\\\u{0}\u{7f}é".encode_utf16().collect::<Vec<_>>(),
                true
            ),
            "\\t\\\"\\'\\\\\\u0000\\u007fé"
        );
        assert_eq!(unquote("\"a-b\\\"c\""), "a-b\"c");
        assert_eq!(unquote("java/lang/Object"), "java/lang/Object");
        assert_eq!(
            strip_generics("class A<T extends B<C>> implements D<T>, E"),
            "class A implements D, E"
        );
        assert_eq!(
            squeeze("#15                         // Demo"),
            "#15 // Demo"
        );
        assert_eq!(inner_modifiers(JvmAccess(0x0609)), "public static ");
    }
}
