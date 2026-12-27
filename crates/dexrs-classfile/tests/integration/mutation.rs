//! Robustness on real class files, as `docs/TESTING.md` §4 asks: for every
//! committed class file under `tests/data`, and for a sample of
//! `android.jar`, `java.base` and `ct.sym` when they are installed, 1000
//! single-bit flips, 100 truncations, and flips aimed inside every
//! attribute the reader decodes. Every outcome is `Ok` or `Err`; a result
//! is walked in full (every pool entry decoded, every string decoded three
//! ways, every annotation formatted and compared), and no mutation panics.
//!
//! Each input runs on its own thread with a 256 KiB stack, an eighth of a
//! default test thread, so a reader whose stack grows with its input fails
//! here first; a panic names the input and the mutation.

// Tests assert on inputs they read themselves; unwrap and panic are the intended failure mode,
// and the counts are printed on purpose so `--nocapture` shows them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::print_stderr
)]

use super::common;

use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

use common::{ClassEntry, Jdk, android_jar, ct_sym, data_classes, java_base, stride};
use dexrs_classfile::{CfAnnotation, CfAttribute, ClassFile, CpEntry, CpUtf8, same_annotations};
use dexrs_testkit::{Mutation, XorShift64, mutation_plan};

const BIT_FLIPS: usize = 1000;
const TRUNCATIONS: usize = 100;
/// Flips aimed inside each decoded attribute, and at most in all.
const ATTRIBUTE_FLIPS: usize = 30;
const MAX_ATTRIBUTE_FLIPS: usize = 600;
const STACK: usize = 256 << 10;
/// Attributes whose content the reader decodes.
const DECODED: &[&str] = &[
    "ConstantValue",
    "Signature",
    "Exceptions",
    "MethodParameters",
    "AnnotationDefault",
    "RuntimeVisibleAnnotations",
    "RuntimeInvisibleAnnotations",
    "RuntimeVisibleParameterAnnotations",
    "RuntimeInvisibleParameterAnnotations",
    "InnerClasses",
    "EnclosingMethod",
    "NestHost",
    "NestMembers",
    "Record",
    "PermittedSubclasses",
];

/// Decodes a string every way the API offers.
fn strings(u: CpUtf8<'_>, out: &mut String) {
    let _ = u.to_str();
    let _ = u.validate();
    let _ = u.utf16().count();
    out.push_str(&u.to_string_lossy());
}

fn annotations(list: Option<&[CfAnnotation<'_>]>, out: &mut String) {
    let list = list.unwrap_or_default();
    for a in list {
        let _ = write!(out, "{a:?}");
        assert_eq!(a, &a.clone());
    }
    let copy = list.to_vec();
    assert!(same_annotations(list, &copy));
    if let [a, b, ..] = list {
        let (ab, ba) = (a == b, b == a);
        assert_eq!(ab, ba);
    }
}

/// Equality of members: reflexive on a copy, symmetric on neighbours.
fn members<T: PartialEq + Clone + std::fmt::Debug>(list: &[T]) {
    for m in list {
        assert_eq!(m, &m.clone());
    }
    for pair in list.windows(2) {
        if let [a, b] = pair {
            let (ab, ba) = (a == b, b == a);
            assert_eq!(ab, ba);
        }
    }
}

/// Walks everything a parsed class offers.
fn exercise(bytes: &[u8]) -> bool {
    let Ok(cf) = ClassFile::parse(bytes) else {
        return false;
    };
    let mut out = String::new();
    let pool = cf.pool();
    for (i, e) in pool.entries() {
        assert_eq!(pool.tag(i), Some(e.tag()));
        match e {
            CpEntry::Utf8(u) => strings(u, &mut out),
            CpEntry::Class { name } => {
                let _ = pool.class(i).map(|c| c.to_string());
                let _ = pool.utf8(name);
            }
            CpEntry::NameAndType { .. } => {
                let _ = pool.name_and_type(i);
            }
            _ => {
                let _ = pool.value(i);
            }
        }
    }
    strings(cf.name(), &mut out);
    let _ = cf.own_inner_class();
    let _ = cf.member_classes().count();
    annotations(cf.visible_annotations(), &mut out);
    annotations(cf.invisible_annotations(), &mut out);
    for f in cf.fields() {
        strings(f.name, &mut out);
        strings(f.descriptor, &mut out);
        let _ = write!(out, "{f:?}");
    }
    for m in cf.methods() {
        strings(m.name, &mut out);
        let _ = write!(out, "{m:?}");
        annotations(m.visible_annotations.as_deref(), &mut out);
        for p in m.visible_parameter_annotations.iter().flatten() {
            annotations(Some(p), &mut out);
        }
    }
    for c in cf.record().unwrap_or_default() {
        let _ = write!(out, "{c:?}");
    }
    members(cf.fields());
    members(cf.methods());
    members(cf.record().unwrap_or_default());
    members(cf.attributes());
    let _ = write!(
        out,
        "{:?} {:?} {:?} {:?} {:?}",
        cf.inner_classes(),
        cf.enclosing_method(),
        cf.nest_host(),
        cf.nest_members(),
        cf.permitted_subclasses()
    );
    !out.is_empty()
}

/// Flips aimed inside every decoded attribute of `bytes`, seeded from its
/// length.
fn attribute_flips(bytes: &[u8]) -> Vec<Mutation> {
    let Ok(cf) = ClassFile::parse(bytes) else {
        return Vec::new();
    };
    let mut ranges = Vec::new();
    let mut add = |attrs: &[CfAttribute<'_>]| {
        for a in attrs {
            if DECODED.iter().any(|n| a.name.as_bytes() == n.as_bytes()) && !a.data.is_empty() {
                ranges.push((a.offset.get() + 6, a.data.len()));
            }
        }
    };
    add(cf.attributes());
    for f in cf.fields() {
        add(&f.attributes);
    }
    for m in cf.methods() {
        add(&m.attributes);
    }
    let mut rng = XorShift64::new(bytes.len() as u64 ^ 0xA5A5);
    let mut out = Vec::new();
    for (start, len) in ranges {
        for _ in 0..ATTRIBUTE_FLIPS {
            out.push(Mutation::BitFlip {
                byte: start + rng.below(len),
                bit: (rng.next_u32() % 8) as u8,
            });
        }
    }
    stride(&out, MAX_ATTRIBUTE_FLIPS)
}

/// Runs every mutation of `entry` on a small stack; returns how many parsed
/// and how many were rejected, or the mutation that panicked.
fn mutate(entry: &ClassEntry) -> Result<(usize, usize), String> {
    let bytes = entry.bytes.clone();
    let name = format!("{}:{}", entry.corpus, entry.name);
    std::thread::Builder::new()
        .name(name.clone())
        .stack_size(STACK)
        .spawn(move || {
            assert!(exercise(&bytes), "{name}: the original does not parse");
            let mut plan = mutation_plan(bytes.len(), BIT_FLIPS, TRUNCATIONS);
            plan.extend(attribute_flips(&bytes));
            let (mut ok, mut err) = (0, 0);
            for m in &plan {
                let mutated = m.apply(&bytes);
                match catch_unwind(AssertUnwindSafe(|| exercise(&mutated))) {
                    Ok(true) => ok += 1,
                    Ok(false) => err += 1,
                    Err(_) => return Err(format!("{name}: {m} panicked")),
                }
            }
            Ok((ok, err))
        })
        .unwrap()
        .join()
        .unwrap_or_else(|_| Err(format!("{}: the thread died", entry.name)))
}

fn run(label: &str, entries: &[ClassEntry]) {
    let started = Instant::now();
    let (mut ok, mut err) = (0, 0);
    let mut failures = Vec::new();
    for e in entries {
        match mutate(e) {
            Ok((o, r)) => {
                ok += o;
                err += r;
            }
            Err(why) => failures.push(why),
        }
    }
    println!(
        "{label}: {} files, {} mutations: {ok} parsed, {err} rejected, {} panics, {:.1}s",
        entries.len(),
        ok + err + failures.len(),
        failures.len(),
        started.elapsed().as_secs_f64()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn committed_class_mutations_never_panic() {
    run("tests/data", &data_classes());
}

#[test]
fn corpus_class_mutations_never_panic() {
    let jdk = match Jdk::find() {
        Ok(j) => j,
        Err(why) => {
            println!("skipped the JDK corpora: {why}");
            if let Ok(android) = android_jar() {
                run("android.jar", &stride(&android, 10));
            }
            return;
        }
    };
    for (label, entries) in [
        ("android.jar", android_jar()),
        ("java.base", java_base(&jdk)),
        ("ct.sym", ct_sym(&jdk)),
    ] {
        match entries {
            Ok(entries) => run(label, &stride(&entries, 10)),
            Err(why) => println!("skipped {label}: {why}"),
        }
    }
}
