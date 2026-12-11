//! Simulation-based isomorphism modulo names (`docs/VERIFY.md` §4, D9).
//!
//! Two canonical IRs `L` (re-lowered) and `R` (reference) are isomorphic modulo names when a
//! fixpoint simulation exists over block pairs `(b_L, b_R)` with value relations `M`, matching
//! instructions, terminators and catch edges one-to-one and covering every reachable block and
//! edge of both graphs. Where neither side duplicated blocks, the states form a bijection of
//! blocks and `M` a bijection of values.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ir::Fuel;

use crate::Rejection;
use crate::canon::{
    CanonBlockId, CanonConst, CanonIr, CanonOp, CanonOperand, CanonPred, CanonProv, CanonTerm,
    CanonValueId,
};

/// Outcome of [`compare`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SimResult {
    /// §4 holds between `L` and `R`.
    Accepted,
    /// §4 fails with the first mismatch.
    Rejected(Rejection),
    /// Verification fuel ran out.
    Budget,
}

/// Half-block dominator tree for a [`CanonIr`]: node `2 * b` is `entry_of(b)` (phis, `Exception`,
/// outgoing catch edges), node `2 * b + 1` is `rest_of(b)` (regular instructions, outgoing normal
/// edges).
struct HalfDom {
    /// DFS entry timestamp on the dominator tree (0 if unreachable).
    tin: Vec<u32>,
    /// DFS exit timestamp on the dominator tree (0 if unreachable).
    tout: Vec<u32>,
    /// Nearest strict dominator `bi * 2 + 1` that contains at least one pure instruction.
    nearest_pure_dom: Vec<Option<usize>>,
}

impl HalfDom {
    fn compute(
        ir: &CanonIr,
        pure_by_block: &[Vec<&crate::canon::CanonInst>],
        fuel: &mut Fuel,
    ) -> Option<Self> {
        let n_blocks = ir.blocks.len();
        let n_nodes = n_blocks * 2;
        if n_blocks == 0 {
            return Some(Self {
                tin: Vec::new(),
                tout: Vec::new(),
                nearest_pure_dom: Vec::new(),
            });
        }
        let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        for (bi, blk) in ir.blocks.iter().enumerate() {
            fuel.consume(1).ok()?;
            let entry_n = bi * 2;
            let rest_n = bi * 2 + 1;
            if let Some(s) = succs.get_mut(entry_n) {
                s.push(rest_n);
            }
            if let Some(p) = preds.get_mut(rest_n) {
                p.push(entry_n);
            }
            for catch in &blk.catches {
                let h = catch.handler.index() * 2;
                if h < n_nodes {
                    if let Some(s) = succs.get_mut(entry_n) {
                        s.push(h);
                    }
                    if let Some(p) = preds.get_mut(h) {
                        p.push(entry_n);
                    }
                }
            }
            blk.term.for_each_target(|t| {
                let tn = t.index() * 2;
                if tn < n_nodes {
                    if let Some(s) = succs.get_mut(rest_n) {
                        s.push(tn);
                    }
                    if let Some(p) = preds.get_mut(tn) {
                        p.push(rest_n);
                    }
                }
            });
        }

        // Iterative DFS to compute RPO from `entry_of(ir.entry)`.
        let start = ir.entry.index() * 2;
        let mut visited = vec![false; n_nodes];
        let mut post = Vec::with_capacity(n_nodes);
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        if let Some(v) = visited.get_mut(start) {
            *v = true;
        }
        while let Some((u, idx)) = stack.last_mut() {
            fuel.consume(1).ok()?;
            let next_v = succs.get(*u).and_then(|s| s.get(*idx)).copied();
            if let Some(v) = next_v {
                *idx += 1;
                if visited.get(v).copied() == Some(false) {
                    if let Some(slot) = visited.get_mut(v) {
                        *slot = true;
                    }
                    stack.push((v, 0));
                }
            } else {
                post.push(*u);
                stack.pop();
            }
        }
        post.reverse(); // now RPO
        let mut rpo_pos = vec![usize::MAX; n_nodes];
        for (pos, &node) in post.iter().enumerate() {
            if let Some(slot) = rpo_pos.get_mut(node) {
                *slot = pos;
            }
        }

        let mut idom: Vec<Option<usize>> = vec![None; n_nodes];
        if let Some(slot) = idom.get_mut(start) {
            *slot = Some(start);
        }

        let rpo = |n: usize| rpo_pos.get(n).copied().unwrap_or(usize::MAX);
        let mut changed = true;
        while changed {
            changed = false;
            for &b in post.iter().skip(1) {
                fuel.consume(1).ok()?;
                let mut new_idom: Option<usize> = None;
                if let Some(ps) = preds.get(b) {
                    for &p in ps {
                        if idom.get(p).copied().flatten().is_some() {
                            new_idom = Some(match new_idom {
                                None => p,
                                Some(cur) => {
                                    let mut b1 = p;
                                    let mut b2 = cur;
                                    while b1 != b2 {
                                        fuel.consume(1).ok()?;
                                        while rpo(b1) > rpo(b2) {
                                            b1 = idom.get(b1).copied().flatten().unwrap_or(start);
                                        }
                                        while rpo(b2) > rpo(b1) {
                                            b2 = idom.get(b2).copied().flatten().unwrap_or(start);
                                        }
                                    }
                                    b1
                                }
                            });
                        }
                    }
                }
                if new_idom.is_some() && idom.get(b).copied().flatten() != new_idom {
                    if let Some(slot) = idom.get_mut(b) {
                        *slot = new_idom;
                    }
                    changed = true;
                }
            }
        }

        // Build dominator tree children and compute O(1) DFS `tin`/`tout` timestamps and
        // `nearest_pure_dom` pointers.
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
        for (node, parent_opt) in idom.iter().enumerate() {
            if node == start {
                continue;
            }
            if let Some(parent) = *parent_opt {
                if let Some(ch) = children.get_mut(parent) {
                    ch.push(node);
                }
            }
        }
        let mut tin = vec![0u32; n_nodes];
        let mut tout = vec![0u32; n_nodes];
        let mut nearest_pure_dom: Vec<Option<usize>> = vec![None; n_nodes];
        let mut timer = 0u32;
        // Stack entries: `(node, child_idx, nearest_pure_ancestor)`.
        let mut dfs_stack: Vec<(usize, usize, Option<usize>)> = vec![(start, 0, None)];
        while let Some((u, ci, nearest_pure)) = dfs_stack.last_mut() {
            let u = *u;
            let nearest_pure = *nearest_pure;
            if *ci == 0 {
                fuel.consume(1).ok()?;
                timer = timer.saturating_add(1);
                if let Some(slot) = tin.get_mut(u) {
                    *slot = timer;
                }
                if let Some(slot) = nearest_pure_dom.get_mut(u) {
                    *slot = nearest_pure;
                }
            }
            let next_child = children.get(u).and_then(|ch| ch.get(*ci)).copied();
            if let Some(v) = next_child {
                *ci += 1;
                let has_pure_here = u % 2 == 1
                    && pure_by_block
                        .get(u / 2)
                        .is_some_and(|insts| !insts.is_empty());
                let child_nearest = if has_pure_here { Some(u) } else { nearest_pure };
                dfs_stack.push((v, 0, child_nearest));
            } else {
                if let Some(slot) = tout.get_mut(u) {
                    *slot = timer;
                }
                dfs_stack.pop();
            }
        }

        Some(Self {
            tin,
            tout,
            nearest_pure_dom,
        })
    }

    /// Whether half-node `a` dominates half-node `b` (O(1) via dominator-tree DFS timestamps).
    #[inline]
    fn dominates(&self, a: usize, b: usize) -> bool {
        let ta_in = self.tin.get(a).copied().unwrap_or(0);
        let tb_in = self.tin.get(b).copied().unwrap_or(0);
        if ta_in == 0 || tb_in == 0 {
            return false;
        }
        let ta_out = self.tout.get(a).copied().unwrap_or(0);
        let tb_out = self.tout.get(b).copied().unwrap_or(0);
        ta_in <= tb_in && tb_out <= ta_out
    }

    /// Whether `v` in `ir` is already defined BEFORE `entry_of(target)` (strictly dominates
    /// `entry_of(target)`, so phis and `Exception` defined at `target` itself are NOT kept across
    /// backedges into `target` — they are redefined on entry to `target`).
    fn val_strictly_dominates_entry(
        &self,
        ir: &CanonIr,
        v: CanonValueId,
        target: CanonBlockId,
    ) -> bool {
        let Some(def_b) = ir.def_block.get(v.index()).copied().flatten() else {
            // Parameter: defined before entry, never redefined.
            return true;
        };
        let is_entry = ir.def_is_entry.get(v.index()).copied().unwrap_or(false);
        let def_node = if is_entry {
            def_b.index() * 2
        } else {
            def_b.index() * 2 + 1
        };
        let target_node = target.index() * 2;
        def_node != target_node && self.dominates(def_node, target_node)
    }
}

/// Value equivalence relation `M` at a paired block state `(b_L, b_R)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StateRel {
    /// Sorted, deduplicated value pairs `(v_L, v_R)` known equal.
    pairs: Vec<(CanonValueId, CanonValueId)>,
    /// Values in `L` known equal to a constant on every paired execution reaching this state.
    const_l: BTreeMap<CanonValueId, CanonConst>,
    /// Values in `R` known equal to a constant on every paired execution reaching this state.
    const_r: BTreeMap<CanonValueId, CanonConst>,
}

impl StateRel {
    fn insert_pair(&mut self, l: CanonValueId, r: CanonValueId) {
        if let Err(pos) = self.pairs.binary_search(&(l, r)) {
            self.pairs.insert(pos, (l, r));
        }
    }

    fn contains_pair(&self, l: CanonValueId, r: CanonValueId) -> bool {
        self.pairs.binary_search(&(l, r)).is_ok()
    }

    fn eval_l<'a>(&'a self, op: &'a CanonOperand) -> Option<&'a CanonConst> {
        match op {
            CanonOperand::Const(c) => Some(c),
            CanonOperand::Val(v) => self.const_l.get(v),
        }
    }

    fn eval_r<'a>(&'a self, op: &'a CanonOperand) -> Option<&'a CanonConst> {
        match op {
            CanonOperand::Const(c) => Some(c),
            CanonOperand::Val(v) => self.const_r.get(v),
        }
    }

    fn related(&self, l: &CanonOperand, r: &CanonOperand) -> bool {
        if let (Some(cl), Some(cr)) = (self.eval_l(l), self.eval_r(r)) {
            if cl == cr {
                return true;
            }
        }
        match (l, r) {
            (CanonOperand::Val(vl), CanonOperand::Val(vr)) => self.contains_pair(*vl, *vr),
            _ => false,
        }
    }

    /// Intersects `self` with `other` in place. Returns `true` if `self` shrank.
    fn intersect_with(&mut self, other: &Self) -> bool {
        let mut changed = false;
        let old_len = self.pairs.len();
        self.pairs.retain(|p| other.pairs.binary_search(p).is_ok());
        if self.pairs.len() != old_len {
            changed = true;
        }
        let old_cl = self.const_l.len();
        self.const_l.retain(|k, v| other.const_l.get(k) == Some(v));
        if self.const_l.len() != old_cl {
            changed = true;
        }
        let old_cr = self.const_r.len();
        self.const_r.retain(|k, v| other.const_r.get(k) == Some(v));
        if self.const_r.len() != old_cr {
            changed = true;
        }
        changed
    }
}

/// Precomputed pred-index table for outgoing edges of a [`CanonIr`]: for each block `b`,
/// maps normal successor edge `i` (in `term.targets()` order) to its index in `target.preds`,
/// and catch edge `j` (in `catches` order) to its index in `handler.preds`.
struct EdgeMap {
    normal_pred_idx: Vec<Vec<usize>>,
    catch_pred_idx: Vec<Vec<usize>>,
}

impl EdgeMap {
    fn build(ir: &CanonIr) -> Self {
        let n = ir.blocks.len();
        let mut normal_pred_idx = vec![Vec::new(); n];
        let mut catch_pred_idx = vec![Vec::new(); n];
        let mut next_pred_cursor = vec![0usize; n];
        for (bi, blk) in ir.blocks.iter().enumerate() {
            blk.term.for_each_target(|t| {
                let ti = t.index();
                let pos = next_pred_cursor.get(ti).copied().unwrap_or(0);
                if let Some(c) = next_pred_cursor.get_mut(ti) {
                    *c += 1;
                }
                if let Some(v) = normal_pred_idx.get_mut(bi) {
                    v.push(pos);
                }
            });
            for catch in &blk.catches {
                let hi = catch.handler.index();
                let pos = next_pred_cursor.get(hi).copied().unwrap_or(0);
                if let Some(c) = next_pred_cursor.get_mut(hi) {
                    *c += 1;
                }
                if let Some(v) = catch_pred_idx.get_mut(bi) {
                    v.push(pos);
                }
            }
        }
        Self {
            normal_pred_idx,
            catch_pred_idx,
        }
    }

    fn normal(&self, b: CanonBlockId, idx: usize) -> usize {
        self.normal_pred_idx
            .get(b.index())
            .and_then(|v| v.get(idx))
            .copied()
            .unwrap_or(0)
    }

    fn catch(&self, b: CanonBlockId, idx: usize) -> usize {
        self.catch_pred_idx
            .get(b.index())
            .and_then(|v| v.get(idx))
            .copied()
            .unwrap_or(0)
    }
}

/// Compares canonical IR `l` (re-lowered) and `r` (reference) by the simulation of
/// `docs/VERIFY.md` §4.
pub(crate) fn compare(l: &CanonIr, r: &CanonIr, fuel: &mut Fuel) -> SimResult {
    if l.blocks.is_empty() || r.blocks.is_empty() {
        return SimResult::Rejected(Rejection {
            kind: "block".into(),
            original: "empty".into(),
            printed: "empty".into(),
            coroutine_check: None,
        });
    }
    if l.params.len() != r.params.len() {
        return SimResult::Rejected(Rejection {
            kind: "operand".into(),
            original: format!("params({})", r.params.len()).into(),
            printed: format!("params({})", l.params.len()).into(),
            coroutine_check: None,
        });
    }

    let mut pure_by_block_l: Vec<Vec<&crate::canon::CanonInst>> =
        Vec::with_capacity(l.blocks.len());
    for blk in &l.blocks {
        if fuel.consume(1).is_err() {
            return SimResult::Budget;
        }
        pure_by_block_l.push(blk.insts.iter().filter(|i| i.op.is_pure()).collect());
    }
    let mut pure_by_block_r: Vec<Vec<&crate::canon::CanonInst>> =
        Vec::with_capacity(r.blocks.len());
    for blk in &r.blocks {
        if fuel.consume(1).is_err() {
            return SimResult::Budget;
        }
        pure_by_block_r.push(blk.insts.iter().filter(|i| i.op.is_pure()).collect());
    }

    let Some(dom_l) = HalfDom::compute(l, &pure_by_block_l, fuel) else {
        return SimResult::Budget;
    };
    let Some(dom_r) = HalfDom::compute(r, &pure_by_block_r, fuel) else {
        return SimResult::Budget;
    };
    let edges_l = EdgeMap::build(l);
    let edges_r = EdgeMap::build(r);

    let mut init_rel = StateRel::default();
    for (&pl, &pr) in l.params.iter().zip(&r.params) {
        init_rel.insert_pair(pl, pr);
    }

    let start = (l.entry, r.entry);
    let mut states: BTreeMap<(CanonBlockId, CanonBlockId), StateRel> = BTreeMap::new();
    states.insert(start, init_rel);
    let mut worklist: VecDeque<(CanonBlockId, CanonBlockId)> = VecDeque::new();
    worklist.push_back(start);

    // Paired edges for §4 coverage: `(src_block, outgoing_edge_tag)` where tag distinguishes
    // normal succ index vs catch index.
    let mut covered_l_normal: BTreeSet<(CanonBlockId, usize)> = BTreeSet::new();
    let mut covered_r_normal: BTreeSet<(CanonBlockId, usize)> = BTreeSet::new();
    let mut covered_l_catch: BTreeSet<(CanonBlockId, usize)> = BTreeSet::new();
    let mut covered_r_catch: BTreeSet<(CanonBlockId, usize)> = BTreeSet::new();
    let mut covered_silent_l: BTreeSet<CanonBlockId> = BTreeSet::new();
    let mut covered_silent_r: BTreeSet<CanonBlockId> = BTreeSet::new();
    let mut eff_l: Vec<&crate::canon::CanonInst> = Vec::new();
    let mut eff_r: Vec<&crate::canon::CanonInst> = Vec::new();

    while let Some((bl, br)) = worklist.pop_front() {
        let Some(entry_rel) = states.get(&(bl, br)).cloned() else {
            continue;
        };
        let Some(blk_l) = l.blocks.get(bl.index()) else {
            continue;
        };
        let Some(blk_r) = r.blocks.get(br.index()) else {
            continue;
        };
        let cost = 1u64
            .saturating_add(blk_l.insts.len() as u64)
            .saturating_add(blk_l.catches.len() as u64);
        if fuel.consume(cost).is_err() {
            return SimResult::Budget;
        }

        let mut m_entry = entry_rel;

        // 1. Exception instruction at handler entry.
        match (blk_l.exception, blk_r.exception) {
            (Some(el), Some(er)) => m_entry.insert_pair(el, er),
            (None, None) => {}
            _ => {
                return SimResult::Rejected(Rejection {
                    kind: "block".into(),
                    original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                    printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                    coroutine_check: None,
                });
            }
        }

        // 2. Exception edges (carried with `m_entry`!).
        if blk_l.catches.len() != blk_r.catches.len() {
            return SimResult::Rejected(Rejection {
                kind: "catch".into(),
                original: format!(
                    "b{}:{} catches({})",
                    br.0,
                    blk_r.term_prov,
                    blk_r.catches.len()
                )
                .into(),
                printed: format!(
                    "b{}:{} catches({})",
                    bl.0,
                    blk_l.term_prov,
                    blk_l.catches.len()
                )
                .into(),
                coroutine_check: None,
            });
        }
        for (ci, (cl, cr)) in blk_l.catches.iter().zip(&blk_r.catches).enumerate() {
            if cl.ty != cr.ty {
                return SimResult::Rejected(Rejection {
                    kind: "catch".into(),
                    original: format!("b{}:catch[{ci}]", br.0).into(),
                    printed: format!("b{}:catch[{ci}]", bl.0).into(),
                    coroutine_check: None,
                });
            }
            covered_l_catch.insert((bl, ci));
            covered_r_catch.insert((br, ci));
            let pl_idx = edges_l.catch(bl, ci);
            let pr_idx = edges_r.catch(br, ci);
            let Some(next_rel) = transfer(
                l, r, &dom_l, &dom_r, &m_entry, cl.handler, pl_idx, cr.handler, pr_idx, fuel,
            ) else {
                return SimResult::Budget;
            };
            if propagate(
                &mut states,
                &mut worklist,
                (cl.handler, cr.handler),
                next_rel,
                fuel,
            )
            .is_none()
            {
                return SimResult::Budget;
            }
        }

        // 2b. If one side is a silent pure-only `Goto(next)` block (zero effectful instructions,
        //     no `Exception`, no catches) while the other side has effectful instructions, step
        //     silently across the pure-only `Goto` so a structurer-merged/duplicated join block
        //     aligns directly with the effectful target block!
        let mut cur_bl = bl;
        let mut cur_br = br;
        let mut m_cur = m_entry;
        for _step in 0..4 {
            let (Some(b_l), Some(b_r)) =
                (l.blocks.get(cur_bl.index()), r.blocks.get(cur_br.index()))
            else {
                break;
            };
            let has_eff_l = b_l.insts.iter().any(|i| !i.op.is_pure());
            let has_eff_r = b_r.insts.iter().any(|i| !i.op.is_pure());
            if !has_eff_l && has_eff_r && b_l.exception.is_none() && b_l.catches.is_empty() {
                if let CanonTerm::Goto(next_l) = b_l.term {
                    if next_l != cur_bl {
                        let Some(pl) =
                            dominating_pure_insts(&pure_by_block_l, &dom_l, cur_bl, fuel)
                        else {
                            return SimResult::Budget;
                        };
                        let Some(pr) =
                            dominating_pure_insts(&pure_by_block_r, &dom_r, cur_br, fuel)
                        else {
                            return SimResult::Budget;
                        };
                        if saturate_pure(&pl, &pr, &mut m_cur, fuel).is_none() {
                            return SimResult::Budget;
                        }
                        covered_l_normal.insert((cur_bl, 0));
                        let pl_idx = edges_l.normal(cur_bl, 0);
                        if step_phi_l(l, &dom_l, &mut m_cur, next_l, pl_idx, fuel).is_none() {
                            return SimResult::Budget;
                        }
                        cur_bl = next_l;
                        covered_silent_l.insert(cur_bl);
                        continue;
                    }
                }
            }
            if has_eff_l && !has_eff_r && b_r.exception.is_none() && b_r.catches.is_empty() {
                if let CanonTerm::Goto(next_r) = b_r.term {
                    if next_r != cur_br {
                        let Some(pl) =
                            dominating_pure_insts(&pure_by_block_l, &dom_l, cur_bl, fuel)
                        else {
                            return SimResult::Budget;
                        };
                        let Some(pr) =
                            dominating_pure_insts(&pure_by_block_r, &dom_r, cur_br, fuel)
                        else {
                            return SimResult::Budget;
                        };
                        if saturate_pure(&pl, &pr, &mut m_cur, fuel).is_none() {
                            return SimResult::Budget;
                        }
                        covered_r_normal.insert((cur_br, 0));
                        let pr_idx = edges_r.normal(cur_br, 0);
                        if step_phi_r(r, &dom_r, &mut m_cur, next_r, pr_idx, fuel).is_none() {
                            return SimResult::Budget;
                        }
                        cur_br = next_r;
                        covered_silent_r.insert(cur_br);
                        continue;
                    }
                }
            }
            break;
        }
        let bl = cur_bl;
        let br = cur_br;
        let (Some(blk_l), Some(blk_r)) = (l.blocks.get(bl.index()), r.blocks.get(br.index()))
        else {
            continue;
        };
        // If we stepped silently into a block with catches or `Exception`, check them too.
        if (bl, br) != (start.0, start.1)
            && (!blk_l.catches.is_empty() || !blk_r.catches.is_empty())
        {
            if blk_l.catches.len() != blk_r.catches.len() {
                return SimResult::Rejected(Rejection {
                    kind: "catch".into(),
                    original: format!(
                        "b{}:{} catches({})",
                        br.0,
                        blk_r.term_prov,
                        blk_r.catches.len()
                    )
                    .into(),
                    printed: format!(
                        "b{}:{} catches({})",
                        bl.0,
                        blk_l.term_prov,
                        blk_l.catches.len()
                    )
                    .into(),
                    coroutine_check: None,
                });
            }
            for (ci, (cl, cr)) in blk_l.catches.iter().zip(&blk_r.catches).enumerate() {
                if cl.ty != cr.ty {
                    return SimResult::Rejected(Rejection {
                        kind: "catch".into(),
                        original: format!("b{}:catch[{ci}]", br.0).into(),
                        printed: format!("b{}:catch[{ci}]", bl.0).into(),
                        coroutine_check: None,
                    });
                }
                covered_l_catch.insert((bl, ci));
                covered_r_catch.insert((br, ci));
                let pl_idx = edges_l.catch(bl, ci);
                let pr_idx = edges_r.catch(br, ci);
                let Some(next_rel) = transfer(
                    l, r, &dom_l, &dom_r, &m_cur, cl.handler, pl_idx, cr.handler, pr_idx, fuel,
                ) else {
                    return SimResult::Budget;
                };
                if propagate(
                    &mut states,
                    &mut worklist,
                    (cl.handler, cr.handler),
                    next_rel,
                    fuel,
                )
                .is_none()
                {
                    return SimResult::Budget;
                }
            }
        }

        // 3. Instructions in order.
        // Effectful / throwing instructions must match one-to-one in exact order; pure
        // instructions (`op.is_pure()`, never throwing and never reading/writing memory) within
        // the same basic block are matched by dataflow DAG via saturation, so pure expression
        // scheduling differences from inlining (`dexrs-structure` expression formation) do not
        // cause spurious rejections while preserving 100% exactness.
        eff_l.clear();
        eff_l.extend(blk_l.insts.iter().filter(|i| !i.op.is_pure()));
        eff_r.clear();
        eff_r.extend(blk_r.insts.iter().filter(|i| !i.op.is_pure()));
        // Collect pure ops dominating `(bl, br)` (from `bl`/`br` and any strict dominators) so
        // pure-expression hoisting/sinking across dominating blocks (e.g. `IntToByte` computed
        // before vs after a diamond) is matched accurately without allowing any reordering of
        // effectful instructions!
        let Some(pure_l) = dominating_pure_insts(&pure_by_block_l, &dom_l, bl, fuel) else {
            return SimResult::Budget;
        };
        let Some(pure_r) = dominating_pure_insts(&pure_by_block_r, &dom_r, br, fuel) else {
            return SimResult::Budget;
        };

        if eff_l.len() != eff_r.len() {
            let orig_prov = eff_r
                .get(eff_l.len())
                .or_else(|| eff_r.first())
                .map_or(blk_r.term_prov, |i| i.prov);
            let print_prov = eff_l
                .get(eff_r.len())
                .or_else(|| eff_l.first())
                .map_or(blk_l.term_prov, |i| i.prov);
            return SimResult::Rejected(Rejection {
                kind: "instruction".into(),
                original: format!("b{}:{orig_prov} len={}", br.0, eff_r.len()).into(),
                printed: format!("b{}:{print_prov} len={}", bl.0, eff_l.len()).into(),
                coroutine_check: None,
            });
        }

        let Some(pure_ctx) = PureIndex::build(&pure_l, &pure_r, fuel) else {
            return SimResult::Budget;
        };
        if pure_ctx.saturate_initial(&mut m_cur, fuel).is_none() {
            return SimResult::Budget;
        }
        for (il, ir) in eff_l.iter().zip(&eff_r) {
            match match_op(&il.op, &ir.op, &m_cur) {
                Ok(dst_pair) => {
                    if let Some((dl, dr)) = dst_pair {
                        m_cur.insert_pair(dl, dr);
                        if pure_ctx
                            .saturate_from_pair(dl, dr, &mut m_cur, fuel)
                            .is_none()
                        {
                            return SimResult::Budget;
                        }
                    }
                }
                Err(kind) => {
                    return SimResult::Rejected(Rejection {
                        kind: kind.into(),
                        original: format!("b{}:{}", br.0, ir.prov).into(),
                        printed: format!("b{}:{}", bl.0, il.prov).into(),
                        coroutine_check: None,
                    });
                }
            }
        }

        // 4. Terminators.
        // Silent-`Goto` stepping (weak bisimulation over empty `Goto` transitions, e.g. loop
        // inversion `while (c) B` vs `if (c) do B while (c)`): if one side ends in `Goto(next)`
        // into a block with zero effectful instructions, no `Exception` and no `catches`, while
        // the other side ends in a non-`Goto` terminator, step across the silent `Goto` (updating
        // `m_cur` with `next`'s phis and pure ops) and compare terminators directly!
        let mut eff_bl = bl;
        let mut eff_br = br;
        let mut term_l = &blk_l.term;
        let mut term_r = &blk_r.term;
        for _step in 0..4 {
            match (term_l, term_r) {
                (CanonTerm::Goto(next_l), other_r) if !matches!(other_r, CanonTerm::Goto(_)) => {
                    let Some(nblk) = l.blocks.get(next_l.index()) else {
                        break;
                    };
                    if nblk.exception.is_some()
                        || !nblk.catches.is_empty()
                        || nblk.insts.iter().any(|i| !i.op.is_pure())
                    {
                        break;
                    }
                    covered_l_normal.insert((eff_bl, 0));
                    let pl_idx = edges_l.normal(eff_bl, 0);
                    if step_phi_l(l, &dom_l, &mut m_cur, *next_l, pl_idx, fuel).is_none() {
                        return SimResult::Budget;
                    }
                    let Some(npure_l) =
                        dominating_pure_insts(&pure_by_block_l, &dom_l, *next_l, fuel)
                    else {
                        return SimResult::Budget;
                    };
                    let Some(npure_r) =
                        dominating_pure_insts(&pure_by_block_r, &dom_r, eff_br, fuel)
                    else {
                        return SimResult::Budget;
                    };
                    if saturate_pure(&npure_l, &npure_r, &mut m_cur, fuel).is_none() {
                        return SimResult::Budget;
                    }
                    eff_bl = *next_l;
                    covered_silent_l.insert(eff_bl);
                    term_l = &nblk.term;
                }
                (other_l, CanonTerm::Goto(next_r)) if !matches!(other_l, CanonTerm::Goto(_)) => {
                    let Some(nblk) = r.blocks.get(next_r.index()) else {
                        break;
                    };
                    if nblk.exception.is_some()
                        || !nblk.catches.is_empty()
                        || nblk.insts.iter().any(|i| !i.op.is_pure())
                    {
                        break;
                    }
                    covered_r_normal.insert((eff_br, 0));
                    let pr_idx = edges_r.normal(eff_br, 0);
                    if step_phi_r(r, &dom_r, &mut m_cur, *next_r, pr_idx, fuel).is_none() {
                        return SimResult::Budget;
                    }
                    let Some(npure_l) =
                        dominating_pure_insts(&pure_by_block_l, &dom_l, eff_bl, fuel)
                    else {
                        return SimResult::Budget;
                    };
                    let Some(npure_r) =
                        dominating_pure_insts(&pure_by_block_r, &dom_r, *next_r, fuel)
                    else {
                        return SimResult::Budget;
                    };
                    if saturate_pure(&npure_l, &npure_r, &mut m_cur, fuel).is_none() {
                        return SimResult::Budget;
                    }
                    eff_br = *next_r;
                    covered_silent_r.insert(eff_br);
                    term_r = &nblk.term;
                }
                _ => break,
            }
        }
        let bl = eff_bl;
        let br = eff_br;
        let (Some(blk_l), Some(blk_r)) = (l.blocks.get(bl.index()), r.blocks.get(br.index()))
        else {
            continue;
        };
        match (term_l, term_r) {
            (CanonTerm::Goto(tl), CanonTerm::Goto(tr)) => {
                covered_l_normal.insert((bl, 0));
                covered_r_normal.insert((br, 0));
                let pl_idx = edges_l.normal(bl, 0);
                let pr_idx = edges_r.normal(br, 0);
                let Some(next_rel) =
                    transfer(l, r, &dom_l, &dom_r, &m_cur, *tl, pl_idx, *tr, pr_idx, fuel)
                else {
                    return SimResult::Budget;
                };
                if propagate(&mut states, &mut worklist, (*tl, *tr), next_rel, fuel).is_none() {
                    return SimResult::Budget;
                }
            }
            (
                CanonTerm::If {
                    pred: pl,
                    lhs: ll,
                    rhs: rl,
                    then_: tl,
                    else_: el,
                },
                CanonTerm::If {
                    pred: pr,
                    lhs: lr,
                    rhs: rr,
                    then_: tr,
                    else_: er,
                },
            ) => {
                let Some(swapped_branches) = match_if(*pl, ll, rl, *pr, lr, rr, &m_cur) else {
                    return SimResult::Rejected(Rejection {
                        kind: "terminator".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                };
                let (r_then_idx, r_then_b, r_else_idx, r_else_b) = if swapped_branches {
                    (1usize, *er, 0usize, *tr)
                } else {
                    (0usize, *tr, 1usize, *er)
                };
                covered_l_normal.insert((bl, 0));
                covered_l_normal.insert((bl, 1));
                covered_r_normal.insert((br, r_then_idx));
                covered_r_normal.insert((br, r_else_idx));

                let pl0 = edges_l.normal(bl, 0);
                let pr0 = edges_r.normal(br, r_then_idx);
                let Some(rel_then) =
                    transfer(l, r, &dom_l, &dom_r, &m_cur, *tl, pl0, r_then_b, pr0, fuel)
                else {
                    return SimResult::Budget;
                };
                if propagate(&mut states, &mut worklist, (*tl, r_then_b), rel_then, fuel).is_none()
                {
                    return SimResult::Budget;
                }

                let pl1 = edges_l.normal(bl, 1);
                let pr1 = edges_r.normal(br, r_else_idx);
                let Some(rel_else) =
                    transfer(l, r, &dom_l, &dom_r, &m_cur, *el, pl1, r_else_b, pr1, fuel)
                else {
                    return SimResult::Budget;
                };
                if propagate(&mut states, &mut worklist, (*el, r_else_b), rel_else, fuel).is_none()
                {
                    return SimResult::Budget;
                }
            }
            (
                CanonTerm::Switch {
                    key: kl,
                    cases: cl,
                    default: dl,
                },
                CanonTerm::Switch {
                    key: kr,
                    cases: cr,
                    default: dr,
                },
            ) => {
                if !m_cur.related(kl, kr) {
                    return SimResult::Rejected(Rejection {
                        kind: "operand".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                }
                if cl.len() != cr.len() || cl.keys().ne(cr.keys()) {
                    return SimResult::Rejected(Rejection {
                        kind: "terminator".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                }
                for (idx, (&tl, &tr)) in cl.values().zip(cr.values()).enumerate() {
                    covered_l_normal.insert((bl, idx));
                    covered_r_normal.insert((br, idx));
                    let pl_i = edges_l.normal(bl, idx);
                    let pr_i = edges_r.normal(br, idx);
                    let Some(rel) =
                        transfer(l, r, &dom_l, &dom_r, &m_cur, tl, pl_i, tr, pr_i, fuel)
                    else {
                        return SimResult::Budget;
                    };
                    if propagate(&mut states, &mut worklist, (tl, tr), rel, fuel).is_none() {
                        return SimResult::Budget;
                    }
                }
                let def_idx = cl.len();
                covered_l_normal.insert((bl, def_idx));
                covered_r_normal.insert((br, def_idx));
                let pl_d = edges_l.normal(bl, def_idx);
                let pr_d = edges_r.normal(br, def_idx);
                let Some(rel_d) =
                    transfer(l, r, &dom_l, &dom_r, &m_cur, *dl, pl_d, *dr, pr_d, fuel)
                else {
                    return SimResult::Budget;
                };
                if propagate(&mut states, &mut worklist, (*dl, *dr), rel_d, fuel).is_none() {
                    return SimResult::Budget;
                }
            }
            (CanonTerm::Return(vl), CanonTerm::Return(vr)) => match (vl, vr) {
                (None, None) => {}
                (Some(a), Some(b)) if m_cur.related(a, b) => {}
                (Some(_), Some(_)) => {
                    return SimResult::Rejected(Rejection {
                        kind: "operand".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                }
                _ => {
                    return SimResult::Rejected(Rejection {
                        kind: "terminator".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                }
            },
            (CanonTerm::Throw(vl), CanonTerm::Throw(vr)) => {
                if !m_cur.related(vl, vr) {
                    return SimResult::Rejected(Rejection {
                        kind: "operand".into(),
                        original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                        printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                        coroutine_check: None,
                    });
                }
            }
            _ => {
                return SimResult::Rejected(Rejection {
                    kind: "terminator".into(),
                    original: format!("b{}:{}", br.0, blk_r.term_prov).into(),
                    printed: format!("b{}:{}", bl.0, blk_l.term_prov).into(),
                    coroutine_check: None,
                });
            }
        }
    }

    // 5. Coverage check: every reachable block and edge of L and R must be covered.
    let Some(reach_l) = reachable_blocks(l, fuel) else {
        return SimResult::Budget;
    };
    let Some(reach_r) = reachable_blocks(r, fuel) else {
        return SimResult::Budget;
    };
    let mut covered_l_blocks: BTreeSet<CanonBlockId> = states.keys().map(|&(bl, _)| bl).collect();
    covered_l_blocks.extend(covered_silent_l);
    let mut covered_r_blocks: BTreeSet<CanonBlockId> = states.keys().map(|&(_, br)| br).collect();
    covered_r_blocks.extend(covered_silent_r);

    for &b in &reach_r {
        if !covered_r_blocks.contains(&b) {
            let prov = r
                .blocks
                .get(b.index())
                .map_or(CanonProv::Empty, |blk| blk.term_prov);
            return SimResult::Rejected(Rejection {
                kind: "coverage".into(),
                original: format!("b{}:{prov}", b.0).into(),
                printed: "missing".into(),
                coroutine_check: None,
            });
        }
        if let Some(blk) = r.blocks.get(b.index()) {
            for idx in 0..blk.term.target_count() {
                if !covered_r_normal.contains(&(b, idx)) {
                    return SimResult::Rejected(Rejection {
                        kind: "coverage".into(),
                        original: format!("b{}:edge[{idx}]", b.0).into(),
                        printed: "missing".into(),
                        coroutine_check: None,
                    });
                }
            }
            for ci in 0..blk.catches.len() {
                if !covered_r_catch.contains(&(b, ci)) {
                    return SimResult::Rejected(Rejection {
                        kind: "coverage".into(),
                        original: format!("b{}:catch[{ci}]", b.0).into(),
                        printed: "missing".into(),
                        coroutine_check: None,
                    });
                }
            }
        }
    }
    for &b in &reach_l {
        if !covered_l_blocks.contains(&b) {
            let prov = l
                .blocks
                .get(b.index())
                .map_or(CanonProv::Empty, |blk| blk.term_prov);
            return SimResult::Rejected(Rejection {
                kind: "coverage".into(),
                original: "extra".into(),
                printed: format!("b{}:{prov}", b.0).into(),
                coroutine_check: None,
            });
        }
        if let Some(blk) = l.blocks.get(b.index()) {
            for idx in 0..blk.term.target_count() {
                if !covered_l_normal.contains(&(b, idx)) {
                    return SimResult::Rejected(Rejection {
                        kind: "coverage".into(),
                        original: "extra".into(),
                        printed: format!("b{}:edge[{idx}]", b.0).into(),
                        coroutine_check: None,
                    });
                }
            }
            for ci in 0..blk.catches.len() {
                if !covered_l_catch.contains(&(b, ci)) {
                    return SimResult::Rejected(Rejection {
                        kind: "coverage".into(),
                        original: "extra".into(),
                        printed: format!("b{}:catch[{ci}]", b.0).into(),
                        coroutine_check: None,
                    });
                }
            }
        }
    }

    SimResult::Accepted
}

/// Updates `m` when stepping silently along edge `pred_l_idx` into `next_l`.
fn step_phi_l(
    l: &CanonIr,
    dom_l: &HalfDom,
    m: &mut StateRel,
    next_l: CanonBlockId,
    pred_l_idx: usize,
    fuel: &mut Fuel,
) -> Option<()> {
    let phis = l.blocks.get(next_l.index()).map_or(&[][..], |b| &b.phis);
    fuel.consume(
        1u64.saturating_add(m.pairs.len() as u64)
            .saturating_add(m.const_l.len() as u64)
            .saturating_add(phis.len() as u64),
    )
    .ok()?;
    let old_pairs = m.pairs.clone();
    let old_cl = m.const_l.clone();
    // Drop relations for values not strictly dominating `next_l` (in particular, phis defined at
    // `next_l` itself are redefined on entry and must not retain previous-iteration pairs).
    m.pairs
        .retain(|&(vl, _)| dom_l.val_strictly_dominates_entry(l, vl, next_l));
    m.const_l
        .retain(|&vl, _| dom_l.val_strictly_dominates_entry(l, vl, next_l));
    for pl in phis {
        let Some(arg) = pl.args.get(pred_l_idx) else {
            continue;
        };
        match arg {
            CanonOperand::Const(c) => {
                m.const_l.insert(pl.dst, c.clone());
            }
            CanonOperand::Val(vl) => {
                if let Some(c) = old_cl.get(vl) {
                    m.const_l.insert(pl.dst, c.clone());
                }
                let start = old_pairs.partition_point(|&(ml, _)| ml < *vl);
                for &(ml, mr) in old_pairs.get(start..).unwrap_or(&[]) {
                    if ml != *vl {
                        break;
                    }
                    fuel.consume(1).ok()?;
                    m.insert_pair(pl.dst, mr);
                }
            }
        }
    }
    Some(())
}

/// Updates `m` when stepping silently along edge `pred_r_idx` into `next_r`.
fn step_phi_r(
    r: &CanonIr,
    dom_r: &HalfDom,
    m: &mut StateRel,
    next_r: CanonBlockId,
    pred_r_idx: usize,
    fuel: &mut Fuel,
) -> Option<()> {
    let phis = r.blocks.get(next_r.index()).map_or(&[][..], |b| &b.phis);
    fuel.consume(
        1u64.saturating_add(m.pairs.len() as u64)
            .saturating_add(m.const_r.len() as u64)
            .saturating_add(phis.len() as u64),
    )
    .ok()?;
    let old_pairs = m.pairs.clone();
    let old_cr = m.const_r.clone();
    m.pairs
        .retain(|&(_, vr)| dom_r.val_strictly_dominates_entry(r, vr, next_r));
    m.const_r
        .retain(|&vr, _| dom_r.val_strictly_dominates_entry(r, vr, next_r));
    let mut by_r: BTreeMap<CanonValueId, Vec<CanonValueId>> = BTreeMap::new();
    if !phis.is_empty() {
        for &(ml, mr) in &old_pairs {
            by_r.entry(mr).or_default().push(ml);
        }
    }
    for pr in phis {
        let Some(arg) = pr.args.get(pred_r_idx) else {
            continue;
        };
        match arg {
            CanonOperand::Const(c) => {
                m.const_r.insert(pr.dst, c.clone());
            }
            CanonOperand::Val(vr) => {
                if let Some(c) = old_cr.get(vr) {
                    m.const_r.insert(pr.dst, c.clone());
                }
                if let Some(mls) = by_r.get(vr) {
                    for &ml in mls {
                        fuel.consume(1).ok()?;
                        m.insert_pair(ml, pr.dst);
                    }
                }
            }
        }
    }
    Some(())
}

/// Collects all pure instructions in `b` and in blocks whose `rest_of` strictly dominates
/// `entry_of(b)`, walking only dominator blocks that actually contain pure instructions.
fn dominating_pure_insts<'a>(
    pure_by_block: &[Vec<&'a crate::canon::CanonInst>],
    dom: &HalfDom,
    b: CanonBlockId,
    fuel: &mut Fuel,
) -> Option<Vec<&'a crate::canon::CanonInst>> {
    let own = pure_by_block.get(b.index()).map_or(&[][..], Vec::as_slice);
    let mut cur = dom.nearest_pure_dom.get(b.index() * 2).copied().flatten();
    if own.is_empty() && cur.is_none() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(own.len());
    out.extend_from_slice(own);
    while let Some(node) = cur {
        fuel.consume(1).ok()?;
        if let Some(insts) = pure_by_block.get(node / 2) {
            out.extend_from_slice(insts);
        }
        cur = dom.nearest_pure_dom.get(node).copied().flatten();
    }
    Some(out)
}

#[inline]
const fn pure_op_tag(op: &CanonOp) -> usize {
    match op {
        CanonOp::Unary { .. } => 0,
        CanonOp::Binary { .. } => 1,
        CanonOp::Compare { .. } => 2,
        _ => 3,
    }
}

fn for_each_pure_use(op: &CanonOp, mut f: impl FnMut(CanonValueId)) {
    match op {
        CanonOp::Unary {
            src: CanonOperand::Val(v),
            ..
        } => f(*v),
        CanonOp::Binary { lhs, rhs, .. } | CanonOp::Compare { lhs, rhs, .. } => {
            if let CanonOperand::Val(v) = lhs {
                f(*v);
            }
            if let CanonOperand::Val(v) = rhs {
                f(*v);
            }
        }
        CanonOp::Invoke { args, .. } => {
            for a in args {
                if let CanonOperand::Val(v) = a {
                    f(*v);
                }
            }
        }
        _ => {}
    }
}

/// Pre-indexed pure instructions for fast incremental saturation inside a paired block state.
struct PureIndex<'a> {
    pure_l: &'a [&'a crate::canon::CanonInst],
    pure_r: &'a [&'a crate::canon::CanonInst],
    buckets_l: [Vec<usize>; 4],
    buckets_r: [Vec<usize>; 4],
    uses_l: BTreeMap<CanonValueId, Vec<usize>>,
    uses_r: BTreeMap<CanonValueId, Vec<usize>>,
}

impl<'a> PureIndex<'a> {
    fn build(
        pure_l: &'a [&'a crate::canon::CanonInst],
        pure_r: &'a [&'a crate::canon::CanonInst],
        fuel: &mut Fuel,
    ) -> Option<Self> {
        let mut buckets_l: [Vec<usize>; 4] = Default::default();
        let mut buckets_r: [Vec<usize>; 4] = Default::default();
        let mut uses_l: BTreeMap<CanonValueId, Vec<usize>> = BTreeMap::new();
        let mut uses_r: BTreeMap<CanonValueId, Vec<usize>> = BTreeMap::new();
        if !pure_l.is_empty() && !pure_r.is_empty() {
            for (idx, il) in pure_l.iter().enumerate() {
                fuel.consume(1).ok()?;
                let tag = pure_op_tag(&il.op);
                if let Some(b) = buckets_l.get_mut(tag) {
                    b.push(idx);
                }
                for_each_pure_use(&il.op, |v| {
                    uses_l.entry(v).or_default().push(idx);
                });
            }
            for (idx, ir) in pure_r.iter().enumerate() {
                fuel.consume(1).ok()?;
                let tag = pure_op_tag(&ir.op);
                if let Some(b) = buckets_r.get_mut(tag) {
                    b.push(idx);
                }
                for_each_pure_use(&ir.op, |v| {
                    uses_r.entry(v).or_default().push(idx);
                });
            }
        }
        Some(Self {
            pure_l,
            pure_r,
            buckets_l,
            buckets_r,
            uses_l,
            uses_r,
        })
    }

    fn saturate_initial(&self, m: &mut StateRel, fuel: &mut Fuel) -> Option<()> {
        if self.pure_l.is_empty() || self.pure_r.is_empty() {
            return Some(());
        }
        let mut newly_added: VecDeque<(CanonValueId, CanonValueId)> = VecDeque::new();
        for tag in 0..4 {
            let bl = self.buckets_l.get(tag).map_or(&[][..], Vec::as_slice);
            let br = self.buckets_r.get(tag).map_or(&[][..], Vec::as_slice);
            for &li in bl {
                let Some(il) = self.pure_l.get(li) else {
                    continue;
                };
                let Some(dl) = il.op.dst() else { continue };
                for &ri in br {
                    fuel.consume(1).ok()?;
                    let Some(ir) = self.pure_r.get(ri) else {
                        continue;
                    };
                    let Some(dr) = ir.op.dst() else { continue };
                    if m.contains_pair(dl, dr) {
                        continue;
                    }
                    if match_op(&il.op, &ir.op, m).is_ok() {
                        m.insert_pair(dl, dr);
                        newly_added.push_back((dl, dr));
                    }
                }
            }
        }
        self.drain_newly_added(newly_added, m, fuel)
    }

    fn saturate_from_pair(
        &self,
        dl: CanonValueId,
        dr: CanonValueId,
        m: &mut StateRel,
        fuel: &mut Fuel,
    ) -> Option<()> {
        if self.pure_l.is_empty() || self.pure_r.is_empty() {
            return Some(());
        }
        if !self.uses_l.contains_key(&dl) || !self.uses_r.contains_key(&dr) {
            return Some(());
        }
        let mut newly_added = VecDeque::new();
        newly_added.push_back((dl, dr));
        self.drain_newly_added(newly_added, m, fuel)
    }

    fn drain_newly_added(
        &self,
        mut newly_added: VecDeque<(CanonValueId, CanonValueId)>,
        m: &mut StateRel,
        fuel: &mut Fuel,
    ) -> Option<()> {
        while let Some((vl, vr)) = newly_added.pop_front() {
            let (Some(ls), Some(rs)) = (self.uses_l.get(&vl), self.uses_r.get(&vr)) else {
                continue;
            };
            for &li in ls {
                let Some(il) = self.pure_l.get(li) else {
                    continue;
                };
                let Some(dl) = il.op.dst() else { continue };
                let tag_l = pure_op_tag(&il.op);
                for &ri in rs {
                    fuel.consume(1).ok()?;
                    let Some(ir) = self.pure_r.get(ri) else {
                        continue;
                    };
                    if pure_op_tag(&ir.op) != tag_l {
                        continue;
                    }
                    let Some(dr) = ir.op.dst() else { continue };
                    if m.contains_pair(dl, dr) {
                        continue;
                    }
                    if match_op(&il.op, &ir.op, m).is_ok() {
                        m.insert_pair(dl, dr);
                        newly_added.push_back((dl, dr));
                    }
                }
            }
        }
        Some(())
    }
}

/// Saturates `m` with all matching pairs `(dst_L, dst_R)` of pure instructions whose operations
/// and operands match under `m`. Returns `None` on fuel exhaustion.
fn saturate_pure(
    pure_l: &[&crate::canon::CanonInst],
    pure_r: &[&crate::canon::CanonInst],
    m: &mut StateRel,
    fuel: &mut Fuel,
) -> Option<()> {
    let idx = PureIndex::build(pure_l, pure_r, fuel)?;
    idx.saturate_initial(m, fuel)
}

fn reachable_blocks(ir: &CanonIr, fuel: &mut Fuel) -> Option<BTreeSet<CanonBlockId>> {
    let mut seen = BTreeSet::new();
    let mut q = VecDeque::new();
    seen.insert(ir.entry);
    q.push_back(ir.entry);
    while let Some(b) = q.pop_front() {
        fuel.consume(1).ok()?;
        let Some(blk) = ir.blocks.get(b.index()) else {
            continue;
        };
        blk.term.for_each_target(|t| {
            if seen.insert(t) {
                q.push_back(t);
            }
        });
        for c in &blk.catches {
            if seen.insert(c.handler) {
                q.push_back(c.handler);
            }
        }
    }
    Some(seen)
}

/// Transfer function along a paired edge into `(c_l, c_r)` (`docs/VERIFY.md` §4).
#[allow(
    clippy::too_many_arguments,
    reason = "edge transfer requires both IRs, dominators, state relation, target blocks, pred indices, and fuel"
)]
fn transfer(
    l: &CanonIr,
    r: &CanonIr,
    dom_l: &HalfDom,
    dom_r: &HalfDom,
    m_edge: &StateRel,
    c_l: CanonBlockId,
    pred_l_idx: usize,
    c_r: CanonBlockId,
    pred_r_idx: usize,
    fuel: &mut Fuel,
) -> Option<StateRel> {
    fuel.consume(
        1u64.saturating_add(m_edge.pairs.len() as u64)
            .saturating_add(m_edge.const_l.len() as u64)
            .saturating_add(m_edge.const_r.len() as u64),
    )
    .ok()?;
    let mut next = StateRel::default();
    // 1. Keep pairs whose values both strictly dominate the targets (phis/Exception defined at
    //    `c_l`/`c_r` themselves are redefined on entry and must not carry over stale pairs!).
    for &(vl, vr) in &m_edge.pairs {
        if dom_l.val_strictly_dominates_entry(l, vl, c_l)
            && dom_r.val_strictly_dominates_entry(r, vr, c_r)
        {
            next.pairs.push((vl, vr));
        }
    }
    for (&vl, c) in &m_edge.const_l {
        if dom_l.val_strictly_dominates_entry(l, vl, c_l) {
            next.const_l.insert(vl, c.clone());
        }
    }
    for (&vr, c) in &m_edge.const_r {
        if dom_r.val_strictly_dominates_entry(r, vr, c_r) {
            next.const_r.insert(vr, c.clone());
        }
    }

    let phis_l = l.blocks.get(c_l.index()).map_or(&[][..], |b| &b.phis);
    let phis_r = r.blocks.get(c_r.index()).map_or(&[][..], |b| &b.phis);

    // 2. Pair phis of `c_l` with phis of `c_r`.
    for pl in phis_l {
        fuel.consume(1).ok()?;
        let Some(arg_l) = pl.args.get(pred_l_idx) else {
            continue;
        };
        if let Some(c) = m_edge.eval_l(arg_l) {
            next.const_l.insert(pl.dst, c.clone());
        }
        for pr in phis_r {
            fuel.consume(1).ok()?;
            let Some(arg_r) = pr.args.get(pred_r_idx) else {
                continue;
            };
            if m_edge.related(arg_l, arg_r) {
                next.insert_pair(pl.dst, pr.dst);
            }
        }
        // 3a. Pair phi `pl` with any non-phi strictly dominating value `vr` in `c_r` related to `arg_l`.
        if let CanonOperand::Val(vl) = arg_l {
            let start = m_edge.pairs.partition_point(|&(ml, _)| ml < *vl);
            for &(ml, mr) in m_edge.pairs.get(start..).unwrap_or(&[]) {
                if ml != *vl {
                    break;
                }
                fuel.consume(1).ok()?;
                if dom_r.val_strictly_dominates_entry(r, mr, c_r) {
                    next.insert_pair(pl.dst, mr);
                }
            }
        }
    }

    // 3b. Symmetrically, pair phi `pr` with any non-phi strictly dominating value `vl` in `c_l`
    //     related to `arg_r`, and record constant `pr`.
    if !phis_r.is_empty() {
        let mut by_r: BTreeMap<CanonValueId, Vec<CanonValueId>> = BTreeMap::new();
        for &(ml, mr) in &m_edge.pairs {
            fuel.consume(1).ok()?;
            by_r.entry(mr).or_default().push(ml);
        }
        for pr in phis_r {
            fuel.consume(1).ok()?;
            let Some(arg_r) = pr.args.get(pred_r_idx) else {
                continue;
            };
            if let Some(c) = m_edge.eval_r(arg_r) {
                next.const_r.insert(pr.dst, c.clone());
            }
            if let CanonOperand::Val(vr) = arg_r {
                if let Some(mls) = by_r.get(vr) {
                    for &ml in mls {
                        fuel.consume(1).ok()?;
                        if dom_l.val_strictly_dominates_entry(l, ml, c_l) {
                            next.insert_pair(ml, pr.dst);
                        }
                    }
                }
            }
        }
    }

    Some(next)
}

fn propagate(
    states: &mut BTreeMap<(CanonBlockId, CanonBlockId), StateRel>,
    worklist: &mut VecDeque<(CanonBlockId, CanonBlockId)>,
    key: (CanonBlockId, CanonBlockId),
    incoming: StateRel,
    fuel: &mut Fuel,
) -> Option<()> {
    match states.get_mut(&key) {
        None => {
            fuel.consume(1).ok()?;
            states.insert(key, incoming);
            worklist.push_back(key);
        }
        Some(existing) => {
            fuel.consume(
                1u64.saturating_add(existing.pairs.len() as u64)
                    .saturating_add(existing.const_l.len() as u64)
                    .saturating_add(existing.const_r.len() as u64),
            )
            .ok()?;
            if existing.intersect_with(&incoming) {
                worklist.push_back(key);
            }
        }
    }
    Some(())
}

/// Checks whether two `If` predicates and operands match, returning `Some(false)` for normal
/// branch pairing (`then_L <-> then_R`) and `Some(true)` for negated branch pairing
/// (`then_L <-> else_R`, using exact negation).
fn match_if(
    pl: CanonPred,
    ll: &CanonOperand,
    rl: &CanonOperand,
    pr: CanonPred,
    lr: &CanonOperand,
    rr: &CanonOperand,
    m: &StateRel,
) -> Option<bool> {
    // Direct
    if pl == pr && m.related(ll, lr) && m.related(rl, rr) {
        return Some(false);
    }
    // Swapped operands
    if pl == pr.swapped() && m.related(ll, rr) && m.related(rl, lr) {
        return Some(false);
    }
    // Exact negation (swaps branches; for float predicates flips NaN outcome too!)
    if pl == pr.negated_exact() && m.related(ll, lr) && m.related(rl, rr) {
        return Some(true);
    }
    // Exact negation + swapped operands
    if pl == pr.swapped().negated_exact() && m.related(ll, rr) && m.related(rl, lr) {
        return Some(true);
    }
    None
}

/// Matches one pair of instructions under `m`. Returns `Ok(Some((dst_l, dst_r)))` when both
/// define values, `Ok(None)` when neither does, or `Err(kind)` (`"instruction"` or `"operand"`).
fn match_op(
    ol: &CanonOp,
    or: &CanonOp,
    m: &StateRel,
) -> Result<Option<(CanonValueId, CanonValueId)>, &'static str> {
    match (ol, or) {
        (
            CanonOp::Unary {
                dst: dl,
                op: opl,
                src: sl,
            },
            CanonOp::Unary {
                dst: dr,
                op: opr,
                src: sr,
            },
        ) => {
            if opl != opr {
                return Err("instruction");
            }
            if !m.related(sl, sr) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::Binary {
                dst: dl,
                op: opl,
                kind: kl,
                lhs: ll,
                rhs: rl,
            },
            CanonOp::Binary {
                dst: dr,
                op: opr,
                kind: kr,
                lhs: lr,
                rhs: rr,
            },
        ) => {
            if opl != opr || kl != kr {
                return Err("instruction");
            }
            let ok = (m.related(ll, lr) && m.related(rl, rr))
                || (ol.is_commutative_binary() && m.related(ll, rr) && m.related(rl, lr));
            if !ok {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::Compare {
                dst: dl,
                op: opl,
                lhs: ll,
                rhs: rl,
            },
            CanonOp::Compare {
                dst: dr,
                op: opr,
                lhs: lr,
                rhs: rr,
            },
        ) => {
            if opl != opr {
                return Err("instruction");
            }
            if !m.related(ll, lr) || !m.related(rl, rr) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::InstanceOf {
                dst: dl,
                obj: al,
                ty: tl,
            },
            CanonOp::InstanceOf {
                dst: dr,
                obj: ar,
                ty: tr,
            },
        )
        | (
            CanonOp::CheckCast {
                dst: dl,
                obj: al,
                ty: tl,
            },
            CanonOp::CheckCast {
                dst: dr,
                obj: ar,
                ty: tr,
            },
        ) => {
            if tl != tr {
                return Err("instruction");
            }
            if !m.related(al, ar) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::ArrayLength { dst: dl, array: al },
            CanonOp::ArrayLength { dst: dr, array: ar },
        ) => {
            if !m.related(al, ar) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (CanonOp::NewInstance { dst: dl, ty: tl }, CanonOp::NewInstance { dst: dr, ty: tr }) => {
            if tl != tr {
                return Err("instruction");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::NewArray {
                dst: dl,
                ty: tl,
                len: ll,
            },
            CanonOp::NewArray {
                dst: dr,
                ty: tr,
                len: lr,
            },
        ) => {
            if tl != tr {
                return Err("instruction");
            }
            if !m.related(ll, lr) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::FilledNewArray {
                dst: dl,
                ty: tl,
                elems: el,
            },
            CanonOp::FilledNewArray {
                dst: dr,
                ty: tr,
                elems: er,
            },
        ) => {
            if tl != tr || el.len() != er.len() || dl.is_some() != dr.is_some() {
                return Err("instruction");
            }
            if !el.iter().zip(er).all(|(a, b)| m.related(a, b)) {
                return Err("operand");
            }
            Ok(dl.zip(*dr))
        }
        (
            CanonOp::FillArrayData {
                array: al,
                data: dl,
            },
            CanonOp::FillArrayData {
                array: ar,
                data: dr,
            },
        ) => {
            if dl != dr {
                return Err("instruction");
            }
            if !m.related(al, ar) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::ArrayGet {
                dst: dl,
                kind: kl,
                array: al,
                index: il,
            },
            CanonOp::ArrayGet {
                dst: dr,
                kind: kr,
                array: ar,
                index: ir,
            },
        ) => {
            if kl != kr {
                return Err("instruction");
            }
            if !m.related(al, ar) || !m.related(il, ir) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::ArrayPut {
                kind: kl,
                array: al,
                index: il,
                value: vl,
            },
            CanonOp::ArrayPut {
                kind: kr,
                array: ar,
                index: ir,
                value: vr,
            },
        ) => {
            if kl != kr {
                return Err("instruction");
            }
            if !m.related(al, ar) || !m.related(il, ir) || !m.related(vl, vr) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::InstanceGet {
                dst: dl,
                kind: kl,
                obj: ol,
                field: fl,
            },
            CanonOp::InstanceGet {
                dst: dr,
                kind: kr,
                obj: or,
                field: fr,
            },
        ) => {
            if kl != kr || fl != fr {
                return Err("instruction");
            }
            if !m.related(ol, or) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::InstancePut {
                kind: kl,
                obj: ol,
                field: fl,
                value: vl,
            },
            CanonOp::InstancePut {
                kind: kr,
                obj: or,
                field: fr,
                value: vr,
            },
        ) => {
            if kl != kr || fl != fr {
                return Err("instruction");
            }
            if !m.related(ol, or) || !m.related(vl, vr) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::StaticGet {
                dst: dl,
                kind: kl,
                field: fl,
            },
            CanonOp::StaticGet {
                dst: dr,
                kind: kr,
                field: fr,
            },
        ) => {
            if kl != kr || fl != fr {
                return Err("instruction");
            }
            Ok(Some((*dl, *dr)))
        }
        (
            CanonOp::StaticPut {
                kind: kl,
                field: fl,
                value: vl,
            },
            CanonOp::StaticPut {
                kind: kr,
                field: fr,
                value: vr,
            },
        ) => {
            if kl != kr || fl != fr {
                return Err("instruction");
            }
            if !m.related(vl, vr) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::Invoke {
                dst: dl,
                kind: kl,
                target: tl,
                args: al,
            },
            CanonOp::Invoke {
                dst: dr,
                kind: kr,
                target: tr,
                args: ar,
            },
        ) => {
            if kl != kr || tl != tr || al.len() != ar.len() || dl.is_some() != dr.is_some() {
                return Err("instruction");
            }
            if !al.iter().zip(ar).all(|(a, b)| m.related(a, b)) {
                return Err("operand");
            }
            Ok(dl.zip(*dr))
        }
        (CanonOp::MonitorEnter { obj: al }, CanonOp::MonitorEnter { obj: ar })
        | (CanonOp::MonitorExit { obj: al }, CanonOp::MonitorExit { obj: ar })
        | (CanonOp::NullCheck { obj: al }, CanonOp::NullCheck { obj: ar }) => {
            if !m.related(al, ar) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::ContinuationOf {
                dst: dl,
                completion: cl,
            },
            CanonOp::ContinuationOf {
                dst: dr,
                completion: cr,
            },
        ) => {
            if !m.related(cl, cr) {
                return Err("operand");
            }
            Ok(Some((*dl, *dr)))
        }
        (CanonOp::CoroutineSuspended { dst: dl }, CanonOp::CoroutineSuspended { dst: dr })
        | (CanonOp::ComposeMarker { dst: dl }, CanonOp::ComposeMarker { dst: dr }) => {
            Ok(Some((*dl, *dr)))
        }
        (CanonOp::RememberKeys { keys: kl }, CanonOp::RememberKeys { keys: kr })
        | (CanonOp::MovableKeys { keys: kl }, CanonOp::MovableKeys { keys: kr }) => {
            if kl.len() != kr.len() {
                return Err("instruction");
            }
            if !kl.iter().zip(kr).all(|(a, b)| m.related(a, b)) {
                return Err("operand");
            }
            Ok(None)
        }
        (
            CanonOp::ComposableLambda {
                dst: dl,
                class: cl,
                captures: al,
            },
            CanonOp::ComposableLambda {
                dst: dr,
                class: cr,
                captures: ar,
            },
        ) => {
            if cl != cr || al.len() != ar.len() || dl.is_some() != dr.is_some() {
                return Err("instruction");
            }
            if !al.iter().zip(ar).all(|(a, b)| m.related(a, b)) {
                return Err("operand");
            }
            Ok(dl.zip(*dr))
        }
        _ => Err("instruction"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon::{CanonBlock, CanonCatch, CanonInst, CanonPhi};
    use dexrs_ir::{BinOp, Cond, NumKind};

    fn blk(insts: Vec<CanonInst>, term: CanonTerm) -> CanonBlock {
        CanonBlock {
            phis: Vec::new(),
            exception: None,
            insts,
            term,
            term_prov: "t".into(),
            catches: Vec::new(),
            preds: Vec::new(),
        }
    }

    fn ir_of(params: Vec<CanonValueId>, blocks: Vec<CanonBlock>, value_count: usize) -> CanonIr {
        let mut ir = CanonIr {
            entry: CanonBlockId(0),
            params,
            blocks,
            value_count,
            def_block: Vec::new(),
            def_is_entry: Vec::new(),
            value_types: vec![None; value_count],
        };
        ir.rebuild_indices();
        ir
    }

    fn add_inst(dst: u32, l: CanonOperand, r: CanonOperand) -> CanonInst {
        CanonInst {
            op: CanonOp::Binary {
                dst: CanonValueId(dst),
                op: BinOp::Add,
                kind: NumKind::Int,
                lhs: l,
                rhs: r,
            },
            prov: CanonProv::Static("i"),
        }
    }

    #[test]
    fn duplicated_tail_accepted_and_differing_copy_rejected() {
        // R: b0: if p == 0 -> b1 else b2; b1: goto join; b2: goto join; join: phi(1, 2) + p; return
        let mut r_join = blk(
            vec![add_inst(
                2,
                CanonOperand::Val(CanonValueId(1)),
                CanonOperand::Val(CanonValueId(0)),
            )],
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
        );
        r_join.phis.push(CanonPhi {
            dst: CanonValueId(1),
            args: vec![
                CanonOperand::Const(CanonConst::I32(1)),
                CanonOperand::Const(CanonConst::I32(2)),
            ],
        });
        let r = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                ),
                blk(vec![], CanonTerm::Goto(CanonBlockId(3))),
                blk(vec![], CanonTerm::Goto(CanonBlockId(3))),
                r_join,
            ],
            3,
        );

        // L (accepted): duplicated tail, no phi! b1: 1 + p; ret; b2: 2 + p; ret
        let l_ok = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(2),
                    },
                ),
                blk(
                    vec![add_inst(
                        1,
                        CanonOperand::Const(CanonConst::I32(1)),
                        CanonOperand::Val(CanonValueId(0)),
                    )],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                ),
                blk(
                    vec![add_inst(
                        2,
                        CanonOperand::Const(CanonConst::I32(2)),
                        CanonOperand::Val(CanonValueId(0)),
                    )],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
                ),
            ],
            3,
        );
        // Remember L has `b1` directly executing tail, R has `b1 -> join`: let's align R without
        // empty trampoline `b1`/`b2` (as canon §3.1 threads them).
        let mut r_join_direct = blk(
            vec![add_inst(
                2,
                CanonOperand::Val(CanonValueId(1)),
                CanonOperand::Val(CanonValueId(0)),
            )],
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
        );
        r_join_direct.phis.push(CanonPhi {
            dst: CanonValueId(1),
            args: vec![
                CanonOperand::Const(CanonConst::I32(1)),
                CanonOperand::Const(CanonConst::I32(2)),
            ],
        });
        let r_direct = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(1),
                    },
                ),
                r_join_direct,
            ],
            3,
        );
        let _ = r; // keep r_direct as canonicalised form
        // Make r_ok with distinct arms each adding a dummy? No: r_direct has `then_=1, else_=1`
        // with distinct phi args `(1, 2)` on its 2 incoming edges from b0!
        let mut fuel = Fuel::new(10_000);
        assert_eq!(compare(&l_ok, &r_direct, &mut fuel), SimResult::Accepted);

        // L (rejected): second copy adds 3 instead of 2!
        let mut l_bad = l_ok;
        l_bad.blocks[2].insts[0] = add_inst(
            2,
            CanonOperand::Const(CanonConst::I32(3)),
            CanonOperand::Val(CanonValueId(0)),
        );
        let res = compare(&l_bad, &r_direct, &mut fuel);
        assert!(matches!(res, SimResult::Rejected(rej) if &*rej.kind == "operand"));
    }

    #[test]
    fn loop_with_phi_accepted_and_wrong_init_rejected() {
        let make_loop = |init: i32| {
            let mut header = blk(
                vec![],
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Lt),
                    lhs: CanonOperand::Val(CanonValueId(1)),
                    rhs: CanonOperand::Val(CanonValueId(0)),
                    then_: CanonBlockId(2),
                    else_: CanonBlockId(3),
                },
            );
            header.phis.push(CanonPhi {
                dst: CanonValueId(1),
                args: vec![
                    CanonOperand::Const(CanonConst::I32(init)),
                    CanonOperand::Val(CanonValueId(2)),
                ],
            });
            ir_of(
                vec![CanonValueId(0)],
                vec![
                    blk(vec![], CanonTerm::Goto(CanonBlockId(1))),
                    header,
                    blk(
                        vec![add_inst(
                            2,
                            CanonOperand::Val(CanonValueId(1)),
                            CanonOperand::Const(CanonConst::I32(1)),
                        )],
                        CanonTerm::Goto(CanonBlockId(1)),
                    ),
                    blk(
                        vec![],
                        CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    ),
                ],
                3,
            )
        };
        let mut fuel = Fuel::new(10_000);
        assert_eq!(
            compare(&make_loop(0), &make_loop(0), &mut fuel),
            SimResult::Accepted
        );
        assert!(matches!(
            compare(&make_loop(0), &make_loop(1), &mut fuel),
            SimResult::Rejected(r) if &*r.kind == "terminator" || &*r.kind == "operand"
        ));
    }

    #[test]
    fn loop_backedge_does_not_preserve_stale_phi_relation() {
        // Loop counting `n` iterations with an inner branch updating `c`:
        //   b0: goto b1
        //   b1: i = phi(0, i2); c = phi(0, c2); if i < p0 -> b2 else b5
        //   b2: if i == 0 (or i != 0 in mutant) -> b3 else b4
        //   b3: c_inc = c + 1; goto b4
        //   b4: c2 = phi(b2: c, b3: c_inc); i2 = i + 1; goto b1
        //   b5: return c
        let make = |flipped: bool| {
            let mut b1 = blk(
                vec![],
                CanonTerm::If {
                    pred: CanonPred::Int(Cond::Lt),
                    lhs: CanonOperand::Val(CanonValueId(1)),
                    rhs: CanonOperand::Val(CanonValueId(0)),
                    then_: CanonBlockId(2),
                    else_: CanonBlockId(5),
                },
            );
            b1.phis.push(CanonPhi {
                dst: CanonValueId(1),
                args: vec![
                    CanonOperand::Const(CanonConst::I32(0)),
                    CanonOperand::Val(CanonValueId(5)),
                ],
            });
            b1.phis.push(CanonPhi {
                dst: CanonValueId(2),
                args: vec![
                    CanonOperand::Const(CanonConst::I32(0)),
                    CanonOperand::Val(CanonValueId(4)),
                ],
            });
            let b2 = blk(
                vec![],
                CanonTerm::If {
                    pred: CanonPred::Int(if flipped { Cond::Ne } else { Cond::Eq }),
                    lhs: CanonOperand::Val(CanonValueId(1)),
                    rhs: CanonOperand::Const(CanonConst::I32(0)),
                    then_: CanonBlockId(3),
                    else_: CanonBlockId(4),
                },
            );
            let b3 = blk(
                vec![add_inst(
                    3,
                    CanonOperand::Val(CanonValueId(2)),
                    CanonOperand::Const(CanonConst::I32(1)),
                )],
                CanonTerm::Goto(CanonBlockId(4)),
            );
            let mut b4 = blk(
                vec![add_inst(
                    5,
                    CanonOperand::Val(CanonValueId(1)),
                    CanonOperand::Const(CanonConst::I32(1)),
                )],
                CanonTerm::Goto(CanonBlockId(1)),
            );
            b4.phis.push(CanonPhi {
                dst: CanonValueId(4),
                args: vec![
                    CanonOperand::Val(CanonValueId(2)),
                    CanonOperand::Val(CanonValueId(3)),
                ],
            });
            let b5 = blk(
                vec![],
                CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(2)))),
            );
            ir_of(
                vec![CanonValueId(0)],
                vec![
                    blk(vec![], CanonTerm::Goto(CanonBlockId(1))),
                    b1,
                    b2,
                    b3,
                    b4,
                    b5,
                ],
                6,
            )
        };
        let mut fuel = Fuel::new(100_000);
        assert_eq!(
            compare(&make(false), &make(false), &mut fuel),
            SimResult::Accepted
        );
        assert!(matches!(
            compare(&make(true), &make(false), &mut fuel),
            SimResult::Rejected(_)
        ));
    }

    #[test]
    fn exception_edge_carries_entry_state_only() {
        // b0 (catches -> b2): v1 = array.length(p0); goto b1
        // b1: return v1
        // b2 (handler): exc = exception; return p0 (valid) vs return v1 (invalid on catch edge!)
        let make = |ret_in_handler: CanonValueId| {
            let mut b0 = blk(
                vec![CanonInst {
                    op: CanonOp::ArrayLength {
                        dst: CanonValueId(1),
                        array: CanonOperand::Val(CanonValueId(0)),
                    },
                    prov: "len".into(),
                }],
                CanonTerm::Goto(CanonBlockId(1)),
            );
            b0.catches.push(CanonCatch {
                ty: None,
                handler: CanonBlockId(2),
            });
            let mut b2 = blk(
                vec![],
                CanonTerm::Return(Some(CanonOperand::Val(ret_in_handler))),
            );
            b2.exception = Some(CanonValueId(2));
            ir_of(
                vec![CanonValueId(0)],
                vec![
                    b0,
                    blk(
                        vec![],
                        CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
                    ),
                    b2,
                ],
                3,
            )
        };
        let mut fuel = Fuel::new(10_000);
        // Same valid IR: accepted.
        assert_eq!(
            compare(&make(CanonValueId(0)), &make(CanonValueId(0)), &mut fuel),
            SimResult::Accepted
        );
        // Handler returning v1 (defined inside b0, NOT at entry of b0!) must fail operand match!
        assert!(matches!(
            compare(&make(CanonValueId(1)), &make(CanonValueId(1)), &mut fuel),
            SimResult::Rejected(r) if &*r.kind == "operand"
        ));
    }

    #[test]
    fn extra_unreachable_vs_reachable_block_and_phi_on_one_side() {
        // Phi on one side only: R has `p = phi(v0, v0)` (simulated as `p_r` on one side) and L uses `v0` directly.
        let l = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(1),
                    },
                ),
                blk(
                    vec![],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                ),
            ],
            1,
        );
        let mut r_join = blk(
            vec![],
            CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(1)))),
        );
        r_join.phis.push(CanonPhi {
            dst: CanonValueId(1),
            args: vec![
                CanonOperand::Val(CanonValueId(0)),
                CanonOperand::Val(CanonValueId(0)),
            ],
        });
        let r = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::If {
                        pred: CanonPred::Int(Cond::Eq),
                        lhs: CanonOperand::Val(CanonValueId(0)),
                        rhs: CanonOperand::Const(CanonConst::I32(0)),
                        then_: CanonBlockId(1),
                        else_: CanonBlockId(1),
                    },
                ),
                r_join,
            ],
            2,
        );
        let mut fuel = Fuel::new(10_000);
        assert_eq!(compare(&l, &r, &mut fuel), SimResult::Accepted);

        // An extra unreachable block on L does not break §4 coverage (only reachable blocks count).
        let mut l_unreach = l.clone();
        l_unreach.blocks.push(blk(
            vec![],
            CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(99)))),
        ));
        l_unreach.rebuild_indices();
        assert_eq!(compare(&l_unreach, &r, &mut fuel), SimResult::Accepted);

        // Extra reachable block on L (via an extra branch arm returning a different value) is rejected.
        let mut cases_extra = BTreeMap::new();
        cases_extra.insert(1, CanonBlockId(1));
        cases_extra.insert(2, CanonBlockId(2));
        let l_extra = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::Switch {
                        key: CanonOperand::Val(CanonValueId(0)),
                        cases: cases_extra,
                        default: CanonBlockId(1),
                    },
                ),
                blk(
                    vec![],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                ),
                blk(
                    vec![],
                    CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(42)))),
                ),
            ],
            1,
        );
        let mut cases_base = BTreeMap::new();
        cases_base.insert(1, CanonBlockId(1));
        let r_base = ir_of(
            vec![CanonValueId(0)],
            vec![
                blk(
                    vec![],
                    CanonTerm::Switch {
                        key: CanonOperand::Val(CanonValueId(0)),
                        cases: cases_base,
                        default: CanonBlockId(1),
                    },
                ),
                blk(
                    vec![],
                    CanonTerm::Return(Some(CanonOperand::Val(CanonValueId(0)))),
                ),
            ],
            1,
        );
        assert!(matches!(
            compare(&l_extra, &r_base, &mut fuel),
            SimResult::Rejected(_)
        ));
        // Symmetrically, missing reachable block on L (present in R) is rejected.
        assert!(matches!(
            compare(&r_base, &l_extra, &mut fuel),
            SimResult::Rejected(_)
        ));
    }

    #[test]
    fn large_try_chain_is_fast_and_fuel_bounded() {
        // Regression test: a 300-block CheckCast chain inside a try block previously took O(B^3)
        // unfueled dominator walks. With O(1) DFS tin/tout timestamps and fueled transfer, it
        // accepts quickly with ample fuel and trips `SimResult::Budget` on small fuel.
        let n = 300usize;
        let handler_id = CanonBlockId(n as u32 + 1);
        let mut blocks = Vec::with_capacity(n + 2);
        let mut prev_v = CanonValueId(0);
        for i in 0..n {
            let dst = CanonValueId((i + 1) as u32);
            let mut b = blk(
                vec![CanonInst {
                    op: CanonOp::CheckCast {
                        dst,
                        obj: CanonOperand::Val(prev_v),
                        ty: dexrs_model::TypeId(1),
                    },
                    prov: CanonProv::Static("c"),
                }],
                CanonTerm::Goto(CanonBlockId((i + 1) as u32)),
            );
            b.catches.push(CanonCatch {
                ty: None,
                handler: handler_id,
            });
            blocks.push(b);
            prev_v = dst;
        }
        blocks.push(blk(
            vec![],
            CanonTerm::Return(Some(CanonOperand::Val(prev_v))),
        ));
        let mut handler = blk(
            vec![],
            CanonTerm::Return(Some(CanonOperand::Const(CanonConst::I32(0)))),
        );
        handler.exception = Some(CanonValueId((n + 1) as u32));
        blocks.push(handler);

        let ir = ir_of(vec![CanonValueId(0)], blocks, n + 2);

        let mut tight_fuel = Fuel::new(500);
        assert_eq!(compare(&ir, &ir, &mut tight_fuel), SimResult::Budget);

        let mut ample_fuel = Fuel::new(20_000_000);
        assert_eq!(compare(&ir, &ir, &mut ample_fuel), SimResult::Accepted);
    }
}
