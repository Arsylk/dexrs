//! The evaluator (`docs/DEOBF.md` §5): it interprets IR bodies over constant inputs, for one
//! method's `clean` and for the facts' `<clinit>` simulation, init-purity runs and singleton
//! construction.
//!
//! An [`Evaluator`] lives for one `clean` call (or one facts run). It holds the heap of the
//! current evaluation, the memo of root calls (§1.5) and the bodies it lifted. Its entry
//! points:
//!
//! - [`Evaluator::call`] evaluates one call of a program method or a JDK member over
//!   arguments in the value form (constants, opaque `unknown`s, local arrays §5.5 knows) and
//!   returns a [`CallOutcome`]: the result in the value form or the refusal, the [`Effects`]
//!   of the evaluated path (§7.1 (b)), and the fuel it charged. It is memoised for the life
//!   of the evaluator; a hit charges what the miss charged.
//! - [`Evaluator::begin`], [`Evaluator::step`] and [`Evaluator::invoke`] run single
//!   instructions of the caller's IR over a [`Frame`] of evaluator values (one evaluation),
//!   for clean's folds of non-call instructions and for builder replay (§5.4).
//! - [`Evaluator::run_prefix`] (module `prefix`) runs a straight-line prefix (§4.5) over a
//!   frame, leniently: what it cannot evaluate becomes unknown instead of refusing.
//! - [`Evaluator::call_out_param`] evaluates an out-param writer on a fresh array and reads
//!   back what it stored (§10.1); [`Evaluator::appended_key`] reads a blob as §11.2's
//!   appended-key decryptor would, through the JVM helper.
//!
//! Fuel: one unit per IR instruction and terminator executed, per JDK call §3.3's charge,
//! one plus the element count per array allocation, the recorded lift cost of every callee
//! body (on every use, so that the body cache changes no fuel count), one unit per class a
//! hierarchy walk visits (virtual dispatch on a scratch object, the initialisation and
//! superclass checks of `new-instance`; cached walks charge again on every use), and for a
//! root call one unit per array element and string code unit of its arguments and of its
//! returned value.

mod annotations;
mod appended;
pub mod arith;
mod dispatch;
mod fast_arith;
mod frozen;
mod generics;
mod helper;
mod interp;
mod outparam;
mod proxy;
mod reflective;
#[cfg(test)]
mod reflective_jvm;

pub(crate) use dispatch::MethodNames;
pub(crate) use generics::GenericType;
pub use helper::{HELPER_CONSTRUCTED, P15_CONFIRMED};
pub(crate) use helper::{MATH_TRANSCENDENTALS, locale_recipe};
pub(crate) use interp::default_of as default_value_of;
pub use outparam::OutParamOutcome;
pub(crate) use proxy::ProxyClass;
pub(crate) use reflective::binary_name;

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use dexrs_ir::{BlockId, Catch, Fuel, InstId, MethodIr, ValueId};
use dexrs_model::{FieldId, InvokeKind, MethodId, Program, TypeId};
use dexrs_plugin::WireValue;

use crate::facts::EvalFacts;
use crate::options::DeobfOptions;
use crate::policy::{JniBridgeHost, MemberKey, SandboxHookHost, SandboxPolicy, VmPolicy};
use crate::refusal::{EvalResult, Reason, Refusal, refuse};
use crate::sandbox::{MissingEnv, MissingEnvKind};
use crate::stack::StackFrame;
use crate::value::{EvalValue, Exported, Heap, Obj, ObjId, OpaqueId, Origin};

/// The most nested calls an evaluation makes (`MAX_DEPTH`, `PureFold.java:53`).
pub const MAX_DEPTH: usize = 16;

/// What the evaluator reads: the program, the facts, the options and a lifter of other
/// methods (`StageCx::lift`, which charges the fuel it is given with the lift's cost).
#[derive(Clone, Copy)]
pub struct EvalCx<'a, 'p> {
    /// The program.
    pub program: &'a Program<'p>,
    /// The whole-program facts (§4); [`EvalFacts::default`] knows nothing.
    pub facts: &'a EvalFacts,
    /// The plugin's options.
    pub opts: &'a DeobfOptions,
    /// Lifts another method under the plan's lift budget, charging `fuel` with its cost.
    pub lift: &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync),
}

impl std::fmt::Debug for EvalCx<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EvalCx")
            .field("opts", self.opts)
            .finish_non_exhaustive()
    }
}

/// One argument of a root call (§5.1, §5.5): a value in the value form, an opaque
/// `unknown` (with its static type), a local array whose contents §5.5 knows, or the same
/// object as an earlier argument.
///
/// Every argument is imported as its own heap value, and the value form cannot say that two
/// values share an array. So a caller array passed in two positions (`f(a, a)`) must be
/// passed once and then as [`CallArg::same_as`] that position, which makes the callee see
/// one array (a write through one parameter shows through the other, and `a == b` holds).
/// An array nested in two argument values, or nested in one and passed as another, cannot be
/// expressed: the caller must not evaluate such a call.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CallArg {
    /// The value; [`WireValue::Unknown`] for an opaque argument. Ignored when
    /// [`same_as`](Self::same_as) is set.
    pub value: WireValue,
    /// For an array of the caller's IR: whether a callee may write the copy in place (the
    /// caller does not use the array after the call except through the call's result,
    /// §5.5). Ignored for other values.
    pub writable: bool,
    /// The earlier argument (by position, the receiver first) whose object this argument is.
    /// Writes through it are recorded under that argument's position
    /// ([`Effects::written_args`]), and a result holding it has that argument's
    /// [`Provenance::Arg`].
    pub same_as: Option<u16>,
}

impl CallArg {
    /// A constant or opaque argument.
    #[must_use]
    pub fn new(value: WireValue) -> Self {
        Self {
            value,
            writable: false,
            same_as: None,
        }
    }

    /// The same object as argument `slot`, an earlier one (a caller value passed twice).
    #[must_use]
    pub fn same_as(slot: u16) -> Self {
        Self {
            value: WireValue::Null("Ljava/lang/Object;".into()),
            writable: false,
            same_as: Some(slot),
        }
    }

    /// An opaque argument of static type `ty` (a descriptor).
    #[must_use]
    pub fn opaque(ty: &str) -> Self {
        Self::new(WireValue::Unknown {
            ty: ty.into(),
            receiver: false,
        })
    }

    /// A local array of the caller's IR, writable or not.
    #[must_use]
    pub fn array(value: WireValue, writable: bool) -> Self {
        Self {
            value,
            writable,
            same_as: None,
        }
    }
}

/// A call the stage evaluates: the method named at the call site, the invoke kind and the
/// arguments (the receiver first for an instance call).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RootCall {
    /// The method whose IR holds the call (whose class's initialisation is guaranteed).
    pub site: MethodId,
    /// The invoke kind.
    pub kind: InvokeKind,
    /// The method the call names.
    pub method: MethodId,
    /// The arguments.
    pub args: Vec<CallArg>,
}

/// What the evaluated path did besides computing its value (§7.1 (b), §5.1, §5.5).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Effects {
    /// The path made a store the cleaned IR keeps: a junk or parity static it skipped
    /// (§4.8, §7.2).
    pub stores: bool,
    /// The root arguments (by position) whose array a callee wrote in place (§5.5).
    pub written_args: BTreeSet<u16>,
    /// The classes whose initialisation the path starts: the declaring class of each
    /// `sget`, `sput` and `invoke-static` it executed, each instantiated class, the root
    /// call's own class for a static call (§7.1 (c)); framework classes included.
    pub inits: BTreeSet<TypeId>,
    /// The highest API level of the framework members and classes the path named (§3.1).
    pub max_api: u16,
    /// The path named a framework member or class the API-level table does not list.
    pub api_unknown: bool,
    /// The root arguments (by position) whose opaque value the path used as a receiver
    /// (§5.1): the original throws `NullPointerException` there when it is `null`.
    pub receivers: BTreeSet<u16>,
}

impl Effects {
    /// Whether the path has no effect §7.1 (b) counts beyond class initialisation and API
    /// levels, which the caller judges at its site.
    #[must_use]
    pub fn is_pure(&self) -> bool {
        !self.stores && self.written_args.is_empty()
    }
}

/// Where an array result comes from (§6.3: a folded array must be fresh).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provenance {
    /// The result is no array.
    NotArray,
    /// The evaluation allocated the array and every nested array.
    Fresh,
    /// The array is the copy of root argument `0` (by position), or holds one.
    Arg(u16),
    /// The array is, or holds, one the program holds (a static table, a frozen field).
    Foreign,
}

/// What a call returned.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Returned {
    /// A `void` method completed normally.
    Void,
    /// A value representable in the value form, typed by the method's return type.
    Value {
        /// The value.
        value: WireValue,
        /// Where an array value comes from.
        provenance: Provenance,
    },
    /// The method completed normally with a value the value form cannot carry (a scratch
    /// object, a builder, an opaque value).
    Unrepresentable,
}

/// The outcome of one root call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallOutcome {
    /// What the call returned, or why it was refused.
    pub result: Result<Returned, Refusal>,
    /// What the evaluated path did (meaningful for a completed call).
    pub effects: Effects,
    /// The fuel the evaluation charged.
    pub fuel: u64,
    /// For a call of a device-range getter (`docs/DEOBF.md` §11.1, a row of
    /// [`crate::jdk::ranges::RANGES`]), whose `result` is then
    /// [`Reason::DeviceRange`]: the getter's range, resting on its row. `None` for every
    /// other call. It is reported whatever `device-ranges` says: the stage folds what the
    /// range algebra proves in that mode and counts it otherwise.
    pub range: Option<crate::jdk::ranges::RangeValue>,
}

/// The values of one method's IR during an evaluation: an evaluator value per SSA value, or
/// nothing when it is not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub(crate) values: Vec<Option<EvalValue>>,
}

impl Frame {
    /// An empty frame for `ir`.
    #[must_use]
    pub fn new(ir: &MethodIr) -> Self {
        Self {
            values: vec![None; ir.values.len()],
        }
    }

    /// The value of `v`, if known.
    #[must_use]
    pub fn get(&self, v: ValueId) -> Option<&EvalValue> {
        self.values.get(v.index()).and_then(Option::as_ref)
    }

    /// Sets the value of `v` (no effect for a value outside the frame).
    pub fn set(&mut self, v: ValueId, value: EvalValue) {
        if let Some(slot) = self.values.get_mut(v.index()) {
            *slot = Some(value);
        }
    }

    /// Forgets the value of `v`.
    pub fn forget(&mut self, v: ValueId) {
        if let Some(slot) = self.values.get_mut(v.index()) {
            *slot = None;
        }
    }
}

/// An opaque value of the current evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpaqueInfo {
    /// Its static type's descriptor.
    pub ty: Rc<str>,
    /// The root argument it stands for, if any.
    pub slot: Option<u16>,
}

/// A lifted callee body (`None` when it does not lift) and the fuel its lift charged.
type Body = (Option<Rc<MethodIr>>, u64);

/// What an instruction naming a framework class or member throws on a release older than
/// the member (§3.1), for the handlers that could catch it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    /// An instruction naming it (invoke, field access, `new-instance`, `const-class`,
    /// `new-array`) throws a `LinkageError`: `NoClassDefFoundError`, `NoSuchMethodError` or
    /// `NoSuchFieldError`.
    Linkage,
    /// A reflective lookup of it (`Class.forName`, `getMethod`, `getField`, ...) throws
    /// `ClassNotFoundException`, `NoSuchMethodException` or `NoSuchFieldException`.
    Lookup,
    /// Nothing more: it is reached through a handle a lookup already returned, which the
    /// older release could not have returned.
    Nothing,
}

impl Missing {
    /// The classes of the handlers that catch what it throws (with a catch-all and a type
    /// the program does not resolve, which might be one of them).
    fn catchers(self) -> &'static [&'static str] {
        match self {
            Self::Linkage => &[
                "Ljava/lang/Throwable;",
                "Ljava/lang/Error;",
                "Ljava/lang/LinkageError;",
                "Ljava/lang/IncompatibleClassChangeError;",
                "Ljava/lang/NoClassDefFoundError;",
                "Ljava/lang/NoSuchMethodError;",
                "Ljava/lang/NoSuchFieldError;",
            ],
            Self::Lookup => &[
                "Ljava/lang/Throwable;",
                "Ljava/lang/Exception;",
                "Ljava/lang/ReflectiveOperationException;",
                "Ljava/lang/ClassNotFoundException;",
                "Ljava/lang/NoSuchMethodException;",
                "Ljava/lang/NoSuchFieldException;",
            ],
            Self::Nothing => &[],
        }
    }
}

/// Compact active call-stack entry; materialized into [`StackFrame`] lazily in
/// [`Evaluator::capture_stack`].
#[derive(Clone, Debug)]
pub(crate) struct LiveFrame {
    pub(crate) method: MethodId,
    pub(crate) ir: Rc<MethodIr>,
    pub(crate) at: u32,
}

/// The handlers of one frame above the root site whose code the evaluation runs: the block
/// an interpreted body is in, or the handlers of the block a straight-line prefix is in.
#[derive(Clone, Debug)]
pub(crate) enum GuardFrame {
    /// An interpreted body and its current block.
    Body {
        /// The body.
        ir: Rc<MethodIr>,
        /// The block it runs.
        block: BlockId,
    },
    /// The handlers of a prefix's current block.
    Handlers(Vec<Catch>),
}

/// The most array elements and string code units the memo of one evaluator retains, keys
/// and results together. Past it, outcomes are no longer memoised, which changes no result
/// and no fuel count (a hit charges what the miss charged).
pub const MEMO_LIMIT: usize = crate::value::HEAP_LIMIT;

/// The evaluator of one `clean` call.
///
/// The evaluator (`docs/DEOBF.md` §5): it interprets IR bodies over constant inputs, for one
/// method's `clean` and for the facts' `<clinit>` simulation, init-purity runs and singleton
/// construction.
///
/// An [`Evaluator`] lives for one `clean` call (or one facts run). It holds the heap of the
/// current evaluation, the memo of root calls (§1.5) and the bodies it lifted. Its entry
/// points:
///
/// - [`Evaluator::call`] evaluates one call of a program method or a JDK member over
///   arguments in the value form (constants, opaque `unknown`s, local arrays §5.5 knows) and
///   returns a [`CallOutcome`]: the result in the value form or the refusal, the [`Effects`]
///   of the evaluated path (§7.1 (b)), and the fuel it charged. It is memoised for the life
///   of the evaluator; a hit charges what the miss charged.
/// - [`Evaluator::begin`], [`Evaluator::step`] and [`Evaluator::invoke`] run single
///   instructions of the caller's IR over a [`Frame`] of evaluator values (one evaluation),
///   for clean's folds of non-call instructions and for builder replay (§5.4).
/// - [`Evaluator::run_prefix`] (module `prefix`) runs a straight-line prefix (§4.5) over a
///   frame, leniently: what it cannot evaluate becomes unknown instead of refusing.
///
/// Fuel: one unit per IR instruction and terminator executed, per JDK call §3.3's charge,
/// one plus the element count per array allocation, the recorded lift cost of every callee
/// body (on every use, so that the body cache changes no fuel count), one unit per class a
/// hierarchy walk visits (virtual dispatch on a scratch object, the initialisation and
/// superclass checks of `new-instance`; cached walks charge again on every use), and for a
/// root call one unit per array element and string code unit of its arguments and of its
/// returned value.
pub struct Evaluator<'a, 'p> {
    pub(crate) cx: EvalCx<'a, 'p>,
    pub(crate) heap: Heap,
    pub(crate) opaques: Vec<OpaqueInfo>,
    pub(crate) effects: Effects,
    pub(crate) fuel: Fuel,
    pub(crate) statics: HashMap<FieldId, EvalValue>,
    pub(crate) sim: Option<prefix_state::SimState>,
    pub(crate) stack: Vec<MethodId>,
    bodies: HashMap<MethodId, Body>,
    memo: HashMap<RootCall, CallOutcome>,
    /// The array elements and string code units the memo retains.
    memo_units: usize,
    pub(crate) names: HashMap<MethodId, Rc<dispatch::MethodNames>>,
    /// Virtual dispatch on scratch objects, by (receiver class, method, kind, calling
    /// class): the selection and the fuel the walk charged.
    pub(crate) selections: HashMap<dispatch::SelectKey, dispatch::Selection>,
    /// The descriptors of the classes instantiated so far, shared by their objects.
    pub(crate) class_names: HashMap<TypeId, Rc<str>>,
    /// The JVM helper and what its calls left (§3.4).
    pub(crate) helper: helper::HelperState<'a>,
    /// The frames above the root site, innermost last, whose handlers decide whether a
    /// framework member above `min-sdk` may be evaluated (§3.1, [`Evaluator::note_api`]).
    pub(crate) guards: Vec<GuardFrame>,
    /// The reflective calls (`Method.invoke`, `Constructor.newInstance`, ...) under way,
    /// which count with [`stack`](Self::stack) against [`MAX_DEPTH`].
    pub(crate) reflect_depth: usize,
    /// The classes of [`Effects::inits`] in the order the current evaluation first started
    /// their initialisation, so that a replay reads what each of its steps added from the
    /// log's length before it, without copying the set (an append-only mirror of the set).
    pub(crate) init_log: Vec<TypeId>,
    /// The slots of [`Effects::receivers`] in the order the current evaluation first used them
    /// as receivers, as [`init_log`](Self::init_log) mirrors the classes.
    pub(crate) receiver_log: Vec<u16>,
    /// The argument [`Evaluator::call_out_param`] reads back, while it evaluates.
    out_slot: Option<u16>,
    /// That argument's value in the current evaluation.
    out_value: Option<EvalValue>,
    /// What else the caller holds after that evaluation: the other arguments' values and
    /// the returned value, whose reachable arrays an out-param element must not share.
    out_visible: Vec<EvalValue>,
    /// The memo of [`Evaluator::call_out_param`], by call and argument.
    out_memo: HashMap<(RootCall, u16), OutParamOutcome>,
    /// Execution policy ([`EvalMode::PureFold`] by default, or [`EvalMode::Sandbox`]).
    pub(crate) policy: VmPolicy,
    /// Active synthetic JVM call stack (outermost first; innermost frame last), materialized
    /// lazily into [`StackFrame`] only in [`Self::capture_stack`].
    pub(crate) call_stack: Vec<LiveFrame>,
    /// Reusable per-call register frame buffers to avoid heap allocation on hot calls.
    pub(crate) frame_pool: Vec<Vec<Option<EvalValue>>>,
    /// Reusable scratch buffer for `enter_phis` to avoid heap allocation on loop back-edges.
    pub(crate) phi_scratch: Vec<(dexrs_ir::ValueId, EvalResult<EvalValue>)>,
    /// Precompiled pure-scalar fast paths cached per `MethodId` (`None` = ineligible).
    pub(crate) fast_scalar: HashMap<MethodId, Option<Rc<fast_arith::FastScalarFn>>>,
    /// Optional synthetic caller frame below the root call (enables `getStackTrace()` in
    /// `PureFold` when statically known, or carries `EvalCallerOverride` in `Sandbox`).
    pub(crate) caller_frame: Option<StackFrame>,
    /// Heap object of an active exception currently unwinding across frames, paired with
    /// `Err(Refusal { reason: Reason::Throws, .. })`.
    pub(crate) pending_exception: Option<ObjId>,
    /// Per-run interactive sandbox state when executing via [`crate::eval_sandbox`].
    pub(crate) sandbox: Option<crate::sandbox::SandboxState<'a>>,
    /// Owned options override used by [`SandboxSession`](crate::SandboxSession) so `min_sdk`
    /// can differ from the default options without self-referential lifetimes.
    pub(crate) sandbox_opts: Option<DeobfOptions>,
    /// Optional external hook callback host in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox)
    /// (always `None` in [`EvalMode::PureFold`](crate::EvalMode::PureFold)).
    pub(crate) hook_host: Option<&'a mut dyn SandboxHookHost>,
    /// Optional external native-code bridge (e.g. `runidbg`) in
    /// [`EvalMode::Sandbox`](crate::EvalMode::Sandbox) (always `None` in
    /// [`EvalMode::PureFold`](crate::EvalMode::PureFold)).
    pub(crate) jni_bridge: Option<&'a dyn JniBridgeHost>,
    /// Current Java ↔ Native bridge nesting depth (bounded by `MAX_JNI_REENTRY_DEPTH`).
    pub(crate) jni_bridge_depth: usize,
    /// `(class_descriptor, message)` captured when a `JniVmView` callback exits via `Reason::Throws`.
    pub(crate) last_jni_exception: Option<(String, String)>,
    /// Array arguments Java changed during the last `JniVmView` call (`(index, contents)`).
    pub(crate) last_jni_mutations: Vec<(usize, WireValue)>,
    /// Re-entry guard stack of actively redirected [`MethodWire`](crate::MethodWire) targets
    /// (bounded by `policy.max_depth`), allowing replacements to call back into the original.
    pub(crate) wired_active: Vec<MemberKey>,
    /// Deduplicated, bounded missing-environment diagnostics recorded during sandbox runs.
    pub(crate) missing_env: Vec<MissingEnv>,
    /// `true` while executing at the top level of the sandbox M:1 cooperative scheduler so
    /// program calls and blocking framework waits bounce onto explicit [`EvalFrame`]s.
    pub(crate) allow_trampoline: bool,
    /// Pending cooperative scheduler trampoline signal paired with `Refusal::coop_trampoline()`.
    pub(crate) coop_signal: Option<crate::sched::CoopSignal>,
}

impl std::fmt::Debug for Evaluator<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evaluator")
            .field("heap", &self.heap.len())
            .field("memo", &self.memo.len())
            .finish_non_exhaustive()
    }
}

/// The static store overlay of a `<clinit>` simulation (§4.5).
pub(crate) mod prefix_state {
    use std::collections::HashMap;

    use dexrs_model::{FieldId, TypeId};

    use crate::value::EvalValue;

    /// The classes whose statics a simulation reads and writes itself.
    #[derive(Clone, Debug, Default)]
    pub struct SimState {
        /// The classes being initialised.
        pub classes: Vec<TypeId>,
        /// The static values stored so far, by resolved field.
        pub statics: HashMap<FieldId, EvalValue>,
        /// The stores in order.
        pub stores: Vec<(FieldId, EvalValue)>,
    }
}

impl<'a, 'p> Evaluator<'a, 'p> {
    /// An evaluator over `cx` with an empty memo.
    #[must_use]
    pub fn new(cx: EvalCx<'a, 'p>) -> Self {
        Self {
            cx,
            heap: Heap::new(),
            opaques: Vec::new(),
            effects: Effects::default(),
            fuel: Fuel::new(0),
            statics: HashMap::new(),
            sim: None,
            stack: Vec::new(),
            bodies: HashMap::new(),
            memo: HashMap::new(),
            memo_units: 0,
            names: HashMap::new(),
            selections: HashMap::new(),
            class_names: HashMap::new(),
            helper: helper::HelperState {
                p15: P15_CONFIRMED,
                ..helper::HelperState::default()
            },
            guards: Vec::new(),
            reflect_depth: 0,
            init_log: Vec::new(),
            receiver_log: Vec::new(),
            out_slot: None,
            out_value: None,
            out_visible: Vec::new(),
            out_memo: HashMap::new(),
            policy: VmPolicy::pure_fold(),
            call_stack: Vec::new(),
            frame_pool: Vec::new(),
            phi_scratch: Vec::new(),
            fast_scalar: HashMap::new(),
            caller_frame: None,
            pending_exception: None,
            sandbox: None,
            sandbox_opts: None,
            hook_host: None,
            jni_bridge: None,
            jni_bridge_depth: 0,
            last_jni_exception: None,
            last_jni_mutations: Vec::new(),
            wired_active: Vec::new(),
            missing_env: Vec::new(),
            allow_trampoline: false,
            coop_signal: None,
        }
    }

    /// Attaches an external [`SandboxHookHost`] callback consulted before method dispatch in
    /// [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
    #[must_use]
    pub fn with_hook_host(mut self, host: &'a mut dyn SandboxHookHost) -> Self {
        self.hook_host = Some(host);
        self.clear_memo();
        self
    }

    /// Attaches an external [`JniBridgeHost`] for `System.loadLibrary`, `System.load`, and
    /// `ACC_NATIVE` invocations in [`EvalMode::Sandbox`](crate::EvalMode::Sandbox).
    #[must_use]
    pub fn with_jni_bridge(mut self, bridge: &'a dyn JniBridgeHost) -> Self {
        self.jni_bridge = Some(bridge);
        self.clear_memo();
        self
    }

    /// Returns the effective [`DeobfOptions`] for this evaluator (`sandbox_opts` if set,
    /// otherwise `cx.opts`).
    #[must_use]
    pub(crate) fn effective_opts(&self) -> &DeobfOptions {
        self.sandbox_opts.as_ref().unwrap_or(self.cx.opts)
    }

    /// Updates the sandbox-only policy knobs on this evaluator.
    #[must_use]
    pub fn with_sandbox_policy(mut self, policy: SandboxPolicy) -> Self {
        self.set_sandbox_policy(policy);
        self
    }

    /// Sets the sandbox-only policy knobs on this evaluator.
    pub fn set_sandbox_policy(&mut self, policy: SandboxPolicy) {
        if self.policy.sandbox != policy {
            self.policy.sandbox = policy;
            self.clear_memo();
        }
    }

    /// Returns the sandbox-only policy knobs currently configured on this evaluator.
    #[must_use]
    pub fn sandbox_policy(&self) -> &SandboxPolicy {
        &self.policy.sandbox
    }

    /// Returns deduplicated missing-environment diagnostics collected during sandbox execution.
    #[must_use]
    pub fn missing_env(&self) -> &[MissingEnv] {
        &self.missing_env
    }

    /// Records a deduplicated, bounded missing-environment diagnostic in sandbox mode.
    pub(crate) fn record_missing_env(
        &mut self,
        kind: MissingEnvKind,
        class: &str,
        name: &str,
        descriptor: &str,
        reason: impl Into<String>,
    ) {
        if !self.policy.is_sandbox() {
            return;
        }
        if self.missing_env.len() >= crate::sandbox::MAX_MISSING_ENV {
            return;
        }
        if self.missing_env.iter().any(|entry| {
            entry.kind == kind
                && entry.class == class
                && entry.name == name
                && entry.descriptor == descriptor
        }) {
            return;
        }
        let caller = self.current_caller_signature();
        let suggested_mock = crate::sandbox::suggest_mock(kind, class, name, descriptor);
        self.missing_env.push(MissingEnv {
            kind,
            class: class.to_owned(),
            name: name.to_owned(),
            descriptor: descriptor.to_owned(),
            reason: reason.into(),
            caller,
            suggested_mock,
        });
    }

    /// Formats the innermost active calling method as `Lclass;->name(desc)` if known.
    fn current_caller_signature(&self) -> Option<String> {
        if let Some(&mid) = self.stack.last() {
            let s = self.cx.program.symbols();
            if let Some(sym) = s.get_method(mid) {
                let class = s.type_desc(sym.class);
                let name = s.get_string(sym.name).unwrap_or("?");
                let desc = s.proto_descriptor(sym.proto);
                return Some(format!("{class}->{name}{desc}"));
            }
        }
        self.caller_frame
            .as_ref()
            .map(|cf| format!("{}->{}", cf.class_desc, cf.method_name))
    }

    /// Sets the optional synthetic caller frame appended beneath the active call stack
    /// (`docs/VM.md` §2). In [`EvalMode::PureFold`](crate::EvalMode::PureFold), setting a
    /// known caller frame together with `policy.allow_synthetic_stack_trace = true` permits
    /// `Throwable.getStackTrace()` (while `Thread.getStackTrace()` remains refused in
    /// `PureFold` because ART and JVM differ in frame layout).
    pub fn set_caller_frame(&mut self, frame: Option<StackFrame>) {
        if self.caller_frame != frame {
            self.caller_frame = frame;
            self.clear_memo();
        }
    }

    /// Returns the currently configured synthetic caller frame, if any.
    #[must_use]
    pub fn caller_frame(&self) -> Option<&StackFrame> {
        self.caller_frame.as_ref()
    }

    /// Returns the execution policy governing this evaluator.
    #[must_use]
    pub fn policy(&self) -> &VmPolicy {
        &self.policy
    }

    /// Updates the execution policy governing this evaluator.
    pub fn set_policy(&mut self, policy: VmPolicy) {
        if self.policy != policy {
            self.policy = policy;
            self.clear_memo();
        }
    }

    /// Returns the heap object of an uncaught exception from the last evaluation, if any.
    #[must_use]
    pub fn pending_exception(&self) -> Option<ObjId> {
        self.pending_exception
    }

    /// Captures the active JVM call stack in Java order (innermost frame at index 0, optional
    /// root caller frame last).
    #[must_use]
    pub(crate) fn capture_stack(&self) -> Vec<StackFrame> {
        let p = self.cx.program;
        let s = p.symbols();
        let mut frames: Vec<StackFrame> = self
            .call_stack
            .iter()
            .rev()
            .map(|lf| {
                let (class_desc, method_name) = match s.get_method(lf.method) {
                    Some(m) => (
                        Box::from(s.type_desc(m.class)),
                        Box::from(s.get_string(m.name).unwrap_or("<unknown>")),
                    ),
                    None => (Box::from("Ljava/lang/Object;"), Box::from("<unknown>")),
                };
                let file_name = p
                    .method_def(lf.method)
                    .and_then(|(cd, _)| cd.source_file)
                    .and_then(|sf| s.get_string(sf))
                    .map(Box::from);
                let line_number = interp::line_at(&lf.ir.meta.lines, lf.at);
                StackFrame {
                    class_desc,
                    method_name,
                    file_name,
                    line_number,
                }
            })
            .collect();
        if let Some(caller) = &self.caller_frame {
            frames.push(caller.clone());
        }
        frames
    }

    /// Allocates a runtime exception of `class` with optional `message` and the current stack
    /// trace, records it as `pending_exception`, and returns `Err(Refusal::new(Reason::Throws, detail))`.
    pub(crate) fn throw_runtime<T>(
        &mut self,
        class: &str,
        message: Option<&str>,
        detail: &'static str,
    ) -> EvalResult<T> {
        let stack = self.capture_stack();
        let id = self.heap.alloc(Obj::Exception {
            class: Box::from(class),
            message: message.map(Box::from),
            message_known: false,
            cause: None,
            stack,
        })?;
        self.pending_exception = Some(id);
        refuse(Reason::Throws, detail)
    }

    /// Runs `f` with the cooperative trampoline disabled so nested Rust callers (reflection,
    /// `Ldexrs/Vm;`, `Class.newInstance`, `<clinit>`, JNI callbacks) observe the completed
    /// result rather than a `PushFrame` bounce.
    pub(crate) fn without_trampoline<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev = self.allow_trampoline;
        self.allow_trampoline = false;
        let out = f(self);
        self.allow_trampoline = prev;
        out
    }

    /// What the evaluator reads.
    #[must_use]
    pub fn cx(&self) -> &EvalCx<'a, 'p> {
        &self.cx
    }

    /// The current evaluation's heap.
    #[must_use]
    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    /// Returns the cached imported static value for `field` in the current evaluation, if any.
    #[must_use]
    pub fn cached_static(&self, field: FieldId) -> Option<&EvalValue> {
        self.statics.get(&field)
    }

    /// Caches an imported static `value` for `field` in the current evaluation so later static
    /// reads observe the same object identity.
    pub fn cache_static(&mut self, field: FieldId, value: EvalValue) {
        self.statics.insert(field, value);
    }

    /// The effects the current evaluation recorded so far.
    #[must_use]
    pub fn effects(&self) -> &Effects {
        &self.effects
    }

    /// The classes whose initialisation the current evaluation started, from the `from`-th
    /// it started on, in that order (`from` a length of the log read earlier in the same
    /// evaluation): what a replay's step added to [`Effects::inits`], read without copying the
    /// set.
    #[must_use]
    pub fn inits_since(&self, from: usize) -> &[TypeId] {
        self.init_log.get(from..).unwrap_or(&[])
    }

    /// The number of classes [`inits_since`](Self::inits_since) counts from.
    #[must_use]
    pub fn inits_len(&self) -> usize {
        self.init_log.len()
    }

    /// The receiver slots the current evaluation used from the `from`-th on, as
    /// [`inits_since`](Self::inits_since) reads the classes.
    #[must_use]
    pub fn receivers_since(&self, from: usize) -> &[u16] {
        self.receiver_log.get(from..).unwrap_or(&[])
    }

    /// The number of receiver slots [`receivers_since`](Self::receivers_since) counts from.
    #[must_use]
    pub fn receivers_len(&self) -> usize {
        self.receiver_log.len()
    }

    /// Records that the evaluated path starts class `c`'s initialisation ([`Effects::inits`]).
    pub(crate) fn note_init(&mut self, c: TypeId) {
        if self.effects.inits.insert(c) {
            self.init_log.push(c);
        }
    }

    /// Starts a new evaluation: an empty heap, no opaque values, no effects.
    pub fn begin(&mut self) {
        self.heap.clear();
        self.opaques.clear();
        self.effects = Effects::default();
        self.init_log.clear();
        self.receiver_log.clear();
        self.statics.clear();
        self.sim = None;
        self.stack.clear();
        self.call_stack.clear();
        self.pending_exception = None;
        self.guards.clear();
        self.reflect_depth = 0;
        self.wired_active.clear();
        self.missing_env.clear();
        self.allow_trampoline = false;
        self.coop_signal = None;
        self.helper.transcendentals = 0;
    }

    /// Forgets the memo of root calls (its outcomes depend on the helper, §3.4).
    pub(crate) fn clear_memo(&mut self) {
        self.memo.clear();
        self.out_memo.clear();
        self.memo_units = 0;
    }

    /// A new opaque value of static type `ty` (a descriptor), standing for root argument
    /// `slot` when it is one (§5.1).
    pub fn opaque(&mut self, ty: &str, slot: Option<u16>) -> EvalValue {
        let id = OpaqueId(self.opaques.len() as u32);
        self.opaques.push(OpaqueInfo {
            ty: Rc::from(ty),
            slot,
        });
        EvalValue::Opaque(id)
    }

    /// The static type of an opaque value.
    #[must_use]
    pub fn opaque_type(&self, v: &EvalValue) -> Option<&str> {
        match v {
            EvalValue::Opaque(id) => self.opaques.get(id.0 as usize).map(|o| &*o.ty),
            _ => None,
        }
    }

    /// Builds a heap value of the current evaluation from `w`, its arrays with `origin`;
    /// an `unknown` becomes an opaque value.
    ///
    /// # Errors
    ///
    /// As [`Heap::import_with`].
    pub fn import(&mut self, w: &WireValue, origin: Origin) -> EvalResult<EvalValue> {
        if let WireValue::Unknown { ty, .. } = w {
            let slot = match origin {
                Origin::Arg { slot, .. } => Some(slot),
                _ => None,
            };
            return Ok(self.opaque(ty, slot));
        }
        self.heap.import_with(w, origin)
    }

    /// The value form of `v` typed by `desc` (§6.3), `None` when it is not representable.
    #[must_use]
    pub fn export(&self, v: &EvalValue, desc: &str) -> Option<WireValue> {
        self.heap.export(v, desc)
    }

    /// Where the array `v` refers to comes from: the first array that is not fresh, the
    /// value's own first, in a walk that visits every array reachable from it once.
    #[must_use]
    pub fn provenance(&self, v: &EvalValue) -> Provenance {
        let EvalValue::Ref(id) = v else {
            return Provenance::NotArray;
        };
        if !matches!(self.heap.get(*id), Some(Obj::Array(_))) {
            return Provenance::NotArray;
        }
        let mut seen = BTreeSet::new();
        let mut work = vec![*id];
        while let Some(id) = work.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(Obj::Array(a)) = self.heap.get(id) else {
                continue;
            };
            match a.origin {
                Origin::Fresh => {}
                Origin::Arg { slot, .. } => return Provenance::Arg(slot),
                Origin::Static(_) | Origin::Foreign => return Provenance::Foreign,
            }
            if let crate::value::ArrData::L(items) = &a.data {
                // In reverse, so that the first element is visited first.
                work.extend(items.iter().rev().filter_map(|item| match item {
                    EvalValue::Ref(i) => Some(*i),
                    _ => None,
                }));
            }
        }
        Provenance::Fresh
    }

    /// Evaluates one root call (§5.3), memoised for the life of the evaluator: a hit returns
    /// the recorded outcome and charges the fuel the miss charged.
    ///
    /// A static call of a device-range getter (§11.1, [`crate::jdk::ranges::RANGES`]) is not
    /// evaluated: it is refused with [`Reason::DeviceRange`] and its outcome carries the
    /// getter's range ([`CallOutcome::range`]), for one unit of fuel.
    ///
    /// The call charges, besides its evaluation, one unit per array element and string
    /// code unit of its arguments (importing them) and of its returned value (exporting
    /// it), as §3.3 charges a JDK call's arguments and result.
    pub fn call(&mut self, call: &RootCall, fuel: &mut Fuel) -> CallOutcome {
        self.pending_exception = None;
        if self.hook_host.is_none() && self.jni_bridge.is_none() {
            if let Some(hit) = self.memo.get(call) {
                let out = hit.clone();
                if fuel.consume(out.fuel).is_err() {
                    return CallOutcome {
                        result: Err(Refusal::budget()),
                        effects: Effects::default(),
                        fuel: out.fuel,
                        range: None,
                    };
                }
                return out;
            }
        }
        if let Some(out) = self.range_call(call, fuel) {
            return out;
        }
        let start = fuel.remaining();
        self.fuel = *fuel;
        let (result, effects) = self.root_runs(call);
        *fuel = self.fuel;
        let out = CallOutcome {
            result,
            effects,
            fuel: start - fuel.remaining(),
            range: None,
        };
        // A refusal for lack of fuel depends on the budget left, not on the call, and a
        // helper failure is not an answer: neither is memoised. External hook hosts may be
        // stateful, so calls with an active hook host are never memoised. Past the memo's
        // bound nothing more is retained.
        if self.hook_host.is_none()
            && self.jni_bridge.is_none()
            && !matches!(&out.result, Err(r) if matches!(r.reason, Reason::Budget | Reason::HelperFailure))
        {
            let units = call
                .args
                .iter()
                .map(|a| crate::value::wire_units(&a.value))
                .fold(0usize, usize::saturating_add)
                .saturating_add(match &out.result {
                    Ok(Returned::Value { value, .. }) => crate::value::wire_units(value),
                    _ => 0,
                });
            if let Some(total) = self
                .memo_units
                .checked_add(units)
                .filter(|&t| t <= MEMO_LIMIT)
            {
                self.memo_units = total;
                self.memo.insert(call.clone(), out.clone());
            }
        }
        out
    }

    /// A root call of a device-range getter (§11.1): one unit of fuel, the getter's class
    /// initialisation and API level as a framework static's, and its range; `None` for any
    /// other call. Not memoised (it costs what a hit would).
    fn range_call(&mut self, call: &RootCall, fuel: &mut Fuel) -> Option<CallOutcome> {
        if call.kind != InvokeKind::Static {
            return None;
        }
        let (row, class) = self.range_row(call.method)?;
        let mut effects = Effects::default();
        if fuel.consume(1).is_err() {
            return Some(CallOutcome {
                result: Err(Refusal::budget()),
                effects,
                fuel: 1,
                range: None,
            });
        }
        if let Some(t) = class {
            effects.inits.insert(t);
        }
        effects.max_api = row.api;
        Some(CallOutcome {
            result: Err(Refusal::new(Reason::DeviceRange, row.name)),
            effects,
            fuel: 1,
            range: Some(crate::jdk::ranges::RangeValue::of_row(row)),
        })
    }

    /// One evaluation of `call` from a new start, with its effects.
    fn root_run(
        &mut self,
        call: &RootCall,
        ulp: helper::Ulp,
    ) -> (Result<Returned, Refusal>, Effects) {
        self.begin();
        self.helper.ulp = ulp;
        self.helper.in_root = true;
        let result = self.root(call);
        self.helper.in_root = false;
        let written = self.heap.take_written();
        self.effects.written_args.extend(written);
        self.init_log.clear();
        self.receiver_log.clear();
        (result, std::mem::take(&mut self.effects))
    }

    /// The evaluations of `call`: one, or, when it used a `java.lang.Math` transcendental
    /// result (§3.4, with §3.6 P15 confirmed), three, with `StrictMath`'s value, its
    /// `nextDown` and its `nextUp`, which must agree in result and effects. More than one
    /// such result in an evaluation is refused (the neighbours of several could combine).
    fn root_runs(&mut self, call: &RootCall) -> (Result<Returned, Refusal>, Effects) {
        let (result, effects) = self.root_run(call, helper::Ulp::Exact);
        let used = self.helper.transcendentals;
        if used == 0 || result.is_err() {
            return (result, effects);
        }
        let differs = || {
            Err(Refusal::new(
                Reason::Platform,
                "java.lang.Math transcendental: a neighbour of StrictMath's value changes the result",
            ))
        };
        if used > 1 {
            return (differs(), effects);
        }
        for ulp in [helper::Ulp::Down, helper::Ulp::Up] {
            let (r, e) = self.root_run(call, ulp);
            if matches!(&r, Err(x) if matches!(x.reason, Reason::Budget | Reason::HelperFailure)) {
                return (r, e);
            }
            if r != result || e != effects {
                return (differs(), effects);
            }
        }
        (result, effects)
    }

    /// The body of [`call`](Self::call) after the memo.
    fn root(&mut self, call: &RootCall) -> Result<Returned, Refusal> {
        let mut args: Vec<EvalValue> = Vec::with_capacity(call.args.len());
        for (i, a) in call.args.iter().enumerate() {
            let slot = u16::try_from(i).map_err(|_| Refusal::new(Reason::Unmodelled, "arity"))?;
            if let Some(k) = a.same_as {
                let same = args
                    .get(usize::from(k))
                    .filter(|_| k < slot)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "same_as a later argument"))?;
                args.push(same);
                continue;
            }
            // Importing builds the argument's elements: charged as a JDK call's are (§3.3).
            self.charge(crate::value::wire_units(&a.value) as u64)?;
            let origin = Origin::Arg {
                slot,
                writable: a.writable,
            };
            args.push(self.import(&a.value, origin)?);
        }
        if let Some(k) = self.out_slot {
            self.out_value = args.get(usize::from(k)).cloned();
            self.out_visible = args
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != usize::from(k))
                .map(|(_, a)| a.clone())
                .collect();
        }
        let names = self.names(call.method)?;
        if call.kind == InvokeKind::Static {
            if let Some(class) = self.declaring_class(call.method, call.kind) {
                self.note_init(class);
            }
        }
        self.stack.push(call.site);
        let out = self.invoke_inner(call.kind, call.method, &args);
        self.stack.pop();
        let out = out?;
        let Some(v) = out else {
            return Ok(Returned::Void);
        };
        if self.out_slot.is_some() {
            self.out_visible.push(v.clone());
        }
        let ret = names.ret.clone();
        // Exporting is bounded by the fuel left, and charged per element produced.
        let limit = usize::try_from(self.fuel.remaining()).unwrap_or(usize::MAX);
        Ok(match self.heap.export_bounded(&v, &ret, limit) {
            Exported::Value(value, units) => {
                self.charge(units as u64)?;
                Returned::Value {
                    value,
                    provenance: self.provenance(&v),
                }
            }
            Exported::OverLimit if limit < crate::value::EXPORT_LIMIT => {
                return Err(Refusal::budget());
            }
            // Past the export bound the value form cannot carry it either.
            Exported::Unrepresentable | Exported::OverLimit => Returned::Unrepresentable,
        })
    }

    /// Calls `method` with `kind` over evaluator values of the current evaluation (the
    /// receiver first for an instance call), from a site in method `site`.
    ///
    /// # Errors
    ///
    /// The refusal that stopped the evaluation.
    pub fn invoke(
        &mut self,
        site: MethodId,
        kind: InvokeKind,
        method: MethodId,
        args: &[EvalValue],
        fuel: &mut Fuel,
    ) -> EvalResult<Option<EvalValue>> {
        self.pending_exception = None;
        self.fuel = *fuel;
        self.stack.push(site);
        let out = self.invoke_inner(kind, method, args);
        self.stack.pop();
        *fuel = self.fuel;
        out
    }

    /// Runs instruction `inst` of `ir`, the IR of the method being cleaned, over `frame`:
    /// the instruction's value (if it defines one) is set in the frame. Calls go through
    /// [`invoke`](Self::invoke)'s rules; facts reads use `ir.method` as the site.
    ///
    /// # Errors
    ///
    /// The refusal that stopped the instruction; the frame is unchanged then.
    pub fn step(
        &mut self,
        ir: &MethodIr,
        frame: &mut Frame,
        inst: InstId,
        fuel: &mut Fuel,
    ) -> EvalResult<()> {
        self.pending_exception = None;
        let Some(i) = ir.inst(inst).copied() else {
            return refuse(Reason::Unmodelled, "instruction");
        };
        self.fuel = *fuel;
        self.stack.push(ir.method);
        let out = self.exec(ir.method, ir, &i, &mut frame.values);
        self.stack.pop();
        *fuel = self.fuel;
        out
    }

    /// Charges `units` of fuel.
    pub(crate) fn charge(&mut self, units: u64) -> EvalResult<()> {
        self.fuel.consume(units).map_err(|e| {
            let r = Refusal::from(e);
            if self.policy.is_sandbox() {
                r.with_message("fuel exhausted (raise --fuel)")
            } else {
                r
            }
        })
    }

    /// The lifted body of `m`.
    ///
    /// In `PureFold` mode, charges the lift cost on every cache hit too so that the body cache
    /// changes no fuel count. In `Sandbox` mode, lift cost is charged once on cache miss so hot
    /// loops calling helper methods do not re-pay lift cost on every invocation.
    pub(crate) fn body(&mut self, m: MethodId) -> EvalResult<Rc<MethodIr>> {
        if let Some((ir, cost)) = self.bodies.get(&m).cloned() {
            if !self.policy.is_sandbox() {
                self.charge(cost)?;
            }
            return ir.ok_or(Refusal::new(Reason::Lift, "callee does not lift"));
        }
        let before = self.fuel.remaining();
        let lifted = (self.cx.lift)(m, &mut self.fuel);
        if self.fuel.is_exhausted() && lifted.is_none() {
            return Err(Refusal::budget());
        }
        let cost = before - self.fuel.remaining();
        let ir = lifted.map(Rc::new);
        self.bodies.insert(m, (ir.clone(), cost));
        ir.ok_or(Refusal::new(Reason::Lift, "callee does not lift"))
    }

    /// Records that the path named framework class or member with API level `api`
    /// (`None`: not in the table), whose absence on an older release throws `missing`.
    ///
    /// A fold keeps the instruction naming it (§6.2), which throws as the original does
    /// when the error leaves the root call. In a frame above the root site the error may
    /// instead be caught and the callee return something else: so a member above `min-sdk`
    /// (or of an unknown level) refuses when a frame above the root site is in a try range
    /// with a handler that could catch what it throws there (a catch-all, a type the program
    /// does not resolve, or one of [`Missing`]'s classes). Each handler inspected costs one
    /// unit of fuel.
    ///
    /// # Errors
    ///
    /// [`Reason::Platform`] in that case; [`Reason::Budget`].
    pub(crate) fn note_api(&mut self, api: Option<u16>, missing: Missing) -> EvalResult<()> {
        match api {
            Some(a) => self.effects.max_api = self.effects.max_api.max(a),
            None => self.effects.api_unknown = true,
        }
        if self.policy.is_sandbox() || missing == Missing::Nothing || self.guards.is_empty() {
            return Ok(());
        }
        // API 1's members are on every release.
        let floor = self.cx.opts.min_sdk.max(1);
        if api.is_some_and(|a| u32::from(a) <= floor) {
            return Ok(());
        }
        if self.caught(missing)? {
            return refuse(
                Reason::Platform,
                "framework member above min-sdk under a handler that catches its absence",
            );
        }
        Ok(())
    }

    /// Whether a frame above the root site is in a try range with a handler that could catch
    /// what `missing` throws, charging one unit per handler inspected.
    fn caught(&mut self, missing: Missing) -> EvalResult<bool> {
        let mut inspected: u64 = 0;
        let mut caught = false;
        'frames: for g in &self.guards {
            let catches: &[Catch] = match g {
                GuardFrame::Body { ir, block } => ir.block(*block).map_or(&[], |b| &b.catches),
                GuardFrame::Handlers(c) => c,
            };
            for c in catches {
                inspected += 1;
                if self.may_catch(c.ty, missing) {
                    caught = true;
                    break 'frames;
                }
            }
        }
        self.charge(inspected)?;
        Ok(caught)
    }

    /// Whether a handler of type `ty` (`None`: a catch-all) could catch what `missing`
    /// throws: one of its classes, or a type the program does not resolve; a program class
    /// or another framework class is no supertype of them.
    fn may_catch(&self, ty: Option<TypeId>, missing: Missing) -> bool {
        let Some(ty) = ty else { return true };
        if missing.catchers().contains(&self.desc(ty)) {
            return true;
        }
        !self.is_program_class(ty) && self.cx.program.class_decl(ty).is_none()
    }

    /// The type descriptor of `ty`, borrowed from the program (not from the evaluator).
    pub(crate) fn desc(&self, ty: TypeId) -> &'a str {
        let program: &'a Program<'p> = self.cx.program;
        program.symbols().type_desc(ty)
    }
}
