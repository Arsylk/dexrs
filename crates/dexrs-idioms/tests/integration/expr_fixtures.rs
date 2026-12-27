//! The expression passes and legalise over every structured Java fixture (d8 debug, d8
//! release and R8 builds): how many instances of each pass's pattern fired and how many
//! were left alone, counted by shape before and after, and the regression oracle: no method
//! body that passed `dexrs_ast::verify` and `check_types` before the passes fails after
//! them.

#![allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "fixture names are lower case by construction"
)]
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a test that prints what it measures and fails on what it finds"
)]

use super::expr_common;

use std::collections::BTreeMap;

use dexrs_ast::{Expr, ExprKind, Literal, MemberAst, Stmt, UnitAst};
use dexrs_idioms::{run_fixpoint, run_legalise, walk};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{MethodId, Symbols};

/// The shapes counted, in the order of the pass table.
const SHAPES: &[&str] = &[
    "string concat",
    "string switch",
    "enum switch",
    "boxing",
    "compound assignment",
    "array initialisers",
    "class literals",
    "assert",
    "try-with-resources",
    "for loops",
    "for-each",
    "generic casts",
];

fn method_named(symbols: &Symbols, m: MethodId, class: &str, name: &str) -> bool {
    let Some(sym) = symbols.get_method(m) else {
        return false;
    };
    symbols.get_string(sym.name) == Some(name)
        && (class.is_empty() || symbols.type_desc(sym.class) == class)
}

fn called(e: &Expr) -> Option<(MethodId, Option<&Expr>, &[Expr])> {
    match &e.kind {
        ExprKind::Call {
            recv,
            target: InvokeTarget::Method(m),
            args,
            ..
        } => Some((*m, recv.as_deref(), args.as_slice())),
        _ => None,
    }
}

const BOXES: &[&str] = &[
    "Ljava/lang/Boolean;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Character;",
    "Ljava/lang/Short;",
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
];

fn same_place(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
        (ExprKind::Field { obj: o1, field: f1 }, ExprKind::Field { obj: o2, field: f2 }) => {
            f1 == f2
                && match (o1, o2) {
                    (None, None) => true,
                    (Some(x), Some(y)) => same_place(x, y),
                    _ => false,
                }
        }
        (ExprKind::This, ExprKind::This) => true,
        (ExprKind::ArrayIndex { arr: a1, idx: i1 }, ExprKind::ArrayIndex { arr: a2, idx: i2 }) => {
            same_place(a1, a2) && same_place(i1, i2)
        }
        (ExprKind::Lit(x), ExprKind::Lit(y)) => x == y,
        _ => false,
    }
}

/// The pattern instances of each pass in `stmts` (candidates still there), and the
/// constructs the passes produce (for loops, for-each loops).
fn count(symbols: &Symbols, stmts: &[Stmt], out: &mut BTreeMap<&'static str, (usize, usize)>) {
    let mut add = |k: &'static str, cand: usize, made: usize| {
        let e = out.entry(k).or_default();
        e.0 += cand;
        e.1 += made;
    };
    walk::for_each_expr(stmts, &mut |e| {
        if let Some((m, recv, args)) = called(e) {
            if method_named(symbols, m, "Ljava/lang/StringBuilder;", "toString") {
                // A chain down to `new StringBuilder`.
                let mut cur = recv;
                let mut depth = 0;
                while let Some(c) = cur {
                    depth += 1;
                    if depth > 512 {
                        break;
                    }
                    match &c.kind {
                        ExprKind::New { .. } => {
                            add("string concat", 1, 0);
                            break;
                        }
                        ExprKind::Call { recv, .. } => cur = recv.as_deref(),
                        _ => break,
                    }
                }
            }
            if args.len() == 1
                && recv.is_none()
                && BOXES.iter().any(|b| method_named(symbols, m, b, "valueOf"))
            {
                add("boxing", 1, 0);
            }
            if args.is_empty()
                && recv.is_some()
                && BOXES.iter().any(|b| {
                    let n = symbols
                        .get_method(m)
                        .and_then(|s| symbols.get_string(s.name))
                        .unwrap_or("");
                    symbols.get_method(m).map(|s| symbols.type_desc(s.class)) == Some(b)
                        && n.ends_with("Value")
                })
            {
                add("boxing", 1, 0);
            }
            if method_named(symbols, m, "", "addSuppressed") {
                add("try-with-resources", 1, 0);
            }
        }
        match &e.kind {
            ExprKind::CallSite { .. } => add("string concat", 1, 0),
            ExprKind::Field { obj: None, field } => {
                let f = symbols.get_field(*field).unwrap();
                let name = symbols.get_string(f.name).unwrap_or("");
                let owner = symbols.type_desc(f.class);
                if name == "TYPE"
                    && symbols.type_desc(f.ty) == "Ljava/lang/Class;"
                    && (BOXES.contains(&owner) || owner == "Ljava/lang/Void;")
                {
                    add("class literals", 1, 0);
                }
                if name == "$assertionsDisabled" {
                    add("assert", 1, 0);
                }
            }
            ExprKind::ClassLit(t) if t.is_primitive() || t.is_void() => {
                add("class literals", 0, 1);
            }
            ExprKind::Assign {
                target,
                op: None,
                value,
            } => {
                let inner = match &value.kind {
                    ExprKind::Cast { e, .. } => e,
                    _ => value,
                };
                if let ExprKind::Binary { op, l, .. } = &inner.kind {
                    if op.is_compound_assignable() && same_place(l, target) {
                        add("compound assignment", 1, 0);
                    }
                }
            }
            ExprKind::Assign { op: Some(_), .. } => add("compound assignment", 0, 1),
            ExprKind::Unary { op, .. } if op.is_increment() => {
                add("compound assignment", 0, 1);
            }
            ExprKind::NewArray {
                init: Some(items), ..
            } if !items.is_empty() => add("array initialisers", 0, 1),
            ExprKind::Cast { .. } => add("generic casts", 1, 0),
            _ => {}
        }
    });
    walk::for_each_stmt(stmts, &mut |s| match s {
        Stmt::Switch { subject, cases } => {
            if let Some((m, _, [])) = called(subject) {
                if method_named(symbols, m, "Ljava/lang/String;", "hashCode") {
                    add("string switch", 1, 0);
                }
                if method_named(symbols, m, "", "ordinal") {
                    add("enum switch", 1, 0);
                }
            }
            if cases.iter().any(|c| {
                c.labels
                    .iter()
                    .any(|l| matches!(l, dexrs_ast::CaseLabel::Lit(Literal::Str(_))))
            }) {
                add("string switch", 0, 1);
            }
            if cases.iter().any(|c| {
                c.labels
                    .iter()
                    .any(|l| matches!(l, dexrs_ast::CaseLabel::Enum(_)))
            }) {
                add("enum switch", 0, 1);
            }
        }
        Stmt::Try { resources, .. } if !resources.is_empty() => {
            add("try-with-resources", 0, 1);
        }
        Stmt::Declare {
            init:
                Some(Expr {
                    kind: ExprKind::New { ty, args, .. },
                    ..
                }),
            ..
        } if ty
            .class_id()
            .is_some_and(|t| symbols.type_desc(t) == "Ljava/lang/StringBuilder;")
            && args.len() <= 1 =>
        {
            add("string concat", 1, 0);
        }
        Stmt::For { .. } => add("for loops", 0, 1),
        Stmt::ForEach { .. } => add("for-each", 0, 1),
        Stmt::While { .. } => add("for loops", 1, 0),
        _ => {}
    });
    // Array creations followed by a constant-index store.
    walk::for_each_stmt(stmts, &mut |s| {
        for list in s.child_lists() {
            stores_after_creation(list, &mut add);
        }
    });
    stores_after_creation(stmts, &mut add);
    let _ = &mut add;
}

fn stores_after_creation(list: &[Stmt], add: &mut impl FnMut(&'static str, usize, usize)) {
    for w in list.windows(2) {
        let creates = match &w[0] {
            Stmt::Declare { init: Some(e), .. } => {
                matches!(e.kind, ExprKind::NewArray { init: None, .. })
            }
            _ => false,
        };
        let stores = matches!(&w[1], Stmt::Expr(Expr { kind: ExprKind::Assign { target, op: None, .. }, .. })
            if matches!(target.kind, ExprKind::ArrayIndex { .. }));
        if creates && stores {
            add("array initialisers", 1, 0);
        }
    }
}

fn unit_counts(symbols: &Symbols, unit: &UnitAst) -> BTreeMap<&'static str, (usize, usize)> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for m in &c.members {
            if let MemberAst::Method(m) = m {
                count(symbols, &m.body.stmts, &mut out);
            }
        }
    }
    out
}

/// What one variant measured.
#[derive(Default)]
struct Tally {
    before: BTreeMap<&'static str, (usize, usize)>,
    after: BTreeMap<&'static str, (usize, usize)>,
    methods: usize,
    healthy_before: usize,
    healthy_after: usize,
    regressions: Vec<String>,
    budget: usize,
}

fn run_variant(fixture: &str, tally: &mut Tally) {
    expr_common::with_fixture(fixture, "expr_fixtures", |program| {
        let mut built = expr_common::build(program, None);
        let lift = |m| expr_common::lift_one(program, m);
        let units = std::mem::take(&mut built.units);
        for u in &units {
            let facts = expr_common::facts(program, &built, u, &lift);
            let mut unit = u.unit.clone();
            let before = expr_common::health(&unit, &facts);
            for (k, v) in unit_counts(program.symbols(), &unit) {
                let e = tally.before.entry(k).or_default();
                e.0 += v.0;
                e.1 += v.1;
            }
            let passes = dexrs_idioms::expr::passes();
            let mut fuel = Fuel::new(100_000_000);
            let report = run_fixpoint(&mut unit, &facts, &passes, &mut fuel);
            let legal = run_legalise(&mut unit, &facts, &mut fuel);
            if report.budget_exhausted || legal.budget_exhausted {
                tally.budget += 1;
            }
            let after = expr_common::health(&unit, &facts);
            for (k, v) in unit_counts(program.symbols(), &unit) {
                let e = tally.after.entry(k).or_default();
                e.0 += v.0;
                e.1 += v.1;
            }
            tally.methods += before.len();
            tally.healthy_before += before.values().filter(|r| r.is_ok()).count();
            tally.healthy_after += after.values().filter(|r| r.is_ok()).count();
            for (m, why) in expr_common::regressions(&before, &after) {
                let sym = program.symbols().get_method(m).unwrap();
                tally.regressions.push(format!(
                    "{fixture} {}->{}: {why}",
                    program.symbols().type_desc(sym.class),
                    program.symbols().get_string(sym.name).unwrap_or("?")
                ));
            }
        }
    });
}

#[test]
fn expression_passes_over_the_java_fixtures() {
    if expr_common::class_set("expression_passes_over_the_java_fixtures").is_none() {
        return;
    }
    let mut sets: Vec<String> = std::fs::read_dir(dexrs_testkit::fixtures_dir())
        .expect("fixtures")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("java-") && n.ends_with(".dex"))
        .map(|n| n.trim_end_matches(".dex").to_owned())
        .collect();
    sets.sort();
    let mut total_regressions = Vec::new();
    for variant in ["debug", "release", "r8"] {
        let mut tally = Tally::default();
        for set in &sets {
            let is = match variant {
                "debug" => !set.ends_with(".release") && !set.ends_with(".r8"),
                "release" => set.ends_with(".release"),
                _ => set.ends_with(".r8"),
            };
            if is {
                run_variant(set, &mut tally);
            }
        }
        println!(
            "variant {variant}: {} methods, healthy (verify + check_types) {} before, {} after, {} regressions, {} units out of fuel",
            tally.methods,
            tally.healthy_before,
            tally.healthy_after,
            tally.regressions.len(),
            tally.budget
        );
        for shape in SHAPES {
            let (cb, mb) = tally.before.get(shape).copied().unwrap_or_default();
            let (ca, ma) = tally.after.get(shape).copied().unwrap_or_default();
            let fired = match *shape {
                "for loops" | "for-each" | "try-with-resources" | "string switch"
                | "enum switch" | "array initialisers" | "class literals" => ma.saturating_sub(mb),
                _ => cb.saturating_sub(ca),
            };
            println!(
                "  {shape:<20} candidates before {cb:>4}, fired {fired:>4}, left alone {ca:>4}"
            );
        }
        total_regressions.extend(tally.regressions);
    }
    for r in &total_regressions {
        println!("REGRESSION {r}");
    }
    assert!(
        total_regressions.is_empty(),
        "{} method(s) regressed",
        total_regressions.len()
    );
}

/// How many units of an application the real-application test samples at most.
const APK_SAMPLE: usize = 8_000;

#[test]
#[ignore = "real applications: set DEXRS_APKS"]
fn apk_expression_passes_never_regress() {
    let apks = dexrs_testkit::real_apks();
    assert!(
        !apks.is_empty(),
        "set DEXRS_APKS to the applications to decompile"
    );
    let Some(set) = expr_common::class_set("apk_expression_passes_never_regress") else {
        return;
    };
    for path in &apks {
        let artifact = expr_common::open(path);
        let entries = artifact.dex_entries().expect("entries");
        let program = expr_common::program(&entries, set);
        let tops = program
            .classes()
            .filter(|c| {
                program
                    .class_decl(c.ty)
                    .is_some_and(|d| d.enclosing == dexrs_model::Enclosing::None)
            })
            .count()
            .max(1);
        let stride = tops.div_ceil(APK_SAMPLE).max(1);
        let started = std::time::Instant::now();
        let mut built = expr_common::build_where(&program, |i, _| i % stride == 0);
        let structured = started.elapsed();
        let lift = |m| expr_common::lift_one(&program, m);
        let units = std::mem::take(&mut built.units);
        let mut tally = Tally::default();
        let mut slowest = std::time::Duration::ZERO;
        let passes_started = std::time::Instant::now();
        for u in &units {
            let facts = expr_common::facts(&program, &built, u, &lift);
            let mut unit = u.unit.clone();
            let before = expr_common::health(&unit, &facts);
            let t = std::time::Instant::now();
            let passes = dexrs_idioms::expr::passes();
            let mut fuel = Fuel::new(100_000_000);
            let report = run_fixpoint(&mut unit, &facts, &passes, &mut fuel);
            let legal = run_legalise(&mut unit, &facts, &mut fuel);
            slowest = slowest.max(t.elapsed());
            if report.budget_exhausted || legal.budget_exhausted {
                tally.budget += 1;
            }
            let after = expr_common::health(&unit, &facts);
            tally.methods += before.len();
            tally.healthy_before += before.values().filter(|r| r.is_ok()).count();
            tally.healthy_after += after.values().filter(|r| r.is_ok()).count();
            for (m, why) in expr_common::regressions(&before, &after) {
                let sym = program.symbols().get_method(m).unwrap();
                tally.regressions.push(format!(
                    "{}->{}: {why}",
                    program.symbols().type_desc(sym.class),
                    program.symbols().get_string(sym.name).unwrap_or("?")
                ));
            }
        }
        println!(
            "{}: {} of {} units (every {stride}th), {} methods, healthy {} before, {} after, {} regressions, {} units out of fuel; structuring {:.1?}, passes {:.1?}, slowest unit {:.1?} ({} build, shared machine)",
            path.display(),
            units.len(),
            tops,
            tally.methods,
            tally.healthy_before,
            tally.healthy_after,
            tally.regressions.len(),
            tally.budget,
            structured,
            passes_started.elapsed(),
            slowest,
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        for r in tally.regressions.iter().take(20) {
            println!("REGRESSION {r}");
        }
        assert!(
            tally.regressions.is_empty(),
            "{} regressions",
            tally.regressions.len()
        );
    }
}
