//! The `kotlin.Metadata` decoder of dex-rs: a hand-written protobuf reader, the Kotlin
//! metadata schema, and the declarations it describes with their real Kotlin names,
//! types, nullability and flags.
//!
//! Kotlin compiles every class with a `kotlin.Metadata` annotation that holds what the
//! JVM cannot express: properties, nullability, default arguments, `suspend`,
//! `inline`, data and value classes, sealed hierarchies, type aliases. This crate
//! reads it the way the kotlin-metadata-jvm library does, which is also the oracle its
//! tests compare with:
//!
//! - [`bit_encoding`] turns the strings of `d1` back into bytes (`BitEncoding`);
//! - [`wire`] reads protobuf as the protobuf-lite runtime the compiler embeds does;
//! - [`schema`] holds the messages of `metadata.proto` and `jvm_metadata.proto`;
//! - [`JvmNameResolver`] resolves string indices through the string table and `d2`;
//! - [`km`] holds the decoded declarations ([`KmClass`], [`KmPackage`], [`KmLambda`]
//!   and what they contain), and [`KotlinMetadata`] says which one a class has.
//!
//! Phase 2 of `docs/ROADMAP.md` covers the decoder; the Kotlin recovery passes of
//! `docs/ARCHITECTURE.md` §4.9 come in Phase 4.
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use dexrs_kotlin::{KotlinMetadata, read_metadata};
//!
//! let bytes = std::fs::read("classes.dex")?;
//! let dex = dexrs_format::Dex::open(&bytes)?;
//! for (_, def) in dex.class_defs().entries() {
//!     if let Some(meta) = read_metadata(&dex, &def)? {
//!         if let KotlinMetadata::Class(class) = &meta.metadata {
//!             for p in &class.properties {
//!                 let nullable = if p.return_type.is_nullable() { "?" } else { "" };
//!                 println!("{}: {:?}{nullable}", p.name, p.return_type.classifier);
//!             }
//!         }
//!     }
//! }
//! # Ok(()) }
//! ```
//!
//! # Robustness
//!
//! Nothing derived from the input panics, loops without a bound or allocates without
//! one:
//!
//! - [`read_header`] copies the strings of `d1` and `d2` out of the DEX file within
//!   [`MAX_HEADER_SIZE`] bytes, however often the annotation names the same string, and
//!   reads each element it keeps once.
//! - Decoding builds at most [`MAX_DECODED_SIZE`] bytes: every protobuf message parsed
//!   and every declaration, type, name and annotation read from them is charged to that
//!   budget, so type tables and string tables that refer to the same entry many times
//!   cannot expand.
//! - Protobuf messages nest at most [`wire::MAX_DEPTH`] levels, each protobuf stream
//!   is at most [`wire::MAX_SIZE`] bytes, types nest at most [`km::MAX_TYPE_DEPTH`]
//!   levels and one metadata resolves to at most [`km::MAX_TYPES`] types; type
//!   recursion takes little stack per level.
//! - String table records are never expanded, and lookups by name (annotation
//!   arguments, plugin data, type parameters) use maps when there are many names, so
//!   decoding takes time linear in what it builds.

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod bit_encoding;
mod check;
pub(crate) mod coroutines;
pub mod cx;
mod dex;
pub mod error;
pub mod kir;
pub mod km;
mod metadata;
mod names;
pub mod pass;
pub mod plan;
mod read;
pub mod schema;
pub mod wire;

pub use check::{
    KotlinTypeError, KotlinTypeErrorKind, cast_prints_non_null, check_kotlin, check_kotlin_expr,
    check_kotlin_with_fuel, kotlin_member_name, kotlin_type, kotlin_type_with_fuel, legalise,
    null_vararg_is_empty,
};
pub use cx::{FALLBACK_PREFIX, KotlinRefusal, KotlinStage, OwnerSet, PlanCx};
pub use dex::{MAX_HEADER_SIZE, METADATA_DESCRIPTOR, read_header, read_metadata};
pub use error::{Error, Result};
pub use kir::{DeletedRole, Inversion, KirOf, invert, kir_of};
pub use km::{
    JvmFieldSignature, JvmMethodSignature, KmAnnotation, KmAnnotationArgument, KmClass,
    KmClassFlags, KmClassKind, KmClassifier, KmCompilerPluginData, KmConstantValue, KmConstructor,
    KmConstructorFlags, KmContract, KmEffect, KmEffectExpression, KmEffectExpressionFlags,
    KmEffectInvocationKind, KmEffectType, KmEnumEntry, KmFlexibleTypeUpperBound, KmFunction,
    KmFunctionFlags, KmJvmClassFlags, KmJvmPropertyFlags, KmLambda, KmMemberKind, KmModality,
    KmPackage, KmProperty, KmPropertyAccessorAttributes, KmPropertyAccessorFlags, KmPropertyFlags,
    KmReturnValueStatus, KmType, KmTypeAlias, KmTypeAliasFlags, KmTypeFlags, KmTypeParameter,
    KmTypeParameterFlags, KmTypeProjection, KmValueParameter, KmValueParameterFlags, KmVariance,
    KmVersion, KmVersionRequirement, KmVersionRequirementLevel, KmVersionRequirementVersionKind,
    KmVisibility,
};
pub use metadata::{
    CLASS_KIND, FILE_FACADE_KIND, JvmMetadataVersion, KotlinClassMetadata, KotlinHeader,
    KotlinMetadata, MAX_VERSION_LENGTH, MULTI_FILE_CLASS_FACADE_KIND, MULTI_FILE_CLASS_PART_KIND,
    SYNTHETIC_CLASS_KIND,
};
pub use names::{JvmNameResolver, PREDEFINED_STRINGS};
pub use pass::properties::field_property;
pub use pass::{KotlinRow, NoOpRow, RowPlace, RowScope, early, late, passes};
pub use plan::{
    CandidateCounts, Census, CensusEntry, ClassMeta, Construct, DefaultStub, DefaultStubKind,
    Instance, JudgedCensus, JudgedCounts, KotlinBudgets, KotlinOptions, KotlinPlanned,
    KotlinProgram, KotlinUnits, KotlinxCancellable, LibraryDecl, LibraryMetadata, LiftOther,
    MAX_CLASS_FILE, MachineClass, MachineKind, MappingClass, MemberDecl, MemberDeclKind,
    MetadataIndex, ProgramFacts, PropertyGroup, ResolvedBy, RoleMember, RoleReport, RoleResolution,
    RuntimeMap, RuntimeRole, SingletonGetter, SingletonHolder, StrippedKotlinMode, UnitLanguage,
    count_concat, judge_unit, languages, languages_cancellable, plan,
};
pub use read::{DEFAULT_MODULE_NAME, class_descriptor};
pub use schema::MAX_DECODED_SIZE;
