//! The class level: a unit's classes with their declarations and members.

use std::fmt;

use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

use crate::expr::{Expr, LocalId};
use crate::index::UnitAstIndex;
#[cfg(doc)]
use crate::index::UnitSlots;
use crate::kotlin::{
    ComposeElision, JavaFold, KLog, KotlinClassDecl, KotlinFunDecl, KotlinHide, KotlinUnit,
};
use crate::literal::Literal;
use crate::stmt::{Body, LocalDecl};
use crate::ty::JType;

/// One compilation unit: a top-level class and every class printed inside it
/// (`docs/DECOMPILE.md` §2, "Units").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnitAst {
    /// The top-level class; the unit is named after it.
    pub top: ClassId,
    /// Every class of the unit, the top-level one included, in any order. Where a class
    /// prints is decided by the tree: the top-level class at the root, member classes by
    /// [`MemberAst::Class`], local classes by [`Stmt::LocalClass`](crate::Stmt::LocalClass),
    /// anonymous classes by the `body` of a `New` expression or of an enum constant.
    pub classes: Vec<ClassAst>,
    /// The unit's Kotlin facts when it prints as Kotlin (`docs/KOTLIN.md` §8); `None` for a
    /// Java unit. The Java printer ignores it.
    pub kotlin: Option<KotlinUnit>,
}

impl UnitAst {
    /// A Java unit with top-level class `top` and classes `classes`.
    #[must_use]
    pub const fn new(top: ClassId, classes: Vec<ClassAst>) -> Self {
        Self {
            top,
            classes,
            kotlin: None,
        }
    }

    /// The classes and members of the unit by id, for many lookups while the unit is held
    /// immutably: [`UnitAstIndex`] answers [`class`](Self::class),
    /// [`method`](Self::method) and [`field`](Self::field) in constant time, where these
    /// scan the unit. Built in time linear in the unit; [`UnitSlots`] keeps the positions
    /// across edits.
    #[must_use]
    pub fn index(&self) -> UnitAstIndex<'_> {
        UnitAstIndex::new(self)
    }

    /// The class `id`, by a scan of the classes ([`index`](Self::index) for many lookups).
    #[must_use]
    pub fn class(&self, id: ClassId) -> Option<&ClassAst> {
        self.classes.iter().find(|c| c.id == id)
    }

    /// The class `id` mutably.
    pub fn class_mut(&mut self, id: ClassId) -> Option<&mut ClassAst> {
        self.classes.iter_mut().find(|c| c.id == id)
    }

    /// The top-level class.
    #[must_use]
    pub fn top_class(&self) -> Option<&ClassAst> {
        self.class(self.top)
    }

    /// The method `id` and the class that holds it, by a scan of every class's members
    /// ([`index`](Self::index) for many lookups).
    #[must_use]
    pub fn method(&self, id: MethodId) -> Option<(&ClassAst, &MethodAst)> {
        self.classes
            .iter()
            .find_map(|c| c.method(id).map(|m| (c, m)))
    }

    /// The method `id` mutably.
    pub fn method_mut(&mut self, id: MethodId) -> Option<&mut MethodAst> {
        self.classes.iter_mut().find_map(|c| c.method_mut(id))
    }

    /// The field `id` and the class that holds it, by a scan of every class's members
    /// ([`index`](Self::index) for many lookups).
    #[must_use]
    pub fn field(&self, id: FieldId) -> Option<(&ClassAst, &FieldAst)> {
        self.classes
            .iter()
            .find_map(|c| c.field(id).map(|f| (c, f)))
    }

    /// The field `id` mutably.
    pub fn field_mut(&mut self, id: FieldId) -> Option<&mut FieldAst> {
        self.classes.iter_mut().find_map(|c| c.field_mut(id))
    }
}

/// What kind of type a class declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JClassKind {
    /// `class`.
    Class,
    /// `interface`.
    Interface,
    /// `@interface`.
    Annotation,
    /// `enum`.
    Enum,
    /// `record`.
    Record,
}

impl JClassKind {
    /// The kind the access flags give: `@interface`, `interface`, `enum` or `class`. A
    /// record is never inferred from flags; the records pass decides it.
    #[must_use]
    pub const fn from_access(access: AccessFlags) -> Self {
        if access.is_annotation() {
            Self::Annotation
        } else if access.is_interface() {
            Self::Interface
        } else if access.is_enum() {
            Self::Enum
        } else {
            Self::Class
        }
    }

    /// Whether the kind is an interface or an annotation type.
    #[must_use]
    pub const fn is_interface(self) -> bool {
        matches!(self, Self::Interface | Self::Annotation)
    }
}

/// A class with its declaration and members.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClassAst {
    /// The class.
    pub id: ClassId,
    /// Its type.
    pub ty: TypeId,
    /// What it declares.
    pub kind: JClassKind,
    /// Its access flags: for a nested class those of its `InnerClass` annotation. The
    /// printer derives the Java modifiers from them and from where the class prints.
    pub access: AccessFlags,
    /// Its type parameters.
    pub type_params: Vec<JTypeParam>,
    /// Its superclass; `java.lang.Object`, `Enum` and `Record` superclasses are not
    /// printed for the kinds that imply them.
    pub superclass: Option<JType>,
    /// Its direct superinterfaces, in order.
    pub interfaces: Vec<JType>,
    /// The permitted subclasses of a sealed class or interface; non-empty prints `sealed`
    /// and a `permits` clause.
    pub permits: Vec<JType>,
    /// Whether it prints `non-sealed`.
    pub non_sealed: bool,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// The constants of an enum named by their `ACC_ENUM` field, in order. With
    /// [`named_enum_constants`](Self::named_enum_constants) they make the enum's constants,
    /// which [`enum_constants_in_order`](Self::enum_constants_in_order) lists in ordinal
    /// order.
    pub enum_constants: Vec<JEnumConstant>,
    /// The constants of an enum that no field names (R8 removed the `ACC_ENUM` field of a
    /// constant nothing reads: `<clinit>` creates it and puts it in the constants array but
    /// stores it in no field), each with its ordinal: the position it takes among all the
    /// constants, the field constants of [`enum_constants`](Self::enum_constants) filling
    /// the other positions in their order. Sorted by ordinal, each ordinal at most once and
    /// smaller than the number of constants of both lists; the printer orders whatever it
    /// gets deterministically ([`enum_constants_in_order`](Self::enum_constants_in_order)).
    pub named_enum_constants: Vec<(usize, JEnumConstantNamed)>,
    /// The components of a record, in order.
    pub record_components: Vec<JRecordComponent>,
    /// Its members in print order.
    pub members: Vec<MemberAst>,
    /// Why it is not printed, if a pass hid it.
    pub hidden: Option<HiddenReason>,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
    /// Its Kotlin declaration, from metadata (`docs/KOTLIN.md` §5.2, §8); `None` for a class
    /// printed from its JVM declarations. The Java printer ignores it.
    pub kotlin: Option<Box<KotlinClassDecl>>,
    /// What the Kotlin passes did here, in the order they ran (`docs/KOTLIN.md` §8). The
    /// Java printer ignores it.
    pub kotlin_log: Vec<(&'static str, KLog)>,
    /// What the `COMMON` inner-classes, field-initialiser and enum passes removed, for the
    /// verifier's Java lowering (`docs/VERIFY.md` §2.1). The Java printer ignores it.
    pub folds: Vec<JavaFold>,
}

impl ClassAst {
    /// A class with no members and nothing declared beyond its kind and access flags.
    #[must_use]
    pub const fn new(id: ClassId, ty: TypeId, access: AccessFlags) -> Self {
        Self {
            id,
            ty,
            kind: JClassKind::from_access(access),
            access,
            type_params: Vec::new(),
            superclass: None,
            interfaces: Vec::new(),
            permits: Vec::new(),
            non_sealed: false,
            annotations: Vec::new(),
            enum_constants: Vec::new(),
            named_enum_constants: Vec::new(),
            record_components: Vec::new(),
            members: Vec::new(),
            hidden: None,
            comments: Vec::new(),
            kotlin: None,
            kotlin_log: Vec::new(),
            folds: Vec::new(),
        }
    }

    /// The number of enum constants, of both kinds.
    #[must_use]
    pub fn enum_constant_count(&self) -> usize {
        self.enum_constants
            .len()
            .saturating_add(self.named_enum_constants.len())
    }

    /// Every enum constant, those named by a field
    /// ([`enum_constants`](Self::enum_constants)) and those named only by their name
    /// ([`named_enum_constants`](Self::named_enum_constants)), in ordinal order: the order
    /// the printer declares them in, so the `n`th item has ordinal `n`.
    ///
    /// The lists merge so: before each item, a named constant whose ordinal is at most the
    /// number of items given so far comes next (in the order of its list), else the next
    /// field constant, else the remaining named constants in the order of their list. For
    /// lists as [`named_enum_constants`](Self::named_enum_constants) requires, each named
    /// constant lands at its ordinal; for others, every constant is still given exactly
    /// once: an ordinal past the end appends, and a repeated or decreasing one comes right
    /// after the one before it.
    pub fn enum_constants_in_order(&self) -> impl Iterator<Item = JEnumConstantRef<'_>> {
        let mut fields = self.enum_constants.iter();
        let mut named = self.named_enum_constants.iter().peekable();
        let mut given: usize = 0;
        std::iter::from_fn(move || {
            let next = if named.peek().is_some_and(|(at, _)| *at <= given) {
                named.next().map(|(_, k)| JEnumConstantRef::Named(k))
            } else {
                fields
                    .next()
                    .map(JEnumConstantRef::Field)
                    .or_else(|| named.next().map(|(_, k)| JEnumConstantRef::Named(k)))
            };
            given = given.saturating_add(1);
            next
        })
    }

    /// Every enum constant mutably, in the order of
    /// [`enum_constants_in_order`](Self::enum_constants_in_order); for passes that rewrite
    /// the constants' arguments.
    pub fn enum_constants_in_order_mut(&mut self) -> impl Iterator<Item = JEnumConstantMut<'_>> {
        let mut fields = self.enum_constants.iter_mut();
        let mut named = self.named_enum_constants.iter_mut().peekable();
        let mut given: usize = 0;
        std::iter::from_fn(move || {
            let next = if named.peek().is_some_and(|(at, _)| *at <= given) {
                named.next().map(|(_, k)| JEnumConstantMut::Named(k))
            } else {
                fields
                    .next()
                    .map(JEnumConstantMut::Field)
                    .or_else(|| named.next().map(|(_, k)| JEnumConstantMut::Named(k)))
            };
            given = given.saturating_add(1);
            next
        })
    }

    /// The fields among the members, in order.
    pub fn fields(&self) -> impl Iterator<Item = &FieldAst> {
        self.members.iter().filter_map(|m| match m {
            MemberAst::Field(f) => Some(f),
            _ => None,
        })
    }

    /// The methods among the members, in order.
    pub fn methods(&self) -> impl Iterator<Item = &MethodAst> {
        self.members.iter().filter_map(|m| match m {
            MemberAst::Method(m) => Some(m),
            _ => None,
        })
    }

    /// The member classes, in order.
    pub fn member_classes(&self) -> impl Iterator<Item = ClassId> + '_ {
        self.members.iter().filter_map(|m| match m {
            MemberAst::Class(c) => Some(*c),
            _ => None,
        })
    }

    /// The method `id` among the members.
    #[must_use]
    pub fn method(&self, id: MethodId) -> Option<&MethodAst> {
        self.methods().find(|m| m.id == id)
    }

    /// The method `id` mutably.
    pub fn method_mut(&mut self, id: MethodId) -> Option<&mut MethodAst> {
        self.members.iter_mut().find_map(|m| match m {
            MemberAst::Method(m) if m.id == id => Some(m),
            _ => None,
        })
    }

    /// The field `id` among the members.
    #[must_use]
    pub fn field(&self, id: FieldId) -> Option<&FieldAst> {
        self.fields().find(|f| f.id == id)
    }

    /// The field `id` mutably.
    pub fn field_mut(&mut self, id: FieldId) -> Option<&mut FieldAst> {
        self.members.iter_mut().find_map(|m| match m {
            MemberAst::Field(f) if f.id == id => Some(f),
            _ => None,
        })
    }

    /// The synthesised methods among the members, in order.
    pub fn synth_methods(&self) -> impl Iterator<Item = &SynthMethodAst> {
        self.members.iter().filter_map(|m| match m {
            MemberAst::Synth(s) => Some(s),
            _ => None,
        })
    }

    /// The synthesised method named `name`.
    #[must_use]
    pub fn synth_method(&self, name: &str) -> Option<&SynthMethodAst> {
        self.synth_methods().find(|s| &*s.name == name)
    }

    /// The synthesised constructor among the members (`docs/DECOMPILE.md` §9: the class has
    /// none in the input), if any.
    #[must_use]
    pub fn synth_constructor(&self) -> Option<&SynthMethodAst> {
        self.synth_methods().find(|s| s.constructor)
    }

    /// The synthesised method named `name` mutably.
    pub fn synth_method_mut(&mut self, name: &str) -> Option<&mut SynthMethodAst> {
        self.members.iter_mut().find_map(|m| match m {
            MemberAst::Synth(s) if &*s.name == name => Some(s),
            _ => None,
        })
    }

    /// Whether `m` is the canonical constructor of this class (JLS §8.10.4): the class is a
    /// record and `m` a constructor whose parameters have, in order, the types of the
    /// record components, compared without type arguments ([`JType::raw`]). Java requires
    /// such a constructor's parameters to carry the components' names and types, type
    /// arguments included, so the printer declares them with the components' names and
    /// types.
    #[must_use]
    pub fn is_canonical_constructor(&self, m: &MethodAst) -> bool {
        self.kind == JClassKind::Record
            && m.kind == MethodKind::Constructor
            && m.params.len() == self.record_components.len()
            && m.params.iter().zip(&self.record_components).all(|(p, c)| {
                m.body
                    .local(p.local)
                    .is_some_and(|d| d.ty.raw() == c.ty.raw())
            })
    }

    /// Whether `m` can print as a compact canonical constructor (JLS §8.10.4.2): it is the
    /// canonical constructor ([`is_canonical_constructor`](Self::is_canonical_constructor))
    /// with a body, no type parameters and no `throws` clause (Java allows neither on a
    /// canonical constructor, and the compact form has no place to write them), and every
    /// annotation of a parameter is one its record component carries too. The compact form
    /// prints no parameters: javac gives them the components' annotations, so an
    /// annotation only the parameter carries (one whose target excludes the component's
    /// field and accessor) would be lost.
    #[must_use]
    pub fn can_be_compact(&self, m: &MethodAst) -> bool {
        self.is_canonical_constructor(m)
            && !m.has_no_body()
            && m.type_params.is_empty()
            && m.throws.is_empty()
            && m.params
                .iter()
                .zip(&self.record_components)
                .all(|(p, c)| p.annotations.iter().all(|a| c.annotations.contains(a)))
    }
}

/// A member of a class, in print order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MemberAst {
    /// A field.
    Field(FieldAst),
    /// A method, constructor or static initialiser.
    Method(MethodAst),
    /// A member class, printed nested.
    Class(ClassId),
    /// A method a pass synthesised, which has no id (legalise's `dexrs$sneaky` helper,
    /// `docs/DECOMPILE.md` §8).
    Synth(SynthMethodAst),
}

/// A field declaration.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldAst {
    /// The field.
    pub id: FieldId,
    /// Its access flags.
    pub access: AccessFlags,
    /// Its type.
    pub ty: JType,
    /// Its initialiser.
    pub init: Option<Expr>,
    /// The local table of the initialiser (the parameters and locals of lambdas in it).
    pub locals: Vec<LocalDecl>,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// Why it is not printed, if a pass hid it.
    pub hidden: Option<HiddenReason>,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
    /// Whether every value it holds is known not to be `null`: in Kotlin it prints as `T`
    /// where the metadata does not declare it (`docs/KOTLIN.md` §5.3).
    pub kotlin_non_null: bool,
}

impl FieldAst {
    /// A field without initialiser, annotations or comments.
    #[must_use]
    pub const fn new(id: FieldId, access: AccessFlags, ty: JType) -> Self {
        Self {
            id,
            access,
            ty,
            init: None,
            locals: Vec::new(),
            annotations: Vec::new(),
            hidden: None,
            comments: Vec::new(),
            kotlin_non_null: false,
        }
    }
}

/// What a method is, for the structural check and for printing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MethodKind {
    /// An instance method.
    Instance,
    /// A static method.
    Static,
    /// A constructor (`<init>`).
    Constructor,
    /// The static initialiser (`<clinit>`), printed `static { .. }`.
    StaticInit,
}

impl MethodKind {
    /// The kind of a method with this name and these access flags.
    #[must_use]
    pub fn of(name: &str, access: AccessFlags) -> Self {
        match name {
            "<init>" => Self::Constructor,
            "<clinit>" => Self::StaticInit,
            _ if access.is_static() => Self::Static,
            _ => Self::Instance,
        }
    }

    /// Whether code of this kind has no `this`.
    #[must_use]
    pub const fn is_static(self) -> bool {
        matches!(self, Self::Static | Self::StaticInit)
    }
}

/// How a method body was produced (`docs/STRUCTURE.md` §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    /// 1: the full structuring.
    Expression,
    /// 2: every value that is not a constant, a `New` or a `CtorCall` argument is a local.
    Statement,
    /// 3: the IR listing in a comment and a stub body.
    Listing,
    /// 4: the smali in a comment and a stub body.
    Bytecode,
}

impl Tier {
    /// The tier's number, 1 to 4.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Expression => 1,
            Self::Statement => 2,
            Self::Listing => 3,
            Self::Bytecode => 4,
        }
    }

    /// The tier's name (`expression`, `statement`, `listing`, `bytecode`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Expression => "expression",
            Self::Statement => "statement",
            Self::Listing => "listing",
            Self::Bytecode => "bytecode",
        }
    }

    /// The next tier down, `None` from the bytecode tier.
    #[must_use]
    pub const fn lower(self) -> Option<Self> {
        match self {
            Self::Expression => Some(Self::Statement),
            Self::Statement => Some(Self::Listing),
            Self::Listing => Some(Self::Bytecode),
            Self::Bytecode => None,
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tier {} ({})", self.number(), self.name())
    }
}

/// A method, constructor or static initialiser.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MethodAst {
    /// The method.
    pub id: MethodId,
    /// What it is.
    pub kind: MethodKind,
    /// Its access flags; `ACC_VARARGS` prints the last parameter as `T...`, and an
    /// abstract or native method prints without a body.
    pub access: AccessFlags,
    /// Its type parameters.
    pub type_params: Vec<JTypeParam>,
    /// Its return type (`void` for constructors and initialisers).
    pub ret: JType,
    /// Its parameters in order; each names an entry of `body.locals` with role
    /// [`LocalRole::Param`](crate::LocalRole::Param), which gives its type, name hint and
    /// `final`.
    pub params: Vec<JParam>,
    /// Whether it is a record's compact canonical constructor (JLS §8.10.4.2), printed
    /// `Modifiers Name { body }` without a parameter list. Its parameters keep their
    /// entries in [`params`](Self::params) and their locals in `body.locals`, which the body
    /// reads and may assign; they print as the record components' names. The body neither
    /// calls a constructor explicitly (its `CtorCall` is implicit) nor returns, nor uses a
    /// component field through `this`: Java assigns those fields from the parameters after
    /// the body. [`verify_method`](crate::verify_method) accepts it only on the canonical
    /// constructor of a record ([`ClassAst::can_be_compact`]); elsewhere the printer
    /// ignores it.
    pub compact: bool,
    /// Its `throws` clause.
    pub throws: Vec<JType>,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// The `default` value of an annotation type element.
    pub default_value: Option<JElementValue>,
    /// Its body and local table (statements ignored for an abstract or native method).
    pub body: Body,
    /// The tier the body came from; tiers 2 to 4 print a marker comment.
    pub tier: Tier,
    /// Whether the body is the placeholder of a constructor a packer hollowed
    /// (`docs/DECOMPILE.md` §11): it prints no tier marker, its placeholder saying what it
    /// is.
    pub hollowed: bool,
    /// Why it is not printed, if a pass hid it.
    pub hidden: Option<HiddenReason>,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
    /// The deobfuscation stage's comment lines for the method (`docs/DEOBF.md` §12.2),
    /// printed as one block comment before the declaration, one line each, a newline
    /// inside a line written `\n` (`docs/DECOMPILE.md` §7). Empty unless a plugin's stage
    /// cleaned the method.
    pub notes: Vec<Box<str>>,
    /// Its Kotlin declaration, from metadata (`docs/KOTLIN.md` §8); `None` for a method
    /// printed from its JVM declaration. The Java printer ignores it.
    pub kotlin: Option<Box<KotlinFunDecl>>,
    /// What the Kotlin passes did here, in the order they ran. The Java printer ignores it.
    pub kotlin_log: Vec<(&'static str, KLog)>,
    /// What the Compose elision deleted, on every method it changed (`docs/KOTLIN.md` §4.4,
    /// `docs/VERIFY.md` §6.3); the Kotlin printer marks such a method.
    pub compose: Option<Box<ComposeElision>>,
    /// Whether every value it returns is known not to be `null`: a Kotlin override without a
    /// Kotlin declaration then prints its return type as `T` (`docs/KOTLIN.md` §5.3).
    pub kotlin_ret_non_null: bool,
}

impl MethodAst {
    /// A method with an empty body at the expression tier, not compact.
    #[must_use]
    pub const fn new(id: MethodId, kind: MethodKind, access: AccessFlags, ret: JType) -> Self {
        Self {
            id,
            kind,
            access,
            type_params: Vec::new(),
            ret,
            params: Vec::new(),
            compact: false,
            throws: Vec::new(),
            annotations: Vec::new(),
            default_value: None,
            body: Body::new(),
            tier: Tier::Expression,
            hollowed: false,
            hidden: None,
            comments: Vec::new(),
            notes: Vec::new(),
            kotlin: None,
            kotlin_log: Vec::new(),
            compose: None,
            kotlin_ret_non_null: false,
        }
    }

    /// Whether the method prints without a body (abstract or native).
    #[must_use]
    pub const fn has_no_body(&self) -> bool {
        self.access.is_abstract() || self.access.is_native()
    }
}

/// A method a pass synthesised: it has no id in the program, and the class it is added to
/// declares it under [`name`](Self::name), which the alias table never assigns (legalise's
/// `dexrs$sneaky` helper, `docs/DECOMPILE.md` §8). It prints like any other method; calls
/// to it are [`ExprKind::SynthCall`](crate::ExprKind::SynthCall). Its declaration's span in
/// the source map carries the id of [`cause`](Self::cause), so a diagnostic inside it is
/// attributed to the member whose code made the pass add it.
///
/// One that is a [`constructor`](Self::constructor) (the private constructor of a class R8
/// left without one, `docs/DECOMPILE.md` §9; [`SynthMethodAst::constructor`]) prints as a
/// constructor of its class, `private C() { .. }`, under the class's simple name, and the
/// source map marks its range as synthesised ([`SourceMap::synthesised`](crate::SourceMap)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SynthMethodAst {
    /// The printed name, a Java identifier unique among the class's methods with the same
    /// parameter types; [`CONSTRUCTOR_NAME`](Self::CONSTRUCTOR_NAME) for a constructor,
    /// which prints under its class's simple name instead.
    pub name: Box<str>,
    /// The member that caused the pass to add it.
    pub cause: MemberKey,
    /// Its access flags (`static`, the access modifier, `final`, `ACC_VARARGS`).
    pub access: AccessFlags,
    /// Its type parameters.
    pub type_params: Vec<JTypeParam>,
    /// Its return type.
    pub ret: JType,
    /// Its parameters, each naming an entry of `body.locals` with role
    /// [`LocalRole::Param`](crate::LocalRole::Param).
    pub params: Vec<JParam>,
    /// Its `throws` clause.
    pub throws: Vec<JType>,
    /// Its body and local table.
    pub body: Body,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
    /// Whether it is a constructor of its class: it prints with its access modifier alone
    /// (no `static` or `final`), its type parameters, no return type, under the class's
    /// simple name, and its body starts with its constructor call like any constructor's
    /// ([`verify`](crate::verify) with [`MethodKind::Constructor`]).
    pub constructor: bool,
}

impl SynthMethodAst {
    /// The [`name`](Self::name) of a synthesised constructor: no method can have it, and
    /// the alias table never assigns it.
    pub const CONSTRUCTOR_NAME: &'static str = "<init>";

    /// A synthesised method with an empty body.
    #[must_use]
    pub const fn new(name: Box<str>, cause: MemberKey, access: AccessFlags, ret: JType) -> Self {
        Self {
            name,
            cause,
            access,
            type_params: Vec::new(),
            ret,
            params: Vec::new(),
            throws: Vec::new(),
            body: Body::new(),
            comments: Vec::new(),
            constructor: false,
        }
    }

    /// A synthesised constructor with access `access` (its access modifier) and an empty
    /// body, caused by `cause` (its class, for the constructor of a class R8 left without
    /// one): named [`CONSTRUCTOR_NAME`](Self::CONSTRUCTOR_NAME), returning `void`.
    #[must_use]
    pub fn constructor(cause: MemberKey, access: AccessFlags) -> Self {
        Self {
            constructor: true,
            ..Self::new(Self::CONSTRUCTOR_NAME.into(), cause, access, JType::VOID)
        }
    }

    /// What it is: a constructor, a static or an instance method.
    #[must_use]
    pub const fn kind(&self) -> MethodKind {
        if self.constructor {
            MethodKind::Constructor
        } else if self.access.is_static() {
            MethodKind::Static
        } else {
            MethodKind::Instance
        }
    }
}

/// A formal parameter.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JParam {
    /// The parameter's entry in the method's local table.
    pub local: LocalId,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
}

/// A type parameter `T extends A & B`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JTypeParam {
    /// Its name.
    pub name: Box<str>,
    /// Its bounds; empty for an implicit `Object` bound.
    pub bounds: Vec<JType>,
}

/// An annotation `@T(name = value, ..)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JAnnotation {
    /// The annotation type.
    pub ty: TypeId,
    /// The element values, in order. A single element named `value` prints without its
    /// name.
    pub elements: Vec<JAnnotationElement>,
}

/// One element of an annotation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JAnnotationElement {
    /// The element's name.
    pub name: Box<str>,
    /// The annotation type's method for it, when known; a renamed method renames the
    /// element.
    pub method: Option<MethodId>,
    /// The value.
    pub value: JElementValue,
}

/// An annotation element value or an annotation type element's default.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JElementValue {
    /// A primitive or `String` constant.
    Lit(Literal),
    /// A class literal `T.class`.
    Class(JType),
    /// An enum constant, printed `E.NAME`.
    Enum(FieldId),
    /// A nested annotation.
    Annotation(Box<JAnnotation>),
    /// An array `{a, b}`.
    Array(Vec<JElementValue>),
    /// A value Java cannot express (a method handle or type constant); printed as a
    /// comment and an expression javac rejects.
    Raw(Box<str>),
}

/// One constant of an enum.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JEnumConstant {
    /// The `ACC_ENUM` field.
    pub field: FieldId,
    /// The constructor arguments after the name and ordinal.
    pub args: Vec<Expr>,
    /// The constant's class body (an anonymous class of the unit).
    pub body: Option<ClassId>,
    /// The local table of the arguments.
    pub locals: Vec<LocalDecl>,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// Comments printed before the constant.
    pub comments: Vec<Box<str>>,
}

/// One constant of an enum that no field names, printed under [`name`](Self::name)
/// ([`ClassAst::named_enum_constants`]). Java declares a field for every constant, so the
/// recompiled enum has one the DEX lacks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JEnumConstantNamed {
    /// The constant's name: the name its `<clinit>` passes to the constructor, which
    /// `name()`, `toString()` and `valueOf` use. The pass that builds the constant makes it
    /// a legal identifier unique among the enum's printed field and constant names; the
    /// printer writes it as it is.
    pub name: Box<str>,
    /// The constructor arguments after the name and ordinal.
    pub args: Vec<Expr>,
    /// The constant's class body (an anonymous class of the unit).
    pub body: Option<ClassId>,
    /// The local table of the arguments.
    pub locals: Vec<LocalDecl>,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
    /// Comments printed before the constant.
    pub comments: Vec<Box<str>>,
}

/// One enum constant of either kind, borrowed ([`ClassAst::enum_constants_in_order`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JEnumConstantRef<'a> {
    /// A constant named by its `ACC_ENUM` field.
    Field(&'a JEnumConstant),
    /// A constant no field names.
    Named(&'a JEnumConstantNamed),
}

impl<'a> JEnumConstantRef<'a> {
    /// The constant's field; `None` for a constant no field names.
    #[must_use]
    pub const fn field(self) -> Option<FieldId> {
        match self {
            Self::Field(k) => Some(k.field),
            Self::Named(_) => None,
        }
    }

    /// The name of a constant no field names; `None` for one a field names (its name is the
    /// field's printed name, from the alias table).
    #[must_use]
    pub fn name(self) -> Option<&'a str> {
        match self {
            Self::Field(_) => None,
            Self::Named(k) => Some(&k.name),
        }
    }

    /// The constructor arguments after the name and ordinal.
    #[must_use]
    pub fn args(self) -> &'a [Expr] {
        match self {
            Self::Field(k) => &k.args,
            Self::Named(k) => &k.args,
        }
    }

    /// The local table of the arguments.
    #[must_use]
    pub fn locals(self) -> &'a [LocalDecl] {
        match self {
            Self::Field(k) => &k.locals,
            Self::Named(k) => &k.locals,
        }
    }

    /// The constant's class body.
    #[must_use]
    pub const fn body(self) -> Option<ClassId> {
        match self {
            Self::Field(k) => k.body,
            Self::Named(k) => k.body,
        }
    }

    /// Its annotations.
    #[must_use]
    pub fn annotations(self) -> &'a [JAnnotation] {
        match self {
            Self::Field(k) => &k.annotations,
            Self::Named(k) => &k.annotations,
        }
    }

    /// The comments printed before the constant.
    #[must_use]
    pub fn comments(self) -> &'a [Box<str>] {
        match self {
            Self::Field(k) => &k.comments,
            Self::Named(k) => &k.comments,
        }
    }
}

/// One enum constant of either kind, mutably ([`ClassAst::enum_constants_in_order_mut`]).
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum JEnumConstantMut<'a> {
    /// A constant named by its `ACC_ENUM` field.
    Field(&'a mut JEnumConstant),
    /// A constant no field names.
    Named(&'a mut JEnumConstantNamed),
}

impl JEnumConstantMut<'_> {
    /// The constant, immutably.
    #[must_use]
    pub fn to_ref(&self) -> JEnumConstantRef<'_> {
        match self {
            Self::Field(k) => JEnumConstantRef::Field(k),
            Self::Named(k) => JEnumConstantRef::Named(k),
        }
    }

    /// The constructor arguments with their local table, the arguments mutably.
    pub fn args_mut(&mut self) -> (&mut Vec<Expr>, &[LocalDecl]) {
        match self {
            Self::Field(k) => (&mut k.args, &k.locals),
            Self::Named(k) => (&mut k.args, &k.locals),
        }
    }

    /// The local table of the arguments, mutably (a pass that adds a lambda parameter).
    pub fn locals_mut(&mut self) -> &mut Vec<LocalDecl> {
        match self {
            Self::Field(k) => &mut k.locals,
            Self::Named(k) => &mut k.locals,
        }
    }

    /// The comments printed before the constant, mutably.
    pub fn comments_mut(&mut self) -> &mut Vec<Box<str>> {
        match self {
            Self::Field(k) => &mut k.comments,
            Self::Named(k) => &mut k.comments,
        }
    }
}

/// One component of a record.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JRecordComponent {
    /// The component's field; its name is the component's name.
    pub field: FieldId,
    /// Its type.
    pub ty: JType,
    /// Whether it is the variable-arity last component (`T... xs`).
    pub varargs: bool,
    /// Its annotations.
    pub annotations: Vec<JAnnotation>,
}

/// A class, field or method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemberKey {
    /// A class.
    Class(ClassId),
    /// A field.
    Field(FieldId),
    /// A method.
    Method(MethodId),
}

impl fmt::Display for MemberKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Class(c) => write!(f, "class {c}"),
            Self::Field(x) => write!(f, "field {x}"),
            Self::Method(m) => write!(f, "method {m}"),
        }
    }
}

/// Why a class or member is not printed (`docs/DECOMPILE.md` §10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HiddenReason {
    /// What hid it.
    pub why: HideKind,
    /// The member whose printed code absorbed it (a lambda's implementation method absorbed
    /// into the method that creates the lambda, an accessor into nothing). The source map
    /// attributes the hidden member to it.
    pub absorbed_by: Option<MemberKey>,
}

impl HiddenReason {
    /// A reason with no absorbing member.
    #[must_use]
    pub const fn new(why: HideKind) -> Self {
        Self {
            why,
            absorbed_by: None,
        }
    }

    /// A reason with the member that absorbed the hidden one.
    #[must_use]
    pub const fn absorbed(why: HideKind, by: MemberKey) -> Self {
        Self {
            why,
            absorbed_by: Some(by),
        }
    }
}

/// What hid a class or member.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HideKind {
    /// A bridge method javac regenerates.
    Bridge,
    /// A default constructor javac regenerates.
    DefaultConstructor,
    /// A member generated for an enum (`values`, `valueOf`, `$VALUES`, `$values`).
    EnumSupport,
    /// A member generated for a record (component fields, accessors, `equals`, `hashCode`,
    /// `toString`).
    RecordSupport,
    /// A synthetic accessor folded into its callers.
    Accessor,
    /// An access constructor or its tag class.
    AccessConstructor,
    /// A lambda class, forwarder or implementation method folded into a lambda.
    Lambda,
    /// An anonymous class printed at its creation site.
    Anonymous,
    /// A synthetic field of an inner or local class (`this$0`, `val$x`).
    InnerClassField,
    /// `$assertionsDisabled`.
    AssertionsDisabled,
    /// `$deserializeLambda$`.
    DeserializeLambda,
    /// Another reason, named by the pass that hid it.
    Pass(&'static str),
    /// A member a Kotlin pass hid, with the rule that regenerates or absorbs it
    /// (`docs/KOTLIN.md` §8).
    Kotlin(KotlinHide),
}

impl fmt::Display for HideKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Self::Kotlin(k) = self {
            return write!(f, "{k}");
        }
        f.write_str(match self {
            Self::Bridge => "bridge",
            Self::DefaultConstructor => "default constructor",
            Self::EnumSupport => "enum support",
            Self::RecordSupport => "record support",
            Self::Accessor => "accessor",
            Self::AccessConstructor => "access constructor",
            Self::Lambda => "lambda",
            Self::Anonymous => "anonymous class",
            Self::InnerClassField => "inner class field",
            Self::AssertionsDisabled => "$assertionsDisabled",
            Self::DeserializeLambda => "$deserializeLambda$",
            Self::Pass(p) => p,
            Self::Kotlin(_) => "kotlin",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_kinds() {
        assert_eq!(
            MethodKind::of("<init>", AccessFlags::PUBLIC),
            MethodKind::Constructor
        );
        assert_eq!(
            MethodKind::of("<clinit>", AccessFlags::STATIC),
            MethodKind::StaticInit
        );
        assert_eq!(MethodKind::of("m", AccessFlags::STATIC), MethodKind::Static);
        assert_eq!(MethodKind::of("m", AccessFlags::NONE), MethodKind::Instance);
    }

    #[test]
    fn tiers_go_down_in_order() {
        assert_eq!(Tier::Expression.lower(), Some(Tier::Statement));
        assert_eq!(Tier::Bytecode.lower(), None);
        assert_eq!(Tier::Listing.to_string(), "tier 3 (listing)");
        assert!(Tier::Expression < Tier::Bytecode);
    }

    #[test]
    fn class_kinds_from_flags() {
        let ann = AccessFlags::INTERFACE.with(AccessFlags::ANNOTATION);
        assert_eq!(JClassKind::from_access(ann), JClassKind::Annotation);
        assert_eq!(
            JClassKind::from_access(AccessFlags::INTERFACE),
            JClassKind::Interface
        );
        assert_eq!(JClassKind::from_access(AccessFlags::ENUM), JClassKind::Enum);
        assert_eq!(
            JClassKind::from_access(AccessFlags::FINAL),
            JClassKind::Class
        );
    }

    fn by_field(f: u32) -> JEnumConstant {
        JEnumConstant {
            field: FieldId(f),
            args: Vec::new(),
            body: None,
            locals: Vec::new(),
            annotations: Vec::new(),
            comments: Vec::new(),
        }
    }

    fn named(name: &str) -> JEnumConstantNamed {
        JEnumConstantNamed {
            name: name.into(),
            args: Vec::new(),
            body: None,
            locals: Vec::new(),
            annotations: Vec::new(),
            comments: Vec::new(),
        }
    }

    /// An enum with field constants `fields` and named constants `named` at their ordinals,
    /// listed in ordinal order as `F<field>` and the names.
    fn order(fields: &[u32], named_at: &[(usize, &str)]) -> Vec<String> {
        let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::ENUM);
        c.enum_constants = fields.iter().map(|f| by_field(*f)).collect();
        c.named_enum_constants = named_at.iter().map(|(at, n)| (*at, named(n))).collect();
        assert_eq!(c.enum_constant_count(), fields.len() + named_at.len());
        let out: Vec<String> = c
            .enum_constants_in_order()
            .map(|k| match k {
                JEnumConstantRef::Field(x) => format!("F{}", x.field.0),
                JEnumConstantRef::Named(x) => x.name.to_string(),
            })
            .collect();
        let out_mut: Vec<String> = c
            .enum_constants_in_order_mut()
            .map(|k| match k.to_ref() {
                JEnumConstantRef::Field(x) => format!("F{}", x.field.0),
                JEnumConstantRef::Named(x) => x.name.to_string(),
            })
            .collect();
        assert_eq!(out, out_mut, "both iterators give one order");
        out
    }

    #[test]
    fn enum_constants_merge_in_ordinal_order() {
        // hink j1.u: AUTOMATIC and HARDWARE in fields, SOFTWARE in none.
        assert_eq!(order(&[1, 2], &[(2, "SOFTWARE")]), ["F1", "F2", "SOFTWARE"]);
        // Between two field constants, first, and only named ones.
        assert_eq!(order(&[1, 2], &[(1, "B")]), ["F1", "B", "F2"]);
        assert_eq!(order(&[1, 2], &[(0, "A")]), ["A", "F1", "F2"]);
        assert_eq!(
            order(&[1, 2], &[(0, "A"), (2, "C"), (4, "E")]),
            ["A", "F1", "C", "F2", "E"]
        );
        assert_eq!(order(&[], &[(0, "A"), (1, "B")]), ["A", "B"]);
        assert_eq!(order(&[1, 2], &[]), ["F1", "F2"]);
        assert!(order(&[], &[]).is_empty());
    }

    #[test]
    fn enum_constants_merge_every_constant_once_whatever_the_ordinals() {
        // Past the end: appended, in list order.
        assert_eq!(order(&[1], &[(9, "X"), (7, "Y")]), ["F1", "X", "Y"]);
        // Repeated or decreasing: right after the one before.
        assert_eq!(
            order(&[1, 2], &[(1, "X"), (1, "Y")]),
            ["F1", "X", "Y", "F2"]
        );
        assert_eq!(
            order(&[1, 2, 3], &[(2, "X"), (0, "Y")]),
            ["F1", "F2", "X", "Y", "F3"]
        );
    }

    #[test]
    fn enum_constant_views_reach_both_kinds() {
        let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::ENUM);
        c.enum_constants.push(by_field(1));
        c.named_enum_constants.push((1, named("B")));
        let one = Expr::lit(Literal::Int(1), JType::INT);
        for mut k in c.enum_constants_in_order_mut() {
            k.args_mut().0.push(one.clone());
            k.locals_mut().push(LocalDecl::var(JType::INT));
            k.comments_mut().push("c".into());
        }
        let ks: Vec<JEnumConstantRef<'_>> = c.enum_constants_in_order().collect();
        assert_eq!(ks.len(), 2);
        assert_eq!(ks[0].field(), Some(FieldId(1)));
        assert_eq!(ks[0].name(), None);
        assert_eq!(ks[1].field(), None);
        assert_eq!(ks[1].name(), Some("B"));
        for k in ks {
            assert_eq!(k.args(), std::slice::from_ref(&one));
            assert_eq!(k.locals().len(), 1);
            assert_eq!(k.comments(), ["c".into()]);
            assert!(k.annotations().is_empty());
            assert_eq!(k.body(), None);
        }
    }
}
