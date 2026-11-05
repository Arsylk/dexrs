//! Decoded Kotlin metadata: declarations, types and flags with resolved names.
//!
//! The types mirror the nodes of kotlin-metadata-jvm (`kotlin.metadata.KmClass` and the
//! others, together with their JVM extensions) field for field, so that what a field
//! holds can be checked against that library: every name has gone through the string
//! table ([`JvmNameResolver`](crate::JvmNameResolver)), every type-table reference is
//! replaced by the type it names, and absent fields hold the defaults the library
//! applies.
//!
//! Class names are written as Kotlin writes them: packages separated by `/`, nested
//! classes by `.` (`kotlin/collections/Map.Entry`), and a local class or anonymous
//! object prefixed with `.`. A type parameter is referred to by its id; the
//! declaration that declares it is the innermost enclosing one (the function, property
//! or type alias, then the class) whose [`KmTypeParameter::id`] matches.
//!
//! Flags keep the integer kotlin-metadata-jvm stores and decode it with the bit layout
//! of the compiler's `org.jetbrains.kotlin.metadata.deserialization.Flags`.

use std::fmt;

/// How deeply types may nest, counting type arguments, outer types, abbreviated types
/// and flexible upper bounds: 256. A type table whose entries refer to each other in a
/// cycle reaches the limit and fails with [`Error::TypeTooDeep`](crate::Error::TypeTooDeep)
/// instead of recursing forever.
pub const MAX_TYPE_DEPTH: usize = 256;

/// How many types one metadata may resolve to: 262,144. Type table entries that refer
/// to the same entries over and over would otherwise expand exponentially; past the
/// limit decoding fails with [`Error::TooManyTypes`](crate::Error::TooManyTypes). The
/// decoding budget ([`MAX_DECODED_SIZE`](crate::MAX_DECODED_SIZE)) also counts every
/// type it builds, with its arguments, names and annotations, and usually stops such a
/// table first. The largest class of the real applications this crate is tested on
/// resolves to a few thousand types.
pub const MAX_TYPES: usize = 1 << 18;

/// Defines an enum whose values have a number (the protobuf enum number or the value of
/// a flag field) and the constant name kotlin-metadata-jvm gives them.
macro_rules! km_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $( $(#[$vmeta:meta])* $variant:ident = $num:literal => $text:literal, )* }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )*
        }

        impl $name {
            /// The value with number `n`, or `None` for a number Kotlin does not define.
            #[must_use]
            pub const fn from_number(n: i32) -> Option<Self> {
                match n {
                    $( $num => Some(Self::$variant), )*
                    _ => None,
                }
            }

            /// The value's number.
            #[must_use]
            pub const fn number(self) -> i32 {
                match self {
                    $( Self::$variant => $num, )*
                }
            }

            /// The constant's name in kotlin-metadata-jvm, such as `PUBLIC`.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $( Self::$variant => $text, )*
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.name())
            }
        }
    };
}

km_enum! {
    /// The variance of a type parameter or a type argument (`TypeParameter.Variance`).
    KmVariance {
        /// `in T`.
        In = 0 => "IN",
        /// `out T`.
        Out = 1 => "OUT",
        /// `T`.
        Invariant = 2 => "INVARIANT",
    }
}

km_enum! {
    /// The level of the diagnostic for a version requirement that is not met
    /// (`VersionRequirement.Level`).
    KmVersionRequirementLevel {
        /// A warning.
        Warning = 0 => "WARNING",
        /// An error.
        Error = 1 => "ERROR",
        /// The declaration is hidden.
        Hidden = 2 => "HIDDEN",
    }
}

km_enum! {
    /// Which version a version requirement is about (`VersionRequirement.VersionKind`).
    /// kotlin-metadata-jvm's `UNKNOWN`, for a requirement missing from the table, is
    /// `None` in [`KmVersionRequirement::kind`].
    KmVersionRequirementVersionKind {
        /// The language version.
        LanguageVersion = 0 => "LANGUAGE_VERSION",
        /// The compiler version.
        CompilerVersion = 1 => "COMPILER_VERSION",
        /// The API version.
        ApiVersion = 2 => "API_VERSION",
    }
}

km_enum! {
    /// The kind of an effect of a contract (`Effect.EffectType`).
    KmEffectType {
        /// `returns(value)`.
        ReturnsConstant = 0 => "RETURNS_CONSTANT",
        /// `callsInPlace(lambda)`.
        Calls = 1 => "CALLS",
        /// `returnsNotNull()`.
        ReturnsNotNull = 2 => "RETURNS_NOT_NULL",
        /// `returnsResultOf(...)`.
        ReturnsResultOf = 3 => "RETURNS_RESULT_OF",
        /// `returns(parameter)`. New in the master schema; kotlin-metadata-jvm 2.4.21
        /// does not know it and drops such effects.
        ReturnsParameter = 4 => "RETURNS_PARAMETER",
    }
}

km_enum! {
    /// How often a `callsInPlace` lambda is invoked (`Effect.InvocationKind`).
    KmEffectInvocationKind {
        /// At most once.
        AtMostOnce = 0 => "AT_MOST_ONCE",
        /// Exactly once.
        ExactlyOnce = 1 => "EXACTLY_ONCE",
        /// At least once.
        AtLeastOnce = 2 => "AT_LEAST_ONCE",
    }
}

km_enum! {
    /// A constant in a contract expression (`Expression.ConstantValue`).
    KmConstantValue {
        /// `true`.
        True = 0 => "true",
        /// `false`.
        False = 1 => "false",
        /// `null`.
        Null = 2 => "null",
    }
}

km_enum! {
    /// The visibility of a declaration (`Visibility`, three bits of the flags).
    KmVisibility {
        /// `internal`.
        Internal = 0 => "INTERNAL",
        /// `private`.
        Private = 1 => "PRIVATE",
        /// `protected`.
        Protected = 2 => "PROTECTED",
        /// `public`.
        Public = 3 => "PUBLIC",
        /// `private` to `this`.
        PrivateToThis = 4 => "PRIVATE_TO_THIS",
        /// Local to a function.
        Local = 5 => "LOCAL",
    }
}

km_enum! {
    /// The modality of a declaration (`Modality`, two bits of the flags).
    KmModality {
        /// `final`.
        Final = 0 => "FINAL",
        /// `open`.
        Open = 1 => "OPEN",
        /// `abstract`.
        Abstract = 2 => "ABSTRACT",
        /// `sealed`.
        Sealed = 3 => "SEALED",
    }
}

km_enum! {
    /// The kind of a class (`Class.Kind`, three bits of the flags).
    KmClassKind {
        /// A class.
        Class = 0 => "CLASS",
        /// An interface.
        Interface = 1 => "INTERFACE",
        /// An enum class.
        EnumClass = 2 => "ENUM_CLASS",
        /// An enum entry with a body.
        EnumEntry = 3 => "ENUM_ENTRY",
        /// An annotation class.
        AnnotationClass = 4 => "ANNOTATION_CLASS",
        /// An `object`.
        Object = 5 => "OBJECT",
        /// A `companion object`.
        CompanionObject = 6 => "COMPANION_OBJECT",
    }
}

km_enum! {
    /// Where a member comes from (`MemberKind`, two bits of the flags).
    KmMemberKind {
        /// Declared in the class.
        Declaration = 0 => "DECLARATION",
        /// Inherited without being overridden.
        FakeOverride = 1 => "FAKE_OVERRIDE",
        /// Generated by interface delegation.
        Delegation = 2 => "DELEGATION",
        /// Synthesized by the compiler (`copy`, `componentN`, ...).
        Synthesized = 3 => "SYNTHESIZED",
    }
}

km_enum! {
    /// Whether the result of a call must be used (`ReturnValueStatus`, two bits of the
    /// flags).
    KmReturnValueStatus {
        /// Nothing is declared.
        Unspecified = 0 => "UNSPECIFIED",
        /// `@MustUseReturnValue`.
        MustUse = 1 => "MUST_USE",
        /// `@IgnorableReturnValue`.
        ExplicitlyIgnorable = 2 => "EXPLICITLY_IGNORABLE",
    }
}

/// Bit `n` of `flags`.
const fn bit(flags: i32, n: u32) -> bool {
    (flags >> n) & 1 != 0
}

/// The `width` bits of `flags` from bit `offset` up.
const fn field(flags: i32, offset: u32, width: u32) -> i32 {
    (flags >> offset) & ((1 << width) - 1)
}

/// Offset of the visibility field, shared by every declaration that has one.
const VISIBILITY: u32 = 1;
/// Offset of the modality field.
const MODALITY: u32 = 4;
/// Offset of the class kind and of the member kind.
const KIND: u32 = 6;

/// Defines a flag newtype with the accessors every declaration has.
macro_rules! km_flags {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub struct $name(pub i32);

        impl $name {
            /// The flags as kotlin-metadata-jvm stores them.
            #[must_use]
            pub const fn bits(self) -> i32 {
                self.0
            }
        }
    };
}

km_flags! {
    /// The flags of a class: `hasAnnotations`, visibility, modality, kind, `isInner`,
    /// `isData`, `isExternal`, `isExpect`, `isValue`, `isFunInterface`,
    /// `hasEnumEntries` and `isRichError`, from bit 0 up.
    KmClassFlags
}

impl KmClassFlags {
    /// Whether the class has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7, which Kotlin does not
    /// define.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }

    /// The modality (bits 4 and 5).
    #[must_use]
    pub const fn modality(self) -> KmModality {
        modality(self.0)
    }

    /// The kind (bits 6 to 8), or `None` for 7, which Kotlin does not define.
    #[must_use]
    pub const fn kind(self) -> Option<KmClassKind> {
        KmClassKind::from_number(field(self.0, KIND, 3))
    }

    /// `inner` (bit 9).
    #[must_use]
    pub const fn is_inner(self) -> bool {
        bit(self.0, 9)
    }

    /// `data` (bit 10).
    #[must_use]
    pub const fn is_data(self) -> bool {
        bit(self.0, 10)
    }

    /// `external` (bit 11).
    #[must_use]
    pub const fn is_external(self) -> bool {
        bit(self.0, 11)
    }

    /// `expect` (bit 12).
    #[must_use]
    pub const fn is_expect(self) -> bool {
        bit(self.0, 12)
    }

    /// `value` or `inline` class (bit 13).
    #[must_use]
    pub const fn is_value(self) -> bool {
        bit(self.0, 13)
    }

    /// `fun interface` (bit 14).
    #[must_use]
    pub const fn is_fun_interface(self) -> bool {
        bit(self.0, 14)
    }

    /// An enum class whose `entries` property exists (bit 15).
    #[must_use]
    pub const fn has_enum_entries(self) -> bool {
        bit(self.0, 15)
    }

    /// A rich error class (bit 16; new in the master schema).
    #[must_use]
    pub const fn is_rich_error(self) -> bool {
        bit(self.0, 16)
    }
}

km_flags! {
    /// The flags of a constructor: `hasAnnotations`, visibility, `isSecondary`,
    /// `hasNonStableParameterNames` and the return value status, from bit 0 up.
    KmConstructorFlags
}

impl KmConstructorFlags {
    /// Whether the constructor has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }

    /// A secondary constructor (bit 4).
    #[must_use]
    pub const fn is_secondary(self) -> bool {
        bit(self.0, 4)
    }

    /// The parameter names are not stable (bit 5; Kotlin/Native only).
    #[must_use]
    pub const fn has_non_stable_parameter_names(self) -> bool {
        bit(self.0, 5)
    }

    /// The return value status (bits 6 and 7), or `None` for 3.
    #[must_use]
    pub const fn return_value_status(self) -> Option<KmReturnValueStatus> {
        KmReturnValueStatus::from_number(field(self.0, 6, 2))
    }
}

km_flags! {
    /// The flags of a function: `hasAnnotations`, visibility, modality, member kind,
    /// `isOperator`, `isInfix`, `isInline`, `isTailrec`, `isExternal`, `isSuspend`,
    /// `isExpect`, `hasNonStableParameterNames`, the return value status and
    /// `isStatic`, from bit 0 up.
    KmFunctionFlags
}

impl KmFunctionFlags {
    /// Whether the function has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }

    /// The modality (bits 4 and 5).
    #[must_use]
    pub const fn modality(self) -> KmModality {
        modality(self.0)
    }

    /// The member kind (bits 6 and 7).
    #[must_use]
    pub const fn kind(self) -> KmMemberKind {
        member_kind(self.0)
    }

    /// `operator` (bit 8).
    #[must_use]
    pub const fn is_operator(self) -> bool {
        bit(self.0, 8)
    }

    /// `infix` (bit 9).
    #[must_use]
    pub const fn is_infix(self) -> bool {
        bit(self.0, 9)
    }

    /// `inline` (bit 10).
    #[must_use]
    pub const fn is_inline(self) -> bool {
        bit(self.0, 10)
    }

    /// `tailrec` (bit 11).
    #[must_use]
    pub const fn is_tailrec(self) -> bool {
        bit(self.0, 11)
    }

    /// `external` (bit 12).
    #[must_use]
    pub const fn is_external(self) -> bool {
        bit(self.0, 12)
    }

    /// `suspend` (bit 13).
    #[must_use]
    pub const fn is_suspend(self) -> bool {
        bit(self.0, 13)
    }

    /// `expect` (bit 14).
    #[must_use]
    pub const fn is_expect(self) -> bool {
        bit(self.0, 14)
    }

    /// The parameter names are not stable (bit 15; Kotlin/Native only).
    #[must_use]
    pub const fn has_non_stable_parameter_names(self) -> bool {
        bit(self.0, 15)
    }

    /// The return value status (bits 16 and 17), or `None` for 3.
    #[must_use]
    pub const fn return_value_status(self) -> Option<KmReturnValueStatus> {
        KmReturnValueStatus::from_number(field(self.0, 16, 2))
    }

    /// A static function of a Java class seen from Kotlin (bit 18).
    #[must_use]
    pub const fn is_static(self) -> bool {
        bit(self.0, 18)
    }
}

km_flags! {
    /// The flags of a property: `hasAnnotations`, visibility, modality, member kind,
    /// `isVar`, `hasGetter`, `hasSetter`, `isConst`, `isLateinit`, `hasConstant`,
    /// `isExternal`, `isDelegated`, `isExpect`, the return value status and
    /// `isStatic`, from bit 0 up. As kotlin-metadata-jvm does, decoding sets
    /// `hasGetter` on every property.
    KmPropertyFlags
}

impl KmPropertyFlags {
    /// The `hasGetter` bit, which decoding sets on every property.
    pub const HAS_GETTER: i32 = 1 << 9;
    /// The `hasSetter` bit: the property has a [`KmProperty::setter`].
    pub const HAS_SETTER: i32 = 1 << 10;

    /// Whether the property has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }

    /// The modality (bits 4 and 5).
    #[must_use]
    pub const fn modality(self) -> KmModality {
        modality(self.0)
    }

    /// The member kind (bits 6 and 7).
    #[must_use]
    pub const fn kind(self) -> KmMemberKind {
        member_kind(self.0)
    }

    /// `var` (bit 8).
    #[must_use]
    pub const fn is_var(self) -> bool {
        bit(self.0, 8)
    }

    /// The property has a getter (bit 9).
    #[must_use]
    pub const fn has_getter(self) -> bool {
        bit(self.0, 9)
    }

    /// The property has a setter (bit 10).
    #[must_use]
    pub const fn has_setter(self) -> bool {
        bit(self.0, 10)
    }

    /// `const` (bit 11).
    #[must_use]
    pub const fn is_const(self) -> bool {
        bit(self.0, 11)
    }

    /// `lateinit` (bit 12).
    #[must_use]
    pub const fn is_lateinit(self) -> bool {
        bit(self.0, 12)
    }

    /// The property has a compile-time constant value (bit 13).
    #[must_use]
    pub const fn has_constant(self) -> bool {
        bit(self.0, 13)
    }

    /// `external` (bit 14).
    #[must_use]
    pub const fn is_external(self) -> bool {
        bit(self.0, 14)
    }

    /// A delegated property, `val x by ...` (bit 15).
    #[must_use]
    pub const fn is_delegated(self) -> bool {
        bit(self.0, 15)
    }

    /// `expect` (bit 16).
    #[must_use]
    pub const fn is_expect(self) -> bool {
        bit(self.0, 16)
    }

    /// The return value status (bits 17 and 18), or `None` for 3.
    #[must_use]
    pub const fn return_value_status(self) -> Option<KmReturnValueStatus> {
        KmReturnValueStatus::from_number(field(self.0, 17, 2))
    }

    /// A static field of a Java class seen from Kotlin (bit 19).
    #[must_use]
    pub const fn is_static(self) -> bool {
        bit(self.0, 19)
    }
}

km_flags! {
    /// The flags of a property getter or setter: `hasAnnotations`, visibility,
    /// modality, `isNotDefault`, `isExternal` and `isInline`, from bit 0 up.
    KmPropertyAccessorFlags
}

impl KmPropertyAccessorFlags {
    /// Whether the accessor has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }

    /// The modality (bits 4 and 5).
    #[must_use]
    pub const fn modality(self) -> KmModality {
        modality(self.0)
    }

    /// The accessor has a body of its own (bit 6).
    #[must_use]
    pub const fn is_not_default(self) -> bool {
        bit(self.0, 6)
    }

    /// `external` (bit 7).
    #[must_use]
    pub const fn is_external(self) -> bool {
        bit(self.0, 7)
    }

    /// `inline` (bit 8).
    #[must_use]
    pub const fn is_inline(self) -> bool {
        bit(self.0, 8)
    }
}

km_flags! {
    /// The flags of a value parameter: `hasAnnotations`, `declaresDefaultValue`,
    /// `isCrossinline` and `isNoinline`, from bit 0 up.
    KmValueParameterFlags
}

impl KmValueParameterFlags {
    /// Whether the parameter has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The parameter declares a default value (bit 1).
    #[must_use]
    pub const fn declares_default_value(self) -> bool {
        bit(self.0, 1)
    }

    /// `crossinline` (bit 2).
    #[must_use]
    pub const fn is_crossinline(self) -> bool {
        bit(self.0, 2)
    }

    /// `noinline` (bit 3).
    #[must_use]
    pub const fn is_noinline(self) -> bool {
        bit(self.0, 3)
    }
}

km_flags! {
    /// The flags of a type alias: `hasAnnotations` and visibility, from bit 0 up.
    KmTypeAliasFlags
}

impl KmTypeAliasFlags {
    /// Whether the type alias has annotations (bit 0).
    #[must_use]
    pub const fn has_annotations(self) -> bool {
        bit(self.0, 0)
    }

    /// The visibility (bits 1 to 3), or `None` for 6 and 7.
    #[must_use]
    pub const fn visibility(self) -> Option<KmVisibility> {
        KmVisibility::from_number(field(self.0, VISIBILITY, 3))
    }
}

km_flags! {
    /// The flags of a type as kotlin-metadata-jvm stores them: nullability in bit 0,
    /// then the `Type.flags` of the metadata shifted up by one, `isSuspend` in bit 1
    /// and `isDefinitelyNonNull` in bit 2.
    KmTypeFlags
}

impl KmTypeFlags {
    /// The type is nullable, `T?` (bit 0).
    #[must_use]
    pub const fn is_nullable(self) -> bool {
        bit(self.0, 0)
    }

    /// A suspend function type (bit 1).
    #[must_use]
    pub const fn is_suspend(self) -> bool {
        bit(self.0, 1)
    }

    /// A definitely non-null type, `T & Any` (bit 2).
    #[must_use]
    pub const fn is_definitely_non_null(self) -> bool {
        bit(self.0, 2)
    }
}

km_flags! {
    /// The flags of a type parameter: `isReified` in bit 0.
    KmTypeParameterFlags
}

impl KmTypeParameterFlags {
    /// `reified` (bit 0).
    #[must_use]
    pub const fn is_reified(self) -> bool {
        bit(self.0, 0)
    }
}

km_flags! {
    /// The flags of a contract expression: `isNegated` in bit 0 and
    /// `isNullCheckPredicate` in bit 1.
    KmEffectExpressionFlags
}

impl KmEffectExpressionFlags {
    /// The expression is negated (bit 0).
    #[must_use]
    pub const fn is_negated(self) -> bool {
        bit(self.0, 0)
    }

    /// The expression tests its parameter for `null` (bit 1).
    #[must_use]
    pub const fn is_null_check_predicate(self) -> bool {
        bit(self.0, 1)
    }
}

km_flags! {
    /// The JVM flags of a class (`jvm_class_flags`): `hasMethodBodiesInInterface` in
    /// bit 0 and `isCompiledInCompatibilityMode` in bit 1.
    KmJvmClassFlags
}

impl KmJvmClassFlags {
    /// The interface's default methods have their bodies in the interface, not in
    /// `DefaultImpls` (bit 0).
    #[must_use]
    pub const fn has_method_bodies_in_interface(self) -> bool {
        bit(self.0, 0)
    }

    /// The interface was compiled in `-Xjvm-default=all-compatibility` mode (bit 1).
    #[must_use]
    pub const fn is_compiled_in_compatibility_mode(self) -> bool {
        bit(self.0, 1)
    }
}

km_flags! {
    /// The JVM flags of a property (the `flags` extension):
    /// `isMovedFromInterfaceCompanion` in bit 0.
    KmJvmPropertyFlags
}

impl KmJvmPropertyFlags {
    /// The property is declared in an interface companion and its field lives in the
    /// interface (bit 0).
    #[must_use]
    pub const fn is_moved_from_interface_companion(self) -> bool {
        bit(self.0, 0)
    }
}

const fn modality(flags: i32) -> KmModality {
    match field(flags, MODALITY, 2) {
        0 => KmModality::Final,
        1 => KmModality::Open,
        2 => KmModality::Abstract,
        _ => KmModality::Sealed,
    }
}

const fn member_kind(flags: i32) -> KmMemberKind {
    match field(flags, KIND, 2) {
        0 => KmMemberKind::Declaration,
        1 => KmMemberKind::FakeOverride,
        2 => KmMemberKind::Delegation,
        _ => KmMemberKind::Synthesized,
    }
}

/// The JVM name and descriptor of a method, such as `getX` and `()I`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JvmMethodSignature {
    /// The method's name.
    pub name: String,
    /// The method's descriptor.
    pub descriptor: String,
}

impl fmt::Display for JvmMethodSignature {
    /// The name followed by the descriptor, `getX()I`, as kotlin-metadata-jvm writes
    /// it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.name, self.descriptor)
    }
}

/// The JVM name and descriptor of a field, such as `x` and `I`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JvmFieldSignature {
    /// The field's name.
    pub name: String,
    /// The field's type descriptor.
    pub descriptor: String,
}

impl fmt::Display for JvmFieldSignature {
    /// The name, a colon and the descriptor, `x:I`, as kotlin-metadata-jvm writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.name, self.descriptor)
    }
}

/// A class: the metadata of `kotlin.Metadata` kind 1.
#[derive(Clone, Debug, PartialEq)]
pub struct KmClass {
    /// The flags; 6 (a public final class) when the metadata does not give them.
    pub flags: KmClassFlags,
    /// The class name, `fx/kotlin/classes/Shape.Circle`.
    pub name: String,
    /// The type parameters.
    pub type_parameters: Vec<KmTypeParameter>,
    /// The supertypes.
    pub supertypes: Vec<KmType>,
    /// The functions.
    pub functions: Vec<KmFunction>,
    /// The properties.
    pub properties: Vec<KmProperty>,
    /// The type aliases.
    pub type_aliases: Vec<KmTypeAlias>,
    /// The constructors.
    pub constructors: Vec<KmConstructor>,
    /// The simple name of the companion object.
    pub companion_object: Option<String>,
    /// The simple names of the nested classes.
    pub nested_classes: Vec<String>,
    /// The entries of an enum class.
    pub enum_entries: Vec<KmEnumEntry>,
    /// The class names of the direct subclasses of a sealed class.
    pub sealed_subclasses: Vec<String>,
    /// The name of the underlying property of a value class.
    pub inline_class_underlying_property_name: Option<String>,
    /// The underlying type of a value class, taken from the underlying property when
    /// the metadata does not give it.
    pub inline_class_underlying_type: Option<KmType>,
    /// The context receiver types.
    pub context_receiver_types: Vec<KmType>,
    /// The version requirements.
    pub version_requirements: Vec<KmVersionRequirement>,
    /// Data of compiler plugins, one entry per plugin id.
    pub compiler_plugin_data: Vec<KmCompilerPluginData>,
    /// Annotations stored in the metadata (most annotations are in the class file).
    pub annotations: Vec<KmAnnotation>,
    /// The JVM module name; `main` when the metadata does not give one.
    pub module_name: String,
    /// The JVM name of the anonymous object this class was copied from, for anonymous
    /// objects of inlined functions.
    pub anonymous_object_origin_name: Option<String>,
    /// Local delegated properties of the class's functions.
    pub local_delegated_properties: Vec<KmProperty>,
    /// The JVM flags; 0 when absent.
    pub jvm_flags: KmJvmClassFlags,
}

impl KmClass {
    /// The type parameter with id `id` that this class declares (the first, should the
    /// metadata repeat an id). A [`KmClassifier::TypeParameter`] names the innermost
    /// such declaration: look here first, then in the enclosing class.
    #[must_use]
    pub fn type_parameter(&self, id: i32) -> Option<&KmTypeParameter> {
        self.type_parameters.iter().find(|p| p.id == id)
    }
}

/// The top-level declarations of a file facade or multi-file class part: the metadata
/// of `kotlin.Metadata` kinds 2 and 5.
#[derive(Clone, Debug, PartialEq)]
pub struct KmPackage {
    /// The functions.
    pub functions: Vec<KmFunction>,
    /// The properties.
    pub properties: Vec<KmProperty>,
    /// The type aliases.
    pub type_aliases: Vec<KmTypeAlias>,
    /// The JVM module name; `main` when the metadata does not give one.
    pub module_name: String,
    /// Local delegated properties of the file's functions.
    pub local_delegated_properties: Vec<KmProperty>,
}

/// The function of a lambda class: the metadata of `kotlin.Metadata` kind 3 when it
/// is a lambda.
#[derive(Clone, Debug, PartialEq)]
pub struct KmLambda {
    /// The lambda's signature as a function.
    pub function: KmFunction,
}

/// A constructor.
#[derive(Clone, Debug, PartialEq)]
pub struct KmConstructor {
    /// The flags; 6 (public) when the metadata does not give them.
    pub flags: KmConstructorFlags,
    /// The value parameters.
    pub value_parameters: Vec<KmValueParameter>,
    /// The version requirements.
    pub version_requirements: Vec<KmVersionRequirement>,
    /// Data of compiler plugins, one entry per plugin id.
    pub compiler_plugin_data: Vec<KmCompilerPluginData>,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
    /// The JVM signature, `<init>` with a descriptor computed from the parameter types
    /// when the metadata does not give it; `None` when it cannot be computed.
    pub signature: Option<JvmMethodSignature>,
}

/// A function.
#[derive(Clone, Debug, PartialEq)]
pub struct KmFunction {
    /// The flags; 6 (public final) when the metadata does not give them.
    pub flags: KmFunctionFlags,
    /// The name.
    pub name: String,
    /// The type parameters.
    pub type_parameters: Vec<KmTypeParameter>,
    /// The receiver type of an extension function.
    pub receiver_parameter_type: Option<KmType>,
    /// The receiver type of a companion extension (new in the master schema;
    /// kotlin-metadata-jvm 2.4.21 does not read it).
    pub companion_extension_receiver_type: Option<KmType>,
    /// Annotations of the extension receiver.
    pub extension_receiver_parameter_annotations: Vec<KmAnnotation>,
    /// The context parameters. Context receivers of older metadata become parameters
    /// named `_`, as kotlin-metadata-jvm reads them.
    pub context_parameters: Vec<KmValueParameter>,
    /// The value parameters.
    pub value_parameters: Vec<KmValueParameter>,
    /// The return type.
    pub return_type: KmType,
    /// The contract.
    pub contract: Option<KmContract>,
    /// The version requirements.
    pub version_requirements: Vec<KmVersionRequirement>,
    /// Data of compiler plugins, one entry per plugin id.
    pub compiler_plugin_data: Vec<KmCompilerPluginData>,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
    /// The JVM signature. The name defaults to the function's name and the
    /// descriptor is computed from the types when the metadata does not give them;
    /// `None` when it cannot be computed.
    pub signature: Option<JvmMethodSignature>,
    /// The JVM name of the lambda class this one was copied from, for lambdas of
    /// inlined functions.
    pub lambda_class_origin_name: Option<String>,
}

impl KmFunction {
    /// The type parameter with id `id` that this function declares (the first, should the
    /// metadata repeat an id). A [`KmClassifier::TypeParameter`] names the innermost
    /// such declaration: look here first, then in the enclosing class.
    #[must_use]
    pub fn type_parameter(&self, id: i32) -> Option<&KmTypeParameter> {
        self.type_parameters.iter().find(|p| p.id == id)
    }
}

/// The flags and annotations of a property getter or setter.
#[derive(Clone, Debug, PartialEq)]
pub struct KmPropertyAccessorAttributes {
    /// The flags. When the metadata does not give them, they are the property's
    /// `hasAnnotations`, visibility and modality.
    pub flags: KmPropertyAccessorFlags,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
}

/// A property.
#[derive(Clone, Debug, PartialEq)]
pub struct KmProperty {
    /// The flags, with `hasGetter` set; 518 (a public final property with a getter)
    /// when the metadata does not give them.
    pub flags: KmPropertyFlags,
    /// The name.
    pub name: String,
    /// The getter.
    pub getter: KmPropertyAccessorAttributes,
    /// The setter, present when the flags say `hasSetter`.
    pub setter: Option<KmPropertyAccessorAttributes>,
    /// The type parameters.
    pub type_parameters: Vec<KmTypeParameter>,
    /// The receiver type of an extension property.
    pub receiver_parameter_type: Option<KmType>,
    /// The receiver type of a companion extension (new in the master schema;
    /// kotlin-metadata-jvm 2.4.21 does not read it).
    pub companion_extension_receiver_type: Option<KmType>,
    /// Annotations of the extension receiver.
    pub extension_receiver_parameter_annotations: Vec<KmAnnotation>,
    /// The context parameters, with older context receivers as parameters named `_`.
    pub context_parameters: Vec<KmValueParameter>,
    /// The setter's value parameter, when the metadata gives it.
    pub setter_parameter: Option<KmValueParameter>,
    /// The property's type.
    pub return_type: KmType,
    /// The version requirements.
    pub version_requirements: Vec<KmVersionRequirement>,
    /// Data of compiler plugins, one entry per plugin id.
    pub compiler_plugin_data: Vec<KmCompilerPluginData>,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
    /// Annotations of the backing field.
    pub backing_field_annotations: Vec<KmAnnotation>,
    /// Annotations of the delegate field.
    pub delegate_field_annotations: Vec<KmAnnotation>,
    /// The JVM flags; 0 when absent.
    pub jvm_flags: KmJvmPropertyFlags,
    /// The backing field, when the metadata names one. Its name defaults to the
    /// property's and its descriptor is computed from the type when absent.
    pub field_signature: Option<JvmFieldSignature>,
    /// The getter method.
    pub getter_signature: Option<JvmMethodSignature>,
    /// The setter method.
    pub setter_signature: Option<JvmMethodSignature>,
    /// The synthetic method that carries the property's annotations.
    pub synthetic_method_for_annotations: Option<JvmMethodSignature>,
    /// The method that returns the delegate when its field was optimized away.
    pub synthetic_method_for_delegate: Option<JvmMethodSignature>,
}

impl KmProperty {
    /// The type parameter with id `id` that this property declares (the first, should the
    /// metadata repeat an id). A [`KmClassifier::TypeParameter`] names the innermost
    /// such declaration: look here first, then in the enclosing class.
    #[must_use]
    pub fn type_parameter(&self, id: i32) -> Option<&KmTypeParameter> {
        self.type_parameters.iter().find(|p| p.id == id)
    }
}

/// A type alias.
#[derive(Clone, Debug, PartialEq)]
pub struct KmTypeAlias {
    /// The flags; 6 (public) when the metadata does not give them.
    pub flags: KmTypeAliasFlags,
    /// The name.
    pub name: String,
    /// The type parameters.
    pub type_parameters: Vec<KmTypeParameter>,
    /// The type as written on the right-hand side.
    pub underlying_type: KmType,
    /// The underlying type with every type alias in it expanded.
    pub expanded_type: KmType,
    /// Annotations.
    pub annotations: Vec<KmAnnotation>,
    /// The version requirements.
    pub version_requirements: Vec<KmVersionRequirement>,
    /// Data of compiler plugins, one entry per plugin id.
    pub compiler_plugin_data: Vec<KmCompilerPluginData>,
}

impl KmTypeAlias {
    /// The type parameter with id `id` that this type alias declares (the first, should the
    /// metadata repeat an id). A [`KmClassifier::TypeParameter`] names the innermost
    /// such declaration: look here first, then in the enclosing class.
    #[must_use]
    pub fn type_parameter(&self, id: i32) -> Option<&KmTypeParameter> {
        self.type_parameters.iter().find(|p| p.id == id)
    }
}

/// A value parameter, or a context parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct KmValueParameter {
    /// The flags; 0 when the metadata does not give them.
    pub flags: KmValueParameterFlags,
    /// The name.
    pub name: String,
    /// The type; for a `vararg` parameter, the array type.
    pub type_: KmType,
    /// The element type of a `vararg` parameter.
    pub vararg_element_type: Option<KmType>,
    /// The default value of a parameter of an annotation class.
    pub annotation_parameter_default_value: Option<KmAnnotationArgument>,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
}

/// A type parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct KmTypeParameter {
    /// The flags.
    pub flags: KmTypeParameterFlags,
    /// The name.
    pub name: String,
    /// The id that [`KmClassifier::TypeParameter`] refers to it by.
    pub id: i32,
    /// The declaration-site variance.
    pub variance: KmVariance,
    /// The upper bounds.
    pub upper_bounds: Vec<KmType>,
    /// Annotations.
    pub annotations: Vec<KmAnnotation>,
}

/// An entry of an enum class.
#[derive(Clone, Debug, PartialEq)]
pub struct KmEnumEntry {
    /// The name.
    pub name: String,
    /// Annotations stored in the metadata.
    pub annotations: Vec<KmAnnotation>,
}

/// A type.
#[derive(Clone, Debug, PartialEq)]
pub struct KmType {
    /// The flags: nullability, `suspend` and definitely-non-null.
    pub flags: KmTypeFlags,
    /// What the type is: a class, a type parameter or a type alias.
    pub classifier: KmClassifier,
    /// The type arguments.
    pub arguments: Vec<KmTypeProjection>,
    /// The type alias this type is the expansion of.
    pub abbreviated_type: Option<Box<KmType>>,
    /// The outer type of an inner class type, `Outer<A>` of `Outer<A>.Inner<B>`.
    pub outer_type: Option<Box<KmType>>,
    /// The upper bound of a flexible (platform) type; this type is its lower bound.
    pub flexible_type_upper_bound: Option<Box<KmFlexibleTypeUpperBound>>,
    /// Whether the type is a raw Java type.
    pub is_raw: bool,
    /// The type's annotations, such as `@kotlin/ExtensionFunctionType`.
    pub annotations: Vec<KmAnnotation>,
}

impl KmType {
    /// Whether the type is nullable, `T?`.
    #[must_use]
    pub const fn is_nullable(&self) -> bool {
        self.flags.is_nullable()
    }
}

/// What a type is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KmClassifier {
    /// A class, by its class name.
    Class(String),
    /// A type parameter, by its [`KmTypeParameter::id`].
    TypeParameter(i32),
    /// A type alias, by its class name.
    TypeAlias(String),
}

/// A type argument.
#[derive(Clone, Debug, PartialEq)]
pub enum KmTypeProjection {
    /// `*`.
    Star,
    /// A type with a use-site variance.
    Type {
        /// The variance: `in`, `out` or none.
        variance: KmVariance,
        /// The type.
        type_: KmType,
    },
}

/// The upper bound of a flexible type.
#[derive(Clone, Debug, PartialEq)]
pub struct KmFlexibleTypeUpperBound {
    /// The upper bound.
    pub type_: KmType,
    /// The kind of flexibility, such as `kotlin.jvm.PlatformType`.
    pub type_flexibility_id: Option<String>,
}

/// A version: major, minor and patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KmVersion {
    /// The major version.
    pub major: i32,
    /// The minor version.
    pub minor: i32,
    /// The patch version.
    pub patch: i32,
}

impl KmVersion {
    /// The version of a requirement that names none, 256.256.256: no version meets
    /// it.
    pub const INFINITY: Self = Self {
        major: 256,
        minor: 256,
        patch: 256,
    };
}

impl fmt::Display for KmVersion {
    /// `major.minor.patch`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A version requirement: a compiler, language or API version a declaration needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KmVersionRequirement {
    /// Which version is required, or `None` (kotlin-metadata-jvm's `UNKNOWN`) when the
    /// requirement is missing from the table of metadata older than 1.4.
    pub kind: Option<KmVersionRequirementVersionKind>,
    /// The level of the diagnostic; [`KmVersionRequirementLevel::Hidden`] for a
    /// missing requirement.
    pub level: KmVersionRequirementLevel,
    /// The error code of the diagnostic.
    pub error_code: Option<i32>,
    /// The message of the diagnostic.
    pub message: Option<String>,
    /// The required version; [`KmVersion::INFINITY`] when none is given.
    pub version: KmVersion,
}

/// The contract of a function.
#[derive(Clone, Debug, PartialEq)]
pub struct KmContract {
    /// The effects.
    pub effects: Vec<KmEffect>,
}

/// An effect of a contract.
#[derive(Clone, Debug, PartialEq)]
pub struct KmEffect {
    /// The kind of effect.
    pub type_: KmEffectType,
    /// How often a `callsInPlace` lambda is invoked.
    pub invocation_kind: Option<KmEffectInvocationKind>,
    /// The arguments of the effect.
    pub constructor_arguments: Vec<KmEffectExpression>,
    /// The condition of a conditional effect.
    pub conclusion: Option<KmEffectExpression>,
}

/// A boolean expression of a contract.
#[derive(Clone, Debug, PartialEq)]
pub struct KmEffectExpression {
    /// The flags.
    pub flags: KmEffectExpressionFlags,
    /// The one-based index of the value parameter the expression is about; 0 is the
    /// extension receiver.
    pub parameter_index: Option<i32>,
    /// A constant.
    pub constant_value: Option<KmConstantValue>,
    /// The type of an `is` test.
    pub is_instance_type: Option<KmType>,
    /// Operands of a conjunction.
    pub and_arguments: Vec<KmEffectExpression>,
    /// Operands of a disjunction.
    pub or_arguments: Vec<KmEffectExpression>,
}

/// An annotation stored in the metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct KmAnnotation {
    /// The annotation class's class name.
    pub class_name: String,
    /// The arguments by parameter name, in the order of their first occurrence; a
    /// name given twice keeps its last value.
    pub arguments: Vec<(String, KmAnnotationArgument)>,
}

impl KmAnnotation {
    /// The argument for the parameter `name`.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&KmAnnotationArgument> {
        self.arguments
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
    }
}

/// The value of an annotation argument.
#[derive(Clone, Debug, PartialEq)]
pub enum KmAnnotationArgument {
    /// A `Byte`.
    Byte(i8),
    /// A `Char`, as its UTF-16 unit.
    Char(u16),
    /// A `Short`.
    Short(i16),
    /// An `Int`.
    Int(i32),
    /// A `Long`.
    Long(i64),
    /// A `Float`.
    Float(f32),
    /// A `Double`.
    Double(f64),
    /// A `Boolean`.
    Boolean(bool),
    /// A `UByte`.
    UByte(u8),
    /// A `UShort`.
    UShort(u16),
    /// A `UInt`.
    UInt(u32),
    /// A `ULong`.
    ULong(u64),
    /// A `String`.
    String(String),
    /// A class literal `C::class`, by class name.
    KClass(String),
    /// An array class literal `Array<Array<C>>::class`.
    ArrayKClass {
        /// The element class's class name.
        class_name: String,
        /// How many `Array` levels wrap it; at least 1.
        array_dimension_count: i32,
    },
    /// An enum entry.
    Enum {
        /// The enum class's class name.
        enum_class_name: String,
        /// The entry's name.
        enum_entry_name: String,
    },
    /// A nested annotation.
    Annotation(KmAnnotation),
    /// An array.
    Array(Vec<KmAnnotationArgument>),
}

/// Data a compiler plugin attached to a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KmCompilerPluginData {
    /// The plugin's id.
    pub plugin_id: String,
    /// The data.
    pub data: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enums_have_the_numbers_and_names_of_kotlin() {
        assert_eq!(KmVariance::from_number(2), Some(KmVariance::Invariant));
        assert_eq!(KmVariance::In.name(), "IN");
        assert_eq!(KmVisibility::from_number(3), Some(KmVisibility::Public));
        assert_eq!(KmVisibility::from_number(6), None);
        assert_eq!(KmVisibility::PrivateToThis.to_string(), "PRIVATE_TO_THIS");
        assert_eq!(KmClassKind::CompanionObject.number(), 6);
        assert_eq!(KmClassKind::from_number(7), None);
        assert_eq!(
            KmEffectType::from_number(4),
            Some(KmEffectType::ReturnsParameter)
        );
        assert_eq!(KmConstantValue::Null.name(), "null");
        for n in 0..3 {
            let k = KmVersionRequirementVersionKind::from_number(n).unwrap();
            assert_eq!(k.number(), n);
        }
    }

    #[test]
    fn class_flags_follow_the_compiler_layout() {
        // public final class: 6.
        let f = KmClassFlags(6);
        assert_eq!(f.visibility(), Some(KmVisibility::Public));
        assert_eq!(f.modality(), KmModality::Final);
        assert_eq!(f.kind(), Some(KmClassKind::Class));
        assert!(!f.has_annotations() && !f.is_data());
        // public final data class: 6 | 1 << 10.
        assert!(KmClassFlags(6 | 1 << 10).is_data());
        // sealed interface with annotations: hasAnnotations, PUBLIC, SEALED, INTERFACE.
        let f = KmClassFlags(1 | 3 << 1 | 3 << 4 | 1 << 6);
        assert!(f.has_annotations());
        assert_eq!(f.modality(), KmModality::Sealed);
        assert_eq!(f.kind(), Some(KmClassKind::Interface));
        // Undefined visibility and kind values.
        assert_eq!(KmClassFlags(7 << 1).visibility(), None);
        assert_eq!(KmClassFlags(7 << 6).kind(), None);
        let all = KmClassFlags(0x1_FE00);
        assert!(
            all.is_inner()
                && all.is_data()
                && all.is_external()
                && all.is_expect()
                && all.is_value()
                && all.is_fun_interface()
                && all.has_enum_entries()
                && all.is_rich_error()
        );
    }

    #[test]
    fn member_flags_follow_the_compiler_layout() {
        // A public final suspend operator function: 6 | 1 << 8 | 1 << 13.
        let function = KmFunctionFlags(6 | 1 << 8 | 1 << 13);
        assert!(function.is_operator() && function.is_suspend() && !function.is_inline());
        assert_eq!(function.kind(), KmMemberKind::Declaration);
        assert_eq!(KmFunctionFlags(3 << 6).kind(), KmMemberKind::Synthesized);
        assert_eq!(
            KmFunctionFlags(1 << 16).return_value_status(),
            Some(KmReturnValueStatus::MustUse)
        );
        assert_eq!(KmFunctionFlags(3 << 16).return_value_status(), None);
        assert!(KmFunctionFlags(1 << 18).is_static());
        // A public final var with getter and setter: 1798.
        let var = KmPropertyFlags(1798);
        assert!(var.is_var() && var.has_getter() && var.has_setter() && !var.is_const());
        // A val with a constant initializer, `greeting` of kotlin-basics: 518 | 1 << 13.
        let constant = KmPropertyFlags(8710);
        assert!(!constant.is_const() && constant.has_constant());
        assert!(KmPropertyFlags(0x206 | 1 << 11).is_const());
        assert!(KmPropertyFlags(1 << 15).is_delegated());
        assert!(KmPropertyFlags(1 << 19).is_static());
        // Accessor 70: public final, not default.
        let accessor = KmPropertyAccessorFlags(70);
        assert!(accessor.is_not_default() && !accessor.is_external());
        assert_eq!(accessor.visibility(), Some(KmVisibility::Public));
        // Constructor: secondary, public.
        let constructor = KmConstructorFlags(6 | 1 << 4);
        assert!(constructor.is_secondary() && !constructor.has_non_stable_parameter_names());
        let parameter = KmValueParameterFlags(0b1110);
        assert!(
            parameter.declares_default_value()
                && parameter.is_crossinline()
                && parameter.is_noinline()
        );
        assert_eq!(
            KmTypeAliasFlags(4 << 1).visibility(),
            Some(KmVisibility::PrivateToThis)
        );
    }

    #[test]
    fn type_flags_put_nullability_below_the_metadata_flags() {
        let t = KmTypeFlags(0b101);
        assert!(t.is_nullable() && !t.is_suspend() && t.is_definitely_non_null());
        assert!(KmTypeFlags(0b010).is_suspend());
        assert!(KmTypeParameterFlags(1).is_reified());
        let e = KmEffectExpressionFlags(2);
        assert!(!e.is_negated() && e.is_null_check_predicate());
        let j = KmJvmClassFlags(3);
        assert!(j.has_method_bodies_in_interface() && j.is_compiled_in_compatibility_mode());
        assert!(KmJvmPropertyFlags(1).is_moved_from_interface_companion());
    }

    #[test]
    fn signatures_and_versions_display_as_kotlin_writes_them() {
        let m = JvmMethodSignature {
            name: "getX".into(),
            descriptor: "()I".into(),
        };
        assert_eq!(m.to_string(), "getX()I");
        let f = JvmFieldSignature {
            name: "x".into(),
            descriptor: "I".into(),
        };
        assert_eq!(f.to_string(), "x:I");
        assert_eq!(KmVersion::INFINITY.to_string(), "256.256.256");
    }

    #[test]
    fn type_parameters_are_found_by_id() {
        let tp = |id: i32, name: &str| KmTypeParameter {
            flags: KmTypeParameterFlags(0),
            name: name.into(),
            id,
            variance: KmVariance::Invariant,
            upper_bounds: vec![],
            annotations: vec![],
        };
        let alias = KmTypeAlias {
            flags: KmTypeAliasFlags(6),
            name: "A".into(),
            type_parameters: vec![tp(0, "T"), tp(1, "U"), tp(1, "V")],
            underlying_type: KmType {
                flags: KmTypeFlags(0),
                classifier: KmClassifier::TypeParameter(0),
                arguments: vec![],
                abbreviated_type: None,
                outer_type: None,
                flexible_type_upper_bound: None,
                is_raw: false,
                annotations: vec![],
            },
            expanded_type: KmType {
                flags: KmTypeFlags(0),
                classifier: KmClassifier::Class("kotlin/Any".into()),
                arguments: vec![],
                abbreviated_type: None,
                outer_type: None,
                flexible_type_upper_bound: None,
                is_raw: false,
                annotations: vec![],
            },
            annotations: vec![],
            version_requirements: vec![],
            compiler_plugin_data: vec![],
        };
        assert_eq!(alias.type_parameter(1).map(|p| p.name.as_str()), Some("U"));
        assert_eq!(alias.type_parameter(2), None);
    }

    #[test]
    fn annotation_arguments_are_found_by_name() {
        let a = KmAnnotation {
            class_name: "kotlin/ParameterName".into(),
            arguments: vec![("name".into(), KmAnnotationArgument::String("x".into()))],
        };
        assert_eq!(
            a.argument("name"),
            Some(&KmAnnotationArgument::String("x".into()))
        );
        assert_eq!(a.argument("other"), None);
    }
}
