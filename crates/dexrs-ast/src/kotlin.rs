//! The Kotlin additions to the AST (`docs/KOTLIN.md` §8).
//!
//! Kotlin units share the Java vocabulary ([`Expr`], [`Stmt`], [`Body`], [`UnitAst`]) and
//! add, in this module, what Kotlin source has and Java has not: the Kotlin types of
//! declarations and locals ([`KType`], [`KNull`]), the Kotlin expression and statement forms
//! (their [`ExprKind`](crate::ExprKind) and [`Stmt`] variants hold the records defined here),
//! the declarations printed from metadata ([`KotlinUnit`], [`KotlinClassDecl`],
//! [`KotlinFunDecl`], [`PropertyAst`]), and the records the verifier needs to re-lower what
//! a pass removed ([`JavaFold`], [`ComposeElision`], [`KotlinHide`], [`LambdaOrigin`],
//! [`DefaultCall`], [`WhenOrigin`]).
//!
//! Every node here is a raw node for Java: [`verify`](crate::verify()) rejects it as
//! `no Java form: kotlin: <node>` and [`print_java`](crate::print_java) prints a marker javac
//! rejects. [`verify_kotlin`](crate::verify_kotlin) checks them and
//! [`print_kotlin`](crate::print_kotlin) prints them.

use std::fmt;

use dexrs_ir::{BlockId, CallSiteId, EdgeKind, InstId, InvokeKind};
use dexrs_model::{ClassId, FieldId, MethodId, TypeId};

use crate::expr::{Expr, LocalId};
use crate::literal::JString;
use crate::stmt::{Body, LabelId, LocalDecl, Stmt};
use crate::ty::JType;
use crate::unit::JAnnotation;

#[cfg(doc)]
use crate::unit::{ClassAst, MethodAst, UnitAst};

/// A Kotlin file group (`docs/KOTLIN.md` §1.3): the value of `KotlinPlan::file_group`, the
/// least unit id of the group. `dexrs-ast` defines it because the plan's crates sit above
/// this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub u32);

/// A Kotlin property, named by its declaring class and its index in that class's
/// [`KotlinClassDecl::properties`] (a facade's top-level properties are those of the facade
/// class's declaration).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PropertyId {
    /// The declaring class (a facade class for a top-level property).
    pub class: ClassId,
    /// The index into the class's [`KotlinClassDecl::properties`].
    pub index: u32,
}

/// The nullability of a local or an expression (`docs/KOTLIN.md` §2.3, §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KNull {
    /// Never `null`.
    NotNull,
    /// May be `null`.
    Nullable,
    /// A platform value: nothing is known (Java's `Unknown`).
    Platform,
}

/// A Kotlin type as printed: the JVM source type with Kotlin's nullability, mutability and
/// function-type facts (`docs/KOTLIN.md` §5.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KType {
    /// The source type it prints from. A primitive prints as Kotlin's primitive
    /// (`Int`), `void` as `Unit`, a class through the mapped-types table (`Any`, `String`,
    /// `List`, ...).
    pub ty: JType,
    /// Whether it prints with `?`. A primitive that is nullable prints as its box (`Int?`).
    pub nullable: bool,
    /// Whether it is a platform type (Kotlin has no syntax for it; it prints as `T?` where
    /// the printer must write it, and declarations from metadata never have one).
    pub flexible: bool,
    /// For a mapped collection type (`java.util.List`, `Map`, `Set`, `Collection`,
    /// `Iterable`, `Iterator`, `ListIterator`, `Map.Entry`), whether it prints as Kotlin's
    /// mutable interface (`MutableList`) rather than the read-only one (`List`).
    pub mutable: bool,
    /// The type arguments with their own Kotlin facts. Non-empty, it replaces the type
    /// arguments of [`ty`](Self::ty) (the same count); empty, the type arguments of `ty`
    /// print as non-null types.
    pub args: Vec<KTypeArg>,
    /// A function type (`(A) -> B`, `suspend R.() -> Unit`, `@Composable () -> Unit`),
    /// printed instead of `ty` (which is then `kotlin.jvm.functions.FunctionN` or a suspend
    /// function's JVM form).
    pub fun_type: Option<Box<KFunType>>,
}

impl KType {
    /// The non-null Kotlin type of `ty`, read-only, with no type-argument facts.
    #[must_use]
    pub const fn not_null(ty: JType) -> Self {
        Self {
            ty,
            nullable: false,
            flexible: false,
            mutable: false,
            args: Vec::new(),
            fun_type: None,
        }
    }

    /// The nullable Kotlin type of `ty` (`T?`).
    #[must_use]
    pub fn nullable(ty: JType) -> Self {
        Self {
            nullable: true,
            ..Self::not_null(ty)
        }
    }

    /// The platform type of `ty`: nullable and flexible, printed `T?` where a type is
    /// written. Mutable, since a Java collection can call every method.
    #[must_use]
    pub fn platform(ty: JType) -> Self {
        Self {
            nullable: true,
            flexible: true,
            mutable: true,
            ..Self::not_null(ty)
        }
    }

    /// The same type with [`mutable`](Self::mutable) set.
    #[must_use]
    pub const fn with_mutable(mut self, mutable: bool) -> Self {
        self.mutable = mutable;
        self
    }

    /// The same type with [`nullable`](Self::nullable) set to `nullable`.
    #[must_use]
    pub const fn with_nullable(mut self, nullable: bool) -> Self {
        self.nullable = nullable;
        self
    }

    /// The nullability the type states: [`KNull::Platform`] when flexible, else
    /// [`KNull::Nullable`] or [`KNull::NotNull`].
    #[must_use]
    pub const fn null(&self) -> KNull {
        if self.flexible {
            KNull::Platform
        } else if self.nullable {
            KNull::Nullable
        } else {
            KNull::NotNull
        }
    }

    /// Whether the Kotlin type nests at most `limit` levels as the Kotlin printer counts
    /// them: one level for the type, one for each type argument, function-type component,
    /// and non-primitive array dimension. The walk stops at `limit`, so a hostile type
    /// cannot exhaust the stack.
    #[must_use]
    pub fn fits_depth(&self, limit: usize) -> bool {
        let Some(rest) = limit.checked_sub(1) else {
            return false;
        };
        if let Some(f) = &self.fun_type {
            return f.receiver.as_ref().is_none_or(|r| r.fits_depth(rest))
                && f.params.iter().all(|p| p.fits_depth(rest))
                && ((f.ret.ty.is_void() && f.ret.fun_type.is_none()) || f.ret.fits_depth(rest));
        }
        match &self.ty {
            JType::Class { outer, .. } if !self.args.is_empty() => {
                outer.as_deref().is_none_or(|o| o.fits_kotlin_depth(rest))
                    && self.args.iter().all(|a| a.fits_depth(rest))
            }
            JType::Array(elem) if !self.args.is_empty() && !matches!(**elem, JType::Prim(_)) => {
                self.args.first().is_none_or(|a| a.fits_depth(rest))
            }
            JType::Prim(_) => true,
            t => t.fits_kotlin_depth(limit),
        }
    }
}

/// One type argument of a [`KType`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KTypeArg {
    /// `*`.
    Star,
    /// `in T`.
    In(KType),
    /// `out T`.
    Out(KType),
    /// `T`.
    Type(KType),
}

impl KTypeArg {
    fn fits_depth(&self, limit: usize) -> bool {
        match self {
            Self::Star => true,
            Self::In(t) | Self::Out(t) | Self::Type(t) => t.fits_depth(limit),
        }
    }
}

/// A Kotlin function type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KFunType {
    /// The receiver of an extension function type (`R.() -> Unit`).
    pub receiver: Option<KType>,
    /// The parameter types.
    pub params: Vec<KType>,
    /// The return type (`Unit` as `void`).
    pub ret: KType,
    /// Whether it is a `suspend` function type.
    pub suspend: bool,
    /// Whether it is a `@Composable` function type (`docs/KOTLIN.md` §4.4).
    pub composable: bool,
}

/// The Kotlin facts of a local ([`LocalDecl::kotlin`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KLocal {
    /// Its Kotlin type, printed where the declaration needs one.
    pub ty: KType,
    /// The nullability of its values (`docs/KOTLIN.md` §2.3).
    pub null: KNull,
    /// Whether the declaration prints its type even with an initialiser: the position
    /// kotlinc checks after §4.8 deleted an expression check, or an initialiser whose
    /// Kotlin type is not the variable's (`docs/KOTLIN.md` §5.3).
    pub explicit_type: bool,
}

/// A block whose last item may be a value: the body of a `when` arm, an `if` or `try`
/// expression's branch, a lambda, `run { }` and `remember { }`. As a statement (the value
/// unused) [`value`](Self::value) is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct KBlock {
    /// The statements, sharing the local table of the enclosing code.
    pub stmts: Vec<Stmt>,
    /// The block's value, printed last.
    pub value: Option<Box<Expr>>,
}

impl KBlock {
    /// A block that is only a value.
    #[must_use]
    pub fn value(e: Expr) -> Self {
        Self {
            stmts: Vec::new(),
            value: Some(Box::new(e)),
        }
    }

    /// A block of statements without a value.
    #[must_use]
    pub const fn stmts(stmts: Vec<Stmt>) -> Self {
        Self { stmts, value: None }
    }
}

/// What follows `?:` (`docs/KOTLIN.md` §4.13).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ElvisDefault {
    /// A value.
    Expr(Expr),
    /// `return` or `return e` from the enclosing function (or lambda).
    Return(Option<Expr>),
    /// `throw e`.
    Throw(Expr),
    /// `break`, to the innermost loop or to a label.
    Break(Option<LabelId>),
    /// `continue`, to the innermost loop or to a labeled loop.
    Continue(Option<LabelId>),
}

/// One part of a string template.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TemplatePart {
    /// Literal text, printed with Kotlin's escapes (`$` as `\$`).
    Text(JString),
    /// An embedded expression, `$x` or `${e}`.
    Expr(Expr),
}

/// A `when` expression or statement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WhenExpr {
    /// The subject, `when (e)` or `when (val x = e)`; `None` for a condition chain.
    pub subject: Option<WhenSubject>,
    /// The arms, in order.
    pub arms: Vec<WhenArm>,
    /// The `else` arm.
    pub else_: Option<KBlock>,
    /// What the `when` was recovered from, for the verifier.
    pub origin: WhenOrigin,
    /// The exception class of a dropped default branch (`NoWhenBranchMatchedException` or
    /// the R8 form of it), when the `when` is exhaustive without `else` (§4.6).
    pub exhaustive: Option<TypeId>,
}

/// The subject of a `when`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WhenSubject {
    /// The value tested.
    pub e: Expr,
    /// The local the subject is bound to, `when (val x = e)`; declared by the `when`.
    pub binding: Option<LocalId>,
}

/// One arm of a `when`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WhenArm {
    /// The conditions, any of which selects the arm.
    pub conds: Vec<WhenCond>,
    /// The arm's body.
    pub body: KBlock,
}

/// One condition of a `when` arm.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WhenCond {
    /// A value compared with the subject (or, without subject, a boolean condition).
    Value(Expr),
    /// `null`.
    Null,
    /// `in range` or `!in range`.
    In {
        /// The range or collection.
        range: Expr,
        /// Whether it is `!in`.
        negated: bool,
    },
    /// `is T` or `!is T`.
    Is {
        /// The type tested.
        ty: KType,
        /// Whether it is `!is`.
        negated: bool,
    },
}

/// What a `when` was recovered from (`docs/KOTLIN.md` §4.6), for the verifier's lowering.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WhenOrigin {
    /// A switch over `$WhenMappings.$EnumSwitchMapping$N[e.ordinal()]`.
    EnumMap {
        /// The mapping class (`X$WhenMappings`).
        map_class: ClassId,
        /// The mapping array field.
        map_field: FieldId,
    },
    /// A switch over `e.ordinal()` without a mapping class (R8).
    EnumOrdinal,
    /// The `hashCode` switch and `equals` chain of a `String` subject.
    StringHash,
    /// An integer switch.
    IntSwitch,
    /// An `if`/`else` chain.
    Chain,
}

/// A `catch` clause of a `try` expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KCatch {
    /// The exception type.
    pub ty: JType,
    /// The parameter (declared by the clause).
    pub param: LocalId,
    /// The handler.
    pub body: KBlock,
}

/// The kind of a range expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RangeKind {
    /// `a..b`.
    Closed,
    /// `a until b` (printed `a..<b`).
    Until,
    /// `a downTo b`.
    DownTo,
}

/// A call in its Kotlin form (`docs/KOTLIN.md` §4.2, §4.4, §4.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KCall {
    /// The receiver; `None` for a static or top-level call, and inside a
    /// [`SafeCall`](crate::ExprKind::SafeCall), whose receiver fills this slot.
    pub recv: Option<Expr>,
    /// The called method (its JVM declaration).
    pub target: MethodId,
    /// How it is invoked.
    pub kind: InvokeKind,
    /// The arguments printed, each naming the Kotlin parameter it binds, in increasing
    /// parameter order; parameters omitted take their defaults.
    pub args: Vec<KArg>,
    /// Whether the continuation argument is omitted (a `suspend` call, §4.2).
    pub suspend: bool,
    /// Whether the `Composer` and mask arguments, and the arguments whose `$default` bit is
    /// set, are omitted (a composable call, §4.4).
    pub composable: bool,
    /// The `$default` stub the JVM call went through and its masks (§4.5).
    pub default: Option<DefaultCall>,
}

/// One argument of a [`KCall`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KArg {
    /// The Kotlin parameter it binds (index into the callee's Kotlin parameter list).
    pub param: u32,
    /// The parameter's name, when the argument prints named (`x = e`).
    pub name: Option<Box<str>>,
    /// The value.
    pub value: Expr,
}

/// A call through a `$default` stub (`docs/KOTLIN.md` §4.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DefaultCall {
    /// The `$default` method the JVM call invoked.
    pub stub: MethodId,
    /// The mask arguments, in order.
    pub masks: Vec<i32>,
}

/// A constructor call in its Kotlin form ([`ExprKind::KNew`](crate::ExprKind::KNew),
/// `docs/KOTLIN.md` §4.5): `[outer.]T(a, name = b)`, the parameters it omits taking their
/// defaults.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KNew {
    /// The enclosing instance of an inner class, written `outer.Inner(..)`.
    pub outer: Option<Expr>,
    /// The class created.
    pub ty: JType,
    /// The constructor that takes every parameter (not the `$default` one).
    pub ctor: MethodId,
    /// The arguments printed, as in [`KCall::args`], in increasing parameter order.
    pub args: Vec<KArg>,
    /// The synthetic `<init>(.., int, DefaultConstructorMarker)` the JVM call went
    /// through and its masks.
    pub default: Option<DefaultCall>,
}

/// A Kotlin lambda literal (`docs/KOTLIN.md` §4.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KLambda {
    /// The parameters, entries of the enclosing code's local table.
    pub params: Vec<LambdaParam>,
    /// The body; a `return` in it returns from the lambda (printed `return@label`).
    pub body: KBlock,
    /// Whether it is a `suspend` lambda: its body is a suspend context.
    pub suspend: bool,
    /// Whether it is a `@Composable` lambda: its body is a composable context, and it
    /// prints `@Composable { .. }`.
    pub composable: bool,
    /// The receiver of a lambda with receiver; `this` in its body means the receiver.
    pub receiver: Option<KType>,
    /// The functional interface of a SAM-constructor form, `Callable { .. }` (§5.6).
    pub sam_ctor: Option<TypeId>,
    /// What it was folded from.
    pub origin: LambdaOrigin,
}

/// One parameter of a [`KLambda`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LambdaParam {
    /// Its entry in the local table (declared by the lambda).
    pub local: LocalId,
    /// Whether it prints with its type, `{ x: Int -> .. }`.
    pub typed: bool,
    /// Whether it is the implicit parameter `it` (the lambda's only parameter, printed
    /// without a parameter list).
    pub it: bool,
}

/// What a callable reference refers to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RefTarget {
    /// A function, `X::f` or `x::f`.
    Method(MethodId),
    /// A constructor, `::X`.
    Ctor(MethodId),
    /// A property, `X::p` or `x::p`.
    Property(PropRef),
}

/// A property read or written in its Kotlin form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropRef {
    /// A Kotlin property.
    Kotlin(PropertyId),
    /// Java property syntax over a getter (and setter): `o.url` for `o.getURL()`
    /// (`docs/KOTLIN.md` §5.6).
    JavaGetter {
        /// The getter.
        get: MethodId,
        /// The setter, for a write.
        set: Option<MethodId>,
    },
}

/// What a lambda or reference was folded from (`docs/KOTLIN.md` §4.3), for the verifier.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LambdaOrigin {
    /// A d8 or R8 lambda class, with its forwarder.
    D8Class {
        /// The lambda class.
        class: ClassId,
        /// The forwarder (the class's interface method), when there is one.
        forwarder: Option<MethodId>,
    },
    /// An R8 horizontally merged lambda group (`switch (this.classId)`), recording which
    /// constructor parameter holds the group discriminator and its constant value at this site.
    R8Group {
        /// The merged lambda group class.
        class: ClassId,
        /// The forwarder (the class's interface method).
        forwarder: MethodId,
        /// Zero-based constructor parameter index of the `classId` discriminator.
        id_param: u16,
        /// Constant discriminator value passed at this creation site.
        id_value: i32,
    },
    /// A kotlinc `Lambda` subclass or function-reference class.
    KotlinClass(ClassId),
    /// A kotlinc `SuspendLambda` subclass.
    SuspendClass(ClassId),
    /// An implementation method (`lambda$m$0`, `m$lambda$0`).
    Impl(MethodId),
    /// An `invokedynamic` call site.
    InvokeCustom(CallSiteId),
}

/// How a Kotlin unit's interfaces compile their default methods (`-jvm-default`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JvmDefaultMode {
    /// `enable`: default methods and `DefaultImpls`.
    Enable,
    /// `disable`: `DefaultImpls` only.
    Disable,
    /// `no-compatibility`: default methods only.
    NoCompatibility,
}

/// How a Kotlin unit's string templates compile (§4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConcatMode {
    /// `invokedynamic` `makeConcatWithConstants`.
    Indy,
    /// `StringBuilder` chains (`-Xstring-concat=inline`, JVM 1.8).
    Inline,
}

/// The Kotlin facts of a unit ([`UnitAst::kotlin`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KotlinUnit {
    /// The file group it prints into.
    pub group: GroupId,
    /// The facade the unit is, if it is one (its classes print as top-level declarations).
    pub facade: Option<FacadeDecl>,
    /// The module name (`internal` names end `$module`; §5.1).
    pub module: Box<str>,
    /// The JVM-default mode of its interfaces.
    pub jvm_default: JvmDefaultMode,
    /// Its string-concatenation mode.
    pub concat: ConcatMode,
}

/// A file facade or a multi-file part (`docs/KOTLIN.md` §1.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FacadeDecl {
    /// The facade (or part) class.
    pub class: ClassId,
    /// Which kind.
    pub kind: FacadeKind,
    /// The name `@file:JvmName` gives, when the file needs one.
    pub jvm_name: Option<Box<str>>,
}

/// The kind of a facade.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FacadeKind {
    /// A file facade (k = 2).
    File,
    /// A part of a multi-file class (k = 5).
    MultifilePart {
        /// The facade's binary simple name (`@file:JvmName`).
        facade: Box<str>,
    },
}

/// What kind of class a Kotlin declaration is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KClassKind {
    /// `class`.
    Class,
    /// `interface`.
    Interface,
    /// `fun interface`.
    FunInterface,
    /// `enum class`.
    Enum,
    /// `annotation class`.
    Annotation,
    /// `object`.
    Object,
    /// `companion object`, with its name when it is not `Companion`.
    Companion(Option<Box<str>>),
    /// `data object`.
    DataObject,
}

/// A Kotlin visibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KVisibility {
    /// `public` (not printed).
    Public,
    /// `internal`.
    Internal,
    /// `protected`.
    Protected,
    /// `private`.
    Private,
}

/// A Kotlin modality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Modality {
    /// `final` (not printed where it is the default).
    Final,
    /// `open`.
    Open,
    /// `abstract`.
    Abstract,
    /// `sealed`.
    Sealed,
}

/// The modifier flags of a Kotlin declaration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KFlags(pub u32);

impl KFlags {
    /// No flags.
    pub const NONE: Self = Self(0);
    /// `data`.
    pub const DATA: Self = Self(1);
    /// `value` (with `@JvmInline`).
    pub const VALUE: Self = Self(1 << 1);
    /// `inner`.
    pub const INNER: Self = Self(1 << 2);
    /// `fun` (of a `fun interface`).
    pub const FUN: Self = Self(1 << 3);
    /// `inline`.
    pub const INLINE: Self = Self(1 << 4);
    /// `suspend`.
    pub const SUSPEND: Self = Self(1 << 5);
    /// `operator`.
    pub const OPERATOR: Self = Self(1 << 6);
    /// `infix`.
    pub const INFIX: Self = Self(1 << 7);
    /// `tailrec`.
    pub const TAILREC: Self = Self(1 << 8);
    /// `external`.
    pub const EXTERNAL: Self = Self(1 << 9);
    /// `override`.
    pub const OVERRIDE: Self = Self(1 << 10);
    /// `lateinit`.
    pub const LATEINIT: Self = Self(1 << 11);
    /// `const`.
    pub const CONST: Self = Self(1 << 12);
    /// `crossinline` (of a parameter).
    pub const CROSSINLINE: Self = Self(1 << 13);
    /// `noinline` (of a parameter).
    pub const NOINLINE: Self = Self(1 << 14);
    /// `@Composable`.
    pub const COMPOSABLE: Self = Self(1 << 15);

    /// Whether every flag of `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The flags with those of `other` added.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The flags without those of `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

/// A JVM annotation Kotlin writes for a JVM fact (`docs/KOTLIN.md` §5.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JvmAnnotation {
    /// `@JvmStatic`.
    Static,
    /// `@JvmField`.
    Field,
    /// `@JvmOverloads`.
    Overloads,
    /// `@JvmInline`.
    Inline,
    /// `@JvmName("name")`.
    Name(Box<str>),
    /// `@Synchronized` (`ACC_SYNCHRONIZED`).
    Synchronized,
    /// `@Volatile`.
    Volatile,
    /// `@Transient`.
    Transient,
    /// `@Strictfp`.
    Strictfp,
    /// `@Throws(X::class, ..)`.
    Throws(Vec<TypeId>),
}

/// The modifiers of a Kotlin declaration.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KModifiers {
    /// The visibility.
    pub visibility: KVisibility,
    /// The modality.
    pub modality: Modality,
    /// The modifier flags.
    pub flags: KFlags,
    /// The JVM annotations, printed before the modifiers in this order.
    pub jvm: Vec<JvmAnnotation>,
}

impl KModifiers {
    /// Public, final, no flags.
    pub const PUBLIC_FINAL: Self = Self {
        visibility: KVisibility::Public,
        modality: Modality::Final,
        flags: KFlags::NONE,
        jvm: Vec::new(),
    };
}

impl Default for KModifiers {
    fn default() -> Self {
        Self::PUBLIC_FINAL
    }
}

/// The variance of a type parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KVariance {
    /// None.
    Invariant,
    /// `in`.
    In,
    /// `out`.
    Out,
}

/// A Kotlin type parameter.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KTypeParam {
    /// Its name.
    pub name: Box<str>,
    /// Its variance.
    pub variance: KVariance,
    /// Whether it is `reified`.
    pub reified: bool,
    /// Its upper bounds; empty for `Any?`. More than one print in a `where` clause.
    pub bounds: Vec<KType>,
}

/// One initialiser of a class in source order ([`KotlinClassDecl::init_order`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KInit {
    /// The initialiser (or delegate) of property `n` of [`KotlinClassDecl::properties`].
    Property(u32),
    /// An `init { .. }` block, over [`KotlinClassDecl::locals`].
    Block(Vec<Stmt>),
}

/// A primary constructor.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PrimaryCtor {
    /// The constructor's JVM declaration (hidden from the members: it prints here).
    pub ctor: MethodId,
    /// Its visibility (`private constructor(..)`).
    pub visibility: KVisibility,
    /// Its parameters, over [`KotlinClassDecl::locals`].
    pub params: Vec<KParam>,
    /// Per parameter, the property it declares (`val`/`var` in the header).
    pub property: Vec<Option<u32>>,
    /// The `super(..)` or `this(..)` arguments, printed after the superclass in the
    /// supertype list (`: Base(a, b)`), over [`KotlinClassDecl::locals`]. For an `object`
    /// (also a `data object` or a companion) the primary constructor prints no header and
    /// no parameters, only these arguments: `object X : Base(a, b)`.
    pub delegation: Option<Vec<Expr>>,
    /// The constructor's JVM annotations (`@JvmOverloads`), printed before `constructor`,
    /// which they make the header write.
    pub jvm: Vec<JvmAnnotation>,
}

/// A Kotlin property.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PropertyAst {
    /// Its name.
    pub name: Box<str>,
    /// Its type.
    pub ty: KType,
    /// `var` (else `val`).
    pub mutable: bool,
    /// The backing field.
    pub field: Option<FieldId>,
    /// The getter's JVM declaration.
    pub getter: Option<MethodId>,
    /// The setter's JVM declaration.
    pub setter: Option<MethodId>,
    /// The setter's visibility when it differs from the property's (`private set`).
    pub setter_access: Option<KVisibility>,
    /// `lateinit`.
    pub lateinit: bool,
    /// `const`.
    pub constant: bool,
    /// `@JvmField`.
    pub jvm_field: bool,
    /// Its initialiser, over [`KotlinClassDecl::locals`].
    pub init: Option<Expr>,
    /// Its delegate, `by e`, over [`KotlinClassDecl::locals`].
    pub delegate: Option<Expr>,
    /// A custom getter's body (`get() { .. }`), with its own local table.
    pub get_body: Option<Body>,
    /// A custom setter's body (`set(value) { .. }`), with its own local table whose first
    /// parameter is the value.
    pub set_body: Option<Body>,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// Its modifiers (visibility, modality, `override`, JVM annotations).
    pub modifiers: KModifiers,
}

/// A Kotlin class declaration, printed from metadata ([`ClassAst::kotlin`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KotlinClassDecl {
    /// What it declares.
    pub kind: KClassKind,
    /// Its modifiers.
    pub modifiers: KModifiers,
    /// Its type parameters.
    pub type_params: Vec<KTypeParam>,
    /// Its supertypes in order; the one whose class is [`ClassAst::superclass`]'s prints
    /// with the primary constructor's delegation arguments.
    pub supertypes: Vec<KType>,
    /// The primary constructor.
    pub primary: Option<PrimaryCtor>,
    /// The properties (a facade's top-level properties).
    pub properties: Vec<PropertyAst>,
    /// The initialisers and `init` blocks in source order.
    pub init_order: Vec<KInit>,
    /// The companion object, printed inside as `companion object`.
    pub companion: Option<ClassId>,
    /// The local table of the code at class level: the primary constructor's parameters,
    /// the property initialisers and delegates, the `init` blocks and the delegation
    /// arguments.
    pub locals: Vec<LocalDecl>,
}

impl KotlinClassDecl {
    /// A declaration of kind `kind` with nothing else.
    #[must_use]
    pub const fn new(kind: KClassKind) -> Self {
        Self {
            kind,
            modifiers: KModifiers::PUBLIC_FINAL,
            type_params: Vec::new(),
            supertypes: Vec::new(),
            primary: None,
            properties: Vec::new(),
            init_order: Vec::new(),
            companion: None,
            locals: Vec::new(),
        }
    }
}

/// A Kotlin function declaration ([`MethodAst::kotlin`]): what the function prints from
/// instead of the JVM declaration. The body stays [`MethodAst::body`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KotlinFunDecl {
    /// Its Kotlin name (`@JvmName` prints when the JVM name differs, §5.1).
    pub name: Box<str>,
    /// Its modifiers.
    pub modifiers: KModifiers,
    /// Its type parameters.
    pub type_params: Vec<KTypeParam>,
    /// The receiver type of an extension function.
    pub receiver: Option<KType>,
    /// The JVM parameter that is the extension receiver: it prints as `this`.
    pub receiver_local: Option<LocalId>,
    /// The Kotlin parameters (without a suspend function's continuation, a composable's
    /// `Composer` and masks, or the extension receiver).
    pub params: Vec<KParam>,
    /// The return type (`Unit` as `void`, not printed).
    pub ret: KType,
}

/// A Kotlin value parameter.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KParam {
    /// Its entry in the local table.
    pub local: LocalId,
    /// Its name.
    pub name: Box<str>,
    /// Its type (the element type for `vararg`).
    pub ty: KType,
    /// Its default value (`= e`, §4.5).
    pub default: Option<Expr>,
    /// Whether it is `vararg`.
    pub vararg: bool,
}

/// One entry of a `kotlin_log` ([`ClassAst::kotlin_log`], [`MethodAst::kotlin_log`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KLog {
    /// The pass rewrote here.
    Rewrite,
    /// The pass refused, with its reason.
    Refused(Box<str>),
}

/// What a `COMMON` pass removed, for the Java lowering of `docs/VERIFY.md` §2.1
/// ([`ClassAst::folds`]). The Java printer ignores it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JavaFold {
    /// Constructor parameters dropped (an outer instance, captures), with the field stores
    /// they fed.
    CtorParams {
        /// The constructor.
        ctor: MethodId,
        /// The JVM parameter indices dropped.
        dropped: Vec<u32>,
        /// The fields they were stored in.
        stores: Vec<FieldId>,
    },
    /// A field initialiser moved out of the constructors or `<clinit>`.
    FieldInit {
        /// The field.
        field: FieldId,
        /// The constructors or `<clinit>` the store was in.
        into: Vec<MethodId>,
    },
    /// An enum constant built from its `<clinit>` creation.
    EnumConstant {
        /// The constant's field.
        field: FieldId,
        /// The constructor called.
        ctor: MethodId,
    },
    /// A constructor whose calls sat in the branches of tests of its parameters: the one
    /// call it starts with stands for them, its arguments chosen by the same tests.
    BranchedCall {
        /// The constructor.
        ctor: MethodId,
        /// The object's own fields stored before the calls.
        stored: Vec<FieldId>,
    },
    /// The static field of an enum that keeps the array of its constants, for the code that
    /// reads it, and now holds `values()`.
    EnumArray {
        /// The field.
        field: FieldId,
    },
    /// An enum constructor whose name and ordinal are not its first two parameters, passed
    /// on: R8 reorders parameters and propagates the literals of a single constant.
    EnumCtor {
        /// The constructor.
        ctor: MethodId,
        /// The JVM parameter index of the name, dropped, if it has one.
        name: Option<u32>,
        /// The JVM parameter index of the ordinal, dropped, if it has one.
        ordinal: Option<u32>,
    },
}

/// The Compose elision of a method (`docs/KOTLIN.md` §4.4, `docs/VERIFY.md` §6.3): what was
/// deleted from `ir_of(m)` ([`MethodAst::compose`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ComposeElision {
    /// The deleted CFG edges, each by its source block and kind.
    pub deleted_edges: Vec<(BlockId, EdgeKind)>,
    /// The deleted blocks.
    pub deleted_blocks: Vec<BlockId>,
    /// The deleted instructions with their roles.
    pub deleted_insts: Vec<(InstId, ComposeRole)>,
    /// The restart tails, one per exit.
    pub restart: Vec<RestartTail>,
}

/// One restart tail of an elided composable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RestartTail {
    /// The restart lambda class.
    pub class: ClassId,
    /// Its implementation method, when there is one.
    pub implementation: Option<MethodId>,
}

/// The role of an instruction the Compose elision deleted (`docs/KOTLIN.md` §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComposeRole {
    /// `startRestartGroup`.
    StartRestartGroup,
    /// `endRestartGroup`.
    EndRestartGroup,
    /// `updateScope`.
    UpdateScope,
    /// The restart lambda's creation (`new`, `<init>`).
    RestartLambda,
    /// `getSkipping`.
    GetSkipping,
    /// `skipToGroupEnd`.
    SkipToGroupEnd,
    /// `changed`.
    Changed,
    /// `isTraceInProgress`.
    IsTraceInProgress,
    /// `traceEventStart`.
    TraceEventStart,
    /// `traceEventEnd`.
    TraceEventEnd,
    /// `startDefaults`.
    StartDefaults,
    /// `endDefaults`.
    EndDefaults,
    /// `getDefaultsInvalid`.
    GetDefaultsInvalid,
    /// `rememberedValue`.
    RememberedValue,
    /// `updateRememberedValue`.
    UpdateRememberedValue,
    /// A keyed test `changed(k)` of a `remember` shape (replaced).
    RememberKey,
    /// The `And` of an intrinsic test (`$dirty_w & (7 << s)`), replaced by parameter `slot`.
    RememberParam {
        /// The parameter slot.
        slot: u32,
    },
    /// `Composer.Empty`.
    Empty,
    /// `startReplaceGroup`.
    StartReplaceGroup,
    /// `endReplaceGroup`.
    EndReplaceGroup,
    /// `updateChangedFlags`.
    UpdateChangedFlags,
    /// `startMovableGroup` (replaced by the movable keys).
    StartMovableGroup,
    /// `endMovableGroup`.
    EndMovableGroup,
    /// `joinKey`.
    JoinKey,
    /// Integral arithmetic, compare or phi over `$changed`, `$default`, `$dirty`; the
    /// `Integer.valueOf` of a mask.
    Mask,
    /// A constant feeding only deleted instructions.
    Const,
}

/// The rule that regenerates or absorbs a member hidden by a Kotlin pass
/// (`HideKind::Kotlin`, `docs/KOTLIN.md` §8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum KotlinHide {
    /// A `$default` stub of `target`.
    DefaultStub {
        /// The function it serves.
        target: MethodId,
    },
    /// A `@JvmOverloads` overload of `target`.
    JvmOverload {
        /// The function it serves.
        target: MethodId,
    },
    /// A property accessor or backing field.
    Accessor(PropertyId),
    /// A data-class member (`componentN`, `copy`, `equals`, `hashCode`, `toString`).
    DataMember,
    /// An interface default (`DefaultImpls` or a bridge).
    InterfaceDefault,
    /// A `@JvmStatic` proxy.
    JvmStaticProxy,
    /// A companion accessor (`Companion` field, `access$`).
    CompanionAccessor,
    /// A delegated property's `$delegate` field.
    Delegate(PropertyId),
    /// A property's `$annotations` method.
    Annotations(PropertyId),
    /// An enum's `entries` support (`$ENTRIES`, `getEntries`).
    Entries,
    /// An inline function's `$$forInline` copy.
    ForInline,
    /// A continuation class of `function`.
    Continuation {
        /// The suspend function.
        function: MethodId,
    },
    /// A `$WhenMappings` class.
    WhenMapping,
    /// A lambda class folded at its site.
    LambdaClass,
    /// A marker accessor of `target`.
    MarkerAccessor {
        /// The member it marks.
        target: MethodId,
    },
    /// A Compose restart lambda.
    ComposeRestart,
    /// A Compose `$stable` field.
    ComposeStability,
    /// A `ComposableSingletons` holder.
    ComposeSingletons,
}

impl fmt::Display for KotlinHide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DefaultStub { .. } => "kotlin: default stub",
            Self::JvmOverload { .. } => "kotlin: jvm overload",
            Self::Accessor(_) => "kotlin: accessor",
            Self::DataMember => "kotlin: data member",
            Self::InterfaceDefault => "kotlin: interface default",
            Self::JvmStaticProxy => "kotlin: jvm static proxy",
            Self::CompanionAccessor => "kotlin: companion accessor",
            Self::Delegate(_) => "kotlin: delegate",
            Self::Annotations(_) => "kotlin: annotations",
            Self::Entries => "kotlin: entries",
            Self::ForInline => "kotlin: for inline",
            Self::Continuation { .. } => "kotlin: continuation",
            Self::WhenMapping => "kotlin: when mapping",
            Self::LambdaClass => "kotlin: lambda class",
            Self::MarkerAccessor { .. } => "kotlin: marker accessor",
            Self::ComposeRestart => "kotlin: compose restart",
            Self::ComposeStability => "kotlin: compose stability",
            Self::ComposeSingletons => "kotlin: compose singletons",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_combine() {
        let f = KFlags::DATA.with(KFlags::INNER);
        assert!(f.contains(KFlags::DATA));
        assert!(f.contains(KFlags::INNER));
        assert!(!f.contains(KFlags::VALUE));
        assert!(f.contains(KFlags::NONE));
    }

    #[test]
    fn ktype_nullability() {
        assert_eq!(KType::not_null(JType::INT).null(), KNull::NotNull);
        assert_eq!(KType::nullable(JType::INT).null(), KNull::Nullable);
        assert_eq!(KType::platform(JType::INT).null(), KNull::Platform);
        assert!(KType::platform(JType::INT).mutable);
    }
}
