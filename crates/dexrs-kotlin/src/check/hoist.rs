//! Hoisting assignments used as values (`docs/KOTLIN.md` §3.3).
//!
//! Kotlin assignments are statements, not expressions. This module:
//! - rewrites `while ((x = e) != null) { body }` into
//!   `while (true) { x = e; if (x == null) break; body }`;
//! - hoists unconditional `Assign` expressions before their enclosing statement, hoisting any
//!   earlier impure (or alias-conflicting) operands — including non-local assignment target
//!   subexpressions per JLS §15.26.1 — into `val` temporaries in evaluation order;
//! - wraps `Assign` expressions inside short-circuit or conditional positions (`&&`/`||` RHS,
//!   conditional arms, `?:` default, `do..while` condition) in `run { ... }` so they are never
//!   evaluated unconditionally (`verify-exact.md` M5).

use std::collections::{BTreeSet, HashMap};

use dexrs_ast::{
    Body, ElvisDefault, Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, LambdaBody, Literal,
    LocalDecl, LocalId, Stmt, TemplatePart, WhenCond,
};
use dexrs_ir::Fuel;
use dexrs_model::Prim;

/// Maximum recursion depth for hoisting walks (sized for a 2 MiB debug stack).
const HOIST_DEPTH: usize = dexrs_ast::MAX_DEPTH;

/// Rewrites every `Assign` used as a value in `body`, charging `fuel`, returning whether
/// anything changed.
pub(crate) fn hoist_assignments(body: &mut Body, fuel: &mut Fuel) -> bool {
    if fuel.remaining() == 0 {
        return false;
    }
    let mut h = Hoister {
        locals: &mut body.locals,
        fuel,
        changed: false,
    };
    h.hoist_stmts(&mut body.stmts, 0);
    h.changed
}

/// Rewrites `Assign` used as a value inside a standalone expression (wrapping in `run { }`),
/// charging `fuel`.
pub(crate) fn hoist_standalone_expr(
    expr: &mut Expr,
    locals: &mut Vec<LocalDecl>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.remaining() == 0 {
        return false;
    }
    let mut h = Hoister {
        locals,
        fuel,
        changed: false,
    };
    h.wrap_conditional_assigns(expr, 0);
    h.changed
}

fn null_dummy() -> Expr {
    Expr {
        kind: ExprKind::Lit(Literal::Null),
        ty: JType::Null,
        prov: None,
    }
}

fn local_expr(id: LocalId, ty: JType, prov: Option<dexrs_ast::Provenance>) -> Expr {
    Expr {
        kind: ExprKind::Local(id),
        ty,
        prov,
    }
}

struct Hoister<'a> {
    locals: &'a mut Vec<LocalDecl>,
    fuel: &'a mut Fuel,
    changed: bool,
}

impl Hoister<'_> {
    fn step(&mut self) -> bool {
        self.fuel.consume(1).is_ok()
    }

    fn fresh_val(&mut self, ty: JType) -> LocalId {
        let id = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        let mut d = LocalDecl::var(ty);
        d.is_final = true;
        self.locals.push(d);
        id
    }

    /// Replaces `e` with a fresh `val` local declared in `pre`.
    fn spill_to_temp(&mut self, e: &mut Expr, pre: &mut Vec<Stmt>) {
        let ty = e.ty.clone();
        let prov = e.prov;
        let tmp = self.fresh_val(ty.clone());
        let init = std::mem::replace(e, local_expr(tmp, ty, prov));
        pre.push(Stmt::Declare {
            local: tmp,
            init: Some(init),
        });
        self.changed = true;
    }

    /// Evaluates and spills non-local `target` subexpressions (`obj`, `arr`, `idx`) in
    /// left-to-right order into `pre` whenever they are impure or read locals in `written`.
    fn spill_target_subexprs(
        &mut self,
        target: &mut Expr,
        written: &BTreeSet<LocalId>,
        pre: &mut Vec<Stmt>,
    ) {
        match &mut target.kind {
            ExprKind::Field { obj: Some(o), .. } | ExprKind::PropertyRead { recv: Some(o), .. } => {
                if !self.is_pure_against(o, written, 0) {
                    self.spill_to_temp(o, pre);
                }
            }
            ExprKind::ArrayIndex { arr, idx } => {
                let mut arr_written = written.clone();
                self.collect_written_locals(idx, &mut arr_written, 0);
                if !self.is_pure_against(arr, &arr_written, 0) {
                    self.spill_to_temp(arr, pre);
                }
                if !self.is_pure_against(idx, written, 0) {
                    self.spill_to_temp(idx, pre);
                }
            }
            _ => {}
        }
    }

    fn hoist_stmts(&mut self, stmts: &mut Vec<Stmt>, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        let old = std::mem::take(stmts);
        let mut out = Vec::with_capacity(old.len());
        for mut s in old {
            if self.fuel.remaining() == 0 {
                out.push(s);
                continue;
            }
            let mut pre = Vec::new();
            self.hoist_stmt(&mut s, &mut pre, depth + 1);
            out.extend(pre);
            out.push(s);
        }
        *stmts = out;
    }

    fn hoist_kblock(&mut self, block: &mut KBlock, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        self.hoist_stmts(&mut block.stmts, depth + 1);
        if let Some(v) = &mut block.value {
            let mut pre = Vec::new();
            self.hoist_expr_uncond(v, &mut pre, depth + 1);
            block.stmts.extend(pre);
        }
    }

    fn hoist_stmt(&mut self, s: &mut Stmt, pre: &mut Vec<Stmt>, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        match s {
            Stmt::Expr(e) => {
                if let ExprKind::Assign { target, value, .. } = &mut e.kind {
                    // Top-level assignment statement: hoist assigns in target first, then hoist
                    // value into `pre_val`, spilling target subexpressions before `pre_val` when
                    // `pre_val` is non-empty so JLS §15.26.1 evaluation order holds.
                    self.hoist_expr_uncond(target, pre, depth + 1);
                    let mut pre_val = Vec::new();
                    self.hoist_expr_uncond(value, &mut pre_val, depth + 1);
                    if !pre_val.is_empty() {
                        let mut written = BTreeSet::new();
                        self.collect_written_in_stmts(&pre_val, &mut written, 0);
                        self.spill_target_subexprs(target, &written, pre);
                        pre.extend(pre_val);
                    }
                } else {
                    self.hoist_expr_uncond(e, pre, depth + 1);
                }
            }
            Stmt::Declare { init: Some(e), .. } | Stmt::Return(Some(e)) | Stmt::Throw(e) => {
                self.hoist_expr_uncond(e, pre, depth + 1);
            }
            Stmt::Assert { cond, message } => {
                self.hoist_expr_uncond(cond, pre, depth + 1);
                if let Some(m) = message {
                    self.wrap_conditional_assigns(m, depth + 1);
                }
            }
            Stmt::If { cond, then, else_ } => {
                self.hoist_expr_uncond(cond, pre, depth + 1);
                self.hoist_stmts(then, depth + 1);
                self.hoist_stmts(else_, depth + 1);
            }
            Stmt::While { cond, body, .. } => {
                self.hoist_stmts(body, depth + 1);
                let mut pre_cond = Vec::new();
                self.hoist_expr_uncond(cond, &mut pre_cond, depth + 1);
                if !pre_cond.is_empty() {
                    let old_cond = std::mem::replace(
                        cond,
                        Expr {
                            kind: ExprKind::Lit(Literal::Bool(true)),
                            ty: JType::Prim(Prim::Boolean),
                            prov: None,
                        },
                    );
                    let break_if = Stmt::If {
                        cond: negate_cond(old_cond),
                        then: vec![Stmt::Break(None)],
                        else_: Vec::new(),
                    };
                    let old_body = std::mem::take(body);
                    body.extend(pre_cond);
                    body.push(break_if);
                    body.extend(old_body);
                    self.changed = true;
                }
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.hoist_stmts(body, depth + 1);
                self.wrap_conditional_assigns(cond, depth + 1);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                self.hoist_stmts(init, depth + 1);
                if let Some(c) = cond {
                    self.wrap_conditional_assigns(c, depth + 1);
                }
                for u in update {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    if let ExprKind::Assign { target, value, .. } = &mut u.kind {
                        self.wrap_conditional_assigns(target, depth + 1);
                        self.wrap_conditional_assigns(value, depth + 1);
                    } else {
                        self.wrap_conditional_assigns(u, depth + 1);
                    }
                }
                self.hoist_stmts(body, depth + 1);
            }
            Stmt::ForEach { iter: e, body, .. }
            | Stmt::ForIn { range: e, body, .. }
            | Stmt::Synchronized { lock: e, body } => {
                self.hoist_expr_uncond(e, pre, depth + 1);
                self.hoist_stmts(body, depth + 1);
            }
            Stmt::Switch { subject, cases } => {
                self.hoist_expr_uncond(subject, pre, depth + 1);
                for c in cases {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.hoist_stmts(&mut c.body, depth + 1);
                }
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    if let Some(init) = &mut r.init {
                        self.hoist_expr_uncond(init, pre, depth + 1);
                    }
                }
                self.hoist_stmts(body, depth + 1);
                for c in catches {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.hoist_stmts(&mut c.body, depth + 1);
                }
                if let Some(f) = finally {
                    self.hoist_stmts(f, depth + 1);
                }
            }
            Stmt::CtorCall { outer, args, .. } => {
                // Cannot hoist statements before super()/this() in a constructor, so wrap in run.
                if let Some(o) = outer {
                    self.wrap_conditional_assigns(o, depth + 1);
                }
                for a in args {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.wrap_conditional_assigns(a, depth + 1);
                }
            }
            Stmt::Labeled { stmt, .. } => {
                let mut inner_pre = Vec::new();
                self.hoist_stmt(stmt, &mut inner_pre, depth + 1);
                pre.extend(inner_pre);
            }
            Stmt::Nested(inner) => self.hoist_stmts(inner, depth + 1),
            Stmt::ComposeKey { keys, body } => {
                self.hoist_expr_slice(keys, pre, depth + 1);
                self.hoist_stmts(body, depth + 1);
            }
            Stmt::Declare { init: None, .. }
            | Stmt::Return(None)
            | Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_)
            | Stmt::Monitor { .. } => {}
        }
    }

    /// Hoists unconditional `Assign` expressions inside `e` into `pre`, and wraps any
    /// conditional `Assign` expressions inside `e` in `run { ... }`. Single O(N) pass.
    fn hoist_expr_uncond(&mut self, e: &mut Expr, pre: &mut Vec<Stmt>, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        match &mut e.kind {
            ExprKind::Assign { .. } => {
                let assign = std::mem::replace(e, null_dummy());
                let replacement = self.hoist_single_assign(assign, pre, depth + 1);
                *e = replacement;
            }
            ExprKind::Binary {
                op: JBinOp::CondAnd | JBinOp::CondOr,
                l,
                r,
            } => {
                // Left operand is unconditional; right operand is short-circuited!
                self.hoist_expr_uncond(l, pre, depth + 1);
                self.wrap_conditional_assigns(r, depth + 1);
            }
            ExprKind::Binary { l, r, .. } | ExprKind::StructEq { l, r, .. } => {
                self.hoist_pair(l, r, pre, depth + 1);
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.hoist_pair(arr, idx, pre, depth + 1);
            }
            ExprKind::In { e: x, range, .. } => {
                self.hoist_pair(x, range, pre, depth + 1);
            }
            ExprKind::Cond { c, t, e: f } => {
                self.hoist_expr_uncond(c, pre, depth + 1);
                self.wrap_conditional_assigns(t, depth + 1);
                self.wrap_conditional_assigns(f, depth + 1);
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                self.hoist_expr_uncond(cond, pre, depth + 1);
                self.hoist_kblock(then, depth + 1);
                self.hoist_kblock(else_, depth + 1);
            }
            ExprKind::SafeCall { recv, call } => {
                self.hoist_expr_uncond(recv, pre, depth + 1);
                self.wrap_safe_call_inner(call, depth + 1);
            }
            ExprKind::Elvis { value, default } => {
                self.hoist_expr_uncond(value, pre, depth + 1);
                match &mut **default {
                    ElvisDefault::Expr(x)
                    | ElvisDefault::Throw(x)
                    | ElvisDefault::Return(Some(x)) => {
                        self.wrap_conditional_assigns(x, depth + 1);
                    }
                    ElvisDefault::Return(None)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {}
                }
            }
            ExprKind::Unary { e: x, .. }
            | ExprKind::Cast { e: x, .. }
            | ExprKind::InstanceOf { e: x, .. }
            | ExprKind::NotNull(x)
            | ExprKind::SafeCast { e: x, .. }
            | ExprKind::ArrayLength(x)
            | ExprKind::NotNullCast { e: x, .. }
            | ExprKind::LocalDelegate(x)
            | ExprKind::Spread(x)
            | ExprKind::ComposeConsume { local: x, .. } => {
                self.hoist_expr_uncond(x, pre, depth + 1);
            }
            ExprKind::IsInitialized { recv, .. } => {
                if let Some(o) = recv {
                    self.hoist_expr_uncond(o, pre, depth + 1);
                }
            }
            ExprKind::KNew(n) => {
                let n = &mut **n;
                self.hoist_kargs(n.outer.as_mut(), &mut n.args, pre, depth + 1);
            }
            ExprKind::Field { obj, .. }
            | ExprKind::PropertyRead { recv: obj, .. }
            | ExprKind::CallableRef { recv: obj, .. } => {
                if let Some(o) = obj {
                    self.hoist_expr_uncond(o, pre, depth + 1);
                }
            }
            ExprKind::Call { recv, args, .. }
            | ExprKind::SynthCall { recv, args, .. }
            | ExprKind::ExternCall { recv, args, .. } => {
                self.hoist_opt_then_slice(recv.as_deref_mut(), args, pre, depth + 1);
            }
            ExprKind::New { outer, args, .. } => {
                self.hoist_opt_then_slice(outer.as_deref_mut(), args, pre, depth + 1);
            }
            ExprKind::KCall(kc) => {
                self.hoist_kcall(kc, pre, depth + 1);
            }
            ExprKind::NewArray { dims, init, .. } => {
                self.hoist_expr_slice(dims, pre, depth + 1);
                if let Some(elems) = init {
                    let mut pre_init = Vec::new();
                    self.hoist_expr_slice(elems, &mut pre_init, depth + 1);
                    if !pre_init.is_empty() {
                        let mut written = BTreeSet::new();
                        self.collect_written_in_stmts(&pre_init, &mut written, 0);
                        for d in dims.iter_mut() {
                            if !self.is_pure_against(d, &written, 0) {
                                self.spill_to_temp(d, pre);
                            }
                        }
                        pre.extend(pre_init);
                    }
                }
            }
            ExprKind::ArrayLit(elems) | ExprKind::CallSite { args: elems, .. } => {
                self.hoist_expr_slice(elems, pre, depth + 1);
            }
            ExprKind::StringTemplate(parts) => {
                self.hoist_string_template(parts, pre, depth + 1);
            }
            ExprKind::Range { from, to, step, .. } => {
                self.hoist_pair(from, to, pre, depth + 1);
                if let Some(s) = step {
                    let mut pre_s = Vec::new();
                    self.hoist_expr_uncond(s, &mut pre_s, depth + 1);
                    if !pre_s.is_empty() {
                        let mut written = BTreeSet::new();
                        self.collect_written_in_stmts(&pre_s, &mut written, 0);
                        if !self.is_pure_against(from, &written, 0) {
                            self.spill_to_temp(from, pre);
                        }
                        if !self.is_pure_against(to, &written, 0) {
                            self.spill_to_temp(to, pre);
                        }
                        pre.extend(pre_s);
                    }
                }
            }
            ExprKind::When(w) => {
                if let Some(sub) = &mut w.subject {
                    self.hoist_expr_uncond(&mut sub.e, pre, depth + 1);
                }
                for arm in &mut w.arms {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    for c in &mut arm.conds {
                        match c {
                            WhenCond::Value(x) | WhenCond::In { range: x, .. } => {
                                self.wrap_conditional_assigns(x, depth + 1);
                            }
                            WhenCond::Null | WhenCond::Is { .. } => {}
                        }
                    }
                    self.hoist_kblock(&mut arm.body, depth + 1);
                }
                if let Some(el) = &mut w.else_ {
                    self.hoist_kblock(el, depth + 1);
                }
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                self.hoist_kblock(body, depth + 1);
                for c in catches {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.hoist_kblock(&mut c.body, depth + 1);
                }
                if let Some(f) = finally {
                    self.hoist_stmts(f, depth + 1);
                }
            }
            ExprKind::Run(b) => self.hoist_kblock(b, depth + 1),
            ExprKind::Remember { keys, calc } => {
                self.hoist_expr_slice(keys, pre, depth + 1);
                self.hoist_kblock(calc, depth + 1);
            }
            ExprKind::Lambda { body, .. } => match body {
                LambdaBody::Expr(x) => self.wrap_conditional_assigns(x, depth + 1),
                LambdaBody::Block(s) => self.hoist_stmts(s, depth + 1),
            },
            ExprKind::KLambda(kl) => self.hoist_kblock(&mut kl.body, depth + 1),
            ExprKind::MethodRef { qualifier, .. } => {
                if let dexrs_ast::JRefQualifier::Expr(x) = qualifier {
                    self.hoist_expr_uncond(x, pre, depth + 1);
                }
            }
            ExprKind::Lit(_)
            | ExprKind::Local(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ExternField { .. }
            | ExprKind::ClassLit(_)
            | ExprKind::MethodHandleConst(_)
            | ExprKind::MethodTypeConst(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext
            | ExprKind::BackingField => {}
        }
    }

    fn wrap_safe_call_inner(&mut self, call: &mut Expr, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        match &mut call.kind {
            ExprKind::Call { args, .. }
            | ExprKind::SynthCall { args, .. }
            | ExprKind::ExternCall { args, .. } => {
                for a in args {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.wrap_conditional_assigns(a, depth + 1);
                }
            }
            ExprKind::KCall(kc) => {
                for a in &mut kc.args {
                    if self.fuel.remaining() == 0 {
                        break;
                    }
                    self.wrap_conditional_assigns(&mut a.value, depth + 1);
                }
            }
            _ => self.wrap_conditional_assigns(call, depth + 1),
        }
    }

    fn hoist_pair(&mut self, a: &mut Expr, b: &mut Expr, pre: &mut Vec<Stmt>, depth: usize) {
        self.hoist_expr_uncond(a, pre, depth);
        let mut pre_b = Vec::new();
        self.hoist_expr_uncond(b, &mut pre_b, depth);
        if !pre_b.is_empty() {
            let mut written = BTreeSet::new();
            self.collect_written_in_stmts(&pre_b, &mut written, 0);
            if !self.is_pure_against(a, &written, 0) {
                self.spill_to_temp(a, pre);
            }
            pre.extend(pre_b);
        }
    }

    fn hoist_opt_then_slice(
        &mut self,
        first: Option<&mut Expr>,
        rest: &mut [Expr],
        pre: &mut Vec<Stmt>,
        depth: usize,
    ) {
        if let Some(f) = first {
            self.hoist_expr_uncond(f, pre, depth);
            let mut pre_rest = Vec::new();
            self.hoist_expr_slice(rest, &mut pre_rest, depth);
            if !pre_rest.is_empty() {
                let mut written = BTreeSet::new();
                self.collect_written_in_stmts(&pre_rest, &mut written, 0);
                if !self.is_pure_against(f, &written, 0) {
                    self.spill_to_temp(f, pre);
                }
                pre.extend(pre_rest);
            }
        } else {
            self.hoist_expr_slice(rest, pre, depth);
        }
    }

    /// Hoists unconditional assigns across `exprs` in O(N) time using one suffix `last_written`
    /// map instead of O(M^2) per-element scans.
    fn hoist_expr_slice(&mut self, exprs: &mut [Expr], pre: &mut Vec<Stmt>, depth: usize) {
        if exprs.is_empty() {
            return;
        }
        let mut per_pre: Vec<Vec<Stmt>> = Vec::with_capacity(exprs.len());
        let mut last_non_empty: Option<usize> = None;
        for (i, x) in exprs.iter_mut().enumerate() {
            if self.fuel.remaining() == 0 {
                per_pre.push(Vec::new());
                continue;
            }
            let mut p = Vec::new();
            self.hoist_expr_uncond(x, &mut p, depth);
            if !p.is_empty() {
                last_non_empty = Some(i);
            }
            per_pre.push(p);
        }
        let Some(last) = last_non_empty else {
            return;
        };
        let last_written = self.build_last_written(&per_pre, last);
        for (i, p) in per_pre.into_iter().take(last + 1).enumerate() {
            pre.extend(p);
            if i < last {
                if let Some(x) = exprs.get_mut(i) {
                    if !self.is_pure_against_after(x, &last_written, i, 0) {
                        self.spill_to_temp(x, pre);
                    }
                }
            }
        }
    }

    fn hoist_kcall(&mut self, kc: &mut dexrs_ast::KCall, pre: &mut Vec<Stmt>, depth: usize) {
        self.hoist_kargs(kc.recv.as_mut(), &mut kc.args, pre, depth);
    }

    /// Hoists a receiver evaluated first and then Kotlin arguments in order (a `KCall` or a
    /// `KNew`).
    fn hoist_kargs(
        &mut self,
        mut recv: Option<&mut Expr>,
        args: &mut [dexrs_ast::KArg],
        pre: &mut Vec<Stmt>,
        depth: usize,
    ) {
        if let Some(r) = recv.as_deref_mut() {
            self.hoist_expr_uncond(r, pre, depth);
        }
        let mut per_pre: Vec<Vec<Stmt>> = Vec::with_capacity(args.len());
        let mut last_non_empty: Option<usize> = None;
        for (i, a) in args.iter_mut().enumerate() {
            if self.fuel.remaining() == 0 {
                per_pre.push(Vec::new());
                continue;
            }
            let mut p = Vec::new();
            self.hoist_expr_uncond(&mut a.value, &mut p, depth);
            if !p.is_empty() {
                last_non_empty = Some(i);
            }
            per_pre.push(p);
        }
        let Some(last) = last_non_empty else {
            return;
        };
        let last_written = self.build_last_written(&per_pre, last);
        if let Some(r) = recv {
            // Receiver is evaluated before index 0, so any write at index >= 0 conflicts.
            if !self.is_pure_against_any(r, &last_written, 0) {
                self.spill_to_temp(r, pre);
            }
        }
        for (i, p) in per_pre.into_iter().take(last + 1).enumerate() {
            pre.extend(p);
            if i < last {
                if let Some(a) = args.get_mut(i) {
                    if !self.is_pure_against_after(&a.value, &last_written, i, 0) {
                        self.spill_to_temp(&mut a.value, pre);
                    }
                }
            }
        }
    }

    fn hoist_string_template(
        &mut self,
        parts: &mut [TemplatePart],
        pre: &mut Vec<Stmt>,
        depth: usize,
    ) {
        let mut per_pre: Vec<Vec<Stmt>> = Vec::with_capacity(parts.len());
        let mut last_non_empty: Option<usize> = None;
        for (i, part) in parts.iter_mut().enumerate() {
            if self.fuel.remaining() == 0 {
                per_pre.push(Vec::new());
                continue;
            }
            let mut p = Vec::new();
            if let TemplatePart::Expr(x) = part {
                self.hoist_expr_uncond(x, &mut p, depth);
            }
            if !p.is_empty() {
                last_non_empty = Some(i);
            }
            per_pre.push(p);
        }
        let Some(last) = last_non_empty else {
            return;
        };
        let last_written = self.build_last_written(&per_pre, last);
        for (i, p) in per_pre.into_iter().take(last + 1).enumerate() {
            pre.extend(p);
            if i < last {
                if let Some(TemplatePart::Expr(x)) = parts.get_mut(i) {
                    if !self.is_pure_against_after(x, &last_written, i, 0) {
                        self.spill_to_temp(x, pre);
                    }
                }
            }
        }
    }

    /// Maps each local written in `per_pre[0..=last]` to the largest index `j <= last` where it
    /// is written.
    fn build_last_written(
        &mut self,
        per_pre: &[Vec<Stmt>],
        last: usize,
    ) -> HashMap<LocalId, usize> {
        let mut last_written: HashMap<LocalId, usize> = HashMap::new();
        let mut tmp = BTreeSet::new();
        for (j, stmts) in per_pre.iter().take(last + 1).enumerate() {
            if stmts.is_empty() {
                continue;
            }
            tmp.clear();
            self.collect_written_in_stmts(stmts, &mut tmp, 0);
            for &l in &tmp {
                last_written.insert(l, j);
            }
        }
        last_written
    }

    /// Hoists a single `Assign` expression into `pre` and returns the expression reading its
    /// result.
    fn hoist_single_assign(&mut self, mut assign: Expr, pre: &mut Vec<Stmt>, depth: usize) -> Expr {
        let ty = assign.ty.clone();
        let prov = assign.prov;
        let ExprKind::Assign {
            ref mut target,
            op,
            ref mut value,
        } = assign.kind
        else {
            return assign;
        };
        self.hoist_expr_uncond(target, pre, depth + 1);
        let mut pre_val = Vec::new();
        self.hoist_expr_uncond(value, &mut pre_val, depth + 1);
        self.changed = true;

        if let ExprKind::Local(l) = target.kind {
            pre.extend(pre_val);
            pre.push(Stmt::Expr(assign));
            return local_expr(l, ty, prov);
        }

        // Non-local target (field, property or array element): per JLS §15.26.1, evaluate and
        // spill target subexpressions BEFORE hoisting/evaluating `value`.
        let mut written = BTreeSet::new();
        self.collect_written_in_stmts(&pre_val, &mut written, 0);
        self.collect_written_locals(value, &mut written, 0);
        self.spill_target_subexprs(target, &written, pre);
        pre.extend(pre_val);

        if op.is_none() {
            let tmp = self.fresh_val(ty.clone());
            let val_expr = std::mem::replace(value, Box::new(local_expr(tmp, ty.clone(), prov)));
            pre.push(Stmt::Declare {
                local: tmp,
                init: Some(*val_expr),
            });
            pre.push(Stmt::Expr(assign));
            return local_expr(tmp, ty, prov);
        }
        // Compound assignment on a non-local target: target subexpressions are already spilled
        // above, so reading the target after the assignment is safe.
        let read = (**target).clone();
        pre.push(Stmt::Expr(assign));
        read
    }

    /// Wraps any unconditional `Assign` expressions inside a conditional expression `e` in
    /// `run { ... }` without hoisting them out of `e` (`verify-exact.md` M5).
    fn wrap_conditional_assigns(&mut self, e: &mut Expr, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        let mut pre = Vec::new();
        self.hoist_expr_uncond(e, &mut pre, depth + 1);
        if !pre.is_empty() {
            let ty = e.ty.clone();
            let prov = e.prov;
            let inner = std::mem::replace(e, null_dummy());
            *e = Expr {
                kind: ExprKind::Run(Box::new(KBlock {
                    stmts: pre,
                    value: Some(Box::new(inner)),
                })),
                ty,
                prov,
            };
            self.changed = true;
        }
    }

    fn collect_written_in_stmts(
        &mut self,
        stmts: &[Stmt],
        out: &mut BTreeSet<LocalId>,
        depth: usize,
    ) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        for s in stmts {
            if !self.step() {
                return;
            }
            s.for_each_expr(|e| self.collect_written_locals(e, out, depth + 1));
            for list in s.child_lists() {
                self.collect_written_in_stmts(list, out, depth + 1);
            }
        }
    }

    /// Collects locals written by any `Assign` or increment/decrement inside `e`.
    fn collect_written_locals(&mut self, e: &Expr, out: &mut BTreeSet<LocalId>, depth: usize) {
        if depth > HOIST_DEPTH || !self.step() {
            return;
        }
        match &e.kind {
            ExprKind::Assign { target, value, .. } => {
                if let ExprKind::Local(l) = target.kind {
                    out.insert(l);
                }
                self.collect_written_locals(target, out, depth + 1);
                self.collect_written_locals(value, out, depth + 1);
            }
            ExprKind::Unary { op, e: x } => {
                if op.is_increment() {
                    if let ExprKind::Local(l) = x.kind {
                        out.insert(l);
                    }
                }
                self.collect_written_locals(x, out, depth + 1);
            }
            _ => e.for_each_child(|c| self.collect_written_locals(c, out, depth + 1)),
        }
    }

    /// Whether `e` has no side effects and reads no local in `written`.
    fn is_pure_against(&mut self, e: &Expr, written: &BTreeSet<LocalId>, depth: usize) -> bool {
        if depth > HOIST_DEPTH || !self.step() {
            return false;
        }
        match &e.kind {
            ExprKind::Lit(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ClassLit(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext => true,
            ExprKind::Local(l) => !written.contains(l),
            ExprKind::Unary { op, e: x } if !op.is_increment() => {
                self.is_pure_against(x, written, depth + 1)
            }
            ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::Div | JBinOp::Rem) => {
                self.is_pure_against(l, written, depth + 1)
                    && self.is_pure_against(r, written, depth + 1)
            }
            _ => false,
        }
    }

    /// Whether `e` is pure and reads no local written strictly after index `idx`.
    fn is_pure_against_after(
        &mut self,
        e: &Expr,
        last_written: &HashMap<LocalId, usize>,
        idx: usize,
        depth: usize,
    ) -> bool {
        if depth > HOIST_DEPTH || !self.step() {
            return false;
        }
        match &e.kind {
            ExprKind::Lit(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ClassLit(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext => true,
            ExprKind::Local(l) => last_written.get(l).is_none_or(|&j| j <= idx),
            ExprKind::Unary { op, e: x } if !op.is_increment() => {
                self.is_pure_against_after(x, last_written, idx, depth + 1)
            }
            ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::Div | JBinOp::Rem) => {
                self.is_pure_against_after(l, last_written, idx, depth + 1)
                    && self.is_pure_against_after(r, last_written, idx, depth + 1)
            }
            _ => false,
        }
    }

    /// Whether `e` is pure and reads no local present in `last_written`.
    fn is_pure_against_any(
        &mut self,
        e: &Expr,
        last_written: &HashMap<LocalId, usize>,
        depth: usize,
    ) -> bool {
        if depth > HOIST_DEPTH || !self.step() {
            return false;
        }
        match &e.kind {
            ExprKind::Lit(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ClassLit(_)
            | ExprKind::ObjectRef(_)
            | ExprKind::CoroutineContext => true,
            ExprKind::Local(l) => !last_written.contains_key(l),
            ExprKind::Unary { op, e: x } if !op.is_increment() => {
                self.is_pure_against_any(x, last_written, depth + 1)
            }
            ExprKind::Binary { op, l, r } if !matches!(op, JBinOp::Div | JBinOp::Rem) => {
                self.is_pure_against_any(l, last_written, depth + 1)
                    && self.is_pure_against_any(r, last_written, depth + 1)
            }
            _ => false,
        }
    }
}

/// Negates a boolean condition cleanly (`a != b` -> `a == b`, `!x` -> `x`, else `!cond`).
fn negate_cond(cond: Expr) -> Expr {
    let prov = cond.prov;
    match cond.kind {
        ExprKind::Unary { op: JUnOp::Not, e } => *e,
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => Expr {
            kind: ExprKind::Binary {
                op: JBinOp::Eq,
                l,
                r,
            },
            ty: JType::Prim(Prim::Boolean),
            prov,
        },
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => Expr {
            kind: ExprKind::Binary {
                op: JBinOp::Ne,
                l,
                r,
            },
            ty: JType::Prim(Prim::Boolean),
            prov,
        },
        _ => Expr {
            kind: ExprKind::Unary {
                op: JUnOp::Not,
                e: Box::new(cond),
            },
            ty: JType::Prim(Prim::Boolean),
            prov,
        },
    }
}
