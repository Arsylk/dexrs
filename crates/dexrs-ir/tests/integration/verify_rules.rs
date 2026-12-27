//! One failing input per invariant of `docs/IR.md` §4 (and per structural rule), each a
//! one-change mutation of a method that verifies, and the precise error it gets.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on methods they built themselves"
)]

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    ArrayData, ArrayDataId, BinOp, Block, BlockId, Catch, Cond, ConstValue, Def, EdgeKind,
    ElemKind, Inst, InstId, Invariant, InvokeKind, InvokeTarget, IrBuilder, MethodIr, MethodMeta,
    NameTable, NumKind, Op, Operands, Pred, RegWidth, Succ, SwitchCase, SwitchId, SwitchTable,
    Terminator, TypeHint, Value, ValueId, VerifyError, verify, verify_with,
};
use dexrs_model::{FieldId, MethodId, Prim, TypeId};

/// The ids of [`base`]: blocks B0..B6, values v0..v10, instructions i0..i8.
struct Base {
    ir: MethodIr,
    names: NameTable,
    e: TypeId,
    void_static: MethodId,
    four_params: MethodId,
    returns_int: MethodId,
}

const B: [BlockId; 7] = [
    BlockId(0),
    BlockId(1),
    BlockId(2),
    BlockId(3),
    BlockId(4),
    BlockId(5),
    BlockId(6),
];

fn v(i: u32) -> ValueId {
    ValueId(i)
}

fn i(k: u32) -> InstId {
    InstId(k)
}

/// `Lp/S;->m(IJ)V`, an instance method:
///
/// ```text
/// B0 @0000:            v0 this, v1 = param I, v2 = param J
///   v3 = const 0                                   (i0)
///   if eqz v1 -> B2 else B1
/// B1 @0002  preds: B0(iffalse):
///   v4 = add.int v1, v3                            (i1)
///   goto B3
/// B2 @0004  preds: B0(iftrue):
///   v5 = invoke-static f(I)I {v1}                  (i2)
///   falls through to B3; catch Lp/E; -> B5
/// B3 @0006  preds: B1(jump) B2(fallthrough) B4(jump):
///   v6 = phi [v4, v5, v6]                          (i3)
///   switch v6 [0: B4, 1: B4] default B6
/// B4 @0009  preds: B3(case 0) B3(case 1):
///   v7 = add.long v2, v2                           (i4)
///   goto B3
/// B5 @000b  preds: B2(catch Lp/E;):
///   v8 = phi [v1]                                  (i5)
///   v9 = exception                                 (i6)
///   throw v9
/// B6 @000d  preds: B3(default):
///   v10 = new-array v3, [I                         (i7)
///   fill-array-data v10, ad0                       (i8)
///   return
/// ```
fn base() -> Base {
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "m", "V", &["I", "J"]);
    let f = names.add_method("Lp/S;", "f", "I", &["I"]);
    let void_static = names.add_method("Lp/S;", "g", "V", &["I"]);
    let four_params = names.add_method("Lp/S;", "n", "V", &["I", "J", "I", "I"]);
    let returns_int = names.add_method("Lp/S;", "r", "I", &["I", "J"]);
    let s = names.add_type("Lp/S;");
    let int = names.add_type("I");
    let long = names.add_type("J");
    let e = names.add_type("Lp/E;");
    let arr = names.add_type("[I");

    let meta = MethodMeta {
        registers: 8,
        ins: 4,
        outs: 1,
        units: 16,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    for start in [0, 2, 4, 6, 9, 11, 13] {
        b.new_block(CodeUnit(start));
    }
    let _this = b.new_param(TypeHint::Exact(s));
    let a = b.new_param(TypeHint::Exact(int));
    let w = b.new_param(TypeHint::Exact(long));
    let zero = b.new_value(TypeHint::Int32);
    b.push_inst(
        B[0],
        Op::Const {
            dst: zero,
            value: ConstValue::I32(0),
        },
        CodeUnit(0),
    );
    let iff = Terminator::If {
        cond: Cond::Eq,
        lhs: a,
        rhs: None,
        then_: B[2],
        else_: B[1],
    };
    b.set_term(B[0], iff, Some(CodeUnit(1)));

    let sum = b.new_value(TypeHint::Int32);
    let add = Op::Binary {
        dst: sum,
        op: BinOp::Add,
        kind: NumKind::Int,
        lhs: a,
        rhs: zero,
    };
    b.push_inst(B[1], add, CodeUnit(2));
    b.set_term(B[1], Terminator::Goto(B[3]), Some(CodeUnit(3)));

    let call = b.new_value(TypeHint::Int32);
    let args = b.operands(&[a]);
    let invoke = Op::Invoke {
        dst: Some(call),
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(f),
        args,
    };
    b.push_inst(B[2], invoke, CodeUnit(4));
    assert!(b.add_catch(B[2], Some(e), B[5]));
    b.set_term(B[2], Terminator::Goto(B[3]), None);

    let phi_v = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        B[3],
        Op::Phi {
            dst: phi_v,
            args: Operands::EMPTY,
        },
        CodeUnit(6),
    );
    let cases = vec![
        SwitchCase {
            key: 0,
            target: B[4],
        },
        SwitchCase {
            key: 1,
            target: B[4],
        },
    ];
    let table = b.add_switch_table(SwitchTable { cases });
    b.set_term(
        B[3],
        Terminator::Switch {
            key: phi_v,
            table,
            default: B[6],
        },
        Some(CodeUnit(7)),
    );

    let wide = b.new_value(TypeHint::Wide);
    let add_long = Op::Binary {
        dst: wide,
        op: BinOp::Add,
        kind: NumKind::Long,
        lhs: w,
        rhs: w,
    };
    b.push_inst(B[4], add_long, CodeUnit(9));
    b.set_term(B[4], Terminator::Goto(B[3]), Some(CodeUnit(10)));
    assert_eq!(b.preds(B[3]).len(), 3);
    b.set_phi_args(phi, &[sum, call, phi_v]);

    let handler_phi_v = b.new_value(TypeHint::Int32);
    let handler_phi = b.push_inst(
        B[5],
        Op::Phi {
            dst: handler_phi_v,
            args: Operands::EMPTY,
        },
        CodeUnit(11),
    );
    b.set_phi_args(handler_phi, &[a]);
    let exc = b.new_value(TypeHint::Exact(e));
    b.push_inst(B[5], Op::Exception { dst: exc }, CodeUnit(11));
    b.set_term(B[5], Terminator::Throw(exc), Some(CodeUnit(12)));

    let array = b.new_value(TypeHint::Exact(arr));
    b.push_inst(
        B[6],
        Op::NewArray {
            dst: array,
            ty: arr,
            len: zero,
        },
        CodeUnit(13),
    );
    let data = b.add_array_data(ArrayData {
        element_width: 4,
        data: vec![1, 0, 0, 0, 2, 0, 0, 0],
    });
    b.push_inst(B[6], Op::FillArrayData { array, data }, CodeUnit(14));
    b.set_term(B[6], Terminator::Return(None), Some(CodeUnit(15)));

    let ir = b.finish().unwrap();
    Base {
        ir,
        names,
        e,
        void_static,
        four_params,
        returns_int,
    }
}

/// Appends a value defined by `def`.
fn add_value(ir: &mut MethodIr, def: Def, hint: TypeHint) -> ValueId {
    ir.values.push(Value { def, hint });
    ValueId(ir.values.len() as u32 - 1)
}

/// Appends an instruction to the arena and lists it at `pos` in `block`.
fn add_inst(ir: &mut MethodIr, block: BlockId, pos: usize, op: Op, at: u32) -> InstId {
    ir.insts.push(Inst {
        op,
        block,
        at: CodeUnit(at),
    });
    let id = InstId(ir.insts.len() as u32 - 1);
    ir.blocks[block.index()].insts.insert(pos, id);
    id
}

/// Appends a constant, defining a new value, at `pos` in `block`.
fn add_const(ir: &mut MethodIr, block: BlockId, pos: usize, at: u32) -> (InstId, ValueId) {
    let inst = InstId(ir.insts.len() as u32);
    let value = add_value(ir, Def::Inst(inst), TypeHint::Int32);
    add_inst(
        ir,
        block,
        pos,
        Op::Const {
            dst: value,
            value: ConstValue::I32(5),
        },
        at,
    );
    (inst, value)
}

fn block(ir: &mut MethodIr, b: usize) -> &mut Block {
    &mut ir.blocks[b]
}

fn set_op(ir: &mut MethodIr, k: u32, op: Op) {
    ir.insts[k as usize].op = op;
}

fn set_phi_args(ir: &mut MethodIr, k: u32, args: &[ValueId]) {
    let start = ir.operands.len() as u32;
    ir.operands.extend_from_slice(args);
    if let Op::Phi { args: ops, .. } = &mut ir.insts[k as usize].op {
        *ops = Operands {
            start,
            len: args.len() as u32,
        };
    }
}

fn rejected(ir: &MethodIr) -> VerifyError {
    verify(ir).expect_err("the mutated method breaks a rule")
}

fn rejected_with(ir: &MethodIr, names: &NameTable) -> VerifyError {
    verify(ir).expect("verify alone accepts what only the symbols refute");
    verify_with(ir, names).expect_err("the mutated method breaks a rule")
}

#[test]
fn the_base_method_verifies() {
    let base = base();
    verify(&base.ir).unwrap();
    verify_with(&base.ir, &base.names).unwrap();
    assert_eq!(base.ir.insts.len(), 9);
    assert_eq!(base.ir.values.len(), 11);
    let b3: Vec<_> = base.ir.blocks[3]
        .preds
        .iter()
        .map(|p| (p.block.0, p.edge))
        .collect();
    assert_eq!(
        b3,
        [
            (1, EdgeKind::Jump),
            (2, EdgeKind::Fallthrough),
            (4, EdgeKind::Jump)
        ]
    );
    let b4: Vec<_> = base.ir.blocks[4].preds.iter().map(|p| p.edge).collect();
    assert_eq!(
        b4,
        [EdgeKind::Switch(0), EdgeKind::Switch(1)],
        "a multi-edge appears once per edge"
    );
}

// ---- structure ----

#[test]
fn a_method_without_blocks() {
    let mut ir = base().ir;
    ir.blocks.clear();
    assert_eq!(rejected(&ir), VerifyError::NoBlocks);
}

#[test]
fn an_entry_that_names_no_block() {
    let mut ir = base().ir;
    ir.entry = BlockId(99);
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::EntryOutOfRange {
            entry: BlockId(99),
            blocks: 7
        }
    );
    assert_eq!(e.invariant(), Invariant::Structure);
}

#[test]
fn block_references_that_name_no_block() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 1).term = Terminator::Goto(BlockId(99));
    assert_eq!(
        rejected(&ir),
        VerifyError::BlockOutOfRange {
            block: B[1],
            target: BlockId(99),
            site: "terminator"
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 2).catches[0].handler = BlockId(98);
    assert_eq!(
        rejected(&ir),
        VerifyError::BlockOutOfRange {
            block: B[2],
            target: BlockId(98),
            site: "catches"
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 1).succs[0].block = BlockId(97);
    assert_eq!(
        rejected(&ir),
        VerifyError::BlockOutOfRange {
            block: B[1],
            target: BlockId(97),
            site: "succs"
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 3).preds[0].block = BlockId(96);
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::BlockOutOfRange {
            block: B[3],
            target: BlockId(96),
            site: "preds"
        }
    );
    assert_eq!(e.block(), Some(B[3]));
}

#[test]
fn switch_tables_must_name_blocks_and_ascend() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.switch_tables[0].cases[0].target = BlockId(50);
    assert_eq!(
        rejected(&ir),
        VerifyError::SwitchTargetOutOfRange {
            table: SwitchId(0),
            target: BlockId(50)
        }
    );
    let mut ir = base.ir.clone();
    ir.switch_tables[0].cases[1].key = 0;
    assert_eq!(
        rejected(&ir),
        VerifyError::SwitchKeysNotAscending {
            table: SwitchId(0),
            index: 1
        }
    );
    let mut ir = base.ir.clone();
    if let Terminator::Switch { table, .. } = &mut block(&mut ir, 3).term {
        *table = SwitchId(5);
    }
    assert_eq!(
        rejected(&ir),
        VerifyError::SwitchOutOfRange {
            block: B[3],
            table: SwitchId(5)
        }
    );
}

#[test]
fn array_payloads_hold_whole_elements_of_a_dalvik_width() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.array_data[0].element_width = 3;
    assert_eq!(
        rejected(&ir),
        VerifyError::BadArrayData {
            data: ArrayDataId(0),
            element_width: 3,
            len: 8
        }
    );
    let mut ir = base.ir.clone();
    ir.array_data[0].data.pop();
    assert!(matches!(
        rejected(&ir),
        VerifyError::BadArrayData { len: 7, .. }
    ));
    let mut ir = base.ir.clone();
    set_op(
        &mut ir,
        8,
        Op::FillArrayData {
            array: v(10),
            data: ArrayDataId(7),
        },
    );
    assert_eq!(
        rejected(&ir),
        VerifyError::ArrayDataOutOfRange {
            block: B[6],
            inst: i(8),
            data: ArrayDataId(7)
        }
    );
}

#[test]
fn every_instruction_is_listed_once_by_its_block() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 1).insts.push(InstId(99));
    assert_eq!(
        rejected(&ir),
        VerifyError::InstOutOfRange {
            block: B[1],
            inst: InstId(99)
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 1).insts.push(i(0));
    assert_eq!(
        rejected(&ir),
        VerifyError::InstListedTwice {
            inst: i(0),
            first: B[0],
            second: B[1]
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 1).insts.clear();
    assert_eq!(
        rejected(&ir),
        VerifyError::InstNotListed {
            inst: i(1),
            block: B[1]
        }
    );
    let mut ir = base.ir.clone();
    ir.insts[1].block = B[2];
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::InstInWrongBlock {
            inst: i(1),
            listed_in: B[1],
            block: B[2]
        }
    );
    assert_eq!((e.block(), e.inst()), (Some(B[1]), Some(i(1))));
}

#[test]
fn values_named_anywhere_must_exist() {
    let base = base();
    let mut ir = base.ir.clone();
    set_op(
        &mut ir,
        1,
        Op::Binary {
            dst: v(4),
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: v(1),
            rhs: v(99),
        },
    );
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::ValueOutOfRange {
            value: v(99),
            block: Some(B[1]),
            inst: Some(i(1))
        }
    );
    assert_eq!(e.value(), Some(v(99)));
    let mut ir = base.ir.clone();
    if let Terminator::Switch { key, .. } = &mut block(&mut ir, 3).term {
        *key = v(98);
    }
    assert_eq!(
        rejected(&ir),
        VerifyError::ValueOutOfRange {
            value: v(98),
            block: Some(B[3]),
            inst: None
        }
    );
    let mut ir = base.ir.clone();
    ir.params.push(v(97));
    assert_eq!(
        rejected(&ir),
        VerifyError::ValueOutOfRange {
            value: v(97),
            block: None,
            inst: None
        }
    );
}

#[test]
fn operations_have_a_dalvik_form() {
    let base = base();
    let mut ir = base.ir.clone();
    set_op(
        &mut ir,
        1,
        Op::Binary {
            dst: v(4),
            op: BinOp::Xor,
            kind: NumKind::Float,
            lhs: v(1),
            rhs: v(3),
        },
    );
    assert_eq!(
        rejected(&ir),
        VerifyError::IntegralOnlyOp {
            block: B[1],
            inst: i(1),
            op: BinOp::Xor,
            kind: NumKind::Float
        }
    );
    let mut ir = base.ir.clone();
    if let Op::Invoke { kind, .. } = &mut ir.insts[2].op {
        *kind = InvokeKind::Polymorphic;
    }
    assert_eq!(
        rejected(&ir),
        VerifyError::InvokeTargetMismatch {
            block: B[2],
            inst: i(2),
            kind: InvokeKind::Polymorphic
        }
    );
}

#[test]
fn symbols_must_be_in_the_table() {
    let base = base();
    let mut ir = base.ir.clone();
    if let Op::Invoke { target, .. } = &mut ir.insts[2].op {
        *target = InvokeTarget::Method(MethodId(99));
    }
    let e = rejected_with(&ir, &base.names);
    assert_eq!(
        e,
        VerifyError::UnknownSymbol {
            what: "method",
            id: 99
        }
    );
    assert_eq!(e.invariant(), Invariant::Structure);
}

// ---- 1: definitions ----

#[test]
fn a_def_must_define_its_value() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.values[4].def = Def::Inst(i(0));
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::DefMismatch {
            value: v(4),
            def: Def::Inst(i(0))
        }
    );
    assert_eq!(e.invariant().number(), Some(1));
    let mut ir = base.ir.clone();
    ir.values[6].def = Def::Inst(i(3));
    assert_eq!(
        rejected(&ir),
        VerifyError::DefMismatch {
            value: v(6),
            def: Def::Inst(i(3))
        }
    );
    let mut ir = base.ir.clone();
    ir.values[3].def = Def::Param(9);
    assert_eq!(
        rejected(&ir),
        VerifyError::DefMismatch {
            value: v(3),
            def: Def::Param(9)
        }
    );
}

#[test]
fn a_value_is_defined_once() {
    let base = base();
    let mut ir = base.ir.clone();
    let dup = add_inst(
        &mut ir,
        B[1],
        1,
        Op::Const {
            dst: v(3),
            value: ConstValue::I32(1),
        },
        2,
    );
    assert_eq!(
        rejected(&ir),
        VerifyError::DefinedElsewhere {
            value: v(3),
            inst: dup,
            block: B[1],
            def: Def::Inst(i(0))
        }
    );
    let mut ir = base.ir.clone();
    ir.params.push(v(1));
    assert_eq!(
        rejected(&ir),
        VerifyError::ParamMismatch {
            index: 3,
            value: v(1)
        }
    );
}

// ---- 4: edges ----

#[test]
fn no_placeholder_terminator_remains() {
    let mut ir = base().ir;
    block(&mut ir, 6).term = Terminator::Unreachable;
    let e = rejected(&ir);
    assert_eq!(e, VerifyError::PlaceholderTerminator { block: B[6] });
    assert_eq!(e.invariant().number(), Some(4));
}

#[test]
fn catch_types_are_distinct_and_the_catch_all_comes_last() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 2).catches.push(Catch {
        ty: Some(base.e),
        handler: B[5],
    });
    assert_eq!(
        rejected(&ir),
        VerifyError::DuplicateCatch {
            block: B[2],
            index: 1,
            ty: Some(base.e)
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 2).catches.insert(
        0,
        Catch {
            ty: None,
            handler: B[5],
        },
    );
    assert_eq!(
        rejected(&ir),
        VerifyError::CatchAfterCatchAll {
            block: B[2],
            index: 1
        }
    );
}

#[test]
fn succs_are_what_the_terminator_and_catches_imply() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 1).term_at = None;
    assert_eq!(
        rejected(&ir),
        VerifyError::SuccsMismatch {
            block: B[1],
            index: 0,
            expected: Some(Succ {
                block: B[3],
                edge: EdgeKind::Fallthrough
            }),
            found: Some(Succ {
                block: B[3],
                edge: EdgeKind::Jump
            }),
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 0).succs.swap(0, 1);
    assert!(
        matches!(rejected(&ir), VerifyError::SuccsMismatch { block, index: 0, .. } if block == B[0])
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 2).succs.pop();
    assert!(matches!(
        rejected(&ir),
        VerifyError::SuccsMismatch {
            index: 1,
            found: None,
            expected: Some(Succ {
                edge: EdgeKind::Catch(_),
                ..
            }),
            ..
        }
    ));
}

#[test]
fn preds_are_the_transpose_of_succs() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 3).preds.remove(2);
    assert_eq!(
        rejected(&ir),
        VerifyError::PredsMismatch {
            block: B[3],
            pred: Pred {
                block: B[4],
                edge: EdgeKind::Jump
            },
            expected: 1,
            found: 0
        }
    );
    // The two edges of a multi-edge are distinct entries.
    let mut ir = base.ir.clone();
    block(&mut ir, 4).preds[1].edge = EdgeKind::Switch(0);
    assert_eq!(
        rejected(&ir),
        VerifyError::PredsMismatch {
            block: B[4],
            pred: Pred {
                block: B[3],
                edge: EdgeKind::Switch(0)
            },
            expected: 1,
            found: 2
        }
    );
    // Order does not matter.
    let mut ir = base.ir.clone();
    block(&mut ir, 4).preds.reverse();
    verify(&ir).unwrap();
}

#[test]
fn the_entry_has_no_predecessors() {
    let mut ir = base().ir;
    // B4 jumps to the entry instead of B3.
    block(&mut ir, 4).term = Terminator::Goto(B[0]);
    block(&mut ir, 4).succs = vec![Succ {
        block: B[0],
        edge: EdgeKind::Jump,
    }];
    block(&mut ir, 0).preds = vec![Pred {
        block: B[4],
        edge: EdgeKind::Jump,
    }];
    block(&mut ir, 3).preds.pop();
    assert_eq!(
        rejected(&ir),
        VerifyError::EntryHasPreds {
            block: B[0],
            pred: Pred {
                block: B[4],
                edge: EdgeKind::Jump
            }
        }
    );
}

#[test]
fn every_block_is_reachable() {
    let mut ir = base().ir;
    ir.blocks.push(Block {
        insts: Vec::new(),
        term: Terminator::Return(None),
        term_at: Some(CodeUnit(15)),
        preds: Vec::new(),
        succs: Vec::new(),
        catches: Vec::new(),
        start: CodeUnit(15),
    });
    assert_eq!(
        rejected(&ir),
        VerifyError::UnreachableBlock { block: BlockId(7) }
    );
}

// ---- 3: phis and handlers ----

#[test]
fn phis_come_first() {
    let mut ir = base().ir;
    add_const(&mut ir, B[3], 0, 6);
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::PhiAfterNonPhi {
            block: B[3],
            inst: i(3)
        }
    );
    assert_eq!(e.invariant().number(), Some(3));
}

#[test]
fn a_phi_has_one_argument_per_predecessor() {
    let mut ir = base().ir;
    set_phi_args(&mut ir, 3, &[v(4), v(5)]);
    assert_eq!(
        rejected(&ir),
        VerifyError::PhiArity {
            block: B[3],
            inst: i(3),
            args: 2,
            preds: 3
        }
    );
}

#[test]
fn the_entry_has_no_phi() {
    // Lp/S;->m()I: B0 @0000 holds `v0 = phi []` and returns it. The phi has as many
    // arguments as the entry has predecessors, none, and merges nothing.
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "m", "I", &[]);
    let meta = MethodMeta {
        registers: 1,
        units: 2,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    let entry = b.new_block(CodeUnit(0));
    let v = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        entry,
        Op::Phi {
            dst: v,
            args: Operands::EMPTY,
        },
        CodeUnit(0),
    );
    b.set_term(entry, Terminator::Return(Some(v)), Some(CodeUnit(0)));
    let ir = b.finish().unwrap();
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::PhiWithoutPredecessors {
            block: entry,
            inst: phi
        }
    );
    assert_eq!(e.invariant().number(), Some(3));
    assert_eq!(
        e.to_string(),
        "invariant 3 (phis and handlers): phi i0 in B0 merges nothing: the block has no predecessors"
    );
    assert_eq!(verify_with(&ir, &names), Err(e));
}

#[test]
fn exceptions_appear_only_in_handlers() {
    let mut ir = base().ir;
    let inst = InstId(ir.insts.len() as u32);
    let value = add_value(&mut ir, Def::Exception(inst), TypeHint::Ref);
    add_inst(&mut ir, B[6], 0, Op::Exception { dst: value }, 13);
    assert_eq!(
        rejected(&ir),
        VerifyError::ExceptionOutsideHandler { block: B[6], inst }
    );
}

#[test]
fn the_exception_comes_right_after_the_phis_and_once() {
    let base = base();
    let mut ir = base.ir.clone();
    add_const(&mut ir, B[5], 1, 11);
    assert_eq!(
        rejected(&ir),
        VerifyError::ExceptionMisplaced {
            block: B[5],
            inst: i(6),
            position: 2,
            phis: 1
        }
    );
    let mut ir = base.ir.clone();
    let inst = InstId(ir.insts.len() as u32);
    let value = add_value(&mut ir, Def::Exception(inst), TypeHint::Exact(base.e));
    add_inst(&mut ir, B[5], 2, Op::Exception { dst: value }, 11);
    assert_eq!(
        rejected(&ir),
        VerifyError::ExceptionMisplaced {
            block: B[5],
            inst,
            position: 2,
            phis: 1
        }
    );
}

#[test]
fn a_handler_has_an_exception() {
    let mut ir = base().ir;
    set_op(
        &mut ir,
        6,
        Op::Const {
            dst: v(9),
            value: ConstValue::I32(0),
        },
    );
    ir.values[9].def = Def::Inst(i(6));
    assert_eq!(rejected(&ir), VerifyError::ExceptionMissing { block: B[5] });
}

#[test]
fn handlers_are_entered_only_through_catch_edges() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 0).catches.push(Catch {
        ty: Some(base.e),
        handler: B[1],
    });
    block(&mut ir, 0).succs.push(Succ {
        block: B[1],
        edge: EdgeKind::Catch(Some(base.e)),
    });
    block(&mut ir, 1).preds.push(Pred {
        block: B[0],
        edge: EdgeKind::Catch(Some(base.e)),
    });
    assert_eq!(
        rejected(&ir),
        VerifyError::HandlerEnteredNormally {
            block: B[1],
            pred: Pred {
                block: B[0],
                edge: EdgeKind::IfFalse
            }
        }
    );
}

#[test]
fn the_exception_is_hinted_by_its_catch_types() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.values[9].hint = TypeHint::Ref;
    assert_eq!(
        rejected(&ir),
        VerifyError::ExceptionHint {
            block: B[5],
            inst: i(6),
            value: v(9),
            found: TypeHint::Ref,
            expected: Some(TypeHint::Exact(base.e)),
        }
    );
    // A catch-all handler holds a Throwable: any Exact without symbols, the descriptor
    // with them.
    let mut ir = base.ir.clone();
    block(&mut ir, 2).catches[0].ty = None;
    block(&mut ir, 2).succs[1].edge = EdgeKind::Catch(None);
    block(&mut ir, 5).preds[0].edge = EdgeKind::Catch(None);
    verify(&ir).unwrap();
    assert!(matches!(
        verify_with(&ir, &base.names),
        Err(VerifyError::ExceptionHint { expected: None, .. })
    ));
    let mut names = base.names.clone();
    ir.values[9].hint = TypeHint::Exact(names.add_type("Ljava/lang/Throwable;"));
    verify_with(&ir, &names).unwrap();
}

// ---- 7: positions ----

#[test]
fn positions_lie_inside_the_code() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.insts[4].at = CodeUnit(16);
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::InstOutOfCode {
            block: B[4],
            inst: i(4),
            at: CodeUnit(16),
            units: 16
        }
    );
    assert_eq!(e.invariant().number(), Some(7));
    let mut ir = base.ir.clone();
    block(&mut ir, 4).term_at = Some(CodeUnit(20));
    assert_eq!(
        rejected(&ir),
        VerifyError::TermOutOfCode {
            block: B[4],
            at: CodeUnit(20),
            units: 16
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 6).start = CodeUnit(16);
    assert_eq!(
        rejected(&ir),
        VerifyError::BlockStartOutOfCode {
            block: B[6],
            start: CodeUnit(16),
            units: 16
        }
    );
}

#[test]
fn only_gotos_lack_a_terminator_position() {
    let mut ir = base().ir;
    block(&mut ir, 6).term_at = None;
    assert_eq!(
        rejected(&ir),
        VerifyError::MissingTermPosition { block: B[6] }
    );
}

#[test]
fn blocks_that_cover_code_start_apart() {
    let base = base();
    let mut ir = base.ir.clone();
    block(&mut ir, 4).start = CodeUnit(6);
    assert_eq!(
        rejected(&ir),
        VerifyError::DuplicateStart {
            block: B[4],
            other: B[3],
            start: CodeUnit(6)
        }
    );
    // A synthetic entry covers no code and may share the start of the block it leads to.
    let mut ir = base.ir.clone();
    ir.blocks.push(Block {
        insts: Vec::new(),
        term: Terminator::Goto(B[0]),
        term_at: None,
        preds: Vec::new(),
        succs: vec![Succ {
            block: B[0],
            edge: EdgeKind::Fallthrough,
        }],
        catches: Vec::new(),
        start: CodeUnit(0),
    });
    ir.entry = BlockId(7);
    block(&mut ir, 0).preds.push(Pred {
        block: BlockId(7),
        edge: EdgeKind::Fallthrough,
    });
    verify(&ir).unwrap();
    verify_with(&ir, &base.names).unwrap();
    // A goto instruction covers code, so the same block with a position does not.
    block(&mut ir, 7).term_at = Some(CodeUnit(0));
    block(&mut ir, 7).succs[0].edge = EdgeKind::Jump;
    block(&mut ir, 0).preds[0].edge = EdgeKind::Jump;
    assert!(matches!(
        rejected(&ir),
        VerifyError::DuplicateStart {
            start: CodeUnit(0),
            ..
        }
    ));
}

/// Static `Lp/S;->m(I)V`, its parameter `v0`, with blocks at `starts`, block `k` ending
/// in `terms[k]` (a goto without a position falls through), for the start rules of
/// invariant 7.
fn start_method(starts: &[u32], terms: &[(Terminator, Option<u32>)]) -> MethodIr {
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "m", "V", &["I"]);
    let meta = MethodMeta {
        registers: 1,
        ins: 1,
        units: 8,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    for &s in starts {
        b.new_block(CodeUnit(s));
    }
    b.new_param(TypeHint::Int32);
    for (k, &(term, at)) in terms.iter().enumerate() {
        b.set_term(BlockId(k as u32), term, at.map(CodeUnit));
    }
    b.finish().unwrap()
}

#[test]
fn a_block_that_covers_no_code_shares_only_the_start_it_falls_through_to() {
    // The entry covers no code and falls through to B1 @0000, but claims code unit 5,
    // the start of the unrelated B2.
    let ir = start_method(
        &[5, 0, 5],
        &[
            (Terminator::Goto(B[1]), None),
            (Terminator::Goto(B[2]), Some(0)),
            (Terminator::Return(None), Some(5)),
        ],
    );
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::DuplicateStart {
            block: B[2],
            other: B[0],
            start: CodeUnit(5)
        }
    );
    assert_eq!(e.invariant().number(), Some(7));
    // With the start of the block it leads to, the entry verifies.
    let ok = start_method(
        &[0, 0, 5],
        &[
            (Terminator::Goto(B[1]), None),
            (Terminator::Goto(B[2]), Some(0)),
            (Terminator::Return(None), Some(5)),
        ],
    );
    verify(&ok).unwrap();
    // A block that held only moves or nops covers no code either, yet has a start of its
    // own: the synthetic entry leads into it, and it falls through to B2 @0003.
    let moves = start_method(
        &[0, 0, 3],
        &[
            (Terminator::Goto(B[1]), None),
            (Terminator::Goto(B[2]), None),
            (Terminator::Return(None), Some(3)),
        ],
    );
    verify(&moves).unwrap();
    // Two blocks that cover no code with one start, neither leading into the other.
    let branch = Terminator::If {
        cond: Cond::Eq,
        lhs: v(0),
        rhs: None,
        then_: B[1],
        else_: B[2],
    };
    let twice = start_method(
        &[0, 3, 3, 6],
        &[
            (branch, Some(0)),
            (Terminator::Goto(B[3]), None),
            (Terminator::Goto(B[3]), None),
            (Terminator::Return(None), Some(6)),
        ],
    );
    assert_eq!(
        rejected(&twice),
        VerifyError::DuplicateStart {
            block: B[2],
            other: B[1],
            start: CodeUnit(3)
        }
    );
    // Blocks that only lead into each other: no block with that start covers it.
    let cycle = start_method(
        &[0, 4, 4],
        &[
            (Terminator::Goto(B[1]), Some(0)),
            (Terminator::Goto(B[2]), None),
            (Terminator::Goto(B[1]), None),
        ],
    );
    assert_eq!(
        rejected(&cycle),
        VerifyError::DuplicateStart {
            block: B[2],
            other: B[1],
            start: CodeUnit(4)
        }
    );
}

// ---- 6: widths ----

#[test]
fn pool_slices_lie_inside_the_pool() {
    let mut ir = base().ir;
    if let Op::Invoke { args, .. } = &mut ir.insts[2].op {
        *args = Operands { start: 100, len: 1 };
    }
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::OperandsOutOfPool {
            block: B[2],
            inst: i(2),
            operands: Operands { start: 100, len: 1 },
            pool: ir.operands.len()
        }
    );
    assert_eq!(e.invariant().number(), Some(6));
}

#[test]
fn every_value_has_a_width() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.values[3].hint = TypeHint::Unknown;
    assert_eq!(rejected(&ir), VerifyError::UnknownHint { value: v(3) });
    let mut ir = base.ir.clone();
    ir.values[3].hint = TypeHint::Prim(Prim::Void);
    assert_eq!(
        rejected(&ir),
        VerifyError::HintWithoutWidth {
            value: v(3),
            hint: TypeHint::Prim(Prim::Void)
        }
    );
    let mut ir = base.ir.clone();
    let mut names = base.names.clone();
    let void = names.add_type("V");
    ir.values[10].hint = TypeHint::Exact(void);
    verify(&ir).unwrap();
    assert_eq!(
        verify_with(&ir, &names),
        Err(VerifyError::HintWithoutWidth {
            value: v(10),
            hint: TypeHint::Exact(void)
        })
    );
}

#[test]
fn widths_agree_where_the_ir_tells() {
    let base = base();
    let mut ir = base.ir.clone();
    ir.values[7].hint = TypeHint::Int32;
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::WidthMismatch {
            value: v(7),
            block: B[4],
            inst: Some(i(4)),
            role: "dst",
            index: None,
            expected: RegWidth::Pair,
            found: RegWidth::Single,
        }
    );
    assert_eq!(
        e.to_string(),
        "invariant 6 (widths): v7 is a single value, but dst of i4 in B4 must be a pair value"
    );
    let mut ir = base.ir.clone();
    ir.values[5].hint = TypeHint::Wide;
    assert!(matches!(
        rejected(&ir),
        VerifyError::WidthMismatch { value, role: "phi arg", index: Some(1), .. } if value == v(5)
    ));
    let mut ir = base.ir.clone();
    if let Terminator::If { lhs, .. } = &mut block(&mut ir, 0).term {
        *lhs = v(7);
    }
    assert!(matches!(
        rejected(&ir),
        VerifyError::WidthMismatch { value, inst: None, role: "lhs", expected: RegWidth::Single, .. } if value == v(7)
    ));
    let mut ir = base.ir.clone();
    set_op(
        &mut ir,
        4,
        Op::Binary {
            dst: v(7),
            op: BinOp::Shl,
            kind: NumKind::Long,
            lhs: v(7),
            rhs: v(7),
        },
    );
    assert!(matches!(
        rejected(&ir),
        VerifyError::WidthMismatch {
            role: "rhs",
            expected: RegWidth::Single,
            found: RegWidth::Pair,
            ..
        }
    ));
}

#[test]
fn prototypes_decide_the_widths_of_calls_returns_and_parameters() {
    let base = base();
    let names = &base.names;
    // An argument of the wrong width: verify alone cannot tell an Exact `J`.
    let mut ir = base.ir.clone();
    let args = ir.operands.len() as u32;
    ir.operands.push(v(2));
    if let Op::Invoke { args: a, .. } = &mut ir.insts[2].op {
        *a = Operands {
            start: args,
            len: 1,
        };
    }
    assert!(matches!(
        rejected_with(&ir, names),
        VerifyError::WidthMismatch {
            role: "arg",
            index: Some(0),
            expected: RegWidth::Single,
            found: RegWidth::Pair,
            ..
        }
    ));
    let mut ir = base.ir.clone();
    ir.operands.extend([v(1), v(1)]);
    if let Op::Invoke { args: a, .. } = &mut ir.insts[2].op {
        *a = Operands {
            start: args,
            len: 2,
        };
    }
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::InvokeArgCount {
            block: B[2],
            inst: i(2),
            args: 2,
            expected: 1
        }
    );
    let mut ir = base.ir.clone();
    if let Op::Invoke { target, .. } = &mut ir.insts[2].op {
        *target = InvokeTarget::Method(base.void_static);
    }
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::ResultOfVoid {
            block: B[2],
            inst: i(2),
            value: v(5)
        }
    );
    let mut ir = base.ir.clone();
    block(&mut ir, 6).term = Terminator::Return(Some(v(3)));
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::ReturnMismatch {
            block: B[6],
            value: Some(v(3))
        }
    );
    let mut ir = base.ir.clone();
    ir.method = base.returns_int;
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::ReturnMismatch {
            block: B[6],
            value: None
        }
    );
    let mut ir = base.ir.clone();
    ir.method = base.four_params;
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::ParamCount {
            params: 3,
            proto_params: 4
        }
    );
    let mut ir = base.ir.clone();
    ir.meta.ins = 3;
    assert_eq!(
        rejected_with(&ir, names),
        VerifyError::InsMismatch {
            ins: 3,
            param_words: 4
        }
    );
}

#[test]
fn field_accesses_fit_the_field_types() {
    // Static Lp/S;->m()V reads and writes fields `count:J`, `flag:I` and `next:Lp/S;`.
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "m", "V", &[]);
    let count = names.add_field("Lp/S;", "count", "J");
    let flag = names.add_field("Lp/S;", "flag", "I");
    let next = names.add_field("Lp/S;", "next", "Lp/S;");
    let build = |ops: &dyn Fn(&mut IrBuilder, BlockId)| {
        let meta = MethodMeta {
            registers: 4,
            units: 8,
            ..MethodMeta::default()
        };
        let mut b = IrBuilder::new(m, meta);
        let entry = b.new_block(CodeUnit(0));
        ops(&mut b, entry);
        b.set_term(entry, Terminator::Return(None), Some(CodeUnit(7)));
        b.finish().unwrap()
    };
    let get = |b: &mut IrBuilder, blk: BlockId, kind: ElemKind, field: FieldId, hint| {
        let dst = b.new_value(hint);
        b.push_inst(
            blk,
            Op::StaticGet {
                dst,
                kind,
                field: field.into(),
            },
            CodeUnit(0),
        );
        dst
    };
    // Every access fits: verify_with accepts.
    let ir = build(&|b, blk| {
        let w = get(b, blk, ElemKind::Wide, count, TypeHint::Wide);
        let i = get(b, blk, ElemKind::Int, flag, TypeHint::Int32);
        let o = get(b, blk, ElemKind::Object, next, TypeHint::Ref);
        b.push_inst(
            blk,
            Op::StaticPut {
                kind: ElemKind::Wide,
                field: count,
                value: w,
            },
            CodeUnit(1),
        );
        b.push_inst(
            blk,
            Op::InstancePut {
                kind: ElemKind::Int,
                obj: o,
                field: flag,
                value: i,
            },
            CodeUnit(2),
        );
    });
    verify_with(&ir, &names).unwrap();
    // sget.int of a long field.
    let ir = build(&|b, blk| {
        get(b, blk, ElemKind::Int, count, TypeHint::Int32);
    });
    let e = rejected_with(&ir, &names);
    assert_eq!(
        e,
        VerifyError::FieldKindMismatch {
            block: B[0],
            inst: i(0),
            field: count,
            kind: ElemKind::Int
        }
    );
    assert_eq!(e.invariant().number(), Some(6));
    // sput.wide into an int field.
    let ir = build(&|b, blk| {
        let w = b.new_value(TypeHint::Wide);
        b.push_inst(
            blk,
            Op::Const {
                dst: w,
                value: ConstValue::I64(1),
            },
            CodeUnit(0),
        );
        b.push_inst(
            blk,
            Op::StaticPut {
                kind: ElemKind::Wide,
                field: flag,
                value: w,
            },
            CodeUnit(1),
        );
    });
    assert_eq!(
        rejected_with(&ir, &names),
        VerifyError::FieldKindMismatch {
            block: B[0],
            inst: i(1),
            field: flag,
            kind: ElemKind::Wide
        }
    );
    // iget-object of an int field: the same width, another category.
    let ir = build(&|b, blk| {
        let o = get(b, blk, ElemKind::Object, next, TypeHint::Ref);
        let dst = b.new_value(TypeHint::Ref);
        let op = Op::InstanceGet {
            dst,
            kind: ElemKind::Object,
            obj: o,
            field: flag,
        };
        b.push_inst(blk, op, CodeUnit(1));
    });
    assert_eq!(
        rejected_with(&ir, &names),
        VerifyError::FieldKindMismatch {
            block: B[0],
            inst: i(1),
            field: flag,
            kind: ElemKind::Object
        }
    );
    // sput.int into a field the table does not hold.
    let ir = build(&|b, blk| {
        let v = get(b, blk, ElemKind::Int, flag, TypeHint::Int32);
        b.push_inst(
            blk,
            Op::StaticPut {
                kind: ElemKind::Int,
                field: FieldId(77),
                value: v,
            },
            CodeUnit(1),
        );
    });
    assert_eq!(
        rejected_with(&ir, &names),
        VerifyError::UnknownSymbol {
            what: "field",
            id: 77
        }
    );
}

// ---- 2: dominance ----

#[test]
fn a_use_is_dominated_by_its_definition() {
    let base = base();
    let mut ir = base.ir.clone();
    if let Terminator::Switch { key, .. } = &mut block(&mut ir, 3).term {
        *key = v(4);
    }
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::UseNotDominated {
            value: v(4),
            block: B[3],
            inst: None,
            def_block: B[1]
        }
    );
    assert_eq!(e.invariant().number(), Some(2));
    assert_eq!(
        e.to_string(),
        "invariant 2 (dominance): v4, used by the terminator in B3, is defined in B1, which does not dominate B3"
    );
    let mut ir = base.ir.clone();
    set_op(
        &mut ir,
        1,
        Op::Binary {
            dst: v(4),
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: v(1),
            rhs: v(4),
        },
    );
    assert_eq!(
        rejected(&ir),
        VerifyError::UseBeforeDef {
            value: v(4),
            block: B[1],
            inst: i(1),
            def: i(1)
        }
    );
    // Parameters dominate everything.
    let mut ir = base.ir.clone();
    if let Op::NewArray { len, .. } = &mut ir.insts[7].op {
        *len = v(1);
    }
    if let Terminator::Switch { key, .. } = &mut block(&mut ir, 3).term {
        *key = v(1);
    }
    verify(&ir).unwrap();
}

#[test]
fn a_phi_argument_is_available_on_its_edge() {
    let base = base();
    // Normal edge: available at the end of the predecessor.
    let mut ir = base.ir.clone();
    set_phi_args(&mut ir, 3, &[v(5), v(5), v(6)]);
    assert_eq!(
        rejected(&ir),
        VerifyError::PhiArgNotAvailable {
            value: v(5),
            block: B[3],
            inst: i(3),
            pred: Pred {
                block: B[1],
                edge: EdgeKind::Jump
            },
            def_block: B[2],
        }
    );
    // Catch edge: available at the entry of the predecessor, so not a value its own
    // throwing instruction defines.
    let mut ir = base.ir.clone();
    set_phi_args(&mut ir, 5, &[v(5)]);
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::PhiArgNotAvailable {
            value: v(5),
            block: B[5],
            inst: i(5),
            pred: Pred {
                block: B[2],
                edge: EdgeKind::Catch(Some(base.e))
            },
            def_block: B[2],
        }
    );
    assert!(
        e.to_string().contains("not available at the entry of B2"),
        "{e}"
    );
    // A phi of the predecessor is at its entry.
    let mut ir = base.ir.clone();
    let inst = InstId(ir.insts.len() as u32);
    let phi = add_value(&mut ir, Def::Phi(inst), TypeHint::Int32);
    let start = ir.operands.len() as u32;
    ir.operands.push(v(1));
    add_inst(
        &mut ir,
        B[2],
        0,
        Op::Phi {
            dst: phi,
            args: Operands { start, len: 1 },
        },
        4,
    );
    set_phi_args(&mut ir, 5, &[phi]);
    verify(&ir).unwrap();
}

/// The ids of [`exception_paths`].
struct Paths {
    names: NameTable,
    /// The result of the invoke that throws.
    result: ValueId,
}

/// Static `Lp/S;->m(I)I`: B0 @0000 holds `v1 = invoke.static f(I)I {v0}` and catches into
/// a handler; the rest of the method is up to `finish_with`, which gets the builder, B0
/// and the parameter and result.
fn exception_paths(
    finish_with: &dyn Fn(&mut IrBuilder, ValueId, ValueId, &Paths0),
) -> (MethodIr, Paths) {
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "m", "I", &["I"]);
    let f = names.add_method("Lp/S;", "f", "I", &["I"]);
    let g = names.add_method("Lp/S;", "g", "V", &[]);
    let int = names.add_type("I");
    let e = names.add_type("Lp/E;");
    let throwable = names.add_type("Ljava/lang/Throwable;");
    let meta = MethodMeta {
        registers: 4,
        ins: 1,
        outs: 1,
        units: 12,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta);
    let b0 = b.new_block(CodeUnit(0));
    let param = b.new_param(TypeHint::Exact(int));
    let result = b.new_value(TypeHint::Exact(int));
    let args = b.operands(&[param]);
    let invoke = Op::Invoke {
        dst: Some(result),
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(f),
        args,
    };
    b.push_inst(b0, invoke, CodeUnit(0));
    let ids = Paths0 { g, e, throwable };
    finish_with(&mut b, param, result, &ids);
    (b.finish().unwrap(), Paths { names, result })
}

/// The symbols [`exception_paths`] hands its continuation.
struct Paths0 {
    g: MethodId,
    e: TypeId,
    throwable: TypeId,
}

/// Appends the `Exception` of a handler block, hinted `hint`.
fn exception(b: &mut IrBuilder, blk: BlockId, hint: TypeHint, at: u32) -> ValueId {
    let v = b.new_value(hint);
    b.push_inst(blk, Op::Exception { dst: v }, CodeUnit(at));
    v
}

#[test]
fn a_catch_edge_carries_the_state_at_the_entry_of_its_block() {
    // (1) The handler returns the result of the invoke that threw into it.
    let (ir, p) = exception_paths(&|b, _, result, ids| {
        let h = b.new_block(CodeUnit(5));
        b.set_term(B[0], Terminator::Return(Some(result)), Some(CodeUnit(4)));
        b.add_catch(B[0], None, h);
        exception(b, h, TypeHint::Exact(ids.throwable), 5);
        b.set_term(h, Terminator::Return(Some(result)), Some(CodeUnit(5)));
    });
    let e = rejected(&ir);
    assert_eq!(
        e,
        VerifyError::UseAcrossCatchEdge {
            value: p.result,
            block: B[1],
            inst: None,
            def_block: B[0]
        }
    );
    assert_eq!(e.invariant().number(), Some(2));
    assert_eq!(
        e.to_string(),
        "invariant 2 (dominance): v1, used by the terminator in B1, is defined by an instruction \
         of B0, but a catch edge of B0 reaches B1 with the state at the entry of B0"
    );
    assert_eq!(verify_with(&ir, &p.names), Err(e));

    // (2) The handler falls through to a block that B0 also jumps to, which returns the
    // result: along B0 -catch-> B1 -> B2 it was never defined.
    let (ir, p) = exception_paths(&|b, _, result, ids| {
        let h = b.new_block(CodeUnit(5));
        let join = b.new_block(CodeUnit(6));
        b.set_term(B[0], Terminator::Goto(join), Some(CodeUnit(4)));
        b.add_catch(B[0], None, h);
        exception(b, h, TypeHint::Exact(ids.throwable), 5);
        b.set_term(h, Terminator::Goto(join), None);
        b.set_term(join, Terminator::Return(Some(result)), Some(CodeUnit(6)));
    });
    assert_eq!(
        rejected(&ir),
        VerifyError::UseAcrossCatchEdge {
            value: p.result,
            block: B[2],
            inst: None,
            def_block: B[0]
        }
    );

    // (3) B2 throws into B3, whose phi takes the result for that catch edge: B0 strictly
    // dominates B2, but along B0 -catch-> B1 -> B2 the result does not exist at the entry
    // of B2.
    let build = |use_param: bool| {
        exception_paths(&|b, param, result, ids| {
            let h = b.new_block(CodeUnit(5));
            let mid = b.new_block(CodeUnit(6));
            let h2 = b.new_block(CodeUnit(8));
            b.add_catch(B[0], Some(ids.e), h);
            b.set_term(B[0], Terminator::Goto(mid), Some(CodeUnit(4)));
            exception(b, h, TypeHint::Exact(ids.e), 5);
            b.set_term(h, Terminator::Goto(mid), None);
            let call = Op::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(ids.g),
                args: Operands::EMPTY,
            };
            b.push_inst(mid, call, CodeUnit(6));
            b.add_catch(mid, None, h2);
            b.set_term(mid, Terminator::Return(Some(param)), Some(CodeUnit(7)));
            let x = b.new_value(TypeHint::Int32);
            let phi = b.push_inst(
                h2,
                Op::Phi {
                    dst: x,
                    args: Operands::EMPTY,
                },
                CodeUnit(8),
            );
            b.set_phi_args(phi, &[if use_param { param } else { result }]);
            exception(b, h2, TypeHint::Exact(ids.throwable), 8);
            b.set_term(h2, Terminator::Return(Some(x)), Some(CodeUnit(9)));
        })
    };
    let (ir, p) = build(false);
    assert_eq!(
        rejected(&ir),
        VerifyError::PhiArgNotAvailable {
            value: p.result,
            block: B[3],
            inst: i(3),
            pred: Pred {
                block: B[2],
                edge: EdgeKind::Catch(None)
            },
            def_block: B[0],
        }
    );
    // The parameter exists on every path.
    let (ir, p) = build(true);
    verify(&ir).unwrap();
    verify_with(&ir, &p.names).unwrap();
}

#[test]
fn both_edges_of_an_if_to_one_block_are_two_predecessors() {
    let mut b = IrBuilder::new(
        MethodId(0),
        MethodMeta {
            units: 8,
            ..MethodMeta::default()
        },
    );
    let entry = b.new_block(CodeUnit(0));
    let next = b.new_block(CodeUnit(2));
    let p = b.new_param(TypeHint::Int32);
    let iff = Terminator::If {
        cond: Cond::Lt,
        lhs: p,
        rhs: Some(p),
        then_: next,
        else_: next,
    };
    b.set_term(entry, iff, Some(CodeUnit(0)));
    let x = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        next,
        Op::Phi {
            dst: x,
            args: Operands::EMPTY,
        },
        CodeUnit(2),
    );
    assert_eq!(b.preds(next).len(), 2);
    b.set_phi_args(phi, &[p, p]);
    b.set_term(next, Terminator::Return(Some(x)), Some(CodeUnit(2)));
    let ir = b.finish().unwrap();
    verify(&ir).unwrap();
    let mut broken = ir.clone();
    broken.blocks[1].preds.pop();
    assert!(matches!(
        rejected(&broken),
        VerifyError::PredsMismatch {
            expected: 1,
            found: 0,
            ..
        }
    ));
}

#[test]
fn every_error_names_its_invariant_in_its_message() {
    let e = VerifyError::UnreachableBlock { block: BlockId(4) };
    assert_eq!(
        e.to_string(),
        "invariant 4 (edges): B4 is not reachable from the entry"
    );
    let e = VerifyError::NoBlocks;
    assert_eq!(e.to_string(), "structure: the method has no block");
    assert_eq!(Invariant::NoMoves.number(), Some(5));
    assert_eq!(Invariant::Structure.number(), None);
}

// ---- 8: local bindings ----

/// The base method with three debug locals: `a` (I) in r5 over 0..16, `w` (J) in r6
/// over 2..16 and `u` (no type) in r0 over 0..4, and the bindings `a` = v1 at 0, `a` =
/// v4 at 3 and `w` = v2 at 2.
fn with_locals() -> Base {
    use dexrs_ir::{LocalBinding, LocalRange, LocalRangeId, VarName};
    let mut base = base();
    let int = base.names.add_type("I");
    let long = base.names.add_type("J");
    let local = |reg, ty, start, end| LocalRange {
        reg,
        name: VarName::Anonymous,
        ty,
        signature: None,
        start: CodeUnit(start),
        end: CodeUnit(end),
    };
    base.ir.meta.locals = vec![
        local(5, Some(int), 0, 16),
        local(6, Some(long), 2, 16),
        local(0, None, 0, 4),
    ];
    let bind = |l, value, at| LocalBinding {
        local: LocalRangeId(l),
        value: v(value),
        at: CodeUnit(at),
    };
    base.ir.local_bindings = vec![bind(0, 1, 0), bind(0, 4, 3), bind(1, 2, 2)];
    base.ir.locals_ended = 1;
    base
}

#[test]
fn bindings_name_typed_locals_and_live_values_inside_their_ranges() {
    use dexrs_ir::{LocalBinding, LocalRangeId};
    let base = with_locals();
    verify(&base.ir).unwrap();
    verify_with(&base.ir, &base.names).unwrap();

    let mut ir = base.ir.clone();
    ir.local_bindings[1].local = LocalRangeId(3);
    let e = rejected(&ir);
    assert!(
        matches!(
            e,
            VerifyError::BindingUnknownLocal {
                binding: 1,
                locals: 3,
                ..
            }
        ),
        "{e}"
    );
    assert_eq!(e.invariant(), Invariant::Structure);

    let mut ir = base.ir.clone();
    ir.local_bindings[2].value = v(11);
    let e = rejected(&ir);
    assert!(
        matches!(e, VerifyError::BindingUnknownValue { binding: 2, .. }),
        "{e}"
    );
    assert_eq!(e.value(), Some(v(11)));

    let mut ir = base.ir.clone();
    ir.local_bindings.push(LocalBinding {
        local: LocalRangeId(2),
        value: v(3),
        at: CodeUnit(1),
    });
    let e = rejected(&ir);
    assert!(
        matches!(e, VerifyError::BindingUntyped { binding: 3, .. }),
        "{e}"
    );
    assert_eq!(e.invariant(), Invariant::Bindings);
    assert_eq!(e.invariant().number(), Some(8));

    let mut ir = base.ir.clone();
    ir.local_bindings[2].at = CodeUnit(1);
    let e = rejected(&ir);
    assert!(
        matches!(
            e,
            VerifyError::BindingOutsideRange {
                binding: 2,
                at: CodeUnit(1),
                start: CodeUnit(2),
                ..
            }
        ),
        "{e}"
    );
    assert_eq!(
        e.to_string(),
        "invariant 8 (bindings): local binding 2 binds l1 at 0001, outside its range \
         0002..0010"
    );

    let mut ir = base.ir.clone();
    ir.local_bindings[1].at = CodeUnit(16);
    assert!(matches!(
        rejected(&ir),
        VerifyError::BindingOutsideRange { binding: 1, .. }
    ));

    let mut ir = base.ir.clone();
    ir.locals_ended = 4;
    assert!(matches!(
        rejected(&ir),
        VerifyError::TooManyLocalsEnded {
            count: 4,
            locals: 3
        }
    ));
}

#[test]
fn bindings_ascend_by_local_position_and_value() {
    let base = with_locals();
    let mut ir = base.ir.clone();
    ir.local_bindings.swap(0, 1);
    assert!(matches!(
        rejected(&ir),
        VerifyError::BindingsUnsorted { binding: 1 }
    ));
    let mut ir = base.ir.clone();
    let repeat = ir.local_bindings[0];
    ir.local_bindings.insert(1, repeat);
    assert!(matches!(
        rejected(&ir),
        VerifyError::BindingsUnsorted { binding: 1 }
    ));
    // Two values at one position ascend by value.
    let mut ir = base.ir.clone();
    ir.local_bindings[1].at = CodeUnit(0);
    verify(&ir).unwrap();
    ir.local_bindings.swap(0, 1);
    assert!(matches!(
        rejected(&ir),
        VerifyError::BindingsUnsorted { binding: 1 }
    ));
}

#[test]
fn a_bound_value_has_the_width_of_its_locals_type() {
    let base = with_locals();
    // v3, a const, in the long `w`.
    let mut ir = base.ir.clone();
    ir.local_bindings[2].value = v(3);
    let e = rejected_with(&ir, &base.names);
    assert!(
        matches!(
            e,
            VerifyError::BindingWidthMismatch {
                binding: 2,
                expected: RegWidth::Pair,
                found: RegWidth::Single,
                ..
            }
        ),
        "{e}"
    );
    assert_eq!(e.invariant(), Invariant::Bindings);
    // v7, an add.long, in the int `a`.
    let mut ir = base.ir.clone();
    ir.local_bindings[1].value = v(7);
    assert!(matches!(
        rejected_with(&ir, &base.names),
        VerifyError::BindingWidthMismatch {
            expected: RegWidth::Single,
            found: RegWidth::Pair,
            ..
        }
    ));
    // A local whose type has no width (`V`) binds nothing.
    let mut base = with_locals();
    let void = base.names.add_type("V");
    base.ir.meta.locals[0].ty = Some(void);
    assert!(matches!(
        rejected_with(&base.ir, &base.names),
        VerifyError::BindingUntyped { binding: 0, .. }
    ));
}

#[test]
fn the_builder_renumbers_sorts_and_drops_bindings() {
    use dexrs_ir::{Error, LocalRange, LocalRangeId, VarName};
    let mut names = NameTable::new();
    let m = names.add_method("Lp/S;", "k", "I", &["I"]);
    let int = names.add_type("I");
    let meta = MethodMeta {
        registers: 2,
        ins: 1,
        units: 8,
        locals: vec![LocalRange {
            reg: 0,
            name: VarName::Anonymous,
            ty: Some(int),
            signature: None,
            start: CodeUnit(0),
            end: CodeUnit(8),
        }],
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(m, meta.clone());
    let entry = b.new_block(CodeUnit(0));
    let next = b.new_block(CodeUnit(2));
    let p = b.new_param(TypeHint::Exact(int));
    // A phi that turns out trivial, and one that is removed as dead.
    let trivial = b.new_value(TypeHint::Int32);
    let phi = b.push_inst(
        next,
        Op::Phi {
            dst: trivial,
            args: Operands::EMPTY,
        },
        CodeUnit(2),
    );
    let dead = b.new_value(TypeHint::Int32);
    let dead_phi = b.push_inst(
        next,
        Op::Phi {
            dst: dead,
            args: Operands::EMPTY,
        },
        CodeUnit(2),
    );
    b.set_term(entry, Terminator::Goto(next), Some(CodeUnit(0)));
    b.set_term(next, Terminator::Return(Some(trivial)), Some(CodeUnit(2)));
    b.set_phi_args(phi, &[p]);
    b.set_phi_args(dead_phi, &[p]);
    b.replace_phi(phi, p);
    b.remove_inst(dead_phi);
    b.bind_local(LocalRangeId(0), dead, CodeUnit(2));
    b.bind_local(LocalRangeId(0), trivial, CodeUnit(2));
    b.bind_local(LocalRangeId(0), p, CodeUnit(0));
    b.bind_local(LocalRangeId(0), p, CodeUnit(0));
    b.set_locals_ended(1);
    assert_eq!(b.local_bindings().len(), 4);
    let ir = b.finish().unwrap();
    let got: Vec<_> = ir
        .local_bindings
        .iter()
        .map(|b| (b.local.0, b.value.0, b.at.0))
        .collect();
    assert_eq!(
        got,
        [(0, 0, 0), (0, 0, 2)],
        "the phi's binding names its replacement, the dead one is dropped, the repeat is \
         merged"
    );
    assert_eq!(ir.locals_ended, 1);
    assert_eq!(ir.bindings_of(LocalRangeId(0)).len(), 2);
    assert!(ir.bindings_of(LocalRangeId(1)).is_empty());
    verify_with(&ir, &names).unwrap();

    let mut b = IrBuilder::new(m, meta);
    b.new_block(CodeUnit(0));
    let p = b.new_param(TypeHint::Exact(int));
    b.bind_local(LocalRangeId(1), p, CodeUnit(0));
    assert!(matches!(
        b.finish(),
        Err(Error::UnknownLocal {
            call: "bind_local",
            local: LocalRangeId(1)
        })
    ));
}
