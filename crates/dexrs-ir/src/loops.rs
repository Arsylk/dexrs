//! Natural loops of a method, a side table over its control-flow graph.

use crate::block::EdgeKind;
use crate::dom::{DomTree, csr};
use crate::ids::{BlockId, LoopId};
use crate::method::MethodIr;
use crate::work;

/// An edge of the control-flow graph: `from`'s successor `to`, of kind `kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CfgEdge {
    /// The block the edge leaves.
    pub from: BlockId,
    /// The block the edge enters.
    pub to: BlockId,
    /// The kind of the edge.
    pub kind: EdgeKind,
}

/// The natural loops of a [`MethodIr`], over every edge including exception edges.
///
/// A back edge is an edge whose target dominates its source; the target is a loop
/// header. All back edges into one header make one loop, whose body is the header and
/// every block that reaches a back edge's source without passing through the header.
/// Natural loops are nested or disjoint, so they form a forest: a loop's parent is the
/// innermost other loop whose body holds its header. Loop ids follow the reverse
/// postorder of the headers, so a parent's id is below its children's.
///
/// An edge that goes back in reverse postorder to a block that does not dominate its
/// source closes a cycle with more than one entry. Such a cycle has no natural loop; its
/// edges are listed by [`irreducible_edges`](Self::irreducible_edges).
///
/// The table takes space linear in the blocks and edges, however deeply loops nest. The
/// blocks of all loops are laid out once in loop-forest order, each loop's own blocks
/// (those whose innermost loop it is) followed by the bodies of its children, so every
/// body is one interval of that layout and membership is two comparisons. Exits are not
/// stored per loop, since an edge leaves every loop between its source's innermost loop
/// and the innermost loop that holds its target: each edge that leaves its source's
/// innermost loop is stored once, and [`exits`](Self::exits) picks from the edges of a
/// body those whose target lies outside it. Only blocks reachable from the entry take
/// part, and nothing here recurses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loops {
    info: Vec<LoopData>,
    /// The blocks of every loop body in loop-forest order; loop `l`'s body is
    /// `order[body.0..body.1]`.
    order: Vec<BlockId>,
    /// Per block: its position in `order`, `NONE` for a block in no loop.
    pos: Vec<u32>,
    back_edges: Vec<CfgEdge>,
    /// Per position in `order`: where the edges that leave that block's innermost loop
    /// start in `leaving`.
    leaving_start: Vec<u32>,
    leaving: Vec<CfgEdge>,
    child_start: Vec<u32>,
    children: Vec<LoopId>,
    innermost: Vec<Option<LoopId>>,
    header_of: Vec<Option<LoopId>>,
    irreducible: Vec<CfgEdge>,
}

/// The marker for "in no loop" in [`Loops::pos`].
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoopData {
    header: BlockId,
    parent: Option<LoopId>,
    depth: u32,
    back_edges: (u32, u32),
    /// The body's interval of [`Loops::order`].
    body: (u32, u32),
}

/// The blocks of a loop body.
///
/// Iteration follows the loop forest: the blocks whose innermost loop is this one, in
/// reverse postorder and so the header first, then the body of each child loop in turn,
/// by loop id. [`contains`](Self::contains) is two comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockSet<'a> {
    blocks: &'a [BlockId],
    pos: &'a [u32],
    range: (u32, u32),
}

impl<'a> BlockSet<'a> {
    /// Whether `b` is in the set.
    #[must_use]
    pub fn contains(&self, b: BlockId) -> bool {
        self.pos
            .get(b.index())
            .is_some_and(|&p| self.range.0 <= p && p < self.range.1)
    }

    /// The number of blocks in the set.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.blocks.len()
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// The blocks, in the order the type documents.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = BlockId> + 'a {
        self.blocks.iter().copied()
    }

    /// The blocks as a slice, in the order the type documents.
    #[must_use]
    pub const fn as_slice(&self) -> &'a [BlockId] {
        self.blocks
    }
}

fn span<T>(items: &[T], (a, b): (u32, u32)) -> &[T] {
    items.get(a as usize..b as usize).unwrap_or(&[])
}

impl Loops {
    /// The loops of `ir`, whose dominator tree is `dom`.
    ///
    /// The loop forest is built innermost loop first with a union-find over blocks, as in
    /// Havlak's algorithm, so the predecessors of every block are walked once in all.
    /// Time and space are near-linear in the blocks and edges, however the loops nest.
    #[must_use]
    pub fn new(ir: &MethodIr, dom: &DomTree) -> Self {
        let n = ir.blocks.len();
        let succs_of = |b: BlockId| ir.block(b).map_or(&[][..], |blk| blk.succs.as_slice());

        // Back edges, grouped by header in reverse postorder of the headers, and the
        // retreating edges that are not back edges.
        let mut back: Vec<(usize, CfgEdge)> = Vec::new();
        let mut irreducible = Vec::new();
        for &u in dom.rpo() {
            let Some(nu) = dom.rpo_number(u) else {
                continue;
            };
            for s in succs_of(u) {
                let Some(nv) = dom.rpo_number(s.block) else {
                    continue;
                };
                if nv > nu {
                    continue;
                }
                let edge = CfgEdge {
                    from: u,
                    to: s.block,
                    kind: s.edge,
                };
                if dom.dominates(s.block, u) {
                    back.push((nv, edge));
                } else {
                    irreducible.push(edge);
                }
            }
        }
        back.sort_by_key(|&(nv, _)| nv);
        let back_edges: Vec<CfgEdge> = back.iter().map(|&(_, e)| e).collect();
        let mut loops: Vec<LoopData> = Vec::new();
        let mut first = 0;
        while let Some(e) = back_edges.get(first) {
            let header = e.to;
            let end = back_edges
                .iter()
                .skip(first)
                .position(|x| x.to != header)
                .map_or(back_edges.len(), |k| first + k);
            if LoopId::from_index(loops.len()).is_none() {
                break;
            }
            loops.push(LoopData {
                header,
                parent: None,
                depth: 1,
                back_edges: (first as u32, end as u32),
                body: (0, 0),
            });
            first = end;
        }

        // The forest, innermost header first: walk back from the latches, standing for each
        // block by the header of the outermost loop already found around it, and fold the
        // loop's blocks into its header when done.
        let mut rep: Vec<u32> = (0..n as u32).collect();
        let mut innermost: Vec<Option<LoopId>> = vec![None; n];
        let mut header_of: Vec<Option<LoopId>> = vec![None; n];
        let mut mark: Vec<u32> = vec![u32::MAX; n];
        let mut members: Vec<u32> = Vec::new();
        let mut stack: Vec<u32> = Vec::new();
        for l in (0..loops.len()).rev() {
            let Some(&data) = loops.get(l) else { continue };
            let id = LoopId(l as u32);
            let h = data.header.0;
            let tag = l as u32;
            put(&mut header_of, h, Some(id));
            put(&mut innermost, h, Some(id));
            put(&mut mark, h, tag);
            members.clear();
            stack.clear();
            stack.extend(span(&back_edges, data.back_edges).iter().map(|e| e.from.0));
            while let Some(x) = stack.pop() {
                work::tick(1);
                let y = find(&mut rep, x);
                if mark.get(y as usize).is_none_or(|&m| m == tag) {
                    continue;
                }
                put(&mut mark, y, tag);
                members.push(y);
                match header_of.get(y as usize).copied().flatten() {
                    Some(inner) => {
                        if let Some(d) = loops.get_mut(inner.index()) {
                            d.parent = Some(id);
                        }
                    }
                    None => put(&mut innermost, y, Some(id)),
                }
                stack.extend(dom.reachable_preds(BlockId(y)).iter().map(|p| p.0));
            }
            for &y in &members {
                put(&mut rep, y, h);
            }
        }

        // Depths, outer loops first.
        for l in 0..loops.len() {
            let parent_depth = loops
                .get(l)
                .and_then(|d| d.parent)
                .and_then(|p| loops.get(p.index()))
                .map_or(0, |p| p.depth);
            if let Some(d) = loops.get_mut(l) {
                d.depth = parent_depth.saturating_add(1);
            }
        }

        // The layout: each loop's interval holds its own blocks, then its children's
        // intervals in id order. Children have higher ids than their parents, so sizes add
        // up from the last loop, and intervals are handed out from the first.
        let mut own = vec![0u32; loops.len()];
        for l in innermost.iter().flatten() {
            if let Some(c) = own.get_mut(l.index()) {
                *c += 1;
            }
        }
        let mut size = own.clone();
        for l in (0..loops.len()).rev() {
            let s = size.get(l).copied().unwrap_or(0);
            if let Some(p) = loops.get(l).and_then(|d| d.parent) {
                if let Some(ps) = size.get_mut(p.index()) {
                    *ps += s;
                }
            }
        }
        let mut next = vec![0u32; loops.len()];
        let mut next_root = 0u32;
        for l in 0..loops.len() {
            let s = size.get(l).copied().unwrap_or(0);
            let parent = loops.get(l).and_then(|d| d.parent);
            let slot = match parent.and_then(|p| next.get_mut(p.index())) {
                Some(free) => free,
                None => &mut next_root,
            };
            let lo = *slot;
            *slot += s;
            if let Some(free) = next.get_mut(l) {
                *free = lo + own.get(l).copied().unwrap_or(0);
            }
            if let Some(d) = loops.get_mut(l) {
                d.body = (lo, lo + s);
            }
        }
        let placed: usize = own.iter().map(|&c| c as usize).sum();
        let mut order: Vec<BlockId> = vec![BlockId(NONE); placed];
        let mut pos: Vec<u32> = vec![NONE; n];
        let mut fill: Vec<u32> = loops.iter().map(|d| d.body.0).collect();
        for &b in dom.rpo() {
            let Some(l) = innermost.get(b.index()).copied().flatten() else {
                continue;
            };
            let Some(slot) = fill.get_mut(l.index()) else {
                continue;
            };
            if let Some(o) = order.get_mut(*slot as usize) {
                *o = b;
            }
            put(&mut pos, b.0, *slot);
            *slot += 1;
        }

        // The edges that leave their source's innermost loop, by the source's position.
        let mut leaving_start: Vec<u32> = Vec::with_capacity(order.len() + 1);
        let mut leaving: Vec<CfgEdge> = Vec::new();
        leaving_start.push(0);
        for &b in &order {
            let inner = innermost
                .get(b.index())
                .copied()
                .flatten()
                .and_then(|l| loops.get(l.index()));
            for s in succs_of(b) {
                // A successor that names no block leaves nothing. Every other successor of
                // a reachable block is reachable.
                let stays =
                    s.block.index() >= n || inner.is_some_and(|d| within(&pos, d.body, s.block));
                if !stays {
                    leaving.push(CfgEdge {
                        from: b,
                        to: s.block,
                        kind: s.edge,
                    });
                }
            }
            leaving_start.push(u32::try_from(leaving.len()).unwrap_or(u32::MAX));
        }

        let pairs: Vec<(usize, LoopId)> = loops
            .iter()
            .enumerate()
            .filter_map(|(l, d)| Some((d.parent?.index(), LoopId(l as u32))))
            .collect();
        let (child_start, children) = csr(loops.len(), &pairs);
        Self {
            info: loops,
            order,
            pos,
            back_edges,
            leaving_start,
            leaving,
            child_start,
            children,
            innermost,
            header_of,
            irreducible,
        }
    }

    fn data(&self, l: LoopId) -> Option<&LoopData> {
        self.info.get(l.index())
    }

    /// The number of loops.
    #[must_use]
    pub fn len(&self) -> usize {
        self.info.len()
    }

    /// Whether the method has no loop.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.info.is_empty()
    }

    /// Every loop id, outer loops before the loops they contain.
    pub fn ids(&self) -> impl ExactSizeIterator<Item = LoopId> + DoubleEndedIterator {
        (0..self.info.len()).map(|l| LoopId(l as u32))
    }

    /// The header of loop `l`.
    #[must_use]
    pub fn header(&self, l: LoopId) -> Option<BlockId> {
        self.data(l).map(|d| d.header)
    }

    /// The body of loop `l`, its header included; empty for an id that names no loop.
    #[must_use]
    pub fn body(&self, l: LoopId) -> BlockSet<'_> {
        let range = self.data(l).map_or((0, 0), |d| d.body);
        BlockSet {
            blocks: span(&self.order, range),
            pos: &self.pos,
            range,
        }
    }

    /// Whether block `b` is in the body of loop `l`.
    #[must_use]
    pub fn contains(&self, l: LoopId, b: BlockId) -> bool {
        self.data(l).is_some_and(|d| within(&self.pos, d.body, b))
    }

    /// The back edges into the header of loop `l`, in reverse postorder of their sources;
    /// a source with two edges to the header (an `if` with both targets there) appears
    /// twice.
    #[must_use]
    pub fn back_edges(&self, l: LoopId) -> &[CfgEdge] {
        self.data(l)
            .map_or(&[], |d| span(&self.back_edges, d.back_edges))
    }

    /// The edges that leave the body of loop `l`: by source block in the order of
    /// [`body`](Self::body), then in the source's successor order. Empty for an id that
    /// names no loop.
    ///
    /// They are picked when asked from the edges that leave their source's innermost
    /// loop, so a call takes time in the size of the body's edges, and nothing is stored
    /// per loop.
    pub fn exits(&self, l: LoopId) -> impl Iterator<Item = CfgEdge> + '_ {
        let range = self.data(l).map_or((0, 0), |d| d.body);
        let from = self
            .leaving_start
            .get(range.0 as usize)
            .copied()
            .unwrap_or(0);
        let to = self
            .leaving_start
            .get(range.1 as usize)
            .copied()
            .unwrap_or(from);
        span(&self.leaving, (from, to))
            .iter()
            .copied()
            .filter(move |e| !within(&self.pos, range, e.to))
    }

    /// The innermost loop that contains loop `l`'s header besides `l` itself.
    #[must_use]
    pub fn parent(&self, l: LoopId) -> Option<LoopId> {
        self.data(l)?.parent
    }

    /// The loops whose parent is `l`, in id order.
    #[must_use]
    pub fn children(&self, l: LoopId) -> &[LoopId] {
        let i = l.index();
        match (
            self.child_start.get(i),
            self.child_start.get(i.saturating_add(1)),
        ) {
            (Some(&a), Some(&b)) => self.children.get(a as usize..b as usize).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// The nesting depth of loop `l`: 1 for an outermost loop; 0 for an id that names no
    /// loop.
    #[must_use]
    pub fn depth(&self, l: LoopId) -> u32 {
        self.data(l).map_or(0, |d| d.depth)
    }

    /// The innermost loop whose body holds block `b`.
    #[must_use]
    pub fn innermost(&self, b: BlockId) -> Option<LoopId> {
        self.innermost.get(b.index()).copied().flatten()
    }

    /// The number of loops whose body holds block `b`.
    #[must_use]
    pub fn loop_depth(&self, b: BlockId) -> u32 {
        self.innermost(b).map_or(0, |l| self.depth(l))
    }

    /// The loop whose header is block `b`.
    #[must_use]
    pub fn loop_of_header(&self, b: BlockId) -> Option<LoopId> {
        self.header_of.get(b.index()).copied().flatten()
    }

    /// The edges that go back in reverse postorder to a block that does not dominate their
    /// source: one per extra entry into a cycle that is not a natural loop. Empty exactly
    /// when the graph is reducible.
    #[must_use]
    pub fn irreducible_edges(&self) -> &[CfgEdge] {
        &self.irreducible
    }

    /// Whether every cycle of the graph is a natural loop.
    #[must_use]
    pub fn is_reducible(&self) -> bool {
        self.irreducible.is_empty()
    }

    /// The bytes the table holds on the heap.
    #[cfg(test)]
    fn heap_bytes(&self) -> usize {
        use core::mem::size_of;
        self.info.capacity() * size_of::<LoopData>()
            + self.order.capacity() * size_of::<BlockId>()
            + self.pos.capacity() * size_of::<u32>()
            + (self.back_edges.capacity() + self.leaving.capacity() + self.irreducible.capacity())
                * size_of::<CfgEdge>()
            + (self.leaving_start.capacity() + self.child_start.capacity()) * size_of::<u32>()
            + self.children.capacity() * size_of::<LoopId>()
            + (self.innermost.capacity() + self.header_of.capacity()) * size_of::<Option<LoopId>>()
    }
}

/// Whether block `b` lies in the interval `range` of the layout `pos` describes.
fn within(pos: &[u32], range: (u32, u32), b: BlockId) -> bool {
    pos.get(b.index())
        .is_some_and(|&p| range.0 <= p && p < range.1)
}

/// Sets `table[i]` to `v`, if `i` is in range.
fn put<T>(table: &mut [T], i: u32, v: T) {
    if let Some(slot) = table.get_mut(i as usize) {
        *slot = v;
    }
}

/// The representative of `x` in the union-find `rep`, compressing the path to it.
fn find(rep: &mut [u32], x: u32) -> u32 {
    let mut root = x;
    while let Some(&next) = rep.get(root as usize) {
        if next == root {
            break;
        }
        root = next;
    }
    let mut cur = x;
    while cur != root {
        let Some(slot) = rep.get_mut(cur as usize) else {
            break;
        };
        let next = *slot;
        *slot = root;
        cur = next;
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::Terminator;
    use crate::builder::IrBuilder;
    use crate::meta::MethodMeta;
    use crate::op::{SwitchCase, SwitchTable};
    use crate::value::TypeHint;
    use dexrs_insn::CodeUnit;
    use dexrs_model::MethodId;

    #[test]
    fn block_sets_test_membership_by_interval() {
        let blocks = [BlockId(4), BlockId(2), BlockId(9)];
        let mut pos = vec![NONE; 12];
        for (k, b) in [(5u32, 4usize), (6, 2), (7, 9), (8, 11)] {
            pos[b] = k;
        }
        let set = BlockSet {
            blocks: &blocks,
            pos: &pos,
            range: (5, 8),
        };
        assert_eq!(set.iter().collect::<Vec<_>>(), blocks);
        assert!(set.contains(BlockId(2)) && set.contains(BlockId(9)));
        assert!(!set.contains(BlockId(11)), "a block after the interval");
        assert!(!set.contains(BlockId(0)), "a block in no loop");
        assert!(!set.contains(BlockId(1000)));
        assert_eq!((set.len(), set.as_slice()), (3, &blocks[..]));
    }

    #[test]
    fn union_find_compresses_paths() {
        let mut rep = vec![0, 0, 1, 2, 4];
        assert_eq!(find(&mut rep, 3), 0);
        assert_eq!(rep, [0, 0, 0, 0, 4]);
        assert_eq!(find(&mut rep, 4), 4);
        assert_eq!(
            find(&mut rep, 99),
            99,
            "an id past the table stands for itself"
        );
    }

    #[test]
    fn a_switch_latch_over_a_chain_takes_linear_space() {
        // B0 -> B1 -> ... -> B(n-1), a packed switch whose cases go back to B1..B(n-2) and
        // whose default returns: n - 2 nested loops, and the case edge to Bh leaves every
        // loop whose header lies below it, n * n / 2 exits in all.
        let n = 16_000u32;
        let meta = MethodMeta {
            units: 4 * n + 4,
            ..MethodMeta::default()
        };
        let mut b = IrBuilder::new(MethodId(0), meta);
        let blocks: Vec<BlockId> = (0..n).map(|i| b.new_block(CodeUnit(4 * i))).collect();
        let ret = b.new_block(CodeUnit(4 * n));
        let key = b.new_param(TypeHint::Int32);
        for (i, w) in blocks.windows(2).enumerate() {
            b.set_term(w[0], Terminator::Goto(w[1]), Some(CodeUnit(4 * i as u32)));
        }
        let cases = (1..n - 1)
            .map(|h| SwitchCase {
                key: h as i32,
                target: BlockId(h),
            })
            .collect();
        let table = b.add_switch_table(SwitchTable { cases });
        let latch = blocks[n as usize - 1];
        let switch = Terminator::Switch {
            key,
            table,
            default: ret,
        };
        b.set_term(latch, switch, Some(CodeUnit(4 * (n - 1))));
        b.set_term(ret, Terminator::Return(None), Some(CodeUnit(4 * n)));
        let ir = b.finish().unwrap();
        let dom = DomTree::new(&ir);
        work::take();
        let loops = Loops::new(&ir, &dom);
        let steps = work::take();
        assert_eq!(loops.len(), n as usize - 2);
        let edges: usize = ir.blocks.iter().map(|blk| blk.succs.len()).sum();
        let bound = 128 * (ir.blocks.len() + edges + loops.len());
        assert!(
            loops.heap_bytes() <= bound,
            "{} bytes for {n} blocks and {edges} edges",
            loops.heap_bytes()
        );
        assert!(
            steps <= 4 * (ir.blocks.len() + edges) as u64,
            "{steps} steps"
        );
        // Loop k has header B(k + 1); its exits are the cases to B1..Bk and the default.
        for k in [0u32, 1, 7, n / 2, n - 3] {
            let l = LoopId(k);
            let h = loops.header(l).unwrap();
            assert_eq!(h, BlockId(k + 1));
            assert_eq!(loops.body(l).len(), (n - 1 - k) as usize);
            assert_eq!(
                loops.body(l).iter().next(),
                Some(h),
                "the header comes first"
            );
            assert_eq!(loops.depth(l), k + 1);
            let exits: Vec<CfgEdge> = loops.exits(l).collect();
            assert_eq!(exits.len(), k as usize + 1);
            assert!(exits.iter().all(|e| e.from == latch));
            assert_eq!(
                exits.last().map(|e| (e.to, e.kind)),
                Some((ret, EdgeKind::SwitchDefault))
            );
            let targets: Vec<u32> = exits.iter().take(k as usize).map(|e| e.to.0).collect();
            assert_eq!(targets, (1..=k).collect::<Vec<_>>());
        }
        assert_eq!(loops.innermost(latch), Some(LoopId(n - 3)));
        assert_eq!(loops.loop_depth(latch), n - 2);
    }
}
