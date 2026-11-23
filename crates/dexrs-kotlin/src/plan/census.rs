//! The Kotlin census of `docs/KOTLIN.md` §6.3: every construct's program-wide and
//! candidate-unit counts, and per candidate unit the instances that `finish` judges against
//! the final AST.
//!
//! Computed in [`crate::languages()`] purely from the program, its `xrefs`, the metadata index,
//! the runtime map and the plan's [`ProgramFacts`] — reading no pass and lifting no extra
//! code — so the candidate counts are identical at every stage gate on the same input.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_idioms::{UnitId, UnitPlan};
use dexrs_model::{ClassId, CodeUnit, MethodId, Program};

use super::facts::{DefaultStubKind, ProgramFacts, RESUME_BEFORE_INVOKE};
use super::index::{MetadataIndex, properties};
use super::runtime::{RuntimeMap, RuntimeRole};
use super::shape;
use crate::km::KmClassKind;
use crate::metadata::KotlinMetadata;

/// A construct of `docs/KOTLIN.md` §6.3's census table (plus `concat`, counted at finish).
/// [`ALL`](Self::ALL) lists them in report order and [`key`](Self::key) gives the JSON key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Construct {
    /// Continuation class of a named `suspend` function (`ContinuationImpl` base).
    MachineContinuation,
    /// Suspend-lambda class (`SuspendLambda` / `RestrictedSuspendLambda` base).
    MachineSuspendLambda,
    /// Call site of `ResultKt.throwOnFailure`.
    ThrowOnFailure,
    /// Site of `"call to 'resume' before 'invoke' with coroutine"` or its R8 outline call.
    ResumeBeforeInvoke,
    /// Call site of `Composer.startRestartGroup`.
    ComposeRestartGroup,
    /// Call site of `ComposerKt.traceEventStart`.
    ComposeTrace,
    /// d8/R8 synthetic lambda-shaped class.
    LambdaD8,
    /// Subclass of `kotlin.jvm.internal.Lambda`.
    LambdaKotlinClass,
    /// Subclass of a `FunctionReferenceImpl`-role base.
    FunctionReference,
    /// Class with metadata kind `CLASS` and the `data` flag.
    DataClass,
    /// Class with metadata kind `OBJECT` and the `data` flag.
    DataObject,
    /// Class with metadata kind `OBJECT` without the `data` flag.
    Object,
    /// Class with metadata kind `COMPANION_OBJECT`.
    Companion,
    /// `KmProperty` with the `delegated` flag.
    DelegatedProperty,
    /// `$default` function stub.
    DefaultStub,
    /// `$default` constructor stub.
    DefaultCtor,
    /// `$WhenMappings` class with metadata.
    WhenMapping,
    /// Call site of an `areEqual` role member (reference or IEEE).
    AreEqual,
    /// Call site of `checkNotNullParameter` / `checkParameterIsNotNull`.
    ParamCheck,
    /// Call site of `checkNotNullExpressionValue` / `checkExpressionValueIsNotNull`.
    ExpressionCheck,
    /// Call site of `checkNotNull(Object, String)`.
    NonNullCast,
    /// Maximal `String` `+` chains (not counted in the plan; counted at finish).
    Concat,
}

use Construct as C;

impl Construct {
    /// Every construct in `docs/KOTLIN.md` §6.3's table order, with `concat` last.
    pub const ALL: &'static [Self] = &[
        C::MachineContinuation,
        C::MachineSuspendLambda,
        C::ThrowOnFailure,
        C::ResumeBeforeInvoke,
        C::ComposeRestartGroup,
        C::ComposeTrace,
        C::LambdaD8,
        C::LambdaKotlinClass,
        C::FunctionReference,
        C::DataClass,
        C::DataObject,
        C::Object,
        C::Companion,
        C::DelegatedProperty,
        C::DefaultStub,
        C::DefaultCtor,
        C::WhenMapping,
        C::AreEqual,
        C::ParamCheck,
        C::ExpressionCheck,
        C::NonNullCast,
        C::Concat,
    ];

    /// The JSON key of `self` in `report.json`'s `kotlin.census` object.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            C::MachineContinuation => "machine.continuation",
            C::MachineSuspendLambda => "machine.suspend_lambda",
            C::ThrowOnFailure => "throw_on_failure",
            C::ResumeBeforeInvoke => "resume_before_invoke",
            C::ComposeRestartGroup => "compose.restart_group",
            C::ComposeTrace => "compose.trace",
            C::LambdaD8 => "lambda.d8",
            C::LambdaKotlinClass => "lambda.kotlin_class",
            C::FunctionReference => "function_reference",
            C::DataClass => "data_class",
            C::DataObject => "data_object",
            C::Object => "object",
            C::Companion => "companion",
            C::DelegatedProperty => "delegated_property",
            C::DefaultStub => "default_stub",
            C::DefaultCtor => "default_ctor",
            C::WhenMapping => "when_mapping",
            C::AreEqual => "are_equal",
            C::ParamCheck => "param_check",
            C::ExpressionCheck => "expression_check",
            C::NonNullCast => "non_null_cast",
            C::Concat => "concat",
        }
    }

    /// Index into fixed-size per-construct arrays.
    #[must_use]
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

/// One concrete instance of a [`Construct`] (`docs/KOTLIN.md` §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Instance {
    /// A class.
    Class(ClassId),
    /// A method.
    Method(MethodId),
    /// A metadata property: declaring class and index in its `properties` list.
    Property {
        /// The declaring class or facade.
        class: ClassId,
        /// Index in `properties`.
        index: u32,
    },
    /// An instruction site in a method.
    Site {
        /// The containing method.
        method: MethodId,
        /// The code unit offset of the instruction.
        at: CodeUnit,
    },
}

/// One census entry to be judged at the end of `finish`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CensusEntry {
    /// Which construct.
    pub construct: Construct,
    /// Which instance.
    pub instance: Instance,
}

/// Plan-time census totals (`docs/KOTLIN.md` §6.3): per construct, the program-wide count
/// (every unit, candidate or not) and the candidate-unit count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Census {
    program: [u64; Construct::ALL.len()],
    candidate: [u64; Construct::ALL.len()],
}

impl Default for Census {
    fn default() -> Self {
        Self {
            program: [0; Construct::ALL.len()],
            candidate: [0; Construct::ALL.len()],
        }
    }
}

impl Census {
    /// Total instances across every unit of the program (`0` for [`Construct::Concat`],
    /// which is counted at finish).
    #[must_use]
    pub fn program(&self, c: Construct) -> u64 {
        self.program.get(c.index()).copied().unwrap_or(0)
    }

    /// Total instances in candidate units (`0` for [`Construct::Concat`]).
    #[must_use]
    pub fn candidate(&self, c: Construct) -> u64 {
        self.candidate.get(c.index()).copied().unwrap_or(0)
    }

    fn record_program(&mut self, c: Construct) {
        if let Some(slot) = self.program.get_mut(c.index()) {
            *slot = slot.saturating_add(1);
        }
    }

    fn record_candidate(&mut self, c: Construct) {
        if let Some(slot) = self.candidate.get_mut(c.index()) {
            *slot = slot.saturating_add(1);
        }
    }
}

/// Computes the census and per-unit entry lists (indexed by `UnitId::index()`).
pub(crate) fn compute(
    program: &Program<'_>,
    index: &MetadataIndex,
    runtime: &RuntimeMap,
    facts: &ProgramFacts,
    units: &[UnitPlan],
    class_to_unit: &BTreeMap<ClassId, UnitId>,
    is_candidate: &[bool],
) -> (Census, Vec<Vec<CensusEntry>>) {
    let mut census = Census::default();
    let mut per_unit: Vec<Vec<CensusEntry>> = vec![Vec::new(); units.len()];

    let mut add = |u: Option<UnitId>, construct: Construct, instance: Instance| {
        census.record_program(construct);
        if let Some(uid) = u {
            if is_candidate.get(uid.index()).copied().unwrap_or(false) {
                census.record_candidate(construct);
                if let Some(bucket) = per_unit.get_mut(uid.index()) {
                    bucket.push(CensusEntry {
                        construct,
                        instance,
                    });
                }
            }
        }
    };

    // 1. State-machine classes.
    for (&cid, m) in facts.machines() {
        let construct = if m.kind.is_suspend_lambda() {
            C::MachineSuspendLambda
        } else {
            C::MachineContinuation
        };
        add(
            class_to_unit.get(&cid).copied(),
            construct,
            Instance::Class(cid),
        );
    }

    // 2. Lambda & reference classes.
    for &cid in facts.d8_lambdas() {
        add(
            class_to_unit.get(&cid).copied(),
            C::LambdaD8,
            Instance::Class(cid),
        );
    }
    for &cid in facts.kotlin_class_lambdas() {
        add(
            class_to_unit.get(&cid).copied(),
            C::LambdaKotlinClass,
            Instance::Class(cid),
        );
    }
    for &cid in facts.function_references() {
        add(
            class_to_unit.get(&cid).copied(),
            C::FunctionReference,
            Instance::Class(cid),
        );
    }

    // 3. Metadata-driven class and property constructs.
    for (cid, _) in index.classes() {
        let Some(meta) = index.metadata(cid) else {
            continue;
        };
        let u = class_to_unit.get(&cid).copied();
        if let KotlinMetadata::Class(k) = &meta.metadata {
            match k.flags.kind() {
                Some(KmClassKind::Class) if k.flags.is_data() => {
                    add(u, C::DataClass, Instance::Class(cid));
                }
                Some(KmClassKind::Object) if k.flags.is_data() => {
                    add(u, C::DataObject, Instance::Class(cid));
                }
                Some(KmClassKind::Object) => {
                    add(u, C::Object, Instance::Class(cid));
                }
                Some(KmClassKind::CompanionObject) => {
                    add(u, C::Companion, Instance::Class(cid));
                }
                _ => {}
            }
        }
        for (i, prop) in properties(&meta.metadata).iter().enumerate() {
            if prop.flags.is_delegated() {
                add(
                    u,
                    C::DelegatedProperty,
                    Instance::Property {
                        class: cid,
                        index: u32::try_from(i).unwrap_or(u32::MAX),
                    },
                );
            }
        }
    }

    // 4. `$default` stubs and constructors.
    for stub in facts.default_stubs().values() {
        let u = shape::method_def(program, stub.stub)
            .and_then(|(c, _)| class_to_unit.get(&c.id).copied());
        let construct = match stub.kind {
            DefaultStubKind::Function => C::DefaultStub,
            DefaultStubKind::Constructor => C::DefaultCtor,
        };
        add(u, construct, Instance::Method(stub.stub));
    }

    // 5. `$WhenMappings` classes with metadata.
    for (&cid, mc) in facts.mapping_classes() {
        if mc.has_metadata {
            add(
                class_to_unit.get(&cid).copied(),
                C::WhenMapping,
                Instance::Class(cid),
            );
        }
    }

    // 6. Role-method call sites.
    let mut record_role_sites = |roles: &[RuntimeRole], construct: Construct| {
        let mut seen: BTreeSet<(MethodId, CodeUnit)> = BTreeSet::new();
        for &role in roles {
            for m in runtime.methods(role) {
                for site in program.xrefs_to_method(m) {
                    if seen.insert((site.method, site.at)) {
                        let u = shape::method_def(program, site.method)
                            .and_then(|(c, _)| class_to_unit.get(&c.id).copied());
                        add(
                            u,
                            construct,
                            Instance::Site {
                                method: site.method,
                                at: site.at,
                            },
                        );
                    }
                }
            }
        }
    };

    record_role_sites(&[RuntimeRole::ThrowOnFailure], C::ThrowOnFailure);
    record_role_sites(&[RuntimeRole::StartRestartGroup], C::ComposeRestartGroup);
    record_role_sites(&[RuntimeRole::TraceEventStart], C::ComposeTrace);
    record_role_sites(
        &[RuntimeRole::AreEqual, RuntimeRole::AreEqualIeee],
        C::AreEqual,
    );
    record_role_sites(
        &[
            RuntimeRole::CheckNotNullParameter,
            RuntimeRole::CheckParameterIsNotNull,
        ],
        C::ParamCheck,
    );
    record_role_sites(
        &[
            RuntimeRole::CheckNotNullExpressionValue,
            RuntimeRole::CheckExpressionValueIsNotNull,
        ],
        C::ExpressionCheck,
    );
    record_role_sites(&[RuntimeRole::CheckNotNullMessage], C::NonNullCast);

    // 7. `resume_before_invoke`: string sites + calls to R8's cross-unit outline helpers.
    let mut rbi_sites: BTreeSet<(MethodId, CodeUnit)> = BTreeSet::new();
    if let Some(s) = program.symbols().lookup_string(RESUME_BEFORE_INVOKE) {
        for site in program.xrefs_to_string(s) {
            if rbi_sites.insert((site.method, site.at)) {
                let u = shape::method_def(program, site.method)
                    .and_then(|(c, _)| class_to_unit.get(&c.id).copied());
                add(
                    u,
                    C::ResumeBeforeInvoke,
                    Instance::Site {
                        method: site.method,
                        at: site.at,
                    },
                );
            }
        }
    }
    for &outline in facts.resume_before_invoke_outlines() {
        let outline_unit = shape::method_def(program, outline)
            .and_then(|(c, _)| class_to_unit.get(&c.id).copied());
        for site in program.xrefs_to_method(outline) {
            let caller_unit = shape::method_def(program, site.method)
                .and_then(|(c, _)| class_to_unit.get(&c.id).copied());
            if caller_unit != outline_unit && rbi_sites.insert((site.method, site.at)) {
                add(
                    caller_unit,
                    C::ResumeBeforeInvoke,
                    Instance::Site {
                        method: site.method,
                        at: site.at,
                    },
                );
            }
        }
    }

    // Sort every unit's entries deterministically.
    for bucket in &mut per_unit {
        bucket.sort();
    }

    (census, per_unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construct_keys_are_unique_and_in_report_order() {
        let mut seen = BTreeSet::new();
        for (i, &c) in Construct::ALL.iter().enumerate() {
            assert_eq!(c.index(), i);
            assert!(seen.insert(c.key()), "duplicate construct key {}", c.key());
        }
        assert_eq!(Construct::ALL.len(), 22);
        assert_eq!(Construct::ALL[0].key(), "machine.continuation");
        assert_eq!(Construct::ALL[Construct::ALL.len() - 1].key(), "concat");
    }
}
