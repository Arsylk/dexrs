//! Statements, method bodies and their local tables.

use dexrs_ir::ValueId;
use dexrs_model::{ClassId, FieldId, MethodId, StringId};

use crate::expr::{Expr, LocalId};
use crate::kotlin::KLocal;
use crate::literal::Literal;
use crate::ty::JType;

/// A statement label, unique within a method. The printer names it `label<n>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelId(pub u32);

impl std::fmt::Display for LabelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "label{}", self.0)
    }
}

/// A method body: its statements and the method's local table.
///
/// The table holds every local of the method, its parameters, the parameters and locals
/// of the lambdas inlined into it, and the variables it captures from an enclosing
/// method; [`LocalId`] indexes it. Nested statement lists (`if` arms, loop bodies, case
/// groups, ...) are plain `Vec<Stmt>` sharing this table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Body {
    /// The statements.
    pub stmts: Vec<Stmt>,
    /// The local table.
    pub locals: Vec<LocalDecl>,
}

impl Body {
    /// An empty body with an empty local table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stmts: Vec::new(),
            locals: Vec::new(),
        }
    }

    /// The declaration of `id`, `None` outside the table.
    #[must_use]
    pub fn local(&self, id: LocalId) -> Option<&LocalDecl> {
        self.locals.get(id.index())
    }

    /// The declaration of `id` mutably.
    pub fn local_mut(&mut self, id: LocalId) -> Option<&mut LocalDecl> {
        self.locals.get_mut(id.index())
    }

    /// Appends `decl` to the table and returns its id (`None` past `u32::MAX` entries).
    pub fn add_local(&mut self, decl: LocalDecl) -> Option<LocalId> {
        let id = LocalId::from_index(self.locals.len())?;
        self.locals.push(decl);
        Some(id)
    }
}

/// Where the name hint of a local comes from (`docs/PLUGINS.md` §4.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NameHint {
    /// A name assigned explicitly by the user (persistent rename edit). Outranks every
    /// program, metadata, and plugin hint ([`source_rank`](Self::source_rank) == `0`).
    User(Box<str>),
    /// A name of the program: debug info, `MethodParameters`, or one an idiom carried over.
    /// The printer takes it when it is a Java identifier and not a restricted identifier.
    Dex(StringId),
    /// A name a local name provider proposed. The printer takes it before deriving one
    /// from the type, under the same condition; uniqueness, field shadowing and the
    /// avoidance of type and root-package names apply to it as to any base.
    Proposed(Box<str>),
    /// A name from Kotlin metadata (a parameter's name; `docs/KOTLIN.md` §2.4, source 2).
    Metadata(Box<str>),
    /// A name from a continuation's `@DebugMetadata` (§2.4, source 4).
    DebugMetadata(Box<str>),
    /// A name from an intrinsic's argument (`checkNotNullParameter(x, "name")`; §2.4,
    /// source 5).
    Intrinsic(Box<str>),
    /// A name from a generated `toString` (`"Point(x=" + x`; §2.4, source 6).
    ToString(Box<str>),
}

impl NameHint {
    /// The program's string of a [`Dex`](Self::Dex) hint, `None` for every other source.
    #[must_use]
    pub const fn dex(&self) -> Option<StringId> {
        match self {
            Self::Dex(s) => Some(*s),
            _ => None,
        }
    }

    /// The name of a hint that carries its text (every source but [`Dex`](Self::Dex)).
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Dex(_) => None,
            Self::User(s)
            | Self::Proposed(s)
            | Self::Metadata(s)
            | Self::DebugMetadata(s)
            | Self::Intrinsic(s)
            | Self::ToString(s) => Some(s),
        }
    }

    /// The hint's source number in `docs/KOTLIN.md` §2.4 (lower wins): user 0, metadata 2,
    /// the program (debug info, `MethodParameters`) 3, `@DebugMetadata` 4, an intrinsic's
    /// argument 5, a generated `toString` 6, a provider's proposal 7.
    #[must_use]
    pub const fn source_rank(&self) -> u8 {
        match self {
            Self::User(_) => 0,
            Self::Metadata(_) => 2,
            Self::Dex(_) => 3,
            Self::DebugMetadata(_) => 4,
            Self::Intrinsic(_) => 5,
            Self::ToString(_) => 6,
            Self::Proposed(_) => 7,
        }
    }
}

/// One entry of a local table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalDecl {
    /// The name the source used (debug info, `MethodParameters`) or a provider proposed,
    /// if any; the printer derives one from the type otherwise.
    pub name_hint: Option<NameHint>,
    /// The declared type.
    pub ty: JType,
    /// The SSA values the variable holds, in the IR of [`origin`](Self::origin) when it is
    /// set, else of the method whose table this is.
    pub values: Vec<ValueId>,
    /// Whether it prints `final`.
    pub is_final: bool,
    /// Whether it is a variable of this code, a parameter, or a capture.
    pub role: LocalRole,
    /// The method whose IR [`values`](Self::values) index, set by an idiom that moves the
    /// local from another method's body into this one (the lambda inliner); `None` for the
    /// method's own locals (`docs/PLUGINS.md` §4.3).
    pub origin: Option<MethodId>,
    /// Its Kotlin facts (type, nullability, whether its type prints), set by Kotlin
    /// legalise in a Kotlin unit (`docs/KOTLIN.md` §5.3, §8); `None` elsewhere, and the
    /// Java printer ignores it.
    pub kotlin: Option<KLocal>,
}

impl LocalDecl {
    /// A variable of this code, declared by a statement, of type `ty`.
    #[must_use]
    pub const fn var(ty: JType) -> Self {
        Self {
            name_hint: None,
            ty,
            values: Vec::new(),
            is_final: false,
            role: LocalRole::Var,
            origin: None,
            kotlin: None,
        }
    }

    /// A parameter of the method, of type `ty`.
    #[must_use]
    pub const fn param(ty: JType) -> Self {
        Self {
            name_hint: None,
            ty,
            values: Vec::new(),
            is_final: false,
            role: LocalRole::Param,
            origin: None,
            kotlin: None,
        }
    }

    /// The same declaration with the program's name `name` as its hint
    /// ([`NameHint::Dex`]).
    #[must_use]
    pub fn named(mut self, name: StringId) -> Self {
        self.name_hint = Some(NameHint::Dex(name));
        self
    }

    /// The same declaration with the proposed name `name` as its hint
    /// ([`NameHint::Proposed`]).
    #[must_use]
    pub fn proposed(mut self, name: impl Into<Box<str>>) -> Self {
        self.name_hint = Some(NameHint::Proposed(name.into()));
        self
    }

    /// The same declaration with the user-assigned name `name` as its hint
    /// ([`NameHint::User`]).
    #[must_use]
    pub fn user_named(mut self, name: impl Into<Box<str>>) -> Self {
        self.name_hint = Some(NameHint::User(name.into()));
        self
    }

    /// The program's string of a [`NameHint::Dex`] hint, `None` without one.
    #[must_use]
    pub fn dex_hint(&self) -> Option<StringId> {
        self.name_hint.as_ref().and_then(NameHint::dex)
    }
}

/// How a local comes into scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalRole {
    /// A variable declared by a statement of this code: [`Stmt::Declare`], a `for`
    /// initialiser, a for-each variable, a catch parameter, a resource or a lambda
    /// parameter.
    Var,
    /// A parameter of the method, in scope everywhere in its body and listed in
    /// [`MethodAst::params`](crate::MethodAst::params).
    Param,
    /// A local of the lexically enclosing method, captured by a local or anonymous class
    /// whose method this table belongs to: it is in scope everywhere, is never declared
    /// here, and prints with the name the enclosing method gives the entry it names (an
    /// index into the enclosing method's table).
    Captured(LocalId),
}

/// A statement (`docs/STRUCTURE.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Stmt {
    /// An expression statement. An expression that Java does not accept as a statement
    /// (anything but an assignment, increment, call or instance creation) prints as the
    /// declaration of a fresh variable initialised with it, which keeps its evaluation.
    Expr(Expr),
    /// The declaration of a local of this code, with an optional initialiser.
    Declare {
        /// The local.
        local: LocalId,
        /// The initialiser.
        init: Option<Expr>,
    },
    /// `if (cond) { then } else { else_ }`; an empty `else_` prints no `else`.
    If {
        /// The condition.
        cond: Expr,
        /// The statements when true.
        then: Vec<Stmt>,
        /// The statements when false.
        else_: Vec<Stmt>,
    },
    /// `while (cond) { body }`.
    While {
        /// The condition.
        cond: Expr,
        /// The body.
        body: Vec<Stmt>,
        /// The loop's label, for labeled `break` and `continue`.
        label: Option<LabelId>,
    },
    /// `do { body } while (cond);`.
    DoWhile {
        /// The body.
        body: Vec<Stmt>,
        /// The condition.
        cond: Expr,
        /// The loop's label.
        label: Option<LabelId>,
    },
    /// `for (init; cond; update) { body }`. A variable the initialiser declares and that
    /// is used after the loop is declared before the `for` by the printer.
    For {
        /// The initialiser: declarations ([`Stmt::Declare`]) or expression statements.
        init: Vec<Stmt>,
        /// The condition, `None` for none.
        cond: Option<Expr>,
        /// The update expressions.
        update: Vec<Expr>,
        /// The body.
        body: Vec<Stmt>,
        /// The loop's label.
        label: Option<LabelId>,
    },
    /// `for (T var : iter) { body }`.
    ForEach {
        /// The loop variable (declared by this statement).
        var: LocalId,
        /// The array or `Iterable`.
        iter: Expr,
        /// The body.
        body: Vec<Stmt>,
        /// The loop's label.
        label: Option<LabelId>,
    },
    /// A `switch` statement with case groups.
    Switch {
        /// The value switched on.
        subject: Expr,
        /// The case groups, in order; a group without `break` falls through.
        cases: Vec<Case>,
    },
    /// `try (resources) { body } catch (..) { .. } finally { .. }`.
    Try {
        /// The resources, in order.
        resources: Vec<TryResource>,
        /// The protected statements.
        body: Vec<Stmt>,
        /// The catch clauses, in handler order.
        catches: Vec<CatchClause>,
        /// The `finally` block.
        finally: Option<Vec<Stmt>>,
    },
    /// `synchronized (lock) { body }`.
    Synchronized {
        /// The monitor.
        lock: Expr,
        /// The body.
        body: Vec<Stmt>,
    },
    /// `super(..)` or `this(..)`, the explicit constructor invocation, only as the first
    /// statement of a constructor body. An implicit one is not printed.
    CtorCall {
        /// `super` or `this`.
        kind: CtorKind,
        /// The enclosing instance of an inner superclass, written `outer.super(..)`.
        outer: Option<Expr>,
        /// The constructor called, when known.
        ctor: Option<MethodId>,
        /// The arguments.
        args: Vec<Expr>,
        /// Whether Java writes it implicitly (a no-argument `super()`, an enum's `Enum` call,
        /// a record's `Record` call); then it does not print.
        implicit: bool,
    },
    /// The declaration of a local class.
    LocalClass(ClassId),
    /// `return` with an optional value.
    Return(Option<Expr>),
    /// `throw e`.
    Throw(Expr),
    /// `assert cond;` or `assert cond : message;` (JLS §14.10), recovered from javac's
    /// `$assertionsDisabled` test by the assert pass.
    Assert {
        /// The asserted condition.
        cond: Expr,
        /// The detail message, if any.
        message: Option<Expr>,
    },
    /// `break`, to the innermost loop or switch or to a label.
    Break(Option<LabelId>),
    /// `continue`, to the innermost loop or to a labeled loop.
    Continue(Option<LabelId>),
    /// `label: stmt`.
    Labeled {
        /// The label.
        label: LabelId,
        /// The statement labeled.
        stmt: Box<Stmt>,
    },
    /// A block `{ .. }`.
    Nested(Vec<Stmt>),
    /// A comment the printers must show: fallback markers, holes, placements.
    Comment(Box<str>),
    /// Raw, no Java form: a `monitor-enter` (`enter`) or `monitor-exit` the structurer could
    /// not place in a `synchronized` region.
    Monitor {
        /// Whether it enters (`true`) or exits the monitor.
        enter: bool,
        /// The object.
        obj: Expr,
    },
    /// Kotlin: `for (var in range) { body }` (`docs/KOTLIN.md` §4.14); `var` is declared by
    /// the statement. No Java form.
    ForIn {
        /// The loop variable.
        var: LocalId,
        /// The range, progression or iterable.
        range: Expr,
        /// The body.
        body: Vec<Stmt>,
        /// The loop's label.
        label: Option<LabelId>,
    },
    /// Kotlin Compose: `key(k1, ..) { body }` (`docs/KOTLIN.md` §4.4, §11 D12): only in a
    /// composable's body or a `@Composable` lambda, and no `return`, `break` or `continue`
    /// leaves it. No Java form.
    ComposeKey {
        /// The keys.
        keys: Vec<Expr>,
        /// The body.
        body: Vec<Stmt>,
    },
}

impl Stmt {
    /// The statement lists nested directly in this statement, in source order (for `try`:
    /// the body, each catch body, then `finally`).
    pub fn child_lists(&self) -> impl Iterator<Item = &[Stmt]> {
        let mut lists: Vec<&[Stmt]> = Vec::new();
        match self {
            Self::If { then, else_, .. } => {
                lists.push(then);
                lists.push(else_);
            }
            Self::While { body, .. }
            | Self::DoWhile { body, .. }
            | Self::ForEach { body, .. }
            | Self::Synchronized { body, .. }
            | Self::ForIn { body, .. }
            | Self::ComposeKey { body, .. }
            | Self::Nested(body) => lists.push(body),
            Self::For { init, body, .. } => {
                lists.push(init);
                lists.push(body);
            }
            Self::Switch { cases, .. } => lists.extend(cases.iter().map(|c| c.body.as_slice())),
            Self::Try {
                body,
                catches,
                finally,
                ..
            } => {
                lists.push(body);
                lists.extend(catches.iter().map(|c| c.body.as_slice()));
                if let Some(f) = finally {
                    lists.push(f);
                }
            }
            Self::Labeled { stmt, .. } => lists.push(std::slice::from_ref(&**stmt)),
            Self::Expr(_)
            | Self::Declare { .. }
            | Self::CtorCall { .. }
            | Self::LocalClass(_)
            | Self::Return(_)
            | Self::Throw(_)
            | Self::Assert { .. }
            | Self::Break(_)
            | Self::Continue(_)
            | Self::Comment(_)
            | Self::Monitor { .. } => {}
        }
        lists.into_iter()
    }

    /// Calls `f` on each expression held directly by this statement (not by nested
    /// statements), in source order.
    pub fn for_each_expr(&self, mut f: impl FnMut(&Expr)) {
        match self {
            Self::Expr(e) | Self::Throw(e) | Self::Monitor { obj: e, .. } => f(e),
            Self::Assert { cond, message } => {
                f(cond);
                if let Some(m) = message {
                    f(m);
                }
            }
            Self::Declare { init, .. } | Self::Return(init) => {
                if let Some(e) = init {
                    f(e);
                }
            }
            Self::If { cond, .. } | Self::While { cond, .. } | Self::DoWhile { cond, .. } => {
                f(cond);
            }
            Self::For { cond, update, .. } => {
                if let Some(c) = cond {
                    f(c);
                }
                update.iter().for_each(f);
            }
            Self::ForEach { iter, .. } | Self::ForIn { range: iter, .. } => f(iter),
            Self::ComposeKey { keys, .. } => keys.iter().for_each(&mut f),
            Self::Switch { subject, .. } => f(subject),
            Self::Try { resources, .. } => {
                for r in resources {
                    if let Some(e) = &r.init {
                        f(e);
                    }
                }
            }
            Self::Synchronized { lock, .. } => f(lock),
            Self::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    f(o);
                }
                args.iter().for_each(f);
            }
            Self::LocalClass(_)
            | Self::Break(_)
            | Self::Continue(_)
            | Self::Labeled { .. }
            | Self::Nested(_)
            | Self::Comment(_) => {}
        }
    }

    /// The name of a raw statement with no Java form (`monitor-enter`, `monitor-exit`),
    /// `None` otherwise.
    #[must_use]
    pub const fn raw_name(&self) -> Option<&'static str> {
        match self {
            Self::Monitor { enter: true, .. } => Some("monitor-enter"),
            Self::Monitor { enter: false, .. } => Some("monitor-exit"),
            Self::ForIn { .. } => Some("kotlin: for-in"),
            Self::ComposeKey { .. } => Some("kotlin: compose key"),
            _ => None,
        }
    }
}

/// One case group of a switch.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Case {
    /// The case labels, in order.
    pub labels: Vec<CaseLabel>,
    /// Whether the group also carries the `default` label (printed after the others).
    pub is_default: bool,
    /// The statements; a group that declares a local prints as a braced block.
    pub body: Vec<Stmt>,
}

/// One `case` label.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CaseLabel {
    /// A constant: an `int` (printed as a character literal when the subject is a `char`),
    /// a `char`, or a `String`.
    Lit(Literal),
    /// An enum constant, printed by its simple name.
    Enum(FieldId),
}

/// A `catch` clause.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CatchClause {
    /// The exception types; several print as a multi-catch `A | B`.
    pub types: Vec<JType>,
    /// The parameter, the handler's exception value itself (declared by the clause).
    pub param: LocalId,
    /// The handler.
    pub body: Vec<Stmt>,
}

/// One resource of a `try`-with-resources statement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TryResource {
    /// The resource variable.
    pub local: LocalId,
    /// Its initialiser, which declares it (`T r = init`); `None` names an existing
    /// effectively final variable (`try (r)`).
    pub init: Option<Expr>,
}

/// The kind of an explicit constructor invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CtorKind {
    /// `super(..)`.
    Super,
    /// `this(..)`.
    This,
}
