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
//! - [`static_kind`](EvalFacts::static_kind): a junk or parity-only static (§4.8): a private
//!   static whose values reach nothing but arithmetic, stores into other such statics and,
//!   for a parity static, parity tests, and whose parity at every read is proven.
//! - [`singleton`](EvalFacts::singleton) and [`frozen_field`](EvalFacts::frozen_field): a
//!   `static final` field holding an object its `<clinit>` built with constants (§10.6), and
//!   the values a read through the frozen object sees.
//! - [`clinit_read`](EvalFacts::clinit_read): inside `D.<clinit>`, the value a read of one
//!   of D's own statics (an `sget`, or an `aget` of an array such a static holds) sees at an
//!   instruction of the straight-line prefix the simulation evaluated exactly (§4.6's
//!   in-`<clinit>` reads, the `clinit_reads` of stage 4b).
//! - [`read_trust`](EvalFacts::read_trust) and [`clinit_read_trust`](EvalFacts::clinit_read_trust):
//!   which rule of §4.1's fifth assumption (`trust-statics`) a read the facts admit rests on,
//!   `None` when the strict facts admit it too; [`trust_counts`](EvalFacts::trust_counts):
//!   the values recorded only because of each rule (§12.3).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_model::{CodeUnit, FieldId, MethodId, TypeId};
use dexrs_plugin::{StageFacts, WireValue};

/// A sound closed interval and known-bit mask for a static `int` field whose initial value
/// and every write in the program are proven constants (even if written multiple times, e.g.
/// obfuscator decoy writes in opaque branches).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StaticIntRange {
    /// The field's declaring class (checked against `<clinit>` / `during(D)`).
    pub class: TypeId,
    /// Minimum possible signed 32-bit value across all writes.
    pub min: i32,
    /// Maximum possible signed 32-bit value across all writes.
    pub max: i32,
    /// Bits proven to be `0` in every possible value.
    pub known_zeros: u32,
    /// Bits proven to be `1` in every possible value.
    pub known_ones: u32,
    /// Sorted, deduplicated exact possible values when `small_len > 0`; zeroed when `small_len == 0`.
    pub small_values: [i32; 8],
    /// Number of valid entries in `small_values` (`1..=8` when every possible value fits in
    /// `<= 8` distinct values, `0` when more than 8 distinct values are possible).
    pub small_len: u8,
}

/// Inserts `val` into the sorted, deduplicated prefix `buf[..*len]`.
/// Returns `false` if inserting a new distinct value would exceed capacity 8.
fn insert_small_sorted(buf: &mut [i32; 8], len: &mut usize, val: i32) -> bool {
    let mut pos = 0usize;
    while pos < *len {
        let cur = buf.get(pos).copied().unwrap_or(0);
        if cur == val {
            return true;
        }
        if cur > val {
            break;
        }
        pos += 1;
    }
    if *len >= buf.len() {
        return false;
    }
    let mut j = *len;
    while j > pos {
        let prev = buf.get(j - 1).copied().unwrap_or(0);
        if let Some(slot) = buf.get_mut(j) {
            *slot = prev;
        }
        j -= 1;
    }
    if let Some(slot) = buf.get_mut(pos) {
        *slot = val;
    }
    *len += 1;
    true
}

impl StaticIntRange {
    /// Builds a sound range and known-bits summary over all possible constant values `values`.
    /// Returns `None` when `values` is empty.
    #[must_use]
    pub fn from_values(class: TypeId, values: impl IntoIterator<Item = i32>) -> Option<Self> {
        let mut iter = values.into_iter();
        let first = iter.next()?;
        let mut min = first;
        let mut max = first;
        let mut known_zeros = !(first as u32);
        let mut known_ones = first as u32;
        let mut small_values = [0i32; 8];
        let mut small_len = 1usize;
        let mut overflow = false;
        if let Some(slot) = small_values.get_mut(0) {
            *slot = first;
        }
        for v in iter {
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
            known_zeros &= !(v as u32);
            known_ones &= v as u32;
            if !overflow && !insert_small_sorted(&mut small_values, &mut small_len, v) {
                overflow = true;
                small_len = 0;
                small_values = [0i32; 8];
            }
        }
        Some(Self {
            class,
            min,
            max,
            known_zeros,
            known_ones,
            small_values,
            small_len: small_len as u8,
        })
    }
}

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

/// A rule of §4.1's fifth assumption (`trust-statics`): a rule the strict facts apply and
/// the trusting facts do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrustRule {
    /// (a) A reflective, method-handle, `VarHandle`, `Unsafe` or field-updater write whose
    /// target field does not resolve writes no static field of the program (§4.3).
    Writes,
    /// (b) A reflective lookup whose field does not resolve obtains no static array of the
    /// program (§4.4).
    Lookups,
    /// (c) A framework call that may call back into program code calls back into none that
    /// reads the statics of the class whose initialisation it runs during (§4.2).
    Callbacks,
}

impl TrustRule {
    /// The three rules, in the order (a), (b), (c).
    pub const ALL: [Self; 3] = [Self::Writes, Self::Lookups, Self::Callbacks];

    /// The rule's letter in `docs/DEOBF.md` §4.1: `a`, `b` or `c`.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Self::Writes => 'a',
            Self::Lookups => 'b',
            Self::Callbacks => 'c',
        }
    }

    /// The rule's name in `report.json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Writes => "writes",
            Self::Lookups => "lookups",
            Self::Callbacks => "callbacks",
        }
    }

    /// The rule's index in [`ALL`](Self::ALL) and in [`TrustCounts`]' arrays.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Writes => 0,
            Self::Lookups => 1,
            Self::Callbacks => 2,
        }
    }
}

/// What the facts recorded only because of `trust-statics` (§4.1's fifth assumption,
/// §12.3), per rule, indexed by [`TrustRule::index`]: each value is counted once, under the
/// first rule in the order (a), (b), (c) that the strict facts would have applied to it. All
/// zero when the option is off. The reads the stage admits are counted by the stage, from
/// [`EvalFacts::read_trust`] and [`EvalFacts::clinit_read_trust`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TrustCounts {
    /// The static values (§4.5, §4.6, §10.5) recorded only because of each rule.
    pub values: [u64; 3],
    /// The in-`<clinit>` reads (§4.6) recorded only because of each rule.
    pub clinit_reads: [u64; 3],
}

/// What `during(D)` the strict facts (without rule (c) of `trust-statics`) would have
/// computed beyond the trusting one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum StrictDuring {
    /// Every method.
    Everything,
    /// These methods besides the trusting `during(D)`.
    Extra(BTreeSet<MethodId>),
}

/// An in-`<clinit>` read the facts recorded (§4.6).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ClinitRead {
    value: WireValue,
    rests: Option<TrustRule>,
}

/// A frozen singleton (§10.6): the class that declares its static, the object's exact class
/// and the instance fields a read through it may see, with their values.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Singleton {
    /// The class whose `<clinit>` stores it (rule 2 of §4.6 is checked against it).
    decl: TypeId,
    /// The object's class.
    class: TypeId,
    /// The readable instance fields (resolved declarations) and their values.
    fields: BTreeMap<FieldId, WireValue>,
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

/// What kind of instruction a reflective write is (§4.3, §12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WriteKind {
    /// `Field.set*`.
    FieldSet,
    /// A `sun.misc.Unsafe` or `jdk.internal.misc.Unsafe` member that writes memory.
    Unsafe,
    /// An `Atomic*FieldUpdater` write.
    Updater,
    /// A `VarHandle` write access mode.
    VarHandle,
    /// A `MethodHandles.Lookup` setter or `VarHandle` lookup (`findSetter`,
    /// `findStaticSetter`, `findVarHandle`, `findStaticVarHandle`, `unreflectSetter`,
    /// `unreflectVarHandle`), recorded at the lookup site.
    MethodHandle,
}

impl WriteKind {
    /// The kind's name in `report.json`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FieldSet => "field-set",
            Self::Unsafe => "unsafe",
            Self::Updater => "updater",
            Self::VarHandle => "var-handle",
            Self::MethodHandle => "method-handle",
        }
    }
}

/// A write the facts could not resolve to a field, and how many fields it poisoned (§4.3,
/// §12.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnresolvedWrite {
    /// The method holding the write.
    pub method: MethodId,
    /// The write's code unit in that method.
    pub at: CodeUnit,
    /// The number of program fields it counts as an untrusted write of, under the run's
    /// rules (with `trust-statics`, instance fields only), after the narrowings of §4.3.
    pub fields: u64,
    /// What kind of write it is.
    pub kind: WriteKind,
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
/// - [`static_kind`](EvalFacts::static_kind): a junk or parity-only static (§4.8).
/// - [`singleton`](EvalFacts::singleton) and [`frozen_field`](EvalFacts::frozen_field): a
///   frozen singleton (§10.6) and the fields a read through it sees.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvalFacts {
    classes: BTreeMap<TypeId, ClassFacts>,
    statics: BTreeMap<FieldId, StaticFact>,
    /// Per-field refined `during` set for static fields proven stored before any method
    /// outside this set can execute during their declaring class's `<clinit>`.
    field_during: BTreeMap<FieldId, BTreeSet<MethodId>>,
    static_int_ranges: BTreeMap<FieldId, StaticIntRange>,
    int_helper_ranges: BTreeMap<MethodId, StaticIntRange>,
    hashcode_proxies: BTreeSet<MethodId>,
    instance_strings: BTreeMap<FieldId, Box<[u16]>>,
    kinds: BTreeMap<FieldId, StaticKind>,
    kind_rests: BTreeMap<FieldId, TrustRule>,
    singletons: BTreeMap<FieldId, Singleton>,
    /// The statics of `singletons` by the object's class (an index of it).
    singletons_by_class: BTreeMap<TypeId, BTreeSet<FieldId>>,
    clinit_reads: BTreeMap<(MethodId, CodeUnit), ClinitRead>,
    /// The in-`<clinit>` reads shown to see two different values: never recorded again.
    clinit_conflicts: BTreeSet<(MethodId, CodeUnit)>,
    static_rests: BTreeMap<FieldId, TrustRule>,
    strict_during: BTreeMap<TypeId, StrictDuring>,
    /// Per-field strict pre-store `during` delta when `field_during` skipped callbacks.
    strict_field_during: BTreeMap<FieldId, StrictDuring>,
    trust: TrustCounts,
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
            && self.static_int_ranges.is_empty()
            && self.int_helper_ranges.is_empty()
            && self.hashcode_proxies.is_empty()
            && self.instance_strings.is_empty()
            && self.kinds.is_empty()
            && self.singletons.is_empty()
            && self.clinit_reads.is_empty()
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

    /// Records a per-field refined `during` set for static `field`: only the declaring
    /// class's `<clinit>` and methods in `during` may execute before `field` is stored during
    /// class initialisation.
    pub fn set_field_during(&mut self, field: FieldId, during: BTreeSet<MethodId>) {
        self.field_during.insert(field, during);
    }

    /// Records a sound constant-set interval & known-bits summary for static `int` field `field`.
    pub fn insert_static_int_range(&mut self, field: FieldId, range: StaticIntRange) {
        self.static_int_ranges.insert(field, range);
    }

    /// Returns the sound constant-set interval for static `int` field `field` at `site`, or
    /// `None` if `site` may run during `field`'s declaring class initialisation.
    #[must_use]
    pub fn static_int_range(&self, field: FieldId, site: MethodId) -> Option<StaticIntRange> {
        let r = *self.static_int_ranges.get(&field)?;
        if self.may_run_during_init(r.class, site) {
            return None;
        }
        Some(r)
    }

    /// All recorded static `int` constant-set ranges.
    #[must_use]
    pub fn static_int_ranges(&self) -> &BTreeMap<FieldId, StaticIntRange> {
        &self.static_int_ranges
    }

    /// Records a sound constant-set interval & known-bits summary for a pure 0-arg static `()I`
    /// helper method `method`.
    pub fn insert_int_helper_range(&mut self, method: MethodId, range: StaticIntRange) {
        self.int_helper_ranges.insert(method, range);
    }

    /// Returns the sound constant-set interval for pure 0-arg static `()I` helper `method` at
    /// `site`, or `None` if `site` may run during the underlying static's declaring class init.
    #[must_use]
    pub fn int_helper_range(&self, method: MethodId, site: MethodId) -> Option<StaticIntRange> {
        let r = *self.int_helper_ranges.get(&method)?;
        if self.may_run_during_init(r.class, site) {
            return None;
        }
        Some(r)
    }

    /// All recorded pure 0-arg static `()I` helper ranges.
    #[must_use]
    pub fn int_helper_ranges(&self) -> &BTreeMap<MethodId, StaticIntRange> {
        &self.int_helper_ranges
    }

    /// Records a pure 1-arg static proxy method `m(Object|String) -> int` whose body returns
    /// `arg.hashCode()`.
    pub fn insert_hashcode_proxy(&mut self, method: MethodId) {
        self.hashcode_proxies.insert(method);
    }

    /// Whether `method` is a recorded pure 1-arg `hashCode()` proxy.
    #[must_use]
    pub fn is_hashcode_proxy(&self, method: MethodId) -> bool {
        self.hashcode_proxies.contains(&method)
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
        if let Some(pre_during) = self.field_during.get(&field) {
            let cf = self.classes.get(&fact.class)?;
            return (cf.clinit != Some(site) && !pre_during.contains(&site)).then_some(&fact.value);
        }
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

    /// Every static the junk-static scan classified (§4.8), in `FieldId` order.
    pub fn static_kinds(&self) -> impl ExactSizeIterator<Item = (FieldId, StaticKind)> + '_ {
        self.kinds.iter().map(|(f, k)| (*f, *k))
    }

    /// Records that the classification of `field` (§4.8) rests on `rule` of `trust-statics`
    /// (the strict facts would not classify it).
    pub fn set_kind_rests(&mut self, field: FieldId, rule: TrustRule) {
        self.kind_rests.insert(field, rule);
    }

    /// Forgets every junk and parity classification (§4.8), keeping the rest of the facts:
    /// the facts a run without §4.8 would have, for comparisons.
    pub fn remove_static_kinds(&mut self) {
        self.kinds.clear();
        self.kind_rests.clear();
    }

    /// Forgets every frozen singleton (§10.6), keeping the rest of the facts: the facts a
    /// run without §10.6 would have, for comparisons.
    pub fn remove_singletons(&mut self) {
        self.singletons.clear();
        self.singletons_by_class.clear();
    }

    /// The `trust-statics` rule the classification of `field` rests on, `None` when the
    /// strict facts classify it too or it is not classified.
    #[must_use]
    pub fn kind_trust(&self, field: FieldId) -> Option<TrustRule> {
        self.kinds
            .contains_key(&field)
            .then(|| self.kind_rests.get(&field).copied())
            .flatten()
    }

    /// Records a frozen singleton (§10.6): static `field` of class `decl` holds an object of
    /// class `class` that `decl`'s `<clinit>` built, whose readable instance fields (resolved
    /// declarations) hold `fields`. The caller has checked §10.6's conditions: the static's
    /// only store is that one, it has no untrusted write, and each listed field has no
    /// untrusted write and, when it holds an array, no write or leak of its contents outside
    /// a construction-only method. A second record for `field` replaces the first.
    pub fn insert_singleton(
        &mut self,
        field: FieldId,
        decl: TypeId,
        class: TypeId,
        fields: Vec<(FieldId, WireValue)>,
    ) {
        let old = self.singletons.insert(
            field,
            Singleton {
                decl,
                class,
                fields: fields.into_iter().collect(),
            },
        );
        if let Some(old) = old {
            if let Some(set) = self.singletons_by_class.get_mut(&old.class) {
                set.remove(&field);
                if set.is_empty() {
                    self.singletons_by_class.remove(&old.class);
                }
            }
        }
        self.singletons_by_class
            .entry(class)
            .or_default()
            .insert(field);
    }

    /// The statics holding a frozen object of exact class `class` (§10.6), in `FieldId`
    /// order: the evaluator's way back from an object to its static.
    pub(crate) fn singletons_of(&self, class: TypeId) -> impl Iterator<Item = FieldId> + '_ {
        self.singletons_by_class
            .get(&class)
            .into_iter()
            .flat_map(|set| set.iter().copied())
    }

    /// The exact class of the frozen object static `field` holds (§10.6), when a read of
    /// `field` in method `site` sees it: the facts froze it and `site` cannot run while the
    /// declaring class is being initialised (§4.6 rule 2), when the static may still be
    /// `null`.
    #[must_use]
    pub fn singleton(&self, field: FieldId, site: MethodId) -> Option<TypeId> {
        let s = self.singletons.get(&field)?;
        (!self.may_run_during_init(s.decl, site)).then_some(s.class)
    }

    /// The exact class of the frozen object static `field` holds (§10.6), whatever the read
    /// site; [`singleton`](Self::singleton) is the query a read asks.
    #[must_use]
    pub fn singleton_class(&self, field: FieldId) -> Option<TypeId> {
        self.singletons.get(&field).map(|s| s.class)
    }

    /// The value of instance field `ifield` (its resolved declaration) in the frozen object
    /// static `field` holds (§10.6), when a read through the object sees it; `None` when the
    /// facts froze no object there, or the field is not one the object's class has, may be
    /// written after the construction, holds an array whose contents may be written or
    /// leaked, or holds a value the value form cannot carry. The value is the facts' own: an
    /// evaluation reads a copy of it.
    #[must_use]
    pub fn frozen_field(&self, field: FieldId, ifield: FieldId) -> Option<&WireValue> {
        self.singletons.get(&field)?.fields.get(&ifield)
    }

    /// The frozen singletons (§10.6): the static, the class that declares it and the object's
    /// class, in `FieldId` order.
    pub fn singletons(&self) -> impl ExactSizeIterator<Item = (FieldId, TypeId, TypeId)> + '_ {
        self.singletons.iter().map(|(f, s)| (*f, s.decl, s.class))
    }

    /// The readable instance fields of the frozen object static `field` holds, with their
    /// values, in `FieldId` order (empty when the facts froze none).
    pub fn frozen_fields(&self, field: FieldId) -> impl Iterator<Item = (FieldId, &WireValue)> {
        self.singletons
            .get(&field)
            .into_iter()
            .flat_map(|s| s.fields.iter().map(|(f, v)| (*f, v)))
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

    /// Records the value a read at instruction `at` of `<clinit>` method `method` sees
    /// (§4.6's in-`<clinit>` reads), and the `trust-statics` rule it rests on (`None` when
    /// the strict facts record it too). A different value at the same instruction removes the
    /// entry for good: the read is then not known, whatever is recorded there later.
    pub fn insert_clinit_read(
        &mut self,
        method: MethodId,
        at: CodeUnit,
        value: WireValue,
        rests: Option<TrustRule>,
    ) {
        if self.clinit_conflicts.contains(&(method, at)) {
            return;
        }
        match self.clinit_reads.entry((method, at)) {
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(ClinitRead { value, rests });
            }
            std::collections::btree_map::Entry::Occupied(e) => {
                if e.get().value != value {
                    e.remove();
                    self.clinit_conflicts.insert((method, at));
                }
            }
        }
    }

    /// Inside `D.<clinit>` (`method`), the value the read at instruction `at` sees (§4.6):
    /// an `sget` of one of D's own statics, or an `aget` of an array one of them holds, at an
    /// instruction of the straight-line prefix that the `<clinit>` simulation (§4.5)
    /// evaluated exactly, before any point from which a value it computed may be stale. The
    /// field has no untrusted write (§4.3, under §4.1's fifth assumption when
    /// `trust-statics` is on), its array passes §4.4, and no class has an unscanned method
    /// (§4.1). For an `sget` of an array static the value is the array as it is at the read,
    /// recorded only when no later prefix instruction can write that array (an `aput` or
    /// `fill-array-data` on it or on an unknown array, a call taking it or an unknown
    /// argument, a class-init helper's call); for an `aget` it is the element.
    /// Elements and strings are in the value form; an `aget` of a `byte[]` is a
    /// [`WireValue::Byte`].
    #[must_use]
    pub fn clinit_read(&self, method: MethodId, at: CodeUnit) -> Option<&WireValue> {
        self.clinit_reads.get(&(method, at)).map(|r| &r.value)
    }

    /// The `trust-statics` rule the in-`<clinit>` read at `at` of `method` rests on, `None`
    /// when the strict facts record it too or there is no such read.
    #[must_use]
    pub fn clinit_read_trust(&self, method: MethodId, at: CodeUnit) -> Option<TrustRule> {
        self.clinit_reads.get(&(method, at)).and_then(|r| r.rests)
    }

    /// The recorded in-`<clinit>` reads, in (method, code unit) order.
    pub fn clinit_reads(
        &self,
    ) -> impl ExactSizeIterator<Item = ((MethodId, CodeUnit), &WireValue)> {
        self.clinit_reads.iter().map(|(k, r)| (*k, &r.value))
    }

    /// Records that the value of static `field` was recorded only because of `rule` of
    /// `trust-statics` (the first in the order (a), (b), (c) the strict facts would have
    /// applied).
    pub fn set_static_rests(&mut self, field: FieldId, rule: TrustRule) {
        self.static_rests.insert(field, rule);
    }

    /// Records that the strict facts' `during(ty)` (rule (c) of `trust-statics` not applied)
    /// holds `extra` besides the recorded `during(ty)`, or every method when `extra` is
    /// `None`.
    pub fn set_strict_during(&mut self, ty: TypeId, extra: Option<BTreeSet<MethodId>>) {
        let v = extra.map_or(StrictDuring::Everything, StrictDuring::Extra);
        if v != StrictDuring::Extra(BTreeSet::new()) {
            self.strict_during.insert(ty, v);
        }
    }

    /// Records that the strict pre-store `during` set for static `field` (rule (c) of
    /// `trust-statics` not applied) holds `extra` besides the recorded `field_during(field)`,
    /// or every method when `extra` is `None`.
    pub fn set_strict_field_during(&mut self, field: FieldId, extra: Option<BTreeSet<MethodId>>) {
        let v = extra.map_or(StrictDuring::Everything, StrictDuring::Extra);
        if v != StrictDuring::Extra(BTreeSet::new()) {
            self.strict_field_during.insert(field, v);
        }
    }

    /// Records the counts of §12.3 for `trust-statics`.
    pub fn set_trust_counts(&mut self, counts: TrustCounts) {
        self.trust = counts;
    }

    /// The `trust-statics` rule that a read of static `field` in method `site`, which
    /// [`static_value`](Self::static_value) admits, rests on: the rule the field's value
    /// rests on, or (c) when only the strict `during(D)` (or per-field strict pre-store
    /// `during`) holds `site`. `None` when the strict facts admit the read too, or when
    /// [`static_value`](Self::static_value) does not.
    #[must_use]
    pub fn read_trust(&self, field: FieldId, site: MethodId) -> Option<TrustRule> {
        self.static_value(field, site)?;
        if let Some(r) = self.static_rests.get(&field) {
            return Some(*r);
        }
        if self.field_during.contains_key(&field) {
            return match self.strict_field_during.get(&field)? {
                StrictDuring::Everything => Some(TrustRule::Callbacks),
                StrictDuring::Extra(m) => m.contains(&site).then_some(TrustRule::Callbacks),
            };
        }
        let class = self.statics.get(&field)?.class;
        match self.strict_during.get(&class)? {
            StrictDuring::Everything => Some(TrustRule::Callbacks),
            StrictDuring::Extra(m) => m.contains(&site).then_some(TrustRule::Callbacks),
        }
    }

    /// The `trust-statics` rule the recorded value of `field` rests on, `None` when the
    /// strict facts record it too (whatever the read site).
    #[must_use]
    pub fn static_trust(&self, field: FieldId) -> Option<TrustRule> {
        self.static_rests.get(&field).copied()
    }

    /// The values the facts recorded only because of `trust-statics`, per rule (§12.3).
    #[must_use]
    pub fn trust_counts(&self) -> TrustCounts {
        self.trust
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

    #[test]
    fn an_in_clinit_read_seen_with_two_values_stays_unknown() {
        let mut f = EvalFacts::new();
        let (m, at) = (MethodId(4), CodeUnit(6));
        f.insert_clinit_read(m, at, WireValue::Int(1), None);
        f.insert_clinit_read(m, at, WireValue::Int(1), Some(TrustRule::Writes));
        assert_eq!(f.clinit_read(m, at), Some(&WireValue::Int(1)));
        assert_eq!(f.clinit_read_trust(m, at), None, "the first record stands");
        f.insert_clinit_read(m, at, WireValue::Int(2), None);
        assert_eq!(f.clinit_read(m, at), None);
        // A third record at the conflicted read, of either value, is ignored.
        f.insert_clinit_read(m, at, WireValue::Int(1), None);
        assert_eq!(f.clinit_read(m, at), None);
        f.insert_clinit_read(m, at, WireValue::Int(2), None);
        assert_eq!(f.clinit_read(m, at), None);
        assert_eq!(f.clinit_reads().count(), 0);
        assert!(f.is_empty());
        // Another read of the method is unaffected.
        f.insert_clinit_read(m, CodeUnit(8), WireValue::Int(3), None);
        assert_eq!(f.clinit_read(m, CodeUnit(8)), Some(&WireValue::Int(3)));
    }

    #[test]
    fn the_singletons_index_by_class_follows_every_record() {
        let mut facts = EvalFacts::new();
        let (decl, ca, cb) = (TypeId(1), TypeId(2), TypeId(3));
        facts.insert_singleton(FieldId(7), decl, ca, vec![]);
        facts.insert_singleton(FieldId(5), decl, ca, vec![]);
        facts.insert_singleton(FieldId(6), decl, cb, vec![]);
        let of = |x: &EvalFacts, class| x.singletons_of(class).collect::<Vec<_>>();
        assert_eq!(of(&facts, ca), [FieldId(5), FieldId(7)]);
        assert_eq!(of(&facts, cb), [FieldId(6)]);
        // A second record moves the static to its new class.
        facts.insert_singleton(FieldId(7), decl, cb, vec![]);
        assert_eq!(of(&facts, ca), [FieldId(5)]);
        assert_eq!(of(&facts, cb), [FieldId(6), FieldId(7)]);
        facts.insert_singleton(FieldId(5), decl, cb, vec![]);
        assert!(of(&facts, ca).is_empty());
        // Equal facts, however they were built, compare equal.
        let mut other = EvalFacts::new();
        for x in [5, 6, 7] {
            other.insert_singleton(FieldId(x), decl, cb, vec![]);
        }
        assert_eq!(facts, other);
        facts.remove_singletons();
        assert!(of(&facts, cb).is_empty());
        assert!(facts.is_empty());
    }

    #[test]
    fn field_during_fails_closed_without_class_facts_and_tracks_strict_callbacks() {
        let mut f = EvalFacts::new();
        let (cls, field, clinit, pre_m, cb_m, clean_m) = (
            TypeId(10),
            FieldId(20),
            MethodId(1),
            MethodId(2),
            MethodId(3),
            MethodId(4),
        );
        f.insert_static(field, cls, WireValue::Int(42));
        f.set_field_during(field, [pre_m].into());
        // Missing ClassFacts must fail closed even when field_during is present.
        assert_eq!(f.static_value(field, clean_m), None);
        assert_eq!(f.read_trust(field, clean_m), None);

        // Once ClassFacts is present (even if class-level during_everything / strict_during
        // is set from post-store callbacks), field_during governs static_value & read_trust.
        f.set_class(
            cls,
            ClassFacts {
                init_pure: false,
                during: BTreeSet::new(),
                during_everything: true,
                clinit: Some(clinit),
            },
        );
        f.set_strict_during(cls, None);
        assert_eq!(f.static_value(field, clinit), None);
        assert_eq!(f.static_value(field, pre_m), None);
        assert_eq!(f.static_value(field, clean_m), Some(&WireValue::Int(42)));
        assert_eq!(
            f.read_trust(field, clean_m),
            None,
            "class-level strict_during must not taint field_during when no pre-store callback was skipped"
        );

        // When pre-store skipped callbacks reaching `cb_m`, only `cb_m` rests on Callbacks.
        f.set_strict_field_during(field, Some([cb_m].into()));
        assert_eq!(f.read_trust(field, clean_m), None);
        assert_eq!(f.read_trust(field, cb_m), Some(TrustRule::Callbacks));

        // When strict pre-store is Everything, all admitted sites rest on Callbacks.
        f.set_strict_field_during(field, None);
        assert_eq!(f.read_trust(field, clean_m), Some(TrustRule::Callbacks));
        assert_eq!(f.read_trust(field, pre_m), None);
    }
}
