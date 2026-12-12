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

use std::collections::{BTreeMap, BTreeSet};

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

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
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
/// `stmt` at index `pos` in the enclosing list, caching `local_uses_in` per `(pos, child_slot)`
/// so many bare declarations targeting the same compound statement scan each child body once.
/// Returns `true` if `v = rhs;` was promoted to `T v = rhs;`.
fn narrow_into_stmt(
    stmt: &mut Stmt,
    pos: usize,
    v: LocalId,
    total: LocalUses,
    local_count: usize,
    cache: &mut BTreeMap<(usize, usize), Option<Vec<LocalUses>>>,
) -> bool {
    let mut cur = stmt;
    while let Stmt::Labeled { stmt: inner, .. } = cur {
        cur = inner;
    }
    let mut try_body = |slot: usize, body: &mut Vec<Stmt>| -> bool {
        let entry = cache.entry((pos, slot)).or_insert_with(|| {
            let (u, w) = walk::local_uses_in(body, local_count);
            (!w.truncated).then_some(u)
        });
        let Some(u) = entry.as_ref() else {
            return false;
        };
        let Some(bu) = u.get(v.index()) else {
            return false;
        };
        if bu.reads == total.reads && bu.writes == total.writes && !bu.in_lambda {
            return promote_first_assign(body, v);
        }
        false
    };
    match cur {
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::ForIn { body, .. }
        | Stmt::Nested(body)
        | Stmt::Synchronized { body, .. } => try_body(0, body),
        Stmt::If { then, else_, .. } => try_body(0, then) || try_body(1, else_),
        Stmt::Try { body, catches, .. } => {
            if try_body(0, body) {
                return true;
            }
            for (ci, c) in catches.iter_mut().enumerate() {
                if try_body(ci + 1, &mut c.body) {
                    return true;
                }
            }
            false
        }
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
    // Collect eligible bare declarations in `list` first; if none, skip all scans.
    let mut candidates: Vec<(usize, LocalId, LocalUses)> = Vec::new();
    for (d, s) in list.iter().enumerate() {
        let Stmt::Declare {
            local: v,
            init: None,
        } = s
        else {
            continue;
        };
        let v = *v;
        let Some(&total) = uses.get(v.index()) else {
            continue;
        };
        let ok = !delegated.contains(&v)
            && decl_counts.get(v.index()).copied() == Some(1)
            && cx.locals.get(v.index()).is_some_and(|dl| !dl.is_final)
            && total.writes >= 1
            && !total.in_lambda;
        if ok {
            candidates.push((d, v, total));
        }
    }
    if candidates.is_empty() {
        return false;
    }

    // One linear scan over `list` finds the first statement after each bare declaration `d`
    // that mentions its local `v` (matching `mentions_in`, including `w.truncated`).
    let mut decl_pos: Vec<u32> = vec![u32::MAX; local_count];
    let mut first_use: Vec<u32> = vec![u32::MAX; local_count];
    let mut min_d = usize::MAX;
    for &(d, v, _) in &candidates {
        if let Some(slot) = decl_pos.get_mut(v.index()) {
            *slot = u32::try_from(d).unwrap_or(u32::MAX);
        }
        min_d = min_d.min(d);
    }
    let mut remaining = candidates.len();
    for (idx, s) in list.iter().enumerate().skip(min_d.saturating_add(1)) {
        if remaining == 0 {
            break;
        }
        let idx_u32 = u32::try_from(idx).unwrap_or(u32::MAX);
        let w = walk::for_each_expr(std::slice::from_ref(s), &mut |x| {
            if let Some(l) = walk::as_local(x) {
                let li = l.index();
                if let (Some(&dp), Some(fu)) = (decl_pos.get(li), first_use.get_mut(li)) {
                    if dp < idx_u32 && *fu == u32::MAX {
                        *fu = idx_u32;
                        remaining = remaining.saturating_sub(1);
                    }
                }
            }
        });
        if w.truncated {
            for &(d, v, _) in &candidates {
                if d < idx {
                    if let Some(fu) = first_use.get_mut(v.index()) {
                        if *fu == u32::MAX {
                            *fu = idx_u32;
                            remaining = remaining.saturating_sub(1);
                        }
                    }
                }
            }
        }
    }

    let mut changed = false;
    let mut removed = vec![false; list.len()];
    let mut body_uses_cache: BTreeMap<(usize, usize), Option<Vec<LocalUses>>> = BTreeMap::new();
    for (d, v, total) in candidates {
        let Some(&fu) = first_use.get(v.index()) else {
            continue;
        };
        if fu == u32::MAX {
            continue;
        }
        let pos = fu as usize;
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
                    continue;
                };
                *slot = Stmt::Declare {
                    local: v,
                    init: Some(*value),
                };
                if let Some(r) = removed.get_mut(d) {
                    *r = true;
                }
                changed = true;
                continue;
            }
        }
        // Case B: ALL uses of `v` in the method lie inside one child body of `list[pos]`.
        if let Some(target_stmt) = list.get_mut(pos) {
            if narrow_into_stmt(
                target_stmt,
                pos,
                v,
                total,
                local_count,
                &mut body_uses_cache,
            ) {
                if let Some(r) = removed.get_mut(d) {
                    *r = true;
                }
                changed = true;
            }
        }
    }
    if changed {
        let mut idx = 0usize;
        list.retain(|_| {
            let keep = !removed.get(idx).copied().unwrap_or(false);
            idx += 1;
            keep
        });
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
