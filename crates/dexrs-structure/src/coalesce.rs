//! Out of SSA, step 6 of `docs/STRUCTURE.md` §2: which values share one variable.
//!
//! Every value that may print as a variable is an *item*, and so is every local copy of
//! `docs/TYPES.md` §3.1a (a debug local that binds a value another local owns). Items
//! join groups by union-find, in a fixed order: first the values one debug local owns
//! (with its copies), then each phi with its arguments. A union is made only when the two
//! groups' live ranges do not interfere, their source types are equal, their debug names
//! agree and at most one of them holds a parameter. Captured values (arguments of an
//! `invoke-custom` or of a local, anonymous or lambda class's constructor), exception
//! values, `this` and values with no single definition never join a group, so a captured
//! value stays effectively final.
//!
//! Interference is decided on the IR's control-flow graph with SSA liveness: two items
//! interfere when one is live after the other's definition. Within a group, only the
//! edges of its dominance forest need checking (Budimlić et al., "Fast copy coalescing
//! and live-range identification", PLDI 2002): an item interferes with a group exactly
//! when it interferes with the nearest member dominating it, so a union walks the two
//! member lists once, merged in dominator-tree preorder. A single item joining a group
//! (by far the most common union) is checked in place instead: against the nearest
//! member dominating it, found by a binary search and a walk up the forest, and against
//! the members it becomes the nearest dominator of, so one union costs about the
//! logarithm of the group's size rather than its size.
//!
//! Liveness follows `docs/IR.md` §2: an exception edge from block `B` carries `B`'s
//! entry state, so what a handler needs is live at `B`'s entry, and a handler phi's
//! argument is read there. A handler phi joins a group only together with all its
//! arguments, so its exception-edge copies (placed before `B`'s first statement) never
//! write a shared variable.
//!
//! The work is bounded and charged after every union: liveness takes one bit per
//! candidate and block in a few sets, and a method past [`MAX_LIVE_WORDS`] words per set
//! keeps one variable per value; a group has at most [`MAX_GROUP`] members.
//!
//! The liveness and the groups' dominance forests stay with the result
//! ([`Vars::live_member_after`]): `finally` recovery asks whether a value a handler
//! assigns would overwrite a variable that is still read on the normal path.

use std::collections::{BTreeMap, HashMap};

use dexrs_ast::JType;
use dexrs_ir::{BlockId, EdgeKind, InvokeTarget, LocalRangeId, Op, ValueId, VarName};
use dexrs_model::{AccessFlags, Enclosing, StringId, TypeId};
use dexrs_types::{UseAt, UseSite};

use crate::cx::{Cx, Special};
use crate::error::Result;
use crate::ledger::Removal;

/// The most bitset words one liveness set of a method may take (blocks times candidates
/// over 64): beyond it, coalescing is skipped and every value keeps its own variable.
pub(crate) const MAX_LIVE_WORDS: usize = 1 << 19;

/// The most items one group holds.
pub(crate) const MAX_GROUP: usize = 4096;

const NONE: u32 = u32::MAX;

// Positions inside a block, scaled so that every kind of point has its own slot:
// parameters, phis, the reads of exception-edge copies at the block's entry, local copies
// emitted before instruction `k`, instruction `k`, and the terminator after the last one.
const POS_PARAM: i64 = -16;
const POS_PHI: i64 = -8;
const POS_ENTRY_USE: i64 = -4;

const fn pos_inst(k: usize) -> i64 {
    4 * k as i64
}

const fn pos_copy(k: usize) -> i64 {
    4 * k as i64 - 2
}

/// Which values and local copies share a variable.
#[derive(Debug, Default)]
pub(crate) struct Vars {
    /// Per item (the values, then the local copies): its group, [`NONE`] when it is
    /// alone.
    group: Vec<u32>,
    /// The groups of two items or more.
    pub groups: Vec<Group>,
    /// Per value: a constant printed once, as an assignment to its group's variable, and
    /// read through it at every use.
    pub const_var: Vec<bool>,
    /// The local copies emitted in each block: the index of the instruction they precede
    /// (the block's length: before its terminator) and the copy, in that order.
    pub copy_at: BTreeMap<BlockId, Vec<(usize, usize)>>,
    /// The number of values (items past it are local copies).
    values: usize,
    /// Whether the method was too large to coalesce.
    pub skipped: bool,
    /// The liveness and definition points behind the groups, when there are any.
    facts: Option<Facts>,
}

/// What coalescing knew when it formed the groups, kept for later questions about them.
#[derive(Debug)]
struct Facts {
    live: Live,
    /// Per value: its definition point.
    defs: Vec<Item>,
    /// Per group: for each of its values (by position in [`Group::values`]), the
    /// position of the nearest value of the group whose definition dominates it, [`NONE`]
    /// for none.
    forest: Vec<Vec<u32>>,
}

/// A group of items that print as one variable.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    /// The values, in dominator-tree preorder of their definitions.
    pub values: Vec<ValueId>,
    /// The debug name the group prints with, if any.
    pub name: Option<StringId>,
    /// The source type of every member.
    pub ty: JType,
}

impl Vars {
    /// The group of value `v`, when it shares a variable.
    pub fn of_value(&self, v: ValueId) -> Option<u32> {
        self.group.get(v.index()).copied().filter(|&g| g != NONE)
    }

    /// The group of local copy `k`, when it shares a variable.
    pub fn of_copy(&self, k: usize) -> Option<u32> {
        self.group
            .get(self.values + k)
            .copied()
            .filter(|&g| g != NONE)
    }

    /// The group `g`.
    pub fn group(&self, g: u32) -> Option<&Group> {
        self.groups.get(g as usize)
    }

    /// Whether values `a` and `b` print as the same variable.
    pub fn same(&self, a: ValueId, b: ValueId) -> bool {
        a == b
            || self
                .of_value(a)
                .is_some_and(|g| self.of_value(b) == Some(g))
    }

    /// Whether constant `v` is read through its group's variable.
    pub fn is_const_var(&self, v: ValueId) -> bool {
        self.const_var.get(v.index()).copied().unwrap_or(false)
    }

    /// Whether a value of group `group` is live just after the definition of value `def`,
    /// which is not one of them, other than one `skip` accepts: whether assigning the
    /// group's variable at `def`'s definition would overwrite a value still to be read.
    /// The group's values do not interfere, so the only one that can be live there is the
    /// nearest one whose definition dominates `def`'s: a binary search in the group's
    /// preorder and a walk up its dominance forest find it. `true` when nothing is known
    /// about `def`. Adds the steps taken to `work`.
    pub fn live_member_after(
        &self,
        ir: &dexrs_ir::MethodIr,
        group: u32,
        def: ValueId,
        skip: &dyn Fn(ValueId) -> bool,
        work: &mut u64,
    ) -> bool {
        let (Some(facts), Some(members)) = (&self.facts, self.groups.get(group as usize)) else {
            return true;
        };
        let (Some(at_def), Some(forest)) = (
            facts.defs.get(def.index()),
            facts.forest.get(group as usize),
        ) else {
            return true;
        };
        if at_def.pre == NONE {
            return true;
        }
        let key = |v: ValueId| {
            facts
                .defs
                .get(v.index())
                .map_or((u32::MAX, i64::MAX), |i| (i.pre, i.pos))
        };
        let values = &members.values;
        let after = values.partition_point(|&v| key(v) <= (at_def.pre, at_def.pos));
        *work += u64::from(usize::BITS - values.len().leading_zeros()) + 1;
        let mut next = after.checked_sub(1);
        while let Some(pos) = next {
            *work += 1;
            let (Some(&member), Some(at_member)) = (
                values.get(pos),
                values.get(pos).and_then(|v| facts.defs.get(v.index())),
            ) else {
                return true;
            };
            match Union::dominates(at_member, at_def) {
                // A member at the same point (another phi of the block) counts too.
                Some(true) | None if member != def => {
                    return !skip(member) && live_after(&facts.live, ir, at_member, at_def);
                }
                _ => {
                    next = forest
                        .get(pos)
                        .copied()
                        .filter(|&p| p != NONE)
                        .map(|p| p as usize);
                }
            }
        }
        false
    }
}

/// What the union step knows about one item.
#[derive(Clone, Debug)]
struct Item {
    block: BlockId,
    pos: i64,
    /// The dominator-tree preorder number of `block`.
    pre: u32,
    /// The last preorder number in `block`'s dominator subtree.
    last: u32,
    name: Option<StringId>,
    param: bool,
    /// May join a group at all.
    ok: bool,
    /// The candidate index for liveness, [`NONE`] for a local copy.
    cand: u32,
    /// For a local copy, the value it copies; [`NONE`] for a value.
    copy_of: u32,
}

#[derive(Debug)]
struct Live {
    words: usize,
    /// Per block, the candidates live at its end.
    outs: Vec<u64>,
    /// Per block, the candidates live at its start.
    ins: Vec<u64>,
    /// The last use of each candidate in each block (position), for reads after a
    /// definition in the same block.
    last_use: HashMap<(u32, u32), i64>,
}

impl Live {
    fn bit(set: &[u64], words: usize, b: usize, c: u32) -> bool {
        let w = b * words + (c as usize >> 6);
        set.get(w).is_some_and(|x| x >> (c & 63) & 1 == 1)
    }
}

struct Union<'v> {
    items: &'v [Item],
    parent: Vec<u32>,
    members: Vec<Vec<u32>>,
    name: Vec<Option<StringId>>,
    param: Vec<bool>,
    ty: Vec<Option<JType>>,
    live: &'v Live,
    ir: &'v dexrs_ir::MethodIr,
    work: u64,
    /// Per item: the nearest member of its group whose definition dominates its own (its
    /// parent in the group's dominance forest), [`NONE`] for a root.
    up: Vec<u32>,
}

/// Whether value item `p` is live just after item `d`'s definition.
fn live_after(live: &Live, ir: &dexrs_ir::MethodIr, p: &Item, d: &Item) -> bool {
    if p.cand == NONE {
        return false;
    }
    let b = d.block.index();
    if live
        .last_use
        .get(&(p.cand, d.block.0))
        .is_some_and(|&u| u > d.pos)
    {
        return true;
    }
    if Live::bit(&live.outs, live.words, b, p.cand) {
        return true;
    }
    // Before the block's first instruction an exception may still leave the block with
    // its entry state: what its handlers need is live there too.
    if d.pos < 0 {
        if let Some(block) = ir.block(d.block) {
            for s in block.succs.iter().filter(|s| s.edge.is_catch()) {
                if Live::bit(&live.ins, live.words, s.block.index(), p.cand) {
                    return true;
                }
            }
        }
    }
    false
}

impl Union<'_> {
    fn find(&mut self, mut x: u32) -> u32 {
        let mut root = x;
        let mut steps = 0;
        while let Some(&p) = self.parent.get(root as usize) {
            if p == root || steps > self.parent.len() {
                break;
            }
            root = p;
            steps += 1;
        }
        while let Some(&p) = self.parent.get(x as usize) {
            if p == root || p == x {
                break;
            }
            if let Some(slot) = self.parent.get_mut(x as usize) {
                *slot = root;
            }
            x = p;
        }
        self.work += steps as u64 + 1;
        root
    }

    fn item(&self, x: u32) -> Option<&Item> {
        self.items.get(x as usize)
    }

    /// Whether item `a`'s definition dominates item `b`'s; `None` when they are at the
    /// same point (two phis of a block, two parameters), which counts as interference.
    fn dominates(a: &Item, b: &Item) -> Option<bool> {
        if a.block == b.block {
            return match a.pos.cmp(&b.pos) {
                core::cmp::Ordering::Less => Some(true),
                core::cmp::Ordering::Equal => None,
                core::cmp::Ordering::Greater => Some(false),
            };
        }
        Some(a.pre <= b.pre && b.pre <= a.last)
    }

    /// Whether item `p` (a value) is live after item `d`'s definition.
    fn live_after(&self, p: &Item, d: &Item) -> bool {
        live_after(self.live, self.ir, p, d)
    }

    fn key(&self, x: u32) -> (u32, i64) {
        self.items
            .get(x as usize)
            .map_or((u32::MAX, i64::MAX), |i| (i.pre, i.pos))
    }

    /// Whether item `x`, alone in its group, can join the group whose members are
    /// `root`'s: where it goes in the member list, its parent in the dominance forest and
    /// the members whose parent it becomes. Only the forest edges that change need
    /// checking: from the nearest member dominating `x` to `x`, and from `x` to the first
    /// member of each subtree below it (whose parent was that same member).
    fn insertion(&mut self, root: u32, x: u32) -> Option<(usize, u32, Vec<u32>)> {
        let items = self.items;
        let xi = items.get(x as usize)?;
        let list = self.members.get(root as usize)?;
        let xk = (xi.pre, xi.pos);
        // Items arrive in preorder most of the time: then x goes last.
        let at = match list.last() {
            Some(&l) if self.key(l) < xk => list.len(),
            _ => {
                self.work += u64::from(usize::BITS - list.len().leading_zeros());
                list.partition_point(|&m| self.key(m) < xk)
            }
        };
        // A member defined at the same point interferes.
        if list.get(at).is_some_and(|&m| self.key(m) == xk) {
            return None;
        }
        let mut parent = NONE;
        let mut j = at.checked_sub(1).and_then(|j| list.get(j)).copied();
        while let Some(m) = j {
            self.work += 1;
            let mi = items.get(m as usize)?;
            match Self::dominates(mi, xi) {
                None => return None,
                Some(true) => {
                    parent = m;
                    break;
                }
                Some(false) => j = self.up.get(m as usize).copied().filter(|&p| p != NONE),
            }
        }
        if let Some(pi) = items.get(parent as usize) {
            if xi.copy_of != parent && self.live_after(pi, xi) {
                return None;
            }
        }
        // The members x dominates form the run of keys up to the end of its subtree; the
        // first of each of their subtrees takes x as its parent.
        let end = (xi.last, i64::MAX);
        let mut tops = Vec::new();
        let mut k = at;
        while let Some(&y) = list.get(k) {
            if self.key(y) > end {
                break;
            }
            self.work += u64::from(usize::BITS - list.len().leading_zeros()) + 1;
            let yi = items.get(y as usize)?;
            if yi.copy_of != x && self.live_after(xi, yi) {
                return None;
            }
            tops.push(y);
            let past = (yi.last, i64::MAX);
            k = list.partition_point(|&m| self.key(m) <= past).max(k + 1);
        }
        Some((at, parent, tops))
    }

    /// The members of `a` and `b` merged in preorder, when they do not interfere.
    fn merged_if_free(&mut self, first: u32, second: u32) -> Option<Vec<u32>> {
        let ma = self.members.get(first as usize)?;
        let mb = self.members.get(second as usize)?;
        let key = |item: &u32| {
            self.items
                .get(*item as usize)
                .map_or((u32::MAX, i64::MAX), |it| (it.pre, it.pos))
        };
        let mut out = Vec::with_capacity(ma.len() + mb.len());
        let (mut ia, mut ib) = (0, 0);
        while ia < ma.len() || ib < mb.len() {
            let take_a = match (ma.get(ia), mb.get(ib)) {
                (Some(left), Some(right)) => key(left) <= key(right),
                (Some(_), None) => true,
                _ => false,
            };
            if take_a {
                out.extend(ma.get(ia).copied());
                ia += 1;
            } else {
                out.extend(mb.get(ib).copied());
                ib += 1;
            }
        }
        self.work += out.len() as u64;
        self.free(&out)?;
        Some(out)
    }

    /// Whether the items of `list` (in preorder of their definitions) can share one
    /// variable: no item is live after the definition of an item its definition
    /// dominates, checked along the edges of their dominance forest. On success the
    /// forest is recorded in `up`.
    fn free(&mut self, list: &[u32]) -> Option<()> {
        let items = self.items;
        let mut stack: Vec<u32> = Vec::new();
        let mut parents: Vec<u32> = Vec::with_capacity(list.len());
        for &m in list {
            let mi = items.get(m as usize)?;
            while let Some(&t) = stack.last() {
                let ti = items.get(t as usize)?;
                match Self::dominates(ti, mi) {
                    None => return None,
                    Some(true) => break,
                    Some(false) => {
                        stack.pop();
                    }
                }
            }
            let parent = stack.last().copied().unwrap_or(NONE);
            if let Some(ti) = items.get(parent as usize) {
                // A copy of the value its variable already holds overwrites nothing.
                if mi.copy_of != parent && self.live_after(ti, mi) {
                    return None;
                }
            }
            self.work += 1;
            stack.push(m);
            parents.push(parent);
        }
        for (&m, p) in list.iter().zip(parents) {
            if let Some(slot) = self.up.get_mut(m as usize) {
                *slot = p;
            }
        }
        Some(())
    }

    /// Joins the groups of items `a` and `b` when the rules allow it. A phi web (`web`)
    /// joins a parameter's group only under the parameter's own debug name: without
    /// one, assigning the parameter would replace a conditional expression.
    fn union(&mut self, a: u32, b: u32, web: bool) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return true;
        }
        let (ia, ib) = (ra as usize, rb as usize);
        let ok = |x: u32, s: &Self| s.item(x).is_some_and(|i| i.ok);
        if !ok(a, self) || !ok(b, self) {
            return false;
        }
        let na = self.name.get(ia).copied().flatten();
        let nb = self.name.get(ib).copied().flatten();
        if na.is_some() && nb.is_some() && na != nb {
            return false;
        }
        let (pa, pb) = (
            self.param.get(ia) == Some(&true),
            self.param.get(ib) == Some(&true),
        );
        if pa && pb {
            return false;
        }
        if web && (pa || pb) && (na.is_none() || na != nb) {
            return false;
        }
        let (ta, tb) = (self.ty.get(ia), self.ty.get(ib));
        match (ta, tb) {
            (Some(Some(x)), Some(Some(y))) if x == y => {}
            _ => return false,
        }
        let (la, lb) = (
            self.members.get(ia).map_or(0, Vec::len),
            self.members.get(ib).map_or(0, Vec::len),
        );
        if la + lb > MAX_GROUP {
            return false;
        }
        // One item joining a group is checked in place; two groups are merged whole.
        let single = match (la, lb) {
            (1, _) => self
                .members
                .get(ia)
                .and_then(|m| m.first())
                .map(|&x| (rb, x)),
            (_, 1) => self
                .members
                .get(ib)
                .and_then(|m| m.first())
                .map(|&x| (ra, x)),
            _ => None,
        };
        let merged = if let Some((big, x)) = single {
            let Some((at, parent, tops)) = self.insertion(big, x) else {
                return false;
            };
            let mut list = self
                .members
                .get_mut(big as usize)
                .map(std::mem::take)
                .unwrap_or_default();
            list.insert(at.min(list.len()), x);
            if let Some(slot) = self.up.get_mut(x as usize) {
                *slot = parent;
            }
            for y in tops {
                if let Some(slot) = self.up.get_mut(y as usize) {
                    *slot = x;
                }
            }
            list
        } else {
            let Some(merged) = self.merged_if_free(ra, rb) else {
                return false;
            };
            merged
        };
        let (root, other) = (ra.min(rb), ra.max(rb));
        if let Some(p) = self.parent.get_mut(other as usize) {
            *p = root;
        }
        if let Some(m) = self.members.get_mut(other as usize) {
            m.clear();
        }
        if let Some(m) = self.members.get_mut(root as usize) {
            *m = merged;
        }
        let name = na.or(nb);
        let param = self.param.get(ia) == Some(&true) || self.param.get(ib) == Some(&true);
        if let Some(n) = self.name.get_mut(root as usize) {
            *n = name;
        }
        if let Some(p) = self.param.get_mut(root as usize) {
            *p = param;
        }
        true
    }

    /// Joins `a` with every item of `rest` at once, or with none of them.
    fn union_all(&mut self, a: u32, rest: &[u32]) -> bool {
        let mut roots: Vec<u32> = Vec::with_capacity(rest.len() + 1);
        for &x in std::iter::once(&a).chain(rest) {
            if !self.item(x).is_some_and(|i| i.ok) {
                return false;
            }
            let r = self.find(x);
            if !roots.contains(&r) {
                roots.push(r);
            }
        }
        if roots.len() < 2 {
            return true;
        }
        let mut name = None;
        let mut params = 0;
        let mut size = 0;
        let ty = roots
            .first()
            .and_then(|&r| self.ty.get(r as usize))
            .cloned()
            .flatten();
        for &r in &roots {
            let n = self.name.get(r as usize).copied().flatten();
            if n.is_some() && name.is_some() && n != name {
                return false;
            }
            name = name.or(n);
            params += usize::from(self.param.get(r as usize) == Some(&true));
            size += self.members.get(r as usize).map_or(0, Vec::len);
            if ty.is_none() || self.ty.get(r as usize).cloned().flatten() != ty {
                return false;
            }
        }
        if params > 1 || size > MAX_GROUP {
            return false;
        }
        // Merge the member lists two at a time into a scratch root, checking the whole.
        let mut all: Vec<u32> = Vec::with_capacity(size);
        for &r in &roots {
            all.extend(self.members.get(r as usize).map_or(&[][..], Vec::as_slice));
        }
        all.sort_by_key(|&x| {
            self.item(x)
                .map_or((u32::MAX, i64::MAX), |i| (i.pre, i.pos))
        });
        self.work += all.len() as u64 * 2;
        if self.free(&all).is_none() {
            return false;
        }
        let root = roots.iter().copied().min().unwrap_or(a);
        for &r in &roots {
            if r != root {
                if let Some(p) = self.parent.get_mut(r as usize) {
                    *p = root;
                }
                if let Some(m) = self.members.get_mut(r as usize) {
                    m.clear();
                }
            }
        }
        if let Some(m) = self.members.get_mut(root as usize) {
            *m = all;
        }
        if let Some(n) = self.name.get_mut(root as usize) {
            *n = name;
        }
        if let Some(p) = self.param.get_mut(root as usize) {
            *p = params == 1;
        }
        true
    }
}

/// Decides the variables of a method.
pub(crate) fn coalesce(cx: &mut Cx<'_, '_>) -> Result<Vars> {
    let ir = cx.ir;
    let n = ir.values.len();
    let copies = cx.table.copies();
    let total = n + copies.len();
    cx.charge(total as u64 + ir.insts.len() as u64 + ir.blocks.len() as u64)?;
    let mut vars = Vars {
        group: vec![NONE; total],
        groups: Vec::new(),
        const_var: vec![false; n],
        copy_at: BTreeMap::new(),
        values: n,
        skipped: false,
        facts: None,
    };
    // Where each local copy is emitted.
    let starts: Vec<(dexrs_model::CodeUnit, BlockId)> = ir
        .block_ids()
        .filter_map(|b| ir.block(b).map(|x| (x.start, b)))
        .collect();
    let mut copy_pos: Vec<Option<(BlockId, usize)>> = Vec::with_capacity(copies.len());
    let named = |l: LocalRangeId| match ir.local(l).map(|r| r.name) {
        Some(VarName::Named(s)) => Some(s),
        _ => None,
    };
    for (k, c) in copies.iter().enumerate() {
        // A range without a name shows nothing, and one of the owner's own name is the
        // owner's variable under that name (d8 splits a parameter's range at handlers):
        // neither is a copy to print.
        let own = named(c.local);
        let shown = own.is_some() && cx.table.owner(c.value).and_then(named) != own;
        let p = if shown {
            copy_position(ir, &starts, c.at)
        } else {
            None
        };
        if let Some((b, idx)) = p {
            vars.copy_at.entry(b).or_default().push((idx, k));
        }
        copy_pos.push(p);
    }
    for list in vars.copy_at.values_mut() {
        list.sort_unstable();
    }
    // Definitions.
    let mut items: Vec<Item> = vec![
        Item {
            block: ir.entry,
            pos: 0,
            pre: NONE,
            last: 0,
            name: None,
            param: false,
            ok: false,
            cand: NONE,
            copy_of: NONE,
        };
        total
    ];
    let intervals: Vec<Option<(u32, u32)>> =
        ir.block_ids().map(|b| cx.dom.dfs_interval(b)).collect();
    let interval = |b: BlockId| intervals.get(b.index()).copied().flatten();
    let set_def = |items: &mut Vec<Item>, v: ValueId, b: BlockId, pos: i64| {
        if let (Some(it), Some((pre, last))) = (items.get_mut(v.index()), interval(b)) {
            it.block = b;
            it.pos = pos;
            it.pre = pre;
            it.last = last;
            it.ok = true;
        }
    };
    for &p in &ir.params {
        set_def(&mut items, p, ir.entry, POS_PARAM);
        if let Some(it) = items.get_mut(p.index()) {
            it.param = true;
        }
    }
    let mut feeds_phi = vec![false; n];
    let mut inits_of: HashMap<ValueId, u32> = HashMap::new();
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        for (k, &i) in block.insts.iter().enumerate() {
            let Some(inst) = ir.inst(i) else { continue };
            if let Op::Phi { dst, args } = inst.op {
                set_def(&mut items, dst, b, POS_PHI);
                for a in ir.operands_of(args) {
                    if let Some(f) = feeds_phi.get_mut(a.index()) {
                        *f = true;
                    }
                }
                continue;
            }
            if let Special::NewInit(v) = cx.special(i) {
                *inits_of.entry(v).or_default() += 1;
                set_def(&mut items, v, b, pos_inst(k));
            }
            if let Some(d) = inst.op.dst() {
                if !matches!(inst.op, Op::NewInstance { .. }) {
                    set_def(&mut items, d, b, pos_inst(k));
                }
            }
        }
    }
    // Exclusions.
    let captured = captured_values(cx)?;
    for (k, inst) in ir.insts.iter().enumerate() {
        let Some(i) = dexrs_ir::InstId::from_index(k) else {
            continue;
        };
        let Some(d) = inst.op.dst() else { continue };
        let exclude = match inst.op {
            Op::Exception { .. } => true,
            Op::NewInstance { .. } => inits_of.get(&d).copied().unwrap_or(0) != 1,
            Op::Const { .. } => !feeds_phi.get(d.index()).copied().unwrap_or(false),
            _ => {
                cx.special(i) == Special::Transparent
                    || matches!(
                        cx.ledger.removed.get(k).copied().flatten(),
                        Some(r) if r != Removal::ErasureCast
                    )
            }
        };
        if exclude {
            if let Some(it) = items.get_mut(d.index()) {
                it.ok = false;
            }
        }
    }
    if let Some(t) = cx.this {
        if let Some(it) = items.get_mut(t.index()) {
            it.ok = false;
        }
    }
    for v in captured {
        if let Some(it) = items.get_mut(v.index()) {
            it.ok = false;
        }
    }
    // The arguments of `super(..)`/`this(..)` are expressions (`docs/STRUCTURE.md` §1):
    // nothing they are computed from is assigned to a variable before the call.
    for v in ctor_arguments(cx)? {
        if let Some(it) = items.get_mut(v.index()) {
            it.ok = false;
        }
    }
    // Names: a value's owner, a copy's local.
    let name_of = |l: LocalRangeId| match ir.local(l).map(|r| r.name) {
        Some(VarName::Named(s)) => Some(s),
        _ => None,
    };
    for (v, it) in items.iter_mut().enumerate().take(n) {
        if let Some(vid) = ValueId::from_index(v) {
            it.name = cx.table.owner(vid).and_then(name_of);
        }
    }
    for (k, c) in copies.iter().enumerate() {
        let Some(it) = items.get_mut(n + k) else {
            continue;
        };
        let pos = copy_pos.get(k).copied().flatten();
        if let (Some((b, idx)), Some((pre, last))) = (pos, pos.and_then(|(b, _)| interval(b))) {
            it.block = b;
            it.pos = pos_copy(idx);
            it.pre = pre;
            it.last = last;
            it.ok = true;
            it.name = name_of(c.local);
            it.copy_of = c.value.0;
        }
    }
    // Candidates for liveness: the values that may join a group.
    let mut cands = 0u32;
    for it in items.iter_mut().take(n) {
        if it.ok {
            it.cand = cands;
            cands += 1;
        }
    }
    let words = (cands as usize).div_ceil(64).max(1);
    if cands == 0 || ir.blocks.len().saturating_mul(words) > MAX_LIVE_WORDS {
        vars.skipped = cands > 0;
        return Ok(vars);
    }
    // Types: a constant's is the type of all its uses, when they agree.
    let mut ty: Vec<Option<JType>> = vec![None; total];
    let const_ty = const_use_types(cx, &items)?;
    for (v, it) in items.iter().enumerate().take(n) {
        if !it.ok {
            continue;
        }
        let Some(vid) = ValueId::from_index(v) else {
            continue;
        };
        let is_const = ir
            .value(vid)
            .and_then(|x| x.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| matches!(i.op, Op::Const { .. }));
        let t = if is_const {
            const_ty.get(&vid).cloned().flatten()
        } else {
            Some(cx.conv.jtype(cx.ty(vid)))
        };
        if let Some(slot) = ty.get_mut(v) {
            *slot = t;
        }
    }
    for (k, c) in copies.iter().enumerate() {
        let t = match &c.ty {
            Some(t) => cx.conv.jtype(t),
            None => cx.conv.jtype(cx.ty(c.value)),
        };
        if let Some(slot) = ty.get_mut(n + k) {
            *slot = Some(t);
        }
    }
    cx.settle()?;
    let live = liveness(cx, &items, words, &copy_pos)?;
    // Unions.
    let mut un = Union {
        items: &items,
        parent: (0..total as u32).collect(),
        members: (0..total as u32).map(|x| vec![x]).collect(),
        name: items.iter().map(|i| i.name).collect(),
        param: items.iter().map(|i| i.param).collect(),
        ty,
        live: &live,
        ir,
        work: 0,
        up: vec![NONE; total],
    };
    // 1. What one debug local owns, with its copies, in preorder.
    // Ranges of one name are one source variable as far as their live ranges allow
    // (d8 splits a parameter's range around handlers, kotlinc reuses `$result`).
    // A range without a name (kotlinc's and R8's synthetic ones) names nothing: its
    // values join only through phis.
    let key = |l: LocalRangeId| match ir.local(l).map(|r| r.name) {
        Some(VarName::Named(s)) => Some(s.0),
        _ => None,
    };
    let mut by_local: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (v, it) in items.iter().enumerate().take(n) {
        if !it.ok {
            continue;
        }
        if let Some(k) = ValueId::from_index(v)
            .and_then(|vid| cx.table.owner(vid))
            .and_then(key)
        {
            by_local.entry(k).or_default().push(v as u32);
        }
    }
    for (k, c) in copies.iter().enumerate() {
        if items.get(n + k).is_some_and(|i| i.ok) {
            if let Some(key) = key(c.local) {
                by_local.entry(key).or_default().push((n + k) as u32);
            }
        }
    }
    for list in by_local.values_mut() {
        list.sort_by_key(|&x| {
            items
                .get(x as usize)
                .map_or((u32::MAX, 0), |i| (i.pre, i.pos))
        });
        if let Some((&first, rest)) = list.split_first() {
            for &x in rest {
                un.union(first, x, false);
                cx.charge(un.work)?;
                un.work = 0;
            }
        }
    }
    // 2. Phi webs, in block order; a handler phi with all its arguments or none.
    let single_use = single_phi_uses(cx);
    let is_const = |a: u32| {
        ValueId::from_index(a as usize)
            .and_then(|v| ir.value(v))
            .and_then(|x| x.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| matches!(i.op, Op::Const { .. }))
    };
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        let handler = block.preds.iter().any(|p| p.edge.is_catch());
        for &i in &block.insts {
            let Some(inst) = ir.inst(i) else { continue };
            let Op::Phi { dst, args } = inst.op else {
                break;
            };
            let args: Vec<u32> = ir
                .operands_of(args)
                .iter()
                .filter(|&&a| a != dst)
                .map(|a| a.0)
                .collect();
            if handler {
                un.union_all(dst.0, &args);
            } else {
                for a in args {
                    // A value only this phi reads is inlined into its copy instead
                    // (`i = i + 1`, or one arm of a conditional expression); a constant
                    // joins, so that the edges it comes in on carry no copy.
                    if single_use.get(a as usize).copied().unwrap_or(false) {
                        continue;
                    }
                    // A constant joins only the variable of the debug local it is bound
                    // to (step 1): d8 shares one constant between unrelated phis.
                    if is_const(a) {
                        continue;
                    }
                    un.union(dst.0, a, true);
                    cx.charge(un.work)?;
                    un.work = 0;
                }
            }
            cx.charge(un.work + 1)?;
            un.work = 0;
        }
    }
    // The groups of two items or more.
    let mut gid: HashMap<u32, u32> = HashMap::new();
    for x in 0..total as u32 {
        let r = un.find(x);
        if un.members.get(r as usize).map_or(0, Vec::len) < 2 {
            continue;
        }
        let next = gid.len() as u32;
        let g = *gid.entry(r).or_insert(next);
        if let Some(slot) = vars.group.get_mut(x as usize) {
            *slot = g;
        }
    }
    cx.charge(un.work + total as u64)?;
    let mut roots: Vec<(u32, u32)> = gid.iter().map(|(&r, &g)| (g, r)).collect();
    roots.sort_unstable();
    let mut forest: Vec<Vec<u32>> = Vec::with_capacity(roots.len());
    for (_, r) in roots {
        let members = un.members.get(r as usize).cloned().unwrap_or_default();
        let values: Vec<ValueId> = members
            .iter()
            .filter(|&&m| (m as usize) < n)
            .map(|&m| ValueId(m))
            .collect();
        let ty = un
            .ty
            .get(r as usize)
            .cloned()
            .flatten()
            .unwrap_or(JType::INT);
        forest.push(value_forest(&items, &values));
        vars.groups.push(Group {
            values,
            name: un.name.get(r as usize).copied().flatten(),
            ty,
        });
        for &m in &members {
            let Some(vid) = ValueId::from_index(m as usize).filter(|_| (m as usize) < n) else {
                continue;
            };
            let is_const = ir
                .value(vid)
                .and_then(|x| x.def.inst())
                .and_then(|i| ir.inst(i))
                .is_some_and(|i| matches!(i.op, Op::Const { .. }));
            if is_const {
                if let Some(c) = vars.const_var.get_mut(m as usize) {
                    *c = true;
                }
            }
        }
    }
    cx.charge(n as u64)?;
    if !vars.groups.is_empty() {
        items.truncate(n);
        vars.facts = Some(Facts {
            live,
            defs: items,
            forest,
        });
    }
    Ok(vars)
}

/// For each value of a group (in preorder), the position of the nearest one whose
/// definition dominates it, [`NONE`] for none.
fn value_forest(items: &[Item], values: &[ValueId]) -> Vec<u32> {
    let mut out = Vec::with_capacity(values.len());
    let mut stack: Vec<usize> = Vec::new();
    for (k, v) in values.iter().enumerate() {
        let Some(vi) = items.get(v.index()) else {
            out.push(NONE);
            continue;
        };
        while let Some(&t) = stack.last() {
            let ti = values.get(t).and_then(|x| items.get(x.index()));
            if ti.is_some_and(|ti| Union::dominates(ti, vi) == Some(true)) {
                break;
            }
            stack.pop();
        }
        out.push(stack.last().map_or(NONE, |&t| t as u32));
        stack.push(k);
    }
    out
}

/// Per value: a value other than a constant read exactly once, by a phi.
fn single_phi_uses(cx: &Cx<'_, '_>) -> Vec<bool> {
    let ir = cx.ir;
    let mut uses = vec![0u32; ir.values.len()];
    let mut by_phi = vec![false; ir.values.len()];
    for inst in &ir.insts {
        if let Op::Phi { args, .. } = inst.op {
            for a in ir.operands_of(args) {
                if let (Some(u), Some(p)) = (uses.get_mut(a.index()), by_phi.get_mut(a.index())) {
                    *u += 1;
                    *p = true;
                }
            }
        } else {
            for a in ir.uses_of(inst) {
                if let Some(u) = uses.get_mut(a.index()) {
                    *u += 2;
                }
            }
        }
    }
    for b in &ir.blocks {
        for a in b.term.uses().into_iter().flatten() {
            if let Some(u) = uses.get_mut(a.index()) {
                *u += 2;
            }
        }
    }
    for c in cx.table.copies() {
        if let Some(u) = uses.get_mut(c.value.index()) {
            *u += 2;
        }
    }
    let is_const = |v: usize| {
        ValueId::from_index(v)
            .and_then(|v| ir.value(v))
            .and_then(|x| x.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| matches!(i.op, Op::Const { .. }))
    };
    (0..ir.values.len())
        .map(|v| uses.get(v) == Some(&1) && by_phi.get(v) == Some(&true) && !is_const(v))
        .collect()
}

/// Where a local copy acquiring its value at `at` is emitted: the block covering `at`
/// and the first of its instructions (after phis and `Exception`) at or after `at`.
fn copy_position(
    ir: &dexrs_ir::MethodIr,
    starts: &[(dexrs_model::CodeUnit, BlockId)],
    at: dexrs_model::CodeUnit,
) -> Option<(BlockId, usize)> {
    let k = starts.partition_point(|&(s, _)| s <= at);
    let &(_, b) = starts.get(k.checked_sub(1)?)?;
    let block = ir.block(b)?;
    let mut idx = block.insts.len();
    for (j, &i) in block.insts.iter().enumerate() {
        let inst = ir.inst(i)?;
        if inst.op.is_phi() || inst.op.is_exception() {
            continue;
        }
        if inst.at >= at {
            idx = j;
            break;
        }
    }
    Some((b, idx))
}

/// The values a lambda, an anonymous or local class, or a d8 lambda class captures: the
/// arguments of an `invoke-custom` and of the constructor of such a class.
fn captured_values(cx: &mut Cx<'_, '_>) -> Result<Vec<ValueId>> {
    let ir = cx.ir;
    let symbols = cx.symbols();
    let mut out = Vec::new();
    let mut class_captures: HashMap<TypeId, bool> = HashMap::new();
    for inst in &ir.insts {
        let Op::Invoke { target, args, .. } = inst.op else {
            continue;
        };
        let capturing = match target {
            InvokeTarget::CallSite(_) => true,
            InvokeTarget::Method(m) if crate::cx::is_init(symbols, m) => {
                let Some(class) = symbols.get_method(m).map(|s| s.class) else {
                    continue;
                };
                *class_captures.entry(class).or_insert_with(|| {
                    cx.program.class_decl(class).is_some_and(|d| {
                        (d.nested
                            && (d.simple_name.is_none()
                                || matches!(d.enclosing, Enclosing::Method(_))))
                            || (d.class_access.contains(AccessFlags::SYNTHETIC)
                                && cx.program.class_id(class).is_some())
                    })
                })
            }
            // An extern names a framework method: never a capturing class's constructor.
            InvokeTarget::Method(_)
            | InvokeTarget::Polymorphic { .. }
            | InvokeTarget::Extern(_) => false,
        };
        if capturing {
            let ops = ir.operands_of(args);
            // A constructor's receiver is the new object, not a capture.
            let skip = usize::from(!matches!(target, InvokeTarget::CallSite(_)));
            out.extend(ops.iter().skip(skip).copied());
        }
    }
    cx.charge(ir.insts.len() as u64)?;
    Ok(out)
}

/// The values the arguments of a constructor's `super(..)`/`this(..)` call are computed
/// from: its operands, and transitively the operands of their definitions and the
/// arguments of their phis.
fn ctor_arguments(cx: &mut Cx<'_, '_>) -> Result<Vec<ValueId>> {
    let ir = cx.ir;
    let mut stack: Vec<ValueId> = Vec::new();
    for &i in &cx.ledger.ctor_insts {
        if let Some(inst) = ir.inst(i) {
            stack.extend(ir.uses_of(inst).skip(1));
        }
    }
    let mut seen = vec![false; ir.values.len()];
    let mut out = Vec::new();
    while let Some(v) = stack.pop() {
        cx.charge(1)?;
        if seen.get(v.index()) != Some(&false) || Some(v) == cx.this {
            continue;
        }
        if let Some(s) = seen.get_mut(v.index()) {
            *s = true;
        }
        out.push(v);
        match ir.value(v).map(|x| x.def) {
            Some(dexrs_ir::Def::Inst(i)) => {
                if let Some(inst) = ir.inst(i) {
                    stack.extend(ir.uses_of(inst));
                }
            }
            Some(dexrs_ir::Def::Phi(i)) => {
                if let Some(Op::Phi { args, .. }) = ir.inst(i).map(|x| x.op) {
                    stack.extend(ir.operands_of(args).iter().copied());
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// The source type every use of each constant that feeds a phi takes, `None` when its
/// uses disagree.
fn const_use_types(cx: &mut Cx<'_, '_>, items: &[Item]) -> Result<HashMap<ValueId, Option<JType>>> {
    let ir = cx.ir;
    let mut out: HashMap<ValueId, Option<JType>> = HashMap::new();
    let is_cand_const = |v: ValueId| {
        items.get(v.index()).is_some_and(|i| i.ok)
            && ir
                .value(v)
                .and_then(|x| x.def.inst())
                .and_then(|i| ir.inst(i))
                .is_some_and(|i| matches!(i.op, Op::Const { .. }))
    };
    let note =
        |cx: &Cx<'_, '_>, v: ValueId, site: UseSite, out: &mut HashMap<ValueId, Option<JType>>| {
            let t = cx
                .table
                .const_use(site)
                .map_or_else(|| cx.conv.jtype(cx.ty(v)), |t| cx.conv.jtype(t));
            // A repair at the use converts the value: it cannot be read as the variable.
            let t = if cx.table.repair_at(site).is_some() {
                None
            } else {
                Some(t)
            };
            match out.get(&v) {
                None => {
                    out.insert(v, t);
                }
                Some(Some(prev)) if t.as_ref() == Some(prev) => {}
                Some(_) => {
                    out.insert(v, None);
                }
            }
        };
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        for &i in &block.insts {
            let Some(inst) = ir.inst(i) else { continue };
            if let Op::Phi { args, .. } = inst.op {
                for (k, &a) in ir.operands_of(args).iter().enumerate() {
                    if is_cand_const(a) {
                        let site = UseSite {
                            at: UseAt::Inst(i),
                            slot: k as u32,
                        };
                        note(cx, a, site, &mut out);
                    }
                }
                continue;
            }
            for (k, u) in ir.uses_of(inst).enumerate() {
                if is_cand_const(u) {
                    let site = UseSite {
                        at: UseAt::Inst(i),
                        slot: k as u32,
                    };
                    note(cx, u, site, &mut out);
                }
            }
        }
        for (k, u) in block.term.uses().into_iter().enumerate() {
            if let Some(u) = u.filter(|&u| is_cand_const(u)) {
                let site = UseSite {
                    at: UseAt::Term(b),
                    slot: k as u32,
                };
                note(cx, u, site, &mut out);
            }
        }
    }
    cx.charge(ir.insts.len() as u64 + ir.blocks.len() as u64)?;
    cx.settle()?;
    // A constant some local copy reads keeps its literal there: it may still be a
    // variable.
    Ok(out)
}

/// SSA liveness over the candidates (`docs/IR.md` §2 for exception edges).
fn liveness(
    cx: &mut Cx<'_, '_>,
    items: &[Item],
    words: usize,
    copy_pos: &[Option<(BlockId, usize)>],
) -> Result<Live> {
    let ir = cx.ir;
    let nb = ir.blocks.len();
    let cand = |v: ValueId| items.get(v.index()).map_or(NONE, |i| i.cand);
    let mut gen_ = vec![0u64; nb * words];
    let mut defs = vec![0u64; nb * words];
    let mut phi_out = vec![0u64; nb * words];
    let mut last_use: HashMap<(u32, u32), i64> = HashMap::new();
    let set = |s: &mut Vec<u64>, b: usize, c: u32| {
        if let Some(w) = s.get_mut(b * words + (c as usize >> 6)) {
            *w |= 1 << (c & 63);
        }
    };
    let def_here = |v: ValueId, b: BlockId, pos: i64| {
        items
            .get(v.index())
            .is_some_and(|i| i.cand != NONE && i.block == b && i.pos < pos)
    };
    let mut uses_at = |b: BlockId, pos: i64, v: ValueId, gen_: &mut Vec<u64>| {
        let c = cand(v);
        if c == NONE {
            return;
        }
        let e = last_use.entry((c, b.0)).or_insert(pos);
        if *e < pos {
            *e = pos;
        }
        if !def_here(v, b, pos) {
            set(gen_, b.index(), c);
        }
    };
    let mut work = 0u64;
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        for (k, &i) in block.insts.iter().enumerate() {
            work += 1;
            let Some(inst) = ir.inst(i) else { continue };
            if let Op::Phi { args, dst } = inst.op {
                let c = cand(dst);
                if c != NONE {
                    set(&mut defs, b.index(), c);
                }
                for (j, &a) in ir.operands_of(args).iter().enumerate() {
                    let Some(p) = block.preds.get(j) else {
                        continue;
                    };
                    if p.edge.is_catch() {
                        uses_at(p.block, POS_ENTRY_USE, a, &mut gen_);
                    } else if cand(a) != NONE {
                        set(&mut phi_out, p.block.index(), cand(a));
                    }
                }
                continue;
            }
            let skip_receiver = matches!(cx.special(i), Special::NewInit(_));
            for (j, u) in ir.uses_of(inst).enumerate() {
                if skip_receiver && j == 0 {
                    continue;
                }
                uses_at(b, pos_inst(k), u, &mut gen_);
            }
            if let Special::NewInit(v) = cx.special(i) {
                let c = cand(v);
                if c != NONE {
                    set(&mut defs, b.index(), c);
                }
            }
            if let Some(d) = inst.op.dst() {
                let c = cand(d);
                if c != NONE && !matches!(inst.op, Op::NewInstance { .. }) {
                    set(&mut defs, b.index(), c);
                }
            }
        }
        for u in block.term.uses().into_iter().flatten() {
            uses_at(b, pos_inst(block.insts.len()), u, &mut gen_);
        }
    }
    if ir.entry.index() < nb {
        for &p in &ir.params {
            let c = cand(p);
            if c != NONE {
                set(&mut defs, ir.entry.index(), c);
            }
        }
    }
    for (k, c) in cx.table.copies().iter().enumerate() {
        if let Some((b, idx)) = copy_pos.get(k).copied().flatten() {
            uses_at(b, pos_copy(idx), c.value, &mut gen_);
        }
    }
    cx.charge(work)?;
    // Backward data flow in postorder until nothing changes.
    let mut live_in = vec![0u64; nb * words];
    let mut live_out = vec![0u64; nb * words];
    let order: Vec<BlockId> = cx.dom.rpo().iter().rev().copied().collect();
    let mut changed = true;
    let mut rounds = 0usize;
    let mut scratch = vec![0u64; words];
    while changed {
        changed = false;
        rounds += 1;
        if rounds > nb + 2 {
            break;
        }
        for &b in &order {
            cx.charge(words as u64 + 1)?;
            let Some(block) = ir.block(b) else { continue };
            let bi = b.index();
            // Out: the normal successors' live-in, and the phi arguments of the edges.
            scratch.fill(0);
            for (w, x) in scratch
                .iter_mut()
                .zip(phi_out.get(bi * words..(bi + 1) * words).unwrap_or(&[]))
            {
                *w |= x;
            }
            for s in block.succs.iter().filter(|s| !s.edge.is_catch()) {
                let si = s.block.index();
                for (w, x) in scratch
                    .iter_mut()
                    .zip(live_in.get(si * words..(si + 1) * words).unwrap_or(&[]))
                {
                    *w |= x;
                }
                cx.charge(words as u64)?;
            }
            if let Some(dst) = live_out.get_mut(bi * words..(bi + 1) * words) {
                dst.copy_from_slice(&scratch);
            }
            // In: the uses, and what flows out or into a handler minus the definitions.
            for s in block.succs.iter().filter(|s| s.edge.is_catch()) {
                let si = s.block.index();
                for (w, x) in scratch
                    .iter_mut()
                    .zip(live_in.get(si * words..(si + 1) * words).unwrap_or(&[]))
                {
                    *w |= x;
                }
                cx.charge(words as u64)?;
            }
            let d = defs.get(bi * words..(bi + 1) * words).unwrap_or(&[]);
            let g = gen_.get(bi * words..(bi + 1) * words).unwrap_or(&[]);
            for ((w, dx), gx) in scratch.iter_mut().zip(d).zip(g) {
                *w = (*w & !dx) | gx;
            }
            if let Some(cur) = live_in.get_mut(bi * words..(bi + 1) * words) {
                if cur != scratch.as_slice() {
                    cur.copy_from_slice(&scratch);
                    changed = true;
                }
            }
        }
        let _ = EdgeKind::Jump;
    }
    Ok(Live {
        words,
        outs: live_out,
        ins: live_in,
        last_use,
    })
}
