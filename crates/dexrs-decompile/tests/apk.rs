//! Real applications (`docs/DECOMPILE.md` §13.8), run by `scripts/check.sh --apk` with
//! `DEXRS_APKS` naming them: each application is planned and exported in full on 16
//! threads with the embedded framework class set, with no panic. The test lists the tier
//! distribution, the fallback reasons, the methods with a type `Bottom`, the budgets hit
//! and the 20 slowest methods, and the times. The smallest application's export (the 9 MB
//! one) is compiled with the §13.2 command against `android.jar`; the test reports its
//! method recompile rate under the §13.2 attribution (one round), the diagnostics grouped
//! by javac code, and the errors on `java.*` members absent from the `--release 17`
//! platform separately.
//!
//! Acceptance: at least 90% of methods with code at tier 1 or 2, the 151 MB application
//! exported in under 60 s on 16 threads. The timing threshold is asserted in release builds
//! only; all of them only with `DEXRS_ORACLE_ASSERT` set, like the other oracles. The
//! 200 ms per-method budget of `docs/DECOMPILE.md` §13.8 is reported, not asserted (a
//! Phase 5 item, `.orchestration/phase3/backlog.md`).
//!
//! The test also reports the counts the Phase 3 backlog tracks next to their values at
//! `483f091` (the commit that accepted Phase 3): the methods stubbed for a constructor
//! without a constructor call, the enum class-level fallbacks, the `types` stubs, the
//! irreducible methods, and (hink) the files javac rejects; a count above its baseline is an
//! acceptance failure.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::{Duration, Instant};

    use dexrs_decompile::DecompileOptions;
    use dexrs_model::ClassId;
    use dexrs_testkit::JsonValue;
    use rayon::prelude::*;

    use super::common::{self, oracle};

    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_decompile_real_applications() {
        let apks = dexrs_testkit::real_apks();
        assert!(!apks.is_empty(), "DEXRS_APKS names no application");
        let smallest = apks
            .iter()
            .min_by_key(|p| std::fs::metadata(p).map_or(u64::MAX, |m| m.len()))
            .cloned();
        let release = !cfg!(debug_assertions);
        let mut failures = Vec::new();
        for path in &apks {
            let size = std::fs::metadata(path).map_or(0, |m| m.len());
            println!("== {} ({:.1} MB)", path.display(), size as f64 / 1e6);
            let scratch = dexrs_testkit::ScratchDir::new("dexrs-apk");
            let t = Instant::now();
            let artifact = common::open(path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let load = t.elapsed();
            // DEXRS_ORACLE_TIDY=0 runs it without the tidy passes (docs/DECOMPILE.md §8.1),
            // so that hink's javac errors are compared with tidy on and off.
            let opts = DecompileOptions {
                threads: 16,
                ..oracle::options()
            };
            let t = Instant::now();
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(16)
                .build()
                .unwrap();
            let plan = pool.install(|| {
                dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none())
            });
            let plan_time = t.elapsed();
            let t = Instant::now();
            let report = dexrs_decompile::export(
                &program,
                &plan,
                scratch.path(),
                &opts,
                &dexrs_decompile::Hooks::none(),
            );
            let export_time = t.elapsed();
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            let tiers = report.tiers;
            let share = oracle::pct(tiers.structured() as usize, tiers.total() as usize);
            println!(
                "load {:.2}s, plan {:.2}s, export {:.2}s on 16 threads (release build: {release})",
                load.as_secs_f64(),
                plan_time.as_secs_f64(),
                export_time.as_secs_f64()
            );
            println!(
                "units {}, methods with code {} (hidden {}): tier 1 {}, tier 2 {}, tier 3 {}, tier 4 {}; \
                 tier 1 or 2: {share:.2}%",
                report.units.len(),
                tiers.total(),
                report.hidden,
                tiers.expression,
                tiers.statement,
                tiers.listing,
                tiers.bytecode
            );
            println!("type Bottom: {} methods", report.bottom);
            // Finish rounds (docs/DECOMPILE.md §10 step 1): the first is over the whole
            // unit; a method that drops is rebuilt alone unless a class pass changed it.
            let (whole, incremental, again) =
                report
                    .units
                    .iter()
                    .fold((0u64, 0u64, 0usize), |(w, i, n), u| {
                        (
                            w + u64::from(u.rounds.whole),
                            i + u64::from(u.rounds.incremental),
                            n + usize::from(u.rounds.whole + u.rounds.incremental > 1),
                        )
                    });
            println!(
                "finish rounds: {whole} whole, {incremental} incremental; {again} units took more than one"
            );
            for (k, v) in &report.budgets_hit {
                println!("budget hit: {k} {v}");
            }
            class_fallbacks(&program, &plan, &pool, &report, &mut failures);
            let mut reasons: Vec<(&String, &u64)> = report.reasons.iter().collect();
            reasons.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (r, n) in reasons.iter().take(30) {
                println!("  {n:7} {r}");
            }
            // A method's whole cost: its own stages and its share of its unit's work.
            println!("slowest methods (own + share of the unit):");
            for (m, d) in &report.timings.slowest {
                let own = report
                    .methods()
                    .find(|r| &r.name == m)
                    .map_or(0.0, |r| r.time.as_secs_f64() * 1000.0);
                println!(
                    "  {:8.1} ms ({own:8.1} ms own) {m}",
                    d.as_secs_f64() * 1000.0
                );
            }
            println!("slowest units:");
            for (file, n, d) in &report.timings.slowest_units {
                println!("  {:8.1} ms {n:6} methods {file}", d.as_secs_f64() * 1000.0);
            }
            if share < 90.0 {
                failures.push(format!("{}: {share:.2}% at tier 1 or 2", path.display()));
            }
            // The per-method budget: reported only (a Phase 5 item).
            if let Some((m, d)) = report.timings.slowest.first() {
                let over = report
                    .methods()
                    .filter(|r| r.total_time() > Duration::from_millis(200))
                    .count();
                println!(
                    "per-method budget 200 ms (reported, not asserted; release build: {release}): \
                     slowest {:.1} ms ({m}), {over} methods over it",
                    d.as_secs_f64() * 1000.0
                );
            }
            backlog_counts(path, &report, &mut failures);
            if release && size > 100_000_000 && export_time > Duration::from_secs(60) {
                failures.push(format!(
                    "the export took {:.1} s",
                    export_time.as_secs_f64()
                ));
            }
            if Some(path) == smallest.as_ref() {
                let bad = compile(&report, scratch.path());
                if let (Some(bad), Some(base)) = (bad, baseline(path).and_then(|b| b.javac_files)) {
                    println!("backlog: javac files with errors {bad} (483f091: {base})");
                    if bad > base {
                        failures.push(format!(
                            "{}: {bad} files javac rejects, {base} at 483f091",
                            path.display()
                        ));
                    }
                }
            }
        }
        if !failures.is_empty() {
            println!("acceptance not met:\n  {}", failures.join("\n  "));
        }
        assert!(
            failures.is_empty() || !common::assert_thresholds(),
            "{failures:?}"
        );
    }

    /// The hink classes that showed three plan rules (`docs/DECOMPILE.md` §2, §9): R8
    /// renamed the constants of `androidx.lifecycle.g$c` (Lifecycle.State), which are named
    /// after the names their `<clinit>` creates them with; `r3.g3`, a constant body R8 moved
    /// out of the enum `r3.f3` and stripped of its annotations, is in the enum's unit; the
    /// anonymous class `androidx.activity.result.d$a`, whose type R8 gave fields of
    /// `androidx.fragment.app.z`, prints as a member class of `d`, which z names; a member
    /// class of `androidx.recyclerview.widget.m` prints the `compare(c, c)` its
    /// `Comparator<c>` requires instead of the erased form R8 kept; `r3.p0$e`, R8's ordinal
    /// switch-map holder with an `InnerClass` enum flag over an `Object` superclass, prints
    /// as an ordinary class.
    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_hink_r8_enums_and_named_anonymous_classes() {
        let Some(path) = dexrs_testkit::real_apks()
            .into_iter()
            .find(|p| p.to_string_lossy().contains("hink"))
        else {
            println!("skipped: DEXRS_APKS names no hink application");
            return;
        };
        let artifact = common::open(&path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, Some(common::embedded()));
        let opts = DecompileOptions::default();
        let plan = dexrs_decompile::plan(&program, &opts, &dexrs_decompile::Hooks::none());
        let s = program.symbols();
        let aliases = plan.aliases();
        for (field, name) in [
            ("c", "DESTROYED"),
            ("d", "INITIALIZED"),
            ("e", "CREATED"),
            ("f", "STARTED"),
            ("g", "RESUMED"),
        ] {
            let f = s
                .lookup_field_desc(&format!(
                    "Landroidx/lifecycle/g$c;->{field}:Landroidx/lifecycle/g$c;"
                ))
                .unwrap();
            assert_eq!(aliases.field_name(s, f), name);
        }
        let state = common::class_named(&program, "androidx/lifecycle/g$c");
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_of(state).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        let report = out.classes.iter().find(|c| c.class == state).unwrap();
        assert_eq!(report.fallback, None, "{}", out.text);
        assert!(out.text.contains("DESTROYED,"), "{}", out.text);
        let (f3, g3) = (
            common::class_named(&program, "r3/f3"),
            common::class_named(&program, "r3/g3"),
        );
        assert_eq!(plan.unit_of(g3), plan.unit_of(f3));
        let d = s.lookup_type("Landroidx/activity/result/d;").unwrap();
        // Its alias makes the anonymous class d$a, which androidx.fragment.app.z names, a
        // member of d.
        let anonymous =
            aliases.class_name(s, s.lookup_type("Landroidx/activity/result/d$a;").unwrap());
        assert_eq!(anonymous.nesting, dexrs_ast::ClassNesting::Member);
        assert_eq!(anonymous.outer, Some(d));
        let simple = anonymous.simple.into_owned();
        let z = common::class_named(&program, "androidx/fragment/app/z");
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_of(z).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        assert!(
            out.text
                .contains(&format!("androidx.activity.result.d.{simple} v")),
            "{}",
            out.text
        );
        // d's unit declares d$a as that member, never as a local class of the method that
        // creates it (whose captures a member cannot read).
        let da = common::class_named(&program, "androidx/activity/result/d$a");
        let d_id = program.class_id(d).unwrap();
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_of(d_id).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        let outer = out.ast.classes.iter().find(|c| c.id == d_id).unwrap();
        assert!(
            outer
                .members
                .iter()
                .any(|m| matches!(m, dexrs_ast::MemberAst::Class(x) if *x == da)),
            "{}",
            out.text
        );
        let local = out
            .ast
            .classes
            .iter()
            .flat_map(dexrs_ast::ClassAst::methods)
            .any(|m| {
                let mut hit = false;
                dexrs_idioms::walk::for_each_stmt(&m.body.stmts, &mut |st| {
                    hit |= matches!(st, dexrs_ast::Stmt::LocalClass(x) if *x == da);
                });
                hit
            });
        assert!(!local, "{}", out.text);
        // androidx.recyclerview.widget.m's member class implements Comparator<c> with only
        // the erased compare(Object, Object) R8 kept: it prints compare(c, c), whose bridge
        // javac regenerates (DECOMPILE §9).
        let sorted = common::class_named(&program, "androidx/recyclerview/widget/m");
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_of(sorted).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        assert!(
            out.text.contains("public final int compare(c "),
            "{}",
            out.text
        );
        assert!(!out.text.contains("int compare(Object"), "{}", out.text);
        // R8's ordinal switch-map holder r3.p0$e keeps its InnerClass enum flag over an
        // Object superclass: an ordinary class, no enum class-level fallback.
        let e = common::class_named(&program, "r3/p0$e");
        let out = dexrs_decompile::decompile_unit(
            &program,
            &plan,
            plan.unit_of(e).unwrap(),
            &opts,
            &dexrs_decompile::Hooks::none(),
        )
        .unwrap();
        let report = out.classes.iter().find(|c| c.class == e).unwrap();
        assert_eq!(report.fallback, None, "{}", out.text);
        assert!(!out.text.contains("enum e"), "{}", out.text);
    }

    /// The plan's inner-class table (`docs/DECOMPILE.md` §8) on each application: how many
    /// candidate member classes (named, not `static`, of a class, no interface, enum or
    /// annotation, with one synthetic instance field typed as the enclosing class) the table
    /// makes inner, and why it leaves the others out, by the first reason that applies: a
    /// constructor does not lift, the outer field is read in a class neither the class nor
    /// nested in it (R8 inlined code reading it elsewhere, hink's `a.b$b`), written outside
    /// the constructors, or stored past a branch or after the constructor call (straight
    /// entry code is all the table reads), or something else (the `MethodParameters` flags,
    /// a read not through `this`). hink's `androidx.appcompat.view.menu.c$a`, which the
    /// assessment found created from another unit, is in the table.
    #[test]
    #[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
    fn apk_inner_table() {
        use dexrs_ir::{Fuel, InvokeKind, InvokeTarget, Op, Terminator};
        use dexrs_model::{Enclosing, MethodId};

        for path in dexrs_testkit::real_apks() {
            println!("== {}", path.display());
            let artifact = common::open(&path);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let t = Instant::now();
            let plan = dexrs_decompile::plan(
                &program,
                &DecompileOptions::default(),
                &dexrs_decompile::Hooks::none(),
            );
            println!("plan {:.2}s", t.elapsed().as_secs_f64());
            let table = plan.inner_table().unwrap();
            let s = program.symbols();
            let lift =
                |m: MethodId| dexrs_lift::lift_method(&program, m, &mut Fuel::new(1 << 24)).ok();
            let (mut candidates, mut inner) = (0usize, 0usize);
            let mut omitted: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for def in program.classes() {
                let Some(decl) = program.class_decl(def.ty) else {
                    continue;
                };
                let Enclosing::Class(outer) = decl.enclosing else {
                    continue;
                };
                if !decl.nested
                    || decl.simple_name.is_none()
                    || decl.access.is_static()
                    || def.access.is_interface()
                    || def.access.is_enum()
                    || def.access.is_annotation()
                {
                    continue;
                }
                let fields: Vec<_> = def
                    .fields
                    .iter()
                    .filter(|f| !f.is_static && f.access.is_synthetic())
                    .filter(|f| s.get_field(f.id).is_some_and(|x| x.ty == outer))
                    .map(|f| f.id)
                    .collect();
                let [field] = fields.as_slice() else {
                    continue;
                };
                candidates += 1;
                if table.get(def.id).is_some() {
                    inner += 1;
                    continue;
                }
                let ctors: Vec<MethodId> = def
                    .methods
                    .iter()
                    .filter(|m| {
                        m.is_direct
                            && !m.access.is_static()
                            && s.get_method(m.id).and_then(|x| s.get_string(x.name))
                                == Some("<init>")
                    })
                    .map(|m| m.id)
                    .collect();
                let within = |c: dexrs_model::TypeId| {
                    let mut at = c;
                    for _ in 0..64 {
                        if at == def.ty {
                            return true;
                        }
                        at = match program.class_decl(at).map(|d| d.enclosing) {
                            Some(Enclosing::Class(o)) => o,
                            Some(Enclosing::Method(m)) => match s.get_method(m) {
                                Some(x) => x.class,
                                None => return false,
                            },
                            _ => return false,
                        };
                    }
                    false
                };
                let sites = program.xrefs_to_field(*field);
                let class_of = |m: MethodId| s.get_method(m).map(|x| x.class);
                let irs: Vec<_> = ctors.iter().map(|&m| lift(m)).collect();
                // Whether the entry code reaches the constructor call through jumps only.
                let straight = |ir: &dexrs_ir::MethodIr| {
                    let Some(this) = ir.params.first().copied() else {
                        return false;
                    };
                    let mut b = ir.blocks.first();
                    for _ in 0..64 {
                        let Some(block) = b else { return false };
                        let call = block.insts.iter().any(|id| {
                            ir.inst(*id).is_some_and(|i| {
                                matches!(&i.op, Op::Invoke {
                                    kind: InvokeKind::Direct,
                                    target: InvokeTarget::Method(t),
                                    args, ..
                                } if ir.operands_of(*args).first() == Some(&this)
                                    && s.get_method(*t).and_then(|x| s.get_string(x.name))
                                        == Some("<init>"))
                            })
                        });
                        if call {
                            return true;
                        }
                        let Terminator::Goto(next) = &block.term else {
                            return false;
                        };
                        b = ir.blocks.get(next.index());
                    }
                    false
                };
                let why = if ctors.is_empty() {
                    "no constructor"
                } else if irs.iter().any(Option::is_none) {
                    "a constructor does not lift"
                } else if sites.iter().any(|x| {
                    x.op.name().starts_with("iget")
                        && class_of(x.method).is_some_and(|c| !within(c))
                }) {
                    "outer field read outside the class"
                } else if sites
                    .iter()
                    .any(|x| x.op.name().starts_with("iput") && !ctors.contains(&x.method))
                {
                    "outer field written outside the constructors"
                } else if irs.iter().flatten().any(|ir| !straight(ir)) {
                    "a constructor branches before its constructor call"
                } else if ctors.iter().any(|&m| {
                    program
                        .method_decl(m)
                        .and_then(|d| d.parameters)
                        .is_some_and(|ps| ps.first().is_some_and(|p| p.access.bits() & 0x9000 == 0))
                }) {
                    "MethodParameters do not mark the outer parameter synthetic or mandated"
                } else if sites
                    .iter()
                    .filter(|x| x.op.name().starts_with("iget"))
                    .any(|x| lift(x.method).is_none())
                {
                    "a method reading the outer field does not lift"
                } else {
                    "other (a store after the call, a read not through this)"
                };
                omitted
                    .entry(why)
                    .or_default()
                    .push(common::binary(&program, def.ty));
            }
            println!(
                "inner table: {} classes; candidates {candidates}, inner {inner}, omitted {}",
                table.len(),
                candidates - inner
            );
            for (why, list) in &omitted {
                println!(
                    "  {:6} {why}: {}",
                    list.len(),
                    list.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                );
            }
            assert_eq!(table.len(), inner, "the table holds candidates only");
            // Top-level classes renamed although their names are valid: mostly the
            // obscured-package rule (DECOMPILE §7), plus qualified-name collisions.
            let renamed = plan
                .aliases()
                .classes()
                .filter(|(_, a)| {
                    a.nesting == dexrs_ast::ClassNesting::TopLevel
                        && a.renamed_from.as_deref().is_some_and(|r| {
                            let simple = r.rsplit('.').next().unwrap_or(r);
                            dexrs_ast::is_java_identifier(simple)
                                && !dexrs_ast::is_reserved_word(simple)
                        })
                })
                .count();
            println!("top-level classes renamed from valid names: {renamed}");
            if path.to_string_lossy().contains("hink") {
                let c = common::class_named(&program, "androidx/appcompat/view/menu/c$a");
                assert!(plan.inner(c).is_some(), "menu.c$a is inner");
            }
        }
    }

    /// Lists the classes printed through a class-level fallback (`docs/DECOMPILE.md` §11) by
    /// kind and by where the order of their constants or components came from, and checks
    /// every enum whose constants the fallback ordered by ordinal against an independent
    /// reading of its `<clinit>` bytecode ([`clinit_ordinals`]). An enum is comparable when
    /// that reading gives each printed constant a distinct ordinal; each must print in
    /// ascending ordinal order. Ordinal-ordered enums of which none is comparable count as
    /// a failure too: the check would otherwise pass without looking at anything
    /// (`.orchestration/phase3/user-bugs.md` entry 2 is such an enum, printed in DEX field
    /// order).
    fn class_fallbacks(
        program: &dexrs_model::Program<'_>,
        plan: &dexrs_idioms::Plan,
        pool: &rayon::ThreadPool,
        report: &dexrs_decompile::ExportReport,
        failures: &mut Vec<String>,
    ) {
        let mut counts: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        let mut ordinal: BTreeSet<ClassId> = BTreeSet::new();
        for c in report.units.iter().flat_map(|u| &u.classes) {
            if let Some(kind) = c.fallback {
                *counts
                    .entry((kind, c.fallback_order.unwrap_or("")))
                    .or_default() += 1;
                if kind == "enum" && c.fallback_order == Some("ordinal") {
                    ordinal.insert(c.class);
                }
            }
        }
        let total: usize = counts.values().sum();
        println!("class-level fallbacks: {total} classes");
        for ((kind, order), n) in &counts {
            println!("  {n:7} {kind}, order from {order}");
        }
        if ordinal.is_empty() {
            return;
        }
        // The printed constants of each, from its unit decompiled again.
        let units: BTreeSet<dexrs_idioms::UnitId> =
            ordinal.iter().filter_map(|&c| plan.unit_of(c)).collect();
        let units: Vec<dexrs_idioms::UnitId> = units.into_iter().collect();
        let opts = DecompileOptions::default();
        let s = program.symbols();
        let name = |f| {
            s.get_field(f)
                .and_then(|x| s.get_string(x.name))
                .unwrap_or("")
                .to_owned()
        };
        let printed: Vec<(ClassId, Vec<String>)> = pool.install(|| {
            units
                .par_iter()
                .flat_map_iter(|&u| {
                    let out = dexrs_decompile::decompile_unit(
                        program,
                        plan,
                        u,
                        &opts,
                        &dexrs_decompile::Hooks::none(),
                    )
                    .unwrap();
                    out.ast
                        .classes
                        .into_iter()
                        .filter(|k| ordinal.contains(&k.id))
                        .map(|k| {
                            (
                                k.id,
                                k.enum_constants.iter().map(|e| name(e.field)).collect(),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        });
        let (mut comparable, mut reordered) = (0usize, 0usize);
        for (c, names) in &printed {
            let Some(ords) = clinit_ordinals(program, *c) else {
                continue;
            };
            let Some(got) = names
                .iter()
                .map(|n| ords.get(n).copied())
                .collect::<Option<Vec<i64>>>()
            else {
                continue;
            };
            if got.iter().collect::<BTreeSet<_>>().len() != got.len() || got.is_empty() {
                continue;
            }
            comparable += 1;
            let mut by_name = names.clone();
            by_name.sort();
            if by_name != *names {
                reordered += 1;
            }
            if !got.windows(2).all(|w| w.first() < w.last()) {
                let class = program
                    .get_class_by_id(*c)
                    .map_or(String::new(), |d| s.type_desc(d.ty).to_owned());
                failures.push(format!(
                    "{class}: constants {names:?} print out of ordinal order ({got:?})"
                ));
            }
        }
        println!(
            "ordinal cross-check: {comparable} of {} ordinal-ordered fallback enums comparable, \
             {reordered} of them not in name order",
            ordinal.len()
        );
        if comparable == 0 {
            failures.push(format!(
                "none of the {} ordinal-ordered fallback enums could be checked",
                ordinal.len()
            ));
        }
    }

    /// The ordinal `<clinit>` of enum `c` passes for each constant, by the constant field's
    /// name, read from the bytecode alone, in one linear pass that tracks constants, moves
    /// and fresh instances in registers: `new-instance vX` initialised by
    /// `invoke-direct {vX, name, ordinal, ..}` of a constructor whose parameters start with
    /// `(String, int)`, then `sput-object vX` into a field of the enum. Constants built any
    /// other way (R8's constructors that pass a constant ordinal on) are not read.
    fn clinit_ordinals(
        program: &dexrs_model::Program<'_>,
        c: ClassId,
    ) -> Option<BTreeMap<String, i64>> {
        #[derive(Clone, Copy)]
        enum Reg {
            Int(i64),
            Fresh(u32),
            Other,
        }
        let s = program.symbols();
        let def = program.get_class_by_id(c)?;
        let dex = program.get_dex(def.dex)?;
        let clinit = def
            .methods
            .iter()
            .find(|m| s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<clinit>"))?;
        let code = dex.code(clinit.code?).ok()?;
        let enum_desc = s.type_desc(def.ty).to_owned();
        let desc = |t| {
            dex.type_desc(t)
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let mut regs: BTreeMap<u16, Reg> = BTreeMap::new();
        let mut fresh: BTreeMap<u32, i64> = BTreeMap::new();
        let mut next = 0u32;
        let mut out = BTreeMap::new();
        for insn in dexrs_insn::insns(code.insns) {
            let insn = insn.ok()?;
            if insn.is_payload() {
                continue;
            }
            match insn.name() {
                "const/4" | "const/16" | "const" | "const/high16" => {
                    regs.insert(insn.va(), Reg::Int(insn.literal()));
                }
                "move" | "move/from16" | "move/16" | "move-object" | "move-object/from16"
                | "move-object/16" => {
                    let v = regs.get(&insn.vb()).copied().unwrap_or(Reg::Other);
                    regs.insert(insn.va(), v);
                }
                "new-instance" => {
                    regs.insert(insn.va(), Reg::Fresh(next));
                    next += 1;
                }
                "invoke-direct" | "invoke-direct/range" => {
                    let args: Vec<u16> = insn.arg_regs().collect();
                    let Some((dexrs_insn::RefKind::Method, idx)) = insn.index() else {
                        continue;
                    };
                    let m = dex.method(dexrs_format::MethodIdx(idx)).ok()?;
                    let proto = dex.proto(m.proto).ok()?;
                    let params: Vec<String> = proto.params.iter().map(desc).collect();
                    let is_init = dex.string(m.name).ok()?.to_string_lossy() == "<init>";
                    if is_init
                        && params.first().map(String::as_str) == Some("Ljava/lang/String;")
                        && params.get(1).map(String::as_str) == Some("I")
                    {
                        let recv = args.first().and_then(|r| regs.get(r));
                        let ord = args.get(2).and_then(|r| regs.get(r));
                        if let (Some(Reg::Fresh(k)), Some(Reg::Int(o))) = (recv, ord) {
                            fresh.insert(*k, *o);
                        }
                    }
                }
                "sput-object" => {
                    let Some((dexrs_insn::RefKind::Field, idx)) = insn.index() else {
                        continue;
                    };
                    let f = dex.field(dexrs_format::FieldIdx(idx)).ok()?;
                    if desc(f.class) != enum_desc {
                        continue;
                    }
                    if let Some(Reg::Fresh(k)) = regs.get(&insn.va()) {
                        if let Some(o) = fresh.get(k) {
                            let n = dex.string(f.name).ok()?.to_string_lossy().into_owned();
                            out.insert(n, *o);
                        }
                    }
                }
                _ => {
                    if insn.flags().contains(dexrs_insn::Flags::SETS_REGISTER) {
                        regs.insert(insn.va(), Reg::Other);
                    }
                }
            }
        }
        Some(out)
    }

    /// The counts the Phase 3 backlog tracks for one application at `483f091`
    /// (`.orchestration/phase3/backlog.md`, the Phase 3 final gate).
    struct Baseline {
        /// Methods stubbed for a constructor without a constructor call.
        no_ctor_call: usize,
        /// Enum class-level fallbacks.
        enum_fallbacks: usize,
        /// Methods stubbed with the reason `types`.
        types: usize,
        /// Methods stubbed with the reason `irreducible`.
        irreducible: usize,
        /// Files javac rejects (hink only).
        javac_files: Option<usize>,
    }

    /// The baseline of the application at `path`, by its file name.
    fn baseline(path: &std::path::Path) -> Option<Baseline> {
        let name = path.file_name()?.to_str()?;
        if name.contains("hink") {
            Some(Baseline {
                no_ctor_call: 44,
                enum_fallbacks: 12,
                types: 0,
                irreducible: 1,
                javac_files: Some(177),
            })
        } else if name.contains("mobywatel") {
            Some(Baseline {
                no_ctor_call: 175,
                enum_fallbacks: 15,
                types: 37,
                irreducible: 15,
                javac_files: None,
            })
        } else {
            None
        }
    }

    /// Reports the backlog's counts of the export next to their baseline; one above it is a
    /// failure.
    fn backlog_counts(
        path: &std::path::Path,
        report: &dexrs_decompile::ExportReport,
        failures: &mut Vec<String>,
    ) {
        let printed = || {
            report
                .methods()
                .filter(|m| m.has_code && m.hidden.is_none())
        };
        let no_ctor_call = printed()
            .filter(|m| {
                m.details
                    .iter()
                    .any(|d| d.contains("constructor without a constructor call"))
            })
            .count();
        let types = printed()
            .filter(|m| m.reasons.iter().any(|r| r == "types"))
            .count();
        let irreducible = printed()
            .filter(|m| m.reasons.iter().any(|r| r.contains("irreducible")))
            .count();
        let enum_fallbacks = report
            .units
            .iter()
            .flat_map(|u| &u.classes)
            .filter(|c| c.fallback == Some("enum"))
            .count();
        let base = baseline(path);
        let rows = [
            (
                "constructor without a constructor call",
                no_ctor_call,
                base.as_ref().map(|b| b.no_ctor_call),
            ),
            (
                "enum class-level fallbacks",
                enum_fallbacks,
                base.as_ref().map(|b| b.enum_fallbacks),
            ),
            ("types", types, base.as_ref().map(|b| b.types)),
            (
                "irreducible",
                irreducible,
                base.as_ref().map(|b| b.irreducible),
            ),
        ];
        for (what, now, then) in rows {
            match then {
                Some(then) => {
                    println!("backlog: {what} {now} (483f091: {then})");
                    if now > then {
                        failures.push(format!(
                            "{}: {what} {now}, {then} at 483f091",
                            path.display()
                        ));
                    }
                }
                None => println!("backlog: {what} {now}"),
            }
        }
    }

    /// Compiles an application's export once with the §13.2 command and reports the rate;
    /// the number of files with errors, `None` without the oracle's inputs.
    fn compile(report: &dexrs_decompile::ExportReport, dir: &std::path::Path) -> Option<usize> {
        let inputs = oracle::inputs("apk_decompile_real_applications (javac)")?;
        let sources: Vec<JsonValue> = report
            .units
            .iter()
            .map(|u| JsonValue::str(&dir.join(&u.path).display().to_string()))
            .collect();
        let t = Instant::now();
        let r = inputs
            .jc
            .run_with_timeout(
                "compile",
                &JsonValue::object([
                    ("sources", JsonValue::Array(sources)),
                    // Java 25 when a unit prints a flexible constructor body (JEP 513).
                    (
                        "flags",
                        JsonValue::strs(if report.units.iter().any(|u| u.java25) {
                            &["--release", "25"][..]
                        } else {
                            &[][..]
                        }),
                    ),
                    (
                        "classpath",
                        JsonValue::Array(vec![JsonValue::str(
                            &inputs.android_jar.display().to_string(),
                        )]),
                    ),
                    (
                        "output",
                        JsonValue::str(&dir.join("javac-out").display().to_string()),
                    ),
                ]),
                Duration::from_secs(3600),
            )
            .unwrap();
        let mut codes: BTreeMap<String, usize> = BTreeMap::new();
        let mut bad_files: BTreeMap<String, usize> = BTreeMap::new();
        let mut places: BTreeMap<String, Vec<oracle::Place>> = BTreeMap::new();
        let mut files: BTreeMap<String, (dexrs_ast::SourceMap, Vec<u16>)> = BTreeMap::new();
        let mut java_members = 0;
        for d in r
            .get("diagnostics")
            .map(JsonValue::items)
            .unwrap_or_default()
        {
            if d.get("kind").and_then(JsonValue::as_string).as_deref() != Some("ERROR") {
                continue;
            }
            let code = d
                .get("code")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            let msg = d
                .get("message")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            if code.contains("cant.resolve") && msg.contains("java.") {
                java_members += 1;
            }
            *codes.entry(code).or_default() += 1;
            let source = d
                .get("source")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            *bad_files.entry(source.clone()).or_default() += 1;
            let pos = d
                .get("position")
                .and_then(JsonValue::as_u64)
                .or_else(|| d.get("start").and_then(JsonValue::as_u64));
            let (map, text) = files.entry(source.clone()).or_insert_with(|| {
                let text = std::fs::read_to_string(&source).unwrap_or_default();
                let map = oracle::read_map(std::path::Path::new(&format!("{source}.map")));
                (map, oracle::utf16(&text))
            });
            let place = oracle::place(map, text, pos);
            places.entry(source).or_default().push(place);
        }
        // One round of the §13.2 attribution: a method recompiles when it is in the
        // denominator, at tier 1 or 2, with no error attributed to it, in a unit without
        // class-level errors.
        let (mut ok, mut den) = (0usize, 0usize);
        for u in &report.units {
            let unit_places = places
                .get(&dir.join(&u.path).display().to_string())
                .cloned()
                .unwrap_or_default();
            let class_level = unit_places
                .iter()
                .any(|p| !matches!(p, oracle::Place::Method(_)));
            for m in u
                .methods
                .iter()
                .filter(|m| m.in_denominator() && m.hidden.is_none())
            {
                den += 1;
                let attributed = unit_places.contains(&oracle::Place::Method(m.method));
                if !class_level && !attributed && m.tier <= dexrs_ast::Tier::Statement {
                    ok += 1;
                }
            }
        }
        println!(
            "javac ({:.1}s): {} files with errors of {}; methods in error-free files at tier 1 or 2: \
             {ok}/{den} ({:.1}%); errors on java.* members absent from release 17: {java_members}",
            t.elapsed().as_secs_f64(),
            bad_files.len(),
            report.units.len(),
            oracle::pct(ok, den)
        );
        let mut codes: Vec<(String, usize)> = codes.into_iter().collect();
        codes.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (c, n) in codes.iter().take(40) {
            println!("  {n:7} {c}");
        }
        Some(bad_files.len())
    }
}
