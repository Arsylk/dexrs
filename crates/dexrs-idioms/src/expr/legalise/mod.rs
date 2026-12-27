//! Legalise: what javac needs besides the idioms (`docs/DECOMPILE.md` §8, last row). It
//! runs after each fixpoint and on every body finish rebuilds; every clause only adds
//! what javac needs, so it is always applied.
//!
//! The clauses, in the order they run on a unit:
//!
//! - **Invoke-super through a parameter** ([`supers`]): the last rule of the accessors row.
//!   An `invoke-super` whose receiver is a parameter of a static method of the class prints
//!   as a call of a synthesised private instance helper, `p.dexrs$super$m(..)`, whose body is
//!   `return super.m(..);`. It runs after the fixpoint, once the accessors pass has folded
//!   every accessor call it could into `super.m(..)`.
//! 0. **Captured types** ([`captured`]): a variable an anonymous or local class captures
//!    takes, in the class's code, the declared type of the variable it names where the
//!    synthetic field held only its erasure (`List` for a `List<T>`), so that the slots
//!    clause casts what javac needs (`l.add((T) o)`).
//! 1. **Conditionals over two boxes** ([`conds`]): a conditional of a reference type whose
//!    branches are boxes of two different numeric types (`Integer` and `Long`) casts its
//!    first branch to its type, `z ? (Number) obj : num`, which JLS §15.25 would otherwise
//!    make a numeric conditional that unboxes the branch taken (another object, and
//!    `NullPointerException` for `null`), where the bytecode moves a reference.
//! 2. **Slots** ([`slots`]): a narrowing cast wherever an `int`-family value reaches a
//!    `byte`, `char` or `short` slot (`docs/TYPES.md` §4), `x != 0` wherever one reaches a
//!    `boolean` slot, and `(b ? 1 : 0)` where a `boolean` reaches an `int`-family slot; an
//!    unchecked cast where a reference value fits only the erasure of its generic slot type
//!    (`(K) comparable`, `(T[]) arr`, `(p<A, B>) (p) x`).
//! 3. **Overloads** ([`calls`]): casts that make overload resolution pick the called method
//!    (arguments cast to its parameter types when another overload of the set could take
//!    them at the same or an earlier phase and the called one is not more specific), which
//!    covers `null` arguments. The slots clause runs again after it, for a call whose
//!    result such a cast makes another type.
//! 4. **Null receivers** ([`nulls`]): a `null` literal used as the receiver of a call or a
//!    field access, or as the array of an array access, is cast to a type that has the
//!    member, `((Map) null).size()` (javac rejects `null.size()`).
//! 5. **Fields** ([`fields`]): a field access whose name lookup from the receiver's static
//!    type would find a field another class declares (hiding) casts the receiver to the
//!    declaring class.
//! 6. **Receivers** ([`receivers`]): a method call that member lookup from the receiver's
//!    static type would bind to another method (a private method called through a
//!    subclass-typed receiver, or a same-descriptor method in between that does not
//!    override the called one) casts the receiver to the class the reference names.
//! 7. **Catches** ([`catches`]): a catch clause of a checked exception class its try body
//!    cannot be shown to throw keeps its type, and the body gains a first statement `if
//!    (false) { throw (E) null; }`, which javac compiles to nothing.
//! 8. **Unreported exceptions** ([`sneaky`]): a method (an override, a static initialiser)
//!    or a lambda whose printed code throws a checked exception its clause does not declare
//!    wraps its body in `try { .. } catch (E1 | E2 e) { throw dexrs$sneaky(e); }`, and the
//!    class gains the generic helper `static <X extends Throwable> RuntimeException
//!    dexrs$sneaky(Throwable t) throws X { throw (X) t; }`, which rethrows the same
//!    exception object. It runs after the clauses that cast receivers, which decide what
//!    javac sees a call declare, and after the catches clause: a parameter rethrown by a
//!    clause that got an `if (false)` throw rethrows its class in javac's eyes.
//! 9. **Captures** ([`captures`]): a variable a lambda, anonymous or local class captures that
//!    is not effectively final is read through a fresh `final` copy declared right before
//!    the capturing statement.
//!
//! Clauses 1 to 9 rewrite as well the bodies of the helpers that hold code of another body
//! ([`rewrites_synth`]): an interface's `dexrs$clinit` helpers, into which the
//! field-initialisers pass moves statements of `<clinit>` during the fixpoint, before
//! legalise runs; the constructor prologue's `dexrs$arg` helpers, into which it moves the
//! statements that compute an argument of the constructor call; and the `dexrs$super$..`
//! helpers of the first clause, whose `super` call takes the static method's arguments.
//! They need what any body needs (a cast on a `null` argument of an overloaded call, on a
//! `null` receiver, the `if (false)` throw of a catch clause, a final copy for a capture).
//! The other synthesised methods (`dexrs$pre`, `dexrs$sneaky`, finish's) are built typed by
//! the pass that adds them, hold no code of the input beyond one call, and are left alone.
//!
//! Two clauses of the row are the printer's (`dexrs-ast`): a hidden static field read by
//! its simple name, and a read in a field initialiser or initializer block of a field
//! declared after it, both print qualified (`Cls.f`, `this.f`) wherever the printer writes
//! static fields in an initialiser context; legalise has nothing to add for them.

use dexrs_ast::{SynthMethodAst, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::Pass;
use crate::facts::UnitFacts;

mod calls;
mod captured;
mod captures;
mod catches;
mod conds;
mod fields;
mod nulls;
mod receivers;
mod slots;
mod sneaky;
mod supers;
mod thrown;

/// Whether the clauses rewrite the body of synthesised method `s` as they rewrite a
/// method's: an interface's `dexrs$clinit` helper, which holds statements of `<clinit>`, a
/// constructor's `dexrs$arg` helper, which holds statements of its prologue, and a
/// `dexrs$super$..` helper (see the module documentation).
pub(crate) fn rewrites_synth(s: &SynthMethodAst) -> bool {
    crate::class::iface_init::is_helper_name(&s.name)
        || crate::class::prologue::is_arg_helper_name(&s.name)
        || s.name.starts_with(supers::SUPER_PREFIX)
}

/// The legalise pass.
pub(crate) struct Legalise;

impl Pass for Legalise {
    fn name(&self) -> &'static str {
        crate::LEGALISE
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let mut changed = supers::run(unit, facts, fuel);
        changed |= captured::run(unit, facts, fuel);
        changed |= conds::run(unit, facts, fuel);
        changed |= slots::run(unit, facts, fuel);
        if calls::run(unit, facts, fuel) {
            // An argument cast to the erasure of a parameter typed by the method's own type
            // variable changes what javac infers for the result (`setAll((Object[]) arr, f)`
            // is an `Object[]`), which its slot may not take.
            slots::run(unit, facts, fuel);
            changed = true;
        }
        changed |= nulls::run(unit, facts, fuel);
        changed |= fields::run(unit, facts, fuel);
        changed |= receivers::run(unit, facts, fuel);
        changed |= catches::run(unit, facts, fuel);
        changed |= sneaky::run(unit, facts, fuel);
        changed |= captures::run(unit, facts, fuel);
        changed
    }
}
