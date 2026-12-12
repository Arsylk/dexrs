//! Compose runtime role resolution and CFG-context disambiguation (`docs/KOTLIN.md` §2.2, §4.4).
//!
//! On d8 and `.r8` builds `RuntimeMap` resolves every Compose role by name/reference.
//! On obfuscated R8 builds (such as mobywatel), several Compose methods share identical JVM
//! descriptors (`()Z`: `getSkipping` vs `getDefaultsInvalid`; `()V`: `skipToGroupEnd` vs
//! `startDefaults` vs `endDefaults` vs `endReplaceGroup` vs `endMovableGroup`; static `()V`:
//! `traceEventEnd`), and R8 may devirtualise `Composer` calls onto `ComposerImpl`.
//!
//! [`ComposeRoles::for_method`] starts from `RuntimeMap` and disambiguates any unresolved or
//! ambiguous sub-roles from the composable's CFG context.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{
    Cond, ConstValue, FieldTarget, InstId, InvokeKind, InvokeTarget, MethodIr, Op, Terminator,
    ValueId,
};
use dexrs_model::{FieldId, MethodId, Program, ProtoId, TypeId};

use crate::cx::{KotlinRefusal, PlanCx};
use crate::plan::{RuntimeMap, RuntimeRole};

/// Resolved Compose runtime members for analysing one method's IR.
#[derive(Clone, Debug, Default)]
pub(crate) struct ComposeRoles {
    /// `Composer` interface and any devirtualised `ComposerImpl` class observed in the method.
    pub composer_types: BTreeSet<TypeId>,
    pub start_restart_group: BTreeSet<MethodId>,
    pub end_restart_group: BTreeSet<MethodId>,
    pub update_scope: BTreeSet<MethodId>,
    /// `ScopeUpdateScope` return types of `endRestartGroup` (for R8-inlined `updateScope`).
    pub scope_types: BTreeSet<TypeId>,
    pub get_skipping: BTreeSet<MethodId>,
    pub skip_to_group_end: BTreeSet<MethodId>,
    pub should_execute: BTreeSet<MethodId>,
    pub changed: BTreeSet<MethodId>,
    pub changed_instance: BTreeSet<MethodId>,
    pub is_trace_in_progress: BTreeSet<MethodId>,
    pub trace_event_start: BTreeSet<MethodId>,
    pub trace_event_end: BTreeSet<MethodId>,
    pub start_defaults: BTreeSet<MethodId>,
    pub end_defaults: BTreeSet<MethodId>,
    pub get_defaults_invalid: BTreeSet<MethodId>,
    pub remembered_value: BTreeSet<MethodId>,
    pub update_remembered_value: BTreeSet<MethodId>,
    pub get_empty: BTreeSet<MethodId>,
    /// Static `Composer.Companion` or inlined `Composer.Empty` fields.
    pub empty_fields: BTreeSet<FieldId>,
    pub start_replace_group: BTreeSet<MethodId>,
    pub end_replace_group: BTreeSet<MethodId>,
    pub start_movable_group: BTreeSet<MethodId>,
    pub end_movable_group: BTreeSet<MethodId>,
    pub join_key: BTreeSet<MethodId>,
    pub consume: BTreeSet<MethodId>,
    pub update_changed_flags: BTreeSet<MethodId>,
    pub remember_composable_lambda: BTreeSet<MethodId>,
    pub composable_lambda: BTreeSet<MethodId>,
    pub composable_lambda_instance: BTreeSet<MethodId>,
}

impl ComposeRoles {
    /// Builds [`ComposeRoles`] from `runtime` and disambiguates identical-descriptor obfuscated
    /// sub-roles using `ir`'s CFG context, charging `cx` for IR work.
    pub(crate) fn for_method(
        cx: &PlanCx<'_>,
        ir: &MethodIr,
        composer_param: Option<ValueId>,
        has_defaults: bool,
    ) -> Result<Self, KotlinRefusal> {
        let mut r = Self::from_runtime(cx.program(), cx.kotlin().runtime());
        if let Some(cp) = composer_param {
            r.disambiguate_from_ir(cx, ir, cp, has_defaults)?;
        }
        Ok(r)
    }

    /// Initialises roles directly from `runtime` without per-method CFG inspection.
    #[must_use]
    pub(crate) fn from_runtime(program: &Program<'_>, runtime: &RuntimeMap) -> Self {
        let mut r = Self::default();
        let s = program.symbols();

        for t in runtime.types(RuntimeRole::Composer) {
            r.composer_types.insert(t);
            // Include concrete implementers (`ComposerImpl`) when R8 devirtualised calls.
            for &impl_cid in program.implementers(t) {
                if let Some(def) = program.get_class_by_id(impl_cid) {
                    r.composer_types.insert(def.ty);
                }
            }
        }
        r.start_restart_group
            .extend(runtime.methods(RuntimeRole::StartRestartGroup));
        for &m in &r.start_restart_group {
            r.composer_types.insert(s.method(m).class);
        }
        r.end_restart_group
            .extend(runtime.methods(RuntimeRole::EndRestartGroup));
        for &m in &r.end_restart_group {
            r.composer_types.insert(s.method(m).class);
            if let Some(proto) = s.get_proto(s.method(m).proto) {
                r.scope_types.insert(proto.ret);
            }
        }
        r.update_scope
            .extend(runtime.methods(RuntimeRole::UpdateScope));
        r.get_skipping
            .extend(runtime.methods(RuntimeRole::GetSkipping));
        r.skip_to_group_end
            .extend(runtime.methods(RuntimeRole::SkipToGroupEnd));
        r.should_execute
            .extend(runtime.should_execute().iter().copied());
        for &m in &r.should_execute {
            r.composer_types.insert(s.method(m).class);
        }
        r.changed.extend(runtime.methods(RuntimeRole::Changed));
        r.changed_instance
            .extend(runtime.methods(RuntimeRole::ChangedInstance));
        r.is_trace_in_progress
            .extend(runtime.methods(RuntimeRole::IsTraceInProgress));
        r.trace_event_start
            .extend(runtime.methods(RuntimeRole::TraceEventStart));
        r.trace_event_end
            .extend(runtime.methods(RuntimeRole::TraceEventEnd));
        r.start_defaults
            .extend(runtime.methods(RuntimeRole::StartDefaults));
        r.end_defaults
            .extend(runtime.methods(RuntimeRole::EndDefaults));
        r.get_defaults_invalid
            .extend(runtime.methods(RuntimeRole::GetDefaultsInvalid));
        r.remembered_value
            .extend(runtime.methods(RuntimeRole::RememberedValue));
        r.update_remembered_value
            .extend(runtime.methods(RuntimeRole::UpdateRememberedValue));
        r.get_empty.extend(runtime.methods(RuntimeRole::GetEmpty));
        r.start_replace_group
            .extend(runtime.methods(RuntimeRole::StartReplaceGroup));
        r.end_replace_group
            .extend(runtime.methods(RuntimeRole::EndReplaceGroup));
        r.start_movable_group
            .extend(runtime.methods(RuntimeRole::StartMovableGroup));
        r.end_movable_group
            .extend(runtime.methods(RuntimeRole::EndMovableGroup));
        r.join_key.extend(runtime.methods(RuntimeRole::JoinKey));
        r.consume.extend(runtime.methods(RuntimeRole::Consume));
        for &m in &r.consume {
            r.composer_types.insert(s.method(m).class);
        }
        if !r.consume.is_empty() {
            let consume_sigs: Vec<(&str, ProtoId)> = r
                .consume
                .iter()
                .filter_map(|&m| {
                    let sym = s.method(m);
                    Some((s.get_string(sym.name)?, sym.proto))
                })
                .collect();
            for &ct in &r.composer_types {
                if let Some(cdef) = program.class(ct) {
                    for dm in &cdef.methods {
                        let dsym = s.method(dm.id);
                        if let Some(dname) = s.get_string(dsym.name) {
                            if consume_sigs
                                .iter()
                                .any(|&(cname, cproto)| cname == dname && cproto == dsym.proto)
                            {
                                r.consume.insert(dm.id);
                            }
                        }
                    }
                }
                for &(cname, cproto) in &consume_sigs {
                    if let Some(mid) = s.lookup_method(ct, cname, cproto) {
                        r.consume.insert(mid);
                    }
                }
            }
        }
        r.update_changed_flags
            .extend(runtime.methods(RuntimeRole::UpdateChangedFlags));
        r.remember_composable_lambda
            .extend(runtime.methods(RuntimeRole::RememberComposableLambda));
        r.composable_lambda
            .extend(runtime.methods(RuntimeRole::ComposableLambda));
        r.composable_lambda_instance
            .extend(runtime.methods(RuntimeRole::ComposableLambdaInstance));

        // Recognise `Composer.Companion` static field when `Composer` is known.
        for &ct in &r.composer_types {
            if let Some(cdef) = program.class(ct) {
                for f in &cdef.fields {
                    if f.is_static {
                        r.empty_fields.insert(f.id);
                    }
                }
            }
        }
        // Also recognise referenced `Landroidx/compose/runtime/Composer;->Companion` / `Empty`.
        if let Some(comp_ty) = s.lookup_type("Landroidx/compose/runtime/Composer;") {
            if let Some(c_ty) = s.lookup_type("Landroidx/compose/runtime/Composer$Companion;") {
                if let Some(fid) = s.lookup_field(comp_ty, "Companion", c_ty) {
                    r.empty_fields.insert(fid);
                }
            }
        }
        r
    }

    /// Whether `m` is declared on `Composer` or its devirtualised implementer.
    #[must_use]
    pub(crate) fn is_on_composer(&self, program: &Program<'_>, m: MethodId) -> bool {
        self.composer_types
            .contains(&program.symbols().method(m).class)
    }

    /// Whether `m` is a recognised `changed` or `changedInstance` method.
    #[must_use]
    pub(crate) fn is_changed(&self, m: MethodId) -> bool {
        self.changed.contains(&m) || self.changed_instance.contains(&m)
    }

    /// Whether `m` is a recognised composable-lambda wrapper (`rememberComposableLambda`,
    /// `composableLambda`, or `composableLambdaInstance`).
    #[must_use]
    pub(crate) fn is_composable_lambda_factory(&self, m: MethodId) -> bool {
        self.remember_composable_lambda.contains(&m)
            || self.composable_lambda.contains(&m)
            || self.composable_lambda_instance.contains(&m)
    }

    /// Whether `m` is ANY recognised Composer member allowed by `docs/VERIFY.md` §6.3 check 2.
    #[must_use]
    pub(crate) fn is_known_composer_method(&self, m: MethodId) -> bool {
        self.start_restart_group.contains(&m)
            || self.end_restart_group.contains(&m)
            || self.get_skipping.contains(&m)
            || self.skip_to_group_end.contains(&m)
            || self.should_execute.contains(&m)
            || self.changed.contains(&m)
            || self.changed_instance.contains(&m)
            || self.start_defaults.contains(&m)
            || self.end_defaults.contains(&m)
            || self.get_defaults_invalid.contains(&m)
            || self.remembered_value.contains(&m)
            || self.update_remembered_value.contains(&m)
            || self.start_replace_group.contains(&m)
            || self.end_replace_group.contains(&m)
            || self.start_movable_group.contains(&m)
            || self.end_movable_group.contains(&m)
            || self.join_key.contains(&m)
            || self.consume.contains(&m)
    }

    /// Disambiguates unresolved/ambiguous identical-descriptor Compose sub-roles from `ir`.
    fn disambiguate_from_ir(
        &mut self,
        cx: &PlanCx<'_>,
        ir: &MethodIr,
        composer_param: ValueId,
        has_defaults: bool,
    ) -> Result<(), KotlinRefusal> {
        let program = cx.program();
        let s = program.symbols();
        let base_cost =
            u64::try_from(ir.insts.len().saturating_add(ir.blocks.len())).unwrap_or(u64::MAX);
        if !cx.charge(base_cost.max(1)) {
            return Err(KotlinRefusal::new("budget"));
        }

        // Build `value_uses` once so composer-alias propagation is O(N) instead of O(N^2).
        let mut value_uses: BTreeMap<ValueId, Vec<InstId>> = BTreeMap::new();
        for (raw, inst) in ir.insts.iter().enumerate() {
            let Ok(idx) = u32::try_from(raw) else {
                break;
            };
            let ii = InstId(idx);
            match inst.op {
                Op::CheckCast { obj, .. } => {
                    value_uses.entry(obj).or_default().push(ii);
                }
                Op::Invoke { args, .. } => {
                    if let Some(&first) = ir.operands_of(args).first() {
                        value_uses.entry(first).or_default().push(ii);
                    }
                }
                _ => {}
            }
        }

        // Collect all ValueIds that alias the composer parameter (casts to ComposerImpl,
        // startRestartGroup result) via a worklist over `value_uses`.
        let mut composer_vals: BTreeSet<ValueId> = BTreeSet::new();
        let mut worklist: Vec<ValueId> = Vec::new();
        composer_vals.insert(composer_param);
        worklist.push(composer_param);
        while let Some(v) = worklist.pop() {
            if !cx.charge(1) {
                return Err(KotlinRefusal::new("budget"));
            }
            let Some(uses) = value_uses.get(&v) else {
                continue;
            };
            for &ii in uses {
                let Some(inst) = ir.inst(ii) else {
                    continue;
                };
                match inst.op {
                    Op::CheckCast { obj, ty, dst } if obj == v => {
                        if self.composer_types.contains(&ty) && composer_vals.insert(dst) {
                            worklist.push(dst);
                        }
                    }
                    Op::Invoke {
                        dst: Some(dst),
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    } => {
                        let ops = ir.operands_of(args);
                        if ops.first() == Some(&v) {
                            let sym = s.method(m);
                            if self.composer_types.contains(&sym.class) {
                                if let Some(p) = s.get_proto(sym.proto) {
                                    if p.params.len() == 1
                                        && p.params
                                            .first()
                                            .is_some_and(|&pt| s.type_desc(pt) == "I")
                                        && self.composer_types.contains(&p.ret)
                                        && (self.start_restart_group.contains(&m)
                                            || self.start_restart_group.is_empty())
                                    {
                                        self.start_restart_group.insert(m);
                                        if composer_vals.insert(dst) {
                                            worklist.push(dst);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let composer_types = self.composer_types.clone();
        let is_call_on_c = |m: MethodId, ops: &[ValueId]| -> bool {
            ops.first().is_some_and(|v| composer_vals.contains(v))
                && composer_types.contains(&s.method(m).class)
        };

        // 1a. First disambiguate `shouldExecute(ZI)Z` and pin `skipToGroupEnd()V` from its
        // skipping branch BEFORE inspecting `()Z` methods (prevents inlined `Layout`'s
        // `if (getInserting()) createNode(...) else useNode()` from hijacking `skipToGroupEnd` or
        // `getDefaultsInvalid`).
        for b in &ir.blocks {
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
            let Some(def_idx) = ir.value(lhs).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(test_m),
                args,
                ..
            }) = ir.inst(def_idx).map(|i| i.op)
            else {
                continue;
            };
            let ops = ir.operands_of(args);
            if !is_call_on_c(test_m, ops) {
                continue;
            }
            let se_desc = s.proto_descriptor(s.method(test_m).proto);
            if se_desc == "(ZI)Z" || se_desc == "(IZ)Z" {
                self.should_execute.insert(test_m);
                let skip_bb = match cond {
                    Cond::Eq => then_,
                    Cond::Ne => else_,
                    _ => continue,
                };
                if let Some(only_void) = single_composer_void_call_follow(
                    ir,
                    skip_bb,
                    &composer_vals,
                    program,
                    &self.composer_types,
                ) {
                    if self.skip_to_group_end.is_empty() {
                        self.skip_to_group_end.insert(only_void);
                    }
                }
            }
        }

        // 1b. Disambiguate `getSkipping()Z` (and `getDefaultsInvalid()Z` only when `has_defaults`):
        // An `If` testing a `()Z` call `gs` on composer whose skipping branch holds ONLY one `()V`
        // call `sk` on composer (matching `skip_to_group_end` if already known).
        for b in &ir.blocks {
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
            let Some(def_idx) = ir.value(lhs).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::Invoke {
                target: InvokeTarget::Method(test_m),
                args,
                ..
            }) = ir.inst(def_idx).map(|i| i.op)
            else {
                continue;
            };
            let ops = ir.operands_of(args);
            if !is_call_on_c(test_m, ops) {
                continue;
            }
            if s.proto_descriptor(s.method(test_m).proto) != "()Z" {
                continue;
            }
            let (skip_bb, non_skip_bb) = match cond {
                Cond::Ne => (then_, else_),
                Cond::Eq => (else_, then_),
                _ => continue,
            };
            let skip_ok = |void_m: MethodId| {
                self.skip_to_group_end.is_empty() || self.skip_to_group_end.contains(&void_m)
            };
            if let Some(only_void) = single_composer_void_call(
                ir,
                skip_bb,
                &composer_vals,
                program,
                &self.composer_types,
            ) {
                if self.block_reaches_exit_or_end_restart(ir, skip_bb) && skip_ok(only_void) {
                    if self.get_skipping.is_empty() {
                        self.get_skipping.insert(test_m);
                    }
                    if self.skip_to_group_end.is_empty() {
                        self.skip_to_group_end.insert(only_void);
                    }
                } else if has_defaults && skip_ok(only_void) {
                    if self.get_defaults_invalid.is_empty() && !self.get_skipping.contains(&test_m)
                    {
                        self.get_defaults_invalid.insert(test_m);
                    }
                    if self.skip_to_group_end.is_empty() {
                        self.skip_to_group_end.insert(only_void);
                    }
                }
            } else if has_defaults {
                if let Some(only_void) = single_composer_void_call_with_masks(
                    ir,
                    non_skip_bb,
                    &composer_vals,
                    program,
                    &self.composer_types,
                ) {
                    // `if (getDefaultsInvalid()) { defaults } else { skipToGroupEnd(); [dirty &= ~mask] }`!
                    // Exclude inlined `Layout`'s `if (getInserting()) { createNode(fn) } else { useNode() }`
                    // by checking `skip_ok(only_void)` and ensuring `skip_bb` is not a single
                    // Composer call (`createNode`).
                    let is_layout_create_node = ir.block(skip_bb).is_some_and(|sb| {
                        let [only_inst] = sb.insts.as_slice() else {
                            return false;
                        };
                        matches!(
                            ir.inst(*only_inst).map(|i| i.op),
                            Some(Op::Invoke { target: InvokeTarget::Method(cm), .. })
                            if self.composer_types.contains(&s.method(cm).class)
                        )
                    });
                    if !is_layout_create_node && skip_ok(only_void) {
                        if self.get_defaults_invalid.is_empty()
                            && !self.get_skipping.contains(&test_m)
                        {
                            self.get_defaults_invalid.insert(test_m);
                        }
                        if self.skip_to_group_end.is_empty() {
                            self.skip_to_group_end.insert(only_void);
                        }
                    }
                }
            }
        }

        // 2. Disambiguate `traceEventEnd()V`: inside `if (isTraceInProgress()) { static ()V }`.
        if self.trace_event_end.is_empty() && !self.is_trace_in_progress.is_empty() {
            for b in &ir.blocks {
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
                let Some(def_idx) = ir.value(lhs).and_then(|v| v.def.inst()) else {
                    continue;
                };
                let Some(Op::Invoke {
                    target: InvokeTarget::Method(tm),
                    ..
                }) = ir.inst(def_idx).map(|i| i.op)
                else {
                    continue;
                };
                if !self.is_trace_in_progress.contains(&tm) {
                    continue;
                }
                let taken = match cond {
                    Cond::Ne => then_,
                    Cond::Eq => else_,
                    _ => continue,
                };
                if let Some(tb) = ir.block(taken) {
                    let calls: Vec<MethodId> = tb
                        .insts
                        .iter()
                        .filter_map(|&ii| match ir.inst(ii)?.op {
                            Op::Invoke {
                                kind: InvokeKind::Static,
                                target: InvokeTarget::Method(cm),
                                ..
                            } => Some(cm),
                            _ => None,
                        })
                        .collect();
                    if let [only] = calls.as_slice() {
                        if s.proto_descriptor(s.method(*only).proto) == "()V"
                            && !self.trace_event_start.contains(only)
                        {
                            self.trace_event_end.insert(*only);
                        }
                    }
                }
            }
        }

        // 3. Disambiguate `startDefaults()V` and `endDefaults()V` (only when method has `$default`):
        // Look for `()V` calls on composer directly before a `getDefaultsInvalid` test and
        // directly after the defaults group's merge block.
        if has_defaults && (self.start_defaults.is_empty() || self.end_defaults.is_empty()) {
            self.disambiguate_defaults_group(program, ir, &composer_vals);
        }

        // 4. Disambiguate `joinKey(Object, Object)Object` from arguments feeding `startMovableGroup`.
        if self.join_key.is_empty() && !self.start_movable_group.is_empty() {
            let mut work: Vec<ValueId> = Vec::new();
            for inst in &ir.insts {
                if let Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = inst.op
                {
                    if self.start_movable_group.contains(&m) {
                        let ops = ir.operands_of(args);
                        if let Some(&key_v) = ops.get(2) {
                            work.push(key_v);
                        }
                    }
                }
            }
            let mut seen = BTreeSet::new();
            while let Some(v) = work.pop() {
                if !seen.insert(v) {
                    continue;
                }
                let Some(ii) = ir.value(v).and_then(|val| val.def.inst()) else {
                    continue;
                };
                if let Some(Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                }) = ir.inst(ii).map(|i| i.op)
                {
                    let ops = ir.operands_of(args);
                    if is_call_on_c(m, ops)
                        && s.proto_descriptor(s.method(m).proto)
                            == "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"
                    {
                        self.join_key.insert(m);
                        if let Some(&a) = ops.get(1) {
                            work.push(a);
                        }
                        if let Some(&b) = ops.get(2) {
                            work.push(b);
                        }
                    }
                }
            }
        }

        // 5. Disambiguate `Composer.Empty` static field / `getEmpty()` compared to
        // `rememberedValue()` in a single O(N + B) pass.
        let mut remembered_vals: BTreeSet<ValueId> = BTreeSet::new();
        for inst in &ir.insts {
            if let Op::Invoke {
                dst: Some(res),
                target: InvokeTarget::Method(m),
                ..
            } = inst.op
            {
                if self.remembered_value.contains(&m) {
                    remembered_vals.insert(res);
                }
            }
        }
        if !remembered_vals.is_empty() {
            for b in &ir.blocks {
                if let Terminator::If {
                    cond: Cond::Eq | Cond::Ne,
                    lhs,
                    rhs: Some(rhs),
                    ..
                } = b.term
                {
                    let other = if remembered_vals.contains(&lhs) {
                        rhs
                    } else if remembered_vals.contains(&rhs) {
                        lhs
                    } else {
                        continue;
                    };
                    if let Some(ii) = ir.value(other).and_then(|v| v.def.inst()) {
                        match ir.inst(ii).map(|i| i.op) {
                            Some(Op::StaticGet {
                                field: FieldTarget::Field(f),
                                ..
                            }) => {
                                self.empty_fields.insert(f);
                            }
                            Some(Op::Invoke {
                                target: InvokeTarget::Method(gm),
                                ..
                            }) if self.get_empty.is_empty()
                                && s.proto_descriptor(s.method(gm).proto)
                                    == "()Ljava/lang/Object;" =>
                            {
                                self.get_empty.insert(gm);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        // 6. Disambiguate `endReplaceGroup()V` and `endMovableGroup()V` (when unresolved):
        // Any remaining `()V` call on `composer_types` after `startReplaceGroup` / `startMovableGroup`
        // that is NOT `skipToGroupEnd`, `startDefaults`, or `endDefaults`.
        if (self.end_replace_group.is_empty() && !self.start_replace_group.is_empty())
            || (self.end_movable_group.is_empty() && !self.start_movable_group.is_empty())
        {
            self.disambiguate_group_ends(program, ir, &composer_vals);
        }

        // 6b. Disambiguate secondary `(I)V` / `()V` replace groups (e.g. Compose 1.6
        // `startReplaceableGroup(I)V` / `endReplaceableGroup()V` coexisting with Compose 1.7+
        // `startReplaceGroup(I)V` / `endReplaceGroup()V` in obfuscated R8 APKs).
        self.disambiguate_secondary_replace_groups(program, ir, &composer_vals);

        // 7. Disambiguate missing `changed(P)Z` overloads on `composer_types` used in `$dirty` or
        // `remember` (never overlapping `getSkipping`/`getDefaultsInvalid`).
        for inst in &ir.insts {
            if let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            {
                let ops = ir.operands_of(args);
                if !is_call_on_c(m, ops) {
                    continue;
                }
                let desc = s.proto_descriptor(s.method(m).proto);
                if matches!(
                    desc.as_str(),
                    "(Z)Z" | "(B)Z" | "(C)Z" | "(S)Z" | "(I)Z" | "(J)Z" | "(F)Z" | "(D)Z"
                ) {
                    self.changed.insert(m);
                }
            }
        }
        Ok(())
    }

    fn block_reaches_exit_or_end_restart(&self, ir: &MethodIr, start: dexrs_ir::BlockId) -> bool {
        let mut cur = start;
        for _ in 0..8 {
            let Some(b) = ir.block(cur) else {
                return false;
            };
            // Check if block calls `endRestartGroup`.
            for &ii in &b.insts {
                if let Some(Op::Invoke {
                    target: InvokeTarget::Method(m),
                    ..
                }) = ir.inst(ii).map(|i| i.op)
                {
                    if self.end_restart_group.contains(&m) {
                        return true;
                    }
                }
            }
            match b.term {
                Terminator::Return(_) => return true,
                Terminator::Goto(next) => cur = next,
                _ => return false,
            }
        }
        false
    }

    fn disambiguate_defaults_group(
        &mut self,
        program: &Program<'_>,
        ir: &MethodIr,
        composer_vals: &BTreeSet<ValueId>,
    ) {
        let s = program.symbols();
        // Find a block that calls a `()V` on composer (candidate `startDefaults`) right before
        // testing `($changed & 1)` / `getDefaultsInvalid()`.
        for b in &ir.blocks {
            let Terminator::If { lhs, .. } = b.term else {
                continue;
            };
            let is_defaults_test = ir
                .value(lhs)
                .and_then(|v| v.def.inst())
                .and_then(|ii| ir.inst(ii))
                .is_some_and(|i| match i.op {
                    Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    } => self.get_defaults_invalid.contains(&m),
                    Op::Binary {
                        op: dexrs_ir::BinOp::And,
                        rhs,
                        ..
                    } => ir
                        .value(rhs)
                        .and_then(|v| v.def.inst())
                        .and_then(|ii| ir.inst(ii))
                        .is_some_and(|ci| {
                            matches!(
                                ci.op,
                                Op::Const {
                                    value: ConstValue::I32(1),
                                    ..
                                }
                            )
                        }),
                    _ => false,
                });
            if !is_defaults_test {
                continue;
            }
            // Look backwards in `b` for a `()V` call on composer (not `skipToGroupEnd`).
            if self.start_defaults.is_empty() {
                for &ii in b.insts.iter().rev() {
                    if let Some(Op::Invoke {
                        target: InvokeTarget::Method(m),
                        args,
                        ..
                    }) = ir.inst(ii).map(|i| i.op)
                    {
                        let ops = ir.operands_of(args);
                        if ops.first().is_some_and(|v| composer_vals.contains(v))
                            && self.composer_types.contains(&s.method(m).class)
                            && s.proto_descriptor(s.method(m).proto) == "()V"
                            && !self.skip_to_group_end.contains(&m)
                        {
                            self.start_defaults.insert(m);
                            break;
                        }
                    }
                }
            }
        }
        // If `start_defaults` was found, find `end_defaults` as the first `()V` call on composer
        // directly before `isTraceInProgress()` (or right after the defaults skip branch merges).
        if !self.start_defaults.is_empty() && self.end_defaults.is_empty() {
            if !self.is_trace_in_progress.is_empty() {
                for b in &ir.blocks {
                    let mut last_void: Option<MethodId> = None;
                    for &ii in &b.insts {
                        if let Some(Op::Invoke {
                            target: InvokeTarget::Method(m),
                            args,
                            ..
                        }) = ir.inst(ii).map(|i| i.op)
                        {
                            if self.is_trace_in_progress.contains(&m) {
                                if let Some(ed) = last_void {
                                    self.end_defaults.insert(ed);
                                }
                                break;
                            }
                            let ops = ir.operands_of(args);
                            if ops.first().is_some_and(|v| composer_vals.contains(v))
                                && self.composer_types.contains(&s.method(m).class)
                                && s.proto_descriptor(s.method(m).proto) == "()V"
                                && !self.skip_to_group_end.contains(&m)
                                && !self.start_defaults.contains(&m)
                            {
                                last_void = Some(m);
                            }
                        }
                    }
                }
            }
            // Fallback when R8 stripped `isTraceInProgress` (e.g. chatgpt): follow the
            // `getDefaultsInvalid() == false` skip arm through mask-clearing blocks to the
            // merge block with the defaults arm; its first Composer call must be an unambiguous
            // `endDefaults()V` that balances `startDefaults()V`, with no unrecognized non-void or
            // node-emission `Composer` calls (e.g. inlined `Layout` `getApplier`/`getInserting`/
            // `createNode`) in the merge block or composable.
            if self.end_defaults.is_empty() && !self.get_defaults_invalid.is_empty() {
                const EXCLUDED_NON_END_DEFAULTS_NAMES: &[&str] = &[
                    "startReusableNode",
                    "startNode",
                    "useNode",
                    "endNode",
                    "endReusableGroup",
                    "endProvider",
                    "disableReusing",
                    "enableReusing",
                    "collectParameterInformation",
                    "sourceInformationMarkerEnd",
                    "deactivateToEndGroup",
                    "recordUsed",
                    "endToMarker",
                ];
                let is_unrecognized_non_void_or_layout = |cm: MethodId| -> bool {
                    if self.is_known_composer_method(cm) {
                        return false;
                    }
                    let desc = s.proto_descriptor(s.method(cm).proto);
                    !matches!(
                        desc.as_str(),
                        "()V"
                            | "(I)V"
                            | "(Z)Z"
                            | "(B)Z"
                            | "(C)Z"
                            | "(S)Z"
                            | "(I)Z"
                            | "(J)Z"
                            | "(F)Z"
                            | "(D)Z"
                            | "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;"
                    )
                };
                let ir_has_unrecognized_layout_call = ir.insts.iter().any(|inst| {
                    let Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        args,
                        ..
                    } = inst.op
                    else {
                        return false;
                    };
                    ir.operands_of(args)
                        .first()
                        .is_some_and(|v| composer_vals.contains(v))
                        && self.composer_types.contains(&s.method(cm).class)
                        && is_unrecognized_non_void_or_layout(cm)
                });
                if !ir_has_unrecognized_layout_call {
                    for b in &ir.blocks {
                        let Terminator::If {
                            cond: cond @ (Cond::Eq | Cond::Ne),
                            lhs,
                            rhs: None,
                            then_,
                            else_,
                        } = b.term
                        else {
                            continue;
                        };
                        let is_gdi = ir
                            .value(lhs)
                            .and_then(|v| v.def.inst())
                            .and_then(|ii| ir.inst(ii))
                            .is_some_and(|i| {
                                matches!(
                                    i.op,
                                    Op::Invoke { target: InvokeTarget::Method(m), .. }
                                        if self.get_defaults_invalid.contains(&m)
                                )
                            });
                        if !is_gdi {
                            continue;
                        }
                        let (skip_bb, keep_bb) = match cond {
                            Cond::Eq => (then_, else_),
                            Cond::Ne => (else_, then_),
                            _ => continue,
                        };
                        let mut from_keep = BTreeSet::new();
                        let mut q = std::collections::VecDeque::new();
                        from_keep.insert(keep_bb);
                        q.push_back(keep_bb);
                        while let Some(bid) = q.pop_front() {
                            if let Some(blk) = ir.block(bid) {
                                match blk.term {
                                    Terminator::Goto(t) => {
                                        if from_keep.insert(t) {
                                            q.push_back(t);
                                        }
                                    }
                                    Terminator::If { then_, else_, .. } => {
                                        for t in [then_, else_] {
                                            if from_keep.insert(t) {
                                                q.push_back(t);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        let mut seen = BTreeSet::new();
                        let mut sq = std::collections::VecDeque::new();
                        seen.insert(skip_bb);
                        sq.push_back(skip_bb);
                        while let Some(bid) = sq.pop_front() {
                            if from_keep.contains(&bid) {
                                if let Some(mblk) = ir.block(bid) {
                                    // `endDefaults()` must be the VERY FIRST `Composer` call in
                                    // the defaults merge block, must not be a known Layout/node
                                    // method, and must balance `startDefaults()` across the CFG.
                                    for &ii in &mblk.insts {
                                        if let Some(Op::Invoke {
                                            target: InvokeTarget::Method(cm),
                                            args,
                                            ..
                                        }) = ir.inst(ii).map(|i| i.op)
                                        {
                                            let ops = ir.operands_of(args);
                                            if ops
                                                .first()
                                                .is_some_and(|v| composer_vals.contains(v))
                                                && self.composer_types.contains(&s.method(cm).class)
                                            {
                                                let excluded_name = s
                                                    .get_string(s.method(cm).name)
                                                    .is_some_and(|name| {
                                                        EXCLUDED_NON_END_DEFAULTS_NAMES
                                                            .contains(&name)
                                                    });
                                                if s.proto_descriptor(s.method(cm).proto) == "()V"
                                                    && !excluded_name
                                                    && !self.skip_to_group_end.contains(&cm)
                                                    && !self.start_defaults.contains(&cm)
                                                    && !self.end_replace_group.contains(&cm)
                                                    && !self.end_movable_group.contains(&cm)
                                                    && method_balances_group(
                                                        ir,
                                                        &self.start_defaults,
                                                        cm,
                                                    )
                                                {
                                                    self.end_defaults.insert(cm);
                                                }
                                                break;
                                            }
                                        }
                                    }
                                }
                                continue;
                            }
                            if let Some(blk) = ir.block(bid) {
                                match blk.term {
                                    Terminator::Goto(t) => {
                                        if seen.insert(t) {
                                            sq.push_back(t);
                                        }
                                    }
                                    Terminator::If { then_, else_, .. } => {
                                        for t in [then_, else_] {
                                            if seen.insert(t) {
                                                sq.push_back(t);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn disambiguate_group_ends(
        &mut self,
        program: &Program<'_>,
        ir: &MethodIr,
        composer_vals: &BTreeSet<ValueId>,
    ) {
        let s = program.symbols();
        // Count unknown `()V` calls on composer (excluding `skipToGroupEnd`, `startDefaults`,
        // `endDefaults`).
        let mut unknown_voids: BTreeMap<MethodId, usize> = BTreeMap::new();
        for inst in &ir.insts {
            if let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            {
                let ops = ir.operands_of(args);
                if ops.first().is_some_and(|v| composer_vals.contains(v))
                    && self.composer_types.contains(&s.method(m).class)
                    && s.proto_descriptor(s.method(m).proto) == "()V"
                    && !self.skip_to_group_end.contains(&m)
                    && !self.start_defaults.contains(&m)
                    && !self.end_defaults.contains(&m)
                {
                    *unknown_voids.entry(m).or_insert(0) += 1;
                }
            }
        }
        // If there's only one distinct unknown `()V` method and only replace (or only movable)
        // groups are present, assign it directly.
        let has_replace = ir.insts.iter().any(|i| {
            matches!(i.op, Op::Invoke { target: InvokeTarget::Method(m), .. } if self.start_replace_group.contains(&m))
        });
        let has_movable = ir.insts.iter().any(|i| {
            matches!(i.op, Op::Invoke { target: InvokeTarget::Method(m), .. } if self.start_movable_group.contains(&m))
        });
        if unknown_voids.len() == 1 {
            if let Some(&only) = unknown_voids.keys().next() {
                if has_replace && self.end_replace_group.is_empty() {
                    self.end_replace_group.insert(only);
                }
                if has_movable && self.end_movable_group.is_empty() {
                    self.end_movable_group.insert(only);
                }
                return;
            }
        }
        // When multiple unknown `()V` methods exist (e.g. `endReplaceGroup` alongside inline
        // `Layout` node calls `startReusableNode`/`useNode`/`endNode`), identify `endReplaceGroup`
        // (and `endMovableGroup`) by CFG nesting balance: the unique candidate `()V` method that
        // balances `startReplaceGroup` (or `startMovableGroup`) along all paths in `ir`!
        if has_replace && self.end_replace_group.is_empty() {
            let matching: Vec<MethodId> = unknown_voids
                .keys()
                .copied()
                .filter(|&cand| method_balances_group(ir, &self.start_replace_group, cand))
                .collect();
            if let [only] = matching.as_slice() {
                self.end_replace_group.insert(*only);
            }
        }
        if has_movable && self.end_movable_group.is_empty() {
            let matching: Vec<MethodId> = unknown_voids
                .keys()
                .copied()
                .filter(|&cand| {
                    !self.end_replace_group.contains(&cand)
                        && method_balances_group(ir, &self.start_movable_group, cand)
                })
                .collect();
            if let [only] = matching.as_slice() {
                self.end_movable_group.insert(*only);
            }
        }
        if has_replace && has_movable {
            for b in &ir.blocks {
                let mut last_kind: Option<bool> = None; // false = replace, true = movable
                for &ii in &b.insts {
                    if let Some(Op::Invoke {
                        target: InvokeTarget::Method(m),
                        ..
                    }) = ir.inst(ii).map(|i| i.op)
                    {
                        if self.start_replace_group.contains(&m) {
                            last_kind = Some(false);
                        } else if self.start_movable_group.contains(&m) {
                            last_kind = Some(true);
                        } else if unknown_voids.contains_key(&m) {
                            match last_kind {
                                Some(false) if self.end_replace_group.is_empty() => {
                                    self.end_replace_group.insert(m);
                                }
                                Some(true) if self.end_movable_group.is_empty() => {
                                    self.end_movable_group.insert(m);
                                }
                                _ => {}
                            }
                            last_kind = None;
                        }
                    }
                }
            }
        }
    }

    /// Resolves secondary paired `(I)V` / `()V` replace groups (such as Compose 1.6
    /// `startReplaceableGroup(I)V` / `endReplaceableGroup()V` alongside Compose 1.7+
    /// `startReplaceGroup(I)V` / `endReplaceGroup()V`). Requires every call to the candidate
    /// `(I)V` method to pass a compile-time constant `i32` key (excluding `endToMarker(I)V`) and
    /// an unambiguous 1-to-1 CFG nesting balance with a single unknown `()V` method on `Composer`.
    fn disambiguate_secondary_replace_groups(
        &mut self,
        program: &Program<'_>,
        ir: &MethodIr,
        composer_vals: &BTreeSet<ValueId>,
    ) {
        const EXCLUDED_NON_REPLACE_NAMES: &[&str] = &[
            "endToMarker",
            "useNode",
            "startNode",
            "endNode",
            "endReusableGroup",
            "endProvider",
            "disableReusing",
            "enableReusing",
            "collectParameterInformation",
            "sourceInformationMarkerEnd",
        ];

        let s = program.symbols();
        let is_const_i32 = |v: ValueId| -> bool {
            ir.value(v)
                .and_then(|val| val.def.inst())
                .and_then(|ii| ir.inst(ii))
                .is_some_and(|i| {
                    matches!(
                        i.op,
                        Op::Const {
                            value: ConstValue::I32(_),
                            ..
                        }
                    )
                })
        };

        let mut cand_starts: BTreeMap<MethodId, bool> = BTreeMap::new();
        let mut cand_ends: BTreeSet<MethodId> = BTreeSet::new();
        for inst in &ir.insts {
            let Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            let ops = ir.operands_of(args);
            if !ops.first().is_some_and(|v| composer_vals.contains(v))
                || !self.composer_types.contains(&s.method(m).class)
                || self.is_known_composer_method(m)
                || s.get_string(s.method(m).name)
                    .is_some_and(|name| EXCLUDED_NON_REPLACE_NAMES.contains(&name))
            {
                continue;
            }
            match s.proto_descriptor(s.method(m).proto).as_str() {
                "(I)V" => {
                    let key_is_const = ops.get(1).copied().is_some_and(is_const_i32);
                    let entry = cand_starts.entry(m).or_insert(true);
                    if !key_is_const {
                        *entry = false;
                    }
                }
                "()V" => {
                    cand_ends.insert(m);
                }
                _ => {}
            }
        }

        let valid_starts: Vec<MethodId> = cand_starts
            .into_iter()
            .filter_map(|(m, all_const)| all_const.then_some(m))
            .collect();
        if valid_starts.is_empty() {
            return;
        }

        // Before pairing `start_m` with an unknown `end_m`, check whether `start_m` already
        // balances with an existing method in `self.end_replace_group`.
        let mut remaining_starts: Vec<MethodId> = Vec::new();
        for &start_m in &valid_starts {
            let mut single = BTreeSet::new();
            single.insert(start_m);
            let mut combined = self.start_replace_group.clone();
            combined.insert(start_m);
            let balances_existing_end = self.end_replace_group.iter().any(|&known_end| {
                method_balances_group(ir, &single, known_end)
                    || method_balances_group(ir, &combined, known_end)
            });
            if balances_existing_end {
                self.start_replace_group.insert(start_m);
            } else {
                remaining_starts.push(start_m);
            }
        }
        if remaining_starts.is_empty() || cand_ends.is_empty() {
            return;
        }

        // Compute all `(start_m, end_m)` pairs that balance across `ir`'s CFG and accept ONLY
        // unambiguous 1-to-1 matches (each `start_m` matches a unique `end_m`, and each `end_m`
        // matches a unique `start_m`).
        let mut start_matches: BTreeMap<MethodId, Vec<MethodId>> = BTreeMap::new();
        let mut end_match_count: BTreeMap<MethodId, usize> = BTreeMap::new();
        for &start_m in &remaining_starts {
            let mut single = BTreeSet::new();
            single.insert(start_m);
            for &end_m in &cand_ends {
                if method_balances_group(ir, &single, end_m) {
                    start_matches.entry(start_m).or_default().push(end_m);
                    *end_match_count.entry(end_m).or_insert(0) += 1;
                }
            }
        }

        for (start_m, ends) in start_matches {
            if let [only_end] = ends.as_slice() {
                if end_match_count.get(only_end).copied() == Some(1) {
                    self.start_replace_group.insert(start_m);
                    self.end_replace_group.insert(*only_end);
                }
            }
        }
    }
}

/// Checks whether `end_m` balances every call to a method in `starts` across `ir`'s CFG
/// (nesting depth never goes negative and returns to 0 on every `Return`).
fn method_balances_group(ir: &MethodIr, starts: &BTreeSet<MethodId>, end_m: MethodId) -> bool {
    let mut entry_depth: BTreeMap<dexrs_ir::BlockId, usize> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::new();
    let entry = dexrs_ir::BlockId(0);
    entry_depth.insert(entry, 0);
    queue.push_back(entry);
    let mut saw_end = false;

    while let Some(bid) = queue.pop_front() {
        let Some(&d0) = entry_depth.get(&bid) else {
            continue;
        };
        let mut depth = d0;
        let Some(blk) = ir.block(bid) else {
            return false;
        };
        for &ii in &blk.insts {
            if let Some(Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            }) = ir.inst(ii).map(|i| i.op)
            {
                if starts.contains(&m) {
                    depth = depth.saturating_add(1);
                } else if m == end_m {
                    let Some(d) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = d;
                    saw_end = true;
                }
            }
        }
        match blk.term {
            Terminator::Return(_) => {
                if depth != 0 {
                    return false;
                }
            }
            Terminator::Throw(_) | Terminator::Unreachable => {}
            Terminator::Goto(t) => {
                if let Some(&prev) = entry_depth.get(&t) {
                    if prev != depth {
                        return false;
                    }
                } else {
                    entry_depth.insert(t, depth);
                    queue.push_back(t);
                }
            }
            Terminator::If { then_, else_, .. } => {
                for t in [then_, else_] {
                    if let Some(&prev) = entry_depth.get(&t) {
                        if prev != depth {
                            return false;
                        }
                    } else {
                        entry_depth.insert(t, depth);
                        queue.push_back(t);
                    }
                }
            }
            Terminator::Switch { table, default, .. } => {
                let mut succs = vec![default];
                if let Some(st) = ir.switch_tables.get(table.index()) {
                    succs.extend(st.cases.iter().map(|c| c.target));
                }
                for t in succs {
                    if let Some(&prev) = entry_depth.get(&t) {
                        if prev != depth {
                            return false;
                        }
                    } else {
                        entry_depth.insert(t, depth);
                        queue.push_back(t);
                    }
                }
            }
        }
    }
    saw_end
}

fn single_composer_void_call_follow(
    ir: &MethodIr,
    start: dexrs_ir::BlockId,
    composer_vals: &BTreeSet<ValueId>,
    program: &Program<'_>,
    composer_types: &BTreeSet<TypeId>,
) -> Option<MethodId> {
    let mut cur = start;
    for _ in 0..3 {
        if let Some(m) = single_composer_void_call(ir, cur, composer_vals, program, composer_types)
        {
            return Some(m);
        }
        let blk = ir.block(cur)?;
        let only_trivial = blk.insts.iter().all(|&ii| {
            matches!(
                ir.inst(ii).map(|i| i.op),
                Some(Op::Phi { .. } | Op::Const { .. })
            )
        });
        if !only_trivial {
            return None;
        }
        if let Terminator::Goto(next) = blk.term {
            cur = next;
        } else {
            return None;
        }
    }
    None
}

fn single_composer_void_call_with_masks(
    ir: &MethodIr,
    bb: dexrs_ir::BlockId,
    composer_vals: &BTreeSet<ValueId>,
    program: &Program<'_>,
    composer_types: &BTreeSet<TypeId>,
) -> Option<MethodId> {
    let blk = ir.block(bb)?;
    let s = program.symbols();
    let mut found: Option<MethodId> = None;
    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                if ops.first().is_some_and(|v| composer_vals.contains(v))
                    && composer_types.contains(&s.method(m).class)
                    && s.proto_descriptor(s.method(m).proto) == "()V"
                {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(m);
                } else {
                    return None;
                }
            }
            Op::Phi { .. }
            | Op::Const { .. }
            | Op::Binary {
                op:
                    dexrs_ir::BinOp::And
                    | dexrs_ir::BinOp::Or
                    | dexrs_ir::BinOp::Shl
                    | dexrs_ir::BinOp::Shr
                    | dexrs_ir::BinOp::Ushr,
                ..
            } => {}
            _ => return None,
        }
    }
    found
}

fn single_composer_void_call(
    ir: &MethodIr,
    bb: dexrs_ir::BlockId,
    composer_vals: &BTreeSet<ValueId>,
    program: &Program<'_>,
    composer_types: &BTreeSet<TypeId>,
) -> Option<MethodId> {
    let blk = ir.block(bb)?;
    let s = program.symbols();
    let mut found: Option<MethodId> = None;
    for &ii in &blk.insts {
        let inst = ir.inst(ii)?;
        match inst.op {
            Op::Invoke {
                target: InvokeTarget::Method(m),
                args,
                ..
            } => {
                let ops = ir.operands_of(args);
                if ops.first().is_some_and(|v| composer_vals.contains(v))
                    && composer_types.contains(&s.method(m).class)
                    && s.proto_descriptor(s.method(m).proto) == "()V"
                {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(m);
                } else {
                    return None;
                }
            }
            Op::Phi { .. } | Op::Const { .. } => {}
            _ => return None,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{KotlinOptions, plan as run_kotlin_plan};
    use dexrs_ir::{Fuel, IrBuilder, MethodMeta, TypeHint};
    use dexrs_model::CodeUnit;

    #[test]
    fn secondary_replace_group_disambiguates_balanced_const_and_rejects_unpaired_or_non_const() {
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
        let rt = kp.runtime();
        let composer_ty = rt.types(RuntimeRole::Composer)[0];
        let start_m = rt.methods(RuntimeRole::StartReplaceGroup)[0];
        let end_m = rt.methods(RuntimeRole::EndReplaceGroup)[0];

        let run_case = |balanced: bool, const_key: bool| -> ComposeRoles {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let c = b.new_param(TypeHint::Ref);
            let k_param = b.new_param(TypeHint::Int32);
            let b0 = b.new_block(CodeUnit(0));
            b.set_entry(b0);
            let key_v = if const_key {
                let k = b.new_value(TypeHint::Int32);
                b.push_inst(
                    b0,
                    Op::Const {
                        dst: k,
                        value: ConstValue::I32(42),
                    },
                    CodeUnit(0),
                );
                k
            } else {
                k_param
            };
            let s_ops = b.operands(&[c, key_v]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(start_m),
                    args: s_ops,
                },
                CodeUnit(2),
            );
            if balanced {
                let e_ops = b.operands(&[c]);
                b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: None,
                        kind: InvokeKind::Interface,
                        target: InvokeTarget::Method(end_m),
                        args: e_ops,
                    },
                    CodeUnit(4),
                );
            }
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(6)));
            let ir = b.finish().expect("finish ir");

            // Simulate an obfuscated APK where `start_m`/`end_m` are the secondary
            // `startReplaceableGroup`/`endReplaceableGroup` pair unknown to `RuntimeMap`.
            let mut roles = ComposeRoles::default();
            roles.composer_types.insert(composer_ty);
            let mut cvals = BTreeSet::new();
            cvals.insert(c);
            roles.disambiguate_secondary_replace_groups(&program, &ir, &cvals);
            roles
        };

        let ok = run_case(true, true);
        assert!(ok.start_replace_group.contains(&start_m));
        assert!(ok.end_replace_group.contains(&end_m));

        let unpaired = run_case(false, true);
        assert!(!unpaired.start_replace_group.contains(&start_m));
        assert!(!unpaired.end_replace_group.contains(&end_m));

        let non_const = run_case(true, false);
        assert!(!non_const.start_replace_group.contains(&start_m));
        assert!(!non_const.end_replace_group.contains(&end_m));

        // If `end_m` is ALREADY in `self.end_replace_group`, `start_m` must balance with it
        // rather than pairing with an unrelated unknown `()V` method on `Composer`.
        let other_void_m = rt.methods(RuntimeRole::StartDefaults).first().copied();
        if let Some(other_m) = other_void_m {
            let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
            let c = b.new_param(TypeHint::Ref);
            let b0 = b.new_block(CodeUnit(0));
            b.set_entry(b0);
            let k = b.new_value(TypeHint::Int32);
            b.push_inst(
                b0,
                Op::Const {
                    dst: k,
                    value: ConstValue::I32(99),
                },
                CodeUnit(0),
            );
            let s_ops = b.operands(&[c, k]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(start_m),
                    args: s_ops,
                },
                CodeUnit(2),
            );
            let o_ops = b.operands(&[c]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(other_m),
                    args: o_ops,
                },
                CodeUnit(4),
            );
            let e_ops = b.operands(&[c]);
            b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Interface,
                    target: InvokeTarget::Method(end_m),
                    args: e_ops,
                },
                CodeUnit(6),
            );
            b.set_term(b0, Terminator::Return(None), Some(CodeUnit(8)));
            let ir = b.finish().expect("finish ir");

            let mut roles = ComposeRoles::default();
            roles.composer_types.insert(composer_ty);
            roles.end_replace_group.insert(end_m);
            let mut cvals = BTreeSet::new();
            cvals.insert(c);
            roles.disambiguate_secondary_replace_groups(&program, &ir, &cvals);
            assert!(roles.start_replace_group.contains(&start_m));
            assert!(
                !roles.end_replace_group.contains(&other_m),
                "must NOT pair start_m with unknown ()V when start_m already balances with existing end_replace_group"
            );
        }
    }
}
