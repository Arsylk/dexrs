//! The nullability dataflow of a Kotlin method (`docs/KOTLIN.md` §2.3).
//!
//! It runs after the type fixpoint, only for a method whose
//! [`DeclaredTypes::kotlin`](crate::DeclaredTypes::kotlin) is set, and changes no type,
//! cast, repair or mark. Three steps:
//!
//! 1. Every value gets its *base* fact from its definition: a fixed nullability (`this`,
//!    allocations, constants, a caught exception, a primitive, a parameter, callee or
//!    field read by its Kotlin slot), or a dependency (a phi on its operands, a
//!    `check-cast` on its operand at the cast).
//! 2. A forward must-dataflow over the blocks computes, at each point, the values known
//!    not to be `null` there (past a null-check call or a dereference of them on every
//!    path, or on the branch of a null test that excludes `null`) and the values known to
//!    be `null` (on the branch that includes it). States are sparse sorted lists, met by
//!    intersection; an exception edge takes the state at its block's entry, since the
//!    throw may come before any check of the block.
//! 3. The phis and casts are solved from the edge and point facts by a worklist from the
//!    optimistic `NotNull` upwards (`NotNull < Unknown < Nullable`, join by maximum), and
//!    every use whose point fact differs from its value's own is recorded.
//!
//! All work is charged against the budget the inference has left; when it runs out the
//! flow facts are dropped (phis and casts `Unknown`, no use-site facts) and only
//! [`TypeTable::nullability_exhausted`] says so: the types and the tier are untouched.

use dexrs_ir::{
    Cond, ConstValue, Def, EdgeKind, FieldTarget, InstId, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, TypeHint, ValueId,
};
use dexrs_model::{Prim, Program};

use crate::declared::{DeclaredTypes, KotlinSlot};
use crate::lattice::{Nullability, Type};
use crate::sigs::UnitSignatures;
use crate::table::{TypeTable, UseAt, UseSite};

/// What a point of the method knows about a value beyond its definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    /// Not `null` here.
    NotNull,
    /// `null` here.
    Null,
}

impl Known {
    const fn nullability(self) -> Nullability {
        match self {
            Self::NotNull => Nullability::NotNull,
            Self::Null => Nullability::Nullable,
        }
    }
}

/// The facts of one point: sorted by value, one entry per value.
type State = Vec<(ValueId, Known)>;

/// Threshold above which `decl.kotlin.fields` is indexed once for `O(log F)` lookups
/// instead of scanned linearly.
const FIELD_INDEX_MIN: usize = 8;

/// The base fact of a value (step 1).
#[derive(Clone, Copy, Debug)]
enum Base {
    /// Fixed by the definition.
    Fixed(Nullability),
    /// A phi: the join of its operands on their edges.
    Phi,
    /// A `check-cast` of an operand, whose fact at the cast it preserves (`JVMS` §6.5).
    Cast,
}

/// The rank of a nullability in the join order `NotNull < Unknown < Nullable`.
const fn rank(n: Nullability) -> u8 {
    match n {
        Nullability::NotNull => 0,
        Nullability::Unknown => 1,
        Nullability::Nullable => 2,
    }
}

/// The join of two facts of values that may meet at a phi.
const fn join(a: Nullability, b: Nullability) -> Nullability {
    if rank(a) >= rank(b) { a } else { b }
}

/// The budget ran out.
struct Exhausted;

/// Runs the dataflow over `ir` and stores its facts in `table`; returns the work units
/// spent and whether `limit` ran out (the table then holds the base facts only).
pub(super) fn run(
    ir: &MethodIr,
    program: &Program<'_>,
    decl: &DeclaredTypes,
    sigs: &UnitSignatures,
    table: &mut TypeTable,
    limit: u64,
) -> (u64, bool) {
    let mut flow = Flow {
        ir,
        decl,
        sigs,
        table,
        has_this: has_this(ir, program),
        base: Vec::new(),
        tracked: Vec::new(),
        field_index: None,
        work: 0,
        limit,
    };
    let outcome = flow.solve();
    let work = flow.work;
    if let Ok((facts, sites)) = outcome {
        store(table, &facts, sites);
        return (work, false);
    }
    let facts: Vec<Nullability> = flow
        .base
        .iter()
        .map(|b| match b {
            Base::Fixed(n) => *n,
            Base::Phi | Base::Cast => Nullability::Unknown,
        })
        .collect();
    store(table, &facts, Vec::new());
    (work, true)
}

fn store(table: &mut TypeTable, facts: &[Nullability], sites: Vec<(UseSite, Nullability)>) {
    for (slot, &n) in table.nullability.iter_mut().zip(facts) {
        *slot = n;
    }
    table.nullability_sites = sites;
}

/// Whether method `ir` has a `this` parameter: more incoming values than its prototype
/// declares.
fn has_this(ir: &MethodIr, program: &Program<'_>) -> bool {
    let symbols = program.symbols();
    let declared = symbols
        .get_method(ir.method)
        .and_then(|s| symbols.get_proto(s.proto))
        .map_or(0, |p| p.params.len());
    ir.params.len() > declared
}

struct Flow<'c, 'p> {
    ir: &'c MethodIr,
    decl: &'c DeclaredTypes,
    sigs: &'c UnitSignatures,
    table: &'p TypeTable,
    has_this: bool,
    /// The base fact of every value.
    base: Vec<Base>,
    /// Whether a point fact about the value can matter: its base is not `NotNull`.
    tracked: Vec<bool>,
    /// Sorted index of `decl.kotlin.fields`, built lazily when its length exceeds
    /// [`FIELD_INDEX_MIN`].
    field_index: Option<Vec<(dexrs_model::FieldId, Nullability)>>,
    work: u64,
    limit: u64,
}

/// What the final walk collects about one phi operand or cast (step 3).
struct Dep {
    /// The phi or cast value.
    dst: ValueId,
    /// The operand.
    arg: ValueId,
    /// What the edge or point knows about the operand.
    known: Option<Known>,
    /// The operand's use site, for a phi operand (a cast's operand is an ordinary use).
    site: Option<UseSite>,
}

type Solved = (Vec<Nullability>, Vec<(UseSite, Nullability)>);
type UseFact = (UseSite, ValueId, Known);

impl Flow<'_, '_> {
    fn charge(&mut self, n: usize) -> Result<(), Exhausted> {
        self.work = self
            .work
            .saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
        if self.work > self.limit {
            Err(Exhausted)
        } else {
            Ok(())
        }
    }

    fn solve(&mut self) -> Result<Solved, Exhausted> {
        self.bases()?;
        let entry_states = self.block_states()?;
        let (deps, uses) = self.collect(&entry_states)?;
        let facts = self.fixpoint(&deps)?;
        let mut sites = Vec::new();
        for (site, v, known) in uses {
            let own = facts
                .get(v.index())
                .copied()
                .unwrap_or(Nullability::Unknown);
            let at = known.nullability();
            if at != own {
                sites.push((site, at));
            }
        }
        for d in &deps {
            if let Some(site) = d.site {
                let own = facts
                    .get(d.arg.index())
                    .copied()
                    .unwrap_or(Nullability::Unknown);
                let at = d.known.map_or(own, Known::nullability);
                if at != own {
                    sites.push((site, at));
                }
            }
        }
        self.charge(sites.len())?;
        sites.sort_unstable_by_key(|&(s, _)| s);
        sites.dedup_by_key(|&mut (s, _)| s);
        Ok((facts, sites))
    }

    // ---- step 1: base facts ----

    /// Computes the base facts. They are kept even when the charge runs out (a single pass
    /// over the values, which the type fixpoint has already paid for many times over),
    /// so an exhausted dataflow still leaves the definitions' facts; `tracked` is skipped
    /// and `Exhausted` returned when `limit == 0` or the charge runs out.
    fn bases(&mut self) -> Result<(), Exhausted> {
        let n = self.ir.values.len();
        let mut base = Vec::with_capacity(n);
        for v in 0..n {
            let value = ValueId(u32::try_from(v).unwrap_or(u32::MAX));
            let _ = self.charge(1);
            base.push(self.base_of(value));
        }
        self.base = base;
        if self.limit == 0 || self.work > self.limit {
            return Err(Exhausted);
        }
        self.tracked = self
            .base
            .iter()
            .map(|b| !matches!(b, Base::Fixed(Nullability::NotNull)))
            .collect();
        Ok(())
    }

    fn hint(&self, v: ValueId) -> TypeHint {
        self.ir.value(v).map_or(TypeHint::Unknown, |x| x.hint)
    }

    /// Whether `v` is typed as a primitive, which is never `null`.
    fn is_prim(&self, v: ValueId) -> bool {
        matches!(self.table.value(v), Type::Prim(p) if *p != Prim::Void)
    }

    /// Whether `v` is defined by `const 0` (`I32(0)`).
    fn is_const_zero(&self, v: ValueId) -> bool {
        let Some(i) = self.ir.value(v).and_then(|x| x.def.inst()) else {
            return false;
        };
        matches!(
            self.ir.inst(i).map(|x| &x.op),
            Some(Op::Const {
                value: ConstValue::I32(0),
                ..
            })
        )
    }

    /// Whether `v` is the `null` constant at its definition: `const 0` with a `Null` hint
    /// or typed as any reference (including a class type from a debug local binding).
    fn is_null_const(&self, v: ValueId) -> bool {
        self.is_const_zero(v)
            && (self.hint(v) == TypeHint::Null || self.table.value(v).is_reference())
    }

    /// For a `const 0` operand at `site`, what `TypeTable::const_use` says it is:
    /// `Known::Null` when used as a reference (`null`), `Known::NotNull` when used as a
    /// primitive (`0`), `None` otherwise.
    fn const_zero_at(&self, site: UseSite, v: ValueId) -> Option<Known> {
        if !self.is_const_zero(v) {
            return None;
        }
        match self.table.const_use(site)? {
            t if t.is_reference() => Some(Known::Null),
            Type::Prim(p) if *p != Prim::Void => Some(Known::NotNull),
            _ => None,
        }
    }

    /// Whether `v` is the `null` constant at `site`.
    fn is_null_const_at(&self, site: UseSite, v: ValueId) -> bool {
        if !self.is_const_zero(v) {
            return false;
        }
        match self.table.const_use(site) {
            Some(t) => t.is_reference(),
            None => self.hint(v) == TypeHint::Null || self.table.value(v).is_reference(),
        }
    }

    fn base_of(&mut self, v: ValueId) -> Base {
        let Some(value) = self.ir.value(v) else {
            return Base::Fixed(Nullability::Unknown);
        };
        // A `const 0` with a `Null` hint or a reference value type (including from a debug
        // local binding) is `null`.
        if self.is_null_const(v) {
            return Base::Fixed(Nullability::Nullable);
        }
        if self.is_prim(v) {
            return Base::Fixed(Nullability::NotNull);
        }
        match value.def {
            Def::Param(k) => {
                let k = usize::from(k);
                if k == 0 && self.has_this {
                    return Base::Fixed(Nullability::NotNull);
                }
                let slot = self.decl.kotlin.as_ref().and_then(|d| d.params.get(k));
                Base::Fixed(slot.map_or(Nullability::Unknown, KotlinSlot::flow_nullability))
            }
            Def::Phi(_) => Base::Phi,
            Def::Exception(_) => Base::Fixed(Nullability::NotNull),
            Def::Inst(i) => {
                let Some(op) = self.ir.inst(i).map(|x| &x.op) else {
                    return Base::Fixed(Nullability::Unknown);
                };
                Base::Fixed(match *op {
                    Op::Const {
                        value:
                            ConstValue::String(_)
                            | ConstValue::Text(_)
                            | ConstValue::Class(_)
                            | ConstValue::MethodHandle(_)
                            | ConstValue::MethodType(_),
                        ..
                    }
                    | Op::NewInstance { .. }
                    | Op::NewArray { .. }
                    | Op::FilledNewArray { .. }
                    | Op::Exception { .. } => Nullability::NotNull,
                    Op::CheckCast { .. } => return Base::Cast,
                    Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    } => self
                        .sigs
                        .kotlin_method(m)
                        .map_or(Nullability::Unknown, |d| d.ret.flow_nullability()),
                    Op::InstanceGet { field, .. }
                    | Op::StaticGet {
                        field: FieldTarget::Field(field),
                        ..
                    } => self.field_nullability(field),
                    _ => Nullability::Unknown,
                })
            }
        }
    }

    /// What a read of `field` gives: the method's own facts about the backing fields it
    /// reads first, then the unit's.
    fn field_nullability(&mut self, field: dexrs_model::FieldId) -> Nullability {
        let own = if let Some(d) = self.decl.kotlin.as_ref() {
            if d.fields.len() <= FIELD_INDEX_MIN {
                d.fields
                    .iter()
                    .find(|(f, _)| *f == field)
                    .map(|(_, s)| s.flow_nullability())
            } else {
                if self.field_index.is_none() {
                    let _ = self.charge(d.fields.len());
                    let mut index: Vec<(dexrs_model::FieldId, Nullability)> = d
                        .fields
                        .iter()
                        .map(|(f, s)| (*f, s.flow_nullability()))
                        .collect();
                    index.sort_by_key(|&(f, _)| f);
                    index.dedup_by_key(|x| x.0);
                    self.field_index = Some(index);
                }
                self.field_index.as_deref().and_then(|idx| {
                    idx.binary_search_by_key(&field, |&(f, _)| f)
                        .ok()
                        .and_then(|i| idx.get(i))
                        .map(|&(_, n)| n)
                })
            }
        } else {
            None
        };
        own.unwrap_or_else(|| {
            self.sigs
                .kotlin_field(field)
                .map_or(Nullability::Unknown, KotlinSlot::flow_nullability)
        })
    }

    fn is_tracked(&self, v: ValueId) -> bool {
        self.tracked.get(v.index()).copied().unwrap_or(false)
    }

    // ---- step 2: block states ----

    /// The values instruction `i` proves non-null once it completes: the first argument of
    /// a null-check call, the receiver of a call that has one, the object of a field
    /// access, the array of an array access, the object of a monitor instruction.
    fn checked_by(&self, op: &Op) -> Option<ValueId> {
        match *op {
            Op::Invoke {
                kind, target, args, ..
            } => {
                let first = self.ir.operands_of(args).first().copied()?;
                let null_check =
                    matches!(target, InvokeTarget::Method(m) if self.sigs.is_null_check(m));
                let receiver = !matches!(kind, InvokeKind::Static | InvokeKind::Custom);
                (null_check || receiver).then_some(first)
            }
            Op::InstanceGet { obj, .. }
            | Op::InstancePut { obj, .. }
            | Op::MonitorEnter { obj }
            | Op::MonitorExit { obj } => Some(obj),
            Op::ArrayGet { array, .. }
            | Op::ArrayPut { array, .. }
            | Op::ArrayLength { array, .. }
            | Op::FillArrayData { array, .. } => Some(array),
            _ => None,
        }
    }

    /// Records `known` about `v` in `state`.
    fn set(&mut self, state: &mut State, v: ValueId, known: Known) -> Result<(), Exhausted> {
        if !self.is_tracked(v) {
            return Ok(());
        }
        match state.binary_search_by_key(&v, |&(x, _)| x) {
            Ok(i) => {
                if let Some(e) = state.get_mut(i) {
                    e.1 = known;
                }
                self.charge(1)
            }
            Err(i) => {
                self.charge(1 + state.len() - i)?;
                state.insert(i, (v, known));
                Ok(())
            }
        }
    }

    /// `state` after the instructions of block `b`, calling `each` with the state before
    /// each instruction.
    fn through(
        &mut self,
        b: usize,
        mut state: State,
        mut each: impl FnMut(&mut Self, InstId, &State) -> Result<(), Exhausted>,
    ) -> Result<State, Exhausted> {
        let ir = self.ir;
        let Some(block) = ir.blocks.get(b) else {
            return Ok(state);
        };
        for &i in &block.insts {
            self.charge(1)?;
            let Some(inst) = ir.inst(i) else { continue };
            each(self, i, &state)?;
            if let Some(v) = self.checked_by(&inst.op) {
                self.set(&mut state, v, Known::NotNull)?;
            }
        }
        Ok(state)
    }

    /// The value a null test of block `b`'s terminator tests, with what its taken edge
    /// knows about it: `Null` for `== null`, `NotNull` for `!= null`.
    fn null_test(&self, b: usize, term: &Terminator) -> Option<(ValueId, Known)> {
        let Terminator::If { cond, lhs, rhs, .. } = *term else {
            return None;
        };
        let taken = match cond {
            Cond::Eq => Known::Null,
            Cond::Ne => Known::NotNull,
            _ => return None,
        };
        let bid = dexrs_ir::BlockId::from_index(b)?;
        let term_site = |slot| UseSite {
            at: UseAt::Term(bid),
            slot,
        };
        let tested = match rhs {
            None => lhs,
            Some(r) if self.is_null_const_at(term_site(1), r) => lhs,
            Some(r) if self.is_null_const_at(term_site(0), lhs) => r,
            Some(_) => return None,
        };
        if self.is_prim(tested) || self.is_const_zero(tested) {
            return None;
        }
        Some((tested, taken))
    }

    /// When `term` tests the boolean result of `Op::InstanceOf { obj, .. }` against zero,
    /// returns `(obj, taken_is_instance)`: `taken_is_instance` is `true` when `IfTrue`
    /// means `obj instanceof T` (and therefore `obj != null` by JVMS §6.5 `instanceof`).
    fn instanceof_test(&self, term: &Terminator) -> Option<(ValueId, bool)> {
        let Terminator::If { cond, lhs, rhs, .. } = *term else {
            return None;
        };
        let taken_is_instance = match cond {
            Cond::Ne => true,
            Cond::Eq => false,
            _ => return None,
        };
        let flag = match rhs {
            None => lhs,
            Some(r) if self.is_const_zero(r) => lhs,
            Some(r) if self.is_const_zero(lhs) => r,
            Some(_) => return None,
        };
        let inst = self.ir.value(flag)?.def.inst()?;
        let Op::InstanceOf { obj, .. } = self.ir.inst(inst)?.op else {
            return None;
        };
        if self.is_prim(obj) || self.is_const_zero(obj) {
            return None;
        }
        Some((obj, taken_is_instance))
    }

    /// The single extra fact edge `edge` of block `b`'s terminator adds beyond `out`, if
    /// any (for a tracked value).
    fn edge_fact(&self, b: usize, term: &Terminator, edge: EdgeKind) -> Option<(ValueId, Known)> {
        if !matches!(edge, EdgeKind::IfTrue | EdgeKind::IfFalse) {
            return None;
        }
        let fact = if let Some((v, taken)) = self.null_test(b, term) {
            let known = match (edge, taken) {
                (EdgeKind::IfTrue, k) => k,
                (_, Known::Null) => Known::NotNull,
                (_, Known::NotNull) => Known::Null,
            };
            Some((v, known))
        } else if let Some((obj, taken_is_instance)) = self.instanceof_test(term) {
            let is_instance = matches!(
                (edge, taken_is_instance),
                (EdgeKind::IfTrue, true) | (EdgeKind::IfFalse, false)
            );
            is_instance.then_some((obj, Known::NotNull))
        } else {
            None
        };
        fact.filter(|&(v, _)| self.is_tracked(v))
    }

    /// The state on the edge of kind `edge` leaving block `b` whose entry state is `entry`
    /// and whose state after its instructions is `out`.
    fn edge_state(
        &mut self,
        b: usize,
        term: &Terminator,
        edge: EdgeKind,
        entry: &State,
        out: &State,
    ) -> Result<State, Exhausted> {
        self.charge(1usize.saturating_add(out.len().max(entry.len())))?;
        if matches!(edge, EdgeKind::Catch(_)) {
            Ok(entry.clone())
        } else {
            let mut s = out.clone();
            if let Some((v, known)) = self.edge_fact(b, term, edge) {
                self.set(&mut s, v, known)?;
            }
            Ok(s)
        }
    }

    /// The entry state of every block reachable from the entry, `None` for the others.
    fn block_states(&mut self) -> Result<Vec<Option<State>>, Exhausted> {
        let ir = self.ir;
        let nb = ir.blocks.len();
        self.charge(nb)?;
        let mut states: Vec<Option<State>> = vec![None; nb];
        let mut queued = vec![false; nb];
        let mut queue = std::collections::VecDeque::new();
        let entry = ir.entry.index();
        if entry >= nb {
            return Ok(states);
        }
        if let Some(s) = states.get_mut(entry) {
            *s = Some(State::new());
        }
        queue.push_back(entry);
        if let Some(q) = queued.get_mut(entry) {
            *q = true;
        }
        while let Some(b) = queue.pop_front() {
            if let Some(q) = queued.get_mut(b) {
                *q = false;
            }
            let Some(block) = ir.blocks.get(b) else {
                continue;
            };
            let Some(entry_state) = states.get(b).cloned().flatten() else {
                continue;
            };
            self.charge(1usize.saturating_add(entry_state.len()))?;
            let out = self.through(b, entry_state.clone(), |_, _, _| Ok(()))?;
            for succ in &block.succs {
                let edge = self.edge_state(b, &block.term, succ.edge, &entry_state, &out)?;
                let t = succ.block.index();
                let Some(slot) = states.get_mut(t) else {
                    continue;
                };
                let changed = match slot {
                    None => {
                        *slot = Some(edge);
                        true
                    }
                    Some(old) => {
                        let met = meet(old, &edge);
                        let work = old.len().saturating_add(edge.len());
                        let changed = met.len() != old.len() || met != *old;
                        *old = met;
                        self.charge(work)?;
                        changed
                    }
                };
                if changed && !queued.get(t).copied().unwrap_or(true) {
                    if let Some(q) = queued.get_mut(t) {
                        *q = true;
                    }
                    queue.push_back(t);
                }
            }
        }
        Ok(states)
    }

    // ---- step 3: phis, casts and use sites ----

    /// One more walk of every reachable block: the dependencies of the phis and casts, and
    /// every use whose point or constant-use fact is known.
    fn collect(&mut self, states: &[Option<State>]) -> Result<(Vec<Dep>, Vec<UseFact>), Exhausted> {
        let ir = self.ir;
        let nb = ir.blocks.len();
        self.charge(nb)?;
        let mut deps = Vec::new();
        let mut uses = Vec::new();
        let mut out_states: Vec<Option<State>> = vec![None; nb];
        for (b, block) in ir.blocks.iter().enumerate() {
            let Some(entry) = states.get(b).and_then(Option::as_ref) else {
                continue;
            };
            self.charge(1usize.saturating_add(entry.len()))?;
            let out = self.through(b, entry.clone(), |flow, i, state| {
                let Some(inst) = ir.inst(i) else {
                    return Ok(());
                };
                if matches!(inst.op, Op::Phi { .. }) {
                    // A phi's operands are read on the edges (below).
                    return Ok(());
                }
                for (slot, v) in ir.uses_of(inst).enumerate() {
                    flow.charge(1)?;
                    let site = UseSite {
                        at: UseAt::Inst(i),
                        slot: u32::try_from(slot).unwrap_or(u32::MAX),
                    };
                    let known = if let Some(k) = flow.const_zero_at(site, v) {
                        Some(k)
                    } else if flow.is_tracked(v) {
                        lookup(state, v)
                    } else {
                        None
                    };
                    if let Some(k) = known {
                        uses.push((site, v, k));
                    }
                }
                if let Op::CheckCast { dst, obj, .. } = inst.op {
                    if matches!(flow.base.get(dst.index()), Some(Base::Cast)) {
                        let cast_site = UseSite {
                            at: UseAt::Inst(i),
                            slot: 0,
                        };
                        let known = flow
                            .const_zero_at(cast_site, obj)
                            .or_else(|| lookup(state, obj));
                        deps.push(Dep {
                            dst,
                            arg: obj,
                            known,
                            site: None,
                        });
                    }
                }
                Ok(())
            })?;
            // The terminator's operands see the state after the instructions.
            if let Some(bid) = dexrs_ir::BlockId::from_index(b) {
                for (slot, v) in block.term.uses().into_iter().enumerate() {
                    let Some(v) = v else { continue };
                    self.charge(1)?;
                    let site = UseSite {
                        at: UseAt::Term(bid),
                        slot: u32::try_from(slot).unwrap_or(u32::MAX),
                    };
                    let known = if let Some(k) = self.const_zero_at(site, v) {
                        Some(k)
                    } else if self.is_tracked(v) {
                        lookup(&out, v)
                    } else {
                        None
                    };
                    if let Some(k) = known {
                        uses.push((site, v, k));
                    }
                }
            }
            if let Some(slot) = out_states.get_mut(b) {
                *slot = Some(out);
            }
        }
        // The phi operands of every reachable block that actually holds phis, walking
        // `target.preds` directly without cloning predecessor states.
        for (t, target) in ir.blocks.iter().enumerate() {
            if states.get(t).and_then(Option::as_ref).is_none() {
                continue;
            }
            if !target
                .insts
                .first()
                .is_some_and(|&i| matches!(ir.inst(i).map(|x| &x.op), Some(Op::Phi { .. })))
            {
                continue;
            }
            for (pred_idx, pred) in target.preds.iter().enumerate() {
                self.charge(1)?;
                let pb = pred.block.index();
                let (Some(p_entry), Some(p_out), Some(p_block)) = (
                    states.get(pb).and_then(Option::as_ref),
                    out_states.get(pb).and_then(Option::as_ref),
                    ir.blocks.get(pb),
                ) else {
                    continue;
                };
                let edge_override = self.edge_fact(pb, &p_block.term, pred.edge);
                let base_state = match pred.edge {
                    EdgeKind::Catch(_) => p_entry,
                    _ => p_out,
                };
                for &i in &target.insts {
                    let Some(Op::Phi { dst, args }) = ir.inst(i).map(|x| x.op) else {
                        break;
                    };
                    self.charge(1)?;
                    let Some(&arg) = ir.operands_of(args).get(pred_idx) else {
                        continue;
                    };
                    let site = UseSite {
                        at: UseAt::Inst(i),
                        slot: u32::try_from(pred_idx).unwrap_or(u32::MAX),
                    };
                    let known = if let Some(k) = self.const_zero_at(site, arg) {
                        Some(k)
                    } else if let Some((ov, ok)) = edge_override {
                        if ov == arg {
                            Some(ok)
                        } else if self.is_tracked(arg) {
                            lookup(base_state, arg)
                        } else {
                            None
                        }
                    } else if self.is_tracked(arg) {
                        lookup(base_state, arg)
                    } else {
                        None
                    };
                    if matches!(self.base.get(dst.index()), Some(Base::Phi)) {
                        deps.push(Dep {
                            dst,
                            arg,
                            known,
                            site: Some(site),
                        });
                    } else if let Some(k) = known {
                        uses.push((site, arg, k));
                    }
                }
            }
        }
        Ok((deps, uses))
    }

    /// The facts of every value: the base facts, with the phis and casts solved from the
    /// optimistic `NotNull` upwards.
    fn fixpoint(&mut self, deps: &[Dep]) -> Result<Vec<Nullability>, Exhausted> {
        let n = self.base.len();
        self.charge(n.saturating_add(deps.len()))?;
        let mut facts: Vec<Nullability> = self
            .base
            .iter()
            .map(|b| match b {
                Base::Fixed(x) => *x,
                // Unreachable phis and casts, which no dependency names, stay `Unknown`.
                Base::Phi | Base::Cast => Nullability::Unknown,
            })
            .collect();
        // The dependencies of each phi or cast, and the phis and casts each value feeds.
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut users: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (k, d) in deps.iter().enumerate() {
            if let Some(l) = of.get_mut(d.dst.index()) {
                l.push(k);
            }
            if d.known.is_none() {
                if let Some(u) = users.get_mut(d.arg.index()) {
                    u.push(d.dst.index());
                }
            }
        }
        let mut queue = std::collections::VecDeque::new();
        let mut queued = vec![false; n];
        for (v, l) in of.iter().enumerate() {
            if !l.is_empty() && matches!(self.base.get(v), Some(Base::Phi | Base::Cast)) {
                if let Some(f) = facts.get_mut(v) {
                    *f = Nullability::NotNull;
                }
                queue.push_back(v);
                if let Some(q) = queued.get_mut(v) {
                    *q = true;
                }
            }
        }
        while let Some(v) = queue.pop_front() {
            if let Some(q) = queued.get_mut(v) {
                *q = false;
            }
            let list = of.get(v).map_or(&[][..], Vec::as_slice);
            self.charge(list.len().saturating_add(1))?;
            let mut acc = Nullability::NotNull;
            for &k in list {
                let Some(d) = deps.get(k) else { continue };
                let operand = match d.known {
                    Some(k) => k.nullability(),
                    None => facts
                        .get(d.arg.index())
                        .copied()
                        .unwrap_or(Nullability::Unknown),
                };
                acc = join(acc, operand);
            }
            let old = facts.get(v).copied().unwrap_or(Nullability::Unknown);
            let new = join(old, acc);
            if new != old {
                if let Some(f) = facts.get_mut(v) {
                    *f = new;
                }
                let feeds = users.get(v).map_or(&[][..], Vec::as_slice);
                self.charge(feeds.len())?;
                for &u in feeds {
                    if !queued.get(u).copied().unwrap_or(true) {
                        if let Some(q) = queued.get_mut(u) {
                            *q = true;
                        }
                        queue.push_back(u);
                    }
                }
            }
        }
        Ok(facts)
    }
}

/// What `state` knows about `v`.
fn lookup(state: &State, v: ValueId) -> Option<Known> {
    state
        .binary_search_by_key(&v, |&(x, _)| x)
        .ok()
        .and_then(|i| state.get(i))
        .map(|&(_, k)| k)
}

/// The facts both states hold.
fn meet(a: &State, b: &State) -> State {
    let mut out = Vec::with_capacity(a.len().min(b.len()));
    let (mut i, mut j) = (0, 0);
    while let (Some(&(x, kx)), Some(&(y, ky))) = (a.get(i), b.get(j)) {
        match x.cmp(&y) {
            core::cmp::Ordering::Less => i += 1,
            core::cmp::Ordering::Greater => j += 1,
            core::cmp::Ordering::Equal => {
                if kx == ky {
                    out.push((x, kx));
                }
                i += 1;
                j += 1;
            }
        }
    }
    out
}
