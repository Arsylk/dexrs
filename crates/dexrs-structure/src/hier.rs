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
//! handler of the form `Exception e; MonitorExit m; throw e` is a monitor handler (javac
//! and d8 make it cover itself, R8 does not), and its key's region becomes a
//! `synchronized` statement.
//!
//! A `synchronized` body is the code that runs while the lock is held, not only the code
//! the handler covers: R8 trims the handler's ranges to the instructions that can throw,
//! so the `if` before an early exit and the exit itself carry no catch edge. The body is
//! every node the code after the `MonitorEnter` reaches by normal edges up to the blocks
//! that release the lock: blocks whose first instruction that can throw is `MonitorExit`
//! of the lock. A releasing block after which no instruction can throw ends the body
//! inside the statement (its `return`, `throw` or jump stays there); one followed by code
//! that can throw is the statement's join, after it. Either way its `MonitorExit` is
//! removed. A releasing block that ends in `throw` must throw to exactly the chain the
//! statement's exceptions escape with, the monitor handler's rethrow's: the printed
//! `throw` leaves the statement and goes on with that chain, so any other catch list
//! (another handler, or the monitor handler itself, which would release the lock a second
//! time) fails the region. The nodes the handler covers must all lie in a body, and every
//! other node of a body must be one through which nothing escapes; a region nested in it
//! on the same lock (R8 inlines a synchronized method into another holding the lock) is
//! formed first and its monitor operations are its own.
//!
//! Catch lists are compared modulo shadowing ([`shadows`]): d8 and R8 drop an entry that
//! an earlier one catches all of (a catch-all, the same class, a superclass), so a range
//! inside `try { .. } catch (IOException e)` that a `catch (FileNotFoundException e)`
//! encloses lists only the `IOException` handler, and a `finally` handler's range lists
//! nothing past its catch-all. A monitor handler may also be entered through several
//! catch-all handlers that merge into its `monitor-exit` (R8 splits the body's ranges);
//! their keys are all the region's. A rethrow that the monitor handler itself covers (one
//! catch-all into it, or into one of the merged handlers) names no enclosing chain.
//!
//! The collapsed regions form a tree: the root region holds the method's top-level nodes,
//! a `Try` node holds its body and its clause regions, a `Sync` node its body. Each region
//! is single-entry, and every edge between nodes enters a node at its entry block, so an
//! edge is resolved by its target block.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ir::{BlockId, Catch, InstId, Op, Terminator, ValueId};
use dexrs_model::{Subtype, TypeId};

use crate::cx::{Cx, IrEdge, PhiCopy};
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
    /// The `finally` block, when the last catch-all handler is one.
    pub finally: Option<FinallyNode>,
    /// The exits of the body and clauses into a copy of the `finally` body absorbed whole,
    /// each with the copy's exit edge, whose jump they take.
    pub redirect: Vec<(IrEdge, IrEdge)>,
    /// The nodes the statement absorbed without laying them out: copies of the `finally`
    /// body and blocks that only rethrow.
    pub absorbed: Vec<NodeId>,
    /// When this `try` wraps a `synchronized` statement whose lock may be `null`, check
    /// `lock == null` before entering `try`.
    pub null_guard: Option<(InstId, ValueId)>,
}

/// The `finally` block of a `try`: the catch-all handler's code without its rethrow.
pub(crate) struct FinallyNode {
    pub handler: BlockId,
    pub region: Region,
    /// Blocks of the handler's code that end in the rethrow: their `throw` ends the
    /// `finally` block instead.
    pub throw_ends: BTreeSet<BlockId>,
    /// Blocks that hold nothing but the rethrow: the edges into them end the block.
    pub rethrow_blocks: BTreeSet<BlockId>,
}

/// A recognised `finally`, before it is installed.
struct FinallyPlan {
    side: crate::finally::HandlerSide,
    copies: Vec<crate::finally::CopyMatch>,
    /// The live nodes wholly inside copies.
    absorbed: BTreeSet<NodeId>,
    /// The nodes of the blocks that only rethrow.
    rethrow_nodes: BTreeSet<NodeId>,
    redirect: Vec<(IrEdge, IrEdge)>,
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
    /// The locks it releases: one, or the operands of [`Self::phi`].
    locks: Vec<ValueId>,
    /// The phi of the handler's entry block that its `MonitorExit` releases, when R8
    /// shares one handler between regions on different locks (each catch edge brings the
    /// lock of the region it leaves).
    phi: Option<InstId>,
    /// Its blocks, the handler entry first, up to the one that releases the lock.
    blocks: Vec<BlockId>,
    /// The blocks after the release, which run code before the rethrow (method tracing
    /// that instruments every exit): the `catch (Throwable)` clause of a `try` around the
    /// `synchronized` statement. Empty for javac's and d8's handler.
    tail: Vec<BlockId>,
    /// Whether `tail` is non-empty and the lock may be `null` (so `wrap_sync` emits a
    /// null check before the `try`).
    null_guard: bool,
    /// A tail-merged `phi; throw` block shared with other predecessors (kept live unless
    /// every normal predecessor of it is an absorbed monitor handler).
    shared_rethrow: Option<BlockId>,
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

/// The suffixes of a set of catch lists, as a trie read from the end of a list: a
/// non-empty suffix is its first entry followed by a shorter suffix, so one walk from the
/// end of any list finds every suffix of it that is one of the set, in time linear in its
/// length.
struct SuffixKeys {
    /// The suffix made of an entry followed by the suffix with the given id; id 0 is the
    /// empty suffix.
    cons: HashMap<(Catch, usize), usize>,
    /// Whether each suffix is a whole list of the set.
    whole: Vec<bool>,
}

impl SuffixKeys {
    /// The suffixes of `lists`; the empty list is always one of the set.
    fn new<'l>(lists: impl Iterator<Item = &'l [Catch]>) -> Self {
        let mut s = Self {
            cons: HashMap::new(),
            whole: vec![true],
        };
        for list in lists {
            let mut cur = 0;
            for &c in list.iter().rev() {
                let fresh = s.whole.len();
                cur = *s.cons.entry((c, cur)).or_insert(fresh);
                if cur == fresh {
                    s.whole.push(false);
                }
            }
            if let Some(w) = s.whole.get_mut(cur) {
                *w = true;
            }
        }
        s
    }

    /// For each position `m` in `0..=list.len()`, whether `list[m..]` is a list of the set.
    fn of(&self, list: &[Catch]) -> Vec<bool> {
        let mut out = vec![false; list.len() + 1];
        let mut cur = 0;
        if let Some(slot) = out.get_mut(list.len()) {
            *slot = self.whole.first().copied().unwrap_or(false);
        }
        for (m, c) in list.iter().enumerate().rev() {
            // No longer suffix is in the set once a shorter one is not a suffix of one.
            let Some(&next) = self.cons.get(&(*c, cur)) else {
                break;
            };
            cur = next;
            if let Some(slot) = out.get_mut(m) {
                *slot = self.whole.get(cur).copied().unwrap_or(false);
            }
        }
        out
    }
}

/// The longest catch list structured: a longer one fails with [`Error::TryNesting`].
const MAX_CATCHES: usize = 256;

/// Whether an earlier catch entry of type `own` shadows a later one of type `x`: a
/// catch-all catches everything, and a class catches itself and its subclasses, so no
/// exception ever reaches the later entry. d8 and R8 drop shadowed entries from a catch
/// list: a range inside `try { .. } catch (IOException e)` that a `catch
/// (FileNotFoundException e)` encloses lists only the `IOException` handler.
/// `sub(x, o)` says whether class `x` is known to be a subtype of class `o`.
fn shadows(
    own: Option<TypeId>,
    x: Option<TypeId>,
    sub: &mut dyn FnMut(TypeId, TypeId) -> bool,
) -> bool {
    match (own, x) {
        (None, _) => true,
        (Some(o), Some(t)) => o == t || sub(t, o),
        (Some(_), None) => false,
    }
}

/// Whether a block whose catch list is `k` can sit directly in a position whose chain is
/// `tail`, or inside a `try` there: `k` is `tail`, or `own ++ tail` with the entries of
/// `tail` that `own` shadows ([`shadows`]) left out, for a non-empty prefix `own` of `k`.
/// With `strict`, `own` holds no catch-all (which would shadow everything, so any `tail`
/// follows it vacuously), and `own` followed by nothing nests only in the empty tail.
/// Entry `m` of the result answers this for `tail = list[m..]`,
/// for every `m` in `0..=list.len()`; `work` counts the entries and subtype pairs
/// compared.
///
/// For one split of `k` into `own` and `rest`, the entries of `list[m..]` that `own`
/// does not shadow must be exactly `rest`: the last `rest.len()` unshadowed entries of
/// `list` must equal `rest`, and `m` must lie after the one before them and at or before
/// the first of them. So each split costs one walk from the end of `list`; whether an
/// entry of `list` is shadowed is kept per entry and only tested against the own entries
/// added since, as `own` grows by one entry per split.
fn nest_suffixes(
    k: &[Catch],
    list: &[Catch],
    strict: bool,
    work: &mut u64,
    sub: &mut dyn FnMut(TypeId, TypeId) -> bool,
) -> Vec<bool> {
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
    // The own entries so far (none is a catch-all), and per entry of `list` whether one of
    // them shadows it and how many of them it was tested against.
    let mut own: Vec<Option<TypeId>> = Vec::new();
    let mut shadowed = vec![false; len];
    let mut tested = vec![0usize; len];
    let mut found: Vec<usize> = Vec::new();
    for j in 1..=splits {
        let Some(c) = k.get(j - 1) else { break };
        own.push(c.ty);
        let rest = k.get(j..).unwrap_or(&[]);
        let r = rest.len();
        // The last r + 1 positions of `list` whose entries `own` does not shadow.
        found.clear();
        let mut p = len;
        while p > 0 && found.len() <= r {
            p -= 1;
            *work += 1;
            let Some(entry) = list.get(p) else { continue };
            let (Some(sh), Some(seen)) = (shadowed.get_mut(p), tested.get_mut(p)) else {
                continue;
            };
            while !*sh && *seen < own.len() {
                if let Some(&earlier) = own.get(*seen) {
                    *work += 1;
                    *sh = shadows(earlier, entry.ty, sub);
                }
                *seen += 1;
            }
            if !*sh {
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
        // With nothing left after `own`, `own` must shadow the whole tail; strictly only
        // the empty one, since `own` shadowing a whole non-empty tail says no more about
        // it than a catch-all would (`[CE, Exception]` follows any chain of `Exception`
        // subclasses).
        let lo = if strict && r == 0 {
            len
        } else {
            found.get(r).map_or(0, |&q| q + 1)
        };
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

/// Whether the code of a handler whose catch list is `q` names the chain `list[m..]`
/// that encloses a `try` with the clauses `list[..m]`, for every `m` in `0..=list.len()`:
/// `list[m..]` is `q` itself, or `q` without the entries `list[..m]` shadows
/// ([`shadows`]) when something of `q` remains, or, with `full`, even when nothing does
/// (a `finally` whose catch-all the own clauses shadow entirely). Kotlin nests `catch (e:
/// CancellationException) { throw e }` inside a `try` that catches it too, so the inner
/// clauses' code names the outer chain without its shadowed entry, and the inner catch
/// list drops the entries its own clauses shadow. `work` counts the entries compared.
fn named_suffixes(
    q: &[Catch],
    list: &[Catch],
    full: bool,
    work: &mut u64,
    sub: &mut dyn FnMut(TypeId, TypeId) -> bool,
) -> Vec<bool> {
    let len = list.len();
    let mut out = vec![false; len + 1];
    // Which entries of `q` the own entries `list[..m]` shadow, and how many remain.
    let mut shadowed = vec![false; q.len()];
    let mut left = q.len();
    for m in 0..=len {
        if m > 0 {
            if let Some(o) = list.get(m - 1) {
                for (x, sh) in q.iter().zip(shadowed.iter_mut()) {
                    *work += 1;
                    if !*sh && shadows(o.ty, x.ty, sub) {
                        *sh = true;
                        left -= 1;
                    }
                }
            }
        }
        let tail = list.get(m..).unwrap_or(&[]);
        let literal = tail == q;
        let restored = (left > 0 || full)
            && left == tail.len()
            && q.iter()
                .zip(&shadowed)
                .filter(|(_, sh)| !**sh)
                .map(|(x, _)| x)
                .eq(tail.iter());
        *work += q.len() as u64 + 1;
        if let Some(slot) = out.get_mut(m) {
            *slot = literal || restored;
        }
    }
    out
}

/// Whether `k` nests in `tail` ([`nest_suffixes`] for the whole of `tail`).
fn nests_in(
    k: &[Catch],
    tail: &[Catch],
    strict: bool,
    work: &mut u64,
    sub: &mut dyn FnMut(TypeId, TypeId) -> bool,
) -> bool {
    nest_suffixes(k, tail, strict, work, sub)
        .first()
        .copied()
        .unwrap_or(false)
}

/// The reference definitions [`nest_suffixes`] computes, one tail at a time.
#[cfg(test)]
pub(crate) mod reference {
    use dexrs_ir::Catch;
    use dexrs_model::TypeId;

    fn shadowed(c: &Catch, own: &[Catch], sub: &dyn Fn(TypeId, TypeId) -> bool) -> bool {
        own.iter().any(|o| match (o.ty, c.ty) {
            (None, _) => true,
            (Some(a), Some(b)) => a == b || sub(b, a),
            (Some(_), None) => false,
        })
    }

    pub(crate) fn nested(
        k: &[Catch],
        tail: &[Catch],
        strict: bool,
        sub: &dyn Fn(TypeId, TypeId) -> bool,
    ) -> bool {
        if k == tail {
            return true;
        }
        (1..=k.len()).any(|j| {
            let (own, rest) = k.split_at(j);
            if strict && own.iter().any(|c| c.ty.is_none()) {
                return false;
            }
            if strict && rest.is_empty() && !tail.is_empty() {
                return false;
            }
            let mut filtered = tail.iter().filter(|c| !shadowed(c, own, sub));
            rest.iter().all(|r| filtered.next() == Some(r)) && filtered.next().is_none()
        })
    }

    pub(crate) fn suffixes(
        k: &[Catch],
        list: &[Catch],
        strict: bool,
        sub: &dyn Fn(TypeId, TypeId) -> bool,
    ) -> Vec<bool> {
        (0..=list.len())
            .map(|m| nested(k, list.get(m..).unwrap_or(&[]), strict, sub))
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
    /// Whether all of the key is its own clauses and the last one is a catch-all: nothing
    /// escapes the body, and the parent is the chain the clauses' code lies in.
    catch_all: bool,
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
    /// The monitor handler entered at each handler block.
    monitor_by_handler: HashMap<BlockId, usize>,
    /// The nodes created with each escape key, in creation order (live or not).
    by_escape: HashMap<KeyId, Vec<NodeId>>,
    /// The evidence of each handler named by a catch list, once computed.
    evidence: HashMap<BlockId, BTreeSet<KeyId>>,
    /// The monitor facts of each lock value, computed once for all locks.
    locks: Option<HashMap<ValueId, LockFacts>>,
    /// Normal-exit blocks whose `MonitorExit` releases a phi over locked values (R8/Redex
    /// tail-merged exits): block -> (exit inst, predecessor block -> lock value).
    phi_releases: HashMap<BlockId, (InstId, HashMap<BlockId, ValueId>)>,
    /// The predecessors of each of those blocks that a region on their lock covers.
    phi_covered: HashMap<BlockId, BTreeSet<BlockId>>,
    /// The last monitor handler whose region leads to each of those blocks.
    phi_owner: HashMap<BlockId, BlockId>,
    /// The handler that stands for each handler that does the same.
    alias: HashMap<BlockId, BlockId>,
    /// The values some `MonitorEnter` of the method locks.
    locked: BTreeSet<ValueId>,
    /// Tail-merged `phi; throw` blocks named by collapsed monitor handlers.
    shared_rethrows: BTreeSet<BlockId>,
    /// Whether a key's parent may come from its handlers' evidence.
    evidence_parents: bool,
    /// Whether the keys of `try` statements inside a catch clause stand for the chain they
    /// lie in ([`Self::lift`]) when the clause's own chain is chosen, and a key ending in a
    /// catch-all whose handler lies outside a clause is that clause's chain rather than a
    /// `try` inside it. Tried after the builds without it, which every method that they
    /// structure keeps.
    lift_nested: bool,
    /// Whether a handler's evidence may also come from the rules for rethrow trampolines,
    /// split catch headers and inlined `finally` copies on a `return` out of a clause
    /// ([`Self::evidence`]). Only with [`Self::lift_nested`], tried after every build
    /// without it, so that each method those builds structure keeps its tree.
    evidence_ext: bool,
    /// The keys below this one are catch lists of blocks of the method; the others are
    /// chains interned while keys are split.
    real_keys: KeyId,
    /// The suffixes of the keys below `real_keys`, built when a lifting build first asks
    /// which suffixes of a list are such keys.
    real_suffixes: Option<SuffixKeys>,
    /// Whether one caught class is known to be a subtype of another ([`shadows`]),
    /// memoised per pair.
    sub_memo: HashMap<(TypeId, TypeId), bool>,
}

/// Whether class `x` is known to be a subtype of class `o`, memoised in `memo`.
fn subtype_memo(
    program: &dexrs_model::Program<'_>,
    memo: &mut HashMap<(TypeId, TypeId), bool>,
    x: TypeId,
    o: TypeId,
) -> bool {
    *memo
        .entry((x, o))
        .or_insert_with(|| program.is_subtype(x, o) == Subtype::Yes)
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
    /// The blocks that release the lock first ([`Release`]), with their `MonitorExit`s: a
    /// block may release one lock twice, for a region and the one around it.
    releases: HashMap<BlockId, Vec<(InstId, Release)>>,
    /// The nearest start dominating each block visited so far (`None`: no start).
    nearest: HashMap<BlockId, Option<usize>>,
}

/// A block other than a handler whose first instruction that can throw is a
/// `MonitorExit` of the lock (phis and instructions that cannot throw may precede it:
/// R8 moves constants and arithmetic before the exit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    /// No instruction after the `MonitorExit` can throw: the block ends a `synchronized`
    /// body inside it, its `return`, `throw` or jump inside the statement (a `throw` only
    /// when its catch list is the chain the statement escapes with).
    Tail,
    /// Code that can throw follows the `MonitorExit` (javac and R8 leave the code after
    /// the statement in the block that releases): the block is the statement's join and
    /// lies after it, only its `MonitorExit` removed.
    Join,
}

/// Builds the region tree of the method ([`build_tries`]). When no tree forms, or one that
/// leaves a `monitor-enter` without its statement, it is built again with the accesses of
/// objects known not to be null taken as code that cannot throw, since R8 leaves them out of
/// the ranges of the handlers around them, and with the handlers R8 split into copies that do
/// the same taken as one ([`Builder::same_handlers`], [`Builder::one_monitor_key`]). That
/// tree stands only when it leaves none.
pub(crate) fn build(cx: &mut Cx<'_, '_>) -> Result<Hier> {
    let raw = |cx: &Cx<'_, '_>| {
        cx.ir
            .insts
            .iter()
            .enumerate()
            .filter(|(_, x)| matches!(x.op, Op::MonitorEnter { .. }))
            .filter_map(|(k, _)| InstId::from_index(k))
            .any(|i| !cx.removed(i))
    };
    let saved = cx.ledger.clone();
    let first = build_tries(cx);
    let done = match &first {
        Ok(_) => !raw(cx),
        Err(e) => matches!(e, Error::Budget),
    };
    if done || !second_differs(cx)? {
        return first;
    }
    let ledger = std::mem::replace(&mut cx.ledger, saved);
    cx.second_try = true;
    match build_tries(cx) {
        Ok(h) if !raw(cx) => Ok(h),
        _ => {
            cx.second_try = false;
            cx.ledger = ledger;
            first
        }
    }
}

/// Whether the rules of a second build can apply at all: a handler covers something, and an
/// uncovered block accesses an object, or two handlers go on to one block.
fn second_differs(cx: &mut Cx<'_, '_>) -> Result<bool> {
    cx.charge(cx.ir.blocks.len() as u64 + 1)?;
    let ir = cx.ir;
    let handlers: BTreeSet<BlockId> = ir
        .blocks
        .iter()
        .flat_map(|b| b.catches.iter().map(|c| c.handler))
        .collect();
    let mut onto: BTreeSet<BlockId> = BTreeSet::new();
    let shared = handlers.iter().any(|&h| {
        ir.block(h)
            .is_some_and(|b| matches!(b.term, Terminator::Goto(to) if !onto.insert(to)))
    });
    let accesses = |i: &InstId| {
        ir.inst(*i).is_some_and(|i| {
            matches!(
                i.op,
                Op::InstanceGet { .. } | Op::InstancePut { .. } | Op::ArrayLength { .. }
            )
        })
    };
    Ok(!handlers.is_empty()
        && (shared
            || ir
                .blocks
                .iter()
                .any(|b| b.catches.is_empty() && b.insts.iter().any(accesses))))
}

/// Builds the region tree of the method. A monitor handler that does not cover itself
/// (R8 drops the range javac and d8 put around the handler's own `monitor-exit`) is
/// recognised too; when its region does not match after all, the tree is built again
/// with that handler taken as an ordinary catch-all.
fn build_tries(cx: &mut Cx<'_, '_>) -> Result<Hier> {
    let saved = cx.ledger.clone();
    // The values some MonitorEnter locks, once for every build.
    cx.charge(cx.ir.insts.len() as u64 + 1)?;
    let locked: BTreeSet<ValueId> = cx
        .ir
        .insts
        .iter()
        .filter_map(|inst| match inst.op {
            Op::MonitorEnter { obj } => Some(obj),
            _ => None,
        })
        .collect();
    let all_relaxed: BTreeSet<BlockId> = cx
        .ir
        .block_ids()
        .filter(|&b| cx.exception_value(b).is_some() && relaxed_handler(cx, b))
        .collect();
    let mut plain: BTreeSet<BlockId> = BTreeSet::new();
    // Why each handler in `plain` became an ordinary catch-all.
    let mut demoted: Vec<(BlockId, &'static str)> = Vec::new();
    let mut first: Option<Error> = None;
    // The plain build of the stage before these rules comes last, so that no method
    // these rules would fail is lost. Lifting the keys of `try` statements inside catch
    // clauses comes after every build without it, so that each method those builds
    // structure keeps its tree; the extended evidence rules come after those.
    let mut tries: Vec<(bool, bool, u8)> = Vec::new();
    let lifted = [
        (false, true, 1),
        (true, true, 1),
        (false, true, 2),
        (true, true, 2),
    ];
    for _ in 0..8 {
        match build_with(cx, &locked, &plain, false, 0) {
            Err(Error::Monitor { handler, why })
                if all_relaxed.contains(&handler) && plain.insert(handler) =>
            {
                demoted.push((handler, why));
                cx.ledger = saved.clone();
            }
            Err(e) if !matches!(e, Error::Budget) => {
                first.get_or_insert(e);
                tries = vec![(false, true, 0), (true, false, 0), (true, true, 0)];
                tries.extend(lifted);
                break;
            }
            Ok(h) => {
                cx.ledger.monitor_catch_alls = demoted;
                return Ok(h);
            }
            Err(e) => return Err(e),
        }
    }
    if tries.is_empty() {
        tries = vec![(true, false, 0), (true, true, 0)];
        tries.extend(lifted);
    }
    for (all, evidence, lift) in tries {
        cx.ledger = saved.clone();
        let set = if all { &all_relaxed } else { &plain };
        match build_with(cx, &locked, set, evidence, lift) {
            Err(e) if !matches!(e, Error::Budget) => {
                first.get_or_insert(e);
            }
            Ok(h) => {
                if all {
                    for &b in &all_relaxed {
                        if !demoted.iter().any(|d| d.0 == b) {
                            demoted.push((b, "another region fails while it is a monitor handler"));
                        }
                    }
                }
                cx.ledger.monitor_catch_alls = demoted;
                return Ok(h);
            }
            Err(e) => return Err(e),
        }
    }
    cx.ledger = saved;
    Err(first.unwrap_or(Error::Budget))
}

/// Whether handler block `h` is a monitor handler only by the relaxed rule: its
/// `monitor-exit` is not covered by `h` itself.
fn relaxed_handler(cx: &Cx<'_, '_>, h: BlockId) -> bool {
    let mut cur = h;
    for _ in 0..6 {
        let Some(blk) = cx.ir.block(cur) else {
            return false;
        };
        if blk.catches.iter().any(|c| c.handler == h) {
            return false;
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            _ => return true,
        }
    }
    true
}

/// One build: `locked` holds the values some `MonitorEnter` locks; the handlers in `plain`
/// are ordinary catch-alls; with `evidence`, a key's parent chain may be the one its
/// handlers' code names rather than the rest of the key; with `lift` 1 or more, the keys
/// of `try` statements inside a catch clause stand for the chain they lie in
/// (`Builder::lift_nested`), and with 2 the extended evidence rules apply too
/// (`Builder::evidence_ext`).
fn build_with(
    cx: &mut Cx<'_, '_>,
    locked: &BTreeSet<ValueId>,
    plain: &BTreeSet<BlockId>,
    evidence: bool,
    lift: u8,
) -> Result<Hier> {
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
        monitor_by_handler: HashMap::new(),
        by_escape: HashMap::new(),
        evidence: HashMap::new(),
        locks: None,
        phi_releases: HashMap::new(),
        phi_covered: HashMap::new(),
        phi_owner: HashMap::new(),
        alias: HashMap::new(),
        locked: locked.clone(),
        shared_rethrows: BTreeSet::new(),
        evidence_parents: evidence,
        lift_nested: lift >= 1,
        evidence_ext: lift >= 2,
        real_keys: 0,
        real_suffixes: None,
        sub_memo: HashMap::new(),
    };
    b.same_handlers()?;
    b.init(locked)?;
    b.drop_unreached_handlers()?;
    b.find_monitors(plain, locked)?;
    b.one_monitor_key()?;
    b.real_keys = b.keys.lists.len();
    let plans = b.plan_keys()?;
    let order = b.order(&plans)?;
    for k in order {
        b.collapse(k, &plans)?;
    }
    b.release_shared_exits()?;
    b.absorb_dead_shared_rethrows()?;
    if plain.is_empty() {
        b.collapse_swallowed_syncs()?;
    }
    b.finish()
}

impl Builder<'_, '_, '_> {
    /// The key of catch list `catches`, each handler named by the one that stands for it.
    fn key_of(&mut self, catches: &[Catch]) -> KeyId {
        if self.alias.is_empty() {
            return self.keys.intern(catches);
        }
        let list: Vec<Catch> = catches
            .iter()
            .map(|c| Catch {
                ty: c.ty,
                handler: self.alias.get(&c.handler).copied().unwrap_or(c.handler),
            })
            .collect();
        self.keys.intern(&list)
    }

    /// In a second build, lets one handler stand for the others that catch the same types
    /// and only go on to the same block with the same values ([`Self::same_handler`]): R8
    /// splits a range between registers that hold one variable, with a copy of the handler
    /// for each part. The copies are never emitted. Handlers that lead to a `monitor-exit`
    /// are left to [`Self::merged_monitors`].
    fn same_handlers(&mut self) -> Result<()> {
        if !self.cx.second_try {
            return Ok(());
        }
        let mut into: BTreeMap<BlockId, Vec<BlockId>> = BTreeMap::new();
        for h in self.handlers() {
            self.cx.charge(4)?;
            if let Terminator::Goto(to) = self.cx.block(h)?.term {
                if !self.cx.has_phis(h) {
                    into.entry(to).or_default().push(h);
                }
            }
        }
        for (to, group) in into {
            if group.len() < 2 || self.leads_to_release(to)? {
                continue;
            }
            let mut first: Vec<BlockId> = Vec::new();
            for h in group {
                let mut found = None;
                for &a in &first {
                    self.cx.charge(4)?;
                    if self.caught_by(a)? == self.caught_by(h)? && self.same_handler(a, h)? {
                        found = Some(a);
                        break;
                    }
                }
                match found {
                    Some(a) => {
                        self.alias.insert(h, a);
                    }
                    None => first.push(h),
                }
            }
        }
        Ok(())
    }

    /// The types handler `h` catches, anywhere.
    fn caught_by(&mut self, h: BlockId) -> Result<BTreeSet<Option<TypeId>>> {
        let preds = &self.cx.block(h)?.preds;
        self.cx.charge(preds.len() as u64 + 1)?;
        Ok(preds
            .iter()
            .filter_map(|p| match p.edge {
                dexrs_ir::EdgeKind::Catch(t) => Some(t),
                _ => None,
            })
            .collect())
    }

    /// Whether block `b` starts, phis aside, with a `MonitorExit`, itself or through blocks
    /// that hold only phis.
    fn leads_to_release(&self, b: BlockId) -> Result<bool> {
        let mut cur = b;
        for _ in 0..4 {
            let blk = self.cx.block(cur)?;
            let first = blk
                .insts
                .iter()
                .filter_map(|&i| self.cx.ir.inst(i))
                .find(|x| !x.op.is_phi());
            match (first.map(|x| x.op), blk.term) {
                (Some(Op::MonitorExit { .. }), _) => return Ok(true),
                (None, Terminator::Goto(next)) => cur = next,
                _ => return Ok(false),
            }
        }
        Ok(false)
    }

    /// In a second build, gives the ranges of the several catch-all handlers that lead to
    /// one monitor handler one key, as if one handler covered them: code between the two
    /// parts of a body lies in either.
    fn one_monitor_key(&mut self) -> Result<()> {
        if !self.cx.second_try {
            return Ok(());
        }
        let before = self.alias.len();
        for (&h, &m) in &self.monitor_by_handler {
            let first = self
                .monitors
                .get(m)
                .filter(|m| m.phi.is_none())
                .and_then(|m| m.blocks.first().copied());
            if let Some(a) = first.filter(|&a| a != h) {
                self.alias.insert(h, a);
            }
        }
        if self.alias.len() == before {
            return Ok(());
        }
        let old = self.keys.lists.len();
        let mut to: Vec<KeyId> = Vec::with_capacity(old);
        for k in 0..old {
            let list = self.keys.list(k).to_vec();
            self.cx.charge(list.len() as u64 + 1)?;
            to.push(self.key_of(&list));
        }
        let renamed = |k: KeyId| to.get(k).copied().unwrap_or(k);
        for k in self.block_key.iter_mut().flatten() {
            *k = renamed(*k);
        }
        for m in &mut self.monitors {
            m.rethrow_key = renamed(m.rethrow_key);
        }
        self.by_escape.clear();
        for (id, n) in self.nodes.iter_mut().enumerate() {
            n.escape = n.escape.map(renamed);
            if let Some(k) = n.escape {
                self.by_escape.entry(k).or_default().push(id);
            }
        }
        Ok(())
    }

    /// Removes the `MonitorExit` of each exit R8 merged from regions on several locks, once
    /// every way into it comes from a region on the lock it then releases.
    fn release_shared_exits(&mut self) -> Result<()> {
        for (jb, covered) in std::mem::take(&mut self.phi_covered) {
            let Some((exit, pred_locks)) = self.phi_releases.get(&jb) else {
                continue;
            };
            if pred_locks.keys().any(|p| !covered.contains(p)) {
                return Err(Error::Monitor {
                    handler: self.phi_owner.get(&jb).copied().unwrap_or(jb),
                    why: "a shared monitor-exit has an unlocked predecessor",
                });
            }
            self.cx.remove(*exit, Removal::MonitorExit);
        }
        Ok(())
    }

    fn init(&mut self, locked: &BTreeSet<ValueId>) -> Result<()> {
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
                // (a field of `this`, a string constant). A block that only releases a
                // lock before it returns or jumps is the end of a `synchronized` body
                // (javac leaves `monitor-exit; return` out of the monitor handler's range,
                // in a catch clause too); its `MonitorExit` goes with the statement, or
                // stays raw and the method falls back.
                (self.cx.may_throw_unsafe(blk) && !self.releases_only(blk, locked)?).then_some(ROOT)
            } else if self.cx.may_throw(blk) {
                Some(self.key_of(&block.catches))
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
            self.live.push(!self.alias.contains_key(&blk));
            if let Some(slot) = self.entry_node.get_mut(blk.index()) {
                *slot = Some(id);
            }
        }
        // Block node ids equal block indices.
        for blk in self.cx.ir.block_ids() {
            for p in &self.cx.block(blk)?.preds {
                if !p.edge.is_catch() && !self.alias.contains_key(&p.block) {
                    if let Some(set) = self.preds.get_mut(blk.index()) {
                        set.insert(p.block.index());
                    }
                }
            }
        }
        Ok(())
    }

    /// Removes the handlers no exception reaches once a `NewInstance` prints as part of the
    /// `new` expression at its `<init>`: R8 splits a range between the two, so that a block
    /// may cover nothing but the allocation, and allocating throws only an `Error`. Such a
    /// handler goes, with the code only it leads to, when it catches subclasses of
    /// `Exception`, or when the handler that covers the `<init>`, where the allocation
    /// prints, does the same with the exception ([`Self::same_handler`]).
    fn drop_unreached_handlers(&mut self) -> Result<()> {
        for &b in self.alias.keys() {
            self.cx.ledger.handler_blocks.push(b);
        }
        self.cx.ledger.handler_blocks.sort_unstable();
        for h in self.handlers() {
            if self.alias.contains_key(&h) {
                continue;
            }
            let preds = self.cx.block(h)?.preds.clone();
            self.cx.charge(preds.len() as u64 + 1)?;
            let mut reached = false;
            for p in &preds {
                let covered = p.block.index();
                let dexrs_ir::EdgeKind::Catch(ty) = p.edge else {
                    reached = true;
                    break;
                };
                if self.block_key.get(covered).copied().flatten().is_some()
                    || !self.unreached_by_allocation(h, ty, p.block)?
                {
                    reached = true;
                    break;
                }
            }
            if reached {
                continue;
            }
            for b in self.dominated_except(h, &|_| false)? {
                self.cx.ledger.handler_blocks.push(b);
                let Some(n) = self.entry_node.get(b.index()).copied().flatten() else {
                    continue;
                };
                if let Some(l) = self.live.get_mut(n) {
                    *l = false;
                }
                for e in self.cx.normal_edges(b)? {
                    let to = self.cx.edge_target(e)?;
                    if let Some(set) = self.preds.get_mut(to.index()) {
                        set.remove(&n);
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether no exception of the allocations of block `b`, which holds no other code that
    /// can throw, needs handler `h`, which catches `ty` there.
    fn unreached_by_allocation(
        &mut self,
        h: BlockId,
        ty: Option<TypeId>,
        b: BlockId,
    ) -> Result<bool> {
        let program = self.cx.program;
        let exception = program.symbols().lookup_type("Ljava/lang/Exception;");
        let no_error = |t: Option<TypeId>| {
            t.zip(exception)
                .is_some_and(|(t, e)| program.is_subtype(t, e) == Subtype::Yes)
        };
        if no_error(ty) {
            return Ok(true);
        }
        let ir = self.cx.ir;
        for &i in &self.cx.block(b)?.insts {
            let Op::NewInstance { dst, .. } = self.cx.inst(i)?.op else {
                continue;
            };
            self.cx.charge(ir.insts.len() as u64)?;
            let mut inits = 0;
            for q in ir.block_ids() {
                let block = self.cx.block(q)?;
                let init = block.insts.iter().any(|&x| {
                    ir.inst(x)
                        .and_then(|x| crate::cx::init_receiver(ir, program.symbols(), &x.op))
                        .is_some_and(|(recv, _)| recv == dst)
                });
                if !init {
                    continue;
                }
                inits += 1;
                let first = block.catches.iter().find(|c| !no_error(c.ty));
                let same = first.is_some_and(|c| c.ty == ty)
                    && self.same_handler(h, first.map_or(h, |c| c.handler))?;
                if !same {
                    return Ok(false);
                }
            }
            if inits == 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether handlers `a` and `b` do the same with their exception: each only goes on to
    /// one block, whose phis take the exception of each, or one value, from both.
    fn same_handler(&self, a: BlockId, b: BlockId) -> Result<bool> {
        if a == b {
            return Ok(true);
        }
        let (x, y) = (self.cx.block(a)?, self.cx.block(b)?);
        let quiet = |blk: &dexrs_ir::Block| {
            blk.catches.is_empty()
                && blk.insts.iter().all(|&i| {
                    self.cx.ir.inst(i).is_some_and(|i| {
                        i.op.is_exception()
                            || matches!(i.op, Op::Const { .. }) && !crate::cx::op_may_throw(&i.op)
                    })
                })
        };
        let (Terminator::Goto(to), Terminator::Goto(other)) = (x.term, y.term) else {
            return Ok(false);
        };
        if to != other || !quiet(x) || !quiet(y) {
            return Ok(false);
        }
        let mut from: Vec<Vec<PhiCopy>> = Vec::new();
        for h in [a, b] {
            let mut copies = Vec::new();
            for e in self.cx.normal_edges(h)? {
                copies.extend(self.cx.edge_copies(e)?);
            }
            from.push(copies);
        }
        let [from_a, from_b] = from.as_slice() else {
            return Ok(false);
        };
        let constant = |v: ValueId| {
            self.cx
                .ir
                .value(v)
                .and_then(|v| v.def.inst())
                .and_then(|i| self.cx.ir.inst(i))
                .and_then(|i| match i.op {
                    Op::Const { value, .. } => Some(value),
                    _ => None,
                })
        };
        let (ea, eb) = (self.cx.exception_value(a), self.cx.exception_value(b));
        Ok(from_a.iter().zip(from_b).all(|(p, q)| {
            p.src == q.src
                || Some(p.src) == ea && Some(q.src) == eb
                || constant(p.src).is_some_and(|c| constant(q.src) == Some(c))
        }))
    }

    /// Whether uncovered block `b` throws nothing but through a `MonitorExit` that
    /// releases a lock some `MonitorEnter` of the method takes (one of `locked`), as the
    /// end of a `synchronized` body ([`Release::Tail`]) that returns or jumps.
    fn releases_only(&mut self, b: BlockId, locked: &BTreeSet<ValueId>) -> Result<bool> {
        let block = self.cx.block(b)?;
        if matches!(block.term, Terminator::Throw(_)) {
            return Ok(false);
        }
        self.cx.charge(block.insts.len() as u64 + 1)?;
        let exits = self.release_of(b)?;
        Ok(!exits.is_empty()
            && exits
                .iter()
                .all(|(lock, _, kind)| *kind == Release::Tail && locked.contains(lock)))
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

    /// Finds the catch-all handlers of the form `Exception e; MonitorExit m; throw e` on a
    /// lock of `locked` (the values some `MonitorEnter` locks), other than those in
    /// `plain`, and the monitor handlers entered through several catch-all handlers.
    fn find_monitors(
        &mut self,
        plain: &BTreeSet<BlockId>,
        locked: &BTreeSet<ValueId>,
    ) -> Result<()> {
        for h in self.handlers() {
            self.cx.charge(4)?;
            if plain.contains(&h) {
                continue;
            }
            if let Some(m) = self.monitor_handler(h, locked)? {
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
        self.merged_monitors(plain, locked)
    }

    /// Finds the monitor handlers R8 enters through several catch-all handlers: each of
    /// `e_i = exception; goto J` (R8 split the body's ranges, one handler each) leads,
    /// through blocks that hold only phis, to one block `J` whose only instruction besides
    /// phis is `MonitorExit m`, which (directly or after a jump) throws the phi of the
    /// `e_i`; javac's `catch-all; goto J` handler may cover `J` itself, a loop. They are one
    /// monitor handler, entered at every `e_i` (and the loop handler), whose blocks are all
    /// of them.
    fn merged_monitors(
        &mut self,
        plain: &BTreeSet<BlockId>,
        locked: &BTreeSet<ValueId>,
    ) -> Result<()> {
        let ir = self.cx.ir;
        // Each candidate handler with the block J its jumps reach, and the blocks between.
        let mut by_exit: BTreeMap<BlockId, (Vec<BlockId>, BTreeSet<BlockId>)> = BTreeMap::new();
        for h in self.handlers() {
            self.cx.charge(4)?;
            if plain.contains(&h) || self.monitor_by_handler.contains_key(&h) {
                continue;
            }
            let entry = self.cx.block(h)?;
            // Phis may come first (R8 keeps a register's value across the edge).
            let only_exception = entry
                .insts
                .iter()
                .filter_map(|&i| ir.inst(i))
                .filter(|x| !x.op.is_phi())
                .count()
                == 1;
            if entry
                .preds
                .iter()
                .any(|p| p.edge != dexrs_ir::EdgeKind::Catch(None))
                || !only_exception
                || !entry.catches.is_empty()
            {
                continue;
            }
            let Terminator::Goto(mut cur) = entry.term else {
                continue;
            };
            let mut between = BTreeSet::new();
            let mut exit = None;
            for _ in 0..4 {
                let blk = self.cx.block(cur)?;
                self.cx.charge(blk.insts.len() as u64 + 1)?;
                let mut others = blk
                    .insts
                    .iter()
                    .filter_map(|&i| ir.inst(i))
                    .filter(|x| !x.op.is_phi());
                match (others.next().map(|x| x.op), others.next(), blk.term) {
                    (None, None, Terminator::Goto(next)) if blk.catches.is_empty() => {
                        between.insert(cur);
                        cur = next;
                    }
                    (Some(Op::MonitorExit { .. }), None, _) => {
                        exit = Some(cur);
                        break;
                    }
                    _ => break,
                }
            }
            let Some(j) = exit else { continue };
            let slot = by_exit.entry(j).or_default();
            slot.0.push(h);
            slot.1.extend(between);
        }
        for (j, (group, between)) in by_exit {
            if let Some(m) = self.merged_monitor(j, &group, &between, locked)? {
                let idx = self.monitors.len();
                for &blk in &m.blocks {
                    if let Some(slot) = self.monitor_of.get_mut(blk.index()) {
                        *slot = Some(idx);
                    }
                    if self.cx.exception_value(blk).is_some() {
                        self.monitor_by_handler.insert(blk, idx);
                    }
                }
                self.monitors.push(m);
            }
        }
        Ok(())
    }

    /// The values `v` stands for through the phis defined in `blocks`, in `out`; `false`
    /// when the web of those phis is larger than the blocks can hold.
    fn through_phis(
        &mut self,
        v: ValueId,
        blocks: &BTreeSet<BlockId>,
        out: &mut BTreeSet<ValueId>,
    ) -> Result<bool> {
        let ir = self.cx.ir;
        let mut stack = vec![v];
        let mut seen = BTreeSet::new();
        let bound = 8 * blocks.len() + 16;
        while let Some(x) = stack.pop() {
            self.cx.charge(1)?;
            if !seen.insert(x) {
                continue;
            }
            if seen.len() > bound {
                return Ok(false);
            }
            let def = ir
                .value(x)
                .and_then(|d| d.def.inst())
                .and_then(|i| ir.inst(i));
            match def {
                Some(d) if d.op.is_phi() && blocks.contains(&d.block) => {
                    if let Op::Phi { args, .. } = d.op {
                        stack.extend(ir.operands_of(args).iter().copied());
                    }
                }
                _ => {
                    out.insert(x);
                }
            }
        }
        Ok(true)
    }

    /// The monitor handler of the catch-all handlers `group` that lead to block `j`
    /// through `between` ([`Self::merged_monitors`]), when nothing else enters those
    /// blocks and what `j` throws is one of the handlers' exceptions.
    fn merged_monitor(
        &mut self,
        j: BlockId,
        group: &[BlockId],
        between: &BTreeSet<BlockId>,
        locked: &BTreeSet<ValueId>,
    ) -> Result<Option<MonitorHandler>> {
        let ir = self.cx.ir;
        let jb = self.cx.block(j)?;
        let Some(Op::MonitorExit { obj: exit_lock }) = jb
            .insts
            .iter()
            .filter_map(|&i| ir.inst(i))
            .map(|x| x.op)
            .find(|op| !op.is_phi())
        else {
            return Ok(None);
        };
        // javac's handler covering the monitor-exit: `e = exception; goto J`, or one of
        // the handlers itself.
        let mut lp: Option<BlockId> = None;
        match jb.catches.as_slice() {
            [] => {}
            [c] if c.ty.is_none() && group.contains(&c.handler) => {}
            [c] if c.ty.is_none() => {
                let l = self.cx.block(c.handler)?;
                let only_j = l.preds.iter().all(|p| p.block == j && p.edge.is_catch());
                if l.insts.len() != 1 || l.term != Terminator::Goto(j) || !only_j {
                    return Ok(None);
                }
                lp = Some(c.handler);
            }
            _ => return Ok(None),
        }
        // The throw, in J or in the block J jumps to.
        let (rethrow, v) = match jb.term {
            Terminator::Throw(v) => (j, v),
            Terminator::Goto(t) => {
                let tb = self.cx.block(t)?;
                let single = tb.preds.len() == 1 && tb.preds.iter().all(|p| p.block == j);
                match tb.term {
                    Terminator::Throw(v) if single && tb.insts.is_empty() => (t, v),
                    _ => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        let mut blocks: Vec<BlockId> = group.to_vec();
        blocks.sort_unstable();
        blocks.extend(between.iter().copied());
        blocks.push(j);
        if rethrow != j {
            blocks.push(rethrow);
        }
        blocks.extend(lp);
        let inside: BTreeSet<BlockId> = blocks.iter().copied().collect();
        // Nothing else enters the handler's blocks.
        for &b in between.iter().chain([&j]) {
            let blk = self.cx.block(b)?;
            self.cx.charge(blk.preds.len() as u64 + 1)?;
            if blk.preds.iter().any(|p| !inside.contains(&p.block)) {
                return Ok(None);
            }
        }
        // What is thrown is one of the handlers' exceptions, through the blocks' phis, and
        // the lock released is one value through them (R8 merges a register that holds it).
        let mut leaves = BTreeSet::new();
        if !self.through_phis(v, &inside, &mut leaves)?
            || leaves.iter().any(|&x| {
                !ir.value(x)
                    .and_then(|d| d.def.inst())
                    .and_then(|i| ir.inst(i))
                    .is_some_and(|d| d.op.is_exception() && inside.contains(&d.block))
            })
        {
            return Ok(None);
        }
        let mut locks = BTreeSet::new();
        if !self.through_phis(exit_lock, &inside, &mut locks)? {
            return Ok(None);
        }
        let lock = match locks.into_iter().collect::<Vec<_>>().as_slice() {
            [l] if locked.contains(l) => *l,
            _ => return Ok(None),
        };
        // A rethrow that a catch-all of the handler's own covers (javac's loop handler, or
        // one of the group) names no chain, as for a single monitor handler covering its
        // rethrow; covered by its own handler and anything else, it is no monitor handler.
        let rb = self.cx.block(rethrow)?;
        let own = |c: &Catch| Some(c.handler) == lp || group.contains(&c.handler);
        let rethrow_key = match rb.catches.as_slice() {
            [c] if c.ty.is_none() && own(c) => ROOT,
            cs if cs.iter().any(own) => return Ok(None),
            cs => self.key_of(cs),
        };
        Ok(Some(MonitorHandler {
            locks: vec![lock],
            phi: None,
            blocks,
            tail: Vec::new(),
            null_guard: false,
            shared_rethrow: None,
            rethrow_key,
        }))
    }

    /// Whether `op` is a static void call to a provably empty program method (no `<clinit>`
    /// effect, single `return-void`, e.g. `kotlin.jvm.internal.InlineMarker.finallyStart/End`)
    /// whose arguments are pure values.
    fn is_empty_static_call(&self, op: &Op) -> bool {
        let Op::Invoke {
            dst: None,
            kind: dexrs_ir::InvokeKind::Static,
            target: dexrs_ir::InvokeTarget::Method(m),
            args,
        } = *op
        else {
            return false;
        };
        let caller = self.cx.symbols().method(self.cx.ir.method).class;
        if !self.cx.program.static_method_is_empty(caller, m) {
            return false;
        }
        let ir = self.cx.ir;
        ir.operands_of(args).iter().all(|&v| {
            ir.value(v).is_some_and(|d| {
                d.def.inst().is_none_or(|i| {
                    ir.inst(i).is_some_and(|inst| {
                        matches!(
                            inst.op,
                            Op::Const {
                                value: dexrs_ir::ConstValue::I32(_)
                                    | dexrs_ir::ConstValue::I64(_)
                                    | dexrs_ir::ConstValue::String(_)
                                    | dexrs_ir::ConstValue::Text(_),
                                ..
                            } | Op::Phi { .. }
                        )
                    })
                })
            })
        })
    }

    /// Checks whether `next` is a tail-merged `phi; throw` rethrow block shared with other
    /// predecessors (`JobIntentService.dequeueWork`, R8/Redex tail-merging): every
    /// instruction of `next` is a `Phi`, its terminator is `Throw(tv)`, and the phi defining
    /// `tv` selects `dst` on the normal edge from `cur`.
    fn shared_phi_rethrow(&self, cur: BlockId, next: BlockId, dst: ValueId) -> Result<bool> {
        let nb = self.cx.block(next)?;
        let Terminator::Throw(tv) = nb.term else {
            return Ok(false);
        };
        let mut matched = false;
        for &i in &nb.insts {
            let Op::Phi { dst: pdst, args } = self.cx.inst(i)?.op else {
                return Ok(false);
            };
            if pdst == tv {
                let ops = self.cx.ir.operands_of(args);
                let mut found_edge = false;
                for (p, &val) in nb.preds.iter().zip(ops) {
                    if !p.edge.is_catch() && p.block == cur {
                        if val != dst {
                            return Ok(false);
                        }
                        found_edge = true;
                    }
                }
                matched = found_edge;
            }
        }
        Ok(matched)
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
        // Where the ops of each block of `blocks` start.
        let mut starts: Vec<usize> = Vec::new();
        let mut cur = h;
        let mut covered_self = false;
        loop {
            let blk = self.cx.block(cur)?;
            starts.push(ops.len());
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
                    if nb.preds.iter().filter(|p| !p.edge.is_catch()).count() != 1 {
                        // R8/Redex tail-merges a monitor handler's `throw` with another
                        // catch's `throw` into a shared `phi; throw` block.
                        if blocks.len() <= 5 && !blocks.contains(&next) {
                            let core: Vec<&(InstId, Op)> = ops
                                .iter()
                                .filter(|(_, op)| !self.is_empty_static_call(op))
                                .collect();
                            if let [(_, Op::Exception { dst }), (_, Op::MonitorExit { obj })] =
                                core.as_slice()
                            {
                                if locked.contains(obj)
                                    && self.shared_phi_rethrow(cur, next, *dst)?
                                {
                                    let rethrow_key = if nb.catches.iter().any(|c| c.handler == h) {
                                        ROOT
                                    } else {
                                        self.key_of(&nb.catches)
                                    };
                                    return Ok(Some(MonitorHandler {
                                        locks: vec![*obj],
                                        phi: None,
                                        blocks,
                                        tail: Vec::new(),
                                        null_guard: false,
                                        shared_rethrow: Some(next),
                                        rethrow_key,
                                    }));
                                }
                            }
                        }
                        return Ok(None);
                    }
                    if blocks.contains(&next) || blocks.len() > 8 {
                        return Ok(None);
                    }
                    blocks.push(next);
                    cur = next;
                }
                Terminator::Throw(v) => {
                    // R8 shares one handler between regions on different locks: a phi of
                    // the entry merges the lock each catch edge brings.
                    let (phi, rest) = match ops.as_slice() {
                        [(i, Op::Phi { .. }), rest @ ..] => (Some(*i), rest),
                        rest => (None, rest),
                    };
                    // `e = exception; monitor-exit m`, which Kotlin `synchronized` wraps in
                    // provably empty `InlineMarker.finallyStart/End` static calls.
                    let non_empty: Vec<&(InstId, Op)> = rest
                        .iter()
                        .filter(|(_, op)| !self.is_empty_static_call(op))
                        .collect();
                    let (dst, obj, tail) =
                        if let [(_, Op::Exception { dst }), (_, Op::MonitorExit { obj })] =
                            non_empty.as_slice()
                        {
                            (dst, obj, Vec::new())
                        } else if let [
                            (_, Op::Exception { dst }),
                            (_, Op::MonitorExit { obj }),
                            more @ ..,
                        ] = rest
                        {
                            if phi.is_some() {
                                return Ok(None);
                            }
                            match self.handler_tail(&blocks, &starts, ops.len() - more.len())? {
                                Some(t) => (dst, obj, t),
                                None => return Ok(None),
                            }
                        } else {
                            return Ok(None);
                        };
                    // At most five blocks besides the tail, as the walk allowed before.
                    if blocks.len() > 5 + tail.len() {
                        return Ok(None);
                    }
                    // javac and d8 cover the handler's own monitor-exit by the handler;
                    // R8 drops that range.
                    let _ = covered_self;
                    if *dst != v {
                        return Ok(None);
                    }
                    let locks = match phi {
                        // The lock must be locked somewhere.
                        None if locked.contains(obj) => vec![*obj],
                        Some(pi) => match self.phi_locks(h, pi, *obj, locked)? {
                            Some(locks) => locks,
                            None => return Ok(None),
                        },
                        None => return Ok(None),
                    };
                    let rethrow = self.cx.block(cur)?;
                    let rethrow_key = if rethrow.catches.iter().any(|c| c.handler == h) {
                        ROOT
                    } else {
                        self.key_of(&rethrow.catches)
                    };
                    let null_guard = !tail.is_empty() && !self.never_null(*obj);
                    blocks.truncate(blocks.len() - tail.len());
                    return Ok(Some(MonitorHandler {
                        locks,
                        phi,
                        blocks,
                        tail,
                        null_guard,
                        shared_rethrow: None,
                        rethrow_key,
                    }));
                }
                _ => return Ok(None),
            }
        }
    }

    /// The blocks of a monitor handler's chain `blocks` (each block's ops starting at
    /// `starts`) that follow its release, when the code after the release runs in blocks
    /// of their own (the release, at op `after - 1`, ends its block), none of them covered
    /// by the handler, all with one catch list (the code throws with the chain the rethrow
    /// names), and none locking or releasing. When the lock may be `null`, `wrap_sync` emits
    /// `if (lock == null) throw null;` before the `try` so `NullPointerException` escapes as
    /// `monitor-enter` did.
    fn handler_tail(
        &mut self,
        blocks: &[BlockId],
        starts: &[usize],
        after: usize,
    ) -> Result<Option<Vec<BlockId>>> {
        let Some(j) = starts.iter().position(|&s| s == after) else {
            return Ok(None);
        };
        let tail: Vec<BlockId> = blocks.get(j..).unwrap_or(&[]).to_vec();
        let (Some(&h), Some(&first)) = (blocks.first(), tail.first()) else {
            return Ok(None);
        };
        let catches = self.cx.block(first)?.catches.clone();
        for &b in &tail {
            let blk = self.cx.block(b)?;
            self.cx.charge(blk.insts.len() as u64 + 1)?;
            if blk.catches != catches || blk.catches.iter().any(|c| c.handler == h) {
                return Ok(None);
            }
            for &i in &blk.insts {
                if matches!(
                    self.cx.inst(i)?.op,
                    Op::MonitorEnter { .. }
                        | Op::MonitorExit { .. }
                        | Op::Exception { .. }
                        | Op::Phi { .. }
                ) {
                    return Ok(None);
                }
            }
        }
        Ok(Some(tail))
    }

    /// Whether `v` is never `null`: `this`, a new object or array, a string constant or
    /// the literal of a class the program defines.
    fn never_null(&self, v: ValueId) -> bool {
        if self.cx.this == Some(v) {
            return true;
        }
        let ir = self.cx.ir;
        let Some(d) = ir
            .value(v)
            .and_then(|d| d.def.inst())
            .and_then(|i| ir.inst(i))
        else {
            return false;
        };
        match d.op {
            Op::NewInstance { .. } | Op::NewArray { .. } => true,
            Op::Const { value, .. } => match value {
                dexrs_ir::ConstValue::String(_) | dexrs_ir::ConstValue::Text(_) => true,
                dexrs_ir::ConstValue::Class(t) => self.cx.program.is_defined(t),
                _ => false,
            },
            _ => false,
        }
    }

    /// The locks phi `pi` of handler entry `h` merges, when its `MonitorExit` releases
    /// that phi (`obj`) and every operand but the phi itself (the handler's own block
    /// covered by it) is a lock some `MonitorEnter` takes: R8 shares one handler between
    /// regions on different locks.
    fn phi_locks(
        &mut self,
        h: BlockId,
        pi: InstId,
        obj: ValueId,
        locked: &BTreeSet<ValueId>,
    ) -> Result<Option<Vec<ValueId>>> {
        let inst = self.cx.inst(pi)?;
        let Op::Phi { dst, args } = inst.op else {
            return Ok(None);
        };
        if dst != obj || inst.block != h {
            return Ok(None);
        }
        let ops = self.cx.ir.operands_of(args);
        self.cx.charge(ops.len() as u64 + 1)?;
        let mut locks: Vec<ValueId> = ops.iter().copied().filter(|&x| x != dst).collect();
        if locks.iter().any(|x| !locked.contains(x)) {
            return Ok(None);
        }
        locks.sort_unstable();
        locks.dedup();
        Ok((!locks.is_empty()).then_some(locks))
    }

    /// The lock the monitor handler `m` releases for an exception from node `g`: its one
    /// lock, or the operand of its phi on the catch edges the blocks of `g` take into the
    /// handler, which must all bring the same one.
    fn member_lock(&mut self, m: usize, g: NodeId) -> Result<Option<ValueId>> {
        let Some(handler) = self.monitors.get(m) else {
            return Ok(None);
        };
        let Some(pi) = handler.phi else {
            return Ok(handler.locks.first().copied());
        };
        let Some(&h) = handler.blocks.first() else {
            return Ok(None);
        };
        let Op::Phi { args, .. } = self.cx.inst(pi)?.op else {
            return Ok(None);
        };
        let ir = self.cx.ir;
        let ops = ir.operands_of(args);
        let preds = &self.cx.block(h)?.preds;
        let mut blocks = Vec::new();
        self.blocks_of(g, &mut blocks);
        self.cx
            .charge(blocks.len() as u64 + preds.len() as u64 + 1)?;
        let mut lock = None;
        for (p, &x) in preds.iter().zip(ops) {
            if blocks.contains(&p.block) {
                if lock.is_some_and(|l| l != x) {
                    return Ok(None);
                }
                lock = Some(x);
            }
        }
        Ok(lock)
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
        // With the extended evidence rules, a no-op rethrow trampoline handler (`v = exception; goto? ...;
        // throw v`, e.g. d8's empty catch-all inside `synchronized`) forwards directly to
        // its rethrow block's chain.
        if self.evidence_ext {
            if let Some(k) = self.rethrow_trampoline_key(h)? {
                return Ok(BTreeSet::from([k]));
            }
        }
        // Other handlers' code is not this clause's: their catch clauses either lie inside
        // it (their bodies are, and say enough) or enclose it.
        let ir = self.cx.ir;
        let is_handler = |b: BlockId| crate::cx::exception_of(ir, b).is_some();
        let dom_blocks = self.dominated_except(h, &is_handler)?;
        let mut out = BTreeSet::new();
        for &b in &dom_blocks {
            if let Some(k) = self.block_key.get(b.index()).copied().flatten() {
                out.insert(k);
            }
        }
        // With the extended evidence rules, split catch headers sharing one catch body (`AFKeystoreWrapper`): when `h` has
        // no throwing ops of its own and jumps directly to a block `target` whose normal
        // predecessors are all catch handler blocks, `target`'s throwing blocks are the
        // clause's evidence.
        if self.evidence_ext
            && out.is_empty()
            && self.block_key.get(h.index()).copied().flatten().is_none()
        {
            if let Terminator::Goto(target) = self.cx.block(h)?.term {
                let tb = self.cx.block(target)?;
                let mut normal_preds = tb.preds.iter().filter(|p| !p.edge.is_catch()).peekable();
                if normal_preds.peek().is_some()
                    && normal_preds.all(|p| is_handler(p.block))
                    && !is_handler(target)
                {
                    for b in self.dominated_except(target, &is_handler)? {
                        if let Some(k) = self.block_key.get(b.index()).copied().flatten() {
                            out.insert(k);
                        }
                    }
                }
            }
        }
        // With the extended evidence rules, an inlined `finally` copy on a `return` out of a catch clause
        // (OkHttp `PublicSuffixDatabase`) is dominated by `h` and throws to `ROOT` even
        // though the clause's body is covered by a catch-all `finally` key `q`. Drop `ROOT`
        // when every `ROOT` block in `dom_blocks` only reaches `Return` through `ROOT`/none
        // blocks and is never reached before a non-`ROOT` catch-all block.
        if self.evidence_ext
            && out.contains(&ROOT)
            && out.iter().any(|&q| {
                q != ROOT
                    && self
                        .keys
                        .list(q)
                        .last()
                        .is_some_and(|c| c.ty.is_none() && c.handler != h)
            })
        {
            let dom_set: BTreeSet<BlockId> = dom_blocks.iter().copied().collect();
            let root_only_return_tail = dom_blocks.iter().all(|&b| {
                if self.block_key.get(b.index()).copied().flatten() != Some(ROOT) {
                    return true;
                }
                self.is_return_only_tail(b, &dom_set)
            });
            if root_only_return_tail {
                out.remove(&ROOT);
            }
        }
        Ok(out)
    }

    /// If `h` is a pure rethrow trampoline (`Exception v; goto? ...; Throw v`, no other
    /// instructions), returns the key of its rethrow block's catch list.
    fn rethrow_trampoline_key(&mut self, h: BlockId) -> Result<Option<KeyId>> {
        let mut cur = h;
        let mut dst = None;
        let mut visited = Vec::new();
        for _ in 0..4 {
            if visited.contains(&cur) {
                return Ok(None);
            }
            visited.push(cur);
            let blk = self.cx.block(cur)?;
            for &i in &blk.insts {
                match self.cx.inst(i)?.op {
                    Op::Exception { dst: d } if dst.is_none() && cur == h => dst = Some(d),
                    _ => return Ok(None),
                }
            }
            match blk.term {
                Terminator::Goto(next) => {
                    let nb = self.cx.block(next)?;
                    if nb.preds.iter().filter(|p| !p.edge.is_catch()).count() != 1 {
                        return Ok(None);
                    }
                    cur = next;
                }
                Terminator::Throw(v) if dst == Some(v) => {
                    if blk.catches.iter().any(|c| c.handler == h) {
                        return Ok(None);
                    }
                    return Ok(Some(self.key_of(&blk.catches)));
                }
                _ => return Ok(None),
            }
        }
        Ok(None)
    }

    /// Whether every normal path from `start` stays in `ROOT`/non-throwing blocks inside
    /// `dom_set` and terminates in `Return` without re-entering any covered block.
    fn is_return_only_tail(&self, start: BlockId, dom_set: &BTreeSet<BlockId>) -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![start];
        while let Some(b) = stack.pop() {
            if !seen.insert(b) {
                return false;
            }
            if !dom_set.contains(&b) {
                return false;
            }
            if let Some(k) = self.block_key.get(b.index()).copied().flatten() {
                if k != ROOT {
                    return false;
                }
            }
            let Some(blk) = self.cx.ir.block(b) else {
                return false;
            };
            match blk.term {
                Terminator::Return(_) => {}
                Terminator::Goto(_) | Terminator::If { .. } | Terminator::Switch { .. } => {
                    for s in blk.succs.iter().filter(|s| !s.edge.is_catch()) {
                        stack.push(s.block);
                    }
                }
                _ => return false,
            }
        }
        !seen.is_empty()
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
        self.catch_all_parents(&mut plans, &evidence)?;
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
        // code names exactly (and every other key of its code nests in), then one it
        // nests in without a catch-all or a whole tail of subclasses that would shadow
        // everything, before one it nests in only vacuously. Since an inner catch list
        // drops the entries its own entries shadow, a chain the code names may also nest
        // in a longer one through an extra `try` the bytecode does not need; the chain
        // named exactly wins. One table of the suffixes each evidence key nests in, per
        // key and per handler.
        let mut work = 0u64;
        let mut by_key: HashMap<(KeyId, bool), [Vec<bool>; 3]> = HashMap::new();
        let mut by_handler: HashMap<BlockId, [Vec<usize>; 3]> = HashMap::new();
        let mut need: Vec<Option<usize>> = Vec::with_capacity(len);
        // For each position, the first later one whose suffix is a block's catch list.
        let mut next_real: Option<Vec<usize>> = None;
        for j in 0..len {
            let e = ev(j);
            if e.is_empty() {
                // A handler whose code throws nothing says nothing about the chain. With
                // `lift_nested`, the rest of the list is the chain when some block lies in
                // exactly that chain: the `try` is nested in another (a `catch` without
                // code inside a clause that a `finally` covers), not one with its clauses.
                let mut real = None;
                if self.lift_nested {
                    if next_real.is_none() {
                        next_real = Some(self.next_real_suffix(list)?);
                    }
                    real = next_real
                        .as_ref()
                        .and_then(|v| v.get(j + 1).copied())
                        .filter(|&m| m < len);
                }
                need.push(real);
                continue;
            }
            let h = list.get(j).map_or(block, |c| c.handler);
            if let std::collections::hash_map::Entry::Vacant(slot) = by_handler.entry(h) {
                let mut strict = vec![true; len + 1];
                let mut loose = vec![true; len + 1];
                let mut named = vec![false; len + 1];
                for &q in e {
                    // A key ending in a catch-all whose handler lies outside this clause is
                    // not a `try` inside the clause (that `try`'s catch-all would be here
                    // too): the clause's code lies in its chain, which the own clauses may
                    // shadow entirely (a `finally` around a `try` with its own catch-all).
                    let outside = self.lift_nested
                        && self.keys.list(q).last().is_some_and(|c| c.ty.is_none())
                        && !self.nested_in(q, h);
                    let keys = &self.keys;
                    let program = self.cx.program;
                    let memo = &mut self.sub_memo;
                    let mut sub = |x, o| subtype_memo(program, memo, x, o);
                    let ql = keys.list(q);
                    let [st, lo, na] = by_key.entry((q, outside)).or_insert_with(|| {
                        if outside {
                            let na = named_suffixes(ql, list, true, &mut work, &mut sub);
                            return [na.clone(), na.clone(), na];
                        }
                        let st = nest_suffixes(ql, list, true, &mut work, &mut sub);
                        let lo = nest_suffixes(ql, list, false, &mut work, &mut sub);
                        let na = named_suffixes(ql, list, false, &mut work, &mut sub);
                        [st, lo, na]
                    });
                    work += 3 * (len as u64 + 1);
                    for (a, b) in strict.iter_mut().zip(st) {
                        *a &= *b;
                    }
                    for (a, b) in loose.iter_mut().zip(lo) {
                        *a &= *b;
                    }
                    for (a, b) in named.iter_mut().zip(na) {
                        *a |= *b;
                    }
                }
                for (a, b) in named.iter_mut().zip(&strict) {
                    *a &= *b;
                }
                self.cx.charge(work)?;
                work = 0;
                slot.insert([next_true(&named), next_true(&strict), next_true(&loose)]);
            }
            let at = |v: &Vec<usize>| v.get(j + 1).copied().filter(|&m| m <= len);
            let m = by_handler
                .get(&h)
                .and_then(|[na, st, lo]| at(na).or_else(|| at(st)).or_else(|| at(lo)));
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
            // Nothing escapes the body; the handlers' code names the enclosing chain, once
            // the keys of the `try` statements inside the clauses are known
            // ([`Self::catch_all_parents`]).
            (ROOT, false)
        } else {
            // The chain the own handlers' code names, when the rest of the list is that
            // chain without the entries the own clauses shadow (Kotlin nests
            // `catch (e: CancellationException) { throw e }` in both tries): otherwise the
            // literal rest of the list.
            let tail = list.get(own..).unwrap_or(&[]).to_vec();
            let found = if self.evidence_parents {
                self.parent_from_evidence(list, own, &tail, evidence)?
            } else {
                None
            };
            let parent = match found {
                Some(q) => q,
                None => self.keys.intern(&tail),
            };
            (parent, true)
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
            catch_all: ends_catch_all,
        })
    }

    /// For each position `m` of `list`, the first position at or after `m` whose suffix
    /// is the catch list of a block of the method (a key below `real_keys`), not counting
    /// the empty suffix; `list.len()` when there is none. One walk from the end of the
    /// list over the suffixes of those keys, built once per build.
    fn next_real_suffix(&mut self, list: &[Catch]) -> Result<Vec<usize>> {
        if self.real_suffixes.is_none() {
            let lists = self.keys.lists.get(1..self.real_keys).unwrap_or(&[]);
            let work: u64 = lists.iter().map(|l| l.len() as u64 + 1).sum();
            self.cx.charge(work + 1)?;
            self.real_suffixes = Some(SuffixKeys::new(lists.iter().map(Vec::as_slice)));
        }
        self.cx.charge(list.len() as u64 + 1)?;
        let real = self
            .real_suffixes
            .as_ref()
            .map(|s| s.of(list))
            .unwrap_or_default();
        Ok(next_true(real.get(..list.len()).unwrap_or(&[])))
    }

    /// The first of `chains` that every one of them nests in ([`nests_in`], loosely).
    fn outer_chain(&mut self, chains: &BTreeSet<KeyId>) -> Result<Option<KeyId>> {
        let mut work = 0u64;
        let keys = &self.keys;
        let program = self.cx.program;
        let memo = &mut self.sub_memo;
        let mut sub = |x, o| subtype_memo(program, memo, x, o);
        let outer = chains.iter().copied().find(|&a| {
            chains
                .iter()
                .all(|&b| nests_in(keys.list(b), keys.list(a), false, &mut work, &mut sub))
        });
        self.cx.charge(work)?;
        Ok(outer)
    }

    /// Whether key `q` is the key of a `try` inside the clause of handler `h`: its first
    /// handler lies strictly below `h` in the dominator tree, so every block that reaches
    /// it does too.
    fn nested_in(&self, q: KeyId, h: BlockId) -> bool {
        self.keys
            .list(q)
            .first()
            .is_some_and(|c| c.handler != h && self.cx.dom.dominates(h, c.handler))
    }

    /// The chain the code of handler `h` lies in, as evidence key `e` says: `e` itself, or,
    /// when `e` is the key of a `try` inside the clause ([`Self::nested_in`]), the chain
    /// that `try` lies in, and so on outwards (not past a `synchronized` statement's key).
    /// `None` when nothing escapes that `try`.
    fn lift(&mut self, e: KeyId, h: BlockId, plans: &[Option<KeyPlan>]) -> Result<Option<KeyId>> {
        let mut cur = e;
        for _ in 0..plans.len() {
            self.cx.charge(1)?;
            if cur == ROOT || !self.nested_in(cur, h) {
                return Ok(Some(cur));
            }
            match plans.get(cur).and_then(Option::as_ref) {
                // A `synchronized` statement is the code its monitor-enter reaches, not the
                // blocks its handler covers: those may be the tail of a clause it holds.
                Some(p) if p.monitor.is_some() => return Ok(Some(cur)),
                Some(p) if !p.escapes => return Ok(None),
                Some(p) => cur = p.parent,
                None => return Ok(Some(cur)),
            }
        }
        Ok(Some(cur))
    }

    /// The enclosing chain of every key whose own clauses end with a catch-all (nothing
    /// escapes its body): the chain its clauses' code lies in. A key of that code which
    /// belongs to a `try` inside a clause stands for the chain that `try` lies in
    /// ([`Self::lift`]), so a clause may hold `try` statements of its own; of the chains
    /// that remain, every one must nest in the chosen one, which is then the parent, so
    /// that the clause's own code lies directly in it and the rest in `try` statements
    /// inside it. Inner keys are decided first (deepest handler first), again until
    /// nothing changes.
    fn catch_all_parents(
        &mut self,
        plans: &mut [Option<KeyPlan>],
        evidence: &HashMap<BlockId, BTreeSet<KeyId>>,
    ) -> Result<()> {
        let mut order: Vec<(std::cmp::Reverse<u32>, KeyId)> = Vec::new();
        for (k, p) in plans.iter().enumerate() {
            if p.as_ref().is_some_and(|p| p.catch_all) {
                let first = self.keys.list(k).first().map(|c| c.handler);
                let depth = first.and_then(|h| self.cx.dom.depth(h)).unwrap_or(0);
                order.push((std::cmp::Reverse(depth), k));
            }
        }
        order.sort_unstable();
        self.cx.charge(order.len() as u64 + 1)?;
        for _ in 0..8 {
            let mut changed = false;
            for &(_, k) in &order {
                let list = self.keys.list(k).to_vec();
                let block = list.first().map_or(self.cx.ir.entry, |c| c.handler);
                let own = plans.get(k).and_then(Option::as_ref).map_or(0, |p| p.own);
                let unrelated = Error::TryNesting {
                    block,
                    why: "a handler's code throws to unrelated chains",
                };
                let mut q: Option<KeyId> = None;
                if self.lift_nested {
                    let mut chains: BTreeSet<KeyId> = BTreeSet::new();
                    for c in list.iter().take(own) {
                        let Some(e) = evidence.get(&c.handler) else {
                            continue;
                        };
                        for &x in e {
                            if let Some(x) = self.lift(x, c.handler, plans)? {
                                chains.insert(x);
                            }
                        }
                    }
                    if !chains.is_empty() {
                        q = Some(self.outer_chain(&chains)?.ok_or(unrelated)?);
                    }
                } else {
                    // Each handler's code names its chain directly.
                    for c in list.iter().take(own) {
                        let Some(e) = evidence.get(&c.handler).filter(|e| !e.is_empty()) else {
                            continue;
                        };
                        let outer = self.outer_chain(e)?.ok_or(Error::TryNesting {
                            block,
                            why: "a handler's code throws to unrelated chains",
                        })?;
                        if q.is_some_and(|q| q != outer) {
                            return Err(Error::TryNesting {
                                block,
                                why: "the handlers of one try throw to different chains",
                            });
                        }
                        q = Some(outer);
                    }
                }
                let found = (q.unwrap_or(ROOT), q.is_some());
                if found.0 == k {
                    return Err(Error::TryNesting {
                        block,
                        why: "a try encloses itself",
                    });
                }
                if let Some(p) = plans.get_mut(k).and_then(Option::as_mut) {
                    if (p.parent, p.escapes) != found {
                        (p.parent, p.escapes) = found;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Ok(())
    }

    /// The evidence key every own handler of `list` (its first `own` entries) with code
    /// names, whose entries other than those the own clauses catch are exactly `tail`;
    /// the smallest when several qualify.
    fn parent_from_evidence(
        &mut self,
        list: &[Catch],
        own: usize,
        tail: &[Catch],
        evidence: &HashMap<BlockId, BTreeSet<KeyId>>,
    ) -> Result<Option<KeyId>> {
        let own_types: Vec<Option<TypeId>> = list.iter().take(own).map(|c| c.ty).collect();
        let program = self.cx.program;
        let mut common: Option<BTreeSet<KeyId>> = None;
        for c in list.iter().take(own) {
            let Some(ev) = evidence.get(&c.handler).filter(|e| !e.is_empty()) else {
                continue;
            };
            let mut ok = BTreeSet::new();
            for &q in ev {
                let ql = self.keys.list(q);
                self.cx
                    .charge((ql.len() as u64 + 1) * (own_types.len() as u64 + 1))?;
                let memo = &mut self.sub_memo;
                let mut sub = |x, o| subtype_memo(program, memo, x, o);
                let mut rest = ql
                    .iter()
                    .filter(|x| !own_types.iter().any(|&o| shadows(o, x.ty, &mut sub)));
                let same = tail.iter().all(|t| rest.next() == Some(t)) && rest.next().is_none();
                if same {
                    ok.insert(q);
                }
            }
            common = Some(match common {
                None => ok,
                Some(prev) => prev.intersection(&ok).copied().collect(),
            });
        }
        Ok(common.and_then(|c| c.into_iter().next()))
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
        // Break ties among ready (indeg == 0) keys by collapsing non-escaping `try` keys
        // (catch-all with empty/swallowing handlers) before monitor keys, so an inner
        // empty/swallowing `try` inside a `synchronized` body collapses to `escape = None`
        // before `collapse_sync` inspects it, while leaving all other key ordering unchanged.
        // Only methods with a monitor handler change their order.
        let has_monitor = plans.iter().flatten().any(|p| p.monitor.is_some());
        let key_ord = |k: KeyId| -> (bool, KeyId) {
            let non_escaping_try = has_monitor
                && plans
                    .get(k)
                    .and_then(Option::as_ref)
                    .is_some_and(|p| p.monitor.is_none() && !p.escapes);
            (!non_escaping_try, k)
        };
        let mut ready: BTreeSet<(bool, KeyId)> = (1..n)
            .filter(|&k| indeg.get(k) == Some(&0))
            .map(key_ord)
            .collect();
        let mut out = Vec::with_capacity(n);
        while let Some(&item) = ready.iter().next() {
            ready.remove(&item);
            let k = item.1;
            out.push(k);
            for &b in after.get(k).map_or(&[][..], Vec::as_slice) {
                if let Some(d) = indeg.get_mut(b) {
                    *d -= 1;
                    if *d == 0 {
                        ready.insert(key_ord(b));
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
            (node.escape.is_none() || node.escape == Some(k))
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
        // The members by dominator-tree preorder of their entries (with their position in
        // `members`): those a member's entry dominates are the run inside its interval.
        let mut by_pre: Vec<(u32, usize)> = Vec::with_capacity(members.len());
        for (i, &m) in members.iter().enumerate() {
            if let Some((pre, _)) = self.cx.dom.dfs_interval(self.entry_of(m)) {
                by_pre.push((pre, i));
            }
        }
        by_pre.sort_unstable();
        self.cx.charge(members.len() as u64 + 1)?;
        for &m in members {
            if assigned.contains(&m) {
                continue;
            }
            let m_block = self.entry_of(m);
            let run = match self.cx.dom.dfs_interval(m_block) {
                Some((pre, last)) => {
                    let lo = by_pre.partition_point(|x| x.0 < pre);
                    let hi = by_pre.partition_point(|x| x.0 <= last);
                    by_pre.get(lo..hi).unwrap_or(&[])
                }
                None => &[],
            };
            self.cx.charge(run.len() as u64 + 1)?;
            // In the order of `members`, as the closure expects them.
            let mut at: Vec<usize> = run.iter().map(|x| x.1).collect();
            at.sort_unstable();
            let group: Vec<NodeId> = at
                .into_iter()
                .filter_map(|i| members.get(i).copied())
                .filter(|g| !assigned.contains(g))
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

    /// Clause region `region` of a `try` in chain `parent`, all of whose code throws to that
    /// chain: `region` itself, or `region` without the code that throws elsewhere and all it
    /// leads to there, which then follows the statement (the copy of an outer `finally` body
    /// and the `return` a clause ends with, which only that clause reaches). `None` when that
    /// code is the clause's entry or leads back into the clause's chain.
    fn without_exit_tail(&mut self, region: Region, parent: KeyId) -> Result<Option<Region>> {
        let escape = |b: &Self, n: NodeId| b.nodes.get(n).and_then(|x| x.escape);
        let mut stack: Vec<NodeId> = region
            .nodes
            .iter()
            .copied()
            .filter(|&n| escape(self, n).is_some_and(|q| q != parent))
            .collect();
        if stack.is_empty() {
            return Ok(Some(region));
        }
        let inside: BTreeSet<NodeId> = region.nodes.iter().copied().collect();
        let mut tail: BTreeSet<NodeId> = stack.iter().copied().collect();
        while let Some(n) = stack.pop() {
            if n == region.entry || escape(self, n) == Some(parent) {
                return Ok(None);
            }
            let succs = self
                .nodes
                .get(n)
                .map(|x| x.succs.clone())
                .unwrap_or_default();
            self.cx.charge(succs.len() as u64 + 1)?;
            for e in succs {
                let to = self.cx.edge_target(e)?;
                if let Some(t) = self.live_at(to).filter(|t| inside.contains(t)) {
                    if tail.insert(t) {
                        stack.push(t);
                    }
                }
            }
        }
        Ok(Some(Region {
            entry: region.entry,
            nodes: region
                .nodes
                .into_iter()
                .filter(|n| !tail.contains(n))
                .collect(),
        }))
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
        // Retarget the predecessor sets of the exit targets, from whichever side is
        // smaller: a target many small regions leave for is not rescanned by each.
        for e in &succs {
            let t = self.cx.edge_target(*e)?;
            if let Some(tn) = self.live_at(t) {
                let size = self.preds.get(tn).map_or(0, BTreeSet::len);
                self.cx.charge(size.min(members.len()) as u64 + 1)?;
                if let Some(set) = self.preds.get_mut(tn) {
                    if members.len() < set.len() {
                        for m in members {
                            set.remove(m);
                        }
                    } else {
                        set.retain(|p| !members.contains(p));
                    }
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
            return self.collapse_sync(k, plan, plans, mon, &members);
        }
        let own: Vec<Catch> = self.keys.list(k).iter().take(plan.own).copied().collect();
        let chain: Vec<Catch> = self.keys.list(plan.parent).to_vec();
        let groups = self.clause_groups(&own);
        let escape = plan.escapes.then_some(plan.parent);
        let regions = self.regions(k, &members)?;
        let single = regions.len() == 1;
        for (e, body) in regions {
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
                let region = self
                    .without_exit_tail(region, plan.parent)?
                    .ok_or(Error::TryNesting {
                        block: *h,
                        why: "a catch clause holds code that throws to a chain other than the one enclosing its try",
                    })?;
                set.extend(region.nodes.iter().copied());
                clauses.push(ClauseNode {
                    types: types.clone(),
                    handler: *h,
                    region,
                });
            }
            let entry_block = self.entry_of(e);
            // A last catch-all whose body every normal exit duplicates is a `finally`.
            let fin = match clauses.last() {
                Some(c)
                    if single
                        && c.types == [None]
                        && self.monitor_of_handler(c.handler).is_none() =>
                {
                    self.plan_finally(&body, &clauses)?
                }
                _ => None,
            };
            let mut finally = None;
            let mut redirect = Vec::new();
            let mut extra: Vec<NodeId> = Vec::new();
            let mut fin_extra: Vec<NodeId> = Vec::new();
            if let (Some(f), Some(last)) = (fin, clauses.last()) {
                let handler = last.handler;
                let mut region = last.region.clone();
                region.nodes.retain(|n| !f.rethrow_nodes.contains(n));
                self.apply_finally(handler, &f)?;
                extra = f.absorbed.iter().copied().collect();
                fin_extra = f.rethrow_nodes.iter().copied().collect();
                set.extend(extra.iter().copied());
                set.extend(fin_extra.iter().copied());
                redirect = f.redirect;
                finally = Some(FinallyNode {
                    handler,
                    region,
                    throw_ends: f.side.throw_ends,
                    rethrow_blocks: f.side.rethrow_blocks,
                });
                clauses.pop();
            }
            // Edges into an absorbed copy are inside the statement; edges out of it leave.
            let regions: Vec<Vec<NodeId>> = std::iter::once(body.clone())
                .chain(clauses.iter().map(|c| c.region.nodes.clone()))
                .map(|mut r| {
                    r.extend(extra.iter().copied());
                    r
                })
                .chain(finally.iter().map(|f| {
                    let mut r = f.region.nodes.clone();
                    r.extend(fin_extra.iter().copied());
                    r
                }))
                .collect();
            let refs: Vec<&[NodeId]> = regions.iter().map(Vec::as_slice).collect();
            let node = Node {
                kind: NodeKind::Try(TryNode {
                    body: Region {
                        entry: e,
                        nodes: body,
                    },
                    clauses,
                    finally,
                    redirect,
                    absorbed: extra.iter().chain(&fin_extra).copied().collect(),
                    null_guard: None,
                }),
                entry: entry_block,
                succs: Vec::new(),
                escape,
            };
            self.install(node, e, &set, &refs)?;
        }
        Ok(())
    }

    /// The edges leaving `nodes` for blocks no node of them is entered at.
    fn region_exits(&mut self, nodes: &[NodeId]) -> Result<Vec<IrEdge>> {
        let entries: BTreeSet<BlockId> = nodes.iter().map(|&n| self.entry_of(n)).collect();
        let mut out = Vec::new();
        for &n in nodes {
            let succs = self
                .nodes
                .get(n)
                .map(|x| x.succs.clone())
                .unwrap_or_default();
            self.cx.charge(succs.len() as u64 + 1)?;
            for e in succs {
                if !entries.contains(&self.cx.edge_target(e)?) {
                    out.push(e);
                }
            }
        }
        Ok(out)
    }

    /// Whether the code of `b` from instruction `from` on is the code after a `try`
    /// statement that may run inside its last clause: instructions without an effect and a
    /// `return` or a `goto`.
    fn pure_continuation(&self, b: BlockId, from: usize) -> bool {
        let ir = self.cx.ir;
        ir.block(b).is_some_and(|blk| {
            matches!(blk.term, Terminator::Return(_) | Terminator::Goto(_))
                && blk.insts.iter().skip(from).all(|&i| {
                    ir.inst(i)
                        .is_some_and(|x| !crate::cx::op_effectful(ir, &x.op))
                })
        })
    }

    /// Recognises the `finally` of a `try` whose last clause is a catch-all: every normal
    /// exit of the body and of the other clauses runs a copy of the handler's code
    /// (`crate::finally`), the other clauses throw nothing the handler does not cover, and
    /// the copies can be taken out of the region graph whole.
    fn plan_finally(
        &mut self,
        body: &[NodeId],
        clauses: &[ClauseNode],
    ) -> Result<Option<FinallyPlan>> {
        let Some((last, siblings)) = clauses.split_last() else {
            return Ok(None);
        };
        let handler = last.handler;
        let Some(ex_value) = self.cx.exception_value(handler) else {
            return Ok(None);
        };
        let mut copies: Vec<crate::finally::CopyMatch> = Vec::new();
        let mut side: Option<crate::finally::HandlerSide> = None;
        let mut by_start: HashMap<BlockId, usize> = HashMap::new();
        let mut redirect = Vec::new();
        // A `return` leaves the try statement: every one inside the body must follow a
        // copy of F, or the printed finally block would run where the bytecode does not.
        let Some(found) = self.return_copies(body, handler, ex_value)? else {
            return Ok(None);
        };
        for (m, s) in found {
            side.get_or_insert(s);
            copies.push(m);
        }
        let mut exits: Vec<IrEdge> = self.region_exits(body)?;
        for c in siblings {
            let start = crate::finally::code_start(self.cx.ir, c.handler);
            let only_handler = c.region.nodes.len() == 1
                && self.entry_of(c.region.entry) == c.handler
                && matches!(
                    self.nodes.get(c.region.entry).map(|n| &n.kind),
                    Some(NodeKind::Block(_))
                );
            if only_handler {
                if let Some((m, s)) =
                    crate::finally::match_copy(self.cx, handler, ex_value, (c.handler, start))?
                {
                    // The copy ends inside the handler block, and what follows it there is
                    // only a return or a jump.
                    let after = m.end_in == Some(c.handler)
                        && m.exits.is_empty()
                        && m.blocks.is_empty()
                        && self.pure_continuation(c.handler, start + m.insts.len());
                    if !after {
                        return Ok(None);
                    }
                    side.get_or_insert(s);
                    copies.push(m);
                    continue;
                }
            }
            // A clause with code the handler does not cover would run the finally block
            // in Java and not in the bytecode.
            if c.region
                .nodes
                .iter()
                .any(|&n| self.nodes.get(n).is_some_and(|x| x.escape.is_some()))
            {
                return Ok(None);
            }
            // So would a clause that returns without a copy of F.
            let Some(found) = self.return_copies(&c.region.nodes, handler, ex_value)? else {
                return Ok(None);
            };
            for (m, s) in found {
                side.get_or_insert(s);
                copies.push(m);
            }
            exits.extend(self.region_exits(&c.region.nodes)?);
        }
        // A copy is entered by exits of this statement only: code that reaches it from
        // elsewhere runs the same instructions without the try.
        let mut into: HashMap<BlockId, usize> = HashMap::new();
        for &ex in &exits {
            *into.entry(self.cx.edge_target(ex)?).or_default() += 1;
        }
        for (&t, &n) in &into {
            if self.cx.block(t)?.preds.len() != n {
                return Ok(None);
            }
        }
        for ex in exits {
            let target = self.cx.edge_target(ex)?;
            let slot = if let Some(&known) = by_start.get(&target) {
                known
            } else {
                let start = crate::finally::code_start(self.cx.ir, target);
                let Some((found, found_side)) =
                    crate::finally::match_copy(self.cx, handler, ex_value, (target, start))?
                else {
                    return Ok(None);
                };
                side.get_or_insert(found_side);
                copies.push(found);
                by_start.insert(target, copies.len() - 1);
                copies.len() - 1
            };
            let Some(m) = copies.get(slot) else {
                return Ok(None);
            };
            if m.blocks.contains(&target) {
                // The copy's start is absorbed: the exit takes the copy's way out.
                let out = match (m.exits.first(), m.end_in) {
                    (Some(&x), _) => Some(x),
                    (None, Some(x)) => self.edge_into(&m.blocks, x)?,
                    _ => None,
                };
                let Some(out) = out else { return Ok(None) };
                redirect.push((ex, out));
            }
        }
        let Some(side) = side else { return Ok(None) };
        // The copies' exits carry no copies of their own: they would run before the
        // finally block.
        for m in &copies {
            for &x in &m.exits {
                let cs = self.cx.edge_copies(x)?;
                if cs.iter().any(|c| !self.cx.vars.same(c.src, c.dst)) {
                    return Ok(None);
                }
            }
        }
        // The handler's region is the finally block and its rethrows, nothing else.
        let mut covered: BTreeSet<BlockId> = BTreeSet::new();
        let mut rethrow_nodes = BTreeSet::new();
        for &n in &last.region.nodes {
            let mut bs = Vec::new();
            self.blocks_of(n, &mut bs);
            self.cx.charge(bs.len() as u64 + 1)?;
            for b in bs {
                if side.rethrow_blocks.contains(&b) {
                    if !matches!(self.nodes.get(n).map(|x| &x.kind), Some(NodeKind::Block(_))) {
                        return Ok(None);
                    }
                    rethrow_nodes.insert(n);
                } else if !side.blocks.contains(&b) {
                    return Ok(None);
                }
                covered.insert(b);
            }
        }
        if side
            .blocks
            .iter()
            .chain(&side.rethrow_blocks)
            .any(|b| !covered.contains(b))
        {
            return Ok(None);
        }
        // The live nodes of each copy's whole blocks, which must hold nothing else.
        let mut absorbed = BTreeSet::new();
        for m in &copies {
            let mut seen: BTreeSet<BlockId> = BTreeSet::new();
            for &b in &m.blocks {
                let Some(n) = self.live_at(b) else { continue };
                let mut bs = Vec::new();
                self.blocks_of(n, &mut bs);
                self.cx.charge(bs.len() as u64 + 1)?;
                if bs.iter().any(|x| !m.blocks.contains(x)) {
                    return Ok(None);
                }
                seen.extend(bs);
                absorbed.insert(n);
            }
            if seen != m.blocks {
                return Ok(None);
            }
        }
        let inside: BTreeSet<NodeId> = body
            .iter()
            .chain(clauses.iter().flat_map(|c| c.region.nodes.iter()))
            .copied()
            .collect();
        if absorbed.iter().any(|n| inside.contains(n)) {
            return Ok(None);
        }
        Ok(Some(FinallyPlan {
            side,
            copies,
            absorbed,
            rethrow_nodes,
            redirect,
        }))
    }

    /// The copies of `F` (the body of catch-all `handler`, exception value `ex`) that the
    /// `return` blocks of `nodes` (nested regions included) start with, each followed
    /// only by the `return`; `None` when a `return` block does not start with one. javac
    /// puts the copy and the `return` outside the range, so a body's `return` is usually
    /// outside its region; R8 leaves them in a nested catch clause of the body, d8 in a
    /// clause's handler block. The copy's coverage must be `F`'s (`crate::finally`), so a
    /// copy the catch-all covers is none.
    fn return_copies(
        &mut self,
        nodes: &[NodeId],
        handler: BlockId,
        ex: ValueId,
    ) -> Result<Option<Vec<(crate::finally::CopyMatch, crate::finally::HandlerSide)>>> {
        let ir = self.cx.ir;
        let mut out = Vec::new();
        let mut bs = Vec::new();
        for &n in nodes {
            bs.clear();
            self.blocks_of(n, &mut bs);
            self.cx.charge(bs.len() as u64 + 1)?;
            for &b in &bs {
                if !ir
                    .block(b)
                    .is_some_and(|x| matches!(x.term, Terminator::Return(_)))
                {
                    continue;
                }
                let start = crate::finally::code_start(ir, b);
                let Some((m, side)) = crate::finally::match_copy(self.cx, handler, ex, (b, start))?
                else {
                    return Ok(None);
                };
                let ends_here = m.end_in == Some(b)
                    && m.exits.is_empty()
                    && m.blocks.is_empty()
                    && self.pure_continuation(b, start + m.insts.len());
                if !ends_here {
                    return Ok(None);
                }
                out.push((m, side));
            }
        }
        Ok(Some(out))
    }

    /// An edge from a block of `blocks` into block `x`.
    fn edge_into(&mut self, blocks: &BTreeSet<BlockId>, x: BlockId) -> Result<Option<IrEdge>> {
        for &b in blocks {
            for e in self.cx.normal_edges(b)? {
                self.cx.charge(1)?;
                if self.cx.edge_target(e)? == x {
                    return Ok(Some(e));
                }
            }
        }
        Ok(None)
    }

    /// Records a recognised `finally` in the ledger: the handler's exception value and the
    /// copies are removed, the copies' whole blocks and the rethrow blocks absorbed.
    fn apply_finally(&mut self, h: BlockId, f: &FinallyPlan) -> Result<()> {
        let ir = self.cx.ir;
        for (i, inst) in ir.insts_of(h) {
            if inst.op.is_exception() {
                self.cx.remove(i, Removal::FinallyHandler);
            }
        }
        for m in &f.copies {
            self.cx
                .charge(m.insts.len() as u64 + m.blocks.len() as u64)?;
            for &i in &m.insts {
                self.cx.remove(i, Removal::FinallyCopy);
            }
            for &b in &m.blocks {
                for &i in &self.cx.block(b)?.insts {
                    if !self.cx.ir.inst(i).is_some_and(|x| x.op.is_phi()) {
                        self.cx.remove(i, Removal::FinallyCopy);
                    }
                }
                self.cx.ledger.handler_blocks.push(b);
            }
        }
        for &b in &f.side.rethrow_blocks {
            self.cx.ledger.handler_blocks.push(b);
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
            for (obj, exit, kind) in self.release_of(blk)? {
                if self.locked.contains(&obj) {
                    locks
                        .entry(obj)
                        .or_default()
                        .releases
                        .entry(blk)
                        .or_default()
                        .push((exit, kind));
                } else if let Some(pred_locks) = self.phi_release_locks(blk, obj)? {
                    for &l in pred_locks.values() {
                        locks
                            .entry(l)
                            .or_default()
                            .releases
                            .entry(blk)
                            .or_default()
                            .push((exit, Release::Join));
                    }
                    self.phi_releases.insert(blk, (exit, pred_locks));
                }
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

    /// When `obj` is defined by an `Op::Phi` in block `blk` whose normal-predecessor
    /// operands are all locked values, returns the map from each normal predecessor block
    /// to the lock it brings (R8/Redex tail-merged normal `monitor-exit`).
    fn phi_release_locks(
        &mut self,
        blk: BlockId,
        obj: ValueId,
    ) -> Result<Option<HashMap<BlockId, ValueId>>> {
        let ir = self.cx.ir;
        let Some(def_inst) = ir.value(obj).and_then(|d| d.def.inst()) else {
            return Ok(None);
        };
        let inst = self.cx.inst(def_inst)?;
        if inst.block != blk {
            return Ok(None);
        }
        let Op::Phi { args, .. } = inst.op else {
            return Ok(None);
        };
        let block = self.cx.block(blk)?;
        let ops = ir.operands_of(args);
        self.cx.charge(ops.len() as u64 + 1)?;
        let mut map: HashMap<BlockId, ValueId> = HashMap::new();
        for (p, &val) in block.preds.iter().zip(ops) {
            if p.edge.is_catch() {
                return Ok(None);
            }
            if !self.locked.contains(&val) {
                return Ok(None);
            }
            if let Some(&prev) = map.get(&p.block) {
                if prev != val {
                    return Ok(None);
                }
            }
            map.insert(p.block, val);
        }
        Ok((map.len() > 1).then_some(map))
    }

    fn collapse_sync(
        &mut self,
        k: KeyId,
        plan: &KeyPlan,
        plans: &[Option<KeyPlan>],
        mon: usize,
        members: &[NodeId],
    ) -> Result<()> {
        let Some(handler) = self.monitors.get(mon) else {
            return Ok(());
        };
        let hblocks = handler.blocks.clone();
        let tail = handler.tail.clone();
        let null_guard = handler.null_guard;
        let shared_rethrow = handler.shared_rethrow;
        let h = hblocks.first().copied().unwrap_or(self.cx.ir.entry);
        let cycle = |why| Error::Monitor { handler: h, why };
        let mut sync_node: Option<(NodeId, BlockId, Option<KeyId>, InstId, ValueId, bool)> = None;
        // The monitor-enter instructions on the lock that end their block: the body starts
        // at the block they lead into, or at their own terminator. Each member belongs to
        // the nearest start dominating it (several regions may share the lock). A handler
        // shared between locks releases, for each member, the lock its catch edges bring.
        self.lock_facts()?;
        let mut groups: BTreeMap<(ValueId, usize), Vec<NodeId>> = BTreeMap::new();
        for &g in members {
            let Some(lock) = self.member_lock(mon, g)? else {
                return Err(cycle("the body's catch edges bring different locks"));
            };
            if let Some(ei) = self.nearest_enter(lock, self.entry_of(g))? {
                groups.entry((lock, ei)).or_default().push(g);
            }
        }
        let mut assigned: BTreeSet<NodeId> = BTreeSet::new();
        let mut formed = 0;
        for ((lock, ei), group) in groups {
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
            if group.iter().all(|g| assigned.contains(g)) {
                continue;
            }
            // The body is the code that runs while the lock is held: everything the start
            // reaches before a block releases the lock. R8 trims the handler's ranges to
            // the code that can throw, so the code between the enter and an early exit
            // (`if (closed) return;`) carries no catch edge.
            let (body, joins) = self.locked_region(e, split, lock, &assigned, &cycle)?;
            let mut inner: Vec<NodeId> = Vec::with_capacity(body.len());
            for &n in &body {
                if split && n == e {
                    continue;
                }
                // A releasing block's code before its `MonitorExit` cannot throw, and its
                // code after it is printed inside the statement only when nothing there
                // can throw but a final `throw`, whose chain `check_sync_exits` checks.
                if self.release_at(lock, n).is_none() {
                    inner.push(n);
                }
            }
            // R8 splits the ranges of one body between several catch-all handlers that
            // all lead to the monitor handler: their keys are this region's too.
            let sibling = |q: KeyId| {
                q == k
                    || plans
                        .get(q)
                        .and_then(Option::as_ref)
                        .is_some_and(|p| p.monitor == Some(mon))
            };
            let ok = inner.iter().all(|&n| {
                self.nodes.get(n).is_some_and(|node| {
                    node.escape.is_none_or(sibling)
                        && !(matches!(node.kind, NodeKind::Block(_))
                            && self.cx.exception_value(node.entry).is_some())
                        && !self.is_monitor_block(node.entry)
                })
            });
            if !ok {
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
            let escape = plan.escapes.then_some(plan.parent);
            let exits = self
                .check_sync_exits(&body, &joins, lock, enter, escape)?
                .map_err(cycle)?;
            // Record which predecessors of any shared phi-lock join this region covers;
            // its `MonitorExit` is removed after every region of the handler forms.
            let mut body_blocks = Vec::new();
            for &n in &body {
                self.blocks_of(n, &mut body_blocks);
            }
            let mut deferred_exits: BTreeSet<InstId> = BTreeSet::new();
            for &jn in &joins {
                let jb = self.entry_of(jn);
                if let Some((pexit, pred_locks)) = self.phi_releases.get(&jb) {
                    deferred_exits.insert(*pexit);
                    self.phi_owner.insert(jb, h);
                    let entry = self.phi_covered.entry(jb).or_default();
                    for &bb in &body_blocks {
                        if pred_locks.get(&bb) == Some(&lock) {
                            entry.insert(bb);
                        }
                    }
                }
            }
            assigned.extend(set.iter().copied());
            self.cx.remove(enter, Removal::MonitorEnter);
            for x in exits {
                if !deferred_exits.contains(&x) {
                    self.cx.remove(x, Removal::MonitorExit);
                }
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
                escape,
            };
            let id = self.install(node, e, &set, &[region.as_slice()])?;
            sync_node = Some((id, s, escape, enter, lock, split));
            formed += 1;
        }
        if formed == 0 {
            return Err(cycle("no monitor-enter starts the body"));
        }
        if members.iter().any(|m| !assigned.contains(m)) {
            return Err(cycle(
                "code the handler covers lies outside every locked region",
            ));
        }
        if let Some(sr) = shared_rethrow {
            self.shared_rethrows.insert(sr);
        }
        if !tail.is_empty() {
            return self.wrap_sync(
                h,
                &hblocks,
                &tail,
                null_guard,
                sync_node.filter(|_| formed == 1),
                plan.parent,
                &cycle,
            );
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

    /// Absorbs any tail-merged `phi; throw` block whose normal predecessors were all
    /// removed as monitor handler blocks (`C23516` `B15`).
    fn absorb_dead_shared_rethrows(&mut self) -> Result<()> {
        let candidates: Vec<BlockId> = self.shared_rethrows.iter().copied().collect();
        for b in candidates {
            let blk = self.cx.block(b)?;
            let all_monitor = blk
                .preds
                .iter()
                .filter(|p| !p.edge.is_catch())
                .all(|p| self.is_monitor_block(p.block));
            if all_monitor {
                for &i in &blk.insts {
                    self.cx.remove(i, Removal::MonitorHandler);
                }
                self.cx.ledger.handler_blocks.push(b);
                if let Some(n) = self.entry_node.get(b.index()).copied().flatten() {
                    if let Some(l) = self.live.get_mut(n) {
                        *l = false;
                    }
                }
            }
        }
        Ok(())
    }

    /// Recovers a `synchronized` block whose entire body was wrapped in `try { .. } catch
    /// (Throwable)` so ProGuard/R8 dropped the rethrow monitor handler (`appsflyer/internal/aa`):
    /// every remaining unremoved `MonitorEnter` whose locked region has `escape == None`
    /// throughout and releases the lock on every exit becomes a `Sync` node.
    fn collapse_swallowed_syncs(&mut self) -> Result<()> {
        if self.locked.is_empty() {
            return Ok(());
        }
        self.lock_facts()?;
        let mut enters: Vec<(ValueId, InstId, BlockId, BlockId, bool)> = Vec::new();
        if let Some(locks) = &self.locks {
            for (&lock, f) in locks {
                for &(enter, blk, s, split) in &f.enters {
                    if !self.cx.removed(enter) {
                        enters.push((lock, enter, blk, s, split));
                    }
                }
            }
        }
        enters.sort_by_key(|&(_, _, blk, _, _)| std::cmp::Reverse(self.rpo(blk)));
        let empty: BTreeSet<NodeId> = BTreeSet::new();
        for (lock, enter, blk, s, split) in enters {
            if self.cx.removed(enter) {
                continue;
            }
            let Some(e) = self.live_at(s) else {
                continue;
            };
            let cycle = |why| Error::Monitor { handler: blk, why };
            let Ok((body, joins)) = self.locked_region(e, split, lock, &empty, &cycle) else {
                continue;
            };
            if joins
                .iter()
                .any(|&jn| self.phi_releases.contains_key(&self.entry_of(jn)))
            {
                continue;
            }
            let mut inner: Vec<NodeId> = Vec::with_capacity(body.len());
            for &n in &body {
                if split && n == e {
                    continue;
                }
                if self.release_at(lock, n).is_none() {
                    inner.push(n);
                }
            }
            let ok = inner.iter().all(|&n| {
                self.nodes.get(n).is_some_and(|node| {
                    node.escape.is_none()
                        && !(matches!(node.kind, NodeKind::Block(_))
                            && self.cx.exception_value(node.entry).is_some())
                        && !self.is_monitor_block(node.entry)
                })
            });
            if !ok {
                continue;
            }
            if split
                && !self
                    .nodes
                    .get(e)
                    .is_some_and(|n| matches!(n.kind, NodeKind::Block(_)) && n.escape.is_none())
            {
                continue;
            }
            let Ok(Ok(exits)) = self.check_sync_exits(&body, &joins, lock, enter, None) else {
                continue;
            };
            let set: BTreeSet<NodeId> = body.iter().copied().collect();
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
                escape: None,
            };
            let _ = self.install(node, e, &set, &[region.as_slice()])?;
        }
        Ok(())
    }

    /// Wraps the `synchronized` statement `sync` (its node, entry block, escape, enter,
    /// lock and split flag) of a monitor handler `h` whose code goes on after the release
    /// (`tail`) in `[if (lock == null) throw null;] try { .. } catch (Throwable e) { tail;
    /// throw e; }`: the handler's `MonitorExit`s go with the statement, its `Exception` is
    /// the clause's parameter, and the clause is the handler's blocks with the tail. One
    /// region only: the clause cannot be shared.
    #[allow(
        clippy::too_many_arguments,
        reason = "the handler, its blocks and the statement collapse_sync formed"
    )]
    fn wrap_sync(
        &mut self,
        h: BlockId,
        hblocks: &[BlockId],
        tail: &[BlockId],
        null_guard: bool,
        sync: Option<(NodeId, BlockId, Option<KeyId>, InstId, ValueId, bool)>,
        parent: KeyId,
        cycle: &dyn Fn(&'static str) -> Error,
    ) -> Result<()> {
        let Some((sync_id, s, escape, enter, lock, split)) = sync else {
            return Err(cycle(
                "a handler with code after the release serves several regions",
            ));
        };
        if split || self.cx.has_exception_copies(s) {
            return Err(cycle(
                "a handler with code after the release has a split entry",
            ));
        }
        // A `monitor-exit; throw` the body ends with throws outside the handler (with the
        // statement's chain), so the tail does not run for it; inside the printed `try` the
        // clause would run it.
        let mut body_blocks = Vec::new();
        self.blocks_of(sync_id, &mut body_blocks);
        self.cx.charge(body_blocks.len() as u64 + 1)?;
        for &b in &body_blocks {
            let blk = self.cx.block(b)?;
            if matches!(blk.term, Terminator::Throw(_))
                && blk.insts.iter().any(|&i| {
                    self.cx
                        .ir
                        .inst(i)
                        .is_some_and(|x| matches!(x.op, Op::MonitorExit { obj } if obj == lock))
                })
            {
                return Err(cycle(
                    "a throw after the release would run the handler's code after the release",
                ));
            }
        }
        let mut clause: Vec<NodeId> = Vec::new();
        for &b in hblocks.iter().chain(tail) {
            let blk = self.cx.block(b)?;
            self.cx.charge(blk.insts.len() as u64 + 1)?;
            for &i in &blk.insts {
                if matches!(self.cx.inst(i)?.op, Op::MonitorExit { .. }) {
                    self.cx.remove(i, Removal::MonitorHandler);
                }
            }
            match self.live_at(b) {
                Some(n)
                    if matches!(self.nodes.get(n).map(|x| &x.kind), Some(NodeKind::Block(_))) =>
                {
                    clause.push(n);
                }
                _ => return Err(cycle("the handler's code lies inside another region")),
            }
        }
        let Some(&hn) = clause.first() else {
            return Ok(());
        };
        // The clause lies in the chain enclosing the `try` (the rethrow's, the key's
        // parent): the code after the release must throw there (the handler's own blocks
        // hold only its `Exception` and the removed release).
        if tail.iter().any(|&b| {
            self.live_at(b)
                .and_then(|n| self.nodes.get(n))
                .is_none_or(|x| x.escape.is_some_and(|q| q != parent))
        }) {
            return Err(cycle(
                "the code after the release throws to a chain other than the statement's",
            ));
        }
        clause.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        let mut set: BTreeSet<NodeId> = clause.iter().copied().collect();
        set.insert(sync_id);
        let node = Node {
            kind: NodeKind::Try(TryNode {
                body: Region {
                    entry: sync_id,
                    nodes: vec![sync_id],
                },
                clauses: vec![ClauseNode {
                    types: vec![None],
                    handler: h,
                    region: Region {
                        entry: hn,
                        nodes: clause.clone(),
                    },
                }],
                finally: None,
                redirect: Vec::new(),
                absorbed: Vec::new(),
                null_guard: null_guard.then_some((enter, lock)),
            }),
            entry: s,
            succs: Vec::new(),
            escape,
        };
        self.install(node, sync_id, &set, &[&[sync_id], clause.as_slice()])?;
        Ok(())
    }

    /// The enter on `lock` whose start is the nearest one dominating block `b`, among the
    /// enters no region has taken yet: a walk up the dominator tree that remembers the
    /// nearest start for every block it passes, so each block is walked once per lock. A
    /// start whose enter an inner `synchronized` region on the same lock took (R8 inlines
    /// a synchronized method into another that holds the lock) is passed over, the walk
    /// going on above it.
    fn nearest_enter(&mut self, lock: ValueId, b: BlockId) -> Result<Option<usize>> {
        let mut from = Some(b);
        loop {
            let Some(facts) = self.locks.as_mut().and_then(|l| l.get_mut(&lock)) else {
                return Ok(None);
            };
            let mut path: Vec<BlockId> = Vec::new();
            let mut cur = from;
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
            let taken = found
                .and_then(|ei| facts.enters.get(ei))
                .map(|&(i, _, s, _)| (i, s));
            self.cx.charge(path.len() as u64 + 1)?;
            match taken {
                Some((i, s)) if self.cx.removed(i) => {
                    from = self.cx.dom.idom(s).filter(|&d| d != s);
                    if from.is_none() {
                        return Ok(None);
                    }
                }
                _ => return Ok(found),
            }
        }
    }

    /// The release on `lock` of node `n`, when it is a live block node of a releasing
    /// block ([`Release`]) that no monitor handler owns.
    fn release_at(&self, lock: ValueId, n: NodeId) -> Option<(InstId, Release)> {
        let node = self.nodes.get(n)?;
        let NodeKind::Block(b) = node.kind else {
            return None;
        };
        if !self.is_live(n) {
            return None;
        }
        self.release_block(lock, b)
    }

    /// The release on `lock` of block `b` ([`Release`]), when no monitor handler owns `b`
    /// and no region has taken its `MonitorExit` yet (an inner region on the same lock).
    fn release_block(&self, lock: ValueId, b: BlockId) -> Option<(InstId, Release)> {
        if self.is_monitor_block(b) {
            return None;
        }
        self.locks
            .as_ref()?
            .get(&lock)?
            .releases
            .get(&b)?
            .iter()
            .copied()
            .find(|&(i, _)| !self.cx.removed(i))
    }

    /// The code that runs while `lock` is held after the enter whose body starts at node
    /// `e`: the live nodes `e` reaches by normal edges up to the blocks that release the
    /// lock. A [`Release::Tail`] block ends the body inside it; a [`Release::Join`] block
    /// lies after it and is returned apart. The region has one entry: every node but `e`,
    /// and every join, is entered only from the body. In code order.
    fn locked_region(
        &mut self,
        e: NodeId,
        split: bool,
        lock: ValueId,
        assigned: &BTreeSet<NodeId>,
        cycle: &dyn Fn(&'static str) -> Error,
    ) -> Result<(Vec<NodeId>, Vec<NodeId>)> {
        if matches!(self.release_at(lock, e), Some((_, Release::Join))) {
            return Err(cycle("the lock is released before its body"));
        }
        let e_block = self.entry_of(e);
        let mut inside: BTreeSet<NodeId> = BTreeSet::from([e]);
        let mut joins: BTreeSet<NodeId> = BTreeSet::new();
        let mut stack = vec![e];
        while let Some(n) = stack.pop() {
            let succs = self
                .nodes
                .get(n)
                .map(|x| x.succs.clone())
                .unwrap_or_default();
            self.cx.charge(succs.len() as u64 + 1)?;
            let mut blocks = Vec::new();
            self.blocks_of(n, &mut blocks);
            let after = if blocks.len() > 1 {
                self.after_release(lock, &blocks)?
            } else {
                BTreeSet::new()
            };
            for edge in succs {
                // An edge out of a block that released the lock leaves the body, also when
                // the block lies inside a region nested in it (a catch clause that returns).
                if after.contains(&edge.from)
                    || matches!(
                        self.release_block(lock, edge.from),
                        Some((_, Release::Tail))
                    )
                {
                    continue;
                }
                let tb = self.cx.edge_target(edge)?;
                let Some(t) = self.live_at(tb) else {
                    return Err(cycle("the body reaches code inside another region"));
                };
                if t == e {
                    if split {
                        // The edge would run the monitor-enter again.
                        return Err(cycle("the body leads back to its monitor-enter"));
                    }
                    continue;
                }
                if inside.contains(&t) || joins.contains(&t) {
                    continue;
                }
                if matches!(self.release_at(lock, t), Some((_, Release::Join))) {
                    let tb_entry = self.entry_of(t);
                    if let Some((_, pred_locks)) = self.phi_releases.get(&tb_entry) {
                        if pred_locks.get(&edge.from) != Some(&lock) {
                            return Err(cycle("the body is entered from outside the lock"));
                        }
                    }
                    joins.insert(t);
                    continue;
                }
                if assigned.contains(&t) || !self.cx.dom.dominates(e_block, self.entry_of(t)) {
                    return Err(cycle("the body is entered from outside the lock"));
                }
                inside.insert(t);
                stack.push(t);
            }
        }
        for &n in inside.iter().chain(&joins) {
            if n == e {
                continue;
            }
            // A shared phi-lock join is entered from sibling synchronized regions on
            // other locks too; `collapse_sync` checks that every predecessor of it is
            // covered by a region carrying the matching lock.
            if joins.contains(&n) && self.phi_releases.contains_key(&self.entry_of(n)) {
                continue;
            }
            let preds = self.preds.get(n);
            self.cx.charge(preds.map_or(0, BTreeSet::len) as u64 + 1)?;
            if preds.is_some_and(|p| p.iter().any(|p| !inside.contains(p))) {
                return Err(cycle("the body is entered from outside the lock"));
            }
        }
        let mut body: Vec<NodeId> = inside.into_iter().collect();
        body.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        let mut joins: Vec<NodeId> = joins.into_iter().collect();
        joins.sort_by_key(|&n| self.rpo(self.entry_of(n)));
        Ok((body, joins))
    }

    /// The lock block `b` releases ([`Release`]), with its `MonitorExit`: its first
    /// instruction that can throw. A handler block may release too (javac's `catch (E e)
    /// { return; }` inside a `synchronized` body starts `Exception e; MonitorExit m;
    /// return`); the blocks of a monitor handler are never taken for one
    /// ([`Self::release_at`]).
    /// Several `MonitorExit`s in a row (R8 inlines a synchronized method into one that holds
    /// a lock) each release theirs.
    fn release_of(&self, b: BlockId) -> Result<Vec<(ValueId, InstId, Release)>> {
        let block = self.cx.block(b)?;
        let mut found: Vec<(ValueId, InstId, Release)> = Vec::new();
        for &i in &block.insts {
            let op = self.cx.inst(i)?.op;
            if let Op::MonitorExit { obj } = op {
                found.push((obj, i, Release::Tail));
            } else if crate::cx::op_may_throw(&op) && !self.cx.pure_cannot_throw(&op) {
                for x in &mut found {
                    x.2 = Release::Join;
                }
                break;
            }
        }
        Ok(found)
    }

    /// The blocks of `blocks` that run once the lock is released and do nothing that can
    /// throw: entered only from blocks that end by releasing it, or from one another.
    fn after_release(&mut self, lock: ValueId, blocks: &[BlockId]) -> Result<BTreeSet<BlockId>> {
        let inside: BTreeSet<BlockId> = blocks.iter().copied().collect();
        let mut out: BTreeSet<BlockId> = BTreeSet::new();
        let mut stack: Vec<BlockId> = blocks
            .iter()
            .copied()
            .filter(|&b| matches!(self.release_block(lock, b), Some((_, Release::Tail))))
            .collect();
        while let Some(b) = stack.pop() {
            for s in self.cx.normal_edges(b)? {
                let to = self.cx.edge_target(s)?;
                self.cx.charge(1)?;
                if !inside.contains(&to) || out.contains(&to) {
                    continue;
                }
                let blk = self.cx.block(to)?;
                let quiet = !matches!(blk.term, Terminator::Throw(_))
                    && blk.insts.iter().all(|&i| {
                        self.cx
                            .ir
                            .inst(i)
                            .is_some_and(|x| !crate::cx::op_may_throw(&x.op))
                    });
                let entered = blk.preds.iter().all(|p| {
                    !p.edge.is_catch()
                        && (out.contains(&p.block)
                            || matches!(
                                self.release_block(lock, p.block),
                                Some((_, Release::Tail))
                            ))
                });
                if quiet && entered {
                    out.insert(to);
                    stack.push(to);
                }
            }
        }
        Ok(out)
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
                    if let Some(f) = &t.finally {
                        stack.extend(f.region.nodes.iter().copied());
                    }
                    stack.extend(t.absorbed.iter().copied());
                }
                NodeKind::Sync(s) => stack.extend(s.body.nodes.iter().copied()),
            }
        }
    }

    /// Checks that every way out of a `synchronized` body releases the lock: each edge
    /// leaving the body comes from a [`Release::Tail`] block or enters one of the region's
    /// joins, each `return` follows a release, a releasing block's edges all leave the
    /// body for code after it, and no other `MonitorExit` or `MonitorEnter` of the lock
    /// lies in the body. A releasing block that ends in `throw` must throw to `escape`,
    /// the chain the statement's exceptions propagate with: in Java its `throw` leaves the
    /// statement, releasing the lock, and goes on with that chain, while in the bytecode it
    /// goes where the block's catch list sends it (another handler, or the monitor handler,
    /// which would release the lock a second time). Returns the releasing blocks' and the
    /// joins' `MonitorExit`s, or why the body does not match.
    fn check_sync_exits(
        &mut self,
        body: &[NodeId],
        joins: &[NodeId],
        lock: ValueId,
        enter: InstId,
        escape: Option<KeyId>,
    ) -> Result<std::result::Result<Vec<InstId>, &'static str>> {
        let unreleased = "a way out of the body does not release the lock";
        let mut blocks = Vec::new();
        for &n in body {
            self.blocks_of(n, &mut blocks);
        }
        let inside: BTreeSet<BlockId> = blocks.iter().copied().collect();
        let join_blocks: BTreeSet<BlockId> = joins.iter().map(|&n| self.entry_of(n)).collect();
        let after = self.after_release(lock, &blocks)?;
        let empty = HashMap::new();
        let releases = self
            .locks
            .as_ref()
            .and_then(|l| l.get(&lock))
            .map_or(&empty, |f| &f.releases);
        let mut exits = Vec::new();
        for &b in &blocks {
            self.cx.charge(1)?;
            let block = self.cx.block(b)?;
            let owned = self.monitor_of.get(b.index()).copied().flatten().is_some();
            // The first not taken: another after it releases the lock for a region around
            // this one.
            let mut left = releases
                .get(&b)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&(i, _)| !owned && !self.cx.removed(i));
            let rel = left.next();
            let outer: Vec<InstId> = left.map(|(i, _)| i).collect();
            let first = rel.map(|(i, _)| i);
            for &i in &block.insts {
                // The monitor operations of a region nested in this one on the same lock are
                // that region's.
                if self.cx.removed(i) {
                    continue;
                }
                match self.cx.inst(i)?.op {
                    Op::MonitorExit { obj }
                        if obj == lock && Some(i) != first && !outer.contains(&i) =>
                    {
                        return Ok(Err(unreleased));
                    }
                    Op::MonitorEnter { obj } if obj == lock && i != enter => {
                        return Ok(Err(unreleased));
                    }
                    _ => {}
                }
            }
            let mut leaves = matches!(block.term, Terminator::Return(_));
            let mut stays = false;
            let mut joined = false;
            for s in block.succs.iter().filter(|s| !s.edge.is_catch()) {
                if inside.contains(&s.block) {
                    stays = true;
                } else if join_blocks.contains(&s.block) {
                    joined = true;
                } else {
                    leaves = true;
                }
            }
            match rel {
                Some((i, Release::Tail)) if !stays && !joined => {
                    let key = self.block_key.get(b.index()).copied().flatten();
                    if matches!(block.term, Terminator::Throw(_)) && key != escape {
                        return Ok(Err("a throw after the release leaves by another chain"));
                    }
                    exits.push(i);
                }
                None if !leaves || after.contains(&b) => {}
                _ => return Ok(Err(unreleased)),
            }
        }
        for j in &join_blocks {
            let first = releases
                .get(j)
                .and_then(|r| r.iter().copied().find(|&(i, _)| !self.cx.removed(i)));
            match first {
                Some((i, Release::Join)) => exits.push(i),
                _ => return Ok(Err(unreleased)),
            }
        }
        Ok(Ok(exits))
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
        // Without subtypes, and with classes 2 and 3 subclasses of class 1 (an inner
        // `catch (IOException)` shadows an outer `catch (FileNotFoundException)`).
        let none = |_: TypeId, _: TypeId| false;
        let some = |x: TypeId, o: TypeId| o == TypeId(1) && x != o;
        for (seed, sub) in [
            (
                0x2545_f491_4f6c_dd1d_u64,
                &none as &dyn Fn(TypeId, TypeId) -> bool,
            ),
            (0x9e37_79b9_7f4a_7c15, &some),
        ] {
            let mut rng = Rng(seed);
            let mut fast = |x, o| sub(x, o);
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
                            nest_suffixes(&k2, &list, strict, &mut work, &mut fast),
                            reference::suffixes(&k2, &list, strict, sub),
                            "{k2:?} in {list:?} strict {strict}"
                        );
                    }
                }
                for strict in [true, false] {
                    let mut work = 0;
                    assert_eq!(
                        nest_suffixes(&k, &list, strict, &mut work, &mut fast),
                        reference::suffixes(&k, &list, strict, sub),
                        "{k:?} in {list:?} strict {strict}"
                    );
                    assert_eq!(
                        nests_in(&k, &list, strict, &mut work, &mut fast),
                        reference::nested(&k, &list, strict, sub)
                    );
                }
            }
        }
    }

    #[test]
    fn the_suffix_trie_finds_exactly_the_suffixes_that_are_lists_of_the_set() {
        let mut rng = Rng(0x5851_f42d_4c95_7f2d);
        for _ in 0..2_000 {
            let set: Vec<Vec<Catch>> = (0..rng.next(6)).map(|_| random_list(&mut rng, 4)).collect();
            let trie = SuffixKeys::new(set.iter().map(Vec::as_slice));
            for _ in 0..8 {
                // Often a list that ends like one of the set.
                let mut list = random_list(&mut rng, 3);
                if let Some(s) = set.get(rng.next(set.len() as u64 + 1) as usize) {
                    let cut = rng.next(s.len() as u64 + 1) as usize;
                    list.extend(s.get(cut..).unwrap_or(&[]).iter().copied());
                }
                let want: Vec<bool> = (0..=list.len())
                    .map(|m| {
                        let t = &list[m..];
                        t.is_empty() || set.iter().any(|s| s.as_slice() == t)
                    })
                    .collect();
                assert_eq!(trie.of(&list), want, "{list:?} in {set:?}");
                // The first later suffix of the set, without the empty one.
                let next = next_true(&want[..list.len()]);
                for j in 0..list.len() {
                    let brute = (j + 1..list.len()).find(|&m| want[m]);
                    assert_eq!(Some(next[j + 1]).filter(|&m| m < list.len()), brute);
                }
            }
        }
    }

    #[test]
    fn a_subclass_entry_dropped_under_its_superclass_still_nests() {
        // [IOException B23] inside `try { .. } catch (FileNotFoundException)`: d8 drops the
        // FNFE entry the IOException entry shadows (SuggestionsAdapter.getDrawable).
        let (ioe, fnfe) = (TypeId(1), TypeId(2));
        let mut sub = |x: TypeId, o: TypeId| x == fnfe && o == ioe;
        let inner = [Catch {
            ty: Some(ioe),
            handler: BlockId(23),
        }];
        let outer = [Catch {
            ty: Some(fnfe),
            handler: BlockId(51),
        }];
        let mut work = 0;
        assert!(nests_in(&inner, &outer, false, &mut work, &mut sub));
        // Only vacuously: the inner entry shadows all of the outer chain.
        assert!(!nests_in(&inner, &outer, true, &mut work, &mut sub));
        // The other way round FNFE does not catch every IOException.
        assert!(!nests_in(
            &outer,
            &[inner[0], outer[0]],
            false,
            &mut work,
            &mut sub
        ));
        let mut none = |_: TypeId, _: TypeId| false;
        assert!(!nests_in(&inner, &outer, false, &mut work, &mut none));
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
        let mut calls = 0u64;
        let mut sub = |_: TypeId, _: TypeId| {
            calls += 1;
            false
        };
        let ok = nest_suffixes(&k, &list, true, &mut work, &mut sub);
        assert_eq!(ok.len(), 257);
        assert!(work < 4 * 256 * 512, "{work}");
        // Each entry of the list is tested against each own entry at most once.
        assert!(calls <= 256 * 256, "{calls}");
    }
}
