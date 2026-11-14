//! Control-flow facts over one method's IR that the evaluator's analyses share: dominance
//! through an instruction's normal completion (`docs/DEOBF.md` §7.1), the blocks on paths
//! between two blocks, and loop membership (§5.4).
//!
//! "A dominates B through A's normal completion" is read as: B is reachable from the entry,
//! and not once the normal (non-catch) out-edges of A's block are removed. Every path to B
//! then leaves A's block by a normal edge, after A completed. A block that A's handler also
//! reaches (the handler falls through to a join after the try) is not dominated, since the
//! handler path skips A's completion. For a block without catch edges this is strict
//! dominance. (§7.1 states it as "computed without the catch edges of the instruction's own
//! block", which counts that join as dominated.)
//!
//! Instruction positions, the strongly connected components (the blocks on cycles, and a
//! topological rank of each block's component) and the dominators of normal completion are
//! computed once (the last two on first use), so that each query of the analyses costs O(1)
//! per instruction it looks at, and a reachability query only the blocks between its ends in
//! topological order ([`Flow::reaches_any`]).

use std::cell::OnceCell;

use dexrs_ir::{BlockId, DomTree, InstId, Loops, MethodIr};

/// Dominators, loops and reachability of one method's IR.
#[derive(Debug)]
pub struct Flow<'a> {
    ir: &'a MethodIr,
    dom: DomTree,
    loops: Loops,
    /// Each instruction's block and position in it, by instruction index.
    positions: Vec<Option<(BlockId, usize)>>,
    /// The strongly connected components, computed on first use.
    sccs: OnceCell<Sccs>,
    /// The dominators of the graph that splits each block at its normal completion,
    /// computed on first use.
    split: OnceCell<SplitDom>,
}

impl<'a> Flow<'a> {
    /// The flow facts of `ir`.
    #[must_use]
    pub fn new(ir: &'a MethodIr) -> Self {
        let dom = DomTree::new(ir);
        let loops = Loops::new(ir, &dom);
        let mut positions = vec![None; ir.insts.len()];
        for (bi, block) in ir.blocks.iter().enumerate() {
            for (k, &i) in block.insts.iter().enumerate() {
                if let Some(slot) = positions.get_mut(i.index()) {
                    *slot = Some((BlockId(bi as u32), k));
                }
            }
        }
        Self {
            ir,
            dom,
            loops,
            positions,
            sccs: OnceCell::new(),
            split: OnceCell::new(),
        }
    }

    /// The method's IR.
    #[must_use]
    pub fn ir(&self) -> &'a MethodIr {
        self.ir
    }

    /// The dominator tree (exception edges included).
    #[must_use]
    pub fn dom(&self) -> &DomTree {
        &self.dom
    }

    /// The position of instruction `i` in its block, or `None`.
    #[must_use]
    pub fn position(&self, i: InstId) -> Option<(BlockId, usize)> {
        self.positions.get(i.index()).copied().flatten()
    }

    /// Whether instruction `a` dominates instruction `b` through `a`'s normal completion:
    /// `a` precedes `b` in one block, or `a`'s block dominates `b`'s through its normal
    /// completion ([`block_dominates_normally`](Self::block_dominates_normally)).
    #[must_use]
    pub fn dominates(&self, a: InstId, b: InstId) -> bool {
        let (Some((ab, ai)), Some((bb, bi))) = (self.position(a), self.position(b)) else {
            return false;
        };
        if ab == bb {
            return ai < bi;
        }
        self.block_dominates_normally(ab, bb)
    }

    /// Whether the end of block `a` (its normal completion) dominates block `b`: `b` is
    /// reachable, and not without `a`'s normal out-edges. For a block without catch edges
    /// that is strict dominance; otherwise it is dominance in the graph that splits every
    /// block into its start, which its catch edges leave, and its normal completion, which
    /// its normal edges leave (a block's catch edges apply to its throwing instruction,
    /// which IR.md §2 puts first).
    #[must_use]
    pub fn block_dominates_normally(&self, a: BlockId, b: BlockId) -> bool {
        let has_catches = self.ir.block(a).is_some_and(|x| !x.catches.is_empty());
        if !has_catches {
            return a != b && self.dom.dominates(a, b);
        }
        self.split_dom().dominates(2 * a.index() + 1, 2 * b.index())
    }

    /// The split graph's dominator tree, built on first use.
    fn split_dom(&self) -> &SplitDom {
        self.split.get_or_init(|| SplitDom::new(self.ir))
    }

    /// The preorder span `(first, last)` of the subtree of block `a`'s normal completion in
    /// the dominator tree of the split graph ([`block_dominates_normally`]), `None` when `a`
    /// is unreachable. Block `a` dominates block `b` through its normal completion exactly
    /// when [`start_order`](Self::start_order) of `b` lies in the span, so a set of blocks
    /// answers "does one of them dominate `b`" by a search over their sorted spans.
    ///
    /// [`block_dominates_normally`]: Self::block_dominates_normally
    #[must_use]
    pub fn completion_span(&self, a: BlockId) -> Option<(u32, u32)> {
        self.split_dom().span(2 * a.index() + 1)
    }

    /// The preorder number of block `b`'s start in the dominator tree of the split graph
    /// (see [`completion_span`](Self::completion_span)), `None` when `b` is unreachable.
    #[must_use]
    pub fn start_order(&self, b: BlockId) -> Option<u32> {
        self.split_dom().span(2 * b.index()).map(|(first, _)| first)
    }

    /// The blocks on some path from block `a` to block `b` (both included when such a path
    /// exists), over normal and catch edges.
    #[must_use]
    pub fn between(&self, a: BlockId, b: BlockId) -> Vec<bool> {
        let n = self.ir.blocks.len();
        let mut fwd = vec![false; n];
        let mut work = vec![a];
        if let Some(f) = fwd.get_mut(a.index()) {
            *f = true;
        }
        while let Some(x) = work.pop() {
            for s in self.ir.block(x).map_or(&[][..], |bl| &bl.succs) {
                if let Some(f) = fwd.get_mut(s.block.index()) {
                    if !*f {
                        *f = true;
                        work.push(s.block);
                    }
                }
            }
        }
        let mut bwd = vec![false; n];
        let mut work = vec![b];
        if let Some(f) = bwd.get_mut(b.index()) {
            *f = true;
        }
        while let Some(x) = work.pop() {
            for p in self.ir.block(x).map_or(&[][..], |bl| &bl.preds) {
                if let Some(f) = bwd.get_mut(p.block.index()) {
                    if !*f {
                        *f = true;
                        work.push(p.block);
                    }
                }
            }
        }
        fwd.iter().zip(&bwd).map(|(x, y)| *x && *y).collect()
    }

    /// The blocks on some path from block `a` to block `b` that does not enter `a` again
    /// (both included when such a path exists), over normal and catch edges: the paths from
    /// an instruction of `a` to one of `b` that do not execute it again, when it dominates the
    /// latter ([`on_path_once`](Self::on_path_once)).
    #[must_use]
    pub fn between_once(&self, a: BlockId, b: BlockId) -> Vec<bool> {
        let n = self.ir.blocks.len();
        let mut fwd = vec![false; n];
        let mut work = vec![a];
        if let Some(f) = fwd.get_mut(a.index()) {
            *f = true;
        }
        while let Some(x) = work.pop() {
            for s in self.ir.block(x).map_or(&[][..], |bl| &bl.succs) {
                if let Some(f) = fwd.get_mut(s.block.index()) {
                    if !*f {
                        *f = true;
                        work.push(s.block);
                    }
                }
            }
        }
        // Backwards from `b`, never through `a`: a path that enters `a` again starts over.
        let mut bwd = vec![false; n];
        let mut work = vec![b];
        if let Some(f) = bwd.get_mut(b.index()) {
            *f = true;
        }
        while let Some(x) = work.pop() {
            if x == a {
                continue;
            }
            for p in self.ir.block(x).map_or(&[][..], |bl| &bl.preds) {
                if let Some(f) = bwd.get_mut(p.block.index()) {
                    if !*f {
                        *f = true;
                        work.push(p.block);
                    }
                }
            }
        }
        fwd.iter().zip(&bwd).map(|(x, y)| *x && *y).collect()
    }

    /// Whether instruction `x` can execute on a path from instruction `a` to instruction `p`
    /// that does not execute `a` again (`a` and `p` excluded), given `mid`, the result of
    /// [`between_once`](Self::between_once) of their blocks; `a` dominates `p`. Such a path
    /// never passes `p` before its end either, since `p` cannot run again without `a`.
    #[must_use]
    pub fn on_path_once(&self, mid: &[bool], a: InstId, p: InstId, x: InstId) -> bool {
        let (Some((ab, ai)), Some((pb, pi)), Some((xb, xi))) =
            (self.position(a), self.position(p), self.position(x))
        else {
            return false;
        };
        if !mid.get(xb.index()).copied().unwrap_or(false) || x == a || x == p {
            return false;
        }
        if xb == ab && xi < ai {
            return false;
        }
        if xb == pb && xi > pi {
            return false;
        }
        if ab == pb {
            return xb == ab && ai < xi && xi < pi;
        }
        true
    }

    /// Whether block `b` lies on a cycle (it is reachable from one of its successors).
    #[must_use]
    pub fn on_cycle(&self, b: BlockId) -> bool {
        self.sccs().cyclic.get(b.index()).copied().unwrap_or(false)
    }

    /// The strongly connected components, built on first use.
    fn sccs(&self) -> &Sccs {
        self.sccs.get_or_init(|| Sccs::new(self.ir))
    }

    /// Whether one of the blocks `targets` is reachable from block `a` by a path of at least
    /// one edge (normal or catch), and how many blocks the search looked at (the work, for the
    /// caller to charge).
    ///
    /// A target in `a`'s own component is reachable exactly when `a` lies on a cycle; one whose
    /// component comes before `a`'s in topological order is not reachable, with no search.
    /// Otherwise a depth-first search from `a`'s successors decides, over only the blocks whose
    /// component's rank lies between `a`'s and the latest target's: a path never goes back in
    /// topological order, so no other block is on one. A query whose targets precede `a` (the
    /// stores of an array before the call that reads it) therefore costs the number of
    /// targets, and one whose targets follow it the blocks in between.
    #[must_use]
    pub fn reaches_any(&self, a: BlockId, targets: &[BlockId]) -> (bool, u64) {
        let out = self.reaches_any_ranked(a, targets);
        // Debug builds check the ranked search against a search of every block.
        #[cfg(debug_assertions)]
        {
            let n = self.ir.blocks.len();
            let mut seen = vec![false; n];
            let mut stack: Vec<BlockId> = self
                .ir
                .block(a)
                .map(|b| b.succs.iter().map(|s| s.block).collect())
                .unwrap_or_default();
            while let Some(b) = stack.pop() {
                let Some(f) = seen.get_mut(b.index()) else {
                    continue;
                };
                if !*f {
                    *f = true;
                    if let Some(block) = self.ir.block(b) {
                        stack.extend(block.succs.iter().map(|s| s.block));
                    }
                }
            }
            let full = targets
                .iter()
                .any(|t| seen.get(t.index()).copied().unwrap_or(false));
            assert_eq!(out.0, full, "the ranked reachability search disagrees");
        }
        out
    }

    /// [`reaches_any`](Self::reaches_any) without the debug builds' check.
    fn reaches_any_ranked(&self, a: BlockId, targets: &[BlockId]) -> (bool, u64) {
        let sccs = self.sccs();
        let rank = |b: BlockId| sccs.comp.get(b.index()).copied();
        let mut work = targets.len() as u64 + 1;
        let Some(ra) = rank(a) else {
            return (false, work);
        };
        let mut limit: Option<u32> = None;
        let mut want = std::collections::BTreeSet::new();
        for &t in targets {
            let Some(rt) = rank(t) else { continue };
            if rt == ra {
                if self.on_cycle(a) {
                    return (true, work);
                }
                continue;
            }
            if rt > ra {
                want.insert(t);
                limit = Some(limit.map_or(rt, |l| l.max(rt)));
            }
        }
        let Some(limit) = limit else {
            return (false, work);
        };
        let n = self.ir.blocks.len();
        let mut seen: std::collections::BTreeSet<BlockId> = std::collections::BTreeSet::new();
        let mut stack: Vec<BlockId> = self
            .ir
            .block(a)
            .map(|b| b.succs.iter().map(|s| s.block).collect())
            .unwrap_or_default();
        while let Some(b) = stack.pop() {
            if b.index() >= n || rank(b).is_none_or(|r| r > limit) || !seen.insert(b) {
                continue;
            }
            work = work.saturating_add(1);
            if want.contains(&b) {
                return (true, work);
            }
            if let Some(block) = self.ir.block(b) {
                work = work.saturating_add(block.succs.len() as u64);
                stack.extend(block.succs.iter().map(|s| s.block));
            }
        }
        (false, work)
    }

    /// Whether blocks `a` and `b` lie in the same loops.
    #[must_use]
    pub fn same_loops(&self, a: BlockId, b: BlockId) -> bool {
        self.loops.innermost(a) == self.loops.innermost(b)
    }

    /// The depth of block `b` in the dominator tree (0 for the entry).
    #[must_use]
    pub fn depth(&self, b: BlockId) -> u32 {
        self.dom.depth(b).unwrap_or(u32::MAX)
    }

    /// Whether instruction `x` can execute on a path from instruction `a` to instruction
    /// `p` (`a` and `p` excluded), given `mid`, the result of [`between`](Self::between) of
    /// their blocks.
    #[must_use]
    pub fn on_path(&self, mid: &[bool], a: InstId, p: InstId, x: InstId) -> bool {
        let (Some((ab, ai)), Some((pb, pi)), Some((xb, xi))) =
            (self.position(a), self.position(p), self.position(x))
        else {
            return false;
        };
        if !mid.get(xb.index()).copied().unwrap_or(false) || x == a || x == p {
            return false;
        }
        if ab == pb && xb == ab && !self.on_cycle(ab) {
            return ai < xi && xi < pi;
        }
        if xb == ab && xi < ai && !self.on_cycle(ab) {
            return false;
        }
        if xb == pb && xi > pi && !self.on_cycle(pb) {
            return false;
        }
        true
    }
}

/// The strongly connected components of a method's blocks over normal and catch edges
/// (Kosaraju's two passes, iteratively).
#[derive(Debug)]
struct Sccs {
    /// Each block's component, numbered in topological order of the condensation: an edge
    /// never leads to a component of a lower number (the second pass finds a source component
    /// first).
    comp: Vec<u32>,
    /// Whether each block lies on a cycle: its component has more than one block, or the block
    /// has an edge to itself.
    cyclic: Vec<bool>,
}

impl Sccs {
    /// The components of `ir`.
    fn new(ir: &MethodIr) -> Self {
        let n = ir.blocks.len();
        let succs = |b: usize| ir.blocks.get(b).map_or(&[][..], |bl| &bl.succs[..]);
        let preds = |b: usize| ir.blocks.get(b).map_or(&[][..], |bl| &bl.preds[..]);
        // 1. The finishing order of a depth-first search over successors.
        let mut order = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        for root in 0..n {
            if seen.get(root).copied().unwrap_or(true) {
                continue;
            }
            if let Some(f) = seen.get_mut(root) {
                *f = true;
            }
            let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(&mut (b, ref mut next)) = stack.last_mut() {
                if let Some(s) = succs(b).get(*next) {
                    *next += 1;
                    let t = s.block.index();
                    if let Some(f) = seen.get_mut(t) {
                        if !*f {
                            *f = true;
                            stack.push((t, 0));
                        }
                    }
                } else {
                    order.push(b);
                    stack.pop();
                }
            }
        }
        // 2. Components over predecessors, in reverse finishing order: the first found is a
        // source of the condensation, and each later one is reached only from earlier ones.
        let mut comp = vec![u32::MAX; n];
        let mut sizes: Vec<usize> = Vec::new();
        for &root in order.iter().rev() {
            if comp.get(root).copied() != Some(u32::MAX) {
                continue;
            }
            let c = u32::try_from(sizes.len()).unwrap_or(u32::MAX);
            sizes.push(0);
            let mut work = vec![root];
            if let Some(x) = comp.get_mut(root) {
                *x = c;
            }
            while let Some(b) = work.pop() {
                if let Some(size) = sizes.last_mut() {
                    *size += 1;
                }
                for p in preds(b) {
                    let t = p.block.index();
                    if let Some(x) = comp.get_mut(t) {
                        if *x == u32::MAX {
                            *x = c;
                            work.push(t);
                        }
                    }
                }
            }
        }
        let cyclic = (0..n)
            .map(|b| {
                let c = comp.get(b).copied().unwrap_or(u32::MAX) as usize;
                sizes.get(c).copied().unwrap_or(0) > 1
                    || succs(b).iter().any(|s| s.block.index() == b)
            })
            .collect();
        Self { comp, cyclic }
    }
}

/// The dominator tree of the split graph of a method (see
/// [`Flow::block_dominates_normally`]): node `2i` is block `i`'s start, `2i + 1` its normal
/// completion. Built by the iterative algorithm of Cooper, Harvey and Kennedy over the
/// reverse postorder, and queried by the preorder interval of each node in the tree.
#[derive(Debug)]
struct SplitDom {
    /// Each node's preorder and postorder number in the dominator tree, and the greatest
    /// preorder number in its subtree; `u32::MAX` for an unreachable node.
    pre: Vec<u32>,
    post: Vec<u32>,
    last: Vec<u32>,
}

impl SplitDom {
    const NONE: usize = usize::MAX;

    fn new(ir: &MethodIr) -> Self {
        let n = 2 * ir.blocks.len();
        let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, block) in ir.blocks.iter().enumerate() {
            if let Some(v) = succs.get_mut(2 * i) {
                v.push(2 * i + 1);
            }
            for s in &block.succs {
                let from = if s.edge.is_catch() { 2 * i } else { 2 * i + 1 };
                if let Some(v) = succs.get_mut(from) {
                    v.push(2 * s.block.index());
                }
            }
        }
        let entry = 2 * ir.entry.index();
        // Postorder from the entry, iteratively.
        let mut po = vec![Self::NONE; n];
        let mut order: Vec<usize> = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        if let Some(f) = seen.get_mut(entry) {
            *f = true;
            let mut stack: Vec<(usize, usize)> = vec![(entry, 0)];
            while let Some(&mut (x, ref mut next)) = stack.last_mut() {
                if let Some(&t) = succs.get(x).and_then(|v| v.get(*next)) {
                    *next += 1;
                    if let Some(f) = seen.get_mut(t) {
                        if !*f {
                            *f = true;
                            stack.push((t, 0));
                        }
                    }
                } else {
                    if let Some(p) = po.get_mut(x) {
                        *p = order.len();
                    }
                    order.push(x);
                    stack.pop();
                }
            }
        }
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (x, v) in succs.iter().enumerate() {
            if seen.get(x).copied().unwrap_or(false) {
                for &t in v {
                    if let Some(p) = preds.get_mut(t) {
                        p.push(x);
                    }
                }
            }
        }
        // Immediate dominators, to a fixpoint.
        let mut idom = vec![Self::NONE; n];
        if let Some(d) = idom.get_mut(entry) {
            *d = entry;
        }
        let intersect = |idom: &[usize], mut a: usize, mut b: usize| -> usize {
            let num = |x: usize| po.get(x).copied().unwrap_or(0);
            while a != b {
                while num(a) < num(b) {
                    a = idom.get(a).copied().unwrap_or(entry);
                }
                while num(b) < num(a) {
                    b = idom.get(b).copied().unwrap_or(entry);
                }
            }
            a
        };
        let mut changed = true;
        while changed {
            changed = false;
            for &x in order.iter().rev() {
                if x == entry {
                    continue;
                }
                let mut new = Self::NONE;
                for &p in preds.get(x).map_or(&[][..], Vec::as_slice) {
                    if idom.get(p).copied().unwrap_or(Self::NONE) == Self::NONE {
                        continue;
                    }
                    new = if new == Self::NONE {
                        p
                    } else {
                        intersect(&idom, p, new)
                    };
                }
                if let Some(d) = idom.get_mut(x) {
                    if new != Self::NONE && *d != new {
                        *d = new;
                        changed = true;
                    }
                }
            }
        }
        // The tree's preorder intervals.
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &x in &order {
            let d = idom.get(x).copied().unwrap_or(Self::NONE);
            if x != entry && d != Self::NONE {
                if let Some(c) = children.get_mut(d) {
                    c.push(x);
                }
            }
        }
        let mut pre = vec![u32::MAX; n];
        let mut post = vec![u32::MAX; n];
        let mut last = vec![u32::MAX; n];
        let (mut clock_pre, mut clock_post) = (0u32, 0u32);
        if seen.get(entry).copied().unwrap_or(false) {
            let mut stack: Vec<(usize, usize)> = vec![(entry, 0)];
            if let Some(p) = pre.get_mut(entry) {
                *p = clock_pre;
            }
            clock_pre += 1;
            while let Some(&mut (x, ref mut next)) = stack.last_mut() {
                if let Some(&c) = children.get(x).and_then(|v| v.get(*next)) {
                    *next += 1;
                    if let Some(p) = pre.get_mut(c) {
                        *p = clock_pre;
                    }
                    clock_pre += 1;
                    stack.push((c, 0));
                } else {
                    if let Some(p) = post.get_mut(x) {
                        *p = clock_post;
                    }
                    if let Some(l) = last.get_mut(x) {
                        *l = clock_pre - 1;
                    }
                    clock_post += 1;
                    stack.pop();
                }
            }
        }
        Self { pre, post, last }
    }

    /// The preorder span of node `x`'s subtree; `None` when it is unreachable.
    fn span(&self, x: usize) -> Option<(u32, u32)> {
        let first = self.pre.get(x).copied().filter(|&p| p != u32::MAX)?;
        let last = self.last.get(x).copied().filter(|&l| l != u32::MAX)?;
        Some((first, last))
    }

    /// Whether node `a` dominates node `b`; `false` when either is unreachable.
    fn dominates(&self, a: usize, b: usize) -> bool {
        let get = |v: &[u32], x: usize| v.get(x).copied().unwrap_or(u32::MAX);
        let (pa, pb) = (get(&self.pre, a), get(&self.pre, b));
        if pa == u32::MAX || pb == u32::MAX {
            return false;
        }
        pa <= pb && get(&self.post, b) <= get(&self.post, a)
    }
}
