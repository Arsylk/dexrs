//! What a caller can ask of the decompiler.

use std::collections::BTreeSet;

use dexrs_ast::PrintOptions;
use dexrs_model::{ClassId, MethodId};

/// The deterministic work budgets of the stages of one method or unit, in the work units
/// of [`dexrs_ir::Fuel`] (`docs/DECOMPILE.md` §1). A stage that runs out drops the method
/// to a fallback tier with the reason `budget`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Budgets {
    /// Lifting one method.
    pub lift: u64,
    /// Building a unit's generic signatures.
    pub signatures: u64,
    /// Inferring one method's types.
    pub infer: u64,
    /// Structuring one method at one tier.
    pub structure: u64,
    /// The idiom fixpoint of a unit: this much, plus [`idioms_per_node`](Self::idioms_per_node)
    /// for every statement and expression of the unit.
    pub idioms: u64,
    /// The idiom budget per statement and expression of the unit.
    pub idioms_per_node: u64,
    /// Checking one body with `check_types`.
    pub check: u64,
    /// The plan's throws summary of one method (its lift included).
    pub throws: u64,
}

impl Budgets {
    /// The budgets the CLI and the oracles use.
    pub const DEFAULT: Self = Self {
        lift: 50_000_000,
        signatures: 1 << 24,
        infer: 10_000_000,
        structure: 20_000_000,
        idioms: 20_000_000,
        idioms_per_node: 400,
        check: 10_000_000,
        throws: 50_000_000,
    };
}

impl Default for Budgets {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The options of [`plan`](crate::plan()), [`decompile_unit`](crate::decompile_unit()) and
/// [`export`](crate::export()).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecompileOptions {
    /// Methods printed at the bytecode tier with the reason `forced` (the recompilation
    /// oracle's `--force-fallback`, `docs/DECOMPILE.md` §11).
    pub force_fallback: BTreeSet<MethodId>,
    /// Classes printed without generic signatures and annotations (`--erase-class`).
    pub erase_class: BTreeSet<ClassId>,
    /// The printer's options (`qualify_all`, `--qualify-all`).
    pub print: PrintOptions,
    /// The work budgets.
    pub budgets: Budgets,
    /// The threads [`export`](crate::export()) uses; 0 for rayon's default. The output does
    /// not depend on it.
    pub threads: usize,
}
