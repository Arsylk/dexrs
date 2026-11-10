//! [`check_types`]: assignment and argument compatibility of a body under
//! [`java_type`](crate::java_type) (`docs/DECOMPILE.md` §8, §10 step 1).
//!
//! Finish runs it on every method after legalise; a body that fails drops one tier with
//! the reason `types`. Checked, in the JLS's terms:
//!
//! - assignment compatibility (§5.2, constant narrowing included) of every assignment, every
//!   local's initialiser (array initialisers element by element, in a declaration and in
//!   `new T[] {..}`), every `return` value against the method's return type (not inside a
//!   lambda, whose return type is its target's), and every resource initialiser;
//! - compound assignments (§15.26.2): the operator's operand rules, and the cast back to
//!   the variable's type, which for a box type exists only from its own primitive
//!   (`Integer i; i += 1L` fails); `+=` concatenates when either side is a `String`, and the
//!   `String` must then convert to the variable's type;
//! - invocation compatibility (§5.3) of every argument of a call, an instance creation, a
//!   `this(..)`/`super(..)` call and a call of a synthesised method, against the parameter
//!   types seen through the receiver, with variable arity;
//! - the operand rules javac enforces: conditions and `!`, `&&`, `||` take `boolean`,
//!   arithmetic and comparisons numeric operands (`+` also a `String`), shifts and `~`
//!   integral ones, `&`, `|`, `^` two booleans or two integral values, `==` no primitive
//!   against an unrelated reference, array accesses an array and an `int`-promotable index,
//!   `throw` a `Throwable`, `switch` an `int`-family, `String` or enum subject, a for-each an
//!   array or `Iterable` whose elements fit the variable, `synchronized` a reference, and
//!   casts between primitive and reference types that a casting context allows (§5.5), as
//!   well as casts between two unrelated classes;
//! - the receiver of a dispatched call typed by a synthesised method's type variable has the
//!   method called: its bounds name the method's class or a subtype (§4.4).
//!
//! Only what is surely wrong fails: an answer the program cannot decide (a type the rules
//! fell back on, a hierarchy beyond the loaded classes, an arity a pass changed) passes.
//!
//! The check types each node once and spends work units as [`java_type`](crate::java_type)
//! does: [`check_types`] under a budget proportional to the body, [`check_types_with_fuel`]
//! from the caller's fuel. A check that runs out fails with [`TypeErrorKind::Budget`], whose
//! fallback reason is `budget`.

use std::fmt;

use dexrs_ast::{
    Body, Expr, ExprKind, JBinOp, JType, JTypeArg, JUnOp, Provenance, Stmt, SynthMethodAst,
};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{InvokeKind, Prim, Subtype};

use crate::scope::Scope;
use crate::typing::{
    Ctx, Typed, Typer, binary_promotion, default_steps, is_integral, is_numeric, jtype_to_type,
    unary_promotion,
};
use crate::walk::{self, Part, WALK_DEPTH};

/// What [`check_types`] found wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TypeErrorKind {
    /// A value does not fit the variable, local or resource it is assigned to.
    Assignment,
    /// An argument does not fit its parameter (by index among the arguments).
    Argument {
        /// The argument's index.
        index: u32,
    },
    /// A returned value does not fit the method's return type.
    Return,
    /// A condition is not a `boolean`.
    Condition,
    /// An operand does not fit its operator.
    Operand,
    /// An array index is not `int`-promotable, or the indexed value not an array.
    Index,
    /// A thrown value is not a `Throwable`.
    Throw,
    /// A `switch` subject has a type Java cannot switch on.
    SwitchSubject,
    /// A for-each loop over something that is neither an array nor an `Iterable`, or whose
    /// elements do not fit the loop variable.
    Iteration,
    /// A cast no casting context allows.
    Cast,
    /// A call's receiver, typed by a synthesised method's type variable, does not have the
    /// method called (its bounds do not).
    Receiver,
    /// The work budget ran out before the check finished; the fallback reason is `budget`.
    Budget,
}

impl fmt::Display for TypeErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assignment => f.write_str("incompatible assignment"),
            Self::Argument { index } => write!(f, "incompatible argument {index}"),
            Self::Return => f.write_str("incompatible return value"),
            Self::Condition => f.write_str("condition is not boolean"),
            Self::Operand => f.write_str("bad operand type"),
            Self::Index => f.write_str("bad array access"),
            Self::Throw => f.write_str("thrown value is not a Throwable"),
            Self::SwitchSubject => f.write_str("bad switch subject"),
            Self::Iteration => f.write_str("bad for-each loop"),
            Self::Cast => f.write_str("inconvertible cast"),
            Self::Receiver => f.write_str("receiver does not have the method"),
            Self::Budget => f.write_str("the typing budget ran out"),
        }
    }
}

/// A body that fails [`check_types`]: what, where, and the types involved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeError {
    /// What is wrong.
    pub kind: TypeErrorKind,
    /// The pre-order index of the statement holding it, as [`dexrs_ast::BodyError`] counts
    /// statements (lambda bodies included).
    pub stmt: u32,
    /// The provenance of the offending expression, or of the nearest enclosing one that has
    /// one.
    pub prov: Option<Provenance>,
    /// The type required, when one is.
    pub expected: Option<JType>,
    /// The type found.
    pub found: Option<JType>,
}

impl TypeError {
    /// The fallback reason the pipeline records for it (`docs/DECOMPILE.md` §11): `budget`
    /// for [`TypeErrorKind::Budget`], `types` otherwise.
    #[must_use]
    pub const fn fallback_reason(&self) -> &'static str {
        match self.kind {
            TypeErrorKind::Budget => "budget",
            _ => "types",
        }
    }
}

impl fmt::Display for TypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at statement {}", self.kind, self.stmt)?;
        if let Some(p) = self.prov {
            write!(f, " ({p})")?;
        }
        Ok(())
    }
}

impl std::error::Error for TypeError {}

/// Checks the assignment and argument compatibility of `body` under JLS typing (see the
/// module documentation). `scope` gives the class, the method and its return type; the
/// local table is `body`'s. The check runs under a budget of
/// [`STEPS_BASE`](crate::STEPS_BASE) plus [`STEPS_PER_NODE`](crate::STEPS_PER_NODE) per
/// statement and expression of the body.
pub fn check_types(body: &Body, scope: &Scope<'_>) -> Result<(), TypeError> {
    let mut fuel = Fuel::new(default_steps(walk::node_count(&body.stmts)));
    check_types_with_fuel(body, scope, &mut fuel)
}

/// [`check_types`], charging `fuel` one work unit per node typed and per step of
/// subtyping and inference. When the fuel runs out the check fails with
/// [`TypeErrorKind::Budget`] (unless it found an error before) and the fuel is empty.
pub fn check_types_with_fuel(
    body: &Body,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> Result<(), TypeError> {
    let scope = scope.with_locals(&body.locals);
    let mut c = Checker::new(&scope, fuel.remaining());
    let r = c.stmts(&body.stmts, false, 0);
    c.finish(r, fuel)
}

/// Checks a synthesised method's body, as [`check_types`] does, in the scope
/// [`Scope::for_synth`] gives.
pub fn check_synth(method: &SynthMethodAst, scope: &Scope<'_>) -> Result<(), TypeError> {
    check_types(&method.body, scope)
}

/// Checks an expression outside a body (a field's initialiser, an enum constant's
/// argument) and, with `target`, its compatibility with that type in an assignment
/// context. The scope's local table is the initialiser's. The budget is as
/// [`check_types`]'s, over the expression's nodes.
pub fn check_expr(expr: &Expr, target: Option<&JType>, scope: &Scope<'_>) -> Result<(), TypeError> {
    let nodes = walk::for_each_expr_in(expr, &mut |_| {}).nodes;
    check_expr_with_fuel(expr, target, scope, &mut Fuel::new(default_steps(nodes)))
}

/// [`check_expr`], charging `fuel` as [`check_types_with_fuel`] does.
pub fn check_expr_with_fuel(
    expr: &Expr,
    target: Option<&JType>,
    scope: &Scope<'_>,
    fuel: &mut Fuel,
) -> Result<(), TypeError> {
    let mut c = Checker::new(scope, fuel.remaining());
    let mut r = c.expr(expr, 0);
    if let (Ok(()), Some(t)) = (&r, target) {
        r = c.fits(expr, t, Ctx::Assign, TypeErrorKind::Assignment);
    }
    c.finish(r, fuel)
}

struct Checker<'s, 'a> {
    t: Typer<'s, 'a>,
    /// The statements entered so far.
    stmt: u32,
    /// The pre-order index of the statement holding what is being checked.
    at: u32,
    /// The provenance of the innermost expression being checked that has one.
    prov: Option<Provenance>,
}

impl<'s, 'a> Checker<'s, 'a> {
    fn new(scope: &'s Scope<'a>, units: u64) -> Self {
        Self {
            t: Typer::new(scope, units),
            stmt: 0,
            at: 0,
            prov: None,
        }
    }

    /// The outcome of the check: its error, else [`TypeErrorKind::Budget`] when the
    /// typing ran out of work units; charges `fuel` with what the typing spent.
    fn finish(&self, r: Result<(), TypeError>, fuel: &mut Fuel) -> Result<(), TypeError> {
        let settled = self.t.settle(fuel);
        r?;
        settled.map_err(|_| self.fail(TypeErrorKind::Budget, None, None, None))
    }

    fn fail(
        &self,
        kind: TypeErrorKind,
        prov: Option<Provenance>,
        expected: Option<JType>,
        found: Option<JType>,
    ) -> TypeError {
        TypeError {
            kind,
            stmt: self.at,
            prov: prov.or(self.prov),
            expected,
            found,
        }
    }

    /// Fails with `kind` when `e` surely does not fit `target` in `ctx`.
    fn fits(
        &self,
        e: &Expr,
        target: &JType,
        ctx: Ctx,
        kind: TypeErrorKind,
    ) -> Result<(), TypeError> {
        if self.t.compatible(e, target, ctx) == Subtype::No {
            let found = self.t.ty(e).ty;
            return Err(self.fail(kind, e.prov, Some(target.clone()), Some(found)));
        }
        Ok(())
    }

    fn stmts(&mut self, stmts: &[Stmt], lambda: bool, depth: usize) -> Result<(), TypeError> {
        if depth > WALK_DEPTH {
            return Ok(());
        }
        for s in stmts {
            let at = self.stmt;
            self.stmt = self.stmt.saturating_add(1);
            self.at = at;
            self.stmt_own(s, lambda)?;
            let mut err = None;
            walk::stmt_parts(s, &mut |p| {
                if err.is_some() {
                    return;
                }
                // A part after a nested statement list (a for loop's updates after its
                // body) still belongs to this statement.
                self.at = at;
                let r = match p {
                    Part::Stmts(list) => self.stmts(list, lambda, depth + 1),
                    Part::Expr(e) => self.expr(e, depth + 1),
                };
                if let Err(x) = r {
                    err = Some(x);
                }
            });
            if let Some(x) = err {
                return Err(x);
            }
        }
        Ok(())
    }

    /// The checks of statement `s` itself (not of its parts).
    fn stmt_own(&self, s: &Stmt, lambda: bool) -> Result<(), TypeError> {
        let scope = self.t.scope;
        match s {
            Stmt::Declare {
                local,
                init: Some(e),
            } => {
                if let Some(t) = scope.local_type(*local) {
                    self.fits(e, t, Ctx::Assign, TypeErrorKind::Assignment)?;
                }
            }
            Stmt::Return(Some(e)) if !lambda => {
                if let Some(ret) = scope.ret().filter(|r| !r.is_void()) {
                    self.fits(e, ret, Ctx::Assign, TypeErrorKind::Return)?;
                }
            }
            Stmt::If { cond, .. } | Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => {
                self.boolean(cond, TypeErrorKind::Condition)?;
            }
            Stmt::For { cond: Some(c), .. } => self.boolean(c, TypeErrorKind::Condition)?,
            Stmt::Switch { subject, .. } => self.switch_subject(subject)?,
            Stmt::Throw(e) => {
                let ty = self.t.ty(e);
                let throwable = JType::class(self.t.program().throwable_type());
                if ty.sure && self.t.subtype(&ty.ty, &throwable) == Subtype::No {
                    return Err(self.fail(
                        TypeErrorKind::Throw,
                        e.prov,
                        Some(throwable),
                        Some(ty.ty),
                    ));
                }
            }
            Stmt::Synchronized { lock, .. } => {
                let ty = self.t.ty(lock);
                if ty.sure && ty.ty.is_primitive() {
                    return Err(self.fail(TypeErrorKind::Operand, lock.prov, None, Some(ty.ty)));
                }
            }
            Stmt::ForEach { var, iter, .. } => self.for_each(*var, iter)?,
            Stmt::CtorCall {
                kind,
                ctor: Some(c),
                args,
                ..
            } => {
                let class = scope.class();
                let recv = match kind {
                    dexrs_ast::CtorKind::Super => self.t.super_type(class),
                    dexrs_ast::CtorKind::This => Some(self.t.this_type(class)),
                }
                .map(Typed::sure);
                if let Some((params, varargs)) =
                    self.t
                        .params_of(*c, InvokeKind::Direct, recv.as_ref(), &[], args)
                {
                    self.args(&params, varargs, args)?;
                }
            }
            Stmt::Try { resources, .. } => {
                for r in resources {
                    if let (Some(e), Some(t)) = (&r.init, scope.local_type(r.local)) {
                        self.fits(e, t, Ctx::Assign, TypeErrorKind::Assignment)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr, depth: usize) -> Result<(), TypeError> {
        if depth > WALK_DEPTH {
            return Ok(());
        }
        let saved = self.prov;
        let at = self.at;
        if e.prov.is_some() {
            self.prov = e.prov;
        }
        let mut err = None;
        walk::expr_parts(e, &mut |p| {
            if err.is_some() {
                return;
            }
            // The statements of a block lambda before this part moved the index on.
            self.at = at;
            let r = match p {
                Part::Expr(x) => self.expr(x, depth + 1),
                Part::Stmts(list) => self.stmts(list, true, depth + 1),
            };
            if let Err(x) = r {
                err = Some(x);
            }
        });
        if let Some(x) = err {
            return Err(x);
        }
        self.at = at;
        let r = self.expr_own(e);
        self.prov = saved;
        r
    }

    /// The checks of expression `e` itself (not of its operands).
    fn expr_own(&self, e: &Expr) -> Result<(), TypeError> {
        match &e.kind {
            ExprKind::Assign {
                target,
                op: None,
                value,
            } => {
                let t = self.t.ty(target);
                if t.sure {
                    self.fits(value, &t.ty, Ctx::Assign, TypeErrorKind::Assignment)?;
                }
            }
            ExprKind::Assign {
                target,
                op: Some(op),
                value,
            } => self.compound(e, *op, target, value)?,
            ExprKind::Call {
                recv,
                target: InvokeTarget::Method(m),
                kind,
                type_args,
                args,
            } => {
                let r = recv.as_deref().map(|x| self.t.call_receiver(x, *m));
                if let (Some(x), Some(r)) = (recv.as_deref(), &r) {
                    self.receiver_has(x, r, *m, *kind)?;
                }
                if let Some((params, varargs)) =
                    self.t.params_of(*m, *kind, r.as_ref(), type_args, args)
                {
                    self.args(&params, varargs, args)?;
                }
            }
            ExprKind::ExternCall {
                class,
                name,
                descriptor,
                kind,
                recv,
                args,
                ..
            } => {
                // Its arguments against the declaration its class, name and descriptor
                // resolve to (`docs/DEOBF.md` §2.2), as for a call of a method with an id.
                let r = recv.as_deref().map(|x| self.t.extern_receiver(x, *class));
                if let Some((params, varargs)) =
                    self.t
                        .extern_params(*class, name, descriptor, *kind, r.as_ref())
                {
                    self.args(&params, varargs, args)?;
                }
            }
            ExprKind::New {
                ty,
                ctor: Some(c),
                args,
                ..
            } => {
                // A type with a wildcard argument prints as the diamond `new C<>(..)`,
                // whose arguments javac infers from the context: the parameters are then
                // taken by their erasure.
                let diamond = matches!(ty, JType::Class { args, .. } if args.iter().any(JTypeArg::is_wildcard));
                let recv = Typed::sure(if diamond { ty.raw() } else { ty.clone() });
                if let Some((params, varargs)) =
                    self.t
                        .params_of(*c, InvokeKind::Direct, Some(&recv), &[], args)
                {
                    self.args(&params, varargs, args)?;
                }
            }
            ExprKind::SynthCall {
                class, name, args, ..
            } => {
                let found = self.t.unit_class(*class).and_then(|c| c.synth_method(name));
                if let Some(s) = found {
                    // A parameter typed by the method's own type variable takes any
                    // argument within the variable's bound (javac infers the variable).
                    let object = JType::class(self.t.program().object_type());
                    let params: Vec<Typed> = s
                        .params
                        .iter()
                        .filter_map(|p| s.body.local(p.local))
                        .map(|d| match &d.ty {
                            JType::TypeVar {
                                owner: dexrs_ast::JTypeVarOwner::Synth,
                                index,
                                ..
                            } => Typed::sure(
                                s.type_params
                                    .get(usize::from(*index))
                                    .and_then(|tp| tp.bounds.first().cloned())
                                    .unwrap_or_else(|| object.clone()),
                            ),
                            t => Typed::sure(t.clone()),
                        })
                        .collect();
                    if params.len() == s.params.len() {
                        self.args(&params, s.access.is_varargs(), args)?;
                    }
                }
            }
            ExprKind::Unary { op, e: x } => match op {
                JUnOp::Not => self.boolean(x, TypeErrorKind::Operand)?,
                JUnOp::Neg | JUnOp::Plus => self.kind_of(x, is_numeric)?,
                JUnOp::BitNot => self.kind_of(x, is_integral)?,
                JUnOp::PreInc | JUnOp::PreDec | JUnOp::PostInc | JUnOp::PostDec => {
                    self.kind_of(x, is_numeric)?;
                }
            },
            ExprKind::Binary { op, l, r } => {
                let string_concat = *op == JBinOp::Add
                    && (self.t.is_string(&self.t.ty(l).ty) || self.t.is_string(&self.t.ty(r).ty));
                if !string_concat {
                    self.binary_operands(e, *op, l, r)?;
                }
            }
            ExprKind::Cond { c, .. } => self.boolean(c, TypeErrorKind::Condition)?,
            ExprKind::ArrayIndex { arr, idx } => {
                self.array(arr)?;
                let i = self.t.ty(idx);
                let ok = self.t.unboxed(&i.ty).is_some_and(|p| {
                    matches!(p, Prim::Byte | Prim::Short | Prim::Char | Prim::Int)
                });
                if !ok && i.sure && !matches!(i.ty, JType::TypeVar { .. } | JType::Wildcard(_)) {
                    return Err(self.fail(
                        TypeErrorKind::Index,
                        idx.prov,
                        Some(JType::INT),
                        Some(i.ty),
                    ));
                }
            }
            ExprKind::ArrayLength(a) => self.array(a)?,
            ExprKind::NewArray {
                ty: JType::Array(component),
                init: Some(items),
                ..
            } => {
                // JLS §10.6: each element in an assignment context.
                for x in items {
                    self.fits(x, component, Ctx::Assign, TypeErrorKind::Assignment)?;
                }
            }
            ExprKind::Cast { ty, e: x } => self.cast(ty, x)?,
            ExprKind::InstanceOf { e: x, .. } => {
                let t = self.t.ty(x);
                if t.sure && t.ty.is_primitive() {
                    return Err(self.fail(TypeErrorKind::Operand, x.prov, None, Some(t.ty)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A dispatched call of `m` on receiver `x`, typed `r`, whose type is a type variable of
    /// a synthesised method: the variable's bounds must have the method (JLS §4.4: the
    /// members of a type variable are those of its bounds). Other receivers are not checked
    /// here: their types come from the code, where an unsure answer would only add false
    /// failures.
    fn receiver_has(
        &self,
        x: &Expr,
        r: &Typed,
        m: dexrs_model::MethodId,
        kind: InvokeKind,
    ) -> Result<(), TypeError> {
        let synth_var = matches!(
            r.ty,
            JType::TypeVar {
                owner: dexrs_ast::JTypeVarOwner::Synth,
                ..
            }
        );
        if !r.sure || !synth_var || !matches!(kind, InvokeKind::Virtual | InvokeKind::Interface) {
            return Ok(());
        }
        let Some(declaring) = self.t.program().symbols().get_method(m).map(|s| s.class) else {
            return Ok(());
        };
        let owner = JType::class(declaring);
        if self.t.subtype_unchecked(&r.ty, &owner) == Subtype::No {
            return Err(self.fail(
                TypeErrorKind::Receiver,
                x.prov,
                Some(owner),
                Some(r.ty.clone()),
            ));
        }
        Ok(())
    }

    /// The compound assignment `target op= value` (JLS §15.26.2): `target = (T) (target op
    /// value)` with `T` the variable's type.
    fn compound(&self, e: &Expr, op: JBinOp, target: &Expr, value: &Expr) -> Result<(), TypeError> {
        let var = self.t.ty(target);
        let val = self.t.ty(value);
        if op == JBinOp::Add && (self.t.is_string(&var.ty) || self.t.is_string(&val.ty)) {
            // A concatenation: its String result must convert to the variable's type.
            let Some(string) = self.t.known().string.map(JType::class) else {
                return Ok(());
            };
            if var.sure
                && self.t.type_compatible(&string, &var.ty, None, Ctx::Assign) == Subtype::No
            {
                return Err(self.fail(
                    TypeErrorKind::Assignment,
                    e.prov,
                    Some(var.ty),
                    Some(string),
                ));
            }
            return Ok(());
        }
        self.binary_operands(e, op, target, value)?;
        // A primitive variable takes any result by the implicit narrowing; a box type only
        // its own primitive, which the cast boxes.
        let boxed = match &var.ty {
            JType::Class { ty, .. } if var.sure && val.sure => self.t.known().unbox(*ty),
            _ => None,
        };
        let Some(prim) = boxed else {
            return Ok(());
        };
        let result = match (op, self.t.unboxed(&val.ty)) {
            (JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr, _) => unary_promotion(prim),
            (JBinOp::And | JBinOp::Or | JBinOp::Xor, Some(Prim::Boolean))
                if prim == Prim::Boolean =>
            {
                Some(Prim::Boolean)
            }
            (_, Some(other)) => binary_promotion(prim, other),
            (_, None) => None,
        };
        match result {
            Some(r) if r != prim => Err(self.fail(
                TypeErrorKind::Assignment,
                e.prov,
                Some(var.ty),
                Some(JType::Prim(r)),
            )),
            _ => Ok(()),
        }
    }

    /// Checks `args` against `params`, with variable arity when `varargs`. An arity that
    /// does not match passes (a pass may have dropped arguments the declaration still lists).
    fn args(&self, params: &[Typed], varargs: bool, args: &[Expr]) -> Result<(), TypeError> {
        let one = |i: usize, a: &Expr, p: &Typed| -> Result<(), TypeError> {
            if p.sure {
                self.fits(
                    a,
                    &p.ty,
                    Ctx::Invoke,
                    TypeErrorKind::Argument {
                        index: u32::try_from(i).unwrap_or(u32::MAX),
                    },
                )?;
            }
            Ok(())
        };
        let n = params.len();
        if varargs && n > 0 {
            let fixed = n - 1;
            if args.len() < fixed {
                return Ok(());
            }
            for (i, (a, p)) in args.iter().zip(params).take(fixed).enumerate() {
                one(i, a, p)?;
            }
            let Some(last) = params.last() else {
                return Ok(());
            };
            let comp = last.ty.component().cloned().map(|c| Typed {
                ty: c,
                sure: last.sure,
            });
            let rest = args.get(fixed..).unwrap_or_default();
            if let ([a], true) = (rest, args.len() == n) {
                // The array itself, or a single element.
                if self.t.compatible(a, &last.ty, Ctx::Invoke) != Subtype::No {
                    return Ok(());
                }
            }
            if let Some(c) = comp {
                for (k, a) in rest.iter().enumerate() {
                    one(fixed + k, a, &c)?;
                }
            }
            return Ok(());
        }
        if args.len() != n {
            return Ok(());
        }
        for (i, (a, p)) in args.iter().zip(params).enumerate() {
            one(i, a, p)?;
        }
        Ok(())
    }

    /// Fails with `kind` when `e` is surely not a `boolean` (or `Boolean`).
    fn boolean(&self, e: &Expr, kind: TypeErrorKind) -> Result<(), TypeError> {
        let t = self.t.ty(e);
        if !t.sure {
            return Ok(());
        }
        let bad = match self.t.unboxed(&t.ty) {
            Some(p) => p != Prim::Boolean,
            None => !matches!(t.ty, JType::TypeVar { .. } | JType::Wildcard(_)),
        };
        if bad {
            return Err(self.fail(kind, e.prov, Some(JType::BOOLEAN), Some(t.ty)));
        }
        Ok(())
    }

    /// Fails when `e` surely unboxes to no primitive `ok` accepts.
    fn kind_of(&self, e: &Expr, ok: fn(Prim) -> bool) -> Result<(), TypeError> {
        let t = self.t.ty(e);
        if !t.sure {
            return Ok(());
        }
        let bad = match self.t.unboxed(&t.ty) {
            Some(p) => !ok(p),
            None => !matches!(t.ty, JType::TypeVar { .. } | JType::Wildcard(_)),
        };
        if bad {
            return Err(self.fail(TypeErrorKind::Operand, e.prov, None, Some(t.ty)));
        }
        Ok(())
    }

    /// The operand rules of binary operator `op` (and of its compound assignment).
    #[allow(
        clippy::many_single_char_names,
        reason = "the JLS's names: l and r for the operands, a and b for their types"
    )]
    fn binary_operands(&self, e: &Expr, op: JBinOp, l: &Expr, r: &Expr) -> Result<(), TypeError> {
        let (a, b) = (self.t.ty(l), self.t.ty(r));
        if !(a.sure && b.sure) {
            return Ok(());
        }
        let opaque = |t: &JType| matches!(t, JType::TypeVar { .. } | JType::Wildcard(_));
        if opaque(&a.ty) || opaque(&b.ty) {
            return Ok(());
        }
        let (pa, pb) = (self.t.unboxed(&a.ty), self.t.unboxed(&b.ty));
        let both = |f: fn(Prim) -> bool| pa.is_some_and(f) && pb.is_some_and(f);
        let ok = match op {
            JBinOp::Add
            | JBinOp::Sub
            | JBinOp::Mul
            | JBinOp::Div
            | JBinOp::Rem
            | JBinOp::Lt
            | JBinOp::Le
            | JBinOp::Gt
            | JBinOp::Ge => both(is_numeric),
            JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr => both(is_integral),
            JBinOp::And | JBinOp::Or | JBinOp::Xor => {
                both(|p| p == Prim::Boolean) || both(is_integral)
            }
            JBinOp::CondAnd | JBinOp::CondOr => both(|p| p == Prim::Boolean),
            JBinOp::Eq | JBinOp::Ne => {
                let prim_numeric = |t: &JType| matches!(t, JType::Prim(p) if is_numeric(*p));
                let prim_bool = |t: &JType| matches!(t, JType::Prim(Prim::Boolean));
                // Two references (or null) pass: castability is not checked.
                both(is_numeric)
                    || both(|p| p == Prim::Boolean)
                    || !(prim_numeric(&a.ty)
                        || prim_numeric(&b.ty)
                        || prim_bool(&a.ty)
                        || prim_bool(&b.ty))
            }
        };
        if ok {
            Ok(())
        } else {
            Err(self.fail(TypeErrorKind::Operand, e.prov, Some(a.ty), Some(b.ty)))
        }
    }

    /// Fails when `arr` is surely not an array.
    fn array(&self, arr: &Expr) -> Result<(), TypeError> {
        let t = self.t.ty(arr);
        if t.sure
            && !matches!(
                t.ty,
                JType::Array(_) | JType::Null | JType::TypeVar { .. } | JType::Wildcard(_)
            )
        {
            return Err(self.fail(TypeErrorKind::Index, arr.prov, None, Some(t.ty)));
        }
        Ok(())
    }

    /// JLS §5.5, for the cases javac rejects that the rules can decide.
    fn cast(&self, ty: &JType, x: &Expr) -> Result<(), TypeError> {
        let s = self.t.ty(x);
        if !s.sure {
            return Ok(());
        }
        let bad = match (ty, &s.ty) {
            (JType::Prim(tp), JType::Prim(sp)) => (*tp == Prim::Boolean) != (*sp == Prim::Boolean),
            (JType::Prim(tp), JType::Null) => *tp != Prim::Void,
            (JType::Prim(tp), sref) => match self.t.unboxed(sref) {
                // Unboxing, then a widening primitive conversion.
                Some(p) => !crate::typing::widens_prim(p, *tp),
                // A checked cast to the box, then unboxing: the operand's type must be a
                // supertype of the box.
                None => match self.t.boxed(*tp) {
                    Some(b) => {
                        self.t.subtype(&b, sref) == Subtype::No
                            && !matches!(
                                sref,
                                JType::TypeVar { .. } | JType::Wildcard(_) | JType::Intersection(_)
                            )
                    }
                    None => false,
                },
            },
            (tref, JType::Prim(sp)) => match self.t.boxed(*sp) {
                Some(b) => {
                    self.t.subtype(&b, tref) == Subtype::No
                        && !matches!(tref, JType::TypeVar { .. } | JType::Intersection(_))
                }
                None => false,
            },
            (JType::Class { ty: t, .. }, JType::Class { ty: c, .. }) => {
                self.t.is_interface(*t) == Some(false)
                    && self.t.is_interface(*c) == Some(false)
                    && self.t.program().is_subtype(*c, *t) == Subtype::No
                    && self.t.program().is_subtype(*t, *c) == Subtype::No
            }
            _ => false,
        };
        if bad {
            return Err(self.fail(TypeErrorKind::Cast, x.prov, Some(ty.clone()), Some(s.ty)));
        }
        Ok(())
    }

    fn switch_subject(&self, subject: &Expr) -> Result<(), TypeError> {
        let t = self.t.ty(subject);
        if !t.sure {
            return Ok(());
        }
        let ok = match self.t.unboxed(&t.ty) {
            Some(p) => matches!(p, Prim::Byte | Prim::Short | Prim::Char | Prim::Int),
            None => match &t.ty {
                JType::Class { ty, .. } => {
                    self.t.is_string(&t.ty) || self.is_enum(*ty) != Some(false)
                }
                JType::TypeVar { .. } | JType::Wildcard(_) => true,
                _ => false,
            },
        };
        if ok {
            Ok(())
        } else {
            Err(self.fail(TypeErrorKind::SwitchSubject, subject.prov, None, Some(t.ty)))
        }
    }

    /// Whether `ty` is an enum class: `ACC_ENUM` or a subclass of `java.lang.Enum`.
    fn is_enum(&self, ty: dexrs_model::TypeId) -> Option<bool> {
        let program = self.t.program();
        if let Some(c) = self.t.unit_class(ty) {
            if c.kind == dexrs_ast::JClassKind::Enum || c.access.is_enum() {
                return Some(true);
            }
        }
        let decl = program.class_decl(ty)?;
        if decl.class_access.is_enum() {
            return Some(true);
        }
        match self.t.known().enum_ {
            Some(e) => match program.is_subtype(ty, e) {
                Subtype::Yes => Some(true),
                Subtype::No => Some(false),
                Subtype::Unknown => None,
            },
            None => None,
        }
    }

    fn for_each(&self, var: dexrs_ast::LocalId, iter: &Expr) -> Result<(), TypeError> {
        let Some(var_ty) = self.t.scope.local_type(var) else {
            return Ok(());
        };
        let it = self.t.ty(iter);
        if !it.sure {
            return Ok(());
        }
        let elem: Option<Typed> = match &it.ty {
            JType::Array(c) => Some(Typed::sure((**c).clone())),
            JType::TypeVar { .. } | JType::Wildcard(_) | JType::Intersection(_) => None,
            JType::Class { .. } => {
                let Some(iterable) = self.t.known().iterable else {
                    return Ok(());
                };
                match self.t.subtype_unchecked(&it.ty, &JType::class(iterable)) {
                    Subtype::No => {
                        return Err(self.fail(
                            TypeErrorKind::Iteration,
                            iter.prov,
                            Some(JType::class(iterable)),
                            Some(it.ty),
                        ));
                    }
                    Subtype::Unknown => None,
                    Subtype::Yes => {
                        let args = jtype_to_type(&it.ty)
                            .and_then(|x| self.t.sigs().as_super(&x, iterable));
                        match args.as_deref() {
                            Some([a]) => self.t.arg_to_j(a).map(|a| match a {
                                JTypeArg::Type(x) | JTypeArg::Extends(x) => Typed::sure(x),
                                JTypeArg::Any | JTypeArg::Super(_) => Typed::sure(self.t.object()),
                            }),
                            // A raw Iterable yields Object.
                            _ if matches!(&it.ty, JType::Class { args, .. } if args.is_empty()) => {
                                Some(Typed::sure(self.t.object()))
                            }
                            _ => None,
                        }
                    }
                }
            }
            JType::Prim(_) | JType::Null => {
                return Err(self.fail(TypeErrorKind::Iteration, iter.prov, None, Some(it.ty)));
            }
        };
        if let Some(e) = elem {
            if self.t.type_compatible(&e.ty, var_ty, None, Ctx::Assign) == Subtype::No {
                return Err(self.fail(
                    TypeErrorKind::Iteration,
                    iter.prov,
                    Some(var_ty.clone()),
                    Some(e.ty),
                ));
            }
        }
        Ok(())
    }
}
