//! The fixture shapes that motivated the rules of `docs/TYPES.md` §3 (§6): each method is
//! lifted from its d8 `--debug` build and inferred with its local bindings withheld.
//! Every value a local binds agrees with the local's declared type (the oracle's rule,
//! method by method), nothing is `Bottom` or a hole, javac's code needs no repair, and
//! the shape itself is checked: booleans through `and`/`or`/`xor`, a constant shared by
//! an `int` and a `boolean` use, `float[]` and `double[]` through `aget` and
//! `aget-wide`, boolean conditions, long shifts by an `int`, erasure casts.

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

use super::common;

use dexrs_ir::{BinOp, Def, ElemKind, Fuel, MethodIr, NumKind, Op, Terminator, TypeHint};
use dexrs_model::{Prim, Program};
use dexrs_types::{
    DeclaredTypes, Marks, Type, TypeTable, TypeVarOwner, UnitSignatures, UseAt, UseSite, infer,
};

/// Lifts the method of fixture `fixture` whose descriptor ends with `suffix`, infers it
/// with its bindings withheld, checks the common properties and hands it to `check`.
fn shape(
    fixture: &str,
    suffix: &str,
    check: impl FnOnce(&Program<'_>, &MethodIr, &TypeTable, &UnitSignatures),
) {
    let f = dexrs_testkit::fixtures()
        .into_iter()
        .find(|f| f.name == fixture)
        .unwrap_or_else(|| panic!("no fixture {fixture}"));
    let artifact = common::open(&f.path);
    let entries = common::entries(&artifact);
    let program = common::program(&entries, common::android_set());
    for class in program.classes() {
        let mut failed = 0;
        let irs = common::lift_class(&program, class, &mut failed);
        let Some(ir) = irs
            .iter()
            .find(|ir| common::method_name(&program, ir).ends_with(suffix))
        else {
            continue;
        };
        let sigs = UnitSignatures::of_irs(&program, irs.iter());
        let decl = DeclaredTypes::of_method(ir, &program, &sigs).without_bindings();
        let table = infer(ir, &program, &decl, &sigs, &mut Fuel::new(10_000_000));
        let name = common::method_name(&program, ir);
        assert!(!table.has_bottom(), "{name}: bottom");
        assert_eq!(table.counts().holes, 0, "{name}: holes");
        assert!(
            table
                .repairs()
                .iter()
                .all(|r| r.kind == dexrs_types::RepairKind::ErasureCast),
            "{name}: javac code needs no repair: {:?}",
            table.repairs()
        );
        for b in &ir.local_bindings {
            let local = &ir.meta.locals[b.local.index()];
            let Some(d) = local.ty else { continue };
            if local.start.0 == 0 {
                continue;
            }
            let def = ir.value(b.value).unwrap().def;
            let constant =
                matches!(def, Def::Inst(i) if matches!(ir.inst(i).unwrap().op, Op::Const { .. }));
            let (sites, feeds_phi) = common::uses_of(ir, b.value);
            let ok = if constant && !feeds_phi {
                sites.iter().all(|s| {
                    table
                        .const_use(*s)
                        .is_some_and(|t| common::agrees(&program, &sigs, t, false, d))
                })
            } else {
                let w = table.marks(b.value).contains(Marks::WIDENED);
                common::agrees(&program, &sigs, table.value(b.value), w, d)
            };
            assert!(
                ok,
                "{name}: {} declared {} inferred {}",
                b.value,
                program.symbols().type_desc(d),
                table.value(b.value).java(program.symbols())
            );
        }
        check(&program, ir, &table, &sigs);
        return;
    }
    panic!("no method {suffix} in {fixture}");
}

/// The values defined by instructions matching `f`.
fn defined_by(ir: &MethodIr, f: impl Fn(&Op) -> bool) -> Vec<dexrs_ir::ValueId> {
    ir.insts
        .iter()
        .filter(|i| f(&i.op))
        .filter_map(|i| i.op.dst())
        .collect()
}

fn logic(op: &Op) -> bool {
    matches!(
        op,
        Op::Binary {
            op: BinOp::And | BinOp::Or | BinOp::Xor,
            kind: NumKind::Int,
            ..
        }
    )
}

#[test]
fn byte_short_and_char_arithmetic() {
    for m in [
        "byteOps(BB)B",
        "shortOps(SS)S",
        "charOps(CC)C",
        "implicit(BSCIF)J",
        "unsigned(BCS)I",
    ] {
        shape("java-types", m, |_, ir, t, _| {
            // Int arithmetic over narrow operands gives int; only conversions give the
            // narrow types.
            for v in defined_by(ir, |op| {
                matches!(
                    op,
                    Op::Binary {
                        kind: NumKind::Int,
                        op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shr,
                        ..
                    }
                )
            }) {
                assert_eq!(t.value(v), &Type::Prim(Prim::Int), "{m}");
            }
        });
    }
}

#[test]
fn compound_assignment_on_narrow_fields() {
    shape("java-types", "compoundNarrow(I)V", |_, ir, t, _| {
        for inst in &ir.insts {
            if let Op::InstancePut {
                kind: ElemKind::Byte,
                value,
                ..
            } = inst.op
            {
                assert_eq!(t.value(value), &Type::Prim(Prim::Byte));
            }
        }
    });
}

#[test]
fn boolean_operators_and_boolean_conditions() {
    shape("java-types", "boolOps(ZZ)Z", |_, ir, t, _| {
        let ops = defined_by(ir, logic);
        assert!(!ops.is_empty());
        for v in ops {
            assert_eq!(t.value(v), &Type::Prim(Prim::Boolean));
        }
    });
    shape("java-conditions", "eager(ZZZ)Z", |_, ir, t, _| {
        let ops = defined_by(ir, logic);
        assert_eq!(ops.len(), 3);
        for v in ops {
            assert_eq!(t.value(v), &Type::Prim(Prim::Boolean));
        }
    });
    // `boolean lt = a < b; if (lt)`: if-eqz on a boolean.
    shape("java-conditions", "viaLocal(II)I", |_, ir, t, _| {
        let mut tested = 0;
        for b in &ir.blocks {
            if let Terminator::If { lhs, rhs: None, .. } = b.term {
                if matches!(ir.value(lhs).unwrap().def, Def::Phi(_)) {
                    assert_eq!(t.value(lhs), &Type::Prim(Prim::Boolean));
                    tested += 1;
                }
            }
        }
        assert!(tested >= 2, "{tested}");
    });
    // `(a < b) == (b < c)`: if-eq or if-ne on two booleans.
    shape("java-conditions", "compareCompares(III)Z", |_, ir, t, _| {
        let mut tested = 0;
        for b in &ir.blocks {
            if let Terminator::If {
                lhs,
                rhs: Some(rhs),
                ..
            } = b.term
            {
                if matches!(ir.value(lhs).unwrap().def, Def::Phi(_)) {
                    assert_eq!(t.value(lhs), &Type::Prim(Prim::Boolean));
                    assert_eq!(t.value(rhs), &Type::Prim(Prim::Boolean));
                    tested += 1;
                }
            }
        }
        assert_eq!(tested, 1);
    });
}

#[test]
fn characters_through_calls_and_arithmetic() {
    shape(
        "java-strings",
        "digitSum(Ljava/lang/String;)I",
        |p, ir, t, _| {
            let s = p.symbols();
            let char_at = defined_by(ir, |op| {
                matches!(op, Op::Invoke { target: dexrs_ir::InvokeTarget::Method(m), .. }
                if s.method_descriptor(*m).contains("charAt"))
            });
            assert_eq!(char_at.len(), 1);
            assert_eq!(t.value(char_at[0]), &Type::Prim(Prim::Char));
        },
    );
    shape("java-debuginfo", "manyLocals(I)J", |_, _, _, _| {});
}

#[test]
fn one_constant_shared_by_an_int_and_a_boolean_use() {
    shape(
        "java-strings",
        "builder(Ljava/lang/String;[C)Ljava/lang/String;",
        |_, ir, t, _| {
            let mut shared = false;
            for (i, inst) in ir.insts.iter().enumerate() {
                let Op::Const { dst, .. } = inst.op else {
                    continue;
                };
                let (sites, _) = common::uses_of(ir, dst);
                let types: Vec<&Type> = sites.iter().filter_map(|s| t.const_use(*s)).collect();
                if types.contains(&&Type::Prim(Prim::Int))
                    && types.contains(&&Type::Prim(Prim::Boolean))
                {
                    shared = true;
                    let _ = i;
                }
            }
            assert!(shared, "a constant used as int and boolean");
        },
    );
}

#[test]
fn float_and_double_arrays_through_aget() {
    shape("java-arrays", "scaleFloat([FIF)F", |_, ir, t, _| {
        let gets = defined_by(ir, |op| {
            matches!(
                op,
                Op::ArrayGet {
                    kind: ElemKind::Int,
                    ..
                }
            )
        });
        assert!(!gets.is_empty());
        for v in gets {
            assert_eq!(t.value(v), &Type::Prim(Prim::Float));
        }
    });
    shape("java-arrays", "accumulateDouble([DD)D", |_, ir, t, _| {
        let gets = defined_by(ir, |op| {
            matches!(
                op,
                Op::ArrayGet {
                    kind: ElemKind::Wide,
                    ..
                }
            )
        });
        assert!(!gets.is_empty());
        for v in gets {
            assert_eq!(t.value(v), &Type::Prim(Prim::Double));
        }
    });
    shape("java-arrays", "negateShort([SI)S", |_, ir, t, _| {
        let gets = defined_by(ir, |op| {
            matches!(
                op,
                Op::ArrayGet {
                    kind: ElemKind::Short,
                    ..
                }
            )
        });
        assert!(!gets.is_empty());
        for v in gets {
            assert_eq!(t.value(v), &Type::Prim(Prim::Short));
        }
    });
}

#[test]
fn long_shifts_by_an_int() {
    shape("java-arith", "longBinary(JJI)J", |_, ir, t, _| {
        let mut shifts = 0;
        for (i, inst) in ir.insts.iter().enumerate() {
            if let Op::Binary {
                dst,
                op: BinOp::Shl | BinOp::Shr | BinOp::Ushr,
                kind: NumKind::Long,
                rhs,
                ..
            } = inst.op
            {
                shifts += 1;
                assert_eq!(t.value(dst), &Type::Prim(Prim::Long));
                let site = UseSite {
                    at: UseAt::Inst(dexrs_ir::InstId(i as u32)),
                    slot: 1,
                };
                let amount = t.const_use(site).unwrap_or_else(|| t.value(rhs));
                assert_eq!(amount, &Type::Prim(Prim::Int));
            }
        }
        assert_eq!(shifts, 3);
    });
}

#[test]
fn erasure_casts_take_the_type_variable() {
    // `T best = xs.get(0)` with `T extends Comparable<T>`: javac casts to Comparable,
    // the erasure of T; the cast's result is T and it does not print.
    shape(
        "java-generics",
        "max(Ljava/util/List;)Ljava/lang/Comparable;",
        |_, ir, t, _| {
            assert_eq!(t.erasure_casts().len(), 2);
            for c in t.erasure_casts() {
                assert!(!c.printed);
                assert!(matches!(
                    c.ty,
                    Type::TypeVar(v) if matches!(v.owner, TypeVarOwner::Method(m) if m == ir.method)
                ));
                let Op::CheckCast { dst, .. } = ir.inst(c.inst).unwrap().op else {
                    panic!("not a cast");
                };
                assert_eq!(t.value(dst), &c.ty);
            }
            // The result's declared type is T too.
            for b in &ir.blocks {
                if let Terminator::Return(Some(v)) = b.term {
                    assert!(matches!(t.value(v), Type::TypeVar(_)));
                }
            }
        },
    );
    shape(
        "java-annotations",
        "generic(Ljava/util/List;)Ljava/lang/Comparable;",
        |_, ir, t, _| {
            assert_eq!(t.erasure_casts().len(), 1, "{:?}", t.erasure_casts());
            let c = &t.erasure_casts()[0];
            assert!(!c.printed);
            assert!(matches!(c.ty, Type::TypeVar(_)));
            assert!(ir.values.iter().all(|v| v.hint != TypeHint::Unknown));
        },
    );
}
