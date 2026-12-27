//! The Kotlin body and expression checker (`docs/KOTLIN.md` §3.3, §4.13, §5.3, §5.6).

use std::collections::BTreeSet;

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, LambdaBody, LocalId, PropRef,
    Provenance, Stmt, TemplatePart, WhenCond,
};
use dexrs_ir::InvokeTarget;
use dexrs_model::{InvokeKind, MethodId, Prim};

use super::flow::{
    Child, Env, Fact, collect_assigned_in_expr, collect_assigned_in_stmts, expr_diverges, facts_of,
    stmt_contains_break_to, visit_expr_children_and_blocks,
};
use super::kty::{
    Fit, KTy, Null, fits, is_identity_comparable, is_integral, is_number, of_jtype, of_ktype,
    promoted, to_ktype,
};
use super::names::{has_accessible_field, java_property_name};
use super::overload::{CallArgs, CallResolution, check_call, check_ctor};
use super::typing::{Cx, klocal_declared_type, parse_desc_jtype, parse_param_descs};
use super::{KotlinTypeError, KotlinTypeErrorKind};

/// Maximum recursion depth for AST walks in the checker (sized for a 2 MiB debug stack).
const CHECK_DEPTH: usize = dexrs_ast::MAX_DEPTH;

/// Counts statements and expressions in `stmts` (for default fuel sizing).
pub(crate) fn node_count(stmts: &[Stmt]) -> usize {
    let mut n = 0;
    count_stmts(stmts, &mut n, 0);
    n
}

/// Counts expressions and nested statements in `expr` (for default fuel sizing).
pub(crate) fn expr_node_count(expr: &Expr) -> usize {
    let mut n = 0;
    count_expr(expr, &mut n, 0);
    n
}

fn count_stmts(stmts: &[Stmt], n: &mut usize, depth: usize) {
    if depth > CHECK_DEPTH {
        return;
    }
    for s in stmts {
        *n = n.saturating_add(1);
        s.for_each_expr(|e| count_expr(e, n, depth + 1));
        for list in s.child_lists() {
            count_stmts(list, n, depth + 1);
        }
    }
}

fn count_block(b: &KBlock, n: &mut usize, depth: usize) {
    if depth > CHECK_DEPTH {
        return;
    }
    count_stmts(&b.stmts, n, depth + 1);
    if let Some(v) = &b.value {
        count_expr(v, n, depth + 1);
    }
}

fn count_expr(e: &Expr, n: &mut usize, depth: usize) {
    if depth > CHECK_DEPTH {
        return;
    }
    *n = n.saturating_add(1);
    visit_expr_children_and_blocks(e, &mut |child| match child {
        Child::Expr(c) => count_expr(c, n, depth + 1),
        Child::Block(b) => count_block(b, n, depth + 1),
        Child::Stmts(s) => count_stmts(s, n, depth + 1),
    });
}

/// Checks every statement of a method body.
pub(crate) fn check_body(cx: &Cx<'_, '_>, stmts: &[Stmt]) -> Result<(), KotlinTypeError> {
    let mut chk = Checker {
        cx,
        stmt: 0,
        in_lambda: 0,
        mutated: Vec::new(),
    };
    let mut env = Env::empty();
    let _ = chk.stmts(stmts, &mut env, 0)?;
    Ok(())
}

/// Checks a standalone expression (property/field initialiser, enum argument) and optionally
/// its fit into `target`.
pub(crate) fn check_expr(
    cx: &Cx<'_, '_>,
    expr: &Expr,
    target: Option<&dexrs_ast::KType>,
) -> Result<(), KotlinTypeError> {
    let mut chk = Checker {
        cx,
        stmt: 0,
        in_lambda: 0,
        mutated: Vec::new(),
    };
    let mut env = Env::empty();
    chk.expr(expr, &mut env, None, 0)?;
    if let Some(t) = target {
        let slot = of_ktype(&cx.known, t);
        chk.check_fit(
            expr,
            &slot,
            &env,
            expr.prov,
            KotlinTypeErrorKind::Assignment,
        )?;
    }
    Ok(())
}

struct Checker<'c, 's, 'a> {
    cx: &'c Cx<'s, 'a>,
    stmt: u32,
    in_lambda: u32,
    /// Flat append-only log of locals mutated during traversal (avoids O(D * N) re-walks on
    /// `If`, `Switch`, and `Try`).
    mutated: Vec<LocalId>,
}

impl Checker<'_, '_, '_> {
    fn kill_logged(&self, from: usize, env: &mut Env) {
        if let Some(slice) = self.mutated.get(from..) {
            for &l in slice {
                env.kill(l, self.cx);
            }
        }
    }

    fn err(
        &self,
        kind: KotlinTypeErrorKind,
        prov: Option<Provenance>,
        expected: Option<&KTy>,
        found: Option<&KTy>,
    ) -> KotlinTypeError {
        KotlinTypeError {
            kind,
            stmt: self.stmt,
            prov,
            expected: expected.map(|k| Box::new(to_ktype(k))),
            found: found.map(|k| Box::new(to_ktype(k))),
        }
    }

    /// Checks `stmts`, returning whether the sequence can complete normally.
    fn stmts(
        &mut self,
        stmts: &[Stmt],
        env: &mut Env,
        depth: usize,
    ) -> Result<bool, KotlinTypeError> {
        if depth > CHECK_DEPTH || !self.cx.step() {
            return Ok(true);
        }
        let mut can_complete = true;
        for s in stmts {
            if self.cx.exhausted() {
                break;
            }
            let cur = self.stmt;
            self.stmt = self.stmt.saturating_add(1);
            match self.stmt_one(s, env, depth + 1) {
                Ok(norm) => {
                    if !norm {
                        can_complete = false;
                    }
                }
                Err(mut e) => {
                    if e.stmt > cur {
                        return Err(e);
                    }
                    e.stmt = cur;
                    return Err(e);
                }
            }
        }
        Ok(can_complete)
    }

    /// Checks one statement, returning whether it can complete normally.
    fn stmt_one(&mut self, s: &Stmt, env: &mut Env, depth: usize) -> Result<bool, KotlinTypeError> {
        if depth > CHECK_DEPTH || !self.cx.step() {
            return Ok(true);
        }
        match s {
            Stmt::Expr(e) => {
                if let ExprKind::Assign { target, op, value } = &e.kind {
                    self.assign_stmt(target, *op, value, e.prov, env, depth + 1)?;
                    Ok(true)
                } else {
                    self.expr(e, env, e.prov, depth + 1)?;
                    Ok(!expr_diverges(e, self.cx))
                }
            }
            Stmt::Declare { local, init } => {
                self.declare_stmt(*local, init.as_ref(), env, depth + 1)?;
                Ok(true)
            }
            Stmt::If { cond, then, else_ } => {
                self.check_cond(cond, env, cond.prov, depth + 1)?;
                let (yes, no) = facts_of(cond, self.cx);
                let mut then_env = env.with(&yes, self.cx);
                let before_then = self.mutated.len();
                let then_norm = self.stmts(then, &mut then_env, depth + 1)?;
                let before_else = self.mutated.len();
                let mut else_env = env.with(&no, self.cx);
                let else_norm = if else_.is_empty() {
                    true
                } else {
                    self.stmts(else_, &mut else_env, depth + 1)?
                };
                if !then_norm && else_norm {
                    let else_mut: BTreeSet<LocalId> = self
                        .mutated
                        .get(before_else..)
                        .unwrap_or(&[])
                        .iter()
                        .copied()
                        .collect();
                    env.kill_all(&else_mut, self.cx);
                    for (l, f) in no {
                        if !else_mut.contains(&l) {
                            env.add(l, f, self.cx);
                        }
                    }
                    env.keep_non_null(&else_mut, &[&else_env], self.cx);
                } else if !else_.is_empty() && !else_norm && then_norm {
                    let then_mut: BTreeSet<LocalId> = self
                        .mutated
                        .get(before_then..before_else)
                        .unwrap_or(&[])
                        .iter()
                        .copied()
                        .collect();
                    env.kill_all(&then_mut, self.cx);
                    for (l, f) in yes {
                        if !then_mut.contains(&l) {
                            env.add(l, f, self.cx);
                        }
                    }
                    env.keep_non_null(&then_mut, &[&then_env], self.cx);
                } else {
                    self.kill_logged(before_then, env);
                    let m = self.mutated.get(before_then..).unwrap_or(&[]).iter();
                    env.keep_non_null(&m.copied().collect(), &[&then_env, &else_env], self.cx);
                }
                Ok(then_norm || else_norm)
            }
            Stmt::While { cond, body, .. } => {
                let mut mutated = BTreeSet::new();
                collect_assigned_in_expr(cond, &mut mutated, self.cx);
                collect_assigned_in_stmts(body, &mut mutated, self.cx);
                env.kill_all(&mutated, self.cx);
                self.check_cond(cond, env, cond.prov, depth + 1)?;
                let (yes, _) = facts_of(cond, self.cx);
                let mut body_env = env.with(&yes, self.cx);
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                env.kill_all(&mutated, self.cx);
                Ok(true)
            }
            Stmt::DoWhile { body, cond, .. } => {
                let mut mutated = BTreeSet::new();
                collect_assigned_in_stmts(body, &mut mutated, self.cx);
                collect_assigned_in_expr(cond, &mut mutated, self.cx);
                env.kill_all(&mutated, self.cx);
                let mut body_env = env.clone();
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                self.check_cond(cond, &mut body_env, cond.prov, depth + 1)?;
                env.kill_all(&mutated, self.cx);
                Ok(true)
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                let _ = self.stmts(init, env, depth + 1)?;
                let mut mutated = BTreeSet::new();
                if let Some(c) = cond {
                    collect_assigned_in_expr(c, &mut mutated, self.cx);
                }
                for u in update {
                    collect_assigned_in_expr(u, &mut mutated, self.cx);
                }
                collect_assigned_in_stmts(body, &mut mutated, self.cx);
                env.kill_all(&mutated, self.cx);
                let mut body_env = env.clone();
                if let Some(c) = cond {
                    self.check_cond(c, env, c.prov, depth + 1)?;
                    let (yes, _) = facts_of(c, self.cx);
                    body_env = env.with(&yes, self.cx);
                }
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                for u in update {
                    if self.cx.exhausted() {
                        break;
                    }
                    if let ExprKind::Assign { target, op, value } = &u.kind {
                        self.assign_stmt(target, *op, value, u.prov, &mut body_env, depth + 1)?;
                    } else {
                        self.expr(u, &mut body_env, u.prov, depth + 1)?;
                    }
                }
                env.kill_all(&mutated, self.cx);
                Ok(true)
            }
            Stmt::ForEach {
                var, iter, body, ..
            } => {
                self.expr(iter, env, iter.prov, depth + 1)?;
                self.check_deref(iter, env, iter.prov)?;
                self.declare_loop_var(*var);
                let mut mutated = BTreeSet::new();
                collect_assigned_in_stmts(body, &mut mutated, self.cx);
                env.kill_all(&mutated, self.cx);
                let mut body_env = env.clone();
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                env.kill_all(&mutated, self.cx);
                Ok(true)
            }
            Stmt::ForIn {
                var, range, body, ..
            } => {
                self.expr(range, env, range.prov, depth + 1)?;
                self.check_deref(range, env, range.prov)?;
                self.declare_loop_var(*var);
                let mut mutated = BTreeSet::new();
                collect_assigned_in_stmts(body, &mut mutated, self.cx);
                env.kill_all(&mutated, self.cx);
                let mut body_env = env.clone();
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                env.kill_all(&mutated, self.cx);
                Ok(true)
            }
            Stmt::Switch { subject, cases } => {
                self.expr(subject, env, subject.prov, depth + 1)?;
                let before = self.mutated.len();
                for c in cases {
                    if self.cx.exhausted() {
                        break;
                    }
                    let mut case_env = env.clone();
                    let _ = self.stmts(&c.body, &mut case_env, depth + 1)?;
                }
                self.kill_logged(before, env);
                Ok(true)
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if self.cx.exhausted() {
                        break;
                    }
                    if let Some(init) = &r.init {
                        self.expr(init, env, init.prov, depth + 1)?;
                    }
                }
                let before_body = self.mutated.len();
                let mut body_env = env.clone();
                let _ = self.stmts(body, &mut body_env, depth + 1)?;
                self.kill_logged(before_body, env);
                let before_catches = self.mutated.len();
                for c in catches {
                    if self.cx.exhausted() {
                        break;
                    }
                    if let Some(first_ty) = c.types.first() {
                        self.cx
                            .declare(c.param, of_jtype(&self.cx.known, first_ty, Null::NotNull));
                    }
                    let mut catch_env = env.clone();
                    let _ = self.stmts(&c.body, &mut catch_env, depth + 1)?;
                }
                self.kill_logged(before_catches, env);
                if let Some(f) = finally {
                    let _ = self.stmts(f, env, depth + 1)?;
                }
                Ok(true)
            }
            Stmt::Synchronized { lock, body } => {
                self.expr(lock, env, lock.prov, depth + 1)?;
                self.check_deref(lock, env, lock.prov)?;
                let _ = self.stmts(body, env, depth + 1)?;
                Ok(true)
            }
            Stmt::CtorCall {
                outer, ctor, args, ..
            } => {
                if let Some(o) = outer {
                    self.expr(o, env, o.prov, depth + 1)?;
                    self.check_deref(o, env, o.prov)?;
                }
                for a in args {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.expr(a, env, a.prov, depth + 1)?;
                }
                if let Some(m) = *ctor {
                    self.check_call_args(m, InvokeKind::Direct, None, args, env, None)?;
                }
                Ok(true)
            }
            Stmt::Return(val) => {
                if let Some(e) = val {
                    self.expr(e, env, e.prov, depth + 1)?;
                    if self.in_lambda == 0 {
                        if let Some(ret) = self.cx.return_type() {
                            self.check_fit(e, &ret, env, e.prov, KotlinTypeErrorKind::Return)?;
                        }
                    }
                }
                Ok(false)
            }
            Stmt::Throw(e) => {
                self.expr(e, env, e.prov, depth + 1)?;
                self.check_throw(e, env, e.prov)?;
                Ok(false)
            }
            Stmt::Assert { cond, message } => {
                self.check_cond(cond, env, cond.prov, depth + 1)?;
                if let Some(m) = message {
                    self.expr(m, env, m.prov, depth + 1)?;
                }
                Ok(true)
            }
            Stmt::Monitor { obj, .. } => Err(self.err(
                KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: monitor"),
                obj.prov,
                None,
                None,
            )),
            Stmt::Labeled { label, stmt } => {
                let body_norm = self.stmt_one(stmt, env, depth + 1)?;
                Ok(body_norm || stmt_contains_break_to(stmt, *label, self.cx))
            }
            Stmt::Nested(inner) => self.stmts(inner, env, depth + 1),
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.expr(k, env, k.prov, depth + 1)?;
                }
                let _ = self.stmts(body, env, depth + 1)?;
                Ok(true)
            }
            Stmt::Break(_) | Stmt::Continue(_) => Ok(false),
            Stmt::LocalClass(_) | Stmt::Comment(_) => Ok(true),
        }
    }

    fn declare_loop_var(&self, var: LocalId) {
        if let Some(d) = self.cx.locals.get(var.index()) {
            let k = match &d.kotlin {
                Some(kl) => klocal_declared_type(&self.cx.known, kl),
                None => of_jtype(&self.cx.known, &d.ty, Null::Platform),
            };
            self.cx.declare(var, k);
        }
    }

    fn declare_stmt(
        &mut self,
        local: LocalId,
        init: Option<&Expr>,
        env: &mut Env,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let Some(d) = self.cx.locals.get(local.index()) else {
            if let Some(e) = init {
                self.expr(e, env, e.prov, depth)?;
            }
            return Ok(());
        };
        if let Some(e) = init {
            if let ExprKind::LocalDelegate(deleg) = &e.kind {
                self.expr(deleg, env, deleg.prov, depth)?;
                let decl_ty = if let Some(kl) = &d.kotlin {
                    klocal_declared_type(&self.cx.known, kl)
                } else {
                    of_jtype(&self.cx.known, &d.ty, Null::Platform)
                };
                self.cx.declare(local, decl_ty);
                return Ok(());
            }
            self.expr(e, env, e.prov, depth)?;
            if let Some(kl) = &d.kotlin {
                if kl.explicit_type {
                    let slot = klocal_declared_type(&self.cx.known, kl);
                    self.check_fit(e, &slot, env, e.prov, KotlinTypeErrorKind::Assignment)?;
                    self.cx.declare(local, slot);
                    if self.cx.declares_non_null(local, e, env) {
                        env.add(local, Fact::NotNull, self.cx);
                    }
                } else {
                    let init_ty = self.cx.ty(e, env);
                    self.cx.declare(local, init_ty);
                }
            } else {
                // Without `LocalDecl::kotlin`: check against the Java type with platform
                // nullability so primitive widening fails while `val x = J.s()` stays platform.
                let slot = of_jtype(&self.cx.known, &d.ty, Null::Platform);
                self.check_fit(e, &slot, env, e.prov, KotlinTypeErrorKind::Assignment)?;
                let init_ty = self.cx.ty(e, env);
                if matches!(init_ty.ty, JType::Null) {
                    self.cx
                        .declare(local, of_jtype(&self.cx.known, &d.ty, Null::Nullable));
                } else {
                    self.cx.declare(local, init_ty);
                }
            }
        } else {
            let decl_ty = self.cx.local_type(local);
            self.cx.declare(local, decl_ty);
        }
        Ok(())
    }

    fn assign_stmt(
        &mut self,
        target: &Expr,
        op: Option<JBinOp>,
        value: &Expr,
        prov: Option<Provenance>,
        env: &mut Env,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        // Check target subexpressions and dereferenceability (and Java property syntax).
        self.check_lvalue(target, env, prov, depth)?;
        self.expr(value, env, value.prov.or(prov), depth)?;

        // Declared slot type (for a local, its declared type, not its smart-cast type).
        let slot = match target.kind {
            ExprKind::Local(l) => self.cx.local_type(l),
            _ => self.cx.ty(target, env),
        };

        if let Some(bin_op) = op {
            self.check_compound_assign(target, &slot, bin_op, value, env, prov)?;
        } else {
            self.check_fit(
                value,
                &slot,
                env,
                value.prov.or(prov),
                KotlinTypeErrorKind::Assignment,
            )?;
        }

        if let ExprKind::Local(l) = target.kind {
            let non_null = self.cx.assigns_non_null(l, op, value, env);
            self.mutated.push(l);
            env.kill(l, self.cx);
            if non_null {
                env.add(l, Fact::NotNull, self.cx);
            }
        }
        Ok(())
    }

    fn check_lvalue(
        &mut self,
        target: &Expr,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        match &target.kind {
            ExprKind::Local(_) => Ok(()),
            ExprKind::Field { obj, .. } => {
                if let Some(o) = obj {
                    self.expr(o, env, o.prov.or(prov), depth)?;
                    self.check_deref(o, env, o.prov.or(prov))?;
                }
                Ok(())
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.expr(arr, env, arr.prov.or(prov), depth)?;
                self.expr(idx, env, idx.prov.or(prov), depth)?;
                self.check_array_index(arr, idx, env, target.prov.or(prov))
            }
            ExprKind::PropertyRead { recv, prop } => {
                if let Some(r) = recv {
                    self.expr(r, env, r.prov.or(prov), depth)?;
                    self.check_deref(r, env, r.prov.or(prov))?;
                }
                if let PropRef::JavaGetter { get, .. } = prop {
                    self.check_java_property(recv.as_deref(), *get, env, target.prov.or(prov))?;
                }
                Ok(())
            }
            _ => self.expr(target, env, target.prov.or(prov), depth),
        }
    }

    fn check_compound_assign(
        &self,
        target: &Expr,
        slot: &KTy,
        op: JBinOp,
        value: &Expr,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let p = value.prov.or(prov);
        // Kotlin only has +=, -=, *=, /=, %= (never &=, |=, ^=, <<=, >>=, >>>=).
        if !matches!(
            op,
            JBinOp::Add | JBinOp::Sub | JBinOp::Mul | JBinOp::Div | JBinOp::Rem
        ) {
            return Err(self.err(KotlinTypeErrorKind::Operand, p, Some(slot), None));
        }
        let val_ty = self.cx.ty(value, env);
        if op == JBinOp::Add && self.cx.known.is_string(&slot.ty) {
            return Ok(());
        }
        let target_ty = self.cx.ty(target, env);
        if !target_ty.null.dereferenceable() || !val_ty.null.dereferenceable() {
            return Err(self.err(
                KotlinTypeErrorKind::Nullability,
                p,
                Some(slot),
                Some(&val_ty),
            ));
        }
        if !slot.sure || !val_ty.sure {
            return Ok(());
        }
        let (Some(sp), Some(vp)) = (slot.prim_kind(), val_ty.prim_kind()) else {
            return Err(self.err(KotlinTypeErrorKind::Operand, p, Some(slot), Some(&val_ty)));
        };
        // Check the binary op result type fits back into `slot` without narrowing!
        let res_prim = match (op, sp, vp) {
            (JBinOp::Add | JBinOp::Sub, Prim::Char, Prim::Int) => Prim::Char,
            (_, Prim::Char, _) | (_, _, Prim::Char) => {
                return Err(self.err(KotlinTypeErrorKind::Operand, p, Some(slot), Some(&val_ty)));
            }
            (_, a, b) if is_number(a) && is_number(b) => promoted(a, b),
            _ => {
                return Err(self.err(KotlinTypeErrorKind::Operand, p, Some(slot), Some(&val_ty)));
            }
        };
        if res_prim != sp {
            return Err(self.err(
                KotlinTypeErrorKind::Assignment,
                p,
                Some(slot),
                Some(&KTy::prim(res_prim)),
            ));
        }
        Ok(())
    }

    fn check_cond(
        &mut self,
        cond: &Expr,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        self.expr(cond, env, prov, depth)?;
        let k = self.cx.ty(cond, env);
        let bool_ty = KTy::prim(Prim::Boolean);
        if fits(self.cx.program(), &self.cx.known, &k, &bool_ty).fails() {
            return Err(self.err(
                KotlinTypeErrorKind::Condition,
                cond.prov.or(prov),
                Some(&bool_ty),
                Some(&k),
            ));
        }
        Ok(())
    }

    fn check_throw(
        &self,
        e: &Expr,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let k = self.cx.ty(e, env);
        let thr = KTy::new(JType::class(self.cx.known.throwable), Null::NotNull);
        if fits(self.cx.program(), &self.cx.known, &k, &thr).fails() {
            return Err(self.err(
                KotlinTypeErrorKind::Throw,
                e.prov.or(prov),
                Some(&thr),
                Some(&k),
            ));
        }
        Ok(())
    }

    fn check_deref(
        &self,
        e: &Expr,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let k = self.cx.ty(e, env);
        if !k.null.dereferenceable() {
            return Err(self.err(
                KotlinTypeErrorKind::Nullability,
                e.prov.or(prov),
                Some(&k.clone().with_null(Null::NotNull)),
                Some(&k),
            ));
        }
        Ok(())
    }

    fn check_array_index(
        &self,
        arr: &Expr,
        idx: &Expr,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let at = self.cx.ty(arr, env);
        if !at.null.dereferenceable() {
            return Err(self.err(
                KotlinTypeErrorKind::Nullability,
                arr.prov.or(prov),
                Some(&at.clone().with_null(Null::NotNull)),
                Some(&at),
            ));
        }
        if at.sure && !matches!(at.ty, JType::Array(_)) {
            return Err(self.err(
                KotlinTypeErrorKind::Index,
                arr.prov.or(prov),
                None,
                Some(&at),
            ));
        }
        self.check_int_index(idx, env, prov)
    }

    fn check_int_index(
        &self,
        idx: &Expr,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let it = self.cx.ty(idx, env);
        let int_ty = KTy::prim(Prim::Int);
        match fits(self.cx.program(), &self.cx.known, &it, &int_ty) {
            Fit::Yes | Fit::Unknown => Ok(()),
            Fit::Null => Err(self.err(
                KotlinTypeErrorKind::Nullability,
                idx.prov.or(prov),
                Some(&int_ty),
                Some(&it),
            )),
            Fit::No => Err(self.err(
                KotlinTypeErrorKind::Index,
                idx.prov.or(prov),
                Some(&int_ty),
                Some(&it),
            )),
        }
    }

    fn check_fit(
        &self,
        expr: &Expr,
        slot: &KTy,
        env: &Env,
        prov: Option<Provenance>,
        base_kind: KotlinTypeErrorKind,
    ) -> Result<(), KotlinTypeError> {
        let found = self.cx.ty(expr, env);
        match fits(self.cx.program(), &self.cx.known, &found, slot) {
            Fit::Yes | Fit::Unknown => Ok(()),
            Fit::Null => {
                let kind = match expr.kind {
                    ExprKind::Local(l) if self.cx.is_platform_printed_nullable(l) => {
                        KotlinTypeErrorKind::PlatformNeedsType
                    }
                    _ => KotlinTypeErrorKind::Nullability,
                };
                Err(self.err(kind, expr.prov.or(prov), Some(slot), Some(&found)))
            }
            Fit::No => {
                // Branches of a conditional expression may each adapt integer literals
                // independently (e.g. `val x: Long = if (c) 1 else 2`).
                if self.branches_fit(expr, slot, env) {
                    return Ok(());
                }
                Err(self.err(base_kind, expr.prov.or(prov), Some(slot), Some(&found)))
            }
        }
    }

    fn branches_fit(&self, expr: &Expr, slot: &KTy, env: &Env) -> bool {
        match &expr.kind {
            ExprKind::Cond { c, t, e: f } => {
                let (yes, no) = facts_of(c, self.cx);
                let a = self.cx.ty(t, &env.with(&yes, self.cx));
                let b = self.cx.ty(f, &env.with(&no, self.cx));
                !fits(self.cx.program(), &self.cx.known, &a, slot).fails()
                    && !fits(self.cx.program(), &self.cx.known, &b, slot).fails()
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                let (yes, no) = facts_of(cond, self.cx);
                let a = self.cx.block_ty(then, &env.with(&yes, self.cx), 0);
                let b = self.cx.block_ty(else_, &env.with(&no, self.cx), 0);
                a.is_none_or(|k| !fits(self.cx.program(), &self.cx.known, &k, slot).fails())
                    && b.is_none_or(|k| !fits(self.cx.program(), &self.cx.known, &k, slot).fails())
            }
            _ => false,
        }
    }

    fn expr(
        &mut self,
        e: &Expr,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        if depth > CHECK_DEPTH || !self.cx.step() {
            return Ok(());
        }
        let p = e.prov.or(prov);
        match &e.kind {
            ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ExternField { .. }
            | ExprKind::ClassLit(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext
            | ExprKind::BackingField => Ok(()),
            ExprKind::CallSite { .. } => Err(self.err(
                KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: invoke-custom"),
                p,
                None,
                None,
            )),
            ExprKind::MethodHandleConst(_) => Err(self.err(
                KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: method handle"),
                p,
                None,
                None,
            )),
            ExprKind::MethodTypeConst(_) => Err(self.err(
                KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: method type"),
                p,
                None,
                None,
            )),
            ExprKind::Assign { .. } => {
                Err(self.err(KotlinTypeErrorKind::ConditionalAssignment, p, None, None))
            }
            ExprKind::Field { obj, .. } => {
                if let Some(o) = obj {
                    self.expr(o, env, p, depth + 1)?;
                    if !matches!(o.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
                        self.check_deref(o, env, p)?;
                    }
                }
                Ok(())
            }
            ExprKind::PropertyRead { recv, prop } => {
                if let Some(r) = recv {
                    self.expr(r, env, p, depth + 1)?;
                    if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
                        self.check_deref(r, env, p)?;
                    }
                }
                if let PropRef::JavaGetter { get, .. } = prop {
                    self.check_java_property(recv.as_deref(), *get, env, p)?;
                }
                Ok(())
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.expr(arr, env, p, depth + 1)?;
                self.expr(idx, env, p, depth + 1)?;
                self.check_array_index(arr, idx, env, p)
            }
            ExprKind::ArrayLength(arr) => {
                self.expr(arr, env, p, depth + 1)?;
                let at = self.cx.ty(arr, env);
                if !at.null.dereferenceable() {
                    return Err(self.err(
                        KotlinTypeErrorKind::Nullability,
                        arr.prov.or(p),
                        Some(&at.clone().with_null(Null::NotNull)),
                        Some(&at),
                    ));
                }
                if at.sure && !matches!(at.ty, JType::Array(_)) {
                    return Err(self.err(
                        KotlinTypeErrorKind::Index,
                        arr.prov.or(p),
                        None,
                        Some(&at),
                    ));
                }
                Ok(())
            }
            ExprKind::Call { .. } => self.check_call_expr(e, env, p, depth + 1),
            ExprKind::KCall(kc) => self.check_kcall_expr(kc, env, p, depth + 1),
            ExprKind::ExternCall {
                recv,
                args,
                descriptor,
                ..
            } => self.check_extern_call_expr(recv.as_deref(), args, descriptor, env, p, depth + 1),
            ExprKind::SynthCall { recv, args, .. } => {
                if let Some(r) = recv {
                    self.expr(r, env, p, depth + 1)?;
                    self.check_deref(r, env, p)?;
                }
                for a in args {
                    self.expr(a, env, p, depth + 1)?;
                }
                Ok(())
            }
            ExprKind::New {
                outer, ctor, args, ..
            } => {
                if let Some(o) = outer {
                    self.expr(o, env, p, depth + 1)?;
                    self.check_deref(o, env, p)?;
                }
                for a in args {
                    self.expr(a, env, p, depth + 1)?;
                }
                if let Some(m) = *ctor {
                    self.check_call_args(m, InvokeKind::Direct, None, args, env, p)?;
                }
                Ok(())
            }
            ExprKind::NewArray { ty, dims, init } => {
                for d in dims {
                    self.expr(d, env, p, depth + 1)?;
                    self.check_int_index(d, env, p)?;
                }
                if let Some(elems) = init {
                    let elem_slot = match ty {
                        JType::Array(c) => Some(of_jtype(&self.cx.known, c, Null::Platform)),
                        _ => None,
                    };
                    for el in elems {
                        self.expr(el, env, p, depth + 1)?;
                        if let Some(slot) = &elem_slot {
                            self.check_fit(
                                el,
                                slot,
                                env,
                                el.prov.or(p),
                                KotlinTypeErrorKind::Assignment,
                            )?;
                        }
                    }
                }
                Ok(())
            }
            ExprKind::ArrayLit(elems) => {
                let elem_slot = match &e.ty {
                    JType::Array(c) => Some(of_jtype(&self.cx.known, c, Null::Platform)),
                    _ => None,
                };
                for el in elems {
                    self.expr(el, env, p, depth + 1)?;
                    if let Some(slot) = &elem_slot {
                        self.check_fit(
                            el,
                            slot,
                            env,
                            el.prov.or(p),
                            KotlinTypeErrorKind::Assignment,
                        )?;
                    }
                }
                Ok(())
            }
            ExprKind::Unary { op, e: x } => self.check_unary_expr(*op, x, env, p, depth + 1),
            ExprKind::Binary { op, l, r } => self.check_binary(*op, l, r, env, p, depth + 1),
            ExprKind::Cond { c, t, e: f } => {
                self.check_cond(c, env, p, depth + 1)?;
                let (yes, no) = facts_of(c, self.cx);
                let mut then_env = env.with(&yes, self.cx);
                self.expr(t, &mut then_env, p, depth + 1)?;
                let mut else_env = env.with(&no, self.cx);
                self.expr(f, &mut else_env, p, depth + 1)
            }
            ExprKind::Cast { ty, e: inner } => self.check_cast_expr(ty, inner, env, p, depth + 1),
            ExprKind::SafeCast { e: x, .. }
            | ExprKind::InstanceOf { e: x, .. }
            | ExprKind::NotNullCast { e: x, .. }
            | ExprKind::LocalDelegate(x)
            | ExprKind::ComposeConsume { local: x, .. } => self.expr(x, env, p, depth + 1),
            ExprKind::Spread(x) => {
                self.expr(x, env, p, depth + 1)?;
                self.check_deref(x, env, p)?;
                let xt = self.cx.ty(x, env);
                if xt.sure && !matches!(xt.ty, JType::Array(_)) {
                    return Err(self.err(
                        KotlinTypeErrorKind::Operand,
                        x.prov.or(p),
                        None,
                        Some(&xt),
                    ));
                }
                Ok(())
            }
            ExprKind::NotNull(x) => {
                self.expr(x, env, p, depth + 1)?;
                if let ExprKind::Local(l) = x.kind {
                    if self.cx.is_stable(l) {
                        env.add(l, Fact::NotNull, self.cx);
                    }
                }
                Ok(())
            }
            ExprKind::SafeCall { recv, call } => {
                self.expr(recv, env, p, depth + 1)?;
                let r_ty = self.cx.ty(recv, env).with_null(Null::NotNull);
                self.check_safe_call_inner(call, &r_ty, env, p, depth + 1)
            }
            ExprKind::Elvis { value, default } => {
                self.check_elvis_expr(value, default, env, p, depth + 1)
            }
            ExprKind::StringTemplate(parts) => {
                for part in parts {
                    if self.cx.exhausted() {
                        break;
                    }
                    if let TemplatePart::Expr(x) = part {
                        self.expr(x, env, p, depth + 1)?;
                    }
                }
                Ok(())
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                self.check_cond(cond, env, p, depth + 1)?;
                let (yes, no) = facts_of(cond, self.cx);
                let mut then_env = env.with(&yes, self.cx);
                self.check_kblock(then, &mut then_env, p, depth + 1)?;
                let mut else_env = env.with(&no, self.cx);
                self.check_kblock(else_, &mut else_env, p, depth + 1)
            }
            ExprKind::When(w) => self.check_when_expr(w, env, p, depth + 1),
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                let mut body_env = env.clone();
                self.check_kblock(body, &mut body_env, p, depth + 1)?;
                for c in catches {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.cx
                        .declare(c.param, of_jtype(&self.cx.known, &c.ty, Null::NotNull));
                    let mut catch_env = env.clone();
                    self.check_kblock(&c.body, &mut catch_env, p, depth + 1)?;
                }
                if let Some(f) = finally {
                    let _ = self.stmts(f, env, depth + 1)?;
                }
                Ok(())
            }
            ExprKind::Run(b) => self.check_kblock(b, env, p, depth + 1),
            ExprKind::Range { from, to, step, .. } => {
                self.check_range_expr(from, to, step.as_deref(), env, p, depth + 1)
            }
            ExprKind::In { e: x, range, .. } => {
                self.expr(x, env, p, depth + 1)?;
                self.expr(range, env, p, depth + 1)?;
                self.check_deref(range, env, p)
            }
            ExprKind::Lambda { body, .. } => {
                self.in_lambda += 1;
                let mut lam_env = env.without_mutated(self.cx);
                let res = match body {
                    LambdaBody::Expr(x) => self.expr(x, &mut lam_env, p, depth + 1),
                    LambdaBody::Block(s) => self.stmts(s, &mut lam_env, depth + 1).map(|_| ()),
                };
                self.in_lambda -= 1;
                res
            }
            ExprKind::KLambda(kl) => {
                self.in_lambda += 1;
                let mut lam_env = env.without_mutated(self.cx);
                let res = self.check_kblock(&kl.body, &mut lam_env, p, depth + 1);
                self.in_lambda -= 1;
                res
            }
            ExprKind::MethodRef { qualifier, .. } => {
                if let dexrs_ast::JRefQualifier::Expr(x) = qualifier {
                    self.expr(x, env, p, depth + 1)?;
                    self.check_deref(x, env, p)?;
                }
                Ok(())
            }
            ExprKind::CallableRef { recv, .. } => {
                if let Some(r) = recv {
                    self.expr(r, env, p, depth + 1)?;
                    self.check_deref(r, env, p)?;
                }
                Ok(())
            }
            ExprKind::Remember { keys, calc } => {
                for k in keys {
                    self.expr(k, env, p, depth + 1)?;
                }
                self.check_kblock(calc, env, p, depth + 1)
            }
            ExprKind::StructEq { l, r, .. } => {
                self.expr(l, env, p, depth + 1)?;
                self.expr(r, env, p, depth + 1)
            }
            ExprKind::IsInitialized { recv, .. } => match recv {
                Some(r) => self.expr(r, env, p, depth + 1),
                None => Ok(()),
            },
            ExprKind::KNew(n) => {
                if let Some(o) = &n.outer {
                    self.expr(o, env, p, depth + 1)?;
                    self.check_deref(o, env, p)?;
                }
                for a in &n.args {
                    self.expr(&a.value, env, p, depth + 1)?;
                }
                if let Some(vi) = self.cx.kotlin_vararg_param(n.ctor) {
                    if n.args
                        .iter()
                        .any(|a| a.param as usize > vi && a.name.is_none())
                    {
                        return Err(self.err(
                            KotlinTypeErrorKind::NoKotlinForm(
                                "no Kotlin form: unnamed argument after vararg",
                            ),
                            p,
                            None,
                            None,
                        ));
                    }
                    let mut at_vararg = n.args.iter().filter(|a| a.param as usize == vi);
                    if let (Some(only), None) = (at_vararg.next(), at_vararg.next()) {
                        if !matches!(only.value.kind, ExprKind::Spread(_))
                            && is_array_or_null(&only.value)
                        {
                            return Err(self.err(
                                KotlinTypeErrorKind::NoKotlinForm(
                                    "no Kotlin form: array passed to a vararg",
                                ),
                                p,
                                None,
                                None,
                            ));
                        }
                    }
                }
                Ok(())
            }
        }
    }

    fn check_call_expr(
        &mut self,
        e: &Expr,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let ExprKind::Call {
            recv,
            target,
            kind,
            args,
            ..
        } = &e.kind
        else {
            return Ok(());
        };
        let recv = recv.as_deref();
        let kind = *kind;
        let m = match target {
            InvokeTarget::Method(m) | InvokeTarget::Polymorphic { method: m, .. } => *m,
            InvokeTarget::CallSite(_) => {
                return Err(self.err(
                    KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: invoke-custom"),
                    p,
                    None,
                    None,
                ));
            }
            InvokeTarget::Extern(_) => {
                return Err(self.err(
                    KotlinTypeErrorKind::NoKotlinForm("no Kotlin form: extern call"),
                    p,
                    None,
                    None,
                ));
            }
        };
        let recv_ty = if let Some(r) = recv {
            self.expr(r, env, p, depth)?;
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
                self.check_deref(r, env, p)?;
            }
            Some(self.cx.ty(r, env))
        } else {
            None
        };
        for a in args {
            if self.cx.exhausted() {
                break;
            }
            self.expr(a, env, p, depth)?;
        }
        self.check_call_args(m, kind, recv_ty.as_ref(), args, env, p)
    }

    fn check_kcall_expr(
        &mut self,
        kc: &dexrs_ast::KCall,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let dispatch_recv_member_ext = self.cx.is_instance_method(kc.target, kc.kind)
            && self.cx.has_extension_receiver(kc.target)
            && kc.args.iter().any(|a| a.param == 0);
        let nullable_ext_recv = !dispatch_recv_member_ext
            && self
                .cx
                .scope
                .sigs()
                .kotlin_method(kc.target)
                .and_then(|d| d.receiver.as_ref())
                .is_some_and(|s| s.nullability == dexrs_types::Nullability::Nullable);
        let recv_ty = if let Some(r) = &kc.recv {
            self.expr(r, env, p, depth)?;
            if !nullable_ext_recv && !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
                self.check_deref(r, env, p)?;
            }
            Some(self.cx.ty(r, env))
        } else {
            None
        };
        for a in &kc.args {
            if self.cx.exhausted() {
                break;
            }
            self.expr(&a.value, env, p, depth)?;
        }
        let vararg_param = self.cx.kcall_vararg_param(kc);
        if let Some(vi) = vararg_param {
            if kc
                .args
                .iter()
                .any(|a| a.param as usize > vi && a.name.is_none())
            {
                return Err(self.err(
                    KotlinTypeErrorKind::NoKotlinForm(
                        "no Kotlin form: unnamed argument after vararg",
                    ),
                    p,
                    None,
                    None,
                ));
            }
            let mut at_vararg = kc.args.iter().filter(|a| a.param as usize == vi);
            if let (Some(only), None) = (at_vararg.next(), at_vararg.next()) {
                if !matches!(only.value.kind, ExprKind::Spread(_)) && is_array_or_null(&only.value)
                {
                    return Err(self.err(
                        KotlinTypeErrorKind::NoKotlinForm(
                            "no Kotlin form: array passed to a vararg",
                        ),
                        p,
                        None,
                        None,
                    ));
                }
            }
        }
        if let Some(params) = self.cx.kcall_params_of(kc) {
            for (idx, a) in kc.args.iter().enumerate() {
                if self.cx.exhausted() {
                    break;
                }
                if let Some(slot) = params.get(a.param as usize) {
                    let elem_slot;
                    let spread_slot;
                    let slot = match &slot.ty {
                        JType::Array(elem) if vararg_param == Some(a.param as usize) => {
                            if matches!(a.value.kind, ExprKind::Spread(_)) {
                                spread_slot = slot.clone().with_null(Null::Platform);
                                &spread_slot
                            } else if !is_array_or_null(&a.value) {
                                elem_slot = of_jtype(&self.cx.known, elem, Null::Platform);
                                &elem_slot
                            } else {
                                slot
                            }
                        }
                        _ => slot,
                    };
                    let arg_idx = u32::try_from(idx).unwrap_or(u32::MAX);
                    self.check_fit(
                        &a.value,
                        slot,
                        env,
                        a.value.prov.or(p),
                        KotlinTypeErrorKind::Argument { index: arg_idx },
                    )?;
                }
            }
        }
        if !self.cx.exhausted()
            && kc.default.is_none()
            && !kc.suspend
            && !kc.composable
            && kc
                .args
                .iter()
                .enumerate()
                .all(|(i, a)| a.param as usize == i && a.name.is_none())
        {
            match check_call(
                self.cx,
                kc.target,
                kc.kind,
                recv_ty.as_ref(),
                CallArgs::KArgs(&kc.args),
                env,
            ) {
                CallResolution::Ok => {}
                CallResolution::SamAmbiguous(_) | CallResolution::Ambiguous { .. } => {
                    return Err(self.err(KotlinTypeErrorKind::Overload, p, None, None));
                }
            }
        }
        Ok(())
    }

    fn check_extern_call_expr(
        &mut self,
        recv: Option<&Expr>,
        args: &[Expr],
        descriptor: &str,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        if let Some(r) = recv {
            self.expr(r, env, p, depth)?;
            if !matches!(r.kind, ExprKind::Super | ExprKind::OuterSuper(_)) {
                self.check_deref(r, env, p)?;
            }
        }
        for a in args {
            if self.cx.exhausted() {
                break;
            }
            self.expr(a, env, p, depth)?;
        }
        if let Some(descs) = parse_param_descs(descriptor) {
            if descs.len() == args.len() {
                for (i, (a, d)) in args.iter().zip(descs).enumerate() {
                    if self.cx.exhausted() {
                        break;
                    }
                    if let Some(jty) = parse_desc_jtype(self.cx.program(), d) {
                        let slot = of_jtype(&self.cx.known, &jty, Null::Platform);
                        let index = u32::try_from(i).unwrap_or(u32::MAX);
                        self.check_fit(
                            a,
                            &slot,
                            env,
                            a.prov.or(p),
                            KotlinTypeErrorKind::Argument { index },
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn check_unary_expr(
        &mut self,
        op: JUnOp,
        x: &Expr,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        self.expr(x, env, p, depth)?;
        let k = self.cx.ty(x, env);
        match op {
            JUnOp::Not => {
                let bool_ty = KTy::prim(Prim::Boolean);
                if fits(self.cx.program(), &self.cx.known, &k, &bool_ty).fails() {
                    return Err(self.err(
                        KotlinTypeErrorKind::Condition,
                        p,
                        Some(&bool_ty),
                        Some(&k),
                    ));
                }
            }
            JUnOp::Neg | JUnOp::Plus => {
                if !k.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, Some(&k)));
                }
                if k.sure && !k.prim_kind().is_some_and(is_number) {
                    return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&k)));
                }
            }
            JUnOp::BitNot => {
                if !k.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, Some(&k)));
                }
                if k.sure && !matches!(k.prim_kind(), Some(Prim::Int | Prim::Long)) {
                    return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&k)));
                }
            }
            op if op.is_increment() => {
                if !self.is_assignable_lvalue(x) {
                    return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&k)));
                }
                if !k.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, Some(&k)));
                }
                if k.sure
                    && !k
                        .prim_kind()
                        .is_some_and(|pr| is_number(pr) || pr == Prim::Char)
                {
                    return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&k)));
                }
                if let ExprKind::Local(l) = x.kind {
                    self.mutated.push(l);
                    env.kill(l, self.cx);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn check_cast_expr(
        &mut self,
        ty: &JType,
        inner: &Expr,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        self.expr(inner, env, p, depth)?;
        if ty.is_primitive() {
            let kty = self.cx.ty(inner, env);
            if !kty.null.dereferenceable() {
                return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, Some(&kty)));
            }
            if kty.sure {
                let tp = ty.prim();
                let sp = kty.prim_kind();
                let ok = match (sp, tp) {
                    (Some(Prim::Boolean), Some(Prim::Boolean)) => true,
                    (Some(Prim::Boolean), _) | (_, Some(Prim::Boolean)) => false,
                    (Some(src_p), Some(dst_p)) => {
                        (is_number(src_p) || src_p == Prim::Char)
                            && (is_number(dst_p) || dst_p == Prim::Char)
                    }
                    _ => false,
                };
                if !ok {
                    return Err(self.err(
                        KotlinTypeErrorKind::Cast,
                        p,
                        Some(&of_jtype(&self.cx.known, ty, Null::NotNull)),
                        Some(&kty),
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_elvis_expr(
        &mut self,
        value: &Expr,
        default: &ElvisDefault,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        self.expr(value, env, p, depth)?;
        match default {
            ElvisDefault::Expr(d) => self.expr(d, env, p, depth)?,
            ElvisDefault::Return(opt) => {
                if let Some(rv) = opt {
                    self.expr(rv, env, p, depth)?;
                    if self.in_lambda == 0 {
                        if let Some(ret) = self.cx.return_type() {
                            self.check_fit(
                                rv,
                                &ret,
                                env,
                                rv.prov.or(p),
                                KotlinTypeErrorKind::Return,
                            )?;
                        }
                    }
                }
                if let ExprKind::Local(l) = value.kind {
                    if self.cx.is_stable(l) {
                        env.add(l, Fact::NotNull, self.cx);
                    }
                }
            }
            ElvisDefault::Throw(exc) => {
                self.expr(exc, env, p, depth)?;
                self.check_throw(exc, env, p)?;
                if let ExprKind::Local(l) = value.kind {
                    if self.cx.is_stable(l) {
                        env.add(l, Fact::NotNull, self.cx);
                    }
                }
            }
            ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                if let ExprKind::Local(l) = value.kind {
                    if self.cx.is_stable(l) {
                        env.add(l, Fact::NotNull, self.cx);
                    }
                }
            }
        }
        Ok(())
    }

    fn check_when_expr(
        &mut self,
        w: &dexrs_ast::WhenExpr,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let mut sub_ty: Option<KTy> = None;
        let mut sub_local: Option<LocalId> = None;
        if let Some(sub) = &w.subject {
            self.expr(&sub.e, env, p, depth)?;
            let st = self.cx.ty(&sub.e, env);
            if let Some(binding) = sub.binding {
                self.cx.declare(binding, st.clone());
                sub_local = Some(binding);
            } else if let ExprKind::Local(l) = sub.e.kind {
                sub_local = Some(l);
            }
            sub_ty = Some(st);
        }
        let mut seen_null = false;
        for arm in &w.arms {
            if self.cx.exhausted() {
                break;
            }
            let mut arm_env = env.clone();
            for c in &arm.conds {
                match c {
                    WhenCond::Value(v) => {
                        self.expr(v, env, p, depth)?;
                        if let Some(st) = &sub_ty {
                            let vt = self.cx.ty(v, env);
                            self.check_eq_types(st, &vt, v.prov.or(p))?;
                        } else {
                            let vt = self.cx.ty(v, env);
                            let bool_ty = KTy::prim(Prim::Boolean);
                            if fits(self.cx.program(), &self.cx.known, &vt, &bool_ty).fails() {
                                return Err(self.err(
                                    KotlinTypeErrorKind::Condition,
                                    v.prov.or(p),
                                    Some(&bool_ty),
                                    Some(&vt),
                                ));
                            }
                        }
                    }
                    WhenCond::Null => {
                        seen_null = true;
                    }
                    WhenCond::In { range, .. } => {
                        self.expr(range, env, p, depth)?;
                        self.check_deref(range, env, p)?;
                    }
                    WhenCond::Is { ty, negated } => {
                        if !*negated && arm.conds.len() == 1 {
                            if let Some(l) = sub_local {
                                if self.cx.is_stable(l) {
                                    arm_env.add(
                                        l,
                                        Fact::Narrow(of_ktype(&self.cx.known, ty)),
                                        self.cx,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            self.check_kblock(&arm.body, &mut arm_env, p, depth)?;
        }
        if let Some(el) = &w.else_ {
            let mut else_env = env.clone();
            if seen_null {
                if let Some(l) = sub_local {
                    if self.cx.is_stable(l) {
                        else_env.add(l, Fact::NotNull, self.cx);
                    }
                }
            }
            self.check_kblock(el, &mut else_env, p, depth)?;
        }
        Ok(())
    }

    fn check_range_expr(
        &mut self,
        from: &Expr,
        to: &Expr,
        step: Option<&Expr>,
        env: &mut Env,
        p: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        self.expr(from, env, p, depth)?;
        self.expr(to, env, p, depth)?;
        let ft = self.cx.ty(from, env);
        let tt = self.cx.ty(to, env);
        if !ft.null.dereferenceable() || !tt.null.dereferenceable() {
            return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, None));
        }
        let fp = ft.prim_kind();
        let tp = tt.prim_kind();
        if ft.sure && !fp.is_some_and(is_integral) {
            return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&ft)));
        }
        if tt.sure && !tp.is_some_and(is_integral) {
            return Err(self.err(KotlinTypeErrorKind::Operand, p, None, Some(&tt)));
        }
        if ft.sure && tt.sure && ((fp == Some(Prim::Char)) != (tp == Some(Prim::Char))) {
            return Err(self.err(KotlinTypeErrorKind::Operand, p, Some(&ft), Some(&tt)));
        }
        if let Some(st) = step {
            self.expr(st, env, p, depth)?;
            let sk = self.cx.ty(st, env);
            if !sk.null.dereferenceable() {
                return Err(self.err(KotlinTypeErrorKind::Nullability, p, None, Some(&sk)));
            }
            if sk.sure {
                let long_range = fp == Some(Prim::Long) || tp == Some(Prim::Long);
                let step_ok = if long_range {
                    sk.prim_kind() == Some(Prim::Long)
                        || (sk.prim_kind() == Some(Prim::Int) && sk.lit.is_some())
                } else {
                    sk.prim_kind() == Some(Prim::Int)
                };
                if !step_ok {
                    let expected = if long_range {
                        KTy::prim(Prim::Long)
                    } else {
                        KTy::prim(Prim::Int)
                    };
                    return Err(self.err(
                        KotlinTypeErrorKind::Operand,
                        p,
                        Some(&expected),
                        Some(&sk),
                    ));
                }
            }
        }
        Ok(())
    }

    fn is_assignable_lvalue(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::ArrayIndex { .. } => true,
            ExprKind::PropertyRead { prop, .. } => match prop {
                PropRef::JavaGetter { set, .. } => set.is_some(),
                PropRef::Kotlin(pid) => {
                    let cls =
                        self.cx
                            .scope
                            .index()
                            .and_then(|idx| {
                                let ty = self.cx.program().get_class_by_id(pid.class)?.ty;
                                idx.class(ty).filter(|c| c.id == pid.class)
                            })
                            .or_else(|| {
                                self.cx.scope.unit().and_then(|unit| {
                                    unit.classes.iter().find(|c| c.id == pid.class)
                                })
                            });
                    cls.and_then(|c| c.kotlin.as_deref())
                        .and_then(|k| k.properties.get(pid.index as usize))
                        .is_none_or(|p| p.mutable)
                }
            },
            _ => false,
        }
    }

    fn check_kblock(
        &mut self,
        b: &KBlock,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let _ = self.stmts(&b.stmts, env, depth)?;
        if let Some(v) = &b.value {
            self.expr(v, env, v.prov.or(prov), depth)?;
        }
        Ok(())
    }

    fn check_safe_call_inner(
        &mut self,
        call: &Expr,
        recv_ty: &KTy,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        let p = call.prov.or(prov);
        match &call.kind {
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                kind,
                args,
                ..
            } => {
                for a in args {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.expr(a, env, p, depth)?;
                }
                self.check_call_args(*m, *kind, Some(recv_ty), args, env, p)
            }
            ExprKind::KCall(kc) => {
                for a in &kc.args {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.expr(&a.value, env, p, depth)?;
                }
                let vararg_param = self.cx.kcall_vararg_param(kc);
                if let Some(vi) = vararg_param {
                    if kc
                        .args
                        .iter()
                        .any(|a| a.param as usize > vi && a.name.is_none())
                    {
                        return Err(self.err(
                            KotlinTypeErrorKind::NoKotlinForm(
                                "no Kotlin form: unnamed argument after vararg",
                            ),
                            p,
                            None,
                            None,
                        ));
                    }
                    let mut at_vararg = kc.args.iter().filter(|a| a.param as usize == vi);
                    if let (Some(only), None) = (at_vararg.next(), at_vararg.next()) {
                        if !matches!(only.value.kind, ExprKind::Spread(_))
                            && is_array_or_null(&only.value)
                        {
                            return Err(self.err(
                                KotlinTypeErrorKind::NoKotlinForm(
                                    "no Kotlin form: array passed to a vararg",
                                ),
                                p,
                                None,
                                None,
                            ));
                        }
                    }
                }
                if let Some(params) = self.cx.kcall_params_of(kc) {
                    for (idx, a) in kc.args.iter().enumerate() {
                        if self.cx.exhausted() {
                            break;
                        }
                        if let Some(slot) = params.get(a.param as usize) {
                            let elem_slot;
                            let spread_slot;
                            let slot = match &slot.ty {
                                JType::Array(elem) if vararg_param == Some(a.param as usize) => {
                                    if matches!(a.value.kind, ExprKind::Spread(_)) {
                                        spread_slot = slot.clone().with_null(Null::Platform);
                                        &spread_slot
                                    } else if !is_array_or_null(&a.value) {
                                        elem_slot = of_jtype(&self.cx.known, elem, Null::Platform);
                                        &elem_slot
                                    } else {
                                        slot
                                    }
                                }
                                _ => slot,
                            };
                            let arg_idx = u32::try_from(idx).unwrap_or(u32::MAX);
                            self.check_fit(
                                &a.value,
                                slot,
                                env,
                                a.value.prov.or(p),
                                KotlinTypeErrorKind::Argument { index: arg_idx },
                            )?;
                        }
                    }
                }
                if !self.cx.exhausted()
                    && kc.default.is_none()
                    && !kc.suspend
                    && !kc.composable
                    && kc
                        .args
                        .iter()
                        .enumerate()
                        .all(|(i, a)| a.param as usize == i && a.name.is_none())
                {
                    match check_call(
                        self.cx,
                        kc.target,
                        kc.kind,
                        Some(recv_ty),
                        CallArgs::KArgs(&kc.args),
                        env,
                    ) {
                        CallResolution::Ok => {}
                        CallResolution::SamAmbiguous(_) | CallResolution::Ambiguous { .. } => {
                            return Err(self.err(KotlinTypeErrorKind::Overload, p, None, None));
                        }
                    }
                }
                Ok(())
            }
            ExprKind::PropertyRead {
                prop: PropRef::JavaGetter { get, .. },
                ..
            } => self.check_java_property_on_type(recv_ty, *get, p),
            ExprKind::ExternCall { args, .. } => {
                for a in args {
                    if self.cx.exhausted() {
                        break;
                    }
                    self.expr(a, env, p, depth)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn check_binary(
        &mut self,
        op: JBinOp,
        l: &Expr,
        r: &Expr,
        env: &mut Env,
        prov: Option<Provenance>,
        depth: usize,
    ) -> Result<(), KotlinTypeError> {
        match op {
            JBinOp::CondAnd => {
                self.check_cond(l, env, prov, depth)?;
                let (yes, _) = facts_of(l, self.cx);
                let mut rhs_env = env.with(&yes, self.cx);
                self.check_cond(r, &mut rhs_env, prov, depth)
            }
            JBinOp::CondOr => {
                self.check_cond(l, env, prov, depth)?;
                let (_, no) = facts_of(l, self.cx);
                let mut rhs_env = env.with(&no, self.cx);
                self.check_cond(r, &mut rhs_env, prov, depth)
            }
            JBinOp::Eq | JBinOp::Ne => {
                self.expr(l, env, prov, depth)?;
                self.expr(r, env, prov, depth)?;
                let lt = self.cx.ty(l, env);
                let rt = self.cx.ty(r, env);
                self.check_eq_types(&lt, &rt, prov)
            }
            JBinOp::Lt | JBinOp::Le | JBinOp::Gt | JBinOp::Ge => {
                self.expr(l, env, prov, depth)?;
                self.expr(r, env, prov, depth)?;
                let lt = self.cx.ty(l, env);
                let rt = self.cx.ty(r, env);
                if !lt.null.dereferenceable() || !rt.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, prov, None, Some(&lt)));
                }
                if lt.sure && rt.sure {
                    let ok = match (lt.prim_kind(), rt.prim_kind()) {
                        (Some(Prim::Char), Some(Prim::Char)) => true,
                        (Some(a), Some(b)) => is_number(a) && is_number(b),
                        _ => false,
                    };
                    if !ok {
                        return Err(self.err(
                            KotlinTypeErrorKind::Operand,
                            prov,
                            Some(&lt),
                            Some(&rt),
                        ));
                    }
                }
                Ok(())
            }
            JBinOp::Add | JBinOp::Sub | JBinOp::Mul | JBinOp::Div | JBinOp::Rem => {
                self.expr(l, env, prov, depth)?;
                self.expr(r, env, prov, depth)?;
                let lt = self.cx.ty(l, env);
                let rt = self.cx.ty(r, env);
                if op == JBinOp::Add {
                    if self.cx.known.is_string(&lt.ty) {
                        return Ok(());
                    }
                    if self.cx.known.is_string(&rt.ty) {
                        return Err(self.err(
                            KotlinTypeErrorKind::Operand,
                            prov,
                            Some(&rt),
                            Some(&lt),
                        ));
                    }
                }
                if !lt.null.dereferenceable() || !rt.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, prov, None, Some(&lt)));
                }
                if lt.sure && rt.sure {
                    let ok = match (op, lt.prim_kind(), rt.prim_kind()) {
                        (JBinOp::Add | JBinOp::Sub, Some(Prim::Char), Some(Prim::Int))
                        | (JBinOp::Sub, Some(Prim::Char), Some(Prim::Char)) => true,
                        (_, Some(Prim::Char), _) | (_, _, Some(Prim::Char)) => false,
                        (_, Some(a), Some(b)) => is_number(a) && is_number(b),
                        _ => false,
                    };
                    if !ok {
                        return Err(self.err(
                            KotlinTypeErrorKind::Operand,
                            prov,
                            Some(&lt),
                            Some(&rt),
                        ));
                    }
                }
                Ok(())
            }
            JBinOp::And | JBinOp::Or | JBinOp::Xor => {
                self.expr(l, env, prov, depth)?;
                self.expr(r, env, prov, depth)?;
                let lt = self.cx.ty(l, env);
                let rt = self.cx.ty(r, env);
                if !lt.null.dereferenceable() || !rt.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, prov, None, Some(&lt)));
                }
                if lt.sure && rt.sure {
                    let ok = matches!(
                        (lt.prim_kind(), rt.prim_kind()),
                        (Some(Prim::Boolean), Some(Prim::Boolean))
                            | (Some(Prim::Int), Some(Prim::Int))
                            | (Some(Prim::Long), Some(Prim::Long))
                    );
                    if !ok {
                        return Err(self.err(
                            KotlinTypeErrorKind::Operand,
                            prov,
                            Some(&lt),
                            Some(&rt),
                        ));
                    }
                }
                Ok(())
            }
            JBinOp::Shl | JBinOp::Shr | JBinOp::Ushr => {
                self.expr(l, env, prov, depth)?;
                self.expr(r, env, prov, depth)?;
                let lt = self.cx.ty(l, env);
                let rt = self.cx.ty(r, env);
                if !lt.null.dereferenceable() || !rt.null.dereferenceable() {
                    return Err(self.err(KotlinTypeErrorKind::Nullability, prov, None, Some(&lt)));
                }
                if lt.sure && rt.sure {
                    let ok = matches!(
                        (lt.prim_kind(), rt.prim_kind()),
                        (Some(Prim::Int | Prim::Long), Some(Prim::Int))
                    );
                    if !ok {
                        return Err(self.err(
                            KotlinTypeErrorKind::Operand,
                            prov,
                            Some(&KTy::prim(Prim::Int)),
                            Some(&rt),
                        ));
                    }
                }
                Ok(())
            }
        }
    }

    fn check_eq_types(
        &self,
        lt: &KTy,
        rt: &KTy,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        if let (Some(p), Some(q)) = (lt.prim_kind(), rt.prim_kind()) {
            if p != q {
                return Err(self.err(KotlinTypeErrorKind::Equality, prov, Some(lt), Some(rt)));
            }
            return Ok(());
        }
        if is_identity_comparable(self.cx.program(), &self.cx.known, lt, rt) == Some(false) {
            return Err(self.err(KotlinTypeErrorKind::Equality, prov, Some(lt), Some(rt)));
        }
        Ok(())
    }

    fn check_call_args(
        &self,
        m: MethodId,
        kind: InvokeKind,
        recv_ty: Option<&KTy>,
        args: &[Expr],
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        if self.cx.exhausted() || !self.cx.step() {
            return Ok(());
        }
        if let Some(msg) = self.vararg_call_error(m, args) {
            return Err(self.err(KotlinTypeErrorKind::NoKotlinForm(msg), prov, None, None));
        }
        let is_ctor = self
            .cx
            .program()
            .symbols()
            .get_method(m)
            .and_then(|sym| self.cx.program().symbols().get_string(sym.name))
            == Some("<init>");
        let params = self.cx.params_of(m, kind);
        if let Some(params) = &params {
            if params.len() == args.len() {
                let vararg_idx = self
                    .cx
                    .call_vararg_param(m)
                    .filter(|&vi| vi + 1 == args.len());
                for (i, (a, slot)) in args.iter().zip(params).enumerate() {
                    if !self.cx.step() {
                        return Ok(());
                    }
                    let index = u32::try_from(i).unwrap_or(u32::MAX);
                    // A single element passed to the trailing `vararg` slot fits its element type;
                    // a spread (`*arr`) fits the full array slot covariantly (`Array<out T>`).
                    let elem_slot;
                    let spread_slot;
                    let slot = match &slot.ty {
                        JType::Array(elem) if vararg_idx == Some(i) => {
                            if matches!(a.kind, ExprKind::Spread(_)) {
                                spread_slot = slot.clone().with_null(Null::Platform);
                                &spread_slot
                            } else if !is_array_or_null(a) {
                                elem_slot = of_jtype(&self.cx.known, elem, Null::Platform);
                                &elem_slot
                            } else {
                                slot
                            }
                        }
                        _ => slot,
                    };
                    self.check_fit(
                        a,
                        slot,
                        env,
                        a.prov.or(prov),
                        KotlinTypeErrorKind::Argument { index },
                    )?;
                }
            }
        }
        if self.cx.exhausted() {
            return Ok(());
        }
        let res = if is_ctor {
            check_ctor(self.cx, m, CallArgs::Exprs(args), env)
        } else {
            check_call(self.cx, m, kind, recv_ty, CallArgs::Exprs(args), env)
        };
        match res {
            CallResolution::Ok => Ok(()),
            CallResolution::SamAmbiguous(_) | CallResolution::Ambiguous { .. } => {
                Err(self.err(KotlinTypeErrorKind::Overload, prov, None, None))
            }
        }
    }

    /// Checks whether a plain positional `Call`/`New` to `m` violates Kotlin `vararg` rules:
    /// 1. A non-trailing `vararg` (`vi + 1 < proto.params.len()`) cannot be called via plain
    ///    `Call`/`New` because trailing parameters must be named (`KCall`/`KNew`).
    /// 2. A trailing `vararg` passed an un-spread array (or `null`) drops a tier (`docs/KOTLIN.md`
    ///    §3.3) because Kotlin wraps bare arrays as one element unless spread with `*`.
    fn vararg_call_error(&self, m: MethodId, args: &[Expr]) -> Option<&'static str> {
        let program = self.cx.program();
        let s = program.symbols();
        let proto = s.get_method(m).and_then(|sym| s.get_proto(sym.proto))?;
        let vi = self.cx.call_vararg_param(m)?;
        if vi + 1 < proto.params.len() {
            return Some("no Kotlin form: non-trailing vararg requires named arguments");
        }
        if proto.params.len() != args.len() {
            return None;
        }
        let arg = args.get(vi)?;
        (!matches!(arg.kind, ExprKind::Spread(_)) && is_array_or_null(arg))
            .then_some("no Kotlin form: array passed to a vararg")
    }

    fn check_java_property(
        &self,
        recv: Option<&Expr>,
        getter: MethodId,
        env: &Env,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        let recv_ty = match recv {
            Some(r) => self.cx.ty(r, env),
            None => KTy::new(JType::class(self.cx.scope.class()), Null::NotNull),
        };
        self.check_java_property_on_type(&recv_ty, getter, prov)
    }

    fn check_java_property_on_type(
        &self,
        recv_ty: &KTy,
        getter: MethodId,
        prov: Option<Provenance>,
    ) -> Result<(), KotlinTypeError> {
        if self.cx.exhausted() {
            return Ok(());
        }
        let program = self.cx.program();
        let s = program.symbols();
        let Some(sym) = s.get_method(getter) else {
            return Ok(());
        };
        let Some(gname) = s.get_string(sym.name) else {
            return Ok(());
        };
        let is_bool = s.get_proto(sym.proto).and_then(|pr| s.prim(pr.ret)) == Some(Prim::Boolean);
        let Some(prop_name) = java_property_name(gname, is_bool) else {
            return Err(self.err(KotlinTypeErrorKind::Overload, prov, None, None));
        };
        let recv_class = match &recv_ty.ty {
            JType::Class { ty, .. } => *ty,
            _ => sym.class,
        };
        if has_accessible_field(
            program,
            self.cx.scope.class(),
            recv_class,
            &prop_name,
            &mut || self.cx.step(),
        ) {
            return Err(self.err(KotlinTypeErrorKind::Overload, prov, None, None));
        }
        Ok(())
    }
}

/// Whether `e` is an array value or `null`: an argument Kotlin would not spread into a
/// `vararg` parameter.
fn is_array_or_null(e: &Expr) -> bool {
    matches!(e.ty, JType::Array(_) | JType::Null)
        || matches!(e.kind, ExprKind::Lit(dexrs_ast::Literal::Null))
}
