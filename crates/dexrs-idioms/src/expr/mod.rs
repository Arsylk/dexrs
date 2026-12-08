//! The expression and statement passes of `docs/DECOMPILE.md` §8: string concat, string
//! switch, enum switch, boxing, compound assignment, array initialisers, class literals,
//! assert, try-with-resources, for loops, for-each and generic casts; and legalise, which
//! runs after each fixpoint.
//!
//! This module is the registry the driver reads: [`passes`] lists the passes of the
//! fixpoint under their rows' names (see [`Pass::name`] and
//! [`COMMON_ORDER`](crate::COMMON_ORDER)), and [`legalise`] gives the legalise pass, named
//! [`LEGALISE`](crate::LEGALISE). Decisions about types go through
//! [`java_type`](crate::java_type)'s rules, never the SSA type table.
//!
//! # How the passes work
//!
//! Every pass is a stateless unit struct. It visits each tier 1 or 2 method body of the unit
//! (and, for the expression passes, every field initialiser and enum constant argument),
//! rewrites a copy while typing against the unit as the pass found it, and writes the
//! changed bodies back. A pass that cannot prove its condition leaves the code alone: a
//! walk that stopped at the depth bound, a type the rules could not decide, or fuel that ran
//! out all count as "cannot prove". Every rewrite keeps the provenance of the expressions it
//! moves, and a replacement takes the provenance of what it replaces when it has none.
//!
//! # Decisions where the contract is silent
//!
//! - **String concat** folds a chain that is one expression, and d8's release form where
//!   the builder lives in a variable that only its `append` statements and one
//!   `toString()` read; it keeps `String.valueOf` semantics by casting an operand whose
//!   string conversion would differ from the `append` overload's (a `char` passed to
//!   `append(int)` prints `(int) c`), accepts `new StringBuilder(s)` only for an `s` that is
//!   never null (a string literal, a `String.valueOf` call, or a local initialised once by
//!   one of those or by a concatenation), and inlines the single-use temporaries without a
//!   source name that d8 evaluates before the builder when they are read first.
//!   `String.valueOf(x)` operands lose the call (except the `char[]` overload) where the
//!   other operand keeps the `+` a concatenation.
//! - **String switch** runs the statements before the index switch as an interpreter
//!   instead of matching their syntax (see the pass), and accepts a leading
//!   `s.getClass()`, `s.hashCode()` or `Objects.requireNonNull(s)` (the null check d8 and
//!   R8 leave), which throws exactly where the switch on a null `s` throws.
//! - **Enum switch** maps ordinals through the enum's `<clinit>` only for enums the program
//!   defines; framework enums are left alone, the class set not being known to record its
//!   constants in declaration order. The `$SwitchMap$` form is handled when the map class's
//!   `<clinit>` has javac's shape.
//! - **Boxing** removes a box or unbox call only in an assignment, initialiser, `return`,
//!   argument (when the method has no other overload that could take it), condition, array
//!   index or dimension, or numeric operand context, never as a branch of a conditional
//!   expression.
//! - **Compound assignment** turns `x = x op y` (or `x = (T) (x op y)` with `T` the
//!   variable's type) into `x op= y`, a commuted form only when the other operand is pure,
//!   and `x += 1` / `x -= 1` statements into `x++` / `x--`; `x += -c` prints `x -= c`.
//! - **Array initialisers** fold stores into an array of constant length, filling unstored
//!   elements with their defaults up to 1,024 elements (65,536 when every element is
//!   stored), and keep the stores' order unless every value is pure.
//! - **Assert** cannot rewrite: the AST has no `assert` statement (see the pass).
//! - **For loops** need an initialiser right before the loop that assigns the updated
//!   variables, updates that the condition reads and that name no variable of the body, and
//!   no `continue` of the loop.
//! - **For-each** takes the element from a leading declaration or, when the element read
//!   was inlined, from the one read evaluated first in the body's first statement; javac's
//!   copy of the array is iterated directly only when it has no source name.
//! - **Try-with-resources** recognises javac 9+'s expansion (a catch-all that closes the
//!   resource with `addSuppressed` and rethrows, then the close on the normal exit) when the
//!   try body has no jump out of it, and merges nested and enclosing `try` statements as
//!   JLS §14.20.3 defines them.
//! - **Generic casts** also drop a cast to exactly the type its operand already has.
//! - **Legalise** leaves to the printer what it already does: qualified static fields in
//!   initialisers and static blocks (JLS §8.3.3) and names no local shadows.

use crate::driver::Pass;

pub(crate) mod cx;
pub(crate) mod overload;
pub(crate) mod util;

mod array_init;
mod assert;
mod boxing;
mod class_lit;
mod compound;
mod concat;
mod enum_switch;
mod for_each;
pub(crate) mod for_loop;
mod generic_cast;
mod legalise;
mod string_switch;

pub(crate) use legalise::rewrites_synth;
mod twr;

/// The string concat pass.
static STRING_CONCAT: concat::StringConcat = concat::StringConcat;
/// The string switch pass.
static STRING_SWITCH: string_switch::StringSwitch = string_switch::StringSwitch;
/// The enum switch pass.
static ENUM_SWITCH: enum_switch::EnumSwitch = enum_switch::EnumSwitch;
/// The boxing pass.
static BOXING: boxing::Boxing = boxing::Boxing;
/// The compound assignment pass.
static COMPOUND: compound::Compound = compound::Compound;
/// The array initialisers pass.
static ARRAY_INIT: array_init::ArrayInit = array_init::ArrayInit;
/// The class literals pass.
static CLASS_LITERALS: class_lit::ClassLiterals = class_lit::ClassLiterals;
/// The assert pass.
static ASSERT: assert::Assert = assert::Assert;
/// The try-with-resources pass.
static TRY_WITH_RESOURCES: twr::TryWithResources = twr::TryWithResources;
/// The for loops pass.
static FOR_LOOPS: for_loop::ForLoops = for_loop::ForLoops;
/// The for-each pass.
static FOR_EACH: for_each::ForEach = for_each::ForEach;
/// The generic casts pass.
static GENERIC_CASTS: generic_cast::GenericCasts = generic_cast::GenericCasts;
/// The legalise pass.
static LEGALISE_PASS: legalise::Legalise = legalise::Legalise;

/// The expression and statement passes of the fixpoint, each a `&'static` value of a
/// stateless pass type.
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    vec![
        &STRING_CONCAT,
        &STRING_SWITCH,
        &ENUM_SWITCH,
        &BOXING,
        &COMPOUND,
        &ARRAY_INIT,
        &CLASS_LITERALS,
        &ASSERT,
        &TRY_WITH_RESOURCES,
        &FOR_LOOPS,
        &FOR_EACH,
        &GENERIC_CASTS,
    ]
}

/// The legalise pass, named [`LEGALISE`](crate::LEGALISE).
#[must_use]
pub fn legalise() -> Option<&'static dyn Pass> {
    Some(&LEGALISE_PASS)
}
