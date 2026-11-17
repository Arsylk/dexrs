//! Removals (`docs/DEOBF.md` §7): the removal rule of §7.1, stores kept (§7.2), the sweeps of
//! §7.3 other than reflective scaffolding and out-param calls, and opaque branches (§7.4).
//!
//! The folded-calls, dead-pure, dead-array and consumed-blob sweeps run in one fixpoint, with
//! the use counts kept as instructions go; the dead-builder, box `valueOf` and
//! framework-query sweeps run in the same rounds. After each round a block's catch edges are
//! dropped when no remaining instruction of it can throw, and its edges to handlers of checked
//! exceptions it cannot throw by the dead-handler rule (handlers.rs); reachability is then
//! recomputed from the entry over the folded branches and the remaining catch edges.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ir::{
    BinOp, BlockId, ConstValue, Fuel, InstId, InvokeKind, NumKind, Op, Terminator, ValueId,
};
use dexrs_model::{Resolution, Role, TypeId};
use dexrs_plugin::WireValue;

use super::types::{fits, is_reference, method_types};
use super::{Cleaner, Known, Read, UseSite, Val, program_method};
use crate::flow::Flow;
use crate::prefix::can_throw;
use crate::refusal::{EvalResult, Refusal};

/// The builder classes of the dead-builder sweep.
const BUILDERS: [&str; 2] = ["Ljava/lang/StringBuilder;", "Ljava/lang/StringBuffer;"];

/// The builder members that return their receiver.
const RETURNS_THIS: [&str; 8] = [
    "append",
    "appendCodePoint",
    "insert",
    "reverse",
    "delete",
    "deleteCharAt",
    "replace",
    "setLength",
];

/// The builder members that only observe it.
const OBSERVERS: [&str; 6] = [
    "toString",
    "length",
    "charAt",
    "indexOf",
    "lastIndexOf",
    "substring",
];

/// The pure-query list of the framework-query sweep (`AndroidApiHandler.PURE` and the
/// `RANGES` getters of the plugin, `isPureQuery`), by class and name.
const PURE_QUERIES: [(&str, &str); 66] = [
    ("Landroid/text/TextUtils;", "isEmpty"),
    ("Landroid/text/TextUtils;", "getTrimmedLength"),
    ("Landroid/text/TextUtils;", "indexOf"),
    ("Landroid/text/TextUtils;", "lastIndexOf"),
    ("Landroid/text/TextUtils;", "getCapsMode"),
    ("Landroid/text/TextUtils;", "getOffsetBefore"),
    ("Landroid/text/TextUtils;", "getOffsetAfter"),
    ("Landroid/graphics/Color;", "argb"),
    ("Landroid/graphics/Color;", "rgb"),
    ("Landroid/graphics/Color;", "alpha"),
    ("Landroid/graphics/Color;", "red"),
    ("Landroid/graphics/Color;", "green"),
    ("Landroid/graphics/Color;", "blue"),
    ("Landroid/graphics/ImageFormat;", "getBitsPerPixel"),
    ("Landroid/graphics/PointF;", "length"),
    ("Landroid/graphics/drawable/Drawable;", "resolveOpacity"),
    ("Landroid/text/AndroidCharacter;", "getMirror"),
    ("Landroid/util/TypedValue;", "complexToFloat"),
    ("Landroid/util/TypedValue;", "complexToFraction"),
    ("Landroid/view/Gravity;", "getAbsoluteGravity"),
    ("Landroid/view/KeyEvent;", "getDeadChar"),
    ("Landroid/view/KeyEvent;", "normalizeMetaState"),
    ("Landroid/view/KeyEvent;", "keyCodeFromString"),
    ("Landroid/view/KeyEvent;", "getModifierMetaStateMask"),
    ("Landroid/view/KeyEvent;", "getMaxKeyCode"),
    ("Landroid/view/MotionEvent;", "axisFromString"),
    ("Landroid/view/View;", "combineMeasuredStates"),
    ("Landroid/view/View;", "resolveSize"),
    ("Landroid/view/View;", "resolveSizeAndState"),
    ("Landroid/view/View;", "getDefaultSize"),
    ("Landroid/view/View$MeasureSpec;", "makeMeasureSpec"),
    ("Landroid/view/View$MeasureSpec;", "getMode"),
    ("Landroid/view/View$MeasureSpec;", "getSize"),
    ("Landroid/view/ViewConfiguration;", "getScrollFriction"),
    ("Landroid/view/ViewConfiguration;", "getScrollBarSize"),
    ("Landroid/view/ViewConfiguration;", "getFadingEdgeLength"),
    ("Landroid/view/ViewConfiguration;", "getEdgeSlop"),
    ("Landroid/view/ViewConfiguration;", "getTouchSlop"),
    ("Landroid/view/ViewConfiguration;", "getWindowTouchSlop"),
    (
        "Landroid/view/ViewConfiguration;",
        "getScrollBarFadeDuration",
    ),
    ("Landroid/view/ViewConfiguration;", "getScrollDefaultDelay"),
    (
        "Landroid/view/ViewConfiguration;",
        "getPressedStateDuration",
    ),
    ("Landroid/view/ViewConfiguration;", "getLongPressTimeout"),
    ("Landroid/view/ViewConfiguration;", "getKeyRepeatTimeout"),
    ("Landroid/view/ViewConfiguration;", "getKeyRepeatDelay"),
    ("Landroid/view/ViewConfiguration;", "getTapTimeout"),
    ("Landroid/view/ViewConfiguration;", "getJumpTapTimeout"),
    ("Landroid/view/ViewConfiguration;", "getDoubleTapTimeout"),
    (
        "Landroid/view/ViewConfiguration;",
        "getMinimumFlingVelocity",
    ),
    (
        "Landroid/view/ViewConfiguration;",
        "getMaximumFlingVelocity",
    ),
    ("Landroid/view/ViewConfiguration;", "getZoomControlsTimeout"),
    (
        "Landroid/view/ViewConfiguration;",
        "getGlobalActionKeyTimeout",
    ),
    (
        "Landroid/view/ViewConfiguration;",
        "getMaximumDrawingCacheSize",
    ),
    (
        "Landroid/widget/ExpandableListView;",
        "getPackedPositionForChild",
    ),
    (
        "Landroid/widget/ExpandableListView;",
        "getPackedPositionForGroup",
    ),
    (
        "Landroid/widget/ExpandableListView;",
        "getPackedPositionType",
    ),
    (
        "Landroid/widget/ExpandableListView;",
        "getPackedPositionGroup",
    ),
    (
        "Landroid/widget/ExpandableListView;",
        "getPackedPositionChild",
    ),
    ("Landroid/media/AudioTrack;", "getMinVolume"),
    ("Landroid/media/AudioTrack;", "getMaxVolume"),
    (
        "Landroid/telephony/cdma/CdmaCellLocation;",
        "convertQuartSecToDecDegrees",
    ),
    ("Landroid/os/Process;", "getGidForName"),
    ("Landroid/os/SystemClock;", "uptimeMillis"),
    ("Landroid/os/SystemClock;", "elapsedRealtime"),
    ("Landroid/os/Process;", "myPid"),
    ("Landroid/os/Process;", "myTid"),
];

/// The box classes whose `valueOf` of a primitive the box sweep removes.
const BOXES: [&str; 8] = [
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Short;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Character;",
    "Ljava/lang/Boolean;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
];

/// The most rounds of the removal fixpoint (each is linear in the method).
const MAX_ROUNDS: usize = 16;

/// What the sweeps decided, for the rebuild.
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    /// The instructions removed, by instruction.
    pub removed: Vec<bool>,
    /// The blocks still reachable, by block.
    pub reachable: Vec<bool>,
    /// The blocks whose catch edges were dropped, by block.
    pub pruned: Vec<bool>,
    /// The folded values that a remaining instruction or terminator reads.
    pub materialised: BTreeSet<ValueId>,
    /// The calls kept as statements whose result folded (`dst: None` in the new IR).
    pub undst: BTreeSet<InstId>,
    /// Whether a reachable block's terminator folded.
    pub branch_folds: bool,
    /// The removals that rest on the framework-initialisation assumption (§4.1).
    pub framework_init: u32,
    /// Whether a reachable instruction that stays is rewritten, or a reachable unboxing
    /// collapsed (§8.2).
    pub rewritten: bool,
    /// The catch edges the dead-handler rule dropped (handlers.rs).
    pub dead_handlers: u32,
}

impl Plan {
    /// Whether the plan changes the IR.
    pub(crate) fn changed(&self) -> bool {
        !self.materialised.is_empty()
            || self.branch_folds
            || self.rewritten
            || self.removed.iter().any(|r| *r)
            || self.pruned.iter().any(|p| *p)
            || self.reachable.iter().any(|r| !*r)
            || self.dead_handlers > 0
    }
}

/// What the reflective-scaffolding sweep decides for a call of a `java.lang.Class` member.
enum Lookup {
    /// The call is no reflective lookup or `Class.forName`: the other sweeps decide.
    NotOne,
    /// A lookup that stays.
    Keep,
    /// A lookup that goes, with what goes with it.
    Remove(Removal),
}

/// What a removal decision takes out, and the framework classes whose initialisation it may
/// skip (§7.1 (c)): each rests on the framework-initialisation assumption (§4.1) unless an
/// access that stays in the cleaned IR dominates the removal, which the end of the sweep
/// decides.
type Removal = (Vec<InstId>, Vec<TypeId>);

/// The instructions of the lifted IR that initialise each class (§7.1 (c)), indexed so that
/// whether one of them dominates an instruction through its normal completion takes
/// logarithmic time, however many there are.
#[derive(Debug, Default)]
pub(super) struct InitIndex {
    classes: BTreeMap<TypeId, InitSites>,
}

/// The initialising instructions of one class.
#[derive(Debug, Default)]
struct InitSites {
    /// The first position of such an instruction in each block that holds one.
    first: BTreeMap<BlockId, usize>,
    /// The preorder spans of their blocks' normal completions in the split dominator tree
    /// ([`Flow::completion_span`]), sorted and disjoint.
    spans: Vec<(u32, u32)>,
}

impl InitSites {
    /// Whether one of the instructions dominates `x` through its normal completion
    /// ([`Flow::dominates`]): it precedes `x` in `x`'s block, or its block's span holds the
    /// start of `x`'s.
    fn dominate(&self, flow: &Flow<'_>, x: InstId) -> bool {
        let Some((xb, xi)) = flow.position(x) else {
            return false;
        };
        if self.first.get(&xb).is_some_and(|&k| k < xi) {
            return true;
        }
        let Some(q) = flow.start_order(xb) else {
            return false;
        };
        let k = self.spans.partition_point(|&(first, _)| first <= q);
        k > 0 && self.spans.get(k - 1).is_some_and(|&(_, last)| q <= last)
    }
}

impl InitIndex {
    /// Whether an indexed instruction that initialises `c` dominates `x`.
    fn dominates(&self, flow: &Flow<'_>, c: TypeId, x: InstId) -> bool {
        self.classes.get(&c).is_some_and(|s| s.dominate(flow, x))
    }
}

impl Cleaner<'_, '_> {
    /// Runs the sweeps and returns the plan.
    pub(super) fn sweep(&mut self, fuel: &mut Fuel) -> EvalResult<Plan> {
        let n_insts = self.ir.insts.len();
        let n_blocks = self.ir.blocks.len();
        let mut plan = Plan {
            removed: vec![false; n_insts],
            reachable: vec![true; n_blocks],
            pruned: vec![false; n_blocks],
            ..Plan::default()
        };
        let mut inits: Option<InitIndex> = None;
        // The removals whose framework class initialisation the end of the sweep judges.
        let mut assumed: Vec<(InstId, TypeId)> = Vec::new();
        plan.reachable = self.reach(&plan.pruned);
        // A call a pipeline's `replace` answered goes, whatever its effects: the pipeline's
        // assertion (`docs/PLUGINS.md` §4.4, `docs/DEOBF.md` §11), which its record names.
        if !self.pipeline_replaced.is_empty() {
            let mut counts = self.counts(&plan);
            let replaced: Vec<InstId> = self.pipeline_replaced.iter().copied().collect();
            for x in replaced {
                self.remove(x, &mut plan, &mut counts);
            }
        }
        for _ in 0..MAX_ROUNDS {
            fuel.consume((n_insts + n_blocks) as u64)
                .map_err(Refusal::from)?;
            let mut counts = self.counts(&plan);
            let mut changed = false;
            let order: Vec<BlockId> = self.flow.dom().rpo().iter().rev().copied().collect();
            if self.cx.opts.cleanup || self.cx.opts.cleanup_orphan_arrays {
                for &b in &order {
                    if !plan.reachable.get(b.index()).copied().unwrap_or(false) {
                        continue;
                    }
                    let Some(block) = self.ir.block(b) else {
                        continue;
                    };
                    for &x in block.insts.iter().rev() {
                        if plan.removed.get(x.index()).copied().unwrap_or(true) {
                            continue;
                        }
                        let decision = self.removable(x, &counts, &plan, &mut inits);
                        // The work of each decision is charged as it is done, so the fuel
                        // stops a round partway (the overshoot is one decision's work).
                        self.charge_work(fuel)?;
                        let Some((also, classes)) = decision else {
                            continue;
                        };
                        for y in std::iter::once(x).chain(also) {
                            self.remove(y, &mut plan, &mut counts);
                        }
                        assumed.extend(classes.into_iter().map(|c| (x, c)));
                        changed = true;
                    }
                }
            }
            if self.cx.opts.cleanup {
                changed |= self.dead_builders(&mut plan, &mut counts, &mut assumed, fuel)?;
            }
            if self.cx.opts.cleanup_orphan_arrays
                || (self.cx.opts.cleanup && !self.blob_args.is_empty())
            {
                changed |= self.dead_arrays(&mut plan, &mut counts, fuel)?;
            }
            changed |= self.prune_catches(&mut plan);
            if self.cx.opts.cleanup {
                let dead = self.dead_handlers(&plan);
                if !dead.is_empty() {
                    plan.dead_handlers = plan
                        .dead_handlers
                        .saturating_add(u32::try_from(dead.len()).unwrap_or(u32::MAX));
                    self.dropped.extend(dead);
                    changed = true;
                }
            }
            plan.reachable = self.reach(&plan.pruned);
            self.charge_work(fuel)?;
            if !changed {
                break;
            }
        }
        plan.framework_init = self.assumed_inits(&plan, &assumed);
        self.charge_work(fuel)?;
        // What the remaining code reads of the folded values, and the calls kept as
        // statements.
        let counts = self.counts(&plan);
        let mut kept = vec![0u32; self.ir.values.len()];
        self.each_kept_use(&plan, |site, u| {
            if let Val::Old(u) = u {
                if let Read::Fold(w) = self.read_of(u, site) {
                    if let Some(k) = kept.get_mut(w.index()) {
                        *k = k.saturating_add(1);
                    }
                }
            }
        });
        for &v in self.folds.keys() {
            if kept.get(v.index()).copied().unwrap_or(0) > 0 {
                plan.materialised.insert(v);
            }
        }
        for (i, inst) in self.ir.insts.iter().enumerate() {
            if plan.removed.get(i).copied().unwrap_or(true)
                || !plan
                    .reachable
                    .get(inst.block.index())
                    .copied()
                    .unwrap_or(false)
            {
                continue;
            }
            if let Op::Invoke { dst: Some(d), .. } = inst.op {
                if self.folds.contains_key(&d)
                    && counts.get(d.index()).copied().unwrap_or(0) == 0
                    && !self.rewrites.contains_key(&InstId(i as u32))
                {
                    plan.undst.insert(InstId(i as u32));
                }
            }
        }
        let reached = |i: InstId| {
            self.ir.inst(i).is_some_and(|x| {
                plan.reachable
                    .get(x.block.index())
                    .copied()
                    .unwrap_or(false)
            })
        };
        plan.rewritten = self
            .rewrites
            .keys()
            .any(|&i| reached(i) && !plan.removed.get(i.index()).copied().unwrap_or(true))
            || self.unboxes.iter().any(|&i| reached(i));
        plan.branch_folds = self
            .taken
            .iter()
            .enumerate()
            .any(|(b, t)| t.is_some() && plan.reachable.get(b).copied().unwrap_or(false));
        Ok(plan)
    }

    /// The blocks reachable from the entry over the folded terminators and the catch edges
    /// not dropped.
    pub(super) fn reach(&self, pruned: &[bool]) -> Vec<bool> {
        let n = self.ir.blocks.len();
        let mut seen = vec![false; n];
        let mut work = vec![self.ir.entry];
        while let Some(b) = work.pop() {
            let Some(flag) = seen.get_mut(b.index()) else {
                continue;
            };
            if *flag {
                continue;
            }
            *flag = true;
            let Some(block) = self.ir.block(b) else {
                continue;
            };
            match self.taken.get(b.index()).copied().flatten() {
                Some(t) => work.push(t.target),
                None => work.extend(
                    block
                        .succs
                        .iter()
                        .filter(|s| !s.edge.is_catch())
                        .map(|s| s.block),
                ),
            }
            if !pruned.get(b.index()).copied().unwrap_or(false) {
                work.extend(
                    block
                        .catches
                        .iter()
                        .filter(|c| !self.catch_dropped(b, c.handler))
                        .map(|c| c.handler),
                );
            }
        }
        seen
    }

    /// Calls `f` for every value a remaining instruction (`Some`) or terminator (`None`) of a
    /// reachable block reads, folded values included; a rewritten instruction reads the
    /// operands of what it emits (not the values it emits itself).
    pub(super) fn each_kept_use(&self, plan: &Plan, mut f: impl FnMut(Option<InstId>, Val)) {
        for (b, block) in self.ir.blocks.iter().enumerate() {
            if !plan.reachable.get(b).copied().unwrap_or(false) {
                continue;
            }
            for &x in &block.insts {
                if plan.removed.get(x.index()).copied().unwrap_or(true) {
                    continue;
                }
                let Some(inst) = self.ir.inst(x) else {
                    continue;
                };
                if let Op::Phi { args, .. } = inst.op {
                    // Only the arguments of the edges that remain.
                    for (k, &a) in self.ir.operands_of(args).iter().enumerate() {
                        if block.preds.get(k).is_some_and(|p| {
                            self.edge_kept(p.block, p.edge, BlockId(b as u32), plan)
                        }) {
                            f(Some(x), Val::Old(a));
                        }
                    }
                    continue;
                }
                for u in self.reads_of(x) {
                    f(Some(x), u);
                }
            }
            if self.taken.get(b).copied().flatten().is_none() {
                for u in block.term.uses().into_iter().flatten() {
                    f(None, Val::Old(u));
                }
            }
        }
    }

    /// Whether the edge from `pred` (of the lifted IR's kind `edge`) into `block` remains.
    pub(super) fn edge_kept(
        &self,
        pred: BlockId,
        edge: dexrs_ir::EdgeKind,
        block: BlockId,
        plan: &Plan,
    ) -> bool {
        if !plan.reachable.get(pred.index()).copied().unwrap_or(false) {
            return false;
        }
        if edge.is_catch() {
            return !plan.pruned.get(pred.index()).copied().unwrap_or(false)
                && !self.catch_dropped(pred, block);
        }
        match self.taken.get(pred.index()).copied().flatten() {
            Some(t) => t.target == block && t.edge == edge,
            None => true,
        }
    }

    /// The counts slot of what a read of `v` at `site` takes, `None` for a folded constant.
    fn count_slot(&self, v: Val, site: Option<InstId>) -> Option<usize> {
        match v {
            Val::Old(u) => match self.read_of(u, site) {
                Read::Fold(_) => None,
                Read::Val(w) => self.val_index(w),
            },
            Val::New(..) => self.val_index(v),
        }
    }

    /// The number of remaining reads of each value (lifted values, then emitted ones) that
    /// are not replaced by a folded value's constant.
    pub(super) fn counts(&self, plan: &Plan) -> Vec<u32> {
        let mut counts = vec![0u32; self.counted_values()];
        self.each_kept_use(plan, |site, u| {
            if let Some(c) = self.count_slot(u, site).and_then(|k| counts.get_mut(k)) {
                *c = c.saturating_add(1);
            }
        });
        counts
    }

    /// Removes instruction `x` from the plan and takes its reads off the counts (a phi's on
    /// the edges that remain only, as [`counts`](Self::counts) counted them).
    fn remove(&self, x: InstId, plan: &mut Plan, counts: &mut [u32]) {
        if plan.removed.get(x.index()).copied().unwrap_or(true) {
            return;
        }
        if let Some(r) = plan.removed.get_mut(x.index()) {
            *r = true;
        }
        let Some(inst) = self.ir.inst(x) else { return };
        let reads: Vec<Val> = if let Op::Phi { args, .. } = inst.op {
            let preds = self
                .ir
                .block(inst.block)
                .map(|b| b.preds.clone())
                .unwrap_or_default();
            self.ir
                .operands_of(args)
                .iter()
                .enumerate()
                .filter(|(k, _)| {
                    preds
                        .get(*k)
                        .is_some_and(|p| self.edge_kept(p.block, p.edge, inst.block, plan))
                })
                .map(|(_, &a)| Val::Old(a))
                .collect()
        } else {
            self.reads_of(x)
        };
        for u in reads {
            if let Some(c) = self.count_slot(u, Some(x)).and_then(|k| counts.get_mut(k)) {
                *c = c.saturating_sub(1);
            }
        }
    }

    /// Whether kept instruction `x` still reads lifted value `v` (a rewritten instruction
    /// reads only the operands of what it emits).
    fn still_reads(&self, x: InstId, v: ValueId) -> bool {
        !self.rewrites.contains_key(&x) || self.reads_of(x).contains(&Val::Old(v))
    }

    /// Whether the value is unread.
    fn dead(counts: &[u32], v: ValueId) -> bool {
        counts.get(v.index()).copied().unwrap_or(1) == 0
    }

    /// Whether instruction `x` may leave the IR (§7.1), with the instructions that leave with
    /// it and the framework classes whose initialisation it may skip.
    fn removable(
        &self,
        x: InstId,
        counts: &[u32],
        plan: &Plan,
        inits: &mut Option<InitIndex>,
    ) -> Option<Removal> {
        let inst = self.ir.inst(x)?;
        let opts = self.cx.opts;
        let none = || Some((Vec::new(), Vec::new()));
        if !opts.cleanup {
            return None;
        }
        match inst.op {
            Op::Const { dst, value } => {
                if !Self::dead(counts, dst) {
                    return None;
                }
                match value {
                    ConstValue::I32(_)
                    | ConstValue::I64(_)
                    | ConstValue::String(_)
                    | ConstValue::Text(_) => none(),
                    ConstValue::Class(t) => self.type_ok(t).then_some((Vec::new(), Vec::new())),
                    ConstValue::MethodHandle(_) | ConstValue::MethodType(_) => None,
                }
            }
            Op::Phi { dst, .. } | Op::Unary { dst, .. } | Op::Compare { dst, .. } => {
                Self::dead(counts, dst).then_some((Vec::new(), Vec::new()))
            }
            Op::Binary {
                dst, op, kind, rhs, ..
            } => {
                if !Self::dead(counts, dst) {
                    return None;
                }
                let divides = matches!(op, BinOp::Div | BinOp::Rem)
                    && matches!(kind, NumKind::Int | NumKind::Long);
                if divides {
                    let nonzero = self
                        .sound_value_of(rhs)
                        .and_then(super::types::prim_value)
                        .is_some_and(|v| {
                            v != crate::value::EvalValue::I32(0)
                                && v != crate::value::EvalValue::I64(0)
                        });
                    if !nonzero {
                        return None;
                    }
                }
                none()
            }
            Op::CheckCast { dst, obj, ty } => {
                if !Self::dead(counts, dst) {
                    return None;
                }
                let s = self.cx.program.symbols();
                let ok = self.proven_casts.contains(&x)
                    || match self.value_of(obj) {
                        Some(WireValue::Null(_)) => true,
                        Some(w) => fits(w, s.type_desc(ty)),
                        None => {
                            self.box_class(obj, Some(x))
                                .is_some_and(|c| c == s.type_desc(ty) || c == super::types::OBJECT)
                                || self.emitted_fits(obj, x, s.type_desc(ty))
                        }
                    };
                ok.then_some((Vec::new(), Vec::new()))
            }
            Op::ArrayLength { dst, array } => (Self::dead(counts, dst) && self.non_null(array))
                .then_some((Vec::new(), Vec::new())),
            Op::ArrayGet {
                dst, array, index, ..
            } => {
                if !Self::dead(counts, dst) {
                    return None;
                }
                let len = self.length_of(array)?;
                let k = match self.sound_value_of(index) {
                    Some(WireValue::Int(k)) => *k,
                    _ => return None,
                };
                (k >= 0 && k < len).then_some((Vec::new(), Vec::new()))
            }
            Op::StaticGet {
                dst,
                field: dexrs_ir::FieldTarget::Field(field),
                ..
            } => {
                if !Self::dead(counts, dst) {
                    return None;
                }
                self.static_removable(field, x, inits)
            }
            Op::Invoke { .. } => self.call_removable(x, counts, plan, inits),
            _ => None,
        }
    }

    /// The length of array value `v`, when it is proven non-null with that length.
    fn length_of(&self, v: ValueId) -> Option<i32> {
        if let Some(Some(Known::Table(t))) = self.known.get(v.index()) {
            return super::fold::array_len(t.value);
        }
        if let Some(w @ WireValue::Array(_)) = self.sound_value_of(v) {
            return super::fold::array_len(w);
        }
        self.lengths.get(&v).copied()
    }

    /// Whether an unused `sget` of `field` at `x` may go: the field exists on every release
    /// from `min-sdk` on, and reading it starts no class initialisation that is not justified.
    fn static_removable(
        &self,
        field: dexrs_model::FieldId,
        x: InstId,
        inits: &mut Option<InitIndex>,
    ) -> Option<Removal> {
        let program = self.cx.program;
        let s = program.symbols();
        let class = match program.resolve_field(field) {
            Resolution::Defined { class, def }
            | Resolution::DefinedInSuper {
                found: class, def, ..
            } => {
                let cd = program.get_class_by_id(class)?;
                // An `sget` of an instance field throws `IncompatibleClassChangeError`.
                if program.role(cd.dex) != Role::Primary || !cd.fields.get(def)?.is_static {
                    return None;
                }
                cd.ty
            }
            Resolution::External {
                kind: dexrs_model::ExternalKind::Framework,
            } => {
                let (decl, fd) = program.resolve_field_decl(field)?;
                if !fd.access.is_static() {
                    return None;
                }
                let sym = s.get_field(field)?;
                let row = crate::jdk::lookup(
                    s.type_desc(decl),
                    s.get_string(sym.name).unwrap_or(""),
                    s.type_desc(sym.ty),
                )?;
                if u32::from(row.api) > self.cx.opts.min_sdk {
                    return None;
                }
                decl
            }
            _ => return None,
        };
        let assumed = self.init_ok(class, x, inits)?;
        Some((Vec::new(), assumed.then_some(class).into_iter().collect()))
    }

    /// Whether the class of `t` exists on every release from `min-sdk` on: a program class,
    /// or a framework class of the API-level table at or below it.
    fn type_ok(&self, t: TypeId) -> bool {
        let program = self.cx.program;
        let desc = program.symbols().type_desc(t);
        let elem = desc.trim_start_matches('[');
        if !elem.starts_with('L') {
            return true;
        }
        match program.symbols().lookup_type(elem) {
            Some(e) if program.class(e).is_some() => true,
            _ => crate::jdk::class_api(elem).is_some_and(|a| u32::from(a) <= self.cx.opts.min_sdk),
        }
    }

    /// §7.1 (c) for class `c` at instruction `x`: the method's own class or a superclass of
    /// it, a class whose initialisation is init-pure, an access that initialises it dominating
    /// `x`, or a framework class (the assumption of §4.1). `Some(true)` for a framework class:
    /// whether the removal rests on the assumption depends on the accesses that stay, which
    /// [`assumed_inits`](Self::assumed_inits) judges once the plan is final.
    pub(super) fn init_ok(
        &self,
        c: TypeId,
        x: InstId,
        inits: &mut Option<InitIndex>,
    ) -> Option<bool> {
        let program = self.cx.program;
        if let Some(own) = self.own_class {
            if own == c || program.superclass_chain(own).take(4096).any(|s| s == c) {
                return Some(false);
            }
        }
        if self.cx.facts.init_pure(c) {
            return Some(false);
        }
        if program.class(c).is_none() {
            return Some(true);
        }
        let index = inits.get_or_insert_with(|| self.init_index(|_| true));
        self.tick(1);
        index.dominates(&self.flow, c, x).then_some(false)
    }

    /// How many of the removals in `assumed` (an instruction and a framework class whose
    /// initialisation it may skip) rest on the framework-initialisation assumption (§4.1):
    /// those of a reachable instruction that no access to the class staying in the cleaned IR
    /// dominates. An access the plan removes guarantees nothing, whatever justified its own
    /// removal.
    fn assumed_inits(&self, plan: &Plan, assumed: &[(InstId, TypeId)]) -> u32 {
        if assumed.is_empty() {
            return 0;
        }
        let kept = |i: InstId| {
            !plan.removed.get(i.index()).copied().unwrap_or(true)
                && self.ir.inst(i).is_some_and(|x| {
                    plan.reachable
                        .get(x.block.index())
                        .copied()
                        .unwrap_or(false)
                })
        };
        let index = self.init_index(kept);
        let mut counted: BTreeSet<InstId> = BTreeSet::new();
        self.tick(assumed.len());
        for &(x, c) in assumed {
            let reachable = self.ir.inst(x).is_some_and(|i| {
                plan.reachable
                    .get(i.block.index())
                    .copied()
                    .unwrap_or(false)
            });
            if reachable && !index.dominates(&self.flow, c, x) {
                counted.insert(x);
            }
        }
        u32::try_from(counted.len()).unwrap_or(u32::MAX)
    }

    /// The instructions of the lifted IR that `include` admits and that initialise a class,
    /// under that class and its superclasses (initialising a class initialises its
    /// superclasses first), indexed.
    fn init_index(&self, include: impl Fn(InstId) -> bool) -> InitIndex {
        let program = self.cx.program;
        let mut out: BTreeMap<TypeId, Vec<InstId>> = BTreeMap::new();
        self.tick(self.ir.insts.len());
        for (i, inst) in self.ir.insts.iter().enumerate() {
            let class = match inst.op {
                Op::NewInstance { ty, .. } => Some(ty),
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Extern(x),
                    ..
                } => self.ir.extern_field(x).map(|e| e.class),
                Op::StaticGet {
                    field: dexrs_ir::FieldTarget::Field(field),
                    ..
                }
                | Op::StaticPut { field, .. } => match program.resolve_field(field) {
                    Resolution::Defined { class, .. }
                    | Resolution::DefinedInSuper { found: class, .. } => {
                        program.get_class_by_id(class).map(|c| c.ty)
                    }
                    _ => program.resolve_field_decl(field).map(|(t, _)| t),
                },
                Op::Invoke {
                    kind: InvokeKind::Static,
                    target,
                    ..
                } => target.method().and_then(|m| {
                    program_method(program, m, InvokeKind::Static)
                        .map(|(_, t)| t)
                        .or_else(|| {
                            program
                                .resolve_method_decl(m, InvokeKind::Static)
                                .map(|(t, _)| t)
                        })
                }),
                _ => None,
            };
            let Some(class) = class else { continue };
            let id = InstId(i as u32);
            if !include(id) {
                continue;
            }
            out.entry(class).or_default().push(id);
            for sup in program.superclass_chain(class).take(64) {
                self.tick(1);
                out.entry(sup).or_default().push(id);
            }
        }
        let mut index = InitIndex::default();
        for (class, sites) in out {
            self.tick(sites.len());
            let mut entry = InitSites::default();
            let mut spans: Vec<(u32, u32)> = Vec::new();
            for w in sites {
                let Some((b, k)) = self.flow.position(w) else {
                    continue;
                };
                let first = entry.first.entry(b).or_insert(k);
                if k < *first {
                    *first = k;
                }
                if let Some(span) = self.flow.completion_span(b) {
                    spans.push(span);
                }
            }
            spans.sort_unstable();
            spans.dedup();
            // Subtrees are nested or disjoint: keep the outermost of each nest.
            for span in spans {
                match entry.spans.last_mut() {
                    Some(prev) if span.0 <= prev.1 => prev.1 = prev.1.max(span.1),
                    _ => entry.spans.push(span),
                }
            }
            index.classes.insert(class, entry);
        }
        index
    }

    /// The folded-calls sweep (and the box `valueOf` and framework-query sweeps): a call the
    /// evaluator ran to normal completion with no effect, whose result nothing reads (§7.1,
    /// §7.3).
    fn call_removable(
        &self,
        x: InstId,
        counts: &[u32],
        plan: &Plan,
        inits: &mut Option<InitIndex>,
    ) -> Option<Removal> {
        let inst = self.ir.inst(x)?;
        let Op::Invoke {
            dst,
            kind,
            target,
            args,
            ..
        } = inst.op
        else {
            return None;
        };
        let program = self.cx.program;
        let s = program.symbols();
        let m = target.method()?;
        let sym = s.get_method(m)?;
        let class = s.type_desc(sym.class);
        let name = s.get_string(sym.name).unwrap_or("");
        let min_sdk = self.cx.opts.min_sdk;
        // An out-param decoder's writer (§10.1) goes only by the out-param-calls sweep.
        if matches!(self.out_writers.get(&x), Some(Some(_))) {
            return self.out_param_removable(x, counts, plan, inits);
        }
        if class == "Ljava/lang/Class;" {
            match self.lookup_removable(x, name, counts, plan, inits) {
                Lookup::Remove(r) => return Some(r),
                Lookup::Keep => return None,
                Lookup::NotOne => {}
            }
        }
        if dst.is_some_and(|d| !Self::dead(counts, d)) {
            return None;
        }
        if self.rewrites.contains_key(&x) {
            // A call made direct goes only when the evaluator ran the original to normal
            // completion with no effect and nothing reads what its rewrite emits.
            let r = self.rewrites.get(&x)?;
            let read = (0..r.emits.len()).any(|k| {
                let k = u16::try_from(k).unwrap_or(u16::MAX);
                self.val_index(Val::New(x, k))
                    .is_some_and(|j| counts.get(j).copied().unwrap_or(1) > 0)
            });
            if let Some(framework) = self.rewritten_lookup_kind(x) {
                // A lookup made direct whose lookup may go (§7.3): it cannot throw, and goes
                // with the `setAccessible` calls that are all that read it (on a program member
                // when P11 holds, on a framework member when P19 holds).
                let reads: u32 = (0..r.emits.len())
                    .filter_map(|k| self.val_index(Val::New(x, u16::try_from(k).ok()?)))
                    .map(|j| counts.get(j).copied().unwrap_or(1))
                    .sum();
                let readers = match dst {
                    Some(d) => self.accessible_readers(d, reads, counts, plan)?,
                    None if reads == 0 => Vec::new(),
                    None => return None,
                };
                let row = if framework { "P19" } else { "P11" };
                if !readers.is_empty() && !super::deindirect::row_holds(row, self.cx.opts.min_sdk) {
                    return None;
                }
                return Some((readers, Vec::new()));
            }
            if read {
                return None;
            }
            if !self.calls.contains_key(&x) {
                return None;
            }
        }
        if self.unboxes.contains(&x) {
            // `Box.xxxValue()` of a `valueOf` box the collapse replaced: no effect, and it
            // cannot throw on the non-null box.
            let desc = s.proto_descriptor(sym.proto);
            let row = crate::jdk::lookup(class, name, &desc)?;
            return (u32::from(row.api) <= min_sdk).then(|| (Vec::new(), Vec::new()));
        }
        let Some(ce) = self.calls.get(&x) else {
            // Box `valueOf` of a primitive, and the framework queries of the pure-query list.
            if kind != InvokeKind::Static {
                return None;
            }
            // A call whose evaluation refused because the original throws there (an offset out
            // of range) is no pure query on these arguments (§7.1 (b)).
            if self.threw.contains(&x) {
                return None;
            }
            let desc = s.proto_descriptor(sym.proto);
            let (params, _) = method_types(s, m)?;
            // A device-range getter (§11.1) of the pure-query list: no arguments, no throw, no
            // effect (`jdk::ranges`, the plugin's `isPureQuery`).
            if let Some(r) = crate::jdk::ranges::lookup(class, name, &desc) {
                if !r.pure || u32::from(r.api) > min_sdk || !params.is_empty() {
                    return None;
                }
                let decl = program.symbols().lookup_type(class)?;
                let assumed = self.init_ok(decl, x, inits)?;
                return Some((Vec::new(), assumed.then_some(decl).into_iter().collect()));
            }
            let row = crate::jdk::lookup(class, name, &desc)?;
            if u32::from(row.api) > min_sdk {
                return None;
            }
            let boxed = BOXES.contains(&class)
                && name == "valueOf"
                && params.len() == 1
                && params.first().is_some_and(|p| !is_reference(p));
            let query = PURE_QUERIES.contains(&(class, name))
                && self
                    .ir
                    .operands_of(args)
                    .iter()
                    .zip(&params)
                    .all(|(&a, p)| match self.value_of(a) {
                        // A null into a reference parameter could throw.
                        Some(w) => {
                            !matches!(w, WireValue::Null(_))
                                && (!is_reference(p) || !matches!(w, WireValue::Int(0)))
                        }
                        None => false,
                    });
            if !boxed && !query {
                return None;
            }
            let decl = program.symbols().lookup_type(class)?;
            let assumed = self.init_ok(decl, x, inits)?;
            return Some((Vec::new(), assumed.then_some(decl).into_iter().collect()));
        };
        let e = &ce.effects;
        if e.stores || !ce.writes_ok || e.api_unknown || u32::from(e.max_api) > min_sdk {
            return None;
        }
        if !ce.receivers.iter().all(|&r| self.non_null(r)) {
            return None;
        }
        let mut also = Vec::new();
        // The classes whose initialisation the removal skips: those the evaluated path
        // started, and the class a removed `new-instance` names (its initialisation started
        // before the constructor in a replay, so the path's own list leaves it out).
        let mut classes: Vec<TypeId> = e.inits.iter().copied().collect();
        if name == "<init>" {
            // Only a modelled constructor, with its new-instance: one whose object folded
            // (`new String(..)`), or one of a framework class without a finaliser that a
            // replay ran (§5.4: an object of a slice, such as the `BigInteger` a decoded name
            // is divided from) and that nothing but this constructor reads any more (§7.1 (d)
            // as amended in plugin run P4c).
            let n = ce.constructs?;
            let Op::NewInstance { dst: obj, ty } = self.ir.inst(n)?.op else {
                return None;
            };
            if !classes.contains(&ty) {
                classes.push(ty);
            }
            if counts.get(obj.index()).copied().unwrap_or(1) > 1 {
                return None;
            }
            if !self.folds.contains_key(&obj) && !self.dead_framework_object(ty) {
                return None;
            }
            if plan.removed.get(n.index()).copied().unwrap_or(true) {
                return None;
            }
            also.push(n);
        }
        if !ce.objects.is_empty() {
            // A value folded to an immutable constant (a string the replay constructed) is read
            // as the constant from then on; a folded array is still the object its reads see
            // (the fold's fresh copy, which the call would have changed), so it counts.
            let set: BTreeSet<ValueId> = ce
                .objects
                .as_slice()
                .iter()
                .copied()
                .filter(|v| {
                    !self
                        .folds
                        .get(v)
                        .is_some_and(|f| super::fold::immutable_value(&f.value))
                })
                .collect();
            if self.used_after_once(&set, x, Some(&plan.removed)) {
                return None;
            }
        }
        let mut assumed = Vec::new();
        for c in classes {
            if self.init_ok(c, x, inits)? {
                assumed.push(c);
            }
        }
        Some((also, assumed))
    }

    /// Whether an object of class `ty` that a replay built (§5.4) may go with its
    /// constructor once nothing reads it (§7.1 (d)): a framework class of §3.1's API-level
    /// table at or below `min-sdk` (its `new-instance` names it), which neither declares nor
    /// inherits a `finalize()` other than `Object`'s, so that dropping the instance is not
    /// observable.
    pub(super) fn dead_framework_object(&self, ty: TypeId) -> bool {
        let program = self.cx.program;
        let s = program.symbols();
        if program.class(ty).is_some() || !self.type_ok(ty) {
            return false;
        }
        let object = s.lookup_type(super::types::OBJECT);
        let mut cur = Some(ty);
        for _ in 0..64 {
            let Some(t) = cur else {
                return true;
            };
            if Some(t) == object {
                return true;
            }
            self.tick(1);
            if program
                .framework_methods(t, "finalize")
                .iter()
                .any(|m| &*m.descriptor == "()V")
            {
                return false;
            }
            let Some(decl) = program.class_decl(t) else {
                return false;
            };
            cur = decl.superclass;
        }
        false
    }

    /// The reflective-scaffolding sweep (§7.3, `cleanup-reflection`) for a call of
    /// `java.lang.Class` member `name` at `x`: the decision when `x` is a reflective lookup
    /// or `Class.forName`, which only this sweep may remove; [`Lookup::NotOne`] for any other
    /// member.
    ///
    /// A `get[Declared]{Method,Field,Constructor}` on a class literal that resolves to a
    /// program member (§8.1), whose result is read by nothing but `setAccessible` calls,
    /// goes with them (a `setAccessible(true)` on a program member succeeds when P11 holds;
    /// otherwise only an unread lookup goes). A lookup of a framework member never goes: the
    /// member may be missing on the device and the lookup throws there (§7.1). An unread
    /// `Class.forName(name)` goes only for a framework class of §3.1's API-level table at or
    /// below `min-sdk`, its initialisation resting on §4.1's assumption, or for a program
    /// class whose initialisation §7.1 (c) guarantees at the call (rewrite 1 of plugin run
    /// P5); any other one of a program class initialises it and stays.
    fn lookup_removable(
        &self,
        x: InstId,
        name: &str,
        counts: &[u32],
        plan: &Plan,
        inits: &mut Option<InitIndex>,
    ) -> Lookup {
        use crate::reflect::LookupScope;
        let scope = match name {
            "getMethod" | "getField" | "getConstructor" | "forName" => LookupScope::Public,
            "getDeclaredMethod" | "getDeclaredField" | "getDeclaredConstructor" => {
                LookupScope::Declared
            }
            _ => return Lookup::NotOne,
        };
        self.lookup_decision(x, name, scope, counts, plan, inits)
            .map_or(Lookup::Keep, Lookup::Remove)
    }

    /// The removal of reflective lookup or `Class.forName` `x` (member `name`, lookup scope
    /// `scope`), `None` when it stays; see [`lookup_removable`](Self::lookup_removable).
    fn lookup_decision(
        &self,
        x: InstId,
        name: &str,
        scope: crate::reflect::LookupScope,
        counts: &[u32],
        plan: &Plan,
        inits: &mut Option<InitIndex>,
    ) -> Option<Removal> {
        use crate::reflect::{self, ReflectClassKind};
        let inst = self.ir.inst(x)?;
        let Op::Invoke { dst, args, .. } = inst.op else {
            return None;
        };
        if !self.cx.opts.reflection_cleanup() {
            return None;
        }
        let program = self.cx.program;
        let ops = self.ir.operands_of(args).to_vec();
        // The resolution's own work, charged to the sweep.
        let mut fuel = Fuel::new(1_000_000);
        let charge = |fuel: &Fuel| self.tick((1_000_000 - fuel.remaining()) as usize);
        if name == "forName" {
            if dst.is_some_and(|d| !Self::dead(counts, d)) {
                return None;
            }
            let [arg] = ops[..] else { return None };
            let Some(WireValue::String(units)) = self.value_of(arg) else {
                return None;
            };
            let c = reflect::class_for_name(program, units).ok()?;
            let listed = |d: &str| {
                crate::jdk::class_api(d).is_some_and(|a| u32::from(a) <= self.cx.opts.min_sdk)
            };
            if c.kind == ReflectClassKind::Array {
                // An array class has no initialisation: `forName` loads it and its element
                // class, which exists on every release in range when it is primitive or a
                // listed framework class (§7.1 (b), as amended in plugin run P4c).
                let elem = c.desc.trim_start_matches('[');
                return (!elem.starts_with('L') || listed(elem)).then(|| (Vec::new(), Vec::new()));
            }
            let ty = c.ty?;
            if c.kind == ReflectClassKind::Program {
                // Rewrite 1 of plugin run P5 (a §7.3 amendment): `Class.forName` of a program
                // class whose initialisation §7.1 (c) guarantees at the call (the calling
                // method's own class or a superclass of it, a dominating instruction that
                // initialises it, or an init-pure class) cannot throw and initialises nothing
                // new: the class is found by the caller's loader (`class_for_name` refuses a
                // class an entry ART does not load and one the class set lists too), and its
                // initialisation has completed or is in progress on this thread (JLS §12.4.2
                // step 3), or is init-pure and observes nothing. Never on the framework path's
                // assumption (`Some(true)`).
                if self.init_ok(ty, x, inits)? {
                    return None;
                }
                // In a block with a catch-all edge the call stays: a catch-all is a monitor's
                // or a `finally`'s region, whose shape the structurer reads from exactly the
                // blocks it covers, and removing the call strips the block of that edge (a
                // tier drop, gemalto's `zzpq.zza`: a `forName` opening a `try` inside two
                // `synchronized` blocks). Typed handlers (AliCrackme's
                // `InvocationTargetException` ones) do not stop it.
                if self
                    .ir
                    .block(inst.block)
                    .is_some_and(|b| b.catches.iter().any(|c| c.ty.is_none()))
                {
                    self.forname_try.borrow_mut().insert(x);
                    return None;
                }
                self.forname_removals.borrow_mut().insert(x);
                return Some((Vec::new(), Vec::new()));
            }
            if c.kind != ReflectClassKind::Framework || !listed(&c.desc) {
                return None;
            }
            let assumed = self.init_ok(ty, x, inits)?;
            return Some((Vec::new(), assumed.then_some(ty).into_iter().collect()));
        }
        // The receiver is a class the stage knows: a class literal, or a value folded to one
        // (`Class.forName` of a constant name, which stays or goes by its own rule).
        let recv = *ops.first()?;
        let Some(WireValue::Class(class)) = self.value_of(recv) else {
            return None;
        };
        // What still reads the handle: `setAccessible` calls only. Decided first: it depends
        // on the plan, but costs only the handle's uses.
        let also = match dst {
            Some(d) => {
                let reads = counts.get(d.index()).copied().unwrap_or(0);
                self.accessible_readers(d, reads, counts, plan)?
            }
            None => Vec::new(),
        };
        // Whether the lookup resolves to a member whose lookup may go (`Some(true)` for a
        // framework member, `Some(false)` for a program one): its inputs (known values, the
        // IR) do not change between the sweep's rounds, so it is decided once per lookup.
        let memo = self.lookup_memo.borrow().get(&x).copied();
        let goes = if let Some(memo) = memo {
            memo
        } else {
            let goes = self.lookup_goes(x, name, scope, class, &ops, recv, &mut fuel);
            charge(&fuel);
            self.lookup_memo.borrow_mut().insert(x, goes);
            goes
        };
        let framework = goes?;
        // The `setAccessible(true)` calls go with it: on a program member when P11 holds, on a
        // framework member when P19 holds (`lookup_goes` refuses the constructors of `Class`,
        // `Method` and `Field`, on which it throws).
        let row = if framework { "P19" } else { "P11" };
        if !also.is_empty() && !super::deindirect::row_holds(row, self.cx.opts.min_sdk) {
            return None;
        }
        Some((also, Vec::new()))
    }

    /// Whether reflective lookup `x` (member `name` of `java.lang.Class`, scope `scope`, on
    /// class literal `class`, operands `ops` with the literal `recv` first) resolves (§8.1)
    /// to a member whose lookup may go (§7.1 (b), §7.3): `Some(false)` for a program member;
    /// `Some(true)` for a framework member that §3.1's API-level table lists, with its class,
    /// at or below `min-sdk`, when §3.6 P19 holds (the lookup then throws nothing on any
    /// release in range), other than a constructor of `Class`, `Method` or `Field`; `None`
    /// when it stays.
    #[allow(
        clippy::too_many_arguments,
        reason = "the lookup's member, scope and operands"
    )]
    pub(super) fn lookup_goes(
        &self,
        x: InstId,
        name: &str,
        scope: crate::reflect::LookupScope,
        class: &str,
        ops: &[ValueId],
        recv: ValueId,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        use crate::reflect::{self, ReflectOrigin};
        let program = self.cx.program;
        let min_sdk = self.cx.opts.min_sdk;
        let p19 = super::deindirect::row_holds("P19", min_sdk);
        let in_table = |c: &str, member: Option<(&str, &str)>| {
            crate::jdk::class_api(c).is_some_and(|a| u32::from(a) <= min_sdk)
                && member.is_none_or(|(n, d)| {
                    crate::jdk::lookup(c, n, d).is_some_and(|r| u32::from(r.api) <= min_sdk)
                })
        };
        let s = program.symbols();
        let method_goes = |m: &crate::reflect::ReflectMethod| match m.origin {
            ReflectOrigin::Program => Some(false),
            ReflectOrigin::Framework => self.framework_lookup_goes(class, m).then_some(true),
        };
        match name {
            "getMethod" | "getDeclaredMethod" => {
                let [_, n, p] = ops[..] else {
                    return None;
                };
                let found = self
                    .lookup(
                        Val::Old(recv),
                        Val::Old(n),
                        Val::Old(p),
                        x,
                        scope,
                        &[],
                        fuel,
                    )
                    .ok()
                    .flatten()?;
                method_goes(&found)
            }
            "getField" | "getDeclaredField" => {
                let [_, n] = ops[..] else { return None };
                let Some(WireValue::String(units)) = self.value_of(n) else {
                    return None;
                };
                let f = reflect::find_field(program, class, units, scope, fuel).ok()?;
                match f.origin {
                    ReflectOrigin::Program => Some(false),
                    ReflectOrigin::Framework => {
                        let listed = in_table(class, None)
                            && (in_table(s.type_desc(f.home), Some((&f.name, &f.ty)))
                                || in_table(s.type_desc(f.declaring), Some((&f.name, &f.ty))));
                        (p19 && listed).then_some(true)
                    }
                }
            }
            _ => {
                let [_, p] = ops[..] else { return None };
                let params = self.class_list(Val::Old(p), x, &[], fuel).ok().flatten()?;
                let refs: Vec<&str> = params.iter().map(String::as_str).collect();
                let c = reflect::find_constructor(program, class, &refs, scope, fuel).ok()?;
                method_goes(&c)
            }
        }
    }

    /// The instructions that read lookup result `d` (`reads` reads of it remain): `Some` when
    /// each is a `setAccessible(<constant>)` on it (direct, or a reflective call made direct)
    /// whose result nothing reads, so that they go with the lookup; `None` otherwise.
    fn accessible_readers(
        &self,
        d: ValueId,
        reads: u32,
        counts: &[u32],
        plan: &Plan,
    ) -> Option<Vec<InstId>> {
        let s = self.cx.program.symbols();
        let mut also = Vec::new();
        let list = self.uses.get(d.index()).map_or(&[][..], Vec::as_slice);
        self.tick(list.len());
        for u in list {
            let UseSite::Inst(y) = *u else {
                if let UseSite::Term(b) = *u {
                    if plan.reachable.get(b.index()).copied().unwrap_or(false) {
                        return None;
                    }
                }
                continue;
            };
            let yi = self.ir.inst(y)?;
            if plan.removed.get(y.index()).copied().unwrap_or(true)
                || !plan
                    .reachable
                    .get(yi.block.index())
                    .copied()
                    .unwrap_or(false)
                || !self.still_reads(y, d)
            {
                continue;
            }
            // A cast of the handle to a type a reflective member is (`(Method) obj` of a
            // lookup made direct), whose own readers qualify, goes with them.
            if let Op::CheckCast { dst: c, obj, ty } = yi.op {
                let to = s.type_desc(ty);
                if obj == d
                    && !self.rewrites.contains_key(&y)
                    && matches!(
                        to,
                        "Ljava/lang/reflect/Method;"
                            | "Ljava/lang/reflect/Field;"
                            | "Ljava/lang/reflect/Constructor;"
                            | "Ljava/lang/reflect/AccessibleObject;"
                            | "Ljava/lang/Object;"
                    )
                    && self.handle_kind_fits(d, to)
                {
                    let creads = counts.get(c.index()).copied().unwrap_or(0);
                    let mut inner = self.accessible_readers(c, creads, counts, plan)?;
                    also.push(y);
                    also.append(&mut inner);
                    continue;
                }
                return None;
            }
            let ok = (!self.rewrites.contains_key(&y)
                && match yi.op {
                    Op::Invoke {
                        dst: ydst,
                        kind: InvokeKind::Virtual,
                        target,
                        args,
                    } => {
                        let yops = self.ir.operands_of(args);
                        let sym = target.method().and_then(|m| s.get_method(m));
                        sym.is_some_and(|sym| {
                            matches!(
                                s.type_desc(sym.class),
                                "Ljava/lang/reflect/AccessibleObject;"
                                    | "Ljava/lang/reflect/Method;"
                                    | "Ljava/lang/reflect/Field;"
                                    | "Ljava/lang/reflect/Constructor;"
                            ) && s.get_string(sym.name) == Some("setAccessible")
                                && s.proto_descriptor(sym.proto) == "(Z)V"
                        }) && ydst.is_none_or(|v| Self::dead(counts, v))
                            && matches!(yops, [r, b] if *r == d && *b != d
                                && matches!(self.value_of(*b), Some(WireValue::Int(_) | WireValue::Boolean(_))))
                    }
                    _ => false,
                })
                || self.rewritten_set_accessible(y, d, counts);
            if !ok {
                return None;
            }
            also.push(y);
        }
        let direct = also
            .iter()
            .filter(|&&y| {
                if self.rewrites.contains_key(&y) {
                    self.reads_of(y).contains(&Val::Old(d))
                } else {
                    self.ir
                        .inst(y)
                        .is_some_and(|i| self.ir.uses_of(i).any(|u| u == d))
                }
            })
            .count();
        (u32::try_from(direct).ok()? == reads).then_some(also)
    }

    /// Whether lookup result `d` (a `getMethod`, `getField` or `getConstructor` result, of the
    /// lifted IR or emitted by a rewrite) is of class `to`, so that a cast to it succeeds.
    fn handle_kind_fits(&self, d: ValueId, to: &str) -> bool {
        let Some(def) = self.def_inst(d) else {
            return false;
        };
        let name = if let Some(r) = self.rewrites.get(&def) {
            match r.emits.last().map(|e| &e.op) {
                Some(super::EmitOp::Invoke {
                    callee: super::Callee::Method(m),
                    ..
                }) => self
                    .cx
                    .program
                    .symbols()
                    .get_method(*m)
                    .and_then(|sym| self.cx.program.symbols().get_string(sym.name)),
                Some(super::EmitOp::Invoke {
                    callee: super::Callee::Extern(e),
                    ..
                }) => Some(&*e.name),
                _ => None,
            }
        } else {
            match self.ir.inst(def).map(|i| i.op) {
                Some(Op::Invoke { target, .. }) => target
                    .method()
                    .and_then(|m| self.cx.program.symbols().get_method(m))
                    .and_then(|sym| self.cx.program.symbols().get_string(sym.name)),
                _ => None,
            }
        };
        let kind = match name {
            Some("getMethod" | "getDeclaredMethod") => "Ljava/lang/reflect/Method;",
            Some("getField" | "getDeclaredField") => "Ljava/lang/reflect/Field;",
            Some("getConstructor" | "getDeclaredConstructor") => "Ljava/lang/reflect/Constructor;",
            _ => return false,
        };
        to == kind
            || matches!(
                to,
                "Ljava/lang/reflect/AccessibleObject;" | "Ljava/lang/Object;"
            )
    }

    /// Whether rewritten instruction `y` (a reflective call made direct, §8.2) is
    /// `handle.setAccessible(<constant>)` on lookup result `handle` and nothing reads its
    /// result: a reader of a lookup that goes with it, as a direct `setAccessible` does.
    fn rewritten_set_accessible(&self, y: InstId, handle: ValueId, counts: &[u32]) -> bool {
        let Some(r) = self.rewrites.get(&y) else {
            return false;
        };
        let [
            super::Emit {
                op: super::EmitOp::Invoke { callee, args, .. },
                ..
            },
        ] = &r.emits[..]
        else {
            return false;
        };
        let s = self.cx.program.symbols();
        let named = match callee {
            super::Callee::Method(m) => s.get_method(*m).map(|sym| {
                (
                    s.type_desc(sym.class),
                    s.get_string(sym.name).unwrap_or(""),
                    s.proto_descriptor(sym.proto),
                )
            }),
            super::Callee::Extern(e) => {
                Some((s.type_desc(e.class), &*e.name, e.descriptor.to_string()))
            }
        };
        let setter = named.is_some_and(|(c, n, d)| {
            matches!(
                c,
                "Ljava/lang/reflect/AccessibleObject;"
                    | "Ljava/lang/reflect/Method;"
                    | "Ljava/lang/reflect/Field;"
                    | "Ljava/lang/reflect/Constructor;"
            ) && n == "setAccessible"
                && d == "(Z)V"
        });
        let dst_dead = match self.ir.inst(y).map(|i| i.op) {
            Some(Op::Invoke { dst, .. }) => dst.is_none_or(|v| Self::dead(counts, v)),
            _ => false,
        };
        setter
            && dst_dead
            && matches!(&args[..], [Val::Old(h), b] if *h == handle
                && matches!(self.known_val_of(*b), Some(WireValue::Int(_) | WireValue::Boolean(_))))
    }

    /// The constant a read of `v` takes, when the knowledge pass proved one.
    fn known_val_of(&self, v: Val) -> Option<WireValue> {
        match v {
            Val::Old(u) => self.value_of(u).cloned(),
            Val::New(..) => None,
        }
    }

    /// Whether a lookup on class literal `class` that resolved (§8.1) to framework method or
    /// constructor `m` may go (§7.1 (b) as amended in plugin run P4c): §3.6 P19 holds, §3.1's
    /// API-level table lists the class and the member (on the class that declares it or the
    /// one the call prints against) at or below `min-sdk`, and `m` is no constructor of
    /// `Class`, `Method` or `Field`, on which `setAccessible(true)` throws.
    pub(super) fn framework_lookup_goes(
        &self,
        class: &str,
        m: &crate::reflect::ReflectMethod,
    ) -> bool {
        let min_sdk = self.cx.opts.min_sdk;
        if !super::deindirect::row_holds("P19", min_sdk) {
            return false;
        }
        let s = self.cx.program.symbols();
        let class_listed =
            |c: &str| crate::jdk::class_api(c).is_some_and(|a| u32::from(a) <= min_sdk);
        let member_listed = |c: &str| {
            class_listed(c)
                && crate::jdk::lookup(c, &m.name, &m.descriptor)
                    .is_some_and(|r| u32::from(r.api) <= min_sdk)
        };
        let declaring = s.type_desc(m.declaring);
        let refused = m.is_constructor()
            && matches!(
                declaring,
                "Ljava/lang/Class;" | "Ljava/lang/reflect/Method;" | "Ljava/lang/reflect/Field;"
            );
        class_listed(class)
            && !refused
            && (member_listed(s.type_desc(m.home)) || member_listed(declaring))
    }

    /// The dead-builder sweep: a `StringBuilder` whose every observer folded and whose every
    /// mutator dominates one of them (so each was replayed, its arguments known) goes with
    /// its construction, its mutators and its observers.
    fn dead_builders(
        &self,
        plan: &mut Plan,
        counts: &mut [u32],
        assumed: &mut Vec<(InstId, TypeId)>,
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let s = self.cx.program.symbols();
        let mut changed = false;
        self.tick(self.ir.insts.len());
        for (i, inst) in self.ir.insts.iter().enumerate() {
            let n = InstId(i as u32);
            if plan.removed.get(i).copied().unwrap_or(true)
                || !plan
                    .reachable
                    .get(inst.block.index())
                    .copied()
                    .unwrap_or(false)
            {
                continue;
            }
            let Op::NewInstance { dst: b, ty } = inst.op else {
                continue;
            };
            if !BUILDERS.contains(&s.type_desc(ty)) {
                continue;
            }
            let group = self.builder_group(b, plan, counts);
            self.charge_work(fuel)?;
            let Some(group) = group else {
                continue;
            };
            if crate::jdk::class_api(s.type_desc(ty))
                .is_none_or(|a| u32::from(a) > self.cx.opts.min_sdk)
            {
                continue;
            }
            for y in std::iter::once(n).chain(group) {
                self.remove(y, plan, counts);
            }
            // The builder's class initialisation: the framework assumption, unless a
            // remaining access dominates the builder.
            assumed.push((n, ty));
            changed = true;
        }
        Ok(changed)
    }

    /// The calls on builder `b` (its constructor, mutators and observers) when the builder
    /// may go, `None` when it may not.
    fn builder_group(&self, b: ValueId, plan: &Plan, counts: &[u32]) -> Option<Vec<InstId>> {
        let s = self.cx.program.symbols();
        let mut aliases = BTreeSet::from([b]);
        let mut work = vec![b];
        let mut calls: BTreeSet<InstId> = BTreeSet::new();
        let mut observers: Vec<InstId> = Vec::new();
        let mut mutators: Vec<InstId> = Vec::new();
        self.tick(self.uses.get(b.index()).map_or(1, Vec::len));
        let mut init = None;
        while let Some(a) = work.pop() {
            let list = self.uses.get(a.index()).map_or(&[][..], Vec::as_slice);
            self.tick(list.len() + 1);
            for u in list {
                let x = match *u {
                    UseSite::Inst(x) => x,
                    UseSite::Term(t) => {
                        if plan.reachable.get(t.index()).copied().unwrap_or(false) {
                            return None;
                        }
                        continue;
                    }
                };
                let inst = self.ir.inst(x)?;
                if plan.removed.get(x.index()).copied().unwrap_or(false)
                    || !plan
                        .reachable
                        .get(inst.block.index())
                        .copied()
                        .unwrap_or(false)
                {
                    continue;
                }
                if self.rewrites.contains_key(&x) {
                    // A call made direct on the builder (or any read of it a rewrite keeps):
                    // the builder stays.
                    return None;
                }
                let Op::Invoke {
                    dst, args, target, ..
                } = inst.op
                else {
                    return None;
                };
                let ops = self.ir.operands_of(args);
                if ops.first() != Some(&a) || ops.iter().skip(1).any(|o| aliases.contains(o)) {
                    return None;
                }
                let sym = s.get_method(target.method()?)?;
                let class = s.type_desc(sym.class);
                let name = s.get_string(sym.name).unwrap_or("");
                if !BUILDERS.contains(&class) {
                    return None;
                }
                let desc = s.proto_descriptor(sym.proto);
                let api = crate::jdk::lookup(class, name, &desc).map(|r| r.api)?;
                if u32::from(api) > self.cx.opts.min_sdk {
                    return None;
                }
                // Every argument besides the receiver is a constant the replay used.
                if ops.iter().skip(1).any(|&o| self.value_of(o).is_none()) {
                    return None;
                }
                calls.insert(x);
                if name == "<init>" {
                    if init.replace(x).is_some() {
                        return None;
                    }
                } else if OBSERVERS.contains(&name) {
                    // An observer that folded was replayed to normal completion. One that did
                    // not (its result discarded or unread) never ran in the replay, and may
                    // throw (`charAt(5)`, `substring(9)`, `indexOf(null)`): the builder stays,
                    // unless the observer is `toString()` or `length()`, which cannot.
                    let folded = dst.is_some_and(|d| self.folds.contains_key(&d));
                    if folded {
                        observers.push(x);
                    } else if !(ops.len() == 1 && matches!(name, "toString" | "length"))
                        || dst.is_some_and(|d| counts.get(d.index()).copied().unwrap_or(1) > 0)
                    {
                        return None;
                    }
                } else if RETURNS_THIS.contains(&name) {
                    mutators.push(x);
                    if let Some(d) = dst {
                        if aliases.insert(d) {
                            work.push(d);
                        }
                    }
                } else {
                    return None;
                }
            }
        }
        init?;
        if observers.is_empty() {
            return None;
        }
        // Each mutator was replayed for a folded observer it dominates.
        self.tick(mutators.len().saturating_mul(observers.len()));
        if !mutators
            .iter()
            .all(|&m| observers.iter().any(|&o| self.flow.dominates(m, o)))
        {
            return None;
        }
        Some(calls.into_iter().collect())
    }

    /// The dead-array and consumed-blob sweeps: an array built in the method whose every
    /// remaining use is a store into it that cannot throw goes with those stores.
    fn dead_arrays(
        &self,
        plan: &mut Plan,
        counts: &mut [u32],
        fuel: &mut Fuel,
    ) -> EvalResult<bool> {
        let s = self.cx.program.symbols();
        let mut changed = false;
        self.tick(self.ir.insts.len());
        for (i, inst) in self.ir.insts.iter().enumerate() {
            let a = InstId(i as u32);
            if plan.removed.get(i).copied().unwrap_or(true)
                || !plan
                    .reachable
                    .get(inst.block.index())
                    .copied()
                    .unwrap_or(false)
            {
                continue;
            }
            let (v, ty) = match inst.op {
                // Without `cleanup-orphan-arrays`, only the blobs a pipeline's `cleanupArgs`
                // named (the consumed-blob sweep, `docs/PLUGINS.md` §4.4).
                Op::NewArray { dst, .. } | Op::FilledNewArray { dst: Some(dst), .. }
                    if !self.cx.opts.cleanup_orphan_arrays && !self.blob_args.contains(&dst) =>
                {
                    continue;
                }
                Op::NewArray { dst, ty, len } => {
                    match self.sound_value_of(len) {
                        Some(WireValue::Int(n)) if *n >= 0 => {}
                        _ => continue,
                    }
                    (dst, ty)
                }
                Op::FilledNewArray {
                    dst: Some(dst), ty, ..
                } => (dst, ty),
                _ => continue,
            };
            if !self.type_ok(ty) {
                continue;
            }
            let Some(len) = self.lengths.get(&v).copied() else {
                continue;
            };
            let component = s.type_desc(ty).get(1..).unwrap_or("").to_owned();
            let mut writes = Vec::new();
            let mut ok = true;
            let list = self.uses.get(v.index()).map_or(&[][..], Vec::as_slice);
            self.tick(list.len());
            self.charge_work(fuel)?;
            for u in list {
                let x = match *u {
                    UseSite::Inst(x) => x,
                    UseSite::Term(t) => {
                        if plan.reachable.get(t.index()).copied().unwrap_or(false) {
                            ok = false;
                            break;
                        }
                        continue;
                    }
                };
                let Some(xi) = self.ir.inst(x) else { continue };
                if plan.removed.get(x.index()).copied().unwrap_or(false)
                    || !plan
                        .reachable
                        .get(xi.block.index())
                        .copied()
                        .unwrap_or(false)
                    || !self.still_reads(x, v)
                {
                    continue;
                }
                let fits_store = match xi.op {
                    Op::ArrayPut {
                        array,
                        index,
                        value,
                        ..
                    } if array == v && value != v && index != v => {
                        let k = match self.sound_value_of(index) {
                            Some(WireValue::Int(k)) => *k,
                            _ => -1,
                        };
                        let value_ok = if component == super::types::OBJECT {
                            // Any value can be stored into an `Object[]`.
                            true
                        } else if is_reference(&component) {
                            match self.sound_value_of(value) {
                                Some(WireValue::Null(_) | WireValue::Int(0)) => true,
                                Some(w) => fits(w, &component),
                                None => component == super::types::OBJECT,
                            }
                        } else {
                            true
                        };
                        k >= 0 && k < len && value_ok
                    }
                    Op::FillArrayData { array, data } if array == v => self
                        .ir
                        .array_data_at(data)
                        .is_some_and(|d| i32::try_from(d.len()).is_ok_and(|n| n <= len)),
                    _ => false,
                };
                if !fits_store {
                    ok = false;
                    break;
                }
                writes.push(x);
            }
            // Every remaining read of the array is one of those stores: a rewrite (§8.2) may
            // read it where the lifted IR did not.
            if !ok || counts.get(v.index()).copied().unwrap_or(1) as usize != writes.len() {
                continue;
            }
            for y in std::iter::once(a).chain(writes) {
                self.remove(y, plan, counts);
            }
            changed = true;
        }
        Ok(changed)
    }

    /// Drops the catch edges of every reachable block that lost an instruction and in which no
    /// remaining instruction can throw (`docs/IR.md` §2: the lifter split the block before
    /// its throwing instruction).
    fn prune_catches(&self, plan: &mut Plan) -> bool {
        let mut changed = false;
        for (b, block) in self.ir.blocks.iter().enumerate() {
            if block.catches.is_empty()
                || plan.pruned.get(b).copied().unwrap_or(true)
                || !plan.reachable.get(b).copied().unwrap_or(false)
                || matches!(block.term, Terminator::Throw(_))
            {
                continue;
            }
            // Only a block an instruction left has its catch edges recomputed (§7.1); a
            // block the stage did not touch keeps the edges the lifter gave it.
            let touched = block
                .insts
                .iter()
                .any(|&x| plan.removed.get(x.index()).copied().unwrap_or(false));
            let throws = block.insts.iter().any(|&x| {
                !plan.removed.get(x.index()).copied().unwrap_or(true)
                    && self.ir.inst(x).is_some_and(|i| can_throw(&i.op))
            });
            if touched && !throws {
                if let Some(p) = plan.pruned.get_mut(b) {
                    *p = true;
                    changed = true;
                }
            }
        }
        changed
    }
}
