//! `docs/KOTLIN.md` §4.10, Companions and objects: its rows, which stage K2a fills
//! (`docs/ROADMAP.md` Phase 4). In K1 each row is a no-op under its final name, scope and
//! place, and [`clinit_plan_check`] refuses every `<clinit>` with an instruction other than
//! its `return` (`clinit: stub`).

use dexrs_ir::Terminator;
use dexrs_model::ClassId;

use crate::cx::{KotlinRefusal, PlanCx};
use crate::plan::shape;

crate::pass::no_op_rows! {
    "4.10":
    late Class OBJECT "object";
    late Class COMPANION "companion";
    late Class JVM_STATIC "@JvmStatic";
    late Class INIT "init";
}

/// Plan check for `<clinit>` of `class` (`docs/KOTLIN.md` §6.2).
///
/// In K1 refuses every `<clinit>` that has an instruction other than its `return` with
/// `clinit: stub`. Stage K2a replaces this with the object, companion, property, delegated and
/// enum initialiser placement checks.
#[must_use]
pub(crate) fn clinit_plan_check(cx: &PlanCx<'_>, class: ClassId) -> Option<KotlinRefusal> {
    let def = cx.program().get_class_by_id(class)?;
    let clinit = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(cx.program(), m.id) == "<clinit>")?;
    clinit.code?;
    let Some(ir) = cx.lift(clinit.id) else {
        // Exhausted fuel is reported by `languages` as `budget`; an unliftable `<clinit>` is
        // refused as `clinit: stub`.
        return (!cx.exhausted()).then(|| KotlinRefusal::new("clinit: stub"));
    };
    let only_return = ir.insts.is_empty()
        && ir
            .blocks
            .iter()
            .all(|b| matches!(b.term, Terminator::Return(None) | Terminator::Goto(_)));
    if only_return {
        None
    } else {
        Some(KotlinRefusal::new("clinit: stub"))
    }
}
