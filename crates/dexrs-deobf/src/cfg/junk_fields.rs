//! Sound dead-only junk field-write slicing over [`MethodIr`].
//!
//! Removes provably unobservable field writes (and their dead strictly-pure arithmetic feeder
//! instructions) in two sound, fuel-bounded, verifier-gated categories:
//!
//! 1. **Whole-program junk & parity-only statics** (from [`EvalFacts::static_kind`]):
//!    - `StaticKind::Junk`: private static fields of the method's own primary class that are
//!      never reflectively accessed and never observed by any instruction in the program.
//!      Every `StaticPut` into them (and dead `StaticGet` from them) in the declaring class
//!      is unobservable.
//!    - `StaticKind::Parity(_)`: private static integral fields of the method's own primary
//!      class whose values are never observed except through parity tests (`x % 2`, `x & 1`)
//!      and whose every store preserves their proven parity invariant. Outside `<clinit>` and
//!      potential `<clinit>` helpers (which establish the initial parity), every `StaticPut`
//!      preserves the already-established parity and is unobservable to every reader.
//! 2. **Intra-class dead-only private instance primitive field arithmetic** (`Hmeatoyster`
//!    style: `this.w = this.q * this.o + ...`):
//!    - Private non-static primitive fields of a primary, non-`Serializable`, native-free
//!      class whose every program-wide xref (`Program::xrefs_to_field`) lives inside the
//!      declaring class, whose values flow only through pure arithmetic into other such
//!      fields and are never observed by any branch, call, return, array op, or divisor, and
//!      which participate in dead-field arithmetic (avoiding DTO/serializer fields that are
//!      merely assigned from parameters in `<init>`).
//!    - Every `InstancePut` (and dead `InstanceGet`) of such a field is sliced ONLY when its
//!      receiver object is provably non-null (e.g. `this`, a fresh allocation, or a non-null
//!      constant/phi), preserving exact `NullPointerException` semantics.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{
    BinOp, BlockId, ConstValue, Def, DomTree, Fuel, InstId, MethodIr, NumKind, Op, Terminator,
    ValueId,
};
use dexrs_model::{ChainEnd, ClassDef, FieldId, MethodId, Program, Role, Symbols, TypeId};
use dexrs_plugin::{FoldKind, FoldRecord, FoldRoot};
use dexrs_vm::{EvalFacts, StaticKind};

use super::{is_strictly_pure_non_throwing, rebuild_live_insts, verify_candidate};

/// Maximum number of methods in one class lifted for intra-class dead-field analysis.
const MAX_CLASS_METHODS: usize = 64;

/// Maximum total IR instructions analyzed across one class for intra-class dead-field slicing.
const MAX_CLASS_INSTS: usize = 32_000;

/// Maximum forward-taint fixpoint rounds per method.
const MAX_TAINT_ROUNDS: usize = 16;

/// Maximum distinct fields tracked in one SSA value's taint set before bailing out.
const MAX_TAINT_SET: usize = 32;

/// Output of running [`slice_dead_junk_fields`] on one method.
pub(crate) struct JunkSliceRun {
    /// New IR if at least one junk field write/read was sliced and verified.
    pub ir: Option<MethodIr>,
    /// Number of instructions removed (writes + dead feeders).
    pub insts_removed: u32,
    /// Removal fold records (one per sliced field write).
    pub folds: Vec<FoldRecord>,
    /// Whether fuel ran out.
    pub fuel_exhausted: bool,
}

/// Optional lifter callback used to inspect sibling methods of the same class.
pub(crate) type MethodLifter<'a> = &'a (dyn Fn(MethodId, &mut Fuel) -> Option<MethodIr> + Sync);

/// Slices provably dead-only junk field writes (and their dead pure feeders) from `ir`.
pub(crate) fn slice_dead_junk_fields(
    ir: &MethodIr,
    symbols: Option<&Symbols>,
    eval_facts: Option<&EvalFacts>,
    program: Option<&Program<'_>>,
    lift: Option<MethodLifter<'_>>,
    fuel: &mut Fuel,
) -> JunkSliceRun {
    let empty = JunkSliceRun {
        ir: None,
        insts_removed: 0,
        folds: Vec::new(),
        fuel_exhausted: false,
    };
    let Some(program) = program else {
        return empty;
    };
    let Some((cd, md_idx)) = program.method_def(ir.method) else {
        return empty;
    };
    if program.role(cd.dex) != Role::Primary {
        return empty;
    }
    let Some(md) = cd.methods.get(md_idx) else {
        return empty;
    };
    let own_class = cd.ty;
    let s = program.symbols();

    // -----------------------------------------------------------------------
    // Part A: Whole-program `StaticKind::Junk` and non-`<clinit>` `StaticKind::Parity`.
    // -----------------------------------------------------------------------
    let is_clinit_or_init_helper = is_clinit_or_helper(s, md.id, md.access.is_static());
    let mut droppable_static_puts: BTreeSet<FieldId> = BTreeSet::new();
    let mut droppable_static_gets: BTreeSet<FieldId> = BTreeSet::new();

    if let Some(ef) = eval_facts {
        if fuel.consume(ir.insts.len() as u64 + 1).is_err() {
            return JunkSliceRun {
                fuel_exhausted: true,
                ..empty
            };
        }
        for inst in &ir.insts {
            match inst.op {
                Op::StaticPut { field, .. } => {
                    if let Some(fid) = resolve_own_static(program, own_class, field) {
                        match ef.static_kind(fid) {
                            Some(StaticKind::Junk) => {
                                droppable_static_puts.insert(fid);
                                droppable_static_gets.insert(fid);
                            }
                            Some(StaticKind::Parity(_)) if !is_clinit_or_init_helper => {
                                droppable_static_puts.insert(fid);
                                droppable_static_gets.insert(fid);
                            }
                            _ => {}
                        }
                    }
                }
                Op::StaticGet { field, .. } => {
                    if let Some(fid) = field
                        .field()
                        .and_then(|f| resolve_own_static(program, own_class, f))
                    {
                        if matches!(
                            ef.static_kind(fid),
                            Some(StaticKind::Junk | StaticKind::Parity(_))
                        ) {
                            droppable_static_gets.insert(fid);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // -----------------------------------------------------------------------
    // Part B: Intra-class dead-only private instance primitive field arithmetic.
    // -----------------------------------------------------------------------
    let non_null = compute_non_null(ir, !md.access.is_static());
    let has_candidate_iput = ir.insts.iter().any(|inst| {
        matches!(
            inst.op,
            Op::InstancePut { obj, field, .. }
                if non_null.get(obj.index()).copied().unwrap_or(false)
                    && resolve_own_private_prim_instance(program, own_class, field).is_some()
        )
    });

    let droppable_instance_fields = if has_candidate_iput {
        match find_intra_class_dead_instance_fields(program, cd, ir, eval_facts, lift, fuel) {
            Ok(set) => set,
            Err(()) => {
                return JunkSliceRun {
                    fuel_exhausted: true,
                    ..empty
                };
            }
        }
    } else {
        BTreeSet::new()
    };

    if droppable_static_puts.is_empty() && droppable_instance_fields.is_empty() {
        // Also check whether any dead `StaticGet` of a junk/parity own static remains
        // (e.g. left behind after opaque branch folding).
        let has_junk_sget = !droppable_static_gets.is_empty()
            && ir.insts.iter().any(|inst| {
                matches!(
                    inst.op,
                    Op::StaticGet { field, .. }
                        if field
                            .field()
                            .and_then(|f| resolve_own_static(program, own_class, f))
                            .is_some_and(|fid| droppable_static_gets.contains(&fid))
                )
            });
        if !has_junk_sget {
            return empty;
        }
    }

    // -----------------------------------------------------------------------
    // Backward liveness from all remaining observable roots + terminators.
    // -----------------------------------------------------------------------
    let n_insts = ir.insts.len();
    if fuel
        .consume((n_insts + ir.blocks.len()) as u64 + 1)
        .is_err()
    {
        return JunkSliceRun {
            fuel_exhausted: true,
            ..empty
        };
    }

    let mut live = vec![false; n_insts];
    let mut stack: Vec<InstId> = Vec::new();
    let mut dropped_write_insts: Vec<InstId> = Vec::new();

    let mark = |i: InstId, live: &mut [bool], stack: &mut Vec<InstId>| {
        if let Some(slot) = live.get_mut(i.index()) {
            if !*slot {
                *slot = true;
                stack.push(i);
            }
        }
    };

    for (idx, inst) in ir.insts.iter().enumerate() {
        let is_droppable_put = match inst.op {
            Op::StaticPut { field, .. } => resolve_own_static(program, own_class, field)
                .is_some_and(|fid| droppable_static_puts.contains(&fid)),
            Op::InstancePut { obj, field, .. } => {
                non_null.get(obj.index()).copied().unwrap_or(false)
                    && resolve_own_private_prim_instance(program, own_class, field)
                        .is_some_and(|fid| droppable_instance_fields.contains(&fid))
            }
            _ => false,
        };
        if is_droppable_put {
            dropped_write_insts.push(InstId(idx as u32));
            continue;
        }
        let is_droppable_get = match inst.op {
            Op::StaticGet { field, .. } => field
                .field()
                .and_then(|f| resolve_own_static(program, own_class, f))
                .is_some_and(|fid| droppable_static_gets.contains(&fid)),
            Op::InstanceGet { obj, field, .. } => {
                non_null.get(obj.index()).copied().unwrap_or(false)
                    && resolve_own_private_prim_instance(program, own_class, field)
                        .is_some_and(|fid| droppable_instance_fields.contains(&fid))
            }
            _ => false,
        };
        if is_droppable_get || is_strictly_pure_non_throwing(ir, &inst.op) {
            continue;
        }
        mark(InstId(idx as u32), &mut live, &mut stack);
    }

    for blk in &ir.blocks {
        for u in blk.term.uses().into_iter().flatten() {
            if let Some(def_inst) = ir.value(u).and_then(|v| v.def.inst()) {
                mark(def_inst, &mut live, &mut stack);
            }
        }
    }

    while let Some(i) = stack.pop() {
        if fuel.consume(1).is_err() {
            return JunkSliceRun {
                fuel_exhausted: true,
                ..empty
            };
        }
        let Some(inst) = ir.inst(i) else {
            continue;
        };
        for u in ir.uses_of(inst) {
            if let Some(def_inst) = ir.value(u).and_then(|v| v.def.inst()) {
                mark(def_inst, &mut live, &mut stack);
            }
        }
    }

    if live.iter().all(|&l| l) {
        return empty;
    }

    let rebuilt = match rebuild_live_insts(ir, &live, fuel) {
        Ok(Some(built)) => built,
        Ok(None) => return empty,
        Err(()) => {
            return JunkSliceRun {
                fuel_exhausted: true,
                ..empty
            };
        }
    };

    if !verify_candidate(&rebuilt, symbols) {
        return empty;
    }

    let removed_total = n_insts.saturating_sub(rebuilt.insts.len()) as u32;
    let mut folds = Vec::with_capacity(dropped_write_insts.len());
    for id in dropped_write_insts {
        if let Some(inst) = ir.inst(id) {
            folds.push(FoldRecord {
                at: inst.at,
                kind: FoldKind::Removal,
                value: None,
                root: FoldRoot::Other,
                assumption: None,
            });
        }
    }

    JunkSliceRun {
        ir: Some(rebuilt),
        insts_removed: removed_total,
        folds,
        fuel_exhausted: false,
    }
}

/// Returns `true` if `m` is `<clinit>` or a 0-arg static `void` method (which could be a
/// `<clinit>` helper establishing a `StaticKind::Parity` field's initial parity).
fn is_clinit_or_helper(s: &Symbols, m: MethodId, is_static: bool) -> bool {
    if !is_static {
        return false;
    }
    let Some(ms) = s.get_method(m) else {
        return true;
    };
    let name = s.get_string(ms.name).unwrap_or("");
    if name == "<clinit>" {
        return true;
    }
    s.get_proto(ms.proto)
        .is_some_and(|p| p.params.is_empty() && s.type_desc(p.ret) == "V")
}

/// Resolves `field` when it is a static field declared on `own_class`.
fn resolve_own_static(program: &Program<'_>, own_class: TypeId, field: FieldId) -> Option<FieldId> {
    let (cid, idx) = program.resolve_field_def(field)?;
    let cd = program.get_class_by_id(cid)?;
    if cd.ty != own_class {
        return None;
    }
    let fd = cd.fields.get(idx)?;
    fd.is_static.then_some(fd.id)
}

/// Resolves `field` when it is a `private` non-static primitive field declared on `own_class`.
fn resolve_own_private_prim_instance(
    program: &Program<'_>,
    own_class: TypeId,
    field: FieldId,
) -> Option<FieldId> {
    let (cid, idx) = program.resolve_field_def(field)?;
    let cd = program.get_class_by_id(cid)?;
    if cd.ty != own_class {
        return None;
    }
    let fd = cd.fields.get(idx)?;
    if fd.is_static || !fd.access.is_private() || fd.access.is_volatile() {
        return None;
    }
    let s = program.symbols();
    let desc = s.get_field(fd.id).map_or("", |fs| s.type_desc(fs.ty));
    is_primitive_desc(desc).then_some(fd.id)
}

/// Whether `desc` is a Java primitive type descriptor.
fn is_primitive_desc(desc: &str) -> bool {
    matches!(desc, "Z" | "B" | "S" | "C" | "I" | "J" | "F" | "D")
}

/// Computes a conservative `non_null[v]` bitmap for SSA values of `ir`.
fn compute_non_null(ir: &MethodIr, has_this: bool) -> Vec<bool> {
    let mut nn = vec![false; ir.values.len()];
    if has_this {
        if let Some(&this_v) = ir.params.first() {
            if let Some(slot) = nn.get_mut(this_v.index()) {
                *slot = true;
            }
        }
    }
    for inst in &ir.insts {
        match inst.op {
            Op::NewInstance { dst, .. }
            | Op::NewArray { dst, .. }
            | Op::FilledNewArray { dst: Some(dst), .. }
            | Op::Const {
                dst,
                value:
                    ConstValue::String(_)
                    | ConstValue::Text(_)
                    | ConstValue::Class(_)
                    | ConstValue::MethodHandle(_)
                    | ConstValue::MethodType(_),
            } => {
                if let Some(slot) = nn.get_mut(dst.index()) {
                    *slot = true;
                }
            }
            _ => {}
        }
    }
    // Propagate through `CheckCast` and all-non-null `Phi`s to a small fixpoint.
    for _ in 0..4 {
        let mut changed = false;
        for inst in &ir.insts {
            match inst.op {
                Op::CheckCast { dst, obj, .. } => {
                    if nn.get(obj.index()).copied().unwrap_or(false)
                        && !nn.get(dst.index()).copied().unwrap_or(false)
                    {
                        if let Some(slot) = nn.get_mut(dst.index()) {
                            *slot = true;
                            changed = true;
                        }
                    }
                }
                Op::Phi { dst, args } => {
                    if nn.get(dst.index()).copied().unwrap_or(false) {
                        continue;
                    }
                    let ops = ir.operands_of(args);
                    let mut saw_other = false;
                    let mut all_nn = true;
                    for &a in ops {
                        if a == dst {
                            continue;
                        }
                        saw_other = true;
                        if !nn.get(a.index()).copied().unwrap_or(false) {
                            all_nn = false;
                            break;
                        }
                    }
                    if saw_other && all_nn {
                        if let Some(slot) = nn.get_mut(dst.index()) {
                            *slot = true;
                            changed = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    nn
}

/// Checks whether `cd` is safe for intra-class dead-only private instance field slicing:
/// - primary class, no `native` methods,
/// - superclass chain reaches `Ljava/lang/Object;` cleanly with no `Serializable`/`Externalizable`.
fn class_safe_for_instance_slicing(program: &Program<'_>, cd: &ClassDef) -> bool {
    if program.role(cd.dex) != Role::Primary {
        return false;
    }
    if cd.methods.iter().any(|m| m.access.is_native()) {
        return false;
    }
    let s = program.symbols();
    let is_serializable_iface = |ty: TypeId| {
        matches!(
            s.type_desc(ty),
            "Ljava/io/Serializable;" | "Ljava/io/Externalizable;"
        )
    };
    if cd.interfaces.iter().copied().any(is_serializable_iface) {
        return false;
    }
    let mut chain = program.superclass_chain(cd.ty);
    let mut depth = 0usize;
    for sup in chain.by_ref() {
        depth += 1;
        if depth > 128 {
            return false;
        }
        let desc = s.type_desc(sup);
        if desc == "Ljava/lang/Object;" {
            continue;
        }
        let Some(sup_cd) = program.class(sup) else {
            return false;
        };
        if sup_cd.interfaces.iter().copied().any(is_serializable_iface) {
            return false;
        }
    }
    matches!(chain.end(), Some(ChainEnd::Root))
}

/// Checks whether `ir` contains any reflection / `Unsafe` / `VarHandle` / `FieldUpdater` /
/// method-handle construct that could observe private instance fields of the class.
fn has_field_reflection(s: &Symbols, ir: &MethodIr) -> bool {
    for inst in &ir.insts {
        match inst.op {
            Op::Const {
                value: ConstValue::MethodHandle(_),
                ..
            } => return true,
            Op::Invoke { target, .. } => {
                let Some(mid) = target.method() else {
                    return true;
                };
                let Some(ms) = s.get_method(mid) else {
                    continue;
                };
                let cls = s.type_desc(ms.class);
                if cls.starts_with("Ljava/lang/reflect/")
                    || cls.starts_with("Ljava/lang/invoke/")
                    || cls.starts_with("Lsun/misc/Unsafe")
                    || cls.starts_with("Ljdk/internal/misc/Unsafe")
                    || cls.starts_with("Ljava/util/concurrent/atomic/Atomic")
                {
                    return true;
                }
                if cls == "Ljava/lang/Class;" {
                    let name = s.get_string(ms.name).unwrap_or("");
                    if matches!(
                        name,
                        "getDeclaredField" | "getDeclaredFields" | "getField" | "getFields"
                    ) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Finds the subset of `cd`'s `private` non-static primitive fields that are:
/// 1. Accessed ONLY inside `cd`'s own methods (verified via `Program::xrefs_to_field`),
/// 2. Never observed by any instruction or terminator anywhere in `cd`, and
/// 3. Part of dead-field arithmetic (written by pure arithmetic reading dead fields or in a
///    non-`<init>` method, plus any dead fields feeding them) — avoiding DTO fields assigned
///    only once in `<init>`.
fn find_intra_class_dead_instance_fields(
    program: &Program<'_>,
    cd: &ClassDef,
    current_ir: &MethodIr,
    eval_facts: Option<&EvalFacts>,
    lift: Option<MethodLifter<'_>>,
    fuel: &mut Fuel,
) -> Result<BTreeSet<FieldId>, ()> {
    if !program.has_xrefs() || !class_safe_for_instance_slicing(program, cd) {
        return Ok(BTreeSet::new());
    }
    if eval_facts.is_some_and(|f| f.unscanned().next().is_some()) {
        return Ok(BTreeSet::new());
    }
    let s = program.symbols();
    let own_methods: BTreeSet<MethodId> = cd.methods.iter().map(|m| m.id).collect();

    // 1. Collect candidate private primitive instance fields whose xrefs are strictly intra-class.
    let mut candidates: BTreeSet<FieldId> = BTreeSet::new();
    let mut methods_to_scan: BTreeSet<MethodId> = BTreeSet::new();
    methods_to_scan.insert(current_ir.method);

    for fd in &cd.fields {
        fuel.consume(1).map_err(|_| ())?;
        if fd.is_static || !fd.access.is_private() {
            continue;
        }
        let desc = s.get_field(fd.id).map_or("", |fs| s.type_desc(fs.ty));
        if !is_primitive_desc(desc) {
            continue;
        }
        let sites = program.xrefs_to_field(fd.id);
        fuel.consume(sites.len() as u64 + 1).map_err(|_| ())?;
        if sites.is_empty() {
            continue;
        }
        if sites.iter().all(|site| own_methods.contains(&site.method)) {
            candidates.insert(fd.id);
            for site in sites {
                methods_to_scan.insert(site.method);
            }
        }
    }

    if candidates.is_empty() || methods_to_scan.len() > MAX_CLASS_METHODS {
        return Ok(BTreeSet::new());
    }

    // 2. Lift all methods of `cd` that touch candidate fields (reusing `current_ir`).
    let mut lifted: Vec<MethodIr> = Vec::new();
    let mut total_insts = current_ir.insts.len();
    if total_insts > MAX_CLASS_INSTS {
        return Ok(BTreeSet::new());
    }
    for &m in &methods_to_scan {
        if m == current_ir.method {
            continue;
        }
        let Some(lift_fn) = lift else {
            // Cannot inspect sibling methods without a lifter: fail closed.
            return Ok(BTreeSet::new());
        };
        let Some(mir) = lift_fn(m, fuel) else {
            return if fuel.is_exhausted() {
                Err(())
            } else {
                Ok(BTreeSet::new())
            };
        };
        if mir.method != m {
            return Ok(BTreeSet::new());
        }
        total_insts = total_insts.saturating_add(mir.insts.len());
        if total_insts > MAX_CLASS_INSTS {
            return Ok(BTreeSet::new());
        }
        lifted.push(mir);
    }

    // 3. Forward may-taint scan across `current_ir` and all lifted sibling methods.
    let mut observed: BTreeSet<FieldId> = BTreeSet::new();
    let mut flows: BTreeMap<FieldId, BTreeSet<FieldId>> = BTreeMap::new();
    // Stores `(target_field, is_ctor, is_arith_rhs, rhs_taint)`.
    let mut writes: Vec<(FieldId, bool, bool, Vec<FieldId>)> = Vec::new();

    for mir in std::iter::once(current_ir).chain(lifted.iter()) {
        if has_field_reflection(s, mir) {
            return Ok(BTreeSet::new());
        }
        let is_ctor = s
            .get_method(mir.method)
            .and_then(|ms| s.get_string(ms.name))
            .is_some_and(|n| n == "<init>");
        if !scan_method_instance_taint(
            program,
            cd.ty,
            mir,
            &candidates,
            is_ctor,
            &mut observed,
            &mut flows,
            &mut writes,
            fuel,
        )? {
            // Non-convergent or taint-overflow method: fail closed for the class.
            return Ok(BTreeSet::new());
        }
    }

    // 4. Compute dead-only candidate set closed under flows.
    let mut dead: BTreeSet<FieldId> = candidates.difference(&observed).copied().collect();
    loop {
        fuel.consume(dead.len() as u64 + 1).map_err(|_| ())?;
        let mut drop_list = Vec::new();
        for &f in &dead {
            if let Some(targets) = flows.get(&f) {
                if targets.iter().any(|t| !dead.contains(t)) {
                    drop_list.push(f);
                }
            }
        }
        if drop_list.is_empty() {
            break;
        }
        for f in drop_list {
            dead.remove(&f);
        }
    }

    if dead.is_empty() {
        return Ok(BTreeSet::new());
    }

    // 5. Filter to junk-arithmetic fields (avoiding plain DTO fields only initialized in `<init>`):
    //    Seed with any dead field written by an arithmetic op (`Unary`/`Binary`) that either
    //    reads at least one dead field (`this.w = this.q * this.o + ...`) or occurs in a
    //    non-`<init>` method, then close backward over `flows` within `dead`.
    let mut junk_arith: BTreeSet<FieldId> = BTreeSet::new();
    for (target, is_ctor, is_arith_rhs, rhs_taint) in &writes {
        if !dead.contains(target) || !*is_arith_rhs {
            continue;
        }
        let reads_dead_field = rhs_taint.iter().any(|f| dead.contains(f));
        if reads_dead_field || !*is_ctor {
            junk_arith.insert(*target);
        }
    }
    // Backward propagation along `flows`: any dead field `a` whose value feeds `b in junk_arith`.
    loop {
        fuel.consume(dead.len() as u64 + 1).map_err(|_| ())?;
        let mut added = false;
        for &f in &dead {
            if junk_arith.contains(&f) {
                continue;
            }
            if flows
                .get(&f)
                .is_some_and(|targets| targets.iter().any(|t| junk_arith.contains(t)))
            {
                junk_arith.insert(f);
                added = true;
            }
        }
        if !added {
            break;
        }
    }

    Ok(junk_arith)
}

/// Runs forward may-taint dataflow for candidate private instance fields of `own_class` on `ir`.
/// Returns `Ok(true)` on convergence, `Ok(false)` if the method exceeded taint/round caps, and
/// `Err(())` on fuel exhaustion.
#[allow(
    clippy::too_many_arguments,
    reason = "method taint analysis accumulates observed fields, inter-field flows, and writes"
)]
fn scan_method_instance_taint(
    program: &Program<'_>,
    own_class: TypeId,
    ir: &MethodIr,
    candidates: &BTreeSet<FieldId>,
    is_ctor: bool,
    observed: &mut BTreeSet<FieldId>,
    flows: &mut BTreeMap<FieldId, BTreeSet<FieldId>>,
    writes: &mut Vec<(FieldId, bool, bool, Vec<FieldId>)>,
    fuel: &mut Fuel,
) -> Result<bool, ()> {
    fuel.consume((ir.blocks.len() + ir.insts.len()) as u64 + 1)
        .map_err(|_| ())?;
    let dom = DomTree::new(ir);
    let rpo: Vec<BlockId> = dom.rpo().to_vec();
    let mut taints: Vec<Vec<FieldId>> = vec![Vec::new(); ir.values.len()];

    let mut converged = false;
    for _round in 0..MAX_TAINT_ROUNDS {
        let mut changed = false;
        for &b in &rpo {
            let Some(blk) = ir.block(b) else {
                continue;
            };
            for &i in &blk.insts {
                fuel.consume(1).map_err(|_| ())?;
                let Some(inst) = ir.inst(i) else {
                    continue;
                };
                let Some(dst) = inst.op.dst() else {
                    continue;
                };
                let new_taint = match inst.op {
                    Op::InstanceGet { field, .. } => {
                        resolve_own_private_prim_instance(program, own_class, field)
                            .filter(|fid| candidates.contains(fid))
                            .map_or_else(Vec::new, |fid| vec![fid])
                    }
                    Op::Unary { src, .. } => taints.get(src.index()).cloned().unwrap_or_default(),
                    Op::Binary { lhs, rhs, .. } => {
                        let a = taints.get(lhs.index()).map_or(&[][..], Vec::as_slice);
                        let b = taints.get(rhs.index()).map_or(&[][..], Vec::as_slice);
                        union_fields(a, b)
                    }
                    Op::Phi { args, .. } => {
                        let mut acc: Vec<FieldId> = Vec::new();
                        for &a in ir.operands_of(args) {
                            if let Some(t) = taints.get(a.index()) {
                                acc = union_fields(&acc, t);
                                if acc.len() > MAX_TAINT_SET {
                                    return Ok(false);
                                }
                            }
                        }
                        acc
                    }
                    _ => Vec::new(),
                };
                if new_taint.len() > MAX_TAINT_SET {
                    return Ok(false);
                }
                if let Some(slot) = taints.get_mut(dst.index()) {
                    if *slot != new_taint {
                        *slot = new_taint;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            converged = true;
            break;
        }
    }
    if !converged {
        return Ok(false);
    }

    let observe_val = |v: ValueId, observed: &mut BTreeSet<FieldId>| {
        if let Some(t) = taints.get(v.index()) {
            observed.extend(t.iter().copied());
        }
    };

    for &b in &rpo {
        let Some(blk) = ir.block(b) else {
            continue;
        };
        for &i in &blk.insts {
            fuel.consume(1).map_err(|_| ())?;
            let Some(inst) = ir.inst(i) else {
                continue;
            };
            match inst.op {
                Op::Const { .. } | Op::Phi { .. } | Op::Exception { .. } | Op::Unary { .. } => {}
                Op::InstanceGet { obj, .. } => {
                    observe_val(obj, observed);
                }
                Op::Binary { op, kind, rhs, .. } => {
                    // Integer division/remainder divisor decides whether ArithmeticException throws.
                    if matches!(op, BinOp::Div | BinOp::Rem)
                        && matches!(kind, NumKind::Int | NumKind::Long)
                    {
                        observe_val(rhs, observed);
                    }
                }
                Op::InstancePut {
                    obj, field, value, ..
                } => {
                    observe_val(obj, observed);
                    let vt = taints.get(value.index()).cloned().unwrap_or_default();
                    let target = resolve_own_private_prim_instance(program, own_class, field)
                        .filter(|fid| candidates.contains(fid));
                    if let Some(g) = target {
                        for &src_f in &vt {
                            flows.entry(src_f).or_default().insert(g);
                        }
                        let is_arith_rhs = matches!(
                            ir.value(value).and_then(|v| match v.def {
                                Def::Inst(di) => ir.inst(di).map(|x| x.op),
                                _ => None,
                            }),
                            Some(Op::Unary { .. } | Op::Binary { .. })
                        );
                        writes.push((g, is_ctor, is_arith_rhs, vt));
                    } else {
                        observed.extend(vt);
                    }
                }
                _ => {
                    for u in ir.uses_of(inst) {
                        observe_val(u, observed);
                    }
                }
            }
        }
        match blk.term {
            Terminator::If { lhs, rhs, .. } => {
                observe_val(lhs, observed);
                if let Some(r) = rhs {
                    observe_val(r, observed);
                }
            }
            Terminator::Switch { key, .. } => observe_val(key, observed),
            Terminator::Return(Some(v)) | Terminator::Throw(v) => observe_val(v, observed),
            Terminator::Return(None) | Terminator::Goto(_) | Terminator::Unreachable => {}
        }
    }

    Ok(true)
}

/// Sorted, deduplicated union of two sorted `FieldId` slices.
fn union_fields(a: &[FieldId], b: &[FieldId]) -> Vec<FieldId> {
    if b.is_empty() || a == b {
        return a.to_vec();
    }
    if a.is_empty() {
        return b.to_vec();
    }
    let mut out: Vec<FieldId> = a.iter().chain(b).copied().collect();
    out.sort_unstable();
    out.dedup();
    out
}
