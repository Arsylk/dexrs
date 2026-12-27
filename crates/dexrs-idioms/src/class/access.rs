//! Access constructors (`docs/DECOMPILE.md` §8): a synthetic constructor whose extra last
//! parameter has the type of an empty synthetic tag class (d8's `Outer-IA`, javac 8's
//! `Outer$1`) or of an anonymous class of the unit (javac 8 takes the outer class's first
//! one instead of making a tag class), or is a primitive nothing reads (R8 replaces the tag class by a trailing
//! `int`), and whose body only delegates to another constructor of its class with the other
//! parameters in order.
//!
//! Callers pass `null` for the tag, or a constant for R8's primitive: `new C(args, null)`
//! becomes `new C(args)` and `super(args, null)` / `this(args, null)` become `super(args)` /
//! `this(args)`, each calling the delegate directly, which is legal Java wherever the caller
//! prints in the delegate's unit. The access constructor is hidden once no printed code
//! calls it and every reference to it lies in the unit; the tag class likewise once nothing
//! printed names it.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::BTreeMap;

use dexrs_ast::{ExprKind, HiddenReason, HideKind, Literal, MemberKey, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{MethodId, TypeId};

use super::util::{self, CodeMut, Owner};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;
use crate::plan::RefKey;
use crate::{hide, walk};

/// The access-constructors pass.
pub(crate) struct AccessCtors;

/// The registered value.
pub(crate) static ACCESS: AccessCtors = AccessCtors;

/// An access constructor: its delegate and its tag.
#[derive(Clone, Copy, Debug)]
struct AccessCtor {
    delegate: MethodId,
    tag: Tag,
}

/// The type of the extra parameter.
#[derive(Clone, Copy, Debug)]
enum Tag {
    /// An empty synthetic class, which goes with the constructor.
    Class(TypeId),
    /// An anonymous class that has its own use.
    Anonymous,
    /// R8's primitive.
    Prim,
}

impl AccessCtor {
    /// Whether `last`, the last argument of a call, is what callers pass in the extra
    /// position: `null` for a tag class, a constant for a primitive.
    fn drops(&self, last: &dexrs_ast::Expr) -> bool {
        match self.tag {
            Tag::Class(_) | Tag::Anonymous => util::is_null(last),
            Tag::Prim => matches!(
                util::strip_repairs(last).kind,
                ExprKind::Lit(
                    Literal::Int(_)
                        | Literal::Byte(_)
                        | Literal::Short(_)
                        | Literal::Char(_)
                        | Literal::Long(_)
                        | Literal::Bool(_)
                )
            ),
        }
    }
}

impl ClassPass for AccessCtors {
    const NAME: &'static str = "access constructors";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let found = find(unit, facts, log);
        if found.is_empty() {
            return false;
        }
        let mut fired: Vec<Owner> = Vec::new();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, _| {
            fired.clear();
            let skip = |owner: Owner| exclude.contains(&owner.key());
            // `new C(args, null)` anywhere in the unit's code.
            let (mut changed, _) = util::rewrite_unit_exprs(unit, &mut |_, owner, e| {
                if skip(owner) {
                    return false;
                }
                let ExprKind::New { ctor, args, .. } = &mut e.kind else {
                    return false;
                };
                let Some(a) = ctor.and_then(|c| found.get(&c)).copied() else {
                    return false;
                };
                if !args.last().is_some_and(|l| a.drops(l)) {
                    return false;
                }
                args.pop();
                *ctor = Some(a.delegate);
                if !fired.contains(&owner) {
                    fired.push(owner);
                }
                true
            });
            // `super(args, null)` and `this(args, null)`.
            util::for_each_code_mut(unit, &mut |_, _, owner, code| {
                let CodeMut::Body(body) = code else {
                    return;
                };
                if skip(owner) {
                    return;
                }
                for s in &mut body.stmts {
                    let Stmt::CtorCall { ctor, args, .. } = s else {
                        continue;
                    };
                    let Some(a) = ctor.and_then(|c| found.get(&c)).copied() else {
                        continue;
                    };
                    if !args.last().is_some_and(|l| a.drops(l)) {
                        continue;
                    }
                    args.pop();
                    *ctor = Some(a.delegate);
                    changed = true;
                    if !fired.contains(&owner) {
                        fired.push(owner);
                    }
                }
            });
            changed
        });
        // A run the guard undid retargeted nothing.
        if guard.gave_up {
            fired.clear();
        }
        let mut changed = guard.changed;
        for k in &guard.left {
            log.skipped(Self::NAME, *k, "rewritten code fails the type check");
        }
        for owner in &fired {
            if let Owner::Method(m) = owner {
                log.fired(
                    Self::NAME,
                    MemberKey::Method(*m),
                    "access constructor call retargeted",
                );
            }
        }
        // Hide what nothing printed calls or names any more.
        let refs = crate::printed_refs(unit, facts.symbols());
        if refs.truncated {
            return changed;
        }
        let mut tags: Vec<TypeId> = Vec::new();
        for (m, a) in &found {
            let key = MemberKey::Method(*m);
            if let Tag::Class(tag) = a.tag {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            if hide::hidden_reason(unit, key).is_some() {
                continue;
            }
            if refs.methods.contains(m) {
                log.skipped(Self::NAME, key, "still called by printed code");
                continue;
            }
            if !facts.all_refs_in_unit(RefKey::Method(*m)) {
                log.skipped(Self::NAME, key, "called from another unit");
                continue;
            }
            if hide::hide(unit, key, HiddenReason::new(HideKind::AccessConstructor)) {
                changed = true;
                log.fired(Self::NAME, key, "access constructor hidden");
            }
        }
        for tag in tags {
            let Some(id) = facts.program.class_id(tag) else {
                continue;
            };
            let key = MemberKey::Class(id);
            if !facts.in_unit(id) || hide::hidden_reason(unit, key).is_some() {
                continue;
            }
            if !facts.all_refs_in_unit(RefKey::Class(tag)) {
                log.skipped(Self::NAME, key, "tag class named by another unit");
                continue;
            }
            if hide::hide_if_unreferenced(
                unit,
                facts.symbols(),
                key,
                HiddenReason::new(HideKind::AccessConstructor),
            ) {
                changed = true;
                log.fired(Self::NAME, key, "tag class hidden");
            }
        }
        changed
    }
}

/// The access constructors of `unit`, by id.
fn find(unit: &UnitAst, facts: &UnitFacts<'_>, log: &mut Log) -> BTreeMap<MethodId, AccessCtor> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        // A class below this one prints a constructor for one of these, called with its
        // parameters as they are (`docs/DECOMPILE.md` §9, "Constructors R8 removed").
        if facts.plan.passes_ctors_of(c.ty) {
            continue;
        }
        for m in util::ctors(c) {
            if !m.access.is_synthetic() || !util::has_code(m) {
                continue;
            }
            let Some(last) = util::param_types(facts, m.id).last().copied() else {
                continue;
            };
            let tag = if is_tag_class(facts, last) {
                Tag::Class(last)
            } else if facts.type_in_unit(last) && util::is_anonymous(facts, last) {
                // No source names an anonymous class as a parameter type.
                Tag::Anonymous
            } else if is_primitive(facts, last) {
                // R8's variant: a trailing primitive, which delegating with the other
                // parameters leaves unread.
                Tag::Prim
            } else {
                continue;
            };
            match delegate_of(c.ty, m, facts) {
                Ok(delegate) => {
                    out.insert(m.id, AccessCtor { delegate, tag });
                }
                Err(why) => log.skipped(AccessCtors::NAME, MemberKey::Method(m.id), why),
            }
        }
    }
    out
}

/// Whether `ty` is a primitive type other than `void` (`boolean` to `double`).
fn is_primitive(facts: &UnitFacts<'_>, ty: TypeId) -> bool {
    facts
        .symbols()
        .prim(ty)
        .is_some_and(|p| p != dexrs_model::Prim::Void)
}

/// Whether `ty` is an empty synthetic class the program defines: no fields, and no method
/// other than a constructor.
fn is_tag_class(facts: &UnitFacts<'_>, ty: TypeId) -> bool {
    let Some(def) = facts.program.class(ty) else {
        return false;
    };
    def.access.is_synthetic()
        && !def.access.is_interface()
        && def.fields.is_empty()
        && def.methods.iter().all(|m| util::is_ctor(facts, m.id))
}

/// The constructor `m` (of class `class`) delegates to with all its parameters but the
/// last, in order.
fn delegate_of(
    class: TypeId,
    m: &dexrs_ast::MethodAst,
    facts: &UnitFacts<'_>,
) -> Result<MethodId, &'static str> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let [
        Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::This,
            outer: None,
            ctor: Some(target),
            args,
            ..
        },
    ] = stmts.as_slice()
    else {
        return Err("does not only delegate with this(..)");
    };
    if util::method_class(facts, *target) != Some(class) || *target == m.id {
        return Err("delegates outside its class");
    }
    let params = util::param_locals(m);
    let Some((_, passed)) = params.split_last() else {
        return Err("no parameters");
    };
    let same = args.len() == passed.len()
        && args
            .iter()
            .zip(passed)
            .all(|(a, p)| walk::as_local(a) == Some(*p));
    if same {
        Ok(*target)
    } else {
        Err("does not pass its parameters through")
    }
}
