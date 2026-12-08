//! On-the-fly SSA construction after Braun, Buchwald, Hack, Leißa, Mallon and Zwinkau,
//! "Simple and Efficient Construction of Static Single Assignment Form" (CC 2013).
//!
//! Variables are Dalvik registers. A wide value occupies a pair: the low register holds
//! it as [`Half::Low`] and the next one as [`Half::High`], so a write to either register
//! of a pair leaves the other half without its partner, and a later wide read finds the
//! pair broken. That is the kill semantics of `docs/IR.md` §1 without any bookkeeping
//! on writes.
//!
//! Each block has two states per register: at its end (the block's own last write, or
//! else its entry state) and at its entry (a phi of the block, or the state its only
//! predecessor passes on). A normal edge passes on the predecessor's end state; a catch
//! edge passes on its entry state, because the throwing instruction is the first of its
//! block and the exception leaves before it writes anything (`docs/IR.md` §2).
//!
//! Reads that need a phi in a block whose predecessors are not all filled yet get an
//! incomplete phi, which [`Ssa::end_block`] completes when it seals the block. Phis that
//! turn out trivial are replaced at once, and the phis using them are re-examined
//! through a worklist that holds each phi once; every operand scan is charged to the
//! method's step budget. Every walk is iterative, with an explicit stack of phis waiting
//! for operands, so a long chain of blocks cannot exhaust the thread's stack.
//!
//! # Width conflicts
//!
//! A one-register phi takes whatever its predecessors hold, halves of wide values
//! included. When some operand is half of a wide value, the phi is a width conflict: the
//! paths into its block disagree on the register's width, which ART's verifier merges
//! into its `Conflict` type. ART lets `move` and `move-object` copy a conflict and
//! rejects every other read of it. So a copy ([`Ssa::read_copy`]) passes a conflict on,
//! while an ordinary read ([`Ssa::read`]) of one is a [`Error::WidthMismatch`], at once
//! when the phi is complete and in [`Ssa::finish`] otherwise, where every phi that an
//! instruction, a terminator or another used phi needs is checked. A conflict nothing
//! needs is pruned with the other unused phis, so it never reaches the IR. A copy of a
//! phi that holds the same half of wide values on every path is no copy of a conflict,
//! and [`Ssa::finish`] rejects it, as ART rejects a one-register copy of a half. A wide
//! phi stays strict: a wide read needs a pair on every path.
//!
//! # Storage
//!
//! The per-block end states share one array, the incomplete phis of a block and the
//! users of a phi are linked lists through shared arrays, and the cached entry states
//! sit in one hash map with a per-method seeded hash, so construction allocates per
//! method, not per block or per phi.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use dexrs_insn::CodeUnit;
use dexrs_ir::{BlockId, Fuel, InstId, IrBuilder, Op, Operands, TypeHint, ValueId};
use dexrs_model::{Prim, Symbols, TypeKind};

use crate::cfg::{Cfg, Edge};
use crate::error::{Error, Result};

/// Which part of a value a register holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Half {
    /// A one-register value.
    Single,
    /// The low register of a wide value.
    Low,
    /// The high register of a wide value.
    High,
}

/// What a register holds: a value, or half of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) value: ValueId,
    pub(crate) half: Half,
}

/// Where a walk starts: the state at the end of a block or at its entry.
#[derive(Clone, Copy, Debug)]
pub(crate) enum From {
    End(u32),
    Entry(u32),
}

/// The state an edge passes on.
pub(crate) const fn from_edge(e: Edge) -> From {
    if e.kind.is_catch() {
        From::Entry(e.block)
    } else {
        From::End(e.block)
    }
}

/// What a register may hold on some path, as bits: a one-register value, the low half
/// or the high half of a wide value.
const KIND_SINGLE: u8 = 1;
const KIND_LOW: u8 = 2;
const KIND_HIGH: u8 = 4;
const KIND_HALVES: u8 = KIND_LOW | KIND_HIGH;

/// No phi, link or list entry.
const NONE: u32 = u32::MAX;

/// A singly linked list of phis in [`Ssa::links`].
#[derive(Clone, Copy, Debug)]
struct List {
    head: u32,
    tail: u32,
}

impl List {
    const EMPTY: Self = Self {
        head: NONE,
        tail: NONE,
    };
}

/// One phi the construction created.
#[derive(Clone, Copy, Debug)]
struct Phi {
    inst: InstId,
    value: ValueId,
    block: u32,
    reg: u16,
    wide: bool,
    /// `(start, len)` in [`Ssa::phi_args`] and [`Ssa::phi_halves`], once complete.
    args: (u32, u32),
    /// The phis whose operands include this one. An entry may repeat or name a phi
    /// that was replaced since; both only cost a skipped visit.
    users: List,
    /// The next phi of the incomplete list of the phi's block.
    next_incomplete: u32,
    /// Not replaced and not removed.
    live: bool,
    complete: bool,
    /// For a one-register phi, once complete: [`KIND_SINGLE`] when an operand is a
    /// one-register value that is no phi, [`KIND_LOW`] or [`KIND_HIGH`] when one is that
    /// half of a wide value. Either half makes the phi a width conflict.
    own: u8,
    /// The read that created it, for error messages.
    at: CodeUnit,
}

impl Phi {
    /// Whether some operand is half of a wide value although the phi is one register.
    const fn is_conflict(&self) -> bool {
        !self.wide && self.own & KIND_HALVES != 0
    }

    /// Whether the phi holds a one-register value on some path, or both halves, so
    /// that copying it is never a copy of only one half.
    const fn copy_is_settled(&self) -> bool {
        self.complete && (self.own & KIND_SINGLE != 0 || self.own & KIND_HALVES == KIND_HALVES)
    }
}

/// A phi waiting for its operands.
#[derive(Clone, Copy, Debug)]
struct Frame {
    phi: u32,
    /// The predecessor whose operand is read next.
    next: u32,
    /// The low half read for a wide phi, waiting for its high half.
    lo: Option<ValueId>,
    /// Where this phi's operands start in [`Ssa::args`].
    args_base: usize,
}

enum Walked {
    Found(Slot),
    NewPhi(u32),
}

#[derive(Clone, Copy, Debug)]
enum Job {
    Read(u16, From, Half),
    Complete(u32),
}

/// The key of the entry state of `reg` in `block`.
fn entry_key(block: u32, reg: u16) -> u64 {
    (u64::from(block) << 16) | u64::from(reg)
}

/// The hash of the entry-state map: the 64-bit finalizer of Murmur3 over the key and a
/// seed drawn per method, cheaper than the standard library's hash and still
/// unpredictable to the input.
#[derive(Clone, Copy, Debug)]
struct EntryHashState {
    seed: u64,
}

impl EntryHashState {
    fn new() -> Self {
        Self {
            seed: RandomState::new().hash_one(0x5eed_u64),
        }
    }
}

impl BuildHasher for EntryHashState {
    type Hasher = EntryHasher;

    fn build_hasher(&self) -> EntryHasher {
        EntryHasher {
            seed: self.seed,
            value: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct EntryHasher {
    seed: u64,
    value: u64,
}

impl Hasher for EntryHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.value = self.value.rotate_left(8) ^ u64::from(b);
        }
    }

    fn write_u64(&mut self, v: u64) {
        self.value = v;
    }

    fn finish(&self) -> u64 {
        let mut x = self.value ^ self.seed;
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        x ^ (x >> 33)
    }
}

/// The SSA construction state of one method.
#[derive(Debug)]
pub(crate) struct Ssa<'f> {
    registers: u16,
    cur_block: u32,
    /// The writes of the block being filled.
    cur: Vec<Option<Slot>>,
    touched: Vec<u16>,
    /// The writes of every filled block, by block and then by register.
    end_slots: Vec<(u16, Slot)>,
    /// Per block: its range of [`Self::end_slots`].
    end_range: Vec<(u32, u32)>,
    /// Entry states computed so far, by [`entry_key`].
    entry: HashMap<u64, Slot, EntryHashState>,
    filled: Vec<bool>,
    sealed: Vec<bool>,
    /// Per block: the predecessors (counted once each) not filled yet.
    pending: Vec<u32>,
    /// Per block: the incomplete phis to complete when it is sealed, in creation order.
    incomplete: Vec<List>,
    phis: Vec<Phi>,
    phi_args: Vec<ValueId>,
    /// The half each operand in [`Self::phi_args`] held.
    phi_halves: Vec<Half>,
    /// `(phi, next link)`: the nodes of the users lists.
    links: Vec<(u32, u32)>,
    /// Per value: the phi defining it, or [`NONE`].
    phi_of: Vec<u32>,
    frames: Vec<Frame>,
    args: Vec<Slot>,
    chain: Vec<u32>,
    work: Vec<u32>,
    /// Per phi: whether it is in [`Self::work`].
    queued: Vec<bool>,
    seen: Vec<u32>,
    /// Copies of one-register phis that may hold only one half of wide values:
    /// `(value, at, register)`, checked by [`Self::finish`].
    copies: Vec<(ValueId, CodeUnit, u16)>,
    /// Steps left before the method counts as too large to lift.
    budget: u64,
    /// The caller's work budget, which every step is charged to as well.
    fuel: &'f mut Fuel,
}

impl<'f> Ssa<'f> {
    /// The state for `cfg` with `registers` registers, allowing `budget` steps of phi
    /// creation, state walking and operand scanning, each also charged to `fuel`.
    pub(crate) fn new(cfg: &Cfg, registers: u16, budget: u64, fuel: &'f mut Fuel) -> Self {
        let n = cfg.blocks.len();
        let mut pending = vec![0u32; n];
        for (b, slot) in pending.iter_mut().enumerate() {
            // Predecessors are listed by predecessor, so equal ones are adjacent.
            let mut last = None;
            for e in cfg.preds_of(b as u32) {
                if last != Some(e.block) {
                    *slot += 1;
                    last = Some(e.block);
                }
            }
        }
        let sealed = pending.iter().map(|&p| p == 0).collect();
        Self {
            registers,
            cur_block: 0,
            cur: vec![None; usize::from(registers)],
            touched: Vec::new(),
            end_slots: Vec::new(),
            end_range: vec![(0, 0); n],
            entry: HashMap::with_hasher(EntryHashState::new()),
            filled: vec![false; n],
            sealed,
            pending,
            incomplete: vec![List::EMPTY; n],
            phis: Vec::new(),
            phi_args: Vec::new(),
            phi_halves: Vec::new(),
            links: Vec::new(),
            phi_of: Vec::new(),
            frames: Vec::new(),
            args: Vec::new(),
            chain: Vec::new(),
            work: Vec::new(),
            queued: Vec::new(),
            seen: vec![0; n],
            copies: Vec::new(),
            budget,
            fuel,
        }
    }

    /// Spends `steps` steps of construction: of the caller's fuel and of the method's
    /// own bound.
    fn spend(&mut self, steps: u64, at: CodeUnit) -> Result<()> {
        self.fuel.consume(steps)?;
        self.budget = self.budget.checked_sub(steps).ok_or(Error::Malformed {
            at,
            what: "the method is too large to lift",
        })?;
        Ok(())
    }

    /// Charges `units` of other work to the caller's fuel.
    pub(crate) fn charge(&mut self, units: u64) -> Result<()> {
        Ok(self.fuel.consume(units)?)
    }

    /// The caller's fuel, for the work that follows construction.
    pub(crate) fn fuel(&mut self) -> &mut Fuel {
        self.fuel
    }

    /// The entry state of `reg` in `block` that construction computed, if any read
    /// needed it: a phi of the block or what its predecessors pass on. The value may
    /// since have been replaced ([`IrBuilder::resolve`]) or removed.
    pub(crate) fn entry_slot(&self, block: u32, reg: u16) -> Option<Slot> {
        self.entry.get(&entry_key(block, reg)).copied()
    }

    /// The last write of `block` to `reg`, if it has one.
    pub(crate) fn end_slot(&self, block: u32, reg: u16) -> Option<Slot> {
        self.end_def(block, reg)
    }

    /// The phis left after [`finish`](Self::finish): `(block, reg, wide, value)`, in
    /// creation order.
    pub(crate) fn live_phis(&self) -> impl Iterator<Item = (u32, u16, bool, ValueId)> + '_ {
        self.phis
            .iter()
            .filter(|p| p.live)
            .map(|p| (p.block, p.reg, p.wide, p.value))
    }

    fn check(&self, reg: u16, wide: bool, at: CodeUnit) -> Result<()> {
        let last = u32::from(reg) + u32::from(wide);
        if last >= u32::from(self.registers) {
            return Err(Error::RegisterOutOfRange {
                at,
                reg: last,
                registers: self.registers,
            });
        }
        Ok(())
    }

    /// Makes `value` the entry state of `reg` (and of `reg + 1` when it is `wide`) in
    /// block `block`, which has no predecessors: a parameter of the method.
    pub(crate) fn param(
        &mut self,
        block: u32,
        reg: u16,
        value: ValueId,
        wide: bool,
        at: CodeUnit,
    ) -> Result<()> {
        self.check(reg, wide, at)?;
        if wide {
            self.entry.insert(
                entry_key(block, reg),
                Slot {
                    value,
                    half: Half::Low,
                },
            );
            self.entry.insert(
                entry_key(block, reg + 1),
                Slot {
                    value,
                    half: Half::High,
                },
            );
        } else {
            self.entry.insert(
                entry_key(block, reg),
                Slot {
                    value,
                    half: Half::Single,
                },
            );
        }
        Ok(())
    }

    /// Starts filling block `block`.
    pub(crate) fn begin_block(&mut self, block: u32) {
        self.cur_block = block;
    }

    fn local(&self, reg: u16) -> Option<Slot> {
        self.cur.get(usize::from(reg)).copied().flatten()
    }

    /// What the one-register variable `reg` holds at the current point of the block
    /// being filled, for the instruction at `at`: a one-register slot, or an error when
    /// it holds half of a wide value without a conflict.
    fn read_single(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        reg: u16,
        at: CodeUnit,
    ) -> Result<ValueId> {
        self.check(reg, false, at)?;
        let slot = if let Some(s) = self.local(reg) {
            s
        } else {
            let from = From::Entry(self.cur_block);
            self.run(b, cfg, Job::Read(reg, from, Half::Single), at)?
        };
        if slot.half != Half::Single {
            return Err(Error::WidthMismatch {
                at,
                reg,
                wide: false,
            });
        }
        Ok(b.resolve(slot.value))
    }

    /// The value of the one-register variable `reg` at the current point of the block
    /// being filled, for the instruction at `at`, which uses it: a width conflict is an
    /// error.
    pub(crate) fn read(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        reg: u16,
        at: CodeUnit,
    ) -> Result<ValueId> {
        let value = self.read_single(b, cfg, reg, at)?;
        let conflict = self
            .phi_index(value)
            .and_then(|p| self.phis.get(p as usize))
            .is_some_and(|phi| phi.complete && phi.is_conflict());
        if conflict {
            return Err(Error::WidthMismatch {
                at,
                reg,
                wide: false,
            });
        }
        Ok(value)
    }

    /// The value of the one-register variable `reg` for `move` or `move-object` at `at`,
    /// which only copies it: a width conflict is passed on, and only half of a wide value
    /// on every path is an error, now or in [`finish`](Self::finish).
    pub(crate) fn read_copy(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        reg: u16,
        at: CodeUnit,
    ) -> Result<ValueId> {
        let value = self.read_single(b, cfg, reg, at)?;
        if let Some(phi) = self
            .phi_index(value)
            .and_then(|p| self.phis.get(p as usize))
        {
            if !phi.wide && !phi.copy_is_settled() {
                self.copies.push((value, at, reg));
            }
        }
        Ok(value)
    }

    /// The value of the register pair `reg`, `reg + 1` at the current point of the block
    /// being filled, for the instruction at `at`.
    pub(crate) fn read_wide(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        reg: u16,
        at: CodeUnit,
    ) -> Result<ValueId> {
        self.check(reg, true, at)?;
        let mismatch = Error::WidthMismatch {
            at,
            reg,
            wide: true,
        };
        let from = From::Entry(self.cur_block);
        let lo = match self.local(reg) {
            Some(s) => s,
            None => self.run(b, cfg, Job::Read(reg, from, Half::Low), at)?,
        };
        if lo.half != Half::Low {
            return Err(mismatch);
        }
        let hi = match self.local(reg + 1) {
            Some(s) => s,
            None => self.run(b, cfg, Job::Read(reg + 1, from, Half::High), at)?,
        };
        let value = b.resolve(lo.value);
        if hi.half != Half::High || b.resolve(hi.value) != value {
            return Err(mismatch);
        }
        Ok(value)
    }

    /// Makes `value` the content of `reg` (of the pair `reg`, `reg + 1` when `wide`) from
    /// here on in the block being filled.
    pub(crate) fn write(
        &mut self,
        reg: u16,
        value: ValueId,
        wide: bool,
        at: CodeUnit,
    ) -> Result<()> {
        self.check(reg, wide, at)?;
        if wide {
            self.set(
                reg,
                Slot {
                    value,
                    half: Half::Low,
                },
            );
            self.set(
                reg + 1,
                Slot {
                    value,
                    half: Half::High,
                },
            );
        } else {
            self.set(
                reg,
                Slot {
                    value,
                    half: Half::Single,
                },
            );
        }
        Ok(())
    }

    fn set(&mut self, reg: u16, slot: Slot) {
        if let Some(c) = self.cur.get_mut(usize::from(reg)) {
            if c.is_none() {
                self.touched.push(reg);
            }
            *c = Some(slot);
        }
    }

    /// Finishes the block being filled: records its end state and seals every successor
    /// whose predecessors are now all filled.
    pub(crate) fn end_block(&mut self, b: &mut IrBuilder, cfg: &Cfg) -> Result<()> {
        let block = self.cur_block;
        let start = self.end_slots.len();
        for &reg in &self.touched {
            if let Some(s) = self.cur.get_mut(usize::from(reg)).and_then(Option::take) {
                self.end_slots.push((reg, s));
            }
        }
        self.touched.clear();
        if let Some(own) = self.end_slots.get_mut(start..) {
            own.sort_unstable_by_key(|e| e.0);
        }
        if let Some(range) = self.end_range.get_mut(block as usize) {
            *range = (start as u32, (self.end_slots.len() - start) as u32);
        }
        if let Some(f) = self.filled.get_mut(block as usize) {
            *f = true;
        }
        let epoch = block + 1;
        for e in cfg.succs_of(block) {
            let s = e.block as usize;
            match self.seen.get_mut(s) {
                Some(mark) if *mark != epoch => *mark = epoch,
                _ => continue,
            }
            if let Some(p) = self.pending.get_mut(s) {
                *p = p.saturating_sub(1);
                if *p == 0 {
                    self.seal(b, cfg, e.block)?;
                }
            }
        }
        Ok(())
    }

    /// Whether every block was sealed, as it is once every block is filled.
    pub(crate) fn all_sealed(&self) -> bool {
        self.sealed.iter().all(|&s| s)
    }

    fn seal(&mut self, b: &mut IrBuilder, cfg: &Cfg, block: u32) -> Result<()> {
        if let Some(s) = self.sealed.get_mut(block as usize) {
            *s = true;
        }
        let list = self
            .incomplete
            .get_mut(block as usize)
            .map_or(List::EMPTY, |l| std::mem::replace(l, List::EMPTY));
        let mut p = list.head;
        while p != NONE {
            let (at, next) = self
                .phis
                .get(p as usize)
                .map_or((CodeUnit(0), NONE), |phi| (phi.at, phi.next_incomplete));
            self.run(b, cfg, Job::Complete(p), at)?;
            p = next;
        }
        Ok(())
    }

    /// Appends phi `p` to the incomplete list of `block`.
    fn push_incomplete(&mut self, block: u32, p: u32) {
        let Some(list) = self.incomplete.get_mut(block as usize) else {
            return;
        };
        let tail = list.tail;
        list.tail = p;
        if tail == NONE {
            list.head = p;
        } else if let Some(prev) = self.phis.get_mut(tail as usize) {
            prev.next_incomplete = p;
        }
    }

    fn phi_index(&self, v: ValueId) -> Option<u32> {
        match self.phi_of.get(v.index()) {
            Some(&p) if p != NONE => Some(p),
            _ => None,
        }
    }

    fn end_def(&self, block: u32, reg: u16) -> Option<Slot> {
        let &(start, len) = self.end_range.get(block as usize)?;
        let list = self
            .end_slots
            .get(start as usize..start as usize + len as usize)?;
        let i = list.binary_search_by_key(&reg, |e| e.0).ok()?;
        list.get(i).map(|e| e.1)
    }

    /// Records phi `user` as a user of phi `q`, once for the consecutive operands of one
    /// phi.
    fn add_user(&mut self, q: u32, user: u32) {
        let Some(tail) = self.phis.get(q as usize).map(|phi| phi.users.tail) else {
            return;
        };
        if tail != NONE && self.links.get(tail as usize).map(|l| l.0) == Some(user) {
            return;
        }
        let link = self.links.len() as u32;
        self.links.push((user, NONE));
        if let Some(prev) = self.links.get_mut(tail as usize) {
            prev.1 = link;
        }
        if let Some(phi) = self.phis.get_mut(q as usize) {
            if tail == NONE {
                phi.users.head = link;
            }
            phi.users.tail = link;
        }
    }

    /// Appends the users list `list` to the users of phi `q`.
    fn append_users(&mut self, q: u32, list: List) {
        if list.head == NONE {
            return;
        }
        let Some(tail) = self.phis.get(q as usize).map(|phi| phi.users.tail) else {
            return;
        };
        if let Some(prev) = self.links.get_mut(tail as usize) {
            prev.1 = list.head;
        }
        if let Some(phi) = self.phis.get_mut(q as usize) {
            if tail == NONE {
                phi.users.head = list.head;
            }
            phi.users.tail = list.tail;
        }
    }

    /// Empties every users list.
    fn clear_users(&mut self) {
        self.links.clear();
        for phi in &mut self.phis {
            phi.users = List::EMPTY;
        }
    }

    fn push_work(&mut self, p: u32) {
        if let Some(q) = self.queued.get_mut(p as usize) {
            if !*q {
                *q = true;
                self.work.push(p);
            }
        }
    }

    /// Runs `job` to completion: a read with every phi it needs, or the completion of an
    /// incomplete phi with every phi its operands need.
    fn run(&mut self, b: &mut IrBuilder, cfg: &Cfg, job: Job, at: CodeUnit) -> Result<Slot> {
        let base = self.frames.len();
        let mut task = None;
        let mut ret: Option<Slot> = None;
        match job {
            Job::Read(reg, from, half) => task = Some((reg, from, half)),
            Job::Complete(p) => self.frames.push(Frame {
                phi: p,
                next: 0,
                lo: None,
                args_base: self.args.len(),
            }),
        }
        loop {
            if let Some((reg, from, half)) = task.take() {
                match self.walk(b, cfg, reg, from, half, at)? {
                    Walked::Found(s) => ret = Some(s),
                    Walked::NewPhi(p) => self.frames.push(Frame {
                        phi: p,
                        next: 0,
                        lo: None,
                        args_base: self.args.len(),
                    }),
                }
            }
            // Feed the result to the innermost waiting phi until it needs another operand.
            loop {
                if self.frames.len() == base {
                    return ret.ok_or(Error::Internal {
                        what: "a read produced no value",
                    });
                }
                let Some(mut frame) = self.frames.last().copied() else {
                    return ret.ok_or(Error::Internal {
                        what: "a read produced no value",
                    });
                };
                let Some(phi) = self.phis.get(frame.phi as usize) else {
                    return Err(Error::Internal {
                        what: "unknown phi",
                    });
                };
                let (block, reg, wide, phi_at) = (phi.block, phi.reg, phi.wide, phi.at);
                let preds = cfg.preds_of(block);
                if let Some(s) = ret.take() {
                    if !wide {
                        // A one-register phi takes any half; a half makes it a conflict.
                        self.args.push(s);
                        frame.next += 1;
                    } else if let Some(lo) = frame.lo {
                        if s.half != Half::High || b.resolve(s.value) != b.resolve(lo) {
                            return Err(Error::WidthMismatch {
                                at: phi_at,
                                reg,
                                wide: true,
                            });
                        }
                        self.args.push(Slot {
                            value: lo,
                            half: Half::Low,
                        });
                        frame.lo = None;
                        frame.next += 1;
                    } else {
                        if s.half != Half::Low {
                            return Err(Error::WidthMismatch {
                                at: phi_at,
                                reg,
                                wide: true,
                            });
                        }
                        frame.lo = Some(s.value);
                        let e = preds
                            .get(frame.next as usize)
                            .copied()
                            .ok_or(Error::Internal {
                                what: "phi operand past the predecessors",
                            })?;
                        task = Some((reg + 1, from_edge(e), Half::High));
                        if let Some(top) = self.frames.last_mut() {
                            *top = frame;
                        }
                        break;
                    }
                }
                if let Some(&e) = preds.get(frame.next as usize) {
                    let half = if wide { Half::Low } else { Half::Single };
                    task = Some((reg, from_edge(e), half));
                    if let Some(top) = self.frames.last_mut() {
                        *top = frame;
                    }
                    break;
                }
                self.frames.pop();
                let value = self.complete(b, frame.phi, frame.args_base)?;
                let half = if wide { Half::Low } else { Half::Single };
                ret = Some(Slot { value, half });
            }
        }
    }

    /// Follows `reg` from `from` up through single-predecessor blocks to a definition, a
    /// cached entry state or a block that needs a phi, and caches the entry state of
    /// every block on the way.
    fn walk(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        reg: u16,
        from: From,
        want: Half,
        at: CodeUnit,
    ) -> Result<Walked> {
        self.chain.clear();
        let mut cur = from;
        let found = loop {
            self.spend(1, at)?;
            match cur {
                From::End(block) => {
                    if !self.filled.get(block as usize).copied().unwrap_or(false) {
                        return Err(Error::Internal {
                            what: "read from a block not filled yet",
                        });
                    }
                    if let Some(s) = self.end_def(block, reg) {
                        break s;
                    }
                    cur = From::Entry(block);
                }
                From::Entry(block) => {
                    if let Some(&s) = self.entry.get(&entry_key(block, reg)) {
                        break s;
                    }
                    if !self.sealed.get(block as usize).copied().unwrap_or(true) {
                        let p = self.new_phi(b, cfg, block, reg, want, at)?;
                        self.push_incomplete(block, p);
                        let value = self.phis.get(p as usize).map_or(ValueId(0), |x| x.value);
                        break Slot { value, half: want };
                    }
                    match cfg.preds_of(block) {
                        [] => {
                            return Err(Error::UndefinedRegister {
                                at,
                                reg,
                                copy: false,
                            });
                        }
                        [one] => {
                            self.chain.push(block);
                            cur = from_edge(*one);
                        }
                        _ => {
                            let p = self.new_phi(b, cfg, block, reg, want, at)?;
                            let value = self.phis.get(p as usize).map_or(ValueId(0), |x| x.value);
                            self.cache_chain(reg, Slot { value, half: want });
                            return Ok(Walked::NewPhi(p));
                        }
                    }
                }
            }
        };
        self.cache_chain(reg, found);
        Ok(Walked::Found(found))
    }

    fn cache_chain(&mut self, reg: u16, slot: Slot) {
        for &block in &self.chain {
            self.entry.insert(entry_key(block, reg), slot);
        }
        self.chain.clear();
    }

    /// Creates an operandless phi for `reg` (the pair `reg`, `reg + 1` for a low half) in
    /// `block` and makes it the block's entry state.
    fn new_phi(
        &mut self,
        b: &mut IrBuilder,
        cfg: &Cfg,
        block: u32,
        reg: u16,
        want: Half,
        at: CodeUnit,
    ) -> Result<u32> {
        if want == Half::High {
            // The low register's walk would have created the pair's phi here.
            return Err(Error::WidthMismatch {
                at,
                reg: reg.saturating_sub(1),
                wide: true,
            });
        }
        if want == Half::Low && self.entry.contains_key(&entry_key(block, reg + 1)) {
            return Err(Error::WidthMismatch {
                at,
                reg,
                wide: true,
            });
        }
        self.spend(1, at)?;
        let start = cfg.block(block).map_or(0, |blk| blk.start);
        let value = b.new_value(TypeHint::Unknown);
        let inst = b.push_inst(
            BlockId(block),
            Op::Phi {
                dst: value,
                args: Operands::EMPTY,
            },
            CodeUnit(start),
        );
        let p = u32::try_from(self.phis.len())
            .ok()
            .filter(|&p| p != NONE)
            .ok_or(Error::Malformed {
                at,
                what: "the method is too large to lift",
            })?;
        self.phis.push(Phi {
            inst,
            value,
            block,
            reg,
            wide: want == Half::Low,
            args: (0, 0),
            users: List::EMPTY,
            next_incomplete: NONE,
            live: true,
            complete: false,
            own: 0,
            at,
        });
        self.queued.push(false);
        if self.phi_of.len() <= value.index() {
            self.phi_of.resize(value.index() + 1, NONE);
        }
        if let Some(slot) = self.phi_of.get_mut(value.index()) {
            *slot = p;
        }
        self.entry
            .insert(entry_key(block, reg), Slot { value, half: want });
        if want == Half::Low {
            self.entry.insert(
                entry_key(block, reg + 1),
                Slot {
                    value,
                    half: Half::High,
                },
            );
        }
        Ok(p)
    }

    /// Gives phi `p` the operands collected from `args_base` on and removes it if it is
    /// trivial; returns the value it stands for.
    fn complete(&mut self, b: &mut IrBuilder, p: u32, args_base: usize) -> Result<ValueId> {
        let Some(&phi) = self.phis.get(p as usize) else {
            return Err(Error::Internal {
                what: "unknown phi",
            });
        };
        let start = self.phi_args.len();
        let mut own = 0u8;
        for k in args_base..self.args.len() {
            let Some(s) = self.args.get(k).copied() else {
                break;
            };
            self.phi_args.push(s.value);
            self.phi_halves.push(s.half);
            own |= match s.half {
                Half::Single => {
                    let a = b.resolve(s.value);
                    if self.phi_index(a).is_none() {
                        KIND_SINGLE
                    } else {
                        0
                    }
                }
                Half::Low => KIND_LOW,
                Half::High => KIND_HIGH,
            };
        }
        self.args.truncate(args_base);
        let len = self.phi_args.len() - start;
        if let Some(phi) = self.phis.get_mut(p as usize) {
            phi.args = (start as u32, len as u32);
            phi.complete = true;
            phi.own = if phi.wide { 0 } else { own };
        }
        b.set_phi_args(phi.inst, self.phi_args.get(start..).unwrap_or_default());
        for k in start..start + len {
            let Some(&a) = self.phi_args.get(k) else {
                continue;
            };
            let a = b.resolve(a);
            if let Some(q) = self.phi_index(a).filter(|&q| q != p) {
                self.add_user(q, p);
            }
        }
        self.remove_trivial(b, p)
    }

    /// Replaces phi `p` if all its operands but itself are one value, then every phi
    /// that used a replaced phi and became trivial with it. A width conflict is never
    /// trivial: its operands are one value only as far as their halves differ.
    fn remove_trivial(&mut self, b: &mut IrBuilder, p: u32) -> Result<ValueId> {
        self.work.clear();
        self.push_work(p);
        while let Some(q) = self.work.pop() {
            if let Some(flag) = self.queued.get_mut(q as usize) {
                *flag = false;
            }
            let Some(&phi) = self.phis.get(q as usize) else {
                continue;
            };
            if !phi.live || !phi.complete || phi.is_conflict() {
                continue;
            }
            let (start, len) = phi.args;
            let mut same = None;
            let mut trivial = true;
            let mut scanned = 0u64;
            for k in start as usize..start as usize + len as usize {
                scanned += 1;
                let Some(&a) = self.phi_args.get(k) else {
                    break;
                };
                let a = b.resolve(a);
                if a == phi.value || Some(a) == same {
                    continue;
                }
                if same.is_some() {
                    trivial = false;
                    break;
                }
                same = Some(a);
            }
            self.spend(scanned, phi.at)?;
            if !trivial {
                continue;
            }
            // A phi whose operands are all itself stands for a register nothing wrote.
            let same = same.ok_or(Error::UndefinedRegister {
                at: phi.at,
                reg: phi.reg,
                copy: false,
            })?;
            b.replace_phi(phi.inst, same);
            let users = self.phis.get_mut(q as usize).map_or(List::EMPTY, |x| {
                x.live = false;
                std::mem::replace(&mut x.users, List::EMPTY)
            });
            let mut link = users.head;
            let mut visited = 0u64;
            while let Some(&(u, next)) = self.links.get(link as usize) {
                visited += 1;
                if u != q {
                    self.push_work(u);
                }
                link = next;
            }
            self.spend(visited, phi.at)?;
            if let Some(s) = self.phi_index(same) {
                self.append_users(s, users);
            }
        }
        let value = self
            .phis
            .get(p as usize)
            .map_or(ValueId(0), |phi| phi.value);
        Ok(b.resolve(value))
    }

    /// Checks the end of construction and finishes the phis: every copy of a phi that
    /// holds only one half of wide values is an error, and so is every width conflict an
    /// instruction or terminator needs; the phis nothing uses are pruned and the others
    /// get their type hints, the join of their operands' hints.
    pub(crate) fn finish(
        &mut self,
        b: &mut IrBuilder,
        blocks: usize,
        symbols: &Symbols,
    ) -> Result<()> {
        // The scans below visit every instruction, terminator and phi operand a bounded
        // number of times.
        self.charge(
            (b.inst_count() as u64)
                .saturating_add(blocks as u64)
                .saturating_add(self.phi_args.len() as u64),
        )?;
        self.check_copies(b)?;
        let count = self.phis.len();
        let mut used = vec![false; count];
        let mut stack: Vec<(u32, CodeUnit)> = Vec::new();
        let mut values: Vec<ValueId> = Vec::new();
        for i in 0..b.inst_count() {
            let id = InstId(i as u32);
            if b.is_removed(id) {
                continue;
            }
            let Some(inst) = b.inst(id).copied() else {
                continue;
            };
            if inst.op.is_phi() {
                continue;
            }
            values.clear();
            values.extend(inst.op.fixed_uses().into_iter().flatten());
            if let Some(ops) = inst.op.list() {
                values.extend_from_slice(b.operands_of(ops));
            }
            for &v in &values {
                self.mark_used(b, v, inst.at, &mut used, &mut stack)?;
            }
        }
        for block in 0..blocks {
            let id = BlockId(block as u32);
            if let Some((term, term_at)) = b.term(id) {
                let at = term_at.unwrap_or(CodeUnit(0));
                for v in term.uses().into_iter().flatten() {
                    self.mark_used(b, v, at, &mut used, &mut stack)?;
                }
            }
        }
        while let Some((p, at)) = stack.pop() {
            values.clear();
            values.extend_from_slice(self.args_of(p));
            for &v in &values {
                self.mark_used(b, v, at, &mut used, &mut stack)?;
            }
        }
        for (p, phi) in self.phis.iter_mut().enumerate() {
            if phi.live && !used.get(p).copied().unwrap_or(false) {
                b.remove_inst(phi.inst);
                phi.live = false;
            }
        }

        // Hints: a fixpoint over the live phis, re-examining a phi's users when it changes.
        self.clear_users();
        let live: Vec<u32> = (0..count as u32)
            .filter(|&p| self.phis.get(p as usize).is_some_and(|x| x.live))
            .collect();
        for &p in &live {
            values.clear();
            values.extend_from_slice(self.args_of(p));
            for &v in &values {
                let v = b.resolve(v);
                if let Some(q) = self.phi_index(v).filter(|&q| q != p) {
                    if self.phis.get(q as usize).is_some_and(|x| x.live) {
                        self.add_user(q, p);
                    }
                }
            }
        }
        let mut hints = vec![TypeHint::Unknown; count];
        let mut queued = vec![false; count];
        let mut work = live.clone();
        for &p in &live {
            if let Some(q) = queued.get_mut(p as usize) {
                *q = true;
            }
        }
        while let Some(p) = work.pop() {
            if let Some(q) = queued.get_mut(p as usize) {
                *q = false;
            }
            let me = self
                .phis
                .get(p as usize)
                .map_or(ValueId(u32::MAX), |x| x.value);
            values.clear();
            values.extend_from_slice(self.args_of(p));
            let mut joined = TypeHint::Unknown;
            for &v in &values {
                let v = b.resolve(v);
                if v == me {
                    continue;
                }
                let hint = match self.phi_index(v) {
                    Some(q) => hints.get(q as usize).copied().unwrap_or(TypeHint::Unknown),
                    None => b.hint(v).unwrap_or(TypeHint::Unknown),
                };
                joined = join(joined, hint, symbols);
            }
            if hints.get(p as usize) != Some(&joined) {
                if let Some(slot) = hints.get_mut(p as usize) {
                    *slot = joined;
                }
                let mut link = self.phis.get(p as usize).map_or(NONE, |x| x.users.head);
                while let Some(&(u, next)) = self.links.get(link as usize) {
                    if let Some(q) = queued.get_mut(u as usize) {
                        if !*q {
                            *q = true;
                            work.push(u);
                        }
                    }
                    link = next;
                }
            }
        }
        for &p in &live {
            let Some(phi) = self.phis.get(p as usize) else {
                continue;
            };
            let hint = hints.get(p as usize).copied().unwrap_or(TypeHint::Unknown);
            if hint == TypeHint::Unknown {
                return Err(Error::UndefinedRegister {
                    at: phi.at,
                    reg: phi.reg,
                    copy: false,
                });
            }
            b.set_hint(phi.value, hint);
        }
        Ok(())
    }

    fn args_of(&self, p: u32) -> &[ValueId] {
        self.phis.get(p as usize).map_or(&[], |phi| {
            let (s, l) = phi.args;
            self.phi_args
                .get(s as usize..(s as usize + l as usize))
                .unwrap_or_default()
        })
    }

    /// Checks the copies [`read_copy`](Self::read_copy) recorded: a copy of a phi that
    /// holds the same half of wide values on every path into it (directly or through
    /// other one-register phis) copies half of a wide value, which ART rejects, while a
    /// phi that also holds a one-register value or the other half is a conflict that a
    /// copy may move.
    fn check_copies(&mut self, b: &mut IrBuilder) -> Result<()> {
        let mut pending = std::mem::take(&mut self.copies);
        pending.retain(|&(v, _, _)| {
            let v = b.resolve(v);
            self.phi_index(v)
                .and_then(|p| self.phis.get(p as usize))
                .is_some_and(|phi| !phi.wide && !phi.copy_is_settled())
        });
        if pending.is_empty() {
            return Ok(());
        }
        // What each one-register phi may hold: its own operands, then what flows in
        // from the one-register phis among them, propagated along the users lists.
        let count = self.phis.len();
        let mut kinds = vec![0u8; count];
        self.clear_users();
        for p in 0..count as u32 {
            let Some(&phi) = self.phis.get(p as usize) else {
                continue;
            };
            if !phi.live || phi.wide || !phi.complete {
                continue;
            }
            let (start, len) = phi.args;
            let mut kind = 0u8;
            for k in start as usize..start as usize + len as usize {
                let (Some(&a), Some(&half)) = (self.phi_args.get(k), self.phi_halves.get(k)) else {
                    break;
                };
                match half {
                    Half::Low => kind |= KIND_LOW,
                    Half::High => kind |= KIND_HIGH,
                    Half::Single => match self.phi_index(b.resolve(a)) {
                        None => kind |= KIND_SINGLE,
                        Some(q) if q != p => self.add_user(q, p),
                        Some(_) => {}
                    },
                }
            }
            if let Some(slot) = kinds.get_mut(p as usize) {
                *slot = kind;
            }
        }
        let mut queued = vec![false; count];
        let mut work: Vec<u32> = Vec::new();
        for (p, &k) in kinds.iter().enumerate() {
            if k != 0 {
                work.push(p as u32);
                if let Some(q) = queued.get_mut(p) {
                    *q = true;
                }
            }
        }
        while let Some(q) = work.pop() {
            if let Some(flag) = queued.get_mut(q as usize) {
                *flag = false;
            }
            let from = kinds.get(q as usize).copied().unwrap_or(0);
            let mut link = self.phis.get(q as usize).map_or(NONE, |x| x.users.head);
            while let Some(&(u, next)) = self.links.get(link as usize) {
                if let Some(k) = kinds.get_mut(u as usize) {
                    if *k | from != *k {
                        *k |= from;
                        if let Some(flag) = queued.get_mut(u as usize) {
                            if !*flag {
                                *flag = true;
                                work.push(u);
                            }
                        }
                    }
                }
                link = next;
            }
        }
        for &(v, at, reg) in &pending {
            let v = b.resolve(v);
            let kind = self
                .phi_index(v)
                .and_then(|p| kinds.get(p as usize))
                .copied()
                .unwrap_or(0);
            if kind == KIND_LOW || kind == KIND_HIGH {
                return Err(Error::WidthMismatch {
                    at,
                    reg,
                    wide: false,
                });
            }
        }
        Ok(())
    }

    /// Marks the phi defining `v`, if any, as used by something at `at` and queues it; a
    /// used width conflict is an error at `at`.
    fn mark_used(
        &self,
        b: &mut IrBuilder,
        v: ValueId,
        at: CodeUnit,
        used: &mut [bool],
        stack: &mut Vec<(u32, CodeUnit)>,
    ) -> Result<()> {
        let v = b.resolve(v);
        let Some(p) = self.phi_index(v) else {
            return Ok(());
        };
        let Some(phi) = self.phis.get(p as usize) else {
            return Ok(());
        };
        if let Some(u) = used.get_mut(p as usize) {
            if phi.live && !*u {
                if phi.is_conflict() {
                    return Err(Error::WidthMismatch {
                        at,
                        reg: phi.reg,
                        wide: false,
                    });
                }
                *u = true;
                stack.push((p, at));
            }
        }
        Ok(())
    }
}

/// The register class of a hint, for joining phi operands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Narrow,
    Wide,
    Reference,
    None,
}

fn class_of(h: TypeHint, symbols: &Symbols) -> Class {
    match h {
        TypeHint::Int32 => Class::Narrow,
        TypeHint::Wide => Class::Wide,
        TypeHint::Ref | TypeHint::Null => Class::Reference,
        TypeHint::Prim(p) => prim_class(p),
        TypeHint::Exact(t) => match symbols.type_kind(t) {
            Some(TypeKind::Primitive(p)) => prim_class(p),
            Some(TypeKind::Class | TypeKind::Array) => Class::Reference,
            None => Class::None,
        },
        TypeHint::Unknown => Class::None,
    }
}

fn prim_class(p: Prim) -> Class {
    match p {
        Prim::Long | Prim::Double => Class::Wide,
        Prim::Void => Class::None,
        _ => Class::Narrow,
    }
}

/// The least hint that covers both: equal hints stay, otherwise the register class
/// (`int32`, `wide` or `ref`), where a 32-bit value meeting a reference is a `null`.
pub(crate) fn join(a: TypeHint, b: TypeHint, symbols: &Symbols) -> TypeHint {
    if a == TypeHint::Unknown {
        return b;
    }
    if b == TypeHint::Unknown || a == b {
        return a;
    }
    match (class_of(a, symbols), class_of(b, symbols)) {
        (Class::Wide, Class::Wide) => TypeHint::Wide,
        (Class::Narrow, Class::Narrow) => TypeHint::Int32,
        (Class::Reference | Class::Narrow, Class::Reference)
        | (Class::Reference, Class::Narrow) => TypeHint::Ref,
        // Operands of different widths cannot meet in one phi; keep the first and let the
        // verifier report the method.
        _ => a,
    }
}
