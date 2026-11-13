//! The slots of a reflective call's argument array (`docs/DEOBF.md` §8.2 (4)): the value
//! stored in each element at the call, under the structural conditions of §5.5.
//!
//! The array value, traced through phis and casts, has exactly one definition A dominating
//! the call P: a `new-array` of a constant length (its slots start `null`) or a
//! `filled-new-array` (its operands are the slots). Every `aput` on it that can execute on a
//! path from A to P has a constant in-bounds index and dominates P (in the sense of §7.1);
//! nothing else on such a path takes the array but `aget`, `array-length`, casts, phis and
//! the read-only JDK members of §4.4 (no call of a program method, no store of the array, no
//! return, throw or comparison); and when P can run again before A, P's own earlier
//! executions count, so a reflective call in a loop over an array built before the loop is
//! refused. The stores are applied in dominance order. Unlike §5.5's evaluation, the stored
//! values need not be constants: de-indirection passes them on and executes nothing. The
//! array is one of references: `Method.invoke` reads it as an `Object[]` (a peeled layer's
//! inner array of primitives makes it throw `IllegalArgumentException`).
//!
//! When A and P lie on a straight chain of blocks (`local_fast.rs`: each entered only from
//! the one before it by a normal edge, none on a cycle), the instructions between the two on
//! the chain are the only ones on a path from A to P, and P runs once per execution of the
//! chain, so only they are looked at: a method with thousands of reflective calls pays for
//! each in proportion to the distance from its array's definition, not to the method's size.

use std::collections::BTreeSet;

use dexrs_ir::{BlockId, Fuel, InstId, Op, Terminator, ValueId};
use dexrs_plugin::WireValue;

use super::Cleaner;

/// The most slots an argument array may have: a method has at most 255 parameter words.
const MAX_SLOTS: usize = 255;

/// The values stored in the slots of array `a` at instruction `p` (`None` for a slot that
/// stays `null`), when §5.5's structural conditions hold; `None` otherwise or when the fuel
/// runs out (the caller tells that case by [`Fuel::is_exhausted`]). One unit of fuel per
/// value traced and per instruction looked at.
///
/// `containers` are the argument arrays of the `Method.invoke` calls that hold `a` (a peeled
/// layer, or the parameter classes of a lookup made by a reflective call, §8.2): a store of
/// `a` into one of them is allowed, since that array reaches only its call (its own slots are
/// checked under the same rule) and `Method.invoke` only reads the arrays it is given.
pub(super) fn array_slots(
    cx: &Cleaner<'_, '_>,
    a: ValueId,
    p: InstId,
    containers: &[ValueId],
    fuel: &mut Fuel,
) -> Option<Vec<Option<ValueId>>> {
    let ir = cx.ir;
    let flow = &cx.flow;
    // A definition and a call on a straight chain of blocks (`local_fast`): only the
    // instructions between the two on it can take the array.
    let chain = cx.chain_of(a, p, fuel);
    let def = match &chain {
        Some((d, ..)) => *d,
        None => single_def(cx, a, fuel)?,
    };
    if !flow.dominates(def, p) {
        return None;
    }
    let s = cx.cx.program.symbols();
    // `Method.invoke` reads its arguments as an `Object[]`: an array of primitives in that
    // place (a peeled layer's inner array) makes it throw `IllegalArgumentException`.
    let reference = |ty: dexrs_model::TypeId| {
        s.type_desc(ty)
            .strip_prefix('[')
            .is_some_and(|c| c.starts_with('L') || c.starts_with('['))
    };
    let (arr, mut slots) = match ir.inst(def)?.op {
        Op::NewArray { dst, len, ty } => {
            if !reference(ty) {
                return None;
            }
            let n = match cx.value_of(len)? {
                WireValue::Int(n) => usize::try_from(*n).ok()?,
                _ => return None,
            };
            if n > MAX_SLOTS {
                return None;
            }
            (dst, vec![None; n])
        }
        Op::FilledNewArray {
            dst: Some(dst),
            elems,
            ty,
        } => {
            if !reference(ty) {
                return None;
            }
            let ops = ir.operands_of(elems);
            if ops.len() > MAX_SLOTS {
                return None;
            }
            (dst, ops.iter().map(|&e| Some(e)).collect())
        }
        _ => return None,
    };
    let aliases = aliases_of(cx, arr, fuel)?;
    let mut outer = BTreeSet::new();
    for &c in containers {
        outer.extend(aliases_of(cx, c, fuel)?);
    }
    let take = Take {
        cx,
        def,
        p,
        len: slots.len(),
        aliases: &aliases,
        outer: &outer,
    };
    // The stores in dominance order.
    let ordered = |mut stores: Vec<(InstId, usize, ValueId)>| {
        stores.sort_by_key(|(x, ..)| {
            let (b, i) = flow.position(*x).unwrap_or((BlockId(0), 0));
            (flow.depth(b), i)
        });
        stores
    };
    let stores = match chain {
        Some((_, blocks, ai, pi)) => {
            let found = take.on_chain(&blocks, ai, pi, fuel).map(ordered);
            // Debug builds check the shortcut against the general analysis, on fuel of their
            // own, so that release and debug charge the same.
            #[cfg(debug_assertions)]
            if !fuel.is_exhausted() {
                let mut own = Fuel::new(u64::MAX / 2);
                assert_eq!(
                    found,
                    take.anywhere(&mut own).map(ordered),
                    "the chain shortcut of §8.2 (4) disagrees"
                );
            }
            found?
        }
        None => ordered(take.anywhere(fuel)?),
    };
    for (_, k, v) in stores {
        if let Some(slot) = slots.get_mut(k) {
            *slot = Some(v);
        }
    }
    // A slot holding the constant `null` is a `null` slot.
    for slot in &mut slots {
        if slot
            .is_some_and(|v| matches!(cx.value_of(v), Some(WireValue::Null(_) | WireValue::Int(0))))
        {
            *slot = None;
        }
    }
    Some(slots)
}

/// The stores into one argument array between its definition and the call that passes it,
/// found under the structural conditions of §5.5 (see [`array_slots`]).
struct Take<'c, 'a, 'p> {
    /// The stage's state.
    cx: &'c Cleaner<'a, 'p>,
    /// The array's definition.
    def: InstId,
    /// The call.
    p: InstId,
    /// The array's length.
    len: usize,
    /// The values that may hold the array.
    aliases: &'c BTreeSet<ValueId>,
    /// The values that may hold the arrays of the `Method.invoke` calls that hold it.
    outer: &'c BTreeSet<ValueId>,
}

impl Take<'_, '_, '_> {
    /// The stores, when the definition and the call lie on the straight chain `blocks` at
    /// positions `ai` and `pi`: the instructions after the definition and before the call on
    /// it are the only ones on a path from one to the other, and the call runs once per
    /// execution of the chain (no cycle passes through it).
    fn on_chain(
        &self,
        blocks: &[BlockId],
        ai: usize,
        pi: usize,
        fuel: &mut Fuel,
    ) -> Option<Vec<(InstId, usize, ValueId)>> {
        let ir = self.cx.ir;
        let mut stores = Vec::new();
        let last = blocks.len().saturating_sub(1);
        for (k, &c) in blocks.iter().enumerate() {
            let block = ir.block(c)?;
            let from = if k == 0 { ai + 1 } else { 0 };
            let to = if k == last { pi } else { block.insts.len() };
            let span = block.insts.get(from..to)?;
            fuel.consume(span.len() as u64 + 1).ok()?;
            for &x in span {
                self.visit(x, &mut stores)?;
            }
            self.term_ok(block)?;
        }
        Some(stores)
    }

    /// The stores, over every block on a path from the definition to the call; when the call
    /// can run again before the definition, `None` (its own earlier executions pass the
    /// array to `Method.invoke`, which is not a read-only consumer).
    fn anywhere(&self, fuel: &mut Fuel) -> Option<Vec<(InstId, usize, ValueId)>> {
        let ir = self.cx.ir;
        let flow = &self.cx.flow;
        let (ab, _) = flow.position(self.def)?;
        let (pb, _) = flow.position(self.p)?;
        fuel.consume(ir.blocks.len() as u64).ok()?;
        let mid = flow.between(ab, pb);
        let mut stores = Vec::new();
        for (bi, block) in ir.blocks.iter().enumerate() {
            if !mid.get(bi).copied().unwrap_or(false) {
                continue;
            }
            fuel.consume(block.insts.len() as u64 + 1).ok()?;
            for &x in &block.insts {
                if flow.on_path(&mid, self.def, self.p, x) {
                    self.visit(x, &mut stores)?;
                }
            }
            self.term_ok(block)?;
        }
        if reruns_before(self.cx, self.def, self.p, fuel)? {
            return None;
        }
        Some(stores)
    }

    /// Instruction `x`, on a path from the definition to the call: a store of a constant
    /// in-bounds index that dominates the call is recorded; anything else that takes the
    /// array but the read-only uses refuses (`None`).
    fn visit(&self, x: InstId, stores: &mut Vec<(InstId, usize, ValueId)>) -> Option<()> {
        let cx = self.cx;
        let ir = cx.ir;
        let aliases = self.aliases;
        let inst = ir.inst(x)?;
        if !ir.uses_of(inst).any(|u| aliases.contains(&u)) {
            return Some(());
        }
        match inst.op {
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } if aliases.contains(&array)
                && !aliases.contains(&value)
                && !aliases.contains(&index) =>
            {
                let k = match cx.value_of(index)? {
                    WireValue::Int(k) => usize::try_from(*k).ok()?,
                    _ => return None,
                };
                if k >= self.len || !cx.flow.dominates(x, self.p) {
                    return None;
                }
                stores.push((x, k, value));
            }
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } if self.outer.contains(&array)
                && aliases.contains(&value)
                && !aliases.contains(&index) => {}
            Op::ArrayGet { array, index, .. }
                if aliases.contains(&array) && !aliases.contains(&index) => {}
            Op::ArrayLength { .. } | Op::CheckCast { .. } | Op::Phi { .. } => {}
            Op::Invoke { .. } => {
                if !reads_only(cx, cx.cx.program.symbols(), inst, aliases)? {
                    return None;
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// `None` when `block`'s terminator returns, throws or compares the array.
    fn term_ok(&self, block: &dexrs_ir::Block) -> Option<()> {
        let aliases = self.aliases;
        match block.term {
            Terminator::Return(Some(r)) | Terminator::Throw(r) if aliases.contains(&r) => None,
            Terminator::If { lhs, rhs, .. }
                if aliases.contains(&lhs) || rhs.is_some_and(|r| aliases.contains(&r)) =>
            {
                None
            }
            _ => Some(()),
        }
    }
}

/// The single definition of `v` traced through phis and casts: a `new-array` or a
/// `filled-new-array`.
pub(super) fn single_def(cx: &Cleaner<'_, '_>, v: ValueId, fuel: &mut Fuel) -> Option<InstId> {
    let ir = cx.ir;
    let mut defs = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut work = vec![v];
    while let Some(x) = work.pop() {
        if !seen.insert(x) || seen.len() > 4096 {
            if seen.len() > 4096 {
                return None;
            }
            continue;
        }
        fuel.consume(1).ok()?;
        let i = ir.value(x)?.def.inst()?;
        match ir.inst(i)?.op {
            Op::Phi { args, .. } => work.extend(ir.operands_of(args).iter().copied()),
            Op::CheckCast { obj, .. } => work.push(obj),
            Op::NewArray { .. } | Op::FilledNewArray { .. } => {
                defs.insert(i);
            }
            _ => return None,
        }
    }
    (defs.len() == 1).then(|| defs.into_iter().next()).flatten()
}

/// The values that may hold the array `v`: its casts and the phis of them; `None` when a
/// phi merges it with another value.
pub(super) fn aliases_of(
    cx: &Cleaner<'_, '_>,
    v: ValueId,
    fuel: &mut Fuel,
) -> Option<BTreeSet<ValueId>> {
    let ir = cx.ir;
    let mut set = BTreeSet::from([v]);
    let mut work = vec![v];
    let mut phis = Vec::new();
    while let Some(x) = work.pop() {
        let uses = cx.uses.get(x.index())?;
        fuel.consume(uses.len() as u64 + 1).ok()?;
        for u in uses {
            let super::UseSite::Inst(i) = *u else {
                continue;
            };
            let dst = match ir.inst(i)?.op {
                Op::CheckCast { dst, obj, .. } if obj == x => dst,
                Op::Phi { dst, args } => {
                    phis.push((dst, args));
                    dst
                }
                _ => continue,
            };
            if set.insert(dst) {
                work.push(dst);
            }
        }
    }
    for (dst, args) in phis {
        if !ir
            .operands_of(args)
            .iter()
            .all(|a| set.contains(a) || *a == dst)
        {
            return None;
        }
    }
    Some(set)
}

/// Whether call `inst` passes the array only to read-only parameters of §4.4.
pub(super) fn reads_only(
    cx: &Cleaner<'_, '_>,
    s: &dexrs_model::Symbols,
    inst: &dexrs_ir::Inst,
    aliases: &BTreeSet<ValueId>,
) -> Option<bool> {
    let Op::Invoke {
        kind,
        target: dexrs_ir::InvokeTarget::Method(m),
        args,
        ..
    } = inst.op
    else {
        return Some(false);
    };
    let sym = s.get_method(m)?;
    let class = s.type_desc(sym.class);
    let name = s.get_string(sym.name)?;
    let desc = s.proto_descriptor(sym.proto);
    let skip = usize::from(kind != dexrs_model::InvokeKind::Static);
    Some(
        cx.ir
            .operands_of(args)
            .iter()
            .enumerate()
            .filter(|(_, a)| aliases.contains(a))
            .all(|(k, _)| {
                k.checked_sub(skip)
                    .is_some_and(|q| crate::local::read_only_consumer(class, name, &desc, q))
            }),
    )
}

/// Whether instruction `p` can run again after it completes before `a` does (a path from
/// `p` back to `p` that does not pass `a`'s normal completion). `a` dominates `p`.
fn reruns_before(cx: &Cleaner<'_, '_>, a: InstId, p: InstId, fuel: &mut Fuel) -> Option<bool> {
    let ir = cx.ir;
    let (ab, _) = cx.flow.position(a)?;
    let (pb, _) = cx.flow.position(p)?;
    if ab == pb {
        return Some(false);
    }
    fuel.consume(ir.blocks.len() as u64).ok()?;
    let mut seen = vec![false; ir.blocks.len()];
    let mut work: Vec<BlockId> = ir
        .block(pb)
        .map(|b| b.succs.iter().map(|s| s.block).collect())
        .unwrap_or_default();
    while let Some(b) = work.pop() {
        let Some(flag) = seen.get_mut(b.index()) else {
            continue;
        };
        if *flag {
            continue;
        }
        *flag = true;
        if b == pb {
            return Some(true);
        }
        let Some(block) = ir.block(b) else { continue };
        if b == ab {
            work.extend(block.catches.iter().map(|c| c.handler));
        } else {
            work.extend(block.succs.iter().map(|s| s.block));
        }
    }
    Some(false)
}
