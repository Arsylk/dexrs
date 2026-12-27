//! `check_kotlin` and Kotlin legalise (`docs/KOTLIN.md` §3.3): the Kotlin counterpart of
//! `dexrs_idioms::check_types` and of Java's legalise pass, for the units that print as
//! Kotlin.
//!
//! The checker types each printed expression as kotlinc types its text ([`kotlin_type`]) and
//! fails a body that kotlinc would reject or that would bind to another member than the AST:
//!
//! - assignments, initialisers, returns, arguments and array elements fit their slot without
//!   implicit primitive widening (an integer literal adapts to an expected `Long`, `Short` or
//!   `Byte` where it fits, as kotlinc's literal typing does), boxing into a supertype of the
//!   box, invariant arrays, and nullability: `T?` never into `T`, platform types both ways;
//! - operators by Kotlin's member functions: `Char` is not a number (`Char + Int` is a
//!   `Char`, `Char - Char` an `Int`, nothing else mixes a `Char` with a number), `and`, `or`,
//!   `xor`, `inv()` and the shifts exist only on `Int` and `Long` (and the logical ones on
//!   `Boolean`), a shift distance is an `Int`, `==` needs two operands of the same primitive
//!   kind, `===` on two incompatible types is rejected, and a `String` concatenation needs a
//!   `String` on its left;
//! - conditions are non-null `Boolean`s; an array index is an `Int`; `throw`,
//!   `synchronized`, a dereference and an operator call need a value that is not `T?`;
//! - smart casts follow kotlinc's stability rule (`docs/KOTLIN.md` §4.13): a local not
//!   assigned between the test and the use and not assigned inside a lambda;
//! - the result types of `if`, `when` and `try` expressions are the join of their branches;
//! - overload resolution (`docs/KOTLIN.md` §5.6): a call whose printed name, with the
//!   printed argument types, selects another member of the receiver's type, or more than
//!   one, fails with `kotlin: overload`.
//!
//! Only what is surely wrong fails: a type the rules cannot decide (a type variable, a
//! hierarchy beyond the loaded classes) passes.
//!
//! Legalise ([`legalise`]) runs the same typing in a collecting mode and adds only what
//! kotlinc needs: the explicit conversions of the primitive widenings Java does implicitly,
//! `!!` at a dereference or an unboxing of a value printed `T?`, `!!` on the boxed operand
//! of a primitive `==`, the expansion of a compound assignment Kotlin cannot write, the
//! hoisting of assignments used as values, the SAM constructor of an ambiguous lambda
//! argument, the getter call where a Java field would capture property syntax, casts that
//! select the called overload, and the Kotlin facts of every local (`LocalDecl::kotlin`).

mod checker;
mod flow;
mod generic_read;
mod hoist;
mod kty;
mod legalise;
mod names;
mod overload;
mod param_null;
mod super_null;
mod typing;

use std::cell::RefCell;
use std::fmt;

use dexrs_ast::{Body, Expr, KType, Provenance};
use dexrs_idioms::Scope;
use dexrs_ir::{Fuel, FuelExhausted};

/// Maximum number of DEX classes retained in the per-thread `OverloadCache::by_class` across
/// units of the same `Program`/`Plan` (bounds memory to < 1 MiB per worker thread).
const MAX_CACHED_CLASSES: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProgramCacheKey {
    program_id: u64,
    program_finished: bool,
    dex_count: usize,
    plan_id: u64,
}

#[derive(Default)]
struct ThreadCheckCache {
    program_key: Option<ProgramCacheKey>,
    known: Option<kty::Known>,
    overload: RefCell<overload::OverloadCache>,
}

thread_local! {
    static CHECK_CACHE: RefCell<Option<ThreadCheckCache>> = const { RefCell::new(None) };
}

/// RAII lease on the per-thread `Known` + `OverloadCache` (panic-safe and re-entrancy-safe:
/// nested calls get a fresh local cache instead of double-borrowing).
pub(crate) struct CacheLease {
    inner: ThreadCheckCache,
    known: kty::Known,
    return_to_tls: bool,
}

impl CacheLease {
    fn for_program_plan(program: &dexrs_model::Program<'_>, plan: &dexrs_idioms::Plan) -> Self {
        let pkey = ProgramCacheKey {
            program_id: program.instance_id(),
            program_finished: program.is_finished(),
            dex_count: program.dex_count(),
            plan_id: plan.instance_id(),
        };
        let mut cache = CHECK_CACHE
            .with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()))
            .unwrap_or_default();
        let known = if cache.program_key == Some(pkey) {
            cache.overload.get_mut().reset_for_unit(MAX_CACHED_CLASSES);
            cache.known.unwrap_or_else(|| {
                let k = kty::Known::of(program);
                cache.known = Some(k);
                k
            })
        } else {
            let k = kty::Known::of(program);
            cache.known = Some(k);
            cache.overload.get_mut().clear_all();
            cache.program_key = Some(pkey);
            k
        };
        Self {
            inner: cache,
            known,
            return_to_tls: true,
        }
    }

    pub(crate) fn for_scope(scope: &Scope<'_>) -> Self {
        Self::for_program_plan(scope.program(), scope.facts().plan)
    }

    pub(crate) fn for_legalise(facts: &dexrs_idioms::UnitFacts<'_>) -> Self {
        Self::for_program_plan(facts.program, facts.plan)
    }

    #[inline]
    pub(crate) const fn known(&self) -> kty::Known {
        self.known
    }

    #[inline]
    pub(crate) fn overload(&self) -> &RefCell<overload::OverloadCache> {
        &self.inner.overload
    }
}

impl Drop for CacheLease {
    fn drop(&mut self) {
        if self.return_to_tls {
            let cache = std::mem::take(&mut self.inner);
            CHECK_CACHE.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    *g = Some(cache);
                }
            });
        }
    }
}

pub use legalise::{legalise, null_vararg_is_empty};
pub use names::kotlin_member_name;
pub use typing::cast_prints_non_null;

/// What [`check_kotlin`] found wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum KotlinTypeErrorKind {
    /// A value does not fit the variable, local or property it is assigned to.
    Assignment,
    /// An argument does not fit its parameter (by index among the arguments).
    Argument {
        /// The argument's index.
        index: u32,
    },
    /// A returned value does not fit the function's return type.
    Return,
    /// A condition is not a non-null `Boolean`.
    Condition,
    /// An operand does not fit its operator: no Kotlin member or extension takes it.
    Operand,
    /// `==` on two primitive operands of different kinds, or `===` on incompatible types.
    Equality,
    /// An array index is not an `Int`, or the indexed value not an array.
    Index,
    /// A thrown value is not a non-null `Throwable`.
    Throw,
    /// A cast Kotlin cannot write.
    Cast,
    /// A value printed `T?` is dereferenced, unboxed or passed where `T` is required.
    Nullability,
    /// The printed call binds to another member than the AST's, or to more than one
    /// (`docs/KOTLIN.md` §5.6); the fallback reason is `kotlin: overload`.
    Overload,
    /// A variable printed `T?` whose value is a platform value is used in a non-null slot
    /// that is not a dereference (`docs/KOTLIN.md` §5.3); the fallback reason is
    /// `kotlin: platform value needs a type`.
    PlatformNeedsType,
    /// An assignment used as a value where legalise could not hoist it (`docs/KOTLIN.md`
    /// §3.3); the fallback reason is `kotlin: conditional assignment`.
    ConditionalAssignment,
    /// A construct the Kotlin printer has no form for; the value is the whole fallback
    /// reason, `no Kotlin form: <construct>`.
    NoKotlinForm(&'static str),
    /// The work budget ran out before the check finished; the fallback reason is `budget`.
    Budget,
    /// An AST row refused after its plan check held: the method's log holds
    /// `kotlin: plan mismatch: ..` (`docs/KOTLIN.md` §6.2). The method prints at the bytecode
    /// tier; the fallback reason is `kotlin: plan mismatch`.
    PlanMismatch,
}

impl fmt::Display for KotlinTypeErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assignment => f.write_str("incompatible assignment"),
            Self::Argument { index } => write!(f, "incompatible argument {index}"),
            Self::Return => f.write_str("incompatible return value"),
            Self::Condition => f.write_str("condition is not a non-null Boolean"),
            Self::Operand => f.write_str("bad operand type"),
            Self::Equality => f.write_str("equality not applicable"),
            Self::Index => f.write_str("bad array access"),
            Self::Throw => f.write_str("thrown value is not a non-null Throwable"),
            Self::Cast => f.write_str("cast Kotlin cannot write"),
            Self::Nullability => f.write_str("nullable value where a non-null one is required"),
            Self::Overload => f.write_str("the printed call binds to another member"),
            Self::PlatformNeedsType => f.write_str("platform value needs a type"),
            Self::ConditionalAssignment => f.write_str("assignment used as a value"),
            Self::NoKotlinForm(r) => f.write_str(r),
            Self::Budget => f.write_str("the typing budget ran out"),
            Self::PlanMismatch => f.write_str("an AST row refused after its plan check held"),
        }
    }
}

/// A body that fails [`check_kotlin`]: what, where, and the Kotlin types involved.
///
/// `docs/KOTLIN.md` §3.3 writes the checker's result as `dexrs_idioms::TypeError`; that type
/// cannot carry the Kotlin fallback reasons and its kinds are another crate's, so the checker
/// has this one, with the same fields and the same [`fallback_reason`](Self::fallback_reason).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KotlinTypeError {
    /// What is wrong.
    pub kind: KotlinTypeErrorKind,
    /// The pre-order index of the statement holding it, as `dexrs_idioms::TypeError` counts
    /// statements (lambda bodies and the blocks of Kotlin expressions included).
    pub stmt: u32,
    /// The provenance of the offending expression, or of the nearest enclosing one that has
    /// one.
    pub prov: Option<Provenance>,
    /// The Kotlin type required, when one is.
    pub expected: Option<Box<KType>>,
    /// The Kotlin type found.
    pub found: Option<Box<KType>>,
}

impl KotlinTypeError {
    /// The fallback reason the pipeline records for it (`docs/DECOMPILE.md` §11,
    /// `docs/KOTLIN.md` §3.3, §5.3, §5.6): `budget`, `kotlin: overload`,
    /// `kotlin: platform value needs a type`, `kotlin: conditional assignment`, the
    /// `no Kotlin form: ..` reason, or `types`.
    #[must_use]
    pub const fn fallback_reason(&self) -> &'static str {
        match self.kind {
            KotlinTypeErrorKind::Budget => "budget",
            KotlinTypeErrorKind::Overload => "kotlin: overload",
            KotlinTypeErrorKind::PlatformNeedsType => "kotlin: platform value needs a type",
            KotlinTypeErrorKind::ConditionalAssignment => "kotlin: conditional assignment",
            KotlinTypeErrorKind::NoKotlinForm(r) => r,
            KotlinTypeErrorKind::PlanMismatch => "kotlin: plan mismatch",
            _ => "types",
        }
    }
}

impl fmt::Display for KotlinTypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at statement {}", self.kind, self.stmt)?;
        if let Some(p) = self.prov {
            write!(f, " ({p})")?;
        }
        Ok(())
    }
}

impl std::error::Error for KotlinTypeError {}

/// Checks `body` under Kotlin's typing of its printed form (see the module documentation).
/// `scope` gives the class, the method and its return type, as finish builds it for
/// `dexrs_idioms::check_types` (`Scope::for_method`, so that the method's Kotlin declaration,
/// `MethodAst::kotlin`, is found); the local table is `body`'s. The check runs under a budget
/// of `dexrs_idioms::STEPS_BASE` plus `dexrs_idioms::STEPS_PER_NODE` per node of the body.
///
/// # Errors
///
/// The first [`KotlinTypeError`] in statement order.
pub fn check_kotlin(body: &Body, scope: &Scope<'_>) -> Result<(), KotlinTypeError> {
    let mut fuel = Fuel::new(typing::default_steps(checker::node_count(&body.stmts)));
    check_kotlin_with_fuel(body, scope, &mut fuel)
}

/// [`check_kotlin`], charging `fuel` one work unit per node typed and per step of subtyping
/// and overload search. When the fuel runs out the check fails with
/// [`KotlinTypeErrorKind::Budget`] (unless it found an error before) and the fuel is empty.
///
/// # Errors
///
/// As [`check_kotlin`].
pub fn check_kotlin_with_fuel(
    body: &Body,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> Result<(), KotlinTypeError> {
    if logs_plan_mismatch(scope) {
        return Err(KotlinTypeError {
            kind: KotlinTypeErrorKind::PlanMismatch,
            stmt: 0,
            prov: None,
            expected: None,
            found: None,
        });
    }
    let scope = scope.with_locals(&body.locals);
    let lease = CacheLease::for_scope(&scope);
    let cx = typing::Cx::new_with_cache(
        &scope,
        &body.locals,
        &body.stmts,
        lease.known(),
        lease.overload(),
        fuel.remaining(),
    );
    let r = checker::check_body(&cx, &body.stmts);
    cx.settle(r, fuel)
}

/// Whether the scope's method logs a `kotlin: plan mismatch: ..` refusal: an AST row
/// (a coroutine row, a Compose row) that refused after its plan check held
/// (`docs/KOTLIN.md` §6.2). Such a method prints at the bytecode tier, never in the form the
/// row left it in (a suspend function in its JVM form, a builder's inlined library body).
fn logs_plan_mismatch(scope: &Scope<'_>) -> bool {
    let Some(m) = scope.method() else {
        return false;
    };
    let ma = match (scope.index(), scope.unit()) {
        (Some(index), _) => index.method(m).map(|(_, ma)| ma),
        (None, Some(unit)) => unit.method(m).map(|(_, ma)| ma),
        (None, None) => None,
    };
    ma.is_some_and(|ma| {
        ma.kotlin_log.iter().any(|(_, l)| {
            matches!(l, dexrs_ast::KLog::Refused(r) if r.starts_with("kotlin: plan mismatch:"))
        })
    })
}

/// Checks an expression outside a body (a property or field initialiser, an enum entry's
/// argument) and, with `target`, its fit into a slot of that Kotlin type. The scope's local
/// table is the initialiser's. The budget is as [`check_kotlin`]'s, over the expression.
///
/// # Errors
///
/// The first [`KotlinTypeError`] found.
pub fn check_kotlin_expr(
    expr: &Expr,
    target: Option<&KType>,
    scope: &Scope<'_>,
) -> Result<(), KotlinTypeError> {
    let mut fuel = Fuel::new(typing::default_steps(checker::expr_node_count(expr)));
    let lease = CacheLease::for_scope(scope);
    let cx = typing::Cx::with_known_and_cache(
        scope,
        scope.locals(),
        lease.known(),
        lease.overload(),
        fuel.remaining(),
    );
    let r = checker::check_expr(&cx, expr, target);
    cx.settle(r, &mut fuel)
}

/// The Kotlin type kotlinc gives the printed form of `expr`: its static type with Kotlin's
/// nullability (`KType::nullable`, and `KType::flexible` for a platform type). Smart casts
/// of the enclosing body are not included (they need the body; [`check_kotlin`] applies
/// them). A type the rules cannot decide is the expression's Java type as a platform type.
/// The query runs under a budget proportional to the expression.
#[must_use]
pub fn kotlin_type(expr: &Expr, scope: &Scope<'_>) -> KType {
    let mut fuel = Fuel::new(typing::default_steps(checker::expr_node_count(expr)));
    kotlin_type_with_fuel(expr, scope, &mut fuel)
        .unwrap_or_else(|_| KType::platform(expr.ty.clone()))
}

/// [`kotlin_type`], charging `fuel`.
///
/// # Errors
///
/// [`FuelExhausted`] when the fuel runs out before the type is decided; the fuel is then
/// empty.
pub fn kotlin_type_with_fuel(
    expr: &Expr,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> Result<KType, FuelExhausted> {
    let cx = typing::Cx::new(scope, scope.locals(), &[], fuel.remaining());
    let env = flow::Env::empty();
    let k = cx.ty(expr, &env);
    cx.charge_to(fuel)?;
    Ok(kty::to_ktype(&k))
}
