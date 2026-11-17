//! Out-param decoders (`docs/DEOBF.md` §10.1): `aget(out, k)` folds to what the single writer
//! call stores into `out[k]`, and the out-param-calls sweep of §7.3 removes the call with its
//! `new T[n]` once nothing reads `out` and the evaluator proved the call stores nothing else.
//!
//! The shape is the plugin's (`ObjectEvaluator.outParamWriter:351`): `out` is a fresh
//! `new T[n]` of a reference type with a constant length; every use of it is one static call
//! (the writer, which takes it once) or an `aget`; the call dominates every `aget` (through its
//! normal completion, §7.1). The writer is evaluated once per `clean` call by
//! [`Evaluator::call_out_param`](crate::Evaluator::call_out_param) on a fresh array of `n`
//! nulls, with the call's other operands as a root call's (constants, opaque values, local
//! arrays §5.5 knows); the value needs no printable check. A writer the evaluator refuses
//! leaves the read to the replay of §5.4, as before plugin run P5.
//!
//! The call and its `new T[n]` go only when (§10.1, §7.3's row, `removeDeadOutParamCalls:419`):
//! the evaluator proved the call completes and stores nothing but into `out`
//! (`OutParamOutcome::only_out`: no junk or parity static skipped, no other argument array
//! written; every other store refuses during evaluation, §5.3), so a decoder that updates a
//! counter static stays as a call (§7.2); no read of `out` remains (each `aget` folded and
//! went by the dead-pure sweep); no other array argument is used after the call (§5.5); and
//! §7.1 (b) and (c) hold for the evaluated path (API levels, opaque receivers proven non-null,
//! every class initialisation it starts guaranteed at the call). The other arguments' own
//! instructions are judged by their own rules: in SSA form, removing the call skips none of
//! them.

use dexrs_ir::{Fuel, InstId, InvokeKind, InvokeTarget, Op, ValueId};
use dexrs_plugin::{FoldKind, FoldRoot, WireArray, WireValue};

use super::types::{is_reference, method_types, retype};
use super::{Anchor, Cleaner, Known, UseSite};
use crate::Effects;
use crate::eval::{CallArg, RootCall};
use crate::refusal::{EvalResult, Reason, Refusal};

/// The longest out array §10.1's shape takes: the decoders it models fill a few slots, and
/// the writer's evaluation copies the fresh array into the evaluator, so its cost grows with
/// the length. A longer one is left to the replay of §5.4.
pub(crate) const MAX_OUT_LEN: usize = 4096;

/// What the evaluation of one out-param writer call gave.
#[derive(Clone, Debug)]
pub(crate) struct OutWriter {
    /// The out array (`new T[n]`) and its allocation.
    pub out: ValueId,
    /// The allocation of `out`.
    pub alloc: InstId,
    /// What the call stored in each element of `out`, `None` where it has no value form.
    pub stored: Vec<Option<WireValue>>,
    /// Whether the call stored nothing but into `out`.
    pub only_out: bool,
    /// The evaluated path's effects (§7.1 (b), (c)).
    pub effects: Effects,
    /// The opaque values the path used as receivers.
    pub receivers: Vec<ValueId>,
    /// The other array operands of the call.
    pub arrays: Vec<ValueId>,
    /// The fold root (the writer call, §12.2).
    pub root: FoldRoot,
    /// The device ranges the call's arguments rest on (§11.1), which every fold of what it
    /// stored rests on too.
    pub taint: Option<crate::jdk::ranges::RangeSources>,
}

impl Cleaner<'_, '_> {
    /// Whether writer call `x` may go with its out array (the out-param-calls sweep): the
    /// removal, the call's `new T[n]` with it and the framework classes whose initialisation
    /// the removal rests on (§4.1); `None` when it stays.
    pub(super) fn out_param_removable(
        &self,
        x: InstId,
        counts: &[u32],
        plan: &super::sweep::Plan,
        inits: &mut Option<super::sweep::InitIndex>,
    ) -> Option<(Vec<InstId>, Vec<dexrs_model::TypeId>)> {
        let w = self.out_writers.get(&x)?.as_ref()?;
        if !w.only_out {
            return None;
        }
        if let Some(Op::Invoke { dst: Some(d), .. }) = self.ir.inst(x).map(|i| i.op) {
            if counts.get(d.index()).copied().unwrap_or(1) > 0 {
                return None;
            }
        }
        // No read of `out` remains but the call's own.
        if counts.get(w.out.index()).copied().unwrap_or(2) != 1
            || plan.removed.get(w.alloc.index()).copied().unwrap_or(true)
        {
            return None;
        }
        let e = &w.effects;
        if e.api_unknown || u32::from(e.max_api) > self.cx.opts.min_sdk {
            return None;
        }
        if !w.receivers.iter().all(|&r| self.non_null(r)) {
            return None;
        }
        let others: std::collections::BTreeSet<ValueId> = w.arrays.iter().copied().collect();
        if !others.is_empty() && self.used_after(&others, x, Some(&plan.removed)) {
            return None;
        }
        let mut assumed = Vec::new();
        for &c in &e.inits {
            if self.init_ok(c, x, inits)? {
                assumed.push(c);
            }
        }
        Some((vec![w.alloc], assumed))
    }

    /// Folds `aget` `i` (result `dst` of type `desc`, array `array`, index `k`) when `array` is
    /// an out-param decoder's `out` (§10.1): `Ok(true)` when the rule decided the read (folded
    /// or refused), `Ok(false)` when the read is no such shape or the writer was refused, so
    /// that the replay of §5.4 may try it.
    pub(super) fn out_param_read(
        &mut self,
        i: InstId,
        dst: ValueId,
        array: ValueId,
        k: Option<i32>,
        desc: &str,
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        // The shape is decided once per array: its allocation dominates every read of it, so
        // what the shape reads (the length's constant, the uses) is settled at the first read.
        let shape = if let Some(&s) = self.out_shapes.get(&array) {
            s
        } else {
            let s = self.out_param_shape(array);
            if s.is_some() {
                let sole = self.sole_slot_reads(array);
                self.out_sole_reads.extend(sole);
            }
            self.out_shapes.insert(array, s);
            s
        };
        let Some(call) = shape else {
            return Ok(false);
        };
        if !self.out_writers.contains_key(&call) {
            let w = self.evaluate_writer(call, array, fuel)?;
            self.out_writers.insert(call, w);
        }
        let Some(Some(w)) = self.out_writers.get(&call) else {
            return Ok(false);
        };
        let Some(k) = k else {
            return Ok(true);
        };
        let Some(value) = usize::try_from(k)
            .ok()
            .and_then(|k| w.stored.get(k))
            .cloned()
            .flatten()
        else {
            return Ok(true);
        };
        let root = w.root.clone();
        if let Some(t) = w.taint {
            self.add_pending(t);
        }
        let at = self.ir.inst(i).map_or(dexrs_model::CodeUnit(0), |x| x.at);
        let value = retype(&value, desc);
        // An array the writer stored is one object, which every read of its slot returns: a
        // literal folded at two reads, or at one read that runs twice per allocation, would
        // be two objects (§6.3: a folded array must not alias what the program holds, nor
        // fail to alias it). It folds only at the one read of its slot, once per `out`.
        if matches!(value, WireValue::Array(_))
            && !(self.out_sole_reads.contains(&i)
                && self
                    .def_inst(array)
                    .is_some_and(|a| self.once_per_alloc(a, i)))
        {
            self.refuse(Refusal::new(
                Reason::Unrepresentable,
                "out-param array read more than once",
            ))?;
            return Ok(true);
        }
        self.try_fold(
            dst,
            value.clone(),
            FoldKind::OutParam,
            root,
            at,
            Anchor::After(i),
            desc,
        )?;
        if super::fold::immutable_value(&value) {
            self.set_known(dst, Known::Value(value));
        }
        Ok(true)
    }

    /// The writer call of `array` when it is an out array of §10.1's shape: a `new T[n]` of
    /// a reference type with a constant length in `0..=`[`MAX_OUT_LEN`], read by nothing but
    /// one static call that takes it once and `aget`s that call dominates, the call running at
    /// most once per execution of the allocation ([`once_per_alloc`](Self::once_per_alloc)).
    fn out_param_shape(&self, array: ValueId) -> Option<InstId> {
        let alloc = self.def_inst(array)?;
        let Op::NewArray { ty, len, .. } = self.ir.inst(alloc)?.op else {
            return None;
        };
        let s = self.cx.program.symbols();
        let component = s.type_desc(ty).strip_prefix('[')?;
        if !is_reference(component) {
            return None;
        }
        // A length resting on a device range is no constant to the shape (§11.1).
        if self.taint_of(len).is_some() {
            return None;
        }
        let Some(WireValue::Int(n)) = self.value_of(len) else {
            return None;
        };
        if *n < 0 || usize::try_from(*n).ok()? > MAX_OUT_LEN.min(self.cx.opts.max_elements()) {
            return None;
        }
        let uses = self.uses.get(array.index())?;
        self.tick(uses.len() + 1);
        let mut call = None;
        let mut reads = Vec::new();
        for u in uses {
            let UseSite::Inst(x) = *u else {
                return None;
            };
            match self.ir.inst(x)?.op {
                Op::ArrayGet {
                    array: a, index, ..
                } if a == array && index != array => reads.push(x),
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(_),
                    args,
                    ..
                } => {
                    let n = self
                        .ir
                        .operands_of(args)
                        .iter()
                        .filter(|&&o| o == array)
                        .count();
                    if n != 1 || call.replace(x).is_some_and(|c| c != x) {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        let call = call?;
        if !self.once_per_alloc(alloc, call) {
            return None;
        }
        self.tick(reads.len());
        reads
            .iter()
            .all(|&r| self.flow.dominates(call, r))
            .then_some(call)
    }

    /// The `aget`s of out array `array` that are the only read of their element: their
    /// index is a constant no other `aget` of `array` has, and every other `aget` has a
    /// constant index too (an unknown one may read any element).
    fn sole_slot_reads(&self, array: ValueId) -> Vec<InstId> {
        let Some(uses) = self.uses.get(array.index()) else {
            return Vec::new();
        };
        self.tick(uses.len() + 1);
        let mut by_slot: std::collections::BTreeMap<i32, Vec<InstId>> =
            std::collections::BTreeMap::new();
        for u in uses {
            let UseSite::Inst(x) = *u else {
                return Vec::new();
            };
            let Some(Op::ArrayGet {
                array: a, index, ..
            }) = self.ir.inst(x).map(|y| y.op)
            else {
                continue;
            };
            if a != array {
                continue;
            }
            let k = self
                .def_inst(index)
                .and_then(|d| self.ir.inst(d))
                .and_then(|d| match d.op {
                    Op::Const {
                        value: dexrs_ir::ConstValue::I32(k),
                        ..
                    } => Some(k),
                    _ => None,
                });
            let Some(k) = k else {
                return Vec::new();
            };
            by_slot.entry(k).or_default().push(x);
        }
        by_slot
            .into_values()
            .filter_map(|r| match r.as_slice() {
                [one] => Some(*one),
                _ => None,
            })
            .collect()
    }

    /// Whether writer call `call` runs at most once per execution of allocation `alloc`
    /// (which dominates it): every path from the call back to itself passes through the
    /// allocation. The writer is evaluated once, on a fresh array; a second run on the array
    /// the first one wrote may read what that run stored and store something else.
    fn once_per_alloc(&self, alloc: InstId, call: InstId) -> bool {
        let (Some((ab, ai)), Some((cb, ci))) =
            (self.flow.position(alloc), self.flow.position(call))
        else {
            return false;
        };
        if !self.flow.on_cycle(cb) {
            return true;
        }
        if ab == cb {
            // A path back to the call enters its block at the top, through the allocation.
            return ai < ci;
        }
        // A search from the call's successors that never enters the allocation's block.
        let n = self.ir.blocks.len();
        let mut seen = vec![false; n];
        let mut stack: Vec<dexrs_ir::BlockId> = self
            .ir
            .block(cb)
            .map(|b| b.succs.iter().map(|s| s.block).collect())
            .unwrap_or_default();
        while let Some(b) = stack.pop() {
            if b == cb {
                return false;
            }
            if b == ab {
                continue;
            }
            let Some(slot) = seen.get_mut(b.index()) else {
                continue;
            };
            if *slot {
                continue;
            }
            *slot = true;
            if let Some(block) = self.ir.block(b) {
                self.tick(block.succs.len() + 1);
                stack.extend(block.succs.iter().map(|s| s.block));
            }
        }
        true
    }

    /// Evaluates writer call `call` on a fresh `out` array: `None` when the evaluation was
    /// refused (counted).
    fn evaluate_writer(
        &mut self,
        call: InstId,
        out: ValueId,
        fuel: &mut Fuel,
    ) -> EvalResult<Option<OutWriter>> {
        let program = self.cx.program;
        let s = program.symbols();
        let Some(inst) = self.ir.inst(call).copied() else {
            return Ok(None);
        };
        let Op::Invoke {
            kind,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            return Ok(None);
        };
        if super::program_method(program, m, kind).is_some() && !self.cx.opts.fold_helper_calls {
            return Ok(None);
        }
        let Some(sym) = s.get_method(m) else {
            return Ok(None);
        };
        let Some((params, _)) = method_types(s, m) else {
            return Ok(None);
        };
        let ops: Vec<ValueId> = self.ir.operands_of(args).to_vec();
        if ops.len() != params.len() {
            return Ok(None);
        }
        let Some(alloc) = self.def_inst(out) else {
            return Ok(None);
        };
        let Some(Op::NewArray { ty, len, .. }) = self.ir.inst(alloc).map(|x| x.op) else {
            return Ok(None);
        };
        let Some(WireValue::Int(n)) = self.value_of(len).cloned() else {
            return Ok(None);
        };
        let Some(n) = usize::try_from(n).ok().filter(|&n| n <= MAX_OUT_LEN) else {
            return Ok(None);
        };
        let array_desc = s.type_desc(ty);
        let component = array_desc.get(1..).unwrap_or("Ljava/lang/Object;");
        let mut call_args = Vec::with_capacity(ops.len());
        let mut wire = Vec::with_capacity(ops.len());
        let mut arrays = Vec::new();
        let mut slot = None;
        for (k, &a) in ops.iter().enumerate() {
            let pdesc = params.get(k).copied().unwrap_or("");
            if a == out {
                let fresh = WireValue::Array(WireArray::Ref {
                    ty: array_desc.into(),
                    items: vec![WireValue::Null(component.into()); n],
                });
                slot = u16::try_from(k).ok();
                call_args.push(CallArg::array(fresh, true));
                // The root names the out array by its type only: every fold of what the call
                // stored carries the root, and the fresh array's nulls say nothing.
                wire.push(WireValue::Unknown {
                    ty: array_desc.into(),
                    receiver: false,
                });
                continue;
            }
            if ops.get(..k).is_some_and(|e| e.contains(&a)) {
                // One object in two positions: not expressed here.
                return Ok(None);
            }
            match self.known.get(a.index()).cloned().flatten() {
                Some(Known::Value(w)) => {
                    let w = retype(&w, pdesc);
                    call_args.push(CallArg::new(w.clone()));
                    wire.push(w);
                }
                Some(Known::Table(_)) => return Ok(None),
                None => {
                    if pdesc.starts_with('[') {
                        arrays.push(a);
                        let ka = self.local_array(a, call, self.cx.opts.max_elements(), fuel);
                        if fuel.is_exhausted() {
                            return Err(Refusal::budget());
                        }
                        if let Some(ka) = ka {
                            let writable = !self.used_after(&ka.aliases, call, None);
                            call_args.push(CallArg::array(ka.value.clone(), writable));
                            wire.push(ka.value);
                            continue;
                        }
                    }
                    call_args.push(CallArg::opaque(pdesc));
                    wire.push(WireValue::Unknown {
                        ty: pdesc.into(),
                        receiver: false,
                    });
                }
            }
        }
        let Some(slot) = slot else {
            return Ok(None);
        };
        let root_call = RootCall {
            site: self.ir.method,
            kind,
            method: m,
            args: call_args,
        };
        let done = self.ev.call_out_param(&root_call, slot, fuel);
        match done.outcome.result {
            // The budget and a helper infrastructure failure stop the stage; any other
            // refusal leaves the read to the replay, which counts its own.
            Err(r) if matches!(r.reason, Reason::Budget | Reason::HelperFailure) => Err(r),
            Err(_) => Ok(None),
            Ok(_) => {
                let effects = done.outcome.effects;
                for &k in &effects.receivers {
                    if let Some(WireValue::Unknown { receiver, .. }) = wire.get_mut(usize::from(k))
                    {
                        *receiver = true;
                    }
                }
                let receivers = effects
                    .receivers
                    .iter()
                    .filter_map(|&k| ops.get(usize::from(k)).copied())
                    .collect();
                let root = FoldRoot::Call {
                    class: s.type_desc(sym.class).into(),
                    name: s.get_string(sym.name).unwrap_or("").into(),
                    descriptor: s.proto_descriptor(sym.proto).into(),
                    receiver: None,
                    args: wire,
                };
                let root = if root.check().is_ok() {
                    root
                } else {
                    FoldRoot::Other
                };
                let taint = ops
                    .iter()
                    .filter_map(|&a| self.taint_of(a))
                    .reduce(crate::jdk::ranges::RangeSources::union);
                Ok(Some(OutWriter {
                    out,
                    alloc,
                    stored: done.stored,
                    only_out: done.only_out,
                    effects,
                    receivers,
                    arrays,
                    root,
                    taint,
                }))
            }
        }
    }
}
