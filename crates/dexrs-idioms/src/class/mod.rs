//! The class-structure passes of `docs/DECOMPILE.md` §8: inner and local classes, access
//! constructors, accessors, enums, anonymous classes, lambdas, outer access, field
//! initialisers, constructors, the constructor prologue, and the `JAVA` list's records.
//!
//! This module is the registry the driver reads ([`passes`]); each pass lives in a
//! submodule and is listed there under its row's name (see [`Pass::name`] and
//! [`COMMON_ORDER`](crate::COMMON_ORDER)). The driver orders the passes by the table, so the
//! order of the list here does not matter.
//!
//! Every pass works in two phases: it first proves its whole condition for a candidate (a
//! class, a constructor, a call site) from the unit and the program, and only then
//! rewrites, so a candidate it cannot prove is left exactly as it was. Each decision is a
//! [`ClassVerdict`]: the pass, the class or member it concerns, whether the pass fired, and
//! what it did or why it left the code alone. [`run_class_passes`] runs the class passes
//! alone to a fixpoint and returns those verdicts, for tests and reports; the driver runs
//! the same code with the verdicts discarded.
//!
//! A rewrite is also checked after the fact: a method body it changed that passed
//! `dexrs_ast::verify` and [`check_types`](crate::check_types) before and fails afterwards (a
//! new field initialiser or enum constant that fails [`check_expr`](crate::check_expr)), and
//! the pass undoes the run and runs again leaving that code (or that class) alone, at most
//! 8 runs and then not at all. A synthesised method's body counts for the member it was
//! synthesised for. This catches what the patterns cannot see, such as `Outer.this` having
//! type arguments the raw `this$0` field lacked, so that no pass turns code that compiles
//! into code that does not.
//!
//! Each pass collects what its conditions read in one walk over the unit, so its work is
//! linear in the unit, not in the unit times its candidates.
//!
//! # What the passes assume of the skeleton
//!
//! The passes read the `UnitAst` that `docs/DECOMPILE.md` §9 builds: every class of the
//! unit, member classes as [`MemberAst::Class`](dexrs_ast::MemberAst::Class) of the class
//! their `EnclosingClass` names, local and anonymous classes not yet placed, enum constants
//! and record components empty, every method with its parameters in
//! [`MethodAst::params`](dexrs_ast::MethodAst::params) (those other than `this`, in
//! declaration order, as the structurer numbers them), and nothing hidden.
//!
//! # What the passes leave for finish
//!
//! - Classes a pass prints in place (an anonymous class at its creation site or as an enum
//!   constant's body, a local class at its declaration statement) are reachable through
//!   [`printed_classes`](crate::printed_classes); an anonymous class is also marked hidden
//!   ([`HideKind::Anonymous`](dexrs_ast::HideKind::Anonymous)), so that it is never printed
//!   a second time as a member.
//! - Fields an enum's constants or a record's components declare are hidden with
//!   [`HideKind::EnumSupport`](dexrs_ast::HideKind::EnumSupport) and
//!   [`HideKind::RecordSupport`](dexrs_ast::HideKind::RecordSupport) although printed code
//!   still names them (`E.A`, `this.x`): the constant or component declares them. The
//!   members javac regenerates (`values`, `valueOf`, record accessors, `equals`, `hashCode`,
//!   `toString`, a canonical or default constructor) are hidden with the same kinds or
//!   [`HideKind::DefaultConstructor`](dexrs_ast::HideKind::DefaultConstructor): references
//!   to them never make finish print them.

use dexrs_ast::{MemberKey, UnitAst};
use dexrs_ir::Fuel;

use crate::driver::{MAX_ROUNDS, Pass};
use crate::facts::UnitFacts;

mod access;
mod accessors;
mod anonymous;
mod ctors;
mod enum_args;
mod enums;
mod field_init;
pub mod framework_ctors;
pub(crate) mod iface_init;
mod inner;
mod lambdas;
mod outer;
pub(crate) mod prologue;
mod records;
pub(crate) mod util;

pub use field_init::declaration_of;
pub(crate) use inner::null_check_of;
pub(crate) use lambdas::starts_with_ref;

/// The class-structure passes, each a `&'static` value of a stateless pass type.
#[must_use]
pub fn passes() -> Vec<&'static dyn Pass> {
    vec![
        &inner::INNER,
        &access::ACCESS,
        &accessors::ACCESSORS,
        &enums::ENUMS,
        &anonymous::ANONYMOUS,
        &lambdas::LAMBDAS,
        &outer::OUTER,
        &field_init::FIELD_INIT,
        &ctors::CTORS,
        &prologue::PROLOGUE,
        &records::RECORDS,
    ]
}

/// The start of the note the anonymous-classes pass leaves on an anonymous class it did not
/// inline, followed by the reason (`docs/DECOMPILE.md` §9, "Nesting"). Finish turns it into
/// the comment of the place it gives the class ([`anonymous_comment`]) and removes it
/// ([`strip_anonymous_notes`]); a unit printed without finish shows it as it is.
pub const ANONYMOUS_NOTE: &str = "dex-rs: not inlined at its creation: ";

/// The start of the note the inner-classes pass leaves on an anonymous class whose outer
/// instance and captures it could not drop, followed by the reason: the anonymous-classes
/// pass gives that reason for the class, since it is why its constructor still stores them.
pub(crate) const CAPTURES_NOTE: &str = "dex-rs: captures kept: ";

/// The start of the note the enums pass leaves on an enum it did not rewrite, followed by
/// the reason, for the class-level fallback's report ([`take_enum_refusal`]).
pub(crate) const ENUM_NOTE: &str = "dex-rs: enum constants not recovered: ";

pub use enums::{EnumPart, EnumParts, recover_parts};

/// Why the enums pass left enum `c` alone; the note that said so goes.
pub fn take_enum_refusal(c: &mut dexrs_ast::ClassAst) -> Option<String> {
    let why = note(c, ENUM_NOTE)?.to_owned();
    clear_note(c, ENUM_NOTE);
    Some(why)
}

/// The mark finish leaves on a local or anonymous class ([`keep_captures`]) whose captures
/// the inner-classes pass must leave explicit.
pub(crate) const KEEP_CAPTURES: &str = "dex-rs: explicit captures";

/// Marks `c`, before the passes run, as a class whose captures stay constructor parameters
/// and fields: a round that dropped them left it where the variables it captured are not in
/// scope (`docs/DECOMPILE.md` §10, step 3).
pub fn keep_captures(c: &mut dexrs_ast::ClassAst) {
    set_note(c, KEEP_CAPTURES, "");
    set_note(c, CAPTURES_NOTE, "no place has them all in scope");
}

/// The comment of an anonymous class placed as a local class (by the inner-classes pass, or
/// by finish).
pub const ANONYMOUS_AS_LOCAL: &str = inner::ANONYMOUS_AS_LOCAL;

/// Replaces the note of `c` that starts with `prefix` by `prefix` followed by `why`.
pub(crate) fn set_note(c: &mut dexrs_ast::ClassAst, prefix: &str, why: &str) {
    let text = format!("{prefix}{why}");
    if c.comments.iter().any(|t| **t == *text) {
        return;
    }
    c.comments.retain(|t| !t.starts_with(prefix));
    c.comments.push(text.into());
}

/// Removes the note of `c` that starts with `prefix`.
pub(crate) fn clear_note(c: &mut dexrs_ast::ClassAst, prefix: &str) {
    c.comments.retain(|t| !t.starts_with(prefix));
}

/// The reason of the note of `c` that starts with `prefix`.
pub(crate) fn note<'c>(c: &'c dexrs_ast::ClassAst, prefix: &str) -> Option<&'c str> {
    c.comments.iter().find_map(|t| t.strip_prefix(prefix))
}

/// Why the anonymous-classes pass did not inline `c`, when it left a note.
#[must_use]
pub fn anonymous_reason(c: &dexrs_ast::ClassAst) -> Option<&str> {
    note(c, ANONYMOUS_NOTE)
}

/// The comment of an anonymous class placed as `base` describes (a local class, a member):
/// `base`, followed by the reason the anonymous-classes pass gave when it left one.
#[must_use]
pub fn anonymous_comment(c: &dexrs_ast::ClassAst, base: &str) -> String {
    match anonymous_reason(c) {
        Some(why) => format!("{base}: {why}"),
        None => base.to_owned(),
    }
}

/// Finishes the notes of `c`: a placement comment of an anonymous class (one starting with
/// `anonymous class placed as`) without a reason gains the note's reason, and the notes go.
pub fn strip_anonymous_notes(c: &mut dexrs_ast::ClassAst) {
    if !c.comments.iter().any(|t| {
        t.starts_with(ANONYMOUS_NOTE) || t.starts_with(CAPTURES_NOTE) || **t == *KEEP_CAPTURES
    }) {
        return;
    }
    let with = anonymous_comment(c, "");
    let why = with.strip_prefix(": ").unwrap_or("").to_owned();
    for t in &mut c.comments {
        if !why.is_empty()
            && t.starts_with("anonymous class placed as ")
            && t.ends_with(" by dex-rs")
        {
            *t = format!("{t}: {why}").into();
        }
    }
    c.comments.retain(|t| {
        !t.starts_with(ANONYMOUS_NOTE) && !t.starts_with(CAPTURES_NOTE) && **t != *KEEP_CAPTURES
    });
}

/// One decision of a class pass about one candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassVerdict {
    /// The pass, by its row's name.
    pub pass: &'static str,
    /// The class or member the decision concerns: the class a pass rewrites, the member it
    /// folds or hides, or the method whose code holds the site it rewrote.
    pub subject: MemberKey,
    /// Whether the pass rewrote it.
    pub fired: bool,
    /// What the pass did, or why it left the code alone.
    pub reason: &'static str,
}

/// Where a pass writes its verdicts: nowhere when the driver runs it.
#[derive(Debug, Default)]
pub(crate) struct Log {
    on: bool,
    items: Vec<ClassVerdict>,
}

impl Log {
    /// A log that keeps nothing.
    pub(crate) const fn off() -> Self {
        Self {
            on: false,
            items: Vec::new(),
        }
    }

    /// A log that keeps every verdict.
    pub(crate) const fn on() -> Self {
        Self {
            on: true,
            items: Vec::new(),
        }
    }

    /// Records that `pass` rewrote `subject`.
    pub(crate) fn fired(&mut self, pass: &'static str, subject: MemberKey, what: &'static str) {
        if self.on {
            self.items.push(ClassVerdict {
                pass,
                subject,
                fired: true,
                reason: what,
            });
        }
    }

    /// A log that keeps verdicts when this one does, to be appended to it once the run they
    /// belong to is kept ([`Log::append`]).
    pub(crate) const fn scratch(&self) -> Self {
        Self {
            on: self.on,
            items: Vec::new(),
        }
    }

    /// Appends the verdicts of `other`.
    pub(crate) fn append(&mut self, other: Self) {
        self.items.extend(other.items);
    }

    /// Records that `pass` left `subject` alone, and why.
    pub(crate) fn skipped(&mut self, pass: &'static str, subject: MemberKey, why: &'static str) {
        if self.on {
            self.items.push(ClassVerdict {
                pass,
                subject,
                fired: false,
                reason: why,
            });
        }
    }
}

/// A class pass: a [`Pass`] that can also report its verdicts.
pub(crate) trait ClassPass: Sync {
    /// The row's name.
    const NAME: &'static str;

    /// Runs the pass, writing a verdict per candidate to `log`; returns whether it changed
    /// something.
    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool;
}

/// Implements [`Pass`] for class pass types, running them with the log off.
macro_rules! class_pass {
    ($($t:ty),* $(,)?) => {$(
        impl Pass for $t {
            fn name(&self) -> &'static str {
                <$t as ClassPass>::NAME
            }

            fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
                self.apply(unit, facts, fuel, &mut Log::off())
            }
        }
    )*};
}

class_pass!(
    inner::Inner,
    access::AccessCtors,
    accessors::Accessors,
    enums::Enums,
    anonymous::Anonymous,
    lambdas::Lambdas,
    outer::OuterAccess,
    field_init::FieldInit,
    ctors::Ctors,
    prologue::Prologue,
    records::Records,
);

/// Runs the class passes alone over `unit`, in table order, repeating them until no pass
/// changes anything (at most [`MAX_ROUNDS`] rounds) or `fuel` runs out, and returns every
/// verdict they gave, in order. The fixpoint driver runs the same passes interleaved with
/// the expression passes; this is for tests and reports that want the reasons.
pub fn run_class_passes(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
) -> Vec<ClassVerdict> {
    let mut log = Log::on();
    for _ in 0..MAX_ROUNDS {
        let mut changed = false;
        changed |= inner::INNER.apply(unit, facts, fuel, &mut log);
        changed |= access::ACCESS.apply(unit, facts, fuel, &mut log);
        changed |= accessors::ACCESSORS.apply(unit, facts, fuel, &mut log);
        changed |= enums::ENUMS.apply(unit, facts, fuel, &mut log);
        changed |= anonymous::ANONYMOUS.apply(unit, facts, fuel, &mut log);
        changed |= lambdas::LAMBDAS.apply(unit, facts, fuel, &mut log);
        changed |= outer::OUTER.apply(unit, facts, fuel, &mut log);
        changed |= field_init::FIELD_INIT.apply(unit, facts, fuel, &mut log);
        changed |= ctors::CTORS.apply(unit, facts, fuel, &mut log);
        changed |= prologue::PROLOGUE.apply(unit, facts, fuel, &mut log);
        changed |= records::RECORDS.apply(unit, facts, fuel, &mut log);
        if !changed || fuel.is_exhausted() {
            break;
        }
    }
    log.items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::driver::{COMMON_ORDER, JAVA_ORDER};

    #[test]
    fn every_pass_is_registered_under_its_row() {
        let names: Vec<&str> = passes().iter().map(|p| p.name()).collect();
        assert_eq!(names.len(), 11);
        for n in &names {
            assert!(
                COMMON_ORDER.contains(n) || JAVA_ORDER.contains(n),
                "{n} is no row of the table"
            );
        }
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "no row twice");
    }

    #[test]
    fn the_log_keeps_verdicts_only_when_on() {
        let mut off = Log::off();
        off.fired("x", MemberKey::Class(dexrs_model::ClassId(0)), "done");
        assert!(off.items.is_empty());
        let mut on = Log::on();
        on.skipped("x", MemberKey::Class(dexrs_model::ClassId(0)), "why");
        assert_eq!(on.items.len(), 1);
        assert!(!on.items[0].fired);
    }
}
