//! Compose singleton holders (`ComposableSingletons$<File>Kt`, `docs/KOTLIN.md` §4.4, §6.2;
//! `docs/VERIFY.md` §6.3 check 6):
//! - [`holder_plan_check`] verifies the holder's shape, single-site getter calls in Kotlin units
//!   of the holder's file group, and that every block lambda's body elides cleanly;
//! - [`translate_block_method_to_klambda`] translates a singleton holder's elided block method
//!   directly from `MethodIr` when the holder lives in a separate unit of the same file group
//!   (as `ComposableSingletons$LambdasKt` does relative to `LambdasKt` and `Host`).

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, Expr, ExprKind, JBinOp, JType, KArg, KBlock, KCall, KLambda, KLocal, KType, LambdaOrigin,
    LambdaParam, Literal, LocalDecl, LocalRole, Provenance, Stmt,
};
use dexrs_idioms::{RefKey, UnitFacts};
use dexrs_ir::{
    BinOp, BlockId, ConstValue, FieldTarget, InstId, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, ValueId,
};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, TypeId};

use super::analysis::{AnalyzedCompose, analyze_method};
use crate::cx::{KotlinRefusal, PlanCx};
use crate::pass::lambdas::fold::{is_unit_instance, kotlin_plan};
use crate::plan::{RuntimeRole, SingletonGetter};

/// Plan check for a Compose singleton holder (`docs/KOTLIN.md` §6.2, `docs/VERIFY.md` §6.3 check 6).
#[must_use]
pub(crate) fn holder_plan_check(cx: &PlanCx<'_>, holder: ClassId) -> Option<KotlinRefusal> {
    if cx.kotlin().options().compose_plain {
        return Some(KotlinRefusal::new("compose"));
    }
    let kp = cx.kotlin();
    let program = cx.program();
    let Some(sh) = kp.facts().singleton_holders().get(&holder) else {
        return Some(KotlinRefusal::new("compose: singletons"));
    };
    let Some(inst_field) = sh.instance_field else {
        return Some(KotlinRefusal::new("compose: singletons"));
    };
    if sh.getters.is_empty() {
        return Some(KotlinRefusal::new("compose: singletons"));
    }
    let Some(holder_def) = program.get_class_by_id(holder) else {
        return Some(KotlinRefusal::new("compose: singletons"));
    };
    let holder_unit = cx.unit_of(holder);
    if holder_unit.is_none_or(|hu| !cx.is_kotlin(hu)) {
        return Some(KotlinRefusal::new("compose: singletons"));
    }
    if !cx.charge(1) {
        return Some(KotlinRefusal::new("budget"));
    }
    let mut allowed_callers: BTreeSet<MethodId> = BTreeSet::new();
    let mut allowed_fields: BTreeSet<FieldId> = BTreeSet::new();
    allowed_fields.insert(inst_field);

    // Verify each getter is called at EXACTLY ONE site in a Kotlin unit of the holder's file
    // group, its block class captures nothing, and its block implementation method elides cleanly.
    for g in &sh.getters {
        allowed_fields.insert(g.field);
        let sites = program.xrefs_to_method(g.getter);
        let mut extra_refs = 0usize;
        if let Some(added) = cx.added_refs() {
            extra_refs = added.of(RefKey::Method(g.getter)).len();
        }
        if sites.len() != 1 || extra_refs > 0 {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        let Some(site) = sites.first() else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        let Some((caller_def, _)) = program.method_def(site.method) else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        let Some(caller_u) = cx.unit_of(caller_def.id) else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        if !cx.is_kotlin(caller_u) {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        if holder_unit != Some(caller_u)
            && !holder_matches_caller_file_group(program, kp, holder_def, caller_def)
        {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        allowed_callers.insert(site.method);

        // Verify block class captures nothing (0 instance fields), does not escape outside
        // `holder`'s unit, and its block method elides cleanly.
        let Some(block_def) = program.get_class_by_id(g.block_class) else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        if block_def.fields.iter().any(|f| !f.is_static) {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        for bsite in program.xrefs_to_type(block_def.ty) {
            let Some((ref_cls, _)) = program.method_def(bsite.method) else {
                return Some(KotlinRefusal::new("compose: singletons"));
            };
            if ref_cls.id != holder && ref_cls.id != g.block_class {
                return Some(KotlinRefusal::new("compose: singletons"));
            }
        }
        if let Some(added) = cx.added_refs() {
            if added
                .of(RefKey::Class(block_def.ty))
                .iter()
                .any(|&cid| cid != holder && cid != g.block_class)
            {
                return Some(KotlinRefusal::new("compose: singletons"));
            }
        }
        let Some(impl_m) = find_block_impl_method(program, kp, g.block_class, Some(holder), &|m| {
            cx.lift(m).map(std::borrow::Cow::Owned)
        }) else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        let Some(impl_ir) = cx.lift(impl_m) else {
            return Some(if cx.exhausted() {
                KotlinRefusal::new("budget")
            } else {
                KotlinRefusal::new("compose: singletons")
            });
        };
        let Ok(analyzed) = analyze_method(cx, impl_m, &impl_ir) else {
            return Some(KotlinRefusal::new("compose: singletons"));
        };
        // If caller is in a different unit, ensure our cross-unit IR translator can emit its body.
        if holder_unit != Some(caller_u) && !can_translate_elided_ir(&impl_ir, &analyzed) {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
    }

    // Verify no field of `holder` is accessed outside `holder` (and `INSTANCE` only by getter callers).
    for f in &holder_def.fields {
        if !allowed_fields.contains(&f.id) {
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        for site in program.field_reads(f.id) {
            let Some((c, _)) = program.method_def(site.method) else {
                return Some(KotlinRefusal::new("compose: singletons"));
            };
            if c.id == holder {
                continue;
            }
            if f.id == inst_field && allowed_callers.contains(&site.method) {
                continue;
            }
            return Some(KotlinRefusal::new("compose: singletons"));
        }
        for site in program.field_writes(f.id) {
            let Some((c, _)) = program.method_def(site.method) else {
                return Some(KotlinRefusal::new("compose: singletons"));
            };
            if c.id != holder {
                return Some(KotlinRefusal::new("compose: singletons"));
            }
        }
    }

    None
}

fn is_real_kt_source_file(sf: Option<&str>) -> bool {
    sf.is_some_and(|name| {
        std::path::Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("kt"))
            && name != "SourceFile"
            && name != "D8$$SyntheticClass"
            && name != "R8$$SyntheticClass"
    })
}

/// Checks whether `a` and `b` belong to the same Kotlin file group (`docs/KOTLIN.md` §1.3):
/// same package and same non-placeholder `.kt` `SourceFile`. Units without a non-placeholder `.kt`
/// `SourceFile` are each their own file group (never grouped by package alone).
fn same_kt_file_group(
    program: &Program<'_>,
    a: &dexrs_model::ClassDef,
    b: &dexrs_model::ClassDef,
) -> bool {
    let s = program.symbols();
    let pkg_a = desc_pkg(s.type_desc(a.ty));
    let pkg_b = desc_pkg(s.type_desc(b.ty));
    if pkg_a != pkg_b {
        return false;
    }
    let sf_a = a.source_file.and_then(|id| s.get_string(id));
    let sf_b = b.source_file.and_then(|id| s.get_string(id));
    is_real_kt_source_file(sf_a) && is_real_kt_source_file(sf_b) && sf_a == sf_b
}

/// Matches a Compose singleton holder against its caller unit:
/// - Always accepts exact Kotlin file-group matches (`same_kt_file_group`).
/// - For Kotlin 2.1+ / R8 `k = 3` (`SyntheticClass`) or metadata-stripped singleton holders where
///   R8 stripped `SourceFile` to `"SourceFile"` (or omitted it) on either class, accepts
///   same-package matches (never when both classes carry distinct real `.kt` source file names!).
fn holder_matches_caller_file_group(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    holder_def: &dexrs_model::ClassDef,
    caller_def: &dexrs_model::ClassDef,
) -> bool {
    if same_kt_file_group(program, holder_def, caller_def) {
        return true;
    }
    let is_k3_or_stripped = matches!(
        kp.metadata(holder_def.id).map(|m| &m.metadata),
        None | Some(crate::metadata::KotlinMetadata::SyntheticClass(_))
    );
    if !is_k3_or_stripped {
        return false;
    }
    let s = program.symbols();
    if desc_pkg(s.type_desc(holder_def.ty)) != desc_pkg(s.type_desc(caller_def.ty)) {
        return false;
    }
    let sf_h = holder_def.source_file.and_then(|id| s.get_string(id));
    let sf_c = caller_def.source_file.and_then(|id| s.get_string(id));
    !is_real_kt_source_file(sf_h) || !is_real_kt_source_file(sf_c)
}

fn desc_pkg(desc: &str) -> &str {
    let inner = desc
        .strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(desc);
    match inner.rsplit_once('/') {
        Some((pkg, _)) => pkg,
        None => "",
    }
}

/// Finds the composable block implementation method called by singleton block class `block_cid`
/// (e.g. `ComposableSingletons$LambdasKt.lambda__335625733$lambda$0`), or `block_cid`'s own
/// typed `invoke` method when the implementation lives directly on `block_cid`.
#[must_use]
pub(crate) fn find_block_impl_method<'a>(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    block_cid: ClassId,
    holder: Option<ClassId>,
    lift: &dyn Fn(MethodId) -> Option<std::borrow::Cow<'a, MethodIr>>,
) -> Option<MethodId> {
    let def = program.get_class_by_id(block_cid)?;
    let s = program.symbols();
    let is_candidate = |m: &&dexrs_model::MethodDef| {
        !m.access.is_static()
            && !m.access.is_abstract()
            && m.code.is_some()
            && s.get_string(s.method(m.id).name) != Some("<init>")
    };
    // Prefer a non-bridge typed method (e.g. `invoke(Composer, int)` / `b(T, Composer, int)`)
    // over a synthetic bridge `invoke(Object, Object)` so we don't lose the real signature.
    let invoke = def
        .methods
        .iter()
        .find(|m| is_candidate(m) && !m.access.is_bridge())
        .or_else(|| def.methods.iter().find(is_candidate))?;

    // If `invoke` already takes trailing `int` (`(..., Composer, int)`), it IS the composable
    // block implementation — do NOT jump into a static composable called inside its body!
    let invoke_ends_with_int = s.get_proto(s.method(invoke.id).proto).is_some_and(|p| {
        p.params.len() >= 2 && p.params.last().is_some_and(|&t| s.type_desc(t) == "I")
    });
    if invoke_ends_with_int {
        return Some(invoke.id);
    }

    // Otherwise (`invoke(Object, Object)` D8 synthetic forwarder), follow the single static call
    // ONLY when `*only` is declared on `holder`/`block_cid` (or a same-package synthetic helper)
    // AND `invoke`'s IR is a pure 1-block forwarding wrapper that casts/unboxes its parameters
    // directly into `*only` (never an external composable like `Text(...)`!).
    let mut static_callees: Vec<MethodId> = program
        .callees(invoke.id)
        .filter_map(|(_, c, kind)| {
            if kind == InvokeKind::Static && program.method_def(c).is_some() {
                Some(c)
            } else {
                None
            }
        })
        .collect();
    static_callees.sort_unstable();
    static_callees.dedup();
    if let [only] = static_callees.as_slice() {
        let trailing_int = s.get_proto(s.method(*only).proto).is_some_and(|proto| {
            proto.params.len() >= 2 && proto.params.last().is_some_and(|&t| s.type_desc(t) == "I")
        });
        let owner_ok = program
            .method_def(*only)
            .is_some_and(|(only_cls, only_idx)| {
                if only_cls.id == block_cid || holder == Some(only_cls.id) {
                    return true;
                }
                if desc_pkg(s.type_desc(only_cls.ty)) != desc_pkg(s.type_desc(def.ty)) {
                    return false;
                }
                let Some(only_m) = only_cls.methods.get(only_idx) else {
                    return false;
                };
                let mname = s.get_string(s.method(*only).name).unwrap_or("");
                only_cls.access.is_synthetic()
                    || only_m.access.is_synthetic()
                    || only_m.access.is_private()
                    || mname.contains("$lambda")
            });
        if trailing_int
            && owner_ok
            && lift(invoke.id)
                .is_some_and(|inv_ir| is_pure_forwarding_wrapper(program, kp, &inv_ir, *only))
        {
            return Some(*only);
        }
    }
    Some(invoke.id)
}

/// Checks whether `invoke_ir` is a pure 1-block forwarding wrapper that only reads `this` capture
/// fields, casts/unboxes its parameters directly into a single static call to `target`, and
/// returns the result (or `kotlin.Unit.INSTANCE` / void).
fn is_pure_forwarding_wrapper(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    ir: &MethodIr,
    target: MethodId,
) -> bool {
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(blk) = ir.block(ir.entry) else {
        return false;
    };
    if !blk.catches.is_empty() {
        return false;
    }
    let this_param = ir.params.first().copied();
    let mut forwarded: BTreeSet<ValueId> = ir.params.iter().skip(1).copied().collect();
    let mut saw_target = false;
    let mut target_ret: Option<ValueId> = None;
    let mut unit_ret: Option<ValueId> = None;

    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            Op::InstanceGet { dst, obj, .. } if !saw_target => {
                if Some(obj) != this_param {
                    return false;
                }
                forwarded.insert(dst);
            }
            Op::CheckCast { dst, obj, .. } if !saw_target => {
                if !forwarded.contains(&obj) {
                    return false;
                }
                forwarded.insert(dst);
            }
            Op::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(m),
                args,
            } if !saw_target && is_primitive_unbox_method(program, m) => {
                let ops = ir.operands_of(args);
                if ops.len() != 1 || !ops.first().is_some_and(|v| forwarded.contains(v)) {
                    return false;
                }
                forwarded.insert(dst);
            }
            Op::Invoke {
                dst,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
            } if !saw_target && m == target => {
                let ops = ir.operands_of(args);
                if !ops.iter().all(|v| forwarded.contains(v)) {
                    return false;
                }
                saw_target = true;
                target_ret = dst;
            }
            Op::StaticGet {
                dst,
                field: FieldTarget::Field(f),
                ..
            } if saw_target && target_ret.is_none() && is_unit_instance_field(program, kp, f) => {
                unit_ret = Some(dst);
            }
            _ => return false,
        }
    }

    if !saw_target {
        return false;
    }
    match blk.term {
        Terminator::Return(None) => target_ret.is_none(),
        Terminator::Return(Some(v)) => Some(v) == target_ret || Some(v) == unit_ret,
        _ => false,
    }
}

fn is_unit_instance_field(
    program: &Program<'_>,
    kp: &crate::plan::KotlinProgram,
    f: FieldId,
) -> bool {
    let unit_fields = kp.runtime().fields(RuntimeRole::Unit);
    if unit_fields.contains(&f) {
        return true;
    }
    let s = program.symbols();
    let fsym = s.field(f);
    if s.type_desc(fsym.class) == "Lkotlin/Unit;" && s.get_string(fsym.name) == Some("INSTANCE") {
        return true;
    }
    // R8 horizontally-merged `Unit.INSTANCE` singleton (e.g. `Ld1;.k:Ld1;`):
    // only when `Unit.INSTANCE` itself could not be resolved, and never for enum constants.
    unit_fields.is_empty()
        && fsym.class == fsym.ty
        && program.class(fsym.class).is_some_and(|c| {
            !c.access.is_enum()
                && c.fields
                    .iter()
                    .any(|fd| fd.id == f && fd.is_static && fd.access.is_final())
        })
}

fn is_primitive_unbox_method(program: &Program<'_>, m: MethodId) -> bool {
    let s = program.symbols();
    let msym = s.method(m);
    let cdesc = s.type_desc(msym.class);
    let mname = s.get_string(msym.name).unwrap_or("");
    let pdesc = s.proto_descriptor(msym.proto);
    matches!(
        (cdesc, mname, pdesc.as_str()),
        (
            "Ljava/lang/Number;" | "Ljava/lang/Integer;",
            "intValue",
            "()I"
        ) | (
            "Ljava/lang/Number;" | "Ljava/lang/Long;",
            "longValue",
            "()J"
        ) | (
            "Ljava/lang/Number;" | "Ljava/lang/Float;",
            "floatValue",
            "()F"
        ) | (
            "Ljava/lang/Number;" | "Ljava/lang/Double;",
            "doubleValue",
            "()D"
        ) | (
            "Ljava/lang/Number;" | "Ljava/lang/Short;",
            "shortValue",
            "()S"
        ) | (
            "Ljava/lang/Number;" | "Ljava/lang/Byte;",
            "byteValue",
            "()B"
        ) | ("Ljava/lang/Boolean;", "booleanValue", "()Z")
            | ("Ljava/lang/Character;", "charValue", "()C")
    )
}

fn edge_key(bid: BlockId, ek: dexrs_ir::EdgeKind) -> (u32, u8, i32) {
    let (tag, payload) = match ek {
        dexrs_ir::EdgeKind::Fallthrough => (0u8, 0i32),
        dexrs_ir::EdgeKind::Jump => (1, 0),
        dexrs_ir::EdgeKind::IfTrue => (2, 0),
        dexrs_ir::EdgeKind::IfFalse => (3, 0),
        dexrs_ir::EdgeKind::Switch(k) => (4, k),
        dexrs_ir::EdgeKind::SwitchDefault => (5, 0),
        dexrs_ir::EdgeKind::Catch(ty) => {
            (6, ty.map_or(-1, |t| i32::try_from(t.0).unwrap_or(i32::MAX)))
        }
    };
    (bid.0, tag, payload)
}

/// Checks whether the remaining CFG of `ir` after `analyzed.elision` is a straight-line sequence
/// of supported instructions (no loops/switches/handlers, bounded size) that our cross-unit IR
/// translator can render cleanly into a [`KBlock`].
pub(crate) fn can_translate_elided_ir(ir: &MethodIr, analyzed: &AnalyzedCompose) -> bool {
    let deleted_blocks: BTreeSet<BlockId> =
        analyzed.elision.deleted_blocks.iter().copied().collect();
    let deleted_insts: BTreeSet<InstId> = analyzed
        .elision
        .deleted_insts
        .iter()
        .map(|&(i, _)| i)
        .collect();
    let deleted_edges: BTreeSet<(u32, u8, i32)> = analyzed
        .elision
        .deleted_edges
        .iter()
        .map(|&(b, ek)| edge_key(b, ek))
        .collect();
    let mut collapse_memo: BTreeMap<BlockId, BlockId> = BTreeMap::new();

    // Walk linearly from BlockId(0) following remaining edges; disallow cycles/unsupported ops
    // and bound total translated instructions so hostile inputs cannot blow up AST allocation.
    let mut cur = BlockId(0);
    let mut visited = BTreeSet::new();
    let mut remaining_insts = 0usize;
    while visited.insert(cur) {
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        if !blk.catches.is_empty() {
            return false;
        }
        for &ii in &blk.insts {
            if deleted_insts.contains(&ii) {
                continue;
            }
            remaining_insts += 1;
            if remaining_insts > 2048 {
                return false;
            }
            let Some(inst) = ir.inst(ii) else {
                return false;
            };
            if !is_translatable_op(&inst.op) {
                return false;
            }
        }
        let nexts = remaining_succs(
            ir,
            cur,
            &deleted_insts,
            &deleted_edges,
            &deleted_blocks,
            &mut collapse_memo,
        );
        match nexts.as_slice() {
            [] => return true,
            [only] => cur = *only,
            [a, b] if a == b => cur = *a,
            _ => return false,
        }
    }
    false
}

/// Strictly a subset of the ops and `ConstValue` kinds actually handled by
/// [`translate_block_method_to_klambda`].
fn is_translatable_op(op: &Op) -> bool {
    match op {
        Op::Const { value, .. } => matches!(
            value,
            ConstValue::I32(_)
                | ConstValue::I64(_)
                | ConstValue::String(_)
                | ConstValue::Text(_)
                | ConstValue::Class(_)
        ),
        Op::NewInstance { .. }
        | Op::NewArray { .. }
        | Op::ArrayPut { .. }
        | Op::InstanceGet { .. }
        | Op::StaticGet { .. }
        | Op::CheckCast { .. }
        | Op::Invoke { .. }
        | Op::Binary { .. }
        | Op::Phi { .. } => true,
        _ => false,
    }
}

/// Resolves a block through empty scaffolding blocks (blocks with no non-deleted instructions
/// whose remaining edges all reduce to a single target, matching `docs/VERIFY.md` §6.3 check 1),
/// memoized in `memo` with an active-set cycle guard (`O(B)` total).
#[allow(clippy::too_many_arguments)] // Internal CFG target collapser passing elision sets and memo/cycle tables.
fn collapse_scaffolding_target(
    ir: &MethodIr,
    start: BlockId,
    deleted_insts: &BTreeSet<InstId>,
    deleted_edges: &BTreeSet<(u32, u8, i32)>,
    deleted_blocks: &BTreeSet<BlockId>,
    memo: &mut BTreeMap<BlockId, BlockId>,
    active: &mut BTreeSet<BlockId>,
    depth: usize,
) -> BlockId {
    if let Some(&cached) = memo.get(&start) {
        return cached;
    }
    if depth >= 128 || !active.insert(start) {
        return start;
    }
    let res = (|| {
        let Some(blk) = ir.block(start) else {
            return start;
        };
        let has_real_inst = blk.insts.iter().any(|ii| !deleted_insts.contains(ii));
        if has_real_inst {
            return start;
        }
        let raw = raw_remaining_succs(ir, start, deleted_edges, deleted_blocks);
        match raw.as_slice() {
            [only] => collapse_scaffolding_target(
                ir,
                *only,
                deleted_insts,
                deleted_edges,
                deleted_blocks,
                memo,
                active,
                depth + 1,
            ),
            [a, b] => {
                let ca = collapse_scaffolding_target(
                    ir,
                    *a,
                    deleted_insts,
                    deleted_edges,
                    deleted_blocks,
                    memo,
                    active,
                    depth + 1,
                );
                let cb = collapse_scaffolding_target(
                    ir,
                    *b,
                    deleted_insts,
                    deleted_edges,
                    deleted_blocks,
                    memo,
                    active,
                    depth + 1,
                );
                if ca == cb { ca } else { start }
            }
            _ => start,
        }
    })();
    active.remove(&start);
    memo.insert(start, res);
    res
}

fn raw_remaining_succs(
    ir: &MethodIr,
    bid: BlockId,
    deleted_edges: &BTreeSet<(u32, u8, i32)>,
    deleted_blocks: &BTreeSet<BlockId>,
) -> Vec<BlockId> {
    let Some(blk) = ir.block(bid) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match blk.term {
        Terminator::Goto(t) => {
            let ek = if blk.term_at.is_some() {
                dexrs_ir::EdgeKind::Jump
            } else {
                dexrs_ir::EdgeKind::Fallthrough
            };
            if !deleted_edges.contains(&edge_key(bid, ek)) && !deleted_blocks.contains(&t) {
                out.push(t);
            }
        }
        Terminator::If { then_, else_, .. } => {
            if !deleted_edges.contains(&edge_key(bid, dexrs_ir::EdgeKind::IfTrue))
                && !deleted_blocks.contains(&then_)
            {
                out.push(then_);
            }
            if !deleted_edges.contains(&edge_key(bid, dexrs_ir::EdgeKind::IfFalse))
                && !deleted_blocks.contains(&else_)
            {
                out.push(else_);
            }
        }
        Terminator::Return(_)
        | Terminator::Throw(_)
        | Terminator::Unreachable
        | Terminator::Switch { .. } => {}
    }
    out
}

fn remaining_succs(
    ir: &MethodIr,
    bid: BlockId,
    deleted_insts: &BTreeSet<InstId>,
    deleted_edges: &BTreeSet<(u32, u8, i32)>,
    deleted_blocks: &BTreeSet<BlockId>,
    memo: &mut BTreeMap<BlockId, BlockId>,
) -> Vec<BlockId> {
    let mut active = BTreeSet::new();
    raw_remaining_succs(ir, bid, deleted_edges, deleted_blocks)
        .into_iter()
        .map(|s| {
            collapse_scaffolding_target(
                ir,
                s,
                deleted_insts,
                deleted_edges,
                deleted_blocks,
                memo,
                &mut active,
                0,
            )
        })
        .collect()
}

fn callee_param_names_for_holder(
    target: MethodId,
    kp: &crate::plan::KotlinPlanned,
) -> (Vec<String>, bool) {
    if let Some(decl) = kp.program.decl_of_method(target) {
        if let Some(f) = kp.program.index().function(decl) {
            return (
                f.value_parameters.iter().map(|p| p.name.clone()).collect(),
                f.receiver_parameter_type.is_some(),
            );
        }
    }
    if let Some(decl) = kp.program.library().method(target) {
        if let Some(f) = kp.program.library().function(decl) {
            return (
                f.value_parameters.iter().map(|p| p.name.clone()).collect(),
                f.receiver_parameter_type.is_some(),
            );
        }
    }
    (Vec::new(), false)
}

/// Translates a singleton holder's capture-less composable lambda block method (living in
/// another unit) directly from its elided `MethodIr` into a `@Composable` [`KLambda`] inside
/// `enclosing_body`.
///
/// Materializes every effectful or multi-use (or deep) SSA value into a `Stmt::Declare` local in
/// original block order so side effects are never dropped, duplicated, or reordered, and AST
/// depth/size stays strictly linear (`O(N)`).
pub(crate) fn translate_block_method_to_klambda(
    enclosing_body: &mut Body,
    getter: SingletonGetter,
    impl_method: MethodId,
    ir: &MethodIr,
    analyzed: &AnalyzedCompose,
    facts: &UnitFacts<'_>,
) -> Option<KLambda> {
    let program = facts.program;
    let s = program.symbols();
    let kp = kotlin_plan(facts)?;
    let deleted_blocks: BTreeSet<BlockId> =
        analyzed.elision.deleted_blocks.iter().copied().collect();
    let deleted_insts: BTreeSet<InstId> = analyzed
        .elision
        .deleted_insts
        .iter()
        .map(|&(i, _)| i)
        .collect();
    let deleted_edges: BTreeSet<(u32, u8, i32)> = analyzed
        .elision
        .deleted_edges
        .iter()
        .map(|&(b, ek)| edge_key(b, ek))
        .collect();
    let mut collapse_memo: BTreeMap<BlockId, BlockId> = BTreeMap::new();

    // Only skip parameter null checks (`checkNotNullParameter` / `checkParameterIsNotNull`),
    // NEVER user `checkNotNull` (`!!`).
    let param_null_checks: BTreeSet<MethodId> = [
        RuntimeRole::CheckNotNullParameter,
        RuntimeRole::CheckParameterIsNotNull,
    ]
    .iter()
    .flat_map(|&r| kp.program.runtime().methods(r))
    .collect();
    let unit_fields: BTreeSet<FieldId> = kp
        .program
        .runtime()
        .fields(RuntimeRole::Unit)
        .into_iter()
        .collect();

    // Count remaining SSA uses of every `ValueId` so we can distinguish unused calls (must still
    // emit `Stmt::Expr`), single-use pure leaves, and multi-use values (must materialize into a
    // `Stmt::Declare` local to avoid O(2^N) cloning and duplicate evaluation).
    let mut use_counts: BTreeMap<ValueId, usize> = BTreeMap::new();
    for (bi, blk) in ir.blocks.iter().enumerate() {
        let bid = BlockId(u32::try_from(bi).unwrap_or(u32::MAX));
        if deleted_blocks.contains(&bid) {
            continue;
        }
        for &ii in &blk.insts {
            if deleted_insts.contains(&ii) {
                continue;
            }
            if let Some(inst) = ir.inst(ii) {
                for u in ir.uses_of(inst) {
                    *use_counts.entry(u).or_insert(0) += 1;
                }
            }
        }
    }

    // Account for `this` when `impl_method` is an instance method (e.g. R8 inlined into `invoke`).
    let impl_is_static = program
        .method_def(impl_method)
        .and_then(|(c, idx)| c.methods.get(idx))
        .is_some_and(|m| m.access.is_static());
    let this_offset = usize::from(!impl_is_static);

    // Map real lambda parameters (before Composer) to fresh `LocalId`s in `enclosing_body`.
    let mut val_exprs: BTreeMap<ValueId, (Expr, usize)> = BTreeMap::new();
    let mut param_vals: BTreeSet<ValueId> = BTreeSet::new();
    let mut kparams = Vec::new();
    let real_param_count = analyzed.composer_ast_param.unwrap_or(0);
    let proto = s.get_proto(s.method(impl_method).proto)?;
    for idx in 0..real_param_count {
        let &pv = ir.params.get(this_offset + idx)?;
        let &pty = proto.params.get(idx)?;
        let jty = type_id_to_jtype(program, pty);
        let kty = if jty.is_primitive() {
            KType::not_null(jty.clone())
        } else {
            KType::nullable(jty.clone())
        };
        let mut decl = LocalDecl::var(jty.clone());
        decl.role = LocalRole::Var;
        decl.origin = Some(impl_method);
        decl.kotlin = Some(KLocal {
            null: kty.null(),
            ty: kty,
            explicit_type: false,
        });
        let lid = enclosing_body.add_local(decl)?;
        param_vals.insert(pv);
        val_exprs.insert(pv, (Expr::local(lid, jty), 0));
        kparams.push(LambdaParam {
            local: lid,
            typed: false,
            it: real_param_count == 1,
        });
    }

    // Index composable calls and `Composer.consume` sites by code unit so we emit
    // `KCall { composable: true }` and `ComposeConsume` directly.
    let call_by_at: BTreeMap<dexrs_model::CodeUnit, &super::analysis::ComposableCallSite> =
        analyzed.calls.iter().map(|c| (c.at, c)).collect();
    let consume_by_at: BTreeMap<dexrs_model::CodeUnit, &super::analysis::ConsumeSite> =
        analyzed.consume_sites.iter().map(|c| (c.at, c)).collect();

    // Track `NewInstance` values pending `<init>` so `new T; T.<init>(args)` folds to `ExprKind::New`.
    let mut pending_new: BTreeMap<ValueId, (TypeId, dexrs_model::CodeUnit)> = BTreeMap::new();
    // Track `NewArray` values with constant size for `arrayOf(...)` / `listOf(a, b)`.
    let mut pending_arr: BTreeMap<ValueId, (JType, Vec<Option<Expr>>)> = BTreeMap::new();
    // Track `StringBuilder` chains for clean string concatenation.
    let mut sb_parts: BTreeMap<ValueId, Vec<Expr>> = BTreeMap::new();
    let sb_ty = s.lookup_type("Ljava/lang/StringBuilder;");
    let str_ty = s.lookup_type("Ljava/lang/String;");

    let mut stmts: Vec<Stmt> = Vec::new();
    let mut cur = BlockId(0);
    let mut visited = BTreeSet::new();
    let mut steps = 0usize;
    let max_expr_depth = dexrs_ast::MAX_DEPTH / 2;

    // Helper: emit an effectful or multi-use/deep expression as a `Stmt::Declare` local (or
    // `Stmt::Expr` if unused) in exact original block order, keeping AST size/depth O(N).
    let bind_value = |enclosing_body: &mut Body,
                      stmts: &mut Vec<Stmt>,
                      val_exprs: &mut BTreeMap<ValueId, (Expr, usize)>,
                      dst: ValueId,
                      expr: Expr,
                      depth: usize,
                      effectful: bool|
     -> Option<()> {
        let uses = use_counts.get(&dst).copied().unwrap_or(0);
        if effectful {
            if uses == 0 {
                if !expr.ty.is_void()
                    || matches!(
                        expr.kind,
                        ExprKind::Call { .. } | ExprKind::KCall(_) | ExprKind::New { .. }
                    )
                {
                    stmts.push(Stmt::Expr(expr));
                }
                return Some(());
            }
            let ty = expr.ty.clone();
            let mut decl = LocalDecl::var(ty.clone());
            decl.role = LocalRole::Var;
            decl.is_final = true;
            decl.origin = Some(impl_method);
            let lid = enclosing_body.add_local(decl)?;
            stmts.push(Stmt::Declare {
                local: lid,
                init: Some(expr),
            });
            val_exprs.insert(dst, (Expr::local(lid, ty), 0));
            return Some(());
        }
        // Pure expression: inline only if single-use leaf/shallow; otherwise bind to a local.
        if uses > 1 || depth >= max_expr_depth {
            if uses == 0 {
                return Some(());
            }
            let ty = expr.ty.clone();
            let mut decl = LocalDecl::var(ty.clone());
            decl.role = LocalRole::Var;
            decl.is_final = true;
            decl.origin = Some(impl_method);
            let lid = enclosing_body.add_local(decl)?;
            stmts.push(Stmt::Declare {
                local: lid,
                init: Some(expr),
            });
            val_exprs.insert(dst, (Expr::local(lid, ty), 0));
            return Some(());
        }
        val_exprs.insert(dst, (expr, depth));
        Some(())
    };

    while visited.insert(cur) {
        let blk = ir.block(cur)?;
        for &ii in &blk.insts {
            if deleted_insts.contains(&ii) {
                continue;
            }
            steps += 1;
            if steps > 2048 {
                return None;
            }
            let inst = ir.inst(ii)?;
            let prov = Some(Provenance {
                method: impl_method,
                at: inst.at,
            });
            match inst.op {
                Op::Const { value, dst } => {
                    let e = const_to_expr(ir, dst, value, program, prov)?;
                    // Constants are depth-0 leaves safe to inline without exponential blowup.
                    val_exprs.insert(dst, (e, 0));
                }
                Op::NewInstance { ty, dst } => {
                    pending_new.insert(dst, (ty, inst.at));
                }
                Op::NewArray { ty, len, dst } => {
                    let len_i = val_exprs
                        .get(&len)
                        .and_then(|(e, _)| super::super::lambdas::fold::const_i64(e));
                    let arr_jty = type_id_to_jtype(program, ty);
                    if let Some(n) = len_i.and_then(|x| usize::try_from(x).ok()) {
                        if n <= 32 {
                            pending_arr.insert(dst, (arr_jty, vec![None; n]));
                            continue;
                        }
                    }
                    let (len_e, _) = resolve_val(len, &val_exprs, &pending_arr)?;
                    let expr = Expr {
                        kind: ExprKind::NewArray {
                            ty: arr_jty.clone(),
                            dims: vec![len_e],
                            init: None,
                        },
                        ty: arr_jty,
                        prov,
                    };
                    bind_value(
                        enclosing_body,
                        &mut stmts,
                        &mut val_exprs,
                        dst,
                        expr,
                        1,
                        true,
                    )?;
                }
                Op::ArrayPut {
                    array,
                    index,
                    value,
                    ..
                } => {
                    if let Some(idx) = val_exprs
                        .get(&index)
                        .and_then(|(e, _)| super::super::lambdas::fold::const_i64(e))
                        .and_then(|x| usize::try_from(x).ok())
                    {
                        if let Some((val_e, _)) = resolve_val(value, &val_exprs, &pending_arr) {
                            if let Some((_, elems)) = pending_arr.get_mut(&array) {
                                if let Some(slot) = elems.get_mut(idx) {
                                    *slot = Some(val_e);
                                    continue;
                                }
                            }
                        }
                    }
                    return None;
                }
                Op::CheckCast { obj, ty, dst } => {
                    let (inner, inner_d) = resolve_val(obj, &val_exprs, &pending_arr)?;
                    let target_jty = type_id_to_jtype(program, ty);
                    let expr = Expr {
                        kind: ExprKind::Cast {
                            ty: target_jty.clone(),
                            e: Box::new(inner),
                        },
                        ty: target_jty,
                        prov,
                    };
                    // CheckCast can throw ClassCastException, so preserve exact evaluation order!
                    bind_value(
                        enclosing_body,
                        &mut stmts,
                        &mut val_exprs,
                        dst,
                        expr,
                        inner_d + 1,
                        true,
                    )?;
                }
                Op::StaticGet {
                    field: FieldTarget::Field(f),
                    dst,
                    ..
                } => {
                    let fty = type_id_to_jtype(program, s.field(f).ty);
                    let expr = Expr {
                        kind: ExprKind::Field {
                            obj: None,
                            field: f,
                        },
                        ty: fty,
                        prov,
                    };
                    if unit_fields.contains(&f) {
                        val_exprs.insert(dst, (expr, 0));
                    } else {
                        bind_value(
                            enclosing_body,
                            &mut stmts,
                            &mut val_exprs,
                            dst,
                            expr,
                            0,
                            true,
                        )?;
                    }
                }
                Op::InstanceGet {
                    obj, field, dst, ..
                } => {
                    let (obj_e, obj_d) = resolve_val(obj, &val_exprs, &pending_arr)?;
                    let fty = type_id_to_jtype(program, s.field(field).ty);
                    let expr = Expr {
                        kind: ExprKind::Field {
                            obj: Some(Box::new(obj_e)),
                            field,
                        },
                        ty: fty,
                        prov,
                    };
                    bind_value(
                        enclosing_body,
                        &mut stmts,
                        &mut val_exprs,
                        dst,
                        expr,
                        obj_d + 1,
                        true,
                    )?;
                }
                Op::Invoke {
                    kind,
                    target: InvokeTarget::Method(callee),
                    args,
                    dst,
                } => {
                    let ops = ir.operands_of(args);
                    // Skip ONLY parameter null checks (`checkNotNullParameter` /
                    // `checkParameterIsNotNull`) on a lambda parameter — never user `!!`.
                    if param_null_checks.contains(&callee)
                        && ops.first().is_some_and(|v| param_vals.contains(v))
                    {
                        // Mark checked parameter non-null in its `KLocal`.
                        if let Some((
                            Expr {
                                kind: ExprKind::Local(lid),
                                ..
                            },
                            _,
                        )) = ops.first().and_then(|v| val_exprs.get(v))
                        {
                            if let Some(d) = enclosing_body.local_mut(*lid) {
                                let kty = KType::not_null(d.ty.clone());
                                d.kotlin = Some(KLocal {
                                    null: kty.null(),
                                    ty: kty,
                                    explicit_type: false,
                                });
                            }
                        }
                        continue;
                    }
                    let csym = s.method(callee);
                    let cname = s.get_string(csym.name).unwrap_or("");

                    // Constructor `<init>` on a pending `NewInstance`.
                    if kind == InvokeKind::Direct && cname == "<init>" {
                        if let Some(&recv_v) = ops.first() {
                            if let Some((ty, new_at)) = pending_new.remove(&recv_v) {
                                if Some(ty) == sb_ty && ops.len() == 1 {
                                    sb_parts.insert(recv_v, Vec::new());
                                    continue;
                                }
                                let mut ctor_args = Vec::new();
                                for &av in ops.get(1..).unwrap_or(&[]) {
                                    ctor_args.push(resolve_val(av, &val_exprs, &pending_arr)?.0);
                                }
                                let new_e = Expr {
                                    kind: ExprKind::New {
                                        outer: None,
                                        ty: JType::class(ty),
                                        ctor: Some(callee),
                                        args: ctor_args,
                                        body: None,
                                    },
                                    ty: JType::class(ty),
                                    prov: Some(Provenance {
                                        method: impl_method,
                                        at: new_at,
                                    }),
                                };
                                bind_value(
                                    enclosing_body,
                                    &mut stmts,
                                    &mut val_exprs,
                                    recv_v,
                                    new_e,
                                    1,
                                    true,
                                )?;
                                continue;
                            }
                        }
                    }

                    // `StringBuilder.append(x)` / `toString()`.
                    if Some(csym.class) == sb_ty {
                        if cname == "append" && ops.len() == 2 {
                            if let (Some(&sb_v), Some(&arg_v)) = (ops.first(), ops.get(1)) {
                                if let Some(mut parts) = sb_parts.remove(&sb_v) {
                                    parts.push(resolve_val(arg_v, &val_exprs, &pending_arr)?.0);
                                    if let Some(d) = dst {
                                        sb_parts.insert(d, parts);
                                    } else {
                                        sb_parts.insert(sb_v, parts);
                                    }
                                    continue;
                                }
                            }
                        } else if cname == "toString" && ops.len() == 1 {
                            if let Some(&sb_v) = ops.first() {
                                if let Some(parts) = sb_parts.remove(&sb_v) {
                                    if let (Some(d), Some(st)) = (dst, str_ty) {
                                        let concat =
                                            build_concat_expr(parts, JType::class(st), prov);
                                        bind_value(
                                            enclosing_body,
                                            &mut stmts,
                                            &mut val_exprs,
                                            d,
                                            concat,
                                            1,
                                            true,
                                        )?;
                                        continue;
                                    }
                                }
                            }
                        }
                    }

                    // Composable call — matching `passes.rs::rewrite_composable_calls_expr`
                    // (exact `ext_offset`, `KArg::name` after omitted defaults, and extension
                    // receiver promotion!).
                    if let Some(cs) = call_by_at.get(&inst.at) {
                        let is_static = kind == InvokeKind::Static;
                        let recv = if is_static {
                            None
                        } else {
                            Some(resolve_val(*ops.first()?, &val_exprs, &pending_arr)?.0)
                        };
                        let arg_start = usize::from(!is_static);
                        let mut real_args = Vec::with_capacity(cs.real_arg_count);
                        for pi in 0..cs.real_arg_count {
                            let av = *ops.get(arg_start + pi)?;
                            real_args.push(resolve_val(av, &val_exprs, &pending_arr)?.0);
                        }
                        let (param_names, has_ext) = callee_param_names_for_holder(callee, kp);
                        let (final_recv, final_kind, arg_param_offset) =
                            if has_ext && !real_args.is_empty() {
                                let can_use_ext_recv = recv.is_none()
                                    || recv
                                        .as_ref()
                                        .is_some_and(|r| matches!(r.kind, ExprKind::This));
                                if can_use_ext_recv {
                                    let ext_recv = real_args.remove(0);
                                    (Some(ext_recv), InvokeKind::Virtual, 1usize)
                                } else {
                                    (recv, kind, 0usize)
                                }
                            } else {
                                (recv, kind, 0usize)
                            };

                        let mut kargs = Vec::new();
                        let mut saw_omitted = false;
                        for (i, val) in real_args.into_iter().enumerate() {
                            let jvm_pi = i + arg_param_offset;
                            let omitted = jvm_pi.checked_sub(cs.ext_offset).is_some_and(|val_pi| {
                                cs.default_masks
                                    .get(val_pi / 31)
                                    .is_some_and(|&mask| (mask & (1 << (val_pi % 31))) != 0)
                            });
                            if omitted {
                                saw_omitted = true;
                                continue;
                            }
                            let name = if saw_omitted {
                                jvm_pi
                                    .checked_sub(cs.ext_offset)
                                    .and_then(|val_pi| {
                                        param_names.get(val_pi).cloned().or_else(|| {
                                            (param_names.is_empty()
                                                && kp.program.decl_of_method(callee).is_none())
                                            .then(|| format!("p{val_pi}"))
                                        })
                                    })
                                    .map(String::into_boxed_str)
                            } else {
                                None
                            };
                            kargs.push(KArg {
                                param: u32::try_from(jvm_pi).ok()?,
                                name,
                                value: val,
                            });
                        }
                        let ret_ty = s
                            .get_proto(csym.proto)
                            .map_or(JType::VOID, |p| type_id_to_jtype(program, p.ret));
                        let call_e = Expr {
                            kind: ExprKind::KCall(Box::new(KCall {
                                recv: final_recv,
                                target: callee,
                                kind: final_kind,
                                args: kargs,
                                suspend: false,
                                composable: true,
                                default: None,
                            })),
                            ty: ret_ty,
                            prov,
                        };
                        if let Some(d) = dst {
                            bind_value(
                                enclosing_body,
                                &mut stmts,
                                &mut val_exprs,
                                d,
                                call_e,
                                1,
                                true,
                            )?;
                        } else {
                            stmts.push(Stmt::Expr(call_e));
                        }
                        continue;
                    }

                    // `Composer.consume(CompositionLocal)` -> `local.current`.
                    if let Some(cs) = consume_by_at.get(&inst.at) {
                        if cs.target == callee && ops.len() == 2 {
                            let local_e = resolve_val(*ops.get(1)?, &val_exprs, &pending_arr)?.0;
                            let ret_ty = s.get_proto(csym.proto).map_or_else(
                                || JType::class(program.object_type()),
                                |p| type_id_to_jtype(program, p.ret),
                            );
                            let consume_e = Expr {
                                kind: ExprKind::ComposeConsume {
                                    local: Box::new(local_e),
                                    consume: callee,
                                    kind,
                                },
                                ty: ret_ty,
                                prov,
                            };
                            if let Some(d) = dst {
                                bind_value(
                                    enclosing_body,
                                    &mut stmts,
                                    &mut val_exprs,
                                    d,
                                    consume_e,
                                    1,
                                    true,
                                )?;
                            } else {
                                stmts.push(Stmt::Expr(consume_e));
                            }
                            continue;
                        }
                    }

                    // Normal call.
                    let is_static = kind == InvokeKind::Static;
                    let recv = if is_static {
                        None
                    } else {
                        Some(Box::new(
                            resolve_val(*ops.first()?, &val_exprs, &pending_arr)?.0,
                        ))
                    };
                    let mut call_args = Vec::new();
                    for &av in ops.get(usize::from(!is_static)..).unwrap_or(&[]) {
                        call_args.push(resolve_val(av, &val_exprs, &pending_arr)?.0);
                    }
                    let ret_ty = s
                        .get_proto(csym.proto)
                        .map_or(JType::VOID, |p| type_id_to_jtype(program, p.ret));
                    let call_e = Expr {
                        kind: ExprKind::Call {
                            recv,
                            target: InvokeTarget::Method(callee),
                            kind,
                            type_args: Vec::new(),
                            args: call_args,
                        },
                        ty: ret_ty,
                        prov,
                    };
                    if let Some(d) = dst {
                        bind_value(
                            enclosing_body,
                            &mut stmts,
                            &mut val_exprs,
                            d,
                            call_e,
                            1,
                            true,
                        )?;
                    } else {
                        stmts.push(Stmt::Expr(call_e));
                    }
                }
                Op::Binary {
                    op, lhs, rhs, dst, ..
                } => {
                    let (le, ld) = resolve_val(lhs, &val_exprs, &pending_arr)?;
                    let (re, rd) = resolve_val(rhs, &val_exprs, &pending_arr)?;
                    let jop = ir_binop_to_jbinop(op);
                    let ty = le.ty.clone();
                    let depth = ld.max(rd).saturating_add(1);
                    let effectful = matches!(op, BinOp::Div | BinOp::Rem);
                    let expr = Expr {
                        kind: ExprKind::Binary {
                            op: jop,
                            l: Box::new(le),
                            r: Box::new(re),
                        },
                        ty,
                        prov,
                    };
                    bind_value(
                        enclosing_body,
                        &mut stmts,
                        &mut val_exprs,
                        dst,
                        expr,
                        depth,
                        effectful,
                    )?;
                }
                Op::Phi { .. } => {}
                _ => return None,
            }
        }
        let nexts = remaining_succs(
            ir,
            cur,
            &deleted_insts,
            &deleted_edges,
            &deleted_blocks,
            &mut collapse_memo,
        );
        match nexts.as_slice() {
            [] => break,
            [only] => cur = *only,
            [a, b] if a == b => cur = *a,
            _ => return None,
        }
    }

    // Strip any trailing `Unit.INSTANCE;` expression statement.
    while matches!(stmts.last(), Some(Stmt::Expr(e)) if is_unit_instance(e, facts)) {
        stmts.pop();
    }

    Some(KLambda {
        params: kparams,
        body: KBlock::stmts(stmts),
        suspend: false,
        composable: true,
        receiver: None,
        sam_ctor: None,
        origin: LambdaOrigin::D8Class {
            class: getter.block_class,
            forwarder: Some(impl_method),
        },
    })
}

fn resolve_val(
    v: ValueId,
    val_exprs: &BTreeMap<ValueId, (Expr, usize)>,
    pending_arr: &BTreeMap<ValueId, (JType, Vec<Option<Expr>>)>,
) -> Option<(Expr, usize)> {
    if let Some((e, d)) = val_exprs.get(&v) {
        return Some((e.clone(), *d));
    }
    if let Some((arr_ty, slots)) = pending_arr.get(&v) {
        let mut items = Vec::with_capacity(slots.len());
        for s in slots {
            items.push(s.clone()?);
        }
        return Some((
            Expr::synth(
                ExprKind::NewArray {
                    ty: arr_ty.clone(),
                    dims: Vec::new(),
                    init: Some(items),
                },
                arr_ty.clone(),
            ),
            1,
        ));
    }
    None
}

fn build_concat_expr(parts: Vec<Expr>, str_ty: JType, prov: Option<Provenance>) -> Expr {
    let mut it = parts.into_iter();
    let Some(mut acc) = it.next() else {
        return Expr {
            kind: ExprKind::Lit(Literal::Str(dexrs_ast::JString::from(""))),
            ty: str_ty,
            prov,
        };
    };
    for p in it {
        acc = Expr {
            kind: ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(acc),
                r: Box::new(p),
            },
            ty: str_ty.clone(),
            prov,
        };
    }
    acc
}

fn const_to_expr(
    ir: &MethodIr,
    dst: ValueId,
    value: ConstValue,
    program: &Program<'_>,
    prov: Option<Provenance>,
) -> Option<Expr> {
    let s = program.symbols();
    let (lit, ty) = match value {
        ConstValue::I32(n) => (Literal::Int(n), JType::INT),
        ConstValue::I64(n) => (Literal::Long(n), JType::LONG),
        ConstValue::String(_) | ConstValue::Text(_) => {
            let units = ir.const_string(s, dst)?;
            let st = s.lookup_type("Ljava/lang/String;")?;
            (
                Literal::Str(dexrs_ast::JString::from_utf16(units.into_owned())),
                JType::class(st),
            )
        }
        ConstValue::Class(ty) => {
            let ct = s.lookup_type("Ljava/lang/Class;")?;
            return Some(Expr {
                kind: ExprKind::ClassLit(type_id_to_jtype(program, ty)),
                ty: JType::class(ct),
                prov,
            });
        }
        _ => return None,
    };
    Some(Expr {
        kind: ExprKind::Lit(lit),
        ty,
        prov,
    })
}

fn ir_binop_to_jbinop(op: BinOp) -> JBinOp {
    match op {
        BinOp::Add => JBinOp::Add,
        BinOp::Sub => JBinOp::Sub,
        BinOp::Mul => JBinOp::Mul,
        BinOp::Div => JBinOp::Div,
        BinOp::Rem => JBinOp::Rem,
        BinOp::And => JBinOp::And,
        BinOp::Or => JBinOp::Or,
        BinOp::Xor => JBinOp::Xor,
        BinOp::Shl => JBinOp::Shl,
        BinOp::Shr => JBinOp::Shr,
        BinOp::Ushr => JBinOp::Ushr,
    }
}

fn type_id_to_jtype(program: &Program<'_>, ty: TypeId) -> JType {
    let desc = program.symbols().type_desc(ty);
    desc_to_jtype(program, desc, ty)
}

fn desc_to_jtype(program: &Program<'_>, desc: &str, ty: TypeId) -> JType {
    match desc {
        "V" => JType::Prim(Prim::Void),
        "Z" => JType::Prim(Prim::Boolean),
        "B" => JType::Prim(Prim::Byte),
        "S" => JType::Prim(Prim::Short),
        "C" => JType::Prim(Prim::Char),
        "I" => JType::Prim(Prim::Int),
        "J" => JType::Prim(Prim::Long),
        "F" => JType::Prim(Prim::Float),
        "D" => JType::Prim(Prim::Double),
        _ if desc.starts_with('[') => {
            if let Some(rest) = desc.strip_prefix('[') {
                if let Some(et) = program.symbols().lookup_type(rest) {
                    return JType::Array(Box::new(desc_to_jtype(program, rest, et)));
                }
            }
            JType::class(ty)
        }
        _ => JType::class(ty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ir::{Cond, IrBuilder, MethodMeta, TypeHint};
    use dexrs_model::CodeUnit;

    #[test]
    fn is_translatable_op_disallows_unhandled_ops() {
        assert!(!is_translatable_op(&Op::ArrayLength {
            dst: ValueId(0),
            array: ValueId(1),
        }));
        assert!(!is_translatable_op(&Op::Const {
            dst: ValueId(0),
            value: ConstValue::MethodType(dexrs_model::ProtoId(0)),
        }));
        assert!(is_translatable_op(&Op::Const {
            dst: ValueId(0),
            value: ConstValue::Text(dexrs_ir::TextId(0)),
        }));
    }

    #[test]
    fn collapse_scaffolding_target_handles_two_block_empty_if_cycle_without_blowup() {
        // B0: if (p0 == 0) goto B1 else goto B1
        // B1: if (p0 == 0) goto B0 else goto B0
        // Without memoization + active cycle guard this did 2^17 recursive calls!
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let b0 = b.new_block(CodeUnit(0));
        let b1 = b.new_block(CodeUnit(2));
        let p0 = b.new_param(TypeHint::Int32);
        b.set_term(
            b0,
            Terminator::If {
                cond: Cond::Eq,
                lhs: p0,
                rhs: None,
                then_: b1,
                else_: b1,
            },
            Some(CodeUnit(0)),
        );
        b.set_term(
            b1,
            Terminator::If {
                cond: Cond::Eq,
                lhs: p0,
                rhs: None,
                then_: b0,
                else_: b0,
            },
            Some(CodeUnit(2)),
        );
        let ir = b.finish().expect("finish ir");
        let deleted_insts = BTreeSet::new();
        let deleted_edges = BTreeSet::new();
        let deleted_blocks = BTreeSet::new();
        let mut memo = BTreeMap::new();
        let succs = remaining_succs(
            &ir,
            b0,
            &deleted_insts,
            &deleted_edges,
            &deleted_blocks,
            &mut memo,
        );
        assert!(!succs.is_empty());
    }

    #[test]
    fn is_real_kt_source_file_distinguishes_real_and_stripped_names() {
        assert!(is_real_kt_source_file(Some("CreateReturnTicketScreen.kt")));
        assert!(is_real_kt_source_file(Some("Foo.KT")));
        assert!(!is_real_kt_source_file(None));
        assert!(!is_real_kt_source_file(Some("SourceFile")));
        assert!(!is_real_kt_source_file(Some("R8$$SyntheticClass")));
        assert!(!is_real_kt_source_file(Some("D8$$SyntheticClass")));
        assert!(!is_real_kt_source_file(Some("Foo.java")));
    }

    #[test]
    fn collapse_scaffolding_target_handles_deep_dirty_chain_above_16() {
        // 24 chained empty scaffolding blocks before a real target block (multi-param singleton
        // lambda `$dirty` chain): must collapse all the way to the terminal block.
        let mut b = IrBuilder::new(MethodId(0), MethodMeta::default());
        let p0 = b.new_param(TypeHint::Int32);
        let mut blocks = Vec::new();
        for i in 0..26u32 {
            blocks.push(b.new_block(CodeUnit(i * 2)));
        }
        b.set_entry(blocks[0]);
        for i in 0..25 {
            b.set_term(
                blocks[i],
                Terminator::If {
                    cond: Cond::Eq,
                    lhs: p0,
                    rhs: None,
                    then_: blocks[i + 1],
                    else_: blocks[i + 1],
                },
                Some(CodeUnit((i as u32) * 2)),
            );
        }
        let dst = b.new_value(TypeHint::Int32);
        b.push_inst(
            blocks[25],
            Op::Const {
                dst,
                value: ConstValue::I32(1),
            },
            CodeUnit(50),
        );
        b.set_term(blocks[25], Terminator::Return(None), Some(CodeUnit(52)));
        let ir = b.finish().expect("finish ir");

        let deleted_insts = BTreeSet::new();
        let deleted_edges = BTreeSet::new();
        let deleted_blocks = BTreeSet::new();
        let mut memo = BTreeMap::new();
        let succs = remaining_succs(
            &ir,
            blocks[0],
            &deleted_insts,
            &deleted_edges,
            &deleted_blocks,
            &mut memo,
        );
        assert_eq!(succs, vec![blocks[25], blocks[25]]);
    }
}
