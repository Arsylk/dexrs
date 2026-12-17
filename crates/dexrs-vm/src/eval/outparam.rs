//! Out-param decoders (`docs/DEOBF.md` §10.1): the single writer call of a fresh `new T[n]`
//! evaluated on that array, and what it stored there.
//!
//! The shape is the plugin's (`ObjectEvaluator.outParamWriter:351`): `out` is a fresh array of
//! a reference type whose every use is one static call or an `aget`, the call preceding every
//! read. The stage passes `out` as a writable local array of `n` nulls; the evaluator runs the
//! call as [`Evaluator::call`] does and reads `out` back. Every store an evaluation makes
//! outside the objects it allocated refuses (§5.3), except the junk and parity statics it skips
//! (§4.8, `Effects::stores`) and the writable arguments it writes (`Effects::written_args`), so a
//! completed call with neither, but `out`, stored nothing else: the proof §10.1 asks before the
//! call and its array are removed (§7.2).

use std::collections::HashMap;

use dexrs_ir::Fuel;
use dexrs_plugin::WireValue;

use super::{CallOutcome, Evaluator, MEMO_LIMIT, RootCall, helper};
use crate::refusal::{EvalResult, Reason, Refusal};
use crate::value::{ArrData, EvalValue, Exported, Obj, ObjId, Origin};

/// What an out-param writer call stored ([`Evaluator::call_out_param`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutParamOutcome {
    /// What [`Evaluator::call`] gives for the call (its `range` is always `None`).
    pub outcome: CallOutcome,
    /// Each element of `out` after the call in the value form (typed by its run-time class):
    /// `None` for an element with no value form (a scratch object, a builder, a helper object)
    /// and for an array element that is not fresh (an argument's, a table's, one the program
    /// holds) or that shares an array with another element, with `out` itself, another
    /// argument or the returned value (two literals would not alias, §6.4); empty when the
    /// call did not complete. An array element is one object: the caller may fold it only at
    /// a single read of its slot that runs once per run of the call
    /// (`.orchestration/plugins/reports/eval5-api.md` §(c)).
    pub stored: Vec<Option<WireValue>>,
    /// Whether the call completed and stored nothing but into `out`: no junk or parity static
    /// (`!effects.stores`) and no other argument array written (`effects.written_args` holds
    /// nothing but `out`).
    pub only_out: bool,
}

impl Evaluator<'_, '_> {
    /// Evaluates `call`, an out-param writer, as [`call`](Self::call) does, and reads back
    /// argument `out` (by position, the receiver first): a fresh array of a reference type the
    /// caller passes as `CallArg::array(<n nulls>, true)`.
    ///
    /// Fuel: the call's own, then one unit per element of `out`, per object and reference
    /// the aliasing walk visits (linear in what the call built), and per array element and
    /// string code unit exported. Memoised by `(call, out)`: a hit charges what the miss did.
    /// A call that uses a `java.lang.Math` transcendental result (§3.4) is refused
    /// ([`Reason::Platform`]): the three evaluations that rule needs compare results, not what
    /// a writer stored.
    pub fn call_out_param(
        &mut self,
        call: &RootCall,
        out: u16,
        fuel: &mut Fuel,
    ) -> OutParamOutcome {
        let key = (call.clone(), out);
        if let Some(hit) = self.out_memo.get(&key) {
            let hit = hit.clone();
            if fuel.consume(hit.outcome.fuel).is_err() {
                return OutParamOutcome {
                    outcome: CallOutcome {
                        result: Err(Refusal::budget()),
                        effects: super::Effects::default(),
                        fuel: hit.outcome.fuel,
                        range: None,
                    },
                    stored: Vec::new(),
                    only_out: false,
                };
            }
            return hit;
        }
        let start = fuel.remaining();
        self.fuel = *fuel;
        self.out_slot = Some(out);
        self.out_value = None;
        self.out_visible.clear();
        let (mut result, effects) = self.root_run(call, helper::Ulp::Exact);
        self.out_slot = None;
        let value = self.out_value.take();
        let visible = std::mem::take(&mut self.out_visible);
        if result.is_ok() && self.helper.transcendentals > 0 {
            result = Err(Refusal::new(
                Reason::Platform,
                "java.lang.Math transcendental in an out-param writer",
            ));
        }
        let mut stored = Vec::new();
        if result.is_ok() {
            match value.map(|v| self.read_out(&v, &visible)) {
                Some(Ok(s)) => stored = s,
                Some(Err(r)) => result = Err(r),
                None => result = Err(Refusal::new(Reason::Unmodelled, "out-param argument")),
            }
        }
        *fuel = self.fuel;
        let only_out =
            result.is_ok() && !effects.stores && effects.written_args.iter().all(|&k| k == out);
        let done = OutParamOutcome {
            outcome: CallOutcome {
                result,
                effects,
                fuel: start - fuel.remaining(),
                range: None,
            },
            stored,
            only_out,
        };
        let memoise = !matches!(
            &done.outcome.result,
            Err(r) if matches!(r.reason, Reason::Budget | Reason::HelperFailure)
        );
        if memoise {
            let units = call
                .args
                .iter()
                .map(|a| crate::value::wire_units(&a.value))
                .chain(done.stored.iter().flatten().map(crate::value::wire_units))
                .fold(0usize, usize::saturating_add);
            if let Some(total) = self
                .memo_units
                .checked_add(units)
                .filter(|&t| t <= MEMO_LIMIT)
            {
                self.memo_units = total;
                self.out_memo.insert(key, done.clone());
            }
        }
        done
    }

    /// The elements of out-param array `v` in the value form, charging one unit per element
    /// and per unit exported, and the aliasing walk's units ([`shared_slots`](Self::shared_slots)).
    fn read_out(
        &mut self,
        v: &EvalValue,
        visible: &[EvalValue],
    ) -> EvalResult<Vec<Option<WireValue>>> {
        let items: Vec<EvalValue> = match self.heap.array_of(v)? {
            Some(a) => match &a.data {
                ArrData::L(items) => items.clone(),
                _ => return Err(Refusal::new(Reason::Unmodelled, "out-param of primitives")),
            },
            None => return Err(Refusal::new(Reason::Unmodelled, "out-param argument")),
        };
        self.charge(items.len() as u64)?;
        let unfoldable = self.shared_slots(v, &items, visible)?;
        let mut out = Vec::with_capacity(items.len());
        for (k, item) in items.iter().enumerate() {
            if item.is_null() {
                out.push(Some(WireValue::Null(self.component_of(v))));
                continue;
            }
            let is_array = matches!(item, EvalValue::Ref(id) if matches!(self.heap.get(*id), Some(Obj::Array(_))));
            if is_array && unfoldable.get(k).copied().unwrap_or(true) {
                out.push(None);
                continue;
            }
            let Some(desc) = self.heap.runtime_desc(item) else {
                out.push(None);
                continue;
            };
            let limit = usize::try_from(self.fuel.remaining()).unwrap_or(usize::MAX);
            match self.heap.export_bounded(item, &desc, limit) {
                Exported::Value(w, units) => {
                    self.charge(units as u64)?;
                    out.push(Some(w));
                }
                Exported::OverLimit if limit < crate::value::EXPORT_LIMIT => {
                    return Err(Refusal::budget());
                }
                Exported::Unrepresentable | Exported::OverLimit => out.push(None),
            }
        }
        Ok(out)
    }

    /// Per element of `out` (`items`), whether its object may not be exported as a literal of
    /// its own (§6.3, §6.4): it is, or reaches, an array the evaluation did not allocate (an
    /// argument's, a table's, one the program holds), or an object that another element of
    /// `out`, `out` itself, another argument (`visible`, with the returned value) also
    /// reaches. Such an element exported would become a literal that no longer aliases what
    /// the caller still holds (`out[0] == out[1]` would turn false).
    ///
    /// One walk over the objects the elements and `visible` reach (arrays, scratch objects,
    /// buffers; not into a table's or the program's arrays, which no evaluation writes), each
    /// visited once and charged one unit plus one per reference it holds, and one unit per
    /// repeated reference; then one charged pass back from every object found unfit to the
    /// elements that reach it. A writer that stores one large array into every slot therefore
    /// costs fuel linear in what it built, and exhausts the budget rather than the clock.
    fn shared_slots(
        &mut self,
        out: &EvalValue,
        items: &[EvalValue],
        visible: &[EvalValue],
    ) -> EvalResult<Vec<bool>> {
        /// The owner of the objects that `out` and `visible` reach.
        const VISIBLE: usize = usize::MAX;
        let mut index: HashMap<ObjId, usize> = HashMap::new();
        // Per object: who reached it first, whether it is unfit, who refers to it.
        let mut owner: Vec<usize> = Vec::new();
        let mut unfit: Vec<bool> = Vec::new();
        let mut parents: Vec<Vec<usize>> = Vec::new();
        let mut work: Vec<(ObjId, Option<usize>, usize, bool)> = Vec::new();
        if let EvalValue::Ref(id) = out {
            // `out` itself: reachable from the caller; its elements are the slots below.
            work.push((*id, None, VISIBLE, false));
        }
        for v in visible {
            if let EvalValue::Ref(id) = v {
                work.push((*id, None, VISIBLE, true));
            }
        }
        let mut roots: Vec<Option<ObjId>> = Vec::with_capacity(items.len());
        let mut pending = items.iter().enumerate();
        loop {
            let Some((id, parent, who, descend)) = work.pop() else {
                // The next slot, once everything before it was walked.
                match pending.next() {
                    Some((k, EvalValue::Ref(id))) => {
                        roots.push(Some(*id));
                        work.push((*id, None, k, true));
                        continue;
                    }
                    Some(_) => {
                        roots.push(None);
                        continue;
                    }
                    None => break,
                }
            };
            self.charge(1)?;
            if let Some(&n) = index.get(&id) {
                if let Some(p) = parent {
                    if let Some(list) = parents.get_mut(n) {
                        list.push(p);
                    }
                }
                if owner.get(n).copied() != Some(who) {
                    if let Some(u) = unfit.get_mut(n) {
                        *u = true;
                    }
                }
                continue;
            }
            let Some(obj) = self.heap.get(id) else {
                continue;
            };
            let (bad, children): (bool, Vec<ObjId>) = match obj {
                Obj::Array(a) => {
                    let foreign = !matches!(a.origin, Origin::Fresh);
                    // A table's, the program's or a read-only argument's array: no
                    // evaluation writes it, so it holds no array the evaluation allocated.
                    let opaque = !a.origin.writable();
                    let children = match &a.data {
                        ArrData::L(xs) if descend && !opaque => xs
                            .iter()
                            .filter_map(|x| match x {
                                EvalValue::Ref(i) => Some(*i),
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    (foreign, children)
                }
                Obj::Scratch(o) if descend => (
                    false,
                    o.fields
                        .values()
                        .filter_map(|x| match x {
                            EvalValue::Ref(i) => Some(*i),
                            _ => None,
                        })
                        .collect(),
                ),
                Obj::Scratch(_) => (false, Vec::new()),
                Obj::ByteBuffer { array }
                | Obj::CharView { array, .. }
                | Obj::NumView { array, .. } => {
                    (false, if descend { vec![*array] } else { Vec::new() })
                }
                // Strings and the other objects hold no array; a string's identity is
                // §6.4's in-method rule.
                _ => continue,
            };
            self.charge(children.len() as u64)?;
            let n = owner.len();
            index.insert(id, n);
            owner.push(who);
            unfit.push(bad);
            parents.push(parent.into_iter().collect());
            // In reverse, so that the first child is visited first.
            work.extend(children.into_iter().rev().map(|c| (c, Some(n), who, true)));
        }
        // Back from every unfit object to everything that reaches it.
        let mut marked = vec![false; owner.len()];
        let mut back: Vec<usize> = (0..owner.len())
            .filter(|&n| unfit.get(n).copied().unwrap_or(false))
            .collect();
        while let Some(n) = back.pop() {
            let Some(m) = marked.get_mut(n) else {
                continue;
            };
            if *m {
                continue;
            }
            *m = true;
            self.charge(1)?;
            if let Some(list) = parents.get(n) {
                back.extend(list.iter().copied());
            }
        }
        Ok(roots
            .iter()
            .map(|r| {
                r.and_then(|id| index.get(&id))
                    .is_some_and(|&n| marked.get(n).copied().unwrap_or(true))
            })
            .collect())
    }

    /// The component type of the reference array `v` (`Ljava/lang/Object;` when unknown).
    fn component_of(&self, v: &EvalValue) -> Box<str> {
        match v {
            EvalValue::Ref(id) => match self.heap.get(*id) {
                Some(Obj::Array(a)) => {
                    a.ty.strip_prefix('[')
                        .unwrap_or("Ljava/lang/Object;")
                        .into()
                }
                _ => "Ljava/lang/Object;".into(),
            },
            _ => "Ljava/lang/Object;".into(),
        }
    }
}
