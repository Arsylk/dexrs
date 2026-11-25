//! `docs/KOTLIN.md` §4.14, Expression forms:
//! - `if expression` (`if (c) a else b` as a value)
//! - `when expression` (`val v = when (..) { .. }`)
//! - `try expression` (`val v = try { .. a } catch (e: E) { .. b }`)
//! - `is` (`!(x is T)` -> `x !is T`, boolean simplifications on `is`)
//! - `range check` (`x >= a && x <= b` -> `x in a..b`, `until`, `!in`, refusing float/double)
//! - `counted loop` (`for (i in a..b)`, `for (i in a..<b)`, `downTo`, `step`)

use dexrs_ast::{
    Expr, ExprKind, JBinOp, JType, JUnOp, KBlock, KCatch, KLog, LabelId, LambdaBody, Literal,
    LocalId, MemberAst, RangeKind, Stmt, UnitAst, WhenArm, WhenCond, WhenExpr,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{Fuel, InvokeTarget};
use dexrs_model::{MethodId, Prim, Symbols};

use crate::pass::{KotlinRow, RowScope};

struct IfExpressionPass;
struct WhenExpressionPass;
struct TryExpressionPass;
struct IsPass;
struct RangeCheckPass;
struct CountedLoopPass;

static IF_EXPRESSION: IfExpressionPass = IfExpressionPass;
static WHEN_EXPRESSION: WhenExpressionPass = WhenExpressionPass;
static TRY_EXPRESSION: TryExpressionPass = TryExpressionPass;
static IS: IsPass = IsPass;
static RANGE_CHECK: RangeCheckPass = RangeCheckPass;
static COUNTED_LOOP: CountedLoopPass = CountedLoopPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.14's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&IF_EXPRESSION, RowScope::Body, "4.14"),
    KotlinRow::late(&WHEN_EXPRESSION, RowScope::Body, "4.14"),
    KotlinRow::late(&TRY_EXPRESSION, RowScope::Body, "4.14"),
    KotlinRow::late(&IS, RowScope::Body, "4.14"),
    KotlinRow::late(&RANGE_CHECK, RowScope::Body, "4.14"),
    KotlinRow::late(&COUNTED_LOOP, RowScope::Body, "4.14"),
];

const MAX_WALK: usize = walk::WALK_DEPTH;

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, k)| !(*p == pass && matches!(k, KLog::Refused(_))));
}

fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

pub(super) fn type_desc(symbols: &Symbols, ty: dexrs_model::TypeId) -> Option<&str> {
    symbols
        .get_type_string(ty)
        .and_then(|s| symbols.get_string(s))
}

/// Calls `f` on each direct expression held by statement `s`, mutably, in source order
/// (recursing through `Stmt::Labeled`, bounded by `MAX_WALK`).
pub(super) fn stmt_for_each_expr_mut(s: &mut Stmt, mut f: impl FnMut(&mut Expr)) {
    fn inner(s: &mut Stmt, f: &mut dyn FnMut(&mut Expr), depth: usize) {
        if depth >= MAX_WALK {
            return;
        }
        match s {
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => f(e),
            Stmt::Assert { cond, message } => {
                f(cond);
                if let Some(m) = message {
                    f(m);
                }
            }
            Stmt::Declare { init, .. } | Stmt::Return(init) => {
                if let Some(e) = init {
                    f(e);
                }
            }
            Stmt::If { cond, .. } | Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => {
                f(cond);
            }
            Stmt::For { cond, update, .. } => {
                if let Some(c) = cond {
                    f(c);
                }
                for u in update {
                    f(u);
                }
            }
            Stmt::ForEach { iter, .. } | Stmt::ForIn { range: iter, .. } => f(iter),
            Stmt::ComposeKey { keys, .. } => {
                for k in keys {
                    f(k);
                }
            }
            Stmt::Switch { subject, .. } => f(subject),
            Stmt::Try { resources, .. } => {
                for r in resources {
                    if let Some(e) = &mut r.init {
                        f(e);
                    }
                }
            }
            Stmt::Synchronized { lock, .. } => f(lock),
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    f(o);
                }
                for a in args {
                    f(a);
                }
            }
            Stmt::Labeled { stmt, .. } => inner(stmt, f, depth + 1),
            Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Nested(_)
            | Stmt::Comment(_) => {}
        }
    }
    inner(s, &mut f, 0);
}

/// Calls `f` on every direct mutable `Vec<Stmt>` child list of `s` (recursing through
/// `Stmt::Labeled`, bounded by `MAX_WALK`).
pub(super) fn stmt_for_each_child_list_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Vec<Stmt>)) {
    fn inner(s: &mut Stmt, f: &mut dyn FnMut(&mut Vec<Stmt>), depth: usize) {
        if depth >= MAX_WALK {
            return;
        }
        match s {
            Stmt::If { then, else_, .. } => {
                f(then);
                f(else_);
            }
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::Synchronized { body, .. }
            | Stmt::ForIn { body, .. }
            | Stmt::ComposeKey { body, .. }
            | Stmt::Nested(body) => f(body),
            Stmt::For { init, body, .. } => {
                f(init);
                f(body);
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    f(&mut c.body);
                }
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                f(body);
                for c in catches {
                    f(&mut c.body);
                }
                if let Some(fin) = finally {
                    f(fin);
                }
            }
            Stmt::Labeled { stmt, .. } => inner(stmt, f, depth + 1),
            Stmt::Expr(_)
            | Stmt::Declare { .. }
            | Stmt::CtorCall { .. }
            | Stmt::LocalClass(_)
            | Stmt::Return(_)
            | Stmt::Throw(_)
            | Stmt::Assert { .. }
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_)
            | Stmt::Monitor { .. } => {}
        }
    }
    inner(s, f, 0);
}

/// Read/write counts for a local across an AST slice or expression, with truncation status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LocalRw {
    pub(super) reads: usize,
    pub(super) writes: usize,
    pub(super) truncated: bool,
}

fn walk_local_rw_stmts(stmts: &[Stmt], local: LocalId, out: &mut LocalRw, depth: usize) {
    if depth >= MAX_WALK {
        out.truncated = true;
        return;
    }
    for s in stmts {
        if let Stmt::Declare {
            local: l,
            init: Some(_),
        } = s
        {
            if *l == local {
                out.writes += 1;
            }
        }
        walk::stmt_parts(s, &mut |part| match part {
            walk::Part::Expr(e) => walk_local_rw_expr(e, local, out, depth + 1),
            walk::Part::Stmts(list) => walk_local_rw_stmts(list, local, out, depth + 1),
        });
    }
}

fn walk_local_rw_expr(e: &Expr, local: LocalId, out: &mut LocalRw, depth: usize) {
    if depth >= MAX_WALK {
        out.truncated = true;
        return;
    }
    match &e.kind {
        ExprKind::Local(l) => {
            if *l == local {
                out.reads += 1;
            }
            return;
        }
        ExprKind::Assign { target, op, value } => {
            if walk::as_local(target) == Some(local) {
                out.writes += 1;
                if op.is_some() {
                    out.reads += 1;
                }
            } else {
                walk_local_rw_expr(target, local, out, depth + 1);
            }
            walk_local_rw_expr(value, local, out, depth + 1);
            return;
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if walk::as_local(inner) == Some(local) {
                out.reads += 1;
                out.writes += 1;
            } else {
                walk_local_rw_expr(inner, local, out, depth + 1);
            }
            return;
        }
        _ => {}
    }
    walk::expr_parts(e, &mut |part| match part {
        walk::Part::Expr(c) => walk_local_rw_expr(c, local, out, depth + 1),
        walk::Part::Stmts(list) => walk_local_rw_stmts(list, local, out, depth + 1),
    });
}

/// Counts reads and writes of `local` across `stmts` (bounded by `WALK_DEPTH`), reporting
/// truncation so callers can conservatively refuse rewrites on truncated subtrees.
pub(super) fn local_rw_in(stmts: &[Stmt], local: LocalId) -> LocalRw {
    let mut out = LocalRw::default();
    walk_local_rw_stmts(stmts, local, &mut out, 0);
    out
}

/// Counts reads and writes of `local` across a single expression `e` (bounded by `WALK_DEPTH`).
pub(super) fn local_rw_in_expr(e: &Expr, local: LocalId) -> LocalRw {
    let mut out = LocalRw::default();
    walk_local_rw_expr(e, local, &mut out, 0);
    out
}

/// Returns the read count of `local` in `stmts`, or `usize::MAX` if the walk was truncated.
pub(super) fn local_reads_in(stmts: &[Stmt], local: LocalId) -> usize {
    let rw = local_rw_in(stmts, local);
    if rw.truncated { usize::MAX } else { rw.reads }
}

/// Returns the read count of `local` in `e`, or `usize::MAX` if the walk was truncated.
pub(super) fn local_reads_in_expr(e: &Expr, local: LocalId) -> usize {
    let rw = local_rw_in_expr(e, local);
    if rw.truncated { usize::MAX } else { rw.reads }
}

/// Returns the write count of `local` in `stmts`, or `usize::MAX` if the walk was truncated.
pub(super) fn local_writes_in(stmts: &[Stmt], local: LocalId) -> usize {
    let rw = local_rw_in(stmts, local);
    if rw.truncated { usize::MAX } else { rw.writes }
}

/// Checks whether `stmts` contains any `break` or `continue` targeting an outer construct.
fn has_exiting_jump(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(_) | Stmt::Continue(_) => return true,
            // Loops capture their own unlabeled break/continue, but labeled jumps could exit.
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. } => {
                if has_labeled_jump(body, depth + 1) {
                    return true;
                }
            }
            _ => {
                for list in s.child_lists() {
                    if has_exiting_jump(list, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn has_labeled_jump(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(Some(_)) | Stmt::Continue(Some(_)) => return true,
            _ => {
                for list in s.child_lists() {
                    if has_labeled_jump(list, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn stmts_diverge(stmts: &[Stmt]) -> bool {
    matches!(stmts.last(), Some(Stmt::Return(_) | Stmt::Throw(_)))
}

fn local_touched_in_stmts(stmts: &[Stmt], local: LocalId) -> bool {
    let rw = local_rw_in(stmts, local);
    rw.truncated || rw.reads > 0 || rw.writes > 0
}

fn local_touched_in_expr(e: &Expr, local: LocalId) -> bool {
    let rw = local_rw_in_expr(e, local);
    rw.truncated || rw.reads > 0 || rw.writes > 0
}

/// Converts a statement list `stmts` into a `KBlock` producing a value for `target_local`, or
/// diverging (`Return`/`Throw`). Returns `Some((block, assigned_value))` where `assigned_value`
/// is `true` if this branch ended in `target_local = rhs`, `false` if it diverged.
fn branch_to_kblock(
    stmts: &[Stmt],
    target_local: LocalId,
    allow_prior_read: bool,
) -> Option<(KBlock, bool)> {
    if has_exiting_jump(stmts, 0) {
        return None;
    }
    if stmts_diverge(stmts) {
        if !allow_prior_read && local_touched_in_stmts(stmts, target_local) {
            return None;
        }
        return Some((KBlock::stmts(stmts.to_vec()), false));
    }
    let (last, prefix) = stmts.split_last()?;
    if !allow_prior_read && local_touched_in_stmts(prefix, target_local) {
        return None;
    }
    if let Stmt::Expr(Expr {
        kind:
            ExprKind::Assign {
                target,
                op: None,
                value,
            },
        ..
    }) = last
    {
        if walk::as_local(target) == Some(target_local) {
            if !allow_prior_read && local_touched_in_expr(value, target_local) {
                return None;
            }
            return Some((
                KBlock {
                    stmts: prefix.to_vec(),
                    value: Some(value.clone()),
                },
                true,
            ));
        }
    }
    None
}

/// Infers the assigned local from the last statement of a branch (if it is `v = rhs`).
fn branch_assigned_local(stmts: &[Stmt]) -> Option<LocalId> {
    let Stmt::Expr(Expr {
        kind: ExprKind::Assign {
            target, op: None, ..
        },
        ..
    }) = stmts.last()?
    else {
        return None;
    };
    walk::as_local(target)
}

// ============================================================================
// Row 1: `if expression`
// ============================================================================

/// Recursively converts an `if / else if / else` statement into an `IfExpr` whose branches all
/// assign `target_local` (or diverge), with at least one assigning `target_local`.
fn if_stmt_to_expr(
    stmt: &Stmt,
    target_local: LocalId,
    target_ty: &JType,
    allow_prior_read: bool,
    depth: usize,
) -> Option<Expr> {
    if depth >= 32 {
        return None;
    }
    let Stmt::If { cond, then, else_ } = stmt else {
        return None;
    };
    if else_.is_empty() {
        return None;
    }
    if !allow_prior_read && local_touched_in_expr(cond, target_local) {
        return None;
    }
    let (then_blk, then_assigned) = branch_to_kblock(then, target_local, allow_prior_read)?;
    let (else_blk, else_assigned) = if let [nested @ Stmt::If { .. }] = else_.as_slice() {
        let nested_expr =
            if_stmt_to_expr(nested, target_local, target_ty, allow_prior_read, depth + 1)?;
        (KBlock::value(nested_expr), true)
    } else {
        branch_to_kblock(else_, target_local, allow_prior_read)?
    };
    if !then_assigned && !else_assigned {
        return None;
    }
    Some(Expr::new(
        ExprKind::IfExpr {
            cond: Box::new(cond.clone()),
            then: Box::new(then_blk),
            else_: Box::new(else_blk),
        },
        target_ty.clone(),
        cond.prov,
    ))
}

fn rewrite_if_expr_stmts(
    body_locals: &mut [dexrs_ast::LocalDecl],
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_if_expr_stmts(body_locals, list, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        // Pattern 1: `var v: T; if (c) { .. v = a } else { .. v = b }` -> `val v = if (c) ...`
        if i + 1 < stmts.len() {
            if let (
                Some(Stmt::Declare {
                    local: v,
                    init: None,
                }),
                Some(if_s @ Stmt::If { .. }),
            ) = (stmts.get(i), stmts.get(i + 1))
            {
                let v = *v;
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if let Some(if_expr) = if_stmt_to_expr(if_s, v, &v_ty, false, 0) {
                    // If immediately followed by `return v` and `v` is unused elsewhere, fold to
                    // `return if (...) ...`!
                    let tail_is_ret =
                        matches!(
                            stmts.get(i + 2),
                            Some(Stmt::Return(Some(e))) if walk::as_local(e) == Some(v)
                        ) && !local_touched_in_stmts(stmts.get(i + 3..).unwrap_or(&[]), v);
                    if tail_is_ret {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Return(Some(if_expr));
                        }
                        stmts.remove(i + 2);
                        stmts.remove(i + 1);
                    } else {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Declare {
                                local: v,
                                init: Some(if_expr),
                            };
                        }
                        stmts.remove(i + 1);
                    }
                    log.push(("if expression", KLog::Rewrite));
                    changed = true;
                    continue;
                }
            }
        }

        // Pattern 2: standalone `if (c) { .. v = a } else { .. v = b }` on an already-declared `v`.
        if let Some(if_s @ Stmt::If { then, else_, .. }) = stmts.get(i) {
            if !else_.is_empty() {
                if let Some(v) =
                    branch_assigned_local(then).or_else(|| branch_assigned_local(else_))
                {
                    let v_ty = body_locals
                        .get(v.index())
                        .map_or(JType::Null, |d| d.ty.clone());
                    if let Some(if_expr) = if_stmt_to_expr(if_s, v, &v_ty, true, 0) {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Expr(Expr::synth(
                                ExprKind::Assign {
                                    target: Box::new(Expr::local(v, v_ty.clone())),
                                    op: None,
                                    value: Box::new(if_expr),
                                },
                                v_ty,
                            ));
                        }
                        log.push(("if expression", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

impl Pass for IfExpressionPass {
    fn name(&self) -> &'static str {
        "if expression"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_if_expr_stmts(
                    &mut m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 2: `when expression`
// ============================================================================

/// Converts a statement `WhenExpr` (exhaustive: `else_.is_some() || exhaustive.is_some()`) whose
/// arms all assign `target_local` (or diverge) into a value `WhenExpr`.
fn when_stmt_to_expr(
    w: &WhenExpr,
    target_local: LocalId,
    target_ty: &JType,
    allow_prior_read: bool,
    prov: Option<dexrs_ast::Provenance>,
) -> Option<Expr> {
    if w.else_.is_none() && w.exhaustive.is_none() {
        return None;
    }
    if !allow_prior_read {
        if let Some(sub) = &w.subject {
            if local_touched_in_expr(&sub.e, target_local) {
                return None;
            }
        }
        for arm in &w.arms {
            for c in &arm.conds {
                let ce = match c {
                    WhenCond::Value(e) | WhenCond::In { range: e, .. } => Some(e),
                    WhenCond::Null | WhenCond::Is { .. } => None,
                };
                if let Some(e) = ce {
                    if local_touched_in_expr(e, target_local) {
                        return None;
                    }
                }
            }
        }
    }
    let mut new_arms = Vec::with_capacity(w.arms.len());
    let mut any_assigned = false;
    for arm in &w.arms {
        if arm.body.value.is_some() {
            return None;
        }
        let (blk, assigned) = branch_to_kblock(&arm.body.stmts, target_local, allow_prior_read)?;
        any_assigned |= assigned;
        new_arms.push(WhenArm {
            conds: arm.conds.clone(),
            body: blk,
        });
    }
    let new_else = if let Some(el) = &w.else_ {
        if el.value.is_some() {
            return None;
        }
        let (blk, assigned) = branch_to_kblock(&el.stmts, target_local, allow_prior_read)?;
        any_assigned |= assigned;
        Some(blk)
    } else {
        None
    };
    if !any_assigned {
        return None;
    }
    Some(Expr::new(
        ExprKind::When(Box::new(WhenExpr {
            subject: w.subject.clone(),
            arms: new_arms,
            else_: new_else,
            origin: w.origin.clone(),
            exhaustive: w.exhaustive,
        })),
        target_ty.clone(),
        prov,
    ))
}

fn rewrite_when_expr_stmts(
    body_locals: &mut [dexrs_ast::LocalDecl],
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_when_expr_stmts(body_locals, list, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        // Pattern 1: `var v: T; when (...) { ... v = e ... }` -> `val v = when (...) { ... }`
        if i + 1 < stmts.len() {
            if let (
                Some(Stmt::Declare {
                    local: v,
                    init: None,
                }),
                Some(Stmt::Expr(Expr {
                    kind: ExprKind::When(w),
                    prov,
                    ..
                })),
            ) = (stmts.get(i), stmts.get(i + 1))
            {
                let v = *v;
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if let Some(when_expr) = when_stmt_to_expr(w, v, &v_ty, false, *prov) {
                    let tail_is_ret =
                        matches!(
                            stmts.get(i + 2),
                            Some(Stmt::Return(Some(e))) if walk::as_local(e) == Some(v)
                        ) && !local_touched_in_stmts(stmts.get(i + 3..).unwrap_or(&[]), v);
                    if tail_is_ret {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Return(Some(when_expr));
                        }
                        stmts.remove(i + 2);
                        stmts.remove(i + 1);
                    } else {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Declare {
                                local: v,
                                init: Some(when_expr),
                            };
                        }
                        stmts.remove(i + 1);
                    }
                    log.push(("when expression", KLog::Rewrite));
                    changed = true;
                    continue;
                }
            }
        }

        // Pattern 2: standalone `when (...) { ... v = e ... }` -> `v = when (...) { ... }`
        if let Some(Stmt::Expr(Expr {
            kind: ExprKind::When(w),
            prov,
            ..
        })) = stmts.get(i)
        {
            if let Some(v) = w
                .arms
                .iter()
                .find_map(|a| branch_assigned_local(&a.body.stmts))
                .or_else(|| {
                    w.else_
                        .as_ref()
                        .and_then(|e| branch_assigned_local(&e.stmts))
                })
            {
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if let Some(when_expr) = when_stmt_to_expr(w, v, &v_ty, true, *prov) {
                    if let Some(slot) = stmts.get_mut(i) {
                        *slot = Stmt::Expr(Expr::synth(
                            ExprKind::Assign {
                                target: Box::new(Expr::local(v, v_ty.clone())),
                                op: None,
                                value: Box::new(when_expr),
                            },
                            v_ty,
                        ));
                    }
                    log.push(("when expression", KLog::Rewrite));
                    changed = true;
                    i += 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    changed
}

impl Pass for WhenExpressionPass {
    fn name(&self) -> &'static str {
        "when expression"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_when_expr_stmts(
                    &mut m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 3: `try expression`
// ============================================================================

fn try_stmt_to_expr(
    stmt: &Stmt,
    target_local: LocalId,
    target_ty: &JType,
    allow_prior_read: bool,
    inside_try: bool,
    log: &mut Vec<(&'static str, KLog)>,
) -> Option<Expr> {
    let Stmt::Try {
        resources,
        body,
        catches,
        finally,
    } = stmt
    else {
        return None;
    };
    if !resources.is_empty() || catches.is_empty() {
        return None;
    }
    if let Some(fin) = finally {
        let rw = local_rw_in(fin, target_local);
        if rw.truncated || rw.writes > 0 {
            log.push((
                "try expression",
                KLog::Refused("finally assigns target local".into()),
            ));
            return None;
        }
        // `finally` runs before the enclosing assignment `v = try { ... }` stores the result,
        // so reading `target_local` in `finally` would observe the pre-try value regardless of
        // `allow_prior_read`.
        if rw.reads > 0 {
            log.push((
                "try expression",
                KLog::Refused("finally reads target local".into()),
            ));
            return None;
        }
        // For Pattern 2 (`allow_prior_read`), if this `try` is nested inside an outer `try` and
        // `finally` throws, the original code had already stored `target_local` before `finally`,
        // whereas `v = try { ... } finally { ... }` skips the store on abrupt `finally` exit.
        if allow_prior_read && inside_try && !fin.is_empty() {
            log.push((
                "try expression",
                KLog::Refused("finally in enclosing try may throw before assignment".into()),
            ));
            return None;
        }
    }
    let (body_blk, body_assigned) = branch_to_kblock(body, target_local, allow_prior_read)?;
    let mut any_assigned = body_assigned;
    let mut kcatches = Vec::with_capacity(catches.len());
    for c in catches {
        let [cty] = c.types.as_slice() else {
            return None;
        };
        let (c_blk, c_assigned) = branch_to_kblock(&c.body, target_local, allow_prior_read)?;
        any_assigned |= c_assigned;
        kcatches.push(KCatch {
            ty: cty.clone(),
            param: c.param,
            body: c_blk,
        });
    }
    if !any_assigned {
        return None;
    }
    Some(Expr::synth(
        ExprKind::TryExpr {
            body: Box::new(body_blk),
            catches: kcatches,
            finally: finally.clone(),
        },
        target_ty.clone(),
    ))
}

/// Matches the labeled-block `try` expression shape (`ControlKt.parse`):
/// `L: { var tmp; try { .. tmp = a } catch (e: E) { .. v = b; break@L } [finally { .. }]; v = tmp }`
fn labeled_try_to_expr(
    stmt: &Stmt,
    target_local: LocalId,
    target_ty: &JType,
    log: &mut Vec<(&'static str, KLog)>,
) -> Option<Expr> {
    let Stmt::Labeled { label, stmt: inner } = stmt else {
        return None;
    };
    let Stmt::Nested(list) = &**inner else {
        return None;
    };
    let (tmp, try_s, assign_s) = match list.as_slice() {
        [
            Stmt::Declare {
                local: tmp,
                init: None,
            },
            try_s @ Stmt::Try { .. },
            assign_s @ Stmt::Expr(_),
        ] => (*tmp, try_s, assign_s),
        _ => return None,
    };
    let Stmt::Expr(Expr {
        kind:
            ExprKind::Assign {
                target,
                op: None,
                value,
            },
        ..
    }) = assign_s
    else {
        return None;
    };
    if walk::as_local(target) != Some(target_local) || walk::as_local(value) != Some(tmp) {
        return None;
    }
    let Stmt::Try {
        resources,
        body,
        catches,
        finally,
    } = try_s
    else {
        return None;
    };
    if !resources.is_empty() || catches.is_empty() {
        return None;
    }
    if let Some(fin) = finally {
        let rw_t = local_rw_in(fin, target_local);
        let rw_tmp = local_rw_in(fin, tmp);
        if rw_t.truncated
            || rw_tmp.truncated
            || rw_t.writes > 0
            || rw_tmp.writes > 0
            || rw_t.reads > 0
            || rw_tmp.reads > 0
        {
            log.push((
                "try expression",
                KLog::Refused("finally accesses target local".into()),
            ));
            return None;
        }
    }
    let (body_blk, body_assigned) = branch_to_kblock(body, tmp, false)?;
    let mut any_assigned = body_assigned;
    let mut kcatches = Vec::with_capacity(catches.len());
    for c in catches {
        let [cty] = c.types.as_slice() else {
            return None;
        };
        let mut c_stmts = c.body.clone();
        if matches!(c_stmts.last(), Some(Stmt::Break(Some(l))) if l == label) {
            c_stmts.pop();
        }
        let (c_blk, c_assigned) = branch_to_kblock(&c_stmts, target_local, false)?;
        any_assigned |= c_assigned;
        kcatches.push(KCatch {
            ty: cty.clone(),
            param: c.param,
            body: c_blk,
        });
    }
    if !any_assigned {
        return None;
    }
    Some(Expr::synth(
        ExprKind::TryExpr {
            body: Box::new(body_blk),
            catches: kcatches,
            finally: finally.clone(),
        },
        target_ty.clone(),
    ))
}

fn rewrite_try_expr_stmts(
    body_locals: &mut [dexrs_ast::LocalDecl],
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    inside_try: bool,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        if let Stmt::Try {
            body,
            catches,
            finally,
            ..
        } = s
        {
            let has_fin = finally.as_ref().is_some_and(|f| !f.is_empty());
            changed |= rewrite_try_expr_stmts(body_locals, body, fuel, log, true, depth + 1);
            for c in catches {
                changed |= rewrite_try_expr_stmts(
                    body_locals,
                    &mut c.body,
                    fuel,
                    log,
                    inside_try || has_fin,
                    depth + 1,
                );
            }
            if let Some(fin) = finally {
                changed |=
                    rewrite_try_expr_stmts(body_locals, fin, fuel, log, inside_try, depth + 1);
            }
        } else {
            stmt_for_each_child_list_mut(s, &mut |list| {
                changed |=
                    rewrite_try_expr_stmts(body_locals, list, fuel, log, inside_try, depth + 1);
            });
        }
    }

    let mut i = 0;
    while i < stmts.len() {
        if i + 1 < stmts.len() {
            if let Some(Stmt::Declare {
                local: v,
                init: None,
            }) = stmts.get(i)
            {
                let v = *v;
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                let try_expr = stmts.get(i + 1).and_then(|next| {
                    try_stmt_to_expr(next, v, &v_ty, false, inside_try, log)
                        .or_else(|| labeled_try_to_expr(next, v, &v_ty, log))
                });
                if let Some(te) = try_expr {
                    let tail_is_ret =
                        matches!(
                            stmts.get(i + 2),
                            Some(Stmt::Return(Some(e))) if walk::as_local(e) == Some(v)
                        ) && !local_touched_in_stmts(stmts.get(i + 3..).unwrap_or(&[]), v);
                    if tail_is_ret {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Return(Some(te));
                        }
                        stmts.remove(i + 2);
                        stmts.remove(i + 1);
                    } else {
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = Stmt::Declare {
                                local: v,
                                init: Some(te),
                            };
                        }
                        stmts.remove(i + 1);
                    }
                    log.push(("try expression", KLog::Rewrite));
                    changed = true;
                    continue;
                }
            }
        }

        if let Some(try_s @ Stmt::Try { body, catches, .. }) = stmts.get(i) {
            if let Some(v) = branch_assigned_local(body)
                .or_else(|| catches.iter().find_map(|c| branch_assigned_local(&c.body)))
            {
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if let Some(te) = try_stmt_to_expr(try_s, v, &v_ty, true, inside_try, log) {
                    if let Some(slot) = stmts.get_mut(i) {
                        *slot = Stmt::Expr(Expr::synth(
                            ExprKind::Assign {
                                target: Box::new(Expr::local(v, v_ty.clone())),
                                op: None,
                                value: Box::new(te),
                            },
                            v_ty,
                        ));
                    }
                    log.push(("try expression", KLog::Rewrite));
                    changed = true;
                    i += 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    changed
}

impl Pass for TryExpressionPass {
    fn name(&self) -> &'static str {
        "try expression"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "try expression");
                changed |= rewrite_try_expr_stmts(
                    &mut m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    false,
                    0,
                );
            }
        }
        changed
    }
}

// ============================================================================
// Row 4: `is` (`!(x is T)` -> `x !is T`, boolean simplifications)
// ============================================================================

fn rewrite_is_stmts(
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_is_expr(e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_is_stmts(list, fuel, log, depth + 1);
        });
    }
    changed
}

fn rewrite_is_expr(
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_is_expr(c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_is_stmts(&mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_is_expr(v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_is_stmts(stmts, fuel, log, depth + 1);
    }

    // `!(!(x is T))` -> `x is T`
    let double_not = matches!(
        &e.kind,
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } if matches!(
            &inner.kind,
            ExprKind::Unary {
                op: JUnOp::Not,
                e: inner2,
            } if matches!(inner2.kind, ExprKind::InstanceOf { .. })
        )
    );
    if double_not {
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        if let ExprKind::Unary { e: inner, .. } = owned.kind {
            if let ExprKind::Unary { e: inner2, .. } = inner.kind {
                *e = *inner2;
                log.push(("is", KLog::Rewrite));
                return true;
            }
        }
    }

    // `(x is T) == false` / `(x is T) != true` -> `!(x is T)` (prints `x !is T`)
    // `(x is T) == true` / `(x is T) != false` -> `x is T`
    let bool_cmp = match &e.kind {
        ExprKind::Binary {
            op: op @ (JBinOp::Eq | JBinOp::Ne),
            l,
            r,
        } => match (&l.kind, &r.kind) {
            (ExprKind::InstanceOf { .. }, ExprKind::Lit(Literal::Bool(b))) => {
                Some((true, (*op == JBinOp::Eq) != *b))
            }
            (ExprKind::Lit(Literal::Bool(b)), ExprKind::InstanceOf { .. }) => {
                Some((false, (*op == JBinOp::Eq) != *b))
            }
            _ => None,
        },
        _ => None,
    };
    if let Some((is_left, negate)) = bool_cmp {
        let prov = e.prov;
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        if let ExprKind::Binary { l, r, .. } = owned.kind {
            let io = if is_left { *l } else { *r };
            *e = if negate {
                Expr::new(
                    ExprKind::Unary {
                        op: JUnOp::Not,
                        e: Box::new(io),
                    },
                    JType::BOOLEAN,
                    prov,
                )
            } else {
                io
            };
            log.push(("is", KLog::Rewrite));
            return true;
        }
    }
    changed
}

impl Pass for IsPass {
    fn name(&self) -> &'static str {
        "is"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_is_stmts(&mut m.body.stmts, fuel, &mut m.kotlin_log, 0);
            }
        }
        changed
    }
}

// ============================================================================
// Row 5: `range check` (`x >= a && x <= b` -> `x in a..b`, refusing float/double)
// ============================================================================

fn is_range_prim(ty: &JType) -> bool {
    matches!(ty, JType::Prim(Prim::Int | Prim::Long | Prim::Char))
}

fn is_float_prim(ty: &JType) -> bool {
    matches!(ty, JType::Prim(Prim::Float | Prim::Double))
}

fn is_pure_range_bound(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Lit(_) | ExprKind::Local(_))
}

/// Checks for lower bound `x >= a` or `a <= x`.
fn match_ge(e: &Expr) -> Option<(LocalId, &Expr, &JType)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Ge if is_pure_range_bound(r) => walk::as_local(l).map(|x| (x, &**r, &l.ty)),
        JBinOp::Le if is_pure_range_bound(l) => walk::as_local(r).map(|x| (x, &**l, &r.ty)),
        _ => None,
    }
}

/// Checks for upper bound `x <= b` (`Closed`) or `x < b` (`Until`).
fn match_le_or_lt(e: &Expr) -> Option<(LocalId, RangeKind, &Expr, &JType)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Le if is_pure_range_bound(r) => {
            walk::as_local(l).map(|x| (x, RangeKind::Closed, &**r, &l.ty))
        }
        JBinOp::Ge if is_pure_range_bound(l) => {
            walk::as_local(r).map(|x| (x, RangeKind::Closed, &**l, &r.ty))
        }
        JBinOp::Lt if is_pure_range_bound(r) => {
            walk::as_local(l).map(|x| (x, RangeKind::Until, &**r, &l.ty))
        }
        JBinOp::Gt if is_pure_range_bound(l) => {
            walk::as_local(r).map(|x| (x, RangeKind::Until, &**l, &r.ty))
        }
        _ => None,
    }
}

/// Checks for negated lower bound `x < a` or `a > x`.
fn match_lt_lower(e: &Expr) -> Option<(LocalId, &Expr, &JType)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Lt if is_pure_range_bound(r) => walk::as_local(l).map(|x| (x, &**r, &l.ty)),
        JBinOp::Gt if is_pure_range_bound(l) => walk::as_local(r).map(|x| (x, &**l, &r.ty)),
        _ => None,
    }
}

/// Checks for negated upper bound `x > b` (`Closed`) or `x >= b` (`Until`).
fn match_gt_or_ge_upper(e: &Expr) -> Option<(LocalId, RangeKind, &Expr, &JType)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    match op {
        JBinOp::Gt if is_pure_range_bound(r) => {
            walk::as_local(l).map(|x| (x, RangeKind::Closed, &**r, &l.ty))
        }
        JBinOp::Lt if is_pure_range_bound(l) => {
            walk::as_local(r).map(|x| (x, RangeKind::Closed, &**l, &r.ty))
        }
        JBinOp::Ge if is_pure_range_bound(r) => {
            walk::as_local(l).map(|x| (x, RangeKind::Until, &**r, &l.ty))
        }
        JBinOp::Le if is_pure_range_bound(l) => {
            walk::as_local(r).map(|x| (x, RangeKind::Until, &**l, &r.ty))
        }
        _ => None,
    }
}

fn rewrite_range_check_stmts(
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_range_check_expr(e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_range_check_stmts(list, fuel, log, depth + 1);
        });
    }
    changed
}

fn rewrite_range_check_expr(
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_range_check_expr(c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_range_check_stmts(&mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_range_check_expr(v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_range_check_stmts(stmts, fuel, log, depth + 1);
    }

    // `!(x in r)` -> `x !in r`
    if matches!(
        &e.kind,
        ExprKind::Unary {
            op: JUnOp::Not,
            e: inner,
        } if matches!(inner.kind, ExprKind::In { .. })
    ) {
        let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
        if let ExprKind::Unary { e: inner, .. } = owned.kind {
            if let ExprKind::In {
                e: x,
                range,
                negated,
            } = inner.kind
            {
                *e = Expr::new(
                    ExprKind::In {
                        e: x,
                        range,
                        negated: !negated,
                    },
                    JType::BOOLEAN,
                    owned.prov,
                );
                log.push(("range check", KLog::Rewrite));
                return true;
            }
        }
    }

    // `x >= a && x <= b` / `x >= a && x < b`
    if let ExprKind::Binary {
        op: JBinOp::CondAnd,
        l,
        r,
    } = &e.kind
    {
        let matched = match (match_ge(l), match_le_or_lt(r)) {
            (Some((x1, lo, ty1)), Some((x2, kind, hi, ty2))) if x1 == x2 => {
                Some((x1, lo.clone(), hi.clone(), kind, ty1.clone(), ty2.clone()))
            }
            _ => match (match_le_or_lt(l), match_ge(r)) {
                (Some((x1, kind, hi, ty1)), Some((x2, lo, ty2))) if x1 == x2 => {
                    Some((x1, lo.clone(), hi.clone(), kind, ty1.clone(), ty2.clone()))
                }
                _ => None,
            },
        };
        if let Some((x, lo, hi, kind, ty1, ty2)) = matched {
            if is_float_prim(&ty1) || is_float_prim(&lo.ty) || is_float_prim(&hi.ty) {
                log.push((
                    "range check",
                    KLog::Refused("floating-point operand".into()),
                ));
                return changed;
            }
            if is_range_prim(&ty1) && ty1 == ty2 && lo.ty == ty1 && hi.ty == ty1 {
                let prov = e.prov;
                *e = Expr::new(
                    ExprKind::In {
                        e: Box::new(Expr::local(x, ty1.clone())),
                        range: Box::new(Expr::synth(
                            ExprKind::Range {
                                from: Box::new(lo),
                                to: Box::new(hi),
                                kind,
                                step: None,
                            },
                            ty1,
                        )),
                        negated: false,
                    },
                    JType::BOOLEAN,
                    prov,
                );
                log.push(("range check", KLog::Rewrite));
                return true;
            }
        }
    }

    // `x < a || x > b` / `x < a || x >= b`
    if let ExprKind::Binary {
        op: JBinOp::CondOr,
        l,
        r,
    } = &e.kind
    {
        let matched = match (match_lt_lower(l), match_gt_or_ge_upper(r)) {
            (Some((x1, lo, ty1)), Some((x2, kind, hi, ty2))) if x1 == x2 => {
                Some((x1, lo.clone(), hi.clone(), kind, ty1.clone(), ty2.clone()))
            }
            _ => match (match_gt_or_ge_upper(l), match_lt_lower(r)) {
                (Some((x1, kind, hi, ty1)), Some((x2, lo, ty2))) if x1 == x2 => {
                    Some((x1, lo.clone(), hi.clone(), kind, ty1.clone(), ty2.clone()))
                }
                _ => None,
            },
        };
        if let Some((x, lo, hi, kind, ty1, ty2)) = matched {
            if is_float_prim(&ty1) || is_float_prim(&lo.ty) || is_float_prim(&hi.ty) {
                log.push((
                    "range check",
                    KLog::Refused("floating-point operand".into()),
                ));
                return changed;
            }
            if is_range_prim(&ty1) && ty1 == ty2 && lo.ty == ty1 && hi.ty == ty1 {
                let prov = e.prov;
                *e = Expr::new(
                    ExprKind::In {
                        e: Box::new(Expr::local(x, ty1.clone())),
                        range: Box::new(Expr::synth(
                            ExprKind::Range {
                                from: Box::new(lo),
                                to: Box::new(hi),
                                kind,
                                step: None,
                            },
                            ty1,
                        )),
                        negated: true,
                    },
                    JType::BOOLEAN,
                    prov,
                );
                log.push(("range check", KLog::Rewrite));
                return true;
            }
        }
    }
    changed
}

impl Pass for RangeCheckPass {
    fn name(&self) -> &'static str {
        "range check"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, _facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "range check");
                changed |= rewrite_range_check_stmts(&mut m.body.stmts, fuel, &mut m.kotlin_log, 0);
            }
        }
        changed
    }
}

// ============================================================================
// Row 6: `counted loop` (`for (i in a..b)`, `until`, `downTo`, `step`)
// ============================================================================

/// Returns `true` if `stmts` contains a `continue` targeting this loop (`None` or `loop_label`).
fn body_continues_loop(stmts: &[Stmt], loop_label: Option<LabelId>, depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Continue(None) => return true,
            Stmt::Continue(Some(l)) if Some(*l) == loop_label => return true,
            // Nested loops capture unlabeled `continue`, only check for `loop_label` inside.
            Stmt::While { body, .. }
            | Stmt::DoWhile { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::ForIn { body, .. } => {
                if let Some(lbl) = loop_label {
                    if has_labeled_continue(body, lbl, depth + 1) {
                        return true;
                    }
                }
            }
            _ => {
                for list in s.child_lists() {
                    if body_continues_loop(list, loop_label, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn has_labeled_continue(stmts: &[Stmt], target: LabelId, depth: usize) -> bool {
    if depth >= MAX_WALK {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Continue(Some(l)) if *l == target => return true,
            _ => {
                for list in s.child_lists() {
                    if has_labeled_continue(list, target, depth + 1) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Extracts constant step delta from an update statement (`i++`, `++i`, `i--`, `--i`,
/// `i += k`, `i -= k`, `i = i + k`, `i = (i + 1).toChar()`).
fn extract_step_update(stmt: &Stmt, var: LocalId) -> Option<i64> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    extract_step_update_expr(e, var)
}

fn extract_step_update_expr(e: &Expr, var: LocalId) -> Option<i64> {
    match &e.kind {
        ExprKind::Unary {
            op: JUnOp::PostInc | JUnOp::PreInc,
            e: inner,
        } if walk::as_local(inner) == Some(var) => Some(1),
        ExprKind::Unary {
            op: JUnOp::PostDec | JUnOp::PreDec,
            e: inner,
        } if walk::as_local(inner) == Some(var) => Some(-1),
        ExprKind::Assign {
            target,
            op: Some(JBinOp::Add),
            value,
        } if walk::as_local(target) == Some(var) => int_or_long_lit(value),
        ExprKind::Assign {
            target,
            op: Some(JBinOp::Sub),
            value,
        } if walk::as_local(target) == Some(var) => {
            int_or_long_lit(value).and_then(i64::checked_neg)
        }
        ExprKind::Assign {
            target,
            op: None,
            value,
        } if walk::as_local(target) == Some(var) => {
            let rhs = match &value.kind {
                ExprKind::Cast {
                    ty: JType::Prim(Prim::Char),
                    e: inner,
                } => &**inner,
                _ => &**value,
            };
            let ExprKind::Binary { op, l, r } = &rhs.kind else {
                return None;
            };
            match op {
                JBinOp::Add => {
                    if walk::as_local(l) == Some(var) {
                        int_or_long_lit(r)
                    } else if walk::as_local(r) == Some(var) {
                        int_or_long_lit(l)
                    } else {
                        None
                    }
                }
                JBinOp::Sub if walk::as_local(l) == Some(var) => {
                    int_or_long_lit(r).and_then(i64::checked_neg)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn int_or_long_lit(e: &Expr) -> Option<i64> {
    match e.kind {
        ExprKind::Lit(Literal::Int(n)) => Some(i64::from(n)),
        ExprKind::Lit(Literal::Long(n)) => Some(n),
        _ => None,
    }
}

fn is_pure_loop_bound(e: &Expr, body: &[Stmt]) -> bool {
    match &e.kind {
        ExprKind::Lit(Literal::Int(_) | Literal::Long(_) | Literal::Char(_)) => true,
        ExprKind::Local(l) => local_writes_in(body, *l) == 0,
        _ => false,
    }
}

/// Checks if `cond` is `var < bound` (or `bound > var`) -> `Some(bound)`.
fn match_lt_bound(cond: &Expr, var: LocalId) -> Option<Expr> {
    let ExprKind::Binary { op, l, r } = &cond.kind else {
        return None;
    };
    match op {
        JBinOp::Lt if walk::as_local(l) == Some(var) => Some((**r).clone()),
        JBinOp::Gt if walk::as_local(r) == Some(var) => Some((**l).clone()),
        _ => None,
    }
}

/// Checks if `cond` is `a <= b` or `b >= a` -> `Some((a, b))`.
fn match_le_pair(cond: &Expr) -> Option<(&Expr, &Expr)> {
    let ExprKind::Binary { op, l, r } = &cond.kind else {
        return None;
    };
    match op {
        JBinOp::Le => Some((l, r)),
        JBinOp::Ge => Some((r, l)),
        _ => None,
    }
}

/// Checks if `stmt` is `if (var == target) { break; }`.
fn is_eq_break(stmt: &Stmt, var: LocalId, target: &Expr) -> bool {
    let Stmt::If { cond, then, else_ } = stmt else {
        return false;
    };
    if !else_.is_empty() || !matches!(then.as_slice(), [Stmt::Break(None)]) {
        return false;
    }
    let ExprKind::Binary {
        op: JBinOp::Eq,
        l,
        r,
    } = &cond.kind
    else {
        return false;
    };
    (walk::as_local(l) == Some(var) && &**r == target)
        || (walk::as_local(r) == Some(var) && &**l == target)
}

/// Checks if `e` is `ProgressionUtilKt.getProgressionLastElement(start, end, step)`.
fn match_progression_last<'a>(symbols: &Symbols, e: &'a Expr) -> Option<(&'a Expr, &'a Expr, i64)> {
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return None;
    };
    let [start, end, step_e] = args.as_slice() else {
        return None;
    };
    if method_name(symbols, *m) != Some("getProgressionLastElement") {
        return None;
    }
    let sym = symbols.get_method(*m)?;
    if !type_desc(symbols, sym.class)?.ends_with("ProgressionUtilKt;") {
        return None;
    }
    let step = int_or_long_lit(step_e)?;
    if step == 0 {
        return None;
    }
    Some((start, end, step))
}

fn step_expr(step_abs: i64, ty: &JType) -> Option<Expr> {
    match ty {
        JType::Prim(Prim::Int | Prim::Char) => {
            let n = i32::try_from(step_abs).ok()?;
            Some(Expr::lit(Literal::Int(n), JType::INT))
        }
        JType::Prim(Prim::Long) => Some(Expr::lit(Literal::Long(step_abs), JType::LONG)),
        _ => None,
    }
}

fn rewrite_counted_loop_stmts(
    symbols: &Symbols,
    body_locals: &[dexrs_ast::LocalDecl],
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_counted_loop_stmts(symbols, body_locals, list, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        // Pattern 1: Java `Stmt::For { init: [Declare { local: v, init: Some(a) }], cond: Some(v < b), update: [v++], body }`
        if let Some(Stmt::For {
            init,
            cond: Some(cond),
            update,
            body,
            label,
        }) = stmts.get(i)
        {
            if let (
                [
                    Stmt::Declare {
                        local: v,
                        init: Some(from),
                    },
                ],
                [upd],
            ) = (init.as_slice(), update.as_slice())
            {
                let v = *v;
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if is_range_prim(&v_ty) && extract_step_update_expr(upd, v) == Some(1) {
                    if let Some(to) = match_lt_bound(cond, v) {
                        let used_after = local_reads_in(stmts.get(i + 1..).unwrap_or(&[]), v) > 0;
                        let written_in_body = local_writes_in(body, v) > 0;
                        if !used_after
                            && !written_in_body
                            && from.ty == v_ty
                            && to.ty == v_ty
                            && is_pure_loop_bound(&to, body)
                        {
                            let range = Expr::synth(
                                ExprKind::Range {
                                    from: Box::new(from.clone()),
                                    to: Box::new(to),
                                    kind: RangeKind::Until,
                                    step: None,
                                },
                                v_ty,
                            );
                            let new_stmt = Stmt::ForIn {
                                var: v,
                                range,
                                body: body.clone(),
                                label: *label,
                            };
                            if let Some(slot) = stmts.get_mut(i) {
                                *slot = new_stmt;
                            }
                            log.push(("counted loop", KLog::Rewrite));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Pattern 2: `var i = a; while (i < b) { body...; i++ }` -> `for (i in a..<b) { body... }`
        if i + 1 < stmts.len() {
            if let (
                Some(Stmt::Declare {
                    local: v,
                    init: Some(from),
                }),
                Some(Stmt::While { cond, body, label }),
            ) = (stmts.get(i), stmts.get(i + 1))
            {
                let v = *v;
                let v_ty = body_locals
                    .get(v.index())
                    .map_or(JType::Null, |d| d.ty.clone());
                if is_range_prim(&v_ty) {
                    if let (Some(to), Some((upd_stmt, body_prefix))) =
                        (match_lt_bound(cond, v), body.split_last())
                    {
                        if extract_step_update(upd_stmt, v) == Some(1) {
                            let used_after =
                                local_reads_in(stmts.get(i + 2..).unwrap_or(&[]), v) > 0;
                            let written_in_body = local_writes_in(body_prefix, v) > 0;
                            let continues = body_continues_loop(body_prefix, *label, 0);
                            if !used_after
                                && !written_in_body
                                && !continues
                                && from.ty == v_ty
                                && to.ty == v_ty
                                && is_pure_loop_bound(&to, body_prefix)
                            {
                                let range = Expr::synth(
                                    ExprKind::Range {
                                        from: Box::new(from.clone()),
                                        to: Box::new(to),
                                        kind: RangeKind::Until,
                                        step: None,
                                    },
                                    v_ty,
                                );
                                let new_stmt = Stmt::ForIn {
                                    var: v,
                                    range,
                                    body: body_prefix.to_vec(),
                                    label: *label,
                                };
                                if let Some(slot) = stmts.get_mut(i) {
                                    *slot = new_stmt;
                                }
                                stmts.remove(i + 1);
                                log.push(("counted loop", KLog::Rewrite));
                                changed = true;
                                continue;
                            }
                        }
                    }
                }
            }
        }

        // Pattern 3: `val last = getProgressionLastElement(start, end, step); if (...) { var i = start; while (true) { body; if (i == last) break; i += step } }`
        if i + 1 < stmts.len() {
            if let (
                Some(Stmt::Declare {
                    local: last_var,
                    init: Some(prog_call),
                }),
                Some(Stmt::If { cond, then, else_ }),
            ) = (stmts.get(i), stmts.get(i + 1))
            {
                if else_.is_empty() {
                    if let Some((start, end, step)) = match_progression_last(symbols, prog_call) {
                        let last_var = *last_var;
                        let after = stmts.get(i + 2..).unwrap_or(&[]);
                        let last_used_after = local_reads_in(after, last_var) > 0;
                        if !last_used_after && end.ty == start.ty {
                            if let Some((v, body_prefix, label)) = try_match_kotlinc_while_true_loop(
                                cond,
                                then,
                                start,
                                &Expr::local(last_var, start.ty.clone()),
                                step,
                                body_locals,
                                after,
                            ) {
                                if is_pure_loop_bound(end, &body_prefix) {
                                    let v_ty = start.ty.clone();
                                    let kind = if step > 0 {
                                        RangeKind::Closed
                                    } else {
                                        RangeKind::DownTo
                                    };
                                    if let Some(step_abs) = step.checked_abs() {
                                        if let Some(s_expr) = step_expr(step_abs, &v_ty) {
                                            let range = Expr::synth(
                                                ExprKind::Range {
                                                    from: Box::new(start.clone()),
                                                    to: Box::new(end.clone()),
                                                    kind,
                                                    step: (step_abs != 1).then(|| Box::new(s_expr)),
                                                },
                                                v_ty,
                                            );
                                            let new_stmt = Stmt::ForIn {
                                                var: v,
                                                range,
                                                body: body_prefix,
                                                label,
                                            };
                                            if let Some(slot) = stmts.get_mut(i) {
                                                *slot = new_stmt;
                                            }
                                            stmts.remove(i + 1);
                                            log.push(("counted loop", KLog::Rewrite));
                                            changed = true;
                                            continue;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Pattern 4: Kotlinc's `for (i in a..b)` / `for (i in b downTo a)` shape:
        // `if (a <= b) { var i = a; while (true) { body; if (i == b) break; i++ } }`
        if let Some(Stmt::If { cond, then, else_ }) = stmts.get(i) {
            if else_.is_empty() {
                if let Some((lo, hi)) = match_le_pair(cond) {
                    let lo = lo.clone();
                    let hi = hi.clone();
                    let after = stmts.get(i + 1..).unwrap_or(&[]);
                    // Try ascending `a..b` (`step = +1`, `start = lo`, `end = hi`).
                    if let Some((v, body_prefix, label)) = try_match_kotlinc_while_true_loop(
                        cond,
                        then,
                        &lo,
                        &hi,
                        1,
                        body_locals,
                        after,
                    ) {
                        let v_ty = lo.ty.clone();
                        let range = Expr::synth(
                            ExprKind::Range {
                                from: Box::new(lo),
                                to: Box::new(hi),
                                kind: RangeKind::Closed,
                                step: None,
                            },
                            v_ty,
                        );
                        let new_stmt = Stmt::ForIn {
                            var: v,
                            range,
                            body: body_prefix,
                            label,
                        };
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = new_stmt;
                        }
                        log.push(("counted loop", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                    // Try descending `hi downTo lo` (`step = -1`, `start = hi`, `end = lo`).
                    if let Some((v, body_prefix, label)) = try_match_kotlinc_while_true_loop(
                        cond,
                        then,
                        &hi,
                        &lo,
                        -1,
                        body_locals,
                        after,
                    ) {
                        let v_ty = hi.ty.clone();
                        let range = Expr::synth(
                            ExprKind::Range {
                                from: Box::new(hi),
                                to: Box::new(lo),
                                kind: RangeKind::DownTo,
                                step: None,
                            },
                            v_ty,
                        );
                        let new_stmt = Stmt::ForIn {
                            var: v,
                            range,
                            body: body_prefix,
                            label,
                        };
                        if let Some(slot) = stmts.get_mut(i) {
                            *slot = new_stmt;
                        }
                        log.push(("counted loop", KLog::Rewrite));
                        changed = true;
                        i += 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

/// Matches the inner `if (start <= end) { var i = start; while (true) { body; if (i == end) break; i += step } }`
/// (for `step > 0`) or `if (end <= start) { var i = start; while (true) { body; if (i == end) break; i += step } }`
/// (for `step < 0`).
#[allow(
    clippy::too_many_arguments,
    reason = "matches kotlinc's while-true loop shape from distinct AST pieces"
)]
fn try_match_kotlinc_while_true_loop(
    cond: &Expr,
    then: &[Stmt],
    start: &Expr,
    end: &Expr,
    step: i64,
    body_locals: &[dexrs_ast::LocalDecl],
    after_stmts: &[Stmt],
) -> Option<(LocalId, Vec<Stmt>, Option<LabelId>)> {
    let (lo, hi) = match_le_pair(cond)?;
    let cond_ok = if step > 0 {
        lo == start && hi == end
    } else {
        lo == end && hi == start
    };
    if !cond_ok {
        return None;
    }
    let (var, loop_body, label) = match then {
        [
            Stmt::Declare {
                local: v,
                init: Some(init),
            },
            Stmt::While {
                cond: wcond,
                body,
                label,
            },
        ] if init == start && matches!(wcond.kind, ExprKind::Lit(Literal::Bool(true))) => {
            (*v, body, *label)
        }
        _ => return None,
    };
    let v_ty = body_locals
        .get(var.index())
        .map_or(JType::Null, |d| d.ty.clone());
    if !is_range_prim(&v_ty) || start.ty != v_ty || end.ty != v_ty {
        return None;
    }
    let (upd_stmt, before_upd) = loop_body.split_last()?;
    let (break_stmt, body_prefix) = before_upd.split_last()?;

    if !is_eq_break(break_stmt, var, end) {
        return None;
    }
    if extract_step_update(upd_stmt, var) != Some(step) {
        return None;
    }
    if local_writes_in(body_prefix, var) > 0
        || local_reads_in(after_stmts, var) > 0
        || body_continues_loop(body_prefix, label, 0)
        || !is_pure_loop_bound(start, body_prefix)
        || !is_pure_loop_bound(end, body_prefix)
    {
        return None;
    }
    Some((var, body_prefix.to_vec(), label))
}

impl Pass for CountedLoopPass {
    fn name(&self) -> &'static str {
        "counted loop"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_counted_loop_stmts(
                    symbols,
                    &m.body.locals,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_prim_excludes_float_and_double() {
        assert!(is_range_prim(&JType::INT));
        assert!(is_range_prim(&JType::LONG));
        assert!(is_range_prim(&JType::CHAR));
        assert!(!is_range_prim(&JType::FLOAT));
        assert!(!is_range_prim(&JType::DOUBLE));
        assert!(is_float_prim(&JType::FLOAT));
        assert!(is_float_prim(&JType::DOUBLE));
    }

    #[test]
    fn extract_step_update_recognises_inc_dec_and_add() {
        let v = LocalId(0);
        let inc = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(Expr::local(v, JType::INT)),
            },
            JType::INT,
        );
        assert_eq!(extract_step_update_expr(&inc, v), Some(1));
        let sub2 = Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(v, JType::INT)),
                op: Some(JBinOp::Sub),
                value: Box::new(Expr::lit(Literal::Int(2), JType::INT)),
            },
            JType::INT,
        );
        assert_eq!(extract_step_update_expr(&sub2, v), Some(-2));
    }
}
