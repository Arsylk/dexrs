//! Phis that merge only zeros (`docs/TYPES.md` §3.1).
//!
//! d8 and R8 write a `const 0` on every path into a block and read the register behind the
//! join: the phi there is 0 (or `null`) whatever path ran, but it is one value with one type
//! for all its uses, and nothing types it. A constant has a type per use, so the phi becomes
//! one: `null` where a `View` is stored, `null` where a `Throwable` is passed, `0` or `false`
//! elsewhere.

use dexrs_ir::{ConstValue, Def, InstId, MethodIr, Op, ValueId};

/// Turns every phi of `ir` whose operands are all the constant 0 (or such phis) into a
/// `const 0`; returns how many it turned.
///
/// The value and the instruction keep their ids, hint and code unit, so everything keyed by
/// them stays valid. The instruction moves behind the block's phis and its `Exception`,
/// before anything that can throw. A handler that reads the value through a catch edge of
/// that same block then reads a constant defined after the block's entry, which rule 2 of
/// `docs/IR.md` §4 does not allow an instruction: harmless for a constant, which prints at
/// its uses, but the result is for inference and structuring only. Linear in the method.
pub fn fold_zero_phis(ir: &mut MethodIr) -> usize {
    let is_zero_const = |v: ValueId| {
        ir.value(v)
            .and_then(|x| x.def.inst())
            .and_then(|i| ir.inst(i))
            .is_some_and(|i| {
                matches!(
                    i.op,
                    Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    }
                )
            })
    };
    // Every phi is taken for a zero until an operand says otherwise; what it feeds is then
    // looked at again.
    let mut zero: Vec<bool> = vec![false; ir.values.len()];
    let mut phis: Vec<(InstId, ValueId)> = Vec::new();
    for (k, inst) in ir.insts.iter().enumerate() {
        let (Op::Phi { dst, .. }, Some(i)) = (inst.op, InstId::from_index(k)) else {
            continue;
        };
        phis.push((i, dst));
        if let Some(z) = zero.get_mut(dst.index()) {
            *z = true;
        }
    }
    if phis.is_empty() {
        return 0;
    }
    let mut readers: Vec<Vec<ValueId>> = vec![Vec::new(); ir.values.len()];
    let mut work: Vec<ValueId> = Vec::new();
    for &(i, dst) in &phis {
        let Some(Op::Phi { args, .. }) = ir.inst(i).map(|x| x.op) else {
            continue;
        };
        for &a in ir.operands_of(args) {
            if zero.get(a.index()) == Some(&true) {
                if let Some(r) = readers.get_mut(a.index()) {
                    r.push(dst);
                }
            } else if !is_zero_const(a) {
                work.push(dst);
            }
        }
    }
    while let Some(v) = work.pop() {
        if let Some(z) = zero.get_mut(v.index()).filter(|z| **z) {
            *z = false;
            work.append(
                &mut readers
                    .get_mut(v.index())
                    .map(std::mem::take)
                    .unwrap_or_default(),
            );
        }
    }
    // A cycle of phis no constant enters is no value of a running program.
    let mut grounded: Vec<ValueId> = Vec::new();
    for &(i, dst) in &phis {
        if zero.get(dst.index()) != Some(&true) {
            continue;
        }
        if let Some(Op::Phi { args, .. }) = ir.inst(i).map(|x| x.op) {
            if ir.operands_of(args).iter().any(|&a| is_zero_const(a)) {
                grounded.push(dst);
            }
        }
    }
    let mut fold: Vec<bool> = vec![false; ir.values.len()];
    while let Some(v) = grounded.pop() {
        if let Some(f) = fold.get_mut(v.index()).filter(|f| !**f) {
            *f = true;
            grounded.extend(
                readers
                    .get(v.index())
                    .into_iter()
                    .flatten()
                    .filter(|r| zero.get(r.index()) == Some(&true)),
            );
        }
    }
    let mut n = 0usize;
    let mut touched = vec![false; ir.blocks.len()];
    for (i, dst) in phis {
        if fold.get(dst.index()) != Some(&true) {
            continue;
        }
        let Some(inst) = ir.insts.get_mut(i.index()) else {
            continue;
        };
        inst.op = Op::Const {
            dst,
            value: ConstValue::I32(0),
        };
        if let Some(t) = touched.get_mut(inst.block.index()) {
            *t = true;
        }
        if let Some(v) = ir.values.get_mut(dst.index()) {
            v.def = Def::Inst(i);
        }
        n += 1;
    }
    // Phis first, then the `Exception`, then the rest, each in its order.
    let insts = &ir.insts;
    for (block, _) in ir.blocks.iter_mut().zip(touched).filter(|(_, t)| *t) {
        block.insts.sort_by_key(|i| {
            insts.get(i.index()).map_or(2, |x| match x.op {
                Op::Phi { .. } => 0,
                Op::Exception { .. } => 1,
                _ => 2,
            })
        });
    }
    n
}
