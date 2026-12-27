//! Property tests: methods built through the builder as a lifter builds them verify, and
//! the builder's bookkeeping (edge order, forwarding, compaction) holds on random input.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    reason = "tests assert on methods they built themselves"
)]

use super::common;

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    BlockId, ConstValue, DomTree, Inst, InstId, IrBuilder, Loops, MethodMeta, Op, Operands, Pred,
    RegWidth, Terminator, TypeHint, ValueId, VerifyError, derive_succs, print, verify, verify_with,
};
use dexrs_model::MethodId;
use dexrs_testkit::XorShift64;

#[test]
fn methods_built_correctly_verify() {
    let names = common::names();
    let mut rng = XorShift64::new(0x5eed1);
    let (mut phis, mut handlers, mut blocks) = (0, 0, 0);
    for round in 0..600 {
        let ir = common::random_method(&mut rng, 40, &names);
        if let Err(e) = verify(&ir) {
            panic!("round {round}: {e}\n{}", print(&ir, &names.table));
        }
        if let Err(e) = verify_with(&ir, &names.table) {
            panic!("round {round}: {e}\n{}", print(&ir, &names.table));
        }
        blocks += ir.blocks.len();
        phis += ir.insts.iter().filter(|i| i.op.is_phi()).count();
        handlers += ir
            .blocks
            .iter()
            .filter(|b| b.preds.iter().any(|p| p.edge.is_catch()))
            .count();
        // The side tables are well defined on it.
        let dom = DomTree::new(&ir);
        assert_eq!(dom.rpo().len(), ir.blocks.len());
        let _ = Loops::new(&ir, &dom);
    }
    assert!(
        blocks > 6000 && phis > 1000 && handlers > 500,
        "{blocks} blocks, {phis} phis, {handlers} handlers"
    );
}

#[test]
fn a_handler_cannot_use_what_its_throwing_block_defines() {
    // Mutations of methods that verify: a handler reads, by an instruction or through a
    // phi argument for the catch edge, a value an ordinary instruction of a block that
    // throws into it defines. The exception edge carries the state before that
    // instruction, so verify must refuse each.
    let names = common::names();
    let mut rng = XorShift64::new(0x0bad_5eed);
    let (mut uses, mut phi_args) = (0, 0);
    for round in 0..600 {
        let ir = common::random_method(&mut rng, 40, &names);
        for (h, blk) in ir.blocks.iter().enumerate() {
            let hb = BlockId(h as u32);
            for (k, pred) in blk.preds.iter().enumerate() {
                if !pred.edge.is_catch() {
                    continue;
                }
                let single =
                    |v: ValueId| ir.values[v.index()].hint.width() == Some(RegWidth::Single);
                let Some(v) = ir
                    .insts_of(pred.block)
                    .filter(|(_, i)| !i.op.is_phi() && !i.op.is_exception())
                    .filter_map(|(_, i)| i.op.dst())
                    .find(|&v| single(v))
                else {
                    continue;
                };
                // An instruction of the handler reads it.
                if pred.block != hb {
                    let mut bad = ir.clone();
                    let inst = InstId(bad.insts.len() as u32);
                    bad.insts.push(Inst {
                        op: Op::MonitorEnter { obj: v },
                        block: hb,
                        at: blk.start,
                    });
                    let entry_insts = ir
                        .insts_of(hb)
                        .take_while(|(_, i)| i.op.is_phi() || i.op.is_exception())
                        .count();
                    bad.blocks[h].insts.insert(entry_insts, inst);
                    match verify(&bad) {
                        Err(
                            VerifyError::UseAcrossCatchEdge {
                                value,
                                block,
                                inst: i,
                                ..
                            }
                            | VerifyError::UseNotDominated {
                                value,
                                block,
                                inst: i,
                                ..
                            },
                        ) if value == v && block == hb && i == Some(inst) => uses += 1,
                        other => panic!(
                            "round {round}: {hb} reads {v} of {}: {other:?}\n{}",
                            pred.block,
                            print(&bad, &names.table)
                        ),
                    }
                }
                // A phi of the handler takes it for the catch edge.
                let phi = ir.insts_of(hb).find_map(|(id, i)| match i.op {
                    Op::Phi { dst, args } if single(dst) => Some((id, args)),
                    _ => None,
                });
                if let Some((id, args)) = phi {
                    let mut bad = ir.clone();
                    bad.operands[args.start as usize + k] = v;
                    match verify(&bad) {
                        Err(VerifyError::PhiArgNotAvailable {
                            value,
                            inst,
                            pred: p,
                            ..
                        }) if value == v && inst == id && p == *pred => phi_args += 1,
                        other => panic!(
                            "round {round}: phi {id} takes {v} from {}: {other:?}\n{}",
                            pred.block,
                            print(&bad, &names.table)
                        ),
                    }
                }
            }
        }
    }
    assert!(
        uses > 200 && phi_args > 50,
        "{uses} uses and {phi_args} phi arguments refused"
    );
}

#[test]
fn printing_is_deterministic_and_total() {
    let names = common::names();
    let mut rng = XorShift64::new(0x9a1);
    for _ in 0..100 {
        let ir = common::random_method(&mut rng, 25, &names);
        let text = print(&ir, &names.table);
        assert_eq!(text, print(&ir, &names.table));
        assert_eq!(text, print(&ir.clone(), &names.table));
        assert_eq!(
            text.lines().filter(|l| l.starts_with('B')).count(),
            ir.blocks.len()
        );
        assert!(!text.contains("<missing"), "{text}");
        // With no names at all every symbol still prints, by id.
        let bare = print(&ir, &dexrs_ir::NameTable::new());
        assert!(bare.starts_with("method <method#0>"));
    }
}

#[test]
fn derived_edges_are_canonical() {
    // Every block's succs are what its terminator and catches imply, and preds list the
    // edges by source block id, then by position among the source's succs.
    let names = common::names();
    let mut rng = XorShift64::new(0xed9e);
    for _ in 0..200 {
        let ir = common::random_method(&mut rng, 30, &names);
        let mut want: Vec<Vec<Pred>> = vec![Vec::new(); ir.blocks.len()];
        for (b, blk) in ir.blocks.iter().enumerate() {
            let mut succs = Vec::new();
            derive_succs(
                &blk.term,
                blk.term_at,
                &blk.catches,
                &ir.switch_tables,
                &mut succs,
            )
            .unwrap();
            assert_eq!(blk.succs, succs);
            for s in succs {
                want[s.block.index()].push(Pred {
                    block: BlockId(b as u32),
                    edge: s.edge,
                });
            }
        }
        for (blk, want) in ir.blocks.iter().zip(want) {
            assert_eq!(blk.preds, want);
        }
    }
}

#[test]
fn forwarding_chains_resolve_and_ids_compact() {
    // A chain of phis, each replaced by the next, ends at a constant; uses anywhere in the
    // chain end up at the constant, and the removed phis leave no hole.
    let mut rng = XorShift64::new(0xf0f0);
    for _ in 0..200 {
        let len = 1 + rng.below(20);
        let meta = MethodMeta {
            units: 64,
            ..MethodMeta::default()
        };
        let mut b = IrBuilder::new(MethodId(0), meta);
        let entry = b.new_block(CodeUnit(0));
        let join = b.new_block(CodeUnit(4));
        b.set_term(entry, Terminator::Goto(join), None);
        let c = b.new_value(TypeHint::Int32);
        b.push_inst(
            entry,
            Op::Const {
                dst: c,
                value: ConstValue::I32(7),
            },
            CodeUnit(0),
        );
        let mut chain = Vec::new();
        for _ in 0..len {
            let v = b.new_value(TypeHint::Int32);
            let phi = b.push_inst(
                join,
                Op::Phi {
                    dst: v,
                    args: Operands::EMPTY,
                },
                CodeUnit(4),
            );
            chain.push((phi, v));
        }
        for &(phi, _) in &chain {
            b.set_phi_args(phi, &[c]);
        }
        // Use every phi value, then replace in a random order: each phi by its successor in
        // the chain, the last by the constant.
        let sum = chain.iter().fold(c, |acc, &(_, v)| {
            let d = b.new_value(TypeHint::Int32);
            b.push_inst(
                join,
                Op::Binary {
                    dst: d,
                    op: dexrs_ir::BinOp::Add,
                    kind: dexrs_ir::NumKind::Int,
                    lhs: acc,
                    rhs: v,
                },
                CodeUnit(5),
            );
            d
        });
        b.set_term(join, Terminator::Return(Some(sum)), Some(CodeUnit(6)));
        let mut order: Vec<usize> = (0..len).collect();
        for k in (1..len).rev() {
            order.swap(k, rng.below(k + 1));
        }
        for k in order {
            let by = chain.get(k + 1).map_or(c, |&(_, v)| v);
            b.replace_phi(chain[k].0, by);
        }
        for &(_, v) in &chain {
            assert_eq!(b.resolve(v), c);
        }
        let (ir, remap) = b.finish_with_remap().unwrap();
        verify(&ir).unwrap();
        assert!(ir.insts.iter().all(|i| !i.op.is_phi()));
        assert_eq!(
            ir.insts.len(),
            1 + len,
            "the constant and the additions remain"
        );
        assert_eq!(ir.values.len(), 1 + len);
        for &(phi, v) in &chain {
            assert_eq!(remap.value(v), Some(ValueId(0)));
            assert_eq!(remap.inst(phi), None);
        }
        for inst in &ir.insts[1..] {
            assert_eq!(
                inst.op.fixed_uses()[1],
                Some(ValueId(0)),
                "every use reads the constant"
            );
        }
    }
}
