//! The per-method half of the junk and parity-only statics (`docs/DEOBF.md` §4.8): the port
//! of the plugin's `JunkStaticScan`.
//!
//! A forward may-taint dataflow over the method's SSA values tracks, for each value, the
//! statics it may come from (its *taint*) and its parity as a small set of affine forms over
//! GF(2) (`c ^ parity(f1) ^ parity(f2) ...`, one per way the value may have been computed on
//! the paths that reach it; unknown when more than [`MAX_FORMS`] or when an operation does
//! not keep the low bit). Phis join their arguments, so values that flow along normal and
//! exception edges (a handler's phis name the values its throwing predecessors hold) are
//! joined as the plugin's register states are. The fixpoint runs to convergence first, and
//! only the converged values are recorded (`JunkStaticScan.analyse:274`): an intermediate
//! value can carry a parity form a later join erases.
//!
//! What it records: a value that reaches anything but arithmetic (`Unary`, `Binary`), a
//! store into a static, or a *parity test* (an `if-eqz`/`if-nez` on `x % 2` or `x & 1` whose
//! forms are known) *observes* its statics; a parity test records its statics as tested; a
//! store into a program static records the flow from each static of the value's taint and the
//! value's parity forms (unknown parity as `None`). The divisor of an integer division or
//! remainder is observed (it decides whether the instruction throws). A static store into a
//! field that is no program static observes the value.
//!
//! Bounds: a method of more than [`MAX_INSNS`] instructions, or whose fixpoint takes more
//! than [`MAX_STEPS`] instruction visits, is not analysed: every static it reads is
//! observed and every store records an unknown parity (`JunkStaticScan.scan:66`). So is a
//! method one of whose values may come from more than [`MAX_TAINT`] statics: taints and
//! forms are copied on every transfer, and a long chain of sums over many statics would
//! make the fixpoint quadratic. A form over more than [`MAX_FORM_FIELDS`] statics is
//! unknown. The scan charges one unit of fuel per instruction and terminator visited, in
//! every round, which the bounds keep within a constant factor of the work; `None` when the
//! fuel runs out.

use std::collections::BTreeSet;

use dexrs_ir::{
    BinOp, Cond, ConstValue, Def, DomTree, Fuel, MethodIr, NumKind, Op, Terminator, UnOp, ValueId,
};
use dexrs_model::{FieldId, Program};

/// Above this many instructions a method is not analysed (`JunkStaticScan.MAX_INSNS`).
pub(crate) const MAX_INSNS: usize = 60_000;

/// The most instruction visits one method's fixpoint takes (`JunkStaticScan.MAX_STEPS`).
pub(crate) const MAX_STEPS: u64 = 2_000_000;

/// The most parity forms one value keeps (`JunkStaticScan.MAX_FORMS`).
pub(crate) const MAX_FORMS: usize = 8;

/// The most statics one value's taint may name before the method is not analysed.
pub(crate) const MAX_TAINT: usize = 64;

/// The most statics one parity form may add; a wider one is unknown.
pub(crate) const MAX_FORM_FIELDS: usize = 64;

/// A parity form: `odd ^ parity(f) ^ ...` over the statics `fields` (sorted, each once).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Form {
    /// The constant bit.
    pub odd: bool,
    /// The statics whose parities the form adds, sorted and without duplicates.
    pub fields: Box<[FieldId]>,
}

impl Form {
    fn even() -> Self {
        Self::of_const(0)
    }

    fn of_const(v: i64) -> Self {
        Self {
            odd: v & 1 != 0,
            fields: Box::new([]),
        }
    }

    fn of_field(f: FieldId) -> Self {
        Self {
            odd: false,
            fields: Box::new([f]),
        }
    }

    fn is_const(&self, odd: bool) -> bool {
        self.fields.is_empty() && self.odd == odd
    }

    /// The parity of the sum (or difference, or exclusive or) of two values: the constant
    /// bits added, the fields' parities in either but not both.
    fn xor(&self, other: &Self) -> Self {
        let mine: BTreeSet<FieldId> = self.fields.iter().copied().collect();
        let theirs: BTreeSet<FieldId> = other.fields.iter().copied().collect();
        Self {
            odd: self.odd ^ other.odd,
            fields: mine.symmetric_difference(&theirs).copied().collect(),
        }
    }

    fn flip(&self) -> Self {
        Self {
            odd: !self.odd,
            fields: self.fields.clone(),
        }
    }
}

/// The abstract value of one SSA value (`JunkStaticScan.Val`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Val {
    /// The statics the value may come from, sorted.
    taint: Vec<FieldId>,
    /// Its parity forms, `None` when unknown.
    forms: Option<BTreeSet<Form>>,
    /// The value is an exact parity extraction (`x % 2`, `x & 1`): zero exactly when its
    /// parity is even. Only with known forms.
    zero_iff_even: bool,
    /// The value's exact constant, when it is one on every path.
    constant: Option<i64>,
}

impl Val {
    fn of_const(v: i64) -> Self {
        Self {
            taint: Vec::new(),
            forms: Some(BTreeSet::from([Form::of_const(v)])),
            zero_iff_even: false,
            constant: Some(v),
        }
    }

    fn new(taint: Vec<FieldId>, forms: Option<BTreeSet<Form>>, bit: bool) -> Self {
        let zero_iff_even = bit && forms.is_some();
        Self {
            taint,
            forms,
            zero_iff_even,
            constant: None,
        }
    }

    fn join(&self, o: &Self) -> Self {
        let taint = union(&self.taint, &o.taint);
        let forms = match (&self.forms, &o.forms) {
            (Some(a), Some(b)) => {
                let f: BTreeSet<Form> = a.union(b).cloned().collect();
                (f.len() <= MAX_FORMS).then_some(f)
            }
            _ => None,
        };
        Self {
            taint,
            zero_iff_even: self.zero_iff_even && o.zero_iff_even && forms.is_some(),
            forms,
            constant: if self.constant == o.constant {
                self.constant
            } else {
                None
            },
        }
    }
}

/// The sorted union of two sorted lists.
fn union(a: &[FieldId], b: &[FieldId]) -> Vec<FieldId> {
    if b.is_empty() || a == b {
        return a.to_vec();
    }
    if a.is_empty() {
        return b.to_vec();
    }
    let mut out: Vec<FieldId> = a.iter().chain(b).copied().collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Applies `f` to every pair of forms; `None` when either side or any result is unknown, or
/// when the result holds more than [`MAX_FORMS`] forms (`JunkStaticScan.combine`).
fn combine(
    a: Option<&BTreeSet<Form>>,
    b: Option<&BTreeSet<Form>>,
    f: impl Fn(&Form, &Form) -> Option<Form>,
) -> Option<BTreeSet<Form>> {
    let (a, b) = (a?, b?);
    let mut out = BTreeSet::new();
    for x in a {
        for y in b {
            out.insert(f(x, y)?);
            if out.len() > MAX_FORMS {
                return None;
            }
        }
    }
    Some(out)
}

/// What the scan of one method recorded (§4.8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct JunkScan {
    /// The statics a value of which reaches an observing use, sorted.
    pub observed: Vec<FieldId>,
    /// The statics a value of which reaches a parity test, sorted.
    pub tested: Vec<FieldId>,
    /// The flows of values between statics: a value read from the first may be stored into
    /// the second. Sorted, without duplicates.
    pub flows: Vec<(FieldId, FieldId)>,
    /// The parity form of every value stored into each program static (`None`: unknown).
    /// Sorted, without duplicates.
    pub stores: Vec<(FieldId, Option<Form>)>,
}

impl JunkScan {
    fn finish(&mut self) {
        self.observed.sort_unstable();
        self.observed.dedup();
        self.tested.sort_unstable();
        self.tested.dedup();
        self.flows.sort_unstable();
        self.flows.dedup();
        self.stores.sort();
        self.stores.dedup();
    }
}

/// The static field definition a field reference resolves to, when it is a static of the
/// program.
fn program_static(program: &Program<'_>, field: FieldId) -> Option<FieldId> {
    let (c, k) = program.resolve_field_def(field)?;
    let fd = program.get_class_by_id(c)?.fields.get(k)?;
    fd.is_static.then_some(fd.id)
}

/// Whether a unary operation keeps the parity of an integral value: a negation, and the
/// integral widenings and narrowings, which keep bit 0 (the bitwise not flips it).
const fn keeps_parity(op: UnOp) -> bool {
    matches!(
        op,
        UnOp::NegInt
            | UnOp::NegLong
            | UnOp::IntToLong
            | UnOp::LongToInt
            | UnOp::IntToByte
            | UnOp::IntToChar
            | UnOp::IntToShort
    )
}

/// The scanner of one method.
struct Scanner<'a, 'p> {
    program: &'a Program<'p>,
    ir: &'a MethodIr,
    vals: Vec<Option<Val>>,
}

impl Scanner<'_, '_> {
    fn val(&self, v: ValueId) -> Val {
        self.vals
            .get(v.index())
            .and_then(Option::as_ref)
            .cloned()
            .unwrap_or_default()
    }

    /// The abstract value an instruction defines (phis aside).
    fn transfer(&self, op: &Op) -> Val {
        match *op {
            Op::Const { value, .. } => match value {
                ConstValue::I32(v) => Val::of_const(i64::from(v)),
                ConstValue::I64(v) => Val::of_const(v),
                _ => Val::default(),
            },
            Op::StaticGet { field, .. } => match field
                .field()
                .and_then(|field| program_static(self.program, field))
            {
                Some(f) => Val {
                    taint: vec![f],
                    forms: Some(BTreeSet::from([Form::of_field(f)])),
                    zero_iff_even: false,
                    constant: None,
                },
                None => Val::default(),
            },
            Op::Unary { op, src, .. } => {
                let a = self.val(src);
                let forms = match op {
                    UnOp::NotInt | UnOp::NotLong => {
                        a.forms.as_ref().map(|f| f.iter().map(Form::flip).collect())
                    }
                    _ if keeps_parity(op) => a.forms.clone(),
                    _ => None,
                };
                Val::new(a.taint, forms, false)
            }
            Op::Binary {
                op, kind, lhs, rhs, ..
            } => self.arith(op, kind, lhs, rhs),
            _ => Val::default(),
        }
    }

    /// Parity and taint through one arithmetic instruction (`JunkStaticScan.arith`).
    fn arith(&self, op: BinOp, kind: NumKind, lhs: ValueId, rhs: ValueId) -> Val {
        let a = self.val(lhs);
        let b = self.val(rhs);
        let taint = union(&a.taint, &b.taint);
        if matches!(kind, NumKind::Float | NumKind::Double) {
            return Val::new(taint, None, false);
        }
        let lit = b.constant;
        let (af, bf) = (a.forms.as_ref(), b.forms.as_ref());
        let mut bit = false;
        let forms = match op {
            BinOp::Add | BinOp::Sub | BinOp::Xor => combine(af, bf, |x, y| {
                let f = x.xor(y);
                (f.fields.len() <= MAX_FORM_FIELDS).then_some(f)
            }),
            BinOp::Mul => combine(af, bf, |x, y| {
                if x.is_const(false) || y.is_const(false) {
                    Some(Form::even())
                } else if y.is_const(true) {
                    Some(x.clone())
                } else if x.is_const(true) {
                    Some(y.clone())
                } else {
                    None
                }
            }),
            // x % k == x - k * q: with k even the parity survives; with k == 2 it is all
            // that is left.
            BinOp::Rem => match lit {
                Some(k) if k != 0 && k & 1 == 0 => {
                    bit = k == 2 || k == -2;
                    a.forms.clone()
                }
                _ => None,
            },
            BinOp::And => {
                bit = a.constant == Some(1) || b.constant == Some(1);
                combine(af, bf, |x, y| {
                    if y.is_const(false) || x.is_const(false) {
                        Some(Form::even())
                    } else if y.is_const(true) {
                        Some(x.clone())
                    } else if x.is_const(true) {
                        Some(y.clone())
                    } else {
                        None
                    }
                })
            }
            BinOp::Or => combine(af, bf, |x, y| {
                if y.is_const(true) || x.is_const(true) {
                    Some(Form::of_const(1))
                } else if y.is_const(false) {
                    Some(x.clone())
                } else if x.is_const(false) {
                    Some(y.clone())
                } else {
                    None
                }
            }),
            // A shift that is not zero for both widths (mod 32, hence mod 64) clears bit 0.
            BinOp::Shl => match lit {
                Some(k) if k & 31 != 0 => Some(BTreeSet::from([Form::even()])),
                Some(0) => a.forms.clone(),
                _ => None,
            },
            BinOp::Div | BinOp::Shr | BinOp::Ushr => None,
        };
        Val::new(taint, forms, bit)
    }

    /// The fixpoint over the method's values: `Some(true)` when it converged, `Some(false)`
    /// past [`MAX_STEPS`] or [`MAX_TAINT`], `None` when the fuel runs out.
    fn fixpoint(&mut self, rpo: &[dexrs_ir::BlockId], fuel: &mut Fuel) -> Option<bool> {
        let mut steps: u64 = 0;
        loop {
            let mut changed = false;
            for &b in rpo {
                let Some(block) = self.ir.block(b) else {
                    continue;
                };
                for &i in &block.insts {
                    fuel.consume(1).ok()?;
                    steps += 1;
                    if steps > MAX_STEPS {
                        return Some(false);
                    }
                    let Some(inst) = self.ir.inst(i) else {
                        continue;
                    };
                    let Some(dst) = inst.op.dst() else { continue };
                    let new = if let Op::Phi { args, .. } = inst.op {
                        let mut acc: Option<Val> = None;
                        for &a in self.ir.operands_of(args) {
                            // An argument not computed yet (over a back edge) is the join's
                            // identity.
                            if let Some(v) = self.vals.get(a.index()).and_then(Option::as_ref) {
                                acc = Some(match acc {
                                    Some(x) => x.join(v),
                                    None => v.clone(),
                                });
                            }
                        }
                        match acc {
                            Some(v) => v,
                            None => continue,
                        }
                    } else {
                        self.transfer(&inst.op)
                    };
                    if new.taint.len() > MAX_TAINT {
                        return Some(false);
                    }
                    if let Some(slot) = self.vals.get_mut(dst.index()) {
                        if slot.as_ref() != Some(&new) {
                            *slot = Some(new);
                            changed = true;
                        }
                    }
                }
                fuel.consume(1).ok()?;
            }
            if !changed {
                return Some(true);
            }
        }
    }

    /// The final pass over the converged values: what each instruction and terminator
    /// observes, tests and stores.
    fn record(&self, rpo: &[dexrs_ir::BlockId], out: &mut JunkScan, fuel: &mut Fuel) -> Option<()> {
        // Each static once, however many uses observe it.
        let mut observed: BTreeSet<FieldId> = BTreeSet::new();
        let observe = |observed: &mut BTreeSet<FieldId>, v: ValueId| {
            if let Some(val) = self.vals.get(v.index()).and_then(Option::as_ref) {
                observed.extend(val.taint.iter().copied());
            }
        };
        for &b in rpo {
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            for &i in &block.insts {
                fuel.consume(1).ok()?;
                let Some(inst) = self.ir.inst(i) else {
                    continue;
                };
                match inst.op {
                    Op::Const { .. }
                    | Op::StaticGet { .. }
                    | Op::Phi { .. }
                    | Op::Exception { .. }
                    | Op::Unary { .. } => {}
                    Op::Binary { op, kind, rhs, .. } => {
                        // The divisor decides whether the instruction throws.
                        if matches!(op, BinOp::Div | BinOp::Rem)
                            && matches!(kind, NumKind::Int | NumKind::Long)
                        {
                            observe(&mut observed, rhs);
                        }
                    }
                    Op::StaticPut { field, value, .. } => {
                        let v = self.val(value);
                        match program_static(self.program, field) {
                            Some(g) => {
                                out.flows.extend(v.taint.iter().map(|&t| (t, g)));
                                match &v.forms {
                                    Some(forms) => {
                                        out.stores
                                            .extend(forms.iter().map(|f| (g, Some(f.clone()))));
                                    }
                                    None => out.stores.push((g, None)),
                                }
                            }
                            None => observed.extend(v.taint),
                        }
                    }
                    _ => {
                        for v in self.ir.uses_of(inst) {
                            observe(&mut observed, v);
                        }
                    }
                }
            }
            fuel.consume(1).ok()?;
            match block.term {
                Terminator::If { cond, lhs, rhs, .. } => {
                    let l = self.val(lhs);
                    if rhs.is_none() && matches!(cond, Cond::Eq | Cond::Ne) && l.zero_iff_even {
                        out.tested.extend(l.taint);
                    } else {
                        observe(&mut observed, lhs);
                        if let Some(r) = rhs {
                            observe(&mut observed, r);
                        }
                    }
                }
                Terminator::Switch { key, .. } => observe(&mut observed, key),
                Terminator::Return(Some(v)) | Terminator::Throw(v) => observe(&mut observed, v),
                Terminator::Return(None) | Terminator::Goto(_) | Terminator::Unreachable => {}
            }
        }
        out.observed.extend(observed);
        Some(())
    }

    /// The fallback for a method the scan does not analyse: every static it reads is
    /// observed, every store into a program static has an unknown parity.
    fn give_up(&self, out: &mut JunkScan, fuel: &mut Fuel) -> Option<()> {
        *out = JunkScan::default();
        for inst in &self.ir.insts {
            fuel.consume(1).ok()?;
            match inst.op {
                Op::StaticGet { field, .. } => {
                    if let Some(f) = field
                        .field()
                        .and_then(|field| program_static(self.program, field))
                    {
                        out.observed.push(f);
                    }
                }
                Op::StaticPut { field, .. } => {
                    if let Some(g) = program_static(self.program, field) {
                        out.stores.push((g, None));
                    }
                }
                _ => {}
            }
        }
        Some(())
    }
}

/// Scans method `ir` for §4.8. `None` when `fuel` runs out.
pub(crate) fn scan(program: &Program<'_>, ir: &MethodIr, fuel: &mut Fuel) -> Option<JunkScan> {
    let mut s = Scanner {
        program,
        ir,
        vals: vec![None; ir.values.len()],
    };
    // Parameters and caught exceptions carry no static.
    for (k, v) in ir.values.iter().enumerate() {
        if matches!(v.def, Def::Param(_)) {
            if let Some(slot) = s.vals.get_mut(k) {
                *slot = Some(Val::default());
            }
        }
    }
    let mut out = JunkScan::default();
    if ir.insts.len() > MAX_INSNS {
        s.give_up(&mut out, fuel)?;
        out.finish();
        return Some(out);
    }
    // One pass over the graph for the order, charged as such.
    fuel.consume(ir.blocks.len() as u64 + 1).ok()?;
    let dom = DomTree::new(ir);
    let rpo: Vec<dexrs_ir::BlockId> = dom.rpo().to_vec();
    if s.fixpoint(&rpo, fuel)? {
        s.record(&rpo, &mut out, fuel)?;
    } else {
        s.give_up(&mut out, fuel)?;
    }
    out.finish();
    Some(out)
}

/// What the methods' scans recorded, gathered program-wide for [`resolve`].
#[derive(Debug, Default)]
pub(crate) struct JunkFacts {
    /// The statics some value of which reaches an observing use.
    pub observed: BTreeSet<FieldId>,
    /// The statics some value of which reaches a parity test.
    pub tested: BTreeSet<FieldId>,
    /// The flows between statics: from each static, the statics its values may be stored
    /// into.
    pub flows: std::collections::BTreeMap<FieldId, BTreeSet<FieldId>>,
    /// The parity forms of the values stored into each static (`None`: unknown).
    pub stores: std::collections::BTreeMap<FieldId, BTreeSet<Option<Form>>>,
}

impl JunkFacts {
    /// Adds one method's scan, charging one unit per entry.
    pub(crate) fn add(&mut self, j: &JunkScan, fuel: &mut Fuel) -> Option<()> {
        let n = j.observed.len() + j.tested.len() + j.flows.len() + j.stores.len();
        fuel.consume(n as u64).ok()?;
        self.observed.extend(j.observed.iter().copied());
        self.tested.extend(j.tested.iter().copied());
        for &(a, b) in &j.flows {
            self.flows.entry(a).or_default().insert(b);
        }
        for (f, form) in &j.stores {
            self.stores.entry(*f).or_default().insert(form.clone());
        }
        Some(())
    }
}

/// Removes from `set` every static whose values may be stored into one outside it, until
/// none is (`KeyData.closeUnderFlows`). One unit of fuel per static and flow visited.
fn close_under_flows(
    set: &mut BTreeSet<FieldId>,
    flows: &std::collections::BTreeMap<FieldId, BTreeSet<FieldId>>,
    fuel: &mut Fuel,
) -> Option<()> {
    loop {
        let mut out: Vec<FieldId> = Vec::new();
        for f in set.iter() {
            let to = flows.get(f);
            fuel.consume(1 + to.map_or(0, BTreeSet::len) as u64).ok()?;
            if to.is_some_and(|t| t.iter().any(|g| !set.contains(g))) {
                out.push(*f);
            }
        }
        if out.is_empty() {
            return Some(());
        }
        for f in out {
            set.remove(&f);
        }
    }
}

/// The parity of a stored value under the invariant `par`, `None` when it does not decide it
/// (`KeyData.evalParity`).
fn eval_parity(
    form: Option<&Form>,
    par: &std::collections::BTreeMap<FieldId, bool>,
) -> Option<bool> {
    let form = form?;
    let mut p = form.odd;
    for f in &form.fields {
        p ^= *par.get(f)?;
    }
    Some(p)
}

/// The whole-program half of §4.8 (`KeyData.resolveJunkStatics`): over the candidates (the
/// private statics of the program that some `sput` stores and that no write the dataflow
/// does not track, and no lookup, may reach), the *parity-only* set keeps those never
/// observed whose values flow only into other parity-only statics; the *junk* set those of
/// it never parity-tested, closed again under the flows. The parity invariant is the greatest
/// fixpoint of "initial parity joined with the parity of every stored form", over the
/// parity-only statics of an integral type (`integral`), starting from each one's initial
/// parity (`initial`; even when absent). A junk static is [`StaticKind::Junk`]; a parity-only
/// static with a proven parity and not junk is [`StaticKind::Parity`]. One unit of fuel per
/// static, flow and form visited in every round. `None` when the fuel runs out.
///
/// [`StaticKind::Junk`]: crate::facts::StaticKind::Junk
/// [`StaticKind::Parity`]: crate::facts::StaticKind::Parity
pub(crate) fn resolve(
    candidates: &BTreeSet<FieldId>,
    facts: &JunkFacts,
    integral: &BTreeSet<FieldId>,
    initial: &std::collections::BTreeMap<FieldId, bool>,
    fuel: &mut Fuel,
) -> Option<std::collections::BTreeMap<FieldId, crate::facts::StaticKind>> {
    use crate::facts::StaticKind;
    fuel.consume(candidates.len() as u64).ok()?;
    let mut parity_only: BTreeSet<FieldId> = candidates
        .iter()
        .filter(|f| !facts.observed.contains(f))
        .copied()
        .collect();
    close_under_flows(&mut parity_only, &facts.flows, fuel)?;
    let mut junk: BTreeSet<FieldId> = parity_only
        .iter()
        .filter(|f| !facts.tested.contains(f))
        .copied()
        .collect();
    close_under_flows(&mut junk, &facts.flows, fuel)?;
    let mut par: std::collections::BTreeMap<FieldId, bool> = parity_only
        .iter()
        .filter(|f| integral.contains(f))
        .map(|f| (*f, initial.get(f).copied().unwrap_or(false)))
        .collect();
    loop {
        let mut out: Vec<FieldId> = Vec::new();
        for (f, &p) in &par {
            let forms = facts.stores.get(f);
            fuel.consume(1 + forms.map_or(0, BTreeSet::len) as u64)
                .ok()?;
            let broken = forms.is_some_and(|fs| {
                fs.iter()
                    .any(|form| eval_parity(form.as_ref(), &par) != Some(p))
            });
            if broken {
                out.push(*f);
            }
        }
        if out.is_empty() {
            break;
        }
        for f in out {
            par.remove(&f);
        }
    }
    let mut kinds = std::collections::BTreeMap::new();
    for f in &junk {
        kinds.insert(*f, StaticKind::Junk);
    }
    for (f, p) in par {
        kinds.entry(f).or_insert(StaticKind::Parity(p));
    }
    Some(kinds)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use dexrs_ir::Fuel;
    use dexrs_model::FieldId;

    use super::{Form, JunkFacts, eval_parity, resolve};
    use crate::facts::StaticKind;

    fn set(fs: &[u32]) -> BTreeSet<FieldId> {
        fs.iter().map(|&f| FieldId(f)).collect()
    }

    /// A store of `odd ^ parity(fields...)` into `into`.
    fn store(j: &mut JunkFacts, into: u32, odd: bool, fields: &[u32]) {
        let form = Form {
            odd,
            fields: fields.iter().map(|&f| FieldId(f)).collect(),
        };
        j.stores
            .entry(FieldId(into))
            .or_default()
            .insert(Some(form));
        for &f in fields {
            j.flows.entry(FieldId(f)).or_default().insert(FieldId(into));
        }
    }

    #[test]
    fn forms_add_parities_over_gf2() {
        let a = Form::of_field(FieldId(1));
        let b = Form::of_field(FieldId(2)).flip();
        let ab = a.xor(&b);
        assert!(ab.odd);
        assert_eq!(&*ab.fields, &[FieldId(1), FieldId(2)]);
        // A field added twice cancels.
        let back = ab.xor(&a);
        assert_eq!(&*back.fields, &[FieldId(2)]);
        let par = BTreeMap::from([(FieldId(2), true)]);
        assert_eq!(eval_parity(Some(&back), &par), Some(false));
        assert_eq!(eval_parity(Some(&a), &par), None);
        assert_eq!(eval_parity(None, &par), None);
    }

    #[test]
    fn the_parity_invariant_is_the_greatest_fixpoint() {
        // 1 starts odd, 2 even; 1 = 2 + 1 and 2 = 1 + 1 keep both: the obfuscator's pair.
        let mut j = JunkFacts::default();
        store(&mut j, 1, true, &[2]);
        store(&mut j, 2, true, &[1]);
        j.tested.insert(FieldId(1));
        let initial = BTreeMap::from([(FieldId(1), true)]);
        let all = set(&[1, 2]);
        let kinds = resolve(&all, &j, &all, &initial, &mut Fuel::new(1_000)).unwrap();
        assert_eq!(kinds.get(&FieldId(1)), Some(&StaticKind::Parity(true)));
        assert_eq!(kinds.get(&FieldId(2)), Some(&StaticKind::Parity(false)));
        // An even store into 1 breaks it, and with it 2, whose stores read 1.
        store(&mut j, 1, false, &[]);
        let kinds = resolve(&all, &j, &all, &initial, &mut Fuel::new(1_000)).unwrap();
        assert!(kinds.is_empty(), "{kinds:?}");
    }

    #[test]
    fn junk_is_closed_under_flows_and_observation_removes_a_static() {
        // 3 and 4 flow into each other and are never tested: junk. 5 flows into 6, which is
        // observed: neither is classified. 7 is tested and its store is unknown: parity-only
        // without an invariant, not classified.
        let mut j = JunkFacts::default();
        j.flows.entry(FieldId(3)).or_default().insert(FieldId(4));
        j.flows.entry(FieldId(4)).or_default().insert(FieldId(3));
        j.stores.entry(FieldId(3)).or_default().insert(None);
        j.stores.entry(FieldId(4)).or_default().insert(None);
        j.flows.entry(FieldId(5)).or_default().insert(FieldId(6));
        j.observed.insert(FieldId(6));
        j.tested.insert(FieldId(7));
        j.stores.entry(FieldId(7)).or_default().insert(None);
        let cands = set(&[3, 4, 5, 6, 7]);
        let kinds = resolve(&cands, &j, &cands, &BTreeMap::new(), &mut Fuel::new(1_000)).unwrap();
        assert_eq!(kinds.get(&FieldId(3)), Some(&StaticKind::Junk));
        assert_eq!(kinds.get(&FieldId(4)), Some(&StaticKind::Junk));
        assert_eq!(kinds.len(), 2, "{kinds:?}");
        // A flow into a static outside the candidates (not private, say) removes the source.
        let fewer = set(&[3, 5, 6, 7]);
        let kinds = resolve(&fewer, &j, &fewer, &BTreeMap::new(), &mut Fuel::new(1_000)).unwrap();
        assert!(kinds.is_empty(), "{kinds:?}");
        // Out of fuel: None, never a partial classification.
        assert!(resolve(&cands, &j, &cands, &BTreeMap::new(), &mut Fuel::new(2)).is_none());
    }
}
