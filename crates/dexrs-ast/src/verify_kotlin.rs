//! The structural check of Kotlin code (`docs/KOTLIN.md` §8): [`verify_kotlin`] checks a
//! body as [`verify`](crate::verify()) does, with the Kotlin nodes allowed and checked, and
//! the nodes neither language prints rejected.
//!
//! Besides every rule of [`verify`](crate::verify()) (scopes, labels, constructor calls,
//! `this` in static code, assignment targets, nesting limits) it checks:
//!
//! - labels of `break@L` and `continue@L`, a `for (x in r)` declaring its variable in the
//!   loop's scope, a `when` subject binding in the `when`'s scope, a `try` expression's
//!   catch parameter in its clause, a lambda's parameters in its body;
//! - an elvis default `break` or `continue` jumps only to a loop around it inside the body
//!   it is in (never across a lambda), a labeled one to an enclosing label (a labeled
//!   `continue` to a loop);
//! - a `suspend` call ([`KCall::suspend`]) and `coroutineContext` only in a suspend
//!   context: the body of a `suspend` function or of a `suspend` lambda (a lambda that is
//!   not `suspend` is not one, even inside a suspend function);
//! - a composable call ([`KCall::composable`]), `remember { }` and `key(..) { }` only in a
//!   composable context: a `@Composable` function's body or a `@Composable` lambda's;
//!   a `key` block that no `return`, `break` or `continue` leaves (a labeled one to a
//!   label outside it, an unlabeled one to a loop outside it, a `return` outside any
//!   lambda inside it, an elvis default doing the same);
//! - a [`KCall`]'s arguments name distinct parameters in increasing order and, with the
//!   program's symbols, fewer than the target's JVM parameters;
//! - a safe call's access has its receiver slot empty;
//! - no node without a Kotlin form: an `invoke-custom` call site, a method handle or
//!   method type constant, an `invoke-super` on another object than `this`, a
//!   `monitor-enter` or `monitor-exit` (`no Kotlin form: <node>`).
//!
//! Kotlin code is not checked for Java's rules that the Kotlin printer does not need:
//! none differ in this version (a record's compact constructor never occurs in a Kotlin
//! unit).

use dexrs_model::Symbols;

use super::{BodyError, BodyErrorKind, Check, Checker};
use crate::expr::{Expr, ExprKind, LambdaBody};
use crate::kotlin::{
    ElvisDefault, KBlock, KClassKind, KFlags, KInit, KotlinClassDecl, TemplatePart, WhenCond,
};
use crate::stmt::{Body, LabelId, Stmt};
use crate::unit::{ClassAst, MethodAst, MethodKind};

#[cfg(doc)]
use crate::kotlin::KCall;

/// The context Kotlin code is checked in ([`verify_kotlin`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct KotlinBodyCx<'a> {
    /// Whether the code is a suspend function's body (suspend calls allowed).
    pub suspend: bool,
    /// Whether the code is a `@Composable` function's body (composable calls, `remember`
    /// and `key` allowed).
    pub composable: bool,
    /// The program's symbols, for the checks that read a target's declaration (a call's
    /// parameter count); `None` skips them.
    pub symbols: Option<&'a Symbols>,
    /// Whether the code is a custom accessor of a property with a backing field (`field`
    /// allowed).
    pub backing_field: bool,
}

/// The Kotlin part of a [`Checker`]'s state.
pub(super) struct KtState<'a> {
    /// The program's symbols, when known.
    symbols: Option<&'a Symbols>,
    /// Whether the innermost function or lambda is a suspend context.
    suspend: bool,
    /// Whether the innermost function or lambda is a composable context.
    composable: bool,
    /// The innermost `key` block's limits: what was enclosing it when it began (the labels
    /// in scope, the loops and breakable statements around it, the lambda depth).
    key: Option<KeyLimits>,
    /// Whether `field` is allowed (a custom accessor of a property with a backing field).
    backing_field: bool,
}

/// What encloses a `key` block where it begins: a jump to any of it leaves the block.
#[derive(Clone, Copy)]
struct KeyLimits {
    labels: usize,
    loops: u32,
    breakables: u32,
    lambda_depth: u32,
}

/// Checks the structure of `body`, Kotlin code of a method of kind `kind`, in context `cx`.
///
/// # Errors
///
/// The first failed check, as [`verify`](crate::verify()) reports it.
pub fn verify_kotlin(
    body: &Body,
    kind: MethodKind,
    cx: &KotlinBodyCx<'_>,
) -> Result<(), BodyError> {
    let mut c = Checker::new_kotlin(&body.locals, kind, KtState::new(cx))?;
    let first = body
        .stmts
        .iter()
        .position(|s| !matches!(s, Stmt::Comment(_)));
    let first_is_ctor =
        first.is_some_and(|i| matches!(body.stmts.get(i), Some(Stmt::CtorCall { .. })));
    if kind == MethodKind::Constructor && !first_is_ctor {
        return Err(BodyError {
            kind: BodyErrorKind::MissingCtorCall,
            stmt: 0,
            prov: None,
        });
    }
    for (i, s) in body.stmts.iter().enumerate() {
        let allowed = kind == MethodKind::Constructor && Some(i) == first;
        c.stmt(s, allowed)?;
    }
    Ok(())
}

/// Checks method `m` of a Kotlin unit's class `class` as [`verify_kotlin`] does: its body,
/// unless it has none, in the context its Kotlin declaration gives (`suspend`,
/// `@Composable`), and the default values of its Kotlin parameters, over the body's local
/// table with every parameter in scope. A method without a Kotlin declaration is checked
/// as a plain function.
///
/// # Errors
///
/// The first failed check.
pub fn verify_kotlin_method(
    class: &ClassAst,
    m: &MethodAst,
    symbols: Option<&Symbols>,
) -> Result<(), BodyError> {
    let _ = class;
    let flags = m
        .kotlin
        .as_ref()
        .map_or(KFlags::NONE, |k| k.modifiers.flags);
    let cx = KotlinBodyCx {
        suspend: flags.contains(KFlags::SUSPEND),
        composable: flags.contains(KFlags::COMPOSABLE),
        symbols,
        backing_field: false,
    };
    if let Some(k) = &m.kotlin {
        for tp in &k.type_params {
            for b in &tp.bounds {
                check_ktype_decl(b)?;
            }
        }
        if let Some(r) = &k.receiver {
            check_ktype_decl(r)?;
        }
        for p in &k.params {
            check_ktype_decl(&p.ty)?;
        }
        check_ktype_decl(&k.ret)?;
        let defaults: Vec<&Expr> = k.params.iter().filter_map(|p| p.default.as_ref()).collect();
        if !defaults.is_empty() || k.receiver_local.is_some() {
            let mut c = Checker::new_kotlin(&m.body.locals, m.kind, KtState::new(&cx))?;
            if let Some(r) = k.receiver_local {
                c.use_local(r)?;
            }
            for p in &k.params {
                c.use_local(p.local)?;
            }
            for d in defaults {
                c.expr(d)?;
            }
        }
    } else {
        check_jtype_decl(&m.ret)?;
    }
    for t in &m.throws {
        check_jtype_decl(t)?;
    }
    if m.has_no_body() {
        return Ok(());
    }
    verify_kotlin(&m.body, m.kind, &cx)
}

fn check_ktype_decl(ty: &crate::kotlin::KType) -> Check {
    if ty.fits_depth(crate::MAX_TYPE_DEPTH) {
        Ok(())
    } else {
        Err(BodyError {
            kind: BodyErrorKind::TypeTooDeep,
            stmt: 0,
            prov: None,
        })
    }
}

fn check_jtype_decl(ty: &crate::ty::JType) -> Check {
    if ty.fits_kotlin_depth(crate::MAX_TYPE_DEPTH) {
        Ok(())
    } else {
        Err(BodyError {
            kind: BodyErrorKind::TypeTooDeep,
            stmt: 0,
            prov: None,
        })
    }
}

/// Checks the class-level Kotlin code of `class` ([`ClassAst::kotlin`]), over
/// [`KotlinClassDecl::locals`]: the primary constructor's parameters (which must be
/// parameters of that table) and their defaults, the delegation arguments, the property
/// initialisers and delegates and the `init` blocks in source order, each property's
/// custom accessors over their own tables, as code with `this` (an object's or a class's
/// initialisation) or, for a facade's top-level declarations (`facade`), as static code.
/// A class without a Kotlin declaration passes.
///
/// # Errors
///
/// The first failed check.
pub fn verify_kotlin_class(
    class: &ClassAst,
    facade: bool,
    symbols: Option<&Symbols>,
) -> Result<(), BodyError> {
    let Some(decl) = class.kotlin.as_deref() else {
        return Ok(());
    };
    let kind = if facade {
        MethodKind::Static
    } else {
        MethodKind::Instance
    };
    let cx = KotlinBodyCx {
        suspend: false,
        composable: false,
        symbols,
        backing_field: false,
    };
    class_code(decl, kind, &cx)?;
    if let Some(p) = &decl.primary {
        let is_object = matches!(
            decl.kind,
            KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
        );
        if is_object && !p.params.is_empty() {
            return Err(BodyError {
                kind: BodyErrorKind::ObjectPrimaryParams,
                stmt: 0,
                prov: None,
            });
        }
    }
    backing_fields_not_assigned_in_init(decl)?;
    for p in &decl.properties {
        let acx = KotlinBodyCx {
            backing_field: p.field.is_some(),
            ..cx
        };
        if let Some(b) = &p.get_body {
            verify_kotlin(b, kind, &acx)?;
        }
        if let Some(b) = &p.set_body {
            verify_kotlin(b, kind, &acx)?;
        }
    }
    Ok(())
}

/// Refuses an `init { }` block that assigns the backing field of a property whose custom
/// accessors use `field`: Kotlin would print the assignment as a property write, which calls
/// the custom setter instead of storing the field. The error names the property's getter
/// (else its setter), so the decompiler drops that accessor a tier and the property is not
/// folded.
fn backing_fields_not_assigned_in_init(decl: &KotlinClassDecl) -> Check {
    for p in &decl.properties {
        let Some(f) = p.field else {
            continue;
        };
        let uses_field = [&p.get_body, &p.set_body]
            .into_iter()
            .flatten()
            .any(|b| stmts_have(&b.stmts, &|e| matches!(e.kind, ExprKind::BackingField)));
        if !uses_field {
            continue;
        }
        let assigned = decl.init_order.iter().any(|i| match i {
            KInit::Block(stmts) => stmts_have(stmts, &|e| {
                matches!(&e.kind, ExprKind::Assign { target, .. }
                    if matches!(target.kind, ExprKind::Field { field, .. } if field == f))
            }),
            KInit::Property(_) => false,
        });
        if assigned {
            return Err(BodyError {
                kind: BodyErrorKind::BackingFieldAssignedInInit,
                stmt: 0,
                prov: p.getter.or(p.setter).map(|method| crate::expr::Provenance {
                    method,
                    at: dexrs_model::CodeUnit(0),
                }),
            });
        }
    }
    Ok(())
}

/// Whether some expression of `stmts` (nested statements, blocks and lambdas included)
/// satisfies `f`; `true` when the walk gives up (too deep), so a caller refusing on a hit
/// stays exact.
pub(crate) fn stmts_have(stmts: &[Stmt], f: &dyn Fn(&Expr) -> bool) -> bool {
    fn expr(e: &Expr, f: &dyn Fn(&Expr) -> bool, depth: usize) -> bool {
        if depth > MAX_HAVE_DEPTH || f(e) {
            return true;
        }
        let mut hit = false;
        e.for_each_child(|c| hit = hit || expr(c, f, depth + 1));
        e.for_each_block(|b| {
            hit = hit
                || list(&b.stmts, f, depth + 1)
                || b.value.as_deref().is_some_and(|v| expr(v, f, depth + 1));
        });
        hit || e.kind.stmt_lists().any(|l| list(l, f, depth + 1))
    }
    fn list(ss: &[Stmt], f: &dyn Fn(&Expr) -> bool, depth: usize) -> bool {
        if depth > MAX_HAVE_DEPTH {
            return true;
        }
        ss.iter().any(|s| {
            let mut hit = false;
            s.for_each_expr(|e| hit = hit || expr(e, f, depth + 1));
            hit || s.child_lists().any(|l| list(l, f, depth + 1))
        })
    }
    list(stmts, f, 0)
}

/// The nesting [`stmts_have`] walks before it gives up.
const MAX_HAVE_DEPTH: usize = 512;

/// The class-level code of `decl`, checked as one piece of code of kind `kind`.
fn class_code(decl: &KotlinClassDecl, kind: MethodKind, cx: &KotlinBodyCx<'_>) -> Check {
    for tp in &decl.type_params {
        for b in &tp.bounds {
            check_ktype_decl(b)?;
        }
    }
    for st in &decl.supertypes {
        check_ktype_decl(st)?;
    }
    if let Some(p) = &decl.primary {
        for param in &p.params {
            check_ktype_decl(&param.ty)?;
        }
    }
    for p in &decl.properties {
        check_ktype_decl(&p.ty)?;
    }
    let mut c = Checker::new_kotlin(&decl.locals, kind, KtState::new(cx))?;
    if let Some(p) = &decl.primary {
        for param in &p.params {
            c.use_local(param.local)?;
        }
        for param in &p.params {
            if let Some(d) = &param.default {
                c.expr(d)?;
            }
        }
        if let Some(args) = &p.delegation {
            c.in_ctor_args = true;
            for a in args {
                c.expr(a)?;
            }
            c.in_ctor_args = false;
        }
    }
    let mut visited = vec![false; decl.properties.len()];
    for init in &decl.init_order {
        match init {
            KInit::Property(i) => {
                let Some(idx) = usize::try_from(*i).ok() else {
                    return Err(c.fail(BodyErrorKind::NoKotlinForm("kotlin: unknown property")));
                };
                let Some(p) = decl.properties.get(idx) else {
                    return Err(c.fail(BodyErrorKind::NoKotlinForm("kotlin: unknown property")));
                };
                if let Some(slot) = visited.get_mut(idx) {
                    *slot = true;
                }
                if let Some(e) = &p.init {
                    c.expr(e)?;
                }
                if let Some(e) = &p.delegate {
                    c.expr(e)?;
                }
            }
            KInit::Block(stmts) => c.block(stmts)?,
        }
    }
    for (i, p) in decl.properties.iter().enumerate() {
        if !visited.get(i).copied().unwrap_or(false) {
            if let Some(e) = &p.init {
                c.expr(e)?;
            }
            if let Some(e) = &p.delegate {
                c.expr(e)?;
            }
        }
    }
    Ok(())
}

impl<'a> KtState<'a> {
    fn new(cx: &KotlinBodyCx<'a>) -> Self {
        Self {
            symbols: cx.symbols,
            suspend: cx.suspend,
            composable: cx.composable,
            key: None,
            backing_field: cx.backing_field,
        }
    }
}

impl Checker<'_> {
    fn kt_suspend(&self) -> bool {
        self.kt.as_ref().is_some_and(|k| k.suspend)
    }

    fn kt_composable(&self) -> bool {
        self.kt.as_ref().is_some_and(|k| k.composable)
    }

    fn kt_key(&self) -> Option<KeyLimits> {
        self.kt.as_ref().and_then(|k| k.key)
    }

    /// Fails when a jump leaves the innermost `key` block: `ret` a `return`, else a
    /// `break` (`brk`) or `continue` with `label`.
    fn key_exit(&self, ret: bool, brk: bool, label: Option<LabelId>) -> Check {
        let Some(k) = self.kt_key() else {
            return Ok(());
        };
        if self.lambda_depth > k.lambda_depth {
            // A jump inside a lambda inside the block stays in the lambda.
            return Ok(());
        }
        let leaves = if ret {
            true
        } else {
            match label {
                Some(l) => self
                    .labels
                    .iter()
                    .position(|(x, _)| *x == l)
                    .is_none_or(|i| i < k.labels),
                None if brk => self.breakables <= k.breakables,
                None => self.loops <= k.loops,
            }
        };
        if leaves {
            Err(self.fail(BodyErrorKind::ComposeKeyExit))
        } else {
            Ok(())
        }
    }

    /// The Kotlin check of statement `s`: `Some` for a statement Kotlin checks itself,
    /// `None` for one checked by the Java rules.
    pub(super) fn kotlin_stmt(&mut self, s: &Stmt) -> Option<Check> {
        Some(match s {
            Stmt::Declare {
                local,
                init:
                    Some(Expr {
                        kind: ExprKind::LocalDelegate(d),
                        ..
                    }),
            } => (|| {
                self.expr(d)?;
                self.declare(*local)
            })(),
            Stmt::Monitor { .. } => Err(self.fail(BodyErrorKind::NoKotlinForm(
                s.raw_name().unwrap_or("monitor"),
            ))),
            Stmt::ForIn {
                var,
                range,
                body,
                label,
            } => (|| {
                self.expr(range)?;
                self.push_scope();
                self.declare(*var)?;
                self.loop_body(*label, body)?;
                self.pop_scope();
                Ok(())
            })(),
            Stmt::ComposeKey { keys, body } => (|| {
                if !self.kt_composable() {
                    return Err(self.fail(BodyErrorKind::ComposeKeyOutsideComposable));
                }
                for k in keys {
                    self.expr(k)?;
                }
                let limits = KeyLimits {
                    labels: self.labels.len(),
                    loops: self.loops,
                    breakables: self.breakables,
                    lambda_depth: self.lambda_depth,
                };
                let saved = self.kt.as_mut().and_then(|k| k.key.replace(limits));
                let r = self.block(body);
                if let Some(k) = self.kt.as_mut() {
                    k.key = saved;
                }
                r
            })(),
            Stmt::Return(e) => (|| {
                self.key_exit(true, false, None)?;
                // The Java rules for the value and the method kind.
                if self.lambda_depth == 0 {
                    if self.kind == MethodKind::StaticInit {
                        return Err(self.fail(BodyErrorKind::ReturnInStaticInitializer));
                    }
                    if self.kind == MethodKind::Constructor && e.is_some() {
                        return Err(self.fail(BodyErrorKind::ReturnValueInInitializer));
                    }
                }
                match e {
                    Some(e) => self.expr(e),
                    None => Ok(()),
                }
            })(),
            Stmt::Break(l) => match self.key_exit(false, true, *l) {
                Err(e) => Err(e),
                Ok(()) => return None,
            },
            Stmt::Continue(l) => match self.key_exit(false, false, *l) {
                Err(e) => Err(e),
                Ok(()) => return None,
            },
            _ => return None,
        })
    }

    /// The Kotlin check of expression `e`: `Some` for a node Kotlin checks itself, `None`
    /// for one checked by the Java rules.
    pub(super) fn kotlin_expr(&mut self, e: &Expr) -> Option<Check> {
        if let Some(raw) = e.kind.kotlin_raw_name() {
            return Some(Err(self.fail(BodyErrorKind::NoKotlinForm(raw))));
        }
        Some(match &e.kind {
            ExprKind::SafeCall { recv, call } => (|| {
                self.receiver(recv)?;
                let empty = match &call.kind {
                    ExprKind::Call { recv, .. }
                    | ExprKind::ExternCall { recv, .. }
                    | ExprKind::SynthCall { recv, .. }
                    | ExprKind::PropertyRead { recv, .. } => recv.is_none(),
                    ExprKind::KCall(k) => k.recv.is_none(),
                    ExprKind::Field { obj, .. } => obj.is_none(),
                    _ => false,
                };
                if !empty {
                    return Err(self.fail(BodyErrorKind::SafeCallShape));
                }
                self.expr(call)
            })(),
            ExprKind::Elvis { value, default } => (|| {
                self.expr(value)?;
                match &**default {
                    ElvisDefault::Expr(d) | ElvisDefault::Throw(d) => self.expr(d),
                    ElvisDefault::Return(d) => {
                        self.key_exit(true, false, None)?;
                        if self.lambda_depth == 0 {
                            if self.kind == MethodKind::StaticInit {
                                return Err(self.fail(BodyErrorKind::ReturnInStaticInitializer));
                            }
                            if self.kind == MethodKind::Constructor && d.is_some() {
                                return Err(self.fail(BodyErrorKind::ReturnValueInInitializer));
                            }
                        }
                        match d {
                            Some(d) => self.expr(d),
                            None => Ok(()),
                        }
                    }
                    ElvisDefault::Break(l) => {
                        let ok = match l {
                            Some(l) => self.labels.iter().any(|(x, _)| x == l),
                            None => self.loops > 0,
                        };
                        if !ok {
                            return Err(self.fail(BodyErrorKind::ElvisJumpOutside));
                        }
                        // Unlabeled elvis `break` only targets a loop (Kotlin `when` is not
                        // breakable), so check enclosing loops rather than breakables.
                        self.key_exit(false, false, *l)
                    }
                    ElvisDefault::Continue(l) => {
                        let ok = match l {
                            Some(l) => self
                                .labels
                                .iter()
                                .rev()
                                .find(|(x, _)| x == l)
                                .is_some_and(|(_, is_loop)| *is_loop),
                            None => self.loops > 0,
                        };
                        if !ok {
                            return Err(self.fail(BodyErrorKind::ElvisJumpOutside));
                        }
                        self.key_exit(false, false, *l)
                    }
                }
            })(),
            ExprKind::NotNull(x) => self.expr(x),
            ExprKind::StringTemplate(parts) => parts.iter().try_for_each(|p| match p {
                TemplatePart::Text(_) => Ok(()),
                TemplatePart::Expr(x) => self.expr(x),
            }),
            ExprKind::When(w) => (|| {
                self.push_scope();
                if let Some(s) = &w.subject {
                    self.expr(&s.e)?;
                    if let Some(b) = s.binding {
                        self.declare(b)?;
                    }
                }
                for arm in &w.arms {
                    for c in &arm.conds {
                        match c {
                            WhenCond::Value(x) | WhenCond::In { range: x, .. } => self.expr(x)?,
                            WhenCond::Null => {}
                            WhenCond::Is { ty, .. } => self.check_kty(ty)?,
                        }
                    }
                    self.kblock(&arm.body)?;
                }
                if let Some(b) = &w.else_ {
                    self.kblock(b)?;
                }
                self.pop_scope();
                Ok(())
            })(),
            ExprKind::IfExpr { cond, then, else_ } => (|| {
                self.expr(cond)?;
                self.kblock(then)?;
                self.kblock(else_)
            })(),
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => (|| {
                if catches.is_empty() && finally.is_none() {
                    return Err(self.fail(BodyErrorKind::EmptyTry));
                }
                self.kblock(body)?;
                for c in catches {
                    self.check_ty(&c.ty)?;
                    self.push_scope();
                    self.declare(c.param)?;
                    self.kblock(&c.body)?;
                    self.pop_scope();
                }
                match finally {
                    Some(f) => self.block(f),
                    None => Ok(()),
                }
            })(),
            ExprKind::Run(b) => self.kblock(b),
            ExprKind::Range { from, to, step, .. } => (|| {
                self.expr(from)?;
                self.expr(to)?;
                match step {
                    Some(s) => self.expr(s),
                    None => Ok(()),
                }
            })(),
            ExprKind::In { e: x, range, .. } => (|| {
                self.expr(x)?;
                self.expr(range)
            })(),
            ExprKind::SafeCast { e: x, ty } => (|| {
                self.check_kty(ty)?;
                self.expr(x)
            })(),
            ExprKind::Call {
                target: dexrs_ir::InvokeTarget::Extern(_),
                ..
            } => Err(self.fail(BodyErrorKind::ExternTarget)),
            ExprKind::Call {
                recv,
                args,
                kind,
                type_args,
                ..
            } => (|| {
                let through_super = recv.as_deref().is_some_and(super::is_super);
                let matches = match kind {
                    dexrs_ir::InvokeKind::Super => through_super,
                    dexrs_ir::InvokeKind::Direct => true,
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
                args.iter().try_for_each(|a| self.call_arg(a))
            })(),
            ExprKind::New {
                outer,
                ty,
                args,
                body,
                ..
            } => (|| {
                if body.is_some() && self.early_ctor.is_some() {
                    return Err(self.fail(BodyErrorKind::EarlyConstruction));
                }
                self.check_ty(ty)?;
                if let Some(o) = outer {
                    self.expr(o)?;
                }
                args.iter().try_for_each(|a| self.call_arg(a))
            })(),
            ExprKind::KCall(k) => (|| {
                if k.suspend && !self.kt_suspend() {
                    return Err(self.fail(BodyErrorKind::SuspendOutsideSuspend));
                }
                if k.composable && !self.kt_composable() {
                    return Err(self.fail(BodyErrorKind::ComposableOutsideComposable));
                }
                let mut prev: Option<u32> = None;
                for a in &k.args {
                    if prev.is_some_and(|p| a.param <= p) {
                        return Err(self.fail(BodyErrorKind::KCallArgs));
                    }
                    prev = Some(a.param);
                }
                let symbols = self.kt.as_ref().and_then(|s| s.symbols);
                if let (Some(sym), Some(last)) = (symbols, prev) {
                    let count = sym
                        .get_method(k.target)
                        .and_then(|m| sym.get_proto(m.proto))
                        .map(|p| p.params.len());
                    if count.is_none_or(|n| usize::try_from(last).map_or(true, |l| l >= n)) {
                        return Err(self.fail(BodyErrorKind::KCallArgs));
                    }
                }
                if let Some(r) = &k.recv {
                    self.receiver(r)?;
                }
                k.args.iter().try_for_each(|a| self.call_arg(&a.value))
            })(),
            ExprKind::KLambda(l) => (|| {
                if let Some(r) = &l.receiver {
                    self.check_kty(r)?;
                }
                self.push_scope();
                for p in &l.params {
                    self.declare(p.local)?;
                }
                let body = &l.body;
                let r = self.lambda(l.suspend, l.composable, |c| c.kblock(body));
                r?;
                self.pop_scope();
                Ok(())
            })(),
            ExprKind::Lambda { params, body, .. } => (|| {
                // A Java lambda prints as a Kotlin lambda: neither suspend nor composable.
                self.push_scope();
                for p in params {
                    self.declare(*p)?;
                }
                let r = self.lambda(false, false, |c| match body {
                    LambdaBody::Expr(b) => c.expr(b),
                    LambdaBody::Block(stmts) => c.block(stmts),
                });
                r?;
                self.pop_scope();
                Ok(())
            })(),
            ExprKind::CallableRef { recv, .. } | ExprKind::PropertyRead { recv, .. } => {
                match recv {
                    Some(r) => self.receiver(r),
                    None => Ok(()),
                }
            }
            ExprKind::ObjectRef(_) => Ok(()),
            ExprKind::StructEq { l, r, .. } => (|| {
                self.expr(l)?;
                self.expr(r)
            })(),
            ExprKind::NotNullCast { ty, e: x } => (|| {
                self.check_ty(ty)?;
                self.expr(x)
            })(),
            ExprKind::KNew(n) => (|| {
                self.check_ty(&n.ty)?;
                let mut prev: Option<u32> = None;
                for a in &n.args {
                    if prev.is_some_and(|p| a.param <= p) {
                        return Err(self.fail(BodyErrorKind::KCallArgs));
                    }
                    prev = Some(a.param);
                }
                let symbols = self.kt.as_ref().and_then(|s| s.symbols);
                if let (Some(sym), Some(last)) = (symbols, prev) {
                    let count = sym
                        .get_method(n.ctor)
                        .and_then(|m| sym.get_proto(m.proto))
                        .map(|p| p.params.len());
                    if count.is_none_or(|c| usize::try_from(last).map_or(true, |l| l >= c)) {
                        return Err(self.fail(BodyErrorKind::KCallArgs));
                    }
                }
                if let Some(o) = &n.outer {
                    self.expr(o)?;
                }
                n.args.iter().try_for_each(|a| self.call_arg(&a.value))
            })(),
            ExprKind::BackingField => {
                if self.kt.as_ref().is_some_and(|k| k.backing_field) && self.lambda_depth == 0 {
                    Ok(())
                } else {
                    Err(self.fail(BodyErrorKind::BackingFieldOutsideAccessor))
                }
            }
            ExprKind::IsInitialized { recv, .. } => match recv {
                Some(r) => self.receiver(r),
                None => Ok(()),
            },
            ExprKind::LocalDelegate(_) => {
                Err(self.fail(BodyErrorKind::LocalDelegateOutsideDeclaration))
            }
            ExprKind::Spread(_) => {
                Err(self.fail(BodyErrorKind::NoKotlinForm("kotlin: spread outside call")))
            }
            ExprKind::ComposeConsume { local, .. } => (|| {
                if !self.kt_composable() {
                    return Err(self.fail(BodyErrorKind::ComposableOutsideComposable));
                }
                self.expr(local)
            })(),
            ExprKind::CoroutineContext => {
                if self.kt_suspend() {
                    Ok(())
                } else {
                    Err(self.fail(BodyErrorKind::SuspendOutsideSuspend))
                }
            }
            ExprKind::Remember { keys, calc } => (|| {
                if !self.kt_composable() {
                    return Err(self.fail(BodyErrorKind::ComposableOutsideComposable));
                }
                for k in keys {
                    self.expr(k)?;
                }
                // The calculation is a lambda the runtime calls: not composable, and no jump
                // leaves it.
                self.lambda(false, false, |c| c.kblock(calc))
            })(),
            ExprKind::Unary { op, e: operand } if op.is_increment() => (|| {
                if !operand.is_kotlin_variable() {
                    return Err(self.fail(BodyErrorKind::NotAssignable));
                }
                self.expr(operand)
            })(),
            _ => return None,
        })
    }

    /// Checks a call or constructor argument expression, allowing a top-level
    /// [`ExprKind::Spread`] (whose inner expression is checked normally, rejecting nested spread).
    fn call_arg(&mut self, e: &Expr) -> Check {
        if let ExprKind::Spread(inner) = &e.kind {
            let outer = self.prov;
            if e.prov.is_some() {
                self.prov = e.prov;
            }
            self.enter()?;
            self.check_ty(&e.ty)?;
            let r = self.expr(inner);
            self.leave();
            self.prov = outer;
            r
        } else {
            self.expr(e)
        }
    }

    /// Checks a block with a value, in its own scope.
    fn kblock(&mut self, b: &KBlock) -> Check {
        self.push_scope();
        for s in &b.stmts {
            self.stmt(s, false)?;
        }
        if let Some(v) = &b.value {
            self.expr(v)?;
        }
        self.pop_scope();
        Ok(())
    }

    /// Runs `f` as the body of a lambda: no label, loop or `key` block of the enclosing
    /// code is reachable from it, and it is a suspend or composable context only as its
    /// flags say.
    fn lambda(
        &mut self,
        suspend: bool,
        composable: bool,
        f: impl FnOnce(&mut Self) -> Check,
    ) -> Check {
        let saved = (
            std::mem::take(&mut self.labels),
            self.loops,
            self.breakables,
            self.in_ctor_args,
        );
        let kt_saved = self.kt.as_mut().map(|k| {
            let s = (k.suspend, k.composable, k.key);
            k.suspend = suspend;
            k.composable = composable;
            s
        });
        self.loops = 0;
        self.breakables = 0;
        self.lambda_depth += 1;
        let r = f(self);
        self.lambda_depth -= 1;
        (self.labels, self.loops, self.breakables, self.in_ctor_args) = saved;
        if let (Some(k), Some((s, c, key))) = (self.kt.as_mut(), kt_saved) {
            k.suspend = s;
            k.composable = c;
            k.key = key;
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use dexrs_ir::{CallSiteId, InvokeKind, InvokeTarget};
    use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, Symbols, TypeId};

    use super::*;
    use crate::expr::{JUnOp, LocalId};
    use crate::kotlin::{
        KArg, KCall, KCatch, KClassKind, KLambda, KModifiers, KNew, KParam, KType, KotlinFunDecl,
        LambdaOrigin, LambdaParam, PrimaryCtor, PropRef, PropertyAst, PropertyId, RangeKind,
        WhenArm, WhenExpr, WhenOrigin, WhenSubject,
    };
    use crate::literal::Literal;
    use crate::stmt::LocalDecl;
    use crate::ty::JType;
    use crate::verify;

    fn int_e(n: i32) -> Expr {
        Expr::lit(Literal::Int(n), JType::INT)
    }

    fn bool_e(b: bool) -> Expr {
        Expr::lit(Literal::Bool(b), JType::BOOLEAN)
    }

    fn kcall(target: MethodId, suspend: bool, composable: bool, args: Vec<KArg>) -> Expr {
        Expr::synth(
            ExprKind::KCall(Box::new(KCall {
                recv: None,
                target,
                kind: InvokeKind::Static,
                args,
                suspend,
                composable,
                default: None,
            })),
            JType::VOID,
        )
    }

    fn klambda(params: Vec<LambdaParam>, body: KBlock, suspend: bool, composable: bool) -> Expr {
        Expr::synth(
            ExprKind::KLambda(Box::new(KLambda {
                params,
                body,
                suspend,
                composable,
                receiver: None,
                sam_ctor: None,
                origin: LambdaOrigin::Impl(MethodId(0)),
            })),
            JType::class(TypeId(1)),
        )
    }

    #[test]
    fn java_verify_rejects_every_kotlin_node() {
        let mut b = Body::new();
        let l = b.add_local(LocalDecl::var(JType::INT)).unwrap();
        let for_in = Stmt::ForIn {
            var: l,
            range: int_e(1),
            body: vec![],
            label: None,
        };
        assert_eq!(
            verify(
                &Body {
                    locals: b.locals.clone(),
                    stmts: vec![for_in]
                },
                MethodKind::Static
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::RawNode("kotlin: for-in")
        );
        let key_stmt = Stmt::ComposeKey {
            keys: vec![int_e(1)],
            body: vec![],
        };
        assert_eq!(
            verify(
                &Body {
                    locals: vec![],
                    stmts: vec![key_stmt]
                },
                MethodKind::Static
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::RawNode("kotlin: compose key")
        );
        for (expr, expected) in [
            (
                Expr::synth(ExprKind::NotNull(Box::new(int_e(1))), JType::INT),
                "kotlin: not-null assertion",
            ),
            (
                Expr::synth(ExprKind::CoroutineContext, JType::class(TypeId(0))),
                "kotlin: coroutine context",
            ),
            (
                Expr::synth(ExprKind::ObjectRef(TypeId(0)), JType::class(TypeId(0))),
                "kotlin: object",
            ),
            (
                Expr::synth(
                    ExprKind::Remember {
                        keys: vec![],
                        calc: Box::new(KBlock::value(int_e(1))),
                    },
                    JType::INT,
                ),
                "kotlin: remember",
            ),
            (
                Expr::synth(
                    ExprKind::SafeCast {
                        e: Box::new(int_e(1)),
                        ty: Box::new(KType::not_null(JType::INT)),
                    },
                    JType::INT,
                ),
                "kotlin: safe cast",
            ),
            (
                Expr::synth(
                    ExprKind::Range {
                        from: Box::new(int_e(0)),
                        to: Box::new(int_e(10)),
                        kind: RangeKind::Closed,
                        step: None,
                    },
                    JType::class(TypeId(0)),
                ),
                "kotlin: range",
            ),
            (
                Expr::synth(ExprKind::Spread(Box::new(int_e(1))), JType::INT.array_of()),
                "kotlin: spread",
            ),
            (
                Expr::synth(
                    ExprKind::ComposeConsume {
                        local: Box::new(int_e(1)),
                        consume: MethodId(0),
                        kind: InvokeKind::Interface,
                    },
                    JType::class(TypeId(0)),
                ),
                "kotlin: compose consume",
            ),
        ] {
            let err = verify(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(expr)],
                },
                MethodKind::Static,
            )
            .unwrap_err();
            assert_eq!(err.kind, BodyErrorKind::RawNode(expected));
            assert_eq!(err.fallback_reason(), format!("no Java form: {expected}"));
        }
    }

    #[test]
    fn elvis_jump_must_target_enclosing_loop_or_label_in_same_body() {
        let elvis_brk = |l| {
            Expr::synth(
                ExprKind::Elvis {
                    value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    default: Box::new(ElvisDefault::Break(l)),
                },
                JType::INT,
            )
        };
        let elvis_cont = |l| {
            Expr::synth(
                ExprKind::Elvis {
                    value: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    default: Box::new(ElvisDefault::Continue(l)),
                },
                JType::INT,
            )
        };
        let cx = KotlinBodyCx::default();
        // Outside loop -> rejected.
        let b = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(elvis_brk(None))],
        };
        assert_eq!(
            verify_kotlin(&b, MethodKind::Static, &cx).unwrap_err().kind,
            BodyErrorKind::ElvisJumpOutside
        );
        // Inside loop -> accepted.
        let b = Body {
            locals: vec![],
            stmts: vec![Stmt::While {
                cond: bool_e(true),
                body: vec![Stmt::Expr(elvis_brk(None)), Stmt::Expr(elvis_cont(None))],
                label: None,
            }],
        };
        assert!(verify_kotlin(&b, MethodKind::Static, &cx).is_ok());
        // Across lambda inside loop -> rejected.
        let lam = klambda(
            vec![],
            KBlock::stmts(vec![Stmt::Expr(elvis_brk(None))]),
            false,
            false,
        );
        let b = Body {
            locals: vec![],
            stmts: vec![Stmt::While {
                cond: bool_e(true),
                body: vec![Stmt::Expr(lam)],
                label: None,
            }],
        };
        assert_eq!(
            verify_kotlin(&b, MethodKind::Static, &cx).unwrap_err().kind,
            BodyErrorKind::ElvisJumpOutside
        );
        // Labeled continue to non-loop -> rejected.
        let b = Body {
            locals: vec![],
            stmts: vec![Stmt::Labeled {
                label: LabelId(0),
                stmt: Box::new(Stmt::Nested(vec![Stmt::Expr(elvis_cont(Some(LabelId(0))))])),
            }],
        };
        assert_eq!(
            verify_kotlin(&b, MethodKind::Static, &cx).unwrap_err().kind,
            BodyErrorKind::ElvisJumpOutside
        );
    }

    #[test]
    fn suspend_and_composable_contexts_are_enforced() {
        let plain = KotlinBodyCx::default();
        let susp = KotlinBodyCx {
            suspend: true,
            ..Default::default()
        };
        let comp = KotlinBodyCx {
            composable: true,
            ..Default::default()
        };

        let sc = kcall(MethodId(0), true, false, vec![]);
        let cc = kcall(MethodId(0), false, true, vec![]);
        let ctx_e = Expr::synth(ExprKind::CoroutineContext, JType::class(TypeId(0)));
        let rem = Expr::synth(
            ExprKind::Remember {
                keys: vec![int_e(1)],
                calc: Box::new(KBlock::value(int_e(2))),
            },
            JType::INT,
        );
        let consume = Expr::synth(
            ExprKind::ComposeConsume {
                local: Box::new(int_e(1)),
                consume: MethodId(0),
                kind: InvokeKind::Interface,
            },
            JType::class(TypeId(0)),
        );
        let spread = Expr::synth(ExprKind::Spread(Box::new(int_e(1))), JType::INT.array_of());
        // Bare `Spread` outside a call/constructor argument is rejected.
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(spread.clone())],
                },
                MethodKind::Static,
                &plain
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::NoKotlinForm("kotlin: spread outside call")
        );
        // Nested `Spread(Spread(_))` even inside a call argument is rejected.
        let nested_spread = Expr::synth(
            ExprKind::Spread(Box::new(spread.clone())),
            JType::INT.array_of(),
        );
        let nested_call = kcall(
            MethodId(0),
            false,
            false,
            vec![KArg {
                param: 0,
                name: None,
                value: nested_spread,
            }],
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(nested_call)],
                },
                MethodKind::Static,
                &plain
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::NoKotlinForm("kotlin: spread outside call")
        );
        // `Spread` in `Call`, `New`, `KCall`, and `KNew` argument positions is accepted.
        let spread_in_call = Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(MethodId(0)),
                kind: InvokeKind::Static,
                type_args: vec![],
                args: vec![spread.clone()],
            },
            JType::VOID,
        );
        let spread_in_new = Expr::synth(
            ExprKind::New {
                outer: None,
                ty: JType::class(TypeId(0)),
                ctor: Some(MethodId(0)),
                args: vec![spread.clone()],
                body: None,
            },
            JType::class(TypeId(0)),
        );
        let spread_in_kcall = kcall(
            MethodId(0),
            false,
            false,
            vec![KArg {
                param: 0,
                name: None,
                value: spread.clone(),
            }],
        );
        let spread_in_knew = Expr::synth(
            ExprKind::KNew(Box::new(KNew {
                outer: None,
                ty: JType::class(TypeId(0)),
                ctor: MethodId(0),
                args: vec![KArg {
                    param: 0,
                    name: None,
                    value: spread,
                }],
                default: None,
            })),
            JType::class(TypeId(0)),
        );
        for valid in [
            spread_in_call,
            spread_in_new,
            spread_in_kcall,
            spread_in_knew,
        ] {
            assert!(
                verify_kotlin(
                    &Body {
                        locals: vec![],
                        stmts: vec![Stmt::Expr(valid)],
                    },
                    MethodKind::Static,
                    &plain
                )
                .is_ok()
            );
        }

        // Suspend call + coroutineContext outside suspend -> error, inside suspend -> ok.
        for e in [&sc, &ctx_e] {
            let b = Body {
                locals: vec![],
                stmts: vec![Stmt::Expr(e.clone())],
            };
            assert_eq!(
                verify_kotlin(&b, MethodKind::Static, &plain)
                    .unwrap_err()
                    .kind,
                BodyErrorKind::SuspendOutsideSuspend
            );
            assert!(verify_kotlin(&b, MethodKind::Static, &susp).is_ok());
        }

        // Non-suspend lambda inside suspend function is NOT a suspend context.
        let bad_lam = klambda(
            vec![],
            KBlock::stmts(vec![Stmt::Expr(sc.clone())]),
            false,
            false,
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(bad_lam)],
                },
                MethodKind::Static,
                &susp
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::SuspendOutsideSuspend
        );
        // Suspend lambda inside non-suspend function IS a suspend context.
        let good_lam = klambda(vec![], KBlock::stmts(vec![Stmt::Expr(sc)]), true, false);
        assert!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(good_lam)],
                },
                MethodKind::Static,
                &plain
            )
            .is_ok()
        );

        // Composable call + remember + compose consume outside composable -> error, inside -> ok.
        for e in [&cc, &rem, &consume] {
            let b = Body {
                locals: vec![],
                stmts: vec![Stmt::Expr(e.clone())],
            };
            assert_eq!(
                verify_kotlin(&b, MethodKind::Static, &plain)
                    .unwrap_err()
                    .kind,
                BodyErrorKind::ComposableOutsideComposable
            );
            assert!(verify_kotlin(&b, MethodKind::Static, &comp).is_ok());
        }
        // Composable call inside `remember { .. }` calculation is NOT composable.
        let nested = Expr::synth(
            ExprKind::Remember {
                keys: vec![],
                calc: Box::new(KBlock::stmts(vec![Stmt::Expr(cc)])),
            },
            JType::VOID,
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(nested)],
                },
                MethodKind::Static,
                &comp
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::ComposableOutsideComposable
        );
    }

    #[test]
    fn compose_key_requires_composable_and_forbids_exiting_jumps() {
        let plain = KotlinBodyCx::default();
        let comp = KotlinBodyCx {
            composable: true,
            ..Default::default()
        };

        // Outside composable -> rejected.
        let b = Body {
            locals: vec![],
            stmts: vec![Stmt::ComposeKey {
                keys: vec![int_e(1)],
                body: vec![],
            }],
        };
        assert_eq!(
            verify_kotlin(&b, MethodKind::Static, &plain)
                .unwrap_err()
                .kind,
            BodyErrorKind::ComposeKeyOutsideComposable
        );
        assert!(verify_kotlin(&b, MethodKind::Static, &comp).is_ok());

        // Return leaving key -> rejected.
        let b_ret = Body {
            locals: vec![],
            stmts: vec![Stmt::ComposeKey {
                keys: vec![int_e(1)],
                body: vec![Stmt::Return(None)],
            }],
        };
        assert_eq!(
            verify_kotlin(&b_ret, MethodKind::Static, &comp)
                .unwrap_err()
                .kind,
            BodyErrorKind::ComposeKeyExit
        );

        // Break to enclosing loop leaving key -> rejected.
        let b_brk = Body {
            locals: vec![],
            stmts: vec![Stmt::While {
                cond: bool_e(true),
                body: vec![Stmt::ComposeKey {
                    keys: vec![int_e(1)],
                    body: vec![Stmt::Break(None)],
                }],
                label: None,
            }],
        };
        assert_eq!(
            verify_kotlin(&b_brk, MethodKind::Static, &comp)
                .unwrap_err()
                .kind,
            BodyErrorKind::ComposeKeyExit
        );

        // Break to a loop INSIDE key -> accepted.
        let b_inner = Body {
            locals: vec![],
            stmts: vec![Stmt::ComposeKey {
                keys: vec![int_e(1)],
                body: vec![Stmt::While {
                    cond: bool_e(true),
                    body: vec![Stmt::Break(None)],
                    label: None,
                }],
            }],
        };
        assert!(verify_kotlin(&b_inner, MethodKind::Static, &comp).is_ok());

        // Return inside a lambda INSIDE key -> accepted.
        let lam_ret = klambda(
            vec![],
            KBlock::stmts(vec![Stmt::Return(None)]),
            false,
            false,
        );
        let b_lam = Body {
            locals: vec![],
            stmts: vec![Stmt::ComposeKey {
                keys: vec![int_e(1)],
                body: vec![Stmt::Expr(lam_ret)],
            }],
        };
        assert!(verify_kotlin(&b_lam, MethodKind::Static, &comp).is_ok());

        // Elvis break inside a Switch inside ComposeKey inside While escapes key -> ComposeKeyExit.
        let elvis_brk = Expr::synth(
            ExprKind::Elvis {
                value: Box::new(Expr::synth(ExprKind::Lit(Literal::Null), JType::Null)),
                default: Box::new(ElvisDefault::Break(None)),
            },
            JType::Null,
        );
        let b_sw_elvis = Body {
            locals: vec![],
            stmts: vec![Stmt::While {
                cond: bool_e(true),
                body: vec![Stmt::ComposeKey {
                    keys: vec![int_e(1)],
                    body: vec![Stmt::Switch {
                        subject: int_e(1),
                        cases: vec![crate::stmt::Case {
                            labels: vec![crate::stmt::CaseLabel::Lit(Literal::Int(1))],
                            is_default: false,
                            body: vec![Stmt::Expr(elvis_brk)],
                        }],
                    }],
                }],
                label: None,
            }],
        };
        assert_eq!(
            verify_kotlin(&b_sw_elvis, MethodKind::Static, &comp)
                .unwrap_err()
                .kind,
            BodyErrorKind::ComposeKeyExit
        );
    }

    #[test]
    fn labeled_for_in_unlisted_properties_and_ktype_depth_are_verified() {
        let cx = KotlinBodyCx::default();

        // Labeled ForIn with labeled continue -> accepted.
        let b_for_in = Body {
            locals: vec![LocalDecl::var(JType::INT)],
            stmts: vec![Stmt::Labeled {
                label: LabelId(0),
                stmt: Box::new(Stmt::ForIn {
                    var: LocalId(0),
                    range: Expr::synth(
                        ExprKind::Range {
                            from: Box::new(int_e(0)),
                            to: Box::new(int_e(5)),
                            kind: RangeKind::Closed,
                            step: None,
                        },
                        JType::class(TypeId(1)),
                    ),
                    body: vec![Stmt::Continue(Some(LabelId(0)))],
                    label: None,
                }),
            }],
        };
        assert!(verify_kotlin(&b_for_in, MethodKind::Static, &cx).is_ok());

        // Property omitted from init_order with an invalid init expression -> rejected.
        let mut c = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
        let mut kd = KotlinClassDecl::new(KClassKind::Class);
        kd.properties.push(PropertyAst {
            name: "p".into(),
            ty: KType::not_null(JType::INT),
            mutable: false,
            field: None,
            getter: None,
            setter: None,
            setter_access: None,
            lateinit: false,
            constant: false,
            jvm_field: false,
            init: Some(Expr::synth(ExprKind::Local(LocalId(99)), JType::INT)),
            delegate: None,
            get_body: None,
            set_body: None,
            annotations: vec![],
            modifiers: KModifiers::default(),
        });
        c.kotlin = Some(Box::new(kd));
        assert_eq!(
            verify_kotlin_class(&c, false, None).unwrap_err().kind,
            BodyErrorKind::UnknownLocal(LocalId(99))
        );

        // 70-dim array local exceeds Kotlin's MAX_TYPE_DEPTH (64) -> TypeTooDeep.
        let mut deep_arr = JType::INT;
        for _ in 0..70 {
            deep_arr = deep_arr.array_of();
        }
        assert!(!deep_arr.fits_kotlin_depth(crate::MAX_TYPE_DEPTH));
        let b_arr = Body {
            locals: vec![LocalDecl::var(deep_arr)],
            stmts: vec![],
        };
        assert_eq!(
            verify_kotlin(&b_arr, MethodKind::Static, &cx)
                .unwrap_err()
                .kind,
            BodyErrorKind::TypeTooDeep
        );

        // 70-deep KType::args on LocalDecl::kotlin, SafeCast, and WhenCond::Is -> TypeTooDeep.
        let mut deep_kty = KType::not_null(JType::class(TypeId(1)));
        for _ in 0..70 {
            deep_kty = KType {
                ty: JType::class(TypeId(2)),
                nullable: false,
                flexible: false,
                mutable: false,
                args: vec![crate::kotlin::KTypeArg::Type(deep_kty)],
                fun_type: None,
            };
        }
        assert!(!deep_kty.fits_depth(crate::MAX_TYPE_DEPTH));
        let mut ld = LocalDecl::var(JType::class(TypeId(2)));
        ld.kotlin = Some(crate::kotlin::KLocal {
            ty: deep_kty.clone(),
            null: crate::kotlin::KNull::NotNull,
            explicit_type: true,
        });
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![ld],
                    stmts: vec![],
                },
                MethodKind::Static,
                &cx
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::TypeTooDeep
        );
        let b_sc = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::SafeCast {
                    e: Box::new(int_e(1)),
                    ty: Box::new(deep_kty.clone()),
                },
                JType::class(TypeId(2)),
            ))],
        };
        assert_eq!(
            verify_kotlin(&b_sc, MethodKind::Static, &cx)
                .unwrap_err()
                .kind,
            BodyErrorKind::TypeTooDeep
        );
        let b_when = Body {
            locals: vec![],
            stmts: vec![Stmt::Expr(Expr::synth(
                ExprKind::When(Box::new(WhenExpr {
                    subject: Some(WhenSubject {
                        e: int_e(1),
                        binding: None,
                    }),
                    arms: vec![WhenArm {
                        conds: vec![WhenCond::Is {
                            ty: deep_kty,
                            negated: false,
                        }],
                        body: KBlock::stmts(vec![]),
                    }],
                    else_: None,
                    origin: WhenOrigin::Chain,
                    exhaustive: None,
                })),
                JType::VOID,
            ))],
        };
        assert_eq!(
            verify_kotlin(&b_when, MethodKind::Static, &cx)
                .unwrap_err()
                .kind,
            BodyErrorKind::TypeTooDeep
        );
    }

    #[test]
    fn kcall_args_and_safe_call_shape_and_raw_nodes() {
        let mut sym = Symbols::new();
        let cls = sym.intern_type("Lp/C;").unwrap();
        let i_ty = sym.intern_type("I").unwrap();
        let v_ty = sym.intern_type("V").unwrap();
        let proto = sym.intern_proto(v_ty, &[i_ty, i_ty]).unwrap();
        let name = sym.intern_string("f").unwrap();
        let m = sym.intern_method(cls, name, proto).unwrap();
        let cx = KotlinBodyCx {
            symbols: Some(&sym),
            ..Default::default()
        };

        // Strictly increasing & within count -> ok.
        let ok_call = kcall(
            m,
            false,
            false,
            vec![
                KArg {
                    param: 0,
                    name: None,
                    value: int_e(1),
                },
                KArg {
                    param: 1,
                    name: Some("b".into()),
                    value: int_e(2),
                },
            ],
        );
        assert!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(ok_call)]
                },
                MethodKind::Static,
                &cx
            )
            .is_ok()
        );

        // Duplicate / out-of-order param -> KCallArgs.
        let dup_call = kcall(
            m,
            false,
            false,
            vec![
                KArg {
                    param: 1,
                    name: None,
                    value: int_e(1),
                },
                KArg {
                    param: 1,
                    name: None,
                    value: int_e(2),
                },
            ],
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(dup_call)]
                },
                MethodKind::Static,
                &cx
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::KCallArgs
        );

        // Param index >= param count -> KCallArgs.
        let oob_call = kcall(
            m,
            false,
            false,
            vec![KArg {
                param: 2,
                name: None,
                value: int_e(1),
            }],
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(oob_call)]
                },
                MethodKind::Static,
                &cx
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::KCallArgs
        );

        // SafeCall with non-empty receiver on inner call -> SafeCallShape.
        let bad_safe = Expr::synth(
            ExprKind::SafeCall {
                recv: Box::new(int_e(1)),
                call: Box::new(Expr::synth(
                    ExprKind::Call {
                        recv: Some(Box::new(int_e(2))),
                        target: InvokeTarget::Method(m),
                        kind: InvokeKind::Virtual,
                        type_args: vec![],
                        args: vec![],
                    },
                    JType::VOID,
                )),
            },
            JType::VOID,
        );
        assert_eq!(
            verify_kotlin(
                &Body {
                    locals: vec![],
                    stmts: vec![Stmt::Expr(bad_safe)]
                },
                MethodKind::Static,
                &cx
            )
            .unwrap_err()
            .kind,
            BodyErrorKind::SafeCallShape
        );

        // Raw node with no Kotlin form -> NoKotlinForm.
        let raw_cs = Expr::synth(
            ExprKind::CallSite {
                site: CallSiteId {
                    dex: dexrs_model::DexId(0),
                    index: dexrs_model::CallSiteIdx(0),
                },
                args: vec![],
            },
            JType::VOID,
        );
        let err = verify_kotlin(
            &Body {
                locals: vec![],
                stmts: vec![Stmt::Expr(raw_cs)],
            },
            MethodKind::Static,
            &cx,
        )
        .unwrap_err();
        assert_eq!(err.kind, BodyErrorKind::NoKotlinForm("invoke-custom"));
        assert_eq!(err.fallback_reason(), "no Kotlin form: invoke-custom");
    }

    #[test]
    fn when_try_for_in_property_assign_and_class_verify() {
        let cx = KotlinBodyCx::default();
        let mut b = Body::new();
        let subj = b.add_local(LocalDecl::var(JType::INT)).unwrap();
        let catch_p = b
            .add_local(LocalDecl::var(JType::class(TypeId(1))))
            .unwrap();
        let loop_v = b.add_local(LocalDecl::var(JType::INT)).unwrap();

        // When with subject binding + TryExpr + ForIn + PropertyRead increment.
        let prop = Expr::synth(
            ExprKind::PropertyRead {
                recv: None,
                prop: PropRef::Kotlin(PropertyId {
                    class: ClassId(0),
                    index: 0,
                }),
            },
            JType::INT,
        );
        let w = Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: Some(WhenSubject {
                    e: int_e(1),
                    binding: Some(subj),
                }),
                arms: vec![WhenArm {
                    conds: vec![WhenCond::Value(int_e(1))],
                    body: KBlock::value(Expr::synth(ExprKind::Local(subj), JType::INT)),
                }],
                else_: Some(KBlock::value(int_e(0))),
                origin: WhenOrigin::IntSwitch,
                exhaustive: None,
            })),
            JType::INT,
        );
        let t = Expr::synth(
            ExprKind::TryExpr {
                body: Box::new(KBlock::value(int_e(1))),
                catches: vec![KCatch {
                    ty: JType::class(TypeId(1)),
                    param: catch_p,
                    body: KBlock::value(int_e(2)),
                }],
                finally: Some(vec![Stmt::Expr(Expr::synth(
                    ExprKind::Unary {
                        op: JUnOp::PostInc,
                        e: Box::new(prop),
                    },
                    JType::INT,
                ))]),
            },
            JType::INT,
        );
        b.stmts.push(Stmt::Expr(w));
        b.stmts.push(Stmt::Expr(t));
        b.stmts.push(Stmt::ForIn {
            var: loop_v,
            range: Expr::synth(
                ExprKind::Range {
                    from: Box::new(int_e(0)),
                    to: Box::new(int_e(5)),
                    kind: RangeKind::Until,
                    step: None,
                },
                JType::class(TypeId(2)),
            ),
            body: vec![Stmt::Expr(Expr::synth(ExprKind::Local(loop_v), JType::INT))],
            label: Some(LabelId(0)),
        });
        assert!(verify_kotlin(&b, MethodKind::Instance, &cx).is_ok());

        // Class-level verification: primary ctor, property init, init block.
        let mut cls = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
        let mut kd = KotlinClassDecl::new(KClassKind::Class);
        let p0 = LocalId(0);
        kd.locals.push(LocalDecl::param(JType::INT));
        kd.primary = Some(PrimaryCtor {
            ctor: MethodId(0),
            visibility: crate::KVisibility::Public,
            params: vec![KParam {
                local: p0,
                name: "x".into(),
                ty: KType::not_null(JType::INT),
                default: Some(int_e(0)),
                vararg: false,
            }],
            property: vec![Some(0)],
            delegation: None,
            jvm: Vec::new(),
        });
        kd.properties.push(PropertyAst {
            name: "x".into(),
            ty: KType::not_null(JType::INT),
            mutable: false,
            field: Some(FieldId(0)),
            getter: None,
            setter: None,
            setter_access: None,
            lateinit: false,
            constant: false,
            jvm_field: false,
            init: Some(Expr::synth(ExprKind::Local(p0), JType::INT)),
            delegate: None,
            get_body: None,
            set_body: None,
            annotations: vec![],
            modifiers: KModifiers::default(),
        });
        kd.init_order.push(KInit::Property(0));
        kd.init_order.push(KInit::Block(vec![Stmt::Expr(Expr::synth(
            ExprKind::Local(p0),
            JType::INT,
        ))]));
        cls.kotlin = Some(Box::new(kd));
        assert!(verify_kotlin_class(&cls, false, None).is_ok());

        // Method-level verification reads suspend flag from `MethodAst::kotlin`.
        let mut m = MethodAst::new(
            MethodId(1),
            MethodKind::Static,
            AccessFlags::PUBLIC,
            JType::VOID,
        );
        m.kotlin = Some(Box::new(KotlinFunDecl {
            name: "s".into(),
            modifiers: KModifiers {
                flags: KFlags::SUSPEND,
                ..KModifiers::default()
            },
            type_params: vec![],
            receiver: None,
            receiver_local: None,
            params: vec![],
            ret: KType::not_null(JType::VOID),
        }));
        m.body
            .stmts
            .push(Stmt::Expr(kcall(MethodId(2), true, false, vec![])));
        assert!(verify_kotlin_method(&cls, &m, None).is_ok());
    }
}
