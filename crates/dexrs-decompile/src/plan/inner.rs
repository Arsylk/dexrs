//! The plan's inner-class decisions (`docs/DECOMPILE.md` §8, inner and local classes row):
//! which member classes are inner, and which synthetic fields and constructor parameters
//! drop, decided once for the program by [`dexrs_idioms::inner_table`] from each class's own
//! constructors, so that a unit that creates or extends a class printed in another unit
//! applies the same decision (`outer.new In(..)`, `o.super(..)`).
//!
//! The decision reads lifted IR: the constructors of every candidate class (a member class
//! not marked `static` with one synthetic instance field typed as its enclosing class) and
//! the methods that read that field. The candidates' constructors are lifted in parallel
//! first, each on its own lift budget; the table is then built in `ClassId` order, taking
//! those IRs and lifting any other method it asks for on demand, so the result does not
//! depend on the thread count.

use std::collections::BTreeMap;
use std::sync::Mutex;

use dexrs_idioms::{InnerTable, Plan};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::{ClassId, Enclosing, MethodId, Program};
use rayon::prelude::*;

use crate::stage::StageIrs;

/// Computes the inner-class decisions of the classes of `plan`'s units; `lift_budget` is
/// each method's lift budget. A method the IR stage cleaned is read as its cleaned IR from
/// `irs` (`docs/DEOBF.md` §1.2); a JVM helper failure is kept there and the method read as
/// one that does not lift.
pub(crate) fn table(
    program: &Program<'_>,
    plan: &Plan,
    lift_budget: u64,
    irs: &StageIrs<'_>,
) -> InnerTable {
    let classes: Vec<ClassId> = plan
        .units()
        .iter()
        .flat_map(|u| u.classes().iter().copied())
        .collect();
    let ctors: Vec<MethodId> = classes
        .par_iter()
        .flat_map_iter(|&c| candidate_ctors(program, c))
        .collect();
    let lifted: BTreeMap<MethodId, MethodIr> = ctors
        .par_iter()
        .filter_map(|&m| Some((m, ir_of(program, m, lift_budget, irs)?)))
        .collect();
    let cache = Mutex::new(lifted);
    let lift = |m: MethodId| -> Option<MethodIr> {
        // A constructor lifted ahead is handed out once; anything else (or a poisoned
        // lock) lifts on demand, which gives the same IR.
        let ahead = cache.lock().ok().and_then(|mut c| c.remove(&m));
        ahead.or_else(|| ir_of(program, m, lift_budget, irs))
    };
    dexrs_idioms::inner_table(program, plan, &lift)
}

/// The IR of method `m`: its cleaned IR when the stage cleaned it, else the method lifted on
/// a fresh budget of `budget` units; `None` when it does not lift.
fn ir_of(program: &Program<'_>, m: MethodId, budget: u64, irs: &StageIrs<'_>) -> Option<MethodIr> {
    irs.ir(program, m, &mut Fuel::new(budget))
        .map(std::borrow::Cow::into_owned)
}

/// The constructors of class `c` when it may be inner: a named member class of a class, not
/// `static`, no interface, enum or annotation, with exactly one synthetic instance field
/// typed as its enclosing class. [`dexrs_idioms::inner_table`] decides; this only chooses
/// what to lift ahead.
fn candidate_ctors(program: &Program<'_>, c: ClassId) -> Vec<MethodId> {
    let Some(def) = program.get_class_by_id(c) else {
        return Vec::new();
    };
    let Some(decl) = program.class_decl(def.ty) else {
        return Vec::new();
    };
    let Enclosing::Class(outer) = decl.enclosing else {
        return Vec::new();
    };
    if !decl.nested
        || decl.simple_name.is_none()
        || decl.access.is_static()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.access.is_annotation()
    {
        return Vec::new();
    }
    let s = program.symbols();
    let outer_fields = def
        .fields
        .iter()
        .filter(|f| !f.is_static && f.access.is_synthetic())
        .filter(|f| s.get_field(f.id).is_some_and(|x| x.ty == outer))
        .count();
    if outer_fields != 1 {
        return Vec::new();
    }
    def.methods
        .iter()
        .filter(|m| m.is_direct && m.code.is_some() && !m.access.is_static())
        .filter(|m| s.get_method(m.id).and_then(|x| s.get_string(x.name)) == Some("<init>"))
        .map(|m| m.id)
        .collect()
}
