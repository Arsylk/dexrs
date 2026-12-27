//! The declarations view against baksmali's references: for every Java
//! fixture (d8 debug, d8 release and R8 builds), every `InnerClass`,
//! `EnclosingClass`, `EnclosingMethod`, `MemberClasses`, `Signature`,
//! `Throws` and `MethodParameters` annotation and every static value that
//! baksmali prints must be what `class_decl`, `method_decl` and
//! `field_decl` answer, and a class, method or field without one must have
//! none.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::needless_pass_by_value,
    reason = "tests fail by panicking on the inputs they chose and report what they compared"
)]

use super::common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use common::smali::{self, SmaliAnnotation, SmaliClass, SmaliMember, SmaliValue};
use dexrs_model::{Enclosing, Program, ProgramValue, TypeId};
use dexrs_testkit::require_fixtures;

const INNER_CLASS: &str = "Ldalvik/annotation/InnerClass;";
const ENCLOSING_CLASS: &str = "Ldalvik/annotation/EnclosingClass;";
const ENCLOSING_METHOD: &str = "Ldalvik/annotation/EnclosingMethod;";
const MEMBER_CLASSES: &str = "Ldalvik/annotation/MemberClasses;";
const SIGNATURE: &str = "Ldalvik/annotation/Signature;";
const THROWS: &str = "Ldalvik/annotation/Throws;";
const METHOD_PARAMETERS: &str = "Ldalvik/annotation/MethodParameters;";
const ANNOTATION_DEFAULT: &str = "Ldalvik/annotation/AnnotationDefault;";

/// What was compared and what differed.
#[derive(Default)]
struct Tally {
    counts: BTreeMap<&'static str, usize>,
    failures: Vec<String>,
}

impl Tally {
    fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    fn check<T: PartialEq + std::fmt::Debug>(&mut self, at: &str, what: &str, want: T, got: T) {
        if want != got && self.failures.len() < 40 {
            self.failures
                .push(format!("{at}: {what}: baksmali {want:?}, model {got:?}"));
        }
    }
}

/// The text of a `Signature` annotation, its parts joined.
fn signature(a: Option<&SmaliAnnotation>) -> Option<String> {
    let parts = a?.elements.get("value")?.items();
    Some(
        parts
            .iter()
            .map(|p| String::from_utf16(&smali::unescape(smali::unquote(p).unwrap())).unwrap())
            .collect(),
    )
}

fn type_names(p: &Program<'_>, types: &[TypeId]) -> Vec<String> {
    types
        .iter()
        .map(|&t| p.symbols().type_desc(t).to_owned())
        .collect()
}

/// Whether an annotation element as baksmali prints it is `v`: literals as
/// static values compare, arrays item by item, nested annotations by type
/// and element names.
fn matches_element(p: &Program<'_>, want: &SmaliValue, v: &ProgramValue) -> bool {
    let s = p.symbols();
    match (want, v) {
        (SmaliValue::One(literal), v) => smali::matches_value(p, literal, v),
        (SmaliValue::Array(items), ProgramValue::Array(values)) => {
            items.len() == values.len()
                && items.iter().zip(values.iter()).all(|(item, v)| match v {
                    ProgramValue::Annotation(a) => {
                        item.strip_prefix(".subannotation ") == Some(s.type_desc(a.ty))
                    }
                    v => smali::matches_value(p, item, v),
                })
        }
        (SmaliValue::Sub(sub), ProgramValue::Annotation(a)) => {
            sub.ty == s.type_desc(a.ty)
                && sub.elements.len() == a.elements.len()
                && a.elements.iter().all(|(name, v)| {
                    sub.elements
                        .get(s.string(*name))
                        .is_some_and(|want| matches_element(p, want, v))
                })
        }
        _ => false,
    }
}

/// Whether `v` is the value a field holds before it is assigned.
fn is_default(v: &ProgramValue) -> bool {
    match v {
        ProgramValue::Null | ProgramValue::Boolean(false) => true,
        ProgramValue::Byte(x) => *x == 0,
        ProgramValue::Short(x) => *x == 0,
        ProgramValue::Char(x) => *x == 0,
        ProgramValue::Int(x) => *x == 0,
        ProgramValue::Long(x) => *x == 0,
        ProgramValue::Float(x) => x.to_bits() == 0,
        ProgramValue::Double(x) => x.to_bits() == 0,
        _ => false,
    }
}

fn compare_class(p: &Program<'_>, c: &SmaliClass, tally: &mut Tally, at: &str) {
    let s = p.symbols();
    let Some(ty) = s.lookup_type(&c.descriptor) else {
        tally
            .failures
            .push(format!("{at}: {} is not interned", c.descriptor));
        return;
    };
    let decl = p.class_decl(ty).unwrap();
    tally.count("classes");
    match c.annotation(INNER_CLASS) {
        Some(a) => {
            tally.count("InnerClass");
            tally.check(at, "nested", true, decl.nested);
            let flags = smali::integer(a.elements["accessFlags"].one()).unwrap();
            tally.check(at, "inner access", flags, i128::from(decl.access.0));
            let name = match a.elements["name"].one() {
                "null" => None,
                quoted => Some(
                    String::from_utf16(&smali::unescape(smali::unquote(quoted).unwrap())).unwrap(),
                ),
            };
            tally.check(
                at,
                "simple name",
                name.as_deref(),
                decl.simple_name.as_deref(),
            );
        }
        None => tally.check(at, "nested", false, decl.nested),
    }
    let enclosing = match (
        c.annotation(ENCLOSING_CLASS),
        c.annotation(ENCLOSING_METHOD),
    ) {
        (Some(a), _) => {
            tally.count("EnclosingClass");
            Some(a.elements["value"].one().to_owned())
        }
        (None, Some(a)) => {
            tally.count("EnclosingMethod");
            Some(a.elements["value"].one().to_owned())
        }
        (None, None) => None,
    };
    let got = match decl.enclosing {
        Enclosing::None => None,
        Enclosing::Class(t) => Some(s.type_desc(t).to_owned()),
        Enclosing::Method(m) => Some(s.method_descriptor(m)),
    };
    tally.check(at, "enclosing", enclosing, got);
    let members = c
        .annotation(MEMBER_CLASSES)
        .map(|a| a.elements["value"].items().to_vec())
        .unwrap_or_default();
    if !members.is_empty() {
        tally.count("MemberClasses");
    }
    tally.check(
        at,
        "member classes",
        members,
        type_names(p, &decl.member_classes),
    );
    let sig = signature(c.annotation(SIGNATURE));
    if sig.is_some() {
        tally.count("class Signature");
    }
    tally.check(
        at,
        "class signature",
        sig.as_deref(),
        decl.signature.as_deref(),
    );
    for m in &c.methods {
        compare_method(p, c, m, tally, at);
    }
    // The defaults of an annotation type: one element per method that has one.
    let defaults = match c
        .annotation(ANNOTATION_DEFAULT)
        .map(|a| &a.elements["value"])
    {
        Some(SmaliValue::Sub(sub)) => sub.elements.clone(),
        _ => BTreeMap::new(),
    };
    for m in &c.methods {
        let Some((name, _)) = m.spec.split_once('(') else {
            continue;
        };
        let id = p
            .symbols()
            .lookup_method_desc(&format!("{}->{}", c.descriptor, m.spec))
            .unwrap();
        let got = p.method_decl(id).unwrap().annotation_default;
        let at = format!("{at} {}", m.spec);
        match (defaults.get(name), &got) {
            (None, None) => {}
            (Some(want), Some(v)) => {
                tally.count("AnnotationDefault elements");
                if !matches_element(p, want, v) {
                    tally.check(
                        &at,
                        "annotation default",
                        format!("{want:?}"),
                        format!("{v:?}"),
                    );
                }
            }
            (want, got) => tally.check(
                &at,
                "annotation default",
                format!("{want:?}"),
                format!("{got:?}"),
            ),
        }
    }
    for f in &c.fields {
        compare_field(p, c, f, tally, at);
    }
}

fn compare_method(p: &Program<'_>, c: &SmaliClass, m: &SmaliMember, tally: &mut Tally, at: &str) {
    let desc = format!("{}->{}", c.descriptor, m.spec);
    let at = format!("{at} {desc}");
    let Some(id) = p.symbols().lookup_method_desc(&desc) else {
        tally.failures.push(format!("{at}: not interned"));
        return;
    };
    let Some(decl) = p.method_decl(id) else {
        tally.failures.push(format!("{at}: no declaration"));
        return;
    };
    tally.count("methods");
    let sig = signature(m.annotation(SIGNATURE));
    if sig.is_some() {
        tally.count("method Signature");
    }
    tally.check(&at, "signature", sig.as_deref(), decl.signature.as_deref());
    let throws = m
        .annotation(THROWS)
        .map(|a| a.elements["value"].items().to_vec())
        .unwrap_or_default();
    if !throws.is_empty() {
        tally.count("Throws");
    }
    tally.check(&at, "throws", throws, type_names(p, &decl.throws));
    let params = m.annotation(METHOD_PARAMETERS).map(|a| {
        let names = a.elements["names"].items();
        let flags = a.elements["accessFlags"].items();
        names
            .iter()
            .zip(flags)
            .map(|(n, f)| {
                let name = match n.as_str() {
                    "null" => None,
                    q => Some(
                        String::from_utf16(&smali::unescape(smali::unquote(q).unwrap())).unwrap(),
                    ),
                };
                (name, smali::integer(f).unwrap() as u32)
            })
            .collect::<Vec<_>>()
    });
    if params.is_some() {
        tally.count("MethodParameters");
    }
    let got = decl.parameters.as_ref().map(|ps| {
        ps.iter()
            .map(|p| (p.name.as_deref().map(str::to_owned), p.access.0))
            .collect::<Vec<_>>()
    });
    tally.check(&at, "parameters", params, got);
}

fn compare_field(p: &Program<'_>, c: &SmaliClass, f: &SmaliMember, tally: &mut Tally, at: &str) {
    let desc = format!("{}->{}", c.descriptor, f.spec);
    let at = format!("{at} {desc}");
    let Some(id) = p.symbols().lookup_field_desc(&desc) else {
        tally.failures.push(format!("{at}: not interned"));
        return;
    };
    let Some(decl) = p.field_decl(id) else {
        tally.failures.push(format!("{at}: no declaration"));
        return;
    };
    tally.count("fields");
    let sig = signature(f.annotation(SIGNATURE));
    if sig.is_some() {
        tally.count("field Signature");
    }
    tally.check(&at, "signature", sig.as_deref(), decl.signature.as_deref());
    match (&f.value, &decl.constant) {
        (None, None) => {}
        (Some(literal), Some(v)) => {
            tally.count("static values");
            if !smali::matches_value(p, literal, v) {
                tally.check(&at, "static value", literal.clone(), format!("{v:?}"));
            }
        }
        // baksmali hides a default value of a field its <clinit> assigns.
        (None, Some(v)) if is_default(v) => tally.count("hidden default static values"),
        (want, got) => tally.check(
            &at,
            "static value",
            want.clone(),
            got.as_ref().map(|v| format!("{v:?}")),
        ),
    }
}

#[test]
fn declarations_match_the_baksmali_references_of_every_java_fixture() {
    let mut tally = Tally::default();
    let mut with_set = Tally::default();
    let platform = common::small_platform();
    let mut sets = 0;
    for fixture in require_fixtures() {
        if !fixture.name.starts_with("java-") {
            continue;
        }
        let Some(dir) = fixture.baksmali_ref() else {
            panic!("{}: no baksmali reference", fixture.name);
        };
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let program = common::build(&entries);
        // The same answers with a framework set joined.
        let joined = common::build_with(&entries, &platform);
        for class in smali::parse_dir(&dir) {
            let at = format!("{} {}", fixture.name, class.descriptor);
            compare_class(&program, &class, &mut tally, &at);
            let at = format!("{at} (with a framework set)");
            compare_class(&joined, &class, &mut with_set, &at);
        }
        sets += 1;
    }
    let mut report = String::new();
    for (what, n) in &tally.counts {
        let _ = write!(report, "{what} {n}, ");
    }
    println!("{sets} Java fixtures: {report}");
    assert!(tally.failures.is_empty(), "{}", tally.failures.join("\n"));
    assert!(
        with_set.failures.is_empty(),
        "{}",
        with_set.failures.join("\n")
    );
    assert_eq!(tally.counts, with_set.counts);
    for what in [
        "InnerClass",
        "EnclosingMethod",
        "EnclosingClass",
        "MemberClasses",
        "class Signature",
        "method Signature",
        "field Signature",
        "Throws",
        "MethodParameters",
        "static values",
        "AnnotationDefault elements",
    ] {
        assert!(
            tally.counts.get(what).copied().unwrap_or(0) > 0,
            "no {what} compared"
        );
    }
}

#[test]
fn per_class_declarations_are_the_per_member_ones() {
    // Over every fixture: field_decls and method_decls give, at each
    // member's own listing, exactly what field_decl and method_decl give,
    // and nothing for a type no entry defines. Compared by their debug
    // text, in which a NaN constant equals itself.
    let same =
        |a: &dyn std::fmt::Debug, b: &dyn std::fmt::Debug| format!("{a:?}") == format!("{b:?}");
    let (mut fields, mut methods, mut constants, mut defaults) = (0usize, 0usize, 0usize, 0usize);
    for fixture in require_fixtures() {
        let artifact = common::open(&fixture.path);
        let entries = common::entries(&artifact);
        let p = common::build(&entries);
        for def in p.classes() {
            let at = format!("{} {}", fixture.name, p.symbols().type_desc(def.ty));
            let field_decls = p.field_decls(def.ty).unwrap();
            assert_eq!(field_decls.len(), def.fields.len(), "{at}");
            for (i, (fd, decl)) in def.fields.iter().zip(field_decls.iter()).enumerate() {
                if p.field_def(fd.id).map(|(_, j)| j) != Some(i) {
                    continue;
                }
                let one = p.field_decl(fd.id);
                assert!(
                    same(&Some(decl), &one.as_ref()),
                    "{at} field {i}: {decl:?} {one:?}"
                );
                fields += 1;
                constants += usize::from(decl.constant.is_some());
            }
            let method_decls = p.method_decls(def.ty).unwrap();
            assert_eq!(method_decls.len(), def.methods.len(), "{at}");
            for (i, (md, decl)) in def.methods.iter().zip(method_decls.iter()).enumerate() {
                if p.method_def(md.id).map(|(_, j)| j) != Some(i) {
                    continue;
                }
                let one = p.method_decl(md.id);
                assert!(
                    same(&Some(decl), &one.as_ref()),
                    "{at} method {i}: {decl:?} {one:?}"
                );
                methods += 1;
                defaults += usize::from(decl.annotation_default.is_some());
            }
        }
        let object = p.object_type();
        if p.class(object).is_none() {
            assert!(p.field_decls(object).is_none() && p.method_decls(object).is_none());
        }
    }
    println!(
        "{fields} fields ({constants} constants) and {methods} methods ({defaults} \
         annotation defaults) agree"
    );
    assert!(fields > 0 && methods > 0 && constants > 0 && defaults > 0);
}
