//! The unused pure expressions pass (`docs/DECOMPILE.md` §8.1): an expression statement
//! whose value is unused and whose evaluation cannot throw and has no effect goes;
//! `Boolean.valueOf("4680".equals(s)).booleanValue();` (what `AliCrackme_1`'s `Check`
//! leaves of a comparison whose result an obfuscator dropped) prints as nothing.
//!
//! Purity is decided by [`pure`](crate::tidy::pure): every call is of a member of the
//! purity table ([`PURE_MEMBERS`](crate::tidy::pure::PURE_MEMBERS), each entry with its
//! reason, so the pass needs no plugin), every receiver is proven non-null, every argument
//! converts without throwing. A statement that is pure only in part keeps its parts with
//! an effect, as statements in their order: `Integer.valueOf(s.hashCode());` becomes
//! `s.hashCode();` (the call may throw for a `null` `s`, so it stays), when each such part
//! has a statement form ([`effects`](crate::tidy::pure::effects)); otherwise the
//! statement stays whole. An `if` with two empty arms (what is left when the passes have
//! emptied both) only evaluates its condition, so it is reduced the same way, its
//! condition being a `boolean` (a `Boolean` one unboxes, which may throw).
//!
//! Exact: the statements left evaluate the same effects and throw the same exceptions in the
//! same order, and nothing reads the value the statement computed. Each rewrite removes
//! nodes, so the pass terminates.

use dexrs_ast::{Expr, ExprKind, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{Prim, Symbols};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_code};
use crate::facts::UnitFacts;
use crate::tidy::pure::{effects, names_table_member, prim_of};
use crate::tidy::util::{ListKind, rewrite_lists};

/// Expression statements without an effect, removed.
pub(crate) struct UnusedPure;

/// Whether `e`, an expression statement's expression, could lose something: a call of a
/// member of the purity table, or an expression that is not a statement expression (which
/// the printer declares as an unused value). An assignment, an increment, an instance
/// creation or another call is its own effect.
fn candidate(symbols: &Symbols, e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { .. } | ExprKind::ExternCall { .. } => names_table_member(symbols, e),
        _ => !e.is_statement_expression(),
    }
}

/// Whether `s` is a statement the pass may reduce: an expression statement that is a
/// candidate, or an `if` with two empty arms (which evaluates only its condition).
fn reducible(symbols: &Symbols, s: &Stmt) -> bool {
    match s {
        Stmt::Expr(e) => candidate(symbols, e),
        Stmt::If { then, else_, .. } => then.is_empty() && else_.is_empty(),
        _ => false,
    }
}

/// Whether `stmts` holds a statement the pass may reduce.
fn has_candidate(symbols: &Symbols, stmts: &[Stmt]) -> bool {
    crate::tidy::util::any_stmt(stmts, |s| reducible(symbols, s))
}

/// Reduces the expression statements of `list` to their effects.
fn tidy_list(cx: &Cx<'_>, list: &mut Vec<Stmt>, kind: ListKind) -> bool {
    if kind == ListKind::ForInit || cx.out_of_fuel() {
        return false;
    }
    let symbols = cx.symbols();
    if !list.iter().any(|s| reducible(symbols, s)) {
        return false;
    }
    let mut changed = false;
    let mut out: Vec<Stmt> = Vec::with_capacity(list.len());
    for s in std::mem::take(list) {
        let e = match s {
            Stmt::Expr(e) => e,
            Stmt::If { cond, then, else_ }
                if then.is_empty() && else_.is_empty() && !cx.out_of_fuel() =>
            {
                // Nothing reads the condition's value: only its effects remain. A `Boolean`
                // condition unboxes, which may throw: it stays.
                match (prim_of(cx, &cond) == Some(Prim::Boolean))
                    .then(|| effects(cx, &cond))
                    .flatten()
                {
                    Some(effs) => {
                        changed = true;
                        out.extend(effs.into_iter().map(Stmt::Expr));
                    }
                    None => out.push(Stmt::If { cond, then, else_ }),
                }
                continue;
            }
            other => {
                out.push(other);
                continue;
            }
        };
        if !candidate(symbols, &e) || cx.out_of_fuel() {
            out.push(Stmt::Expr(e));
            continue;
        }
        match effects(cx, &e) {
            // Unchanged: the statement is itself its one effect.
            Some(effs) if effs.len() == 1 && effs.first() == Some(&e) => out.push(Stmt::Expr(e)),
            Some(effs) => {
                changed = true;
                out.extend(effs.into_iter().map(Stmt::Expr));
            }
            None => out.push(Stmt::Expr(e)),
        }
    }
    *list = out;
    changed
}

impl Pass for UnusedPure {
    fn name(&self) -> &'static str {
        "unused pure expressions"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| has_candidate(facts.symbols(), &m.body.stmts),
            |s| has_candidate(facts.symbols(), &s.body.stmts),
            |cx, stmts| {
                let cx: &Cx<'_> = cx;
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    tidy_list(cx, list, at.kind)
                })
                .0
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::candidate;
    use dexrs_ast::{Expr, ExprKind, JType, JUnOp, LocalId};
    use dexrs_model::Symbols;

    #[test]
    fn statement_expressions_outside_the_table_are_not_candidates() {
        let symbols = Symbols::default();
        let x = Expr::local(LocalId(0), JType::INT);
        let inc = Expr::synth(
            ExprKind::Unary {
                op: JUnOp::PostInc,
                e: Box::new(x.clone()),
            },
            JType::INT,
        );
        assert!(!candidate(&symbols, &inc));
        // A bare read prints as an unused declaration: a candidate.
        assert!(candidate(&symbols, &x));
    }
}
