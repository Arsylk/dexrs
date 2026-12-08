//! Declaration narrowing and widened `for` initialisers (`docs/DECOMPILE.md` §8.1).
//!
//! Two complementary rewrites that unlock idiomatic `for` and enhanced `for-each` loops:
//!
//! 1. **Declaration narrowing**: a bare declaration `T v;` whose unique uses all lie inside
//!    a single following compound statement body (or later in the same list), where the first
//!    statement mentioning `v` in that body is a plain assignment `v = rhs;` (`rhs` not
//!    mentioning `v`), is removed and `v = rhs;` becomes `T v = rhs;`. This removes
//!    hoisted element declarations (`Constructor<?> c; while (i < n) { c = arr[i]; .. }`)
//!    so `for` loops and enhanced `for-each` fire on the next round.
//! 2. **Widened `for` init**: `init; Q...; while (c) { body; update; }` where `Q...` are
//!    quiet non-throwing statements that neither read nor write the loop variable and whose
//!    written locals `init` does not read, and `init`'s RHS is simple and pure, becomes
//!    `Q...; for (init; c; update) { body }`.
//!
//! # Termination
//!
//! Declaration narrowing strictly removes a bare `Stmt::Declare { init: None }`; widened
//! `for` init strictly replaces a `Stmt::While` with a `Stmt::For`.

use std::collections::BTreeSet;

use dexrs_ast::{Expr, ExprKind, LocalId, Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::expr::for_loop::{continues_loop, declared_locals};
use crate::expr::util::{mentions, mentions_in};
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, any_stmt, rewrite_lists};
use crate::walk::{self, LocalUses};

/// Narrows bare `T v;` declarations into the body/assignment that uses them, and pulls quiet
/// loop initialisers across quiet intervening statements into `for` loops.
pub(crate) struct NarrowDecls;

impl Pass for NarrowDecls {
    fn name(&self) -> &'static str {
        "narrow declarations"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |m| has_candidate(&m.body.stmts),
            rewrite_body,
        )
    }
}

fn has_candidate(stmts: &[Stmt]) -> bool {
    any_stmt(stmts, |s| {
        matches!(s, Stmt::Declare { init: None, .. } | Stmt::While { .. })
    })
}

/// Whether `e` is a simple, pure, non-throwing expression that can safely move across other
/// quiet statements.
fn is_simple_pure(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::This | ExprKind::ClassLit(_)
    )
}

/// Whether `s` is a quiet, non-throwing statement that a simple `for` initialiser can move
/// past, returning the local it declares or writes (if any).
fn quiet_bridge_local(s: &Stmt) -> Option<LocalId> {
    match s {
        Stmt::Declare { local, init: None } => Some(*local),
        Stmt::Declare {
            local,
            init: Some(e),
        } if is_simple_pure(e) => Some(*local),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) if is_simple_pure(value) => walk::as_local(target),
        _ => None,
    }
}

/// The local an update statement assigns (matching `expr::for_loop::updated_local`).
fn updated_local(s: &Stmt) -> Option<LocalId> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    match &e.kind {
        ExprKind::Unary { op, e: x } if op.is_increment() => walk::as_local(x),
        ExprKind::Assign { target, .. } => walk::as_local(target),
        _ => None,
    }
}

/// If `s` is `T l = rhs;` or `l = rhs;`, returns `(l, rhs)`.
fn init_local_and_rhs(s: &Stmt) -> Option<(LocalId, &Expr)> {
    match s {
        Stmt::Declare {
            local,
            init: Some(rhs),
        } => Some((*local, rhs)),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => Some((walk::as_local(target)?, value)),
        _ => None,
    }
}

/// If `s` is a plain assignment `v = rhs;` with `!mentions(rhs, v)`, converts it in-place to
/// `T v = rhs;` and returns `true`.
fn promote_first_assign(body: &mut [Stmt], v: LocalId) -> bool {
    let Some(pos) = body
        .iter()
        .position(|s| mentions_in(std::slice::from_ref(s), v))
    else {
        return false;
    };
    let Some(slot) = body.get_mut(pos) else {
        return false;
    };
    let is_plain_assign = matches!(
        slot,
        Stmt::Expr(Expr {
            kind: ExprKind::Assign {
                target,
                op: None,
                value,
            },
            ..
        }) if walk::as_local(target) == Some(v) && !mentions(value, v)
    );
    if !is_plain_assign {
        return false;
    }
    let Stmt::Expr(Expr {
        kind: ExprKind::Assign { value, .. },
        ..
    }) = std::mem::replace(slot, Stmt::Break(None))
    else {
        return false;
    };
    *slot = Stmt::Declare {
        local: v,
        init: Some(*value),
    };
    true
}

/// Tries to narrow `v` (whose entire method uses are `total`) into one direct child body of
/// `stmt`. Returns `true` if `v = rhs;` was promoted to `T v = rhs;`.
fn narrow_into_stmt(stmt: &mut Stmt, v: LocalId, total: LocalUses, local_count: usize) -> bool {
    let try_body = |body: &mut Vec<Stmt>| -> bool {
        let (u, w) = walk::local_uses_in(body, local_count);
        if w.truncated {
            return false;
        }
        let Some(bu) = u.get(v.index()) else {
            return false;
        };
        if bu.reads == total.reads && bu.writes == total.writes && !bu.in_lambda {
            return promote_first_assign(body, v);
        }
        false
    };
    match stmt {
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::ForIn { body, .. }
        | Stmt::Nested(body)
        | Stmt::Synchronized { body, .. } => try_body(body),
        Stmt::If { then, else_, .. } => try_body(then) || try_body(else_),
        Stmt::Try { body, catches, .. } => {
            if try_body(body) {
                return true;
            }
            for c in catches {
                if try_body(&mut c.body) {
                    return true;
                }
            }
            false
        }
        Stmt::Labeled { stmt, .. } => narrow_into_stmt(stmt, v, total, local_count),
        _ => false,
    }
}

/// Narrows bare `T v;` declarations in `list` into a following statement body or same-list
/// assignment.
fn narrow_list(
    cx: &Cx<'_>,
    list: &mut Vec<Stmt>,
    uses: &[LocalUses],
    decl_counts: &[u32],
    delegated: &BTreeSet<LocalId>,
    local_count: usize,
) -> bool {
    let mut changed = false;
    let mut d = 0;
    while d < list.len() {
        let Some(Stmt::Declare {
            local: v,
            init: None,
        }) = list.get(d)
        else {
            d += 1;
            continue;
        };
        let v = *v;
        let Some(&total) = uses.get(v.index()) else {
            d += 1;
            continue;
        };
        let ok = !delegated.contains(&v)
            && decl_counts.get(v.index()).copied() == Some(1)
            && cx.locals.get(v.index()).is_some_and(|dl| !dl.is_final)
            && total.writes >= 1
            && !total.in_lambda;
        if !ok {
            d += 1;
            continue;
        }
        // Find the first statement after `d` in `list` that mentions `v`.
        let Some(rel) = list.get(d + 1..).and_then(|rest| {
            rest.iter()
                .position(|s| mentions_in(std::slice::from_ref(s), v))
        }) else {
            d += 1;
            continue;
        };
        let pos = d + 1 + rel;
        // Case A: `list[pos]` itself is `v = rhs;` (same-list merge).
        let same_list = matches!(
            list.get(pos),
            Some(Stmt::Expr(Expr {
                kind: ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
                ..
            })) if walk::as_local(target) == Some(v) && !mentions(value, v)
        );
        if same_list {
            if let Some(slot) = list.get_mut(pos) {
                let Stmt::Expr(Expr {
                    kind: ExprKind::Assign { value, .. },
                    ..
                }) = std::mem::replace(slot, Stmt::Break(None))
                else {
                    d += 1;
                    continue;
                };
                *slot = Stmt::Declare {
                    local: v,
                    init: Some(*value),
                };
                list.remove(d);
                changed = true;
                continue;
            }
        }
        // Case B: ALL uses of `v` in the method lie inside one child body of `list[pos]`.
        if let Some(target_stmt) = list.get_mut(pos) {
            if narrow_into_stmt(target_stmt, v, total, local_count) {
                list.remove(d);
                changed = true;
                continue;
            }
        }
        d += 1;
    }
    changed
}

/// Pulls a single quiet loop initialiser across quiet intervening statements into a `for` loop.
fn widen_for_inits(list: &mut Vec<Stmt>) -> bool {
    const MAX_BRIDGE: usize = 8;
    let mut changed = false;
    let mut k = 0;
    while k < list.len() {
        let Some(Stmt::While { cond, body, label }) = list.get(k) else {
            k += 1;
            continue;
        };
        if matches!(cond.kind, ExprKind::Lit(_)) {
            k += 1;
            continue;
        }
        let mut n_updates = 0;
        let mut updated: Vec<LocalId> = Vec::new();
        for s in body.iter().rev() {
            match updated_local(s) {
                Some(l) if mentions(cond, l) && !updated.contains(&l) => {
                    updated.push(l);
                    n_updates += 1;
                }
                _ => break,
            }
        }
        if n_updates == 0 {
            k += 1;
            continue;
        }
        let split = body.len() - n_updates;
        let (rest, updates) = body.split_at(split);
        if continues_loop(rest, *label) {
            k += 1;
            continue;
        }
        let Some(declared) = declared_locals(body) else {
            k += 1;
            continue;
        };
        if declared
            .iter()
            .any(|d| mentions_in(updates, *d) || mentions(cond, *d))
        {
            k += 1;
            continue;
        }
        // Scan backwards across up to `MAX_BRIDGE` quiet non-interfering statements for one
        // simple initialiser of an updated local.
        let mut bridge_written: Vec<LocalId> = Vec::new();
        let mut found_init: Option<usize> = None;
        for (bridges, j) in (0..k).rev().enumerate() {
            let Some(s) = list.get(j) else { break };
            if let Some((l, rhs)) = init_local_and_rhs(s) {
                if updated.contains(&l)
                    && bridges > 0
                    && is_simple_pure(rhs)
                    && !mentions_in(list.get(j + 1..k).unwrap_or_default(), l)
                    && !bridge_written.iter().any(|bw| mentions(rhs, *bw))
                {
                    found_init = Some(j);
                    break;
                }
            }
            if bridges >= MAX_BRIDGE {
                break;
            }
            let Some(bl) = quiet_bridge_local(s) else {
                break;
            };
            bridge_written.push(bl);
        }
        let Some(init_idx) = found_init else {
            k += 1;
            continue;
        };
        let init_stmt = list.remove(init_idx);
        let while_idx = k - 1;
        let Some(Stmt::While {
            cond,
            mut body,
            label,
        }) = list
            .get_mut(while_idx)
            .map(|s| std::mem::replace(s, Stmt::Break(None)))
        else {
            break;
        };
        let update: Vec<Expr> = body
            .drain(split..)
            .filter_map(|s| match s {
                Stmt::Expr(e) => Some(e),
                _ => None,
            })
            .collect();
        if let Some(slot) = list.get_mut(while_idx) {
            *slot = Stmt::For {
                init: vec![init_stmt],
                cond: Some(cond),
                update,
                body,
                label,
            };
        }
        changed = true;
        k = while_idx + 1;
    }
    changed
}

fn rewrite_body(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let local_count = cx.locals.len();
    let (uses, walked) = walk::local_uses_in(stmts, local_count);
    if !cx.charge(walked.nodes as u64 + 1) || walked.truncated {
        return false;
    }
    let mut decl_counts = vec![0u32; local_count];
    let mut delegated = BTreeSet::new();
    let decl_walk = walk::for_each_stmt(stmts, &mut |s| {
        if let Stmt::Declare { local, init } = s {
            if let Some(c) = decl_counts.get_mut(local.index()) {
                *c = c.saturating_add(1);
            }
            if matches!(
                init,
                Some(Expr {
                    kind: ExprKind::LocalDelegate(_),
                    ..
                })
            ) {
                delegated.insert(*local);
            }
        }
    });
    if !cx.charge(decl_walk.nodes as u64 + 1) || decl_walk.truncated {
        return false;
    }

    let (changed, _) = rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
        if matches!(at.kind, ListKind::ForInit | ListKind::Case) {
            return false;
        }
        let mut c = narrow_list(cx, list, &uses, &decl_counts, &delegated, local_count);
        c |= widen_for_inits(list);
        c
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{JBinOp, JType, JUnOp, Literal};

    fn lt_expr(l: LocalId, r: LocalId) -> Expr {
        Expr::synth(
            ExprKind::Binary {
                op: JBinOp::Lt,
                l: Box::new(Expr::local(l, JType::INT)),
                r: Box::new(Expr::local(r, JType::INT)),
            },
            JType::BOOLEAN,
        )
    }

    fn inc_expr(l: LocalId) -> Expr {
        Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(Expr::local(l, JType::INT)),
            },
            JType::INT,
        )
    }

    #[test]
    fn widen_for_inits_pulls_quiet_init_across_quiet_decl() {
        let i = LocalId(0);
        let acc = LocalId(1);
        let n = LocalId(2);
        let mut list = vec![
            Stmt::Declare {
                local: i,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::Declare {
                local: acc,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            Stmt::While {
                label: None,
                cond: lt_expr(i, n),
                body: vec![Stmt::Expr(inc_expr(i))],
            },
        ];
        assert!(widen_for_inits(&mut list));
        assert_eq!(list.len(), 2);
        assert!(matches!(list.first(), Some(Stmt::Declare { local, .. }) if *local == acc));
        assert!(matches!(list.get(1), Some(Stmt::For { .. })));
    }

    #[test]
    fn widen_for_inits_refuses_interfering_bridge() {
        let i = LocalId(0);
        let n = LocalId(2);
        let mut list = vec![
            Stmt::Declare {
                local: i,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            },
            // Bridge reads `i`: must not move `i = 0` past it.
            Stmt::Declare {
                local: LocalId(3),
                init: Some(Expr::local(i, JType::INT)),
            },
            Stmt::While {
                label: None,
                cond: lt_expr(i, n),
                body: vec![Stmt::Expr(inc_expr(i))],
            },
        ];
        assert!(!widen_for_inits(&mut list));
    }
}
