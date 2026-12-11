//! Expressions.

use dexrs_ir::{CallSiteId, InvokeKind, InvokeTarget, MethodHandleId};
use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, ProtoId, TypeId};

use crate::kotlin::{
    ElvisDefault, KBlock, KCall, KCatch, KLambda, KNew, KType, LambdaOrigin, PropRef, RangeKind,
    RefTarget, TemplatePart, WhenCond, WhenExpr,
};
use crate::literal::Literal;
use crate::stmt::Stmt;
use crate::ty::JType;

/// A local variable or parameter: an index into the local table of the method (or field
/// initialiser) whose code contains it ([`Body::locals`](crate::Body::locals)).
///
/// One table serves a whole method, the bodies of the lambdas inlined into it included,
/// so that names can be made unique across all of them (JLS §6.4).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub u32);

impl LocalId {
    /// The id as an index into the local table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The id for index `i`, or `None` if it does not fit `u32`.
    #[must_use]
    pub fn from_index(i: usize) -> Option<Self> {
        u32::try_from(i).ok().map(Self)
    }
}

impl std::fmt::Debug for LocalId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "l{}", self.0)
    }
}

impl std::fmt::Display for LocalId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "l{}", self.0)
    }
}

/// Where an expression came from: the method whose bytecode produced it and the code
/// unit of the instruction. An expression a pass synthesised has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Provenance {
    /// The method of the instruction (for an inlined lambda body, the lambda's
    /// implementation method).
    pub method: MethodId,
    /// The instruction's code unit.
    pub at: CodeUnit,
}

impl std::fmt::Display for Provenance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "method {} @{:04x}", self.method, self.at.0)
    }
}

/// A typed expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Expr {
    /// What the expression is.
    pub kind: ExprKind,
    /// Its Java type.
    pub ty: JType,
    /// The instruction it came from, `None` when synthesised.
    pub prov: Option<Provenance>,
}

impl Expr {
    /// An expression with provenance.
    #[must_use]
    pub const fn new(kind: ExprKind, ty: JType, prov: Option<Provenance>) -> Self {
        Self { kind, ty, prov }
    }

    /// A synthesised expression (no provenance).
    #[must_use]
    pub const fn synth(kind: ExprKind, ty: JType) -> Self {
        Self {
            kind,
            ty,
            prov: None,
        }
    }

    /// A literal of type `ty`.
    #[must_use]
    pub const fn lit(lit: Literal, ty: JType) -> Self {
        Self::synth(ExprKind::Lit(lit), ty)
    }

    /// A read of a local.
    #[must_use]
    pub const fn local(id: LocalId, ty: JType) -> Self {
        Self::synth(ExprKind::Local(id), ty)
    }

    /// The same expression with provenance `prov`.
    #[must_use]
    pub const fn with_prov(mut self, prov: Option<Provenance>) -> Self {
        self.prov = prov;
        self
    }

    /// Whether the expression is a variable that can be assigned: a local, a field or an
    /// array element.
    #[must_use]
    pub const fn is_variable(&self) -> bool {
        matches!(
            self.kind,
            ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::ArrayIndex { .. }
        )
    }

    /// Whether the expression may stand alone as an expression statement in Java
    /// (JLS §14.8): an assignment, an increment or decrement, a method call or an instance
    /// creation.
    #[must_use]
    pub const fn is_statement_expression(&self) -> bool {
        match &self.kind {
            ExprKind::Assign { .. }
            | ExprKind::Call { .. }
            | ExprKind::SynthCall { .. }
            | ExprKind::ExternCall { .. }
            | ExprKind::New { .. } => true,
            ExprKind::Unary { op, .. } => op.is_increment(),
            _ => false,
        }
    }

    /// Calls `f` on each direct sub-expression, in evaluation order. Statements inside a
    /// block lambda are not visited.
    pub fn for_each_child(&self, mut f: impl FnMut(&Self)) {
        self.kind.for_each_child(&mut f);
    }

    /// Calls `f` on each direct sub-expression mutably, in evaluation order.
    pub fn for_each_child_mut(&mut self, mut f: impl FnMut(&mut Self)) {
        self.kind.for_each_child_mut(&mut f);
    }

    /// Calls `f` on each [`KBlock`] this expression holds directly (the arms and `else` of a
    /// `when`, the branches of an `if` expression, the body and catch clauses of a `try`
    /// expression, the block of `run` and of `remember`, a Kotlin lambda's body), in source
    /// order. [`for_each_child`](Self::for_each_child) does not enter them; a `try`
    /// expression's `finally` is [`ExprKind::stmt_lists`].
    pub fn for_each_block(&self, mut f: impl FnMut(&KBlock)) {
        self.kind.for_each_block(&mut f);
    }

    /// Calls `f` on each [`KBlock`] this expression holds directly, mutably.
    pub fn for_each_block_mut(&mut self, mut f: impl FnMut(&mut KBlock)) {
        self.kind.for_each_block_mut(&mut f);
    }

    /// Whether the expression is a variable for Kotlin: a [variable](Self::is_variable) or
    /// a property ([`ExprKind::PropertyRead`]).
    #[must_use]
    pub const fn is_kotlin_variable(&self) -> bool {
        self.is_variable()
            || matches!(
                self.kind,
                ExprKind::PropertyRead { .. } | ExprKind::BackingField
            )
    }
}

/// What an expression is (`docs/STRUCTURE.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExprKind {
    /// A constant.
    Lit(Literal),
    /// A local variable or parameter.
    Local(LocalId),
    /// `this`.
    This,
    /// `super`, only as the receiver of a call or field access.
    Super,
    /// `Outer.this`, the instance of a lexically enclosing class.
    OuterThis(TypeId),
    /// `T.super`, only as the receiver of a call or field access (JLS §15.11.2, §15.12.1):
    /// with `T` a lexically enclosing class, that class's instance viewed as an instance of
    /// its superclass, so that `Outer.super.m()` runs the superclass method non-virtually
    /// (javac compiles it to a synthetic accessor doing `invoke-super`, which the accessors
    /// pass folds back into this form); with `T` a direct superinterface of the class being
    /// printed, `T.super.m()` calls the interface's default method.
    OuterSuper(TypeId),
    /// A field read: `obj.f`, or a static field when `obj` is `None`. The printer writes a
    /// static field of another class as `Cls.f`; see the crate documentation for when it
    /// writes a field by its simple name.
    Field {
        /// The instance, `None` for a static field.
        obj: Option<Box<Expr>>,
        /// The field.
        field: FieldId,
    },
    /// `arr[idx]`.
    ArrayIndex {
        /// The array.
        arr: Box<Expr>,
        /// The index.
        idx: Box<Expr>,
    },
    /// `arr.length`.
    ArrayLength(Box<Expr>),
    /// A method call. A static call has no receiver; an `invoke-super` has [`ExprKind::Super`]
    /// or [`ExprKind::OuterSuper`] as its receiver, and only it has one ([`verify`] checks
    /// both, `invoke-direct` of a private method through `super` excepted). With
    /// [`ExprKind::Super`] it prints as `Iface.super.m(..)` when the target's class is a
    /// direct superinterface of the class being printed.
    ///
    /// [`verify`]: crate::verify()
    Call {
        /// The receiver, `None` for a static call.
        recv: Option<Box<Expr>>,
        /// The called method. A [`InvokeTarget::CallSite`] target has no Java form (raw); an
        /// [`InvokeTarget::Extern`] target never reaches the AST (structure turns such a
        /// call into an [`ExprKind::ExternCall`]), and [`verify`](crate::verify()) rejects it.
        target: InvokeTarget,
        /// How it is invoked.
        kind: InvokeKind,
        /// Explicit type arguments (`this.<T>m()`), usually empty.
        type_args: Vec<JType>,
        /// The arguments, without the receiver.
        args: Vec<Expr>,
    },
    /// A call of a method a pass synthesised ([`SynthMethodAst`](crate::SynthMethodAst)),
    /// which has no id: named by the class that declares it and its name. A static call has
    /// no receiver and prints `name(..)` inside that class, `Cls.name(..)` elsewhere.
    SynthCall {
        /// The class that declares the method.
        class: TypeId,
        /// The method's name.
        name: Box<str>,
        /// The receiver, `None` for a static call.
        recv: Option<Box<Expr>>,
        /// Explicit type arguments, usually empty.
        type_args: Vec<JType>,
        /// The arguments.
        args: Vec<Expr>,
    },
    /// A call of a framework method that has no `MethodId` (`docs/DEOBF.md` §2.2), named
    /// by the class the call prints against, its name and its descriptor: the deobfuscation
    /// stage's [`InvokeTarget::Extern`]. It prints like a [`Call`](Self::Call) whose target
    /// the class set declares, and the alias table never renames it. A static call has no
    /// receiver; an `invoke-super` has [`ExprKind::Super`] or [`ExprKind::OuterSuper`] as
    /// its receiver, as for a `Call`.
    ExternCall {
        /// The class the call names (the method resolves from it over the class set).
        class: TypeId,
        /// The method's name.
        name: Box<str>,
        /// The method's descriptor, such as `(I)Ljava/lang/String;`.
        descriptor: Box<str>,
        /// How it is invoked.
        kind: InvokeKind,
        /// The receiver, `None` for a static call.
        recv: Option<Box<Expr>>,
        /// The arguments, without the receiver.
        args: Vec<Expr>,
        /// Explicit type arguments, usually empty.
        type_args: Vec<JType>,
    },
    /// A read of a framework static field that has no `FieldId` (`docs/DEOBF.md` §2.2),
    /// named by the class the read prints against, its name and its descriptor: the
    /// deobfuscation stage's [`FieldTarget::Extern`](dexrs_ir::FieldTarget::Extern). It
    /// prints like a static [`Field`](Self::Field) of another class, `Cls.name`, and the
    /// alias table never renames it.
    ExternField {
        /// The class the read names (the field resolves from it over the class set).
        class: TypeId,
        /// The field's name.
        name: Box<str>,
        /// The field's type descriptor, such as `Ljava/math/MathContext;`.
        descriptor: Box<str>,
    },
    /// `new T(args)`, `outer.new Inner(args)` or an anonymous class `new T(args) { .. }`.
    New {
        /// The enclosing instance of an inner class, written `outer.new Inner(..)`.
        outer: Option<Box<Expr>>,
        /// The class created; for an anonymous class, the superclass or interface written
        /// after `new`.
        ty: JType,
        /// The constructor called, when known (needed for overload decisions).
        ctor: Option<MethodId>,
        /// The arguments.
        args: Vec<Expr>,
        /// The anonymous class whose body prints after the arguments.
        body: Option<ClassId>,
    },
    /// `new E[d1][d2][]...` or `new E[]...{init}`.
    NewArray {
        /// The array type created (`int[][]` for `new int[n][]`).
        ty: JType,
        /// The given dimension lengths, outermost first; empty when `init` is present.
        dims: Vec<Expr>,
        /// The initialiser elements; an element of array type may be an
        /// [`ExprKind::ArrayLit`], printed as a nested `{..}`.
        init: Option<Vec<Expr>>,
    },
    /// An array initialiser `{a, b}`. It prints bare as the initialiser of a declaration or
    /// as an element of another initialiser, and as `new T[]{a, b}` (its type taken from
    /// the expression's type) anywhere else.
    ArrayLit(Vec<Expr>),
    /// A unary operation.
    Unary {
        /// The operator.
        op: JUnOp,
        /// The operand (a variable for the increment and decrement operators).
        e: Box<Expr>,
    },
    /// A binary operation.
    Binary {
        /// The operator.
        op: JBinOp,
        /// The left operand.
        l: Box<Expr>,
        /// The right operand.
        r: Box<Expr>,
    },
    /// `target = value`, or `target op= value` with an operator.
    Assign {
        /// The variable assigned.
        target: Box<Expr>,
        /// The compound operator, `None` for plain assignment.
        op: Option<JBinOp>,
        /// The value.
        value: Box<Expr>,
    },
    /// `c ? t : e`.
    Cond {
        /// The condition.
        c: Box<Expr>,
        /// The value when true.
        t: Box<Expr>,
        /// The value when false.
        e: Box<Expr>,
    },
    /// `(ty) e`.
    Cast {
        /// The target type (an intersection for a lambda with marker interfaces).
        ty: JType,
        /// The operand.
        e: Box<Expr>,
    },
    /// `e instanceof ty`.
    InstanceOf {
        /// The operand.
        e: Box<Expr>,
        /// The type tested (printed raw).
        ty: JType,
    },
    /// A lambda expression. Its parameters and the locals of a block body are entries of the
    /// enclosing method's local table.
    Lambda {
        /// The parameters.
        params: Vec<LocalId>,
        /// Whether the parameters print with their types, `(String s) -> ..`, rather than
        /// inferred, `s -> ..`.
        typed_params: bool,
        /// The body.
        body: LambdaBody,
        /// What the lambda was folded from (`docs/KOTLIN.md` §8), for the verifier's Java
        /// lowering; the Java printer ignores it.
        origin: LambdaOrigin,
    },
    /// A method reference `Q::m`, `Q::new` or `T[]::new`.
    MethodRef {
        /// What precedes `::`.
        qualifier: JRefQualifier,
        /// The method referred to: a constructor prints `::new`; `None` is an array
        /// constructor (`int[]::new`, with an array type qualifier).
        method: Option<MethodId>,
        /// Explicit type arguments (`List::<String>of`).
        type_args: Vec<JType>,
    },
    /// `T.class`.
    ClassLit(JType),
    /// Raw, no Java form: an `invoke-custom` call site with its arguments.
    CallSite {
        /// The call site.
        site: CallSiteId,
        /// The dynamic arguments.
        args: Vec<Expr>,
    },
    /// Raw, no Java form: a `const-method-handle`.
    MethodHandleConst(MethodHandleId),
    /// Raw, no Java form: a `const-method-type`.
    MethodTypeConst(ProtoId),
    /// Kotlin: `recv?.call`, where `call` is a [`Call`](Self::Call), [`KCall`](Self::KCall),
    /// [`ExternCall`](Self::ExternCall), [`Field`](Self::Field) or
    /// [`PropertyRead`](Self::PropertyRead) whose own receiver slot is empty: `recv` fills
    /// it. No Java form.
    SafeCall {
        /// The receiver, evaluated once and tested for `null`.
        recv: Box<Expr>,
        /// The access, with an empty receiver slot.
        call: Box<Expr>,
    },
    /// Kotlin: `value ?: default`. No Java form.
    Elvis {
        /// The value.
        value: Box<Expr>,
        /// What runs when it is `null`.
        default: Box<ElvisDefault>,
    },
    /// Kotlin: `e!!`. No Java form.
    NotNull(Box<Expr>),
    /// Kotlin: a string template `"a${b}c"`. No Java form.
    StringTemplate(Vec<TemplatePart>),
    /// Kotlin: `when`. No Java form.
    When(Box<WhenExpr>),
    /// Kotlin: `if (cond) then else else_` as an expression. No Java form.
    IfExpr {
        /// The condition.
        cond: Box<Expr>,
        /// The branch when true.
        then: Box<KBlock>,
        /// The branch when false.
        else_: Box<KBlock>,
    },
    /// Kotlin: `try { .. } catch (..) { .. } finally { .. }` as an expression. No Java form.
    TryExpr {
        /// The protected block.
        body: Box<KBlock>,
        /// The catch clauses, in handler order.
        catches: Vec<KCatch>,
        /// The `finally` block.
        finally: Option<Vec<Stmt>>,
    },
    /// Kotlin: `run { stmts; value }`. No Java form.
    Run(Box<KBlock>),
    /// Kotlin: `from..to`, `from..<to`, `from downTo to`, with an optional `step`. No Java
    /// form.
    Range {
        /// The start.
        from: Box<Expr>,
        /// The end.
        to: Box<Expr>,
        /// The kind.
        kind: RangeKind,
        /// The step.
        step: Option<Box<Expr>>,
    },
    /// Kotlin: `e in range` or `e !in range`. No Java form.
    In {
        /// The value.
        e: Box<Expr>,
        /// The range or collection.
        range: Box<Expr>,
        /// Whether it is `!in`.
        negated: bool,
    },
    /// Kotlin: `e as? T`. No Java form.
    SafeCast {
        /// The operand.
        e: Box<Expr>,
        /// The type.
        ty: Box<KType>,
    },
    /// Kotlin: a call in its Kotlin form (named arguments, defaults, suspend and composable
    /// calls). No Java form.
    KCall(Box<KCall>),
    /// Kotlin: a lambda literal. No Java form.
    KLambda(Box<KLambda>),
    /// Kotlin: a callable reference `X::f`, `x::f`, `::X`, `X::p`. No Java form.
    CallableRef {
        /// The bound receiver, `None` for an unbound or static reference.
        recv: Option<Box<Expr>>,
        /// What it refers to.
        target: RefTarget,
        /// The reference class folded (`docs/KOTLIN.md` §4.3).
        origin: Option<ClassId>,
    },
    /// Kotlin: a property read `recv.p` (a write is an [`Assign`](Self::Assign) to it). No
    /// Java form.
    PropertyRead {
        /// The receiver, `None` for a top-level property or one of `this`'s class printed
        /// unqualified.
        recv: Option<Box<Expr>>,
        /// The property.
        prop: PropRef,
    },
    /// Kotlin: the object `X` for `X.INSTANCE`, `Outer.Companion` for `Outer.Companion`. No
    /// Java form.
    ObjectRef(TypeId),
    /// Kotlin: `coroutineContext` (`docs/KOTLIN.md` §4.2 (E7)). No Java form.
    CoroutineContext,
    /// Kotlin Compose: `remember(keys) { calc }` (`docs/KOTLIN.md` §4.4, §11 D10). No Java
    /// form.
    Remember {
        /// The keys.
        keys: Vec<Expr>,
        /// The calculation.
        calc: Box<KBlock>,
    },
    /// Kotlin: structural equality `l == r`, or `l != r` when `negated` (`Intrinsics.areEqual`,
    /// `docs/KOTLIN.md` §4.8). Its type is `boolean`. No Java form.
    StructEq {
        /// The left operand.
        l: Box<Expr>,
        /// The right operand.
        r: Box<Expr>,
        /// Whether it is `!=`.
        negated: bool,
    },
    /// Kotlin: the non-null cast `e as T` (`checkNotNull(e, "null cannot be cast to non-null
    /// type T")` followed by a `check-cast`, §4.8), printed with `T` non-null. No Java form.
    NotNullCast {
        /// The target type, a reference type.
        ty: JType,
        /// The operand.
        e: Box<Expr>,
    },
    /// Kotlin: a constructor call in its Kotlin form, with named arguments and omitted
    /// defaults (§4.5). No Java form.
    KNew(Box<KNew>),
    /// Kotlin: `field`, the backing field inside its property's own custom accessor. No Java
    /// form.
    BackingField,
    /// Kotlin: `recv::p.isInitialized` for a `lateinit` property, `::p.isInitialized` with no
    /// receiver (a top-level property). Its type is `boolean`. No Java form.
    IsInitialized {
        /// The receiver, `None` for a top-level property.
        recv: Option<Box<Expr>>,
        /// The property.
        prop: PropRef,
    },
    /// Kotlin: the delegate of a local delegated property. Only the initialiser of a
    /// [`Stmt::Declare`] holds it, which then prints `val x: T by e`. No Java form.
    LocalDelegate(Box<Expr>),
    /// Kotlin: spread argument `*e` in a vararg call (`docs/KOTLIN.md` §3.3). No Java form.
    Spread(Box<Expr>),
    /// Kotlin Compose: `local.current`, folding `composer.consume(local)` inside a
    /// `@Composable` context (`docs/KOTLIN.md` §4.4). No Java form.
    ComposeConsume {
        /// The `CompositionLocal` expression.
        local: Box<Expr>,
        /// The `Composer.consume(CompositionLocal)Object` method.
        consume: MethodId,
        /// How `consume` is invoked (`Interface` on `Composer`, `Virtual` on `ComposerImpl`).
        kind: InvokeKind,
    },
}

impl ExprKind {
    /// The name of a raw node with no Java form, used in the fallback reason
    /// `no Java form: <node>`; `None` for every node Java can express.
    ///
    /// An `invoke-super` whose receiver is another object than `this` (Kotlin's
    /// `DefaultImpls` bridges call it from a static method on a parameter) has
    /// no Java form: `super.m()` always calls on `this`. One whose receiver is
    /// `this` or `Outer.this` instead of `super` is a malformed tree, which
    /// `verify` reports as such.
    #[must_use]
    pub fn raw_name(&self) -> Option<&'static str> {
        match self {
            Self::CallSite { .. }
            | Self::Call {
                target: InvokeTarget::CallSite(_),
                ..
            }
            | Self::Call {
                kind: InvokeKind::Custom,
                ..
            }
            | Self::ExternCall {
                kind: InvokeKind::Custom | InvokeKind::Polymorphic,
                ..
            } => Some("invoke-custom"),
            Self::Call {
                kind: InvokeKind::Super,
                recv: Some(r),
                ..
            }
            | Self::ExternCall {
                kind: InvokeKind::Super,
                recv: Some(r),
                ..
            } if !matches!(
                r.kind,
                Self::Super | Self::OuterSuper(_) | Self::This | Self::OuterThis(_)
            ) =>
            {
                Some("invoke-super on another object")
            }
            Self::MethodHandleConst(_) => Some("const-method-handle"),
            Self::MethodTypeConst(_) => Some("const-method-type"),
            _ => self.kotlin_name(),
        }
    }

    /// The name of a Kotlin node (`kotlin: <node>`), the raw name it has for Java; `None` for
    /// every node of the Java vocabulary.
    #[must_use]
    pub const fn kotlin_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::SafeCall { .. } => "kotlin: safe call",
            Self::Elvis { .. } => "kotlin: elvis",
            Self::NotNull(_) => "kotlin: not-null assertion",
            Self::StringTemplate(_) => "kotlin: string template",
            Self::When(_) => "kotlin: when",
            Self::IfExpr { .. } => "kotlin: if expression",
            Self::TryExpr { .. } => "kotlin: try expression",
            Self::Run(_) => "kotlin: run",
            Self::Range { .. } => "kotlin: range",
            Self::In { .. } => "kotlin: in",
            Self::SafeCast { .. } => "kotlin: safe cast",
            Self::KCall(_) => "kotlin: call",
            Self::KLambda(_) => "kotlin: lambda",
            Self::CallableRef { .. } => "kotlin: callable reference",
            Self::PropertyRead { .. } => "kotlin: property",
            Self::ObjectRef(_) => "kotlin: object",
            Self::CoroutineContext => "kotlin: coroutine context",
            Self::Remember { .. } => "kotlin: remember",
            Self::StructEq { .. } => "kotlin: structural equality",
            Self::NotNullCast { .. } => "kotlin: non-null cast",
            Self::KNew(_) => "kotlin: constructor call",
            Self::BackingField => "kotlin: backing field",
            Self::IsInitialized { .. } => "kotlin: isInitialized",
            Self::LocalDelegate(_) => "kotlin: local delegate",
            Self::Spread(_) => "kotlin: spread",
            Self::ComposeConsume { .. } => "kotlin: compose consume",
            _ => return None,
        })
    }

    /// The raw name of a node with neither a Java nor a Kotlin form, for the Kotlin check
    /// ([`verify_kotlin`](crate::verify_kotlin)): an `invoke-custom` call site, a method
    /// handle or method type constant, and an `invoke-super` on another object than
    /// `this`. `None` for every other node.
    #[must_use]
    pub fn kotlin_raw_name(&self) -> Option<&'static str> {
        if self.kotlin_name().is_some() {
            return None;
        }
        self.raw_name()
    }

    fn for_each_child(&self, f: &mut impl FnMut(&Expr)) {
        match self {
            Self::Lit(_)
            | Self::Local(_)
            | Self::This
            | Self::Super
            | Self::OuterThis(_)
            | Self::OuterSuper(_)
            | Self::ClassLit(_)
            | Self::ExternField { .. }
            | Self::MethodHandleConst(_)
            | Self::MethodTypeConst(_)
            | Self::TryExpr { .. }
            | Self::Run(_)
            | Self::KLambda(_)
            | Self::ObjectRef(_)
            | Self::CoroutineContext
            | Self::BackingField => {}
            Self::Field { obj, .. } => {
                if let Some(o) = obj {
                    f(o);
                }
            }
            Self::ArrayIndex { arr, idx } => {
                f(arr);
                f(idx);
            }
            Self::ArrayLength(a) => f(a),
            Self::Call { recv, args, .. }
            | Self::SynthCall { recv, args, .. }
            | Self::ExternCall { recv, args, .. } => {
                if let Some(r) = recv {
                    f(r);
                }
                args.iter().for_each(f);
            }
            Self::New { outer, args, .. } => {
                if let Some(o) = outer {
                    f(o);
                }
                args.iter().for_each(f);
            }
            Self::NewArray { dims, init, .. } => {
                dims.iter().for_each(&mut *f);
                if let Some(init) = init {
                    init.iter().for_each(f);
                }
            }
            Self::ArrayLit(elems) | Self::CallSite { args: elems, .. } => elems.iter().for_each(f),
            Self::Unary { e, .. }
            | Self::Cast { e, .. }
            | Self::InstanceOf { e, .. }
            | Self::NotNull(e)
            | Self::SafeCast { e, .. }
            | Self::NotNullCast { e, .. }
            | Self::LocalDelegate(e)
            | Self::Spread(e)
            | Self::ComposeConsume { local: e, .. } => f(e),
            Self::Binary { l, r, .. } | Self::StructEq { l, r, .. } => {
                f(l);
                f(r);
            }
            Self::Assign { target, value, .. } => {
                f(target);
                f(value);
            }
            Self::Cond { c, t, e } => {
                f(c);
                f(t);
                f(e);
            }
            Self::Lambda { body, .. } => {
                if let LambdaBody::Expr(e) = body {
                    f(e);
                }
            }
            Self::MethodRef { qualifier, .. } => {
                if let JRefQualifier::Expr(e) = qualifier {
                    f(e);
                }
            }
            Self::SafeCall { recv, call } => {
                f(recv);
                f(call);
            }
            Self::Elvis { value, default } => {
                f(value);
                match &**default {
                    ElvisDefault::Expr(e)
                    | ElvisDefault::Throw(e)
                    | ElvisDefault::Return(Some(e)) => {
                        f(e);
                    }
                    ElvisDefault::Return(None)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {}
                }
            }
            Self::StringTemplate(parts) => {
                for p in parts {
                    if let TemplatePart::Expr(e) = p {
                        f(e);
                    }
                }
            }
            Self::When(w) => {
                if let Some(s) = &w.subject {
                    f(&s.e);
                }
                for arm in &w.arms {
                    for c in &arm.conds {
                        match c {
                            WhenCond::Value(e) | WhenCond::In { range: e, .. } => f(e),
                            WhenCond::Null | WhenCond::Is { .. } => {}
                        }
                    }
                }
            }
            Self::IfExpr { cond, .. } => f(cond),
            Self::Range { from, to, step, .. } => {
                f(from);
                f(to);
                if let Some(s) = step {
                    f(s);
                }
            }
            Self::In { e, range, .. } => {
                f(e);
                f(range);
            }
            Self::KCall(c) => {
                if let Some(r) = &c.recv {
                    f(r);
                }
                for a in &c.args {
                    f(&a.value);
                }
            }
            Self::CallableRef { recv, .. }
            | Self::PropertyRead { recv, .. }
            | Self::IsInitialized { recv, .. } => {
                if let Some(r) = recv {
                    f(r);
                }
            }
            Self::Remember { keys, .. } => keys.iter().for_each(f),
            Self::KNew(n) => {
                if let Some(o) = &n.outer {
                    f(o);
                }
                for a in &n.args {
                    f(&a.value);
                }
            }
        }
    }

    fn for_each_child_mut(&mut self, f: &mut impl FnMut(&mut Expr)) {
        match self {
            Self::Lit(_)
            | Self::Local(_)
            | Self::This
            | Self::Super
            | Self::OuterThis(_)
            | Self::OuterSuper(_)
            | Self::ClassLit(_)
            | Self::ExternField { .. }
            | Self::MethodHandleConst(_)
            | Self::MethodTypeConst(_)
            | Self::TryExpr { .. }
            | Self::Run(_)
            | Self::KLambda(_)
            | Self::ObjectRef(_)
            | Self::CoroutineContext
            | Self::BackingField => {}
            Self::Field { obj, .. } => {
                if let Some(o) = obj {
                    f(o);
                }
            }
            Self::ArrayIndex { arr, idx } => {
                f(arr);
                f(idx);
            }
            Self::ArrayLength(a) => f(a),
            Self::Call { recv, args, .. }
            | Self::SynthCall { recv, args, .. }
            | Self::ExternCall { recv, args, .. } => {
                if let Some(r) = recv {
                    f(r);
                }
                args.iter_mut().for_each(f);
            }
            Self::New { outer, args, .. } => {
                if let Some(o) = outer {
                    f(o);
                }
                args.iter_mut().for_each(f);
            }
            Self::NewArray { dims, init, .. } => {
                dims.iter_mut().for_each(&mut *f);
                if let Some(init) = init {
                    init.iter_mut().for_each(f);
                }
            }
            Self::ArrayLit(elems) | Self::CallSite { args: elems, .. } => {
                elems.iter_mut().for_each(f);
            }
            Self::Unary { e, .. }
            | Self::Cast { e, .. }
            | Self::InstanceOf { e, .. }
            | Self::NotNull(e)
            | Self::SafeCast { e, .. }
            | Self::NotNullCast { e, .. }
            | Self::LocalDelegate(e)
            | Self::Spread(e)
            | Self::ComposeConsume { local: e, .. } => f(e),
            Self::Binary { l, r, .. } | Self::StructEq { l, r, .. } => {
                f(l);
                f(r);
            }
            Self::Assign { target, value, .. } => {
                f(target);
                f(value);
            }
            Self::Cond { c, t, e } => {
                f(c);
                f(t);
                f(e);
            }
            Self::Lambda { body, .. } => {
                if let LambdaBody::Expr(e) = body {
                    f(e);
                }
            }
            Self::MethodRef { qualifier, .. } => {
                if let JRefQualifier::Expr(e) = qualifier {
                    f(e);
                }
            }
            Self::SafeCall { recv, call } => {
                f(recv);
                f(call);
            }
            Self::Elvis { value, default } => {
                f(value);
                match &mut **default {
                    ElvisDefault::Expr(e)
                    | ElvisDefault::Throw(e)
                    | ElvisDefault::Return(Some(e)) => {
                        f(e);
                    }
                    ElvisDefault::Return(None)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {}
                }
            }
            Self::StringTemplate(parts) => {
                for p in parts {
                    if let TemplatePart::Expr(e) = p {
                        f(e);
                    }
                }
            }
            Self::When(w) => {
                if let Some(s) = &mut w.subject {
                    f(&mut s.e);
                }
                for arm in &mut w.arms {
                    for c in &mut arm.conds {
                        match c {
                            WhenCond::Value(e) | WhenCond::In { range: e, .. } => f(e),
                            WhenCond::Null | WhenCond::Is { .. } => {}
                        }
                    }
                }
            }
            Self::IfExpr { cond, .. } => f(cond),
            Self::Range { from, to, step, .. } => {
                f(from);
                f(to);
                if let Some(s) = step {
                    f(s);
                }
            }
            Self::In { e, range, .. } => {
                f(e);
                f(range);
            }
            Self::KCall(c) => {
                if let Some(r) = &mut c.recv {
                    f(r);
                }
                for a in &mut c.args {
                    f(&mut a.value);
                }
            }
            Self::CallableRef { recv, .. }
            | Self::PropertyRead { recv, .. }
            | Self::IsInitialized { recv, .. } => {
                if let Some(r) = recv {
                    f(r);
                }
            }
            Self::Remember { keys, .. } => keys.iter_mut().for_each(f),
            Self::KNew(n) => {
                if let Some(o) = &mut n.outer {
                    f(o);
                }
                for a in &mut n.args {
                    f(&mut a.value);
                }
            }
        }
    }

    fn for_each_block(&self, f: &mut impl FnMut(&KBlock)) {
        match self {
            Self::When(w) => {
                for arm in &w.arms {
                    f(&arm.body);
                }
                if let Some(e) = &w.else_ {
                    f(e);
                }
            }
            Self::IfExpr { then, else_, .. } => {
                f(then);
                f(else_);
            }
            Self::TryExpr { body, catches, .. } => {
                f(body);
                for c in catches {
                    f(&c.body);
                }
            }
            Self::Run(b) | Self::Remember { calc: b, .. } => f(b),
            Self::KLambda(l) => f(&l.body),
            _ => {}
        }
    }

    fn for_each_block_mut(&mut self, f: &mut impl FnMut(&mut KBlock)) {
        match self {
            Self::When(w) => {
                for arm in &mut w.arms {
                    f(&mut arm.body);
                }
                if let Some(e) = &mut w.else_ {
                    f(e);
                }
            }
            Self::IfExpr { then, else_, .. } => {
                f(then);
                f(else_);
            }
            Self::TryExpr { body, catches, .. } => {
                f(body);
                for c in catches {
                    f(&mut c.body);
                }
            }
            Self::Run(b) | Self::Remember { calc: b, .. } => f(b),
            Self::KLambda(l) => f(&mut l.body),
            _ => {}
        }
    }

    /// The statement lists held directly by this expression outside its
    /// [`KBlock`]s: a `try` expression's `finally`.
    pub fn stmt_lists(&self) -> impl Iterator<Item = &[Stmt]> {
        let finally = match self {
            Self::TryExpr {
                finally: Some(f), ..
            } => Some(f.as_slice()),
            _ => None,
        };
        finally.into_iter()
    }
}

/// The body of a lambda expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LambdaBody {
    /// An expression body, `x -> x + 1`.
    Expr(Box<Expr>),
    /// A block body, `x -> { .. }`.
    Block(Vec<Stmt>),
}

/// What precedes `::` in a method reference.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JRefQualifier {
    /// A type: `String::valueOf`, `ArrayList::new`, `int[]::new`, or an unbound receiver
    /// `String::length`.
    Type(JType),
    /// A bound receiver expression: `this::m`, `s::equals`.
    Expr(Box<Expr>),
    /// `super::m`.
    Super,
    /// `Iface.super::m`, a default method of a direct superinterface.
    IfaceSuper(TypeId),
}

/// A unary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JUnOp {
    /// `-x`.
    Neg,
    /// `+x`.
    Plus,
    /// `!x`.
    Not,
    /// `~x`.
    BitNot,
    /// `++x`.
    PreInc,
    /// `--x`.
    PreDec,
    /// `x++`.
    PostInc,
    /// `x--`.
    PostDec,
}

impl JUnOp {
    /// The operator's token.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Neg => "-",
            Self::Plus => "+",
            Self::Not => "!",
            Self::BitNot => "~",
            Self::PreInc | Self::PostInc => "++",
            Self::PreDec | Self::PostDec => "--",
        }
    }

    /// Whether the operator is written after its operand.
    #[must_use]
    pub const fn is_postfix(self) -> bool {
        matches!(self, Self::PostInc | Self::PostDec)
    }

    /// Whether the operator increments or decrements a variable.
    #[must_use]
    pub const fn is_increment(self) -> bool {
        matches!(
            self,
            Self::PreInc | Self::PreDec | Self::PostInc | Self::PostDec
        )
    }
}

/// A binary operator. `And`, `Or` and `Xor` are `&`, `|` and `^` on integers and on
/// booleans; `CondAnd` and `CondOr` are `&&` and `||`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JBinOp {
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `%`.
    Rem,
    /// `+`, also string concatenation.
    Add,
    /// `-`.
    Sub,
    /// `<<`.
    Shl,
    /// `>>`.
    Shr,
    /// `>>>`.
    Ushr,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `&`.
    And,
    /// `^`.
    Xor,
    /// `|`.
    Or,
    /// `&&`.
    CondAnd,
    /// `||`.
    CondOr,
}

impl JBinOp {
    /// The operator's token.
    #[must_use]
    pub const fn token(self) -> &'static str {
        match self {
            Self::Mul => "*",
            Self::Div => "/",
            Self::Rem => "%",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Shl => "<<",
            Self::Shr => ">>",
            Self::Ushr => ">>>",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "==",
            Self::Ne => "!=",
            Self::And => "&",
            Self::Xor => "^",
            Self::Or => "|",
            Self::CondAnd => "&&",
            Self::CondOr => "||",
        }
    }

    /// Java's precedence level, higher binding tighter: multiplicative 13 down to `||` 4.
    #[must_use]
    pub const fn precedence(self) -> u8 {
        match self {
            Self::Mul | Self::Div | Self::Rem => 13,
            Self::Add | Self::Sub => 12,
            Self::Shl | Self::Shr | Self::Ushr => 11,
            Self::Lt | Self::Le | Self::Gt | Self::Ge => 10,
            Self::Eq | Self::Ne => 9,
            Self::And => 8,
            Self::Xor => 7,
            Self::Or => 6,
            Self::CondAnd => 5,
            Self::CondOr => 4,
        }
    }

    /// Whether the operator may be the operator of a compound assignment (`+=` and so on).
    #[must_use]
    pub const fn is_compound_assignable(self) -> bool {
        matches!(
            self,
            Self::Mul
                | Self::Div
                | Self::Rem
                | Self::Add
                | Self::Sub
                | Self::Shl
                | Self::Shr
                | Self::Ushr
                | Self::And
                | Self::Xor
                | Self::Or
        )
    }

    /// Whether the operator is a comparison (`<`, `<=`, `>`, `>=`, `==`, `!=`).
    #[must_use]
    pub const fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Lt | Self::Le | Self::Gt | Self::Ge | Self::Eq | Self::Ne
        )
    }

    /// Whether the operator is a shift.
    #[must_use]
    pub const fn is_shift(self) -> bool {
        matches!(self, Self::Shl | Self::Shr | Self::Ushr)
    }

    /// Whether the operator is arithmetic (`*`, `/`, `%`, `+`, `-`).
    #[must_use]
    pub const fn is_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Mul | Self::Div | Self::Rem | Self::Add | Self::Sub
        )
    }

    /// Whether the operator is `&`, `^` or `|`.
    #[must_use]
    pub const fn is_bitwise(self) -> bool {
        matches!(self, Self::And | Self::Xor | Self::Or)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_expressions() {
        let x = Expr::local(LocalId(0), JType::INT);
        assert!(x.is_variable());
        assert!(!x.is_statement_expression());
        let inc = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(x.clone()),
            },
            JType::INT,
        );
        assert!(inc.is_statement_expression());
        let neg = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::Neg,
                e: Box::new(x),
            },
            JType::INT,
        );
        assert!(!neg.is_statement_expression());
    }

    #[test]
    fn children_in_evaluation_order() {
        let a = Expr::local(LocalId(1), JType::INT);
        let b = Expr::local(LocalId(2), JType::INT);
        let c = Expr::local(LocalId(3), JType::BOOLEAN);
        let e = Expr::synth(
            ExprKind::Cond {
                c: Box::new(c),
                t: Box::new(a),
                e: Box::new(b),
            },
            JType::INT,
        );
        let mut seen = Vec::new();
        e.for_each_child(|x| {
            if let ExprKind::Local(l) = x.kind {
                seen.push(l.0);
            }
        });
        assert_eq!(seen, [3, 1, 2]);
    }
}
