//! The multi-catch pass (`docs/DECOMPILE.md` §8.1): folds javac's desugared multi-catch
//! handlers (`catch (A e) { v = e; } catch (B e) { v = e; } .. T(v)`) into
//! `catch (A | B e) { T(e) }`.
//!
//! When a `try` body cannot complete normally (every path returns, throws, breaks, or
//! continues) and a contiguous run of two or more `catch` clauses are the only clauses that
//! can complete normally, each consisting solely of `v = param;` for the same local `v`
//! whose only writes are those assignments and whose only reads lie in the statements `T`
//! following the `try`, the clauses are merged into one multi-catch `catch (A | B .. e)`
//! containing `T` (with `v` replaced by `e` when `v`'s declared type equals the LUB of the
//! catch types, or initialised via `V v = e;` otherwise).
//!
//! Exact:
//! - No `finally` or try-with-resources is crossed.
//! - The merged catches are contiguous, so handler dispatch order is unchanged.
//! - Every pair of merged catch types is unrelated under subtyping (JLS §14.20).
//! - `v` is neither captured by a lambda nor a Kotlin local delegated property.
//!
//! # Termination
//!
//! Every rewrite removes at least one `catch` clause and moves the trailing statements out
//! of the enclosing list.

use std::collections::BTreeSet;

use dexrs_ast::{CatchClause, Expr, ExprKind, JType, LocalId, LocalRole, NameHint, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::Subtype;

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, any_stmt, hint_of, rewrite_lists};
use crate::typing::Typed;
use crate::walk::{self, WALK_DEPTH};

/// Folds `catch (A e) { v = e; } catch (B e) { v = e; } T(v)` into `catch (A | B e) { T(e) }`.
pub(crate) struct MultiCatch;

impl Pass for MultiCatch {
    fn name(&self) -> &'static str {
        "multi-catch"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_multi_catch_candidate(&m.body.stmts),
            |m| has_multi_catch_candidate(&m.body.stmts),
            rewrite_body,
        )
    }
}

fn has_multi_catch_candidate(stmts: &[Stmt]) -> bool {
    any_stmt(
        stmts,
        |s| matches!(s, Stmt::Try { catches, finally: None, resources, .. } if resources.is_empty() && catches.len() >= 2),
    )
}

/// If `clause` has body `[v = param;]`, returns `Some(v)`.
fn catch_assign_target(clause: &CatchClause) -> Option<LocalId> {
    let [
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }),
    ] = clause.body.as_slice()
    else {
        return None;
    };
    let lhs = walk::as_local(target)?;
    let rhs = walk::as_local(value)?;
    (rhs == clause.param && lhs != rhs).then_some(lhs)
}

/// Replaces every read/reference of `from` with `to` in `stmts`.
fn replace_local(stmts: &mut Vec<Stmt>, from: LocalId, to: LocalId, new_ty: &JType) {
    walk::rewrite_exprs(stmts, |e| {
        if matches!(e.kind, ExprKind::Local(l) if l == from) {
            e.kind = ExprKind::Local(to);
            e.ty = new_ty.clone();
            return true;
        }
        false
    });
}

/// Drops bare `T v;` declarations with no initialiser for `v`.
fn drop_bare_decl(stmts: &mut Vec<Stmt>, v: LocalId, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    stmts.retain(|s| !matches!(s, Stmt::Declare { local, init: None } if *local == v));
    for s in stmts.iter_mut() {
        drop_bare_decl_stmt(s, v, depth + 1);
    }
}

fn drop_bare_decl_stmt(s: &mut Stmt, v: LocalId, depth: usize) {
    if depth > WALK_DEPTH {
        return;
    }
    walk::stmt_parts_mut(s, &mut |part| match part {
        walk::PartMut::Stmts(list) => drop_bare_decl(list, v, depth + 1),
        walk::PartMut::Stmt(inner) => drop_bare_decl_stmt(inner, v, depth + 1),
        walk::PartMut::Expr(_) => {}
    });
}

fn rewrite_body(cx: &mut Cx<'_>, stmts: &mut Vec<Stmt>) -> bool {
    let local_count = cx.locals.len();
    let (uses, walked) = walk::local_uses_in(stmts, local_count);
    if !cx.charge(walked.nodes as u64 + 1) || walked.truncated {
        return false;
    }
    let mut delegated = BTreeSet::new();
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

    let mut dropped_vars: Vec<LocalId> = Vec::new();
    let mut param_updates: Vec<(LocalId, JType, Option<NameHint>)> = Vec::new();

    let (changed, _) = rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
        if matches!(
            at.kind,
            ListKind::Lambda | ListKind::ForInit | ListKind::Case
        ) || list.len() < 2
        {
            return false;
        }
        let mut any = false;
        let mut k = 0;
        while k + 1 < list.len() {
            let candidate = {
                let Some(Stmt::Try {
                    resources,
                    body,
                    catches,
                    finally,
                }) = list.get(k)
                else {
                    k += 1;
                    continue;
                };
                if !resources.is_empty()
                    || finally.is_some()
                    || catches.len() < 2
                    || dexrs_ast::can_complete_normally(body)
                {
                    k += 1;
                    continue;
                }
                let fall: Vec<usize> = catches
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| dexrs_ast::can_complete_normally(&c.body))
                    .map(|(i, _)| i)
                    .collect();
                if fall.len() < 2
                    || !fall
                        .windows(2)
                        .all(|w| matches!(w, [a, b] if *b == a.saturating_add(1)))
                {
                    k += 1;
                    continue;
                }
                let mut target_var: Option<LocalId> = None;
                let mut all_match = true;
                for &ci in &fall {
                    let Some(v) = catches.get(ci).and_then(catch_assign_target) else {
                        all_match = false;
                        break;
                    };
                    match target_var {
                        None => target_var = Some(v),
                        Some(prev) if prev == v => {}
                        Some(_) => {
                            all_match = false;
                            break;
                        }
                    }
                }
                let Some(v) = target_var.filter(|_| all_match) else {
                    k += 1;
                    continue;
                };
                if delegated.contains(&v)
                    || cx
                        .locals
                        .get(v.index())
                        .is_none_or(|d| d.role != LocalRole::Var || d.is_final)
                {
                    k += 1;
                    continue;
                }
                let Some(uv) = uses.get(v.index()) else {
                    k += 1;
                    continue;
                };
                if uv.in_lambda || uv.writes != fall.len() as u32 {
                    k += 1;
                    continue;
                }
                let tail = list.get(k + 1..).unwrap_or_default();
                let (tail_uses, tail_w) = walk::local_uses_in(tail, local_count);
                if tail_w.truncated
                    || tail_uses
                        .get(v.index())
                        .is_none_or(|tu| tu.reads != uv.reads)
                {
                    k += 1;
                    continue;
                }
                // Collect and validate catch types (JLS §14.20: distinct, pairwise unrelated classes).
                let mut all_types: Vec<JType> = Vec::new();
                let mut types_ok = true;
                for &ci in &fall {
                    let Some(c) = catches.get(ci) else {
                        types_ok = false;
                        break;
                    };
                    for t in &c.types {
                        if !matches!(t, JType::Class { args, .. } if args.is_empty())
                            || all_types.iter().any(|o| crate::typing::same_type(o, t))
                        {
                            types_ok = false;
                            break;
                        }
                        all_types.push(t.clone());
                    }
                    if !types_ok {
                        break;
                    }
                }
                if !types_ok || all_types.len() < 2 {
                    k += 1;
                    continue;
                }
                let mut unrelated = true;
                'pairs: for (i, a) in all_types.iter().enumerate() {
                    for b in all_types.iter().skip(i + 1) {
                        if cx.subtype(a, b) != Subtype::No || cx.subtype(b, a) != Subtype::No {
                            unrelated = false;
                            break 'pairs;
                        }
                    }
                }
                if !unrelated {
                    k += 1;
                    continue;
                }
                let Some(v_ty) = cx.local_type(v).cloned() else {
                    k += 1;
                    continue;
                };
                if !all_types
                    .iter()
                    .all(|t| cx.subtype(t, &v_ty) == Subtype::Yes)
                {
                    k += 1;
                    continue;
                }
                let Some(first_ty) = all_types.first().cloned() else {
                    k += 1;
                    continue;
                };
                let lub: Typed = cx.with_typer(|typer| {
                    let mut acc = Typed::sure(first_ty);
                    for t in all_types.iter().skip(1) {
                        let next = typer.lub(&acc.ty, t);
                        acc = Typed {
                            ty: next.ty,
                            sure: acc.sure && next.sure,
                        };
                    }
                    acc
                });
                if !lub.sure || cx.subtype(&lub.ty, &v_ty) != Subtype::Yes {
                    k += 1;
                    continue;
                }
                let Some(&first_ci) = fall.first() else {
                    k += 1;
                    continue;
                };
                let Some(first_param) = catches.get(first_ci).map(|c| c.param) else {
                    k += 1;
                    continue;
                };
                // Avoid shadowing any program-named local declared inside `tail`.
                let param_hint = hint_of(&cx.locals, cx.symbols(), first_param);
                if let Some(p_name) = param_hint {
                    let Some(inside) = crate::tidy::util::declared_deep(tail) else {
                        k += 1;
                        continue;
                    };
                    if inside
                        .iter()
                        .any(|l| hint_of(&cx.locals, cx.symbols(), *l) == Some(p_name))
                    {
                        k += 1;
                        continue;
                    }
                }
                let exact_lub = crate::typing::same_type(&lub.ty, &v_ty);
                let v_hint = cx.locals.get(v.index()).and_then(|d| d.name_hint.clone());
                Some((
                    fall,
                    v,
                    v_ty,
                    all_types,
                    first_param,
                    lub.ty,
                    exact_lub,
                    v_hint,
                ))
            };

            let Some((fall, v, _v_ty, all_types, first_param, lub_ty, exact_lub, v_hint)) =
                candidate
            else {
                k += 1;
                continue;
            };

            let mut tail: Vec<Stmt> = list.drain((k + 1)..).collect();
            let Some(&first_ci) = fall.first() else {
                break;
            };
            let last_ci = fall.last().copied().unwrap_or(first_ci);
            if let Some(Stmt::Try { catches, .. }) = list.get_mut(k) {
                if exact_lub {
                    replace_local(&mut tail, v, first_param, &lub_ty);
                    dropped_vars.push(v);
                } else {
                    tail.insert(
                        0,
                        Stmt::Declare {
                            local: v,
                            init: Some(Expr::local(first_param, lub_ty.clone())),
                        },
                    );
                    dropped_vars.push(v);
                }
                let merged = CatchClause {
                    types: all_types,
                    param: first_param,
                    body: tail,
                };
                catches.splice(first_ci..=last_ci, std::iter::once(merged));
                param_updates.push((first_param, lub_ty, v_hint));
                any = true;
            }
            break;
        }
        any
    });

    if changed {
        for (param, ty, v_hint) in param_updates {
            if let Some(decl) = cx.locals.to_mut().get_mut(param.index()) {
                decl.ty = ty;
                if decl.name_hint.is_none() {
                    decl.name_hint = v_hint;
                }
            }
        }
        for v in dropped_vars {
            drop_bare_decl(stmts, v, 0);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assign_expr(lhs: LocalId, rhs: LocalId, ty: &JType) -> Expr {
        Expr::synth(
            ExprKind::Assign {
                target: Box::new(Expr::local(lhs, ty.clone())),
                op: None,
                value: Box::new(Expr::local(rhs, ty.clone())),
            },
            ty.clone(),
        )
    }

    #[test]
    fn catch_assign_target_matches_param_copy_and_rejects_other_shapes() {
        let v = LocalId(1);
        let p = LocalId(2);
        let ty = JType::INT;
        let ok = CatchClause {
            types: vec![ty.clone()],
            param: p,
            body: vec![Stmt::Expr(assign_expr(v, p, &ty))],
        };
        assert_eq!(catch_assign_target(&ok), Some(v));

        let self_assign = CatchClause {
            types: vec![ty.clone()],
            param: p,
            body: vec![Stmt::Expr(assign_expr(p, p, &ty))],
        };
        assert_eq!(catch_assign_target(&self_assign), None);

        let two_stmts = CatchClause {
            types: vec![ty.clone()],
            param: p,
            body: vec![Stmt::Expr(assign_expr(v, p, &ty)), Stmt::Break(None)],
        };
        assert_eq!(catch_assign_target(&two_stmts), None);
    }
}
