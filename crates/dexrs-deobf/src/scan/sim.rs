//! The scan of one class (`docs/DEOBF.md` §4.1, §4.3 to §4.5, §10.4): it lifts the class's
//! methods, simulates its `<clinit>` over the straight-line prefix with its class-init
//! helpers in place, and scans every method and constructor.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use dexrs_ir::{Fuel, InstId, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{
    ClassDef, ClassId, FieldId, InvokeKind, MethodId, Program, ProgramValue, Resolution, Role,
    TypeId,
};
use dexrs_plugin::{StageCx, WireValue};

use super::ctor;
use super::graph::HIERARCHY_LIMIT;
use super::ir::{Descs, Stale, def_inst, stale_values, straight_prefix, writes_memory};
use super::method::{Acc, InitRole, MethodScanner};
use super::refl::Resolver;
use super::{
    ClassData, ClinitCandidate, Cut, PrefixTrace, SIM_FUEL, SIM_KEEP, SimScan, SimValue,
    UnscannedReason,
};
use crate::eval::{EvalCx, Evaluator, Frame, MAX_DEPTH};
use crate::facts::EvalFacts;
use crate::options::DeobfOptions;
use crate::value::{EvalValue, Exported, Obj};

/// The methods of `cd` with code, each listed once, in class order.
pub(crate) fn methods_with_code(cd: &ClassDef) -> Vec<MethodId> {
    let mut seen = BTreeSet::new();
    cd.methods
        .iter()
        .filter(|m| m.code.is_some() && seen.insert(m.id))
        .map(|m| m.id)
        .collect()
}

/// The name of method `m`.
pub(crate) fn method_name<'p>(program: &'p Program<'_>, m: MethodId) -> &'p str {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|ms| s.get_string(ms.name))
        .unwrap_or("")
}

/// The `<clinit>` of `cd` with code, if any.
pub(crate) fn clinit_of(program: &Program<'_>, cd: &ClassDef) -> Option<MethodId> {
    cd.methods
        .iter()
        .find(|m| {
            m.code.is_some() && m.access.is_static() && method_name(program, m.id) == "<clinit>"
        })
        .map(|m| m.id)
}

/// The initial values of `cd`'s static fields that need no heap (§10.5): scalars, `null` and
/// class literals, typed by each field's descriptor, in the evaluator's form; a static
/// without an entry holds its type's default.
pub(crate) fn scalar_seeds(program: &Program<'_>, cd: &ClassDef) -> Vec<(FieldId, EvalValue)> {
    let decls = program.field_decls(cd.ty);
    let s = program.symbols();
    let mut out = Vec::new();
    for (k, fd) in cd.fields.iter().enumerate() {
        if !fd.is_static {
            continue;
        }
        let Some(fs) = s.get_field(fd.id) else {
            continue;
        };
        let desc = s.type_desc(fs.ty);
        let constant = decls
            .as_ref()
            .and_then(|d| d.get(k))
            .and_then(|d| d.constant.as_ref());
        let value = match constant {
            Some(v) => match initial_wire(program, desc, v) {
                Some(w) => scalar_of(&w),
                None => None,
            },
            None => scalar_of(&default_of(desc)),
        };
        if let Some(v) = value {
            out.push((fd.id, v));
        }
    }
    out
}

/// The initial values of `cd`'s static fields in the value form (§10.5), strings included,
/// for a seeded simulation ([`Evaluator::begin_seeded_simulation`]): each static's encoded
/// value, or its type's default.
pub(crate) fn wire_seeds(program: &Program<'_>, cd: &ClassDef) -> Vec<(FieldId, WireValue)> {
    let decls = program.field_decls(cd.ty);
    let s = program.symbols();
    let mut out = Vec::new();
    for (k, fd) in cd.fields.iter().enumerate() {
        if !fd.is_static {
            continue;
        }
        let Some(fs) = s.get_field(fd.id) else {
            continue;
        };
        let desc = s.type_desc(fs.ty);
        let constant = decls
            .as_ref()
            .and_then(|d| d.get(k))
            .and_then(|d| d.constant.as_ref());
        let value = match constant {
            Some(v) => initial_wire(program, desc, v),
            None => Some(default_of(desc)),
        };
        if let Some(v) = value {
            out.push((fd.id, v));
        }
    }
    out
}

/// Begins the simulation of class `cd`'s initialisation on `ev` with its statics' initial
/// values, strings included (the seeded simulation of the evalhelper unit); when importing
/// them refuses, with the values that need no heap only (stage 3's seeding). The import is
/// charged to `fuel`.
pub(crate) fn begin_class_simulation(
    program: &Program<'_>,
    cd: &ClassDef,
    ev: &mut Evaluator<'_, '_>,
    fuel: &mut Fuel,
) {
    let seeds = wire_seeds(program, cd);
    if ev.begin_seeded_simulation(&[cd.ty], &seeds, fuel).is_err() {
        ev.begin_simulation(&[cd.ty], &scalar_seeds(program, cd));
    }
}

/// The default value of a field of type `desc`, in the value form.
pub(crate) fn default_of(desc: &str) -> WireValue {
    match desc {
        "Z" => WireValue::Boolean(false),
        "B" => WireValue::Byte(0),
        "S" => WireValue::Short(0),
        "C" => WireValue::Char(0),
        "I" => WireValue::Int(0),
        "J" => WireValue::Long(0),
        "F" => WireValue::Float(0),
        "D" => WireValue::Double(0),
        _ => WireValue::Null(desc.into()),
    }
}

/// The value form of a static field's encoded initial value `v`, when its kind matches the
/// field's type `desc` (§10.5).
pub(crate) fn initial_wire(
    program: &Program<'_>,
    desc: &str,
    v: &ProgramValue,
) -> Option<WireValue> {
    let s = program.symbols();
    Some(match (desc, v) {
        ("Z", ProgramValue::Boolean(b)) => WireValue::Boolean(*b),
        ("B", ProgramValue::Byte(b)) => WireValue::Byte(*b),
        ("S", ProgramValue::Short(x)) => WireValue::Short(*x),
        ("C", ProgramValue::Char(c)) => WireValue::Char(*c),
        ("I", ProgramValue::Int(x)) => WireValue::Int(*x),
        ("J", ProgramValue::Long(x)) => WireValue::Long(*x),
        ("F", ProgramValue::Float(x)) => WireValue::Float(x.to_bits()),
        ("D", ProgramValue::Double(x)) => WireValue::Double(x.to_bits()),
        ("Ljava/lang/String;", ProgramValue::String(id)) => {
            WireValue::String(mutf8_units(s.get_string_mutf8(*id)?)?.into_boxed_slice())
        }
        ("Ljava/lang/Class;", ProgramValue::Type(t)) => WireValue::Class(s.type_desc(*t).into()),
        (d, ProgramValue::Null) if d.starts_with('L') || d.starts_with('[') => {
            WireValue::Null(d.into())
        }
        _ => return None,
    })
}

/// The evaluator form of a scalar value (no heap object).
fn scalar_of(w: &WireValue) -> Option<EvalValue> {
    Some(match w {
        WireValue::Int(v) => EvalValue::I32(*v),
        WireValue::Float(v) => EvalValue::I32(*v as i32),
        WireValue::Boolean(v) => EvalValue::I32(i32::from(*v)),
        WireValue::Char(v) => EvalValue::I32(i32::from(*v)),
        WireValue::Byte(v) => EvalValue::I32(i32::from(*v)),
        WireValue::Short(v) => EvalValue::I32(i32::from(*v)),
        WireValue::Long(v) => EvalValue::I64(*v),
        WireValue::Double(v) => EvalValue::I64(*v as i64),
        WireValue::Null(_) => EvalValue::Null,
        WireValue::Class(t) => EvalValue::Class(std::rc::Rc::from(&**t)),
        _ => return None,
    })
}

/// The UTF-16 code units of Modified UTF-8 `bytes` (the DEX string encoding, the 4-byte
/// UTF-8 form of a supplementary character accepted), `None` when they are not well formed.
pub(crate) fn mutf8_units(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&b0) = bytes.get(i) {
        let b0 = u32::from(b0);
        let cont = |k: usize| -> Option<u32> {
            let b = u32::from(*bytes.get(i.checked_add(k)?)?);
            (b & 0xC0 == 0x80).then_some(b & 0x3F)
        };
        let len = if b0 < 0x80 {
            if b0 == 0 {
                return None;
            }
            out.push(b0 as u16);
            1
        } else if b0 & 0xE0 == 0xC0 {
            out.push((((b0 & 0x1F) << 6) | cont(1)?) as u16);
            2
        } else if b0 & 0xF0 == 0xE0 {
            out.push((((b0 & 0x0F) << 12) | (cont(1)? << 6) | cont(2)?) as u16);
            3
        } else if b0 & 0xF8 == 0xF0 {
            let c = ((b0 & 0x07) << 18) | (cont(1)? << 12) | (cont(2)? << 6) | cont(3)?;
            let mut buf = [0u16; 2];
            out.extend_from_slice(char::from_u32(c)?.encode_utf16(&mut buf));
            4
        } else {
            return None;
        };
        i = i.checked_add(len)?;
    }
    Some(out)
}

/// Whether `m` is a class-init helper of class `ty` (§10.4): an argument-less static `void`
/// method with code declared by `ty` (as the evaluator's simulation recognises one).
pub(crate) fn is_helper(program: &Program<'_>, ty: TypeId, m: MethodId) -> Option<MethodId> {
    let (cd, idx) = program.method_def(m)?;
    let md = cd.methods.get(idx)?;
    if cd.ty != ty || !md.access.is_static() || md.code.is_none() {
        return None;
    }
    let s = program.symbols();
    let sym = s.get_method(md.id)?;
    let proto = s.get_proto(sym.proto)?;
    let name = s.get_string(sym.name)?;
    (proto.params.is_empty() && s.type_desc(proto.ret) == "V" && name != "<clinit>")
        .then_some(md.id)
}

/// The class-init helper an instruction calls, when it is one of `ty`'s.
fn helper_call(program: &Program<'_>, ty: TypeId, ir: &MethodIr, i: InstId) -> Option<MethodId> {
    match ir.inst(i)?.op {
        Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
            dst: None,
        } if ir.operands_of(args).is_empty() => is_helper(program, ty, m),
        _ => None,
    }
}

/// The own static field a field reference resolves to, when it is one of class `ty`'s.
fn own_static(program: &Program<'_>, ty: TypeId, field: FieldId) -> Option<FieldId> {
    let (c, k) = program.resolve_field_def(field)?;
    let cd = program.get_class_by_id(c).filter(|cd| cd.ty == ty)?;
    let fd = cd.fields.get(k)?;
    fd.is_static.then_some(fd.id)
}

/// What the simulation of a class's `<clinit>` established for the method scans.
#[derive(Default)]
struct InitInfo {
    /// The `<clinit>`'s instructions evaluated exactly.
    clinit_exact: HashSet<InstId>,
    /// What the first inexact write of the `<clinit>` prefix made stale in it.
    clinit_stale: Stale,
    /// The helpers entered, with the instructions of their prefixes when their run was exact
    /// (empty otherwise).
    helpers: BTreeMap<MethodId, HashSet<InstId>>,
    /// The prefixes of the helpers whose run was exact, in order.
    helper_prefix: BTreeMap<MethodId, Vec<InstId>>,
    /// What the first inexact write of the `<clinit>` prefix made stale in each helper run
    /// after it.
    helper_stale: BTreeMap<MethodId, Stale>,
    /// The instructions of `<clinit>`'s prefix the run executed, exact or not, in order.
    clinit_ran: Vec<InstId>,
}

/// The static types a holder (§4.3: a static holding a `Field`, `VarHandle`, updater or
/// `Unsafe` offset) may have.
fn holder_type(desc: &str) -> bool {
    matches!(
        desc,
        "Ljava/lang/reflect/Field;"
            | "Ljava/lang/invoke/VarHandle;"
            | "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;"
            | "Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;"
            | "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;"
            | "J"
    )
}

/// The stores of `ty`'s own statics among `<clinit>`'s prefix instructions `ran`, each with
/// the handle it stores when the static can be a holder (§4.3). `None` when the fuel runs
/// out.
fn holder_stores(
    program: &Program<'_>,
    ty: TypeId,
    ir: &MethodIr,
    ran: &[InstId],
    p18: bool,
    fuel: &mut Fuel,
) -> Option<Vec<(FieldId, dexrs_model::CodeUnit, super::refl::Stored)>> {
    let s = program.symbols();
    let r = Resolver::new(program, ir, p18);
    let mut out = Vec::new();
    for &i in ran {
        fuel.consume(1).ok()?;
        let Some(inst) = ir.inst(i) else { continue };
        let Op::StaticPut { field, value, .. } = inst.op else {
            continue;
        };
        let Some(f) = own_static(program, ty, field) else {
            continue;
        };
        let desc = s.get_field(f).map_or("", |fs| s.type_desc(fs.ty));
        let stored = if holder_type(desc) {
            r.stored(value, desc, fuel)?
        } else {
            None
        };
        out.push((f, inst.at, stored));
    }
    Some(out)
}

/// Scans class `class`.
pub(crate) fn scan(
    program: &Program<'_>,
    class: ClassId,
    cx: &StageCx<'_>,
    fuel: &mut Fuel,
) -> ClassData {
    let Some(cd) = program.get_class_by_id(class) else {
        return ClassData::new(class, TypeId(u32::MAX));
    };
    let mut data = ClassData::new(class, cd.ty);
    data.primary = program.role(cd.dex) == Role::Primary;
    let methods = methods_with_code(cd);
    let all_unscanned = |data: &mut ClassData| {
        data.unscanned = methods
            .iter()
            .map(|&m| (m, UnscannedReason::Budget))
            .collect();
        data.methods.clear();
        data.ctors.clear();
        data.int_helpers.clear();
        data.sim = None;
    };
    // Lift every method with code once.
    let mut irs: BTreeMap<MethodId, MethodIr> = BTreeMap::new();
    for &m in &methods {
        match (cx.lift)(m, fuel) {
            // An IR of another method is no lift of this one.
            Some(ir) if ir.method == m => {
                irs.insert(m, ir);
            }
            None if fuel.is_exhausted() => {
                all_unscanned(&mut data);
                return data;
            }
            Some(_) | None => data.unscanned.push((m, UnscannedReason::Lift)),
        }
    }
    data.clinit = clinit_of(program, cd);
    let opts = DeobfOptions::from_plugin(cx.opts);
    let p18 = crate::platform::p18_holds(opts.min_sdk);
    let descs = Descs::default();
    // The simulation of <clinit> (§4.5), for primary classes only: only they get facts.
    let mut info = InitInfo::default();
    if data.primary {
        if let Some(ir) = data.clinit.and_then(|c| irs.get(&c)) {
            let sim = Simulation {
                program,
                cd,
                ir,
                irs: &irs,
                opts: &opts,
                descs: &descs,
            };
            let Some(sim) = sim.run(cx, fuel, &mut info) else {
                all_unscanned(&mut data);
                return data;
            };
            data.sim = Some(sim);
        }
    }
    // Every method.
    let strings = ctor::string_finals(program, cd);
    let no_stale = Stale::default();
    for (&m, ir) in &irs {
        let role = if Some(m) == data.clinit && data.sim.is_some() {
            InitRole::Clinit {
                exact: &info.clinit_exact,
                stale: &info.clinit_stale,
            }
        } else if let Some(exact) = info.helpers.get(&m) {
            InitRole::Helper {
                exact,
                stale: info.helper_stale.get(&m).unwrap_or(&no_stale),
            }
        } else {
            InitRole::None
        };
        let scanner = MethodScanner::new(program, ir, cd, role, &descs, p18);
        let Some(mut ms) = scanner.scan(fuel) else {
            all_unscanned(&mut data);
            return data;
        };
        // §4.8's dataflow and §10.6's escapes, for every method of every class.
        let Some(junk) = super::junk::scan(program, ir, fuel) else {
            all_unscanned(&mut data);
            return data;
        };
        ms.junk = junk;
        let is_static = program
            .method_def(m)
            .and_then(|(c, k)| c.methods.get(k))
            .is_none_or(|md| md.access.is_static());
        let Some(escape) = super::escape::scan(program, ir, &scanner, is_static, fuel) else {
            all_unscanned(&mut data);
            return data;
        };
        ms.escape = escape;
        if Some(m) == data.clinit && data.sim.is_some() {
            let Some(stores) = holder_stores(program, cd.ty, ir, &info.clinit_ran, p18, fuel)
            else {
                all_unscanned(&mut data);
                return data;
            };
            ms.holder_stores = stores;
        }
        if ms.is_ctor && data.primary {
            let Some(c) = ctor::scan_ctor(program, cd, &scanner, &strings, fuel) else {
                all_unscanned(&mut data);
                return data;
            };
            data.ctors.push(c);
        }
        if data.primary && is_static && !ms.is_clinit {
            if let Some(helper) = super::method::extract_int_helper(program, cd, ir) {
                data.int_helpers.push(helper);
            }
        }
        data.methods.push(ms);
    }
    data
}

/// Where the simulation last stored a static: an `sput` of `<clinit>`'s prefix, or a call
/// of a class-init helper that stores it (itself or through the helpers it calls).
#[derive(Clone, Copy, Debug)]
enum Store {
    /// The `sput` instruction of `<clinit>`.
    Direct(InstId),
    /// The helper `<clinit>` called, and the call.
    Helper(MethodId, InstId),
}

/// The `<clinit>` simulation of one class.
struct Simulation<'s, 'p> {
    program: &'s Program<'p>,
    cd: &'s ClassDef,
    ir: &'s MethodIr,
    irs: &'s BTreeMap<MethodId, MethodIr>,
    opts: &'s DeobfOptions,
    descs: &'s Descs,
}

impl Simulation<'_, '_> {
    /// Whether §3.6 P18 holds from the run's `min-sdk` on.
    fn p18(&self) -> bool {
        crate::platform::p18_holds(self.opts.min_sdk)
    }

    /// Simulates `<clinit>` (§4.5) and records what its prefix stored, the helpers it
    /// entered, the arrays it tainted, the statics it read and the trace of rule 3. `None`
    /// when the class's fuel runs out.
    fn run(&self, cx: &StageCx<'_>, fuel: &mut Fuel, info: &mut InitInfo) -> Option<SimScan> {
        let (program, cd, ir) = (self.program, self.cd, self.ir);
        let empty = EvalFacts::new();
        let ecx = EvalCx {
            program,
            facts: &empty,
            opts: self.opts,
            lift: cx.lift,
        };
        let mut ev = Evaluator::new(ecx);
        let mut frame = Frame::new(ir);
        let budget = fuel.remaining().min(SIM_FUEL);
        let mut sim_fuel = Fuel::new(budget);
        begin_class_simulation(program, cd, &mut ev, &mut sim_fuel);
        let run = ev.run_prefix(ir, &mut frame, &mut sim_fuel);
        fuel.consume(budget - sim_fuel.remaining()).ok()?;
        let inexact: HashSet<InstId> = run.inexact.iter().copied().collect();
        info.clinit_exact = run
            .ran
            .iter()
            .copied()
            .filter(|i| !inexact.contains(i))
            .collect();
        // The first instruction the simulation did not evaluate exactly and that may write
        // memory: after it, what the simulation reads may be stale (§4.5).
        let first_write = run
            .ran
            .iter()
            .position(|i| inexact.contains(i) && ir.inst(*i).is_some_and(|x| writes_memory(&x.op)));
        let after: HashSet<InstId> = first_write.map_or_else(HashSet::new, |k| {
            run.ran.iter().skip(k.saturating_add(1)).copied().collect()
        });
        let values = stale_values(ir, &run.ran, &after, fuel)?;
        info.clinit_stale = Stale { after, values };
        info.clinit_ran.clone_from(&run.ran);
        let clinit_reads =
            self.clinit_candidates(&ev, &frame, &run.ran, &inexact, first_write, fuel)?;
        // The helpers the prefix entered: exact ones with their prefixes, recursively, and
        // the helpers each calls.
        let mut work: Vec<(MethodId, bool, usize)> = Vec::new();
        let mut late_roots: Vec<MethodId> = Vec::new();
        for (k, &i) in run.ran.iter().enumerate() {
            if let Some(h) = helper_call(program, cd.ty, ir, i) {
                work.push((h, !inexact.contains(&i), 1));
                if first_write.is_some_and(|w| k > w) {
                    late_roots.push(h);
                }
            }
        }
        let mut nested: BTreeMap<MethodId, BTreeSet<MethodId>> = BTreeMap::new();
        while let Some((h, exact, depth)) = work.pop() {
            if depth > MAX_DEPTH {
                continue;
            }
            fuel.consume(1).ok()?;
            let path = match self.irs.get(&h) {
                Some(hir) if exact => {
                    let pre = straight_prefix(hir, false);
                    if pre.returns {
                        Some((hir, pre.insts))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            match path {
                Some((hir, insts)) => {
                    for &i in &insts {
                        if let Some(n) = helper_call(program, cd.ty, hir, i) {
                            nested.entry(h).or_default().insert(n);
                            if !info.helpers.contains_key(&n) {
                                work.push((n, true, depth + 1));
                            }
                        }
                    }
                    info.helpers
                        .entry(h)
                        .or_default()
                        .extend(insts.iter().copied());
                    info.helper_prefix.entry(h).or_insert(insts);
                }
                None => {
                    info.helpers.entry(h).or_default();
                }
            }
        }
        // The helpers that run after the first inexact write: every memory read of their
        // prefixes may be stale.
        let mut late: BTreeSet<MethodId> = BTreeSet::new();
        while let Some(h) = late_roots.pop() {
            fuel.consume(1).ok()?;
            if late.insert(h) {
                late_roots.extend(nested.get(&h).into_iter().flatten().copied());
            }
        }
        for h in &late {
            if let (Some(hir), Some(insts)) = (self.irs.get(h), info.helper_prefix.get(h)) {
                let after: HashSet<InstId> = insts.iter().copied().collect();
                let values = stale_values(hir, insts, &after, fuel)?;
                info.helper_stale.insert(*h, Stale { after, values });
            }
        }
        let mut sim = SimScan {
            helpers: info.helpers.keys().copied().collect(),
            clinit_reads,
            ..SimScan::default()
        };
        sim.helpers_rerun = self.reruns(info, fuel)?;
        // The position of the first call of each helper, through the helpers that call it.
        let mut helper_at: BTreeMap<MethodId, usize> = BTreeMap::new();
        for (k, &i) in run.ran.iter().enumerate() {
            let Some(h) = helper_call(program, cd.ty, ir, i) else {
                continue;
            };
            let mut work = vec![h];
            while let Some(m) = work.pop() {
                fuel.consume(1).ok()?;
                if helper_at.contains_key(&m) {
                    continue;
                }
                helper_at.insert(m, k);
                work.extend(nested.get(&m).into_iter().flatten().copied());
            }
        }
        let reads = self.reads(&run.ran, info, &helper_at, fuel)?;
        sim.reads = reads.first.into_iter().collect();
        sim.reads_all = reads.all;
        // Where each static was last stored, and the statics each helper stores.
        let mut helper_stores: HashMap<MethodId, BTreeSet<FieldId>> = HashMap::new();
        for &h in info.helpers.keys() {
            let stores = self.helper_stores(h, &nested, fuel)?;
            helper_stores.insert(h, stores);
        }
        let mut last: BTreeMap<FieldId, (usize, Store)> = BTreeMap::new();
        // The first store of each own static, with the parity of the value an exact direct
        // store of an integral constant writes (§4.8: the value a read after it sees in
        // place of the initial one).
        let mut first: BTreeMap<FieldId, (usize, Option<bool>)> = BTreeMap::new();
        for (k, &i) in run.ran.iter().enumerate() {
            fuel.consume(1).ok()?;
            if let Some(Op::StaticPut { field, value, .. }) = ir.inst(i).map(|x| x.op) {
                if let Some(f) = own_static(program, cd.ty, field) {
                    last.insert(f, (k, Store::Direct(i)));
                    let parity =
                        if inexact.contains(&i) || info.clinit_stale.values.contains(&value) {
                            None
                        } else {
                            match frame.get(value) {
                                Some(EvalValue::I32(v)) => Some(v & 1 != 0),
                                Some(EvalValue::I64(v)) => Some(v & 1 != 0),
                                _ => None,
                            }
                        };
                    first.entry(f).or_insert((k, parity));
                }
            } else if let Some(h) = helper_call(program, cd.ty, ir, i) {
                for &f in helper_stores.get(&h).into_iter().flatten() {
                    fuel.consume(1).ok()?;
                    last.insert(f, (k, Store::Helper(h, i)));
                    first.entry(f).or_insert((k, None));
                }
            }
        }
        sim.first_stores = first.into_iter().map(|(f, (k, p))| (f, k, p)).collect();
        // The last instruction that may write an array: an array value settles there.
        let array_write = run.ran.iter().rposition(|i| {
            info.clinit_exact.contains(i)
                && matches!(
                    ir.inst(*i).map(|x| x.op),
                    Some(
                        Op::ArrayPut { .. }
                            | Op::FillArrayData { .. }
                            | Op::InstancePut { .. }
                            | Op::Invoke { .. }
                    )
                )
        });
        let mut tainted = BTreeSet::new();
        self.export(
            &ev,
            &last,
            &nested,
            info,
            array_write,
            &mut sim,
            &mut tainted,
            fuel,
        )?;
        self.taint(info, &mut tainted, fuel)?;
        sim.tainted = tainted.into_iter().collect();
        sim.trace = self.trace(&run.ran, &sim, &last, fuel)?;
        // The singleton candidates (§10.6), against each own static's last prefix store.
        let lasts: HashMap<FieldId, (usize, Option<InstId>)> = last
            .iter()
            .map(|(f, (k, st))| {
                let i = match st {
                    Store::Direct(i) => Some(*i),
                    Store::Helper(..) => None,
                };
                (*f, (*k, i))
            })
            .collect();
        sim.singletons = super::singleton::candidates(
            program,
            cd,
            ir,
            &ev,
            &frame,
            &run.ran,
            &inexact,
            &info.clinit_stale,
            &lasts,
            &run.init_arrays,
            fuel,
        )?;
        Some(sim)
    }

    /// The reads of the class's own statics in `<clinit>`'s prefix that the simulation
    /// evaluated exactly, with the values it held there (§4.6's in-`<clinit>` reads): an
    /// `sget` of an own static (an array only when no later prefix instruction can write an
    /// array), and an `aget` whose array is an own static's. Before the prefix's first
    /// inexact instruction that may write memory (`first_write`) every exact value is what
    /// the program computes, provided the own statics it was read from are trusted, which
    /// the merge checks against the candidate's dependencies. After it, a read is kept only
    /// when its value and its index come from constants, arithmetic and reads of own statics
    /// alone: an inexact call cannot write an own static the facts find no untrusted write
    /// of, nor an array of one that passes §4.4, so those reads see what the simulation
    /// holds (§4.6). `None` when the fuel runs out.
    #[allow(
        clippy::many_single_char_names,
        reason = "the scan's short names for the program, symbols and values"
    )]
    fn clinit_candidates(
        &self,
        ev: &Evaluator<'_, '_>,
        frame: &Frame,
        ran: &[InstId],
        inexact: &HashSet<InstId>,
        first_write: Option<usize>,
        fuel: &mut Fuel,
    ) -> Option<Vec<ClinitCandidate>> {
        let (program, cd, ir) = (self.program, self.cd, self.ir);
        let s = program.symbols();
        let mut out = Vec::new();
        let mut kept = 0usize;
        // Where each array of the simulation's heap may be written last, and the last
        // position that may write an array the frame does not know (an unknown array operand
        // or argument, or a class-init helper, which writes through the class's statics): an
        // array read before either has not settled.
        let mut last_write: HashMap<u32, usize> = HashMap::new();
        let mut last_unknown: Option<usize> = None;
        for (k, &i) in ran.iter().enumerate() {
            fuel.consume(1).ok()?;
            let Some(inst) = ir.inst(i) else { continue };
            let targets: Vec<ValueId> = match inst.op {
                Op::ArrayPut { array, .. } | Op::FillArrayData { array, .. } => vec![array],
                Op::Invoke { args, .. } => {
                    if helper_call(program, cd.ty, ir, i).is_some() {
                        last_unknown = Some(k);
                    }
                    ir.operands_of(args).to_vec()
                }
                _ => continue,
            };
            for v in targets {
                match frame.get(v) {
                    Some(EvalValue::Ref(id)) => {
                        last_write.insert(id.0, k);
                    }
                    Some(_) => {}
                    None => last_unknown = Some(k),
                }
            }
        }
        let written_after = |k: usize, id: u32| {
            last_unknown.is_some_and(|w| w > k) || last_write.get(&id).is_some_and(|&w| w > k)
        };
        let positions: HashMap<InstId, usize> =
            ran.iter().enumerate().map(|(k, &i)| (i, k)).collect();
        // Arrays allocated in this `<clinit>` and stored into one of the class's own statics
        // before being read directly through the allocating register (`v0 = new T[n]; C.f = v0;
        // fill(v0); x = v0[k]`): `local::known_array` refuses them because of the `StaticPut`,
        // while the simulation holds their exact contents and `merge.rs` checks `C.f` under the
        // same rules as a `StaticGet` of `C.f`. An array that escapes elsewhere (a non-own
        // static, an instance field, an array element, or an inexact call) before the read is
        // disqualified.
        let mut stored_in_own: HashMap<u32, Vec<FieldId>> = HashMap::new();
        let mut escaped_other: HashSet<u32> = HashSet::new();
        for (k, &i) in ran.iter().enumerate() {
            fuel.consume(1).ok()?;
            let Some(inst) = ir.inst(i) else { continue };
            let inst_inexact = inexact.contains(&i);
            match inst.op {
                Op::StaticPut { field, value, .. } => {
                    if let Some(EvalValue::Ref(id)) = frame.get(value) {
                        if let Some(f) = own_static(program, cd.ty, field) {
                            if inst_inexact {
                                escaped_other.insert(id.0);
                            } else {
                                stored_in_own.entry(id.0).or_default().push(f);
                            }
                        } else {
                            escaped_other.insert(id.0);
                        }
                    }
                }
                Op::InstancePut { value, .. } | Op::ArrayPut { value, .. } => {
                    if let Some(EvalValue::Ref(id)) = frame.get(value) {
                        escaped_other.insert(id.0);
                    }
                }
                Op::Invoke { args, .. } if inst_inexact => {
                    for &arg in ir.operands_of(args) {
                        if let Some(EvalValue::Ref(id)) = frame.get(arg) {
                            escaped_other.insert(id.0);
                        }
                    }
                }
                _ => {}
            }
            if inst_inexact {
                continue;
            }
            let late = first_write.is_some_and(|w| k > w);
            let (dst, desc, deps) = match inst.op {
                Op::StaticGet { dst, field, .. } => {
                    let Some(f) = field.field().and_then(|f| own_static(program, cd.ty, f)) else {
                        continue;
                    };
                    let desc = s.get_field(f).map_or("", |fs| s.type_desc(fs.ty));
                    (dst, desc.to_owned(), vec![f])
                }
                Op::ArrayGet {
                    dst, array, index, ..
                } => {
                    let mut deps = Vec::new();
                    if !own_array(program, cd.ty, ir, array, &positions, inexact, &mut deps) {
                        let own_new = own_new_array(ir, array, &positions, inexact);
                        let fields = match frame.get(array) {
                            Some(EvalValue::Ref(id))
                                if own_new && !escaped_other.contains(&id.0) =>
                            {
                                stored_in_own.get(&id.0)
                            }
                            _ => None,
                        };
                        let Some(fields) = fields.filter(|f| !f.is_empty()) else {
                            continue;
                        };
                        deps.extend(fields.iter().copied());
                    }
                    if late
                        && !pure_chain(
                            program, cd.ty, ir, index, &positions, inexact, &mut deps, fuel,
                        )?
                    {
                        continue;
                    }
                    let elem = match frame.get(array) {
                        Some(EvalValue::Ref(id)) => match ev.heap().get(*id) {
                            Some(Obj::Array(a)) => a.ty.strip_prefix('[').unwrap_or("").to_owned(),
                            _ => continue,
                        },
                        _ => continue,
                    };
                    (dst, elem, deps)
                }
                _ => continue,
            };
            let Some(v) = frame.get(dst) else { continue };
            let value = match v {
                EvalValue::Ref(id) => match ev.heap().get(*id) {
                    Some(Obj::Array(a)) => {
                        // An array read: only when nothing after it can write the array (the
                        // heap holds its final contents), and only a table.
                        if written_after(k, id.0)
                            || !table_type(&a.ty)
                            || a.data.len() > self.opts.max_table_size as usize
                        {
                            continue;
                        }
                        match ev
                            .heap()
                            .export_bounded(v, &desc, SIM_KEEP.saturating_sub(kept))
                        {
                            Exported::Value(w, n) => {
                                fuel.consume(n as u64).ok()?;
                                kept = kept.saturating_add(n);
                                w
                            }
                            Exported::Unrepresentable | Exported::OverLimit => continue,
                        }
                    }
                    Some(Obj::Str(_)) => match ev.export(v, &desc) {
                        Some(w) => {
                            let n = crate::value::wire_units(&w) as u64;
                            if kept.saturating_add(n as usize) > SIM_KEEP {
                                continue;
                            }
                            fuel.consume(n).ok()?;
                            kept = kept.saturating_add(n as usize);
                            w
                        }
                        None => continue,
                    },
                    _ => continue,
                },
                _ => match ev.export(v, &desc) {
                    Some(w) => w,
                    None => continue,
                },
            };
            let mut deps = deps;
            deps.sort_unstable();
            deps.dedup();
            out.push(ClinitCandidate {
                at: inst.at,
                pos: k,
                value: Arc::new(value),
                deps,
            });
        }
        Some(out)
    }

    /// The helpers `<clinit>` or an entered helper calls outside the instructions the
    /// simulation evaluated exactly.
    fn reruns(&self, info: &InitInfo, fuel: &mut Fuel) -> Option<Vec<MethodId>> {
        let mut rerun = BTreeSet::new();
        let mut bodies: Vec<(&MethodIr, &HashSet<InstId>)> = vec![(self.ir, &info.clinit_exact)];
        for (h, exact) in &info.helpers {
            if let Some(hir) = self.irs.get(h) {
                bodies.push((hir, exact));
            }
        }
        for (body, exact) in bodies {
            for b in body.block_ids() {
                for (i, _) in body.insts_of(b) {
                    fuel.consume(1).ok()?;
                    if let Some(h) = helper_call(self.program, self.cd.ty, body, i) {
                        if !exact.contains(&i) {
                            rerun.insert(h);
                        }
                    }
                }
            }
        }
        Some(rerun.into_iter().collect())
    }

    /// The class's statics the simulation may have read, each with the prefix position of
    /// its first read: the `sget`s it evaluated in `<clinit>`'s prefix and the exact
    /// helpers' prefixes (at the helper's call), and every `sget` of the class's own methods
    /// it may have evaluated (at the call that reached them); and the first position at
    /// which it may have evaluated code of another program class, which may read any of
    /// them. `None` when the fuel runs out.
    fn reads(
        &self,
        ran: &[InstId],
        info: &InitInfo,
        helper_at: &BTreeMap<MethodId, usize>,
        fuel: &mut Fuel,
    ) -> Option<Reads> {
        let mut out = Reads::default();
        for (k, &i) in ran.iter().enumerate() {
            if info.clinit_exact.contains(&i) {
                fuel.consume(1).ok()?;
                self.read_inst(self.ir, i, k, &mut out);
            }
        }
        for (h, insts) in &info.helper_prefix {
            let (Some(hir), Some(&k)) = (self.irs.get(h), helper_at.get(h)) else {
                continue;
            };
            for &i in insts {
                fuel.consume(1).ok()?;
                self.read_inst(hir, i, k, &mut out);
            }
        }
        // The class's own methods the simulation may have evaluated, transitively, each at
        // the first position that reaches it.
        let mut seen: BTreeSet<MethodId> = BTreeSet::new();
        while let Some((k, m)) = out.callees.pop_first() {
            if !seen.insert(m) {
                continue;
            }
            if seen.len() > HIERARCHY_LIMIT {
                out.all(k);
                break;
            }
            let Some(cir) = self.irs.get(&m) else {
                out.all(k);
                continue;
            };
            for b in cir.block_ids() {
                for (i, _) in cir.insts_of(b) {
                    fuel.consume(1).ok()?;
                    self.read_inst(cir, i, k, &mut out);
                }
            }
        }
        Some(out)
    }

    /// What instruction `i` of `body`, evaluated at prefix position `k`, may read of the
    /// class's statics, as [`reads`] records it.
    ///
    /// [`reads`]: Self::reads
    fn read_inst(&self, body: &MethodIr, i: InstId, at: usize, out: &mut Reads) {
        let (program, cd) = (self.program, self.cd);
        let Some(inst) = body.inst(i) else { return };
        match inst.op {
            Op::StaticGet { field, .. } => {
                if let Some(f) = field.field().and_then(|f| own_static(program, cd.ty, f)) {
                    out.read(f, at);
                }
            }
            Op::Invoke {
                kind,
                target: InvokeTarget::Method(m),
                ..
            } => {
                // Helpers are simulated in place: their prefixes are read above.
                if helper_call(program, cd.ty, body, i).is_some() {
                    return;
                }
                let def = match program.resolve_method(m, kind) {
                    Resolution::Defined { class, def }
                    | Resolution::DefinedInSuper {
                        found: class, def, ..
                    } => program.get_class_by_id(class).and_then(|c| {
                        let md = c.methods.get(def)?;
                        Some((c.ty, program.role(c.dex) == Role::Primary, md.id))
                    }),
                    _ => None,
                };
                match (kind, def) {
                    (InvokeKind::Static | InvokeKind::Direct, Some((t, _, id))) if t == cd.ty => {
                        out.callees.insert((at, id));
                    }
                    (InvokeKind::Static | InvokeKind::Direct, Some((_, true, _))) => out.all(at),
                    (InvokeKind::Static | InvokeKind::Direct, _) => {}
                    // A virtual call may select a method of the class (the simulation's
                    // scratch objects are its instances) or of a program superclass.
                    _ => {
                        let s = program.symbols();
                        let Some(sym) = s.get_method(m) else {
                            out.all(at);
                            return;
                        };
                        if let Some(id) = self.declared(cd, sym.name, sym.proto) {
                            out.callees.insert((at, id));
                        }
                        if matches!(def, Some((t, true, _)) if t != cd.ty)
                            || self.super_declares(sym.name, sym.proto)
                        {
                            out.all(at);
                        }
                    }
                }
            }
            Op::Invoke { .. } => out.all(at),
            _ => {}
        }
    }

    /// The instance method with code of class `cd` with this name and prototype, if it
    /// declares one.
    fn declared(
        &self,
        cd: &ClassDef,
        name: dexrs_model::StringId,
        proto: dexrs_model::ProtoId,
    ) -> Option<MethodId> {
        let s = self.program.symbols();
        cd.methods
            .iter()
            .find(|md| {
                !md.access.is_static()
                    && md.code.is_some()
                    && s.get_method(md.id)
                        .is_some_and(|ms| ms.name == name && ms.proto == proto)
            })
            .map(|md| md.id)
    }

    /// Whether a program superclass of the class declares an instance method with code of
    /// this name and prototype (or the superclass chain passes the hierarchy bound).
    fn super_declares(&self, name: dexrs_model::StringId, proto: dexrs_model::ProtoId) -> bool {
        let p = self.program;
        let mut chain = p.superclass_chain(self.cd.ty);
        for t in chain.by_ref().take(HIERARCHY_LIMIT) {
            if let Some(sc) = p.class(t) {
                if p.role(sc.dex) == Role::Primary && self.declared(sc, name, proto).is_some() {
                    return true;
                }
            }
        }
        chain.next().is_some()
    }

    /// The statics of the class that helper `h` stores, itself or through the helpers it
    /// calls. `None` when the fuel runs out.
    fn helper_stores(
        &self,
        h: MethodId,
        nested: &BTreeMap<MethodId, BTreeSet<MethodId>>,
        fuel: &mut Fuel,
    ) -> Option<BTreeSet<FieldId>> {
        let mut out = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut work = vec![h];
        while let Some(m) = work.pop() {
            if !seen.insert(m) {
                continue;
            }
            fuel.consume(1).ok()?;
            if let Some(hir) = self.irs.get(&m) {
                out.extend(own_stores(self.program, self.cd.ty, hir, fuel)?);
            }
            work.extend(nested.get(&m).into_iter().flatten().copied());
        }
        Some(out)
    }

    /// Whether the last store of static `f` may store a stale value: a store the simulation
    /// did not evaluate exactly (the simulated value is then an earlier one), or a value of
    /// `<clinit>`'s prefix, or of a helper prefix run after the first inexact write, that
    /// depends on memory read after it. A static stored where the simulation does not see
    /// counts as stale.
    fn stale_store(
        &self,
        f: FieldId,
        last: &BTreeMap<FieldId, (usize, Store)>,
        nested: &BTreeMap<MethodId, BTreeSet<MethodId>>,
        info: &InitInfo,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let p = self.program;
        let ty = self.cd.ty;
        let value_of = |body: &MethodIr, i: InstId| match body.inst(i).map(|x| x.op) {
            Some(Op::StaticPut { field, value, .. }) if own_static(p, ty, field) == Some(f) => {
                Some(value)
            }
            _ => None,
        };
        match last.get(&f) {
            None => Some(true),
            Some((_, Store::Direct(i))) => Some(
                !info.clinit_exact.contains(i)
                    || value_of(self.ir, *i).is_none_or(|v| info.clinit_stale.value(v)),
            ),
            Some((_, Store::Helper(h, call))) => {
                if !info.clinit_exact.contains(call) || !info.helper_prefix.contains_key(h) {
                    return Some(true);
                }
                let mut seen = BTreeSet::new();
                let mut work = vec![*h];
                while let Some(m) = work.pop() {
                    if !seen.insert(m) {
                        continue;
                    }
                    work.extend(nested.get(&m).into_iter().flatten().copied());
                    let Some(stale) = info.helper_stale.get(&m) else {
                        continue;
                    };
                    let (Some(hir), Some(insts)) = (self.irs.get(&m), info.helper_prefix.get(&m))
                    else {
                        continue;
                    };
                    for &i in insts {
                        fuel.consume(1).ok()?;
                        if value_of(hir, i).is_some_and(|v| stale.value(v)) {
                            return Some(true);
                        }
                    }
                }
                Some(false)
            }
        }
    }

    /// Records the value of every static the prefix stored (the last store of each), each
    /// heap value exported once and shared by the fields holding it: only values the facts
    /// can record (scalars, strings, class literals, `null`, and arrays of primitives or
    /// strings no longer than `max-table-size`), at most [`SIM_KEEP`] elements and code
    /// units over the fields, each charged once. A stale value is unknown, and a stale
    /// array is tainted. `None` when the fuel runs out.
    #[allow(
        clippy::too_many_arguments,
        reason = "the simulation's results, passed once"
    )]
    fn export(
        &self,
        ev: &Evaluator<'_, '_>,
        last: &BTreeMap<FieldId, (usize, Store)>,
        nested: &BTreeMap<MethodId, BTreeSet<MethodId>>,
        info: &InitInfo,
        array_write: Option<usize>,
        sim: &mut SimScan,
        tainted: &mut BTreeSet<FieldId>,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let s = self.program.symbols();
        let max_table = usize::try_from(self.opts.max_table_size).unwrap_or(usize::MAX);
        let mut kept = 0usize;
        let mut exports: HashMap<(u32, &str), Export> = HashMap::new();
        let stored: BTreeSet<FieldId> = ev.simulated_stores().iter().map(|(f, _)| *f).collect();
        for f in stored {
            fuel.consume(1).ok()?;
            let Some(v) = ev.simulated_static(f) else {
                continue;
            };
            let desc = s.get_field(f).map_or("", |fs| s.type_desc(fs.ty));
            let mut array = None;
            if let EvalValue::Ref(id) = v {
                if let Some(Obj::Array(a)) = ev.heap().get(*id) {
                    sim.arrays.push((f, id.0));
                    array = Some(a);
                }
            }
            let stored_at = last.get(&f).map_or(usize::MAX, |(k, _)| *k);
            let settled = if array.is_some() {
                stored_at.max(array_write.unwrap_or(0))
            } else {
                stored_at
            };
            if self.stale_store(f, last, nested, info, fuel)? {
                if array.is_some() {
                    tainted.insert(f);
                }
                sim.values.push(SimValue {
                    field: f,
                    value: None,
                    settled,
                });
                continue;
            }
            let value = match v {
                EvalValue::Ref(id) => {
                    let recordable =
                        array.is_none_or(|a| table_type(&a.ty) && a.data.len() <= max_table);
                    if recordable {
                        if let Some(e) = exports.get(&(id.0, desc)) {
                            e.clone()
                        } else {
                            let room = SIM_KEEP.saturating_sub(kept);
                            let e = match ev.heap().export_bounded(v, desc, room) {
                                Exported::Value(w, n) => {
                                    fuel.consume(n as u64).ok()?;
                                    Some((Arc::new(w), n))
                                }
                                Exported::Unrepresentable | Exported::OverLimit => None,
                            };
                            exports.insert((id.0, desc), e.clone());
                            e
                        }
                    } else {
                        None
                    }
                }
                _ => ev.export(v, desc).map(|w| (Arc::new(w), 0)),
            };
            let value =
                value.filter(|(_, n)| kept.checked_add(*n).is_some_and(|total| total <= SIM_KEEP));
            if let Some((_, n)) = &value {
                kept = kept.saturating_add(*n);
            }
            sim.values.push(SimValue {
                field: f,
                value: value.map(|(w, _)| w),
                settled,
            });
        }
        Some(())
    }

    /// Taint (§4.5): every value stored into one of the class's statics, in `<clinit>` and
    /// in the helpers it entered, handler blocks included, reaches only the uses §4.4
    /// allows or, in the exact prefix, the simulated writes whose operands are not stale.
    /// `None` when the fuel runs out.
    fn taint(
        &self,
        info: &InitInfo,
        tainted: &mut BTreeSet<FieldId>,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let no_stale = Stale::default();
        let mut methods: Vec<(&MethodIr, &HashSet<InstId>, &Stale)> =
            vec![(self.ir, &info.clinit_exact, &info.clinit_stale)];
        for (h, exact) in &info.helpers {
            if let Some(hir) = self.irs.get(h) {
                let stale = info.helper_stale.get(h).unwrap_or(&no_stale);
                methods.push((hir, exact, stale));
            }
        }
        for (mir, exact, stale) in methods {
            let scanner = MethodScanner::new(
                self.program,
                mir,
                self.cd,
                InitRole::None,
                self.descs,
                self.p18(),
            );
            for b in mir.block_ids() {
                for (_, inst) in mir.insts_of(b) {
                    fuel.consume(1).ok()?;
                    let Op::StaticPut { field, value, .. } = inst.op else {
                        continue;
                    };
                    let Some(f) = own_static(self.program, self.cd.ty, field) else {
                        continue;
                    };
                    for r in roots(mir, value) {
                        if stale.value(r)
                            || !scanner.array_uses_ok(
                                r,
                                Some(exact),
                                Some(stale),
                                true,
                                false,
                                fuel,
                            )?
                        {
                            tainted.insert(f);
                        }
                    }
                }
            }
        }
        Some(())
    }

    /// §4.6 rule 3: the calls and class initialisations of the prefix in order, cut at the
    /// last store of each `String` static with a value, in one pass over the prefix. `None`
    /// when the fuel runs out.
    fn trace(
        &self,
        ran: &[InstId],
        sim: &SimScan,
        last: &BTreeMap<FieldId, (usize, Store)>,
        fuel: &mut Fuel,
    ) -> Option<PrefixTrace> {
        let (program, cd, ir) = (self.program, self.cd, self.ir);
        let s = program.symbols();
        let mut cuts: BTreeMap<usize, Vec<FieldId>> = BTreeMap::new();
        for v in &sim.values {
            let string = matches!(v.value.as_deref(), Some(WireValue::String(_)))
                && s.get_field(v.field)
                    .is_some_and(|fs| s.type_desc(fs.ty) == "Ljava/lang/String;");
            if let (true, Some(&(at, _))) = (string, last.get(&v.field)) {
                cuts.entry(at).or_default().push(v.field);
            }
        }
        let mut trace = PrefixTrace::default();
        let Some((&end, _)) = cuts.last_key_value() else {
            return Some(trace);
        };
        // The class being initialised and its superclasses are initialised already.
        let supers: BTreeSet<TypeId> = std::iter::once(cd.ty)
            .chain(program.superclass_chain(cd.ty).take(HIERARCHY_LIMIT))
            .collect();
        let scanner = MethodScanner::new(program, ir, cd, InitRole::None, self.descs, self.p18());
        let mut acc = Acc::new(ir.method);
        for (k, &i) in ran.iter().enumerate().take(end.saturating_add(1)) {
            fuel.consume(1).ok()?;
            scanner.edges_of(i, &mut acc, fuel)?;
            let before = trace.calls.len() + trace.inits.len() + trace.edges.len();
            let sc = &mut acc.scan;
            trace.calls.append(&mut sc.calls);
            trace
                .calls
                .extend(sc.direct.drain(..).map(|m| (m, InvokeKind::Direct)));
            trace
                .inits
                .extend(sc.inits.drain(..).filter(|t| !supers.contains(t)));
            trace.edges.extend(sc.edges.drain(..).map(|(_, e)| e));
            clear_scan(sc);
            if trace.first.is_none()
                && trace.calls.len() + trace.inits.len() + trace.edges.len() > before
            {
                trace.first = ir.inst(i).map(|x| (k, x.at));
            }
            for &f in cuts.get(&k).into_iter().flatten() {
                trace.cuts.push((
                    f,
                    Cut {
                        at: k,
                        calls: trace.calls.len(),
                        inits: trace.inits.len(),
                        edges: trace.edges.len(),
                    },
                ));
            }
        }
        Some(trace)
    }
}

/// A heap value exported once for the fields holding it, with its elements and code units;
/// `None` when it is not representable or over the bound.
type Export = Option<(Arc<WireValue>, usize)>;

/// What [`Simulation::reads`] gathers.
#[derive(Default)]
struct Reads {
    /// The first position of each static read.
    first: BTreeMap<FieldId, usize>,
    /// The first position of code that may read any static.
    all: Option<usize>,
    /// The class's own methods to read, with the position that reaches them.
    callees: BTreeSet<(usize, MethodId)>,
}

impl Reads {
    fn read(&mut self, f: FieldId, k: usize) {
        let e = self.first.entry(f).or_insert(k);
        *e = (*e).min(k);
    }

    fn all(&mut self, k: usize) {
        self.all = Some(self.all.map_or(k, |a| a.min(k)));
    }
}

/// Clears what one instruction's scan recorded, keeping the lists' capacity.
fn clear_scan(sc: &mut super::MethodScan) {
    sc.calls.clear();
    sc.direct.clear();
    sc.static_calls.clear();
    sc.inits.clear();
    sc.edges.clear();
    sc.untrusted.clear();
    sc.helper_writes.clear();
    sc.helper_array_bad.clear();
    sc.poison.clear();
    sc.lookups.clear();
    sc.array_bad.clear();
    sc.reads.clear();
    sc.handle_fields.clear();
    sc.const_classes.clear();
    sc.const_strings.clear();
}

/// Whether the array value `v` of `<clinit>` comes only from exact `sget`s of class `ty`'s
/// own statics in the prefix (through casts and phis), adding those statics to `deps`.
fn own_array(
    program: &Program<'_>,
    ty: TypeId,
    ir: &MethodIr,
    v: ValueId,
    positions: &HashMap<InstId, usize>,
    inexact: &HashSet<InstId>,
    deps: &mut Vec<FieldId>,
) -> bool {
    let rs = roots(ir, v);
    if rs.is_empty() || rs.len() > 16 {
        return false;
    }
    for r in rs {
        let Some((i, inst)) = def_inst(ir, r) else {
            return false;
        };
        if !positions.contains_key(&i) || inexact.contains(&i) {
            return false;
        }
        let Op::StaticGet { field, .. } = inst.op else {
            return false;
        };
        let Some(f) = field.field().and_then(|f| own_static(program, ty, f)) else {
            return false;
        };
        deps.push(f);
    }
    true
}

/// Whether `v` (through casts and phis) comes solely from `new-array` or `filled-new-array`
/// instructions of the simulation's exact prefix.
fn own_new_array(
    ir: &MethodIr,
    v: ValueId,
    positions: &HashMap<InstId, usize>,
    inexact: &HashSet<InstId>,
) -> bool {
    let rs = roots(ir, v);
    if rs.is_empty() || rs.len() > 16 {
        return false;
    }
    for r in rs {
        let Some((i, inst)) = def_inst(ir, r) else {
            return false;
        };
        if !positions.contains_key(&i) || inexact.contains(&i) {
            return false;
        }
        if !matches!(inst.op, Op::NewArray { .. } | Op::FilledNewArray { .. }) {
            return false;
        }
    }
    true
}

/// Whether value `v` of `<clinit>` is computed, by instructions of the prefix the
/// simulation evaluated exactly, only from constants, arithmetic, casts and reads of class
/// `ty`'s own statics and of the arrays they hold (adding those statics to `deps`): such a
/// value cannot be changed by a call the facts prove writes none of them (§4.6).
///
/// The walk decides each value once (a value two operands share, as in `x + x`, is not
/// walked again, so a chain of self-doublings costs one step per value, not one per path)
/// and charges one unit of `fuel` per value it decides. `None` when the fuel runs out.
#[allow(
    clippy::too_many_arguments,
    reason = "one prefix's context, handed to the walk"
)]
fn pure_chain(
    program: &Program<'_>,
    ty: TypeId,
    ir: &MethodIr,
    v: ValueId,
    positions: &HashMap<InstId, usize>,
    inexact: &HashSet<InstId>,
    deps: &mut Vec<FieldId>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let mut walk = PureChain {
        program,
        ty,
        ir,
        positions,
        inexact,
        decided: HashMap::new(),
    };
    walk.pure(v, deps, 0, fuel)
}

/// The walk of [`pure_chain`] over one prefix: its context and the values it decided.
struct PureChain<'a, 'p> {
    program: &'a Program<'p>,
    ty: TypeId,
    ir: &'a MethodIr,
    positions: &'a HashMap<InstId, usize>,
    inexact: &'a HashSet<InstId>,
    /// The values decided so far; a value being decided is recorded as `false` first, so a
    /// cycle through phis is not pure (as before the walk had a memory, when the depth bound
    /// cut it).
    decided: HashMap<ValueId, bool>,
}

impl PureChain<'_, '_> {
    /// Whether `v` is pure (see [`pure_chain`]). `None` when the fuel runs out.
    fn pure(
        &mut self,
        v: ValueId,
        deps: &mut Vec<FieldId>,
        depth: usize,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        if let Some(&known) = self.decided.get(&v) {
            return Some(known);
        }
        if depth > 32 || deps.len() > 64 {
            return Some(false);
        }
        fuel.consume(1).ok()?;
        self.decided.insert(v, false);
        let pure = self.decide(v, deps, depth, fuel)?;
        self.decided.insert(v, pure);
        Some(pure)
    }

    /// Whether `v` is pure, its operands decided through [`pure`](Self::pure).
    fn decide(
        &mut self,
        v: ValueId,
        deps: &mut Vec<FieldId>,
        depth: usize,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let (program, ty, ir) = (self.program, self.ty, self.ir);
        let Some(dexrs_ir::Def::Inst(def) | dexrs_ir::Def::Phi(def)) = ir.value(v).map(|x| x.def)
        else {
            return Some(false);
        };
        if !self.positions.contains_key(&def) || self.inexact.contains(&def) {
            // A phi of the prefix's single-predecessor blocks is not in `ran`.
            if !matches!(ir.inst(def).map(|x| x.op), Some(Op::Phi { .. })) {
                return Some(false);
            }
        }
        let Some(inst) = ir.inst(def) else {
            return Some(false);
        };
        let operands: Vec<ValueId> = match inst.op {
            Op::Const { value, .. } => {
                return Some(matches!(
                    value,
                    dexrs_ir::ConstValue::I32(_)
                        | dexrs_ir::ConstValue::I64(_)
                        | dexrs_ir::ConstValue::String(_)
                        | dexrs_ir::ConstValue::Text(_)
                ));
            }
            Op::StaticGet { field, .. } => {
                return Some(
                    match field.field().and_then(|f| own_static(program, ty, f)) {
                        Some(f) => {
                            deps.push(f);
                            true
                        }
                        None => false,
                    },
                );
            }
            Op::ArrayGet { array, index, .. } => {
                if !own_array(program, ty, ir, array, self.positions, self.inexact, deps) {
                    return Some(false);
                }
                vec![index]
            }
            Op::Phi { args, .. } => ir.operands_of(args).to_vec(),
            Op::CheckCast { .. } | Op::Binary { .. } | Op::Unary { .. } | Op::Compare { .. } => {
                ir.uses_of(inst).collect()
            }
            _ => return Some(false),
        };
        for a in operands {
            if !self.pure(a, deps, depth + 1, fuel)? {
                return Some(false);
            }
        }
        Some(true)
    }
}

/// Whether an array of type `ty` is one the facts record as a table (§4.5, §10.7): one
/// dimension of primitives or strings.
fn table_type(ty: &str) -> bool {
    matches!(
        ty,
        "[Z" | "[B" | "[C" | "[S" | "[I" | "[J" | "[F" | "[D" | "[Ljava/lang/String;"
    )
}

/// The values `v` comes from through casts and phis.
fn roots(ir: &MethodIr, v: ValueId) -> Vec<ValueId> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut work = vec![v];
    while let Some(x) = work.pop() {
        if !seen.insert(x) || seen.len() > 256 {
            continue;
        }
        let def = ir.value(x).map(|val| val.def);
        match def {
            Some(dexrs_ir::Def::Phi(i)) => {
                if let Some(Op::Phi { args, .. }) = ir.inst(i).map(|inst| inst.op) {
                    work.extend(ir.operands_of(args).iter().copied());
                }
            }
            Some(dexrs_ir::Def::Inst(_)) => match def_inst(ir, x).map(|(_, inst)| inst.op) {
                Some(Op::CheckCast { obj, .. }) => work.push(obj),
                _ => out.push(x),
            },
            _ => out.push(x),
        }
    }
    out
}

/// The statics of class `ty` that `ir` stores. `None` when the fuel runs out.
fn own_stores(
    program: &Program<'_>,
    ty: TypeId,
    ir: &MethodIr,
    fuel: &mut Fuel,
) -> Option<BTreeSet<FieldId>> {
    let mut out = BTreeSet::new();
    for b in ir.block_ids() {
        for (_, inst) in ir.insts_of(b) {
            fuel.consume(1).ok()?;
            if let Op::StaticPut { field, .. } = inst.op {
                if let Some(f) = own_static(program, ty, field) {
                    out.insert(f);
                }
            }
        }
    }
    Some(out)
}
