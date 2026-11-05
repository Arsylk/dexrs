//! Hiding classes and members with a reason (`docs/DECOMPILE.md` §10, step 2: hiding is
//! derived, not commanded; finish prints a hidden member after all when a final body still
//! refers to it).

use dexrs_ast::{HiddenReason, MemberAst, MemberKey, UnitAst};
use dexrs_model::Symbols;

use crate::refs::printed_refs_without;

/// The `hidden` slot of class or member `key` in `unit`, `None` when the unit has no such
/// class or member.
fn slot(unit: &mut UnitAst, key: MemberKey) -> Option<&mut Option<HiddenReason>> {
    match key {
        MemberKey::Class(c) => unit.class_mut(c).map(|c| &mut c.hidden),
        MemberKey::Field(f) => unit.field_mut(f).map(|f| &mut f.hidden),
        MemberKey::Method(m) => unit.method_mut(m).map(|m| &mut m.hidden),
    }
}

/// Why `key` is hidden: `None` when it is printed or not in the unit.
#[must_use]
pub fn hidden_reason(unit: &UnitAst, key: MemberKey) -> Option<&HiddenReason> {
    match key {
        MemberKey::Class(c) => unit.class(c)?.hidden.as_ref(),
        MemberKey::Field(f) => unit.field(f)?.1.hidden.as_ref(),
        MemberKey::Method(m) => unit.method(m)?.1.hidden.as_ref(),
    }
}

/// Hides `key` for `reason`. Returns whether something changed: `false` when the unit has
/// no such class or member, or it is already hidden (the first reason stays).
pub fn hide(unit: &mut UnitAst, key: MemberKey, reason: HiddenReason) -> bool {
    match slot(unit, key) {
        Some(s @ None) => {
            *s = Some(reason);
            true
        }
        _ => false,
    }
}

/// Prints `key` again. Returns whether it was hidden.
pub fn unhide(unit: &mut UnitAst, key: MemberKey) -> bool {
    slot(unit, key).is_some_and(|s| s.take().is_some())
}

/// Hides `key` for `reason` when nothing the unit would still print refers to it (see
/// [`printed_refs_without`]: a class's own code does not keep it printed; a walk too deep to
/// complete counts as a reference). `symbols` gives the class each member reference names,
/// which a static member's qualifier prints. Returns whether it hid it. It collects the
/// unit's references on every call: a pass hiding many members computes the references
/// once and calls [`hide`] for each.
pub fn hide_if_unreferenced(
    unit: &mut UnitAst,
    symbols: &Symbols,
    key: MemberKey,
    reason: HiddenReason,
) -> bool {
    if hidden_reason(unit, key).is_some() {
        return false;
    }
    let refs = printed_refs_without(unit, symbols, key);
    if refs.truncated || refs.refers_to(unit, key) {
        return false;
    }
    hide(unit, key, reason)
}

/// Every hidden class and member of `unit` with its reason, classes first, then members in
/// class and member order.
#[must_use]
pub fn hidden_members(unit: &UnitAst) -> Vec<(MemberKey, &HiddenReason)> {
    let mut out = Vec::new();
    for c in &unit.classes {
        if let Some(h) = &c.hidden {
            out.push((MemberKey::Class(c.id), h));
        }
    }
    for c in &unit.classes {
        for m in &c.members {
            match m {
                MemberAst::Field(f) => {
                    if let Some(h) = &f.hidden {
                        out.push((MemberKey::Field(f.id), h));
                    }
                }
                MemberAst::Method(x) => {
                    if let Some(h) = &x.hidden {
                        out.push((MemberKey::Method(x.id), h));
                    }
                }
                MemberAst::Class(_) | MemberAst::Synth(_) => {}
            }
        }
    }
    out
}
