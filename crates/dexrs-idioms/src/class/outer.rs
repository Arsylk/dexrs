//! Outer access (`docs/DECOMPILE.md` §8): a read of an inner class's outer-instance field
//! (`this.this$0`, or `C.this.this$0` from a class nested in `C`) that the inner-classes
//! pass did not reach becomes `Outer.this`.
//!
//! The pass rewrites only fields the inner-classes pass removed: a field hidden as an inner
//! class field ([`HideKind::InnerClassField`]) whose type is the class lexically enclosing
//! its own class. Its stores are gone and every instance of that class is created with the
//! enclosing instance javac passes implicitly, so the field's value is `Outer.this` wherever
//! code inside the class or nested in it reads it through `this` or `C.this`. A read through
//! another object is left alone (finish then sees a reference to a removed field and drops
//! the method a tier). The `x` form of `Outer.this.x` has no AST form: the printer writes
//! every instance field with its receiver.

#![allow(
    clippy::many_single_char_names,
    reason = "short names for the class, method, field and expression of a pattern"
)]

use std::collections::BTreeMap;

use dexrs_ast::{ExprKind, HideKind, MemberKey, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{FieldId, TypeId};

use super::util::{self, Owner};
use super::{ClassPass, Log};
use crate::facts::UnitFacts;

/// The outer-access pass.
pub(crate) struct OuterAccess;

/// The registered value.
pub(crate) static OUTER: OuterAccess = OuterAccess;

/// The outer-instance fields the inner-classes pass removed in `unit`: field, its class and
/// the enclosing class its value is.
pub(crate) fn removed_outer_fields(
    unit: &UnitAst,
    facts: &UnitFacts<'_>,
) -> BTreeMap<FieldId, (TypeId, TypeId)> {
    let mut out = BTreeMap::new();
    for c in &unit.classes {
        for f in c.fields() {
            let removed = f
                .hidden
                .as_ref()
                .is_some_and(|h| h.why == HideKind::InnerClassField);
            if !removed || f.access.is_static() {
                continue;
            }
            let Some(t) = util::field_type(facts, f.id) else {
                continue;
            };
            if util::outer_class(facts, c.ty) == Some(t) {
                out.insert(f.id, (c.ty, t));
            }
        }
    }
    out
}

impl ClassPass for OuterAccess {
    const NAME: &'static str = "outer access";

    fn apply(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
        log: &mut Log,
    ) -> bool {
        let fields = removed_outer_fields(unit, facts);
        if fields.is_empty() {
            return false;
        }
        // Fast read-only pre-check: avoid cloning the entire `UnitAst` inside `util::guarded`
        // when no expression reads any removed outer-instance field through `this`/`C.this`.
        let mut has_hit = false;
        util::for_each_unit_expr(unit, &mut |ci, _, e| {
            if has_hit {
                return;
            }
            let ExprKind::Field {
                obj: Some(obj),
                field,
            } = &e.kind
            else {
                return;
            };
            let Some((holder, _)) = fields.get(field).copied() else {
                return;
            };
            let through = match obj.kind {
                ExprKind::This => unit.classes.get(ci).is_some_and(|c| c.ty == holder),
                ExprKind::OuterThis(t) => t == holder,
                _ => false,
            };
            if through {
                has_hit = true;
            }
        });
        if !has_hit {
            let _ = fuel.consume(util::unit_size(unit));
            return false;
        }
        let mut fired: Vec<Owner> = Vec::new();
        let guard = util::guarded(unit, facts, fuel, |unit, exclude, _| {
            fired.clear();
            util::rewrite_unit_exprs(unit, &mut |class, owner, e| {
                if exclude.contains(&owner.key()) {
                    return false;
                }
                let ExprKind::Field {
                    obj: Some(obj),
                    field,
                } = &e.kind
                else {
                    return false;
                };
                let Some((holder, outer)) = fields.get(field).copied() else {
                    return false;
                };
                let through = match obj.kind {
                    ExprKind::This => class == holder,
                    ExprKind::OuterThis(t) => t == holder,
                    _ => false,
                };
                if !through {
                    return false;
                }
                crate::walk::replace_expr(e, util::outer_this(outer));
                if !fired.contains(&owner) {
                    fired.push(owner);
                }
                true
            })
            .0
        });
        // A run the guard undid rewrote nothing.
        if guard.gave_up {
            fired.clear();
        }
        for k in &guard.left {
            log.skipped(Self::NAME, *k, "rewritten code fails the type check");
        }
        for owner in fired {
            if let Owner::Method(m) = owner {
                log.fired(
                    Self::NAME,
                    MemberKey::Method(m),
                    "outer instance read as Outer.this",
                );
            }
        }
        guard.changed
    }
}
