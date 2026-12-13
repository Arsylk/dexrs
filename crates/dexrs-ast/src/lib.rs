//! Language-neutral typed JVM AST, its structural verifier, and Java/Kotlin printers with
//! source maps.
//!
//! The contract is `docs/STRUCTURE.md` §3 and `docs/DECOMPILE.md` §6 and §7.
//!
//! - The AST: source types [`JType`]; expressions [`Expr`] (`kind`, `ty`, `prov`) with
//!   operators [`JUnOp`] and [`JBinOp`], typed [`Literal`]s and the raw nodes Java cannot
//!   express; statements [`Stmt`]; method bodies [`Body`] with their local tables
//!   ([`LocalDecl`], indexed by [`LocalId`]); and the class level, [`UnitAst`] with
//!   [`ClassAst`], [`FieldAst`] and [`MethodAst`], each carrying
//!   `hidden: Option<`[`HiddenReason`]`>`.
//!   [`UnitAst::index`] ([`UnitAstIndex`]) and [`UnitSlots`] find classes and members by id
//!   in constant time, where the lookups of [`UnitAst`] scan.
//! - [`verify()`] is the structural check of a body, [`verify_method`] that of a method in
//!   its class (a compact constructor), [`verify_enum_constant`] that of an enum constant's
//!   arguments; [`BodyError`] says what failed and where.
//! - An enum's constants are those named by their `ACC_ENUM` field ([`JEnumConstant`]) and
//!   those no field names ([`JEnumConstantNamed`], a constant whose field R8 removed), each
//!   of the latter with its ordinal; [`ClassAst::enum_constants_in_order`] (and its `_mut`
//!   form) gives both kinds in ordinal order as [`JEnumConstantRef`] ([`JEnumConstantMut`]),
//!   for the printer and for passes that walk the constants' arguments.
//! - [`print_java`] prints a unit as one Java compilation unit with its [`SourceMap`],
//!   taking names from the [`AliasTable`], deciding imports through the [`NameEnv`], under
//!   [`PrintOptions`]. The name environment answers for a class from the names recorded
//!   for it and for the supertypes its walk reaches ([`NameEnv::add_supertypes`],
//!   [`MAX_SUPERTYPE_WALK`]).
//!
//! # Printing rules
//!
//! The printer follows `docs/DECOMPILE.md` §7. Decisions it makes where the contract is
//! silent:
//!
//! - **Members.** A static field or method of the class being printed is written by its
//!   simple name (`f`, `m()`), any other as `Cls.f`, `Cls.m()`; inside a field initialiser,
//!   an enum constant's arguments and `static { .. }`, static fields are read qualified
//!   (JLS §8.3.3), the target of a compound assignment, increment or decrement included,
//!   and only the target of a plain `=` that is a static field of the class keeps its
//!   simple name (JLS §16, blank finals). Instance fields are always `this.f` or `expr.f`.
//!   An instance call on `this` to a method of the class being printed is written `m()`,
//!   except a method named `yield`, which keeps `this.` or `Cls.` (JLS §15.12). Under
//!   [`PrintOptions::tidy`] a call on `this` of any other method is written `m()` too
//!   (`docs/DECOMPILE.md` §8.1, `this` qualifiers), unless it has explicit type arguments, is
//!   named `yield`, or a lexically enclosing class of the class being printed prints a method
//!   of that name or has one recorded in the name environment ([`NameEnv::add_method_name`]):
//!   `m()` alone would then search that class when the class being printed has no member `m`
//!   (JLS §15.12.1). The enclosing classes are not asked when the class being printed prints
//!   a method of that name or the name environment records one as its member
//!   ([`NameEnv::add_method_member`]): both forms then search it. A simple
//!   name never collides with a local in scope: locals avoid the field names written that
//!   way. An `invoke-super` prints `super.m()`, `Iface.super.m()` for a method of a direct
//!   superinterface, or `Outer.super.m()` ([`ExprKind::OuterSuper`]).
//! - **Locals.** Names come from the hint ([`NameHint`]: the program's name, or a name a
//!   provider proposed) when it is a Java identifier and not a restricted identifier, else
//!   from the type (`i`, `j`, `z`, `b`, `s`, `c`, `f`, `d` for primitives, `str`, `obj`,
//!   `cls`, `sb`, `arr`, or the class's simple name with a lower-case first letter), then get
//!   a numeric suffix (`str2`) until no local in an enclosing or enclosed scope has the name,
//!   the name is no reserved or restricted word, and it is neither the simple name of a type
//!   nor a root package the unit prints. Sibling scopes may reuse a name. With
//!   [`PrintOptions::number_duplicates`], a base that more than one local of the code takes
//!   is numbered from 1 for every one of them in declaration order (`str1`, `str2`), each
//!   taking the next number whose name is free, and a base one local takes stays plain. A
//!   captured local of a local or anonymous class prints with the enclosing method's name
//!   for it.
//! - **Extern calls.** An [`ExprKind::ExternCall`] (a framework method without a
//!   `MethodId`, `docs/DEOBF.md` §2.2) prints like a call of a class-set method: through
//!   its receiver, `super.` or `Iface.super.`, or qualified by its class when static, with
//!   its own name, which the alias table never renames. An [`ExprKind::ExternField`] (a
//!   framework static field without a `FieldId`) prints `Cls.name` in the same way.
//! - **Notes.** A method's [`notes`](MethodAst::notes) print as one block comment before
//!   its declaration, one line per note, each escaped as every comment is (backslashes
//!   doubled, `*/` written `* /`) with a newline inside a note written `\n`.
//! - **Imports.** A top-level type of another package prints by its simple name, with an
//!   import, when no class of the unit declares or inherits a member type of that name, no
//!   type of the unit's package has it, no type parameter of the unit has it, and it is the
//!   first by package of the referenced types with that name (a `java.lang` type wins and
//!   needs no import). A type of the unit's package or `java.lang` needs no import under
//!   the same conditions. Everything else prints fully qualified, except a type whose
//!   qualified name cannot mean it (see Obscuring), which is imported where its simple name
//!   is free or can be freed, under [`PrintOptions::qualify_all`] too, and the unit's own
//!   class, which prints by its simple name there when its package's first segment names a
//!   type in scope (JLS §7.5.1 forbids only importing it). A member type of a class
//!   lexically enclosing the code prints by its simple name when nothing between hides it
//!   (a member type of a class between, a type parameter, or a local class of the unit with
//!   that name); other member types print `Outer.Inner`. A class's own member types are not
//!   in scope in its header (type parameters, `extends`, `implements`, `permits`, record
//!   components), so they print `Self.Inner` there.
//! - **Obscuring.** In an expression context (`X.m()`, `X.f`, `X::m`, an enum constant in
//!   an annotation) a field in scope with the type's simple name wins over the type (JLS
//!   §6.4.2), and in `Outer.X` a field `X` of `Outer` does. A top-level type then prints
//!   fully qualified and a member type `Outer.X`; the qualifier of a static member whose
//!   class no such name reaches (`Outer` declares a field `X`, or a local class is obscured)
//!   prints as a cast, `((X) null).m()`, which names the class in a type context and is
//!   evaluated and discarded. A qualified name whose first segment names a type in scope
//!   where it prints, or in an expression a field, means a member of that type or field
//!   (JLS §6.4.2): the type is imported when it can be, and where no import could free its
//!   simple name, no name reaches it. A method reference or annotation value has no cast,
//!   nor has a static method of an interface (JLS §15.12.3: the unit's interfaces by their
//!   kind, others as [`NameEnv::is_interface`] says). Wherever no name reaches the class,
//!   the printer writes a marker javac rejects, `/* dex-rs: class X is obscured .. */
//!   dexrs$obscured`, never a name javac would read as something else, and lists the class
//!   in [`JavaOutput::obscured`]; the plan must rename.
//! - **Statements.** No statement follows one that cannot complete normally (JLS §14.22,
//!   with constant conditions evaluated as JLS §15.29 does for literals, operators and
//!   `final` locals with constant initialisers); such statements are not printed. An
//!   expression statement that Java does not accept as one prints as the declaration of a
//!   fresh variable named `unused` (with a suffix). A `for` initialiser that is not one
//!   declaration or a list of expression statements, or whose variables are used after
//!   the loop, prints before the `for`.
//! - **Enum constants.** The constants print in the order of
//!   [`ClassAst::enum_constants_in_order`]. One named by its field prints under the field's
//!   name and its declaration spans the field; one no field names prints under its
//!   [`name`](JEnumConstantNamed::name), records no declaration span (no id names it, so a
//!   diagnostic on it outside its arguments' expressions attributes to the enum), and is
//!   in scope as a field of the enum where a type of that name would be obscured.
//! - **Records.** The parameters of a record's canonical constructor
//!   ([`ClassAst::is_canonical_constructor`]) print with the components' names, whatever
//!   their hints, and the components' types and variable arity, whatever their locals' type
//!   arguments, as Java requires (JLS §8.10.4.1). A canonical constructor marked
//!   [`compact`](MethodAst::compact) that [`ClassAst::can_be_compact`] accepts prints as a
//!   compact constructor, `public Range { .. }`, without a parameter list (and so without
//!   parameter annotations: Java gives the parameters the components' annotations, and a
//!   parameter annotation its component lacks keeps the explicit form); a mark anywhere
//!   else is ignored by the printer and rejected by [`verify_method`].
//! - **Hex literals.** Under [`PrintOptions::tidy`] every `byte` value prints in hex,
//!   `(byte) 0xF4` (`Byte.MIN_VALUE` as `(byte) 0x80`), without the cast as a non-negative
//!   element of a `byte[]` initialiser (`0x7F`), and an `int` operand of a cast to `byte` in
//!   byte range as that byte (`(byte) 0x01`); an `int` or `long` literal operand of `&`, `|`,
//!   `^` and `~`, the left operand of a shift and the right operand of `&=`, `|=` and `^=`
//!   prints in hex outside `-9 .. 9`, negative values in the operand type's two's complement
//!   (`0xFFFFFF00`, `0x80000000`, `0x8000000000000000L`); a shift distance stays decimal.
//! - **Markers.** A method below tier 1 prints `/* dex-rs: tier N (name) */` before its
//!   declaration; renamed declarations print `/* renamed from: <original> */`; synthetic
//!   and bridge members and classes print `/* synthetic */` and `/* bridge */`.
//! - **Nesting.** Statements and expressions nest at most [`MAX_DEPTH`] levels within one
//!   body (a method body, a field initialiser, an enum constant's arguments; the body of a
//!   local or anonymous class starts its own count), and a type at most [`MAX_TYPE_DEPTH`]
//!   levels. Deeper code fails [`verify()`]. The printer also bounds its stack across
//!   bodies: classes nest at most 64 deep, and the statement and expression levels of all
//!   enclosing bodies, two per enclosing class, add up to at most 300. Past any of these
//!   limits it prints a marker javac rejects (a comment and a name javac cannot resolve,
//!   `dexrs$tooDeep` or `dexrs$TooDeep`, never a silent omission) and lists the member in
//!   [`JavaOutput::too_deep`]; a body that passed [`verify()`] reaches one only through the
//!   cross-body limits. Indentation stops growing at 64 levels.
//!
//! # Source map
//!
//! See [`source_map`] for the spans recorded and the `.java.map` format.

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

mod alias;
mod comments;
mod env;
mod error;
mod expr;
mod index;
mod kotlin;
mod literal;
pub mod nav;
mod print;
mod resources;
pub mod source_map;
mod stmt;
mod ty;
mod unit;
mod verify;

pub use alias::{
    AliasTable, ClassAlias, ClassName, ClassNesting, MemberAlias, RESERVED_WORDS,
    RESTRICTED_IDENTIFIERS, is_java_identifier, is_reserved_word,
};
pub use comments::{
    MAX_USER_COMMENT_BYTES, UserComments, sanitize_user_comment, sanitize_user_comment_lines,
};
pub use env::{MAX_SUPERTYPE_WALK, NameEnv};
pub use error::{Error, Result};
pub use expr::{Expr, ExprKind, JBinOp, JRefQualifier, JUnOp, LambdaBody, LocalId, Provenance};
pub use index::{UnitAstIndex, UnitSlots};
pub use kotlin::{
    ComposeElision, ComposeRole, ConcatMode, DefaultCall, ElvisDefault, FacadeDecl, FacadeKind,
    GroupId, JavaFold, JvmAnnotation, JvmDefaultMode, KArg, KBlock, KCall, KCatch, KClassKind,
    KFlags, KFunType, KInit, KLambda, KLocal, KLog, KModifiers, KNew, KNull, KParam, KType,
    KTypeArg, KTypeParam, KVariance, KVisibility, KotlinClassDecl, KotlinFunDecl, KotlinHide,
    KotlinUnit, LambdaOrigin, LambdaParam, Modality, PrimaryCtor, PropRef, PropertyAst, PropertyId,
    RangeKind, RefTarget, RestartTail, TemplatePart, WhenArm, WhenCond, WhenExpr, WhenOrigin,
    WhenSubject,
};
pub use literal::{JString, Literal, escape_comment, is_printable};
pub use nav::{
    LocalNavSpan, NavKind, NavSpan, NavSpans, NavTarget, kotlin_import_ident_range,
    normalize_local_nav, shift_local_nav,
};
pub use print::{
    BuiltinForm, JavaOutput, KOTLIN_HARD_KEYWORDS, KotlinOutput, MappedBuiltin, PrintContext,
    PrintOptions, can_complete_normally, is_kotlin_hard_keyword, is_kotlin_identifier,
    java_property_name, kotlin_accessor_name_prints, kotlin_cast_prints_non_null, kotlin_name,
    mapped_builtin, print_java, print_kotlin,
};
pub use resources::{
    MAX_ANNOTATION_BYTES, MAX_PREVIEW_CHARS, MAX_RESOURCE_ID, MIN_RESOURCE_ID, ResourceAnnotations,
};
pub use source_map::{SourceMap, SourceSpan, SpanId};
pub use stmt::{
    Body, Case, CaseLabel, CatchClause, CtorKind, LabelId, LocalDecl, LocalRole, NameHint, Stmt,
    TryResource,
};
pub use ty::{JType, JTypeArg, JTypeVarOwner};
pub use unit::{
    ClassAst, FieldAst, HiddenReason, HideKind, JAnnotation, JAnnotationElement, JClassKind,
    JElementValue, JEnumConstant, JEnumConstantMut, JEnumConstantNamed, JEnumConstantRef, JParam,
    JRecordComponent, JTypeParam, MemberAst, MemberKey, MethodAst, MethodKind, SynthMethodAst,
    Tier, UnitAst,
};
pub use verify::{
    BodyError, BodyErrorKind, KotlinBodyCx, is_flexible_ctor, unit_uses_flexible_ctor, verify,
    verify_enum_constant, verify_kotlin, verify_kotlin_class, verify_kotlin_method, verify_method,
};

/// The deepest nesting of statements and expressions within one body that [`verify()`]
/// accepts and the printer prints. Deeper code would exhaust the stack of the printer, of
/// `javac`, or of whatever walks it recursively; the structurer keeps expressions shallower
/// by storing intermediate values in locals.
///
/// The value is sized so that [`verify()`] and [`print_java`] handle a body of this depth,
/// of any statement kind, on a 2 MiB thread (the stack of test threads and of rayon
/// workers) in a debug build, with room to spare.
pub const MAX_DEPTH: usize = 200;

/// The deepest nesting of a type that [`verify()`] accepts in a body and the printer
/// prints: a type is one level, each type argument, wildcard bound, enclosing type or
/// intersection component inside it one more, and an array with all its dimensions one
/// level above its element type ([`JType::fits_depth`]).
pub const MAX_TYPE_DEPTH: usize = 64;
