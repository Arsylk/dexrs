//! `finally` recovery (`docs/STRUCTURE.md` §2 step 1): matching a catch-all handler's
//! body against its duplicates on the normal exits of the `try`.
//!
//! javac compiles `try { B } finally { F }` into `B` followed by a copy of `F` on every
//! normal exit, and a catch-all handler `e = exception; F; throw e`. A copy is found by
//! walking the handler's code and the candidate copy in lockstep: the same operations
//! with the same member ids, types and constants, operands that map value for value (an
//! operand defined outside both sides must be the same value, the same constant, or share
//! its variable), the same terminators with successors paired, and the same catch lists
//! (handlers inside `F` paired, the others identical). Debug line numbers, when the
//! method has local variable information, must agree (provenance). The handler side ends
//! at `throw e`; the copy side continues there with the code after the `try` statement.
//! Nothing defined in the copy may be read after it, and nothing the handler's code
//! assigns may share a variable with a value still to be read where the copy ran: the
//! printed `finally` runs the handler's code on the normal path too. Anything else is no
//! match, and the catch-all stays a catch clause.
//!
//! The work of one match is linear in the code of the handler and the copy: the readers
//! of every value are indexed once per method ([`Users`]), and the maps the walk keeps
//! are ordered, so the fuel a failed match spends is the same on every run.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{Block, BlockId, InstId, MethodIr, Op, Operands, Terminator, ValueId};

use crate::cx::{Cx, IrEdge};
use crate::error::Result;

/// The most block pairs one match walks.
const MAX_PAIRS: usize = 4096;

/// The handler's side of a `finally`: its code and where it rethrows.
#[derive(Clone, Debug, Default)]
pub(crate) struct HandlerSide {
    /// The blocks of `F`, the handler first, inner handlers included.
    pub blocks: BTreeSet<BlockId>,
    /// Blocks that hold nothing but `throw e`.
    pub rethrow_blocks: BTreeSet<BlockId>,
    /// Blocks of `F` that end in `throw e`.
    pub throw_ends: BTreeSet<BlockId>,
}

/// One copy of `F`.
#[derive(Clone, Debug)]
pub(crate) struct CopyMatch {
    /// The copy's blocks that hold nothing else: absorbed whole.
    pub blocks: BTreeSet<BlockId>,
    /// Every instruction of the copy.
    pub insts: Vec<InstId>,
    /// The edges the copy leaves by, all into one block; empty when it ends inside a
    /// block.
    pub exits: Vec<IrEdge>,
    /// The block the copy ends inside, when it does: its later instructions and its
    /// terminator are the code after the `try` statement.
    pub end_in: Option<BlockId>,
}

/// The index of the first instruction of `b` after its phis and `Exception`.
pub(crate) fn code_start(ir: &MethodIr, b: BlockId) -> usize {
    ir.block(b).map_or(0, |blk| {
        blk.insts
            .iter()
            .position(|&i| {
                ir.inst(i)
                    .is_some_and(|x| !x.op.is_phi() && !x.op.is_exception())
            })
            .unwrap_or(blk.insts.len())
    })
}

/// One read of a value.
#[derive(Clone, Copy, Debug)]
enum UseAt {
    /// An instruction other than a phi.
    Inst(InstId),
    /// A phi of `block`, through its argument for predecessor `slot`.
    Phi { block: BlockId, slot: u32 },
    /// The terminator of a block.
    Term(BlockId),
}

/// The readers of every value of a method, in one flat list indexed by value.
#[derive(Debug)]
pub(crate) struct Users {
    /// Per value, where its readers start in `at` (one more entry than values).
    start: Vec<u32>,
    at: Vec<UseAt>,
}

impl Users {
    /// Indexes the readers of every value of `ir`, returning the index and the work done.
    fn build(ir: &MethodIr) -> (Self, u64) {
        let mut count = vec![0u32; ir.values.len() + 1];
        let each = |f: &mut dyn FnMut(ValueId, UseAt)| {
            for b in ir.block_ids() {
                let Some(blk) = ir.block(b) else { continue };
                for &i in &blk.insts {
                    let Some(inst) = ir.inst(i) else { continue };
                    if let Op::Phi { args, .. } = inst.op {
                        for (k, &a) in ir.operands_of(args).iter().enumerate() {
                            f(
                                a,
                                UseAt::Phi {
                                    block: b,
                                    slot: k as u32,
                                },
                            );
                        }
                    } else {
                        for u in ir.uses_of(inst) {
                            f(u, UseAt::Inst(i));
                        }
                    }
                }
                for u in blk.term.uses().into_iter().flatten() {
                    f(u, UseAt::Term(b));
                }
            }
        };
        each(&mut |v, _| {
            if let Some(c) = count.get_mut(v.index() + 1) {
                *c += 1;
            }
        });
        let mut start = count;
        for k in 1..start.len() {
            let prev = start.get(k - 1).copied().unwrap_or(0);
            if let Some(x) = start.get_mut(k) {
                *x += prev;
            }
        }
        let total = start.last().copied().unwrap_or(0) as usize;
        let mut at = vec![UseAt::Term(ir.entry); total];
        let mut next = start.clone();
        each(&mut |v, u| {
            if let Some(k) = next.get_mut(v.index()) {
                if let Some(slot) = at.get_mut(*k as usize) {
                    *slot = u;
                }
                *k += 1;
            }
        });
        let work = ir.insts.len() as u64 + ir.blocks.len() as u64 + total as u64;
        (Self { start, at }, work)
    }

    /// The readers of `v`.
    fn of(&self, v: ValueId) -> &[UseAt] {
        let (Some(&a), Some(&b)) = (self.start.get(v.index()), self.start.get(v.index() + 1))
        else {
            return &[];
        };
        self.at.get(a as usize..b as usize).unwrap_or(&[])
    }
}

/// An operation with its values left out, for comparing two instructions' shapes.
fn erase(op: &Op) -> Op {
    let z = ValueId(0);
    match *op {
        Op::Const { value, .. } => Op::Const { dst: z, value },
        Op::Phi { .. } => Op::Phi {
            dst: z,
            args: Operands::EMPTY,
        },
        Op::Exception { .. } => Op::Exception { dst: z },
        Op::Unary { op, .. } => Op::Unary { dst: z, op, src: z },
        Op::Binary { op, kind, .. } => Op::Binary {
            dst: z,
            op,
            kind,
            lhs: z,
            rhs: z,
        },
        Op::Compare { op, .. } => Op::Compare {
            dst: z,
            op,
            lhs: z,
            rhs: z,
        },
        Op::InstanceOf { ty, .. } => Op::InstanceOf { dst: z, obj: z, ty },
        Op::CheckCast { ty, .. } => Op::CheckCast { dst: z, obj: z, ty },
        Op::ArrayLength { .. } => Op::ArrayLength { dst: z, array: z },
        Op::NewInstance { ty, .. } => Op::NewInstance { dst: z, ty },
        Op::NewArray { ty, .. } => Op::NewArray { dst: z, ty, len: z },
        Op::FilledNewArray { dst, ty, .. } => Op::FilledNewArray {
            dst: dst.map(|_| z),
            ty,
            elems: Operands::EMPTY,
        },
        Op::FillArrayData { .. } => Op::FillArrayData {
            array: z,
            data: dexrs_ir::ArrayDataId(0),
        },
        Op::ArrayGet { kind, .. } => Op::ArrayGet {
            dst: z,
            kind,
            array: z,
            index: z,
        },
        Op::ArrayPut { kind, .. } => Op::ArrayPut {
            kind,
            array: z,
            index: z,
            value: z,
        },
        Op::InstanceGet { kind, field, .. } => Op::InstanceGet {
            dst: z,
            kind,
            obj: z,
            field,
        },
        Op::InstancePut { kind, field, .. } => Op::InstancePut {
            kind,
            obj: z,
            field,
            value: z,
        },
        Op::StaticGet { kind, field, .. } => Op::StaticGet {
            dst: z,
            kind,
            field,
        },
        Op::StaticPut { kind, field, .. } => Op::StaticPut {
            kind,
            field,
            value: z,
        },
        Op::Invoke {
            dst, kind, target, ..
        } => Op::Invoke {
            dst: dst.map(|_| z),
            kind,
            target,
            args: Operands::EMPTY,
        },
        Op::MonitorEnter { .. } => Op::MonitorEnter { obj: z },
        Op::MonitorExit { .. } => Op::MonitorExit { obj: z },
    }
}

/// The lockstep walk over the handler's code and one candidate copy.
struct Walk<'c, 'a, 'p> {
    cx: &'c mut Cx<'a, 'p>,
    h: BlockId,
    e: ValueId,
    lines: bool,
    /// Handler-side value -> copy-side value, for values defined in `F`.
    vals: BTreeMap<ValueId, ValueId>,
    /// The copy-side values of `vals`: an operand they define matches only its pair.
    copy_defs: BTreeSet<ValueId>,
    /// Handler-side block -> copy-side block.
    blocks: BTreeMap<BlockId, BlockId>,
    side: HandlerSide,
    copy: CopyMatch,
    exit_target: Option<BlockId>,
}

impl Walk<'_, '_, '_> {
    fn line(&self, at: dexrs_model::CodeUnit) -> Option<u32> {
        let lines = &self.cx.ir.meta.lines;
        let k = lines.partition_point(|l| l.at <= at);
        lines.get(k.checked_sub(1)?).map(|l| l.line)
    }

    /// Whether handler-side operand `a` and copy-side operand `b` are the same value.
    fn operand(&self, a: ValueId, b: ValueId) -> bool {
        if a == self.e {
            return false;
        }
        if let Some(&m) = self.vals.get(&a) {
            return m == b;
        }
        // A value the copy defined is read only where its pair is: printed, the handler's
        // read of another value would not see it.
        if self.copy_defs.contains(&b) {
            return false;
        }
        if a == b || self.cx.vars.same(a, b) {
            return true;
        }
        // Two equal constants defined outside both sides print the same literal.
        let ir = self.cx.ir;
        let konst = |v: ValueId| match ir
            .value(v)
            .and_then(|x| x.def.inst())
            .and_then(|i| ir.inst(i))
        {
            Some(i) => match i.op {
                Op::Const { value, .. } if !self.cx.vars.is_const_var(v) => Some(value),
                _ => None,
            },
            None => None,
        };
        konst(a).is_some_and(|x| konst(b) == Some(x))
    }

    /// Compares two instructions and maps the value the handler's defines.
    fn inst(&mut self, handler_inst: InstId, copy_inst: InstId) -> bool {
        let ir = self.cx.ir;
        let (Some(hx), Some(cx)) = (ir.inst(handler_inst), ir.inst(copy_inst)) else {
            return false;
        };
        if erase(&hx.op) != erase(&cx.op) {
            return false;
        }
        if let (Op::FillArrayData { data: d1, .. }, Op::FillArrayData { data: d2, .. }) =
            (hx.op, cx.op)
        {
            if ir.array_data_at(d1) != ir.array_data_at(d2) {
                return false;
            }
        }
        if self.lines {
            if let (Some(l1), Some(l2)) = (self.line(hx.at), self.line(cx.at)) {
                if l1 != l2 {
                    return false;
                }
            }
        }
        let ua: Vec<ValueId> = ir.uses_of(hx).collect();
        let ub: Vec<ValueId> = ir.uses_of(cx).collect();
        if ua.len() != ub.len() || ua.iter().zip(&ub).any(|(&hv, &cv)| !self.operand(hv, cv)) {
            return false;
        }
        match (hx.op.dst(), cx.op.dst()) {
            (Some(hd), Some(cd)) => {
                self.map(hd, cd);
            }
            (None, None) => {}
            _ => return false,
        }
        self.copy.insts.push(copy_inst);
        true
    }

    /// Records that handler-side value `h` is the copy's `c`.
    fn map(&mut self, h: ValueId, c: ValueId) {
        self.vals.insert(h, c);
        self.copy_defs.insert(c);
    }

    /// Whether the catch lists of handler-side block `hblk` and copy-side block `cblk`
    /// agree: entry for entry the same type, and either handlers inside `F` (paired) or the
    /// same handler.
    fn catches_agree(
        &mut self,
        hblk: &Block,
        cblk: &Block,
        stack: &mut Vec<(BlockId, usize, BlockId, usize)>,
    ) -> bool {
        if hblk.catches.len() != cblk.catches.len() {
            return false;
        }
        for (x, y) in hblk.catches.iter().zip(&cblk.catches) {
            if x.ty != y.ty {
                return false;
            }
            if self.cx.dom.dominates(self.h, x.handler) && x.handler != self.h {
                if !self.pair(x.handler, y.handler, stack) {
                    return false;
                }
            } else if x.handler != y.handler {
                return false;
            }
        }
        true
    }

    /// Whether handler-side block `b` holds nothing but the rethrow.
    fn is_rethrow(&self, b: BlockId) -> bool {
        self.cx.ir.block(b).is_some_and(|blk| {
            blk.insts.is_empty() && matches!(blk.term, Terminator::Throw(v) if v == self.e)
        })
    }

    /// Pairs handler-side block `hb` with copy-side block `cb` (both entered at their
    /// start), returning whether the pair is new.
    fn pair(
        &mut self,
        hb: BlockId,
        cb: BlockId,
        stack: &mut Vec<(BlockId, usize, BlockId, usize)>,
    ) -> bool {
        if let Some(&known) = self.blocks.get(&hb) {
            return known == cb;
        }
        // A block of F lies in the handler's dominance; the copy may not reach back into F.
        if !self.cx.dom.dominates(self.h, hb) || self.cx.dom.dominates(self.h, cb) {
            return false;
        }
        self.blocks.insert(hb, cb);
        stack.push((hb, 0, cb, 0));
        true
    }

    /// Passes over blocks with nothing left from index `i` that jump to a block only they
    /// reach: the position the code goes on at. On the handler's side the passed blocks
    /// are `F`'s; on the copy's side they belong to the copy and may not lead into `F`.
    fn skip_jumps(&mut self, b: BlockId, i: usize, handler: bool) -> Option<(BlockId, usize)> {
        let ir = self.cx.ir;
        let (mut b, mut i) = (b, i);
        for _ in 0..16 {
            let blk = ir.block(b)?;
            let rest = blk.insts.get(i..).unwrap_or(&[]).iter().any(|&x| {
                ir.inst(x)
                    .is_some_and(|y| !y.op.is_phi() && !y.op.is_exception())
            });
            // A handler's exception value pairs at its block: such a block is not passed.
            let exception = blk.insts.get(i..).unwrap_or(&[]).iter().any(|&x| {
                ir.inst(x)
                    .is_some_and(|y| y.op.is_exception() || y.op.is_phi())
            });
            let Terminator::Goto(n) = blk.term else { break };
            let next = ir.block(n)?;
            if rest || exception || next.preds.len() != 1 || !blk.catches.is_empty() {
                break;
            }
            if handler {
                if self.is_rethrow(n) || !self.cx.dom.dominates(self.h, n) {
                    break;
                }
                self.side.blocks.insert(b);
            } else {
                if self.cx.dom.dominates(self.h, n) {
                    return None;
                }
                self.copy.blocks.insert(b);
            }
            b = n;
            i = 0;
        }
        Some((b, i))
    }

    fn run(&mut self, start: (BlockId, usize)) -> Result<bool> {
        let ir = self.cx.ir;
        let h_start = code_start(ir, self.h);
        let mut stack = vec![(self.h, h_start, start.0, start.1)];
        self.blocks.insert(self.h, start.0);
        let mut steps = 0usize;
        while let Some((hb, hi, cb, ci)) = stack.pop() {
            steps += 1;
            if steps > MAX_PAIRS {
                return Ok(false);
            }
            let first = steps == 1;
            // A block that only jumps to the next one (d8 puts `goto` after a
            // move-exception) is passed over on either side.
            let Some((hb, hi)) = self.skip_jumps(hb, hi, true) else {
                return Ok(false);
            };
            let Some((cb, ci)) = self.skip_jumps(cb, ci, false) else {
                return Ok(false);
            };
            let (Some(hblk), Some(cblk)) = (ir.block(hb), ir.block(cb)) else {
                return Ok(false);
            };
            self.cx.charge(hblk.insts.len() as u64 + 1)?;
            self.side.blocks.insert(hb);
            let mut hi = hi;
            let mut ci = ci;
            if !first {
                // Phis pair by position (their arguments are checked once every block is
                // paired); a handler inside F pairs its exception value.
                while let (Some(&ha), Some(&ca)) = (hblk.insts.get(hi), cblk.insts.get(ci)) {
                    let (Some(hx), Some(cx)) = (ir.inst(ha), ir.inst(ca)) else {
                        return Ok(false);
                    };
                    match (hx.op, cx.op) {
                        (Op::Phi { dst: hd, .. }, Op::Phi { dst: cd, .. })
                        | (Op::Exception { dst: hd }, Op::Exception { dst: cd }) => {
                            self.map(hd, cd);
                        }
                        (Op::Phi { .. } | Op::Exception { .. }, _)
                        | (_, Op::Phi { .. } | Op::Exception { .. }) => return Ok(false),
                        _ => break,
                    }
                    hi += 1;
                    ci += 1;
                }
                // The copy is entered at its start only.
                if cblk.preds.len() != hblk.preds.len() {
                    return Ok(false);
                }
            } else if ir.block(self.h).is_some_and(|b| {
                b.insts
                    .iter()
                    .any(|&i| ir.inst(i).is_some_and(|x| x.op.is_phi()))
            }) {
                return Ok(false);
            }
            let hcode: Vec<InstId> = hblk.insts.get(hi..).unwrap_or(&[]).to_vec();
            let ccode: Vec<InstId> = cblk.insts.get(ci..).unwrap_or(&[]).to_vec();
            if ccode.len() < hcode.len() {
                return Ok(false);
            }
            for (a, b) in hcode.iter().zip(&ccode) {
                if !self.inst(*a, *b) {
                    return Ok(false);
                }
            }
            if let Terminator::Throw(v) = hblk.term {
                if v == self.e {
                    // F ends here; the copy goes on with the code after the statement.
                    if self.copy.end_in.is_some() || !self.copy.exits.is_empty() {
                        return Ok(false);
                    }
                    // The copy's instructions are covered as F's are: the lifter splits
                    // blocks where coverage changes, so the block's list is theirs.
                    if !self.catches_agree(hblk, cblk, &mut stack) {
                        return Ok(false);
                    }
                    self.side.throw_ends.insert(hb);
                    self.copy.end_in = Some(cb);
                    // Only the copy's own instructions of that block are removed.
                    continue;
                }
            }
            if ccode.len() != hcode.len() {
                return Ok(false);
            }
            self.copy.blocks.insert(cb);
            // Catch lists: F's own handlers pair, the enclosing ones are the same.
            if !self.catches_agree(hblk, cblk, &mut stack) {
                return Ok(false);
            }
            // Terminators.
            let normal = |blk: &dexrs_ir::Block| -> Vec<BlockId> {
                blk.succs
                    .iter()
                    .filter(|s| !s.edge.is_catch())
                    .map(|s| s.block)
                    .collect()
            };
            match (hblk.term, cblk.term) {
                (Terminator::Goto(_), Terminator::Goto(_)) => {}
                (
                    Terminator::If {
                        cond: c1,
                        lhs: l1,
                        rhs: r1,
                        ..
                    },
                    Terminator::If {
                        cond: c2,
                        lhs: l2,
                        rhs: r2,
                        ..
                    },
                ) => {
                    let rhs_ok = match (r1, r2) {
                        (Some(a), Some(b)) => self.operand(a, b),
                        (None, None) => true,
                        _ => false,
                    };
                    if c1 != c2 || !self.operand(l1, l2) || !rhs_ok {
                        return Ok(false);
                    }
                }
                (
                    Terminator::Switch {
                        key: k1, table: t1, ..
                    },
                    Terminator::Switch {
                        key: k2, table: t2, ..
                    },
                ) => {
                    let keys = |t| {
                        ir.switch_table(t)
                            .map(|x| x.cases.iter().map(|c| c.key).collect::<Vec<_>>())
                    };
                    if !self.operand(k1, k2) || keys(t1) != keys(t2) {
                        return Ok(false);
                    }
                }
                (Terminator::Throw(a), Terminator::Throw(b)) => {
                    if !self.operand(a, b) {
                        return Ok(false);
                    }
                }
                _ => return Ok(false),
            }
            let hs = normal(hblk);
            let cs = normal(cblk);
            if hs.len() != cs.len() {
                return Ok(false);
            }
            let cnormal: Vec<usize> = cblk
                .succs
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.edge.is_catch())
                .map(|(k, _)| k)
                .collect();
            for (k, (&x, &y)) in hs.iter().zip(&cs).enumerate() {
                if self.is_rethrow(x) {
                    // F ends on this edge: the copy leaves for the code after it.
                    if self.copy.end_in.is_some() || self.exit_target.is_some_and(|t| t != y) {
                        return Ok(false);
                    }
                    self.side.rethrow_blocks.insert(x);
                    self.exit_target = Some(y);
                    let idx = cnormal.get(k).copied().unwrap_or(k) as u32;
                    self.copy.exits.push(IrEdge { from: cb, idx });
                } else if !self.pair(x, y, &mut stack) {
                    return Ok(false);
                }
            }
        }
        Ok(self.phis_agree()?
            && self.copy_values_stay_inside()?
            && self.handler_values_overwrite_nothing()?)
    }

    /// The phis of every paired block other than the start take mapped arguments from
    /// paired predecessors. Each predecessor's position on the copy's side is one lookup.
    fn phis_agree(&mut self) -> Result<bool> {
        let ir = self.cx.ir;
        let pairs: Vec<(BlockId, BlockId)> = self.blocks.iter().map(|(&a, &b)| (a, b)).collect();
        for (hb, cb) in pairs {
            if hb == self.h {
                continue;
            }
            let (Some(hblk), Some(cblk)) = (ir.block(hb), ir.block(cb)) else {
                return Ok(false);
            };
            self.cx.charge(1)?;
            if !self.cx.has_phis(hb) {
                continue;
            }
            // The copy-side argument position of each handler-side predecessor.
            let mut slots: Vec<usize> = Vec::with_capacity(hblk.preds.len());
            self.cx.charge(hblk.preds.len() as u64)?;
            for p in &hblk.preds {
                let Some(&cp) = self.blocks.get(&p.block) else {
                    return Ok(false);
                };
                let Ok(ck) = self.cx.pred_index(cp, p.edge, cb) else {
                    return Ok(false);
                };
                if cblk.preds.get(ck).is_none() {
                    return Ok(false);
                }
                slots.push(ck);
            }
            for &i in &hblk.insts {
                let Some(Op::Phi { dst, args }) = ir.inst(i).map(|x| x.op) else {
                    break;
                };
                self.cx.charge(hblk.preds.len() as u64 + 1)?;
                let Some(&q) = self.vals.get(&dst) else {
                    return Ok(false);
                };
                let Some(Op::Phi { args: cargs, .. }) = ir.value(q).and_then(|v| match v.def {
                    dexrs_ir::Def::Phi(j) => ir.inst(j).map(|x| x.op),
                    _ => None,
                }) else {
                    return Ok(false);
                };
                for (k, &ck) in slots.iter().enumerate() {
                    let (Some(&a), Some(&b)) =
                        (ir.operands_of(args).get(k), ir.operands_of(cargs).get(ck))
                    else {
                        return Ok(false);
                    };
                    if !self.operand(a, b) {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    /// Nothing the copy defines is read after it: each reader of a copy-side value lies in
    /// the copy (a phi through an edge between two of its whole blocks).
    fn copy_values_stay_inside(&mut self) -> Result<bool> {
        if self.vals.is_empty() {
            return Ok(true);
        }
        if self.cx.users.is_none() {
            let (users, work) = Users::build(self.cx.ir);
            self.cx.charge(work)?;
            self.cx.users = Some(users);
        }
        let ir = self.cx.ir;
        let Some(users) = self.cx.users.as_ref() else {
            return Ok(false);
        };
        let inside: BTreeSet<InstId> = self.copy.insts.iter().copied().collect();
        let whole = &self.copy.blocks;
        let mut work = self.copy.insts.len() as u64;
        let mut ok = true;
        'values: for &c in self.vals.values() {
            work += 1;
            for &u in users.of(c) {
                work += 1;
                let fine = match u {
                    UseAt::Phi { block, slot } => {
                        let from = ir
                            .block(block)
                            .and_then(|b| b.preds.get(slot as usize))
                            .map(|p| p.block);
                        whole.contains(&block) && from.is_some_and(|f| whole.contains(&f))
                    }
                    UseAt::Inst(i) => {
                        inside.contains(&i) || ir.inst(i).is_some_and(|x| x.op.is_exception())
                    }
                    UseAt::Term(b) => whole.contains(&b),
                };
                if !fine {
                    ok = false;
                    break 'values;
                }
            }
        }
        self.cx.charge(work)?;
        Ok(ok)
    }

    /// The handler's code is printed once, as the `finally` block, and runs on the normal
    /// path where the copy ran: a value it assigns that shares a variable with values
    /// outside it must not overwrite one still to be read there. For each handler-side
    /// value `h` and its copy `c`: no other value of `h`'s variable is live just after
    /// `c`'s definition, unless it is the copy's own (printed as `F`'s, whose own values
    /// do not interfere).
    fn handler_values_overwrite_nothing(&mut self) -> Result<bool> {
        let vars = &self.cx.vars;
        let ir = self.cx.ir;
        let mut work = self.vals.len() as u64;
        let mut ok = true;
        for (&h, &c) in &self.vals {
            let Some(g) = vars.of_value(h) else { continue };
            if vars.of_value(c) == Some(g) {
                continue;
            }
            let own = |m: ValueId| self.copy_defs.contains(&m);
            if vars.live_member_after(ir, g, c, &own, &mut work) {
                ok = false;
                break;
            }
        }
        self.cx.charge(work)?;
        Ok(ok)
    }
}

/// Matches the body of catch-all handler `h` (exception value `e`) against the code at
/// `start` (a block and the index of its first instruction in the copy).
pub(crate) fn match_copy(
    cx: &mut Cx<'_, '_>,
    h: BlockId,
    e: ValueId,
    start: (BlockId, usize),
) -> Result<Option<(CopyMatch, HandlerSide)>> {
    let lines = !cx.ir.meta.locals.is_empty();
    let mut w = Walk {
        cx,
        h,
        e,
        lines,
        vals: BTreeMap::new(),
        copy_defs: BTreeSet::new(),
        blocks: BTreeMap::new(),
        side: HandlerSide::default(),
        copy: CopyMatch {
            blocks: BTreeSet::new(),
            insts: Vec::new(),
            exits: Vec::new(),
            end_in: None,
        },
        exit_target: None,
    };
    if !w.run(start)? {
        return Ok(None);
    }
    // A copy that ends inside the block it starts in keeps that block.
    let mut copy = w.copy;
    if copy.end_in == Some(start.0) || copy.end_in.is_some() {
        if let Some(b) = copy.end_in {
            copy.blocks.remove(&b);
        }
    }
    // A copy that starts inside a block keeps that block too, unless it ends there.
    if start.1 > code_start(w.cx.ir, start.0) && copy.blocks.contains(&start.0) {
        return Ok(None);
    }
    if copy.end_in.is_none() && copy.exits.is_empty() {
        return Ok(None);
    }
    Ok(Some((copy, w.side)))
}
