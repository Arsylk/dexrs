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
        let out = decompile_unit(program, plan, id, &opts);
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
}
