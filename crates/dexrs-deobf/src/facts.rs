//! The whole-program facts the evaluator reads (`docs/DEOBF.md` §4), as data.
//!
//! [`EvalFacts`] is the seam between the facts (scan and merge, §4.1 to §4.8, §10.4 to
//! §10.7) and the evaluator (§5): the facts decide, the evaluator only asks. Every query
//! answers "nothing known" on an empty value ([`EvalFacts::default`]), so the evaluator run
//! with no facts refuses every program static read, treats no class initialisation as
//! init-pure and folds no instance field: sound, and what a merge that ran out of fuel
//! leaves (§1.3).
//!
//! The facts are built once per plan by the stage's `merge` and are immutable afterwards
//! (§1.5); this type is `Send + Sync` and holds no evaluator value. Values are in the
//! value form ([`WireValue`]); tables (§4.4, §4.5), scalars, pools (§10.7) and dex static
//! values (§10.5) are all static field values here, and their arrays enter an evaluation as
//! read-only arrays ([`Origin::Static`](crate::value::Origin::Static)).
//!
//! What each query promises:
//!
//! - [`static_value`](EvalFacts::static_value): the value a read of the resolved static
//!   field `field` at a site in method `site` sees (§4.6): the facts recorded a value for
//!   `field` (rules 1 and 3: no untrusted write, the array passes §4.4, a `String` store in
//!   the prefix), and `site` cannot run while the declaring class is being initialised
//!   (rule 2: `site` is not that class's `<clinit>` and is not in `during(D)`).
//! - [`instance_string`](EvalFacts::instance_string): the constant every construction stores
//!   into the final `String` field `field` (§4.7). The caller's IR may fold a read of it on
//!   any receiver (the read instruction stays, §6.2); the evaluator itself reads instance
//!   fields only of scratch objects (§5.2).
//! - [`init_pure`](EvalFacts::init_pure): the class's initialisation is init-pure (§4.2),
//!   which covers its superclasses and superinterfaces with default methods.
//! - [`static_kind`](EvalFacts::static_kind): a junk or parity-only static (§4.8, stage 4b).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{FieldId, MethodId, TypeId};
use dexrs_plugin::{StageFacts, WireValue};

/// A static the junk-static scan of §4.8 classified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StaticKind {
    /// Parity-only and never parity-tested: an unknown no result may depend on.
    Junk,
    /// Parity-only with a proven parity (`true` for odd): read as a parity-only value.
    Parity(bool),
}

/// What the facts know about one class: its initialisation and the methods that may run
/// while it is being initialised.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassFacts {
    /// Whether its initialisation is init-pure (§4.2).
    pub init_pure: bool,
    /// The methods reachable in the init graph from the `<clinit>`s its initialisation
    /// runs: `during(D)` (§4.2). Its own `<clinit>` is excluded by rule 2 of §4.6 anyway.
    pub during: BTreeSet<MethodId>,
    /// When `true`, every method may run during its initialisation (an unresolved edge to
    /// every method, §4.2); `during` is then ignored.
    pub during_everything: bool,
    /// The class's `<clinit>`, when it has one.
    pub clinit: Option<MethodId>,
}

/// A static field's recorded value and the class that declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticFact {
    /// The declaring class, whose initialisation stores the value.
    pub class: TypeId,
    /// The value after the class's initialisation.
    pub value: WireValue,
}

/// The facts the evaluator reads.
///
/// The whole-program facts the evaluator reads (`docs/DEOBF.md` §4), as data.
///
/// [`EvalFacts`] is the seam between the facts (scan and merge, §4.1 to §4.8, §10.4 to
/// §10.7) and the evaluator (§5): the facts decide, the evaluator only asks. Every query
/// answers "nothing known" on an empty value ([`EvalFacts::default`]), so the evaluator run
/// with no facts refuses every program static read, treats no class initialisation as
/// init-pure and folds no instance field: sound, and what a merge that ran out of fuel
/// leaves (§1.3).
///
/// The facts are built once per plan by the stage's `merge` and are immutable afterwards
/// (§1.5); this type is `Send + Sync` and holds no evaluator value. Values are in the
/// value form ([`WireValue`]); tables (§4.4, §4.5), scalars, pools (§10.7) and dex static
/// values (§10.5) are all static field values here, and their arrays enter an evaluation as
/// read-only arrays ([`Origin::Static`](crate::value::Origin::Static)).
///
/// What each query promises:
///
/// - [`static_value`](EvalFacts::static_value): the value a read of the resolved static
///   field `field` at a site in method `site` sees (§4.6): the facts recorded a value for
///   `field` (rules 1 and 3: no untrusted write, the array passes §4.4, a `String` store in
///   the prefix), and `site` cannot run while the declaring class is being initialised
///   (rule 2: `site` is not that class's `<clinit>` and is not in `during(D)`).
/// - [`instance_string`](EvalFacts::instance_string): the constant every construction stores
///   into the final `String` field `field` (§4.7). The caller's IR may fold a read of it on
///   any receiver (the read instruction stays, §6.2); the evaluator itself reads instance
///   fields only of scratch objects (§5.2).
/// - [`init_pure`](EvalFacts::init_pure): the class's initialisation is init-pure (§4.2),
///   which covers its superclasses and superinterfaces with default methods.
/// - [`static_kind`](EvalFacts::static_kind): a junk or parity-only static (§4.8, stage 4b).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvalFacts {
    classes: BTreeMap<TypeId, ClassFacts>,
    statics: BTreeMap<FieldId, StaticFact>,
    instance_strings: BTreeMap<FieldId, Box<[u16]>>,
    kinds: BTreeMap<FieldId, StaticKind>,
}

impl StageFacts for EvalFacts {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl EvalFacts {
    /// No facts: nothing is known.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing is recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
            && self.statics.is_empty()
            && self.instance_strings.is_empty()
            && self.kinds.is_empty()
    }

    /// Records what is known about class `ty`, replacing what was recorded.
    pub fn set_class(&mut self, ty: TypeId, facts: ClassFacts) {
        self.classes.insert(ty, facts);
    }

    /// Marks class `ty`'s initialisation init-pure, keeping the rest of its facts.
    pub fn set_init_pure(&mut self, ty: TypeId) {
        self.classes.entry(ty).or_default().init_pure = true;
    }

    /// Records the value of the resolved static field `field` of class `class` after the
    /// class's initialisation (§4.5, §4.6, §10.5, §10.7). The caller has checked §4.6 rules
    /// 1 and 3 and §4.4 for arrays; rule 2 is checked per site from `class`'s
    /// [`ClassFacts`], which the caller records with [`set_class`](Self::set_class).
    pub fn insert_static(&mut self, field: FieldId, class: TypeId, value: WireValue) {
        self.statics.insert(field, StaticFact { class, value });
    }

    /// Records the constant of the final instance `String` field `field` (§4.7).
    pub fn insert_instance_string(&mut self, field: FieldId, text: impl Into<Box<[u16]>>) {
        self.instance_strings.insert(field, text.into());
    }

    /// Records the junk-static classification of `field` (§4.8).
    pub fn insert_static_kind(&mut self, field: FieldId, kind: StaticKind) {
        self.kinds.insert(field, kind);
    }

    /// What is known about class `ty`.
    #[must_use]
    pub fn class(&self, ty: TypeId) -> Option<&ClassFacts> {
        self.classes.get(&ty)
    }

    /// Whether class `ty`'s initialisation is init-pure (§4.2); `false` when unknown.
    #[must_use]
    pub fn init_pure(&self, ty: TypeId) -> bool {
        self.classes.get(&ty).is_some_and(|c| c.init_pure)
    }

    /// Whether method `m` may run while class `ty` is being initialised: `m` is `ty`'s
    /// `<clinit>` or in `during(ty)`, or the facts do not know `ty` (§4.6 rule 2).
    #[must_use]
    pub fn may_run_during_init(&self, ty: TypeId, m: MethodId) -> bool {
        match self.classes.get(&ty) {
            None => true,
            Some(c) => c.during_everything || c.clinit == Some(m) || c.during.contains(&m),
        }
    }

    /// The recorded fact of the resolved static field `field`, whatever the site.
    #[must_use]
    pub fn static_fact(&self, field: FieldId) -> Option<&StaticFact> {
        self.statics.get(&field)
    }

    /// The value a read of the resolved static field `field` in method `site` sees (§4.6),
    /// `None` when the facts record none or the site may run while the declaring class is
    /// being initialised.
    #[must_use]
    pub fn static_value(&self, field: FieldId, site: MethodId) -> Option<&WireValue> {
        let fact = self.statics.get(&field)?;
        (!self.may_run_during_init(fact.class, site)).then_some(&fact.value)
    }

    /// The constant of the final instance `String` field `field` (§4.7).
    #[must_use]
    pub fn instance_string(&self, field: FieldId) -> Option<&[u16]> {
        self.instance_strings.get(&field).map(|t| &t[..])
    }

    /// The junk-static classification of `field` (§4.8), `None` for an ordinary static.
    #[must_use]
    pub fn static_kind(&self, field: FieldId) -> Option<StaticKind> {
        self.kinds.get(&field).copied()
    }

    /// The recorded static fields, in `FieldId` order.
    pub fn statics(&self) -> impl ExactSizeIterator<Item = (FieldId, &StaticFact)> {
        self.statics.iter().map(|(f, s)| (*f, s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_facts_know_nothing() {
        let f = EvalFacts::new();
        assert!(f.is_empty());
        assert!(!f.init_pure(TypeId(1)));
        assert!(f.may_run_during_init(TypeId(1), MethodId(0)));
        assert_eq!(f.static_value(FieldId(0), MethodId(0)), None);
        assert_eq!(f.instance_string(FieldId(0)), None);
        assert_eq!(f.static_kind(FieldId(0)), None);
    }

    #[test]
    fn a_static_read_folds_only_outside_the_class_initialisation() {
        let mut f = EvalFacts::new();
        let (d, field) = (TypeId(3), FieldId(9));
        f.insert_static(field, d, WireValue::Int(7));
        // The facts know nothing of D yet: every site may run during its initialisation.
        assert_eq!(f.static_value(field, MethodId(1)), None);
        f.set_class(
            d,
            ClassFacts {
                init_pure: true,
                during: [MethodId(2)].into(),
                during_everything: false,
                clinit: Some(MethodId(5)),
            },
        );
        assert_eq!(f.static_value(field, MethodId(1)), Some(&WireValue::Int(7)));
        assert_eq!(f.static_value(field, MethodId(2)), None, "in during(D)");
        assert_eq!(f.static_value(field, MethodId(5)), None, "D.<clinit>");
        assert!(f.init_pure(d));
        assert_eq!(f.static_fact(field).map(|s| s.class), Some(d));
        f.set_class(
            d,
            ClassFacts {
                during_everything: true,
                ..ClassFacts::default()
            },
        );
        assert_eq!(f.static_value(field, MethodId(1)), None);
        f.set_init_pure(TypeId(4));
        assert!(f.init_pure(TypeId(4)));
        f.insert_instance_string(FieldId(1), vec![0x61u16]);
        f.insert_static_kind(FieldId(2), StaticKind::Parity(true));
        assert_eq!(f.instance_string(FieldId(1)), Some(&[0x61u16][..]));
        assert_eq!(f.static_kind(FieldId(2)), Some(StaticKind::Parity(true)));
        assert_eq!(f.statics().len(), 1);
        let any: &dyn StageFacts = &f;
        assert!(any.as_any().downcast_ref::<EvalFacts>().is_some());
    }
}
