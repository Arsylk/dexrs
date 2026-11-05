//! Shared helpers of the dexrs-ir integration tests: methods built from edge lists, and
//! random methods that are valid by construction.

#![allow(
    dead_code,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    reason = "each test binary uses a different part of the helpers, which build methods by block index with short local names"
)]

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    BinOp, BlockId, CmpOp, ConstValue, DomTree, ElemKind, InstId, InvokeKind, InvokeTarget,
    IrBuilder, MethodIr, MethodMeta, NameTable, NumKind, Op, Operands, SwitchCase, SwitchTable,
    Terminator, TypeHint, UnOp, ValueId,
};
use dexrs_model::{MethodId, TypeId};
use dexrs_testkit::XorShift64;

/// A method whose blocks `0..n` are joined by `edges` (normal successors, in order per
/// source) and `catches` (handler edges, each with its own type), for graph tests.
///
/// A block with no normal successor returns, one with one jumps, one with two branches
/// (`then` is the first), one with more switches over keys `0..` with the last as default.
/// Block `i` starts at code unit `4 * i`. The method is not meant to verify: handlers hold
/// no `Exception`.
pub fn graph(n: usize, edges: &[(u32, u32)], catches: &[(u32, u32)]) -> MethodIr {
    let units = 4 * n as u32 + 4;
    let mut b = IrBuilder::new(
        MethodId(0),
        MethodMeta {
            units,
            ..MethodMeta::default()
        },
    );
    let blocks: Vec<BlockId> = (0..n)
        .map(|i| b.new_block(CodeUnit(4 * i as u32)))
        .collect();
    let key = b.new_param(TypeHint::Int32);
    let mut by_source: Vec<Vec<BlockId>> = vec![Vec::new(); n];
    for &(f, t) in edges {
        by_source[f as usize].push(BlockId(t));
    }
    let mut catches_by_source: Vec<Vec<BlockId>> = vec![Vec::new(); n];
    for &(f, h) in catches {
        catches_by_source[f as usize].push(BlockId(h));
    }
    for (i, &blk) in blocks.iter().enumerate() {
        let succs = &by_source[i];
        let at = Some(CodeUnit(4 * i as u32 + 1));
        let term = match succs.as_slice() {
            [] => Terminator::Return(None),
            [t] => Terminator::Goto(*t),
            [then_, else_] => Terminator::If {
                cond: dexrs_ir::Cond::Ne,
                lhs: key,
                rhs: None,
                then_: *then_,
                else_: *else_,
            },
            [cases @ .., default] => {
                let cases = cases
                    .iter()
                    .enumerate()
                    .map(|(k, &target)| SwitchCase {
                        key: k as i32,
                        target,
                    })
                    .collect();
                let table = b.add_switch_table(SwitchTable { cases });
                Terminator::Switch {
                    key,
                    table,
                    default: *default,
                }
            }
        };
        b.set_term(blk, term, at);
        for (ty, &h) in catches_by_source[i].iter().enumerate() {
            assert!(b.add_catch(blk, Some(TypeId(ty as u32)), h));
        }
    }
    b.finish().expect("the graph builds")
}

/// The names of the random methods: classes `Lp/C;`, exceptions `Lp/E0;`.., `Throwable`,
/// and the static methods they call.
pub struct Names {
    pub table: NameTable,
    pub method: MethodId,
    pub int: TypeId,
    pub long: TypeId,
    pub class: TypeId,
    pub throwable: TypeId,
    pub exceptions: Vec<TypeId>,
    pub takes_int_long: MethodId,
    pub returns_long: MethodId,
}

pub fn names() -> Names {
    let mut table = NameTable::new();
    let method = table.add_method("Lp/C;", "m", "V", &["I", "J"]);
    let int = table.add_type("I");
    let long = table.add_type("J");
    let class = table.add_type("Lp/C;");
    let throwable = table.add_type("Ljava/lang/Throwable;");
    let exceptions = (0..6)
        .map(|k| table.add_type(&format!("Lp/E{k};")))
        .collect();
    let takes_int_long = table.add_method("Lp/C;", "f", "V", &["I", "J"]);
    let returns_long = table.add_method("Lp/C;", "g", "J", &["I"]);
    Names {
        table,
        method,
        int,
        long,
        class,
        throwable,
        exceptions,
        takes_int_long,
        returns_long,
    }
}

/// What a catch edge of a random graph catches: exception `Ep/Ek;`, or everything.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Caught {
    Typed(usize),
    All,
}

/// A value of a random method: its block (`None` for a parameter), whether it is defined
/// at the block's entry (a phi or the exception), and its width.
#[derive(Clone, Copy)]
struct GenDef {
    value: ValueId,
    block: Option<usize>,
    at_entry: bool,
    pair: bool,
}

/// One edge of a random graph: normal (`catch: None`) or a catch edge.
#[derive(Clone, Copy)]
struct GenEdge {
    from: usize,
    to: usize,
    catch: Option<Caught>,
}

/// A random method of up to `max_blocks` blocks that verifies by construction, built
/// through the builder as a lifter would: phis pushed when the block is entered and given
/// their arguments at the end, some of them trivial and replaced, some dead and removed.
///
/// Values are visible as `docs/IR.md` §2 says: a catch edge from a block carries the state
/// at the block's entry. Each block is two nodes of a half-block graph, its entry (phis
/// and the exception, leaving by the catch edges) and the rest (leaving by the normal
/// edges); an instruction or terminator reads at the rest of its block, a phi argument
/// at the rest of a normal predecessor or at the entry of a catch predecessor, and sees
/// the values whose node dominates that point. So a handler never reads a value an
/// ordinary instruction of a block that throws into it defines.
///
/// The method is `Lp/C;->m(IJ)V`, static, with an `int` and a `long` parameter, so a value
/// of either width is visible everywhere.
pub fn random_method(rng: &mut XorShift64, max_blocks: usize, names: &Names) -> MethodIr {
    let n = 2 + rng.below(max_blocks.saturating_sub(1));
    // Which blocks are handlers: entered only by catch edges.
    let handler: Vec<bool> = (0..n).map(|i| i > 0 && rng.below(5) == 0).collect();
    let mut edges: Vec<GenEdge> = Vec::new();
    // Per source: the typed catches so far and whether it has its catch-all. Catch `k` of
    // every source catches `Ep/Ek;`, so a handler is reached with one type or several.
    let mut typed = vec![0usize; n];
    let mut catch_all = vec![false; n];
    let mut add_catch =
        |edges: &mut Vec<GenEdge>, from: usize, to: usize, rng: &mut XorShift64| -> bool {
            let ty = if !catch_all[from] && rng.below(4) == 0 {
                catch_all[from] = true;
                Caught::All
            } else if typed[from] < names.exceptions.len() {
                typed[from] += 1;
                Caught::Typed(typed[from] - 1)
            } else {
                return false;
            };
            edges.push(GenEdge {
                from,
                to,
                catch: Some(ty),
            });
            true
        };
    for i in 1..n {
        if handler[i] {
            let start = rng.below(i);
            let added = (0..i).any(|k| add_catch(&mut edges, (start + k) % i, i, rng));
            assert!(added, "some earlier block has room for one more catch");
        } else {
            edges.push(GenEdge {
                from: rng.below(i),
                to: i,
                catch: None,
            });
        }
    }
    for _ in 0..rng.below(2 * n) {
        let from = rng.below(n);
        let to = 1 + rng.below(n - 1);
        if handler[to] {
            add_catch(&mut edges, from, to, rng);
        } else {
            edges.push(GenEdge {
                from,
                to,
                catch: None,
            });
        }
    }
    // A catch-all comes last among a source's catches.
    edges.sort_by_key(|e| (e.from, e.catch == Some(Caught::All)));

    let meta = MethodMeta {
        registers: 8,
        ins: 3,
        outs: 3,
        units: 8 * n as u32 + 8,
        ..MethodMeta::default()
    };
    let mut b = IrBuilder::new(names.method, meta);
    let blocks: Vec<BlockId> = (0..n)
        .map(|i| b.new_block(CodeUnit(8 * i as u32)))
        .collect();
    let p_int = b.new_param(TypeHint::Exact(names.int));
    let p_long = b.new_param(TypeHint::Exact(names.long));

    // The skeleton: terminators over the parameters, and the catches.
    let mut terms: Vec<(Vec<BlockId>, Option<SwitchId>)> = Vec::new();
    for (i, &blk) in blocks.iter().enumerate() {
        let succs: Vec<BlockId> = edges
            .iter()
            .filter(|e| e.from == i && e.catch.is_none())
            .map(|e| BlockId(e.to as u32))
            .collect();
        let table = (succs.len() > 2).then(|| {
            let cases = succs[..succs.len() - 1]
                .iter()
                .enumerate()
                .map(|(k, &target)| SwitchCase {
                    key: 3 * k as i32 - 1,
                    target,
                })
                .collect();
            b.add_switch_table(SwitchTable { cases })
        });
        let term = terminator(&succs, table, p_int, rng.below(2) == 0);
        b.set_term(blk, term, Some(CodeUnit(8 * i as u32 + 7)));
        for e in edges.iter().filter(|e| e.from == i) {
            if let Some(caught) = e.catch {
                let ty = match caught {
                    Caught::Typed(k) => Some(names.exceptions[k]),
                    Caught::All => None,
                };
                assert!(
                    b.add_catch(blk, ty, BlockId(e.to as u32)),
                    "catch types are distinct"
                );
            }
        }
        terms.push((succs, table));
    }
    let skeleton = b.clone().finish().expect("the skeleton builds");
    let dom = DomTree::new(&skeleton);
    let half = half_block_dominators(&skeleton);

    // Values by width, with their blocks; parameters are visible everywhere.
    let mut defs: Vec<GenDef> = vec![
        GenDef {
            value: p_int,
            block: None,
            at_entry: true,
            pair: false,
        },
        GenDef {
            value: p_long,
            block: None,
            at_entry: true,
            pair: true,
        },
    ];
    // Whether `d` is available at half-block node `at`.
    let available = |d: &GenDef, at: BlockId| {
        d.block
            .is_none_or(|db| half.dominates(node_of(db, !d.at_entry), at))
    };
    let visible_in = |defs: &[GenDef], blk: usize, pair: bool| -> Vec<ValueId> {
        defs.iter()
            .filter(|d| d.pair == pair && available(d, node_of(blk, true)))
            .map(|d| d.value)
            .collect()
    };
    let mut phis: Vec<(InstId, usize, bool)> = Vec::new();
    for &blk in dom.rpo() {
        let i = blk.index();
        let at = CodeUnit(8 * i as u32);
        let preds = b.preds(blk).len();
        let nphis = if i == 0 {
            0
        } else {
            rng.below(if preds > 1 { 3 } else { 2 })
        };
        for _ in 0..nphis {
            let pair = rng.below(2) == 0;
            let v = b.new_value(if pair {
                TypeHint::Wide
            } else {
                TypeHint::Int32
            });
            let phi = b.push_inst(
                blk,
                Op::Phi {
                    dst: v,
                    args: Operands::EMPTY,
                },
                at,
            );
            phis.push((phi, i, pair));
            defs.push(GenDef {
                value: v,
                block: Some(i),
                at_entry: true,
                pair,
            });
        }
        if handler[i] {
            let types: Vec<Option<TypeId>> = b
                .preds(blk)
                .iter()
                .map(|p| match p.edge {
                    dexrs_ir::EdgeKind::Catch(t) => t,
                    _ => unreachable!("handlers are entered only through catch edges"),
                })
                .collect();
            let hint = if types.iter().all(|&t| t == types[0]) {
                TypeHint::Exact(types[0].unwrap_or(names.throwable))
            } else {
                TypeHint::Ref
            };
            let v = b.new_value(hint);
            b.push_inst(blk, Op::Exception { dst: v }, at);
            defs.push(GenDef {
                value: v,
                block: Some(i),
                at_entry: true,
                pair: false,
            });
        }
        for k in 0..rng.below(5) {
            let at = CodeUnit(8 * i as u32 + 1 + k as u32);
            let singles = visible_in(&defs, i, false);
            let pairs = visible_in(&defs, i, true);
            let s = |rng: &mut XorShift64| singles[rng.below(singles.len())];
            let p = |rng: &mut XorShift64| pairs[rng.below(pairs.len())];
            let (op, dst): (Op, Option<(ValueId, bool)>) = match rng.below(10) {
                0 => {
                    let d = b.new_value(TypeHint::Int32);
                    (
                        Op::Const {
                            dst: d,
                            value: ConstValue::I32(rng.next_u32() as i32),
                        },
                        Some((d, false)),
                    )
                }
                1 => {
                    let d = b.new_value(TypeHint::Wide);
                    (
                        Op::Const {
                            dst: d,
                            value: ConstValue::I64(rng.next_u64() as i64),
                        },
                        Some((d, true)),
                    )
                }
                2 => {
                    let d = b.new_value(TypeHint::Int32);
                    let op = Op::Binary {
                        dst: d,
                        op: BinOp::Xor,
                        kind: NumKind::Int,
                        lhs: s(rng),
                        rhs: s(rng),
                    };
                    (op, Some((d, false)))
                }
                3 => {
                    let d = b.new_value(TypeHint::Wide);
                    let op = Op::Binary {
                        dst: d,
                        op: BinOp::Shl,
                        kind: NumKind::Long,
                        lhs: p(rng),
                        rhs: s(rng),
                    };
                    (op, Some((d, true)))
                }
                4 => {
                    let d = b.new_value(TypeHint::Prim(dexrs_model::Prim::Long));
                    (
                        Op::Unary {
                            dst: d,
                            op: UnOp::IntToLong,
                            src: s(rng),
                        },
                        Some((d, true)),
                    )
                }
                5 => {
                    let d = b.new_value(TypeHint::Prim(dexrs_model::Prim::Int));
                    (
                        Op::Compare {
                            dst: d,
                            op: CmpOp::CmpLong,
                            lhs: p(rng),
                            rhs: p(rng),
                        },
                        Some((d, false)),
                    )
                }
                6 => {
                    let d = b.new_value(TypeHint::Exact(names.class));
                    (
                        Op::NewInstance {
                            dst: d,
                            ty: names.class,
                        },
                        Some((d, false)),
                    )
                }
                7 => {
                    let args = b.operands(&[s(rng), p(rng)]);
                    let op = Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(names.takes_int_long),
                        args,
                    };
                    (op, None)
                }
                8 => {
                    let d = b.new_value(TypeHint::Wide);
                    let args = b.operands(&[s(rng)]);
                    let op = Op::Invoke {
                        dst: Some(d),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(names.returns_long),
                        args,
                    };
                    (op, Some((d, true)))
                }
                _ => {
                    let d = b.new_value(TypeHint::Int32);
                    (
                        Op::ArrayGet {
                            dst: d,
                            kind: ElemKind::Int,
                            array: s(rng),
                            index: s(rng),
                        },
                        Some((d, false)),
                    )
                }
            };
            b.push_inst(blk, op, at);
            if let Some((value, pair)) = dst {
                defs.push(GenDef {
                    value,
                    block: Some(i),
                    at_entry: false,
                    pair,
                });
            }
        }
        // The real terminator, over values visible at the block's end.
        let singles = visible_in(&defs, i, false);
        let (succs, table) = &terms[i];
        let mut term = terminator(
            succs,
            *table,
            singles[rng.below(singles.len())],
            rng.below(2) == 0,
        );
        if let Terminator::If { rhs: Some(r), .. } = &mut term {
            *r = singles[rng.below(singles.len())];
        }
        b.set_term(blk, term, Some(CodeUnit(8 * i as u32 + 7)));
    }

    // Phi arguments: what is visible at the end of a normal predecessor, or at the entry
    // of a catch predecessor.
    for &(phi, i, pair) in &phis {
        let preds = b.preds(BlockId(i as u32)).to_vec();
        let mut args = Vec::with_capacity(preds.len());
        for pred in &preds {
            let at = node_of(pred.block.index(), !pred.edge.is_catch());
            let candidates: Vec<ValueId> = defs
                .iter()
                .filter(|d| d.pair == pair && available(d, at))
                .map(|d| d.value)
                .collect();
            args.push(candidates[rng.below(candidates.len())]);
        }
        b.set_phi_args(phi, &args);
    }
    // Some phis are trivial: replace them by the parameter of their width. A phi nothing
    // uses may be removed instead.
    for &(phi, _, pair) in &phis {
        match rng.below(6) {
            0 => b.replace_phi(phi, if pair { p_long } else { p_int }),
            1 if !used(&b, phi) => b.remove_inst(phi),
            _ => {}
        }
    }
    b.finish().expect("a random method builds")
}

/// The node of block `b` in the half-block graph of [`half_block_dominators`]: its rest
/// when `rest`, else its entry.
pub fn node_of(b: usize, rest: bool) -> BlockId {
    BlockId(2 * b as u32 + u32::from(rest))
}

/// The dominator tree of `ir`'s half-block graph: node `2b` is block `b`'s entry (its phis
/// and exception), with an edge to node `2b + 1`, the rest of the block, and `b`'s catch
/// edges; node `2b + 1` has `b`'s other edges. Edges enter the entry node of their target.
pub fn half_block_dominators(ir: &MethodIr) -> DomTree {
    let mut edges = Vec::new();
    let mut catches = Vec::new();
    for (b, blk) in ir.blocks.iter().enumerate() {
        let (entry, rest) = (node_of(b, false).0, node_of(b, true).0);
        edges.push((entry, rest));
        for s in &blk.succs {
            let to = node_of(s.block.index(), false).0;
            if s.edge.is_catch() {
                catches.push((entry, to));
            } else {
                edges.push((rest, to));
            }
        }
    }
    let mut g = graph(2 * ir.blocks.len(), &edges, &catches);
    g.entry = node_of(ir.entry.index(), false);
    DomTree::new(&g)
}

/// Whether anything in the builder still uses the value of `phi`.
fn used(b: &IrBuilder, phi: InstId) -> bool {
    let Some(v) = b.inst(phi).and_then(|i| i.op.dst()) else {
        return false;
    };
    let by_inst = (0..b.inst_count()).any(|k| {
        let id = InstId(k as u32);
        let Some(inst) = b.inst(id) else { return false };
        !b.is_removed(id)
            && (inst.op.fixed_uses().contains(&Some(v))
                || inst
                    .op
                    .list()
                    .is_some_and(|ops| b.operands_of(ops).contains(&v)))
    });
    let by_term = (0..b.block_count()).any(|k| {
        b.term(BlockId(k as u32))
            .is_some_and(|(t, _)| t.uses().contains(&Some(v)))
    });
    by_inst || by_term
}

fn terminator(
    succs: &[BlockId],
    table: Option<dexrs_ir::SwitchId>,
    key: ValueId,
    zero: bool,
) -> Terminator {
    match succs {
        [] => Terminator::Return(None),
        [t] => Terminator::Goto(*t),
        [then_, else_] => Terminator::If {
            cond: dexrs_ir::Cond::Lt,
            lhs: key,
            rhs: if zero { None } else { Some(key) },
            then_: *then_,
            else_: *else_,
        },
        [.., default] => Terminator::Switch {
            key,
            table: table.expect("a switch has a table"),
            default: *default,
        },
    }
}

use dexrs_ir::SwitchId;
