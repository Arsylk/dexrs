//! Replaying the objects a method builds itself (`docs/DEOBF.md` §5.4, generalised).
//!
//! A value that depends on an object the method makes (`new String(bytes)` after
//! `"..".getBytes()`, `new Random(42).nextInt(1000)`, `MessageDigest.getInstance(..)` and its
//! `digest(..)`, an array a decoder fills) has no value form to pass to a root call. It folds
//! by replaying, in one evaluation, the instructions it depends on: its *slice*. That is
//! faithful only under §5.4's rule, applied to every object of the slice and not only to
//! builders: the object's creation and every use of it that can execute on a path from the
//! creation to the folded instruction are in the slice, dominate that instruction (through
//! their normal completion) and lie in the same loops, so that each runs exactly once on every
//! path, in dominance order. An object that reaches a phi, a terminator or an instruction the
//! replay cannot run on such a path is never read as its construction. The rule holds for
//! every instruction that takes an object of the slice, including one the folded value
//! depends on (`k = r.nextInt(..)` in a loop body runs once per iteration, the replay once).
//! Instructions that take no object of the slice and only compute values (arithmetic,
//! constants, calls over constants) need no such rule: in SSA form they give the same value
//! on every execution.
//!
//! Every object of a replay is one the replay itself allocated: the evaluator refuses stores
//! into anything else (§5.3), reads static tables only as read-only arrays and opaque values
//! not at all (§5.1). So the replay sees exactly the stores the original makes before the
//! folded instruction.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dexrs_ir::{Fuel, InstId, InvokeKind, Op, ValueId};
use dexrs_plugin::WireValue;

use super::types::{OBJECT, is_immutable_type, is_reference, value_desc};
use super::{CallEval, Cleaner, Known, TableRef, UseSite, program_method};
use crate::Effects;
use crate::eval::Frame;
use crate::refusal::{EvalResult, Reason, Refusal};
use crate::value::Origin;

/// The most instructions one replay runs before it is refused (a deterministic bound on the
/// analysis, on top of the fuel).
const MAX_SLICE: usize = 4096;

/// What a replay gave.
pub(super) struct Replayed {
    /// The value of the target, when it is representable.
    pub value: Option<WireValue>,
    /// What the removal rule needs to know about the folded instruction.
    pub eval: CallEval,
    /// Whether the folded instruction reads an array a call of the slice was given.
    pub out_param: bool,
    /// Whether the slice runs a reflective link (§8.1: `Method.invoke`, `Constructor`,
    /// `Field`, `Class.forName`): its fold is a reflective chain (§12.3).
    pub reflective: bool,
}

/// A value the replay does not compute: a constant, a table, or an opaque value.
enum Leaf<'a> {
    Value(WireValue),
    Table(Rc<TableRef<'a>>),
    Opaque(String),
}

/// Whether the replay can run an instruction of operation `op`.
pub(super) fn replayable(op: &Op) -> bool {
    match op {
        Op::Const { .. }
        | Op::Unary { .. }
        | Op::Binary { .. }
        | Op::Compare { .. }
        | Op::InstanceOf { .. }
        | Op::CheckCast { .. }
        | Op::ArrayLength { .. }
        | Op::NewInstance { .. }
        | Op::NewArray { .. }
        | Op::FilledNewArray { .. }
        | Op::FillArrayData { .. }
        | Op::ArrayGet { .. }
        | Op::ArrayPut { .. }
        | Op::InstanceGet { .. }
        | Op::InstancePut { .. }
        | Op::StaticGet { .. } => true,
        Op::Invoke { kind, target, .. } => {
            !matches!(kind, InvokeKind::Polymorphic | InvokeKind::Custom)
                && matches!(target, dexrs_ir::InvokeTarget::Method(_))
        }
        Op::Phi { .. }
        | Op::Exception { .. }
        | Op::StaticPut { .. }
        | Op::MonitorEnter { .. }
        | Op::MonitorExit { .. } => false,
    }
}

impl<'a> Cleaner<'a, '_> {
    /// Replays the slice of instruction `p` and reads `target` (a value `p` defines or
    /// initialises) typed by `desc`. The outer error is a fuel exhaustion; the inner one the
    /// refusal of the rule or the evaluation.
    pub(super) fn replay(
        &mut self,
        p: InstId,
        target: ValueId,
        desc: &str,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Replayed, Refusal>> {
        // The replays of one method share at most half the method's budget (a deterministic
        // bound, like the facts' per-part bounds, §1.5), so that a method with many
        // reflective or builder chains still reaches its de-indirection and sweeps; a replay
        // past the share is refused, the method is not.
        let left = self.replay_cap.saturating_sub(self.replay_spent);
        if left == 0 {
            return Ok(Err(Refusal::new(
                Reason::Size,
                "replay share of the budget",
            )));
        }
        let mut share = Fuel::new(left.min(fuel.remaining()));
        let out = self.replay_slice(p, target, desc, &mut share);
        let used = left.min(fuel.remaining()) - share.remaining();
        self.replay_spent = self.replay_spent.saturating_add(used);
        fuel.consume(used).map_err(Refusal::from)?;
        match out {
            Err(r) if r.reason == Reason::Budget && !fuel.is_exhausted() => Ok(Err(Refusal::new(
                Reason::Size,
                "replay share of the budget",
            ))),
            other => other,
        }
    }

    /// [`replay`](Self::replay) on the fuel `fuel` the method's share gives it.
    fn replay_slice(
        &mut self,
        p: InstId,
        target: ValueId,
        desc: &str,
        fuel: &mut Fuel,
    ) -> EvalResult<Result<Replayed, Refusal>> {
        let charge = |fuel: &mut Fuel, n: usize| fuel.consume(n as u64).map_err(Refusal::from);
        let ir = self.ir;
        let program = self.cx.program;
        let Some(pinst) = ir.inst(p).copied() else {
            return Ok(Err(Refusal::new(Reason::Unmodelled, "instruction")));
        };
        let Some((pb, _)) = self.flow.position(p) else {
            return Ok(Err(Refusal::new(Reason::Unmodelled, "position")));
        };
        let mut slice: BTreeSet<InstId> = BTreeSet::from([p]);
        let mut leaves: BTreeMap<ValueId, Leaf<'a>> = BTreeMap::new();
        let mut seen: BTreeSet<ValueId> = BTreeSet::new();
        let mut objects: Vec<(ValueId, InstId)> = Vec::new();
        let mut work: Vec<ValueId> = ir.uses_of(&pinst).collect();
        if let Some(d) = pinst.op.dst() {
            seen.insert(d);
        }
        let mut done = 0usize;
        loop {
            while let Some(v) = work.pop() {
                if !seen.insert(v) {
                    continue;
                }
                charge(fuel, 1)?;
                match self.known.get(v.index()).cloned().flatten() {
                    Some(Known::Value(w)) => {
                        leaves.insert(v, Leaf::Value(w));
                        continue;
                    }
                    Some(Known::Table(t)) => {
                        leaves.insert(v, Leaf::Table(t));
                        continue;
                    }
                    None => {}
                }
                let vdesc = value_desc(program, ir, v)
                    .map_or_else(|| OBJECT.to_owned(), std::borrow::Cow::into_owned);
                let def = self
                    .def_inst(v)
                    .filter(|&d| ir.inst(d).is_some_and(|x| replayable(&x.op)));
                let Some(d) = def else {
                    leaves.insert(v, Leaf::Opaque(vdesc));
                    continue;
                };
                if !slice_insert(&mut slice, d) {
                    return Ok(Err(Refusal::new(Reason::Size, "replay slice")));
                }
                let mut fresh_object = false;
                if let Some(x) = ir.inst(d) {
                    work.extend(ir.uses_of(x));
                    // An object before its constructor ran is mutable whatever its class.
                    fresh_object = matches!(x.op, Op::NewInstance { .. });
                }
                if fresh_object || (is_reference(&vdesc) && !is_immutable_type(&vdesc)) {
                    objects.push((v, d));
                }
            }
            if done == objects.len() {
                break;
            }
            while done < objects.len() {
                let Some(&(obj, c)) = objects.get(done) else {
                    break;
                };
                done += 1;
                let Some((cb, _)) = self.flow.position(c) else {
                    return Ok(Err(Refusal::new(Reason::Unmodelled, "position")));
                };
                if !self.flow.same_loops(cb, pb) {
                    return Ok(Err(Refusal::new(
                        Reason::Unmodelled,
                        "object built in another loop",
                    )));
                }
                charge(fuel, ir.blocks.len())?;
                let mid = self.flow.between(cb, pb);
                let uses = self.uses.get(obj.index()).cloned().unwrap_or_default();
                charge(fuel, uses.len())?;
                for u in uses {
                    match u {
                        UseSite::Term(b) => {
                            if mid.get(b.index()).copied().unwrap_or(false) && b != pb {
                                return Ok(Err(Refusal::new(
                                    Reason::Unmodelled,
                                    "object compared or escapes",
                                )));
                            }
                        }
                        UseSite::Inst(x) => {
                            // A use already in the slice (one the folded value depends on, such
                            // as `k = r.nextInt(..)`) is held to the rule like any other: the
                            // replay runs it once, so the original must too.
                            let in_slice = slice.contains(&x);
                            if x == p || (!in_slice && !self.flow.on_path(&mid, c, p, x)) {
                                continue;
                            }
                            let Some(xi) = ir.inst(x).copied() else {
                                continue;
                            };
                            if !replayable(&xi.op) {
                                return Ok(Err(Refusal::new(
                                    Reason::Unmodelled,
                                    "object reaches a phi or a store",
                                )));
                            }
                            let Some((xb, _)) = self.flow.position(x) else {
                                return Ok(Err(Refusal::new(Reason::Unmodelled, "position")));
                            };
                            if !self.flow.dominates(x, p) || !self.flow.same_loops(xb, pb) {
                                return Ok(Err(Refusal::new(
                                    Reason::Unmodelled,
                                    "object used conditionally or in a loop",
                                )));
                            }
                            if in_slice {
                                continue;
                            }
                            if !slice_insert(&mut slice, x) {
                                return Ok(Err(Refusal::new(Reason::Size, "replay slice")));
                            }
                            work.extend(ir.uses_of(&xi));
                            if let Some(d) = xi.op.dst() {
                                if seen.insert(d) {
                                    let ddesc = value_desc(program, ir, d).unwrap_or_default();
                                    let fresh = matches!(xi.op, Op::NewInstance { .. });
                                    if fresh || (is_reference(&ddesc) && !is_immutable_type(&ddesc))
                                    {
                                        objects.push((d, x));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // Program calls fold only with `fold-helper-calls`.
        if !self.cx.opts.fold_helper_calls
            && slice.iter().any(|&x| match ir.inst(x).map(|i| i.op) {
                Some(Op::Invoke { target, kind, .. }) => target
                    .method()
                    .is_some_and(|m| program_method(program, m, kind).is_some()),
                _ => false,
            })
        {
            return Ok(Err(Refusal::new(Reason::Unmodelled, "program call")));
        }
        // Dominance order: every instruction of the slice dominates `p`, so they lie on one
        // chain of dominators.
        let mut order: Vec<InstId> = slice.iter().copied().filter(|&x| x != p).collect();
        order.sort_by_key(|&x| {
            let (b, k) = self.flow.position(x).unwrap_or((dexrs_ir::BlockId(0), 0));
            (self.flow.depth(b), k)
        });
        for &x in &order {
            if !self.flow.dominates(x, p) {
                return Ok(Err(Refusal::new(
                    Reason::Unmodelled,
                    "slice off the dominator chain",
                )));
            }
        }
        // The replay.
        self.ev.begin();
        let mut frame = Frame::new(ir);
        let mut opaques: Vec<ValueId> = Vec::new();
        for (&v, leaf) in &leaves {
            let value = match leaf {
                Leaf::Value(w) => match self.ev.import(w, Origin::Fresh) {
                    Ok(x) => x,
                    Err(r) => return finish(r),
                },
                Leaf::Table(t) => match self.table_value(t, fuel) {
                    Ok(x) => x,
                    Err(r) => return finish(r),
                },
                Leaf::Opaque(d) => {
                    let slot = u16::try_from(opaques.len()).unwrap_or(u16::MAX);
                    opaques.push(v);
                    self.ev.opaque(d, Some(slot))
                }
            };
            frame.set(v, value);
        }
        for &x in &order {
            if let Err(r) = self.ev.step(ir, &mut frame, x, fuel) {
                return finish(r);
            }
        }
        let before: Effects = self.ev.effects().clone();
        if let Err(r) = self.ev.step(ir, &mut frame, p, fuel) {
            return finish(r);
        }
        let after = self.ev.effects().clone();
        let value = frame.get(target).and_then(|v| self.ev.export(v, desc));
        let effects = Effects {
            stores: after.stores,
            written_args: BTreeSet::new(),
            inits: after.inits.difference(&before.inits).copied().collect(),
            max_api: after.max_api,
            api_unknown: after.api_unknown,
            receivers: BTreeSet::new(),
        };
        let receivers: Vec<ValueId> = after
            .receivers
            .iter()
            .filter_map(|&k| opaques.get(usize::from(k)).copied())
            .collect();
        let objects: Vec<ValueId> = objects.iter().map(|&(v, _)| v).collect();
        let out_param = match pinst.op {
            Op::ArrayGet { array, .. } => slice.iter().any(|&x| {
                matches!(ir.inst(x).map(|i| i.op), Some(Op::Invoke { args, .. })
                    if ir.operands_of(args).contains(&array))
            }),
            _ => false,
        };
        let symbols = self.cx.program.symbols();
        let reflective = slice.iter().any(|&x| {
            let Some(Op::Invoke { target, .. }) = ir.inst(x).map(|i| i.op) else {
                return false;
            };
            target
                .method()
                .and_then(|m| symbols.get_method(m))
                .is_some_and(|sym| {
                    super::fold::reflective(
                        symbols.type_desc(sym.class),
                        symbols.get_string(sym.name).unwrap_or(""),
                    )
                })
        });
        Ok(Ok(Replayed {
            value,
            eval: CallEval {
                effects,
                writes_ok: true,
                receivers,
                objects,
                constructs: None,
            },
            out_param,
            reflective,
        }))
    }
}

impl Cleaner<'_, '_> {
    /// The evaluator value of table `t` in the current evaluation: the field's array is
    /// imported once and shared with the evaluator's own reads of the static (so that
    /// `a == TABLE` holds as in the original), and a nested array is the element of it.
    /// Importing builds the table's elements, one unit of `fuel` each.
    fn table_value(
        &mut self,
        t: &TableRef<'_>,
        fuel: &mut Fuel,
    ) -> crate::refusal::EvalResult<crate::value::EvalValue> {
        let root = if let Some(v) = self.ev.statics.get(&t.field) {
            v.clone()
        } else {
            let units = crate::value::wire_units(t.root) as u64;
            fuel.consume(units).map_err(Refusal::from)?;
            let v = self.ev.import(t.root, Origin::Static(t.field))?;
            self.ev.statics.insert(t.field, v.clone());
            v
        };
        let mut cur = root;
        for &k in &t.path {
            let arr = self
                .ev
                .heap
                .array_of(&cur)?
                .ok_or(Refusal::new(Reason::Unmodelled, "table path"))?;
            let k =
                usize::try_from(k).map_err(|_| Refusal::new(Reason::Unmodelled, "table path"))?;
            cur = arr
                .data
                .get(k)
                .ok_or(Refusal::new(Reason::Unmodelled, "table path"))?;
        }
        Ok(cur)
    }
}

/// Adds `x` to the slice, `false` past its bound.
fn slice_insert(slice: &mut BTreeSet<InstId>, x: InstId) -> bool {
    slice.insert(x);
    slice.len() <= MAX_SLICE
}

/// A refusal of the replay: the budget stops the stage, anything else refuses the fold.
fn finish(r: Refusal) -> EvalResult<Result<Replayed, Refusal>> {
    if r.reason == Reason::Budget {
        Err(r)
    } else {
        Ok(Err(r))
    }
}
