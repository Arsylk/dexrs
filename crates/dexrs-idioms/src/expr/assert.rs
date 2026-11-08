//! The assert pass of `docs/DECOMPILE.md` §8: `$assertionsDisabled` tests guarding `throw new
//! AssertionError(..)` are `assert` statements.
//!
//! The AST of `docs/STRUCTURE.md` §3 has no `assert` statement (`dexrs_ast::Stmt` lists
//! none, and the printer prints none), so this pass cannot express its rewrite and leaves
//! every instance alone; it is registered under its row's name so that the pass list stays
//! complete and the driver orders it. What it leaves compiles and means the same: the
//! `if (!$assertionsDisabled) { if (c) { throw new AssertionError(m); } }` form reads the
//! synthetic field, which the alias table always renames (`docs/DECOMPILE.md` §2), and the
//! `<clinit>` store that initialises it stays. The report of this unit records the change
//! `dexrs-ast` needs (a `Stmt::Assert { cond, message }` printed `assert cond : message;`,
//! walked by `stmt_parts`, accepted by `verify`) for the pass to fold the shapes the
//! fixtures show.

use dexrs_ast::UnitAst;
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::facts::UnitFacts;

/// `$assertionsDisabled` tests to `assert` (no rewrite until the AST has the statement).
pub(crate) struct Assert;

impl Pass for Assert {
    fn name(&self) -> &'static str {
        "assert"
    }

    fn run(&self, _unit: &mut UnitAst, _facts: &UnitFacts<'_>, _fuel: &mut Fuel) -> bool {
        false
    }
}
