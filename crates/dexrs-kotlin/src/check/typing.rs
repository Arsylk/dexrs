//! The Kotlin typing of a printed expression (`docs/KOTLIN.md` §3.3): what kotlinc gives
//! the text the Kotlin printer writes for each node.
//!
//! The typing follows Kotlin, not Java: an integer literal adapts to an expected `Long`,
//! `Short` or `Byte`; `Char + Int` is a `Char` and `Char - Char` an `Int`; `Byte + Byte` and
//! `-x` on a `Short` are `Int`; a reference cast `x as T?` is nullable unless its operand
//! prints non-null (`x as T`, see [`cast_prints_non_null`]); a primitive cast is the
//! conversion call (`.toLong()`, `.code`). Nullability comes from Kotlin facts only: a
//! Kotlin callee's or field's metadata slot ([`UnitSignatures::kotlin_method`],
//! [`UnitSignatures::kotlin_field`]), a local's declared Kotlin type, and the smart casts
//! of the enclosing code ([`Env`]); a Java member gives a platform type. The dataflow fact
//! of `docs/KOTLIN.md` §2.3 is not kotlinc's typing and is not read here.
//!
//! [`UnitSignatures::kotlin_method`]: dexrs_types::UnitSignatures::kotlin_method
//! [`UnitSignatures::kotlin_field`]: dexrs_types::UnitSignatures::kotlin_field

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, Hasher};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, KNull, Literal, LocalDecl, LocalId,
    LocalRole, MethodAst, PropRef, PropertyId, Stmt, WhenCond,
};
use dexrs_idioms::Scope;
use dexrs_ir::{Fuel, FuelExhausted, InvokeTarget};
use dexrs_model::{FieldId, InvokeKind, MethodId, Prim, Program, TypeId};
use dexrs_types::{KotlinDecl, Nullability};

use super::flow::{
    BodyStability, Env, Fact, collect_assigned_in_expr, collect_assigned_in_stmts,
    collect_body_stability, facts_of, stmts_can_complete_normally,
};
use super::kty::{
    KTy, Known, MAX_ARRAY_DIMS, Null, is_number, join_types, of_jtype, of_ktype, promoted,
};
use super::overload::OverloadCache;
use super::{KotlinTypeError, KotlinTypeErrorKind};

/// Fast non-cryptographic hasher (`FxHash`) for internal pointer/id lookup tables.
#[derive(Default)]
pub(crate) struct FxHasher {
    hash: u64,
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        while let Some((&chunk, rest)) = bytes.split_first_chunk::<8>() {
            self.hash = (self.hash.rotate_left(5) ^ u64::from_ne_bytes(chunk)).wrapping_mul(K);
            bytes = rest;
        }
        for &b in bytes {
            self.hash = (self.hash.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        self.hash = (self.hash.rotate_left(5) ^ u64::from(i)).wrapping_mul(K);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        self.hash = (self.hash.rotate_left(5) ^ i).wrapping_mul(K);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

/// [`BuildHasher`] for [`FxHasher`].
#[derive(Clone, Copy, Default)]
pub(crate) struct FxBuildHasher;

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;

    #[inline]
    fn build_hasher(&self) -> FxHasher {
        FxHasher::default()
    }
}

/// Internal `HashMap` backed by [`FxHasher`].
pub(crate) type FxHashMap<K, V> = HashMap<K, V, FxBuildHasher>;

/// Borrowed (unit/class-shared) or owned (single-query) [`OverloadCache`].
pub(crate) enum SharedOverloadCache<'s> {
    Borrowed(&'s RefCell<OverloadCache>),
    Owned(RefCell<OverloadCache>),
}

impl SharedOverloadCache<'_> {
    #[inline]
    pub(crate) fn as_ref_cell(&self) -> &RefCell<OverloadCache> {
        match self {
            Self::Borrowed(c) => c,
            Self::Owned(c) => c,
        }
    }
}

/// How deep the typing of one expression follows its operands; past it the expression is
/// undecided. Twice what `dexrs_ast::verify` accepts, as for Java.
pub(crate) const TYPE_DEPTH: usize = 2 * dexrs_ast::MAX_DEPTH;

/// The work units a query without fuel of its own spends at most per node it types, and
/// besides (as `dexrs_idioms::STEPS_PER_NODE` and `STEPS_BASE`).
pub(crate) const STEPS_PER_NODE: u64 = 64;
/// See [`STEPS_PER_NODE`].
pub(crate) const STEPS_BASE: u64 = 4_096;

/// The budget of a query over `nodes` nodes.
pub(crate) fn default_steps(nodes: usize) -> u64 {
    let nodes = u64::try_from(nodes).unwrap_or(u64::MAX);
    STEPS_BASE.saturating_add(STEPS_PER_NODE.saturating_mul(nodes))
}

/// Read-only view of the enclosing method's header (for both `check_kotlin`, which has the
/// whole `UnitAst`, and `legalise`, which mutably borrows `m.body` while reading `m`'s header).
#[derive(Clone, Copy)]
pub(crate) struct MethodView<'m> {
    pub(crate) id: MethodId,
    pub(crate) kind: dexrs_ast::MethodKind,
    pub(crate) is_private: bool,
    pub(crate) params: &'m [dexrs_ast::JParam],
    pub(crate) kotlin: Option<&'m dexrs_ast::KotlinFunDecl>,
    pub(crate) hidden: bool,
    /// `MethodAst::kotlin_ret_non_null`.
    pub(crate) ret_non_null: bool,
}

impl<'m> MethodView<'m> {
    pub(crate) fn of(m: &'m MethodAst) -> Self {
        Self {
            id: m.id,
            kind: m.kind,
            is_private: m.access.is_private(),
            params: &m.params,
            kotlin: m.kotlin.as_deref(),
            hidden: m.hidden.is_some(),
            ret_non_null: m.kotlin_ret_non_null,
        }
    }
}

/// The context of one typing run: the scope, the local table, the declared Kotlin types of
/// the locals, stability facts, a work budget and a memo of typed nodes.
pub(crate) struct Cx<'s, 'a> {
    /// The scope of the code.
    pub(crate) scope: &'s Scope<'a>,
    /// The well-known classes.
    pub(crate) known: Known,
    /// The local table.
    pub(crate) locals: &'s [LocalDecl],
    /// The method whose body this is, when the scope or legalise supplies one.
    pub(crate) method: Option<MethodView<'s>>,
    /// The method's Kotlin facts from `UnitSignatures`.
    pub(crate) decl: Option<&'a KotlinDecl>,
    /// Per local, the Kotlin type the checker learnt from its declaration (an inferred
    /// `val x = e` takes `e`'s type).
    declared: RefCell<Vec<Option<KTy>>>,
    /// Per local, the index of the parameter it is among the method's parameters.
    params: Vec<Option<usize>>,
    /// Per local, assignment stability facts across the body.
    stability: Cow<'s, BodyStability>,
    /// Initial budget, for computing spent fuel.
    initial: u64,
    /// Work units left.
    budget: Cell<u64>,
    /// Whether the budget ran out.
    out: Cell<bool>,
    /// Next version id for derived [`Env`]s.
    env_ver: Cell<u32>,
    /// Monotonic epoch bumped whenever `declared` is mutated (`declare` / `clear_declared`),
    /// included in `memo`'s key so `clear_declared()` / `declare()` never serve stale entries.
    declared_epoch: Cell<u32>,
    /// Typed nodes, by address, [`Env::version`], and `declared_epoch`.
    memo: RefCell<FxHashMap<(usize, u32, u32), KTy>>,
    /// Shared overload-resolution cache (per class/unit in legalise, per query in checker).
    overload_cache: SharedOverloadCache<'s>,
    /// What legalise found the locals' own types have to be (`generic_read`).
    retypes: RefCell<Retypes>,
}

/// The locals whose uses need another type than the local has.
#[derive(Clone, Debug, Default)]
pub(crate) struct Retypes {
    /// Read as `T?` in a slot that needs `T`.
    pub(crate) non_null: BTreeSet<LocalId>,
    /// Read as `l as T?` in a slot that needs `T`: the type, `None` when there are several.
    pub(crate) casts: BTreeMap<LocalId, Option<JType>>,
    /// Typed `T` by the initialiser and assigned a `T?`.
    pub(crate) nullable: BTreeSet<LocalId>,
}

impl Retypes {
    pub(crate) fn is_empty(&self) -> bool {
        self.non_null.is_empty() && self.casts.is_empty() && self.nullable.is_empty()
    }
}

impl<'s, 'a> Cx<'s, 'a> {
    /// A context over `scope`, local table `locals` and body statements `stmts`, with
    /// `units` work units.
    pub(crate) fn new(
        scope: &'s Scope<'a>,
        locals: &'s [LocalDecl],
        stmts: &[Stmt],
        units: u64,
    ) -> Self {
        let program = scope.program();
        let known = Known::of(program);
        if units == 0 {
            return Self::exhausted_empty(
                scope,
                known,
                locals,
                SharedOverloadCache::Owned(RefCell::new(OverloadCache::default())),
            );
        }
        let mut left = units;
        let mut exhausted = false;
        let stability = if stmts.is_empty() {
            BodyStability::default()
        } else {
            collect_body_stability(stmts, locals.len(), &mut || match left.checked_sub(1) {
                Some(n) if !exhausted => {
                    left = n;
                    true
                }
                _ => {
                    left = 0;
                    exhausted = true;
                    false
                }
            })
        };
        Self::build(
            scope,
            known,
            locals,
            None,
            Cow::Owned(stability),
            SharedOverloadCache::Owned(RefCell::new(OverloadCache::default())),
            units,
            left,
            exhausted,
        )
    }

    /// Like [`new`](Self::new), but reuses precomputed `known` and `overload_cache`.
    pub(crate) fn new_with_cache(
        scope: &'s Scope<'a>,
        locals: &'s [LocalDecl],
        stmts: &[Stmt],
        known: Known,
        overload_cache: &'s RefCell<OverloadCache>,
        units: u64,
    ) -> Self {
        if units == 0 {
            return Self::exhausted_empty(
                scope,
                known,
                locals,
                SharedOverloadCache::Borrowed(overload_cache),
            );
        }
        let mut left = units;
        let mut exhausted = false;
        let stability = if stmts.is_empty() {
            BodyStability::default()
        } else {
            collect_body_stability(stmts, locals.len(), &mut || match left.checked_sub(1) {
                Some(n) if !exhausted => {
                    left = n;
                    true
                }
                _ => {
                    left = 0;
                    exhausted = true;
                    false
                }
            })
        };
        Self::build(
            scope,
            known,
            locals,
            None,
            Cow::Owned(stability),
            SharedOverloadCache::Borrowed(overload_cache),
            units,
            left,
            exhausted,
        )
    }

    /// A context for standalone expression legalisation reusing precomputed `known` and
    /// `overload_cache` across all passes on the expression.
    pub(crate) fn with_known_and_cache(
        scope: &'s Scope<'a>,
        locals: &'s [LocalDecl],
        known: Known,
        overload_cache: &'s RefCell<OverloadCache>,
        units: u64,
    ) -> Self {
        if units == 0 {
            return Self::exhausted_empty(
                scope,
                known,
                locals,
                SharedOverloadCache::Borrowed(overload_cache),
            );
        }
        Self::build(
            scope,
            known,
            locals,
            None,
            Cow::Owned(BodyStability::default()),
            SharedOverloadCache::Borrowed(overload_cache),
            units,
            units,
            false,
        )
    }

    /// A context reusing precomputed `stability`, `known`, and `overload_cache` (for multi-pass
    /// legalise without rescanning the body or rebuilding `Known` / `OverloadCache` on each pass),
    /// supplying `method` directly so legalise sees the enclosing method's parameters, `kind` and
    /// `KotlinFunDecl` even when `scope` has no immutable `UnitAst` borrow.
    pub(crate) fn with_stability_method_and_cache(
        scope: &'s Scope<'a>,
        locals: &'s [LocalDecl],
        stability: &'s BodyStability,
        method: Option<MethodView<'s>>,
        known: Known,
        overload_cache: &'s RefCell<OverloadCache>,
        units: u64,
    ) -> Self {
        if units == 0 {
            return Self::exhausted_empty(
                scope,
                known,
                locals,
                SharedOverloadCache::Borrowed(overload_cache),
            );
        }
        Self::build(
            scope,
            known,
            locals,
            method,
            Cow::Borrowed(stability),
            SharedOverloadCache::Borrowed(overload_cache),
            units,
            units,
            false,
        )
    }

    fn exhausted_empty(
        scope: &'s Scope<'a>,
        known: Known,
        locals: &'s [LocalDecl],
        overload_cache: SharedOverloadCache<'s>,
    ) -> Self {
        Self {
            scope,
            known,
            locals,
            method: None,
            decl: None,
            declared: RefCell::new(Vec::new()),
            params: Vec::new(),
            stability: Cow::Owned(BodyStability::default()),
            initial: 0,
            budget: Cell::new(0),
            out: Cell::new(true),
            env_ver: Cell::new(1),
            declared_epoch: Cell::new(0),
            memo: RefCell::new(FxHashMap::default()),
            overload_cache,
            retypes: RefCell::new(Retypes::default()),
        }
    }

    #[allow(clippy::too_many_arguments, reason = "internal Cx constructor")]
    fn build(
        scope: &'s Scope<'a>,
        known: Known,
        locals: &'s [LocalDecl],
        explicit_method: Option<MethodView<'s>>,
        stability: Cow<'s, BodyStability>,
        overload_cache: SharedOverloadCache<'s>,
        initial: u64,
        left: u64,
        exhausted: bool,
    ) -> Self {
        let method = explicit_method.or_else(|| {
            scope
                .method()
                .and_then(|m| find_method(scope, m))
                .map(MethodView::of)
        });
        let decl = scope.method().and_then(|m| scope.sigs().kotlin_method(m));
        let mut params = vec![None; locals.len()];
        if let Some(m) = method {
            for (i, p) in m.params.iter().enumerate() {
                if let Some(slot) = params.get_mut(p.local.index()) {
                    *slot = Some(i);
                }
            }
        }
        Self {
            scope,
            known,
            locals,
            method,
            decl,
            declared: RefCell::new(vec![None; locals.len()]),
            params,
            stability,
            initial,
            budget: Cell::new(left),
            out: Cell::new(exhausted),
            env_ver: Cell::new(1),
            declared_epoch: Cell::new(0),
            memo: RefCell::new(FxHashMap::default()),
            overload_cache,
            retypes: RefCell::new(Retypes::default()),
        }
    }

    /// The program's Kotlin facts.
    pub(crate) fn kotlin_program(&self) -> Option<&'a crate::plan::KotlinProgram> {
        self.scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
            .map(|p| &p.program)
    }

    /// Notes that local `l`, read as `T?`, is needed as `T`.
    pub(crate) fn want_non_null(&self, l: LocalId) {
        self.retypes.borrow_mut().non_null.insert(l);
    }

    /// Notes that local `l`, read as `l as ty?`, is needed as `ty`.
    pub(crate) fn want_type(&self, l: LocalId, ty: &JType) {
        self.retypes
            .borrow_mut()
            .casts
            .entry(l)
            .and_modify(|t| {
                if t.as_ref() != Some(ty) {
                    *t = None;
                }
            })
            .or_insert_with(|| Some(ty.clone()));
    }

    /// Notes that local `l`, whose initialiser gives it a non-null type, is assigned a `T?`.
    pub(crate) fn want_nullable(&self, l: LocalId) {
        self.retypes.borrow_mut().nullable.insert(l);
    }

    /// What was noted.
    pub(crate) fn take_retypes(&self) -> Retypes {
        self.retypes.take()
    }

    /// Whether [`want_non_null`](Self::want_non_null) named `l`.
    pub(crate) fn is_non_null_wanted(&self, l: LocalId) -> bool {
        self.retypes.borrow().non_null.contains(&l)
    }

    /// Drops the locals named by [`want_non_null`](Self::want_non_null) that `keep` refuses;
    /// whether any is left.
    pub(crate) fn retain_non_null_wanted(&self, keep: impl Fn(LocalId) -> bool) -> bool {
        let mut w = self.retypes.borrow_mut();
        w.non_null.retain(|l| keep(*l));
        !w.non_null.is_empty()
    }

    /// The program.
    pub(crate) fn program(&self) -> &'a Program<'a> {
        self.scope.program()
    }

    /// The shared overload-resolution cache.
    #[inline]
    pub(crate) fn overload_cache(&self) -> &RefCell<OverloadCache> {
        self.overload_cache.as_ref_cell()
    }

    /// Remaining work units in this context's budget.
    #[inline]
    pub(crate) fn budget_remaining(&self) -> u64 {
        self.budget.get()
    }

    /// A fresh monotonic version number for [`Env`].
    pub(crate) fn next_env_version(&self) -> u32 {
        let v = self.env_ver.get();
        self.env_ver.set(v.wrapping_add(1).max(1));
        v
    }

    /// Clears the expression-type memo (called by mutating legalise passes whenever an AST node
    /// is rewritten in place so stale pointer entries and freed-address ABA reuse cannot occur).
    pub(crate) fn clear_memo(&self) {
        self.memo.borrow_mut().clear();
    }

    /// Resets per-local declared types learnt during a pass and bumps `declared_epoch` so
    /// cached expression types from earlier declarations cannot be reused.
    pub(crate) fn clear_declared(&self) {
        self.declared.borrow_mut().fill(None);
        let next = self.declared_epoch.get().wrapping_add(1);
        self.declared_epoch.set(next);
        if next == 0 {
            self.clear_memo();
        }
    }

    /// Whether local `l` is eligible for smart casts (`docs/KOTLIN.md` §4.13): not assigned
    /// inside any lambda (between-test-and-use mutation is tracked by [`Env::kill`]).
    pub(crate) fn is_stable(&self, l: LocalId) -> bool {
        !self
            .stability
            .lambda_assigned
            .get(l.index())
            .copied()
            .unwrap_or(false)
    }

    /// Whether `l = value` leaves the variable `l` smart-cast to its non-null type: a plain
    /// assignment of a value kotlinc knows non-null, before which `env` holds.
    pub(crate) fn assigns_non_null(
        &self,
        l: LocalId,
        op: Option<JBinOp>,
        value: &Expr,
        env: &Env,
    ) -> bool {
        op.is_none()
            && self.is_stable(l)
            && !value.ty.is_primitive()
            && self.ty(value, env).null == Null::NotNull
    }

    /// Whether `var l: T? = init` leaves `l` smart-cast to `T`, as an assignment does.
    pub(crate) fn declares_non_null(&self, l: LocalId, init: &Expr, env: &Env) -> bool {
        self.locals
            .get(l.index())
            .and_then(|d| d.kotlin.as_ref())
            .is_some_and(|k| k.explicit_type && k.ty.nullable)
            && self.assigns_non_null(l, None, init, env)
    }

    /// Whether local `l` is reassigned anywhere in the enclosing body (such locals cannot keep
    /// smart casts across a non-inline lambda boundary).
    pub(crate) fn is_mutated_anywhere(&self, l: LocalId) -> bool {
        self.stability
            .any_assigned
            .get(l.index())
            .copied()
            .unwrap_or(false)
    }

    /// Whether local `l` is a platform-valued variable printed with an explicit nullable type
    /// `T?` (`docs/KOTLIN.md` §5.3): using it in a non-null slot that is not a dereference
    /// produces `kotlin: platform value needs a type`.
    pub(crate) fn is_platform_printed_nullable(&self, l: LocalId) -> bool {
        let Some(d) = self.locals.get(l.index()) else {
            return false;
        };
        if let Some(kl) = &d.kotlin {
            return kl.null == KNull::Platform && kl.explicit_type && kl.ty.nullable;
        }
        // A reference parameter of a JVM-only method (`m.kotlin.is_none()`, `self.decl.is_none()`)
        // is JVM platform-typed, printed as `T?` by `decl.rs:kt_jparams`.
        !d.ty.is_primitive()
            && self.decl.is_none()
            && self.method.is_some_and(|m| m.kotlin.is_none())
            && self.params.get(l.index()).copied().flatten().is_some()
    }

    /// Spends one work unit; `false` (and the budget marked out) when none is left.
    pub(crate) fn step(&self) -> bool {
        self.charge(1)
    }

    /// Spends `n` work units; `false` (and the budget marked out) when they are not left.
    pub(crate) fn charge(&self, n: u64) -> bool {
        match self.budget.get().checked_sub(n) {
            Some(left) if !self.out.get() => {
                self.budget.set(left);
                true
            }
            _ => {
                self.budget.set(0);
                self.out.set(true);
                false
            }
        }
    }

    /// Whether the budget ran out.
    pub(crate) fn exhausted(&self) -> bool {
        self.out.get()
    }

    /// Charges the work spent by this context to `fuel`.
    pub(crate) fn charge_to(&self, fuel: &mut Fuel) -> Result<(), FuelExhausted> {
        let spent = self.initial.saturating_sub(self.budget.get());
        if self.out.get() {
            let _ = fuel.consume(fuel.remaining());
            return Err(FuelExhausted);
        }
        fuel.consume(spent)
    }

    /// Settles `r` against `fuel`: charges spent work, and turns an exhausted budget into
    /// [`KotlinTypeErrorKind::Budget`] when no earlier error was found.
    pub(crate) fn settle(
        &self,
        r: Result<(), KotlinTypeError>,
        fuel: &mut Fuel,
    ) -> Result<(), KotlinTypeError> {
        let charged = self.charge_to(fuel);
        match (r, charged) {
            (Err(e), _) => Err(e),
            (Ok(()), Err(FuelExhausted)) => Err(KotlinTypeError {
                kind: KotlinTypeErrorKind::Budget,
                stmt: 0,
                prov: None,
                expected: None,
                found: None,
            }),
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    /// Records the declared Kotlin type of local `l` (clearing any integer-literal marker,
    /// since a variable reference is never an integer literal in Kotlin).
    pub(crate) fn declare(&self, l: LocalId, mut k: KTy) {
        k.lit = None;
        if let Some(slot) = self.declared.borrow_mut().get_mut(l.index()) {
            *slot = Some(k);
            let next = self.declared_epoch.get().wrapping_add(1);
            self.declared_epoch.set(next);
            if next == 0 {
                self.clear_memo();
            }
        }
    }

    /// The Kotlin type local `l` is declared with: what the checker learnt from its
    /// declaration, else `LocalDecl::kotlin`, else `MethodAst::kotlin` (receiver or param),
    /// else its metadata parameter slot, else its Java type with the nullability its values
    /// have (`docs/KOTLIN.md` §5.3: `T` when every value is non-null, `T?` otherwise).
    pub(crate) fn local_type(&self, l: LocalId) -> KTy {
        if let Some(Some(k)) = self.declared.borrow().get(l.index()) {
            return k.clone();
        }
        let Some(d) = self.locals.get(l.index()) else {
            return KTy::unknown(JType::Null);
        };
        if let Some(kl) = &d.kotlin {
            return klocal_declared_type(&self.known, kl);
        }
        if let Some(kf) = self.method.and_then(|m| m.kotlin) {
            if kf.receiver_local == Some(l) {
                if let Some(rec) = &kf.receiver {
                    return of_ktype(&self.known, rec);
                }
            }
            if let Some(kp) = kf.params.iter().find(|p| p.local == l) {
                if kp.vararg {
                    // Inside a function body, a `vararg` parameter has its JVM array type
                    // (`IntArray`, `Array<out T>`), never its element type `kp.ty`.
                    return of_jtype(&self.known, &d.ty, Null::NotNull);
                }
                return of_ktype(&self.known, &kp.ty);
            }
        }
        if d.ty.is_primitive() {
            return KTy::new(d.ty.clone(), Null::NotNull);
        }
        if let LocalRole::Captured(_) = d.role {
            return of_jtype(&self.known, &d.ty, Null::Platform);
        }
        if let Some(i) = self.params.get(l.index()).copied().flatten() {
            return self.param_type(i, &d.ty);
        }
        if d.role == LocalRole::Param {
            return of_jtype(&self.known, &d.ty, Null::Platform);
        }
        of_jtype(&self.known, &d.ty, self.values_null(d))
    }

    /// The Kotlin type of the method's parameter `i` (declared type `ty`): its metadata slot,
    /// else `T?` for a reference (`docs/KOTLIN.md` §5.3, parameters without metadata).
    fn param_type(&self, i: usize, ty: &JType) -> KTy {
        let instance = self.method.is_some_and(|m| !m.kind.is_static());
        let slot = self
            .decl
            .and_then(|d| d.params.get(i + usize::from(instance)));
        let null = slot.map_or(Null::Nullable, Null::of_slot);
        of_jtype(&self.known, ty, null)
    }

    /// The nullability a variable declared with an explicit type prints with: non-null when
    /// the type table says every value it holds is, nullable otherwise.
    fn values_null(&self, d: &LocalDecl) -> Null {
        let types = d
            .origin
            .or_else(|| self.scope.method())
            .and_then(|m| self.scope.facts().method(m))
            .and_then(|f| f.types.as_ref());
        match types {
            Some(t)
                if !d.values.is_empty()
                    && d.values
                        .iter()
                        .all(|v| t.nullability(*v) == Nullability::NotNull) =>
            {
                Null::NotNull
            }
            _ => Null::Nullable,
        }
    }

    /// The type a `return` value must fit: `MethodAst::kotlin`'s return type, else the
    /// method's metadata slot, else `T?` for a reference; `None` for `void`/`Unit` or outside
    /// a method.
    pub(crate) fn return_type(&self) -> Option<KTy> {
        if let Some(kf) = self.method.and_then(|m| m.kotlin) {
            if kf.ret.ty.is_void() {
                return None;
            }
            return Some(of_ktype(&self.known, &kf.ret));
        }
        let ret = self.scope.ret()?;
        if ret.is_void() {
            return None;
        }
        // A visible `MemberAst::Method` with `m.kotlin.is_none()` prints via `kt_fun_from_jvm` as
        // nullable `: T?` (except `override fun toString(): String`), even when `self.decl` holds
        // a non-null metadata slot (e.g. an unfolded Kotlin property getter). Hidden methods
        // (such as a custom property getter checked via `prop.get_body`) still use `self.decl`.
        let printed_jvm_method = self.method.is_some_and(|m| !m.hidden);
        let null = if printed_jvm_method {
            let s = self.program().symbols();
            let is_tostring_override = self.method.is_some_and(|m| {
                !m.kind.is_static()
                    && !m.is_private
                    && m.params.is_empty()
                    && s.get_string(s.method(m.id).name) == Some("toString")
                    && ret
                        .class_id()
                        .is_some_and(|tid| s.type_desc(tid) == "Ljava/lang/String;")
            });
            if is_tostring_override || self.method.is_some_and(|m| m.ret_non_null) {
                Null::NotNull
            } else {
                Null::Nullable
            }
        } else {
            self.decl.map_or(Null::Nullable, |d| Null::of_slot(&d.ret))
        };
        Some(of_jtype(&self.known, ret, null))
    }

    /// The Kotlin type of field `f`'s value (`ty` its Java type): its metadata slot, else
    /// a platform type. A visible non-const JVM-only `MemberAst::Field` in a Kotlin unit prints
    /// `: T?` (`decl.rs:kt_field_decl`), so kotlinc sees `Null::Nullable` regardless of metadata.
    /// When R8 reuses a register (`iget-object p0, p0, C.f`), `expr.ty` can be widened to `Object`
    /// or an unrelated class (e.g. `this`'s class); prefer the field's declared JVM class in that
    /// case.
    pub(crate) fn field_type(&self, f: FieldId, ty: &JType) -> KTy {
        let null = jvm_field_null(self.scope, f).unwrap_or_else(|| {
            self.scope
                .sigs()
                .kotlin_field(f)
                .map_or(Null::Platform, Null::of_slot)
        });
        let f_ty = self.program().symbols().field(f).ty;
        if f_ty != self.known.object
            && self.program().symbols().type_desc(f_ty).starts_with('L')
            && ty.class_id().is_some_and(|et| {
                et != f_ty && self.program().is_subtype(et, f_ty) != dexrs_model::Subtype::Yes
            })
        {
            return of_jtype(&self.known, &JType::class(f_ty), null);
        }
        of_jtype(&self.known, ty, null)
    }

    /// The Kotlin type of a Kotlin property `pid`, looked up in the unit's AST when present.
    pub(crate) fn property_type(&self, pid: PropertyId, fallback: &JType) -> KTy {
        let cls = self
            .scope
            .index()
            .and_then(|idx| {
                let ty = self.program().get_class_by_id(pid.class)?.ty;
                idx.class(ty).filter(|c| c.id == pid.class)
            })
            .or_else(|| {
                self.scope
                    .unit()
                    .and_then(|unit| unit.classes.iter().find(|c| c.id == pid.class))
            });
        if let Some(cls) = cls {
            if let Some(kcls) = cls.kotlin.as_deref() {
                if let Some(prop) = kcls.properties.get(pid.index as usize) {
                    return of_ktype(&self.known, &prop.ty);
                }
            }
        }
        of_jtype(&self.known, fallback, Null::Platform)
    }

    /// The Kotlin type of the result of a call of `m` (`ty` the call's Java type).
    /// `is_suspend_kcall` is `true` only for Kotlin-level `ExprKind::KCall` nodes with
    /// `suspend == true`, never for raw JVM `ExprKind::Call`s (which stay erased to `Object`).
    pub(crate) fn result_type(
        &self,
        m: Option<MethodId>,
        ty: &JType,
        is_suspend_kcall: bool,
    ) -> KTy {
        let is_unfolded_getter =
            !is_suspend_kcall && m.is_some_and(|mid| is_unfolded_kotlin_getter(self.scope, mid));
        let null = if is_unfolded_getter {
            Null::Nullable
        } else {
            m.and_then(|mid| self.scope.sigs().kotlin_method(mid))
                .map_or_else(
                    || {
                        // A JVM-only static method in the same Kotlin unit prints its reference
                        // return type as nullable `T?` (`decl.rs:kt_fun_from_jvm`), never as a
                        // platform type.
                        if let Some(mid) = m {
                            if super::legalise::is_jvm_non_null_return(mid)
                                || find_method(self.scope, mid).is_some_and(|ast_m| {
                                    ast_m.kotlin.is_none() && ast_m.kotlin_ret_non_null
                                })
                            {
                                return Null::NotNull;
                            }
                            if super::legalise::is_static_jvm_method(mid)
                                || find_method(self.scope, mid).is_some_and(|ast_m| {
                                    ast_m.hidden.is_none()
                                        && ast_m.kotlin.is_none()
                                        && ast_m.access.is_static()
                                })
                            {
                                return Null::Nullable;
                            }
                        }
                        Null::Platform
                    },
                    |d| Null::of_slot(&d.ret),
                )
        };
        // A `suspend fun` erases its JVM return type to `java.lang.Object`; for a Kotlin-level
        // suspend `KCall`, recover the Kotlin return type and exact nullability from metadata
        // regardless of whether `e.ty` was already retyped from `Object` (e.g. by
        // `coroutines/passes.rs` on rewritten `KCall`s).
        if is_suspend_kcall {
            if let Some(mid) = m {
                let s = self.program().symbols();
                let jvm_returns_object = s
                    .get_method(mid)
                    .and_then(|ms| s.get_proto(ms.proto))
                    .is_some_and(|p| p.ret == self.known.object);
                if jvm_returns_object || ty.class_id() == Some(self.known.object) {
                    if let Some(planned) = self
                        .scope
                        .facts()
                        .plan
                        .kotlin()
                        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
                    {
                        let km_fn = planned
                            .program
                            .library()
                            .method(mid)
                            .and_then(|d| planned.program.library().function(d))
                            .or_else(|| {
                                planned
                                    .program
                                    .decl_of_method(mid)
                                    .and_then(|d| planned.program.index().function(d))
                            });
                        if let Some(kf) = km_fn.filter(|f| f.flags.is_suspend()) {
                            let k_null = if kf.return_type.flexible_type_upper_bound.is_some() {
                                Null::Platform
                            } else if kf.return_type.is_nullable() {
                                Null::Nullable
                            } else {
                                Null::NotNull
                            };
                            match &kf.return_type.classifier {
                                crate::km::KmClassifier::Class(name) => {
                                    if ty.class_id() == Some(self.known.object) {
                                        if let Some(prim) = kotlin_prim_name(name) {
                                            return KTy::new(JType::Prim(prim), k_null);
                                        }
                                        let (jvm_desc, _) =
                                            crate::pass::metadata::km_ast::kotlin_class_to_jvm(
                                                name,
                                            );
                                        if let Some(ret_tid) = s.lookup_type(&jvm_desc) {
                                            if ret_tid != self.known.object {
                                                return of_jtype(
                                                    &self.known,
                                                    &JType::class(ret_tid),
                                                    k_null,
                                                );
                                            }
                                        }
                                    }
                                    return of_jtype(&self.known, ty, k_null);
                                }
                                crate::km::KmClassifier::TypeParameter(_) => {
                                    if kf.return_type.flexible_type_upper_bound.is_some() {
                                        return of_jtype(&self.known, ty, Null::Platform);
                                    }
                                    if kf.return_type.is_nullable() {
                                        return of_jtype(&self.known, ty, Null::Nullable);
                                    }
                                    if kf.return_type.flags.is_definitely_non_null() {
                                        return of_jtype(&self.known, ty, Null::NotNull);
                                    }
                                }
                                crate::km::KmClassifier::TypeAlias(_) => {}
                            }
                        }
                    }
                }
            }
        }
        of_jtype(&self.known, ty, null)
    }

    /// Recovers the reference return type of `FunctionN<P1..PN, Ret>.invoke(...)` when the
    /// receiver's Kotlin metadata type is a concrete `kotlin/FunctionN<..., Ret>` whose return
    /// Specialises `Map.get(key)` return type from a parameterised map receiver `Map<K, V>`
    /// (e.g. `LinkedHashMap<Any?, MutableList<Any?>>.get(k)` -> `MutableList<Any?>?`).
    fn map_get_return_type(
        &self,
        mid: MethodId,
        recv_e: &Expr,
        env: &Env,
        depth: usize,
    ) -> Option<KTy> {
        let s = self.program().symbols();
        let msym = s.get_method(mid)?;
        if s.get_string(msym.name) != Some("get") {
            return None;
        }
        let owner_desc = s.type_desc(msym.class);
        if !matches!(
            owner_desc,
            "Ljava/util/Map;"
                | "Ljava/util/HashMap;"
                | "Ljava/util/LinkedHashMap;"
                | "Ljava/util/AbstractMap;"
        ) {
            return None;
        }
        let pr = s.get_proto(msym.proto)?;
        if pr.params.len() != 1 || s.type_desc(pr.ret) != "Ljava/lang/Object;" {
            return None;
        }
        let recv_kty = self.ty_at(recv_e, env, depth);
        let JType::Class {
            ty: recv_ty, args, ..
        } = &recv_kty.ty
        else {
            return None;
        };
        if !matches!(
            s.type_desc(*recv_ty),
            "Ljava/util/Map;"
                | "Ljava/util/HashMap;"
                | "Ljava/util/LinkedHashMap;"
                | "Ljava/util/AbstractMap;"
        ) {
            return None;
        }
        let [_, dexrs_ast::JTypeArg::Type(val_ty)] = args.as_slice() else {
            return None;
        };
        if matches!(val_ty, JType::Wildcard(_)) || val_ty.class_id() == Some(self.known.object) {
            return None;
        }
        Some(of_jtype(&self.known, val_ty, Null::Nullable))
    }

    /// type `Ret` is a non-`Any` reference class (e.g. `curried(1).invoke(2)` -> `(Int) -> Int`).
    /// This lets `strip_redundant_casts` drop erased `(Function1<*, *>?)` casts that would
    /// otherwise cause `MEMBER_PROJECTED_OUT`.
    fn function_invoke_return_type(&self, mid: MethodId, recv_e: &Expr) -> Option<KTy> {
        let s = self.program().symbols();
        let msym = s.get_method(mid)?;
        if s.get_string(msym.name) != Some("invoke") {
            return None;
        }
        let arity: usize = s
            .type_desc(msym.class)
            .strip_prefix("Lkotlin/jvm/functions/Function")?
            .strip_suffix(';')?
            .parse()
            .ok()?;
        let planned = self
            .scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())?;
        let kp = &planned.program;

        let mut cur = recv_e;
        for _ in 0..4 {
            match &cur.kind {
                ExprKind::NotNull(inner) => cur = inner,
                _ => break,
            }
        }
        // A local or parameter typed with a Kotlin function type `(P1..PN) -> Ret`:
        // recover `Ret` directly (including primitives like `Boolean` for predicates).
        if let ExprKind::Local(l) = &cur.kind {
            let ft = self
                .locals
                .get(l.index())
                .and_then(|d| d.kotlin.as_ref())
                .and_then(|kl| kl.ty.fun_type.as_deref())
                .or_else(|| {
                    let kf = self.method.and_then(|m| m.kotlin)?;
                    if kf.receiver_local == Some(*l) {
                        return kf.receiver.as_ref().and_then(|r| r.fun_type.as_deref());
                    }
                    kf.params
                        .iter()
                        .find(|p| p.local == *l)
                        .and_then(|kp| kp.ty.fun_type.as_deref())
                });
            if let Some(ft) = ft {
                let expected = ft.params.len() + usize::from(ft.receiver.is_some());
                if expected == arity {
                    return Some(of_ktype(&self.known, &ft.ret));
                }
            }
        }
        let recv_km: &crate::km::KmType = match &cur.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(rm),
                ..
            } => {
                let kf = kp
                    .decl_of_method(*rm)
                    .and_then(|d| kp.index().function(d))
                    .or_else(|| {
                        kp.library()
                            .method(*rm)
                            .and_then(|d| kp.library().function(d))
                    })?;
                &kf.return_type
            }
            ExprKind::PropertyRead {
                prop: dexrs_ast::PropRef::Kotlin(pid),
                ..
            } => {
                let cid = pid.class;
                let idx = pid.index as usize;
                match kp.metadata(cid).map(|m| &m.metadata) {
                    Some(crate::metadata::KotlinMetadata::Class(kc)) => {
                        &kc.properties.get(idx)?.return_type
                    }
                    Some(
                        crate::metadata::KotlinMetadata::FileFacade(pkg)
                        | crate::metadata::KotlinMetadata::MultiFileClassPart {
                            package: pkg, ..
                        },
                    ) => &pkg.properties.get(idx)?.return_type,
                    _ => return None,
                }
            }
            _ => return None,
        };
        let crate::km::KmClassifier::Class(cname) = &recv_km.classifier else {
            return None;
        };
        let expected_fn = format!("kotlin/Function{arity}");
        if *cname != expected_fn || recv_km.arguments.len() != arity + 1 {
            return None;
        }
        let Some(crate::km::KmTypeProjection::Type { type_: ret_km, .. }) =
            recv_km.arguments.get(arity)
        else {
            return None;
        };
        let crate::km::KmClassifier::Class(rname) = &ret_km.classifier else {
            return None;
        };
        let null = if ret_km.is_nullable() {
            Null::Nullable
        } else {
            Null::NotNull
        };
        if let Some(p) = match rname.as_str() {
            "kotlin/Boolean" => Some(Prim::Boolean),
            "kotlin/Byte" => Some(Prim::Byte),
            "kotlin/Short" => Some(Prim::Short),
            "kotlin/Char" => Some(Prim::Char),
            "kotlin/Int" => Some(Prim::Int),
            "kotlin/Long" => Some(Prim::Long),
            "kotlin/Float" => Some(Prim::Float),
            "kotlin/Double" => Some(Prim::Double),
            _ => None,
        } {
            return Some(if null == Null::NotNull {
                KTy::prim(p)
            } else {
                KTy::new(JType::Prim(p), Null::Nullable)
            });
        }
        let (jvm_desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(rname);
        if !jvm_desc.starts_with('L') {
            return None;
        }
        let ret_tid = s.lookup_type(&jvm_desc)?;
        if ret_tid == self.known.object {
            return None;
        }
        Some(of_jtype(&self.known, &JType::class(ret_tid), null))
    }

    /// The Kotlin type of `e` in environment `env`.
    pub(crate) fn ty(&self, e: &Expr, env: &Env) -> KTy {
        self.ty_at(e, env, 0)
    }

    fn ty_at(&self, e: &Expr, env: &Env, depth: usize) -> KTy {
        if depth > TYPE_DEPTH || !self.step() {
            return KTy::unknown(e.ty.clone());
        }
        let key = (
            std::ptr::from_ref(e) as usize,
            env.version(),
            self.declared_epoch.get(),
        );
        if let Some(k) = self.memo.borrow().get(&key) {
            return k.clone();
        }
        let k = self.compute(e, env, depth);
        self.memo.borrow_mut().insert(key, k.clone());
        k
    }

    fn compute(&self, expr: &Expr, env: &Env, depth: usize) -> KTy {
        let known = &self.known;
        let next = depth + 1;
        match &expr.kind {
            ExprKind::Lit(lit) => literal_type(known, lit, &expr.ty),
            ExprKind::Local(local) => {
                let kty = self.local_type(*local);
                match env.fact(*local) {
                    Some(fact) => fact.apply(kty, self),
                    None => kty,
                }
            }
            ExprKind::New { .. } | ExprKind::KNew(_) => of_jtype(known, &expr.ty, Null::NotNull),
            ExprKind::This
            | ExprKind::OuterThis(_)
            | ExprKind::Super
            | ExprKind::OuterSuper(_)
            | ExprKind::NewArray { .. }
            | ExprKind::ArrayLit(_)
            | ExprKind::Range { .. }
            | ExprKind::CoroutineContext => KTy::new(expr.ty.clone(), Null::NotNull),
            ExprKind::Field { field, .. } => self.field_type(*field, &expr.ty),
            ExprKind::ExternField { .. }
            | ExprKind::ExternCall { .. }
            | ExprKind::SynthCall { .. }
            | ExprKind::ComposeConsume { .. } => of_jtype(known, &expr.ty, Null::Platform),
            ExprKind::ArrayIndex { arr, .. } => {
                let arr_ty = self.ty_at(arr, env, next);
                match &arr_ty.ty {
                    JType::Array(comp) => of_jtype(known, comp, Null::Platform),
                    _ => of_jtype(known, &expr.ty, Null::Platform),
                }
            }
            ExprKind::ArrayLength(_) => KTy::prim(Prim::Int),
            ExprKind::Call { recv, target, .. } => {
                let method = match target {
                    InvokeTarget::Method(m) => Some(*m),
                    _ => None,
                };
                if let (Some(mid), Some(recv_e)) = (method, recv.as_deref()) {
                    if let Some(kty) = self.function_invoke_return_type(mid, recv_e) {
                        return kty;
                    }
                    if let Some(kty) = self.map_get_return_type(mid, recv_e, env, next) {
                        return kty;
                    }
                }
                self.result_type(method, &expr.ty, false)
            }
            ExprKind::Unary { op, e: inner } => {
                let kty = self.ty_at(inner, env, next);
                match (op, kty.prim_kind()) {
                    (JUnOp::Not, _) => KTy::prim(Prim::Boolean),
                    (JUnOp::Neg | JUnOp::Plus, Some(prim)) if is_number(prim) => {
                        KTy::prim(promoted(prim, Prim::Int))
                    }
                    (JUnOp::BitNot, Some(prim)) if matches!(prim, Prim::Int | Prim::Long) => {
                        KTy::prim(prim)
                    }
                    (op, Some(prim)) if op.is_increment() => KTy::prim(prim),
                    _ => KTy::unknown(expr.ty.clone()),
                }
            }
            ExprKind::Binary { op, l, r } => self.binary(*op, l, r, expr, env, next),
            ExprKind::Assign { target, .. } => self.ty_at(target, env, next),
            ExprKind::Cond { c, t, e: f } => {
                let (yes, no) = facts_of(c, self);
                let a = self.ty_at(t, &env.with(&yes, self), next);
                let b = self.ty_at(f, &env.with(&no, self), next);
                join_types(self.program(), known, &a, &b, &expr.ty)
            }
            ExprKind::Cast { ty, e: inner } => {
                if ty.is_primitive() {
                    return KTy::prim(ty.prim().unwrap_or(Prim::Int));
                }
                let null = if cast_prints_non_null(inner) {
                    Null::NotNull
                } else {
                    Null::Nullable
                };
                of_jtype(known, ty, null)
            }
            ExprKind::InstanceOf { .. }
            | ExprKind::In { .. }
            | ExprKind::StructEq { .. }
            | ExprKind::IsInitialized { .. } => KTy::prim(Prim::Boolean),
            ExprKind::ClassLit(t) => {
                // `int.class` prints `java.lang.Integer.TYPE`, a platform `Class`
                // (`docs/KOTLIN.md` §5.6); the other forms are non-null.
                let null = if t.is_primitive() {
                    Null::Platform
                } else {
                    Null::NotNull
                };
                KTy::new(expr.ty.clone(), null)
            }
            ExprKind::Lambda { .. }
            | ExprKind::MethodRef { .. }
            | ExprKind::KLambda(_)
            | ExprKind::CallableRef { .. } => {
                let mut kty = KTy::unknown(expr.ty.clone());
                kty.null = Null::NotNull;
                kty
            }
            ExprKind::CallSite { .. }
            | ExprKind::MethodHandleConst(_)
            | ExprKind::MethodTypeConst(_)
            | ExprKind::BackingField
            | ExprKind::LocalDelegate(_) => KTy::unknown(expr.ty.clone()),
            ExprKind::NotNull(inner) => {
                let kty = self.ty_at(inner, env, next);
                if matches!(kty.ty, JType::Null) {
                    KTy::unknown(expr.ty.clone())
                } else {
                    let mut out = kty.with_null(Null::NotNull);
                    out.lit = None;
                    out
                }
            }
            ExprKind::SafeCall { recv, call } => {
                let _ = self.ty_at(recv, env, next);
                self.ty_at(call, env, next).with_null(Null::Nullable)
            }
            ExprKind::Elvis { value, default } => {
                let lv = self.ty_at(value, env, next);
                match &**default {
                    ElvisDefault::Expr(def) => {
                        let rv = self.ty_at(def, env, next);
                        if matches!(lv.ty, JType::Null) {
                            rv
                        } else {
                            join_types(
                                self.program(),
                                known,
                                &lv.with_null(Null::NotNull),
                                &rv,
                                &expr.ty,
                            )
                        }
                    }
                    ElvisDefault::Return(_)
                    | ElvisDefault::Throw(_)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {
                        if matches!(lv.ty, JType::Null) {
                            KTy::unknown(expr.ty.clone())
                        } else {
                            lv.with_null(Null::NotNull)
                        }
                    }
                }
            }
            ExprKind::StringTemplate(_) => match known.string {
                Some(str_id) => KTy::new(JType::class(str_id), Null::NotNull),
                None => KTy::new(expr.ty.clone(), Null::NotNull),
            },
            ExprKind::IfExpr { cond, then, else_ } => {
                let (yes, no) = facts_of(cond, self);
                let a = self.block_ty(then, &env.with(&yes, self), next);
                let b = self.block_ty(else_, &env.with(&no, self), next);
                self.join_branches(&[a, b], &expr.ty)
            }
            ExprKind::When(w) => {
                let sub_local = w.subject.as_ref().and_then(|sub| {
                    let sub_ty = self.ty_at(&sub.e, env, next);
                    if let Some(binding) = sub.binding {
                        self.declare(binding, sub_ty);
                        Some(binding)
                    } else if let ExprKind::Local(local) = sub.e.kind {
                        Some(local)
                    } else {
                        None
                    }
                });
                let mut branches =
                    Vec::with_capacity(w.arms.len() + usize::from(w.else_.is_some()));
                let mut seen_null = false;
                for arm in &w.arms {
                    let mut arm_env = env.clone();
                    if let Some(local) = sub_local {
                        if self.is_stable(local) {
                            if arm.conds.len() == 1 {
                                if let Some(WhenCond::Is { ty, negated: false }) = arm.conds.first()
                                {
                                    arm_env.add(local, Fact::Narrow(of_ktype(known, ty)), self);
                                }
                            }
                            if arm.conds.iter().any(|c| matches!(c, WhenCond::Null)) {
                                seen_null = true;
                            }
                        }
                    }
                    branches.push(self.block_ty(&arm.body, &arm_env, next));
                }
                if let Some(el) = &w.else_ {
                    let mut else_env = env.clone();
                    if seen_null {
                        if let Some(local) = sub_local {
                            if self.is_stable(local) {
                                else_env.add(local, Fact::NotNull, self);
                            }
                        }
                    }
                    branches.push(self.block_ty(el, &else_env, next));
                }
                self.join_branches(&branches, &expr.ty)
            }
            ExprKind::TryExpr { body, catches, .. } => {
                let mut branches = Vec::with_capacity(1 + catches.len());
                branches.push(self.block_ty(body, env, next));
                for c in catches {
                    self.declare(c.param, of_jtype(known, &c.ty, Null::NotNull));
                    branches.push(self.block_ty(&c.body, env, next));
                }
                self.join_branches(&branches, &expr.ty)
            }
            ExprKind::Run(b) | ExprKind::Remember { calc: b, .. } => self
                .block_ty(b, env, next)
                .unwrap_or_else(|| KTy::unknown(expr.ty.clone())),
            ExprKind::SafeCast { ty, .. } => of_ktype(known, ty).with_null(Null::Nullable),
            ExprKind::KCall(kc) => self.result_type(Some(kc.target), &expr.ty, kc.suspend),
            ExprKind::PropertyRead { prop, .. } => match prop {
                PropRef::Kotlin(pid) => self.property_type(*pid, &expr.ty),
                PropRef::JavaGetter { get, .. } => self.result_type(Some(*get), &expr.ty, false),
            },
            ExprKind::ObjectRef(ty) => {
                // An unnamed companion reference (`ObjectRef(Outer)`) prints `Outer` while
                // carrying its companion class `Outer$Companion` in `expr.ty` (objects.rs).
                let val_ty = if matches!(expr.ty, JType::Class { .. }) {
                    expr.ty.clone()
                } else {
                    JType::class(*ty)
                };
                KTy::new(val_ty, Null::NotNull)
            }
            ExprKind::NotNullCast { ty, .. } => of_jtype(known, ty, Null::NotNull),
            ExprKind::Spread(inner) => self.ty_at(inner, env, next),
        }
    }

    /// The Kotlin type of a [`KBlock`]: `None` when the block diverges (`Nothing`), `Some(Unit)`
    /// when it completes normally with no value, or `Some(ty(value))`.
    pub(crate) fn block_ty(&self, block: &KBlock, env: &Env, depth: usize) -> Option<KTy> {
        if depth > TYPE_DEPTH || !self.step() {
            return Some(KTy::unknown(
                block.value.as_ref().map_or(JType::VOID, |v| v.ty.clone()),
            ));
        }
        if !stmts_can_complete_normally(&block.stmts, self) {
            return None;
        }
        let mut local_env = env.clone();
        for s in &block.stmts {
            if !self.step() {
                break;
            }
            match s {
                Stmt::Declare {
                    local,
                    init: Some(init),
                } => {
                    let mut mutated = BTreeSet::new();
                    collect_assigned_in_expr(init, &mut mutated, self);
                    let init_ty = self.ty_at(init, &local_env, depth + 1);
                    local_env.kill_all(&mutated, self);
                    if let Some(d) = self.locals.get(local.index()) {
                        if let Some(kl) = &d.kotlin {
                            if kl.explicit_type {
                                self.declare(*local, klocal_declared_type(&self.known, kl));
                            } else {
                                self.declare(*local, init_ty);
                            }
                        } else if !matches!(init.kind, ExprKind::Lit(Literal::Null)) {
                            self.declare(*local, init_ty);
                        }
                    }
                }
                Stmt::Expr(e) => {
                    let mut mutated = BTreeSet::new();
                    collect_assigned_in_expr(e, &mut mutated, self);
                    local_env.kill_all(&mutated, self);
                }
                Stmt::If { cond, then, else_ } => {
                    let mut cond_mut = BTreeSet::new();
                    collect_assigned_in_expr(cond, &mut cond_mut, self);
                    local_env.kill_all(&cond_mut, self);
                    let (yes, no) = facts_of(cond, self);
                    let then_norm = stmts_can_complete_normally(then, self);
                    let else_norm = stmts_can_complete_normally(else_, self);
                    if !then_norm && else_norm {
                        let mut else_mut = BTreeSet::new();
                        collect_assigned_in_stmts(else_, &mut else_mut, self);
                        local_env.kill_all(&else_mut, self);
                        for (l, f) in no {
                            if !else_mut.contains(&l) {
                                local_env.add(l, f, self);
                            }
                        }
                    } else if !else_.is_empty() && !else_norm && then_norm {
                        let mut then_mut = BTreeSet::new();
                        collect_assigned_in_stmts(then, &mut then_mut, self);
                        local_env.kill_all(&then_mut, self);
                        for (l, f) in yes {
                            if !then_mut.contains(&l) {
                                local_env.add(l, f, self);
                            }
                        }
                    } else {
                        let mut mutated = BTreeSet::new();
                        collect_assigned_in_stmts(then, &mut mutated, self);
                        collect_assigned_in_stmts(else_, &mut mutated, self);
                        local_env.kill_all(&mutated, self);
                    }
                }
                _ => {
                    let mut mutated = BTreeSet::new();
                    collect_assigned_in_stmts(std::slice::from_ref(s), &mut mutated, self);
                    local_env.kill_all(&mutated, self);
                }
            }
        }
        match &block.value {
            Some(v) => Some(self.ty_at(v, &local_env, depth + 1)),
            None => Some(KTy::prim(Prim::Void)),
        }
    }

    fn join_branches(&self, branches: &[Option<KTy>], fallback: &JType) -> KTy {
        let mut acc: Option<KTy> = None;
        for b in branches.iter().flatten() {
            acc = match acc {
                None => Some(b.clone()),
                Some(prev) => Some(join_types(self.program(), &self.known, &prev, b, fallback)),
            };
        }
        acc.unwrap_or_else(|| KTy::unknown(fallback.clone()))
    }

    fn binary(
        &self,
        op: JBinOp,
        lhs: &Expr,
        rhs: &Expr,
        expr: &Expr,
        env: &Env,
        next_depth: usize,
    ) -> KTy {
        if op.is_comparison() || matches!(op, JBinOp::CondAnd | JBinOp::CondOr) {
            return KTy::prim(Prim::Boolean);
        }
        let lt = self.ty_at(lhs, env, next_depth);
        if op == JBinOp::Add && self.known.is_string(&lt.ty) {
            return KTy::new(lt.ty, Null::NotNull);
        }
        let rt = self.ty_at(rhs, env, next_depth);
        if op == JBinOp::Add && self.known.is_string(&rt.ty) {
            // `1 + "a"` has no Kotlin form; the checker reports it.
            return KTy::new(rt.ty, Null::NotNull);
        }
        let (Some(lp), Some(rp)) = (lt.prim_kind(), rt.prim_kind()) else {
            return KTy::unknown(expr.ty.clone());
        };
        if op.is_shift() {
            return KTy::prim(promoted(lp, Prim::Int));
        }
        if op.is_bitwise() && lp == Prim::Boolean {
            return KTy::prim(Prim::Boolean);
        }
        match (op, lp, rp) {
            (JBinOp::Add | JBinOp::Sub, Prim::Char, Prim::Int) => KTy::prim(Prim::Char),
            (JBinOp::Sub, Prim::Char, Prim::Char) => KTy::prim(Prim::Int),
            _ => KTy::prim(promoted(lp, rp)),
        }
    }

    /// Whether `m`'s last JVM parameter is a `vararg` one: `ACC_VARARGS` on its definition, or
    /// a Kotlin `vararg` last value parameter in its metadata.
    pub(crate) fn last_param_is_vararg(&self, m: MethodId) -> bool {
        if same_name_methods(self.program(), m, &mut || self.step())
            .is_some_and(|ms| ms.iter().any(|x| x.is_self && x.access.is_varargs()))
        {
            return true;
        }
        if let Some(kf) = find_method(self.scope, m).and_then(|a| a.kotlin.as_deref()) {
            return kf.params.last().is_some_and(|p| p.vararg);
        }
        if !self.is_kotlin_emitted_method(m) {
            return false;
        }
        if let Some(f) = self.km_function(m) {
            return f
                .value_parameters
                .last()
                .is_some_and(|vp| vp.vararg_element_type.is_some());
        }
        self.km_constructor(m).is_some_and(|c| {
            c.value_parameters
                .last()
                .is_some_and(|vp| vp.vararg_element_type.is_some())
        })
    }

    /// The index of `m`'s Kotlin `vararg` value parameter (the index a [`dexrs_ast::KArg`]
    /// names for non-extension or dropped-receiver calls), if it has one.
    pub(crate) fn kotlin_vararg_param(&self, m: MethodId) -> Option<usize> {
        if let Some(kf) = find_method(self.scope, m).and_then(|a| a.kotlin.as_deref()) {
            return kf.params.iter().position(|p| p.vararg);
        }
        if !self.is_kotlin_emitted_method(m) {
            return None;
        }
        if let Some(f) = self.km_function(m) {
            return f
                .value_parameters
                .iter()
                .position(|vp| vp.vararg_element_type.is_some());
        }
        self.km_constructor(m)?
            .value_parameters
            .iter()
            .position(|vp| vp.vararg_element_type.is_some())
    }

    /// The JVM parameter index (0-based into `proto.params`) of `m`'s `vararg` parameter, if any:
    /// handles both Java trailing `ACC_VARARGS` and Kotlin `vararg` at any parameter position
    /// (including non-trailing `fun sum(vararg xs: Int, scale: Int = 1)`), accounting for leading
    /// synthetic JVM parameters (context parameters, extension receivers, `inner class` outer
    /// `this`, and `enum` `(String, int)`).
    pub(crate) fn call_vararg_param(&self, m: MethodId) -> Option<usize> {
        let s = self.program().symbols();
        let proto = s.get_method(m).and_then(|sym| s.get_proto(sym.proto))?;
        let idx = if let Some(vi) = self.kotlin_vararg_param(m) {
            if let Some(kc) = self.km_constructor(m) {
                let shift = proto.params.len().checked_sub(kc.value_parameters.len())?;
                vi + shift
            } else if let Some(f) = self.km_function(m) {
                let ctx_shift = f.context_parameters.len();
                let ext_shift = usize::from(self.has_extension_receiver(m));
                vi + ctx_shift + ext_shift
            } else if let Some(ma) = find_method(self.scope, m) {
                if ma.kind == dexrs_ast::MethodKind::Constructor {
                    let kf = ma.kotlin.as_deref()?;
                    let shift = proto.params.len().checked_sub(kf.params.len())?;
                    vi + shift
                } else {
                    let ext_shift = usize::from(self.has_extension_receiver(m));
                    vi + ext_shift
                }
            } else {
                let ext_shift = usize::from(self.has_extension_receiver(m));
                vi + ext_shift
            }
        } else if self.last_param_is_vararg(m) {
            proto.params.len().checked_sub(1)?
        } else {
            return None;
        };
        let tid = *proto.params.get(idx)?;
        s.type_desc(tid).starts_with('[').then_some(idx)
    }

    /// Whether `m` is emitted as Kotlin (either an external library method or a program method
    /// whose declaring unit is a Kotlin unit rather than a Java fallback unit).
    fn is_kotlin_emitted_method(&self, m: MethodId) -> bool {
        let Some(planned) = self
            .scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
        else {
            return true;
        };
        if let Some(d) = planned.program.decl_of_method(m) {
            return self
                .scope
                .facts()
                .plan
                .unit_of(d.class)
                .is_some_and(|u| planned.units.is_kotlin_unit(u));
        }
        true
    }

    /// The `KArg::param` index of `kc`'s Kotlin `vararg` parameter (accounting for the leading
    /// extension-receiver slot when `kc` indexes `KArg::param` by JVM parameter position).
    pub(crate) fn kcall_vararg_param(&self, kc: &dexrs_ast::KCall) -> Option<usize> {
        let vi = self.kotlin_vararg_param(kc.target)?;
        let ext_shift =
            usize::from(self.has_extension_receiver(kc.target) && !self.kcall_ext_recv_dropped(kc));
        Some(vi + ext_shift)
    }

    /// Whether `m` is an instance JVM method (has an implicit `this` receiver slot in
    /// `KotlinDecl::params` and IR `Invoke` operands).
    pub(crate) fn is_instance_method(&self, m: MethodId, kind: InvokeKind) -> bool {
        is_instance_method_of(self.scope, m, kind, self.has_extension_receiver(m))
    }

    /// Whether `m` is a Kotlin extension function (top-level or member extension).
    pub(crate) fn has_extension_receiver(&self, m: MethodId) -> bool {
        self.scope
            .sigs()
            .kotlin_method(m)
            .is_some_and(|d| d.receiver.is_some())
            || find_method(self.scope, m)
                .and_then(|a| a.kotlin.as_deref())
                .is_some_and(|kf| kf.receiver.is_some())
            || self
                .km_function(m)
                .is_some_and(|f| f.receiver_parameter_type.is_some())
    }

    /// Whether `kc`'s `KArg::param` indices exclude `kc.target`'s Kotlin extension receiver (so
    /// `param == 0` is the first value parameter rather than the extension receiver).
    ///
    /// True only for static / top-level extension `KCall`s whose producers shift value parameters
    /// to `0..` (non-suspend/non-composable extension calls and static `$default` stubs). Member
    /// extension `KCall`s (where `kc.recv` may hold the dispatch receiver and `param == 0` holds
    /// the extension receiver) and non-`$default` suspend / composable extension `KCall`s index
    /// `KArg::param` by JVM parameter position (`0` = extension receiver, `1` = first value param).
    pub(crate) fn kcall_ext_recv_dropped(&self, kc: &dexrs_ast::KCall) -> bool {
        if !self.has_extension_receiver(kc.target)
            || self.is_instance_method(kc.target, kc.kind)
            || kc.composable
        {
            return false;
        }
        !kc.suspend || kc.default.is_some()
    }

    pub(crate) fn km_function(&self, m: MethodId) -> Option<&crate::km::KmFunction> {
        let planned = self
            .scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())?;
        let kp = &planned.program;
        kp.decl_of_method(m)
            .and_then(|d| kp.index().function(d))
            .or_else(|| {
                kp.library()
                    .method(m)
                    .and_then(|d| kp.library().function(d))
            })
    }

    pub(crate) fn km_constructor(&self, m: MethodId) -> Option<&crate::km::KmConstructor> {
        let planned = self
            .scope
            .facts()
            .plan
            .kotlin()
            .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())?;
        let kp = &planned.program;
        kp.decl_of_method(m)
            .and_then(|d| {
                let crate::plan::MemberDeclKind::Constructor(i) = d.kind else {
                    return None;
                };
                match &kp.metadata(d.class)?.metadata {
                    crate::metadata::KotlinMetadata::Class(c) => c.constructors.get(i as usize),
                    _ => None,
                }
            })
            .or_else(|| {
                let decl = kp.library().method(m)?;
                let crate::plan::MemberDeclKind::Constructor(idx) = decl.kind else {
                    return None;
                };
                match &kp.library().metadata(decl.class)?.metadata {
                    crate::metadata::KotlinMetadata::Class(cls) => {
                        cls.constructors.get(idx as usize)
                    }
                    _ => None,
                }
            })
    }

    /// The parameter types of `m` as Kotlin sees them: metadata slots for a Kotlin callee,
    /// platform types for a Java one, the descriptor's erasures.
    pub(crate) fn params_of(&self, m: MethodId, kind: InvokeKind) -> Option<Vec<KTy>> {
        let program = self.program();
        let s = program.symbols();
        let proto = s.get_proto(s.get_method(m)?.proto)?;
        let decl = self.scope.sigs().kotlin_method(m);
        let instance = match decl {
            Some(d) => d.params.len() == proto.params.len() + 1,
            None => kind != InvokeKind::Static,
        };
        let km_fn = self.km_function(m);
        let km_ctor = if km_fn.is_none() {
            self.km_constructor(m)
        } else {
            None
        };
        let km_ext_offset = km_fn.map_or(0, |f| usize::from(f.receiver_parameter_type.is_some()));
        // A method of this unit without metadata prints a parameter found non-null as `T`
        // (`param_null::infer`), so its callers here must fit that.
        let unit_method = decl.is_none().then(|| find_method(self.scope, m)).flatten();
        let mut out = Vec::with_capacity(proto.params.len());
        for (i, p) in proto.params.iter().enumerate() {
            let ty = desc_jtype(program, *p)?;
            let non_null = unit_method.is_some_and(|x| {
                x.params
                    .get(i)
                    .and_then(|p| x.body.local(p.local)?.kotlin.as_ref())
                    .is_some_and(|k| k.null == KNull::NotNull)
            }) || (decl.is_none() && super::legalise::is_jvm_non_null_param(m, i));
            let null = if non_null {
                Null::NotNull
            } else {
                decl.and_then(|d| d.params.get(i + usize::from(instance)))
                    .map_or(Null::Platform, Null::of_slot)
            };
            let mut kty = of_jtype(&self.known, &ty, null);
            // A generic or `vararg` Kotlin parameter erases to `Object` / `Object[]` on the JVM;
            // keep its nullability but mark it undecided so `Array<String>` fits `vararg T`.
            // For a bare type-parameter parameter (`value: T`) erased to `Object` (unbounded
            // `T : Any?`), `T` may be instantiated as nullable (e.g. `FlowCollector<Any?>.emit`,
            // `ObservableProperty<V>.<init>`), so do not treat the erased slot as strictly non-null.
            let (km_param_ty, is_vararg) = if let Some(kf) = km_fn {
                let pt = if i < km_ext_offset {
                    kf.receiver_parameter_type.as_ref()
                } else {
                    kf.value_parameters
                        .get(i - km_ext_offset)
                        .map(|vp| &vp.type_)
                };
                let va = i >= km_ext_offset
                    && kf
                        .value_parameters
                        .get(i - km_ext_offset)
                        .is_some_and(|vp| vp.vararg_element_type.is_some());
                (pt, va)
            } else if let Some(kc) = km_ctor {
                let pt = kc.value_parameters.get(i).map(|vp| &vp.type_);
                let va = kc
                    .value_parameters
                    .get(i)
                    .is_some_and(|vp| vp.vararg_element_type.is_some());
                (pt, va)
            } else {
                (None, false)
            };
            if is_vararg || km_param_ty.is_some_and(km_type_has_type_param) {
                kty.sure = false;
            }
            if let Some(pt) = km_param_ty {
                if matches!(pt.classifier, crate::km::KmClassifier::TypeParameter(_))
                    && !pt.flags.is_definitely_non_null()
                    && ty.class_id() == Some(self.known.object)
                    && kty.null == Null::NotNull
                {
                    kty.null = Null::Platform;
                }
            }
            out.push(kty);
        }
        Some(out)
    }

    /// The parameter types of a `KCall` target `kc.target` aligned with `KArg::param`: uses
    /// `MethodAst::kotlin` when `kc.target` is in the current unit, otherwise falls back to
    /// [`params_of`](Self::params_of), dropping the extension receiver slot only when `kc`
    /// actually moved it out of `KArg::param` (static / top-level extension calls, never member
    /// extensions where `kc.recv` holds the dispatch receiver and `param == 0` is the extension
    /// receiver).
    pub(crate) fn kcall_params_of(&self, kc: &dexrs_ast::KCall) -> Option<Vec<KTy>> {
        let ext_dropped = self.kcall_ext_recv_dropped(kc);
        if let Some(ast) = find_method(self.scope, kc.target) {
            if let Some(kf) = ast.kotlin.as_deref() {
                let mut out = Vec::with_capacity(
                    kf.params.len() + usize::from(kf.receiver.is_some() && !ext_dropped),
                );
                if let Some(recv) = kf.receiver.as_ref().filter(|_| !ext_dropped) {
                    out.push(of_ktype(&self.known, recv));
                }
                for p in &kf.params {
                    if p.vararg {
                        let arr_ty = ast
                            .body
                            .local(p.local)
                            .map_or_else(|| p.ty.ty.clone().array_of(), |d| d.ty.clone());
                        let mut k = of_jtype(&self.known, &arr_ty, Null::NotNull);
                        k.sure = false;
                        out.push(k);
                    } else {
                        out.push(of_ktype(&self.known, &p.ty));
                    }
                }
                return Some(out);
            }
        }
        let mut params = self.params_of(kc.target, kc.kind)?;
        if ext_dropped && !params.is_empty() {
            params.remove(0);
        }
        Some(params)
    }
}

/// Whether `t` is or directly wraps a Kotlin type parameter (so its JVM erasure is `Object` /
/// `Object[]` or a raw upper bound rather than an invariant concrete type).
fn km_type_has_type_param(t: &crate::km::KmType) -> bool {
    match &t.classifier {
        crate::km::KmClassifier::TypeParameter(_) => true,
        crate::km::KmClassifier::Class(name) if name == "kotlin/Array" => {
            t.arguments.iter().any(|a| match a {
                crate::km::KmTypeProjection::Star => true,
                crate::km::KmTypeProjection::Type { type_, .. } => {
                    matches!(type_.classifier, crate::km::KmClassifier::TypeParameter(_))
                        || type_.arguments.iter().any(|inner| match inner {
                            crate::km::KmTypeProjection::Star => true,
                            crate::km::KmTypeProjection::Type { type_: it, .. } => {
                                matches!(it.classifier, crate::km::KmClassifier::TypeParameter(_))
                            }
                        })
                }
            })
        }
        _ => false,
    }
}

/// The Kotlin type kotlinc sees for a local with [`dexrs_ast::KLocal`] facts: when printed
/// with an explicit type (`explicit_type`), Kotlin cannot write a platform type `T!`, so a
/// nullable or platform local prints `T?` (`Null::Nullable`); otherwise its nullability is
/// [`KLocal::null`](dexrs_ast::KLocal::null).
pub(crate) fn klocal_declared_type(known: &Known, kl: &dexrs_ast::KLocal) -> KTy {
    if kl.explicit_type {
        let null = if kl.ty.nullable {
            Null::Nullable
        } else {
            Null::NotNull
        };
        if kl.ty.fun_type.is_some() {
            let mut k = KTy::unknown(kl.ty.ty.clone());
            k.null = null;
            return k;
        }
        match &kl.ty.ty {
            JType::Prim(p) if !matches!(p, Prim::Void) => KTy::new(kl.ty.ty.clone(), null),
            _ => of_jtype(known, &kl.ty.ty, null),
        }
    } else {
        of_ktype(known, &kl.ty)
    }
}

/// The `MethodAst` of method `m` in the scope's unit.
pub(crate) fn find_method<'a>(scope: &Scope<'a>, m: MethodId) -> Option<&'a MethodAst> {
    if let Some(index) = scope.index() {
        return index.method(m).map(|(_, x)| x);
    }
    scope
        .unit()?
        .classes
        .iter()
        .flat_map(dexrs_ast::ClassAst::methods)
        .find(|x| x.id == m)
}

/// The nullability `f` prints with when `dexrs-ast`'s `kt_field_decl` prints it in its
/// JVM-faithful form (a visible non-`const` `MemberAst::Field` in the current Kotlin unit):
/// `T?`, or `T` where `param_null` found it non-null.
fn jvm_field_null(scope: &Scope<'_>, f: FieldId) -> Option<Null> {
    if let Some(null) = super::legalise::jvm_field_null(f) {
        return Some(null);
    }
    let find_in = |classes: &[dexrs_ast::ClassAst]| -> Option<Null> {
        for c in classes {
            for mem in &c.members {
                if let dexrs_ast::MemberAst::Field(fa) = mem {
                    if fa.id == f {
                        let a = fa.access;
                        let is_const_candidate = a.is_public() && a.is_static() && a.is_final();
                        let null = if fa.kotlin_non_null {
                            Null::NotNull
                        } else {
                            Null::Nullable
                        };
                        return (fa.hidden.is_none()
                            && !fa.ty.is_primitive()
                            && !is_const_candidate)
                            .then_some(null);
                    }
                }
            }
        }
        None
    };
    if let Some(unit) = scope.unit() {
        return find_in(&unit.classes);
    }
    if let Some(idx) = scope.index() {
        if let Some(fsym) = scope.program().symbols().get_field(f) {
            if let Some(c) = idx.class(fsym.class) {
                return find_in(std::slice::from_ref(c));
            }
        }
    }
    None
}

/// Whether `m` is an unfolded Kotlin property getter in a program Kotlin unit (still invoked via
/// `ExprKind::Call` rather than `PropertyRead`), which `kt_fun_from_jvm` prints as `: T?`.
fn is_unfolded_kotlin_getter(scope: &Scope<'_>, mid: MethodId) -> bool {
    let Some(planned) = scope
        .facts()
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<crate::plan::KotlinPlanned>())
    else {
        return false;
    };
    let Some(decl) = planned.program.decl_of_method(mid) else {
        return false;
    };
    if !matches!(decl.kind, crate::plan::MemberDeclKind::Getter(_)) {
        return false;
    }
    if super::legalise::is_folded_or_kotlin_method(mid)
        || !find_method(scope, mid).is_none_or(|m| m.hidden.is_none() && m.kotlin.is_none())
    {
        return false;
    }
    scope
        .facts()
        .plan
        .unit_of(decl.class)
        .is_some_and(|u| planned.units.is_kotlin_unit(u))
}

/// Whether `m` is an instance JVM method (has an implicit `this` receiver slot in
/// `KotlinDecl::params` and IR `Invoke` operands).
pub(crate) fn is_instance_method_of(
    scope: &Scope<'_>,
    m: MethodId,
    kind: InvokeKind,
    has_ext: bool,
) -> bool {
    let program = scope.program();
    if let Some(d) = program.method_def(m).and_then(|(c, i)| c.methods.get(i)) {
        return !d.access.is_static();
    }
    let s = program.symbols();
    let proto_len = s
        .get_method(m)
        .and_then(|ms| s.get_proto(ms.proto))
        .map(|p| p.params.len());
    if let (Some(d), Some(n)) = (scope.sigs().kotlin_method(m), proto_len) {
        return d.params.len() == n + 1;
    }
    kind != InvokeKind::Static && !has_ext
}

/// The `JType` of type `t` by its descriptor.
pub(crate) fn desc_jtype(program: &Program<'_>, mut t: TypeId) -> Option<JType> {
    let s = program.symbols();
    let mut dims = 0usize;
    while let Some(c) = s.component_type(t) {
        dims += 1;
        if dims > MAX_ARRAY_DIMS {
            return None;
        }
        t = c;
    }
    let mut ty = match s.prim(t) {
        Some(p) => JType::Prim(p),
        None => JType::class(t),
    };
    for _ in 0..dims {
        ty = JType::array_of(ty);
    }
    Some(ty)
}

/// Parses a JVM type descriptor string into a [`JType`].
pub(crate) fn parse_desc_jtype(program: &Program<'_>, d: &str) -> Option<JType> {
    let dims = d.bytes().take_while(|&b| b == b'[').count();
    if dims > MAX_ARRAY_DIMS {
        return None;
    }
    let elem = d.get(dims..)?;
    let mut ty = match elem {
        "V" => JType::Prim(Prim::Void),
        "Z" => JType::Prim(Prim::Boolean),
        "B" => JType::Prim(Prim::Byte),
        "C" => JType::Prim(Prim::Char),
        "S" => JType::Prim(Prim::Short),
        "I" => JType::Prim(Prim::Int),
        "J" => JType::Prim(Prim::Long),
        "F" => JType::Prim(Prim::Float),
        "D" => JType::Prim(Prim::Double),
        _ => JType::class(program.symbols().lookup_type(elem)?),
    };
    for _ in 0..dims {
        ty = JType::array_of(ty);
    }
    Some(ty)
}

/// Splits the parameter descriptors out of a JVM method descriptor `(..)R`.
/// A method declared in the same class as another and under the same name.
pub(crate) struct SameNameMethod {
    /// Its JVM descriptor, `(..)R`.
    pub(crate) descriptor: String,
    /// Its access flags.
    pub(crate) access: dexrs_model::AccessFlags,
    /// Whether it is the method asked about.
    pub(crate) is_self: bool,
}

/// The methods `m`'s declaring class declares under `m`'s name (`m` among them), from the
/// program's definition or the framework class set; `None` when the class is unknown or
/// `step` runs out.
pub(crate) fn same_name_methods(
    program: &Program<'_>,
    m: MethodId,
    step: &mut dyn FnMut() -> bool,
) -> Option<Vec<SameNameMethod>> {
    let s = program.symbols();
    let sym = s.get_method(m)?;
    let name = s.get_string(sym.name)?;
    let own_desc = s.proto_descriptor(sym.proto);
    let mut out = Vec::new();
    if let Some(def) = program.class(sym.class) {
        for md in &def.methods {
            if !step() {
                return None;
            }
            let Some(msym) = s.get_method(md.id) else {
                continue;
            };
            if msym.name != sym.name {
                continue;
            }
            out.push(SameNameMethod {
                descriptor: s.proto_descriptor(msym.proto),
                access: md.access,
                is_self: md.id == m,
            });
        }
        return Some(out);
    }
    let fw = program.framework()?;
    let c = fw.find(s.type_desc(sym.class))?;
    for fm in c.methods() {
        if !step() {
            return None;
        }
        if fm.name() != name {
            continue;
        }
        out.push(SameNameMethod {
            descriptor: fm.descriptor().to_owned(),
            access: dexrs_model::AccessFlags(fm.access()),
            is_self: fm.descriptor() == own_desc,
        });
    }
    Some(out)
}

pub(crate) fn parse_param_descs(desc: &str) -> Option<Vec<&str>> {
    let inner = desc.strip_prefix('(')?.split(')').next()?;
    let mut out = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        while bytes.get(i) == Some(&b'[') {
            i += 1;
        }
        match bytes.get(i)? {
            b'L' => {
                while *bytes.get(i)? != b';' {
                    i += 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
        out.push(inner.get(start..i)?);
    }
    Some(out)
}

/// Maps a Kotlin metadata primitive class name (`"kotlin/Int"`, etc.) to its [`Prim`].
pub(crate) fn kotlin_prim_name(name: &str) -> Option<Prim> {
    match name {
        "kotlin/Boolean" => Some(Prim::Boolean),
        "kotlin/Byte" => Some(Prim::Byte),
        "kotlin/Short" => Some(Prim::Short),
        "kotlin/Char" => Some(Prim::Char),
        "kotlin/Int" => Some(Prim::Int),
        "kotlin/Long" => Some(Prim::Long),
        "kotlin/Float" => Some(Prim::Float),
        "kotlin/Double" => Some(Prim::Double),
        _ => None,
    }
}

/// The Kotlin type of literal `l` (`ty` its Java type).
fn literal_type(known: &Known, l: &Literal, ty: &JType) -> KTy {
    match l {
        Literal::Null => KTy::null_lit(),
        Literal::Bool(_) => KTy::prim(Prim::Boolean),
        Literal::Byte(_) => KTy::prim(Prim::Byte),
        Literal::Short(_) => KTy::prim(Prim::Short),
        Literal::Char(_) => KTy::prim(Prim::Char),
        Literal::Int(v) => {
            let mut k = KTy::prim(Prim::Int);
            k.lit = Some(i64::from(*v));
            k
        }
        Literal::Long(_) => KTy::prim(Prim::Long),
        Literal::Float(_) => KTy::prim(Prim::Float),
        Literal::Double(_) => KTy::prim(Prim::Double),
        Literal::Str(_) => match known.string {
            Some(s) => KTy::new(JType::class(s), Null::NotNull),
            None => KTy::new(ty.clone(), Null::NotNull),
        },
    }
}

/// Whether a reference cast of `e` prints `e as T` rather than `e as T?`: delegates to
/// [`dexrs_ast::kotlin_cast_prints_non_null`] after iteratively unwrapping nested reference
/// casts up to the checker's depth limit so the checker, legalise and the Kotlin printer
/// always agree.
#[must_use]
pub fn cast_prints_non_null(e: &Expr) -> bool {
    let mut cur = e;
    let mut depth = 0usize;
    while let ExprKind::Cast { ty, e: inner } = &cur.kind {
        if ty.is_primitive() || depth >= TYPE_DEPTH {
            return false;
        }
        cur = inner;
        depth += 1;
    }
    dexrs_ast::kotlin_cast_prints_non_null(cur)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "unit tests assert directly on Cx::memo epoch invalidation"
)]
mod tests {
    use std::path::PathBuf;

    use dexrs_ast::{Expr, JType, LocalDecl, LocalId};
    use dexrs_container::Artifact;
    use dexrs_idioms::{Plan, PlanParts, Scope, UnitFacts, UnitId};
    use dexrs_model::{Program, Role};
    use dexrs_types::UnitSignatures;

    use super::*;

    #[test]
    fn memo_key_includes_declared_epoch_across_declare_and_clear_declared() {
        let dex_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/check/j.dex");
        let artifact = Artifact::open(dex_path).expect("open j.dex");
        let entries = artifact.dex_entries().expect("dex entries");
        let mut program = Program::new();
        for e in &entries {
            let dex = e.open().expect("open entry");
            program
                .add_dex(&e.to_string(), dex, Role::Primary)
                .expect("add dex");
        }
        program.finish().expect("finish");

        let str_ty = program
            .symbols()
            .lookup_type("Ljava/lang/String;")
            .expect("String type");
        let cls_ty = program.symbols().lookup_type("Ltest/J;").expect("J class");
        let plan = Plan::new(&program, PlanParts::default()).expect("plan");
        let sigs = UnitSignatures::builder(&program).finish();
        let methods = Vec::new();
        let facts = UnitFacts {
            program: &program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &methods,
            lift_other: &|_| None,
        };
        let scope = Scope::new(&facts, cls_ty);

        let locals = vec![LocalDecl::var(JType::class(str_ty))];
        let cx = Cx::new(&scope, &locals, &[], 10_000);
        let env = Env::empty();
        let expr = Expr::local(LocalId(0), JType::class(str_ty));

        // Initial lookup at `Env::empty()` (`version == 0`): undeclared local defaults to Nullable.
        let initial = cx.ty(&expr, &env);
        assert_eq!(initial.null, Null::Nullable);

        // `declare()` must bump `declared_epoch` so the same `(expr_ptr, version == 0)` is NOT
        // served from the stale memo entry.
        cx.declare(LocalId(0), KTy::new(JType::class(str_ty), Null::NotNull));
        let declared = cx.ty(&expr, &env);
        assert_eq!(
            declared.null,
            Null::NotNull,
            "declare() must invalidate memo at Env::empty() (version == 0)"
        );

        // `clear_declared()` must bump `declared_epoch` again so the `NotNull` entry is NOT
        // served from memo after clearing!
        cx.clear_declared();
        let after_clear = cx.ty(&expr, &env);
        assert_eq!(
            after_clear.null,
            Null::Nullable,
            "clear_declared() must never serve stale version == 0 memo entries"
        );
    }

    #[test]
    fn private_jvm_tostring_return_type_is_nullable() {
        let dex_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/k3_compose/clean-compose.dex");
        let artifact = Artifact::open(dex_path).expect("open clean-compose.dex");
        let entries = artifact.dex_entries().expect("dex entries");
        let mut program = Program::new();
        for e in &entries {
            let dex = e.open().expect("open entry");
            program
                .add_dex(&e.to_string(), dex, Role::Primary)
                .expect("add dex");
        }
        program.finish().expect("finish");

        let s = program.symbols();
        let str_ty = s.lookup_type("Ljava/lang/String;").expect("String type");
        let to_string_id = (0..s.method_count())
            .filter_map(|i| u32::try_from(i).ok().map(MethodId))
            .find(|&mid| {
                let ms = s.method(mid);
                s.get_string(ms.name) == Some("toString")
                    && s.get_proto(ms.proto)
                        .is_some_and(|p| p.params.is_empty() && p.ret == str_ty)
            })
            .expect("toString()Ljava/lang/String; method in fixture");
        let cls_ty = s.method(to_string_id).class;

        let plan = Plan::new(&program, PlanParts::default()).expect("plan");
        let sigs = UnitSignatures::builder(&program).finish();
        let methods = Vec::new();
        let facts = UnitFacts {
            program: &program,
            plan: &plan,
            sigs: &sigs,
            unit: UnitId(0),
            methods: &methods,
            lift_other: &|_| None,
        };
        let ret = JType::class(str_ty);
        let scope = Scope::new(&facts, cls_ty)
            .with_method(to_string_id, false)
            .with_return(&ret);

        let public_view = MethodView {
            id: to_string_id,
            kind: dexrs_ast::MethodKind::Instance,
            is_private: false,
            params: &[],
            kotlin: None,
            hidden: false,
            ret_non_null: false,
        };
        let mut cx_pub = Cx::new(&scope, &[], &[], 10_000);
        cx_pub.method = Some(public_view);
        assert_eq!(
            cx_pub.return_type().expect("public toString ret").null,
            Null::NotNull,
            "non-private JVM toString() overrides Any.toString(): String"
        );

        let private_view = MethodView {
            is_private: true,
            ..public_view
        };
        let mut cx_priv = Cx::new(&scope, &[], &[], 10_000);
        cx_priv.method = Some(private_view);
        assert_eq!(
            cx_priv.return_type().expect("private toString ret").null,
            Null::Nullable,
            "private JVM toString() does NOT override Any.toString() and prints `: String?`"
        );
    }
}
