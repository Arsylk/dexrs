//! Legalise's capture clause: a value captured by a lambda, anonymous or local class is read
//! through a variable assigned once (JLS §15.27.2, §8.1.3); when the captured variable is
//! assigned elsewhere, a fresh `final` copy is declared right before the capturing
//! statement and the capture reads the copy.
//!
//! A variable is effectively final here when it is a parameter never assigned, or a
//! variable assigned exactly once (its initialised declaration or one assignment). The
//! capturing statement must evaluate its expression once (an expression statement, a
//! declaration, a `return`, a `throw`, an `if` condition or a `switch` subject) and assign
//! the variable nowhere outside the capture, so that the copy holds the value the capture
//! sees; a capture that assigns the variable itself is left alone (no copy can express it).

use std::collections::BTreeMap;

use dexrs_ast::{
    Expr, ExprKind, LambdaBody, LocalDecl, LocalId, LocalRole, MemberAst, Stmt, UnitAst,
};
use dexrs_ir::Fuel;
use dexrs_model::ClassId;

use crate::expr::cx::{Cx, rewrite_code};
use crate::expr::for_each::{uses_of, writes};
use crate::expr::for_loop::declared_locals;
use crate::expr::util::{head_expr, head_expr_mut};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// Whether local `l` is effectively final as far as the counts tell.
fn effectively_final(cx: &Cx<'_>, l: LocalId, uses: &[LocalUses]) -> bool {
    let Some(u) = uses.get(l.index()) else {
        return true;
    };
    match cx.locals.get(l.index()).map(|d| d.role) {
        Some(LocalRole::Param | LocalRole::Captured(_)) => u.writes == 0,
        Some(LocalRole::Var) => u.writes <= 1,
        None => true,
    }
}

/// The locals the lambda `e` reads from its enclosing code, and whether it assigns any of
/// them; `None` when a walk was cut short.
fn lambda_captures(e: &Expr) -> Option<(Vec<LocalId>, Vec<LocalId>)> {
    let ExprKind::Lambda { params, body, .. } = &e.kind else {
        return None;
    };
    let stmts: Vec<Stmt> = match body {
        LambdaBody::Expr(b) => vec![Stmt::Expr((**b).clone())],
        LambdaBody::Block(s) => s.clone(),
    };
    let mut own = declared_locals(&stmts)?;
    own.extend(params.iter().copied());
    let mut read: Vec<LocalId> = Vec::new();
    let w = walk::for_each_expr(&stmts, &mut |x| {
        if let Some(l) = walk::as_local(x) {
            if !own.contains(&l) && !read.contains(&l) {
                read.push(l);
            }
        }
    });
    if w.truncated {
        return None;
    }
    let written: Vec<LocalId> = read
        .iter()
        .copied()
        .filter(|l| writes(&stmts, *l))
        .collect();
    Some((read, written))
}

/// Replaces every read of `from` with `to` in lambda `e`'s body.
fn rename_in_lambda(e: &mut Expr, from: LocalId, to: LocalId) {
    walk::rewrite_expr_tree(e, |x| {
        if walk::as_local(x) == Some(from) {
            x.kind = ExprKind::Local(to);
            return true;
        }
        false
    });
}

/// A `final` copy of local `l` (its type and name).
fn copy_decl(cx: &Cx<'_>, l: LocalId) -> Option<LocalDecl> {
    let d = cx.locals.get(l.index())?;
    Some(LocalDecl {
        name_hint: d.name_hint.clone(),
        ty: d.ty.clone(),
        values: Vec::new(),
        is_final: true,
        role: LocalRole::Var,
        origin: d.origin,
        kotlin: d.kotlin.clone(),
    })
}

/// The classes captured locals map to, collected over the bodies and applied after.
type Remaps = Vec<(ClassId, LocalId, LocalId)>;

/// Fixes the captures statement `stmts[k]` makes; returns how many copies it inserted.
fn fix_stmt(
    cx: &mut Cx<'_>,
    stmts: &mut Vec<Stmt>,
    k: usize,
    uses: &[LocalUses],
    class_captures: &BTreeMap<ClassId, Vec<LocalId>>,
    remaps: &mut Remaps,
) -> usize {
    let Some(head) = stmts.get(k).and_then(head_expr) else {
        return 0;
    };
    // What needs a copy: (captured local, lambda index in walk order or class).
    let mut lambda_fixes: Vec<LocalId> = Vec::new();
    let mut class_fixes: Vec<(ClassId, LocalId)> = Vec::new();
    let mut blocked = false;
    walk::for_each_expr_in(head, &mut |x| match &x.kind {
        ExprKind::Lambda { .. } => match lambda_captures(x) {
            Some((read, written)) => {
                for l in read {
                    if !effectively_final(cx, l, uses) {
                        if written.contains(&l) {
                            blocked = true;
                        } else if !lambda_fixes.contains(&l) {
                            lambda_fixes.push(l);
                        }
                    }
                }
            }
            None => blocked = true,
        },
        ExprKind::New { body: Some(c), .. } => {
            for l in class_captures.get(c).into_iter().flatten() {
                if !effectively_final(cx, *l, uses) {
                    class_fixes.push((*c, *l));
                }
            }
        }
        _ => {}
    });
    if let Some(Stmt::LocalClass(c)) = stmts.get(k) {
        for l in class_captures.get(c).into_iter().flatten() {
            if !effectively_final(cx, *l, uses) {
                class_fixes.push((*c, *l));
            }
        }
    }
    if blocked || (lambda_fixes.is_empty() && class_fixes.is_empty()) {
        return 0;
    }
    // The statement may not assign a variable it captures outside the capture.
    let all: Vec<LocalId> = lambda_fixes
        .iter()
        .copied()
        .chain(class_fixes.iter().map(|(_, l)| *l))
        .collect();
    let outside = stmts.get(k).map(|s| strip_lambdas(s.clone()));
    if outside.is_none_or(|s| all.iter().any(|l| writes(std::slice::from_ref(&s), *l))) {
        return 0;
    }
    let mut copies: BTreeMap<LocalId, LocalId> = BTreeMap::new();
    let mut decls: Vec<Stmt> = Vec::new();
    for l in &all {
        if copies.contains_key(l) {
            continue;
        }
        let Some(decl) = copy_decl(cx, *l) else {
            return 0;
        };
        let ty = decl.ty.clone();
        let Some(c) = cx.add_local(decl) else {
            return 0;
        };
        copies.insert(*l, c);
        decls.push(Stmt::Declare {
            local: c,
            init: Some(Expr::local(*l, ty)),
        });
    }
    if let Some(head) = stmts.get_mut(k).and_then(head_expr_mut) {
        walk::rewrite_expr_tree(head, |x| {
            if matches!(x.kind, ExprKind::Lambda { .. }) {
                for l in &lambda_fixes {
                    if let Some(c) = copies.get(l) {
                        rename_in_lambda(x, *l, *c);
                    }
                }
            }
            false
        });
    }
    for (class, l) in &class_fixes {
        if let Some(c) = copies.get(l) {
            remaps.push((*class, *l, *c));
        }
    }
    let n = decls.len();
    stmts.splice(k..k, decls);
    n
}

/// `s` with the bodies of its lambdas emptied (what the statement does outside them).
fn strip_lambdas(mut s: Stmt) -> Stmt {
    walk::stmt_parts_mut(&mut s, &mut |p| {
        if let walk::PartMut::Expr(e) = p {
            walk::rewrite_expr_tree(e, |x| {
                if let ExprKind::Lambda { body, .. } = &mut x.kind {
                    *body = LambdaBody::Block(Vec::new());
                    return true;
                }
                false
            });
        }
    });
    s
}

/// The locals of the enclosing method each class of the unit captures.
fn class_captures(unit: &UnitAst) -> BTreeMap<ClassId, Vec<LocalId>> {
    let mut out: BTreeMap<ClassId, Vec<LocalId>> = BTreeMap::new();
    for c in &unit.classes {
        for m in &c.members {
            if let MemberAst::Method(m) = m {
                for d in &m.body.locals {
                    if let LocalRole::Captured(l) = d.role {
                        let list = out.entry(c.id).or_default();
                        if !list.contains(&l) {
                            list.push(l);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Runs the clause over every body of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let captured = class_captures(unit);
    let mut remaps: Remaps = Vec::new();
    let changed = rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            !walk::find_exprs(&m.body.stmts, |e| {
                matches!(
                    e.kind,
                    ExprKind::Lambda { .. } | ExprKind::New { body: Some(_), .. }
                )
            })
            .items
            .is_empty()
                || !walk::find_stmts(&m.body.stmts, |s| matches!(s, Stmt::LocalClass(_)))
                    .items
                    .is_empty()
        },
        super::rewrites_synth,
        |cx, stmts| {
            let (uses, complete) = uses_of(cx, stmts);
            if !complete {
                return false;
            }
            walk::rewrite_stmt_lists(stmts, |list| {
                let mut changed = false;
                let mut k = 0;
                while k < list.len() {
                    let n = fix_stmt(cx, list, k, &uses, &captured, &mut remaps);
                    changed |= n > 0;
                    k += n + 1;
                }
                changed
            })
            .changed
        },
    );
    for (class, from, to) in &remaps {
        if let Some(c) = unit.class_mut(*class) {
            for m in &mut c.members {
                if let MemberAst::Method(m) = m {
                    for d in &mut m.body.locals {
                        if d.role == LocalRole::Captured(*from) {
                            d.role = LocalRole::Captured(*to);
                        }
                    }
                }
            }
        }
    }
    changed
}
