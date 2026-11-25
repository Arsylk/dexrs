//! The cleaned IR (`docs/DEOBF.md` §1.1, §2.1, §7): a new [`MethodIr`] built with
//! [`IrBuilder`] from the lifted one and the sweeps' plan.
//!
//! The reachable blocks keep their order and starts; removed instructions are left out; a
//! folded value's reads take a new constant placed right after the instruction that
//! computed it (after the phis and `Exception` of its block for a phi), which carries that
//! instruction's `at`; a folded condition becomes a `goto` from the same position; catch
//! edges the sweeps dropped, and handlers no remaining edge enters, are gone, and a handler
//! that kept only some of its catch edges has its `Exception` hinted as those edges call for
//! (`docs/IR.md` §2). Phis keep the arguments of the edges that remain, and a phi left with
//! one value is that value. Local bindings move to a folded value's constant and drop with a
//! removed value (§7.1).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{
    ArrayData, BlockId, ConstValue, Def, EdgeKind, Fuel, InstId, IrBuilder, MethodIr, Op, Operands,
    SwitchTable, Terminator, TypeHint, ValueId,
};
use dexrs_model::CodeUnit;
use dexrs_plugin::{WireArray, WireValue};

use super::sweep::Plan;
use super::types::{CLASS, STRING};
use super::{Anchor, Callee, Cleaner, EmitOp, Read, ReadField, Val};
use crate::refusal::{EvalResult, Reason, Refusal};

impl Cleaner<'_, '_> {
    /// Builds the cleaned IR of `plan`.
    pub(super) fn rebuild(&self, plan: &Plan, fuel: &mut Fuel) -> EvalResult<MethodIr> {
        let ir = self.ir;
        let s = self.cx.program.symbols();
        let n = ir.insts.len() + ir.values.len() + ir.blocks.len();
        fuel.consume(n as u64).map_err(Refusal::from)?;
        let fail = |what: &'static str| Refusal::new(Reason::Unmodelled, what);
        let kept = |i: InstId| {
            !plan.removed.get(i.index()).copied().unwrap_or(true)
                && ir.inst(i).is_some_and(|x| {
                    plan.reachable
                        .get(x.block.index())
                        .copied()
                        .unwrap_or(false)
                })
        };
        let mut b = IrBuilder::new(ir.method, ir.meta.clone());
        for d in &ir.array_data {
            b.add_array_data(d.clone());
        }
        // Blocks, in order.
        let mut bmap: Vec<Option<BlockId>> = vec![None; ir.blocks.len()];
        let mut old_of: BTreeMap<BlockId, BlockId> = BTreeMap::new();
        for (i, blk) in ir.blocks.iter().enumerate() {
            if plan.reachable.get(i).copied().unwrap_or(false) {
                let nb = b.new_block(blk.start);
                if let Some(slot) = bmap.get_mut(i) {
                    *slot = Some(nb);
                }
                old_of.insert(nb, BlockId(i as u32));
            }
        }
        let entry = bmap
            .get(ir.entry.index())
            .copied()
            .flatten()
            .ok_or(fail("entry"))?;
        b.set_entry(entry);
        let block = |ob: BlockId| bmap.get(ob.index()).copied().flatten();
        // The hints of handlers' exceptions whose catch edges changed.
        let exception_hints = self.exception_hints(plan);
        // Values: parameters, then every value a kept instruction defines, then the folded
        // values' constants.
        let mut vmap: Vec<Option<ValueId>> = vec![None; ir.values.len()];
        for &p in &ir.params {
            let hint = ir.value(p).map_or(TypeHint::Ref, |v| v.hint);
            if let Some(slot) = vmap.get_mut(p.index()) {
                *slot = Some(b.new_param(hint));
            }
        }
        for (v, value) in ir.values.iter().enumerate() {
            let def = match value.def {
                Def::Param(_) => continue,
                Def::Inst(i) | Def::Phi(i) | Def::Exception(i) => i,
            };
            if !kept(def) || plan.undst.contains(&def) || self.rewrites.contains_key(&def) {
                continue;
            }
            let hint = exception_hints.get(&def).copied().unwrap_or(value.hint);
            if let Some(slot) = vmap.get_mut(v) {
                *slot = Some(b.new_value(hint));
            }
        }
        let string_hint = s.lookup_type(STRING).map_or(TypeHint::Ref, TypeHint::Exact);
        let class_hint = s.lookup_type(CLASS).map_or(TypeHint::Ref, TypeHint::Exact);
        let mut cmap: BTreeMap<ValueId, ValueId> = BTreeMap::new();
        let mut after: BTreeMap<InstId, Vec<ValueId>> = BTreeMap::new();
        let mut at_start: BTreeMap<BlockId, Vec<ValueId>> = BTreeMap::new();
        for (&v, f) in &self.folds {
            if !plan.materialised.contains(&v) {
                continue;
            }
            let original = ir.value(v).map_or(TypeHint::Int32, |x| x.hint);
            let hint = match &f.value {
                WireValue::String(_) => string_hint,
                WireValue::Class(_) => class_hint,
                WireValue::Null(_) => TypeHint::Null,
                WireValue::Array(a) => s
                    .lookup_type(&a.descriptor())
                    .map_or(TypeHint::Ref, TypeHint::Exact),
                _ => original,
            };
            cmap.insert(v, b.new_value(hint));
            match f.anchor {
                Anchor::After(i) => after.entry(i).or_default().push(v),
                Anchor::BlockStart(blk) => at_start.entry(blk).or_default().push(v),
            }
        }
        // The values the kept rewrites emit (§8.2): an instruction is emitted unless it is a
        // re-boxing nobody reads, and defines a value when something reads it.
        let counts = self.counts(plan);
        let mut nmap: BTreeMap<(InstId, u16), ValueId> = BTreeMap::new();
        let mut emitted: BTreeMap<InstId, Vec<bool>> = BTreeMap::new();
        for (&x, r) in &self.rewrites {
            if !kept(x) {
                continue;
            }
            let n = r.emits.len();
            let mut on = vec![false; n];
            let mut inner = vec![false; n];
            for k in (0..n).rev() {
                let kk = u16::try_from(k).map_err(|_| fail("emit"))?;
                let external = self
                    .val_index(Val::New(x, kk))
                    .is_some_and(|j| counts.get(j).copied().unwrap_or(0) > 0);
                let e = r.emits.get(k).ok_or(fail("emit"))?;
                let read = external || inner.get(k).copied().unwrap_or(false);
                let emit = !e.on_demand || read;
                if let Some(slot) = on.get_mut(k) {
                    *slot = emit;
                }
                if !emit {
                    continue;
                }
                for o in e.op.operands() {
                    if let Val::New(y, j) = o {
                        if y == x {
                            if let Some(slot) = inner.get_mut(usize::from(j)) {
                                *slot = true;
                            }
                        }
                    }
                }
                if read {
                    if let Some(hint) = e.dst {
                        nmap.insert((x, kk), b.new_value(hint));
                    }
                }
            }
            emitted.insert(x, on);
        }
        let map_use = |u: ValueId, site: Option<InstId>| -> Option<ValueId> {
            match self.read_of(u, site) {
                Read::Fold(w) => cmap.get(&w).copied(),
                Read::Val(Val::Old(w)) => vmap.get(w.index()).copied().flatten(),
                Read::Val(Val::New(y, k)) => nmap.get(&(y, k)).copied(),
            }
        };
        let map_val = |v: Val, site: InstId| -> Option<ValueId> {
            match v {
                Val::Old(u) => map_use(u, Some(site)),
                Val::New(y, k) => nmap.get(&(y, k)).copied(),
            }
        };
        // Switch tables of the kept switches, their targets renumbered.
        let mut tables: BTreeMap<dexrs_ir::SwitchId, dexrs_ir::SwitchId> = BTreeMap::new();
        for (bi, blk) in ir.blocks.iter().enumerate() {
            if !plan.reachable.get(bi).copied().unwrap_or(false)
                || self.taken.get(bi).copied().flatten().is_some()
            {
                continue;
            }
            if let Terminator::Switch { table, .. } = blk.term {
                if tables.contains_key(&table) {
                    continue;
                }
                let t = ir.switch_table(table).ok_or(fail("switch table"))?;
                let mut cases = t.cases.clone();
                for c in &mut cases {
                    c.target = block(c.target).ok_or(fail("switch target"))?;
                }
                let id = b.add_switch_table(SwitchTable { cases });
                tables.insert(table, id);
            }
        }
        // Instructions, block by block.
        let mut phis: Vec<(BlockId, InstId, InstId)> = Vec::new();
        for (bi, blk) in ir.blocks.iter().enumerate() {
            let Some(nb) = bmap.get(bi).copied().flatten() else {
                continue;
            };
            let ob = BlockId(bi as u32);
            let mut start_done = false;
            let starts = at_start.get(&ob).cloned().unwrap_or_default();
            for &i in &blk.insts {
                let inst = ir.inst(i).ok_or(fail("instruction"))?;
                if !start_done && !inst.op.is_phi() && !inst.op.is_exception() {
                    for &v in &starts {
                        self.materialise(&mut b, nb, v, &cmap, string_hint, class_hint)?;
                    }
                    start_done = true;
                }
                if kept(i) && self.rewrites.contains_key(&i) {
                    let r = self.rewrites.get(&i).ok_or(fail("rewrite"))?;
                    let on = emitted.get(&i).ok_or(fail("rewrite"))?;
                    for (k, e) in r.emits.iter().enumerate() {
                        if !on.get(k).copied().unwrap_or(false) {
                            continue;
                        }
                        let kk = u16::try_from(k).map_err(|_| fail("emit"))?;
                        let dst = nmap.get(&(i, kk)).copied();
                        let op = match &e.op {
                            EmitOp::Invoke { kind, callee, args } => {
                                let mapped: Vec<ValueId> = args
                                    .iter()
                                    .map(|&a| map_val(a, i))
                                    .collect::<Option<_>>()
                                    .ok_or(fail("emit operand"))?;
                                let args = b.operands(&mapped);
                                let target = match callee {
                                    Callee::Method(m) => dexrs_ir::InvokeTarget::Method(*m),
                                    Callee::Extern(x) => {
                                        dexrs_ir::InvokeTarget::Extern(b.add_extern(x.clone()))
                                    }
                                };
                                Op::Invoke {
                                    dst,
                                    kind: *kind,
                                    target,
                                    args,
                                }
                            }
                            EmitOp::Unary { op, src } => Op::Unary {
                                dst: dst.ok_or(fail("emit result"))?,
                                op: *op,
                                src: map_val(*src, i).ok_or(fail("emit operand"))?,
                            },
                            EmitOp::Null => Op::Const {
                                dst: dst.ok_or(fail("emit result"))?,
                                value: ConstValue::I32(0),
                            },
                            EmitOp::StaticGet { kind, field } => Op::StaticGet {
                                dst: match dst {
                                    Some(d) => d,
                                    // A read whose value nothing reads any more still reads.
                                    None => b.new_value(e.dst.ok_or(fail("emit result"))?),
                                },
                                kind: *kind,
                                field: match field {
                                    ReadField::Field(f) => dexrs_ir::FieldTarget::Field(*f),
                                    ReadField::Extern(x) => {
                                        dexrs_ir::FieldTarget::Extern(b.add_extern_field(x.clone()))
                                    }
                                },
                            },
                        };
                        b.push_inst(nb, op, inst.at);
                    }
                } else if kept(i) {
                    let mut op = inst.op;
                    let list: Vec<ValueId> = op
                        .list()
                        .map(|ops| ir.operands_of(ops).to_vec())
                        .unwrap_or_default();
                    remap_op(&mut op, |u, is_dst| {
                        if is_dst {
                            vmap.get(u.index()).copied().flatten()
                        } else {
                            map_use(u, Some(i))
                        }
                    })
                    .ok_or(fail("operand"))?;
                    if let Op::Phi { dst, .. } = op {
                        let phi = Op::Phi {
                            dst,
                            args: Operands::EMPTY,
                        };
                        let id = b.push_inst(nb, phi, inst.at);
                        phis.push((nb, id, i));
                    } else {
                        if op.list().is_some() {
                            let mapped: Vec<ValueId> = list
                                .iter()
                                .map(|&u| map_use(u, Some(i)))
                                .collect::<Option<_>>()
                                .ok_or(fail("operand"))?;
                            let ops = b.operands(&mapped);
                            set_list(&mut op, ops);
                        }
                        b.push_inst(nb, op, inst.at);
                    }
                }
                for &v in after.get(&i).map_or(&[][..], Vec::as_slice) {
                    self.materialise(&mut b, nb, v, &cmap, string_hint, class_hint)?;
                }
            }
            if !start_done {
                for &v in &starts {
                    self.materialise(&mut b, nb, v, &cmap, string_hint, class_hint)?;
                }
            }
            // The terminator.
            let term = if let Some(t) = self.taken.get(bi).copied().flatten() {
                Terminator::Goto(block(t.target).ok_or(fail("taken target"))?)
            } else {
                let mut t = blk.term;
                map_term(&mut t, |u| map_use(u, None), &block, &tables)
                    .ok_or(fail("terminator"))?;
                t
            };
            b.set_term(nb, term, blk.term_at);
            if !plan.pruned.get(bi).copied().unwrap_or(false) {
                for c in &blk.catches {
                    if self.catch_dropped(ob, c.handler) {
                        continue;
                    }
                    if let Some(h) = block(c.handler) {
                        b.add_catch(nb, c.ty, h);
                    }
                }
            }
        }
        // Phi arguments, one per remaining edge, then the phis left with one value.
        for &(nb, id, old) in &phis {
            let Some(Op::Phi { args, .. }) = ir.inst(old).map(|x| x.op) else {
                continue;
            };
            let old_args = ir.operands_of(args);
            let ob = *old_of.get(&nb).ok_or(fail("block"))?;
            let old_preds = ir.block(ob).map(|x| x.preds.clone()).unwrap_or_default();
            let new_preds: Vec<dexrs_ir::Pred> = b.preds(nb).to_vec();
            let mut mapped = Vec::with_capacity(new_preds.len());
            for p in &new_preds {
                let op = *old_of.get(&p.block).ok_or(fail("pred"))?;
                let edge = match self.taken.get(op.index()).copied().flatten() {
                    Some(t) if !p.edge.is_catch() => t.edge,
                    _ => p.edge,
                };
                let j = old_preds
                    .iter()
                    .position(|q| q.block == op && q.edge == edge)
                    .ok_or(fail("phi edge"))?;
                let a = *old_args.get(j).ok_or(fail("phi arg"))?;
                mapped.push(map_use(a, Some(old)).ok_or(fail("phi operand"))?);
            }
            b.set_phi_args(id, &mapped);
        }
        let mut forwarded = true;
        let mut rounds = 0;
        let mut done: BTreeSet<InstId> = BTreeSet::new();
        while forwarded && rounds < 64 {
            forwarded = false;
            rounds += 1;
            for &(_, id, _) in &phis {
                if done.contains(&id) {
                    continue;
                }
                let Some(Op::Phi { dst, .. }) = b.inst(id).map(|x| x.op) else {
                    continue;
                };
                let args: Vec<ValueId> = b.phi_args(id).unwrap_or(&[]).to_vec();
                let me = b.resolve(dst);
                let mut only: Option<ValueId> = None;
                let mut trivial = true;
                for a in args {
                    let a = b.resolve(a);
                    if a == me {
                        continue;
                    }
                    match only {
                        None => only = Some(a),
                        Some(o) if o == a => {}
                        Some(_) => {
                            trivial = false;
                            break;
                        }
                    }
                }
                if let (true, Some(o)) = (trivial, only) {
                    b.replace_phi(id, o);
                    done.insert(id);
                    forwarded = true;
                }
            }
        }
        // Local bindings: a folded value's move to its constant, a substituted value's to its
        // substitute when that is of the same kind (a reference or a primitive of the same
        // width), a removed value's go.
        for lb in &ir.local_bindings {
            let to = if self.folds.contains_key(&lb.value) && plan.materialised.contains(&lb.value)
            {
                cmap.get(&lb.value).copied()
            } else if self.subst.contains_key(&lb.value) {
                map_use(lb.value, None).filter(|&v| {
                    let old = ir.value(lb.value).map(|x| x.hint);
                    let new = b.hint(v);
                    matches!((old, new), (Some(o), Some(n)) if same_kind(s, o, n))
                })
            } else {
                vmap.get(lb.value.index()).copied().flatten()
            };
            if let Some(v) = to {
                b.bind_local(lb.local, v, lb.at);
            }
        }
        b.set_locals_ended(ir.locals_ended);
        b.finish().map_err(|_| fail("rebuild"))
    }

    /// Rebuilds the method as a single entry block returning constant `value` (whole-method
    /// pure constant-return folding).
    pub(super) fn rebuild_const_return(
        &self,
        value: &WireValue,
        at: CodeUnit,
    ) -> EvalResult<MethodIr> {
        let ir = self.ir;
        let s = self.cx.program.symbols();
        let fail = |what: &'static str| Refusal::new(Reason::Unmodelled, what);
        let mut b = IrBuilder::new(ir.method, ir.meta.clone());
        let start = ir.block(ir.entry).map_or(CodeUnit(0), |blk| blk.start);
        let entry = b.new_block(start);
        b.set_entry(entry);
        let mut pmap: BTreeMap<ValueId, ValueId> = BTreeMap::new();
        for &p in &ir.params {
            let hint = ir.value(p).map_or(TypeHint::Ref, |v| v.hint);
            pmap.insert(p, b.new_param(hint));
        }
        let string_hint = s.lookup_type(STRING).map_or(TypeHint::Ref, TypeHint::Exact);
        let class_hint = s.lookup_type(CLASS).map_or(TypeHint::Ref, TypeHint::Exact);
        let hint = match value {
            WireValue::Int(_)
            | WireValue::Char(_)
            | WireValue::Byte(_)
            | WireValue::Short(_)
            | WireValue::Boolean(_)
            | WireValue::Float(_) => TypeHint::Int32,
            WireValue::Long(_) | WireValue::Double(_) => TypeHint::Wide,
            WireValue::Null(_) => TypeHint::Null,
            WireValue::String(_) => string_hint,
            WireValue::Class(_) => class_hint,
            _ => return Err(fail("const return value")),
        };
        let dst = b.new_value(hint);
        self.push_constant(&mut b, entry, value, dst, at, string_hint, class_hint)?;
        b.set_term(entry, Terminator::Return(Some(dst)), Some(at));
        for lb in &ir.local_bindings {
            if let Some(&np) = pmap.get(&lb.value) {
                b.bind_local(lb.local, np, lb.at);
            }
        }
        b.set_locals_ended(ir.locals_ended);
        b.finish().map_err(|_| fail("rebuild"))
    }

    /// The hint of every handler `Exception` whose catch edges the plan changed, as the
    /// remaining edges call for (`docs/IR.md` §2).
    fn exception_hints(&self, plan: &Plan) -> BTreeMap<InstId, TypeHint> {
        let ir = self.ir;
        let mut out = BTreeMap::new();
        for (bi, blk) in ir.blocks.iter().enumerate() {
            if !plan.reachable.get(bi).copied().unwrap_or(false) {
                continue;
            }
            let Some(&exc) = blk
                .insts
                .iter()
                .find(|&&i| ir.inst(i).is_some_and(|x| x.op.is_exception()))
            else {
                continue;
            };
            let all: Vec<Option<dexrs_model::TypeId>> = blk
                .preds
                .iter()
                .filter_map(|p| match p.edge {
                    EdgeKind::Catch(t) => Some(t),
                    _ => None,
                })
                .collect();
            let remaining: Vec<Option<dexrs_model::TypeId>> = blk
                .preds
                .iter()
                .filter(|p| self.edge_kept(p.block, p.edge, BlockId(bi as u32), plan))
                .filter_map(|p| match p.edge {
                    EdgeKind::Catch(t) => Some(t),
                    _ => None,
                })
                .collect();
            if remaining.len() == all.len() || remaining.is_empty() {
                continue;
            }
            let first = remaining.first().copied().flatten();
            let single = remaining.iter().all(|t| *t == first);
            let hint = match (single, first) {
                (false, _) => TypeHint::Ref,
                (true, Some(t)) => TypeHint::Exact(t),
                (true, None) => TypeHint::Exact(self.cx.program.throwable_type()),
            };
            out.insert(exc, hint);
        }
        out
    }

    /// Pushes the constant of folded value `v` (its value `cmap[v]`) into block `nb`.
    fn materialise(
        &self,
        b: &mut IrBuilder,
        nb: BlockId,
        v: ValueId,
        cmap: &BTreeMap<ValueId, ValueId>,
        string_hint: TypeHint,
        class_hint: TypeHint,
    ) -> EvalResult<()> {
        let (Some(f), Some(&dst)) = (self.folds.get(&v), cmap.get(&v)) else {
            return Ok(());
        };
        self.push_constant(b, nb, &f.value, dst, f.at, string_hint, class_hint)
    }

    /// Pushes constant `w` as the definition of `dst` into block `nb`, at `at`.
    #[allow(clippy::too_many_arguments, reason = "one constant's facts")]
    fn push_constant(
        &self,
        b: &mut IrBuilder,
        nb: BlockId,
        w: &WireValue,
        dst: ValueId,
        at: CodeUnit,
        string_hint: TypeHint,
        class_hint: TypeHint,
    ) -> EvalResult<()> {
        let s = self.cx.program.symbols();
        let fail = |what: &'static str| Refusal::new(Reason::Unrepresentable, what);
        let value = match w {
            WireValue::Int(x) => ConstValue::I32(*x),
            WireValue::Char(x) => ConstValue::I32(i32::from(*x)),
            WireValue::Byte(x) => ConstValue::I32(i32::from(*x)),
            WireValue::Short(x) => ConstValue::I32(i32::from(*x)),
            WireValue::Boolean(x) => ConstValue::I32(i32::from(*x)),
            WireValue::Float(x) => ConstValue::I32(*x as i32),
            WireValue::Long(x) => ConstValue::I64(*x),
            WireValue::Double(x) => ConstValue::I64(*x as i64),
            WireValue::Null(_) => ConstValue::I32(0),
            WireValue::String(units) => ConstValue::Text(b.add_text(units.clone())),
            WireValue::Class(d) => ConstValue::Class(s.lookup_type(d).ok_or(fail("class"))?),
            WireValue::Array(a) => {
                let ty = s.lookup_type(&a.descriptor()).ok_or(fail("array type"))?;
                match a {
                    WireArray::Ref { items, .. } => {
                        let mut elems = Vec::with_capacity(items.len());
                        for item in items {
                            let hint = match item {
                                WireValue::String(_) => string_hint,
                                WireValue::Class(_) => class_hint,
                                WireValue::Null(_) => TypeHint::Null,
                                WireValue::Array(inner) => s
                                    .lookup_type(&inner.descriptor())
                                    .map_or(TypeHint::Ref, TypeHint::Exact),
                                _ => return Err(fail("array element")),
                            };
                            let e = b.new_value(hint);
                            self.push_constant(b, nb, item, e, at, string_hint, class_hint)?;
                            elems.push(e);
                        }
                        let ops = b.operands(&elems);
                        b.push_inst(
                            nb,
                            Op::FilledNewArray {
                                dst: Some(dst),
                                ty,
                                elems: ops,
                            },
                            at,
                        );
                    }
                    prim => {
                        let n = i32::try_from(prim.len()).map_err(|_| fail("array length"))?;
                        let len = b.new_value(TypeHint::Int32);
                        b.push_inst(
                            nb,
                            Op::Const {
                                dst: len,
                                value: ConstValue::I32(n),
                            },
                            at,
                        );
                        b.push_inst(nb, Op::NewArray { dst, ty, len }, at);
                        if n > 0 {
                            let data = array_data(prim);
                            let id = b.add_array_data(data);
                            b.push_inst(
                                nb,
                                Op::FillArrayData {
                                    array: dst,
                                    data: id,
                                },
                                at,
                            );
                        }
                    }
                }
                return Ok(());
            }
            WireValue::Unknown { .. } | WireValue::Object { .. } => return Err(fail("value")),
        };
        b.push_inst(nb, Op::Const { dst, value }, at);
        Ok(())
    }
}

/// The payload of a primitive array constant, little-endian.
fn array_data(a: &WireArray) -> ArrayData {
    let (width, data): (u16, Vec<u8>) = match a {
        WireArray::Boolean(v) => (1, v.iter().map(|&x| u8::from(x)).collect()),
        WireArray::Byte(v) => (1, v.iter().map(|&x| x as u8).collect()),
        WireArray::Char(v) => (2, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Short(v) => (2, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Int(v) => (4, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Float(v) => (4, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Long(v) => (8, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Double(v) => (8, v.iter().flat_map(|x| x.to_le_bytes()).collect()),
        WireArray::Ref { .. } => (4, Vec::new()),
    };
    ArrayData {
        element_width: width,
        data,
    }
}

/// Rewrites the defined value (`f(v, true)`) and every fixed operand (`f(v, false)`) of `op`;
/// `None` when one has no new value. Pool operands are rewritten by the caller.
pub(super) fn remap_op(
    op: &mut Op,
    mut f: impl FnMut(ValueId, bool) -> Option<ValueId>,
) -> Option<()> {
    let mut d = |v: &mut ValueId| -> Option<()> {
        *v = f(*v, true)?;
        Some(())
    };
    // Destinations first: `f` with `true` maps them.
    match op {
        Op::Const { dst, .. }
        | Op::Phi { dst, .. }
        | Op::Exception { dst }
        | Op::NewInstance { dst, .. }
        | Op::StaticGet { dst, .. }
        | Op::Unary { dst, .. }
        | Op::Binary { dst, .. }
        | Op::Compare { dst, .. }
        | Op::InstanceOf { dst, .. }
        | Op::CheckCast { dst, .. }
        | Op::ArrayLength { dst, .. }
        | Op::NewArray { dst, .. }
        | Op::ArrayGet { dst, .. }
        | Op::InstanceGet { dst, .. } => d(dst)?,
        Op::FilledNewArray { dst, .. } | Op::Invoke { dst, .. } => {
            if let Some(x) = dst {
                // A result nobody reads any more maps to nothing; the caller drops it.
                match f(*x, true) {
                    Some(n) => *x = n,
                    None => *dst = None,
                }
            }
        }
        Op::FillArrayData { .. }
        | Op::ArrayPut { .. }
        | Op::InstancePut { .. }
        | Op::StaticPut { .. }
        | Op::MonitorEnter { .. }
        | Op::MonitorExit { .. } => {}
    }
    let mut u = |v: &mut ValueId| -> Option<()> {
        *v = f(*v, false)?;
        Some(())
    };
    match op {
        Op::Unary { src, .. } => u(src)?,
        Op::Binary { lhs, rhs, .. } | Op::Compare { lhs, rhs, .. } => {
            u(lhs)?;
            u(rhs)?;
        }
        Op::InstanceOf { obj, .. }
        | Op::CheckCast { obj, .. }
        | Op::InstanceGet { obj, .. }
        | Op::MonitorEnter { obj }
        | Op::MonitorExit { obj } => u(obj)?,
        Op::ArrayLength { array, .. } | Op::FillArrayData { array, .. } => u(array)?,
        Op::NewArray { len, .. } => u(len)?,
        Op::ArrayGet { array, index, .. } => {
            u(array)?;
            u(index)?;
        }
        Op::ArrayPut {
            array,
            index,
            value,
            ..
        } => {
            u(array)?;
            u(index)?;
            u(value)?;
        }
        Op::InstancePut { obj, value, .. } => {
            u(obj)?;
            u(value)?;
        }
        Op::StaticPut { value, .. } => u(value)?,
        Op::Const { .. }
        | Op::Phi { .. }
        | Op::Exception { .. }
        | Op::NewInstance { .. }
        | Op::FilledNewArray { .. }
        | Op::StaticGet { .. }
        | Op::Invoke { .. } => {}
    }
    Some(())
}

/// Points the pool operands of `op` at `ops`.
pub(super) fn set_list(op: &mut Op, ops: Operands) {
    match op {
        Op::Phi { args, .. } | Op::Invoke { args, .. } => *args = ops,
        Op::FilledNewArray { elems, .. } => *elems = ops,
        _ => {}
    }
}

/// Rewrites the values and blocks of terminator `t`; `None` when one has no new id.
pub(super) fn map_term(
    t: &mut Terminator,
    mut f: impl FnMut(ValueId) -> Option<ValueId>,
    block: &dyn Fn(BlockId) -> Option<BlockId>,
    tables: &BTreeMap<dexrs_ir::SwitchId, dexrs_ir::SwitchId>,
) -> Option<()> {
    match t {
        Terminator::Goto(b) => *b = block(*b)?,
        Terminator::If {
            lhs,
            rhs,
            then_,
            else_,
            ..
        } => {
            *lhs = f(*lhs)?;
            if let Some(r) = rhs {
                *r = f(*r)?;
            }
            *then_ = block(*then_)?;
            *else_ = block(*else_)?;
        }
        Terminator::Switch {
            key,
            table,
            default,
        } => {
            *key = f(*key)?;
            *table = *tables.get(table)?;
            *default = block(*default)?;
        }
        Terminator::Return(Some(v)) | Terminator::Throw(v) => *v = f(*v)?,
        Terminator::Return(None) | Terminator::Unreachable => {}
    }
    Some(())
}

/// Whether values of hints `a` and `b` are of the same kind for a local binding: both
/// references, or both primitives of the same width.
fn same_kind(s: &dexrs_model::Symbols, a: TypeHint, b: TypeHint) -> bool {
    use dexrs_model::Prim;
    let prim = |p: Prim| match p {
        Prim::Long | Prim::Double => Some(2u8),
        Prim::Void => None,
        _ => Some(1),
    };
    let kind = |h: TypeHint| match h {
        TypeHint::Exact(t) => match s.prim(t) {
            Some(p) => prim(p),
            None => Some(0),
        },
        TypeHint::Ref | TypeHint::Null => Some(0),
        TypeHint::Wide => Some(2),
        TypeHint::Prim(p) => prim(p),
        TypeHint::Int32 => Some(1),
        TypeHint::Unknown => None,
    };
    kind(a).is_some_and(|k| Some(k) == kind(b))
}
