//! The expression and printing tidy passes of `docs/DECOMPILE.md` §8.1 (the tidyexpr
//! unit's): boolean values (expression forms), negations (comparisons), arithmetic signs,
//! boxing (widened), array initialisers (widened), literal casts and constant locals. Hex
//! literals and `this` qualifiers are printing forms of the same switch,
//! [`PrintOptions::tidy`], which the printer applies (the AST has no form for an unqualified
//! call on `this` other than the printer's choice), so no pass carries those two names.
//!
//! [`passes`] is the registry [`tidy::passes`](crate::tidy::passes) reads; each pass reports
//! its row's name as [`TIDY_ORDER`](crate::tidy::TIDY_ORDER) spells it.
//!
//! # How the passes work
//!
//! Each is a stateless unit struct over the drivers of the expression passes: it visits
//! every tier 1 or 2 method body (and, for the expression rewrites, every field initialiser
//! and enum constant argument; for boolean values, negations, arithmetic signs, literal
//! casts and constant locals, also the bodies of the helpers that hold code of another body,
//! which legalise rewrites too: `dexrs$arg`, `dexrs$clinit` and `dexrs$super$..`), rewrites
//! a copy while typing against the unit as the pass
//! found it ([`java_type`](crate::java_type)'s rules, never the SSA type table), and writes
//! the changed bodies back. A condition the rules cannot decide leaves the code alone. Every
//! rewrite strictly reduces a measure (nodes, negations, signs, declarations, statements),
//! so each pass reaches its own fixpoint within the driver's rounds.
//!
//! # Decisions where the contract is silent
//!
//! - **Boolean values** also turn `x != false` into `x` (the contract lists the other three
//!   comparisons with a literal), and the literal may stand on either side.
//! - **Negations** flip `<`-family comparisons over boxes of integral types too: both forms
//!   unbox the same operands in the same order.
//! - **Arithmetic signs** take a literal printed with a leading minus (`-1`, `-1.5f`,
//!   `-Float.MAX_VALUE`) or a negation of a numeric literal; the minimum integral values and
//!   the negative infinities print without a sign and stay. The product forms of plugin run
//!   P4c (`x + -k * y`) take the literal only as the direct left operand of the product,
//!   quotient or remainder, and an integral product only when it has the type of the `+` or
//!   `-` already (the negated product is computed, and widening `Integer.MIN_VALUE` does not
//!   commute with its negation).
//! - **Constant locals** inline a literal into a `String` or class-typed local only when the
//!   literal's type is exactly the local's, and `null` bare only into a reference slot that
//!   resolves nothing against it, `(T) null` elsewhere; a name a provider proposed counts as
//!   generated. A dead constant declaration (no read) is removed too. They also keep a
//!   local whose literal would make a `do` condition, or an `if` condition inside a loop, a
//!   constant (the contract names `while` and `for`; the loop conditions pass turns such an
//!   `if` into a loop condition).
//! - **Array initialisers (widened)** handle the field-initialiser shape the field
//!   initialisers pass leaves (`static long[] f = new long[211];` with the stores in
//!   `static { .. }`), since the §8 passes run before the tidy passes in each round.
//!
//! [`PrintOptions::tidy`]: dexrs_ast::PrintOptions::tidy

use crate::driver::Pass;

mod bools;
mod casts;
mod chars;
mod constants;
mod negations;
mod redundant;
mod signs;

/// The literal casts pass.
static LITERAL_CASTS: casts::LiteralCasts = casts::LiteralCasts;
/// The redundant casts pass.
static REDUNDANT_CASTS: redundant::RedundantCasts = redundant::RedundantCasts;
/// The constant locals pass.
static CONSTANT_LOCALS: constants::ConstantLocals = constants::ConstantLocals;
/// The boolean values pass (expression forms).
static BOOLEAN_VALUES: bools::BooleanValues = bools::BooleanValues;
/// The negations pass (comparisons).
static NEGATIONS: negations::Negations = negations::Negations;
/// The arithmetic signs pass.
static ARITHMETIC_SIGNS: signs::ArithmeticSigns = signs::ArithmeticSigns;
/// The widened boxing pass.
static WIDENED_BOXING: crate::expr::overload::WidenedBoxing = crate::expr::overload::WidenedBoxing;
/// The widened array initialisers pass.
static WIDENED_ARRAY_INIT: crate::expr::overload::WidenedArrayInit =
    crate::expr::overload::WidenedArrayInit;

/// The expression tidy passes, each a `&'static` value of a stateless pass type, in any
/// order: [`tidy::passes`](crate::tidy::passes) orders them by
/// [`TIDY_ORDER`](crate::tidy::TIDY_ORDER).
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    vec![
        &LITERAL_CASTS,
        &REDUNDANT_CASTS,
        &CONSTANT_LOCALS,
        &BOOLEAN_VALUES,
        &NEGATIONS,
        &ARITHMETIC_SIGNS,
        &WIDENED_BOXING,
        &WIDENED_ARRAY_INIT,
        // Last in tidy::TIDY_ORDER: it runs after every other tidy pass.
        &chars::CharLiterals,
    ]
}
