//! The return sinking pass (`docs/DECOMPILE.md` §8.1): `T v; S; return v;`, where every
//! normal-completing path through `S` ends with `v = e_i;`, becomes `S` with each terminal
//! `v = e_i;` replaced by `return e_i;` (and any now-dead `T v;` removed).
//!
//! Also simplifies straight-line `v = e; return v;` when `v` is not captured and nothing else
//! reads `v` afterwards (e.g. shapes left by *jump to return*).
//!
//! # Exactness
//!
//! - `v` is not captured by any lambda or local/anonymous class.
//! - Each replaced `v = e_i;` is the final statement on its path before `return v;`, so `e_i`
//!   is evaluated at the same point.
//! - Crossing into a `try` body requires that returning `e_i` performs no throwing conversion
//!   (no unboxing of a boxed reference into a primitive return type, which a handler of that
//!   `try` could catch).
//! - A `try` with a `finally` or resources, or a Compose `key` block, is never entered.
//! - A `switch` is entered only when it has a `default` arm and every case group either
//!   cannot complete normally or ends with `v = e_i; break;` (with no other `break` leaving
//!   the switch).
//!
//! # Termination
//!
//! Every rewrite removes the trailing `return v;` statement (strictly reducing statement count).

use dexrs_ast::{Expr, ExprKind, JType, LabelId, LocalId, MethodKind, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, any_stmt, rewrite_lists};
use crate::walk::{self, WALK_DEPTH};

/// Sinks `return v;` into a preceding `if`/`try`/`switch`/`v = e;` assigning `v` on every
/// normal path.
pub(crate) struct ReturnSinking;

impl Pass for ReturnSinking {
    fn name(&self) -> &'static str {
        "return sinking"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| m.kind != MethodKind::StaticInit && has_local_return(&m.body.stmts),
            |m| has_local_return(&m.body.stmts),
            rewrite_body,
        )
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}

fn has_local_return(stmts: &[Stmt]) -> bool {
    any_stmt(stmts, |s| {
        matches!(
            s,
            Stmt::Return(Some(Expr {
                kind: ExprKind::Local(_),
                ..
            }))
        )
    })
}

/// Whether returning a value of type `val_ty` from a method returning `ret` cannot perform a
/// throwing conversion (specifically, unboxing a reference into a primitive).
fn no_throwing_return_conv(val_ty: &JType, ret: &JType) -> bool {
    matches!(val_ty, JType::Prim(_)) == matches!(ret, JType::Prim(_))
}

/// Whether `e` is a plain assignment `v = rhs` to local `v`.
fn is_assign_to(s: &Stmt, v: LocalId) -> Option<&Expr> {
    match s {
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) if matches!(target.kind, ExprKind::Local(l) if l == v) => Some(value),
        _ => None,
    }
}

/// Whether `s` holds any `break` targeting `label` (or an unlabeled `break` when
/// `forbid_unlabeled` is set, outside nested loops/switches).
fn has_escaping_break(
    stmts: &[Stmt],
    label: Option<LabelId>,
    forbid_unlabeled: bool,
    depth: usize,
) -> bool {
    if depth > WALK_DEPTH {
        return true;
    }
    for s in stmts {
        match s {
            Stmt::Break(None) if forbid_unlabeled => return true,
            Stmt::Break(Some(l)) if label == Some(*l) => return true,
            Stmt::Labeled { stmt, .. } => {
                if has_escaping_break(
                    std::slice::from_ref(stmt),
                    label,
                    forbid_unlabeled,
                    depth + 1,
                ) {
                    return true;
                }
            }
            Stmt::If { then, else_, .. } => {
                if has_escaping_break(then, label, forbid_unlabeled, depth + 1)
                    || has_escaping_break(else_, label, forbid_unlabeled, depth + 1)
                {
                    return true;
                }
            }
            Stmt::Nested(b)
            | Stmt::Synchronized { body: b, .. }
            | Stmt::ComposeKey { body: b, .. } => {
                if has_escaping_break(b, label, forbid_unlabeled, depth + 1) {
                    return true;
                }
            }
            Stmt::While { body: b, .. }
            | Stmt::DoWhile { body: b, .. }
            | Stmt::ForEach { body: b, .. }
            | Stmt::ForIn { body: b, .. } => {
                // Unlabeled `break` inside a nested loop targets that loop, not an outer switch.
                if label.is_some() && has_escaping_break(b, label, false, depth + 1) {
                    return true;
                }
            }
            Stmt::For { init, body, .. } => {
                if label.is_some()
                    && (has_escaping_break(init, label, false, depth + 1)
                        || has_escaping_break(body, label, false, depth + 1))
                {
                    return true;
                }
            }
            Stmt::Switch { cases, .. } => {
                if label.is_some()
                    && cases
                        .iter()
                        .any(|c| has_escaping_break(&c.body, label, false, depth + 1))
                {
                    return true;
                }
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } if has_escaping_break(body, label, forbid_unlabeled, depth + 1)
                || catches
                    .iter()
                    .any(|c| has_escaping_break(&c.body, label, forbid_unlabeled, depth + 1))
                || finally
                    .as_deref()
                    .is_some_and(|f| has_escaping_break(f, label, forbid_unlabeled, depth + 1)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Checks whether every normal-completing path through `list` ends with a sinkable `v = e_i;`
/// (returning the count of sink sites, or `None` if any path cannot be sunk).
fn can_sink_list(
    list: &[Stmt],
    v: LocalId,
    ret: &JType,
    in_try: bool,
    depth: usize,
) -> Option<usize> {
    if depth > WALK_DEPTH {
        return None;
    }
    let last = list.last()?;
    if !dexrs_ast::can_complete_normally(list) {
        return Some(0);
    }
    can_sink_stmt(last, v, ret, in_try, depth + 1)
}

fn can_sink_stmt(s: &Stmt, v: LocalId, ret: &JType, in_try: bool, depth: usize) -> Option<usize> {
    if depth > WALK_DEPTH {
        return None;
    }
    if let Some(val) = is_assign_to(s, v) {
        if in_try && !no_throwing_return_conv(&val.ty, ret) {
            return None;
        }
        return Some(1);
    }
    match s {
        Stmt::If { then, else_, .. } => {
            if else_.is_empty() {
                return None;
            }
            let a = can_sink_list(then, v, ret, in_try, depth + 1)?;
            let b = can_sink_list(else_, v, ret, in_try, depth + 1)?;
            Some(a.saturating_add(b))
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
        } => {
            if !resources.is_empty() || finally.is_some() {
                return None;
            }
            let mut total = can_sink_list(body, v, ret, true, depth + 1)?;
            for c in catches {
                total = total.saturating_add(can_sink_list(&c.body, v, ret, in_try, depth + 1)?);
            }
            Some(total)
        }
        Stmt::Nested(body) | Stmt::Synchronized { body, .. } => {
            can_sink_list(body, v, ret, in_try, depth + 1)
        }
        Stmt::Labeled { label, stmt } => {
            if has_escaping_break(std::slice::from_ref(stmt), Some(*label), false, 0) {
                return None;
            }
            can_sink_stmt(stmt, v, ret, in_try, depth + 1)
        }
        Stmt::Switch { cases, .. } => {
            if !cases.iter().any(|c| c.labels.is_empty()) {
                // Without `default`, the switch can skip every case and complete normally.
                return None;
            }
            let mut total = 0usize;
            for (ci, case) in cases.iter().enumerate() {
                let body = &case.body;
                if body.is_empty() {
                    // Empty fallthrough case into the next group (allowed except on the last case).
                    if ci + 1 == cases.len() {
                        return None;
                    }
                    continue;
                }
                if !dexrs_ast::can_complete_normally(body) {
                    // Already ends in `return`/`throw` OR ends in `v = e; break;`.
                    if matches!(body.last(), Some(Stmt::Break(None))) {
                        let prefix = body.get(..body.len().saturating_sub(1))?;
                        if has_escaping_break(prefix, None, true, 0) {
                            return None;
                        }
                        total =
                            total.saturating_add(can_sink_list(prefix, v, ret, in_try, depth + 1)?);
                    } else if has_escaping_break(body, None, true, 0) {
                        return None;
                    }
                } else if ci + 1 == cases.len() {
                    // Last case group falling off the end of the switch.
                    if has_escaping_break(body, None, true, 0) {
                        return None;
                    }
                    total = total.saturating_add(can_sink_list(body, v, ret, in_try, depth + 1)?);
                } else {
                    // Non-empty fallthrough into next case.
                    return None;
                }
            }
            Some(total)
        }
        _ => None,
    }
}

/// Applies return sinking to `list` (already verified by [`can_sink_list`]).
fn sink_list(list: &mut [Stmt], v: LocalId, depth: usize) {
    if depth > WALK_DEPTH || !dexrs_ast::can_complete_normally(list) {
        return;
    }
    if let Some(last) = list.last_mut() {
        sink_stmt(last, v, depth + 1);
    }
}

fn sink_stmt(s: &mut Stmt, v: LocalId, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    if let Stmt::Expr(Expr {
        kind:
            ExprKind::Assign {
                target,
                op: None,
                value,
            },
        ..
    }) = s
    {
        if matches!(target.kind, ExprKind::Local(l) if l == v) {
            let val = std::mem::replace(
                value,
                Box::new(Expr::lit(dexrs_ast::Literal::Null, JType::Null)),
            );
            *s = Stmt::Return(Some(*val));
            return;
        }
    }
    match s {
        Stmt::If { then, else_, .. } => {
            sink_list(then, v, depth + 1);
            sink_list(else_, v, depth + 1);
        }
        Stmt::Try { body, catches, .. } => {
            sink_list(body, v, depth + 1);
            for c in catches {
                sink_list(&mut c.body, v, depth + 1);
            }
        }
        Stmt::Nested(body) | Stmt::Synchronized { body, .. } => {
            sink_list(body, v, depth + 1);
        }
        Stmt::Labeled { stmt, .. } => sink_stmt(stmt, v, depth + 1),
        Stmt::Switch { cases, .. } => {
            let n = cases.len();
            for (ci, case) in cases.iter_mut().enumerate() {
                if case.body.is_empty() {
                    continue;
                }
                if matches!(case.body.last(), Some(Stmt::Break(None))) {
                    case.body.pop();
                    sink_list(&mut case.body, v, depth + 1);
                } else if ci + 1 == n && dexrs_ast::can_complete_normally(&case.body) {
                    sink_list(&mut case.body, v, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// Removes a bare `T v;` declaration (no initializer) when `v` has no remaining uses in `stmts`.
fn drop_dead_decl(stmts: &mut Vec<Stmt>, v: LocalId, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    stmts.retain(|s| !matches!(s, Stmt::Declare { local, init: None } if *local == v));
    for s in stmts.iter_mut() {
        match s {
            Stmt::If { then, else_, .. } => {
                drop_dead_decl(then, v, depth + 1);
                drop_dead_decl(else_, v, depth + 1);
            }
            Stmt::Nested(b)
            | Stmt::While { body: b, .. }
            | Stmt::DoWhile { body: b, .. }
            | Stmt::ForEach { body: b, .. }
            | Stmt::ForIn { body: b, .. }
            | Stmt::Synchronized { body: b, .. }
            | Stmt::ComposeKey { body: b, .. } => drop_dead_decl(b, v, depth + 1),
            Stmt::For { init, body, .. } => {
                drop_dead_decl(init, v, depth + 1);
                drop_dead_decl(body, v, depth + 1);
            }
            Stmt::Labeled { stmt, .. } => {
                if let Stmt::Nested(b) = &mut **stmt {
                    drop_dead_decl(b, v, depth + 1);
                }
            }
            Stmt::Try {
                body,
                catches,
                finally,
                ..
            } => {
                drop_dead_decl(body, v, depth + 1);
                for c in catches {
                    drop_dead_decl(&mut c.body, v, depth + 1);
                }
                if let Some(f) = finally {
                    drop_dead_decl(f, v, depth + 1);
                }
            }
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    drop_dead_decl(&mut c.body, v, depth + 1);
                }
            }
            _ => {}
        }
    }
}

fn rewrite_body(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let Some(ret) = cx.ret_type().cloned() else {
        return false;
    };
    if ret == JType::VOID {
        return false;
    }
    let local_count = cx.locals.len();
    let (uses, walked) = walk::local_uses_in(stmts, local_count);
    if !cx.charge(walked.nodes as u64 + 1) || walked.truncated {
        return false;
    }
    // Kotlin local delegated properties (`val/var x by delegate`) invoke getter/setter
    // methods on read and write, so sinking `x = e; return x;` would drop observable calls.
    let mut delegated = std::collections::BTreeSet::new();
    let del_walk = walk::for_each_stmt(stmts, &mut |s| {
        if let Stmt::Declare {
            local,
            init:
                Some(Expr {
                    kind: ExprKind::LocalDelegate(_),
                    ..
                }),
        } = s
        {
            delegated.insert(*local);
        }
    });
    if !cx.charge(del_walk.nodes as u64 + 1) || del_walk.truncated {
        return false;
    }
    let mut sunk_vars = Vec::new();
    let (changed, _) = rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
        if matches!(at.kind, ListKind::Lambda | ListKind::ForInit) || list.len() < 2 {
            return false;
        }
        let Some(Stmt::Return(Some(Expr {
            kind: ExprKind::Local(v),
            ..
        }))) = list.last()
        else {
            return false;
        };
        let v = *v;
        if delegated.contains(&v) || uses.get(v.index()).is_none_or(|u| u.in_lambda) {
            return false;
        }
        // Refuse when `return v;` performs implicit boxing or unboxing (`int` -> `Object`
        // or `Integer` -> `int`): sinking would duplicate or move the conversion call.
        if cx
            .local_type(v)
            .is_none_or(|vt| !no_throwing_return_conv(vt, &ret))
        {
            return false;
        }
        let prev_idx = list.len() - 2;
        let Some(prev) = list.get(prev_idx) else {
            return false;
        };
        let Some(sites) = can_sink_stmt(prev, v, &ret, false, 0) else {
            return false;
        };
        if sites == 0 {
            return false;
        }
        if let Some(prev_mut) = list.get_mut(prev_idx) {
            sink_stmt(prev_mut, v, 0);
        }
        list.pop();
        sunk_vars.push(v);
        true
    });
    if changed {
        let (after, after_walked) = walk::local_uses_in(stmts, local_count);
        if !after_walked.truncated {
            for v in sunk_vars {
                if after
                    .get(v.index())
                    .is_some_and(|u| u.reads == 0 && u.writes == 0 && !u.in_lambda)
                {
                    drop_dead_decl(stmts, v, 0);
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{CatchClause, Literal};

    fn assign(v: LocalId, e: Expr) -> Stmt {
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(v, e.ty.clone())),
                op: None,
                value: Box::new(e),
            },
            JType::INT,
        ))
    }

    #[test]
    fn sinks_return_into_try_and_refuses_unboxing_or_finally() {
        let v = LocalId(0);
        let obj = JType::class(dexrs_model::TypeId(0));
        let exc = JType::class(dexrs_model::TypeId(1));

        // Positive: `try { v = 1; } catch (E e) { throw e; } return v;` in an `int` method.
        let try_ok = Stmt::Try {
            resources: Vec::new(),
            body: vec![assign(v, Expr::lit(Literal::Int(1), JType::INT))],
            catches: vec![CatchClause {
                types: vec![exc.clone()],
                param: LocalId(1),
                body: vec![Stmt::Throw(Expr::local(LocalId(1), exc.clone()))],
            }],
            finally: None,
        };
        assert_eq!(can_sink_stmt(&try_ok, v, &JType::INT, false, 0), Some(1));
        let mut s = try_ok;
        sink_stmt(&mut s, v, 0);
        assert!(matches!(
            s,
            Stmt::Try { ref body, .. } if matches!(body.as_slice(), [Stmt::Return(Some(_))])
        ));

        // Negative 1: reference assigned inside `try` in a primitive `int` method (unboxing could throw).
        let try_unbox = Stmt::Try {
            resources: Vec::new(),
            body: vec![assign(v, Expr::local(LocalId(2), obj))],
            catches: vec![CatchClause {
                types: vec![exc.clone()],
                param: LocalId(1),
                body: vec![Stmt::Throw(Expr::local(LocalId(1), exc.clone()))],
            }],
            finally: None,
        };
        assert_eq!(can_sink_stmt(&try_unbox, v, &JType::INT, false, 0), None);

        // Negative 2: `try` with `finally` is refused.
        let try_fin = Stmt::Try {
            resources: Vec::new(),
            body: vec![assign(v, Expr::lit(Literal::Int(1), JType::INT))],
            catches: Vec::new(),
            finally: Some(vec![Stmt::Expr(Expr::lit(Literal::Int(0), JType::INT))]),
        };
        assert_eq!(can_sink_stmt(&try_fin, v, &JType::INT, false, 0), None);
    }
}
