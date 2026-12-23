//! Original-side canonicalisation and independent verification checks (`docs/VERIFY.md` §6):
//!
//! - §6.1 **Coroutines**: checks 1 (unreachability of `E_d` -> `B_d`), 2 (dead stores &
//!   `ParamFieldStore`), and 3 (deletable roles & `CONT` uses), producing a canonical reference
//!   `MethodIr` with `E_d`, `B_d`, `I_d` removed and `CONT = ContinuationOf(completion)`.
//! - §6.3 **Compose elision**: checks 1 to 6 (edges/blocks & scaffolding-test reduction,
//!   deletable roles, value uses, pairing, restart tails, singleton holders), producing a
//!   canonical reference `MethodIr` with `COMPOSE`, `RememberKeys`, `MovableKeys` and
//!   `ComposableLambda`.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use dexrs_ast::{ComposeElision, ComposeRole, MethodAst, UnitAst};
use dexrs_idioms::{DeclRefs, RefKey};
use dexrs_ir::{
    BlockId, ConstValue, Def, EdgeKind, ExternMethod, Fuel, InstId, InvokeKind, InvokeTarget,
    IrBuilder, MethodIr, Op, SwitchCase, SwitchTable, Terminator, TypeHint, ValueId,
};
use dexrs_kotlin::{DeletedRole, Inversion, KotlinProgram, RuntimeRole};
use dexrs_model::{ClassId, FieldId, MethodId, Program, TypeId};

use crate::Rejection;
use crate::canon::{
    PSEUDO_COMPOSABLE_LAMBDA, PSEUDO_COMPOSE_MARKER, PSEUDO_CONT_OF, PSEUDO_MOVABLE_KEYS,
    PSEUDO_REMEMBER_KEYS,
};

/// Outcome of an original-side rewrite (§6.1 or §6.3).
pub(crate) enum OrigOutcome {
    /// Original-side checks passed; use this rewritten `MethodIr` as the reference.
    Ok(Box<MethodIr>),
    /// An independent check failed -> reject the method!
    Rejected(Rejection),
    /// Budget exhausted.
    Budget,
}

/// Checks whether `target` in `ir` calls a method playing `role` (resolving cross-DEX refs).
fn invoke_has_role(
    program: &Program<'_>,
    kp: &KotlinProgram,
    kind: InvokeKind,
    target: InvokeTarget,
    role: RuntimeRole,
) -> bool {
    match target {
        InvokeTarget::Method(m) => {
            if kp.runtime().is(m, role) {
                return true;
            }
            program
                .resolve_method_def(m, kind)
                .and_then(|(cid, idx)| program.get_class_by_id(cid)?.methods.get(idx))
                .is_some_and(|md| kp.runtime().is(md.id, role))
        }
        _ => false,
    }
}

/// Checks whether `f` (or its resolved field declaration across DEX files) is `COROUTINE_SUSPENDED`.
fn is_suspended_field(
    program: &Program<'_>,
    runtime: &dexrs_kotlin::RuntimeMap,
    f: FieldId,
) -> bool {
    let Some(want) = runtime.coroutine_suspended_field() else {
        return false;
    };
    if f == want {
        return true;
    }
    match program.resolve_field(f) {
        dexrs_model::Resolution::Defined { class, def }
        | dexrs_model::Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .is_some_and(|fd| fd.id == want),
        _ => false,
    }
}

/// §6.1: Applies and independently verifies a coroutine `Inversion` on `ref_ir` (`ir_of(m)`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_coroutine_orig(
    program: &Program<'_>,
    kp: &KotlinProgram,
    unit: Option<&UnitAst>,
    stage_added_refs: Option<&DeclRefs>,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    ref_ir: &MethodIr,
    inv: &Inversion,
    is_suspend_lambda: bool,
    fuel: &mut Fuel,
) -> OrigOutcome {
    let del_edges: HashSet<(BlockId, EdgeKind)> = inv.deleted_edges.iter().copied().collect();
    let del_blocks: BTreeSet<BlockId> = inv.deleted_blocks.iter().copied().collect();
    let del_insts: BTreeMap<InstId, DeletedRole> = inv.deleted_insts.iter().copied().collect();

    // -----------------------------------------------------------------------
    // Check 1: Unreachability (CFG fact: removing `E_d` makes unreachable == `B_d`).
    // -----------------------------------------------------------------------
    let mut reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    reachable.insert(ref_ir.entry);
    queue.push_back(ref_ir.entry);

    while let Some(bid) = queue.pop_front() {
        if fuel.consume(1).is_err() {
            return OrigOutcome::Budget;
        }
        let Some(blk) = ref_ir.block(bid) else {
            continue;
        };
        for c in &blk.catches {
            if !del_edges.contains(&(bid, EdgeKind::Catch(c.ty))) && reachable.insert(c.handler) {
                queue.push_back(c.handler);
            }
        }
        match blk.term {
            Terminator::Goto(t) => {
                if !del_edges.contains(&(bid, EdgeKind::Jump))
                    && !del_edges.contains(&(bid, EdgeKind::Fallthrough))
                    && reachable.insert(t)
                {
                    queue.push_back(t);
                }
            }
            Terminator::If { then_, else_, .. } => {
                if !del_edges.contains(&(bid, EdgeKind::IfTrue)) && reachable.insert(then_) {
                    queue.push_back(then_);
                }
                if !del_edges.contains(&(bid, EdgeKind::IfFalse)) && reachable.insert(else_) {
                    queue.push_back(else_);
                }
            }
            Terminator::Switch { table, default, .. } => {
                if let Some(st) = ref_ir.switch_table(table) {
                    for case in &st.cases {
                        if !del_edges.contains(&(bid, EdgeKind::Switch(case.key)))
                            && reachable.insert(case.target)
                        {
                            queue.push_back(case.target);
                        }
                    }
                    if !del_edges.contains(&(bid, EdgeKind::SwitchDefault))
                        && reachable.insert(default)
                    {
                        queue.push_back(default);
                    }
                }
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
        }
    }

    // Verify every deleted block is unreachable (and no remaining block was marked deleted).
    for (bi, _) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        let is_unreach = !reachable.contains(&bid);
        let in_del = del_blocks.contains(&bid);
        if is_unreach != in_del {
            return OrigOutcome::Rejected(Rejection {
                kind: "coroutine-unreachability".into(),
                original: format!("b{}", bid.0).into(),
                printed: format!("b{}", bid.0).into(),
                coroutine_check: Some(1),
            });
        }
    }

    // -----------------------------------------------------------------------
    // Check 2: Dead stores (`LabelStore`, `SpillStore`, `ParamFieldStore`).
    // -----------------------------------------------------------------------
    let mut del_field_stores: Vec<(InstId, FieldId, DeletedRole)> = Vec::new();
    for (&iid, &role) in &del_insts {
        if fuel.consume(1).is_err() {
            return OrigOutcome::Budget;
        }
        let Some(inst) = ref_ir.inst(iid) else {
            continue;
        };
        if del_blocks.contains(&inst.block) {
            continue;
        }
        if let (
            DeletedRole::LabelStore | DeletedRole::SpillStore | DeletedRole::ParamFieldStore,
            Op::InstancePut { field, .. },
        ) = (role, &inst.op)
        {
            del_field_stores.push((iid, *field, role));
        }
    }
    // Check that no remaining non-deleted instruction in this method reads a deleted spill/label
    // field (except `ParamFieldStore` self-spills where the read precedes the dispatch).
    let spill_or_label_fields: BTreeSet<FieldId> = del_field_stores
        .iter()
        .filter(|(_, _, r)| matches!(r, DeletedRole::LabelStore | DeletedRole::SpillStore))
        .map(|(_, f, _)| *f)
        .collect();
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if del_blocks.contains(&bid) {
            continue;
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) {
                continue;
            }
            if let Some(inst) = ref_ir.inst(iid) {
                if let Op::InstanceGet { field, .. } = inst.op {
                    if spill_or_label_fields.contains(&field) {
                        return OrigOutcome::Rejected(Rejection {
                            kind: "coroutine-live-store".into(),
                            original: format!("b{}@{:04x}", bid.0, inst.at.0).into(),
                            printed: format!("b{}", bid.0).into(),
                            coroutine_check: Some(2),
                        });
                    }
                }
            }
        }
    }

    let runtime = kp.runtime();
    let symbols = program.symbols();
    let mut cont_base_types: BTreeSet<TypeId> = BTreeSet::new();
    for role in [
        RuntimeRole::Continuation,
        RuntimeRole::BaseContinuationImpl,
        RuntimeRole::ContinuationImpl,
        RuntimeRole::SuspendLambda,
        RuntimeRole::RestrictedContinuationImpl,
        RuntimeRole::RestrictedSuspendLambda,
    ] {
        cont_base_types.extend(runtime.types(role));
    }
    let is_cont_type = |ty: TypeId| -> bool {
        let mut cur = Some(ty);
        for _ in 0..16 {
            let Some(t) = cur else { break };
            if cont_base_types.contains(&t) {
                return true;
            }
            let d = symbols.type_desc(t);
            if d.contains("Continuation") || d.contains("SuspendLambda") {
                return true;
            }
            if program
                .class(t)
                .is_some_and(|c| kp.facts().machine(c.id).is_some())
            {
                return true;
            }
            cur = program.superclass(t);
        }
        false
    };

    // Check 2 (program-wide): no OTHER method in the program (outside `ref_ir.method` and the
    // continuation's own `<init>`) may read any deleted `LabelStore`/`SpillStore` field, AND
    // every deleted `LabelStore`/`SpillStore` field must belong to a continuation/suspend class.
    if !spill_or_label_fields.is_empty() {
        for &fid in &spill_or_label_fields {
            let Some(fs) = symbols.get_field(fid) else {
                continue;
            };
            let is_cont_owner = is_cont_type(fs.class);
            if !is_cont_owner {
                // Verify no other method in the program reads `fid`!
                if let Some(reader_mid) = find_other_field_reader(
                    program,
                    unit,
                    stage_added_refs,
                    reference,
                    ref_ir.method,
                    fid,
                ) {
                    return OrigOutcome::Rejected(Rejection {
                        kind: "coroutine-live-store".into(),
                        original: format!("field {}", fid.0).into(),
                        printed: format!("m{}", reader_mid.0).into(),
                        coroutine_check: Some(2),
                    });
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Check 3: Deletable roles, dispatch switch / exit-test validation & prologue identification.
    // -----------------------------------------------------------------------
    let mut prologue_cont_vals: Vec<ValueId> = Vec::new();
    // Constants of the prologue the method's own code uses: d8 loads one shared constant at the
    // top, before the state machine. They stay constants.
    let mut prologue_consts: Vec<InstId> = Vec::new();
    let mut sentinel_vals: BTreeSet<ValueId> = BTreeSet::new();

    for (&iid, &role) in &del_insts {
        if fuel.consume(1).is_err() {
            return OrigOutcome::Budget;
        }
        let Some(inst) = ref_ir.inst(iid) else {
            continue;
        };
        if del_blocks.contains(&inst.block) {
            continue;
        }
        let role_ok = match (role, &inst.op) {
            (
                DeletedRole::LabelStore | DeletedRole::SpillStore | DeletedRole::ParamFieldStore,
                Op::InstancePut { .. }
                | Op::Const { .. }
                | Op::CheckCast { .. }
                | Op::Phi { .. }
                | Op::Binary { .. }
                | Op::Unary { .. },
            )
            | (DeletedRole::LabelRead, Op::Phi { .. } | Op::CheckCast { .. })
            | (
                DeletedRole::ResultRead,
                Op::InstanceGet { .. } | Op::Phi { .. } | Op::CheckCast { .. },
            )
            | (DeletedRole::NullOutSpill, Op::Const { .. } | Op::CheckCast { .. })
            | (
                DeletedRole::ExitTest,
                Op::Const { .. }
                | Op::Phi { .. }
                | Op::CheckCast { .. }
                | Op::Binary { .. }
                | Op::Unary { .. },
            ) => true,
            (DeletedRole::LabelRead, Op::InstanceGet { field, .. }) => symbols
                .get_field(*field)
                .is_some_and(|fs| is_cont_type(fs.class)),
            (DeletedRole::ThrowOnFailure, Op::Invoke { kind, target, .. }) => {
                invoke_has_role(program, kp, *kind, *target, RuntimeRole::ThrowOnFailure)
            }
            (DeletedRole::NullOutSpill, Op::Invoke { kind, target, .. }) => invoke_has_role(
                program,
                kp,
                *kind,
                *target,
                RuntimeRole::NullOutSpilledVariable,
            ),
            (DeletedRole::Sentinel, Op::Invoke { kind, target, .. }) => {
                let ok = invoke_has_role(
                    program,
                    kp,
                    *kind,
                    *target,
                    RuntimeRole::GetCoroutineSuspended,
                );
                if ok {
                    if let Some(d) = inst.op.dst() {
                        sentinel_vals.insert(d);
                    }
                }
                ok
            }
            (DeletedRole::Sentinel, Op::StaticGet { field, .. }) => {
                let ok = field
                    .field()
                    .is_some_and(|fid| is_suspended_field(program, runtime, fid));
                if ok {
                    if let Some(d) = inst.op.dst() {
                        sentinel_vals.insert(d);
                    }
                }
                ok
            }
            (DeletedRole::Sentinel, Op::Phi { .. } | Op::Const { .. }) => {
                if let Some(d) = inst.op.dst() {
                    sentinel_vals.insert(d);
                }
                true
            }
            (DeletedRole::Prologue, Op::Invoke { kind, target, .. }) => match *target {
                InvokeTarget::Method(cm) => {
                    let is_cont_ctor = symbols.get_method(cm).is_some_and(|ms| {
                        symbols.get_string(ms.name) == Some("<init>") && is_cont_type(ms.class)
                    });
                    is_cont_ctor
                        || invoke_has_role(program, kp, *kind, *target, RuntimeRole::ThrowOnFailure)
                        || invoke_has_role(
                            program,
                            kp,
                            *kind,
                            *target,
                            RuntimeRole::GetCoroutineSuspended,
                        )
                }
                _ => false,
            },
            (DeletedRole::Prologue, _) => {
                if let Some(d) = inst.op.dst() {
                    if is_value_used_outside(ref_ir, d, &del_blocks, &del_insts) {
                        if matches!(inst.op, Op::Const { .. }) {
                            prologue_consts.push(iid);
                        } else {
                            prologue_cont_vals.push(d);
                        }
                    }
                }
                true
            }
            _ => false,
        };
        if !role_ok {
            return OrigOutcome::Rejected(Rejection {
                kind: "coroutine-deleted-role".into(),
                original: format!("b{}@{:04x}:{role:?}", inst.block.0, inst.at.0).into(),
                printed: format!("b{}", inst.block.0).into(),
                coroutine_check: Some(3),
            });
        }
    }

    // Check 3b: Every deleted edge of a `Switch` must belong to a continuation-label dispatch
    // (key defined by `DeletedRole::LabelRead`), and every deleted edge of a suspend exit `If`
    // comparing `r` against `COROUTINE_SUSPENDED` must test the result of a `suspend` call!
    let cont_types: BTreeSet<TypeId> = runtime
        .types(RuntimeRole::Continuation)
        .into_iter()
        .collect();
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if del_blocks.contains(&bid) {
            continue;
        }
        match blk.term {
            Terminator::Switch { key, table, .. } => {
                let has_del_sw = del_edges.contains(&(bid, EdgeKind::SwitchDefault))
                    || ref_ir.switch_table(table).is_some_and(|st| {
                        st.cases
                            .iter()
                            .any(|c| del_edges.contains(&(bid, EdgeKind::Switch(c.key))))
                    });
                if has_del_sw {
                    let key_is_label = ref_ir
                        .value(key)
                        .and_then(|v| v.def.inst())
                        .is_some_and(|di| del_insts.get(&di) == Some(&DeletedRole::LabelRead));
                    if !key_is_label {
                        return OrigOutcome::Rejected(Rejection {
                            kind: "coroutine-dispatch-key".into(),
                            original: format!("b{}", bid.0).into(),
                            printed: format!("b{}", bid.0).into(),
                            coroutine_check: Some(3),
                        });
                    }
                }
            }
            Terminator::If {
                lhs, rhs: Some(rv), ..
            } => {
                let has_del_if = del_edges.contains(&(bid, EdgeKind::IfTrue))
                    || del_edges.contains(&(bid, EdgeKind::IfFalse));
                if has_del_if {
                    let tested = if sentinel_vals.contains(&rv) {
                        Some(lhs)
                    } else if sentinel_vals.contains(&lhs) {
                        Some(rv)
                    } else {
                        None
                    };
                    if let Some(res_v) = tested {
                        let is_cont_arg = |start: ValueId| -> bool {
                            let mut seen = BTreeSet::new();
                            let mut q = VecDeque::new();
                            seen.insert(start);
                            q.push_back(start);
                            while let Some(cur) = q.pop_front() {
                                if prologue_cont_vals.contains(&cur)
                                    || ref_ir.params.last() == Some(&cur)
                                    || (is_suspend_lambda && ref_ir.params.first() == Some(&cur))
                                {
                                    return true;
                                }
                                let Some(di) = ref_ir.value(cur).and_then(|v| v.def.inst()) else {
                                    continue;
                                };
                                match ref_ir.inst(di).map(|i| i.op) {
                                    Some(Op::NewInstance { ty, .. }) if is_cont_type(ty) => {
                                        return true;
                                    }
                                    Some(Op::CheckCast { obj, ty, .. }) => {
                                        if is_cont_type(ty) {
                                            return true;
                                        }
                                        if seen.insert(obj) {
                                            q.push_back(obj);
                                        }
                                    }
                                    Some(Op::Phi { args: pargs, .. }) => {
                                        for &pa in ref_ir.operands_of(pargs) {
                                            if seen.insert(pa) {
                                                q.push_back(pa);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            false
                        };
                        let from_suspend_call = {
                            let mut cur = res_v;
                            for _ in 0..8 {
                                if let Some(di) = ref_ir.value(cur).and_then(|v| v.def.inst()) {
                                    match ref_ir.inst(di).map(|i| i.op) {
                                        Some(Op::CheckCast { obj, .. }) => {
                                            cur = obj;
                                            continue;
                                        }
                                        Some(Op::Phi { args: pargs, .. }) => {
                                            if let Some(pblk) =
                                                ref_ir.inst(di).and_then(|i| ref_ir.block(i.block))
                                            {
                                                let live_arg = pblk
                                                    .preds
                                                    .iter()
                                                    .zip(ref_ir.operands_of(pargs))
                                                    .find_map(|(pr, &av)| {
                                                        (!del_blocks.contains(&pr.block)
                                                            && !del_edges
                                                                .contains(&(pr.block, pr.edge)))
                                                        .then_some(av)
                                                    });
                                                if let Some(av) = live_arg {
                                                    cur = av;
                                                    continue;
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                break;
                            }
                            let is_const_i32 = |v: ValueId| -> bool {
                                ref_ir
                                    .value(v)
                                    .and_then(|val| val.def.inst())
                                    .and_then(|iid| ref_ir.inst(iid))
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
                            let is_const_null = |v: ValueId| -> bool {
                                ref_ir
                                    .value(v)
                                    .and_then(|val| val.def.inst())
                                    .and_then(|iid| ref_ir.inst(iid))
                                    .is_some_and(|i| {
                                        matches!(
                                            i.op,
                                            Op::Const {
                                                value: ConstValue::I32(0),
                                                ..
                                            }
                                        )
                                    })
                            };
                            let peel_to_new_instance =
                                |start: ValueId| -> Option<(ValueId, TypeId)> {
                                    let mut cur_v = start;
                                    for _ in 0..8 {
                                        let di = ref_ir.value(cur_v).and_then(|v| v.def.inst())?;
                                        match ref_ir.inst(di).map(|i| i.op) {
                                            Some(Op::NewInstance { dst, ty }) => {
                                                return Some((dst, ty));
                                            }
                                            Some(Op::CheckCast { obj, .. }) => {
                                                cur_v = obj;
                                            }
                                            Some(Op::Phi { args: pargs, .. }) => {
                                                let pblk = ref_ir
                                                    .inst(di)
                                                    .and_then(|i| ref_ir.block(i.block))?;
                                                let live_arg = pblk
                                                    .preds
                                                    .iter()
                                                    .zip(ref_ir.operands_of(pargs))
                                                    .find_map(|(pr, &av)| {
                                                        (!del_blocks.contains(&pr.block)
                                                            && !del_edges
                                                                .contains(&(pr.block, pr.edge)))
                                                        .then_some(av)
                                                    })?;
                                                cur_v = live_arg;
                                            }
                                            _ => return None,
                                        }
                                    }
                                    None
                                };
                            // Traces `start` strictly to `CONT` (never an arbitrary `NewInstance`
                            // or `CheckCast` to `Continuation`), allowing `intercepted(CONT)`
                            // (including R8-inlined `((ContinuationImpl) CONT).intercepted()`).
                            let is_strict_cont_or_intercepted = |start: ValueId| -> bool {
                                let mut seen = BTreeSet::new();
                                let mut q = VecDeque::new();
                                seen.insert(start);
                                q.push_back(start);
                                while let Some(v_cur) = q.pop_front() {
                                    if prologue_cont_vals.contains(&v_cur)
                                        || (!is_suspend_lambda
                                            && ref_ir.params.last() == Some(&v_cur))
                                        || (is_suspend_lambda
                                            && ref_ir.params.first() == Some(&v_cur))
                                    {
                                        return true;
                                    }
                                    let Some(di) = ref_ir.value(v_cur).and_then(|v| v.def.inst())
                                    else {
                                        continue;
                                    };
                                    match ref_ir.inst(di).map(|i| i.op) {
                                        Some(Op::CheckCast { obj, .. }) => {
                                            if seen.insert(obj) {
                                                q.push_back(obj);
                                            }
                                        }
                                        Some(Op::Phi { args: pargs, .. }) => {
                                            if let Some(pblk) =
                                                ref_ir.inst(di).and_then(|i| ref_ir.block(i.block))
                                            {
                                                for (pr, &pa) in
                                                    pblk.preds.iter().zip(ref_ir.operands_of(pargs))
                                                {
                                                    if !del_blocks.contains(&pr.block)
                                                        && !del_edges.contains(&(pr.block, pr.edge))
                                                        && seen.insert(pa)
                                                    {
                                                        q.push_back(pa);
                                                    }
                                                }
                                            }
                                        }
                                        Some(Op::Invoke {
                                            kind: ik,
                                            target: InvokeTarget::Method(im),
                                            args: iargs,
                                            ..
                                        }) => {
                                            let iops = ref_ir.operands_of(iargs);
                                            let is_static_intercepted = ik == InvokeKind::Static
                                                && iops.len() == 1
                                                && (runtime.is_intercepted(im)
                                                    || symbols.get_method(im).and_then(|ms| {
                                                        symbols.get_string(ms.name)
                                                    }) == Some("intercepted"));
                                            let is_inlined_intercepted = matches!(
                                                ik,
                                                InvokeKind::Virtual | InvokeKind::Direct
                                            ) && iops.len() == 1
                                                && symbols
                                                    .get_method(im)
                                                    .and_then(|ms| symbols.get_proto(ms.proto))
                                                    .is_some_and(|pr| {
                                                        pr.params.is_empty()
                                                            && (cont_types.contains(&pr.ret)
                                                                || is_cont_type(pr.ret))
                                                    });
                                            if is_static_intercepted || is_inlined_intercepted {
                                                if let Some(&arg0) = iops.first() {
                                                    if seen.insert(arg0) {
                                                        q.push_back(arg0);
                                                    }
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                false
                            };
                            let is_builder_receiver_with_cont = |recv: ValueId| -> bool {
                                let Some((new_v, new_ty)) = peel_to_new_instance(recv) else {
                                    return false;
                                };
                                for (cbi, cblk) in ref_ir.blocks.iter().enumerate() {
                                    let cbid = BlockId(cbi as u32);
                                    if del_blocks.contains(&cbid) {
                                        continue;
                                    }
                                    for &ciid in &cblk.insts {
                                        if del_insts.contains_key(&ciid) {
                                            continue;
                                        }
                                        let Some(Op::Invoke {
                                            kind: InvokeKind::Direct,
                                            target: InvokeTarget::Method(ctor),
                                            args: cargs,
                                            ..
                                        }) = ref_ir.inst(ciid).map(|i| i.op)
                                        else {
                                            continue;
                                        };
                                        let ctor_matches =
                                            symbols.get_method(ctor).is_some_and(|ms| {
                                                ms.class == new_ty
                                                    && symbols.get_string(ms.name) == Some("<init>")
                                            });
                                        if !ctor_matches {
                                            continue;
                                        }
                                        let cops = ref_ir.operands_of(cargs);
                                        let recv_matches = cops.first().copied().is_some_and(|r| {
                                            r == new_v
                                                || peel_to_new_instance(r) == Some((new_v, new_ty))
                                        });
                                        if recv_matches
                                            && cops.get(1..).is_some_and(|rest| {
                                                rest.iter()
                                                    .copied()
                                                    .any(is_strict_cont_or_intercepted)
                                            })
                                        {
                                            return true;
                                        }
                                    }
                                }
                                false
                            };
                            ref_ir.value(cur).is_some_and(|v| {
                                if let Def::Inst(di) = v.def {
                                    if let Some(inst) = ref_ir.inst(di) {
                                        if let Op::Invoke {
                                            kind, target, args, ..
                                        } = inst.op
                                        {
                                            let ops = ref_ir.operands_of(args);
                                            // `suspendCoroutine` (`SafeContinuation.getOrThrow()`)
                                            // and `suspendCancellableCoroutine`
                                            // (`CancellableContinuationImpl.getResult()`) produce
                                            // the suspension point result only when invoked on a
                                            // local `NewInstance` whose `<init>` received `CONT`
                                            // or `intercepted(CONT)`.
                                            let is_builder_method = match target {
                                                InvokeTarget::Method(cm) => {
                                                    runtime.is_safe_continuation_get_or_throw(cm)
                                                        || runtime
                                                            .kotlinx_cancellable()
                                                            .is_some_and(|c| c.get_result == cm)
                                                }
                                                _ => false,
                                            };
                                            if is_builder_method {
                                                return ops.len() == 1
                                                    && ops.first().copied().is_some_and(
                                                        is_builder_receiver_with_cont,
                                                    );
                                            }
                                            let has_cont_arg = ops.iter().copied().any(is_cont_arg);
                                            let obj_ty = program.object_type();
                                            let int_ty = symbols.lookup_type("I");
                                            let has_cont_available = !prologue_cont_vals.is_empty()
                                                || !ref_ir.params.is_empty();
                                            let proto_has_cont = match target {
                                                InvokeTarget::Method(cm) => symbols
                                                    .get_method(cm)
                                                    .and_then(|ms| symbols.get_proto(ms.proto))
                                                    .is_some_and(|pr| {
                                                        if pr.params.last().is_some_and(|t| {
                                                            cont_types.contains(t)
                                                                || is_cont_type(*t)
                                                        }) {
                                                            return true;
                                                        }
                                                        // Suspend `$default` stub:
                                                        // `static (..., Continuation, int+, Object)Object`
                                                        // with constant mask slots, null marker,
                                                        // and `CONT` at the continuation slot when
                                                        // `CONT` is available.
                                                        if kind == InvokeKind::Static
                                                            && pr.ret == obj_ty
                                                            && pr.params.len() >= 3
                                                            && pr.params.last() == Some(&obj_ty)
                                                            && ops.len() == pr.params.len()
                                                        {
                                                            if let Some(ity) = int_ty {
                                                                let trailing_ints = pr
                                                                    .params
                                                                    .iter()
                                                                    .rev()
                                                                    .skip(1)
                                                                    .take_while(|&&t| t == ity)
                                                                    .count();
                                                                if trailing_ints > 0
                                                                    && pr.params.len()
                                                                        > trailing_ints + 1
                                                                {
                                                                    let idx = pr.params.len()
                                                                        - trailing_ints
                                                                        - 2;
                                                                    let cont_param_ok = pr
                                                                        .params
                                                                        .get(idx)
                                                                        .is_some_and(|t| {
                                                                            cont_types.contains(t)
                                                                                || is_cont_type(*t)
                                                                        });
                                                                    let masks_ok = ops
                                                                        .get(idx + 1..ops.len() - 1)
                                                                        .is_some_and(|ms| {
                                                                            ms.iter().all(|&mv| {
                                                                                is_const_i32(mv)
                                                                            })
                                                                        });
                                                                    let marker_ok =
                                                                        ops.last().is_some_and(
                                                                            |&mv| is_const_null(mv),
                                                                        );
                                                                    let cont_arg_ok =
                                                                        !has_cont_available
                                                                            || ops
                                                                                .get(idx)
                                                                                .is_some_and(
                                                                                    |&cv| {
                                                                                        is_cont_arg(
                                                                                            cv,
                                                                                        )
                                                                                    },
                                                                                );
                                                                    return cont_param_ok
                                                                        && masks_ok
                                                                        && marker_ok
                                                                        && cont_arg_ok;
                                                                }
                                                            }
                                                        }
                                                        false
                                                    }),
                                                _ => false,
                                            };
                                            return has_cont_arg || proto_has_cont;
                                        }
                                    }
                                }
                                false
                            })
                        };
                        if !from_suspend_call {
                            return OrigOutcome::Rejected(Rejection {
                                kind: "coroutine-exit-test".into(),
                                original: format!("b{}", bid.0).into(),
                                printed: format!("b{}", bid.0).into(),
                                coroutine_check: Some(3),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Rebuild pruned reference IR with `E_d`, `B_d`, `I_d` removed and `CONT` inserted.
    // -----------------------------------------------------------------------
    let completion_param: Option<ValueId> = if is_suspend_lambda {
        ref_ir.params.first().copied()
    } else {
        ref_ir.params.last().copied()
    };

    match rebuild_pruned_coroutine_ir(
        program,
        ref_ir,
        &del_edges,
        &del_blocks,
        &del_insts,
        &prologue_cont_vals,
        &prologue_consts,
        completion_param,
        is_suspend_lambda,
        fuel,
    ) {
        Ok(ir) => OrigOutcome::Ok(Box::new(ir)),
        Err(RebuildErr::Budget) => OrigOutcome::Budget,
        Err(RebuildErr::Msg(msg)) => OrigOutcome::Rejected(Rejection {
            kind: "coroutine-rebuild".into(),
            original: msg.into(),
            printed: "entry".into(),
            coroutine_check: Some(3),
        }),
    }
}

fn is_value_used_outside(
    ir: &MethodIr,
    v: ValueId,
    del_blocks: &BTreeSet<BlockId>,
    del_insts: &BTreeMap<InstId, DeletedRole>,
) -> bool {
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if del_blocks.contains(&bid) {
            continue;
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) {
                continue;
            }
            if let Some(inst) = ir.inst(iid) {
                if ir.uses_of(inst).any(|u| u == v) {
                    return true;
                }
            }
        }
        let term_uses = match blk.term {
            Terminator::If { lhs, rhs, .. } => lhs == v || rhs == Some(v),
            Terminator::Switch { key, .. } => key == v,
            Terminator::Return(Some(x)) | Terminator::Throw(x) => x == v,
            Terminator::Goto(_) | Terminator::Return(None) | Terminator::Unreachable => false,
        };
        if term_uses {
            return true;
        }
    }
    false
}

enum RebuildErr {
    Budget,
    Msg(String),
}

#[allow(clippy::too_many_arguments)]
fn rebuild_pruned_coroutine_ir(
    program: &Program<'_>,
    ref_ir: &MethodIr,
    del_edges: &HashSet<(BlockId, EdgeKind)>,
    del_blocks: &BTreeSet<BlockId>,
    del_insts: &BTreeMap<InstId, DeletedRole>,
    prologue_cont_vals: &[ValueId],
    prologue_consts: &[InstId],
    completion_param: Option<ValueId>,
    is_suspend_lambda: bool,
    fuel: &mut Fuel,
) -> Result<MethodIr, RebuildErr> {
    let mut b = IrBuilder::new(ref_ir.method, ref_ir.meta.clone());
    let mut block_map: BTreeMap<BlockId, BlockId> = BTreeMap::new();
    let mut val_map: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    let mut entry_b = BlockId(0);

    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let old = BlockId(bi as u32);
        if del_blocks.contains(&old) {
            continue;
        }
        let nb = b.new_block(blk.start);
        if old == ref_ir.entry {
            b.set_entry(nb);
            entry_b = nb;
        }
        block_map.insert(old, nb);
    }

    for &p in &ref_ir.params {
        let hint = ref_ir.value(p).map_or(TypeHint::Unknown, |v| v.hint);
        let np = b.new_param(hint);
        val_map.insert(p, np);
    }

    let cont_extern = b.add_extern(ExternMethod {
        class: program.object_type(),
        name: PSEUDO_CONT_OF.into(),
        descriptor: "(Ljava/lang/Object;)Ljava/lang/Object;".into(),
    });
    if !prologue_cont_vals.is_empty() {
        let cont_v = if is_suspend_lambda {
            completion_param
                .and_then(|cp| val_map.get(&cp).copied())
                .unwrap_or_else(|| b.new_value(TypeHint::Ref))
        } else if let Some(cp) = completion_param.and_then(|p| val_map.get(&p).copied()) {
            let cv = b.new_value(TypeHint::Ref);
            let args_range = b.operands(&[cp]);
            b.push_inst(
                entry_b,
                Op::Invoke {
                    dst: Some(cv),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Extern(cont_extern),
                    args: args_range,
                },
                dexrs_model::CodeUnit(0),
            );
            cv
        } else {
            b.new_value(TypeHint::Ref)
        };
        for &old_cont in prologue_cont_vals {
            val_map.insert(old_cont, cont_v);
        }
    }
    for d in prologue_consts
        .iter()
        .filter_map(|&iid| ref_ir.inst(iid)?.op.dst())
    {
        let hint = ref_ir.value(d).map_or(TypeHint::Unknown, |v| v.hint);
        let nv = b.new_value(hint);
        val_map.insert(d, nv);
    }

    let mut single_pred_phi_alias: Vec<(ValueId, ValueId)> = Vec::new();
    let mut skipped_phis: BTreeSet<InstId> = BTreeSet::new();
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let old_b = BlockId(bi as u32);
        if del_blocks.contains(&old_b) {
            continue;
        }
        let mut live_preds: Vec<usize> = Vec::new();
        for (pi, pred) in blk.preds.iter().enumerate() {
            if !del_blocks.contains(&pred.block) && !del_edges.contains(&(pred.block, pred.edge)) {
                live_preds.push(pi);
            }
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) {
                continue;
            }
            if let Some(inst) = ref_ir.inst(iid) {
                if let Op::Phi { dst, args } = inst.op {
                    if let [only_pred] = live_preds.as_slice() {
                        if let Some(&src_v) = ref_ir.operands_of(args).get(*only_pred) {
                            single_pred_phi_alias.push((dst, src_v));
                            skipped_phis.insert(iid);
                            continue;
                        }
                    }
                }
                if let Some(d) = inst.op.dst() {
                    let hint = ref_ir.value(d).map_or(TypeHint::Unknown, |v| v.hint);
                    let nv = b.new_value(hint);
                    val_map.insert(d, nv);
                }
            }
        }
    }
    for _ in 0..8 {
        let mut prog = false;
        for &(dst, src) in &single_pred_phi_alias {
            if !val_map.contains_key(&dst) {
                if let Some(&mapped) = val_map.get(&src) {
                    val_map.insert(dst, mapped);
                    prog = true;
                }
            }
        }
        if !prog {
            break;
        }
    }

    let mut extern_method_map: BTreeMap<dexrs_ir::ExternId, dexrs_ir::ExternId> = BTreeMap::new();
    let mut extern_field_map: BTreeMap<dexrs_ir::ExternFieldId, dexrs_ir::ExternFieldId> =
        BTreeMap::new();
    let mut text_map: BTreeMap<dexrs_ir::TextId, dexrs_ir::TextId> = BTreeMap::new();
    let mut array_map: BTreeMap<dexrs_ir::ArrayDataId, dexrs_ir::ArrayDataId> = BTreeMap::new();

    for inst in prologue_consts.iter().filter_map(|&iid| ref_ir.inst(iid)) {
        let op = remap_op(
            ref_ir,
            &inst.op,
            &val_map,
            &[],
            &mut b,
            &mut extern_method_map,
            &mut extern_field_map,
            &mut text_map,
            &mut array_map,
        )
        .map_err(|_| RebuildErr::Msg(format!("remap_op prologue@{:04x}", inst.at.0)))?;
        b.push_inst(entry_b, op, inst.at);
    }

    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        if fuel.consume(1).is_err() {
            return Err(RebuildErr::Budget);
        }
        let old_b = BlockId(bi as u32);
        let Some(&new_b) = block_map.get(&old_b) else {
            continue;
        };

        let mut live_preds: Vec<usize> = Vec::new();
        for (pi, pred) in blk.preds.iter().enumerate() {
            if !del_blocks.contains(&pred.block) && !del_edges.contains(&(pred.block, pred.edge)) {
                live_preds.push(pi);
            }
        }

        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) || skipped_phis.contains(&iid) {
                continue;
            }
            let Some(inst) = ref_ir.inst(iid) else {
                continue;
            };
            let new_op = remap_op(
                ref_ir,
                &inst.op,
                &val_map,
                &live_preds,
                &mut b,
                &mut extern_method_map,
                &mut extern_field_map,
                &mut text_map,
                &mut array_map,
            )
            .map_err(|_| RebuildErr::Msg(format!("remap_op b{}@{:04x}", old_b.0, inst.at.0)))?;
            b.push_inst(new_b, new_op, inst.at);
        }

        for c in &blk.catches {
            if !del_edges.contains(&(old_b, EdgeKind::Catch(c.ty))) {
                if let Some(&nh) = block_map.get(&c.handler) {
                    b.add_catch(new_b, c.ty, nh);
                }
            }
        }

        let new_term = remap_term(
            ref_ir, old_b, &blk.term, del_edges, &block_map, &val_map, &mut b,
        )
        .map_err(|_| RebuildErr::Msg(format!("remap_term b{}", old_b.0)))?;
        b.set_term(new_b, new_term, blk.term_at);
    }

    b.finish()
        .map_err(|e| RebuildErr::Msg(format!("finish: {e}")))
}

#[allow(clippy::too_many_arguments)]
fn remap_op(
    src_ir: &MethodIr,
    op: &Op,
    val_map: &BTreeMap<ValueId, ValueId>,
    live_preds: &[usize],
    b: &mut IrBuilder,
    em_map: &mut BTreeMap<dexrs_ir::ExternId, dexrs_ir::ExternId>,
    ef_map: &mut BTreeMap<dexrs_ir::ExternFieldId, dexrs_ir::ExternFieldId>,
    tx_map: &mut BTreeMap<dexrs_ir::TextId, dexrs_ir::TextId>,
    ad_map: &mut BTreeMap<dexrs_ir::ArrayDataId, dexrs_ir::ArrayDataId>,
) -> Result<Op, bool> {
    let v = |id: ValueId| val_map.get(&id).copied().ok_or(false);
    Ok(match *op {
        Op::Const { dst, value } => {
            let new_val = match value {
                ConstValue::Text(tid) => {
                    let nt = if let Some(&existing) = tx_map.get(&tid) {
                        existing
                    } else {
                        let s = src_ir.text(tid).ok_or(false)?;
                        let nt = b.add_text(s);
                        tx_map.insert(tid, nt);
                        nt
                    };
                    ConstValue::Text(nt)
                }
                other => other,
            };
            Op::Const {
                dst: v(dst)?,
                value: new_val,
            }
        }
        Op::Phi { dst, args } => {
            let old_args = src_ir.operands_of(args);
            let mut kept = Vec::with_capacity(live_preds.len());
            for &pi in live_preds {
                if let Some(&oa) = old_args.get(pi) {
                    kept.push(v(oa)?);
                }
            }
            let r = b.operands(&kept);
            Op::Phi {
                dst: v(dst)?,
                args: r,
            }
        }
        Op::Exception { dst } => Op::Exception { dst: v(dst)? },
        Op::Unary { dst, op, src } => Op::Unary {
            dst: v(dst)?,
            op,
            src: v(src)?,
        },
        Op::Binary {
            dst,
            op,
            kind,
            lhs,
            rhs,
        } => Op::Binary {
            dst: v(dst)?,
            op,
            kind,
            lhs: v(lhs)?,
            rhs: v(rhs)?,
        },
        Op::Compare { dst, op, lhs, rhs } => Op::Compare {
            dst: v(dst)?,
            op,
            lhs: v(lhs)?,
            rhs: v(rhs)?,
        },
        Op::InstanceOf { dst, obj, ty } => Op::InstanceOf {
            dst: v(dst)?,
            obj: v(obj)?,
            ty,
        },
        Op::CheckCast { dst, obj, ty } => Op::CheckCast {
            dst: v(dst)?,
            obj: v(obj)?,
            ty,
        },
        Op::ArrayLength { dst, array } => Op::ArrayLength {
            dst: v(dst)?,
            array: v(array)?,
        },
        Op::NewInstance { dst, ty } => Op::NewInstance { dst: v(dst)?, ty },
        Op::NewArray { dst, ty, len } => Op::NewArray {
            dst: v(dst)?,
            ty,
            len: v(len)?,
        },
        Op::FilledNewArray { dst, ty, elems } => {
            let mut ns = Vec::new();
            for &e in src_ir.operands_of(elems) {
                ns.push(v(e)?);
            }
            let r = b.operands(&ns);
            Op::FilledNewArray {
                dst: dst.map(v).transpose()?,
                ty,
                elems: r,
            }
        }
        Op::FillArrayData { array, data } => {
            let nd = if let Some(&existing) = ad_map.get(&data) {
                existing
            } else {
                let d = src_ir.array_data_at(data).ok_or(false)?.clone();
                let nd = b.add_array_data(d);
                ad_map.insert(data, nd);
                nd
            };
            Op::FillArrayData {
                array: v(array)?,
                data: nd,
            }
        }
        Op::ArrayGet {
            dst,
            kind,
            array,
            index,
        } => Op::ArrayGet {
            dst: v(dst)?,
            kind,
            array: v(array)?,
            index: v(index)?,
        },
        Op::ArrayPut {
            kind,
            array,
            index,
            value,
        } => Op::ArrayPut {
            kind,
            array: v(array)?,
            index: v(index)?,
            value: v(value)?,
        },
        Op::InstanceGet {
            dst,
            kind,
            obj,
            field,
        } => Op::InstanceGet {
            dst: v(dst)?,
            kind,
            obj: v(obj)?,
            field,
        },
        Op::InstancePut {
            kind,
            obj,
            field,
            value,
        } => Op::InstancePut {
            kind,
            obj: v(obj)?,
            field,
            value: v(value)?,
        },
        Op::StaticGet { dst, kind, field } => {
            let nf = match field {
                dexrs_ir::FieldTarget::Field(f) => dexrs_ir::FieldTarget::Field(f),
                dexrs_ir::FieldTarget::Extern(ef) => {
                    let nef = if let Some(&existing) = ef_map.get(&ef) {
                        existing
                    } else {
                        let f = src_ir.extern_field(ef).ok_or(false)?.clone();
                        let nef = b.add_extern_field(f);
                        ef_map.insert(ef, nef);
                        nef
                    };
                    dexrs_ir::FieldTarget::Extern(nef)
                }
            };
            Op::StaticGet {
                dst: v(dst)?,
                kind,
                field: nf,
            }
        }
        Op::StaticPut { kind, field, value } => Op::StaticPut {
            kind,
            field,
            value: v(value)?,
        },
        Op::Invoke {
            dst,
            kind,
            target,
            args,
        } => {
            let nt = match target {
                InvokeTarget::Extern(em) => {
                    let nem = if let Some(&existing) = em_map.get(&em) {
                        existing
                    } else {
                        let m = src_ir.extern_method(em).ok_or(false)?.clone();
                        let nem = b.add_extern(m);
                        em_map.insert(em, nem);
                        nem
                    };
                    InvokeTarget::Extern(nem)
                }
                other => other,
            };
            let mut ns = Vec::new();
            for &a in src_ir.operands_of(args) {
                ns.push(v(a)?);
            }
            let r = b.operands(&ns);
            Op::Invoke {
                dst: dst.map(v).transpose()?,
                kind,
                target: nt,
                args: r,
            }
        }
        Op::MonitorEnter { obj } => Op::MonitorEnter { obj: v(obj)? },
        Op::MonitorExit { obj } => Op::MonitorExit { obj: v(obj)? },
    })
}

fn remap_term(
    src_ir: &MethodIr,
    old_b: BlockId,
    term: &Terminator,
    del_edges: &HashSet<(BlockId, EdgeKind)>,
    block_map: &BTreeMap<BlockId, BlockId>,
    val_map: &BTreeMap<ValueId, ValueId>,
    b: &mut IrBuilder,
) -> Result<Terminator, bool> {
    let v = |id: ValueId| val_map.get(&id).copied().ok_or(false);
    let blk = |id: BlockId| block_map.get(&id).copied().ok_or(false);
    Ok(match *term {
        Terminator::Goto(t) => Terminator::Goto(blk(t)?),
        Terminator::If {
            cond,
            lhs,
            rhs,
            then_,
            else_,
        } => {
            let then_del = del_edges.contains(&(old_b, EdgeKind::IfTrue));
            let else_del = del_edges.contains(&(old_b, EdgeKind::IfFalse));
            match (then_del, else_del) {
                (true, false) => Terminator::Goto(blk(else_)?),
                (false, true) => Terminator::Goto(blk(then_)?),
                (false, false) => Terminator::If {
                    cond,
                    lhs: v(lhs)?,
                    rhs: rhs.map(v).transpose()?,
                    then_: blk(then_)?,
                    else_: blk(else_)?,
                },
                (true, true) => return Err(false),
            }
        }
        Terminator::Switch {
            key,
            table,
            default,
        } => {
            let st = src_ir.switch_table(table).ok_or(false)?;
            let mut live_cases: Vec<SwitchCase> = Vec::new();
            for case in &st.cases {
                if !del_edges.contains(&(old_b, EdgeKind::Switch(case.key))) {
                    live_cases.push(SwitchCase {
                        key: case.key,
                        target: blk(case.target)?,
                    });
                }
            }
            let def_live = !del_edges.contains(&(old_b, EdgeKind::SwitchDefault));
            if live_cases.is_empty() && def_live {
                Terminator::Goto(blk(default)?)
            } else if let [only] = live_cases.as_slice() {
                if def_live {
                    let nt = b.add_switch_table(SwitchTable { cases: live_cases });
                    Terminator::Switch {
                        key: v(key)?,
                        table: nt,
                        default: blk(default)?,
                    }
                } else {
                    Terminator::Goto(only.target)
                }
            } else if !def_live {
                return Err(false);
            } else {
                let nt = b.add_switch_table(SwitchTable { cases: live_cases });
                Terminator::Switch {
                    key: v(key)?,
                    table: nt,
                    default: blk(default)?,
                }
            }
        }
        Terminator::Return(val) => Terminator::Return(val.map(v).transpose()?),
        Terminator::Throw(val) => Terminator::Throw(v(val)?),
        Terminator::Unreachable => Terminator::Unreachable,
    })
}

/// §6.3: Applies and independently verifies `ComposeElision` on `ref_ir` (`ir_of(m)`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_compose_orig(
    program: &Program<'_>,
    kp: &KotlinProgram,
    unit: &UnitAst,
    stage_added_refs: Option<&DeclRefs>,
    method_ast: &MethodAst,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    ref_ir: &MethodIr,
    elision: &ComposeElision,
    fuel: &mut Fuel,
) -> OrigOutcome {
    let del_edges: HashSet<(BlockId, EdgeKind)> = elision.deleted_edges.iter().copied().collect();
    let del_blocks: BTreeSet<BlockId> = elision.deleted_blocks.iter().copied().collect();
    let del_insts: BTreeMap<InstId, ComposeRole> = elision.deleted_insts.iter().copied().collect();

    // Check 1: Unreachability of `B_d` once `E_d` is removed.
    let mut reachable: BTreeSet<BlockId> = BTreeSet::new();
    let mut queue: VecDeque<BlockId> = VecDeque::new();
    reachable.insert(ref_ir.entry);
    queue.push_back(ref_ir.entry);
    while let Some(bid) = queue.pop_front() {
        if fuel.consume(1).is_err() {
            return OrigOutcome::Budget;
        }
        let Some(blk) = ref_ir.block(bid) else {
            continue;
        };
        for c in &blk.catches {
            if !del_edges.contains(&(bid, EdgeKind::Catch(c.ty))) && reachable.insert(c.handler) {
                queue.push_back(c.handler);
            }
        }
        match blk.term {
            Terminator::Goto(t) => {
                if !del_edges.contains(&(bid, EdgeKind::Jump))
                    && !del_edges.contains(&(bid, EdgeKind::Fallthrough))
                    && reachable.insert(t)
                {
                    queue.push_back(t);
                }
            }
            Terminator::If { then_, else_, .. } => {
                if !del_edges.contains(&(bid, EdgeKind::IfTrue)) && reachable.insert(then_) {
                    queue.push_back(then_);
                }
                if !del_edges.contains(&(bid, EdgeKind::IfFalse)) && reachable.insert(else_) {
                    queue.push_back(else_);
                }
            }
            Terminator::Switch { table, default, .. } => {
                if let Some(st) = ref_ir.switch_table(table) {
                    for case in &st.cases {
                        if !del_edges.contains(&(bid, EdgeKind::Switch(case.key)))
                            && reachable.insert(case.target)
                        {
                            queue.push_back(case.target);
                        }
                    }
                    if !del_edges.contains(&(bid, EdgeKind::SwitchDefault))
                        && reachable.insert(default)
                    {
                        queue.push_back(default);
                    }
                }
            }
            Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
        }
    }

    for (bi, _) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if reachable.contains(&bid) == del_blocks.contains(&bid) {
            return OrigOutcome::Rejected(Rejection {
                kind: "compose-unreachability".into(),
                original: format!("b{}", bid.0).into(),
                printed: format!("b{}", bid.0).into(),
                coroutine_check: None,
            });
        }
    }

    // Collect Composer/mask values defined by `I_d` (plus the method's Composer parameter).
    let runtime = kp.runtime();
    let composers: BTreeSet<TypeId> = runtime.types(RuntimeRole::Composer).into_iter().collect();
    let mut composer_param_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut mask_param_vals: BTreeSet<ValueId> = BTreeSet::new();
    let symbols = program.symbols();
    if let Some(ms) = symbols.get_method(ref_ir.method) {
        if let Some(proto) = symbols.get_proto(ms.proto) {
            let offset = usize::from(
                program
                    .method_def(ref_ir.method)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_some_and(|d| !d.access.is_static()),
            );
            let mut saw_composer = false;
            for (pi, &pty) in proto.params.iter().enumerate() {
                if composers.contains(&pty) {
                    saw_composer = true;
                    if let Some(&pv) = ref_ir.params.get(offset + pi) {
                        composer_param_vals.insert(pv);
                    }
                } else if saw_composer && symbols.type_desc(pty) == "I" {
                    if let Some(&pv) = ref_ir.params.get(offset + pi) {
                        mask_param_vals.insert(pv);
                    }
                }
            }
        }
    }

    let mut composer_vals: BTreeSet<ValueId> = composer_param_vals.clone();
    for (&iid, &role) in &del_insts {
        if role == ComposeRole::StartRestartGroup {
            if let Some(d) = ref_ir.inst(iid).and_then(|i| i.op.dst()) {
                composer_vals.insert(d);
            }
        }
    }

    let del_vals: BTreeSet<ValueId> = del_insts
        .keys()
        .filter_map(|&iid| ref_ir.inst(iid)?.op.dst())
        .collect();

    let restart_classes: BTreeSet<TypeId> = elision
        .restart
        .iter()
        .filter_map(|t| program.get_class_by_id(t.class).map(|c| c.ty))
        .collect();

    // Check 1b: Every deleted block `B_d` may only contain Compose runtime/scaffolding/restart
    // instructions, never an arbitrary user call.
    for &db in &del_blocks {
        let Some(blk) = ref_ir.block(db) else {
            continue;
        };
        for &iid in &blk.insts {
            let Some(inst) = ref_ir.inst(iid) else {
                continue;
            };
            if let Op::Invoke { target, .. } = inst.op {
                let allowed = match target {
                    InvokeTarget::Method(cm) => {
                        runtime.role_of_method(cm).is_some()
                            || symbols.get_method(cm).is_some_and(|ms| {
                                let cd = symbols.type_desc(ms.class);
                                restart_classes.contains(&ms.class)
                                    || composers.contains(&ms.class)
                                    || cd.starts_with("Landroidx/compose/")
                                    || (symbols.get_string(ms.name) == Some("valueOf")
                                        && matches!(
                                            cd,
                                            "Ljava/lang/Boolean;"
                                                | "Ljava/lang/Byte;"
                                                | "Ljava/lang/Character;"
                                                | "Ljava/lang/Short;"
                                                | "Ljava/lang/Integer;"
                                                | "Ljava/lang/Long;"
                                                | "Ljava/lang/Float;"
                                                | "Ljava/lang/Double;"
                                        ))
                            })
                    }
                    _ => false,
                };
                if !allowed {
                    return OrigOutcome::Rejected(Rejection {
                        kind: "compose-deleted-user-call".into(),
                        original: format!("b{}@{:04x}", db.0, inst.at.0).into(),
                        printed: format!("b{}", db.0).into(),
                        coroutine_check: None,
                    });
                }
            }
        }
    }

    // Check 1c: Every deleted branch edge must come from a scaffolding test (derived from Composer,
    // `$changed`/`$default` masks, or deleted scaffolding instructions — never a user value).
    let const_i32_of = |v: ValueId| -> Option<i32> {
        let val = ref_ir.value(v)?;
        let Def::Inst(di) = val.def else { return None };
        match ref_ir.inst(di)?.op {
            Op::Const {
                value: ConstValue::I32(n),
                ..
            } => Some(n),
            _ => None,
        }
    };
    let is_scaffolding_val = |v: ValueId| -> bool {
        if composer_vals.contains(&v) || mask_param_vals.contains(&v) || const_i32_of(v).is_some() {
            return true;
        }
        let Some(val) = ref_ir.value(v) else {
            return false;
        };
        let Def::Inst(di) = val.def else {
            return false;
        };
        if !del_insts.contains_key(&di) {
            return false;
        }
        // If `di` is a Composer method call (`getSkipping`, `getDefaultsInvalid`, `changed*`),
        // verify its receiver IS actually a Composer value (not a user variable!).
        if let Some(inst) = ref_ir.inst(di) {
            if let Op::Invoke {
                kind: InvokeKind::Interface | InvokeKind::Virtual,
                args,
                ..
            } = inst.op
            {
                if let Some(&recv) = ref_ir.operands_of(args).first() {
                    if !composer_vals.contains(&recv) && !del_vals.contains(&recv) {
                        return false;
                    }
                }
            }
        }
        true
    };
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if del_blocks.contains(&bid) {
            continue;
        }
        match blk.term {
            Terminator::If { lhs, rhs, .. }
                if del_edges.contains(&(bid, EdgeKind::IfTrue))
                    || del_edges.contains(&(bid, EdgeKind::IfFalse)) =>
            {
                let lhs_ok = is_scaffolding_val(lhs);
                let rhs_ok = rhs.is_none_or(is_scaffolding_val);
                if !lhs_ok || !rhs_ok {
                    return OrigOutcome::Rejected(Rejection {
                        kind: "compose-deleted-user-branch".into(),
                        original: format!("b{}", bid.0).into(),
                        printed: format!("b{}", bid.0).into(),
                        coroutine_check: None,
                    });
                }
            }
            Terminator::Switch { key, table, .. } => {
                let has_del = del_edges.contains(&(bid, EdgeKind::SwitchDefault))
                    || ref_ir.switch_table(table).is_some_and(|st| {
                        st.cases
                            .iter()
                            .any(|c| del_edges.contains(&(bid, EdgeKind::Switch(c.key))))
                    });
                if has_del && !is_scaffolding_val(key) {
                    return OrigOutcome::Rejected(Rejection {
                        kind: "compose-deleted-user-branch".into(),
                        original: format!("b{}", bid.0).into(),
                        printed: format!("b{}", bid.0).into(),
                        coroutine_check: None,
                    });
                }
            }
            _ => {}
        }
    }

    // Check 2 & 3: `RememberParam { slot }` mask matches `7 << (3*(slot % 10) + 1)` and `slot`
    // does not name a defaulted parameter; Check 5a: restart & trace keys match if both present.
    let mut restart_key: Option<i32> = None;
    let mut trace_key: Option<i32> = None;
    let has_ext_recv = method_ast
        .kotlin
        .as_deref()
        .is_some_and(|kd| kd.receiver.is_some());
    for (&iid, &role) in &del_insts {
        let Some(inst) = ref_ir.inst(iid) else {
            continue;
        };
        if role == ComposeRole::TraceEventStart {
            if let Op::Invoke {
                target: InvokeTarget::Method(cm),
                args,
                ..
            } = inst.op
            {
                if runtime.is(cm, RuntimeRole::TraceEventStart) {
                    if let Some(&kv) = ref_ir.operands_of(args).first() {
                        if let Some(k) = const_i32_of(kv) {
                            trace_key.get_or_insert(k);
                        }
                    }
                }
            }
            continue;
        }
        if del_blocks.contains(&inst.block) {
            continue;
        }
        match role {
            ComposeRole::RememberParam { slot } => {
                let j = slot % 10;
                let expected_mask = 7i32.wrapping_shl(3 * j + 1);
                let mask_ok = match inst.op {
                    Op::Binary {
                        op: dexrs_ir::BinOp::And,
                        lhs,
                        rhs,
                        ..
                    } => {
                        const_i32_of(lhs) == Some(expected_mask)
                            || const_i32_of(rhs) == Some(expected_mask)
                    }
                    _ => false,
                };
                if !mask_ok {
                    return OrigOutcome::Rejected(Rejection {
                        kind: "compose-remember-param-mask".into(),
                        original: format!("b{}@{:04x}:slot={slot}", inst.block.0, inst.at.0).into(),
                        printed: format!("slot={slot}").into(),
                        coroutine_check: None,
                    });
                }
                if let Some(kd) = method_ast.kotlin.as_deref() {
                    let param_idx = if has_ext_recv {
                        (slot as usize).checked_sub(1)
                    } else {
                        Some(slot as usize)
                    };
                    if let Some(pi) = param_idx {
                        if kd.params.get(pi).is_some_and(|p| p.default.is_some()) {
                            return OrigOutcome::Rejected(Rejection {
                                kind: "compose-remember-defaulted-param".into(),
                                original: format!("slot={slot}").into(),
                                printed: format!("slot={slot}").into(),
                                coroutine_check: None,
                            });
                        }
                    }
                }
            }
            ComposeRole::StartRestartGroup => {
                if let Op::Invoke { args, .. } = inst.op {
                    if let Some(&kv) = ref_ir.operands_of(args).get(1) {
                        if let Some(k) = const_i32_of(kv) {
                            restart_key.get_or_insert(k);
                        }
                    }
                }
            }
            ComposeRole::TraceEventStart => {
                if let Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    args,
                    ..
                } = inst.op
                {
                    if runtime.is(cm, RuntimeRole::TraceEventStart) {
                        if let Some(&kv) = ref_ir.operands_of(args).first() {
                            if let Some(k) = const_i32_of(kv) {
                                trace_key.get_or_insert(k);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for inst in &ref_ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(cm),
            args,
            ..
        } = inst.op
        {
            if runtime.is(cm, RuntimeRole::TraceEventStart) {
                if let Some(&kv) = ref_ir.operands_of(args).first() {
                    if let Some(k) = const_i32_of(kv) {
                        trace_key.get_or_insert(k);
                    }
                }
            }
        }
    }
    if let (Some(rk), Some(tk)) = (restart_key, trace_key) {
        if rk != tk {
            return OrigOutcome::Rejected(Rejection {
                kind: "compose-restart-trace-key-mismatch".into(),
                original: format!("restart={rk}").into(),
                printed: format!("trace={tk}").into(),
                coroutine_check: None,
            });
        }
    }

    // Check 4: Pairing — `StartReplaceGroup` / `EndReplaceGroup` (and `StartMovableGroup` /
    // `EndMovableGroup`) must be balanced on every surviving path to `Return`!
    {
        let mut depth_at: BTreeMap<BlockId, i32> = BTreeMap::new();
        let mut work: VecDeque<(BlockId, i32)> = VecDeque::new();
        depth_at.insert(ref_ir.entry, 0);
        work.push_back((ref_ir.entry, 0));
        while let Some((bid, mut depth)) = work.pop_front() {
            if fuel.consume(1).is_err() {
                return OrigOutcome::Budget;
            }
            let Some(blk) = ref_ir.block(bid) else {
                continue;
            };
            for &iid in &blk.insts {
                if let Some(&role) = del_insts.get(&iid) {
                    match role {
                        ComposeRole::StartReplaceGroup | ComposeRole::StartMovableGroup => {
                            depth += 1;
                        }
                        ComposeRole::EndReplaceGroup | ComposeRole::EndMovableGroup => {
                            depth -= 1;
                            if depth < 0 {
                                return OrigOutcome::Rejected(Rejection {
                                    kind: "compose-unpaired-group".into(),
                                    original: format!("b{}", bid.0).into(),
                                    printed: format!("b{}", bid.0).into(),
                                    coroutine_check: None,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
            if matches!(blk.term, Terminator::Return(_)) && depth != 0 {
                return OrigOutcome::Rejected(Rejection {
                    kind: "compose-unpaired-group".into(),
                    original: format!("b{}:depth={depth}", bid.0).into(),
                    printed: format!("b{}", bid.0).into(),
                    coroutine_check: None,
                });
            }
            let mut succs: Vec<BlockId> = Vec::new();
            match blk.term {
                Terminator::Goto(t) => {
                    if !del_edges.contains(&(bid, EdgeKind::Jump))
                        && !del_edges.contains(&(bid, EdgeKind::Fallthrough))
                    {
                        succs.push(t);
                    }
                }
                Terminator::If { then_, else_, .. } => {
                    if !del_edges.contains(&(bid, EdgeKind::IfTrue)) {
                        succs.push(then_);
                    }
                    if !del_edges.contains(&(bid, EdgeKind::IfFalse)) {
                        succs.push(else_);
                    }
                }
                Terminator::Switch { table, default, .. } => {
                    if let Some(st) = ref_ir.switch_table(table) {
                        for c in &st.cases {
                            if !del_edges.contains(&(bid, EdgeKind::Switch(c.key))) {
                                succs.push(c.target);
                            }
                        }
                        if !del_edges.contains(&(bid, EdgeKind::SwitchDefault)) {
                            succs.push(default);
                        }
                    }
                }
                Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
            }
            for s in succs {
                if del_blocks.contains(&s) {
                    continue;
                }
                match depth_at.get(&s) {
                    Some(&prev) if prev != depth => {
                        return OrigOutcome::Rejected(Rejection {
                            kind: "compose-unpaired-group".into(),
                            original: format!("b{}:depth={prev}!={depth}", s.0).into(),
                            printed: format!("b{}", s.0).into(),
                            coroutine_check: None,
                        });
                    }
                    Some(_) => {}
                    None => {
                        depth_at.insert(s, depth);
                        work.push_back((s, depth));
                    }
                }
            }
        }
    }

    // Check 5b: Restart lambda argument order matches composable's original parameter order.
    for tail in &elision.restart {
        if let Some(impl_mid) = tail.implementation {
            if !verify_restart_arg_order(program, reference, tail.class, impl_mid, ref_ir.method) {
                return OrigOutcome::Rejected(Rejection {
                    kind: "compose-restart-arg-order".into(),
                    original: format!("m{}", impl_mid.0).into(),
                    printed: format!("m{}", ref_ir.method.0).into(),
                    coroutine_check: None,
                });
            }
        }
    }

    // Check 6: Every singleton holder getter referenced by this method is called at most once in `unit`.
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let bid = BlockId(bi as u32);
        if del_blocks.contains(&bid) {
            continue;
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) {
                continue;
            }
            if let Some(inst) = ref_ir.inst(iid) {
                if let Op::Invoke {
                    target: InvokeTarget::Method(cm),
                    ..
                } = inst.op
                {
                    if kp.facts().holder_of_getter(cm).is_some()
                        && count_method_call_sites_in_program(
                            program,
                            unit,
                            stage_added_refs,
                            reference,
                            cm,
                        ) > 1
                    {
                        return OrigOutcome::Rejected(Rejection {
                            kind: "compose-singleton-multi-site".into(),
                            original: format!("m{}", cm.0).into(),
                            printed: format!("b{}", bid.0).into(),
                            coroutine_check: None,
                        });
                    }
                }
            }
        }
    }

    // Rebuild pruned Compose reference IR, replacing Composer/changed args with `COMPOSE`,
    // `RememberKey`/`RememberParam` with `RememberKeys`, `StartMovableGroup` with `MovableKeys`,
    // and composable-lambda factory / singleton-holder getter calls with `ComposableLambda`.
    match rebuild_pruned_compose_ir(
        program,
        kp,
        unit,
        ref_ir,
        &del_edges,
        &del_blocks,
        &del_insts,
        &del_vals,
        &composer_param_vals,
        fuel,
    ) {
        Ok(ir) => OrigOutcome::Ok(Box::new(ir)),
        Err(true) => OrigOutcome::Budget,
        Err(false) => OrigOutcome::Rejected(Rejection {
            kind: "compose-rebuild".into(),
            original: "entry".into(),
            printed: "entry".into(),
            coroutine_check: None,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild_pruned_compose_ir(
    program: &Program<'_>,
    kp: &KotlinProgram,
    _unit: &UnitAst,
    ref_ir: &MethodIr,
    del_edges: &HashSet<(BlockId, EdgeKind)>,
    del_blocks: &BTreeSet<BlockId>,
    del_insts: &BTreeMap<InstId, ComposeRole>,
    del_vals: &BTreeSet<ValueId>,
    composer_param_vals: &BTreeSet<ValueId>,
    fuel: &mut Fuel,
) -> Result<MethodIr, bool> {
    let mut b = IrBuilder::new(ref_ir.method, ref_ir.meta.clone());
    let mut block_map: BTreeMap<BlockId, BlockId> = BTreeMap::new();
    let mut val_map: BTreeMap<ValueId, ValueId> = BTreeMap::new();
    let mut entry_b = BlockId(0);

    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let old = BlockId(bi as u32);
        if del_blocks.contains(&old) {
            continue;
        }
        let nb = b.new_block(blk.start);
        if old == ref_ir.entry {
            b.set_entry(nb);
            entry_b = nb;
        }
        block_map.insert(old, nb);
    }

    for &p in &ref_ir.params {
        let hint = ref_ir.value(p).map_or(TypeHint::Unknown, |v| v.hint);
        let np = b.new_param(hint);
        val_map.insert(p, np);
    }

    let obj_ty = program.object_type();
    let compose_marker_em = b.add_extern(ExternMethod {
        class: obj_ty,
        name: PSEUDO_COMPOSE_MARKER.into(),
        descriptor: "()Ljava/lang/Object;".into(),
    });
    let remember_keys_em = b.add_extern(ExternMethod {
        class: obj_ty,
        name: PSEUDO_REMEMBER_KEYS.into(),
        descriptor: "()V".into(),
    });
    let movable_keys_em = b.add_extern(ExternMethod {
        class: obj_ty,
        name: PSEUDO_MOVABLE_KEYS.into(),
        descriptor: "()V".into(),
    });
    let comp_lambda_em = b.add_extern(ExternMethod {
        class: obj_ty,
        name: PSEUDO_COMPOSABLE_LAMBDA.into(),
        descriptor: "()Ljava/lang/Object;".into(),
    });

    // Emit `COMPOSE = composeMarker()` at entry of `entry`.
    let compose_val = b.new_value(TypeHint::Ref);
    let empty_ops = b.operands(&[]);
    b.push_inst(
        entry_b,
        Op::Invoke {
            dst: Some(compose_val),
            kind: InvokeKind::Static,
            target: InvokeTarget::Extern(compose_marker_em),
            args: empty_ops,
        },
        dexrs_model::CodeUnit(0),
    );

    let runtime = kp.runtime();
    let facts = kp.facts();
    let symbols = program.symbols();
    let composers_set: BTreeSet<TypeId> =
        runtime.types(RuntimeRole::Composer).into_iter().collect();

    // Pre-scan for `RememberComposableLambda` / `ComposableLambda` / `ComposableLambdaInstance`
    // calls wrapping a `new BlockClass(captures...)` BEFORE `val_map` pre-allocation so skipped
    // `NewInstance` instructions do not leave orphan `ValueId`s in `IrBuilder`!
    let mut skip_factory_alloc: BTreeSet<InstId> = BTreeSet::new();
    let mut factory_fold: BTreeMap<InstId, (TypeId, Vec<ValueId>)> = BTreeMap::new();
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let old_b = BlockId(bi as u32);
        if del_blocks.contains(&old_b) {
            continue;
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) {
                continue;
            }
            let Some(inst) = ref_ir.inst(iid) else {
                continue;
            };
            let Op::Invoke {
                target: InvokeTarget::Method(cm),
                args,
                ..
            } = inst.op
            else {
                continue;
            };
            let block_arg_idx = if runtime.is(cm, RuntimeRole::RememberComposableLambda)
                || runtime.is(cm, RuntimeRole::ComposableLambdaInstance)
            {
                Some(2usize)
            } else if runtime.is(cm, RuntimeRole::ComposableLambda) {
                Some(3usize)
            } else {
                None
            };
            let Some(bidx) = block_arg_idx else {
                continue;
            };
            let Some(&block_v) = ref_ir.operands_of(args).get(bidx) else {
                continue;
            };
            let Some(new_iid) = ref_ir.value(block_v).and_then(|v| v.def.inst()) else {
                continue;
            };
            let Some(Op::NewInstance { ty: block_ty, .. }) = ref_ir.inst(new_iid).map(|i| i.op)
            else {
                continue;
            };
            let init_hit = blk.insts.iter().copied().find_map(|cand_iid| {
                let cinst = ref_ir.inst(cand_iid)?;
                if let Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(im),
                    args: iargs,
                } = cinst.op
                {
                    let ops = ref_ir.operands_of(iargs);
                    if ops.first() == Some(&block_v)
                        && symbols.get_method(im).is_some_and(|ms| {
                            ms.class == block_ty && symbols.get_string(ms.name) == Some("<init>")
                        })
                    {
                        return Some((cand_iid, ops.get(1..).unwrap_or_default().to_vec()));
                    }
                }
                None
            });
            if let Some((init_iid, captures)) = init_hit {
                skip_factory_alloc.insert(new_iid);
                skip_factory_alloc.insert(init_iid);
                factory_fold.insert(iid, (block_ty, captures));
            }
        }
    }

    // Pre-allocate values for all remaining non-deleted instructions.
    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        let old_b = BlockId(bi as u32);
        if del_blocks.contains(&old_b) {
            continue;
        }
        for &iid in &blk.insts {
            if del_insts.contains_key(&iid) || skip_factory_alloc.contains(&iid) {
                continue;
            }
            if let Some(inst) = ref_ir.inst(iid) {
                if let Some(d) = inst.op.dst() {
                    let hint = ref_ir.value(d).map_or(TypeHint::Unknown, |v| v.hint);
                    val_map.insert(d, b.new_value(hint));
                }
            }
        }
    }

    // Any reference to a deleted scaffolding value (Composer / `$changed` / boxed mask) maps to
    // `compose_val`!
    for &dv in del_vals {
        val_map.entry(dv).or_insert(compose_val);
    }
    for &cv in composer_param_vals {
        val_map.insert(cv, compose_val);
    }

    let mut em_map = BTreeMap::new();
    let mut ef_map = BTreeMap::new();
    let mut tx_map = BTreeMap::new();
    let mut ad_map = BTreeMap::new();

    for (bi, blk) in ref_ir.blocks.iter().enumerate() {
        if fuel.consume(1).is_err() {
            return Err(true);
        }
        let old_b = BlockId(bi as u32);
        let Some(&new_b) = block_map.get(&old_b) else {
            continue;
        };

        let mut live_preds: Vec<usize> = Vec::new();
        for (pi, pred) in blk.preds.iter().enumerate() {
            if !del_blocks.contains(&pred.block) && !del_edges.contains(&(pred.block, pred.edge)) {
                live_preds.push(pi);
            }
        }

        for &iid in &blk.insts {
            if skip_factory_alloc.contains(&iid) {
                continue;
            }
            let Some(inst) = ref_ir.inst(iid) else {
                continue;
            };
            if let Some((block_ty, captures)) = factory_fold.get(&iid) {
                let cls_v = b.new_value(TypeHint::Ref);
                b.push_inst(
                    new_b,
                    Op::Const {
                        dst: cls_v,
                        value: ConstValue::Class(*block_ty),
                    },
                    inst.at,
                );
                let mut pseudo_args = vec![cls_v];
                for &cv in captures {
                    let mapped = val_map.get(&cv).copied().ok_or(false)?;
                    pseudo_args.push(mapped);
                }
                let r = b.operands(&pseudo_args);
                let nd = inst.op.dst().and_then(|d| val_map.get(&d).copied());
                b.push_inst(
                    new_b,
                    Op::Invoke {
                        dst: nd,
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Extern(comp_lambda_em),
                        args: r,
                    },
                    inst.at,
                );
                continue;
            }
            if let Some(&role) = del_insts.get(&iid) {
                match role {
                    ComposeRole::RememberKey => {
                        // `composer.changed(k)` -> emit `RememberKeys(k)` (operand 1).
                        if let Op::Invoke { args, .. } = inst.op {
                            if let Some(&k) = ref_ir.operands_of(args).get(1) {
                                if let Some(&nk) = val_map.get(&k) {
                                    let r = b.operands(&[nk]);
                                    b.push_inst(
                                        new_b,
                                        Op::Invoke {
                                            dst: None,
                                            kind: InvokeKind::Static,
                                            target: InvokeTarget::Extern(remember_keys_em),
                                            args: r,
                                        },
                                        inst.at,
                                    );
                                }
                            }
                        }
                    }
                    ComposeRole::RememberParam { slot } => {
                        let offset = usize::from(
                            program
                                .method_def(ref_ir.method)
                                .and_then(|(c, i)| c.methods.get(i))
                                .is_some_and(|d| !d.access.is_static()),
                        );
                        if let Some(&pv) = ref_ir.params.get(offset + slot as usize) {
                            if let Some(&npv) = val_map.get(&pv) {
                                let r = b.operands(&[npv]);
                                b.push_inst(
                                    new_b,
                                    Op::Invoke {
                                        dst: None,
                                        kind: InvokeKind::Static,
                                        target: InvokeTarget::Extern(remember_keys_em),
                                        args: r,
                                    },
                                    inst.at,
                                );
                            }
                        }
                    }
                    ComposeRole::StartMovableGroup => {
                        if let Op::Invoke { args, .. } = inst.op {
                            if let Some(&key_v) = ref_ir.operands_of(args).get(2) {
                                let mut keys = Vec::new();
                                collect_join_keys(ref_ir, key_v, runtime, &mut keys, 0);
                                let mapped: Vec<ValueId> = keys
                                    .into_iter()
                                    .filter_map(|k| val_map.get(&k).copied())
                                    .collect();
                                let r = b.operands(&mapped);
                                b.push_inst(
                                    new_b,
                                    Op::Invoke {
                                        dst: None,
                                        kind: InvokeKind::Static,
                                        target: InvokeTarget::Extern(movable_keys_em),
                                        args: r,
                                    },
                                    inst.at,
                                );
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }

            // Check for composable-lambda factory or singleton-holder getter calls (§6.3).
            if let Op::Invoke {
                dst,
                target: InvokeTarget::Method(mid),
                ..
            } = inst.op
            {
                if let Some(holder_cid) = facts.holder_of_getter(mid) {
                    if let Some(holder) = facts.singleton_holders().get(&holder_cid) {
                        if let Some(entry) = holder.getters.iter().find(|e| e.getter == mid) {
                            if let Some(block_cls) = program.get_class_by_id(entry.block_class) {
                                let cls_v = b.new_value(TypeHint::Ref);
                                b.push_inst(
                                    new_b,
                                    Op::Const {
                                        dst: cls_v,
                                        value: ConstValue::Class(block_cls.ty),
                                    },
                                    inst.at,
                                );
                                let r = b.operands(&[cls_v]);
                                let nd = dst.and_then(|d| val_map.get(&d).copied());
                                b.push_inst(
                                    new_b,
                                    Op::Invoke {
                                        dst: nd,
                                        kind: InvokeKind::Static,
                                        target: InvokeTarget::Extern(comp_lambda_em),
                                        args: r,
                                    },
                                    inst.at,
                                );
                                continue;
                            }
                        }
                    }
                }
            }

            // Replace Composer + `$changed` bitmask arg(s) on calls to composable methods or
            // composable lambdas (`FunctionN.invoke(..., Composer, int)`), leaving trailing
            // `$default` bitmask intact (§6.3)!
            if let Op::Invoke {
                dst,
                kind,
                target: InvokeTarget::Method(cm),
                args,
            } = inst.op
            {
                let old_args = ref_ir.operands_of(args);
                let comp_arg_pos = old_args
                    .iter()
                    .position(|a| val_map.get(a).copied() == Some(compose_val));
                let is_composable_call = comp_arg_pos.is_some()
                    && (facts.is_composable(cm)
                        || symbols.get_method(cm).is_some_and(|ms| {
                            symbols.get_proto(ms.proto).is_some_and(|pr| {
                                pr.params.iter().any(|t| composers_set.contains(t))
                            }) || ((symbols
                                .type_desc(ms.class)
                                .starts_with("Lkotlin/jvm/functions/Function")
                                && symbols.get_string(ms.name) == Some("invoke"))
                                || kp.runtime().role_of_type(ms.class)
                                    == Some(RuntimeRole::FunctionFamily))
                        }));
                if let (true, Some(cpos)) = (is_composable_call, comp_arg_pos) {
                    let n_changed = cpos.saturating_sub(1) / 10 + 1;
                    let trailing = old_args.len().saturating_sub(cpos);
                    let changed_slots = n_changed.min(trailing.saturating_sub(1));
                    let mut new_args = Vec::with_capacity(old_args.len());
                    for (ai, &oa) in old_args.iter().enumerate() {
                        if ai >= cpos && ai <= cpos + changed_slots {
                            new_args.push(compose_val);
                        } else {
                            new_args.push(val_map.get(&oa).copied().ok_or(false)?);
                        }
                    }
                    let nr = b.operands(&new_args);
                    let nd = dst
                        .map(|d| val_map.get(&d).copied().ok_or(false))
                        .transpose()?;
                    b.push_inst(
                        new_b,
                        Op::Invoke {
                            dst: nd,
                            kind,
                            target: InvokeTarget::Method(cm),
                            args: nr,
                        },
                        inst.at,
                    );
                    continue;
                }
            }

            let new_op = remap_op(
                ref_ir,
                &inst.op,
                &val_map,
                &live_preds,
                &mut b,
                &mut em_map,
                &mut ef_map,
                &mut tx_map,
                &mut ad_map,
            )?;
            b.push_inst(new_b, new_op, inst.at);
        }

        for c in &blk.catches {
            if !del_edges.contains(&(old_b, EdgeKind::Catch(c.ty))) {
                if let Some(&nh) = block_map.get(&c.handler) {
                    b.add_catch(new_b, c.ty, nh);
                }
            }
        }

        // Reduce scaffolding `If`/`Switch` whose tested value is in `del_vals` if one edge survives.
        let new_term = remap_term(
            ref_ir, old_b, &blk.term, del_edges, &block_map, &val_map, &mut b,
        )?;
        b.set_term(new_b, new_term, blk.term_at);
    }

    b.finish().map_err(|_| false)
}

fn collect_join_keys(
    ir: &MethodIr,
    v: ValueId,
    runtime: &dexrs_kotlin::RuntimeMap,
    out: &mut Vec<ValueId>,
    depth: usize,
) {
    if depth > 32 {
        out.push(v);
        return;
    }
    if let Some(val) = ir.value(v) {
        if let Def::Inst(iid) = val.def {
            if let Some(inst) = ir.inst(iid) {
                if let Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                } = inst.op
                {
                    if runtime.is(m, RuntimeRole::JoinKey) {
                        let ops = ir.operands_of(args);
                        if let (Some(&l), Some(&r)) = (ops.get(1), ops.get(2)) {
                            collect_join_keys(ir, l, runtime, out, depth + 1);
                            collect_join_keys(ir, r, runtime, out, depth + 1);
                            return;
                        }
                    }
                }
            }
        }
    }
    out.push(v);
}

/// §6.3 Check 5b: Verifies that a restart lambda's implementation calls `target_mid` passing
/// captured user parameters in the same order that `<init>` stored them into captured fields.
fn verify_restart_arg_order(
    program: &Program<'_>,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    restart_cid: ClassId,
    impl_mid: MethodId,
    target_mid: MethodId,
) -> bool {
    let Some(impl_ir) = (reference)(impl_mid) else {
        return true;
    };
    let symbols = program.symbols();
    // Case A: D8 `ExternalSyntheticLambda` static helper `M$lambda$N(p0, p1, ..., changed, composer, int)`
    // calling `target_mid(p0, p1, ..., composer, updateChangedFlags(changed))`: verify parameter order!
    let impl_is_static = program
        .method_def(impl_mid)
        .and_then(|(c, i)| c.methods.get(i))
        .is_some_and(|d| d.access.is_static());
    if impl_is_static {
        for inst in &impl_ir.insts {
            if let Op::Invoke {
                target: InvokeTarget::Method(cm),
                args,
                ..
            } = inst.op
            {
                if cm == target_mid {
                    let mut prev_pi: Option<usize> = None;
                    for &a in impl_ir.operands_of(args) {
                        if let Some(pi) = impl_ir.params.iter().position(|&p| p == a) {
                            if let Some(prev) = prev_pi {
                                if pi <= prev {
                                    return false;
                                }
                            }
                            prev_pi = Some(pi);
                        }
                    }
                    return true;
                }
            }
        }
    }
    let Some(rcls) = program.get_class_by_id(restart_cid) else {
        return true;
    };
    let Some(ctor) = rcls.methods.iter().find(|m| {
        symbols
            .get_method(m.id)
            .and_then(|ms| symbols.get_string(ms.name))
            == Some("<init>")
    }) else {
        return true;
    };
    let Some(ctor_ir) = (reference)(ctor.id) else {
        return true;
    };
    // Map each captured field `fid` -> 1-based constructor parameter index that stored into it.
    let mut field_param_idx: BTreeMap<FieldId, usize> = BTreeMap::new();
    for inst in &ctor_ir.insts {
        if let Op::InstancePut {
            obj, field, value, ..
        } = inst.op
        {
            if ctor_ir.params.first() == Some(&obj) {
                if let Some(pi) = ctor_ir.params.iter().position(|&p| p == value) {
                    if pi > 0 {
                        field_param_idx.insert(field, pi);
                    }
                }
            }
        }
    }
    if field_param_idx.len() < 2 {
        return true;
    }
    // Map each `InstanceGet` in `impl_ir` -> its field's constructor param index.
    let mut val_param_idx: BTreeMap<ValueId, usize> = BTreeMap::new();
    for inst in &impl_ir.insts {
        if let Op::InstanceGet { dst, field, .. } = inst.op {
            if let Some(&pi) = field_param_idx.get(&field) {
                val_param_idx.insert(dst, pi);
            }
        }
    }
    // Find the call to `target_mid` (or its SAM bridge `M$lambda$N` receiving >=2 captured fields)
    // in `impl_ir` and verify its captured user arguments appear in strictly increasing
    // constructor-parameter order.
    for inst in &impl_ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(cm),
            args,
            ..
        } = inst.op
        {
            let ops = impl_ir.operands_of(args);
            let cap_count = ops.iter().filter(|a| val_param_idx.contains_key(a)).count();
            if cm == target_mid || cap_count >= 2 {
                let mut prev_pi = 0usize;
                for &a in ops {
                    if let Some(&pi) = val_param_idx.get(&a) {
                        if pi <= prev_pi {
                            return false;
                        }
                        prev_pi = pi;
                    }
                }
                return true;
            }
        }
    }
    true
}

/// Returns the first method other than `self_method` in `program` whose reference IR reads `fid`.
///
/// Only reached when a deleted `LabelStore`/`SpillStore` targets a field outside any continuation
/// Finds any method other than `self_method` that reads `fid` in `reference` IR.
///
/// Uses O(1) `program.field_reads(fid)` + `unit.classes` + `stage_added_refs` when complete
/// xrefs are built, falling back to a full `program.classes()` scan only when xrefs are absent
/// or truncated.
fn find_other_field_reader(
    program: &Program<'_>,
    unit: Option<&UnitAst>,
    stage_added_refs: Option<&DeclRefs>,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    self_method: MethodId,
    fid: FieldId,
) -> Option<MethodId> {
    let ir_reads_field = |mid: MethodId| -> bool {
        let Some(other_ir) = (reference)(mid) else {
            return false;
        };
        other_ir.insts.iter().any(|inst| {
            matches!(
                inst.op,
                Op::InstanceGet { field, .. }
                    | Op::StaticGet {
                        field: dexrs_ir::FieldTarget::Field(field),
                        ..
                    } if field == fid
            )
        })
    };

    let xrefs_complete = program.has_xrefs() && !program.xref_stats().is_some_and(|s| s.truncated);
    if xrefs_complete {
        let mut candidates: BTreeSet<(usize, usize, MethodId)> = BTreeSet::new();
        for site in program.field_reads(fid) {
            if site.method != self_method {
                if let Some((c, idx)) = program.method_def(site.method) {
                    candidates.insert((c.id.index(), idx, site.method));
                }
            }
        }
        if let Some(u) = unit {
            for cls in &u.classes {
                for mem in &cls.members {
                    if let dexrs_ast::MemberAst::Method(m) = mem {
                        if m.id != self_method {
                            if let Some((c, idx)) = program.method_def(m.id) {
                                candidates.insert((c.id.index(), idx, m.id));
                            }
                        }
                    }
                }
            }
        }
        if let Some(added) = stage_added_refs {
            for &cid in added.of(RefKey::Field(fid)) {
                if let Some(c) = program.get_class_by_id(cid) {
                    for (idx, m) in c.methods.iter().enumerate() {
                        if m.id != self_method {
                            candidates.insert((c.id.index(), idx, m.id));
                        }
                    }
                }
            }
        }
        for (_, _, mid) in candidates {
            if ir_reads_field(mid) {
                return Some(mid);
            }
        }
        return None;
    }

    for c in program.classes() {
        for m in &c.methods {
            if m.id == self_method {
                continue;
            }
            if ir_reads_field(m.id) {
                return Some(m.id);
            }
        }
    }
    None
}

/// Counts total call sites of `callee` across all methods with code in `program` (capped at `2`
/// since callers only check `> 1`).
///
/// When complete xrefs are built, checks `program.xrefs_to_method(callee)` + `unit.classes` +
/// `stage_added_refs` (`RefKey::Method(callee)`) in O(|callers|) time, falling back to a full
/// `program.classes()` scan only when xrefs are absent or truncated.
fn count_method_call_sites_in_program(
    program: &Program<'_>,
    unit: &UnitAst,
    stage_added_refs: Option<&DeclRefs>,
    reference: &(dyn Fn(MethodId) -> Option<MethodIr> + Sync),
    callee: MethodId,
) -> usize {
    let count_in_method = |mid: MethodId, count: &mut usize| -> bool {
        if let Some(ir) = (reference)(mid) {
            for inst in &ir.insts {
                if matches!(
                    inst.op,
                    Op::Invoke {
                        target: InvokeTarget::Method(cm),
                        ..
                    } if cm == callee
                ) {
                    *count += 1;
                    if *count > 1 {
                        return true;
                    }
                }
            }
        }
        false
    };

    let mut count = 0usize;
    let mut seen = HashSet::new();
    let xrefs_complete = program.has_xrefs() && !program.xref_stats().is_some_and(|s| s.truncated);
    if xrefs_complete {
        for site in program.xrefs_to_method(callee) {
            if !seen.insert(site.method) {
                continue;
            }
            if program
                .method_def(site.method)
                .and_then(|(c, i)| c.methods.get(i))
                .is_none_or(|m| m.code.is_none())
            {
                continue;
            }
            if count_in_method(site.method, &mut count) {
                return count;
            }
        }
        for cls in &unit.classes {
            for mem in &cls.members {
                let dexrs_ast::MemberAst::Method(m) = mem else {
                    continue;
                };
                if !seen.insert(m.id) {
                    continue;
                }
                if program
                    .method_def(m.id)
                    .and_then(|(c, i)| c.methods.get(i))
                    .is_none_or(|md| md.code.is_none())
                {
                    continue;
                }
                if count_in_method(m.id, &mut count) {
                    return count;
                }
            }
        }
        if let Some(added) = stage_added_refs {
            for &cid in added.of(RefKey::Method(callee)) {
                if let Some(c) = program.get_class_by_id(cid) {
                    for m in &c.methods {
                        if m.code.is_none() || !seen.insert(m.id) {
                            continue;
                        }
                        if count_in_method(m.id, &mut count) {
                            return count;
                        }
                    }
                }
            }
        }
        return count;
    }

    for cls in program.classes() {
        for m in &cls.methods {
            if m.code.is_none() || !seen.insert(m.id) {
                continue;
            }
            if count_in_method(m.id, &mut count) {
                return count;
            }
        }
    }
    count
}

/// §6.3 Check 5: verifies a hidden `ComposeRestart` class/method belongs to a recorded restart tail
/// of an elided composable in `unit`.
pub(crate) fn verify_compose_restart(
    unit: &UnitAst,
    class_id: ClassId,
    method_id: MethodId,
) -> bool {
    for c in &unit.classes {
        for mem in &c.members {
            let dexrs_ast::MemberAst::Method(m) = mem else {
                continue;
            };
            if let Some(el) = &m.compose {
                for tail in &el.restart {
                    if tail.class == class_id || tail.implementation == Some(method_id) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// §6.3 Check 6: verifies a hidden `ComposeSingletons` holder class matches the plan's
/// `SingletonHolder` facts.
pub(crate) fn verify_compose_singletons(kp: &KotlinProgram, class_id: ClassId) -> bool {
    kp.facts().is_singleton_holder(class_id)
}

/// Helper: checks whether method `mid` on `class_ty` is a `SuspendLambda`'s `invokeSuspend`
/// (including R8-renamed `invokeSuspend` methods matching `(Ljava/lang/Object;)Ljava/lang/Object;`
/// on a recognized `SuspendLambda` / `RestrictedSuspendLambda` machine class, excluding
/// implemented interface methods such as `Function1.invoke` and matching `BaseContinuationImpl`'s
/// `invokeSuspend` name when present in the hierarchy).
fn is_suspend_lambda_method_id(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    mid: MethodId,
) -> bool {
    let symbols = program.symbols();
    let Some(ms) = symbols.get_method(mid) else {
        return false;
    };
    let Some(m_name) = symbols.get_string(ms.name) else {
        return false;
    };
    if m_name == "invokeSuspend"
        && kp
            .runtime()
            .machine_bases()
            .iter()
            .any(|&base| program.is_subtype(class_ty, base) == dexrs_model::Subtype::Yes)
    {
        return true;
    }
    let Some(cid) = program.class_id(class_ty) else {
        return false;
    };
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    if !kp
        .facts()
        .machine(cid)
        .is_some_and(|mc| mc.kind.is_suspend_lambda())
    {
        return false;
    }
    let obj = program.object_type();
    let non_static_concrete = program
        .method_def(mid)
        .and_then(|(cd, i)| cd.methods.get(i))
        .is_some_and(|md| {
            !md.access.is_static() && !md.access.is_abstract() && !md.access.is_bridge()
        });
    let is_unary_obj = symbols
        .get_proto(ms.proto)
        .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj);
    if !non_static_concrete || !is_unary_obj {
        return false;
    }

    // Exclude methods whose name matches any implemented interface's `(Object)Object` method
    // (e.g. `Function1.invoke` or its R8-renamed equivalent), matching `find_invoke_suspend`.
    let mut iface_unary_names: BTreeSet<&str> = BTreeSet::new();
    let mut iface_seen: BTreeSet<TypeId> = BTreeSet::new();
    let mut iface_q: VecDeque<TypeId> = def.interfaces.iter().copied().collect();
    while let Some(iface_ty) = iface_q.pop_front() {
        if iface_seen.len() >= 16 || !iface_seen.insert(iface_ty) {
            continue;
        }
        if let Some(ic) = program.class(iface_ty) {
            for im in &ic.methods {
                if !im.access.is_static() {
                    if let Some(ims) = symbols.get_method(im.id) {
                        if symbols
                            .get_proto(ims.proto)
                            .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj)
                        {
                            if let Some(iname) = symbols.get_string(ims.name) {
                                iface_unary_names.insert(iname);
                            }
                        }
                    }
                }
            }
            for &sup_i in ic.interfaces.iter() {
                iface_q.push_back(sup_i);
            }
        } else if symbols
            .type_desc(iface_ty)
            .starts_with("Lkotlin/jvm/functions/Function")
        {
            iface_unary_names.insert("invoke");
        }
    }
    if iface_unary_names.contains(m_name) {
        return false;
    }

    // Match the base `BaseContinuationImpl.invokeSuspend` method name when present in the
    // superclass hierarchy (supporting both abstract and R8-concrete-non-final `invokeSuspend`).
    let base_cont_roots: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::BaseContinuationImpl)
        .into_iter()
        .collect();
    let mut base_invoke_names: BTreeSet<&str> = BTreeSet::new();
    let mut cur_sup = def.superclass;
    for _ in 0..16 {
        let Some(sup_ty) = cur_sup else {
            break;
        };
        let Some(sup_def) = program.class(sup_ty) else {
            break;
        };
        if base_cont_roots.contains(&sup_ty) || kp.runtime().machine_bases().contains(&sup_ty) {
            let mut abstract_names = Vec::new();
            let mut overridable_names = Vec::new();
            for bm in &sup_def.methods {
                if bm.access.is_static() || bm.access.is_final() {
                    continue;
                }
                let Some(bms) = symbols.get_method(bm.id) else {
                    continue;
                };
                if !symbols
                    .get_proto(bms.proto)
                    .is_some_and(|p| p.params.as_ref() == [obj] && p.ret == obj)
                {
                    continue;
                }
                let Some(bname) = symbols.get_string(bms.name) else {
                    continue;
                };
                if iface_unary_names.contains(bname) {
                    continue;
                }
                if bm.access.is_abstract() {
                    abstract_names.push(bname);
                } else {
                    overridable_names.push(bname);
                }
            }
            if !abstract_names.is_empty() {
                base_invoke_names.extend(abstract_names);
            } else if base_cont_roots.contains(&sup_ty) {
                base_invoke_names.extend(overridable_names);
            }
        }
        cur_sup = sup_def.superclass;
    }
    if !base_invoke_names.is_empty() {
        return base_invoke_names.contains(m_name);
    }

    true
}

/// Helper: checks whether a `MethodAst` is a `SuspendLambda`'s `invokeSuspend`.
pub(crate) fn is_suspend_lambda_method(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ty: TypeId,
    m: &MethodAst,
) -> bool {
    is_suspend_lambda_method_id(program, kp, class_ty, m.id)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use dexrs_ir::{Cond, IrBuilder, TypeHint};
    use dexrs_model::{CodeUnit, Role};

    #[test]
    fn exit_test_accepts_safe_continuation_get_or_throw_and_rejects_non_suspend() {
        let path = dexrs_testkit::fixtures_dir().join("kotlin-coroutines.dex");
        let artifact = dexrs_container::Artifact::open(&path).expect("open");
        let entries = artifact.dex_entries().expect("entries");
        let fw = dexrs_decompile::embedded_framework().expect("framework");
        let mut program = Program::new();
        program.set_framework(&fw).expect("set_framework");
        for e in &entries {
            let dex = e.open().expect("dex");
            program
                .add_dex_with(&e.to_string(), dex, Role::Primary, e.is_art_loadable())
                .expect("add_dex");
        }
        program.finish().expect("finish");
        program.build_xrefs();

        let lift = |m: MethodId| {
            let mut f = Fuel::new(2_000_000);
            dexrs_lift::lift_method(&program, m, &mut f).ok()
        };
        let k_opts = dexrs_kotlin::KotlinOptions {
            libraries: dexrs_testkit::kotlin_fixture_classpath("coroutines").unwrap_or_default(),
            ..dexrs_kotlin::KotlinOptions::default()
        };
        let mut fuel = Fuel::new(k_opts.budgets.plan);
        let kp = dexrs_kotlin::plan(&program, &k_opts, &lift, &mut fuel);

        let get_susp = kp
            .runtime()
            .methods(RuntimeRole::GetCoroutineSuspended)
            .first()
            .copied()
            .expect("getCOROUTINE_SUSPENDED");
        let target_mid = program
            .classes()
            .flat_map(|c| c.methods.iter())
            .find(|m| {
                program
                    .symbols()
                    .method_descriptor(m.id)
                    .contains("CoroutinesKt;->twoSteps(")
            })
            .expect("twoSteps")
            .id;
        let orig_meta = lift(target_mid).expect("lift").meta;

        // 1. Positive path: `SafeContinuation` constructed in `ref_ir` with `CONT` (via
        //    `intercepted(CONT)` when present) and calling `getOrThrow()` MUST be accepted.
        let get_or_throw = program
            .symbols()
            .method_ids()
            .find(|&mid| kp.runtime().is_safe_continuation_get_or_throw(mid))
            .expect("SafeContinuation.getOrThrow must be interned in kotlin-coroutines.dex");
        let safe_cont_ty = kp
            .runtime()
            .safe_continuation()
            .expect("SafeContinuation type must resolve");
        let safe_cont_ctor = program
            .symbols()
            .method_ids()
            .find(|&mid| {
                let ms = program.symbols().method(mid);
                ms.class == safe_cont_ty && program.symbols().get_string(ms.name) == Some("<init>")
            })
            .expect("SafeContinuation.<init> must be interned in kotlin-coroutines.dex");
        let ctor_param_count = program
            .symbols()
            .get_proto(program.symbols().method(safe_cont_ctor).proto)
            .expect("ctor proto")
            .params
            .len();

        let checked = {
            let mut b = IrBuilder::new(target_mid, orig_meta.clone());
            let b0 = b.new_block(CodeUnit(0));
            let b_ret = b.new_block(CodeUnit(20));
            let b_ok = b.new_block(CodeUnit(30));
            b.set_entry(b0);
            let p_cont = b.new_param(TypeHint::Ref);
            let susp_v = b.new_value(TypeHint::Ref);
            let empty_ops = b.operands(&[]);
            let susp_iid = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(susp_v),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: empty_ops,
                },
                CodeUnit(0),
            );
            let sc_v = b.new_value(TypeHint::Ref);
            let _ = b.push_inst(
                b0,
                Op::NewInstance {
                    dst: sc_v,
                    ty: safe_cont_ty,
                },
                CodeUnit(2),
            );
            let cont_arg = if let Some(intercepted_mid) = kp.runtime().intercepted() {
                let ic_v = b.new_value(TypeHint::Ref);
                let ic_ops = b.operands(&[p_cont]);
                let _ = b.push_inst(
                    b0,
                    Op::Invoke {
                        dst: Some(ic_v),
                        kind: InvokeKind::Static,
                        target: InvokeTarget::Method(intercepted_mid),
                        args: ic_ops,
                    },
                    CodeUnit(4),
                );
                ic_v
            } else {
                p_cont
            };
            let mut ctor_arg_vals = vec![sc_v, cont_arg];
            while ctor_arg_vals.len() < 1 + ctor_param_count {
                ctor_arg_vals.push(susp_v);
            }
            let ctor_ops = b.operands(&ctor_arg_vals);
            let _ = b.push_inst(
                b0,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(safe_cont_ctor),
                    args: ctor_ops,
                },
                CodeUnit(6),
            );
            let res_v = b.new_value(TypeHint::Ref);
            let sc_ops = b.operands(&[sc_v]);
            let _ = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(res_v),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(get_or_throw),
                    args: sc_ops,
                },
                CodeUnit(10),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: res_v,
                    rhs: Some(susp_v),
                    then_: b_ret,
                    else_: b_ok,
                },
                Some(CodeUnit(14)),
            );
            b.set_term(b_ret, Terminator::Return(Some(res_v)), Some(CodeUnit(20)));
            b.set_term(b_ok, Terminator::Return(Some(res_v)), Some(CodeUnit(30)));
            let (ir, remap) = b.finish_with_remap().expect("finish");
            let inv = Inversion {
                deleted_blocks: vec![b_ret],
                deleted_edges: vec![(b0, EdgeKind::IfTrue)],
                deleted_insts: vec![(susp_iid, DeletedRole::Sentinel)],
                remap,
            };
            let mut vfuel = Fuel::new(1_000_000);
            let out = apply_coroutine_orig(
                &program, &kp, None, None, &lift, &ir, &inv, false, &mut vfuel,
            );
            match out {
                OrigOutcome::Ok(_) => true,
                OrigOutcome::Rejected(r) => panic!(
                    "SafeContinuation(CONT).getOrThrow() exit test must be accepted, got Rejected({}: {})",
                    r.kind, r.original
                ),
                OrigOutcome::Budget => panic!("unexpected Budget"),
            }
        };
        assert!(
            checked,
            "positive SafeContinuation.getOrThrow test must execute"
        );

        // 2. Negative path A: an unrelated `SafeContinuation` parameter (not constructed with
        //    `CONT`) MUST be rejected with `coroutine-exit-test`!
        {
            let mut b = IrBuilder::new(target_mid, orig_meta.clone());
            let b0 = b.new_block(CodeUnit(0));
            let b_ret = b.new_block(CodeUnit(10));
            let b_ok = b.new_block(CodeUnit(20));
            b.set_entry(b0);
            let p_sc = b.new_param(TypeHint::Ref);
            let _p_cont = b.new_param(TypeHint::Ref);
            let susp_v = b.new_value(TypeHint::Ref);
            let empty_ops = b.operands(&[]);
            let susp_iid = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(susp_v),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: empty_ops,
                },
                CodeUnit(0),
            );
            let res_v = b.new_value(TypeHint::Ref);
            let sc_ops = b.operands(&[p_sc]);
            let _ = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(res_v),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(get_or_throw),
                    args: sc_ops,
                },
                CodeUnit(4),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: res_v,
                    rhs: Some(susp_v),
                    then_: b_ret,
                    else_: b_ok,
                },
                Some(CodeUnit(8)),
            );
            b.set_term(b_ret, Terminator::Return(Some(res_v)), Some(CodeUnit(10)));
            b.set_term(b_ok, Terminator::Return(Some(res_v)), Some(CodeUnit(20)));
            let (ir, remap) = b.finish_with_remap().expect("finish");
            let inv = Inversion {
                deleted_blocks: vec![b_ret],
                deleted_edges: vec![(b0, EdgeKind::IfTrue)],
                deleted_insts: vec![(susp_iid, DeletedRole::Sentinel)],
                remap,
            };
            let mut vfuel = Fuel::new(1_000_000);
            let out = apply_coroutine_orig(
                &program, &kp, None, None, &lift, &ir, &inv, false, &mut vfuel,
            );
            match out {
                OrigOutcome::Rejected(r) => assert_eq!(
                    r.kind.as_ref(),
                    "coroutine-exit-test",
                    "unrelated SafeContinuation parameter must be rejected as coroutine-exit-test"
                ),
                OrigOutcome::Ok(_) => {
                    panic!("unrelated SafeContinuation parameter must be rejected")
                }
                OrigOutcome::Budget => panic!("unexpected Budget"),
            }
        }

        // 3. Negative path B: a non-suspend call tested against `COROUTINE_SUSPENDED` MUST be
        //    rejected with `coroutine-exit-test`!
        let non_suspend_mid = program
            .symbols()
            .method_ids()
            .find(|&mid| {
                let ms = program.symbols().method(mid);
                program.symbols().get_string(ms.name) == Some("toString")
                    && program
                        .symbols()
                        .get_proto(ms.proto)
                        .is_some_and(|p| p.params.is_empty())
            })
            .expect("toString() method ref in kotlin-coroutines.dex");
        {
            let mut b = IrBuilder::new(target_mid, orig_meta);
            let b0 = b.new_block(CodeUnit(0));
            let b_ret = b.new_block(CodeUnit(10));
            let b_ok = b.new_block(CodeUnit(20));
            b.set_entry(b0);
            let p_other = b.new_param(TypeHint::Ref);
            let _p_cont = b.new_param(TypeHint::Ref);
            let susp_v = b.new_value(TypeHint::Ref);
            let empty_ops = b.operands(&[]);
            let susp_iid = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(susp_v),
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(get_susp),
                    args: empty_ops,
                },
                CodeUnit(0),
            );
            let res_v = b.new_value(TypeHint::Ref);
            let call_ops = b.operands(&[p_other]);
            let _ = b.push_inst(
                b0,
                Op::Invoke {
                    dst: Some(res_v),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(non_suspend_mid),
                    args: call_ops,
                },
                CodeUnit(4),
            );
            b.set_term(
                b0,
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: res_v,
                    rhs: Some(susp_v),
                    then_: b_ret,
                    else_: b_ok,
                },
                Some(CodeUnit(8)),
            );
            b.set_term(b_ret, Terminator::Return(Some(res_v)), Some(CodeUnit(10)));
            b.set_term(b_ok, Terminator::Return(Some(res_v)), Some(CodeUnit(20)));
            let (ir, remap) = b.finish_with_remap().expect("finish");
            let inv = Inversion {
                deleted_blocks: vec![b_ret],
                deleted_edges: vec![(b0, EdgeKind::IfTrue)],
                deleted_insts: vec![(susp_iid, DeletedRole::Sentinel)],
                remap,
            };
            let mut vfuel = Fuel::new(1_000_000);
            let out = apply_coroutine_orig(
                &program, &kp, None, None, &lift, &ir, &inv, false, &mut vfuel,
            );
            match out {
                OrigOutcome::Rejected(r) => assert_eq!(
                    r.kind.as_ref(),
                    "coroutine-exit-test",
                    "non-suspend call must be rejected as coroutine-exit-test"
                ),
                OrigOutcome::Ok(_) => panic!("non-suspend call must be rejected"),
                OrigOutcome::Budget => panic!("unexpected Budget"),
            }
        }

        // Verify every recognized SuspendLambda's `invokeSuspend` passes `is_suspend_lambda_method_id`
        // while `FunctionN.invoke` does NOT.
        let mut checked_sl = 0usize;
        let mut checked_invoke = 0usize;
        for (&cid, mc) in kp.facts().machines() {
            if !mc.kind.is_suspend_lambda() {
                continue;
            }
            let def = program.get_class_by_id(cid).expect("class");
            for m in &def.methods {
                let mname = program
                    .symbols()
                    .get_string(program.symbols().method(m.id).name);
                if mname == Some("invokeSuspend") {
                    assert!(is_suspend_lambda_method_id(&program, &kp, def.ty, m.id));
                    checked_sl += 1;
                } else if mname == Some("invoke") {
                    assert!(
                        !is_suspend_lambda_method_id(&program, &kp, def.ty, m.id),
                        "FunctionN.invoke must not be misidentified as invokeSuspend"
                    );
                    checked_invoke += 1;
                }
            }
        }
        assert!(checked_sl > 0, "expected >= 1 SuspendLambda in fixture");
        assert!(
            checked_invoke > 0,
            "expected >= 1 SuspendLambda.invoke in fixture"
        );
    }
}
