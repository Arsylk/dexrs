//! The values the debug info's local variables hold: the binding rule of `docs/IR.md`
//! §6.
//!
//! While the blocks are lowered, [`Writes`] records every value an instruction writes to
//! a register, with the code unit after the instruction. Once SSA construction has
//! finished, pruned the dead phis and given the phis their hints, [`bind_locals`] decides
//! the bindings from those writes, the phis left in the method and the register states
//! construction computed. It reads that state and never creates a phi, so binding changes
//! nothing in the IR but [`MethodIr::local_bindings`](dexrs_ir::MethodIr::local_bindings)
//! and [`MethodIr::locals_ended`](dexrs_ir::MethodIr::locals_ended).
//!
//! Each local range `(reg, start, end)` with a declared type is bound
//!
//! - to the value `reg` holds at `start`: what the instruction that ends at `start` (or
//!   an earlier one of its block) wrote, or else the block's entry state, the phi at its
//!   start or the one value every path into it brings;
//! - to every value an instruction ending at `p + n` with `start < p + n < end` writes
//!   to exactly `reg` (the whole pair for a wide local), at `p + n`, and every phi for
//!   `reg` at a block start `b` with `start < b < end`, at `b`,
//!
//! each when the value has the width of the local's type and its hint fits that type.
//! A write of a value that did not survive into the IR (a copy of a phi that was pruned
//! as dead) is passed over, whatever registers it writes; so is a value whose primitive
//! kind widens to the local's without a conversion (`byte`, `short` or `char` into
//! `int`, `byte` into `short`), and a reference that does not fit a reference local
//! when the next change of the register is a `check-cast` of it in place (`x = (T)
//! expr`). The first other write to `reg` or to a register overlapping it, in code
//! order, ends the range's bindings and is counted.
//!
//! # Cost
//!
//! Binding is linear in the writes, phis and ranges, whatever the debug info holds.
//! Ranges of one register never overlap in debug info whose addresses only grow; a
//! `DBG_ADVANCE_PC` that wraps the address can make them overlap, and then only the
//! first of them by start (then by table position) is bound, so that every write is
//! examined for the ranges of at most three registers. The value at a range start comes
//! from a walk back through the control-flow graph when no read made construction
//! compute it; each walk resolves every state it enters (Tarjan's strongly connected
//! components, as a state on a cycle holds what the whole cycle brings) and remembers it
//! for the register, so no state is walked twice for one register while its ranges are
//! bound, in memory linear in the blocks. The walks of a method share a step bound
//! independent of the fuel; once it is spent, a start that needs a new walk is left
//! unbound.

use dexrs_insn::CodeUnit;
use dexrs_ir::{
    ConstValue, Def, Fuel, IrBuilder, LocalRange, LocalRangeId, Op, RegWidth, TypeHint, ValueId,
};
use dexrs_model::{Prim, Program, Subtype, Symbols, TypeId, TypeKind};

use crate::cfg::Cfg;
use crate::error::Result;
use crate::ssa::{From, Half, Slot, Ssa, from_edge};

/// The writes of a method's instructions to registers, in the order they were lowered.
#[derive(Debug, Default)]
pub(crate) struct Writes {
    /// Whether the method has local variables to bind, so that writes are worth keeping.
    on: bool,
    list: Vec<Event>,
}

impl Writes {
    /// A recorder that keeps writes only when `on`.
    pub(crate) fn new(on: bool) -> Self {
        Self {
            on,
            list: Vec::new(),
        }
    }

    /// Records that the instruction ending at code unit `end` writes `value` to `reg`
    /// (and `reg + 1` when `wide`).
    pub(crate) fn push(&mut self, reg: u16, wide: bool, value: ValueId, end: u32) {
        if self.on {
            self.list.push(Event {
                at: end,
                kind: WRITE,
                block: 0,
                reg,
                wide,
                value,
            });
        }
    }
}

/// An instruction's write, which takes effect after the instruction.
const WRITE: u8 = 0;
/// A phi, which takes effect at the start of its block, after the writes that end there.
const PHI: u8 = 1;

/// A change of a register's content: a write or a phi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    /// Where it takes effect: the end of the writing instruction, or the phi's block
    /// start.
    at: u32,
    /// [`WRITE`] or [`PHI`].
    kind: u8,
    /// The phi's block; 0 for a write.
    block: u32,
    /// The register, the low one of a pair.
    reg: u16,
    /// Whether it fills the pair `reg`, `reg + 1`.
    wide: bool,
    /// The value.
    value: ValueId,
}

impl Event {
    /// The order in which changes take effect.
    const fn order(&self) -> (u32, u8, u32) {
        (self.at, self.kind, self.block)
    }
}

/// A local's declared type as far as binding cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Declared {
    Prim(Prim),
    Ref(TypeId),
}

impl Declared {
    /// The declared type `ty` with its register width, `None` for `void` and for a type
    /// that is no descriptor.
    fn of(symbols: &Symbols, ty: TypeId) -> Option<(Self, u16)> {
        match symbols.type_kind(ty)? {
            TypeKind::Primitive(p) => Some((Self::Prim(p), RegWidth::of_prim(p)?.registers())),
            TypeKind::Class | TypeKind::Array => Some((Self::Ref(ty), 1)),
        }
    }
}

/// A local range binding works on: one with a declared type, not empty, whose registers
/// lie inside the frame.
#[derive(Clone, Copy, Debug)]
struct Range {
    id: LocalRangeId,
    reg: u16,
    /// The registers the declared type takes.
    width: u16,
    declared: Declared,
    start: u32,
    end: u32,
}

impl Range {
    /// Range `id`, `local`, of a frame of `registers` registers, when it is one to bind.
    fn of(symbols: &Symbols, id: LocalRangeId, local: &LocalRange, registers: u16) -> Option<Self> {
        let (declared, width) = Declared::of(symbols, local.ty?)?;
        let (reg, start, end) = (local.reg, local.start.0, local.end.0);
        if start >= end || u32::from(reg) + u32::from(width) > u32::from(registers) {
            return None;
        }
        Some(Self {
            id,
            reg,
            width,
            declared,
            start,
            end,
        })
    }
}

/// How a value relates to a local's declared type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    /// The local may hold it: it is bound.
    Yes,
    /// A primitive the local's kind widens without a conversion: Java assigns it to the
    /// local, but its kind is not the local's, so it is neither bound nor an end.
    Widens,
    /// It contradicts the declared type, or has another width.
    No,
}

/// Decides the local bindings of the method `b` builds and records them in `b`, with
/// the count of ranges a write ended early. `writes` are the instruction writes recorded
/// while lowering; construction must be finished ([`Ssa::finish`]). The walks to the
/// values at range starts take at most `walk_budget` steps in all.
pub(crate) fn bind_locals(
    program: &Program<'_>,
    cfg: &Cfg,
    b: &mut IrBuilder,
    ssa: &Ssa<'_>,
    writes: Writes,
    fuel: &mut Fuel,
    walk_budget: u64,
) -> Result<()> {
    let locals = b.meta().locals.len();
    if locals == 0 {
        return Ok(());
    }
    let symbols = program.symbols();
    let mut narrow = Vec::new();
    let mut wide = Vec::new();
    for e in writes.list {
        if e.wide {
            wide.push(e);
        } else {
            narrow.push(e);
        }
    }
    for (block, reg, w, value) in ssa.live_phis() {
        let at = cfg.block(block).map_or(0, |blk| blk.start);
        let e = Event {
            at,
            kind: PHI,
            block,
            reg,
            wide: w,
            value,
        };
        if w {
            wide.push(e);
        } else {
            narrow.push(e);
        }
    }
    fuel.consume(
        (narrow.len() as u64)
            .saturating_add(wide.len() as u64)
            .saturating_add(cfg.blocks.len() as u64)
            .saturating_add(locals as u64),
    )?;
    let key = |e: &Event| (e.reg, e.at, e.kind, e.block, e.value);
    narrow.sort_unstable_by_key(key);
    wide.sort_unstable_by_key(key);
    let mut starts: Vec<(u32, u32)> = cfg
        .blocks
        .iter()
        .enumerate()
        .map(|(i, blk)| (blk.start, i as u32))
        .collect();
    starts.sort_unstable();

    // The ranges to bind, by register and start. One register's ranges overlap only
    // when the debug info's address wrapped; a range that overlaps one kept before is
    // not bound.
    let registers = b.meta().registers;
    let mut ranges = Vec::new();
    for (i, local) in b.meta().locals.iter().enumerate() {
        fuel.consume(1)?;
        let Ok(id) = u32::try_from(i).map(LocalRangeId) else {
            break;
        };
        ranges.extend(Range::of(symbols, id, local, registers));
    }
    ranges.sort_unstable_by_key(|r| (r.reg, r.start, r.id));
    let mut last: Option<(u16, u32)> = None;
    ranges.retain(|r| {
        if last.is_some_and(|(reg, end)| reg == r.reg && r.start < end) {
            return false;
        }
        last = Some((r.reg, r.end));
        true
    });

    let mut binder = Binder {
        symbols,
        program,
        cfg,
        b,
        ssa,
        narrow,
        wide,
        starts,
        walk: Walk {
            memos: [Memo::default(), Memo::default()],
            left: walk_budget,
            nodes: Vec::new(),
            epoch: 0,
            open: Vec::new(),
            path: Vec::new(),
        },
        fuel,
    };
    let mut ended = 0u32;
    for range in &ranges {
        if binder.bind(range)? {
            ended = ended.saturating_add(1);
        }
    }
    binder.b.set_locals_ended(ended);
    Ok(())
}

/// What a register holds at a state of a walk, as far as the walk has seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// Nothing reached yet.
    Nothing,
    /// One slot on every path seen.
    One(Slot),
    /// Paths that disagree, or one reaching the method's entry with the register
    /// undefined: no one value.
    Many,
}

impl Reach {
    /// What two sets of paths bring together.
    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Nothing, x) | (x, Self::Nothing) => x,
            (Self::One(a), Self::One(b)) if a == b => self,
            _ => Self::Many,
        }
    }

    const fn slot(self) -> Option<Slot> {
        match self {
            Self::One(s) => Some(s),
            Self::Nothing | Self::Many => None,
        }
    }
}

/// Tarjan's bookkeeping of one state in the current walk.
#[derive(Clone, Copy, Debug)]
struct NodeState {
    /// The walk that entered it last.
    epoch: u32,
    /// Its depth-first number in that walk.
    num: u32,
    /// The lowest number it reaches through states still open.
    low: u32,
    /// Its position in [`Walk::open`].
    pos: usize,
    /// What its successors outside its component brought.
    acc: Reach,
}

impl NodeState {
    const EMPTY: Self = Self {
        epoch: 0,
        num: 0,
        low: 0,
        pos: 0,
        acc: Reach::Nothing,
    };
}

/// What one register holds at the states walks resolved for it.
#[derive(Debug, Default)]
struct Memo {
    /// The register, `None` until a walk claims the memo.
    reg: Option<u16>,
    /// The generation of the register's entries, renewed when the memo changes register,
    /// so that the entries of the one before need no clearing.
    generation: u32,
    /// Per state ([`node_index`]): the generation that resolved it and what it holds.
    /// Allocated when first claimed.
    states: Vec<(u32, Reach)>,
}

impl Memo {
    /// What the register holds at state `ni`, if a walk resolved it.
    fn get(&self, ni: usize) -> Option<Reach> {
        self.states
            .get(ni)
            .filter(|e| e.0 == self.generation)
            .map(|e| e.1)
    }

    /// Records what the register holds at state `ni`.
    fn set(&mut self, ni: usize, reach: Reach) {
        if let Some(e) = self.states.get_mut(ni) {
            *e = (self.generation, reach);
        }
    }

    /// Makes the memo the one of register `reg`, for `nodes` states, forgetting what it
    /// held for another register.
    fn claim(&mut self, reg: u16, nodes: usize) {
        if self.states.is_empty() {
            self.states = vec![(0, Reach::Nothing); nodes];
        }
        self.reg = Some(reg);
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.states.fill((0, Reach::Nothing));
            self.generation = 1;
        }
    }
}

/// The walks back from block entries to the states that reach them.
struct Walk {
    /// What two registers hold at the states walks resolved. Ranges are bound by
    /// register, and a range needs its register and, for a pair, the next one, so two
    /// memos keep every register's results for as long as they are asked for, in
    /// memory linear in the blocks.
    memos: [Memo; 2],
    /// Steps left for all walks of the method.
    left: u64,
    /// Per state ([`node_index`]): its bookkeeping, valid when its epoch is the current
    /// walk's. Allocated by the first walk.
    nodes: Vec<NodeState>,
    epoch: u32,
    /// The states entered whose component is not complete (Tarjan's stack).
    open: Vec<usize>,
    /// The depth-first path: each state with the index of its next successor.
    path: Vec<(From, u32)>,
}

/// The index of a walk state: `2b` for the end of block `b`, `2b + 1` for its entry.
fn node_index(node: From) -> usize {
    match node {
        From::End(b) => (b as usize).saturating_mul(2),
        From::Entry(b) => (b as usize).saturating_mul(2).saturating_add(1),
    }
}

impl Walk {
    /// The index of the memo of register `reg`, claiming one for it when neither is:
    /// the unused one, or the one of the lower register, which ranges taken by register
    /// no longer ask for.
    fn memo_of(&mut self, reg: u16, nodes: usize) -> usize {
        let [a, b] = &self.memos;
        if a.reg == Some(reg) {
            return 0;
        }
        if b.reg == Some(reg) {
            return 1;
        }
        let i = match (a.reg, b.reg) {
            (None, _) => 0,
            (_, None) => 1,
            (Some(x), Some(y)) => usize::from(x > y),
        };
        if let Some(m) = self.memos.get_mut(i) {
            m.claim(reg, nodes);
        }
        i
    }

    /// What memo `memo` holds at state `ni`.
    fn remembered(&self, memo: usize, ni: usize) -> Option<Reach> {
        self.memos.get(memo).and_then(|m| m.get(ni))
    }

    /// Records in memo `memo` what its register holds at state `ni`.
    fn remember(&mut self, memo: usize, ni: usize, reach: Reach) {
        if let Some(m) = self.memos.get_mut(memo) {
            m.set(ni, reach);
        }
    }
}

/// The state [`bind_locals`] works with.
struct Binder<'x, 'p> {
    symbols: &'x Symbols,
    program: &'x Program<'p>,
    cfg: &'x Cfg,
    b: &'x mut IrBuilder,
    ssa: &'x Ssa<'x>,
    /// One-register writes and phis, by register, then in the order they take effect.
    narrow: Vec<Event>,
    /// Pair writes and phis, by low register, then in the order they take effect.
    wide: Vec<Event>,
    /// `(start, block)` of every block, sorted.
    starts: Vec<(u32, u32)>,
    walk: Walk,
    fuel: &'x mut Fuel,
}

impl Binder<'_, '_> {
    /// Binds `range` and returns whether a write ended it early.
    fn bind(&mut self, range: &Range) -> Result<bool> {
        let &Range {
            id,
            reg,
            width,
            declared,
            start,
            end,
        } = range;
        if let Some(v) = self.value_at(reg, width, start)? {
            if self.fit(v, declared, width) == Fit::Yes {
                self.b.bind_local(id, v, CodeUnit(start));
            }
        }
        // The runs of changes that touch the local's registers: which list, and the
        // range of the run from its first change after `start`.
        let mut cursors = [(false, 0usize, 0usize); 5];
        for (slot, (list, r)) in cursors.iter_mut().zip(touching(reg, width)) {
            let Some(r) = r else { continue };
            let (from, to) = run_of(self.list(list), r);
            let events = self.list(list).get(from..to).unwrap_or(&[]);
            *slot = (list, from + events.partition_point(|e| e.at <= start), to);
        }
        loop {
            let Some((k, e)) = self.next_change(&cursors, end) else {
                return Ok(false);
            };
            if let Some(c) = cursors.get_mut(k) {
                c.1 += 1;
            }
            self.fuel.consume(1)?;
            let v = self.b.resolve(e.value);
            if !self.is_live(v) {
                // A copy of a phi nothing needed: no value of the IR, and nothing a
                // statement assigns, whichever registers it writes.
                continue;
            }
            if e.reg != reg || u16::from(e.wide) + 1 != width {
                return Ok(true);
            }
            match self.fit(v, declared, width) {
                Fit::Yes => self.b.bind_local(id, v, CodeUnit(e.at)),
                Fit::Widens => {}
                Fit::No => {
                    // `x = (T) expr` evaluates expr into x's register and casts it in
                    // place: the uncast reference is no value of x, the cast decides.
                    let next = self.next_change(&cursors, end).map(|(_, n)| n);
                    if !(matches!(declared, Declared::Ref(_)) && self.casts(next, reg, v)) {
                        return Ok(true);
                    }
                }
            }
        }
    }

    /// The first change, in the order changes take effect, among the runs of
    /// `cursors` that takes effect before `end`, with the index of its cursor.
    fn next_change(&self, cursors: &[(bool, usize, usize); 5], end: u32) -> Option<(usize, Event)> {
        let mut next: Option<(usize, Event)> = None;
        for (k, &(list, i, to)) in cursors.iter().enumerate() {
            if i >= to {
                continue;
            }
            if let Some(&e) = self.list(list).get(i) {
                if e.at < end && next.is_none_or(|(_, n)| e.order() < n.order()) {
                    next = Some((k, e));
                }
            }
        }
        next
    }

    /// Whether `next` is an instruction's write to exactly the one register `reg` of a
    /// `check-cast` of `v`.
    fn casts(&mut self, next: Option<Event>, reg: u16, v: ValueId) -> bool {
        let Some(n) = next else {
            return false;
        };
        if n.kind != WRITE || n.reg != reg || n.wide {
            return false;
        }
        let w = self.b.resolve(n.value);
        let Some(Def::Inst(i)) = self.b.def(w) else {
            return false;
        };
        let Some(Op::CheckCast { obj, .. }) = self.b.inst(i).map(|inst| inst.op) else {
            return false;
        };
        self.b.resolve(obj) == v
    }

    fn list(&self, wide: bool) -> &[Event] {
        if wide { &self.wide } else { &self.narrow }
    }

    /// The value the `width` registers from `reg` hold at code unit `at`, before the
    /// instruction there: `None` when no instruction starts there, when they hold no one
    /// value of that width, or when the value did not survive into the IR.
    fn value_at(&mut self, reg: u16, width: u16, at: u32) -> Result<Option<ValueId>> {
        let Some((block, block_start)) = self.block_at(at) else {
            return Ok(None);
        };
        // The last change inside the block before `at`, if any, decides.
        let mut last: Option<Event> = None;
        for (list, r) in touching(reg, width) {
            let Some(r) = r else { continue };
            let (from, to) = run_of(self.list(list), r);
            let events = self.list(list).get(from..to).unwrap_or(&[]);
            let i = events.partition_point(|e| e.at <= at);
            if let Some(&e) = i.checked_sub(1).and_then(|i| events.get(i)) {
                if e.at > block_start && last.is_none_or(|l| e.order() > l.order()) {
                    last = Some(e);
                }
            }
        }
        let value = match last {
            Some(e) if e.reg == reg && u16::from(e.wide) + 1 == width => e.value,
            Some(_) => return Ok(None),
            None => {
                let entry = From::Entry(block);
                if width == 1 {
                    match self.reaching(reg, entry)? {
                        Some(Slot {
                            value,
                            half: Half::Single,
                        }) => value,
                        _ => return Ok(None),
                    }
                } else {
                    let lo = self.reaching(reg, entry)?;
                    let hi = self.reaching(reg + 1, entry)?;
                    match (lo, hi) {
                        (
                            Some(Slot {
                                value,
                                half: Half::Low,
                            }),
                            Some(Slot {
                                value: high,
                                half: Half::High,
                            }),
                        ) if value == high => value,
                        _ => return Ok(None),
                    }
                }
            }
        };
        let value = self.b.resolve(value);
        Ok(self.is_live(value).then_some(value))
    }

    /// The block holding code unit `at` and its start: the block that starts there (the
    /// one holding code, after any synthetic block with that start), or the block with an
    /// instruction there.
    fn block_at(&self, at: u32) -> Option<(u32, u32)> {
        let i = self.starts.partition_point(|&(s, _)| s <= at);
        let &(start, block) = self.starts.get(i.checked_sub(1)?)?;
        if start == at {
            return Some((block, start));
        }
        let insns = self.cfg.insns_of(block);
        insns
            .binary_search_by_key(&at, |insn| insn.at().0)
            .ok()
            .map(|_| (block, start))
    }

    /// What `reg` holds at `from` as construction sees it, without creating anything:
    /// the one slot every path reaching back to a write or a computed state brings, or
    /// `None` when paths disagree (a phi would be needed, and there is none), when some
    /// path reaches the method's entry with the register undefined, or when the walks'
    /// step bound is spent.
    ///
    /// The walk is Tarjan's algorithm over the states that hold what their predecessors
    /// bring (a block end the block does not write, a block entry no read computed),
    /// and every state it completes is remembered for `reg`: a state's answer is what
    /// its whole strongly connected component brings, as each of them reaches the
    /// others. When paths disagree every state still open reaches the disagreement, and
    /// all of them are remembered as holding no one value.
    fn reaching(&mut self, reg: u16, from: From) -> Result<Option<Slot>> {
        let nodes = self.cfg.blocks.len().saturating_mul(2);
        let memo = self.walk.memo_of(reg, nodes);
        if let Some(known) = self.known(reg, memo, from) {
            return Ok(known.slot());
        }
        if self.walk.nodes.is_empty() {
            self.walk.nodes = vec![NodeState::EMPTY; nodes];
        }
        self.walk.epoch = self.walk.epoch.wrapping_add(1);
        if self.walk.epoch == 0 {
            self.walk.nodes.fill(NodeState::EMPTY);
            self.walk.epoch = 1;
        }
        self.walk.open.clear();
        self.walk.path.clear();
        let mut count = 0u32;
        if !self.enter(from, &mut count)? {
            return Ok(None);
        }
        while let Some(&(node, k)) = self.walk.path.last() {
            let ni = node_index(node);
            if let Some(next) = self.successor(node, k) {
                if let Some(top) = self.walk.path.last_mut() {
                    top.1 = k.saturating_add(1);
                }
                if !self.step()? {
                    return Ok(None);
                }
                if let Some(known) = self.known(reg, memo, next) {
                    if self.absorb(memo, ni, known) {
                        return Ok(None);
                    }
                    continue;
                }
                let wi = node_index(next);
                match self.walk.nodes.get(wi) {
                    // Entered and not complete: on the stack, so in node's component.
                    Some(w) if w.epoch == self.walk.epoch => {
                        let num = w.num;
                        if let Some(n) = self.walk.nodes.get_mut(ni) {
                            n.low = n.low.min(num);
                        }
                    }
                    _ => {
                        if !self.enter(next, &mut count)? {
                            return Ok(None);
                        }
                    }
                }
                continue;
            }
            // Every successor is seen.
            self.walk.path.pop();
            let Some(&state) = self.walk.nodes.get(ni) else {
                return Ok(None);
            };
            let complete = if state.low == state.num {
                let members = self.walk.open.get(state.pos..).unwrap_or(&[]);
                let answer = members.iter().fold(Reach::Nothing, |acc, &m| {
                    acc.meet(self.walk.nodes.get(m).map_or(Reach::Many, |n| n.acc))
                });
                for i in state.pos..self.walk.open.len() {
                    if let Some(&m) = self.walk.open.get(i) {
                        self.walk.remember(memo, m, answer);
                    }
                }
                self.walk.open.truncate(state.pos);
                Some(answer)
            } else {
                None
            };
            if let Some(&(parent, _)) = self.walk.path.last() {
                let pi = node_index(parent);
                match complete {
                    Some(answer) => {
                        if self.absorb(memo, pi, answer) {
                            return Ok(None);
                        }
                    }
                    None => {
                        if let Some(p) = self.walk.nodes.get_mut(pi) {
                            p.low = p.low.min(state.low);
                        }
                    }
                }
            }
        }
        Ok(self.known(reg, memo, from).and_then(Reach::slot))
    }

    /// What `reg` holds at `node` without walking: a write of the block, an entry
    /// state construction computed, the undefined register at an entry without
    /// predecessors, or what an earlier walk resolved (in memo `memo`, `reg`'s). `None`
    /// when a walk must go on through the node's predecessors.
    fn known(&mut self, reg: u16, memo: usize, node: From) -> Option<Reach> {
        let slot = match node {
            From::End(b) => self.ssa.end_slot(b, reg),
            From::Entry(b) => {
                let slot = self.ssa.entry_slot(b, reg);
                if slot.is_none() && self.cfg.preds_of(b).is_empty() {
                    return Some(Reach::Many);
                }
                slot
            }
        };
        match slot {
            Some(s) => Some(Reach::One(Slot {
                value: self.b.resolve(s.value),
                half: s.half,
            })),
            None => self.walk.remembered(memo, node_index(node)),
        }
    }

    /// The `k`th state whose content `node` holds: the block's entry for its end, the
    /// state each predecessor edge passes on for an entry.
    fn successor(&self, node: From, k: u32) -> Option<From> {
        match node {
            From::End(b) => (k == 0).then_some(From::Entry(b)),
            From::Entry(b) => self.cfg.preds_of(b).get(k as usize).map(|&e| from_edge(e)),
        }
    }

    /// Takes one step of a walk: `false` when the step bound is spent.
    fn step(&mut self) -> Result<bool> {
        let Some(left) = self.walk.left.checked_sub(1) else {
            return Ok(false);
        };
        self.walk.left = left;
        self.fuel.consume(1)?;
        Ok(true)
    }

    /// Enters `node` in the current walk with the next depth-first number: `false` when
    /// the step bound is spent.
    fn enter(&mut self, node: From, count: &mut u32) -> Result<bool> {
        if !self.step()? {
            return Ok(false);
        }
        let pos = self.walk.open.len();
        let ni = node_index(node);
        let Some(state) = self.walk.nodes.get_mut(ni) else {
            return Ok(false);
        };
        *state = NodeState {
            epoch: self.walk.epoch,
            num: *count,
            low: *count,
            pos,
            acc: Reach::Nothing,
        };
        *count = count.saturating_add(1);
        self.walk.open.push(ni);
        self.walk.path.push((node, 0));
        Ok(true)
    }

    /// Adds what a successor brings to open state `ni`. When that leaves no one value,
    /// every open state (each reaches `ni`) is remembered in memo `memo` as holding
    /// none, the walk ends, and `true` is returned.
    fn absorb(&mut self, memo: usize, ni: usize, brought: Reach) -> bool {
        let Some(n) = self.walk.nodes.get_mut(ni) else {
            return false;
        };
        n.acc = n.acc.meet(brought);
        if n.acc != Reach::Many {
            return false;
        }
        for i in 0..self.walk.open.len() {
            if let Some(&m) = self.walk.open.get(i) {
                self.walk.remember(memo, m, Reach::Many);
            }
        }
        self.walk.open.clear();
        self.walk.path.clear();
        true
    }

    /// Whether `v` (resolved) is a value of the IR being built: not a removed phi.
    fn is_live(&self, v: ValueId) -> bool {
        match self.b.def(v) {
            Some(Def::Phi(i)) => !self.b.is_removed(i),
            Some(_) => true,
            None => false,
        }
    }

    /// How `v` fits a local of type `declared` taking `width` registers: it needs that
    /// width and a hint that does not contradict the type. A hint contradicts it when it
    /// is `Prim` or `Exact` of another primitive kind or of a class that is provably not
    /// a subtype of the declared one, `Wide` for a reference, `Int32` for a reference
    /// unless `v` is a `const 0`, or `Ref` for a primitive; a primitive kind that widens
    /// to the declared one without a conversion is [`Fit::Widens`] instead.
    fn fit(&self, v: ValueId, declared: Declared, width: u16) -> Fit {
        let Some(hint) = self.b.hint(v) else {
            return Fit::No;
        };
        if hint_width(self.symbols, hint) != Some(width) {
            return Fit::No;
        }
        match (hint, declared) {
            (TypeHint::Null, _)
            | (TypeHint::Int32 | TypeHint::Wide, Declared::Prim(_))
            | (TypeHint::Ref, Declared::Ref(_)) => Fit::Yes,
            (TypeHint::Int32, Declared::Ref(_)) => {
                if self.is_const_zero(v) {
                    Fit::Yes
                } else {
                    Fit::No
                }
            }
            (TypeHint::Unknown, _)
            | (TypeHint::Wide | TypeHint::Prim(_), Declared::Ref(_))
            | (TypeHint::Ref, Declared::Prim(_)) => Fit::No,
            (TypeHint::Prim(p), Declared::Prim(d)) => prim_fit(p, d),
            (TypeHint::Exact(t), _) => match (self.symbols.type_kind(t), declared) {
                (Some(TypeKind::Primitive(p)), Declared::Prim(d)) => prim_fit(p, d),
                (Some(TypeKind::Class | TypeKind::Array), Declared::Ref(d)) => {
                    if self.program.is_subtype(t, d) == Subtype::No {
                        Fit::No
                    } else {
                        Fit::Yes
                    }
                }
                _ => Fit::No,
            },
        }
    }

    /// Whether `v` is defined by a `const` of the 32-bit value 0.
    fn is_const_zero(&self, v: ValueId) -> bool {
        let Some(Def::Inst(i)) = self.b.def(v) else {
            return false;
        };
        matches!(
            self.b.inst(i).map(|inst| inst.op),
            Some(Op::Const {
                value: ConstValue::I32(0),
                ..
            })
        )
    }
}

/// How a value of primitive kind `p` fits a local of kind `d`: the same kind fits, a
/// kind Java widens to `d` with no conversion instruction (JLS §5.1.2: `byte`, `short`
/// and `char` into `int`, `byte` into `short`) widens, any other contradicts.
fn prim_fit(p: Prim, d: Prim) -> Fit {
    if p == d {
        Fit::Yes
    } else if matches!(
        (p, d),
        (Prim::Byte | Prim::Short | Prim::Char, Prim::Int) | (Prim::Byte, Prim::Short)
    ) {
        Fit::Widens
    } else {
        Fit::No
    }
}

/// The lists and registers whose changes touch the `width` registers from `reg`: a pair
/// at `reg - 1`, anything at `reg`, and for a pair anything at `reg + 1`. `true` selects
/// the list of pair changes.
fn touching(reg: u16, width: u16) -> [(bool, Option<u16>); 5] {
    let pair = width == 2;
    [
        (true, reg.checked_sub(1)),
        (false, Some(reg)),
        (true, Some(reg)),
        (false, if pair { reg.checked_add(1) } else { None }),
        (true, if pair { reg.checked_add(1) } else { None }),
    ]
}

/// The range of the changes of register `reg` in `list`, which is sorted by register.
fn run_of(list: &[Event], reg: u16) -> (usize, usize) {
    let start = list.partition_point(|e| e.reg < reg);
    let len = list
        .get(start..)
        .map_or(0, |rest| rest.partition_point(|e| e.reg == reg));
    (start, start + len)
}

/// The register width a hint gives a value, `None` when it gives none.
fn hint_width(symbols: &Symbols, hint: TypeHint) -> Option<u16> {
    let w = match hint {
        TypeHint::Exact(t) => match symbols.type_kind(t)? {
            TypeKind::Primitive(p) => RegWidth::of_prim(p)?,
            TypeKind::Class | TypeKind::Array => RegWidth::Single,
        },
        other => other.width()?,
    };
    Some(w.registers())
}
