//! `docs/KOTLIN.md` §4.8, Intrinsics:
//! - `parameter check` (`checkNotNullParameter` / `checkParameterIsNotNull`)
//! - `R8 parameter check` (leading unused `p.getClass()`)
//! - `missing check` (non-null parameters whose check R8 removed, §11 D6)
//! - `expression check` (`checkNotNullExpressionValue` / `checkExpressionValueIsNotNull`)
//! - `!!` (`checkNotNull(Object)` + lateinit dead `return null` cleanup)
//! - `areEqual` and `areEqual (IEEE)`
//! - `non-null cast` (`checkNotNull(Object, String)` + `check-cast T`)
//! - `compare` (`Intrinsics.compare(II)/(JJ)` -> `a.compareTo(b)`)

use dexrs_ast::{
    ClassAst, Expr, ExprKind, JBinOp, JType, KFlags, KInit, KLocal, KLog, KNull, KType, LambdaBody,
    Literal, LocalId, LocalRole, MemberAst, MethodAst, MethodKind, NameHint, PropRef, Stmt,
    UnitAst,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget, MethodIr, Op};
use dexrs_model::{MethodId, Prim, Program, Symbols};
use dexrs_types::Nullability;

use crate::pass::exprs::{stmt_for_each_child_list_mut, stmt_for_each_expr_mut, type_desc};
use crate::pass::{KotlinRow, RowScope};
use crate::plan::{KotlinPlanned, RuntimeRole, StrippedKotlinMode};

struct ParameterCheckPass;
struct R8ParameterCheckPass;
struct MissingCheckPass;
struct ExpressionCheckPass;
struct NotNullPass;
struct AreEqualPass;
struct AreEqualIeeePass;
struct NonNullCastPass;
struct ComparePass;

static PARAMETER_CHECK: ParameterCheckPass = ParameterCheckPass;
static R8_PARAMETER_CHECK: R8ParameterCheckPass = R8ParameterCheckPass;
static MISSING_CHECK: MissingCheckPass = MissingCheckPass;
static EXPRESSION_CHECK: ExpressionCheckPass = ExpressionCheckPass;
static NOT_NULL: NotNullPass = NotNullPass;
static ARE_EQUAL: AreEqualPass = AreEqualPass;
static ARE_EQUAL_IEEE: AreEqualIeeePass = AreEqualIeeePass;
static NON_NULL_CAST: NonNullCastPass = NonNullCastPass;
static COMPARE: ComparePass = ComparePass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.8's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&PARAMETER_CHECK, RowScope::Body, "4.8"),
    KotlinRow::late(&R8_PARAMETER_CHECK, RowScope::Body, "4.8"),
    KotlinRow::late(&MISSING_CHECK, RowScope::Body, "4.8"),
    KotlinRow::late(&EXPRESSION_CHECK, RowScope::Body, "4.8"),
    KotlinRow::late(&NOT_NULL, RowScope::Body, "4.8"),
    KotlinRow::late(&ARE_EQUAL, RowScope::Body, "4.8"),
    KotlinRow::late(&ARE_EQUAL_IEEE, RowScope::Body, "4.8"),
    KotlinRow::late(&NON_NULL_CAST, RowScope::Body, "4.8"),
    KotlinRow::late(&COMPARE, RowScope::Body, "4.8"),
];

const MAX_WALK: usize = walk::WALK_DEPTH;
const NON_NULL_CAST_PREFIX: &str = "null cannot be cast to non-null type ";

fn kotlin_planned<'a>(facts: &'a UnitFacts<'a>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()?
        .as_any()
        .downcast_ref::<KotlinPlanned>()
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, k)| !(*p == pass && matches!(k, KLog::Refused(_))));
}

fn clear_pass(log: &mut Vec<(&'static str, KLog)>, pass: &'static str) {
    log.retain(|(p, _)| *p != pass);
}

fn method_name(symbols: &Symbols, m: MethodId) -> Option<&str> {
    symbols.get_string(symbols.get_method(m)?.name)
}

fn is_object_get_class(symbols: &Symbols, m: MethodId) -> bool {
    let Some(sym) = symbols.get_method(m) else {
        return false;
    };
    if symbols.get_string(sym.name) != Some("getClass") {
        return false;
    }
    let Some(proto) = symbols.get_proto(sym.proto) else {
        return false;
    };
    proto.params.is_empty() && type_desc(symbols, proto.ret) == Some("Ljava/lang/Class;")
}

/// Whether kotlinc emits parameter null checks for method `m` (`docs/KOTLIN.md` §4.8):
/// not private (unless `operator`), not synthetic, not bridge, not a `@JvmStatic` proxy,
/// not an inline lambda, not a value-class `-impl` method.
fn is_kotlinc_checked_method(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    class: &ClassAst,
    m: &MethodAst,
) -> Result<(), &'static str> {
    if m.access.is_synthetic() {
        return Err("synthetic method");
    }
    if m.access.is_bridge() {
        return Err("bridge method");
    }
    if m.kind == MethodKind::StaticInit {
        return Err("static initialiser");
    }
    let mname = method_name(program.symbols(), m.id).unwrap_or("");
    if mname.ends_with("-impl") {
        return Err("value-class -impl method");
    }
    // Check whether this method is an operator function.
    let is_operator = m
        .kotlin
        .as_ref()
        .is_some_and(|kf| kf.modifiers.flags.contains(KFlags::OPERATOR))
        || planned
            .program
            .decl_of_method(m.id)
            .and_then(|d| planned.program.index().function(d))
            .is_some_and(|f| f.flags.is_operator());
    if m.access.is_private() && !is_operator {
        return Err("private non-operator method");
    }
    // A `@JvmStatic` proxy on an outer class has no metadata declaration on the outer class.
    if m.access.is_static()
        && m.kind != MethodKind::Constructor
        && !planned.program.facts().objects().contains(&class.id)
        && !planned.program.facts().companions().contains_key(&class.id)
        && !(planned.program.options().stripped != StrippedKotlinMode::Off
            && (planned.program.facts().is_structural_facade(class.id)
                || planned
                    .program
                    .facts()
                    .structural_companions()
                    .contains_key(&class.id)))
        && planned.program.decl_of_method(m.id).is_none()
    {
        return Err("no metadata declaration");
    }
    Ok(())
}

/// Whether parameter `param_idx` (0-based into `m.params`) is declared non-null by Kotlin
/// metadata or `MethodAst::kotlin`.
fn param_is_declared_non_null(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    m: &MethodAst,
    param_idx: usize,
) -> bool {
    if let Some(kf) = &m.kotlin {
        let off = usize::from(kf.receiver_local.is_some());
        if param_idx == 0 && kf.receiver_local.is_some() {
            if let Some(r) = &kf.receiver {
                return !r.nullable && !r.flexible;
            }
        } else if let Some(kp) = kf.params.get(param_idx.saturating_sub(off)) {
            return !kp.ty.nullable && !kp.ty.flexible;
        }
    }
    let Some(decl) = planned.program.kotlin_decl(program, m.id) else {
        return false;
    };
    let slot_idx = param_idx + usize::from(!m.kind.is_static());
    decl.params
        .get(slot_idx)
        .is_some_and(|s| s.nullability == Nullability::NotNull && !s.flexible)
}

fn ensure_param_non_null_local(m: &mut MethodAst, local: LocalId) -> bool {
    if m.kotlin.is_some() {
        return false;
    }
    let Some(decl) = m.body.locals.get_mut(local.index()) else {
        return false;
    };
    if decl.ty.is_primitive() || decl.kotlin.is_some() {
        return false;
    }
    decl.kotlin = Some(KLocal {
        ty: KType::not_null(decl.ty.clone()),
        null: KNull::NotNull,
        explicit_type: true,
    });
    true
}

fn apply_intrinsic_name_hint(m: &mut MethodAst, local: LocalId, name: &str) {
    if name.is_empty() || name.starts_with('<') {
        return;
    }
    let Some(decl) = m.body.locals.get_mut(local.index()) else {
        return;
    };
    let can_replace = matches!(
        decl.name_hint,
        None | Some(NameHint::Proposed(_) | NameHint::ToString(_))
    );
    if can_replace {
        decl.name_hint = Some(NameHint::Intrinsic(name.into()));
    }
}

/// Invokes `f` on the leading statement list where entry parameter checks sit: skips leading
/// `CtorCall`, `Comment`, and uninitialised `Declare`, and descends through nested leading
/// `Labeled`/`Nested` wrappers if present (e.g. `ControlKt.colour`).
fn with_leading_check_list_mut(stmts: &mut Vec<Stmt>, f: impl FnOnce(&mut Vec<Stmt>, usize)) {
    fn descend(stmts: &mut Vec<Stmt>, depth: usize, f: impl FnOnce(&mut Vec<Stmt>, usize)) {
        let mut i = 0;
        while let Some(s) = stmts.get(i) {
            match s {
                Stmt::CtorCall { .. } | Stmt::Comment(_) | Stmt::Declare { init: None, .. } => {
                    i += 1;
                }
                _ => break,
            }
        }
        if depth < 8 {
            if let Some(Stmt::Labeled { stmt, .. }) = stmts.get_mut(i) {
                if let Stmt::Nested(inner) = &mut **stmt {
                    descend(inner, depth + 1, f);
                    return;
                }
            }
            if let Some(Stmt::Nested(inner)) = stmts.get_mut(i) {
                descend(inner, depth + 1, f);
                return;
            }
        }
        f(stmts, i);
    }
    descend(stmts, 0, f);
}

fn is_param_check_role(planned: &KotlinPlanned, m: MethodId) -> bool {
    matches!(
        planned.program.runtime().role_of_method(m),
        Some(RuntimeRole::CheckNotNullParameter | RuntimeRole::CheckParameterIsNotNull)
    )
}

fn count_param_checks_in_stmts(
    stmts: &[Stmt],
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    depth: usize,
) -> usize {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return 0;
    }
    let mut n = 0;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return n;
        }
        walk::stmt_parts(s, &mut |part| match part {
            walk::Part::Expr(e) => {
                n += count_role_calls_in_expr(
                    e,
                    planned,
                    &[
                        RuntimeRole::CheckNotNullParameter,
                        RuntimeRole::CheckParameterIsNotNull,
                    ],
                    fuel,
                    depth + 1,
                );
            }
            walk::Part::Stmts(list) => {
                n += count_param_checks_in_stmts(list, planned, fuel, depth + 1);
            }
        });
    }
    n
}

fn count_role_calls_in_expr(
    e: &Expr,
    planned: &KotlinPlanned,
    roles: &[RuntimeRole],
    fuel: &mut Fuel,
    depth: usize,
) -> usize {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return 0;
    }
    let mut n = 0;
    if let ExprKind::Call {
        target: InvokeTarget::Method(m),
        ..
    } = &e.kind
    {
        if planned
            .program
            .runtime()
            .role_of_method(*m)
            .is_some_and(|r| roles.contains(&r))
        {
            n += 1;
        }
    }
    walk::expr_parts(e, &mut |part| match part {
        walk::Part::Expr(c) => {
            n += count_role_calls_in_expr(c, planned, roles, fuel, depth + 1);
        }
        walk::Part::Stmts(list) => {
            n += count_role_calls_in_stmts(list, planned, roles, fuel, depth + 1);
        }
    });
    n
}

fn count_role_calls_in_stmts(
    stmts: &[Stmt],
    planned: &KotlinPlanned,
    roles: &[RuntimeRole],
    fuel: &mut Fuel,
    depth: usize,
) -> usize {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return 0;
    }
    let mut n = 0;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return n;
        }
        walk::stmt_parts(s, &mut |part| match part {
            walk::Part::Expr(e) => {
                n += count_role_calls_in_expr(e, planned, roles, fuel, depth + 1);
            }
            walk::Part::Stmts(list) => {
                n += count_role_calls_in_stmts(list, planned, roles, fuel, depth + 1);
            }
        });
    }
    n
}

impl Pass for ParameterCheckPass {
    fn name(&self) -> &'static str {
        "parameter check"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let rt = planned.program.runtime();
        if rt.methods(RuntimeRole::CheckNotNullParameter).is_empty()
            && rt.methods(RuntimeRole::CheckParameterIsNotNull).is_empty()
        {
            return false;
        }
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            // Snapshot class metadata needed for eligibility without borrowing `class` mutably.
            let class_id = class.id;
            let class_access = class.access;
            let class_kind = class.kind;
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "parameter check");
                let total_before = count_param_checks_in_stmts(&m.body.stmts, planned, fuel, 0);
                if total_before == 0 {
                    continue;
                }
                // Build a minimal view for eligibility check.
                let eligible = is_kotlinc_checked_method_parts(facts.program, planned, class_id, m);
                let _ = (class_access, class_kind);

                let param_locals: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
                let param_non_null: Vec<bool> = (0..m.params.len())
                    .map(|pidx| param_is_declared_non_null(facts.program, planned, m, pidx))
                    .collect();
                let mut hints_and_locals: Vec<(LocalId, String)> = Vec::new();
                let mut rewrites = 0usize;
                let mut leading_refusals: Vec<&'static str> = Vec::new();
                let mut leading_seen = 0usize;

                with_leading_check_list_mut(&mut m.body.stmts, |list, start| {
                    let mut remove_indices: Vec<usize> = Vec::new();
                    let mut prev_param: Option<usize> = None;
                    let mut idx = start;
                    while let Some(s) = list.get(idx) {
                        if matches!(s, Stmt::Comment(_) | Stmt::Declare { init: None, .. }) {
                            idx += 1;
                            continue;
                        }
                        let Stmt::Expr(Expr {
                            kind:
                                ExprKind::Call {
                                    recv: None,
                                    target: InvokeTarget::Method(callee),
                                    args,
                                    ..
                                },
                            ..
                        }) = s
                        else {
                            break;
                        };
                        if !is_param_check_role(planned, *callee) {
                            break;
                        }
                        leading_seen += 1;
                        let refusal: Option<&'static str> = match eligible {
                            Err(why) => Some(why),
                            Ok(()) => {
                                if let [arg0, arg1] = args.as_slice() {
                                    if let Some(lid) = walk::as_local(arg0) {
                                        if let Some(pidx) =
                                            param_locals.iter().position(|&p| p == lid)
                                        {
                                            if prev_param.is_some_and(|pp| pidx <= pp) {
                                                Some("out of parameter order")
                                            } else if !param_non_null
                                                .get(pidx)
                                                .copied()
                                                .unwrap_or(false)
                                            {
                                                Some("parameter not declared non-null")
                                            } else {
                                                prev_param = Some(pidx);
                                                let name = match &arg1.kind {
                                                    ExprKind::Lit(Literal::Str(js)) => {
                                                        js.to_string()
                                                    }
                                                    _ => String::new(),
                                                };
                                                hints_and_locals.push((lid, name));
                                                None
                                            }
                                        } else {
                                            Some("checked value is not a parameter")
                                        }
                                    } else {
                                        Some("checked value is not a parameter")
                                    }
                                } else {
                                    Some("unexpected argument count")
                                }
                            }
                        };
                        if let Some(why) = refusal {
                            leading_refusals.push(why);
                            // Once a leading check is kept on an eligible method, stop deleting
                            // subsequent parameter checks so kotlinc does not hoist them ahead of
                            // the kept call (preserving effect/exception order per §4.8).
                            if eligible.is_ok() {
                                break;
                            }
                        } else {
                            remove_indices.push(idx);
                            rewrites += 1;
                        }
                        idx += 1;
                    }
                    for &ri in remove_indices.iter().rev() {
                        list.remove(ri);
                    }
                });

                for (lid, name) in hints_and_locals {
                    apply_intrinsic_name_hint(m, lid, &name);
                    ensure_param_non_null_local(m, lid);
                }
                for _ in 0..rewrites {
                    m.kotlin_log.push(("parameter check", KLog::Rewrite));
                    changed = true;
                }
                for why in leading_refusals {
                    m.kotlin_log
                        .push(("parameter check", KLog::Refused(why.into())));
                }
                let remaining_elsewhere = total_before.saturating_sub(leading_seen);
                for _ in 0..remaining_elsewhere {
                    m.kotlin_log.push((
                        "parameter check",
                        KLog::Refused("not at method entry".into()),
                    ));
                }
            }
        }
        changed
    }
}

fn is_kotlinc_checked_method_parts(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    class_id: dexrs_model::ClassId,
    m: &MethodAst,
) -> Result<(), &'static str> {
    if m.access.is_synthetic() {
        return Err("synthetic method");
    }
    if m.access.is_bridge() {
        return Err("bridge method");
    }
    if m.kind == MethodKind::StaticInit {
        return Err("static initialiser");
    }
    let mname = method_name(program.symbols(), m.id).unwrap_or("");
    if mname.ends_with("-impl") {
        return Err("value-class -impl method");
    }
    let is_operator = m
        .kotlin
        .as_ref()
        .is_some_and(|kf| kf.modifiers.flags.contains(KFlags::OPERATOR))
        || planned
            .program
            .decl_of_method(m.id)
            .and_then(|d| planned.program.index().function(d))
            .is_some_and(|f| f.flags.is_operator());
    if m.access.is_private() && !is_operator {
        return Err("private non-operator method");
    }
    if m.access.is_static()
        && m.kind != MethodKind::Constructor
        && !planned.program.facts().objects().contains(&class_id)
        && !planned.program.facts().companions().contains_key(&class_id)
        && !(planned.program.options().stripped != StrippedKotlinMode::Off
            && (planned.program.facts().is_structural_facade(class_id)
                || planned
                    .program
                    .facts()
                    .structural_companions()
                    .contains_key(&class_id)))
        && planned.program.decl_of_method(m.id).is_none()
    {
        return Err("no metadata declaration");
    }
    let _ = is_kotlinc_checked_method;
    Ok(())
}

impl Pass for R8ParameterCheckPass {
    fn name(&self) -> &'static str {
        "R8 parameter check"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let rt = planned.program.runtime();
        // §4.8: only when the R8 build is shown by the runtime map (checkNotNullParameter absent).
        if !rt.methods(RuntimeRole::CheckNotNullParameter).is_empty()
            || !rt.methods(RuntimeRole::CheckParameterIsNotNull).is_empty()
        {
            return false;
        }
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            let class_id = class.id;
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "R8 parameter check");
                let eligible = is_kotlinc_checked_method_parts(facts.program, planned, class_id, m);
                let param_locals: Vec<LocalId> = m.params.iter().map(|p| p.local).collect();
                let param_non_null: Vec<bool> = (0..m.params.len())
                    .map(|pidx| param_is_declared_non_null(facts.program, planned, m, pidx))
                    .collect();
                let mut updated_locals: Vec<LocalId> = Vec::new();
                let mut rewrites = 0usize;
                let mut refusals: Vec<&'static str> = Vec::new();

                with_leading_check_list_mut(&mut m.body.stmts, |list, start| {
                    let mut remove_indices: Vec<usize> = Vec::new();
                    let mut prev_param: Option<usize> = None;
                    let mut idx = start;
                    while let Some(s) = list.get(idx) {
                        if matches!(s, Stmt::Comment(_) | Stmt::Declare { init: None, .. }) {
                            idx += 1;
                            continue;
                        }
                        let Stmt::Expr(Expr {
                            kind:
                                ExprKind::Call {
                                    recv: Some(recv),
                                    target: InvokeTarget::Method(callee),
                                    args,
                                    ..
                                },
                            ..
                        }) = s
                        else {
                            break;
                        };
                        if !args.is_empty() || !is_object_get_class(symbols, *callee) {
                            break;
                        }
                        let Some(lid) = walk::as_local(recv) else {
                            break;
                        };
                        let Some(pidx) = param_locals.iter().position(|&p| p == lid) else {
                            break;
                        };
                        let refusal = match eligible {
                            Err(why) => Some(why),
                            Ok(()) => {
                                if prev_param.is_some_and(|pp| pidx <= pp) {
                                    Some("out of parameter order")
                                } else if !param_non_null.get(pidx).copied().unwrap_or(false) {
                                    Some("parameter not declared non-null")
                                } else {
                                    prev_param = Some(pidx);
                                    updated_locals.push(lid);
                                    None
                                }
                            }
                        };
                        if let Some(why) = refusal {
                            refusals.push(why);
                        } else {
                            remove_indices.push(idx);
                            rewrites += 1;
                        }
                        idx += 1;
                    }
                    for &ri in remove_indices.iter().rev() {
                        list.remove(ri);
                    }
                });

                for lid in updated_locals {
                    ensure_param_non_null_local(m, lid);
                }
                for _ in 0..rewrites {
                    m.kotlin_log.push(("R8 parameter check", KLog::Rewrite));
                    changed = true;
                }
                for why in refusals {
                    m.kotlin_log
                        .push(("R8 parameter check", KLog::Refused(why.into())));
                }
            }
        }
        changed
    }
}

/// Checks whether the original IR entry block already has a parameter null check for `slot_idx`
/// (either `checkNotNullParameter`/`checkParameterIsNotNull` or `p.getClass()`).
fn ir_has_entry_param_check(
    symbols: &Symbols,
    planned: &KotlinPlanned,
    ir: &MethodIr,
    slot_idx: usize,
) -> bool {
    let Some(&param_val) = ir.params.get(slot_idx) else {
        return false;
    };
    let Some(entry) = ir.blocks.first() else {
        return false;
    };
    for &iid in &entry.insts {
        let Some(inst) = ir.inst(iid) else { continue };
        let Op::Invoke {
            target: InvokeTarget::Method(callee),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        let ops = ir.operands_of(args);
        if is_param_check_role(planned, callee) && ops.first() == Some(&param_val) {
            return true;
        }
        if is_object_get_class(symbols, callee) && ops == [param_val] {
            return true;
        }
    }
    false
}

impl Pass for MissingCheckPass {
    fn name(&self) -> &'static str {
        "missing check"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            let class_id = class.id;
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_pass(&mut m.kotlin_log, "missing check");
                if is_kotlinc_checked_method_parts(facts.program, planned, class_id, m).is_err() {
                    continue;
                }
                let Some(ir) = facts.method(m.id).and_then(|mf| mf.ir.as_ref()) else {
                    continue;
                };
                let is_instance = !m.kind.is_static();
                let mut missing = 0usize;
                let mut non_null_locals = Vec::new();
                for (pidx, p) in m.params.iter().enumerate() {
                    let is_prim = m.body.local(p.local).is_some_and(|d| d.ty.is_primitive());
                    if is_prim {
                        continue;
                    }
                    if !param_is_declared_non_null(facts.program, planned, m, pidx) {
                        continue;
                    }
                    let ir_slot = pidx + usize::from(is_instance);
                    if !ir_has_entry_param_check(symbols, planned, ir, ir_slot) {
                        missing += 1;
                        non_null_locals.push(p.local);
                    }
                }
                for lid in non_null_locals {
                    changed |= ensure_param_non_null_local(m, lid);
                }
                for _ in 0..missing {
                    m.kotlin_log.push(("missing check", KLog::Rewrite));
                }
            }
        }
        changed
    }
}

/// `trimForRuntimeAssertion` from kotlinc (50 characters max, trimming to 47 + `"..."`).
fn trim_for_runtime_assertion(s: &str) -> String {
    if s.chars().count() <= 50 {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(47).collect();
        out.push_str("...");
        out
    }
}

/// Classification of the defining expression directly before `checkNotNullExpressionValue`.
enum ExprCheckSource {
    /// Platform-typed (Java) callee or field read, with kotlinc's expected assertion message(s).
    Platform(Vec<String>),
    /// Kotlin callee or field read whose declared Kotlin type is explicitly nullable (`T?`).
    KotlinNullable,
    /// Kotlin callee or field read whose declared Kotlin type is non-null (`T`) or unknown.
    KotlinNonNull,
}

fn classify_kotlin_nullability(
    flexible: bool,
    nullability: Nullability,
) -> Option<ExprCheckSource> {
    if flexible || nullability == Nullability::Unknown {
        None
    } else if nullability == Nullability::Nullable {
        Some(ExprCheckSource::KotlinNullable)
    } else {
        Some(ExprCheckSource::KotlinNonNull)
    }
}

/// Checks whether `def_expr` is a call or field read and classifies its nullability/platform status.
fn expr_check_source_info(
    program: &Program<'_>,
    planned: &KotlinPlanned,
    def_expr: &Expr,
) -> Option<ExprCheckSource> {
    let symbols = program.symbols();
    match &def_expr.kind {
        ExprKind::Call {
            target: InvokeTarget::Method(m),
            ..
        } => {
            if let Some(d) = planned.program.kotlin_decl(program, *m) {
                if let Some(src) = classify_kotlin_nullability(d.ret.flexible, d.ret.nullability) {
                    return Some(src);
                }
            }
            let mut names = Vec::new();
            if let Some(n) = method_name(symbols, *m) {
                names.push(trim_for_runtime_assertion(&format!("{n}(...)")));
            }
            Some(ExprCheckSource::Platform(names))
        }
        ExprKind::KCall(kc) => {
            if let Some(d) = planned.program.kotlin_decl(program, kc.target) {
                if let Some(src) = classify_kotlin_nullability(d.ret.flexible, d.ret.nullability) {
                    return Some(src);
                }
            }
            let mut names = Vec::new();
            if let Some(n) = method_name(symbols, kc.target) {
                names.push(trim_for_runtime_assertion(&format!("{n}(...)")));
            }
            Some(ExprCheckSource::Platform(names))
        }
        ExprKind::ExternCall { name, .. } => {
            let names = vec![trim_for_runtime_assertion(&format!("{name}(...)"))];
            Some(ExprCheckSource::Platform(names))
        }
        ExprKind::Field { field, .. } => {
            if let Some(s) = planned.program.kotlin_slot(program, *field) {
                if let Some(src) = classify_kotlin_nullability(s.flexible, s.nullability) {
                    return Some(src);
                }
            }
            let mut names = Vec::new();
            if let Some(f) = symbols.get_field(*field) {
                if let Some(n) = symbols.get_string(f.name) {
                    names.push(trim_for_runtime_assertion(n));
                }
            }
            Some(ExprCheckSource::Platform(names))
        }
        ExprKind::ExternField { name, .. } => {
            Some(ExprCheckSource::Platform(vec![trim_for_runtime_assertion(
                name,
            )]))
        }
        ExprKind::PropertyRead {
            prop: PropRef::JavaGetter { get, .. },
            ..
        } => {
            let mut names = Vec::new();
            if let Some(n) = method_name(symbols, *get) {
                names.push(trim_for_runtime_assertion(&format!("{n}(...)")));
            }
            Some(ExprCheckSource::Platform(names))
        }
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(_),
            ..
        } => Some(ExprCheckSource::KotlinNonNull),
        _ => None,
    }
}

/// Checks in one fuel-bounded pass whether `stmts` contains any `expression check` call.
fn has_expr_check_in_stmts(
    stmts: &[Stmt],
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    for s in stmts {
        if fuel.consume(1).is_err() {
            return false;
        }
        let mut found = false;
        walk::stmt_parts(s, &mut |part| {
            if found {
                return;
            }
            match part {
                walk::Part::Expr(e) => {
                    found = has_expr_check_in_expr(e, planned, fuel, depth + 1);
                }
                walk::Part::Stmts(list) => {
                    found = has_expr_check_in_stmts(list, planned, fuel, depth + 1);
                }
            }
        });
        if found {
            return true;
        }
    }
    false
}

fn has_expr_check_in_expr(
    e: &Expr,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    if let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    {
        if args.len() == 2 && is_expr_check_role(planned, *m) {
            return true;
        }
    }
    let mut found = false;
    walk::expr_parts(e, &mut |part| {
        if found {
            return;
        }
        match part {
            walk::Part::Expr(c) => {
                found = has_expr_check_in_expr(c, planned, fuel, depth + 1);
            }
            walk::Part::Stmts(list) => {
                found = has_expr_check_in_stmts(list, planned, fuel, depth + 1);
            }
        }
    });
    found
}

/// Counts total assignments to every local across `stmts` in a single O(|AST|) fuel-bounded pass.
/// Returns `(counts, truncated)`. If `truncated` is true (depth cap or fuel exhaustion), callers
/// must conservatively assume any local may have multiple assignments.
fn collect_local_assign_counts(
    stmts: &[Stmt],
    fuel: &mut Fuel,
) -> (std::collections::BTreeMap<LocalId, usize>, bool) {
    fn walk_stmts(
        stmts: &[Stmt],
        counts: &mut std::collections::BTreeMap<LocalId, usize>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK {
            *truncated = true;
            return;
        }
        for s in stmts {
            if fuel.consume(1).is_err() {
                *truncated = true;
                return;
            }
            if let Stmt::Declare {
                local,
                init: Some(_),
            } = s
            {
                *counts.entry(*local).or_insert(0) += 1;
            }
            walk::stmt_parts(s, &mut |part| match part {
                walk::Part::Expr(e) => walk_expr(e, counts, truncated, fuel, depth + 1),
                walk::Part::Stmts(list) => walk_stmts(list, counts, truncated, fuel, depth + 1),
            });
        }
    }
    fn walk_expr(
        e: &Expr,
        counts: &mut std::collections::BTreeMap<LocalId, usize>,
        truncated: &mut bool,
        fuel: &mut Fuel,
        depth: usize,
    ) {
        if depth >= MAX_WALK || fuel.consume(1).is_err() {
            *truncated = true;
            return;
        }
        match &e.kind {
            ExprKind::Assign { target: lhs, .. } => {
                if let Some(lid) = walk::as_local(lhs) {
                    *counts.entry(lid).or_insert(0) += 1;
                }
            }
            ExprKind::Unary { op, e: inner } if op.is_increment() => {
                if let Some(lid) = walk::as_local(inner) {
                    *counts.entry(lid).or_insert(0) += 1;
                }
            }
            _ => {}
        }
        walk::expr_parts(e, &mut |part| match part {
            walk::Part::Expr(c) => walk_expr(c, counts, truncated, fuel, depth + 1),
            walk::Part::Stmts(list) => walk_stmts(list, counts, truncated, fuel, depth + 1),
        });
    }
    let mut counts = std::collections::BTreeMap::new();
    let mut truncated = false;
    walk_stmts(stmts, &mut counts, &mut truncated, fuel, 0);
    (counts, truncated)
}

fn is_expr_check_role(planned: &KotlinPlanned, m: MethodId) -> bool {
    matches!(
        planned.program.runtime().role_of_method(m),
        Some(RuntimeRole::CheckNotNullExpressionValue | RuntimeRole::CheckExpressionValueIsNotNull)
    )
}

struct ExprCheckRewriter<'a> {
    program: &'a Program<'a>,
    planned: &'a KotlinPlanned,
    fuel: &'a mut Fuel,
    mark_non_null: Vec<LocalId>,
    rewrites: usize,
    refusals: Vec<&'static str>,
}

impl ExprCheckRewriter<'_> {
    fn rewrite_stmts(
        &mut self,
        stmts: &mut Vec<Stmt>,
        all_stmts_snapshot_ok: &dyn Fn(LocalId) -> bool,
        depth: usize,
    ) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        // First recurse into nested statement lists and expression blocks.
        for s in stmts.iter_mut() {
            if self.fuel.consume(1).is_err() {
                return;
            }
            stmt_for_each_child_list_mut(s, &mut |list| {
                self.rewrite_stmts(list, all_stmts_snapshot_ok, depth + 1);
            });
            stmt_for_each_expr_mut(s, |e| {
                self.rewrite_expr_blocks(e, all_stmts_snapshot_ok, depth + 1);
            });
        }

        let mut i = 0;
        while i < stmts.len() {
            let is_check = matches!(
                stmts.get(i),
                Some(Stmt::Expr(Expr {
                    kind: ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(callee),
                        args,
                        ..
                    },
                    ..
                })) if args.len() == 2 && is_expr_check_role(self.planned, *callee)
            );
            if !is_check {
                i += 1;
                continue;
            }
            let (checked_local, msg_str) = match stmts.get(i) {
                Some(Stmt::Expr(Expr {
                    kind: ExprKind::Call { args, .. },
                    ..
                })) => {
                    let lid = args.first().and_then(walk::as_local);
                    let msg = args.get(1).and_then(|a| match &a.kind {
                        ExprKind::Lit(Literal::Str(s)) => Some(s.to_string()),
                        _ => None,
                    });
                    (lid, msg)
                }
                _ => (None, None),
            };
            let Some(lid) = checked_local else {
                self.refusals.push("checked expression is not a local");
                i += 1;
                continue;
            };
            let Some(msg) = msg_str else {
                self.refusals.push("non-constant message");
                i += 1;
                continue;
            };
            if i == 0 {
                self.refusals.push("not directly after defining statement");
                i += 1;
                continue;
            }
            // Inspect immediately preceding statement for defining `lid`.
            let (is_declare_init, def_info) = match stmts.get(i - 1) {
                Some(Stmt::Declare {
                    local,
                    init: Some(init),
                }) if *local == lid => (
                    true,
                    expr_check_source_info(self.program, self.planned, init),
                ),
                Some(Stmt::Expr(Expr {
                    kind:
                        ExprKind::Assign {
                            target,
                            op: None,
                            value,
                        },
                    ..
                })) if walk::as_local(target) == Some(lid) => (
                    false,
                    expr_check_source_info(self.program, self.planned, value),
                ),
                _ => (false, None),
            };
            let Some(source) = def_info else {
                self.refusals.push("not directly after call or field read");
                i += 1;
                continue;
            };
            match source {
                ExprCheckSource::KotlinNullable => {
                    // §4.8: check after a nullable Kotlin callee -> print `e!!`.
                    let check_prov = match stmts.get(i) {
                        Some(Stmt::Expr(e)) => e.prov,
                        _ => None,
                    };
                    match stmts.get_mut(i - 1) {
                        Some(Stmt::Declare {
                            init: Some(init), ..
                        }) => {
                            let inner =
                                std::mem::replace(init, Expr::lit(Literal::Null, JType::Null));
                            let ty = inner.ty.clone();
                            *init = Expr::new(ExprKind::NotNull(Box::new(inner)), ty, check_prov);
                        }
                        Some(Stmt::Expr(Expr {
                            kind: ExprKind::Assign { value, .. },
                            ..
                        })) => {
                            let inner = std::mem::replace(
                                &mut **value,
                                Expr::lit(Literal::Null, JType::Null),
                            );
                            let ty = inner.ty.clone();
                            **value = Expr::new(ExprKind::NotNull(Box::new(inner)), ty, check_prov);
                        }
                        _ => {}
                    }
                    stmts.remove(i);
                    self.rewrites += 1;
                }
                ExprCheckSource::KotlinNonNull => {
                    // kotlinc optimizes away `e!!` on a statically non-null Kotlin callee,
                    // which would drop the runtime null check.
                    self.refusals.push("kotlin callee already non-null");
                    i += 1;
                }
                ExprCheckSource::Platform(expected_msgs) => {
                    let msg_ok = expected_msgs.iter().any(|e| e == &msg);
                    if !msg_ok {
                        self.refusals.push("message mismatch");
                        i += 1;
                        continue;
                    }
                    if !is_declare_init || !all_stmts_snapshot_ok(lid) {
                        self.refusals
                            .push("local reassigned or not single-assignment var");
                        i += 1;
                        continue;
                    }
                    self.mark_non_null.push(lid);
                    stmts.remove(i);
                    self.rewrites += 1;
                }
            }
        }
    }

    fn rewrite_expr_blocks(
        &mut self,
        e: &mut Expr,
        all_stmts_snapshot_ok: &dyn Fn(LocalId) -> bool,
        depth: usize,
    ) {
        if depth >= MAX_WALK || self.fuel.is_exhausted() {
            return;
        }
        e.for_each_child_mut(|c| self.rewrite_expr_blocks(c, all_stmts_snapshot_ok, depth + 1));
        e.for_each_block_mut(|b| {
            self.rewrite_stmts(&mut b.stmts, all_stmts_snapshot_ok, depth + 1);
            if let Some(v) = &mut b.value {
                self.rewrite_expr_blocks(v, all_stmts_snapshot_ok, depth + 1);
            }
        });
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &mut e.kind
        {
            self.rewrite_stmts(stmts, all_stmts_snapshot_ok, depth + 1);
        }
    }
}

impl Pass for ExpressionCheckPass {
    fn name(&self) -> &'static str {
        "expression check"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let rt = planned.program.runtime();
        if rt
            .methods(RuntimeRole::CheckNotNullExpressionValue)
            .is_empty()
            && rt
                .methods(RuntimeRole::CheckExpressionValueIsNotNull)
                .is_empty()
        {
            return false;
        }
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "expression check");
                if !has_expr_check_in_stmts(&m.body.stmts, planned, fuel, 0) {
                    continue;
                }
                // Single O(|AST|) fuel-bounded scan: a local is safe to mark explicitly non-null
                // only when it is a `LocalRole::Var` assigned exactly once (at the checked
                // `Stmt::Declare`) and the scan was not truncated.
                let (assign_counts, truncated) = collect_local_assign_counts(&m.body.stmts, fuel);
                let safe_locals: std::collections::BTreeSet<LocalId> = if truncated {
                    std::collections::BTreeSet::new()
                } else {
                    assign_counts
                        .into_iter()
                        .filter(|&(lid, count)| {
                            count == 1
                                && m.body
                                    .locals
                                    .get(lid.index())
                                    .is_some_and(|d| d.role == LocalRole::Var)
                        })
                        .map(|(lid, _)| lid)
                        .collect()
                };
                let mut rw = ExprCheckRewriter {
                    program: facts.program,
                    planned,
                    fuel,
                    mark_non_null: Vec::new(),
                    rewrites: 0,
                    refusals: Vec::new(),
                };
                rw.rewrite_stmts(&mut m.body.stmts, &|l| safe_locals.contains(&l), 0);
                for lid in rw.mark_non_null {
                    if let Some(decl) = m.body.locals.get_mut(lid.index()) {
                        if !decl.ty.is_primitive() {
                            match &mut decl.kotlin {
                                Some(kl) => {
                                    kl.ty.nullable = false;
                                    kl.ty.flexible = false;
                                    kl.null = KNull::NotNull;
                                    kl.explicit_type = true;
                                }
                                None => {
                                    decl.kotlin = Some(KLocal {
                                        ty: KType::not_null(decl.ty.clone()),
                                        null: KNull::NotNull,
                                        explicit_type: true,
                                    });
                                }
                            }
                        }
                    }
                }
                for _ in 0..rw.rewrites {
                    m.kotlin_log.push(("expression check", KLog::Rewrite));
                    changed = true;
                }
                for why in rw.refusals {
                    m.kotlin_log
                        .push(("expression check", KLog::Refused(why.into())));
                }
            }
        }
        changed
    }
}

/// Whether `s` is a call to `Intrinsics.throwUninitializedPropertyAccessException(String)`
/// (the lateinit throw helper).
fn is_lateinit_throw_stmt(planned: &KotlinPlanned, s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::Expr(Expr {
            kind: ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            },
            ..
        }) if planned.program.runtime().role_of_method(*m)
            == Some(RuntimeRole::ThrowUninitializedProperty)
    )
}

/// Cleans up dead `return null` / dead `w = null` statements placed after
/// `Intrinsics.throwUninitializedPropertyAccessException("...")` in lateinit getters and reads
/// (`decisions-K2V1.md` W2 / `docs/KOTLIN.md` §4.9).
///
/// Transforms:
/// 1. `if (v !== null) { return v }; throwUninitialized("x"); return null`
///    -> `if (v === null) { throwUninitialized("x") }; return v!!`
/// 2. `if (v === null) { throwUninitialized("x"); return null } [else { return v }]`
///    -> `if (v === null) { throwUninitialized("x") }; return v!!`
/// 3. `if (v === null) { throwUninitialized("x"); w = null } else { w = v }`
///    -> `if (v === null) { throwUninitialized("x") }; w = v!!`
fn cleanup_lateinit_dead_null(
    planned: &KotlinPlanned,
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;

    let mut i = 0;
    while i < stmts.len() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        // Pattern 1:
        //   [i]   if (v !== null) { return v }
        //   [i+1] throwUninitializedPropertyAccessException("x")
        //   [i+2] return null
        if stmts
            .get(i + 1)
            .is_some_and(|s| is_lateinit_throw_stmt(planned, s))
            && matches!(
                stmts.get(i + 2),
                Some(Stmt::Return(Some(Expr {
                    kind: ExprKind::Lit(Literal::Null),
                    ..
                })))
            )
        {
            let pattern1 = if let Some(Stmt::If { cond, then, else_ }) = stmts.get(i) {
                if else_.is_empty() {
                    null_compare_expr(cond).and_then(|(tested, is_ne)| {
                        if !is_ne {
                            return None;
                        }
                        match then.as_slice() {
                            [Stmt::Return(Some(ret_e))] if ret_e == tested => {
                                Some((tested.clone(), cond.prov))
                            }
                            _ => None,
                        }
                    })
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((tested_owned, prov)) = pattern1 {
                let throw_stmt = stmts.remove(i + 1);
                let _dead_ret = stmts.remove(i + 1);
                let ret_ty = tested_owned.ty.clone();
                let neg_cond = Expr::new(
                    ExprKind::Binary {
                        op: JBinOp::Eq,
                        l: Box::new(tested_owned.clone()),
                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                    },
                    JType::BOOLEAN,
                    prov,
                );
                if let Some(slot) = stmts.get_mut(i) {
                    *slot = Stmt::If {
                        cond: neg_cond,
                        then: vec![throw_stmt],
                        else_: Vec::new(),
                    };
                }
                stmts.insert(
                    i + 1,
                    Stmt::Return(Some(Expr::synth(
                        ExprKind::NotNull(Box::new(tested_owned)),
                        ret_ty,
                    ))),
                );
                changed = true;
                i += 2;
                continue;
            }
        }

        // Pattern 1b: `if (v === null) { throwUninit("x"); return null }; return v`
        if i + 1 < stmts.len() {
            let p1b = match (stmts.get(i), stmts.get(i + 1)) {
                (Some(Stmt::If { cond, then, else_ }), Some(Stmt::Return(Some(ret_e))))
                    if else_.is_empty() =>
                {
                    match then.as_slice() {
                        [
                            t0,
                            Stmt::Return(Some(Expr {
                                kind: ExprKind::Lit(Literal::Null),
                                ..
                            })),
                        ] if is_lateinit_throw_stmt(planned, t0) => null_compare_expr(cond)
                            .filter(|&(tested, is_ne)| !is_ne && tested == ret_e)
                            .map(|(tested, _)| tested.clone()),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(tested_owned) = p1b {
                if let Some(Stmt::If { then, .. }) = stmts.get_mut(i) {
                    then.pop();
                }
                let ty = tested_owned.ty.clone();
                if let Some(slot) = stmts.get_mut(i + 1) {
                    *slot = Stmt::Return(Some(Expr::synth(
                        ExprKind::NotNull(Box::new(tested_owned)),
                        ty,
                    )));
                }
                changed = true;
                i += 2;
                continue;
            }
        }

        // Pattern 1c: `if (v === null) { throwUninit("x"); w = null }`
        if let Some(Stmt::If { cond, then, else_ }) = stmts.get_mut(i) {
            let is_dead_null_assign = else_.is_empty()
                && match then.as_slice() {
                    [
                        t0,
                        Stmt::Expr(Expr {
                            kind:
                                ExprKind::Assign {
                                    op: None, value, ..
                                },
                            ..
                        }),
                    ] => {
                        is_lateinit_throw_stmt(planned, t0)
                            && matches!(value.kind, ExprKind::Lit(Literal::Null))
                    }
                    _ => false,
                }
                && null_compare_expr(cond).is_some_and(|(_, is_ne)| !is_ne);
            if is_dead_null_assign {
                then.pop();
                changed = true;
                i += 1;
                continue;
            }
        }

        // Pattern 2 & 3 inside a single `if/else`:
        if let Some(Stmt::If { cond, then, else_ }) = stmts.get(i) {
            if let Some((tested, is_not_null)) = null_compare_expr(cond) {
                let (val_branch, throw_branch) = if is_not_null {
                    (then.as_slice(), else_.as_slice())
                } else {
                    (else_.as_slice(), then.as_slice())
                };
                if let [tb0, tb1] = throw_branch {
                    if is_lateinit_throw_stmt(planned, tb0) {
                        // Return variant:
                        if matches!(
                            tb1,
                            Stmt::Return(Some(Expr {
                                kind: ExprKind::Lit(Literal::Null),
                                ..
                            }))
                        ) {
                            if let [Stmt::Return(Some(ret_e))] = val_branch {
                                if ret_e == tested {
                                    let throw_stmt = tb0.clone();
                                    let tested_owned = tested.clone();
                                    let ret_ty = tested_owned.ty.clone();
                                    let prov = cond.prov;
                                    let eq_null = Expr::new(
                                        ExprKind::Binary {
                                            op: JBinOp::Eq,
                                            l: Box::new(tested_owned.clone()),
                                            r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                                        },
                                        JType::BOOLEAN,
                                        prov,
                                    );
                                    if let Some(slot) = stmts.get_mut(i) {
                                        *slot = Stmt::If {
                                            cond: eq_null,
                                            then: vec![throw_stmt],
                                            else_: Vec::new(),
                                        };
                                    }
                                    stmts.insert(
                                        i + 1,
                                        Stmt::Return(Some(Expr::synth(
                                            ExprKind::NotNull(Box::new(tested_owned)),
                                            ret_ty,
                                        ))),
                                    );
                                    changed = true;
                                    i += 2;
                                    continue;
                                }
                            }
                        }
                        // Assign variant (`Late.sum()`):
                        if let (
                            Stmt::Expr(Expr {
                                kind:
                                    ExprKind::Assign {
                                        target: t_null,
                                        op: None,
                                        value: v_null,
                                    },
                                ..
                            }),
                            [
                                Stmt::Expr(Expr {
                                    kind:
                                        ExprKind::Assign {
                                            target: t_val,
                                            op: None,
                                            value: v_val,
                                        },
                                    ..
                                }),
                            ],
                        ) = (tb1, val_branch)
                        {
                            if matches!(v_null.kind, ExprKind::Lit(Literal::Null))
                                && walk::as_local(t_null).is_some()
                                && walk::as_local(t_null) == walk::as_local(t_val)
                                && &**v_val == tested
                            {
                                let throw_stmt = tb0.clone();
                                let tested_owned = tested.clone();
                                let assign_target = (**t_val).clone();
                                let assign_ty = assign_target.ty.clone();
                                let prov = cond.prov;
                                let eq_null = Expr::new(
                                    ExprKind::Binary {
                                        op: JBinOp::Eq,
                                        l: Box::new(tested_owned.clone()),
                                        r: Box::new(Expr::lit(Literal::Null, JType::Null)),
                                    },
                                    JType::BOOLEAN,
                                    prov,
                                );
                                if let Some(slot) = stmts.get_mut(i) {
                                    *slot = Stmt::If {
                                        cond: eq_null,
                                        then: vec![throw_stmt],
                                        else_: Vec::new(),
                                    };
                                }
                                stmts.insert(
                                    i + 1,
                                    Stmt::Expr(Expr::synth(
                                        ExprKind::Assign {
                                            target: Box::new(assign_target),
                                            op: None,
                                            value: Box::new(Expr::synth(
                                                ExprKind::NotNull(Box::new(tested_owned)),
                                                assign_ty.clone(),
                                            )),
                                        },
                                        assign_ty,
                                    )),
                                );
                                changed = true;
                                i += 2;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

/// If `e` is `x == null` / `null == x` (returns `Some((x, false))`) or `x != null` / `null != x`
/// (returns `Some((x, true))`), returns the tested expression and whether the condition checks
/// non-null.
fn null_compare_expr(e: &Expr) -> Option<(&Expr, bool)> {
    let ExprKind::Binary { op, l, r } = &e.kind else {
        return None;
    };
    let is_not_null = match op {
        JBinOp::Ne => true,
        JBinOp::Eq => false,
        _ => return None,
    };
    if matches!(r.kind, ExprKind::Lit(Literal::Null)) {
        Some((l, is_not_null))
    } else if matches!(l.kind, ExprKind::Lit(Literal::Null)) {
        Some((r, is_not_null))
    } else {
        None
    }
}

fn rewrite_not_null_stmts(
    planned: &KotlinPlanned,
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_not_null_stmts(planned, list, fuel, log, depth + 1);
        });
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_not_null_expr_blocks(planned, e, fuel, log, depth + 1);
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        let check_info = match stmts.get(i) {
            Some(Stmt::Expr(Expr {
                kind:
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    },
                prov,
                ..
            })) if args.len() == 1
                && planned.program.runtime().role_of_method(*m)
                    == Some(RuntimeRole::CheckNotNull) =>
            {
                Some((args.first().and_then(walk::as_local), *prov))
            }
            _ => None,
        };
        let Some((arg_local, prov)) = check_info else {
            i += 1;
            continue;
        };
        // Fold into immediately preceding `val x = e` when `arg == Local(x)` and `e` is not null.
        let can_fold_prev = i > 0
            && arg_local.is_some_and(|lid| {
                matches!(
                    stmts.get(i - 1),
                    Some(Stmt::Declare { local, init: Some(init) })
                        if *local == lid && !matches!(init.kind, ExprKind::Lit(Literal::Null))
                )
            });
        if can_fold_prev {
            stmts.remove(i);
            if let Some(Stmt::Declare {
                init: Some(init), ..
            }) = stmts.get_mut(i - 1)
            {
                let inner = std::mem::replace(init, Expr::lit(Literal::Null, JType::Null));
                let ty = inner.ty.clone();
                *init = Expr::new(ExprKind::NotNull(Box::new(inner)), ty, prov);
            }
            log.push(("!!", KLog::Rewrite));
            changed = true;
            continue;
        }
        // Fold into immediately following `return x` when `arg == Local(x)`.
        let can_fold_next = arg_local.is_some_and(|lid| {
            matches!(
                stmts.get(i + 1),
                Some(Stmt::Return(Some(ret_e))) if walk::as_local(ret_e) == Some(lid)
            )
        });
        if can_fold_next {
            stmts.remove(i);
            if let Some(Stmt::Return(Some(ret_e))) = stmts.get_mut(i) {
                let inner = std::mem::replace(ret_e, Expr::lit(Literal::Null, JType::Null));
                let ty = inner.ty.clone();
                *ret_e = Expr::new(ExprKind::NotNull(Box::new(inner)), ty, prov);
            }
            log.push(("!!", KLog::Rewrite));
            changed = true;
            continue;
        }
        // General exact rewrite: mutate `checkNotNull(e)` to `e!!` in place (no Vec shift).
        if let Some(Stmt::Expr(e)) = stmts.get_mut(i) {
            if let ExprKind::Call { args, .. } = &mut e.kind {
                if let Some(arg) = args.pop() {
                    let ty = arg.ty.clone();
                    *e = Expr::new(ExprKind::NotNull(Box::new(arg)), ty, prov);
                    log.push(("!!", KLog::Rewrite));
                    changed = true;
                }
            }
        }
        i += 1;
    }

    changed |= cleanup_lateinit_dead_null(planned, stmts, fuel);
    changed
}

fn rewrite_not_null_expr_blocks(
    planned: &KotlinPlanned,
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_not_null_expr_blocks(planned, c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_not_null_stmts(planned, &mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_not_null_expr_blocks(planned, v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_not_null_stmts(planned, stmts, fuel, log, depth + 1);
    }
    changed
}

impl Pass for NotNullPass {
    fn name(&self) -> &'static str {
        "!!"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let rt = planned.program.runtime();
        let has_check = !rt.methods(RuntimeRole::CheckNotNull).is_empty();
        let has_lateinit = !rt
            .methods(RuntimeRole::ThrowUninitializedProperty)
            .is_empty();
        let result_ty = facts.symbols().lookup_type("Lkotlin/Result;");
        if !has_check && !has_lateinit && result_ty.is_none() {
            return false;
        }
        let mut changed = false;
        for class in &mut unit.classes {
            let is_anon = class
                .hidden
                .as_ref()
                .is_some_and(|h| h.why == dexrs_ast::HideKind::Anonymous);
            if (class.hidden.is_some() && !is_anon) || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                if !is_anon && (has_check || has_lateinit) {
                    changed |= rewrite_not_null_stmts(
                        planned,
                        &mut m.body.stmts,
                        fuel,
                        &mut m.kotlin_log,
                        0,
                    );
                }
                if let Some(rty) = result_ty {
                    changed |= rewrite_result_impl_calls(facts.program, m, rty, fuel);
                }
            }
        }
        changed
    }
}

/// Rewrites `kotlin.Result` inline-class mangled JVM methods (`Result.box-impl`,
/// `Result.constructor-impl`, `Result.unbox-impl` + `ResultKt.throwOnFailure`) to valid Kotlin
/// (`result`, `Result.success(v)`, `Result.failure(e)`, `r.getOrThrow()`).
fn rewrite_result_impl_calls(
    program: &Program<'_>,
    m: &mut MethodAst,
    result_ty: dexrs_model::TypeId,
    fuel: &mut Fuel,
) -> bool {
    let symbols = program.symbols();
    let result_locals: std::collections::BTreeSet<LocalId> = m
        .kotlin
        .as_deref()
        .map(|kf| {
            kf.params
                .iter()
                .filter(|p| p.ty.ty.class_id() == Some(result_ty))
                .map(|p| p.local)
                .collect()
        })
        .unwrap_or_default();
    let mut changed = false;
    rewrite_result_stmts(
        symbols,
        result_ty,
        &result_locals,
        &mut m.body.stmts,
        fuel,
        &mut changed,
        0,
    );
    changed
}

fn is_result_method(
    symbols: &Symbols,
    m: MethodId,
    result_ty: dexrs_model::TypeId,
    name: &str,
) -> bool {
    symbols
        .get_method(m)
        .is_some_and(|sym| sym.class == result_ty && symbols.get_string(sym.name) == Some(name))
}

fn is_result_kt_method(symbols: &Symbols, m: MethodId, name: &str) -> bool {
    symbols.get_method(m).is_some_and(|sym| {
        symbols.type_desc(sym.class) == "Lkotlin/ResultKt;"
            && symbols.get_string(sym.name) == Some(name)
    })
}

fn is_result_companion_noop(symbols: &Symbols, s: &Stmt, result_ty: dexrs_model::TypeId) -> bool {
    let Stmt::Expr(e) = s else {
        return false;
    };
    match &e.kind {
        ExprKind::ObjectRef(ty) => *ty == result_ty,
        ExprKind::Field { obj: None, field } => symbols.get_field(*field).is_some_and(|f| {
            f.class == result_ty && symbols.get_string(f.name) == Some("Companion")
        }),
        _ => false,
    }
}

fn rewrite_result_stmts(
    symbols: &Symbols,
    result_ty: dexrs_model::TypeId,
    result_locals: &std::collections::BTreeSet<LocalId>,
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return;
    }
    let mut i = 0;
    while i < stmts.len() {
        if fuel.consume(1).is_err() {
            return;
        }
        // Pattern 1: `val v = r.unbox-impl(); ResultKt.throwOnFailure(v);` -> `val v = r.getOrThrow();`
        let pair_unbox_throw = i + 1 < stmts.len()
            && matches!(
                (stmts.get(i), stmts.get(i + 1)),
                (
                    Some(Stmt::Declare {
                        local,
                        init:
                            Some(Expr {
                                kind:
                                    ExprKind::Call {
                                        recv: Some(_),
                                        target: InvokeTarget::Method(um),
                                        args,
                                        ..
                                    },
                                ..
                            }),
                    }),
                    Some(Stmt::Expr(Expr {
                        kind:
                            ExprKind::Call {
                                recv: None,
                                target: InvokeTarget::Method(tm),
                                kind: InvokeKind::Static,
                                args: targs,
                                ..
                            },
                        ..
                    })),
                ) if args.is_empty()
                    && is_result_method(symbols, *um, result_ty, "unbox-impl")
                    && is_result_kt_method(symbols, *tm, "throwOnFailure")
                    && matches!(
                        targs.as_slice(),
                        [Expr { kind: ExprKind::Local(l), .. }] if l == local
                    )
            );
        if pair_unbox_throw {
            if let Some(Stmt::Declare {
                init: Some(init_e), ..
            }) = stmts.get_mut(i)
            {
                let prov = init_e.prov;
                let ty = init_e.ty.clone();
                if let ExprKind::Call {
                    recv: Some(mut r), ..
                } = std::mem::replace(&mut init_e.kind, ExprKind::This)
                {
                    rewrite_result_expr(
                        symbols,
                        result_ty,
                        result_locals,
                        &mut r,
                        fuel,
                        changed,
                        depth + 1,
                    );
                    *init_e = Expr::new(
                        ExprKind::SynthCall {
                            class: result_ty,
                            recv: Some(r),
                            name: "getOrThrow".into(),
                            type_args: Vec::new(),
                            args: Vec::new(),
                        },
                        ty,
                        prov,
                    );
                    stmts.remove(i + 1);
                    *changed = true;
                    i += 1;
                    continue;
                }
            }
        }

        // Recurse into expressions and child statement lists.
        let prev_changed = *changed;
        if let Some(s) = stmts.get_mut(i) {
            stmt_for_each_expr_mut(s, |e| {
                rewrite_result_expr(
                    symbols,
                    result_ty,
                    result_locals,
                    e,
                    fuel,
                    changed,
                    depth + 1,
                );
            });
            stmt_for_each_child_list_mut(s, &mut |list| {
                rewrite_result_stmts(
                    symbols,
                    result_ty,
                    result_locals,
                    list,
                    fuel,
                    changed,
                    depth + 1,
                );
            });
        }
        // Drop dead `Result.Companion` expression statement right before a rewritten `Result.success`/`failure`.
        if *changed
            && !prev_changed
            && i > 0
            && stmts
                .get(i - 1)
                .is_some_and(|prev| is_result_companion_noop(symbols, prev, result_ty))
        {
            stmts.remove(i - 1);
            continue;
        }
        i += 1;
    }
}

fn rewrite_result_expr(
    symbols: &Symbols,
    result_ty: dexrs_model::TypeId,
    result_locals: &std::collections::BTreeSet<LocalId>,
    e: &mut Expr,
    fuel: &mut Fuel,
    changed: &mut bool,
    depth: usize,
) {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return;
    }
    e.for_each_child_mut(|c| {
        rewrite_result_expr(
            symbols,
            result_ty,
            result_locals,
            c,
            fuel,
            changed,
            depth + 1,
        );
    });
    e.for_each_block_mut(|b| {
        rewrite_result_stmts(
            symbols,
            result_ty,
            result_locals,
            &mut b.stmts,
            fuel,
            changed,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            rewrite_result_expr(
                symbols,
                result_ty,
                result_locals,
                v,
                fuel,
                changed,
                depth + 1,
            );
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        rewrite_result_stmts(
            symbols,
            result_ty,
            result_locals,
            stmts,
            fuel,
            changed,
            depth + 1,
        );
    }

    // `Result.box-impl(x)` -> `x` when `x` is already a Kotlin `Result` value/parameter.
    let is_box = matches!(
        &e.kind,
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if is_result_method(symbols, *m, result_ty, "box-impl")
            && matches!(
                args.as_slice(),
                [arg] if arg.ty.class_id() == Some(result_ty)
                    || matches!(arg.kind, ExprKind::Local(l) if result_locals.contains(&l))
            )
    );
    if is_box {
        if let ExprKind::Call { mut args, .. } = std::mem::replace(&mut e.kind, ExprKind::This) {
            if let Some(mut arg) = args.pop() {
                arg.ty = JType::class(result_ty);
                *e = arg;
                *changed = true;
                return;
            }
        }
    }

    // `Result.constructor-impl(x)`:
    // - `Result.constructor-impl(ResultKt.createFailure(ex))` -> `Result.failure(ex)`
    // - `Result.constructor-impl(v)` where `v` cannot be `Result$Failure` -> `Result.success(v)`
    let is_ctor = matches!(
        &e.kind,
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if is_result_method(symbols, *m, result_ty, "constructor-impl") && args.len() == 1
    );
    if is_ctor {
        let arg_kind = match &e.kind {
            ExprKind::Call { args, .. } => args.first().map(|a| {
                let is_create_fail = matches!(
                    &a.kind,
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(cm),
                        kind: InvokeKind::Static,
                        args: cargs,
                        ..
                    } if is_result_kt_method(symbols, *cm, "createFailure") && cargs.len() == 1
                );
                if is_create_fail {
                    1u8
                } else {
                    let cannot_be_failure = match &a.ty {
                        JType::Prim(_) | JType::Array(_) => true,
                        JType::Class { ty, .. } => {
                            let d = symbols.type_desc(*ty);
                            d != "Ljava/lang/Object;"
                                && d != "Lkotlin/Result$Failure;"
                                && d != "Ljava/io/Serializable;"
                        }
                        _ => false,
                    };
                    if cannot_be_failure { 2u8 } else { 0u8 }
                }
            }),
            _ => None,
        };
        if let Some(kind @ (1 | 2)) = arg_kind {
            let prov = e.prov;
            if let ExprKind::Call { mut args, .. } = std::mem::replace(&mut e.kind, ExprKind::This)
            {
                if let Some(mut arg) = args.pop() {
                    let (fn_name, inner_arg) = if kind == 1 {
                        let ex = match arg.kind {
                            ExprKind::Call { ref mut args, .. } => args.pop(),
                            _ => None,
                        };
                        ("failure", ex.unwrap_or(arg))
                    } else {
                        ("success", arg)
                    };
                    *e = Expr::new(
                        ExprKind::SynthCall {
                            class: result_ty,
                            recv: Some(Box::new(Expr::new(
                                ExprKind::ObjectRef(result_ty),
                                JType::class(result_ty),
                                prov,
                            ))),
                            name: fn_name.into(),
                            type_args: Vec::new(),
                            args: vec![inner_arg],
                        },
                        JType::class(result_ty),
                        prov,
                    );
                    *changed = true;
                }
            }
        }
    }
}

/// Rewrites `areEqual` / `areEqual (IEEE)` calls in `stmts` to structural `==`
/// ([`ExprKind::StructEq`], `docs/KOTLIN.md` §4.8), logging a refusal for each call it keeps.
fn rewrite_are_equal_stmts(
    stmts: &mut [Stmt],
    planned: &KotlinPlanned,
    symbols: &Symbols,
    ieee: bool,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_are_equal_expr(e, planned, symbols, ieee, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_are_equal_stmts(list, planned, symbols, ieee, fuel, log, depth + 1);
        });
    }
    changed
}

fn rewrite_are_equal_expr(
    e: &mut Expr,
    planned: &KotlinPlanned,
    symbols: &Symbols,
    ieee: bool,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_are_equal_expr(c, planned, symbols, ieee, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |=
            rewrite_are_equal_stmts(&mut b.stmts, planned, symbols, ieee, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_are_equal_expr(v, planned, symbols, ieee, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_are_equal_stmts(stmts, planned, symbols, ieee, fuel, log, depth + 1);
    }
    if let ExprKind::TryExpr {
        finally: Some(f), ..
    } = &mut e.kind
    {
        changed |= rewrite_are_equal_stmts(f, planned, symbols, ieee, fuel, log, depth + 1);
    }
    let ExprKind::Call {
        recv: None,
        target: InvokeTarget::Method(m),
        args,
        ..
    } = &e.kind
    else {
        return changed;
    };
    let role = planned.program.runtime().role_of_method(*m);
    let verdict = if !ieee && role == Some(RuntimeRole::AreEqual) {
        are_equal_refusal(symbols, args)
    } else if ieee && role == Some(RuntimeRole::AreEqualIeee) {
        if check_ieee_operand_types(symbols, *m, args) {
            None
        } else {
            Some("operand types do not match IEEE overload")
        }
    } else {
        return changed;
    };
    let pass = if ieee { "areEqual (IEEE)" } else { "areEqual" };
    if let Some(why) = verdict {
        log.push((pass, KLog::Refused(why.into())));
        return changed;
    }
    let prov = e.prov;
    let ty = e.ty.clone();
    let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
    let ExprKind::Call { args, .. } = owned.kind else {
        return changed;
    };
    let mut it = args.into_iter();
    let (Some(l), Some(r)) = (it.next(), it.next()) else {
        return changed;
    };
    *e = Expr::new(
        ExprKind::StructEq {
            l: Box::new(l),
            r: Box::new(r),
            negated: false,
        },
        ty,
        prov,
    );
    log.push((pass, KLog::Rewrite));
    true
}

/// Why `Intrinsics.areEqual(Object, Object)` on `args` does not print as Kotlin `a == b`, or
/// `None` when it does: Kotlin compiles `==` to `areEqual` on two reference operands, but
/// uses IEEE 754 equality when both are statically `Double`/`Float` (a type that may be one
/// of those through a smart cast counts), and rejects two incompatible builtin types.
fn are_equal_refusal(symbols: &Symbols, args: &[Expr]) -> Option<&'static str> {
    let [a, b] = args else {
        return Some("unexpected arity");
    };
    if args
        .iter()
        .any(|x| matches!(x.kind, ExprKind::Lit(Literal::Null)))
    {
        return Some("null constant operand");
    }
    if may_be_floating(symbols, &a.ty) && may_be_floating(symbols, &b.ty) {
        return Some("operands may be floating point");
    }
    let (ka, kb) = (builtin_kind(symbols, &a.ty), builtin_kind(symbols, &b.ty));
    if let (Some(x), Some(y)) = (ka, kb) {
        if x != y {
            return Some("incompatible builtin operand types");
        }
    }
    None
}

/// Whether a value of static JVM type `ty` may be a `Double` or `Float` in Kotlin (its type
/// is one of them, primitive or boxed, or one of their supertypes, or unknown).
fn may_be_floating(symbols: &Symbols, ty: &JType) -> bool {
    match ty {
        JType::Prim(p) => matches!(p, Prim::Double | Prim::Float),
        JType::Class { ty: t, .. } => matches!(
            type_desc(symbols, *t),
            None | Some(
                "Ljava/lang/Object;"
                    | "Ljava/lang/Number;"
                    | "Ljava/lang/Comparable;"
                    | "Ljava/io/Serializable;"
                    | "Ljava/lang/constant/Constable;"
                    | "Ljava/lang/constant/ConstantDesc;"
                    | "Ljava/lang/Double;"
                    | "Ljava/lang/Float;"
            )
        ),
        JType::Array(_) | JType::Null => false,
        _ => true,
    }
}

/// The builtin Kotlin type of JVM type `ty` (a primitive, its box, or `String`), whose
/// equality with another builtin type kotlinc rejects.
fn builtin_kind(symbols: &Symbols, ty: &JType) -> Option<&'static str> {
    Some(match ty {
        JType::Prim(p) => match p {
            Prim::Boolean => "Z",
            Prim::Byte => "B",
            Prim::Char => "C",
            Prim::Short => "S",
            Prim::Int => "I",
            Prim::Long => "J",
            Prim::Float => "F",
            Prim::Double => "D",
            Prim::Void => return None,
        },
        JType::Class { ty: t, .. } => match type_desc(symbols, *t)? {
            "Ljava/lang/Boolean;" => "Z",
            "Ljava/lang/Byte;" => "B",
            "Ljava/lang/Character;" => "C",
            "Ljava/lang/Short;" => "S",
            "Ljava/lang/Integer;" => "I",
            "Ljava/lang/Long;" => "J",
            "Ljava/lang/Float;" => "F",
            "Ljava/lang/Double;" => "D",
            "Ljava/lang/String;" => "T",
            _ => return None,
        },
        _ => return None,
    })
}

fn is_double_jtype(symbols: &Symbols, ty: &JType) -> bool {
    matches!(ty, JType::Prim(Prim::Double))
        || matches!(ty, JType::Class { ty: t, .. } if type_desc(symbols, *t) == Some("Ljava/lang/Double;"))
}

fn is_float_jtype(symbols: &Symbols, ty: &JType) -> bool {
    matches!(ty, JType::Prim(Prim::Float))
        || matches!(ty, JType::Class { ty: t, .. } if type_desc(symbols, *t) == Some("Ljava/lang/Float;"))
}

fn check_ieee_operand_types(symbols: &Symbols, m: MethodId, args: &[Expr]) -> bool {
    let [a, b] = args else {
        return false;
    };
    let Some(proto) = symbols
        .get_method(m)
        .and_then(|s| symbols.get_proto(s.proto))
    else {
        return false;
    };
    let Some(&p0) = proto.params.first() else {
        return false;
    };
    let is_double = matches!(type_desc(symbols, p0), Some("D" | "Ljava/lang/Double;"));
    if is_double {
        is_double_jtype(symbols, &a.ty) && is_double_jtype(symbols, &b.ty)
    } else {
        is_float_jtype(symbols, &a.ty) && is_float_jtype(symbols, &b.ty)
    }
}

fn run_are_equal_audit(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    ieee: bool,
) -> bool {
    let Some(planned) = kotlin_planned(facts) else {
        return false;
    };
    let role = if ieee {
        RuntimeRole::AreEqualIeee
    } else {
        RuntimeRole::AreEqual
    };
    if planned.program.runtime().methods(role).is_empty() {
        return false;
    }
    let pass_name = if ieee { "areEqual (IEEE)" } else { "areEqual" };
    let symbols = facts.symbols();
    let mut changed = false;
    for class in &mut unit.classes {
        if class.hidden.is_some() || fuel.is_exhausted() {
            continue;
        }
        clear_refusals(&mut class.kotlin_log, pass_name);
        for member in &mut class.members {
            match member {
                MemberAst::Method(m) if m.hidden.is_none() => {
                    clear_refusals(&mut m.kotlin_log, pass_name);
                    changed |= rewrite_are_equal_stmts(
                        &mut m.body.stmts,
                        planned,
                        symbols,
                        ieee,
                        fuel,
                        &mut m.kotlin_log,
                        0,
                    );
                    if let Some(k) = &mut m.kotlin {
                        for p in &mut k.params {
                            if let Some(d) = &mut p.default {
                                changed |= rewrite_are_equal_expr(
                                    d,
                                    planned,
                                    symbols,
                                    ieee,
                                    fuel,
                                    &mut m.kotlin_log,
                                    0,
                                );
                            }
                        }
                    }
                }
                MemberAst::Field(f) if f.hidden.is_none() => {
                    if let Some(init) = &mut f.init {
                        changed |= rewrite_are_equal_expr(
                            init,
                            planned,
                            symbols,
                            ieee,
                            fuel,
                            &mut class.kotlin_log,
                            0,
                        );
                    }
                }
                _ => {}
            }
        }
        if let Some(kd) = &mut class.kotlin {
            let log = &mut class.kotlin_log;
            for prop in &mut kd.properties {
                for e in prop.init.iter_mut().chain(prop.delegate.iter_mut()) {
                    changed |= rewrite_are_equal_expr(e, planned, symbols, ieee, fuel, log, 0);
                }
                for b in prop.get_body.iter_mut().chain(prop.set_body.iter_mut()) {
                    changed |=
                        rewrite_are_equal_stmts(&mut b.stmts, planned, symbols, ieee, fuel, log, 0);
                }
            }
            for init in &mut kd.init_order {
                if let KInit::Block(stmts) = init {
                    changed |= rewrite_are_equal_stmts(stmts, planned, symbols, ieee, fuel, log, 0);
                }
            }
            if let Some(p) = &mut kd.primary {
                for e in p
                    .params
                    .iter_mut()
                    .filter_map(|x| x.default.as_mut())
                    .chain(p.delegation.iter_mut().flatten())
                {
                    changed |= rewrite_are_equal_expr(e, planned, symbols, ieee, fuel, log, 0);
                }
            }
        }
    }
    changed
}

impl Pass for AreEqualPass {
    fn name(&self) -> &'static str {
        "areEqual"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_are_equal_audit(unit, facts, fuel, false)
    }
}

impl Pass for AreEqualIeeePass {
    fn name(&self) -> &'static str {
        "areEqual (IEEE)"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        run_are_equal_audit(unit, facts, fuel, true)
    }
}

/// Checks whether kotlinc's `"null cannot be cast to non-null type <t>"` type string `rendered`
/// matches the erased `JType` `cast_ty`.
fn rendered_type_matches(symbols: &Symbols, rendered: &str, cast_ty: &JType) -> bool {
    let base = rendered
        .split('<')
        .next()
        .unwrap_or(rendered)
        .trim_end_matches('?')
        .trim();
    match cast_ty {
        JType::Array(elem) => match &**elem {
            JType::Prim(Prim::Boolean) => base == "kotlin.BooleanArray",
            JType::Prim(Prim::Byte) => base == "kotlin.ByteArray",
            JType::Prim(Prim::Short) => base == "kotlin.ShortArray",
            JType::Prim(Prim::Char) => base == "kotlin.CharArray",
            JType::Prim(Prim::Int) => base == "kotlin.IntArray",
            JType::Prim(Prim::Long) => base == "kotlin.LongArray",
            JType::Prim(Prim::Float) => base == "kotlin.FloatArray",
            JType::Prim(Prim::Double) => base == "kotlin.DoubleArray",
            _ => base == "kotlin.Array",
        },
        JType::Class { ty, .. } => {
            let Some(desc) = type_desc(symbols, *ty) else {
                return false;
            };
            if let Some(mapped) = kotlin_fq_for_desc(desc) {
                return mapped.contains(&base);
            }
            let inner = desc
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .unwrap_or(desc);
            let dotted = inner.replace(['/', '$'], ".");
            let dollar_dotted = inner.replace('/', ".");
            base == dotted || base == dollar_dotted
        }
        _ => false,
    }
}

fn kotlin_fq_for_desc(desc: &str) -> Option<&'static [&'static str]> {
    Some(match desc {
        "Ljava/lang/Object;" => &["kotlin.Any", "java.lang.Object"],
        "Ljava/lang/String;" => &["kotlin.String", "java.lang.String"],
        "Ljava/lang/CharSequence;" => &["kotlin.CharSequence", "java.lang.CharSequence"],
        "Ljava/lang/Comparable;" => &["kotlin.Comparable", "java.lang.Comparable"],
        "Ljava/lang/Throwable;" => &["kotlin.Throwable", "java.lang.Throwable"],
        "Ljava/lang/Number;" => &["kotlin.Number", "java.lang.Number"],
        "Ljava/lang/Boolean;" => &["kotlin.Boolean", "java.lang.Boolean"],
        "Ljava/lang/Byte;" => &["kotlin.Byte", "java.lang.Byte"],
        "Ljava/lang/Short;" => &["kotlin.Short", "java.lang.Short"],
        "Ljava/lang/Character;" => &["kotlin.Char", "java.lang.Character"],
        "Ljava/lang/Integer;" => &["kotlin.Int", "java.lang.Integer"],
        "Ljava/lang/Long;" => &["kotlin.Long", "java.lang.Long"],
        "Ljava/lang/Float;" => &["kotlin.Float", "java.lang.Float"],
        "Ljava/lang/Double;" => &["kotlin.Double", "java.lang.Double"],
        "Ljava/lang/Iterable;" => &[
            "kotlin.collections.Iterable",
            "kotlin.collections.MutableIterable",
        ],
        "Ljava/util/Iterator;" => &[
            "kotlin.collections.Iterator",
            "kotlin.collections.MutableIterator",
        ],
        "Ljava/util/Collection;" => &[
            "kotlin.collections.Collection",
            "kotlin.collections.MutableCollection",
        ],
        "Ljava/util/List;" => &["kotlin.collections.List", "kotlin.collections.MutableList"],
        "Ljava/util/Set;" => &["kotlin.collections.Set", "kotlin.collections.MutableSet"],
        "Ljava/util/Map;" => &["kotlin.collections.Map", "kotlin.collections.MutableMap"],
        "Ljava/util/Map$Entry;" => &[
            "kotlin.collections.Map.Entry",
            "kotlin.collections.MutableMap.MutableEntry",
        ],
        "Ljava/lang/Enum;" => &["kotlin.Enum", "java.lang.Enum"],
        "Ljava/lang/Annotation;" => &["kotlin.Annotation", "java.lang.annotation.Annotation"],
        _ => return None,
    })
}

/// Attempts to find and upgrade the FIRST evaluated `Cast { ty, e: Local(target) }` in `stmt`
/// (with no prior side-effectful expression evaluated before it).
/// Returns `Ok(true)` if upgraded, `Ok(false)` if not found before an effect, `Err(reason)` if
/// a cast of `target` was found whose type didn't match `rendered`.
fn upgrade_first_cast_in_stmt(
    stmt: &mut Stmt,
    symbols: &Symbols,
    target: LocalId,
    rendered: Option<&str>,
    check_prov: Option<dexrs_ast::Provenance>,
) -> Result<bool, &'static str> {
    match stmt {
        Stmt::Return(Some(e))
        | Stmt::Throw(e)
        | Stmt::Declare { init: Some(e), .. }
        | Stmt::Expr(e) => upgrade_first_cast_in_expr(e, symbols, target, rendered, check_prov, 0),
        Stmt::If { cond, .. } => {
            upgrade_first_cast_in_expr(cond, symbols, target, rendered, check_prov, 0)
        }
        _ => Ok(false),
    }
}

fn upgrade_first_cast_in_expr(
    e: &mut Expr,
    symbols: &Symbols,
    target: LocalId,
    rendered: Option<&str>,
    check_prov: Option<dexrs_ast::Provenance>,
    depth: usize,
) -> Result<bool, &'static str> {
    if depth >= MAX_WALK {
        return Ok(false);
    }
    match &mut e.kind {
        ExprKind::Cast { ty, e: inner } if !ty.is_primitive() => {
            if walk::as_local(inner) == Some(target) {
                if let Some(r) = rendered {
                    if !rendered_type_matches(symbols, r, ty) {
                        return Err("cast type mismatch");
                    }
                    // `checkNotNull(x, "null cannot be cast to non-null type T")` + `(T) x`
                    // is what kotlinc compiles `x as T` to.
                    let ty = ty.clone();
                    let inner_owned =
                        std::mem::replace(&mut **inner, Expr::lit(Literal::Null, JType::Null));
                    e.kind = ExprKind::NotNullCast {
                        ty,
                        e: Box::new(inner_owned),
                    };
                    return Ok(true);
                }
                let inner_owned =
                    std::mem::replace(&mut **inner, Expr::lit(Literal::Null, JType::Null));
                let inner_ty = inner_owned.ty.clone();
                **inner = Expr::new(
                    ExprKind::NotNull(Box::new(inner_owned)),
                    inner_ty,
                    check_prov,
                );
                return Ok(true);
            }
            upgrade_first_cast_in_expr(inner, symbols, target, rendered, check_prov, depth + 1)
        }
        ExprKind::Assign {
            target: lhs, value, ..
        } => {
            // Simple local assignment evaluates `value` first; field/array assignment evaluates
            // receiver/index first.
            if matches!(lhs.kind, ExprKind::Local(_)) {
                upgrade_first_cast_in_expr(value, symbols, target, rendered, check_prov, depth + 1)
            } else {
                upgrade_first_cast_in_expr(lhs, symbols, target, rendered, check_prov, depth + 1)
            }
        }
        ExprKind::Call { recv, args, .. } => {
            if let Some(r) = recv {
                if upgrade_first_cast_in_expr(r, symbols, target, rendered, check_prov, depth + 1)?
                {
                    return Ok(true);
                }
                if !is_pure_simple(r) {
                    return Ok(false);
                }
            }
            for a in args {
                if upgrade_first_cast_in_expr(a, symbols, target, rendered, check_prov, depth + 1)?
                {
                    return Ok(true);
                }
                if !is_pure_simple(a) {
                    return Ok(false);
                }
            }
            Ok(false)
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &mut kc.recv {
                if upgrade_first_cast_in_expr(r, symbols, target, rendered, check_prov, depth + 1)?
                {
                    return Ok(true);
                }
                if !is_pure_simple(r) {
                    return Ok(false);
                }
            }
            for a in &mut kc.args {
                if upgrade_first_cast_in_expr(
                    &mut a.value,
                    symbols,
                    target,
                    rendered,
                    check_prov,
                    depth + 1,
                )? {
                    return Ok(true);
                }
                if !is_pure_simple(&a.value) {
                    return Ok(false);
                }
            }
            Ok(false)
        }
        ExprKind::Field { obj: Some(o), .. }
        | ExprKind::PropertyRead { recv: Some(o), .. }
        | ExprKind::ArrayLength(o)
        | ExprKind::Unary { e: o, .. }
        | ExprKind::NotNull(o)
        | ExprKind::InstanceOf { e: o, .. } => {
            upgrade_first_cast_in_expr(o, symbols, target, rendered, check_prov, depth + 1)
        }
        ExprKind::ArrayIndex { arr, idx } => {
            if upgrade_first_cast_in_expr(arr, symbols, target, rendered, check_prov, depth + 1)? {
                return Ok(true);
            }
            if is_pure_simple(arr) {
                upgrade_first_cast_in_expr(idx, symbols, target, rendered, check_prov, depth + 1)
            } else {
                Ok(false)
            }
        }
        ExprKind::Binary { op, l, r } => {
            if upgrade_first_cast_in_expr(l, symbols, target, rendered, check_prov, depth + 1)? {
                return Ok(true);
            }
            if !matches!(op, JBinOp::CondAnd | JBinOp::CondOr) && is_pure_simple(l) {
                upgrade_first_cast_in_expr(r, symbols, target, rendered, check_prov, depth + 1)
            } else {
                Ok(false)
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                if upgrade_first_cast_in_expr(o, symbols, target, rendered, check_prov, depth + 1)?
                {
                    return Ok(true);
                }
                if !is_pure_simple(o) {
                    return Ok(false);
                }
            }
            for a in args {
                if upgrade_first_cast_in_expr(a, symbols, target, rendered, check_prov, depth + 1)?
                {
                    return Ok(true);
                }
                if !is_pure_simple(a) {
                    return Ok(false);
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

fn is_pure_simple(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::This | ExprKind::OuterThis(_)
    )
}

fn rewrite_non_null_cast_stmts(
    planned: &KotlinPlanned,
    symbols: &Symbols,
    r8_mode: bool,
    stmts: &mut Vec<Stmt>,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts.iter_mut() {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |=
                rewrite_non_null_cast_stmts(planned, symbols, r8_mode, list, fuel, log, depth + 1);
        });
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_non_null_cast_expr_blocks(
                planned,
                symbols,
                r8_mode,
                e,
                fuel,
                log,
                depth + 1,
            );
        });
    }

    let mut i = 0;
    while i < stmts.len() {
        enum Candidate {
            Msg {
                local: Option<LocalId>,
                msg: Option<String>,
                prov: Option<dexrs_ast::Provenance>,
            },
            R8GetClass {
                local: LocalId,
                prov: Option<dexrs_ast::Provenance>,
            },
        }
        let cand = match stmts.get(i) {
            Some(Stmt::Expr(Expr {
                kind:
                    ExprKind::Call {
                        recv: None,
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    },
                prov,
                ..
            })) if args.len() == 2
                && planned.program.runtime().role_of_method(*m)
                    == Some(RuntimeRole::CheckNotNullMessage) =>
            {
                let reversed = symbols.get_method(*m).is_some_and(|ms| {
                    symbols.proto_descriptor(ms.proto) == "(Ljava/lang/String;Ljava/lang/Object;)V"
                });
                let (val_arg, msg_arg) = if reversed {
                    (args.get(1), args.first())
                } else {
                    (args.first(), args.get(1))
                };
                let local = val_arg.and_then(walk::as_local);
                let msg = msg_arg.and_then(|a| match &a.kind {
                    ExprKind::Lit(Literal::Str(s)) => Some(s.to_string()),
                    _ => None,
                });
                Some(Candidate::Msg {
                    local,
                    msg,
                    prov: *prov,
                })
            }
            Some(Stmt::Expr(Expr {
                kind:
                    ExprKind::Call {
                        recv: Some(r),
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    },
                prov,
                ..
            })) if r8_mode && args.is_empty() && is_object_get_class(symbols, *m) => {
                walk::as_local(r).map(|local| Candidate::R8GetClass { local, prov: *prov })
            }
            _ => None,
        };
        let Some(cand) = cand else {
            i += 1;
            continue;
        };
        match cand {
            Candidate::Msg { local, msg, prov } => {
                let Some(lid) = local else {
                    log.push((
                        "non-null cast",
                        KLog::Refused("checked expression is not a local".into()),
                    ));
                    i += 1;
                    continue;
                };
                let Some(msg) = msg else {
                    log.push((
                        "non-null cast",
                        KLog::Refused("non-constant message".into()),
                    ));
                    i += 1;
                    continue;
                };
                let Some(rendered) = msg.strip_prefix(NON_NULL_CAST_PREFIX) else {
                    log.push((
                        "non-null cast",
                        KLog::Refused("message not a non-null cast".into()),
                    ));
                    i += 1;
                    continue;
                };
                let Some(next) = stmts.get_mut(i + 1) else {
                    log.push((
                        "non-null cast",
                        KLog::Refused("no following cast statement".into()),
                    ));
                    i += 1;
                    continue;
                };
                match upgrade_first_cast_in_stmt(next, symbols, lid, Some(rendered), prov) {
                    Ok(true) => {
                        stmts.remove(i);
                        log.push(("non-null cast", KLog::Rewrite));
                        changed = true;
                    }
                    Ok(false) => {
                        log.push((
                            "non-null cast",
                            KLog::Refused("no following cast of checked local".into()),
                        ));
                        i += 1;
                    }
                    Err(why) => {
                        log.push(("non-null cast", KLog::Refused(why.into())));
                        i += 1;
                    }
                }
            }
            Candidate::R8GetClass { local, prov } => {
                if let Some(next) = stmts.get_mut(i + 1) {
                    if matches!(
                        upgrade_first_cast_in_stmt(next, symbols, local, None, prov),
                        Ok(true)
                    ) {
                        stmts.remove(i);
                        log.push(("non-null cast", KLog::Rewrite));
                        changed = true;
                        continue;
                    }
                }
                i += 1;
            }
        }
    }
    changed
}

fn rewrite_non_null_cast_expr_blocks(
    planned: &KotlinPlanned,
    symbols: &Symbols,
    r8_mode: bool,
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |=
            rewrite_non_null_cast_expr_blocks(planned, symbols, r8_mode, c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_non_null_cast_stmts(
            planned,
            symbols,
            r8_mode,
            &mut b.stmts,
            fuel,
            log,
            depth + 1,
        );
        if let Some(v) = &mut b.value {
            changed |= rewrite_non_null_cast_expr_blocks(
                planned,
                symbols,
                r8_mode,
                v,
                fuel,
                log,
                depth + 1,
            );
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |=
            rewrite_non_null_cast_stmts(planned, symbols, r8_mode, stmts, fuel, log, depth + 1);
    }
    changed
}

impl Pass for NonNullCastPass {
    fn name(&self) -> &'static str {
        "non-null cast"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        let rt = planned.program.runtime();
        let r8_mode = rt.methods(RuntimeRole::CheckNotNullMessage).is_empty()
            && rt.methods(RuntimeRole::CheckNotNullParameter).is_empty();
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                clear_refusals(&mut m.kotlin_log, "non-null cast");
                changed |= rewrite_non_null_cast_stmts(
                    planned,
                    symbols,
                    r8_mode,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

fn rewrite_compare_stmts(
    planned: &KotlinPlanned,
    symbols: &Symbols,
    stmts: &mut [Stmt],
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for s in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        stmt_for_each_expr_mut(s, |e| {
            changed |= rewrite_compare_expr(planned, symbols, e, fuel, log, depth + 1);
        });
        stmt_for_each_child_list_mut(s, &mut |list| {
            changed |= rewrite_compare_stmts(planned, symbols, list, fuel, log, depth + 1);
        });
    }
    changed
}

fn rewrite_compare_expr(
    planned: &KotlinPlanned,
    symbols: &Symbols,
    e: &mut Expr,
    fuel: &mut Fuel,
    log: &mut Vec<(&'static str, KLog)>,
    depth: usize,
) -> bool {
    if depth >= MAX_WALK || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;
    e.for_each_child_mut(|c| {
        changed |= rewrite_compare_expr(planned, symbols, c, fuel, log, depth + 1);
    });
    e.for_each_block_mut(|b| {
        changed |= rewrite_compare_stmts(planned, symbols, &mut b.stmts, fuel, log, depth + 1);
        if let Some(v) = &mut b.value {
            changed |= rewrite_compare_expr(planned, symbols, v, fuel, log, depth + 1);
        }
    });
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &mut e.kind
    {
        changed |= rewrite_compare_stmts(planned, symbols, stmts, fuel, log, depth + 1);
    }

    let callee_m = match &e.kind {
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            args,
            ..
        } if args.len() == 2
            && planned.program.runtime().role_of_method(*m) == Some(RuntimeRole::Compare) =>
        {
            Some(*m)
        }
        _ => None,
    };
    let Some(m) = callee_m else {
        return changed;
    };
    let is_long = symbols
        .get_method(m)
        .and_then(|s| symbols.get_proto(s.proto))
        .and_then(|p| p.params.first().copied())
        .and_then(|t| type_desc(symbols, t))
        == Some("J");
    let prim = if is_long { Prim::Long } else { Prim::Int };
    let target_ty = JType::Prim(prim);
    let box_desc = if is_long {
        "Ljava/lang/Long;"
    } else {
        "Ljava/lang/Integer;"
    };
    let box_class = symbols
        .lookup_type(box_desc)
        .or_else(|| symbols.get_method(m).map(|s| s.class));
    let Some(box_class) = box_class else {
        return changed;
    };
    let prov = e.prov;
    let owned = std::mem::replace(e, Expr::lit(Literal::Null, JType::Null));
    let ExprKind::Call { mut args, .. } = owned.kind else {
        return changed;
    };
    let mut it = args.drain(..);
    let (Some(mut lhs), Some(mut rhs)) = (it.next(), it.next()) else {
        return changed;
    };
    if lhs.ty != target_ty {
        lhs = Expr::synth(
            ExprKind::Cast {
                ty: target_ty.clone(),
                e: Box::new(lhs),
            },
            target_ty.clone(),
        );
    }
    if rhs.ty != target_ty {
        rhs = Expr::synth(
            ExprKind::Cast {
                ty: target_ty.clone(),
                e: Box::new(rhs),
            },
            target_ty,
        );
    }
    let descriptor: Box<str> = if is_long {
        "(J)I".into()
    } else {
        "(I)I".into()
    };
    *e = Expr::new(
        ExprKind::ExternCall {
            class: box_class,
            recv: Some(Box::new(lhs)),
            kind: InvokeKind::Virtual,
            name: "compareTo".into(),
            descriptor,
            type_args: Vec::new(),
            args: vec![rhs],
        },
        JType::INT,
        prov,
    );
    log.push(("compare", KLog::Rewrite));
    true
}

impl Pass for ComparePass {
    fn name(&self) -> &'static str {
        "compare"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = kotlin_planned(facts) else {
            return false;
        };
        if planned
            .program
            .runtime()
            .methods(RuntimeRole::Compare)
            .is_empty()
        {
            return false;
        }
        let symbols = facts.symbols();
        let mut changed = false;
        for class in &mut unit.classes {
            if class.hidden.is_some() || fuel.is_exhausted() {
                continue;
            }
            for member in &mut class.members {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() || m.has_no_body() || fuel.consume(1).is_err() {
                    continue;
                }
                changed |= rewrite_compare_stmts(
                    planned,
                    symbols,
                    &mut m.body.stmts,
                    fuel,
                    &mut m.kotlin_log,
                    0,
                );
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_for_runtime_assertion_truncates_over_50_chars() {
        assert_eq!(trim_for_runtime_assertion("toString(...)"), "toString(...)");
        let long = "a".repeat(60);
        let trimmed = trim_for_runtime_assertion(&long);
        assert_eq!(trimmed.len(), 50);
        assert!(trimmed.ends_with("..."));
    }

    #[test]
    fn kotlin_fq_for_desc_maps_stdlib_types() {
        assert!(
            kotlin_fq_for_desc("Ljava/lang/String;")
                .unwrap()
                .contains(&"kotlin.String")
        );
        assert!(
            kotlin_fq_for_desc("Ljava/util/List;")
                .unwrap()
                .contains(&"kotlin.collections.List")
        );
        assert!(kotlin_fq_for_desc("Lcom/example/Foo;").is_none());
    }
}
