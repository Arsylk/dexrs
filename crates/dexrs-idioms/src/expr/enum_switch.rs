//! The enum switch pass: d8's `switch (e.ordinal())`, and javac's `switch
//! ($SwitchMap$…[e.ordinal()])` through a synthetic map class, are `switch (e)`
//! (`docs/DECOMPILE.md` §8).
//!
//! For the ordinal form every case key is the ordinal of exactly one constant, read from
//! the enum's `<clinit>`: each `new E("NAME", k, ..)` stored into an `ACC_ENUM` field of
//! `E` gives ordinal `k` to that field. The enum must be one the program defines (lifted
//! through `lift_other` when it is outside the unit); a framework enum is left alone, the
//! class set not being known to record its constants in declaration order. For the map
//! form the map class's `<clinit>` must map every case key to one constant (`map[E.X
//! .ordinal()] = k`) in the one fresh array it assigns the field, and the map class must be
//! otherwise unused: no other code writes the field, and every other read of it only
//! indexes the array (a store into it, or the array escaping anywhere, would change the
//! mapping behind the switch's back). The map class is hidden once nothing printed refers
//! to it.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CaseLabel, Expr, ExprKind, HiddenReason, HideKind, Literal, MemberKey, Stmt, UnitAst,
};
use dexrs_ir::{ConstValue, Def, Fuel, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{FieldId, MethodId, TypeId};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_methods};
use crate::expr::util::{as_call, method_is, method_name};
use crate::facts::UnitFacts;
use crate::hide::hide_if_unreferenced;
use crate::walk;

/// Ordinal and map switches over enums to `switch (e)`.
pub(crate) struct EnumSwitch;

/// The instruction that defines `v`, when an instruction does.
fn def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    match ir.value(v)?.def {
        Def::Inst(i) => ir.inst(i).map(|x| &x.op),
        _ => None,
    }
}

/// The `int` constant `v` is.
fn const_int(ir: &MethodIr, v: ValueId) -> Option<i32> {
    match def_op(ir, v)? {
        Op::Const {
            value: ConstValue::I32(x),
            ..
        } => Some(*x),
        _ => None,
    }
}

/// The `<clinit>` of class `ty`, when the program defines it.
fn clinit_of(cx: &Cx<'_>, ty: TypeId) -> Option<MethodId> {
    let def = cx.program().class(ty)?;
    def.methods
        .iter()
        .find(|m| method_name(cx.symbols(), m.id) == Some("<clinit>"))
        .map(|m| m.id)
}

/// The constants of enum `e` by ordinal, from its `<clinit>`; `None` when `e` is not an
/// enum the program defines or its `<clinit>` does not have the javac or d8 shape.
pub(crate) fn ordinals(cx: &Cx<'_>, e: TypeId) -> Option<BTreeMap<i32, FieldId>> {
    let program = cx.program();
    let def = program.class(e)?;
    if !def.access.is_enum() {
        return None;
    }
    let enum_fields: Vec<FieldId> = def
        .fields
        .iter()
        .filter(|f| f.is_static && f.access.is_enum())
        .map(|f| f.id)
        .collect();
    let clinit = clinit_of(cx, e)?;
    let ir = cx.facts.ir(clinit)?;
    if !cx.charge(ir.insts.len() as u64) {
        return None;
    }
    // The ordinal argument of each constructor call: (this, name, ordinal, ..).
    let mut ordinal_of: BTreeMap<ValueId, Option<i32>> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        {
            if method_name(cx.symbols(), m) == Some("<init>") {
                let a = ir.operands_of(args);
                if let Some(this) = a.first() {
                    let k = a.get(2).and_then(|v| const_int(&ir, *v));
                    ordinal_of.entry(*this).or_insert(k);
                }
            }
        }
    }
    let mut out: BTreeMap<i32, FieldId> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::StaticPut { field, value, .. } = inst.op else {
            continue;
        };
        if !enum_fields.contains(&field) {
            continue;
        }
        let Some(Op::NewInstance { .. }) = def_op(&ir, value) else {
            return None;
        };
        let k = (*ordinal_of.get(&value)?)?;
        if out.insert(k, field).is_some() {
            return None;
        }
    }
    (out.len() == enum_fields.len()).then_some(out)
}

/// Whether value `v` of `ir` is read anywhere: by an instruction other than one `allowed`
/// accepts, or by a terminator.
fn used_beyond(ir: &MethodIr, v: ValueId, allowed: impl Fn(&Op) -> bool) -> bool {
    let by_inst = ir
        .insts
        .iter()
        .any(|inst| ir.uses_of(inst).any(|u| u == v) && !allowed(&inst.op));
    by_inst
        || ir.block_ids().any(|b| {
            ir.block(b)
                .is_some_and(|blk| blk.term.uses().into_iter().flatten().any(|u| u == v))
        })
}

/// Whether every code outside the map class's `<clinit>` only reads map field `map` and
/// only indexes what it read (`map[k]`), so that the mapping the `<clinit>` stores is the
/// one every switch sees: the map class is otherwise unused (`docs/DECOMPILE.md` §8).
fn map_only_indexed(cx: &Cx<'_>, map: FieldId, clinit: MethodId) -> bool {
    let mut readers: BTreeSet<MethodId> = BTreeSet::new();
    for site in cx.program().xrefs_to_field(map) {
        if site.method == clinit {
            continue;
        }
        if !site.is_read() {
            return false;
        }
        readers.insert(site.method);
    }
    for m in readers {
        let Some(ir) = cx.facts.ir(m) else {
            return false;
        };
        // Two visits of the method: its reads of the map, then every use of what they read.
        if !cx.charge((ir.insts.len() as u64).saturating_mul(2)) {
            return false;
        }
        let read: BTreeSet<ValueId> = ir
            .insts
            .iter()
            .filter_map(|inst| match inst.op {
                Op::StaticGet { dst, field, .. } if field.field() == Some(map) => Some(dst),
                _ => None,
            })
            .collect();
        if read.is_empty() {
            continue;
        }
        // A value read from the map is used only as the array of an element read (not as
        // its index).
        let indexed_only = |op: &Op, v: ValueId| matches!(*op, Op::ArrayGet { array, index, .. } if array == v && index != v);
        let misused = ir.insts.iter().any(|inst| {
            ir.uses_of(inst)
                .any(|u| read.contains(&u) && !indexed_only(&inst.op, u))
        }) || ir.block_ids().any(|b| {
            ir.block(b).is_some_and(|blk| {
                blk.term
                    .uses()
                    .into_iter()
                    .flatten()
                    .any(|u| read.contains(&u))
            })
        });
        if misused {
            return false;
        }
    }
    true
}

/// The constants of map field `map` by case key, from its class's `<clinit>`: the field is
/// assigned one fresh array there, every store into it is `map[E.X.ordinal()] = k`, the
/// array is used for nothing else, and no other code writes it ([`map_only_indexed`]).
fn map_keys(cx: &Cx<'_>, map: FieldId) -> Option<BTreeMap<i32, FieldId>> {
    let symbols = cx.symbols();
    let class = symbols.get_field(map)?.class;
    let clinit = clinit_of(cx, class)?;
    let ir = cx.facts.ir(clinit)?;
    if !cx.charge(ir.insts.len() as u64) {
        return None;
    }
    // The values that are the map array: what the <clinit> stores into the field (once, a
    // new array) and every read of the field.
    let mut aliases: Vec<ValueId> = Vec::new();
    let mut stores = 0usize;
    for inst in &ir.insts {
        match inst.op {
            Op::StaticPut { field, value, .. } if field == map => {
                stores += 1;
                if !matches!(def_op(&ir, value), Some(Op::NewArray { .. })) {
                    return None;
                }
                aliases.push(value);
            }
            Op::StaticGet { dst, field, .. } if field.field() == Some(map) => aliases.push(dst),
            _ => {}
        }
    }
    if stores != 1 {
        return None;
    }
    for &a in &aliases {
        let store_or_put = |op: &Op| match *op {
            Op::StaticPut { field, value, .. } => field == map && value == a,
            Op::ArrayPut {
                array,
                index,
                value,
                ..
            } => array == a && index != a && value != a,
            _ => false,
        };
        if used_beyond(&ir, a, store_or_put) {
            return None;
        }
    }
    if !map_only_indexed(cx, map, clinit) {
        return None;
    }
    let mut out: BTreeMap<i32, FieldId> = BTreeMap::new();
    for inst in &ir.insts {
        let Op::ArrayPut {
            array,
            index,
            value,
            ..
        } = inst.op
        else {
            continue;
        };
        if !aliases.contains(&array) {
            continue;
        }
        let Some(Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        }) = def_op(&ir, index)
        else {
            return None;
        };
        if !method_is(symbols, *m, "ordinal", &[], "I") {
            return None;
        }
        let [c] = ir.operands_of(*args) else {
            return None;
        };
        let Some(Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(constant),
            ..
        }) = def_op(&ir, *c)
        else {
            return None;
        };
        let k = const_int(&ir, value)?;
        if out.insert(k, *constant).is_some() {
            return None;
        }
    }
    Some(out)
}

/// The enum value an `ordinal()` call is made on.
fn ordinal_of<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<&'e Expr> {
    let (m, Some(recv), []) = as_call(e)? else {
        return None;
    };
    method_is(cx.symbols(), m, "ordinal", &[], "I").then_some(recv)
}

/// The ordinal mappings computed in one pass run, by enum or map field.
#[derive(Default)]
struct Cache {
    enums: BTreeMap<TypeId, Option<BTreeMap<i32, FieldId>>>,
    maps: BTreeMap<FieldId, Option<BTreeMap<i32, FieldId>>>,
}

/// Rewrites switch `s` when its subject is an ordinal or a map lookup of one; records the
/// map field it read, if any, and returns whether it changed.
fn rewrite(cx: &Cx<'_>, s: &mut Stmt, maps: &mut BTreeSet<FieldId>, cache: &mut Cache) -> bool {
    let Stmt::Switch { subject, cases } = s else {
        return false;
    };
    let (value, keys, map) = if let Some(v) = ordinal_of(cx, subject) {
        let Some(t) = cx.sure_type(v).and_then(|t| t.class_id()) else {
            return false;
        };
        let Some(keys) = cache
            .enums
            .entry(t)
            .or_insert_with(|| ordinals(cx, t))
            .clone()
        else {
            return false;
        };
        (v.clone(), keys, None)
    } else if let ExprKind::ArrayIndex { arr, idx } = &subject.kind {
        let (Some((None, map)), Some(v)) = (walk::as_field(arr), ordinal_of(cx, idx)) else {
            return false;
        };
        let Some(keys) = cache
            .maps
            .entry(map)
            .or_insert_with(|| map_keys(cx, map))
            .clone()
        else {
            return false;
        };
        (v.clone(), keys, Some(map))
    } else {
        return false;
    };
    let mut labels: Vec<Vec<CaseLabel>> = Vec::with_capacity(cases.len());
    for c in cases.iter() {
        let mut out = Vec::with_capacity(c.labels.len());
        for l in &c.labels {
            let CaseLabel::Lit(Literal::Int(k)) = l else {
                return false;
            };
            let Some(f) = keys.get(k) else {
                return false;
            };
            if out.contains(&CaseLabel::Enum(*f)) {
                return false;
            }
            out.push(CaseLabel::Enum(*f));
        }
        labels.push(out);
    }
    // One constant per label across the whole switch.
    let mut all: Vec<&CaseLabel> = labels.iter().flatten().collect();
    let n = all.len();
    all.sort_by_key(|l| match l {
        CaseLabel::Enum(f) => f.0,
        CaseLabel::Lit(_) => u32::MAX,
    });
    all.dedup();
    if all.len() != n {
        return false;
    }
    for (c, l) in cases.iter_mut().zip(labels) {
        c.labels = l;
    }
    let prov = subject.prov;
    *subject = value.with_prov(prov);
    if let Some(m) = map {
        maps.insert(m);
    }
    true
}

impl Pass for EnumSwitch {
    fn name(&self) -> &'static str {
        "enum switch"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut maps: BTreeSet<FieldId> = BTreeSet::new();
        let mut cache = Cache::default();
        let changed = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| {
                !walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::Switch { .. }))
                    .items
                    .is_empty()
            },
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut changed = false;
                    for s in list.iter_mut() {
                        changed |= rewrite(cx, s, &mut maps, &mut cache);
                    }
                    changed
                })
                .changed
            },
        );
        // A map class the unit holds is hidden once nothing printed refers to it: one walk
        // of the unit per map class, however many switches read it.
        let symbols = facts.symbols();
        let classes: BTreeSet<TypeId> = maps
            .iter()
            .filter_map(|m| symbols.get_field(*m).map(|f| f.class))
            .collect();
        for class in classes {
            let Some(cid) = facts.program.class_id(class) else {
                continue;
            };
            if facts.in_unit(cid) && facts.all_refs_in_unit(crate::RefKey::Class(class)) {
                hide_if_unreferenced(
                    unit,
                    symbols,
                    MemberKey::Class(cid),
                    HiddenReason::new(HideKind::Pass("enum switch")),
                );
            }
        }
        changed
    }
}
