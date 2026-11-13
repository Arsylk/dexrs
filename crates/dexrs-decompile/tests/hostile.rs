//! Generated hostile inputs (`docs/DECOMPILE.md` §1: every stage is bounded): shapes that
//! made the plan or a unit's finish exponential or quadratic (among them a program
//! repackaged into one package), each built with smali at test
//! time and run against a time bound far above what linear work needs and far below what
//! the old behaviour took. The bounds are for a debug build on a loaded machine; the
//! measured times are printed. The class-level fallback's order analyses (§11) are among
//! them: an enum `<clinit>` storing its values array many times, many enums naming one
//! large constructor of another class, a `this(..)` cycle between enum constructors, and
//! a record whose `toString` names many fields.

mod common;

#[allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::format_push_string,
    reason = "test output and failures are the test's"
)]
mod tests {
    use std::fmt::Write as _;
    use std::time::{Duration, Instant};

    use dexrs_decompile::{DecompileOptions, UnitOutput, decompile_unit};
    use dexrs_idioms::Plan;
    use dexrs_model::Program;

    use super::common;

    /// Runs `f` on the program (without a framework) and plan of the generated `classes`,
    /// with the time `plan()` took; nothing when smali cannot run.
    fn with_generated(
        name: &str,
        classes: &[(String, String)],
        f: impl FnOnce(&Program<'_>, &Plan, Duration),
    ) {
        with_generated_on(name, classes, false, f);
    }

    /// [`with_generated`], with the embedded framework when `framework`.
    fn with_generated_on(
        name: &str,
        classes: &[(String, String)],
        framework: bool,
        f: impl FnOnce(&Program<'_>, &Plan, Duration),
    ) {
        with_generated_opts(name, classes, framework, &DecompileOptions::default(), f);
    }

    /// [`with_generated_on`], planned with `opts`.
    fn with_generated_opts(
        name: &str,
        classes: &[(String, String)],
        framework: bool,
        opts: &DecompileOptions,
        f: impl FnOnce(&Program<'_>, &Plan, Duration),
    ) {
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, framework.then(common::embedded));
        let start = Instant::now();
        let plan = dexrs_decompile::plan(&program, opts, &dexrs_decompile::Hooks::none());
        let t = start.elapsed();
        println!(
            "{name}: {} classes, plan {:.2} s",
            program.class_count(),
            t.as_secs_f64()
        );
        f(&program, &plan, t);
    }

    fn class(name: &str, body: &str) -> (String, String) {
        (format!("{}.smali", name.replace('/', "_")), body.to_owned())
    }

    #[test]
    fn a_thrown_value_merged_through_many_phis_is_summarised_once() {
        // 16 switches in a row, each with 6 cases of which 5 keep v0 and one assigns a new
        // Exception, all meeting in one block: v0 is a phi of phis whose operand lists
        // repeat the previous phi, 5^16 paths for a walk without a visited set.
        let mut m = String::from(
            ".class public Lh/P;\n.super Ljava/lang/Object;\n\n\
             .method public static f(I)V\n    .registers 2\n\
             new-instance v0, Ljava/lang/Exception;\n\
             invoke-direct {v0}, Ljava/lang/Exception;-><init>()V\n",
        );
        let mut tables = String::new();
        for level in 0..16 {
            let _ = write!(m, "    packed-switch p0, :sw{level}\n    goto :m{level}\n");
            for k in 0..5 {
                let _ = write!(m, "    :c{level}_{k}\n    goto :m{level}\n");
            }
            let _ = write!(
                m,
                "    :c{level}_5\n    new-instance v0, Ljava/lang/Exception;\n    \
                 invoke-direct {{v0}}, Ljava/lang/Exception;-><init>()V\n    goto :m{level}\n    \
                 :m{level}\n"
            );
            let _ = write!(tables, "    :sw{level}\n    .packed-switch 0x0\n");
            for k in 0..6 {
                let _ = writeln!(tables, "        :c{level}_{k}");
            }
            tables.push_str("    .end packed-switch\n");
        }
        m.push_str("    throw v0\n");
        m.push_str(&tables);
        m.push_str(".end method\n");
        with_generated_on("phis", &[class("h/P", &m)], true, |program, plan, t| {
            let f = program
                .symbols()
                .lookup_method_desc("Lh/P;->f(I)V")
                .unwrap();
            let throws = plan.throws(f).unwrap();
            let exception = program
                .symbols()
                .lookup_type("Ljava/lang/Exception;")
                .unwrap();
            assert_eq!(&*throws.printed, &[exception]);
            assert!(t < Duration::from_secs(20), "plan took {t:?}");
        });
    }

    #[test]
    fn inherited_names_are_not_stored_per_class() {
        // An interface with N fields named like the N classes that implement it: every
        // class sees N inherited names that could obscure a class.
        const N: usize = 2000;
        let mut classes = Vec::new();
        let mut i =
            String::from(".class public interface abstract Lh/I;\n.super Ljava/lang/Object;\n");
        for j in 0..N {
            let _ = writeln!(i, ".field public static final a{j}:Lh/I;");
        }
        classes.push(class("h/I", &i));
        for j in 0..N {
            classes.push(class(
                &format!("h/a{j}"),
                &format!(".class public Lh/a{j};\n.super Ljava/lang/Object;\n.implements Lh/I;\n"),
            ));
        }
        with_generated("names", &classes, |program, plan, t| {
            let s = program.symbols();
            let a1 = s.lookup_type("Lh/a1;").unwrap();
            assert!(
                !plan.env().has_field(a1, "a0"),
                "the plan stores no inherited name"
            );
            let start = Instant::now();
            let out = decompile_unit(
                program,
                plan,
                plan.unit_of(program.class_id(a1).unwrap()).unwrap(),
                &DecompileOptions::default(),
                &dexrs_decompile::Hooks::none(),
            )
            .unwrap();
            println!("names: one unit {:.3} s", start.elapsed().as_secs_f64());
            assert!(out.text.contains("class a1 implements I"), "{}", out.text);
            assert!(t < Duration::from_secs(30), "plan took {t:?}");
        });
    }

    /// `n` classes in the unnamed package (R8's `-repackageclasses ''`), each with one empty
    /// static method.
    fn one_package(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|i| {
                let c = format!(
                    ".class public LX{i};\n.super Ljava/lang/Object;\n\n\
                     .method public static m()V\n    .registers 0\n    return-void\n.end method\n"
                );
                class(&format!("X{i}"), &c)
            })
            .collect()
    }

    #[test]
    fn a_program_in_one_package_is_planned_in_linear_time() {
        // The obscured-package rule copied the top-level type names of a unit's package for
        // every unit referencing another package: quadratic in the size of one package, a
        // release build took 1.5-2.4 s at 16,000 classes and 8-10 s at 32,000.
        // Quadratic, a debug build took 2.5 s at 16,000 classes and 9 s at 32,000.
        let mut times = Vec::new();
        for n in [16_000, 32_000] {
            let tag = format!("one-package-{n}");
            with_generated(&tag, &one_package(n), |_, plan, t| {
                assert_eq!(plan.units().len(), n);
                times.push(t);
            });
        }
        if let [small, large] = times[..] {
            assert!(
                large < small.saturating_mul(5) / 2 + Duration::from_secs(1),
                "plan took {small:?} for 16,000 classes and {large:?} for 32,000"
            );
        }
    }

    /// `--rename-short` on.
    fn rename_short() -> DecompileOptions {
        DecompileOptions {
            rename_short: true,
            ..DecompileOptions::default()
        }
    }

    /// An interface `q/I` declaring `a()V` and `n` classes implementing it: one override
    /// group of `n + 1` short-named methods.
    fn one_group(n: usize) -> Vec<(String, String)> {
        let mut out = vec![class(
            "q/I",
            ".class public abstract interface Lq/I;\n.super Ljava/lang/Object;\n\n\
             .method public abstract a()V\n.end method\n",
        )];
        out.extend((0..n).map(|i| {
            let c = format!(
                ".class public Lq/Impl{i};\n.super Ljava/lang/Object;\n.implements Lq/I;\n\n\
                 .method public a()V\n    .registers 1\n    return-void\n.end method\n"
            );
            class(&format!("q/Impl{i}"), &c)
        }));
        out
    }

    #[test]
    fn a_large_override_group_under_rename_short_is_decided_once() {
        // `--rename-short` checked the whole group once for every short method of it:
        // quadratic in the group's size, a release build took 0.60 s at 8,000 implementors
        // and 14.45 s at 32,000 (0.06 s and 0.46 s without the option).
        let mut times = Vec::new();
        for n in [8_000, 16_000] {
            let tag = format!("one-group-{n}");
            with_generated_opts(&tag, &one_group(n), false, &rename_short(), |p, plan, t| {
                let s = p.symbols();
                let a = s.lookup_method_desc("Lq/I;->a()V").unwrap();
                let last = s
                    .lookup_method_desc(&format!("Lq/Impl{};->a()V", n - 1))
                    .unwrap();
                let name = plan.aliases().method_name(s, a).to_owned();
                assert!(name.starts_with('m') && name.len() > 1, "{name}");
                assert_eq!(plan.aliases().method_name(s, last), name, "one group");
                times.push(t);
            });
        }
        if let [small, large] = times[..] {
            assert!(
                large < small.saturating_mul(5) / 2 + Duration::from_secs(1),
                "plan took {small:?} for 8,000 implementors and {large:?} for 16,000"
            );
        }
    }

    /// One class `q/Many` with `n` instance fields, each named with 71 characters (longer
    /// than `--rename-short` keeps), and an empty class `q/Other`.
    fn long_fields(n: usize) -> Vec<(String, String)> {
        let mut c = String::from(".class public Lq/Many;\n.super Ljava/lang/Object;\n\n");
        for i in 0..n {
            writeln!(c, ".field public f{i:070}:I").unwrap();
        }
        vec![
            class("q/Many", &c),
            class(
                "q/Other",
                ".class public Lq/Other;\n.super Ljava/lang/Object;\n",
            ),
        ]
    }

    #[test]
    fn a_class_with_many_long_field_names_is_renamed_in_linear_time() {
        // `--rename-short` looked each field's declaration up in its class's list: quadratic
        // in a class's field count, a release build spent 44 ms at 16,000 fields and 209 ms
        // at 32,000 on it, a debug build planned 16,000 in 0.87 s and 32,000 in 2.16 s.
        // Three times the fields may take three times as long, not nine.
        let mut times = Vec::new();
        for n in [16_000, 48_000] {
            let tag = format!("long-fields-{n}");
            with_generated_opts(
                &tag,
                &long_fields(n),
                false,
                &rename_short(),
                |p, plan, t| {
                    let s = p.symbols();
                    let many = s.lookup_type("Lq/Many;").unwrap();
                    let int = s.lookup_type("I").unwrap();
                    let f = s
                        .lookup_field(many, &format!("f{:070}", n - 1), int)
                        .unwrap();
                    assert_eq!(plan.aliases().field_name(s, f), format!("f{}", f.0));
                    times.push(t);
                },
            );
        }
        if let [small, large] = times[..] {
            assert!(
                large < small.saturating_mul(4) + Duration::from_secs(1),
                "plan took {small:?} for 16,000 fields and {large:?} for 48,000"
            );
        }
    }

    /// A superclass chain of `n` classes `q/Cls0` (extending `java.lang.Object`) to
    /// `q/Cls<n-1>`, each declaring one instance field `a` (shorter than `--rename-short`
    /// keeps), with `q/Cls<n/2>` implementing `java.io.Serializable`, so that the fields
    /// from it up the chain's subclasses keep their names; and `q/Other` with a field of type
    /// `java.io.Serializable`.
    fn serializable_chain(n: usize) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = (0..n)
            .map(|i| {
                let sup = match i {
                    0 => "Ljava/lang/Object;".to_owned(),
                    _ => format!("Lq/Cls{};", i - 1),
                };
                let implements = if i == n / 2 {
                    ".implements Ljava/io/Serializable;\n"
                } else {
                    ""
                };
                let c = format!(
                    ".class public Lq/Cls{i};\n.super {sup}\n{implements}\n.field public a:I\n"
                );
                class(&format!("q/Cls{i}"), &c)
            })
            .collect();
        out.push(class(
            "q/Other",
            ".class public Lq/Other;\n.super Ljava/lang/Object;\n\n\
             .field public s:Ljava/io/Serializable;\n",
        ));
        out
    }

    #[test]
    fn a_deep_superclass_chain_is_checked_for_serializable_in_linear_time() {
        // `--rename-short` asked for every class with a short field whether it is
        // serializable by walking its whole superclass chain and reading every class's
        // declaration on it: quadratic in the chain's length, a debug build planned a chain
        // of 10,000 classes in 43.5 s and 30,000 in 364.3 s (a release build 3.05 s and 44.62 s
        // at 10,000 and 40,000, against 0.38 s and 1.71 s without the option). The plan
        // without the option is itself more than linear in the chain's length in a debug
        // build, so the option's cost is bounded against it on the same input: at most as
        // much again and a second, each the faster of two runs, taken in turn.
        const N: usize = 6_000;
        let Some((_scratch, dex)) =
            common::smali::assemble("serializable-chain", &serializable_chain(N))
        else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, None);
        let hooks = dexrs_decompile::Hooks::none();
        // The plans run on threads of their own: a deep chain keeps the plan's parallel
        // stages busy for seconds on every thread they have, which on rayon's global pool
        // would hold up the timed plans of the tests running beside this one.
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        let (without, with, plan) = pool.install(|| {
            let (mut without, mut with) = (Duration::MAX, Duration::MAX);
            let mut plan = None;
            for _ in 0..2 {
                let start = Instant::now();
                let _ = dexrs_decompile::plan(&program, &DecompileOptions::default(), &hooks);
                without = without.min(start.elapsed());
                let start = Instant::now();
                plan = Some(dexrs_decompile::plan(&program, &rename_short(), &hooks));
                with = with.min(start.elapsed());
            }
            (without, with, plan.unwrap())
        });
        println!(
            "serializable-chain: {N} classes, plan {:.2} s, {:.2} s with --rename-short",
            without.as_secs_f64(),
            with.as_secs_f64()
        );
        let s = program.symbols();
        let int = s.lookup_type("I").unwrap();
        let field = |i: usize| {
            let ty = s.lookup_type(&format!("Lq/Cls{i};")).unwrap();
            let f = s.lookup_field(ty, "a", int).unwrap();
            (f, plan.aliases().field_name(s, f).to_owned())
        };
        // Serializable from `Cls<N/2>` on: its own interface or a superclass's.
        for i in [N / 2, N / 2 + 1, N - 1] {
            assert_eq!(field(i).1, "a", "q.Cls{i} is serializable");
        }
        for i in [0, 1, N / 2 - 1] {
            let (f, name) = field(i);
            assert_eq!(name, format!("f{}", f.0), "q.Cls{i} is not serializable");
        }
        assert!(
            with < without.saturating_mul(2) + Duration::from_secs(1),
            "plan took {without:?} and {with:?} with --rename-short"
        );
    }

    /// One record class `q/R` with `n` instance fields `f<i>` and `n` methods without
    /// parameters, every name 71 characters long (longer than `--rename-short` keeps): for
    /// an even `i` the method is named like field `f<i>` (a component's accessor), for an
    /// odd one `m<i>`; and an empty class `q/Other`.
    fn record_members(n: usize) -> Vec<(String, String)> {
        let mut c = String::from(".class public final Lq/R;\n.super Ljava/lang/Record;\n\n");
        for i in 0..n {
            writeln!(c, ".field private final f{i:070}:I").unwrap();
        }
        for i in 0..n {
            let name = if i % 2 == 0 {
                format!("f{i:070}")
            } else {
                format!("m{i:070}")
            };
            write!(
                c,
                "\n.method public {name}()V\n    .registers 1\n    return-void\n.end method\n"
            )
            .unwrap();
        }
        vec![
            class("q/R", &c),
            class(
                "q/Other",
                ".class public Lq/Other;\n.super Ljava/lang/Object;\n",
            ),
        ]
    }

    #[test]
    fn a_record_with_many_long_member_names_is_renamed_in_linear_time() {
        // `--rename-short` looked for a record field named like each short-named method of
        // the record by scanning the record's fields: quadratic in the record's size, a
        // release build planned 16,000 fields and methods in 1.00 s and 64,000 in 15.68 s
        // (0.07 s and 0.18 s without the option). Three times the members may take four
        // times as long, not nine.
        let mut times = Vec::new();
        for n in [16_000, 48_000] {
            let tag = format!("record-members-{n}");
            with_generated_opts(
                &tag,
                &record_members(n),
                false,
                &rename_short(),
                |p, plan, t| {
                    let s = p.symbols();
                    let method = |name: &str| {
                        let m = s.lookup_method_desc(&format!("Lq/R;->{name}()V")).unwrap();
                        (m, plan.aliases().method_name(s, m).to_owned())
                    };
                    for i in [0, n - 2] {
                        let name = format!("f{i:070}");
                        assert_eq!(method(&name).1, name, "a component's accessor");
                    }
                    for i in [1, n - 1] {
                        let (m, name) = method(&format!("m{i:070}"));
                        assert_eq!(name, format!("m{}", m.0), "no component's accessor");
                    }
                    times.push(t);
                },
            );
        }
        if let [small, large] = times[..] {
            assert!(
                large < small.saturating_mul(4) + Duration::from_secs(1),
                "plan took {small:?} for 16,000 members and {large:?} for 48,000"
            );
        }
    }

    /// A chain of `n` classes, each nested in the previous through `EnclosingClass`.
    fn nested_chain(n: usize) -> Vec<(String, String)> {
        (0..n)
            .map(|i| {
                let mut c = format!(".class public Lh/C{i:06};\n.super Ljava/lang/Object;\n");
                if i > 0 {
                    let outer = i - 1;
                    let _ = write!(
                        c,
                        ".annotation system Ldalvik/annotation/EnclosingClass;\n    \
                         value = Lh/C{outer:06};\n.end annotation\n\
                         .annotation system Ldalvik/annotation/InnerClass;\n    \
                         accessFlags = 0x9\n    name = \"C{i:06}\"\n.end annotation\n"
                    );
                }
                class(&format!("h/C{i:06}"), &c)
            })
            .collect()
    }

    #[test]
    fn a_deep_nesting_chain_costs_linear_time() {
        // Quadratic, the plan took 37-50 s in a release build at the larger size.
        for n in [16000, 2000] {
            let tag = format!("nesting-{n}");
            with_generated(&tag, &nested_chain(n), |program, plan, t| {
                assert_eq!(plan.units().len(), 1);
                let s = program.symbols();
                // Every class keeps its own name: none repeats an enclosing class's.
                let last = s.lookup_type(&format!("Lh/C{:06};", n - 1)).unwrap();
                assert_eq!(
                    plan.aliases().class_name(s, last).simple,
                    format!("C{:06}", n - 1)
                );
                assert!(t < Duration::from_secs(30), "{tag}: plan took {t:?}");
                if n > 2000 {
                    return;
                }
                let start = Instant::now();
                let id = plan.unit_ids().next().unwrap();
                let out = decompile_unit(
                    program,
                    plan,
                    id,
                    &DecompileOptions::default(),
                    &dexrs_decompile::Hooks::none(),
                )
                .unwrap();
                let u = start.elapsed();
                println!("{tag}: the unit {:.2} s", u.as_secs_f64());
                assert!(!out.text.is_empty());
                assert!(u < Duration::from_secs(60), "{tag}: the unit took {u:?}");
            });
        }
    }

    /// Rule (2)'s chain: a non-synthetic class referring to `n` synthetic classes, each of
    /// which the next refers to too; numbered against the order of joining when `reverse`.
    fn synthetic_chain(n: usize, reverse: bool) -> Vec<(String, String)> {
        let name = |i: usize| {
            if reverse {
                format!("S{:06}", n - 1 - i)
            } else {
                format!("S{i:06}")
            }
        };
        let mut a = String::from(".class public Lh/A;\n.super Ljava/lang/Object;\n");
        for i in 0..n {
            let _ = writeln!(a, ".field public static f{i}:Lh/{};", name(i));
        }
        let mut out = vec![class("h/A", &a)];
        for i in 0..n {
            let mut c = format!(
                ".class final synthetic Lh/{};\n.super Ljava/lang/Object;\n",
                name(i)
            );
            // S(i) refers to S(i-1).
            if i > 0 {
                let _ = writeln!(c, ".field public static p:Lh/{};", name(i - 1));
            }
            out.push(class(&format!("h/{}", name(i)), &c));
        }
        out
    }

    #[test]
    fn a_chain_of_synthetic_classes_joins_in_linear_time() {
        // In id order one class joined per pass: quadratic, about 8 s in a release build
        // at the larger size.
        for (n, reverse) in [(32000, false), (4000, false), (4000, true)] {
            let tag = format!("synthetic-{n}{}", if reverse { "-reverse" } else { "" });
            with_generated(&tag, &synthetic_chain(n, reverse), |program, plan, t| {
                // Every synthetic class is referred to from A's unit only, once its
                // successor joined: one unit.
                assert_eq!(plan.units().len(), 1, "{tag}");
                assert!(t < Duration::from_secs(30), "{tag}: plan took {t:?}");
                if n > 4000 {
                    return;
                }
                let start = Instant::now();
                let id = plan.unit_ids().next().unwrap();
                let out = decompile_unit(
                    program,
                    plan,
                    id,
                    &DecompileOptions::default(),
                    &dexrs_decompile::Hooks::none(),
                )
                .unwrap();
                let u = start.elapsed();
                println!(
                    "{tag}: the unit of {} classes {:.2} s",
                    out.classes.len(),
                    u.as_secs_f64()
                );
                assert_eq!(out.classes.len(), n + 1);
                assert!(u < Duration::from_secs(60), "{tag}: the unit took {u:?}");
            });
        }
    }

    /// The unit of class `desc` (a descriptor), decompiled, with the time it took.
    fn unit_of(program: &Program<'_>, plan: &Plan, desc: &str) -> (UnitOutput, Duration) {
        unit_forced(program, plan, desc, false)
    }

    /// [`unit_of`], with the class's constructors forced to the bytecode tier when
    /// `force_ctors` (so that the enums pass leaves the class to the class-level fallback).
    fn unit_forced(
        program: &Program<'_>,
        plan: &Plan,
        desc: &str,
        force_ctors: bool,
    ) -> (UnitOutput, Duration) {
        let s = program.symbols();
        let ty = s.lookup_type(desc).unwrap();
        let c = program.class_id(ty).unwrap();
        let id = plan.unit_of(c).unwrap();
        let mut opts = DecompileOptions::default();
        if force_ctors {
            opts.force_fallback = program
                .get_class_by_id(c)
                .unwrap()
                .methods
                .iter()
                .map(|m| m.id)
                .filter(|&m| {
                    s.get_method(m)
                        .and_then(|x| s.get_string(x.name))
                        .is_some_and(|n| n == "<init>")
                })
                .collect();
        }
        let start = Instant::now();
        let out =
            decompile_unit(program, plan, id, &opts, &dexrs_decompile::Hooks::none()).unwrap();
        (out, start.elapsed())
    }

    /// The class-level fallback class `desc` printed through, with its order source.
    fn fallback_of(
        program: &Program<'_>,
        out: &UnitOutput,
        desc: &str,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let ty = program.symbols().lookup_type(desc).unwrap();
        let c = program.class_id(ty).unwrap();
        let r = out.classes.iter().find(|r| r.class == c).unwrap();
        (r.fallback, r.fallback_order)
    }

    /// An enum `h/<name>` with an `Enum(String, int)` constructor, its constants `fields`
    /// (static final `ACC_ENUM`), a synthetic `$VALUES` and `<clinit>` code `clinit`.
    fn enum_class(name: &str, fields: &[&str], registers: usize, clinit: &str) -> (String, String) {
        let mut c = format!(
            ".class public final enum Lh/{name};\n.super Ljava/lang/Enum;\n\n\
             .field private static final synthetic $VALUES:[Lh/{name};\n"
        );
        for f in fields {
            let _ = writeln!(c, ".field public static final enum {f}:Lh/{name};");
        }
        let _ = write!(
            c,
            ".method static constructor <clinit>()V\n    .registers {registers}\n{clinit}    \
             return-void\n.end method\n\n\
             .method private constructor <init>(Ljava/lang/String;I)V\n    .registers 3\n    \
             invoke-direct {{p0, p1, p2}}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V\n    \
             return-void\n.end method\n"
        );
        class(&format!("h/{name}"), &c)
    }

    #[test]
    fn an_enum_storing_its_values_array_many_times_is_ordered_in_linear_time() {
        // The array stored N times into $VALUES, its constant A assigned null (so neither
        // the ordinals nor the array tell the order): one look at each distinct array,
        // not one pass over <clinit> per store. The control F stores into an Object[]
        // field, which the analysis does not read. Quadratic, a release build took 3.1 s
        // at 20,000 stores against the control's 0.3 s, 38.7 s at 80,000.
        const N: usize = 20_000;
        let clinit = |name: &str, field: &str| {
            let mut c = format!(
                "    const/4 v0, 0x0\n    sput-object v0, Lh/{name};->A:Lh/{name};\n    \
                 const/4 v1, 0x1\n    new-array v2, v1, [Lh/{name};\n"
            );
            for _ in 0..N {
                let _ = writeln!(c, "    sput-object v2, Lh/{name};->{field}");
            }
            c
        };
        let control = {
            let (file, text) = enum_class("F", &["A"], 3, &clinit("F", "g:[Ljava/lang/Object;"));
            (
                file,
                text.replace(
                    ".field private static final synthetic $VALUES:[Lh/F;\n",
                    ".field private static g:[Ljava/lang/Object;\n",
                ),
            )
        };
        let classes = [
            enum_class("E", &["A"], 3, &clinit("E", "$VALUES:[Lh/E;")),
            control,
        ];
        with_generated("enum-array-stores", &classes, |program, plan, _| {
            let (out, t) = unit_of(program, plan, "Lh/E;");
            let (control, c) = unit_of(program, plan, "Lh/F;");
            println!(
                "enum-array-stores: the unit {:.2} s, the control {:.2} s",
                t.as_secs_f64(),
                c.as_secs_f64()
            );
            assert_eq!(
                fallback_of(program, &out, "Lh/E;"),
                (Some("enum"), Some("fields"))
            );
            assert_eq!(
                fallback_of(program, &control, "Lh/F;"),
                (Some("enum"), Some("fields"))
            );
            assert!(
                t < c.saturating_mul(2) + Duration::from_secs(1),
                "the unit took {t:?}, the control {c:?}"
            );
        });
    }

    #[test]
    fn enums_naming_another_class_s_large_constructor_never_lift_it() {
        // Each enum's constant is created as `new Ek` but initialised through X's
        // constructor (a call the verifier rejects): X is never lifted. Every enum's unit
        // lifted X twice (once per finish round) before: E x |X|, 17 s in a release build
        // for 500 enums and a 50,000-instruction X.
        const E: usize = 200;
        const X: usize = 30_000;
        let mut x = String::from(
            ".class public Lh/X;\n.super Ljava/lang/Object;\n\n\
             .method public constructor <init>()V\n    .registers 2\n    \
             invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    const/4 v0, 0x0\n",
        );
        for _ in 0..X {
            x.push_str("    add-int/lit8 v0, v0, 0x1\n");
        }
        x.push_str("    return-void\n.end method\n");
        let mut classes = vec![class("h/X", &x)];
        for k in 0..E {
            let name = format!("E{k}");
            let clinit = format!(
                "    new-instance v0, Lh/{name};\n    invoke-direct {{v0}}, Lh/X;-><init>()V\n    \
                 sput-object v0, Lh/{name};->A:Lh/{name};\n"
            );
            classes.push(enum_class(&name, &["A"], 1, &clinit));
        }
        with_generated("foreign-constructor", &classes, |program, plan, _| {
            // What one lift of X costs: the old work was at least E of them.
            let x_init = program
                .symbols()
                .lookup_method_desc("Lh/X;-><init>()V")
                .unwrap();
            let start = Instant::now();
            let lifted = dexrs_lift::lift_method(program, x_init, &mut dexrs_ir::Fuel::unlimited());
            let one = start.elapsed();
            assert!(lifted.is_ok());
            println!(
                "foreign-constructor: one lift of X {:.3} s",
                one.as_secs_f64()
            );
            let mut total = Duration::ZERO;
            for k in 0..E {
                let desc = format!("Lh/E{k};");
                let (out, t) = unit_of(program, plan, &desc);
                total += t;
                assert_eq!(
                    fallback_of(program, &out, &desc),
                    (Some("enum"), Some("fields"))
                );
            }
            println!(
                "foreign-constructor: {E} enum units {:.2} s",
                total.as_secs_f64()
            );
            // The old work was at least E lifts of X; a quarter of that is far above the
            // units' own cost.
            assert!(
                total < one.saturating_mul(50),
                "the units took {total:?}, one lift of X {one:?}"
            );
        });
    }

    #[test]
    fn a_this_cycle_between_enum_constructors_ends() {
        // <init>(String, int) calls this(.., 0) and <init>(String, int, int) calls
        // this(..) back: no ordinal can be traced, the values array orders the constants.
        let c = ".class public final enum Lh/C;\n.super Ljava/lang/Enum;\n\n\
                 .field public static final enum B:Lh/C;\n\
                 .field public static final enum A:Lh/C;\n\
                 .field private static final synthetic $VALUES:[Lh/C;\n\n\
                 .method static constructor <clinit>()V\n    .registers 4\n    \
                 new-instance v0, Lh/C;\n    const-string v1, \"B\"\n    const/4 v2, 0x0\n    \
                 invoke-direct {v0, v1, v2}, Lh/C;-><init>(Ljava/lang/String;I)V\n    \
                 sput-object v0, Lh/C;->B:Lh/C;\n    \
                 new-instance v1, Lh/C;\n    const-string v2, \"A\"\n    const/4 v3, 0x1\n    \
                 invoke-direct {v1, v2, v3}, Lh/C;-><init>(Ljava/lang/String;I)V\n    \
                 sput-object v1, Lh/C;->A:Lh/C;\n    \
                 filled-new-array {v0, v1}, [Lh/C;\n    move-result-object v0\n    \
                 sput-object v0, Lh/C;->$VALUES:[Lh/C;\n    return-void\n.end method\n\n\
                 .method private constructor <init>(Ljava/lang/String;I)V\n    .registers 4\n    \
                 const/4 v0, 0x0\n    \
                 invoke-direct {p0, p1, p2, v0}, Lh/C;-><init>(Ljava/lang/String;II)V\n    \
                 return-void\n.end method\n\n\
                 .method private constructor <init>(Ljava/lang/String;II)V\n    .registers 4\n    \
                 invoke-direct {p0, p1, p2}, Lh/C;-><init>(Ljava/lang/String;I)V\n    \
                 return-void\n.end method\n";
        with_generated("this-cycle", &[class("h/C", c)], |program, plan, _| {
            let (out, t) = unit_forced(program, plan, "Lh/C;", true);
            println!("this-cycle: the unit {:.3} s", t.as_secs_f64());
            assert_eq!(
                fallback_of(program, &out, "Lh/C;"),
                (Some("enum"), Some("array"))
            );
            let b = out.text.find("    B").unwrap();
            let a = out.text.find("    A").unwrap();
            assert!(b < a, "{}", out.text);
        });
    }

    #[test]
    fn a_record_whose_to_string_names_many_fields_is_matched_in_linear_time() {
        // toString passes d8's helper the names of N fields: one index of the fields by
        // name, not a scan of them per name, and derived hiding looks the hidden
        // components up in one index of the unit. Quadratic, a release build took 9.2 s
        // at 40,000 fields (a debug build 11.3 s at 20,000).
        const N: usize = 40_000;
        let mut r = String::from(".class public final Lh/R;\n.super Ljava/lang/Record;\n\n");
        let mut names = String::new();
        for k in 0..N {
            let _ = writeln!(r, ".field private final f{k}:I");
            if k > 0 {
                names.push(';');
            }
            let _ = write!(names, "f{k}");
        }
        let _ = write!(
            r,
            "\n.method public final toString()Ljava/lang/String;\n    .registers 4\n    \
             const-class v1, Lh/R;\n    const-string v2, \"{names}\"\n    \
             invoke-static {{p0, v1, v2}}, Lh/H;->m(Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;\n    \
             move-result-object v0\n    return-object v0\n.end method\n"
        );
        let h = ".class final synthetic Lh/H;\n.super Ljava/lang/Object;\n\n\
                 .method static m(Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;\n    \
                 .registers 3\n    return-object p2\n.end method\n";
        let classes = [class("h/R", &r), class("h/H", h)];
        with_generated("record-names", &classes, |program, plan, _| {
            let (out, t) = unit_of(program, plan, "Lh/R;");
            println!("record-names: the unit {:.2} s", t.as_secs_f64());
            assert_eq!(
                fallback_of(program, &out, "Lh/R;"),
                (Some("record"), Some("toString"))
            );
            assert!(
                out.text.contains("record R(int f0, int f1, int f2"),
                "record header"
            );
            assert!(t < Duration::from_secs(20), "the unit took {t:?}");
            // The record's shape is read before the methods' own stages: its time is the
            // unit's, shared out among the methods (it once reached no method's time).
            let attributed: Duration = out
                .methods
                .iter()
                .map(dexrs_decompile::MethodReport::total_time)
                .sum();
            println!(
                "record-names: {:.2} s of the unit's {:.2} s in the methods' times",
                attributed.as_secs_f64(),
                t.as_secs_f64()
            );
            assert!(
                attributed.saturating_mul(4) >= t.saturating_mul(3),
                "{attributed:?} of {t:?} attributed"
            );
        });
    }

    /// `is/Sub` implementing `n` interfaces `is/I<k>`, each declaring a default `m<k>()V`,
    /// with two static methods taking a `Sub`: `same` calls the last interface's method `n`
    /// times through `invoke-super`, `each` calls every interface's once.
    fn interface_calls(n: usize) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = (0..n)
            .map(|k| {
                class(
                    &format!("is/I{k}"),
                    &format!(
                        ".class public interface abstract Lis/I{k};\n.super Ljava/lang/Object;\n\n\
                         .method public m{k}()V\n    .registers 1\n    return-void\n.end method\n"
                    ),
                )
            })
            .collect();
        let mut sub = String::from(".class public Lis/Sub;\n.super Ljava/lang/Object;\n");
        for k in 0..n {
            let _ = writeln!(sub, ".implements Lis/I{k};");
        }
        let last = n - 1;
        sub.push_str("\n.method public static same(Lis/Sub;)V\n    .registers 1\n");
        for _ in 0..n {
            let _ = writeln!(sub, "    invoke-super {{p0}}, Lis/I{last};->m{last}()V");
        }
        sub.push_str("    return-void\n.end method\n\n");
        sub.push_str(".method public static each(Lis/Sub;)V\n    .registers 1\n");
        for k in 0..n {
            let _ = writeln!(sub, "    invoke-super {{p0}}, Lis/I{k};->m{k}()V");
        }
        sub.push_str("    return-void\n.end method\n");
        out.push(class("is/Sub", &sub));
        out
    }

    /// The name of the `k`-th interface of [`signed_interface_calls`]: three letters, an
    /// upper-case one first (no Java keyword), in the default package.
    fn short_name(k: usize) -> String {
        let letter = |i: usize, base: u8| char::from(base + u8::try_from(i % 26).unwrap());
        format!(
            "{}{}{}",
            letter(k / 676, b'A'),
            letter(k / 26, b'a'),
            letter(k, b'a')
        )
    }

    /// The class `Signature` of a generic class or interface `<T>` extending `Object`, as
    /// smali writes it, followed by `parts`.
    fn generic_signature(parts: impl IntoIterator<Item = String>) -> String {
        let mut out = String::from(
            "\n.annotation system Ldalvik/annotation/Signature;\n    value = {\n        \
             \"<T:Ljava/lang/Object;>Ljava/lang/Object;\"",
        );
        for p in parts {
            let _ = write!(out, ",\n        \"{p}\"");
        }
        out.push_str("\n    }\n.end annotation\n");
        out
    }

    /// [`interface_calls`] with a generic `is/Sub<T>`: its `n` interfaces are named with
    /// three letters in the default package ([`short_name`]), so that a class `Signature`
    /// listing all of them fits the 64 KiB a declaration copies (12,000 interfaces make
    /// 60,040 bytes, 6,000 generic ones given `T` 60,040 too), and `same` and `each` make
    /// `calls` `invoke-super` calls each (`each` cycling through the interfaces). With
    /// `generic`, every interface is generic in one variable and `Sub<T>` implements it as
    /// `I<T>`.
    fn signed_interface_calls(n: usize, calls: usize, generic: bool) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = (0..n)
            .map(|k| {
                let i = short_name(k);
                let signature = if generic {
                    generic_signature([])
                } else {
                    String::new()
                };
                class(
                    &i,
                    &format!(
                        ".class public interface abstract L{i};\n.super Ljava/lang/Object;\n\
                         {signature}\n\
                         .method public m{k}()V\n    .registers 1\n    return-void\n.end method\n"
                    ),
                )
            })
            .collect();
        let mut sub = String::from(".class public Lis/Sub;\n.super Ljava/lang/Object;\n");
        for k in 0..n {
            let _ = writeln!(sub, ".implements L{};", short_name(k));
        }
        let args = if generic { "<TT;>" } else { "" };
        sub.push_str(&generic_signature(
            (0..n).map(|k| format!("L{}{args};", short_name(k))),
        ));
        let last = n - 1;
        let _ = write!(
            sub,
            "\n.method public static same(Lis/Sub;)V\n    .registers 1\n"
        );
        for _ in 0..calls {
            let _ = writeln!(
                sub,
                "    invoke-super {{p0}}, L{};->m{last}()V",
                short_name(last)
            );
        }
        sub.push_str("    return-void\n.end method\n\n");
        sub.push_str(".method public static each(Lis/Sub;)V\n    .registers 1\n");
        for c in 0..calls {
            let k = c % n;
            let _ = writeln!(sub, "    invoke-super {{p0}}, L{};->m{k}()V", short_name(k));
        }
        sub.push_str("    return-void\n.end method\n");
        out.push(class("is/Sub", &sub));
        out
    }

    #[test]
    fn super_calls_on_a_class_with_many_interfaces_are_typed_in_linear_time() {
        // Every `invoke-super` receiver use asks whether `Sub` is a subtype of the interface
        // named; the model walks `Sub`'s 20,000 interfaces for each, which took 12 s in a
        // release build for one method (the P1b robust review). The answers are the same
        // (`dexrs-types` checks the fast path against the model), each pair is asked once,
        // and a directly listed interface is found through the reverse index.
        let count = 20_000;
        let Some((_scratch, dex)) =
            common::smali::assemble("many-interfaces", &interface_calls(count))
        else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, None);
        let symbols = program.symbols();
        for name in ["same", "each"] {
            let method = symbols
                .lookup_method_desc(&format!("Lis/Sub;->{name}(Lis/Sub;)V"))
                .unwrap();
            let ir =
                dexrs_lift::lift_method(&program, method, &mut dexrs_ir::Fuel::new(u64::MAX / 4))
                    .unwrap();
            let mut builder = dexrs_types::UnitSignatures::builder(&program);
            builder.add_class(symbols.lookup_type("Lis/Sub;").unwrap());
            builder.add_ir(&ir);
            let sigs = builder.finish_charged(&mut dexrs_ir::Fuel::new(u64::MAX / 4));
            let decl = dexrs_types::DeclaredTypes::of_method(&ir, &program, &sigs);
            let start = Instant::now();
            let table = dexrs_types::infer(
                &ir,
                &program,
                &decl,
                &sigs,
                &mut dexrs_ir::Fuel::new(DecompileOptions::default().budgets.infer),
            );
            let t = start.elapsed();
            println!(
                "{name}: infer {:.2} s over {count} interfaces",
                t.as_secs_f64()
            );
            assert!(!table.budget_exhausted(), "{name}");
            assert!(t < Duration::from_secs(20), "{name}: infer took {t:?}");
        }
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "a release timing test (70 s in a debug build); dexrs-types bounds the walks in both"
    )]
    fn super_calls_on_a_class_with_many_interfaces_decompile_in_linear_time() {
        // The whole unit of `is/Sub` (`same` and `each`), legalise and the type check
        // included: every `invoke-super` call asks how `Sub` sees the interface it names
        // (legalise's `params_of`, `UnitSignatures::as_super`), and each such walk expanded
        // all 20,000 interfaces of `Sub` until the work bound stopped it, which took 9.9 s in
        // a release build. The first step of a walk from `Sub` is summarised once per unit
        // now.
        let count = 20_000;
        let opts = DecompileOptions::default();
        with_generated_opts(
            "many-interfaces-unit",
            &interface_calls(count),
            false,
            &opts,
            |program, plan, _| {
                let sub = common::class_named(program, "is/Sub");
                let start = Instant::now();
                let out = decompile_unit(
                    program,
                    plan,
                    plan.unit_of(sub).unwrap(),
                    &opts,
                    &dexrs_decompile::Hooks::none(),
                )
                .unwrap();
                let t = start.elapsed();
                println!("is/Sub: decompiled in {:.2} s", t.as_secs_f64());
                // `invoke-super` through a parameter has no Java form in a static method:
                // both print at the listing tier, after the idioms and the checks ran.
                for name in ["same", "each"] {
                    let m = program
                        .symbols()
                        .lookup_method_desc(&format!("Lis/Sub;->{name}(Lis/Sub;)V"))
                        .unwrap();
                    let r = out.methods.iter().find(|x| x.method == m).unwrap();
                    assert_eq!(r.tier, dexrs_ast::Tier::Listing, "{r:?}");
                }
                // 1.5 s to 3.8 s in a release build on a loaded machine (54 s before);
                // dexrs-types' `walks_from_a_class_with_twenty_thousand_interfaces_take_
                // linear_time` bounds the walks themselves, in debug builds too.
                let bound = if cfg!(debug_assertions) { 600 } else { 20 };
                assert!(t < Duration::from_secs(bound), "is/Sub took {t:?}");
            },
        );
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "a release timing test; dexrs-types bounds the walks in debug builds too"
    )]
    fn super_calls_on_a_generic_class_with_a_long_signature_decompile_in_linear_time() {
        // `super_calls_on_a_class_with_many_interfaces_decompile_in_linear_time` with a
        // class `Signature` of 60,040 bytes on `Sub<T>`: legalise asked the class's
        // declaration, which decodes and joins the signature's parts, whether `Sub`
        // implements the interface of each `invoke-super` directly (19 s for 20,000 calls
        // per method in a release build; 52 s for these 40,000), and, the interfaces being
        // generic, every walk from `Sub<T>` (its own variables, as `this` sees it) to the
        // interface substituted `T` into all of them again. The definition's interface list
        // answers the first, and the walk's first step from `Sub<T>` is summarised once per
        // unit like a raw start's.
        let calls = 40_000;
        // `<T:Ljava/lang/Object;>Ljava/lang/Object;`, then `LAaa;` or `LAaa<TT;>;` per
        // interface.
        for (count, generic, part) in [(12_000, false, 5), (6_000, true, 10)] {
            let signature = 40 + part * count;
            assert!(signature <= 0xFFFF);
            signed_unit(count, calls, generic, signature);
        }
    }

    /// Decompiles the unit of the generic `is/Sub` of [`signed_interface_calls`] with
    /// `count` interfaces, `calls` calls per method and a class `Signature` of `signature`
    /// bytes, under the time bound of
    /// [`super_calls_on_a_generic_class_with_a_long_signature_decompile_in_linear_time`].
    fn signed_unit(count: usize, calls: usize, generic: bool, signature: usize) {
        let opts = DecompileOptions::default();
        with_generated_opts(
            &format!("many-interfaces-signed-{count}"),
            &signed_interface_calls(count, calls, generic),
            false,
            &opts,
            |program, plan, _| {
                let sub = common::class_named(program, "is/Sub");
                let ty = program.symbols().lookup_type("Lis/Sub;").unwrap();
                let decl = program.class_decl(ty).unwrap();
                assert_eq!(
                    decl.signature.as_deref().map(str::len),
                    Some(signature),
                    "is/Sub's declaration carries the whole signature"
                );
                let start = Instant::now();
                let out = decompile_unit(
                    program,
                    plan,
                    plan.unit_of(sub).unwrap(),
                    &opts,
                    &dexrs_decompile::Hooks::none(),
                )
                .unwrap();
                let t = start.elapsed();
                println!(
                    "is/Sub<T> ({count} interfaces{}, {calls} calls per method): decompiled \
                     in {:.2} s",
                    if generic { ", generic" } else { "" },
                    t.as_secs_f64()
                );
                for name in ["same", "each"] {
                    let m = program
                        .symbols()
                        .lookup_method_desc(&format!("Lis/Sub;->{name}(Lis/Sub;)V"))
                        .unwrap();
                    let r = out.methods.iter().find(|x| x.method == m).unwrap();
                    println!("{name}: {:?} {:?}", r.tier, r.reasons);
                }
                let bound = if cfg!(debug_assertions) { 600 } else { 20 };
                assert!(t < Duration::from_secs(bound), "is/Sub<T> took {t:?}");
            },
        );
    }

    /// `c/R` with only `protected R(String) throws IOException`; a chain of `levels` abstract
    /// classes `c/L1` (extending `c/R`) to `c/L<levels>`, none with a constructor, `c/L1`
    /// declaring `methods` abstract methods; and `leaves` abstract classes `c/X<k>` without a
    /// constructor extending `c/L<levels>`, or, when `anchored`, extending `c/Top extends
    /// c/L<levels>`, which has a constructor without parameters. Every class of the chain
    /// and every leaf under it gets a synthesised constructor declaring `IOException`
    /// (`docs/DECOMPILE.md` §9) while the chain is at most 64 classes long; a leaf under
    /// `c/Top` gets none.
    fn ctorless_chain(
        levels: usize,
        methods: usize,
        leaves: usize,
        anchored: bool,
    ) -> Vec<(String, String)> {
        let mut out = vec![class(
            "c/R",
            ".class public Lc/R;\n.super Ljava/lang/Object;\n\n\
             .method protected constructor <init>(Ljava/lang/String;)V\n    .registers 2\n\
             \x20   .annotation system Ldalvik/annotation/Throws;\n        value = {\n\
             \x20           Ljava/io/IOException;\n        }\n    .end annotation\n\
             \x20   invoke-direct {p0}, Ljava/lang/Object;-><init>()V\n    return-void\n\
             .end method\n",
        )];
        for k in 1..=levels {
            let sup = if k == 1 {
                "Lc/R;".to_owned()
            } else {
                format!("Lc/L{};", k - 1)
            };
            let mut c = format!(".class public abstract Lc/L{k};\n.super {sup}\n\n");
            if k == 1 {
                for i in 0..methods {
                    let _ = writeln!(c, ".method public abstract m{i}()V\n.end method\n");
                }
            }
            out.push(class(&format!("c/L{k}"), &c));
        }
        let parent = if anchored {
            out.push(class(
                "c/Top",
                &format!(
                    ".class public abstract Lc/Top;\n.super Lc/L{levels};\n\n\
                     .method public constructor <init>()V\n    .registers 1\n    return-void\n\
                     .end method\n"
                ),
            ));
            "Top".to_owned()
        } else {
            format!("L{levels}")
        };
        for k in 0..leaves {
            out.push(class(
                &format!("c/X{k}"),
                &format!(".class public abstract Lc/X{k};\n.super Lc/{parent};\n"),
            ));
        }
        out
    }

    /// The time the units of the leaves `c/X<k>` of `program` take, the faster of two runs
    /// on `pool`, and the text of the first leaf's unit.
    fn leaves_time(
        program: &Program<'_>,
        plan: &Plan,
        pool: &rayon::ThreadPool,
    ) -> (Duration, String) {
        let s = program.symbols();
        let leaves: Vec<dexrs_idioms::UnitId> = program
            .classes()
            .filter(|c| s.type_desc(c.ty).starts_with("Lc/X"))
            .filter_map(|c| plan.unit_of(c.id))
            .collect();
        let opts = DecompileOptions::default();
        let hooks = dexrs_decompile::Hooks::none();
        let mut best = Duration::MAX;
        let mut first = String::new();
        for _ in 0..2 {
            let start = Instant::now();
            let mut texts: Vec<String> = Vec::new();
            pool.install(|| {
                dexrs_decompile::decompile_units(program, plan, &leaves, &opts, &hooks, |o| {
                    if texts.is_empty() {
                        texts.push(o.text);
                    }
                    Ok::<(), dexrs_decompile::DecompileError>(())
                })
            })
            .unwrap();
            best = best.min(start.elapsed());
            first = texts.pop().unwrap_or_default();
        }
        (best, first)
    }

    #[test]
    fn subclasses_of_a_chain_without_constructors_never_walk_it_again() {
        // Each class R8 left without a constructor asked, for its synthesised constructor,
        // the chain of superclasses without one above it (up to 64), scanning every method
        // of every class on it twice: 60,000 leaves under 64 such classes, one with 60,000
        // methods, took 30.1 s against 7.2 s (release, the P3 robust review). The plan now
        // decides every class once, so a leaf's unit costs about the same whether the chain
        // is right above it or behind a class with a constructor (which asks nothing of the
        // chain): at most twice as much and a second. (A debug build of the walk took 19.1 s
        // against 3.6 s here, a loaded machine.)
        const LEVELS: usize = 64;
        const LEAVES: usize = 4_000;
        const METHODS: usize = 40_000;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .unwrap();
        let mut times = Vec::new();
        for anchored in [true, false] {
            let name = format!(
                "ctorless-chain-{}",
                if anchored { "anchored" } else { "walked" }
            );
            let classes = ctorless_chain(LEVELS, METHODS, LEAVES, anchored);
            let Some((_scratch, dex)) = common::smali::assemble(&name, &classes) else {
                return;
            };
            let artifact = common::open(&dex);
            let entries = common::entries(&artifact);
            let program = common::program(&entries, Some(common::embedded()));
            let start = Instant::now();
            let plan = pool.install(|| {
                dexrs_decompile::plan(
                    &program,
                    &DecompileOptions::default(),
                    &dexrs_decompile::Hooks::none(),
                )
            });
            let planned = start.elapsed();
            let (t, leaf) = leaves_time(&program, &plan, &pool);
            println!(
                "{name}: {LEAVES} leaves under {LEVELS} classes, plan {:.2} s, leaves {:.2} s",
                planned.as_secs_f64(),
                t.as_secs_f64()
            );
            // Under the chain the leaf is the 65th class without a constructor and gets one;
            // under `Top` it needs none.
            assert_eq!(leaf.contains("throws IOException {"), !anchored, "{leaf}");
            assert_eq!(
                leaf.contains("dex-rs: no constructor in the input"),
                !anchored,
                "{leaf}"
            );
            times.push(t);
        }
        let (anchored, walked) = (times[0], times[1]);
        assert!(
            walked < anchored.saturating_mul(2) + Duration::from_secs(1),
            "the leaves took {anchored:?} under a constructor, {walked:?} under the chain"
        );
    }

    #[test]
    fn chains_without_constructors_end_at_the_bound_and_on_cycles() {
        // `docs/DECOMPILE.md` §9: a class with at most 64 superclasses without a constructor
        // above it gets a synthesised constructor declaring what the chain's top calls; the
        // next one counts as getting none, as does every class on or below a cycle of such
        // classes (also one that is its own superclass). Every class is decided once, so the
        // class and its subclasses agree whichever unit asks.
        let mut classes = ctorless_chain(66, 0, 0, false);
        let plain = |name: &str, sup: &str| {
            class(
                name,
                &format!(".class public abstract L{name};\n.super L{sup};\n"),
            )
        };
        classes.extend([
            plain("y/A", "y/B"),
            plain("y/B", "y/A"),
            plain("y/T", "y/A"),
            plain("y/S", "y/S"),
            plain("y/U", "y/S"),
        ]);
        with_generated_on("ctorless-bound", &classes, true, |program, plan, t| {
            assert!(t < Duration::from_secs(60), "plan took {t:?}");
            let mut sources: Vec<(String, String)> = Vec::new();
            for desc in (1..=66)
                .map(|k| format!("Lc/L{k};"))
                .chain(["Lc/R;", "Ly/A;", "Ly/B;", "Ly/T;", "Ly/S;", "Ly/U;"].map(String::from))
            {
                let (out, _) = unit_of(program, plan, &desc);
                let synthesised = out.text.contains("dex-rs: no constructor in the input");
                let want = match desc.as_str() {
                    "Lc/R;" | "Lc/L66;" => false,
                    d if d.starts_with("Lc/L") => true,
                    _ => false,
                };
                assert_eq!(synthesised, want, "{desc}:\n{}", out.text);
                if want {
                    assert!(out.text.contains("throws IOException {"), "{}", out.text);
                }
                if desc.starts_with("Lc/") && desc != "Lc/L66;" {
                    sources.push((out.path, out.text));
                }
            }
            // The chain's 65 constructors call each other: `super(null)` from `L1`, then
            // `super()`, each declaring the exception it lets through.
            let sources: Vec<(&str, &str)> = sources
                .iter()
                .map(|(p, t)| (p.as_str(), t.as_str()))
                .collect();
            if let Some(r) = common::javac("ctorless-bound", &sources) {
                r.unwrap_or_else(|e| panic!("javac rejects the chain:\n{e}"));
            }
        });
    }
}
