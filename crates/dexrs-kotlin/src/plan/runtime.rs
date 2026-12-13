//! The runtime map of `docs/KOTLIN.md` §2.2: which members of the program, or which
//! referenced runtime members, play each role of the Kotlin runtime.
//!
//! Every role is resolved by name first: a member the program defines under its runtime
//! name, or a reference to it under that name with the role's descriptor (the d8 and `.r8`
//! fixture variants, which keep the stdlib on the class path). When a `--kotlin-lib` jar
//! declares the class, the jar must declare the member too. Otherwise a role is resolved by
//! its shape, one method or class at a time, never by assuming that the members of one
//! runtime class stay together: a shape two candidates satisfy resolves the role to
//! neither ([`RoleResolution::Ambiguous`]). Recognisers that read a body read `ir_of`
//! through `lift_other`, charged to the plan's fuel, and follow static calls at most two
//! levels deep.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use dexrs_ir::{
    BinOp, Cond, ConstValue, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{ClassDef, ClassId, FieldId, MethodId, Program, ProtoId, StringId, TypeId};
use rayon::prelude::*;

use super::library::LibraryMetadata;
use super::lift::Lifter;
use super::shape;

/// A role of the Kotlin runtime (`docs/KOTLIN.md` §2.2's table, one entry per row and per
/// Compose member). [`name`](Self::name) is its report key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum RuntimeRole {
    /// `Intrinsics.checkNotNullParameter(Object, String)`.
    CheckNotNullParameter,
    /// `Intrinsics.checkParameterIsNotNull(Object, String)` (pre-1.4).
    CheckParameterIsNotNull,
    /// `Intrinsics.checkNotNullExpressionValue(Object, String)`.
    CheckNotNullExpressionValue,
    /// `Intrinsics.checkExpressionValueIsNotNull(Object, String)` (pre-1.4).
    CheckExpressionValueIsNotNull,
    /// `Intrinsics.checkNotNull(Object)`.
    CheckNotNull,
    /// `Intrinsics.checkNotNull(Object, String)`.
    CheckNotNullMessage,
    /// `Intrinsics.throwUninitializedPropertyAccessException(String)`.
    ThrowUninitializedProperty,
    /// `Intrinsics.areEqual(Object, Object)`.
    AreEqual,
    /// The IEEE `Intrinsics.areEqual` overloads on `Double?` and `Float?`.
    AreEqualIeee,
    /// `Intrinsics.stringPlus(String, Object)`.
    StringPlus,
    /// `Intrinsics.compare(II)` and `(JJ)`.
    Compare,
    /// `kotlin.Unit` (the type and its `INSTANCE` field).
    Unit,
    /// The `kotlin.jvm.functions.FunctionN` interfaces (and the `kotlin.Function` marker).
    FunctionFamily,
    /// `kotlin.jvm.internal.Lambda`, the base of class lambdas before language version 2.0.
    Lambda,
    /// The `kotlin.jvm.internal.Ref` boxes of captured `var`s.
    RefBoxes,
    /// `kotlin.jvm.internal.DefaultConstructorMarker`.
    DefaultConstructorMarker,
    /// `kotlin.coroutines.Continuation`.
    Continuation,
    /// `kotlin.coroutines.jvm.internal.BaseContinuationImpl`, the root of the state-machine
    /// bases.
    BaseContinuationImpl,
    /// `kotlin.coroutines.jvm.internal.ContinuationImpl`.
    ContinuationImpl,
    /// `kotlin.coroutines.jvm.internal.SuspendLambda`.
    SuspendLambda,
    /// `kotlin.coroutines.jvm.internal.RestrictedContinuationImpl`.
    RestrictedContinuationImpl,
    /// `kotlin.coroutines.jvm.internal.RestrictedSuspendLambda`.
    RestrictedSuspendLambda,
    /// `kotlin.coroutines.intrinsics.CoroutineSingletons` (the type and its
    /// `COROUTINE_SUSPENDED` field).
    CoroutineSingletons,
    /// `IntrinsicsKt.getCOROUTINE_SUSPENDED()`.
    GetCoroutineSuspended,
    /// `ResultKt.throwOnFailure(Object)`.
    ThrowOnFailure,
    /// `Boxing.box*`.
    Boxing,
    /// `SpillingKt.nullOutSpilledVariable(Object)`.
    NullOutSpilledVariable,
    /// The `kotlin.coroutines.jvm.internal.DebugMetadata` annotation type.
    DebugMetadata,
    /// The function- and property-reference bases (`FunctionReferenceImpl`,
    /// `AdaptedFunctionReference`, `FunInterfaceConstructorReference`,
    /// `PropertyReference*Impl`).
    FunctionReferenceImpl,
    /// `androidx.compose.runtime.Composer`.
    Composer,
    /// `Composer.startRestartGroup(I)`.
    StartRestartGroup,
    /// `Composer.endRestartGroup()`.
    EndRestartGroup,
    /// `ScopeUpdateScope.updateScope(Function2)`.
    UpdateScope,
    /// `Composer.getSkipping()`.
    GetSkipping,
    /// `Composer.skipToGroupEnd()`.
    SkipToGroupEnd,
    /// `Composer.changed(P)`, one per primitive and `Object`.
    Changed,
    /// `Composer.changedInstance(Object)`.
    ChangedInstance,
    /// `ComposerKt.isTraceInProgress()`.
    IsTraceInProgress,
    /// `ComposerKt.traceEventStart(IIILjava/lang/String;)`.
    TraceEventStart,
    /// `ComposerKt.traceEventEnd()`.
    TraceEventEnd,
    /// `Composer.startDefaults()`.
    StartDefaults,
    /// `Composer.endDefaults()`.
    EndDefaults,
    /// `Composer.getDefaultsInvalid()`.
    GetDefaultsInvalid,
    /// `Composer.rememberedValue()`.
    RememberedValue,
    /// `Composer.updateRememberedValue(Object)`.
    UpdateRememberedValue,
    /// `Composer.Companion.getEmpty()`.
    GetEmpty,
    /// `Composer.startReplaceGroup(I)` (or `startReplaceableGroup`).
    StartReplaceGroup,
    /// `Composer.endReplaceGroup()` (or `endReplaceableGroup`).
    EndReplaceGroup,
    /// `Composer.startMovableGroup(ILjava/lang/Object;)`.
    StartMovableGroup,
    /// `Composer.endMovableGroup()`.
    EndMovableGroup,
    /// `Composer.joinKey(Object, Object)`.
    JoinKey,
    /// `Composer.consume(Landroidx/compose/runtime/CompositionLocal;)Ljava/lang/Object;`.
    Consume,
    /// `RecomposeScopeImplKt.updateChangedFlags(I)`.
    UpdateChangedFlags,
    /// `ComposableLambdaKt.rememberComposableLambda`.
    RememberComposableLambda,
    /// `ComposableLambdaKt.composableLambda`.
    ComposableLambda,
    /// `ComposableLambdaKt.composableLambdaInstance`.
    ComposableLambdaInstance,
    /// `Intrinsics.reifiedOperationMarker(ILjava/lang/String;)`.
    ReifiedOperationMarker,
}

use RuntimeRole as R;

impl RuntimeRole {
    /// Every role, in report order.
    pub const ALL: &'static [Self] = &[
        R::CheckNotNullParameter,
        R::CheckParameterIsNotNull,
        R::CheckNotNullExpressionValue,
        R::CheckExpressionValueIsNotNull,
        R::CheckNotNull,
        R::CheckNotNullMessage,
        R::ThrowUninitializedProperty,
        R::AreEqual,
        R::AreEqualIeee,
        R::StringPlus,
        R::Compare,
        R::Unit,
        R::FunctionFamily,
        R::Lambda,
        R::RefBoxes,
        R::DefaultConstructorMarker,
        R::Continuation,
        R::BaseContinuationImpl,
        R::ContinuationImpl,
        R::SuspendLambda,
        R::RestrictedContinuationImpl,
        R::RestrictedSuspendLambda,
        R::CoroutineSingletons,
        R::GetCoroutineSuspended,
        R::ThrowOnFailure,
        R::Boxing,
        R::NullOutSpilledVariable,
        R::DebugMetadata,
        R::FunctionReferenceImpl,
        R::Composer,
        R::StartRestartGroup,
        R::EndRestartGroup,
        R::UpdateScope,
        R::GetSkipping,
        R::SkipToGroupEnd,
        R::Changed,
        R::ChangedInstance,
        R::IsTraceInProgress,
        R::TraceEventStart,
        R::TraceEventEnd,
        R::StartDefaults,
        R::EndDefaults,
        R::GetDefaultsInvalid,
        R::RememberedValue,
        R::UpdateRememberedValue,
        R::GetEmpty,
        R::StartReplaceGroup,
        R::EndReplaceGroup,
        R::StartMovableGroup,
        R::EndMovableGroup,
        R::JoinKey,
        R::Consume,
        R::UpdateChangedFlags,
        R::RememberComposableLambda,
        R::ComposableLambda,
        R::ComposableLambdaInstance,
        R::ReifiedOperationMarker,
    ];

    /// The role's report key: its runtime name (`checkNotNullParameter`, `areEqual (IEEE)`,
    /// `Boxing.box*`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            R::CheckNotNullParameter => "checkNotNullParameter",
            R::CheckParameterIsNotNull => "checkParameterIsNotNull",
            R::CheckNotNullExpressionValue => "checkNotNullExpressionValue",
            R::CheckExpressionValueIsNotNull => "checkExpressionValueIsNotNull",
            R::CheckNotNull => "checkNotNull(Object)",
            R::CheckNotNullMessage => "checkNotNull(Object, String)",
            R::ThrowUninitializedProperty => "throwUninitializedPropertyAccessException",
            R::AreEqual => "areEqual",
            R::AreEqualIeee => "areEqual (IEEE)",
            R::StringPlus => "stringPlus",
            R::Compare => "compare",
            R::Unit => "Unit",
            R::FunctionFamily => "Function family",
            R::Lambda => "Lambda",
            R::RefBoxes => "Ref boxes",
            R::DefaultConstructorMarker => "DefaultConstructorMarker",
            R::Continuation => "Continuation",
            R::BaseContinuationImpl => "BaseContinuationImpl",
            R::ContinuationImpl => "ContinuationImpl",
            R::SuspendLambda => "SuspendLambda",
            R::RestrictedContinuationImpl => "RestrictedContinuationImpl",
            R::RestrictedSuspendLambda => "RestrictedSuspendLambda",
            R::CoroutineSingletons => "CoroutineSingletons",
            R::GetCoroutineSuspended => "getCOROUTINE_SUSPENDED",
            R::ThrowOnFailure => "throwOnFailure",
            R::Boxing => "Boxing.box*",
            R::NullOutSpilledVariable => "nullOutSpilledVariable",
            R::DebugMetadata => "DebugMetadata",
            R::FunctionReferenceImpl => "FunctionReferenceImpl",
            R::Composer => "Composer",
            R::StartRestartGroup => "startRestartGroup",
            R::EndRestartGroup => "endRestartGroup",
            R::UpdateScope => "updateScope",
            R::GetSkipping => "getSkipping",
            R::SkipToGroupEnd => "skipToGroupEnd",
            R::Changed => "changed",
            R::ChangedInstance => "changedInstance",
            R::IsTraceInProgress => "isTraceInProgress",
            R::TraceEventStart => "traceEventStart",
            R::TraceEventEnd => "traceEventEnd",
            R::StartDefaults => "startDefaults",
            R::EndDefaults => "endDefaults",
            R::GetDefaultsInvalid => "getDefaultsInvalid",
            R::RememberedValue => "rememberedValue",
            R::UpdateRememberedValue => "updateRememberedValue",
            R::GetEmpty => "getEmpty",
            R::StartReplaceGroup => "startReplaceGroup",
            R::EndReplaceGroup => "endReplaceGroup",
            R::StartMovableGroup => "startMovableGroup",
            R::EndMovableGroup => "endMovableGroup",
            R::JoinKey => "joinKey",
            R::Consume => "consume",
            R::UpdateChangedFlags => "updateChangedFlags",
            R::RememberComposableLambda => "rememberComposableLambda",
            R::ComposableLambda => "composableLambda",
            R::ComposableLambdaInstance => "composableLambdaInstance",
            R::ReifiedOperationMarker => "reifiedOperationMarker",
        }
    }

    /// The role by its report key.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|r| r.name() == name)
    }

    /// Whether the role is one of Compose's (`docs/KOTLIN.md` §2.2: resolved by name under
    /// `androidx.compose.runtime.*`).
    #[must_use]
    pub fn is_compose(self) -> bool {
        (R::Composer as u8..=R::ComposableLambdaInstance as u8).contains(&(self as u8))
    }

    /// The null-check roles, whose methods `SignaturesBuilder::null_checks` takes
    /// (`docs/KOTLIN.md` §2.3).
    pub const NULL_CHECKS: &'static [Self] = &[
        R::CheckNotNullParameter,
        R::CheckParameterIsNotNull,
        R::CheckNotNullExpressionValue,
        R::CheckExpressionValueIsNotNull,
        R::CheckNotNull,
        R::CheckNotNullMessage,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// A program or referenced member that plays a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoleMember {
    /// A method.
    Method(MethodId),
    /// A field (`Unit.INSTANCE`, `CoroutineSingletons.COROUTINE_SUSPENDED`).
    Field(FieldId),
    /// A class or interface.
    Type(TypeId),
}

/// How a role was resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResolvedBy {
    /// A member the program defines under the runtime name.
    Name,
    /// A reference under the runtime name that no program class defines: no body to read.
    Reference,
    /// The name-free shape of `docs/KOTLIN.md` §2.2's table.
    Shape,
}

impl ResolvedBy {
    /// The report's word for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Reference => "reference",
            Self::Shape => "shape",
        }
    }
}

/// What the map holds for one role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleResolution {
    /// Resolved to these members, in id order (one, or several for a multi-member role:
    /// the IEEE overloads, the `Function` family, the `Ref` boxes, `Boxing.box*`,
    /// `changed`, the state-machine bases).
    Resolved {
        /// The members.
        members: Vec<RoleMember>,
        /// How.
        by: ResolvedBy,
    },
    /// Two or more candidates satisfy the shape: the role resolves to neither.
    Ambiguous(Vec<RoleMember>),
    /// No member plays the role.
    Unresolved,
    /// R8 inlined the role everywhere: no member, its inlined form stands for it.
    Inlined,
}

impl RoleResolution {
    /// The members when resolved, empty otherwise.
    #[must_use]
    pub fn members(&self) -> &[RoleMember] {
        match self {
            Self::Resolved { members, .. } => members,
            _ => &[],
        }
    }

    /// Whether the role is resolved.
    #[must_use]
    pub fn is_resolved(&self) -> bool {
        matches!(self, Self::Resolved { .. })
    }
}

/// One row of the runtime map's report (`docs/KOTLIN.md` §6.2): the role, what it resolved
/// to and its call sites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleReport {
    /// The role's key.
    pub role: &'static str,
    /// The members' descriptors joined with `, `, or `ambiguous`, `unresolved`, `inlined`.
    pub member: String,
    /// `name`, `reference` or `shape` when resolved, else empty.
    pub by: &'static str,
    /// The instruction sites that reference the members (`xrefs`).
    pub call_sites: u64,
}

/// The runtime map: per role, its resolution.
#[derive(Clone, Debug)]
pub struct RuntimeMap {
    roles: Vec<RoleResolution>,
    sites: Vec<u64>,
    method_roles: BTreeMap<MethodId, RuntimeRole>,
    type_roles: BTreeMap<TypeId, RuntimeRole>,
    bases: BTreeSet<TypeId>,
    suspended_field: Option<FieldId>,
    continuation_context_getters: Vec<MethodId>,
    safe_continuation: Option<TypeId>,
    safe_continuation_get_or_throw: Option<MethodId>,
    intercepted: Option<MethodId>,
    probe_coroutine_suspended: Option<MethodId>,
    kotlinx_cancellable: Option<KotlinxCancellable>,
    /// The references that resolve to `intercepted`, `probeCoroutineSuspended` and
    /// `SafeContinuation.getOrThrow` (the role method and its inherited-static aliases, such
    /// as a facade subclass's `Luq/b;->c` for `Luq/c;->c`), sorted.
    intercepted_refs: Vec<MethodId>,
    probe_refs: Vec<MethodId>,
    get_or_throw_refs: Vec<MethodId>,
    /// `Composer.shouldExecute(boolean, int)Z` (Compose 1.8+, including R8-reordered `(int, boolean)Z`), sorted.
    should_execute: Vec<MethodId>,
    /// `kotlin.enums.EnumEntries` interface type (by name/reference or R8 shape), if present.
    enum_entries_ty: Option<TypeId>,
    /// `kotlin.enums.EnumEntriesKt.enumEntries([Ljava/lang/Enum;)L<EnumEntries>;` (by name/reference or R8 shape), if present.
    enum_entries_fn: Option<MethodId>,
}

/// The kotlinx `suspendCancellableCoroutine` roles (`docs/KOTLIN.md` §4.2 K4-8 row), resolved
/// together or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KotlinxCancellable {
    /// `kotlinx.coroutines.CancellableContinuationImpl`.
    pub impl_ty: TypeId,
    /// `CancellableContinuationImpl.<init>(Continuation, int)`.
    pub ctor: MethodId,
    /// `CancellableContinuationImpl.initCancellability()V`.
    pub init_cancellability: MethodId,
    /// `CancellableContinuationImpl.getResult()Ljava/lang/Object;`.
    pub get_result: MethodId,
    /// The `kotlinx.coroutines.CancellableContinuation` interface.
    pub iface: TypeId,
}

impl Default for RuntimeMap {
    fn default() -> Self {
        Self {
            roles: vec![RoleResolution::Unresolved; RuntimeRole::ALL.len()],
            sites: vec![0; RuntimeRole::ALL.len()],
            method_roles: BTreeMap::new(),
            type_roles: BTreeMap::new(),
            bases: BTreeSet::new(),
            suspended_field: None,
            continuation_context_getters: Vec::new(),
            safe_continuation: None,
            safe_continuation_get_or_throw: None,
            intercepted: None,
            probe_coroutine_suspended: None,
            kotlinx_cancellable: None,
            intercepted_refs: Vec::new(),
            probe_refs: Vec::new(),
            get_or_throw_refs: Vec::new(),
            should_execute: Vec::new(),
            enum_entries_ty: None,
            enum_entries_fn: None,
        }
    }
}

impl RuntimeMap {
    /// The resolution of `role`.
    #[must_use]
    pub fn get(&self, role: RuntimeRole) -> &RoleResolution {
        self.roles
            .get(role.index())
            .unwrap_or(&RoleResolution::Unresolved)
    }

    /// The methods of `role`, empty unless it is resolved.
    #[must_use]
    pub fn methods(&self, role: RuntimeRole) -> Vec<MethodId> {
        self.get(role)
            .members()
            .iter()
            .filter_map(|m| match m {
                RoleMember::Method(m) => Some(*m),
                _ => None,
            })
            .collect()
    }

    /// The types of `role`, empty unless it is resolved.
    #[must_use]
    pub fn types(&self, role: RuntimeRole) -> Vec<TypeId> {
        self.get(role)
            .members()
            .iter()
            .filter_map(|m| match m {
                RoleMember::Type(t) => Some(*t),
                _ => None,
            })
            .collect()
    }

    /// The fields of `role`, empty unless it is resolved.
    #[must_use]
    pub fn fields(&self, role: RuntimeRole) -> Vec<FieldId> {
        self.get(role)
            .members()
            .iter()
            .filter_map(|m| match m {
                RoleMember::Field(f) => Some(*f),
                _ => None,
            })
            .collect()
    }

    /// The role method `m` plays, if any.
    #[must_use]
    pub fn role_of_method(&self, m: MethodId) -> Option<RuntimeRole> {
        self.method_roles.get(&m).copied()
    }

    /// The role type `t` plays, if any (for the bases, the most specific one).
    #[must_use]
    pub fn role_of_type(&self, t: TypeId) -> Option<RuntimeRole> {
        self.type_roles.get(&t).copied()
    }

    /// Whether `m` plays `role`.
    #[must_use]
    pub fn is(&self, m: MethodId, role: RuntimeRole) -> bool {
        self.role_of_method(m) == Some(role)
    }

    /// The methods of the null-check roles, sorted: `SignaturesBuilder::null_checks`'s input
    /// (`docs/KOTLIN.md` §2.3).
    #[must_use]
    pub fn null_checks(&self) -> Vec<MethodId> {
        let mut out: Vec<MethodId> = RuntimeRole::NULL_CHECKS
            .iter()
            .flat_map(|r| self.methods(*r))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The instruction sites that reference `role`'s members.
    #[must_use]
    pub fn call_sites(&self, role: RuntimeRole) -> u64 {
        self.sites.get(role.index()).copied().unwrap_or(0)
    }

    /// The state-machine bases (`docs/KOTLIN.md` §2.2): the types of the
    /// `BaseContinuationImpl`, `ContinuationImpl`, `SuspendLambda` and `Restricted*` roles,
    /// closed under program subclassing (the abstract program subclasses of a base are
    /// bases).
    #[must_use]
    pub fn machine_bases(&self) -> &BTreeSet<TypeId> {
        &self.bases
    }

    /// `CoroutineSingletons.COROUTINE_SUSPENDED`, the field whose `sget` stands for
    /// `getCOROUTINE_SUSPENDED()` when R8 inlined it.
    #[must_use]
    pub fn coroutine_suspended_field(&self) -> Option<FieldId> {
        self.suspended_field
    }

    /// The `Continuation.getContext()` method(s) (on `Continuation` and its state-machine bases),
    /// used to recognise `coroutineContext` (`docs/KOTLIN.md` §4.2 (E7)).
    #[must_use]
    pub fn continuation_context_getters(&self) -> &[MethodId] {
        &self.continuation_context_getters
    }

    /// Whether `m` is `Continuation.getContext()` (or a base override of it).
    #[must_use]
    pub fn is_continuation_context_getter(&self, m: MethodId) -> bool {
        self.continuation_context_getters.binary_search(&m).is_ok()
    }

    /// `kotlin.coroutines.SafeContinuation`, resolved by name/reference or by shape
    /// (`docs/KOTLIN.md` §4.2 `suspendCoroutine`).
    #[must_use]
    pub fn safe_continuation(&self) -> Option<TypeId> {
        self.safe_continuation
    }

    /// `SafeContinuation.getOrThrow()Ljava/lang/Object;`, `None` when absent or inlined by R8.
    #[must_use]
    pub fn safe_continuation_get_or_throw(&self) -> Option<MethodId> {
        self.safe_continuation_get_or_throw
    }

    /// `IntrinsicsKt.intercepted(Continuation)Continuation`, `None` when absent or inlined by R8.
    #[must_use]
    pub fn intercepted(&self) -> Option<MethodId> {
        self.intercepted
    }

    /// `DebugProbesKt.probeCoroutineSuspended(Continuation)V`, `None` when absent or removed by R8.
    #[must_use]
    pub fn probe_coroutine_suspended(&self) -> Option<MethodId> {
        self.probe_coroutine_suspended
    }

    /// The kotlinx `CancellableContinuationImpl` roles of the `suspendCancellableCoroutine`
    /// row, resolved by name or reference, else by shape when R8 renamed them
    /// (`k4-builders-design.md` §5); `None` when any of them does not resolve, so the row
    /// refuses.
    #[must_use]
    pub fn kotlinx_cancellable(&self) -> Option<KotlinxCancellable> {
        self.kotlinx_cancellable
    }

    /// Whether the call target `m` is `intercepted`: the role method or a reference that
    /// resolves to it as a static call through the superclass chain (R8 calls the facade
    /// subclass's inherited static).
    #[must_use]
    pub fn is_intercepted(&self, m: MethodId) -> bool {
        self.intercepted_refs.binary_search(&m).is_ok()
    }

    /// Whether the call target `m` is `probeCoroutineSuspended` (the role method or an
    /// inherited-static reference to it).
    #[must_use]
    pub fn is_probe_coroutine_suspended(&self, m: MethodId) -> bool {
        self.probe_refs.binary_search(&m).is_ok()
    }

    /// The references [`is_probe_coroutine_suspended`](Self::is_probe_coroutine_suspended)
    /// accepts, sorted (empty when the role does not resolve).
    #[must_use]
    pub fn probe_refs(&self) -> &[MethodId] {
        &self.probe_refs
    }

    /// Whether the call target `m` is `SafeContinuation.getOrThrow` (the role method or a
    /// reference that resolves to it).
    #[must_use]
    pub fn is_safe_continuation_get_or_throw(&self, m: MethodId) -> bool {
        self.get_or_throw_refs.binary_search(&m).is_ok()
    }

    /// `Composer.shouldExecute(boolean, int)Z` (Compose 1.8+, including R8-reordered `(int, boolean)Z`),
    /// sorted.
    #[must_use]
    pub fn should_execute(&self) -> &[MethodId] {
        &self.should_execute
    }

    /// `kotlin.enums.EnumEntries` interface type (by name/reference or R8 shape), if present.
    #[must_use]
    pub fn enum_entries_type(&self) -> Option<TypeId> {
        self.enum_entries_ty
    }

    /// `kotlin.enums.EnumEntriesKt.enumEntries([Ljava/lang/Enum;)Lkotlin/enums/EnumEntries;`
    /// (by name/reference or R8 shape), if present.
    #[must_use]
    pub fn enum_entries_fn(&self) -> Option<MethodId> {
        self.enum_entries_fn
    }

    /// The report rows, in [`RuntimeRole::ALL`] order.
    #[must_use]
    pub fn report(&self, program: &Program<'_>) -> Vec<RoleReport> {
        RuntimeRole::ALL
            .iter()
            .map(|&role| {
                let (member, by) = match self.get(role) {
                    RoleResolution::Resolved { members, by } => (
                        members
                            .iter()
                            .map(|m| member_desc(program, *m))
                            .collect::<Vec<_>>()
                            .join(", "),
                        by.name(),
                    ),
                    RoleResolution::Ambiguous(_) => ("ambiguous".to_owned(), ""),
                    RoleResolution::Unresolved => ("unresolved".to_owned(), ""),
                    RoleResolution::Inlined => ("inlined".to_owned(), ""),
                };
                RoleReport {
                    role: role.name(),
                    member,
                    by,
                    call_sites: self.call_sites(role),
                }
            })
            .collect()
    }

    fn set(&mut self, role: RuntimeRole, r: RoleResolution) {
        if let Some(slot) = self.roles.get_mut(role.index()) {
            *slot = r;
        }
    }
}

/// The descriptor of a member, for the report.
#[must_use]
pub fn member_desc(program: &Program<'_>, m: RoleMember) -> String {
    let s = program.symbols();
    match m {
        RoleMember::Method(m) => s.method_descriptor(m),
        RoleMember::Field(f) => s.field_descriptor(f),
        RoleMember::Type(t) => s.type_desc(t).to_owned(),
    }
}

// ---------------------------------------------------------------------------------------
// Names.

const INTRINSICS: &str = "Lkotlin/jvm/internal/Intrinsics;";
const OBJ: &str = "Ljava/lang/Object;";
const STR: &str = "Ljava/lang/String;";
const COMPOSER: &str = "Landroidx/compose/runtime/Composer;";
const COMPOSER_KT: &str = "Landroidx/compose/runtime/ComposerKt;";
const LAMBDA_KT: &str = "Landroidx/compose/runtime/internal/ComposableLambdaKt;";

/// One runtime name a role is resolved by.
#[derive(Clone, Copy)]
enum NameSpec {
    Method(&'static str, &'static str, &'static str),
    Field(&'static str, &'static str, &'static str),
    Type(&'static str),
}

use NameSpec::{Field as F, Method as M, Type as T};

/// The boxes of the `Boxing.box*` role, `(primitive, box class, method)`.
const BOXES: &[(&str, &str, &str)] = &[
    ("Z", "Ljava/lang/Boolean;", "boxBoolean"),
    ("B", "Ljava/lang/Byte;", "boxByte"),
    ("C", "Ljava/lang/Character;", "boxChar"),
    ("S", "Ljava/lang/Short;", "boxShort"),
    ("I", "Ljava/lang/Integer;", "boxInt"),
    ("J", "Ljava/lang/Long;", "boxLong"),
    ("F", "Ljava/lang/Float;", "boxFloat"),
    ("D", "Ljava/lang/Double;", "boxDouble"),
];

/// The runtime names of `role` (a role with several members lists each).
fn names(role: RuntimeRole) -> Vec<NameSpec> {
    let i = INTRINSICS;
    let oo_v = "(Ljava/lang/Object;Ljava/lang/String;)V";
    match role {
        R::CheckNotNullParameter => vec![M(i, "checkNotNullParameter", oo_v)],
        R::CheckParameterIsNotNull => vec![M(i, "checkParameterIsNotNull", oo_v)],
        R::CheckNotNullExpressionValue => vec![M(i, "checkNotNullExpressionValue", oo_v)],
        R::CheckExpressionValueIsNotNull => vec![M(i, "checkExpressionValueIsNotNull", oo_v)],
        R::CheckNotNull => vec![M(i, "checkNotNull", "(Ljava/lang/Object;)V")],
        R::CheckNotNullMessage => vec![M(i, "checkNotNull", oo_v)],
        R::ThrowUninitializedProperty => vec![M(
            i,
            "throwUninitializedPropertyAccessException",
            "(Ljava/lang/String;)V",
        )],
        R::AreEqual => vec![M(i, "areEqual", "(Ljava/lang/Object;Ljava/lang/Object;)Z")],
        R::AreEqualIeee => vec![
            M(i, "areEqual", "(Ljava/lang/Double;Ljava/lang/Double;)Z"),
            M(i, "areEqual", "(Ljava/lang/Double;D)Z"),
            M(i, "areEqual", "(DLjava/lang/Double;)Z"),
            M(i, "areEqual", "(Ljava/lang/Float;Ljava/lang/Float;)Z"),
            M(i, "areEqual", "(Ljava/lang/Float;F)Z"),
            M(i, "areEqual", "(FLjava/lang/Float;)Z"),
        ],
        R::StringPlus => vec![M(
            i,
            "stringPlus",
            "(Ljava/lang/String;Ljava/lang/Object;)Ljava/lang/String;",
        )],
        R::Compare => vec![M(i, "compare", "(II)I"), M(i, "compare", "(JJ)I")],
        R::Unit => vec![
            T("Lkotlin/Unit;"),
            F("Lkotlin/Unit;", "INSTANCE", "Lkotlin/Unit;"),
        ],
        R::FunctionFamily => {
            let mut v = vec![T("Lkotlin/Function;")];
            v.extend(FUNCTIONS.iter().map(|d| T(d)));
            v
        }
        R::Lambda => vec![T("Lkotlin/jvm/internal/Lambda;")],
        R::RefBoxes => REFS.iter().map(|d| T(d)).collect(),
        R::DefaultConstructorMarker => vec![T("Lkotlin/jvm/internal/DefaultConstructorMarker;")],
        R::Continuation => vec![T("Lkotlin/coroutines/Continuation;")],
        R::BaseContinuationImpl => vec![T("Lkotlin/coroutines/jvm/internal/BaseContinuationImpl;")],
        R::ContinuationImpl => vec![T("Lkotlin/coroutines/jvm/internal/ContinuationImpl;")],
        R::SuspendLambda => vec![T("Lkotlin/coroutines/jvm/internal/SuspendLambda;")],
        R::RestrictedContinuationImpl => vec![T(
            "Lkotlin/coroutines/jvm/internal/RestrictedContinuationImpl;",
        )],
        R::RestrictedSuspendLambda => {
            vec![T(
                "Lkotlin/coroutines/jvm/internal/RestrictedSuspendLambda;",
            )]
        }
        R::CoroutineSingletons => vec![
            T("Lkotlin/coroutines/intrinsics/CoroutineSingletons;"),
            F(
                "Lkotlin/coroutines/intrinsics/CoroutineSingletons;",
                "COROUTINE_SUSPENDED",
                "Lkotlin/coroutines/intrinsics/CoroutineSingletons;",
            ),
        ],
        R::GetCoroutineSuspended => vec![M(
            "Lkotlin/coroutines/intrinsics/IntrinsicsKt;",
            "getCOROUTINE_SUSPENDED",
            "()Ljava/lang/Object;",
        )],
        R::ThrowOnFailure => vec![M(
            "Lkotlin/ResultKt;",
            "throwOnFailure",
            "(Ljava/lang/Object;)V",
        )],
        R::Boxing => BOXES
            .iter()
            .map(|(_, _, name)| {
                M(
                    "Lkotlin/coroutines/jvm/internal/Boxing;",
                    name,
                    BOX_DESCS.get(name),
                )
            })
            .collect(),
        R::NullOutSpilledVariable => vec![M(
            "Lkotlin/coroutines/jvm/internal/SpillingKt;",
            "nullOutSpilledVariable",
            "(Ljava/lang/Object;)Ljava/lang/Object;",
        )],
        R::DebugMetadata => vec![T("Lkotlin/coroutines/jvm/internal/DebugMetadata;")],
        R::FunctionReferenceImpl => REFERENCES.iter().map(|d| T(d)).collect(),
        R::Composer => vec![T(COMPOSER)],
        R::StartRestartGroup => vec![M(
            COMPOSER,
            "startRestartGroup",
            "(I)Landroidx/compose/runtime/Composer;",
        )],
        R::EndRestartGroup => vec![M(
            COMPOSER,
            "endRestartGroup",
            "()Landroidx/compose/runtime/ScopeUpdateScope;",
        )],
        R::UpdateScope => vec![M(
            "Landroidx/compose/runtime/ScopeUpdateScope;",
            "updateScope",
            "(Lkotlin/jvm/functions/Function2;)V",
        )],
        R::GetSkipping => vec![M(COMPOSER, "getSkipping", "()Z")],
        R::SkipToGroupEnd => vec![M(COMPOSER, "skipToGroupEnd", "()V")],
        R::Changed => ["Z", "C", "B", "S", "I", "F", "J", "D", OBJ]
            .iter()
            .map(|p| M(COMPOSER, "changed", CHANGED_DESCS.get(p)))
            .collect(),
        R::ChangedInstance => vec![M(COMPOSER, "changedInstance", "(Ljava/lang/Object;)Z")],
        R::IsTraceInProgress => vec![M(COMPOSER_KT, "isTraceInProgress", "()Z")],
        R::TraceEventStart => vec![M(
            COMPOSER_KT,
            "traceEventStart",
            "(IIILjava/lang/String;)V",
        )],
        R::TraceEventEnd => vec![M(COMPOSER_KT, "traceEventEnd", "()V")],
        R::StartDefaults => vec![M(COMPOSER, "startDefaults", "()V")],
        R::EndDefaults => vec![M(COMPOSER, "endDefaults", "()V")],
        R::GetDefaultsInvalid => vec![M(COMPOSER, "getDefaultsInvalid", "()Z")],
        R::RememberedValue => vec![M(COMPOSER, "rememberedValue", "()Ljava/lang/Object;")],
        R::UpdateRememberedValue => {
            vec![M(
                COMPOSER,
                "updateRememberedValue",
                "(Ljava/lang/Object;)V",
            )]
        }
        R::GetEmpty => vec![M(
            "Landroidx/compose/runtime/Composer$Companion;",
            "getEmpty",
            "()Ljava/lang/Object;",
        )],
        R::StartReplaceGroup => vec![
            M(COMPOSER, "startReplaceGroup", "(I)V"),
            M(COMPOSER, "startReplaceableGroup", "(I)V"),
        ],
        R::EndReplaceGroup => vec![
            M(COMPOSER, "endReplaceGroup", "()V"),
            M(COMPOSER, "endReplaceableGroup", "()V"),
        ],
        R::StartMovableGroup => vec![M(COMPOSER, "startMovableGroup", "(ILjava/lang/Object;)V")],
        R::EndMovableGroup => vec![M(COMPOSER, "endMovableGroup", "()V")],
        R::JoinKey => vec![M(
            COMPOSER,
            "joinKey",
            "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        )],
        R::Consume => vec![M(
            COMPOSER,
            "consume",
            "(Landroidx/compose/runtime/CompositionLocal;)Ljava/lang/Object;",
        )],
        R::UpdateChangedFlags => vec![M(
            "Landroidx/compose/runtime/RecomposeScopeImplKt;",
            "updateChangedFlags",
            "(I)I",
        )],
        R::RememberComposableLambda => vec![M(
            LAMBDA_KT,
            "rememberComposableLambda",
            "(IZLjava/lang/Object;Landroidx/compose/runtime/Composer;I)Landroidx/compose/runtime/internal/ComposableLambda;",
        )],
        R::ComposableLambda => vec![M(
            LAMBDA_KT,
            "composableLambda",
            "(Landroidx/compose/runtime/Composer;IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;",
        )],
        R::ComposableLambdaInstance => vec![M(
            LAMBDA_KT,
            "composableLambdaInstance",
            "(IZLjava/lang/Object;)Landroidx/compose/runtime/internal/ComposableLambda;",
        )],
        R::ReifiedOperationMarker => vec![M(i, "reifiedOperationMarker", "(ILjava/lang/String;)V")],
    }
}

/// `kotlin.jvm.functions.Function0` to `Function22` and `FunctionN`.
const FUNCTIONS: &[&str] = &[
    "Lkotlin/jvm/functions/Function0;",
    "Lkotlin/jvm/functions/Function1;",
    "Lkotlin/jvm/functions/Function2;",
    "Lkotlin/jvm/functions/Function3;",
    "Lkotlin/jvm/functions/Function4;",
    "Lkotlin/jvm/functions/Function5;",
    "Lkotlin/jvm/functions/Function6;",
    "Lkotlin/jvm/functions/Function7;",
    "Lkotlin/jvm/functions/Function8;",
    "Lkotlin/jvm/functions/Function9;",
    "Lkotlin/jvm/functions/Function10;",
    "Lkotlin/jvm/functions/Function11;",
    "Lkotlin/jvm/functions/Function12;",
    "Lkotlin/jvm/functions/Function13;",
    "Lkotlin/jvm/functions/Function14;",
    "Lkotlin/jvm/functions/Function15;",
    "Lkotlin/jvm/functions/Function16;",
    "Lkotlin/jvm/functions/Function17;",
    "Lkotlin/jvm/functions/Function18;",
    "Lkotlin/jvm/functions/Function19;",
    "Lkotlin/jvm/functions/Function20;",
    "Lkotlin/jvm/functions/Function21;",
    "Lkotlin/jvm/functions/Function22;",
    "Lkotlin/jvm/functions/FunctionN;",
];

const REFS: &[&str] = &[
    "Lkotlin/jvm/internal/Ref$BooleanRef;",
    "Lkotlin/jvm/internal/Ref$ByteRef;",
    "Lkotlin/jvm/internal/Ref$CharRef;",
    "Lkotlin/jvm/internal/Ref$ShortRef;",
    "Lkotlin/jvm/internal/Ref$IntRef;",
    "Lkotlin/jvm/internal/Ref$LongRef;",
    "Lkotlin/jvm/internal/Ref$FloatRef;",
    "Lkotlin/jvm/internal/Ref$DoubleRef;",
    "Lkotlin/jvm/internal/Ref$ObjectRef;",
];

const REFERENCES: &[&str] = &[
    "Lkotlin/jvm/internal/FunctionReferenceImpl;",
    "Lkotlin/jvm/internal/AdaptedFunctionReference;",
    "Lkotlin/jvm/internal/FunInterfaceConstructorReference;",
    "Lkotlin/jvm/internal/PropertyReference0Impl;",
    "Lkotlin/jvm/internal/PropertyReference1Impl;",
    "Lkotlin/jvm/internal/PropertyReference2Impl;",
    "Lkotlin/jvm/internal/MutablePropertyReference0Impl;",
    "Lkotlin/jvm/internal/MutablePropertyReference1Impl;",
    "Lkotlin/jvm/internal/MutablePropertyReference2Impl;",
];

/// `Boxing.box*` descriptors by method name.
struct DescTable(&'static [(&'static str, &'static str)]);

impl DescTable {
    fn get(&self, key: &str) -> &'static str {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map_or("", |(_, v)| *v)
    }
}

const BOX_DESCS: DescTable = DescTable(&[
    ("boxBoolean", "(Z)Ljava/lang/Boolean;"),
    ("boxByte", "(B)Ljava/lang/Byte;"),
    ("boxChar", "(C)Ljava/lang/Character;"),
    ("boxShort", "(S)Ljava/lang/Short;"),
    ("boxInt", "(I)Ljava/lang/Integer;"),
    ("boxLong", "(J)Ljava/lang/Long;"),
    ("boxFloat", "(F)Ljava/lang/Float;"),
    ("boxDouble", "(D)Ljava/lang/Double;"),
]);

const CHANGED_DESCS: DescTable = DescTable(&[
    ("Z", "(Z)Z"),
    ("C", "(C)Z"),
    ("B", "(B)Z"),
    ("S", "(S)Z"),
    ("I", "(I)Z"),
    ("F", "(F)Z"),
    ("J", "(J)Z"),
    ("D", "(D)Z"),
    (OBJ, "(Ljava/lang/Object;)Z"),
]);

/// Resolves `spec` by name: the member when the program defines it, or references it and no
/// program class defines its class.
fn lookup(
    program: &Program<'_>,
    lib: &LibraryMetadata,
    spec: NameSpec,
) -> Option<(RoleMember, ResolvedBy)> {
    let s = program.symbols();
    let by = |ty: TypeId| {
        if program.is_defined(ty) {
            ResolvedBy::Name
        } else {
            ResolvedBy::Reference
        }
    };
    match spec {
        NameSpec::Type(d) => {
            let t = s.lookup_type(d)?;
            Some((RoleMember::Type(t), by(t)))
        }
        NameSpec::Method(class, name, desc) => {
            let t = s.lookup_type(class)?;
            let proto = s.lookup_proto_desc(desc)?;
            let m = s.lookup_method(t, name, proto)?;
            if program.is_defined(t) {
                // Defined under the runtime name: the class must define the method.
                program.method_def(m)?;
            } else if lib.declares_class(t) && !lib.declares_method(t, name, desc) {
                return None;
            }
            Some((RoleMember::Method(m), by(t)))
        }
        NameSpec::Field(class, name, desc) => {
            let t = s.lookup_type(class)?;
            let ft = s.lookup_type(desc)?;
            let f = s.lookup_field(t, name, ft)?;
            if program.is_defined(t) {
                program.field_def(f)?;
            } else if lib.declares_class(t) && !lib.declares_field(t, name, desc) {
                return None;
            }
            Some((RoleMember::Field(f), by(t)))
        }
    }
}

/// The role resolved by name, `None` when no runtime name of it is present.
fn by_name(
    program: &Program<'_>,
    lib: &LibraryMetadata,
    role: RuntimeRole,
) -> Option<RoleResolution> {
    let mut members = Vec::new();
    let mut how = ResolvedBy::Reference;
    for spec in names(role) {
        if let Some((m, by)) = lookup(program, lib, spec) {
            members.push(m);
            if by == ResolvedBy::Name {
                how = ResolvedBy::Name;
            }
        }
    }
    // A type-and-field role needs its type; a field alone does not resolve it.
    if !members.iter().any(|m| !matches!(m, RoleMember::Field(_))) {
        return None;
    }
    members.sort_unstable();
    members.dedup();
    Some(RoleResolution::Resolved { members, by: how })
}

// ---------------------------------------------------------------------------------------
// Shapes.

/// Compact per-method summary cached by [`Cx`] so repeated `reach` traversals do not re-walk
/// cached `MethodIr`s or allocate `String`s.
#[derive(Clone, Default)]
struct MethodSummary {
    strings: Vec<StringId>,
    news: Vec<TypeId>,
    calls: Vec<(InvokeKind, MethodId)>,
    throws: bool,
}

/// Maximum number of cached method summaries in [`Cx`].
const MAX_SUMMARIES: usize = 1 << 16;

/// Maximum number of methods visited in a single [`Cx::reach`] call.
const MAX_REACH_NODES: usize = 64;

/// Pre-filtered structural candidates collected in a single parallel sweep over
/// `program.classes()` (merged in `ClassId` order), replacing 11 separate full-program
/// class/method scans in [`resolve`]. Performs zero IR lifting and charges zero fuel.
#[derive(Default)]
struct ProgramScan {
    /// Static methods with code grouped by prototype (for `Cx::statics`).
    statics: HashMap<ProtoId, Vec<MethodId>>,
    /// Empty interfaces (`function_family` candidates).
    empty_interfaces: Vec<ClassId>,
    /// Abstract non-interface classes matching `Lambda`'s field/ctor/getter shape.
    lambda_cands: Vec<ClassId>,
    /// `(field_ty, class_ty)` pairs matching `Ref$*Ref`'s structural shape.
    ref_boxes: Vec<(TypeId, TypeId)>,
    /// Synthetic `<init>` uses of trailing parameter types (`default_marker` input):
    /// `(param_ty, class_id, is_sole_param, after_int, after_int_non_leading_int)`.
    marker_uses: Vec<(TypeId, ClassId, bool, bool, bool)>,
    /// Two-method interfaces (`continuation` candidates).
    two_method_interfaces: Vec<ClassId>,
    /// Annotation classes (`debug_metadata` candidates).
    annotations: Vec<ClassId>,
    /// Non-interface non-enum classes with a `FunctionReferenceImpl`-shaped constructor.
    function_refs: Vec<TypeId>,
    /// Concrete classes with 1 `<init>`, `>= 1 volatile int`, `>= 2 volatile Object` fields
    /// (`cancellable_by_shape` candidates).
    cancellable_cands: Vec<ClassId>,
    /// Static methods with code whose parameters end in `[X, int+]` (`compose` `by_x` map).
    compose_by_x: BTreeMap<TypeId, Vec<MethodId>>,
    /// Static methods returning a class with `(I, Z, Object, X, I)` (`RememberComposableLambda`).
    factory_remember: Vec<(TypeId, MethodId)>,
    /// Static methods returning a class with `(X, I, Z, Object)` (`ComposableLambda`).
    factory_composable: Vec<(TypeId, MethodId)>,
    /// Static methods returning a class with `(I, Z, Object)` (`ComposableLambdaInstance`).
    factory_instance: Vec<MethodId>,
}

/// Chunk-local accumulator for [`ProgramScan::build`].
#[derive(Default)]
struct ScanChunk {
    statics: Vec<(ProtoId, MethodId)>,
    empty_interfaces: Vec<ClassId>,
    lambda_cands: Vec<ClassId>,
    ref_boxes: Vec<(TypeId, TypeId)>,
    marker_uses: Vec<(TypeId, ClassId, bool, bool, bool)>,
    two_method_interfaces: Vec<ClassId>,
    annotations: Vec<ClassId>,
    function_refs: Vec<TypeId>,
    cancellable_cands: Vec<ClassId>,
    compose_by_x: Vec<(TypeId, MethodId)>,
    factory_remember: Vec<(TypeId, MethodId)>,
    factory_composable: Vec<(TypeId, MethodId)>,
    factory_instance: Vec<MethodId>,
}

impl ProgramScan {
    fn build(program: &Program<'_>) -> Self {
        let s = program.symbols();
        let obj_ty = program.object_type();
        let int_ty = s.lookup_type("I");
        let byte_ty = s.lookup_type("B");
        let short_ty = s.lookup_type("S");
        let bool_ty = s.lookup_type("Z");
        let cls_ty = s.lookup_type("Ljava/lang/Class;");
        let str_ty = s.lookup_type(STR);
        let init_str = s.lookup_string("<init>");
        let to_string_str = s.lookup_string("toString");
        let void_proto = s.lookup_proto_desc("()V");
        let int_zero_proto = s.lookup_proto_desc("()I");
        let int_one_void_proto = s.lookup_proto_desc("(I)V");
        let to_string_proto = s.lookup_proto_desc("()Ljava/lang/String;");

        let classes: Vec<&ClassDef> = program.classes().collect();
        let chunks: Vec<ScanChunk> = classes
            .par_chunks(256)
            .map(|chunk| {
                let mut acc = ScanChunk::default();
                for class in chunk {
                    let is_iface = class.access.is_interface();
                    let is_abstract = class.access.is_abstract();
                    let is_final = class.access.is_final();
                    let is_enum = class.access.is_enum();
                    if class.access.is_annotation() {
                        acc.annotations.push(class.id);
                    }
                    if is_iface {
                        if class.methods.is_empty() && class.fields.is_empty() {
                            acc.empty_interfaces.push(class.id);
                        } else if class.methods.len() == 2 {
                            acc.two_method_interfaces.push(class.id);
                        }
                    }

                    // Single pass over `class.fields` for `ref_boxes`, `lambda`, and `cancellable`.
                    let mut static_field_count = 0usize;
                    let mut inst_field_count = 0usize;
                    let mut first_inst_field: Option<&dexrs_model::FieldDef> = None;
                    let mut vol_int = 0usize;
                    let mut vol_obj = 0usize;
                    for f in &class.fields {
                        if f.is_static {
                            static_field_count += 1;
                        } else {
                            if inst_field_count == 0 {
                                first_inst_field = Some(f);
                            }
                            inst_field_count += 1;
                            if !is_iface && !is_abstract && f.access.is_volatile() {
                                let fty = s.field(f.id).ty;
                                if Some(fty) == int_ty {
                                    vol_int += 1;
                                } else if fty == obj_ty {
                                    vol_obj += 1;
                                }
                            }
                        }
                    }

                    let mut ctor_count = 0usize;
                    let mut single_ctor_int_void = false;
                    let mut has_int_getter = false;
                    let mut ref_box_methods_ok = is_final
                        && !is_iface
                        && class.superclass == Some(obj_ty)
                        && static_field_count == 0
                        && inst_field_count == 1;
                    let mut has_fref_ctor = false;

                    for d in &class.methods {
                        let msym = s.method(d.id);
                        let is_init = init_str == Some(msym.name);
                        if d.access.is_static() {
                            if d.code.is_some() {
                                acc.statics.push((msym.proto, d.id));
                                if let Some(int_t) = int_ty {
                                    if let Some(proto) = s.get_proto(msym.proto) {
                                        let params = &proto.params;
                                        let ints = params
                                            .iter()
                                            .rev()
                                            .take_while(|&&t| t == int_t)
                                            .count();
                                        if ints > 0 && ints < params.len() {
                                            if let Some(&x) = params.get(params.len() - ints - 1) {
                                                if s.is_class(x) {
                                                    acc.compose_by_x.push((x, d.id));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            // Composable-lambda factory patterns (3..=5 params, class return).
                            if let (Some(int_t), Some(bool_t)) = (int_ty, bool_ty) {
                                if let Some(proto) = s.get_proto(msym.proto) {
                                    if s.is_class(proto.ret) {
                                        match *proto.params {
                                            [p0, p1, p2]
                                                if p0 == int_t && p1 == bool_t && p2 == obj_ty =>
                                            {
                                                acc.factory_instance.push(d.id);
                                            }
                                            [comp_ty, p1, p2, p3]
                                                if p1 == int_t && p2 == bool_t && p3 == obj_ty =>
                                            {
                                                acc.factory_composable.push((comp_ty, d.id));
                                            }
                                            [p0, p1, p2, comp_ty, p4]
                                                if p0 == int_t
                                                    && p1 == bool_t
                                                    && p2 == obj_ty
                                                    && p4 == int_t =>
                                            {
                                                acc.factory_remember.push((comp_ty, d.id));
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }

                        if is_init {
                            ctor_count += 1;
                            if ctor_count == 1 && int_one_void_proto == Some(msym.proto) {
                                single_ctor_int_void = true;
                            }
                            if d.access.is_synthetic() {
                                if let Some(proto) = s.get_proto(msym.proto) {
                                    let params = &proto.params;
                                    if let Some(&last) = params.last() {
                                        let is_sole = params.len() == 1;
                                        let after_int = !is_sole
                                            && params
                                                .get(params.len() - 2)
                                                .copied()
                                                == int_ty;
                                        let after_int_non_lead =
                                            after_int && params.first().copied() != int_ty;
                                        acc.marker_uses.push((
                                            last,
                                            class.id,
                                            is_sole,
                                            after_int,
                                            after_int_non_lead,
                                        ));
                                    }
                                }
                            }
                            if !is_iface && !is_enum && !has_fref_ctor {
                                if let (Some(c_t), Some(s_t), Some(i_t)) =
                                    (cls_ty, str_ty, int_ty)
                                {
                                    if let Some(proto) = s.get_proto(msym.proto) {
                                        let ps = &proto.params;
                                        if let Some(split) = ps.len().checked_sub(4) {
                                            if ps.len() <= 6 {
                                                let (head, tail) = ps.split_at(split);
                                                if tail == [c_t, s_t, s_t, i_t]
                                                    && (head.is_empty()
                                                        || matches!(head, [t] if *t == i_t || *t == obj_ty)
                                                        || matches!(head, [a, b] if *a == i_t && *b == obj_ty))
                                                {
                                                    has_fref_ctor = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if is_abstract && !is_iface && int_zero_proto == Some(msym.proto) {
                            has_int_getter = true;
                        }

                        if ref_box_methods_ok {
                            let ok = (is_init
                                && void_proto == Some(msym.proto)
                                && d.access.is_public())
                                || (to_string_str == Some(msym.name)
                                    && to_string_proto == Some(msym.proto));
                            if !ok {
                                ref_box_methods_ok = false;
                            }
                        }
                    }

                    if is_abstract
                        && !is_iface
                        && ctor_count == 1
                        && single_ctor_int_void
                        && has_int_getter
                        && inst_field_count == 1
                    {
                        if let Some(f) = first_inst_field {
                            if f.access.is_final() {
                                let fty = Some(s.field(f.id).ty);
                                if fty == int_ty || fty == byte_ty || fty == short_ty {
                                    acc.lambda_cands.push(class.id);
                                }
                            }
                        }
                    }

                    if ref_box_methods_ok {
                        if let Some(f) = first_inst_field {
                            if f.access.is_public() && !f.access.is_final() {
                                let ty = s.field(f.id).ty;
                                if s.is_primitive(ty) || ty == obj_ty {
                                    acc.ref_boxes.push((ty, class.ty));
                                }
                            }
                        }
                    }

                    if has_fref_ctor {
                        acc.function_refs.push(class.ty);
                    }

                    if !is_iface && !is_abstract && ctor_count == 1 && vol_int >= 1 && vol_obj >= 2
                    {
                        acc.cancellable_cands.push(class.id);
                    }
                }
                acc
            })
            .collect();

        let mut scan = Self::default();
        for ch in chunks {
            for (proto, m) in ch.statics {
                scan.statics.entry(proto).or_default().push(m);
            }
            scan.empty_interfaces.extend(ch.empty_interfaces);
            scan.lambda_cands.extend(ch.lambda_cands);
            scan.ref_boxes.extend(ch.ref_boxes);
            scan.marker_uses.extend(ch.marker_uses);
            scan.two_method_interfaces.extend(ch.two_method_interfaces);
            scan.annotations.extend(ch.annotations);
            scan.function_refs.extend(ch.function_refs);
            scan.cancellable_cands.extend(ch.cancellable_cands);
            for (x, m) in ch.compose_by_x {
                scan.compose_by_x.entry(x).or_default().push(m);
            }
            scan.factory_remember.extend(ch.factory_remember);
            scan.factory_composable.extend(ch.factory_composable);
            scan.factory_instance.extend(ch.factory_instance);
        }
        for v in scan.statics.values_mut() {
            v.sort_unstable();
            v.dedup();
        }
        scan
    }
}

/// What the shape recognisers share: the program, the pre-scanned structural candidates,
/// the lifter, and compact per-method summaries.
struct Cx<'p, 'a, 'l> {
    program: &'p Program<'a>,
    lifter: &'p mut Lifter<'l>,
    scan: ProgramScan,
    summaries: HashMap<MethodId, Option<MethodSummary>>,
}

/// The most code units of a runtime helper the recognisers read (the helpers are a few
/// instructions; R8 may inline one call level into them).
const SMALL: usize = 96;

impl Cx<'_, '_, '_> {
    /// The static methods with code and prototype `desc`, at most `max_units` code units
    /// long, in id order.
    fn statics(&self, desc: &str, max_units: usize) -> Vec<MethodId> {
        let Some(p) = self.program.symbols().lookup_proto_desc(desc) else {
            return Vec::new();
        };
        self.scan
            .statics
            .get(&p)
            .map(|ms| {
                ms.iter()
                    .copied()
                    .filter(|&m| {
                        shape::method_def(self.program, m)
                            .and_then(|(c, d)| shape::code_units(self.program, d, c))
                            .is_some_and(|n| n <= max_units)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn lift(&mut self, m: MethodId) -> Option<std::sync::Arc<MethodIr>> {
        self.lifter.lift(m)
    }

    /// Compact summary of `m`, cached and charged to plan fuel on every lookup.
    fn summary(&mut self, m: MethodId) -> Option<MethodSummary> {
        if let Some(cached) = self.summaries.get(&m) {
            if !self.lifter.charge(1) {
                return None;
            }
            return cached.clone();
        }
        let summary = self.lifter.lift(m).map(|ir| MethodSummary {
            strings: shape::strings(&ir).collect(),
            news: shape::new_types(&ir).collect(),
            calls: shape::calls(&ir).map(|(k, c, _, _)| (k, c)).collect(),
            throws: shape::throws(&ir),
        });
        if self.summaries.len() < MAX_SUMMARIES {
            self.summaries.insert(m, summary.clone());
        }
        summary
    }

    /// What `m` and the small (`<= SMALL`) static methods it calls, up to `depth` levels,
    /// hold: string constants, `new-instance` types, whether one throws, and every call.
    fn reach(&mut self, m: MethodId, depth: u32) -> Reach {
        let mut r = Reach::default();
        let mut frontier = vec![m];
        let mut seen = BTreeSet::new();
        for level in 0..=depth {
            let mut next = Vec::new();
            for cur in frontier {
                if seen.len() >= MAX_REACH_NODES || !seen.insert(cur) {
                    continue;
                }
                let Some(sum) = self.summary(cur) else {
                    continue;
                };
                r.strings.extend_from_slice(&sum.strings);
                r.news.extend_from_slice(&sum.news);
                r.throws |= sum.throws;
                for &(kind, callee) in &sum.calls {
                    r.calls.push((kind, callee));
                    if level < depth
                        && kind == InvokeKind::Static
                        && shape::method_def(self.program, callee)
                            .and_then(|(c, d)| shape::code_units(self.program, d, c))
                            .is_some_and(|n| n <= SMALL)
                    {
                        next.push(callee);
                    }
                }
            }
            frontier = next;
        }
        r
    }

    fn ty(&self, desc: &str) -> Option<TypeId> {
        self.program.symbols().lookup_type(desc)
    }
}

#[derive(Default)]
struct Reach {
    strings: Vec<StringId>,
    news: Vec<TypeId>,
    calls: Vec<(InvokeKind, MethodId)>,
    throws: bool,
}

impl Reach {
    fn has_string(&self, program: &Program<'_>, f: impl Fn(&str) -> bool) -> bool {
        self.strings.iter().any(|&s| f(shape::string(program, s)))
    }

    fn creates(&self, t: Option<TypeId>) -> bool {
        t.is_some_and(|t| self.news.contains(&t))
    }
}

/// One answer per candidate list: one candidate resolves, several are ambiguous.
fn one(found: Vec<RoleMember>) -> RoleResolution {
    let mut found = found;
    found.sort_unstable();
    found.dedup();
    match found.len() {
        0 => RoleResolution::Unresolved,
        1 => RoleResolution::Resolved {
            members: found,
            by: ResolvedBy::Shape,
        },
        _ => RoleResolution::Ambiguous(found),
    }
}

/// A multi-member role: each slot resolves on its own; the role is resolved when a slot
/// is, and its ambiguous slots are left out.
fn slots(found: Vec<Vec<RoleMember>>) -> RoleResolution {
    let mut members = Vec::new();
    let mut ambiguous = Vec::new();
    for mut s in found {
        s.sort_unstable();
        s.dedup();
        match s.len() {
            0 => {}
            1 => members.extend(s),
            _ => ambiguous.extend(s),
        }
    }
    if !members.is_empty() {
        members.sort_unstable();
        RoleResolution::Resolved {
            members,
            by: ResolvedBy::Shape,
        }
    } else if !ambiguous.is_empty() {
        ambiguous.sort_unstable();
        RoleResolution::Ambiguous(ambiguous)
    } else {
        RoleResolution::Unresolved
    }
}

/// The null-check family's shapes: `(Object, String)V` methods that test their first
/// parameter against null and reach a throw.
fn null_checks(cx: &mut Cx<'_, '_, '_>) -> BTreeMap<RuntimeRole, Vec<RoleMember>> {
    let npe = cx.ty("Ljava/lang/NullPointerException;");
    let iae = cx.ty("Ljava/lang/IllegalArgumentException;");
    let ise = cx.ty("Ljava/lang/IllegalStateException;");
    let mut out: BTreeMap<RuntimeRole, Vec<RoleMember>> = BTreeMap::new();
    for m in cx.statics("(Ljava/lang/Object;Ljava/lang/String;)V", SMALL) {
        let Some(ir) = cx.lift(m) else { continue };
        let Some(p0) = shape::param(&ir, 0) else {
            continue;
        };
        if !shape::null_tests(&ir, p0) {
            continue;
        }
        let p1 = shape::param(&ir, 1);
        let passes_message =
            shape::calls(&ir).any(|(_, _, args, _)| p1.is_some_and(|p| args.contains(&p)));
        let r = cx.reach(m, 2);
        if !r.throws {
            continue;
        }
        let param = r.has_string(cx.program, |s| {
            s.starts_with("Parameter specified as non-null is null")
        });
        let expr = r.has_string(cx.program, |s| s.contains(" must not be null"));
        let role = if param && r.creates(npe) {
            Some(R::CheckNotNullParameter)
        } else if param && r.creates(iae) {
            Some(R::CheckParameterIsNotNull)
        } else if expr && r.creates(npe) {
            Some(R::CheckNotNullExpressionValue)
        } else if expr && r.creates(ise) {
            Some(R::CheckExpressionValueIsNotNull)
        } else if !param && !expr && r.creates(npe) && passes_message {
            Some(R::CheckNotNullMessage)
        } else {
            None
        };
        if let Some(role) = role {
            out.entry(role).or_default().push(RoleMember::Method(m));
        }
    }
    // R8-reordered `checkNotNull(String, Object)V` (e.g. Proton Mail).
    for m in cx.statics("(Ljava/lang/String;Ljava/lang/Object;)V", SMALL) {
        let Some(ir) = cx.lift(m) else { continue };
        let (Some(p0), Some(p1)) = (shape::param(&ir, 0), shape::param(&ir, 1)) else {
            continue;
        };
        if !shape::null_tests(&ir, p1) || shape::null_tests(&ir, p0) {
            continue;
        }
        let passes_message = shape::calls(&ir).any(|(_, _, args, _)| args.contains(&p0));
        if !passes_message {
            continue;
        }
        let r = cx.reach(m, 2);
        if !r.throws || !r.creates(npe) {
            continue;
        }
        let param = r.has_string(cx.program, |s| {
            s.starts_with("Parameter specified as non-null is null")
        });
        let expr = r.has_string(cx.program, |s| s.contains(" must not be null"));
        if !param && !expr {
            out.entry(R::CheckNotNullMessage)
                .or_default()
                .push(RoleMember::Method(m));
        }
    }
    // checkNotNull(Object): an NPE built without a message, directly or one call deep.
    let npe_init = npe.and_then(|t| {
        let s = cx.program.symbols();
        s.lookup_method(t, "<init>", s.lookup_proto_desc("()V")?)
    });
    for m in cx.statics("(Ljava/lang/Object;)V", SMALL) {
        let Some(ir) = cx.lift(m) else { continue };
        let Some(p0) = shape::param(&ir, 0) else {
            continue;
        };
        if !shape::null_tests(&ir, p0) {
            continue;
        }
        let r = cx.reach(m, 1);
        if r.throws
            && r.creates(npe)
            && npe_init.is_some_and(|i| r.calls.iter().any(|(_, c)| *c == i))
            && r.strings.is_empty()
        {
            out.entry(R::CheckNotNull)
                .or_default()
                .push(RoleMember::Method(m));
        }
    }
    // Filter out wrappers that simply call another candidate of the same role.
    for candidates in out.values_mut() {
        if candidates.len() > 1 {
            let set: BTreeSet<MethodId> = candidates
                .iter()
                .filter_map(|m| match m {
                    RoleMember::Method(id) => Some(*id),
                    _ => None,
                })
                .collect();
            let filtered: Vec<RoleMember> = candidates
                .iter()
                .copied()
                .filter(|m| {
                    let RoleMember::Method(id) = *m else {
                        return true;
                    };
                    !cx.program
                        .callees(id)
                        .any(|(_, c, _)| c != id && set.contains(&c))
                })
                .collect();
            if !filtered.is_empty() {
                *candidates = filtered;
            }
        }
    }
    out
}

fn throw_uninitialized(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let runtime_exc = cx.ty("Ljava/lang/RuntimeException;");
    let Some(proto) = cx
        .program
        .symbols()
        .lookup_proto_desc("(Ljava/lang/String;)V")
    else {
        return Vec::new();
    };
    // Pre-filter via `strings_matching` + reverse xrefs (up to 2 hops) so unrelated `(String)V`
    // static methods are never lifted or walked.
    let mut reachable: BTreeSet<MethodId> = BTreeSet::new();
    let mut frontier: Vec<MethodId> = Vec::new();
    for sid in cx.program.strings_matching("lateinit property ") {
        if !shape::string(cx.program, sid).starts_with("lateinit property ") {
            continue;
        }
        for site in cx.program.xrefs_to_string(sid) {
            if reachable.insert(site.method) {
                frontier.push(site.method);
            }
        }
    }
    if frontier.is_empty() {
        return Vec::new();
    }
    for _ in 0..2 {
        let mut next = Vec::new();
        for m in frontier {
            for site in cx.program.xrefs_to_method(m) {
                if shape::method_def(cx.program, site.method).is_some_and(|(c, d)| {
                    d.access.is_static()
                        && shape::code_units(cx.program, d, c).is_some_and(|n| n <= SMALL)
                }) && reachable.insert(site.method)
                {
                    next.push(site.method);
                }
            }
        }
        frontier = next;
    }

    let mut out = Vec::new();
    for m in reachable {
        if cx.program.symbols().method(m).proto != proto {
            continue;
        }
        let Some((c, d)) = shape::method_def(cx.program, m) else {
            continue;
        };
        if !d.access.is_static() || shape::code_units(cx.program, d, c).is_none_or(|n| n > SMALL) {
            continue;
        }
        let r = cx.reach(m, 2);
        if !r.throws || !r.has_string(cx.program, |s| s.starts_with("lateinit property ")) {
            continue;
        }
        let extends_rt = r
            .news
            .iter()
            .any(|&t| runtime_exc.is_some_and(|rt| shape::extends(cx.program, t, rt)));
        if extends_rt {
            out.push(RoleMember::Method(m));
        }
    }
    if out.len() > 1 {
        let direct: Vec<RoleMember> = out
            .iter()
            .copied()
            .filter(|m| {
                let RoleMember::Method(id) = *m else {
                    return false;
                };
                cx.summary(id).is_some_and(|sum| {
                    sum.strings
                        .iter()
                        .any(|&s| shape::string(cx.program, s).starts_with("lateinit property "))
                })
            })
            .collect();
        if !direct.is_empty() {
            return direct;
        }
    }
    out
}

fn are_equal(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let mut out = Vec::new();
    for m in cx.statics("(Ljava/lang/Object;Ljava/lang/Object;)Z", 32) {
        let Some(ir) = cx.lift(m) else { continue };
        let (Some(p0), Some(p1)) = (shape::param(&ir, 0), shape::param(&ir, 1)) else {
            continue;
        };
        if shape::effect_count(&ir) != 1 {
            continue;
        }
        let equals = shape::calls(&ir).any(|(k, c, args, _)| {
            k == InvokeKind::Virtual
                && shape::name(cx.program, c) == "equals"
                && shape::proto_desc(cx.program, c) == "(Ljava/lang/Object;)Z"
                && args == [p0, p1]
        });
        let compares_refs = ir.blocks.iter().any(|b| match b.term {
            dexrs_ir::Terminator::If {
                lhs,
                rhs: Some(rhs),
                ..
            } => (lhs == p0 && rhs == p1) || (lhs == p1 && rhs == p0),
            _ => false,
        });
        if equals && shape::null_tests(&ir, p0) && shape::null_tests(&ir, p1) && !compares_refs {
            out.push(RoleMember::Method(m));
        }
    }
    out
}

fn are_equal_ieee(cx: &mut Cx<'_, '_, '_>) -> Vec<Vec<RoleMember>> {
    let descs = [
        ("(Ljava/lang/Double;Ljava/lang/Double;)Z", "doubleValue"),
        ("(Ljava/lang/Double;D)Z", "doubleValue"),
        ("(DLjava/lang/Double;)Z", "doubleValue"),
        ("(Ljava/lang/Float;Ljava/lang/Float;)Z", "floatValue"),
        ("(Ljava/lang/Float;F)Z", "floatValue"),
        ("(FLjava/lang/Float;)Z", "floatValue"),
    ];
    let mut out = Vec::new();
    for (desc, unbox) in descs {
        let mut slot = Vec::new();
        for m in cx.statics(desc, 48) {
            let Some(ir) = cx.lift(m) else { continue };
            let unboxes = shape::calls(&ir).any(|(_, c, _, _)| shape::name(cx.program, c) == unbox);
            let compares = ir.insts.iter().any(|i| matches!(i.op, Op::Compare { .. }));
            let tests_null = ir.params.iter().any(|&p| shape::null_tests(&ir, p));
            if unboxes && compares && tests_null {
                slot.push(RoleMember::Method(m));
            }
        }
        out.push(slot);
    }
    out
}

fn string_plus(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let sb = cx.ty("Ljava/lang/StringBuilder;");
    let mut out = Vec::new();
    for m in cx.statics(
        "(Ljava/lang/String;Ljava/lang/Object;)Ljava/lang/String;",
        48,
    ) {
        let Some(ir) = cx.lift(m) else { continue };
        let (Some(p0), Some(p1)) = (shape::param(&ir, 0), shape::param(&ir, 1)) else {
            continue;
        };
        // No extra string literals: `Intrinsics.stringPlus(a, b)` is purely `a + b`.
        if shape::strings(&ir).next().is_some() {
            continue;
        }
        let builds_sb = sb.is_some_and(|t| shape::new_types(&ir).any(|nt| nt == t));
        if !builds_sb || shape::effect_count(&ir) > 7 {
            continue;
        }
        let mut saw_p0 = false;
        let mut saw_p1 = false;
        let mut saw_to_string = false;
        let mut other_call = false;
        for (k, c, args, _) in shape::calls(&ir) {
            let cls = cx.program.symbols().method(c).class;
            let nm = shape::name(cx.program, c);
            if Some(cls) == sb && nm == "<init>" {
                if args.get(1) == Some(&p0) {
                    saw_p0 = true;
                }
            } else if Some(cls) == sb && nm == "append" {
                if args.get(1) == Some(&p0) {
                    saw_p0 = true;
                } else if args.get(1) == Some(&p1) {
                    saw_p1 = true;
                } else {
                    // Could be `String.valueOf(p1)`.
                    saw_p1 |= args
                        .get(1)
                        .is_some_and(|&v| matches!(shape::def_op(&ir, v), Some(Op::Invoke { .. })));
                }
            } else if Some(cls) == sb && nm == "toString" {
                saw_to_string = true;
            } else if k == InvokeKind::Static
                && nm == "valueOf"
                && shape::desc(cx.program, cls) == STR
                && (args.first() == Some(&p0) || args.first() == Some(&p1))
            {
                if args.first() == Some(&p0) {
                    saw_p0 = true;
                } else {
                    saw_p1 = true;
                }
            } else {
                other_call = true;
            }
        }
        if !other_call && saw_p0 && saw_p1 && saw_to_string {
            out.push(RoleMember::Method(m));
        }
    }
    out
}

fn compare(cx: &mut Cx<'_, '_, '_>) -> Vec<Vec<RoleMember>> {
    let mut out = Vec::new();
    for desc in ["(II)I", "(JJ)I"] {
        let mut slot = Vec::new();
        for m in cx.statics(desc, 16) {
            let Some(ir) = cx.lift(m) else { continue };
            if shape::calls(&ir).next().is_some() {
                continue;
            }
            let consts: BTreeSet<i32> = ir
                .insts
                .iter()
                .filter_map(|i| match i.op {
                    Op::Const {
                        value: ConstValue::I32(v),
                        ..
                    } => Some(v),
                    _ => None,
                })
                .collect();
            let tests = ir
                .blocks
                .iter()
                .filter(|b| matches!(b.term, dexrs_ir::Terminator::If { .. }))
                .count();
            if consts.contains(&-1) && consts.contains(&1) && (1..=2).contains(&tests) {
                slot.push(RoleMember::Method(m));
            }
        }
        out.push(slot);
    }
    out
}

fn unit(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let s = cx.program.symbols();
    let Some(text) = s.lookup_string("kotlin.Unit") else {
        return Vec::new();
    };
    let sites: BTreeSet<MethodId> = cx
        .program
        .xrefs_to_string(text)
        .iter()
        .map(|s| s.method)
        .collect();
    let mut found: BTreeMap<TypeId, FieldId> = BTreeMap::new();
    for m in sites {
        if shape::name(cx.program, m) != "toString"
            || shape::proto_desc(cx.program, m) != "()Ljava/lang/String;"
        {
            continue;
        }
        let Some((class, _)) = shape::method_def(cx.program, m) else {
            continue;
        };
        if !class.access.is_final() {
            continue;
        }
        let Some(own) = class.fields.iter().find(|f| {
            f.is_static && f.access.is_final() && cx.program.symbols().field(f.id).ty == class.ty
        }) else {
            continue;
        };
        // Every existing `<init>` (if any — R8 may remove `Unit.<init>()` and invoke
        // `Object.<init>()` directly in `<clinit>`) must be private `()V`.
        let ctors_ok = class
            .methods
            .iter()
            .filter(|d| shape::name(cx.program, d.id) == "<init>")
            .all(|d| shape::proto_desc(cx.program, d.id) == "()V" && d.access.is_private());
        if !ctors_ok {
            continue;
        }
        let has_private_ctor = class
            .methods
            .iter()
            .any(|d| shape::name(cx.program, d.id) == "<init>");
        let clinit_allocates = class
            .methods
            .iter()
            .find(|d| shape::name(cx.program, d.id) == "<clinit>")
            .and_then(|d| cx.lift(d.id))
            .is_some_and(|ir| {
                shape::new_types(&ir).any(|t| t == class.ty)
                    && ir
                        .insts
                        .iter()
                        .any(|i| matches!(i.op, Op::StaticPut { field, .. } if field == own.id))
            });
        if has_private_ctor || clinit_allocates {
            found.entry(class.ty).or_insert(own.id);
        }
    }
    let mut out = Vec::with_capacity(found.len() * 2);
    for (ty, field) in found {
        out.push(RoleMember::Type(ty));
        out.push(RoleMember::Field(field));
    }
    out
}

/// Whether `t` is a defined interface.
fn is_interface<'p>(program: &'p Program<'_>, t: TypeId) -> Option<&'p ClassDef> {
    program.class(t).filter(|c| c.access.is_interface())
}

/// The `Function` family: a methodless interface (the marker) and the interfaces extending
/// it that each declare one abstract `(Object^N)Object` method, for distinct `N`. Returns
/// the marker and the members by arity.
fn function_family(cx: &mut Cx<'_, '_, '_>) -> Option<(TypeId, Vec<(usize, TypeId)>)> {
    let p = cx.program;
    let mut best: Vec<(TypeId, Vec<(usize, TypeId)>)> = Vec::new();
    for &cid in &cx.scan.empty_interfaces {
        let Some(class) = p.get_class_by_id(cid) else {
            continue;
        };
        let mut family: BTreeMap<usize, Vec<TypeId>> = BTreeMap::new();
        for &sub in p.implementers(class.ty) {
            let Some(sub) = p.get_class_by_id(sub) else {
                continue;
            };
            if !sub.access.is_interface() || sub.methods.len() != 1 || sub.interfaces.len() != 1 {
                continue;
            }
            let Some(only) = sub.methods.first() else {
                continue;
            };
            if !only.access.is_abstract() {
                continue;
            }
            let Some((params, ret)) = shape::signature(p, only.id) else {
                continue;
            };
            if p.symbols().is_reference(ret) && params.iter().all(|&t| p.symbols().is_reference(t))
            {
                family.entry(params.len()).or_default().push(sub.ty);
            }
        }
        // Distinct arities: an arity two interfaces share is not the family's.
        let members: Vec<(usize, TypeId)> = family
            .into_iter()
            .filter_map(|(n, ts)| match ts.as_slice() {
                [only] => Some((n, *only)),
                _ => None,
            })
            .collect();
        if members.len() >= 3 {
            best.push((class.ty, members));
        }
    }
    best.sort_by_key(|(t, ms)| (std::cmp::Reverse(ms.len()), *t));
    match best.as_slice() {
        [only] => Some(only.clone()),
        [a, b, ..] if a.1.len() > b.1.len() => Some(a.clone()),
        _ => None,
    }
}

/// `Lambda`: an abstract class implementing an interface of the family's marker (or one
/// extending it), whose only constructor is `(I)V`, with one final `int` instance field and
/// a `()I` method.
fn lambda(cx: &mut Cx<'_, '_, '_>, marker: Option<TypeId>) -> Vec<RoleMember> {
    let Some(marker) = marker else {
        return Vec::new();
    };
    let p = cx.program;
    let mut out = Vec::new();
    for &cid in &cx.scan.lambda_cands {
        let Some(class) = p.get_class_by_id(cid) else {
            continue;
        };
        let implements = class.interfaces.iter().any(|&i| {
            i == marker || is_interface(p, i).is_some_and(|c| c.interfaces.contains(&marker))
        });
        if implements {
            out.push(RoleMember::Type(class.ty));
        }
    }
    out
}

/// The `Ref` boxes, one slot per element type.
fn ref_boxes(cx: &mut Cx<'_, '_, '_>) -> Vec<Vec<RoleMember>> {
    let mut by_type: BTreeMap<TypeId, Vec<RoleMember>> = BTreeMap::new();
    for &(ty, class_ty) in &cx.scan.ref_boxes {
        by_type
            .entry(ty)
            .or_default()
            .push(RoleMember::Type(class_ty));
    }
    by_type.into_values().collect()
}

fn default_marker(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let p = cx.program;
    // Track per candidate marker type: (distinct classes using it, used after an `int` mask,
    // used as sole parameter of a 1-arg synthetic `<init>(T)` — Kotlin companion marker ctor).
    let mut used_classes: BTreeMap<TypeId, BTreeSet<dexrs_model::ClassId>> = BTreeMap::new();
    let mut used_after_int: BTreeSet<TypeId> = BTreeSet::new();
    let mut used_after_int_non_leading_int: BTreeSet<TypeId> = BTreeSet::new();
    let mut used_as_sole_ctor_param: BTreeSet<TypeId> = BTreeSet::new();
    for &(last, cid, is_sole, after_int, after_int_non_lead) in &cx.scan.marker_uses {
        used_classes.entry(last).or_default().insert(cid);
        if is_sole {
            used_as_sole_ctor_param.insert(last);
        } else if after_int {
            used_after_int.insert(last);
            if after_int_non_lead {
                used_after_int_non_leading_int.insert(last);
            }
        }
    }
    let mut cands: Vec<TypeId> = Vec::new();
    for (t, classes) in used_classes {
        let Some(class) = p.class(t) else { continue };
        // Exclude javac's synthetic `$1` access-constructor tag classes: `DefaultConstructorMarker`
        // is non-synthetic, has no fields, no non-private methods, and is used either after an
        // `int` mask or across multiple distinct classes. R8 may also turn an uninstantiated
        // `DefaultConstructorMarker` into `public abstract` with zero methods and zero subclasses.
        let is_marker_flags = class.access.is_final()
            || (class.access.is_abstract()
                && class.methods.is_empty()
                && p.subclasses(class.ty).is_empty());
        if class.access.is_interface()
            || class.access.is_synthetic()
            || !is_marker_flags
            || class.superclass != Some(p.object_type())
            || !class.interfaces.is_empty()
            || !class.fields.is_empty()
        {
            continue;
        }
        if !used_after_int.contains(&t) && classes.len() < 2 {
            continue;
        }
        let only_private_ctor = class
            .methods
            .iter()
            .all(|d| shape::name(p, d.id) == "<init>" && d.access.is_private());
        if only_private_ctor {
            cands.push(t);
        }
    }
    // When multiple empty marker classes exist (e.g. `DefaultConstructorMarker` alongside
    // `kotlinx.serialization.internal.SerializationConstructorMarker` or Dagger markers):
    // 1) `DefaultConstructorMarker` is used BOTH after an `int` mask (`<init>(..., int, T)`) AND
    //    as a 1-arg companion ctor (`<init>(T)`), unlike `SerializationConstructorMarker` (whose
    //    `int seen` mask is param 0) and Dagger markers (never after an `int` mask).
    // 2) Otherwise keep candidates used in either Kotlin marker position (after an `int` mask OR
    //    as a sole 1-arg ctor param — never discarding `used_as_sole_ctor_param` in favor of
    //    `after_int`), and exclude `SerializationConstructorMarker`-shaped candidates whose
    //    `after_int` ctors all start with `I` and never appear as a sole ctor param.
    if cands.len() > 1 {
        let both: Vec<TypeId> = cands
            .iter()
            .copied()
            .filter(|t| used_after_int.contains(t) && used_as_sole_ctor_param.contains(t))
            .collect();
        if !both.is_empty() {
            return both.into_iter().map(RoleMember::Type).collect();
        }
        let kotlin_shaped: Vec<TypeId> = cands
            .iter()
            .copied()
            .filter(|t| used_after_int.contains(t) || used_as_sole_ctor_param.contains(t))
            .collect();
        let pool = if kotlin_shaped.is_empty() {
            &cands
        } else {
            &kotlin_shaped
        };
        if pool.len() > 1 {
            let non_ser: Vec<TypeId> = pool
                .iter()
                .copied()
                .filter(|t| {
                    !(used_after_int.contains(t)
                        && !used_as_sole_ctor_param.contains(t)
                        && !used_after_int_non_leading_int.contains(t))
                })
                .collect();
            if !non_ser.is_empty() {
                return non_ser.into_iter().map(RoleMember::Type).collect();
            }
        }
        return pool.iter().copied().map(RoleMember::Type).collect();
    }
    cands.into_iter().map(RoleMember::Type).collect()
}

/// What the coroutine recognisers found by shape.
#[derive(Default)]
struct Coroutines {
    continuation: Vec<RoleMember>,
    roots: Vec<TypeId>,
}

/// jadx's rule: an interface with exactly a `(Object)V` method and a method without
/// parameters returning a reference, corroborated by an abstract class implementing it that
/// holds a field of the interface's type and declares an abstract `(Object)Object` method.
fn continuation(cx: &mut Cx<'_, '_, '_>) -> Coroutines {
    let p = cx.program;
    let obj = p.object_type();
    let void = p.symbols().lookup_type("V");
    let mut out = Coroutines::default();
    for &cid in &cx.scan.two_method_interfaces {
        let Some(class) = p.get_class_by_id(cid) else {
            continue;
        };
        let mut resume_name: Option<&str> = None;
        let mut getter = false;
        for d in &class.methods {
            let Some((params, ret)) = shape::signature(p, d.id) else {
                continue;
            };
            if params == [obj] && Some(ret) == void {
                resume_name = Some(shape::name(p, d.id));
            } else if params.is_empty() && p.symbols().is_reference(ret) {
                getter = true;
            }
        }
        let (Some(resume_name), true) = (resume_name, getter) else {
            continue;
        };
        let roots: Vec<TypeId> = p
            .implementers(class.ty)
            .iter()
            .filter_map(|&c| p.get_class_by_id(c))
            .filter(|b| {
                if !b.access.is_abstract()
                    || b.access.is_interface()
                    || !b
                        .fields
                        .iter()
                        .any(|f| !f.is_static && p.symbols().field(f.id).ty == class.ty)
                {
                    return false;
                }
                // Standard form: abstract `(Object)Object` `invokeSuspend`.
                let has_abstract_invoke = b.methods.iter().any(|d| {
                    d.access.is_abstract()
                        && shape::signature(p, d.id).is_some_and(|(ps, r)| ps == [obj] && r == obj)
                });
                if has_abstract_invoke {
                    return true;
                }
                // R8 form: `invokeSuspend` given a concrete non-static non-final `(Object)Object`
                // body and invoked by `resumeWith`.
                let resume_method = b.methods.iter().find(|d| {
                    !d.access.is_static()
                        && shape::name(p, d.id) == resume_name
                        && shape::signature(p, d.id)
                            .is_some_and(|(ps, r)| ps == [obj] && Some(r) == void)
                });
                resume_method.is_some_and(|rm| {
                    b.methods.iter().any(|d| {
                        !d.access.is_static()
                            && !d.access.is_final()
                            && shape::signature(p, d.id)
                                .is_some_and(|(ps, r)| ps == [obj] && r == obj)
                            && p.callees(rm.id).any(|(_, c, _)| c == d.id)
                    })
                })
            })
            .map(|b| b.ty)
            .collect();
        if !roots.is_empty() {
            out.continuation.push(RoleMember::Type(class.ty));
            out.roots.extend(roots);
        }
    }
    out
}

/// The bases: `roots` and their abstract program subclasses, transitively.
fn close_bases(program: &Program<'_>, roots: &[TypeId]) -> BTreeSet<TypeId> {
    let mut out: BTreeSet<TypeId> = roots.iter().copied().collect();
    let mut work: Vec<TypeId> = roots.to_vec();
    let mut steps = 0usize;
    while let Some(t) = work.pop() {
        steps += 1;
        if steps > 1 << 16 {
            break;
        }
        for &c in program.subclasses(t) {
            let Some(c) = program.get_class_by_id(c) else {
                continue;
            };
            if c.access.is_abstract() && !c.access.is_interface() && out.insert(c.ty) {
                work.push(c.ty);
            }
        }
    }
    out
}

/// Splits the bases into the four roles: a base whose concrete subclasses implement a
/// `Function`-family interface is a suspend-lambda base; a base whose context getter (the
/// nearest definition of the continuation's no-parameter method on its chain) reads a
/// static instead of an instance field is restricted.
fn split_bases(
    cx: &mut Cx<'_, '_, '_>,
    roots: &[TypeId],
    bases: &BTreeSet<TypeId>,
    continuation: Option<TypeId>,
    family: &BTreeSet<TypeId>,
) -> BTreeMap<RuntimeRole, Vec<RoleMember>> {
    let p = cx.program;
    let getter = continuation.and_then(|c| p.class(c)).and_then(|c| {
        c.methods
            .iter()
            .find(|d| shape::signature(p, d.id).is_some_and(|(ps, _)| ps.is_empty()))
            .map(|d| (shape::name(p, d.id).to_owned(), shape::proto_desc(p, d.id)))
    });
    let mut out: BTreeMap<RuntimeRole, Vec<RoleMember>> = BTreeMap::new();
    for &base in bases {
        // A root (`BaseContinuationImpl`) that has abstract subclasses inside `bases`
        // (`ContinuationImpl`, `RestrictedContinuationImpl`, etc.) stays `BaseContinuationImpl`
        // even if R8 merged a concrete subclass directly under it.
        if roots.contains(&base) {
            let has_abstract_sub = p.subclasses(base).iter().any(|&c| {
                p.get_class_by_id(c)
                    .is_some_and(|sc| sc.access.is_abstract() && bases.contains(&sc.ty))
            });
            if has_abstract_sub {
                continue;
            }
        }
        let concrete: Vec<&ClassDef> = p
            .subclasses(base)
            .iter()
            .filter_map(|&c| p.get_class_by_id(c))
            .filter(|c| !c.access.is_abstract())
            .collect();
        if concrete.is_empty() {
            continue;
        }
        let obj = p.object_type();
        let base_has_arity = p.class(base).is_some_and(|b| {
            b.methods
                .iter()
                .any(|d| !d.access.is_static() && shape::proto_desc(p, d.id) == "()I")
        });
        let lambda = base_has_arity
            || concrete.iter().any(|c| {
                c.interfaces.iter().any(|&i| {
                    family.contains(&i)
                        || is_interface(p, i).is_some_and(|ic| {
                            ic.methods.len() == 1
                                && ic.methods.first().is_some_and(|m| {
                                    m.access.is_abstract()
                                        && shape::signature(p, m.id).is_some_and(|(ps, r)| {
                                            !ps.is_empty()
                                                && r == obj
                                                && ps.iter().all(|&t| t == obj)
                                        })
                                })
                        })
                })
            });
        let mut restricted = false;
        if let Some((name, desc)) = &getter {
            let mut chain = vec![base];
            chain.extend(p.superclass_chain(base).take_while(|t| bases.contains(t)));
            let def = chain.iter().find_map(|&t| {
                p.class(t)?
                    .methods
                    .iter()
                    .find(|d| shape::name(p, d.id) == name && &shape::proto_desc(p, d.id) == desc)
            });
            if let Some(def) = def {
                let id = def.id;
                if let Some(ir) = cx.lift(id) {
                    let statics = ir
                        .insts
                        .iter()
                        .any(|i| matches!(i.op, Op::StaticGet { .. }));
                    let fields = ir
                        .insts
                        .iter()
                        .any(|i| matches!(i.op, Op::InstanceGet { .. }));
                    restricted = statics && !fields;
                }
            }
        }
        let role = match (lambda, restricted) {
            (true, false) => R::SuspendLambda,
            (false, false) => R::ContinuationImpl,
            (true, true) => R::RestrictedSuspendLambda,
            (false, true) => R::RestrictedContinuationImpl,
        };
        out.entry(role).or_default().push(RoleMember::Type(base));
    }
    out
}

/// `CoroutineSingletons`: an enum of `1..=3` constants whose `<clinit>` names
/// `"COROUTINE_SUSPENDED"` and only names from `{"COROUTINE_SUSPENDED", "UNDECIDED", "RESUMED"}`
/// (R8 strips unused `UNDECIDED`/`RESUMED` constants). Also returns the `COROUTINE_SUSPENDED`
/// field.
fn coroutine_singletons(cx: &mut Cx<'_, '_, '_>) -> (Vec<RoleMember>, Option<FieldId>) {
    let p = cx.program;
    let s = p.symbols();
    let Some(suspended) = s.lookup_string("COROUTINE_SUSPENDED") else {
        return (Vec::new(), None);
    };
    let mut allowed_names: BTreeSet<StringId> = BTreeSet::new();
    allowed_names.insert(suspended);
    for n in ["UNDECIDED", "RESUMED"] {
        if let Some(id) = s.lookup_string(n) {
            allowed_names.insert(id);
        }
    }
    let mut out = Vec::new();
    let mut field = None;
    let clinits: BTreeSet<MethodId> = p
        .xrefs_to_string(suspended)
        .iter()
        .map(|x| x.method)
        .collect();
    for m in clinits {
        if shape::name(p, m) != "<clinit>" {
            continue;
        }
        let Some((class, _)) = shape::method_def(p, m) else {
            continue;
        };
        if !class.access.is_enum() {
            continue;
        }
        let consts = class
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_enum())
            .count();
        if !(1..=3).contains(&consts) {
            continue;
        }
        let Some(ir) = cx.lift(m) else {
            continue;
        };
        let (ok, susp_f) =
            check_singletons_clinit(&ir, suspended, &allowed_names, class.ty, consts);
        if !ok {
            continue;
        }
        out.push(RoleMember::Type(class.ty));
        field = susp_f;
    }
    (out, field)
}

/// Checks that an enum's `<clinit>` initializes `expected_consts` constants of `ty`, all with
/// names in `allowed_names` and including `suspended_name`; returns `(ok, suspended_field)`.
fn check_singletons_clinit(
    ir: &MethodIr,
    suspended_name: StringId,
    allowed_names: &BTreeSet<StringId>,
    ty: TypeId,
    expected_consts: usize,
) -> (bool, Option<FieldId>) {
    let mut seen_names: BTreeSet<StringId> = BTreeSet::new();
    let mut susp_field = None;
    for inst in &ir.insts {
        let Op::Invoke { args, .. } = inst.op else {
            continue;
        };
        let args = ir.operands_of(args);
        let (Some(&obj), Some(&n)) = (args.first(), args.get(1)) else {
            continue;
        };
        let created =
            matches!(shape::def_op(ir, obj), Some(Op::NewInstance { ty: t, .. }) if *t == ty);
        if !created {
            continue;
        }
        let Some(Op::Const {
            value: ConstValue::String(s),
            ..
        }) = shape::def_op(ir, n)
        else {
            return (false, None);
        };
        if !allowed_names.contains(s) {
            return (false, None);
        }
        seen_names.insert(*s);
        if *s == suspended_name {
            susp_field = ir.insts.iter().find_map(|i| match i.op {
                Op::StaticPut { field, value, .. } if value == obj => Some(field),
                _ => None,
            });
        }
    }
    let ok = seen_names.contains(&suspended_name) && seen_names.len() == expected_consts;
    (ok, susp_field)
}

/// Recovers a renamed `COROUTINE_SUSPENDED` field on a `CoroutineSingletons` class whose type
/// resolved by name, by inspecting its `<clinit>` via [`check_singletons_clinit`].
fn recover_singletons_field(cx: &mut Cx<'_, '_, '_>, cs_ty: TypeId) -> Option<FieldId> {
    let p = cx.program;
    let s = p.symbols();
    let class = p.class(cs_ty)?;
    let suspended_name = s.lookup_string("COROUTINE_SUSPENDED")?;
    let mut allowed_names: BTreeSet<StringId> = BTreeSet::new();
    allowed_names.insert(suspended_name);
    for n in ["UNDECIDED", "RESUMED"] {
        if let Some(id) = s.lookup_string(n) {
            allowed_names.insert(id);
        }
    }
    let enum_consts = class
        .fields
        .iter()
        .filter(|f| f.is_static && f.access.is_enum())
        .count();
    let consts = if enum_consts > 0 {
        enum_consts
    } else {
        class
            .fields
            .iter()
            .filter(|f| f.is_static && f.access.is_final() && s.field(f.id).ty == cs_ty)
            .count()
    };
    if !(1..=3).contains(&consts) {
        return None;
    }
    let clinit = class
        .methods
        .iter()
        .find(|d| d.access.is_static() && shape::name(p, d.id) == "<clinit>")?;
    let ir = cx.lift(clinit.id)?;
    let (ok, susp_f) = check_singletons_clinit(&ir, suspended_name, &allowed_names, cs_ty, consts);
    ok.then_some(susp_f).flatten()
}

fn get_suspended(cx: &mut Cx<'_, '_, '_>, field: Option<FieldId>) -> RoleResolution {
    let Some(field) = field else {
        return RoleResolution::Unresolved;
    };
    let p = cx.program;
    let readers: BTreeSet<MethodId> = p.field_reads(field).map(|s| s.method).collect();
    let mut out = Vec::new();
    for m in readers {
        let Some((class, def)) = shape::method_def(p, m) else {
            continue;
        };
        if !def.access.is_static()
            || shape::proto_desc(p, m) != "()Ljava/lang/Object;"
            || shape::code_units(p, def, class).is_none_or(|n| n > 8)
        {
            continue;
        }
        let Some(ir) = cx.lift(m) else { continue };
        let ok = shape::returned(&ir).all(|v| {
            matches!(shape::def_op(&ir, v), Some(Op::StaticGet { field: dexrs_ir::FieldTarget::Field(f), .. }) if *f == field)
        }) && shape::returns(&ir);
        if ok {
            out.push(RoleMember::Method(m));
        }
    }
    if out.is_empty() && p.field_reads(field).next().is_some() {
        return RoleResolution::Inlined;
    }
    one(out)
}

fn throw_on_failure(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let p = cx.program;
    let throwable = p.throwable_type();
    let mut out = Vec::new();
    for m in cx.statics("(Ljava/lang/Object;)V", 24) {
        let Some(ir) = cx.lift(m) else { continue };
        let tested = ir.insts.iter().find_map(|i| match i.op {
            Op::InstanceOf { ty, .. } => Some(ty),
            _ => None,
        });
        let Some(f_ty) = tested else { continue };
        let Some(f_class) = p.class(f_ty) else {
            continue;
        };
        let inst_fields: Vec<_> = f_class.fields.iter().filter(|f| !f.is_static).collect();
        let one_throwable = matches!(inst_fields.as_slice(), [f] if f.access.is_final() && p.symbols().field(f.id).ty == throwable);
        let reads = ir.insts.iter().any(|i| match i.op {
            Op::InstanceGet { field, .. } => p.symbols().field(field).class == f_ty,
            _ => false,
        });
        if f_class.access.is_final() && one_throwable && reads && shape::throws(&ir) {
            out.push(RoleMember::Method(m));
        }
    }
    out
}

fn boxing(cx: &mut Cx<'_, '_, '_>) -> Vec<Vec<RoleMember>> {
    let mut out = Vec::new();
    for (prim, boxed, _) in BOXES {
        let desc = format!("({prim}){boxed}");
        let box_ty = cx.ty(boxed);
        let mut slot = Vec::new();
        for m in cx.statics(&desc, 12) {
            let Some(ir) = cx.lift(m) else { continue };
            let news = box_ty.is_some_and(|b| shape::new_types(&ir).any(|t| t == b));
            let value_of = shape::calls(&ir).any(|(k, c, _, _)| {
                k == InvokeKind::Static
                    && shape::name(cx.program, c) == "valueOf"
                    && Some(cx.program.symbols().method(c).class) == box_ty
            }) && matches!(*prim, "Z" | "B");
            let calls = shape::calls(&ir).count();
            if calls == 1 && (news || value_of) {
                slot.push(RoleMember::Method(m));
            }
        }
        out.push(slot);
    }
    out
}

fn null_out(
    cx: &mut Cx<'_, '_, '_>,
    bases: &BTreeSet<TypeId>,
    continuation_ty: Option<TypeId>,
) -> Vec<RoleMember> {
    let p = cx.program;
    let mut cands: Vec<MethodId> = Vec::new();
    for m in cx.statics("(Ljava/lang/Object;)Ljava/lang/Object;", 4) {
        let Some(ir) = cx.lift(m) else { continue };
        let null = shape::returns(&ir)
            && shape::returned(&ir).all(|v| {
                matches!(
                    shape::def_op(&ir, v),
                    Some(Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    })
                )
            });
        if null && shape::effect_count(&ir) == 0 {
            cands.push(m);
        }
    }
    if cands.is_empty() {
        return Vec::new();
    }
    // 1. Disambiguate by `SourceFile: "Spilling.kt"` or `@Metadata` `d2` naming
    //    `nullOutSpilledVariable` (Kotlin 2.2+ R8-renamed `SpillingKt`).
    let meta_matches: Vec<RoleMember> = cands
        .iter()
        .copied()
        .filter(|&m| is_spilling_class(p, p.symbols().method(m).class))
        .map(RoleMember::Method)
        .collect();
    if !meta_matches.is_empty() {
        return meta_matches;
    }
    // 2. Narrow to non-interface, non-synthetic classes with no fields (`SpillingKt` facade shape,
    //    excluding e.g. Java `@FunctionalInterface` synthetic nop lambdas like `FailableFunction`).
    let facade_cands: Vec<MethodId> = cands
        .iter()
        .copied()
        .filter(|&m| {
            shape::method_def(p, m).is_some_and(|(cls, md)| {
                !cls.access.is_interface()
                    && !md.access.is_synthetic()
                    && cls.superclass == Some(p.object_type())
                    && cls.interfaces.is_empty()
                    && cls.fields.is_empty()
            })
        })
        .collect();
    let pool = if facade_cands.is_empty() {
        &cands
    } else {
        &facade_cands
    };
    // 3. Corroboration: called from a coroutine state machine (`bases` subclass) or
    //    a suspend function taking `Continuation`. Run on `pool` before accepting even a single
    //    non-`is_spilling_class` candidate; if `bases`/`continuation_ty` exist with zero
    //    coroutine callers, return empty.
    if !bases.is_empty() || continuation_ty.is_some() {
        return pool
            .iter()
            .copied()
            .filter(|&m| {
                p.xrefs_to_method(m).iter().any(|site| {
                    shape::method_def(p, site.method).is_some_and(|(owner, _)| {
                        bases.contains(&owner.ty)
                            || p.superclass_chain(owner.ty).any(|t| bases.contains(&t))
                            || continuation_ty.is_some_and(|ct| {
                                shape::signature(p, site.method).is_some_and(|(ps, ret)| {
                                    ret == p.object_type() && ps.last() == Some(&ct)
                                })
                            })
                    })
                })
            })
            .map(RoleMember::Method)
            .collect();
    }
    pool.iter().copied().map(RoleMember::Method).collect()
}

/// Checks whether `ty` is Kotlin 2.2+'s `SpillingKt` facade (even when R8 renamed it),
/// via `SourceFile == "Spilling.kt"` or `@Metadata` `d2` containing `"nullOutSpilledVariable"`.
fn is_spilling_class(program: &Program<'_>, ty: TypeId) -> bool {
    let Some(def) = program.class(ty) else {
        return false;
    };
    if def
        .source_file
        .and_then(|id| program.symbols().get_string(id))
        == Some("Spilling.kt")
    {
        return true;
    }
    let Some(dex) = program.get_dex(def.dex) else {
        return false;
    };
    let Ok(item) = dex.class_def(def.def_idx) else {
        return false;
    };
    let Ok(Some(dir)) = dex.annotations_directory(&item) else {
        return false;
    };
    let Ok(Some(set)) = dir.class_annotations() else {
        return false;
    };
    let Ok(Some(ann)) = set.find(dex, "Lkotlin/Metadata;") else {
        return false;
    };
    for el in ann.annotation.elements() {
        let Ok(el) = el else { continue };
        let Ok(name) = dex.string(el.name) else {
            continue;
        };
        if name != "d2" {
            continue;
        }
        if let dexrs_format::EncodedValue::Array(arr) = el.value {
            for item in &arr {
                if let Ok(dexrs_format::EncodedValue::String(idx)) = item {
                    if let Ok(s) = dex.string(idx) {
                        if s == "nullOutSpilledVariable" {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

fn debug_metadata(cx: &mut Cx<'_, '_, '_>, bases: &BTreeSet<TypeId>) -> Vec<RoleMember> {
    let p = cx.program;
    let s = p.symbols();
    let want = |d: &str| s.lookup_type(d);
    let (Some(i), Some(st), Some(ia)) = (want("I"), want(STR), want("[I")) else {
        return Vec::new();
    };
    let sa = want("[Ljava/lang/String;");
    let ste = want("Ljava/lang/StackTraceElement;");
    let mut out = Vec::new();
    for &cid in &cx.scan.annotations {
        let Some(class) = p.get_class_by_id(cid) else {
            continue;
        };
        let mut counts: BTreeMap<TypeId, u32> = BTreeMap::new();
        let mut other = false;
        for d in &class.methods {
            match shape::signature(p, d.id) {
                Some(([], r)) => *counts.entry(r).or_default() += 1,
                _ => other = true,
            }
        }
        let n = |t| counts.get(&t).copied().unwrap_or(0);
        let n_sa = sa.map_or(0, n);
        let allowed_keys = counts
            .keys()
            .all(|&k| k == i || k == st || k == ia || sa == Some(k));
        let ints = n(ia);
        if other || !allowed_keys || n(i) != 1 || n(st) != 3 || !(1..=3).contains(&ints) || n_sa > 2
        {
            continue;
        }
        // Full 8-9 element form is self-identifying; when R8 stripped unused elements (e.g.
        // leaving 5 methods `v, c, f, m, l`), corroborate that it is referenced by a
        // state-machine base / class or by a method building `StackTraceElement`.
        let full_shape = n_sa == 2 && (ints == 2 || ints == 3);
        let corroborated = full_shape
            || p.xrefs_to_type(class.ty).iter().any(|site| {
                let Some((owner, _)) = shape::method_def(p, site.method) else {
                    return false;
                };
                if bases.contains(&owner.ty)
                    || p.superclass_chain(owner.ty).any(|t| bases.contains(&t))
                {
                    return true;
                }
                ste.is_some_and(|ste_ty| {
                    p.callees(site.method)
                        .any(|(_, c, _)| p.symbols().method(c).class == ste_ty)
                })
            });
        if corroborated {
            out.push(RoleMember::Type(class.ty));
        }
    }
    out
}

fn function_reference_impl(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    cx.scan
        .function_refs
        .iter()
        .copied()
        .map(RoleMember::Type)
        .collect()
}

fn reified_marker(cx: &mut Cx<'_, '_, '_>) -> Vec<RoleMember> {
    let p = cx.program;
    let mut out = Vec::new();
    for m in cx.statics("(ILjava/lang/String;)V", 32) {
        let callers: Vec<MethodId> = p.xrefs_to_method(m).iter().map(|s| s.method).collect();
        if callers.is_empty() {
            continue;
        }
        let synthetic = callers
            .iter()
            .all(|&c| shape::method_def(p, c).is_some_and(|(_, d)| d.access.is_synthetic()));
        if !synthetic {
            continue;
        }
        let Some(ir) = cx.lift(m) else { continue };
        if shape::throws(&ir) && !shape::returns(&ir) {
            out.push(RoleMember::Method(m));
        }
    }
    out
}

/// The Compose roles by shape (prior art §15.3): the Composer is the one type X that ends
/// the parameter lists of at least 16 static methods as `[X, int+, int*]` whose bodies
/// start with a call on X (or a single R8-devirtualized implementer `ComposerImpl` via
/// `check-cast`) taking an `int` constant and returning X or that implementer.
fn compose(cx: &mut Cx<'_, '_, '_>, function2: Option<TypeId>, out: &mut RuntimeMap) {
    const MIN: usize = 16;
    struct ComposeCand {
        ty: TypeId,
        confirmed: Vec<MethodId>,
        starts: BTreeSet<MethodId>,
        all: Vec<MethodId>,
    }
    let p = cx.program;
    let s = p.symbols();
    let Some(int) = s.lookup_type("I") else {
        return;
    };
    let by_x = std::mem::take(&mut cx.scan.compose_by_x);
    let mut found: Vec<ComposeCand> = Vec::new();
    for (x, ms) in by_x {
        if ms.len() < MIN {
            continue;
        }
        let impl_tys: BTreeSet<TypeId> = p
            .implementers(x)
            .iter()
            .filter_map(|&cid| p.get_class_by_id(cid).map(|c| c.ty))
            .collect();
        let mut confirmed = Vec::new();
        let mut start_methods = BTreeSet::new();
        for &m in ms.iter().take(512) {
            if let Some(start_m) = first_call_on(cx, m, x, &impl_tys) {
                confirmed.push(m);
                start_methods.insert(start_m);
                if confirmed.len() >= 64 {
                    break;
                }
            }
        }
        if confirmed.len() >= MIN {
            found.push(ComposeCand {
                ty: x,
                confirmed,
                starts: start_methods,
                all: ms,
            });
        }
    }
    let [cand] = found.as_slice() else {
        if found.len() > 1 {
            out.set(
                R::Composer,
                RoleResolution::Ambiguous(found.iter().map(|c| RoleMember::Type(c.ty)).collect()),
            );
        }
        return;
    };
    let (x, composables, start_methods, all_x_ms) = (
        cand.ty,
        cand.confirmed.clone(),
        cand.starts.clone(),
        cand.all.clone(),
    );
    out.set(
        R::Composer,
        RoleResolution::Resolved {
            members: vec![RoleMember::Type(x)],
            by: ResolvedBy::Shape,
        },
    );

    // Determine receiver types used for Composer calls: `x` itself, plus the single
    // devirtualized implementer (`ComposerImpl`) when R8 devirtualized calls onto it.
    let mut recv_types: BTreeSet<TypeId> = BTreeSet::new();
    recv_types.insert(x);
    let mut devirtualized = false;
    for &sm in &start_methods {
        let cls = s.method(sm).class;
        recv_types.insert(cls);
        if cls != x {
            devirtualized = true;
        }
    }
    let is_composer_method = |m: MethodId| recv_types.contains(&s.method(m).class);

    let mut set = |role: RuntimeRole, found: Vec<RoleMember>| {
        if !out.get(role).is_resolved() {
            out.set(role, one(found));
        }
    };
    set(
        R::StartRestartGroup,
        start_methods
            .iter()
            .copied()
            .map(RoleMember::Method)
            .collect(),
    );

    // Scan lifted composables to recognise Compose roles by their exact usage patterns (§2.2),
    // which works both on `Composer` interface calls and R8-devirtualized `ComposerImpl` calls.
    let mut ends: BTreeSet<MethodId> = BTreeSet::new();
    let mut scopes: BTreeSet<MethodId> = BTreeSet::new();
    let mut restart_lambdas: BTreeSet<TypeId> = BTreeSet::new();
    let mut get_skippings: BTreeSet<MethodId> = BTreeSet::new();
    let mut skip_to_ends: BTreeSet<MethodId> = BTreeSet::new();
    let mut should_executes: BTreeSet<MethodId> = BTreeSet::new();
    let mut changed_obj: BTreeSet<MethodId> = BTreeSet::new();
    let mut changed_inst: BTreeSet<MethodId> = BTreeSet::new();
    let mut changed_prims: BTreeMap<&str, BTreeSet<MethodId>> = BTreeMap::new();
    let mut remembered_vals: BTreeSet<MethodId> = BTreeSet::new();
    let mut empty_fields: BTreeSet<FieldId> = BTreeSet::new();
    let mut empty_getters: BTreeSet<MethodId> = BTreeSet::new();
    let mut called_by_desc: BTreeMap<String, BTreeSet<MethodId>> = BTreeMap::new();

    for &m in &composables {
        let Some(ir) = cx.lift(m) else { continue };
        for (_, c, _, _) in shape::calls(&ir) {
            if is_composer_method(c) {
                called_by_desc
                    .entry(shape::proto_desc(p, c))
                    .or_default()
                    .insert(c);
            }
        }
        // Primitive `changed(P)Z` calls on the composer.
        for prim in ["Z", "C", "B", "S", "I", "F", "J", "D"] {
            let desc = format!("({prim})Z");
            if let Some(ms) = called_by_desc.get(&desc) {
                changed_prims
                    .entry(prim)
                    .or_default()
                    .extend(ms.iter().copied());
            }
        }
        // `endRestartGroup()` + `updateScope(Function2)` + restart lambda classes.
        for (_, c, _, dst) in shape::calls(&ir) {
            if !is_composer_method(c) {
                continue;
            }
            let Some(res) = dst else { continue };
            let Some((ps, u)) = shape::signature(p, c) else {
                continue;
            };
            if !ps.is_empty() || !s.is_class(u) || !shape::null_tests(&ir, res) {
                continue;
            }
            // Case 1: interface `U` with one `(Function2)V` method (`updateScope`).
            if let Some(uc) = is_interface(p, u) {
                if let [only] = &*uc.methods {
                    let fits = shape::signature(p, only.id).is_some_and(|(ups, ur)| {
                        ups.len() == 1
                            && ups.first().copied() == function2
                            && s.type_desc(ur) == "V"
                    });
                    if fits {
                        ends.insert(c);
                        scopes.insert(only.id);
                        for (_, sc, sargs, _) in shape::calls(&ir) {
                            if sc == only.id {
                                if let Some(&lam_v) = sargs.get(1) {
                                    if let Some(Op::NewInstance { ty, .. }) =
                                        shape::def_op(&ir, lam_v)
                                    {
                                        restart_lambdas.insert(*ty);
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                // Case 2 (R8 inlined `updateScope`): `res.field = new RestartLambda(...)` where
                // the stored field has type `Function2` (or a class implementing `Function2`).
                for inst in &ir.insts {
                    if let Op::InstancePut {
                        obj: object,
                        field,
                        value,
                        ..
                    } = inst.op
                    {
                        let f_sym = s.field(field);
                        if object == res
                            && f_sym.class == u
                            && function2.is_some_and(|f2| {
                                f_sym.ty == f2
                                    || p.class(f_sym.ty)
                                        .is_some_and(|fc| fc.interfaces.contains(&f2))
                            })
                        {
                            ends.insert(c);
                            if let Some(Op::NewInstance { ty, .. }) = shape::def_op(&ir, value) {
                                restart_lambdas.insert(*ty);
                            }
                        }
                    }
                }
            }
        }

        // `getSkipping()` / `shouldExecute(ZI)Z` (or R8-reordered `(IZ)Z`) -> branch calling only
        // `skipToGroupEnd()`.
        for b in &ir.blocks {
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = b.term
            else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(gs),
                ..
            }) = shape::def_op(&ir, lhs)
            else {
                continue;
            };
            if !is_composer_method(*gs) {
                continue;
            }
            let pdesc = shape::proto_desc(p, *gs);
            let is_should_exec = pdesc == "(ZI)Z" || pdesc == "(IZ)Z";
            if pdesc != "()Z" && !is_should_exec {
                continue;
            }
            let skip_bb = if is_should_exec {
                match cond {
                    Cond::Eq => then_,
                    Cond::Ne => else_,
                    _ => continue,
                }
            } else {
                match cond {
                    Cond::Ne => then_,
                    Cond::Eq => else_,
                    _ => continue,
                }
            };
            if is_should_exec {
                should_executes.insert(*gs);
            }
            if let Some(sb) = ir.block(skip_bb) {
                let calls_in_sb: Vec<MethodId> = sb
                    .insts
                    .iter()
                    .filter_map(|&ii| match ir.inst(ii)?.op {
                        Op::Invoke {
                            target: InvokeTarget::Method(cm),
                            ..
                        } => Some(cm),
                        _ => None,
                    })
                    .collect();
                if let [only] = calls_in_sb.as_slice() {
                    if is_composer_method(*only) && shape::proto_desc(p, *only) == "()V" {
                        if !is_should_exec {
                            get_skippings.insert(*gs);
                        }
                        skip_to_ends.insert(*only);
                    }
                }
            }
        }

        // `changed(Object)` vs `changedInstance(Object)`:
        // `if ((dirty & bit) == 0) composer.changed(p) else composer.changedInstance(p)`.
        for b in &ir.blocks {
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = b.term
            else {
                continue;
            };
            if !matches!(
                shape::def_op(&ir, lhs),
                Some(Op::Binary { op: BinOp::And, .. })
            ) {
                continue;
            }
            let (zero_bb, nonzero_bb) = match cond {
                Cond::Eq => (then_, else_),
                Cond::Ne => (else_, then_),
                _ => continue,
            };
            let obj_bool_in = |bb| -> Option<MethodId> {
                let blk = ir.block(bb)?;
                let mut ms = blk.insts.iter().filter_map(|&ii| match ir.inst(ii)?.op {
                    Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    } if is_composer_method(cm)
                        && shape::proto_desc(p, cm) == "(Ljava/lang/Object;)Z" =>
                    {
                        Some(cm)
                    }
                    _ => None,
                });
                let first = ms.next()?;
                if ms.next().is_none() {
                    Some(first)
                } else {
                    None
                }
            };
            if let (Some(c0), Some(c1)) = (obj_bool_in(zero_bb), obj_bool_in(nonzero_bb)) {
                if c0 != c1 {
                    changed_obj.insert(c0);
                    changed_inst.insert(c1);
                }
            }
        }

        // `rememberedValue()`: `()Object` on composer whose return is compared against a
        // static field (`Composer$Companion.Empty`) or `getEmpty()` result.
        for (_, c, _, dst) in shape::calls(&ir) {
            let Some(res) = dst else { continue };
            if !is_composer_method(c) || shape::proto_desc(p, c) != "()Ljava/lang/Object;" {
                continue;
            }
            let mut matched_empty = false;
            for b in &ir.blocks {
                if let Terminator::If {
                    cond: Cond::Eq | Cond::Ne,
                    lhs,
                    rhs: Some(rhs),
                    ..
                } = b.term
                {
                    if lhs == res || rhs == res {
                        let other = if lhs == res { rhs } else { lhs };
                        match shape::def_op(&ir, other) {
                            Some(Op::StaticGet {
                                field: dexrs_ir::FieldTarget::Field(f),
                                ..
                            }) => {
                                matched_empty = true;
                                empty_fields.insert(*f);
                            }
                            Some(Op::Invoke {
                                target: InvokeTarget::Method(gm),
                                ..
                            }) => {
                                matched_empty = true;
                                if shape::proto_desc(p, *gm) == "()Ljava/lang/Object;" {
                                    empty_getters.insert(*gm);
                                }
                            }
                            Some(Op::StaticGet { .. } | Op::Invoke { .. }) => {
                                matched_empty = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
            if matched_empty {
                remembered_vals.insert(c);
            }
        }
    }

    // Fallback for non-devirtualized `Composer` interface: also inspect `x`'s own methods.
    let x_methods: Vec<MethodId> = p
        .class(x)
        .map(|c| c.methods.iter().map(|d| d.id).collect())
        .unwrap_or_default();
    let on_x = |desc: &str| -> Vec<RoleMember> {
        x_methods
            .iter()
            .copied()
            .filter(|&m| shape::proto_desc(p, m) == desc)
            .map(RoleMember::Method)
            .collect()
    };
    if ends.is_empty() {
        for &m in &x_methods {
            let Some((params, u)) = shape::signature(p, m) else {
                continue;
            };
            if !params.is_empty() {
                continue;
            }
            let Some(uc) = is_interface(p, u) else {
                continue;
            };
            let [only] = &*uc.methods else { continue };
            let fits = shape::signature(p, only.id).is_some_and(|(ps, r)| {
                ps.len() == 1 && ps.first().copied() == function2 && s.type_desc(r) == "V"
            });
            if fits {
                ends.insert(m);
                scopes.insert(only.id);
            }
        }
    }
    set(
        R::EndRestartGroup,
        ends.into_iter().map(RoleMember::Method).collect(),
    );
    set(
        R::UpdateScope,
        scopes.into_iter().map(RoleMember::Method).collect(),
    );
    let get_skipping_set = get_skippings.clone();
    let skip_to_end_set = skip_to_ends.clone();
    set(
        R::GetSkipping,
        if get_skippings.is_empty() {
            on_x("()Z")
        } else {
            get_skippings.into_iter().map(RoleMember::Method).collect()
        },
    );
    set(
        R::SkipToGroupEnd,
        if skip_to_ends.is_empty() {
            on_x("()V")
        } else {
            skip_to_ends.into_iter().map(RoleMember::Method).collect()
        },
    );
    set(
        R::RememberedValue,
        if remembered_vals.is_empty() {
            on_x("()Ljava/lang/Object;")
        } else {
            remembered_vals
                .iter()
                .copied()
                .map(RoleMember::Method)
                .collect()
        },
    );
    set(
        R::ChangedInstance,
        if changed_inst.is_empty() {
            on_x("(Ljava/lang/Object;)Z")
        } else {
            changed_inst.into_iter().map(RoleMember::Method).collect()
        },
    );

    // `startReplaceGroup`, `startMovableGroup`, `joinKey`: match called composer methods (unique
    // descriptor on `Composer` and `ComposerImpl`), falling back to `on_x` when not devirtualized.
    let called_or_x = |desc: &str| -> Vec<RoleMember> {
        let called: Vec<RoleMember> = called_by_desc
            .get(desc)
            .map(|ms| ms.iter().copied().map(RoleMember::Method).collect())
            .unwrap_or_default();
        if !called.is_empty() {
            called
        } else if !devirtualized {
            on_x(desc)
        } else {
            Vec::new()
        }
    };
    set(R::StartReplaceGroup, called_or_x("(I)V"));
    set(R::StartMovableGroup, called_or_x("(ILjava/lang/Object;)V"));
    set(
        R::JoinKey,
        called_or_x("(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"),
    );
    set(R::Consume, resolve_consume(p, x));

    // Roles whose `Composer` interface method R8 may inline into a differently-named
    // `ComposerImpl` internal method (`updateRememberedValue -> updateValue`, `endReplaceGroup ->
    // end`): resolve from `x` directly only when not devirtualized onto `ComposerImpl`.
    if !devirtualized {
        for (role, desc) in [
            (R::StartDefaults, "()V"),
            (R::EndDefaults, "()V"),
            (R::GetDefaultsInvalid, "()Z"),
            (R::UpdateRememberedValue, "(Ljava/lang/Object;)V"),
            (R::EndReplaceGroup, "()V"),
            (R::EndMovableGroup, "()V"),
        ] {
            set(role, on_x(desc));
        }
    }

    if !should_executes.is_empty() {
        out.should_execute = should_executes.into_iter().collect();
    }

    if !out.get(R::Changed).is_resolved() {
        let mut slots_found: Vec<Vec<RoleMember>> = Vec::new();
        for prim in ["Z", "C", "B", "S", "I", "F", "J", "D"] {
            let ms: Vec<RoleMember> = changed_prims
                .get(prim)
                .map(|set| set.iter().copied().map(RoleMember::Method).collect())
                .unwrap_or_default();
            if !ms.is_empty() {
                slots_found.push(ms);
            } else if !devirtualized {
                slots_found.push(on_x(&format!("({prim})Z")));
            }
        }
        if !changed_obj.is_empty() {
            slots_found.push(changed_obj.into_iter().map(RoleMember::Method).collect());
        } else if !devirtualized {
            slots_found.push(on_x("(Ljava/lang/Object;)Z"));
        }
        out.set(R::Changed, slots(slots_found));
    }

    // `updateChangedFlags`: static `(I)I` called from restart lambdas right before re-invoking
    // a composable (argument computed via `x | 1`, result passed as trailing `int` to composable).
    if !out.get(R::UpdateChangedFlags).is_resolved() {
        let mut ucf: BTreeSet<MethodId> = BTreeSet::new();
        for lam_ty in restart_lambdas {
            let Some(lam_def) = p.class(lam_ty) else {
                continue;
            };
            for dm in &lam_def.methods {
                if dm.access.is_static() || dm.code.is_none() {
                    continue;
                }
                let Some((ps, _)) = shape::signature(p, dm.id) else {
                    continue;
                };
                if ps.len() != 2 {
                    continue;
                }
                let Some(ir) = cx.lift(dm.id) else {
                    continue;
                };
                let mut i_to_i_results: BTreeMap<ValueId, MethodId> = BTreeMap::new();
                for (kind, c, _, dst) in shape::calls(&ir) {
                    if kind == InvokeKind::Static && shape::proto_desc(p, c) == "(I)I" {
                        if let Some(d) = dst {
                            i_to_i_results.insert(d, c);
                        }
                    }
                }
                if i_to_i_results.is_empty() {
                    continue;
                }
                // Check which `(I)I` results feed a composable call (a method taking `x` + `int+`).
                for (_, callee, args, _) in shape::calls(&ir) {
                    let Some((cps, _)) = shape::signature(p, callee) else {
                        continue;
                    };
                    let c_ints = cps.iter().rev().take_while(|&&t| t == int).count();
                    let is_comp = c_ints > 0
                        && c_ints < cps.len()
                        && cps.get(cps.len() - c_ints - 1) == Some(&x);
                    if !is_comp {
                        continue;
                    }
                    for &arg in args {
                        if let Some(&cand) = i_to_i_results.get(&arg) {
                            ucf.insert(cand);
                        }
                    }
                }
            }
        }
        out.set(
            R::UpdateChangedFlags,
            one(ucf.into_iter().map(RoleMember::Method).collect()),
        );
    }

    // The static callees of the composables: the trace triple.
    let mut statics: BTreeMap<String, BTreeSet<MethodId>> = BTreeMap::new();
    for &m in &composables {
        for (_, c, kind) in p.callees(m) {
            if kind == InvokeKind::Static {
                statics
                    .entry(shape::proto_desc(p, c))
                    .or_default()
                    .insert(c);
            }
        }
    }
    let pick = |desc: &str| -> Vec<RoleMember> {
        statics
            .get(desc)
            .map(|ms| ms.iter().copied().map(RoleMember::Method).collect())
            .unwrap_or_default()
    };
    let mut set = |role: RuntimeRole, found: Vec<RoleMember>| {
        if !out.get(role).is_resolved() {
            out.set(role, one(found));
        }
    };
    set(R::TraceEventStart, pick("(IIILjava/lang/String;)V"));
    set(R::IsTraceInProgress, pick("()Z"));
    set(R::TraceEventEnd, pick("()V"));
    // getEmpty: the ()Object method of the type of X's static companion field.
    let companion = p
        .class(x)
        .and_then(|c| c.fields.iter().find(|f| f.is_static))
        .map(|f| s.field(f.id).ty);
    let mut empties: Vec<RoleMember> = companion
        .and_then(|t| p.class(t))
        .map(|c| {
            c.methods
                .iter()
                .filter(|d| shape::proto_desc(p, d.id) == "()Ljava/lang/Object;")
                .map(|d| RoleMember::Method(d.id))
                .collect()
        })
        .unwrap_or_default();
    if empties.is_empty() && !empty_getters.is_empty() {
        for &gm in &empty_getters {
            if let Some((cls, def)) = shape::method_def(p, gm) {
                if shape::code_units(p, def, cls).is_some_and(|n| n <= 8) {
                    if let Some(ir) = cx.lift(gm) {
                        if shape::returns(&ir)
                            && shape::returned(&ir).all(|v| {
                                matches!(shape::def_op(&ir, v), Some(Op::StaticGet { .. }))
                            })
                        {
                            empties.push(RoleMember::Method(gm));
                        }
                    }
                }
            }
        }
    }
    set(R::GetEmpty, empties);
    // The composable-lambda factories, by their parameter lists (pre-collected in `ProgramScan`).
    let remember_factories: Vec<RoleMember> = cx
        .scan
        .factory_remember
        .iter()
        .filter(|&&(tx, _)| tx == x)
        .map(|&(_, m)| RoleMember::Method(m))
        .collect();
    let composable_factories: Vec<RoleMember> = cx
        .scan
        .factory_composable
        .iter()
        .filter(|&&(tx, _)| tx == x)
        .map(|&(_, m)| RoleMember::Method(m))
        .collect();
    let instance_factories: Vec<RoleMember> = cx
        .scan
        .factory_instance
        .iter()
        .copied()
        .map(RoleMember::Method)
        .collect();
    set(R::RememberComposableLambda, remember_factories);
    set(R::ComposableLambda, composable_factories);
    set(R::ComposableLambdaInstance, instance_factories);

    // Disambiguate `traceEventEnd`, `getDefaultsInvalid`, `startDefaults`, `endDefaults`,
    // `endReplaceGroup`, and `endMovableGroup` from CFG context when descriptor-only lookup was
    // ambiguous (e.g. obfuscated Compose 1.7+/1.8+ APKs like mobywatel and chatgpt).
    resolve_compose_context_roles(
        cx,
        x,
        &composables,
        &all_x_ms,
        &get_skipping_set,
        &skip_to_end_set,
        out,
    );

    if !out.get(R::RememberComposableLambda).is_resolved()
        || !out.get(R::ComposableLambda).is_resolved()
    {
        resolve_composable_lambdas_by_shape(
            cx,
            x,
            &recv_types,
            &remembered_vals,
            &empty_fields,
            &empty_getters,
            out,
        );
    }
}

/// Disambiguates obfuscated Compose sub-roles (`traceEventEnd`, `getDefaultsInvalid`,
/// `startDefaults`, `endDefaults`, `endReplaceGroup`, `endMovableGroup`) from CFG context across
/// sampled composables when descriptor-only lookup on `Composer` was ambiguous.
fn resolve_compose_context_roles(
    cx: &mut Cx<'_, '_, '_>,
    composer_iface: TypeId,
    composables: &[MethodId],
    all_x_ms: &[MethodId],
    get_skippings: &BTreeSet<MethodId>,
    skip_to_ends: &BTreeSet<MethodId>,
    out: &mut RuntimeMap,
) {
    let p = cx.program;
    let s = p.symbols();
    // Only promote interface methods on `composer_iface` into `RuntimeMap` roles that R8 may
    // otherwise inline into differently-named `ComposerImpl` internals (e.g. `endReplaceGroup` ->
    // `ComposerImpl.end()`); per-method `ComposeRoles::disambiguate_from_ir` handles those.
    let is_on_iface = |m: MethodId| s.method(m).class == composer_iface;

    // 1. `traceEventEnd()V`: sole static `()V` call inside `if (isTraceInProgress()) { ... }`.
    let trace_in_prog: BTreeSet<MethodId> = out.methods(R::IsTraceInProgress).into_iter().collect();
    let trace_start: BTreeSet<MethodId> = out.methods(R::TraceEventStart).into_iter().collect();
    if !out.get(R::TraceEventEnd).is_resolved() && !trace_in_prog.is_empty() {
        let mut te_ends: BTreeSet<MethodId> = BTreeSet::new();
        for &m in composables {
            let Some(ir) = cx.lift(m) else { continue };
            for b in &ir.blocks {
                let Terminator::If {
                    cond,
                    lhs,
                    rhs: None,
                    then_,
                    else_,
                } = b.term
                else {
                    continue;
                };
                let Some(Op::Invoke {
                    target: InvokeTarget::Method(tm),
                    ..
                }) = shape::def_op(&ir, lhs)
                else {
                    continue;
                };
                if !trace_in_prog.contains(tm) {
                    continue;
                }
                let taken = match cond {
                    Cond::Ne => then_,
                    Cond::Eq => else_,
                    _ => continue,
                };
                if let Some(tb) = ir.block(taken) {
                    let calls: Vec<MethodId> = tb
                        .insts
                        .iter()
                        .filter_map(|&ii| match ir.inst(ii)?.op {
                            Op::Invoke {
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(cm),
                                ..
                            } => Some(cm),
                            _ => None,
                        })
                        .collect();
                    if let [only] = calls.as_slice() {
                        if shape::proto_desc(p, *only) == "()V" && !trace_start.contains(only) {
                            te_ends.insert(*only);
                        }
                    }
                }
            }
        }
        if !te_ends.is_empty() {
            let res = one(te_ends.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                out.set(R::TraceEventEnd, res);
            }
        }
    }

    // 2. `getDefaultsInvalid()Z`, `startDefaults()V`, `endDefaults()V` from defaulted composables.
    if !skip_to_ends.is_empty()
        && (!out.get(R::GetDefaultsInvalid).is_resolved()
            || !out.get(R::StartDefaults).is_resolved()
            || !out.get(R::EndDefaults).is_resolved())
    {
        let int_ty = s.lookup_type("I");
        let defaulted_ms: Vec<MethodId> = all_x_ms
            .iter()
            .copied()
            .filter(|&m| {
                int_ty.is_some_and(|it| {
                    shape::signature(p, m).is_some_and(|(ps, _)| {
                        ps.iter().rev().take_while(|&&t| t == it).count() >= 2
                    })
                })
            })
            .take(32)
            .collect();
        let mut gdi_cands: BTreeSet<MethodId> = BTreeSet::new();
        let mut sd_cands: BTreeSet<MethodId> = BTreeSet::new();
        let mut ed_cands: BTreeSet<MethodId> = BTreeSet::new();

        for m in defaulted_ms {
            let Some(ir) = cx.lift(m) else { continue };
            let mut local_gdi: BTreeSet<MethodId> = BTreeSet::new();
            let mut gdi_blocks: BTreeSet<dexrs_ir::BlockId> = BTreeSet::new();
            for (bi, b) in ir.blocks.iter().enumerate() {
                let Terminator::If {
                    cond,
                    lhs,
                    rhs: None,
                    then_,
                    else_,
                } = b.term
                else {
                    continue;
                };
                let Some(Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    ..
                }) = shape::def_op(&ir, lhs)
                else {
                    continue;
                };
                if !is_on_iface(*cm)
                    || shape::proto_desc(p, *cm) != "()Z"
                    || get_skippings.contains(cm)
                {
                    continue;
                }
                let false_bb = match cond {
                    Cond::Eq => then_,
                    Cond::Ne => else_,
                    _ => continue,
                };
                let calls_skip_with_masks = ir.block(false_bb).is_some_and(|sb| {
                    let mut saw_skip = false;
                    for &ii in &sb.insts {
                        let Some(inst) = ir.inst(ii) else {
                            return false;
                        };
                        match inst.op {
                            Op::Invoke {
                                target: InvokeTarget::Method(sm),
                                ..
                            } if skip_to_ends.contains(&sm) => {
                                if saw_skip {
                                    return false;
                                }
                                saw_skip = true;
                            }
                            Op::Const { .. }
                            | Op::Phi { .. }
                            | Op::Binary {
                                op: BinOp::And | BinOp::Or | BinOp::Shl | BinOp::Shr | BinOp::Ushr,
                                ..
                            } => {}
                            _ => return false,
                        }
                    }
                    saw_skip
                });
                if calls_skip_with_masks {
                    local_gdi.insert(*cm);
                    gdi_cands.insert(*cm);
                    if let Ok(idx) = u32::try_from(bi) {
                        gdi_blocks.insert(dexrs_ir::BlockId(idx));
                    }
                }
            }
            if local_gdi.is_empty() {
                continue;
            }
            // Find `startDefaults()V`: `()V` call on composer right before `($changed & 1) == 0`
            // whose non-zero edge goes to a `gdi_blocks` block.
            let mut local_sd: BTreeSet<MethodId> = BTreeSet::new();
            for b in &ir.blocks {
                let Terminator::If {
                    lhs, then_, else_, ..
                } = b.term
                else {
                    continue;
                };
                let goes_to_gdi = gdi_blocks.contains(&then_) || gdi_blocks.contains(&else_);
                if !goes_to_gdi {
                    continue;
                }
                let tests_bit1 = matches!(
                    shape::def_op(&ir, lhs),
                    Some(Op::Binary { op: BinOp::And, lhs: al, rhs: ar, .. })
                        if matches!(
                            shape::def_op(&ir, *ar),
                            Some(Op::Const { value: ConstValue::I32(1), .. })
                        ) || matches!(
                            shape::def_op(&ir, *al),
                            Some(Op::Const { value: ConstValue::I32(1), .. })
                        )
                );
                if !tests_bit1 {
                    continue;
                }
                for &ii in b.insts.iter().rev() {
                    if let Some(Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    }) = ir.inst(ii).map(|i| i.op)
                    {
                        if is_on_iface(cm)
                            && shape::proto_desc(p, cm) == "()V"
                            && !skip_to_ends.contains(&cm)
                        {
                            local_sd.insert(cm);
                            sd_cands.insert(cm);
                            break;
                        }
                    }
                }
            }
            // Find `endDefaults()V`: `()V` call on composer directly before `isTraceInProgress()`
            // whose taken branch calls `traceEventStart` (not `traceEventEnd`, avoiding false
            // matches on `endReplaceGroup()` before the trailing `traceEventEnd()`).
            if !local_sd.is_empty() && !trace_in_prog.is_empty() {
                for b in &ir.blocks {
                    let Terminator::If {
                        cond: t_cond @ (Cond::Eq | Cond::Ne),
                        lhs: t_lhs,
                        rhs: None,
                        then_: t_then,
                        else_: t_else,
                    } = b.term
                    else {
                        continue;
                    };
                    let taken_bb = match t_cond {
                        Cond::Ne => t_then,
                        Cond::Eq => t_else,
                        _ => continue,
                    };
                    let taken_calls_start = ir.block(taken_bb).is_some_and(|tb| {
                        tb.insts.iter().any(|&ii| {
                            matches!(
                                ir.inst(ii).map(|i| i.op),
                                Some(Op::Invoke { target: InvokeTarget::Method(cm), .. })
                                    if trace_start.contains(&cm)
                            )
                        })
                    });
                    if !taken_calls_start {
                        continue;
                    }
                    let mut last_void: Option<MethodId> = None;
                    for &ii in &b.insts {
                        if let Some(Op::Invoke {
                            dst,
                            target: InvokeTarget::Method(cm),
                            ..
                        }) = ir.inst(ii).map(|i| i.op)
                        {
                            if trace_in_prog.contains(&cm) && dst == Some(t_lhs) {
                                if let Some(ed) = last_void {
                                    ed_cands.insert(ed);
                                }
                                break;
                            }
                            if is_on_iface(cm)
                                && shape::proto_desc(p, cm) == "()V"
                                && !skip_to_ends.contains(&cm)
                                && !local_sd.contains(&cm)
                            {
                                last_void = Some(cm);
                            }
                        }
                    }
                }
            }
        }
        if !out.get(R::GetDefaultsInvalid).is_resolved() && !gdi_cands.is_empty() {
            let res = one(gdi_cands.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                out.set(R::GetDefaultsInvalid, res);
            }
        }
        if !out.get(R::StartDefaults).is_resolved() && !sd_cands.is_empty() {
            let res = one(sd_cands.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                out.set(R::StartDefaults, res);
            }
        }
        if !out.get(R::EndDefaults).is_resolved() && !ed_cands.is_empty() {
            let res = one(ed_cands.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                out.set(R::EndDefaults, res);
            }
        }
    }

    // 3. `endReplaceGroup()V` and `endMovableGroup()V` via CFG nesting balance.
    let mut excluded_voids: BTreeSet<MethodId> = skip_to_ends.clone();
    excluded_voids.extend(out.methods(R::StartDefaults));
    excluded_voids.extend(out.methods(R::EndDefaults));
    excluded_voids.extend(out.methods(R::EndReplaceGroup));
    excluded_voids.extend(out.methods(R::EndMovableGroup));

    for (start_role, end_role) in [
        (R::StartReplaceGroup, R::EndReplaceGroup),
        (R::StartMovableGroup, R::EndMovableGroup),
    ] {
        if out.get(end_role).is_resolved() {
            continue;
        }
        let starts: BTreeSet<MethodId> = out.methods(start_role).into_iter().collect();
        if starts.is_empty() {
            continue;
        }
        let mut sample_ms: Vec<MethodId> = Vec::new();
        for &sm in &starts {
            for site in p.xrefs_to_method(sm).iter().take(24) {
                if !sample_ms.contains(&site.method) {
                    sample_ms.push(site.method);
                    if sample_ms.len() >= 24 {
                        break;
                    }
                }
            }
            if sample_ms.len() >= 24 {
                break;
            }
        }
        let start_xref_total: usize = starts.iter().map(|&sm| p.xrefs_to_method(sm).len()).sum();
        let mut balanced_cands: BTreeSet<MethodId> = BTreeSet::new();
        for m in sample_ms {
            let Some(ir) = cx.lift(m) else { continue };
            let mut voids: BTreeSet<MethodId> = BTreeSet::new();
            for (_, c, _, _) in shape::calls(&ir) {
                if is_on_iface(c)
                    && shape::proto_desc(p, c) == "()V"
                    && !excluded_voids.contains(&c)
                {
                    // Guard against unrelated high-frequency Composer methods (e.g.
                    // `startReusableNode` on chatgpt) accidentally matching a single call count:
                    // a true group-end method cannot vastly outnumber its start method, and its
                    // callers outside `Composer`/`ComposerImpl` must also call `starts`.
                    let c_xrefs = p.xrefs_to_method(c);
                    if c_xrefs.len() > start_xref_total.saturating_mul(3).saturating_add(4) {
                        continue;
                    }
                    let all_sampled_callers_call_start = c_xrefs.iter().take(16).all(|site| {
                        let caller_cls = s.method(site.method).class;
                        caller_cls == composer_iface
                            || p.callees(site.method)
                                .any(|(_, cal, _)| starts.contains(&cal))
                    });
                    if all_sampled_callers_call_start {
                        voids.insert(c);
                    }
                }
            }
            let matching: Vec<MethodId> = voids
                .into_iter()
                .filter(|&cand| balances_group_in_ir(&ir, &starts, cand))
                .collect();
            if let [only] = matching.as_slice() {
                balanced_cands.insert(*only);
            }
        }
        if !balanced_cands.is_empty() {
            let res = one(balanced_cands.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                excluded_voids.extend(res.members().iter().filter_map(|m| match m {
                    RoleMember::Method(id) => Some(*id),
                    _ => None,
                }));
                out.set(end_role, res);
            }
        }
    }

    // 4. `getSkipping()Z` when Compose 1.8+ `shouldExecute` dominated the sampled composables:
    //    scan `()Z` methods on `composer_iface` (excluding `getDefaultsInvalid`) via their own
    //    xrefs for the unique method whose true branch calls only `skipToGroupEnd()V`.
    if !out.get(R::GetSkipping).is_resolved() && !skip_to_ends.is_empty() {
        let gdi_set: BTreeSet<MethodId> = out.methods(R::GetDefaultsInvalid).into_iter().collect();
        let mut gs_cands: BTreeSet<MethodId> = BTreeSet::new();
        for &m in all_x_ms {
            if !is_on_iface(m) || gdi_set.contains(&m) || shape::proto_desc(p, m) != "()Z" {
                continue;
            }
            for site in p.xrefs_to_method(m).iter().take(16) {
                let Some(ir) = cx.lift(site.method) else {
                    continue;
                };
                for b in &ir.blocks {
                    let Terminator::If {
                        cond,
                        lhs,
                        rhs: None,
                        then_,
                        else_,
                    } = b.term
                    else {
                        continue;
                    };
                    let Some(Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    }) = shape::def_op(&ir, lhs)
                    else {
                        continue;
                    };
                    if *cm != m {
                        continue;
                    }
                    let skip_bb = match cond {
                        Cond::Ne => then_,
                        Cond::Eq => else_,
                        _ => continue,
                    };
                    if let Some(sb) = ir.block(skip_bb) {
                        let calls_in_sb: Vec<MethodId> = sb
                            .insts
                            .iter()
                            .filter_map(|&ii| match ir.inst(ii)?.op {
                                Op::Invoke {
                                    target: InvokeTarget::Method(c2),
                                    ..
                                } => Some(c2),
                                _ => None,
                            })
                            .collect();
                        if let [only] = calls_in_sb.as_slice() {
                            if skip_to_ends.contains(only) {
                                gs_cands.insert(m);
                                break;
                            }
                        }
                    }
                }
                if gs_cands.contains(&m) {
                    break;
                }
            }
        }
        if !gs_cands.is_empty() {
            let res = one(gs_cands.into_iter().map(RoleMember::Method).collect());
            if res.is_resolved() {
                out.set(R::GetSkipping, res);
            }
        }
    }

    // 5. Secondary `startReplaceableGroup(I)V` / `endReplaceableGroup()V` pair on `Composer`:
    //    Compose 1.8 keeps both `startReplaceGroup`/`endReplaceGroup` and deprecated
    //    `startReplaceableGroup`/`endReplaceableGroup` for precompiled libraries (e.g. Lottie).
    //    Only run when both roles were resolved by `Shape` (never overwrite exact-name
    //    resolutions, which already include `startReplaceableGroup`/`endReplaceableGroup`).
    if matches!(
        (out.get(R::StartReplaceGroup), out.get(R::EndReplaceGroup)),
        (
            RoleResolution::Resolved {
                by: ResolvedBy::Shape,
                ..
            },
            RoleResolution::Resolved {
                by: ResolvedBy::Shape,
                ..
            }
        )
    ) {
        let mut sr_ms: Vec<MethodId> = out.methods(R::StartReplaceGroup);
        let mut er_ms: Vec<MethodId> = out.methods(R::EndReplaceGroup);
        let existing_starts: BTreeSet<MethodId> = sr_ms.iter().copied().collect();
        let mut extra_pairs: Vec<(MethodId, MethodId)> = Vec::new();
        for &cand_start in all_x_ms {
            if !is_on_iface(cand_start)
                || existing_starts.contains(&cand_start)
                || shape::proto_desc(p, cand_start) != "(I)V"
            {
                continue;
            }
            let xrefs = p.xrefs_to_method(cand_start);
            if xrefs.is_empty() {
                continue;
            }
            let single_start: BTreeSet<MethodId> = [cand_start].into_iter().collect();
            let mut end_cands: BTreeSet<MethodId> = BTreeSet::new();
            let mut sample_ms: Vec<MethodId> = Vec::new();
            for site in xrefs.iter().take(16) {
                if !sample_ms.contains(&site.method) {
                    sample_ms.push(site.method);
                }
            }
            let mut saw_non_const_key = false;
            for m in sample_ms {
                let Some(ir) = cx.lift(m) else { continue };
                let mut has_const_key = false;
                let mut has_non_const_key = false;
                let mut voids: BTreeSet<MethodId> = BTreeSet::new();
                for (_, c, args, _) in shape::calls(&ir) {
                    if c == cand_start {
                        // `startReplaceableGroup(key: Int)` always takes a compile-time constant
                        // `i32` group key at composable call sites; runtime-arg `(I)V` methods
                        // like `endToMarker(marker)` never do.
                        if args.get(1).is_some_and(|&a| {
                            matches!(
                                shape::def_op(&ir, a),
                                Some(Op::Const {
                                    value: ConstValue::I32(_),
                                    ..
                                })
                            )
                        }) {
                            has_const_key = true;
                        } else {
                            has_non_const_key = true;
                        }
                        continue;
                    }
                    if is_on_iface(c)
                        && shape::proto_desc(p, c) == "()V"
                        && !excluded_voids.contains(&c)
                    {
                        let c_xrefs = p.xrefs_to_method(c);
                        if c_xrefs.len() > xrefs.len().saturating_mul(3).saturating_add(4) {
                            continue;
                        }
                        let all_call_start = c_xrefs.iter().take(16).all(|site| {
                            let caller_cls = s.method(site.method).class;
                            caller_cls == composer_iface
                                || p.callees(site.method).any(|(_, cal, _)| cal == cand_start)
                        });
                        if all_call_start {
                            voids.insert(c);
                        }
                    }
                }
                if has_non_const_key {
                    if s.method(m).class != composer_iface {
                        saw_non_const_key = true;
                        break;
                    }
                    continue;
                }
                if !has_const_key {
                    continue;
                }
                let matching: Vec<MethodId> = voids
                    .into_iter()
                    .filter(|&cand_end| balances_group_in_ir(&ir, &single_start, cand_end))
                    .collect();
                if let [only] = matching.as_slice() {
                    end_cands.insert(*only);
                }
            }
            if !saw_non_const_key && end_cands.len() == 1 {
                if let Some(&only_end) = end_cands.iter().next() {
                    extra_pairs.push((cand_start, only_end));
                }
            }
        }
        if !extra_pairs.is_empty() {
            for (st, en) in extra_pairs {
                sr_ms.push(st);
                er_ms.push(en);
                excluded_voids.insert(en);
            }
            sr_ms.sort_unstable();
            sr_ms.dedup();
            er_ms.sort_unstable();
            er_ms.dedup();
            out.set(
                R::StartReplaceGroup,
                RoleResolution::Resolved {
                    members: sr_ms.into_iter().map(RoleMember::Method).collect(),
                    by: ResolvedBy::Shape,
                },
            );
            out.set(
                R::EndReplaceGroup,
                RoleResolution::Resolved {
                    members: er_ms.into_iter().map(RoleMember::Method).collect(),
                    by: ResolvedBy::Shape,
                },
            );
        }
    }
}

/// Checks whether `end_m` balances every call to a method in `starts` across `ir`'s CFG
/// (nesting depth never goes negative and returns to 0 on every `Return`).
fn balances_group_in_ir(ir: &MethodIr, starts: &BTreeSet<MethodId>, end_m: MethodId) -> bool {
    let mut entry_depth: BTreeMap<dexrs_ir::BlockId, usize> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::new();
    entry_depth.insert(ir.entry, 0);
    queue.push_back(ir.entry);
    let mut saw_end = false;

    while let Some(bid) = queue.pop_front() {
        let Some(&d0) = entry_depth.get(&bid) else {
            continue;
        };
        let mut depth = d0;
        let Some(blk) = ir.block(bid) else {
            return false;
        };
        for &ii in &blk.insts {
            if let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            }) = ir.inst(ii).map(|i| i.op)
            {
                if starts.contains(&m) {
                    depth = depth.saturating_add(1);
                } else if m == end_m {
                    let Some(d) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = d;
                    saw_end = true;
                }
            }
        }
        match blk.term {
            Terminator::Return(_) => {
                if depth != 0 {
                    return false;
                }
            }
            Terminator::Throw(_) | Terminator::Unreachable => {}
            Terminator::Goto(t) => {
                if let Some(&prev) = entry_depth.get(&t) {
                    if prev != depth {
                        return false;
                    }
                } else {
                    entry_depth.insert(t, depth);
                    queue.push_back(t);
                }
            }
            Terminator::If { then_, else_, .. } => {
                for t in [then_, else_] {
                    if let Some(&prev) = entry_depth.get(&t) {
                        if prev != depth {
                            return false;
                        }
                    } else {
                        entry_depth.insert(t, depth);
                        queue.push_back(t);
                    }
                }
            }
            Terminator::Switch { table, default, .. } => {
                let mut succs = vec![default];
                if let Some(st) = ir.switch_tables.get(table.index()) {
                    succs.extend(st.cases.iter().map(|c| c.target));
                }
                for t in succs {
                    if let Some(&prev) = entry_depth.get(&t) {
                        if prev != depth {
                            return false;
                        }
                    } else {
                        entry_depth.insert(t, depth);
                        queue.push_back(t);
                    }
                }
            }
        }
    }
    saw_end
}

/// Resolves `Composer.consume(CompositionLocal)Object` strictly on the `Composer` interface `x`
/// (never concrete `ComposerImpl`, so `ComposerImpl.getNode(SlotReader)Object` is never matched):
/// the unique abstract interface method `(L<T>;)Ljava/lang/Object;` where `T != Object` and
/// `T != String`.
fn resolve_consume(p: &Program<'_>, x: TypeId) -> Vec<RoleMember> {
    let s = p.symbols();
    let obj_ty = p.object_type();
    let str_ty = s.lookup_type(STR);
    p.class(x)
        .filter(|c| c.access.is_interface())
        .map(|c| {
            c.methods
                .iter()
                .filter(|d| {
                    d.access.is_abstract()
                        && shape::signature(p, d.id).is_some_and(|(ps, ret)| {
                            matches!(
                                ps,
                                &[arg] if ret == obj_ty
                                    && s.is_class(arg)
                                    && arg != obj_ty
                                    && Some(arg) != str_ty
                            )
                        })
                })
                .map(|d| RoleMember::Method(d.id))
                .collect()
        })
        .unwrap_or_default()
}

/// Matches R8-shrunk `rememberComposableLambda` and `composableLambda` by IR body shape
/// (`Composer.rememberedValue()`, compare against `Empty` field/getter, `new ComposableLambdaImpl`,
/// `Composer.updateRememberedValue`), supporting R8-dropped `boolean tracked` / `int $changed`
/// and narrowed `Function` / `Lambda` / `FunctionN` parameters.
fn resolve_composable_lambdas_by_shape(
    cx: &mut Cx<'_, '_, '_>,
    x: TypeId,
    base_recv_types: &BTreeSet<TypeId>,
    seen_rem_vals: &BTreeSet<MethodId>,
    empty_fields: &BTreeSet<FieldId>,
    empty_getters: &BTreeSet<MethodId>,
    out: &mut RuntimeMap,
) {
    let p = cx.program;
    let s = p.symbols();
    let obj_ty = p.object_type();
    let str_ty = s.lookup_type(STR);
    let Some(int_ty) = s.lookup_type("I") else {
        return;
    };
    let bool_ty = s.lookup_type("Z");
    let void_ty = s.lookup_type("V");

    let mut recv_types = base_recv_types.clone();
    recv_types.insert(x);
    for &cid in p.implementers(x) {
        if let Some(def) = p.get_class_by_id(cid) {
            recv_types.insert(def.ty);
        }
    }

    let family: BTreeSet<TypeId> = out.types(R::FunctionFamily).into_iter().collect();
    let lambda_ty = out.types(R::Lambda).first().copied();

    // Collect every `rememberedValue()Object` method across `Composer` and its implementers.
    let mut rem_methods: BTreeSet<MethodId> = seen_rem_vals.clone();
    rem_methods.extend(out.methods(R::RememberedValue));
    let mut rem_names: BTreeSet<(String, ProtoId)> = BTreeSet::new();
    for &rm in &rem_methods {
        rem_names.insert((shape::name(p, rm).to_owned(), s.method(rm).proto));
    }
    for &rt in &recv_types {
        for (nm, proto) in &rem_names {
            if let Some(m) = s.lookup_method(rt, nm, *proto) {
                rem_methods.insert(m);
            }
        }
    }
    if rem_methods.is_empty() {
        if let Some(c) = p.class(x) {
            for d in &c.methods {
                if shape::proto_desc(p, d.id) == "()Ljava/lang/Object;" {
                    rem_methods.insert(d.id);
                    let nm = shape::name(p, d.id);
                    let proto = s.method(d.id).proto;
                    for &rt in &recv_types {
                        if let Some(m) = s.lookup_method(rt, nm, proto) {
                            rem_methods.insert(m);
                        }
                    }
                }
            }
        }
    }
    if rem_methods.is_empty() {
        return;
    }

    let mut get_empty_methods: BTreeSet<MethodId> = empty_getters.clone();
    get_empty_methods.extend(out.methods(R::GetEmpty));

    let is_block_param = |t: TypeId| -> bool {
        t == obj_ty
            || family.contains(&t)
            || lambda_ty == Some(t)
            || p.class(t)
                .is_some_and(|c| c.interfaces.iter().any(|itf| family.contains(itf)))
    };

    // Pre-filter via xrefs to `rememberedValue()` so unrelated methods are never lifted.
    let mut candidates: BTreeSet<MethodId> = BTreeSet::new();
    for &rm in &rem_methods {
        for site in p.xrefs_to_method(rm) {
            candidates.insert(site.method);
        }
    }

    let mut rem_comp_lam: Vec<RoleMember> = Vec::new();
    let mut comp_lam: Vec<RoleMember> = Vec::new();
    let mut upd_rem_cands: BTreeSet<MethodId> = BTreeSet::new();

    for m in candidates {
        let Some((cls, def)) = shape::method_def(p, m) else {
            continue;
        };
        if !def.access.is_static() || shape::code_units(p, def, cls).is_none_or(|n| n > SMALL) {
            continue;
        }
        let Some((ps, ret)) = shape::signature(p, m) else {
            continue;
        };
        if !s.is_class(ret) || ret == obj_ty || Some(ret) == str_ty || recv_types.contains(&ret) {
            continue;
        }
        if !(3..=5).contains(&ps.len()) {
            continue;
        }
        let mut comp_idx: Option<usize> = None;
        let mut n_comp = 0usize;
        let mut n_int = 0usize;
        let mut n_bool = 0usize;
        let mut n_block = 0usize;
        let mut other = false;
        for (idx, &pt) in ps.iter().enumerate() {
            if recv_types.contains(&pt) {
                n_comp += 1;
                comp_idx = Some(idx);
            } else if pt == int_ty {
                n_int += 1;
            } else if bool_ty == Some(pt) {
                n_bool += 1;
            } else if is_block_param(pt) {
                n_block += 1;
            } else {
                other = true;
                break;
            }
        }
        let Some(comp_idx) = comp_idx else { continue };
        if other || n_comp != 1 || !(1..=2).contains(&n_int) || n_bool > 1 || n_block != 1 {
            continue;
        }
        let Some(ir) = cx.lift(m) else { continue };
        let Some(comp_p) = shape::param(&ir, comp_idx) else {
            continue;
        };
        let mut comp_vals: BTreeSet<ValueId> = BTreeSet::new();
        comp_vals.insert(comp_p);
        for inst in &ir.insts {
            if let Op::CheckCast { dst, obj, ty } = inst.op {
                if comp_vals.contains(&obj) && recv_types.contains(&ty) {
                    comp_vals.insert(dst);
                }
            }
        }

        // 1. Calls `composer.rememberedValue()` and compares its result against `Empty`.
        let mut slot_vals: Vec<ValueId> = Vec::new();
        for (_, callee, args, dst) in shape::calls(&ir) {
            let Some(d) = dst else { continue };
            let on_comp = args.first().is_some_and(|a| comp_vals.contains(a));
            if on_comp
                && (rem_methods.contains(&callee)
                    || (recv_types.contains(&s.method(callee).class)
                        && shape::proto_desc(p, callee) == "()Ljava/lang/Object;"))
            {
                slot_vals.push(d);
            }
        }
        if slot_vals.is_empty() {
            continue;
        }
        let compared_empty = ir.blocks.iter().any(|b| {
            let Terminator::If {
                cond: Cond::Eq | Cond::Ne,
                lhs,
                rhs: Some(rhs),
                ..
            } = b.term
            else {
                return false;
            };
            let other_v = if slot_vals.contains(&lhs) {
                rhs
            } else if slot_vals.contains(&rhs) {
                lhs
            } else {
                return false;
            };
            match shape::def_op(&ir, other_v) {
                Some(Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(f),
                    ..
                }) => {
                    if empty_fields.is_empty() {
                        p.field_def(*f).is_some_and(|(cls, fi)| {
                            cls.fields
                                .get(fi)
                                .is_some_and(|fd| fd.is_static && fd.access.is_final())
                        })
                    } else {
                        empty_fields.contains(f)
                    }
                }
                Some(Op::Invoke {
                    target: InvokeTarget::Method(gm),
                    ..
                }) => {
                    get_empty_methods.contains(gm)
                        || shape::proto_desc(p, *gm) == "()Ljava/lang/Object;"
                }
                _ => false,
            }
        });
        if !compared_empty {
            continue;
        }

        // 2. Allocates `new ComposableLambdaImpl(...)` implementing `ret` and a `FunctionFamily`
        //    interface.
        let mut new_impls: BTreeSet<ValueId> = BTreeSet::new();
        for inst in &ir.insts {
            if let Op::NewInstance { dst, ty } = inst.op {
                let fits_ret = ty == ret || p.is_subtype(ty, ret) == dexrs_model::Subtype::Yes;
                let fits_fn = family.is_empty()
                    || family
                        .iter()
                        .any(|&ft| p.is_subtype(ty, ft) == dexrs_model::Subtype::Yes);
                if fits_ret && fits_fn {
                    new_impls.insert(dst);
                }
            }
        }
        if new_impls.is_empty() {
            continue;
        }

        // 3. Calls `composer.updateRememberedValue(new_impl)` on `composer`.
        let mut upd_call: Option<MethodId> = None;
        let mut has_start_group = false;
        for (_, callee, args, _) in shape::calls(&ir) {
            if !args.first().is_some_and(|a| comp_vals.contains(a))
                || !recv_types.contains(&s.method(callee).class)
            {
                continue;
            }
            if let Some((&[arg_ty], cret)) = shape::signature(p, callee) {
                if Some(cret) == void_ty {
                    if arg_ty == int_ty {
                        has_start_group = true;
                    } else if s.is_reference(arg_ty)
                        && args
                            .get(1)
                            .is_some_and(|&v| new_impls.contains(&unwrap_casts(&ir, v)))
                    {
                        upd_call = Some(callee);
                    }
                }
            }
        }
        let Some(upd_m) = upd_call else { continue };

        if has_start_group {
            comp_lam.push(RoleMember::Method(m));
        } else {
            rem_comp_lam.push(RoleMember::Method(m));
        }
        // Only record `UpdateRememberedValue` when on the `Composer` interface itself (or a tiny
        // forwarding stub on `ComposerImpl`), never `ComposerImpl.updateValue`.
        if s.method(upd_m).class == x || is_update_remembered_stub(cx, upd_m) {
            upd_rem_cands.insert(upd_m);
        }
    }

    if !out.get(R::RememberComposableLambda).is_resolved() && !rem_comp_lam.is_empty() {
        out.set(R::RememberComposableLambda, one(rem_comp_lam));
    }
    if !out.get(R::ComposableLambda).is_resolved() && !comp_lam.is_empty() {
        out.set(R::ComposableLambda, one(comp_lam));
    }
    if !out.get(R::UpdateRememberedValue).is_resolved() && !upd_rem_cands.is_empty() {
        out.set(
            R::UpdateRememberedValue,
            one(upd_rem_cands.into_iter().map(RoleMember::Method).collect()),
        );
    }
}

/// Whether `m` on `ComposerImpl` is a tiny forwarding stub (`updateRememberedValue(Object)` ->
/// `updateCachedValue(Object)`), distinguishing it from an R8-inlined `updateValue(Object)` or
/// `updateCachedValue(Object)` body.
fn is_update_remembered_stub(cx: &mut Cx<'_, '_, '_>, m: MethodId) -> bool {
    let p = cx.program;
    let s = p.symbols();
    let Some((cls, def)) = shape::method_def(p, m) else {
        return false;
    };
    if shape::code_units(p, def, cls).is_none_or(|n| n > 8) {
        return false;
    }
    let Some(ir) = cx.lift(m) else {
        return false;
    };
    if ir.blocks.len() != 1 {
        return false;
    }
    let has_other_ops = ir.insts.iter().any(|i| {
        matches!(
            i.op,
            Op::InstanceOf { .. }
                | Op::InstanceGet { .. }
                | Op::InstancePut { .. }
                | Op::StaticGet { .. }
                | Op::StaticPut { .. }
                | Op::NewInstance { .. }
        )
    });
    if has_other_ops {
        return false;
    }
    let calls: Vec<MethodId> = shape::calls(&ir).map(|(_, c, _, _)| c).collect();
    matches!(
        calls.as_slice(),
        [only]
            if *only != m
                && s.method(*only).class == cls.ty
                && shape::proto_desc(p, *only) == "(Ljava/lang/Object;)V"
    )
}

/// Whether `m`'s first call on its parameter of type `x` (including through an `Op::CheckCast`
/// to an implementer `impl_ty` of `x` when R8 devirtualizes `Composer` -> `ComposerImpl`) takes
/// an `int` constant and returns `x` or `impl_ty`. Returns that `startRestartGroup` method id.
fn first_call_on(
    cx: &mut Cx<'_, '_, '_>,
    m: MethodId,
    x: TypeId,
    impl_tys: &BTreeSet<TypeId>,
) -> Option<MethodId> {
    let p = cx.program;
    let (params, _) = shape::signature(p, m)?;
    let xi = params.iter().rposition(|&t| t == x)?;
    let ir = cx.lift(m)?;
    let xv = shape::param(&ir, xi)?;
    let entry = ir.block(ir.entry)?;
    // Map each SSA alias of `xv` (either `xv` itself or `check-cast xv, impl_ty`) to its type.
    let mut composer_vals: BTreeMap<ValueId, TypeId> = BTreeMap::new();
    composer_vals.insert(xv, x);
    let mut seen_invokes = 0usize;
    for &i in &entry.insts {
        let Some(inst) = ir.inst(i) else { continue };
        match inst.op {
            Op::CheckCast {
                dst,
                obj: value,
                ty,
            } => {
                if composer_vals.contains_key(&value) && (ty == x || impl_tys.contains(&ty)) {
                    composer_vals.insert(dst, ty);
                }
            }
            Op::Invoke {
                target: InvokeTarget::Method(c),
                args,
                ..
            } => {
                let args = ir.operands_of(args);
                if let Some(&recv_ty) = args.first().and_then(|a| composer_vals.get(a)) {
                    let int_const = args.get(1).is_some_and(|&a| {
                        matches!(
                            shape::def_op(&ir, a),
                            Some(Op::Const {
                                value: ConstValue::I32(_),
                                ..
                            })
                        )
                    });
                    let returns_ok = shape::signature(p, c)
                        .is_some_and(|(ps, r)| ps.len() == 1 && (r == x || r == recv_ty));
                    if int_const && returns_ok {
                        return Some(c);
                    }
                }
                seen_invokes += 1;
                if seen_invokes >= 6 {
                    break;
                }
            }
            _ => {}
        }
    }
    None
}

/// Resolves every role (`docs/KOTLIN.md` §2.2).
pub(crate) fn resolve(
    program: &Program<'_>,
    lib: &LibraryMetadata,
    lifter: &mut Lifter<'_>,
) -> RuntimeMap {
    let mut map = RuntimeMap::default();
    for &role in RuntimeRole::ALL {
        if let Some(r) = by_name(program, lib, role) {
            map.set(role, r);
        }
    }
    let scan = ProgramScan::build(program);
    let mut cx = Cx {
        program,
        lifter,
        scan,
        summaries: HashMap::new(),
    };
    let unresolved = |map: &RuntimeMap, r: RuntimeRole| !map.get(r).is_resolved();
    let need_null = RuntimeRole::NULL_CHECKS
        .iter()
        .any(|&r| unresolved(&map, r));
    let mut null_found = BTreeMap::new();
    if need_null {
        null_found = null_checks(&mut cx);
        for &r in RuntimeRole::NULL_CHECKS {
            if r != R::CheckNotNullMessage && unresolved(&map, r) {
                map.set(r, one(null_found.get(&r).cloned().unwrap_or_default()));
            }
        }
    }
    macro_rules! shape_one {
        ($role:expr, $f:expr) => {
            if unresolved(&map, $role) {
                let found = $f;
                map.set($role, one(found));
            }
        };
    }
    macro_rules! shape_slots {
        ($role:expr, $f:expr) => {
            if unresolved(&map, $role) {
                let found = $f;
                map.set($role, slots(found));
            }
        };
    }
    shape_one!(R::ThrowUninitializedProperty, throw_uninitialized(&mut cx));
    shape_slots!(R::AreEqualIeee, are_equal_ieee(&mut cx));
    // Collect classes holding any already-uniquely-resolved Intrinsics member, used ONLY as a
    // tie-breaker when multiple byte-for-byte identical helpers (e.g. Glide/Play Services
    // copies of `a == null ? b == null : a.equals(b)`, or third-party `checkNotNull(Object, String)`)
    // match a tiny Intrinsics shape.
    let intrinsics_classes: BTreeSet<TypeId> = [
        R::CheckNotNullParameter,
        R::CheckParameterIsNotNull,
        R::CheckNotNullExpressionValue,
        R::CheckExpressionValueIsNotNull,
        R::CheckNotNull,
        R::CheckNotNullMessage,
        R::ThrowUninitializedProperty,
        R::AreEqualIeee,
    ]
    .iter()
    .flat_map(|&r| map.methods(r))
    .map(|m| program.symbols().method(m).class)
    .collect();
    let tie_break = |found: Vec<RoleMember>| -> Vec<RoleMember> {
        if found.len() <= 1 || intrinsics_classes.is_empty() {
            return found;
        }
        let in_intrinsics: Vec<RoleMember> = found
            .iter()
            .copied()
            .filter(|m| {
                matches!(
                    *m,
                    RoleMember::Method(id) if intrinsics_classes.contains(&program.symbols().method(id).class)
                )
            })
            .collect();
        if in_intrinsics.len() == 1 {
            in_intrinsics
        } else {
            found
        }
    };
    if unresolved(&map, R::CheckNotNullMessage) {
        let cands = null_found
            .remove(&R::CheckNotNullMessage)
            .unwrap_or_default();
        map.set(R::CheckNotNullMessage, one(tie_break(cands)));
    }
    shape_one!(R::AreEqual, tie_break(are_equal(&mut cx)));
    shape_one!(R::StringPlus, tie_break(string_plus(&mut cx)));
    shape_slots!(
        R::Compare,
        compare(&mut cx).into_iter().map(tie_break).collect()
    );
    if unresolved(&map, R::Unit) {
        let found = unit(&mut cx);
        // One class: its type and its field.
        let types = found
            .iter()
            .filter(|m| matches!(m, RoleMember::Type(_)))
            .count();
        map.set(
            R::Unit,
            match types {
                0 => RoleResolution::Unresolved,
                1 => RoleResolution::Resolved {
                    members: found,
                    by: ResolvedBy::Shape,
                },
                _ => RoleResolution::Ambiguous(found),
            },
        );
    } else if map.fields(R::Unit).is_empty() {
        // `by_name` resolved `Type(Lkotlin/Unit;)` while R8 renamed `INSTANCE`.
        if let Some(unit_ty) = map.types(R::Unit).first().copied() {
            if let Some(class) = program.class(unit_ty) {
                let s = program.symbols();
                let self_fields: Vec<FieldId> = class
                    .fields
                    .iter()
                    .filter(|f| f.is_static && f.access.is_final() && s.field(f.id).ty == unit_ty)
                    .map(|f| f.id)
                    .collect();
                if let [only] = self_fields.as_slice() {
                    let mut members = map.get(R::Unit).members().to_vec();
                    members.push(RoleMember::Field(*only));
                    members.sort_unstable();
                    members.dedup();
                    map.set(
                        R::Unit,
                        RoleResolution::Resolved {
                            members,
                            by: ResolvedBy::Shape,
                        },
                    );
                }
            }
        }
    }
    let named_marker = program.symbols().lookup_type("Lkotlin/Function;");
    let mut marker = named_marker.or_else(|| map.types(R::FunctionFamily).first().copied());
    let named_fn_count = map
        .types(R::FunctionFamily)
        .iter()
        .filter(|&&t| Some(t) != named_marker)
        .count();
    if unresolved(&map, R::FunctionFamily) || named_marker.is_none() || named_fn_count < 3 {
        if let Some((m, members)) = function_family(&mut cx) {
            let allow_merge =
                !named_marker.is_some_and(|nm| program.is_defined(nm)) || Some(m) == named_marker;
            if allow_merge {
                if named_marker.is_none() || unresolved(&map, R::FunctionFamily) {
                    marker = Some(m);
                }
                let existing = map.get(R::FunctionFamily).members();
                let mut all = existing.to_vec();
                all.push(RoleMember::Type(m));
                all.extend(members.iter().map(|(_, t)| RoleMember::Type(*t)));
                all.sort_unstable();
                all.dedup();
                if all.len() > existing.len() {
                    map.set(
                        R::FunctionFamily,
                        RoleResolution::Resolved {
                            members: all,
                            by: ResolvedBy::Shape,
                        },
                    );
                }
            }
        }
    }
    shape_one!(R::Lambda, lambda(&mut cx, marker));
    shape_slots!(R::RefBoxes, ref_boxes(&mut cx));
    shape_one!(R::DefaultConstructorMarker, default_marker(&mut cx));
    // Coroutines.
    let mut roots: Vec<TypeId> = map.types(R::BaseContinuationImpl);
    if unresolved(&map, R::Continuation) || roots.is_empty() {
        let found = continuation(&mut cx);
        if unresolved(&map, R::Continuation) {
            map.set(R::Continuation, one(found.continuation.clone()));
        }
        if roots.is_empty() && map.get(R::Continuation).is_resolved() {
            roots = found.roots;
        }
    }
    for r in [
        R::ContinuationImpl,
        R::SuspendLambda,
        R::RestrictedContinuationImpl,
        R::RestrictedSuspendLambda,
    ] {
        roots.extend(map.types(r));
    }
    roots.sort_unstable();
    roots.dedup();
    let bases = close_bases(program, &roots);
    let family: BTreeSet<TypeId> = map.types(R::FunctionFamily).into_iter().collect();
    let base_roles = [
        R::ContinuationImpl,
        R::SuspendLambda,
        R::RestrictedContinuationImpl,
        R::RestrictedSuspendLambda,
    ];
    if base_roles.iter().any(|&r| unresolved(&map, r)) {
        let continuation_ty = map.types(R::Continuation).first().copied();
        let split = split_bases(&mut cx, &roots, &bases, continuation_ty, &family);
        for r in base_roles {
            if unresolved(&map, r) {
                if let Some(members) = split.get(&r) {
                    map.set(
                        r,
                        RoleResolution::Resolved {
                            members: members.clone(),
                            by: ResolvedBy::Shape,
                        },
                    );
                }
            }
        }
    }
    if unresolved(&map, R::BaseContinuationImpl) && !roots.is_empty() {
        let named: BTreeSet<TypeId> = base_roles.iter().flat_map(|&r| map.types(r)).collect();
        let root: Vec<RoleMember> = roots
            .iter()
            .filter(|t| !named.contains(t))
            .map(|&t| RoleMember::Type(t))
            .collect();
        if !root.is_empty() {
            map.set(
                R::BaseContinuationImpl,
                RoleResolution::Resolved {
                    members: root,
                    by: ResolvedBy::Shape,
                },
            );
        }
    }
    map.bases = bases;
    let mut suspended = map.fields(R::CoroutineSingletons).first().copied();
    if unresolved(&map, R::CoroutineSingletons) {
        let (found, field) = coroutine_singletons(&mut cx);
        let r = one(found);
        if r.is_resolved() {
            suspended = field;
            let mut members = r.members().to_vec();
            if let Some(f) = field {
                members.push(RoleMember::Field(f));
            }
            map.set(
                R::CoroutineSingletons,
                RoleResolution::Resolved {
                    members,
                    by: ResolvedBy::Shape,
                },
            );
        } else {
            map.set(R::CoroutineSingletons, r);
        }
    } else if suspended.is_none() {
        // `by_name` resolved `Type(CoroutineSingletons)` while R8 renamed `COROUTINE_SUSPENDED`.
        if let Some(cs_ty) = map.types(R::CoroutineSingletons).first().copied() {
            if let Some(f) = recover_singletons_field(&mut cx, cs_ty) {
                suspended = Some(f);
                let mut members = map.get(R::CoroutineSingletons).members().to_vec();
                members.push(RoleMember::Field(f));
                members.sort_unstable();
                members.dedup();
                map.set(
                    R::CoroutineSingletons,
                    RoleResolution::Resolved {
                        members,
                        by: ResolvedBy::Shape,
                    },
                );
            }
        }
    }
    map.suspended_field = suspended;
    if unresolved(&map, R::GetCoroutineSuspended) {
        let r = get_suspended(&mut cx, suspended);
        map.set(R::GetCoroutineSuspended, r);
    }
    shape_one!(R::ThrowOnFailure, throw_on_failure(&mut cx));
    shape_slots!(R::Boxing, boxing(&mut cx));
    shape_one!(
        R::NullOutSpilledVariable,
        null_out(
            &mut cx,
            &map.bases,
            map.types(R::Continuation).first().copied()
        )
    );
    shape_one!(R::DebugMetadata, debug_metadata(&mut cx, &map.bases));
    resolve_coroutine_helpers(&mut cx, lib, &mut map);
    resolve_enum_entries(&mut cx, lib, &mut map);
    if unresolved(&map, R::FunctionReferenceImpl) {
        let mut refs = function_reference_impl(&mut cx);
        refs.sort_unstable();
        refs.dedup();
        if !refs.is_empty() {
            map.set(
                R::FunctionReferenceImpl,
                RoleResolution::Resolved {
                    members: refs,
                    by: ResolvedBy::Shape,
                },
            );
        }
    }
    shape_one!(R::ReifiedOperationMarker, reified_marker(&mut cx));
    if unresolved(&map, R::Composer) {
        let function2 = program
            .symbols()
            .lookup_type("Lkotlin/jvm/functions/Function2;")
            .or_else(|| family_member(program, &map, 2));
        compose(&mut cx, function2, &mut map);
    } else if let Some(x) = map.types(R::Composer).first().copied() {
        let sym = program.symbols();
        let mut se_ms: Vec<MethodId> = Vec::new();
        for desc in ["(ZI)Z", "(IZ)Z"] {
            if let Some(proto) = sym.lookup_proto_desc(desc) {
                if let Some(m) = sym.lookup_method(x, "shouldExecute", proto) {
                    if !program.is_defined(x) || program.method_def(m).is_some() {
                        se_ms.push(m);
                    }
                }
            }
        }
        if !se_ms.is_empty() {
            se_ms.sort_unstable();
            se_ms.dedup();
            map.should_execute = se_ms;
        }
        if program.is_defined(x) {
            if unresolved(&map, R::Consume) {
                map.set(R::Consume, one(resolve_consume(program, x)));
            }
            if unresolved(&map, R::RememberComposableLambda)
                || unresolved(&map, R::ComposableLambda)
            {
                let empty_types = BTreeSet::new();
                let empty_methods = BTreeSet::new();
                let empty_fields = BTreeSet::new();
                resolve_composable_lambdas_by_shape(
                    &mut cx,
                    x,
                    &empty_types,
                    &empty_methods,
                    &empty_fields,
                    &empty_methods,
                    &mut map,
                );
            }
        }
    }
    finish(program, &mut map);
    map
}

/// The family interface of arity `n` the shape found.
fn family_member(program: &Program<'_>, map: &RuntimeMap, n: usize) -> Option<TypeId> {
    map.types(R::FunctionFamily).into_iter().find(|&t| {
        program.class(t).is_some_and(|c| {
            c.methods.len() == 1
                && c.methods
                    .first()
                    .and_then(|d| shape::signature(program, d.id))
                    .is_some_and(|(ps, _)| ps.len() == n)
        })
    })
}

/// The role indexes and the call-site counts.
fn finish(program: &Program<'_>, map: &mut RuntimeMap) {
    for &role in RuntimeRole::ALL {
        let mut sites = 0u64;
        for m in map.get(role).members().to_vec() {
            match m {
                RoleMember::Method(id) => {
                    sites = sites.saturating_add(program.xrefs_to_method(id).len() as u64);
                    map.method_roles.entry(id).or_insert(role);
                }
                RoleMember::Field(f) => {
                    sites = sites.saturating_add(program.xrefs_to_field(f).len() as u64);
                }
                RoleMember::Type(t) => {
                    sites = sites.saturating_add(program.xrefs_to_type(t).len() as u64);
                    map.type_roles.insert(t, role);
                }
            }
        }
        if let Some(slot) = map.sites.get_mut(role.index()) {
            *slot = sites;
        }
    }
    // The bases' types point to their most specific role; bases without one to the root.
    let mut bases = map.bases.clone();
    for r in [
        R::ContinuationImpl,
        R::SuspendLambda,
        R::RestrictedContinuationImpl,
        R::RestrictedSuspendLambda,
        R::BaseContinuationImpl,
    ] {
        for t in map.types(r) {
            bases.insert(t);
            map.type_roles.insert(t, r);
        }
    }
    map.bases = bases;
}

/// Resolves the additive coroutine helpers (`Continuation.getContext`, `SafeContinuation`,
/// `SafeContinuation.getOrThrow`, `IntrinsicsKt.intercepted`, and
/// `DebugProbesKt.probeCoroutineSuspended`) by name/reference first, then by name-free shape.
fn resolve_coroutine_helpers(cx: &mut Cx<'_, '_, '_>, lib: &LibraryMetadata, map: &mut RuntimeMap) {
    let p = cx.program;
    let s = p.symbols();
    let Some(cont_ty) = map.types(R::Continuation).first().copied() else {
        return;
    };

    // 1. `Continuation.getContext()` and its overrides on state-machine bases.
    let mut ctx_getters = Vec::new();
    let mut getter_sig: Option<(String, ProtoId)> = None;
    if let Some(cont_def) = p.class(cont_ty) {
        for d in &cont_def.methods {
            if let Some((ps, ret)) = shape::signature(p, d.id) {
                if ps.is_empty() && s.is_reference(ret) {
                    ctx_getters.push(d.id);
                    getter_sig = Some((shape::name(p, d.id).to_owned(), s.method(d.id).proto));
                    break;
                }
            }
        }
    } else if let Some(proto) = s.lookup_proto_desc("()Lkotlin/coroutines/CoroutineContext;") {
        if let Some(m) = s.lookup_method(cont_ty, "getContext", proto) {
            ctx_getters.push(m);
        }
        getter_sig = Some(("getContext".to_owned(), proto));
    }
    if let Some((gname, gproto)) = &getter_sig {
        for &base in &map.bases {
            if let Some(m) = s.lookup_method(base, gname, *gproto) {
                ctx_getters.push(m);
            }
        }
        // Also check concrete subclasses that might inherit `getContext` via a direct reference.
        for &base in &map.bases {
            for &sub in p.subclasses(base) {
                if let Some(sub_def) = p.get_class_by_id(sub) {
                    if let Some(m) = s.lookup_method(sub_def.ty, gname, *gproto) {
                        ctx_getters.push(m);
                    }
                }
            }
        }
    }
    ctx_getters.sort_unstable();
    ctx_getters.dedup();
    map.continuation_context_getters = ctx_getters;

    // 2. `SafeContinuation` and `SafeContinuation.getOrThrow()`.
    let obj_ty = p.object_type();
    if let Some((RoleMember::Type(t), _)) =
        lookup(p, lib, T("Lkotlin/coroutines/SafeContinuation;"))
    {
        map.safe_continuation = Some(t);
        if let Some((RoleMember::Method(m), _)) = lookup(
            p,
            lib,
            M(
                "Lkotlin/coroutines/SafeContinuation;",
                "getOrThrow",
                "()Ljava/lang/Object;",
            ),
        ) {
            map.safe_continuation_get_or_throw = Some(m);
        }
    } else {
        let singletons: BTreeSet<TypeId> = map.types(R::CoroutineSingletons).into_iter().collect();
        let atomic_updater =
            s.lookup_type("Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;");
        let unsafe_ty = s.lookup_type("Lsun/misc/Unsafe;");
        let mut sc_candidates = Vec::new();
        for &cid in p.implementers(cont_ty) {
            let Some(def) = p.get_class_by_id(cid) else {
                continue;
            };
            if !def.access.is_final() || def.access.is_interface() || map.bases.contains(&def.ty) {
                continue;
            }
            let has_cont_field = def
                .fields
                .iter()
                .any(|f| !f.is_static && s.field(f.id).ty == cont_ty);
            let has_volatile_obj = def
                .fields
                .iter()
                .any(|f| !f.is_static && f.access.is_volatile() && s.field(f.id).ty == obj_ty);
            if !has_cont_field || !has_volatile_obj {
                continue;
            }
            let has_cont_ctor = def.methods.iter().any(|m| {
                shape::name(p, m.id) == "<init>"
                    && shape::signature(p, m.id)
                        .is_some_and(|(ps, _)| ps == [cont_ty] || ps == [cont_ty, obj_ty])
            });
            if !has_cont_ctor {
                continue;
            }
            // Corroborate via AtomicReferenceFieldUpdater / Unsafe / CoroutineSingletons usage in
            // `<clinit>` or `resumeWith`.
            let singleton_fields: Vec<FieldId> = singletons
                .iter()
                .filter_map(|&st| p.class(st))
                .flat_map(|c| c.fields.iter().filter(|f| f.is_static).map(|f| f.id))
                .collect();
            let corroborated = def
                .fields
                .iter()
                .any(|f| f.is_static && Some(s.field(f.id).ty) == atomic_updater)
                || def.methods.iter().any(|m| {
                    p.callees(m.id).any(|(_, c, _)| {
                        let cls = s.method(c).class;
                        Some(cls) == atomic_updater || Some(cls) == unsafe_ty
                    }) || singleton_fields
                        .iter()
                        .any(|&sf| p.field_reads(sf).any(|site| site.method == m.id))
                });
            if corroborated {
                sc_candidates.push(def.ty);
            }
        }
        if let [only] = sc_candidates.as_slice() {
            map.safe_continuation = Some(*only);
            if let Some(def) = p.class(*only) {
                let get_or_throws: Vec<MethodId> = def
                    .methods
                    .iter()
                    .filter(|m| {
                        !m.access.is_static()
                            && !m.access.is_abstract()
                            && shape::name(p, m.id) != "toString"
                            && !map.is_continuation_context_getter(m.id)
                            && shape::signature(p, m.id)
                                .is_some_and(|(ps, r)| ps.is_empty() && r == obj_ty)
                    })
                    .map(|m| m.id)
                    .collect();
                if let [only_m] = get_or_throws.as_slice() {
                    map.safe_continuation_get_or_throw = Some(*only_m);
                }
            }
        }
    }

    // 3. `IntrinsicsKt.intercepted(Continuation)Continuation`.
    let cont_desc = s.type_desc(cont_ty).to_owned();
    let intercepted_desc = format!("({cont_desc}){cont_desc}");
    for owner in [
        "Lkotlin/coroutines/intrinsics/IntrinsicsKt;",
        "Lkotlin/coroutines/intrinsics/IntrinsicsKt__IntrinsicsJvmKt;",
    ] {
        if let Some((RoleMember::Method(m), _)) = lookup(
            p,
            lib,
            M(
                owner,
                "intercepted",
                "(Lkotlin/coroutines/Continuation;)Lkotlin/coroutines/Continuation;",
            ),
        ) {
            map.intercepted = Some(m);
            break;
        }
    }
    if map.intercepted.is_none() {
        let mut cands = Vec::new();
        for m in cx.statics(&intercepted_desc, 32) {
            let Some(ir) = cx.lift(m) else { continue };
            let tests_base = ir
                .insts
                .iter()
                .any(|i| matches!(i.op, Op::InstanceOf { ty, .. } if map.bases.contains(&ty)));
            if !tests_base {
                continue;
            }
            let calls_base_cont = shape::calls(&ir).any(|(_, callee, _, _)| {
                let sym = s.method(callee);
                map.bases.contains(&sym.class)
                    && shape::signature(p, callee)
                        .is_some_and(|(ps, r)| ps.is_empty() && r == cont_ty)
            });
            if calls_base_cont {
                cands.push(m);
            }
        }
        if let [only] = cands.as_slice() {
            map.intercepted = Some(*only);
        }
    }

    // 4. `DebugProbesKt.probeCoroutineSuspended(Continuation)V`.
    let probe_desc = format!("({cont_desc})V");
    if let Some((RoleMember::Method(m), _)) = lookup(
        p,
        lib,
        M(
            "Lkotlin/coroutines/jvm/internal/DebugProbesKt;",
            "probeCoroutineSuspended",
            "(Lkotlin/coroutines/Continuation;)V",
        ),
    ) {
        map.probe_coroutine_suspended = Some(m);
    } else {
        let null_checks: BTreeSet<MethodId> = map.null_checks().into_iter().collect();
        let mut cands = Vec::new();
        for m in cx.statics(&probe_desc, 8) {
            let Some(ir) = cx.lift(m) else { continue };
            if ir.blocks.len() != 1 {
                continue;
            }
            let Some(blk) = ir.blocks.first() else {
                continue;
            };
            if !matches!(blk.term, Terminator::Return(None)) {
                continue;
            }
            let trivial = blk.insts.iter().all(|&ii| {
                ir.inst(ii).is_some_and(|inst| match inst.op {
                    Op::Const { .. } => true,
                    Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    } => null_checks.contains(&cm),
                    _ => false,
                })
            });
            if trivial && p.xrefs_to_method(m).iter().next().is_some() {
                cands.push(m);
            }
        }
        // Tie-break (`k4-builders-design.md` §5): `probeCoroutineResumed` has the same empty
        // shape. Drop a candidate that a state-machine base calls
        // (`BaseContinuationImpl.resumeWith` calls `probeCoroutineResumed`), and keep one only
        // when one of its calls is the only effect of the taken branch of a sentinel test
        // (`if (r == S') probe(K)`); still unique, else unresolved.
        let mut kept = Vec::new();
        for m in cands {
            let from_base = p
                .xrefs_to_method(m)
                .iter()
                .any(|site| map.bases.contains(&s.method(site.method).class));
            if !from_base && called_as_probe_tail(cx, map, m) {
                kept.push(m);
            }
        }
        if let [only] = kept.as_slice() {
            map.probe_coroutine_suspended = Some(*only);
        }
    }

    // 5. kotlinx `CancellableContinuationImpl` (by name or reference only; the R8 shape
    // resolver is not implemented, so a renamed kotlinx leaves the row unresolved).
    let cci_desc = "Lkotlinx/coroutines/CancellableContinuationImpl;";
    let method =
        |name: &'static str, desc: &'static str| match lookup(p, lib, M(cci_desc, name, desc)) {
            Some((RoleMember::Method(m), _)) => Some(m),
            _ => None,
        };
    let impl_ty = match lookup(p, lib, T(cci_desc)) {
        Some((RoleMember::Type(t), _)) => Some(t),
        _ => None,
    };
    let iface = match lookup(p, lib, T("Lkotlinx/coroutines/CancellableContinuation;")) {
        Some((RoleMember::Type(t), _)) => Some(t),
        _ => None,
    };
    if let (Some(impl_ty), Some(iface), Some(ctor), Some(init), Some(get_result)) = (
        impl_ty,
        iface,
        method("<init>", "(Lkotlin/coroutines/Continuation;I)V"),
        method("initCancellability", "()V"),
        method("getResult", "()Ljava/lang/Object;"),
    ) {
        map.kotlinx_cancellable = Some(KotlinxCancellable {
            impl_ty,
            ctor,
            init_cancellability: init,
            get_result,
            iface,
        });
    } else if impl_ty.is_none() && iface.is_none() {
        map.kotlinx_cancellable = cancellable_by_shape(cx, map, cont_ty);
    }

    // 6. The inherited-static references of the helpers (`Luq/b;->c` resolving to `Luq/c;->c`).
    map.intercepted_refs = map
        .intercepted
        .map(|m| static_refs(p, m))
        .unwrap_or_default();
    map.probe_refs = map
        .probe_coroutine_suspended
        .map(|m| static_refs(p, m))
        .unwrap_or_default();
    map.get_or_throw_refs = map
        .safe_continuation_get_or_throw
        .map(|m| vec![m])
        .unwrap_or_default();
}

/// The most subclasses [`static_refs`] visits.
const MAX_ALIAS_CLASSES: usize = 256;

/// `m` and every method reference on a program subclass of `m`'s class (transitively) that
/// resolves to `m` as a static call: R8 keeps the facade subclass in a call
/// (`invoke-static Luq/b;->c` for `IntrinsicsKt.intercepted`, defined on its superclass
/// `IntrinsicsKt__IntrinsicsJvmKt` = `Luq/c;`). Sorted.
fn static_refs(p: &Program<'_>, m: MethodId) -> Vec<MethodId> {
    let s = p.symbols();
    let mut out = vec![m];
    let sym = s.method(m);
    let target = p.resolve_method_def(m, InvokeKind::Static);
    if target.is_some() {
        let name = shape::name(p, m).to_owned();
        let mut work = vec![sym.class];
        let mut seen = BTreeSet::new();
        while let Some(t) = work.pop() {
            if seen.len() >= MAX_ALIAS_CLASSES || !seen.insert(t) {
                continue;
            }
            for &sub in p.subclasses(t) {
                let Some(def) = p.get_class_by_id(sub) else {
                    continue;
                };
                if let Some(r) = s.lookup_method(def.ty, &name, sym.proto) {
                    if r != m && p.resolve_method_def(r, InvokeKind::Static) == target {
                        out.push(r);
                    }
                }
                work.push(def.ty);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The method `m` resolves to as a static call (`m` itself when it is defined or does not
/// resolve to a program definition).
fn resolved_static(p: &Program<'_>, m: MethodId) -> MethodId {
    p.resolve_method_def(m, InvokeKind::Static)
        .and_then(|(c, i)| p.get_class_by_id(c)?.methods.get(i).map(|d| d.id))
        .unwrap_or(m)
}

/// Whether `op` defines the `COROUTINE_SUSPENDED` sentinel: a static call that resolves to a
/// `getCOROUTINE_SUSPENDED` role method, or an `sget` of `CoroutineSingletons.COROUTINE_SUSPENDED`.
fn defines_sentinel(p: &Program<'_>, map: &RuntimeMap, op: &Op) -> bool {
    match *op {
        Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            ..
        } => {
            let getters = map.methods(R::GetCoroutineSuspended);
            getters.contains(&m) || getters.contains(&resolved_static(p, m))
        }
        Op::StaticGet {
            field: dexrs_ir::FieldTarget::Field(f),
            ..
        } => map.suspended_field.is_some_and(|sf| {
            sf == f
                || p.resolve_field_def(f)
                    .and_then(|(c, i)| p.get_class_by_id(c)?.fields.get(i).map(|d| d.id))
                    == Some(sf)
        }),
        _ => false,
    }
}

/// The most callers of a helper a tie-break or a corroboration lifts.
const MAX_HELPER_CALLERS: usize = 64;

/// The distinct methods calling `m` (at most [`MAX_HELPER_CALLERS`]), in id order.
fn callers(p: &Program<'_>, m: MethodId) -> Vec<MethodId> {
    let mut out: BTreeSet<MethodId> = BTreeSet::new();
    for site in p.xrefs_to_method(m) {
        out.insert(site.method);
    }
    out.into_iter().take(MAX_HELPER_CALLERS).collect()
}

/// A builder tail of `ir`: `if (r == S')` (or `!=`) with `S'` a sentinel definition, whose
/// taken branch holds only one static call of `probe` (and casts) and falls through to the
/// not-taken successor. Returns `(test block, r, the probe's argument)`.
fn probe_tails(
    p: &Program<'_>,
    map: &RuntimeMap,
    ir: &MethodIr,
    probe: MethodId,
) -> Vec<(dexrs_ir::BlockId, ValueId, ValueId)> {
    let mut out = Vec::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            then_,
            else_,
        } = blk.term
        else {
            continue;
        };
        let (taken, skip) = if cond == Cond::Eq {
            (then_, else_)
        } else {
            (else_, then_)
        };
        let Some(pblk) = ir.block(taken) else {
            continue;
        };
        if pblk.preds.len() != 1 {
            continue;
        }
        let Terminator::Goto(next) = pblk.term else {
            continue;
        };
        let falls_through = next == skip
            || ir
                .block(next)
                .is_some_and(|nb| nb.insts.is_empty() && nb.term == Terminator::Goto(skip));
        if !falls_through {
            continue;
        }
        let mut probe_arg = None;
        let mut only = true;
        for &ii in &pblk.insts {
            match ir.inst(ii).map(|x| x.op) {
                Some(Op::Invoke {
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(cm),
                    args,
                    dst: None,
                }) if probe_arg.is_none() && resolved_static(p, cm) == probe => {
                    match ir.operands_of(args) {
                        [a] => probe_arg = Some(*a),
                        _ => only = false,
                    }
                }
                Some(Op::CheckCast { .. }) => {}
                _ => only = false,
            }
        }
        let Some(arg) = probe_arg.filter(|_| only) else {
            continue;
        };
        for (sp, r) in [(lhs, rhs), (rhs, lhs)] {
            if sp != r && shape::def_op(ir, sp).is_some_and(|op| defines_sentinel(p, map, op)) {
                if let Ok(b) = u32::try_from(bi) {
                    out.push((dexrs_ir::BlockId(b), r, arg));
                }
                break;
            }
        }
    }
    out
}

/// Whether one call of `probe` is a builder tail's probe (`probe_tails`) in one of its callers.
fn called_as_probe_tail(cx: &mut Cx<'_, '_, '_>, map: &RuntimeMap, probe: MethodId) -> bool {
    let p = cx.program;
    for caller in callers(p, probe) {
        let Some(ir) = cx.lift(caller) else { continue };
        if !probe_tails(p, map, &ir, probe).is_empty() {
            return true;
        }
    }
    false
}

/// The kotlinx `CancellableContinuationImpl` roles by name-free shape
/// (`k4-builders-design.md` §5 and review amendments 7, 8, 11), for an R8-renamed kotlinx:
///
/// - CCI: a non-interface, non-abstract class (it may be open) that is transitively a
///   `Continuation` and not a machine base or `SafeContinuation`; with exactly one constructor
///   `(Continuation, int)` (either order), at least one `volatile int` and two `volatile Object`
///   instance fields, and a static atomic field updater (or `Unsafe` use);
/// - `CancellableContinuation`: the unique interface CCI lists that extends `Continuation`;
/// - `initCancellability`: the `()V` instance method of CCI called on the new value right after
///   `<init>(s, intercepted(K), 1)` in the same block (constants and `intercepted` between);
/// - `getResult`: the `()Object` instance method of CCI called on that value whose result is
///   the `r` of a builder tail (`probe_tails`) probing the same `K`; its body reads the sentinel.
///
/// Every such site must agree on the two methods, at least one site must exist, and the CCI
/// class must be unique; else `None` (the row refuses).
fn cancellable_by_shape(
    cx: &mut Cx<'_, '_, '_>,
    map: &RuntimeMap,
    cont_ty: TypeId,
) -> Option<KotlinxCancellable> {
    let p = cx.program;
    let s = p.symbols();
    let probe = map.probe_coroutine_suspended?;
    let intercepted = map.intercepted?;
    let obj_ty = p.object_type();
    let int_ty = s.lookup_type("I")?;
    let cont_desc = s.type_desc(cont_ty).to_owned();
    let protos: Vec<ProtoId> = [format!("({cont_desc}I)V"), format!("(I{cont_desc})V")]
        .iter()
        .filter_map(|d| s.lookup_proto_desc(d))
        .collect();
    if protos.is_empty() {
        return None;
    }
    let updaters: Vec<TypeId> = [
        "Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;",
        "Ljava/util/concurrent/atomic/AtomicReferenceFieldUpdater;",
        "Lsun/misc/Unsafe;",
    ]
    .iter()
    .filter_map(|d| s.lookup_type(d))
    .collect();
    let cand_ids: Vec<ClassId> = cx.scan.cancellable_cands.clone();
    let mut found: Vec<KotlinxCancellable> = Vec::new();
    for cid in cand_ids {
        let Some(def) = p.get_class_by_id(cid) else {
            continue;
        };
        let ctors: Vec<MethodId> = def
            .methods
            .iter()
            .filter(|m| shape::name(p, m.id) == "<init>")
            .map(|m| m.id)
            .collect();
        let [ctor] = ctors.as_slice() else { continue };
        if !protos.contains(&s.method(*ctor).proto)
            || def.access.is_interface()
            || def.access.is_abstract()
            || map.bases.contains(&def.ty)
            || map.safe_continuation == Some(def.ty)
            || p.is_subtype(def.ty, cont_ty) != dexrs_model::Subtype::Yes
        {
            continue;
        }
        let volatile = |ty: TypeId| {
            def.fields
                .iter()
                .filter(|f| !f.is_static && f.access.is_volatile() && s.field(f.id).ty == ty)
                .count()
        };
        if volatile(int_ty) < 1 || volatile(obj_ty) < 2 {
            continue;
        }
        let atomics = def
            .fields
            .iter()
            .any(|f| f.is_static && updaters.contains(&s.field(f.id).ty))
            || def.methods.iter().any(|m| {
                p.callees(m.id)
                    .any(|(_, c, _)| updaters.contains(&s.method(c).class))
            });
        if !atomics {
            continue;
        }
        let ifaces: Vec<TypeId> = def
            .interfaces
            .iter()
            .copied()
            .filter(|&t| {
                t != cont_ty
                    && is_interface(p, t).is_some()
                    && p.is_subtype(t, cont_ty) == dexrs_model::Subtype::Yes
            })
            .collect();
        let [iface] = ifaces.as_slice() else { continue };
        let mut pairs: BTreeSet<(MethodId, MethodId)> = BTreeSet::new();
        for caller in callers(p, *ctor) {
            if s.method(caller).class == def.ty {
                continue;
            }
            let Some(ir) = cx.lift(caller) else { continue };
            let tails = probe_tails(p, map, &ir, probe);
            for site in cancellable_sites(p, &ir, def.ty, *ctor, intercepted) {
                for &(_, r, k) in &tails {
                    let Some(Op::Invoke {
                        target: InvokeTarget::Method(gm),
                        args,
                        ..
                    }) = shape::def_op(&ir, r)
                    else {
                        continue;
                    };
                    let k_ok = unwrap_casts(&ir, k) == unwrap_casts(&ir, site.k);
                    if k_ok
                        && s.method(*gm).class == def.ty
                        && ir.operands_of(*args) == [site.s]
                        && shape::signature(p, *gm)
                            .is_some_and(|(ps, ret)| ps.is_empty() && ret == obj_ty)
                    {
                        pairs.insert((site.init, *gm));
                    }
                }
            }
        }
        let [(init, get_result)] = pairs.into_iter().collect::<Vec<_>>()[..] else {
            continue;
        };
        let Some(gr) = cx.lift(get_result) else {
            continue;
        };
        if !gr.insts.iter().any(|i| defines_sentinel(p, map, &i.op)) {
            continue;
        }
        found.push(KotlinxCancellable {
            impl_ty: def.ty,
            ctor: *ctor,
            init_cancellability: init,
            get_result,
            iface: *iface,
        });
    }
    match found.as_slice() {
        [only] => Some(*only),
        _ => None,
    }
}

/// `v` without its `check-cast`s.
fn unwrap_casts(ir: &MethodIr, v: ValueId) -> ValueId {
    let mut cur = v;
    for _ in 0..16 {
        match shape::def_op(ir, cur) {
            Some(Op::CheckCast { obj, .. }) => cur = *obj,
            _ => break,
        }
    }
    cur
}

/// One `suspendCancellableCoroutine` prefix: `s = new CCI`, `<init>(s, intercepted(K), 1)`
/// (either argument order) and the `()V` call on `s` right after it (`initCancellability`).
struct CancellableSite {
    s: ValueId,
    k: ValueId,
    init: MethodId,
}

/// The prefixes of `ir` for class `cci` with constructor `ctor` (see [`cancellable_by_shape`]).
fn cancellable_sites(
    p: &Program<'_>,
    ir: &MethodIr,
    cci: TypeId,
    ctor: MethodId,
    intercepted: MethodId,
) -> Vec<CancellableSite> {
    let syms = p.symbols();
    let void_ty = syms.lookup_type("V");
    let is_one = |v: ValueId| {
        matches!(
            shape::def_op(ir, v),
            Some(Op::Const {
                value: ConstValue::I32(1),
                ..
            })
        )
    };
    let intercepted_arg = |v: ValueId| match shape::def_op(ir, v) {
        Some(Op::Invoke {
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(m),
            args,
            ..
        }) if resolved_static(p, *m) == intercepted => match ir.operands_of(*args) {
            [k] => Some(*k),
            _ => None,
        },
        _ => None,
    };
    let mut out = Vec::new();
    for blk in &ir.blocks {
        let insts = &blk.insts;
        for (pos, &ii) in insts.iter().enumerate() {
            let Some(Op::NewInstance { dst: sv, ty }) = ir.inst(ii).map(|x| x.op) else {
                continue;
            };
            if ty != cci {
                continue;
            }
            let mut k_arg = None;
            let mut init = None;
            for &nx in insts.iter().skip(pos + 1).take(8) {
                let Some(op) = ir.inst(nx).map(|x| x.op) else {
                    break;
                };
                match op {
                    Op::Const { .. } => {}
                    Op::Invoke {
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(m),
                        ..
                    } if resolved_static(p, m) == intercepted && k_arg.is_none() => {}
                    Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(m),
                        args,
                        dst: None,
                    } if m == ctor && k_arg.is_none() => {
                        let ops = ir.operands_of(args);
                        let [recv, a, b] = ops else { break };
                        if *recv != sv {
                            break;
                        }
                        k_arg = match (intercepted_arg(*a), intercepted_arg(*b)) {
                            (Some(kv), None) if is_one(*b) => Some(kv),
                            (None, Some(kv)) if is_one(*a) => Some(kv),
                            _ => None,
                        };
                        if k_arg.is_none() {
                            break;
                        }
                    }
                    Op::Invoke {
                        target: InvokeTarget::Method(m),
                        args,
                        dst: None,
                        ..
                    } if k_arg.is_some() => {
                        let ok = syms.method(m).class == cci
                            && ir.operands_of(args) == [sv]
                            && shape::signature(p, m)
                                .is_some_and(|(ps, ret)| ps.is_empty() && Some(ret) == void_ty);
                        if ok {
                            init = Some(m);
                        }
                        break;
                    }
                    _ => break,
                }
            }
            if let (Some(k), Some(init)) = (k_arg, init) {
                out.push(CancellableSite { s: sv, k, init });
            }
        }
    }
    out
}

/// Resolves `kotlin.enums.EnumEntries` and `kotlin.enums.EnumEntriesKt.enumEntries` by
/// name/reference first, then by name-free shape for R8-renamed stdlib (`Lwq/a;`, `Lwq/b;->a`).
fn resolve_enum_entries(cx: &mut Cx<'_, '_, '_>, lib: &LibraryMetadata, map: &mut RuntimeMap) {
    let p = cx.program;
    let s = p.symbols();

    if let Some((RoleMember::Type(t), _)) = lookup(p, lib, T("Lkotlin/enums/EnumEntries;")) {
        map.enum_entries_ty = Some(t);
        if let Some((RoleMember::Method(m), _)) = lookup(
            p,
            lib,
            M(
                "Lkotlin/enums/EnumEntriesKt;",
                "enumEntries",
                "([Ljava/lang/Enum;)Lkotlin/enums/EnumEntries;",
            ),
        ) {
            map.enum_entries_fn = Some(m);
        }
        return;
    }

    let (Some(enum_arr_ty), Some(list_ty)) = (
        s.lookup_type("[Ljava/lang/Enum;"),
        s.lookup_type("Ljava/util/List;"),
    ) else {
        return;
    };
    let rand_acc_ty = s.lookup_type("Ljava/util/RandomAccess;");
    let serializable_ty = s.lookup_type("Ljava/io/Serializable;");
    let void_ty = s.lookup_type("V");

    let is_enum_entries_iface = |ty: TypeId| -> bool {
        let Some(def) = p.class(ty) else {
            return false;
        };
        def.access.is_interface()
            && def.fields.is_empty()
            && def.methods.is_empty()
            && def.interfaces.contains(&list_ty)
    };

    let is_enum_entries_impl = |impl_ty: TypeId, iface_ty: TypeId, strict_markers: bool| -> bool {
        let Some(def) = p.class(impl_ty) else {
            return false;
        };
        if def.access.is_interface() || def.access.is_abstract() {
            return false;
        }
        if !def.interfaces.contains(&iface_ty) {
            return false;
        }
        if strict_markers {
            let has_rand = rand_acc_ty.is_some_and(|t| def.interfaces.contains(&t));
            let has_ser = serializable_ty.is_some_and(|t| def.interfaces.contains(&t));
            if !has_rand || !has_ser {
                return false;
            }
        }
        let mut instance_fields = def.fields.iter().filter(|f| !f.is_static);
        let has_single_enum_arr_field = matches!(
            (instance_fields.next(), instance_fields.next()),
            (Some(f), None) if s.field(f.id).ty == enum_arr_ty
        );
        if !has_single_enum_arr_field {
            return false;
        }
        def.methods.iter().any(|m| {
            shape::name(p, m.id) == "<init>"
                && shape::signature(p, m.id)
                    .is_some_and(|(ps, ret)| ps == [enum_arr_ty] && Some(ret) == void_ty)
        })
    };

    // 1. Find static factory `([Ljava/lang/Enum;)L<EnumEntries>;` constructing and returning
    //    `EnumEntriesList(entries)`.
    let mut candidate_methods: Vec<(MethodId, TypeId)> = Vec::new();
    for (&proto, methods) in &cx.scan.statics {
        let Some(pr) = s.get_proto(proto) else {
            continue;
        };
        if *pr.params != [enum_arr_ty] || !is_enum_entries_iface(pr.ret) {
            continue;
        }
        for &m in methods {
            let small = shape::method_def(p, m)
                .and_then(|(c, d)| shape::code_units(p, d, c))
                .is_some_and(|n| n <= SMALL);
            if small {
                candidate_methods.push((m, pr.ret));
            }
        }
    }
    candidate_methods.sort_unstable();

    let mut matched: Vec<(MethodId, TypeId)> = Vec::new();
    for (m, ret_ty) in candidate_methods {
        let Some(ir) = cx.lift(m) else {
            continue;
        };
        if enum_entries_factory_body_matches(p, &ir, |impl_ty| {
            is_enum_entries_impl(impl_ty, ret_ty, false)
        }) {
            matched.push((m, ret_ty));
        }
    }

    if !matched.is_empty() {
        let ifaces: BTreeSet<TypeId> = matched.iter().map(|&(_, t)| t).collect();
        if ifaces.len() == 1 {
            if let Some(&iface_ty) = ifaces.iter().next() {
                map.enum_entries_ty = Some(iface_ty);
            }
            if let [(m, _)] = matched.as_slice() {
                map.enum_entries_fn = Some(*m);
            }
        }
        return;
    }

    // 2. Fallback when R8 inlined `EnumEntriesKt.enumEntries` completely: find a unique
    //    `EnumEntries` interface with a unique `EnumEntriesList` implementation.
    let mut iface_candidates: Vec<TypeId> = Vec::new();
    for &cid in p.implementers(list_ty) {
        let Some(def) = p.get_class_by_id(cid) else {
            continue;
        };
        if !is_enum_entries_iface(def.ty) {
            continue;
        }
        let impls: Vec<TypeId> = p
            .implementers(def.ty)
            .iter()
            .filter_map(|&icid| p.get_class_by_id(icid).map(|d| d.ty))
            .filter(|&ity| is_enum_entries_impl(ity, def.ty, true))
            .collect();
        if impls.len() == 1 {
            iface_candidates.push(def.ty);
        }
    }
    iface_candidates.sort_unstable();
    iface_candidates.dedup();
    if let [iface_ty] = iface_candidates.as_slice() {
        map.enum_entries_ty = Some(*iface_ty);
    }
}

/// Whether `ir` (a static 1-param method taking `[Ljava/lang/Enum;`) allocates a single
/// `EnumEntriesList` instance, invokes its `<init>([Ljava/lang/Enum;)V` passing `param 0`, and
/// returns that instance (optionally preceded by a null check on `param 0`).
fn enum_entries_factory_body_matches(
    p: &Program<'_>,
    ir: &MethodIr,
    impl_ok: impl Fn(TypeId) -> bool,
) -> bool {
    if ir.blocks.len() != 1 || ir.params.len() != 1 {
        return false;
    }
    let Some(&p0) = ir.params.first() else {
        return false;
    };
    let Some(blk) = ir.block(ir.entry) else {
        return false;
    };
    let Terminator::Return(Some(ret_v)) = blk.term else {
        return false;
    };
    let mut new_val: Option<(ValueId, TypeId)> = None;
    let mut ctor_ok = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::Const { .. } => {}
            Op::NewInstance { dst, ty } => {
                if new_val.is_some() || !impl_ok(ty) {
                    return false;
                }
                new_val = Some((dst, ty));
            }
            Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(cm),
                args,
                dst: None,
            } => {
                let Some((nv, nty)) = new_val else {
                    return false;
                };
                if ctor_ok
                    || p.symbols().method(cm).class != nty
                    || shape::name(p, cm) != "<init>"
                    || ir.operands_of(args) != [nv, p0]
                {
                    return false;
                }
                ctor_ok = true;
            }
            Op::Invoke {
                kind: InvokeKind::Static,
                args,
                dst: None,
                ..
            } if !ctor_ok && new_val.is_none() && ir.operands_of(args).contains(&p0) => {
                // Optional `checkNotNullParameter(entries, "entries")` before `new EnumEntriesList`.
            }
            _ => return false,
        }
    }
    ctor_ok && new_val.is_some_and(|(nv, _)| nv == ret_v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_names_are_unique_and_round_trip() {
        let mut seen = BTreeSet::new();
        for (i, &r) in RuntimeRole::ALL.iter().enumerate() {
            assert_eq!(r.index(), i);
            assert!(seen.insert(r.name()), "duplicate role name {}", r.name());
            assert_eq!(RuntimeRole::from_name(r.name()), Some(r));
        }
        assert!(RuntimeRole::Composer.is_compose());
        assert!(RuntimeRole::ComposableLambdaInstance.is_compose());
        assert!(!RuntimeRole::AreEqual.is_compose());
        assert!(!RuntimeRole::ReifiedOperationMarker.is_compose());
        assert_eq!(RuntimeRole::NULL_CHECKS.len(), 6);
    }
}
