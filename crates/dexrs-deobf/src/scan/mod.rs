//! The whole-program facts' scan and merge (`docs/DEOBF.md` §4.1 to §4.7, §10.4, §10.5,
//! §10.7): [`scan_class`] scans one class, [`merge_scans`] merges every class's scan, in
//! `ClassId` order, into the [`EvalFacts`] the evaluator reads.
//!
//! The scan of a class lifts each of its methods with code (`StageCx::lift`) and records, per
//! method, what the merge needs of it: its init-graph edges (§4.2: calls by
//! `possible_targets`, the classes its instructions may initialise, and the edges unresolved
//! reflection and framework callbacks add), its field writes outside their trusted writers
//! (§4.3), the static arrays whose values it uses in a way §4.4 does not allow, its static
//! reads, its `const-class` and `const-string` operands and its reflective lookups. It
//! simulates the class's `<clinit>` over its straight-line prefix with its class-init helpers
//! in place (§4.5, §10.4), and checks its constructors for §4.7. The scan reads the lifted IR
//! of every method rather than the reverse-reference index, so a class definition the index
//! left out is still scanned in full.
//!
//! The merge decides, in `ClassId` order: the untrusted writes (§4.3), the init graph and
//! `during(D)` (§4.2), the static values (§4.4 to §4.6, §10.5, §10.7), the in-`<clinit>`
//! reads (§4.6), init-purity (§4.2) and the instance `String` fields (§4.7), with the
//! disqualifications of §4.1. The facts never call the JVM helper.
//!
//! Reflective writes and lookups (§4.3, §4.4) are resolved through §8.1 ([`crate::reflect`])
//! where the class and the name are constants, narrowed by the class and the name where only
//! they are, traced to the static that holds the handle (a `Field`, `Unsafe` offset,
//! `Atomic*FieldUpdater` or `VarHandle` stored only by its class's `<clinit>` prefix, a
//! *holder*), and otherwise limited by what the operation can write: an unresolved `Unsafe`
//! write reaches the instance fields of its value kind of the classes its object operand may
//! be an instance of, and static fields only when the program names `staticFieldOffset` or
//! `staticFieldBase`; an updater only `volatile` instance fields of its kind; a `VarHandle`
//! write only fields that are not `final` (§3.6 P18, from its API level on). With the option
//! `trust-statics` (§4.1's fifth assumption, on by default) three strict rules are set aside:
//! (a) a write that does not resolve to one field reaches no static field; (b) a lookup that
//! does not resolve to one field makes no static array mutable; (c) `during(D)` and §4.6
//! rule 3 do not follow framework-callback edges (init-purity does). The facts record which
//! rule each value and in-`<clinit>` read rests on, by deciding each class again under the
//! strict rules one at a time ([`EvalFacts::trust_counts`]).
//!
//! Fuel (§1.5): the scan charges one unit per instruction it scans or simulates, the lift
//! cost of every method it lifts and one unit per array element and string code unit it
//! keeps of the simulated values; the merge one unit per entry of a scan it reads, per
//! element and code unit of every value it records, and per step of each fixpoint, graph
//! search and hierarchy walk, and what its init-purity runs evaluate. A scan that runs out
//! leaves its class with every method unscanned; a merge that runs out records no value, no
//! init-purity and no instance string, only the unscanned methods and
//! [`EvalFacts::exhausted`], which is sound.
//!
//! Bounds the contract leaves open: one `<clinit>` simulation and one class's init-purity
//! decision (all its runs together) use at most [`SIM_FUEL`] and [`PURITY_FUEL`] of the
//! budget they are charged to (past it the simulation records what it proved and the class
//! is not init-pure); the init-purity decisions together use at most half of the merge fuel
//! left when they start, past which the classes not yet decided are not init-pure, so that
//! hostile initialisers cannot exhaust the merge; one class's scan keeps at most
//! [`SIM_KEEP`] array elements and string code units of simulated values, a value held by
//! several fields counting once per field, past which the values are unknown; `during(D)`
//! is computed for the classes with a recorded static (the only query that reads it, §4.6
//! rule 2) and holds at most [`DURING_LIMIT`] methods, past which, and for every other class,
//! the class's initialisation counts as possibly running every method. A hierarchy walk that
//! passes its bound answers conservatively (every method, no instance string).
//!
//! Two rules are stricter than `docs/DEOBF.md` states them, for soundness. A method that
//! cannot be scanned may write any field by reflection, so one unscanned method disqualifies
//! every field of the program (§4.1 lists only the fields Java access lets it reach). And the
//! simulation of `<clinit>` keeps a value only when it cannot be stale: values that may
//! depend on memory read after the first instruction the simulation could not evaluate
//! exactly and that may write memory are unknown, and once the simulation has read one of
//! the class's statics that has an untrusted write (a write the simulation did not see, such
//! as one by a superclass's `<clinit>`), every value that settles at or after that read is
//! dropped.

mod ctor;
mod escape;
mod graph;
mod ir;
mod junk;
mod merge;
mod method;
mod purity;
mod refl;
mod sim;
mod singleton;
mod worlds;

/// The modelled reference types no program class can extend (§4.2), which the stage's
/// dead-handler rule reads too.
pub(crate) use method::MODELLED_FINAL;
/// Modified UTF-8 to UTF-16 code-unit decoder, shared with `cfg::opaque` for constant string
/// `hashCode()` folding.
pub(crate) use sim::mutf8_units;

use std::sync::Arc;

use dexrs_ir::{Fuel, InstId};
use dexrs_model::{ClassId, CodeUnit, FieldId, InvokeKind, MethodId, Program, StringId, TypeId};
use dexrs_plugin::{ClassScan, StageCx, WireValue};

use crate::facts::EvalFacts;
// The report types of the facts (§12.3), re-exported from the crate root with this module.
pub use crate::facts::{
    ClinitOrderRefusal, DuringEnlargement, EnlargeCause, TrustCounts, TrustRule, UnresolvedWrite,
    UnscannedReason, WriteKind,
};

pub(crate) use ir::Denote;

/// The most fuel one `<clinit>` simulation (§4.5) of a class's scan may use, so that a
/// hostile initialiser cannot spend the class's whole scan budget; past it the simulation
/// stops where it is and records what it proved.
pub(crate) const SIM_FUEL: u64 = 20_000_000;

/// The most fuel one class's init-purity decision (§4.2) may use, its reruns together; past
/// it the class is not init-pure (sound), and the merge is charged what the runs used.
pub(crate) const PURITY_FUEL: u64 = 20_000_000;

/// The most array elements and string code units one class's scan keeps of its simulated
/// values (§4.5), a value held by several fields counting once per field; past it a value
/// is unknown (sound). It bounds the memory the scans hold until the merge, and the copies
/// the merge records.
pub(crate) const SIM_KEEP: usize = crate::value::HEAP_LIMIT;

/// The most methods a computed `during(D)` holds; past it the class's initialisation counts
/// as possibly running every method (`ClassFacts::during_everything`), which is sound and
/// bounds the memory of the facts.
pub(crate) const DURING_LIMIT: usize = 4096;

/// An init-graph edge that is not a call (§4.2), at an instruction.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Edge {
    /// A call to a framework member that receives a reference the evaluator does not model:
    /// to every program method that overrides a framework method and to the constructors and
    /// `<clinit>` of every program class.
    Callback,
    /// A call to a framework member that receives references of these modelled types, which
    /// is a [`Callback`](Self::Callback) when a program class extends or implements one of
    /// them.
    MaybeCallback(Box<[TypeId]>),
    /// An unresolved reflective or method-handle invocation: to every method of every class
    /// the `Class` value may denote, and to their `<clinit>`s.
    Reflect(Denote),
    /// A `Class.forName` with initialisation whose name is not a constant: to every
    /// `<clinit>`.
    AllClinits,
    /// An unresolved reflective field access (`Field.get*`, `Field.set*`) or
    /// `Unsafe.allocateInstance`, which initialises the class it reaches: to the `<clinit>`s
    /// of the initialisation of every class the `Class` value may denote.
    Init(Denote),
}

pub(crate) use refl::{Lookup, Write};

/// What the scan recorded of one method with code.
#[derive(Clone, Debug)]
pub(crate) struct MethodScan {
    /// The method.
    pub id: MethodId,
    /// Whether it is a constructor (`<init>`).
    pub is_ctor: bool,
    /// Whether it is a `<clinit>`.
    pub is_clinit: bool,
    /// Whether it overrides a framework method (a framework callback may reach it, §4.2).
    pub overrides_framework: bool,
    /// The methods its invokes name, with their kinds, sorted and without duplicates
    /// (`possible_targets` gives the edges; the merge asks it once per pair).
    pub calls: Vec<(MethodId, InvokeKind)>,
    /// Methods it reaches without `possible_targets` (method handles, `invoke-custom`
    /// implementations and bootstraps), sorted and without duplicates.
    pub direct: Vec<MethodId>,
    /// The program definitions its `invoke-static` instructions resolve to (the callers of a
    /// class-init helper, §10.4).
    pub static_calls: Vec<MethodId>,
    /// Primary static 1-arg methods called by this method where EVERY call site in this method
    /// passes a provably `Ljava/lang/String;` argument (sorted and deduplicated).
    pub string_only_static_calls: Vec<MethodId>,
    /// The classes whose initialisation its instructions may start, sorted.
    pub inits: Vec<TypeId>,
    /// Its init-graph edges other than calls, with their instructions.
    pub edges: Vec<(CodeUnit, Edge)>,
    /// The resolved fields it writes outside their trusted writers (§4.3), with the writes.
    pub untrusted: Vec<(FieldId, CodeUnit)>,
    /// The static fields it stores as a class-init helper of their class, trusted only when
    /// the helper is one (§10.4).
    pub helper_writes: Vec<FieldId>,
    /// The static array fields a value read from which it writes as a class-init helper:
    /// mutable unless the helper is one (§4.4, §10.4).
    pub helper_array_bad: Vec<FieldId>,
    /// Its reflective, method-handle, `Unsafe`, field-updater and `VarHandle` writes (§4.3),
    /// with what each may write.
    pub poison: Vec<(CodeUnit, Write)>,
    /// Its reflective field lookups (`getField` and the others, §4.4), with what each may
    /// denote.
    pub lookups: Vec<Lookup>,
    /// The stores of its class's own statics in the straight-line prefix of its `<clinit>`
    /// (exact or not), with the handle each stores when the static's type can hold one (a
    /// `Field`, `VarHandle`, updater or `long` holder, §4.3).
    pub holder_stores: Vec<(FieldId, CodeUnit, refl::Stored)>,
    /// Whether it names `Unsafe.staticFieldOffset` or `staticFieldBase`: an invoke of either
    /// on any `Unsafe` class, a method handle to one, or a `const-string` equal to either
    /// name (§4.3).
    pub static_offsets: bool,
    /// The static fields a value read from which reaches a use §4.4 does not allow.
    pub array_bad: Vec<FieldId>,
    /// Static primitive array fields whose read in this 0-arg static getter method is treated
    /// as `array_bad` under plain `string-decrypt`, paired with this getter's `MethodId` for
    /// interprocedural caller verification under `cfg-deobf`.
    pub getter_array_bad: Vec<(FieldId, MethodId)>,
    /// Zero-based parameter indices of primitive array parameters (`[B`, `[C`, `[S`, `[I`, `[J`)
    /// on this static method whose intra-method uses are strictly read-only.
    pub readonly_array_params: Vec<u16>,
    /// The resolved static fields it reads, sorted.
    pub reads: Vec<FieldId>,
    /// The resolved fields method handles name in it (§4.3).
    pub handle_fields: Vec<FieldId>,
    /// The classes its `const-class` instructions name.
    pub const_classes: Vec<TypeId>,
    /// The strings its `const-string` instructions load.
    pub const_strings: Vec<StringId>,
    /// Whether a `Class.forName`, `ClassLoader.loadClass` or reflective lookup in it takes a
    /// name that is not a constant string (§4.7).
    pub computed_names: bool,
    /// Whether it constructs a class loader or calls `DexFile.loadDex` (§4.1).
    pub loader: bool,
    /// What the junk-static dataflow recorded of it (§4.8).
    pub junk: junk::JunkScan,
    /// Its instance calls and the instance array fields whose contents it may write or leak
    /// (§10.6).
    pub escape: escape::EscapeScan,
    /// Non-trusted constant `i32` writes to resolved static `int` fields (`Op::StaticPut`
    /// whose stored operand is `Op::Const { value: ConstValue::I32(k) }`): `(field, value, inst)`.
    pub static_int_const_writes: Vec<(FieldId, i32, InstId)>,
    /// Resolved static `int` fields that received a non-trusted non-constant `Op::StaticPut`
    /// in this method.
    pub static_int_nonconst_writes: Vec<FieldId>,
    /// Whether this method is a pure single-block 1-arg static `hashCode()` proxy
    /// (`m(Object|String) -> int` returning `arg.hashCode()`).
    pub is_hashcode_proxy: bool,
}

/// The `<clinit>` simulation of a class (§4.5, §10.4).
#[derive(Clone, Debug, Default)]
pub(crate) struct SimScan {
    /// The values of the statics stored in the trusted prefix (the last store of each), in
    /// field order. Fields holding one value share it.
    pub values: Vec<SimValue>,
    /// For a field holding an array: the identity of the array, shared by the fields that
    /// hold the same one (§4.4, §4.5).
    pub arrays: Vec<(FieldId, u32)>,
    /// The fields whose array the simulation tainted (§4.5), or whose contents may be
    /// stale.
    pub tainted: Vec<FieldId>,
    /// The class-init helpers the simulation entered (§10.4).
    pub helpers: Vec<MethodId>,
    /// The helpers `<clinit>` or an entered helper also calls outside the instructions the
    /// simulation evaluated exactly: their stores are not trusted (a later run may store
    /// other values).
    pub helpers_rerun: Vec<MethodId>,
    /// The class's statics the simulation may have read, sorted, each with the prefix
    /// position (an index into the instructions the run executed) of its first read: when
    /// one has an untrusted write, the simulation may have read a value it did not see
    /// stored there, and every value that settles at or after that position is dropped.
    pub reads: Vec<(FieldId, usize)>,
    /// The first prefix position at which the simulation evaluated code that may read any
    /// of the class's statics.
    pub reads_all: Option<usize>,
    /// The calls and class initialisations of the prefix before each `String` store (§4.6
    /// rule 3).
    pub trace: PrefixTrace,
    /// The reads of the class's own statics in `<clinit>`'s prefix the simulation evaluated
    /// exactly, with their values (§4.6's in-`<clinit>` reads), for the merge to keep
    /// those whose fields it trusts.
    pub clinit_reads: Vec<ClinitCandidate>,
    /// The singleton candidates of the prefix (§10.6), in field order.
    pub singletons: Vec<singleton::SingletonCandidate>,
    /// The first store of each own static in the prefix (§4.8): the static, the prefix
    /// position, and the parity of the integral constant an exact direct store writes
    /// (`None` for another value or a class-init helper's store). In field order.
    pub first_stores: Vec<(FieldId, usize, Option<bool>)>,
}

/// A read of one of the class's own statics in `<clinit>`'s prefix that the simulation
/// evaluated exactly (§4.6), and what its value rests on.
#[derive(Clone, Debug)]
pub(crate) struct ClinitCandidate {
    /// The read's code unit in `<clinit>`.
    pub at: CodeUnit,
    /// Its position in the prefix (an index into the instructions the run executed).
    pub pos: usize,
    /// The value the simulation held there.
    pub value: Arc<WireValue>,
    /// The own statics the value depends on: the static read, the statics whose arrays the
    /// reads of its index chain went through, and the statics it was computed from. Each must
    /// have no untrusted write and, when it holds an array, an array that passes §4.4.
    pub deps: Vec<FieldId>,
}

/// The value a `<clinit>` simulation recorded for a static (§4.5).
#[derive(Clone, Debug)]
pub(crate) struct SimValue {
    /// The static.
    pub field: FieldId,
    /// Its value in the value form; `None` when the value is unknown, stale, not
    /// representable or not one the facts record.
    pub value: Option<Arc<WireValue>>,
    /// The prefix position from which the value no longer changes: its last store, and for
    /// an array also the last instruction that may write an array.
    pub settled: usize,
}

/// The calls and class initialisations of a `<clinit>` prefix in prefix order, with the
/// point at which each `String` static is stored (§4.6 rule 3): the store of a field sees
/// what the trace holds before its cut. The cuts are nested prefixes of one trace, so the
/// merge checks them all with one search of the init graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PrefixTrace {
    /// The methods the prefix calls, with their kinds.
    pub calls: Vec<(MethodId, InvokeKind)>,
    /// The classes the prefix initialises (other than the class and its superclasses).
    pub inits: Vec<TypeId>,
    /// The other init-graph edges of its instructions.
    pub edges: Vec<Edge>,
    /// The first instruction with an edge, as its index in the prefix and its code unit.
    pub first: Option<(usize, CodeUnit)>,
    /// Per `String` field with a recorded value, sorted by its cut: the trace before its
    /// last store.
    pub cuts: Vec<(FieldId, Cut)>,
}

/// A point of a [`PrefixTrace`]: the lengths of its lists after the instruction at `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Cut {
    /// The index in the prefix of the store.
    pub at: usize,
    /// The calls before the cut.
    pub calls: usize,
    /// The initialisations before the cut.
    pub inits: usize,
    /// The edges before the cut.
    pub edges: usize,
}

/// What one constructor establishes for a final instance `String` field of its class
/// (§4.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Establish {
    /// It stores this constant into its own `this.f` within its prefix, before anything can
    /// read `f` or receive `this`; `after_super` is the superclass constructor it calls
    /// before the store, which must not let `this` escape.
    Stores {
        /// The constant, as UTF-16 code units.
        text: Box<[u16]>,
        /// The superclass constructor called before the store.
        after_super: Option<SuperCall>,
    },
    /// It delegates through `this(..)` to this constructor of its class first.
    Delegates(MethodId),
    /// It establishes nothing the rule accepts.
    Fails,
}

/// A superclass constructor call (§4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuperCall {
    /// `java.lang.Object.<init>`.
    Object,
    /// A program constructor.
    Program(MethodId),
    /// Any other constructor: `this` may escape through it.
    Other,
}

/// What the scan recorded of one constructor (§4.7).
#[derive(Clone, Debug)]
pub(crate) struct CtorScan {
    /// The constructor.
    pub id: MethodId,
    /// Whether it uses `this` only as the object of reads and stores of its own class's
    /// fields and as the receiver of the next constructor's call, and has no init-graph
    /// edge into program code other than, possibly, the calls of [`calls`](Self::calls).
    pub benign: bool,
    /// The calls it makes besides the next constructor's (when [`benign`](Self::benign)):
    /// it is benign only when none can reach a primary-program method, which the merge
    /// decides once per call from the init graph's cached targets.
    pub calls: Vec<(MethodId, InvokeKind)>,
    /// The constructor it calls on `this` (its superclass's or, through `this(..)`, its own
    /// class's).
    pub next: Option<SuperCall>,
    /// Per final instance `String` field of its class: what it establishes.
    pub establishes: Vec<(FieldId, Establish)>,
}

/// Maximum number of instructions recorded for a pure 0-arg static `()I` helper method.
pub(crate) const MAX_INT_HELPER_INSTS: usize = 12;

/// Compact instruction inside a pure single-block 0-arg static `()I` helper method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IntHelperInst {
    /// Load a 32-bit integer constant.
    Const(i32),
    /// Read a resolved static integral field.
    StaticGet(FieldId),
    /// Apply a 32-bit unary operation to slot `src`.
    Unary { op: dexrs_ir::UnOp, src: u8 },
    /// Apply a 32-bit binary operation to slots `lhs` and `rhs`.
    Binary {
        op: dexrs_ir::BinOp,
        lhs: u8,
        rhs: u8,
    },
}

/// Summary of a pure single-block 0-arg static `()I` helper method (e.g. `return K ^ C.flag`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IntHelperSummary {
    /// The helper method id.
    pub method: MethodId,
    /// Declaring class whose `<clinit>` / `during(D)` guards call sites (the read static
    /// field's declaring class when a static field is read, else the helper's own class).
    pub class: TypeId,
    /// Linear sequence of at most [`MAX_INT_HELPER_INSTS`] pure 32-bit integer instructions;
    /// instruction `k` writes slot `k as u8`.
    pub insts: Vec<IntHelperInst>,
    /// Slot index returned by `Terminator::Return(Some(v))`.
    pub ret: u8,
}

/// What the scan of one class found: the value behind its [`ClassScan`].
#[derive(Clone, Debug)]
pub(crate) struct ClassData {
    /// The class.
    pub class: ClassId,
    /// Its type.
    pub ty: TypeId,
    /// Whether its definition is in a primary entry (only those get facts).
    pub primary: bool,
    /// The methods that could not be scanned (§4.1).
    pub unscanned: Vec<(MethodId, UnscannedReason)>,
    /// The scanned methods, in class order.
    pub methods: Vec<MethodScan>,
    /// Its `<clinit>`, if it has one with code.
    pub clinit: Option<MethodId>,
    /// The `<clinit>` simulation, when it ran.
    pub sim: Option<SimScan>,
    /// Its constructors (§4.7).
    pub ctors: Vec<CtorScan>,
    /// Pure single-block 0-arg static `()I` helper summaries declared on this class.
    pub int_helpers: Vec<IntHelperSummary>,
    /// Pure single-block 1-arg static `hashCode()` proxies declared on this class.
    pub(crate) hashcode_proxies: Vec<MethodId>,
}

impl MethodScan {
    /// Nothing recorded yet of method `id`.
    pub(crate) fn new(id: MethodId) -> Self {
        Self {
            id,
            is_ctor: false,
            is_clinit: false,
            overrides_framework: false,
            calls: Vec::new(),
            direct: Vec::new(),
            static_calls: Vec::new(),
            string_only_static_calls: Vec::new(),
            inits: Vec::new(),
            edges: Vec::new(),
            untrusted: Vec::new(),
            helper_writes: Vec::new(),
            helper_array_bad: Vec::new(),
            poison: Vec::new(),
            lookups: Vec::new(),
            holder_stores: Vec::new(),
            static_offsets: false,
            array_bad: Vec::new(),
            getter_array_bad: Vec::new(),
            readonly_array_params: Vec::new(),
            reads: Vec::new(),
            handle_fields: Vec::new(),
            const_classes: Vec::new(),
            const_strings: Vec::new(),
            computed_names: false,
            loader: false,
            junk: junk::JunkScan::default(),
            escape: escape::EscapeScan::default(),
            static_int_const_writes: Vec::new(),
            static_int_nonconst_writes: Vec::new(),
            is_hashcode_proxy: false,
        }
    }
}

impl ClassData {
    /// Nothing recorded yet of class `class` of type `ty`.
    pub(crate) fn new(class: ClassId, ty: TypeId) -> Self {
        Self {
            class,
            ty,
            primary: false,
            unscanned: Vec::new(),
            methods: Vec::new(),
            clinit: None,
            sim: None,
            ctors: Vec::new(),
            int_helpers: Vec::new(),
            hashcode_proxies: Vec::new(),
        }
    }
}

thread_local! {
    /// Scoped per-thread flag recording whether `cfg-deobf` is enabled for the active
    /// [`scan_class`] call, so `MethodScanner` gates CFG-only array getter / read-only param
    /// scans with zero extra fuel under plain `string-decrypt`.
    static CFG_SCAN_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `cfg-deobf` is enabled for the active [`scan_class`] call on this thread.
pub(crate) fn cfg_scan_enabled() -> bool {
    CFG_SCAN_ENABLED.with(std::cell::Cell::get)
}

struct CfgScanGuard(bool);

impl Drop for CfgScanGuard {
    fn drop(&mut self) {
        CFG_SCAN_ENABLED.with(|c| c.set(self.0));
    }
}

/// Scans class `class` for the facts (one unit of fuel per instruction scanned, §1.5).
///
/// The value is the stage's own, behind [`ClassScan`]; [`merge_scans`] reads it. A scan
/// that runs out of fuel records every method of the class as unscanned.
#[must_use]
pub fn scan_class(
    program: &Program<'_>,
    class: ClassId,
    cx: &StageCx<'_>,
    fuel: &mut Fuel,
) -> ClassScan {
    let prev = CFG_SCAN_ENABLED.with(|c| c.replace(cx.opts.is_enabled(crate::CFG_ID)));
    let _guard = CfgScanGuard(prev);
    let mut data = sim::scan(program, class, cx, fuel);
    if data.primary {
        data.hashcode_proxies = data
            .methods
            .iter()
            .filter(|ms| ms.is_hashcode_proxy)
            .map(|ms| ms.id)
            .collect();
    }
    ClassScan(Box::new(data))
}

/// Merges the scans of every class, in `ClassId` order, into the facts (§1.3, §1.5). A merge
/// that runs out of fuel leaves the facts it could prove sound; empty is always sound.
///
/// A scan that is not one [`scan_class`] made is ignored, and its class counts as having
/// every method unscanned.
#[must_use]
pub fn merge_scans(
    program: &Program<'_>,
    scans: Vec<ClassScan>,
    cx: &StageCx<'_>,
    fuel: &mut Fuel,
) -> EvalFacts {
    merge::merge(program, scans, cx, fuel)
}
