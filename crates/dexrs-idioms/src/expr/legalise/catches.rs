//! Legalise's catch clause: a catch clause for a checked exception class its try body
//! cannot throw is a compile-time error (JLS §11.2.3); the clause keeps its type and the
//! try body gains a first statement `if (false) { throw (E) null; }`, which javac compiles
//! to nothing but counts as a statement that throws `E` (the `if` makes it reachable, JLS
//! §14.22). When the body holds a bare `throw null` outside nested `try` statements, that
//! statement becomes `throw (E) null` instead: it throws the same `NullPointerException`
//! and javac counts it as a throw of `E`, so no statement is added.
//!
//! The statement is added unless the body surely throws a checked exception that is a
//! subclass or a superclass of `E`, as javac sees the printed code ([`super::thrown`]).
//! Adding it where javac would not need it changes nothing, so every doubt adds it.
//! `Exception`, `Throwable`, and unchecked classes never need it.
//!
//! A class that an earlier clause of the statement catches, itself or a superclass, is a
//! compile-time error too (JLS §11.2.3) and goes: the bytecode's handler for it, behind the
//! other in the list, never runs.

use dexrs_ast::{CatchClause, Expr, ExprKind, JType, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{Subtype, TypeId};

use super::thrown::{Throws, parameters};
use crate::expr::cx::{Cx, rewrite_code};
use crate::expr::util::cast;
use crate::facts::UnitFacts;
use crate::walk;

/// Whether `t` is a checked exception class that a catch clause needs thrown: a subclass
/// of `Throwable` that is no `RuntimeException`, no `Error`, and neither `Exception` nor
/// `Throwable` itself.
fn needs_thrown(cx: &Cx<'_>, t: &JType, exception: Option<TypeId>) -> bool {
    let known = cx.facts.plan.known();
    let Some(c) = t.class_id() else {
        return false;
    };
    let throwable = cx.program().throwable_type();
    if c == throwable || Some(c) == exception {
        return false;
    }
    let unchecked = [known.runtime_exception, known.error]
        .into_iter()
        .flatten()
        .any(|u| cx.subtype(t, &JType::class(u)) == Subtype::Yes);
    !unchecked && cx.subtype(t, &JType::class(throwable)) == Subtype::Yes
}

/// Whether statement `s` is the `if (false) { throw (T) null; }` this clause adds.
fn is_marker(s: &Stmt, t: &JType) -> bool {
    let Stmt::If { cond, then, else_ } = s else {
        return false;
    };
    matches!(cond.kind, ExprKind::Lit(Literal::Bool(false)))
        && else_.is_empty()
        && matches!(then.as_slice(), [Stmt::Throw(Expr { kind: ExprKind::Cast { ty, e }, .. })]
            if ty == t && matches!(e.kind, ExprKind::Lit(Literal::Null)))
}

/// Removes from `catches` the classes an earlier clause surely catches.
fn drop_caught(cx: &Cx<'_>, catches: &mut Vec<CatchClause>) -> bool {
    let mut earlier: Vec<JType> = Vec::new();
    let mut changed = false;
    for c in catches.iter_mut() {
        let before = c.types.len();
        c.types
            .retain(|t| !earlier.iter().any(|e| cx.subtype(t, e) == Subtype::Yes));
        changed |= c.types.len() != before;
        earlier.extend(c.types.iter().cloned());
    }
    if changed {
        catches.retain(|c| !c.types.is_empty());
    }
    changed
}

/// Adds the statements the catch clauses of try statement `s` need.
fn fix_try(cx: &Cx<'_>, throws: &Throws<'_, '_>, s: &mut Stmt, exception: Option<TypeId>) -> bool {
    let Stmt::Try {
        resources,
        body,
        catches,
        ..
    } = s
    else {
        return false;
    };
    let dropped = catches.len() > 1 && drop_caught(cx, catches);
    let wanted: Vec<JType> = catches
        .iter()
        .flat_map(|c: &CatchClause| c.types.iter())
        .filter(|t| needs_thrown(cx, t, exception))
        .filter(|t| !body.iter().any(|b| is_marker(b, t)))
        .cloned()
        .collect();
    if wanted.is_empty() {
        return dropped;
    }
    let mut surely: Vec<JType> = throws
        .list(body)
        .into_iter()
        .chain(resources.iter().flat_map(|r| throws.resource(r)))
        .filter(|t| t.sure)
        .map(|t| JType::class(t.ty))
        .collect();
    let mut markers = Vec::new();
    let mut changed = dropped;
    for t in wanted {
        let related = surely
            .iter()
            .any(|x| cx.subtype(x, &t) == Subtype::Yes || cx.subtype(&t, x) == Subtype::Yes);
        if related {
            continue;
        }
        if claim_bare_throw(body, &t, 0) {
            // The body's own `throw null` now counts as a throw of `t`.
            surely.push(t);
            changed = true;
        } else {
            markers.push(Stmt::If {
                cond: Expr::lit(Literal::Bool(false), JType::BOOLEAN),
                then: vec![Stmt::Throw(cast(t.clone(), walk::null_of(JType::Null)))],
                else_: Vec::new(),
            });
        }
    }
    if markers.is_empty() {
        return changed;
    }
    body.splice(0..0, markers);
    true
}

/// Turns the first bare `throw null` of `stmts` (in source order, outside nested `try`
/// statements, lambdas and local classes) into `throw (t) null`, and says whether there was
/// one. Both throw the same `NullPointerException` (a cast of `null` always succeeds), but
/// javac counts the second as a throw of `t` (JLS §11.2.2), so a clause of the enclosing
/// try statement for `t` needs no `if (false)` statement. A nested `try` is left alone: its
/// own clauses could catch the throw, and a `finally` that cannot complete normally would
/// discard it (JLS §11.2.2).
fn claim_bare_throw(stmts: &mut [Stmt], t: &JType, depth: usize) -> bool {
    if depth > walk::WALK_DEPTH {
        return false;
    }
    stmts.iter_mut().any(|s| claim_in(s, t, depth))
}

/// [`claim_bare_throw`] for one statement.
fn claim_in(s: &mut Stmt, t: &JType, depth: usize) -> bool {
    match s {
        Stmt::Throw(e) if matches!(e.kind, ExprKind::Lit(Literal::Null)) => {
            let null = std::mem::replace(e, walk::null_of(JType::Null));
            *e = cast(t.clone(), null);
            true
        }
        Stmt::Try { .. } | Stmt::LocalClass(_) => false,
        _ => {
            let mut hit = false;
            walk::stmt_parts_mut(s, &mut |p| {
                if hit {
                    return;
                }
                hit = match p {
                    walk::PartMut::Stmts(list) => claim_bare_throw(list, t, depth + 1),
                    walk::PartMut::Stmt(x) => claim_in(x, t, depth + 1),
                    walk::PartMut::Expr(_) => false,
                };
            });
            hit
        }
    }
}

/// Runs the clause over every body of `unit`.
pub(crate) fn run(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let exception = facts.symbols().lookup_type("Ljava/lang/Exception;");
    rewrite_code(
        unit,
        facts,
        fuel,
        |m| {
            walk::any_stmt(
                &m.body.stmts,
                |s| matches!(s, Stmt::Try { catches, .. } if !catches.is_empty()),
            )
        },
        super::rewrites_synth,
        |cx, stmts| {
            let cx: &Cx<'_> = cx;
            let params = parameters(stmts);
            let throws = Throws::new(cx, &params);
            walk::rewrite_stmt_lists(stmts, |list| {
                let mut changed = false;
                for s in list.iter_mut() {
                    changed |= fix_try(cx, &throws, s, exception);
                }
                changed
            })
            .changed
        },
    )
}
