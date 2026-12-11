//! The Kotlin plan of `docs/KOTLIN.md` §2.1, in two calls.
//!
//! [`plan`] runs after the deobfuscation stage's steps (so `lift_other` reads `ir_of`) and
//! computes what does not depend on units: the [metadata index](MetadataIndex) with the
//! [library metadata](LibraryMetadata) of the `--kotlin-lib` jars, the
//! [runtime map](RuntimeMap) and the [program-wide pass facts](ProgramFacts). Its result is a
//! [`KotlinProgram`].
//!
//! [`languages()`] runs once the units are formed and computes the unit languages with the
//! fallback repetition of §1.2, the file groups of §1.3, the candidate units with their
//! reasons and owners, and the census of §6.3: a [`KotlinUnits`]. The two together are a
//! [`KotlinPlanned`], which is what `dexrs_idioms::Plan::kotlin` holds.

use std::fmt;
use std::path::PathBuf;

use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, FieldId, MethodId, Program};
use dexrs_types::{KotlinDecl, KotlinSlot};

use crate::error::Error;
use crate::metadata::KotlinClassMetadata;

pub mod census;
mod decl;
pub mod facts;
pub mod index;
pub(crate) mod judge;
pub mod languages;
pub mod library;
pub(crate) mod lift;
pub mod runtime;
pub(crate) mod shape;

pub use census::{Census, CensusEntry, Construct, Instance};
pub use facts::{
    DefaultStub, DefaultStubKind, MachineClass, MachineKind, MappingClass, ProgramFacts,
    PropertyGroup, SingletonGetter, SingletonHolder,
};
pub use index::{ClassMeta, MemberDecl, MemberDeclKind, MetadataIndex};
pub use judge::{JudgedCensus, JudgedCounts, count_concat, judge_unit};
pub use languages::{
    CandidateCounts, KotlinPlanned, KotlinUnits, UnitLanguage, languages, languages_cancellable,
};
pub use library::{LibraryDecl, LibraryMetadata, MAX_CLASS_FILE};
pub use runtime::{
    KotlinxCancellable, ResolvedBy, RoleMember, RoleReport, RoleResolution, RuntimeMap, RuntimeRole,
};

/// `lift_other` (`UnitFacts::lift_other`'s type, `docs/DEOBF.md` §1.3): `ir_of(m)` of any
/// program method, `None` for a method without code or one that cannot be lifted.
pub type LiftOther<'a> = &'a (dyn Fn(MethodId) -> Option<MethodIr> + Sync);

/// The Kotlin budgets (`docs/KOTLIN.md` §2.1): `plan` is `Budgets::kotlin_plan`, `method` is
/// `Budgets::kotlin`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KotlinBudgets {
    /// The plan's work units, charged per unit in `UnitId` order.
    pub plan: u64,
    /// One method's work units for the Kotlin IR step and a row's plan check.
    pub method: u64,
}

impl KotlinBudgets {
    /// The defaults: 200 million plan units, 2 million per method.
    pub const DEFAULT: Self = Self {
        plan: 200_000_000,
        method: 2_000_000,
    };
}

impl Default for KotlinBudgets {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How `--target kotlin` handles classes whose `@kotlin.Metadata` was stripped by R8/ProGuard
/// (`--kotlin-stripped[=off|auto|all]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StrippedKotlinMode {
    /// Default: only classes with `@kotlin.Metadata` are Kotlin candidates.
    #[default]
    Off,
    /// Automatically detect and recover Kotlin classes whose metadata was stripped.
    Auto,
    /// Like `Auto`, and when the program resolves a strong Kotlin runtime role
    /// (`program_has_strong_runtime`), also promotes metadata-less units calling Kotlin
    /// `Intrinsics` helpers or matching structural `object` singletons.
    All,
}

impl StrippedKotlinMode {
    /// Parses `off`, `auto`, or `all`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "auto" => Some(Self::Auto),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// The CLI name of this mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::All => "all",
        }
    }
}

/// What the Kotlin plan reads from `DecompileOptions` (`docs/KOTLIN.md` §2.1), as a
/// `dexrs-kotlin` value that `dexrs-decompile` builds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KotlinOptions {
    /// `--compose-plain`: every composable and composable call makes its unit Java
    /// (reason `compose`, §6.2).
    pub compose_plain: bool,
    /// `--kotlin-stripped[=off|auto|all]`: how classes with stripped `@kotlin.Metadata` are
    /// handled.
    pub stripped: StrippedKotlinMode,
    /// The `--kotlin-lib` jars, in command-line order.
    pub libraries: Vec<PathBuf>,
    /// The budgets.
    pub budgets: KotlinBudgets,
}

/// The first call's result (`docs/KOTLIN.md` §2.1): the metadata index with its library
/// part, the runtime map and the program-wide pass facts. It owns everything it holds and
/// borrows nothing from the program.
#[derive(Clone)]
pub struct KotlinProgram {
    options: KotlinOptions,
    index: MetadataIndex,
    library: LibraryMetadata,
    runtime: RuntimeMap,
    facts: ProgramFacts,
    exhausted: bool,
}

impl fmt::Debug for KotlinProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KotlinProgram")
            .field("options", &self.options)
            .field("classes_with_metadata", &self.index.classes().count())
            .field("library_classes", &self.library.class_count())
            .field("exhausted", &self.exhausted)
            .finish_non_exhaustive()
    }
}

impl KotlinProgram {
    /// The options the plan ran with.
    #[must_use]
    pub fn options(&self) -> &KotlinOptions {
        &self.options
    }

    /// The metadata index of the program's classes.
    #[must_use]
    pub fn index(&self) -> &MetadataIndex {
        &self.index
    }

    /// The decoded metadata of `class`, `None` without one or when it failed to decode.
    #[must_use]
    pub fn metadata(&self, class: ClassId) -> Option<&KotlinClassMetadata> {
        self.index.metadata(class)
    }

    /// The decode error of `class`'s metadata.
    #[must_use]
    pub fn metadata_error(&self, class: ClassId) -> Option<&Error> {
        self.index.error(class)
    }

    /// Whether `class` passes `docs/KOTLIN.md` §1.2's metadata test.
    #[must_use]
    pub fn is_kotlin_class(&self, class: ClassId) -> bool {
        self.index.is_kotlin_class(class)
    }

    /// The metadata declaration naming method `m` (`None` when none does, or two do).
    #[must_use]
    pub fn decl_of_method(&self, m: MethodId) -> Option<MemberDecl> {
        self.index.method(m)
    }

    /// The metadata declaration naming field `f`.
    #[must_use]
    pub fn decl_of_field(&self, f: FieldId) -> Option<MemberDecl> {
        self.index.field(f)
    }

    /// The `dexrs-types` [`KotlinDecl`] of method `m` from program or `--kotlin-lib` metadata
    /// (`docs/KOTLIN.md` §2.3), checked against `m`'s JVM descriptor.
    #[must_use]
    pub fn kotlin_decl(&self, program: &Program<'_>, m: MethodId) -> Option<KotlinDecl> {
        decl::kotlin_decl(program, &self.index, &self.library, m)
    }

    /// The `dexrs-types` [`KotlinSlot`] of field `f` from program or `--kotlin-lib` metadata
    /// (`docs/KOTLIN.md` §2.3), checked against `f`'s JVM descriptor.
    #[must_use]
    pub fn kotlin_slot(&self, program: &Program<'_>, f: FieldId) -> Option<KotlinSlot> {
        decl::kotlin_slot(program, &self.index, &self.library, f)
    }

    /// The library metadata of the `--kotlin-lib` jars.
    #[must_use]
    pub fn library(&self) -> &LibraryMetadata {
        &self.library
    }

    /// The runtime map.
    #[must_use]
    pub fn runtime(&self) -> &RuntimeMap {
        &self.runtime
    }

    /// The program-wide pass facts.
    #[must_use]
    pub fn facts(&self) -> &ProgramFacts {
        &self.facts
    }

    /// Whether the plan budget ran out during the first call (the recognisers that read
    /// code then resolved what they had read; `languages` makes every unit whose checks
    /// cannot finish Java, reason `budget`).
    #[must_use]
    pub fn plan_budget_exhausted(&self) -> bool {
        self.exhausted
    }
}

/// The first call of the Kotlin plan (`docs/KOTLIN.md` §2.1): reads every class's metadata
/// once, in parallel, merged in `ClassId` order, the library metadata of
/// `opts.libraries`, resolves the runtime map and computes the program-wide pass facts.
///
/// Recognisers that read code read `ir_of` through `lift_other`, one method at a time in a
/// fixed order, each lift charged to `fuel` (its instructions plus its blocks), so the
/// result does not depend on the number of threads. The program must have its `xrefs`.
pub fn plan(
    program: &Program<'_>,
    opts: &KotlinOptions,
    lift_other: LiftOther<'_>,
    fuel: &mut Fuel,
) -> KotlinProgram {
    let index = index::build(program);
    let (library, lib_exhausted) = library::load(program, &opts.libraries, fuel);
    let mut lifter = lift::Lifter::new(lift_other, *fuel);
    let runtime = runtime::resolve(program, &library, &mut lifter);
    let facts = facts::compute(program, &index, &runtime, &mut lifter);
    *fuel = lifter.fuel();
    KotlinProgram {
        options: opts.clone(),
        index,
        library,
        runtime,
        facts,
        exhausted: lib_exhausted || lifter.exhausted(),
    }
}
