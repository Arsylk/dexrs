//! The dominator tree of a method, a side table over its control-flow graph.

use crate::ids::BlockId;
use crate::method::MethodIr;
use crate::work;

/// The marker for "no block" and "not numbered" in the tables below.
const NONE: u32 = u32::MAX;

/// The dominator tree of a [`MethodIr`], over every edge of [`Block::succs`] including
/// exception edges.
///
/// A graph has one dominator tree, whatever computes it. This one comes from Lengauer
/// and Tarjan's semidominator algorithm over a depth-first walk, run iteratively with
/// path compression, which takes `O(m log n)` steps on every graph of `n` blocks and `m`
/// edges. Cooper, Harvey and Kennedy's iterative fixed point, which `docs/IR.md` §3
/// names, gives the same tree but is quadratic on common shapes: a long try range whose
/// blocks all throw into one handler, or a chain of `if`s into one return. Besides
/// immediate dominators and children the tree is numbered in depth-first preorder, so
/// [`dominates`](Self::dominates) is two comparisons.
///
/// Only blocks reachable from the entry are in the tree. An unreachable block has no
/// immediate dominator, no children and no numbers, dominates nothing and is dominated by
/// nothing, not even itself. Successor ids that name no block are ignored, so the tree of
/// an unverified method is well defined; nothing in it recurses, however deep the tree.
///
/// [`Block::succs`]: crate::Block::succs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomTree {
    entry: BlockId,
    rpo: Vec<BlockId>,
    rpo_num: Vec<u32>,
    idom: Vec<u32>,
    child_start: Vec<u32>,
    children: Vec<BlockId>,
    pred_start: Vec<u32>,
    preds: Vec<BlockId>,
    pre: Vec<u32>,
    last: Vec<u32>,
    depth: Vec<u32>,
}

fn at(table: &[u32], b: BlockId) -> u32 {
    table.get(b.index()).copied().unwrap_or(NONE)
}

fn get(table: &[u32], i: u32) -> u32 {
    table.get(i as usize).copied().unwrap_or(NONE)
}

fn set(table: &mut [u32], i: usize, v: u32) {
    if let Some(slot) = table.get_mut(i) {
        *slot = v;
    }
}

/// The slice `start[i]..start[i + 1]` of `items`, empty when out of range.
fn group<'a, T>(start: &[u32], items: &'a [T], i: usize) -> &'a [T] {
    match (start.get(i), i.checked_add(1).and_then(|j| start.get(j))) {
        (Some(&a), Some(&b)) => items.get(a as usize..b as usize).unwrap_or(&[]),
        _ => &[],
    }
}

/// Groups `pairs` of (group index, item) into `n` groups: the returned offsets give
/// group `i` as `items[start[i]..start[i + 1]]`, items keeping their order within a group.
pub(crate) fn csr<T: Copy>(n: usize, pairs: &[(usize, T)]) -> (Vec<u32>, Vec<T>) {
    let mut start = vec![0u32; n + 1];
    for &(g, _) in pairs {
        if let Some(c) = start.get_mut(g + 1) {
            *c += 1;
        }
    }
    for i in 0..n {
        let prev = start.get(i).copied().unwrap_or(0);
        if let Some(c) = start.get_mut(i + 1) {
            *c += prev;
        }
    }
    let mut fill: Vec<u32> = start.clone();
    let mut items: Vec<Option<T>> = vec![None; pairs.len()];
    for &(g, item) in pairs {
        if let Some(pos) = fill.get_mut(g) {
            if let Some(slot) = items.get_mut(*pos as usize) {
                *slot = Some(item);
            }
            *pos += 1;
        }
    }
    (start, items.into_iter().flatten().collect())
}

/// A directed graph over the nodes `0..len()`, kept as successor lists: node `i`'s
/// successors are `targets[start[i]..start[i + 1]]`, in order.
///
/// [`DomTree::new`] builds one from a method's blocks; the verifier builds one whose nodes
/// are halves of blocks and takes its dominator tree through [`DomTree::of_graph`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Graph {
    start: Vec<u32>,
    targets: Vec<BlockId>,
}

impl Graph {
    /// A graph with no node.
    pub(crate) fn new() -> Self {
        Self {
            start: vec![0],
            targets: Vec::new(),
        }
    }

    /// The graph of `ir`'s blocks and their `succs`, without the edges to ids that name
    /// no block.
    pub(crate) fn of_blocks(ir: &MethodIr) -> Self {
        let n = ir.blocks.len();
        let mut g = Self::new();
        g.start.reserve(n);
        for blk in &ir.blocks {
            g.targets
                .extend(blk.succs.iter().map(|s| s.block).filter(|t| t.index() < n));
            g.close_node();
        }
        g
    }

    /// Adds an edge from the node being built (the next node number) to `to`.
    pub(crate) fn edge(&mut self, to: BlockId) {
        self.targets.push(to);
    }

    /// Ends the successor list of the node being built.
    pub(crate) fn close_node(&mut self) {
        self.start
            .push(u32::try_from(self.targets.len()).unwrap_or(NONE));
    }

    /// The number of nodes.
    pub(crate) fn len(&self) -> usize {
        self.start.len().saturating_sub(1)
    }

    fn succs(&self, i: usize) -> &[BlockId] {
        group(&self.start, &self.targets, i)
    }
}

impl DomTree {
    /// The dominator tree of `ir`.
    #[must_use]
    pub fn new(ir: &MethodIr) -> Self {
        Self::of_graph(ir.entry, &Graph::of_blocks(ir))
    }

    /// The dominator tree of `graph` from node `entry`. Successors that name no node are
    /// ignored.
    pub(crate) fn of_graph(entry: BlockId, graph: &Graph) -> Self {
        // Nodes are numbered in u32 with NONE as the marker, so a graph is cut at NONE
        // nodes, far more blocks than any method can hold in memory.
        let len = graph.len().min(NONE as usize);
        let mut tree = Self {
            entry,
            rpo: Vec::new(),
            rpo_num: vec![NONE; len],
            idom: vec![NONE; len],
            child_start: vec![0; len + 1],
            children: Vec::new(),
            pred_start: vec![0; len + 1],
            preds: Vec::new(),
            pre: vec![NONE; len],
            last: vec![NONE; len],
            depth: vec![NONE; len],
        };
        if entry.index() >= len {
            return tree;
        }
        let succs_of = |b: BlockId| graph.succs(b.index());

        // A depth-first walk that visits successors in order: its preorder numbers
        // (`dfnum`, and `vertex` back), each node's parent in the walk, and its postorder.
        let mut dfnum = vec![NONE; len];
        let mut vertex: Vec<BlockId> = Vec::with_capacity(len);
        let mut parent: Vec<u32> = Vec::with_capacity(len);
        let mut post: Vec<BlockId> = Vec::with_capacity(len);
        set(&mut dfnum, entry.index(), 0);
        vertex.push(entry);
        parent.push(NONE);
        let mut stack: Vec<(BlockId, usize)> = vec![(entry, 0)];
        while let Some(top) = stack.last_mut() {
            let (b, i) = *top;
            if let Some(&s) = succs_of(b).get(i) {
                top.1 += 1;
                work::tick(1);
                if s.index() < len && at(&dfnum, s) == NONE {
                    set(&mut dfnum, s.index(), vertex.len() as u32);
                    parent.push(at(&dfnum, b));
                    vertex.push(s);
                    stack.push((s, 0));
                }
            } else {
                post.push(b);
                stack.pop();
            }
        }
        post.reverse();
        tree.rpo = post;
        for (i, b) in tree.rpo.iter().enumerate() {
            set(&mut tree.rpo_num, b.index(), i as u32);
        }

        // Predecessors among reachable blocks, grouped by block, sources in reverse
        // postorder.
        let mut pairs = Vec::new();
        for &b in &tree.rpo {
            for &s in succs_of(b) {
                if at(&tree.rpo_num, s) != NONE {
                    pairs.push((s.index(), b));
                }
            }
        }
        (tree.pred_start, tree.preds) = csr(len, &pairs);

        // Lengauer and Tarjan over preorder numbers: semidominators in reverse preorder,
        // each node linked to its parent once done, a node's immediate dominator fixed
        // from its semidominator's bucket, and a last pass in preorder.
        let count = vertex.len();
        let mut semi: Vec<u32> = (0..count as u32).collect();
        let mut label: Vec<u32> = semi.clone();
        let mut ancestor = vec![NONE; count];
        let mut idom = vec![NONE; count];
        let mut bucket_head = vec![NONE; count];
        let mut bucket_next = vec![NONE; count];
        let mut path: Vec<u32> = Vec::new();
        for num in (1..count).rev() {
            let Some(&node) = vertex.get(num) else {
                continue;
            };
            let num = num as u32;
            for &pred in group(&tree.pred_start, &tree.preds, node.index()) {
                work::tick(1);
                let best = eval(
                    at(&dfnum, pred),
                    &mut ancestor,
                    &mut label,
                    &semi,
                    &mut path,
                );
                let candidate = get(&semi, best);
                if candidate < get(&semi, num) {
                    set(&mut semi, num as usize, candidate);
                }
            }
            let sdom = get(&semi, num);
            set(&mut bucket_next, num as usize, get(&bucket_head, sdom));
            set(&mut bucket_head, sdom as usize, num);
            let up = get(&parent, num);
            set(&mut ancestor, num as usize, up);
            let mut pending = get(&bucket_head, up);
            set(&mut bucket_head, up as usize, NONE);
            while pending != NONE {
                work::tick(1);
                let next = get(&bucket_next, pending);
                let best = eval(pending, &mut ancestor, &mut label, &semi, &mut path);
                let dominator = if get(&semi, best) < get(&semi, pending) {
                    best
                } else {
                    up
                };
                set(&mut idom, pending as usize, dominator);
                pending = next;
            }
        }
        for num in 1..count as u32 {
            let dominator = get(&idom, num);
            if dominator != get(&semi, num) {
                let further = get(&idom, dominator);
                set(&mut idom, num as usize, further);
            }
        }
        set(&mut tree.idom, entry.index(), entry.0);
        for (num, &node) in vertex.iter().enumerate().skip(1) {
            let dominator = get(&idom, num as u32);
            if let Some(&dom) = vertex.get(dominator as usize) {
                set(&mut tree.idom, node.index(), dom.0);
            }
        }

        // Children, in reverse postorder.
        let pairs: Vec<(usize, BlockId)> = tree
            .rpo
            .iter()
            .skip(1)
            .map(|&b| (at(&tree.idom, b) as usize, b))
            .collect();
        (tree.child_start, tree.children) = csr(len, &pairs);

        // Preorder numbers, subtree intervals and depths, without recursion.
        let mut order: Vec<BlockId> = Vec::with_capacity(tree.rpo.len());
        let mut stack = vec![entry];
        while let Some(b) = stack.pop() {
            set(&mut tree.pre, b.index(), order.len() as u32);
            order.push(b);
            stack.extend(
                group(&tree.child_start, &tree.children, b.index())
                    .iter()
                    .rev(),
            );
        }
        let mut size = vec![1u32; len];
        for &b in order.iter().skip(1).rev() {
            let s = at(&size, b);
            let parent = at(&tree.idom, b) as usize;
            if let Some(ps) = size.get_mut(parent) {
                *ps += s;
            }
        }
        for &b in &order {
            let pre = at(&tree.pre, b);
            set(&mut tree.last, b.index(), pre + at(&size, b) - 1);
            let depth = if b == entry {
                0
            } else {
                at(&tree.depth, BlockId(at(&tree.idom, b))).saturating_add(1)
            };
            set(&mut tree.depth, b.index(), depth);
        }
        tree
    }

    /// The entry block, the root of the tree.
    #[must_use]
    pub const fn entry(&self) -> BlockId {
        self.entry
    }

    /// The blocks reachable from the entry, in reverse postorder of a depth-first walk
    /// that visits each block's successors in [`succs`](crate::Block::succs) order. The
    /// entry comes first, and a block's immediate dominator before it.
    #[must_use]
    pub fn rpo(&self) -> &[BlockId] {
        &self.rpo
    }

    /// The position of `b` in [`rpo`](Self::rpo), `None` for an unreachable block.
    #[must_use]
    pub fn rpo_number(&self, b: BlockId) -> Option<usize> {
        let n = at(&self.rpo_num, b);
        (n != NONE).then_some(n as usize)
    }

    /// Whether `b` is reachable from the entry.
    #[must_use]
    pub fn is_reachable(&self, b: BlockId) -> bool {
        at(&self.rpo_num, b) != NONE
    }

    /// The immediate dominator of `b`; `None` for the entry and for an unreachable block.
    #[must_use]
    pub fn idom(&self, b: BlockId) -> Option<BlockId> {
        let d = at(&self.idom, b);
        (d != NONE && b != self.entry).then_some(BlockId(d))
    }

    /// The blocks `b` immediately dominates, in reverse postorder.
    #[must_use]
    pub fn children(&self, b: BlockId) -> &[BlockId] {
        group(&self.child_start, &self.children, b.index())
    }

    /// The depth-first numbering of the tree at `b`: its preorder number and the largest
    /// preorder number in its subtree, so `b` dominates exactly the blocks numbered in
    /// that closed interval. `None` for an unreachable block.
    #[must_use]
    pub fn dfs_interval(&self, b: BlockId) -> Option<(u32, u32)> {
        let pre = at(&self.pre, b);
        (pre != NONE).then(|| (pre, at(&self.last, b)))
    }

    /// The depth of `b` in the tree, 0 for the entry; `None` for an unreachable block.
    #[must_use]
    pub fn depth(&self, b: BlockId) -> Option<u32> {
        let d = at(&self.depth, b);
        (d != NONE).then_some(d)
    }

    /// Whether `a` dominates `b`: every path from the entry to `b` passes through `a`.
    /// Every reachable block dominates itself. False when either block is unreachable.
    #[must_use]
    pub fn dominates(&self, a: BlockId, b: BlockId) -> bool {
        match (self.dfs_interval(a), self.dfs_interval(b)) {
            (Some((pre_a, last_a)), Some((pre_b, _))) => pre_a <= pre_b && pre_b <= last_a,
            _ => false,
        }
    }

    /// Whether `a` dominates `b` and is not `b`.
    #[must_use]
    pub fn strictly_dominates(&self, a: BlockId, b: BlockId) -> bool {
        a != b && self.dominates(a, b)
    }

    /// `b` and its dominators up to the entry, nearest first; empty for an unreachable
    /// block.
    pub fn dominators(&self, b: BlockId) -> impl Iterator<Item = BlockId> + '_ {
        let mut next = self.is_reachable(b).then_some(b);
        core::iter::from_fn(move || {
            let cur = next?;
            next = self.idom(cur);
            Some(cur)
        })
    }

    /// The nearest block that dominates both `a` and `b`, `None` when either is
    /// unreachable.
    #[must_use]
    pub fn common_dominator(&self, a: BlockId, b: BlockId) -> Option<BlockId> {
        let (mut a, mut b) = (a, b);
        let (mut da, mut db) = (self.depth(a)?, self.depth(b)?);
        while da > db {
            a = self.idom(a)?;
            da -= 1;
        }
        while db > da {
            b = self.idom(b)?;
            db -= 1;
        }
        while a != b {
            a = self.idom(a)?;
            b = self.idom(b)?;
        }
        Some(a)
    }

    /// The predecessors of `b` among reachable blocks, once per edge, in no particular
    /// order.
    pub(crate) fn reachable_preds(&self, b: BlockId) -> &[BlockId] {
        group(&self.pred_start, &self.preds, b.index())
    }
}

/// The node of the smallest semidominator on the path from preorder number `v` up to the
/// root of its tree in the forest `ancestor`, compressing that path (Lengauer and Tarjan's
/// `EVAL` with `COMPRESS`, iteratively, `path` its scratch).
fn eval(v: u32, ancestor: &mut [u32], label: &mut [u32], semi: &[u32], path: &mut Vec<u32>) -> u32 {
    if get(ancestor, v) == NONE {
        return v;
    }
    path.clear();
    let mut x = v;
    loop {
        let a = get(ancestor, x);
        if a == NONE || get(ancestor, a) == NONE {
            break;
        }
        path.push(x);
        x = a;
    }
    work::tick(path.len());
    while let Some(y) = path.pop() {
        let a = get(ancestor, y);
        let (la, ly) = (get(label, a), get(label, y));
        if get(semi, la) < get(semi, ly) {
            set(label, y as usize, la);
        }
        set(ancestor, y as usize, get(ancestor, a));
    }
    get(label, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{Cond, Terminator};
    use crate::builder::IrBuilder;
    use crate::meta::MethodMeta;
    use crate::value::TypeHint;
    use dexrs_insn::CodeUnit;
    use dexrs_model::MethodId;

    #[test]
    fn csr_groups_keep_their_order() {
        let (start, items) = csr(3, &[(2, 'a'), (0, 'b'), (2, 'c'), (7, 'x')]);
        assert_eq!(start, [0, 1, 1, 3]);
        assert_eq!(group(&start, &items, 0), ['b']);
        assert_eq!(group(&start, &items, 1), [] as [char; 0]);
        assert_eq!(group(&start, &items, 2), ['a', 'c']);
        assert_eq!(group(&start, &items, 9), [] as [char; 0]);
    }

    fn meta(units: u32) -> MethodMeta {
        MethodMeta {
            units,
            ..MethodMeta::default()
        }
    }

    /// The steps of [`DomTree::new`] on `ir`, after checking a few of its answers.
    fn steps_of(ir: &MethodIr) -> (DomTree, u64) {
        work::take();
        let dom = DomTree::new(ir);
        (dom, work::take())
    }

    #[test]
    fn a_long_try_range_into_one_handler_takes_linear_steps() {
        // B0 -> B1 -> ... -> B(n-1) -> return block R, every Bi throwing into handler H
        // with `types` catch types: the shape IR.md section 2 gives a long try range.
        for (n, types) in [(32_000u32, 1u32), (2_000, 64)] {
            let mut b = IrBuilder::new(MethodId(0), meta(4 * n + 8));
            let blocks: Vec<BlockId> = (0..n).map(|i| b.new_block(CodeUnit(4 * i))).collect();
            let ret = b.new_block(CodeUnit(4 * n));
            let handler = b.new_block(CodeUnit(4 * n + 4));
            for (i, &blk) in blocks.iter().enumerate() {
                let next = blocks.get(i + 1).copied().unwrap_or(ret);
                b.set_term(blk, Terminator::Goto(next), None);
                for t in 0..types {
                    b.add_catch(blk, Some(dexrs_model::TypeId(t)), handler);
                }
            }
            b.set_term(ret, Terminator::Return(None), Some(CodeUnit(4 * n)));
            b.set_term(handler, Terminator::Return(None), Some(CodeUnit(4 * n + 4)));
            let ir = b.finish().unwrap();
            let (dom, steps) = steps_of(&ir);
            assert_eq!(dom.idom(handler), Some(blocks[0]));
            assert_eq!(dom.idom(ret), Some(blocks[n as usize - 1]));
            assert_eq!(dom.depth(ret), Some(n));
            let edges: usize = ir.blocks.iter().map(|b| b.succs.len()).sum();
            let bound = 8 * (ir.blocks.len() + edges) as u64;
            assert!(
                steps <= bound,
                "{steps} steps for {n} blocks with {types} catch types ({edges} edges)"
            );
        }
    }

    #[test]
    fn a_chain_of_ifs_into_one_return_takes_linear_steps() {
        let n = 32_000u32;
        let mut b = IrBuilder::new(MethodId(0), meta(2 * n + 4));
        let blocks: Vec<BlockId> = (0..n).map(|i| b.new_block(CodeUnit(2 * i))).collect();
        let ret = b.new_block(CodeUnit(2 * n));
        let p = b.new_param(TypeHint::Int32);
        for (i, &blk) in blocks.iter().enumerate() {
            let next = blocks.get(i + 1).copied().unwrap_or(ret);
            let term = Terminator::If {
                cond: Cond::Eq,
                lhs: p,
                rhs: None,
                then_: ret,
                else_: next,
            };
            b.set_term(blk, term, Some(CodeUnit(2 * i as u32)));
        }
        b.set_term(ret, Terminator::Return(None), Some(CodeUnit(2 * n)));
        let ir = b.finish().unwrap();
        let (dom, steps) = steps_of(&ir);
        assert_eq!(dom.idom(ret), Some(blocks[0]));
        assert_eq!(dom.depth(blocks[n as usize - 1]), Some(n - 1));
        assert!(
            steps <= 8 * 3 * u64::from(n),
            "{steps} steps for {n} blocks"
        );
    }
}
