//! The types oracle of `docs/TYPES.md` §6.
//!
//! Corpus: the d8 `--debug` builds only (`java-<set>.dex`, `kotlin-<set>.dex`); the
//! release and R8 builds are reported, not measured. Measured values: those bound to a
//! local range that starts after code unit 0 (so parameters are excluded). They split
//! into *determined* values (not defined by a phi, hint `Exact` or `Prim`) and *inferred*
//! values (every other measured value). Inference runs with the local bindings withheld.
//! Primitives agree when the kind matches exactly; references agree when the inferred
//! erasure equals the declared erasure or is a subtype of it and is neither widened nor
//! a hole; `null` agrees with any reference. A value with several entries is compared
//! with its most specific declared type. A measured value defined by a `Const` that
//! feeds no phi is compared through its uses (the constant-use entries of the table);
//! a `Const` with no use is excluded and counted. Generic arguments are reported
//! separately: a non-null measured value whose local has a generic signature agrees
//! when its type, seen as the declared class, has the declared type arguments. Thresholds: determined 100%, inferred at least 95%, asserted on the
//! totals of the measured corpus. The agreement of a hint-only baseline is printed beside
//! the real solver's, per fixture and in total, and every disagreement is listed.
//!
//! The programs join the class set of the local SDK's `android.jar` (built in the test
//! through `dexrs-classfile`); without the jar the test runs without one and says so.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::explicit_iter_loop,
    clippy::case_sensitive_file_extension_comparisons,
    reason = "tests fail by panicking on the inputs they chose, print what they measured and name hand-built values briefly"
)]

mod common;

use std::collections::BTreeMap;
use std::time::Instant;

use dexrs_ir::{ConstValue, Def, Fuel, MethodIr, Op, TypeHint, ValueId};
use dexrs_model::{Program, TypeId};
use dexrs_types::{DeclaredTypes, Marks, Type, TypeTable, UnitSignatures, infer};

#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    determined: u64,
    determined_ok: u64,
    inferred: u64,
    inferred_ok: u64,
    base_determined_ok: u64,
    base_inferred_ok: u64,
    consts_unused: u64,
    generic: u64,
    generic_ok: u64,
    methods: u64,
    lift_failed: u64,
    types: dexrs_types::TypeCounts,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, o: Self) {
        self.determined += o.determined;
        self.determined_ok += o.determined_ok;
        self.inferred += o.inferred;
        self.inferred_ok += o.inferred_ok;
        self.base_determined_ok += o.base_determined_ok;
        self.base_inferred_ok += o.base_inferred_ok;
        self.consts_unused += o.consts_unused;
        self.generic += o.generic;
        self.generic_ok += o.generic_ok;
        self.methods += o.methods;
        self.lift_failed += o.lift_failed;
        self.types += o.types;
    }
}

fn pct(a: u64, b: u64) -> f64 {
    if b == 0 {
        100.0
    } else {
        a as f64 * 100.0 / b as f64
    }
}

/// A type as the hints alone give it: the baseline.
fn hint_type(program: &Program<'_>, hint: TypeHint) -> (Type, bool) {
    let s = program.symbols();
    match hint {
        TypeHint::Exact(t) => (
            Type::of_descriptor(s, t).unwrap_or(Type::Hole(dexrs_types::Candidates::REF)),
            false,
        ),
        TypeHint::Prim(p) => (Type::Prim(p), false),
        TypeHint::Int32 => (Type::Prim(dexrs_model::Prim::Int), false),
        TypeHint::Wide => (Type::Prim(dexrs_model::Prim::Long), false),
        TypeHint::Ref => (Type::class(program.object_type()), true),
        TypeHint::Null => (Type::Null, false),
        TypeHint::Unknown => (Type::Hole(dexrs_types::Candidates::ALL), false),
    }
}

struct Measured {
    counts: Counts,
    misses: Vec<String>,
}

fn measure_method(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ir: &MethodIr,
    decl: &DeclaredTypes,
    table: &TypeTable,
) -> Measured {
    let mut c = Counts {
        methods: 1,
        ..Counts::default()
    };
    let mut misses = Vec::new();
    let mut declared: BTreeMap<ValueId, Vec<(TypeId, usize)>> = BTreeMap::new();
    for b in &ir.local_bindings {
        let local = &ir.meta.locals[b.local.index()];
        if local.start.0 == 0 {
            continue;
        }
        if let Some(t) = local.ty {
            declared
                .entry(b.value)
                .or_default()
                .push((t, b.local.index()));
        }
    }
    let s = program.symbols();
    for (&v, decls) in &declared {
        let tys: Vec<TypeId> = decls.iter().map(|d| d.0).collect();
        let d = common::most_specific(program, &tys);
        let value = ir.value(v).unwrap();
        let def = value.def;
        let determined = !matches!(def, Def::Phi(_))
            && matches!(value.hint, TypeHint::Exact(_) | TypeHint::Prim(_));
        let constant = match def {
            Def::Inst(i) => matches!(ir.inst(i).unwrap().op, Op::Const { .. }),
            _ => false,
        };
        let (ok, base_ok, shown) = if constant {
            let (sites, feeds_phi) = common::uses_of(ir, v);
            if feeds_phi {
                let t = table.value(v);
                let (bt, bw) = hint_type(program, value.hint);
                (
                    common::agrees(program, sigs, t, table.marks(v).contains(Marks::WIDENED), d),
                    common::agrees(program, sigs, &bt, bw, d),
                    t.java(s),
                )
            } else if sites.is_empty() {
                c.consts_unused += 1;
                continue;
            } else {
                let (bt, bw) = hint_type(program, value.hint);
                let ok = sites.iter().all(|site| {
                    table
                        .const_use(*site)
                        .is_some_and(|t| common::agrees(program, sigs, t, false, d))
                });
                let shown = sites
                    .iter()
                    .map(|site| table.const_use(*site).map_or("?".into(), |t| t.java(s)))
                    .collect::<Vec<_>>()
                    .join(",");
                (
                    ok,
                    common::agrees(program, sigs, &bt, bw, d),
                    format!("uses[{shown}]"),
                )
            }
        } else {
            let t = table.value(v);
            let (bt, bw) = hint_type(program, value.hint);
            (
                common::agrees(program, sigs, t, table.marks(v).contains(Marks::WIDENED), d),
                common::agrees(program, sigs, &bt, bw, d),
                format!("{} {:?}", t.java(s), table.marks(v)),
            )
        };
        if determined {
            c.determined += 1;
            c.determined_ok += u64::from(ok);
            c.base_determined_ok += u64::from(base_ok);
        } else {
            c.inferred += 1;
            c.inferred_ok += u64::from(ok);
            c.base_inferred_ok += u64::from(base_ok);
        }
        if !ok {
            let local = &ir.meta.locals[decls[0].1];
            let name = match local.name {
                dexrs_ir::VarName::Named(n) => s.string(n).to_owned(),
                dexrs_ir::VarName::This => "this".into(),
                dexrs_ir::VarName::Anonymous => "?".into(),
            };
            misses.push(format!(
                "{} {} {v} \"{name}\" ({}) declared {} inferred {shown}",
                if determined { "DETERMINED" } else { "inferred" },
                common::method_name(program, ir),
                match def {
                    Def::Inst(i) => ir.inst(i).unwrap().op.name(),
                    Def::Phi(_) => "phi",
                    Def::Param(_) => "param",
                    Def::Exception(_) => "exception",
                },
                s.type_desc(d),
            ));
        }
        // Generic arguments, reported separately.
        for &(_, l) in decls {
            if let Some(g) = decl.locals.get(l).cloned().flatten() {
                let t = table.value(v);
                if g.is_generic() && ir.meta.locals[l].signature.is_some() && *t != Type::Null {
                    c.generic += 1;
                    // The inferred type, seen as the declared class, has the declared
                    // arguments.
                    let ok = *t == g
                        || match &g {
                            Type::Class { ty, args } => {
                                sigs.as_super(t, *ty).as_deref() == Some(&**args)
                            }
                            _ => false,
                        };
                    c.generic_ok += u64::from(ok);
                    if !ok {
                        misses.push(format!(
                            "generic {} {v} declared {} inferred {}",
                            common::method_name(program, ir),
                            g.java(s),
                            table.value(v).java(s)
                        ));
                    }
                }
            }
        }
    }
    Measured { counts: c, misses }
}

fn run_fixture(
    path: &std::path::Path,
    set: Option<&dexrs_model::ClassSet>,
) -> (Counts, Vec<String>) {
    let artifact = common::open(path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries, set);
    let mut total = Counts::default();
    let mut misses = Vec::new();
    for class in program.classes() {
        let mut failed = 0;
        let irs = common::lift_class(&program, class, &mut failed);
        total.lift_failed += failed;
        let sigs = UnitSignatures::of_irs(&program, irs.iter());
        for ir in &irs {
            let decl = DeclaredTypes::of_method(ir, &program, &sigs);
            let withheld = decl.clone().without_bindings();
            let table = infer(ir, &program, &withheld, &sigs, &mut Fuel::new(50_000_000));
            let mut m = measure_method(&program, &sigs, ir, &decl, &table);
            m.counts.types = table.counts();
            total += m.counts;
            misses.extend(m.misses);
        }
    }
    (total, misses)
}

fn line(name: &str, c: &Counts) -> String {
    let t = &c.types;
    format!(
        "{}\n{:<28}   values: bottom {} holes {} widened {} defaulted {} repaired {} ({} repairs) declared conflicts {}",
        line_measured(name, c),
        "",
        t.bottom,
        t.holes,
        t.widened,
        t.defaulted,
        t.repaired,
        t.repairs,
        t.declared_conflicts
    )
}

fn line_measured(name: &str, c: &Counts) -> String {
    format!(
        "{name:<28} determined {:>5}/{:<5} {:>6.2}% (hints {:>6.2}%)  inferred {:>5}/{:<5} {:>6.2}% (hints {:>6.2}%)  unused consts {:>3}  generic args {}/{}  methods {} (lift failed {})",
        c.determined_ok,
        c.determined,
        pct(c.determined_ok, c.determined),
        pct(c.base_determined_ok, c.determined),
        c.inferred_ok,
        c.inferred,
        pct(c.inferred_ok, c.inferred),
        pct(c.base_inferred_ok, c.inferred),
        c.consts_unused,
        c.generic_ok,
        c.generic,
        c.methods,
        c.lift_failed,
    )
}

fn set_for<'a>(
    fixture_name: &str,
    base: Option<&'a dexrs_model::ClassSet>,
    kotlin_sets: &'a mut BTreeMap<Vec<std::path::PathBuf>, dexrs_model::ClassSet>,
) -> Option<&'a dexrs_model::ClassSet> {
    let Some(rest) = fixture_name.strip_prefix("kotlin-") else {
        return base;
    };
    let set_name = rest.split('.').next().unwrap_or(rest);
    let Ok(jars) = dexrs_testkit::kotlin_fixture_classpath(set_name) else {
        return base;
    };
    if jars.is_empty() {
        return base;
    }
    if !kotlin_sets.contains_key(&jars) {
        let Some(cs) = common::class_set_with_jars(&jars) else {
            return base;
        };
        kotlin_sets.insert(jars.clone(), cs);
    }
    kotlin_sets.get(&jars)
}

#[test]
fn types_oracle_on_the_debug_builds() {
    let set = common::android_set();
    if set.is_none() {
        println!("running without a framework class set");
    }
    // Kotlin d8 and .r8 fixtures keep kotlin-stdlib and their set-specific libraries
    // (kotlinx-coroutines, Compose runtime) on the classpath only; include those jars in
    // their framework class set, cached per distinct classpath.
    let mut kotlin_sets: BTreeMap<Vec<std::path::PathBuf>, dexrs_model::ClassSet> = BTreeMap::new();
    let t = Instant::now();
    let mut measured = Counts::default();
    let mut reported = Counts::default();
    let mut all_misses = Vec::new();
    println!("== measured: d8 --debug builds");
    for f in dexrs_testkit::fixtures() {
        let debug =
            (f.name.starts_with("java-") || f.name.starts_with("kotlin-")) && !f.name.contains('.');
        if !debug {
            continue;
        }
        let fset = set_for(&f.name, set, &mut kotlin_sets);
        let (c, misses) = run_fixture(&f.path, fset);
        println!("{}", line(&f.name, &c));
        measured += c;
        for m in misses {
            all_misses.push(format!("{}: {m}", f.name));
        }
    }
    println!("{}", line("TOTAL (measured)", &measured));
    println!("== reported, not measured: release and R8 builds");
    for f in dexrs_testkit::fixtures() {
        let other = (f.name.starts_with("java-") || f.name.starts_with("kotlin-"))
            && (f.name.ends_with(".release") || f.name.ends_with(".r8"));
        if !other {
            continue;
        }
        let fset = set_for(&f.name, set, &mut kotlin_sets);
        let (c, _) = run_fixture(&f.path, fset);
        println!("{}", line(&f.name, &c));
        reported += c;
    }
    println!("{}", line("TOTAL (reported)", &reported));
    println!(
        "== every disagreement of the measured corpus ({}, generic arguments included)",
        all_misses.len()
    );
    for m in &all_misses {
        println!("  {m}");
    }
    println!("oracle time {:.1} s", t.elapsed().as_secs_f64());
    assert_eq!(
        measured.determined_ok, measured.determined,
        "determined values must agree 100%"
    );
    assert!(
        pct(measured.inferred_ok, measured.inferred) >= 95.0,
        "inferred values agree {:.2}% < 95%",
        pct(measured.inferred_ok, measured.inferred)
    );
}

#[test]
fn constants_and_their_uses_are_found() {
    // A sanity check of the harness itself: every use of a 32- or 64-bit constant has a
    // constant-use entry.
    let mut checked = 0;
    for f in dexrs_testkit::fixtures() {
        if !f.name.starts_with("java-") || f.name.contains('.') {
            continue;
        }
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, common::android_set());
        check_const_uses(&program, &mut checked);
    }
    assert!(checked > 500, "{checked}");
}

fn check_const_uses(program: &Program<'_>, checked: &mut u64) {
    for class in program.classes() {
        let mut failed = 0;
        let irs = common::lift_class(program, class, &mut failed);
        let sigs = UnitSignatures::of_irs(program, irs.iter());
        for ir in &irs {
            let decl = DeclaredTypes::of_method(ir, program, &sigs).without_bindings();
            let table = infer(ir, program, &decl, &sigs, &mut Fuel::unlimited());
            for (i, inst) in ir.insts.iter().enumerate() {
                if let Op::Const { dst, value } = inst.op {
                    if matches!(value, ConstValue::I32(_) | ConstValue::I64(_)) {
                        let (sites, _) = common::uses_of(ir, dst);
                        for site in sites {
                            assert!(
                                table.const_use(site).is_some(),
                                "{} i{i}: no entry at {site}",
                                common::method_name(program, ir)
                            );
                            *checked += 1;
                        }
                    }
                }
            }
        }
    }
}
