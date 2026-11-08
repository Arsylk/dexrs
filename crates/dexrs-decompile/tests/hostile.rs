//! Generated hostile inputs (`docs/DECOMPILE.md` §1: every stage is bounded): shapes that
//! made the plan or a unit's finish exponential or quadratic, each built with smali at test
//! time and run against a time bound far above what linear work needs and far below what
//! the old behaviour took. The bounds are for a debug build on a loaded machine; the
//! measured times are printed.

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

    use dexrs_decompile::{DecompileOptions, decompile_unit};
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
        let Some((_scratch, dex)) = common::smali::assemble(name, classes) else {
            return;
        };
        let artifact = common::open(&dex);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, framework.then(common::embedded));
        let start = Instant::now();
        let plan = dexrs_decompile::plan(&program, &DecompileOptions::default());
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
            );
            println!("names: one unit {:.3} s", start.elapsed().as_secs_f64());
            assert!(out.text.contains("class a1 implements I"), "{}", out.text);
            assert!(t < Duration::from_secs(30), "plan took {t:?}");
        });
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
                let out = decompile_unit(program, plan, id, &DecompileOptions::default());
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
                let out = decompile_unit(program, plan, id, &DecompileOptions::default());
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
}
