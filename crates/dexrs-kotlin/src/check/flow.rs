//! Smart-cast flow environment and stability analysis (`docs/KOTLIN.md` §4.13).
//!
//! A local is smart-cast after a null test (`x != null`, `if (x == null) return`, `x ?: return`,
//! `x!!`) or a type test (`x is T`, `x instanceof T`) only when it is stable in Kotlin's sense:
//! not assigned between the test and the use, and not assigned inside any lambda.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ElvisDefault, Expr, ExprKind, JBinOp, KBlock, LabelId, LambdaBody, Literal, LocalId, Stmt,
    TemplatePart, WhenCond,
};
use dexrs_model::Subtype;

use super::kty::{KTy, Null, jtype_id, of_jtype};
use super::typing::Cx;

/// Maximum nesting depth of flow walks (sized for a 2 MiB debug stack).
const FLOW_DEPTH: usize = dexrs_ast::MAX_DEPTH;

/// A smart-cast fact known about a stable local at a program point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fact {
    /// The local is known not to be `null`.
    NotNull,
    /// The local is known to hold a value of this narrowed Kotlin type (from `is T`).
    Narrow(KTy),
}

fn is_kty_subtype(cx: &Cx<'_, '_>, sub: &KTy, sup: &KTy) -> Subtype {
    if !sub.sure || !sup.sure {
        return Subtype::Unknown;
    }
    if sub.ty == sup.ty {
        return Subtype::Yes;
    }
    let (Some(a), Some(b)) = (
        jtype_id(cx.program(), &cx.known, &sub.ty, true),
        jtype_id(cx.program(), &cx.known, &sup.ty, true),
    ) else {
        return Subtype::Unknown;
    };
    cx.program().is_subtype(a, b)
}

/// Combines a base/existing Kotlin type `base` with a newly observed `is k` check without
/// widening `base` or dropping an unrelated bound (e.g. `if (s is CharSequence)` on `s: String`
/// keeps `String`; `if (x is A && x is B)` keeps an intersection/unknown non-null type).
fn narrow_combine(cx: &Cx<'_, '_>, base: &KTy, k: &KTy) -> KTy {
    let null = if base.null == Null::NotNull || k.null == Null::NotNull {
        Null::NotNull
    } else {
        k.null
    };
    if !base.sure {
        return k.clone().with_null(null);
    }
    if !k.sure {
        return KTy::unknown(k.ty.clone()).with_null(null);
    }
    if base.ty == k.ty {
        return base.clone().with_null(null);
    }
    if is_kty_subtype(cx, base, k) == Subtype::Yes {
        return base.clone().with_null(null);
    }
    if is_kty_subtype(cx, k, base) == Subtype::Yes {
        return k.clone().with_null(null);
    }
    KTy::unknown(k.ty.clone()).with_null(null)
}

impl Fact {
    /// Applies this fact to a local's declared Kotlin type.
    pub(crate) fn apply(&self, base: KTy, cx: &Cx<'_, '_>) -> KTy {
        match self {
            Self::NotNull => base.with_null(Null::NotNull),
            Self::Narrow(k) => narrow_combine(cx, &base, k),
        }
    }
}

/// The smart-cast facts active at a point in a body, with a monotonic version for memo keys.
#[derive(Clone, Debug, Default)]
pub(crate) struct Env {
    facts: BTreeMap<LocalId, Fact>,
    version: u32,
}

impl Env {
    /// An environment with no smart-cast facts.
    pub(crate) fn empty() -> Self {
        Self::default()
    }

    /// The version key used in expression-type memoisation.
    pub(crate) const fn version(&self) -> u32 {
        self.version
    }

    /// The active smart-cast fact for `local`, if any.
    pub(crate) fn fact(&self, local: LocalId) -> Option<&Fact> {
        self.facts.get(&local)
    }

    /// A derived environment with `added` merged in.
    pub(crate) fn with(&self, added: &[(LocalId, Fact)], cx: &Cx<'_, '_>) -> Self {
        if added.is_empty() {
            return self.clone();
        }
        let mut next = self.clone();
        let mut changed = false;
        for (l, f) in added {
            match (next.facts.get(l).cloned(), f) {
                (None, _) | (Some(Fact::NotNull), Fact::Narrow(_)) => {
                    next.facts.insert(*l, f.clone());
                    changed = true;
                }
                (Some(Fact::Narrow(a)), Fact::Narrow(b)) => {
                    let combined = narrow_combine(cx, &a, b);
                    if combined != a {
                        next.facts.insert(*l, Fact::Narrow(combined));
                        changed = true;
                    }
                }
                (Some(Fact::Narrow(a)), Fact::NotNull) if a.null != Null::NotNull => {
                    next.facts
                        .insert(*l, Fact::Narrow(a.with_null(Null::NotNull)));
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            next.version = cx.next_env_version();
        }
        next
    }

    /// Adds a single fact in place.
    pub(crate) fn add(&mut self, local: LocalId, fact: Fact, cx: &Cx<'_, '_>) {
        *self = self.with(&[(local, fact)], cx);
    }

    /// Drops any smart-cast fact for `local` (after an assignment to it).
    pub(crate) fn kill(&mut self, local: LocalId, cx: &Cx<'_, '_>) {
        if self.facts.remove(&local).is_some() {
            self.version = cx.next_env_version();
        }
    }

    /// Drops smart-cast facts for every local in `locals`.
    pub(crate) fn kill_all(&mut self, locals: &BTreeSet<LocalId>, cx: &Cx<'_, '_>) {
        let mut changed = false;
        for l in locals {
            if self.facts.remove(l).is_some() {
                changed = true;
            }
        }
        if changed {
            self.version = cx.next_env_version();
        }
    }

    /// Keeps, of the locals `assigned` in the branches of an `if`, those not `null` at the end
    /// of every branch that completes (`ends`): kotlinc merges the branches' smart casts, so
    /// `if (x == null) { x = T() }; f(x)` compiles.
    pub(crate) fn keep_non_null(
        &mut self,
        assigned: &BTreeSet<LocalId>,
        ends: &[&Self],
        cx: &Cx<'_, '_>,
    ) {
        for &l in assigned {
            let non_null = ends.iter().all(|e| match e.fact(l) {
                Some(Fact::NotNull) => true,
                Some(Fact::Narrow(k)) => k.null == Null::NotNull,
                None => false,
            });
            if non_null {
                self.add(l, Fact::NotNull, cx);
            }
        }
    }

    /// Drops smart-cast facts for any local mutated anywhere in the enclosing body (used when
    /// entering a non-inline lambda body, matching kotlinc's capturing-closure rule).
    pub(crate) fn without_mutated(&self, cx: &Cx<'_, '_>) -> Self {
        if self.facts.is_empty() {
            return self.clone();
        }
        let mut next = self.clone();
        let before = next.facts.len();
        next.facts.retain(|l, _| !cx.is_mutated_anywhere(*l));
        if next.facts.len() != before {
            next.version = cx.next_env_version();
        }
        next
    }
}

/// Pairs of smart-cast facts for the true and false branches of a condition.
pub(crate) type FactPair = (Vec<(LocalId, Fact)>, Vec<(LocalId, Fact)>);

/// The smart-cast facts that hold when `cond` evaluates to `true` (first) or `false` (second).
pub(crate) fn facts_of(cond: &Expr, cx: &Cx<'_, '_>) -> FactPair {
    facts_of_at(cond, cx, 0)
}

fn facts_of_at(cond: &Expr, cx: &Cx<'_, '_>, depth: usize) -> FactPair {
    if depth > FLOW_DEPTH {
        return (Vec::new(), Vec::new());
    }
    match &cond.kind {
        ExprKind::Binary {
            op: JBinOp::Ne,
            l,
            r,
        } => match null_cmp_local(l, r) {
            Some(local) if cx.is_stable(local) => (vec![(local, Fact::NotNull)], Vec::new()),
            _ => (Vec::new(), Vec::new()),
        },
        ExprKind::Binary {
            op: JBinOp::Eq,
            l,
            r,
        } => match null_cmp_local(l, r) {
            Some(local) if cx.is_stable(local) => (Vec::new(), vec![(local, Fact::NotNull)]),
            _ => (Vec::new(), Vec::new()),
        },
        ExprKind::InstanceOf { e, ty } => {
            if let ExprKind::Local(local) = e.kind {
                if cx.is_stable(local) {
                    let narrowed = of_jtype(&cx.known, ty, Null::NotNull);
                    return (vec![(local, Fact::Narrow(narrowed))], Vec::new());
                }
            }
            (Vec::new(), Vec::new())
        }
        ExprKind::Unary {
            op: dexrs_ast::JUnOp::Not,
            e,
        } => {
            let (yes, no) = facts_of_at(e, cx, depth + 1);
            (no, yes)
        }
        ExprKind::Binary {
            op: JBinOp::CondAnd,
            l,
            r,
        } => {
            let (mut ly, _) = facts_of_at(l, cx, depth + 1);
            let (ry, _) = facts_of_at(r, cx, depth + 1);
            ly.extend(ry);
            (ly, Vec::new())
        }
        ExprKind::Binary {
            op: JBinOp::CondOr,
            l,
            r,
        } => {
            let (_, mut ln) = facts_of_at(l, cx, depth + 1);
            let (_, rn) = facts_of_at(r, cx, depth + 1);
            ln.extend(rn);
            (Vec::new(), ln)
        }
        _ => (Vec::new(), Vec::new()),
    }
}

/// If `l` and `r` compare a local against `null`, returns that local.
fn null_cmp_local(l: &Expr, r: &Expr) -> Option<LocalId> {
    match (&l.kind, &r.kind) {
        (ExprKind::Local(id), ExprKind::Lit(Literal::Null))
        | (ExprKind::Lit(Literal::Null), ExprKind::Local(id)) => Some(*id),
        _ => None,
    }
}

/// Whether `stmts` can complete normally (conservative: returns `false` only when control
/// definitely leaves through `return`, `throw`, `break` or `continue`).
pub(crate) fn stmts_can_complete_normally(stmts: &[Stmt], cx: &Cx<'_, '_>) -> bool {
    stmts_complete_at(stmts, 0, cx)
}

/// Whether `e` definitely diverges (e.g. `run { ...; return }`).
pub(crate) fn expr_diverges(e: &Expr, cx: &Cx<'_, '_>) -> bool {
    expr_always_diverges(e, 0, cx)
}

/// Whether `stmt` contains a `break@label` targeting `label` (making a `Stmt::Labeled` able
/// to complete normally even if its body otherwise diverges).
pub(crate) fn stmt_contains_break_to(stmt: &Stmt, label: LabelId, cx: &Cx<'_, '_>) -> bool {
    stmts_contain_break_to(std::slice::from_ref(stmt), label, 0, cx)
}

fn stmts_complete_at(stmts: &[Stmt], depth: usize, cx: &Cx<'_, '_>) -> bool {
    if depth > FLOW_DEPTH || !cx.step() {
        return true;
    }
    for s in stmts {
        if !cx.step() {
            return true;
        }
        match s {
            Stmt::Return(_) | Stmt::Throw(_) | Stmt::Break(_) | Stmt::Continue(_) => {
                return false;
            }
            Stmt::If { then, else_, .. }
                if !else_.is_empty()
                    && !stmts_complete_at(then, depth + 1, cx)
                    && !stmts_complete_at(else_, depth + 1, cx) =>
            {
                return false;
            }
            Stmt::Nested(inner) if !stmts_complete_at(inner, depth + 1, cx) => return false,
            Stmt::Labeled { label, stmt } => {
                let slice = std::slice::from_ref(&**stmt);
                if !stmts_contain_break_to(slice, *label, depth + 1, cx)
                    && !stmts_complete_at(slice, depth + 1, cx)
                {
                    return false;
                }
            }
            Stmt::Expr(e) if expr_always_diverges(e, depth + 1, cx) => return false,
            _ => {}
        }
    }
    true
}

/// Whether `e` definitely diverges (for example `run { return }`).
fn expr_always_diverges(e: &Expr, depth: usize, cx: &Cx<'_, '_>) -> bool {
    if depth > FLOW_DEPTH || !cx.step() {
        return false;
    }
    match &e.kind {
        ExprKind::Run(b) => !stmts_complete_at(&b.stmts, depth + 1, cx),
        _ => false,
    }
}

fn stmts_contain_break_to(stmts: &[Stmt], label: LabelId, depth: usize, cx: &Cx<'_, '_>) -> bool {
    if depth > FLOW_DEPTH || !cx.step() {
        return true;
    }
    for s in stmts {
        if !cx.step() {
            return true;
        }
        if matches!(s, Stmt::Break(Some(l)) if *l == label) {
            return true;
        }
        let mut found = false;
        s.for_each_expr(|e| {
            if !found && expr_contains_break_to(e, label, depth + 1, cx) {
                found = true;
            }
        });
        if found {
            return true;
        }
        for list in s.child_lists() {
            if stmts_contain_break_to(list, label, depth + 1, cx) {
                return true;
            }
        }
    }
    false
}

fn expr_contains_break_to(e: &Expr, label: LabelId, depth: usize, cx: &Cx<'_, '_>) -> bool {
    if depth > FLOW_DEPTH || !cx.step() {
        return true;
    }
    match &e.kind {
        ExprKind::Elvis { value, default } => {
            if matches!(&**default, ElvisDefault::Break(Some(l)) if *l == label) {
                return true;
            }
            if expr_contains_break_to(value, label, depth + 1, cx) {
                return true;
            }
            match &**default {
                ElvisDefault::Expr(x) | ElvisDefault::Throw(x) | ElvisDefault::Return(Some(x)) => {
                    expr_contains_break_to(x, label, depth + 1, cx)
                }
                _ => false,
            }
        }
        ExprKind::Lambda { .. } | ExprKind::KLambda(_) => false,
        _ => {
            let mut found = false;
            visit_expr_children_and_blocks(e, &mut |child| {
                if found {
                    return;
                }
                match child {
                    Child::Expr(x) => {
                        if expr_contains_break_to(x, label, depth + 1, cx) {
                            found = true;
                        }
                    }
                    Child::Block(b) => {
                        if stmts_contain_break_to(&b.stmts, label, depth + 1, cx)
                            || b.value
                                .as_deref()
                                .is_some_and(|v| expr_contains_break_to(v, label, depth + 1, cx))
                        {
                            found = true;
                        }
                    }
                    Child::Stmts(s) => {
                        if stmts_contain_break_to(s, label, depth + 1, cx) {
                            found = true;
                        }
                    }
                }
            });
            found
        }
    }
}

/// Per-local assignment facts collected in one pass over a method body (`docs/KOTLIN.md` §4.13).
#[derive(Clone, Debug, Default)]
pub(crate) struct BodyStability {
    /// Whether local `i` is assigned anywhere inside a lambda (never smart-castable).
    pub(crate) lambda_assigned: Vec<bool>,
    /// Whether local `i` is reassigned anywhere in the body (cannot be smart-cast inside
    /// non-inline lambdas).
    pub(crate) any_assigned: Vec<bool>,
}

/// Collects per-local assignment facts across `stmts` in one fuel-charged pass.
pub(crate) fn collect_body_stability(
    stmts: &[Stmt],
    local_count: usize,
    step: &mut impl FnMut() -> bool,
) -> BodyStability {
    let mut stab = BodyStability {
        lambda_assigned: vec![false; local_count],
        any_assigned: vec![false; local_count],
    };
    scan_stmts_stab(stmts, false, &mut stab, 0, step);
    stab
}

fn mark_flag(flags: &mut [bool], l: LocalId) {
    if let Some(slot) = flags.get_mut(l.index()) {
        *slot = true;
    }
}

fn scan_stmts_stab(
    stmts: &[Stmt],
    in_lambda: bool,
    stab: &mut BodyStability,
    depth: usize,
    step: &mut impl FnMut() -> bool,
) {
    if depth > FLOW_DEPTH || !step() {
        return;
    }
    for s in stmts {
        if !step() {
            return;
        }
        s.for_each_expr(|e| scan_expr_stab(e, in_lambda, stab, depth + 1, step));
        for list in s.child_lists() {
            scan_stmts_stab(list, in_lambda, stab, depth + 1, step);
        }
    }
}

fn scan_kblock_stab(
    block: &KBlock,
    in_lambda: bool,
    stab: &mut BodyStability,
    depth: usize,
    step: &mut impl FnMut() -> bool,
) {
    if depth > FLOW_DEPTH || !step() {
        return;
    }
    scan_stmts_stab(&block.stmts, in_lambda, stab, depth + 1, step);
    if let Some(v) = &block.value {
        scan_expr_stab(v, in_lambda, stab, depth + 1, step);
    }
}

fn scan_expr_stab(
    e: &Expr,
    in_lambda: bool,
    stab: &mut BodyStability,
    depth: usize,
    step: &mut impl FnMut() -> bool,
) {
    if depth > FLOW_DEPTH || !step() {
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, value, .. } => {
            if let ExprKind::Local(l) = target.kind {
                mark_flag(&mut stab.any_assigned, l);
                if in_lambda {
                    mark_flag(&mut stab.lambda_assigned, l);
                }
            }
            scan_expr_stab(target, in_lambda, stab, depth + 1, step);
            scan_expr_stab(value, in_lambda, stab, depth + 1, step);
        }
        ExprKind::Unary { op, e: x } => {
            if op.is_increment() {
                if let ExprKind::Local(l) = x.kind {
                    mark_flag(&mut stab.any_assigned, l);
                    if in_lambda {
                        mark_flag(&mut stab.lambda_assigned, l);
                    }
                }
            }
            scan_expr_stab(x, in_lambda, stab, depth + 1, step);
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(x) => scan_expr_stab(x, true, stab, depth + 1, step),
            LambdaBody::Block(stmts) => scan_stmts_stab(stmts, true, stab, depth + 1, step),
        },
        ExprKind::KLambda(kl) => scan_kblock_stab(&kl.body, true, stab, depth + 1, step),
        _ => {
            visit_expr_children_and_blocks(e, &mut |child| match child {
                Child::Expr(x) => scan_expr_stab(x, in_lambda, stab, depth + 1, step),
                Child::Block(b) => scan_kblock_stab(b, in_lambda, stab, depth + 1, step),
                Child::Stmts(s) => scan_stmts_stab(s, in_lambda, stab, depth + 1, step),
            });
        }
    }
}

/// Collects every local assigned anywhere inside `stmts`, charging `cx`.
pub(crate) fn collect_assigned_in_stmts(
    stmts: &[Stmt],
    out: &mut BTreeSet<LocalId>,
    cx: &Cx<'_, '_>,
) {
    assigned_stmts_at(stmts, out, 0, cx);
}

/// Collects every local assigned anywhere inside `expr`, charging `cx`.
pub(crate) fn collect_assigned_in_expr(expr: &Expr, out: &mut BTreeSet<LocalId>, cx: &Cx<'_, '_>) {
    assigned_expr_at(expr, out, 0, cx);
}

fn assigned_stmts_at(stmts: &[Stmt], out: &mut BTreeSet<LocalId>, depth: usize, cx: &Cx<'_, '_>) {
    if depth > FLOW_DEPTH || !cx.step() {
        return;
    }
    for s in stmts {
        if !cx.step() {
            return;
        }
        s.for_each_expr(|e| assigned_expr_at(e, out, depth + 1, cx));
        for list in s.child_lists() {
            assigned_stmts_at(list, out, depth + 1, cx);
        }
    }
}

fn assigned_kblock_at(block: &KBlock, out: &mut BTreeSet<LocalId>, depth: usize, cx: &Cx<'_, '_>) {
    if depth > FLOW_DEPTH || !cx.step() {
        return;
    }
    assigned_stmts_at(&block.stmts, out, depth + 1, cx);
    if let Some(v) = &block.value {
        assigned_expr_at(v, out, depth + 1, cx);
    }
}

fn assigned_expr_at(e: &Expr, out: &mut BTreeSet<LocalId>, depth: usize, cx: &Cx<'_, '_>) {
    if depth > FLOW_DEPTH || !cx.step() {
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, value, .. } => {
            if let ExprKind::Local(l) = target.kind {
                out.insert(l);
            }
            assigned_expr_at(target, out, depth + 1, cx);
            assigned_expr_at(value, out, depth + 1, cx);
        }
        ExprKind::Unary { op, e: x } => {
            if op.is_increment() {
                if let ExprKind::Local(l) = x.kind {
                    out.insert(l);
                }
            }
            assigned_expr_at(x, out, depth + 1, cx);
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(x) => assigned_expr_at(x, out, depth + 1, cx),
            LambdaBody::Block(stmts) => assigned_stmts_at(stmts, out, depth + 1, cx),
        },
        ExprKind::KLambda(kl) => assigned_kblock_at(&kl.body, out, depth + 1, cx),
        _ => {
            visit_expr_children_and_blocks(e, &mut |child| match child {
                Child::Expr(x) => assigned_expr_at(x, out, depth + 1, cx),
                Child::Block(b) => assigned_kblock_at(b, out, depth + 1, cx),
                Child::Stmts(s) => assigned_stmts_at(s, out, depth + 1, cx),
            });
        }
    }
}

/// One direct child of an expression: sub-expression, [`KBlock`] or statement list.
pub(crate) enum Child<'a> {
    Expr(&'a Expr),
    Block(&'a KBlock),
    Stmts(&'a [Stmt]),
}

/// Visits direct sub-expressions, [`KBlock`]s and statement lists of `e`.
pub(crate) fn visit_expr_children_and_blocks<'a>(e: &'a Expr, f: &mut impl FnMut(Child<'a>)) {
    match &e.kind {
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
        ExprKind::Field { obj, .. }
        | ExprKind::PropertyRead { recv: obj, .. }
        | ExprKind::CallableRef { recv: obj, .. } => {
            if let Some(o) = obj {
                f(Child::Expr(o));
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            f(Child::Expr(arr));
            f(Child::Expr(idx));
        }
        ExprKind::ArrayLength(x)
        | ExprKind::Unary { e: x, .. }
        | ExprKind::Cast { e: x, .. }
        | ExprKind::InstanceOf { e: x, .. }
        | ExprKind::NotNull(x)
        | ExprKind::SafeCast { e: x, .. }
        | ExprKind::NotNullCast { e: x, .. }
        | ExprKind::LocalDelegate(x)
        | ExprKind::Spread(x)
        | ExprKind::ComposeConsume { local: x, .. } => f(Child::Expr(x)),
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                f(Child::Expr(r));
            }
            for a in args {
                f(Child::Expr(a));
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                f(Child::Expr(o));
            }
            for a in args {
                f(Child::Expr(a));
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                f(Child::Expr(d));
            }
            if let Some(elems) = init {
                for x in elems {
                    f(Child::Expr(x));
                }
            }
        }
        ExprKind::ArrayLit(elems) | ExprKind::CallSite { args: elems, .. } => {
            for x in elems {
                f(Child::Expr(x));
            }
        }
        ExprKind::Binary { l, r, .. } | ExprKind::StructEq { l, r, .. } => {
            f(Child::Expr(l));
            f(Child::Expr(r));
        }
        ExprKind::Assign { target, value, .. } => {
            f(Child::Expr(target));
            f(Child::Expr(value));
        }
        ExprKind::Cond { c, t, e: el } => {
            f(Child::Expr(c));
            f(Child::Expr(t));
            f(Child::Expr(el));
        }
        ExprKind::MethodRef { qualifier, .. } => {
            if let dexrs_ast::JRefQualifier::Expr(x) = qualifier {
                f(Child::Expr(x));
            }
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(x) => f(Child::Expr(x)),
            LambdaBody::Block(s) => f(Child::Stmts(s)),
        },
        ExprKind::SafeCall { recv, call } => {
            f(Child::Expr(recv));
            f(Child::Expr(call));
        }
        ExprKind::Elvis { value, default } => {
            f(Child::Expr(value));
            match &**default {
                ElvisDefault::Expr(x) | ElvisDefault::Throw(x) | ElvisDefault::Return(Some(x)) => {
                    f(Child::Expr(x));
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(x) = p {
                    f(Child::Expr(x));
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(sub) = &w.subject {
                f(Child::Expr(&sub.e));
            }
            for arm in &w.arms {
                for c in &arm.conds {
                    match c {
                        WhenCond::Value(x) | WhenCond::In { range: x, .. } => f(Child::Expr(x)),
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                f(Child::Block(&arm.body));
            }
            if let Some(el) = &w.else_ {
                f(Child::Block(el));
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            f(Child::Expr(cond));
            f(Child::Block(then));
            f(Child::Block(else_));
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            f(Child::Block(body));
            for c in catches {
                f(Child::Block(&c.body));
            }
            if let Some(fin) = finally {
                f(Child::Stmts(fin));
            }
        }
        ExprKind::Run(b) => f(Child::Block(b)),
        ExprKind::Range { from, to, step, .. } => {
            f(Child::Expr(from));
            f(Child::Expr(to));
            if let Some(s) = step {
                f(Child::Expr(s));
            }
        }
        ExprKind::In { e: x, range, .. } => {
            f(Child::Expr(x));
            f(Child::Expr(range));
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &kc.recv {
                f(Child::Expr(r));
            }
            for a in &kc.args {
                f(Child::Expr(&a.value));
            }
        }
        ExprKind::KLambda(kl) => f(Child::Block(&kl.body)),
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                f(Child::Expr(k));
            }
            f(Child::Block(calc));
        }
        ExprKind::IsInitialized { recv, .. } => {
            if let Some(r) = recv {
                f(Child::Expr(r));
            }
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &n.outer {
                f(Child::Expr(o));
            }
            for a in &n.args {
                f(Child::Expr(&a.value));
            }
        }
    }
}
