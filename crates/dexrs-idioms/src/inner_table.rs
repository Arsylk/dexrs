//! The plan's decision that a member class is inner (`docs/DECOMPILE.md` §8, inner and
//! local classes row, amended 2026-11-09): which constructor parameters and synthetic
//! fields drop, made once for the program from each class's own constructors, so that the
//! units which create or extend a class printed in another unit apply the same decision
//! (`outer.new In(..)`, `o.super(..)`).
//!
//! **Which classes.** Member classes only: a class whose `InnerClass` annotation names it
//! and does not mark it `static`, whose enclosing class is a class (not a method), and
//! which is a plain class (not an interface, enum, annotation or record). Local and
//! anonymous classes are created and extended only in the unit of the method that declares
//! them (rule (1) of §2 puts every class enclosed by that method's class there), so the
//! unit's own decision stands for them and the table holds none.
//!
//! **Recognition** (as the inner-classes pass applies it: by the synthetic flag and use,
//! never by names). A synthetic instance field of the class typed as its enclosing class is
//! the outer instance when every constructor stores a parameter into it before its
//! `super(..)`/`this(..)` call (in its straight-line entry code), directly or by passing the
//! parameter unchanged as the matching argument of a `this(..)` call to a constructor that
//! does; each constructor stores it from one parameter, and no other parameter's store sets
//! it. `MethodParameters` flags, when present and complete, must mark that parameter
//! synthetic or mandated. The field is written by those stores only, and read only through
//! `this` in the class's own methods or, from a class nested in it, through that class's
//! own synthetic field holding the instance (`In.this.f` in the source). The constructors
//! are read through their lifted IR; a constructor that does not lift leaves the class out.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{ClassId, Enclosing, FieldId, MethodId, Program, TypeId};

use crate::plan::{InnerDecision, InnerTable, Plan};

/// The most blocks the walk of a constructor's entry code follows.
const ENTRY_BLOCKS: usize = 64;

/// The most enclosing classes a nesting walk follows.
const NESTING: usize = 64;

/// Computes the inner-class decisions of every member class the plan's units hold, in
/// `ClassId` order. `lift` gives the IR of a method with code (the constructors of the
/// candidate classes and the methods that read their synthetic fields), `None` when it
/// cannot be lifted.
#[must_use]
pub fn inner_table(
    program: &Program<'_>,
    plan: &Plan,
    lift: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
) -> InnerTable {
    let mut classes: Vec<ClassId> = plan
        .units()
        .iter()
        .flat_map(|u| u.classes().iter().copied())
        .collect();
    classes.sort_unstable();
    classes.dedup();
    let mut table = InnerTable::new();
    for c in classes {
        // Neither a class created through a superclass's constructor nor one whose
        // constructor another class prints for that (`docs/DECOMPILE.md` §9) drops parameters.
        if !plan.passed_ctors(c).is_empty()
            || program
                .get_class_by_id(c)
                .is_some_and(|d| plan.passes_ctors_of(d.ty))
        {
            continue;
        }
        if let Some(d) = decide(program, c, lift) {
            table.insert(c, d);
        }
    }
    table
}

/// The decision for class `c`, `None` when it is no inner member class.
fn decide(
    program: &Program<'_>,
    c: ClassId,
    lift: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
) -> Option<InnerDecision> {
    let def = program.get_class_by_id(c)?;
    let symbols = program.symbols();
    let decl = program.class_decl(def.ty)?;
    let Enclosing::Class(outer) = decl.enclosing else {
        return None;
    };
    if !decl.nested
        || decl.simple_name.is_none()
        || decl.access.is_static()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.access.is_annotation()
        || def
            .superclass
            .is_some_and(|s| symbols.type_desc(s) == "Ljava/lang/Record;")
    {
        return None;
    }
    // The candidate: a synthetic instance field typed as the enclosing class.
    let candidates: Vec<FieldId> = def
        .fields
        .iter()
        .filter(|f| !f.is_static && f.access.is_synthetic())
        .filter(|f| symbols.get_field(f.id).is_some_and(|s| s.ty == outer))
        .map(|f| f.id)
        .collect();
    let [field] = candidates.as_slice() else {
        return None;
    };
    let field = *field;
    let ctors: Vec<MethodId> = def
        .methods
        .iter()
        .filter(|m| {
            m.is_direct
                && !m.access.is_static()
                && symbols
                    .get_method(m.id)
                    .and_then(|s| symbols.get_string(s.name))
                    == Some("<init>")
        })
        .map(|m| m.id)
        .collect();
    if ctors.is_empty() {
        return None;
    }
    // What each constructor stores itself, and to which constructor of the class it
    // delegates with which of its parameters.
    let mut stores: BTreeMap<MethodId, usize> = BTreeMap::new();
    let mut delegates: BTreeMap<MethodId, (MethodId, Vec<Option<usize>>)> = BTreeMap::new();
    for m in &ctors {
        let ir = lift(*m)?;
        let entry = scan_ctor(&ir, program, def.ty, field)?;
        if let Some(p) = entry.stored {
            stores.insert(*m, p);
        }
        if let Some(d) = entry.delegate {
            delegates.insert(*m, d);
        }
    }
    // Through the delegations (bounded by their count).
    let mut provides = stores.clone();
    for _ in 0..=ctors.len() {
        let mut grew = false;
        for (x, (y, passed)) in &delegates {
            if provides.contains_key(x) {
                continue;
            }
            let Some(q) = provides.get(y).copied() else {
                continue;
            };
            if let Some(Some(p)) = passed.get(q) {
                provides.insert(*x, *p);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let mut dropped: BTreeMap<MethodId, Vec<(usize, FieldId)>> = BTreeMap::new();
    for m in &ctors {
        let p = *provides.get(m)?;
        // MethodParameters, when complete, marks the parameter synthetic or mandated.
        if let Some(params) = program.method_decl(*m).and_then(|d| d.parameters) {
            let count = symbols
                .get_method(*m)
                .and_then(|s| symbols.get_proto(s.proto))
                .map_or(0, |pr| pr.params.len());
            if params.len() == count {
                let flags = params.get(p).map_or(0, |d| d.access.bits());
                if flags & 0x9000 == 0 {
                    return None;
                }
            }
        }
        dropped.insert(*m, vec![(p, field)]);
    }
    // Written by those stores only; read through `this` of the class, or from a class
    // nested in it through that class's own field holding the instance.
    let mut readers: BTreeSet<MethodId> = BTreeSet::new();
    for site in program.xrefs_to_field(field) {
        let name = site.op.name();
        let class = symbols.get_method(site.method).map(|s| s.class)?;
        if name.starts_with("iput") {
            if !ctors.contains(&site.method) {
                return None;
            }
        } else if name.starts_with("iget") {
            if class != def.ty && !encloses(program, def.ty, class) {
                return None;
            }
            readers.insert(site.method);
        } else {
            return None;
        }
    }
    for r in readers {
        let class = symbols.get_method(r).map(|s| s.class)?;
        // A static method (javac's and R8's accessors) has no `this` to read it through.
        let (owner, i) = program.method_def(r)?;
        if owner.methods.get(i)?.access.is_static() {
            return None;
        }
        let ir = lift(r)?;
        if !reads_through_this(&ir, program, field, class == def.ty, def.ty) {
            return None;
        }
    }
    Some(InnerDecision {
        outer_field: Some(field),
        captures: Vec::new(),
        dropped,
    })
}

/// What a constructor's entry code does with the candidate field.
struct CtorEntry {
    /// The parameter (declaration position, `this` not counted) it stores into the field
    /// before its constructor call.
    stored: Option<usize>,
    /// The constructor of the class it calls through `this(..)`, and per argument the
    /// parameter passed unchanged there.
    delegate: Option<(MethodId, Vec<Option<usize>>)>,
}

/// Reads the straight-line entry code of constructor `ir` of class `class` up to its
/// constructor call; `None` when the field is stored otherwise (from anything but a
/// parameter, twice, after the call, or past a branch).
fn scan_ctor(
    ir: &MethodIr,
    program: &Program<'_>,
    class: TypeId,
    field: FieldId,
) -> Option<CtorEntry> {
    let symbols = program.symbols();
    let this = *ir.params.first()?;
    let param_of = |v: ValueId| -> Option<usize> { ir.params.iter().skip(1).position(|p| *p == v) };
    let mut out = CtorEntry {
        stored: None,
        delegate: None,
    };
    let mut called = false;
    let mut block = ir.blocks.first()?;
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for _ in 0..ENTRY_BLOCKS {
        for id in &block.insts {
            let inst = ir.inst(*id)?;
            match &inst.op {
                Op::InstancePut {
                    obj,
                    field: f,
                    value,
                    ..
                } if *f == field => {
                    if called || *obj != this || out.stored.is_some() {
                        return None;
                    }
                    out.stored = Some(param_of(*value)?);
                }
                Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(t),
                    args,
                    dst: None,
                } if !called
                    && ir.operands_of(*args).first() == Some(&this)
                    && symbols
                        .get_method(*t)
                        .and_then(|s| symbols.get_string(s.name))
                        == Some("<init>") =>
                {
                    called = true;
                    if symbols.get_method(*t).map(|s| s.class) == Some(class) {
                        let passed = ir
                            .operands_of(*args)
                            .iter()
                            .skip(1)
                            .map(|v| param_of(*v))
                            .collect();
                        out.delegate = Some((*t, passed));
                    }
                }
                _ => {}
            }
        }
        if called {
            break;
        }
        // Straight-line code only: follow a jump, stop at anything else.
        let Terminator::Goto(next) = &block.term else {
            return None;
        };
        if !seen.insert(next.index()) {
            return None;
        }
        block = ir.blocks.get(next.index())?;
    }
    if !called {
        return None;
    }
    // No store of the field after the call.
    let after_call = ir.blocks.iter().flat_map(|b| b.insts.iter()).filter(|id| {
        ir.inst(**id)
            .is_some_and(|i| matches!(&i.op, Op::InstancePut { field: f, .. } if *f == field))
    });
    if after_call.count() > usize::from(out.stored.is_some()) {
        return None;
    }
    Some(out)
}

/// Whether every read of `field` in `ir` goes through `this` (`own`: a method of the class
/// declaring the field), or (a method of a class nested in `class`) through an instance
/// read from a field of `this` typed as `class`.
fn reads_through_this(
    ir: &MethodIr,
    program: &Program<'_>,
    field: FieldId,
    own: bool,
    class: TypeId,
) -> bool {
    let symbols = program.symbols();
    let Some(this) = ir.params.first().copied() else {
        return false;
    };
    // The values that hold `this.g` with `g` typed as the class.
    let mut outer_reads: BTreeSet<ValueId> = BTreeSet::new();
    for b in &ir.blocks {
        for id in &b.insts {
            let Some(inst) = ir.inst(*id) else {
                return false;
            };
            if let Op::InstanceGet {
                dst, obj, field: g, ..
            } = &inst.op
            {
                if *obj == this && symbols.get_field(*g).is_some_and(|s| s.ty == class) {
                    outer_reads.insert(*dst);
                }
            }
        }
    }
    for b in &ir.blocks {
        for id in &b.insts {
            let Some(inst) = ir.inst(*id) else {
                return false;
            };
            if let Op::InstanceGet { obj, field: g, .. } = &inst.op {
                if *g != field {
                    continue;
                }
                let ok = if own {
                    *obj == this
                } else {
                    outer_reads.contains(obj)
                };
                if !ok {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether class `outer` encloses class `inner`, through member and local nesting.
fn encloses(program: &Program<'_>, outer: TypeId, inner: TypeId) -> bool {
    let symbols = program.symbols();
    let mut cur = inner;
    for _ in 0..NESTING {
        let next = match program.class_decl(cur).map(|d| d.enclosing) {
            Some(Enclosing::Class(t)) => t,
            Some(Enclosing::Method(m)) => match symbols.get_method(m) {
                Some(s) => s.class,
                None => return false,
            },
            _ => return false,
        };
        if next == outer {
            return true;
        }
        cur = next;
    }
    false
}
