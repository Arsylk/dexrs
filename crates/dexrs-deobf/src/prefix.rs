//! Straight-line prefixes (`docs/DEOBF.md` §4.5) and running one over a frame.
//!
//! The prefix starts at the entry block and follows normal edges only: it continues through
//! a block's single normal successor while that successor has no other normal predecessor
//! and is not a loop header, and stops at the first `If`, `Switch`, `Return` or `Throw`. An
//! instruction with a catch edge ends the prefix, before it, unless the evaluator evaluates
//! it exactly (a modelled operation over known values that does not throw on the simulated
//! path), or no handler it reaches can complete normally (every path from each of them ends
//! in a `throw`). Handler blocks are never in the prefix.
//!
//! [`Evaluator::run_prefix`] runs the prefix leniently: an instruction the evaluator cannot
//! evaluate exactly (an unmodelled call, an unknown operand) leaves its value unknown
//! instead of refusing, and the run goes on; [`PrefixRun::inexact`] lists those instructions
//! so that the facts can taint what they may have touched (§4.5: an array passed to an
//! unmodelled call is tainted, and an inexact call may have written part of its arguments).
//! In a simulation ([`Evaluator::begin_simulation`]) the statics of the classes being
//! initialised are read from and stored into the simulation's own map, and an
//! argument-less static method of one of those classes called from the prefix (a class-init
//! helper, §10.4) is simulated in place over its own prefix.

use std::collections::BTreeSet;

use dexrs_ir::{
    BlockId, EdgeKind, Fuel, InstId, InvokeKind, InvokeTarget, MethodIr, Op, Terminator,
};
use dexrs_model::{FieldId, TypeId};

use crate::eval::{Evaluator, Frame, MAX_DEPTH};
use crate::refusal::Reason;
use crate::value::EvalValue;

/// Where a prefix stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrefixStop {
    /// At the `Return` of this block: the prefix is the whole path to it.
    Return(BlockId),
    /// At the `If` or `Switch` of this block.
    Branch(BlockId),
    /// At the `Throw` of this block.
    Throw(BlockId),
    /// At this block's `Unreachable`.
    Unreachable(BlockId),
    /// Before this block, which has another normal predecessor or heads a loop.
    Join(BlockId),
    /// Before this instruction, which has a catch edge to a handler that can complete
    /// normally and was not evaluated exactly.
    CatchEdge(InstId),
    /// The fuel ran out.
    Budget,
}

/// What [`Evaluator::run_prefix`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixRun {
    /// Where the prefix stops.
    pub stop: PrefixStop,
    /// The blocks of the prefix, in order.
    pub blocks: Vec<BlockId>,
    /// The instructions the run executed (phis excluded), in order.
    pub ran: Vec<InstId>,
    /// The instructions of [`ran`](Self::ran) the evaluator did not evaluate exactly; their
    /// values are unknown in the frame.
    pub inexact: Vec<InstId>,
    /// Whether an instruction that can throw was not evaluated exactly (a class-init helper's
    /// call counts as exact only when this is `false` for its own prefix and it returned).
    pub inexact_throwing: bool,
}

/// Whether an instruction can throw (conservatively: everything but constants of primitives
/// and strings, phis, and arithmetic other than integer division and remainder).
#[must_use]
pub fn can_throw(op: &Op) -> bool {
    match op {
        Op::Const { value, .. } => !matches!(
            value,
            dexrs_ir::ConstValue::I32(_)
                | dexrs_ir::ConstValue::I64(_)
                | dexrs_ir::ConstValue::String(_)
                | dexrs_ir::ConstValue::Text(_)
        ),
        Op::Phi { .. } | Op::Exception { .. } | Op::Unary { .. } | Op::Compare { .. } => false,
        Op::Binary { op, kind, .. } => {
            matches!(kind, dexrs_ir::NumKind::Int | dexrs_ir::NumKind::Long)
                && matches!(op, dexrs_ir::BinOp::Div | dexrs_ir::BinOp::Rem)
        }
        _ => true,
    }
}

/// Whether every path from handler block `h` ends in a `throw` (no `Return` is reachable
/// from it, over normal and catch edges).
#[must_use]
pub fn handler_always_throws(ir: &MethodIr, h: BlockId) -> bool {
    let mut seen = vec![false; ir.blocks.len()];
    let mut work = vec![h];
    while let Some(b) = work.pop() {
        let Some(flag) = seen.get_mut(b.index()) else {
            continue;
        };
        if *flag {
            continue;
        }
        *flag = true;
        let Some(block) = ir.block(b) else { continue };
        if matches!(block.term, Terminator::Return(_)) {
            return false;
        }
        work.extend(block.succs.iter().map(|s| s.block));
    }
    true
}

/// The blocks of `ir` from which a `Return` is reachable (over normal and catch edges): one
/// backwards pass from the returning blocks. [`handler_always_throws`] of a handler is the
/// negation of its entry here.
fn reaches_return(ir: &MethodIr) -> Vec<bool> {
    let mut seen = vec![false; ir.blocks.len()];
    let mut work: Vec<BlockId> = Vec::new();
    for (i, b) in ir.blocks.iter().enumerate() {
        if matches!(b.term, Terminator::Return(_)) {
            if let Some(f) = seen.get_mut(i) {
                *f = true;
            }
            work.push(BlockId(i as u32));
        }
    }
    while let Some(b) = work.pop() {
        for p in ir.block(b).map_or(&[][..], |bl| &bl.preds[..]) {
            if let Some(f) = seen.get_mut(p.block.index()) {
                if !*f {
                    *f = true;
                    work.push(p.block);
                }
            }
        }
    }
    seen
}

/// The work of a pass over the whole graph of `ir`: one unit per block and edge.
fn graph_cost(ir: &MethodIr) -> u64 {
    ir.blocks
        .iter()
        .map(|b| 1 + b.succs.len() as u64)
        .fold(0u64, u64::saturating_add)
}

/// The loop headers of `ir`: blocks with a predecessor they dominate.
fn loop_headers(ir: &MethodIr) -> Vec<bool> {
    let dom = dexrs_ir::DomTree::new(ir);
    ir.blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let me = BlockId(i as u32);
            b.preds.iter().any(|p| dom.dominates(me, p.block))
        })
        .collect()
}

impl Evaluator<'_, '_> {
    /// Starts a new evaluation that simulates the initialisation of `classes` (§4.5): their
    /// statics are read from and stored into the simulation's own map, seeded with
    /// `initial` (the dex static values, §10.5), and their initialisation counts as
    /// guaranteed.
    pub fn begin_simulation(&mut self, classes: &[TypeId], initial: &[(FieldId, EvalValue)]) {
        self.begin();
        let mut sim = crate::eval::prefix_state::SimState {
            classes: classes.to_vec(),
            ..Default::default()
        };
        for (f, v) in initial {
            sim.statics.insert(*f, v.clone());
        }
        self.sim = Some(sim);
    }

    /// The static stores the current simulation made, in order (later stores of a field
    /// supersede earlier ones).
    #[must_use]
    pub fn simulated_stores(&self) -> &[(FieldId, EvalValue)] {
        self.sim.as_ref().map_or(&[], |s| &s.stores)
    }

    /// The current value of a static of a simulated class.
    #[must_use]
    pub fn simulated_static(&self, f: FieldId) -> Option<&EvalValue> {
        self.sim.as_ref().and_then(|s| s.statics.get(&f))
    }

    /// Runs the straight-line prefix of `ir` over `frame` (whose parameters the caller has
    /// set), leniently.
    ///
    /// Straight-line prefixes (`docs/DEOBF.md` §4.5) and running one over a frame.
    ///
    /// The prefix starts at the entry block and follows normal edges only: it continues through
    /// a block's single normal successor while that successor has no other normal predecessor
    /// and is not a loop header, and stops at the first `If`, `Switch`, `Return` or `Throw`. An
    /// instruction with a catch edge ends the prefix, before it, unless the evaluator evaluates
    /// it exactly (a modelled operation over known values that does not throw on the simulated
    /// path), or no handler it reaches can complete normally (every path from each of them ends
    /// in a `throw`). Handler blocks are never in the prefix.
    ///
    /// [`Evaluator::run_prefix`] runs the prefix leniently: an instruction the evaluator cannot
    /// evaluate exactly (an unmodelled call, an unknown operand) leaves its value unknown
    /// instead of refusing, and the run goes on; [`PrefixRun::inexact`] lists those instructions
    /// so that the facts can taint what they may have touched (§4.5: an array passed to an
    /// unmodelled call is tainted, and an inexact call may have written part of its arguments).
    /// In a simulation ([`Evaluator::begin_simulation`]) the statics of the classes being
    /// initialised are read from and stored into the simulation's own map, and an
    /// argument-less static method of one of those classes called from the prefix (a class-init
    /// helper, §10.4) is simulated in place over its own prefix.
    pub fn run_prefix(&mut self, ir: &MethodIr, frame: &mut Frame, fuel: &mut Fuel) -> PrefixRun {
        self.prefix_at(ir, frame, fuel, 0)
    }

    fn prefix_at(
        &mut self,
        ir: &MethodIr,
        frame: &mut Frame,
        fuel: &mut Fuel,
        depth: usize,
    ) -> PrefixRun {
        let mut run = PrefixRun {
            stop: PrefixStop::Budget,
            blocks: Vec::new(),
            ran: Vec::new(),
            inexact: Vec::new(),
            inexact_throwing: false,
        };
        // The dominator tree for the loop headers, and (on first need) the handlers that
        // can complete normally, are each one pass over the graph, charged as such.
        if fuel.consume(graph_cost(ir)).is_err() {
            return run;
        }
        let headers = loop_headers(ir);
        let mut returning: Option<Vec<bool>> = None;
        let mut block = ir.entry;
        let mut from: Option<(BlockId, EdgeKind)> = None;
        let mut visited = BTreeSet::new();
        loop {
            if !visited.insert(block) {
                run.stop = PrefixStop::Join(block);
                return run;
            }
            let Some(b) = ir.block(block) else {
                run.stop = PrefixStop::Unreachable(block);
                return run;
            };
            run.blocks.push(block);
            if let Some((pred, edge)) = from {
                self.fuel = *fuel;
                let _ = self.enter_phis(ir, block, pred, edge, &mut frame.values);
                *fuel = self.fuel;
            }
            let catches = !b.catches.is_empty();
            for &i in &b.insts {
                let Some(inst) = ir.inst(i).copied() else {
                    continue;
                };
                if inst.op.is_phi() || inst.op.is_exception() {
                    continue;
                }
                if fuel.is_exhausted() {
                    run.stop = PrefixStop::Budget;
                    return run;
                }
                let exact = self.prefix_inst(ir, frame, i, fuel, depth);
                if fuel.is_exhausted() && !exact {
                    run.stop = PrefixStop::Budget;
                    return run;
                }
                if !exact && catches && can_throw(&inst.op) {
                    if returning.is_none() {
                        if fuel.consume(graph_cost(ir)).is_err() {
                            run.stop = PrefixStop::Budget;
                            return run;
                        }
                        returning = Some(reaches_return(ir));
                    }
                    let reach = returning.as_deref().unwrap_or(&[]);
                    let handlers_throw = b
                        .catches
                        .iter()
                        .all(|c| !reach.get(c.handler.index()).copied().unwrap_or(true));
                    if !handlers_throw {
                        // Not in the prefix: forget what the attempt may have set.
                        if let Some(d) = inst.op.dst() {
                            frame.forget(d);
                        }
                        run.stop = PrefixStop::CatchEdge(i);
                        return run;
                    }
                }
                run.ran.push(i);
                if !exact {
                    if let Some(d) = inst.op.dst() {
                        frame.forget(d);
                    }
                    run.inexact.push(i);
                    if can_throw(&inst.op) {
                        run.inexact_throwing = true;
                    }
                }
            }
            match b.term {
                Terminator::Goto(next) => {
                    let normal_preds = ir
                        .block(next)
                        .map_or(0, |n| n.preds.iter().filter(|p| !p.edge.is_catch()).count());
                    if normal_preds != 1 || headers.get(next.index()).copied().unwrap_or(true) {
                        run.stop = PrefixStop::Join(next);
                        return run;
                    }
                    let edge = if b.term_at.is_some() {
                        EdgeKind::Jump
                    } else {
                        EdgeKind::Fallthrough
                    };
                    from = Some((block, edge));
                    block = next;
                }
                Terminator::If { .. } | Terminator::Switch { .. } => {
                    run.stop = PrefixStop::Branch(block);
                    return run;
                }
                Terminator::Return(_) => {
                    run.stop = PrefixStop::Return(block);
                    return run;
                }
                Terminator::Throw(_) => {
                    run.stop = PrefixStop::Throw(block);
                    return run;
                }
                Terminator::Unreachable => {
                    run.stop = PrefixStop::Unreachable(block);
                    return run;
                }
            }
        }
    }

    /// Runs one prefix instruction; `true` when it was evaluated exactly.
    fn prefix_inst(
        &mut self,
        ir: &MethodIr,
        frame: &mut Frame,
        i: InstId,
        fuel: &mut Fuel,
        depth: usize,
    ) -> bool {
        let Some(inst) = ir.inst(i).copied() else {
            return false;
        };
        // A class-init helper of a simulated class: simulated in place over its prefix.
        if let Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
            dst: None,
        } = inst.op
        {
            if args.is_empty() && depth < MAX_DEPTH {
                if let Some(helper) = self.class_init_helper(m) {
                    return self.simulate_helper(helper, fuel, depth);
                }
            }
        }
        match self.step(ir, frame, i, fuel) {
            Ok(()) => true,
            Err(r) => {
                let _ = r.reason == Reason::Budget;
                false
            }
        }
    }

    /// The definition of `m` when it is an argument-less static `void` method with code of
    /// a class being simulated.
    fn class_init_helper(&self, m: dexrs_model::MethodId) -> Option<dexrs_model::MethodId> {
        let sim = self.sim.as_ref()?;
        let p = self.cx.program;
        let (cd, idx) = p.method_def(m)?;
        let md = cd.methods.get(idx)?;
        if !sim.classes.contains(&cd.ty) || !md.access.is_static() || md.code.is_none() {
            return None;
        }
        let s = p.symbols();
        let proto = s.get_proto(s.get_method(md.id)?.proto)?;
        let name = s.get_string(s.get_method(md.id)?.name)?;
        (proto.params.is_empty() && s.type_desc(proto.ret) == "V" && name != "<clinit>")
            .then_some(md.id)
    }

    /// Simulates class-init helper `m` over its own prefix; exact when the prefix reaches
    /// the helper's return and every instruction of it that can throw was evaluated
    /// exactly (§4.5).
    fn simulate_helper(&mut self, m: dexrs_model::MethodId, fuel: &mut Fuel, depth: usize) -> bool {
        self.fuel = *fuel;
        let body = self.body(m);
        *fuel = self.fuel;
        let Ok(ir) = body else { return false };
        let mut frame = Frame::new(&ir);
        self.stack.push(m);
        let run = self.prefix_at(&ir, &mut frame, fuel, depth + 1);
        self.stack.pop();
        matches!(run.stop, PrefixStop::Return(_)) && !run.inexact_throwing
    }
}
