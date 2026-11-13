//! The trailing return pass (`docs/DECOMPILE.md` §8.1): a `return;` that is the last
//! statement of a `void` method, a constructor, an initialiser or a lambda body adds
//! nothing at the end of the body, and goes. Each rewrite removes a statement.

use dexrs_ast::{Stmt, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::expr::cx::rewrite_code;
use crate::facts::UnitFacts;
use crate::tidy::util::{ListKind, rewrite_lists};

/// The `return;` that ends a body, removed.
pub(crate) struct TrailingReturn;

impl Pass for TrailingReturn {
    fn name(&self) -> &'static str {
        "trailing return"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        rewrite_code(
            unit,
            facts,
            fuel,
            |m| crate::tidy::util::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::Return(None))),
            |m| crate::tidy::util::any_stmt(&m.body.stmts, |s| matches!(s, Stmt::Return(None))),
            |_, stmts| {
                rewrite_lists(stmts, ListKind::Body, &mut |list, at| {
                    matches!(at.kind, ListKind::Body | ListKind::Lambda) && drop_trailing(list)
                })
                .0
            },
        )
    }
}

/// Removes the `return;` that ends `list`; returns whether there was one.
pub(crate) fn drop_trailing(list: &mut Vec<Stmt>) -> bool {
    if matches!(list.last(), Some(Stmt::Return(None))) {
        list.pop();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_statement() {
        let mut l = vec![Stmt::Return(None)];
        assert!(drop_trailing(&mut l));
        assert!(l.is_empty());
        let mut m = vec![Stmt::Return(None), Stmt::Comment("x".into())];
        assert!(!drop_trailing(&mut m));
    }
}
