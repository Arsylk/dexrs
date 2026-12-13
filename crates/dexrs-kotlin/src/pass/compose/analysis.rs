//! IR-level Compose elision analysis (`docs/KOTLIN.md` §4.4, §6.2; `docs/VERIFY.md` §6.3).
//!
//! [`analyze_method`] is a pure function of `ir_of(m)`, the runtime map, the plan facts, and
//! the (provisional or final) unit languages provided by [`PlanCx`]. It computes both the
//! [`ComposeElision`] record stored in `MethodAst::compose` and the structured rewrite facts
//! that §4.4's AST passes apply, guaranteeing that `plan_check` and the AST passes agree.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use dexrs_ast::{ComposeElision, ComposeRole, RestartTail};
use dexrs_ir::{
    BinOp, BlockId, Cond, ConstValue, EdgeKind, FieldTarget, InstId, InvokeKind, InvokeTarget,
    MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{ClassId, CodeUnit, MethodId, Program, TypeId};

use super::roles::ComposeRoles;
use crate::cx::{KotlinRefusal, PlanCx};
use crate::plan::RuntimeRole;

/// Which Kotlin parameter or receiver occupies one `$changed` slot (3 bits per slot, 10 slots
/// per `$changed` word).
///
/// Settled §9 slot order (kotlinc 2.4.21 Compose plugin):
/// `context parameters -> extension receiver -> value parameters -> dispatch receiver (this)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParamSlotKind {
    /// A context parameter (JVM param index, excluding `this`).
    Context(usize),
    /// The extension receiver (`this` inside an extension composable).
    ExtensionReceiver,
    /// A Kotlin value parameter (0-based index in `KmFunction::value_parameters`).
    ValueParam(usize),
    /// The dispatch receiver (`this` of a member composable; `this@C` in a member extension).
    DispatchReceiver,
    /// A synthetic lambda block parameter (0-based JVM param index).
    LambdaParam(usize),
}

/// One parameter slot in `$changed` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ParamSlot {
    /// Its 0-based slot index across `$changed` words (`w = slot / 10, j = slot % 10`).
    pub slot: u32,
    /// The `ValueId` in `ir.params`.
    pub value: ValueId,
    /// Its 0-based index in `MethodAst::params` (`None` for dispatch receiver `this`).
    pub ast_param_index: Option<usize>,
    /// What kind of parameter/receiver it is.
    pub kind: ParamSlotKind,
    /// Whether metadata declares a default value for this parameter (refused for intrinsic
    /// `remember`, `docs/KOTLIN.md` §4.4).
    pub has_default: bool,
    /// Whether metadata (or receiver semantics) guarantees this parameter is non-null.
    pub non_null: bool,
}

/// One key of a `remember(...) { calc }` expression recovered from `ir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RememberKeySpec {
    /// Explicit keyed test `c.changed(k)` / `c.changedInstance(k)` at code unit `at`.
    Keyed {
        /// Code unit of the `changed` / `changedInstance` invoke.
        at: CodeUnit,
    },
    /// Intrinsic test `($dirty_w & (7 << s)) == (2 << s)` mapped back to parameter `slot`.
    Intrinsic {
        /// Parameter slot (`10*w + j`).
        slot: u32,
        /// Code unit of the `And` instruction.
        at: CodeUnit,
    },
}

/// One recognised `remember` site in `ir`.
#[derive(Clone, Debug)]
pub(crate) struct RememberSite {
    /// Code unit of `c.rememberedValue()`.
    pub remembered_at: CodeUnit,
    /// Code unit of `c.updateRememberedValue(v)`.
    pub update_at: CodeUnit,
    /// Ordered keys (empty for `remember { calc }`).
    pub keys: Vec<RememberKeySpec>,
}

/// One recognised composable call (or `@Composable` function value invocation) in `ir`.
#[derive(Clone, Debug)]
pub(crate) struct ComposableCallSite {
    /// Code unit of the invoke instruction.
    pub at: CodeUnit,
    /// Target method (or `FunctionN.invoke`).
    pub target: MethodId,
    /// Number of real arguments before `Composer` (excluding receiver).
    pub real_arg_count: usize,
    /// Number of leading arguments before the first `$default`-indexed value parameter
    /// (context parameters + extension receiver).
    pub ext_offset: usize,
    /// Constant `$default` mask values (empty when callee has no defaults).
    pub default_masks: Vec<i32>,
}

/// One recognised `key(k_1, ..) { body }` movable group in `ir`.
#[derive(Clone, Debug)]
pub(crate) struct MovableGroupSite {
    /// Code unit of `startMovableGroup`.
    pub start_at: CodeUnit,
    /// Code unit of its unique matching `endMovableGroup`.
    pub end_at: CodeUnit,
    /// Code units of all `joinKey` calls forming the key tree (empty for 1 key).
    pub join_key_ats: Vec<CodeUnit>,
}

/// One recognised `composer.consume(local)` → `local.current` site in `ir`.
#[derive(Clone, Debug)]
pub(crate) struct ConsumeSite {
    /// Code unit of the `consume` invoke instruction.
    pub at: CodeUnit,
    /// Target `Composer.consume` method.
    pub target: MethodId,
}

/// Full result of analysing one method `m` over `ir_of(m)`.
#[derive(Clone, Debug)]
pub(crate) struct AnalyzedCompose {
    /// Whether `m` is a composable lambda block method (no restart group).
    pub is_lambda_block: bool,
    /// The `ComposeElision` record stored in `MethodAst::compose`.
    pub elision: ComposeElision,
    /// Resolved Compose roles (including CFG-disambiguated obfuscated sub-roles).
    pub roles: ComposeRoles,
    /// Real parameter/receiver slots in `$changed` order.
    pub slots: Vec<ParamSlot>,
    /// Number of `$changed` trailing parameters.
    pub changed_count: usize,
    /// Number of `$default` trailing parameters.
    pub default_count: usize,
    /// Index in `MethodAst::params` of the `Composer` parameter (when `is_composable`).
    pub composer_ast_param: Option<usize>,
    /// Code units of every instruction in `elision.deleted_insts` mapped to its role.
    pub deleted_ats: BTreeMap<CodeUnit, ComposeRole>,
    /// Code units of instructions belonging to `remember` invalidation tests (`Or`, `Phi`, `Xor`,
    /// `And`, `changed*`), kept distinct from `$dirty` computation so `skip` never deletes them.
    pub remember_scaffolding_ats: BTreeSet<CodeUnit>,
    /// Recognised `remember` sites.
    pub remembers: Vec<RememberSite>,
    /// Recognised composable call sites.
    pub calls: Vec<ComposableCallSite>,
    /// Recognised `Composer.consume(CompositionLocal)` sites.
    pub consume_sites: Vec<ConsumeSite>,
    /// Recognised `key(...) { }` movable groups.
    pub movable_groups: Vec<MovableGroupSite>,
}

/// Computes `ComposeElision` for `m` over `ir` (`docs/KOTLIN.md` §4.4).
#[allow(dead_code)] // Called by `compose::elision` seam.
pub(crate) fn elision(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<ComposeElision, KotlinRefusal> {
    if cx.kotlin().options().compose_plain {
        return Err(KotlinRefusal::new("compose"));
    }
    analyze_method(cx, m, ir).map(|a| a.elision)
}

/// Plan check for a composable, composable lambda block, or composable caller `m`
/// (`docs/KOTLIN.md` §6.2).
#[must_use]
pub(crate) fn plan_check(cx: &PlanCx<'_>, m: MethodId) -> Option<KotlinRefusal> {
    if cx.kotlin().options().compose_plain {
        return Some(KotlinRefusal::new("compose"));
    }
    let Some(ir) = cx.lift(m) else {
        return if cx.exhausted() {
            Some(KotlinRefusal::new("budget"))
        } else {
            // Method has no code (e.g. abstract interface composable): no boilerplate to elide.
            None
        };
    };
    analyze_method(cx, m, &ir).err()
}

/// Analyses method `m` over `ir`, returning [`AnalyzedCompose`] or the first [`KotlinRefusal`].
pub(crate) fn analyze_method(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<AnalyzedCompose, KotlinRefusal> {
    if cx.kotlin().options().compose_plain {
        return Err(KotlinRefusal::new("compose"));
    }
    let kp = cx.kotlin();
    let program = cx.program();
    let is_comp = kp.facts().is_composable(m);

    if !is_comp {
        return analyze_non_composable_caller(cx, m, ir);
    }

    // Restart lambda implementation helpers (`F$lambda$0(args.., $changed, Composer, int)Unit`)
    // have no `KmFunction`, call `updateChangedFlags`, and call back into their composable `F`:
    // they are hidden with `KotlinHide::ComposeRestart` by `restart group` and have no Compose
    // scaffolding of their own to elide.
    if kp.decl_of_method(m).is_none() && is_restart_lambda_helper(cx, ir) {
        return Ok(AnalyzedCompose {
            is_lambda_block: true,
            elision: ComposeElision::default(),
            roles: ComposeRoles::from_runtime(program, kp.runtime()),
            slots: Vec::new(),
            changed_count: 0,
            default_count: 0,
            composer_ast_param: None,
            deleted_ats: BTreeMap::new(),
            remember_scaffolding_ats: BTreeSet::new(),
            remembers: Vec::new(),
            calls: Vec::new(),
            consume_sites: Vec::new(),
            movable_groups: Vec::new(),
        });
    }

    let (is_static, proto_params) = method_sig_info(program, m)
        .ok_or_else(|| KotlinRefusal::new("compose: missing method signature"))?;
    let int_ty = program
        .symbols()
        .lookup_type("I")
        .ok_or_else(|| KotlinRefusal::new("compose: missing int type"))?;
    let composer_types_rt: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::Composer)
        .into_iter()
        .collect();

    let trailing_ints = proto_params
        .iter()
        .rev()
        .take_while(|&&t| t == int_ty)
        .count();
    if trailing_ints == 0 || trailing_ints >= proto_params.len() {
        return Err(KotlinRefusal::new("compose: invalid composable signature"));
    }
    let composer_pos = proto_params.len() - trailing_ints - 1;
    if !proto_params
        .get(composer_pos)
        .is_some_and(|t| composer_types_rt.contains(t))
    {
        return Err(KotlinRefusal::new("compose: missing Composer parameter"));
    }

    let this_offset = usize::from(!is_static);
    let composer_ir_idx = this_offset + composer_pos;
    let composer_param = *ir
        .params
        .get(composer_ir_idx)
        .ok_or_else(|| KotlinRefusal::new("compose: Composer param out of bounds"))?;

    // Build parameter slot layout (settled §9 fact: context -> ext receiver -> value params -> dispatch receiver).
    let (slots, changed_count, default_count, is_lambda_block) =
        build_param_slots(cx, m, ir, is_static, composer_pos, trailing_ints)?;

    let mut changed_params = Vec::with_capacity(changed_count);
    for w in 0..changed_count {
        let v = *ir
            .params
            .get(composer_ir_idx + 1 + w)
            .ok_or_else(|| KotlinRefusal::new("compose: $changed param out of bounds"))?;
        changed_params.push(v);
    }
    let mut default_params = Vec::with_capacity(default_count);
    for d in 0..default_count {
        let v = *ir
            .params
            .get(composer_ir_idx + 1 + changed_count + d)
            .ok_or_else(|| KotlinRefusal::new("compose: $default param out of bounds"))?;
        default_params.push(v);
    }

    let roles = ComposeRoles::for_method(cx, ir, Some(composer_param), default_count > 0)?;

    let mut state = AnalysisState::new(AnalysisParams {
        cx,
        method: m,
        ir,
        roles,
        composer_param,
        changed_params,
        default_params,
        slots,
        is_lambda_block,
    })?;

    state.collect_composer_aliases()?;
    state.analyze_restart_group()?;
    state.analyze_dirty_and_skip()?;
    state.analyze_defaults_group()?;
    state.analyze_trace()?;
    state.analyze_remembers()?;
    state.analyze_composable_calls_and_lambdas()?;
    state.analyze_replace_groups()?;
    state.analyze_movable_groups()?;
    state.finalize_and_verify()
}

/// Analyses a non-composable method (like `Host.onCreate()`) that calls a composable-lambda
/// factory or singleton getter (`docs/KOTLIN.md` §6.2).
fn analyze_non_composable_caller(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
) -> Result<AnalyzedCompose, KotlinRefusal> {
    let kp = cx.kotlin();
    let program = cx.program();
    let roles = ComposeRoles::from_runtime(program, kp.runtime());
    let mut has_rewrites = false;

    // A d8/R8 synthetic lambda class, `Lambda` subclass, or Kotlin 2.x `FunctionN` composable
    // lambda class (`Foo$0.invoke(Object, Object)`) that invokes a composable lambda block
    // method, restart lambda helper, or calls back into a composable directly is absorbed/hidden
    // by `restart group`, `composable lambda`, or `singleton holder` — not a user non-composable
    // caller.
    let family: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::FunctionFamily)
        .into_iter()
        .collect();
    let in_lambda_class = program.method_def(m).is_some_and(|(c, _)| {
        kp.facts().is_lambda_class(c.id) || c.interfaces.iter().any(|i| family.contains(i))
    });

    for inst in &ir.insts {
        let Op::Invoke {
            target: InvokeTarget::Method(callee),
            args,
            ..
        } = inst.op
        else {
            continue;
        };
        if kp.facts().is_composable(callee) {
            if in_lambda_class {
                continue;
            }
            return Err(KotlinRefusal::new(
                "compose: composable call outside composable",
            ));
        }
        if kp.facts().holder_of_getter(callee).is_some() {
            has_rewrites = true;
            continue;
        }
        if roles.is_composable_lambda_factory(callee) {
            let ops = ir.operands_of(args);
            validate_composable_lambda_call(cx, m, ir, &roles, callee, ops, None, None)?;
            has_rewrites = true;
        }
    }

    let _ = has_rewrites;
    Ok(AnalyzedCompose {
        is_lambda_block: false,
        elision: ComposeElision::default(),
        roles,
        slots: Vec::new(),
        changed_count: 0,
        default_count: 0,
        composer_ast_param: None,
        deleted_ats: BTreeMap::new(),
        remember_scaffolding_ats: BTreeSet::new(),
        remembers: Vec::new(),
        calls: Vec::new(),
        consume_sites: Vec::new(),
        movable_groups: Vec::new(),
    })
}

/// Returns true if `ir` is a Compose restart lambda helper (`F$lambda$n`) that only calls
/// `updateChangedFlags`, calls a composable, and returns `Unit.INSTANCE` — or a 1-call static
/// synthetic `$r8$lambda$` forwarder to such a helper or composable lambda block.
fn is_restart_lambda_helper(cx: &PlanCx<'_>, ir: &MethodIr) -> bool {
    let kp = cx.kotlin();
    let program = cx.program();
    let ucf: BTreeSet<MethodId> = kp
        .runtime()
        .methods(RuntimeRole::UpdateChangedFlags)
        .into_iter()
        .collect();
    if ucf.is_empty() {
        return false;
    }
    let mut saw_ucf = false;
    let mut saw_composable = false;
    let mut callees = Vec::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(c),
            ..
        } = inst.op
        {
            callees.push(c);
            if ucf.contains(&c) {
                saw_ucf = true;
            } else if kp.facts().is_composable(c) {
                saw_composable = true;
            } else {
                return false;
            }
        }
    }
    if saw_ucf && saw_composable {
        return true;
    }
    // 1-call static synthetic `$r8$lambda$` forwarder to a restart helper (e.g. `La2/g3;->k` -> `La2/g3;->x` -> `updateChangedFlags` + `q`).
    if let [only] = callees.as_slice() {
        if kp.facts().is_composable(*only)
            && kp.decl_of_method(*only).is_none()
            && program
                .callees(*only)
                .any(|(_, inner, _)| ucf.contains(&inner))
        {
            return true;
        }
    }
    false
}

fn method_sig_info(program: &Program<'_>, m: MethodId) -> Option<(bool, Vec<TypeId>)> {
    let (cls, idx) = program.method_def(m)?;
    let def = cls.methods.get(idx)?;
    let s = program.symbols();
    let proto = s.get_proto(s.method(m).proto)?;
    Some((def.access.is_static(), proto.params.to_vec()))
}

/// Builds the `$changed` slot table in kotlinc 2.4.21 Compose plugin order:
/// `[context params..., extension receiver, value params..., dispatch receiver (this)]`.
fn build_param_slots(
    cx: &PlanCx<'_>,
    m: MethodId,
    ir: &MethodIr,
    is_static: bool,
    composer_pos: usize,
    trailing_ints: usize,
) -> Result<(Vec<ParamSlot>, usize, usize, bool), KotlinRefusal> {
    let kp = cx.kotlin();
    let this_offset = usize::from(!is_static);

    if let Some(decl) = kp.decl_of_method(m) {
        if let Some(km_fn) = kp.index().function(decl) {
            let ctx_n = km_fn.context_parameters.len();
            let has_ext = km_fn.receiver_parameter_type.is_some();
            let val_n = km_fn.value_parameters.len();
            let real_non_this = ctx_n + usize::from(has_ext) + val_n;
            if real_non_this != composer_pos {
                return Err(KotlinRefusal::new("compose: parameter count mismatch"));
            }
            let total_slots = real_non_this + this_offset;
            let changed_count = total_slots.div_ceil(10).max(1);
            let default_count = trailing_ints
                .checked_sub(changed_count)
                .ok_or_else(|| KotlinRefusal::new("compose: missing $changed parameter"))?;
            let max_defaults = if val_n == 0 { 0 } else { val_n.div_ceil(31) };
            if default_count > max_defaults {
                return Err(KotlinRefusal::new("compose: unexpected $default count"));
            }

            let mut slots = Vec::with_capacity(total_slots);
            let mut slot_idx = 0u32;
            let mut jvm_idx = 0usize;

            for (ci, cp) in km_fn.context_parameters.iter().enumerate() {
                let v = *ir
                    .params
                    .get(this_offset + jvm_idx)
                    .ok_or_else(|| KotlinRefusal::new("compose: param out of bounds"))?;
                slots.push(ParamSlot {
                    slot: slot_idx,
                    value: v,
                    ast_param_index: Some(jvm_idx),
                    kind: ParamSlotKind::Context(ci),
                    has_default: false,
                    non_null: km_type_is_guaranteed_non_null(&cp.type_),
                });
                slot_idx += 1;
                jvm_idx += 1;
            }
            if has_ext {
                let v = *ir
                    .params
                    .get(this_offset + jvm_idx)
                    .ok_or_else(|| KotlinRefusal::new("compose: ext receiver out of bounds"))?;
                slots.push(ParamSlot {
                    slot: slot_idx,
                    value: v,
                    ast_param_index: Some(jvm_idx),
                    kind: ParamSlotKind::ExtensionReceiver,
                    has_default: false,
                    non_null: km_fn
                        .receiver_parameter_type
                        .as_ref()
                        .is_some_and(km_type_is_guaranteed_non_null),
                });
                slot_idx += 1;
                jvm_idx += 1;
            }
            for (vi, vp) in km_fn.value_parameters.iter().enumerate() {
                let v = *ir
                    .params
                    .get(this_offset + jvm_idx)
                    .ok_or_else(|| KotlinRefusal::new("compose: value param out of bounds"))?;
                slots.push(ParamSlot {
                    slot: slot_idx,
                    value: v,
                    ast_param_index: Some(jvm_idx),
                    kind: ParamSlotKind::ValueParam(vi),
                    has_default: vp.flags.declares_default_value(),
                    non_null: km_type_is_guaranteed_non_null(&vp.type_),
                });
                slot_idx += 1;
                jvm_idx += 1;
            }
            if !is_static {
                let v = *ir
                    .params
                    .first()
                    .ok_or_else(|| KotlinRefusal::new("compose: missing this param"))?;
                slots.push(ParamSlot {
                    slot: slot_idx,
                    value: v,
                    ast_param_index: None,
                    kind: ParamSlotKind::DispatchReceiver,
                    has_default: false,
                    non_null: true,
                });
            }
            return Ok((slots, changed_count, default_count, false));
        }
    }

    // Metadata-less composable: distinguish named composables (contain `startRestartGroup` or
    // are non-lambda methods) from composable lambda block methods (`FunctionN.invoke`, `Lambda`
    // subclasses, or static synthetic `$lambda$` helpers without `startRestartGroup`).
    let has_start_restart = ir_has_start_restart_group(cx, ir);
    let is_lambda_method = cx.program().method_def(m).is_some_and(|(cls, midx)| {
        let family: BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::FunctionFamily)
            .into_iter()
            .collect();
        let lambda_base: BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::Lambda)
            .into_iter()
            .collect();
        let in_lambda_cls = kp.facts().is_lambda_class(cls.id)
            || cls.interfaces.iter().any(|i| family.contains(i))
            || cls.superclass.is_some_and(|sup| lambda_base.contains(&sup));
        if in_lambda_cls {
            return true;
        }
        let mdef = cls.methods.get(midx);
        let s = cx.program().symbols();
        let mname = s.get_string(s.method(m).name).unwrap_or("");
        let unit_types = kp.runtime().types(RuntimeRole::Unit);
        let ret_is_unit = s
            .get_proto(s.method(m).proto)
            .is_some_and(|p| unit_types.contains(&p.ret) || s.type_desc(p.ret) == "Lkotlin/Unit;");
        // Kotlin 2.0+ static composable lambda blocks (`F$lambda$n`) return `kotlin.Unit` (never
        // `void`) and have no `KmFunction` in their enclosing `@Metadata`-annotated class; R8 may
        // rename them and strip `ACC_SYNTHETIC`.
        is_static
            && (mname.contains("$lambda")
                || mdef.is_some_and(|d| d.access.is_synthetic())
                || (kp.metadata(cls.id).is_some() && ret_is_unit))
    });
    let is_lambda_block = !has_start_restart && is_lambda_method;

    let total_slots = composer_pos + this_offset;
    let changed_count = trailing_ints.min(total_slots.div_ceil(10).max(1));
    let default_count = trailing_ints.saturating_sub(changed_count);
    let max_defaults = if composer_pos == 0 {
        0
    } else {
        composer_pos.div_ceil(31)
    };
    if default_count > max_defaults {
        return Err(KotlinRefusal::new("compose: unexpected $default count"));
    }

    // For metadata-less named composables with `$default` parameters, detect which parameter
    // slots are tested against `$default` masks so intrinsic `remember` refuses defaulted params.
    let mut defaulted_indices: BTreeSet<usize> = BTreeSet::new();
    if !is_lambda_block && default_count > 0 {
        let default_vals: Vec<(usize, ValueId)> = (0..default_count)
            .filter_map(|d| {
                ir.params
                    .get(this_offset + composer_pos + 1 + changed_count + d)
                    .copied()
                    .map(|v| (d, v))
            })
            .collect();
        for inst in &ir.insts {
            if let Op::Binary {
                op: BinOp::And,
                lhs,
                rhs,
                ..
            } = inst.op
            {
                for &(d_idx, dv) in &default_vals {
                    let mask = if lhs == dv {
                        ir_const_i32(ir, rhs)
                    } else if rhs == dv {
                        ir_const_i32(ir, lhs)
                    } else {
                        None
                    };
                    if let Some(mval) = mask {
                        if mval > 0 && (mval & (mval - 1)) == 0 {
                            defaulted_indices.insert(d_idx * 31 + mval.trailing_zeros() as usize);
                        }
                    }
                }
            }
        }
    }

    let mut slots = Vec::with_capacity(total_slots);
    for i in 0..composer_pos {
        let v = *ir
            .params
            .get(this_offset + i)
            .ok_or_else(|| KotlinRefusal::new("compose: lambda param out of bounds"))?;
        let kind = if is_lambda_block {
            ParamSlotKind::LambdaParam(i)
        } else {
            ParamSlotKind::ValueParam(i)
        };
        slots.push(ParamSlot {
            slot: u32::try_from(i).unwrap_or(u32::MAX),
            value: v,
            ast_param_index: Some(i),
            kind,
            has_default: defaulted_indices.contains(&i),
            non_null: false,
        });
    }
    if !is_static {
        if let Some(&v) = ir.params.first() {
            slots.push(ParamSlot {
                slot: u32::try_from(composer_pos).unwrap_or(u32::MAX),
                value: v,
                ast_param_index: None,
                kind: ParamSlotKind::DispatchReceiver,
                has_default: false,
                non_null: true,
            });
        }
    }
    Ok((slots, changed_count, default_count, is_lambda_block))
}

fn km_type_is_guaranteed_non_null(ty: &crate::KmType) -> bool {
    if ty.is_nullable() || ty.flexible_type_upper_bound.is_some() {
        return false;
    }
    ty.flags.is_definitely_non_null() || matches!(ty.classifier, crate::KmClassifier::Class(_))
}

/// Checks whether `ir` calls `Composer.startRestartGroup(int)Composer` (either resolved in
/// `RuntimeMap` or matching `(I)L<composer>;` on `Composer` or a concrete implementer).
fn ir_has_start_restart_group(cx: &PlanCx<'_>, ir: &MethodIr) -> bool {
    let kp = cx.kotlin();
    let program = cx.program();
    let s = program.symbols();
    let srg: BTreeSet<MethodId> = kp
        .runtime()
        .methods(RuntimeRole::StartRestartGroup)
        .into_iter()
        .collect();
    let mut comp_tys: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::Composer)
        .into_iter()
        .collect();
    for t in kp.runtime().types(RuntimeRole::Composer) {
        for &icid in program.implementers(t) {
            if let Some(def) = program.get_class_by_id(icid) {
                comp_tys.insert(def.ty);
            }
        }
    }
    ir.insts.iter().any(|inst| {
        if let Op::Invoke {
            target: InvokeTarget::Method(cm),
            ..
        } = inst.op
        {
            if srg.contains(&cm) {
                return true;
            }
            let sym = s.method(cm);
            if comp_tys.contains(&sym.class) {
                if let Some(p) = s.get_proto(sym.proto) {
                    return p.params.len() == 1
                        && p.params.first().is_some_and(|&pt| s.type_desc(pt) == "I")
                        && comp_tys.contains(&p.ret);
                }
            }
        }
        false
    })
}

/// Validates a `rememberComposableLambda` / `composableLambda` / `composableLambdaInstance`
/// call's arguments, verifying constant `key`/`tracked`, single use of the block value, single
/// creation site of the block lambda class, and no Composer/mask leaks into non-scaffolding slots.
#[allow(clippy::too_many_arguments)] // Internal validator called from both composable and non-composable callers.
fn validate_composable_lambda_call(
    cx: &PlanCx<'_>,
    caller: MethodId,
    ir: &MethodIr,
    roles: &ComposeRoles,
    callee: MethodId,
    ops: &[ValueId],
    call_ii: Option<InstId>,
    forbidden_non_composer: Option<(&BTreeSet<ValueId>, &BTreeSet<ValueId>)>,
) -> Result<ClassId, KotlinRefusal> {
    // Signature variants:
    // - rememberComposableLambda(int key, boolean tracked, Object block, Composer c, int changed)
    // - composableLambda(Composer c, int key, boolean tracked, Object block)
    // - composableLambdaInstance(int key, boolean tracked, Object block)
    let (key_idx, tracked_idx, block_idx) = if roles.composable_lambda.contains(&callee) {
        (1, 2, 3)
    } else {
        (0, 1, 2)
    };
    let key_v = *ops
        .get(key_idx)
        .ok_or_else(|| KotlinRefusal::new("compose: malformed composable lambda call"))?;
    let tracked_v = *ops
        .get(tracked_idx)
        .ok_or_else(|| KotlinRefusal::new("compose: malformed composable lambda call"))?;
    let block_v = *ops
        .get(block_idx)
        .ok_or_else(|| KotlinRefusal::new("compose: malformed composable lambda call"))?;

    // Verify composer/mask values appear strictly in the expected Composer/changed slots.
    if let Some((composer_vals, mask_vals)) = forbidden_non_composer {
        if composer_vals.contains(&key_v)
            || mask_vals.contains(&key_v)
            || composer_vals.contains(&tracked_v)
            || mask_vals.contains(&tracked_v)
            || composer_vals.contains(&block_v)
            || mask_vals.contains(&block_v)
        {
            return Err(KotlinRefusal::new(
                "compose: composer or mask leaked into composable lambda argument",
            ));
        }
        if roles.composable_lambda.contains(&callee) {
            if !ops.first().is_some_and(|v| composer_vals.contains(v)) {
                return Err(KotlinRefusal::new(
                    "compose: composableLambda missing Composer operand",
                ));
            }
        } else if roles.remember_composable_lambda.contains(&callee) {
            if !ops.get(3).is_some_and(|v| composer_vals.contains(v)) {
                return Err(KotlinRefusal::new(
                    "compose: rememberComposableLambda missing Composer operand",
                ));
            }
        } else if roles.composable_lambda_instance.contains(&callee)
            && ops
                .iter()
                .any(|v| composer_vals.contains(v) || mask_vals.contains(v))
        {
            return Err(KotlinRefusal::new(
                "compose: composer or mask passed to composableLambdaInstance",
            ));
        }
    }

    if ir_const_i32(ir, key_v).is_none() || ir_const_i32(ir, tracked_v).is_none() {
        return Err(KotlinRefusal::new(
            "compose: non-constant composable lambda key",
        ));
    }
    let block_def_op = ir_def_op(ir, block_v).copied();
    let block_ty = match block_def_op {
        Some(Op::NewInstance { ty, .. }) => Some(ty),
        Some(Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        }) => Some(cx.program().symbols().field(f).class),
        _ => None,
    }
    .ok_or_else(|| KotlinRefusal::new("compose: non-lambda block in composable lambda"))?;

    let block_cid = cx
        .program()
        .class_id(block_ty)
        .ok_or_else(|| KotlinRefusal::new("compose: external composable lambda block"))?;
    let is_k2_func_lambda = cx.program().get_class_by_id(block_cid).is_some_and(|def| {
        let obj = cx.program().object_type();
        let super_ok = def.superclass.is_none() || def.superclass == Some(obj);
        let family: BTreeSet<TypeId> = cx
            .kotlin()
            .runtime()
            .types(RuntimeRole::FunctionFamily)
            .into_iter()
            .collect();
        super_ok
            && def.interfaces.len() == 1
            && def.interfaces.first().is_some_and(|t| family.contains(t))
    });
    if !cx.kotlin().facts().is_lambda_class(block_cid) && !is_k2_func_lambda {
        return Err(KotlinRefusal::new(
            "compose: composable lambda block is not a lambda class",
        ));
    }

    // Verify single use of `block_v` in `ir`: no terminator uses, and only this factory call
    // (plus its `<init>` if created via `NewInstance`) may use `block_v`.
    let s = cx.program().symbols();
    for b in &ir.blocks {
        if b.term.uses().into_iter().flatten().any(|u| u == block_v) {
            return Err(KotlinRefusal::new(
                "compose: composable lambda block escapes into terminator",
            ));
        }
    }
    let mut non_init_uses = 0usize;
    let mut init_uses = 0usize;
    for (raw, inst) in ir.insts.iter().enumerate() {
        let ii = InstId(u32::try_from(raw).unwrap_or(u32::MAX));
        if !ir.uses_of(inst).any(|u| u == block_v) {
            continue;
        }
        if Some(ii) == call_ii {
            non_init_uses += 1;
            continue;
        }
        if matches!(block_def_op, Some(Op::NewInstance { .. })) {
            if let Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(cm),
                args,
                ..
            } = inst.op
            {
                let c_ops = ir.operands_of(args);
                if s.get_string(s.method(cm).name) == Some("<init>")
                    && c_ops.first() == Some(&block_v)
                    && c_ops.iter().skip(1).all(|&u| u != block_v)
                {
                    init_uses += 1;
                    continue;
                }
            }
        }
        // When `call_ii` is None (from `analyze_non_composable_caller`), count this factory call.
        if call_ii.is_none()
            && matches!(
                inst.op,
                Op::Invoke { target: InvokeTarget::Method(m), .. } if m == callee
            )
        {
            non_init_uses += 1;
            continue;
        }
        return Err(KotlinRefusal::new(
            "compose: composable lambda block used outside factory call",
        ));
    }
    if non_init_uses != 1 || init_uses > 1 {
        return Err(KotlinRefusal::new(
            "compose: composable lambda block used multiple times",
        ));
    }

    // Verify single creation site of `block_cid` across the program (`xrefs`): every reference to
    // `block_ty` outside `block_cid` itself must be in `caller`, and `ir` must only create/read
    // `block_ty` once.
    if let Some(bdef) = cx.program().get_class_by_id(block_cid) {
        let block_methods: BTreeSet<MethodId> = bdef.methods.iter().map(|m| m.id).collect();
        for site in cx.program().xrefs_to_type(block_ty) {
            if site.method != caller && !block_methods.contains(&site.method) {
                return Err(KotlinRefusal::new(
                    "compose: composable lambda block created at multiple sites",
                ));
            }
        }
        // Also ensure `ir` itself creates/reads `block_ty` only once.
        let mut creations_in_ir = 0usize;
        for inst in &ir.insts {
            match inst.op {
                Op::NewInstance { ty, .. } if ty == block_ty => {
                    creations_in_ir += 1;
                }
                Op::StaticGet {
                    field: FieldTarget::Field(f),
                    ..
                } if s.field(f).class == block_ty => {
                    creations_in_ir += 1;
                }
                _ => {}
            }
        }
        if creations_in_ir > 1 {
            return Err(KotlinRefusal::new(
                "compose: composable lambda block created at multiple sites",
            ));
        }
    }

    Ok(block_cid)
}

fn edge_key(bid: BlockId, ek: EdgeKind) -> (u32, u8, i32) {
    let (tag, payload) = match ek {
        EdgeKind::Fallthrough => (0u8, 0i32),
        EdgeKind::Jump => (1, 0),
        EdgeKind::IfTrue => (2, 0),
        EdgeKind::IfFalse => (3, 0),
        EdgeKind::Switch(k) => (4, k),
        EdgeKind::SwitchDefault => (5, 0),
        EdgeKind::Catch(ty) => (6, ty.map_or(-1, |t| i32::try_from(t.0).unwrap_or(i32::MAX))),
    };
    (bid.0, tag, payload)
}

struct AnalysisParams<'a, 'p> {
    cx: &'a PlanCx<'p>,
    method: MethodId,
    ir: &'a MethodIr,
    roles: ComposeRoles,
    composer_param: ValueId,
    changed_params: Vec<ValueId>,
    default_params: Vec<ValueId>,
    slots: Vec<ParamSlot>,
    is_lambda_block: bool,
}

struct AnalysisState<'a, 'p> {
    cx: &'a PlanCx<'p>,
    method: MethodId,
    ir: &'a MethodIr,
    roles: ComposeRoles,
    composer_vals: BTreeSet<ValueId>,
    changed_params: Vec<ValueId>,
    default_params: Vec<ValueId>,
    slots: Vec<ParamSlot>,
    is_lambda_block: bool,
    restart_key: Option<i32>,
    /// Instructions marked for deletion with their `ComposeRole`.
    deleted_insts: BTreeMap<InstId, ComposeRole>,
    /// Edges marked for deletion (deduplicated in insertion order).
    deleted_edges: Vec<(BlockId, EdgeKind)>,
    /// O(log E) lookup set mirroring `deleted_edges`.
    deleted_edges_set: BTreeSet<(u32, u8, i32)>,
    /// Restart tails collected.
    restart_tails: Vec<RestartTail>,
    /// Values derived ONLY from `$changed_w` (word index `w`) through `I_d`.
    dirty_word_of: BTreeMap<ValueId, usize>,
    /// All mask values (`$changed`, `$dirty`, arithmetic over them, boxed masks).
    mask_vals: BTreeSet<ValueId>,
    /// Validated `($default & bit)` `And` instructions for parameter defaults (kept in canonical IR).
    allowed_default_and_insts: BTreeSet<InstId>,
    /// Blocks testing `($default & bit)` solely for `$dirty` updates (scaffolding tests).
    dirty_default_test_bbs: BTreeSet<BlockId>,
    /// `Enum.ordinal()` adapter instructions marked as `ComposeRole::Mask` (refused if placed
    /// inside a deleted block `B_d`, where V2 `canon_orig.rs` Check 1b forbids non-Compose calls).
    enum_ordinal_insts: BTreeSet<InstId>,
    /// Remember sites.
    remembers: Vec<RememberSite>,
    /// Code units of instructions belonging to `remember` invalidation tests.
    remember_scaffolding_ats: BTreeSet<CodeUnit>,
    /// Composable call sites.
    calls: Vec<ComposableCallSite>,
    /// Composable call insts (allowed to use `composer_vals` and `mask_vals`).
    composable_call_insts: BTreeSet<InstId>,
    /// Composable lambda factory call insts (allowed to use `composer_vals` and `mask_vals`).
    composable_lambda_insts: BTreeSet<InstId>,
    /// `Composer.consume(CompositionLocal)` call insts (allowed to use `composer_vals`).
    consume_insts: BTreeSet<InstId>,
    /// `Composer.consume(CompositionLocal)` sites.
    consume_sites: Vec<ConsumeSite>,
    /// Movable group sites.
    movable_groups: Vec<MovableGroupSite>,
    /// Map from `InstId` to its containing `BlockId`.
    inst_block: Vec<BlockId>,
    /// Map from `ValueId` to the instructions that use it.
    value_uses: BTreeMap<ValueId, Vec<InstId>>,
    /// Map from `ValueId` to the blocks whose terminator uses it.
    term_uses: BTreeMap<ValueId, Vec<BlockId>>,
}

impl<'a, 'p> AnalysisState<'a, 'p> {
    fn new(p: AnalysisParams<'a, 'p>) -> Result<Self, KotlinRefusal> {
        let base_cost =
            u64::try_from(p.ir.insts.len().saturating_add(p.ir.blocks.len())).unwrap_or(u64::MAX);
        if !p.cx.charge(base_cost.max(1)) {
            return Err(KotlinRefusal::new("budget"));
        }
        let mut inst_block = vec![BlockId(0); p.ir.insts.len()];
        let mut value_uses: BTreeMap<ValueId, Vec<InstId>> = BTreeMap::new();
        let mut term_uses: BTreeMap<ValueId, Vec<BlockId>> = BTreeMap::new();
        for (bi, b) in p.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            for &ii in &b.insts {
                if let Some(slot) = inst_block.get_mut(ii.index()) {
                    *slot = bid;
                }
                if let Some(inst) = p.ir.inst(ii) {
                    for u in p.ir.uses_of(inst) {
                        value_uses.entry(u).or_default().push(ii);
                    }
                }
            }
            for u in b.term.uses().into_iter().flatten() {
                term_uses.entry(u).or_default().push(bid);
            }
        }
        let mut dirty_word_of = BTreeMap::new();
        let mut mask_vals = BTreeSet::new();
        for (w, &cp) in p.changed_params.iter().enumerate() {
            dirty_word_of.insert(cp, w);
            mask_vals.insert(cp);
        }
        let mut composer_vals = BTreeSet::new();
        composer_vals.insert(p.composer_param);
        Ok(Self {
            cx: p.cx,
            method: p.method,
            ir: p.ir,
            roles: p.roles,
            composer_vals,
            changed_params: p.changed_params,
            default_params: p.default_params,
            slots: p.slots,
            is_lambda_block: p.is_lambda_block,
            restart_key: None,
            deleted_insts: BTreeMap::new(),
            deleted_edges: Vec::new(),
            deleted_edges_set: BTreeSet::new(),
            restart_tails: Vec::new(),
            dirty_word_of,
            mask_vals,
            allowed_default_and_insts: BTreeSet::new(),
            dirty_default_test_bbs: BTreeSet::new(),
            enum_ordinal_insts: BTreeSet::new(),
            remembers: Vec::new(),
            remember_scaffolding_ats: BTreeSet::new(),
            calls: Vec::new(),
            composable_call_insts: BTreeSet::new(),
            composable_lambda_insts: BTreeSet::new(),
            consume_insts: BTreeSet::new(),
            consume_sites: Vec::new(),
            movable_groups: Vec::new(),
            inst_block,
            value_uses,
            term_uses,
        })
    }

    fn charge(&self, units: u64) -> Result<(), KotlinRefusal> {
        if self.cx.charge(units) {
            Ok(())
        } else {
            Err(KotlinRefusal::new("budget"))
        }
    }

    fn mark_inst(&mut self, ii: InstId, role: ComposeRole) {
        self.deleted_insts.entry(ii).or_insert(role);
    }

    fn mark_edge(&mut self, bid: BlockId, ek: EdgeKind) {
        if self.deleted_edges_set.insert(edge_key(bid, ek)) {
            self.deleted_edges.push((bid, ek));
        }
    }

    fn is_edge_deleted(&self, bid: BlockId, ek: EdgeKind) -> bool {
        self.deleted_edges_set.contains(&edge_key(bid, ek))
    }

    fn collect_composer_aliases(&mut self) -> Result<(), KotlinRefusal> {
        // Worklist propagation over `self.value_uses` (`O(N)` instead of `O(N^2)`).
        let mut work: Vec<ValueId> = self.composer_vals.iter().copied().collect();
        while let Some(v) = work.pop() {
            self.charge(1)?;
            let uses = match self.value_uses.get(&v) {
                Some(us) => us.clone(),
                None => continue,
            };
            for ii in uses {
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                match inst.op {
                    Op::CheckCast { obj, ty, dst } if obj == v => {
                        if self.roles.composer_types.contains(&ty) && self.composer_vals.insert(dst)
                        {
                            self.mark_inst(ii, ComposeRole::Mask);
                            work.push(dst);
                        }
                    }
                    Op::Invoke {
                        dst: Some(dst),
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } if self.roles.start_restart_group.contains(&m) => {
                        let ops = self.ir.operands_of(args);
                        if ops.first() == Some(&v) && self.composer_vals.insert(dst) {
                            work.push(dst);
                        }
                    }
                    Op::Phi { dst, args } => {
                        let ops = self.ir.operands_of(args);
                        if !ops.is_empty()
                            && ops.iter().all(|o| self.composer_vals.contains(o))
                            && self.composer_vals.insert(dst)
                        {
                            self.mark_inst(ii, ComposeRole::Mask);
                            work.push(dst);
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn analyze_restart_group(&mut self) -> Result<(), KotlinRefusal> {
        let mut start_count = 0usize;
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            if self.roles.start_restart_group.contains(&m) {
                let ops = self.ir.operands_of(args);
                let key = ops
                    .get(1)
                    .and_then(|&v| ir_const_i32(self.ir, v))
                    .ok_or_else(|| {
                        KotlinRefusal::new("compose: non-constant startRestartGroup key")
                    })?;
                self.restart_key = Some(key);
                self.mark_inst(ii, ComposeRole::StartRestartGroup);
                start_count += 1;
            }
        }
        if start_count > 1 {
            return Err(KotlinRefusal::new("compose: multiple startRestartGroup"));
        }

        // Analyse every `endRestartGroup()` call.
        let end_insts: Vec<(InstId, Option<ValueId>)> = self
            .ir
            .insts
            .iter()
            .enumerate()
            .filter_map(|(idx, inst)| {
                let Op::Invoke {
                    dst,
                    target: InvokeTarget::Method(m),
                    ..
                } = inst.op
                else {
                    return None;
                };
                self.roles
                    .end_restart_group
                    .contains(&m)
                    .then_some((InstId(u32::try_from(idx).ok()?), dst))
            })
            .collect();

        if start_count == 1 && end_insts.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: startRestartGroup without endRestartGroup",
            ));
        }
        if start_count == 0 && !end_insts.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: endRestartGroup without startRestartGroup",
            ));
        }

        for (end_ii, scope_dst) in end_insts {
            self.charge(1)?;
            self.mark_inst(end_ii, ComposeRole::EndRestartGroup);
            let end_bb = *self
                .inst_block
                .get(end_ii.index())
                .ok_or_else(|| KotlinRefusal::new("compose: invalid block"))?;

            let Some(scope_v) = scope_dst else {
                return Err(KotlinRefusal::new("compose: unused endRestartGroup"));
            };
            // Find the null test on `scope_v` (`if (scope != null) { updateScope(new Tail(..)) }`).
            let Some(test_bb) = self
                .term_uses
                .get(&scope_v)
                .and_then(|bs| bs.first())
                .copied()
            else {
                return Err(KotlinRefusal::new(
                    "compose: missing null test on endRestartGroup",
                ));
            };
            let Some(tb) = self.ir.block(test_bb) else {
                return Err(KotlinRefusal::new("compose: invalid block"));
            };
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = tb.term
            else {
                return Err(KotlinRefusal::new(
                    "compose: endRestartGroup test is not null check",
                ));
            };
            if lhs != scope_v {
                return Err(KotlinRefusal::new("compose: endRestartGroup test mismatch"));
            }
            let (non_null_edge, non_null_bb) = match cond {
                Cond::Ne => (EdgeKind::IfTrue, then_),
                Cond::Eq => (EdgeKind::IfFalse, else_),
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: unexpected endRestartGroup condition",
                    ));
                }
            };
            self.mark_edge(test_bb, non_null_edge);

            // Verify composer is not used after `endRestartGroup` in `end_bb` OR any successor
            // block reachable from `end_bb` (excluding the deleted restart-tail edge).
            self.verify_no_composer_after(end_bb, end_ii)?;

            // Inspect `non_null_bb`: must create restart lambda and pass to `updateScope` (or
            // R8-inlined `ScopeUpdateScope` field store).
            let tail = self.analyze_restart_tail_block(non_null_bb, scope_v)?;
            self.restart_tails.push(tail);
        }

        Ok(())
    }

    fn verify_no_composer_after(
        &self,
        end_bb: BlockId,
        end_ii: InstId,
    ) -> Result<(), KotlinRefusal> {
        if let Some(blk) = self.ir.block(end_bb) {
            let mut seen_end = false;
            for &ii in &blk.insts {
                if ii == end_ii {
                    seen_end = true;
                    continue;
                }
                if seen_end {
                    if let Some(inst) = self.ir.inst(ii) {
                        if self
                            .ir
                            .uses_of(inst)
                            .any(|u| self.composer_vals.contains(&u))
                        {
                            return Err(KotlinRefusal::new(
                                "compose: composer used after endRestartGroup",
                            ));
                        }
                    }
                }
            }
        }
        let mut visited: BTreeSet<BlockId> = BTreeSet::new();
        let mut queue: VecDeque<BlockId> = VecDeque::new();
        visited.insert(end_bb);
        for (ek, succ) in block_edges(self.ir, end_bb) {
            if !self.is_edge_deleted(end_bb, ek) && visited.insert(succ) {
                queue.push_back(succ);
            }
        }
        while let Some(bid) = queue.pop_front() {
            self.charge(1)?;
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            for &ii in &blk.insts {
                if let Some(inst) = self.ir.inst(ii) {
                    if self
                        .ir
                        .uses_of(inst)
                        .any(|u| self.composer_vals.contains(&u))
                    {
                        return Err(KotlinRefusal::new(
                            "compose: composer used after endRestartGroup",
                        ));
                    }
                }
            }
            if blk
                .term
                .uses()
                .into_iter()
                .flatten()
                .any(|u| self.composer_vals.contains(&u))
            {
                return Err(KotlinRefusal::new(
                    "compose: composer used after endRestartGroup",
                ));
            }
            for (ek, succ) in block_edges(self.ir, bid) {
                if !self.is_edge_deleted(bid, ek) && visited.insert(succ) {
                    queue.push_back(succ);
                }
            }
        }
        Ok(())
    }

    fn analyze_restart_tail_block(
        &mut self,
        start_bb: BlockId,
        scope_v: ValueId,
    ) -> Result<RestartTail, KotlinRefusal> {
        let mut tail_class: Option<ClassId> = None;
        let mut tail_new_val: Option<ValueId> = None;
        let mut ctor_id: Option<MethodId> = None;
        let mut ctor_args: Vec<ValueId> = Vec::new();
        let mut saw_update_scope = false;
        let mut scope_aliases: BTreeSet<ValueId> = BTreeSet::new();
        scope_aliases.insert(scope_v);
        let s = self.cx.program().symbols();

        // Follow single-edge `Goto` chains (up to 6 blocks, e.g., when a try range splits
        // `NewInstance`, `<init>`, and `updateScope` into consecutive blocks).
        let mut cur = start_bb;
        let mut visited = BTreeSet::new();
        for _ in 0..6 {
            self.charge(1)?;
            if !visited.insert(cur) {
                break;
            }
            let blk = self
                .ir
                .block(cur)
                .ok_or_else(|| KotlinRefusal::new("compose: missing restart tail block"))?;
            for &ii in &blk.insts {
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                match inst.op {
                    Op::NewInstance { ty, dst } => {
                        let cid = self.cx.program().class_id(ty).ok_or_else(|| {
                            KotlinRefusal::new("compose: external restart lambda")
                        })?;
                        tail_class = Some(cid);
                        tail_new_val = Some(dst);
                        self.mark_inst(ii, ComposeRole::RestartLambda);
                    }
                    Op::StaticGet {
                        field: FieldTarget::Field(f),
                        ..
                    } if tail_class.is_none() => {
                        let f_ty = s.field(f).ty;
                        if let Some(cid) = self.cx.program().class_id(f_ty) {
                            if self.cx.kotlin().facts().is_lambda_class(cid) {
                                tail_class = Some(cid);
                                self.mark_inst(ii, ComposeRole::RestartLambda);
                                continue;
                            }
                        }
                        return Err(KotlinRefusal::new(
                            "compose: unexpected static read in restart tail",
                        ));
                    }
                    Op::Invoke {
                        kind: InvokeKind::Direct,
                        target: InvokeTarget::Method(cm),
                        args,
                        ..
                    } if s.get_string(s.method(cm).name) == Some("<init>") => {
                        let ops = self.ir.operands_of(args);
                        if tail_new_val.is_some() && ops.first() == tail_new_val.as_ref() {
                            ctor_id = Some(cm);
                            ctor_args = ops.get(1..).unwrap_or(&[]).to_vec();
                        }
                        self.mark_inst(ii, ComposeRole::RestartLambda);
                    }
                    Op::Invoke {
                        target: InvokeTarget::Method(um),
                        args,
                        ..
                    } if self.roles.update_scope.contains(&um)
                        && self
                            .ir
                            .operands_of(args)
                            .first()
                            .is_some_and(|v| scope_aliases.contains(v)) =>
                    {
                        saw_update_scope = true;
                        self.mark_inst(ii, ComposeRole::UpdateScope);
                    }
                    Op::InstancePut { obj, field, .. }
                        if scope_aliases.contains(&obj)
                            && self.roles.scope_types.contains(&s.field(field).class) =>
                    {
                        // R8 inlined `updateScope` directly into a field store on `RecomposeScopeImpl`.
                        saw_update_scope = true;
                        self.mark_inst(ii, ComposeRole::UpdateScope);
                    }
                    Op::CheckCast { obj, dst, .. } => {
                        if scope_aliases.contains(&obj) {
                            scope_aliases.insert(dst);
                        }
                        self.mark_inst(ii, ComposeRole::Const);
                    }
                    Op::Const { .. } => {
                        self.mark_inst(ii, ComposeRole::Const);
                    }
                    Op::Phi { dst, args } => {
                        if self
                            .ir
                            .operands_of(args)
                            .iter()
                            .any(|o| scope_aliases.contains(o))
                        {
                            scope_aliases.insert(dst);
                        }
                        self.mark_inst(ii, ComposeRole::Mask);
                    }
                    _ => {
                        return Err(KotlinRefusal::new(
                            "compose: unexpected instruction in restart tail",
                        ));
                    }
                }
            }
            if saw_update_scope {
                break;
            }
            if let Terminator::Goto(next) = blk.term {
                cur = next;
            } else {
                break;
            }
        }
        let tail_cid =
            tail_class.ok_or_else(|| KotlinRefusal::new("compose: missing restart lambda"))?;
        if !saw_update_scope {
            return Err(KotlinRefusal::new("compose: missing updateScope call"));
        }

        // Verify the restart lambda calls `self.method` back (directly or through one private/
        // package-private static implementation method `F$lambda$n`), has no extra effects,
        // passes arguments in order with `updateChangedFlags($changed | 1)`, returns `Unit`,
        // and has exclusive `xrefs` (`docs/VERIFY.md` §6.3 check 5).
        let impl_method = self.verify_restart_lambda_class(tail_cid, ctor_id, &ctor_args)?;
        Ok(RestartTail {
            class: tail_cid,
            implementation: impl_method,
        })
    }

    fn verify_restart_lambda_class(
        &self,
        tail_cid: ClassId,
        ctor_id: Option<MethodId>,
        ctor_args: &[ValueId],
    ) -> Result<Option<MethodId>, KotlinRefusal> {
        self.charge(1)?;
        let program = self.cx.program();
        let def = program
            .get_class_by_id(tail_cid)
            .ok_or_else(|| KotlinRefusal::new("compose: missing restart lambda class"))?;
        let s = program.symbols();
        let my_class = s.method(self.method).class;
        let my_name = s.get_string(s.method(self.method).name);
        let my_proto = s.method(self.method).proto;

        let is_target_composable = |callee: MethodId| -> bool {
            if callee == self.method {
                return true;
            }
            let csym = s.method(callee);
            csym.proto == my_proto
                && s.get_string(csym.name) == my_name
                && program.is_subtype(my_class, csym.class) == dexrs_model::Subtype::Yes
        };

        let inv_methods: Vec<MethodId> = def
            .methods
            .iter()
            .filter(|m| {
                !m.access.is_static()
                    && !m.access.is_abstract()
                    && m.code.is_some()
                    && s.get_string(s.method(m.id).name) != Some("<init>")
            })
            .map(|m| m.id)
            .collect();
        if inv_methods.is_empty() {
            return Err(KotlinRefusal::new("compose: restart lambda has no invoke"));
        }

        // Map `tail_cid`'s capture fields to their `<init>` capture argument index (and thus
        // to the `ValueId` in `self.ir` passed to `new Tail(ctor_args...)`), plus any constant
        // `i32` field values (such as R8 `$r8$classId` stored either from a ctor arg or directly
        // as a constant inside an overloaded `<init>`).
        let mut field_to_capture: BTreeMap<dexrs_model::FieldId, ValueId> = BTreeMap::new();
        let mut field_const_i32: BTreeMap<dexrs_model::FieldId, i32> = BTreeMap::new();
        if let Some(cm) = ctor_id {
            if let Some(ctor_ir) = self.cx.lift(cm) {
                for inst in &ctor_ir.insts {
                    if let Op::InstancePut {
                        obj, field, value, ..
                    } = inst.op
                    {
                        if ctor_ir.params.first() == Some(&obj) {
                            if let Some(pos) =
                                ctor_ir.params.iter().skip(1).position(|&p| p == value)
                            {
                                if let Some(&cap_v) = ctor_args.get(pos) {
                                    field_to_capture.insert(field, cap_v);
                                    if let Some(k) = ir_const_i32(self.ir, cap_v) {
                                        field_const_i32.insert(field, k);
                                    }
                                }
                            } else if let Some(k) = ir_const_i32(&ctor_ir, value) {
                                field_const_i32.insert(field, k);
                            }
                        }
                    }
                }
            } else if self.cx.exhausted() {
                return Err(KotlinRefusal::new("budget"));
            }
        }

        // Select the primary `invoke` method (prefer non-bridge typed `invoke`).
        let primary_inv = inv_methods
            .iter()
            .copied()
            .find(|&m| {
                program
                    .method_def(m)
                    .and_then(|(c, idx)| c.methods.get(idx))
                    .is_some_and(|md| !md.access.is_bridge())
            })
            .or_else(|| inv_methods.first().copied())
            .ok_or_else(|| KotlinRefusal::new("compose: restart lambda has no invoke"))?;

        let inv_ir = self.cx.lift(primary_inv).ok_or_else(|| {
            if self.cx.exhausted() {
                KotlinRefusal::new("budget")
            } else {
                KotlinRefusal::new("compose: cannot lift restart lambda invoke")
            }
        })?;

        // Check whether `tail_cid` is an R8 merged lambda group (`switch (this.classId)` or
        // 2-case / if-chain `if (this.classId == k)`), inspecting `inv_ir.entry` and every
        // intermediate dispatch block so no side-effecting prologue instruction is skipped.
        let group_case_blocks =
            Self::extract_group_case_blocks(&inv_ir, &field_const_i32, &field_to_capture)?;
        let is_lambda_group = group_case_blocks.is_some()
            || inv_ir
                .blocks
                .iter()
                .any(|b| matches!(b.term, Terminator::Switch { .. }));

        // Exclusive `xrefs` check (`docs/VERIFY.md` §6.3 check 5): for a dedicated restart lambda
        // class (non-group), nothing outside `self.method` and `tail_cid`'s own methods may name it.
        // For an R8 merged lambda group residing in `self.method`'s own unit, every external caller
        // must reside in a Kotlin unit and be a composable (and `passes.rs` additionally verifies
        // that every cross-unit reference is owned by a verified restart tail before hiding).
        let tail_methods: BTreeSet<MethodId> = def.methods.iter().map(|m| m.id).collect();
        if is_lambda_group {
            let my_unit = program
                .class_id(my_class)
                .and_then(|cid| self.cx.unit_of(cid));
            let tail_unit = self.cx.unit_of(tail_cid);
            if my_unit.is_some() && my_unit == tail_unit {
                let ref_ok = |m: MethodId| -> bool {
                    if m == self.method || tail_methods.contains(&m) {
                        return true;
                    }
                    let ref_is_kt = program
                        .method_def(m)
                        .and_then(|(c, _)| self.cx.unit_of(c.id))
                        .is_some_and(|u| self.cx.is_kotlin(u));
                    ref_is_kt && self.cx.kotlin().facts().is_composable(m)
                };
                for site in program.xrefs_to_type(def.ty) {
                    if !ref_ok(site.method) {
                        return Err(KotlinRefusal::new(
                            "compose: restart lambda referenced outside composable",
                        ));
                    }
                }
                for &tm in &tail_methods {
                    for site in program.xrefs_to_method(tm) {
                        if !ref_ok(site.method) {
                            return Err(KotlinRefusal::new(
                                "compose: restart lambda method referenced outside composable",
                            ));
                        }
                    }
                }
            }
        } else {
            for site in program.xrefs_to_type(def.ty) {
                if site.method != self.method && !tail_methods.contains(&site.method) {
                    return Err(KotlinRefusal::new(
                        "compose: restart lambda referenced outside composable",
                    ));
                }
            }
            for &tm in &tail_methods {
                for site in program.xrefs_to_method(tm) {
                    if site.method != self.method && !tail_methods.contains(&site.method) {
                        return Err(KotlinRefusal::new(
                            "compose: restart lambda method referenced outside composable",
                        ));
                    }
                }
            }
        }

        // Trace from `inv_ir` to the leaf body calling `self.method` (0, 1, or 2 hops through
        // `my_class`'s synthetic `F$lambda$n` / `$r8$lambda$` helper), tracking capture values.
        let mut cur_ir = inv_ir;
        // Map `cur_ir`'s `ValueId`s to what they represent in `self.ir`:
        // - `Some(v)` -> captured value `v` from `self.ir`
        // - Composer param from `invoke` tracked separately in `cur_composer_vals`.
        let mut val_origin: BTreeMap<ValueId, ValueId> = BTreeMap::new();
        let mut cur_composer_vals: BTreeSet<ValueId> = BTreeSet::new();
        // `invoke(this, composer, int)` -> param 1 is Composer!
        if let Some(&cp) = cur_ir.params.get(1) {
            cur_composer_vals.insert(cp);
        }
        let mut impl_method: Option<MethodId> = None;
        let mut forwarder_methods: Vec<MethodId> = Vec::new();
        let mut allowed_callers: BTreeSet<MethodId> = tail_methods.clone();
        allowed_callers.insert(self.method);

        for hop in 0..3 {
            self.charge(1)?;
            // Propagate capture origins and composer aliases within `cur_ir` (single linear scan
            // per hop over SSA defs).
            let mut changed_map: BTreeSet<ValueId> = BTreeSet::new();
            for inst in &cur_ir.insts {
                match inst.op {
                    Op::InstanceGet {
                        obj, field, dst, ..
                    } if cur_ir.params.first() == Some(&obj) => {
                        if let Some(&cap_v) = field_to_capture.get(&field) {
                            val_origin.insert(dst, cap_v);
                        }
                    }
                    Op::CheckCast { obj, dst, .. } => {
                        if let Some(&orig) = val_origin.get(&obj) {
                            val_origin.insert(dst, orig);
                        }
                        if cur_composer_vals.contains(&obj) {
                            cur_composer_vals.insert(dst);
                        }
                    }
                    Op::Invoke {
                        dst: Some(dst),
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } => {
                        let ops = cur_ir.operands_of(args);
                        if self.roles.update_changed_flags.contains(&m) {
                            if let Some(&arg0) = ops.first() {
                                if self.is_changed_or_one(&cur_ir, arg0, &val_origin) {
                                    changed_map.insert(dst);
                                }
                            }
                        } else if is_box_or_unbox(s, m) {
                            if let Some(&a0) = ops.first() {
                                if let Some(&orig) = val_origin.get(&a0) {
                                    val_origin.insert(dst, orig);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }

            // If this is an R8 lambda group, restrict inspection to the case matching `ctor_args`.
            let case_blocks = if hop == 0 {
                group_case_blocks.as_ref()
            } else {
                None
            };

            let mut target_call: Option<(MethodId, Vec<ValueId>)> = None;
            let mut next_hop: Option<(MethodId, Vec<ValueId>)> = None;
            let mut saw_ucf = false;

            for (bi, blk) in cur_ir.blocks.iter().enumerate() {
                let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
                if let Some(allowed_bbs) = case_blocks {
                    if !allowed_bbs.contains(&bid) {
                        continue;
                    }
                }
                for &ii in &blk.insts {
                    let Some(inst) = cur_ir.inst(ii) else {
                        continue;
                    };
                    match inst.op {
                        Op::Const { .. }
                        | Op::Phi { .. }
                        | Op::CheckCast { .. }
                        | Op::InstanceGet { .. }
                        | Op::Unary { .. }
                        | Op::Binary { .. }
                        | Op::Compare { .. } => {}
                        Op::StaticGet {
                            field: FieldTarget::Field(f),
                            dst,
                            ..
                        } => {
                            // Allow `Unit.INSTANCE` static read (for returning `Unit`), including
                            // R8 horizontally-merged singletons (e.g. `Ld1;.k:Ld1;`) when `f` is a
                            // `static final` self-typed singleton field used solely as the return
                            // value of `cur_ir`.
                            let fsym = s.field(f);
                            let fty = fsym.ty;
                            let runtime = self.cx.kotlin().runtime();
                            let is_unit = s.type_desc(fty) == "Lkotlin/Unit;"
                                || runtime.types(RuntimeRole::Unit).contains(&fty)
                                || runtime.fields(RuntimeRole::Unit).contains(&f)
                                || (runtime.fields(RuntimeRole::Unit).is_empty()
                                    && fsym.class == fty
                                    && program.class(fsym.class).is_some_and(|c| {
                                        !c.access.is_enum()
                                            && c.fields.iter().any(|fd| {
                                                fd.id == f && fd.is_static && fd.access.is_final()
                                            })
                                    })
                                    && is_value_only_returned(&cur_ir, dst));
                            if !is_unit {
                                return Err(KotlinRefusal::new(
                                    "compose: restart lambda has unexpected static read",
                                ));
                            }
                        }
                        Op::Invoke {
                            dst,
                            target: InvokeTarget::Method(cm),
                            args,
                            ..
                        } => {
                            let ops = cur_ir.operands_of(args).to_vec();
                            if self.roles.update_changed_flags.contains(&cm) {
                                saw_ucf = true;
                            } else if is_box_or_unbox(s, cm)
                                || is_r8_param_null_check_get_class(s, &cur_ir, dst, cm, &ops)
                            {
                                // Allowed boxing/unboxing of bridge params or R8 implicit
                                // `((Integer) p2).getClass()` null-check on unused `$changed`.
                            } else if is_target_composable(cm) {
                                if target_call.is_some() {
                                    return Err(KotlinRefusal::new(
                                        "compose: restart lambda calls composable twice",
                                    ));
                                }
                                target_call = Some((cm, ops));
                            } else if hop < 2
                                && next_hop.is_none()
                                && target_call.is_none()
                                && (s.method(cm).class == my_class || s.method(cm).class == def.ty)
                            {
                                next_hop = Some((cm, ops));
                            } else {
                                return Err(KotlinRefusal::new(
                                    "compose: restart lambda has unexpected call",
                                ));
                            }
                        }
                        _ => {
                            return Err(KotlinRefusal::new(
                                "compose: restart lambda has side effect",
                            ));
                        }
                    }
                }
            }

            if let Some((_cm, call_ops)) = target_call {
                if !saw_ucf && !self.roles.update_changed_flags.is_empty() {
                    return Err(KotlinRefusal::new(
                        "compose: restart lambda missing updateChangedFlags",
                    ));
                }
                // Verify call arguments: real params in order, Composer, updateChangedFlags($changed|1),
                // and captured `$default` masks.
                self.verify_restart_call_args(
                    &cur_ir,
                    &call_ops,
                    &val_origin,
                    &cur_composer_vals,
                    &changed_map,
                )?;
                // Verify exclusive `xrefs` for any helper method `F$lambda$n` / `$r8$lambda$`.
                for &hm in &forwarder_methods {
                    for site in program.xrefs_to_method(hm) {
                        if !allowed_callers.contains(&site.method) {
                            return Err(KotlinRefusal::new(
                                "compose: restart helper referenced outside composable",
                            ));
                        }
                    }
                }
                return Ok(impl_method);
            }

            if let Some((nh, nh_ops)) = next_hop {
                // Follow 1-hop helper (`F$lambda$n` on `my_class` or typed `invoke` on `tail_cid`).
                let nh_ir = self.cx.lift(nh).ok_or_else(|| {
                    if self.cx.exhausted() {
                        KotlinRefusal::new("budget")
                    } else {
                        KotlinRefusal::new("compose: cannot lift restart helper")
                    }
                })?;
                if s.method(nh).class == my_class {
                    impl_method = Some(nh);
                    forwarder_methods.push(nh);
                    allowed_callers.insert(nh);
                }
                let mut next_origin = BTreeMap::new();
                let mut next_composer = BTreeSet::new();
                for (arg_v, &param_v) in nh_ops.iter().zip(&nh_ir.params) {
                    if let Some(&orig) = val_origin.get(arg_v) {
                        next_origin.insert(param_v, orig);
                    }
                    if cur_composer_vals.contains(arg_v) {
                        next_composer.insert(param_v);
                    }
                }
                cur_ir = nh_ir;
                val_origin = next_origin;
                cur_composer_vals = next_composer;
                continue;
            }
            break;
        }

        Err(KotlinRefusal::new(
            "compose: restart lambda does not call composable",
        ))
    }

    fn is_changed_or_one(
        &self,
        helper_ir: &MethodIr,
        v: ValueId,
        val_origin: &BTreeMap<ValueId, ValueId>,
    ) -> bool {
        // Accept `$changed_w | 1` (for `$changed_0`) or direct `$changed_w` (for higher words).
        if let Some(&orig) = val_origin.get(&v) {
            if self.changed_params.contains(&orig) {
                return true;
            }
        }
        if let Some(Op::Binary {
            op: BinOp::Or,
            lhs,
            rhs,
            ..
        }) = ir_def_op(helper_ir, v)
        {
            let l_is_1 = ir_const_i32(helper_ir, *lhs) == Some(1);
            let r_is_1 = ir_const_i32(helper_ir, *rhs) == Some(1);
            let other = if r_is_1 {
                Some(*lhs)
            } else if l_is_1 {
                Some(*rhs)
            } else {
                None
            };
            if let Some(o) = other {
                if let Some(&orig) = val_origin.get(&o) {
                    return self.changed_params.contains(&orig);
                }
            }
        }
        false
    }

    fn verify_restart_call_args(
        &self,
        helper_ir: &MethodIr,
        call_ops: &[ValueId],
        val_origin: &BTreeMap<ValueId, ValueId>,
        cur_composer_vals: &BTreeSet<ValueId>,
        changed_map: &BTreeSet<ValueId>,
    ) -> Result<(), KotlinRefusal> {
        if call_ops.len() != self.ir.params.len() {
            return Err(KotlinRefusal::new(
                "compose: restart lambda argument count mismatch",
            ));
        }
        let changed_count = self.changed_params.len();
        let default_count = self.default_params.len();
        let composer_ir_idx = self
            .ir
            .params
            .len()
            .checked_sub(1 + changed_count + default_count)
            .ok_or_else(|| KotlinRefusal::new("compose: invalid composable param layout"))?;

        // 1. Check real parameters and dispatch receiver in exact order.
        for (&expected_param, &actual_v) in self
            .ir
            .params
            .iter()
            .zip(call_ops.iter())
            .take(composer_ir_idx)
        {
            let Some(&orig_v) = val_origin.get(&actual_v) else {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda argument not captured from parameter",
                ));
            };
            let is_defaulted = self
                .slots
                .iter()
                .any(|ps| ps.value == expected_param && ps.has_default);
            if orig_v != expected_param
                && !self.is_param_or_default_phi(orig_v, expected_param, is_defaulted)
            {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda arguments out of order",
                ));
            }
        }

        // 2. Check Composer argument comes from `invoke`'s Composer parameter.
        if !call_ops
            .get(composer_ir_idx)
            .is_some_and(|v| cur_composer_vals.contains(v))
        {
            return Err(KotlinRefusal::new(
                "compose: restart lambda Composer argument mismatch",
            ));
        }

        // 3. Check `$changed` arguments come from `updateChangedFlags($changed | 1)`.
        if !self.roles.update_changed_flags.is_empty() {
            for w in 0..changed_count {
                let Some(&cv) = call_ops.get(composer_ir_idx + 1 + w) else {
                    return Err(KotlinRefusal::new(
                        "compose: restart lambda missing $changed argument",
                    ));
                };
                if !changed_map.contains(&cv) {
                    // Also allow `updateChangedFlags($changed_w | 1)` when `changed_map` didn't
                    // see it due to an unboxed/casted intermediate.
                    let ok = matches!(
                        ir_def_op(helper_ir, cv),
                        Some(Op::Invoke { target: InvokeTarget::Method(m), .. })
                            if self.roles.update_changed_flags.contains(m)
                    );
                    if !ok {
                        return Err(KotlinRefusal::new(
                            "compose: restart lambda missing updateChangedFlags argument",
                        ));
                    }
                }
            }
        }

        // 4. Check `$default` arguments match captured `$default` parameters in order.
        for d in 0..default_count {
            let Some(&dv) = call_ops.get(composer_ir_idx + 1 + changed_count + d) else {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda missing $default argument",
                ));
            };
            if val_origin.get(&dv).copied() != self.default_params.get(d).copied() {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda $default argument mismatch",
                ));
            }
        }
        Ok(())
    }

    fn is_param_or_default_phi(
        &self,
        v: ValueId,
        expected_param: ValueId,
        allow_default_phi: bool,
    ) -> bool {
        let mut work = vec![v];
        let mut seen = BTreeSet::new();
        while let Some(cur) = work.pop() {
            if !seen.insert(cur) || seen.len() > 16 {
                continue;
            }
            if cur == expected_param {
                return true;
            }
            match ir_def_op(self.ir, cur) {
                Some(Op::CheckCast { obj, .. }) => work.push(*obj),
                Some(Op::Phi { args, .. }) if allow_default_phi => {
                    work.extend(self.ir.operands_of(*args).iter().copied());
                }
                _ => {}
            }
        }
        false
    }

    fn extract_group_case_blocks(
        inv_ir: &MethodIr,
        field_const_i32: &BTreeMap<dexrs_model::FieldId, i32>,
        field_to_capture: &BTreeMap<dexrs_model::FieldId, ValueId>,
    ) -> Result<Option<BTreeSet<BlockId>>, KotlinRefusal> {
        if field_const_i32.is_empty() {
            return Ok(None);
        }
        let field_const_of = |v: ValueId| -> Option<i32> {
            let Some(Op::InstanceGet { obj, field, .. }) = ir_def_op(inv_ir, v) else {
                return None;
            };
            if inv_ir.params.first() != Some(obj) {
                return None;
            }
            field_const_i32.get(field).copied()
        };

        // Follow `Goto`, `Switch`, and `If` dispatch chains on `this.<classId>` from `inv_ir.entry`,
        // recording every dispatch block traversed so its prologue instructions are validated too.
        let mut cur = inv_ir.entry;
        let mut seen = BTreeSet::new();
        let mut dispatch_blocks: Vec<BlockId> = Vec::new();
        let mut matched = false;
        for _ in 0..16 {
            if !seen.insert(cur) {
                break;
            }
            let Some(blk) = inv_ir.block(cur) else {
                return Ok(None);
            };
            match blk.term {
                Terminator::Goto(next) => {
                    dispatch_blocks.push(cur);
                    cur = next;
                }
                Terminator::Switch {
                    key,
                    table,
                    default,
                } => {
                    let Some(k) = field_const_of(key) else {
                        break;
                    };
                    let target = inv_ir
                        .switch_tables
                        .get(table.index())
                        .and_then(|st| st.cases.iter().find(|c| c.key == k).map(|c| c.target))
                        .unwrap_or(default);
                    dispatch_blocks.push(cur);
                    matched = true;
                    cur = target;
                }
                Terminator::If {
                    cond,
                    lhs,
                    rhs,
                    then_,
                    else_,
                } => {
                    let cmp_vals = if let Some(lk) = field_const_of(lhs) {
                        let rk = match rhs {
                            None => Some(0),
                            Some(rv) => ir_const_i32(inv_ir, rv),
                        };
                        rk.map(|r| (lk, r))
                    } else if let Some(rv) = rhs {
                        ir_const_i32(inv_ir, lhs).zip(field_const_of(rv))
                    } else {
                        None
                    };
                    let Some((lv, rv)) = cmp_vals else {
                        break;
                    };
                    let take_then = match cond {
                        Cond::Eq => lv == rv,
                        Cond::Ne => lv != rv,
                        Cond::Lt => lv < rv,
                        Cond::Le => lv <= rv,
                        Cond::Gt => lv > rv,
                        Cond::Ge => lv >= rv,
                    };
                    dispatch_blocks.push(cur);
                    matched = true;
                    cur = if take_then { then_ } else { else_ };
                }
                _ => break,
            }
        }
        if !matched {
            return Ok(None);
        }
        // Validate `inv_ir.entry` and every intermediate dispatch block along the path to `cur`
        // so no side-effecting call, store, or field write in the dispatch prologue is skipped.
        for bid in dispatch_blocks {
            let Some(blk) = inv_ir.block(bid) else {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda has invalid dispatch block",
                ));
            };
            if !blk.catches.is_empty() {
                return Err(KotlinRefusal::new(
                    "compose: restart lambda dispatch has catch handler",
                ));
            }
            for &ii in &blk.insts {
                let Some(inst) = inv_ir.inst(ii) else {
                    continue;
                };
                let ok = match inst.op {
                    Op::Const { .. } | Op::Phi { .. } | Op::CheckCast { .. } => true,
                    Op::InstanceGet { obj, field, .. } => {
                        inv_ir.params.first() == Some(&obj)
                            && (field_const_i32.contains_key(&field)
                                || field_to_capture.contains_key(&field))
                    }
                    _ => false,
                };
                if !ok {
                    return Err(KotlinRefusal::new(
                        "compose: restart lambda has side effect",
                    ));
                }
            }
        }
        let mut reachable = BTreeSet::new();
        let mut q = VecDeque::new();
        reachable.insert(cur);
        q.push_back(cur);
        while let Some(bid) = q.pop_front() {
            for (_, succ) in block_edges(inv_ir, bid) {
                if reachable.insert(succ) {
                    q.push_back(succ);
                }
            }
        }
        Ok(Some(reachable))
    }

    fn analyze_dirty_and_skip(&mut self) -> Result<(), KotlinRefusal> {
        // Propagate `$dirty_w` / `mask_vals` and `changed` / `changedInstance` computations that
        // build `$dirty` before the skip test using a worklist over `value_uses` (`O(N)`).
        let remember_changed = self.find_remember_changed_insts()?;

        let mut work: Vec<ValueId> = self.mask_vals.iter().copied().collect();
        work.extend(&self.default_params);

        // Seed worklist with non-remember `changed`/`changedInstance` calls and `$stable` reads.
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) || remember_changed.contains(&ii) {
                continue;
            }
            match inst.op {
                Op::Invoke {
                    dst: Some(dst),
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if self.roles.is_changed(m)
                    && self
                        .ir
                        .operands_of(args)
                        .first()
                        .is_some_and(|v| self.composer_vals.contains(v)) =>
                {
                    self.mark_inst(ii, ComposeRole::Changed);
                    // Compose 1.8+ checks enum parameters in `$dirty` via `c.changed(p.ordinal())`:
                    // mark a single-use same-block `java.lang.Enum.ordinal()I` on a guaranteed
                    // non-null real parameter as `Mask` so the `$dirty` branch collapses cleanly
                    // (refused in `finalize_and_verify` if its block lands in deleted `B_d`).
                    if let Some(&arg1) = self.ir.operands_of(args).get(1) {
                        if let Some(&ch_bb) = self.inst_block.get(ii.index()) {
                            if let Some(ad_ii) = self.slots.iter().find_map(|ps| {
                                self.check_changed_adapter_inst(arg1, ps, ch_bb, ii, true)
                            }) {
                                if matches!(
                                    self.ir.inst(ad_ii).map(|i| i.op),
                                    Some(Op::Invoke { .. })
                                ) {
                                    self.enum_ordinal_insts.insert(ad_ii);
                                }
                                self.mark_inst(ad_ii, ComposeRole::Mask);
                            }
                        }
                    }
                    if self.mask_vals.insert(dst) {
                        work.push(dst);
                    }
                }
                Op::StaticGet {
                    field: FieldTarget::Field(f),
                    dst,
                    ..
                } if self.is_stable_field(f) && self.feeds_only_mask_or_call(dst) => {
                    self.mark_inst(ii, ComposeRole::Mask);
                    if self.mask_vals.insert(dst) {
                        work.push(dst);
                    }
                }
                _ => {}
            }
        }

        // Worklist fixpoint over `value_uses`: each instruction is visited only when one of its
        // operands enters `mask_vals` (at most `O(arity)` times per instruction!).
        while let Some(v) = work.pop() {
            self.charge(1)?;
            let uses = match self.value_uses.get(&v) {
                Some(us) => us.clone(),
                None => continue,
            };
            for ii in uses {
                if self.deleted_insts.contains_key(&ii) || remember_changed.contains(&ii) {
                    continue;
                }
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                match inst.op {
                    Op::Binary {
                        op: BinOp::And | BinOp::Or | BinOp::Shl | BinOp::Shr | BinOp::Ushr,
                        lhs,
                        rhs,
                        dst,
                        ..
                    } => {
                        if self.is_intrinsic_remember_and(ii, lhs, rhs) {
                            continue;
                        }
                        if self.is_default_param_and(lhs, rhs)
                            && !self.feeds_only_dirty_or_mask(dst)
                        {
                            continue;
                        }
                        let lhs_mask = self.mask_vals.contains(&lhs)
                            || self.default_params.contains(&lhs)
                            || self.is_stable_field_read(lhs);
                        let rhs_mask = self.mask_vals.contains(&rhs)
                            || self.default_params.contains(&rhs)
                            || self.is_stable_field_read(rhs);
                        let lhs_const =
                            ir_const_i32(self.ir, lhs).is_some() || self.is_const_int_phi(lhs);
                        let rhs_const =
                            ir_const_i32(self.ir, rhs).is_some() || self.is_const_int_phi(rhs);
                        if (lhs_mask && (rhs_mask || rhs_const))
                            || (rhs_mask && (lhs_mask || lhs_const))
                        {
                            if self.is_const_int_phi(lhs) {
                                if let Some(phi_ii) =
                                    self.ir.value(lhs).and_then(|val| val.def.inst())
                                {
                                    self.mark_inst(phi_ii, ComposeRole::Mask);
                                    if self.mask_vals.insert(lhs) {
                                        work.push(lhs);
                                    }
                                }
                            }
                            if self.is_const_int_phi(rhs) {
                                if let Some(phi_ii) =
                                    self.ir.value(rhs).and_then(|val| val.def.inst())
                                {
                                    self.mark_inst(phi_ii, ComposeRole::Mask);
                                    if self.mask_vals.insert(rhs) {
                                        work.push(rhs);
                                    }
                                }
                            }
                            self.mark_inst(ii, ComposeRole::Mask);
                            if let Some(w) = self.combine_dirty_word(lhs, rhs) {
                                self.dirty_word_of.insert(dst, w);
                            }
                            if self.mask_vals.insert(dst) {
                                work.push(dst);
                            }
                        }
                    }
                    Op::Phi { dst, args } => {
                        let ops = self.ir.operands_of(args);
                        if !ops.is_empty()
                            && ops.iter().any(|o| self.mask_vals.contains(o))
                            && ops.iter().all(|o| {
                                self.mask_vals.contains(o) || ir_const_i32(self.ir, *o).is_some()
                            })
                        {
                            self.mark_inst(ii, ComposeRole::Mask);
                            let words: BTreeSet<usize> = ops
                                .iter()
                                .filter_map(|o| self.dirty_word_of.get(o).copied())
                                .collect();
                            if words.len() == 1 {
                                if let Some(&w) = words.iter().next() {
                                    self.dirty_word_of.insert(dst, w);
                                }
                            }
                            if self.mask_vals.insert(dst) {
                                work.push(dst);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Find the skip test (`getSkipping()` or `shouldExecute()`) and mark its skipping branch.
        for (bi, b) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = b.term
            else {
                continue;
            };
            let Some(def_ii) = self.ir.value(lhs).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(cm),
                ..
            }) = self.ir.inst(def_ii).map(|i| i.op)
            else {
                continue;
            };
            if self.roles.get_skipping.contains(&cm) {
                self.mark_inst(def_ii, ComposeRole::GetSkipping);
                let (skip_edge, skip_bb) = match cond {
                    Cond::Ne => (EdgeKind::IfTrue, then_),
                    Cond::Eq => (EdgeKind::IfFalse, else_),
                    _ => continue,
                };
                self.verify_and_mark_skip_block(bid, skip_edge, skip_bb)?;
            } else if self.roles.should_execute.contains(&cm) {
                self.mark_inst(def_ii, ComposeRole::GetSkipping);
                // Mark `Phi(1, 0)` feeding `shouldExecute(cond, dirty & 1)`'s boolean operand.
                if let Some(Op::Invoke { args, .. }) = self.ir.inst(def_ii).map(|i| i.op) {
                    for &arg_v in self.ir.operands_of(args).iter().skip(1) {
                        if self.is_const_int_phi(arg_v) {
                            if let Some(phi_ii) = self.ir.value(arg_v).and_then(|v| v.def.inst()) {
                                self.mark_inst(phi_ii, ComposeRole::Mask);
                                self.mask_vals.insert(arg_v);
                            }
                        }
                    }
                }
                let (skip_edge, skip_bb) = match cond {
                    Cond::Eq => (EdgeKind::IfTrue, then_),
                    Cond::Ne => (EdgeKind::IfFalse, else_),
                    _ => continue,
                };
                self.verify_and_mark_skip_block(bid, skip_edge, skip_bb)?;
            }
        }

        Ok(())
    }

    fn verify_and_mark_skip_block(
        &mut self,
        test_bb: BlockId,
        skip_edge: EdgeKind,
        skip_bb: BlockId,
    ) -> Result<(), KotlinRefusal> {
        let blk = self
            .ir
            .block(skip_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: missing skip block"))?;
        let mut saw_skip = false;
        for &ii in &blk.insts {
            let Some(inst) = self.ir.inst(ii) else {
                continue;
            };
            match inst.op {
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                } if self.roles.skip_to_group_end.contains(&m) => {
                    self.mark_inst(ii, ComposeRole::SkipToGroupEnd);
                    saw_skip = true;
                }
                Op::Const { .. } => {
                    self.mark_inst(ii, ComposeRole::Const);
                }
                Op::Phi { .. } => {
                    self.mark_inst(ii, ComposeRole::Mask);
                }
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: skip branch holds non-skip instruction",
                    ));
                }
            }
        }
        if !saw_skip {
            return Err(KotlinRefusal::new(
                "compose: skip branch missing skipToGroupEnd",
            ));
        }
        self.mark_edge(test_bb, skip_edge);
        Ok(())
    }

    fn analyze_defaults_group(&mut self) -> Result<(), KotlinRefusal> {
        let mut start_defaults_bbs: Vec<(BlockId, InstId)> = Vec::new();
        let mut end_defaults_bbs: BTreeSet<(BlockId, InstId)> = BTreeSet::new();
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            let Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } = inst.op
            else {
                continue;
            };
            if self.roles.start_defaults.contains(&m) {
                self.mark_inst(ii, ComposeRole::StartDefaults);
                if let Some(&bb) = self.inst_block.get(ii.index()) {
                    start_defaults_bbs.push((bb, ii));
                }
            } else if self.roles.end_defaults.contains(&m) {
                self.mark_inst(ii, ComposeRole::EndDefaults);
                if let Some(&bb) = self.inst_block.get(ii.index()) {
                    end_defaults_bbs.insert((bb, ii));
                }
            } else if self.roles.get_defaults_invalid.contains(&m) {
                self.mark_inst(ii, ComposeRole::GetDefaultsInvalid);
            }
        }
        // Mark the skipping branch of `getDefaultsInvalid()` (when false -> `skipToGroupEnd()`).
        for (bi, b) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = b.term
            else {
                continue;
            };
            let Some(def_ii) = self.ir.value(lhs).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            }) = self.ir.inst(def_ii).map(|i| i.op)
            else {
                continue;
            };
            if !self.roles.get_defaults_invalid.contains(&m) {
                continue;
            }
            let (skip_edge, skip_bb, keep_bb) = match cond {
                Cond::Eq => (EdgeKind::IfTrue, then_, else_),
                Cond::Ne => (EdgeKind::IfFalse, else_, then_),
                _ => continue,
            };
            // On the false side of `getDefaultsInvalid`, `skipToGroupEnd()` runs and optionally
            // clears `$dirty` bits for defaulted parameters (possibly across an `if ((default & b) != 0) dirty &= ~mask`
            // sub-branch inside the skipped arm).
            if let Ok((skip_bbs, _)) = self.blocks_exclusive_to_taken(skip_bb, keep_bb) {
                for sbid in skip_bbs {
                    if let Some(sb) = self.ir.block(sbid) {
                        for &ii in &sb.insts {
                            if let Some(inst) = self.ir.inst(ii) {
                                match inst.op {
                                    Op::Invoke {
                                        target: InvokeTarget::Method(sm),
                                        ..
                                    } if self.roles.skip_to_group_end.contains(&sm) => {
                                        self.mark_inst(ii, ComposeRole::SkipToGroupEnd);
                                    }
                                    Op::Binary { .. } | Op::Phi { .. } => {
                                        self.mark_inst(ii, ComposeRole::Mask);
                                    }
                                    Op::Const { .. } => {
                                        self.mark_inst(ii, ComposeRole::Const);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                self.mark_edge(bid, skip_edge);
            }
        }

        // Compute blocks currently reachable without `deleted_edges` so dead `($default & bit)`
        // tests inside the deleted `getDefaultsInvalid` skip arm are ignored (already marked Mask).
        let mut reachable_now: BTreeSet<BlockId> = BTreeSet::new();
        let mut rq: VecDeque<BlockId> = VecDeque::new();
        reachable_now.insert(BlockId(0));
        rq.push_back(BlockId(0));
        while let Some(bid) = rq.pop_front() {
            for (ek, succ) in block_edges(self.ir, bid) {
                if !self.is_edge_deleted(bid, ek) && reachable_now.insert(succ) {
                    rq.push_back(succ);
                }
            }
            if let Some(blk) = self.ir.block(bid) {
                for c in &blk.catches {
                    if reachable_now.insert(c.handler) {
                        rq.push_back(c.handler);
                    }
                }
            }
        }

        // Validate every remaining reachable `($default & bit)` test against `docs/KOTLIN.md` §6.2(d):
        // - must test a single bit `(1 << bit)` naming a real value parameter `p_idx`
        // - taken branch computes only a default expression reading earlier parameters, constants,
        //   statics, and composable calls (with no arbitrary side effects)
        // - merge block joins `p_idx` via a `Phi`
        let mut default_region_insts: BTreeSet<InstId> = BTreeSet::new();
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if self
                .inst_block
                .get(ii.index())
                .is_some_and(|bb| !reachable_now.contains(bb))
            {
                continue;
            }
            let Op::Binary {
                op: BinOp::And,
                lhs,
                rhs,
                dst,
                ..
            } = inst.op
            else {
                continue;
            };
            let Some((def_word, bit_mask)) = self.default_and_parts(lhs, rhs) else {
                continue;
            };
            if bit_mask <= 0 || (bit_mask & (bit_mask - 1)) != 0 {
                return Err(KotlinRefusal::new("compose: invalid $default bitmask"));
            }
            let bit = bit_mask.trailing_zeros() as usize;
            let p_idx = def_word * 31 + bit;
            let Some(param_slot) = self
                .slots
                .iter()
                .find(|ps| matches!(ps.kind, ParamSlotKind::ValueParam(vi) if vi == p_idx))
            else {
                return Err(KotlinRefusal::new(
                    "compose: $default bit names non-existent parameter",
                ));
            };
            let param_val = param_slot.value;

            // `dst` must be used ONLY by `If` terminators testing `dst != 0` / `dst == 0`:
            // zero or more `$dirty`-update scaffolding branches (`if (v != 0) dirty |= const`)
            // plus at most one real default-assignment branch (`if (v != 0) p = default_expr`).
            if self.value_uses.contains_key(&dst) {
                return Err(KotlinRefusal::new(
                    "compose: $default test result used outside branch",
                ));
            }
            let Some(tblocks) = self.term_uses.get(&dst).cloned() else {
                return Err(KotlinRefusal::new("compose: unused $default bitmask test"));
            };
            if tblocks.is_empty() {
                return Err(KotlinRefusal::new("compose: unused $default bitmask test"));
            }
            let mut real_default_branches = 0usize;
            for test_bb in tblocks {
                if !reachable_now.contains(&test_bb) {
                    continue;
                }
                let Some(tb) = self.ir.block(test_bb) else {
                    return Err(KotlinRefusal::new("compose: invalid default test block"));
                };
                let Terminator::If {
                    cond: cond @ (Cond::Eq | Cond::Ne),
                    lhs: tl,
                    rhs: None,
                    then_,
                    else_,
                } = tb.term
                else {
                    return Err(KotlinRefusal::new(
                        "compose: $default test is not zero comparison",
                    ));
                };
                if tl != dst {
                    return Err(KotlinRefusal::new("compose: $default test mismatch"));
                }
                let (taken_bb, skip_bb) = match cond {
                    Cond::Ne => (then_, else_),
                    Cond::Eq => (else_, then_),
                    _ => unreachable!(),
                };
                if self.is_dirty_only_default_branch(taken_bb, skip_bb)? {
                    self.dirty_default_test_bbs.insert(test_bb);
                    continue;
                }
                real_default_branches += 1;
                if real_default_branches > 1 {
                    return Err(KotlinRefusal::new(
                        "compose: $default bitmask used in multiple branches",
                    ));
                }
                self.validate_default_branch(
                    taken_bb,
                    skip_bb,
                    p_idx,
                    param_val,
                    &reachable_now,
                    &mut default_region_insts,
                )?;
            }
            if real_default_branches == 0 {
                self.mark_inst(ii, ComposeRole::Mask);
            } else {
                self.allowed_default_and_insts.insert(ii);
                default_region_insts.insert(ii);
            }
        }

        // If a defaults group (`startDefaults`..`endDefaults`) is present, verify that no
        // non-default user statements sit inside it (`docs/KOTLIN.md` §4.4, §6.2(d)).
        for (start_bb, start_ii) in start_defaults_bbs {
            self.verify_defaults_group_body(
                start_bb,
                start_ii,
                &end_defaults_bbs,
                &default_region_insts,
            )?;
        }

        Ok(())
    }

    /// Collects the exact set of blocks belonging to the `taken` branch of an `If` terminator:
    /// every block reachable from `taken_bb` without entering any block reachable from `skip_bb`
    /// (so the walk stops cleanly at the merge block even when `skip_bb` is a non-empty `else`
    /// branch such as `else if (($changed & 48) == 0) { ... }`).
    fn blocks_exclusive_to_taken(
        &self,
        taken_bb: BlockId,
        skip_bb: BlockId,
    ) -> Result<(Vec<BlockId>, BTreeSet<BlockId>), KotlinRefusal> {
        let mut from_skip: BTreeSet<BlockId> = BTreeSet::new();
        let mut q: VecDeque<BlockId> = VecDeque::new();
        from_skip.insert(skip_bb);
        q.push_back(skip_bb);
        while let Some(bid) = q.pop_front() {
            self.charge(1)?;
            for (ek, succ) in block_edges(self.ir, bid) {
                if !self.is_edge_deleted(bid, ek) && from_skip.insert(succ) {
                    q.push_back(succ);
                }
            }
        }

        let mut branch_bbs: Vec<BlockId> = Vec::new();
        let mut merge_bbs: BTreeSet<BlockId> = BTreeSet::new();
        let mut visited: BTreeSet<BlockId> = BTreeSet::new();
        if from_skip.contains(&taken_bb) {
            merge_bbs.insert(taken_bb);
            return Ok((branch_bbs, merge_bbs));
        }
        visited.insert(taken_bb);
        q.push_back(taken_bb);
        while let Some(bid) = q.pop_front() {
            self.charge(1)?;
            branch_bbs.push(bid);
            for (ek, succ) in block_edges(self.ir, bid) {
                if self.is_edge_deleted(bid, ek) {
                    continue;
                }
                if from_skip.contains(&succ) {
                    merge_bbs.insert(succ);
                } else if visited.insert(succ) {
                    q.push_back(succ);
                }
            }
        }
        Ok((branch_bbs, merge_bbs))
    }

    fn is_dirty_only_default_branch(
        &self,
        taken_bb: BlockId,
        skip_bb: BlockId,
    ) -> Result<bool, KotlinRefusal> {
        let (branch_bbs, merge_bbs) = self.blocks_exclusive_to_taken(taken_bb, skip_bb)?;
        let merge_is_dirty_only = |targets: &BTreeSet<BlockId>| -> bool {
            let mut saw_dirty_target = false;
            for &mb in targets {
                let Some(mblk) = self.ir.block(mb) else {
                    return false;
                };
                let mut saw_deleted_or_const = false;
                let mut all_ok = true;
                for &ii in &mblk.insts {
                    if self.deleted_insts.contains_key(&ii) {
                        saw_deleted_or_const = true;
                    } else if let Some(Op::Const { dst, .. }) = self.ir.inst(ii).map(|i| i.op) {
                        let feeds_deleted = !self.term_uses.contains_key(&dst)
                            && self.value_uses.get(&dst).is_some_and(|us| {
                                !us.is_empty()
                                    && us.iter().all(|u| self.deleted_insts.contains_key(u))
                            });
                        if feeds_deleted {
                            saw_deleted_or_const = true;
                        } else {
                            all_ok = false;
                            break;
                        }
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok && saw_deleted_or_const {
                    saw_dirty_target = true;
                    continue;
                }
                let mut saw_deleted_phi = false;
                for &ii in &mblk.insts {
                    if matches!(self.ir.inst(ii).map(|i| i.op), Some(Op::Phi { .. })) {
                        if self.deleted_insts.contains_key(&ii) {
                            saw_deleted_phi = true;
                        } else {
                            return false;
                        }
                    }
                }
                if saw_deleted_phi {
                    saw_dirty_target = true;
                } else {
                    return false;
                }
            }
            saw_dirty_target
        };
        if branch_bbs.is_empty() {
            // `taken_bb` is also reachable from `skip_bb` (e.g. `($default & 4) == 0 && c.changed(p) ? 256 : 128`
            // where both `($default & 4) != 0` and `!c.changed(p)` jump to the `Const(128)` block
            // feeding a deleted `Phi(256, 128)`).
            return Ok(merge_is_dirty_only(&merge_bbs));
        }
        let mut saw_deleted = false;
        let mut const_defs = Vec::new();
        for bid in branch_bbs {
            let Some(blk) = self.ir.block(bid) else {
                return Ok(false);
            };
            if matches!(blk.term, Terminator::Return(_) | Terminator::Throw(_)) {
                return Ok(false);
            }
            for &ii in &blk.insts {
                if self.deleted_insts.contains_key(&ii) {
                    saw_deleted = true;
                    continue;
                }
                if let Some(Op::Const { dst, .. }) = self.ir.inst(ii).map(|i| i.op) {
                    const_defs.push(dst);
                    continue;
                }
                return Ok(false);
            }
        }
        if saw_deleted {
            return Ok(true);
        }
        // Empty forwarding `Goto` block(s) into a shared `$dirty`-only `Const`/`Phi` merge block
        // (e.g. `if ((default & 1) != 0) goto B4 else B2; B4: goto B5; B5: Const(2) -> Phi(4, 2)`).
        if const_defs.is_empty() {
            return Ok(merge_is_dirty_only(&merge_bbs));
        }
        // If the branch only loads constants (e.g., `256` in `($default & 4) == 0 && changed(p) ? 512 : 256`),
        // it is a `$dirty`-only branch iff every loaded constant feeds ONLY deleted instructions!
        let all_feed_deleted = const_defs.iter().all(|d| {
            !self.term_uses.contains_key(d)
                && self.value_uses.get(d).is_some_and(|us| {
                    !us.is_empty() && us.iter().all(|u| self.deleted_insts.contains_key(u))
                })
        });
        Ok(all_feed_deleted)
    }

    fn default_and_parts(&self, lhs: ValueId, rhs: ValueId) -> Option<(usize, i32)> {
        if let Some(w) = self.default_params.iter().position(|&d| d == lhs) {
            return ir_const_i32(self.ir, rhs).map(|m| (w, m));
        }
        if let Some(w) = self.default_params.iter().position(|&d| d == rhs) {
            return ir_const_i32(self.ir, lhs).map(|m| (w, m));
        }
        None
    }

    /// Validates that the taken branch of `if (($default & (1 << p_idx)) != 0)` computes a valid
    /// default expression per `docs/KOTLIN.md` §6.2(d) (reading only earlier parameters,
    /// receivers/context params, constants, statics, and composable calls; no arbitrary writes or
    /// side-effecting non-default statements) and joins into a `Phi` with `param_val`.
    fn validate_default_branch(
        &self,
        taken_bb: BlockId,
        skip_bb: BlockId,
        p_idx: usize,
        param_val: ValueId,
        reachable_now: &BTreeSet<BlockId>,
        default_region_insts: &mut BTreeSet<InstId>,
    ) -> Result<(), KotlinRefusal> {
        let mut allowed_vals: BTreeSet<ValueId> = BTreeSet::new();
        allowed_vals.extend(&self.composer_vals);
        allowed_vals.extend(&self.mask_vals);
        for ps in &self.slots {
            let earlier = match ps.kind {
                ParamSlotKind::Context(_)
                | ParamSlotKind::ExtensionReceiver
                | ParamSlotKind::DispatchReceiver => true,
                ParamSlotKind::ValueParam(vi) => vi < p_idx,
                ParamSlotKind::LambdaParam(li) => li < p_idx,
            };
            if earlier {
                allowed_vals.insert(ps.value);
            }
        }
        // Also allow values produced by earlier default phis for earlier parameters using a linear
        // worklist over `self.value_uses` (handles chained default Phis regardless of InstId order
        // in O(N) time and fuel-charged).
        let mut allowed_work: Vec<ValueId> = allowed_vals.iter().copied().collect();
        while let Some(v) = allowed_work.pop() {
            self.charge(1)?;
            let Some(uses) = self.value_uses.get(&v) else {
                continue;
            };
            for &ii in uses {
                if let Some(Op::Phi { dst, .. }) = self.ir.inst(ii).map(|i| i.op) {
                    if allowed_vals.insert(dst) {
                        allowed_work.push(dst);
                    }
                }
            }
        }

        // Collect blocks strictly inside the taken branch (stopping at any merge block reachable
        // from `skip_bb`).
        let (branch_bbs, merge_bbs) = self.blocks_exclusive_to_taken(taken_bb, skip_bb)?;
        for &bid in &branch_bbs {
            let Some(blk) = self.ir.block(bid) else {
                return Err(KotlinRefusal::new("compose: invalid default branch block"));
            };
            if matches!(blk.term, Terminator::Return(_) | Terminator::Throw(_)) {
                return Err(KotlinRefusal::new("compose: default branch exits method"));
            }
        }

        // Pre-collect all SSA values defined within `branch_bbs` (and newly allocated objects) so
        // asymmetric internal diamonds (e.g. `if (cond) a() else { x(); b() }` merging at a Phi)
        // are not falsely rejected by BFS block-visit order.
        let mut local_defs: BTreeSet<ValueId> = BTreeSet::new();
        let mut local_new_objs: BTreeSet<ValueId> = BTreeSet::new();
        for &bid in &branch_bbs {
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            for &ii in &blk.insts {
                if let Some(inst) = self.ir.inst(ii) {
                    if let Some(d) = inst.op.dst() {
                        local_defs.insert(d);
                    }
                    if let Op::NewInstance { dst, .. } = inst.op {
                        local_new_objs.insert(dst);
                    }
                }
            }
        }

        let kp = self.cx.kotlin();
        let s = self.cx.program().symbols();
        for &bid in &branch_bbs {
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            for &ii in &blk.insts {
                if self.deleted_insts.contains_key(&ii) {
                    continue;
                }
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                // Reject side-effecting writes inside a default branch.
                match inst.op {
                    Op::StaticPut { .. }
                    | Op::ArrayPut { .. }
                    | Op::MonitorEnter { .. }
                    | Op::MonitorExit { .. } => {
                        return Err(KotlinRefusal::new(
                            "compose: default expression has disallowed side effect",
                        ));
                    }
                    Op::InstancePut { obj, .. } => {
                        // Only allow storing into a newly allocated object created inside this
                        // default expression (never mutating an external/captured object).
                        if !local_new_objs.contains(&obj) {
                            return Err(KotlinRefusal::new(
                                "compose: default expression mutates external object",
                            ));
                        }
                    }
                    Op::Invoke {
                        dst,
                        target: InvokeTarget::Method(callee),
                        kind,
                        args,
                    } => {
                        // A void non-constructor, non-composable call inside a default branch is
                        // a side-effecting statement (e.g. `if (($default & 1) != 0) sideEffect()`),
                        // not a value-producing default expression (`docs/KOTLIN.md` §6.2(d))!
                        // Allow Compose scaffolding calls (`startReplaceGroup`/`endReplaceGroup`/
                        // `updateRememberedValue`/`traceEvent*`) that are analysed in later phases,
                        // and `StringBuilder.append` on a locally-allocated `StringBuilder`.
                        let is_ctor = kind == InvokeKind::Direct
                            && s.get_string(s.method(callee).name) == Some("<init>");
                        let is_comp_callee = kp.facts().is_composable(callee)
                            || kp.library().method(callee).is_some()
                            || self.roles.is_composable_lambda_factory(callee);
                        let is_compose_scaffolding =
                            self.roles.start_replace_group.contains(&callee)
                                || self.roles.end_replace_group.contains(&callee)
                                || self.roles.update_remembered_value.contains(&callee)
                                || self.roles.trace_event_start.contains(&callee)
                                || self.roles.trace_event_end.contains(&callee);
                        let is_local_sb_append = s.type_desc(s.method(callee).class)
                            == "Ljava/lang/StringBuilder;"
                            && s.get_string(s.method(callee).name) == Some("append")
                            && self
                                .ir
                                .operands_of(args)
                                .first()
                                .is_some_and(|obj| local_new_objs.contains(obj));
                        if dst.is_none()
                            && !is_ctor
                            && !is_comp_callee
                            && !is_compose_scaffolding
                            && !is_local_sb_append
                        {
                            return Err(KotlinRefusal::new(
                                "compose: default branch contains non-default statement",
                            ));
                        }
                    }
                    _ => {}
                }
                // Check every operand comes from earlier params, constants, statics, or local defs
                // within the default expression (never a later parameter or unrelated user local).
                // For `Op::Phi`, ignore dead operands on deleted edges or unreachable blocks
                // (e.g. a shared `$dirty &= ~mask` tail reached from the deleted `getDefaultsInvalid`
                // skip branch as well as the real default branch).
                let check_operand = |u: ValueId| -> Result<(), KotlinRefusal> {
                    let is_const_or_static = matches!(
                        ir_def_op(self.ir, u),
                        Some(Op::Const { .. } | Op::StaticGet { .. })
                    );
                    if !allowed_vals.contains(&u) && !local_defs.contains(&u) && !is_const_or_static
                    {
                        return Err(KotlinRefusal::new(
                            "compose: default expression reads disallowed value",
                        ));
                    }
                    Ok(())
                };
                if let Op::Phi { args, .. } = inst.op {
                    let ops = self.ir.operands_of(args);
                    if ops.len() == blk.preds.len() {
                        for (pred, &u) in blk.preds.iter().zip(ops) {
                            if !reachable_now.contains(&pred.block)
                                || self.is_edge_deleted(pred.block, pred.edge)
                            {
                                continue;
                            }
                            check_operand(u)?;
                        }
                    } else {
                        for &u in ops {
                            check_operand(u)?;
                        }
                    }
                } else {
                    for u in self.ir.uses_of(inst) {
                        check_operand(u)?;
                    }
                }
                if let Some(d) = inst.op.dst() {
                    local_defs.insert(d);
                }
                default_region_insts.insert(ii);
            }
        }

        // Mark merge `Phi`s joining `param_val` with the default value in `merge_bbs`.
        for merge_bb in merge_bbs {
            if let Some(sb) = self.ir.block(merge_bb) {
                for &ii in &sb.insts {
                    if let Some(Op::Phi { args, .. }) = self.ir.inst(ii).map(|i| i.op) {
                        if self.ir.operands_of(args).contains(&param_val) {
                            default_region_insts.insert(ii);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn verify_defaults_group_body(
        &self,
        start_bb: BlockId,
        start_ii: InstId,
        end_defaults_bbs: &BTreeSet<(BlockId, InstId)>,
        default_region_insts: &BTreeSet<InstId>,
    ) -> Result<(), KotlinRefusal> {
        let mut visited: BTreeSet<BlockId> = BTreeSet::new();
        let mut queue: VecDeque<(BlockId, bool)> = VecDeque::new();
        visited.insert(start_bb);
        queue.push_back((start_bb, true));

        while let Some((bid, is_start)) = queue.pop_front() {
            self.charge(1)?;
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            let mut active = !is_start;
            let mut hit_end = false;
            for &ii in &blk.insts {
                if is_start && ii == start_ii {
                    active = true;
                    continue;
                }
                if !active {
                    continue;
                }
                if end_defaults_bbs.contains(&(bid, ii)) {
                    hit_end = true;
                    break;
                }
                if self.deleted_insts.contains_key(&ii) || default_region_insts.contains(&ii) {
                    continue;
                }
                if let Some(inst) = self.ir.inst(ii) {
                    // Allow pure constants and Phis used by defaults/scaffolding.
                    if matches!(inst.op, Op::Const { .. } | Op::Phi { .. }) {
                        continue;
                    }
                    return Err(KotlinRefusal::new(
                        "compose: defaults group contains non-default statement",
                    ));
                }
            }
            if hit_end {
                continue;
            }
            for (ek, succ) in block_edges(self.ir, bid) {
                if !self.is_edge_deleted(bid, ek) && visited.insert(succ) {
                    queue.push_back((succ, false));
                }
            }
        }
        Ok(())
    }

    fn analyze_trace(&mut self) -> Result<(), KotlinRefusal> {
        for (bi, b) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            let Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } = b.term
            else {
                continue;
            };
            let Some(def_ii) = self.ir.value(lhs).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(tm),
                ..
            }) = self.ir.inst(def_ii).map(|i| i.op)
            else {
                continue;
            };
            if !self.roles.is_trace_in_progress.contains(&tm) {
                continue;
            }
            self.mark_inst(def_ii, ComposeRole::IsTraceInProgress);
            let (taken_edge, taken_bb) = match cond {
                Cond::Ne => (EdgeKind::IfTrue, then_),
                Cond::Eq => (EdgeKind::IfFalse, else_),
                _ => continue,
            };
            let blk = self
                .ir
                .block(taken_bb)
                .ok_or_else(|| KotlinRefusal::new("compose: missing trace block"))?;
            let mut saw_trace = false;
            for &ii in &blk.insts {
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                match inst.op {
                    Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        args,
                        ..
                    } if self.roles.trace_event_start.contains(&cm) => {
                        let ops = self.ir.operands_of(args);
                        let key_v = *ops.first().ok_or_else(|| {
                            KotlinRefusal::new("compose: non-constant traceEventStart key")
                        })?;
                        let key = if let Some(k) = ir_const_i32(self.ir, key_v) {
                            k
                        } else if let Some(phi_ii) = self.ir.value(key_v).and_then(|v| v.def.inst())
                        {
                            if let Some(Op::Phi { args: phi_args, .. }) =
                                self.ir.inst(phi_ii).map(|i| i.op)
                            {
                                let phi_ops = self.ir.operands_of(phi_args);
                                let first_k =
                                    phi_ops.first().and_then(|&o| ir_const_i32(self.ir, o));
                                if let Some(k) = first_k {
                                    if phi_ops.iter().all(|&o| ir_const_i32(self.ir, o) == Some(k))
                                    {
                                        self.mark_inst(phi_ii, ComposeRole::Const);
                                        k
                                    } else {
                                        return Err(KotlinRefusal::new(
                                            "compose: non-constant traceEventStart key",
                                        ));
                                    }
                                } else {
                                    return Err(KotlinRefusal::new(
                                        "compose: non-constant traceEventStart key",
                                    ));
                                }
                            } else {
                                return Err(KotlinRefusal::new(
                                    "compose: non-constant traceEventStart key",
                                ));
                            }
                        } else {
                            return Err(KotlinRefusal::new(
                                "compose: non-constant traceEventStart key",
                            ));
                        };
                        if let Some(rk) = self.restart_key {
                            if key != rk {
                                return Err(KotlinRefusal::new("compose: trace key mismatch"));
                            }
                        }
                        self.mark_inst(ii, ComposeRole::TraceEventStart);
                        saw_trace = true;
                    }
                    Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    } if self.roles.trace_event_end.contains(&cm) => {
                        self.mark_inst(ii, ComposeRole::TraceEventEnd);
                        saw_trace = true;
                    }
                    Op::Const { .. } => {
                        self.mark_inst(ii, ComposeRole::Const);
                    }
                    _ => {
                        return Err(KotlinRefusal::new(
                            "compose: unexpected instruction in trace block",
                        ));
                    }
                }
            }
            if !saw_trace {
                return Err(KotlinRefusal::new("compose: empty trace block"));
            }
            self.mark_edge(bid, taken_edge);
        }
        Ok(())
    }

    /// Identifies `changed`/`changedInstance` calls that belong to a `remember` key test
    /// (rather than `$dirty` building), so `$dirty` propagation does not swallow them.
    fn find_remember_changed_insts(&self) -> Result<BTreeSet<InstId>, KotlinRefusal> {
        let mut out = BTreeSet::new();
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            let Op::Invoke {
                dst: Some(dst),
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            if !self.roles.is_changed(m)
                || !self
                    .ir
                    .operands_of(args)
                    .first()
                    .is_some_and(|v| self.composer_vals.contains(v))
            {
                continue;
            }
            if self.changed_feeds_remember(dst)? {
                out.insert(ii);
            }
        }
        Ok(out)
    }

    fn changed_feeds_remember(&self, v: ValueId) -> Result<bool, KotlinRefusal> {
        // Check if `v` reaches an `Or` with a boolean / intrinsic test, or reaches an `If` whose
        // body checks `Empty` / calls `updateRememberedValue` (not `dirty |= 4/2`).
        let mut work = vec![v];
        let mut seen = BTreeSet::new();
        while let Some(cur) = work.pop() {
            if !seen.insert(cur) {
                continue;
            }
            self.charge(1)?;
            if let Some(uses) = self.value_uses.get(&cur) {
                for &ui in uses {
                    if let Some(Op::Binary {
                        op: BinOp::Or, dst, ..
                    }) = self.ir.inst(ui).map(|i| i.op)
                    {
                        work.push(dst);
                    }
                }
            }
            if let Some(tblocks) = self.term_uses.get(&cur) {
                for &tb in tblocks {
                    if self.branch_checks_remember_empty(tb) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    fn branch_checks_remember_empty(&self, test_bb: BlockId) -> bool {
        let Some(b) = self.ir.block(test_bb) else {
            return false;
        };
        let Terminator::If { then_, else_, .. } = b.term else {
            return false;
        };
        for succ in [then_, else_] {
            if let Some(sb) = self.ir.block(succ) {
                for &ii in &sb.insts {
                    if let Some(inst) = self.ir.inst(ii) {
                        match inst.op {
                            Op::Invoke {
                                target: InvokeTarget::Method(m),
                                ..
                            } if self.roles.get_empty.contains(&m)
                                || self.roles.update_remembered_value.contains(&m) =>
                            {
                                return true;
                            }
                            Op::StaticGet {
                                field: FieldTarget::Field(f),
                                ..
                            } if self.roles.empty_fields.contains(&f) => {
                                return true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        false
    }

    /// Detects whether `And(lhs, rhs)` at `ii` is an intrinsic `remember` test
    /// `($dirty_w & (7 << s)) == (2 << s)` (distinguished from `($dirty >> 3) & 0xe` mask
    /// forwarding into a composable call, whose result is NOT compared by an `If`!).
    fn is_intrinsic_remember_and(&self, ii: InstId, lhs: ValueId, rhs: ValueId) -> bool {
        let Some(dst) = self.ir.inst(ii).and_then(|i| i.op.dst()) else {
            return false;
        };
        if self.value_uses.contains_key(&dst) {
            return false;
        }
        let Some(tblocks) = self.term_uses.get(&dst) else {
            return false;
        };
        if tblocks.len() != 1 {
            return false;
        }
        let Some(mask) = ir_const_i32(self.ir, rhs).or_else(|| ir_const_i32(self.ir, lhs)) else {
            return false;
        };
        let src = if ir_const_i32(self.ir, rhs).is_some() {
            lhs
        } else {
            rhs
        };
        if !self.dirty_word_of.contains_key(&src) {
            return false;
        }
        // Check if `mask` is `7 << (3*j + 1)` for `0 <= j < 10` (i.e. 0xe, 0x70, 0x380, ...)
        // AND the sole terminator compares `dst` against a constant (`2 << s` or another
        // constant — invalid intrinsic masks will be caught and refused in `parse_intrinsic_diamond`).
        let is_slot_mask = (0..10).any(|j| mask == (7i32 << (3 * j + 1)));
        if !is_slot_mask {
            return false;
        }
        tblocks
            .first()
            .and_then(|&tb| self.ir.block(tb))
            .is_some_and(|b| {
                matches!(
                    b.term,
                    Terminator::If {
                        cond: Cond::Eq | Cond::Ne,
                        lhs: tl,
                        rhs: Some(tr),
                        ..
                    } if (tl == dst && ir_const_i32(self.ir, tr).is_some())
                        || (tr == dst && ir_const_i32(self.ir, tl).is_some())
                )
            })
    }

    fn is_default_param_and(&self, lhs: ValueId, rhs: ValueId) -> bool {
        (self.default_params.contains(&lhs) && ir_const_i32(self.ir, rhs).is_some())
            || (self.default_params.contains(&rhs) && ir_const_i32(self.ir, lhs).is_some())
    }

    fn feeds_only_dirty_or_mask(&self, v: ValueId) -> bool {
        // Check if `v`'s `If` branch ONLY does `dirty |= const` (a `$dirty` update from `$default`,
        // like `if ((default & 1) != 0) dirty |= 6`), vs assigning a real parameter `p = default_expr`.
        let Some(tblocks) = self.term_uses.get(&v) else {
            return false;
        };
        if tblocks.len() != 1 {
            return false;
        }
        let Some(&tb) = tblocks.first() else {
            return false;
        };
        let Some(b) = self.ir.block(tb) else {
            return false;
        };
        let Terminator::If { then_, else_, .. } = b.term else {
            return false;
        };
        // If either branch ONLY contains a `BinOp::Or` with a mask value (plus optional constants),
        // it's a `$dirty` update — NEVER treat a constant-only default block (`p = const`) as a
        // `$dirty` update!
        let is_dirty_update_block = |bid: BlockId| -> bool {
            self.ir.block(bid).is_some_and(|blk| {
                let mut saw_or = false;
                let all_ok = blk
                    .insts
                    .iter()
                    .all(|&ii| match self.ir.inst(ii).map(|i| i.op) {
                        Some(Op::Binary {
                            op: BinOp::Or,
                            lhs,
                            rhs,
                            ..
                        }) if self.mask_vals.contains(&lhs) || self.mask_vals.contains(&rhs) => {
                            saw_or = true;
                            true
                        }
                        Some(Op::Const { .. }) => true,
                        _ => false,
                    });
                all_ok && saw_or
            })
        };
        is_dirty_update_block(then_) || is_dirty_update_block(else_)
    }

    fn is_const_int_phi(&self, v: ValueId) -> bool {
        let Some(Op::Phi { args, .. }) = ir_def_op(self.ir, v) else {
            return false;
        };
        let ops = self.ir.operands_of(*args);
        !ops.is_empty() && ops.iter().all(|&o| ir_const_i32(self.ir, o).is_some())
    }

    fn combine_dirty_word(&self, lhs: ValueId, rhs: ValueId) -> Option<usize> {
        let rhs_neutral = ir_const_i32(self.ir, rhs).is_some()
            || self.is_const_int_phi(rhs)
            || (self.mask_vals.contains(&rhs) && !self.dirty_word_of.contains_key(&rhs));
        let lhs_neutral = ir_const_i32(self.ir, lhs).is_some()
            || self.is_const_int_phi(lhs)
            || (self.mask_vals.contains(&lhs) && !self.dirty_word_of.contains_key(&lhs));
        match (
            self.dirty_word_of.get(&lhs).copied(),
            self.dirty_word_of.get(&rhs).copied(),
        ) {
            (Some(w), None) if rhs_neutral => Some(w),
            (None, Some(w)) if lhs_neutral => Some(w),
            (Some(a), Some(b)) if a == b => Some(a),
            _ => None,
        }
    }

    fn is_stable_field(&self, f: dexrs_model::FieldId) -> bool {
        let s = self.cx.program().symbols();
        let sym = s.field(f);
        if s.type_desc(sym.ty) != "I" {
            return false;
        }
        if s.get_string(sym.name) == Some("$stable") {
            return true;
        }
        // Obfuscated `$stable`: `public static final int` field on a Kotlin class not declared in
        // metadata.
        if let Some(cid) = self.cx.program().class_id(sym.class) {
            if self.cx.kotlin().is_kotlin_class(cid) && self.cx.kotlin().decl_of_field(f).is_none()
            {
                if let Some(def) = self.cx.program().get_class_by_id(cid) {
                    return def.fields.iter().any(|fd| {
                        fd.id == f && fd.is_static && fd.access.is_public() && fd.access.is_final()
                    });
                }
            }
        }
        false
    }

    fn is_stable_field_read(&self, v: ValueId) -> bool {
        matches!(
            ir_def_op(self.ir, v),
            Some(Op::StaticGet {
                field: FieldTarget::Field(f),
                ..
            }) if self.is_stable_field(*f)
        )
    }

    fn feeds_only_mask_or_call(&self, v: ValueId) -> bool {
        if self.term_uses.contains_key(&v) {
            return false;
        }
        let Some(uses) = self.value_uses.get(&v) else {
            return false;
        };
        !uses.is_empty()
            && uses.iter().all(|&ui| match self.ir.inst(ui).map(|i| i.op) {
                Some(Op::Binary {
                    op: BinOp::Shl | BinOp::Shr | BinOp::Or | BinOp::And,
                    ..
                }) => true,
                Some(Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    ..
                }) => self.cx.kotlin().facts().is_composable(cm),
                _ => false,
            })
    }

    fn analyze_remembers(&mut self) -> Result<(), KotlinRefusal> {
        let rem_insts: Vec<(InstId, ValueId, CodeUnit)> = self
            .ir
            .insts
            .iter()
            .enumerate()
            .filter_map(|(idx, inst)| {
                let Op::Invoke {
                    dst: Some(dst),
                    target: InvokeTarget::Method(m),
                    ..
                } = inst.op
                else {
                    return None;
                };
                self.roles.remembered_value.contains(&m).then_some((
                    InstId(u32::try_from(idx).ok()?),
                    dst,
                    inst.at,
                ))
            })
            .collect();

        for (rem_ii, it_val, rem_at) in rem_insts {
            self.charge(1)?;
            let rem_bb = *self
                .inst_block
                .get(rem_ii.index())
                .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;

            self.mark_inst(rem_ii, ComposeRole::RememberedValue);

            // Find the Empty comparison block (`if (it_val == Composer.Empty)`), which is either
            // `rem_bb` itself (for `remember { calc }`) or the false branch of `if (!invalid)` in
            // `rem_bb` (for `remember(k..) { calc }`). Any `rememberedValue()` that does not match
            // the `remember` row (e.g. inlined `Layout` `areEqual(rememberedValue(), hash)`) is
            // refused per `docs/KOTLIN.md` §6.2(b)/(e).
            let (invalid_val, empty_bb) = self.find_remember_empty_test(rem_bb, it_val)?;

            // Collect and validate keys from `invalid_val` (if present).
            let mut keys = Vec::new();
            if let Some(inv_v) = invalid_val {
                self.parse_remember_invalid(inv_v, &mut keys)?;
            }

            // In `empty_bb`, mark `Composer.Companion` / `getEmpty()` and the cached-path edge.
            let eb = self
                .ir
                .block(empty_bb)
                .ok_or_else(|| KotlinRefusal::new("compose: remember: missing empty block"))?;
            let Terminator::If {
                cond,
                lhs,
                rhs: Some(rhs),
                then_,
                else_,
            } = eb.term
            else {
                return Err(KotlinRefusal::new(
                    "compose: remember: missing Empty comparison",
                ));
            };
            let empty_val = if lhs == it_val {
                rhs
            } else if rhs == it_val {
                lhs
            } else {
                return Err(KotlinRefusal::new(
                    "compose: remember: Empty comparison mismatch",
                ));
            };
            self.mark_empty_chain(empty_val)?;

            let (calc_bb, cached_edge, cached_bb) = match cond {
                Cond::Eq => (then_, EdgeKind::IfFalse, else_),
                Cond::Ne => (else_, EdgeKind::IfTrue, then_),
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: unexpected Empty condition",
                    ));
                }
            };
            self.mark_edge(empty_bb, cached_edge);
            let _ = cached_bb;

            // Find `updateRememberedValue` reachable from `calc_bb`.
            let update_at = self.find_and_mark_update_remembered(calc_bb)?;

            self.remembers.push(RememberSite {
                remembered_at: rem_at,
                update_at,
                keys,
            });
        }
        Ok(())
    }

    fn find_remember_empty_test(
        &mut self,
        rem_bb: BlockId,
        it_val: ValueId,
    ) -> Result<(Option<ValueId>, BlockId), KotlinRefusal> {
        let mut cur = rem_bb;
        let mut visited: BTreeSet<BlockId> = BTreeSet::new();
        for _ in 0..16 {
            self.charge(1)?;
            if !visited.insert(cur) {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised cache control flow",
                ));
            }
            let b = self
                .ir
                .block(cur)
                .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
            match b.term {
                Terminator::If {
                    lhs,
                    rhs: Some(rhs),
                    ..
                } if lhs == it_val || rhs == it_val => return Ok((None, cur)),
                Terminator::If {
                    cond,
                    lhs,
                    rhs: None,
                    then_,
                    else_,
                } => {
                    let empty_bb = match cond {
                        Cond::Eq => then_,
                        Cond::Ne => else_,
                        _ => {
                            return Err(KotlinRefusal::new(
                                "compose: remember: unexpected invalid test",
                            ));
                        }
                    };
                    return Ok((Some(lhs), empty_bb));
                }
                Terminator::Goto(next) => {
                    cur = next;
                }
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: unrecognised cache control flow",
                    ));
                }
            }
        }
        Err(KotlinRefusal::new(
            "compose: remember: unrecognised cache control flow",
        ))
    }

    fn mark_empty_chain(&mut self, empty_val: ValueId) -> Result<(), KotlinRefusal> {
        let Some(ii) = self.ir.value(empty_val).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new("compose: remember: missing Empty def"));
        };
        match self.ir.inst(ii).map(|i| i.op) {
            Some(Op::StaticGet {
                field: FieldTarget::Field(f),
                ..
            }) if self.roles.empty_fields.contains(&f) => {
                self.mark_inst(ii, ComposeRole::Empty);
                Ok(())
            }
            Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            }) if self.roles.get_empty.contains(&m) => {
                self.mark_inst(ii, ComposeRole::Empty);
                if let Some(&recv) = self.ir.operands_of(args).first() {
                    if let Some(rii) = self.ir.value(recv).and_then(|v| v.def.inst()) {
                        if let Some(Op::StaticGet {
                            field: FieldTarget::Field(f),
                            ..
                        }) = self.ir.inst(rii).map(|i| i.op)
                        {
                            if self.roles.empty_fields.contains(&f) {
                                self.mark_inst(rii, ComposeRole::Empty);
                            }
                        }
                    }
                }
                Ok(())
            }
            _ => Err(KotlinRefusal::new(
                "compose: remember: Empty value not from Composer.Empty",
            )),
        }
    }

    fn parse_remember_invalid(
        &mut self,
        root: ValueId,
        keys: &mut Vec<RememberKeySpec>,
    ) -> Result<(), KotlinRefusal> {
        // Explicit iterative worklist (pushing `rhs` then `lhs` to preserve left-to-right
        // evaluation order), rejecting shared/DAG `Or` nodes, cycles, or >256 nodes.
        let mut stack: Vec<ValueId> = vec![root];
        let mut visited: BTreeSet<ValueId> = BTreeSet::new();
        while let Some(v) = stack.pop() {
            self.charge(1)?;
            if !visited.insert(v) || visited.len() > 256 {
                return Err(KotlinRefusal::new(
                    "compose: remember: invalidation condition too complex or shared",
                ));
            }
            // Constant false (`0`) means `remember { calc }` (0 keys).
            if ir_const_i32(self.ir, v) == Some(0) {
                continue;
            }
            let Some(ii) = self.ir.value(v).and_then(|val| val.def.inst()) else {
                return Err(KotlinRefusal::new(
                    "compose: remember: invalid key condition",
                ));
            };
            let Some(inst) = self.ir.inst(ii) else {
                return Err(KotlinRefusal::new(
                    "compose: remember: invalid key condition",
                ));
            };
            match inst.op {
                // Bitwise OR combining multiple key tests in evaluation order: `t1 | t2`.
                Op::Binary {
                    op: BinOp::Or,
                    lhs,
                    rhs,
                    ..
                } => {
                    self.mark_inst(ii, ComposeRole::Mask);
                    self.remember_scaffolding_ats.insert(inst.at);
                    stack.push(rhs);
                    stack.push(lhs);
                }
                // Keyed test: `c.changed(k)` or `c.changedInstance(k)`.
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } if self.roles.is_changed(m)
                    && self
                        .ir
                        .operands_of(args)
                        .first()
                        .is_some_and(|r| self.composer_vals.contains(r)) =>
                {
                    self.mark_inst(ii, ComposeRole::RememberKey);
                    self.remember_scaffolding_ats.insert(inst.at);
                    keys.push(RememberKeySpec::Keyed { at: inst.at });
                }
                // Phi joining `1` and `0` from:
                // - Compose 1.6 single diamond: `if ((dirty_w & (7 << s)) == (2 << s)) 1 else 0`,
                // - Compose 1.7+ strong-skipping compound test (stable/uncertain):
                //   `(((dirty_w & (0xE << 3j)) ^ (6 << 3j)) > (4 << 3j) && c.changed*(param))
                //    || ((dirty_w & (6 << 3j)) == (4 << 3j))`, or
                // - Compose 1.7+ strong-skipping unstable test:
                //   `((dirty_w & (7 << s)) == (2 << s))
                //    || ((dirty_w & (4 << s)) != 0 && c.changed*(param))`.
                Op::Phi { args, .. } => {
                    let ops = self.ir.operands_of(args);
                    if (2..=4).contains(&ops.len())
                        && ops
                            .iter()
                            .all(|&o| matches!(ir_const_i32(self.ir, o), Some(0 | 1)))
                    {
                        let phi_bb = *self.inst_block.get(ii.index()).ok_or_else(|| {
                            KotlinRefusal::new("compose: remember: invalid block")
                        })?;
                        self.mark_inst(ii, ComposeRole::Mask);
                        self.remember_scaffolding_ats.insert(inst.at);
                        self.parse_intrinsic_phi(phi_bb, args, keys)?;
                    } else {
                        return Err(KotlinRefusal::new(
                            "compose: remember: unrecognised phi in invalid condition",
                        ));
                    }
                }
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: unrecognised invalidation test",
                    ));
                }
            }
        }
        Ok(())
    }

    fn record_remember_at(&mut self, ii: InstId) {
        if let Some(inst) = self.ir.inst(ii) {
            self.remember_scaffolding_ats.insert(inst.at);
        }
    }

    /// Parses the CFG diamond feeding a boolean `Phi(1, 0)` in `phi_bb`:
    /// - Compose 1.6 single diamond (`2` arms from one `test_bb`):
    ///   `if ((dirty_w & (7 << s)) == (2 << s)) 1 else 0`
    /// - Compose 1.7+ / Kotlin 2.0+ strong-skipping compound test (`3` arms from `mask2_bb` +
    ///   `changed_bb`):
    ///   `(((dirty_w & (0xE << 3j)) ^ (6 << 3j)) > (4 << 3j) && c.changed*(param))
    ///    || ((dirty_w & (6 << 3j)) == (4 << 3j))`
    /// - Compose 1.7+ strong-skipping unstable test (`4` arms from `mask1_bb` + `bit2_bb` +
    ///   `changed_bb`):
    ///   `((dirty_w & (7 << s)) == (2 << s)) || ((dirty_w & (4 << s)) != 0 && c.changed*(param))`
    fn parse_intrinsic_phi(
        &mut self,
        phi_bb: BlockId,
        phi_args: dexrs_ir::Operands,
        keys: &mut Vec<RememberKeySpec>,
    ) -> Result<(), KotlinRefusal> {
        let arms = self.unwind_phi_arms(phi_bb, phi_args)?;
        match arms.as_slice() {
            [arm0, arm1] if arm0.0 == arm1.0 => {
                self.parse_intrinsic_diamond_arms([*arm0, *arm1], keys)
            }
            [arm0, arm1, arm2] => {
                self.parse_strong_skipping_compound_arms([*arm0, *arm1, *arm2], keys)
            }
            [arm0, arm1, arm2, arm3] => {
                self.parse_strong_skipping_unstable_arms([*arm0, *arm1, *arm2, *arm3], keys)
            }
            _ => Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            )),
        }
    }

    /// Unwinds incoming edges of `phi_bb` through at most 2 pure constant-loading / forwarding
    /// `Goto` blocks into `(if_bb, edge_from_if_bb, const_val)` arms.
    fn unwind_phi_arms(
        &self,
        phi_bb: BlockId,
        phi_args: dexrs_ir::Operands,
    ) -> Result<Vec<(BlockId, EdgeKind, i32)>, KotlinRefusal> {
        let phi_blk = self
            .ir
            .block(phi_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        let phi_ops = self.ir.operands_of(phi_args);
        if phi_ops.len() != phi_blk.preds.len() {
            return Err(KotlinRefusal::new(
                "compose: remember: malformed intrinsic phi",
            ));
        }

        let is_pure_goto = |bb: BlockId, expected_target: BlockId| -> bool {
            let Some(blk) = self.ir.block(bb) else {
                return false;
            };
            blk.term == Terminator::Goto(expected_target)
                && blk.catches.is_empty()
                && blk.insts.iter().all(|&ii| {
                    self.deleted_insts.contains_key(&ii)
                        || matches!(
                            self.ir.inst(ii).map(|i| i.op),
                            Some(Op::Const { .. } | Op::Phi { .. })
                        )
                })
        };

        let mut arms: Vec<(BlockId, EdgeKind, i32)> = Vec::with_capacity(4);
        for (pred, &op_v) in phi_blk.preds.iter().zip(phi_ops) {
            let cval = ir_const_i32(self.ir, op_v)
                .ok_or_else(|| KotlinRefusal::new("compose: remember: non-const intrinsic phi"))?;
            let p_blk = self
                .ir
                .block(pred.block)
                .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid pred block"))?;
            if matches!(p_blk.term, Terminator::If { .. }) {
                arms.push((pred.block, pred.edge, cval));
            } else if is_pure_goto(pred.block, phi_bb)
                && !p_blk.preds.is_empty()
                && p_blk.preds.len() <= 2
            {
                for gp in &p_blk.preds {
                    let gp_blk = self.ir.block(gp.block).ok_or_else(|| {
                        KotlinRefusal::new("compose: remember: invalid pred block")
                    })?;
                    if matches!(gp_blk.term, Terminator::If { .. }) {
                        arms.push((gp.block, gp.edge, cval));
                    } else if is_pure_goto(gp.block, pred.block) && gp_blk.preds.len() == 1 {
                        if let Some(ggp) = gp_blk.preds.first() {
                            if matches!(
                                self.ir.block(ggp.block).map(|b| b.term),
                                Some(Terminator::If { .. })
                            ) {
                                arms.push((ggp.block, ggp.edge, cval));
                                continue;
                            }
                        }
                        return Err(KotlinRefusal::new(
                            "compose: remember: missing intrinsic test",
                        ));
                    } else {
                        return Err(KotlinRefusal::new(
                            "compose: remember: missing intrinsic test",
                        ));
                    }
                }
            } else {
                return Err(KotlinRefusal::new(
                    "compose: remember: missing intrinsic test",
                ));
            }
        }
        Ok(arms)
    }

    /// Checks whether every instruction use of an intrinsic `And` value `and_v` (other than
    /// `allowed_inst`, e.g. `xor_ii` in Compose 1.7+) is strictly a Compose `$dirty`/`$changed`
    /// forwarding mask (including pure bitwise chains like `(and_v << 3) | 0x30`) or a composable
    /// call's `$changed` slot (never a user expression or a second `remember` test).
    /// Collects any intermediate bitwise `$changed`-forwarding instructions into `extra_masks` so
    /// the caller marks them `ComposeRole::Mask` once the intrinsic test validates.
    fn is_safe_intrinsic_and_uses(
        &self,
        and_v: ValueId,
        allowed_inst: Option<InstId>,
        extra_masks: &mut Vec<(InstId, ValueId)>,
    ) -> bool {
        let mut visited: BTreeSet<ValueId> = BTreeSet::new();
        visited.insert(and_v);
        self.check_intrinsic_and_uses_rec(and_v, allowed_inst, 0, &mut visited, extra_masks)
    }

    fn check_intrinsic_and_uses_rec(
        &self,
        val: ValueId,
        allowed_inst: Option<InstId>,
        depth: usize,
        visited: &mut BTreeSet<ValueId>,
        extra_masks: &mut Vec<(InstId, ValueId)>,
    ) -> bool {
        if depth > 6 {
            return false;
        }
        let Some(uses) = self.value_uses.get(&val) else {
            return true;
        };
        let kp = self.cx.kotlin();
        for &ui in uses {
            if Some(ui) == allowed_inst {
                continue;
            }
            if matches!(self.deleted_insts.get(&ui), Some(ComposeRole::Mask)) {
                continue;
            }
            let Some(inst) = self.ir.inst(ui) else {
                return false;
            };
            match inst.op {
                Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    args,
                    ..
                } => {
                    let is_comp = kp.facts().is_composable(cm) || kp.library().method(cm).is_some();
                    if is_comp {
                        let ops = self.ir.operands_of(args);
                        if let Some(c_pos) = ops.iter().position(|v| self.composer_vals.contains(v))
                        {
                            let before_c = ops.get(..=c_pos).is_some_and(|pre| pre.contains(&val));
                            if !before_c {
                                continue;
                            }
                        }
                    }
                    return false;
                }
                Op::Binary {
                    op: BinOp::And | BinOp::Or | BinOp::Shl | BinOp::Shr | BinOp::Ushr,
                    lhs,
                    rhs,
                    dst,
                    ..
                } => {
                    let other = if lhs == val { rhs } else { lhs };
                    let other_ok =
                        ir_const_i32(self.ir, other).is_some() || self.mask_vals.contains(&other);
                    if !other_ok || self.term_uses.contains_key(&dst) {
                        return false;
                    }
                    if visited.insert(dst) {
                        if !self.check_intrinsic_and_uses_rec(
                            dst,
                            None,
                            depth + 1,
                            visited,
                            extra_masks,
                        ) {
                            return false;
                        }
                        extra_masks.push((ui, dst));
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Verifies that `and_ii` sits in `anchor_bb` (or in an immediate dominating block separated
    /// only by scaffolding/const/mask instructions from `anchor_bb`), ensuring `canon_orig.rs`
    /// never reorders `RememberKeys` across a user call.
    fn is_and_adjacent_to_test(&self, and_ii: InstId, anchor_bb: BlockId) -> bool {
        let Some(&and_bb) = self.inst_block.get(and_ii.index()) else {
            return false;
        };
        let inst_is_pure_or_scaffolding = |ii: InstId| -> bool {
            if self.deleted_insts.contains_key(&ii) {
                return true;
            }
            matches!(
                self.ir.inst(ii).map(|i| i.op),
                Some(Op::Const { .. } | Op::Phi { .. } | Op::Binary { .. })
            )
        };
        if and_bb == anchor_bb {
            let Some(blk) = self.ir.block(and_bb) else {
                return false;
            };
            let mut after = false;
            for &ii in &blk.insts {
                if ii == and_ii {
                    after = true;
                    continue;
                }
                if after && !inst_is_pure_or_scaffolding(ii) {
                    return false;
                }
            }
            return after;
        }
        // Allow `and_ii` in a single-edge predecessor block with no non-scaffolding insts after it.
        let Some(and_blk) = self.ir.block(and_bb) else {
            return false;
        };
        if and_blk.term != Terminator::Goto(anchor_bb) {
            return false;
        }
        let mut after = false;
        for &ii in &and_blk.insts {
            if ii == and_ii {
                after = true;
                continue;
            }
            if after && !inst_is_pure_or_scaffolding(ii) {
                return false;
            }
        }
        after
    }

    /// Parses the Compose 1.6 single diamond feeding a boolean `Phi(1, 0)` for an intrinsic test
    /// `if ((dirty_w & (7 << s)) == (2 << s)) 1 else 0` (`docs/KOTLIN.md` §4.4, `docs/VERIFY.md`
    /// §6.3 check 2). Strictly requires mask `7 << s`, compared constant `2 << s`, single terminator
    /// use of the `And` result, and non-inverted polarity (`Eq` -> `1`, `Ne` -> `0`).
    fn parse_intrinsic_diamond_arms(
        &mut self,
        [arm0, arm1]: [(BlockId, EdgeKind, i32); 2],
        keys: &mut Vec<RememberKeySpec>,
    ) -> Result<(), KotlinRefusal> {
        let test_bb = arm0.0;
        let tb = self
            .ir
            .block(test_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        let Terminator::If {
            cond: cond @ (Cond::Eq | Cond::Ne),
            lhs,
            rhs: Some(rhs),
            ..
        } = tb.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic comparison",
            ));
        };

        // Verify branch polarity: `(dirty_w & (7 << s)) == (2 << s)` must produce `1`, and `!=`
        // must produce `0`.
        let mut true_val = None;
        let mut false_val = None;
        for (_, edge, cval) in [arm0, arm1] {
            match edge {
                EdgeKind::IfTrue => true_val = Some(cval),
                EdgeKind::IfFalse => false_val = Some(cval),
                _ => {}
            }
        }
        let polarity_ok = match cond {
            Cond::Eq => true_val == Some(1) && false_val == Some(0),
            Cond::Ne => true_val == Some(0) && false_val == Some(1),
            _ => false,
        };
        if !polarity_ok {
            return Err(KotlinRefusal::new(
                "compose: remember: inverted intrinsic test",
            ));
        }

        let (and_v, cmp_val) = if let Some(c) = ir_const_i32(self.ir, rhs) {
            (lhs, c)
        } else if let Some(c) = ir_const_i32(self.ir, lhs) {
            (rhs, c)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic comparison",
            ));
        };
        // `docs/VERIFY.md` §6.3 check 2: the `And` result must be used ONLY by this single
        // equality comparison (plus optional Compose `$changed` forwarding masks, never user ops or
        // a second `remember`).
        let mut extra_masks: Vec<(InstId, ValueId)> = Vec::new();
        if self.term_uses.get(&and_v).map(Vec::len) != Some(1)
            || !self.is_safe_intrinsic_and_uses(and_v, None, &mut extra_masks)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and_ii) = self.ir.value(and_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic operand not an And",
            ));
        };
        if matches!(
            self.deleted_insts.get(&and_ii),
            Some(ComposeRole::RememberParam { .. })
        ) {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        if !self.is_and_adjacent_to_test(and_ii, test_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and_inst) = self.ir.inst(and_ii) else {
            return Err(KotlinRefusal::new("compose: remember: missing And"));
        };
        let Op::Binary {
            op: BinOp::And,
            lhs: a_lhs,
            rhs: a_rhs,
            ..
        } = and_inst.op
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic test is not bitwise And",
            ));
        };
        let (dirty_v, mask) = if let Some(m) = ir_const_i32(self.ir, a_rhs) {
            (a_lhs, m)
        } else if let Some(m) = ir_const_i32(self.ir, a_lhs) {
            (a_rhs, m)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic mask",
            ));
        };
        let Some(&w) = self.dirty_word_of.get(&dirty_v) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic source not derived from $changed",
            ));
        };

        // Strictly require `mask == (7 << (3*j + 1))` and `cmp_val == (2 << (3*j + 1))`
        // (`docs/KOTLIN.md` §4.4, `docs/VERIFY.md` §6.3 check 2); reject `3 << s` / Uncertain forms.
        let Some(j) = (0u32..10).find(|&j| {
            let s = 3 * j + 1;
            mask == (7i32 << s) && cmp_val == (2i32 << s)
        }) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        };
        let slot = u32::try_from(w)
            .ok()
            .and_then(|ww| ww.checked_mul(10))
            .and_then(|base| base.checked_add(j))
            .ok_or_else(|| KotlinRefusal::new("compose: remember: slot overflow"))?;

        let Some(param_slot) = self.slots.iter().find(|ps| ps.slot == slot) else {
            return Err(KotlinRefusal::new(
                "compose: remember: slot is not a real parameter",
            ));
        };
        if param_slot.has_default {
            return Err(KotlinRefusal::new("compose: remember: defaulted parameter"));
        }

        // Overwrite any earlier `ComposeRole::Mask` with `RememberParam { slot }` and record
        // `and_v` as a mask value so composable-call checks enforce no leakage into real args.
        self.mask_vals.insert(and_v);
        for (mi, mv) in extra_masks {
            self.mark_inst(mi, ComposeRole::Mask);
            self.mask_vals.insert(mv);
        }
        self.deleted_insts
            .insert(and_ii, ComposeRole::RememberParam { slot });
        self.record_remember_at(and_ii);
        keys.push(RememberKeySpec::Intrinsic {
            slot,
            at: and_inst.at,
        });
        Ok(())
    }

    /// Parses the Compose 1.7+ / Kotlin 2.0+ strong-skipping 2-branch compound invalidation test
    /// for parameter slot `s = 3 * j`:
    /// ```text
    /// (((dirty_w & (0xE << s)) ^ (6 << s)) > (4 << s) && composer.changed*(param))
    ///   || ((dirty_w & (6 << s)) == (4 << s))
    /// ```
    /// Validates every bit mask (`0xE << s == 7 << (3j+1)`, `6 << s == 3 << (3j+1)`,
    /// `4 << s == 2 << (3j+1)`), exact branch polarity, parameter identity of `changed(param)` /
    /// `changedInstance(param)`, and zero extra side effects in all 3 blocks.
    fn parse_strong_skipping_compound_arms(
        &mut self,
        [arm0, arm1, arm2]: [(BlockId, EdgeKind, i32); 3],
        keys: &mut Vec<RememberKeySpec>,
    ) -> Result<(), KotlinRefusal> {
        // Partition the 3 unwound arms into:
        // - `mask2_bb` supplying BOTH `1` and `0` (2 arms from the same block), and
        // - `changed_bb` supplying `1` (1 arm from a different block).
        let (mask2_bb, mask2_arm_a, mask2_arm_b, changed_bb, changed_edge) =
            if arm0.0 == arm1.0 && arm2.0 != arm0.0 && arm2.2 == 1 {
                (arm0.0, arm0, arm1, arm2.0, arm2.1)
            } else if arm0.0 == arm2.0 && arm1.0 != arm0.0 && arm1.2 == 1 {
                (arm0.0, arm0, arm2, arm1.0, arm1.1)
            } else if arm1.0 == arm2.0 && arm0.0 != arm1.0 && arm0.2 == 1 {
                (arm1.0, arm1, arm2, arm0.0, arm0.1)
            } else {
                return Err(KotlinRefusal::new(
                    "compose: remember: unsupported intrinsic diamond",
                ));
            };

        let reaches_block_trivially = |from: BlockId, target: BlockId| -> bool {
            if from == target {
                return true;
            }
            let Some(blk) = self.ir.block(from) else {
                return false;
            };
            blk.term == Terminator::Goto(target)
                && blk.catches.is_empty()
                && blk.insts.iter().all(|&ii| {
                    self.deleted_insts.contains_key(&ii)
                        || matches!(
                            self.ir.inst(ii).map(|i| i.op),
                            Some(Op::Const { .. } | Op::Phi { .. })
                        )
                })
        };

        // 1. Validate `mask2_bb`: `(dirty_w & (6 << 3j)) == (4 << 3j)` produces `1`, else `0`.
        let m2_blk = self
            .ir
            .block(mask2_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !m2_blk.catches.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Terminator::If {
            cond: m2_cond @ (Cond::Eq | Cond::Ne),
            lhs: m2_lhs,
            rhs: Some(m2_rhs),
            ..
        } = m2_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic comparison",
            ));
        };
        let mut m2_true_val = None;
        let mut m2_false_val = None;
        for (_, edge, cval) in [mask2_arm_a, mask2_arm_b] {
            match edge {
                EdgeKind::IfTrue => m2_true_val = Some(cval),
                EdgeKind::IfFalse => m2_false_val = Some(cval),
                _ => {}
            }
        }
        let m2_polarity_ok = match m2_cond {
            Cond::Eq => m2_true_val == Some(1) && m2_false_val == Some(0),
            Cond::Ne => m2_true_val == Some(0) && m2_false_val == Some(1),
            _ => false,
        };
        if !m2_polarity_ok {
            return Err(KotlinRefusal::new(
                "compose: remember: inverted intrinsic test",
            ));
        }

        let (and2_v, cmp2_val) = if let Some(c) = ir_const_i32(self.ir, m2_rhs) {
            (m2_lhs, c)
        } else if let Some(c) = ir_const_i32(self.ir, m2_lhs) {
            (m2_rhs, c)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic comparison",
            ));
        };
        if self.value_uses.contains_key(&and2_v)
            || self.term_uses.get(&and2_v).map(Vec::len) != Some(1)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and2_ii) = self.ir.value(and2_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic operand not an And",
            ));
        };
        let Some(Op::Binary {
            op: BinOp::And,
            lhs: a2_lhs,
            rhs: a2_rhs,
            ..
        }) = self.ir.inst(and2_ii).map(|i| i.op)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic test is not bitwise And",
            ));
        };
        let (dirty2_v, mask2) = if let Some(m) = ir_const_i32(self.ir, a2_rhs) {
            (a2_lhs, m)
        } else if let Some(m) = ir_const_i32(self.ir, a2_lhs) {
            (a2_rhs, m)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic mask",
            ));
        };
        let Some(&w2) = self.dirty_word_of.get(&dirty2_v) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic source not derived from $changed",
            ));
        };
        let Some(j) = (0u32..10).find(|&j| {
            let s = 3 * j + 1;
            mask2 == (3i32 << s) && cmp2_val == (2i32 << s)
        }) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        };
        let shift = 3 * j + 1;
        let expected_mask1 = 7i32 << shift; // 0xE << (3*j)
        let expected_xor = 3i32 << shift; // 6 << (3*j)
        let expected_cmp = 2i32 << shift; // 4 << (3*j)

        // Ensure `mask2_bb` holds no stray user instructions.
        for &ii in &m2_blk.insts {
            if ii == and2_ii || self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if !matches!(
                self.ir.inst(ii).map(|i| i.op),
                Some(Op::Const { .. } | Op::Phi { .. })
            ) {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        }

        // 2. Validate `changed_bb`: `composer.changed(param)` / `changedInstance(param)` ->
        //    if true, takes `changed_edge` to `1`; if false, goes to `mask2_bb`.
        let ch_blk = self
            .ir
            .block(changed_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !ch_blk.catches.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Terminator::If {
            cond: ch_cond @ (Cond::Eq | Cond::Ne),
            lhs: ch_val,
            rhs: None,
            then_: ch_then,
            else_: ch_else,
        } = ch_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let ch_false_target = match (ch_cond, changed_edge) {
            (Cond::Ne, EdgeKind::IfTrue) => ch_else,
            (Cond::Eq, EdgeKind::IfFalse) => ch_then,
            _ => {
                return Err(KotlinRefusal::new(
                    "compose: remember: inverted intrinsic test",
                ));
            }
        };
        if !reaches_block_trivially(ch_false_target, mask2_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        if self.value_uses.contains_key(&ch_val)
            || self.term_uses.get(&ch_val).map(Vec::len) != Some(1)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(changed_ii) = self.ir.value(ch_val).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        if self.inst_block.get(changed_ii.index()) != Some(&changed_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(Op::Invoke {
            target: InvokeTarget::Method(cm),
            args: ch_args,
            ..
        }) = self.ir.inst(changed_ii).map(|i| i.op)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let ch_ops = self.ir.operands_of(ch_args);
        if !self.roles.is_changed(cm)
            || !ch_ops
                .first()
                .is_some_and(|r| self.composer_vals.contains(r))
        {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(&ch_arg) = ch_ops.get(1) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };

        // `changed_bb` must have a unique predecessor `xor_bb`.
        let [xor_pred] = ch_blk.preds.as_slice() else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let xor_bb = xor_pred.block;
        let xor_gt_edge = xor_pred.edge;

        // 3. Validate `xor_bb`: `((dirty_w & (0xE << 3j)) ^ (6 << 3j)) > (4 << 3j)` ->
        //    if true, goes to `changed_bb`; if false, goes to `mask2_bb`.
        let x_blk = self
            .ir
            .block(xor_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !x_blk.catches.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Terminator::If {
            cond: x_cond,
            lhs: x_lhs,
            rhs: Some(x_rhs),
            then_: x_then,
            else_: x_else,
        } = x_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let x_le_target = match xor_gt_edge {
            EdgeKind::IfTrue => x_else,
            EdgeKind::IfFalse => x_then,
            _ => {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        };
        if !reaches_block_trivially(x_le_target, mask2_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }

        // Check `xor_v > expected_cmp` polarity (handling both operand orders and `Gt`/`Le`).
        let xor_v = if ir_const_i32(self.ir, x_rhs) == Some(expected_cmp) {
            match (x_cond, xor_gt_edge) {
                (Cond::Gt, EdgeKind::IfTrue) | (Cond::Le, EdgeKind::IfFalse) => x_lhs,
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: inverted intrinsic test",
                    ));
                }
            }
        } else if ir_const_i32(self.ir, x_lhs) == Some(expected_cmp) {
            match (x_cond, xor_gt_edge) {
                (Cond::Lt, EdgeKind::IfTrue) | (Cond::Ge, EdgeKind::IfFalse) => x_rhs,
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: inverted intrinsic test",
                    ));
                }
            }
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        };

        // Ensure `xor_v` is used ONLY by `xor_bb`'s comparison (never CSE'd across two remembers!).
        if self.value_uses.contains_key(&xor_v)
            || self.term_uses.get(&xor_v).map(Vec::len) != Some(1)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(xor_ii) = self.ir.value(xor_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let Some(Op::Binary {
            op: BinOp::Xor,
            lhs: xr_lhs,
            rhs: xr_rhs,
            ..
        }) = self.ir.inst(xor_ii).map(|i| i.op)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let and1_v = if ir_const_i32(self.ir, xr_rhs) == Some(expected_xor) {
            xr_lhs
        } else if ir_const_i32(self.ir, xr_lhs) == Some(expected_xor) {
            xr_rhs
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        };

        // Validate `and1_v = dirty_w & (0xE << 3j)`: must not feed any terminator directly, must not
        // already be a `RememberParam`, and any extra uses must be pure `$changed` forwarding masks.
        let mut extra_masks: Vec<(InstId, ValueId)> = Vec::new();
        if self.term_uses.contains_key(&and1_v)
            || !self.is_safe_intrinsic_and_uses(and1_v, Some(xor_ii), &mut extra_masks)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and1_ii) = self.ir.value(and1_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic operand not an And",
            ));
        };
        if matches!(
            self.deleted_insts.get(&and1_ii),
            Some(ComposeRole::RememberParam { .. })
        ) || !self.is_and_adjacent_to_test(and1_ii, xor_bb)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and1_inst) = self.ir.inst(and1_ii) else {
            return Err(KotlinRefusal::new("compose: remember: missing And"));
        };
        let Op::Binary {
            op: BinOp::And,
            lhs: a1_lhs,
            rhs: a1_rhs,
            ..
        } = and1_inst.op
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic test is not bitwise And",
            ));
        };
        let (dirty1_v, mask1) = if let Some(m) = ir_const_i32(self.ir, a1_rhs) {
            (a1_lhs, m)
        } else if let Some(m) = ir_const_i32(self.ir, a1_lhs) {
            (a1_rhs, m)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic mask",
            ));
        };
        if mask1 != expected_mask1 {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        }
        let Some(&w1) = self.dirty_word_of.get(&dirty1_v) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic source not derived from $changed",
            ));
        };
        if w1 != w2 {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        }

        // 4. Resolve parameter slot and verify `changed*(ch_arg)` tests the EXACT parameter for
        //    `slot` (allowing an inline single-use `CheckCast` or `Enum.ordinal()` inside
        //    `changed_bb`), and that `changed_bb` holds no stray user instructions.
        let slot = u32::try_from(w1)
            .ok()
            .and_then(|ww| ww.checked_mul(10))
            .and_then(|base| base.checked_add(j))
            .ok_or_else(|| KotlinRefusal::new("compose: remember: slot overflow"))?;
        let Some(param_slot) = self.slots.iter().find(|ps| ps.slot == slot) else {
            return Err(KotlinRefusal::new(
                "compose: remember: slot is not a real parameter",
            ));
        };
        if param_slot.has_default {
            return Err(KotlinRefusal::new("compose: remember: defaulted parameter"));
        }
        if param_slot.kind == ParamSlotKind::DispatchReceiver {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic dispatch receiver",
            ));
        }

        let mut adapter_inst: Option<InstId> = None;
        let arg_matches = if ch_arg == param_slot.value {
            true
        } else if let Some(ad_ii) =
            self.check_changed_adapter_inst(ch_arg, param_slot, changed_bb, changed_ii, true)
        {
            adapter_inst = Some(ad_ii);
            true
        } else {
            false
        };
        if !arg_matches {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }

        for &ii in &ch_blk.insts {
            if ii == changed_ii || Some(ii) == adapter_inst || self.deleted_insts.contains_key(&ii)
            {
                continue;
            }
            if !matches!(
                self.ir.inst(ii).map(|i| i.op),
                Some(Op::Const { .. } | Op::Phi { .. })
            ) {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        }

        // Also ensure `mask2_bb` has no unexpected incoming predecessors outside `xor_bb` and
        // `changed_bb` (via optional trivial `Goto` blocks).
        for pred in &m2_blk.preds {
            let from_xor = pred.block == xor_bb
                || (reaches_block_trivially(x_le_target, mask2_bb) && pred.block == x_le_target);
            let from_ch = pred.block == changed_bb
                || (reaches_block_trivially(ch_false_target, mask2_bb)
                    && pred.block == ch_false_target);
            if !from_xor && !from_ch {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        }

        // 5. Mark all scaffolding instructions cleanly for V2 `dexrs-verify`:
        //    - `and1_ii` (`dirty & (0xE << 3j)`) -> `RememberParam { slot }` (emits ONE
        //      `RememberKeys(param)` unconditionally at `and1_ii`!).
        //    - `xor_ii`, `and2_ii`, optional `adapter_inst` -> `Mask`.
        //    - `changed_ii` -> `Changed` (so `changed_bb` becomes empty and collapses cleanly!).
        self.mask_vals.insert(and1_v);
        for (mi, mv) in extra_masks {
            self.mark_inst(mi, ComposeRole::Mask);
            self.mask_vals.insert(mv);
        }
        self.mask_vals.insert(xor_v);
        self.mask_vals.insert(and2_v);
        self.mask_vals.insert(ch_val);
        self.deleted_insts
            .insert(and1_ii, ComposeRole::RememberParam { slot });
        self.deleted_insts.insert(xor_ii, ComposeRole::Mask);
        self.deleted_insts.insert(and2_ii, ComposeRole::Mask);
        self.deleted_insts.insert(changed_ii, ComposeRole::Changed);
        self.record_remember_at(and1_ii);
        self.record_remember_at(xor_ii);
        self.record_remember_at(and2_ii);
        self.record_remember_at(changed_ii);
        if let Some(ad_ii) = adapter_inst {
            if matches!(self.ir.inst(ad_ii).map(|i| i.op), Some(Op::Invoke { .. })) {
                self.enum_ordinal_insts.insert(ad_ii);
            }
            self.deleted_insts.insert(ad_ii, ComposeRole::Mask);
            self.record_remember_at(ad_ii);
        }
        keys.push(RememberKeySpec::Intrinsic {
            slot,
            at: and1_inst.at,
        });
        Ok(())
    }

    /// Parses the Compose 1.7+ strong-skipping unstable-parameter compound invalidation test
    /// for parameter slot `s = 3*j + 1`:
    /// ```text
    /// ((dirty_w & (7 << s)) == (2 << s)) || ((dirty_w & (4 << s)) != 0 && c.changed*(param))
    /// ```
    /// Unwound into 4 arms:
    /// - 2 arms from `changed_bb` (`1` on true, `0` on false),
    /// - 1 arm from `mask1_bb` (`1` when `(dirty_w & (7 << s)) == (2 << s)`),
    /// - 1 arm from `bit2_bb` (`0` when `(dirty_w & (4 << s)) == 0`).
    fn parse_strong_skipping_unstable_arms(
        &mut self,
        arms: [(BlockId, EdgeKind, i32); 4],
        keys: &mut Vec<RememberKeySpec>,
    ) -> Result<(), KotlinRefusal> {
        // Identify the unique block appearing twice (`changed_bb`, supplying both `1` and `0`),
        // one distinct block supplying `1` (`mask1_bb`), and one distinct block supplying `0` (`bit2_bb`).
        let mut counts: BTreeMap<BlockId, Vec<(EdgeKind, i32)>> = BTreeMap::new();
        for (bb, edge, cval) in arms {
            counts.entry(bb).or_default().push((edge, cval));
        }
        if counts.len() != 3 {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            ));
        }
        let mut changed_entry: Option<(BlockId, Vec<(EdgeKind, i32)>)> = None;
        let mut mask1_entry: Option<(BlockId, EdgeKind)> = None;
        let mut bit2_entry: Option<(BlockId, EdgeKind)> = None;
        for (bb, edges) in counts {
            match edges.as_slice() {
                [_, _] => changed_entry = Some((bb, edges)),
                [(edge, 1)] => mask1_entry = Some((bb, *edge)),
                [(edge, 0)] => bit2_entry = Some((bb, *edge)),
                _ => {
                    return Err(KotlinRefusal::new(
                        "compose: remember: unsupported intrinsic diamond",
                    ));
                }
            }
        }
        let (
            Some((changed_bb, ch_arms)),
            Some((mask1_bb, mask1_true_edge)),
            Some((bit2_bb, bit2_zero_edge)),
        ) = (changed_entry, mask1_entry, bit2_entry)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            ));
        };

        let reaches_block_trivially = |from: BlockId, target: BlockId| -> bool {
            if from == target {
                return true;
            }
            let Some(blk) = self.ir.block(from) else {
                return false;
            };
            blk.term == Terminator::Goto(target)
                && blk.catches.is_empty()
                && blk.insts.iter().all(|&ii| {
                    self.deleted_insts.contains_key(&ii)
                        || matches!(
                            self.ir.inst(ii).map(|i| i.op),
                            Some(Op::Const { .. } | Op::Phi { .. })
                        )
                })
        };

        // 1. Validate `mask1_bb`: `(dirty_w & (7 << s)) == (2 << s)` -> `1`, else `bit2_bb`.
        let m1_blk = self
            .ir
            .block(mask1_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !m1_blk.catches.is_empty() {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Terminator::If {
            cond: m1_cond @ (Cond::Eq | Cond::Ne),
            lhs: m1_lhs,
            rhs: Some(m1_rhs),
            then_: m1_then,
            else_: m1_else,
        } = m1_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic comparison",
            ));
        };
        let m1_other_target = match (m1_cond, mask1_true_edge) {
            (Cond::Eq, EdgeKind::IfTrue) => m1_else,
            (Cond::Ne, EdgeKind::IfFalse) => m1_then,
            _ => {
                return Err(KotlinRefusal::new(
                    "compose: remember: inverted intrinsic test",
                ));
            }
        };
        if !reaches_block_trivially(m1_other_target, bit2_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            ));
        }

        let (and1_v, cmp1_val) = if let Some(c) = ir_const_i32(self.ir, m1_rhs) {
            (m1_lhs, c)
        } else if let Some(c) = ir_const_i32(self.ir, m1_lhs) {
            (m1_rhs, c)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic comparison",
            ));
        };
        let mut extra_masks: Vec<(InstId, ValueId)> = Vec::new();
        if self.term_uses.get(&and1_v).map(Vec::len) != Some(1)
            || !self.is_safe_intrinsic_and_uses(and1_v, None, &mut extra_masks)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and1_ii) = self.ir.value(and1_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic operand not an And",
            ));
        };
        if matches!(
            self.deleted_insts.get(&and1_ii),
            Some(ComposeRole::RememberParam { .. })
        ) || !self.is_and_adjacent_to_test(and1_ii, mask1_bb)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and1_inst) = self.ir.inst(and1_ii) else {
            return Err(KotlinRefusal::new("compose: remember: missing And"));
        };
        let Op::Binary {
            op: BinOp::And,
            lhs: a1_lhs,
            rhs: a1_rhs,
            ..
        } = and1_inst.op
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic test is not bitwise And",
            ));
        };
        let (dirty1_v, mask1) = if let Some(m) = ir_const_i32(self.ir, a1_rhs) {
            (a1_lhs, m)
        } else if let Some(m) = ir_const_i32(self.ir, a1_lhs) {
            (a1_rhs, m)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic mask",
            ));
        };
        let Some(&w1) = self.dirty_word_of.get(&dirty1_v) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic source not derived from $changed",
            ));
        };
        let Some(j) = (0u32..10).find(|&j| {
            let s = 3 * j + 1;
            mask1 == (7i32 << s) && cmp1_val == (2i32 << s)
        }) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        };
        let expected_bit2_mask = 4i32 << (3 * j + 1); // 8 << (3*j)

        // 2. Validate `bit2_bb`: unique pred from `mask1_bb`, `(dirty_w & (4 << s)) != 0` -> `changed_bb`,
        //    else `0`.
        let b2_blk = self
            .ir
            .block(bit2_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !b2_blk.catches.is_empty() || b2_blk.preds.len() != 1 {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            ));
        }
        let Terminator::If {
            cond: b2_cond @ (Cond::Eq | Cond::Ne),
            lhs: and2_v,
            rhs: None,
            then_: b2_then,
            else_: b2_else,
        } = b2_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic comparison",
            ));
        };
        let b2_nonzero_target = match (b2_cond, bit2_zero_edge) {
            (Cond::Eq, EdgeKind::IfTrue) => b2_else,
            (Cond::Ne, EdgeKind::IfFalse) => b2_then,
            _ => {
                return Err(KotlinRefusal::new(
                    "compose: remember: inverted intrinsic test",
                ));
            }
        };
        if !reaches_block_trivially(b2_nonzero_target, changed_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic diamond",
            ));
        }
        if self.value_uses.contains_key(&and2_v)
            || self.term_uses.get(&and2_v).map(Vec::len) != Some(1)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic And used outside comparison",
            ));
        }
        let Some(and2_ii) = self.ir.value(and2_v).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic operand not an And",
            ));
        };
        let Some(Op::Binary {
            op: BinOp::And,
            lhs: a2_lhs,
            rhs: a2_rhs,
            ..
        }) = self.ir.inst(and2_ii).map(|i| i.op)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: intrinsic test is not bitwise And",
            ));
        };
        let (dirty2_v, mask2) = if let Some(m) = ir_const_i32(self.ir, a2_rhs) {
            (a2_lhs, m)
        } else if let Some(m) = ir_const_i32(self.ir, a2_lhs) {
            (a2_rhs, m)
        } else {
            return Err(KotlinRefusal::new(
                "compose: remember: non-constant intrinsic mask",
            ));
        };
        if mask2 != expected_bit2_mask || self.dirty_word_of.get(&dirty2_v).copied() != Some(w1) {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic mask",
            ));
        }
        for &ii in &b2_blk.insts {
            if ii == and2_ii || self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if !matches!(
                self.ir.inst(ii).map(|i| i.op),
                Some(Op::Const { .. } | Op::Phi { .. })
            ) {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        }

        // 3. Validate `changed_bb`: unique pred from `bit2_bb`, `composer.changed*(param)` -> `1` / `0`.
        let ch_blk = self
            .ir
            .block(changed_bb)
            .ok_or_else(|| KotlinRefusal::new("compose: remember: invalid block"))?;
        if !ch_blk.catches.is_empty() || ch_blk.preds.len() != 1 {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Terminator::If {
            cond: ch_cond @ (Cond::Eq | Cond::Ne),
            lhs: ch_val,
            rhs: None,
            ..
        } = ch_blk.term
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let mut ch_true_val = None;
        let mut ch_false_val = None;
        for &(edge, cval) in &ch_arms {
            match edge {
                EdgeKind::IfTrue => ch_true_val = Some(cval),
                EdgeKind::IfFalse => ch_false_val = Some(cval),
                _ => {}
            }
        }
        let ch_polarity_ok = match ch_cond {
            Cond::Ne => ch_true_val == Some(1) && ch_false_val == Some(0),
            Cond::Eq => ch_true_val == Some(0) && ch_false_val == Some(1),
            _ => false,
        };
        if !ch_polarity_ok {
            return Err(KotlinRefusal::new(
                "compose: remember: inverted intrinsic test",
            ));
        }
        if self.value_uses.contains_key(&ch_val)
            || self.term_uses.get(&ch_val).map(Vec::len) != Some(1)
        {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(changed_ii) = self.ir.value(ch_val).and_then(|v| v.def.inst()) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        if self.inst_block.get(changed_ii.index()) != Some(&changed_bb) {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(Op::Invoke {
            target: InvokeTarget::Method(cm),
            args: ch_args,
            ..
        }) = self.ir.inst(changed_ii).map(|i| i.op)
        else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };
        let ch_ops = self.ir.operands_of(ch_args);
        if !self.roles.is_changed(cm)
            || !ch_ops
                .first()
                .is_some_and(|r| self.composer_vals.contains(r))
        {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }
        let Some(&ch_arg) = ch_ops.get(1) else {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        };

        // 4. Resolve parameter slot and verify `ch_arg` matches the exact parameter.
        let slot = u32::try_from(w1)
            .ok()
            .and_then(|ww| ww.checked_mul(10))
            .and_then(|base| base.checked_add(j))
            .ok_or_else(|| KotlinRefusal::new("compose: remember: slot overflow"))?;
        let Some(param_slot) = self.slots.iter().find(|ps| ps.slot == slot) else {
            return Err(KotlinRefusal::new(
                "compose: remember: slot is not a real parameter",
            ));
        };
        if param_slot.has_default {
            return Err(KotlinRefusal::new("compose: remember: defaulted parameter"));
        }
        if param_slot.kind == ParamSlotKind::DispatchReceiver {
            return Err(KotlinRefusal::new(
                "compose: remember: unsupported intrinsic dispatch receiver",
            ));
        }

        let mut adapter_inst: Option<InstId> = None;
        let arg_matches = if ch_arg == param_slot.value {
            true
        } else if let Some(ad_ii) =
            self.check_changed_adapter_inst(ch_arg, param_slot, changed_bb, changed_ii, false)
        {
            adapter_inst = Some(ad_ii);
            true
        } else {
            false
        };
        if !arg_matches {
            return Err(KotlinRefusal::new(
                "compose: remember: unrecognised invalidation test",
            ));
        }

        for &ii in &ch_blk.insts {
            if ii == changed_ii || Some(ii) == adapter_inst || self.deleted_insts.contains_key(&ii)
            {
                continue;
            }
            if !matches!(
                self.ir.inst(ii).map(|i| i.op),
                Some(Op::Const { .. } | Op::Phi { .. })
            ) {
                return Err(KotlinRefusal::new(
                    "compose: remember: unrecognised invalidation test",
                ));
            }
        }

        // 5. Mark scaffolding for V2 `dexrs-verify`.
        self.mask_vals.insert(and1_v);
        for (mi, mv) in extra_masks {
            self.mark_inst(mi, ComposeRole::Mask);
            self.mask_vals.insert(mv);
        }
        self.mask_vals.insert(and2_v);
        self.mask_vals.insert(ch_val);
        self.deleted_insts
            .insert(and1_ii, ComposeRole::RememberParam { slot });
        self.deleted_insts.insert(and2_ii, ComposeRole::Mask);
        self.deleted_insts.insert(changed_ii, ComposeRole::Changed);
        self.record_remember_at(and1_ii);
        self.record_remember_at(and2_ii);
        self.record_remember_at(changed_ii);
        if let Some(ad_ii) = adapter_inst {
            if matches!(self.ir.inst(ad_ii).map(|i| i.op), Some(Op::Invoke { .. })) {
                self.enum_ordinal_insts.insert(ad_ii);
            }
            self.deleted_insts.insert(ad_ii, ComposeRole::Mask);
            self.record_remember_at(ad_ii);
        }
        keys.push(RememberKeySpec::Intrinsic {
            slot,
            at: and1_inst.at,
        });
        Ok(())
    }

    /// Validates an optional inline single-use adapter instruction (`CheckCast` or `Enum.ordinal()`)
    /// inside `changed_bb` that feeds `composer.changed*(ch_arg)`.
    /// - For `CheckCast`: requires `program.is_subtype(param_ty, ty) == Subtype::Yes` so the cast
    ///   cannot throw `ClassCastException`.
    /// - For `ordinal()I`: requires `program.is_subtype(method_class, java.lang.Enum) == Subtype::Yes`
    ///   so a user class's side-effecting `ordinal()` is never deleted, AND requires `param_slot`
    ///   to be guaranteed non-null (by metadata `KmValueParameter` non-null type or proven
    ///   non-null in IR) so deleting `p.ordinal()` cannot elide a `NullPointerException`.
    fn check_changed_adapter_inst(
        &self,
        ch_arg: ValueId,
        param_slot: &ParamSlot,
        changed_bb: BlockId,
        changed_ii: InstId,
        allow_enum_ordinal: bool,
    ) -> Option<InstId> {
        let ad_ii = self.ir.value(ch_arg).and_then(|v| v.def.inst())?;
        let single_use = !self.term_uses.contains_key(&ch_arg)
            && self
                .value_uses
                .get(&ch_arg)
                .is_some_and(|us| us.as_slice() == [changed_ii]);
        let in_ch_bb = self.inst_block.get(ad_ii.index()) == Some(&changed_bb);
        if !single_use || !in_ch_bb {
            return None;
        }
        let program = self.cx.program();
        let s = program.symbols();
        let param_ty = param_slot.ast_param_index.and_then(|idx| {
            s.get_proto(s.method(self.method).proto)?
                .params
                .get(idx)
                .copied()
        });
        let ok = match self.ir.inst(ad_ii).map(|i| i.op) {
            Some(Op::CheckCast { obj, ty, .. }) => {
                obj == param_slot.value
                    && param_ty
                        .is_some_and(|pty| program.is_subtype(pty, ty) == dexrs_model::Subtype::Yes)
            }
            Some(Op::Invoke {
                kind: InvokeKind::Virtual | InvokeKind::Interface,
                target: InvokeTarget::Method(om),
                args: o_args,
                ..
            }) if allow_enum_ordinal => {
                let o_ops = self.ir.operands_of(o_args);
                let enum_ty = s.lookup_type("Ljava/lang/Enum;");
                o_ops == [param_slot.value]
                    && s.get_string(s.method(om).name) == Some("ordinal")
                    && s.proto_descriptor(s.method(om).proto) == "()I"
                    && enum_ty.is_some_and(|et| {
                        program.is_subtype(s.method(om).class, et) == dexrs_model::Subtype::Yes
                    })
                    && self.is_param_non_null_at(param_slot, changed_bb, ad_ii)
            }
            _ => false,
        };
        ok.then_some(ad_ii)
    }

    /// Returns `true` iff `param_slot.value` is guaranteed non-null at `use_ii` inside `use_bb`:
    /// either declared non-null in Kotlin metadata / receiver semantics (`param_slot.non_null`),
    /// or proven non-null in IR by an entry/same-block null check (`checkNotNullParameter`,
    /// `Object.getClass()`, `Objects.requireNonNull`) before `use_ii`, or by every incoming
    /// predecessor edge of `use_bb` branching on `param != null`.
    fn is_param_non_null_at(
        &self,
        param_slot: &ParamSlot,
        use_bb: BlockId,
        use_ii: InstId,
    ) -> bool {
        if param_slot.non_null {
            return true;
        }
        let target_v = param_slot.value;
        let runtime = self.cx.kotlin().runtime();
        let s = self.cx.program().symbols();
        let inst_null_checks = |ii: InstId| -> bool {
            let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            }) = self.ir.inst(ii).map(|i| i.op)
            else {
                return false;
            };
            let ops = self.ir.operands_of(args);
            if ops.first() != Some(&target_v) {
                return false;
            }
            if runtime.is(m, RuntimeRole::CheckNotNullParameter) {
                return true;
            }
            let sym = s.method(m);
            let cls = s.type_desc(sym.class);
            let name = s.get_string(sym.name);
            (cls == "Ljava/lang/Object;"
                && name == Some("getClass")
                && s.proto_descriptor(sym.proto) == "()Ljava/lang/Class;")
                || (cls == "Ljava/util/Objects;" && name == Some("requireNonNull"))
        };
        // Entry block dominates every block: a null check before `use_ii` (or anywhere in entry
        // when `use_bb != entry`) proves `target_v` is non-null.
        if let Some(entry_blk) = self.ir.block(self.ir.entry) {
            for &ii in &entry_blk.insts {
                if ii == use_ii {
                    break;
                }
                if inst_null_checks(ii) {
                    return true;
                }
            }
        }
        if use_bb != self.ir.entry {
            if let Some(blk) = self.ir.block(use_bb) {
                for &ii in &blk.insts {
                    if ii == use_ii {
                        break;
                    }
                    if inst_null_checks(ii) {
                        return true;
                    }
                }
                if !blk.preds.is_empty()
                    && blk.preds.iter().all(|pred| {
                        self.ir.block(pred.block).is_some_and(|pb| {
                            matches!(
                                (pb.term, pred.edge),
                                (
                                    Terminator::If {
                                        cond: Cond::Ne,
                                        lhs,
                                        rhs: None,
                                        ..
                                    },
                                    EdgeKind::IfTrue
                                ) | (
                                    Terminator::If {
                                        cond: Cond::Eq,
                                        lhs,
                                        rhs: None,
                                        ..
                                    },
                                    EdgeKind::IfFalse
                                ) if lhs == target_v
                            )
                        })
                    })
                {
                    return true;
                }
            }
        }
        false
    }

    fn find_and_mark_update_remembered(
        &mut self,
        calc_bb: BlockId,
    ) -> Result<CodeUnit, KotlinRefusal> {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(calc_bb);
        while let Some(bid) = queue.pop_front() {
            if !visited.insert(bid) {
                continue;
            }
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            for &ii in &blk.insts {
                if let Some(inst) = self.ir.inst(ii) {
                    if let Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    } = inst.op
                    {
                        if self.roles.update_remembered_value.contains(&m) {
                            self.mark_inst(ii, ComposeRole::UpdateRememberedValue);
                            return Ok(inst.at);
                        }
                    }
                }
            }
            match blk.term {
                Terminator::Goto(next) => queue.push_back(next),
                Terminator::If { then_, else_, .. } => {
                    queue.push_back(then_);
                    queue.push_back(else_);
                }
                _ => {}
            }
        }
        Err(KotlinRefusal::new(
            "compose: remember: missing updateRememberedValue",
        ))
    }

    fn analyze_composable_calls_and_lambdas(&mut self) -> Result<(), KotlinRefusal> {
        let program = self.cx.program();
        let kp = self.cx.kotlin();
        let s = program.symbols();
        let int_ty = s
            .lookup_type("I")
            .ok_or_else(|| KotlinRefusal::new("compose: missing int type"))?;
        let integer_ty = s.lookup_type("Ljava/lang/Integer;");
        let family: BTreeSet<TypeId> = kp
            .runtime()
            .types(RuntimeRole::FunctionFamily)
            .into_iter()
            .collect();

        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) {
                continue;
            }
            let Op::Invoke {
                kind,
                target: InvokeTarget::Method(callee),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            let ops = self.ir.operands_of(args);
            let uses_composer = ops.iter().any(|v| self.composer_vals.contains(v));

            // Composable lambda factory (`rememberComposableLambda`, `composableLambda`, `composableLambdaInstance`).
            if self.roles.is_composable_lambda_factory(callee) {
                self.charge(1)?;
                validate_composable_lambda_call(
                    self.cx,
                    self.method,
                    self.ir,
                    &self.roles,
                    callee,
                    ops,
                    Some(ii),
                    Some((&self.composer_vals, &self.mask_vals)),
                )?;
                self.composable_lambda_insts.insert(ii);
                continue;
            }

            if !uses_composer {
                continue;
            }
            self.charge(1)?;

            // Only the Composer members listed in `docs/VERIFY.md` §6.3 check 2 (plus verified
            // `Composer.consume(CompositionLocal)` -> `local.current`) are permitted
            // (`docs/KOTLIN.md` §6.2(e)). Any unknown Composer call (such as inlined `Layout`
            // `getInserting`/`createNode`) MUST be refused so the unit falls back to Java.
            if self.roles.is_on_composer(program, callee) {
                if self.roles.consume.contains(&callee) {
                    if ops.len() != 2
                        || !ops.first().is_some_and(|v| self.composer_vals.contains(v))
                        || ops.get(1).is_none_or(|v| {
                            self.composer_vals.contains(v) || self.mask_vals.contains(v)
                        })
                    {
                        return Err(KotlinRefusal::new(
                            "compose: malformed Composer.consume call",
                        ));
                    }
                    self.consume_insts.insert(ii);
                    self.consume_sites.push(ConsumeSite {
                        at: inst.at,
                        target: callee,
                    });
                    continue;
                }
                if !self.roles.is_known_composer_method(callee) {
                    return Err(KotlinRefusal::new("compose: unknown composer member"));
                }
                continue;
            }

            // Case 1: `@Composable` function value invocation (`FunctionN.invoke(..., c, Integer.valueOf(mask))`).
            let sym = s.method(callee);
            if family.contains(&sym.class) && ops.len() >= 3 {
                let Some(&recv_arg) = ops.first() else {
                    continue;
                };
                let Some(&c_arg) = ops.get(ops.len() - 2) else {
                    continue;
                };
                let Some(&mask_arg) = ops.last() else {
                    continue;
                };
                if self.composer_vals.contains(&c_arg) {
                    // Verify no real argument (or receiver) leaks Composer or `$changed`/`$dirty`.
                    if ops.get(..ops.len() - 2).is_none_or(|real| {
                        real.iter()
                            .any(|v| self.composer_vals.contains(v) || self.mask_vals.contains(v))
                    }) {
                        return Err(KotlinRefusal::new(
                            "compose: composer or mask leaked into composable invoke argument",
                        ));
                    }
                    // Verify the receiver has a `@Composable` function type by metadata
                    // (`docs/KOTLIN.md` §4.4, §6.2(b)).
                    if !self.value_has_composable_function_type(recv_arg, sym.class) {
                        return Err(KotlinRefusal::new(
                            "compose: invoke on non-composable function value",
                        ));
                    }
                    // Mark `Integer.valueOf(mask)` as `ComposeRole::Mask` if present.
                    if let Some(m_ii) = self.ir.value(mask_arg).and_then(|v| v.def.inst()) {
                        if let Some(Op::Invoke {
                            target: InvokeTarget::Method(bm),
                            ..
                        }) = self.ir.inst(m_ii).map(|i| i.op)
                        {
                            if Some(s.method(bm).class) == integer_ty
                                && s.get_string(s.method(bm).name) == Some("valueOf")
                            {
                                self.mark_inst(m_ii, ComposeRole::Mask);
                            }
                        }
                    }
                    self.composable_call_insts.insert(ii);
                    self.calls.push(ComposableCallSite {
                        at: inst.at,
                        target: callee,
                        real_arg_count: ops.len().saturating_sub(3),
                        ext_offset: 0,
                        default_masks: Vec::new(),
                    });
                    continue;
                }
            }

            // Case 2: direct composable function/method call. Non-composable helpers taking
            // `Composer` (`Updater`, `materializeModifier`, `getCurrentCompositeKeyHash`, ...)
            // are refused per `docs/KOTLIN.md` §6.2(b)/(e).
            let Some(proto) = s.get_proto(sym.proto) else {
                return Err(KotlinRefusal::new("compose: missing callee proto"));
            };
            let trailing_ints = proto
                .params
                .iter()
                .rev()
                .take_while(|&&t| t == int_ty)
                .count();
            let is_comp_pos = trailing_ints > 0
                && trailing_ints < proto.params.len()
                && proto
                    .params
                    .get(proto.params.len() - trailing_ints - 1)
                    .is_some_and(|t| self.roles.composer_types.contains(t));
            if !is_comp_pos {
                return Err(KotlinRefusal::new(
                    "compose: composer passed to non-composable",
                ));
            }
            let c_pos = proto.params.len() - trailing_ints - 1;

            // Verify callee is a composable by metadata, in a Kotlin unit or `--kotlin-lib`.
            let callee_is_static = kind == InvokeKind::Static;
            let callee_this = usize::from(!callee_is_static);
            let callee_default_count = if let Some((c_def, _)) = program.method_def(callee) {
                if !kp.facts().is_composable(callee) {
                    return Err(KotlinRefusal::new("compose: non-composable callee"));
                }
                if let Some(target_u) = self.cx.unit_of(c_def.id) {
                    if !self.cx.is_kotlin(target_u) {
                        return Err(KotlinRefusal::new("compose: callee in Java unit"));
                    }
                }
                let total_slots = c_pos + callee_this;
                let expected_changed = total_slots.div_ceil(10).max(1);
                trailing_ints.saturating_sub(expected_changed)
            } else if let Some(lib_decl) = kp.library().method(callee) {
                // Verify library metadata `KmFunction` hides Composer + trailing masks (so real
                // Kotlin param count == `c_pos`).
                let Some(km_fn) = kp.library().function(lib_decl) else {
                    return Err(KotlinRefusal::new(
                        "compose: library callee is not a composable function",
                    ));
                };
                let lib_real_params = km_fn.context_parameters.len()
                    + usize::from(km_fn.receiver_parameter_type.is_some())
                    + km_fn.value_parameters.len();
                if lib_real_params != c_pos {
                    return Err(KotlinRefusal::new(
                        "compose: library callee parameter count does not hide Composer",
                    ));
                }
                let total_slots = c_pos + callee_this;
                let expected_changed = total_slots.div_ceil(10).max(1);
                trailing_ints.saturating_sub(expected_changed)
            } else {
                return Err(KotlinRefusal::new(
                    "compose: composable callee without metadata",
                ));
            };

            // Verify Composer appears strictly in the Composer slot `ops[callee_this + c_pos]` and
            // neither Composer nor any `$changed`/`$dirty` mask leaks into real arguments or
            // receiver (`ops[0..callee_this + c_pos]`, `docs/KOTLIN.md` §6.2(b)).
            let composer_op_idx = callee_this + c_pos;
            if !ops
                .get(composer_op_idx)
                .is_some_and(|v| self.composer_vals.contains(v))
            {
                return Err(KotlinRefusal::new(
                    "compose: composable call Composer slot mismatch",
                ));
            }
            if ops.get(..composer_op_idx).is_none_or(|real_ops| {
                real_ops
                    .iter()
                    .any(|v| self.composer_vals.contains(v) || self.mask_vals.contains(v))
            }) {
                return Err(KotlinRefusal::new(
                    "compose: composer or mask leaked into composable call argument",
                ));
            }

            let ext_offset = callee_ext_offset(kp, callee, c_pos);
            let changed_count = trailing_ints.saturating_sub(callee_default_count);
            let mut default_masks = Vec::with_capacity(callee_default_count);
            for d in 0..callee_default_count {
                let arg_i = callee_this + c_pos + 1 + changed_count + d;
                let mask_v = *ops
                    .get(arg_i)
                    .ok_or_else(|| KotlinRefusal::new("compose: missing $default arg"))?;
                if self.composer_vals.contains(&mask_v) || self.mask_vals.contains(&mask_v) {
                    return Err(KotlinRefusal::new(
                        "compose: composer or mask leaked into $default arg",
                    ));
                }
                let mask = ir_const_i32(self.ir, mask_v).ok_or_else(|| {
                    KotlinRefusal::new("compose: non-constant $default mask at call")
                })?;
                default_masks.push(mask);
            }
            // Verify every argument whose `$default` bit is set is a zero placeholder (settled §9 fact).
            // `$default` bits index value parameters only, skipping context params and extension receiver.
            for (d_idx, &mask) in default_masks.iter().enumerate() {
                for bit in 0..31 {
                    if (mask & (1 << bit)) != 0 {
                        let p_idx = d_idx * 31 + bit;
                        if let Some(&arg_v) = ops.get(callee_this + ext_offset + p_idx) {
                            if !is_zero_placeholder(self.ir, arg_v) {
                                return Err(KotlinRefusal::new(
                                    "compose: non-zero placeholder for omitted default arg",
                                ));
                            }
                        }
                    }
                }
            }

            self.composable_call_insts.insert(ii);
            self.calls.push(ComposableCallSite {
                at: inst.at,
                target: callee,
                real_arg_count: c_pos,
                ext_offset,
                default_masks,
            });
        }
        Ok(())
    }

    /// Returns whether `v` is proven by Kotlin metadata (or composable-lambda/singleton origin)
    /// to hold a `@Composable` function type (`androidx/compose/runtime/Composable`, or Kotlin vs
    /// JVM `FunctionN` arity delta when R8 stripped `@Composable` from `KmType::annotations`).
    fn value_has_composable_function_type(&self, root: ValueId, expected_jvm_ty: TypeId) -> bool {
        let kp = self.cx.kotlin();
        let program = self.cx.program();
        let s = program.symbols();
        let mut work: Vec<(ValueId, TypeId)> = vec![(root, expected_jvm_ty)];
        let mut seen: BTreeSet<ValueId> = BTreeSet::new();
        while let Some((v, want_ty)) = work.pop() {
            if !seen.insert(v) || seen.len() > 32 {
                return false;
            }
            // 1. Parameter of `self.method`: check `KmFunction` parameter type (or static
            //    composable lambda block capture param, mirroring `InstanceGet` capture fields).
            if let Some(ps) = self.slots.iter().find(|sl| sl.value == v) {
                if self.is_lambda_block
                    && kp.decl_of_method(self.method).is_none()
                    && matches!(ps.kind, ParamSlotKind::LambdaParam(_))
                {
                    continue;
                }
                if let Some(decl) = kp.decl_of_method(self.method) {
                    if let Some(km_fn) = kp.index().function(decl) {
                        let km_ty = match ps.kind {
                            ParamSlotKind::Context(ci) => {
                                km_fn.context_parameters.get(ci).map(|p| &p.type_)
                            }
                            ParamSlotKind::ExtensionReceiver => {
                                km_fn.receiver_parameter_type.as_ref()
                            }
                            ParamSlotKind::ValueParam(vi) => {
                                km_fn.value_parameters.get(vi).map(|p| &p.type_)
                            }
                            ParamSlotKind::DispatchReceiver | ParamSlotKind::LambdaParam(_) => None,
                        };
                        let jvm_param_ty = ps
                            .ast_param_index
                            .and_then(|idx| {
                                s.get_proto(s.method(self.method).proto)?
                                    .params
                                    .get(idx)
                                    .copied()
                            })
                            .unwrap_or(want_ty);
                        if km_ty.is_some_and(|kt| {
                            km_type_is_composable_for_jvm(kt, jvm_param_ty, program, kp)
                        }) {
                            continue;
                        }
                    }
                }
                return false;
            }
            // 2. Instruction definition.
            let Some(def_ii) = self.ir.value(v).and_then(|val| val.def.inst()) else {
                return false;
            };
            let Some(inst) = self.ir.inst(def_ii) else {
                return false;
            };
            match inst.op {
                Op::CheckCast { obj, ty, .. } => {
                    let next_ty = if function_interface_arity(program, kp, ty).is_some() {
                        ty
                    } else {
                        want_ty
                    };
                    work.push((obj, next_ty));
                }
                Op::Phi { args, .. } => {
                    let ops = self.ir.operands_of(args);
                    if ops.is_empty() {
                        return false;
                    }
                    for &o in ops {
                        work.push((o, want_ty));
                    }
                }
                Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } => {
                    if self.roles.is_composable_lambda_factory(m)
                        || kp.facts().holder_of_getter(m).is_some()
                    {
                        continue;
                    }
                    let jvm_ret_ty = s.get_proto(s.method(m).proto).map_or(want_ty, |p| p.ret);
                    // Check return type of callee in program or library metadata.
                    let ret_is_comp = kp
                        .decl_of_method(m)
                        .and_then(|d| {
                            kp.index()
                                .function(d)
                                .map(|f| &f.return_type)
                                .or_else(|| kp.index().property(d).map(|p| &p.return_type))
                        })
                        .or_else(|| {
                            kp.library().method(m).and_then(|d| {
                                kp.library()
                                    .function(d)
                                    .map(|f| &f.return_type)
                                    .or_else(|| kp.library().property(d).map(|p| &p.return_type))
                            })
                        })
                        .is_some_and(|kt| {
                            km_type_is_composable_for_jvm(kt, jvm_ret_ty, program, kp)
                        });
                    if ret_is_comp {
                        continue;
                    }
                    // Handle generic container accessors returning `Object` cast to `FunctionN`:
                    // - `State<@Composable ...>.getValue()` (`ops.len() == 1`, 1 type arg `T`)
                    // - `List<@Composable ...>.get(int)` (`ops.len() == 2`, 1 type arg `T`)
                    // - `Map<K, @Composable ...>.get(Object)` (`ops.len() == 2`, 2 type args `[K, V]`)
                    let ops = self.ir.operands_of(args);
                    if jvm_ret_ty == program.object_type() {
                        if let Some(&recv) = ops.first() {
                            if let Some(recv_km) = self.km_type_of_value(recv) {
                                let mname = s.get_string(s.method(m).name).unwrap_or("");
                                let inner_km =
                                    match (ops.len(), mname, recv_km.arguments.as_slice()) {
                                        (
                                            1,
                                            _,
                                            [
                                                crate::KmTypeProjection::Type {
                                                    type_: inner, ..
                                                },
                                            ],
                                        )
                                        | (
                                            2,
                                            "get",
                                            [
                                                crate::KmTypeProjection::Type {
                                                    type_: inner, ..
                                                },
                                            ]
                                            | [
                                                _,
                                                crate::KmTypeProjection::Type {
                                                    type_: inner, ..
                                                },
                                            ],
                                        ) => Some(inner),
                                        _ => None,
                                    };
                                if inner_km.is_some_and(|inner| {
                                    km_type_is_composable_for_jvm(inner, want_ty, program, kp)
                                }) {
                                    continue;
                                }
                            }
                        }
                    }
                    return false;
                }
                Op::InstanceGet { field, .. }
                | Op::StaticGet {
                    field: FieldTarget::Field(field),
                    ..
                } => {
                    let field_jvm_ty = s.field(field).ty;
                    // Check property metadata for backing field, OR capture field of a composable
                    // lambda class (whose enclosing method's metadata is checked when folding).
                    let field_is_comp = kp
                        .decl_of_field(field)
                        .and_then(|d| kp.index().property(d))
                        .is_some_and(|p| {
                            km_type_is_composable_for_jvm(&p.return_type, field_jvm_ty, program, kp)
                        })
                        || kp
                            .library()
                            .field(field)
                            .and_then(|d| kp.library().property(d))
                            .is_some_and(|p| {
                                km_type_is_composable_for_jvm(
                                    &p.return_type,
                                    field_jvm_ty,
                                    program,
                                    kp,
                                )
                            })
                        || (self.is_lambda_block
                            && program.method_def(self.method).is_some_and(|(c, _)| {
                                c.ty == program.symbols().field(field).class
                            }));
                    if !field_is_comp {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Looks up the `KmType` of `v` from parameter, field/property, or callee return metadata.
    fn km_type_of_value(&self, v: ValueId) -> Option<&crate::KmType> {
        let kp = self.cx.kotlin();
        if let Some(ps) = self.slots.iter().find(|sl| sl.value == v) {
            let decl = kp.decl_of_method(self.method)?;
            let km_fn = kp.index().function(decl)?;
            return match ps.kind {
                ParamSlotKind::Context(ci) => km_fn.context_parameters.get(ci).map(|p| &p.type_),
                ParamSlotKind::ExtensionReceiver => km_fn.receiver_parameter_type.as_ref(),
                ParamSlotKind::ValueParam(vi) => km_fn.value_parameters.get(vi).map(|p| &p.type_),
                ParamSlotKind::DispatchReceiver | ParamSlotKind::LambdaParam(_) => None,
            };
        }
        let op = ir_def_op(self.ir, v)?;
        match *op {
            Op::InstanceGet { field, .. }
            | Op::StaticGet {
                field: FieldTarget::Field(field),
                ..
            } => kp
                .decl_of_field(field)
                .and_then(|d| kp.index().property(d))
                .map(|p| &p.return_type)
                .or_else(|| {
                    kp.library()
                        .field(field)
                        .and_then(|d| kp.library().property(d))
                        .map(|p| &p.return_type)
                }),
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => kp
                .decl_of_method(m)
                .and_then(|d| {
                    kp.index()
                        .function(d)
                        .map(|f| &f.return_type)
                        .or_else(|| kp.index().property(d).map(|p| &p.return_type))
                })
                .or_else(|| {
                    kp.library().method(m).and_then(|d| {
                        kp.library()
                            .function(d)
                            .map(|f| &f.return_type)
                            .or_else(|| kp.library().property(d).map(|p| &p.return_type))
                    })
                }),
            _ => None,
        }
    }

    fn analyze_replace_groups(&mut self) -> Result<(), KotlinRefusal> {
        let mut starts = BTreeSet::new();
        let mut ends = BTreeSet::new();
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            {
                if self.roles.start_replace_group.contains(&m) {
                    let ops = self.ir.operands_of(args);
                    if ops.get(1).and_then(|&v| ir_const_i32(self.ir, v)).is_none() {
                        return Err(KotlinRefusal::new(
                            "compose: non-constant startReplaceGroup key",
                        ));
                    }
                    starts.insert(ii);
                } else if self.roles.end_replace_group.contains(&m)
                    && !self.roles.end_movable_group.contains(&m)
                {
                    ends.insert(ii);
                }
            }
        }
        if starts.is_empty() && ends.is_empty() {
            return Ok(());
        }
        // Check balance on reduced CFG (excluding `deleted_edges`, including catch edges): depth
        // must stay >= 0 and reach 0 at every `Return`.
        if !self.check_group_balance(&starts, &ends, false)? {
            return Err(KotlinRefusal::new("compose: unmatched startReplaceGroup"));
        }
        for ii in starts {
            self.mark_inst(ii, ComposeRole::StartReplaceGroup);
        }
        for ii in ends {
            self.mark_inst(ii, ComposeRole::EndReplaceGroup);
        }
        Ok(())
    }

    fn analyze_movable_groups(&mut self) -> Result<(), KotlinRefusal> {
        let mut starts: Vec<(InstId, CodeUnit, ValueId)> = Vec::new();
        let mut ends: BTreeSet<InstId> = BTreeSet::new();
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            {
                if self.roles.start_movable_group.contains(&m) {
                    let ops = self.ir.operands_of(args);
                    if ops.get(1).and_then(|&v| ir_const_i32(self.ir, v)).is_none() {
                        return Err(KotlinRefusal::new(
                            "compose: key: non-constant startMovableGroup key",
                        ));
                    }
                    let key_arg = *ops
                        .get(2)
                        .ok_or_else(|| KotlinRefusal::new("compose: key: missing key operand"))?;
                    starts.push((ii, inst.at, key_arg));
                } else if self.roles.end_movable_group.contains(&m) {
                    ends.insert(ii);
                }
            }
        }
        if starts.is_empty() && ends.is_empty() {
            return Ok(());
        }

        let start_set: BTreeSet<InstId> = starts.iter().map(|(ii, _, _)| *ii).collect();
        if !self.check_group_balance(&start_set, &ends, true)? {
            return Err(KotlinRefusal::new(
                "compose: key: unmatched or throwing movable group",
            ));
        }

        // For each `startMovableGroup`, find all reachable matching `endMovableGroup`s on the
        // reduced CFG: a valid `key(..) { body }` must have ONE unique matching `endMovableGroup`
        // (an early `return` / `break` / `continue` leaving `key` emits a second `endMovableGroup`
        // on the exit path, as in `KeyReturn`!).
        let mut join_keys_marked = BTreeSet::new();
        for (start_ii, start_at, key_arg) in &starts {
            let matching_ends = self.find_matching_ends(*start_ii, &start_set, &ends)?;
            if matching_ends.len() != 1 {
                return Err(KotlinRefusal::new(
                    "compose: key: return or jump leaves movable group",
                ));
            }
            let Some(&end_ii) = matching_ends.iter().next() else {
                return Err(KotlinRefusal::new("compose: key: missing endMovableGroup"));
            };
            let end_at = self
                .ir
                .inst(end_ii)
                .map(|i| i.at)
                .ok_or_else(|| KotlinRefusal::new("compose: key: invalid endMovableGroup"))?;

            // Collect `joinKey` tree feeding `key_arg` (settled §9 fact: left-associative binary tree).
            let mut tree_insts = Vec::new();
            self.collect_join_key_tree(*key_arg, &mut tree_insts)?;
            let mut join_key_ats = Vec::with_capacity(tree_insts.len());
            for jk_ii in tree_insts {
                if let Some(jk_inst) = self.ir.inst(jk_ii) {
                    join_key_ats.push(jk_inst.at);
                    join_keys_marked.insert(jk_ii);
                }
            }
            self.movable_groups.push(MovableGroupSite {
                start_at: *start_at,
                end_at,
                join_key_ats,
            });
        }

        for (ii, _, _) in starts {
            self.mark_inst(ii, ComposeRole::StartMovableGroup);
        }
        for ii in ends {
            self.mark_inst(ii, ComposeRole::EndMovableGroup);
        }
        for ii in join_keys_marked {
            self.mark_inst(ii, ComposeRole::JoinKey);
        }
        Ok(())
    }

    fn collect_join_key_tree(
        &self,
        root: ValueId,
        out: &mut Vec<InstId>,
    ) -> Result<(), KotlinRefusal> {
        // Explicit iterative post-order traversal capped at 32 `joinKey` nodes (matching
        // `passes.rs::flatten_movable_keys`) with fuel charging.
        let mut stack: Vec<(ValueId, bool)> = vec![(root, false)];
        let mut visited: BTreeSet<ValueId> = BTreeSet::new();
        let mut join_count = 0usize;

        while let Some((v, expanded)) = stack.pop() {
            if expanded {
                if let Some(ii) = self.ir.value(v).and_then(|val| val.def.inst()) {
                    out.push(ii);
                }
                continue;
            }
            self.charge(1)?;
            let Some(ii) = self.ir.value(v).and_then(|val| val.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            }) = self.ir.inst(ii).map(|i| i.op)
            else {
                continue;
            };
            if !self.roles.join_key.contains(&m) {
                continue;
            }
            if !visited.insert(v) {
                return Err(KotlinRefusal::new("compose: key: cyclic or shared joinKey"));
            }
            join_count += 1;
            if join_count > 32 {
                return Err(KotlinRefusal::new("compose: key: joinKey tree too deep"));
            }
            // `joinKey` result must be used ONLY by its parent `joinKey` or `startMovableGroup`.
            if self.term_uses.contains_key(&v) {
                return Err(KotlinRefusal::new("compose: key: joinKey result escapes"));
            }
            if let Some(uses) = self.value_uses.get(&v) {
                if uses.len() != 1 {
                    return Err(KotlinRefusal::new(
                        "compose: key: joinKey result used multiple times",
                    ));
                }
            }
            stack.push((v, true));
            let ops = self.ir.operands_of(args);
            if let (Some(&a), Some(&b)) = (ops.get(1), ops.get(2)) {
                stack.push((b, false));
                stack.push((a, false));
            }
        }
        Ok(())
    }

    /// Checks that `starts` and `ends` balance on every path in the reduced CFG (excluding
    /// `deleted_edges`, including exception catch edges), never going negative and ending at depth
    /// 0 on every `Return` (and every `Throw` / catch exit when `forbid_throw_inside` is true).
    fn check_group_balance(
        &self,
        starts: &BTreeSet<InstId>,
        ends: &BTreeSet<InstId>,
        forbid_throw_inside: bool,
    ) -> Result<bool, KotlinRefusal> {
        let mut entry_depth: BTreeMap<BlockId, usize> = BTreeMap::new();
        let mut queue = VecDeque::new();
        let entry = BlockId(0);
        entry_depth.insert(entry, 0);
        queue.push_back(entry);

        while let Some(bid) = queue.pop_front() {
            self.charge(1)?;
            let Some(&entry_d) = entry_depth.get(&bid) else {
                continue;
            };
            let mut depth = entry_d;
            let Some(blk) = self.ir.block(bid) else {
                return Ok(false);
            };
            let mut max_depth_in_block = depth;
            for &ii in &blk.insts {
                if starts.contains(&ii) {
                    let Some(d) = depth.checked_add(1) else {
                        return Ok(false);
                    };
                    depth = d;
                    max_depth_in_block = max_depth_in_block.max(depth);
                } else if ends.contains(&ii) {
                    let Some(d) = depth.checked_sub(1) else {
                        return Ok(false);
                    };
                    depth = d;
                }
            }
            // Walk catch handlers too (prevents catch-handler loops from escaping balance checks).
            for c in &blk.catches {
                if forbid_throw_inside && max_depth_in_block != 0 {
                    return Ok(false);
                }
                if let Some(&prev) = entry_depth.get(&c.handler) {
                    if prev != entry_d {
                        return Ok(false);
                    }
                } else {
                    entry_depth.insert(c.handler, entry_d);
                    queue.push_back(c.handler);
                }
            }
            match blk.term {
                Terminator::Return(_) => {
                    if depth != 0 {
                        return Ok(false);
                    }
                }
                Terminator::Throw(_) => {
                    if forbid_throw_inside && depth != 0 {
                        return Ok(false);
                    }
                }
                _ => {
                    for (ek, succ) in block_edges(self.ir, bid) {
                        if self.is_edge_deleted(bid, ek) {
                            continue;
                        }
                        if let Some(&prev) = entry_depth.get(&succ) {
                            if prev != depth {
                                return Ok(false);
                            }
                        } else {
                            entry_depth.insert(succ, depth);
                            queue.push_back(succ);
                        }
                    }
                }
            }
        }
        // Reject any `start` or `end` sitting in a block not visited (unreachable or orphaned).
        for &ii in starts.iter().chain(ends.iter()) {
            if let Some(&bb) = self.inst_block.get(ii.index()) {
                if !entry_depth.contains_key(&bb) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Finds every `end` instruction that closes the group opened at `start_ii` (depth drops from
    /// 1 back to 0). Keyed by `BlockId -> usize` depth (failing immediately on any depth mismatch)
    /// and fuel-charged per visited block so loops can never diverge.
    fn find_matching_ends(
        &self,
        start_ii: InstId,
        starts: &BTreeSet<InstId>,
        ends: &BTreeSet<InstId>,
    ) -> Result<BTreeSet<InstId>, KotlinRefusal> {
        let mut found = BTreeSet::new();
        let Some(&start_bb) = self.inst_block.get(start_ii.index()) else {
            return Ok(found);
        };
        // Walk from `start_ii` onward in `start_bb`, then BFS successors while depth > 0.
        let mut visited: BTreeMap<BlockId, usize> = BTreeMap::new();
        let mut queue: VecDeque<(BlockId, usize)> = VecDeque::new();

        if let Some(blk) = self.ir.block(start_bb) {
            let mut active = false;
            let mut depth = 0usize;
            for &ii in &blk.insts {
                if ii == start_ii {
                    active = true;
                    depth = 1;
                    continue;
                }
                if !active {
                    continue;
                }
                if starts.contains(&ii) {
                    depth = depth
                        .checked_add(1)
                        .ok_or_else(|| KotlinRefusal::new("compose: key: nesting overflow"))?;
                } else if ends.contains(&ii) {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        found.insert(ii);
                        return Ok(found);
                    }
                }
            }
            if active && depth > 0 {
                if !blk.catches.is_empty() || matches!(blk.term, Terminator::Throw(_)) {
                    return Err(KotlinRefusal::new(
                        "compose: key: exception leaves movable group",
                    ));
                }
                for (ek, succ) in block_edges(self.ir, start_bb) {
                    if !self.is_edge_deleted(start_bb, ek) {
                        if let Some(&prev) = visited.get(&succ) {
                            if prev != depth {
                                return Err(KotlinRefusal::new(
                                    "compose: key: unbalanced movable group",
                                ));
                            }
                        } else {
                            visited.insert(succ, depth);
                            queue.push_back((succ, depth));
                        }
                    }
                }
            }
        }

        while let Some((bid, mut depth)) = queue.pop_front() {
            self.charge(1)?;
            let Some(blk) = self.ir.block(bid) else {
                continue;
            };
            let mut closed = false;
            for &ii in &blk.insts {
                if starts.contains(&ii) {
                    depth = depth
                        .checked_add(1)
                        .ok_or_else(|| KotlinRefusal::new("compose: key: nesting overflow"))?;
                } else if ends.contains(&ii) {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        found.insert(ii);
                        closed = true;
                        break;
                    }
                }
            }
            if !closed && depth > 0 {
                if !blk.catches.is_empty() || matches!(blk.term, Terminator::Throw(_)) {
                    return Err(KotlinRefusal::new(
                        "compose: key: exception leaves movable group",
                    ));
                }
                for (ek, succ) in block_edges(self.ir, bid) {
                    if !self.is_edge_deleted(bid, ek) {
                        if let Some(&prev) = visited.get(&succ) {
                            if prev != depth {
                                return Err(KotlinRefusal::new(
                                    "compose: key: unbalanced movable group",
                                ));
                            }
                        } else {
                            visited.insert(succ, depth);
                            queue.push_back((succ, depth));
                        }
                    }
                }
            }
        }
        Ok(found)
    }

    /// Computes `deleted_blocks` from `deleted_edges`, marks pure constants feeding only deleted
    /// instructions, runs the iterative scaffolding-test CFG reduction of `docs/VERIFY.md` §6.3
    /// check 1, and verifies `docs/VERIFY.md` §6.3 checks 1–3!
    fn finalize_and_verify(mut self) -> Result<AnalyzedCompose, KotlinRefusal> {
        // Compute reachable blocks from entry without `deleted_edges`.
        let mut reachable = BTreeSet::new();
        let mut queue = VecDeque::new();
        reachable.insert(BlockId(0));
        queue.push_back(BlockId(0));
        while let Some(bid) = queue.pop_front() {
            self.charge(1)?;
            for (ek, succ) in block_edges(self.ir, bid) {
                if !self.is_edge_deleted(bid, ek) && reachable.insert(succ) {
                    queue.push_back(succ);
                }
            }
            // Also include catch handlers of reachable blocks.
            if let Some(blk) = self.ir.block(bid) {
                for c in &blk.catches {
                    if reachable.insert(c.handler) {
                        queue.push_back(c.handler);
                    }
                }
            }
        }

        let mut deleted_blocks: Vec<BlockId> = Vec::new();
        for bi in 0..self.ir.blocks.len() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            if !reachable.contains(&bid) {
                deleted_blocks.push(bid);
            }
        }
        let deleted_block_set: BTreeSet<BlockId> = deleted_blocks.iter().copied().collect();

        // Check that every instruction in every deleted block is a valid Compose scaffolding op.
        for &bid in &deleted_blocks {
            if let Some(blk) = self.ir.block(bid) {
                for &ii in &blk.insts {
                    // V2 `canon_orig.rs` Check 1b forbids non-Compose invokes (including
                    // `Enum.ordinal()`) inside deleted blocks `B_d`: refuse here so `plan_check`
                    // and V2 agree 100%.
                    if self.enum_ordinal_insts.contains(&ii) {
                        return Err(KotlinRefusal::new(
                            "compose: deleted block holds enum ordinal call",
                        ));
                    }
                    if self.deleted_insts.contains_key(&ii) {
                        continue;
                    }
                    let Some(inst) = self.ir.inst(ii) else {
                        continue;
                    };
                    match inst.op {
                        Op::Const { .. } => {
                            self.mark_inst(ii, ComposeRole::Const);
                        }
                        Op::Phi { .. } | Op::Binary { .. } => {
                            self.mark_inst(ii, ComposeRole::Mask);
                        }
                        _ => {
                            return Err(KotlinRefusal::new(
                                "compose: deleted block holds user instruction",
                            ));
                        }
                    }
                }
            }
        }

        // Mark `Const` instructions whose ONLY uses are in `deleted_insts` or `deleted_blocks`
        // (or scaffolding tests) as `ComposeRole::Const`.
        for (idx, inst) in self.ir.insts.iter().enumerate() {
            let ii = InstId(u32::try_from(idx).unwrap_or(u32::MAX));
            if self.deleted_insts.contains_key(&ii) {
                continue;
            }
            if let Op::Const { dst, .. } = inst.op {
                let uses_ok = self
                    .value_uses
                    .get(&dst)
                    .is_none_or(|us| us.iter().all(|u| self.deleted_insts.contains_key(u)));
                let terms_ok = self.term_uses.get(&dst).is_none_or(|bs| {
                    bs.iter().all(|&b| {
                        deleted_block_set.contains(&b) || self.is_scaffolding_test_block(b)
                    })
                });
                if uses_ok
                    && terms_ok
                    && (self.value_uses.contains_key(&dst) || self.term_uses.contains_key(&dst))
                {
                    self.mark_inst(ii, ComposeRole::Const);
                }
            }
        }

        // VERIFY §6.3 check 1: every deleted edge must leave a scaffolding test, and iterative
        // reduction (threading empty blocks, collapsing scaffolding tests with 1 edge or identical
        // reduced targets) MUST eliminate every remaining scaffolding test!
        for &(bid, _) in &self.deleted_edges {
            if !deleted_block_set.contains(&bid) && !self.is_scaffolding_test_block(bid) {
                return Err(KotlinRefusal::new(
                    "compose: deleted edge does not leave scaffolding test",
                ));
            }
        }
        self.verify_scaffolding_test_reduction(&deleted_block_set)?;

        // VERIFY §6.3 check 3: verify every remaining instruction (outside `deleted_insts` and
        // `deleted_blocks`) that uses `composer_vals`, `changed_params`, `default_params`, or any
        // value defined by `deleted_insts` is ONLY:
        // - a verified composable call or composable-lambda call,
        // - a validated `($default & bit)` instruction (`allowed_default_and_insts`) using only
        //   `default_params`, OR
        // - an `Op::Phi` whose forbidden operands lie strictly on edges in `deleted_edges` or from
        //   blocks in `deleted_blocks`!
        let mut deleted_defs: BTreeSet<ValueId> = BTreeSet::new();
        for &ii in self.deleted_insts.keys() {
            if let Some(d) = self.ir.inst(ii).and_then(|i| i.op.dst()) {
                deleted_defs.insert(d);
            }
        }
        let mut forbidden_remaining: BTreeSet<ValueId> = BTreeSet::new();
        forbidden_remaining.extend(&self.composer_vals);
        forbidden_remaining.extend(&self.changed_params);
        forbidden_remaining.extend(&self.default_params);
        forbidden_remaining.extend(&deleted_defs);

        for (bi, blk) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            if deleted_block_set.contains(&bid) {
                continue;
            }
            for &ii in &blk.insts {
                if self.deleted_insts.contains_key(&ii)
                    || self.composable_call_insts.contains(&ii)
                    || self.composable_lambda_insts.contains(&ii)
                    || self.consume_insts.contains(&ii)
                    || self.allowed_default_and_insts.contains(&ii)
                {
                    continue;
                }
                let Some(inst) = self.ir.inst(ii) else {
                    continue;
                };
                if let Op::Phi { args, .. } = inst.op {
                    let ops = self.ir.operands_of(args);
                    if ops.len() != blk.preds.len() {
                        if ops.iter().any(|u| forbidden_remaining.contains(u)) {
                            return Err(KotlinRefusal::new(
                                "compose: unelided composer or mask in phi",
                            ));
                        }
                        continue;
                    }
                    for (pred, &val) in blk.preds.iter().zip(ops) {
                        if forbidden_remaining.contains(&val)
                            && !deleted_block_set.contains(&pred.block)
                            && !self.is_edge_deleted(pred.block, pred.edge)
                        {
                            return Err(KotlinRefusal::new(
                                "compose: unelided composer or mask in remaining phi",
                            ));
                        }
                    }
                    continue;
                }
                if self
                    .ir
                    .uses_of(inst)
                    .any(|u| forbidden_remaining.contains(&u))
                {
                    return Err(KotlinRefusal::new("compose: unelided composer or mask use"));
                }
            }
            // Remaining terminator may use a deleted/mask value ONLY if it is a scaffolding test
            // (which `verify_scaffolding_test_reduction` already proved reduces to `Goto`).
            if !self.is_scaffolding_test_block(bid)
                && blk
                    .term
                    .uses()
                    .into_iter()
                    .flatten()
                    .any(|u| forbidden_remaining.contains(&u))
            {
                return Err(KotlinRefusal::new(
                    "compose: unelided composer or mask in terminator",
                ));
            }
        }

        let mut deleted_ats = BTreeMap::new();
        let mut deleted_insts_vec = Vec::with_capacity(self.deleted_insts.len());
        for (ii, role) in self.deleted_insts {
            if let Some(inst) = self.ir.inst(ii) {
                deleted_ats.entry(inst.at).or_insert(role);
            }
            deleted_insts_vec.push((ii, role));
        }

        let deleted_edges_vec: Vec<(BlockId, EdgeKind)> = self.deleted_edges.into_iter().collect();
        let composer_ast_param = Some(
            self.slots
                .iter()
                .filter(|s| s.ast_param_index.is_some())
                .count(),
        );

        Ok(AnalyzedCompose {
            is_lambda_block: self.is_lambda_block,
            elision: ComposeElision {
                deleted_edges: deleted_edges_vec,
                deleted_blocks,
                deleted_insts: deleted_insts_vec,
                restart: self.restart_tails,
            },
            roles: self.roles,
            slots: self.slots,
            changed_count: self.changed_params.len(),
            default_count: self.default_params.len(),
            composer_ast_param,
            deleted_ats,
            remember_scaffolding_ats: self.remember_scaffolding_ats,
            remembers: self.remembers,
            calls: self.calls,
            consume_sites: self.consume_sites,
            movable_groups: self.movable_groups,
        })
    }

    /// Implements `docs/VERIFY.md` §6.3 check 1's iterative CFG reduction over remaining blocks:
    /// repeatedly reduces any scaffolding test with 1 remaining edge, or whose remaining targets
    /// all thread through empty `Goto` blocks to the same block, into a `Goto`. Refuses if any
    /// remaining scaffolding test survives unreduced.
    fn verify_scaffolding_test_reduction(
        &self,
        deleted_block_set: &BTreeSet<BlockId>,
    ) -> Result<(), KotlinRefusal> {
        let n = self.ir.blocks.len();
        // A remaining block is empty if it contains zero remaining instructions after removing
        // `I_d` (note: `RememberKey`, `RememberParam`, and `StartMovableGroup` are replaced by
        // pseudo-instructions in VERIFY §6.3 and therefore count as non-empty!).
        let mut is_empty: Vec<bool> = vec![false; n];
        let mut reduced_goto: Vec<Option<BlockId>> = vec![None; n];
        let mut remaining_scaffolding: BTreeSet<BlockId> = BTreeSet::new();

        for (bi, blk) in self.ir.blocks.iter().enumerate() {
            let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
            if deleted_block_set.contains(&bid) {
                continue;
            }
            let has_remaining_inst = blk.insts.iter().any(|&ii| {
                matches!(
                    self.deleted_insts.get(&ii),
                    None | Some(
                        ComposeRole::RememberKey
                            | ComposeRole::RememberParam { .. }
                            | ComposeRole::StartMovableGroup
                    )
                )
            });
            if let Some(slot) = is_empty.get_mut(bi) {
                *slot = !has_remaining_inst;
            }

            if self.is_scaffolding_test_block(bid) {
                remaining_scaffolding.insert(bid);
            } else if let Terminator::Goto(t) = blk.term {
                if let Some(slot) = reduced_goto.get_mut(bi) {
                    *slot = Some(t);
                }
            }
        }

        if remaining_scaffolding.is_empty() {
            return Ok(());
        }

        // Thread a target block through empty `Goto` blocks (with cycle guard).
        let thread =
            |start: BlockId, is_empty: &[bool], reduced_goto: &[Option<BlockId>]| -> BlockId {
                let mut cur = start;
                let mut seen = BTreeSet::new();
                while seen.insert(cur) {
                    let idx = cur.index();
                    if is_empty.get(idx).copied().unwrap_or(false) {
                        if let Some(next) = reduced_goto.get(idx).and_then(|&g| g) {
                            cur = next;
                            continue;
                        }
                    }
                    break;
                }
                cur
            };

        let mut progress = true;
        while progress && !remaining_scaffolding.is_empty() {
            progress = false;
            let pending: Vec<BlockId> = remaining_scaffolding.iter().copied().collect();
            for bid in pending {
                self.charge(1)?;
                let mut targets: Vec<BlockId> = Vec::new();
                for (ek, succ) in block_edges(self.ir, bid) {
                    if !self.is_edge_deleted(bid, ek) && !deleted_block_set.contains(&succ) {
                        targets.push(succ);
                    }
                }
                if let [only] = targets.as_slice() {
                    if let Some(slot) = reduced_goto.get_mut(bid.index()) {
                        *slot = Some(*only);
                    }
                    remaining_scaffolding.remove(&bid);
                    progress = true;
                    continue;
                }
                if let Some((&first_raw, rest)) = targets.split_first() {
                    let first = thread(first_raw, &is_empty, &reduced_goto);
                    if rest
                        .iter()
                        .all(|&t| thread(t, &is_empty, &reduced_goto) == first)
                    {
                        if let Some(slot) = reduced_goto.get_mut(bid.index()) {
                            *slot = Some(first);
                        }
                        remaining_scaffolding.remove(&bid);
                        progress = true;
                    }
                }
            }
        }

        if !remaining_scaffolding.is_empty() {
            return Err(KotlinRefusal::new("compose: unreduced scaffolding test"));
        }
        Ok(())
    }

    fn is_scaffolding_test_block(&self, bid: BlockId) -> bool {
        if self.dirty_default_test_bbs.contains(&bid) {
            return true;
        }
        let Some(blk) = self.ir.block(bid) else {
            return false;
        };
        if !matches!(blk.term, Terminator::If { .. } | Terminator::Switch { .. }) {
            return false;
        }
        blk.term.uses().into_iter().flatten().any(|u| {
            self.changed_params.contains(&u)
                || self.mask_vals.contains(&u)
                || self
                    .ir
                    .value(u)
                    .and_then(|v| v.def.inst())
                    .is_some_and(|ii| self.deleted_insts.contains_key(&ii))
        })
    }
}

fn km_type_is_composable(ty: &crate::KmType) -> bool {
    ty.annotations
        .iter()
        .any(|a| a.class_name == "androidx/compose/runtime/Composable")
}

/// Returns the JVM `FunctionN` arity of `ty` when `ty` is in `RuntimeRole::FunctionFamily` (or
/// named `Lkotlin/jvm/functions/FunctionN;`).
pub(crate) fn function_interface_arity(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    ty: TypeId,
) -> Option<usize> {
    let s = program.symbols();
    let desc = s.type_desc(ty);
    if let Some(rest) = desc
        .strip_prefix("Lkotlin/jvm/functions/Function")
        .and_then(|r| r.strip_suffix(';'))
    {
        if let Ok(n) = rest.parse::<usize>() {
            return Some(n);
        }
    }
    if !kp
        .runtime()
        .types(RuntimeRole::FunctionFamily)
        .contains(&ty)
    {
        return None;
    }
    let def = program.class(ty)?;
    if !def.access.is_interface() || def.methods.len() != 1 {
        return None;
    }
    let only = def.methods.first()?;
    let proto = s.get_proto(s.method(only.id).proto)?;
    if proto.params.iter().all(|&pt| s.is_reference(pt)) {
        Some(proto.params.len())
    } else {
        None
    }
}

/// Whether `km` is a `@Composable` function type for JVM type `jvm_ty`: either explicitly
/// annotated `androidx/compose/runtime/Composable`, OR a non-suspend `kotlin/Function{k}` whose
/// JVM `Function{n}` interface has the exact Compose plugin arity expansion
/// `n == k + 1 + ceil(k / 10).max(1)` (when R8 stripped `@Composable` from `KmType::annotations`).
pub(crate) fn km_type_is_composable_for_jvm(
    km: &crate::KmType,
    jvm_ty: TypeId,
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
) -> bool {
    if km_type_is_composable(km) {
        return true;
    }
    let crate::KmClassifier::Class(name) = &km.classifier else {
        return false;
    };
    let Some(arity_s) = name.strip_prefix("kotlin/Function") else {
        return false;
    };
    let Ok(k) = arity_s.parse::<usize>() else {
        return false;
    };
    let Some(jvm_n) = function_interface_arity(program, kp, jvm_ty) else {
        return false;
    };
    let expected = k + 1 + k.div_ceil(10).max(1);
    jvm_n == expected
}

/// Recognises R8's discarded implicit null-check `((Integer) p2).getClass()` emitted inside a
/// restart lambda `Function2.invoke(Object composer, Object changed)` in place of an unused
/// `((Number) p2).intValue()`.
fn is_r8_param_null_check_get_class(
    s: &dexrs_model::Symbols,
    ir: &MethodIr,
    dst: Option<ValueId>,
    m: MethodId,
    ops: &[ValueId],
) -> bool {
    let sym = s.method(m);
    if s.type_desc(sym.class) != "Ljava/lang/Object;"
        || s.get_string(sym.name) != Some("getClass")
        || s.proto_descriptor(sym.proto) != "()Ljava/lang/Class;"
    {
        return false;
    }
    if let Some(d) = dst {
        let used_in_inst = ir.insts.iter().any(|i| ir.uses_of(i).any(|u| u == d));
        let used_in_term = ir
            .blocks
            .iter()
            .any(|b| b.term.uses().into_iter().flatten().any(|u| u == d));
        if used_in_inst || used_in_term {
            return false;
        }
    }
    ops.first().is_some_and(|&arg0| {
        let mut cur = arg0;
        for _ in 0..4 {
            if ir.params.get(1) == Some(&cur) || ir.params.get(2) == Some(&cur) {
                return true;
            }
            if let Some(Op::CheckCast { obj, .. }) = ir_def_op(ir, cur) {
                cur = *obj;
            } else {
                break;
            }
        }
        false
    })
}

fn is_box_or_unbox(s: &dexrs_model::Symbols, m: MethodId) -> bool {
    let sym = s.method(m);
    let cls_desc = s.type_desc(sym.class);
    cls_desc.starts_with("Ljava/lang/")
        && matches!(
            s.get_string(sym.name),
            Some(
                "valueOf"
                    | "intValue"
                    | "longValue"
                    | "floatValue"
                    | "doubleValue"
                    | "booleanValue"
                    | "byteValue"
                    | "shortValue"
                    | "charValue"
            )
        )
}

fn ir_def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    let ii = ir.value(v)?.def.inst()?;
    Some(&ir.inst(ii)?.op)
}

fn ir_const_i32(ir: &MethodIr, v: ValueId) -> Option<i32> {
    match ir_def_op(ir, v)? {
        Op::Const {
            value: ConstValue::I32(n),
            ..
        } => Some(*n),
        _ => None,
    }
}

fn is_zero_placeholder(ir: &MethodIr, v: ValueId) -> bool {
    matches!(
        ir_def_op(ir, v),
        Some(Op::Const {
            value: ConstValue::I32(0) | ConstValue::I64(0),
            ..
        })
    )
}

/// Number of leading non-value JVM arguments before the first `$default`-indexed value parameter
/// of composable `callee` (context parameters + extension receiver).
fn callee_ext_offset(kp: &crate::plan::KotlinProgram, callee: MethodId, c_pos: usize) -> usize {
    if let Some(decl) = kp.decl_of_method(callee) {
        if let Some(f) = kp.index().function(decl) {
            return c_pos.saturating_sub(f.value_parameters.len());
        }
    }
    if let Some(decl) = kp.library().method(callee) {
        if let Some(f) = kp.library().function(decl) {
            return c_pos.saturating_sub(f.value_parameters.len());
        }
    }
    0
}

fn block_edges(ir: &MethodIr, bid: BlockId) -> Vec<(EdgeKind, BlockId)> {
    let Some(blk) = ir.block(bid) else {
        return Vec::new();
    };
    match blk.term {
        Terminator::Goto(t) => {
            let ek = if blk.term_at.is_some() {
                EdgeKind::Jump
            } else {
                EdgeKind::Fallthrough
            };
            vec![(ek, t)]
        }
        Terminator::If { then_, else_, .. } => {
            vec![(EdgeKind::IfTrue, then_), (EdgeKind::IfFalse, else_)]
        }
        Terminator::Switch { table, default, .. } => {
            let mut out = Vec::new();
            if let Some(st) = ir.switch_tables.get(table.index()) {
                for c in &st.cases {
                    out.push((EdgeKind::Switch(c.key), c.target));
                }
            }
            out.push((EdgeKind::SwitchDefault, default));
            out
        }
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => Vec::new(),
    }
}

/// Checks whether `root` in `ir` is used solely to feed `Terminator::Return(Some(_))`
/// (optionally through `Op::Phi` nodes), never passed to a call, store, or branch condition.
fn is_value_only_returned(ir: &MethodIr, root: ValueId) -> bool {
    let mut work: Vec<ValueId> = vec![root];
    let mut seen: BTreeSet<ValueId> = BTreeSet::new();
    let mut saw_return = false;
    while let Some(v) = work.pop() {
        if !seen.insert(v) {
            continue;
        }
        if seen.len() > 8 {
            return false;
        }
        for inst in &ir.insts {
            if !ir.uses_of(inst).any(|u| u == v) {
                continue;
            }
            if let Op::Phi { dst, .. } = inst.op {
                work.push(dst);
            } else {
                return false;
            }
        }
        for blk in &ir.blocks {
            match blk.term {
                Terminator::Return(Some(rv)) if rv == v => {
                    saw_return = true;
                }
                other if other.uses().into_iter().flatten().any(|u| u == v) => {
                    return false;
                }
                _ => {}
            }
        }
    }
    saw_return
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{KotlinOptions, plan as run_kotlin_plan};
    use dexrs_ir::{Fuel, IrBuilder, MethodMeta, TypeHint};

    fn with_clean_compose_cx(f: impl FnOnce(&PlanCx<'_>, &Program<'_>)) {
        let dex_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/k3_compose/clean-compose.dex");
        let bytes = std::fs::read(&dex_path).expect("read clean-compose.dex");
        let dex = dexrs_format::Dex::open(&bytes).expect("parse dex");
        let mut program = Program::new();
        program
            .add_dex("classes.dex", dex, dexrs_model::Role::Primary)
            .expect("add dex");
        let lift = |m: MethodId| -> Option<MethodIr> {
            let mut f = Fuel::new(2_000_000);
            dexrs_lift::lift_method(&program, m, &mut f).ok()
        };
        let mut fuel = Fuel::new(2_000_000);
        let kp = run_kotlin_plan(&program, &KotlinOptions::default(), &lift, &mut fuel);
        let lang_fn = |_: dexrs_idioms::UnitId| true;
        let unit_of = |_: ClassId| None;
        let cx = PlanCx::new(
            &program,
            &kp,
            &lang_fn,
            &unit_of,
            None,
            &lift,
            Fuel::new(100_000),
        );
        f(&cx, &program);
    }

    #[test]
    fn find_remember_empty_test_terminates_on_cyclic_goto() {
        with_clean_compose_cx(|cx, _| {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let c = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            let rem_v = b.new_value(TypeHint::Ref);
            b.push_inst(
                b0,
                Op::Const {
                    dst: rem_v,
                    value: ConstValue::I32(0),
                },
                CodeUnit(0),
            );
            b.set_term(b0, Terminator::Goto(b0), Some(CodeUnit(2)));
            let ir = b.finish().expect("finish ir");
            let mut state = AnalysisState::new(AnalysisParams {
                cx,
                method: MethodId(0),
                ir: &ir,
                roles: ComposeRoles::default(),
                composer_param: c,
                changed_params: vec![ch],
                default_params: Vec::new(),
                slots: Vec::new(),
                is_lambda_block: false,
            })
            .expect("state");
            let err = state
                .find_remember_empty_test(b0, rem_v)
                .expect_err("cyclic goto must be refused");
            assert!(err.as_str().starts_with("compose: remember:"));
        });
    }

    #[test]
    fn parse_remember_invalid_rejects_exponential_or_dag_and_deep_chain() {
        with_clean_compose_cx(|cx, _| {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let c = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            let mut cur = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: cur,
                    value: ConstValue::I32(0),
                },
                CodeUnit(0),
            );
            // Build 30-level DAG: v_{i+1} = v_i | v_i (would take 2^30 steps recursively!).
            for i in 1..=30u32 {
                let next = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Binary {
                        dst: next,
                        op: BinOp::Or,
                        kind: dexrs_ir::NumKind::Int,
                        lhs: cur,
                        rhs: cur,
                    },
                    CodeUnit(i * 2),
                );
                cur = next;
            }
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(100)));
            let ir = b.finish().expect("finish ir");
            let mut state = AnalysisState::new(AnalysisParams {
                cx,
                method: MethodId(0),
                ir: &ir,
                roles: ComposeRoles::default(),
                composer_param: c,
                changed_params: vec![ch],
                default_params: Vec::new(),
                slots: Vec::new(),
                is_lambda_block: false,
            })
            .expect("state");
            let mut keys = Vec::new();
            let err = state
                .parse_remember_invalid(cur, &mut keys)
                .expect_err("DAG Or must be refused immediately");
            assert!(err.as_str().starts_with("compose: remember:"));
        });
    }

    #[test]
    fn movable_group_in_catch_handler_loop_is_refused_without_infinite_loop() {
        with_clean_compose_cx(|cx, _| {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let h = b.new_block(CodeUnit(4));
            let c = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            let k = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: k,
                    value: ConstValue::I32(123),
                },
                CodeUnit(0),
            );
            b.add_catch(b0, None, h);
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(2)));

            let start_m = MethodId(999_999);
            let ops = b.operands(&[c, k, c]);
            let start_ii = b.push_inst(
                h,
                Op::Invoke {
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(start_m),
                    args: ops,
                    dst: None,
                },
                CodeUnit(4),
            );
            b.set_term(h, Terminator::Goto(h), Some(CodeUnit(6)));
            let ir = b.finish().expect("finish ir");

            let mut roles = ComposeRoles::default();
            roles.start_movable_group.insert(start_m);
            let state = AnalysisState::new(AnalysisParams {
                cx,
                method: MethodId(0),
                ir: &ir,
                roles,
                composer_param: c,
                changed_params: vec![ch],
                default_params: Vec::new(),
                slots: Vec::new(),
                is_lambda_block: false,
            })
            .expect("state");
            let mut starts = BTreeSet::new();
            starts.insert(start_ii);
            let ends = BTreeSet::new();
            assert!(
                !state
                    .check_group_balance(&starts, &ends, true)
                    .expect("budget ok"),
                "catch-handler loop with unbalanced startMovableGroup must fail check_group_balance"
            );
            assert!(
                state.find_matching_ends(start_ii, &starts, &ends).is_err(),
                "find_matching_ends must refuse depth-increasing loop immediately"
            );
        });
    }

    #[test]
    fn collect_join_key_tree_caps_deep_chain() {
        with_clean_compose_cx(|cx, _| {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let c = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            let jk_m = MethodId(888_888);
            let mut cur = c;
            for i in 1..=40u32 {
                let next = b.new_value(TypeHint::Ref);
                let ops = b.operands(&[c, cur, c]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(jk_m),
                        args: ops,
                        dst: Some(next),
                    },
                    CodeUnit(i * 2),
                );
                cur = next;
            }
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(200)));
            let ir = b.finish().expect("finish ir");
            let mut roles = ComposeRoles::default();
            roles.join_key.insert(jk_m);
            let state = AnalysisState::new(AnalysisParams {
                cx,
                method: MethodId(0),
                ir: &ir,
                roles,
                composer_param: c,
                changed_params: vec![ch],
                default_params: Vec::new(),
                slots: Vec::new(),
                is_lambda_block: false,
            })
            .expect("state");
            let mut out = Vec::new();
            let err = state
                .collect_join_key_tree(cur, &mut out)
                .expect_err("40-deep joinKey chain must be refused");
            assert!(err.as_str().starts_with("compose: key:"));
        });
    }

    #[test]
    fn finalize_rejects_remaining_phi_reading_changed_and_unreduced_scaffolding_test() {
        with_clean_compose_cx(|cx, _| {
            // Build `if (p0 == 0) goto B1 else goto B2; B1: goto B3; B2: goto B3; B3: x = phi($changed, p0); return;`
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let b0 = b.new_block(CodeUnit(0));
            let b1 = b.new_block(CodeUnit(2));
            let b2 = b.new_block(CodeUnit(4));
            let b3 = b.new_block(CodeUnit(6));
            let p0 = b.new_param(TypeHint::Int32);
            let c = b.new_param(TypeHint::Ref);
            let ch = b.new_param(TypeHint::Int32);
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: p0,
                    rhs: None,
                    then_: b1,
                    else_: b2,
                },
                Some(CodeUnit(0)),
            );
            b.set_term(b1, Terminator::Goto(b3), Some(CodeUnit(2)));
            b.set_term(b2, Terminator::Goto(b3), Some(CodeUnit(4)));
            let phi_dst = b.new_value(TypeHint::Int32);
            let phi_ops = b.operands(&[ch, p0]);
            b.push_inst(
                b3,
                Op::Phi {
                    dst: phi_dst,
                    args: phi_ops,
                },
                CodeUnit(6),
            );
            b.set_term(b3, Terminator::Return(Some(phi_dst)), Some(CodeUnit(8)));
            let ir = b.finish().expect("finish ir");

            let state = AnalysisState::new(AnalysisParams {
                cx,
                method: MethodId(0),
                ir: &ir,
                roles: ComposeRoles::default(),
                composer_param: c,
                changed_params: vec![ch],
                default_params: Vec::new(),
                slots: Vec::new(),
                is_lambda_block: false,
            })
            .expect("state");
            assert!(
                state.finalize_and_verify().is_err(),
                "remaining Op::Phi reading $changed on non-deleted edge must be refused"
            );
        });
    }
}
