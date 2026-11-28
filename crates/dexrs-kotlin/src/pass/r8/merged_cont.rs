//! `docs/KOTLIN.md` §4.15, row 1 (`merged continuation`):
//!
//! Coordinates with `crate::coroutines` (`k4coro-api.md`) to handle R8 horizontally-merged
//! continuation and suspend-lambda classes (carrying a `$r8$classId` field of
//! `int`/`short`/`char`/`byte` stored by `<init>` whose `invokeSuspend` switches on that field
//! across multiple sharing functions/cases):
//!
//! - For a merged `ContinuationImpl` / `RestrictedContinuationImpl`, verifies every creation
//!   passes a constant class id and delegates to `coroutines::try_hide_merged_continuation`,
//!   which checks every sharing function has been inverted by §4.2 and hides the class with
//!   `HideKind::Kotlin(KotlinHide::Continuation { function })`.
//! - For a merged `SuspendLambda` / `RestrictedSuspendLambda`, verifies every creation passes a
//!   constant class id and delegates to `coroutines::fold_merged_suspend_lambda`, which folds
//!   every creation site into its case's `ExprKind::KLambda` (`LambdaOrigin::SuspendClass`) and
//!   hides the class with `HideKind::Kotlin(KotlinHide::LambdaClass)` once zero references remain.

use std::collections::BTreeSet;

use dexrs_ast::{
    Case, CaseLabel, ExprKind, KLog, Literal, MemberAst, Stmt, UnitAst, WhenCond, WhenOrigin,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts};
use dexrs_ir::{ConstValue, Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::ClassId;

use crate::coroutines::{
    MergedMachineInfo, MergedMachineKind, fold_merged_suspend_lambda, merged_machine_info_in_unit,
    try_hide_merged_continuation,
};
use crate::pass::metadata::km_ast::planned_of;

/// Pass name in `docs/KOTLIN.md` §4.15.
pub(crate) const PASS_NAME: &str = "merged continuation";

/// Row 1 of `docs/KOTLIN.md` §4.15 (`merged continuation`).
pub(crate) struct MergedContinuationPass;

/// Static instance registered in `pass::r8::ROWS`.
pub(crate) static MERGED_CONTINUATION: MergedContinuationPass = MergedContinuationPass;

fn const_i32(ir: &MethodIr, v: ValueId) -> Option<i32> {
    let Def::Inst(iid) = ir.value(v)?.def else {
        return None;
    };
    match ir.inst(iid)?.op {
        Op::Const {
            value: ConstValue::I32(k),
            ..
        } => Some(k),
        _ => None,
    }
}

/// Why [`all_creations_pass_const_id`] said no.
enum CreationCheck {
    /// Every creation passes a constant class id.
    Constant,
    /// Some creation passes a non-constant id (or its caller cannot be lifted).
    NotConstant,
    /// The budget ran out before every creation was checked.
    Budget,
}

/// Checks that every creation site of `info.class` outside `info.class` itself passes a
/// compile-time constant integer class-id argument to the constructor (`docs/KOTLIN.md` §4.15:
/// "each function's creation passes a constant id that selects its case"). Charges one fuel
/// per xref site and each lifted caller's size.
fn all_creations_pass_const_id(
    facts: &UnitFacts<'_>,
    info: &MergedMachineInfo,
    fuel: &mut Fuel,
) -> CreationCheck {
    let program = facts.program;
    for &(ctor, id_arg_idx) in &info.ctor_id_params {
        let mut checked_callers = BTreeSet::new();
        for site in program.xrefs_to_method(ctor) {
            if fuel.consume(1).is_err() {
                return CreationCheck::Budget;
            }
            if program
                .method_def(site.method)
                .is_some_and(|(cd, _)| cd.id == info.class)
            {
                continue;
            }
            if !checked_callers.insert(site.method) {
                continue;
            }
            if fuel.is_exhausted() {
                return CreationCheck::Budget;
            }
            let Some(caller_ir) = facts.ir(site.method) else {
                return CreationCheck::NotConstant;
            };
            if fuel.consume((caller_ir.insts.len() as u64).max(1)).is_err() {
                return CreationCheck::Budget;
            }
            for inst in &caller_ir.insts {
                if let Op::Invoke {
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = inst.op
                {
                    if m == ctor {
                        let a = caller_ir.operands_of(args);
                        // `args[0]` is `this`; `id_arg_idx` is 0-based excluding `this`.
                        let Some(&id_val) = a.get(id_arg_idx + 1) else {
                            return CreationCheck::NotConstant;
                        };
                        if const_i32(&caller_ir, id_val).is_none() {
                            return CreationCheck::NotConstant;
                        }
                    }
                }
            }
        }
    }
    CreationCheck::Constant
}

/// The `when (this.<id>)` (`WhenOrigin::IntSwitch`) §4.6 may have made of `invokeSuspend`'s
/// outer `switch` turned back into that `switch`, which is the shape
/// `coroutines::fold_merged_suspend_lambda` reads (§4.6 runs before this §4.15 row in every
/// round). Only a statement-position `when` with constant integer labels, no subject binding
/// and value-less arms is converted. Returns the original top-level statements when it
/// changed anything, so the caller can restore them if the fold does not happen.
fn outer_when_to_switch(unit: &mut UnitAst, info: &MergedMachineInfo) -> Option<Vec<Stmt>> {
    let class = unit.class_mut(info.class)?;
    let method = class.members.iter_mut().find_map(|mem| match mem {
        MemberAst::Method(mast) if mast.id == info.invoke_suspend => Some(mast),
        _ => None,
    })?;
    let pos = method.body.stmts.iter().position(|st| {
        matches!(st, Stmt::Expr(expr) if matches!(&expr.kind, ExprKind::When(when)
            if when.origin == WhenOrigin::IntSwitch
                && when.subject.as_ref().is_some_and(|sub| sub.binding.is_none())))
    })?;
    let Some(Stmt::Expr(expr)) = method.body.stmts.get(pos) else {
        return None;
    };
    let ExprKind::When(when) = &expr.kind else {
        return None;
    };
    let subject = when.subject.as_ref()?.e.clone();
    let mut cases = Vec::with_capacity(when.arms.len() + 1);
    for arm in &when.arms {
        if arm.body.value.is_some() {
            return None;
        }
        let mut labels = Vec::with_capacity(arm.conds.len());
        for cond in &arm.conds {
            let WhenCond::Value(val) = cond else {
                return None;
            };
            let ExprKind::Lit(
                lit @ (Literal::Int(_) | Literal::Byte(_) | Literal::Short(_) | Literal::Char(_)),
            ) = &val.kind
            else {
                return None;
            };
            labels.push(CaseLabel::Lit(lit.clone()));
        }
        cases.push(Case {
            labels,
            is_default: false,
            body: arm.body.stmts.clone(),
        });
    }
    if let Some(el) = &when.else_ {
        if el.value.is_some() {
            return None;
        }
        cases.push(Case {
            labels: Vec::new(),
            is_default: true,
            body: el.stmts.clone(),
        });
    }
    let original = method.body.stmts.clone();
    if let Some(slot) = method.body.stmts.get_mut(pos) {
        *slot = Stmt::Switch { subject, cases };
    }
    Some(original)
}

/// Puts back the statements [`outer_when_to_switch`] replaced.
fn restore_invoke_suspend(unit: &mut UnitAst, info: &MergedMachineInfo, stmts: Vec<Stmt>) {
    let Some(class) = unit.class_mut(info.class) else {
        return;
    };
    for mem in &mut class.members {
        if let MemberAst::Method(m) = mem {
            if m.id == info.invoke_suspend {
                m.body.stmts = stmts;
                return;
            }
        }
    }
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>) {
    log.retain(|(p, k)| !(*p == PASS_NAME && matches!(k, KLog::Refused(_))));
}

impl Pass for MergedContinuationPass {
    fn name(&self) -> &'static str {
        PASS_NAME
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        if fuel.is_exhausted() {
            return false;
        }
        let kp = &planned.program;
        let candidate_classes: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && kp.facts().machine(c.id).is_some())
            .map(|c| c.id)
            .collect();

        let mut changed = false;
        for cid in candidate_classes {
            if fuel.consume(1).is_err() {
                return changed;
            }
            if let Some(c) = unit.class_mut(cid) {
                clear_refusals(&mut c.kotlin_log);
            }
            let Some(info) = merged_machine_info_in_unit(facts, cid, fuel) else {
                continue;
            };
            match all_creations_pass_const_id(facts, &info, fuel) {
                CreationCheck::Constant => {}
                // Stop cleanly: an exhausted check says nothing about the class id.
                CreationCheck::Budget => return changed,
                CreationCheck::NotConstant => {
                    if let Some(c) = unit.class_mut(cid) {
                        c.kotlin_log
                            .push((PASS_NAME, KLog::Refused("non-constant class id".into())));
                    }
                    continue;
                }
            }

            let res = match info.kind {
                MergedMachineKind::Continuation { .. } => {
                    try_hide_merged_continuation(unit, facts, cid, fuel)
                }
                MergedMachineKind::SuspendLambda { .. } => {
                    let original = outer_when_to_switch(unit, &info);
                    let res = fold_merged_suspend_lambda(unit, facts, cid, fuel);
                    if !matches!(res, Ok(true)) {
                        if let Some(stmts) = original {
                            restore_invoke_suspend(unit, &info, stmts);
                        }
                    }
                    res
                }
            };
            match res {
                Ok(true) => {
                    if let Some(c) = unit.class_mut(cid) {
                        c.kotlin_log.push((PASS_NAME, KLog::Rewrite));
                    }
                    changed = true;
                }
                Ok(false) => {}
                Err(why) => {
                    if let Some(c) = unit.class_mut(cid) {
                        c.kotlin_log.push((PASS_NAME, KLog::Refused(why.into())));
                    }
                }
            }
        }

        changed
    }
}
