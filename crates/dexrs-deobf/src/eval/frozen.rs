//! Frozen singletons in the evaluator (`docs/DEOBF.md` §10.6): the construction the facts'
//! merge runs, and the two reads through a frozen object (the `sget` of its static and an
//! `iget` on it).
//!
//! A frozen object enters an evaluation as an opaque value (§5.1) of its exact class, one per
//! static and evaluation (cached in [`Evaluator::statics`], so that two reads of the static
//! are one value). Being opaque, it refuses everything §5.1 refuses on an opaque value: an
//! `iput`, a `monitor-enter`, a branch or reference comparison on it, `instance-of`, a JDK
//! argument; a call on it is interpreted only when dispatch does not depend on the receiver.
//! It is never written (§10.6). An `iget` on it reads the facts' value of the field
//! ([`EvalFacts::frozen_field`]), a copy imported into the evaluation: an array as
//! [`Origin::Foreign`], which nothing writes and §6.3 never folds, imported once per
//! evaluation (cached under the instance field's id, which no static shares) so that two
//! reads of the field are one array, as in the original.
//!
//! [`EvalFacts::frozen_field`]: crate::facts::EvalFacts::frozen_field

use std::collections::BTreeMap;

use dexrs_ir::{Fuel, InvokeKind};
use dexrs_model::{FieldId, MethodId, TypeId};
use dexrs_plugin::WireValue;

use super::{Evaluator, Provenance};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::value::{ArrData, EvalValue, Exported, Obj, ObjId, Origin, wire_units};

impl<'a> Evaluator<'a, '_> {
    /// The value an `sget` of the resolved static `field` at a site in method `site` reads
    /// when the field holds a frozen singleton the read may see (§10.6, §4.6 rule 2): the
    /// evaluation's opaque value for it. `None` when the facts froze nothing there.
    pub(crate) fn frozen_static(&mut self, field: FieldId, site: MethodId) -> Option<EvalValue> {
        let facts: &'a crate::facts::EvalFacts = self.cx.facts;
        let class = facts.singleton(field, site)?;
        if let Some(v) = self.statics.get(&field) {
            return Some(v.clone());
        }
        let desc = self.desc(class);
        let v = self.opaque(desc, None);
        self.statics.insert(field, v.clone());
        Some(v)
    }

    /// The value an `iget` of instance field `key` (its resolved declaration) on `o` reads
    /// when `o` is a frozen singleton of the evaluation: `Ok(None)` when it is not one.
    ///
    /// # Errors
    ///
    /// [`Reason::Mutable`] when the facts do not let a read through the object see the field
    /// (§10.6); [`Reason::Budget`] and the heap's limit while importing the copy.
    pub(crate) fn frozen_get(
        &mut self,
        o: &EvalValue,
        key: FieldId,
    ) -> EvalResult<Option<EvalValue>> {
        if !matches!(o, EvalValue::Opaque(_)) {
            return Ok(None);
        }
        let facts: &'a crate::facts::EvalFacts = self.cx.facts;
        // The static this evaluation read the object from: its opaque value is its own, of
        // the object's exact class. One unit per further static of that class examined
        // (the first is the read's own).
        let Some(class) = self
            .opaque_type(o)
            .and_then(|d| self.cx.program.symbols().lookup_type(d))
        else {
            return Ok(None);
        };
        let mut holder = None;
        for (k, f) in facts.singletons_of(class).enumerate() {
            if k > 0 {
                self.charge(1)?;
            }
            if self.statics.get(&f) == Some(o) {
                holder = Some(f);
                break;
            }
        }
        let Some(x) = holder else { return Ok(None) };
        let Some(w) = facts.frozen_field(x, key) else {
            return refuse(
                Reason::Mutable,
                "a field of a frozen singleton the facts do not let a read see",
            );
        };
        let holds_array = matches!(w, WireValue::Array(_));
        if holds_array {
            if let Some(v) = self.statics.get(&key) {
                return Ok(Some(v.clone()));
            }
        }
        // Importing the copy builds its elements: one unit per element and code unit.
        self.charge(wire_units(w) as u64)?;
        let v = self.heap.import_with(w, Origin::Foreign)?;
        if holds_array {
            self.statics.insert(key, v.clone());
        }
        Ok(Some(v))
    }

    /// Builds `new class(args)` with constructor `ctor` from a site in `site` (the declaring
    /// class's `<clinit>`), as a new evaluation charged to `fuel` (§10.6,
    /// `PureFold.construct`): the arguments enter as arrays the evaluation owns (the prefix
    /// allocated them for this call alone), and every store outside the new object and the
    /// arrays it allocated refuses, as in any evaluation. The fields the construction stored,
    /// by resolved declaration, each in the value form, or `None` when a read through the
    /// frozen object must not see it: a value the form cannot carry (a scratch object, a box,
    /// a builder), a value holding an array the construction did not allocate (a static
    /// table), or holding an array another field also reaches.
    ///
    /// # Errors
    ///
    /// The refusal that stopped the construction; [`Reason::Platform`] when it named a
    /// framework member above `min-sdk` or outside the API-level table (the original's class
    /// initialisation would fail there, §3.1).
    pub(crate) fn construct_frozen(
        &mut self,
        site: MethodId,
        class: TypeId,
        ctor: MethodId,
        args: &[WireValue],
        fuel: &mut Fuel,
    ) -> EvalResult<Vec<(FieldId, Option<WireValue>)>> {
        self.begin();
        self.fuel = *fuel;
        self.stack.push(site);
        let made = self.construct_args(class, args);
        self.stack.pop();
        *fuel = self.fuel;
        let full = made?;
        self.invoke(site, InvokeKind::Direct, ctor, &full, fuel)?;
        let effects = self.effects.clone();
        if effects.api_unknown || u32::from(effects.max_api) > self.cx.opts.min_sdk {
            return refuse(
                Reason::Platform,
                "a construction naming a framework member above min-sdk",
            );
        }
        let Some(EvalValue::Ref(id)) = full.first() else {
            return refuse(Reason::Unmodelled, "constructed object");
        };
        let fields: BTreeMap<FieldId, EvalValue> = match self.heap.get(*id) {
            Some(Obj::Scratch(s)) if *s.class == *self.desc(class) => s.fields.clone(),
            _ => return refuse(Reason::Unmodelled, "constructed object"),
        };
        self.fuel = *fuel;
        let out = self.export_fields(&fields);
        *fuel = self.fuel;
        out
    }

    /// The receiver and the imported arguments of a construction.
    fn construct_args(&mut self, class: TypeId, args: &[WireValue]) -> EvalResult<Vec<EvalValue>> {
        let obj = self.new_instance(class)?;
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push(obj);
        for w in args {
            self.charge(wire_units(w) as u64)?;
            full.push(self.heap.import_with(w, Origin::Fresh)?);
        }
        Ok(full)
    }

    /// Which of `values` reach an array another of them also reaches: one walk over every
    /// array reachable from them, each array's elements visited once (the first value to
    /// reach it owns it; a later one meeting it marks both shared). One unit per array
    /// reached and per element of a reference array visited.
    fn shared_arrays(&mut self, values: &[&EvalValue]) -> EvalResult<Vec<bool>> {
        let mut owner: BTreeMap<ObjId, usize> = BTreeMap::new();
        let mut shared = vec![false; values.len()];
        for (k, v) in values.iter().enumerate() {
            let mut work: Vec<ObjId> = match v {
                EvalValue::Ref(id) => vec![*id],
                _ => Vec::new(),
            };
            while let Some(id) = work.pop() {
                self.charge(1)?;
                let Some(Obj::Array(a)) = self.heap.get(id) else {
                    continue;
                };
                match owner.get(&id) {
                    Some(&o) if o == k => continue,
                    Some(&o) => {
                        if let Some(s) = shared.get_mut(o) {
                            *s = true;
                        }
                        if let Some(s) = shared.get_mut(k) {
                            *s = true;
                        }
                        continue;
                    }
                    None => {}
                }
                owner.insert(id, k);
                if let ArrData::L(items) = &a.data {
                    let units = items.len() as u64;
                    work.extend(items.iter().filter_map(|i| match i {
                        EvalValue::Ref(r) => Some(*r),
                        _ => None,
                    }));
                    self.charge(units)?;
                }
            }
        }
        Ok(shared)
    }

    /// The constructed object's fields in the value form (see
    /// [`construct_frozen`](Self::construct_frozen)), charging one unit per array element
    /// and string code unit exported.
    fn export_fields(
        &mut self,
        fields: &BTreeMap<FieldId, EvalValue>,
    ) -> EvalResult<Vec<(FieldId, Option<WireValue>)>> {
        let p = self.cx.program;
        let s = p.symbols();
        // An array reached from two fields: its identity would be observable.
        let values: Vec<&EvalValue> = fields.values().collect();
        let per_field = self.shared_arrays(&values)?;
        let mut out = Vec::with_capacity(fields.len());
        for ((f, v), shared) in fields.iter().zip(per_field) {
            self.charge(1)?;
            let fresh = matches!(self.provenance(v), Provenance::NotArray | Provenance::Fresh);
            let Some(desc) = s.get_field(*f).map(|fs| s.type_desc(fs.ty)) else {
                out.push((*f, None));
                continue;
            };
            if shared || !fresh || matches!(v, EvalValue::Opaque(_) | EvalValue::Par(_)) {
                out.push((*f, None));
                continue;
            }
            let limit = usize::try_from(self.fuel.remaining()).unwrap_or(usize::MAX);
            let value = match self.heap.export_bounded(v, desc, limit) {
                Exported::Value(w, units) => {
                    self.charge(units as u64)?;
                    match w {
                        WireValue::Unknown { .. } | WireValue::Object { .. } => None,
                        w => Some(w),
                    }
                }
                Exported::OverLimit => return Err(Refusal::budget()),
                Exported::Unrepresentable => None,
            };
            out.push((*f, value));
        }
        Ok(out)
    }
}
