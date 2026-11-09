//! The class passes over the structured fixture classes (`docs/DECOMPILE.md` §8): every
//! unit of every Java and Kotlin fixture is built as the skeleton lays it out, the class
//! passes run to their fixpoint, and the test reports per pass how many instances fired and
//! how many were left alone, with the reasons. It requires that no method body that passed
//! the structural check and `check_types` before the passes fails them afterwards, and that
//! the passes fire where the targeted fixtures have their constructs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing,
    reason = "a test that prints its numbers and fails with the reason"
)]

mod class_common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use dexrs_ast::{HideKind, JClassKind, MemberAst, MemberKey, Stmt, UnitAst};
use dexrs_idioms::class::{ClassVerdict, run_class_passes};
use dexrs_ir::Fuel;

/// Counts of one pass: instances fired, and left alone by reason.
#[derive(Default)]
struct Counts {
    fired: BTreeMap<&'static str, usize>,
    left: BTreeMap<&'static str, usize>,
}

/// What one fixture gave.
#[derive(Default)]
struct Outcome {
    passes: BTreeMap<&'static str, Counts>,
    regressions: Vec<String>,
    units: usize,
    methods: usize,
    /// Constructs found in the result.
    enum_constants: usize,
    records: usize,
    lambdas: usize,
    method_refs: usize,
    anonymous: usize,
    local_classes: usize,
    outer_this: usize,
    hidden: BTreeMap<String, usize>,
    /// The members and classes hidden, by name.
    hidden_names: BTreeSet<String>,
    /// The methods whose bodies hold a lambda, by name.
    with_lambda: BTreeSet<String>,
    /// The enum constants printed with annotations, by field name.
    annotated_constants: BTreeSet<String>,
}

/// The verdicts of one unit, the last one per pass and subject (later rounds supersede).
fn last_verdicts(v: &[ClassVerdict]) -> Vec<&ClassVerdict> {
    let mut last: BTreeMap<(&'static str, String, &'static str), &ClassVerdict> = BTreeMap::new();
    let mut fired: Vec<&ClassVerdict> = Vec::new();
    for x in v {
        if x.fired {
            fired.push(x);
        } else {
            last.insert((x.pass, format!("{:?}", x.subject), x.reason), x);
        }
    }
    // A subject a pass fired on later is not "left alone".
    let fired_subjects: Vec<(&'static str, String)> = fired
        .iter()
        .map(|x| (x.pass, format!("{:?}", x.subject)))
        .collect();
    let mut out = fired;
    for ((pass, subject, _), x) in last {
        if !fired_subjects.contains(&(pass, subject)) {
            out.push(x);
        }
    }
    out
}

fn count_constructs(program: &dexrs_model::Program<'_>, unit: &UnitAst, out: &mut Outcome) {
    for c in &unit.classes {
        out.enum_constants += c.enum_constants.len();
        for k in &c.enum_constants {
            if !k.annotations.is_empty() {
                out.annotated_constants.insert(class_common::member_name(
                    program,
                    MemberKey::Field(k.field),
                ));
            }
        }
        if c.kind == JClassKind::Record {
            out.records += 1;
        }
        for m in &c.members {
            match m {
                MemberAst::Method(x) => {
                    if let Some(h) = &x.hidden {
                        *out.hidden.entry(format!("method: {}", h.why)).or_default() += 1;
                        out.hidden_names
                            .insert(class_common::member_name(program, MemberKey::Method(x.id)));
                    }
                    let name = class_common::member_name(program, MemberKey::Method(x.id));
                    dexrs_idioms::walk::for_each_node(
                        &x.body.stmts,
                        &mut |s| {
                            if matches!(s, Stmt::LocalClass(_)) {
                                out.local_classes += 1;
                            }
                        },
                        &mut |e| match &e.kind {
                            dexrs_ast::ExprKind::Lambda { .. } => {
                                out.lambdas += 1;
                                out.with_lambda.insert(name.clone());
                            }
                            dexrs_ast::ExprKind::MethodRef { .. } => out.method_refs += 1,
                            dexrs_ast::ExprKind::New { body: Some(_), .. } => out.anonymous += 1,
                            dexrs_ast::ExprKind::OuterThis(_) => out.outer_this += 1,
                            _ => {}
                        },
                    );
                }
                MemberAst::Field(f) => {
                    if let Some(h) = &f.hidden {
                        *out.hidden.entry(format!("field: {}", h.why)).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
        if let Some(h) = &c.hidden {
            out.hidden_names
                .insert(class_common::member_name(program, MemberKey::Class(c.id)));
            if h.why != HideKind::Anonymous {
                *out.hidden.entry(format!("class: {}", h.why)).or_default() += 1;
            }
        }
    }
}

/// Gives the constant fields of java-annotations' `Annotations$Tagged` the annotations the
/// skeleton translates from the DEX (`A` is `@Marker`, `B` is `@Named("b")`; this harness's
/// skeleton leaves annotations out), so that the test sees the enums pass carry them over.
fn annotate_constants(program: &dexrs_model::Program<'_>, unit: &mut UnitAst) {
    let symbols = program.symbols();
    let (Some(tagged), Some(marker), Some(named)) = (
        symbols.lookup_type("Lfx/java/annotations/Annotations$Tagged;"),
        symbols.lookup_type("Lfx/java/annotations/Annotations$Marker;"),
        symbols.lookup_type("Lfx/java/annotations/Annotations$Named;"),
    ) else {
        return;
    };
    for c in unit.classes.iter_mut().filter(|c| c.ty == tagged) {
        for m in &mut c.members {
            let MemberAst::Field(f) = m else { continue };
            let name = symbols
                .get_field(f.id)
                .and_then(|s| symbols.get_string(s.name));
            let ty = match name {
                Some("A") => marker,
                Some("B") => named,
                _ => continue,
            };
            f.annotations.push(dexrs_ast::JAnnotation {
                ty,
                elements: Vec::new(),
            });
        }
    }
}

fn run_fixture(name: &str) -> Option<Outcome> {
    class_common::with_fixture(name, "class_passes_over_the_fixtures", |program| {
        let mut built = class_common::build(program, None);
        let lift = |m| class_common::lift_one(program, m);
        let mut out = Outcome::default();
        let units = std::mem::take(&mut built.units);
        for u in &units {
            out.units += 1;
            let facts = class_common::facts(program, &built, u, &lift);
            let before = class_common::health(&u.unit, &facts);
            out.methods += before.len();
            let mut unit = u.unit.clone();
            annotate_constants(program, &mut unit);
            let mut fuel = Fuel::new(500_000_000);
            let verdicts = run_class_passes(&mut unit, &facts, &mut fuel);
            assert!(!fuel.is_exhausted(), "{name}: budget exhausted");
            for v in last_verdicts(&verdicts) {
                let c = out.passes.entry(v.pass).or_default();
                let map = if v.fired { &mut c.fired } else { &mut c.left };
                *map.entry(v.reason).or_default() += 1;
            }
            let after = class_common::health(&unit, &facts);
            for (m, e) in class_common::regressions(&before, &after) {
                out.regressions
                    .push(format!("{}: {e}", class_common::member_name(program, m)));
            }
            count_constructs(program, &unit, &mut out);
            // Running the passes again changes nothing: they reached their fixpoint.
            let mut again = unit.clone();
            let more = run_class_passes(&mut again, &facts, &mut Fuel::new(500_000_000));
            assert!(
                more.iter().all(|v| !v.fired),
                "{name}: a second run fired: {:?}",
                more.iter().filter(|v| v.fired).collect::<Vec<_>>()
            );
            assert_eq!(again, unit, "{name}: a second run changed the unit");
        }
        out
    })
}

fn print(name: &str, o: &Outcome) {
    println!(
        "== {name}: {} units, {} checked bodies; constants {}, records {}, lambdas {}, method refs {}, anonymous {}, local classes {}, Outer.this {}",
        o.units,
        o.methods,
        o.enum_constants,
        o.records,
        o.lambdas,
        o.method_refs,
        o.anonymous,
        o.local_classes,
        o.outer_this
    );
    for (pass, c) in &o.passes {
        let fired: usize = c.fired.values().sum();
        let left: usize = c.left.values().sum();
        println!("   {pass}: fired {fired}, left alone {left}");
        for (r, n) in &c.fired {
            println!("      + {n} {r}");
        }
        for (r, n) in &c.left {
            println!("      - {n} {r}");
        }
    }
    if !o.hidden.is_empty() {
        let list: Vec<String> = o.hidden.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!("   hidden: {}", list.join(", "));
    }
}

/// Every Java set in its three variants and every Kotlin set in its two.
fn fixture_names() -> Vec<String> {
    let mut out = Vec::new();
    let dir = dexrs_testkit::fixtures_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("fixtures")
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".dex").map(str::to_owned))
        .filter(|n| n.starts_with("java-") || n.starts_with("kotlin-"))
        .collect();
    names.sort();
    out.append(&mut names);
    out
}

#[test]
fn class_passes_over_the_fixtures() {
    if class_common::class_set("class_passes_over_the_fixtures").is_none() {
        return;
    }
    let start = Instant::now();
    let mut all: BTreeMap<String, Outcome> = BTreeMap::new();
    for name in fixture_names() {
        let t = Instant::now();
        let Some(o) = run_fixture(&name) else {
            return;
        };
        print(&name, &o);
        println!("   ({} ms)", t.elapsed().as_millis());
        all.insert(name, o);
    }
    println!("total {} ms", start.elapsed().as_millis());
    // No regression anywhere.
    let regressions: Vec<String> = all
        .iter()
        .flat_map(|(n, o)| o.regressions.iter().map(move |r| format!("{n}: {r}")))
        .collect();
    assert!(
        regressions.is_empty(),
        "{} bodies failed after the passes:\n{}",
        regressions.len(),
        regressions.join("\n")
    );
    // The passes fire on the constructs the targeted fixtures hold.
    let fired = |set: &str, pass: &str| -> usize {
        all.get(set)
            .and_then(|o| o.passes.get(pass))
            .map_or(0, |c| c.fired.values().sum())
    };
    for v in ["", ".release", ".r8"] {
        let inner = format!("java-inner{v}");
        assert!(fired(&inner, "inner and local classes") >= 4, "{inner}");
        assert!(fired(&inner, "anonymous classes") >= 2, "{inner}");
        assert!(fired(&inner, "accessors") >= 1, "{inner}");
        assert!(fired(&inner, "lambdas") >= 4, "{inner}");
        let enums = format!("java-enums{v}");
        assert_eq!(
            all[&enums].enum_constants, 12,
            "{enums}: A B C, 3 planets, 3 ops, ON OFF, ONLY"
        );
        assert!(fired(&enums, "enums") >= 6, "{enums}");
        let statics = format!("java-statics{v}");
        assert!(fired(&statics, "field initialisers") >= 1, "{statics}");
        let indy = format!("java-invokedynamic{v}");
        assert!(all[&indy].lambdas + all[&indy].method_refs >= 11, "{indy}");
        let records = format!("java-records35{v}");
        assert_eq!(all[&records].records, 3, "{records}");
        let records = format!("java-records34{v}");
        assert_eq!(all[&records].records, 2, "{records}");
    }
    // d8's lambda class over a one-call implementation method (`() ->
    // System.out.println(captured)`): the lambda prints at its creation, and the class and the
    // implementation method are hidden.
    for v in ["", ".release", ".r8"] {
        let debuginfo = format!("java-debuginfo{v}");
        let o = &all[&debuginfo];
        assert!(
            o.with_lambda
                .iter()
                .any(|m| m.starts_with("Lfx/java/debuginfo/DebugInfo;->lambda(I)")),
            "{debuginfo}: no lambda in DebugInfo.lambda: {:?}",
            o.with_lambda
        );
        for hidden in [
            "Lfx/java/debuginfo/DebugInfo$0;",
            "Lfx/java/debuginfo/DebugInfo;->lambda$lambda$0(I)V",
        ] {
            assert!(
                o.hidden_names.contains(hidden),
                "{debuginfo}: {hidden} not hidden: {:?}",
                o.hidden_names
            );
        }
    }
    // R8's access constructor ends with an int instead of d8's tag class: it is hidden, its
    // callers (the constant bodies) calling the constructor it delegates to.
    let op = "Lfx/java/enums/Enums$Op;-><init>(Ljava/lang/String;ILjava/lang/String;I)V";
    assert!(
        all["java-enums.r8"].hidden_names.contains(op),
        "java-enums.r8: {op} not hidden: {:?}",
        all["java-enums.r8"].hidden_names
    );
    // R8 inlines the desugared record toString into each record: recognised on the IR and
    // hidden, as the generated one it is.
    for (set, desc) in [
        (
            "java-java17.r8",
            "Lfx/java/java17/Records$Point;->toString()Ljava/lang/String;",
        ),
        (
            "java-java17.r8",
            "Lfx/java/java17/Records$Empty;->toString()Ljava/lang/String;",
        ),
        (
            "java-records35.r8",
            "Lfx/java/records35/Records35$Range;->toString()Ljava/lang/String;",
        ),
    ] {
        assert!(
            all[set].hidden_names.contains(desc),
            "{set}: {desc} not hidden: {:?}",
            all[set].hidden_names
        );
    }
    // An enum constant keeps its field's annotations.
    for v in ["", ".release", ".r8"] {
        let annotations = format!("java-annotations{v}");
        let o = &all[&annotations];
        for field in ["A", "B"] {
            assert!(
                o.annotated_constants.iter().any(|f| f.starts_with(&format!(
                    "Lfx/java/annotations/Annotations$Tagged;->{field}:"
                ))),
                "{annotations}: constant {field} without annotations: {:?}",
                o.annotated_constants
            );
        }
    }
    for v in ["", ".release"] {
        let inner = format!("java-inner{v}");
        assert_eq!(
            all[&inner].lambdas + all[&inner].method_refs,
            8,
            "{inner}: every lambda and reference"
        );
    }
    // R8 and kotlinc shapes (`docs/DECOMPILE.md` §8 as amended 2026-11-08): R8's merged
    // lambda classes in java-inner.r8 store before Object's constructor; kotlinc checks
    // parameters before `super(..)` and coroutine lambdas capture through `$x` fields.
    let reason = |set: &str, pass: &str, why: &str| -> usize {
        all.get(set)
            .and_then(|o| o.passes.get(pass))
            .and_then(|c| c.fired.get(why))
            .copied()
            .unwrap_or(0)
    };
    assert!(
        fired("java-inner.r8", "constructor prologue") >= 2,
        "java-inner.r8"
    );
    // R8 merged four of java-inner's lambdas into two lambda groups (Inner$3, Inner$6):
    // every creation folds into its own lambda or method reference, as in the d8 builds.
    assert_eq!(
        all["java-inner.r8"].lambdas + all["java-inner.r8"].method_refs,
        8,
        "java-inner.r8: every lambda and reference, the lambda groups' included"
    );
    for v in ["", ".r8"] {
        let special = format!("kotlin-special{v}");
        assert!(
            reason(
                &special,
                "constructor prologue",
                "parameter check wrapped in the call"
            ) >= 1,
            "{special}"
        );
        let coroutines = format!("kotlin-coroutines{v}");
        assert!(
            reason(
                &coroutines,
                "inner and local classes",
                "anonymous class captures"
            ) >= 5,
            "{coroutines}"
        );
        assert!(all[&coroutines].local_classes >= 1, "{coroutines}");
        let kotlin: usize = all
            .iter()
            .filter(|(n, _)| n.starts_with("kotlin-") && n.contains(".r8") == (v == ".r8"))
            .map(|(n, _)| fired(n, "constructor prologue"))
            .sum();
        assert!(kotlin >= 15, "kotlin{v}: {kotlin} constructor prologues");
    }
}

/// javac's `assert` statements (java17's `Asserts` and its nested `Counter`, which reads the
/// top-level class's status) print as `assert` in every variant, whatever the structurer made
/// of the guard (nested `if`s, an `&&` it split, the throw moved out of a loop), with the
/// `AssertionError` constructor javac picks for each message, and the synthetic field
/// (renamed or not) hidden: the whole idiom list with legalise, as the pipeline runs it.
#[test]
fn asserts_print_as_assert_statements_in_every_variant() {
    if class_common::class_set("asserts_print_as_assert_statements_in_every_variant").is_none() {
        return;
    }
    for fixture in ["java-java17", "java-java17.release", "java-java17.r8"] {
        class_common::with_fixture(fixture, "asserts", |program| {
            let mut built = class_common::build(program, Some("Asserts"));
            let lift = |m| class_common::lift_one(program, m);
            let units = std::mem::take(&mut built.units);
            let mut java = String::new();
            for u in &units {
                let facts = class_common::facts(program, &built, u, &lift);
                let mut unit = u.unit.clone();
                let before = class_common::health(&unit, &facts);
                let mut fuel = Fuel::new(500_000_000);
                let report = dexrs_idioms::run_idioms(
                    &mut unit,
                    &facts,
                    dexrs_idioms::IdiomTarget::Java,
                    &mut fuel,
                );
                assert!(!report.budget_exhausted, "{fixture}: budget");
                let after = class_common::health(&unit, &facts);
                let regressions = class_common::regressions(&before, &after);
                assert!(regressions.is_empty(), "{fixture}: {regressions:?}");
                for (m, r) in &after {
                    let name = class_common::member_name(program, *m);
                    assert!(r.is_ok(), "{fixture}: {name}: {r:?}");
                }
                java.push_str(&class_common::java(program, &built.plan, &unit));
            }
            // Names differ between the variants (the release and R8 builds have no debug
            // information): the messages and operators tell the statements apart.
            for line in [
                " != 0 : \"divide by zero\";",
                " > 0;",
                " != 42 : ",
                " >= 0L : ",
                " != 113 : ",
                " == null || !",
                ".isEmpty() : new StringBuilder(\"empty \").append(",
                ": \"negative index \" + ",
                ": \"start \" + ",
                " < Integer.MAX_VALUE;",
            ] {
                assert!(java.contains(line), "{fixture}: no `{line}` in\n{java}");
            }
            assert_eq!(java.matches("assert ").count(), 9, "{fixture}:\n{java}");
            assert!(!java.contains("AssertionError"), "{fixture}:\n{java}");
            assert!(
                !java.contains("desiredAssertionStatus"),
                "{fixture}:\n{java}"
            );
        });
    }
}

/// A canonical constructor javac compiled from a compact one (`MethodParameters` marks its
/// parameters mandated) prints compact, without the component stores javac appended, in
/// every variant: java17's `Records$Range`, records34's `Records34$Interval` and records35's
/// `Records35$Range`.
#[test]
fn compact_canonical_constructors_print_compact_in_every_variant() {
    if class_common::class_set("compact_canonical_constructors_print_compact_in_every_variant")
        .is_none()
    {
        return;
    }
    for (set, class, header) in [
        // The harness prints binary names (no alias table): `public Range {` in an export.
        ("java-java17", "Records", "public Records$Range {"),
        ("java-records34", "Records34", "public Records34$Interval {"),
        ("java-records35", "Records35", "public Records35$Range {"),
    ] {
        for v in ["", ".release", ".r8"] {
            let fixture = format!("{set}{v}");
            class_common::with_fixture(&fixture, "compact", |program| {
                let mut built = class_common::build(program, Some(class));
                let lift = |m| class_common::lift_one(program, m);
                let units = std::mem::take(&mut built.units);
                let mut java = String::new();
                for u in &units {
                    let facts = class_common::facts(program, &built, u, &lift);
                    let mut unit = u.unit.clone();
                    let before = class_common::health(&unit, &facts);
                    let mut fuel = Fuel::new(500_000_000);
                    dexrs_idioms::run_idioms(
                        &mut unit,
                        &facts,
                        dexrs_idioms::IdiomTarget::Java,
                        &mut fuel,
                    );
                    let after = class_common::health(&unit, &facts);
                    let regressions = class_common::regressions(&before, &after);
                    assert!(regressions.is_empty(), "{fixture}: {regressions:?}");
                    for c in &unit.classes {
                        for m in c.methods() {
                            if m.compact {
                                assert!(
                                    dexrs_ast::verify_method(c, m).is_ok(),
                                    "{fixture}: {}",
                                    class_common::member_name(program, MemberKey::Method(m.id))
                                );
                            }
                        }
                    }
                    java.push_str(&class_common::java(program, &built.plan, &unit));
                }
                let at = java
                    .find(header)
                    .unwrap_or_else(|| panic!("{fixture}: no `{header}` in\n{java}"));
                // The body checks its arguments and stores nothing itself.
                let body = &java[at..];
                let end = body.find("\n        }").unwrap_or(body.len());
                assert!(
                    !body[..end].contains("this."),
                    "{fixture}:\n{}",
                    &body[..end]
                );
                assert!(
                    body[..end].contains("throw new IllegalArgumentException"),
                    "{fixture}"
                );
            });
        }
    }
}
