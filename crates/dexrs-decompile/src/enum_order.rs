//! What the class-level fallback reads from an enum's `<clinit>` (`docs/DECOMPILE.md` §11):
//! the order of its constants and the constant-body class each constant is an instance of.
//! The order is the ordinal argument `<clinit>` passes for each constant, else the order of
//! the constants array `<clinit>` builds. The DEX lists fields sorted by name, so their
//! order is kept only when `<clinit>` tells neither (its lift fails, or neither can be
//! read), and the report says so.
//!
//! - **Ordinals.** Each `ACC_ENUM` field `<clinit>` stores is assigned a fresh instance of
//!   the enum or of one of its subclasses, whose constructor call is followed (through
//!   `this(..)` and `super(..)` calls, at most [`MAX_CHAIN`] constructors deep) to the
//!   `java.lang.Enum(String, int)` call: the ordinal reaching it is a parameter of the
//!   called constructor (javac's and d8's second one, wherever R8 moved it) or a constant
//!   (R8 propagates the ordinal of a constant built through a constructor of its own).
//!   Only the calls the verifier allows are followed: the constructor called on `new C` is
//!   one of `C`'s, and a constructor of class `D` delegates to one of `D`'s (`this(..)`) or
//!   of its direct superclass (`super(..)`). The ordinals are used when every constant has
//!   one and no two are equal; gaps are allowed (R8 removes the field of a constant nothing
//!   reads, keeping its instance).
//! - **Array.** Otherwise the array `<clinit>` stores into a static field typed as an
//!   array of the enum (javac's `$VALUES`, renamed by R8), built in `<clinit>` or in a
//!   static method of the enum taking nothing that `<clinit>` calls (javac's `$values()`):
//!   `new E[n]` with constant-index stores or `filled-new-array`, its elements the
//!   constants' instances or reads of their fields. It is used when it holds every constant
//!   exactly once.
//!
//! **Cost.** `<clinit>` and each `$values()` callee are read in a constant number of passes;
//! the methods read beyond the unit's own IRs come from [`OnDemand`], which lifts each once
//! per unit, and every instruction visited is charged to its unit-level fuel. The result is
//! computed once per enum and unit ([`OnDemand::enum_facts`]), whatever the number of
//! finish rounds.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::rc::Rc;

use dexrs_ir::{
    ConstValue, Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{FieldId, MethodId, TypeId};

use crate::driver::Cx;

/// The longest constructor chain followed from a constant's creation to
/// `java.lang.Enum(String, int)`: the enum's constructor, an access constructor, a constant
/// body's constructor and the one it delegates to.
const MAX_CHAIN: usize = 6;

/// Where the order of an enum's constants came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConstantOrder {
    /// The ordinal argument `<clinit>` passes for each constant.
    Ordinal,
    /// The constants array `<clinit>` builds.
    Array,
    /// Neither could be read: the DEX field order, sorted by name.
    Fields,
    /// The enum has no constants (R8 removes the fields of constants nothing reads; an
    /// enum constant body R8 moved out of its enum's unit has none either).
    None,
}

impl ConstantOrder {
    /// The report's name of the source (`ordinal`, `array`, `fields`).
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Ordinal => "ordinal",
            Self::Array => "array",
            Self::Fields => "fields",
            Self::None => "none",
        }
    }
}

/// What the class-level fallback reads from an enum's `<clinit>`.
#[derive(Clone, Debug)]
pub(crate) struct EnumFacts {
    /// The constants, in ordinal order when [`order`](Self::order) says so.
    pub constants: Vec<FieldId>,
    /// Where their order came from.
    pub order: ConstantOrder,
    /// The class of the instance `<clinit>` assigns to each constant's field, when it is
    /// not the enum itself (a constant body).
    pub bodies: BTreeMap<FieldId, TypeId>,
    /// Whether `<clinit>` has an IR (it has code that lifts).
    pub readable: bool,
}

/// An IR the class-level fallback reads: one of the unit's, or one lifted on demand.
pub(crate) enum IrRef<'c> {
    /// From the unit's facts.
    Unit(&'c MethodIr),
    /// Lifted by [`OnDemand`].
    Lifted(Rc<MethodIr>),
}

impl Deref for IrRef<'_> {
    type Target = MethodIr;

    fn deref(&self) -> &MethodIr {
        match self {
            Self::Unit(ir) => ir,
            Self::Lifted(ir) => ir,
        }
    }
}

/// The IRs the class-level fallback reads beyond the unit's facts, and what it computed
/// from them, kept for the whole unit (every enum, every finish round). A method of the
/// unit without an IR in the facts is lifted only when it was forced to the bytecode tier
/// (a lift that failed would fail again), on its own lift budget like the unit's other
/// methods; a method outside the unit is lifted on [`fuel`](Self::fuel), one budget for
/// the whole unit, which the analyses charge too. Each method is lifted at most once.
pub(crate) struct OnDemand {
    lifted: RefCell<BTreeMap<MethodId, Option<Rc<MethodIr>>>>,
    fuel: Cell<Fuel>,
    enums: RefCell<BTreeMap<TypeId, Rc<EnumFacts>>>,
}

impl OnDemand {
    /// An empty cache whose unit-level fuel is `budget`.
    pub(crate) fn new(budget: u64) -> Self {
        Self {
            lifted: RefCell::new(BTreeMap::new()),
            fuel: Cell::new(Fuel::new(budget)),
            enums: RefCell::new(BTreeMap::new()),
        }
    }

    /// Charges `units` to the unit-level fuel; whether it had them.
    pub(crate) fn charge(&self, units: usize) -> bool {
        let mut fuel = self.fuel.get();
        let ok = fuel
            .consume(u64::try_from(units).unwrap_or(u64::MAX))
            .is_ok();
        self.fuel.set(fuel);
        ok
    }

    /// The IR of method `m`, when it has code that lifts: the unit's own, else lifted once.
    pub(crate) fn ir<'c>(&self, cx: &'c Cx<'_, '_>, m: MethodId) -> Option<IrRef<'c>> {
        if let Some(ir) = cx.facts_ir(m) {
            return Some(IrRef::Unit(ir));
        }
        if let Some(known) = self.lifted.borrow().get(&m) {
            return known.clone().map(IrRef::Lifted);
        }
        let s = cx.program.symbols();
        let in_unit = s
            .get_method(m)
            .and_then(|x| cx.program.class_id(x.class))
            .is_some_and(|c| cx.info(c).is_some());
        let ir = if in_unit {
            cx.opts
                .force_fallback
                .contains(&m)
                .then(|| {
                    dexrs_lift::lift_method(cx.program, m, &mut Fuel::new(cx.opts.budgets.lift))
                        .ok()
                })
                .flatten()
        } else {
            let mut fuel = self.fuel.get();
            let r = dexrs_lift::lift_method(cx.program, m, &mut fuel).ok();
            self.fuel.set(fuel);
            r
        };
        let ir = ir.map(Rc::new);
        self.lifted.borrow_mut().insert(m, ir.clone());
        ir.map(IrRef::Lifted)
    }

    /// The facts of enum `enum_ty` whose `<clinit>` is `clinit` and whose constants, in DEX
    /// order, are `constants`; computed on the first call for the enum.
    pub(crate) fn enum_facts(
        &self,
        cx: &Cx<'_, '_>,
        enum_ty: TypeId,
        clinit: Option<MethodId>,
        constants: &[FieldId],
    ) -> Rc<EnumFacts> {
        if let Some(f) = self.enums.borrow().get(&enum_ty) {
            return Rc::clone(f);
        }
        let facts = Rc::new(analyse(cx, self, enum_ty, clinit, constants));
        self.enums.borrow_mut().insert(enum_ty, Rc::clone(&facts));
        facts
    }
}

/// [`OnDemand::enum_facts`], computed.
fn analyse(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    enum_ty: TypeId,
    clinit: Option<MethodId>,
    constants: &[FieldId],
) -> EnumFacts {
    let ir = clinit.and_then(|m| od.ir(cx, m));
    let Some(ir) = ir else {
        return EnumFacts {
            constants: constants.to_vec(),
            order: if constants.is_empty() {
                ConstantOrder::None
            } else {
                ConstantOrder::Fields
            },
            bodies: BTreeMap::new(),
            readable: false,
        };
    };
    let set: BTreeSet<FieldId> = constants.iter().copied().collect();
    let bodies = bodies(&ir, enum_ty, &set);
    let (constants, order) = order(cx, od, enum_ty, &ir, constants, &set);
    EnumFacts {
        constants,
        order,
        bodies,
        readable: true,
    }
}

/// The class of the instance `<clinit>` assigns to each constant of `constants`, when it
/// is not the enum.
fn bodies(
    ir: &MethodIr,
    enum_ty: TypeId,
    constants: &BTreeSet<FieldId>,
) -> BTreeMap<FieldId, TypeId> {
    let mut out = BTreeMap::new();
    for inst in &ir.insts {
        let Op::StaticPut { field, value, .. } = inst.op else {
            continue;
        };
        if !constants.contains(&field) {
            continue;
        }
        if let Some(alloc) = new_instance(ir, value) {
            if alloc != enum_ty {
                out.insert(field, alloc);
            }
        }
    }
    out
}

/// Orders `constants`, the `ACC_ENUM` static fields of enum `enum_ty` in DEX order, by its
/// `<clinit>` IR `ir`.
fn order(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    enum_ty: TypeId,
    ir: &MethodIr,
    constants: &[FieldId],
    set: &BTreeSet<FieldId>,
) -> (Vec<FieldId>, ConstantOrder) {
    if constants.is_empty() {
        return (Vec::new(), ConstantOrder::None);
    }
    if let Some(order) = by_ordinal(cx, od, ir, set) {
        return (order, ConstantOrder::Ordinal);
    }
    if let Some(order) = by_array(cx, od, ir, enum_ty, set) {
        return (order, ConstantOrder::Array);
    }
    (constants.to_vec(), ConstantOrder::Fields)
}

/// The constant `int` value `v` is, when it is one.
fn const_int(ir: &MethodIr, v: ValueId) -> Option<i32> {
    let i = ir.value(v)?.def.inst()?;
    match ir.inst(i)?.op {
        Op::Const {
            value: ConstValue::I32(c),
            ..
        } => Some(c),
        _ => None,
    }
}

/// The parameter position (`this` is 0) value `v` is, when it is a parameter.
fn param(ir: &MethodIr, v: ValueId) -> Option<usize> {
    match ir.value(v)?.def {
        Def::Param(k) => Some(usize::from(k)),
        _ => None,
    }
}

/// What reaches the ordinal parameter of `java.lang.Enum(String, int)` from a constructor.
#[derive(Clone, Copy, Debug)]
enum OrdinalSource {
    /// The constructor's parameter at this position (`this` is 0).
    Param(usize),
    /// This constant.
    Const(i32),
}

/// Whether `m` is `java.lang.Enum.<init>(String, int)`.
fn is_enum_init(cx: &Cx<'_, '_>, m: MethodId) -> bool {
    let s = cx.program.symbols();
    let Some(sym) = s.get_method(m) else {
        return false;
    };
    s.type_desc(sym.class) == "Ljava/lang/Enum;"
        && s.get_string(sym.name) == Some("<init>")
        && s.get_proto(sym.proto).is_some_and(|p| {
            matches!(
                (p.params.first(), p.params.get(1), p.params.len()),
                (Some(&a), Some(&b), 2)
                    if s.type_desc(a) == "Ljava/lang/String;" && s.type_desc(b) == "I"
            )
        })
}

/// Whether `m` is a constructor (`<init>`), with its class.
fn ctor_class(cx: &Cx<'_, '_>, m: MethodId) -> Option<TypeId> {
    let s = cx.program.symbols();
    let sym = s.get_method(m)?;
    (s.get_string(sym.name) == Some("<init>")).then_some(sym.class)
}

/// The constructor call constructor `ir` of class `own` makes on `this`: the first direct
/// `<init>` call whose receiver is parameter 0 and whose class is `own` (`this(..)`) or
/// its direct superclass (`super(..)`), the only ones the verifier accepts.
fn this_ctor_call(cx: &Cx<'_, '_>, ir: &MethodIr, own: TypeId) -> Option<(MethodId, Vec<ValueId>)> {
    let sup = cx.program.class(own).and_then(|d| d.superclass);
    ir.insts.iter().find_map(|inst| {
        let Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            return None;
        };
        let class = ctor_class(cx, m)?;
        let args = ir.operands_of(args);
        let allowed = class == own || Some(class) == sup;
        (allowed && args.first().and_then(|&v| param(ir, v)) == Some(0)).then(|| (m, args.to_vec()))
    })
}

/// What reaches `java.lang.Enum(String, int)`'s ordinal from constructor `ctor`, `depth`
/// constructors down the chain; `None` when it cannot be told. A constructor met again
/// while its own source is being traced (a `this(..)` cycle) has none.
fn ordinal_source(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    ctor: MethodId,
    depth: usize,
    memo: &mut BTreeMap<MethodId, Option<OrdinalSource>>,
) -> Option<OrdinalSource> {
    if is_enum_init(cx, ctor) {
        return Some(OrdinalSource::Param(2));
    }
    if depth >= MAX_CHAIN {
        return None;
    }
    if let Some(known) = memo.get(&ctor) {
        return *known;
    }
    // The sentinel a cycle reads back.
    memo.insert(ctor, None);
    let found = delegated_ordinal(cx, od, ctor, depth, memo);
    memo.insert(ctor, found);
    found
}

/// [`ordinal_source`] of a constructor other than `Enum`'s: what its own constructor call
/// passes on.
fn delegated_ordinal(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    ctor: MethodId,
    depth: usize,
    memo: &mut BTreeMap<MethodId, Option<OrdinalSource>>,
) -> Option<OrdinalSource> {
    let own = ctor_class(cx, ctor)?;
    let ir = od.ir(cx, ctor)?;
    if !od.charge(ir.insts.len()) {
        return None;
    }
    let (next, args) = this_ctor_call(cx, &ir, own)?;
    // What each argument is.
    let read: Vec<(Option<usize>, Option<i32>)> = args
        .iter()
        .map(|&v| (param(&ir, v), const_int(&ir, v)))
        .collect();
    drop(ir);
    match ordinal_source(cx, od, next, depth + 1, memo)? {
        OrdinalSource::Const(c) => Some(OrdinalSource::Const(c)),
        OrdinalSource::Param(k) => match *read.get(k)? {
            (Some(p), _) => Some(OrdinalSource::Param(p)),
            (None, Some(c)) => Some(OrdinalSource::Const(c)),
            (None, None) => None,
        },
    }
}

/// The class of the fresh object `v` of `ir` is, when a `NewInstance` defines it.
fn new_instance(ir: &MethodIr, v: ValueId) -> Option<TypeId> {
    let i = ir.value(v)?.def.inst()?;
    match ir.inst(i)?.op {
        Op::NewInstance { ty, .. } => Some(ty),
        _ => None,
    }
}

/// The constants in ordinal order, when every constant stored in `<clinit>` has a known,
/// distinct ordinal.
fn by_ordinal(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    ir: &MethodIr,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    if !od.charge(ir.insts.len().saturating_mul(2)) {
        return None;
    }
    // The constructor call on each fresh object, in one pass: a constructor of the
    // allocated class.
    let mut ctor_calls: BTreeMap<ValueId, (MethodId, Vec<ValueId>)> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        {
            let args = ir.operands_of(args);
            let Some(&recv) = args.first() else { continue };
            let Some(alloc) = new_instance(ir, recv) else {
                continue;
            };
            if ctor_class(cx, m) == Some(alloc) {
                ctor_calls.entry(recv).or_insert_with(|| (m, args.to_vec()));
            }
        }
    }
    let mut memo: BTreeMap<MethodId, Option<OrdinalSource>> = BTreeMap::new();
    let mut ordinals: BTreeMap<FieldId, i32> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::StaticPut { field, value, .. } = inst.op else {
            continue;
        };
        if !constants.contains(&field) {
            continue;
        }
        let (ctor, args) = ctor_calls.get(&value)?;
        let ordinal = match ordinal_source(cx, od, *ctor, 0, &mut memo)? {
            OrdinalSource::Const(c) => c,
            OrdinalSource::Param(k) => const_int(ir, *args.get(k)?)?,
        };
        if ordinals.insert(field, ordinal).is_some() {
            // Assigned twice: which assignment the constant is cannot be told.
            return None;
        }
    }
    if ordinals.len() != constants.len() {
        return None;
    }
    let distinct: BTreeSet<i32> = ordinals.values().copied().collect();
    if distinct.len() != ordinals.len() {
        return None;
    }
    let mut order: Vec<(i32, FieldId)> = ordinals.into_iter().map(|(f, o)| (o, f)).collect();
    order.sort_unstable();
    Some(order.into_iter().map(|(_, f)| f).collect())
}

/// The constants in the order of the array `<clinit>` stores into a static field typed as
/// an array of the enum, when it holds each of them exactly once. Each stored value is
/// tried once, in the order of its first store, and each `$values()` callee is read once.
fn by_array(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    ir: &MethodIr,
    enum_ty: TypeId,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    let s = cx.program.symbols();
    let array_ty = s.array_of(enum_ty)?;
    if !od.charge(ir.insts.len()) {
        return None;
    }
    let mut seen: BTreeSet<ValueId> = BTreeSet::new();
    let stored: Vec<ValueId> = ir
        .insts
        .iter()
        .filter_map(|inst| match inst.op {
            Op::StaticPut { field, value, .. }
                if s.get_field(field)
                    .is_some_and(|f| f.class == enum_ty && f.ty == array_ty) =>
            {
                Some(value)
            }
            _ => None,
        })
        .filter(|v| seen.insert(*v))
        .collect();
    if stored.is_empty() {
        return None;
    }
    let facts = ArrayFacts::of(od, ir, constants)?;
    // The callees already read (without a result: a result ends the search).
    let mut callees: BTreeSet<MethodId> = BTreeSet::new();
    for v in stored {
        if let Some(order) = facts.order(ir, v, constants) {
            return Some(order);
        }
        // `$VALUES = $values()`: the array a static method of the enum returns.
        let Some(m) = static_call(cx, ir, v, enum_ty, array_ty) else {
            continue;
        };
        if !callees.insert(m) {
            continue;
        }
        let found = returned_order(cx, od, m, constants);
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The order of the constants array static method `m` returns.
fn returned_order(
    cx: &Cx<'_, '_>,
    od: &OnDemand,
    m: MethodId,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    let callee = od.ir(cx, m)?;
    if !od.charge(callee.insts.len().saturating_add(callee.blocks.len())) {
        return None;
    }
    let facts = ArrayFacts::of(od, &callee, constants)?;
    let returned: BTreeSet<ValueId> = callee
        .blocks
        .iter()
        .filter_map(|b| match b.term {
            Terminator::Return(Some(r)) => Some(r),
            _ => None,
        })
        .collect();
    returned
        .into_iter()
        .find_map(|r| facts.order(&callee, r, constants))
}

/// The static method of class `owner` taking nothing and returning `ret` whose result `v`
/// is.
fn static_call(
    cx: &Cx<'_, '_>,
    ir: &MethodIr,
    v: ValueId,
    owner: TypeId,
    ret: TypeId,
) -> Option<MethodId> {
    let s = cx.program.symbols();
    let i = ir.value(v)?.def.inst()?;
    let Op::Invoke {
        kind: InvokeKind::Static,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = ir.inst(i)?.op
    else {
        return None;
    };
    let sym = s.get_method(m)?;
    let proto = s.get_proto(sym.proto)?;
    (args.is_empty() && sym.class == owner && proto.params.is_empty() && proto.ret == ret)
        .then_some(m)
}

/// The array facts of one IR, from one pass over its instructions.
struct ArrayFacts {
    /// The constant each value holds: an instance stored into a constant's field, or a read
    /// of a constant's field.
    holds: BTreeMap<ValueId, FieldId>,
    /// The elements stored into each array through constant indices; `None` once a store
    /// uses another index or fills a slot twice.
    slots: BTreeMap<ValueId, Option<BTreeMap<usize, ValueId>>>,
}

impl ArrayFacts {
    /// The facts of `ir`, charged to `od`'s fuel; `None` when it runs out.
    fn of(od: &OnDemand, ir: &MethodIr, constants: &BTreeSet<FieldId>) -> Option<Self> {
        if !od.charge(ir.insts.len()) {
            return None;
        }
        let mut holds: BTreeMap<ValueId, FieldId> = BTreeMap::new();
        let mut slots: BTreeMap<ValueId, Option<BTreeMap<usize, ValueId>>> = BTreeMap::new();
        for inst in &ir.insts {
            match inst.op {
                Op::StaticPut { field, value, .. } if constants.contains(&field) => {
                    if new_instance(ir, value).is_some() {
                        holds.entry(value).or_insert(field);
                    }
                }
                Op::StaticGet { dst, field, .. } if constants.contains(&field) => {
                    holds.insert(dst, field);
                }
                Op::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } => {
                    let entry = slots.entry(array).or_insert_with(|| Some(BTreeMap::new()));
                    let k = const_int(ir, index).and_then(|k| usize::try_from(k).ok());
                    let fine = match (entry.as_mut(), k) {
                        (Some(map), Some(k)) => map.insert(k, value).is_none(),
                        _ => false,
                    };
                    if !fine {
                        *entry = None;
                    }
                }
                _ => {}
            }
        }
        Some(Self { holds, slots })
    }

    /// The constants array `v` of `ir` is, in order: `new E[n]` filled through constant
    /// indices, or `filled-new-array`; elements that are not constants (the instance of a
    /// constant whose field R8 removed) are skipped. `None` unless every constant is in it
    /// exactly once.
    fn order(
        &self,
        ir: &MethodIr,
        v: ValueId,
        constants: &BTreeSet<FieldId>,
    ) -> Option<Vec<FieldId>> {
        let i = ir.value(v)?.def.inst()?;
        let order: Vec<FieldId> = match ir.inst(i)?.op {
            Op::FilledNewArray { elems, .. } => ir
                .operands_of(elems)
                .iter()
                .filter_map(|e| self.holds.get(e).copied())
                .collect(),
            Op::NewArray { .. } => match self.slots.get(&v) {
                Some(Some(slots)) => slots
                    .values()
                    .filter_map(|e| self.holds.get(e).copied())
                    .collect(),
                Some(None) => return None,
                None => Vec::new(),
            },
            _ => return None,
        };
        let distinct: BTreeSet<FieldId> = order.iter().copied().collect();
        (order.len() == constants.len() && distinct.len() == order.len()).then_some(order)
    }
}
