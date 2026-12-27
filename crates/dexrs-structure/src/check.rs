//! The completeness check of `docs/STRUCTURE.md` §4.
//!
//! It runs on the structurer's output, before the idioms, and verifies independently of
//! how the body was built that:
//!
//! - every instruction of every emitted block is accounted for once per emitted copy of
//!   its block: as the expression node carrying its provenance, a `CtorCall` or raw
//!   `Monitor` statement, or a removal by a recorded rule; a constant once per printed
//!   use; and that the body holds exactly as many nodes with each provenance as the
//!   ledger says (nothing lost or duplicated by a later rewrite);
//! - every block is emitted unless a rule absorbed it, and every normal edge of an
//!   emitted block is represented;
//! - every local read or written lies within the scope of its declaration (or is a
//!   parameter or an enclosing catch clause's parameter);
//! - no statement follows one that cannot complete normally (JLS §14.22).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ast::{Expr, ExprKind, LocalId, LocalRole, Stmt, can_complete_normally};
use dexrs_ir::{EdgeKind, Fuel, InstId, MethodIr, Op, ValueId};
use dexrs_model::CodeUnit;

use crate::Structured;
use crate::error::{Error, Result};
use crate::ledger::Removal;

/// Runs the completeness check on a structured method.
///
/// # Errors
///
/// [`Error::Incomplete`] naming the first violation, or [`Error::Budget`] when `fuel`
/// runs out.
pub fn check_completeness(ir: &MethodIr, s: &Structured, fuel: &mut Fuel) -> Result<()> {
    check(ir, s, fuel)
}

fn fail(what: String) -> Error {
    Error::Incomplete { what }
}

/// The ledger's lists as per-instruction and per-block flags, built once.
struct Flags {
    handler_blocks: Vec<bool>,
    fused: Vec<bool>,
    ctor_insts: Vec<bool>,
    /// Per instruction: a constant printed as its variable's assignment.
    const_locals: Vec<bool>,
    /// Per value: defined by such a constant.
    const_values: Vec<bool>,
}

impl Flags {
    fn new(ir: &MethodIr, s: &Structured, fuel: &mut Fuel) -> Result<Self> {
        let l = &s.ledger;
        fuel.consume(
            (ir.blocks.len() + 2 * ir.insts.len()) as u64
                + (l.handler_blocks.len() + l.fused.len() + l.ctor_insts.len()) as u64,
        )?;
        fuel.consume(l.const_locals.len() as u64)?;
        let mut f = Self {
            handler_blocks: vec![false; ir.blocks.len()],
            fused: vec![false; ir.insts.len()],
            ctor_insts: vec![false; ir.insts.len()],
            const_locals: vec![false; ir.insts.len()],
            const_values: vec![false; ir.values.len()],
        };
        for i in &l.const_locals {
            if let Some(x) = f.const_locals.get_mut(i.index()) {
                *x = true;
            }
            if let Some(d) = ir.inst(*i).and_then(|x| x.op.dst()) {
                if let Some(x) = f.const_values.get_mut(d.index()) {
                    *x = true;
                }
            }
        }
        for b in &l.handler_blocks {
            if let Some(x) = f.handler_blocks.get_mut(b.index()) {
                *x = true;
            }
        }
        for i in &l.fused {
            if let Some(x) = f.fused.get_mut(i.index()) {
                *x = true;
            }
        }
        for i in &l.ctor_insts {
            if let Some(x) = f.ctor_insts.get_mut(i.index()) {
                *x = true;
            }
        }
        Ok(f)
    }

    fn handler_block(&self, b: dexrs_ir::BlockId) -> bool {
        self.handler_blocks.get(b.index()).copied().unwrap_or(false)
    }

    fn fused(&self, i: InstId) -> bool {
        self.fused.get(i.index()).copied().unwrap_or(false)
    }

    fn ctor_inst(&self, i: InstId) -> bool {
        self.ctor_insts.get(i.index()).copied().unwrap_or(false)
    }

    fn const_local(&self, i: InstId) -> bool {
        self.const_locals.get(i.index()).copied().unwrap_or(false)
    }

    fn const_value(&self, v: ValueId) -> bool {
        self.const_values.get(v.index()).copied().unwrap_or(false)
    }
}

pub(crate) fn check(ir: &MethodIr, s: &Structured, fuel: &mut Fuel) -> Result<()> {
    let l = &s.ledger;
    let occ = |b: dexrs_ir::BlockId| l.occurrences.get(b.index()).copied().unwrap_or(0);
    let flags = Flags::new(ir, s, fuel)?;
    // Expected nodes per code unit, and the statement counts.
    let mut expected: BTreeMap<CodeUnit, u64> = BTreeMap::new();
    let mut ctor_calls = 0u64;
    let mut monitors = 0u64;
    let consts = const_uses(ir, s, &flags, fuel)?;
    for b in ir.block_ids() {
        fuel.consume(1)?;
        let Some(block) = ir.block(b) else { continue };
        let n = u64::from(occ(b));
        let absorbed_handler = flags.handler_block(b);
        if n == 0 && !absorbed_handler {
            return Err(fail(format!("block {b} is never emitted")));
        }
        for &i in &block.insts {
            fuel.consume(1)?;
            let Some(inst) = ir.inst(i) else { continue };
            let heads = u64::from(l.heads.get(i.index()).copied().unwrap_or(0));
            let removed = l.removed.get(i.index()).copied().flatten();
            match inst.op {
                Op::Phi { .. } | Op::Exception { .. } => {
                    if heads != 0 {
                        return Err(fail(format!("{i} ({}) has printed nodes", inst.op.name())));
                    }
                    continue;
                }
                Op::Const { dst, .. } => {
                    let want = if flags.const_local(i) {
                        n
                    } else {
                        consts.get(&dst).copied().unwrap_or(0)
                    };
                    if heads != want {
                        return Err(fail(format!(
                            "constant {i} is printed {heads} times for {want} uses"
                        )));
                    }
                }
                _ if removed.is_some() => {
                    if heads != 0 {
                        return Err(fail(format!(
                            "removed {i} ({}) has printed nodes",
                            inst.op.name()
                        )));
                    }
                    continue;
                }
                Op::MonitorEnter { .. } | Op::MonitorExit { .. } => {
                    monitors += n;
                    if heads != 0 {
                        return Err(fail(format!("{i} (monitor) has printed nodes")));
                    }
                    continue;
                }
                Op::FillArrayData { data, .. } => {
                    let k = ir.array_data_at(data).map_or(0, dexrs_ir::ArrayData::len) as u64;
                    if heads != n * k {
                        return Err(fail(format!(
                            "{i} (fill-array-data) is printed {heads} times for {} elements",
                            n * k
                        )));
                    }
                }
                Op::Invoke { .. } if flags.ctor_inst(i) => {
                    ctor_calls += n;
                    if heads != 0 {
                        return Err(fail(format!("{i} (constructor call) has printed nodes")));
                    }
                    continue;
                }
                _ => {
                    if heads != n {
                        return Err(fail(format!(
                            "{i} ({}) is printed {heads} times in {n} copies of {b}",
                            inst.op.name()
                        )));
                    }
                }
            }
            *expected.entry(inst.at).or_default() += heads;
        }
        if n > 0 {
            let normal = block.succs.iter().filter(|s| !s.edge.is_catch()).count();
            for k in 0..normal {
                let seen = l
                    .edges
                    .get(b.index())
                    .and_then(|v| v.get(k))
                    .copied()
                    .unwrap_or(0);
                if seen == 0 {
                    return Err(fail(format!("edge {b}#{k} is not represented")));
                }
            }
        }
    }
    if l.hoisted_ctor.is_some() {
        ctor_calls += 1;
    }
    if u64::from(l.ctor_calls) != ctor_calls {
        return Err(fail(format!(
            "{} constructor calls emitted for {ctor_calls}",
            l.ctor_calls
        )));
    }
    if u64::from(l.monitors) != monitors {
        return Err(fail(format!(
            "{} monitor statements emitted for {monitors}",
            l.monitors
        )));
    }
    // What the body holds.
    let mut found = Found::default();
    let mut scopes = Scopes::new(s);
    walk_list(&s.body.stmts, &mut found, &mut scopes, fuel)?;
    if let Some(e) = scopes.error {
        return Err(fail(e));
    }
    if let Some(e) = found.unreachable {
        return Err(fail(e));
    }
    let terms: BTreeSet<CodeUnit> = ir.blocks.iter().filter_map(|b| b.term_at).collect();
    for (at, &want) in &expected {
        let got = found.prov.get(at).copied().unwrap_or(0);
        if got != want {
            return Err(fail(format!(
                "code unit {:04x}: {got} printed nodes for {want} accounted",
                at.0
            )));
        }
    }
    for (at, &got) in &found.prov {
        if !expected.contains_key(at) && !terms.contains(at) && got > 0 {
            return Err(fail(format!(
                "code unit {:04x}: {got} printed nodes no instruction accounts for",
                at.0
            )));
        }
    }
    if found.ctor_calls != ctor_calls || found.monitors != monitors {
        return Err(fail(format!(
            "the body holds {} constructor calls and {} monitor statements for {ctor_calls} and {monitors}",
            found.ctor_calls, found.monitors
        )));
    }
    Ok(())
}

/// How many literal nodes each constant should have: one per printed use, per emitted
/// copy of the using block or edge.
fn const_uses(
    ir: &MethodIr,
    s: &Structured,
    flags: &Flags,
    fuel: &mut Fuel,
) -> Result<HashMap<ValueId, u64>> {
    let l = &s.ledger;
    let succ_index = succ_indices(ir);
    fuel.consume(ir.blocks.iter().map(|b| b.succs.len() as u64).sum::<u64>())?;
    let occ = |b: dexrs_ir::BlockId| u64::from(l.occurrences.get(b.index()).copied().unwrap_or(0));
    let is_const = |v: ValueId| {
        !flags.const_value(v)
            && ir
                .value(v)
                .and_then(|x| x.def.inst())
                .and_then(|i| ir.inst(i))
                .is_some_and(|i| matches!(i.op, Op::Const { .. }))
    };
    let mut n: HashMap<ValueId, u64> = HashMap::new();
    for b in ir.block_ids() {
        let Some(block) = ir.block(b) else { continue };
        for &i in &block.insts {
            fuel.consume(1)?;
            let Some(inst) = ir.inst(i) else { continue };
            let removed = l.removed.get(i.index()).copied().flatten();
            if let Op::Phi { args, dst } = inst.op {
                // A block a rule absorbed whole is never emitted: the copies of its phis on
                // catch edges went with it (a monitor handler's, a rethrow block's). The
                // copies on its normal edges are emitted wherever the edge is laid out (the
                // phis at the start of a `finally` copy, assigned on the exits of the `try`
                // that run it), and the ledger counts them as for any block.
                let absorbed = flags.handler_block(b);
                // A block covered by several entries with this one handler (`catch (A | B
                // e)`) makes the copies once.
                let mut covering: BTreeSet<dexrs_ir::BlockId> = BTreeSet::new();
                for (k, &a) in ir.operands_of(args).iter().enumerate() {
                    let Some(p) = block.preds.get(k) else {
                        continue;
                    };
                    let repeated = p.edge.is_catch() && !covering.insert(p.block);
                    if repeated || a == dst || !is_const(a) {
                        continue;
                    }
                    let count = if let EdgeKind::Catch(_) = p.edge {
                        if absorbed {
                            continue;
                        }
                        occ(p.block)
                    } else {
                        succ_index
                            .get(&(p.block, p.edge, b))
                            .and_then(|&idx| {
                                l.copies
                                    .get(p.block.index())
                                    .and_then(|c| c.get(idx as usize))
                            })
                            .map_or(0, |&c| u64::from(c))
                    };
                    *n.entry(a).or_default() += count;
                }
                continue;
            }
            match removed {
                Some(Removal::ErasureCast) | None => {}
                Some(Removal::MonitorEnter) => {
                    // The lock of a synchronized statement, unless the method's modifier
                    // took its place.
                    if l.method_lock == Some(i) {
                        continue;
                    }
                    if let Op::MonitorEnter { obj } = inst.op {
                        if is_const(obj) {
                            *n.entry(obj).or_default() += occ(block_of(ir, i));
                        }
                    }
                    continue;
                }
                Some(_) => continue,
            }
            if matches!(inst.op, Op::FillArrayData { .. }) {
                continue;
            }
            let skip_receiver = flags.fused(i);
            for (k, u) in ir.uses_of(inst).enumerate() {
                if (skip_receiver && k == 0) || !is_const(u) {
                    continue;
                }
                *n.entry(u).or_default() += occ(b);
            }
        }
        if !flags.handler_block(b) {
            for u in block.term.uses().into_iter().flatten() {
                if is_const(u) {
                    *n.entry(u).or_default() += occ(b);
                }
            }
        }
    }
    Ok(n)
}

/// The index of every edge `(from, kind, to)` among the successors of `from` (the first
/// one when an edge is repeated), from one pass over the method's edges.
fn succ_indices(ir: &MethodIr) -> HashMap<(dexrs_ir::BlockId, EdgeKind, dexrs_ir::BlockId), u32> {
    let mut map = HashMap::new();
    for from in ir.block_ids() {
        let Some(block) = ir.block(from) else {
            continue;
        };
        for (k, x) in block.succs.iter().enumerate() {
            map.entry((from, x.edge, x.block)).or_insert(k as u32);
        }
    }
    map
}

fn block_of(ir: &MethodIr, i: InstId) -> dexrs_ir::BlockId {
    ir.inst(i).map_or(ir.entry, |x| x.block)
}

#[derive(Default)]
struct Found {
    prov: BTreeMap<CodeUnit, u64>,
    ctor_calls: u64,
    monitors: u64,
    unreachable: Option<String>,
}

struct Scopes {
    stack: Vec<Vec<LocalId>>,
    declared: BTreeSet<LocalId>,
    params: BTreeSet<LocalId>,
    error: Option<String>,
}

impl Scopes {
    fn new(s: &Structured) -> Self {
        let params = s
            .body
            .locals
            .iter()
            .enumerate()
            .filter(|(_, d)| d.role != LocalRole::Var)
            .filter_map(|(i, _)| LocalId::from_index(i))
            .collect();
        Self {
            stack: vec![Vec::new()],
            declared: BTreeSet::new(),
            params,
            error: None,
        }
    }

    fn push(&mut self) {
        self.stack.push(Vec::new());
    }

    fn pop(&mut self) {
        if let Some(top) = self.stack.pop() {
            for l in top {
                self.declared.remove(&l);
            }
        }
    }

    fn declare(&mut self, l: LocalId) {
        if self.declared.insert(l) {
            if let Some(top) = self.stack.last_mut() {
                top.push(l);
            }
        } else if self.error.is_none() {
            self.error = Some(format!("local {l} declared twice in one scope"));
        }
    }

    fn uses(&mut self, e: &Expr) {
        if let ExprKind::Local(l) = e.kind {
            if !self.declared.contains(&l) && !self.params.contains(&l) && self.error.is_none() {
                self.error = Some(format!(
                    "local {l} is used outside the scope of its declaration"
                ));
            }
        }
        e.for_each_child(|c| self.uses(c));
    }
}

fn walk_list(stmts: &[Stmt], f: &mut Found, sc: &mut Scopes, fuel: &mut Fuel) -> Result<()> {
    sc.push();
    let last = stmts.len().saturating_sub(1);
    for (k, s) in stmts.iter().enumerate() {
        fuel.consume(1)?;
        if k < last
            && f.unreachable.is_none()
            && crate::finish::stmt_may_not_complete(s)
            && !can_complete_normally(std::slice::from_ref(s))
        {
            f.unreachable = Some(format!(
                "a statement follows one that cannot complete normally (statement {k} of {})",
                stmts.len()
            ));
        }
        walk_stmt(s, f, sc, fuel)?;
    }
    sc.pop();
    Ok(())
}

fn walk_stmt(s: &Stmt, f: &mut Found, sc: &mut Scopes, fuel: &mut Fuel) -> Result<()> {
    s.for_each_expr(|e| {
        count(e, &mut f.prov);
        sc.uses(e);
    });
    match s {
        Stmt::Declare { local, .. } => sc.declare(*local),
        Stmt::CtorCall { .. } => f.ctor_calls += 1,
        Stmt::Monitor { .. } => f.monitors += 1,
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            walk_list(body, f, sc, fuel)?;
            for c in catches {
                sc.push();
                sc.declare(c.param);
                walk_list(&c.body, f, sc, fuel)?;
                sc.pop();
            }
            if let Some(fin) = finally {
                walk_list(fin, f, sc, fuel)?;
            }
            return Ok(());
        }
        Stmt::Labeled { stmt, .. } => {
            return walk_stmt(stmt, f, sc, fuel);
        }
        _ => {}
    }
    for c in s.child_lists() {
        walk_list(c, f, sc, fuel)?;
    }
    Ok(())
}

fn count(e: &Expr, prov: &mut BTreeMap<CodeUnit, u64>) {
    if let Some(p) = e.prov {
        *prov.entry(p.at).or_default() += 1;
    }
    e.for_each_child(|c| count(c, prov));
}
