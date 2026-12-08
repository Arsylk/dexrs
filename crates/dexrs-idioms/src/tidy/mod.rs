//! The tidy passes of `docs/DECOMPILE.md` §8.1: rewrites that make the recovered code read
//! like source without changing what it does.
//!
//! The idioms of §8 recover constructs javac generated; the tidy passes then remove the
//! shapes javac's, d8's and R8's code generation leaves (labeled blocks from tail merging,
//! `if (c) return true; return false;`, `while (true)` loops with a leading or trailing
//! `break`, redundant copies, trailing `return;`, and the expression forms of
//! [`expr`]), and the shapes obfuscators leave (a handler of a checked class around code
//! that cannot throw it, one try statement per instruction). Each is a rewrite with an exactness condition, like an idiom: the rewritten
//! code keeps the evaluation order, the exceptions at the same points, the values of every
//! type (NaN, `-0.0`, `null`, overflow) and the members it resolves to; a pass that cannot
//! prove its condition leaves the code alone.
//!
//! # The switch and the list
//!
//! The tidy passes are on by default and off with [`IdiomOptions::tidy`] `= false`
//! (`DecompileOptions::tidy`, CLI `--no-tidy`). They are not part of the §8 list
//! ([`pass_list`](crate::pass_list) and [`common_passes`](crate::common_passes) never
//! hold them): a caller appends [`passes_for`] to the list it runs, after the §8 passes
//! of each round and before legalise, which [`pass_list_with`] and [`run_idioms_with`] do.
//! With the switch off the list is exactly the §8 list, so the output is the previous
//! output byte for byte.
//!
//! [`passes`] gives every tidy pass in [`TIDY_ORDER`]: the control-flow passes of this
//! module and the expression passes [`expr::passes`] registers. A registered pass whose
//! name the order does not know runs after the known ones, in name order.
//!
//! # Termination
//!
//! Every rewrite strictly reduces a measure its pass states (labels, jumps, negations,
//! nodes), so a pass reaches its own fixpoint and the driver's bounds ([`MAX_ROUNDS`],
//! the fuel) still hold.
//!
//! [`MAX_ROUNDS`]: crate::MAX_ROUNDS

use crate::driver::Pass;

pub mod expr;

mod booleans;
mod catches;
mod conds;
mod copies;
mod exits;
pub(crate) mod facts;
mod guards;
mod labels;
mod loops;
mod multicatch;
mod narrow;
mod negations;
pub(crate) mod pure;
mod returns;
mod sink;
mod tries;
mod unused;
mod util;

pub use crate::driver::{pass_list_with, run_idioms_with};
pub use pure::{PURE_MEMBERS, PureMember};

/// The options of the idiom pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct IdiomOptions {
    /// Whether the tidy passes of `docs/DECOMPILE.md` §8.1 run (default `true`); `false`
    /// gives the output of the §8 passes alone (`--no-tidy`).
    pub tidy: bool,
}

impl Default for IdiomOptions {
    fn default() -> Self {
        Self { tidy: true }
    }
}

impl IdiomOptions {
    /// The options with the tidy passes switched as `tidy` says.
    #[must_use]
    pub const fn with_tidy(tidy: bool) -> Self {
        Self { tidy }
    }
}

/// The tidy passes in the order they run within a round, by the names their passes report.
/// The rows of the §8.1 table that both a statement and an expression form share are split
/// into two passes: `boolean values (statements)` and `negations (if-else)` are the
/// control-flow forms, `boolean values` and `negations` the expression forms.
pub const TIDY_ORDER: &[&str] = &[
    "dead checked catches",
    "adjacent try statements",
    "redundant copies",
    "literal casts",
    "redundant casts",
    "constant locals",
    "multi-catch",
    "labeled blocks",
    "jump to return",
    "nested conditions",
    "return sinking",
    "loop conditions",
    "narrow declarations",
    "guard clauses",
    "boolean values (statements)",
    "boolean values",
    "negations",
    "negations (if-else)",
    "arithmetic signs",
    "boxing (widened)",
    "integral facts",
    "unused pure expressions",
    "array initialisers (widened)",
    "this qualifiers",
    "trailing return",
    "char literals",
];

/// The dead checked catches pass.
static DEAD_CATCHES: catches::DeadCatches = catches::DeadCatches;
/// The adjacent try statements pass.
static ADJACENT_TRIES: tries::AdjacentTries = tries::AdjacentTries;
/// The redundant copies pass.
static REDUNDANT_COPIES: copies::RedundantCopies = copies::RedundantCopies;
/// The multi-catch pass.
static MULTI_CATCH: multicatch::MultiCatch = multicatch::MultiCatch;
/// The labeled blocks pass.
static LABELED_BLOCKS: labels::LabeledBlocks = labels::LabeledBlocks;
/// The jump to return pass.
static JUMP_TO_RETURN: exits::JumpToReturn = exits::JumpToReturn;
/// The nested conditions pass.
static NESTED_CONDITIONS: conds::NestedConditions = conds::NestedConditions;
/// The return sinking pass.
static RETURN_SINKING: sink::ReturnSinking = sink::ReturnSinking;
/// The loop conditions pass.
static LOOP_CONDITIONS: loops::LoopConditions = loops::LoopConditions;
/// The declaration narrowing and widened `for` init pass.
static NARROW_DECLS: narrow::NarrowDecls = narrow::NarrowDecls;
/// The guard clauses pass.
static GUARD_CLAUSES: guards::GuardClauses = guards::GuardClauses;
/// The statement forms of the boolean values pass.
static BOOLEAN_STATEMENTS: booleans::BooleanStatements = booleans::BooleanStatements;
/// The `if`/`else` form of the negations pass.
static NEGATED_IF_ELSE: negations::NegatedIfElse = negations::NegatedIfElse;
/// The trailing return pass.
static TRAILING_RETURN: returns::TrailingReturn = returns::TrailingReturn;
/// The integral facts pass.
static INTEGRAL_FACTS: facts::IntegralFacts = facts::IntegralFacts;
/// The unused pure expressions pass.
static UNUSED_PURE: unused::UnusedPure = unused::UnusedPure;

/// The control-flow tidy passes of this module.
fn flow_passes() -> Vec<&'static dyn Pass> {
    vec![
        &DEAD_CATCHES,
        &ADJACENT_TRIES,
        &REDUNDANT_COPIES,
        &MULTI_CATCH,
        &LABELED_BLOCKS,
        &JUMP_TO_RETURN,
        &NESTED_CONDITIONS,
        &RETURN_SINKING,
        &LOOP_CONDITIONS,
        &NARROW_DECLS,
        &GUARD_CLAUSES,
        &BOOLEAN_STATEMENTS,
        &NEGATED_IF_ELSE,
        &TRAILING_RETURN,
        &INTEGRAL_FACTS,
        &UNUSED_PURE,
    ]
}

/// Every tidy pass, in [`TIDY_ORDER`], then the registered passes whose names it does not
/// know, in name order.
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    let mut all = flow_passes();
    all.extend(expr::passes());

    let mut keyed: Vec<(usize, &'static str, &'static dyn Pass)> = all
        .into_iter()
        .map(|p| {
            let n = p.name();
            let i = TIDY_ORDER
                .iter()
                .position(|o| *o == n)
                .unwrap_or(TIDY_ORDER.len());
            (i, n, p)
        })
        .collect();
    // Stable: passes registered under one name keep their registration order.
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    keyed.into_iter().map(|(_, _, p)| p).collect()
}

/// The tidy passes `options` asks for: [`passes`] when [`IdiomOptions::tidy`] is set,
/// none otherwise.
#[must_use]
pub fn passes_for(options: &IdiomOptions) -> Vec<&'static dyn Pass> {
    if options.tidy { passes() } else { Vec::new() }
}
