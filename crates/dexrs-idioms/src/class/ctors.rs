//! Constructors (`docs/DECOMPILE.md` §8): a `super()` call without arguments is kept and
//! marked implicit, never removed; a default constructor is hidden when javac regenerates
//! it.
//!
//! A `super()` is marked implicit only when it is the constructor's first statement (a
//! constructor whose call comes later fails the structural check and drops a tier; marking
//! it would move the call). A constructor is a default constructor javac regenerates when
//! it is the only constructor of a class that is neither an interface, an anonymous class
//! nor a record, its body is its implicit superclass call alone, it takes no parameters,
//! declares no type parameters, exceptions or annotations, and its access is the one JLS
//! §8.8.9 gives the default constructor (the class's access; `private` in an enum). One
//! beside a constructor the class prints for a superclass constructor
//! ([`Plan::passed_ctors`](crate::Plan::passed_ctors)) is not the only one and stays, and a
//! `super()` whose constructor leads with marker parameters is no implicit call.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use dexrs_ast::{HiddenReason, HideKind, JClassKind, MemberKey, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::AccessFlags;

use super::util::{self, Where};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::hide;

/// The constructors pass.
pub(crate) struct Ctors;

/// The registered value.
pub(crate) static CTORS: Ctors = Ctors;

const ACCESS: AccessFlags = AccessFlags::PUBLIC
    .with(AccessFlags::PROTECTED)
    .with(AccessFlags::PRIVATE);

impl ClassPass for Ctors {
    const NAME: &'static str = "constructors";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        _fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let mut changed = false;
        // super() without arguments, first: implicit.
        for c in &mut unit.classes {
            let sup = c.superclass.as_ref().and_then(dexrs_ast::JType::class_id);
            for m in &mut c.members {
                let dexrs_ast::MemberAst::Method(m) = m else {
                    continue;
                };
                if m.kind != dexrs_ast::MethodKind::Constructor || !util::has_code(m) {
                    continue;
                }
                let first = m
                    .body
                    .stmts
                    .iter_mut()
                    .find(|s| !matches!(s, Stmt::Comment(_)));
                if let Some(Stmt::CtorCall {
                    kind: dexrs_ast::CtorKind::Super,
                    outer: None,
                    ctor,
                    args,
                    implicit,
                }) = first
                {
                    let marked = sup.zip(*ctor).is_some_and(|(sup, ctor)| {
                        facts.plan.aliases().ctor_markers(sup, ctor) > 0
                    });
                    if args.is_empty() && !*implicit && !marked {
                        *implicit = true;
                        changed = true;
                        log.fired(Self::NAME, MemberKey::Method(m.id), "super() implicit");
                    }
                }
            }
        }
        // Default constructors.
        let w = Where::new(unit);
        let mut hide = Vec::new();
        for c in &unit.classes {
            let ctors: Vec<_> = util::ctors(c).filter(|m| m.hidden.is_none()).collect();
            let [m] = ctors.as_slice() else {
                continue;
            };
            if !default_shape(m) || !facts.plan.passed_ctors(c.id).is_empty() {
                continue;
            }
            let anonymous = facts
                .program
                .class_decl(c.ty)
                .is_some_and(|d| d.nested && d.simple_name.is_none());
            let why = if c.kind.is_interface() || c.kind == JClassKind::Record {
                Some("not a class")
            } else if anonymous {
                Some("anonymous class")
            } else if !default_access(c.kind, c.access, m.access) {
                Some("access differs from the default constructor's")
            } else {
                None
            };
            match why {
                Some(r) => log.skipped(Self::NAME, MemberKey::Method(m.id), r),
                None => hide.push(m.id),
            }
        }
        for m in hide {
            if w.method(m).is_some()
                && hide::hide(
                    unit,
                    MemberKey::Method(m),
                    HiddenReason::new(HideKind::DefaultConstructor),
                )
            {
                changed = true;
                log.fired(
                    Self::NAME,
                    MemberKey::Method(m),
                    "default constructor hidden",
                );
            }
        }
        changed
    }
}

/// Whether `m` has a default constructor's declaration and body: no parameters, type
/// parameters, exceptions or annotations, and a body that is an implicit superclass call
/// alone.
fn default_shape(m: &dexrs_ast::MethodAst) -> bool {
    if !m.params.is_empty()
        || !m.type_params.is_empty()
        || !m.throws.is_empty()
        || !m.annotations.is_empty()
        || !util::has_code(m)
        || m.access.is_varargs()
    {
        return false;
    }
    let mut it = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)));
    matches!(
        (it.next(), it.next()),
        (
            Some(Stmt::CtorCall {
                kind: dexrs_ast::CtorKind::Super,
                outer: None,
                implicit: true,
                ..
            }),
            None
        )
    )
}

/// Whether a constructor with `ctor` access is the default constructor of a class of kind
/// `kind` with `class` access (JLS §8.8.9, §8.9.2).
fn default_access(kind: JClassKind, class: AccessFlags, ctor: AccessFlags) -> bool {
    let c = ctor.bits() & ACCESS.bits();
    if kind == JClassKind::Enum {
        return c == AccessFlags::PRIVATE.bits();
    }
    c == class.bits() & ACCESS.bits()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_access_follows_the_class() {
        assert!(default_access(
            JClassKind::Class,
            AccessFlags::PUBLIC,
            AccessFlags::PUBLIC
        ));
        assert!(!default_access(
            JClassKind::Class,
            AccessFlags::PUBLIC,
            AccessFlags::NONE
        ));
        assert!(default_access(
            JClassKind::Class,
            AccessFlags::PRIVATE.with(AccessFlags::STATIC),
            AccessFlags::PRIVATE
        ));
        assert!(default_access(
            JClassKind::Enum,
            AccessFlags::PUBLIC,
            AccessFlags::PRIVATE
        ));
        assert!(!default_access(
            JClassKind::Enum,
            AccessFlags::PUBLIC,
            AccessFlags::PUBLIC
        ));
    }
}
