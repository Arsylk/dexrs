//! R8 horizontally-merged continuation and suspend-lambda detection (`docs/KOTLIN.md` §4.2, §4.15;
//! `k4coro-api.md`).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_idioms::UnitFacts;
use dexrs_ir::{BinOp, BlockId, Fuel, InvokeTarget, MethodIr, Op, Terminator, ValueId};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};

use super::canon::{
    const_i32, extract_dispatch_switch, find_invoke_suspend, is_class_id_field_type,
    is_rbi_default_block, unwrap_cast,
};
use crate::cx::PlanCx;
use crate::plan::{KotlinPlanned, KotlinProgram, MachineKind, shape};

/// Kind of an R8-merged coroutine state-machine class (`docs/KOTLIN.md` §4.15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MergedMachineKind {
    /// Merged `ContinuationImpl` / `RestrictedContinuationImpl` serving several named `suspend`
    /// functions, one per `class_id` case in `invokeSuspend`.
    Continuation {
        /// `(class_id, owner_function)` for each case of `invokeSuspend`, sorted by `class_id`.
        /// `default` case uses its inferred `class_id` when known (from constructors / sites) or
        /// `None` if only reachable via default.
        cases: Vec<(Option<i32>, MethodId)>,
    },
    /// Merged `SuspendLambda` / `RestrictedSuspendLambda` whose `invokeSuspend` switches on
    /// `id_field` across multiple lambda bodies.
    SuspendLambda {
        /// Explicit switch keys present in `invokeSuspend` (plus `has_default` when the default
        /// arm holds an additional merged case, as R8 emits for `0..N-1` + default = `N`).
        keys: Vec<i32>,
        /// Whether the outer switch's default arm holds a valid merged lambda case.
        has_default: bool,
    },
}

/// Structural description of an R8 horizontally-merged continuation or suspend-lambda class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MergedMachineInfo {
    /// The merged state-machine class.
    pub class: ClassId,
    /// Its machine kind from `ProgramFacts::machine`.
    pub machine_kind: MachineKind,
    /// The `$r8$classId` instance field (`I`, `S`, `C`, or `B`).
    pub id_field: FieldId,
    /// Constructors of `class` mapped to the 0-based argument index (excluding `this`) that stores
    /// into `id_field`.
    pub ctor_id_params: Vec<(MethodId, usize)>,
    /// The `invokeSuspend(Object)Object` method on `class`.
    pub invoke_suspend: MethodId,
    /// Continuation vs suspend-lambda case summary.
    pub kind: MergedMachineKind,
}

/// Inspects `class` and returns `Some(MergedMachineInfo)` if `class` is an R8 horizontally-merged
/// continuation or suspend-lambda class (`docs/KOTLIN.md` §4.15), or `None` if it is a single-owner
/// machine or not a state machine.
///
/// Pure and deterministic; charges lifts to `cx`'s fuel.
#[must_use]
pub(crate) fn merged_machine_info(cx: &PlanCx<'_>, class: ClassId) -> Option<MergedMachineInfo> {
    let lift = |m: MethodId| cx.lift(m);
    detect_merged_machine(cx.program(), cx.kotlin(), class, &lift)
}

/// Fast AST-pass variant of [`merged_machine_info`] using `UnitFacts` (lifts `class`'s
/// constructors and `invokeSuspend` via `facts.ir` under `fuel`).
#[must_use]
pub(crate) fn merged_machine_info_in_unit(
    facts: &UnitFacts<'_>,
    class: ClassId,
    fuel: &mut Fuel,
) -> Option<MergedMachineInfo> {
    let planned = facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())?;
    if fuel.consume(4).is_err() {
        return None;
    }
    let lift = |m: MethodId| facts.ir(m).map(std::borrow::Cow::into_owned);
    detect_merged_machine(facts.program, &planned.program, class, &lift)
}

/// Returns `true` if `class` is an R8 horizontally-merged state machine (either `Continuation` or
/// `SuspendLambda`).
#[allow(
    dead_code,
    reason = "re-exported seam for k4r8 (pass/r8.rs) per k4coro-api.md"
)]
#[must_use]
pub(crate) fn is_merged_machine(facts: &UnitFacts<'_>, class: ClassId, fuel: &mut Fuel) -> bool {
    merged_machine_info_in_unit(facts, class, fuel).is_some()
}

/// Core detector shared between `PlanCx` and `UnitFacts` callers.
fn detect_merged_machine(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: ClassId,
    lift: &dyn Fn(MethodId) -> Option<MethodIr>,
) -> Option<MergedMachineInfo> {
    let mc = kp.facts().machine(class)?;
    let def = program.get_class_by_id(class)?;
    let invoke_suspend = find_invoke_suspend(program, class)?;
    let ir = lift(invoke_suspend)?;
    let this_val = shape::param(&ir, 0)?;

    // Collect fields of `class` that are mutated anywhere inside `invokeSuspend`.
    // `$r8$classId` is never mutated inside `invokeSuspend` (it is set only in `<init>`).
    let mut written_fields: BTreeSet<FieldId> = BTreeSet::new();
    for inst in &ir.insts {
        if let Op::InstancePut { field, .. } = inst.op {
            if program.symbols().field(field).class == def.ty {
                written_fields.insert(field);
            }
        }
    }

    // Look in the entry block of `invokeSuspend` for an `InstanceGet` of an integer-like field
    // of `class` on `this` that is NOT mutated in `invokeSuspend` and feeds an outer dispatch.
    let entry_blk = ir.block(ir.entry)?;
    let mut id_dispatch = None;
    for &ii in &entry_blk.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        let Op::InstanceGet {
            dst, obj, field, ..
        } = inst.op
        else {
            continue;
        };
        if unwrap_cast(&ir, obj) != this_val {
            continue;
        }
        if program.symbols().field(field).class != def.ty {
            continue;
        }
        if written_fields.contains(&field) || !is_class_id_field_type(program, field) {
            continue;
        }
        if let Some(sw) = extract_dispatch_switch(&ir, ir.entry, dst) {
            // An outer `$r8$classId` dispatch's default arm is ANOTHER valid case, NEVER the
            // `"call to 'resume' before 'invoke' with coroutine"` throw!
            if !is_rbi_default_block(&ir, sw.default, program, kp.facts()) {
                id_dispatch = Some((field, sw));
                break;
            }
        }
    }
    let (id_field, sw) = id_dispatch?;

    // Verify constructors of `class` store an integer-like parameter into `id_field`.
    let mut ctor_id_params = Vec::new();
    for m in &def.methods {
        if shape::name(program, m.id) != "<init>" || m.code.is_none() {
            continue;
        }
        let Some(c_ir) = lift(m.id) else { continue };
        let Some(c_this) = shape::param(&c_ir, 0) else {
            continue;
        };
        for inst in &c_ir.insts {
            if let Op::InstancePut {
                obj, field, value, ..
            } = inst.op
            {
                if field == id_field && unwrap_cast(&c_ir, obj) == c_this {
                    if let Some(idx) = c_ir.params.iter().position(|&p| p == value) {
                        if idx >= 1 {
                            ctor_id_params.push((m.id, idx - 1));
                            break;
                        }
                    }
                }
            }
        }
    }
    if ctor_id_params.is_empty() {
        return None;
    }

    let kind = if mc.kind.is_continuation() {
        let cases = extract_merged_continuation_cases(program, kp, def.ty, &ir, &sw)?;
        if cases.len() < 2 {
            return None;
        }
        MergedMachineKind::Continuation { cases }
    } else {
        let keys: Vec<i32> = sw.cases.keys().copied().collect();
        if keys.is_empty() {
            return None;
        }
        MergedMachineKind::SuspendLambda {
            keys,
            has_default: true,
        }
    };

    Some(MergedMachineInfo {
        class,
        machine_kind: mc.kind,
        id_field,
        ctor_id_params,
        invoke_suspend,
        kind,
    })
}

/// Checks whether a single arm starting at `arm_start` of a `ContinuationImpl.invokeSuspend` has
/// the canonical callback shape:
/// `this.result = p1; this.label |= 0x80000000; return owner(<receiver?>, <zeros>, this)`
/// (allowing `this.result = p1; this.label |= 0x80000000` to have been hoisted into `ir.entry`
/// before the `$r8$classId` switch).
pub(crate) fn extract_continuation_callback_owner(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    ir: &MethodIr,
    arm_start: BlockId,
    pre_set_result: bool,
    pre_or_label: bool,
) -> Option<MethodId> {
    let this_val = shape::param(ir, 0)?;
    let p1_val = shape::param(ir, 1)?;
    let cont_types: BTreeSet<TypeId> = kp
        .runtime()
        .types(crate::plan::RuntimeRole::Continuation)
        .into_iter()
        .collect();
    let bases = kp.runtime().machine_bases();

    let mut cur = arm_start;
    let mut visited = BTreeSet::new();
    let mut saw_result_put = pre_set_result;
    let mut saw_label_or = pre_or_label;
    let mut label_or_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut label_reads: BTreeSet<ValueId> = BTreeSet::new();
    let mut callback: Option<(MethodId, ValueId)> = None;

    for _ in 0..16 {
        if !visited.insert(cur) {
            return None;
        }
        let blk = ir.block(cur)?;
        if !blk.catches.is_empty() {
            return None;
        }
        for &ii in &blk.insts {
            let inst = ir.inst(ii)?;
            match inst.op {
                Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => {}
                Op::InstanceGet {
                    dst, obj, field, ..
                } if unwrap_cast(ir, obj) == this_val
                    && program.symbols().field(field).class == class_ty =>
                {
                    if program
                        .symbols()
                        .type_desc(program.symbols().field(field).ty)
                        == "I"
                    {
                        label_reads.insert(dst);
                    }
                }
                Op::Binary {
                    dst,
                    op: BinOp::Or,
                    lhs,
                    rhs,
                    ..
                } => {
                    let is_min = const_i32(ir, lhs) == Some(i32::MIN)
                        || const_i32(ir, rhs) == Some(i32::MIN);
                    let uses_label = label_reads.contains(&lhs) || label_reads.contains(&rhs);
                    if is_min && uses_label {
                        label_or_vals.insert(dst);
                    } else {
                        return None;
                    }
                }
                Op::InstancePut {
                    obj, field, value, ..
                } if unwrap_cast(ir, obj) == this_val
                    && program.symbols().field(field).class == class_ty =>
                {
                    if value == p1_val {
                        saw_result_put = true;
                    } else if label_or_vals.contains(&value) {
                        saw_label_or = true;
                    } else {
                        return None;
                    }
                }
                Op::Invoke {
                    target: InvokeTarget::Method(callee),
                    args,
                    dst: Some(dst),
                    ..
                } if callback.is_none() => {
                    let ops = ir.operands_of(args);
                    let last = ops.last().copied()?;
                    if unwrap_cast(ir, last) != this_val {
                        return None;
                    }
                    let (ps, ret) = shape::signature(program, callee)?;
                    if ret != program.object_type() {
                        return None;
                    }
                    let last_ty = ps.last().copied()?;
                    if !cont_types.contains(&last_ty)
                        && !bases.contains(&last_ty)
                        && last_ty != class_ty
                    {
                        return None;
                    }
                    callback = Some((callee, dst));
                }
                _ => return None,
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(Some(v)) => {
                let (callee, dst) = callback?;
                if v == dst && saw_result_put && saw_label_or {
                    return Some(callee);
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

fn extract_merged_continuation_cases(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    ir: &MethodIr,
    sw: &super::canon::DispatchSwitch,
) -> Option<Vec<(Option<i32>, MethodId)>> {
    let this_val = shape::param(ir, 0)?;
    let p1_val = shape::param(ir, 1)?;
    let entry_blk = ir.block(ir.entry)?;
    let mut pre_result = false;
    let mut pre_or = false;
    let mut label_or_vals: BTreeSet<ValueId> = BTreeSet::new();
    for &ii in &entry_blk.insts {
        let Some(inst) = ir.inst(ii) else { continue };
        match inst.op {
            Op::Binary {
                dst,
                op: BinOp::Or,
                lhs,
                rhs,
                ..
            } if const_i32(ir, lhs) == Some(i32::MIN) || const_i32(ir, rhs) == Some(i32::MIN) => {
                label_or_vals.insert(dst);
            }
            Op::InstancePut {
                obj, field, value, ..
            } if unwrap_cast(ir, obj) == this_val
                && program.symbols().field(field).class == class_ty =>
            {
                if value == p1_val {
                    pre_result = true;
                } else if label_or_vals.contains(&value) {
                    pre_or = true;
                }
            }
            _ => {}
        }
    }

    let mut cases: BTreeMap<Option<i32>, MethodId> = BTreeMap::new();
    for (key, target) in sw.arms() {
        let owner = extract_continuation_callback_owner(
            program, kp, class_ty, ir, target, pre_result, pre_or,
        )?;
        cases.insert(key, owner);
    }
    let mut out: Vec<(Option<i32>, MethodId)> = cases.into_iter().collect();
    // Sort explicit keys first in ascending order, then `None` (default) last.
    out.sort_by_key(|(k, _)| match k {
        Some(v) => (0u8, *v),
        None => (1u8, i32::MAX),
    });
    Some(out)
}
