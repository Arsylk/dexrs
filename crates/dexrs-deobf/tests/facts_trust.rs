//! The strict facts (`trust-statics=false`, `docs/DEOBF.md` §4.1's fifth assumption off) on
//! every deobf fixture equal the facts of plugin run P3 (commit d7ddcca), recorded as text
//! under `tests/data/facts/p3/` before run P4 changed the scan, apart from what §8.1's
//! resolution and the sound narrowings of §4.3 and §4.4 add (listed per file in
//! [`ALLOWED`]).
//!
//! `DEXRS_P3_GOLDEN_WRITE=1` rewrites the recorded files from the facts the current build
//! computes with the options it was recorded under (only meaningful at the P3 commit).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stderr,
    missing_docs
)]

use std::fmt::Write as _;
use std::path::Path;

use dexrs_deobf::EvalFacts;
use dexrs_model::{MethodId, Program};

#[path = "data/facts/harness.rs"]
mod harness;
use harness::*;

/// The fixture sets and their variants.
const SETS: [&str; 6] = [
    "crypto",
    "opaque",
    "overhaul",
    "scratch",
    "seedpool",
    "stringfog",
];
const VARIANTS: [&str; 3] = ["", ".release", ".r8"];

/// Lines of a dump that may differ from P3's: (file, line prefix). No deobf fixture uses
/// reflection or `Unsafe` that §8.1 or the narrowings resolve. Since plugin run P5 the facts
/// compute `during(D)` for a class with a singleton candidate (§10.6: a read through the
/// frozen object obeys §4.6 rule 2), where P3 left the class's initialisation possibly
/// running every method: the class lines of those classes.
const ALLOWED: &[(&str, &str)] = &[
    ("deobf-opaque.dex", "class Lop/Leaky;"),
    ("deobf-opaque.dex", "class Lop/Sbox;"),
    ("deobf-opaque.release.dex", "class Lop/Leaky;"),
    ("deobf-opaque.release.dex", "class Lop/Sbox;"),
    ("deobf-opaque.r8.dex", "class Lop/Leaky;"),
    ("deobf-opaque.r8.dex", "class Lop/Sbox;"),
    ("deobf-scratch.dex", "class Lobf/Api;"),
    ("deobf-scratch.release.dex", "class Lobf/Api;"),
    ("deobf-scratch.r8.dex", "class Lobf/Api;"),
    (
        "deobf-stringfog.dex",
        "class Lcom/yausername/youtubedl_android/StringFog;",
    ),
    (
        "deobf-stringfog.release.dex",
        "class Lcom/yausername/youtubedl_android/StringFog;",
    ),
    (
        "deobf-stringfog.r8.dex",
        "class Lcom/yausername/youtubedl_android/StringFog;",
    ),
];

fn method_name(p: &Program<'_>, m: MethodId) -> String {
    p.symbols().method_descriptor(m)
}

/// A text form of every fact and report entry of `f`, in a fixed order, naming fields and
/// methods by descriptor.
pub fn dump(p: &Program<'_>, f: &EvalFacts) -> String {
    let s = p.symbols();
    let mut out = String::new();
    let mut statics: Vec<String> = f
        .statics()
        .map(|(fid, st)| {
            format!(
                "static {} = {:?} (class {})\n",
                s.field_descriptor(fid),
                st.value,
                s.type_desc(st.class)
            )
        })
        .collect();
    statics.sort();
    out.extend(statics);
    let mut inst: Vec<String> = f
        .instance_strings()
        .map(|(fid, t)| {
            format!(
                "instance {} = {:?}\n",
                s.field_descriptor(fid),
                String::from_utf16_lossy(t)
            )
        })
        .collect();
    inst.sort();
    out.extend(inst);
    let mut classes: Vec<String> = f
        .classes()
        .map(|(t, c)| {
            let mut during: Vec<String> = c.during.iter().map(|m| method_name(p, *m)).collect();
            during.sort();
            format!(
                "class {} init_pure={} everything={} clinit={} during=[{}]\n",
                s.type_desc(t),
                c.init_pure,
                c.during_everything,
                c.clinit.map(|m| method_name(p, m)).unwrap_or_default(),
                during.join(", ")
            )
        })
        .collect();
    classes.sort();
    out.extend(classes);
    for (m, r) in f.unscanned() {
        let _ = writeln!(out, "unscanned {} {}", method_name(p, m), r.name());
    }
    let _ = writeln!(
        out,
        "disabled fields={} classes={}",
        f.disabled_fields(),
        f.disabled_classes()
    );
    let mut writes: Vec<String> = f
        .unresolved_writes()
        .iter()
        .map(|w| {
            format!(
                "unresolved-write {} @{} fields={}\n",
                method_name(p, w.method),
                w.at.0,
                w.fields
            )
        })
        .collect();
    writes.sort();
    out.extend(writes);
    let mut en: Vec<String> = f
        .enlargements()
        .iter()
        .map(|e| {
            format!(
                "enlargement {} by {} @{} {} added={}\n",
                s.type_desc(e.class),
                method_name(p, e.method),
                e.at.0,
                e.cause.name(),
                e.added
            )
        })
        .collect();
    en.sort();
    out.extend(en);
    let mut co: Vec<String> = f
        .clinit_order_refusals()
        .iter()
        .map(|r| {
            format!(
                "clinit-order {} {} {} {}\n",
                s.type_desc(r.class),
                r.field.map(|x| s.field_descriptor(x)).unwrap_or_default(),
                r.site
                    .map(|(m, at)| format!("{}@{}", method_name(p, m), at.0))
                    .unwrap_or_default(),
                r.detail
            )
        })
        .collect();
    co.sort();
    out.extend(co);
    for m in f.loader_methods() {
        let _ = writeln!(out, "loader {}", method_name(p, m));
    }
    let _ = writeln!(
        out,
        "framework-init {} exhausted {}",
        f.framework_init_decisions(),
        f.exhausted()
    );
    out
}

fn golden_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/facts/p3")
}

/// The options P3's facts were recorded under, and those the strict facts run with now.
fn strict_options() -> Vec<&'static str> {
    if std::env::var_os("DEXRS_P3_GOLDEN_WRITE").is_some() {
        Vec::new()
    } else {
        vec!["string-decrypt.trust-statics=false"]
    }
}

#[test]
fn strict_facts_equal_p3s_on_every_deobf_fixture() {
    let write = std::env::var_os("DEXRS_P3_GOLDEN_WRITE").is_some();
    let opts = strict_options();
    let mut failures = Vec::new();
    for set in SETS {
        for v in VARIANTS {
            let name = format!("deobf-{set}{v}.dex");
            let got = with_program(&fixture(&name), |p| dump(p, &facts_with(p, &opts, 2)));
            let path = golden_dir().join(format!("{name}.txt"));
            if write {
                std::fs::create_dir_all(golden_dir()).unwrap();
                std::fs::write(&path, &got).unwrap();
                continue;
            }
            let want = std::fs::read_to_string(&path).expect("recorded P3 facts");
            let allowed = |line: &str| {
                ALLOWED
                    .iter()
                    .any(|(f, prefix)| *f == name && line.starts_with(prefix))
            };
            let w: Vec<&str> = want.lines().filter(|l| !allowed(l)).collect();
            let g: Vec<&str> = got.lines().filter(|l| !allowed(l)).collect();
            if w != g {
                let missing: Vec<&&str> = w.iter().filter(|l| !g.contains(l)).collect();
                let extra: Vec<&&str> = g.iter().filter(|l| !w.contains(l)).collect();
                failures.push(format!(
                    "{name}: P3 lines missing {missing:#?}, new lines {extra:#?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
