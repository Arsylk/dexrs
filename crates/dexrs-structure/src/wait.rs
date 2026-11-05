//! The definitions waiting for their single use, and the effect-order rule of
//! `docs/STRUCTURE.md` §1 that decides which of them a user takes.
//!
//! A list keeps its waiting definitions in definition order, each in a slot that stays
//! put until the list empties; a map finds a value's slot and an ordered set the
//! effectful ones. A user then touches only its own operands, the effectful definitions
//! it inlines, and what it makes a statement, which leaves the list for good: the work
//! of a statement list stays linear in its definitions however many wait at once.

use std::collections::{BTreeSet, HashMap};

use dexrs_ir::ValueId;

/// One waiting definition.
#[derive(Clone, Debug)]
pub(crate) struct Entry<T> {
    pub value: ValueId,
    /// When it was defined: definitions of one list are numbered in order.
    pub seq: u64,
    /// Whether evaluating it has an effect (a call, a store, anything that can throw).
    pub effectful: bool,
    pub data: T,
}

/// The waiting definitions of one statement list.
#[derive(Clone, Debug)]
pub(crate) struct Waiting<T> {
    slots: Vec<Option<Entry<T>>>,
    pos: HashMap<ValueId, usize>,
    eff: BTreeSet<usize>,
    live: usize,
    next_seq: u64,
}

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            pos: HashMap::new(),
            eff: BTreeSet::new(),
            live: 0,
            next_seq: 0,
        }
    }
}

/// What a user does with the waiting definitions (slots of a [`Waiting`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The definitions inlined into the user, in definition order.
    pub consume: Vec<usize>,
    /// Every effectful definition in a slot below this one must become a statement
    /// first (`usize::MAX`: all of them), when set.
    pub flush_below: Option<usize>,
    /// The waiting operands of the user, each once, in operand order.
    pub operands: Vec<usize>,
}

impl<T> Waiting<T> {
    /// Whether nothing waits.
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Adds a definition after the others.
    pub fn push(&mut self, value: ValueId, effectful: bool, data: T) {
        if self.live == 0 {
            self.slots.clear();
        }
        let k = self.slots.len();
        self.pos.insert(value, k);
        if effectful {
            self.eff.insert(k);
        }
        self.slots.push(Some(Entry {
            value,
            seq: self.next_seq,
            effectful,
            data,
        }));
        self.next_seq += 1;
        self.live += 1;
    }

    /// The number the next definition gets: every definition waiting with a smaller one
    /// came before this point.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The slot of value `v`, if it waits.
    pub fn slot(&self, v: ValueId) -> Option<usize> {
        self.pos.get(&v).copied()
    }

    /// The definition in slot `k`.
    pub fn get(&self, k: usize) -> Option<&Entry<T>> {
        self.slots.get(k).and_then(Option::as_ref)
    }

    /// Takes the definition out of slot `k`.
    pub fn take(&mut self, k: usize) -> Option<Entry<T>> {
        let e = self.slots.get_mut(k)?.take()?;
        self.pos.remove(&e.value);
        self.eff.remove(&k);
        self.live -= 1;
        Some(e)
    }

    /// The slots of every waiting definition, in definition order.
    pub fn all(&self) -> Vec<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_some())
            .map(|(k, _)| k)
            .collect()
    }

    /// The slots of the effectful definitions below slot `bound`, in definition order.
    pub fn effectful_below(&self, bound: usize) -> Vec<usize> {
        self.eff.range(..bound).copied().collect()
    }

    /// The effect-order rule: which waiting definitions a user with `operands` (in Java
    /// evaluation order) inlines, and which effectful ones must become statements first.
    /// Pure definitions among the operands are always inlined. The effectful ones inlined
    /// must be the last effectful definitions and appear among the operands in
    /// definition order; every earlier effectful definition becomes a statement whenever
    /// something effectful is inlined or the user itself has an effect.
    pub fn plan(&self, operands: &[ValueId], user_effectful: bool) -> Plan {
        // Each waiting operand once, with its first position.
        let mut first: Vec<(usize, usize)> = Vec::new();
        let mut at: HashMap<usize, usize> = HashMap::new();
        for (k, &v) in operands.iter().enumerate() {
            if let Some(s) = self.slot(v) {
                if let std::collections::hash_map::Entry::Vacant(e) = at.entry(s) {
                    e.insert(k);
                    first.push((s, k));
                }
            }
        }
        let position = |s: usize| at.get(&s).copied();
        let mut consume: Vec<usize> = first
            .iter()
            .filter(|&&(s, _)| self.get(s).is_some_and(|e| !e.effectful))
            .map(|&(s, _)| s)
            .collect();
        // The longest run of the last effectful definitions that the operands read in
        // definition order.
        let mut taken: Vec<usize> = Vec::new();
        let mut next: Option<usize> = None;
        for &s in self.eff.iter().rev() {
            let Some(p) = position(s) else { break };
            if next.is_some_and(|n| p >= n) {
                break;
            }
            taken.push(s);
            next = Some(p);
        }
        let flush_below = if let Some(&lowest) = taken.last() {
            Some(lowest)
        } else if user_effectful {
            Some(usize::MAX)
        } else {
            None
        };
        consume.extend(taken);
        consume.sort_unstable();
        Plan {
            consume,
            flush_below,
            operands: first.into_iter().map(|(s, _)| s).collect(),
        }
    }
}

/// The rule of [`Waiting::plan`] over a plain list, `(value, effectful)` in definition
/// order: the indices consumed and the indices to make statements first.
#[cfg(test)]
pub(crate) fn reference_plan(
    pending: &[(ValueId, bool)],
    operands: &[ValueId],
    user_effectful: bool,
) -> (Vec<usize>, Vec<usize>) {
    let pos = |v: ValueId| operands.iter().position(|&o| o == v);
    let eff: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter(|(_, p)| p.1)
        .map(|(i, _)| i)
        .collect();
    let mut s = eff.len();
    while s > 0 {
        let Some(&cand) = eff.get(s - 1) else { break };
        let Some(pc) = pending.get(cand).and_then(|p| pos(p.0)) else {
            break;
        };
        if let Some(&next) = eff.get(s) {
            let pn = pending.get(next).and_then(|p| pos(p.0)).unwrap_or(0);
            if pc >= pn {
                break;
            }
        }
        s -= 1;
    }
    let mut consume: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.1 && pos(p.0).is_some())
        .map(|(i, _)| i)
        .collect();
    consume.extend(eff.get(s..).unwrap_or(&[]).iter().copied());
    consume.sort_unstable();
    let flush = if s < eff.len() || user_effectful {
        eff.get(..s).unwrap_or(&[]).to_vec()
    } else {
        Vec::new()
    };
    (consume, flush)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (xorshift).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }
    }

    #[test]
    fn the_plan_matches_the_reference_rule() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..20_000 {
            let n = rng.next(7) as usize;
            let pending: Vec<(ValueId, bool)> = (0..n)
                .map(|i| (ValueId(i as u32), rng.next(2) == 0))
                .collect();
            let k = rng.next(5) as usize;
            let operands: Vec<ValueId> = (0..k).map(|_| ValueId(rng.next(9) as u32)).collect();
            let user_eff = rng.next(2) == 0;
            let mut w: Waiting<()> = Waiting::default();
            for &(v, e) in &pending {
                w.push(v, e, ());
            }
            let plan = w.plan(&operands, user_eff);
            let (consume, flush) = reference_plan(&pending, &operands, user_eff);
            assert_eq!(plan.consume, consume, "{pending:?} {operands:?} {user_eff}");
            let got: Vec<usize> = plan
                .flush_below
                .map(|b| w.effectful_below(b))
                .unwrap_or_default();
            assert_eq!(got, flush, "{pending:?} {operands:?} {user_eff}");
        }
    }

    #[test]
    fn slots_stay_put_until_the_list_empties() {
        let mut w: Waiting<u8> = Waiting::default();
        w.push(ValueId(1), true, 1);
        w.push(ValueId(2), false, 2);
        w.push(ValueId(3), true, 3);
        assert_eq!(w.slot(ValueId(3)), Some(2));
        assert_eq!(w.take(1).map(|e| e.data), Some(2));
        assert_eq!(w.slot(ValueId(3)), Some(2));
        assert_eq!(w.effectful_below(usize::MAX), vec![0, 2]);
        assert_eq!(w.all(), vec![0, 2]);
        w.take(0);
        w.take(2);
        assert!(w.is_empty());
        w.push(ValueId(4), false, 4);
        assert_eq!(w.slot(ValueId(4)), Some(0));
    }
}
