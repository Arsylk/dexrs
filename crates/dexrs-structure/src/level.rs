//! Steps 2 to 4 of `docs/STRUCTURE.md` §2 over one region of the region tree: loops,
//! acyclic regions and switches, driven by the dominator tree of the region's graph.
//!
//! The layout follows Ramsey's "Beyond Relooper" (ICFP 2022): a node's code is its own
//! statements, then its terminator; a successor it dominates that has one forward edge in
//! is placed at the branch, a successor with several (a merge node) is placed after the
//! node, behind a labeled block the branches break out of, in reverse postorder; a loop
//! header wraps its code in `while (true)`, back edges continue it, and the nodes that the
//! loop dominates but does not contain are placed after it. The successors of a `try` or
//! `synchronized` node are always placed after it, since their code cannot live inside
//! the statement. Short-circuit diamonds (`a && b`, `a || b`) are merged into compound
//! conditions first, and multiple-entry cycles are split by duplicating nodes (tail
//! duplication in the region tree only). Labels that turn out unnecessary are removed
//! afterwards ([`crate::items::simplify`]).

use std::collections::HashMap;

use dexrs_ir::{BlockId, EdgeKind, Op, Terminator, ValueId};

use crate::cx::{Cx, IrEdge, Special, op_effectful};
use crate::error::{Error, Result};
use crate::hier::{Hier, NodeId, NodeKind, Region};
use crate::items::{Cond, Item, Label, SCase, SClause};
use crate::wait::Waiting;

/// The jump that leaves a region through each of its exit edges.
pub(crate) type Exits = HashMap<IrEdge, Item>;

/// The deepest recursion of the layout (regions inside regions, inlined branches).
const MAX_RECURSION: usize = 180;

/// The layout recursion from which an `if` arm ending in a `break` or `continue` lets the
/// other arm follow the `if` (see `Level::emit_if`).
const HOIST_JUMPS_DEPTH: usize = 48;

/// The deepest nesting of item lists the layout builds: twice the statement nesting
/// `dexrs_ast` allows, since labeled blocks nothing names dissolve later. Bounding the
/// tree while it is built keeps every walk over it, and dropping it, within the stack.
pub(crate) const MAX_NEST: usize = 2 * dexrs_ast::MAX_DEPTH;

pub(crate) struct Shared<'h, 'c, 'a, 'p> {
    pub cx: &'c mut Cx<'a, 'p>,
    pub hier: &'h Hier,
    next_label: Label,
    depth: usize,
    /// The nesting of the item list being filled.
    nest: usize,
    /// The blocks whose `throw` is a `finally` handler's rethrow, with the label of the
    /// `finally` block it ends.
    rethrow_label: HashMap<BlockId, Label>,
}

/// Lays out the whole method.
pub(crate) fn layout(cx: &mut Cx<'_, '_>, hier: &Hier) -> Result<Vec<Item>> {
    let mut sh = Shared {
        cx,
        hier,
        next_label: 0,
        depth: 0,
        nest: 0,
        rethrow_label: HashMap::new(),
    };
    run_region(&mut sh, &hier.root, &Exits::new())
}

#[derive(Clone, Debug)]
enum LKind {
    Hier(NodeId),
    Cond {
        head: BlockId,
        cond: Cond,
        /// Edges the else arm represents besides its own.
        also: Vec<IrEdge>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tgt {
    Node(usize),
    Exit,
}

#[derive(Clone, Debug)]
struct LNode {
    kind: LKind,
    entry: BlockId,
    succs: Vec<(Tgt, IrEdge)>,
    /// Whether this node is a `try` or `synchronized` statement.
    compound: bool,
    dead: bool,
    /// The block's instructions are emitted elsewhere; only its terminator is laid out.
    skip: bool,
}

#[derive(Clone, Copy, Debug)]
enum Frame {
    Block(usize, Label),
    Loop(usize, Label),
}

const NONE: usize = usize::MAX;

struct Level<'s, 'h, 'c, 'a, 'p> {
    sh: &'s mut Shared<'h, 'c, 'a, 'p>,
    exits: &'s Exits,
    nodes: Vec<LNode>,
    rpo: Vec<usize>,
    num: Vec<usize>,
    idom: Vec<usize>,
    /// Dominator-tree preorder number and the last number of each node's subtree.
    pre: Vec<usize>,
    last: Vec<usize>,
    is_header: Vec<bool>,
    loop_of: Vec<usize>,
    loop_parent: Vec<usize>,
    merge: Vec<bool>,
    placed: Vec<Vec<usize>>,
    frames: Vec<Frame>,
    /// Per switch node: the case targets `(a, b)` where the case reaching `a` falls
    /// through into the case whose target is `b`.
    fall: HashMap<usize, Vec<(usize, usize)>>,
}

fn run_region(sh: &mut Shared<'_, '_, '_, '_>, r: &Region, exits: &Exits) -> Result<Vec<Item>> {
    run_region_from(sh, r, exits, false)
}

/// Lays out region `r`; with `skip_entry`, the entry block's instructions are already
/// emitted and only its terminator is laid out here.
fn run_region_from(
    sh: &mut Shared<'_, '_, '_, '_>,
    r: &Region,
    exits: &Exits,
    skip_entry: bool,
) -> Result<Vec<Item>> {
    sh.depth += 1;
    if sh.depth > MAX_RECURSION {
        return Err(Error::TooDeep);
    }
    let mut nodes = build_graph(sh, r)?;
    if let Some(n) = nodes.first_mut() {
        n.skip = skip_entry;
    }
    let mut lv = Level {
        sh,
        exits,
        nodes,
        rpo: Vec::new(),
        num: Vec::new(),
        idom: Vec::new(),
        pre: Vec::new(),
        last: Vec::new(),
        is_header: Vec::new(),
        loop_of: Vec::new(),
        loop_parent: Vec::new(),
        merge: Vec::new(),
        placed: Vec::new(),
        frames: Vec::new(),
        fall: HashMap::new(),
    };
    lv.merge_conditions()?;
    lv.analyse()?;
    let mut out = Vec::new();
    lv.do_tree(0, &mut out)?;
    lv.sh.depth -= 1;
    Ok(out)
}

fn build_graph(sh: &mut Shared<'_, '_, '_, '_>, r: &Region) -> Result<Vec<LNode>> {
    let mut order: Vec<NodeId> = vec![r.entry];
    order.extend(r.nodes.iter().copied().filter(|&n| n != r.entry));
    let mut index: HashMap<BlockId, usize> = HashMap::new();
    for (i, &n) in order.iter().enumerate() {
        index.insert(sh.hier.node(n)?.entry, i);
    }
    let mut out = Vec::with_capacity(order.len());
    for &n in &order {
        sh.cx.charge(1)?;
        let node = sh.hier.node(n)?;
        let mut succs = Vec::with_capacity(node.succs.len());
        for &e in &node.succs {
            let t = sh.cx.edge_target(e)?;
            let tgt = index.get(&t).map_or(Tgt::Exit, |&j| Tgt::Node(j));
            succs.push((tgt, e));
        }
        out.push(LNode {
            kind: LKind::Hier(n),
            entry: node.entry,
            succs,
            compound: !matches!(node.kind, NodeKind::Block(_)),
            dead: false,
            skip: false,
        });
    }
    Ok(out)
}

impl Level<'_, '_, '_, '_, '_> {
    fn label(&mut self) -> Label {
        let l = self.sh.next_label;
        self.sh.next_label += 1;
        l
    }

    fn block_of(&self, x: usize) -> Option<BlockId> {
        let n = self.nodes.get(x)?;
        match n.kind {
            LKind::Hier(h) => match self.sh.hier.nodes.get(h)?.kind {
                NodeKind::Block(b) => Some(b),
                _ => None,
            },
            LKind::Cond { .. } => None,
        }
    }

    // ---- short-circuit conditions ----

    /// Whether node `x` is a raw block ending in an `If`, or a compound condition.
    fn cond_of(&self, x: usize) -> Option<(Cond, BlockId)> {
        let n = self.nodes.get(x)?;
        if n.dead || n.skip || n.succs.len() != 2 {
            return None;
        }
        match &n.kind {
            LKind::Cond { head, cond, .. } => Some((cond.clone(), *head)),
            LKind::Hier(_) => {
                let b = self.block_of(x)?;
                let blk = self.sh.cx.ir.block(b)?;
                matches!(blk.term, Terminator::If { .. }).then_some((
                    Cond::Term {
                        block: b,
                        negate: false,
                        absorbed: false,
                    },
                    b,
                ))
            }
        }
    }

    /// The predecessors of every node, one entry per edge.
    fn all_preds(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if n.dead {
                continue;
            }
            for (t, _) in &n.succs {
                if let Tgt::Node(j) = t {
                    if let Some(p) = out.get_mut(*j) {
                        p.push(i);
                    }
                }
            }
        }
        out
    }

    /// Whether edges `a` and `b` carry the same copies, leaving out those that assign a
    /// variable its own value.
    fn same_copies(&mut self, a: IrEdge, b: IrEdge) -> Result<bool> {
        let cx = &*self.sh.cx;
        let real = |e: IrEdge| -> Result<Vec<(dexrs_ir::ValueId, dexrs_ir::ValueId)>> {
            Ok(cx
                .edge_copies(e)?
                .into_iter()
                .filter(|c| !cx.vars.same(c.src, c.dst))
                .map(|c| (c.dst, c.src))
                .collect())
        };
        let ca = real(a)?;
        let cb = real(b)?;
        self.sh.cx.charge(ca.len() as u64 + cb.len() as u64 + 1)?;
        Ok(ca == cb)
    }

    /// Merges `b: if (p) c else s; c: if (q) y else s` into `if (p && q) y else s` (with
    /// the negations the edges need) while `c` holds nothing but its condition.
    fn merge_conditions(&mut self) -> Result<()> {
        let mut changed = true;
        let mut rounds = 0;
        while changed {
            changed = false;
            rounds += 1;
            if rounds > 64 {
                break;
            }
            self.sh.cx.charge(self.nodes.len() as u64)?;
            let mut preds = self.all_preds();
            for b in 0..self.nodes.len() {
                self.sh.cx.charge(1)?;
                let Some((bcond, bhead)) = self.cond_of(b) else {
                    continue;
                };
                for c_pos in 0..2usize {
                    let Some(&(Tgt::Node(c), c_edge)) =
                        self.nodes.get(b).and_then(|n| n.succs.get(c_pos))
                    else {
                        continue;
                    };
                    let Some(&(s_tgt, s_edge)) =
                        self.nodes.get(b).and_then(|n| n.succs.get(1 - c_pos))
                    else {
                        continue;
                    };
                    if c == b || c == 0 {
                        continue;
                    }
                    let Some((ccond, chead)) = self.cond_of(c) else {
                        continue;
                    };
                    if preds.get(c).map(Vec::as_slice) != Some(&[b][..])
                        || self
                            .sh
                            .cx
                            .has_phis(self.nodes.get(c).map_or(chead, |n| n.entry))
                    {
                        continue;
                    }
                    if !self.condition_only(chead)? {
                        continue;
                    }
                    let csuccs = self
                        .nodes
                        .get(c)
                        .map(|n| n.succs.clone())
                        .unwrap_or_default();
                    let Some(shared) = csuccs.iter().position(|(t, _)| *t == s_tgt) else {
                        continue;
                    };
                    if s_tgt == Tgt::Exit {
                        // Exits are shared only when they leave by the same edge target.
                        let (_, ce) = csuccs.get(shared).copied().unwrap_or((Tgt::Exit, s_edge));
                        if self.sh.cx.edge_target(ce)? != self.sh.cx.edge_target(s_edge)? {
                            continue;
                        }
                    }
                    let Some(&(y_tgt, y_edge)) = csuccs.get(1 - shared) else {
                        continue;
                    };
                    let Some(&(_, cs_edge)) = csuccs.get(shared) else {
                        continue;
                    };
                    if !self.same_copies(s_edge, cs_edge)? {
                        continue;
                    }
                    // b goes to c on `c_pos == 0` (its condition true); c goes to y on
                    // `shared == 1` (its condition true).
                    let left = if c_pos == 0 {
                        bcond.clone()
                    } else {
                        bcond.clone().not()
                    };
                    let ccond = absorb(ccond);
                    let right = if shared == 1 { ccond } else { ccond.not() };
                    let cond = Cond::And(Box::new(left), Box::new(right));
                    let mut also = match self.nodes.get(b).map(|n| &n.kind) {
                        Some(LKind::Cond { also, .. }) => also.clone(),
                        _ => Vec::new(),
                    };
                    if let Some(LKind::Cond { also: ca, .. }) = self.nodes.get(c).map(|n| &n.kind) {
                        also.extend(ca.iter().copied());
                    }
                    also.push(cs_edge);
                    also.push(c_edge);
                    if let Some(n) = self.nodes.get_mut(b) {
                        n.kind = LKind::Cond {
                            head: bhead,
                            cond,
                            also,
                        };
                        n.succs = vec![(y_tgt, y_edge), (s_tgt, s_edge)];
                    }
                    if let Some(n) = self.nodes.get_mut(c) {
                        n.dead = true;
                        n.succs.clear();
                    }
                    // c's edges are gone; b now goes to y where c did.
                    for (t, _) in &csuccs {
                        if let Tgt::Node(t) = t {
                            if let Some(p) = preds.get_mut(*t) {
                                if let Some(k) = p.iter().position(|&x| x == c) {
                                    p.remove(k);
                                }
                            }
                        }
                    }
                    if let Tgt::Node(y) = y_tgt {
                        if let Some(p) = preds.get_mut(y) {
                            p.push(b);
                        }
                    }
                    changed = true;
                    break;
                }
            }
        }
        Ok(())
    }

    /// Whether block `b` holds nothing that must stay a statement: its instructions all
    /// fold into the operands of its `If` under the effect-order rule.
    fn condition_only(&mut self, b: BlockId) -> Result<bool> {
        let cx = &*self.sh.cx;
        let blk = cx.block(b)?;
        if cx.has_exception_copies(b) {
            return Ok(false);
        }
        let Terminator::If { lhs, rhs, .. } = blk.term else {
            return Ok(false);
        };
        let tier2 = cx.tier != dexrs_ast::Tier::Expression;
        if cx.vars.copy_at.contains_key(&b) {
            return Ok(false);
        }
        let mut pending: Waiting<()> = Waiting::default();
        let mut work = 0u64;
        for (i, inst) in cx.ir.insts_of(b) {
            work += 1;
            if cx.removed(i) || cx.special(i) != Special::None {
                return Ok(false);
            }
            match inst.op {
                Op::Const { dst, .. } if cx.vars.is_const_var(dst) => return Ok(false),
                Op::Phi { .. } | Op::Const { .. } => continue,
                Op::Exception { .. } => return Ok(false),
                _ => {}
            }
            if tier2 {
                return Ok(false);
            }
            let Some(dst) = inst.op.dst() else {
                return Ok(false);
            };
            let ops: Vec<ValueId> = cx.ir.uses_of(inst).collect();
            work += ops.len() as u64;
            let plan = pending.plan(&ops, op_effectful(cx.ir, &inst.op));
            if plan
                .flush_below
                .is_some_and(|bound| !pending.effectful_below(bound).is_empty())
            {
                return Ok(false);
            }
            if plan.operands.iter().any(|k| !plan.consume.contains(k)) {
                return Ok(false);
            }
            let mut any_eff = false;
            for &k in &plan.consume {
                any_eff |= pending.take(k).is_some_and(|e| e.effectful);
            }
            let info = cx.val(dst);
            if info.uses != 1
                || info.must_var
                || cx.vars.of_value(dst).is_some()
                || !cx.used_only_in(dst, b)
            {
                return Ok(false);
            }
            pending.push(dst, op_effectful(cx.ir, &inst.op) || any_eff, ());
        }
        self.sh.cx.charge(work)?;
        let ops: Vec<ValueId> = std::iter::once(lhs).chain(rhs).collect();
        let plan = pending.plan(&ops, false);
        let flushes = plan
            .flush_below
            .is_some_and(|bound| !pending.effectful_below(bound).is_empty());
        Ok(!flushes && plan.consume.len() == pending.all().len())
    }

    // ---- analyses ----

    fn analyse(&mut self) -> Result<()> {
        let original = self.nodes.iter().filter(|n| !n.dead).count();
        let mut rounds = 0usize;
        loop {
            self.order()?;
            self.dominators()?;
            self.number_dom_tree()?;
            let Some((iu, iv)) = self.irreducible_edge() else {
                break;
            };
            rounds += 1;
            let live = self.nodes.iter().filter(|n| !n.dead).count();
            let block = self.nodes.get(iv).map_or(self.sh.cx.ir.entry, |n| n.entry);
            let limit = original.saturating_mul(4).saturating_add(64);
            if rounds > 32
                || live > limit
                || (!self.split_sccs(limit, None)? && !self.split_sccs(limit, Some((iu, iv)))?)
            {
                return Err(Error::Irreducible { block });
            }
        }
        self.loops()?;
        self.merges()?;
        self.placement()?;
        self.fallthrough()?;
        Ok(())
    }

    /// Whether edge `(u, v)` is a reducible back-edge to a header that encloses the
    /// irreducible edge `outer_of`: ignoring only those edges breaks enclosing outer loops
    /// open so an inner irreducible SCC becomes visible without detaching any inner loop.
    fn skip_outer_back(&self, u: usize, v: usize, outer_of: Option<(usize, usize)>) -> bool {
        outer_of.is_some_and(|(iu, iv)| {
            self.is_back(u, v) && self.dominates(v, iu) && self.dominates(v, iv)
        })
    }

    /// The strongly connected components of the reachable nodes (Tarjan's algorithm,
    /// without recursion), as lists of nodes, optionally skipping back-edges to headers
    /// enclosing `outer_of`.
    fn sccs(&mut self, outer_of: Option<(usize, usize)>) -> Result<Vec<Vec<usize>>> {
        let n = self.nodes.len();
        let mut index = vec![NONE; n];
        let mut low = vec![0usize; n];
        let mut on = vec![false; n];
        let mut stack: Vec<usize> = Vec::new();
        let mut out = Vec::new();
        let mut next = 0usize;
        for &root in &self.rpo.clone() {
            if index.get(root) != Some(&NONE) {
                continue;
            }
            let mut work: Vec<(usize, usize)> = vec![(root, 0)];
            while let Some(&mut (x, ref mut i)) = work.last_mut() {
                if *i == 0 {
                    if let (Some(ix), Some(lx)) = (index.get_mut(x), low.get_mut(x)) {
                        *ix = next;
                        *lx = next;
                    }
                    next += 1;
                    stack.push(x);
                    if let Some(o) = on.get_mut(x) {
                        *o = true;
                    }
                }
                let mut succ = None;
                while let Some(s) = self.next_succ(x, i) {
                    self.sh.cx.charge(1)?;
                    if !self.skip_outer_back(x, s, outer_of) {
                        succ = Some(s);
                        break;
                    }
                }
                if let Some(s) = succ {
                    if index.get(s) == Some(&NONE) {
                        work.push((s, 0));
                    } else if on.get(s) == Some(&true) {
                        let is = index.get(s).copied().unwrap_or(0);
                        if let Some(lx) = low.get_mut(x) {
                            *lx = (*lx).min(is);
                        }
                    }
                } else {
                    work.pop();
                    let lx = low.get(x).copied().unwrap_or(0);
                    if let Some(&(p, _)) = work.last() {
                        if let Some(lp) = low.get_mut(p) {
                            *lp = (*lp).min(lx);
                        }
                    }
                    if index.get(x) == Some(&lx) {
                        let mut comp = Vec::new();
                        while let Some(y) = stack.pop() {
                            if let Some(o) = on.get_mut(y) {
                                *o = false;
                            }
                            comp.push(y);
                            if y == x {
                                break;
                            }
                        }
                        out.push(comp);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Nodes of component `ci` (other than `header`) reachable inside `ci` from `entries`
    /// other than `header` without passing through `header`.
    fn peel_set(
        &mut self,
        comp_of: &[usize],
        ci: usize,
        entries: &[usize],
        header: usize,
    ) -> Result<Vec<usize>> {
        let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut peel: Vec<usize> = Vec::new();
        for &e in entries {
            if e != header && seen.insert(e) {
                stack.push(e);
                peel.push(e);
            }
        }
        while let Some(x) = stack.pop() {
            let succs: Vec<usize> = self.succ_nodes(x).collect();
            self.sh.cx.charge(succs.len() as u64 + 1)?;
            for v in succs {
                if v != header && comp_of.get(v).copied().unwrap_or(NONE) == ci && seen.insert(v) {
                    stack.push(v);
                    peel.push(v);
                }
            }
        }
        Ok(peel)
    }

    /// Splits every strongly connected component with several entries via controlled node
    /// splitting: pick one entry `h` (forcing `0` when the region entry is in the SCC, else
    /// minimizing the peel set), make one copy of the subgraph of the SCC reachable from the
    /// remaining entries without passing through `h`, redirect outside edges of those entries
    /// to the copy, and let edges to `h` from the copy return to original `h`. Thus original
    /// `S` has unique entry `h` and growth is strictly `< |S|` per SCC (instead of
    /// `(|E| - 1) * |S|`). Returns whether anything changed; fails when the copy would take
    /// the live nodes past `limit`.
    fn split_sccs(&mut self, limit: usize, outer_of: Option<(usize, usize)>) -> Result<bool> {
        let comps = self.sccs(outer_of)?;
        let n = self.nodes.len();
        // The component of each node of a multi-node component.
        let mut comp_of = vec![NONE; n];
        for (ci, comp) in comps.iter().enumerate() {
            if comp.len() < 2 {
                continue;
            }
            for &x in comp {
                if let Some(c) = comp_of.get_mut(x) {
                    *c = ci;
                }
            }
        }
        let comp = |x: usize, comp_of: &[usize]| comp_of.get(x).copied().unwrap_or(NONE);
        // The outside edges into each node of a multi-node component: (node, successor).
        let mut into: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
        let mut edges = 0u64;
        for (u, node) in self.nodes.iter().enumerate() {
            if node.dead || self.num(u) == NONE {
                continue;
            }
            edges += node.succs.len() as u64 + 1;
            for (k, (t, _)) in node.succs.iter().enumerate() {
                if let Tgt::Node(v) = *t {
                    if self.skip_outer_back(u, v, outer_of) {
                        continue;
                    }
                    let cv = comp(v, &comp_of);
                    if cv != NONE && cv != comp(u, &comp_of) {
                        into.entry(v).or_default().push((u, k));
                    }
                }
            }
        }
        self.sh.cx.charge(edges)?;
        let mut live = self.nodes.iter().filter(|x| !x.dead).count();
        let mut changed = false;
        let mut peel_pos = vec![NONE; n];
        for (ci, members) in comps.iter().enumerate() {
            if members.len() < 2 {
                continue;
            }
            let mut entries: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&v| v == 0 || into.contains_key(&v))
                .collect();
            if entries.len() < 2 {
                continue;
            }
            entries.sort_by_key(|&e| self.num(e));
            // Region entry 0 has no outside edge to redirect, so it must stay as the header.
            // Otherwise prefer the earliest-RPO entry (naturally the loop header on coroutine
            // state machines); only probe up to 3 other candidates if the first peel would
            // exceed `limit`.
            let first = entries.first().copied().unwrap_or(0);
            let mut header = first;
            let mut peel = self.peel_set(&comp_of, ci, &entries, first)?;
            if first != 0 && live.saturating_add(peel.len()) > limit {
                for &cand in entries.iter().skip(1).take(3) {
                    let p = self.peel_set(&comp_of, ci, &entries, cand)?;
                    if p.len() < peel.len() {
                        header = cand;
                        peel = p;
                        if live.saturating_add(peel.len()) <= limit {
                            break;
                        }
                    }
                }
            }
            if peel.is_empty() {
                continue;
            }
            if live.saturating_add(peel.len()) > limit {
                let block = entries
                    .first()
                    .and_then(|&e| self.nodes.get(e))
                    .map_or(self.sh.cx.ir.entry, |x| x.entry);
                return Err(Error::Irreducible { block });
            }
            for (k, &x) in peel.iter().enumerate() {
                if let Some(slot) = peel_pos.get_mut(x) {
                    *slot = k;
                }
            }
            let base = self.nodes.len();
            for &x in &peel {
                let copy = self.nodes.get(x).cloned();
                let Some(mut c) = copy else { continue };
                self.sh.cx.charge(c.succs.len() as u64 + 1)?;
                let new = base + peel_pos.get(x).copied().unwrap_or(0);
                for (k, (t, _)) in c.succs.iter_mut().enumerate() {
                    let Tgt::Node(v) = *t else { continue };
                    let pv = peel_pos.get(v).copied().unwrap_or(NONE);
                    if pv == NONE {
                        let cv = comp(v, &comp_of);
                        if cv != NONE && cv != ci && !self.skip_outer_back(x, v, outer_of) {
                            // The copy also enters another component: it is retargeted
                            // with the original's edges when that component is split.
                            into.entry(v).or_default().push((new, k));
                        }
                    } else {
                        *t = Tgt::Node(base + pv);
                    }
                }
                self.nodes.push(c);
            }
            // Outside edges into every secondary entry now enter the copy.
            for &e in &entries {
                if e == header {
                    continue;
                }
                let Some(pe) = peel_pos.get(e).copied().filter(|&p| p != NONE) else {
                    continue;
                };
                let e_copy = base + pe;
                for &(u, k) in into.get(&e).map_or(&[][..], Vec::as_slice) {
                    if let Some(slot) = self.nodes.get_mut(u).and_then(|x| x.succs.get_mut(k)) {
                        slot.0 = Tgt::Node(e_copy);
                    }
                }
                self.sh.cx.charge(into.get(&e).map_or(0, Vec::len) as u64)?;
            }
            for &x in &peel {
                if let Some(slot) = peel_pos.get_mut(x) {
                    *slot = NONE;
                }
            }
            live += peel.len();
            changed = true;
        }
        Ok(changed)
    }

    /// The next successor node of `x` at or after position `*i` of its successor list,
    /// skipping exits; `*i` moves past it. A depth-first walk keeps one such cursor per
    /// node, so it visits each edge once.
    fn next_succ(&self, x: usize, i: &mut usize) -> Option<usize> {
        let succs = self.nodes.get(x).map_or(&[][..], |n| n.succs.as_slice());
        while let Some(&(t, _)) = succs.get(*i) {
            *i += 1;
            if let Tgt::Node(j) = t {
                return Some(j);
            }
        }
        None
    }

    fn succ_nodes(&self, x: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes
            .get(x)
            .map_or(&[][..], |n| n.succs.as_slice())
            .iter()
            .filter_map(|(t, _)| match t {
                Tgt::Node(j) => Some(*j),
                Tgt::Exit => None,
            })
    }

    /// Reverse postorder from the entry, over live nodes.
    fn order(&mut self) -> Result<()> {
        let n = self.nodes.len();
        let mut visited = vec![false; n];
        let mut post = Vec::with_capacity(n);
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        if let Some(v) = visited.get_mut(0) {
            *v = true;
        }
        while let Some(&mut (x, ref mut i)) = stack.last_mut() {
            let next = self.next_succ(x, i);
            if let Some(s) = next {
                self.sh.cx.charge(1)?;
                if visited.get(s) == Some(&false) {
                    if let Some(v) = visited.get_mut(s) {
                        *v = true;
                    }
                    stack.push((s, 0));
                }
            } else {
                post.push(x);
                stack.pop();
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if !node.dead && visited.get(i) != Some(&true) {
                return Err(Error::Malformed {
                    what: "a node of a region is unreachable from its entry",
                    block: Some(node.entry),
                });
            }
        }
        post.reverse();
        self.num = vec![NONE; n];
        for (i, &x) in post.iter().enumerate() {
            if let Some(s) = self.num.get_mut(x) {
                *s = i;
            }
        }
        self.rpo = post;
        Ok(())
    }

    fn num(&self, x: usize) -> usize {
        self.num.get(x).copied().unwrap_or(NONE)
    }

    fn idom_of(&self, x: usize) -> usize {
        self.idom.get(x).copied().unwrap_or(NONE)
    }

    /// Cooper, Harvey and Kennedy's iterative dominators over the region graph.
    fn dominators(&mut self) -> Result<()> {
        let n = self.nodes.len();
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, node) in self.nodes.iter().enumerate() {
            if node.dead {
                continue;
            }
            for (t, _) in &node.succs {
                if let Tgt::Node(j) = t {
                    if let Some(p) = preds.get_mut(*j) {
                        p.push(i);
                    }
                }
            }
        }
        self.idom = vec![NONE; n];
        if let Some(e) = self.idom.get_mut(0) {
            *e = 0;
        }
        let mut changed = true;
        let mut rounds = 0;
        while changed {
            changed = false;
            rounds += 1;
            if rounds > n + 2 {
                return Err(Error::Malformed {
                    what: "dominators did not converge",
                    block: None,
                });
            }
            for k in 1..self.rpo.len() {
                let Some(&x) = self.rpo.get(k) else { continue };
                let mut new = NONE;
                for &p in preds.get(x).map_or(&[][..], Vec::as_slice) {
                    self.sh.cx.charge(1)?;
                    if self.idom_of(p) == NONE {
                        continue;
                    }
                    new = if new == NONE {
                        p
                    } else {
                        self.intersect(p, new)?
                    };
                }
                if new != NONE && self.idom_of(x) != new {
                    if let Some(s) = self.idom.get_mut(x) {
                        *s = new;
                    }
                    changed = true;
                }
            }
        }
        Ok(())
    }

    fn intersect(&mut self, mut a: usize, mut b: usize) -> Result<usize> {
        let mut steps = 0usize;
        while a != b {
            steps += 1;
            if steps > 4 * self.nodes.len() + 8 {
                return Err(Error::Malformed {
                    what: "the dominator walk did not meet",
                    block: None,
                });
            }
            while self.num(a) > self.num(b) {
                a = self.idom_of(a);
                if a == NONE {
                    return Ok(0);
                }
            }
            while self.num(b) > self.num(a) {
                b = self.idom_of(b);
                if b == NONE {
                    return Ok(0);
                }
            }
        }
        self.sh.cx.charge(steps as u64 + 1)?;
        Ok(a)
    }

    /// Whether `a` dominates `b`: two comparisons of dominator-tree preorder numbers.
    fn dominates(&self, a: usize, b: usize) -> bool {
        match (self.pre.get(a), self.pre.get(b), self.last.get(a)) {
            (Some(&pa), Some(&pb), Some(&la)) => pa != NONE && pb != NONE && pa <= pb && pb <= la,
            _ => false,
        }
    }

    /// Numbers the dominator tree in preorder: a node's subtree is `pre..=last`.
    fn number_dom_tree(&mut self) -> Result<()> {
        let n = self.nodes.len();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &x in &self.rpo {
            let d = self.idom_of(x);
            if x != 0 && d != NONE {
                if let Some(c) = children.get_mut(d) {
                    c.push(x);
                }
            }
        }
        self.pre = vec![NONE; n];
        self.last = vec![NONE; n];
        let mut counter = 0usize;
        let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
        while let Some(&mut (x, ref mut i)) = stack.last_mut() {
            if *i == 0 {
                if let Some(p) = self.pre.get_mut(x) {
                    *p = counter;
                }
                counter += 1;
            }
            let child = children.get(x).and_then(|c| c.get(*i)).copied();
            *i += 1;
            self.sh.cx.charge(1)?;
            if let Some(c) = child {
                stack.push((c, 0));
            } else {
                if let Some(l) = self.last.get_mut(x) {
                    *l = counter - 1;
                }
                stack.pop();
            }
        }
        Ok(())
    }

    fn is_back(&self, u: usize, v: usize) -> bool {
        self.num(v) <= self.num(u) && self.dominates(v, u)
    }

    fn irreducible_edge(&self) -> Option<(usize, usize)> {
        for &u in &self.rpo {
            for v in self.succ_nodes(u) {
                if self.num(v) <= self.num(u) && !self.dominates(v, u) {
                    return Some((u, v));
                }
            }
        }
        None
    }

    /// The natural loops: headers, the innermost loop of each node, loop nesting.
    fn loops(&mut self) -> Result<()> {
        let n = self.nodes.len();
        self.is_header = vec![false; n];
        self.loop_of = vec![NONE; n];
        self.loop_parent = vec![NONE; n];
        let mut latches: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &u in &self.rpo {
            for v in self.succ_nodes(u).collect::<Vec<_>>() {
                if self.is_back(u, v) {
                    if let Some(h) = self.is_header.get_mut(v) {
                        *h = true;
                    }
                    if let Some(l) = latches.get_mut(v) {
                        l.push(u);
                    }
                }
            }
        }
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &x in &self.rpo {
            for s in self.succ_nodes(x) {
                if let Some(p) = preds.get_mut(s) {
                    p.push(x);
                }
            }
        }
        // Innermost headers first: a header nested in another has a higher number.
        let mut headers: Vec<usize> = self
            .rpo
            .iter()
            .copied()
            .filter(|&h| self.is_header.get(h) == Some(&true))
            .collect();
        headers.reverse();
        for h in headers {
            if let Some(s) = self.loop_of.get_mut(h) {
                if *s == NONE {
                    *s = h;
                }
            }
            let mut stack: Vec<usize> = latches.get(h).cloned().unwrap_or_default();
            while let Some(x) = stack.pop() {
                self.sh.cx.charge(1)?;
                if x == h {
                    continue;
                }
                let inner = self.loop_of.get(x).copied().unwrap_or(NONE);
                if inner == NONE {
                    if let Some(s) = self.loop_of.get_mut(x) {
                        *s = h;
                    }
                    stack.extend(preds.get(x).map_or(&[][..], Vec::as_slice).iter().copied());
                } else {
                    // Climb to the outermost loop found so far around x.
                    let mut top = inner;
                    let mut steps = 0;
                    while self.loop_parent.get(top).copied().unwrap_or(NONE) != NONE {
                        top = self.loop_parent.get(top).copied().unwrap_or(NONE);
                        steps += 1;
                        if steps > n {
                            break;
                        }
                    }
                    if top != h {
                        if let Some(p) = self.loop_parent.get_mut(top) {
                            *p = h;
                        }
                        stack.extend(
                            preds
                                .get(top)
                                .map_or(&[][..], Vec::as_slice)
                                .iter()
                                .copied(),
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether node `y` lies in the loop headed by `h`.
    fn in_loop(&self, y: usize, h: usize) -> bool {
        let mut l = self.loop_of.get(y).copied().unwrap_or(NONE);
        let mut steps = 0;
        while l != NONE && steps <= self.nodes.len() {
            if l == h {
                return true;
            }
            l = self.loop_parent.get(l).copied().unwrap_or(NONE);
            steps += 1;
        }
        false
    }

    /// Merge nodes: two or more forward edges in (one per distinct switch target and
    /// copies), or a forward successor of a `try` or `synchronized` node.
    fn merges(&mut self) -> Result<()> {
        let n = self.nodes.len();
        let mut count = vec![0u32; n];
        let mut forced = vec![false; n];
        for &u in &self.rpo.clone() {
            let node = self.nodes.get(u).cloned();
            let Some(node) = node else { continue };
            let is_switch = self
                .block_of(u)
                .and_then(|b| self.sh.cx.ir.block(b))
                .is_some_and(|blk| matches!(blk.term, Terminator::Switch { .. }));
            // The switch edges seen so far, by target.
            let mut seen: HashMap<usize, Vec<IrEdge>> = HashMap::new();
            for &(t, e) in &node.succs {
                self.sh.cx.charge(1)?;
                let Tgt::Node(v) = t else { continue };
                if self.is_back(u, v) {
                    continue;
                }
                if node.compound {
                    if let Some(f) = forced.get_mut(v) {
                        *f = true;
                    }
                }
                if is_switch {
                    let mut dup = false;
                    for &we in seen.get(&v).map_or(&[][..], Vec::as_slice) {
                        self.sh.cx.charge(1)?;
                        if self.same_copies(we, e)? {
                            dup = true;
                            break;
                        }
                    }
                    if dup {
                        continue;
                    }
                    seen.entry(v).or_default().push(e);
                }
                if let Some(c) = count.get_mut(v) {
                    *c += 1;
                }
            }
        }
        self.merge = (0..n)
            .map(|v| count.get(v).copied().unwrap_or(0) >= 2 || forced.get(v) == Some(&true))
            .collect();
        Ok(())
    }

    /// Which nodes each node places after its own code: its merge children, and for a
    /// loop header the nodes the loop dominates but does not contain.
    fn placement(&mut self) -> Result<()> {
        let n = self.nodes.len();
        self.placed = vec![Vec::new(); n];
        for &y in &self.rpo.clone() {
            if y == 0 {
                continue;
            }
            self.sh.cx.charge(1)?;
            let d = self.idom_of(y);
            if d == NONE {
                continue;
            }
            // The outermost loop around d that does not contain y.
            let mut hoist = NONE;
            let mut l = self.loop_of.get(d).copied().unwrap_or(NONE);
            let mut steps = 0;
            while l != NONE && steps <= n {
                if self.in_loop(y, l) {
                    break;
                }
                hoist = l;
                l = self.loop_parent.get(l).copied().unwrap_or(NONE);
                steps += 1;
            }
            if hoist != NONE {
                if let Some(p) = self.placed.get_mut(hoist) {
                    p.push(y);
                }
            } else if self.merge.get(y) == Some(&true) {
                if let Some(p) = self.placed.get_mut(d) {
                    p.push(y);
                }
            }
        }
        let num = self.num.clone();
        for p in &mut self.placed {
            p.sort_by_key(|&y| std::cmp::Reverse(num.get(y).copied().unwrap_or(0)));
        }
        Ok(())
    }

    /// Case fall-through (`docs/STRUCTURE.md` §2 step 4): a switch target `b` that the
    /// switch enters by edges without copies (once coalescing has made them trivial) and
    /// that every other path enters from code only one other case target `a` dominates
    /// is laid out in its own case, right after `a`'s, which falls into it instead of
    /// breaking out to it.
    fn fallthrough(&mut self) -> Result<()> {
        let preds = self.all_preds();
        for x in 0..self.nodes.len() {
            let is_switch = self
                .block_of(x)
                .and_then(|b| self.sh.cx.ir.block(b))
                .is_some_and(|blk| matches!(blk.term, Terminator::Switch { .. }));
            if !is_switch || self.placed.get(x).is_none_or(Vec::is_empty) {
                continue;
            }
            let succs = self
                .nodes
                .get(x)
                .map(|n| n.succs.clone())
                .unwrap_or_default();
            // Whether the switch enters each target only by edges without copies.
            let mut targets: HashMap<usize, bool> = HashMap::new();
            for &(t, e) in &succs {
                self.sh.cx.charge(1)?;
                let Tgt::Node(v) = t else { continue };
                let cx = &*self.sh.cx;
                let trivial = cx
                    .edge_copies(e)?
                    .iter()
                    .all(|c| cx.vars.same(c.src, c.dst));
                let slot = targets.entry(v).or_insert(true);
                *slot &= trivial;
            }
            let placed: std::collections::HashSet<usize> = self
                .placed
                .get(x)
                .map(|p| p.iter().copied().collect())
                .unwrap_or_default();
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for &b in &self.placed.get(x).cloned().unwrap_or_default() {
                self.sh.cx.charge(1)?;
                if targets.get(&b) != Some(&true)
                    || self.is_header.get(b) == Some(&true)
                    || self.idom_of(b) != x
                {
                    continue;
                }
                // Every other way in lies under one other case target: the ancestor of
                // one such predecessor that the switch immediately dominates.
                let others: Vec<usize> = preds
                    .get(b)
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .copied()
                    .filter(|&p| p != x)
                    .collect();
                self.sh.cx.charge(others.len() as u64 + 1)?;
                let Some(&first) = others.first() else {
                    continue;
                };
                if others.iter().any(|&p| self.is_back(p, b)) {
                    continue;
                }
                let mut a = first;
                let mut steps = 0;
                while a != NONE && self.idom_of(a) != x && steps <= self.nodes.len() {
                    a = self.idom_of(a);
                    steps += 1;
                }
                self.sh.cx.charge(steps as u64)?;
                if a == NONE
                    || a == b
                    || !targets.contains_key(&a)
                    || self.is_header.get(a) == Some(&true)
                    || !others.iter().all(|&p| self.dominates(a, p))
                {
                    continue;
                }
                pairs.push((a, b));
            }
            // A source must be laid out in its own case: no merge left after the switch.
            let targets_of: std::collections::HashSet<usize> = pairs.iter().map(|p| p.1).collect();
            pairs.retain(|&(a, _)| targets_of.contains(&a) || !placed.contains(&a));
            // One target per source.
            let mut seen_a = std::collections::HashSet::new();
            pairs.retain(|&(a, _)| seen_a.insert(a));
            if pairs.is_empty() {
                continue;
            }
            let gone: std::collections::HashSet<usize> = pairs.iter().map(|p| p.1).collect();
            if let Some(p) = self.placed.get_mut(x) {
                p.retain(|y| !gone.contains(y));
            }
            self.fall.insert(x, pairs);
        }
        Ok(())
    }

    // ---- layout ----

    /// The list being filled nests `k` levels deeper.
    fn enter(&mut self, k: usize) -> Result<()> {
        self.sh.nest = self.sh.nest.saturating_add(k);
        if self.sh.nest > MAX_NEST {
            return Err(Error::TooDeep);
        }
        Ok(())
    }

    fn leave(&mut self, k: usize) {
        self.sh.nest = self.sh.nest.saturating_sub(k);
    }

    /// Lays out node `x` and what follows it in `out`. Each node's layout may end with a
    /// node that continues the same list (the last node placed after it, or the arm of a
    /// branch whose other arm cannot complete); that one is laid out by iteration, so a
    /// sequence of statements costs no recursion, only nesting does.
    fn do_tree(&mut self, x: usize, out: &mut Vec<Item>) -> Result<()> {
        self.sh.depth += 1;
        if self.sh.depth > MAX_RECURSION {
            return Err(Error::TooDeep);
        }
        let mut x = x;
        loop {
            // A straight chain of blocks (a long try range splits at every call) is laid
            // out by iteration too: a block that places nothing after itself and goes to a
            // successor only it reaches continues with that successor.
            while let Some(v) = self.chain_link(x)? {
                self.sh.cx.charge(1)?;
                let skip = self.nodes.get(x).is_some_and(|n| n.skip);
                if let Some(b) = self.block_of(x) {
                    if !skip {
                        if self.sh.cx.has_exception_copies(b) {
                            out.push(Item::EntryCopies(b));
                        }
                        out.push(Item::Block(b));
                    }
                }
                let Some(&(_, e)) = self.nodes.get(x).and_then(|n| n.succs.first()) else {
                    break;
                };
                self.sh.cx.ledger.edge(e.from, e.idx);
                if self.sh.cx.has_phis(self.sh.cx.edge_target(e)?) {
                    out.push(Item::Copies(e));
                }
                x = v;
            }
            self.sh.cx.charge(1)?;
            let ys = self.placed.get(x).cloned().unwrap_or_default();
            let next = if self.is_header.get(x) == Some(&true) {
                let (outside, inside): (Vec<usize>, Vec<usize>) =
                    ys.into_iter().partition(|&y| !self.in_loop(y, x));
                self.wrap(&outside, out, Inner::Loop(x, inside))?
            } else {
                self.wrap(&ys, out, Inner::Node(x))?
            };
            match next {
                Some(y) => x = y,
                None => break,
            }
        }
        self.sh.depth -= 1;
        Ok(())
    }

    /// The successor that block `x` continues into when nothing else is placed around it:
    /// `x` is no loop header, places nothing after itself, and ends in a `goto` to a node
    /// that is no merge node, no loop header and has no label in scope.
    fn chain_link(&self, x: usize) -> Result<Option<usize>> {
        if self.is_header.get(x) == Some(&true) || self.placed.get(x).is_some_and(|p| !p.is_empty())
        {
            return Ok(None);
        }
        let Some(b) = self.block_of(x) else {
            return Ok(None);
        };
        if !matches!(self.sh.cx.block(b)?.term, Terminator::Goto(_)) {
            return Ok(None);
        }
        let Some(&(Tgt::Node(v), _)) = self.nodes.get(x).and_then(|n| n.succs.first()) else {
            return Ok(None);
        };
        if self.is_back(x, v)
            || self.merge.get(v) == Some(&true)
            || self.is_header.get(v) == Some(&true)
            || self.jump(x, v).is_some()
        {
            return Ok(None);
        }
        Ok(Some(v))
    }

    /// Lays out `inner` inside labeled blocks, one per node of `ys`, each such node after
    /// its block. Returns the node that continues `out` and is not laid out yet: the
    /// outermost placed node, whose code comes last, or the continuation `inner` leaves.
    fn wrap(&mut self, ys: &[usize], out: &mut Vec<Item>, inner: Inner) -> Result<Option<usize>> {
        if ys.is_empty() {
            if let Inner::Node(x) = inner {
                return self.emit_node(x, out);
            }
        }
        let mut labels = Vec::with_capacity(ys.len());
        for &y in ys {
            let l = self.label();
            labels.push(l);
            self.frames.push(Frame::Block(y, l));
        }
        let mut cur = Vec::new();
        self.enter(ys.len())?;
        match inner {
            Inner::Node(x) => {
                if let Some(t) = self.emit_node(x, &mut cur)? {
                    self.do_tree(t, &mut cur)?;
                }
            }
            Inner::Loop(x, inside) => {
                let label = self.label();
                self.frames.push(Frame::Loop(x, label));
                let mut body = Vec::new();
                self.enter(1)?;
                if let Some(t) = self.wrap(&inside, &mut body, Inner::Node(x))? {
                    self.do_tree(t, &mut body)?;
                }
                self.leave(1);
                self.frames.pop();
                cur.push(Item::Loop { label, body });
            }
        }
        self.leave(ys.len());
        for k in (0..ys.len()).rev() {
            self.frames.pop();
            let (Some(&y), Some(&l)) = (ys.get(k), labels.get(k)) else {
                continue;
            };
            let labeled = Item::Labeled {
                label: l,
                body: std::mem::take(&mut cur),
            };
            if k == 0 {
                // The outermost block's node continues the list.
                out.push(labeled);
                return Ok(Some(y));
            }
            let mut list = vec![labeled];
            self.enter(k)?;
            self.do_tree(y, &mut list)?;
            self.leave(k);
            cur = list;
        }
        out.extend(cur);
        Ok(None)
    }

    /// Lays out node `x`'s own code; returns the node that continues the list after it
    /// and is not laid out yet, if any.
    fn emit_node(&mut self, x: usize, out: &mut Vec<Item>) -> Result<Option<usize>> {
        let Some(node) = self.nodes.get(x).cloned() else {
            return Ok(None);
        };
        match node.kind {
            LKind::Cond { head, cond, also } => {
                if self.sh.cx.has_exception_copies(head) {
                    out.push(Item::EntryCopies(head));
                }
                out.push(Item::Block(head));
                let next = self.emit_if(x, cond, out)?;
                for e in also {
                    self.sh.cx.ledger.edge(e.from, e.idx);
                }
                return Ok(next);
            }
            LKind::Hier(h) => {
                let hier = self.sh.hier;
                match &hier.node(h)?.kind {
                    NodeKind::Block(b) => return self.emit_block(x, *b, node.skip, out),
                    NodeKind::Try(t) => {
                        let mut exits = self.exit_jumps(x)?;
                        // An exit into a copy of the finally body absorbed whole leaves the
                        // way the copy does.
                        for (from, to) in &t.redirect {
                            if let Some(j) = exits.get(to).cloned() {
                                exits.insert(*from, j);
                            }
                        }
                        self.enter(1)?;
                        let body = run_region(self.sh, &t.body, &exits)?;
                        let mut clauses = Vec::new();
                        for c in &t.clauses {
                            let items = run_region(self.sh, &c.region, &exits)?;
                            clauses.push(SClause {
                                types: c.types.clone(),
                                handler: c.handler,
                                body: items,
                            });
                        }
                        let finally = match &t.finally {
                            Some(f) => Some(self.finally_block(f)?),
                            None => None,
                        };
                        self.leave(1);
                        out.push(Item::Try {
                            body,
                            clauses,
                            finally,
                            null_guard: t.null_guard,
                        });
                    }
                    NodeKind::Sync(s) => {
                        let exits = self.exit_jumps(x)?;
                        if s.split {
                            if self.sh.cx.has_exception_copies(node.entry) {
                                out.push(Item::EntryCopies(node.entry));
                            }
                            out.push(Item::Block(node.entry));
                        }
                        self.enter(1)?;
                        let body = run_region_from(self.sh, &s.body, &exits, s.split)?;
                        self.leave(1);
                        out.push(Item::Sync {
                            enter: s.enter,
                            lock: s.lock,
                            body,
                        });
                    }
                }
            }
        }
        Ok(None)
    }

    /// The `finally` block: the handler's code, in a labeled block its rethrows break
    /// out of.
    fn finally_block(&mut self, f: &crate::hier::FinallyNode) -> Result<Vec<Item>> {
        let label = self.label();
        let mut exits = Exits::new();
        for &n in &f.region.nodes {
            let succs = self.sh.hier.node(n)?.succs.clone();
            for e in succs {
                if f.rethrow_blocks.contains(&self.sh.cx.edge_target(e)?) {
                    exits.insert(e, Item::Break(label));
                }
            }
        }
        for &b in &f.throw_ends {
            self.sh.rethrow_label.insert(b, label);
        }
        self.enter(1)?;
        let body = run_region(self.sh, &f.region, &exits);
        self.leave(1);
        for b in &f.throw_ends {
            self.sh.rethrow_label.remove(b);
        }
        let _ = f.handler;
        Ok(vec![Item::Labeled { label, body: body? }])
    }

    fn emit_block(
        &mut self,
        x: usize,
        b: BlockId,
        skip: bool,
        out: &mut Vec<Item>,
    ) -> Result<Option<usize>> {
        if !skip {
            if self.sh.cx.has_exception_copies(b) {
                out.push(Item::EntryCopies(b));
            }
            out.push(Item::Block(b));
        }
        let blk = self.sh.cx.block(b)?;
        match blk.term {
            Terminator::Goto(_) => {
                let items = self.branch(x, 0)?;
                out.extend(items);
            }
            Terminator::If { .. } => {
                let cond = Cond::Term {
                    block: b,
                    negate: false,
                    absorbed: false,
                };
                return self.emit_if(x, cond, out);
            }
            Terminator::Switch { .. } => self.emit_switch(x, b, out)?,
            Terminator::Return(_) => out.push(Item::Return(b)),
            Terminator::Throw(_) => match self.sh.rethrow_label.get(&b) {
                // A finally handler's rethrow ends the finally block.
                Some(&l) => out.push(Item::Break(l)),
                None => out.push(Item::Throw(b)),
            },
            Terminator::Unreachable => {
                return Err(Error::Malformed {
                    what: "an unreachable terminator",
                    block: Some(b),
                });
            }
        }
        Ok(None)
    }

    /// The `if` of node `x` (successor 0 when `cond` holds). When one arm cannot complete
    /// normally and the other is a successor laid out in place, that successor follows
    /// the `if` instead of nesting in its arm (what the finish step makes of such an `if`
    /// anyway), and is returned to continue the list. An arm ending in a `return` or a
    /// `throw` always allows it; one ending in a `break` or `continue` only once the
    /// layout recursion is deep, since the label simplification may still remove that
    /// jump and keep an `if`/`else` (a conditional expression, a diamond).
    fn emit_if(&mut self, x: usize, cond: Cond, out: &mut Vec<Item>) -> Result<Option<usize>> {
        let deep = self.sh.depth >= HOIST_JUMPS_DEPTH;
        let t0 = self.inline_target(x, 0);
        let t1 = self.inline_target(x, 1);
        if let Some(v0) = t0 {
            // The else arm is a block that returns or throws (or a jump, when deep): lay
            // it out first (it allocates no label), and continue with the then arm.
            let short_else = match t1 {
                Some(v1) => self.trivially_abrupt(v1),
                None => deep,
            };
            if short_else && !self.trivially_abrupt(v0) {
                self.enter(1)?;
                let else_ = self.branch(x, 1)?;
                self.leave(1);
                if ends_abruptly(&else_, deep) {
                    let copies = self.branch_edge(x, 0)?;
                    out.push(Item::If {
                        cond: cond.not(),
                        then: else_,
                        else_: copies,
                    });
                    return Ok(Some(v0));
                }
                self.enter(1)?;
                let then = self.branch(x, 0)?;
                self.leave(1);
                out.push(Item::If { cond, then, else_ });
                return Ok(None);
            }
        }
        self.enter(1)?;
        let then = self.branch(x, 0)?;
        self.leave(1);
        if let Some(v1) = t1 {
            if ends_abruptly(&then, deep) {
                let copies = self.branch_edge(x, 1)?;
                out.push(Item::If {
                    cond,
                    then,
                    else_: copies,
                });
                return Ok(Some(v1));
            }
        }
        self.enter(1)?;
        let else_ = self.branch(x, 1)?;
        self.leave(1);
        out.push(Item::If { cond, then, else_ });
        Ok(None)
    }

    /// The node that successor `k` of `x` lays out in place (no jump reaches it), if any.
    fn inline_target(&self, x: usize, k: usize) -> Option<usize> {
        let &(t, _) = self.nodes.get(x).and_then(|n| n.succs.get(k))?;
        // A target [`Self::branch`] rejects is not one: the branch reports it.
        match t {
            Tgt::Node(v)
                if self.jump(x, v).is_none()
                    && !self.is_back(x, v)
                    && !(self.merge.get(v) == Some(&true) && self.idom_of(v) != x) =>
            {
                Some(v)
            }
            _ => None,
        }
    }

    /// Whether node `v` laid out in place is a chain of blocks that ends in a `return` or
    /// a `throw` (an exception built in a try range is several blocks): it places nothing
    /// after itself and allocates no label.
    fn trivially_abrupt(&self, v: usize) -> bool {
        let mut x = v;
        for _ in 0..64 {
            let Some(n) = self.nodes.get(x) else {
                return false;
            };
            if n.skip || n.dead || self.is_header.get(x) == Some(&true) {
                return false;
            }
            if self.placed.get(x).is_some_and(|p| !p.is_empty()) {
                return false;
            }
            let Some(blk) = self.block_of(x).and_then(|b| self.sh.cx.ir.block(b)) else {
                return false;
            };
            match blk.term {
                Terminator::Return(_) | Terminator::Throw(_) => return true,
                Terminator::Goto(_) => match self.chain_link(x) {
                    Ok(Some(y)) => x = y,
                    _ => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// Successor `k` of `x` taken by falling through to the code after the statement:
    /// the edge is represented, and its copies are returned.
    fn branch_edge(&mut self, x: usize, k: usize) -> Result<Vec<Item>> {
        let Some(&(_, e)) = self.nodes.get(x).and_then(|n| n.succs.get(k)) else {
            return Err(Error::Malformed {
                what: "a branch past the node's successors",
                block: self.nodes.get(x).map(|n| n.entry),
            });
        };
        self.sh.cx.ledger.edge(e.from, e.idx);
        let mut items = Vec::new();
        if self.sh.cx.has_phis(self.sh.cx.edge_target(e)?) {
            items.push(Item::Copies(e));
        }
        Ok(items)
    }

    fn emit_switch(&mut self, x: usize, b: BlockId, out: &mut Vec<Item>) -> Result<()> {
        let blk = self.sh.cx.block(b)?;
        let succs = self
            .nodes
            .get(x)
            .map(|n| n.succs.clone())
            .unwrap_or_default();
        // Group the edges: one case per distinct (target, copies).
        let mut groups: Vec<(Vec<i32>, bool, usize, Vec<usize>)> = Vec::new();
        // The groups of each target node.
        let mut by_target: HashMap<usize, Vec<usize>> = HashMap::new();
        for (k, &(t, e)) in succs.iter().enumerate() {
            self.sh.cx.charge(1)?;
            let kind = blk.succs.get(e.idx as usize).map(|s| s.edge);
            let (key, is_default) = match kind {
                Some(EdgeKind::Switch(key)) => (Some(key), false),
                Some(EdgeKind::SwitchDefault) => (None, true),
                _ => continue,
            };
            let mut found = None;
            if let Tgt::Node(v) = t {
                for &gi in by_target.get(&v).map_or(&[][..], Vec::as_slice) {
                    let Some(&(_, ge)) = groups.get(gi).and_then(|g| succs.get(g.2)) else {
                        continue;
                    };
                    self.sh.cx.charge(1)?;
                    if self.same_copies(ge, e)? {
                        found = Some(gi);
                        break;
                    }
                }
            }
            if found.is_none() {
                if let Tgt::Node(v) = t {
                    by_target.entry(v).or_default().push(groups.len());
                }
            }
            let gi = if let Some(gi) = found {
                gi
            } else {
                groups.push((Vec::new(), false, k, Vec::new()));
                groups.len() - 1
            };
            if let Some(g) = groups.get_mut(gi) {
                if let Some(key) = key {
                    g.0.push(key);
                }
                g.1 |= is_default;
                if g.2 != k {
                    g.3.push(k);
                }
            }
        }
        let label = self.label();
        // Fall-through: the group whose target falls into another's comes right before it.
        let target_of = |g: &(Vec<i32>, bool, usize, Vec<usize>)| match succs.get(g.2) {
            Some(&(Tgt::Node(v), _)) => Some(v),
            _ => None,
        };
        let pairs = self.fall.get(&x).cloned().unwrap_or_default();
        let mut next: Vec<Option<usize>> = vec![None; groups.len()];
        let mut is_target = vec![false; groups.len()];
        let mut falls_into: Vec<Option<usize>> = vec![None; groups.len()];
        let mut group_of: HashMap<usize, usize> = HashMap::new();
        for (gi, g) in groups.iter().enumerate() {
            if let Some(v) = target_of(g) {
                group_of.entry(v).or_insert(gi);
            }
        }
        self.sh
            .cx
            .charge(groups.len() as u64 + pairs.len() as u64)?;
        for &(a, b) in &pairs {
            let ga = group_of.get(&a).copied();
            let gb = group_of.get(&b).copied();
            if let (Some(ga), Some(gb)) = (ga, gb) {
                if ga != gb && next.get(ga) == Some(&None) && is_target.get(gb) == Some(&false) {
                    if let Some(x) = next.get_mut(ga) {
                        *x = Some(gb);
                    }
                    if let Some(x) = is_target.get_mut(gb) {
                        *x = true;
                    }
                    if let Some(x) = falls_into.get_mut(ga) {
                        *x = Some(b);
                    }
                }
            }
        }
        let mut order: Vec<usize> = Vec::with_capacity(groups.len());
        let mut done = vec![false; groups.len()];
        for g in 0..groups.len() {
            if is_target.get(g) == Some(&true) {
                continue;
            }
            let mut cur = Some(g);
            while let Some(c) = cur {
                if done.get(c) != Some(&false) {
                    break;
                }
                if let Some(d) = done.get_mut(c) {
                    *d = true;
                }
                order.push(c);
                cur = next.get(c).copied().flatten();
            }
        }
        // A chain that loops back on itself: lay its groups out plainly.
        for g in 0..groups.len() {
            if done.get(g) == Some(&false) {
                order.push(g);
                if let Some(n) = next.get_mut(g) {
                    *n = None;
                }
                if let Some(f) = falls_into.get_mut(g) {
                    *f = None;
                }
            }
        }
        let mut cases = Vec::new();
        let mut groups: Vec<Option<CaseGroup>> = groups.into_iter().map(Some).collect();
        for g in order {
            let Some((mut keys, is_default, first, others)) =
                groups.get_mut(g).and_then(Option::take)
            else {
                continue;
            };
            keys.sort_unstable();
            self.enter(1)?;
            let body = match falls_into.get(g).copied().flatten() {
                Some(b) => {
                    // Jumps to the next case's target leave this case's block, which
                    // falls into it.
                    let l = self.label();
                    self.frames.push(Frame::Block(b, l));
                    self.enter(1)?;
                    let body = self.branch(x, first);
                    self.leave(1);
                    self.frames.pop();
                    vec![Item::Labeled {
                        label: l,
                        body: body?,
                    }]
                }
                None => self.branch(x, first)?,
            };
            self.leave(1);
            for o in others {
                if let Some(&(_, e)) = succs.get(o) {
                    self.sh.cx.ledger.edge(e.from, e.idx);
                }
            }
            cases.push(SCase {
                keys,
                is_default,
                body,
            });
        }
        out.push(Item::Switch {
            block: b,
            label,
            cases,
        });
        Ok(())
    }

    /// The jumps for every exit of a `try` or `synchronized` node.
    fn exit_jumps(&mut self, x: usize) -> Result<Exits> {
        let succs = self
            .nodes
            .get(x)
            .map(|n| n.succs.clone())
            .unwrap_or_default();
        let mut map = Exits::new();
        for (t, e) in succs {
            let jump = match t {
                Tgt::Exit => self.exits.get(&e).cloned().ok_or(Error::Malformed {
                    what: "an exit edge without a jump",
                    block: Some(e.from),
                })?,
                Tgt::Node(v) => self.jump(x, v).ok_or(Error::Malformed {
                    what: "a statement's successor has no label",
                    block: Some(e.from),
                })?,
            };
            map.insert(e, jump);
        }
        Ok(map)
    }

    /// The `continue` or `break` that reaches `v` from `u`, when one is in scope.
    fn jump(&self, u: usize, v: usize) -> Option<Item> {
        if self.is_header.get(v) == Some(&true) && self.is_back(u, v) {
            return self.frames.iter().rev().find_map(|f| match f {
                Frame::Loop(h, l) if *h == v => Some(Item::Continue(*l)),
                _ => None,
            });
        }
        self.frames.iter().rev().find_map(|f| match f {
            Frame::Block(y, l) if *y == v => Some(Item::Break(*l)),
            _ => None,
        })
    }

    /// The code that takes successor `k` of node `x`: the edge's copies, then a jump or
    /// the inlined successor.
    #[allow(
        clippy::many_single_char_names,
        reason = "node, successor, target, edge"
    )]
    fn branch(&mut self, x: usize, k: usize) -> Result<Vec<Item>> {
        let Some(&(t, e)) = self.nodes.get(x).and_then(|n| n.succs.get(k)) else {
            return Err(Error::Malformed {
                what: "a branch past the node's successors",
                block: self.nodes.get(x).map(|n| n.entry),
            });
        };
        self.sh.cx.ledger.edge(e.from, e.idx);
        let mut items = Vec::new();
        let target_block = self.sh.cx.edge_target(e)?;
        if self.sh.cx.has_phis(target_block) {
            items.push(Item::Copies(e));
        }
        match t {
            Tgt::Exit => items.push(self.exits.get(&e).cloned().ok_or(Error::Malformed {
                what: "an exit edge without a jump",
                block: Some(e.from),
            })?),
            Tgt::Node(v) => {
                if let Some(j) = self.jump(x, v) {
                    items.push(j);
                } else {
                    if self.is_back(x, v)
                        || self.merge.get(v) == Some(&true) && self.idom_of(v) != x
                    {
                        return Err(Error::Malformed {
                            what: "a branch target has no label in scope",
                            block: Some(target_block),
                        });
                    }
                    self.do_tree(v, &mut items)?;
                }
            }
        }
        Ok(items)
    }
}

/// Whether an arm's items end in a `return` or a `throw` (or, with `jumps`, a `break` or
/// `continue`): control never leaves the arm's end.
fn ends_abruptly(items: &[Item], jumps: bool) -> bool {
    match items.last() {
        Some(Item::Return(_) | Item::Throw(_)) => true,
        Some(Item::Break(_) | Item::Continue(_)) => jumps,
        _ => false,
    }
}

/// One case group of a switch: its keys, whether it holds the default, the successor
/// that leads its body, and the other successors it stands for.
type CaseGroup = (Vec<i32>, bool, usize, Vec<usize>);

#[derive(Debug)]
enum Inner {
    Node(usize),
    Loop(usize, Vec<usize>),
}

/// Marks the leftmost term of a condition absorbed: its block's instructions are
/// evaluated inside the condition.
fn absorb(c: Cond) -> Cond {
    match c {
        Cond::Term { block, negate, .. } => Cond::Term {
            block,
            negate,
            absorbed: true,
        },
        Cond::And(a, b) => Cond::And(Box::new(absorb(*a)), b),
        Cond::Not(a) => Cond::Not(Box::new(absorb(*a))),
    }
}
