//! Non-null parameters of static methods without metadata (`docs/KOTLIN.md` §5.3).
//!
//! A static method the metadata does not declare (an R8 forwarder of a merged lambda body)
//! prints its reference parameters as `T?`, so a body that only hands a parameter on to a
//! member declared with a non-null type does not type-check. Such a parameter prints as `T`
//! when `null` cannot get past the start of the body:
//!
//! - every run dereferences it (the receiver of a call or field access, an array length), or
//!   passes it to a parameter declared non-null, before anything another thread, class or
//!   caller could see: only the straight line up to and including the first call, creation,
//!   store, cast or branch counts, no part of it under a handler, and a static or constructor
//!   call into a class with a static initialiser does not (the initialiser would run before
//!   the callee looks at its arguments);
//! - no other Kotlin unit calls the method, and every call in this unit passes a value known
//!   to be non-null. Java callers are not affected: the descriptor is the same, and `null`
//!   still ends in a `NullPointerException`.
//!
//! kotlinc checks such a parameter at the entry of a non-private function, which the
//! verifier accepts as an added parameter check (`docs/VERIFY.md` §3.10).
//!
//! The answer is read from the IR, the declarations and the type tables only, never from the
//! AST, so it is the same in every round of `finish`, whatever tier a caller has dropped to.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{JType, KLocal, KNull, KType, MemberAst, UnitAst};
use dexrs_idioms::UnitFacts;
use dexrs_ir::{
    BinOp, FieldTarget, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{MethodId, Program};
use dexrs_types::Nullability;

use crate::plan::{KotlinPlanned, RuntimeRole};

/// The parameters found non-null, by JVM position, of each method.
type NonNull = BTreeMap<MethodId, BTreeSet<usize>>;

/// Gives the parameters the rule above finds non-null their type `T`. Whether it changed
/// any.
pub(super) fn infer(unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
    let Some(planned) = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
    else {
        return false;
    };
    let Some(found) = find(facts, planned, fuel) else {
        return false;
    };
    let mut changed = false;
    for c in &mut unit.classes {
        for member in &mut c.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.kotlin.is_some() {
                continue;
            }
            for &i in found.get(&m.id).into_iter().flatten() {
                let Some(p) = m.params.get(i) else {
                    continue;
                };
                if let Some(d) = m.body.locals.get_mut(p.local.index()) {
                    if d.kotlin.is_none() && !d.ty.is_primitive() {
                        d.kotlin = Some(non_null_local(&d.ty));
                        changed = true;
                    }
                }
            }
        }
    }
    changed
}

/// The declaration of a parameter this pass found non-null.
fn non_null_local(ty: &JType) -> KLocal {
    KLocal {
        ty: KType::not_null(ty.clone()),
        null: KNull::NotNull,
        explicit_type: true,
    }
}

/// The non-null parameters of the unit's static methods without metadata; `None` when the
/// fuel ran out.
fn find(facts: &UnitFacts<'_>, planned: &KotlinPlanned, fuel: &mut Fuel) -> Option<NonNull> {
    let mut candidates: Vec<(MethodId, &MethodIr)> = Vec::new();
    for f in facts.methods {
        fuel.consume(1).ok()?;
        if let Some(ir) = f.ir.as_ref() {
            if is_candidate(facts, planned, f.method) {
                candidates.push((f.method, ir));
            }
        }
    }
    // A call that may pass `null` bars its parameter, and with it whatever relied on it.
    let mut barred: BTreeSet<(MethodId, usize)> = BTreeSet::new();
    loop {
        let mut found = NonNull::new();
        loop {
            let mut grew = false;
            for &(m, ir) in &candidates {
                for i in needed(facts, planned, m, ir, &found, fuel)? {
                    if !barred.contains(&(m, i)) {
                        grew |= found.entry(m).or_default().insert(i);
                    }
                }
            }
            if !grew {
                break;
            }
        }
        if !bar_nullable_calls(facts, &found, &mut barred, fuel)? {
            return Some(found);
        }
    }
}

/// Whether `m` is a static method the metadata does not declare, called from no other Kotlin
/// unit and named by no method handle.
fn is_candidate(facts: &UnitFacts<'_>, planned: &KotlinPlanned, m: MethodId) -> bool {
    let program = facts.program;
    program
        .method_def(m)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_static() && !d.access.is_varargs())
        && planned.program.decl_of_method(m).is_none()
        && program.has_xrefs()
        && program
            .xref_stats()
            .is_some_and(|s| s.skipped_definitions == 0)
        && program.handle_refs_to_method(m).is_empty()
        && program.xrefs_to_method(m).iter().all(|site| {
            program.method_def(site.method).is_some_and(|(cd, _)| {
                facts.in_unit(cd.id)
                    || facts
                        .plan
                        .unit_of(cd.id)
                        .is_some_and(|u| !planned.units.is_kotlin_unit(u))
            })
        })
}

/// The parameters of `m` that `null` in would throw for at the start of its code.
fn needed(
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    m: MethodId,
    ir: &MethodIr,
    found: &NonNull,
    fuel: &mut Fuel,
) -> Option<Vec<usize>> {
    let program = facts.program;
    let symbols = program.symbols();
    let mut out = Vec::new();
    let mut need = |v: ValueId| {
        if let Some(i) = ir.params.iter().position(|&p| p == v) {
            if is_plain_reference(program, m, i) {
                out.push(i);
            }
        }
    };
    let mut visited = BTreeSet::new();
    let mut cur = ir.entry;
    while visited.insert(cur) {
        let Some(block) = ir.blocks.get(cur.index()) else {
            break;
        };
        // A handler could turn the exception into something else.
        if !block.catches.is_empty() {
            break;
        }
        for &id in &block.insts {
            fuel.consume(1).ok()?;
            let Some(inst) = ir.insts.get(id.index()) else {
                return Some(out);
            };
            match inst.op {
                Op::Const { .. }
                | Op::Unary { .. }
                | Op::Compare { .. }
                | Op::InstanceOf { .. } => {}
                Op::Binary { op, .. } if !matches!(op, BinOp::Div | BinOp::Rem) => {}
                Op::InstanceGet { obj, .. } => need(obj),
                // A static of the running class (its companion, itself as an object) is read
                // without an initialiser running.
                Op::StaticGet {
                    field: FieldTarget::Field(f),
                    ..
                } if symbols.field(f).class == symbols.method(m).class => {}
                Op::ArrayLength { array, .. } => need(array),
                Op::InstancePut { obj, .. } => {
                    need(obj);
                    return Some(out);
                }
                Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(callee),
                    args,
                    ..
                } => {
                    let args = ir.operands_of(args);
                    if matches!(
                        planned.program.runtime().role_of_method(callee),
                        Some(
                            RuntimeRole::CheckNotNullParameter
                                | RuntimeRole::CheckParameterIsNotNull
                        )
                    ) {
                        // Throws for `null`, else does nothing.
                        for &a in args {
                            need(a);
                        }
                        continue;
                    }
                    let instance = usize::from(kind != InvokeKind::Static);
                    let ctor = symbols.get_string(symbols.method(callee).name) == Some("<init>");
                    if instance == 1 && !ctor {
                        if let Some(&recv) = args.first() {
                            need(recv);
                        }
                    }
                    if (instance == 1 && !ctor) || runs_no_initialiser(program, m, callee) {
                        let decl = facts.sigs.kotlin_method(callee);
                        for (i, &a) in args.iter().enumerate().skip(instance) {
                            let declared = decl.and_then(|d| d.params.get(i)).is_some_and(|s| {
                                s.nullability == Nullability::NotNull && !s.flexible
                            });
                            let inferred = found
                                .get(&callee)
                                .is_some_and(|s| s.contains(&(i - instance)));
                            if declared || inferred {
                                need(a);
                            }
                        }
                    }
                    return Some(out);
                }
                _ => return Some(out),
            }
        }
        match block.term {
            Terminator::Goto(next) => cur = next,
            _ => break,
        }
    }
    Some(out)
}

/// Whether parameter `i` of static method `m` is a reference this pass types: not a raw
/// `FunctionN`, whose type `refine_private_r8_helpers` works out from the callers.
fn is_plain_reference(program: &Program<'_>, m: MethodId, i: usize) -> bool {
    let s = program.symbols();
    s.get_method(m)
        .and_then(|x| s.get_proto(x.proto))
        .and_then(|p| p.params.get(i).copied())
        .is_some_and(|t| s.is_reference(t) && !s.type_desc(t).starts_with("Lkotlin/jvm/functions/"))
}

/// Whether calling static method or constructor `callee` from `m` runs no static initialiser
/// first: its class is the one running, or no class the call initialises has one.
fn runs_no_initialiser(program: &Program<'_>, m: MethodId, callee: MethodId) -> bool {
    let s = program.symbols();
    let owner = s.method(callee).class;
    owner == s.method(m).class
        || crate::pass::objects::class_and_supers_have_no_clinit(program, owner, false)
}

/// Bars every parameter of `found` a call in the unit may pass `null` to. Whether it barred
/// any.
fn bar_nullable_calls(
    facts: &UnitFacts<'_>,
    found: &NonNull,
    barred: &mut BTreeSet<(MethodId, usize)>,
    fuel: &mut Fuel,
) -> Option<bool> {
    let before = barred.len();
    for (&m, params) in found {
        let mut callers: Vec<MethodId> = facts
            .program
            .xrefs_to_method(m)
            .iter()
            .map(|s| s.method)
            .filter(|&c| {
                facts
                    .program
                    .method_def(c)
                    .is_some_and(|(cd, _)| facts.in_unit(cd.id))
            })
            .collect();
        callers.sort_unstable();
        callers.dedup();
        for c in callers {
            let caller = facts.method(c);
            let Some(ir) = caller.and_then(|f| f.ir.as_ref()) else {
                barred.extend(params.iter().map(|&i| (m, i)));
                continue;
            };
            fuel.consume(ir.insts.len() as u64).ok()?;
            let types = caller.and_then(|f| f.types.as_ref());
            for inst in &ir.insts {
                let Op::Invoke {
                    target: InvokeTarget::Method(t),
                    args,
                    ..
                } = inst.op
                else {
                    continue;
                };
                if t != m {
                    continue;
                }
                let args = ir.operands_of(args);
                for &i in params {
                    let non_null = args.get(i).is_some_and(|v| {
                        types.is_some_and(|t| t.nullability(*v) == Nullability::NotNull)
                            || ir
                                .params
                                .iter()
                                .position(|p| p == v)
                                .is_some_and(|p| found.get(&c).is_some_and(|s| s.contains(&p)))
                    });
                    if !non_null {
                        barred.insert((m, i));
                    }
                }
            }
        }
    }
    Some(barred.len() > before)
}
