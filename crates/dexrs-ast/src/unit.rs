//! The class level: a unit's classes with their declarations and members.

use std::fmt;

use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

use crate::expr::{Expr, LocalId};
use crate::index::UnitAstIndex;
#[cfg(doc)]
use crate::index::UnitSlots;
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
}

impl UnitAst {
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
    /// The constants of an enum, in order.
    pub enum_constants: Vec<JEnumConstant>,
    /// The components of a record, in order.
    pub record_components: Vec<JRecordComponent>,
    /// Its members in print order.
    pub members: Vec<MemberAst>,
    /// Why it is not printed, if a pass hid it.
    pub hidden: Option<HiddenReason>,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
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
            record_components: Vec::new(),
            members: Vec::new(),
            hidden: None,
            comments: Vec::new(),
        }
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
    /// such a constructor's parameters to carry the components' names, so the printer
    /// names them after the components' fields.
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
    /// canonical constructor, and the compact form has no place to write them).
    #[must_use]
    pub fn can_be_compact(&self, m: &MethodAst) -> bool {
        self.is_canonical_constructor(m)
            && !m.has_no_body()
            && m.type_params.is_empty()
            && m.throws.is_empty()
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
    /// Why it is not printed, if a pass hid it.
    pub hidden: Option<HiddenReason>,
    /// Comments printed before the declaration.
    pub comments: Vec<Box<str>>,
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
            hidden: None,
            comments: Vec::new(),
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
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SynthMethodAst {
    /// The printed name, a Java identifier unique among the class's methods with the same
    /// parameter types.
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
}

impl SynthMethodAst {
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
        }
    }

    /// What it is: a static or an instance method.
    #[must_use]
    pub const fn kind(&self) -> MethodKind {
        if self.access.is_static() {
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
}

impl fmt::Display for HideKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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
}
