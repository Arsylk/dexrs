//! Singletons (`docs/DEOBF.md` §10.6): `static final T X = new T(<constants>)` in the
//! straight-line prefix of `<clinit>` (§4.5), built in the merge by interpreting `T.<init>`
//! (`PureFold.construct`), and frozen.
//!
//! The scan ([`candidates`]) finds, in the prefix the `<clinit>` simulation ran, each
//! `new-instance T` whose value has exactly two uses: the receiver of one `T.<init>` call
//! and one `sput` into a `static final` field X of the class, which is X's last store in the
//! prefix (directly or by a class-init helper). Every argument of the constructor call must
//! be known to the simulation and not stale (§4.5): a primitive, a string, `null`, a class
//! literal, or a one-dimensional array of primitives or strings that the prefix allocated,
//! filled only before the call with stores the simulation evaluated exactly (after the
//! first inexact write, of values that are not stale either: §4.5's taint rule), and that
//! nothing else uses (a later write would change what the object may hold, and another
//! holder would make the array's identity observable). The arguments are kept in the value
//! form with the position of the call in the prefix.
//!
//! The merge ([`construct`], and `Merge::singletons` in `merge.rs`) builds each candidate's
//! object with the evaluator over the facts recorded so far: interpretation refuses every
//! store outside the new object and the arrays the construction allocated, so nothing it
//! holds escaped while being built (§5.2, §5.3). The object's fields are then exported to the
//! value form; a field that holds a value the form cannot carry, an array the construction
//! did not allocate itself (a static table, say), or an array another field also reaches is
//! not readable. The merge then applies §10.6's read conditions per field.

use std::collections::{BTreeSet, HashMap, HashSet};

use dexrs_ir::{Def, Fuel, InstId, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassDef, CodeUnit, FieldId, MethodId, Program, TypeId};
use dexrs_plugin::{WireArray, WireValue};

use super::ir::{Stale, Use, Uses};
use crate::eval::{EvalCx, Evaluator, Frame};
use crate::value::{EvalValue, Obj};

/// The most fuel one construction (§10.6) uses; past it the candidate is not frozen.
pub(crate) const CONSTRUCT_FUEL: u64 = 20_000_000;

/// A singleton candidate of a class's `<clinit>` prefix (§10.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SingletonCandidate {
    /// The static the object is stored into (resolved, an own `static final` field).
    pub field: FieldId,
    /// The object's class.
    pub class: TypeId,
    /// The constructor the prefix calls, as named.
    pub ctor: MethodId,
    /// The constructor's arguments after the receiver, in the value form.
    pub args: Vec<WireValue>,
    /// The position of the constructor call in the prefix (an index into the instructions
    /// the simulation ran): the object's value settles there.
    pub pos: usize,
    /// The code unit of the `sput` into the static.
    pub sput_at: CodeUnit,
}

/// The parameter descriptors of method `m` (its prototype's), in order.
fn param_descs<'p>(program: &'p Program<'_>, m: MethodId) -> Option<Vec<&'p str>> {
    let s = program.symbols();
    let ms = s.get_method(m)?;
    let proto = s.get_proto(ms.proto)?;
    Some(proto.params.iter().map(|&t| s.type_desc(t)).collect())
}

/// Whether a value-form array holds an array (it is not one-dimensional).
fn nested(w: &WireValue) -> bool {
    matches!(w, WireValue::Array(WireArray::Ref { items, .. })
        if items.iter().any(|i| matches!(i, WireValue::Array(_))))
}

/// Whether the fill `u` of an array argument, run after the first inexact write (§4.5),
/// stores what the simulation knows: its index and value are each computed by an exact
/// prefix instruction and not stale (an operand from outside the prefix counts as stale
/// there, as in [`stale_values`](super::ir::stale_values)). A `fill-array-data` stores
/// constants.
fn late_fill_known(
    ir: &MethodIr,
    u: InstId,
    pos: &HashMap<InstId, usize>,
    inexact: &HashSet<InstId>,
    stale: &Stale,
) -> bool {
    let known = |v: ValueId| {
        !stale.value(v)
            && matches!(ir.value(v).map(|x| x.def),
                Some(Def::Inst(d)) if pos.contains_key(&d) && !inexact.contains(&d))
    };
    match ir.inst(u).map(|x| x.op) {
        Some(Op::ArrayPut { index, value, .. }) => known(index) && known(value),
        Some(Op::FillArrayData { .. }) => true,
        _ => false,
    }
}

/// The singleton candidates of class `cd`'s `<clinit>` (`ir`) after the simulation `ev`
/// ran its prefix (`ran`, with the instructions it did not evaluate exactly in `inexact` and
/// what its first inexact write made stale in `stale`) over `frame`; `last` gives the
/// position and instruction of each own static's last store in the prefix (`None` for a
/// helper's store), and `init_arrays` the contents of the constructor calls' array arguments
/// just before each call (the simulation may have run the constructor, which may write
/// them). One unit of fuel per instruction and use visited. `None` when the fuel runs out.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "the simulation's results, passed as they are, and §10.6's conditions on one \
              candidate kept together, in the scan's short names"
)]
pub(crate) fn candidates(
    program: &Program<'_>,
    cd: &ClassDef,
    ir: &MethodIr,
    ev: &Evaluator<'_, '_>,
    frame: &Frame,
    ran: &[InstId],
    inexact: &HashSet<InstId>,
    stale: &Stale,
    last: &HashMap<FieldId, (usize, Option<InstId>)>,
    init_arrays: &[(InstId, usize, WireValue)],
    fuel: &mut Fuel,
) -> Option<Vec<SingletonCandidate>> {
    let s = program.symbols();
    let mut out = Vec::new();
    let pos: HashMap<InstId, usize> = ran.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    fuel.consume(ran.len() as u64).ok()?;
    let mut uses: Option<Uses> = None;
    for &i in ran {
        fuel.consume(1).ok()?;
        let Some(Op::NewInstance { dst: obj, ty }) = ir.inst(i).map(|x| x.op) else {
            continue;
        };
        if program.class(ty).is_none() {
            continue;
        }
        let uses = uses.get_or_insert_with(|| {
            // One pass over the method, charged as such.
            let _ = fuel.consume(ir.insts.len() as u64);
            Uses::new(ir)
        });
        let list = uses.of(obj);
        fuel.consume(list.len() as u64).ok()?;
        // Exactly the constructor call on it and one store of it.
        let mut call: Option<(InstId, MethodId, Vec<ValueId>)> = None;
        let mut store: Option<(InstId, FieldId)> = None;
        let mut other = false;
        for u in list {
            let Use::Inst(u) = *u else {
                other = true;
                break;
            };
            match ir.inst(u).map(|x| x.op) {
                Some(Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    dst: None,
                }) if call.is_none() => {
                    let args = ir.operands_of(args);
                    let named = s.get_method(m);
                    let is_init = named.is_some_and(|ms| {
                        ms.class == ty && s.get_string(ms.name) == Some("<init>")
                    });
                    if !is_init
                        || args.first() != Some(&obj)
                        || args.iter().skip(1).any(|a| *a == obj)
                    {
                        other = true;
                        break;
                    }
                    call = Some((u, m, args.iter().skip(1).copied().collect()));
                }
                Some(Op::StaticPut { field, value, .. }) if value == obj && store.is_none() => {
                    store = Some((u, field));
                }
                _ => {
                    other = true;
                    break;
                }
            }
        }
        let (Some((call_i, ctor, args)), Some((sput_i, field)), false) = (call, store, other)
        else {
            continue;
        };
        let (Some(&call_pos), Some(&sput_pos)) = (pos.get(&call_i), pos.get(&sput_i)) else {
            continue;
        };
        if sput_pos < call_pos {
            continue;
        }
        // An own `static final` field, whose last store in the prefix is this one.
        let Some((c, k)) = program.resolve_field_def(field) else {
            continue;
        };
        let Some(own) = program.get_class_by_id(c).filter(|x| x.ty == cd.ty) else {
            continue;
        };
        let Some(fd) = own.fields.get(k) else {
            continue;
        };
        if !fd.is_static || !fd.access.is_final() {
            continue;
        }
        if last.get(&fd.id) != Some(&(sput_pos, Some(sput_i))) {
            continue;
        }
        let Some(descs) = param_descs(program, ctor) else {
            continue;
        };
        if descs.len() != args.len() {
            continue;
        }
        let mut wire = Vec::with_capacity(args.len());
        let mut seen_arrays: BTreeSet<ValueId> = BTreeSet::new();
        let mut ok = true;
        for (k, (&a, desc)) in args.iter().zip(&descs).enumerate() {
            fuel.consume(1).ok()?;
            if stale.values.contains(&a) {
                ok = false;
                break;
            }
            let def = ir.value(a).map(|v| v.def);
            let Some(Def::Inst(d)) = def else {
                ok = false;
                break;
            };
            if inexact.contains(&d) || !pos.contains_key(&d) {
                ok = false;
                break;
            }
            let Some(v) = frame.get(a) else {
                ok = false;
                break;
            };
            let is_array = matches!(v, EvalValue::Ref(id)
                if matches!(ev.heap().get(*id), Some(Obj::Array(_))));
            if is_array {
                if !seen_arrays.insert(a)
                    || !matches!(
                        ir.inst(d).map(|x| x.op),
                        Some(Op::NewArray { .. } | Op::FilledNewArray { .. })
                    )
                {
                    ok = false;
                    break;
                }
                // Filled before the call, exactly, and used by nothing else.
                let alist = uses.of(a);
                fuel.consume(alist.len() as u64).ok()?;
                for u in alist {
                    let Use::Inst(u) = *u else {
                        ok = false;
                        break;
                    };
                    if u == call_i {
                        continue;
                    }
                    let fills = matches!(
                        ir.inst(u).map(|x| x.op),
                        Some(Op::ArrayPut { array, .. } | Op::FillArrayData { array, .. })
                            if array == a
                    );
                    let reads = matches!(
                        ir.inst(u).map(|x| x.op),
                        Some(Op::ArrayGet { array, .. } | Op::ArrayLength { array, .. })
                            if array == a
                    );
                    let before = pos.get(&u).is_some_and(|&k| k < call_pos);
                    // A fill after the first inexact write that stores what memory may
                    // hold (§4.5): the simulation's contents may not be the original's.
                    let fresh = !stale.late(u) || late_fill_known(ir, u, &pos, inexact, stale);
                    if !(reads || (fills && before && fresh && !inexact.contains(&u))) {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
                // The contents just before the call.
                match init_arrays
                    .iter()
                    .find(|(i, at, _)| *i == call_i && *at == k + 1)
                {
                    Some((_, _, w)) if !nested(w) => wire.push(w.clone()),
                    _ => {
                        ok = false;
                        break;
                    }
                }
                continue;
            }
            match ev.export(v, desc) {
                Some(w)
                    if !matches!(w, WireValue::Unknown { .. } | WireValue::Object { .. })
                        && !nested(&w) =>
                {
                    wire.push(w);
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let sput_at = ir.inst(sput_i).map_or(CodeUnit(0), |x| x.at);
        out.push(SingletonCandidate {
            field: fd.id,
            class: ty,
            ctor,
            args: wire,
            pos: call_pos,
            sput_at,
        });
    }
    out.sort_by_key(|c| c.field);
    out.dedup_by_key(|c| c.field);
    Some(out)
}

/// Builds the object of `cand`, a candidate whose class's `<clinit>` is `clinit`, with an
/// evaluator over `cx` (§10.6): `new T` and `T.<init>(args)` from a site in `<clinit>`, on at
/// most [`CONSTRUCT_FUEL`] of `fuel`. The fields the construction stored, by resolved
/// declaration, each with its value in the value form, or `None` when a read through the
/// frozen object must not see it (a value the form cannot carry, an array the construction
/// did not allocate, an array another field also reaches). `None` when the construction
/// refused.
pub(crate) fn construct(
    cx: EvalCx<'_, '_>,
    clinit: MethodId,
    cand: &SingletonCandidate,
    fuel: &mut Fuel,
) -> Option<Vec<(FieldId, Option<WireValue>)>> {
    let budget = fuel.remaining().min(CONSTRUCT_FUEL);
    let mut own = Fuel::new(budget);
    let mut ev = Evaluator::new(cx);
    let out = ev.construct_frozen(clinit, cand.class, cand.ctor, &cand.args, &mut own);
    // What the construction used, whether or not it completed.
    let _ = fuel.consume(budget - own.remaining());
    out.ok()
}
