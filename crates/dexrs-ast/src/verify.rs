//! The structural check of a body (`docs/STRUCTURE.md` §3).
//!
//! [`verify`] checks what holds by construction in valid Java and needs no types:
//!
//! - every local is in the table, a variable is declared before its uses and in a scope
//!   that encloses them, and not again while that scope lasts (a later sibling scope may
//!   declare it again, as duplicated code does), and a parameter or capture is never
//!   declared;
//! - labels resolve: a labeled `break` targets an enclosing labeled statement, a labeled
//!   `continue` an enclosing labeled loop, an unlabeled `break` lies in a loop or switch
//!   and an unlabeled `continue` in a loop, never across a lambda body; labels do not nest
//!   inside a statement with the same label;
//! - a constructor body starts (after comments) with its `CtorCall`, implicit or not, and
//!   no other `CtorCall` exists; its arguments do not use `this` or `super`;
//! - `this`, `super`, `Outer.this` and `Outer.super` are not used in static code, and
//!   `super` and `Outer.super` only as the receiver of a call, field access or method
//!   reference;
//! - a call with kind `invoke-super` has a `super` or `Outer.super` receiver, and a call
//!   through one is `invoke-super` or `invoke-direct` (a private method), so that the
//!   printed call dispatches as the bytecode did; the same holds for an extern call, whose
//!   name must be a Java identifier, and no call targets an `Extern` entry (structure
//!   writes those as extern calls);
//! - an assignment, increment or decrement targets a variable;
//! - a constructor does not return a value and a static initialiser does not return at all
//!   (outside lambdas; JLS §8.7, §8.8.7);
//! - every switch case group has a case label or is the `default`, no case label repeats,
//!   and there is at most one `default`; a `try` has a catch, a `finally` or a resource; a
//!   `for` update is a statement expression;
//! - no raw node (no Java form) is present;
//! - in a compact canonical constructor (checked by [`verify_method`], which sees the
//!   class): the constructor call is implicit, there is no `return` outside lambdas, and no
//!   record component field is assigned or read through `this` (JLS §8.10.4.2, §16: Java
//!   assigns them after the body);
//! - statements and expressions nest at most [`MAX_DEPTH`](crate::MAX_DEPTH) levels, as the
//!   printer counts them, and every type the body prints (local types included) at most
//!   [`MAX_TYPE_DEPTH`](crate::MAX_TYPE_DEPTH).
//!
//! [`verify_enum_constant`] checks an enum constant's arguments, of a constant named by a
//! field or not, the same way, as static code over the constant's local table.
//!
//! Scopes follow the printer: a `for` initialiser's variables count as declared in the
//! enclosing block (the printer declares them before the loop when they are used after
//! it), each case group is its own scope (the printer braces a group that declares a
//! local), resources are in scope in the `try` body only, a catch parameter in its clause.

use std::collections::{HashMap, HashSet};
use std::fmt;

use dexrs_ir::InvokeKind;
use dexrs_model::FieldId;

use crate::expr::{Expr, ExprKind, JRefQualifier, LambdaBody, LocalId, Provenance};
use crate::literal::Literal;
use crate::stmt::{Body, CaseLabel, CtorKind, LabelId, LocalDecl, LocalRole, Stmt};
use crate::ty::JType;
use crate::unit::{ClassAst, JEnumConstantRef, MethodAst, MethodKind, UnitAst};
use crate::{MAX_DEPTH, MAX_TYPE_DEPTH, can_complete_normally};

#[path = "verify_kotlin.rs"]
pub(crate) mod kotlin;

pub use kotlin::{KotlinBodyCx, verify_kotlin, verify_kotlin_class, verify_kotlin_method};

/// A failed structural check: what is wrong and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyError {
    /// What is wrong.
    pub kind: BodyErrorKind,
    /// The innermost statement where it was found, numbered from 0 in pre-order over the
    /// whole body: a statement before the statements it contains, those in the order
    /// [`verify`] visits them (a `for` statement's initialiser, then its body; a statement's
    /// lambda bodies after the statements it contains). An error about a local's type that
    /// no statement declares is reported at statement 0.
    pub stmt: u32,
    /// The provenance of the innermost expression involved (the expression the check
    /// failed in, or the nearest enclosing one that has provenance), when it has one; `None`
    /// for an error about the statement itself.
    pub prov: Option<Provenance>,
}

/// What a [`BodyError`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum BodyErrorKind {
    /// A local id outside the table.
    UnknownLocal(LocalId),
    /// A variable used, or named as an existing resource, before any declaration.
    UndeclaredLocal(LocalId),
    /// A variable used after the scope of its declaration ended.
    LocalOutOfScope(LocalId),
    /// A variable declared twice.
    DeclaredTwice(LocalId),
    /// A parameter or captured local declared by a statement.
    DeclaredParameter(LocalId),
    /// A `break` or `continue` to a label that no enclosing statement carries.
    UnknownLabel(LabelId),
    /// A `continue` to a label that does not label a loop.
    ContinueToNonLoop(LabelId),
    /// An unlabeled `break` outside every loop and switch.
    BreakOutsideLoop,
    /// An unlabeled `continue` outside every loop.
    ContinueOutsideLoop,
    /// A label inside a statement already carrying it.
    DuplicateLabel(LabelId),
    /// A `CtorCall` that is not the first statement of a constructor body.
    MisplacedCtorCall,
    /// A constructor body without its `CtorCall`.
    MissingCtorCall,
    /// `this` or `super` in the arguments of a `CtorCall`.
    ThisInCtorCall,
    /// In the statements before a constructor's `super(..)` or `this(..)` (a Java 25
    /// flexible constructor body, JEP 513, JLS §8.8.7.1): `this` or `super` used other
    /// than as the object of a plain assignment of a field the class declares without an
    /// initialiser, a `return`, or a local or anonymous class.
    EarlyConstruction,
    /// `this`, `super` or `Outer.this` in static code.
    ThisInStaticContext,
    /// `super` or `Outer.super` used as a value.
    SuperNotReceiver,
    /// An `invoke-super` call whose receiver is not `super` or `Outer.super`, or a call
    /// through `super` that is neither `invoke-super` nor `invoke-direct`: the printed call
    /// would dispatch differently.
    InvokeSuperMismatch,
    /// An assignment, increment or decrement whose target is not a variable.
    NotAssignable,
    /// `return` with a value in a constructor.
    ReturnValueInInitializer,
    /// `return` in a static initialiser, with or without a value (JLS §8.7).
    ReturnInStaticInitializer,
    /// A switch with the same case label twice.
    DuplicateCaseLabel,
    /// A switch with two `default` labels.
    DuplicateDefault,
    /// A switch case group with neither a case label nor `default`.
    UnlabeledCase,
    /// A `try` with no catch clause, no `finally` and no resource.
    EmptyTry,
    /// A node with no Java form, named as in the fallback reason.
    RawNode(&'static str),
    /// A `for` update that Java does not accept as a statement expression.
    NotAStatement,
    /// Nesting deeper than [`MAX_DEPTH`](crate::MAX_DEPTH).
    TooDeep,
    /// A type nested deeper than [`MAX_TYPE_DEPTH`](crate::MAX_TYPE_DEPTH).
    TypeTooDeep,
    /// A method marked [`compact`](crate::MethodAst::compact) that is not the canonical
    /// constructor of a record, or one that is generic, declares exceptions or has a
    /// parameter annotation its component lacks ([`ClassAst::can_be_compact`]).
    CompactNotCanonical,
    /// An explicit `super(..)` or `this(..)` in a compact constructor (JLS §8.10.4.2).
    CtorCallInCompact,
    /// `return` in a compact constructor, outside lambdas (JLS §8.10.4.2).
    ReturnInCompact,
    /// A record component field assigned, or read through `this`, in a compact
    /// constructor: Java assigns those fields only after the body (JLS §8.10.4.2, §16).
    ComponentInCompact,
    /// A [`Call`](ExprKind::Call) whose target is an
    /// [`InvokeTarget::Extern`](dexrs_ir::InvokeTarget::Extern): the AST has no table to
    /// resolve it against, and structure writes such a call as an
    /// [`ExternCall`](ExprKind::ExternCall) (`docs/DECOMPILE.md` §4).
    ExternTarget,
    /// An [`ExternCall`](ExprKind::ExternCall) or an [`ExternField`](ExprKind::ExternField)
    /// whose name is not a Java identifier: the alias table never renames it, so it would
    /// print as something javac reads otherwise.
    ExternName,
    /// Kotlin ([`verify_kotlin`](crate::verify_kotlin)): an elvis default `break` or
    /// `continue` that leaves the body it is in (no enclosing loop or label there).
    ElvisJumpOutside,
    /// Kotlin: a `suspend` call, a suspend lambda's resumption or `coroutineContext` outside
    /// a suspend function or suspend lambda.
    SuspendOutsideSuspend,
    /// Kotlin: a composable call or `remember` outside a composable function or
    /// `@Composable` lambda.
    ComposableOutsideComposable,
    /// Kotlin: `key(..) { }` outside a composable function or `@Composable` lambda.
    ComposeKeyOutsideComposable,
    /// Kotlin: a `return`, `break` or `continue` that leaves a `key(..) { }` block.
    ComposeKeyExit,
    /// Kotlin: a call's arguments that do not name distinct parameters of its target in
    /// increasing order.
    KCallArgs,
    /// Kotlin: a safe call whose access is not a call or property access with an empty
    /// receiver slot.
    SafeCallShape,
    /// Kotlin: a raw node with no Kotlin form either (`no Kotlin form: <node>`).
    NoKotlinForm(&'static str),
    /// Kotlin: `field` outside a custom accessor of a property with a backing field.
    BackingFieldOutsideAccessor,
    /// Kotlin: a local delegate anywhere but the initialiser of a declaration.
    LocalDelegateOutsideDeclaration,
    /// Kotlin: an `object`'s primary constructor with parameters.
    ObjectPrimaryParams,
    /// Kotlin: an `init { }` block that assigns the backing field of a property whose
    /// accessors use `field` (in Kotlin the assignment would call the custom setter).
    BackingFieldAssignedInInit,
}

impl BodyError {
    /// The fallback reason this failure gives (`docs/DECOMPILE.md` §11): `no Java form:
    /// <node>` for a raw node, `verify` otherwise.
    #[must_use]
    pub fn fallback_reason(&self) -> String {
        match self.kind {
            BodyErrorKind::RawNode(n) => format!("no Java form: {n}"),
            BodyErrorKind::NoKotlinForm(n) => format!("no Kotlin form: {n}"),
            _ => "verify".to_owned(),
        }
    }
}

impl fmt::Display for BodyErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownLocal(l) => write!(f, "local {l} is not in the local table"),
            Self::UndeclaredLocal(l) => write!(f, "local {l} is used before its declaration"),
            Self::LocalOutOfScope(l) => write!(f, "local {l} is used outside its scope"),
            Self::DeclaredTwice(l) => write!(f, "local {l} is declared twice"),
            Self::DeclaredParameter(l) => {
                write!(f, "local {l} is a parameter or capture but is declared")
            }
            Self::UnknownLabel(l) => write!(f, "no enclosing statement carries {l}"),
            Self::ContinueToNonLoop(l) => write!(f, "continue to {l}, which is not a loop"),
            Self::BreakOutsideLoop => f.write_str("break outside every loop and switch"),
            Self::ContinueOutsideLoop => f.write_str("continue outside every loop"),
            Self::DuplicateLabel(l) => write!(f, "{l} is nested inside itself"),
            Self::MisplacedCtorCall => {
                f.write_str("constructor call that is not the first statement of a constructor")
            }
            Self::MissingCtorCall => f.write_str("constructor without a constructor call"),
            Self::ThisInCtorCall => f.write_str("this or super in constructor call arguments"),
            Self::EarlyConstruction => {
                f.write_str("this, super, return or a class before the constructor call")
            }
            Self::ThisInStaticContext => f.write_str("this or super in static code"),
            Self::SuperNotReceiver => f.write_str("super used as a value"),
            Self::InvokeSuperMismatch => f.write_str(
                "invoke-super without a super receiver, or a virtual call through super",
            ),
            Self::NotAssignable => f.write_str("assignment to something that is not a variable"),
            Self::ReturnValueInInitializer => f.write_str("return with a value in a constructor"),
            Self::ReturnInStaticInitializer => f.write_str("return in a static initialiser"),
            Self::DuplicateCaseLabel => f.write_str("duplicate case label"),
            Self::DuplicateDefault => f.write_str("two default labels"),
            Self::UnlabeledCase => f.write_str("switch case group without a label"),
            Self::EmptyTry => f.write_str("try without catch, finally or resources"),
            Self::RawNode(n) => write!(f, "no Java form: {n}"),
            Self::NotAStatement => f.write_str("for update that is not a statement expression"),
            Self::TooDeep => write!(f, "nesting deeper than {MAX_DEPTH}"),
            Self::TypeTooDeep => write!(f, "type nested deeper than {MAX_TYPE_DEPTH}"),
            Self::CompactNotCanonical => {
                f.write_str("compact constructor that is not the canonical constructor of a record")
            }
            Self::CtorCallInCompact => {
                f.write_str("explicit constructor call in a compact constructor")
            }
            Self::ExternTarget => f.write_str("a call whose target is an extern"),
            Self::ExternName => f.write_str("an extern call whose name is not an identifier"),
            Self::ReturnInCompact => f.write_str("return in a compact constructor"),
            Self::ComponentInCompact => f.write_str(
                "record component field assigned or read through this in a compact constructor",
            ),
            Self::ElvisJumpOutside => {
                f.write_str("elvis break or continue that leaves the body it is in")
            }
            Self::SuspendOutsideSuspend => {
                f.write_str("suspend call outside a suspend function or lambda")
            }
            Self::ComposableOutsideComposable => {
                f.write_str("composable call outside a composable function or lambda")
            }
            Self::ComposeKeyOutsideComposable => {
                f.write_str("key block outside a composable function or lambda")
            }
            Self::ComposeKeyExit => f.write_str("return, break or continue leaving a key block"),
            Self::KCallArgs => f.write_str(
                "call arguments that do not name distinct parameters of the target in order",
            ),
            Self::SafeCallShape => f.write_str("safe call whose access has no empty receiver slot"),
            Self::NoKotlinForm(n) => write!(f, "no Kotlin form: {n}"),
            Self::BackingFieldOutsideAccessor => {
                f.write_str("backing field outside its property's custom accessor")
            }
            Self::LocalDelegateOutsideDeclaration => {
                f.write_str("local delegate outside a declaration's initialiser")
            }
            Self::ObjectPrimaryParams => f.write_str("object primary constructor with parameters"),
            Self::BackingFieldAssignedInInit => {
                f.write_str("init block assigns the backing field of a property with `field`")
            }
        }
    }
}

impl fmt::Display for BodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at statement #{}", self.kind, self.stmt)?;
        if let Some(p) = self.prov {
            write!(f, " ({p})")?;
        }
        Ok(())
    }
}

impl std::error::Error for BodyError {}

/// Checks the structure of `body`, the body of a method of kind `kind`.
pub fn verify(body: &Body, kind: MethodKind) -> Result<(), BodyError> {
    check(body, kind, None, None)
}

/// Whether `body` (of a constructor) uses a Java 25 flexible constructor body (JEP 513):
/// statements precede a top-level explicit `super(..)` or `this(..)` call.
#[must_use]
pub fn is_flexible_ctor(body: &Body, kind: MethodKind) -> bool {
    if kind != MethodKind::Constructor {
        return false;
    }
    let Some(first) = body
        .stmts
        .iter()
        .position(|s| !matches!(s, Stmt::Comment(_)))
    else {
        return false;
    };
    let Some(ctor_at) = body.stmts.iter().position(|s| {
        matches!(
            s,
            Stmt::CtorCall {
                implicit: false,
                ..
            }
        )
    }) else {
        return false;
    };
    ctor_at > first
}

/// Whether any printed constructor of `unit` uses a Java 25 flexible constructor body
/// (JEP 513).
#[must_use]
pub fn unit_uses_flexible_ctor(unit: &UnitAst) -> bool {
    unit.classes.iter().any(|c| {
        c.hidden.is_none()
            && c.methods()
                .any(|m| m.hidden.is_none() && is_flexible_ctor(&m.body, m.kind))
    })
}

/// Checks method `m` of class `class`: its body as [`verify`] does, unless it has none
/// (abstract or native), and what only the class shows. A method marked
/// [`compact`](MethodAst::compact) must be the canonical constructor of the record `class`
/// with a body, no type parameters, no `throws` clause and no parameter annotation its
/// component lacks ([`ClassAst::can_be_compact`]),
/// and its body must not call a constructor explicitly, return (outside lambdas), or
/// assign a record component field or read one through `this` (JLS §8.10.4.2).
///
/// For a non-compact constructor whose top-level explicit `super(..)`/`this(..)` follows
/// statements (Java 25 JEP 513, JLS §8.8.7.1), statements in the prologue may not return
/// (outside lambdas), declare local/anonymous classes, or read `this`/`super`, and may
/// assign only uninitialised instance fields declared by `class` before `super(..)`.
pub fn verify_method(class: &ClassAst, m: &MethodAst) -> Result<(), BodyError> {
    if !m.compact {
        if m.has_no_body() {
            return Ok(());
        }
        let own_uninit = (m.kind == MethodKind::Constructor
            && class.kind == crate::JClassKind::Class
            && class.record_components.is_empty())
        .then(|| {
            class
                .fields()
                .filter(|f| !f.access.is_static() && f.init.is_none())
                .map(|f| (f.id, f.access.is_final()))
                .collect()
        });
        return check(&m.body, m.kind, None, own_uninit);
    }
    if !class.can_be_compact(m) {
        return Err(BodyError {
            kind: BodyErrorKind::CompactNotCanonical,
            stmt: 0,
            prov: None,
        });
    }
    let components: HashSet<FieldId> = class.record_components.iter().map(|c| c.field).collect();
    check(&m.body, m.kind, Some(components), None)
}

/// Checks the arguments of enum constant `constant`, of either kind, as [`verify`] checks
/// the expressions of a body: over the constant's own local table, as static code (an enum
/// constant's arguments are evaluated in the enum's static initialiser, JLS §8.9.1, so
/// `this`, `super` and `Outer.this` are rejected), with the lambda bodies in them checked
/// as statements. A constant without arguments passes. The statement an error names is
/// numbered from 0 in pre-order over the statements of the lambda bodies in the arguments,
/// in order (0 for an error outside them).
///
/// The constant's name and position are not checked here: a constant named by its field
/// prints under the field's alias, and the pass that builds a
/// [`JEnumConstantNamed`](crate::JEnumConstantNamed) checks its name against the alias
/// table.
pub fn verify_enum_constant(constant: JEnumConstantRef<'_>) -> Result<(), BodyError> {
    let mut c = Checker::new(constant.locals(), MethodKind::Static, None, None)?;
    for a in constant.args() {
        c.expr(a)?;
    }
    Ok(())
}

/// [`verify`], with the record component fields when the body is a compact constructor's
/// and the class's uninitialised instance fields for JEP 513 constructor prologues.
fn check(
    body: &Body,
    kind: MethodKind,
    compact: Option<HashSet<FieldId>>,
    own_uninit: Option<HashMap<FieldId, bool>>,
) -> Result<(), BodyError> {
    let mut c = Checker::new(&body.locals, kind, compact, own_uninit)?;
    let first = body
        .stmts
        .iter()
        .position(|s| !matches!(s, Stmt::Comment(_)));
    let ctor_at = if kind == MethodKind::Constructor {
        body.stmts
            .iter()
            .position(|s| matches!(s, Stmt::CtorCall { .. }))
    } else {
        None
    };
    if kind == MethodKind::Constructor {
        // The call comes first, or (a Java 25 flexible constructor body, JEP 513, only where
        // `verify_method` allows it) is a top-level explicit call after statements that can
        // complete normally.
        let ok = match ctor_at {
            Some(at) if Some(at) == first => true,
            Some(at) => {
                c.own_uninit.is_some()
                    && matches!(
                        body.stmts.get(at),
                        Some(Stmt::CtorCall {
                            implicit: false,
                            ..
                        })
                    )
                    && can_complete_normally(body.stmts.get(..at).unwrap_or_default())
            }
            None => false,
        };
        if !ok {
            return Err(BodyError {
                kind: BodyErrorKind::MissingCtorCall,
                stmt: 0,
                prov: None,
            });
        }
    }
    let early_kind = ctor_at.and_then(|at| match body.stmts.get(at) {
        Some(Stmt::CtorCall { kind, .. }) => Some(*kind),
        _ => None,
    });
    for (i, s) in body.stmts.iter().enumerate() {
        let allowed = Some(i) == ctor_at;
        c.early_ctor = if ctor_at.is_some_and(|at| i < at) {
            early_kind
        } else {
            None
        };
        c.stmt(s, allowed)?;
    }
    c.early_ctor = None;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decl {
    Undeclared,
    Live,
    Dead,
}

struct Checker<'a> {
    /// The local table of the code being checked.
    locals: &'a [LocalDecl],
    is_static: bool,
    kind: MethodKind,
    /// In a compact constructor, the record component fields.
    compact: Option<HashSet<FieldId>>,
    /// In a constructor that may use a flexible body (JEP 513: [`verify_method`] of an
    /// ordinary class), the instance fields its class declares without an initialiser,
    /// with whether each is `final`: the only fields its prologue may assign.
    own_uninit: Option<HashMap<FieldId, bool>>,
    /// When checking statements before an explicit `super(..)`/`this(..)` (JEP 513).
    early_ctor: Option<CtorKind>,
    /// The `final` fields the statements before the constructor call assigned: assigned
    /// once, never again (definite unassignment, JLS §16).
    early_finals: HashSet<FieldId>,
    state: Vec<Decl>,
    scopes: Vec<Vec<LocalId>>,
    labels: Vec<(LabelId, bool)>,
    loops: u32,
    breakables: u32,
    lambda_depth: u32,
    in_ctor_args: bool,
    /// The pre-order index of the innermost statement being checked.
    cur: u32,
    /// The pre-order index the next statement gets.
    next: u32,
    depth: usize,
    /// The provenance of the innermost expression being checked that has one.
    prov: Option<Provenance>,
    /// The Kotlin state, when the code is checked as Kotlin ([`verify_kotlin`]).
    kt: Option<kotlin::KtState<'a>>,
}

type Check = Result<(), BodyError>;

impl<'a> Checker<'a> {
    /// A checker for code of kind `kind` with local table `locals`, after checking that
    /// every local's type prints (in a declaration, a parameter list or a lambda).
    fn new(
        locals: &'a [LocalDecl],
        kind: MethodKind,
        compact: Option<HashSet<FieldId>>,
        own_uninit: Option<HashMap<FieldId, bool>>,
    ) -> Result<Self, BodyError> {
        let c = Checker {
            locals,
            is_static: kind.is_static(),
            kind,
            compact,
            own_uninit,
            early_ctor: None,
            early_finals: HashSet::new(),
            state: vec![Decl::Undeclared; locals.len()],
            scopes: vec![Vec::new()],
            labels: Vec::new(),
            loops: 0,
            breakables: 0,
            lambda_depth: 0,
            in_ctor_args: false,
            cur: 0,
            next: 0,
            depth: 0,
            prov: None,
            kt: None,
        };
        for d in locals {
            c.check_ty(&d.ty)?;
        }
        Ok(c)
    }

    /// A checker for Kotlin code of kind `kind` with local table `locals`, checking every
    /// local's Java and Kotlin types against Kotlin's type-depth budget.
    fn new_kotlin(
        locals: &'a [LocalDecl],
        kind: MethodKind,
        kt: kotlin::KtState<'a>,
    ) -> Result<Self, BodyError> {
        let c = Checker {
            locals,
            is_static: kind.is_static(),
            kind,
            compact: None,
            own_uninit: None,
            early_ctor: None,
            early_finals: HashSet::new(),
            state: vec![Decl::Undeclared; locals.len()],
            scopes: vec![Vec::new()],
            labels: Vec::new(),
            loops: 0,
            breakables: 0,
            lambda_depth: 0,
            in_ctor_args: false,
            cur: 0,
            next: 0,
            depth: 0,
            prov: None,
            kt: Some(kt),
        };
        for d in locals {
            c.check_ty(&d.ty)?;
            if let Some(kl) = &d.kotlin {
                c.check_kty(&kl.ty)?;
            }
        }
        Ok(c)
    }
}

impl Checker<'_> {
    fn fail(&self, kind: BodyErrorKind) -> BodyError {
        BodyError {
            kind,
            stmt: self.cur,
            prov: self.prov,
        }
    }

    /// Fails when `t` nests deeper than the printer prints types.
    fn check_ty(&self, t: &JType) -> Check {
        let ok = if self.kt.is_some() {
            t.fits_kotlin_depth(MAX_TYPE_DEPTH)
        } else {
            t.fits_depth(MAX_TYPE_DEPTH)
        };
        if ok {
            Ok(())
        } else {
            Err(self.fail(BodyErrorKind::TypeTooDeep))
        }
    }

    /// Fails when Kotlin type `t` nests deeper than the Kotlin printer prints types.
    fn check_kty(&self, t: &crate::kotlin::KType) -> Check {
        if t.fits_depth(MAX_TYPE_DEPTH) {
            Ok(())
        } else {
            Err(self.fail(BodyErrorKind::TypeTooDeep))
        }
    }

    fn enter(&mut self) -> Check {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.fail(BodyErrorKind::TooDeep));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop_scope(&mut self) {
        if let Some(locals) = self.scopes.pop() {
            for l in locals {
                if let Some(s) = self.state.get_mut(l.index()) {
                    *s = Decl::Dead;
                }
            }
        }
    }

    fn declare(&mut self, l: LocalId) -> Check {
        let Some(decl) = self.locals.get(l.index()) else {
            return Err(self.fail(BodyErrorKind::UnknownLocal(l)));
        };
        if decl.role != LocalRole::Var {
            return Err(self.fail(BodyErrorKind::DeclaredParameter(l)));
        }
        // A declaration whose scope ended may be repeated: copies of a duplicated region
        // declare their locals again, in sibling scopes. The printer keeps one name for
        // such a local, which no other local takes.
        match self.state.get_mut(l.index()) {
            Some(s @ (Decl::Undeclared | Decl::Dead)) => *s = Decl::Live,
            _ => return Err(self.fail(BodyErrorKind::DeclaredTwice(l))),
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(l);
        }
        Ok(())
    }

    fn use_local(&self, l: LocalId) -> Check {
        let Some(decl) = self.locals.get(l.index()) else {
            return Err(self.fail(BodyErrorKind::UnknownLocal(l)));
        };
        if decl.role != LocalRole::Var {
            return Ok(());
        }
        match self.state.get(l.index()) {
            Some(Decl::Live) => Ok(()),
            Some(Decl::Dead) => Err(self.fail(BodyErrorKind::LocalOutOfScope(l))),
            _ => Err(self.fail(BodyErrorKind::UndeclaredLocal(l))),
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> Check {
        self.push_scope();
        for s in stmts {
            self.stmt(s, false)?;
        }
        self.pop_scope();
        Ok(())
    }

    fn push_label(&mut self, label: Option<LabelId>, is_loop: bool) -> Check {
        if let Some(l) = label {
            if self.labels.iter().any(|(x, _)| *x == l) {
                return Err(self.fail(BodyErrorKind::DuplicateLabel(l)));
            }
            self.labels.push((l, is_loop));
        }
        Ok(())
    }

    fn pop_label(&mut self, label: Option<LabelId>) {
        if label.is_some() {
            self.labels.pop();
        }
    }

    fn loop_body(&mut self, label: Option<LabelId>, body: &[Stmt]) -> Check {
        self.push_label(label, true)?;
        self.loops += 1;
        self.breakables += 1;
        self.block(body)?;
        self.loops -= 1;
        self.breakables -= 1;
        self.pop_label(label);
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt, ctor_allowed: bool) -> Check {
        // Numbered on entry (pre-order); errors of the statement itself, found after its
        // children, still carry its own number.
        let outer = (self.cur, self.prov);
        self.cur = self.next;
        self.next = self.next.saturating_add(1);
        self.prov = None;
        self.enter()?;
        self.stmt_inner(s, ctor_allowed)?;
        self.leave();
        (self.cur, self.prov) = outer;
        Ok(())
    }

    fn stmt_inner(&mut self, s: &Stmt, ctor_allowed: bool) -> Check {
        if self.kt.is_some() {
            if let Some(r) = self.kotlin_stmt(s) {
                return r;
            }
        } else if let Some(raw) = s.raw_name() {
            return Err(self.fail(BodyErrorKind::RawNode(raw)));
        }
        match s {
            Stmt::Expr(e) | Stmt::Throw(e) => self.expr(e),
            Stmt::Assert { cond, message } => {
                self.expr(cond)?;
                match message {
                    Some(m) => self.expr(m),
                    None => Ok(()),
                }
            }
            Stmt::Declare { local, init } => {
                if let Some(e) = init {
                    self.expr(e)?;
                }
                self.declare(*local)
            }
            Stmt::If { cond, then, else_ } => {
                self.expr(cond)?;
                self.block(then)?;
                self.block(else_)
            }
            Stmt::While { cond, body, label } => {
                self.expr(cond)?;
                self.loop_body(*label, body)
            }
            Stmt::DoWhile { body, cond, label } => {
                self.loop_body(*label, body)?;
                self.expr(cond)
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => {
                for s in init {
                    self.stmt(s, false)?;
                }
                if let Some(c) = cond {
                    self.expr(c)?;
                }
                self.loop_body(*label, body)?;
                for u in update {
                    if !u.is_statement_expression() {
                        return Err(self.fail(BodyErrorKind::NotAStatement));
                    }
                    self.expr(u)?;
                }
                Ok(())
            }
            Stmt::ForEach {
                var,
                iter,
                body,
                label,
            } => {
                self.expr(iter)?;
                self.push_scope();
                self.declare(*var)?;
                self.loop_body(*label, body)?;
                self.pop_scope();
                Ok(())
            }
            Stmt::Switch { subject, cases } => {
                self.expr(subject)?;
                self.check_labels(cases)?;
                self.breakables += 1;
                for case in cases {
                    self.block(&case.body)?;
                }
                self.breakables -= 1;
                Ok(())
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                if resources.is_empty() && catches.is_empty() && finally.is_none() {
                    return Err(self.fail(BodyErrorKind::EmptyTry));
                }
                self.push_scope();
                for r in resources {
                    match &r.init {
                        Some(e) => {
                            self.expr(e)?;
                            self.declare(r.local)?;
                        }
                        None => self.use_local(r.local)?,
                    }
                }
                self.block(body)?;
                self.pop_scope();
                for c in catches {
                    for t in &c.types {
                        self.check_ty(t)?;
                    }
                    self.push_scope();
                    self.declare(c.param)?;
                    self.block(&c.body)?;
                    self.pop_scope();
                }
                if let Some(f) = finally {
                    self.block(f)?;
                }
                Ok(())
            }
            Stmt::Synchronized { lock, body } => {
                self.expr(lock)?;
                self.block(body)
            }
            Stmt::CtorCall {
                outer,
                args,
                implicit,
                ..
            } => {
                if !ctor_allowed || self.lambda_depth > 0 {
                    return Err(self.fail(BodyErrorKind::MisplacedCtorCall));
                }
                if self.compact.is_some() && !implicit {
                    return Err(self.fail(BodyErrorKind::CtorCallInCompact));
                }
                self.in_ctor_args = true;
                if let Some(o) = outer {
                    self.expr(o)?;
                }
                for a in args {
                    self.expr(a)?;
                }
                self.in_ctor_args = false;
                Ok(())
            }
            Stmt::Return(e) => {
                if self.lambda_depth == 0 {
                    if self.early_ctor.is_some() {
                        return Err(self.fail(BodyErrorKind::EarlyConstruction));
                    }
                    if self.compact.is_some() {
                        return Err(self.fail(BodyErrorKind::ReturnInCompact));
                    }
                    if self.kind == MethodKind::StaticInit {
                        return Err(self.fail(BodyErrorKind::ReturnInStaticInitializer));
                    }
                    if self.kind == MethodKind::Constructor && e.is_some() {
                        return Err(self.fail(BodyErrorKind::ReturnValueInInitializer));
                    }
                }
                if let Some(e) = e {
                    self.expr(e)?;
                }
                Ok(())
            }
            Stmt::Break(None) => {
                if self.breakables == 0 {
                    return Err(self.fail(BodyErrorKind::BreakOutsideLoop));
                }
                Ok(())
            }
            Stmt::Continue(None) => {
                if self.loops == 0 {
                    return Err(self.fail(BodyErrorKind::ContinueOutsideLoop));
                }
                Ok(())
            }
            Stmt::Break(Some(l)) => {
                if !self.labels.iter().any(|(x, _)| x == l) {
                    return Err(self.fail(BodyErrorKind::UnknownLabel(*l)));
                }
                Ok(())
            }
            Stmt::Continue(Some(l)) => match self.labels.iter().rev().find(|(x, _)| x == l) {
                None => Err(self.fail(BodyErrorKind::UnknownLabel(*l))),
                Some((_, false)) => Err(self.fail(BodyErrorKind::ContinueToNonLoop(*l))),
                Some(_) => Ok(()),
            },
            Stmt::Labeled { label, stmt } => {
                let is_loop = matches!(
                    **stmt,
                    Stmt::While { .. }
                        | Stmt::DoWhile { .. }
                        | Stmt::For { .. }
                        | Stmt::ForEach { .. }
                        | Stmt::ForIn { .. }
                );
                self.push_label(Some(*label), is_loop)?;
                self.stmt(stmt, false)?;
                self.pop_label(Some(*label));
                Ok(())
            }
            Stmt::Nested(stmts) => self.block(stmts),
            Stmt::LocalClass(_) if self.early_ctor.is_some() => {
                Err(self.fail(BodyErrorKind::EarlyConstruction))
            }
            Stmt::LocalClass(_)
            | Stmt::Comment(_)
            | Stmt::Monitor { .. }
            // Kotlin statements: raw for Java (rejected above), checked by `kotlin_stmt`.
            | Stmt::ForIn { .. }
            | Stmt::ComposeKey { .. } => Ok(()),
        }
    }

    fn check_labels(&self, cases: &[crate::stmt::Case]) -> Check {
        let mut seen: HashSet<&CaseLabel> = HashSet::new();
        let mut ints: HashSet<i64> = HashSet::new();
        let mut defaults = 0u32;
        for case in cases {
            if case.is_default {
                defaults += 1;
                if defaults > 1 {
                    return Err(self.fail(BodyErrorKind::DuplicateDefault));
                }
            } else if case.labels.is_empty() {
                // It would print as statements right after `switch (x) {`.
                return Err(self.fail(BodyErrorKind::UnlabeledCase));
            }
            for l in &case.labels {
                // Integral labels collide by value whatever their spelling (`'a'` and 97).
                let fresh = match l {
                    CaseLabel::Lit(lit) => match integral_value(lit) {
                        Some(v) => ints.insert(v),
                        None => seen.insert(l),
                    },
                    CaseLabel::Enum(_) => seen.insert(l),
                };
                if !fresh {
                    return Err(self.fail(BodyErrorKind::DuplicateCaseLabel));
                }
            }
        }
        Ok(())
    }

    /// Checks the receiver of a call or field access, where `super` may stand.
    fn receiver(&mut self, e: &Expr) -> Check {
        if is_super(e) {
            let outer = self.prov;
            if e.prov.is_some() {
                self.prov = e.prov;
            }
            self.enter()?;
            self.check_ty(&e.ty)?;
            self.this_like(e)?;
            self.leave();
            self.prov = outer;
            Ok(())
        } else {
            self.expr(e)
        }
    }

    fn this_like(&self, e: &Expr) -> Check {
        if self.is_static {
            return Err(self.fail(BodyErrorKind::ThisInStaticContext));
        }
        // Before the constructor call only an enclosing instance may be named.
        if self.early_ctor.is_some() && !matches!(e.kind, ExprKind::OuterThis(_)) {
            return Err(self.fail(BodyErrorKind::EarlyConstruction));
        }
        if self.in_ctor_args && !matches!(e.kind, ExprKind::OuterThis(_) | ExprKind::OuterSuper(_))
        {
            return Err(self.fail(BodyErrorKind::ThisInCtorCall));
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Check {
        // The provenance in effect is the innermost expression's that has one; it is
        // restored when the expression checks out, so an error elsewhere never reports an
        // unrelated sibling's.
        let outer = self.prov;
        if e.prov.is_some() {
            self.prov = e.prov;
        }
        self.enter()?;
        self.check_ty(&e.ty)?;
        self.expr_inner(e)?;
        self.leave();
        self.prov = outer;
        Ok(())
    }

    fn expr_inner(&mut self, e: &Expr) -> Check {
        if self.kt.is_some() {
            if let Some(r) = self.kotlin_expr(e) {
                return r;
            }
        } else if let Some(raw) = e.kind.raw_name() {
            return Err(self.fail(BodyErrorKind::RawNode(raw)));
        }
        match &e.kind {
            ExprKind::Lit(_) => Ok(()),
            ExprKind::ClassLit(t) => self.check_ty(t),
            ExprKind::Local(l) => self.use_local(*l),
            ExprKind::This | ExprKind::OuterThis(_) => self.this_like(e),
            ExprKind::Super | ExprKind::OuterSuper(_) => {
                Err(self.fail(BodyErrorKind::SuperNotReceiver))
            }
            ExprKind::Field { obj, field } => {
                if self.is_component(*field)
                    && obj
                        .as_deref()
                        .is_some_and(|o| matches!(o.kind, ExprKind::This))
                {
                    return Err(self.fail(BodyErrorKind::ComponentInCompact));
                }
                match obj {
                    Some(o) => self.receiver(o),
                    None => Ok(()),
                }
            }
            ExprKind::Call {
                target: dexrs_ir::InvokeTarget::Extern(_),
                ..
            } => Err(self.fail(BodyErrorKind::ExternTarget)),
            ExprKind::ExternCall { name, .. } | ExprKind::ExternField { name, .. }
                if !crate::alias::is_java_identifier(name) =>
            {
                Err(self.fail(BodyErrorKind::ExternName))
            }
            ExprKind::Call {
                recv,
                args,
                kind,
                type_args,
                ..
            }
            | ExprKind::ExternCall {
                recv,
                args,
                kind,
                type_args,
                ..
            } => {
                let through_super = recv.as_deref().is_some_and(is_super);
                let matches = match kind {
                    InvokeKind::Super => through_super,
                    InvokeKind::Direct => true,
                    _ => !through_super,
                };
                if !matches {
                    return Err(self.fail(BodyErrorKind::InvokeSuperMismatch));
                }
                for t in type_args {
                    self.check_ty(t)?;
                }
                if let Some(r) = recv {
                    self.receiver(r)?;
                }
                args.iter().try_for_each(|a| self.expr(a))
            }
            ExprKind::SynthCall {
                recv,
                type_args,
                args,
                ..
            } => {
                for t in type_args {
                    self.check_ty(t)?;
                }
                if let Some(r) = recv {
                    self.expr(r)?;
                }
                args.iter().try_for_each(|a| self.expr(a))
            }
            ExprKind::Unary { op, e: operand } => {
                if op.is_increment() && !operand.is_variable() {
                    return Err(self.fail(BodyErrorKind::NotAssignable));
                }
                if op.is_increment() && self.is_component_access(operand) {
                    return Err(self.fail(BodyErrorKind::ComponentInCompact));
                }
                self.expr(operand)
            }
            ExprKind::Assign { target, op, value } => {
                let assignable = if self.kt.is_some() {
                    target.is_kotlin_variable()
                } else {
                    target.is_variable()
                };
                if !assignable {
                    return Err(self.fail(BodyErrorKind::NotAssignable));
                }
                if self.is_component_access(target) {
                    return Err(self.fail(BodyErrorKind::ComponentInCompact));
                }
                if self.early_ctor.is_some() {
                    return self.early_assign(target, op.is_none(), value);
                }
                if !self.early_finals.is_empty()
                    && matches!(&target.kind, ExprKind::Field { obj: Some(o), field }
                        if matches!(o.kind, ExprKind::This) && self.early_finals.contains(field))
                {
                    return Err(self.fail(BodyErrorKind::EarlyConstruction));
                }
                self.expr(target)?;
                self.expr(value)
            }
            ExprKind::Lambda { params, body, .. } => {
                self.push_scope();
                for p in params {
                    self.declare(*p)?;
                }
                let saved = (
                    std::mem::take(&mut self.labels),
                    self.loops,
                    self.breakables,
                    self.in_ctor_args,
                );
                self.loops = 0;
                self.breakables = 0;
                self.lambda_depth += 1;
                let r = match body {
                    LambdaBody::Expr(b) => self.expr(b),
                    LambdaBody::Block(stmts) => self.block(stmts),
                };
                self.lambda_depth -= 1;
                (self.labels, self.loops, self.breakables, self.in_ctor_args) = saved;
                r?;
                self.pop_scope();
                Ok(())
            }
            ExprKind::MethodRef {
                qualifier,
                type_args,
                ..
            } => {
                for t in type_args {
                    self.check_ty(t)?;
                }
                match qualifier {
                    JRefQualifier::Expr(q) => self.expr(q),
                    JRefQualifier::Super | JRefQualifier::IfaceSuper(_) => {
                        if self.early_ctor.is_some() {
                            return Err(self.fail(BodyErrorKind::EarlyConstruction));
                        }
                        self.this_like(e)
                    }
                    JRefQualifier::Type(t) => self.check_ty(t),
                }
            }
            ExprKind::New { body: Some(_), .. } if self.early_ctor.is_some() => {
                Err(self.fail(BodyErrorKind::EarlyConstruction))
            }
            _ => {
                match &e.kind {
                    ExprKind::New { ty, .. }
                    | ExprKind::NewArray { ty, .. }
                    | ExprKind::Cast { ty, .. }
                    | ExprKind::InstanceOf { ty, .. } => self.check_ty(ty)?,
                    _ => {}
                }
                let mut r = Ok(());
                e.for_each_child(|c| {
                    if r.is_ok() {
                        r = self.expr(c);
                    }
                });
                r
            }
        }
    }
}

impl Checker<'_> {
    /// An assignment `target = value` (`plain` without a compound operator) in the
    /// statements before the constructor call (JEP 513, JLS §8.8.7.1): `this.f = v` (or
    /// `f = v`) of a field the class declares without an initialiser, before `super(..)`
    /// or `this(..)` (javac 25 compiles both to the store before the call, as the bytecode
    /// has it), outside lambdas; a `final` one only as a top-level statement, once, and
    /// never again after the call. Any other target is checked as usual, so `this` in it
    /// fails.
    fn early_assign(&mut self, target: &Expr, plain: bool, value: &Expr) -> Check {
        if let ExprKind::Field {
            obj: Some(o),
            field,
        } = &target.kind
            && matches!(o.kind, ExprKind::This)
        {
            let own = self.own_uninit.as_ref().and_then(|m| m.get(field)).copied();
            // The statement, then this expression: depth 2 at the top level.
            let ok = plain
                && self.lambda_depth == 0
                && own
                    .is_some_and(|fin| !fin || self.depth == 2 && self.early_finals.insert(*field));
            if !ok {
                return Err(self.fail(BodyErrorKind::EarlyConstruction));
            }
            self.check_ty(&target.ty)?;
            return self.expr(value);
        }
        self.expr(target)?;
        self.expr(value)
    }

    /// Whether `f` is a record component field of the compact constructor being checked.
    fn is_component(&self, f: FieldId) -> bool {
        self.compact.as_ref().is_some_and(|c| c.contains(&f))
    }

    /// Whether `e` accesses a record component field of the compact constructor being
    /// checked, through any object.
    fn is_component_access(&self, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Field { field, .. } if self.is_component(field))
    }
}

/// Whether `e` is `super` or `Outer.super`.
const fn is_super(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Super | ExprKind::OuterSuper(_))
}

/// The value of an integral literal, for duplicate case labels.
fn integral_value(l: &Literal) -> Option<i64> {
    Some(match l {
        Literal::Byte(v) => i64::from(*v),
        Literal::Short(v) => i64::from(*v),
        Literal::Char(v) => i64::from(*v),
        Literal::Int(v) => i64::from(*v),
        Literal::Long(v) => *v,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stmt::{Case, CatchClause, LocalDecl, TryResource};
    use crate::ty::JType;

    fn int_local(body: &mut Body) -> LocalId {
        body.add_local(LocalDecl::var(JType::INT)).unwrap()
    }

    fn read(l: LocalId) -> Expr {
        Expr::local(l, JType::INT)
    }

    fn one() -> Expr {
        Expr::lit(Literal::Int(1), JType::INT)
    }

    fn kind_of(body: &Body, kind: MethodKind) -> Option<BodyErrorKind> {
        verify(body, kind).err().map(|e| e.kind)
    }

    #[test]
    fn locals_must_be_declared_before_use() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        b.stmts = vec![Stmt::Return(Some(read(x)))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::UndeclaredLocal(x))
        );
        b.stmts.insert(
            0,
            Stmt::Declare {
                local: x,
                init: Some(one()),
            },
        );
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        // Its own initialiser cannot read it.
        b.stmts = vec![Stmt::Declare {
            local: x,
            init: Some(read(x)),
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::UndeclaredLocal(x))
        );
    }

    #[test]
    fn scopes_end_with_their_block() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        b.stmts = vec![
            Stmt::Nested(vec![Stmt::Declare {
                local: x,
                init: None,
            }]),
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(read(x)),
                    op: None,
                    value: Box::new(one()),
                },
                JType::INT,
            )),
        ];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::LocalOutOfScope(x))
        );
    }

    #[test]
    fn for_init_variables_are_visible_after_the_loop() {
        let mut b = Body::new();
        let i = int_local(&mut b);
        b.stmts = vec![
            Stmt::For {
                init: vec![Stmt::Declare {
                    local: i,
                    init: Some(one()),
                }],
                cond: None,
                update: vec![],
                body: vec![Stmt::Break(None)],
                label: None,
            },
            Stmt::Return(Some(read(i))),
        ];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
    }

    #[test]
    fn declarations_twice_and_of_parameters_fail() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        let p = b.add_local(LocalDecl::param(JType::INT)).unwrap();
        b.stmts = vec![
            Stmt::Declare {
                local: x,
                init: None,
            },
            Stmt::Declare {
                local: x,
                init: None,
            },
        ];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DeclaredTwice(x))
        );
        b.stmts = vec![Stmt::Declare {
            local: p,
            init: None,
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DeclaredParameter(p))
        );
        b.stmts = vec![Stmt::Return(Some(read(p)))];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        b.stmts = vec![Stmt::Return(Some(read(LocalId(9))))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::UnknownLocal(LocalId(9)))
        );
    }

    #[test]
    fn labels_resolve() {
        let l = LabelId(0);
        let mut b = Body::new();
        b.stmts = vec![Stmt::Break(Some(l))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::UnknownLabel(l))
        );
        b.stmts = vec![Stmt::Labeled {
            label: l,
            stmt: Box::new(Stmt::Nested(vec![Stmt::Continue(Some(l))])),
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::ContinueToNonLoop(l))
        );
        b.stmts = vec![Stmt::While {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            body: vec![Stmt::Continue(Some(l))],
            label: Some(l),
        }];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        b.stmts = vec![Stmt::Break(None)];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::BreakOutsideLoop)
        );
        b.stmts = vec![Stmt::Switch {
            subject: one(),
            cases: vec![Case {
                labels: vec![],
                is_default: true,
                body: vec![Stmt::Continue(None)],
            }],
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::ContinueOutsideLoop)
        );
        b.stmts = vec![Stmt::Labeled {
            label: l,
            stmt: Box::new(Stmt::Labeled {
                label: l,
                stmt: Box::new(Stmt::Nested(vec![])),
            }),
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DuplicateLabel(l))
        );
    }

    #[test]
    fn breaks_do_not_cross_lambdas() {
        let mut b = Body::new();
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Break(None)]),
                origin: crate::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            JType::Null,
        );
        b.stmts = vec![Stmt::While {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            body: vec![Stmt::Expr(lambda)],
            label: None,
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::BreakOutsideLoop)
        );
    }

    #[test]
    fn constructor_calls() {
        let call = Stmt::CtorCall {
            kind: crate::stmt::CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        };
        let mut b = Body::new();
        assert_eq!(
            kind_of(&b, MethodKind::Constructor),
            Some(BodyErrorKind::MissingCtorCall)
        );
        b.stmts = vec![Stmt::Comment("x".into()), call.clone()];
        assert_eq!(kind_of(&b, MethodKind::Constructor), None);
        assert_eq!(
            kind_of(&b, MethodKind::Instance),
            Some(BodyErrorKind::MisplacedCtorCall)
        );
        b.stmts = vec![call.clone(), call.clone()];
        assert_eq!(
            kind_of(&b, MethodKind::Constructor),
            Some(BodyErrorKind::MisplacedCtorCall)
        );
        let this = Expr::synth(ExprKind::This, JType::Null);
        b.stmts = vec![Stmt::CtorCall {
            kind: crate::stmt::CtorKind::This,
            outer: None,
            ctor: None,
            args: vec![this],
            implicit: false,
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Constructor),
            Some(BodyErrorKind::ThisInCtorCall)
        );
        b.stmts = vec![call, Stmt::Return(Some(one()))];
        assert_eq!(
            kind_of(&b, MethodKind::Constructor),
            Some(BodyErrorKind::ReturnValueInInitializer)
        );
    }

    /// Java 25 flexible constructor bodies (JEP 513): `verify_method` of an ordinary class
    /// accepts `this.f = p; super();` for a field without an initialiser, `verify` (Java
    /// 17) does not, and a read of `this` before the call fails.
    #[test]
    fn flexible_constructor_bodies_assign_fields_but_never_read_this() {
        use crate::unit::{ClassAst, FieldAst, MemberAst, MethodAst};
        use dexrs_model::{AccessFlags, ClassId, MethodId, TypeId};

        let f = FieldId(1);
        let mut class = ClassAst::new(ClassId(0), TypeId(7), AccessFlags::PUBLIC);
        class.members.push(MemberAst::Field(FieldAst::new(
            f,
            AccessFlags::PRIVATE | AccessFlags::FINAL,
            JType::INT,
        )));
        let mut m = MethodAst::new(
            MethodId(3),
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        let p = m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        let this = || Expr::synth(ExprKind::This, JType::class(TypeId(7)));
        let field = || {
            Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(this())),
                    field: f,
                },
                JType::INT,
            )
        };
        let store = |value: Expr| {
            Stmt::Expr(Expr::synth(
                ExprKind::Assign {
                    target: Box::new(field()),
                    op: None,
                    value: Box::new(value),
                },
                JType::INT,
            ))
        };
        let call = Stmt::CtorCall {
            kind: crate::stmt::CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: false,
        };
        m.body.stmts = vec![store(read(p)), call.clone()];
        assert_eq!(verify_method(&class, &m), Ok(()));
        assert_eq!(
            kind_of(&m.body, MethodKind::Constructor),
            Some(BodyErrorKind::MissingCtorCall)
        );
        // Reading the field (through `this`) before the call.
        m.body.stmts = vec![store(field()), call];
        assert_eq!(
            verify_method(&class, &m).map_err(|e| e.kind),
            Err(BodyErrorKind::EarlyConstruction)
        );
    }

    /// `record Range(int lo, int hi) { public Range { if (lo > hi) throw ..; } }`: the
    /// compact form verifies only on the canonical constructor of a record, with an
    /// implicit constructor call, no return, and no component field through `this`.
    #[test]
    fn compact_constructors_are_canonical_record_constructors() {
        use crate::unit::{ClassAst, JClassKind, JParam, JRecordComponent, MethodAst};
        use dexrs_model::{AccessFlags, ClassId, MethodId, TypeId};

        let (lo_f, hi_f) = (FieldId(1), FieldId(2));
        let mut class = ClassAst::new(ClassId(0), TypeId(7), AccessFlags::FINAL);
        class.kind = JClassKind::Record;
        for f in [lo_f, hi_f] {
            class.record_components.push(JRecordComponent {
                field: f,
                ty: JType::INT,
                varargs: false,
                annotations: vec![],
            });
        }
        let implicit = Stmt::CtorCall {
            kind: crate::stmt::CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        };
        let mut m = MethodAst::new(
            MethodId(3),
            MethodKind::Constructor,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        let lo = m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        let hi = m.body.add_local(LocalDecl::param(JType::INT)).unwrap();
        for l in [lo, hi] {
            m.params.push(JParam {
                local: l,
                annotations: vec![],
            });
        }
        let iae = Expr::synth(ExprKind::Lit(Literal::Null), JType::Null);
        let check = Stmt::If {
            cond: Expr::synth(
                ExprKind::Binary {
                    op: crate::expr::JBinOp::Gt,
                    l: Box::new(read(lo)),
                    r: Box::new(read(hi)),
                },
                JType::BOOLEAN,
            ),
            then: vec![Stmt::Throw(iae)],
            else_: vec![],
        };
        // A parameter may be reassigned.
        let reassign = Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(read(lo)),
                op: None,
                value: Box::new(one()),
            },
            JType::INT,
        ));
        m.body.stmts = vec![implicit.clone(), check.clone(), reassign];
        m.compact = true;
        assert_eq!(verify_method(&class, &m), Ok(()));
        let kind = |c: &ClassAst, m: &MethodAst| verify_method(c, m).err().map(|e| e.kind);

        // Not a record, not the canonical constructor, generic, or declaring exceptions.
        let mut plain = class.clone();
        plain.kind = JClassKind::Class;
        assert_eq!(kind(&plain, &m), Some(BodyErrorKind::CompactNotCanonical));
        let mut one_param = m.clone();
        one_param.params.pop();
        assert_eq!(
            kind(&class, &one_param),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        let mut long = m.clone();
        if let Some(d) = long.body.local_mut(hi) {
            d.ty = JType::LONG;
        }
        assert_eq!(
            kind(&class, &long),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        let mut throwing = m.clone();
        throwing.throws.push(JType::class(TypeId(9)));
        assert_eq!(
            kind(&class, &throwing),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        let mut method = m.clone();
        method.kind = MethodKind::Instance;
        method.body.stmts.remove(0);
        assert_eq!(
            kind(&class, &method),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        // A parameter annotation the compact form would drop: one its component lacks.
        // The same annotation on the component as well is one javac gives the parameter.
        let note = crate::unit::JAnnotation {
            ty: TypeId(10),
            elements: vec![],
        };
        let mut annotated = m.clone();
        annotated.params[1].annotations.push(note.clone());
        assert_eq!(
            kind(&class, &annotated),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        let mut both = class.clone();
        both.record_components[1].annotations.push(note.clone());
        assert_eq!(verify_method(&both, &annotated), Ok(()));
        let mut elsewhere = class.clone();
        elsewhere.record_components[0].annotations.push(note);
        assert_eq!(
            kind(&elsewhere, &annotated),
            Some(BodyErrorKind::CompactNotCanonical)
        );
        // Without `compact` the same constructors verify as bodies.
        let mut explicit = long.clone();
        explicit.compact = false;
        assert_eq!(verify_method(&class, &explicit), Ok(()));

        // An explicit constructor call.
        let mut b = m.clone();
        b.body.stmts[0] = Stmt::CtorCall {
            kind: crate::stmt::CtorKind::This,
            outer: None,
            ctor: None,
            args: vec![one(), one()],
            implicit: false,
        };
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::CtorCallInCompact));
        // A return, but not one inside a lambda.
        let mut b = m.clone();
        b.body.stmts.push(Stmt::Return(None));
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::ReturnInCompact));
        let mut b = m.clone();
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(None)]),
                origin: crate::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            JType::class(TypeId(8)),
        );
        b.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Cast {
                ty: JType::class(TypeId(8)),
                e: Box::new(lambda),
            },
            JType::class(TypeId(8)),
        )));
        assert_ne!(kind(&class, &b), Some(BodyErrorKind::ReturnInCompact));
        // The component fields: no store (Java adds it), no read or increment through
        // `this`; another record's component may be read.
        let this = || Expr::synth(ExprKind::This, JType::class(TypeId(7)));
        let field = |obj: Expr, f: FieldId| {
            Expr::synth(
                ExprKind::Field {
                    obj: Some(Box::new(obj)),
                    field: f,
                },
                JType::INT,
            )
        };
        let store = Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(field(this(), lo_f)),
                op: None,
                value: Box::new(read(lo)),
            },
            JType::INT,
        ));
        let mut b = m.clone();
        b.body.stmts.push(store.clone());
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::ComponentInCompact));
        b.compact = false;
        assert_eq!(verify_method(&class, &b), Ok(()));
        let mut b = m.clone();
        b.body.stmts.push(Stmt::Throw(field(this(), hi_f)));
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::ComponentInCompact));
        let mut b = m.clone();
        b.body.stmts.push(Stmt::Expr(Expr::synth(
            ExprKind::Unary {
                op: crate::expr::JUnOp::PostInc,
                e: Box::new(field(this(), hi_f)),
            },
            JType::INT,
        )));
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::ComponentInCompact));
        let mut b = m.clone();
        let other = b
            .body
            .add_local(LocalDecl::var(JType::class(TypeId(7))))
            .unwrap();
        b.body.stmts.push(Stmt::Declare {
            local: other,
            init: Some(Expr::lit(Literal::Null, JType::Null)),
        });
        b.body.stmts.push(Stmt::Throw(field(
            Expr::local(other, JType::class(TypeId(7))),
            hi_f,
        )));
        assert_eq!(verify_method(&class, &b), Ok(()));
        // Errors from the body come first, as `verify` reports them.
        let mut b = m;
        b.body.stmts.push(Stmt::Break(None));
        assert_eq!(kind(&class, &b), Some(BodyErrorKind::BreakOutsideLoop));
    }

    #[test]
    fn static_code_has_no_this() {
        let mut b = Body::new();
        b.stmts = vec![Stmt::Return(Some(Expr::synth(ExprKind::This, JType::Null)))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::ThisInStaticContext)
        );
        assert_eq!(kind_of(&b, MethodKind::Instance), None);
        b.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Super,
            JType::Null,
        )))];
        assert_eq!(
            kind_of(&b, MethodKind::Instance),
            Some(BodyErrorKind::SuperNotReceiver)
        );
    }

    #[test]
    fn raw_nodes_are_named() {
        let mut b = Body::new();
        b.stmts = vec![Stmt::Monitor {
            enter: true,
            obj: Expr::lit(Literal::Null, JType::Null),
        }];
        let e = verify(&b, MethodKind::Static).unwrap_err();
        assert_eq!(e.kind, BodyErrorKind::RawNode("monitor-enter"));
        assert_eq!(e.fallback_reason(), "no Java form: monitor-enter");
        b.stmts = vec![Stmt::Expr(Expr::synth(
            ExprKind::MethodTypeConst(dexrs_model::ProtoId(0)),
            JType::Null,
        ))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::RawNode("const-method-type"))
        );
    }

    #[test]
    fn switch_labels_and_try_shape() {
        let mut b = Body::new();
        let case = |labels: Vec<CaseLabel>, is_default| Case {
            labels,
            is_default,
            body: vec![],
        };
        b.stmts = vec![Stmt::Switch {
            subject: one(),
            cases: vec![
                case(vec![CaseLabel::Lit(Literal::Int(97))], false),
                case(vec![CaseLabel::Lit(Literal::Char(97))], false),
            ],
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DuplicateCaseLabel)
        );
        b.stmts = vec![Stmt::Switch {
            subject: one(),
            cases: vec![case(vec![], true), case(vec![], true)],
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DuplicateDefault)
        );
        b.stmts = vec![Stmt::Try {
            resources: vec![],
            body: vec![],
            catches: vec![],
            finally: None,
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::EmptyTry)
        );
    }

    #[test]
    fn catch_parameters_and_resources_are_scoped() {
        let mut b = Body::new();
        let e = b.add_local(LocalDecl::var(JType::Null)).unwrap();
        let r = b.add_local(LocalDecl::var(JType::Null)).unwrap();
        let null = Expr::lit(Literal::Null, JType::Null);
        b.stmts = vec![Stmt::Try {
            resources: vec![TryResource {
                local: r,
                init: Some(null),
            }],
            body: vec![Stmt::Expr(Expr::local(r, JType::Null))],
            catches: vec![CatchClause {
                types: vec![],
                param: e,
                body: vec![Stmt::Throw(Expr::local(e, JType::Null))],
            }],
            finally: None,
        }];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        if let Some(Stmt::Try { catches, .. }) = b.stmts.first_mut() {
            catches[0].body = vec![Stmt::Throw(Expr::local(r, JType::Null))];
        }
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::LocalOutOfScope(r))
        );
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let mut e = one();
        for _ in 0..(MAX_DEPTH + 10) {
            e = Expr::synth(
                ExprKind::Unary {
                    op: crate::expr::JUnOp::Neg,
                    e: Box::new(e),
                },
                JType::INT,
            );
        }
        let mut b = Body::new();
        b.stmts = vec![Stmt::Return(Some(e))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::TooDeep)
        );
    }

    fn call(kind: InvokeKind, recv: Option<Expr>) -> Expr {
        Expr::synth(
            ExprKind::Call {
                recv: recv.map(Box::new),
                target: dexrs_ir::InvokeTarget::Method(dexrs_model::MethodId(0)),
                kind,
                type_args: vec![],
                args: vec![],
            },
            JType::VOID,
        )
    }

    fn prov(at: u32) -> Provenance {
        Provenance {
            method: dexrs_model::MethodId(1),
            at: dexrs_model::CodeUnit(at),
        }
    }

    #[test]
    fn static_initializers_never_return() {
        let mut b = Body::new();
        let p = b.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        b.stmts = vec![Stmt::If {
            cond: Expr::local(p, JType::BOOLEAN),
            then: vec![Stmt::Return(None)],
            else_: vec![],
        }];
        assert_eq!(
            kind_of(&b, MethodKind::StaticInit),
            Some(BodyErrorKind::ReturnInStaticInitializer)
        );
        b.stmts = vec![Stmt::Return(Some(one()))];
        assert_eq!(
            kind_of(&b, MethodKind::StaticInit),
            Some(BodyErrorKind::ReturnInStaticInitializer)
        );
        // A lambda's own return is fine.
        let lambda = Expr::synth(
            ExprKind::Lambda {
                params: vec![],
                typed_params: false,
                body: LambdaBody::Block(vec![Stmt::Return(None)]),
                origin: crate::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
            },
            JType::Null,
        );
        b.stmts = vec![Stmt::Expr(call(InvokeKind::Static, None)), {
            let mut c = call(InvokeKind::Static, None);
            if let ExprKind::Call { args, .. } = &mut c.kind {
                args.push(lambda);
            }
            Stmt::Expr(c)
        }];
        assert_eq!(kind_of(&b, MethodKind::StaticInit), None);
        // A constructor may return, without a value.
        let ctor = Stmt::CtorCall {
            kind: crate::stmt::CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![],
            implicit: true,
        };
        b.stmts = vec![ctor.clone(), Stmt::Return(None)];
        assert_eq!(kind_of(&b, MethodKind::Constructor), None);
        b.stmts = vec![ctor, Stmt::Return(Some(one()))];
        assert_eq!(
            kind_of(&b, MethodKind::Constructor),
            Some(BodyErrorKind::ReturnValueInInitializer)
        );
    }

    #[test]
    fn every_case_group_has_a_label() {
        let mut b = Body::new();
        b.stmts = vec![Stmt::Switch {
            subject: one(),
            cases: vec![Case {
                labels: vec![],
                is_default: false,
                body: vec![Stmt::Return(None)],
            }],
        }];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::UnlabeledCase)
        );
        b.stmts = vec![Stmt::Switch {
            subject: one(),
            cases: vec![],
        }];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
    }

    #[test]
    fn assert_checks_its_condition_and_message() {
        let mut b = Body::new();
        let l = int_local(&mut b);
        b.stmts = vec![
            Stmt::Declare {
                local: l,
                init: Some(one()),
            },
            Stmt::Assert {
                cond: read(l),
                message: Some(one()),
            },
        ];
        assert_eq!(kind_of(&b, MethodKind::Instance), None);
        // A local read in the message must be declared like any other.
        let mut b = Body::new();
        let l = int_local(&mut b);
        b.stmts = vec![Stmt::Assert {
            cond: one(),
            message: Some(read(l)),
        }];
        assert!(kind_of(&b, MethodKind::Instance).is_some());
    }

    #[test]
    fn invoke_super_goes_through_super_and_only_it_does() {
        let outer = dexrs_model::TypeId(5);
        let sup = || Expr::synth(ExprKind::Super, JType::Null);
        let outer_sup = || Expr::synth(ExprKind::OuterSuper(outer), JType::Null);
        let cases = [
            (
                call(
                    InvokeKind::Super,
                    Some(Expr::synth(ExprKind::OuterThis(outer), JType::Null)),
                ),
                Some(BodyErrorKind::InvokeSuperMismatch),
            ),
            (
                call(
                    InvokeKind::Super,
                    Some(Expr::synth(ExprKind::This, JType::Null)),
                ),
                Some(BodyErrorKind::InvokeSuperMismatch),
            ),
            (
                call(InvokeKind::Virtual, Some(sup())),
                Some(BodyErrorKind::InvokeSuperMismatch),
            ),
            (
                call(InvokeKind::Interface, Some(outer_sup())),
                Some(BodyErrorKind::InvokeSuperMismatch),
            ),
            (
                call(
                    InvokeKind::Super,
                    Some(Expr::synth(ExprKind::Lit(Literal::Null), JType::Null)),
                ),
                Some(BodyErrorKind::RawNode("invoke-super on another object")),
            ),
            (call(InvokeKind::Super, Some(sup())), None),
            (call(InvokeKind::Super, Some(outer_sup())), None),
            (call(InvokeKind::Direct, Some(sup())), None),
        ];
        for (e, want) in cases {
            let mut b = Body::new();
            b.stmts = vec![Stmt::Expr(e.clone())];
            assert_eq!(kind_of(&b, MethodKind::Instance), want, "{e:?}");
        }
        // `Outer.super` is a receiver only, never in static code.
        let mut b = Body::new();
        b.stmts = vec![Stmt::Expr(call(InvokeKind::Super, Some(outer_sup())))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::ThisInStaticContext)
        );
        b.stmts = vec![Stmt::Return(Some(outer_sup()))];
        assert_eq!(
            kind_of(&b, MethodKind::Instance),
            Some(BodyErrorKind::SuperNotReceiver)
        );
        // It may stand in constructor arguments, as `Outer.this` may.
        let mut arg = call(InvokeKind::Super, Some(outer_sup()));
        arg.ty = JType::INT;
        b.stmts = vec![Stmt::CtorCall {
            kind: crate::stmt::CtorKind::Super,
            outer: None,
            ctor: None,
            args: vec![arg],
            implicit: false,
        }];
        assert_eq!(kind_of(&b, MethodKind::Constructor), None);
    }

    #[test]
    fn sibling_scopes_may_declare_a_local_again() {
        let mut b = Body::new();
        let z = b.add_local(LocalDecl::param(JType::BOOLEAN)).unwrap();
        let v = int_local(&mut b);
        let declare = || Stmt::Declare {
            local: v,
            init: Some(one()),
        };
        b.stmts = vec![Stmt::If {
            cond: Expr::local(z, JType::BOOLEAN),
            then: vec![declare(), Stmt::Return(Some(read(v)))],
            else_: vec![declare(), Stmt::Return(Some(read(v)))],
        }];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        // Not while the first declaration is in scope, in the same block or an inner one.
        b.stmts = vec![declare(), declare()];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DeclaredTwice(v))
        );
        b.stmts = vec![declare(), Stmt::Nested(vec![declare()])];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::DeclaredTwice(v))
        );
        // Between the two, it is out of scope.
        b.stmts = vec![
            Stmt::Nested(vec![declare()]),
            Stmt::Return(Some(read(v))),
            Stmt::Nested(vec![declare()]),
        ];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::LocalOutOfScope(v))
        );
    }

    #[test]
    fn statements_are_numbered_in_pre_order() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        b.stmts = vec![Stmt::If {
            cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            then: vec![Stmt::Return(None)],
            else_: vec![Stmt::Return(Some(read(x)))],
        }];
        // The If is 0, the first return 1, the failing return 2.
        assert_eq!(verify(&b, MethodKind::Static).unwrap_err().stmt, 2);
        // An error in the If's own condition is the If's.
        b.stmts = vec![
            Stmt::Nested(vec![Stmt::Return(None)]),
            Stmt::If {
                cond: read(x),
                then: vec![Stmt::Return(None)],
                else_: vec![],
            },
        ];
        assert_eq!(verify(&b, MethodKind::Static).unwrap_err().stmt, 2);
        // An error a statement finds after its children is still its own: the `for`
        // update is checked after the body.
        b.stmts = vec![Stmt::For {
            init: vec![],
            cond: None,
            update: vec![one()],
            body: vec![Stmt::Break(None), Stmt::Break(None)],
            label: None,
        }];
        let e = verify(&b, MethodKind::Static).unwrap_err();
        assert_eq!((e.kind, e.stmt), (BodyErrorKind::NotAStatement, 0));
    }

    #[test]
    fn provenance_is_the_innermost_involved_expression() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        let sum = |p| {
            Expr::synth(
                ExprKind::Binary {
                    op: crate::expr::JBinOp::Add,
                    l: Box::new(one().with_prov(Some(prov(7)))),
                    r: Box::new(read(x)),
                },
                JType::INT,
            )
            .with_prov(p)
        };
        // The literal before the failing read is not involved.
        b.stmts = vec![Stmt::Return(Some(sum(None)))];
        assert_eq!(verify(&b, MethodKind::Static).unwrap_err().prov, None);
        // The enclosing expression is.
        b.stmts = vec![Stmt::Return(Some(sum(Some(prov(9)))))];
        assert_eq!(
            verify(&b, MethodKind::Static).unwrap_err().prov,
            Some(prov(9))
        );
        // A statement's own error after an expression with provenance carries none.
        b.stmts = vec![
            Stmt::Declare {
                local: x,
                init: Some(one().with_prov(Some(prov(3)))),
            },
            Stmt::Declare {
                local: x,
                init: Some(one().with_prov(Some(prov(4)))),
            },
        ];
        let e = verify(&b, MethodKind::Static).unwrap_err();
        assert_eq!(
            (e.kind, e.stmt, e.prov),
            (BodyErrorKind::DeclaredTwice(x), 1, None)
        );
    }

    #[test]
    fn types_nest_on_their_own_budget() {
        let list = dexrs_model::TypeId(1);
        // `n` levels: `List<List<..<Integer>..>>`.
        let integer = dexrs_model::TypeId(2);
        let nested = |n: usize| {
            let mut t = JType::class(integer);
            for _ in 1..n {
                t = JType::generic(list, vec![crate::ty::JTypeArg::Type(t)]);
            }
            t
        };
        assert!(nested(MAX_TYPE_DEPTH).fits_depth(MAX_TYPE_DEPTH));
        assert!(!nested(MAX_TYPE_DEPTH + 1).fits_depth(MAX_TYPE_DEPTH));
        let mut b = Body::new();
        let l = b.add_local(LocalDecl::var(nested(MAX_TYPE_DEPTH))).unwrap();
        b.stmts = vec![Stmt::Declare {
            local: l,
            init: None,
        }];
        assert_eq!(kind_of(&b, MethodKind::Static), None);
        b.locals[0].ty = nested(MAX_TYPE_DEPTH + 1);
        let e = verify(&b, MethodKind::Static).unwrap_err();
        assert_eq!((e.kind, e.stmt), (BodyErrorKind::TypeTooDeep, 0));
        // A type inside an expression.
        let mut b = Body::new();
        b.stmts = vec![Stmt::Return(Some(Expr::synth(
            ExprKind::Cast {
                ty: nested(MAX_TYPE_DEPTH + 1),
                e: Box::new(Expr::lit(Literal::Null, JType::Null)),
            },
            JType::Null,
        )))];
        assert_eq!(
            kind_of(&b, MethodKind::Static),
            Some(BodyErrorKind::TypeTooDeep)
        );
        // Array dimensions count as one level together.
        let mut many = JType::INT;
        for _ in 0..255 {
            many = many.array_of();
        }
        assert!(many.fits_depth(2));
        assert!(!many.fits_depth(1));
    }

    /// The two kinds of an enum constant with arguments `args` and local table `locals`,
    /// checked by [`verify_enum_constant`]: their results, which must agree.
    fn constant_result(args: Vec<Expr>, locals: Vec<LocalDecl>) -> Result<(), BodyError> {
        let field = crate::JEnumConstant {
            field: FieldId(1),
            args: args.clone(),
            body: None,
            locals: locals.clone(),
            annotations: Vec::new(),
            comments: Vec::new(),
        };
        let named = crate::JEnumConstantNamed {
            name: "SOFTWARE".into(),
            args,
            body: None,
            locals,
            annotations: Vec::new(),
            comments: Vec::new(),
        };
        let a = verify_enum_constant(JEnumConstantRef::Field(&field));
        let b = verify_enum_constant(JEnumConstantRef::Named(&named));
        assert_eq!(a, b, "both kinds of constant check alike");
        a
    }

    #[test]
    fn enum_constant_arguments_are_checked_as_static_code() {
        let kind = |args: Vec<Expr>, locals: Vec<LocalDecl>| {
            constant_result(args, locals).err().map(|e| e.kind)
        };
        // No arguments, and plain values.
        assert_eq!(kind(vec![], vec![]), None);
        assert_eq!(
            kind(vec![one(), Expr::lit(Literal::Null, JType::Null)], vec![]),
            None
        );
        // The arguments run in the static initialiser: no `this`.
        let this = Expr::synth(ExprKind::This, JType::Null);
        assert_eq!(
            kind(vec![one(), this], vec![]),
            Some(BodyErrorKind::ThisInStaticContext)
        );
        // A lambda declares its parameters; a variable nothing declares fails.
        let x = LocalId(0);
        let lambda = |body: LambdaBody| {
            Expr::synth(
                ExprKind::Lambda {
                    params: vec![x],
                    typed_params: false,
                    body,
                    origin: crate::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
                },
                JType::Null,
            )
        };
        let int_var = || vec![LocalDecl::var(JType::INT)];
        assert_eq!(
            kind(vec![lambda(LambdaBody::Expr(Box::new(read(x))))], int_var()),
            None
        );
        assert_eq!(
            kind(vec![read(x)], int_var()),
            Some(BodyErrorKind::UndeclaredLocal(x))
        );
        assert_eq!(
            kind(vec![read(x)], vec![]),
            Some(BodyErrorKind::UnknownLocal(x))
        );
        // Statements of a lambda body are checked, and numbered from 0.
        let prov = Provenance {
            method: dexrs_model::MethodId(3),
            at: dexrs_model::CodeUnit(0x12),
        };
        let block = lambda(LambdaBody::Block(vec![
            Stmt::Expr(read(x)),
            Stmt::Break(None),
        ]));
        let e = constant_result(vec![block], int_var()).unwrap_err();
        assert_eq!(
            (e.kind, e.stmt, e.prov),
            (BodyErrorKind::BreakOutsideLoop, 1, None)
        );
        // An error in an expression names the innermost provenance.
        let this = Expr::synth(ExprKind::This, JType::Null);
        let e = constant_result(vec![one(), this.with_prov(Some(prov))], vec![]).unwrap_err();
        assert_eq!(
            (e.kind, e.stmt, e.prov),
            (BodyErrorKind::ThisInStaticContext, 0, Some(prov))
        );
        // Raw nodes, depth and the local table's types.
        let raw = Expr::synth(
            ExprKind::MethodHandleConst(dexrs_model::MethodHandleId {
                dex: dexrs_model::DexId(0),
                index: dexrs_model::MethodHandleIdx(0),
            }),
            JType::Null,
        );
        assert_eq!(
            kind(vec![raw], vec![]),
            Some(BodyErrorKind::RawNode("const-method-handle"))
        );
        let mut deep = one();
        for _ in 0..=MAX_DEPTH {
            deep = Expr::synth(
                ExprKind::Unary {
                    op: crate::expr::JUnOp::Neg,
                    e: Box::new(deep),
                },
                JType::INT,
            );
        }
        assert_eq!(kind(vec![deep], vec![]), Some(BodyErrorKind::TooDeep));
        let mut too_deep = JType::class(dexrs_model::TypeId(2));
        for _ in 0..MAX_TYPE_DEPTH {
            too_deep = JType::generic(
                dexrs_model::TypeId(1),
                vec![crate::ty::JTypeArg::Type(too_deep)],
            );
        }
        assert_eq!(
            kind(vec![], vec![LocalDecl::var(too_deep)]),
            Some(BodyErrorKind::TypeTooDeep)
        );
    }

    #[test]
    fn errors_name_the_statement_and_provenance() {
        let mut b = Body::new();
        let x = int_local(&mut b);
        let prov = Provenance {
            method: dexrs_model::MethodId(3),
            at: dexrs_model::CodeUnit(0x12),
        };
        b.stmts = vec![
            Stmt::Comment("a".into()),
            Stmt::Return(Some(read(x).with_prov(Some(prov)))),
        ];
        let e = verify(&b, MethodKind::Static).unwrap_err();
        assert_eq!(e.stmt, 1);
        assert_eq!(e.prov, Some(prov));
        assert_eq!(
            e.to_string(),
            "local l0 is used before its declaration at statement #1 (method 3 @0012)"
        );
    }
}
