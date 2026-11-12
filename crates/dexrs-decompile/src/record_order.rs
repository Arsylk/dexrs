//! The order of a record's components when its class has no `dalvik.annotation.Record`
//! annotation (`docs/DECOMPILE.md` §11). The DEX lists instance fields sorted by name, so
//! their order is the component order only by chance; it is kept only when nothing below
//! tells the order, and the report says so.
//!
//! Only a constructor that calls its superclass's `<init>` (`java.lang.Record`, d8's
//! `RecordTag`) on `this` can be the canonical one: every other constructor of a record
//! starts with `this(..)` (JLS §8.10.4.2) and stores nothing, so its parameter order says
//! nothing of the components'.
//!
//! 1. **The canonical constructor's stores.** A constructor whose parameter types are the
//!    instance fields' types (as a multiset) and that stores each parameter, unchanged,
//!    into a distinct instance field of `this`: component `k` is the field parameter `k`
//!    goes to.
//! 2. **`toString`'s names.** The component names the generated `toString` passes: the
//!    names argument of its `ObjectMethods` call site, or the names string d8's helper call
//!    takes (`H.m(fields, C.class, "a;b")`), when they name every instance field once
//!    (matched through one index of the fields by name, [`FieldNames`]).
//! 3. **Stores and types.** A constructor of step 1's kind some of whose parameters are
//!    transformed before their store (a compact canonical constructor normalising them):
//!    the stored ones place their fields, and each remaining parameter takes the one
//!    remaining field of its type when its type is that of no other remaining parameter.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{ConstValue, Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::{ClassDef, FieldId, HandleTarget, MethodId, Program, ProgramValue, TypeId};

use crate::stage::StageIrs;

/// Where the order of a record's components came from, as the report names it.
pub(crate) mod source {
    /// The `dalvik.annotation.Record` annotation.
    pub(crate) const ANNOTATION: &str = "annotation";
    /// The canonical constructor's stores (with types for transformed parameters).
    pub(crate) const CONSTRUCTOR: &str = "constructor";
    /// The names the generated `toString` passes.
    pub(crate) const TO_STRING: &str = "toString";
    /// Nothing told the order: the DEX field order, sorted by name.
    pub(crate) const FIELDS: &str = "fields";
}

/// The component order of record class `def` whose instance fields are `instance` (in DEX
/// order), without its annotation: the components, where their order came from (a
/// [`source`] name), and the canonical constructor when the order came from it.
pub(crate) fn components(
    program: &Program<'_>,
    def: &ClassDef,
    instance: &[FieldId],
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> (Vec<FieldId>, &'static str, Option<MethodId>) {
    let s = program.symbols();
    let mut field_types: Vec<TypeId> = Vec::with_capacity(instance.len());
    for &f in instance {
        match s.get_field(f) {
            Some(x) => field_types.push(x.ty),
            None => return (instance.to_vec(), source::FIELDS, None),
        }
    }
    let mut sorted_types = field_types.clone();
    sorted_types.sort_unstable();
    let lift = |m: MethodId| {
        irs.ir(program, m, &mut Fuel::new(lift_budget))
            .map(std::borrow::Cow::into_owned)
    };
    // The constructors taking the fields' types in some order, each with its parameter
    // types and the field each parameter is stored into unchanged.
    let mut candidates: Vec<(MethodId, Vec<TypeId>, Vec<Option<FieldId>>)> = Vec::new();
    for m in def.methods.iter().map(|m| m.id) {
        let Some(sym) = s.get_method(m) else { continue };
        let Some(proto) = s.get_proto(sym.proto) else {
            continue;
        };
        if s.get_string(sym.name) != Some("<init>") || proto.params.len() != instance.len() {
            continue;
        }
        let mut params = proto.params.to_vec();
        params.sort_unstable();
        if params != sorted_types {
            continue;
        }
        let Some(ir) = lift(m) else { continue };
        if !calls_super_init(program, &ir, def) {
            continue;
        }
        let stores = direct_stores(&ir, instance);
        if let Some(order) = complete(&stores) {
            return (order, source::CONSTRUCTOR, Some(m));
        }
        candidates.push((m, proto.params.to_vec(), stores));
    }
    if let Some(order) = to_string_names(program, def, instance, &lift) {
        return (order, source::TO_STRING, None);
    }
    for (m, params, stores) in candidates {
        if let Some(order) = complete(&by_types(program, instance, &params, stores)) {
            return (order, source::CONSTRUCTOR, Some(m));
        }
    }
    (instance.to_vec(), source::FIELDS, None)
}

/// Whether constructor `ir` of record `def` calls its superclass's `<init>` on `this`.
fn calls_super_init(program: &Program<'_>, ir: &MethodIr, def: &ClassDef) -> bool {
    let s = program.symbols();
    let Some(sup) = def.superclass else {
        return false;
    };
    ir.insts.iter().any(|inst| {
        let Op::Invoke {
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        else {
            return false;
        };
        s.get_method(m)
            .is_some_and(|x| x.class == sup && s.get_string(x.name) == Some("<init>"))
            && ir
                .operands_of(args)
                .first()
                .is_some_and(|&v| param(ir, v) == Some(0))
    })
}

/// The instance fields of a record by name, for matching component names: a name two
/// fields share matches neither.
pub(crate) struct FieldNames<'p> {
    by_name: BTreeMap<&'p str, Option<FieldId>>,
    count: usize,
}

impl<'p> FieldNames<'p> {
    /// The index of `fields`.
    pub(crate) fn new(program: &'p Program<'_>, fields: &[FieldId]) -> Self {
        let s = program.symbols();
        let mut by_name: BTreeMap<&'p str, Option<FieldId>> = BTreeMap::new();
        for &f in fields {
            let Some(name) = s.get_field(f).and_then(|x| s.get_string(x.name)) else {
                continue;
            };
            by_name
                .entry(name)
                .and_modify(|e| *e = None)
                .or_insert(Some(f));
        }
        Self {
            by_name,
            count: fields.len(),
        }
    }

    /// The fields `names` name, in order, when each names exactly one field and no field
    /// twice; at most as many names are read as there are fields, plus one.
    pub(crate) fn all<'n>(&self, names: impl IntoIterator<Item = &'n str>) -> Option<Vec<FieldId>> {
        let mut order = Vec::new();
        let mut seen: BTreeSet<FieldId> = BTreeSet::new();
        for name in names {
            if order.len() >= self.count {
                return None;
            }
            let f = (*self.by_name.get(name)?)?;
            if !seen.insert(f) {
                return None;
            }
            order.push(f);
        }
        Some(order)
    }
}

/// The parameter position (`this` is 0) value `v` of `ir` is, when it is a parameter.
fn param(ir: &MethodIr, v: ValueId) -> Option<usize> {
    match ir.value(v)?.def {
        Def::Param(k) => Some(usize::from(k)),
        _ => None,
    }
}

/// For each declared parameter of constructor `ir`, the field of `fields` it stores
/// unchanged into `this` (its first such store).
fn direct_stores(ir: &MethodIr, fields: &[FieldId]) -> Vec<Option<FieldId>> {
    let mut slots: Vec<Option<FieldId>> = vec![None; fields.len()];
    for inst in &ir.insts {
        let Op::InstancePut {
            obj, field, value, ..
        } = inst.op
        else {
            continue;
        };
        if param(ir, obj) != Some(0) || !fields.contains(&field) {
            continue;
        }
        let Some(k) = param(ir, value).and_then(|k| k.checked_sub(1)) else {
            continue;
        };
        if let Some(slot) = slots.get_mut(k) {
            slot.get_or_insert(field);
        }
    }
    slots
}

/// The order `slots` give, when every slot holds a field and no field twice.
fn complete(slots: &[Option<FieldId>]) -> Option<Vec<FieldId>> {
    let order: Vec<FieldId> = slots.iter().copied().collect::<Option<_>>()?;
    let distinct: BTreeSet<FieldId> = order.iter().copied().collect();
    (distinct.len() == order.len()).then_some(order)
}

/// `stores` completed by type: each empty slot whose parameter type no other empty slot
/// has takes the one field of `fields` of that type no slot holds, when there is exactly
/// one.
fn by_types(
    program: &Program<'_>,
    fields: &[FieldId],
    params: &[TypeId],
    mut stores: Vec<Option<FieldId>>,
) -> Vec<Option<FieldId>> {
    let s = program.symbols();
    let used: BTreeSet<FieldId> = stores.iter().flatten().copied().collect();
    let free: Vec<FieldId> = fields
        .iter()
        .copied()
        .filter(|f| !used.contains(f))
        .collect();
    let empty: Vec<usize> = (0..stores.len())
        .filter(|&k| stores.get(k).is_some_and(Option::is_none))
        .collect();
    for &k in &empty {
        let Some(&t) = params.get(k) else { continue };
        let same_type_slots = empty.iter().filter(|&&j| params.get(j) == Some(&t)).count();
        let mut of_type = free
            .iter()
            .copied()
            .filter(|&f| s.get_field(f).is_some_and(|x| x.ty == t));
        if let (Some(f), None, 1) = (of_type.next(), of_type.next(), same_type_slots) {
            if let Some(slot) = stores.get_mut(k) {
                *slot = Some(f);
            }
        }
    }
    stores
}

/// The components named by the generated `toString` of `def`, when its names name every
/// field of `fields` exactly once.
fn to_string_names(
    program: &Program<'_>,
    def: &ClassDef,
    fields: &[FieldId],
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
) -> Option<Vec<FieldId>> {
    let s = program.symbols();
    let to_string = def.methods.iter().map(|m| m.id).find(|&m| {
        s.get_method(m).is_some_and(|sym| {
            s.get_string(sym.name) == Some("toString")
                && s.get_proto(sym.proto).is_some_and(|p| {
                    p.params.is_empty() && s.type_desc(p.ret) == "Ljava/lang/String;"
                })
        })
    })?;
    let ir = lift(to_string)?;
    let names = ir.insts.iter().find_map(|inst| {
        let Op::Invoke {
            kind, target, args, ..
        } = inst.op
        else {
            return None;
        };
        match target {
            InvokeTarget::CallSite(site) => object_methods_names(program, site, def.ty),
            InvokeTarget::Method(h) if kind == InvokeKind::Static => {
                d8_helper_names(program, &ir, h, ir.operands_of(args), def.ty)
            }
            _ => None,
        }
    })?;
    let order = FieldNames::new(program, fields).all(names.split(';').filter(|n| !n.is_empty()))?;
    (order.len() == fields.len()).then_some(order)
}

/// The names argument of an `ObjectMethods.bootstrap` call site for record `ty`.
fn object_methods_names(
    program: &Program<'_>,
    site: dexrs_model::CallSiteId,
    ty: TypeId,
) -> Option<String> {
    let s = program.symbols();
    let sym = program.call_site(site).ok()?;
    let handle = program.method_handle(sym.bootstrap).ok()?;
    let HandleTarget::Method(b) = handle.target else {
        return None;
    };
    let b = s.get_method(b)?;
    if s.type_desc(b.class) != "Ljava/lang/runtime/ObjectMethods;"
        || s.get_string(b.name) != Some("bootstrap")
    {
        return None;
    }
    match (sym.args.first(), sym.args.get(1)) {
        (Some(ProgramValue::Type(t)), Some(ProgramValue::String(n))) if *t == ty => {
            s.get_string(*n).map(str::to_owned)
        }
        _ => None,
    }
}

/// The names d8's `toString` helper call `H.m(fields, C.class, "a;b")` passes for record
/// `ty`, `H` being a synthetic class.
fn d8_helper_names(
    program: &Program<'_>,
    ir: &MethodIr,
    h: MethodId,
    args: &[ValueId],
    ty: TypeId,
) -> Option<String> {
    let s = program.symbols();
    let helper = s.get_method(h)?.class;
    if !program
        .class(helper)
        .is_some_and(|d| d.access.is_synthetic())
    {
        return None;
    }
    let [_, class, names] = args else {
        return None;
    };
    let constant = |v: ValueId| {
        let i = ir.value(v)?.def.inst()?;
        match ir.inst(i)?.op {
            Op::Const { value, .. } => Some(value),
            _ => None,
        }
    };
    match constant(*class)? {
        // The names, a pool string or a folded `Text` alike (`docs/DEOBF.md` §2.2).
        ConstValue::Class(t) if t == ty => ir
            .const_string(s, *names)
            .map(|n| String::from_utf16_lossy(&n)),
        _ => None,
    }
}
