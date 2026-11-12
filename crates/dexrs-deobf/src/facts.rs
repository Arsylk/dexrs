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

use dexrs_model::{CodeUnit, FieldId, MethodId, TypeId};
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

/// Why the facts could not scan a method (`docs/DEOBF.md` §4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnscannedReason {
    /// The method has a code item that did not decode or lift.
    Lift,
    /// The scan of its class ran out of fuel (§1.3: the class counts as having every method
    /// unscanned).
    Budget,
}

impl UnscannedReason {
    /// The reason's name in `report.json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lift => "lift",
            Self::Budget => "budget",
        }
    }
}

/// What kind of init-graph edge enlarged a class's `during(D)` (§4.2, §12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EnlargeCause {
    /// An unresolved reflective or method-handle invocation, or a `Class.forName` with
    /// initialisation whose name is not a `const-string` (§4.2, second bullet).
    Reflection,
    /// A call to a framework member that receives a reference the evaluator does not model or
    /// of a type a program class extends or implements (§4.2, first bullet).
    FrameworkCallback,
}

impl EnlargeCause {
    /// The cause's name in `report.json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reflection => "reflection",
            Self::FrameworkCallback => "framework-callback",
        }
    }
}

/// One instruction whose unresolved init-graph edge enlarged a class's `during(D)` (§12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DuringEnlargement {
    /// The class D whose `during(D)` the edge enlarged.
    pub class: TypeId,
    /// The method holding the instruction.
    pub method: MethodId,
    /// The instruction's code unit in that method.
    pub at: CodeUnit,
    /// The kind of edge.
    pub cause: EnlargeCause,
    /// The number of methods the edge added to `during(D)` when the search of the init graph
    /// first crossed it (methods reached through it and not reached before).
    pub added: u64,
}

/// A write the facts could not resolve to a field, and how many fields it poisoned (§4.3,
/// §12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnresolvedWrite {
    /// The method holding the write.
    pub method: MethodId,
    /// The write's code unit in that method.
    pub at: CodeUnit,
    /// The number of program fields it counts as an untrusted write of.
    pub fields: u64,
}

/// A value or init-purity decision the facts refused because of the order of class
/// initialisation (the `clinit-order` refusals of §12.3 that the facts make).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClinitOrderRefusal {
    /// The class whose initialisation the refusal concerns.
    pub class: TypeId,
    /// The static whose value was not recorded (§4.6 rule 3, §4.5), or `None` when the
    /// class's init-purity was refused (§4.2: a run reached the initialisation of a class
    /// whose init-purity was being decided, or of a class that is neither guaranteed nor
    /// init-pure).
    pub field: Option<FieldId>,
    /// The instruction that refused, when one is known: the method and code unit.
    pub site: Option<(MethodId, CodeUnit)>,
    /// What refused, in words.
    pub detail: &'static str,
}

/// What the facts report about themselves (`docs/DEOBF.md` §12.3), kept beside the facts the
/// evaluator reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct FactsDiagnostics {
    unscanned: BTreeMap<MethodId, UnscannedReason>,
    disabled_fields: u64,
    disabled_classes: u64,
    unresolved_writes: Vec<UnresolvedWrite>,
    enlargements: Vec<DuringEnlargement>,
    clinit_order: Vec<ClinitOrderRefusal>,
    loaders: BTreeSet<MethodId>,
    framework_init: u64,
    exhausted: bool,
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
    diagnostics: FactsDiagnostics,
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

    /// Whether no fact is recorded that a query answers from (the report's entries do not
    /// count).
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

    /// The recorded instance `String` fields (§4.7), in `FieldId` order.
    pub fn instance_strings(&self) -> impl ExactSizeIterator<Item = (FieldId, &[u16])> {
        self.instance_strings.iter().map(|(f, t)| (*f, &t[..]))
    }

    /// The classes the facts know, in `TypeId` order.
    pub fn classes(&self) -> impl ExactSizeIterator<Item = (TypeId, &ClassFacts)> {
        self.classes.iter().map(|(t, c)| (*t, c))
    }

    // What §12.3 reports of the facts. None of it changes a query's answer.

    /// Records that method `m` could not be scanned, and why (§4.1). The first reason
    /// recorded for a method stays.
    pub fn insert_unscanned(&mut self, m: MethodId, reason: UnscannedReason) {
        self.diagnostics.unscanned.entry(m).or_insert(reason);
    }

    /// Records how many fields and classes the unscanned methods disqualified (§4.1).
    pub fn set_disabled(&mut self, fields: u64, classes: u64) {
        self.diagnostics.disabled_fields = fields;
        self.diagnostics.disabled_classes = classes;
    }

    /// Records an unresolved write and the number of fields it poisoned (§4.3).
    pub fn push_unresolved_write(&mut self, write: UnresolvedWrite) {
        self.diagnostics.unresolved_writes.push(write);
    }

    /// Records an enlargement of a class's `during(D)` (§4.2).
    pub fn push_enlargement(&mut self, e: DuringEnlargement) {
        self.diagnostics.enlargements.push(e);
    }

    /// Records a `clinit-order` refusal of the facts.
    pub fn push_clinit_order(&mut self, r: ClinitOrderRefusal) {
        self.diagnostics.clinit_order.push(r);
    }

    /// Records a method that constructs a class loader or calls `loadDex` (§4.1).
    pub fn insert_loader_method(&mut self, m: MethodId) {
        self.diagnostics.loaders.insert(m);
    }

    /// Records the number of init-purity decisions that rest on the framework-initialisation
    /// assumption (§4.1).
    pub fn set_framework_init_decisions(&mut self, n: u64) {
        self.diagnostics.framework_init = n;
    }

    /// Records that the scan or the merge ran out of fuel, so the facts are a sound subset.
    pub fn set_exhausted(&mut self) {
        self.diagnostics.exhausted = true;
    }

    /// The methods that could not be scanned, with their reasons, in `MethodId` order (§4.1).
    pub fn unscanned(&self) -> impl ExactSizeIterator<Item = (MethodId, UnscannedReason)> {
        self.diagnostics.unscanned.iter().map(|(m, r)| (*m, *r))
    }

    /// The number of fields the unscanned methods disqualified (§4.1): fields that could
    /// otherwise have counted as immutable.
    #[must_use]
    pub fn disabled_fields(&self) -> u64 {
        self.diagnostics.disabled_fields
    }

    /// The number of classes the unscanned methods disqualified (§4.1): classes that get no
    /// table, scalar or pool facts because one of their methods is unscanned.
    #[must_use]
    pub fn disabled_classes(&self) -> u64 {
        self.diagnostics.disabled_classes
    }

    /// The unresolved writes and the fields each poisoned (§4.3), in the order of their
    /// methods and code units.
    #[must_use]
    pub fn unresolved_writes(&self) -> &[UnresolvedWrite] {
        &self.diagnostics.unresolved_writes
    }

    /// The `during(D)` enlargements by unresolved reflection or framework callbacks (§4.2),
    /// in the order of their classes, then methods and code units.
    #[must_use]
    pub fn enlargements(&self) -> &[DuringEnlargement] {
        &self.diagnostics.enlargements
    }

    /// The facts' `clinit-order` refusals, in class order.
    #[must_use]
    pub fn clinit_order_refusals(&self) -> &[ClinitOrderRefusal] {
        &self.diagnostics.clinit_order
    }

    /// The methods that construct class loaders or call `loadDex` (§4.1), in `MethodId`
    /// order.
    pub fn loader_methods(&self) -> impl ExactSizeIterator<Item = MethodId> + '_ {
        self.diagnostics.loaders.iter().copied()
    }

    /// The number of init-purity decisions that rest on the framework-initialisation
    /// assumption (§4.1).
    #[must_use]
    pub fn framework_init_decisions(&self) -> u64 {
        self.diagnostics.framework_init
    }

    /// Whether the scan or the merge ran out of fuel (§1.5): the facts are then the subset
    /// it could prove sound.
    #[must_use]
    pub fn exhausted(&self) -> bool {
        self.diagnostics.exhausted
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
