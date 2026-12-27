//! Infers every method of the real applications named by `DEXRS_APKS` (ignored by
//! default, run by `scripts/check.sh --apk`): no panic, and the `Bottom`, hole, widened,
//! defaulted and repaired counts, the ignored signatures, the budget failures and the
//! timing are printed per application (`docs/TYPES.md` §6).
//!
//! Each class is a unit: its methods are lifted, its `UnitSignatures` built from them,
//! and each method inferred with its own budget, on all cores, against a program that
//! joins the class set of the local SDK's `android.jar`. The time of building the unit
//! signatures and of inferring is measured apart from lifting, and the slowest methods
//! are listed. The machine is shared, so times are as measured.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::print_stderr,
    clippy::explicit_iter_loop,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::expect_used,
    reason = "tests fail by panicking on the inputs they chose, print what they measured and name hand-built values briefly"
)]

mod common;

use std::time::{Duration, Instant};

use dexrs_ir::Fuel;
use dexrs_model::{ClassDef, Program};
use dexrs_types::{DeclaredTypes, TypeCounts, UnitSignatures, infer};

/// The budget of one method's inference in this test.
const FUEL: u64 = 2_000_000;

#[derive(Default)]
struct Totals {
    classes: u64,
    methods: u64,
    lift_failed: u64,
    counts: TypeCounts,
    methods_with_bottom: u64,
    budget: u64,
    ignored_signatures: u64,
    ignored_by_reason: std::collections::BTreeMap<&'static str, u64>,
    ignored_examples: Vec<String>,
    sigs_time: Duration,
    fuel_total: u64,
    fuel_max: u64,
    infer_time: Duration,
    lift_time: Duration,
    slowest: Vec<(Duration, String)>,
    examples: Vec<String>,
    /// Array accesses reading a value typed as a non-array reference, unrepaired.
    unrepaired_arrays: u64,
    unrepaired_examples: Vec<String>,
    /// `aput-object` stores whose value is cast with a cast that can fail.
    failing_stores: u64,
    failing_store_examples: Vec<String>,
}

impl Totals {
    fn add(&mut self, o: Self) {
        self.classes += o.classes;
        self.methods += o.methods;
        self.lift_failed += o.lift_failed;
        self.counts += o.counts;
        self.methods_with_bottom += o.methods_with_bottom;
        self.budget += o.budget;
        self.ignored_signatures += o.ignored_signatures;
        for (k, n) in o.ignored_by_reason {
            *self.ignored_by_reason.entry(k).or_default() += n;
        }
        self.ignored_examples.extend(o.ignored_examples);
        self.ignored_examples.sort();
        self.ignored_examples.dedup();
        self.ignored_examples.truncate(16);
        self.sigs_time += o.sigs_time;
        self.fuel_total += o.fuel_total;
        self.fuel_max = self.fuel_max.max(o.fuel_max);
        self.infer_time += o.infer_time;
        self.lift_time += o.lift_time;
        self.examples.extend(o.examples);
        self.examples.sort();
        self.examples.truncate(40);
        self.unrepaired_arrays += o.unrepaired_arrays;
        self.unrepaired_examples.extend(o.unrepaired_examples);
        self.unrepaired_examples.sort();
        self.unrepaired_examples.truncate(10);
        self.failing_stores += o.failing_stores;
        self.failing_store_examples.extend(o.failing_store_examples);
        self.failing_store_examples.sort();
        self.failing_store_examples.truncate(10);
        self.slowest.extend(o.slowest);
        self.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
        self.slowest.truncate(10);
    }
}

fn infer_class(program: &Program<'_>, class: &ClassDef, out: &mut Totals) {
    out.classes += 1;
    let t = Instant::now();
    let mut failed = 0;
    let irs = common::lift_class(program, class, &mut failed);
    out.lift_failed += failed;
    out.lift_time += t.elapsed();
    let t = Instant::now();
    let sigs = UnitSignatures::of_irs(program, irs.iter());
    out.sigs_time += t.elapsed();
    out.ignored_signatures += sigs.ignored().len() as u64;
    for g in sigs.ignored() {
        let kind = match g.reason {
            dexrs_types::IgnoreReason::Malformed(_) => "malformed",
            dexrs_types::IgnoreReason::UnknownTypeVariable(_) => "unknown type variable",
            dexrs_types::IgnoreReason::ParamCount { .. } => "parameter count",
            dexrs_types::IgnoreReason::Erasure { .. } => "erasure",
            dexrs_types::IgnoreReason::TooDeep => "too deep",
            dexrs_types::IgnoreReason::Hierarchy => "hierarchy",
        };
        let seen = out.ignored_by_reason.get(kind).copied().unwrap_or(0);
        *out.ignored_by_reason.entry(kind).or_default() += 1;
        if seen < 4 {
            let s = program.symbols();
            let member = match g.member {
                dexrs_types::SignedMember::Method(m) => s.method_descriptor(m),
                dexrs_types::SignedMember::Field(f) => s.field_descriptor(f),
                dexrs_types::SignedMember::Class(t) => s.type_desc(t).to_owned(),
                dexrs_types::SignedMember::Local { method, local } => {
                    format!("{} local {local}", s.method_descriptor(method))
                }
            };
            out.ignored_examples
                .push(format!("{member}: {:?}", g.reason));
        }
    }
    for ir in &irs {
        let t = Instant::now();
        let decl = DeclaredTypes::of_method(ir, program, &sigs);
        let mut fuel = Fuel::new(FUEL);
        let table = infer(ir, program, &decl, &sigs, &mut fuel);
        let spent = FUEL - fuel.remaining();
        out.fuel_total += spent;
        out.fuel_max = out.fuel_max.max(spent);
        let d = t.elapsed();
        out.infer_time += d;
        out.methods += 1;
        let c = table.counts();
        out.methods_with_bottom += u64::from(c.bottom > 0);
        if (c.bottom > 0 || c.holes > 0) && out.examples.len() < 40 {
            for (i, t) in table.values().iter().enumerate() {
                if matches!(t, dexrs_types::Type::Bottom | dexrs_types::Type::Hole(_)) {
                    let v = &ir.values[i];
                    let op = v
                        .def
                        .inst()
                        .and_then(|d| ir.inst(d))
                        .map_or("param", |x| x.op.name());
                    out.examples.push(format!(
                        "{} v{i} {} ({op}, hint {:?})",
                        common::method_name(program, ir),
                        t.java(program.symbols()),
                        v.hint
                    ));
                }
            }
        }
        let failing = common::failing_store_casts(program, &sigs, ir, &table);
        out.failing_stores += failing.len() as u64;
        for u in failing {
            if out.failing_store_examples.len() < 10 {
                out.failing_store_examples
                    .push(format!("{} {u}", common::method_name(program, ir)));
            }
        }
        let unrepaired = common::unrepaired_array_accesses(ir, &table);
        out.unrepaired_arrays += unrepaired.len() as u64;
        for u in unrepaired {
            if out.unrepaired_examples.len() < 10 {
                out.unrepaired_examples
                    .push(format!("{} {u}", common::method_name(program, ir)));
            }
        }
        out.budget += u64::from(table.budget_exhausted());
        out.counts += c;
        if out.slowest.len() < 10 || d > out.slowest.last().map_or(Duration::ZERO, |s| s.0) {
            out.slowest.push((d, common::method_name(program, ir)));
            out.slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
            out.slowest.truncate(10);
        }
    }
}

#[test]
#[ignore = "needs DEXRS_APKS; run by scripts/check.sh --apk"]
fn apk_infer_every_method() {
    let apks = dexrs_testkit::real_apks();
    assert!(
        !apks.is_empty(),
        "set DEXRS_APKS to the applications to infer"
    );
    let set = common::android_set();
    for path in &apks {
        let artifact = common::open(path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        let classes: Vec<&ClassDef> = program.classes().collect();
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let chunk = classes.len().div_ceil(threads * 8).max(1);
        let wall = Instant::now();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let parts: Vec<&[&ClassDef]> = classes.chunks(chunk).collect();
        let mut total = Totals::default();
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let (program, parts, next) = (&program, &parts, &next);
                    s.spawn(move || {
                        let mut out = Totals::default();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(part) = parts.get(i) else { break };
                            for class in *part {
                                infer_class(program, class, &mut out);
                            }
                        }
                        out
                    })
                })
                .collect();
            for h in handles {
                total.add(h.join().unwrap());
            }
        });
        let wall = wall.elapsed();
        let c = &total.counts;
        println!("{}:", path.display());
        println!(
            "  {} classes, {} methods inferred ({} failed to lift), framework set: {}",
            total.classes,
            total.methods,
            total.lift_failed,
            if set.is_some() { "android.jar" } else { "none" }
        );
        println!(
            "  values: bottom {} (in {} methods), holes {}, widened {}, defaulted {}, repaired {} ({} repairs), declared conflicts {}; budget exhausted in {} methods",
            c.bottom,
            total.methods_with_bottom,
            c.holes,
            c.widened,
            c.defaulted,
            c.repaired,
            c.repairs,
            c.declared_conflicts,
            total.budget
        );
        println!(
            "  array accesses on a value typed as a non-array reference, unrepaired: {}",
            total.unrepaired_arrays
        );
        for e in &total.unrepaired_examples {
            println!("    {e}");
        }
        println!(
            "  stores that cast their value with a cast that can fail: {}",
            total.failing_stores
        );
        for e in &total.failing_store_examples {
            println!("    {e}");
        }
        println!(
            "  ignored signatures: {} {:?}",
            total.ignored_signatures, total.ignored_by_reason
        );
        for e in &total.ignored_examples {
            println!("    {e}");
        }
        println!(
            "  wall {:.2?} on {threads} threads; thread time: lift {:.2?}, unit signatures {:.2?}, infer {:.2?} ({:.1} us per method)",
            wall,
            total.lift_time,
            total.sigs_time,
            total.infer_time,
            total.infer_time.as_secs_f64() * 1e6 / total.methods.max(1) as f64
        );
        println!(
            "  fuel: {} units in all, at most {} for one method (budget {FUEL})",
            total.fuel_total, total.fuel_max
        );
        println!("  some bottom and hole values:");
        for e in &total.examples {
            println!("    {e}");
        }
        println!("  slowest inferences:");
        for (d, name) in &total.slowest {
            println!("    {d:.2?} {name}");
        }
        assert_eq!(
            total.failing_stores,
            0,
            "{}: stores that cast their value: {:?}",
            path.display(),
            total.failing_store_examples
        );
    }
}

/// The three hink methods whose check-casts R8 wrote into a parameter's register, which
/// the parameter's `Object` range binds: `Lr3/l1;->e` and `Lv3/z2;->b` read `(byte[]) o`,
/// `Lg1/c$a;->evaluate` two `c0.d$a[]` casts. Each cast keeps its array type and every
/// array access reads an array (`docs/TYPES.md` §3, §4 repair 2), with the bindings given.
#[test]
#[ignore = "needs DEXRS_APKS naming the hink application; run by scripts/check.sh --apk"]
fn apk_hink_casts_into_parameter_registers_stay_arrays() {
    let Some(path) = dexrs_testkit::real_apks()
        .into_iter()
        .find(|p| p.to_string_lossy().contains("hink"))
    else {
        println!("skipped: DEXRS_APKS names no hink application");
        return;
    };
    let artifact = common::open(&path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries, common::android_set());
    let s = program.symbols();
    let wanted = [
        ("Lr3/l1;", "Lr3/l1;->e(Ljava/lang/Object;)I", 1),
        ("Lv3/z2;", "Lv3/z2;->b(Ljava/lang/Object;)I", 1),
        (
            "Lg1/c$a;",
            "Lg1/c$a;->evaluate(FLjava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            2,
        ),
    ];
    for (class_desc, method, casts) in wanted {
        let class = program
            .classes()
            .find(|c| s.type_desc(c.ty) == class_desc)
            .unwrap_or_else(|| panic!("no class {class_desc}"));
        let mut failed = 0;
        let irs = common::lift_class(&program, class, &mut failed);
        let sigs = UnitSignatures::of_irs(&program, irs.iter());
        let ir = irs
            .iter()
            .find(|ir| common::method_name(&program, ir) == method)
            .unwrap_or_else(|| panic!("no method {method}"));
        let decl = DeclaredTypes::of_method(ir, &program, &sigs);
        let table = infer(ir, &program, &decl, &sigs, &mut Fuel::new(FUEL));
        let bound: Vec<String> = ir
            .local_bindings
            .iter()
            .filter_map(|b| {
                let i = ir.value(b.value)?.def.inst()?;
                matches!(ir.inst(i)?.op, dexrs_ir::Op::CheckCast { .. })
                    .then(|| table.value(b.value).java(s))
            })
            .collect();
        assert_eq!(bound.len(), casts, "{method}: bound casts {bound:?}");
        assert!(
            bound.iter().all(|t| t.ends_with("[]")),
            "{method}: {bound:?}"
        );
        let unrepaired = common::unrepaired_array_accesses(ir, &table);
        assert!(unrepaired.is_empty(), "{method}: {unrepaired:?}");
        println!("{method}: bound casts {bound:?}");
    }
}
