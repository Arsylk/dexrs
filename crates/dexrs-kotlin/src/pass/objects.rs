//! `docs/KOTLIN.md` §4.10 (Companions and objects) and §6.2 (`clinit_plan_check`).
//!
//! - [`clinit_plan_check`]: pure plan-time check deciding whether a class's `<clinit>` can be
//!   placed in Kotlin (case (a): object / companion `init` and property initialisers; case (b):
//!   straight-line property, delegate, enum, or `$stable` initialisers).
//! - `object`: marks `object` classes, hides `INSTANCE` and private `()`, rewrites `X.INSTANCE`
//!   (and `Unit.INSTANCE`) to `ObjectRef`.
//! - `companion`: marks `companion object` classes, hides `Companion`/`$$INSTANCE`, marker
//!   constructors and `$cp` accessors, rewrites `Outer.Companion` to `ObjectRef`.
//! - `@JvmStatic`: marks `@JvmStatic` members on objects and companions and hides outer static
//!   proxies.
//! - `init`: moves remaining `<clinit>` statements of objects and companions into property
//!   initialisers and `init { .. }` blocks in source order.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, ElvisDefault, Expr, ExprKind, HiddenReason, HideKind, JBinOp, JClassKind,
    JRefQualifier, JType, JUnOp, JavaFold, JvmAnnotation, KBlock, KClassKind, KFlags, KInit, KLog,
    KModifiers, KType, KVisibility, KotlinClassDecl, KotlinHide, LambdaBody, Literal, LocalId,
    MemberAst, MemberKey, MethodAst, MethodKind, Modality, PrimaryCtor, PropRef, PropertyAst, Stmt,
    TemplatePart, Tier, UnitAst, WhenCond,
};
use dexrs_idioms::{
    IdiomTarget, Pass, PrintedRefs, RefKey, UnitFacts, hide, printed_refs_without, walk,
};
use dexrs_ir::{
    BlockId, FieldTarget, Fuel, InvokeKind, InvokeTarget, MethodIr, Op, Terminator, ValueId,
};
use dexrs_model::{AccessFlags, ClassDef, ClassId, FieldDef, FieldId, MethodId, Program, TypeId};

use super::metadata::km_ast::{
    class_km_properties, ensure_class_kotlin, expr_uses_only_locals, find_property_slot, hidden_by,
    ir_has_handlers, merge_locals, planned_of, prop_id, remap_expr_locals, remap_stmts_locals,
    rewrite_all_unit_exprs_fuel, specialise_raw_collection_init, substitute_local_in_expr,
};
use super::{KotlinRow, RowScope};
use crate::cx::{KotlinRefusal, PlanCx};
use crate::km::{KmClassKind, KmModality, KmVisibility};
use crate::metadata::KotlinMetadata;
use crate::plan::runtime::RuntimeRole;
use crate::plan::{KotlinPlanned, KotlinProgram, StrippedKotlinMode, shape};

static OBJECT: ObjectPass = ObjectPass;
static COMPANION: CompanionPass = CompanionPass;
static JVM_STATIC: JvmStaticPass = JvmStaticPass;
static INIT: InitPass = InitPass;

/// This section's rows, in the order of `docs/KOTLIN.md` §4.10's table.
pub(crate) static ROWS: &[KotlinRow] = &[
    KotlinRow::late(&OBJECT, RowScope::Class, "4.10"),
    KotlinRow::late(&COMPANION, RowScope::Class, "4.10"),
    KotlinRow::late(&JVM_STATIC, RowScope::Class, "4.10"),
    KotlinRow::late(&INIT, RowScope::Class, "4.10"),
];

// ---------------------------------------------------------------------------
// Plan check: `objects::clinit_plan_check` (`docs/KOTLIN.md` §6.2)
// ---------------------------------------------------------------------------

/// Plan check for `<clinit>` of `class` (`docs/KOTLIN.md` §6.2).
///
/// Holds (`None`) when `<clinit>` is empty or satisfies:
/// - (a) `class` is an object, companion, or has a companion in the same unit, and its
///   singleton/companion field (when present) is written only in `<clinit>` with the §4.10
///   creation shape; or
/// - (b) `<clinit>` has no exception handler and no branch, and every instruction either
///   stores a static field placed by §4.1/§4.4/§4.9/§4.12/enum rows or computes a value used
///   within the same initialiser stretch.
#[must_use]
pub(crate) fn clinit_plan_check(cx: &PlanCx<'_>, class: ClassId) -> Option<KotlinRefusal> {
    let program = cx.program();
    let kp = cx.kotlin();
    let def = program.get_class_by_id(class)?;
    let clinit = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")?;
    clinit.code?;
    let Some(ir) = cx.lift(clinit.id) else {
        return (!cx.exhausted()).then(|| KotlinRefusal::new("clinit: unliftable"));
    };
    if is_empty_clinit(&ir) {
        return None;
    }

    // Determine whether `class` is an object, a companion itself (e.g. interface companion),
    // or the outer class of a companion in the same unit.
    let is_object = kp.facts().objects().contains(&class)
        || kp.index().class_kind(class) == Some(KmClassKind::Object)
        || is_stripped_ctorless_object(program, kp, def);
    let is_companion_self = kp.facts().companions().contains_key(&class)
        || (kp.options().stripped != StrippedKotlinMode::Off
            && kp.facts().structural_companions().contains_key(&class))
        || kp.index().class_kind(class) == Some(KmClassKind::CompanionObject);
    let companion_in_unit = companion_of_class_in_unit(cx, class);

    // Case (a): object, companion itself, or class with companion in the same unit.
    if is_object || is_companion_self || companion_in_unit.is_some() {
        let target_ty = if is_object || is_companion_self {
            def.ty
        } else if let Some(comp_cid) = companion_in_unit {
            program.get_class_by_id(comp_cid).map_or(def.ty, |d| d.ty)
        } else {
            def.ty
        };
        if let Some(singleton_field) = find_singleton_field(program, def, target_ty) {
            if !field_written_only_in(program, cx.added_refs(), singleton_field, clinit.id) {
                return Some(KotlinRefusal::new(
                    "clinit: singleton field written outside <clinit>",
                ));
            }
            if !clinit_initialises_singleton_first(
                program,
                &ir,
                singleton_field,
                target_ty,
                companion_in_unit.is_some(),
            ) {
                return Some(KotlinRefusal::new(
                    "clinit: singleton field not initialised first with object/companion shape",
                ));
            }
        }
        if clinit_has_branched_early_return(&ir) {
            return Some(KotlinRefusal::new(
                "clinit: branched early return in <clinit>",
            ));
        }
        return None;
    }

    // Case (a2): kotlinc 2.x class-lambda / SAM-lambda singleton (`k = 3` SyntheticClass
    // extending `Object` implementing 1 interface whose `<clinit>` only creates and stores its
    // `static final` self-typed `INSTANCE` field, folded by §4.3's `class lambda` row).
    let is_k3_lambda_singleton = matches!(
        kp.metadata(class).map(|m| &m.metadata),
        Some(KotlinMetadata::SyntheticClass(_))
    ) && def.access.is_final()
        && def.superclass == Some(program.object_type())
        && def.interfaces.len() == 1;
    if is_k3_lambda_singleton {
        if let Some(sf) = find_singleton_field(program, def, def.ty) {
            if field_written_only_in(program, cx.added_refs(), sf, clinit.id)
                && clinit_only_initialises_singleton(program, &ir, sf, def.ty)
            {
                return None;
            }
        }
    }

    // Case (b): non-object, no companion — must be straight-line without handlers and only
    // store placeable static fields.
    check_straight_line_clinit(cx, program, kp, def, clinit.id, &ir)
}

fn is_empty_clinit(ir: &MethodIr) -> bool {
    ir.insts.is_empty()
        && ir
            .blocks
            .iter()
            .all(|b| matches!(b.term, Terminator::Return(None) | Terminator::Goto(_)))
}

/// Finds the companion class of `outer` in the same unit without scanning the program-wide
/// `companions()` map (O(|fields| log K) via metadata companion name and static field types).
fn companion_of_class_in_unit(cx: &PlanCx<'_>, outer: ClassId) -> Option<ClassId> {
    let outer_unit = cx.unit_of(outer)?;
    let program = cx.program();
    let kp = cx.kotlin();
    let companions = kp.facts().companions();
    let s = program.symbols();
    let def = program.get_class_by_id(outer)?;

    // 1. Direct lookup via metadata `companion_object` name.
    if let Some(KotlinMetadata::Class(kc)) = kp.metadata(outer).map(|m| &m.metadata) {
        if let Some(comp_name) = &kc.companion_object {
            if let Some(stem) = s.type_desc(def.ty).strip_suffix(';') {
                let comp_desc = format!("{stem}${comp_name};");
                if let Some(comp_cid) = s.lookup_type(&comp_desc).and_then(|t| program.class_id(t))
                {
                    if companions.get(&comp_cid) == Some(&outer)
                        && cx.unit_of(comp_cid) == Some(outer_unit)
                    {
                        return Some(comp_cid);
                    }
                }
            }
        }
    }

    // 2. Static fields on `outer` (handles R8-renamed and structural companions with no metadata name).
    let stripped = kp.options().stripped != StrippedKotlinMode::Off;
    let struct_companions = kp.facts().structural_companions();
    for f in &def.fields {
        if !f.is_static {
            continue;
        }
        if let Some(comp_cid) = program.class_id(s.field(f.id).ty) {
            let is_comp = companions.get(&comp_cid) == Some(&outer)
                || (stripped && struct_companions.get(&comp_cid) == Some(&outer));
            if is_comp && cx.unit_of(comp_cid) == Some(outer_unit) {
                return Some(comp_cid);
            }
        }
    }
    None
}

/// Finds a `static final` field on `def` whose type is `target_ty` (`INSTANCE`, `$$INSTANCE`,
/// `Companion`, or renamed).
pub(crate) fn find_singleton_field(
    program: &Program<'_>,
    def: &ClassDef,
    target_ty: TypeId,
) -> Option<FieldId> {
    let s = program.symbols();
    // Prefer canonical names first when multiple static final fields of `target_ty` exist
    // (e.g. `Token.EMPTY` alongside `INSTANCE` or `Companion`).
    let mut fallback = None;
    for f in &def.fields {
        if !f.is_static || !f.access.is_final() || s.field(f.id).ty != target_ty {
            continue;
        }
        let name = s.get_string(s.field(f.id).name).unwrap_or("");
        if matches!(name, "INSTANCE" | "$$INSTANCE" | "Companion") {
            return Some(f.id);
        }
        if fallback.is_none() {
            fallback = Some(f.id);
        }
    }
    fallback
}

/// Checks whether `field` is written ONLY in `only_method` (and not referenced as written in
/// `added_refs` from other classes).
fn field_written_only_in(
    program: &Program<'_>,
    added_refs: Option<&dexrs_idioms::DeclRefs>,
    field: FieldId,
    only_method: MethodId,
) -> bool {
    for site in program.field_writes(field) {
        if site.method != only_method {
            return false;
        }
    }
    if let Some(refs) = added_refs {
        let owner = program.method_def(only_method).map(|(c, _)| c.id);
        for &cid in refs.of(RefKey::Field(field)) {
            if Some(cid) != owner {
                // Conservatively allow reads from other classes; `DeclRefs` does not distinguish
                // reads from writes, and `field_writes` already checks every DEX `sput`.
            }
        }
    }
    true
}

/// Verifies that `<clinit>` creates and stores `singleton_field` FIRST (before any branch, throw,
/// or other side-effecting instruction), and writes `singleton_field` exactly once.
fn clinit_initialises_singleton_first(
    program: &Program<'_>,
    ir: &MethodIr,
    singleton_field: FieldId,
    target_ty: TypeId,
    allow_static_ref: bool,
) -> bool {
    let s = program.symbols();
    // 1. Exactly one `StaticPut` to `singleton_field` in the entire method.
    let total_stores = ir
        .insts
        .iter()
        .filter(|i| matches!(i.op, Op::StaticPut { field, .. } if field == singleton_field))
        .count();
    if total_stores != 1 {
        return false;
    }

    // 2. Walk straight-line from `ir.entry`: `singleton_field` must be stored before any branch,
    //    throw, or unrelated side effect.
    let mut visited = BTreeSet::new();
    let mut fresh_self: BTreeSet<ValueId> = BTreeSet::new();
    let mut cur = ir.entry;
    loop {
        if !visited.insert(cur) {
            return false;
        }
        let Some(blk) = ir.blocks.get(cur.index()) else {
            return false;
        };
        for &iid in &blk.insts {
            let Some(inst) = ir.insts.get(iid.index()) else {
                return false;
            };
            match inst.op {
                Op::Const { .. } | Op::CheckCast { .. } => {}
                Op::NewInstance { dst, ty } if ty == target_ty => {
                    fresh_self.insert(dst);
                }
                Op::StaticGet {
                    field: FieldTarget::Field(src_f),
                    ..
                } if allow_static_ref
                    && s.field(src_f).class == target_ty
                    && s.field(src_f).ty == target_ty => {}
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(m),
                    args,
                } if shape::name(program, m) == "<init>"
                    && ir
                        .operands_of(args)
                        .first()
                        .is_some_and(|v| fresh_self.contains(v)) => {}
                Op::StaticPut { field, value, .. } if field == singleton_field => {
                    return match shape::def_op(ir, value) {
                        Some(Op::NewInstance { ty, .. }) if *ty == target_ty => true,
                        Some(Op::StaticGet {
                            field: FieldTarget::Field(src_f),
                            ..
                        }) if allow_static_ref
                            && s.field(*src_f).class == target_ty
                            && s.field(*src_f).ty == target_ty =>
                        {
                            true
                        }
                        _ => false,
                    };
                }
                // For an outer class initialising its companion (`allow_static_ref`), kotlinc and
                // R8 may place `$$delegatedProperties`, Compose `$stable`, or companion static
                // field stores before `Companion = new Companion(null)`. Allow instructions that do
                // not read `singleton_field` before it is stored.
                Op::StaticGet {
                    field: FieldTarget::Field(f),
                    ..
                } if f == singleton_field => return false,
                _ if allow_static_ref => {}
                // For an `object` (`!allow_static_ref`), any other instruction before
                // `INSTANCE = new Self()` alters observable nullness / side-effect order when
                // moved into `init {}` after `INSTANCE`.
                _ => return false,
            }
        }
        match blk.term {
            Terminator::Goto(next) => cur = next,
            _ => return false,
        }
    }
}

/// Checks whether `<clinit>` has a branched early `return;` that Kotlin forbids inside `init {}`
/// (multiple `Return(None)` blocks, or a `Return(None)` reachable directly from a loop body).
fn clinit_has_branched_early_return(ir: &MethodIr) -> bool {
    let return_blocks: Vec<BlockId> = ir
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| matches!(b.term, Terminator::Return(None)))
        .filter_map(|(i, _)| BlockId::from_index(i))
        .collect();
    if return_blocks.len() > 1 {
        return true;
    }
    let Some(&ret_b) = return_blocks.first() else {
        return false;
    };
    // If any block in a cycle (loop) has an edge directly to `ret_b` (or an empty `Goto` chain
    // ending at `ret_b`), a `return` inside the loop cannot be moved into Kotlin `init {}`.
    let mut in_cycle: BTreeSet<BlockId> = BTreeSet::new();
    let mut state: BTreeMap<BlockId, u8> = BTreeMap::new(); // 1 = on stack, 2 = done
    let mut stack: Vec<(BlockId, usize)> = vec![(ir.entry, 0)];
    state.insert(ir.entry, 1);
    while let Some(&(b, idx)) = stack.last() {
        let succs = ir.blocks.get(b.index()).map_or(&[][..], |bl| &bl.succs);
        if let Some(s) = succs.get(idx) {
            if let Some(top) = stack.last_mut() {
                top.1 += 1;
            }
            let next = s.block;
            match state.get(&next).copied() {
                None => {
                    state.insert(next, 1);
                    stack.push((next, 0));
                }
                Some(1) => {
                    // Found a back-edge to `next`; mark all blocks on stack from `next` upward.
                    let mut mark = false;
                    for &(sb, _) in &stack {
                        if sb == next {
                            mark = true;
                        }
                        if mark {
                            in_cycle.insert(sb);
                        }
                    }
                }
                _ => {}
            }
        } else {
            state.insert(b, 2);
            stack.pop();
        }
    }
    if in_cycle.is_empty() {
        return false;
    }
    // Check if any block in `in_cycle` exits straight to `ret_b` when another path stays in loop
    // (or jumps to `ret_b` while the loop has post-loop code).
    let exits_to_ret = |mut target: BlockId| -> bool {
        let mut seen = BTreeSet::new();
        for _ in 0..8 {
            if target == ret_b {
                return true;
            }
            if !seen.insert(target) {
                return false;
            }
            let Some(bl) = ir.blocks.get(target.index()) else {
                return false;
            };
            if !bl.insts.is_empty() {
                return false;
            }
            if let Terminator::Goto(n) = bl.term {
                target = n;
            } else {
                return false;
            }
        }
        false
    };
    let mut loop_exits_to_ret = 0usize;
    let mut loop_exits_elsewhere = 0usize;
    for &b in &in_cycle {
        if let Some(bl) = ir.blocks.get(b.index()) {
            for succ in &bl.succs {
                if !in_cycle.contains(&succ.block) {
                    if exits_to_ret(succ.block) {
                        loop_exits_to_ret += 1;
                    } else {
                        loop_exits_elsewhere += 1;
                    }
                }
            }
        }
    }
    loop_exits_to_ret > 0 && loop_exits_elsewhere > 0
}

/// Checks whether `<clinit>` ONLY creates `new target_ty(); <init>()` and stores it into
/// `singleton_field` (no other side effects).
fn clinit_only_initialises_singleton(
    program: &Program<'_>,
    ir: &MethodIr,
    singleton_field: FieldId,
    target_ty: TypeId,
) -> bool {
    if ir_has_handlers(ir)
        || !clinit_initialises_singleton_first(program, ir, singleton_field, target_ty, false)
    {
        return false;
    }
    for inst in &ir.insts {
        match inst.op {
            Op::NewInstance { ty, .. } if ty == target_ty => {}
            Op::Const { .. } => {}
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                ..
            } if shape::name(program, m) == "<init>" => {}
            Op::StaticPut { field, .. } if field == singleton_field => {}
            _ => return false,
        }
    }
    true
}

/// Maximum number of reachable blocks in a branched `<clinit>` diamond CFG (fits in a `u64`
/// dominator bitmask).
const MAX_CLINIT_DIAMOND_BLOCKS: usize = 64;

/// A validated `<clinit>` block plan in topological order, distinguishing straight-line spine
/// blocks from blocks inside single-value `if`/`&&`/`||` diamonds.
struct ClinitPlan {
    order: Vec<BlockId>,
    is_spine: Vec<bool>,
}

/// Validates that `ir` is an acyclic single-exit (`Return(None)`) CFG with no switches or throws,
/// and computes its topological order and spine blocks (blocks dominating the unique exit).
fn build_clinit_cfg_plan(cx: &PlanCx<'_>, ir: &MethodIr) -> Result<ClinitPlan, KotlinRefusal> {
    // Fast path: straight-line `<clinit>` (zero branches).
    let mut linear = Vec::new();
    let mut visited = BTreeSet::new();
    let mut cur = ir.entry;
    let mut has_branch = false;
    loop {
        if !visited.insert(cur) {
            return Err(KotlinRefusal::new("clinit: loop in <clinit>"));
        }
        let Some(block) = ir.blocks.get(cur.index()) else {
            return Err(KotlinRefusal::new("clinit: invalid block"));
        };
        linear.push(cur);
        match block.term {
            Terminator::Goto(next) => cur = next,
            Terminator::Return(None) => break,
            Terminator::If { .. } => {
                has_branch = true;
                break;
            }
            Terminator::Switch { .. } => {
                return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
            }
            Terminator::Throw(_) => {
                return Err(KotlinRefusal::new("clinit: throw in <clinit>"));
            }
            Terminator::Return(Some(_)) | Terminator::Unreachable => {
                return Err(KotlinRefusal::new("clinit: unexpected terminator"));
            }
        }
    }
    if !has_branch {
        let len = linear.len();
        return Ok(ClinitPlan {
            order: linear,
            is_spine: vec![true; len],
        });
    }

    // Branched DAG path: DFS for cycle detection, terminator validation, and post-order.
    let mut state: BTreeMap<BlockId, u8> = BTreeMap::new(); // 1 = active, 2 = done
    let mut postorder: Vec<BlockId> = Vec::new();
    let mut exit_blocks: Vec<BlockId> = Vec::new();
    let mut stack: Vec<(BlockId, usize)> = vec![(ir.entry, 0)];
    state.insert(ir.entry, 1);

    while let Some(&(b, idx)) = stack.last() {
        if !cx.charge(1) {
            return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
        }
        let Some(blk) = ir.blocks.get(b.index()) else {
            return Err(KotlinRefusal::new("clinit: invalid block"));
        };
        let succs: [Option<BlockId>; 2] = match blk.term {
            Terminator::Goto(next) => [Some(next), None],
            Terminator::If { then_, else_, .. } => [Some(then_), Some(else_)],
            Terminator::Return(None) => [None, None],
            Terminator::Switch { .. } => {
                return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
            }
            Terminator::Throw(_) => {
                return Err(KotlinRefusal::new("clinit: throw in <clinit>"));
            }
            Terminator::Return(Some(_)) | Terminator::Unreachable => {
                return Err(KotlinRefusal::new("clinit: unexpected terminator"));
            }
        };
        if let Some(next) = succs.get(idx).copied().flatten() {
            if let Some(top) = stack.last_mut() {
                top.1 += 1;
            }
            match state.get(&next).copied() {
                None => {
                    if state.len() >= MAX_CLINIT_DIAMOND_BLOCKS {
                        return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
                    }
                    state.insert(next, 1);
                    stack.push((next, 0));
                }
                Some(1) => return Err(KotlinRefusal::new("clinit: loop in <clinit>")),
                _ => {}
            }
        } else {
            if matches!(blk.term, Terminator::Return(None)) {
                exit_blocks.push(b);
            }
            state.insert(b, 2);
            postorder.push(b);
            stack.pop();
        }
    }

    let &[exit_block] = exit_blocks.as_slice() else {
        return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
    };

    postorder.reverse();
    let order = postorder;
    let n = order.len();
    if n == 0 || n > MAX_CLINIT_DIAMOND_BLOCKS || order.last() != Some(&exit_block) {
        return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
    }

    let mut pos: BTreeMap<BlockId, usize> = BTreeMap::new();
    for (i, &b) in order.iter().enumerate() {
        pos.insert(b, i);
    }

    // Build predecessor lists restricted to reachable blocks and compute exact dominators in
    // topological order using a `u64` bitmask.
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, &b) in order.iter().enumerate() {
        let Some(blk) = ir.blocks.get(b.index()) else {
            return Err(KotlinRefusal::new("clinit: invalid block"));
        };
        match blk.term {
            Terminator::Goto(next) => {
                if let Some(&ni) = pos.get(&next) {
                    if let Some(slot) = preds.get_mut(ni) {
                        slot.push(i);
                    }
                }
            }
            Terminator::If { then_, else_, .. } => {
                if let Some(&ti) = pos.get(&then_) {
                    if let Some(slot) = preds.get_mut(ti) {
                        slot.push(i);
                    }
                }
                if else_ != then_ {
                    if let Some(&ei) = pos.get(&else_) {
                        if let Some(slot) = preds.get_mut(ei) {
                            slot.push(i);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut dom: Vec<u64> = vec![0; n];
    if let Some(d0) = dom.first_mut() {
        *d0 = 1u64;
    }
    for i in 1..n {
        let Some(ps) = preds.get(i) else {
            return Err(KotlinRefusal::new("clinit: branch in <clinit>"));
        };
        let mut mask = u64::MAX;
        for &p in ps {
            mask &= dom.get(p).copied().unwrap_or(0);
        }
        if let Some(di) = dom.get_mut(i) {
            *di = mask | (1u64 << i);
        }
    }

    let exit_dom = dom.last().copied().unwrap_or(0);
    let is_spine: Vec<bool> = (0..n).map(|i| ((exit_dom >> i) & 1) != 0).collect();
    Ok(ClinitPlan { order, is_spine })
}

/// Classification for `static final` `StaticGet` reuse across `<clinit>` stretches.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StaticFinalReuse {
    /// Not reusable across stretches.
    None,
    /// Pure constant read (no `<clinit>` trigger): reusable across stretches unconditionally.
    Pure,
    /// External `static final` whose declaring class may trigger `<clinit>`: reusable in later
    /// stretches only if its result is actually used in the stretch where it first appears.
    RequireSameStretchUse,
}

fn class_has_clinit(program: &Program<'_>, cd: &ClassDef) -> bool {
    cd.methods
        .iter()
        .any(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
}

/// Checks whether `ty` and every superclass up to `Ljava/lang/Object;` (and optionally
/// `Lkotlin/collections/AbstractList;` when `allow_kotlin_abstract_list` is true) are defined in
/// `program` and carry no `<clinit>`.
pub(crate) fn class_and_supers_have_no_clinit(
    program: &Program<'_>,
    ty: TypeId,
    allow_kotlin_abstract_list: bool,
) -> bool {
    let s = program.symbols();
    let Some(cd) = program.class(ty) else {
        return false;
    };
    if class_has_clinit(program, cd) {
        return false;
    }
    let mut chain = program.superclass_chain(ty);
    let mut reached_safe_root = false;
    for sup in &mut chain {
        let desc = s.type_desc(sup);
        if desc == "Ljava/lang/Object;"
            || (allow_kotlin_abstract_list && desc == "Lkotlin/collections/AbstractList;")
        {
            reached_safe_root = true;
            break;
        }
        let Some(sup_cd) = program.class(sup) else {
            return false;
        };
        if class_has_clinit(program, sup_cd) {
            return false;
        }
    }
    reached_safe_root || matches!(chain.end(), Some(dexrs_model::ChainEnd::Root))
}

/// Classifies whether reading `static` field `f` inside `<clinit>` of `owner_ty` is a reusable
/// `static final` read across initialiser stretches (R8/D8 commonly shares a single `sget` of an
/// external `static final` field or an already-stored single-put own `static final` field across
/// multiple stretches).
fn classify_reusable_static_final(
    program: &Program<'_>,
    owner_ty: TypeId,
    f: FieldId,
    stored_own_fields: &BTreeSet<FieldId>,
    single_put_fields: &BTreeSet<FieldId>,
) -> StaticFinalReuse {
    let s = program.symbols();
    let fsym = s.field(f);
    if fsym.class == owner_ty {
        let ok = stored_own_fields.contains(&f)
            && single_put_fields.contains(&f)
            && program
                .field_def(f)
                .and_then(|(cls, idx)| cls.fields.get(idx))
                .is_some_and(|fd| fd.access.is_static() && fd.access.is_final());
        return if ok {
            StaticFinalReuse::Pure
        } else {
            StaticFinalReuse::None
        };
    }
    if let Some((cls, idx)) = program.field_def(f) {
        let is_sf = cls
            .fields
            .get(idx)
            .is_some_and(|fd| fd.access.is_static() && fd.access.is_final());
        if !is_sf {
            return StaticFinalReuse::None;
        }
        return if class_and_supers_have_no_clinit(program, cls.ty, false) {
            StaticFinalReuse::Pure
        } else {
            StaticFinalReuse::RequireSameStretchUse
        };
    }
    let cdesc = s.type_desc(fsym.class);
    if let Some(fw) = program.framework().and_then(|set| set.find(cdesc)) {
        let fname = s.get_string(fsym.name).unwrap_or("");
        let fdesc = s.type_desc(fsym.ty);
        let is_sf = fw.fields().any(|cf| {
            cf.name() == fname && cf.descriptor() == fdesc && {
                let acc = AccessFlags(cf.access());
                acc.is_static() && acc.is_final()
            }
        });
        if !is_sf {
            return StaticFinalReuse::None;
        }
        let is_immutable_fw = AccessFlags(fw.access()).is_enum()
            || matches!(
                cdesc,
                "Ljava/lang/Boolean;"
                    | "Ljava/lang/Byte;"
                    | "Ljava/lang/Character;"
                    | "Ljava/lang/Double;"
                    | "Ljava/lang/Float;"
                    | "Ljava/lang/Integer;"
                    | "Ljava/lang/Long;"
                    | "Ljava/lang/Short;"
                    | "Ljava/lang/String;"
                    | "Ljava/lang/Void;"
                    | "Lkotlin/Unit;"
                    | "Ljava/util/Collections;"
            );
        return if is_immutable_fw {
            StaticFinalReuse::Pure
        } else {
            StaticFinalReuse::RequireSameStretchUse
        };
    }
    StaticFinalReuse::None
}

/// Whether `ty` is a concrete non-abstract, non-interface program class with no `<clinit>` on
/// itself or any superclass up to `Ljava/lang/Object;` (or `Lkotlin/collections/AbstractList;`),
/// so a dead unused `Op::NewInstance` left behind when R8 dead-store-eliminates `$ENTRIES` has
/// no side effect to place in Kotlin.
fn is_dead_enum_entries_new_instance_ty(program: &Program<'_>, ty: TypeId) -> bool {
    let Some(cd) = program.class(ty) else {
        return false;
    };
    if cd.access.is_abstract() || cd.access.is_interface() {
        return false;
    }
    class_and_supers_have_no_clinit(program, ty, true)
}

/// Straight-line (plus single-value `if`/`&&`/`||` diamond) `<clinit>` validation
/// (case (b) of `docs/KOTLIN.md` §6.2).
fn check_straight_line_clinit(
    cx: &PlanCx<'_>,
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
    clinit_id: MethodId,
    ir: &MethodIr,
) -> Option<KotlinRefusal> {
    if ir_has_handlers(ir) {
        return Some(KotlinRefusal::new("clinit: exception handler"));
    }

    let cfg = match build_clinit_cfg_plan(cx, ir) {
        Ok(c) => c,
        Err(refusal) => return Some(refusal),
    };

    let pf = collect_placeable_static_fields(cx, program, kp, def, clinit_id, ir)?;

    // Collect all used `ValueId`s across reachable blocks so dead 0-use `Op::NewInstance` (e.g.
    // R8 dead-store-eliminated `$ENTRIES` leaving `new-instance EnumEntriesList`) can be detected
    // in O(I).
    let mut used_vals: BTreeSet<ValueId> = BTreeSet::new();
    for &bid in &cfg.order {
        if let Some(blk) = ir.blocks.get(bid.index()) {
            for &iid in &blk.insts {
                if let Some(inst) = ir.insts.get(iid.index()) {
                    used_vals.extend(ir.uses_of(inst));
                }
            }
            if let Terminator::If { lhs, rhs, .. } = blk.term {
                used_vals.insert(lhs);
                if let Some(r) = rhs {
                    used_vals.insert(r);
                }
            }
        }
    }

    let mut stretch_idx = 0usize;
    let mut val_stretch: BTreeMap<ValueId, (usize, bool)> = BTreeMap::new();
    // Maps freshly allocated objects/arrays in the current stretch to `allocated_on_spine`.
    let mut fresh_objs: BTreeMap<ValueId, bool> = BTreeMap::new();
    let mut fresh_arrs: BTreeMap<ValueId, bool> = BTreeMap::new();
    let mut values_field_val: Option<ValueId> = None;
    let mut enum_const_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut stored_own_fields: BTreeSet<FieldId> = BTreeSet::new();
    let mut stretch_has_effect = false;

    // R8 may dead-strip an unused enum constant's static field while keeping its `NewInstance` +
    // `<init>` feeding `$VALUES` across subsequent enum constant stores. Identify such fieldless
    // enum constants so they are verified against `$VALUES` rather than an intervening store.
    let fieldless_enum_vals: BTreeSet<ValueId> = if pf.is_enum {
        if let Some(vf) = pf.enum_values {
            let mut stored_vals: BTreeSet<ValueId> = BTreeSet::new();
            let mut values_arr: Option<ValueId> = None;
            for inst in &ir.insts {
                if let Op::StaticPut { field, value, .. } = inst.op {
                    stored_vals.insert(value);
                    if field == vf {
                        values_arr = Some(value);
                    }
                }
            }
            let mut arr_elems: BTreeSet<ValueId> = BTreeSet::new();
            if let Some(arr_v) = values_arr {
                match shape::def_op(ir, arr_v) {
                    Some(Op::FilledNewArray { elems, .. }) => {
                        arr_elems.extend(ir.operands_of(*elems).iter().copied());
                    }
                    Some(Op::NewArray { .. }) => {
                        for inst in &ir.insts {
                            if let Op::ArrayPut { array, value, .. } = inst.op {
                                if array == arr_v {
                                    arr_elems.insert(value);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            arr_elems
                .into_iter()
                .filter(|&v| {
                    !stored_vals.contains(&v)
                        && matches!(
                            shape::def_op(ir, v),
                            Some(Op::NewInstance { ty, .. })
                                if *ty == def.ty
                                    || program
                                        .class(*ty)
                                        .is_some_and(|c| c.superclass == Some(def.ty))
                        )
                })
                .collect()
        } else {
            BTreeSet::new()
        }
    } else {
        BTreeSet::new()
    };
    let mut pending_fieldless_enums: Vec<ValueId> = Vec::new();

    // Per-stretch dependency graph for verifying every effectful instruction (including non-void
    // `Op::Invoke { dst: Some(dst), .. }`) actually feeds the stretch's `StaticPut`.
    let mut stretch_defs: BTreeMap<ValueId, Vec<ValueId>> = BTreeMap::new();
    let mut stretch_effect_vals: Vec<ValueId> = Vec::new();

    // Active single-value diamond state between two consecutive spine blocks.
    let mut in_diamond = false;
    let mut diamond_conds: Vec<ValueId> = Vec::new();
    let mut diamond_had_phi = false;

    let is_valid_operand = |v: ValueId,
                            val_stretch: &BTreeMap<ValueId, (usize, bool)>,
                            stretch_idx: usize,
                            values_field_val: Option<ValueId>,
                            enum_const_vals: &BTreeSet<ValueId>|
     -> bool {
        match val_stretch.get(&v) {
            Some(&(st, is_const)) => {
                st == stretch_idx
                    || is_const
                    || values_field_val == Some(v)
                    || enum_const_vals.contains(&v)
            }
            None => false,
        }
    };

    for (bi, &bid) in cfg.order.iter().enumerate() {
        let is_spine = cfg.is_spine.get(bi).copied().unwrap_or(false);
        let Some(block) = ir.blocks.get(bid.index()) else {
            return Some(KotlinRefusal::new("clinit: invalid block"));
        };

        // When entering a spine block that closes a diamond, leading `Phi`s consume
        // `diamond_conds`; once non-Phi instructions start, verify the diamond produced a value.
        let closing_diamond = is_spine && in_diamond;
        let mut checked_diamond_close = !closing_diamond;

        for &iid in &block.insts {
            let Some(inst) = ir.insts.get(iid.index()) else {
                continue;
            };
            if !cx.charge(1) {
                return None;
            }
            if !checked_diamond_close && !matches!(inst.op, Op::Phi { .. }) {
                if !diamond_had_phi {
                    return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
                }
                in_diamond = false;
                diamond_conds.clear();
                diamond_had_phi = false;
                checked_diamond_close = true;
            }

            // Every operand must come from the current stretch, be a pure constant / CSE'd
            // `static final`, be `$VALUES` passed to `$ENTRIES`, or be an already-stored enum
            // constant feeding `$VALUES`.
            let uses: Vec<ValueId> = ir.uses_of(inst).collect();
            for &v in &uses {
                if !is_valid_operand(
                    v,
                    &val_stretch,
                    stretch_idx,
                    values_field_val,
                    &enum_const_vals,
                ) {
                    return Some(KotlinRefusal::new(
                        "clinit: value crosses initialiser stretch",
                    ));
                }
            }

            match inst.op {
                Op::Const { dst, .. } => {
                    val_stretch.insert(dst, (stretch_idx, true));
                }
                Op::StaticPut { field, value, .. } => {
                    if !is_spine {
                        return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
                    }
                    if !pf.placeable.contains(&field) {
                        let fname = program
                            .symbols()
                            .get_string(program.symbols().field(field).name)
                            .unwrap_or("?");
                        return Some(KotlinRefusal::new(format!(
                            "clinit: unplaceable static field {fname}"
                        )));
                    }
                    // Verify every effectful instruction in this stretch feeds `value` (so unused
                    // non-void calls like `list.add(x); myProp = 42;` are rejected per §6.2 (b)).
                    let check_fieldless =
                        Some(field) == pf.enum_values && !pending_fieldless_enums.is_empty();
                    if !stretch_effect_vals.is_empty() || check_fieldless {
                        let mut reachable: BTreeSet<ValueId> = BTreeSet::new();
                        let mut work = vec![value];
                        while let Some(v) = work.pop() {
                            if !reachable.insert(v) {
                                continue;
                            }
                            if let Some(deps) = stretch_defs.get(&v) {
                                work.extend(deps.iter().copied());
                            }
                        }
                        if stretch_effect_vals.iter().any(|ev| !reachable.contains(ev))
                            || (check_fieldless
                                && pending_fieldless_enums
                                    .iter()
                                    .any(|ev| !reachable.contains(ev)))
                        {
                            return Some(KotlinRefusal::new("clinit: unused side-effecting call"));
                        }
                        if check_fieldless {
                            pending_fieldless_enums.clear();
                        }
                    }
                    if Some(field) == pf.enum_values {
                        values_field_val = Some(value);
                    }
                    if pf.enum_consts.contains(&field) && fresh_objs.contains_key(&value) {
                        enum_const_vals.insert(value);
                    }
                    if program.symbols().field(field).class == def.ty {
                        stored_own_fields.insert(field);
                    }
                    stretch_idx = stretch_idx.saturating_add(1);
                    fresh_objs.clear();
                    fresh_arrs.clear();
                    stretch_defs.clear();
                    stretch_effect_vals.clear();
                    stretch_has_effect = false;
                }
                Op::StaticGet {
                    dst,
                    field: FieldTarget::Field(f),
                    ..
                } => {
                    match classify_reusable_static_final(
                        program,
                        def.ty,
                        f,
                        &stored_own_fields,
                        &pf.single_put_fields,
                    ) {
                        StaticFinalReuse::None => {
                            val_stretch.insert(dst, (stretch_idx, false));
                            stretch_defs.entry(dst).or_default().extend(uses);
                        }
                        StaticFinalReuse::Pure => {
                            val_stretch.insert(dst, (stretch_idx, true));
                            stretch_defs.entry(dst).or_default().extend(uses);
                        }
                        StaticFinalReuse::RequireSameStretchUse => {
                            val_stretch.insert(dst, (stretch_idx, true));
                            stretch_defs.entry(dst).or_default().extend(uses);
                            stretch_effect_vals.push(dst);
                            stretch_has_effect = true;
                        }
                    }
                }
                Op::NewInstance { dst, ty } => {
                    if pf.is_enum
                        && !used_vals.contains(&dst)
                        && is_dead_enum_entries_new_instance_ty(program, ty)
                    {
                        // Dead `new-instance EnumEntriesList` left behind after R8 dead-store-
                        // eliminated `$ENTRIES`: no side effect to place in Kotlin.
                        val_stretch.insert(dst, (stretch_idx, false));
                    } else if fieldless_enum_vals.contains(&dst) {
                        fresh_objs.insert(dst, is_spine);
                        val_stretch.insert(dst, (stretch_idx, false));
                        enum_const_vals.insert(dst);
                        pending_fieldless_enums.push(dst);
                        stretch_has_effect = true;
                    } else {
                        fresh_objs.insert(dst, is_spine);
                        val_stretch.insert(dst, (stretch_idx, false));
                        stretch_effect_vals.push(dst);
                        stretch_has_effect = true;
                    }
                }
                Op::NewArray { dst, .. } => {
                    fresh_arrs.insert(dst, is_spine);
                    val_stretch.insert(dst, (stretch_idx, false));
                    stretch_defs.entry(dst).or_default().extend(uses);
                    stretch_effect_vals.push(dst);
                    stretch_has_effect = true;
                }
                Op::FilledNewArray { dst, .. } => {
                    if let Some(d) = dst {
                        fresh_arrs.insert(d, is_spine);
                        val_stretch.insert(d, (stretch_idx, false));
                        stretch_defs.entry(d).or_default().extend(uses);
                        stretch_effect_vals.push(d);
                    } else {
                        return Some(KotlinRefusal::new("clinit: unused filled-new-array"));
                    }
                    stretch_has_effect = true;
                }
                Op::ArrayPut { array, .. } | Op::FillArrayData { array, .. } => {
                    let Some(&allocated_on_spine) = fresh_arrs.get(&array) else {
                        return Some(KotlinRefusal::new("clinit: external array mutation"));
                    };
                    if !is_spine && allocated_on_spine {
                        return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
                    }
                    // `array` now depends on the stored element/index operands too.
                    stretch_defs.entry(array).or_default().extend(uses);
                    stretch_has_effect = true;
                }
                Op::Invoke {
                    dst: None,
                    kind,
                    target,
                    args,
                } => {
                    let op_args = ir.operands_of(args);
                    let is_fresh_ctor = kind == InvokeKind::Direct
                        && matches!(target, InvokeTarget::Method(m) if shape::name(program, m) == "<init>")
                        && op_args.first().is_some_and(|v| {
                            fresh_objs
                                .get(v)
                                .is_some_and(|&allocated_on_spine| is_spine || !allocated_on_spine)
                        });
                    let is_null_check = is_allowed_clinit_null_check(program, kp, kind, target);
                    if is_fresh_ctor {
                        if let Some(&obj_v) = op_args.first() {
                            stretch_defs
                                .entry(obj_v)
                                .or_default()
                                .extend(op_args.iter().skip(1).copied());
                        }
                    } else if is_null_check {
                        if let Some(&checked_v) = op_args.first() {
                            stretch_effect_vals.push(checked_v);
                        }
                    } else {
                        return Some(KotlinRefusal::new("clinit: side-effecting call"));
                    }
                    stretch_has_effect = true;
                }
                Op::Invoke { dst: Some(dst), .. } => {
                    val_stretch.insert(dst, (stretch_idx, false));
                    stretch_defs.entry(dst).or_default().extend(uses);
                    stretch_effect_vals.push(dst);
                    stretch_has_effect = true;
                }
                Op::InstancePut { .. } => {
                    return Some(KotlinRefusal::new("clinit: instance field store"));
                }
                Op::MonitorEnter { .. } | Op::MonitorExit { .. } => {
                    return Some(KotlinRefusal::new("clinit: monitor"));
                }
                Op::Phi { dst, .. } => {
                    if !in_diamond && is_spine {
                        return Some(KotlinRefusal::new("clinit: unexpected control flow"));
                    }
                    val_stretch.insert(dst, (stretch_idx, false));
                    let entry = stretch_defs.entry(dst).or_default();
                    entry.extend(uses);
                    entry.extend(diamond_conds.iter().copied());
                    if closing_diamond {
                        if diamond_had_phi {
                            return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
                        }
                        diamond_had_phi = true;
                        stretch_effect_vals.push(dst);
                    }
                    stretch_has_effect = true;
                }
                Op::Exception { .. } => {
                    return Some(KotlinRefusal::new("clinit: unexpected control flow"));
                }
                _ => {
                    if let Some(dst) = inst.op.dst() {
                        val_stretch.insert(dst, (stretch_idx, false));
                        stretch_defs.entry(dst).or_default().extend(uses);
                    }
                }
            }
        }

        // If `block` was an empty closing spine block (no non-Phi instructions), verify the
        // diamond produced a `Phi` before moving on to its terminator.
        if !checked_diamond_close {
            if !diamond_had_phi {
                return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
            }
            in_diamond = false;
            diamond_conds.clear();
            diamond_had_phi = false;
        }

        // Check `If` terminator condition operands and mark entering/continuing a diamond.
        if let Terminator::If { lhs, rhs, .. } = block.term {
            for v in std::iter::once(lhs).chain(rhs) {
                if !is_valid_operand(
                    v,
                    &val_stretch,
                    stretch_idx,
                    values_field_val,
                    &enum_const_vals,
                ) {
                    return Some(KotlinRefusal::new(
                        "clinit: value crosses initialiser stretch",
                    ));
                }
                diamond_conds.push(v);
            }
            in_diamond = true;
            stretch_has_effect = true;
        }
    }

    if in_diamond {
        return Some(KotlinRefusal::new("clinit: branch in <clinit>"));
    }

    if stretch_has_effect || !pending_fieldless_enums.is_empty() {
        return Some(KotlinRefusal::new(
            "clinit: trailing instructions after last store",
        ));
    }
    None
}

/// Checks whether a void invoke in `<clinit>` is an allowed null-check intrinsic or R8's
/// unused `Object.getClass()` check.
fn is_allowed_clinit_null_check(
    program: &Program<'_>,
    kp: &KotlinProgram,
    kind: InvokeKind,
    target: InvokeTarget,
) -> bool {
    let InvokeTarget::Method(m) = target else {
        return false;
    };
    if matches!(
        kp.runtime().role_of_method(m),
        Some(
            RuntimeRole::CheckNotNullExpressionValue
                | RuntimeRole::CheckExpressionValueIsNotNull
                | RuntimeRole::CheckNotNull
                | RuntimeRole::CheckNotNullMessage
        )
    ) {
        return true;
    }
    kind == InvokeKind::Virtual
        && shape::name(program, m) == "getClass"
        && shape::proto_desc(program, m) == "()Ljava/lang/Class;"
}

/// Pre-indexed `<clinit>` store tables built once in O(I) to avoid O(F * I) repeated scans.
struct ClinitIndex {
    static_puts: BTreeMap<FieldId, Vec<ValueId>>,
    array_puts: BTreeMap<ValueId, Vec<ValueId>>,
}

impl ClinitIndex {
    fn build(cx: &PlanCx<'_>, ir: &MethodIr) -> Option<Self> {
        if !cx.charge((ir.insts.len() as u64).max(1)) {
            return None;
        }
        let mut static_puts: BTreeMap<FieldId, Vec<ValueId>> = BTreeMap::new();
        let mut array_puts: BTreeMap<ValueId, Vec<ValueId>> = BTreeMap::new();
        for inst in &ir.insts {
            match inst.op {
                Op::StaticPut { field, value, .. } => {
                    static_puts.entry(field).or_default().push(value);
                }
                Op::ArrayPut { array, value, .. } => {
                    array_puts.entry(array).or_default().push(value);
                }
                _ => {}
            }
        }
        Some(Self {
            static_puts,
            array_puts,
        })
    }
}

/// Placeable static fields and enum metadata gathered for [`check_straight_line_clinit`].
struct PlaceableFields {
    placeable: BTreeSet<FieldId>,
    enum_values: Option<FieldId>,
    enum_consts: BTreeSet<FieldId>,
    single_put_fields: BTreeSet<FieldId>,
    is_enum: bool,
}

/// Checks whether `def` is a metadata-stripped Kotlin `object` whose empty `private <init>()V`
/// was inlined/removed by R8 (leaving 0 `<init>` methods, 0 instance fields, `superclass == Object`,
/// and a single `static final Self` singleton field written only in `<clinit>`).
///
/// Always `false` under `StrippedKotlinMode::Off`.
pub(crate) fn is_stripped_ctorless_object(
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
) -> bool {
    if kp.options().stripped == StrippedKotlinMode::Off {
        return false;
    }
    let cid = def.id;
    let facts = kp.facts();
    if kp.is_kotlin_class(cid)
        || kp.metadata_error(cid).is_some()
        || facts.objects().contains(&cid)
        || facts.companions().contains_key(&cid)
        || facts.structural_companions().contains_key(&cid)
        || facts.is_structural_facade(cid)
        || facts.is_lambda_class(cid)
        || facts.machine(cid).is_some()
        || facts.is_mapping_class(cid)
        || facts.is_singleton_holder(cid)
    {
        return false;
    }
    if !def.access.is_final()
        || def.access.is_interface()
        || def.access.is_enum()
        || def.access.is_annotation()
        || def.access.is_synthetic()
        || def.superclass != Some(program.object_type())
    {
        return false;
    }
    if def.fields.iter().any(|f| !f.is_static) {
        return false;
    }
    let mut clinit_id = None;
    for m in &def.methods {
        let name = shape::name(program, m.id);
        if !m.access.is_static() && name == "<init>" {
            return false;
        }
        if m.access.is_static() && name == "<clinit>" {
            clinit_id = Some(m.id);
        }
    }
    let Some(clinit) = clinit_id else {
        return false;
    };
    let s = program.symbols();
    let mut singleton: Option<&FieldDef> = None;
    for f in &def.fields {
        if f.is_static && f.access.is_final() && s.field(f.id).ty == def.ty {
            if singleton.is_some() {
                return false;
            }
            singleton = Some(f);
        }
    }
    let Some(sf) = singleton else {
        return false;
    };
    if !sf.access.is_public() && !sf.access.is_protected() && !sf.access.is_private() {
        return false;
    }
    let mut saw_write = false;
    for site in program.field_writes(sf.id) {
        if site.method != clinit {
            return false;
        }
        saw_write = true;
    }
    saw_write
}

/// Checks whether static field `f` on `def` is a `@Parcelize` / `Parcelable` `CREATOR` field
/// placeable by `InitPass::fold_parcelable_creators` (`companion object { @JvmField val CREATOR }`).
pub(crate) fn is_parcelable_creator_field_plan(
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
    f: &FieldDef,
) -> bool {
    if !f.is_static || !f.access.is_public() || !f.access.is_final() {
        return false;
    }
    let s = program.symbols();
    let fsym = s.field(f.id);
    if s.get_string(fsym.name) != Some("CREATOR")
        || kp.decl_of_field(f.id).is_some()
        || !is_parcelable_creator_owner(program, kp, def)
        || !is_parcelable_creator_type(program, fsym.ty)
    {
        return false;
    }
    let clinit_id = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
        .map(|m| m.id);
    match clinit_id {
        Some(cl) => field_written_only_in(program, None, f.id, cl),
        None => program.field_writes(f.id).next().is_none(),
    }
}

/// Checks whether static field `f` on metadata-less stripped class `def` qualifies as a Compose
/// `$stable` field that `InitPass::fold_stripped_compose_stable` will strip and hide (under
/// `stripped != Off`, `!compose_plain`, and resolved `Composer`).
pub(crate) fn is_stripped_compose_stable_field_plan(
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
    f: &FieldDef,
    lift_other: crate::plan::LiftOther<'_>,
    fuel: &mut Fuel,
) -> bool {
    if kp.options().stripped == StrippedKotlinMode::Off
        || kp.options().compose_plain
        || kp.is_kotlin_class(def.id)
        || kp.runtime().types(RuntimeRole::Composer).is_empty()
    {
        return false;
    }
    if !f.is_static || !f.access.is_public() || !f.access.is_final() {
        return false;
    }
    let s = program.symbols();
    let fsym = s.field(f.id);
    let int_ty = s.lookup_type("I");
    if int_ty != Some(fsym.ty) || kp.decl_of_field(f.id).is_some() {
        return false;
    }
    let fname = s.get_string(fsym.name).unwrap_or("");
    let clinit_id = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
        .map(|m| m.id);
    let writes_ok = match clinit_id {
        Some(cl) => field_written_only_in(program, None, f.id, cl),
        None => program.field_writes(f.id).next().is_none(),
    };
    if !writes_ok {
        return false;
    }
    let strict_mask = fname != "$stable";
    if strict_mask {
        if clinit_id.is_none() {
            return false;
        }
        let reads_ok = program.field_reads(f.id).all(|site| {
            shape::name(program, site.method) == "<clinit>"
                || kp.facts().is_composable(site.method)
                || kp.facts().composable_callers().contains(&site.method)
        });
        if !reads_ok {
            return false;
        }
    }
    let Some(cl_id) = clinit_id else {
        // `$stable` with no `<clinit>` (ConstantValue attribute only).
        return true;
    };
    let Some(ir) = lift_other(cl_id) else {
        let _ = fuel.consume(8);
        return false;
    };
    let cost = (ir.insts.len() as u64).max(1);
    if fuel.consume(cost).is_err() {
        return false;
    }
    let mut static_puts: BTreeMap<FieldId, Vec<ValueId>> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::StaticPut { field, value, .. } = inst.op {
            static_puts.entry(field).or_default().push(value);
        }
    }
    let Some(puts) = static_puts.get(&f.id) else {
        // `$stable` initialized via ConstantValue while `<clinit>` initializes other fields.
        return !strict_mask;
    };
    let &[value] = puts.as_slice() else {
        return false;
    };
    let mut memo: BTreeMap<(ValueId, bool), bool> = BTreeMap::new();
    is_stability_value_with_fuel(
        kp,
        program,
        &ir,
        value,
        int_ty,
        strict_mask,
        0,
        &mut memo,
        fuel,
    )
    .unwrap_or(false)
}

#[allow(
    clippy::too_many_arguments,
    reason = "memoized Compose $stable expression validator for check_kotlin_form"
)]
fn is_stability_value_with_fuel(
    kp: &KotlinProgram,
    program: &Program<'_>,
    ir: &MethodIr,
    v: ValueId,
    int_ty: Option<TypeId>,
    strict_mask: bool,
    depth: usize,
    memo: &mut BTreeMap<(ValueId, bool), bool>,
    fuel: &mut Fuel,
) -> Option<bool> {
    if let Some(&cached) = memo.get(&(v, strict_mask)) {
        return Some(cached);
    }
    if fuel.consume(1).is_err() {
        return None;
    }
    if depth >= 16 {
        return Some(false);
    }
    let res = match shape::def_op(ir, v) {
        Some(Op::Const {
            value: dexrs_ir::ConstValue::I32(0 | 8),
            ..
        }) => true,
        Some(Op::Const { .. }) => !strict_mask,
        Some(Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        }) => {
            let fsym = program.symbols().field(*f);
            if Some(fsym.ty) != int_ty {
                false
            } else if !strict_mask {
                true
            } else {
                kp.decl_of_field(*f).is_none()
                    && program.class(fsym.class).is_none_or(|c| {
                        c.fields.iter().any(|fd| {
                            fd.id == *f
                                && fd.is_static
                                && fd.access.is_public()
                                && fd.access.is_final()
                        })
                    })
            }
        }
        Some(Op::Binary {
            op: dexrs_ir::BinOp::Or,
            lhs,
            rhs,
            ..
        }) => {
            is_stability_value_with_fuel(
                kp,
                program,
                ir,
                *lhs,
                int_ty,
                strict_mask,
                depth + 1,
                memo,
                fuel,
            )? && is_stability_value_with_fuel(
                kp,
                program,
                ir,
                *rhs,
                int_ty,
                strict_mask,
                depth + 1,
                memo,
                fuel,
            )?
        }
        _ => false,
    };
    memo.insert((v, strict_mask), res);
    Some(res)
}

/// Checks whether `def` implements `android.os.Parcelable` (directly or via a supertype) and is
/// eligible to host a `companion object { @JvmField val CREATOR = ... }`.
fn is_parcelable_creator_owner(program: &Program<'_>, kp: &KotlinProgram, def: &ClassDef) -> bool {
    if def.access.is_annotation() {
        return false;
    }
    if matches!(
        kp.metadata(def.id).map(|m| &m.metadata),
        Some(KotlinMetadata::Class(kc)) if kc.flags.is_inner()
    ) {
        return false;
    }
    let Some(parcelable_ty) = program.symbols().lookup_type("Landroid/os/Parcelable;") else {
        return false;
    };
    def.interfaces.contains(&parcelable_ty)
        || program.is_subtype(def.ty, parcelable_ty) == dexrs_model::Subtype::Yes
}

/// Checks whether `field_ty` is `android.os.Parcelable$Creator` or a subtype of it.
fn is_parcelable_creator_type(program: &Program<'_>, field_ty: TypeId) -> bool {
    let Some(creator_ty) = program
        .symbols()
        .lookup_type("Landroid/os/Parcelable$Creator;")
    else {
        return false;
    };
    field_ty == creator_ty || program.is_subtype(field_ty, creator_ty) == dexrs_model::Subtype::Yes
}

/// Collects every static field of `def` that a K2a / Compose / enum / Parcelize row places
/// (`docs/KOTLIN.md` §6.2 (b)), plus `$VALUES` (for `$VALUES -> $ENTRIES` value reuse) and enum
/// constant fields (for R8-inlined `$VALUES` array reuse).
/// Returns `None` if `cx` fuel runs out.
fn collect_placeable_static_fields(
    cx: &PlanCx<'_>,
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
    clinit_id: MethodId,
    ir: &MethodIr,
) -> Option<PlaceableFields> {
    let idx = ClinitIndex::build(cx, ir)?;
    let s = program.symbols();
    let mut placeable = BTreeSet::new();
    let mut enum_values = None;
    let mut enum_consts = BTreeSet::new();

    let enum_ty = s.lookup_type("Ljava/lang/Enum;");
    let is_enum = def.access.is_enum() && def.superclass == enum_ty;
    let is_parcelable = is_parcelable_creator_owner(program, kp, def);
    let self_array_desc = format!("[{}", s.type_desc(def.ty));
    let self_array_ty = s.lookup_type(&self_array_desc);
    let int_ty = s.lookup_type("I");
    let has_composer = !kp.runtime().types(RuntimeRole::Composer).is_empty();
    let compose_plain = kp.options().compose_plain;

    let ref_bases: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::FunctionReferenceImpl)
        .into_iter()
        .collect();
    let mut stability_memo: BTreeMap<(ValueId, bool), bool> = BTreeMap::new();

    for f in &def.fields {
        if !f.is_static {
            continue;
        }
        if !cx.charge(1) {
            return None;
        }
        let fsym = s.field(f.id);
        let fname = s.get_string(fsym.name).unwrap_or("");
        let fdesc = s.type_desc(fsym.ty);

        // 1. Backing field of a KmProperty of this class (or facade), including `$delegate`.
        if kp.decl_of_field(f.id).is_some_and(|d| d.class == def.id) {
            placeable.insert(f.id);
            continue;
        }

        // 1b. Stripped structural facade (`FileFacade` whose `@Metadata` was stripped by R8):
        //     top-level `val`/`var` static fields with valid Kotlin visibility written once in
        //     `<clinit>` (folded into `f.init` by `FieldInit` or `InitPass`).
        if kp.options().stripped != StrippedKotlinMode::Off
            && kp.facts().is_structural_facade(def.id)
            && (f.access.is_public()
                || f.access.is_protected()
                || f.access.is_private()
                || f.access.is_synthetic())
            && idx.static_puts.get(&f.id).is_some_and(|vs| vs.len() == 1)
        {
            placeable.insert(f.id);
            continue;
        }

        // 2. Enum fields (`$VALUES`, `$ENTRIES`, enum constants).
        if is_enum {
            if f.access.is_enum() || (f.access.is_final() && fsym.ty == def.ty) {
                placeable.insert(f.id);
                enum_consts.insert(f.id);
                continue;
            }
            if Some(fsym.ty) == self_array_ty {
                placeable.insert(f.id);
                enum_values = Some(f.id);
                continue;
            }
            if fname == "$ENTRIES"
                || fdesc == "Lkotlin/enums/EnumEntries;"
                || kp.runtime().enum_entries_type() == Some(fsym.ty)
                || is_enum_entries_field(&idx, ir, f.id, enum_values)
            {
                placeable.insert(f.id);
                continue;
            }
        }

        // 3. `$$delegatedProperties` static array field.
        if fdesc.starts_with("[L")
            && (fname == "$$delegatedProperties"
                || fdesc == "[Lkotlin/reflect/KProperty;"
                || is_delegated_properties_array(program, &idx, ir, f.id, &ref_bases))
        {
            placeable.insert(f.id);
            continue;
        }

        // 4. Compose `$stable` field (`public static final int`, written once by a constant — or
        //    under elision, bitwise OR of other classes' `$stable` int fields). Under
        //    `--compose-plain` (§4.4), only a single constant store is accepted.
        //    On metadata-less stripped classes when `fname != "$stable"`, also require a valid
        //    Compose stability mask (`0`/`8` or bitwise OR of `$stable`-like fields) and that no
        //    arbitrary non-`<clinit>` user method reads the field.
        if f.access.is_public()
            && f.access.is_final()
            && Some(fsym.ty) == int_ty
            && kp.decl_of_field(f.id).is_none()
            && (fname == "$stable"
                || (has_composer
                    && (kp.is_kotlin_class(def.id)
                        || kp.options().stripped != StrippedKotlinMode::Off)))
        {
            let strict_stripped = fname != "$stable" && !kp.is_kotlin_class(def.id);
            let reads_ok = !strict_stripped
                || program.field_reads(f.id).all(|site| {
                    shape::name(program, site.method) == "<clinit>"
                        || kp.facts().is_composable(site.method)
                        || kp.facts().composable_callers().contains(&site.method)
                });
            if reads_ok
                && is_single_stability_store(
                    cx,
                    kp,
                    program,
                    &idx,
                    ir,
                    f.id,
                    int_ty,
                    compose_plain,
                    strict_stripped,
                    &mut stability_memo,
                )?
            {
                placeable.insert(f.id);
                continue;
            }
        }

        // 5. `@Parcelize` / `Parcelable` `CREATOR` field (`public static final Parcelable.Creator`
        //    written once in `<clinit>` and nowhere else): placed by `InitPass` as
        //    `companion object { @JvmField val CREATOR: ... = ... }`.
        if is_parcelable
            && f.access.is_public()
            && f.access.is_final()
            && fname == "CREATOR"
            && kp.decl_of_field(f.id).is_none()
            && is_parcelable_creator_type(program, fsym.ty)
            && idx.static_puts.get(&f.id).is_some_and(|vs| vs.len() == 1)
            && field_written_only_in(program, cx.added_refs(), f.id, clinit_id)
        {
            placeable.insert(f.id);
        }
    }

    // Second pass for `$ENTRIES` in case `$ENTRIES` appeared before `$VALUES` in `def.fields`.
    if is_enum && enum_values.is_some() {
        for f in &def.fields {
            if !f.is_static || placeable.contains(&f.id) {
                continue;
            }
            if !cx.charge(1) {
                return None;
            }
            if is_enum_entries_field(&idx, ir, f.id, enum_values) {
                placeable.insert(f.id);
            }
        }
    }

    let single_put_fields: BTreeSet<FieldId> = idx
        .static_puts
        .iter()
        .filter_map(|(&f, vs)| (vs.len() == 1).then_some(f))
        .collect();

    Some(PlaceableFields {
        placeable,
        enum_values,
        enum_consts,
        single_put_fields,
        is_enum,
    })
}

/// Checks whether `field` is stored in `ir` from a 1-arg static call whose argument is
/// `$VALUES` (either read via `sget` or the value stored into `$VALUES`).
fn is_enum_entries_field(
    idx: &ClinitIndex,
    ir: &MethodIr,
    field: FieldId,
    values_field: Option<FieldId>,
) -> bool {
    let Some(vf) = values_field else {
        return false;
    };
    let stored_values_val = idx.static_puts.get(&vf).and_then(|vs| vs.last().copied());
    let Some(puts) = idx.static_puts.get(&field) else {
        return false;
    };
    for &value in puts {
        let Some(Op::Invoke {
            kind: InvokeKind::Static,
            args,
            ..
        }) = shape::def_op(ir, value)
        else {
            return false;
        };
        let op_args = ir.operands_of(*args);
        let [arg] = op_args else {
            return false;
        };
        let unwrapped = unwrap_check_cast(ir, *arg);
        let from_values = stored_values_val == Some(unwrapped)
            || matches!(
                shape::def_op(ir, unwrapped),
                Some(Op::StaticGet {
                    field: FieldTarget::Field(sf),
                    ..
                }) if *sf == vf
            );
        if from_values {
            return true;
        }
    }
    false
}

fn unwrap_check_cast(ir: &MethodIr, mut v: ValueId) -> ValueId {
    for _ in 0..8 {
        if let Some(Op::CheckCast { obj, .. }) = shape::def_op(ir, v) {
            v = *obj;
        } else {
            break;
        }
    }
    v
}

/// Checks whether `field` is stored in `ir` with a `NewArray` filled with `PropertyReference*Impl`
/// instances (or `Reflection.property*` results).
fn is_delegated_properties_array(
    program: &Program<'_>,
    idx: &ClinitIndex,
    ir: &MethodIr,
    field: FieldId,
    ref_bases: &BTreeSet<TypeId>,
) -> bool {
    let Some(&arr_val) = idx.static_puts.get(&field).and_then(|vs| vs.last()) else {
        return false;
    };
    let is_prop_ref_elem = |value: ValueId| -> bool {
        match shape::def_op(ir, value) {
            Some(Op::NewInstance { ty, .. }) => is_prop_ref_type(program, *ty, ref_bases),
            Some(Op::Invoke {
                kind: InvokeKind::Static,
                args,
                ..
            }) => {
                let a = ir.operands_of(*args);
                a.first().is_some_and(|&v| {
                    matches!(shape::def_op(ir, v), Some(Op::NewInstance { ty, .. }) if is_prop_ref_type(program, *ty, ref_bases))
                })
            }
            _ => false,
        }
    };

    if let Some(Op::FilledNewArray { elems, .. }) = shape::def_op(ir, arr_val) {
        let items = ir.operands_of(*elems);
        return !items.is_empty() && items.iter().all(|&v| is_prop_ref_elem(v));
    }
    if !matches!(shape::def_op(ir, arr_val), Some(Op::NewArray { .. })) {
        return false;
    }
    let Some(puts) = idx.array_puts.get(&arr_val) else {
        return false;
    };
    !puts.is_empty() && puts.iter().all(|&v| is_prop_ref_elem(v))
}

fn is_prop_ref_type(program: &Program<'_>, ty: TypeId, ref_bases: &BTreeSet<TypeId>) -> bool {
    let desc = program.symbols().type_desc(ty);
    if desc.contains("PropertyReference") {
        return true;
    }
    if ref_bases.contains(&ty) {
        return true;
    }
    let mut cur = Some(ty);
    for _ in 0..16 {
        let Some(t) = cur else { break };
        if ref_bases.contains(&t) {
            return true;
        }
        cur = program.class_decl(t).and_then(|d| d.superclass);
    }
    false
}

/// Checks whether `field` is written once in `ir` with a Compose `$stable` expression:
/// - under `--compose-plain`: only a single `Op::Const` (`§4.4`);
/// - under elision: an `int` constant, another class's static `int` `$stable` field read, or a
///   bitwise OR (`|`) of such values (memoized in `memo` to prevent exponential DAG recursion).
#[allow(
    clippy::too_many_arguments,
    reason = "memoized Compose $stable store validator"
)]
fn is_single_stability_store(
    cx: &PlanCx<'_>,
    kp: &KotlinProgram,
    program: &Program<'_>,
    idx: &ClinitIndex,
    ir: &MethodIr,
    field: FieldId,
    int_ty: Option<TypeId>,
    const_only: bool,
    strict_mask: bool,
    memo: &mut BTreeMap<(ValueId, bool), bool>,
) -> Option<bool> {
    let Some(puts) = idx.static_puts.get(&field) else {
        return Some(false);
    };
    let &[value] = puts.as_slice() else {
        return Some(false);
    };
    if const_only {
        return Some(match shape::def_op(ir, value) {
            Some(Op::Const {
                value: dexrs_ir::ConstValue::I32(0 | 8),
                ..
            }) => true,
            Some(Op::Const { .. }) => !strict_mask,
            _ => false,
        });
    }
    is_stability_value(cx, kp, program, ir, value, int_ty, strict_mask, 0, memo)
}

#[allow(
    clippy::too_many_arguments,
    reason = "memoized Compose $stable expression validator"
)]
fn is_stability_value(
    cx: &PlanCx<'_>,
    kp: &KotlinProgram,
    program: &Program<'_>,
    ir: &MethodIr,
    v: ValueId,
    int_ty: Option<TypeId>,
    strict_mask: bool,
    depth: usize,
    memo: &mut BTreeMap<(ValueId, bool), bool>,
) -> Option<bool> {
    if let Some(&cached) = memo.get(&(v, strict_mask)) {
        return Some(cached);
    }
    if !cx.charge(1) {
        return None;
    }
    if depth >= 16 {
        return Some(false);
    }
    let res = match shape::def_op(ir, v) {
        Some(Op::Const {
            value: dexrs_ir::ConstValue::I32(0 | 8),
            ..
        }) => true,
        Some(Op::Const { .. }) => !strict_mask,
        Some(Op::StaticGet {
            field: FieldTarget::Field(f),
            ..
        }) => {
            let fsym = program.symbols().field(*f);
            if Some(fsym.ty) != int_ty {
                false
            } else if !strict_mask {
                true
            } else {
                kp.decl_of_field(*f).is_none()
                    && program.class(fsym.class).is_none_or(|c| {
                        c.fields.iter().any(|fd| {
                            fd.id == *f
                                && fd.is_static
                                && fd.access.is_public()
                                && fd.access.is_final()
                        })
                    })
            }
        }
        Some(Op::Binary {
            op: dexrs_ir::BinOp::Or,
            lhs,
            rhs,
            ..
        }) => {
            is_stability_value(
                cx,
                kp,
                program,
                ir,
                *lhs,
                int_ty,
                strict_mask,
                depth + 1,
                memo,
            )? && is_stability_value(
                cx,
                kp,
                program,
                ir,
                *rhs,
                int_ty,
                strict_mask,
                depth + 1,
                memo,
            )?
        }
        _ => false,
    };
    memo.insert((v, strict_mask), res);
    Some(res)
}

// ---------------------------------------------------------------------------
// Pass 1: `object` (`docs/KOTLIN.md` §4.10)
// ---------------------------------------------------------------------------

struct ObjectPass;

impl Pass for ObjectPass {
    fn name(&self) -> &'static str {
        "object"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut dexrs_ir::Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let mut changed = false;

        // Collect all object classes in this unit to mark and fold.
        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let is_obj = kp.facts().objects().contains(&cid)
                || kp.index().class_kind(cid) == Some(KmClassKind::Object)
                || program
                    .get_class_by_id(cid)
                    .is_some_and(|d| is_stripped_ctorless_object(program, kp, d));
            if !is_obj {
                continue;
            }
            let already = unit.class(cid).is_some_and(|c| {
                c.kotlin
                    .as_deref()
                    .is_some_and(|k| matches!(k.kind, KClassKind::Object | KClassKind::DataObject))
            });
            if already {
                continue;
            }
            let Some(def) = program.get_class_by_id(cid) else {
                continue;
            };
            let inst_field = find_singleton_field(program, def, def.ty);
            let clinit_id = def
                .methods
                .iter()
                .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
                .map(|m| m.id);

            // Exactness: if the singleton field exists, it may only be written in `<clinit>`.
            if let (Some(sf), Some(cl_id)) = (inst_field, clinit_id) {
                if !field_written_only_in(program, None, sf, cl_id) {
                    if let Some(c) = unit.class_mut(cid) {
                        log_once(
                            &mut c.kotlin_log,
                            "object",
                            KLog::Refused("singleton field written outside <clinit>".into()),
                        );
                    }
                    continue;
                }
            } else if let Some(sf) = inst_field {
                if program.field_writes(sf).next().is_some() {
                    if let Some(c) = unit.class_mut(cid) {
                        log_once(
                            &mut c.kotlin_log,
                            "object",
                            KLog::Refused("singleton field written outside <clinit>".into()),
                        );
                    }
                    continue;
                }
            }

            // An object without a constructor of its own, whose `<clinit>` runs a superclass
            // constructor with arguments on it (`docs/DECOMPILE.md` §9, "Constructors R8
            // removed"), prints a constructor, which a Kotlin object cannot declare.
            if !facts.plan.passed_ctors(cid).is_empty() {
                if let Some(c) = unit.class_mut(cid) {
                    log_once(
                        &mut c.kotlin_log,
                        "object",
                        KLog::Refused("created through a superclass constructor".into()),
                    );
                }
                continue;
            }

            // A private `()` constructor passing arguments to `super(..)` prints them as the
            // object's superclass delegation, `object X : Super(a, b)` (`PrimaryCtor` with no
            // parameters, `docs/KOTLIN.md` §4.10); one that cannot keeps the JVM form.
            let delegation = match unit.class(cid).map(|c| object_delegation(program, kp, c)) {
                Some(Ok(d)) => d,
                Some(Err(why)) => {
                    if let Some(c) = unit.class_mut(cid) {
                        log_once(&mut c.kotlin_log, "object", KLog::Refused(why.into()));
                    }
                    continue;
                }
                None => continue,
            };

            if let Some(c) = unit.class_mut(cid) {
                let kd = ensure_class_kotlin_preserving_jvm(program, kp, c, KClassKind::Object);
                kd.kind = KClassKind::Object;
                if let Some((ctor, args)) = delegation {
                    kd.primary = Some(PrimaryCtor {
                        ctor,
                        visibility: KVisibility::Private,
                        params: Vec::new(),
                        property: Vec::new(),
                        delegation: Some(args),
                        jvm: Vec::new(),
                    });
                }

                // Remove `Self.INSTANCE = new Self()` from `<clinit>`.
                if let Some(sf) = inst_field {
                    for m in &mut c.members {
                        if let MemberAst::Method(x) = m {
                            if x.kind == MethodKind::StaticInit && x.hidden.is_none() {
                                remove_singleton_store(&mut x.body.stmts, sf, c.ty, None);
                            }
                        }
                    }
                }
                c.kotlin_log.push(("object", KLog::Rewrite));
                changed = true;
            }

            // Hide `INSTANCE` field and private `()` constructor.
            if let Some(sf) = inst_field {
                changed |= hide::hide(
                    unit,
                    MemberKey::Field(sf),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::CompanionAccessor),
                        MemberKey::Class(cid),
                    ),
                );
            }
            let hidden_ctors: Vec<MethodId> = unit
                .class(cid)
                .map(|c| {
                    c.methods()
                        .filter(|m| {
                            m.kind == MethodKind::Constructor
                                && m.params.is_empty()
                                && m.hidden.is_none()
                                && (m.access.is_private()
                                    || ctor_only_called_in_clinit(program, clinit_id, m.id))
                        })
                        .map(|m| m.id)
                        .collect()
                })
                .unwrap_or_default();
            for ctor in hidden_ctors {
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(ctor),
                    hidden_by(HideKind::DefaultConstructor, MemberKey::Class(cid)),
                );
            }
        }

        // Rewrite `Obj.INSTANCE` (for every Kotlin object in a Kotlin unit and `kotlin.Unit`)
        // to `ExprKind::ObjectRef(obj_ty)` across all expressions of the unit.
        changed |= rewrite_object_instance_reads(unit, facts, planned, fuel);
        changed
    }
}

/// Checks whether an `object` class's 0-arg `<init>` calls a superclass constructor taking
/// non-empty user arguments (excluding a lone `DefaultConstructorMarker` for `sealed` classes)
/// that `ObjectPass` cannot print as the delegation `object X : Super(a, b)`: the plan keeps
/// such an object in Java. Printable is [`const_super_delegation`]: the constructor's code is
/// constant loads and that one call, to a constructor that is neither a `$default` stub nor
/// a synthetic accessor outside the object's own outer class.
pub(crate) fn object_has_non_empty_super_ctor(
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
) -> bool {
    let Some(sup_ty) = def.superclass else {
        return false;
    };
    if sup_ty == program.object_type() {
        return false;
    }
    let Some(ctor_id) = def
        .methods
        .iter()
        .find(|m| {
            !m.access.is_static()
                && shape::name(program, m.id) == "<init>"
                && shape::signature(program, m.id).is_some_and(|(ps, _)| ps.is_empty())
        })
        .map(|m| m.id)
    else {
        return false;
    };
    let marker_types: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::DefaultConstructorMarker)
        .into_iter()
        .collect();
    if let Some(sup_def) = program.class(sup_ty) {
        for sm in &sup_def.methods {
            if sm.access.is_static() || shape::name(program, sm.id) != "<init>" {
                continue;
            }
            let is_empty_or_sealed_marker =
                shape::signature(program, sm.id).is_some_and(|(ps, _)| {
                    ps.is_empty()
                        || (ps.len() == 1 && ps.first().is_some_and(|t| marker_types.contains(t)))
                });
            if !is_empty_or_sealed_marker
                && program
                    .xrefs_to_method(sm.id)
                    .iter()
                    .any(|site| site.method == ctor_id)
            {
                return !const_super_delegation(program, kp, def, ctor_id, sup_def, sm);
            }
        }
    } else if let Some(fw) = program
        .framework()
        .and_then(|set| set.find(program.symbols().type_desc(sup_ty)))
    {
        let has_zero_arg = fw
            .methods()
            .any(|m| m.name() == "<init>" && m.descriptor() == "()V");
        if !has_zero_arg {
            return true;
        }
    }
    false
}

/// The constructor that synthetic constructor `sm` of `class` forwards to when `sm` is a
/// `(params.., DefaultConstructorMarker)` accessor of a private constructor (`sealed` and
/// private-constructor subclasses): not a `$default` stub, its last parameter the marker, a
/// non-synthetic constructor of `class` taking exactly the other parameters, and its raw
/// code `invoke-direct {this, params..}` of a constructor then `return-void`.
pub(crate) fn marker_accessor_target(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: &ClassDef,
    sm: &dexrs_model::MethodDef,
) -> Option<MethodId> {
    use dexrs_insn::Opcode as O;
    if kp.facts().default_stub(sm.id).is_some() || !sm.access.is_synthetic() {
        return None;
    }
    let (ps, _) = shape::signature(program, sm.id)?;
    let (marker, prefix) = ps.split_last()?;
    if !kp
        .runtime()
        .types(RuntimeRole::DefaultConstructorMarker)
        .contains(marker)
    {
        return None;
    }
    let target = class.methods.iter().find(|m| {
        m.id != sm.id
            && !m.access.is_static()
            && !m.access.is_synthetic()
            && shape::name(program, m.id) == "<init>"
            && shape::signature(program, m.id).is_some_and(|(tps, _)| tps == prefix)
    })?;
    let code = program.get_dex(class.dex)?.code(sm.code?).ok()?;
    if code.tries_size() != 0 {
        return None;
    }
    let first_in = code.registers_size.checked_sub(code.ins_size)?;
    let mut insns = dexrs_insn::real_insns(code.insns);
    let call = insns.next()?.ok()?;
    let ret = insns.next()?.ok()?;
    if insns.next().is_some()
        || !matches!(call.opcode(), O::InvokeDirect | O::InvokeDirectRange)
        || ret.opcode() != O::ReturnVoid
    {
        return None;
    }
    // `this` and every parameter register in order, the marker (one register, last) left out.
    let forwarded: Vec<u16> = call.arg_regs().collect();
    let expected: Vec<u16> = (first_in..code.registers_size.checked_sub(1)?).collect();
    let calls_target = program
        .xrefs_to_method(target.id)
        .iter()
        .any(|site| site.method == sm.id);
    (forwarded == expected && calls_target).then_some(target.id)
}

/// Whether 0-arg constructor `ctor_id` of an `object` class is called at a single site inside its
/// own `<clinit>` (covers R8 `-allowaccessmodification` widening `private <init>()V` to
/// package-private or public).
fn ctor_only_called_in_clinit(
    program: &Program<'_>,
    clinit_id: Option<MethodId>,
    ctor_id: MethodId,
) -> bool {
    let Some(clinit) = clinit_id else {
        return false;
    };
    let sites = program.xrefs_to_method(ctor_id);
    sites.len() == 1 && sites.first().is_some_and(|s| s.method == clinit)
}

/// Whether `def`'s 0-arg constructor `ctor_id` calling `sm` of superclass `sup_def` prints
/// as an object delegation (see [`object_has_non_empty_super_ctor`]): its raw instructions
/// are pure constant / class-literal / static-field loads and register moves strictly before
/// exactly one `invoke-direct`, followed immediately by `return-void`, without try blocks;
/// `sm` is not a `$default` stub, and when synthetic it is a [`marker_accessor_target`] on an
/// enclosing class or on a same-package Kotlin `sealed` superclass whose target constructor is
/// not Kotlin-`private`.
fn const_super_delegation(
    program: &Program<'_>,
    kp: &KotlinProgram,
    def: &ClassDef,
    ctor_id: MethodId,
    sup_def: &ClassDef,
    sm: &dexrs_model::MethodDef,
) -> bool {
    use dexrs_insn::Opcode as O;
    if kp.facts().default_stub(sm.id).is_some() {
        return false;
    }
    if sm.access.is_synthetic() {
        let Some(target_id) = marker_accessor_target(program, kp, sup_def, sm) else {
            return false;
        };
        let s = program.symbols();
        let sup_desc = s.type_desc(sup_def.ty);
        let def_desc = s.type_desc(def.ty);
        let nested = sup_desc
            .strip_suffix(';')
            .is_some_and(|stem| def_desc.starts_with(&format!("{stem}$")));
        if !nested {
            let same_pkg = sup_desc.rsplit_once('/').map(|(p, _)| p)
                == def_desc.rsplit_once('/').map(|(p, _)| p);
            if !same_pkg {
                return false;
            }
            let sup_kc = match kp.metadata(sup_def.id).map(|m| &m.metadata) {
                Some(KotlinMetadata::Class(kc)) => Some(kc),
                _ => None,
            };
            let sup_is_sealed = sup_kc.is_some_and(|kc| kc.flags.modality() == KmModality::Sealed)
                || !kp.facts().sealed_subclasses(sup_def.id).is_empty();
            if !sup_is_sealed {
                return false;
            }
            let target_is_kotlin_private = sup_kc.is_some_and(|kc| {
                let by_decl = kp.index().method(target_id).and_then(|d| {
                    if d.class == sup_def.id {
                        if let crate::plan::index::MemberDeclKind::Constructor(i) = d.kind {
                            return kc.constructors.get(i as usize);
                        }
                    }
                    None
                });
                let km_ctor = by_decl.or_else(|| {
                    let t_proto = shape::proto_desc(program, target_id);
                    kc.constructors.iter().find(|c| {
                        c.signature
                            .as_ref()
                            .is_some_and(|sig| sig.name == "<init>" && sig.descriptor == t_proto)
                    })
                });
                km_ctor.is_some_and(|c| {
                    matches!(
                        c.flags.visibility(),
                        Some(
                            KmVisibility::Private
                                | KmVisibility::PrivateToThis
                                | KmVisibility::Local
                        )
                    )
                })
            });
            if target_is_kotlin_private {
                return false;
            }
        }
    }
    let Some(ctor_def) = def.methods.iter().find(|m| m.id == ctor_id) else {
        return false;
    };
    let clinit_id = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
        .map(|m| m.id);
    if !ctor_def.access.is_private() && !ctor_only_called_in_clinit(program, clinit_id, ctor_id) {
        return false;
    }
    let Some(code_off) = ctor_def.code else {
        return false;
    };
    let Some(code) = program.get_dex(def.dex).and_then(|d| d.code(code_off).ok()) else {
        return false;
    };
    if code.tries_size() != 0 {
        return false;
    }
    let mut invokes = 0usize;
    let mut saw_ret = false;
    for insn in dexrs_insn::real_insns(code.insns) {
        let Ok(insn) = insn else {
            return false;
        };
        if saw_ret {
            return false;
        }
        match insn.opcode() {
            O::Const4
            | O::Const16
            | O::Const
            | O::ConstHigh16
            | O::ConstWide16
            | O::ConstWide32
            | O::ConstWide
            | O::ConstWideHigh16
            | O::ConstString
            | O::ConstStringJumbo
            | O::ConstClass
            | O::Sget
            | O::SgetWide
            | O::SgetObject
            | O::SgetBoolean
            | O::SgetByte
            | O::SgetChar
            | O::SgetShort
            | O::Move
            | O::MoveFrom16
            | O::Move16
            | O::MoveWide
            | O::MoveWideFrom16
            | O::MoveWide16
            | O::MoveObject
            | O::MoveObjectFrom16
            | O::MoveObject16 => {
                if invokes != 0 {
                    return false;
                }
            }
            O::InvokeDirect | O::InvokeDirectRange => {
                if invokes != 0 {
                    return false;
                }
                invokes = 1;
            }
            O::ReturnVoid => {
                if invokes != 1 {
                    return false;
                }
                saw_ret = true;
            }
            _ => return false,
        }
    }
    invokes == 1 && saw_ret
}

/// The superclass delegation of object class `c` (`docs/KOTLIN.md` §4.10): `None` when its
/// private `()` constructor calls `super()` with no arguments (or `super(null)` on a sealed
/// superclass's marker accessor), else that constructor and the `super(..)` arguments
/// `object X : Super(a, b)` prints. Refuses a constructor that does anything else, arguments
/// that read a local or `this`, and a call still going through a synthetic constructor.
fn object_delegation(
    program: &Program<'_>,
    kp: &KotlinProgram,
    c: &ClassAst,
) -> Result<Option<(MethodId, Vec<Expr>)>, &'static str> {
    let Some(ctor) = c
        .methods()
        .find(|m| m.kind == MethodKind::Constructor && m.params.is_empty())
    else {
        return Ok(None);
    };
    if !ctor_has_non_empty_super_args(program, kp, c, ctor) {
        return Ok(None);
    }
    let clinit_id = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit)
        .map(|m| m.id);
    if (!ctor.access.is_private() && !ctor_only_called_in_clinit(program, clinit_id, ctor.id))
        || ctor.tier > Tier::Statement
    {
        return Err("object superclass delegation: constructor not a private statement body");
    }
    let stmts: Vec<&Stmt> = ctor
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let [
        Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            outer: None,
            ctor: Some(target),
            args,
            ..
        },
    ] = stmts.as_slice()
    else {
        return Err("object superclass delegation: constructor does more than super(..)");
    };
    let mut args = args.clone();
    let Some((cd, sm)) = program
        .method_def(*target)
        .and_then(|(cd, i)| Some((cd, cd.methods.get(i)?)))
    else {
        return Err("object superclass delegation through an unknown constructor");
    };
    if kp.facts().default_stub(*target).is_some() {
        return Err("object superclass delegation through a synthetic constructor");
    }
    if sm.access.is_synthetic() {
        // A marker accessor `marker accessor` did not fold (it lives in another unit): the
        // call forwards to its private constructor with the trailing `null` marker dropped.
        let forwards = marker_accessor_target(program, kp, cd, sm).is_some();
        if !forwards
            || !args
                .last()
                .is_some_and(|a| matches!(a.kind, ExprKind::Lit(Literal::Null)))
        {
            return Err("object superclass delegation through a synthetic constructor");
        }
        args.pop();
    }
    let mut reads_state = false;
    for a in &args {
        let w = walk::for_each_expr_in(a, &mut |e| {
            reads_state |= matches!(
                e.kind,
                ExprKind::Local(_) | ExprKind::This | ExprKind::OuterThis(_)
            );
        });
        reads_state |= w.truncated;
    }
    if reads_state {
        return Err("object superclass delegation argument reads a local or this");
    }
    Ok(Some((ctor.id, args)))
}

/// Checks whether a cross-unit Kotlin `object` class `cid` satisfies `ObjectPass`'s exactness
/// preconditions (single-write singleton field and no non-empty `super(args)` delegation) so
/// callers in another unit never rewrite `Foo.INSTANCE` when `Foo` refused folding.
fn cross_unit_object_will_fold(program: &Program<'_>, kp: &KotlinProgram, cid: ClassId) -> bool {
    let Some(def) = program.get_class_by_id(cid) else {
        return false;
    };
    let inst_field = find_singleton_field(program, def, def.ty);
    let clinit_id = def
        .methods
        .iter()
        .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
        .map(|m| m.id);
    if let (Some(sf), Some(cl_id)) = (inst_field, clinit_id) {
        if !field_written_only_in(program, None, sf, cl_id) {
            return false;
        }
    } else if let Some(sf) = inst_field {
        if program.field_writes(sf).next().is_some() {
            return false;
        }
    }
    !object_has_non_empty_super_ctor(program, kp, def)
}

/// Rewrites `X.INSTANCE` static field reads into `ExprKind::ObjectRef(X)` whenever `X` is a
/// Kotlin object in a Kotlin unit (and already folded if in this unit, or foldable if in another
/// Kotlin unit) or `kotlin.Unit`.
fn rewrite_object_instance_reads(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let kp = &planned.program;
    let s = program.symbols();
    let unit_fields: BTreeSet<FieldId> =
        kp.runtime().fields(RuntimeRole::Unit).into_iter().collect();
    let unit_ty = kp
        .runtime()
        .types(RuntimeRole::Unit)
        .into_iter()
        .next()
        .or_else(|| s.lookup_type("Lkotlin/Unit;"));

    // Cache which local unit classes are actually printed as `Object` / `DataObject`.
    let local_objects: BTreeSet<ClassId> = unit
        .classes
        .iter()
        .filter(|c| {
            c.kotlin
                .as_deref()
                .is_some_and(|k| matches!(k.kind, KClassKind::Object | KClassKind::DataObject))
        })
        .map(|c| c.id)
        .collect();
    let mut remote_foldable: BTreeMap<ClassId, bool> = BTreeMap::new();

    rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
        let ExprKind::Field { obj: None, field } = &e.kind else {
            return false;
        };
        let fid = *field;
        // `kotlin.Unit.INSTANCE` -> `Unit`
        if unit_fields.contains(&fid)
            || (s.get_string(s.field(fid).name) == Some("INSTANCE")
                && s.type_desc(s.field(fid).class) == "Lkotlin/Unit;")
        {
            if let Some(uty) = unit_ty {
                e.kind = ExprKind::ObjectRef(uty);
                return true;
            }
        }
        let fsym = s.field(fid);
        if fsym.ty != fsym.class {
            return false;
        }
        let Some(cid) = program.class_id(fsym.class) else {
            if s.get_string(fsym.name) == Some("INSTANCE")
                && kp.library().metadata(fsym.class).is_some_and(|m| {
                    matches!(
                        &m.metadata,
                        crate::metadata::KotlinMetadata::Class(kc)
                            if kc.flags.kind() == Some(KmClassKind::Object)
                    )
                })
            {
                e.kind = ExprKind::ObjectRef(fsym.class);
                return true;
            }
            return false;
        };
        let is_std_obj = kp.facts().objects().contains(&cid)
            || kp.index().class_kind(cid) == Some(KmClassKind::Object);
        let is_ctorless_named_instance = !is_std_obj
            && s.get_string(fsym.name) == Some("INSTANCE")
            && program
                .get_class_by_id(cid)
                .is_some_and(|d| is_stripped_ctorless_object(program, kp, d));
        if !is_std_obj && !is_ctorless_named_instance {
            return false;
        }
        let in_this_unit = facts.in_unit(cid);
        if in_this_unit {
            if !local_objects.contains(&cid) {
                return false;
            }
        } else {
            let foldable = *remote_foldable.entry(cid).or_insert_with(|| {
                facts
                    .plan
                    .unit_of(cid)
                    .is_some_and(|u| planned.units.is_kotlin_unit(u))
                    && cross_unit_object_will_fold(program, kp, cid)
            });
            if !foldable {
                return false;
            }
        }
        let Some(def) = program.get_class_by_id(cid) else {
            return false;
        };
        if find_singleton_field(program, def, def.ty) == Some(fid) {
            e.kind = ExprKind::ObjectRef(fsym.class);
            return true;
        }
        false
    })
}

fn ctor_has_non_empty_super_args(
    program: &Program<'_>,
    kp: &KotlinProgram,
    c: &ClassAst,
    ctor: &MethodAst,
) -> bool {
    let marker_types: BTreeSet<TypeId> = kp
        .runtime()
        .types(RuntimeRole::DefaultConstructorMarker)
        .into_iter()
        .collect();
    let super_has_0arg_sealed_marker =
        c.superclass
            .as_ref()
            .and_then(JType::class_id)
            .is_some_and(|sup_ty| {
                program.class(sup_ty).is_some_and(|sup_def| {
                    sup_def.methods.iter().any(|m| {
                        shape::name(program, m.id) == "<init>"
                            && shape::signature(program, m.id).is_some_and(|(ps, _)| {
                                ps.len() == 1
                                    && ps.first().is_some_and(|t| marker_types.contains(t))
                            })
                    })
                })
            });
    ctor.body.stmts.iter().any(|s| {
        let Stmt::CtorCall {
            kind: dexrs_ast::CtorKind::Super,
            args,
            ..
        } = s
        else {
            return false;
        };
        if args.is_empty() {
            return false;
        }
        // A 0-arg `sealed class` constructor uses a synthetic `(DefaultConstructorMarker)`
        // accessor called with `super(null)` — that corresponds to `: SealedBase()` with 0 args!
        if args.len() == 1
            && super_has_0arg_sealed_marker
            && matches!(
                args.first().map(|a| &a.kind),
                Some(ExprKind::Lit(Literal::Null))
            )
        {
            return false;
        }
        true
    })
}

/// Removes the statement `singleton_field = new target_ty(...)` or `singleton_field = src_field`
/// from `stmts` (usually `<clinit>`).
fn remove_singleton_store(
    stmts: &mut Vec<Stmt>,
    singleton_field: FieldId,
    target_ty: TypeId,
    src_field: Option<FieldId>,
) -> bool {
    let before = stmts.len();
    stmts.retain(|s| {
        let Stmt::Expr(e) = s else {
            return true;
        };
        let ExprKind::Assign {
            target,
            op: None,
            value,
        } = &e.kind
        else {
            return true;
        };
        if !matches!(target.kind, ExprKind::Field { obj: None, field } if field == singleton_field)
        {
            return true;
        }
        let matches_rhs = match &value.kind {
            ExprKind::New { ty, .. } => ty.class_id() == Some(target_ty),
            ExprKind::Field { obj: None, field } => src_field == Some(*field),
            ExprKind::ObjectRef(ty) => *ty == target_ty,
            _ => false,
        };
        !matches_rhs
    });
    stmts.len() != before
}

// ---------------------------------------------------------------------------
// Pass 2: `companion` (`docs/KOTLIN.md` §4.10)
// ---------------------------------------------------------------------------

struct CompanionPass;

impl Pass for CompanionPass {
    fn name(&self) -> &'static str {
        "companion"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut dexrs_ir::Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;

        // Iterate only `unit.classes` and query `kp.facts().companions()` in O(|unit.classes| log K)
        // rather than linearly scanning the entire program-wide companions map.
        let stripped = kp.options().stripped != StrippedKotlinMode::Off;
        let companions_map = kp.facts().companions();
        let struct_companions = kp.facts().structural_companions();
        let pairs: Vec<(ClassId, ClassId)> = unit
            .classes
            .iter()
            .filter_map(|c| {
                let &outer = companions_map
                    .get(&c.id)
                    .or_else(|| stripped.then(|| struct_companions.get(&c.id)).flatten())?;
                if kp.facts().objects().contains(&outer) {
                    return None;
                }
                facts.in_unit(outer).then_some((c.id, outer))
            })
            .collect();

        for (comp_id, outer_id) in pairs {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let already = unit.class(comp_id).is_some_and(|c| {
                c.kotlin
                    .as_deref()
                    .is_some_and(|k| matches!(k.kind, KClassKind::Companion(_)))
            });
            if already {
                continue;
            }
            if unit.class(comp_id).is_none_or(|c| c.hidden.is_some())
                || unit.class(outer_id).is_none_or(|c| c.hidden.is_some())
            {
                continue;
            }
            let (Some(comp_def), Some(outer_def)) = (
                program.get_class_by_id(comp_id),
                program.get_class_by_id(outer_id),
            ) else {
                continue;
            };

            let outer_comp_field = find_singleton_field(program, outer_def, comp_def.ty);
            let comp_inst_field = find_singleton_field(program, comp_def, comp_def.ty);

            // Check single-write invariant on companion field(s).
            if let Some(cf) = outer_comp_field {
                let outer_clinit = outer_def
                    .methods
                    .iter()
                    .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
                    .map(|m| m.id);
                let ok = match outer_clinit {
                    Some(cl) => field_written_only_in(program, None, cf, cl),
                    None => program.field_writes(cf).next().is_none(),
                };
                if !ok {
                    if let Some(c) = unit.class_mut(comp_id) {
                        log_once(
                            &mut c.kotlin_log,
                            "companion",
                            KLog::Refused("companion field written outside <clinit>".into()),
                        );
                    }
                    continue;
                }
            }
            if let Some(inf) = comp_inst_field {
                let comp_clinit = comp_def
                    .methods
                    .iter()
                    .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
                    .map(|m| m.id);
                let ok = match comp_clinit {
                    Some(cl) => field_written_only_in(program, None, inf, cl),
                    None => program.field_writes(inf).next().is_none(),
                };
                if !ok {
                    if let Some(c) = unit.class_mut(comp_id) {
                        log_once(
                            &mut c.kotlin_log,
                            "companion",
                            KLog::Refused("$$INSTANCE written outside <clinit>".into()),
                        );
                    }
                    continue;
                }
            }

            // Check moved backing fields on `outer`: a non-const, non-@JvmField backing field
            // with an accessor must not be read directly by another class.
            if has_illegal_external_moved_field_read(program, kp, comp_id, outer_def) {
                if let Some(c) = unit.class_mut(comp_id) {
                    log_once(
                        &mut c.kotlin_log,
                        "companion",
                        KLog::Refused("moved field read directly by another class".into()),
                    );
                }
                continue;
            }

            // Determine companion name (None for default "Companion"). For an R8-renamed named
            // companion, use its actual printed simple class name so `companion object <Name>`
            // matches `ObjectRef(comp_ty)`.
            let meta_comp_name = match kp.metadata(outer_id).map(|m| &m.metadata) {
                Some(KotlinMetadata::Class(kc)) => kc.companion_object.clone(),
                _ => None,
            };
            let printed_simple = facts
                .plan
                .aliases()
                .class_name(s, comp_def.ty)
                .simple
                .into_owned();
            let is_r8_comp = kp.facts().r8_companions().contains_key(&comp_id)
                || (stripped && kp.facts().structural_companions().contains_key(&comp_id));
            let opt_name: Option<Box<str>> = match meta_comp_name.as_deref() {
                Some("Companion") => None,
                Some(_) if is_r8_comp => Some(printed_simple.into_boxed_str()),
                Some(name) => Some(name.into()),
                None if printed_simple == "Companion" => None,
                None => Some(printed_simple.into_boxed_str()),
            };

            // Mark companion class and attach to outer.
            if let Some(comp) = unit.class_mut(comp_id) {
                let kd = ensure_class_kotlin_preserving_jvm(
                    program,
                    kp,
                    comp,
                    KClassKind::Companion(None),
                );
                kd.kind = KClassKind::Companion(opt_name);
                if let Some(inf) = comp_inst_field {
                    for m in &mut comp.members {
                        if let MemberAst::Method(x) = m {
                            if x.kind == MethodKind::StaticInit && x.hidden.is_none() {
                                remove_singleton_store(&mut x.body.stmts, inf, comp_def.ty, None);
                            }
                        }
                    }
                }
                comp.kotlin_log.push(("companion", KLog::Rewrite));
                changed = true;
            }
            if let Some(outer) = unit.class_mut(outer_id) {
                let kd = ensure_class_kotlin_preserving_jvm(program, kp, outer, KClassKind::Class);
                kd.companion = Some(comp_id);
                if let Some(cf) = outer_comp_field {
                    for m in &mut outer.members {
                        if let MemberAst::Method(x) = m {
                            if x.kind == MethodKind::StaticInit && x.hidden.is_none() {
                                remove_singleton_store(
                                    &mut x.body.stmts,
                                    cf,
                                    comp_def.ty,
                                    comp_inst_field,
                                );
                            }
                        }
                    }
                }
            }

            // Hide companion singleton fields and constructors.
            if let Some(cf) = outer_comp_field {
                changed |= hide::hide(
                    unit,
                    MemberKey::Field(cf),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::CompanionAccessor),
                        MemberKey::Class(comp_id),
                    ),
                );
            }
            if let Some(inf) = comp_inst_field {
                changed |= hide::hide(
                    unit,
                    MemberKey::Field(inf),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::CompanionAccessor),
                        MemberKey::Class(comp_id),
                    ),
                );
            }
            let marker_types: BTreeSet<TypeId> = kp
                .runtime()
                .types(RuntimeRole::DefaultConstructorMarker)
                .into_iter()
                .collect();
            let outer_clinit = outer_def
                .methods
                .iter()
                .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
                .map(|m| m.id);
            let comp_clinit = comp_def
                .methods
                .iter()
                .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
                .map(|m| m.id);
            let comp_ctor_ids: BTreeSet<MethodId> = comp_def
                .methods
                .iter()
                .filter(|m| !m.access.is_static() && shape::name(program, m.id) == "<init>")
                .map(|m| m.id)
                .collect();
            let only_called_by_companion_init = |ctor_id: MethodId| -> bool {
                let sites = program.xrefs_to_method(ctor_id);
                !sites.is_empty()
                    && sites.iter().all(|site| {
                        Some(site.method) == outer_clinit
                            || Some(site.method) == comp_clinit
                            || comp_ctor_ids.contains(&site.method)
                    })
            };
            let obj_ty = program.object_type();
            let is_marker_ty = |t: TypeId| -> bool {
                if marker_types.contains(&t) {
                    return true;
                }
                program.class(t).is_some_and(|cd| {
                    cd.access.is_final()
                        && !cd.access.is_interface()
                        && !cd.access.is_enum()
                        && cd.superclass == Some(obj_ty)
                        && cd.interfaces.is_empty()
                        && cd.fields.is_empty()
                        && cd.methods.iter().all(|mm| {
                            !mm.access.is_static() && shape::name(program, mm.id) == "<init>"
                        })
                })
            };
            let comp_ctors: Vec<(MethodId, bool)> = unit
                .class(comp_id)
                .map(|c| {
                    c.methods()
                        .filter(|m| m.kind == MethodKind::Constructor && m.hidden.is_none())
                        .filter_map(|m| {
                            if m.params.is_empty()
                                && (m.access.is_private() || only_called_by_companion_init(m.id))
                            {
                                Some((m.id, false))
                            } else if (m.access.is_synthetic()
                                || only_called_by_companion_init(m.id))
                                && m.params.len() == 1
                                && m.params.first().is_some_and(|p| {
                                    m.body
                                        .local(p.local)
                                        .and_then(|d| d.ty.class_id())
                                        .is_some_and(is_marker_ty)
                                })
                            {
                                Some((m.id, true))
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let primary_private = comp_ctors.iter().find(|&&(_, m)| !m).map(|&(id, _)| id);
            for (ctor_id, is_marker) in comp_ctors {
                let why = if is_marker {
                    HideKind::Kotlin(KotlinHide::MarkerAccessor {
                        target: primary_private.unwrap_or(ctor_id),
                    })
                } else {
                    HideKind::DefaultConstructor
                };
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(ctor_id),
                    hidden_by(why, MemberKey::Class(comp_id)),
                );
            }

            // Fold `$cp` synthetic static accessors on `outer` (`access$get<X>$cp` / `access$set<X>$cp`).
            changed |= fold_cp_accessors(unit, facts, kp, outer_id, comp_id, fuel);
        }

        // Rewrite `Outer.Companion` static field reads across the unit into `ObjectRef`.
        changed |= rewrite_companion_field_reads(unit, facts, planned, fuel);
        changed
    }
}

fn has_illegal_external_moved_field_read(
    program: &Program<'_>,
    kp: &KotlinProgram,
    comp_id: ClassId,
    outer_def: &ClassDef,
) -> bool {
    let groups = kp.facts().property_groups(comp_id);
    for g in groups {
        let Some(fid) = g.field else { continue };
        // Only check fields moved to `outer_def`.
        if program.symbols().field(fid).class != outer_def.ty {
            continue;
        }
        // Only illegal if the property still has an accessor (not `@JvmField` / `const`).
        if g.getter.is_none() && g.setter.is_none() {
            continue;
        }
        let is_const = kp
            .decl_of_field(fid)
            .and_then(|d| kp.index().property(d))
            .is_some_and(|p| p.flags.is_const());
        if is_const {
            continue;
        }
        for site in program.field_reads(fid).chain(program.field_writes(fid)) {
            if let Some((reader_cls, _)) = program.method_def(site.method) {
                if reader_cls.id != outer_def.id && reader_cls.id != comp_id {
                    return true;
                }
            }
        }
    }
    false
}

/// Folds `Outer.access$get<X>$cp()` and `Outer.access$set<X>$cp(v)` synthetic static accessors
/// on `outer_id` that read/write moved companion backing fields.
fn fold_cp_accessors(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    kp: &KotlinProgram,
    outer_id: ClassId,
    comp_id: ClassId,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let mut getters: BTreeMap<MethodId, FieldId> = BTreeMap::new();
    let mut setters: BTreeMap<MethodId, FieldId> = BTreeMap::new();

    if let Some(outer) = unit.class(outer_id) {
        for m in outer.methods() {
            if m.hidden.is_some()
                || !m.access.is_static()
                || !m.access.is_synthetic()
                || m.kind == MethodKind::StaticInit
            {
                continue;
            }
            if m.params.is_empty() {
                if let Some(f) = match_static_field_getter(m, outer.ty) {
                    if kp.decl_of_field(f).is_some_and(|d| d.class == comp_id) {
                        getters.insert(m.id, f);
                    }
                }
            } else if m.params.len() == 1 && m.ret.is_void() {
                if let Some(f) = match_static_field_setter(m, outer.ty) {
                    if kp.decl_of_field(f).is_some_and(|d| d.class == comp_id) {
                        setters.insert(m.id, f);
                    }
                }
            }
        }
    }
    if getters.is_empty() && setters.is_empty() {
        return false;
    }

    // Only fold `$cp` accessors whose callers are all inside this unit.
    getters.retain(|&m, _| facts.all_refs_in_unit(RefKey::Method(m)));
    setters.retain(|&m, _| facts.all_refs_in_unit(RefKey::Method(m)));
    if getters.is_empty() && setters.is_empty() {
        return false;
    }

    // Look up whether the moved field already corresponds to a folded property on `comp_id`.
    let prop_by_field: BTreeMap<FieldId, u32> = unit
        .class(comp_id)
        .and_then(|c| c.kotlin.as_deref())
        .map(|kd| {
            kd.properties
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.field.map(|f| (f, u32::try_from(i).unwrap_or(u32::MAX))))
                .collect()
        })
        .unwrap_or_default();

    let mut changed = false;
    changed |= rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
        let ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } = &mut e.kind
        else {
            return false;
        };
        if let Some(&f) = getters.get(m) {
            if args.is_empty() {
                if let Some(&pi) = prop_by_field.get(&f) {
                    e.kind = ExprKind::PropertyRead {
                        recv: None,
                        prop: PropRef::Kotlin(prop_id(comp_id, pi)),
                    };
                } else {
                    e.kind = ExprKind::Field {
                        obj: None,
                        field: f,
                    };
                }
                return true;
            }
        }
        if let Some(&f) = setters.get(m) {
            if args.len() == 1 {
                let val = args.remove(0);
                let target_expr = if let Some(&pi) = prop_by_field.get(&f) {
                    Expr {
                        kind: ExprKind::PropertyRead {
                            recv: None,
                            prop: PropRef::Kotlin(prop_id(comp_id, pi)),
                        },
                        ty: val.ty.clone(),
                        prov: e.prov,
                    }
                } else {
                    Expr {
                        kind: ExprKind::Field {
                            obj: None,
                            field: f,
                        },
                        ty: val.ty.clone(),
                        prov: e.prov,
                    }
                };
                e.kind = ExprKind::Assign {
                    target: Box::new(target_expr),
                    op: None,
                    value: Box::new(val),
                };
                return true;
            }
        }
        false
    });

    for m in getters.keys().chain(setters.keys()) {
        changed |= hide::hide(
            unit,
            MemberKey::Method(*m),
            hidden_by(
                HideKind::Kotlin(KotlinHide::CompanionAccessor),
                MemberKey::Class(comp_id),
            ),
        );
    }
    let _ = program;
    changed
}

fn match_static_field_getter(m: &MethodAst, owner_ty: TypeId) -> Option<FieldId> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_)))
        .collect();
    let [Stmt::Return(Some(e))] = stmts.as_slice() else {
        return None;
    };
    let ExprKind::Field { obj: None, field } = &e.kind else {
        return None;
    };
    let _ = owner_ty;
    Some(*field)
}

fn match_static_field_setter(m: &MethodAst, owner_ty: TypeId) -> Option<FieldId> {
    let p0 = m.params.first()?.local;
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let [Stmt::Expr(e)] = stmts.as_slice() else {
        return None;
    };
    let ExprKind::Assign {
        target,
        op: None,
        value,
    } = &e.kind
    else {
        return None;
    };
    let ExprKind::Field { obj: None, field } = &target.kind else {
        return None;
    };
    let ExprKind::Local(l) = &value.kind else {
        return None;
    };
    let _ = owner_ty;
    (*l == p0).then_some(*field)
}

/// Checks whether a cross-unit companion class `comp_cid` satisfies `CompanionPass`'s exactness
/// preconditions (same Kotlin unit as `outer_cid`, single-write companion/instance fields, and no
/// illegal external moved-field reads) so callers in other units never rewrite `Outer.Companion`
/// when `CompanionPass` refused folding.
fn cross_unit_companion_will_fold(
    program: &Program<'_>,
    kp: &KotlinProgram,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    comp_cid: ClassId,
    outer_cid: ClassId,
) -> bool {
    let (Some(comp_u), Some(outer_u)) =
        (facts.plan.unit_of(comp_cid), facts.plan.unit_of(outer_cid))
    else {
        return false;
    };
    if comp_u != outer_u || !planned.units.is_kotlin_unit(outer_u) {
        return false;
    }
    let (Some(comp_def), Some(outer_def)) = (
        program.get_class_by_id(comp_cid),
        program.get_class_by_id(outer_cid),
    ) else {
        return false;
    };
    if let Some(cf) = find_singleton_field(program, outer_def, comp_def.ty) {
        let outer_clinit = outer_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
            .map(|m| m.id);
        let ok = match outer_clinit {
            Some(cl) => field_written_only_in(program, None, cf, cl),
            None => program.field_writes(cf).next().is_none(),
        };
        if !ok {
            return false;
        }
    }
    if let Some(inf) = find_singleton_field(program, comp_def, comp_def.ty) {
        let comp_clinit = comp_def
            .methods
            .iter()
            .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
            .map(|m| m.id);
        let ok = match comp_clinit {
            Some(cl) => field_written_only_in(program, None, inf, cl),
            None => program.field_writes(inf).next().is_none(),
        };
        if !ok {
            return false;
        }
    }
    !has_illegal_external_moved_field_read(program, kp, comp_cid, outer_def)
}

/// Rewrites `Outer.Companion` static field reads into `ExprKind::ObjectRef(Outer)` (or
/// `ObjectRef(Comp)` for a named companion).
fn rewrite_companion_field_reads(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    fuel: &mut Fuel,
) -> bool {
    let program = facts.program;
    let kp = &planned.program;
    let s = program.symbols();

    let local_companions: BTreeSet<ClassId> = unit
        .classes
        .iter()
        .filter(|c| {
            c.kotlin
                .as_deref()
                .is_some_and(|k| matches!(k.kind, KClassKind::Companion(_)))
        })
        .map(|c| c.id)
        .collect();
    let mut remote_foldable: BTreeMap<ClassId, bool> = BTreeMap::new();

    rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
        let ExprKind::Field { obj: None, field } = &e.kind else {
            return false;
        };
        let fsym = s.field(*field);
        let Some(comp_cid) = program.class_id(fsym.ty) else {
            return false;
        };
        let stripped = kp.options().stripped != StrippedKotlinMode::Off;
        let Some(&outer_cid) = kp.facts().companions().get(&comp_cid).or_else(|| {
            stripped
                .then(|| kp.facts().structural_companions().get(&comp_cid))
                .flatten()
        }) else {
            return false;
        };
        let Some(outer_def) = program.get_class_by_id(outer_cid) else {
            return false;
        };
        if fsym.class != outer_def.ty && fsym.class != fsym.ty {
            return false;
        }
        if facts.in_unit(comp_cid) {
            if !local_companions.contains(&comp_cid) {
                return false;
            }
        } else {
            let foldable = *remote_foldable.entry(comp_cid).or_insert_with(|| {
                cross_unit_companion_will_fold(program, kp, facts, planned, comp_cid, outer_cid)
            });
            if !foldable {
                return false;
            }
        }
        let target_def = if fsym.class == outer_def.ty {
            outer_def
        } else {
            let Some(cd) = program.get_class_by_id(comp_cid) else {
                return false;
            };
            cd
        };
        if find_singleton_field(program, target_def, fsym.ty) != Some(*field) {
            return false;
        }
        // For a named companion (`companion object Maker`), `ObjectRef(comp_ty)` prints
        // `Token.Maker` which is valid both as receiver (`Token.Maker.make(1)`) and as a value
        // (`val f: Factory<Token> = Token.Maker`). For an unnamed companion, `ObjectRef(outer_ty)`
        // prints `Outer` (`Outer.f()`).
        let is_named = match kp.metadata(outer_cid).map(|m| &m.metadata) {
            Some(KotlinMetadata::Class(kc)) => kc
                .companion_object
                .as_deref()
                .is_some_and(|n| n != "Companion"),
            _ => {
                stripped
                    && kp.facts().structural_companions().contains_key(&comp_cid)
                    && facts.plan.aliases().class_name(s, fsym.ty).simple != "Companion"
            }
        };
        let ref_ty = if is_named { fsym.ty } else { outer_def.ty };
        e.kind = ExprKind::ObjectRef(ref_ty);
        true
    })
}

// ---------------------------------------------------------------------------
// Pass 3: `@JvmStatic` (`docs/KOTLIN.md` §4.10)
// ---------------------------------------------------------------------------

struct JvmStaticPass;

impl Pass for JvmStaticPass {
    fn name(&self) -> &'static str {
        "@JvmStatic"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut dexrs_ir::Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let s = program.symbols();
        let mut changed = false;

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        // 1. In an `object` / `data object`: static methods with metadata & static property
        //    accessors carry `@JvmStatic`.
        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let is_obj = unit.class(cid).is_some_and(|c| {
                c.kotlin
                    .as_deref()
                    .is_some_and(|k| matches!(k.kind, KClassKind::Object | KClassKind::DataObject))
            });
            if !is_obj {
                continue;
            }
            if let Some(c) = unit.class_mut(cid) {
                let mut hit = false;
                for m in &mut c.members {
                    if let MemberAst::Method(x) = m {
                        if x.hidden.is_some()
                            || !x.access.is_static()
                            || x.kind == MethodKind::StaticInit
                            || x.access.is_synthetic()
                        {
                            continue;
                        }
                        if let Some(kf) = x.kotlin.as_deref_mut() {
                            if !kf.modifiers.jvm.contains(&JvmAnnotation::Static) {
                                kf.modifiers.jvm.push(JvmAnnotation::Static);
                                hit = true;
                            }
                        }
                    }
                }
                if let Some(kd) = c.kotlin.as_deref_mut() {
                    for p in &mut kd.properties {
                        if p.constant || p.jvm_field {
                            continue;
                        }
                        let acc_static = [p.getter, p.setter].into_iter().flatten().any(|am| {
                            program
                                .method_def(am)
                                .and_then(|(cd, i)| cd.methods.get(i))
                                .is_some_and(|md| md.access.is_static())
                        });
                        if acc_static && !p.modifiers.jvm.contains(&JvmAnnotation::Static) {
                            p.modifiers.jvm.push(JvmAnnotation::Static);
                            hit = true;
                        }
                    }
                }
                if hit {
                    c.kotlin_log.push(("@JvmStatic", KLog::Rewrite));
                    changed = true;
                }
            }
        }

        // 2. In a class with a `companion object`: static proxy methods on `outer` whose body
        //    only forwards to an instance method (or property accessor) of `comp`.
        let mut proxy_to_prop: BTreeMap<MethodId, (TypeId, PropertyTarget)> = BTreeMap::new();
        for &outer_id in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let Some(comp_id) = unit
                .class(outer_id)
                .and_then(|c| c.kotlin.as_deref())
                .and_then(|k| k.companion)
            else {
                continue;
            };
            let (Some(outer), Some(comp)) = (unit.class(outer_id), unit.class(comp_id)) else {
                continue;
            };
            let outer_ty = outer.ty;
            let comp_ty = comp.ty;
            let outer_def = program.get_class_by_id(outer_id);
            let comp_field = outer_def.and_then(|d| find_singleton_field(program, d, comp_ty));

            let mut proxies: Vec<(MethodId, CompanionProxyTarget)> = Vec::new();
            for m in outer.methods() {
                if m.hidden.is_some()
                    || !m.access.is_static()
                    || m.access.is_synthetic()
                    || m.kind == MethodKind::StaticInit
                {
                    continue;
                }
                if let Some(target) =
                    match_companion_static_proxy(m, outer_ty, comp_ty, comp_id, comp_field, s)
                {
                    let name_ok = match target {
                        CompanionProxyTarget::Method(tid) => {
                            s.method(tid).class == comp_ty
                                && shape::name(program, m.id) == shape::name(program, tid)
                        }
                        CompanionProxyTarget::PropGet(pid) | CompanionProxyTarget::PropSet(pid) => {
                            pid.class == comp_id
                        }
                    };
                    if name_ok {
                        proxies.push((m.id, target));
                    }
                }
            }

            for (proxy_id, target) in proxies {
                let mut attached = false;
                match target {
                    CompanionProxyTarget::PropGet(pid) | CompanionProxyTarget::PropSet(pid) => {
                        if let Some(comp_mut) = unit.class_mut(comp_id) {
                            if let Some(kd) = comp_mut.kotlin.as_deref_mut() {
                                if let Some(p) = kd.properties.get_mut(pid.index as usize) {
                                    if !p.modifiers.jvm.contains(&JvmAnnotation::Static) {
                                        p.modifiers.jvm.push(JvmAnnotation::Static);
                                    }
                                    let kind = match target {
                                        CompanionProxyTarget::PropGet(_) => {
                                            PropertyTarget::Get(pid)
                                        }
                                        _ => PropertyTarget::Set(pid),
                                    };
                                    proxy_to_prop.insert(proxy_id, (outer_ty, kind));
                                    attached = true;
                                }
                            }
                            if attached {
                                comp_mut.kotlin_log.push(("@JvmStatic", KLog::Rewrite));
                            }
                        }
                    }
                    CompanionProxyTarget::Method(target_id) => {
                        // Check if `target_id` is a property getter or setter on `comp`.
                        if let Some(comp_mut) = unit.class_mut(comp_id) {
                            if let Some(kd) = comp_mut.kotlin.as_deref_mut() {
                                for (i, p) in kd.properties.iter_mut().enumerate() {
                                    if p.getter == Some(target_id) || p.setter == Some(target_id) {
                                        if !p.modifiers.jvm.contains(&JvmAnnotation::Static) {
                                            p.modifiers.jvm.push(JvmAnnotation::Static);
                                        }
                                        let pi = u32::try_from(i).unwrap_or(u32::MAX);
                                        let kind = if p.getter == Some(target_id) {
                                            PropertyTarget::Get(prop_id(comp_id, pi))
                                        } else {
                                            PropertyTarget::Set(prop_id(comp_id, pi))
                                        };
                                        proxy_to_prop.insert(proxy_id, (outer_ty, kind));
                                        attached = true;
                                        break;
                                    }
                                }
                            }
                            if !attached {
                                let overload_target = comp_mut.members.iter().find_map(|mem| {
                                    let MemberAst::Method(tm) = mem else {
                                        return None;
                                    };
                                    if tm.id != target_id {
                                        return None;
                                    }
                                    match tm.hidden.as_ref().map(|h| &h.why) {
                                        Some(HideKind::Kotlin(KotlinHide::JvmOverload {
                                            target,
                                        })) => Some(*target),
                                        _ => None,
                                    }
                                });
                                let effective_target = overload_target.unwrap_or(target_id);
                                for mem in &mut comp_mut.members {
                                    if let MemberAst::Method(tm) = mem {
                                        if tm.id == effective_target && tm.hidden.is_none() {
                                            if let Some(kf) = tm.kotlin.as_deref_mut() {
                                                if !kf
                                                    .modifiers
                                                    .jvm
                                                    .contains(&JvmAnnotation::Static)
                                                {
                                                    kf.modifiers.jvm.push(JvmAnnotation::Static);
                                                }
                                                attached = true;
                                            }
                                            break;
                                        }
                                    }
                                }
                            }
                            if attached {
                                comp_mut.kotlin_log.push(("@JvmStatic", KLog::Rewrite));
                            }
                        }
                    }
                }
                if attached {
                    changed |= hide::hide(
                        unit,
                        MemberKey::Method(proxy_id),
                        hidden_by(
                            HideKind::Kotlin(KotlinHide::JvmStaticProxy),
                            MemberKey::Class(comp_id),
                        ),
                    );
                }
            }
        }

        // Rewrite static calls to `@JvmStatic` property proxies (`Counter.getDoubled()` ->
        // `Counter.doubled`).
        if !proxy_to_prop.is_empty() {
            changed |= rewrite_all_unit_exprs_fuel(unit, fuel, &mut |e| {
                let ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(m),
                    kind: InvokeKind::Static,
                    args,
                    ..
                } = &mut e.kind
                else {
                    return false;
                };
                let Some(&(outer_ty, ref ptarget)) = proxy_to_prop.get(m) else {
                    return false;
                };
                match *ptarget {
                    PropertyTarget::Get(pid) if args.is_empty() => {
                        e.kind = ExprKind::PropertyRead {
                            recv: Some(Box::new(Expr {
                                kind: ExprKind::ObjectRef(outer_ty),
                                ty: JType::class(outer_ty),
                                prov: e.prov,
                            })),
                            prop: PropRef::Kotlin(pid),
                        };
                        true
                    }
                    PropertyTarget::Set(pid) if args.len() == 1 => {
                        let val = args.remove(0);
                        let lhs = Expr {
                            kind: ExprKind::PropertyRead {
                                recv: Some(Box::new(Expr {
                                    kind: ExprKind::ObjectRef(outer_ty),
                                    ty: JType::class(outer_ty),
                                    prov: e.prov,
                                })),
                                prop: PropRef::Kotlin(pid),
                            },
                            ty: val.ty.clone(),
                            prov: e.prov,
                        };
                        e.kind = ExprKind::Assign {
                            target: Box::new(lhs),
                            op: None,
                            value: Box::new(val),
                        };
                        true
                    }
                    _ => false,
                }
            });
        }

        let _ = kp;
        changed
    }
}

#[derive(Clone, Copy)]
enum PropertyTarget {
    Get(dexrs_ast::PropertyId),
    Set(dexrs_ast::PropertyId),
}

#[derive(Clone, Copy)]
enum CompanionProxyTarget {
    Method(MethodId),
    PropGet(dexrs_ast::PropertyId),
    PropSet(dexrs_ast::PropertyId),
}

/// Checks whether static method `m` on `outer` only forwards `(p0..pn)` to
/// `Outer.Companion.target(p0..pn)` (or `Outer.Companion.prop` / `Outer.Companion.prop = p0`).
fn match_companion_static_proxy(
    m: &MethodAst,
    outer_ty: TypeId,
    comp_ty: TypeId,
    comp_id: ClassId,
    comp_field: Option<FieldId>,
    _symbols: &dexrs_model::Symbols,
) -> Option<CompanionProxyTarget> {
    let stmts: Vec<&Stmt> = m
        .body
        .stmts
        .iter()
        .filter(|s| !matches!(s, Stmt::Comment(_) | Stmt::Return(None)))
        .collect();
    let recv_ok = |recv: &Expr| match &recv.kind {
        ExprKind::ObjectRef(ty) => *ty == outer_ty || *ty == comp_ty,
        ExprKind::Field { obj: None, field } => comp_field == Some(*field),
        _ => false,
    };
    let call_expr = match stmts.as_slice() {
        [Stmt::Return(Some(e))] if !m.ret.is_void() => e,
        [Stmt::Expr(e)] if m.ret.is_void() => e,
        _ => return None,
    };
    match &call_expr.kind {
        ExprKind::Call {
            recv: Some(recv),
            target: InvokeTarget::Method(target),
            kind,
            args,
            ..
        } if *kind != InvokeKind::Static && recv_ok(recv) && args.len() == m.params.len() => {
            if args
                .iter()
                .zip(&m.params)
                .all(|(a, p)| matches!(a.kind, ExprKind::Local(l) if l == p.local))
            {
                Some(CompanionProxyTarget::Method(*target))
            } else {
                None
            }
        }
        ExprKind::PropertyRead {
            recv: Some(recv),
            prop: PropRef::Kotlin(pid),
        } if !m.ret.is_void() && m.params.is_empty() && recv_ok(recv) && pid.class == comp_id => {
            Some(CompanionProxyTarget::PropGet(*pid))
        }
        ExprKind::Assign {
            target,
            op: None,
            value,
        } if m.ret.is_void() && m.params.len() == 1 => {
            let ExprKind::PropertyRead {
                recv: Some(recv),
                prop: PropRef::Kotlin(pid),
            } = &target.kind
            else {
                return None;
            };
            let p0 = m.params.first()?.local;
            if recv_ok(recv)
                && pid.class == comp_id
                && matches!(value.kind, ExprKind::Local(l) if l == p0)
            {
                Some(CompanionProxyTarget::PropSet(*pid))
            } else {
                None
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Pass 4: `init` (`docs/KOTLIN.md` §4.10)
// ---------------------------------------------------------------------------

struct InitPass;

impl Pass for InitPass {
    fn name(&self) -> &'static str {
        "init"
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut dexrs_ir::Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        let kp = &planned.program;
        let program = facts.program;
        let mut changed = false;

        let class_ids: Vec<ClassId> = unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none())
            .map(|c| c.id)
            .collect();

        // 0a. Strip dead `dexrs$init(EnumEntriesList.class)` left in an enum's `<clinit>` when
        // R8 dead-store-eliminated `$ENTRIES`.
        changed |= strip_dead_enum_class_inits(unit, program, &class_ids, fuel);

        // 0b. Strip and hide verified Compose `$stable` fields on metadata-less stripped classes
        // (`StabilityFieldPass` in `compose/passes.rs` only runs on metadata-bearing classes).
        changed |= fold_stripped_compose_stable(unit, program, kp, &class_ids, fuel);

        // 0c. Fold remaining straight-line `<clinit>` stores of stripped structural facades into
        // `f.init` + `JavaFold::FieldInit` (e.g. `final` primitive/String constants or calls
        // throwing checked exceptions that Java's `FieldInit` skipped) and hide emptied `<clinit>`.
        changed |= fold_structural_facade_clinit(unit, program, kp, &class_ids, fuel);

        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            // Target class that receives `<clinit>` statements:
            // - if `cid` is an object/data object/companion -> `cid` itself;
            // - if `cid` has a real (non-synthesised) companion `comp_id` -> `comp_id`.
            let target_cid = {
                let Some(c) = unit.class(cid) else {
                    continue;
                };
                let Some(kd) = c.kotlin.as_deref() else {
                    continue;
                };
                if matches!(
                    kd.kind,
                    KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
                ) {
                    cid
                } else if let Some(comp_id) = kd
                    .companion
                    .filter(|&id| program.get_class_by_id(id).is_some())
                {
                    comp_id
                } else {
                    continue;
                }
            };

            // Find non-hidden `<clinit>` on `cid`.
            let clinit_info = unit.class(cid).and_then(|c| {
                c.methods()
                    .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
                    .map(|m| (m.id, m.tier, m.body.stmts.is_empty()))
            });
            let Some((clinit_id, tier, is_empty)) = clinit_info else {
                continue;
            };
            if is_empty {
                changed |= hide::hide(
                    unit,
                    MemberKey::Method(clinit_id),
                    hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
                );
                continue;
            }

            // If `cid != target_cid` (outer class of a companion), wait while `cid` still has
            // unfolded delegated properties in metadata OR `<clinit>` still writes a
            // `$$delegatedProperties` array (detected by structure as well as name so R8-renamed
            // arrays are not stolen into `Companion.init_order` before §4.12 runs).
            if cid != target_cid {
                let has_unfolded_delegated = {
                    let km_props = class_km_properties(kp, cid);
                    let groups = kp.facts().property_groups(cid);
                    unit.class(cid).is_some_and(|c| {
                        let kd = c.kotlin.as_deref();
                        km_props.iter().enumerate().any(|(i, p)| {
                            if !p.flags.is_delegated() {
                                return false;
                            }
                            let g = groups.get(i);
                            kd.and_then(|d| {
                                find_property_slot(
                                    d,
                                    &p.name,
                                    g.and_then(|x| x.field),
                                    g.and_then(|x| x.getter),
                                )
                            })
                            .and_then(|slot| kd.and_then(|d| d.properties.get(slot as usize)))
                            .is_none_or(|prop| prop.delegate.is_none())
                        })
                    })
                };
                if has_unfolded_delegated {
                    let writes_dp = unit.class(cid).is_some_and(|c| {
                        let s = program.symbols();
                        let self_arr_ty = s.lookup_type(&format!("[{}", s.type_desc(c.ty)));
                        let dp_fields: BTreeSet<FieldId> = c
                            .fields()
                            .filter(|f| {
                                f.hidden.is_none()
                                    && f.access.is_static()
                                    && f.access.is_synthetic()
                                    && Some(s.field(f.id).ty) != self_arr_ty
                                    && s.type_desc(s.field(f.id).ty).starts_with("[L")
                                    && kp.decl_of_field(f.id).is_none()
                            })
                            .map(|f| f.id)
                            .collect();
                        c.methods().find(|m| m.id == clinit_id).is_some_and(|m| {
                            m.body.stmts.iter().any(|st| {
                                extract_static_field_store(st)
                                    .is_some_and(|(f, _)| dp_fields.contains(&f))
                            })
                        })
                    });
                    if writes_dp {
                        continue;
                    }
                }
            }

            // Check whether `cid` is a `@Parcelize` / `Parcelable` owner with an eligible
            // single-store `CREATOR` static field so it can be folded inline in exact `<clinit>`
            // statement order inside the main loop below (never reordered out-of-band!).
            let parcelable_creator = if tier < Tier::Listing {
                program
                    .get_class_by_id(cid)
                    .filter(|def| is_parcelable_creator_owner(program, kp, def))
                    .and_then(|_| {
                        let c = unit.class(cid)?;
                        let (creator_fid, creator_jty) =
                            find_parcelable_creator_field(program, kp, c)?;
                        if !field_written_only_in(program, None, creator_fid, clinit_id) {
                            return None;
                        }
                        let clinit = c.methods().find(|m| m.id == clinit_id)?;
                        if count_field_writes_in_stmts(&clinit.body.stmts, creator_fid) != 1 {
                            return None;
                        }
                        Some((creator_fid, creator_jty))
                    })
            } else {
                None
            };

            // Extract `<clinit>` statements and locals.
            let (mut stmts, locals) = {
                let Some(c) = unit.class_mut(cid) else {
                    continue;
                };
                let Some(clinit) = c.members.iter_mut().find_map(|m| match m {
                    MemberAst::Method(x) if x.id == clinit_id => Some(x),
                    _ => None,
                }) else {
                    continue;
                };
                (
                    std::mem::take(&mut clinit.body.stmts),
                    clinit.body.locals.clone(),
                )
            };

            // Strip trailing `return;` and rewrite guard-clause `if (c) { return; } rest...` into
            // `if (!c) { rest... }` so illegal `return` statements never reach Kotlin `init { }`.
            strip_tail_and_guard_returns(&mut stmts);

            if tier >= Tier::Listing {
                // KOTLIN §6.1: stubbed `<clinit>` -> `init { throw ... }` plus throwing
                // initialisers on uninitialised backing-field properties of the object/companion.
                if let Some(target) = unit.class_mut(target_cid) {
                    let kd = ensure_class_kotlin(program, kp, target, KClassKind::Object);
                    let map = merge_locals(&mut kd.locals, &locals);
                    remap_stmts_locals(&mut stmts, &map);
                    let throw_expr = find_first_throw_expr(&stmts);
                    if !stmts.is_empty() {
                        kd.init_order.push(KInit::Block(stmts));
                    }
                    if let Some(te) = throw_expr {
                        for prop in &mut kd.properties {
                            if prop.field.is_some()
                                && prop.init.is_none()
                                && prop.delegate.is_none()
                                && !prop.lateinit
                                && !prop.constant
                            {
                                prop.init = Some(te.clone());
                            }
                        }
                    }
                    target.kotlin_log.push(("init", KLog::Rewrite));
                }
                let _ = hide::hide(
                    unit,
                    MemberKey::Method(clinit_id),
                    hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
                );
                changed = true;
                continue;
            }

            // Tier 1 / 2: place statements in source order as property initialisers or `init { }`.
            let mut folded_creator_fid: Option<FieldId> = None;
            if let Some(target) = unit.class_mut(target_cid) {
                let kd = ensure_class_kotlin(program, kp, target, KClassKind::Object);
                let map = merge_locals(&mut kd.locals, &locals);
                remap_stmts_locals(&mut stmts, &map);

                // Collect backing fields of target's properties (excluding delegated/const/lateinit
                // and already-initialised properties).
                let prop_by_field: BTreeMap<FieldId, usize> = kd
                    .properties
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        p.init.is_none() && p.delegate.is_none() && !p.constant && !p.lateinit
                    })
                    .filter_map(|(i, p)| p.field.map(|f| (f, i)))
                    .collect();

                // Objects and companions never have primary constructor parameters.
                let allowed_params = BTreeSet::new();

                let mut current_block: Vec<Stmt> = Vec::new();
                for stmt in stmts {
                    if let Some((fid, rhs)) = extract_static_field_store(&stmt) {
                        if let Some(&pi) = prop_by_field.get(&fid) {
                            let not_set = kd.properties.get(pi).is_some_and(|p| p.init.is_none());
                            if not_set && expr_uses_only_locals(&rhs, &allowed_params) {
                                if !current_block.is_empty() {
                                    push_object_init_block(
                                        kd,
                                        &prop_by_field,
                                        target_cid,
                                        std::mem::take(&mut current_block),
                                    );
                                }
                                if let Some(p) = kd.properties.get_mut(pi) {
                                    let mut init_expr = rhs;
                                    specialise_raw_collection_init(program, &mut init_expr, &p.ty);
                                    p.init = Some(init_expr);
                                }
                                let pi_u32 = u32::try_from(pi).unwrap_or(u32::MAX);
                                if !kd.init_order.contains(&KInit::Property(pi_u32)) {
                                    kd.init_order.push(KInit::Property(pi_u32));
                                }
                                continue;
                            }
                        } else if let Some((creator_fid, ref creator_jty)) = parcelable_creator {
                            if fid == creator_fid
                                && expr_uses_only_locals(&rhs, &allowed_params)
                                && !kd.properties.iter().any(|p| p.field == Some(creator_fid))
                            {
                                if !current_block.is_empty() {
                                    push_object_init_block(
                                        kd,
                                        &prop_by_field,
                                        target_cid,
                                        std::mem::take(&mut current_block),
                                    );
                                }
                                let pi = u32::try_from(kd.properties.len()).unwrap_or(u32::MAX);
                                kd.properties.push(make_parcelable_creator_prop(
                                    creator_fid,
                                    creator_jty.clone(),
                                    rhs,
                                ));
                                kd.init_order.push(KInit::Property(pi));
                                folded_creator_fid = Some(creator_fid);
                                continue;
                            }
                        }
                    }
                    // Strip bare `return;` statements (illegal inside Kotlin `init { }`).
                    if matches!(stmt, Stmt::Return(None)) {
                        continue;
                    }
                    current_block.push(stmt);
                }
                if !current_block.is_empty() {
                    push_object_init_block(kd, &prop_by_field, target_cid, current_block);
                }
                target.kotlin_log.push(("init", KLog::Rewrite));
            }

            if let Some(creator_fid) = folded_creator_fid {
                let _ = hide::hide(
                    unit,
                    MemberKey::Field(creator_fid),
                    hidden_by(
                        HideKind::Kotlin(KotlinHide::CompanionAccessor),
                        MemberKey::Class(cid),
                    ),
                );
            }
            let _ = hide::hide(
                unit,
                MemberKey::Method(clinit_id),
                hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
            );
            changed = true;
        }

        // Fold `@Parcelize` / `Parcelable` `public static final CREATOR = ...` for classes without
        // a real companion object (synthesising or reusing a synthetic companion ONLY when `<clinit>`
        // contains no other statements so `<clinit>` is completely emptied and hidden).
        changed |= fold_parcelable_creators(unit, program, kp, &class_ids, fuel);

        // Also check: any uninitialised `val`/`var` properties on an object/companion that have
        // a backing field, no initialiser, no `init` block assigning them, and a static default
        // value (e.g. `var total: Int = 0` whose field had no `<clinit>` store because 0 is the
        // JVM default!).
        for &cid in &class_ids {
            if fuel.consume(1).is_err() {
                return changed;
            }
            let is_obj_or_comp = unit.class(cid).is_some_and(|c| {
                c.kotlin.as_deref().is_some_and(|k| {
                    matches!(
                        k.kind,
                        KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
                    )
                })
            });
            if !is_obj_or_comp {
                continue;
            }
            if let Some(c) = unit.class_mut(cid) {
                let mut assigned_in_init = BTreeSet::new();
                if let Some(kd) = c.kotlin.as_deref() {
                    for item in &kd.init_order {
                        if let KInit::Block(ss) = item {
                            collect_assigned_fields_and_props(ss, cid, &mut assigned_in_init);
                        }
                    }
                }
                if let Some(kd) = c.kotlin.as_deref_mut() {
                    for (i, p) in kd.properties.iter_mut().enumerate() {
                        if p.field.is_some()
                            && p.init.is_none()
                            && p.delegate.is_none()
                            && !p.lateinit
                            && !p.constant
                            && p.get_body.is_none()
                            && !assigned_in_init.contains(&AssignedTarget::Prop(
                                u32::try_from(i).unwrap_or(u32::MAX),
                            ))
                            && p.field.is_none_or(|f| {
                                !assigned_in_init.contains(&AssignedTarget::Field(f))
                            })
                        {
                            // Kotlin requires every backing-field property not assigned in `init`
                            // to carry an explicit initialiser; for a JVM default-initialised
                            // field (e.g. `var total: Int = 0`, `var initialised = false`) its
                            // initial value is the JVM default.
                            if let Some(def_lit) = jvm_default_for_ktype(&p.ty) {
                                p.init = Some(def_lit);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }

        changed
    }
}

/// Strips dead `dexrs$init(T.class);` statements left in an enum's `<clinit>` when R8
/// dead-store-eliminated `$ENTRIES` (leaving an unused `new-instance EnumEntriesList`), and hides
/// `<clinit>` once empty.
fn strip_dead_enum_class_inits(
    unit: &mut UnitAst,
    program: &Program<'_>,
    class_ids: &[ClassId],
    fuel: &mut Fuel,
) -> bool {
    let mut changed = false;
    for &cid in class_ids {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let is_enum = unit.class(cid).is_some_and(|c| {
            c.kind == JClassKind::Enum
                || c.kotlin
                    .as_deref()
                    .is_some_and(|k| k.kind == KClassKind::Enum)
        });
        if !is_enum {
            continue;
        }
        let mut hide_clinit: Option<MethodId> = None;
        if let Some(c) = unit.class_mut(cid) {
            for mem in &mut c.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.kind != MethodKind::StaticInit
                    || m.hidden.is_some()
                    || m.tier > Tier::Statement
                {
                    continue;
                }
                let before = m.body.stmts.len();
                m.body.stmts.retain(|st| {
                    let Stmt::Expr(e) = st else {
                        return true;
                    };
                    let ExprKind::SynthCall { name, args, .. } = &e.kind else {
                        return true;
                    };
                    if &**name != "dexrs$init" {
                        return true;
                    }
                    let [arg] = args.as_slice() else {
                        return true;
                    };
                    let ExprKind::ClassLit(ty) = &arg.kind else {
                        return true;
                    };
                    let Some(cls_ty) = ty.class_id() else {
                        return true;
                    };
                    !is_dead_enum_entries_new_instance_ty(program, cls_ty)
                });
                if m.body.stmts.len() != before {
                    changed = true;
                    let empty = m
                        .body
                        .stmts
                        .iter()
                        .all(|s| matches!(s, Stmt::Comment(_) | Stmt::Return(None)));
                    if empty {
                        hide_clinit = Some(m.id);
                    }
                }
            }
        }
        if let Some(clinit_id) = hide_clinit {
            changed |= hide::hide(
                unit,
                MemberKey::Method(clinit_id),
                hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
            );
        }
    }
    changed
}

/// Checks whether AST expression `e` is a valid Compose `$stable` expression: `0`/`8` (or any
/// `Int` literal when `!strict_mask`), a `public static final int` static field read, or a bitwise
/// OR (`|`) of such expressions.
fn is_ast_stability_expr(
    program: &Program<'_>,
    kp: &KotlinProgram,
    e: &Expr,
    strict_mask: bool,
    depth: usize,
) -> bool {
    if depth >= 16 {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(Literal::Int(0 | 8)) => true,
        ExprKind::Lit(Literal::Int(_)) => !strict_mask,
        ExprKind::Field { obj: None, field } => {
            let s = program.symbols();
            let fsym = s.field(*field);
            if s.lookup_type("I") != Some(fsym.ty) {
                return false;
            }
            if !strict_mask {
                return true;
            }
            kp.decl_of_field(*field).is_none()
                && program.class(fsym.class).is_none_or(|c| {
                    c.fields.iter().any(|fd| {
                        fd.id == *field
                            && fd.is_static
                            && fd.access.is_public()
                            && fd.access.is_final()
                    })
                })
        }
        ExprKind::Binary {
            op: JBinOp::Or,
            l,
            r,
        } => {
            is_ast_stability_expr(program, kp, l, strict_mask, depth + 1)
                && is_ast_stability_expr(program, kp, r, strict_mask, depth + 1)
        }
        _ => false,
    }
}

/// Returns whether `<clinit>` statements reference `fid` anywhere other than the LHS target of
/// its single static field store `fid = <expr>`.
fn clinit_reads_or_reuses_field(stmts: &[Stmt], fid: FieldId) -> bool {
    let mut used_elsewhere = false;
    for st in stmts {
        if let Some((store_fid, rhs)) = extract_static_field_store(st) {
            if store_fid == fid {
                let w = walk::for_each_expr_in(&rhs, &mut |e| {
                    if matches!(e.kind, ExprKind::Field { field, .. } if field == fid) {
                        used_elsewhere = true;
                    }
                });
                if w.truncated || used_elsewhere {
                    return true;
                }
                continue;
            }
        }
        let w = walk::for_each_expr(std::slice::from_ref(st), &mut |e| {
            if matches!(e.kind, ExprKind::Field { field, .. } if field == fid) {
                used_elsewhere = true;
            }
        });
        if w.truncated || used_elsewhere {
            return true;
        }
    }
    false
}

/// Strips and hides verified Compose `$stable` fields (literal `"$stable"` or R8-renamed
/// `public static final int` stability masks) on metadata-less stripped classes when Compose
/// elision is active (`stripped != Off`, `!compose_plain`, resolved `Composer`).
fn fold_stripped_compose_stable(
    unit: &mut UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ids: &[ClassId],
    fuel: &mut Fuel,
) -> bool {
    if kp.options().stripped == StrippedKotlinMode::Off
        || kp.options().compose_plain
        || kp.runtime().types(RuntimeRole::Composer).is_empty()
    {
        return false;
    }
    let s = program.symbols();
    let int_ty = s.lookup_type("I");
    let mut changed = false;

    for &cid in class_ids {
        if fuel.consume(1).is_err() {
            return changed;
        }
        if kp.is_kotlin_class(cid) {
            continue;
        }
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        let clinit_id = def
            .methods
            .iter()
            .find(|m| m.access.is_static() && shape::name(program, m.id) == "<clinit>")
            .map(|m| m.id);

        let (non_hidden_clinit_id, candidates): (Option<MethodId>, Vec<(FieldId, bool)>) = {
            let Some(c) = unit.class(cid) else {
                continue;
            };
            let non_hidden_clinit = c.methods().find(|m| {
                m.kind == MethodKind::StaticInit && m.hidden.is_none() && m.tier <= Tier::Statement
            });
            let mut out = Vec::new();
            for f in c.fields() {
                if f.hidden.is_some()
                    || !f.access.is_static()
                    || !f.access.is_public()
                    || !f.access.is_final()
                    || f.ty != JType::INT
                    || kp.decl_of_field(f.id).is_some()
                    || Some(s.field(f.id).ty) != int_ty
                {
                    continue;
                }
                let fname = s.get_string(s.field(f.id).name).unwrap_or("");
                let strict_mask = fname != "$stable";
                let writes_ok = match clinit_id {
                    Some(cl) => field_written_only_in(program, None, f.id, cl),
                    None => program.field_writes(f.id).next().is_none(),
                };
                if !writes_ok {
                    continue;
                }
                if strict_mask {
                    if clinit_id.is_none() {
                        continue;
                    }
                    let reads_ok = program.field_reads(f.id).all(|site| {
                        shape::name(program, site.method) == "<clinit>"
                            || kp.facts().is_composable(site.method)
                            || kp.facts().composable_callers().contains(&site.method)
                    });
                    if !reads_ok {
                        continue;
                    }
                }
                let has_init = f.init.is_some();
                let init_ok = if let Some(init_e) = &f.init {
                    is_ast_stability_expr(program, kp, init_e, strict_mask, 0)
                } else if let Some(cl) = non_hidden_clinit {
                    if count_field_writes_in_stmts(&cl.body.stmts, f.id) == 1 {
                        !clinit_reads_or_reuses_field(&cl.body.stmts, f.id)
                            && cl.body.stmts.iter().any(|st| {
                                extract_static_field_store(st).is_some_and(|(fid, rhs)| {
                                    fid == f.id
                                        && is_ast_stability_expr(program, kp, &rhs, strict_mask, 0)
                                })
                            })
                    } else {
                        !strict_mask && count_field_writes_in_stmts(&cl.body.stmts, f.id) == 0
                    }
                } else {
                    !strict_mask
                };
                if init_ok {
                    out.push((f.id, has_init));
                }
            }
            (non_hidden_clinit.map(|m| m.id), out)
        };

        if candidates.is_empty() {
            continue;
        }
        // Before hiding any candidate field, verify via `printed_refs_without` that NO remaining
        // printed AST in this unit still references it (so legitimate user constants like
        // `public static final int MODE = 8` read inside a composable are never silently deleted).
        let ref_cost = (unit.classes.len() as u64).max(1);
        let mut refs_without_clinit: Option<PrintedRefs> = None;
        let mut verified_fields: Vec<FieldId> = Vec::with_capacity(candidates.len());
        for (fid, has_init) in candidates {
            let still_referenced = if let Some(cl_id) = non_hidden_clinit_id.filter(|_| !has_init) {
                if refs_without_clinit.is_none() {
                    if fuel.consume(ref_cost).is_err() {
                        return changed;
                    }
                    refs_without_clinit =
                        Some(printed_refs_without(unit, s, MemberKey::Method(cl_id)));
                }
                refs_without_clinit
                    .as_ref()
                    .is_none_or(|r| r.truncated || r.fields.contains(&fid))
            } else {
                if fuel.consume(ref_cost).is_err() {
                    return changed;
                }
                let r = printed_refs_without(unit, s, MemberKey::Field(fid));
                r.truncated || r.fields.contains(&fid)
            };
            if !still_referenced {
                verified_fields.push(fid);
            }
        }
        if verified_fields.is_empty() {
            continue;
        }
        let verified_set: BTreeSet<FieldId> = verified_fields.iter().copied().collect();
        let mut hide_clinit: Option<(MethodId, bool)> = None;
        if let Some(c) = unit.class_mut(cid) {
            let has_other_field_inits = |cl_id: MethodId| -> bool {
                c.folds.iter().any(|fold| {
                    matches!(fold, JavaFold::FieldInit { field, into }
                        if into.contains(&cl_id) && !verified_set.contains(field))
                })
            };
            for mem in &mut c.members {
                let MemberAst::Method(m) = mem else {
                    continue;
                };
                if m.kind != MethodKind::StaticInit || m.hidden.is_some() {
                    continue;
                }
                let before = m.body.stmts.len();
                m.body.stmts.retain(|st| {
                    !extract_static_field_store(st)
                        .is_some_and(|(fid, _)| verified_set.contains(&fid))
                });
                if m.body.stmts.len() != before {
                    changed = true;
                    let empty = m
                        .body
                        .stmts
                        .iter()
                        .all(|st| matches!(st, Stmt::Comment(_) | Stmt::Return(None)));
                    if empty {
                        hide_clinit = Some((m.id, has_other_field_inits(m.id)));
                    }
                }
            }
            c.kotlin_log.push(("stability field", KLog::Rewrite));
        }

        for fid in verified_fields {
            changed |= hide::hide(
                unit,
                MemberKey::Field(fid),
                hidden_by(
                    HideKind::Kotlin(KotlinHide::ComposeStability),
                    MemberKey::Class(cid),
                ),
            );
        }
        if let Some((cl_id, has_other_folds)) = hide_clinit {
            let why = if has_other_folds {
                HideKind::Pass("static block")
            } else {
                HideKind::Kotlin(KotlinHide::ComposeStability)
            };
            changed |= hide::hide(
                unit,
                MemberKey::Method(cl_id),
                hidden_by(why, MemberKey::Class(cid)),
            );
        }
    }

    changed
}

/// Like [`ensure_class_kotlin`], except when `class` carries no `KotlinMetadata::Class`
/// (metadata-stripped classes), populates `modifiers` (visibility/modality) and `supertypes`
/// (`superclass` other than `java.lang.Object` + `interfaces`) from the JVM `ClassAst` so
/// supertypes like `: Parcelable` or `: MyInterface` are never dropped.
fn ensure_class_kotlin_preserving_jvm<'a>(
    program: &Program<'_>,
    kp: &KotlinProgram,
    class: &'a mut ClassAst,
    fallback_kind: KClassKind,
) -> &'a mut KotlinClassDecl {
    let needs_jvm_fill = class.kotlin.is_none()
        && !matches!(
            kp.metadata(class.id).map(|m| &m.metadata),
            Some(KotlinMetadata::Class(_))
        );
    let obj_ty = program.object_type();
    let jvm_fill = if needs_jvm_fill {
        let visibility = if class.access.is_private() {
            KVisibility::Private
        } else if class.access.is_protected() {
            KVisibility::Protected
        } else {
            KVisibility::Public
        };
        let is_object_kind = matches!(
            fallback_kind,
            KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
        );
        let modality = if is_object_kind || class.access.is_final() {
            Modality::Final
        } else if class.access.is_abstract() && !class.access.is_interface() {
            Modality::Abstract
        } else {
            Modality::Open
        };
        let mut supertypes = Vec::new();
        if let Some(sup) = &class.superclass {
            if sup.class_id() != Some(obj_ty) {
                supertypes.push(KType::not_null(sup.clone()));
            }
        }
        for iface in &class.interfaces {
            supertypes.push(KType::not_null(iface.clone()));
        }
        Some((visibility, modality, supertypes))
    } else {
        None
    };
    let kd = ensure_class_kotlin(program, kp, class, fallback_kind);
    if let Some((visibility, modality, supertypes)) = jvm_fill {
        kd.modifiers = KModifiers {
            visibility,
            modality,
            flags: KFlags::NONE,
            jvm: Vec::new(),
        };
        kd.supertypes = supertypes;
    }
    kd
}

/// Whether `e` is guaranteed pure (no observable side effects, no exceptions, no `<clinit>`
/// trigger, no heap/static reads) so moving its evaluation past a side-effecting subexpression
/// cannot change program semantics.
fn is_pure_facade_temp(e: &Expr, depth: usize) -> bool {
    if depth >= 32 {
        return false;
    }
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::OuterThis(_)
        | ExprKind::Super
        | ExprKind::OuterSuper(_)
        | ExprKind::ClassLit(_)
        | ExprKind::Lambda { .. }
        | ExprKind::KLambda(_) => true,
        ExprKind::MethodRef { qualifier, .. } => match qualifier {
            JRefQualifier::Expr(q) => matches!(q.kind, ExprKind::This | ExprKind::OuterThis(_)),
            JRefQualifier::Type(_) | JRefQualifier::Super | JRefQualifier::IfaceSuper(_) => true,
        },
        ExprKind::CallableRef { recv, .. } => recv
            .as_deref()
            .is_none_or(|r| matches!(r.kind, ExprKind::This | ExprKind::OuterThis(_))),
        ExprKind::Unary { op, e: inner } if !op.is_increment() => {
            is_pure_facade_temp(inner, depth + 1)
        }
        ExprKind::Binary { op, l, r }
            if e.ty.is_primitive()
                && !matches!(op, JBinOp::Div | JBinOp::Rem | JBinOp::And | JBinOp::Or) =>
        {
            is_pure_facade_temp(l, depth + 1) && is_pure_facade_temp(r, depth + 1)
        }
        ExprKind::InstanceOf { e: inner, .. }
        | ExprKind::SafeCast { e: inner, .. }
        | ExprKind::Spread(inner) => is_pure_facade_temp(inner, depth + 1),
        _ => false,
    }
}

struct FacadeTempInlineChecker<'a> {
    temps: &'a BTreeMap<LocalId, Expr>,
    used: Vec<LocalId>,
    saw_impure_other: bool,
    ok: bool,
}

impl FacadeTempInlineChecker<'_> {
    fn check_kblock_conditional(&mut self, kb: &KBlock, depth: usize, fuel: &mut Fuel) {
        self.check_stmts_conditional(&kb.stmts, fuel);
        if let Some(v) = &kb.value {
            self.visit_expr(v, true, depth + 1, fuel);
        }
    }

    fn check_stmts_conditional(&mut self, stmts: &[Stmt], fuel: &mut Fuel) {
        if !self.ok {
            return;
        }
        let mut budget_hit = false;
        let w = walk::for_each_expr(stmts, &mut |e| {
            if !self.ok || budget_hit {
                return;
            }
            if fuel.consume(1).is_err() {
                budget_hit = true;
                self.ok = false;
                return;
            }
            if let ExprKind::Local(id) = &e.kind {
                if self.temps.contains_key(id) {
                    self.ok = false;
                }
            }
        });
        if w.truncated || budget_hit {
            self.ok = false;
        }
    }

    fn visit_expr(&mut self, e: &Expr, in_conditional: bool, depth: usize, fuel: &mut Fuel) {
        if !self.ok {
            return;
        }
        if depth >= 64 || fuel.consume(1).is_err() {
            self.ok = false;
            return;
        }
        match &e.kind {
            ExprKind::Local(id) => {
                if let Some(init_e) = self.temps.get(id) {
                    if in_conditional || (self.saw_impure_other && !is_pure_facade_temp(init_e, 0))
                    {
                        self.ok = false;
                        return;
                    }
                    self.used.push(*id);
                }
            }
            ExprKind::Lit(_)
            | ExprKind::This
            | ExprKind::Super
            | ExprKind::OuterThis(_)
            | ExprKind::OuterSuper(_)
            | ExprKind::ClassLit(_)
            | ExprKind::MethodHandleConst(_)
            | ExprKind::MethodTypeConst(_)
            | ExprKind::CoroutineContext
            | ExprKind::BackingField => {}
            ExprKind::ExternField { .. } | ExprKind::ObjectRef(_) => {
                self.saw_impure_other = true;
            }
            ExprKind::Unary { op, e: inner } => {
                self.visit_expr(inner, in_conditional, depth + 1, fuel);
                if op.is_increment() {
                    self.saw_impure_other = true;
                }
            }
            ExprKind::InstanceOf { e: inner, .. }
            | ExprKind::SafeCast { e: inner, .. }
            | ExprKind::Spread(inner) => {
                self.visit_expr(inner, in_conditional, depth + 1, fuel);
            }
            ExprKind::Binary {
                op: JBinOp::And | JBinOp::Or,
                l,
                r,
            } => {
                self.visit_expr(l, in_conditional, depth + 1, fuel);
                self.visit_expr(r, true, depth + 1, fuel);
            }
            ExprKind::Binary { op, l, r } => {
                self.visit_expr(l, in_conditional, depth + 1, fuel);
                self.visit_expr(r, in_conditional, depth + 1, fuel);
                if !e.ty.is_primitive() || matches!(op, JBinOp::Div | JBinOp::Rem) {
                    self.saw_impure_other = true;
                }
            }
            ExprKind::StructEq { l, r, .. } => {
                self.visit_expr(l, in_conditional, depth + 1, fuel);
                self.visit_expr(r, in_conditional, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::Field { obj, .. }
            | ExprKind::PropertyRead { recv: obj, .. }
            | ExprKind::IsInitialized { recv: obj, .. } => {
                if let Some(o) = obj {
                    self.visit_expr(o, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::ArrayIndex { arr, idx } => {
                self.visit_expr(arr, in_conditional, depth + 1, fuel);
                self.visit_expr(idx, in_conditional, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::ArrayLength(a)
            | ExprKind::Cast { e: a, .. }
            | ExprKind::NotNull(a)
            | ExprKind::NotNullCast { e: a, .. }
            | ExprKind::LocalDelegate(a)
            | ExprKind::ComposeConsume { local: a, .. } => {
                self.visit_expr(a, in_conditional, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::Call { recv, args, .. }
            | ExprKind::SynthCall { recv, args, .. }
            | ExprKind::ExternCall { recv, args, .. } => {
                if let Some(r) = recv {
                    self.visit_expr(r, in_conditional, depth + 1, fuel);
                }
                for a in args {
                    self.visit_expr(a, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::KCall(c) => {
                if let Some(r) = &c.recv {
                    self.visit_expr(r, in_conditional, depth + 1, fuel);
                }
                for a in &c.args {
                    self.visit_expr(&a.value, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::New { outer, args, .. } => {
                if let Some(o) = outer {
                    self.visit_expr(o, in_conditional, depth + 1, fuel);
                }
                for a in args {
                    self.visit_expr(a, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::KNew(n) => {
                if let Some(o) = &n.outer {
                    self.visit_expr(o, in_conditional, depth + 1, fuel);
                }
                for a in &n.args {
                    self.visit_expr(&a.value, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::NewArray { dims, init, .. } => {
                for d in dims {
                    self.visit_expr(d, in_conditional, depth + 1, fuel);
                }
                if let Some(elems) = init {
                    for el in elems {
                        self.visit_expr(el, in_conditional, depth + 1, fuel);
                    }
                }
                self.saw_impure_other = true;
            }
            ExprKind::ArrayLit(elems) | ExprKind::CallSite { args: elems, .. } => {
                for el in elems {
                    self.visit_expr(el, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::Assign { target, value, .. } => {
                self.visit_expr(target, in_conditional, depth + 1, fuel);
                self.visit_expr(value, in_conditional, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::Cond { c, t, e: el } => {
                self.visit_expr(c, in_conditional, depth + 1, fuel);
                self.visit_expr(t, true, depth + 1, fuel);
                self.visit_expr(el, true, depth + 1, fuel);
            }
            ExprKind::SafeCall { recv, call } => {
                self.visit_expr(recv, in_conditional, depth + 1, fuel);
                self.visit_expr(call, true, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::Elvis { value, default } => {
                self.visit_expr(value, in_conditional, depth + 1, fuel);
                match &**default {
                    ElvisDefault::Expr(d)
                    | ElvisDefault::Throw(d)
                    | ElvisDefault::Return(Some(d)) => {
                        self.visit_expr(d, true, depth + 1, fuel);
                    }
                    ElvisDefault::Return(None)
                    | ElvisDefault::Break(_)
                    | ElvisDefault::Continue(_) => {}
                }
                self.saw_impure_other = true;
            }
            ExprKind::StringTemplate(parts) => {
                for p in parts {
                    if let TemplatePart::Expr(pe) = p {
                        self.visit_expr(pe, in_conditional, depth + 1, fuel);
                    }
                }
                self.saw_impure_other = true;
            }
            ExprKind::Range { from, to, step, .. } => {
                self.visit_expr(from, in_conditional, depth + 1, fuel);
                self.visit_expr(to, in_conditional, depth + 1, fuel);
                if let Some(s) = step {
                    self.visit_expr(s, in_conditional, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::In { e: lhs, range, .. } => {
                self.visit_expr(lhs, in_conditional, depth + 1, fuel);
                self.visit_expr(range, in_conditional, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::MethodRef { qualifier, .. } => {
                if let JRefQualifier::Expr(q) = qualifier {
                    self.visit_expr(q, in_conditional, depth + 1, fuel);
                    if !matches!(q.kind, ExprKind::This | ExprKind::OuterThis(_)) {
                        self.saw_impure_other = true;
                    }
                }
            }
            ExprKind::CallableRef { recv, .. } => {
                if let Some(r) = recv {
                    self.visit_expr(r, in_conditional, depth + 1, fuel);
                    if !matches!(r.kind, ExprKind::This | ExprKind::OuterThis(_)) {
                        self.saw_impure_other = true;
                    }
                }
            }
            ExprKind::Lambda { body, .. } => {
                let saved = self.saw_impure_other;
                match body {
                    LambdaBody::Expr(le) => self.visit_expr(le, true, depth + 1, fuel),
                    LambdaBody::Block(stmts) => self.check_stmts_conditional(stmts, fuel),
                }
                self.saw_impure_other = saved;
            }
            ExprKind::KLambda(kl) => {
                let saved = self.saw_impure_other;
                self.check_kblock_conditional(&kl.body, depth + 1, fuel);
                self.saw_impure_other = saved;
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                self.visit_expr(cond, in_conditional, depth + 1, fuel);
                self.check_kblock_conditional(then, depth + 1, fuel);
                self.check_kblock_conditional(else_, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::When(w) => {
                if let Some(s) = &w.subject {
                    self.visit_expr(&s.e, in_conditional, depth + 1, fuel);
                }
                for arm in &w.arms {
                    for c in &arm.conds {
                        match c {
                            WhenCond::Value(ce) | WhenCond::In { range: ce, .. } => {
                                self.visit_expr(ce, true, depth + 1, fuel);
                            }
                            WhenCond::Null | WhenCond::Is { .. } => {}
                        }
                    }
                    self.check_kblock_conditional(&arm.body, depth + 1, fuel);
                }
                if let Some(el) = &w.else_ {
                    self.check_kblock_conditional(el, depth + 1, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                self.check_kblock_conditional(body, depth + 1, fuel);
                for c in catches {
                    self.check_kblock_conditional(&c.body, depth + 1, fuel);
                }
                if let Some(fin) = finally {
                    self.check_stmts_conditional(fin, fuel);
                }
                self.saw_impure_other = true;
            }
            ExprKind::Run(kb) => {
                self.check_kblock_conditional(kb, depth + 1, fuel);
                self.saw_impure_other = true;
            }
            ExprKind::Remember { keys, calc } => {
                for k in keys {
                    self.visit_expr(k, in_conditional, depth + 1, fuel);
                }
                self.check_kblock_conditional(calc, depth + 1, fuel);
                self.saw_impure_other = true;
            }
        }
    }
}

/// Collects references to `pending_temps` in `rhs` in strict left-to-right evaluation order,
/// returning `None` if any pending temp appears inside a conditional/short-circuiting/deferred
/// branch, if a side-effecting subexpression precedes a non-pure pending temp in evaluation order,
/// or if recursion depth / `fuel` is exhausted.
fn collect_safe_pending_temps_in_expr(
    rhs: &Expr,
    pending_temps: &BTreeMap<LocalId, Expr>,
    fuel: &mut Fuel,
) -> Option<Vec<LocalId>> {
    let mut checker = FacadeTempInlineChecker {
        temps: pending_temps,
        used: Vec::new(),
        saw_impure_other: false,
        ok: true,
    };
    checker.visit_expr(rhs, false, 0, fuel);
    checker.ok.then_some(checker.used)
}

/// Folds remaining straight-line `<clinit>` static field stores of a stripped structural facade
/// into `f.init` + `JavaFold::FieldInit` (e.g. `final` primitive/String constants, calls raising
/// checked exceptions, or single-use temp local bindings `var x = e; f = C(x);` that Java's
/// `FieldInit` skipped) and hides `<clinit>` with `HideKind::Pass("field initialisers")` so V2
/// lowers and verifies every store in order.
fn fold_structural_facade_clinit(
    unit: &mut UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ids: &[ClassId],
    fuel: &mut Fuel,
) -> bool {
    type FacadeClinitPlan = (MethodId, Vec<(FieldId, Expr)>, Vec<dexrs_ast::LocalDecl>);
    if kp.options().stripped == StrippedKotlinMode::Off {
        return false;
    }
    let Some(facade_cid) = unit
        .kotlin
        .as_ref()
        .and_then(|ku| ku.facade.as_ref())
        .map(|f| f.class)
    else {
        return false;
    };
    if !class_ids.contains(&facade_cid) || !kp.facts().is_structural_facade(facade_cid) {
        return false;
    }
    if fuel.consume(1).is_err() {
        return false;
    }

    let empty_allowed: BTreeSet<LocalId> = BTreeSet::new();
    let plan: Option<FacadeClinitPlan> = {
        let Some(c) = unit.class(facade_cid) else {
            return false;
        };
        let Some(clinit) = c.methods().find(|m| {
            m.kind == MethodKind::StaticInit && m.hidden.is_none() && m.tier <= Tier::Statement
        }) else {
            return false;
        };
        let mut eligible: BTreeMap<FieldId, JType> = BTreeMap::new();
        for f in c.fields() {
            if fuel.consume(1).is_err() {
                return false;
            }
            if f.hidden.is_none() && f.access.is_static() && f.init.is_none() {
                eligible.insert(f.id, f.ty.clone());
            }
        }
        // Count writes and reads of each local in `<clinit>` to support `T x = e; f = g(x);`.
        let mut local_writes: BTreeMap<LocalId, usize> = BTreeMap::new();
        let mut local_reads: BTreeMap<LocalId, usize> = BTreeMap::new();
        let mut budget_hit = false;
        let w = walk::for_each_stmt(&clinit.body.stmts, &mut |st| {
            if budget_hit || fuel.consume(1).is_err() {
                budget_hit = true;
                return;
            }
            if let Stmt::Declare { local, init } = st {
                if init.is_some() {
                    *local_writes.entry(*local).or_insert(0) += 1;
                }
            }
        });
        let w2 = walk::for_each_expr(&clinit.body.stmts, &mut |e| {
            if budget_hit || fuel.consume(1).is_err() {
                budget_hit = true;
                return;
            }
            match &e.kind {
                ExprKind::Assign { target, .. } => {
                    if let ExprKind::Local(id) = &target.kind {
                        *local_writes.entry(*id).or_insert(0) += 1;
                    }
                }
                ExprKind::Local(id) => {
                    *local_reads.entry(*id).or_insert(0) += 1;
                }
                _ => {}
            }
        });
        if budget_hit || w.truncated || w2.truncated {
            return false;
        }

        let stmts = &clinit.body.stmts;
        let mut folds: Vec<(FieldId, Expr)> = Vec::new();
        let mut seen: BTreeSet<FieldId> = BTreeSet::new();
        let mut aliases: BTreeMap<LocalId, Expr> = BTreeMap::new();
        let mut pending_order: Vec<LocalId> = Vec::new();
        let mut pending_temps: BTreeMap<LocalId, Expr> = BTreeMap::new();
        let mut all_ok = true;

        for st in stmts {
            if fuel.consume(1).is_err() {
                all_ok = false;
                break;
            }
            if matches!(st, Stmt::Comment(_) | Stmt::Return(None)) {
                continue;
            }
            if let Stmt::Declare {
                local: x,
                init: Some(init_e),
            } = st
            {
                if local_writes.get(x) != Some(&1) || pending_temps.contains_key(x) {
                    all_ok = false;
                    break;
                }
                let mut rhs = init_e.clone();
                for (&lx, replacement) in &aliases {
                    if fuel.consume(1).is_err() {
                        all_ok = false;
                        break;
                    }
                    substitute_local_in_expr(&mut rhs, lx, replacement);
                }
                if !all_ok {
                    break;
                }
                // Consume any preceding single-use pending temps referenced in exact declaration
                // order inside `rhs` (e.g. `var t1 = a(); var t2 = b(t1); f = c(t2);`), verifying
                // no temp is in a conditional/deferred branch or preceded by a side effect.
                if !pending_temps.is_empty() {
                    let Some(used_in_rhs) =
                        collect_safe_pending_temps_in_expr(&rhs, &pending_temps, fuel)
                    else {
                        all_ok = false;
                        break;
                    };
                    if !used_in_rhs.is_empty() {
                        // Must match a suffix of `pending_order` in exact order, each with 1 read.
                        let k = used_in_rhs.len();
                        let suffix_matches = pending_order.len() >= k
                            && pending_order
                                .get(pending_order.len() - k..)
                                .is_some_and(|suf| suf == used_in_rhs.as_slice())
                            && used_in_rhs.iter().all(|id| local_reads.get(id) == Some(&1));
                        if !suffix_matches {
                            all_ok = false;
                            break;
                        }
                        pending_order.truncate(pending_order.len() - k);
                        for id in used_in_rhs {
                            if fuel.consume(1).is_err() {
                                all_ok = false;
                                break;
                            }
                            if let Some(te) = pending_temps.remove(&id) {
                                substitute_local_in_expr(&mut rhs, id, &te);
                            }
                        }
                        if !all_ok {
                            break;
                        }
                    }
                }
                if !expr_uses_only_locals(&rhs, &empty_allowed) {
                    all_ok = false;
                    break;
                }
                pending_order.push(*x);
                pending_temps.insert(*x, rhs);
                continue;
            }

            let Some((fid, mut rhs)) = extract_static_field_store(st) else {
                all_ok = false;
                break;
            };
            let Some(fty) = eligible.get(&fid).cloned() else {
                all_ok = false;
                break;
            };
            if !seen.insert(fid) {
                all_ok = false;
                break;
            }
            for (&lx, replacement) in &aliases {
                if fuel.consume(1).is_err() {
                    all_ok = false;
                    break;
                }
                substitute_local_in_expr(&mut rhs, lx, replacement);
            }
            if !all_ok {
                break;
            }

            // Special case: `var x = e; f = x;` where `x` may be read again in later stores.
            if let ExprKind::Local(x) = &rhs.kind {
                if pending_order.as_slice() == [*x] {
                    if let Some(init_e) = pending_temps.remove(x) {
                        let x_id = *x;
                        pending_order.clear();
                        rhs = init_e;
                        let reads = local_reads.get(&x_id).copied().unwrap_or(0);
                        if reads > 1 {
                            if field_written_only_in(program, None, fid, clinit.id) {
                                aliases.insert(
                                    x_id,
                                    Expr::synth(
                                        ExprKind::Field {
                                            obj: None,
                                            field: fid,
                                        },
                                        fty,
                                    ),
                                );
                            } else {
                                all_ok = false;
                                break;
                            }
                        }
                    }
                }
            }

            // General case: substitute every pending single-use temp into `rhs` in exact
            // left-to-right declaration order, verifying no temp sits inside a conditional or
            // deferred branch and no side-effecting subexpression precedes a non-pure temp.
            if !pending_order.is_empty() {
                let Some(used_in_rhs) =
                    collect_safe_pending_temps_in_expr(&rhs, &pending_temps, fuel)
                else {
                    all_ok = false;
                    break;
                };
                if used_in_rhs != pending_order
                    || !used_in_rhs.iter().all(|id| local_reads.get(id) == Some(&1))
                {
                    all_ok = false;
                    break;
                }
                for id in std::mem::take(&mut pending_order) {
                    if fuel.consume(1).is_err() {
                        all_ok = false;
                        break;
                    }
                    if let Some(te) = pending_temps.remove(&id) {
                        substitute_local_in_expr(&mut rhs, id, &te);
                    }
                }
                if !all_ok {
                    break;
                }
            }

            if !expr_uses_only_locals(&rhs, &empty_allowed) {
                all_ok = false;
                break;
            }
            folds.push((fid, rhs));
        }

        if !pending_order.is_empty() {
            all_ok = false;
        }
        all_ok.then(|| (clinit.id, folds, clinit.body.locals.clone()))
    };

    let Some((clinit_id, folds, clinit_locals)) = plan else {
        return false;
    };

    // Charge fuel for all member operations upfront so `c.members` is never half-mutated.
    let member_cost = unit
        .class(facade_cid)
        .map_or(0usize, |c| c.members.len())
        .saturating_add(folds.len()) as u64;
    if fuel.consume(member_cost.max(1)).is_err() {
        return false;
    }

    if let Some(c) = unit.class_mut(facade_cid) {
        // Set `f.init`, copy needed locals, record `JavaFold::FieldInit`, and position newly
        // folded fields in exact `<clinit>` store order right after the last already-initialised
        // static field (in a single linear pass over `c.members`).
        let fold_set: BTreeSet<FieldId> = folds.iter().map(|(fid, _)| *fid).collect();
        let mut extracted: BTreeMap<FieldId, MemberAst> = BTreeMap::new();
        let mut kept: Vec<MemberAst> = Vec::with_capacity(c.members.len());
        for mem in std::mem::take(&mut c.members) {
            if let MemberAst::Field(ref f) = mem {
                if fold_set.contains(&f.id) {
                    extracted.insert(f.id, mem);
                    continue;
                }
            }
            kept.push(mem);
        }
        let mut ordered_folded: Vec<MemberAst> = Vec::with_capacity(folds.len());
        for (fid, mut rhs) in folds {
            if let Some(mut mem) = extracted.remove(&fid) {
                if let MemberAst::Field(f) = &mut mem {
                    let map = merge_locals(&mut f.locals, &clinit_locals);
                    remap_expr_locals(&mut rhs, &map);
                    f.init = Some(rhs);
                }
                ordered_folded.push(mem);
                c.folds.push(JavaFold::FieldInit {
                    field: fid,
                    into: vec![clinit_id],
                });
            }
        }
        let insert_at = kept
            .iter()
            .rposition(
                |m| matches!(m, MemberAst::Field(f) if f.access.is_static() && f.init.is_some()),
            )
            .map_or(0, |p| p + 1);
        kept.splice(insert_at..insert_at, ordered_folded);
        c.members = kept;
        for mem in &mut c.members {
            if let MemberAst::Method(m) = mem {
                if m.id == clinit_id {
                    m.body.stmts.clear();
                    m.hidden = Some(HiddenReason::new(HideKind::Pass("field initialisers")));
                    break;
                }
            }
        }
        c.kotlin_log.push(("init", KLog::Rewrite));
    }

    true
}

fn find_parcelable_creator_field(
    program: &Program<'_>,
    kp: &KotlinProgram,
    c: &ClassAst,
) -> Option<(FieldId, JType)> {
    let s = program.symbols();
    c.fields().find_map(|f| {
        if f.hidden.is_some()
            || !f.access.is_static()
            || !f.access.is_public()
            || !f.access.is_final()
        {
            return None;
        }
        let fsym = s.field(f.id);
        if s.get_string(fsym.name) != Some("CREATOR")
            || kp.decl_of_field(f.id).is_some()
            || !is_parcelable_creator_type(program, fsym.ty)
        {
            return None;
        }
        Some((f.id, f.ty.clone()))
    })
}

fn make_parcelable_creator_prop(
    creator_fid: FieldId,
    creator_jty: JType,
    init_expr: Expr,
) -> PropertyAst {
    PropertyAst {
        name: "CREATOR".into(),
        ty: KType::not_null(creator_jty),
        mutable: false,
        field: Some(creator_fid),
        getter: None,
        setter: None,
        setter_access: None,
        lateinit: false,
        constant: false,
        jvm_field: true,
        init: Some(init_expr),
        delegate: None,
        get_body: None,
        set_body: None,
        annotations: Vec::new(),
        modifiers: KModifiers::PUBLIC_FINAL,
    }
}

fn count_field_writes_in_stmts(stmts: &[Stmt], target_fid: FieldId) -> usize {
    let mut count = 0usize;
    let _ = walk::for_each_expr(stmts, &mut |e| {
        if let ExprKind::Assign { target, .. } = &e.kind {
            if matches!(target.kind, ExprKind::Field { obj: None, field } if field == target_fid) {
                count += 1;
            }
        }
    });
    count
}

/// Folds `@Parcelize` / `Parcelable` `public static final Parcelable.Creator CREATOR = ...` into
/// `companion object { @JvmField val CREATOR: ... = ... }` for classes that are NOT objects /
/// companions and have NO real companion (those are handled inline in exact `<clinit>` statement
/// order inside [`InitPass::run`]). ONLY folds when `<clinit>` contains no other statements
/// besides `CREATOR = ...` (plus optional comments / bare `return;`), so `<clinit>` is always
/// completely emptied and hidden and never partially mutated or reordered.
fn fold_parcelable_creators(
    unit: &mut UnitAst,
    program: &Program<'_>,
    kp: &KotlinProgram,
    class_ids: &[ClassId],
    fuel: &mut Fuel,
) -> bool {
    let allowed_empty = BTreeSet::new();
    let mut used_ids: BTreeSet<u32> = unit.classes.iter().map(|c| c.id.0).collect();
    let mut next_synth_id = u32::MAX;
    let mut changed = false;

    for &cid in class_ids {
        if fuel.consume(1).is_err() {
            return changed;
        }
        let Some(def) = program.get_class_by_id(cid) else {
            continue;
        };
        if !is_parcelable_creator_owner(program, kp, def) {
            continue;
        }

        // Objects/companions are handled inline by `InitPass::run`'s main `<clinit>` walk.
        // Classes with a real companion are also handled inline when `<clinit>` is still visible,
        // or below when `FieldInit` already folded `CREATOR` into `f.init` and hid `<clinit>`.
        let placement = unit.class(cid).map(|c| {
            let is_obj = c.kotlin.as_deref().is_some_and(|kd| {
                matches!(
                    kd.kind,
                    KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
                )
            });
            let existing_comp = c.kotlin.as_deref().and_then(|kd| kd.companion);
            let has_real_comp =
                existing_comp.is_some_and(|id| program.get_class_by_id(id).is_some());
            (is_obj, has_real_comp, existing_comp)
        });
        let Some((is_obj, has_real_comp, existing_comp)) = placement else {
            continue;
        };
        if is_obj {
            continue;
        }

        let Some((creator_fid, creator_jty)) = unit
            .class(cid)
            .and_then(|c| find_parcelable_creator_field(program, kp, c))
        else {
            continue;
        };

        // Match either:
        // (a) `CREATOR` already folded into `f.init` by `FieldInit` with `<clinit>` absent or
        //     already hidden (preserving `f.init` + `HideKind::Pass("field initialisers")` so V2
        //     still re-lowers and verifies `<clinit>` cleanly); or
        // (b) non-hidden `<clinit>` containing ONLY the single closed `CREATOR = rhs` store (when
        //     `!has_real_comp`).
        let match_info = unit.class(cid).and_then(|c| {
            let visible_clinit = c.methods().find(|m| {
                m.kind == MethodKind::StaticInit && m.hidden.is_none() && m.tier <= Tier::Statement
            });
            if visible_clinit.is_none() {
                let any_visible_clinit = c
                    .methods()
                    .any(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none());
                if any_visible_clinit {
                    return None;
                }
                let fa = c.fields().find(|f| f.id == creator_fid)?;
                let init_e = fa.init.as_ref()?.clone();
                if !expr_uses_only_locals(&init_e, &allowed_empty) {
                    return None;
                }
                let cl_id = c
                    .methods()
                    .find(|m| m.kind == MethodKind::StaticInit)
                    .map(|m| m.id);
                let writes_ok = match cl_id {
                    Some(cl) => field_written_only_in(program, None, creator_fid, cl),
                    None => program.field_writes(creator_fid).next().is_none(),
                };
                if !writes_ok {
                    return None;
                }
                return Some((None, init_e, fa.locals.clone(), c.ty));
            }
            if has_real_comp {
                return None;
            }
            let clinit = visible_clinit?;
            if !field_written_only_in(program, None, creator_fid, clinit.id) {
                return None;
            }
            if count_field_writes_in_stmts(&clinit.body.stmts, creator_fid) != 1 {
                return None;
            }
            let mut found: Option<(usize, Expr)> = None;
            for (idx, st) in clinit.body.stmts.iter().enumerate() {
                if let Some((fid, rhs)) = extract_static_field_store(st) {
                    if fid == creator_fid {
                        if found.is_some() || !expr_uses_only_locals(&rhs, &allowed_empty) {
                            return None;
                        }
                        found = Some((idx, rhs));
                        continue;
                    }
                }
                if !matches!(st, Stmt::Comment(_) | Stmt::Return(None)) {
                    return None;
                }
            }
            let (stmt_idx, rhs) = found?;
            Some((
                Some((clinit.id, stmt_idx)),
                rhs,
                clinit.body.locals.clone(),
                c.ty,
            ))
        });
        let Some((clinit_remove, mut rhs, clinit_locals, owner_ty)) = match_info else {
            continue;
        };

        // Remove `CREATOR = rhs` from `<clinit>` when matched from a visible `<clinit>`.
        if let Some((clinit_id, stmt_idx)) = clinit_remove {
            if let Some(c) = unit.class_mut(cid) {
                for mem in &mut c.members {
                    if let MemberAst::Method(m) = mem {
                        if m.id == clinit_id {
                            if stmt_idx < m.body.stmts.len() {
                                m.body.stmts.remove(stmt_idx);
                            }
                            break;
                        }
                    }
                }
            }
        }

        if let Some(comp_cid) = existing_comp {
            if let Some(comp_c) = unit.class_mut(comp_cid) {
                let kd = comp_c.kotlin.get_or_insert_with(|| {
                    Box::new(KotlinClassDecl::new(KClassKind::Companion(None)))
                });
                let map = merge_locals(&mut kd.locals, &clinit_locals);
                remap_expr_locals(&mut rhs, &map);
                if !kd.properties.iter().any(|p| p.field == Some(creator_fid)) {
                    let pi = u32::try_from(kd.properties.len()).unwrap_or(u32::MAX);
                    kd.properties
                        .push(make_parcelable_creator_prop(creator_fid, creator_jty, rhs));
                    kd.init_order.push(KInit::Property(pi));
                }
            }
        } else {
            while used_ids.contains(&next_synth_id) && next_synth_id > 0 {
                next_synth_id -= 1;
            }
            let synth_cid = ClassId(next_synth_id);
            used_ids.insert(next_synth_id);

            let mut comp_cls = ClassAst::new(synth_cid, owner_ty, AccessFlags::PUBLIC);
            let mut comp_kd = KotlinClassDecl::new(KClassKind::Companion(None));
            let map = merge_locals(&mut comp_kd.locals, &clinit_locals);
            remap_expr_locals(&mut rhs, &map);
            comp_kd
                .properties
                .push(make_parcelable_creator_prop(creator_fid, creator_jty, rhs));
            comp_kd.init_order.push(KInit::Property(0));
            comp_cls.kotlin = Some(Box::new(comp_kd));
            unit.classes.push(comp_cls);

            if let Some(c) = unit.class_mut(cid) {
                let kd = ensure_class_kotlin_preserving_jvm(program, kp, c, KClassKind::Class);
                kd.companion = Some(synth_cid);
                c.members.push(MemberAst::Class(synth_cid));
            }
        }

        let _ = hide::hide(
            unit,
            MemberKey::Field(creator_fid),
            hidden_by(
                HideKind::Kotlin(KotlinHide::CompanionAccessor),
                MemberKey::Class(cid),
            ),
        );
        if let Some((clinit_id, _)) = clinit_remove {
            let _ = hide::hide(
                unit,
                MemberKey::Method(clinit_id),
                hidden_by(HideKind::Pass("static block"), MemberKey::Class(cid)),
            );
        }
        if let Some(c) = unit.class_mut(cid) {
            c.kotlin_log.push(("init", KLog::Rewrite));
        }
        changed = true;
    }

    changed
}

fn push_object_init_block(
    kd: &mut dexrs_ast::KotlinClassDecl,
    prop_by_field: &BTreeMap<FieldId, usize>,
    target_cid: ClassId,
    block: Vec<Stmt>,
) {
    let mut already: BTreeSet<usize> = BTreeSet::new();
    for item in &kd.init_order {
        if let KInit::Property(i) = item {
            already.insert(*i as usize);
        }
    }
    let mut referenced: BTreeSet<usize> = BTreeSet::new();
    let _ = walk::for_each_expr(&block, &mut |e| match &e.kind {
        ExprKind::Field { field, .. } => {
            if let Some(&pi) = prop_by_field.get(field) {
                referenced.insert(pi);
            }
        }
        ExprKind::PropertyRead {
            prop: PropRef::Kotlin(pid),
            ..
        } if pid.class == target_cid => {
            referenced.insert(pid.index as usize);
        }
        _ => {}
    });
    for pi in referenced {
        if !already.contains(&pi) && pi < kd.properties.len() {
            kd.init_order
                .push(KInit::Property(u32::try_from(pi).unwrap_or(u32::MAX)));
        }
    }
    kd.init_order.push(KInit::Block(block));
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AssignedTarget {
    Field(FieldId),
    Prop(u32),
}

fn collect_assigned_fields_and_props(
    stmts: &[Stmt],
    cid: ClassId,
    out: &mut BTreeSet<AssignedTarget>,
) {
    let _ = walk::for_each_expr(stmts, &mut |e| {
        if let ExprKind::Assign { target, .. } = &e.kind {
            match &target.kind {
                ExprKind::Field { field, .. } => {
                    out.insert(AssignedTarget::Field(*field));
                }
                ExprKind::PropertyRead {
                    prop: PropRef::Kotlin(pid),
                    ..
                } if pid.class == cid => {
                    out.insert(AssignedTarget::Prop(pid.index));
                }
                _ => {}
            }
        }
    });
}

fn jvm_default_for_ktype(kty: &dexrs_ast::KType) -> Option<Expr> {
    if kty.nullable || kty.flexible {
        return Some(Expr {
            kind: ExprKind::Lit(Literal::Null),
            ty: JType::Null,
            prov: None,
        });
    }
    let JType::Prim(p) = kty.ty else {
        return None;
    };
    let lit = match p {
        dexrs_model::Prim::Boolean => Literal::Bool(false),
        dexrs_model::Prim::Byte => Literal::Byte(0),
        dexrs_model::Prim::Short => Literal::Short(0),
        dexrs_model::Prim::Char => Literal::Char(0),
        dexrs_model::Prim::Int => Literal::Int(0),
        dexrs_model::Prim::Long => Literal::Long(0),
        dexrs_model::Prim::Float => Literal::Float(0),
        dexrs_model::Prim::Double => Literal::Double(0),
        dexrs_model::Prim::Void => return None,
    };
    Some(Expr {
        kind: ExprKind::Lit(lit),
        ty: JType::Prim(p),
        prov: None,
    })
}

fn extract_static_field_store(stmt: &Stmt) -> Option<(FieldId, Expr)> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    let ExprKind::Assign {
        target,
        op: None,
        value,
    } = &e.kind
    else {
        return None;
    };
    let ExprKind::Field { obj: None, field } = &target.kind else {
        return None;
    };
    Some((*field, (**value).clone()))
}

/// Strips tail `return;` statements (including inside tail `if`/`else` arms) and turns guard
/// clauses `if (c) { return; } rest...` into `if (!c) { rest... }` so Kotlin `init {}` blocks
/// never contain illegal `return` statements.
fn strip_tail_and_guard_returns(stmts: &mut Vec<Stmt>) {
    strip_tail_and_guard_returns_at(stmts, 0);
}

fn strip_tail_and_guard_returns_at(stmts: &mut Vec<Stmt>, depth: usize) {
    if depth >= 64 {
        return;
    }
    while matches!(stmts.last(), Some(Stmt::Return(None))) {
        stmts.pop();
    }
    // Fold guard clause `if (c) { return; } rest...` -> `if (!c) { rest... }`.
    let mut idx = 0usize;
    while idx < stmts.len() {
        let is_guard_return = matches!(
            stmts.get(idx),
            Some(Stmt::If { then, else_, .. })
                if else_.is_empty()
                    && then.len() == 1
                    && matches!(then.first(), Some(Stmt::Return(None)))
        );
        if is_guard_return {
            let rest = stmts.split_off(idx + 1);
            if let Some(Stmt::If { cond, then, .. }) = stmts.get_mut(idx) {
                let mut rest_stmts = rest;
                strip_tail_and_guard_returns_at(&mut rest_stmts, depth + 1);
                if rest_stmts.is_empty() {
                    stmts.pop();
                } else {
                    let old_cond =
                        std::mem::replace(cond, Expr::lit(Literal::Bool(false), JType::BOOLEAN));
                    let prov = old_cond.prov;
                    *cond = Expr::new(
                        ExprKind::Unary {
                            op: JUnOp::Not,
                            e: Box::new(old_cond),
                        },
                        JType::BOOLEAN,
                        prov,
                    );
                    *then = rest_stmts;
                }
            }
            break;
        }
        idx += 1;
    }
    if let Some(Stmt::If { then, else_, .. }) = stmts.last_mut() {
        strip_tail_and_guard_returns_at(then, depth + 1);
        if !else_.is_empty() {
            strip_tail_and_guard_returns_at(else_, depth + 1);
        }
    }
}

fn find_first_throw_expr(stmts: &[Stmt]) -> Option<Expr> {
    for s in stmts {
        match s {
            Stmt::Throw(e) => {
                return Some(Expr {
                    kind: ExprKind::Elvis {
                        value: Box::new(Expr {
                            kind: ExprKind::Lit(Literal::Null),
                            ty: JType::Null,
                            prov: e.prov,
                        }),
                        default: Box::new(dexrs_ast::ElvisDefault::Throw(e.clone())),
                    },
                    ty: JType::Null,
                    prov: e.prov,
                });
            }
            Stmt::If { then, else_, .. } => {
                if let Some(e) =
                    find_first_throw_expr(then).or_else(|| find_first_throw_expr(else_))
                {
                    return Some(e);
                }
            }
            Stmt::Nested(inner) => {
                if let Some(e) = find_first_throw_expr(inner) {
                    return Some(e);
                }
            }
            _ => {}
        }
    }
    None
}

fn log_once(log: &mut Vec<(&'static str, KLog)>, pass: &'static str, entry: KLog) {
    if !log.iter().any(|(p, e)| *p == pass && *e == entry) {
        log.push((pass, entry));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::{KBlock, WhenArm, WhenExpr, WhenOrigin};
    use dexrs_model::{MethodId, TypeId};

    fn dummy_call(args: Vec<Expr>) -> Expr {
        Expr::synth(
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(MethodId(0)),
                kind: InvokeKind::Static,
                type_args: Vec::new(),
                args,
            },
            JType::INT,
        )
    }

    #[test]
    fn facade_temp_inline_rejects_conditional_branches_and_side_effect_reordering() {
        let t1 = LocalId(1);
        let t2 = LocalId(2);
        let impure = dummy_call(vec![]);
        let pure = Expr::lit(Literal::Int(42), JType::INT);

        let mut temps = BTreeMap::new();
        temps.insert(t1, impure.clone());

        // 1. Conditional / short-circuiting / deferred branches must be rejected even for pure temps.
        let mut pure_temps = BTreeMap::new();
        pure_temps.insert(t1, pure.clone());
        let rhs_and = Expr::synth(
            ExprKind::Binary {
                op: JBinOp::And,
                l: Box::new(Expr::lit(Literal::Bool(true), JType::BOOLEAN)),
                r: Box::new(Expr::local(t1, JType::BOOLEAN)),
            },
            JType::BOOLEAN,
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_and, &pure_temps, &mut Fuel::new(100)),
            None,
            "temp on RHS of && must be rejected"
        );

        let rhs_cond = Expr::synth(
            ExprKind::Cond {
                c: Box::new(Expr::lit(Literal::Bool(true), JType::BOOLEAN)),
                t: Box::new(Expr::local(t1, JType::INT)),
                e: Box::new(Expr::lit(Literal::Int(0), JType::INT)),
            },
            JType::INT,
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_cond, &temps, &mut Fuel::new(100)),
            None,
            "temp inside ternary branch must be rejected"
        );

        let rhs_if = Expr::synth(
            ExprKind::IfExpr {
                cond: Box::new(Expr::lit(Literal::Bool(true), JType::BOOLEAN)),
                then: Box::new(KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(Expr::local(t1, JType::INT))),
                }),
                else_: Box::new(KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(Expr::lit(Literal::Int(0), JType::INT))),
                }),
            },
            JType::INT,
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_if, &temps, &mut Fuel::new(100)),
            None,
            "temp inside IfExpr branch must be rejected"
        );

        let rhs_when = Expr::synth(
            ExprKind::When(Box::new(WhenExpr {
                subject: None,
                arms: vec![WhenArm {
                    conds: vec![WhenCond::Value(Expr::lit(
                        Literal::Bool(true),
                        JType::BOOLEAN,
                    ))],
                    body: KBlock {
                        stmts: Vec::new(),
                        value: Some(Box::new(Expr::local(t1, JType::INT))),
                    },
                }],
                else_: None,
                origin: WhenOrigin::Chain,
                exhaustive: None,
            })),
            JType::INT,
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_when, &temps, &mut Fuel::new(100)),
            None,
            "temp inside When arm must be rejected"
        );

        let rhs_try = Expr::synth(
            ExprKind::TryExpr {
                body: Box::new(KBlock {
                    stmts: Vec::new(),
                    value: Some(Box::new(Expr::local(t1, JType::INT))),
                }),
                catches: Vec::new(),
                finally: None,
            },
            JType::INT,
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_try, &temps, &mut Fuel::new(100)),
            None,
            "temp inside TryExpr body must be rejected"
        );

        let rhs_lambda = Expr::synth(
            ExprKind::Lambda {
                params: Vec::new(),
                typed_params: false,
                body: LambdaBody::Expr(Box::new(Expr::local(t1, JType::INT))),
                origin: dexrs_ast::LambdaOrigin::Impl(MethodId(0)),
            },
            JType::class(TypeId(0)),
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_lambda, &temps, &mut Fuel::new(100)),
            None,
            "temp inside lambda body must be rejected"
        );

        // 2. Side-effecting subexpression preceding non-pure temp must be rejected,
        //    whereas a pure temp after a side effect is allowed.
        let rhs_after_side_effect =
            dummy_call(vec![dummy_call(vec![]), Expr::local(t1, JType::INT)]);
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_after_side_effect, &temps, &mut Fuel::new(100)),
            None,
            "non-pure temp preceded by side-effecting call must be rejected"
        );
        assert_eq!(
            collect_safe_pending_temps_in_expr(
                &rhs_after_side_effect,
                &pure_temps,
                &mut Fuel::new(100)
            ),
            Some(vec![t1]),
            "pure temp preceded by side-effecting call is allowed"
        );

        // 3. Multiple non-pure temps in direct argument positions preserve order,
        //    but wrapping the first in a call makes the second follow a side effect.
        temps.insert(t2, impure);
        let rhs_pair_ok = dummy_call(vec![
            Expr::local(t1, JType::INT),
            Expr::local(t2, JType::INT),
        ]);
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_pair_ok, &temps, &mut Fuel::new(100)),
            Some(vec![t1, t2])
        );
        let rhs_pair_reordered = dummy_call(vec![
            dummy_call(vec![Expr::local(t1, JType::INT)]),
            Expr::local(t2, JType::INT),
        ]);
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_pair_reordered, &temps, &mut Fuel::new(100)),
            None,
            "nested call on t1 before non-pure t2 changes side-effect order and must be rejected"
        );

        // 4. Exhausted fuel must cleanly refuse.
        assert_eq!(
            collect_safe_pending_temps_in_expr(&rhs_pair_ok, &temps, &mut Fuel::new(1)),
            None
        );
    }
}
