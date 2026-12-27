//! Robustness: no public entry point panics on a method that breaks any invariant, however
//! it breaks it, and no sequence of builder calls panics, whatever ids it passes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests corrupt methods they built themselves"
)]

use super::common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    BlockId, Catch, ConstValue, Def, DomTree, EdgeKind, InstId, IrBuilder, Loops, MethodIr,
    MethodMeta, NameTable, Op, Operands, Pred, Succ, SwitchCase, SwitchId, SwitchTable, Terminator,
    TypeHint, ValueId, print, verify, verify_with,
};
use dexrs_model::{MethodId, TypeId};
use dexrs_testkit::XorShift64;

/// An id that is in range most of the time and wildly out of range sometimes.
fn id(rng: &mut XorShift64, len: usize) -> u32 {
    match rng.below(8) {
        0 => u32::MAX,
        1 => len as u32 + rng.below(4) as u32,
        _ => rng.below(len.max(1)) as u32,
    }
}

fn edge_kind(rng: &mut XorShift64) -> EdgeKind {
    match rng.below(7) {
        0 => EdgeKind::Fallthrough,
        1 => EdgeKind::Jump,
        2 => EdgeKind::IfTrue,
        3 => EdgeKind::IfFalse,
        4 => EdgeKind::Switch(rng.next_u32() as i32),
        5 => EdgeKind::SwitchDefault,
        _ => EdgeKind::Catch((rng.below(2) == 0).then(|| TypeId(rng.below(8) as u32))),
    }
}

/// Applies one random corruption and says which.
fn corrupt(ir: &mut MethodIr, rng: &mut XorShift64) -> &'static str {
    let nb = ir.blocks.len();
    let ni = ir.insts.len();
    let nv = ir.values.len();
    if nb == 0 {
        return "nothing: no block is left";
    }
    let b = rng.below(nb);
    match rng.below(20) {
        0 => {
            ir.entry = BlockId(id(rng, nb));
            "entry"
        }
        1 => {
            let t = BlockId(id(rng, nb));
            ir.blocks[b].term = match rng.below(5) {
                0 => Terminator::Goto(t),
                1 => Terminator::Return((rng.below(2) == 0).then(|| ValueId(id(rng, nv)))),
                2 => Terminator::Throw(ValueId(id(rng, nv))),
                3 => Terminator::Switch {
                    key: ValueId(id(rng, nv)),
                    table: SwitchId(id(rng, 2)),
                    default: t,
                },
                _ => Terminator::Unreachable,
            };
            "terminator"
        }
        2 => {
            ir.blocks[b].term_at = match rng.below(3) {
                0 => None,
                1 => Some(CodeUnit(u32::MAX)),
                _ => Some(CodeUnit(rng.below(200) as u32)),
            };
            "terminator position"
        }
        3 => {
            let s = Succ {
                block: BlockId(id(rng, nb)),
                edge: edge_kind(rng),
            };
            if rng.below(2) == 0 || ir.blocks[b].succs.is_empty() {
                ir.blocks[b].succs.push(s);
            } else {
                let k = rng.below(ir.blocks[b].succs.len());
                ir.blocks[b].succs[k] = s;
            }
            "succs"
        }
        4 => {
            let p = Pred {
                block: BlockId(id(rng, nb)),
                edge: edge_kind(rng),
            };
            let preds = &mut ir.blocks[b].preds;
            if rng.below(2) == 0 || preds.is_empty() {
                preds.push(p);
            } else {
                let k = rng.below(preds.len());
                preds.remove(k);
            }
            "preds"
        }
        5 => {
            let ty = (rng.below(2) == 0).then(|| TypeId(rng.below(8) as u32));
            ir.blocks[b].catches.push(Catch {
                ty,
                handler: BlockId(id(rng, nb)),
            });
            "catches"
        }
        6 => {
            let list = &mut ir.blocks[b].insts;
            match rng.below(3) {
                0 => list.push(InstId(id(rng, ni))),
                1 if !list.is_empty() => {
                    list.remove(rng.below(list.len()));
                }
                _ if list.len() > 1 => {
                    let (x, y) = (rng.below(list.len()), rng.below(list.len()));
                    list.swap(x, y);
                }
                _ => {}
            }
            "block insts"
        }
        7 if ni > 0 => {
            let k = rng.below(ni);
            let mut op = ir.insts[k].op;
            op_values(&mut op, rng, nv);
            ir.insts[k].op = op;
            "operands"
        }
        8 if ni > 0 => {
            let k = rng.below(ni);
            let ops = match rng.below(3) {
                0 => Operands {
                    start: u32::MAX,
                    len: u32::MAX,
                },
                1 => Operands {
                    start: rng.below(ir.operands.len() + 3) as u32,
                    len: rng.below(9) as u32,
                },
                _ => Operands {
                    start: 0,
                    len: rng.next_u32(),
                },
            };
            match &mut ir.insts[k].op {
                Op::Phi { args, .. } | Op::Invoke { args, .. } => *args = ops,
                Op::FilledNewArray { elems, .. } => *elems = ops,
                _ => {}
            }
            "pool slice"
        }
        9 if nv > 0 => {
            let k = rng.below(nv);
            let i = InstId(id(rng, ni));
            ir.values[k].def = match rng.below(4) {
                0 => Def::Inst(i),
                1 => Def::Phi(i),
                2 => Def::Exception(i),
                _ => Def::Param(rng.next_u32() as u16),
            };
            "def"
        }
        10 if nv > 0 => {
            let k = rng.below(nv);
            ir.values[k].hint = match rng.below(6) {
                0 => TypeHint::Unknown,
                1 => TypeHint::Wide,
                2 => TypeHint::Exact(TypeId(id(rng, 40))),
                3 => TypeHint::Prim(dexrs_model::Prim::Void),
                4 => TypeHint::Null,
                _ => TypeHint::Int32,
            };
            "hint"
        }
        11 if ni > 0 => {
            let k = rng.below(ni);
            ir.insts[k].block = BlockId(id(rng, nb));
            ir.insts[k].at = CodeUnit(id(rng, 300));
            "inst block or position"
        }
        12 => {
            ir.switch_tables.push(SwitchTable {
                cases: vec![
                    SwitchCase {
                        key: rng.next_u32() as i32,
                        target: BlockId(id(rng, nb)),
                    },
                    SwitchCase {
                        key: rng.next_u32() as i32,
                        target: BlockId(id(rng, nb)),
                    },
                ],
            });
            if let Terminator::Switch { table, .. } = &mut ir.blocks[b].term {
                *table = SwitchId(ir.switch_tables.len() as u32 - 1);
            }
            "switch table"
        }
        13 => {
            ir.array_data.push(dexrs_ir::ArrayData {
                element_width: [0, 1, 3, 8, 16, 0xffff][rng.below(6)],
                data: vec![0xab; rng.below(20)],
            });
            "array data"
        }
        14 => {
            match rng.below(4) {
                0 => ir.values.truncate(rng.below(nv + 1)),
                1 => ir.insts.truncate(rng.below(ni + 1)),
                2 => ir.blocks.truncate(rng.below(nb + 1)),
                _ => ir.operands.truncate(rng.below(ir.operands.len() + 1)),
            }
            "truncation"
        }
        15 => {
            ir.meta.units = [0, 1, u32::MAX, rng.below(64) as u32][rng.below(4)];
            ir.meta.ins = rng.next_u32() as u16;
            "meta"
        }
        16 => {
            ir.blocks[b].start = CodeUnit(id(rng, 300));
            "block start"
        }
        17 => {
            ir.params.push(ValueId(id(rng, nv)));
            if rng.below(2) == 0 && !ir.params.is_empty() {
                ir.params.remove(0);
            }
            "params"
        }
        18 => {
            ir.method = MethodId(id(rng, 6));
            "method"
        }
        _ => {
            for v in &mut ir.operands {
                if rng.below(4) == 0 {
                    *v = ValueId(id(rng, nv));
                }
            }
            "pool values"
        }
    }
}

/// Replaces the destination and fixed operands of `op` with random ids.
fn op_values(op: &mut Op, rng: &mut XorShift64, nv: usize) {
    let fresh = ValueId(id(rng, nv));
    match op {
        Op::Const { dst, .. } | Op::Phi { dst, .. } | Op::Exception { dst } => *dst = fresh,
        Op::Binary { lhs, rhs, .. } | Op::Compare { lhs, rhs, .. } => {
            *lhs = fresh;
            *rhs = ValueId(id(rng, nv));
        }
        Op::Unary { src, .. } => *src = fresh,
        Op::ArrayPut {
            array,
            index,
            value,
            ..
        } => {
            *array = fresh;
            *index = ValueId(id(rng, nv));
            *value = ValueId(id(rng, nv));
        }
        Op::Invoke { dst, .. } | Op::FilledNewArray { dst, .. } => *dst = Some(fresh),
        _ => {
            *op = Op::Const {
                dst: fresh,
                value: ConstValue::I32(0),
            }
        }
    }
}

fn exercise(ir: &MethodIr, names: &NameTable) {
    let checks = [
        verify(ir),
        verify_with(ir, names),
        verify_with(ir, &NameTable::new()),
    ];
    for e in checks.into_iter().filter_map(Result::err) {
        let _ = (e.to_string(), e.invariant(), e.block(), e.inst(), e.value());
    }
    let _ = print(ir, names);
    let _ = print(ir, &NameTable::new());
    let dom = DomTree::new(ir);
    for b in ir.block_ids() {
        let _ = (
            dom.idom(b),
            dom.children(b),
            dom.depth(b),
            dom.dominators(b).count(),
        );
        let _ = dom.common_dominator(b, ir.entry);
        for (_, inst) in ir.insts_of(b) {
            let _ = ir.uses_of(inst).count();
        }
    }
    let loops = Loops::new(ir, &dom);
    for l in loops.ids() {
        let _ = (
            loops.body(l).iter().count(),
            loops.exits(l).count(),
            loops.back_edges(l),
            loops.children(l),
        );
    }
}

#[test]
fn corrupted_methods_never_panic() {
    let names = common::names();
    let mut rng = XorShift64::new(0xc0aa);
    let mut rejected = 0;
    for round in 0..3000 {
        let mut ir = common::random_method(&mut rng, 16, &names);
        let mut what = Vec::new();
        for _ in 0..=rng.below(3) {
            what.push(corrupt(&mut ir, &mut rng));
        }
        let result = catch_unwind(AssertUnwindSafe(|| exercise(&ir, &names.table)));
        assert!(
            result.is_ok(),
            "round {round}: a corruption of {what:?} made an entry point panic"
        );
        rejected += usize::from(verify(&ir).is_err());
    }
    assert!(
        rejected > 2000,
        "most corruptions break an invariant ({rejected} of 3000)"
    );
}

#[test]
fn builder_calls_with_any_ids_never_panic() {
    let mut rng = XorShift64::new(0xb11d);
    for round in 0..2000 {
        let mut b = IrBuilder::new(
            MethodId(0),
            MethodMeta {
                units: 64,
                ..MethodMeta::default()
            },
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            for _ in 0..rng.below(60) {
                let nb = b.block_count();
                let nv = b.value_count();
                let ni = b.inst_count();
                let blk = BlockId(id(&mut rng, nb));
                let val = ValueId(id(&mut rng, nv));
                let inst = InstId(id(&mut rng, ni));
                match rng.below(12) {
                    0 | 1 => {
                        b.new_block(CodeUnit(rng.below(64) as u32));
                    }
                    2 => {
                        b.new_value(TypeHint::Int32);
                    }
                    3 => {
                        b.new_param(TypeHint::Wide);
                    }
                    4 => {
                        let op = match rng.below(3) {
                            0 => Op::Phi {
                                dst: val,
                                args: Operands::EMPTY,
                            },
                            1 => Op::Exception { dst: val },
                            _ => Op::Const {
                                dst: val,
                                value: ConstValue::I32(1),
                            },
                        };
                        b.push_inst(blk, op, CodeUnit(rng.below(64) as u32));
                    }
                    5 => {
                        let other = BlockId(id(&mut rng, nb));
                        let term = match rng.below(3) {
                            0 => Terminator::Goto(other),
                            1 => Terminator::If {
                                cond: dexrs_ir::Cond::Eq,
                                lhs: val,
                                rhs: None,
                                then_: other,
                                else_: blk,
                            },
                            _ => Terminator::Return(Some(val)),
                        };
                        b.set_term(blk, term, (rng.below(2) == 0).then_some(CodeUnit(1)));
                    }
                    6 => {
                        b.add_catch(
                            blk,
                            (rng.below(2) == 0).then_some(TypeId(1)),
                            BlockId(id(&mut rng, nb)),
                        );
                    }
                    7 => b.set_phi_args(inst, &[val, val]),
                    8 => b.replace_phi(inst, val),
                    9 => b.remove_inst(inst),
                    10 => {
                        let _ = b.resolve(val);
                        let _ = b.preds(blk).len();
                        let _ = (b.phi_args(inst), b.term(blk));
                    }
                    _ => {
                        let ops = b.operands(&[val]);
                        let _ = b.operands_of(ops);
                    }
                }
            }
            if let Ok(ir) = b.clone().finish() {
                let _ = verify(&ir);
                let _ = print(&ir, &NameTable::new());
            }
        }));
        assert!(result.is_ok(), "round {round}: a builder call panicked");
    }
}
