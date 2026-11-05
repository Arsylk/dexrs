//! The candidate-set solver: every type variable holds a [`Candidates`] set, constraints
//! narrow the sets until every active constraint is arc consistent, and constraints are
//! added one at a time in priority order. A constraint is accepted only when the sets
//! that propagating it leaves are all non-empty; otherwise everything it changed is
//! rolled back and it is rejected, so the caller can repair it (`docs/TYPES.md` §4,
//! "repair before conflict").

use crate::lattice::Candidates;

/// A constraint over type variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Con {
    /// `set(t) ⊆ set`.
    Pin { t: u32, set: Candidates },
    /// `type(lo)` widens to `type(hi)`: a phi operand and the phi.
    Le { lo: u32, hi: u32 },
    /// Either every member is `boolean`, or the operands are int-family and the result
    /// (the last member, when `result`) is `int`; with `refs`, also every member a
    /// reference. `n` members are used.
    Group {
        m: [u32; 3],
        n: u8,
        result: bool,
        refs: bool,
    },
    /// `dst = a op b` for `and`, `or`, `xor` of `int` kind: `dst` is `boolean` or `int`;
    /// it can be `boolean` only when both operands can; when it is `boolean` they are;
    /// when it is `int`, the operands that can be int-family are (a `boolean` operand
    /// is converted exactly at its use, which the caller records).
    Logic { dst: u32, a: u32, b: u32 },
}

/// The solver's state.
pub(crate) struct Solver {
    pub(crate) sets: Vec<Candidates>,
    cons: Vec<Con>,
    active: Vec<bool>,
    adj: Vec<Vec<u32>>,
    queue: Vec<u32>,
    queued: Vec<bool>,
    undo: Vec<(u32, Candidates)>,
    /// The terms the last accepted addition narrowed (with their sets before it).
    changed: Vec<(u32, Candidates)>,
    /// Propagation steps taken; the caller converts them into fuel.
    pub(crate) steps: u64,
    /// The most steps allowed; past it every addition is rejected and `exhausted` set.
    pub(crate) limit: u64,
    /// Whether the step limit was reached.
    pub(crate) exhausted: bool,
}

impl Solver {
    pub(crate) fn new(terms: usize, limit: u64) -> Self {
        Self {
            sets: vec![Candidates::ALL; terms],
            cons: Vec::new(),
            active: Vec::new(),
            adj: vec![Vec::new(); terms],
            queue: Vec::new(),
            queued: Vec::new(),
            undo: Vec::new(),
            changed: Vec::new(),
            steps: 0,
            limit,
            exhausted: false,
        }
    }

    pub(crate) fn set(&self, t: u32) -> Candidates {
        self.sets
            .get(t as usize)
            .copied()
            .unwrap_or(Candidates::EMPTY)
    }

    /// Adds `c` and propagates it; `false` (and nothing changed) when that would leave
    /// a set empty or the step limit is reached.
    pub(crate) fn add(&mut self, c: Con) -> bool {
        if self.exhausted {
            return false;
        }
        let id = self.cons.len() as u32;
        self.cons.push(c);
        self.active.push(true);
        self.queued.push(false);
        for t in Self::terms(&c) {
            if let Some(a) = self.adj.get_mut(t as usize) {
                a.push(id);
            }
        }
        let mark = self.undo.len();
        self.enqueue(id);
        let ok = self.run();
        if ok {
            std::mem::swap(&mut self.changed, &mut self.undo);
            self.undo.clear();
        } else {
            self.changed.clear();
            self.rollback(mark);
            if let Some(a) = self.active.get_mut(id as usize) {
                *a = false;
            }
        }
        ok
    }

    /// The terms the last accepted addition narrowed, in the order it narrowed them
    /// (a term can repeat); empty after a rejected one.
    pub(crate) fn changed(&self) -> impl Iterator<Item = u32> + '_ {
        self.changed.iter().map(|&(t, _)| t)
    }

    fn terms(c: &Con) -> impl Iterator<Item = u32> {
        let (arr, n) = match *c {
            Con::Pin { t, .. } => ([t, 0, 0], 1),
            Con::Le { lo, hi } => ([lo, hi, 0], 2),
            Con::Group { m, n, .. } => (m, usize::from(n).min(3)),
            Con::Logic { dst, a, b } => ([dst, a, b], 3),
        };
        arr.into_iter().take(n)
    }

    fn enqueue(&mut self, id: u32) {
        if let Some(q) = self.queued.get_mut(id as usize) {
            if !*q {
                *q = true;
                self.queue.push(id);
            }
        }
    }

    fn run(&mut self) -> bool {
        while let Some(id) = self.queue.pop() {
            if let Some(q) = self.queued.get_mut(id as usize) {
                *q = false;
            }
            if !self.active.get(id as usize).copied().unwrap_or(false) {
                continue;
            }
            self.steps += 1;
            if self.steps > self.limit {
                self.exhausted = true;
                return false;
            }
            let Some(&c) = self.cons.get(id as usize) else {
                continue;
            };
            let Some(updates) = Self::evaluate(&c, &self.sets) else {
                return false;
            };
            for (t, new) in updates.into_iter().flatten() {
                self.update(t, new, id);
            }
        }
        true
    }

    /// The sets `c` narrows, or `None` when one would be empty.
    #[allow(
        clippy::many_single_char_names,
        reason = "the constraint's variables read as in its definition"
    )]
    fn evaluate(c: &Con, sets: &[Candidates]) -> Option<[Option<(u32, Candidates)>; 3]> {
        let get = |t: u32| sets.get(t as usize).copied().unwrap_or(Candidates::EMPTY);
        let mut out = [None; 3];
        match *c {
            Con::Pin { t, set } => {
                let new = get(t).meet(set);
                if new.is_empty() {
                    return None;
                }
                out[0] = Some((t, new));
            }
            Con::Le { lo, hi } => {
                let (a, b) = (get(lo), get(hi));
                let na = a.meet(b.down());
                let nb = b.meet(a.up());
                if na.is_empty() || nb.is_empty() {
                    return None;
                }
                out[0] = Some((lo, na));
                out[1] = Some((hi, nb));
            }
            Con::Logic { dst, a, b } => {
                let (mut sd, mut sa, mut sb) = (get(dst), get(a), get(b));
                sd = sd.meet(Candidates::Z.union(Candidates::I));
                if !sa.has_z() || !sb.has_z() {
                    sd = sd.meet(Candidates::I);
                }
                if sd == Candidates::Z {
                    sa = sa.meet(Candidates::Z);
                    sb = sb.meet(Candidates::Z);
                } else if sd == Candidates::I {
                    for s in [&mut sa, &mut sb] {
                        if s.intersects(Candidates::INT_FAMILY) {
                            *s = s.meet(Candidates::INT_FAMILY);
                        }
                    }
                }
                if sd.is_empty() || sa.is_empty() || sb.is_empty() {
                    return None;
                }
                out = [Some((dst, sd)), Some((a, sa)), Some((b, sb))];
            }
            Con::Group { m, n, result, refs } => {
                let n = usize::from(n).min(3);
                let members = m.get(..n).unwrap_or(&[]);
                let last = n.saturating_sub(1);
                let z = members.iter().all(|&t| get(t).has_z());
                let r = refs && members.iter().all(|&t| get(t).intersects(Candidates::REF));
                let i = members.iter().enumerate().all(|(k, &t)| {
                    if result && k == last {
                        get(t).intersects(Candidates::I)
                    } else {
                        get(t).intersects(Candidates::INT_FAMILY)
                    }
                });
                for (k, &t) in members.iter().enumerate() {
                    let mut allowed = Candidates::EMPTY;
                    if z {
                        allowed = allowed.union(Candidates::Z);
                    }
                    if r {
                        allowed = allowed.union(Candidates::REF);
                    }
                    if i {
                        allowed = allowed.union(if result && k == last {
                            Candidates::I
                        } else {
                            Candidates::INT_FAMILY
                        });
                    }
                    let new = get(t).meet(allowed);
                    if new.is_empty() {
                        return None;
                    }
                    if let Some(slot) = out.get_mut(k) {
                        *slot = Some((t, new));
                    }
                }
            }
        }
        Some(out)
    }

    fn update(&mut self, t: u32, new: Candidates, from: u32) {
        let Some(old) = self.sets.get(t as usize).copied() else {
            return;
        };
        if old == new {
            return;
        }
        self.undo.push((t, old));
        if let Some(s) = self.sets.get_mut(t as usize) {
            *s = new;
        }
        let n = self.adj.get(t as usize).map_or(0, Vec::len);
        for k in 0..n {
            let Some(&c) = self.adj.get(t as usize).and_then(|a| a.get(k)) else {
                continue;
            };
            if c != from {
                self.enqueue(c);
            }
        }
    }

    fn rollback(&mut self, mark: usize) {
        while self.undo.len() > mark {
            if let Some((t, old)) = self.undo.pop() {
                if let Some(s) = self.sets.get_mut(t as usize) {
                    *s = old;
                }
            }
        }
        for id in self.queue.drain(..) {
            if let Some(q) = self.queued.get_mut(id as usize) {
                *q = false;
            }
        }
    }
}

impl Candidates {
    fn has_z(self) -> bool {
        self.intersects(Candidates::Z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_narrow_and_conflicting_pins_are_rejected() {
        let mut s = Solver::new(2, 1000);
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::NARROW
        }));
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::INT_FAMILY
        }));
        assert_eq!(s.set(0), Candidates::INT_FAMILY);
        assert!(!s.add(Con::Pin {
            t: 0,
            set: Candidates::Z
        }));
        assert_eq!(
            s.set(0),
            Candidates::INT_FAMILY,
            "a rejected pin changes nothing"
        );
    }

    #[test]
    fn joins_propagate_both_ways_and_roll_back_on_conflict() {
        // t2 = phi(t0, t1)
        let mut s = Solver::new(3, 1000);
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::B
        }));
        assert!(s.add(Con::Pin {
            t: 1,
            set: Candidates::NARROW
        }));
        assert!(s.add(Con::Le { lo: 0, hi: 2 }));
        assert!(s.add(Con::Le { lo: 1, hi: 2 }));
        assert_eq!(
            s.set(2),
            Candidates::B.union(Candidates::S).union(Candidates::I)
        );
        // A use of the phi as a short narrows the phi and, through the join, t1.
        assert!(s.add(Con::Pin {
            t: 2,
            set: Candidates::of(dexrs_model::Prim::Short).down()
        }));
        assert_eq!(s.set(2), Candidates::B.union(Candidates::S));
        assert_eq!(s.set(1), Candidates::B.union(Candidates::S));
        // Pinning t1 to boolean now conflicts through the join and is rejected whole.
        let before = s.sets.clone();
        assert!(!s.add(Con::Pin {
            t: 1,
            set: Candidates::Z
        }));
        assert_eq!(s.sets, before);
    }

    #[test]
    fn groups_choose_boolean_or_int_mode() {
        // and-int t2 = t0 & t1, with t0 boolean.
        let mut s = Solver::new(3, 1000);
        for t in 0..3 {
            assert!(s.add(Con::Pin {
                t,
                set: Candidates::NARROW
            }));
        }
        assert!(s.add(Con::Group {
            m: [0, 1, 2],
            n: 3,
            result: true,
            refs: false
        }));
        assert_eq!(s.set(2), Candidates::Z.union(Candidates::I));
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::Z
        }));
        assert_eq!(s.set(1), Candidates::Z);
        assert_eq!(s.set(2), Candidates::Z);
        // An if-eq group over two references keeps them references.
        let mut s = Solver::new(2, 1000);
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::REF
        }));
        assert!(s.add(Con::Group {
            m: [0, 1, 0],
            n: 2,
            result: false,
            refs: true
        }));
        assert_eq!(s.set(1), Candidates::REF);
    }

    #[test]
    fn logic_operators_are_boolean_only_when_both_operands_can_be() {
        // t2 = t0 | t1 with t0 a boolean and t1 a phi still open.
        let mut s = Solver::new(4, 1000);
        assert!(s.add(Con::Pin {
            t: 0,
            set: Candidates::Z
        }));
        assert!(s.add(Con::Logic { dst: 2, a: 0, b: 1 }));
        assert_eq!(s.set(2), Candidates::Z.union(Candidates::I));
        // The phi turns out to hold 2: the result is an int, the phi int-family, and the
        // boolean operand stays boolean (its use is converted).
        assert!(s.add(Con::Pin {
            t: 1,
            set: Candidates::INT_FAMILY.union(Candidates::F)
        }));
        assert_eq!(s.set(2), Candidates::I);
        assert_eq!(s.set(1), Candidates::INT_FAMILY);
        assert_eq!(s.set(0), Candidates::Z);
        // A boolean result makes both operands boolean.
        let mut s = Solver::new(3, 1000);
        assert!(s.add(Con::Logic { dst: 2, a: 0, b: 1 }));
        assert!(s.add(Con::Pin {
            t: 2,
            set: Candidates::Z
        }));
        assert_eq!(s.set(0), Candidates::Z);
        assert_eq!(s.set(1), Candidates::Z);
    }

    #[test]
    fn the_step_limit_stops_the_solver() {
        let mut s = Solver::new(64, 5);
        let mut accepted = 0;
        for t in 0..63 {
            if s.add(Con::Le { lo: t, hi: t + 1 }) {
                accepted += 1;
            }
        }
        assert!(!s.add(Con::Pin {
            t: 0,
            set: Candidates::B
        }));
        assert!(s.exhausted);
        assert_eq!(accepted, 5);
    }
}
