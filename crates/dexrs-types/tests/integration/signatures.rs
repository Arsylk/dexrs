//! Every generic signature of the Java and Kotlin fixtures parses (`docs/TYPES.md` §6):
//! the `Signature` of every class, method and field through the declarations view, and
//! the signature of every debug-info local. Each prints back as its own text. The unit
//! resolution of `UnitSignatures` (with the alignment rule of `docs/DECOMPILE.md` §5)
//! is run over every class and the signatures it ignores are listed with their reasons:
//! a Java fixture ignores none, and the Kotlin fixtures ignore only the signatures
//! kotlinc writes with another erasure than the descriptor's (the inlined `observable`
//! and `vetoable` delegates' `afterChange(KProperty<*>, Integer, Integer)` over
//! `(KProperty, Object, Object)V`), as the rule requires.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::print_stderr,
    clippy::explicit_iter_loop,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::cast_precision_loss,
    clippy::expect_used,
    reason = "tests fail by panicking on the inputs they chose, print what they measured and name hand-built values briefly"
)]

use super::common;

use dexrs_model::Program;
use dexrs_types::signature::{parse_class, parse_field, parse_method};
use dexrs_types::{DeclaredTypes, IgnoreReason, SignedMember, UnitSignatures};

#[derive(Default)]
struct Seen {
    classes: u64,
    methods: u64,
    fields: u64,
    locals: u64,
    failures: Vec<String>,
}

fn check<T: std::fmt::Display, E: std::fmt::Display>(
    seen: &mut Seen,
    what: &str,
    text: &str,
    r: Result<T, E>,
) {
    match r {
        Ok(sig) => {
            if sig.to_string() != text {
                seen.failures
                    .push(format!("{what}: {text} printed back as {sig}"));
            }
        }
        Err(e) => seen.failures.push(format!("{what}: {text}: {e}")),
    }
}

fn declarations(program: &Program<'_>, seen: &mut Seen) {
    let s = program.symbols();
    for class in program.classes() {
        if let Some(sig) = program.class_decl(class.ty).and_then(|d| d.signature) {
            seen.classes += 1;
            check(seen, s.type_desc(class.ty), &sig, parse_class(&sig));
        }
        for m in class.methods.iter() {
            if let Some(sig) = program.method_decl(m.id).and_then(|d| d.signature) {
                seen.methods += 1;
                check(seen, &s.method_descriptor(m.id), &sig, parse_method(&sig));
            }
        }
        for f in class.fields.iter() {
            if let Some(sig) = program.field_decl(f.id).and_then(|d| d.signature) {
                seen.fields += 1;
                check(seen, &s.field_descriptor(f.id), &sig, parse_field(&sig));
            }
        }
    }
}

#[test]
fn every_fixture_signature_parses_and_resolves() {
    let set = common::android_set();
    let mut total = Seen::default();
    let mut ignored = Vec::new();
    for f in dexrs_testkit::fixtures() {
        if !(f.name.starts_with("java-") || f.name.starts_with("kotlin-")) {
            continue;
        }
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        let mut seen = Seen::default();
        declarations(&program, &mut seen);
        let s = program.symbols();
        for class in program.classes() {
            let mut failed = 0;
            let irs = common::lift_class(&program, class, &mut failed);
            for ir in &irs {
                for local in &ir.meta.locals {
                    if let Some(sig) = local.signature.and_then(|t| s.get_string(t)) {
                        seen.locals += 1;
                        let what = format!("{} local", common::method_name(&program, ir));
                        check(&mut seen, &what, sig, parse_field(sig));
                    }
                }
            }
            let sigs = UnitSignatures::of_irs(&program, irs.iter());
            let describe = |g: &dexrs_types::IgnoredSignature| {
                let member = match g.member {
                    SignedMember::Method(m) => s.method_descriptor(m),
                    SignedMember::Field(x) => s.field_descriptor(x),
                    SignedMember::Class(t) => s.type_desc(t).to_owned(),
                    SignedMember::Local { method, local } => {
                        format!("{} local {local}", s.method_descriptor(method))
                    }
                };
                let kind_ok = f.name.starts_with("kotlin-")
                    && matches!(g.reason, IgnoreReason::Erasure { .. });
                (format!("{}: {member}: {:?}", f.name, g.reason), kind_ok)
            };
            for g in sigs.ignored() {
                ignored.push(describe(g));
            }
            for ir in &irs {
                let decl = DeclaredTypes::of_method(ir, &program, &sigs);
                for g in &decl.ignored {
                    ignored.push(describe(g));
                }
            }
        }
        println!(
            "{:<28} classes {:>4} methods {:>4} fields {:>4} locals {:>4} failures {}",
            f.name,
            seen.classes,
            seen.methods,
            seen.fields,
            seen.locals,
            seen.failures.len()
        );
        total.classes += seen.classes;
        total.methods += seen.methods;
        total.fields += seen.fields;
        total.locals += seen.locals;
        total.failures.extend(seen.failures);
    }
    println!(
        "TOTAL: {} class, {} method, {} field and {} local signatures; {} failures; {} ignored by the unit resolution",
        total.classes,
        total.methods,
        total.fields,
        total.locals,
        total.failures.len(),
        ignored.len()
    );
    for (i, _) in &ignored {
        println!("  ignored {i}");
    }
    assert!(total.failures.is_empty(), "{}", total.failures.join("\n"));
    assert!(total.classes + total.methods + total.fields + total.locals > 500);
    let unexpected: Vec<&String> = ignored
        .iter()
        .filter(|(_, ok)| !ok)
        .map(|(i, _)| i)
        .collect();
    assert!(
        unexpected.is_empty(),
        "unexpected ignored signatures: {unexpected:#?}"
    );
}
