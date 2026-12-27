//! Dominator trees and natural loops on classic graphs, and against naive computations on
//! random graphs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    reason = "tests assert on graphs they built themselves, walked by block index"
)]

use super::common;

use common::graph;
use dexrs_ir::{BlockId, CfgEdge, DomTree, EdgeKind, LoopId, Loops, MethodIr};
use dexrs_model::TypeId;
use dexrs_testkit::XorShift64;

fn b(i: u32) -> BlockId {
    BlockId(i)
}

fn idoms(dom: &DomTree, n: u32) -> Vec<Option<u32>> {
    (0..n).map(|i| dom.idom(b(i)).map(|d| d.0)).collect()
}

/// The blocks of a loop body, in id order.
fn body(loops: &Loops, l: u32) -> Vec<u32> {
    let mut ids: Vec<u32> = loops.body(LoopId(l)).iter().map(|x| x.0).collect();
    ids.sort_unstable();
    ids
}

fn exits(loops: &Loops, l: u32) -> Vec<(u32, u32)> {
    loops.exits(LoopId(l)).map(|e| (e.from.0, e.to.0)).collect()
}

#[test]
fn diamond() {
    let ir = graph(4, &[(0, 1), (0, 2), (1, 3), (2, 3)], &[]);
    let dom = DomTree::new(&ir);
    assert_eq!(idoms(&dom, 4), [None, Some(0), Some(0), Some(0)]);
    assert_eq!(dom.rpo()[0], b(0));
    assert_eq!(dom.children(b(0)).len(), 3);
    assert!(dom.dominates(b(0), b(3)));
    assert!(!dom.dominates(b(1), b(3)) && !dom.dominates(b(2), b(3)));
    assert!(dom.dominates(b(3), b(3)) && !dom.strictly_dominates(b(3), b(3)));
    assert_eq!(dom.common_dominator(b(1), b(2)), Some(b(0)));
    assert_eq!(dom.depth(b(3)), Some(1));
    let loops = Loops::new(&ir, &dom);
    assert!(loops.is_empty() && loops.is_reducible());
}

#[test]
fn nested_loops() {
    // 0 -> 1 (outer header) -> 2 (inner header) -> 3 -> 2 (inner latch), 3 -> 4 -> 1
    // (outer latch), 1 -> 5 (exit).
    let ir = graph(
        6,
        &[(0, 1), (1, 2), (1, 5), (2, 3), (3, 2), (3, 4), (4, 1)],
        &[],
    );
    let dom = DomTree::new(&ir);
    assert_eq!(
        idoms(&dom, 6),
        [None, Some(0), Some(1), Some(2), Some(3), Some(1)]
    );
    let loops = Loops::new(&ir, &dom);
    assert_eq!(loops.len(), 2);
    assert_eq!(loops.header(LoopId(0)), Some(b(1)));
    assert_eq!(loops.header(LoopId(1)), Some(b(2)));
    assert_eq!(body(&loops, 0), [1, 2, 3, 4]);
    assert_eq!(body(&loops, 1), [2, 3]);
    assert_eq!(
        loops.body(LoopId(0)).as_slice(),
        [b(1), b(4), b(2), b(3)],
        "a body lists its own blocks in reverse postorder, then its children's bodies"
    );
    assert_eq!(loops.parent(LoopId(1)), Some(LoopId(0)));
    assert_eq!(loops.parent(LoopId(0)), None);
    assert_eq!(loops.children(LoopId(0)), [LoopId(1)]);
    assert_eq!((loops.depth(LoopId(0)), loops.depth(LoopId(1))), (1, 2));
    assert_eq!(loops.innermost(b(3)), Some(LoopId(1)));
    assert_eq!(loops.innermost(b(4)), Some(LoopId(0)));
    assert_eq!(loops.innermost(b(5)), None);
    assert_eq!(
        (
            loops.loop_depth(b(2)),
            loops.loop_depth(b(4)),
            loops.loop_depth(b(0))
        ),
        (2, 1, 0)
    );
    assert_eq!(loops.loop_of_header(b(2)), Some(LoopId(1)));
    assert_eq!(exits(&loops, 0), [(1, 5)]);
    assert_eq!(exits(&loops, 1), [(3, 4)]);
    let back: Vec<_> = loops
        .back_edges(LoopId(1))
        .iter()
        .map(|e| (e.from.0, e.to.0))
        .collect();
    assert_eq!(back, [(3, 2)]);
    assert!(loops.is_reducible());
}

#[test]
fn irreducible_graph() {
    // The cycle 1 <-> 2 has two entries, from 0 to each.
    let ir = graph(4, &[(0, 1), (0, 2), (1, 2), (2, 1), (2, 3)], &[]);
    let dom = DomTree::new(&ir);
    assert_eq!(idoms(&dom, 4), [None, Some(0), Some(0), Some(2)]);
    let loops = Loops::new(&ir, &dom);
    assert!(loops.is_empty(), "an irreducible cycle has no natural loop");
    assert!(!loops.is_reducible());
    assert_eq!(loops.irreducible_edges().len(), 1);
    let e = loops.irreducible_edges()[0];
    assert!(matches!((e.from.0, e.to.0), (1, 2) | (2, 1)));
}

#[test]
fn loop_with_multiple_exits_and_a_self_loop() {
    // 0 -> 1 -> 2 -> 3 -> 1, exits 1 -> 4 and 2 -> 5; 5 loops on itself.
    let ir = graph(
        6,
        &[(0, 1), (1, 2), (1, 4), (2, 3), (2, 5), (3, 1), (5, 5)],
        &[],
    );
    let dom = DomTree::new(&ir);
    let loops = Loops::new(&ir, &dom);
    assert_eq!(loops.len(), 2);
    assert_eq!(body(&loops, 0), [1, 2, 3]);
    assert_eq!(exits(&loops, 0), [(1, 4), (2, 5)]);
    assert_eq!(
        loops.exits(LoopId(0)).next().map(|e| e.kind),
        Some(EdgeKind::IfFalse)
    );
    assert_eq!(body(&loops, 1), [5]);
    assert_eq!(
        loops.back_edges(LoopId(1)),
        [CfgEdge {
            from: b(5),
            to: b(5),
            kind: EdgeKind::Jump
        }]
    );
    assert!(exits(&loops, 1).is_empty());
    assert_eq!(loops.parent(LoopId(1)), None);
}

#[test]
fn exception_edges_into_a_shared_handler() {
    // 0 -> 1 -> 2 -> 3; 1 and 2 throw into handler 4, which jumps back to 1.
    let ir = graph(5, &[(0, 1), (1, 2), (2, 3), (4, 1)], &[(1, 4), (2, 4)]);
    assert_eq!(ir.blocks[4].preds.len(), 2);
    assert!(ir.blocks[4].preds.iter().all(|p| p.edge.is_catch()));
    let dom = DomTree::new(&ir);
    assert_eq!(idoms(&dom, 5), [None, Some(0), Some(1), Some(2), Some(1)]);
    let loops = Loops::new(&ir, &dom);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops.header(LoopId(0)), Some(b(1)));
    assert_eq!(body(&loops, 0), [1, 2, 4]);
    assert_eq!(exits(&loops, 0), [(2, 3)]);
    let back = loops.back_edges(LoopId(0));
    assert_eq!(
        back,
        [CfgEdge {
            from: b(4),
            to: b(1),
            kind: EdgeKind::Jump
        }]
    );
    assert_eq!(
        ir.blocks[1].succs.last().map(|s| s.edge),
        Some(EdgeKind::Catch(Some(TypeId(0)))),
        "catch successors follow the terminator's"
    );
}

#[test]
fn multi_edges_and_unreachable_blocks() {
    // 0 branches to 1 on both edges; 2 is unreachable and jumps to 1.
    let ir = graph(3, &[(0, 1), (0, 1), (2, 1)], &[]);
    assert_eq!(ir.blocks[1].preds.len(), 3);
    let dom = DomTree::new(&ir);
    assert!(!dom.is_reachable(b(2)));
    assert_eq!(dom.rpo(), [b(0), b(1)]);
    assert_eq!(dom.idom(b(1)), Some(b(0)));
    assert_eq!(dom.idom(b(2)), None);
    assert!(!dom.dominates(b(2), b(2)) && !dom.dominates(b(0), b(2)));
    assert_eq!(dom.dfs_interval(b(2)), None);
    assert_eq!(dom.common_dominator(b(1), b(2)), None);
    assert_eq!(dom.dominators(b(2)).count(), 0);
    assert_eq!(dom.dominators(b(1)).collect::<Vec<_>>(), [b(1), b(0)]);
    let loops = Loops::new(&ir, &dom);
    assert!(loops.is_empty());
}

#[test]
fn a_method_without_an_entry_gives_empty_tables() {
    let mut ir = graph(2, &[(0, 1)], &[]);
    ir.entry = BlockId(9);
    let dom = DomTree::new(&ir);
    assert!(dom.rpo().is_empty());
    assert!(!dom.dominates(b(0), b(1)));
    let loops = Loops::new(&ir, &dom);
    assert!(loops.is_empty());
    assert_eq!(loops.body(LoopId(3)).len(), 0);
    assert_eq!(loops.header(LoopId(3)), None);
}

#[test]
fn deep_chains_need_no_stack() {
    // 50,000 blocks in a chain with a back edge from the last to the second: the dominator
    // tree and the loop are 50,000 deep, computed on a 256 KiB stack.
    let n = 50_000u32;
    let mut edges: Vec<(u32, u32)> = (0..n - 1).map(|i| (i, i + 1)).collect();
    edges.push((n - 1, 1));
    let ir = graph(n as usize, &edges, &[]);
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let dom = DomTree::new(&ir);
            assert_eq!(dom.depth(BlockId(n - 1)), Some(n - 1));
            assert!(dom.dominates(BlockId(1), BlockId(n - 1)));
            let loops = Loops::new(&ir, &dom);
            assert_eq!(loops.len(), 1);
            assert_eq!(loops.body(LoopId(0)).len(), (n - 1) as usize);
            assert_eq!(loops.exits(LoopId(0)).count(), 0);
        })
        .unwrap();
    handle.join().unwrap();
}

/// Dominator sets by the textbook data-flow equations, as bit vectors.
fn naive_dominators(ir: &MethodIr) -> Vec<Option<Vec<bool>>> {
    let n = ir.blocks.len();
    let mut reach = vec![false; n];
    let mut stack = vec![ir.entry.index()];
    reach[ir.entry.index()] = true;
    while let Some(x) = stack.pop() {
        for s in &ir.blocks[x].succs {
            if !reach[s.block.index()] {
                reach[s.block.index()] = true;
                stack.push(s.block.index());
            }
        }
    }
    let mut dom: Vec<Option<Vec<bool>>> = (0..n).map(|i| reach[i].then(|| vec![true; n])).collect();
    let mut entry = vec![false; n];
    entry[ir.entry.index()] = true;
    dom[ir.entry.index()] = Some(entry);
    let mut changed = true;
    while changed {
        changed = false;
        for x in 0..n {
            if !reach[x] || x == ir.entry.index() {
                continue;
            }
            let mut set = vec![true; n];
            for p in &ir.blocks[x].preds {
                if let Some(pd) = &dom[p.block.index()] {
                    for k in 0..n {
                        set[k] &= pd[k];
                    }
                }
            }
            set[x] = true;
            if dom[x].as_ref() != Some(&set) {
                dom[x] = Some(set);
                changed = true;
            }
        }
    }
    dom
}

fn random_graph(rng: &mut XorShift64) -> MethodIr {
    let n = 1 + rng.below(30);
    let mut edges = Vec::new();
    for i in 1..n {
        if rng.below(8) != 0 {
            edges.push((rng.below(i) as u32, i as u32));
        }
    }
    for _ in 0..rng.below(3 * n) {
        edges.push((rng.below(n) as u32, rng.below(n) as u32));
    }
    let mut catches = Vec::new();
    for _ in 0..rng.below(n) {
        let from = rng.below(n) as u32;
        if catches.iter().filter(|&&(f, _)| f == from).count() < 3 {
            catches.push((from, rng.below(n) as u32));
        }
    }
    graph(n, &edges, &catches)
}

#[test]
fn dominators_match_the_data_flow_equations() {
    let mut rng = XorShift64::new(0x1d0e);
    for _ in 0..400 {
        let ir = random_graph(&mut rng);
        let dom = DomTree::new(&ir);
        let naive = naive_dominators(&ir);
        let n = ir.blocks.len();
        for x in 0..n {
            let bx = BlockId(x as u32);
            assert_eq!(dom.is_reachable(bx), naive[x].is_some());
            let Some(set) = &naive[x] else { continue };
            for a in 0..n {
                assert_eq!(
                    dom.dominates(BlockId(a as u32), bx),
                    set[a],
                    "B{a} dom B{x}"
                );
            }
            // The immediate dominator is the strict dominator every other strict dominator
            // dominates, and precedes the block in reverse postorder.
            if let Some(d) = dom.idom(bx) {
                assert!(set[d.index()] && d != bx);
                for a in (0..n).filter(|&a| set[a] && a != x) {
                    assert!(dom.dominates(BlockId(a as u32), d));
                }
                assert!(dom.rpo_number(d) < dom.rpo_number(bx));
                assert!(dom.children(d).contains(&bx));
                assert_eq!(dom.depth(bx), dom.depth(d).map(|k| k + 1));
            } else {
                assert_eq!(bx, ir.entry);
            }
        }
    }
}

#[test]
fn loops_match_a_naive_construction() {
    let mut rng = XorShift64::new(0x100b5);
    let mut exits_seen = 0;
    let mut nested_exits = 0;
    for _ in 0..400 {
        let ir = random_graph(&mut rng);
        let dom = DomTree::new(&ir);
        let loops = Loops::new(&ir, &dom);
        let n = ir.blocks.len();
        // Headers and bodies: per header, the blocks reaching a latch without its header.
        let mut headers: Vec<usize> = Vec::new();
        let mut irreducible = 0;
        for &u in dom.rpo() {
            for s in &ir.blocks[u.index()].succs {
                if !dom.is_reachable(s.block) || dom.rpo_number(s.block) > dom.rpo_number(u) {
                    continue;
                }
                if dom.dominates(s.block, u) {
                    if !headers.contains(&s.block.index()) {
                        headers.push(s.block.index());
                    }
                } else {
                    irreducible += 1;
                }
            }
        }
        assert_eq!(loops.irreducible_edges().len(), irreducible);
        assert_eq!(loops.len(), headers.len());
        for l in loops.ids() {
            let h = loops.header(l).unwrap().index();
            assert!(headers.contains(&h));
            let mut want = vec![false; n];
            want[h] = true;
            let mut stack: Vec<usize> = ir
                .blocks
                .iter()
                .enumerate()
                .filter(|(u, blk)| {
                    dom.is_reachable(BlockId(*u as u32))
                        && dom.dominates(BlockId(h as u32), BlockId(*u as u32))
                        && blk.succs.iter().any(|s| s.block.index() == h)
                })
                .map(|(u, _)| u)
                .collect();
            while let Some(x) = stack.pop() {
                if want[x] {
                    continue;
                }
                want[x] = true;
                for p in &ir.blocks[x].preds {
                    if dom.is_reachable(p.block) {
                        stack.push(p.block.index());
                    }
                }
            }
            let got: Vec<bool> = (0..n)
                .map(|x| loops.contains(l, BlockId(x as u32)))
                .collect();
            assert_eq!(got, want, "body of the loop at B{h}");
            assert_eq!(loops.body(l).len(), want.iter().filter(|&&w| w).count());
            // The body lists the loop's own blocks in reverse postorder, then the bodies of
            // its children by id.
            let order: Vec<BlockId> = loops.body(l).iter().collect();
            assert_eq!(order, forest_order(&loops, &dom, l), "body order of B{h}");
            // The exits are every edge from the body to a block outside it, by source in
            // body order, then in successor order.
            let want_exits: Vec<CfgEdge> = order
                .iter()
                .flat_map(|&u| {
                    ir.blocks[u.index()].succs.iter().map(move |s| CfgEdge {
                        from: u,
                        to: s.block,
                        kind: s.edge,
                    })
                })
                .filter(|e| !want[e.to.index()])
                .collect();
            assert_eq!(
                loops.exits(l).collect::<Vec<_>>(),
                want_exits,
                "exits of B{h}"
            );
            exits_seen += want_exits.len();
            // The parent is the smallest other loop holding the header.
            let parent = loops
                .ids()
                .filter(|&o| o != l && loops.contains(o, BlockId(h as u32)))
                .min_by_key(|&o| loops.body(o).len());
            assert_eq!(loops.parent(l), parent);
            assert!(parent.is_none_or(|p| p < l), "parents come first");
        }
        for x in 0..n {
            let bx = BlockId(x as u32);
            let innermost = loops
                .ids()
                .filter(|&l| loops.contains(l, bx))
                .min_by_key(|&l| loops.body(l).len());
            assert_eq!(loops.innermost(bx), innermost);
        }
        // An edge that leaves more than one loop at once.
        for l in loops.ids() {
            if let Some(p) = loops.parent(l) {
                nested_exits += loops.exits(l).filter(|e| !loops.contains(p, e.to)).count();
            }
        }
    }
    assert!(
        exits_seen > 200 && nested_exits > 20,
        "{exits_seen} exits, {nested_exits} leaving two loops at once"
    );
}

/// The documented order of loop `l`'s body: the blocks whose innermost loop is `l` in
/// reverse postorder, then the body of each child in id order.
fn forest_order(loops: &Loops, dom: &DomTree, l: LoopId) -> Vec<BlockId> {
    let mut own: Vec<BlockId> = dom
        .rpo()
        .iter()
        .copied()
        .filter(|&x| loops.innermost(x) == Some(l))
        .collect();
    for &c in loops.children(l) {
        own.extend(forest_order(loops, dom, c));
    }
    own
}

#[test]
fn an_edge_out_of_nested_loops_exits_each_of_them() {
    // 0 -> 1 (outer header) -> 2 (inner header) -> 3; 3 -> 2 (inner latch), 3 -> 4,
    // 4 -> 1 (outer latch), and 3 -> 5 leaves both loops at once; 1 -> 5 leaves the outer.
    let ir = graph(
        6,
        &[
            (0, 1),
            (1, 2),
            (1, 5),
            (2, 3),
            (3, 2),
            (3, 4),
            (3, 5),
            (4, 1),
        ],
        &[],
    );
    let dom = DomTree::new(&ir);
    let loops = Loops::new(&ir, &dom);
    assert_eq!(loops.len(), 2);
    assert_eq!(exits(&loops, 1), [(3, 4), (3, 5)]);
    assert_eq!(exits(&loops, 0), [(1, 5), (3, 5)]);
}
