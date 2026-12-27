//! The local bindings of `docs/IR.md` §6 on the fixture shapes the contract names:
//! `TryCatch.sharedHandlers` (two handlers sharing a register with the locals of their
//! try blocks), `DebugInfo` of `java-debuginfo` (ranges ended at the defining write, a
//! local starting late, one register holding int, String and long locals) and of
//! `smali-debug` (a `move` binding the parameter to a second local, `.end local` and a
//! local started again on the parameter register, a long local whose high half a later
//! write overwrites), the register reuse of `InvokeDynamic.multiCapture`, which ends
//! the four parameter ranges early, and the stale ranges of
//! `CollectionsKt.destructuring` in `kotlin-collections`, where an `Iterable` and a
//! `List` are not bound to `ArrayList` locals once the framework classes prove they are
//! no subtypes.
//!
//! Each local is shown as `name rN @start..@end` and each bound value by what defines
//! it: `pK` for parameter K, `phi@B` for the phi of the block at B, `exception@B` for a
//! handler's caught exception, otherwise the operation and its code unit.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "tests fail by panicking on the inputs they chose"
)]

use super::common;

use dexrs_ir::{Def, Fuel, MethodIr, ValueId, VarName};
use dexrs_model::classset::{ClassRecord, ClassSetBuilder};
use dexrs_model::{ClassSet, Program};

/// Lifts `method` of fixture `fixture` and calls `check` with it and its program.
fn with_method(fixture: &str, method: &str, check: impl FnOnce(&MethodIr, &Program<'_>)) {
    with_method_in(fixture, None, method, check);
}

/// [`with_method`] with the framework classes of `framework` in the program.
fn with_method_in(
    fixture: &str,
    framework: Option<&ClassSet>,
    method: &str,
    check: impl FnOnce(&MethodIr, &Program<'_>),
) {
    let fixtures = dexrs_testkit::require_fixtures();
    let f = fixtures
        .iter()
        .find(|f| f.name == fixture)
        .unwrap_or_else(|| panic!("no fixture {fixture}"));
    let artifact = common::open(&f.path);
    let entries = common::entries(&artifact);
    let program = common::program_with(&entries, framework);
    let id = program
        .symbols()
        .lookup_method_desc(method)
        .unwrap_or_else(|| panic!("{fixture} has no method {method}"));
    let ir = dexrs_lift::lift_method(&program, id, &mut Fuel::unlimited())
        .unwrap_or_else(|e| panic!("{fixture} {method}: {e}"));
    dexrs_ir::verify_with(&ir, program.symbols()).unwrap();
    check(&ir, &program);
}

/// What defines `v`, as the module documentation spells it.
fn describe(ir: &MethodIr, v: ValueId) -> String {
    match ir.values[v.index()].def {
        Def::Param(k) => format!("p{k}"),
        Def::Phi(i) => format!("phi@{}", ir.blocks[ir.insts[i.index()].block.index()].start),
        Def::Exception(i) => format!("exception@{}", ir.insts[i.index()].at),
        Def::Inst(i) => {
            let inst = &ir.insts[i.index()];
            format!("{}@{}", inst.op.name(), inst.at)
        }
    }
}

/// Every local with its bindings: `name rN @start..@end: value@at, ...`.
fn listing(ir: &MethodIr, program: &Program<'_>) -> Vec<String> {
    let symbols = program.symbols();
    ir.meta
        .locals
        .iter()
        .enumerate()
        .map(|(k, l)| {
            let name = match l.name {
                VarName::This => "this".to_owned(),
                VarName::Anonymous => "_".to_owned(),
                VarName::Named(s) => symbols.get_string(s).unwrap().to_owned(),
            };
            let bound: Vec<String> = ir
                .bindings_of(dexrs_ir::LocalRangeId(k as u32))
                .iter()
                .map(|b| format!("{} @{}", describe(ir, b.value), b.at))
                .collect();
            format!(
                "{name} r{} @{}..@{}: {}",
                l.reg,
                l.start,
                l.end,
                bound.join(", ")
            )
        })
        .collect()
}

#[test]
fn shared_handlers_bind_each_try_value_handler_exception_and_join() {
    with_method(
        "java-trycatch",
        "Lfx/java/trycatch/TryCatch;->sharedHandlers(Ljava/lang/String;Ljava/lang/String;)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    // x = parseInt(a) inside the first try.
                    "x r0 @0004..@0005: invoke@0000 @0004",
                    // The handler's e reuses r0; `x = 0` (the move ending at 0008) belongs
                    // to the x that opens there, as the phi of the join.
                    "e r0 @0006..@0008: exception@0005 @0006",
                    "y r1 @000c..@000d: invoke@0008 @000c",
                    "e r1 @000e..@0010: exception@000d @000e",
                    "x r0 @0008..@0013: phi@0008 @0008",
                    "y r1 @0010..@0013: phi@0010 @0010",
                    "a r3 @0000..@0013: p0 @0000",
                    "b r4 @0000..@0013: p1 @0000",
                ]
            );
            assert_eq!(ir.locals_ended, 0);
        },
    );
}

#[test]
fn debug_info_ranges_bind_where_their_values_are_written() {
    // tmp's range ends where `result = tmp + 1` writes r0: that value opens result.
    with_method(
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->earlyEnd(I)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "tmp r0 @0002..@0004: binary@0000 @0002",
                    "result r0 @0004..@0008: binary@0002 @0004",
                    "tmp2 r1 @0006..@0008: binary@0004 @0006",
                    "result r1 @0008..@0009: binary@0006 @0008",
                    "p r2 @0000..@0009: p0 @0000",
                ]
            );
            assert_eq!(ir.locals_ended, 0);
        },
    );
    // late starts after a move of the parameter, and again at the join's phi.
    with_method(
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->lateStart(I)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "late r0 @0003..@0004: p0 @0003",
                    "late r0 @0005..@0006: phi@0005 @0005",
                    "p r1 @0000..@0006: p0 @0000",
                ]
            );
        },
    );
    // One register holds an int x, then n, then a String x and a long x over r0 and r1.
    with_method(
        "java-debuginfo",
        "Lfx/java/debuginfo/DebugInfo;->reuse(I)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "n r2 @0000..@0003: p0 @0000",
                    "x r0 @0001..@0003: p0 @0001",
                    "n r0 @0003..@001a: binary@0001 @0003",
                    "x r2 @0016..@001a: invoke@0012 @0016",
                    "x r0 @001b..@001c: unary@001a @001b",
                    "n r2 @001a..@001d: invoke@0016 @001a, unary@001b @001c",
                ]
            );
            assert_eq!(ir.locals_ended, 0);
        },
    );
}

#[test]
fn smali_debug_locals_follow_moves_end_local_and_restart() {
    // `move v0, p0` binds the parameter's value to i as well; the ranges of s and w
    // reuse v0 for a String and, as a pair, a long, whose high half `long-to-int v1, v0`
    // then overwrites: that ends w.
    with_method(
        "smali-debug",
        "Lfx/smali/debug/Debug;->reuse(I)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "i r0 @0001..@0003: p0 @0001",
                    "s r0 @0005..@000a: const@0003 @0005",
                    "w r0 @000c..@000e: const@000a @000c",
                    "n r2 @0000..@000f: p0 @0000, binary@0001 @0003, binary@0009 @000a, \
                 binary@000d @000e",
                ]
            );
            assert_eq!(ir.locals_ended, 1);
        },
    );
    // x ends where `.end local p1` stands and `renamed` starts on the same register and
    // value; copy takes it through the move, then the sum written over it.
    with_method(
        "smali-debug",
        "Lfx/smali/debug/Debug;->params(I)I",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "x r2 @0000..@0001: p1 @0000",
                    "copy r0 @0001..@0005: p1 @0001, binary@0001 @0002",
                    "this r1 @0000..@0005: p0 @0000",
                    "renamed r2 @0001..@0005: p1 @0001",
                ]
            );
            assert_eq!(ir.locals_ended, 0);
        },
    );
}

#[test]
fn reused_parameter_registers_end_their_ranges() {
    // d8 shuffles the four captured parameters into one register range before the
    // invoke-custom: every parameter range is ended by a write of another value or a
    // pair over its register, and the locals that open at the invoke take the moved
    // values.
    with_method(
        "java-invokedynamic",
        "Lfx/java/invokedynamic/InvokeDynamic;->multiCapture(IJDLjava/lang/String;)Ljava/util/function/Supplier;",
        |ir, program| {
            assert_eq!(
                listing(ir, program),
                [
                    "c r6 @0000..@0005: p2 @0000",
                    "d r8 @0000..@0005: p3 @0000",
                    "a r3 @0000..@0005: p0 @0000",
                    "b r4 @0000..@0005: p1 @0000",
                    "d r3 @0005..@000a: p3 @0005",
                    "a r4 @0005..@000a: p0 @0005",
                    "b r5 @0005..@000a: p1 @0005",
                    "c r7 @0005..@000a: p2 @0005",
                ]
            );
            assert_eq!(ir.locals_ended, 4);
        },
    );
}

/// A class set of the collection types `destructuring` names: `Iterable`, `Collection`
/// and `List` are interfaces, `ArrayList` a class implementing `List`.
fn collections() -> ClassSet {
    const PUBLIC: u32 = 0x1;
    const INTERFACE: u32 = 0x601;
    const ABSTRACT: u32 = 0x401;
    let object = "Ljava/lang/Object;";
    let record = |descriptor: &str, access: u32, superclass: Option<&str>, interfaces: &[&str]| {
        ClassRecord {
            descriptor: descriptor.into(),
            access,
            superclass: superclass.map(Into::into),
            interfaces: interfaces.iter().map(|&i| i.into()).collect(),
            ..ClassRecord::default()
        }
    };
    let mut builder = ClassSetBuilder::new();
    for class in [
        record(object, PUBLIC, None, &[]),
        record("Ljava/lang/Iterable;", INTERFACE, Some(object), &[]),
        record(
            "Ljava/util/Collection;",
            INTERFACE,
            Some(object),
            &["Ljava/lang/Iterable;"],
        ),
        record(
            "Ljava/util/List;",
            INTERFACE,
            Some(object),
            &["Ljava/util/Collection;"],
        ),
        record(
            "Ljava/util/AbstractCollection;",
            ABSTRACT,
            Some(object),
            &["Ljava/util/Collection;"],
        ),
        record(
            "Ljava/util/AbstractList;",
            ABSTRACT,
            Some("Ljava/util/AbstractCollection;"),
            &["Ljava/util/List;"],
        ),
        record(
            "Ljava/util/ArrayList;",
            PUBLIC,
            Some("Ljava/util/AbstractList;"),
            &["Ljava/util/List;"],
        ),
    ] {
        assert!(builder.add(class).unwrap());
    }
    ClassSet::from_bytes(builder.build().unwrap()).unwrap()
}

#[test]
fn a_supertype_value_in_a_stale_range_is_not_bound() {
    // d8's ranges at the end of the inlined `partition` loop of
    // CollectionsKt.destructuring outlive the register rotation: the check-cast
    // Iterable (an IntRange) and the List parameter are still in registers whose ranges
    // declare an ArrayList. Without the framework classes, Iterable and List are
    // unknown, so neither is provably no ArrayList and both are bound. With them,
    // neither is an ArrayList: they are not bound and end those three ranges.
    const METHOD: &str =
        "Lfx/kotlin/collections/CollectionsKt;->destructuring(Ljava/util/List;Ljava/util/Map;)I";
    let stale = |ir: &MethodIr, program: &Program<'_>| -> Vec<String> {
        listing(ir, program)
            .into_iter()
            .filter(|l| {
                [
                    "first$iv r0 @0152",
                    "second$iv r1 @0156",
                    "first$iv r19 @0163",
                ]
                .iter()
                .any(|range| l.starts_with(range))
            })
            .collect()
    };
    let mut ended = 0;
    with_method("kotlin-collections", METHOD, |ir, program| {
        assert_eq!(
            stale(ir, program),
            [
                "first$iv r0 @0152..@0163: new-instance@0115 @0152, p0 @0162",
                "second$iv r1 @0156..@0163: new-instance@011c @0156, check-cast@0112 @015d",
                "first$iv r19 @0163..@0169: new-instance@0115 @0163, check-cast@0112 @0167",
            ]
        );
        ended = ir.locals_ended;
    });
    let set = collections();
    with_method_in("kotlin-collections", Some(&set), METHOD, |ir, program| {
        assert_eq!(
            stale(ir, program),
            [
                "first$iv r0 @0152..@0163: new-instance@0115 @0152",
                "second$iv r1 @0156..@0163: new-instance@011c @0156",
                "first$iv r19 @0163..@0169: new-instance@0115 @0163",
            ]
        );
        assert_eq!(ir.locals_ended, ended + 3);
    });
}
