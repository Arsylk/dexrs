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
//!   Only the calls ART allows are followed: the constructor called on `new C` is one of
//!   `C`'s, or of a superclass's when R8 inlined those between them, and a constructor of class `D` delegates to one of `D`'s (`this(..)`) or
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
use dexrs_model::{FieldId, MethodId, Program, Symbols, TypeId};

use crate::driver::Cx;
use crate::stage::{StageIr, StageIrs};

/// What the stage made of a method, for the caches below: `None` when it left the method
/// alone (it is lifted as before), else the cached entry, its cleaned IR or nothing when the
/// stage's rerun failed.
#[allow(
    clippy::option_option,
    reason = "the outer option says whether to lift, the inner one is the cache entry"
)]
fn cleaned_ir(stage: StageIr<'_>) -> Option<Option<std::borrow::Cow<'_, MethodIr>>> {
    match stage {
        StageIr::Left => None,
        StageIr::Cleaned(ir) => Some(Some(ir)),
        StageIr::Failed => Some(None),
    }
}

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

/// Where the analyses of this module read the IRs of methods from, and the fuel they
/// charge their work to: a unit's facts with [`OnDemand`] lifts, or the plan's
/// [`Lifter`].
pub(crate) trait IrSource {
    /// The IR of method `m`, when it has code that lifts.
    fn ir(&self, m: MethodId) -> Option<IrRef<'_>>;

    /// Charges `units` of work; whether the fuel had them.
    fn charge(&self, units: usize) -> bool;
}

/// A unit's IRs: its facts, else [`OnDemand`]'s lifts.
struct UnitIrs<'c, 'p, 'a> {
    cx: &'c Cx<'p, 'a>,
    od: &'c OnDemand,
}

impl IrSource for UnitIrs<'_, '_, '_> {
    fn ir(&self, m: MethodId) -> Option<IrRef<'_>> {
        self.od.ir(self.cx, m)
    }

    fn charge(&self, units: usize) -> bool {
        self.od.charge(units)
    }
}

/// IRs lifted from the program on one budget, each method once: what the plan reads of an
/// enum's `<clinit>` and constructors before any unit has an IR. A method the IR stage
/// cleaned reads as its cleaned IR (`ir_of`, `docs/DEOBF.md` §1.2), which costs the budget
/// nothing.
pub(crate) struct Lifter<'p, 'a> {
    program: &'p Program<'a>,
    irs: &'p StageIrs<'p>,
    lifted: RefCell<BTreeMap<MethodId, Option<Rc<MethodIr>>>>,
    fuel: Cell<Fuel>,
}

impl<'p, 'a> Lifter<'p, 'a> {
    /// A lifter of `program`'s methods whose lifts and analyses share `budget` units, reading
    /// the methods the IR stage cleaned from `irs`.
    pub(crate) fn new(program: &'p Program<'a>, budget: u64, irs: &'p StageIrs<'p>) -> Self {
        Self {
            program,
            irs,
            lifted: RefCell::new(BTreeMap::new()),
            fuel: Cell::new(Fuel::new(budget)),
        }
    }
}

impl IrSource for Lifter<'_, '_> {
    fn ir(&self, m: MethodId) -> Option<IrRef<'_>> {
        if let Some(known) = self.lifted.borrow().get(&m) {
            return known.clone().map(IrRef::Lifted);
        }
        if let Some(cleaned) = cleaned_ir(self.irs.cleaned(self.program, m)) {
            let ir = cleaned.map(|ir| Rc::new(ir.into_owned()));
            self.lifted.borrow_mut().insert(m, ir.clone());
            return ir.map(IrRef::Lifted);
        }
        let mut fuel = self.fuel.get();
        let ir = dexrs_lift::lift_method(self.program, m, &mut fuel)
            .ok()
            .map(Rc::new);
        self.fuel.set(fuel);
        self.lifted.borrow_mut().insert(m, ir.clone());
        ir.map(IrRef::Lifted)
    }

    fn charge(&self, units: usize) -> bool {
        let mut fuel = self.fuel.get();
        let ok = fuel
            .consume(u64::try_from(units).unwrap_or(u64::MAX))
            .is_ok();
        self.fuel.set(fuel);
        ok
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
        if let Some(cleaned) = cleaned_ir(cx.irs.cleaned(cx.program, m)) {
            let ir = cleaned.map(|ir| Rc::new(ir.into_owned()));
            self.lifted.borrow_mut().insert(m, ir.clone());
            return ir.map(IrRef::Lifted);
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
    let src = UnitIrs { cx, od };
    let p = cx.program;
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
    let (constants, order) = order(p, &src, enum_ty, &ir, constants, &set);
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
    p: &Program<'_>,
    src: &dyn IrSource,
    enum_ty: TypeId,
    ir: &MethodIr,
    constants: &[FieldId],
    set: &BTreeSet<FieldId>,
) -> (Vec<FieldId>, ConstantOrder) {
    if constants.is_empty() {
        return (Vec::new(), ConstantOrder::None);
    }
    if let Some(order) = by_ordinal(p, src, ir, set) {
        return (order, ConstantOrder::Ordinal);
    }
    if let Some(order) = by_array(p, src, ir, enum_ty, set) {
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

/// The constant value `v` is as an argument the chain can trace: an `int` or a string (a
/// pool string or a folded `Text` alike, read through `MethodIr::const_string`,
/// `docs/DEOBF.md` §2.2).
fn const_arg(s: &Symbols, ir: &MethodIr, v: ValueId) -> Option<ArgSource> {
    let i = ir.value(v)?.def.inst()?;
    match ir.inst(i)?.op {
        Op::Const {
            value: ConstValue::I32(c),
            ..
        } => Some(ArgSource::Int(c)),
        Op::Const {
            value: ConstValue::String(_) | ConstValue::Text(_),
            ..
        } => ir.const_string(s, v).map(|t| ArgSource::Str(t.into())),
        _ => None,
    }
}

/// What reaches one parameter of `java.lang.Enum(String, int)` from a constructor.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ArgSource {
    /// The constructor's parameter at this position (`this` is 0).
    Param(usize),
    /// This `int` constant.
    Int(i32),
    /// This string constant, as UTF-16 code units.
    Str(Box<[u16]>),
}

/// The position of the name parameter of `java.lang.Enum(String, int)` (`this` is 0).
const NAME_SLOT: usize = 1;

/// The position of the ordinal parameter of `java.lang.Enum(String, int)`.
const ORDINAL_SLOT: usize = 2;

/// Whether `m` is `java.lang.Enum.<init>(String, int)`.
fn is_enum_init(program: &Program<'_>, m: MethodId) -> bool {
    let syms = program.symbols();
    let Some(sym) = syms.get_method(m) else {
        return false;
    };
    syms.type_desc(sym.class) == "Ljava/lang/Enum;"
        && syms.get_string(sym.name) == Some("<init>")
        && syms.get_proto(sym.proto).is_some_and(|pr| {
            matches!(
                (pr.params.first(), pr.params.get(1), pr.params.len()),
                (Some(&name), Some(&ordinal), 2)
                    if syms.type_desc(name) == "Ljava/lang/String;"
                        && syms.type_desc(ordinal) == "I"
            )
        })
}

/// Whether `m` is a constructor (`<init>`), with its class.
fn ctor_class(p: &Program<'_>, m: MethodId) -> Option<TypeId> {
    let s = p.symbols();
    let sym = s.get_method(m)?;
    (s.get_string(sym.name) == Some("<init>")).then_some(sym.class)
}

/// The constructor call constructor `ir` of class `own` makes on `this`: the first direct
/// `<init>` call whose receiver is parameter 0 and whose class is `own` (`this(..)`) or
/// its direct superclass (`super(..)`), the only ones the verifier accepts.
fn this_ctor_call(p: &Program<'_>, ir: &MethodIr, own: TypeId) -> Option<(MethodId, Vec<ValueId>)> {
    let sup = p.class(own).and_then(|d| d.superclass);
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
        let class = ctor_class(p, m)?;
        let args = ir.operands_of(args);
        let allowed = class == own || Some(class) == sup;
        (allowed && args.first().and_then(|&v| param(ir, v)) == Some(0)).then(|| (m, args.to_vec()))
    })
}

/// What reaches parameter `slot` of `java.lang.Enum(String, int)` ([`NAME_SLOT`],
/// [`ORDINAL_SLOT`]) from constructor `ctor`, `depth` constructors down the chain; `None`
/// when it cannot be told. A constructor met again while its own source is being traced (a
/// `this(..)` cycle) has none. `memo` holds the answers for this `slot`.
fn arg_source(
    p: &Program<'_>,
    src: &dyn IrSource,
    ctor: MethodId,
    slot: usize,
    depth: usize,
    memo: &mut BTreeMap<MethodId, Option<ArgSource>>,
) -> Option<ArgSource> {
    if is_enum_init(p, ctor) {
        return Some(ArgSource::Param(slot));
    }
    if depth >= MAX_CHAIN {
        return None;
    }
    if let Some(known) = memo.get(&ctor) {
        return known.clone();
    }
    // The sentinel a cycle reads back.
    memo.insert(ctor, None);
    let found = delegated(p, src, ctor, slot, depth, memo);
    memo.insert(ctor, found.clone());
    found
}

/// [`arg_source`] of a constructor other than `Enum`'s: what its own constructor call
/// passes on.
fn delegated(
    p: &Program<'_>,
    src: &dyn IrSource,
    ctor: MethodId,
    slot: usize,
    depth: usize,
    memo: &mut BTreeMap<MethodId, Option<ArgSource>>,
) -> Option<ArgSource> {
    let own = ctor_class(p, ctor)?;
    let ir = src.ir(ctor)?;
    if !src.charge(ir.insts.len()) {
        return None;
    }
    let (next, args) = this_ctor_call(p, &ir, own)?;
    // What each argument is: a parameter of this constructor, or a constant.
    let read: Vec<Option<ArgSource>> = args
        .iter()
        .map(|&v| {
            param(&ir, v)
                .map(ArgSource::Param)
                .or_else(|| const_arg(p.symbols(), &ir, v))
        })
        .collect();
    drop(ir);
    match arg_source(p, src, next, slot, depth + 1, memo)? {
        ArgSource::Param(k) => read.get(k)?.clone(),
        known => Some(known),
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

/// The constructor call on each fresh object of `ir`, in one pass: the first direct call of
/// a constructor of the allocated class ([`constructs`]) with the object as receiver, and its
/// arguments.
fn creations(
    p: &Program<'_>,
    src: &dyn IrSource,
    ir: &MethodIr,
) -> BTreeMap<ValueId, (MethodId, Vec<ValueId>)> {
    let mut out: BTreeMap<ValueId, (MethodId, Vec<ValueId>)> = BTreeMap::new();
    // Redex's creating methods, each read once: the constructor each forwards to.
    let mut factories: BTreeMap<MethodId, Option<MethodId>> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            dst: Some(dst),
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
        } = inst.op
        {
            let ctor = *factories
                .entry(m)
                .or_insert_with(|| forwarded_ctor(p, src, m));
            if let Some(ctor) = ctor {
                let mut all = vec![dst];
                all.extend_from_slice(ir.operands_of(args));
                out.entry(dst).or_insert((ctor, all));
            }
        }
    }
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
            if ctor_class(p, m).is_some_and(|c| constructs(p, c, alloc)) {
                out.entry(recv).or_insert_with(|| (m, args.to_vec()));
            }
        }
    }
    out
}

/// Whether a constructor of class `ctor` may be called on `new alloc`: `alloc` itself, or
/// one of its next superclasses (at most [`MAX_CHAIN`] up), whose constructor R8 calls
/// directly after inlining the trivial ones below it.
fn constructs(p: &Program<'_>, ctor: TypeId, alloc: TypeId) -> bool {
    std::iter::successors(Some(alloc), |&t| p.class(t).and_then(|d| d.superclass))
        .take(MAX_CHAIN)
        .any(|t| t == ctor)
}

/// The constructor static method `m` forwards to when it is Redex's creating method of an
/// enum: its code creates an instance of its own class, calls a constructor of that class
/// on it with its parameters in order, and returns it, and does nothing else.
fn forwarded_ctor(p: &Program<'_>, src: &dyn IrSource, m: MethodId) -> Option<MethodId> {
    let own = p.symbols().get_method(m)?.class;
    let ir = src.ir(m)?;
    if !src.charge(ir.insts.len()) {
        return None;
    }
    let [b] = ir.blocks.as_slice() else {
        return None;
    };
    let Terminator::Return(Some(ret)) = b.term else {
        return None;
    };
    let mut ctor = None;
    for &i in &b.insts {
        match &ir.inst(i)?.op {
            Op::NewInstance { dst, ty } if *dst == ret && *ty == own => {}
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(c),
                args,
            } if ctor.is_none() && ctor_class(p, *c) == Some(own) => {
                let ops = ir.operands_of(*args);
                let forwards = ops.first() == Some(&ret)
                    && ops.len() == ir.params.len() + 1
                    && ops.iter().skip(1).zip(&ir.params).all(|(a, q)| a == q);
                if !forwards {
                    return None;
                }
                ctor = Some(*c);
            }
            _ => return None,
        }
    }
    ctor
}

/// What reaches parameter `slot` of `java.lang.Enum(String, int)` for each constant of
/// `constants` that `<clinit>` `ir` stores exactly once, a fresh instance created through a
/// constructor chain [`arg_source`] can follow, the value being a constant (a parameter of
/// the first constructor is read from the creation's argument). A constant whose value
/// cannot be told is left out; `None` when the fuel runs out.
fn constant_args(
    p: &Program<'_>,
    src: &dyn IrSource,
    ir: &MethodIr,
    constants: &BTreeSet<FieldId>,
    slot: usize,
) -> Option<BTreeMap<FieldId, ArgSource>> {
    if !src.charge(ir.insts.len().saturating_mul(2)) {
        return None;
    }
    let ctor_calls = creations(p, src, ir);
    let mut memo: BTreeMap<MethodId, Option<ArgSource>> = BTreeMap::new();
    let mut out: BTreeMap<FieldId, Option<ArgSource>> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::StaticPut { field, value, .. } = inst.op else {
            continue;
        };
        if !constants.contains(&field) {
            continue;
        }
        let found = ctor_calls.get(&value).and_then(|(ctor, args)| {
            match arg_source(p, src, *ctor, slot, 0, &mut memo)? {
                ArgSource::Param(k) => const_arg(p.symbols(), ir, *args.get(k)?),
                known => Some(known),
            }
        });
        // Assigned twice: which assignment the constant is cannot be told.
        let twice = out.contains_key(&field);
        out.insert(field, if twice { None } else { found });
    }
    Some(
        out.into_iter()
            .filter_map(|(f, a)| a.map(|a| (f, a)))
            .collect(),
    )
}

/// The constants in ordinal order, when every constant stored in `<clinit>` has a known,
/// distinct ordinal.
fn by_ordinal(
    p: &Program<'_>,
    src: &dyn IrSource,
    ir: &MethodIr,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    let args = constant_args(p, src, ir, constants, ORDINAL_SLOT)?;
    let mut ordinals: BTreeMap<FieldId, i32> = BTreeMap::new();
    for (f, a) in args {
        let ArgSource::Int(o) = a else {
            return None;
        };
        ordinals.insert(f, o);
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

/// The name each constant of `constants` (the static `ACC_ENUM` fields of an enum) is
/// created with by the enum's `<clinit>` `ir`: the string literal that reaches
/// `java.lang.Enum(String, int)`'s name through the constructor chain (`docs/DECOMPILE.md`
/// §2, "Aliases": R8 renames the fields but keeps the strings `name()` returns). A constant
/// stored twice, or whose name is no literal, is left out; so is everything when the fuel
/// of `src` runs out. A name holds U+FFFD for each lone surrogate, as the pool string's text
/// does.
pub(crate) fn constant_names(
    p: &Program<'_>,
    src: &dyn IrSource,
    ir: &MethodIr,
    constants: &BTreeSet<FieldId>,
) -> BTreeMap<FieldId, String> {
    constant_args(p, src, ir, constants, NAME_SLOT)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(f, a)| match a {
            ArgSource::Str(s) => Some((f, String::from_utf16_lossy(&s))),
            ArgSource::Param(_) | ArgSource::Int(_) => None,
        })
        .collect()
}

/// The constants in the order of the array `<clinit>` stores into a static field typed as
/// an array of the enum, when it holds each of them exactly once. Each stored value is
/// tried once, in the order of its first store, and each `$values()` callee is read once.
fn by_array(
    p: &Program<'_>,
    src: &dyn IrSource,
    ir: &MethodIr,
    enum_ty: TypeId,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    let s = p.symbols();
    let array_ty = s.array_of(enum_ty)?;
    if !src.charge(ir.insts.len()) {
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
    let facts = ArrayFacts::of(src, ir, constants)?;
    // The callees already read (without a result: a result ends the search).
    let mut callees: BTreeSet<MethodId> = BTreeSet::new();
    for v in stored {
        if let Some(order) = facts.order(ir, v, constants) {
            return Some(order);
        }
        // `$VALUES = $values()`: the array a static method of the enum returns.
        let Some(m) = static_call(p, ir, v, enum_ty, array_ty) else {
            continue;
        };
        if !callees.insert(m) {
            continue;
        }
        let found = returned_order(src, m, constants);
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The order of the constants array static method `m` returns.
fn returned_order(
    src: &dyn IrSource,
    m: MethodId,
    constants: &BTreeSet<FieldId>,
) -> Option<Vec<FieldId>> {
    let callee = src.ir(m)?;
    if !src.charge(callee.insts.len().saturating_add(callee.blocks.len())) {
        return None;
    }
    let facts = ArrayFacts::of(src, &callee, constants)?;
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
    program: &Program<'_>,
    ir: &MethodIr,
    v: ValueId,
    owner: TypeId,
    ret: TypeId,
) -> Option<MethodId> {
    let s = program.symbols();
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
    /// The facts of `ir`, charged to `src`'s fuel; `None` when it runs out.
    fn of(src: &dyn IrSource, ir: &MethodIr, constants: &BTreeSet<FieldId>) -> Option<Self> {
        if !src.charge(ir.insts.len()) {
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
                Op::StaticGet {
                    dst,
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                } if constants.contains(&field) => {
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
