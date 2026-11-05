//! Step 1 of `docs/STRUCTURE.md` §2: monitor and exception regions.
//!
//! Every block that can throw has a *key*: its catch list. A Java `try` statement whose
//! body directly holds the block must give it exactly that chain of handlers, read from
//! the innermost enclosing `try` outwards. Each key `K` is split into its own handlers
//! `own(K)`, a prefix printed as the catch clauses of one `try`, and its parent key `P`,
//! the chain of the enclosing `try` statements. The split comes from the handlers' own
//! code: a handler region's throwing blocks name the chain that encloses the catch clause
//! (javac covers a catch clause by the enclosing ranges only).
//!
//! Keys are collapsed innermost first. A key's region is the single-entry set of nodes on
//! the paths from the common dominator of its member nodes to them; blocks that cannot
//! throw may join any region, blocks that throw elsewhere may not. A region that cannot
//! be formed that way is split into smaller ones, each with its own copy of the catch
//! clauses (a handler is then named more than once in the region tree). A catch-all
//! handler of the form `Exception e; MonitorExit m; throw e` that covers itself is a
//! monitor handler, and its key's region becomes a `synchronized` statement.
//!
//! The collapsed regions form a tree: the root region holds the method's top-level nodes,
//! a `Try` node holds its body and its clause regions, a `Sync` node its body. Each region
//! is single-entry, and every edge between nodes enters a node at its entry block, so an
//! edge is resolved by its target block.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ir::{BlockId, Catch, InstId, Op, Terminator, ValueId};
use dexrs_model::{Subtype, TypeId};

use crate::cx::{Cx, IrEdge};
use crate::error::{Error, Result};
use crate::ledger::Removal;

/// A node of the region tree.
pub(crate) type NodeId = usize;

/// An interned catch list. Key 0 is the empty list: "escapes to the caller".
pub(crate) type KeyId = usize;

const ROOT: KeyId = 0;

pub(crate) struct Node {
    pub kind: NodeKind,
    /// The block control enters the node at.
    pub entry: BlockId,
    /// The normal edges that leave the node, in a fixed order.
    pub succs: Vec<IrEdge>,
    /// The key exceptions escaping the node propagate with, `None` when nothing escapes.
    escape: Option<KeyId>,
}

pub(crate) enum NodeKind {
    Block(BlockId),
    Try(TryNode),
    Sync(SyncNode),
}

/// A single-entry set of nodes.
#[derive(Clone, Debug)]
pub(crate) struct Region {
    pub entry: NodeId,
    pub nodes: Vec<NodeId>,
}

pub(crate) struct TryNode {
    pub body: Region,
    pub clauses: Vec<ClauseNode>,
}

pub(crate) struct ClauseNode {
    /// The caught types; `None` is the catch-all.
    pub types: Vec<Option<TypeId>>,
    pub handler: BlockId,
    pub region: Region,
}

pub(crate) struct SyncNode {
    pub enter: InstId,
    pub lock: ValueId,
    pub body: Region,
    /// The body's entry is the block of the `MonitorEnter` itself: its instructions come
    /// before the statement and only its terminator lies inside.
    pub split: bool,
}

/// The region tree of a method.
pub(crate) struct Hier {
    pub nodes: Vec<Node>,
    pub root: Region,
}

impl Hier {
    pub fn node(&self, n: NodeId) -> Result<&Node> {
        self.nodes.get(n).ok_or(Error::Malformed {
            what: "a region node outside the tree",
            block: None,
        })
    }
}

/// A recognised monitor handler.
struct MonitorHandler {
    lock: ValueId,
    /// Its blocks, the handler entry first.
    blocks: Vec<BlockId>,
    /// The key of the rethrow, which names the chain enclosing the `synchronized`.
    rethrow_key: KeyId,
}

struct Keys {
    lists: Vec<Vec<Catch>>,
    map: HashMap<Vec<Catch>, KeyId>,
}

impl Keys {
    fn new() -> Self {
        let mut map = HashMap::new();
        map.insert(Vec::new(), ROOT);
        Self {
            lists: vec![Vec::new()],
            map,
        }
    }

    fn intern(&mut self, list: &[Catch]) -> KeyId {
        if let Some(&k) = self.map.get(list) {
            return k;
        }
        let k = self.lists.len();
        self.lists.push(list.to_vec());
        self.map.insert(list.to_vec(), k);
        k
    }

    fn list(&self, k: KeyId) -> &[Catch] {
        self.lists.get(k).map_or(&[], Vec::as_slice)
    }
}

/// The longest catch list structured: a longer one fails with [`Error::TryNesting`].
const MAX_CATCHES: usize = 256;

/// Whether a block whose catch list is `k` can sit directly in a position whose chain is
/// `tail`, or inside a `try` there: `k` is `tail`, or `own ++ tail` with the entries of
/// `tail` that `own` shadows left out, for a non-empty prefix `own` of `k`. With
/// `strict`, `own` holds no catch-all (which would shadow everything, so any `tail`
/// follows it vacuously). Entry `m` of the result answers this for `tail = list[m..]`,
/// for every `m` in `0..=list.len()`; `work` counts the entries compared.
///
/// For one split of `k` into `own` and `rest`, the entries of `list[m..]` that `own`
/// does not shadow must be exactly `rest`: the last `rest.len()` unshadowed entries of
/// `list` must equal `rest`, and `m` must lie after the one before them and at or before
/// the first of them. So each split costs one walk from the end of `list`.
fn nest_suffixes(k: &[Catch], list: &[Catch], strict: bool, work: &mut u64) -> Vec<bool> {
    let len = list.len();
    let first_all = k.iter().position(|c| c.ty.is_none());
    if !strict && first_all.is_some() {
        // `own = k` holds a catch-all: nothing follows it, so every chain does.
        return vec![true; len + 1];
    }
    // ok[m] is set from the prefix sums of `marks`: +1 at an interval's start, -1 after.
    let mut marks = vec![0i64; len + 2];
    let mark = |lo: usize, hi: usize, marks: &mut Vec<i64>| {
        if let Some(x) = marks.get_mut(lo) {
            *x += 1;
        }
        if let Some(x) = marks.get_mut(hi + 1) {
            *x -= 1;
        }
    };
    *work += k.len() as u64 + 1;
    if let Some(start) = len.checked_sub(k.len()) {
        if list.get(start..) == Some(k) {
            mark(start, start, &mut marks);
        }
    }
    let splits = first_all.unwrap_or(k.len());
    let mut own: BTreeSet<Option<TypeId>> = BTreeSet::new();
    let mut found: Vec<usize> = Vec::new();
    for j in 1..=splits {
        let Some(c) = k.get(j - 1) else { break };
        own.insert(c.ty);
        let rest = k.get(j..).unwrap_or(&[]);
        let r = rest.len();
        // The last r + 1 positions of `list` whose entries `own` does not shadow.
        found.clear();
        let mut p = len;
        while p > 0 && found.len() <= r {
            p -= 1;
            *work += 1;
            if list.get(p).is_some_and(|x| !own.contains(&x.ty)) {
                found.push(p);
            }
        }
        if found.len() < r {
            continue;
        }
        *work += r as u64;
        let matches = rest.iter().enumerate().all(|(t, want)| {
            found
                .get(r - 1 - t)
                .and_then(|&q| list.get(q))
                .is_some_and(|x| x == want)
        });
        if !matches {
            continue;
        }
        let hi = if r == 0 {
            len
        } else {
            found.get(r - 1).copied().unwrap_or(len)
        };
        let lo = found.get(r).map_or(0, |&q| q + 1);
        if lo <= hi {
            mark(lo, hi, &mut marks);
        }
    }
    *work += len as u64 + 1;
    let mut ok = Vec::with_capacity(len + 1);
    let mut run = 0i64;
    for x in marks.iter().take(len + 1) {
        run += x;
        ok.push(run > 0);
    }
    ok
}

/// Whether `k` nests in `tail` ([`nest_suffixes`] for the whole of `tail`).
fn nests_in(k: &[Catch], tail: &[Catch], strict: bool, work: &mut u64) -> bool {
    nest_suffixes(k, tail, strict, work)
        .first()
        .copied()
        .unwrap_or(false)
}

/// The reference definitions [`nest_suffixes`] computes, one tail at a time.
#[cfg(test)]
pub(crate) mod reference {
    use dexrs_ir::Catch;

    fn shadowed(c: &Catch, own: &[Catch]) -> bool {
        own.iter().any(|o| o.ty.is_none() || o.ty == c.ty)
    }

    pub(crate) fn nested(k: &[Catch], tail: &[Catch], strict: bool) -> bool {
        if k == tail {
            return true;
        }
        (1..=k.len()).any(|j| {
            let (own, rest) = k.split_at(j);
            if strict && own.iter().any(|c| c.ty.is_none()) {
                return false;
            }
            let mut filtered = tail.iter().filter(|c| !shadowed(c, own));
            rest.iter().all(|r| filtered.next() == Some(r)) && filtered.next().is_none()
        })
    }

    pub(crate) fn suffixes(k: &[Catch], list: &[Catch], strict: bool) -> Vec<bool> {
        (0..=list.len())
            .map(|m| nested(k, list.get(m..).unwrap_or(&[]), strict))
            .collect()
    }
}

/// For each position `m`, the first position at or after `m` whose entry is true
/// (`ok.len()` when there is none).
fn next_true(ok: &[bool]) -> Vec<usize> {
    let mut out = vec![ok.len(); ok.len() + 1];
    for m in (0..ok.len()).rev() {
        let next = out.get(m + 1).copied().unwrap_or(ok.len());
        if let Some(slot) = out.get_mut(m) {
            *slot = if ok.get(m) == Some(&true) { m } else { next };
        }
    }
    out
}

struct KeyPlan {
    /// How many entries of the key are its own catch clauses.
    own: usize,
    parent: KeyId,
    /// Whether exceptions escape the collapsed `try`.
    escapes: bool,
    /// The monitor handler, when the key is a `synchronized` region's.
    monitor: Option<usize>,
}

struct Builder<'c, 'a, 'p> {
    cx: &'c mut Cx<'a, 'p>,
    keys: Keys,
    nodes: Vec<Node>,
    live: Vec<bool>,
    /// The live node entered at each block, if any.
    entry_node: Vec<Option<NodeId>>,
    /// The key of each block that can throw.
    block_key: Vec<Option<KeyId>>,
    monitors: Vec<MonitorHandler>,
    /// Block -> monitor handler it belongs to.
    monitor_of: Vec<Option<usize>>,
    /// The clause region of each handler block, once formed.
    clause_regions: HashMap<BlockId, Region>,
    /// The live predecessors of each live node (normal edges).
    preds: Vec<BTreeSet<NodeId>>,
    /// The lock and key of the `synchronized` regions being formed: their releasing
    /// exit blocks may join a body whatever key those blocks throw with.
    sync_of: Option<(ValueId, KeyId)>,
    /// The monitor handler entered at each handler block.
    monitor_by_handler: HashMap<BlockId, usize>,
    /// The nodes created with each escape key, in creation order (live or not).
    by_escape: HashMap<KeyId, Vec<NodeId>>,
    /// The evidence of each handler named by a catch list, once computed.
    evidence: HashMap<BlockId, BTreeSet<KeyId>>,
    /// The monitor facts of each lock value, computed once for all locks.
    locks: Option<HashMap<ValueId, LockFacts>>,
}

/// What the method does with one lock value, from one pass over its blocks.
#[derive(Default)]
struct LockFacts {
    /// The `MonitorEnter`s on the lock that end their block (only instructions without
    /// effect may follow them): the instruction, its block, the block the body starts at
    /// and whether that is the enter's own block (a split entry); in code order.
    enters: Vec<(InstId, BlockId, BlockId, bool)>,
    /// The first enter starting at each block.
    start_of: HashMap<BlockId, usize>,
    /// The blocks that start with `MonitorExit` of the lock, after which nothing can
    /// throw, and that do not end in a `throw`.
    releases: BTreeSet<BlockId>,
    /// The nearest start dominating each block visited so far (`None`: no start).
    nearest: HashMap<BlockId, Option<usize>>,
}

/// Builds the region tree of the method.
pub(crate) fn build(cx: &mut Cx<'_, '_>) -> Result<Hier> {
    let n = cx.ir.blocks.len();
    let mut b = Builder {
        cx,
        keys: Keys::new(),
        nodes: Vec::with_capacity(n),
        live: Vec::with_capacity(n),
        entry_node: vec![None; n],
        block_key: vec![None; n],
        monitors: Vec::new(),
        monitor_of: vec![None; n],
        clause_regions: HashMap::new(),
        preds: vec![BTreeSet::new(); n],
        sync_of: None,
        monitor_by_handler: HashMap::new(),
        by_escape: HashMap::new(),
        evidence: HashMap::new(),
        locks: None,
    };
    b.init()?;
    b.find_monitors()?;
    let plans = b.plan_keys()?;
    let order = b.order(&plans)?;
    for k in order {
        b.collapse(k, &plans)?;
    }
    b.finish()
}

impl Builder<'_, '_, '_> {
    fn init(&mut self) -> Result<()> {
        for blk in self.cx.ir.block_ids() {
            self.cx.charge(1)?;
            let block = self.cx.block(blk)?;
            let succs = self.cx.normal_edges(blk)?;
            if block.catches.len() > MAX_CATCHES {
                return Err(Error::TryNesting {
                    block: blk,
                    why: "a catch list longer than 256 entries",
                });
            }
            let key = if block.catches.is_empty() {
                // Uncovered code joins any region unless it holds something that can
                // actually throw: d8 leaves out of its ranges what it proves cannot
                // (a field of `this`, a string constant).
                self.cx.may_throw_unsafe(blk).then_some(ROOT)
            } else if self.cx.may_throw(blk) {
                Some(self.keys.intern(&block.catches))
            } else {
                None
            };
            if let Some(slot) = self.block_key.get_mut(blk.index()) {
                *slot = key;
            }
            let id = self.nodes.len();
            if let Some(k) = key {
                self.by_escape.entry(k).or_default().push(id);
            }
            self.nodes.push(Node {
                kind: NodeKind::Block(blk),
                entry: blk,
                succs,
                escape: key,
            });
            self.live.push(true);
            if let Some(slot) = self.entry_node.get_mut(blk.index()) {
                *slot = Some(id);
            }
        }
        // Block node ids equal block indices.
        for blk in self.cx.ir.block_ids() {
            for p in &self.cx.block(blk)?.preds {
                if !p.edge.is_catch() {
                    if let Some(set) = self.preds.get_mut(blk.index()) {
                        set.insert(p.block.index());
                    }
                }
            }
        }
        Ok(())
    }

    /// The blocks dominated by `h`, without the subtrees of the blocks `stop` names
    /// (other than `h`).
    fn dominated_except(
        &mut self,
        h: BlockId,
        stop: &dyn Fn(BlockId) -> bool,
    ) -> Result<Vec<BlockId>> {
        let mut out = Vec::new();
        let mut stack = vec![h];
        while let Some(b) = stack.pop() {
            self.cx.charge(1)?;
            if b != h && stop(b) {
                continue;
            }
            out.push(b);
            stack.extend(self.cx.dom.children(b).iter().rev());
        }
        Ok(out)
    }

    fn handlers(&self) -> Vec<BlockId> {
        self.cx
            .ir
            .block_ids()
            .filter(|&b| self.cx.exception_value(b).is_some())
            .collect()
    }

    /// Finds the catch-all handlers of the form `Exception e; MonitorExit m; throw e`
    /// whose `MonitorExit` the handler itself covers.
    fn find_monitors(&mut self) -> Result<()> {
        // The values some MonitorEnter locks.
        let locked: BTreeSet<ValueId> = self
            .cx
            .ir
            .insts
            .iter()
            .filter_map(|inst| match inst.op {
                Op::MonitorEnter { obj } => Some(obj),
                _ => None,
            })
            .collect();
        self.cx.charge(self.cx.ir.insts.len() as u64)?;
        for h in self.handlers() {
            self.cx.charge(4)?;
            if let Some(m) = self.monitor_handler(h, &locked)? {
                let idx = self.monitors.len();
                for &blk in &m.blocks {
                    if let Some(slot) = self.monitor_of.get_mut(blk.index()) {
                        *slot = Some(idx);
                    }
                }
                self.monitor_by_handler.insert(h, idx);
                self.monitors.push(m);
            }
        }
        Ok(())
    }

    fn monitor_handler(
        &mut self,
        h: BlockId,
        locked: &BTreeSet<ValueId>,
    ) -> Result<Option<MonitorHandler>> {
        // Only catch-all edges enter it.
        let entry = self.cx.block(h)?;
        if entry
            .preds
            .iter()
            .any(|p| p.edge != dexrs_ir::EdgeKind::Catch(None))
        {
            return Ok(None);
        }
        let mut blocks = vec![h];
        let mut ops: Vec<(InstId, Op)> = Vec::new();
        let mut cur = h;
        let mut covered_self = false;
        loop {
            let blk = self.cx.block(cur)?;
            for &i in &blk.insts {
                ops.push((i, self.cx.inst(i)?.op));
            }
            if blk.catches.iter().any(|c| c.handler == h) {
                if blk.catches
                    != [Catch {
                        ty: None,
                        handler: h,
                    }]
                {
                    return Ok(None);
                }
                covered_self = true;
            }
            match blk.term {
                Terminator::Goto(next) => {
                    let nb = self.cx.block(next)?;
                    if nb.preds.iter().filter(|p| !p.edge.is_catch()).count() != 1
                        || blocks.contains(&next)
                        || blocks.len() > 4
                    {
                        return Ok(None);
                    }
                    blocks.push(next);
                    cur = next;
                }
                Terminator::Throw(v) => {
                    let [(_, Op::Exception { dst }), (_, Op::MonitorExit { obj })] = ops.as_slice()
                    else {
                        return Ok(None);
                    };
                    if *dst != v || !covered_self {
                        return Ok(None);
                    }
                    // The lock must be locked somewhere.
                    if !locked.contains(obj) {
                        return Ok(None);
                    }
                    let rethrow = self.cx.block(cur)?;
                    let rethrow_key = if rethrow.catches.iter().any(|c| c.handler == h) {
                        ROOT
                    } else {
                        self.keys.intern(&rethrow.catches)
                    };
                    return Ok(Some(MonitorHandler {
                        lock: *obj,
                        blocks,
                        rethrow_key,
                    }));
                }
                _ => return Ok(None),
            }
        }
    }

    fn monitor_of_handler(&self, h: BlockId) -> Option<usize> {
        self.monitor_by_handler.get(&h).copied()
    }

    /// The keys of the throwing blocks of handler `h`'s region: the evidence for the
    /// chain enclosing its catch clause.
    fn evidence(&mut self, h: BlockId) -> Result<BTreeSet<KeyId>> {
        if let Some(m) = self.monitor_of_handler(h) {
            let k = self.monitors.get(m).map_or(ROOT, |m| m.rethrow_key);
            return Ok(BTreeSet::from([k]));
        }
        // Other handlers' code is not this clause's: their catch clauses either lie inside
        // it (their bodies are, and say enough) or enclose it.
        let ir = self.cx.ir;
        let is_handler = |b: BlockId| crate::cx::exception_of(ir, b).is_some();
        let mut out = BTreeSet::new();
        for b in self.dominated_except(h, &is_handler)? {
            if let Some(k) = self.block_key.get(b.index()).copied().flatten() {
                out.insert(k);
            }
        }
        Ok(out)
    }

    fn plan_keys(&mut self) -> Result<Vec<Option<KeyPlan>>> {
        let mut plans: Vec<Option<KeyPlan>> = Vec::new();
        let mut evidence = std::mem::take(&mut self.evidence);
        let mut k = 1;
        while k < self.keys.lists.len() {
            self.cx.charge(4)?;
            let list = self.keys.list(k).to_vec();
            self.cx.charge(list.len() as u64)?;
            for c in &list {
                if let std::collections::hash_map::Entry::Vacant(slot) = evidence.entry(c.handler) {
                    slot.insert(self.evidence(c.handler)?);
                }
            }
            let plan = self.plan_key(k, &list, &evidence)?;
            if plans.len() <= k {
                plans.resize_with(k + 1, || None);
            }
            if let Some(slot) = plans.get_mut(k) {
                *slot = Some(plan);
            }
            k += 1;
        }
        plans.resize_with(self.keys.lists.len(), || None);
        self.evidence = evidence;
        Ok(plans)
    }

    fn plan_key(
        &mut self,
        k: KeyId,
        list: &[Catch],
        evidence: &HashMap<BlockId, BTreeSet<KeyId>>,
    ) -> Result<KeyPlan> {
        let len = list.len();
        let block = list.first().map_or(self.cx.ir.entry, |c| c.handler);
        let empty = BTreeSet::new();
        let ev = |j: usize| -> &BTreeSet<KeyId> {
            list.get(j)
                .and_then(|c| evidence.get(&c.handler))
                .unwrap_or(&empty)
        };
        // The shortest suffix chain each handler's evidence admits: a chain the handler's
        // code names exactly, or nests in without a catch-all that would shadow
        // everything, before one it nests in only vacuously. One table of the suffixes
        // each evidence key nests in, per key and per handler.
        let mut work = 0u64;
        let mut by_key: HashMap<KeyId, (Vec<bool>, Vec<bool>)> = HashMap::new();
        let mut by_handler: HashMap<BlockId, (Vec<usize>, Vec<usize>)> = HashMap::new();
        let mut need: Vec<Option<usize>> = Vec::with_capacity(len);
        for j in 0..len {
            let e = ev(j);
            if e.is_empty() {
                need.push(None);
                continue;
            }
            let h = list.get(j).map_or(block, |c| c.handler);
            if let std::collections::hash_map::Entry::Vacant(slot) = by_handler.entry(h) {
                let mut strict = vec![true; len + 1];
                let mut loose = vec![true; len + 1];
                for &q in e {
                    let keys = &self.keys;
                    let (st, lo) = by_key.entry(q).or_insert_with(|| {
                        let ql = keys.list(q);
                        let st = nest_suffixes(ql, list, true, &mut work);
                        let lo = nest_suffixes(ql, list, false, &mut work);
                        (st, lo)
                    });
                    work += 2 * (len as u64 + 1);
                    for (a, b) in strict.iter_mut().zip(st) {
                        *a &= *b;
                    }
                    for (a, b) in loose.iter_mut().zip(lo) {
                        *a &= *b;
                    }
                }
                self.cx.charge(work)?;
                work = 0;
                slot.insert((next_true(&strict), next_true(&loose)));
            }
            let at = |v: &Vec<usize>| v.get(j + 1).copied().filter(|&m| m <= len);
            let m = by_handler
                .get(&h)
                .and_then(|(st, lo)| at(st).or_else(|| at(lo)));
            match m {
                Some(m) => need.push(Some(m)),
                None => {
                    return Err(Error::TryNesting {
                        block,
                        why: "a handler's code is covered by ranges that do not enclose its try",
                    });
                }
            }
        }
        let last_monitor = list
            .last()
            .filter(|c| c.ty.is_none())
            .and_then(|c| self.monitor_of_handler(c.handler));
        let mut own = len;
        if last_monitor.is_some() && len > 1 {
            own = len - 1;
        }
        loop {
            let m = need
                .iter()
                .take(own)
                .flatten()
                .copied()
                .min()
                .unwrap_or(own);
            if m < own {
                own = m;
            } else {
                break;
            }
        }
        if need.iter().take(own).flatten().any(|&m| m != own) {
            return Err(Error::TryNesting {
                block,
                why: "handlers of one range need different enclosing chains",
            });
        }
        let ends_catch_all = own == len && list.last().is_some_and(|c| c.ty.is_none());
        let monitor = if own == len { last_monitor } else { None };
        let (parent, escapes) = if ends_catch_all {
            // Nothing escapes the body; the handlers' code names the enclosing chain.
            let mut q: Option<KeyId> = None;
            for j in 0..own {
                let e = ev(j);
                if e.is_empty() {
                    continue;
                }
                let mut work = 0u64;
                let keys = &self.keys;
                let outer = e.iter().copied().find(|&a| {
                    e.iter()
                        .all(|&b| nests_in(keys.list(b), keys.list(a), false, &mut work))
                });
                self.cx.charge(work)?;
                let Some(outer) = outer else {
                    return Err(Error::TryNesting {
                        block,
                        why: "a handler's code throws to unrelated chains",
                    });
                };
                if q.is_some_and(|q| q != outer) {
                    return Err(Error::TryNesting {
                        block,
                        why: "the handlers of one try throw to different chains",
                    });
                }
                q = Some(outer);
            }
            (q.unwrap_or(ROOT), q.is_some())
        } else {
            let tail = list.get(own..).unwrap_or(&[]).to_vec();
            (self.keys.intern(&tail), true)
        };
        if parent == k {
            return Err(Error::TryNesting {
                block,
                why: "a try encloses itself",
            });
        }
        Ok(KeyPlan {
            own,
            parent,
            escapes,
            monitor,
        })
    }

    /// The order in which keys are collapsed: a key before its parent, and before every
    /// key whose catch clause holds one of its blocks.
    fn order(&mut self, plans: &[Option<KeyPlan>]) -> Result<Vec<KeyId>> {
        let n = self.keys.lists.len();
        let mut after: Vec<Vec<KeyId>> = vec![Vec::new(); n];
        let mut indeg = vec![0usize; n];
        let add = |a: KeyId, b: KeyId, after: &mut Vec<Vec<KeyId>>, indeg: &mut Vec<usize>| {
            if a != b && a != ROOT && b != ROOT {
                if let Some(v) = after.get_mut(a) {
                    v.push(b);
                }
                if let Some(d) = indeg.get_mut(b) {
                    *d += 1;
                }
            }
        };
        for k in 1..n {
            let Some(Some(plan)) = plans.get(k) else {
                continue;
            };
            add(k, plan.parent, &mut after, &mut indeg);
            // Keys of blocks inside k's own clause regions come first.
            let own: Vec<BlockId> = self
                .keys
                .list(k)
                .iter()
                .take(plan.own)
                .map(|c| c.handler)
                .collect();
            for h in own {
                if self.monitor_of_handler(h).is_some() {
                    continue;
                }
                // The keys of the blocks of h's region: its evidence.
                let keys: Vec<KeyId> = match self.evidence.get(&h) {
                    Some(e) => e.iter().copied().collect(),
                    None => self.evidence(h)?.into_iter().collect(),
                };
                self.cx.charge(keys.len() as u64 + 1)?;
                for mut q in keys {
                    // Every key from the block's key up to the clause's chain.
                    let stop = plan.parent;
                    let mut steps = 0;
                    while q != ROOT && q != stop {
                        if q == k {
                            return Err(Error::ExceptionCycle { handler: h });
                        }
                        add(q, k, &mut after, &mut indeg);
                        q = plans
                            .get(q)
                            .and_then(Option::as_ref)
                            .map_or(ROOT, |p| p.parent);
                        steps += 1;
                        if steps > n {
                            return Err(Error::TryNesting {
                                block: h,
                                why: "the parents of try ranges form a cycle",
                            });
                        }
                    }
                }
            }
        }
        for v in &mut after {
            v.sort_unstable();
            v.dedup();
        }
        indeg = vec![0; n];
        for v in &after {
            for &b in v {
                if let Some(d) = indeg.get_mut(b) {
                    *d += 1;
                }
            }
        }
        let mut ready: BTreeSet<KeyId> = (1..n).filter(|&k| indeg.get(k) == Some(&0)).collect();
        let mut out = Vec::with_capacity(n);
        while let Some(&k) = ready.iter().next() {
            ready.remove(&k);
            out.push(k);
            for &b in after.get(k).map_or(&[][..], Vec::as_slice) {
                if let Some(d) = indeg.get_mut(b) {
                    *d -= 1;
                    if *d == 0 {
                        ready.insert(b);
                    }
                }
            }
        }
        if out.len() + 1 < n {
            return Err(Error::TryNesting {
                block: self.cx.ir.entry,
                why: "try ranges cannot be ordered innermost first",
            });
        }
        Ok(out)
    }

    fn is_live(&self, n: NodeId) -> bool {
        self.live.get(n).copied().unwrap_or(false)
    }

    fn entry_of(&self, n: NodeId) -> BlockId {
        self.nodes.get(n).map_or(self.cx.ir.entry, |x| x.entry)
    }

    /// The live node entered at `b`.
    fn live_at(&self, b: BlockId) -> Option<NodeId> {
        self.entry_node
            .get(b.index())
            .copied()
            .flatten()
            .filter(|&n| self.is_live(n))
    }

    fn rpo(&self, b: BlockId) -> usize {
        self.cx.dom.rpo_number(b).unwrap_or(usize::MAX)
    }

    fn is_monitor_block(&self, b: BlockId) -> bool {
        self.monitor_of.get(b.index()).copied().flatten().is_some()
    }

    /// The live nodes whose exceptions escape with key `k`, by code order of their entry.
    fn members(&mut self, k: KeyId) -> Result<Vec<NodeId>> {
        let candidates = self.by_escape.get(&k).cloned().unwrap_or_default();
        self.cx.charge(candidates.len() as u64 + 1)?;
        let mut out: Vec<NodeId> = candidates
            .into_iter()
            .filter(|&n| self.is_live(n) && !self.is_monitor_block(self.entry_of(n)))
            .collect();
        out.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        Ok(out)
    }

    /// The nodes on the paths from `e` to the nodes of `group`: the smallest single-entry
    /// region with entry `e` holding them, or `None` when a path enters from outside
    /// `e`'s dominance.
    fn closure(&mut self, group: &[NodeId], e: NodeId) -> Result<Option<Vec<NodeId>>> {
        let e_block = self.entry_of(e);
        let mut set: BTreeSet<NodeId> = BTreeSet::new();
        set.insert(e);
        let mut stack: Vec<NodeId> = Vec::new();
        for &g in group {
            if set.insert(g) {
                stack.push(g);
            }
        }
        while let Some(n) = stack.pop() {
            if n == e {
                continue;
            }
            let preds: Vec<NodeId> = self
                .preds
                .get(n)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            for p in preds {
                self.cx.charge(1)?;
                if set.contains(&p) {
                    continue;
                }
                if !self.is_live(p) || !self.cx.dom.dominates(e_block, self.entry_of(p)) {
                    return Ok(None);
                }
                set.insert(p);
                stack.push(p);
            }
        }
        let mut out: Vec<NodeId> = set.into_iter().collect();
        out.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        Ok(Some(out))
    }

    /// Whether region `r` may be the body of key `k`'s try: every node escapes with `k`
    /// or not at all, and none is a handler.
    fn body_ok(&self, r: &[NodeId], k: KeyId) -> bool {
        r.iter().all(|&n| {
            let Some(node) = self.nodes.get(n) else {
                return false;
            };
            (node.escape.is_none() || node.escape == Some(k) || self.is_sync_exit(n))
                && !(matches!(node.kind, NodeKind::Block(_))
                    && self.cx.exception_value(node.entry).is_some())
                && !self.is_monitor_block(node.entry)
        })
    }

    /// The live node entered at the lowest block dominating every node of `group`.
    fn common_entry(&mut self, group: &[NodeId]) -> Result<Option<NodeId>> {
        let mut d: Option<BlockId> = None;
        for &g in group {
            self.cx.charge(1)?;
            let b = self.entry_of(g);
            d = match d {
                None => Some(b),
                // A member the current dominator already dominates changes nothing; the
                // others walk up to a new one, past blocks no later member walks again.
                Some(x) if self.cx.dom.dominates(x, b) => Some(x),
                Some(x) => {
                    let depth = |b| self.cx.dom.depth(b).map_or(0, u64::from);
                    let walk = depth(x) + depth(b);
                    self.cx.charge(walk)?;
                    self.cx.dom.common_dominator(x, b)
                }
            };
            if d.is_none() {
                return Ok(None);
            }
        }
        let mut cur = d;
        while let Some(b) = cur {
            self.cx.charge(1)?;
            if let Some(n) = self.live_at(b) {
                return Ok(Some(n));
            }
            cur = self.cx.dom.idom(b);
        }
        Ok(None)
    }

    /// Splits the members of `k` into single-entry regions, preferring one region.
    fn regions(&mut self, k: KeyId, members: &[NodeId]) -> Result<Vec<(NodeId, Vec<NodeId>)>> {
        if let Some(e) = self.common_entry(members)? {
            if let Some(r) = self.closure(members, e)? {
                if self.body_ok(&r, k) {
                    return Ok(vec![(e, r)]);
                }
            }
        }
        let mut out = Vec::new();
        let mut assigned: BTreeSet<NodeId> = BTreeSet::new();
        for &m in members {
            if assigned.contains(&m) {
                continue;
            }
            let m_block = self.entry_of(m);
            let group: Vec<NodeId> = members
                .iter()
                .copied()
                .filter(|&g| {
                    !assigned.contains(&g) && self.cx.dom.dominates(m_block, self.entry_of(g))
                })
                .collect();
            let r = match self.closure(&group, m)? {
                Some(r) if self.body_ok(&r, k) && r.iter().all(|n| !assigned.contains(n)) => r,
                _ => vec![m],
            };
            assigned.extend(r.iter().copied());
            out.push((m, r));
        }
        Ok(out)
    }

    /// The clause region of handler `h`: the live nodes it dominates, formed once and
    /// shared by every `try` that names the handler.
    fn clause_region(&mut self, h: BlockId, chain: &[Catch]) -> Result<Region> {
        if let Some(r) = self.clause_regions.get(&h) {
            return Ok(r.clone());
        }
        let Some(entry) = self.live_at(h) else {
            return Err(Error::ExceptionCycle { handler: h });
        };
        // The handlers of the chain enclosing the clause cover it from outside.
        let outer: BTreeSet<BlockId> = chain.iter().map(|c| c.handler).collect();
        let mut nodes = Vec::new();
        for b in self.dominated_except(h, &|b| outer.contains(&b))? {
            if let Some(n) = self.live_at(b) {
                nodes.push(n);
            }
        }
        nodes.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        let r = Region { entry, nodes };
        self.clause_regions.insert(h, r.clone());
        Ok(r)
    }

    /// Groups the own entries of a key into catch clauses: consecutive entries with one
    /// handler share a clause when their types are provably unrelated (a multi-catch);
    /// otherwise each gets its own clause.
    fn clause_groups(&self, own: &[Catch]) -> Vec<(Vec<Option<TypeId>>, BlockId)> {
        let mut out: Vec<(Vec<Option<TypeId>>, BlockId)> = Vec::new();
        for c in own {
            if let Some((types, h)) = out.last_mut() {
                if *h == c.handler && self.unrelated(types, c.ty) {
                    types.push(c.ty);
                    continue;
                }
            }
            out.push((vec![c.ty], c.handler));
        }
        out
    }

    fn unrelated(&self, types: &[Option<TypeId>], t: Option<TypeId>) -> bool {
        let Some(t) = t else { return false };
        types.iter().all(|o| {
            o.is_some_and(|o| {
                self.cx.program.is_subtype(o, t) == Subtype::No
                    && self.cx.program.is_subtype(t, o) == Subtype::No
            })
        })
    }

    /// Replaces the member nodes by a new live node `node`, entered at `entry`. `regions`
    /// are the node's regions (a `try`'s body and clauses): an edge is internal when it
    /// stays in its region, and leaves the node otherwise, even when it goes back to the
    /// node's own entry from a catch clause.
    fn install(
        &mut self,
        mut node: Node,
        entry: NodeId,
        members: &BTreeSet<NodeId>,
        regions: &[&[NodeId]],
    ) -> Result<NodeId> {
        let id = self.nodes.len();
        let mut succs = Vec::new();
        for r in regions {
            let entries: BTreeSet<BlockId> = r.iter().map(|&n| self.entry_of(n)).collect();
            for &n in *r {
                let edges = self
                    .nodes
                    .get(n)
                    .map(|x| x.succs.clone())
                    .unwrap_or_default();
                for e in edges {
                    self.cx.charge(1)?;
                    let t = self.cx.edge_target(e)?;
                    if !entries.contains(&t) {
                        succs.push(e);
                    }
                }
            }
        }
        succs.sort_unstable();
        succs.dedup();
        let mut preds: BTreeSet<NodeId> = self.preds.get(entry).cloned().unwrap_or_default();
        preds.retain(|p| !members.contains(p));
        if succs
            .iter()
            .any(|&e| self.cx.edge_target(e).ok() == Some(node.entry))
        {
            preds.insert(id);
        }
        // Retarget the predecessor sets of the exit targets.
        for e in &succs {
            let t = self.cx.edge_target(*e)?;
            if let Some(tn) = self.live_at(t) {
                if let Some(set) = self.preds.get_mut(tn) {
                    set.retain(|p| !members.contains(p));
                    set.insert(id);
                }
            } else if t == node.entry {
                // Back to the node itself.
            } else if !members.iter().any(|&m| self.entry_of(m) == t) {
                return Err(Error::Malformed {
                    what: "an edge enters a region below its entry",
                    block: Some(t),
                });
            }
        }
        node.succs = succs;
        for &m in members {
            if let Some(l) = self.live.get_mut(m) {
                *l = false;
            }
        }
        let entry_block = node.entry;
        if let Some(k) = node.escape {
            self.by_escape.entry(k).or_default().push(id);
        }
        self.nodes.push(node);
        self.live.push(true);
        self.preds.push(preds);
        if let Some(slot) = self.entry_node.get_mut(entry_block.index()) {
            *slot = Some(id);
        }
        Ok(id)
    }

    fn collapse(&mut self, k: KeyId, plans: &[Option<KeyPlan>]) -> Result<()> {
        let Some(Some(plan)) = plans.get(k) else {
            return Ok(());
        };
        let members = self.members(k)?;
        if members.is_empty() {
            return Ok(());
        }
        if let Some(mon) = plan.monitor {
            return self.collapse_sync(k, plan, mon, &members);
        }
        let own: Vec<Catch> = self.keys.list(k).iter().take(plan.own).copied().collect();
        let chain: Vec<Catch> = self.keys.list(plan.parent).to_vec();
        let groups = self.clause_groups(&own);
        let escape = plan.escapes.then_some(plan.parent);
        for (e, body) in self.regions(k, &members)? {
            let body_set: BTreeSet<NodeId> = body.iter().copied().collect();
            let mut set = body_set.clone();
            let mut clauses = Vec::new();
            for (types, h) in &groups {
                let region = self.clause_region(*h, &chain)?;
                self.cx.charge(region.nodes.len() as u64)?;
                if region.nodes.iter().any(|n| body_set.contains(n)) {
                    return Err(Error::ExceptionCycle { handler: *h });
                }
                // A catch clause lies inside the chain enclosing its try: whatever escapes
                // its code must propagate with that chain, or the printed nesting would
                // catch (or let escape) exceptions the bytecode does not.
                if region.nodes.iter().any(|&n| {
                    self.nodes
                        .get(n)
                        .and_then(|x| x.escape)
                        .is_some_and(|q| q != plan.parent)
                }) {
                    return Err(Error::TryNesting {
                        block: *h,
                        why: "a catch clause holds code that throws to a chain other than the one enclosing its try",
                    });
                }
                set.extend(region.nodes.iter().copied());
                clauses.push(ClauseNode {
                    types: types.clone(),
                    handler: *h,
                    region,
                });
            }
            let entry_block = self.entry_of(e);
            let regions: Vec<Vec<NodeId>> = std::iter::once(body.clone())
                .chain(clauses.iter().map(|c| c.region.nodes.clone()))
                .collect();
            let refs: Vec<&[NodeId]> = regions.iter().map(Vec::as_slice).collect();
            let node = Node {
                kind: NodeKind::Try(TryNode {
                    body: Region {
                        entry: e,
                        nodes: body,
                    },
                    clauses,
                }),
                entry: entry_block,
                succs: Vec::new(),
                escape,
            };
            self.install(node, e, &set, &refs)?;
        }
        Ok(())
    }

    /// The monitor facts of every lock value, from one pass over the method.
    fn lock_facts(&mut self) -> Result<()> {
        if self.locks.is_some() {
            return Ok(());
        }
        let ir = self.cx.ir;
        let mut locks: HashMap<ValueId, LockFacts> = HashMap::new();
        for blk in ir.block_ids() {
            let block = self.cx.block(blk)?;
            self.cx.charge(block.insts.len() as u64 + 1)?;
            // The enter, followed in its block only by what has no effect (R8 moves
            // constants after it): those may run on either side of the lock.
            let mut last = None;
            for &i in block.insts.iter().rev() {
                let op = self.cx.inst(i)?.op;
                if let Op::MonitorEnter { obj } = op {
                    last = Some((i, obj));
                    break;
                }
                if crate::cx::op_effectful(ir, &op) {
                    break;
                }
            }
            if let Some((i, obj)) = last {
                let mut enter = (i, blk, blk, true);
                if let Terminator::Goto(s) = block.term {
                    let sb = self.cx.block(s)?;
                    if sb.preds.len() == 1 && sb.preds.iter().all(|p| p.block == blk) {
                        enter = (i, blk, s, false);
                    }
                }
                locks.entry(obj).or_default().enters.push(enter);
            }
            if let Some(obj) = self.releases_then_leaves(blk)? {
                locks.entry(obj).or_default().releases.insert(blk);
            }
        }
        for facts in locks.values_mut() {
            facts.enters.sort_by_key(|&(_, b, _, _)| self.rpo(b));
            for (k, &(_, _, s, _)) in facts.enters.iter().enumerate() {
                facts.start_of.entry(s).or_insert(k);
            }
        }
        self.locks = Some(locks);
        Ok(())
    }

    fn collapse_sync(
        &mut self,
        k: KeyId,
        plan: &KeyPlan,
        mon: usize,
        members: &[NodeId],
    ) -> Result<()> {
        let Some(handler) = self.monitors.get(mon) else {
            return Ok(());
        };
        let lock = handler.lock;
        let hblocks = handler.blocks.clone();
        let h = hblocks.first().copied().unwrap_or(self.cx.ir.entry);
        let cycle = |why| Error::Monitor { handler: h, why };
        // The monitor-enter instructions on the lock that end their block: the body starts
        // at the block they lead into, or at their own terminator. Each member belongs to
        // the nearest start dominating it (several regions may share the lock).
        self.lock_facts()?;
        let mut groups: BTreeMap<usize, Vec<NodeId>> = BTreeMap::new();
        for &g in members {
            if let Some(ei) = self.nearest_enter(lock, self.entry_of(g))? {
                groups.entry(ei).or_default().push(g);
            }
        }
        // Blocks that release the lock on a normal exit outside the protected range (d8
        // leaves the final monitor-exit uncovered) join the body, since nothing after
        // their monitor-exit can throw: see `is_sync_exit`.
        self.sync_of = Some((lock, k));
        let mut assigned: BTreeSet<NodeId> = BTreeSet::new();
        let mut formed = 0;
        for (ei, group) in groups {
            let Some((enter, _, s, split)) = self
                .locks
                .as_ref()
                .and_then(|l| l.get(&lock))
                .and_then(|f| f.enters.get(ei))
                .copied()
            else {
                continue;
            };
            let Some(e) = self.live_at(s) else { continue };
            let group: Vec<NodeId> = group
                .into_iter()
                .filter(|g| !assigned.contains(g))
                .collect();
            if group.is_empty() {
                continue;
            }
            let Some(mut body) = self.closure(&group, e)? else {
                return Err(cycle("the body is entered from outside the lock"));
            };
            // The uncovered blocks that release the lock right after the body join it, with
            // the blocks without effect that only lead from the body to them.
            let added = self.release_tail(&body, &assigned)?;
            body.extend(added);
            let inner: Vec<NodeId> = body
                .iter()
                .copied()
                .filter(|&n| !(split && n == e))
                .collect();
            if !self.body_ok(&inner, k) {
                return Err(cycle("the body holds code that throws elsewhere"));
            }
            if split {
                // The enter block's exceptions must escape as the statement's do.
                let ok = self.nodes.get(e).is_some_and(|n| {
                    matches!(n.kind, NodeKind::Block(_))
                        && (n.escape.is_none() || n.escape == plan.escapes.then_some(plan.parent))
                });
                if !ok {
                    return Err(cycle("the lock's block throws to another handler"));
                }
            }
            let set: BTreeSet<NodeId> = body.iter().copied().collect();
            let exits = self
                .check_sync_exits(&body, lock, enter)?
                .ok_or(cycle("a way out of the body does not release the lock"))?;
            assigned.extend(set.iter().copied());
            self.cx.remove(enter, Removal::MonitorEnter);
            for x in exits {
                self.cx.remove(x, Removal::MonitorExit);
            }
            let region = body.clone();
            let node = Node {
                kind: NodeKind::Sync(SyncNode {
                    enter,
                    lock,
                    body: Region {
                        entry: e,
                        nodes: body,
                    },
                    split,
                }),
                entry: s,
                succs: Vec::new(),
                escape: plan.escapes.then_some(plan.parent),
            };
            self.install(node, e, &set, &[region.as_slice()])?;
            formed += 1;
        }
        self.sync_of = None;
        if formed == 0 {
            return Err(cycle("no monitor-enter starts the body"));
        }
        if members.iter().any(|m| !assigned.contains(m)) {
            return Err(cycle(
                "code the handler covers lies outside every locked region",
            ));
        }
        for &b in &hblocks {
            for &i in &self.cx.block(b)?.insts {
                self.cx.remove(i, Removal::MonitorHandler);
            }
            self.cx.ledger.handler_blocks.push(b);
            if let Some(n) = self.entry_node.get(b.index()).copied().flatten() {
                if let Some(l) = self.live.get_mut(n) {
                    *l = false;
                }
            }
        }
        Ok(())
    }

    /// The enter on `lock` whose start is the nearest one dominating block `b`: a walk up
    /// the dominator tree that remembers its answer for every block it passes, so each
    /// block is walked once per lock.
    fn nearest_enter(&mut self, lock: ValueId, b: BlockId) -> Result<Option<usize>> {
        let Some(facts) = self.locks.as_mut().and_then(|l| l.get_mut(&lock)) else {
            return Ok(None);
        };
        let mut path: Vec<BlockId> = Vec::new();
        let mut cur = Some(b);
        let mut found = None;
        while let Some(x) = cur {
            if let Some(&known) = facts.nearest.get(&x) {
                found = known;
                break;
            }
            if let Some(&ei) = facts.start_of.get(&x) {
                found = Some(ei);
                facts.nearest.insert(x, found);
                break;
            }
            path.push(x);
            cur = self.cx.dom.idom(x).filter(|&d| d != x);
        }
        for x in &path {
            facts.nearest.insert(*x, found);
        }
        self.cx.charge(path.len() as u64 + 1)?;
        Ok(found)
    }

    /// Whether node `n` is a block that releases the lock of the `synchronized` regions
    /// being formed and leaves them (`LockFacts::releases`), live and not the key's own.
    fn is_sync_exit(&self, n: NodeId) -> bool {
        let Some((lock, k)) = self.sync_of else {
            return false;
        };
        let Some(node) = self.nodes.get(n) else {
            return false;
        };
        let NodeKind::Block(b) = node.kind else {
            return false;
        };
        self.is_live(n)
            && !self.is_monitor_block(b)
            && node.escape != Some(k)
            && self
                .locks
                .as_ref()
                .and_then(|l| l.get(&lock))
                .is_some_and(|f| f.releases.contains(&b))
    }

    /// The nodes that join a `synchronized` body after it: releasing blocks (`exits`)
    /// and blocks that cannot throw every predecessor of which lies in the body, such a
    /// connecting block only when every way out of it reaches a releasing block or the
    /// body. A worklist over the body's successors, in code order of the result.
    fn release_tail(
        &mut self,
        body: &[NodeId],
        assigned: &BTreeSet<NodeId>,
    ) -> Result<Vec<NodeId>> {
        // A live block node through which nothing escapes. Block node ids equal block
        // indices.
        let free = |b: &Self, n: NodeId| {
            n < b.cx.ir.blocks.len()
                && b.is_live(n)
                && b.nodes
                    .get(n)
                    .is_some_and(|x| x.escape.is_none() && matches!(x.kind, NodeKind::Block(_)))
        };
        let mut inside: BTreeSet<NodeId> = body.iter().copied().collect();
        let mut added = Vec::new();
        let mut queue: Vec<NodeId> = Vec::new();
        for &n in body {
            self.push_succ_nodes(n, &mut queue)?;
        }
        while let Some(x) = queue.pop() {
            self.cx.charge(1)?;
            let exit = self.is_sync_exit(x);
            if inside.contains(&x) || assigned.contains(&x) || !(exit || free(self, x)) {
                continue;
            }
            let preds = self.preds.get(x);
            self.cx.charge(preds.map_or(0, BTreeSet::len) as u64)?;
            if preds.is_none_or(|p| p.is_empty() || !p.iter().all(|p| inside.contains(p))) {
                continue;
            }
            if !exit {
                // A connecting block: every way out of it reaches a releasing block.
                let succs = self
                    .nodes
                    .get(x)
                    .map(|n| n.succs.clone())
                    .unwrap_or_default();
                let mut ok = !succs.is_empty();
                for e in succs {
                    let t = self.cx.edge_target(e)?;
                    let tn = self.live_at(t);
                    ok &= tn.is_some_and(|tn| self.is_sync_exit(tn) || inside.contains(&tn));
                }
                if !ok {
                    continue;
                }
            }
            inside.insert(x);
            added.push(x);
            self.push_succ_nodes(x, &mut queue)?;
        }
        added.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        Ok(added)
    }

    /// Pushes the live nodes node `n`'s normal edges enter.
    fn push_succ_nodes(&mut self, n: NodeId, out: &mut Vec<NodeId>) -> Result<()> {
        let succs = self
            .nodes
            .get(n)
            .map(|x| x.succs.clone())
            .unwrap_or_default();
        self.cx.charge(succs.len() as u64)?;
        for e in succs {
            if let Some(t) = self.live_at(self.cx.edge_target(e)?) {
                out.push(t);
            }
        }
        Ok(())
    }

    /// The lock block `b` releases first, when it starts with a `MonitorExit` after which
    /// nothing can throw and does not end in a `throw`.
    fn releases_then_leaves(&self, b: BlockId) -> Result<Option<ValueId>> {
        let block = self.cx.block(b)?;
        let mut lock = None;
        for &i in &block.insts {
            let op = self.cx.inst(i)?.op;
            if op.is_phi() || op.is_exception() {
                continue;
            }
            match lock {
                None => {
                    let Op::MonitorExit { obj } = op else {
                        return Ok(None);
                    };
                    lock = Some(obj);
                }
                Some(_) if crate::cx::op_may_throw(&op) => return Ok(None),
                Some(_) => {}
            }
        }
        if matches!(block.term, Terminator::Throw(_)) {
            return Ok(None);
        }
        Ok(lock)
    }

    /// The IR blocks of a node, nested regions included.
    fn blocks_of(&self, n: NodeId, out: &mut Vec<BlockId>) {
        let mut stack = vec![n];
        while let Some(n) = stack.pop() {
            let Some(node) = self.nodes.get(n) else {
                continue;
            };
            match &node.kind {
                NodeKind::Block(b) => out.push(*b),
                NodeKind::Try(t) => {
                    stack.extend(t.body.nodes.iter().copied());
                    for c in &t.clauses {
                        stack.extend(c.region.nodes.iter().copied());
                    }
                }
                NodeKind::Sync(s) => stack.extend(s.body.nodes.iter().copied()),
            }
        }
    }

    /// Checks that every way out of a `synchronized` body releases the lock first: each
    /// edge leaving the body and each `return` comes from a block that starts with
    /// `MonitorExit lock`, and no other `MonitorExit lock` and no `MonitorEnter lock` lies
    /// in the body. Returns those `MonitorExit` instructions.
    fn check_sync_exits(
        &mut self,
        body: &[NodeId],
        lock: ValueId,
        enter: InstId,
    ) -> Result<Option<Vec<InstId>>> {
        let mut blocks = Vec::new();
        for &n in body {
            self.blocks_of(n, &mut blocks);
        }
        let inside: BTreeSet<BlockId> = blocks.iter().copied().collect();
        let mut exits = Vec::new();
        for &b in &blocks {
            self.cx.charge(1)?;
            let block = self.cx.block(b)?;
            let first = block.insts.iter().copied().find(|&i| {
                self.cx
                    .ir
                    .inst(i)
                    .is_some_and(|x| !x.op.is_phi() && !x.op.is_exception())
            });
            let starts_exit = first.is_some_and(|i| {
                self.cx
                    .ir
                    .inst(i)
                    .is_some_and(|x| matches!(x.op, Op::MonitorExit { obj } if obj == lock))
            });
            for &i in &block.insts {
                match self.cx.inst(i)?.op {
                    Op::MonitorExit { obj } if obj == lock && Some(i) != first => return Ok(None),
                    Op::MonitorEnter { obj } if obj == lock && i != enter => return Ok(None),
                    _ => {}
                }
            }
            let mut leaves = matches!(block.term, Terminator::Return(_));
            let mut stays = false;
            for s in block.succs.iter().filter(|s| !s.edge.is_catch()) {
                if inside.contains(&s.block) {
                    stays = true;
                } else {
                    leaves = true;
                }
            }
            if starts_exit {
                if stays || !leaves {
                    return Ok(None);
                }
                if let Some(i) = first {
                    exits.push(i);
                }
            } else if leaves {
                return Ok(None);
            }
        }
        Ok(Some(exits))
    }

    fn finish(self) -> Result<Hier> {
        let entry = self.live_at(self.cx.ir.entry).ok_or(Error::Malformed {
            what: "the method entry lies inside a region",
            block: Some(self.cx.ir.entry),
        })?;
        let mut nodes: Vec<NodeId> = (0..self.nodes.len()).filter(|&n| self.is_live(n)).collect();
        for &n in &nodes {
            let b = self.entry_of(n);
            if matches!(self.nodes.get(n).map(|x| &x.kind), Some(NodeKind::Block(_)))
                && self.cx.exception_value(b).is_some()
            {
                return Err(Error::ExceptionCycle { handler: b });
            }
        }
        nodes.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        Ok(Hier {
            nodes: self.nodes,
            root: Region { entry, nodes },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    fn random_list(rng: &mut Rng, max: u64) -> Vec<Catch> {
        let n = rng.next(max + 1);
        (0..n)
            .map(|_| Catch {
                // Mostly typed entries, now and then a catch-all.
                ty: match rng.next(4) {
                    0 => None,
                    t => Some(TypeId(t as u32)),
                },
                handler: BlockId(rng.next(3) as u32),
            })
            .collect()
    }

    #[test]
    fn the_suffix_tables_match_the_nesting_definition() {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        for _ in 0..20_000 {
            let k = random_list(&mut rng, 4);
            let list = random_list(&mut rng, 5);
            // Often make k a real nesting of the list: own entries, then a suffix.
            if rng.next(2) == 0 && !list.is_empty() {
                let cut = rng.next(list.len() as u64 + 1) as usize;
                let mut own = random_list(&mut rng, 2);
                own.extend(list.get(cut..).unwrap_or(&[]).iter().copied());
                let k2 = own;
                for strict in [true, false] {
                    let mut work = 0;
                    assert_eq!(
                        nest_suffixes(&k2, &list, strict, &mut work),
                        reference::suffixes(&k2, &list, strict),
                        "{k2:?} in {list:?} strict {strict}"
                    );
                }
            }
            for strict in [true, false] {
                let mut work = 0;
                assert_eq!(
                    nest_suffixes(&k, &list, strict, &mut work),
                    reference::suffixes(&k, &list, strict),
                    "{k:?} in {list:?} strict {strict}"
                );
                assert_eq!(
                    nests_in(&k, &list, strict, &mut work),
                    reference::nested(&k, &list, strict)
                );
            }
        }
    }

    #[test]
    fn long_catch_lists_cost_work_linear_in_each_split() {
        // Two 256-entry lists: one table is at most splits x (list + rest) comparisons.
        let list: Vec<Catch> = (0..256)
            .map(|t| Catch {
                ty: Some(TypeId(t)),
                handler: BlockId(1),
            })
            .collect();
        let k: Vec<Catch> = (0..256)
            .map(|t| Catch {
                ty: Some(TypeId(1000 + t)),
                handler: BlockId(2),
            })
            .collect();
        let mut work = 0;
        let ok = nest_suffixes(&k, &list, true, &mut work);
        assert_eq!(ok.len(), 257);
        assert!(work < 4 * 256 * 512, "{work}");
    }
}
