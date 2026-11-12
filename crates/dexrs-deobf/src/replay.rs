//! `StringBuilder` replay (`docs/DEOBF.md` §5.4): an observation of a builder in the
//! caller's IR (`sb.toString()`, `sb.length()`) folds by replaying the builder's
//! construction and its mutators on a fresh copy.
//!
//! That is faithful only when each mutator runs exactly once on every path to the observer:
//! the construction and every mutator that can execute on a path from the construction to
//! the observer dominate the observer (through their normal completion) and lie in the same
//! loops (`ObjectEvaluator.replayMutableStringBuilderObserver:763`). A builder that is passed
//! as a value, stored, compared or returned is never read as its construction; neither is
//! one merged by a phi.

use std::collections::{BTreeSet, HashMap};

use dexrs_ir::{Fuel, InstId, InvokeKind, InvokeTarget, Op, Terminator, ValueId};
use dexrs_plugin::WireValue;

use crate::eval::{Evaluator, Frame};
use crate::flow::Flow;
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::Origin;

/// The builder classes §5.4 replays.
const BUILDERS: [&str; 2] = ["Ljava/lang/StringBuilder;", "Ljava/lang/StringBuffer;"];

/// The builder members that return their receiver.
const RETURNS_THIS: [&str; 8] = [
    "append",
    "appendCodePoint",
    "insert",
    "reverse",
    "delete",
    "deleteCharAt",
    "replace",
    "repeat",
];

/// The builder members that leave the builder unchanged.
const OBSERVERS: [&str; 10] = [
    "toString",
    "length",
    "charAt",
    "indexOf",
    "lastIndexOf",
    "substring",
    "subSequence",
    "codePointAt",
    "isEmpty",
    "compareTo",
];

/// Charges `n` units of the analysis to `fuel`.
fn charge(fuel: &mut Fuel, n: usize) -> EvalResult<()> {
    fuel.consume(n as u64).map_err(Refusal::from)
}

/// Folds observer `observer` (an `invoke` on a builder of `flow`'s IR) by replaying the
/// builder (§5.4): the observer's result in the value form, typed by its return type.
/// `known` gives the caller's constant values (mutator and observer arguments). The
/// analysis of the caller's IR charges `fuel` one unit per instruction it looks at, as the
/// replay charges what it runs.
///
/// # Errors
///
/// [`Reason::Unmodelled`] when the shape is not a replayable builder (a refusal of the
/// rule above), or the refusal the replay met.
pub fn replay_builder(
    ev: &mut Evaluator<'_, '_>,
    flow: &Flow<'_>,
    observer: InstId,
    known: &dyn Fn(ValueId) -> Option<WireValue>,
    fuel: &mut Fuel,
) -> EvalResult<WireValue> {
    let ir = flow.ir();
    let symbols = ev.cx().program.symbols();
    let names = |inst: &dexrs_ir::Inst| -> Option<(String, String, String)> {
        let Op::Invoke {
            target: InvokeTarget::Method(m),
            ..
        } = inst.op
        else {
            return None;
        };
        let s = symbols.get_method(m)?;
        Some((
            symbols.type_desc(s.class).to_owned(),
            symbols.get_string(s.name)?.to_owned(),
            symbols.proto_descriptor(s.proto),
        ))
    };
    let obs = ir
        .inst(observer)
        .copied()
        .ok_or(Refusal::new(Reason::Unmodelled, "observer"))?;
    let Op::Invoke {
        args: obs_args,
        kind: InvokeKind::Virtual,
        ..
    } = obs.op
    else {
        return refuse(Reason::Unmodelled, "observer is no virtual call");
    };
    let (oc, on, od) = names(&obs).ok_or(Refusal::new(Reason::Unmodelled, "observer"))?;
    if !BUILDERS.contains(&oc.as_str()) || !OBSERVERS.contains(&on.as_str()) {
        return refuse(Reason::Unmodelled, "not a builder observer");
    }
    let recv = *ir
        .operands_of(obs_args)
        .first()
        .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
    // The construction: the receiver traced back through `this`-returning mutators.
    let mut cur = recv;
    let mut steps = 0;
    let new_inst = loop {
        steps += 1;
        if steps > 100_000 {
            return refuse(Reason::Unmodelled, "builder chain");
        }
        charge(fuel, 1)?;
        let def = ir
            .value(cur)
            .and_then(|v| v.def.inst())
            .ok_or(Refusal::new(Reason::Unmodelled, "builder definition"))?;
        let inst = ir
            .inst(def)
            .ok_or(Refusal::new(Reason::Unmodelled, "builder definition"))?;
        match inst.op {
            Op::NewInstance { ty, .. } if BUILDERS.contains(&symbols.type_desc(ty)) => break def,
            Op::Invoke { args, .. } => {
                let (c, n, _) =
                    names(inst).ok_or(Refusal::new(Reason::Unmodelled, "builder definition"))?;
                if !BUILDERS.contains(&c.as_str()) || !RETURNS_THIS.contains(&n.as_str()) {
                    return refuse(Reason::Unmodelled, "builder from another call");
                }
                cur = *ir
                    .operands_of(args)
                    .first()
                    .ok_or(Refusal::new(Reason::Unmodelled, "receiver"))?;
            }
            _ => return refuse(Reason::Unmodelled, "builder from another value"),
        }
    };
    let Some(Op::NewInstance { dst: b, .. }) = ir.inst(new_inst).map(|i| i.op) else {
        return refuse(Reason::Unmodelled, "builder definition");
    };
    // Every value that is the builder: the new instance and the results of mutators on it.
    // One pass indexes the calls by receiver (one unit of fuel per instruction), then a
    // worklist follows the `this`-returning ones.
    charge(fuel, ir.insts.len())?;
    let mut by_receiver: HashMap<ValueId, Vec<usize>> = HashMap::new();
    for (k, inst) in ir.insts.iter().enumerate() {
        if let Op::Invoke {
            dst: Some(_), args, ..
        } = inst.op
        {
            if let Some(&first) = ir.operands_of(args).first() {
                by_receiver.entry(first).or_default().push(k);
            }
        }
    }
    let mut aliases = BTreeSet::from([b]);
    let mut work = vec![b];
    while let Some(x) = work.pop() {
        for &k in by_receiver.get(&x).map_or(&[][..], Vec::as_slice) {
            let Some(inst) = ir.insts.get(k) else {
                continue;
            };
            let Op::Invoke { dst: Some(d), .. } = inst.op else {
                continue;
            };
            if aliases.contains(&d) {
                continue;
            }
            if let Some((c, n, _)) = names(inst) {
                if BUILDERS.contains(&c.as_str()) && RETURNS_THIS.contains(&n.as_str()) {
                    aliases.insert(d);
                    work.push(d);
                }
            }
        }
    }
    // Every use of the builder: a constructor, a mutator or an observer as the receiver.
    let mut init = None;
    let mut mutators: Vec<InstId> = Vec::new();
    let (nb, _) = flow
        .position(new_inst)
        .ok_or(Refusal::new(Reason::Unmodelled, "position"))?;
    let (ob, _) = flow
        .position(observer)
        .ok_or(Refusal::new(Reason::Unmodelled, "position"))?;
    charge(fuel, ir.blocks.len())?;
    let mid = flow.between(nb, ob);
    for (bi, block) in ir.blocks.iter().enumerate() {
        charge(fuel, block.insts.len() + 1)?;
        for &x in &block.insts {
            let Some(inst) = ir.inst(x) else { continue };
            if !ir.uses_of(inst).any(|u| aliases.contains(&u)) {
                continue;
            }
            let Op::Invoke { args, .. } = inst.op else {
                return refuse(Reason::Unmodelled, "builder used as a value");
            };
            let ops = ir.operands_of(args);
            if ops.iter().skip(1).any(|a| aliases.contains(a))
                || !ops.first().is_some_and(|f| aliases.contains(f))
            {
                return refuse(Reason::Unmodelled, "builder passed as an argument");
            }
            let (c, n, _) = names(inst).ok_or(Refusal::new(Reason::Unmodelled, "call"))?;
            if !BUILDERS.contains(&c.as_str())
                && c != "Ljava/lang/Object;"
                && c != "Ljava/lang/CharSequence;"
            {
                return refuse(Reason::Unmodelled, "builder passed to another call");
            }
            if n == "<init>" {
                if init.replace(x).is_some() {
                    return refuse(Reason::Unmodelled, "builder constructed twice");
                }
                continue;
            }
            if OBSERVERS.contains(&n.as_str()) || matches!(n.as_str(), "hashCode" | "equals") {
                continue;
            }
            // A mutator: it counts when it can run between the construction and the observer.
            if mid.get(bi).copied().unwrap_or(false) && flow.on_path(&mid, new_inst, observer, x) {
                mutators.push(x);
            }
        }
        match block.term {
            Terminator::Return(Some(v)) | Terminator::Throw(v) if aliases.contains(&v) => {
                return refuse(Reason::Unmodelled, "builder returned");
            }
            Terminator::If { lhs, rhs, .. }
                if aliases.contains(&lhs) || rhs.is_some_and(|r| aliases.contains(&r)) =>
            {
                return refuse(Reason::Unmodelled, "builder compared");
            }
            _ => {}
        }
    }
    let init = init.ok_or(Refusal::new(
        Reason::Unmodelled,
        "builder never constructed",
    ))?;
    // The construction and every mutator dominate the observer and share its loops.
    for &x in std::iter::once(&new_inst)
        .chain(std::iter::once(&init))
        .chain(&mutators)
    {
        let (xb, _) = flow
            .position(x)
            .ok_or(Refusal::new(Reason::Unmodelled, "position"))?;
        if !flow.dominates(x, observer) || !flow.same_loops(xb, ob) {
            return refuse(
                Reason::Unmodelled,
                "builder mutated conditionally or in a loop",
            );
        }
    }
    // Replay in dominance order.
    let mut order: Vec<InstId> = vec![new_inst, init];
    mutators.sort_by_key(|&x| {
        let (blk, i) = flow.position(x).unwrap_or((dexrs_ir::BlockId(0), 0));
        (flow.depth(blk), i)
    });
    order.extend(mutators);
    order.push(observer);
    ev.begin();
    let mut frame = Frame::new(ir);
    for &x in &order {
        let inst = ir
            .inst(x)
            .ok_or(Refusal::new(Reason::Unmodelled, "instruction"))?;
        for u in ir.uses_of(inst) {
            if frame.get(u).is_some() {
                continue;
            }
            let w = known(u).ok_or(Refusal::new(Reason::Unmodelled, "unknown mutator argument"))?;
            let v = ev.import(&w, Origin::Fresh)?;
            frame.set(u, v);
        }
        ev.step(ir, &mut frame, x, fuel)?;
    }
    let Op::Invoke { dst: Some(d), .. } = obs.op else {
        return refuse(Reason::Unmodelled, "observer result unused");
    };
    let v = frame
        .get(d)
        .cloned()
        .ok_or(Refusal::new(Reason::Unmodelled, "observer result"))?;
    let ret = od.rsplit(')').next().unwrap_or("");
    ev.export(&v, ret)
        .ok_or(Refusal::new(Reason::Unrepresentable, "observer result"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_member_lists_are_disjoint() {
        for m in RETURNS_THIS {
            assert!(!OBSERVERS.contains(&m), "{m}");
        }
    }
}
