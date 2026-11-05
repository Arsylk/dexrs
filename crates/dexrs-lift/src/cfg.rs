//! Reachable code, basic blocks and the edges between them (`docs/IR.md` §2).
//!
//! [`build`] walks the code item from its entry and from the handlers that reachable
//! throwing instructions can enter, splits the reachable instructions into blocks and
//! derives every edge in the order [`dexrs_ir::derive_succs`] gives them, so that the
//! predecessor lists here are exactly the ones the IR builder ends up with.
//!
//! Blocks are split at every branch target, after every branch, return and throw, at
//! every change of the try range that covers an instruction, at every handler entry and,
//! inside a try range, before every instruction that can throw. A `move-result*` belongs
//! with the instruction whose result it moves: it cannot throw, so the range covering
//! that instruction covers it too, and the two are never split apart.

use core::ops::Range;
use std::collections::HashSet;

use dexrs_format::Code;
use dexrs_insn::{
    CodeUnit, FillArrayData, Flags, Insn, Opcode, PackedSwitch, RefKind, SparseSwitch, decode,
};
use dexrs_ir::{EdgeKind, TryHandler, TryRange};
use dexrs_model::{DexMap, Symbols, TypeId};

use crate::error::{Error, Result};

/// The most handler entries the try ranges of one method may list in total. A hostile
/// file can point 65,535 try ranges at one list of 65,536 catches; real code lists a few
/// dozen.
pub(crate) const MAX_HANDLER_ENTRIES: usize = 1 << 20;

/// The most catch edges one method may have. Every throwing instruction inside a try
/// range gets one edge per handler of the range, so a hostile file could ask for billions.
pub(crate) const MAX_CATCH_EDGES: usize = 1 << 22;

/// The switch cases one method may have per code unit, all its switches together.
/// Payloads do not overlap, so the cases of distinct payloads stay below one per two code
/// units; only switches that share a payload, which ART allows and d8 never writes, can
/// ask for more, up to the square of the code size.
pub(crate) const SWITCH_CASES_PER_UNIT: u64 = 4;

/// One handler of a try range as control flow sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Handler {
    /// The caught type, `None` for the catch-all.
    pub ty: Option<TypeId>,
    /// The handler's first code unit.
    pub at: u32,
}

/// A try range with its effective handlers: each caught type once, for the first
/// handler of that type in priority order (a later one is never entered), and the
/// catch-all last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    /// The first covered code unit.
    pub start: u32,
    /// The first code unit after the range.
    pub end: u32,
    /// The handlers in the order an exception tries them.
    pub handlers: Vec<Handler>,
}

/// The index of the region covering `at`. The regions are sorted and do not overlap.
pub(crate) fn covering(regions: &[Region], at: u32) -> Option<usize> {
    let i = regions.partition_point(|r| r.start <= at).checked_sub(1)?;
    (at < regions.get(i)?.end).then_some(i)
}

/// Reads the try ranges of `code`: the IR's list (every handler, in the file's order)
/// and the regions control flow uses.
///
/// The ranges must be what ART's verifiers accept: each non-empty, inside the code and
/// starting at or after the end of the one before it, and every caught type a class.
pub(crate) fn read_tries(
    code: &Code<'_>,
    map: &DexMap,
    symbols: &Symbols,
    units: u32,
) -> Result<(Vec<TryRange>, Vec<Region>)> {
    let list = code.catch_handlers();
    let count = usize::from(code.tries_size());
    let mut ranges = Vec::with_capacity(count);
    let mut regions = Vec::with_capacity(count);
    let mut prev_end = 0u32;
    let mut entries = 0usize;
    let mut seen: HashSet<TypeId> = HashSet::new();
    for (index, t) in code.tries().enumerate() {
        let index = u16::try_from(index).unwrap_or(u16::MAX);
        let end = t.end().ok_or(Error::BadTry {
            index,
            start: t.start,
            end: None,
        })?;
        if t.insn_count == 0 || end.0 > units || t.start.0 < prev_end {
            return Err(Error::BadTry {
                index,
                start: t.start,
                end: Some(end),
            });
        }
        prev_end = end.0;
        let handler = list
            .handler(t.handler_off)
            .map_err(|source| Error::Format {
                at: Some(t.start),
                source,
            })?;
        entries = entries
            .saturating_add(handler.len() as usize)
            .saturating_add(usize::from(handler.catch_all().is_some()));
        if entries > MAX_HANDLER_ENTRIES {
            return Err(Error::Malformed {
                at: t.start,
                what: "the try ranges list more catch handlers than a method can hold",
            });
        }
        let mut all = Vec::with_capacity(handler.len() as usize + 1);
        let mut effective = Vec::with_capacity(handler.len() as usize + 1);
        seen.clear();
        for (ty_idx, addr) in handler.catches() {
            let ty = map.ty(ty_idx).ok_or(Error::BadReference {
                at: t.start,
                kind: RefKind::Type,
                index: ty_idx.0,
            })?;
            if !symbols.is_class(ty) {
                return Err(Error::Malformed {
                    at: t.start,
                    what: "a catch handler names a type that is not a class",
                });
            }
            all.push(TryHandler {
                ty: Some(ty),
                at: addr,
            });
            if seen.insert(ty) {
                effective.push(Handler {
                    ty: Some(ty),
                    at: addr.0,
                });
            }
        }
        if let Some(addr) = handler.catch_all() {
            all.push(TryHandler { ty: None, at: addr });
            effective.push(Handler {
                ty: None,
                at: addr.0,
            });
        }
        ranges.push(TryRange {
            start: t.start,
            end,
            handlers: all,
        });
        regions.push(Region {
            start: t.start.0,
            end: end.0,
            handlers: effective,
        });
    }
    Ok((ranges, regions))
}

/// What a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The entry the lifter adds when code unit 0 has predecessors: no instructions, and
    /// a fallthrough into the block at code unit 0.
    Entry,
    /// The handler entry the lifter adds when a handler's first instruction is also
    /// reached normally: phis and the `Exception`, then a fallthrough into the block
    /// holding that instruction.
    Handler,
    /// A run of instructions.
    Code,
}

/// One edge: the block at its other end and its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    /// The successor (in a successor list) or the predecessor (in a predecessor list).
    pub block: u32,
    /// The kind of the edge.
    pub kind: EdgeKind,
}

/// One basic block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    /// The first code unit the block covers; a synthetic block shares the start of the
    /// block it leads to.
    pub start: u32,
    /// What the block is.
    pub kind: Kind,
    /// The block's instructions, indices into [`Cfg::insns`]; empty for a synthetic
    /// block.
    pub insns: Range<u32>,
    /// The block's successors, indices into [`Cfg::succs`]: the terminator's, then one
    /// catch edge per handler.
    pub succs: Range<u32>,
    /// The handlers in priority order, indices into [`Cfg::catches`].
    pub catches: Range<u32>,
    /// The cases of a switch, indices into [`Cfg::cases`], in ascending key order.
    pub cases: Range<u32>,
    /// The predecessors in the IR's order, indices into [`Cfg::preds`].
    pub preds: Range<u32>,
    /// Whether catch edges enter the block, which makes it a handler block.
    pub is_handler: bool,
    /// Whether the block ends without a control instruction and continues in its only
    /// terminator successor.
    pub falls_through: bool,
}

/// The control-flow graph of the reachable code of one method.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cfg {
    /// The reachable instructions in code order.
    pub insns: Vec<Insn>,
    /// The blocks; the entry is block 0.
    pub blocks: Vec<Block>,
    /// Every block's successors, in [`dexrs_ir::derive_succs`] order.
    pub succs: Vec<Edge>,
    /// Every block's predecessors: by predecessor, then by position among its successors.
    pub preds: Vec<Edge>,
    /// Every block's handlers: the caught type and the block the edge enters.
    pub catches: Vec<(Option<TypeId>, u32)>,
    /// Every switch's cases: the key and the block it enters.
    pub cases: Vec<(i32, u32)>,
    /// The blocks in reverse postorder of a depth-first walk from the entry.
    pub rpo: Vec<u32>,
}

fn slice<'a, T>(items: &'a [T], r: &Range<u32>) -> &'a [T] {
    items
        .get(r.start as usize..r.end as usize)
        .unwrap_or_default()
}

impl Cfg {
    /// Block `b`.
    pub fn block(&self, b: u32) -> Option<&Block> {
        self.blocks.get(b as usize)
    }

    /// The instructions of block `b`.
    pub fn insns_of(&self, b: u32) -> &[Insn] {
        self.block(b)
            .map_or(&[], |blk| slice(&self.insns, &blk.insns))
    }

    /// The successors of block `b`.
    pub fn succs_of(&self, b: u32) -> &[Edge] {
        self.block(b)
            .map_or(&[], |blk| slice(&self.succs, &blk.succs))
    }

    /// The predecessors of block `b`, in the IR's order.
    pub fn preds_of(&self, b: u32) -> &[Edge] {
        self.block(b)
            .map_or(&[], |blk| slice(&self.preds, &blk.preds))
    }

    /// The handlers of block `b`, in priority order.
    pub fn catches_of(&self, b: u32) -> &[(Option<TypeId>, u32)] {
        self.block(b)
            .map_or(&[], |blk| slice(&self.catches, &blk.catches))
    }

    /// The switch cases of block `b`.
    pub fn cases_of(&self, b: u32) -> &[(i32, u32)] {
        self.block(b)
            .map_or(&[], |blk| slice(&self.cases, &blk.cases))
    }
}

/// Whether control can leave `insn` other than by continuing with the next instruction:
/// a branch, a switch, a return, a throw.
pub(crate) fn ends_block(insn: &Insn) -> bool {
    let f = insn.flags();
    f.intersects(Flags::BRANCH | Flags::SWITCH | Flags::RETURN) || !f.contains(Flags::CAN_CONTINUE)
}

/// Whether `op` is `move-result`, `move-result-wide` or `move-result-object`.
pub(crate) const fn is_move_result(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::MoveResult | Opcode::MoveResultWide | Opcode::MoveResultObject
    )
}

const START: u8 = 1;
const INNER: u8 = 2;
const DATA: u8 = 3;
/// The first code unit of a payload.
const PAYLOAD: u8 = 4;
const NONE: u32 = u32::MAX;

/// The reachable instructions and the switch cases found while walking them.
struct Walk<'c> {
    code: &'c [u8],
    units: u32,
    /// Per code unit: unknown, an instruction start, inside an instruction, the start of
    /// a payload, or the rest of a payload.
    mark: Vec<u8>,
    work: Vec<u32>,
    insns: Vec<Insn>,
    /// `(switch position, first case, case count)`.
    switches: Vec<(u32, u32, u32)>,
    /// `(key, target position)`.
    cases: Vec<(i32, u32)>,
}

impl Walk<'_> {
    /// Marks `target`, an edge of the instruction at `from`, as an instruction start to
    /// decode.
    fn enqueue(&mut self, from: u32, target: Option<CodeUnit>) -> Result<()> {
        let out = Error::TargetOutOfCode {
            at: CodeUnit(from),
            target,
        };
        let target = target.ok_or(out.clone())?;
        let slot = self.mark.get_mut(target.as_usize()).ok_or(out)?;
        match *slot {
            0 => {
                *slot = START;
                self.work.push(target.0);
                Ok(())
            }
            START => Ok(()),
            DATA | PAYLOAD => Err(Error::Malformed {
                at: CodeUnit(from),
                what: "control flow enters a payload",
            }),
            _ => Err(Error::TargetInsideInstruction {
                at: CodeUnit(from),
                target,
            }),
        }
    }

    /// Marks the extent of the payload at `at`, which the instruction at `from` uses, and
    /// returns whether it was not marked before.
    ///
    /// Instructions may share a payload, which is then marked once. Otherwise a payload
    /// may overlap neither an instruction nor another payload: ART's verifier requires
    /// every payload to start where its linear sweep of the code expects an instruction,
    /// which a payload starting inside another one does not. Each code unit is marked at
    /// most once.
    fn mark_payload(&mut self, from: u32, at: CodeUnit, units: u32) -> Result<bool> {
        let from = CodeUnit(from);
        match self.mark.get(at.as_usize()).copied() {
            Some(PAYLOAD) => return Ok(false),
            Some(DATA) => {
                return Err(Error::Malformed {
                    at: from,
                    what: "the payload starts inside another payload",
                });
            }
            Some(START | INNER) => {
                return Err(Error::TargetInsideInstruction {
                    at: from,
                    target: at,
                });
            }
            Some(_) => {}
            None => {
                return Err(Error::TargetOutOfCode {
                    at: from,
                    target: Some(at),
                });
            }
        }
        let end = at.0.saturating_add(units).min(self.units);
        for u in at.0..end {
            let Some(slot) = self.mark.get_mut(u as usize) else {
                break;
            };
            match *slot {
                0 => *slot = if u == at.0 { PAYLOAD } else { DATA },
                START | INNER => {
                    return Err(Error::TargetInsideInstruction {
                        at: from,
                        target: CodeUnit(u),
                    });
                }
                _ => {
                    return Err(Error::Malformed {
                        at: from,
                        what: "the payload overlaps another payload",
                    });
                }
            }
        }
        Ok(true)
    }

    /// Records the cases of the switch `insn` and queues their targets.
    fn switch(&mut self, insn: &Insn) -> Result<()> {
        let at = insn.at();
        let payload = insn.payload_target();
        let pt = match payload {
            Some(pt) if pt.0 < self.units => pt,
            _ => {
                return Err(Error::TargetOutOfCode {
                    at,
                    target: payload,
                });
            }
        };
        let payload_err = |source| Error::Payload { at, source };
        let first = self.cases.len();
        if insn.opcode() == Opcode::PackedSwitch {
            let p = PackedSwitch::parse(self.code, pt).map_err(payload_err)?;
            if let Some(last) = p.len().checked_sub(1) {
                let last = i32::try_from(last).unwrap_or(i32::MAX);
                if p.first_key().checked_add(last).is_none() {
                    return Err(Error::Malformed {
                        at,
                        what: "the keys of the packed-switch overflow",
                    });
                }
            }
            self.mark_payload(at.0, pt, p.units())?;
            self.charge_cases(at, p.len())?;
            for (key, rel) in p.entries() {
                self.cases.push((key, rel_target(at, rel)?));
            }
        } else {
            let p = SparseSwitch::parse(self.code, pt).map_err(payload_err)?;
            if !p.keys_are_sorted() {
                return Err(Error::Malformed {
                    at,
                    what: "the keys of the sparse-switch are not strictly ascending",
                });
            }
            self.mark_payload(at.0, pt, p.units())?;
            self.charge_cases(at, p.len())?;
            for (key, rel) in p.entries() {
                self.cases.push((key, rel_target(at, rel)?));
            }
        }
        let count = self.cases.len() - first;
        self.switches
            .push((at.0, first as u32, u32::try_from(count).unwrap_or(u32::MAX)));
        for i in first..self.cases.len() {
            let target = self.cases.get(i).map(|&(_, t)| CodeUnit(t));
            self.enqueue(at.0, target)?;
        }
        Ok(())
    }

    /// Checks that `count` more cases, those of the switch at `at`, keep the method within
    /// [`SWITCH_CASES_PER_UNIT`]. Every case costs an edge, and a predecessor and a phi
    /// operand per live register at its target, for each switch that uses the payload.
    fn charge_cases(&self, at: CodeUnit, count: usize) -> Result<()> {
        let total = (self.cases.len() as u64).saturating_add(count as u64);
        if total > u64::from(self.units).saturating_mul(SWITCH_CASES_PER_UNIT) {
            return Err(Error::Malformed {
                at,
                what: "the switches that share payloads have more cases than the method can hold",
            });
        }
        Ok(())
    }

    /// Checks the payload of the `fill-array-data` instruction `insn` and marks it.
    fn array_data(&mut self, insn: &Insn) -> Result<()> {
        let at = insn.at();
        let payload = insn.payload_target();
        let pt = match payload {
            Some(pt) if pt.0 < self.units => pt,
            _ => {
                return Err(Error::TargetOutOfCode {
                    at,
                    target: payload,
                });
            }
        };
        let p =
            FillArrayData::parse(self.code, pt).map_err(|source| Error::Payload { at, source })?;
        self.mark_payload(at.0, pt, p.units()).map(|_| ())
    }
}

/// The absolute position of a target `rel` code units from the instruction at `at`.
fn rel_target(at: CodeUnit, rel: i32) -> Result<u32> {
    at.offset_by(rel)
        .map(|t| t.0)
        .ok_or(Error::TargetOutOfCode { at, target: None })
}

/// Walks the code from its entry, decoding every reachable instruction.
fn walk<'c>(code: &'c [u8], units: u32, regions: &[Region]) -> Result<Walk<'c>> {
    let mut w = Walk {
        code,
        units,
        mark: vec![0; units as usize],
        work: Vec::new(),
        insns: Vec::new(),
        switches: Vec::new(),
        cases: Vec::new(),
    };
    if let Some(first) = w.mark.first_mut() {
        *first = START;
        w.work.push(0);
    }
    let mut catch_edges = 0usize;
    while let Some(at) = w.work.pop() {
        let pos = CodeUnit(at);
        let insn = decode(code, pos).map_err(|source| Error::Decode { at: pos, source })?;
        let op = insn.opcode();
        if insn.is_payload() {
            return Err(Error::Malformed {
                at: pos,
                what: "execution reaches a payload",
            });
        }
        if op.is_unused() {
            return Err(Error::Malformed {
                at: pos,
                what: "the opcode is not defined",
            });
        }
        let end = insn.next().ok_or(Error::FallsOffEnd { at: pos })?;
        for u in at.saturating_add(1)..end.0 {
            match w.mark.get_mut(u as usize) {
                Some(slot) if matches!(*slot, START | DATA | PAYLOAD) => {
                    return Err(Error::TargetInsideInstruction {
                        at: pos,
                        target: CodeUnit(u),
                    });
                }
                Some(slot) => *slot = INNER,
                None => return Err(Error::FallsOffEnd { at: pos }),
            }
        }
        w.insns.push(insn);
        let flags = insn.flags();
        if flags.contains(Flags::BRANCH) {
            w.enqueue(at, insn.branch_target())?;
        }
        if flags.contains(Flags::SWITCH) {
            w.switch(&insn)?;
        }
        if op == Opcode::FillArrayData {
            w.array_data(&insn)?;
        }
        if flags.contains(Flags::CAN_CONTINUE) {
            if end.0 >= units {
                return Err(Error::FallsOffEnd { at: pos });
            }
            w.enqueue(at, Some(end))?;
        }
        if flags.contains(Flags::CAN_THROW) {
            if let Some(r) = covering(regions, at).and_then(|r| regions.get(r)) {
                catch_edges = catch_edges.saturating_add(r.handlers.len());
                if catch_edges > MAX_CATCH_EDGES {
                    return Err(Error::Malformed {
                        at: pos,
                        what: "the method has more catch edges than can be lifted",
                    });
                }
                for h in &r.handlers {
                    w.enqueue(at, Some(CodeUnit(h.at)))?;
                }
            }
        }
    }
    w.insns.sort_unstable_by_key(|i| i.at());
    w.switches.sort_unstable_by_key(|s| s.0);
    Ok(w)
}

/// The index of the reachable instruction at `at`.
fn index_of(insns: &[Insn], at: u32) -> Result<usize> {
    insns
        .binary_search_by_key(&at, |i| i.at().0)
        .map_err(|_| Error::Internal {
            what: "a target was not decoded",
        })
}

/// Whether `insns[i]` continues into `insns[j]`.
fn falls_into(insns: &[Insn], i: usize, j: usize) -> bool {
    match (insns.get(i), insns.get(j)) {
        (Some(a), Some(b)) => a.flags().contains(Flags::CAN_CONTINUE) && a.next() == Some(b.at()),
        _ => false,
    }
}

/// Builds the control-flow graph of the reachable code.
pub(crate) fn build(code: &[u8], units: u32, regions: &[Region]) -> Result<Cfg> {
    let walked = walk(code, units, regions)?;
    let insns = walked.insns;
    let count = insns.len();

    // The region covering each instruction; a move-result* shares its instruction's.
    let mut cover: Vec<u32> = Vec::with_capacity(count);
    for (i, insn) in insns.iter().enumerate() {
        let inherited = if is_move_result(insn.opcode()) && i > 0 && falls_into(&insns, i - 1, i) {
            cover.last().copied()
        } else {
            None
        };
        let c =
            inherited.unwrap_or_else(|| covering(regions, insn.at().0).map_or(NONE, |r| r as u32));
        cover.push(c);
    }

    // Leaders, handler entries and normal entries.
    let mut leader = vec![false; count];
    let mut handler = vec![false; count];
    let mut normal_in = vec![false; count];
    if let Some(l) = leader.first_mut() {
        *l = true;
    }
    let mut cases_at = walked.switches.iter();
    for i in 0..count {
        let Some(insn) = insns.get(i) else { break };
        let at = insn.at().0;
        let flags = insn.flags();
        if flags.contains(Flags::BRANCH) {
            let t = insn.branch_target().map_or(NONE, |t| t.0);
            let t = index_of(&insns, t)?;
            set(&mut leader, t);
            set(&mut normal_in, t);
        }
        if flags.contains(Flags::SWITCH) {
            let &(_, first, count) = cases_at.find(|s| s.0 == at).ok_or(Error::Internal {
                what: "switch cases missing",
            })?;
            for k in first..first.saturating_add(count) {
                let t = walked.cases.get(k as usize).map_or(NONE, |c| c.1);
                let t = index_of(&insns, t)?;
                set(&mut leader, t);
                set(&mut normal_in, t);
            }
        }
        let next = (i + 1 < count).then_some(i + 1);
        if flags.contains(Flags::CAN_CONTINUE) {
            // The walk queued the next instruction, so it is reachable and adjacent.
            let n = next.ok_or(Error::FallsOffEnd { at: insn.at() })?;
            set(&mut normal_in, n);
            if ends_block(insn) || cover.get(i) != cover.get(n) {
                set(&mut leader, n);
            }
        } else if let Some(n) = next {
            set(&mut leader, n);
        }
        if flags.contains(Flags::CAN_THROW) {
            if let Some(r) = cover.get(i).and_then(|&c| regions.get(c as usize)) {
                set(&mut leader, i);
                for h in &r.handlers {
                    let t = index_of(&insns, h.at)?;
                    set(&mut leader, t);
                    set(&mut handler, t);
                }
            }
        }
    }

    // move-result* only right after its instruction; move-exception only through a
    // catch edge.
    for (i, insn) in insns.iter().enumerate() {
        let op = insn.opcode();
        if is_move_result(op) {
            let follows = i > 0
                && !get(&leader, i)
                && insns
                    .get(i - 1)
                    .is_some_and(|p| p.flags().contains(Flags::SETS_RESULT))
                && falls_into(&insns, i - 1, i);
            if !follows {
                return Err(Error::Malformed {
                    at: insn.at(),
                    what: "move-result* does not directly follow an invoke or filled-new-array",
                });
            }
        } else if op == Opcode::MoveException && (i == 0 || !get(&handler, i) || get(&normal_in, i))
        {
            return Err(Error::Malformed {
                at: insn.at(),
                what: "move-exception is reachable other than by a thrown exception",
            });
        }
    }

    // Blocks in code order; a synthetic block comes right before the block it leads to.
    let needs_entry = get(&normal_in, 0) || get(&handler, 0);
    let mut blocks: Vec<Block> = Vec::with_capacity(count.saturating_add(1));
    let mut code_block = vec![NONE; count];
    let mut catch_block = vec![NONE; count];
    let mut synthetic_of: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < count {
        if !get(&leader, i) {
            return Err(Error::Internal {
                what: "a block does not start at a leader",
            });
        }
        let start = insns.get(i).map_or(0, |x| x.at().0);
        if i == 0 && needs_entry {
            blocks.push(synthetic(start, Kind::Entry));
            synthetic_of.push(0);
        }
        let is_handler = get(&handler, i);
        if is_handler && (i == 0 || get(&normal_in, i)) {
            if let Some(slot) = catch_block.get_mut(i) {
                *slot = id(blocks.len())?;
            }
            blocks.push(synthetic(start, Kind::Handler));
            synthetic_of.push(i as u32);
        }
        let b = id(blocks.len())?;
        if let Some(slot) = code_block.get_mut(i) {
            *slot = b;
        }
        if is_handler && catch_block.get(i) == Some(&NONE) {
            if let Some(slot) = catch_block.get_mut(i) {
                *slot = b;
            }
        }
        let mut j = i;
        while j + 1 < count && !insns.get(j).is_some_and(ends_block) && !get(&leader, j + 1) {
            j += 1;
        }
        blocks.push(Block {
            start,
            kind: Kind::Code,
            insns: i as u32..(j + 1) as u32,
            succs: 0..0,
            catches: 0..0,
            cases: 0..0,
            preds: 0..0,
            is_handler: false,
            falls_through: false,
        });
        synthetic_of.push(i as u32);
        i = j + 1;
    }

    // Successors, handlers and cases.
    let mut succs: Vec<Edge> = Vec::with_capacity(blocks.len() * 2);
    let mut catches: Vec<(Option<TypeId>, u32)> = Vec::new();
    let mut cases: Vec<(i32, u32)> = Vec::new();
    let mut cases_at = walked.switches.iter();
    for (b, blk) in blocks.iter_mut().enumerate() {
        let first_succ = id(succs.len())?;
        let anchor = synthetic_of.get(b).copied().unwrap_or(0) as usize;
        match blk.kind {
            Kind::Entry | Kind::Handler => {
                succs.push(Edge {
                    block: code_block.get(anchor).copied().unwrap_or(NONE),
                    kind: EdgeKind::Fallthrough,
                });
                blk.falls_through = true;
            }
            Kind::Code => {
                let first = blk.insns.start as usize;
                let last_i = blk.insns.end as usize - 1;
                let last = insns.get(last_i).copied().ok_or(Error::EmptyCode)?;
                let op = last.opcode();
                let flags = last.flags();
                let target_of = |at: u32| -> Result<u32> {
                    Ok(code_block
                        .get(index_of(&insns, at)?)
                        .copied()
                        .unwrap_or(NONE))
                };
                let next_block = || code_block.get(last_i + 1).copied().unwrap_or(NONE);
                if flags.contains(Flags::BRANCH) {
                    let t = target_of(last.branch_target().map_or(NONE, |t| t.0))?;
                    if flags.contains(Flags::CAN_CONTINUE) {
                        succs.push(Edge {
                            block: t,
                            kind: EdgeKind::IfTrue,
                        });
                        succs.push(Edge {
                            block: next_block(),
                            kind: EdgeKind::IfFalse,
                        });
                    } else {
                        succs.push(Edge {
                            block: t,
                            kind: EdgeKind::Jump,
                        });
                    }
                } else if flags.contains(Flags::SWITCH) {
                    let at = last.at().0;
                    let &(_, c0, count) = cases_at.find(|s| s.0 == at).ok_or(Error::Internal {
                        what: "switch cases missing",
                    })?;
                    let case_start = id(cases.len())?;
                    for k in c0..c0.saturating_add(count) {
                        let (key, t) = walked.cases.get(k as usize).copied().unwrap_or((0, NONE));
                        let t = target_of(t)?;
                        cases.push((key, t));
                        succs.push(Edge {
                            block: t,
                            kind: EdgeKind::Switch(key),
                        });
                    }
                    blk.cases = case_start..id(cases.len())?;
                    succs.push(Edge {
                        block: next_block(),
                        kind: EdgeKind::SwitchDefault,
                    });
                } else if !flags.intersects(Flags::RETURN) && flags.contains(Flags::CAN_CONTINUE) {
                    succs.push(Edge {
                        block: next_block(),
                        kind: EdgeKind::Fallthrough,
                    });
                    blk.falls_through = true;
                } else {
                    debug_assert!(op == Opcode::Throw || flags.contains(Flags::RETURN));
                }
                let head = insns.get(first).copied().ok_or(Error::EmptyCode)?;
                if head.flags().contains(Flags::CAN_THROW) {
                    let region = cover.get(first).and_then(|&c| regions.get(c as usize));
                    let catch_start = id(catches.len())?;
                    for h in region.map_or(&[][..], |r| r.handlers.as_slice()) {
                        let t = catch_block
                            .get(index_of(&insns, h.at)?)
                            .copied()
                            .unwrap_or(NONE);
                        catches.push((h.ty, t));
                        succs.push(Edge {
                            block: t,
                            kind: EdgeKind::Catch(h.ty),
                        });
                    }
                    blk.catches = catch_start..id(catches.len())?;
                }
            }
        }
        blk.succs = first_succ..id(succs.len())?;
    }
    if succs.iter().any(|e| e.block as usize >= blocks.len()) {
        return Err(Error::Internal {
            what: "an edge names no block",
        });
    }

    // Predecessors: the transpose, by predecessor and position among its successors.
    let n = blocks.len();
    let mut counts = vec![0u32; n + 1];
    for e in &succs {
        if let Some(c) = counts.get_mut(e.block as usize + 1) {
            *c += 1;
        }
    }
    for k in 1..=n {
        let prev = counts.get(k - 1).copied().unwrap_or(0);
        if let Some(c) = counts.get_mut(k) {
            *c += prev;
        }
    }
    let mut fill = counts.clone();
    let mut preds = vec![
        Edge {
            block: 0,
            kind: EdgeKind::Fallthrough
        };
        succs.len()
    ];
    for (b, blk) in blocks.iter().enumerate() {
        for e in slice(&succs, &blk.succs) {
            if let Some(pos) = fill.get_mut(e.block as usize) {
                if let Some(slot) = preds.get_mut(*pos as usize) {
                    *slot = Edge {
                        block: b as u32,
                        kind: e.kind,
                    };
                }
                *pos += 1;
            }
        }
    }
    for (b, blk) in blocks.iter_mut().enumerate() {
        let start = counts.get(b).copied().unwrap_or(0);
        let end = counts.get(b + 1).copied().unwrap_or(start);
        blk.preds = start..end;
        blk.is_handler = slice(&preds, &blk.preds).iter().any(|p| p.kind.is_catch());
    }

    let rpo = reverse_postorder(&blocks, &succs);
    if rpo.len() != blocks.len() {
        return Err(Error::Internal {
            what: "a block is unreachable",
        });
    }
    Ok(Cfg {
        insns,
        blocks,
        succs,
        preds,
        catches,
        cases,
        rpo,
    })
}

fn synthetic(start: u32, kind: Kind) -> Block {
    Block {
        start,
        kind,
        insns: 0..0,
        succs: 0..0,
        catches: 0..0,
        cases: 0..0,
        preds: 0..0,
        is_handler: false,
        falls_through: true,
    }
}

fn id(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_| Error::Malformed {
        at: CodeUnit(0),
        what: "the method has too many blocks or edges",
    })
}

fn set(flags: &mut [bool], i: usize) {
    if let Some(f) = flags.get_mut(i) {
        *f = true;
    }
}

fn get(flags: &[bool], i: usize) -> bool {
    flags.get(i).copied().unwrap_or(false)
}

/// The blocks reachable from block 0 in reverse postorder of a depth-first walk that
/// takes successors in order.
fn reverse_postorder(blocks: &[Block], succs: &[Edge]) -> Vec<u32> {
    let mut visited = vec![false; blocks.len()];
    let mut post = Vec::with_capacity(blocks.len());
    let mut stack: Vec<(u32, u32)> = Vec::new();
    if let Some(v) = visited.first_mut() {
        *v = true;
        stack.push((0, 0));
    }
    while let Some(top) = stack.last_mut() {
        let (b, k) = *top;
        let out = blocks
            .get(b as usize)
            .map_or(&[][..], |blk| slice(succs, &blk.succs));
        if let Some(e) = out.get(k as usize) {
            top.1 += 1;
            if let Some(v) = visited.get_mut(e.block as usize) {
                if !*v {
                    *v = true;
                    stack.push((e.block, 0));
                }
            }
        } else {
            post.push(b);
            stack.pop();
        }
    }
    post.reverse();
    post
}

#[cfg(test)]
mod tests {
    use dexrs_insn::Opcode as O;

    use super::*;
    use crate::testdex::Asm;

    /// Walks `invokes` throwing instructions in one try range whose handler catches
    /// `types` distinct classes.
    fn walk_invokes(invokes: usize, types: u32) -> Result<()> {
        let mut a = Asm::new();
        for _ in 0..invokes {
            a.i35c(O::InvokeStatic, &[], 0);
        }
        a.label("h").i10x(O::ReturnVoid);
        let h = a.at("h");
        let code: Vec<u8> = a.finish().iter().flat_map(|u| u.to_le_bytes()).collect();
        let regions = [Region {
            start: 0,
            end: h,
            handlers: (0..types)
                .map(|t| Handler {
                    ty: Some(TypeId(t)),
                    at: h,
                })
                .collect(),
        }];
        walk(&code, h + 1, &regions).map(|_| ())
    }

    #[test]
    fn catch_edges_stop_at_two_to_the_twenty_two() {
        // 1,024 instructions with 4,096 handlers each make exactly MAX_CATCH_EDGES.
        assert_eq!(MAX_CATCH_EDGES, 1024 * 4096);
        assert_eq!(walk_invokes(1024, 4096), Ok(()));
        assert_eq!(
            walk_invokes(1025, 4096),
            Err(Error::Malformed {
                at: CodeUnit(3 * 1024),
                what: "the method has more catch edges than can be lifted",
            })
        );
    }
}
