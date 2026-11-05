//! Inference over every method of every fixture: no panic, the same table twice
//! (determinism, `docs/TYPES.md` §5), and with the local bindings given, every bound value
//! takes its local's declared type unless it provably conflicts with the bytecode (the
//! conflicts are counted). The counts of `Bottom`, holes, widened, defaulted and repaired
//! values are printed per fixture set.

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

mod common;

use dexrs_ir::{Def, Fuel, Op};
use dexrs_types::{DeclaredTypes, Marks, TypeCounts, UnitSignatures, infer};

#[test]
fn every_fixture_method_infers_deterministically() {
    let set = common::android_set();
    let mut total = TypeCounts::default();
    let (mut methods, mut bound, mut agree, mut conflicts) = (0u64, 0u64, 0u64, 0u64);
    let mut constants = 0u64;
    for f in dexrs_testkit::fixtures() {
        let artifact = common::open(&f.path);
        let entries = common::entries(&artifact);
        let program = common::program(&entries, set);
        let mut counts = TypeCounts::default();
        for class in program.classes() {
            let mut failed = 0;
            let irs = common::lift_class(&program, class, &mut failed);
            let sigs = UnitSignatures::of_irs(&program, irs.iter());
            for ir in &irs {
                methods += 1;
                let decl = DeclaredTypes::of_method(ir, &program, &sigs);
                let a = infer(ir, &program, &decl, &sigs, &mut Fuel::new(10_000_000));
                let b = infer(ir, &program, &decl, &sigs, &mut Fuel::new(10_000_000));
                assert_eq!(
                    a,
                    b,
                    "{}: not deterministic",
                    common::method_name(&program, ir)
                );
                // Rebuilding the unit signatures gives the same table too.
                let sigs2 = UnitSignatures::of_irs(&program, irs.iter());
                let c = infer(ir, &program, &decl, &sigs2, &mut Fuel::new(10_000_000));
                assert_eq!(a, c);
                counts += a.counts();
                // With the bindings, a bound value's type is its owner's declared type.
                for (v, value) in ir.values.iter().enumerate() {
                    let v = dexrs_ir::ValueId(v as u32);
                    let Some(owner) = a.owner(v) else { continue };
                    let constant = matches!(value.def, Def::Inst(i) if matches!(ir.inst(i).unwrap().op, Op::Const { .. }));
                    let Some(d) = ir.meta.locals[owner.index()].ty else {
                        continue;
                    };
                    if constant {
                        // A bound constant takes its local's declared type when every use
                        // agrees with it (`Map<K, V> p = null;`).
                        let declared = decl.locals[owner.index()].clone();
                        let (sites, _) = common::uses_of(ir, v);
                        let all_fit = declared.as_ref().is_some_and(|dt| {
                            sites.iter().all(|s| {
                                a.const_use(*s).is_none_or(|t| {
                                    t == dt || (dt.is_reference() && *t == dexrs_types::Type::Null)
                                })
                            })
                        });
                        if all_fit {
                            constants += 1;
                            assert_eq!(
                                Some(a.value(v)),
                                declared.as_ref(),
                                "{}: bound constant {v}",
                                common::method_name(&program, ir)
                            );
                        }
                        continue;
                    }
                    bound += 1;
                    let w = a.marks(v).contains(Marks::WIDENED);
                    if common::agrees(&program, &sigs, a.value(v), w, d) {
                        agree += 1;
                    } else if a.marks(v).contains(Marks::DECLARED_CONFLICT) {
                        conflicts += 1;
                    } else {
                        panic!(
                            "{}: {v} bound to a {} local is {} without a conflict",
                            common::method_name(&program, ir),
                            program.symbols().type_desc(d),
                            a.value(v).java(program.symbols())
                        );
                    }
                }
            }
        }
        println!(
            "{:<28} bottom {:>3} holes {:>3} widened {:>3} defaulted {:>4} repaired {:>3} ({} repairs) declared conflicts {}",
            f.name,
            counts.bottom,
            counts.holes,
            counts.widened,
            counts.defaulted,
            counts.repaired,
            counts.repairs,
            counts.declared_conflicts
        );
        total += counts;
    }
    println!(
        "{methods} methods; with bindings, {agree} of {bound} bound values take their declared type, {conflicts} conflict with the bytecode, and {constants} bound constants take it; bottom {} holes {} widened {}",
        total.bottom, total.holes, total.widened
    );
    assert!(constants > 100, "{constants}");
    assert!(methods > 9000, "{methods}");
    assert_eq!(agree + conflicts, bound);
}
